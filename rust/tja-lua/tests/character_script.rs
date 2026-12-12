//! CharaScript.lua through `CHARACTER` handles (api/character_script.rs). The default script runs
//! for a character folder without its own script: it loads `Menu_Loop/<n>.png` frames and draws
//! them at the anchor the stage asks for. A folder with no art stays invalid and draws nothing.

mod common;

use std::fs;
use std::rc::Rc;

use common::{logs, write_png, Tree};
use tja_lua::{StageHandle, World};
use tja_render::Frame;

const W: usize = 320;
const H: usize = 240;
const FRAME_W: usize = 40;
const FRAME_H: usize = 60;

/// A character folder with the art `has_art` accepts and two menu frames for the default script.
fn character(tree: &Tree, folder: &str) {
    let dir = tree.global().join("Characters").join(folder);
    let red: Vec<u8> = (0..FRAME_W * FRAME_H)
        .flat_map(|_| [255u8, 0, 0, 255])
        .collect();
    for rel in ["Normal/0.png", "Menu_Loop/0.png", "Menu_Loop/1.png"] {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, FRAME_W as u32, FRAME_H as u32, &red);
    }
}

fn draw(world: &Rc<World>, stage: &StageHandle, pixels: &mut [u32]) {
    let mut frame = Frame::new(pixels, W, H);
    world.scope_frame(&mut frame, || {
        stage.borrow_mut().draw_frame();
    });
}

/// The bounding box of the drawn pixels, `(x0, y0, x1, y1)` exclusive, or `None` when nothing drew.
fn drawn_box(pixels: &[u32]) -> Option<(usize, usize, usize, usize)> {
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for (i, p) in pixels.iter().enumerate() {
        if *p == 0 {
            continue;
        }
        let (x, y) = (i % W, i / W);
        found = Some(match found {
            None => (x, y, x + 1, y + 1),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
        });
    }
    found
}

fn stage_script(folder: &str) -> String {
    format!(
        r#"
        local chara = CHARACTER:CreateCharacter("{folder}")
        debugLog("valid|" .. tostring(chara.IsValid))
        chara:LoadAnimation(CHARACTER.ANIM_MENU_NORMAL)
        debugLog("available|" .. tostring(chara:AvailableAnimation(CHARACTER.ANIM_MENU_NORMAL)))
        local size = chara:GetAnimationSize(CHARACTER.ANIM_MENU_NORMAL)
        debugLog("size|" .. tostring(size.X > 0 and size.Y > 0))
        function draw()
            chara:Update(CHARACTER.ANIM_MENU_NORMAL, true)
            chara:DrawAtAnchor(100, 200, CHARACTER.ANIM_MENU_NORMAL, "bottom", 1.0, 1.0, 255)
        end
        "#
    )
}

/// The skin pack's own `CharaScript.lua` (the asset default) from the PC reference
/// tree named by `TJAPOCKET_PC_REFERENCE_DIR`. The tests skip when it is not set.
fn default_chara_script() -> std::path::PathBuf {
    std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join("CharaScript.lua")
}

#[test]
fn default_script_draws_the_menu_frames_at_the_anchor() {
    let source = default_chara_script();
    if !source.is_file() {
        eprintln!("skipped: {} is not present", source.display());
        return;
    }
    let tree = Tree::new("chara-default");
    // The asset default sits at the content root above Global (api/character_script.rs).
    fs::copy(source, tree.path("CharaScript.lua")).unwrap();
    character(&tree, "TestChara");
    let world = tree.world();
    let stage = tree.stage(&world, "s", &stage_script("TestChara"));
    let lines = logs(&world);
    assert!(
        lines.contains(&"valid|true".to_string()),
        "the folder with art is valid: {lines:?}"
    );
    assert!(
        lines.contains(&"available|true".to_string()),
        "the default script loads the menu animation: {lines:?}"
    );
    assert!(
        lines.contains(&"size|true".to_string()),
        "getDrawSize reports the frame size: {lines:?}"
    );

    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    let (x0, y0, x1, y1) = drawn_box(&pixels).expect("the character draws something");
    // Bottom-anchored at (100, 200): the frame spans about x 80..120. The menu motion bobs the
    // sprite upward by up to about 30 px, so the top may sit above 140 (observed 110 at t=0).
    assert!(x0 >= 70 && x1 <= 130, "horizontal placement: {x0}..{x1}");
    assert!(y1 <= 205 && y0 >= 100, "vertical placement: {y0}..{y1}");
    let errors: Vec<String> = logs(&world)
        .into_iter()
        .filter(|l| l.contains("error"))
        .collect();
    assert!(
        errors.is_empty(),
        "no script errors while drawing: {errors:?}"
    );
}

