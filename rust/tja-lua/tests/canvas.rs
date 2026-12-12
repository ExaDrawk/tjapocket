//! M4: CANVAS handles, through real Lua stages and the frame the host draws. Expected values follow
//! LuaCanvas.cs (the formulas are cited in src/api/canvas.rs). A canvas has no pixel read-back, so
//! pixels are observed by drawing: an opaque pixel is copied exactly, a transparent one leaves the
//! frame alone. Blended results are checked against a second canvas built with the exact expected
//! values and drawn beside the first; both go through the same compositor, so they must match.

mod common;

use std::rc::Rc;

use common::{logs, write_png, Tree, BLUE, RED};
use tja_lua::{StageHandle, World};
use tja_render::Frame;

const W: usize = 20;
const H: usize = 20;
const GREEN: u32 = 0xFF00_FF00;

/// Runs the stage's `draw` (through `LuaStageWrapper.Draw`'s `draw_frame`) on the given frame.
fn draw(world: &Rc<World>, stage: &StageHandle, pixels: &mut [u32]) {
    let mut frame = Frame::new(pixels, W, H);
    world.scope_frame(&mut frame, || {
        stage.borrow_mut().draw_frame();
    });
}

fn px(pixels: &[u32], x: usize, y: usize) -> u32 {
    pixels[y * W + x]
}

/// Bounding box (min x, min y, max x, max y) and count of drawn (non-zero) pixels.
fn footprint(pixels: &[u32]) -> (usize, usize, usize, usize, usize) {
    footprint_at(pixels, 0, 0, W, H)
}

/// The same, inside the `w` x `h` area whose top-left is (ox, oy); the box is relative to that area.
fn footprint_at(
    pixels: &[u32],
    ox: usize,
    oy: usize,
    w: usize,
    h: usize,
) -> (usize, usize, usize, usize, usize) {
    let drawn: Vec<(usize, usize)> = (oy..oy + h)
        .flat_map(|y| (ox..ox + w).map(move |x| (x - ox, y - oy)))
        .filter(|&(x, y)| px(pixels, x + ox, y + oy) != 0)
        .collect();
    let min_x = drawn.iter().map(|p| p.0).min().unwrap_or(0);
    let min_y = drawn.iter().map(|p| p.1).min().unwrap_or(0);
    let max_x = drawn.iter().map(|p| p.0).max().unwrap_or(0);
    let max_y = drawn.iter().map(|p| p.1).max().unwrap_or(0);
    (min_x, min_y, max_x, max_y, drawn.len())
}

/// The canvas drawn at (0, 0) must equal the expected canvas drawn at (10, 0), for a `w` x `h` area.
fn assert_pairs_match(pixels: &[u32], w: usize, h: usize) {
    for y in 0..h {
        for x in 0..w {
            assert_eq!(
                px(pixels, x, y),
                px(pixels, x + 10, y),
                "pixel ({x}, {y}) differs from the expected canvas"
            );
        }
    }
    assert_ne!(px(pixels, 0, 0), 0, "the compared area must not be empty");
}

#[test]
fn canvas_reports_its_size_and_disposes_like_a_texture() {
    let tree = Tree::new("canvas-size");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(4, 3)
        debugLog(c.Width .. "x" .. c.Height .. " " .. tostring(c.Loaded) .. " " .. tostring(c.Ready))
        local z = CANVAS:CreateCanvas(0, -5)
        debugLog(z.Width .. "x" .. z.Height)
        c:Dispose()
        debugLog(c.Width .. " " .. tostring(c.Loaded))
        "#,
    );
    let lines = logs(&world);
    // LuaCanvas.cs:37-40: sizes below 1 are clamped to 1.
    assert!(lines.contains(&"4x3 true true".to_string()), "{lines:?}");
    assert!(lines.contains(&"1x1".to_string()), "{lines:?}");
    assert!(lines.contains(&"-1 false".to_string()), "{lines:?}");
}

