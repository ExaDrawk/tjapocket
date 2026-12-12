//! M2: TEXTURE handles and GRAPHICS clip, through real Lua stages and the frame the host draws.
//! Expected pixels follow LuaTexture.cs / CTexture.t2DScaledDraw (truncation of Draw/DrawRect,
//! anchors on the scaled size, clip in logical coordinates).

mod common;

use std::rc::Rc;

use common::{logs, two_tone_png, write_png, Tree, BLUE, RED};
use tja_lua::{StageHandle, World};
use tja_render::Frame;

const W: usize = 20;
const H: usize = 20;

/// Runs the stage's `draw` (through `LuaStageWrapper.Draw`'s `draw_frame`) on a fresh frame.
fn draw(world: &Rc<World>, stage: &StageHandle, pixels: &mut [u32]) {
    let mut frame = Frame::new(pixels, W, H);
    world.scope_frame(&mut frame, || {
        stage.borrow_mut().draw_frame();
    });
}

fn px(pixels: &[u32], x: usize, y: usize) -> u32 {
    pixels[y * W + x]
}

#[test]
fn missing_and_escaping_textures_are_empty_handles() {
    let tree = Tree::new("tex-empty");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTexture("nope.png")
        debugLog(t.Width .. "," .. t.Height .. "," .. tostring(t.Loaded) .. "," .. tostring(t.Ready)
            .. "," .. string.format("%g", t:GetOpacity()) .. "," .. t:GetBlendMode() .. "," .. t:GetWrapMode())
        local e = TEXTURE:CreateTexture()
        debugLog(tostring(e.Loaded) .. "," .. TEXTURE:CreateTexture("../../../../x.png").Width)
        debugLog(tostring(TEXTURE:Exists("nope.png")))
        "#,
    );
    let lines = logs(&world);
    // debugLog lines and the host's own log lines share one list; check membership, not position.
    assert!(
        lines.contains(&"-1,-1,false,false,-1,???,???".to_string()),
        "{lines:?}"
    );
    assert!(lines.contains(&"false,-1".to_string()), "{lines:?}");
    assert!(lines.contains(&"false".to_string()), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("leaves the skin folder")),
        "escape refused: {lines:?}"
    );
}

#[test]
fn a_script_may_climb_to_its_skin_folder_but_not_beyond_it() {
    // results_dan Script.lua:16: `GRAPHICS_DIR = "../../../Graphics/"` from Modules/ROActivities/results_dan reaches the
    // skin's Graphics folder; from a stage folder, four levels up is outside the skin
    let tree = Tree::new("tex-climb");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Graphics/climbed.png"));
    tree.stage(
        &world,
        "s",
        r#"
        local inside = TEXTURE:CreateTexture("../../../Graphics/climbed.png")
        debugLog(inside.Width .. "," .. tostring(inside.Loaded))
        local outside = TEXTURE:CreateTexture("../../../../climbed.png")
        debugLog(outside.Width .. "," .. tostring(outside.Loaded))
        "#,
    );
    let lines = logs(&world);
    assert!(
        lines
            .iter()
            .any(|l| !l.starts_with("-1,") && l.ends_with(",true")),
        "the skin's file loads: {lines:?}"
    );
    assert!(lines.contains(&"-1,false".to_string()), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("leaves the skin folder")),
        "{lines:?}"
    );
}

#[test]
fn a_loaded_texture_reports_size_and_state_like_ctexture() {
    let tree = Tree::new("tex-state");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        debugLog(t.Width .. "x" .. t.Height .. " " .. tostring(t.Loaded) .. " " .. tostring(t.Ready) .. " " .. t.Pointer)
        debugLog(string.format("%.6f|%g|%g|%g|%g", t:GetOpacity(), t:GetRotation(), t:GetColor()))
        t:SetOpacity(0.5)
        t:SetRotation(30)
        t:SetColor(0.5, 0.25, 1)
        t:SetScale(2, 3)
        t:SetBlendMode("ADD")
        t:SetWrapMode("mirror")
        t:SetBlendMode("nonsense")
        local r, g, b = t:GetColor()
        local s = t:GetScale()
        debugLog(string.format("%.6f|%g|%g,%g,%g|%g,%g|%s|%s", t:GetOpacity(), t:GetRotation(), r, g, b, s.X, s.Y, t:GetBlendMode(), t:GetWrapMode()))
        t:SetOpacity(7)
        debugLog(string.format("%g", t:GetOpacity()))
        "#,
    );
    let lines = logs(&world);
    assert!(lines.contains(&"4x2 true true 0".to_string()), "{lines:?}");
    assert!(
        lines.contains(&"1.000000|0|1|1|1".to_string()),
        "a fresh handle is opaque white at rotation 0: {lines:?}"
    );
    assert!(
        lines.contains(&"0.498039|30|0.5,0.25,1|2,3|Add|Mirror".to_string()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"1".to_string()),
        "SetOpacity clamps to 1: {lines:?}"
    );
}

