//! The gameplay character of an old-format skin character (Nijiiro 0): the canonical route of 0.7.0.7 against the
//! Rust legacy draw (`GameSkin::draw_gameplay_characters`).
//!
//! The canonical route: CActImplCharacter sets `dbDuration = msPerGameBeatAbs` and calls `Update()` every frame,
//! then `CharacterControllers[i].Draw(Game_Chara_X[0], Game_Chara_Y[0], scale, scale, 255, White)` (CActImplCharacter.cs:
//! 137-139, 430-447), which is `CCharacterLua` -> the folder's CharaScript (or the default one). Here that route is the
//! Lua stage below, through the `CHARACTER` handle. The character is 1P at (0, 0), beat 500 ms (120 BPM), 4 beats per
//! loop (`Game_Chara_Beat_Normal=4`). Both routes run on the same timeline at 60 fps.
//!
//! Skipped when the skin or the default CharaScript.lua is not present.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use common::{logs, write_png, Tree};
use tja_lua::api::character_script::{PerformanceCharacter, Play};
use tja_lua::api::color::{palette_entry, set_palette_slot};
use tja_lua::lifecycle::Stage;
use tja_lua::{Env, StageHandle, World};
use tja_render::Frame;
use tja_skin::GameSkin;

const W: usize = 1280;
const H: usize = 720;
const BPM: f64 = 120.0;
/// `Game_Chara_Scale` (CSkin.cs:6949, the default; neither skin's SkinConfig sets it).
const GAME_CHARA_SCALE: f64 = 0.8;
const FRAMES: usize = 241; // 0..=4 s at 60 fps
const DOWN: usize = 8; // the alignment search compares frames at 1/8 scale

fn skin_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro")
}

fn default_script() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("CharaScript.lua")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The canonical per-frame calls of CActImplCharacter for one 1P character in gameplay.
fn stage_script(beat_ms: f64) -> String {
    format!(
        r#"
        local chara = CHARACTER:CreateCharacter("Nijiiro0")
        chara:LoadAnimation(CHARACTER.ANIM_GAME_NORMAL)
        function draw()
            chara:SetAnimationDuration(CHARACTER.ANIM_GAME_NORMAL, {beat_ms})
            chara:Update(CHARACTER.ANIM_GAME_NORMAL, true)
            chara:Draw(0, 0, CHARACTER.ANIM_GAME_NORMAL, {GAME_CHARA_SCALE}, {GAME_CHARA_SCALE}, 255)
        end
        "#
    )
}

fn lua_frame(world: &Rc<World>, stage: &StageHandle, ms: f64, pixels: &mut [u32]) {
    world.set_time(ms.round() as i64, 1.0 / 60.0);
    pixels.fill(0);
    let mut frame = Frame::new(pixels, W, H);
    world.scope_frame(&mut frame, || {
        stage.borrow_mut().draw_frame();
    });
}

fn legacy_frame(skin: &mut GameSkin, ms: f64, pixels: &mut [u32]) {
    pixels.fill(0);
    skin.draw_gameplay_characters(
        &mut Frame::new(pixels, W, H),
        1.0,
        ms,
        0.0,
        false,
        BPM as f32,
        false,
    );
}

/// Mean absolute difference per channel over the whole frame.
fn difference(a: &[u32], b: &[u32]) -> f64 {
    let channel = |p: u32| {
        [
            ((p >> 16) & 0xFF) as f64,
            ((p >> 8) & 0xFF) as f64,
            (p & 0xFF) as f64,
        ]
    };
    let mut sum = 0.0;
    for (x, y) in a.iter().zip(b) {
        let (cx, cy) = (channel(*x), channel(*y));
        sum += (cx[0] - cy[0]).abs() + (cx[1] - cy[1]).abs() + (cx[2] - cy[2]).abs();
    }
    sum / (3.0 * a.len() as f64)
}