#[test]
fn set_pixel_and_fill_rect_clip_to_the_canvas() {
    let tree = Tree::new("canvas-clip");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(4, 4)
        c:SetPixel(1, 1, 255, 0, 0, 255)
        c:SetPixel(4, 0, 0, 255, 0, 255)
        c:SetPixel(-1, 0, 0, 255, 0, 255)
        c:FillRect(2, 2, 10, 10, 0, 0, 255, 255)
        c:Upload()
        function draw() c:Draw(5, 5) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 6, 6), RED, "SetPixel(1, 1)");
    assert_eq!(
        px(&pixels, 7, 7),
        BLUE,
        "FillRect clipped to the 2x2 corner"
    );
    assert_eq!(px(&pixels, 8, 8), BLUE);
    assert_eq!(px(&pixels, 9, 7), 0, "the fill stops at the right edge");
    assert_eq!(px(&pixels, 6, 7), 0, "outside the fill");
    assert_eq!(px(&pixels, 5, 5), 0, "untouched corner");
    assert_eq!(
        px(&pixels, 9, 5),
        0,
        "SetPixel(4, 0) is out of range and ignored"
    );
}

#[test]
fn negative_origins_and_colour_bytes_wrap_like_csharp_casts() {
    let tree = Tree::new("canvas-bytes");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(4, 4)
        c:FillRect(-2, -2, 4, 3, 257, 0, 0, 255)
        c:SetPixel(0, 3, -1, 0, 0, 255)
        c:Upload()
        function draw() c:Draw(5, 5) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    // (byte)257 == 1 and (byte)-1 == 255 (LuaCanvas.cs:76, :87).
    assert_eq!(px(&pixels, 5, 5), 0xFF01_0000);
    assert_eq!(
        px(&pixels, 6, 5),
        0xFF01_0000,
        "the rectangle covers columns 0-1 of row 0"
    );
    assert_eq!(px(&pixels, 7, 5), 0, "clipped at x = 2");
    assert_eq!(px(&pixels, 5, 6), 0, "y = -2 + 3 ends at row 0");
    assert_eq!(px(&pixels, 5, 8), RED, "(byte)-1 is 255");
}