#[test]
fn draw_places_the_whole_image() {
    let tree = Tree::new("tex-draw");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        function draw() t:Draw(10, 5) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 10, 5), RED);
    assert_eq!(px(&pixels, 11, 6), RED);
    assert_eq!(px(&pixels, 12, 5), BLUE);
    assert_eq!(px(&pixels, 13, 6), BLUE);
    assert_eq!(px(&pixels, 14, 5), 0, "4 texels wide");
    assert_eq!(px(&pixels, 10, 7), 0, "2 texels high");
    assert_eq!(px(&pixels, 9, 5), 0);
    assert_eq!(px(&pixels, 10, 4), 0);
}

#[test]
fn draw_keeps_the_fractional_position_instead_of_truncating_it() {
    // LuaTexture.cs:32-39: Draw passes the double to t2DDraw(float, float), which never floors.
    let tree = Tree::new("tex-draw-frac");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        function draw() t:Draw(10.9, 5.9) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    // At a whole position the first texel is pure red; a fractional one blends it with the empty
    // background, so the pixel differs from the exact colour and the sprite reaches one pixel further.
    assert_ne!(
        px(&pixels, 10, 5),
        RED,
        "the position was truncated to 10, 5"
    );
    assert_eq!(px(&pixels, 9, 5), 0);
    assert_eq!(px(&pixels, 10, 4), 0);
    assert_ne!(
        px(&pixels, 14, 6),
        0,
        "the fractional offset moves the right edge past x=13"
    );
}

#[test]
fn draw_rect_reads_the_source_rectangle_from_texel_coordinates() {
    let tree = Tree::new("tex-rect");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        function draw() t:DrawRect(0, 0, 2, 0, 2, 2) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 0, 0), BLUE, "source column 2 is blue");
    assert_eq!(px(&pixels, 1, 1), BLUE);
    assert_eq!(px(&pixels, 2, 0), 0);
    assert_eq!(px(&pixels, 0, 2), 0);
}

#[test]
fn anchor_is_taken_on_the_scaled_size() {
    let tree = Tree::new("tex-anchor");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        t:SetScale(2, 2)
        function draw() t:DrawAtAnchor(10, 5, "center") end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    // 4x2 texels at scale 2 is 8x4; centre on (10, 5) puts the top-left at (6, 3), so the footprint
    // is x 6..=13, y 3..=6 (32 pixels). Scaled sprites are sampled linearly (GL_LINEAR), so the
    // colour is checked well inside each half rather than on the seam.
    assert_eq!(footprint(&pixels), (6, 3, 13, 6, 32));
    assert!(
        is_red(px(&pixels, 7, 4)),
        "left half is red at {:08x}",
        px(&pixels, 7, 4)
    );
    assert!(
        is_blue(px(&pixels, 12, 5)),
        "right half is blue at {:08x}",
        px(&pixels, 12, 5)
    );
}

/// Bounding box (min x, min y, max x, max y) and count of drawn pixels.
fn footprint(pixels: &[u32]) -> (usize, usize, usize, usize, usize) {
    let drawn: Vec<(usize, usize)> = (0..H)
        .flat_map(|y| (0..W).map(move |x| (x, y)))
        .filter(|&(x, y)| px(pixels, x, y) != 0)
        .collect();
    let min_x = drawn.iter().map(|p| p.0).min().unwrap_or(0);
    let min_y = drawn.iter().map(|p| p.1).min().unwrap_or(0);
    let max_x = drawn.iter().map(|p| p.0).max().unwrap_or(0);
    let max_y = drawn.iter().map(|p| p.1).max().unwrap_or(0);
    (min_x, min_y, max_x, max_y, drawn.len())
}

fn is_red(p: u32) -> bool {
    (p >> 16) & 0xFF > 200 && p & 0xFF < 60
}

