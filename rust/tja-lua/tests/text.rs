//! TEXT: `TEXT:Create` (LuaText: whole-string textures) and `TEXT:CreateGlyphCached` (LuaGlyphText),
//! through Lua stages with the skin's own main font (copied into a temporary skin folder).
//! Expected sizes follow TitleTextureKey.cs (ink + 50 wide, BoxHeight tall) and LuaGlyphText.cs.

mod common;

use std::fs;
use std::path::Path;
use std::rc::Rc;

use common::{logs, Tree};
use tja_lua::{StageHandle, World};
use tja_render::Frame;

const W: usize = 240;
const H: usize = 120;

/// The skin font the pocket-simple skin ships with (read-only, from the repository).
const FONT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../app/src/main/assets/skins/pocket-simple/Fonts/NotoSansJP-Medium.ttf"
);

fn tree_with_font(name: &str) -> Tree {
    let tree = Tree::new(name);
    let target = tree.path("skin/Fonts/NotoSansJP-Medium.ttf");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::copy(Path::new(FONT), target).unwrap();
    tree
}

fn draw(world: &Rc<World>, stage: &StageHandle, pixels: &mut [u32]) {
    let mut frame = Frame::new(pixels, W, H);
    world.scope_frame(&mut frame, || {
        stage.borrow_mut().draw_frame();
    });
}

#[test]
fn glyph_metrics_and_wrapping_follow_the_box_rules() {
    let tree = tree_with_font("text-metrics");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local cg = TEXT:CreateGlyphCached(24)
        debugLog(tostring(cg.BoxHeight == math.ceil(cg.LineHeight) + 25))
        debugLog(tostring(cg:Measure("abc") > 0 and cg:Measure("abcdef") > cg:Measure("abc")))
        local lines = cg:WrapToLines("the quick brown fox jumps over the lazy dog", 120)
        debugLog(tostring(lines.Length > 1) .. "|" .. tostring(lines[0]:sub(1, 3)))
        local one = cg:WrapToLines("short", 1000)
        debugLog(tostring(one.Length) .. "|" .. one[0])
        debugLog(tostring(math.abs(cg:MeasureWrapped("the quick brown fox", 120)
            - ((cg:WrapToLines("the quick brown fox", 120).Length - 1) * cg.LineHeight + cg.BoxHeight)) < 1e-3))
        "#,
    );
    let lines = logs(&world);
    assert!(
        lines.contains(&"true".to_string()),
        "box height and measure: {lines:?}"
    );
    assert!(
        lines.contains(&"true|the".to_string()),
        "wrapping breaks at spaces: {lines:?}"
    );
    assert!(
        lines.contains(&"1|short".to_string()),
        "a wide width keeps one line: {lines:?}"
    );
    assert!(
        lines.iter().filter(|l| *l == "true").count() >= 2,
        "MeasureWrapped matches the layout: {lines:?}"
    );
}

#[test]
fn get_text_is_ink_plus_fifty_and_the_same_handle_each_time() {
    let tree = tree_with_font("text-gettext");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local tx = TEXT:Create(24)
        local cg = TEXT:CreateGlyphCached(24)
        local h = tx:GetText("Hello")
        debugLog(tostring(h.Loaded) .. "," .. tostring(h.Width == math.ceil(cg:Measure("Hello")) + 50))
        debugLog(tostring(h.Height == cg.BoxHeight))
        debugLog(tostring(rawequal(h, tx:GetText("Hello"))) .. "," .. tostring(rawequal(h, tx:GetText("World"))))
        local s = h:GetScale()
        debugLog(tostring(s.X == 1 and s.Y == 1))
        "#,
    );
    let lines = logs(&world);
    assert_eq!(lines[0], "true,true", "{lines:?}");
    assert_eq!(lines[1], "true", "{lines:?}");
    assert_eq!(
        lines[2], "true,false",
        "the cache returns one handle per string: {lines:?}"
    );
    assert_eq!(
        lines[3], "true",
        "an unsquished text has scale 1: {lines:?}"
    );
}

