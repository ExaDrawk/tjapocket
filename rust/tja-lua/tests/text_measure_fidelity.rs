//! `TEXT:CreateGlyphCached(size):Measure(text)` of the Open-World Memories font (MPLUSRounded1c-Medium, the skin's
//! SkinConfig.ini), for the per-song values of results_dan's tiles (Script.lua:267-304): the widths the marquee
//! branch decides on. The skin's font and config are copied into a temporary tree; the repository is not changed.
//! The test prints the Pocket widths; the comparison with the 0.7.0.7 model is done in the notes (fontTools with the
//! font's hmtx and GPOS kern). Skipped when the skin is not present.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{logs, Tree};

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}
fn owm_skin() -> PathBuf {
    pc_reference_dir()
        .join("System")
        .join("Open-World Memories")
}
const FONT: &str = "Fonts/MPLUSRounded1c-Medium.ttf";

const SCRIPT: &str = r#"
local f = TEXT:CreateGlyphCached(28)
local texts = { "64", "15", "2", "\u{00B7}", "64\u{00B7}15\u{00B7}2" }
for _, t in ipairs(texts) do
    debugLog("MEASURE " .. t .. " " .. string.format("%.3f", f:Measure(t)))
end
"#;

#[test]
fn tile_value_widths_of_the_owm_font() {
    let skin = owm_skin();
    if !skin.join(FONT).is_file() || !skin.join("SkinConfig.ini").is_file() {
        eprintln!("skip: the Open-World Memories font or SkinConfig.ini is not present");
        return;
    }
    let tree = Tree::new("text-measure");
    fs::copy(
        skin.join("SkinConfig.ini"),
        tree.skin().join("SkinConfig.ini"),
    )
    .unwrap();
    fs::create_dir_all(tree.skin().join("Fonts")).unwrap();
    fs::copy(skin.join(FONT), tree.skin().join(FONT)).unwrap();
    let world = tree.world();
    let stage = tree.stage(&world, "measure", SCRIPT);
    stage.borrow_mut().activate();
    let mut pixels = vec![0u32; 1920 * 1080];
    world.scope_frame(&mut tja_render::Frame::new(&mut pixels, 1920, 1080), || {
        stage.borrow_mut().draw_frame()
    });
    let lines: Vec<String> = logs(&world)
        .into_iter()
        .filter(|l| l.starts_with("MEASURE "))
        .collect();
    for line in &lines {
        eprintln!("{line}");
    }
    assert_eq!(lines.len(), 5, "the stage must log five widths: {lines:?}");
}
