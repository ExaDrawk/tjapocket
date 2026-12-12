use super::*;
use std::path::{Path, PathBuf};
use tja_render::SceneState;

#[test]
fn current_world_all_seasonal_background_scripts_render() {
    let Some(root) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    for season in ["Spring", "Summer", "Fall", "Winter"] {
        let path = Path::new(&root)
            .join("Graphics/5_Game/5_Background/Dan/Up")
            .join(season)
            .join("Script.lua");
        let mut script = crate::lua::LuaScript::load(&path).unwrap();
        script
            .set_game_context(1, false, &[false], &[0.0], &[120.0])
            .unwrap();
        let mut textures = std::collections::HashMap::new();
        let mut pixels = vec![0; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        for commands in [
            script.init().unwrap(),
            script.update(0.016).unwrap(),
            script.draw().unwrap(),
        ] {
            script
                .draw_commands(&mut frame, &commands, 1.0, &mut textures)
                .unwrap();
        }
        assert!(
            pixels.iter().filter(|pixel| **pixel != 0).count() > 1920 * 100,
            "{season} is blank"
        );
    }
}
fn image(root: &Path, name: &str, w: u32, h: u32, color: [u8; 4]) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&color.repeat((w * h) as usize))
        .unwrap();
}
fn root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tja-compat-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("SkinConfig.ini"),"Resolution=1280,720\nGame_Notes_Size=130,130\nGame_Gauge_Rect=0,0,100,10\nGame_Gauge_X=200,200\nGame_Gauge_Y=20,20\nGame_Taiko_LevelChange_X=311,311\nGame_Taiko_LevelChange_Y=154,154\n").unwrap();
    image(&root, "Graphics/5_Game/Notes.png", 1690, 130, [0, 0, 0, 0]);
    root
}