#[test]
fn get_text_squishes_its_draw_scale_to_max_width() {
    let tree = tree_with_font("text-squish");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local t = TEXT:Create(24):GetText("A very long title that will not fit", false, 60)
        local s = t:GetScale()
        debugLog(tostring(math.abs(s.X - 60 / t.Width) < 1e-6) .. "," .. tostring(s.Y == 1) .. "," .. tostring(t.Width > 60))
        "#,
    );
    assert_eq!(logs(&world)[0], "true,true,true");
}

#[test]
fn vertical_text_stacks_one_cell_per_character_and_squishes_its_height() {
    let tree = tree_with_font("text-vertical");
    let world = tree.world();
    tree.stage(
        &world,
        "s",
        r#"
        local tx = TEXT:Create(24)
        local cg = TEXT:CreateGlyphCached(24)
        local v = tx:GetVerticalText("ABC")
        -- cells are one BoxHeight tall and overlap by the 25 px bottom padding; columns as wide as the widest
        debugLog(tostring(v.Height == 3 * (cg.BoxHeight - 25)))
        debugLog(tostring(v.Width == math.ceil(math.max(cg:Measure("A"), cg:Measure("B"), cg:Measure("C")) + 50)))
        local squished = tx:GetVerticalText("ABC", false, 40)
        local s = squished:GetScale()
        debugLog(tostring(math.abs(s.Y - 40 / squished.Height) < 1e-6) .. "," .. tostring(s.X == 1))
        debugLog(tostring(rawequal(v, tx:GetVerticalText("ABC"))) .. "," .. tostring(rawequal(v, tx:GetText("ABC"))))
        "#,
    );
    let lines = logs(&world);
    assert_eq!(lines[0], "true", "{lines:?}");
    assert_eq!(lines[1], "true", "{lines:?}");
    assert_eq!(lines[2], "true,true", "{lines:?}");
    assert_eq!(
        lines[3], "true,false",
        "vertical and horizontal handles are cached apart: {lines:?}"
    );
}