#[test]
fn fill_circle_covers_the_csharp_disc() {
    let tree = Tree::new("canvas-circle");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(20, 20)
        c:FillCircle(10, 10, 3, 255, 0, 0, 255)
        c:Upload()
        function draw() c:Draw(0, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    // Rows dy = 0, +-1, +-2, +-3 span 7, 5, 5, 1 pixels: a radius-3 disc of 29 pixels (LuaCanvas.cs:103-121).
    assert_eq!(footprint(&pixels), (7, 7, 13, 13, 29));
    assert_eq!(px(&pixels, 10, 10), RED);
}

#[test]
fn stroke_line_stamps_discs_every_half_radius() {
    let tree = Tree::new("canvas-stroke");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(20, 20)
        c:StrokeLine(2, 5, 8, 5, 1, 255, 0, 0, 255)
        c:Upload()
        function draw() c:Draw(0, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    // Length 6 with radius 1 gives 7 unit discs at x = 2..8 (LuaCanvas.cs:130-138): row 5 spans
    // x 1..9 (9 pixels), rows 4 and 6 span x 2..8 (7 each): 23 pixels.
    assert_eq!(footprint(&pixels), (1, 4, 9, 6, 23));
}

#[test]
fn paste_texture_blends_over_existing_pixels_like_csharp() {
    let tree = Tree::new("canvas-paste");
    let world = tree.world();
    write_png(
        &tree.path("skin/Modules/Stages/s/src.png"),
        1,
        1,
        &[200, 100, 50, 128],
    );
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local src = TEXTURE:CreateTextureSync("src.png")
        local c = CANVAS:CreateCanvas(2, 1)
        c:FillRect(0, 0, 1, 1, 0, 0, 255, 255)
        c:PasteTexture(src, 0, 0)
        c:PasteTexture(src, 1, 0)
        c:Upload()
        -- The expected pixels, from LuaCanvas.cs:202-206 with a = 128/255 (computed in double precision):
        -- over opaque blue: r = trunc(200a) = 100, g = trunc(100a) = 50, b = trunc(50a + 255(1-a)) = 152, alpha 255.
        -- over transparent: r = trunc(200a) = 100, g = trunc(100a) = 50, b = trunc(50a) = 25, alpha 128.
        local e = CANVAS:CreateCanvas(2, 1)
        e:SetPixel(0, 0, 100, 50, 152, 255)
        e:SetPixel(1, 0, 100, 50, 25, 128)
        e:Upload()
        function draw() c:Draw(0, 0); e:Draw(10, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_pairs_match(&pixels, 2, 1);
}

#[test]
fn paste_scales_about_the_centre_and_rotates_the_footprint() {
    let tree = Tree::new("canvas-scale");
    let world = tree.world();
    write_png(
        &tree.path("skin/Modules/Stages/s/pair.png"),
        2,
        1,
        &[255, 0, 0, 255, 0, 0, 255, 255],
    );
    write_png(
        &tree.path("skin/Modules/Stages/s/square.png"),
        2,
        2,
        &[255, 0, 0, 255].repeat(4),
    );
    // The rotated square is drawn 10 pixels to the right, so both footprints share one frame.
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local pair = TEXTURE:CreateTextureSync("pair.png")
        local square = TEXTURE:CreateTextureSync("square.png")
        local c = CANVAS:CreateCanvas(12, 12)
        c:PasteTextureTransformed(pair, 5, 5, 2, 0, "center")
        c:Upload()
        local r = CANVAS:CreateCanvas(12, 12)
        r:PasteTextureTransformed(square, 5, 5, 2, 45, "center")
        r:Upload()
        function draw() c:Draw(0, 0); r:Draw(10, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);

    // A 2x1 source at scale 2 is 4x2, centred on (5, 5): columns 3-4 red, 5-6 blue, rows 4-5 (the
    // sample for row 6 falls past the source's bottom edge). LuaCanvas.cs:186-209.
    assert_eq!(footprint_at(&pixels, 0, 0, 12, 12), (3, 4, 6, 5, 8));
    assert_eq!(px(&pixels, 3, 4), RED);
    assert_eq!(px(&pixels, 4, 5), RED);
    assert_eq!(px(&pixels, 5, 4), BLUE);
    assert_eq!(px(&pixels, 6, 5), BLUE);

    // A 2x2 red square at scale 2 is 4x4; rotated 45 degrees about its centre it is the diamond
    // |x| + |y| <= 2*sqrt(2). Pixel centres with L1 distance 2 from (5, 5) are inside and those at 3
    // are outside: 12 pixels in the box 3..=6 (LuaCanvas.cs:155-209, sampling by inverse transform).
    assert_eq!(footprint_at(&pixels, 10, 0, 12, 12), (3, 3, 6, 6, 12));
    assert_eq!(px(&pixels, 15, 5), RED, "the centre");
    assert_eq!(
        px(&pixels, 13, 3),
        0,
        "a corner of the square is outside the diamond"
    );
}

#[test]
fn upload_release_keeps_the_last_upload_and_edits_start_transparent() {
    let tree = Tree::new("canvas-release");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(2, 1)
        c:FillRect(0, 0, 2, 1, 255, 0, 0, 255)
        c:Upload()
        local frames = 0
        function draw()
            frames = frames + 1
            if frames == 2 then
                c:SetPixel(0, 0, 0, 0, 255, 255)
                c:Upload()
            end
            c:Draw(0, 0)
            if frames == 1 then
                c:Upload({ release = true })
            end
        end
        "#,
    );
    let mut first = vec![0u32; W * H];
    draw(&world, &stage, &mut first);
    assert_eq!(px(&first, 0, 0), RED);
    assert_eq!(
        px(&first, 1, 0),
        RED,
        "release keeps the uploaded image on screen"
    );

    let mut second = vec![0u32; W * H];
    draw(&world, &stage, &mut second);
    assert_eq!(px(&second, 0, 0), BLUE, "the edit after release");
    assert_eq!(
        px(&second, 1, 0),
        0,
        "a released canvas restarts transparent (LuaCanvas.cs:64-69)"
    );
}

#[test]
fn shape_over_blends_the_edge_and_keeps_the_outside() {
    let tree = Tree::new("canvas-over");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(8, 8)
        c:FillRect(0, 0, 8, 8, 0, 0, 255, 255)
        c:FillRoundRect(0, 0, 8, 8, 3, 255, 0, 0, 128)
        c:Upload()
        function draw() c:Draw(0, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(
        px(&pixels, 0, 0),
        BLUE,
        "the rounded corner does not reach the pixel centre"
    );
    // Alpha 128 red over opaque blue: r = 255*sa = 128, b = 255*(1-sa) = 127, alpha 255
    // (LuaCanvas.cs:353-365, sa = 128/255 and full coverage).
    assert_eq!(px(&pixels, 1, 1), 0xFF80_007F);
    assert_eq!(px(&pixels, 4, 4), 0xFF80_007F);
}

#[test]
fn shape_replace_and_cut_match_their_formulas() {
    // Replace takes the place of the covered pixels, colour and alpha alike (LuaCanvas.cs:347-352).
    // Cut erases alpha by the shape's alpha: 255 * (1 - 128/255) rounds to 127 (:339-342).
    let tree = Tree::new("canvas-modes");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local base = CANVAS:CreateCanvas(8, 8)
        base:FillRect(0, 0, 8, 8, 0, 0, 255, 255)
        base:FillRoundRect(0, 0, 8, 8, 0, 255, 0, 0, 128, { mode = "replace" })
        base:Upload()
        local expected = CANVAS:CreateCanvas(8, 8)
        expected:FillRect(0, 0, 8, 8, 255, 0, 0, 128)
        expected:Upload()
        local cut = CANVAS:CreateCanvas(8, 8)
        cut:FillRect(0, 0, 8, 8, 255, 0, 0, 255)
        cut:FillRoundRect(0, 0, 8, 8, 0, 0, 0, 0, 128, { mode = "cut" })
        cut:Upload()
        local cut_expected = CANVAS:CreateCanvas(8, 8)
        cut_expected:FillRect(0, 0, 8, 8, 255, 0, 0, 127)
        cut_expected:Upload()
        function draw()
            base:Draw(0, 0)
            expected:Draw(10, 0)
            cut:Draw(0, 10)
            cut_expected:Draw(10, 10)
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_pairs_match(&pixels, 8, 8);
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(
                px(&pixels, x, y + 10),
                px(&pixels, x + 10, y + 10),
                "cut ({x}, {y})"
            );
        }
    }
}

#[test]
fn polygon_fills_its_exact_pixels() {
    let tree = Tree::new("canvas-polygon");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(8, 8)
        c:FillPolygon({ 1, 1, 5, 1, 5, 5, 1, 5 }, 255, 0, 0, 255)
        c:Upload()
        function draw() c:Draw(0, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    // The square 1..5 x 1..5 covers pixels 1..4 exactly (coverage 1 each, LuaCanvas.cs:496-524).
    assert_eq!(footprint(&pixels), (1, 1, 4, 4, 16));
    assert_eq!(px(&pixels, 1, 1), RED);
    assert_eq!(px(&pixels, 4, 4), RED);
}

#[test]
fn blit_packed_writes_opaque_colours_and_cutouts() {
    let tree = Tree::new("canvas-blit");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local c = CANVAS:CreateCanvas(2, 2)
        c:BlitPacked({ 0xFF0000, -1, 0x0000FF, 0x00FF00 }, 3)
        function draw() c:Draw(5, 5) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 5, 5), RED, "packed 0xRRGGBB is made opaque");
    assert_eq!(px(&pixels, 6, 5), 0, "a negative value is a cutout");
    assert_eq!(px(&pixels, 5, 6), BLUE);
    assert_eq!(
        px(&pixels, 6, 6),
        0,
        "count 3 leaves the fourth pixel alone"
    );
}