#[test]
fn hit_explosion_path_uses_selected_then_first_pack_then_legacy() {
    let root = root("hit-explosion-path");
    let legacy = "Graphics/5_Game/10_Effects/Hit/Explosion.png";
    let first = "Graphics/5_Game/Notes Skin (Taiko)/1/Hit/Explosion.png";
    let selected = "Graphics/5_Game/Notes Skin (Taiko)/2/Hit/Explosion.png";
    image(&root, legacy, 7, 4, [1, 0, 0, 255]);
    assert_eq!(
        hit_effect_path(&root, Some(2), HitEffectTexture::Explosion),
        Some(root.join(legacy))
    );
    image(&root, first, 7, 2, [2, 0, 0, 255]);
    std::fs::create_dir_all(root.join("Graphics/5_Game/Notes Skin (Taiko)/2")).unwrap();
    assert_eq!(
        hit_effect_path(&root, Some(2), HitEffectTexture::Explosion),
        Some(root.join(first))
    );
    image(&root, selected, 7, 2, [3, 0, 0, 255]);
    assert_eq!(
        hit_effect_path(&root, Some(2), HitEffectTexture::Explosion),
        Some(root.join(selected))
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn fireworks_path_uses_selected_then_first_pack_then_legacy() {
    let root = root("fireworks-path");
    let legacy = "Graphics/5_Game/10_Effects/Hit/FireWorks.png";
    let first = "Graphics/5_Game/Notes Skin (Taiko)/1/Hit/FireWorks.png";
    let selected = "Graphics/5_Game/Notes Skin (Taiko)/2/Hit/FireWorks.png";
    image(&root, legacy, 7, 4, [1, 0, 0, 255]);
    assert_eq!(
        hit_effect_path(&root, Some(2), HitEffectTexture::Fireworks),
        Some(root.join(legacy))
    );
    image(&root, first, 7, 2, [2, 0, 0, 255]);
    std::fs::create_dir_all(root.join("Graphics/5_Game/Notes Skin (Taiko)/2")).unwrap();
    assert_eq!(
        hit_effect_path(&root, Some(2), HitEffectTexture::Fireworks),
        Some(root.join(first))
    );
    image(&root, selected, 7, 2, [3, 0, 0, 255]);
    assert_eq!(
        hit_effect_path(&root, Some(2), HitEffectTexture::Fireworks),
        Some(root.join(selected))
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn current_taiko_pack_maps_notes_rolls_balloons_and_target_without_other_skins() {
    let root = root("modern-note-pack");
    let pack = root.join("Graphics/5_Game/Notes Skin (Taiko)/1");
    let write = |name: &str, colors: &[[u8; 4]]| {
        std::fs::create_dir_all(&pack).unwrap();
        let file = std::fs::File::create(pack.join(name)).unwrap();
        let mut png = png::Encoder::new(file, colors.len() as u32, 1);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = colors.iter().flatten().copied().collect();
        png.write_header()
            .unwrap()
            .write_image_data(&bytes)
            .unwrap();
    };
    let colors = |base: u8, n: usize| {
        (0..n)
            .map(|i| [base + i as u8, 0, 0, 255])
            .collect::<Vec<_>>()
    };
    write("Notes.png", &colors(10, 6));
    write("Rolls.png", &colors(30, 6));
    write("Balloons.png", &colors(50, 7));
    write("HitCircle.png", &colors(70, 1));
    let packs = PackFiles {
        selected: Some(pack.clone()),
        fallback: Some(pack.clone()),
    };
    let (atlas, swap, adlib, kusu, fuse) = modern_taiko_atlas(&packs, (1, 1)).unwrap();
    let red = |texture: &Texture, x: usize| (texture.pixels[x] >> 16) & 255;
    assert_eq!((atlas.width, atlas.height), (13, 1));
    assert_eq!(
        (red(&atlas, 0), red(&atlas, 1), red(&atlas, 4)),
        (70, 10, 13)
    );
    assert_eq!(
        (
            red(&atlas, 5),
            red(&atlas, 10),
            red(&atlas, 11),
            red(&atlas, 12)
        ),
        (30, 35, 50, 51)
    );
    assert_eq!(red(&swap.unwrap(), 0), 14);
    assert_eq!(red(&adlib.unwrap(), 0), 15);
    assert_eq!(red(&kusu.unwrap(), 0), 52);
    assert_eq!(red(&fuse.unwrap(), 0), 54);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn current_world_all_note_and_judge_packs_load() {
    let Some(path) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    let root = Path::new(&path).join("Graphics/5_Game");
    for pack in 1..=4 {
        let notes = root.join("Notes Skin (Taiko)").join(pack.to_string());
        assert!(notes.is_dir(), "missing notes pack {pack}");
        let complete = ["Notes.png", "Rolls.png", "Balloons.png"]
            .iter()
            .all(|name| notes.join(name).is_file());
        if complete {
            let packs = PackFiles {
                selected: Some(notes.clone()),
                fallback: Some(notes.clone()),
            };
            assert!(
                modern_taiko_atlas(&packs, (1, 1)).is_ok(),
                "notes pack {pack} failed"
            );
        } else {
            // Pack 2 is an overlay pack: it supplies ChipEffect/Giant/Partner and
            // Definition.json while the core note sheets come from the skin default.
            assert!(
                notes.join("ChipEffect.png").is_file(),
                "overlay pack {pack} lost ChipEffect"
            );
            assert!(
                notes.join("Definition.json").is_file(),
                "overlay pack {pack} lost Definition"
            );
        }
        let judges = root.join("Judges Skin").join(pack.to_string());
        assert!(judges.is_dir(), "missing judge pack {pack}");
        assert!(
            judges.join("Judge.png").is_file(),
            "judge pack {pack} has no sheet"
        );
        let definition = std::fs::read(judges.join("Definition.json")).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&definition).unwrap();
        assert!(
            json.get("JudgeFrames")
                .and_then(serde_json::Value::as_u64)
                .is_some(),
            "judge pack {pack} has no JudgeFrames"
        );
    }
}

#[test]
fn selected_note_and_judge_packs_change_the_loaded_skin() {
    let Some(path) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    let dir = Path::new(&path);
    let scene = scene::SkinScene::load(dir, &[], 0).unwrap();
    let base = GameSkin::load_with_scene_packs(dir, &scene, Some(1), Some(1)).unwrap();
    let selected = GameSkin::load_with_scene_packs(dir, &scene, Some(3), Some(3)).unwrap();
    assert_ne!(
        base.notes.pixels, selected.notes.pixels,
        "notes pack 3 must change the atlas"
    );
    assert_ne!(
        base.judge.as_ref().map(|t| &t.pixels),
        selected.judge.as_ref().map(|t| &t.pixels),
        "judges pack 3 must change the judge sheet"
    );
}

#[test]
fn partial_pack_falls_back_to_the_first_same_skin_pack() {
    let root = root("partial-note-pack");
    let notes_root = root.join("Graphics/5_Game/Notes Skin (Taiko)");
    let pack1 = notes_root.join("1");
    let pack2 = notes_root.join("2");
    let write = |file: &std::path::Path, colors: &[[u8; 4]]| {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let out = std::fs::File::create(file).unwrap();
        let mut png = png::Encoder::new(out, colors.len() as u32, 1);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = colors.iter().flatten().copied().collect();
        png.write_header()
            .unwrap()
            .write_image_data(&bytes)
            .unwrap();
    };
    let colors = |base: u8, n: usize| {
        (0..n)
            .map(|i| [base + i as u8, 0, 0, 255])
            .collect::<Vec<_>>()
    };
    write(&pack1.join("Notes.png"), &colors(10, 6));
    write(&pack1.join("Rolls.png"), &colors(30, 6));
    write(&pack1.join("Balloons.png"), &colors(50, 4));
    write(&pack1.join("HitCircle.png"), &colors(70, 1));
    write(&pack2.join("ChipEffect.png"), &[[200, 0, 0, 255]]);
    let packs = PackFiles::for_pack(&notes_root, Some(2));
    assert_eq!(packs.selected.as_deref(), Some(pack2.as_path()));
    assert_eq!(packs.fallback.as_deref(), Some(pack1.as_path()));
    let (atlas, _, _, _, _) = modern_taiko_atlas(&packs, (1, 1)).unwrap();
    assert_eq!(
        (atlas.pixels[0] >> 16) & 255,
        70,
        "missing atlas file comes from pack 1"
    );
    assert_eq!(
        (packs.texture("ChipEffect.png").unwrap().pixels[0] >> 16) & 255,
        200,
        "a file present in pack 2 stays pack 2"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn judge_pack_does_not_fall_back_to_the_legacy_sheet() {
    let root = root("judge-pack-no-legacy");
    image(&root, "Graphics/5_Game/Judge.png", 10, 50, [255, 0, 0, 255]);
    assert!(GameSkin::load(&root).unwrap().judge.is_some());
    std::fs::create_dir_all(root.join("Graphics/5_Game/Judges Skin/1")).unwrap();
    assert!(GameSkin::load(&root).unwrap().judge.is_none());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn current_world_note_pack_loads_and_draws_gameplay_sprites() {
    let Some(path) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    let mut skin = GameSkin::load(Path::new(&path)).expect("current Open-World gameplay must load");
    assert_eq!(skin.notes.width, skin.notes_cell_w as usize * 13);
    assert_eq!(skin.judge_rows, 7);
    let flying = skin
        .flying_note_sprite(100.0, 1, 1.0)
        .expect("current pack's flying note must be drawn");
    assert_eq!(
        flying.source.1, 0,
        "current pack selects its flying row in Definition.json"
    );
    assert_eq!(
        skin.flying_note_sprite(100.0, 0, 1.0).unwrap().texture,
        GameplaySpriteTexture::Swap
    );
    for (column, source_column) in [(1, 0), (2, 1), (3, 2), (4, 3), (0, 4)] {
        let effect = skin.hit_effect_sprites(100.0, column, 1.0)[1]
            .expect("current pack's note flash must be drawn");
        assert_eq!(effect.source.0, source_column * skin.notes_cell_w as usize);
    }
    for (actual, name) in [
        (&skin.hit_bomb, "Bomb.png"),
        (&skin.hit_explosion, "Explosion.png"),
        (&skin.hit_explosion_big, "Explosion_Big.png"),
    ] {
        let expected = texture::from_file(
            &Path::new(&path)
                .join("Graphics/5_Game/Notes Skin (Taiko)/1/Hit")
                .join(name),
        )
        .unwrap();
        let actual = actual
            .as_ref()
            .expect("current pack's hit effect must load");
        assert_eq!(
            (actual.width, actual.height, &actual.pixels),
            (expected.width, expected.height, &expected.pixels)
        );
    }
    for big in [false, true] {
        for good in [false, true] {
            let impact = tja_render::HitImpactDraw {
                face_frame: None,
                small_frame: Some(0),
                big_frame: None,
                good,
                big,
                position_offset: (0.0, 0.0),
            };
            let command = skin.hit_impact_sprites(&impact, 1.0)[0].unwrap();
            assert_eq!(command.source, (0, usize::from(good) * 390, 390, 390));
        }
    }
    let pack = Path::new(&path).join("Graphics/5_Game/Notes Skin (Taiko)/1");
    for (actual, name) in [
        (&skin.roll_skin.frame, "Roll.png"),
        (&skin.roll_skin.balloon, "Balloon.png"),
        (&skin.roll_skin.fireworks, "Hit/FireWorks.png"),
        (&skin.roll_skin.fuse_frame, "Fuseroll/Fuse.png"),
        (&skin.roll_skin.fuse_number, "Fuseroll/Number_Fuse.png"),
        (
            &skin.roll_skin.kusudama_number,
            "Kusudama/Kusudama_Number.png",
        ),
    ] {
        let expected = texture::from_file(&pack.join(name)).unwrap();
        let actual = actual
            .as_ref()
            .expect("current pack's balloon asset must load");
        assert_eq!(
            (actual.width, actual.height, &actual.pixels),
            (expected.width, expected.height, &expected.pixels)
        );
    }
    let sheet = texture::from_file(&pack.join("Breaking.png")).unwrap();
    let h = sheet.height / 6;
    for (i, frame) in skin.roll_skin.breaking.iter().enumerate() {
        let frame = frame.as_ref().expect("balloon sheet frame must load");
        assert_eq!((frame.width, frame.height), (sheet.width, h));
        assert_eq!(
            frame.pixels,
            sheet.pixels[i * h * sheet.width..(i + 1) * h * sheet.width]
        );
    }
    let mut pixels = vec![0; 1920 * 1080];
    let mut frame = Frame::new(&mut pixels, 1920, 1080);
    skin.draw_dan_certificate_background(&mut frame, 1.0);
    let plate_pixel = 708 * 1920 + 1680;
    let background_pixel = frame.pixels[plate_pixel];
    skin.draw_dan_gameplay_plate_styled(
        &mut frame,
        1.0,
        "初段",
        0,
        tja_core::DanTickColor::WHITE,
        0.0,
    );
    assert_ne!(
        frame.pixels[plate_pixel], background_pixel,
        "Dan gameplay draws the authored plate"
    );
    for (kind, x) in [
        (NoteType::Don, 600.0),
        (NoteType::Kat, 820.0),
        (NoteType::DonBig, 1040.0),
        (NoteType::KatBig, 1260.0),
        (NoteType::Roll, 1480.0),
        (NoteType::Balloon, 1700.0),
    ] {
        let tail = matches!(kind, NoteType::Roll | NoteType::Balloon).then_some((x + 180.0, 250.0));
        let sprites = skin
            .note_sprite_commands(
                kind,
                0,
                (x, 250.0),
                tail,
                97.5,
                true,
                None,
                true,
                0.0,
                (0.0, 0.0),
            )
            .expect("note pack must provide the requested sprite");
        for sprite in sprites.into_iter().flatten() {
            assert!(skin.draw_gameplay_sprite(&mut frame, sprite));
        }
    }
    assert!(frame.pixels.iter().any(|p| *p != 0));
    if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
        let file =
            std::fs::File::create(Path::new(&output).join("latest-world-notes.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 1920, 1080);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let rgba: Vec<u8> = frame
            .pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }
}

#[test]
fn world_dan_background_runs_the_selected_skin_script() {
    for variable in ["TJA_POCKET_CURRENT_WORLD_SKIN", "TJA_POCKET_OLD_WORLD_SKIN"] {
        let Some(path) = std::env::var_os(variable) else {
            continue;
        };
        let mut skin = GameSkin::load(Path::new(&path)).unwrap();
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Dan\nLEVEL:1\n#START\n1111,\n#END",
            tja_core::ParseOptions::new("dan.tja"),
        )
        .unwrap();
        skin.configure_course(&song.courses[0]);
        assert!(
            skin.dan_background_active,
            "{variable}: dan background not selected"
        );
        assert!(skin
            .background_up_script
            .as_ref()
            .unwrap()
            .script_dir()
            .starts_with(Path::new(&path)));
        let mut pixels = vec![0; 1920 * 1080];
        assert!(
            skin.draw_script_background(
                &mut Frame::new(&mut pixels, 1920, 1080),
                1.0,
                16.0,
                0.0,
                false,
                120.0
            ),
            "{variable}: dan script failed"
        );
        assert!(
            pixels.iter().filter(|p| **p != 0).count() > 1920 * 100,
            "{variable}: dan background is blank"
        );
        if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
            let file = std::fs::File::create(
                Path::new(&output).join(format!("{variable}-dan-background.png")),
            )
            .unwrap();
            let mut encoder = png::Encoder::new(file, 1920, 1080);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let rgba: Vec<u8> = pixels
                .iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
                .collect();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&rgba)
                .unwrap();
        }
    }
}

#[test]
fn current_world_regular_background_runs_texture_object_scripts() {
    let Some(path) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    let root = Path::new(&path);
    let scene = scene::SkinScene::load(root, &["Field"], 0).unwrap();
    let mut skin = GameSkin::load_with_scene(root, &scene).unwrap();
    let mut pixels = vec![0; 1920 * 1080];
    assert!(skin.draw_script_background(
        &mut Frame::new(&mut pixels, 1920, 1080),
        1.0,
        16.0,
        0.0,
        false,
        120.0
    ));
    assert!(pixels.iter().filter(|p| **p != 0).count() > 1920 * 100);
}

#[test]
fn current_world_select_and_dan_result_use_the_selected_skin_assets() {
    let Some(path) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    let root = Path::new(&path);
    // 0.7's select screen is module-only: no Graphics/3_SongSelect at all.
    let mut select =
        crate::select::SelectSkin::load(root).expect("current Open-World select must load");
    let mut pixels = vec![0; 1920 * 1080];
    select.draw_animated(
        &mut Frame::new(&mut pixels, 1920, 1080),
        1.0,
        &[],
        0,
        0.0,
        crate::select::SelectAnimation::default(),
    );
    assert!(
        pixels.iter().filter(|pixel| **pixel != 0).count() > 1920 * 100,
        "current Open-World select must not be blank"
    );
    if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
        let file =
            std::fs::File::create(Path::new(&output).join("latest-world-select.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 1920, 1080);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let rgba: Vec<u8> = pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }

    let buttons = select
        .dan_challenge_buttons()
        .expect("current Open-World confirmation layout");
    assert_eq!(buttons.len(), 16);
    assert!(buttons
        .as_chunks::<4>()
        .0
        .iter()
        .zip(buttons.as_chunks::<4>().0.iter().skip(1))
        .all(|(left, right)| left[2] <= right[0]));
    let dan_select = crate::select::SpecialSelectMode::Dan;
    select.draw_special_stage(
        &mut Frame::new(&mut pixels, 1920, 1080),
        1.0,
        &[],
        0,
        dan_select,
        0.0,
        None,
        &[],
        &[],
    );
    let stage = texture::from_file(&root.join("Modules/Stages/dan_select/Textures/Background.png"))
        .unwrap();
    assert_eq!(
        pixels[0], stage.pixels[0],
        "Dan must use its own authored stage background"
    );
    select.draw_special_stage(
        &mut Frame::new(&mut pixels, 1920, 1080),
        1.0,
        &[],
        0,
        dan_select,
        0.0,
        Some(3),
        &[],
        &[],
    );
    assert_eq!(
        pixels[0], 0xFF5C4333,
        "the settled confirmation renders the skin's veil"
    );

    let mut result = crate::ResultSkin::load(root).expect("current Open-World result must load");
    let exams = vec![
        tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 1,
                individual: false,
                kind: tja_core::DanExamType::Gauge,
                red_value: 97,
                gold_value: 100,
                less: false,
            },
            song_index: 0,
            song_title: "RPG".into(),
            value: 100.0,
            status: tja_core::DanExamStatus::BetterSuccess,
        },
        tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 2,
                individual: false,
                kind: tja_core::DanExamType::JudgePerfect,
                red_value: 934,
                gold_value: 980,
                less: false,
            },
            song_index: 0,
            song_title: "RPG".into(),
            value: 1508.0,
            status: tja_core::DanExamStatus::BetterSuccess,
        },
        tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 3,
                individual: false,
                kind: tja_core::DanExamType::JudgeBad,
                red_value: 30,
                gold_value: 15,
                less: true,
            },
            song_index: 0,
            song_title: "RPG".into(),
            value: 30.0,
            status: tja_core::DanExamStatus::Success,
        },
        tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 4,
                individual: true,
                kind: tja_core::DanExamType::Roll,
                red_value: 58,
                gold_value: 65,
                less: false,
            },
            song_index: 0,
            song_title: "RPG".into(),
            value: 65.0,
            status: tja_core::DanExamStatus::BetterSuccess,
        },
        tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 4,
                individual: true,
                kind: tja_core::DanExamType::Roll,
                red_value: 75,
                gold_value: 84,
                less: false,
            },
            song_index: 1,
            song_title: "季曲".into(),
            value: 79.0,
            status: tja_core::DanExamStatus::Success,
        },
        tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 4,
                individual: true,
                kind: tja_core::DanExamType::Roll,
                red_value: 29,
                gold_value: 33,
                less: false,
            },
            song_index: 2,
            song_title: "Kill My Fortune".into(),
            value: 29.0,
            status: tja_core::DanExamStatus::Success,
        },
    ];
    let played = tja_core::PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        score: 1_234_567,
        rank_ceiling: 1_000_000,
        perfect: 1508,
        good: 0,
        bad: 30,
        roll_hits: 173,
        mine: 0,
        mine_avoid: 0,
        max_combo: 1500,
        gauge: 100.0,
        cleared: true,
        adlib: 0,
        total_notes: 1538,
        branch: 0,
        full_combo: false,
        all_perfect: false,
        dan_song_results: vec![
            tja_core::DanSongResult {
                title: "RPG".into(),
                subtitle: String::new(),
                difficulty: 3,
                level: 6,
                score: 345_000,
                perfect: 345,
                good: 0,
                bad: 0,
                roll_hits: 65,
                max_combo: 345,
                ..Default::default()
            },
            tja_core::DanSongResult {
                title: "季曲".into(),
                subtitle: "～Seasons of Asia～".into(),
                difficulty: 3,
                level: 7,
                score: 536_000,
                perfect: 536,
                good: 0,
                bad: 0,
                roll_hits: 79,
                max_combo: 536,
                ..Default::default()
            },
            tja_core::DanSongResult {
                title: "Kill My Fortune".into(),
                subtitle: String::new(),
                difficulty: 3,
                level: 8,
                score: 353_567,
                perfect: 627,
                good: 0,
                bad: 30,
                roll_hits: 29,
                max_combo: 627,
                ..Default::default()
            },
        ],
        dan_exam_results: exams,
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: Some(tja_core::DanExamStatus::Success),
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    let mut verdict_sidebar = None;
    for elapsed in [0.0, 1_500.0, 9_000.0] {
        let mut frame = vec![0; 1920 * 1080];
        result.draw(
            &mut Frame::new(&mut frame, 1920, 1080),
            1.0,
            &played,
            "初段",
            5,
            8,
            elapsed,
            false,
            None,
            0,
            0,
        );
        assert!(
            frame.iter().filter(|pixel| **pixel != 0).count() > 1920 * 100,
            "current Open-World dan result must not be blank at {elapsed}ms"
        );
        if elapsed == 9_000.0 {
            verdict_sidebar = Some([frame[500 * 1920 + 165], frame[830 * 1920 + 190]]);
        }
        if elapsed == 1_500.0 {
            if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
                let file =
                    std::fs::File::create(Path::new(&output).join("latest-world-dan-verdict.png"))
                        .unwrap();
                let mut encoder = png::Encoder::new(file, 1920, 1080);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let rgba: Vec<u8> = frame
                    .iter()
                    .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
                    .collect();
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&rgba)
                    .unwrap();
            }
        }
    }
    let mut frame = vec![0; 1920 * 1080];
    result.dan_result_action(crate::dan_result::DanResultAction::Advance);
    result.draw(
        &mut Frame::new(&mut frame, 1920, 1080),
        1.0,
        &played,
        "初段",
        5,
        8,
        9_700.0,
        false,
        None,
        0,
        0,
    );
    assert!(
        frame.iter().filter(|pixel| **pixel != 0).count() > 1920 * 100,
        "current Open-World details screen must not be blank"
    );
    let [plate_region, stamp_region] = verdict_sidebar.unwrap();
    assert_ne!(
        frame[500 * 1920 + 165],
        plate_region,
        "the plate moves to the details sidebar"
    );
    assert_ne!(
        frame[830 * 1920 + 190],
        stamp_region,
        "the verdict stamp moves to the details sidebar"
    );
    if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
        let file =
            std::fs::File::create(Path::new(&output).join("latest-world-dan-result.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 1920, 1080);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let rgba: Vec<u8> = frame
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }
}