fn is_blue(p: u32) -> bool {
    p & 0xFF > 200 && (p >> 16) & 0xFF < 60
}

#[test]
fn bottom_right_anchor_with_unit_scale() {
    let tree = Tree::new("tex-anchor-br");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        function draw() t:DrawRectAtAnchor(10, 10, 0, 0, 4, 2, "bottomright") end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 6, 8), RED);
    assert_eq!(px(&pixels, 9, 9), BLUE);
    assert_eq!(px(&pixels, 10, 9), 0);
    assert_eq!(px(&pixels, 6, 7), 0);
}

#[test]
fn graphics_clip_cuts_draws_in_logical_coordinates() {
    let tree = Tree::new("tex-clip");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        function draw()
            GRAPHICS:SetClip(0, 0, 10, 20)
            t:Draw(8, 0)
            GRAPHICS:ClearClip()
            t:Draw(0, 10)
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 8, 0), RED);
    assert_eq!(px(&pixels, 9, 0), RED);
    assert_eq!(px(&pixels, 10, 0), 0, "clipped at x = 10");
    assert_eq!(px(&pixels, 0, 10), RED, "ClearClip restores the full frame");
    assert_eq!(px(&pixels, 3, 11), BLUE);
}

#[test]
fn drawing_outside_a_frame_is_a_no_op() {
    let tree = Tree::new("tex-noframe");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Modules/Stages/s/two.png"));
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("two.png")
        t:Draw(0, 0)
        t:DrawAtAnchor(0, 0, "center")
        GRAPHICS:SetClip(0, 0, 1, 1)
        GRAPHICS:ClearClip()
        "#,
    );
    assert!(!stage.borrow().is_crashed());
    assert!(world.notice_count() == 0);
}

/// C# `CreateTextureFromAbsolutePath` (LuaTexture.cs:220-240) takes any absolute path: the song
/// select's jacket is in the content root's `Songs`, outside the skin and `Global`.
#[test]
fn absolute_paths_load_inside_and_outside_the_skin() {
    let tree = Tree::new("tex-abs");
    let world = tree.world();
    two_tone_png(&tree.path("skin/Textures/inside.png"));
    two_tone_png(&tree.path("outside.png"));
    let inside = tree.path("skin/Textures/inside.png");
    let outside = tree.path("outside.png");
    let script = format!(
        "local a = TEXTURE:CreateTextureFromAbsolutePath([==[{}]==])\n\
         local b = TEXTURE:CreateTextureFromAbsolutePath([==[{}]==])\n\
         debugLog(tostring(a.Loaded) .. \",\" .. tostring(b.Loaded))",
        inside.display(),
        outside.display()
    );
    tree.stage(&world, "s", &script);
    let lines = logs(&world);
    assert!(lines.contains(&"true,true".to_string()), "{lines:?}");
    assert!(
        !lines.iter().any(|l| l.contains("outside the skin")),
        "{lines:?}"
    );
}

#[test]
fn a_one_pixel_texture_keeps_its_colour_across_draws() {
    let tree = Tree::new("tex-redraw");
    let world = tree.world();
    let path = tree.path("skin/Modules/Stages/s/solid.png");
    write_png(&path, 1, 1, &[0, 255, 0, 255]);
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local t = TEXTURE:CreateTextureSync("solid.png")
        function draw() t:Draw(3, 3) end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    draw(&world, &stage, &mut pixels);
    assert_eq!(px(&pixels, 3, 3), 0xFF00_FF00);
    assert_eq!(px(&pixels, 4, 3), 0);
}

/// A video frame handle borrows the player's cached picture: a garbage handle must not pin a whole
/// decoded frame (the OWM video background grew to gigabytes this way).
#[test]
fn a_weak_handle_does_not_keep_its_image_alive() {
    use tja_lua::api::texture::{LuaTexture, TextureState};
    let tree = Tree::new("tex-weak");
    let world = tree.world();
    let image = tja_render::Texture::from_argb(2, 1, vec![0xFFFF_0000, 0xFF00_FF00]);
    let handle = LuaTexture::new(&world, TextureState::with_weak(image.downgrade()));
    assert!(handle.image().is_some(), "the owner still holds the image");
    drop(image);
    assert!(
        handle.image().is_none(),
        "the weak handle must not keep the image alive"
    );
}