#[test]
fn copy_from_copies_the_pixels_and_clear_transparent_empties_the_source() {
    let tree = Tree::new("canvas-copy");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local a = CANVAS:CreateCanvas(2, 2)
        a:FillRect(0, 0, 2, 2, 255, 0, 0, 255)
        a:Upload()
        local b = CANVAS:CreateCanvas(2, 2)
        b:CopyFrom(a)
        b:Upload()
        a:ClearTransparent()
        a:Upload()
        function draw() b:Draw(0, 0); a:Draw(10, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 1, 1), RED, "the copy keeps the pixels");
    assert_eq!(px(&pixels, 10, 0), 0, "the source was cleared");
    assert_eq!(px(&pixels, 11, 1), 0);
}

#[test]
fn a_paste_reads_the_source_canvas_as_of_its_last_upload() {
    let tree = Tree::new("canvas-source-upload");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local src = CANVAS:CreateCanvas(1, 1)
        src:SetPixel(0, 0, 0, 255, 0, 255)
        local c = CANVAS:CreateCanvas(2, 1)
        c:PasteTexture(src, 0, 0)
        src:Upload()
        c:PasteTexture(src, 1, 0)
        c:Upload()
        function draw() c:Draw(0, 0) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 0, 0), 0, "the edit was not uploaded yet");
    assert_eq!(px(&pixels, 1, 0), GREEN);
}