#[test]
fn the_embedded_default_script_draws_when_no_chara_script_exists() {
    // CLuaCharacterScript.cs:152: DefaultScript stands in when the skin, Global and the content root have no
    // CharaScript.lua. Without it the character has no draw function and silently never appears.
    let tree = Tree::new("chara-embedded-default");
    character(&tree, "TestChara");
    let world = tree.world();
    let stage = tree.stage(&world, "s", &stage_script("TestChara"));
    let lines = logs(&world);
    assert!(
        lines.contains(&"available|true".to_string()),
        "the embedded default loads the menu animation: {lines:?}"
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert!(
        drawn_box(&pixels).is_some(),
        "the embedded default draws the character"
    );
}

#[test]
fn a_missing_animation_loads_its_alternative_as_the_c_character_does() {
    // CCharacter.LoadAnimation (CCharacter.cs:186-189) resolves Result/Clear -> Game/Clear -> Game/Normal and loads
    // the first that exists. A character with Clear art but no Result_Clear must therefore draw Result/Clear.
    let source = default_chara_script();
    if !source.is_file() {
        eprintln!("skipped: {} is not present", source.display());
        return;
    }
    let tree = Tree::new("chara-alternative");
    fs::copy(source, tree.path("CharaScript.lua")).unwrap();
    let dir = tree.global().join("Characters").join("Alt");
    let red: Vec<u8> = (0..FRAME_W * FRAME_H)
        .flat_map(|_| [255u8, 0, 0, 255])
        .collect();
    for rel in ["Normal/0.png", "Clear/0.png"] {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, FRAME_W as u32, FRAME_H as u32, &red);
    }
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "s",
        r#"
        local chara = CHARACTER:CreateCharacter("Alt")
        debugLog("valid|" .. tostring(chara.IsValid))
        chara:LoadAnimation(CHARACTER.ANIM_RESULT_CLEAR)
        debugLog("gameclear|" .. tostring(chara:AvailableAnimation(CHARACTER.ANIM_GAME_CLEAR)))
        debugLog("normal|" .. tostring(chara:AvailableAnimation(CHARACTER.ANIM_GAME_NORMAL)))
        debugLog("available|" .. tostring(chara:AvailableAnimation(CHARACTER.ANIM_RESULT_CLEAR)))
        function draw()
            chara:Update(CHARACTER.ANIM_RESULT_CLEAR, true)
            chara:DrawAtAnchor(100, 200, CHARACTER.ANIM_RESULT_CLEAR, "bottom", 1.0, 1.0, 255)
        end
        "#,
    );
    let lines = logs(&world);
    assert!(
        lines.contains(&"available|true".to_string()),
        "Result/Clear resolves to the loaded Clear art: {lines:?}"
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert!(drawn_box(&pixels).is_some(), "the resolved animation draws");
}

#[test]
fn a_folder_without_art_is_invalid_and_draws_nothing() {
    let tree = Tree::new("chara-missing");
    let world = tree.world();
    let stage = tree.stage(&world, "s", &stage_script("NoSuchCharacter"));
    let lines = logs(&world);
    assert!(
        lines.contains(&"valid|false".to_string()),
        "a missing folder is not valid: {lines:?}"
    );
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert!(
        drawn_box(&pixels).is_none(),
        "nothing is drawn for an invalid character"
    );
}

#[test]
fn a_character_script_error_is_reported_and_does_not_draw() {
    let tree = Tree::new("chara-broken");
    character(&tree, "Broken");
    tree.write(
        "global/Characters/Broken/CharaScript.lua",
        "error('boom in CharaScript')\n",
    );
    let world = tree.world();
    let stage = tree.stage(&world, "s", &stage_script("Broken"));
    let mut pixels = vec![0u32; W * H];
    draw(&world, &stage, &mut pixels);
    assert!(
        drawn_box(&pixels).is_none(),
        "a crashed character script draws nothing"
    );
    assert!(
        world.notice_count() > 0,
        "the crash is reported to the notice list"
    );
}