/// The box of the drawn pixels `(x0, y0, x1, y1)`, exclusive at the far side; `None` when nothing is drawn.
fn bounds(pixels: &[u32]) -> Option<(usize, usize, usize, usize)> {
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for (i, p) in pixels.iter().enumerate() {
        if *p & 0x00FF_FFFF == 0 {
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

/// A frame over black as PNG, for looking at it.
fn save(path: &Path, pixels: &[u32]) {
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| {
            [
                ((p >> 16) & 0xFF) as u8,
                ((p >> 8) & 0xFF) as u8,
                (p & 0xFF) as u8,
                255,
            ]
        })
        .collect();
    write_png(path, W as u32, H as u32, &rgba);
}

/// The frame at 1/DOWN scale, as the sum of the channels per block (for the alignment search).
fn downscale(pixels: &[u32]) -> Vec<f64> {
    let (w, h) = (W / DOWN, H / DOWN);
    let mut out = vec![0.0; w * h];
    for y in 0..H {
        for x in 0..W {
            let p = pixels[y * W + x];
            let v = f64::from((p >> 16) & 0xFF) + f64::from((p >> 8) & 0xFF) + f64::from(p & 0xFF);
            out[(y / DOWN) * w + x / DOWN] += v;
        }
    }
    out.iter_mut().for_each(|v| *v /= (DOWN * DOWN) as f64);
    out
}

fn small_difference(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / a.len() as f64
}

/// The canonical draw of the 1P character at frame `ms` (CActImplCharacter.cs:430-447): the character folder is
/// `folder` (a copy of the Nijiiro 0 art), the theme is `THEME:GetResolution`, and `(x, y)` / `scale` are the
/// `Game_Chara_X[0]`, `Game_Chara_Y[0]` and `Game_Chara_Scale` the skin gives.
fn canonical_pixels(theme: (u32, u32), x: f64, y: f64, scale: f64, ms: f64) -> Vec<u32> {
    let source = default_script();
    let tree = Tree::new(&format!("chara-theme-{}x{}-{x}-{y}", theme.0, theme.1));
    fs::copy(&source, tree.path("CharaScript.lua")).unwrap();
    copy_dir(
        &skin_dir().join("Graphics/11_Characters/0"),
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    let mut env = Env::new(tree.skin());
    env.global_dir = Some(tree.global());
    env.resolution = theme;
    let world = World::new(env);
    let script = format!(
        r#"
        local chara = CHARACTER:CreateCharacter("Nijiiro0")
        chara:LoadAnimation(CHARACTER.ANIM_GAME_NORMAL)
        function draw()
            chara:SetAnimationDuration(CHARACTER.ANIM_GAME_NORMAL, {beat})
            chara:Update(CHARACTER.ANIM_GAME_NORMAL, true)
            chara:Draw({x}, {y}, CHARACTER.ANIM_GAME_NORMAL, {scale}, {scale}, 255)
        end
        "#,
        beat = 60_000.0 / BPM,
    );
    tree.write("skin/Modules/Stages/theme/Script.lua", &script);
    let stage = Stage::load(
        &world,
        "theme",
        tree.skin().join("Modules/Stages/theme"),
        false,
    );
    let mut pixels = vec![0u32; theme.0 as usize * theme.1 as usize];
    world.set_time(ms.round() as i64, 1.0 / 60.0);
    let mut frame = Frame::new(&mut pixels, theme.0 as usize, theme.1 as usize);
    world.scope_frame(&mut frame, || {
        stage.borrow_mut().draw_frame();
    });
    pixels
}

fn box_of(pixels: &[u32], width: usize) -> Option<(usize, usize, usize, usize)> {
    pixels
        .iter()
        .enumerate()
        .filter(|(_, p)| **p & 0x00FF_FFFF != 0)
        .fold(
            None,
            |found: Option<(usize, usize, usize, usize)>, (i, _)| {
                let (x, y) = (i % width, i / width);
                Some(match found {
                    None => (x, y, x + 1, y + 1),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
                })
            },
        )
}

/// The performer (what the gameplay host calls): the Nijiiro art at the OWM placement draws the same box as the canonical
/// stage above; the `00 - None` folder (no art) draws nothing (i).
#[test]
fn performance_character_draws_the_owm_placement_and_nothing_for_none() {
    if !default_script().is_file()
        || !skin_dir()
            .join("Graphics/11_Characters/0/CharaConfig.txt")
            .is_file()
    {
        eprintln!("skip: the Nijiiro character or the default CharaScript.lua is not present");
        return;
    }
    let tree = Tree::new("performance-character");
    fs::copy(default_script(), tree.path("CharaScript.lua")).unwrap();
    copy_dir(
        &skin_dir().join("Graphics/11_Characters/0"),
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    // the built-in "00 - None" folder: metadata only, no art
    fs::create_dir_all(tree.global().join("Characters").join("00 - None")).unwrap();
    fs::write(
        tree.global()
            .join("Characters")
            .join("00 - None")
            .join("Metadata.json"),
        "{}",
    )
    .unwrap();
    let mut env = Env::new(tree.skin());
    env.global_dir = Some(tree.global());
    env.resolution = (1920, 1080);
    let world = World::new(env);
    let hero = PerformanceCharacter::open(
        &world,
        "Nijiiro0",
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    let none = PerformanceCharacter::open(
        &world,
        "00 - None",
        &tree.global().join("Characters").join("00 - None"),
    );
    assert!(
        hero.available("Game/Normal"),
        "the Nijiiro character has the normal loop"
    );
    assert!(
        !none.available("Game/Normal"),
        "a folder without art has no animation"
    );

    let play = |animation: &'static str, looping: bool, reset: bool| Play {
        animation,
        looping,
        action: false,
        reset_counter: reset,
        beat_ms: 60_000.0 / BPM,
        delta_ms: 1000.0 / 60.0,
        x: 250.0,
        y: 276.0,
        scale: GAME_CHARA_SCALE as f32,
    };
    let mut pixels = vec![0u32; 1920 * 1080];
    world.scope_frame(&mut Frame::new(&mut pixels, 1920, 1080), || {
        hero.play(&play("Game/Normal", true, false))
    });
    assert_eq!(
        box_of(&pixels, 1920),
        Some((121, 77, 377, 276)),
        "the placement of the canonical route"
    );

    let mut empty = vec![0u32; 1920 * 1080];
    world.scope_frame(&mut Frame::new(&mut empty, 1920, 1080), || {
        none.play(&play("Game/Normal", true, false))
    });
    assert_eq!(
        box_of(&empty, 1920),
        None,
        "a folder without art draws nothing"
    );
}

/// CCharacterController.Draw passes `PaletteManager.GetEffectivePalette(iPlayer)` as the gradient map (cs:58): the 1P
/// slot's map changes the pixels the performer draws.
#[test]
fn performance_character_is_drawn_with_the_player_palette() {
    if !default_script().is_file()
        || !skin_dir()
            .join("Graphics/11_Characters/0/CharaConfig.txt")
            .is_file()
    {
        eprintln!("skip: the Nijiiro character or the default CharaScript.lua is not present");
        return;
    }
    let tree = Tree::new("performance-palette");
    fs::copy(default_script(), tree.path("CharaScript.lua")).unwrap();
    copy_dir(
        &skin_dir().join("Graphics/11_Characters/0"),
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    let mut env = Env::new(tree.skin());
    env.global_dir = Some(tree.global());
    env.resolution = (1920, 1080);
    let world = World::new(env);
    let hero = PerformanceCharacter::open(
        &world,
        "Nijiiro0",
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    let play = Play {
        animation: "Game/Normal",
        looping: true,
        action: false,
        reset_counter: false,
        beat_ms: 60_000.0 / BPM,
        delta_ms: 1000.0 / 60.0,
        x: 250.0,
        y: 276.0,
        scale: GAME_CHARA_SCALE as f32,
    };
    let draw = || {
        let mut pixels = vec![0u32; 1920 * 1080];
        world.scope_frame(&mut Frame::new(&mut pixels, 1920, 1080), || {
            hero.play(&play)
        });
        pixels
    };
    let plain = draw();
    let stops = [(0.0, 1.0, 0.0, 0.0, 1.0), (1.0, 0.0, 0.0, 1.0, 1.0)];
    set_palette_slot(&world, 0, palette_entry(&world, &stops, 1.0));
    let tinted = draw();
    assert_ne!(
        plain, tinted,
        "the player's gradient map is the one the character draws with"
    );
    assert!(box_of(&tinted, 1920).is_some());
}

#[test]
fn canonical_placement_of_the_one_player_character_by_theme() {
    if !default_script().is_file()
        || !skin_dir()
            .join("Graphics/11_Characters/0/CharaConfig.txt")
            .is_file()
    {
        eprintln!("skip: the Nijiiro character or the default CharaScript.lua is not present");
        return;
    }
    // Open-World Memories (SkinConfig Resolution=1920,1080; GameConfig.ini Game_Chara_X=250,250, Y=276,1080, Scale=0.8)
    let owm = canonical_pixels((1920, 1080), 250.0, 276.0, 0.8, 0.0);
    eprintln!(
        "OWM 1P canonical box at 0 ms (1920x1080): {:?}",
        box_of(&owm, 1920)
    );
    let owm_frames: Vec<Option<(usize, usize, usize, usize)>> = (0..6)
        .map(|k| {
            box_of(
                &canonical_pixels((1920, 1080), 250.0, 276.0, 0.8, k as f64 * 250.0),
                1920,
            )
        })
        .collect();
    eprintln!("OWM 1P canonical boxes at 0, 250, ... 1250 ms: {owm_frames:?}");
    // the same character with the Nijiiro skin's values (SkinConfig Game_Chara_X=0,0, Y=0,537, no scale: default 0.8)
    let nijiiro = canonical_pixels((1280, 720), 0.0, 0.0, 0.8, 0.0);
    eprintln!(
        "Nijiiro-values canonical box at 0 ms (1280x720): {:?}",
        box_of(&nijiiro, 1280)
    );
}

#[test]
fn nijiiro_character_canonical_route_against_the_legacy_draw() {
    let source = default_script();
    if !skin_dir()
        .join("Graphics/11_Characters/0/CharaConfig.txt")
        .is_file()
        || !source.is_file()
    {
        eprintln!("skip: the Nijiiro character or the default CharaScript.lua is not present");
        return;
    }
    let tree = Tree::new("chara-gameplay");
    fs::copy(&source, tree.path("CharaScript.lua")).unwrap();
    copy_dir(
        &skin_dir().join("Graphics/11_Characters/0"),
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    // the theme resolution of the gameplay skin (`THEME:GetResolution`, which the default script scales its offsets by)
    let mut env = Env::new(tree.skin());
    env.global_dir = Some(tree.global());
    env.resolution = (W as u32, H as u32);
    let world = World::new(env);
    let beat_ms = 60_000.0 / BPM;
    tree.write(
        "skin/Modules/Stages/gameplay/Script.lua",
        &stage_script(beat_ms),
    );
    let stage = Stage::load(
        &world,
        "gameplay",
        tree.skin().join("Modules/Stages/gameplay"),
        false,
    );
    let mut skin = GameSkin::load(&skin_dir()).expect("the nijiiro skin loads");

    let step = 1000.0 / 60.0;
    let mut legacy_full = vec![0u32; W * H];
    let mut lua_full = vec![0u32; W * H];
    let mut legacy_small = Vec::with_capacity(FRAMES);
    let mut lua_small = Vec::with_capacity(FRAMES);
    let mut same_time = Vec::with_capacity(FRAMES);
    let mut lit = (0usize, 0usize);
    for k in 0..FRAMES {
        let ms = k as f64 * step;
        legacy_frame(&mut skin, ms, &mut legacy_full);
        lua_frame(&world, &stage, ms, &mut lua_full);
        same_time.push(difference(&legacy_full, &lua_full));
        if k == 0 {
            lit = (
                legacy_full.iter().filter(|p| **p != 0).count(),
                lua_full.iter().filter(|p| **p != 0).count(),
            );
        }
        legacy_small.push(downscale(&legacy_full));
        lua_small.push(downscale(&lua_full));
        if k == 0 || k == 60 {
            eprintln!(
                "frame {k}: legacy box {:?}, lua box {:?}",
                bounds(&legacy_full),
                bounds(&lua_full)
            );
            let dir = std::env::temp_dir().join("tja-chara-compare");
            fs::create_dir_all(&dir).unwrap();
            save(&dir.join(format!("legacy-{k:03}.png")), &legacy_full);
            save(&dir.join(format!("lua-{k:03}.png")), &lua_full);
        }
    }
    let errors: Vec<String> = logs(&world)
        .into_iter()
        .filter(|l| l.contains("error"))
        .collect();
    assert!(
        errors.is_empty(),
        "the canonical route reports errors: {errors:?}"
    );

    let mean = same_time.iter().sum::<f64>() / FRAMES as f64;
    let worst = same_time.iter().cloned().fold(0.0, f64::max);
    eprintln!("same-time difference over 4 s: mean {mean:.3}, worst {worst:.3} (lit pixels at 0 ms: legacy {}, lua {})", lit.0, lit.1);

    // phase: for a few legacy frames, the CharaScript frame that matches them best
    for k in [0usize, 30, 60, 90, 120] {
        let (best_k, best) = (0..FRAMES)
            .map(|j| (j, small_difference(&legacy_small[k], &lua_small[j])))
            .fold(
                (0, f64::MAX),
                |acc, (j, d)| if d < acc.1 { (j, d) } else { acc },
            );
        eprintln!("legacy frame {k} ({:.0} ms): best CharaScript frame {best_k} ({:.0} ms), reduced diff {best:.3}", k as f64 * step, best_k as f64 * step);
    }
}