#[test]
fn current_world_difficulty_uses_the_module_notepad() {
    let Some(root) = std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN") else {
        return;
    };
    let root = Path::new(&root);
    let mut skin = crate::DifficultySkin::load(root).expect("current Open-World difficulty loads");
    let bars = [
        crate::difficulty::DifficultyBar {
            index: 0,
            level: 4,
            clear: 0,
            rank: 0,
        },
        crate::difficulty::DifficultyBar {
            index: 1,
            level: 6,
            clear: 0,
            rank: 0,
        },
        crate::difficulty::DifficultyBar {
            index: 2,
            level: 8,
            clear: 0,
            rank: 0,
        },
        crate::difficulty::DifficultyBar {
            index: 3,
            level: 9,
            clear: 0,
            rank: 0,
        },
        crate::difficulty::DifficultyBar {
            index: 4,
            level: 10,
            clear: 0,
            rank: 0,
        },
    ];
    let mut pixels = vec![0; 1920 * 1080];
    skin.draw(
        &mut Frame::new(&mut pixels, 1920, 1080),
        1.0,
        "Test Song",
        "subtitle",
        &bars,
        2,
        3_000.0,
    );
    assert!(
        pixels.iter().filter(|pixel| **pixel != 0).count() > 1920 * 300,
        "current Open-World difficulty must not be blank"
    );
    if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
        let file =
            std::fs::File::create(Path::new(&output).join("latest-world-difficulty.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 1920, 1080);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let rgba: Vec<u8> = pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }
}

#[test]
fn dan_range_art_uses_opentaiko_bottom_anchor() {
    let root = root("dan-range-anchor");
    let config = SkinConfig::load(&root).unwrap();
    let mut exams = DanCertificateExams::load(&root, &config);
    exams.exam_range = Some(Texture::from_argb(2, 2, vec![0xFFFF0000; 4]));
    exams.exam_range_size = (2, 1);
    exams.exam_offset = (20.0, 10.0);
    exams.small_number = None;
    exams.exam_type = None;
    let exam = tja_core::DanExamResult {
        exam: tja_core::DanExam {
            slot: 1,
            kind: tja_core::DanExamType::JudgeBad,
            individual: false,
            red_value: 10,
            gold_value: 5,
            less: false,
        },
        song_index: 0,
        song_title: String::new(),
        value: 0.0,
        status: tja_core::DanExamStatus::Failure,
    };
    let mut pixels = vec![0; 100 * 100];
    exams.draw_condition(
        &mut Frame::new(&mut pixels, 100, 100),
        1.0,
        (1280.0, 720.0),
        50.0,
        0.0,
        &exam,
        &DanRowAnimation::default(),
        1.0,
        false,
        None,
    );
    assert_eq!(pixels[39 * 100 + 18], 0xFFFF0000);
    assert_eq!(pixels[40 * 100 + 18], 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn dan_exam_number_scale_changes_spacing_not_glyph_size() {
    let root = root("dan-number-scale");
    let mut exams = DanCertificateExams::load(&root, &SkinConfig::load(&root).unwrap());
    exams.small_number = Some(Texture::from_argb(100, 20, vec![0xff00ff00; 2000]));
    exams.small_number_size = (10, 20);
    exams.small_number_padding = 12.0;
    exams.exam_number_scale = 0.5;
    exams.exam_offset = (40.0, 10.0);
    exams.exam_range_padding = 0.0;
    exams.exam_range = None;
    exams.exam_type = None;
    let exam = tja_core::DanExamResult {
        exam: tja_core::DanExam {
            slot: 1,
            kind: tja_core::DanExamType::JudgeBad,
            individual: false,
            red_value: 1,
            gold_value: 1,
            less: false,
        },
        song_index: 0,
        song_title: String::new(),
        value: 0.0,
        status: tja_core::DanExamStatus::Failure,
    };
    let mut pixels = vec![0; 100 * 100];
    exams.draw_condition(
        &mut Frame::new(&mut pixels, 100, 100),
        1.0,
        (1280.0, 720.0),
        60.0,
        10.0,
        &exam,
        &DanRowAnimation::default(),
        1.0,
        false,
        None,
    );
    assert_eq!(pixels.iter().filter(|&&p| p == 0xff00ff00).count(), 10 * 20);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn dan_gauge_color_distinguishes_live_less_than_from_completed_gold() {
    let mut exam = tja_core::DanExamResult {
        exam: tja_core::DanExam {
            slot: 1,
            kind: tja_core::DanExamType::JudgeBad,
            individual: false,
            red_value: 30,
            gold_value: 15,
            less: true,
        },
        song_index: 0,
        song_title: String::new(),
        value: 0.0,
        status: tja_core::DanExamStatus::BetterSuccess,
    };
    let live = |amount: i64| tja_core::DanExamLive {
        amount,
        notes_max: 100.0,
        notes_remaining: 50.0,
        ..Default::default()
    };
    // A cleared "n 未満" exam is on the clear texture, never the unused Flush row.
    let reach = tja_core::update_dan_reach(&exam.exam, &live(0), DanReachStatus::Unknown);
    assert_eq!(reach, DanReachStatus::SuccessOrBetter);
    assert_eq!(reach.gauge_texture_row(exam.exam.less), 2);
    // While the window is still open a failing less-than exam reads Reach.
    exam.status = tja_core::DanExamStatus::Failure;
    exam.value = 20.0; // 10 of 30 allowed misses still displayed, gold already lost
    let reach = tja_core::update_dan_reach(&exam.exam, &live(20), DanReachStatus::Unknown);
    assert_eq!(reach, DanReachStatus::High);
    assert_eq!(reach.gauge_texture_row(exam.exam.less), 1);
    exam.value = 25.0; // only 5 left => danger
    let reach = tja_core::update_dan_reach(&exam.exam, &live(25), DanReachStatus::Unknown);
    assert_eq!(reach, DanReachStatus::Danger);
    assert_eq!(reach.gauge_texture_row(exam.exam.less), 0);
    exam.exam.less = false;
    exam.status = tja_core::DanExamStatus::Failure;
    exam.value = 14.0; // 14 of 30 = 46%
    assert_eq!(
        tja_core::update_dan_reach(&exam.exam, &live(14), DanReachStatus::Unknown)
            .gauge_texture_row(false),
        0
    );
    exam.value = 15.0; // 50%
    assert_eq!(
        tja_core::update_dan_reach(&exam.exam, &live(15), DanReachStatus::Unknown)
            .gauge_texture_row(false),
        1
    );
    // GetAmountToPercent truncates to whole percent and clamps to 1..=100.
    let exam30 = tja_core::DanExam {
        slot: 1,
        kind: tja_core::DanExamType::JudgeBad,
        individual: false,
        red_value: 30,
        gold_value: 15,
        less: false,
    };
    assert_eq!(live(1).amount_percent(&exam30), 3.0);
    let exam1000 = tja_core::DanExam {
        red_value: 1000,
        ..exam30.clone()
    };
    assert_eq!(live(1).amount_percent(&exam1000), 1.0);
    assert_eq!(live(40).amount_percent(&exam30), 100.0);
    assert_eq!(live(0).amount_percent(&exam30), 0.0);
}
#[test]
fn result_mod_strip_uses_all_configured_menu_offsets() {
    let root = root("result-mods");
    for name in ["Auto", "Doron", "HS/0"] {
        image(
            &root,
            &format!("Graphics/5_Game/21_ModIcons/{name}.png"),
            2,
            2,
            [255, 0, 0, 255],
        );
    }
    std::fs::write(
        root.join("SkinConfig.ini"),
        "ModIcons_OffsetX_Menu=1,5,9,13,17,21,25,29\nModIcons_OffsetY_Menu=2,2,2,2,2,2,2,2\n",
    )
    .unwrap();
    let mut icons = crate::mod_icons::ModIcons::load(&root, &SkinConfig::load(&root).unwrap());
    let mut options = crate::play_options::PlayOptions::new(false);
    options.values[0] = 2;
    options.values[1] = 1;
    icons.configure(&options);
    let mut pixels = vec![0; 64 * 16];
    icons.draw_result(&mut Frame::new(&mut pixels, 64, 16), (10., 3.), 1., true);
    for x in [11, 15, 39] {
        assert_eq!(pixels[5 * 64 + x], 0xFFFF0000);
    }
    assert_eq!(pixels.iter().filter(|&&p| p != 0).count(), 12);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn branch_popups_bars_bomb_and_extreme_zone_share_cpu_gpu_commands() {
    let root = root("sprites");
    for name in ["LevelUp", "LevelDown"] {
        image(
            &root,
            &format!("Graphics/5_Game/6_Taiko/{name}.png"),
            20,
            10,
            [250, 20, 30, 255],
        );
    }
    image(
        &root,
        "Graphics/5_Game/Bar.png",
        2,
        130,
        [255, 255, 255, 255],
    );
    image(
        &root,
        "Graphics/5_Game/Bar_Branch.png",
        4,
        130,
        [30, 240, 30, 255],
    );
    image(
        &root,
        "Graphics/5_Game/Judge.png",
        100,
        100,
        [255, 255, 255, 255],
    );
    image(
        &root,
        "Graphics/5_Game/10_Effects/Hit/Bomb.png",
        70,
        40,
        [200, 0, 100, 255],
    );
    for name in ["1P_Base", "1P", "Norma_Base", "Killzone"] {
        image(
            &root,
            &format!("Graphics/5_Game/7_Gauge/{name}.png"),
            100,
            10,
            [255, 200, 30, 255],
        );
    }
    let mut skin = GameSkin::load(&root).unwrap();
    assert!(skin.level_change_sprite(Some((1, 1, 0.)), 1.).is_none());
    let up = skin.level_change_sprite(Some((0, 2, 60.)), 1.).unwrap();
    assert_eq!(up.texture, GameplaySpriteTexture::LevelUp);
    assert!((up.destination.0 + up.destination.2 / 2. - 311.).abs() < 0.001);
    assert!(skin.level_change_sprite(Some((2, 0, 1000.)), 1.).is_none());
    assert_eq!(
        skin.bar_sprite_with_branch(400., 190., 1., 0., (0., 0.), true)
            .unwrap()
            .texture,
        GameplaySpriteTexture::BarBranch
    );
    let mut scene = SceneState::empty();
    scene.judge_popups.push(tja_render::JudgePopupDraw {
        row: 4,
        elapsed_ms: 50.,
    });
    let mut draws = Vec::new();
    assert!(skin.visit_judgement_sprites(&scene, None, 1., |d| {
        draws.push(d);
        true
    }));
    let bomb = draws
        .iter()
        .find(|d| d.texture == GameplaySpriteTexture::HitBomb)
        .unwrap();
    assert_eq!(bomb.source, (20, 0, 10, 10));
    let song = tja_core::parse_with(
        "BPM:120\nCOURSE:Oni\nLEVEL:10\n#START\n1111,\n#END",
        tja_core::ParseOptions::new("test.tja"),
    )
    .unwrap();
    let mut course = song.courses[0].clone();
    course.gauge_type = tja_core::GaugeType::Extreme;
    skin.configure_course(&course);
    draws.clear();
    assert!(skin.visit_gauge_with_perfect(100., 0., 1., 2, 4, |d| {
        draws.push(d);
        true
    }));
    assert!(!draws.iter().any(|d| matches!(
        d.texture,
        GameplaySpriteTexture::GaugeRainbow | GameplaySpriteTexture::GaugeNormaBase
    )));
    assert_eq!(
        draws
            .iter()
            .find(|d| d.texture == GameplaySpriteTexture::GaugeKillzone)
            .unwrap()
            .source
            .2,
        40
    );
    // A branch with eight notes on the route (the common four and four more): the same two perfects fill
    // half as much of the EXTREME kill zone (HGaugeMethods.cs:541-542, the route's own total).
    draws.clear();
    assert!(skin.visit_gauge_with_perfect(100., 0., 1., 2, 8, |d| {
        draws.push(d);
        true
    }));
    assert_eq!(
        draws
            .iter()
            .find(|d| d.texture == GameplaySpriteTexture::GaugeKillzone)
            .unwrap()
            .source
            .2,
        20
    );
    for draw in draws {
        let mut a = vec![0; 1280 * 720];
        let mut b = a.clone();
        assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut a, 1280, 720), draw));
        let texture = match draw.texture {
            GameplaySpriteTexture::GaugeBase => skin.gauge_base.as_ref(),
            GameplaySpriteTexture::GaugeFill => skin.gauge.as_ref(),
            GameplaySpriteTexture::GaugeKillzone => skin.gauge_killzone.as_ref(),
            _ => panic!("unexpected gauge layer"),
        }
        .unwrap();
        assert!(draw_texture_gameplay_sprite(
            &mut Frame::new(&mut b, 1280, 720),
            texture,
            draw
        ));
        assert_eq!(a, b);
    }
    drop(skin);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn modern_dancer_uses_set_config_and_in_loop_out_sequences() {
    let root = root("dancer");
    let base = "Graphics/5_Game/2_Dancer/Test";
    image(&root, &format!("{base}/1/0.png"), 2, 2, [255, 0, 0, 255]);
    image(&root, &format!("{base}/1/1.png"), 2, 2, [0, 255, 0, 255]);
    image(&root, &format!("{base}/1_In/0.png"), 2, 2, [0, 0, 255, 255]);
    image(
        &root,
        &format!("{base}/1_Out/0.png"),
        2,
        2,
        [255, 255, 0, 255],
    );
    std::fs::write(root.join(base).join("DancerConfig.txt"),"Game_Dancer_Count=1\nGame_Dancer_X=20\nGame_Dancer_Y=20\nGame_Dancer_Motion=0,1\nGame_Dancer_Beat=1\nGame_Dancer_Gauge=50\nGame_Dancer_In_Interval=120\nGame_Dancer_Out_Interval=120\n").unwrap();
    let scene = scene::SkinScene {
        has_preset: true,
        dancer: Some("Test".into()),
        ..Default::default()
    };
    let mut skin = GameSkin::load_with_scene(&root, &scene).unwrap();
    let mut pixels = vec![0; 40 * 40];
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 0., 50., 120.);
    assert_eq!(pixels[19 * 40 + 19], 0xff0000ff);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [1]);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 1000., 50., 120.);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [DANCER_LOOP]);
    pixels.fill(0);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 1001., 0., 120.);
    assert_eq!(pixels[19 * 40 + 19], 0xffffff00);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [2]);
    drop(skin);
    std::fs::remove_dir_all(root).unwrap();
}