/// `CFontRenderer.DrawText_V` (OpenTaiko 0.7.0.7): one upright cell per character, the cells
/// centred in a column as wide as the widest and stacked at the ink line height, the block
/// squashed on Y alone into the max height (`TitleTextureKey.GenerateTitleTextureTate`).
/// The rotation and correction lists are never set in 0.7.0.7, so Latin letters are not turned.
#[test]
fn vertical_text_is_upright_cells_stacked_at_the_body_height() {
    let tree = tree_with_font("text-vertical-upright");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local tx = TEXT:Create(67)
        local cg = TEXT:CreateGlyphCached(67)
        local title = "Dan AtStart"
        local step = cg.BoxHeight - 25
        local widest = 0
        for i = 1, #title do
            widest = math.max(widest, cg:Measure(title:sub(i, i)))
        end
        local v = tx:GetVerticalText(title, true, 300)
        debugLog(tostring(v.Height == #title * step))
        debugLog(tostring(v.Width == math.ceil(widest + 50)))
        local s = v:GetScale()
        debugLog(tostring(math.abs(s.Y - 300 / v.Height) < 1e-6) .. "," .. tostring(s.X == 1))
        local jp = tx:GetVerticalText("例段", true, 300)
        debugLog(tostring(jp.Height == 2 * step) .. "," .. tostring(jp:GetScale().Y == 1))
        local h = tx:GetText(title)
        debugLog(tostring(h.Height == cg.BoxHeight) .. "," .. tostring(h:GetScale().X == 1 and h:GetScale().Y == 1))
        function draw()
            tx:GetVerticalText("W"):Draw(0, 0)
        end
        "#,
    );
    let lines = logs(&world);
    assert_eq!(lines[0], "true", "one cell per character: {lines:?}");
    assert_eq!(
        lines[1], "true",
        "the column is as wide as the widest cell: {lines:?}"
    );
    assert_eq!(
        lines[2], "true,true",
        "only Y is squashed, to the max height: {lines:?}"
    );
    assert_eq!(
        lines[3], "true,true",
        "a two-character title fits, unsquashed: {lines:?}"
    );
    assert_eq!(
        lines[4], "true,true",
        "horizontal text keeps its scale: {lines:?}"
    );

    // A one-character vertical "W": an upright cell is wider than it is tall; a
    // character turned 90 degrees would be taller than wide.
    let (w, h) = (240usize, 220usize);
    let mut pixels = vec![0u32; w * h];
    let mut frame = Frame::new(&mut pixels, w, h);
    world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (w, 0, h, 0);
    for y in 0..h {
        for x in 0..w {
            if pixels[y * w + x] != 0 {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    assert!(max_x >= min_x && max_y >= min_y, "the W draws");
    assert!(
        max_x - min_x + 1 > max_y - min_y + 1,
        "a Latin character stays upright ({} wide, {} tall), not turned",
        max_x - min_x + 1,
        max_y - min_y + 1
    );
}

#[test]
fn glyph_draw_lays_the_box_out_at_its_position() {
    let tree = tree_with_font("text-draw");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local cg = TEXT:CreateGlyphCached(24)
        function draw()
            local right = cg:Draw("Hi", 10, 10, nil, nil, 1.0, 1.0, 0, "topleft")
            debugLog(tostring(math.abs(right - (10 + cg:Measure("Hi") + 50)) < 1e-3))
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(logs(&world)[0], "true");
    let drawn = |x: usize, y: usize| pixels[y * W + x] != 0;
    assert!(
        (0..W).any(|x| (0..H).any(|y| drawn(x, y))),
        "the text draws something"
    );
    assert!(
        (0..W).all(|x| !drawn(x, 9) && !drawn(x, 0)),
        "nothing above the box top at y = 10"
    );
    assert!(
        (0..H).all(|y| !drawn(9, y)),
        "nothing left of x = 10 (the box's left edge)"
    );
}

#[test]
fn wrapped_draw_returns_the_measured_height() {
    let tree = tree_with_font("text-wrapped");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local cg = TEXT:CreateGlyphCached(16)
        local text = "the quick brown fox jumps over the lazy dog"
        function draw()
            local h = cg:DrawWrapped(text, 4, 4, 120, nil, nil, 1.0, 1.0, 1.0)
            debugLog(tostring(math.abs(h - cg:MeasureWrapped(text, 120)) < 1e-3))
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert_eq!(logs(&world)[0], "true");
    assert!(pixels.iter().any(|p| *p != 0));
}

#[test]
fn set_clip_y_cuts_every_following_draw_to_the_band() {
    let tree = tree_with_font("text-clip");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local cg = TEXT:CreateGlyphCached(24)
        function draw()
            cg:SetClipY(0, 5)
            cg:Draw("Hi", 10, 10)
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert!(
        pixels.iter().all(|p| *p == 0),
        "a band above the text clips it away"
    );
}

/// The ink's bounding box (x0, y0, x1, y1) of the non-transparent pixels.
fn ink_box(pixels: &[u32]) -> (usize, usize, usize, usize) {
    let (mut x0, mut y0, mut x1, mut y1) = (W, H, 0, 0);
    for y in 0..H {
        for x in 0..W {
            if pixels[y * W + x] != 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0, y0, x1, y1)
}

#[test]
fn rotated_glyph_text_turns_the_block_about_its_anchor() {
    // LuaGlyphText.Draw's rotationDeg: the block is turned about (x, y) (LuaGlyphText.cs:343-401).
    let tree = tree_with_font("text-rotate");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local cg = TEXT:CreateGlyphCached(24)
        function draw()
            cg:Draw("MMMM", 120, 60, nil, nil, 1, 1, 0, "center")
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    let (x0, y0, x1, y1) = ink_box(&pixels);
    assert!(
        x1 - x0 > y1 - y0,
        "upright text is wider than tall: {:?}",
        (x0, y0, x1, y1)
    );

    let stage = tree.stage(
        &world,
        "s",
        r#"
        local cg = TEXT:CreateGlyphCached(24)
        function draw()
            cg:Draw("MMMM", 120, 60, nil, nil, 1, 1, 0, "center", 0, 90)
        end
        "#,
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    let (x0, y0, x1, y1) = ink_box(&pixels);
    assert!(
        y1 - y0 > x1 - x0,
        "a 90 degree turn makes it taller than wide: {:?}",
        (x0, y0, x1, y1)
    );
    assert!(
        x1 < W && y1 < H,
        "the turned block stays inside the frame: {:?}",
        (x0, y0, x1, y1)
    );
}