/// The legacy `2_Dancer/{1..}` layout now reads `{n}_In`/`{n}_Out` and the
/// same interval/motion keys; without those it keeps the immediate pop that
/// `modern_dancer_uses_set_config_and_in_loop_out_sequences` does not cover.
#[test]
fn legacy_dancer_uses_in_loop_out_strips_from_the_direct_layout() {
    let root = root("legacy-dancer");
    let base = "Graphics/5_Game/2_Dancer";
    image(&root, &format!("{base}/1/0.png"), 2, 2, [255, 0, 0, 255]);
    image(&root, &format!("{base}/1/1.png"), 2, 2, [0, 255, 0, 255]);
    image(&root, &format!("{base}/1_In/0.png"), 2, 2, [0, 0, 255, 255]);
    image(
        &root,
        &format!("{base}/1_Out/0.png"),
        2,
        2,
        [255, 255, 0, 255],
    );
    let mut config = std::fs::read_to_string(root.join("SkinConfig.ini")).unwrap();
    config.push_str("TjaPocket_SkinFormat=opentaiko-0.5\nGame_Dancer_X=20\nGame_Dancer_Y=20\nGame_Dancer_Motion=0,1\nGame_Dancer_Beat=1\nGame_Dancer_Gauge=50\nGame_Dancer_In_Motion=0\nGame_Dancer_Out_Motion=0\nGame_Dancer_In_Interval=120\nGame_Dancer_Out_Interval=120\n");
    std::fs::write(root.join("SkinConfig.ini"), config).unwrap();
    let mut skin = GameSkin::load(&root).unwrap();
    let mut pixels = vec![0; 40 * 40];
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 0., 50., 120.);
    assert_eq!(pixels[19 * 40 + 19], 0xff0000ff);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [1]);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 1000., 50., 120.);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [DANCER_LOOP]);
    pixels.fill(0);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 1001., 0., 120.);
    assert_eq!(pixels[19 * 40 + 19], 0xffffff00);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [2]);
    pixels.fill(0);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 2001., 0., 120.);
    assert_eq!(pixels[19 * 40 + 19], 0xffffff00);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [DANCER_HIDDEN]);
    pixels.fill(0);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels, 40, 40), 1., 2002., 0., 120.);
    assert_eq!(pixels[19 * 40 + 19], 0);
    assert_eq!(skin.dancer.as_ref().unwrap().states, [DANCER_HIDDEN]);
    drop(skin);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn runner_reads_optional_set_and_uses_miss_and_success_rows() {
    let root = root("runner");
    let base = "Graphics/5_Game/16_Runner/Test";
    image(
        &root,
        &format!("{base}/Runner.png"),
        40,
        30,
        [20, 180, 60, 255],
    );
    std::fs::write(root.join(base).join("RunnerConfig.txt"),"Game_Runner_Size=10,10\nGame_Runner_Ptn=4\nGame_Runner_Type=2\nGame_Runner_Timer=16\nGame_Runner_StartPoint_X=175,175\nGame_Runner_StartPoint_Y=40,560").unwrap();
    let scene = scene::SkinScene {
        has_preset: true,
        runner: Some("Test".into()),
        ..Default::default()
    };
    let skin = GameSkin::load_with_scene(&root, &scene).unwrap();
    let mut draws = Vec::new();
    skin.visit_runner_sprites(
        &[
            tja_render::RunnerDraw {
                x: 640.,
                elapsed_ms: 100.,
                miss: false,
                seed: 3,
            },
            tja_render::RunnerDraw {
                x: 0.,
                elapsed_ms: 0.,
                miss: true,
                seed: 3,
            },
        ],
        1.,
        |d| {
            draws.push(d);
            true
        },
    );
    assert_eq!(draws.len(), 2);
    assert_eq!(draws[0].source, (20, 20, 10, 10));
    assert_eq!(draws[0].destination, (815., 40., 10., 10.));
    assert_eq!(draws[1].source, (0, 0, 10, 10));
    drop(skin);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn legacy_opentaiko05_background_uses_app_owned_script_for_any_skin_name() {
    for name in ["legacy-import-a", "legacy-import-b"] {
        let root = root(name);
        std::fs::write(root.join("SkinConfig.ini"),
            "TjaPocket_SkinFormat=opentaiko-0.5\nResolution=1280,720\nGame_Notes_Size=130,130\nGame_Gauge_Rect=0,0,100,10\nGame_Gauge_X=200,200\nGame_Gauge_Y=20,20\nGame_Taiko_LevelChange_X=311,311\nGame_Taiko_LevelChange_Y=154,154\n").unwrap();
        for file in [
            "1P_Up_1st.png",
            "1P_Up_2nd.png",
            "1P_Up_3rd.png",
            "Clear_Up_1st.png",
            "Clear_Up_2nd.png",
            "Clear_Up_3rd.png",
            "Down.png",
            "Down_Clear.png",
            "Down_Scroll.png",
        ] {
            image(
                &root,
                &format!("Graphics/5_Game/5_Background/0/{file}"),
                16,
                16,
                [30, 60, 90, 255],
            );
        }
        let mut skin = GameSkin::load(&root).unwrap();
        let up = skin
            .background_up_script
            .as_ref()
            .expect("legacy upper background");
        assert!(
            up.script_dir().starts_with(&root),
            "{name}: upper script escaped the skin"
        );
        let down = skin
            .background_down_script
            .as_ref()
            .expect("legacy lower background");
        assert!(
            down.script_dir().starts_with(&root),
            "{name}: lower script escaped the skin"
        );
        let mut pixels = vec![0; 1280 * 720];
        assert!(
            skin.draw_script_background(
                &mut Frame::new(&mut pixels, 1280, 720),
                1.0,
                16.0,
                0.0,
                false,
                120.0
            ),
            "{name}: legacy background script failed"
        );
        assert!(
            pixels.iter().filter(|pixel| **pixel != 0).count() > 1000,
            "{name}: legacy background is blank"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn legacy_opentaiko05_lower_background_is_hidden_in_dan_and_2p_like_csharp() {
    // CAct演奏Drums背景.cs:704: the lower layer is drawn only when !bDoublePlay && difficulty != Dan.
    assert!(crate::legacy_down_visible(false, false));
    assert!(
        !crate::legacy_down_visible(false, true),
        "Dan hides the lower layer"
    );
    assert!(
        !crate::legacy_down_visible(true, false),
        "2P hides the lower layer"
    );
    let root = root("legacy-down-gate");
    std::fs::write(root.join("SkinConfig.ini"),
        "TjaPocket_SkinFormat=opentaiko-0.5\nResolution=1280,720\nGame_Notes_Size=130,130\nGame_Gauge_Rect=0,0,100,10\nGame_Gauge_X=200,200\nGame_Gauge_Y=20,20\nGame_Taiko_LevelChange_X=311,311\nGame_Taiko_LevelChange_Y=154,154\n").unwrap();
    // Full-size tiles keep the GPU stream under MAX_BACKGROUND_SPRITES (1024); small tiles would fall back to CPU.
    for file in [
        "1P_Up_1st.png",
        "1P_Up_2nd.png",
        "1P_Up_3rd.png",
        "Clear_Up_1st.png",
        "Clear_Up_2nd.png",
        "Clear_Up_3rd.png",
    ] {
        image(
            &root,
            &format!("Graphics/5_Game/5_Background/0/{file}"),
            1280,
            308,
            [30, 60, 90, 255],
        );
    }
    image(
        &root,
        "Graphics/5_Game/5_Background/0/Down_Clear.png",
        1280,
        360,
        [30, 60, 90, 255],
    );
    image(
        &root,
        "Graphics/5_Game/5_Background/0/Down_Scroll.png",
        1280,
        64,
        [30, 60, 90, 255],
    );
    // Full-width lower art, so one pixel at y=700 can only come from the lower layer.
    image(
        &root,
        "Graphics/5_Game/5_Background/0/Down.png",
        1280,
        360,
        [200, 0, 0, 255],
    );
    let mut skin = GameSkin::load(&root).unwrap();
    let normal = tja_core::parse_with(
        "BPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n1111,\n#END",
        tja_core::ParseOptions::new("oni.tja"),
    )
    .unwrap();
    let dan = tja_core::parse_with(
        "BPM:120\nCOURSE:Dan\nLEVEL:1\n#START\n1111,\n#END",
        tja_core::ParseOptions::new("dan.tja"),
    )
    .unwrap();
    let lower_pixel = 700 * 1280 + 5;
    let draw = |skin: &mut GameSkin| {
        let mut pixels = vec![0; 1280 * 720];
        assert!(skin.draw_script_background(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            16.0,
            0.0,
            false,
            120.0
        ));
        pixels[lower_pixel]
    };
    // The GPU sprite stream must make the same choice as the CPU renderer.
    let paths = skin
        .background_sprite_asset_paths()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let stream = |skin: &mut GameSkin| {
        let mut commands = Vec::new();
        assert!(
            skin.write_gameplay_background_sprites(1.0, 16.0, 0.0, false, 120.0, |draw| {
                commands.push(draw);
                true
            })
        );
        commands
            .iter()
            .filter_map(|draw| draw.dynamic_texture_index)
            .map(|slot| paths[slot as usize].clone())
            .collect::<Vec<_>>()
    };
    skin.configure_course(&normal.courses[0]);
    assert_ne!(draw(&mut skin), 0, "normal play draws the lower layer");
    assert!(
        stream(&mut skin)
            .iter()
            .any(|path| path.ends_with("Down.png")),
        "normal play streams the lower layer"
    );
    skin.configure_course(&dan.courses[0]);
    assert_eq!(draw(&mut skin), 0, "Dan draws no lower layer");
    assert!(
        !stream(&mut skin)
            .iter()
            .any(|path| path.ends_with("Down.png") || path.ends_with("Down_Scroll.png")),
        "Dan streams no lower layer"
    );
    skin.configure_course(&normal.courses[0]);
    assert_ne!(draw(&mut skin), 0, "leaving Dan restores the lower layer");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn arbitrary_directory_names_use_module_structure_only() {
    for name in ["imported-skin-9f3d", "zz-other-skin"] {
        let root = root(name);
        let module = root.join("Modules/Activities/song_select_core");
        image(
            &root,
            "Modules/Activities/song_select_core/Textures/bg1.png",
            7,
            5,
            [7, 8, 9, 255],
        );
        image(
            &root,
            "Modules/Activities/song_select_core/Textures/bar.png",
            3,
            2,
            [3, 3, 3, 255],
        );
        image(
            &root,
            "Modules/Activities/song_select_core/Textures/DifficultyBars/Note.png",
            8,
            6,
            [1, 2, 3, 255],
        );
        for index in 2..=6 {
            image(
                &root,
                &format!("Modules/Activities/song_select_core/Textures/DifficultyBars/{index}.png"),
                4,
                3,
                [index as u8, 0, 0, 255],
            );
        }
        std::fs::create_dir_all(module.join("Config")).unwrap();
        std::fs::write(module.join("Config/layout.json"), "{}").unwrap();
        // Structurally identical trees under unrelated names must take the
        // modern module path: no skin name or catalog ID takes part.
        let select = crate::select::SelectSkin::load(&root).unwrap();
        assert_eq!(
            (select.background.width, select.background.height),
            (7, 5),
            "{name}"
        );
        assert_eq!(select.bar_genres.len(), 8, "{name}");
        let mut difficulty = crate::DifficultySkin::load(&root).unwrap();
        let bars = [
            crate::difficulty::DifficultyBar {
                index: 0,
                level: 4,
                clear: 0,
                rank: 0,
            },
            crate::difficulty::DifficultyBar {
                index: 1,
                level: 6,
                clear: 0,
                rank: 0,
            },
            crate::difficulty::DifficultyBar {
                index: 2,
                level: 8,
                clear: 0,
                rank: 0,
            },
            crate::difficulty::DifficultyBar {
                index: 3,
                level: 9,
                clear: 0,
                rank: 0,
            },
            crate::difficulty::DifficultyBar {
                index: 4,
                level: 10,
                clear: 0,
                rank: 0,
            },
        ];
        let mut pixels = vec![0; 1280 * 720];
        difficulty.draw(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            "Song",
            "",
            &bars,
            2,
            500.0,
        );
        assert!(
            pixels.iter().filter(|pixel| **pixel != 0).count() > 1000,
            "{name}: blank difficulty"
        );
        for file in [
            "Background.png",
            "Panel.png",
            "Number.png",
            "Score_Number.png",
            "Gauge.png",
        ] {
            image(
                &root,
                &format!("Graphics/6_Result/{file}"),
                2,
                2,
                [10, 20, 30, 255],
            );
        }
        let dan_module = root.join("Modules/ROActivities/results_dan");
        image(
            &root,
            "Modules/ROActivities/results_dan/Textures/Rank.png",
            2,
            2,
            [10, 20, 30, 255],
        );
        std::fs::create_dir_all(dan_module.join("Config")).unwrap();
        std::fs::write(dan_module.join("Script.lua"), "-- module marker\n").unwrap();
        std::fs::write(dan_module.join("Config/layout.json"), "{}").unwrap();
        std::fs::write(dan_module.join("Config/animation.json"), "{}").unwrap();
        let result = crate::ResultSkin::load(&root).unwrap();
        assert!(
            result.has_modern_dan_result(),
            "{name}: results_dan module was not detected"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn localized_image_metadata_and_pixels_resolve_the_same_optional_file() {
    let root = root("localized");
    let locale = texture::asset_locale();
    image(
        &root,
        "Graphics/3_SongSelect/Bar.png",
        4,
        4,
        [255, 0, 0, 255],
    );
    image(
        &root,
        &format!("Graphics/3_SongSelect/Bar_{locale}.png"),
        6,
        8,
        [0, 255, 0, 255],
    );
    let path = root.join("Graphics/3_SongSelect/Bar.png");
    assert_eq!(texture::dimensions(&path).unwrap(), (6, 8));
    let loaded = texture::from_file(&path).unwrap();
    assert_eq!((loaded.width, loaded.height), (6, 8));
    assert_eq!(loaded.pixels[0], 0xff00ff00);
    assert_eq!(
        texture::localized_path(&path)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap(),
        format!("Bar_{locale}.png")
    );
    drop(loaded);
    std::fs::remove_dir_all(root).unwrap();
}

/// 0.5.3 has no kusudama: CDTX.cs:5298-5299 reads note 9 as a balloon. A 0.5
/// skin with no kusudama art therefore draws its balloon art/count/break
/// animation for note 9 (CAct演奏Drums風船.cs:147-166), while judgement and
/// score stay the kusudama's. A 0.7 skin keeps the kusudama path.
#[test]
fn legacy_skin_without_kusudama_art_draws_note_9_as_its_balloon() {
    let configure = |root: &Path, format: &str| {
        std::fs::write(
            root.join("SkinConfig.ini"),
            format!(
            "{format}Resolution=1280,720\nGame_Notes_Size=130,130\nGame_Gauge_Rect=0,0,100,10\n\
             Game_Gauge_X=200,200\nGame_Gauge_Y=20,20\nGame_Taiko_LevelChange_X=311,311\n\
             Game_Taiko_LevelChange_Y=154,154\nGame_Balloon_Balloon_Number_Scale=0.879\n"),
        )
        .unwrap();
        image(
            root,
            "Graphics/5_Game/11_Balloon/Number_Roll.png",
            100,
            20,
            [0, 255, 0, 255],
        );
        image(
            root,
            "Graphics/5_Game/11_Balloon/Balloon.png",
            20,
            20,
            [0, 0, 255, 255],
        );
        image(
            root,
            "Graphics/5_Game/1_Chara/Balloon_Breaking/0.png",
            4,
            4,
            [255, 0, 0, 255],
        );
        image(
            root,
            "Graphics/5_Game/1_Chara/Balloon_Breaking/1.png",
            4,
            4,
            [255, 0, 0, 255],
        );
    };
    let hud = tja_render::RollHudDraw {
        kind: tja_core::NoteType::Kusudama,
        hits: 2,
        total: 4,
        frame_elapsed_ms: 300.0,
        hit_elapsed_ms: 100.0,
        position_offset: (0.0, 0.0),
    };
    let actor = tja_render::BalloonActorDraw {
        kind: tja_core::NoteType::Kusudama,
        phase: 0,
        elapsed_ms: 100.0,
        entry_elapsed_ms: 500.0,
        position_offset: (0.0, 0.0),
    };

    let legacy = root("kusu-fallback-legacy");
    configure(&legacy, "TjaPocket_SkinFormat=opentaiko-0.5\n");
    let skin = GameSkin::load(&legacy).unwrap();
    assert!(skin.kusudama_visual_fallback());
    let mut hud_draws = Vec::new();
    skin.visit_roll_hud(hud, 1.0, &mut |d| {
        hud_draws.push(d);
        true
    });
    assert!(
        hud_draws
            .iter()
            .any(|d| d.texture == GameplaySpriteTexture::RollNumber),
        "the balloon count is used"
    );
    assert!(!hud_draws
        .iter()
        .any(|d| d.texture == GameplaySpriteTexture::KusudamaNumber));
    let mut actor_draws = Vec::new();
    skin.visit_balloon_actor(actor, 1.0, &mut |d| {
        actor_draws.push(d);
        true
    });
    assert!(
        actor_draws
            .iter()
            .all(|d| d.texture == GameplaySpriteTexture::BalloonChara),
        "the balloon break animation is used"
    );
    drop(skin);
    std::fs::remove_dir_all(legacy).unwrap();

    let current = root("kusu-fallback-current");
    configure(&current, "TjaPocket_SkinFormat=current\n");
    let skin = GameSkin::load(&current).unwrap();
    assert!(
        !skin.kusudama_visual_fallback(),
        "a 0.7 skin keeps its kusudama path"
    );
    let mut hud_draws = Vec::new();
    skin.visit_roll_hud(hud, 1.0, &mut |d| {
        hud_draws.push(d);
        true
    });
    assert!(!hud_draws
        .iter()
        .any(|d| d.texture == GameplaySpriteTexture::RollNumber));
    drop(skin);
    std::fs::remove_dir_all(current).unwrap();
}
