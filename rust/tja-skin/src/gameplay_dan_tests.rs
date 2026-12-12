use super::*;

/// CActImplFooter paints `8_Footer/{n}.png` flush with the bottom-left
/// corner at `(0, Resolution[1] - height)`. The strip joins the
/// background-actor pass (Dancer -> Footer -> Character -> Mob), so the
/// placement is verified by differencing a render with and without the
/// footer texture: the delta must be exactly the footer composited at its
/// documented position.
#[test]
fn footer_draws_flush_with_the_bottom_left_corner() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&dir).expect("bundled skin loads");
    let footer = skin.footer.clone().expect("bundled footer texture");
    assert_eq!((footer.width, footer.height), (1920, 66));

    let (width, height) = (960, 540);
    let gs = 0.5f32;
    let render_actors = |skin: &mut GameSkin| {
        let mut pixels = vec![0u32; width * height];
        skin.draw_gameplay_background_actors(
            &mut Frame::new(&mut pixels, width, height),
            gs,
            0.0,
            0.0,
            false,
            120.0,
            false,
        );
        pixels
    };
    let with_footer = render_actors(&mut skin);
    skin.footer = None;
    let without_footer = render_actors(&mut skin);

    // The footer is the only delta between the two passes, and it must
    // sit exactly where CActImplFooter paints it.
    let mut expected = without_footer.clone();
    footer.blit(
        &mut Frame::new(&mut expected, width, height),
        0,
        0,
        footer.width,
        footer.height,
        0.0,
        (skin.resolution.1 - footer.height as f32) * gs,
        footer.width as f32 * gs,
        footer.height as f32 * gs,
    );
    assert_eq!(
        with_footer, expected,
        "the footer composites flush with the bottom-left corner"
    );
    assert!(
        with_footer[..(width * height - width)]
            .iter()
            .any(|pixel| *pixel != 0),
        "the background actors still render around the footer"
    );
}

/// Nijiiro ships only legacy `3_Mob/{n}.png` frames without Script.lua, so
/// the mob stays absent exactly like OpenTaiko, while its footer strip
/// loads at the 1280x720 resolution.
#[test]
fn nijiiro_skin_preserves_footer_and_adapts_legacy_mob() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&dir).expect("nijiiro skin loads");
    let footer = skin.footer.as_ref().expect("nijiiro footer texture");
    assert_eq!((footer.width, footer.height), (1280, 44));
    assert!(skin.mob_script.is_some());
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw_script_mob(&mut frame, 1.0, 0.0, 99.0, true, 120.0);
    assert!(frame.pixels.iter().all(|pixel| *pixel == 0));
    skin.draw_script_mob(&mut frame, 1.0, 0.0, 100.0, true, 120.0);
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
    let dancer = skin.dancer.as_ref().unwrap();
    assert_eq!(dancer.x, [640.0, 430.0, 856.0, 215.0, 1070.0]);
    assert_eq!(dancer.gauge, [0.0, 0.0, 0.0, 40.0, 80.0]);
}

#[test]
fn nijiiro_tower_gameplay_draws_floor_character_and_life_hud() {
    let Some(skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    assert_eq!(skin.tower_gameplay.floors.len(), 2);
    assert_eq!(skin.tower_gameplay.standing.len(), 2);
    assert_eq!(skin.tower_gameplay.climbing.len(), 4);
    assert_eq!(skin.tower_gameplay.running.len(), 4);

    let mut pixels = vec![0xFF00_0000; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw_tower_gameplay(
        &mut frame,
        1.0,
        875.0,
        5,
        16,
        0.35,
        Some("0"),
        3,
        5,
        Some(500.0),
    );
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0xFF00_0000));
}

#[test]
fn nijiiro_dan_mode_draws_its_background_and_entry_curtain() {
    let Some(skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    assert_eq!(
        (
            skin.dan_certificate_background.as_ref().unwrap().width,
            skin.dan_certificate_background.as_ref().unwrap().height
        ),
        (1280, 720)
    );
    assert!(skin.dan_certificate_screen.is_some());
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw_dan_certificate_background(&mut frame, 1.0);
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
    let before = frame.pixels.to_vec();
    skin.draw_dan_certificate_screen_transition(&mut frame, 1.0, 0.0, true);
    assert_ne!(frame.pixels, before);
    let after = frame.pixels.to_vec();
    skin.draw_dan_certificate_screen_transition(&mut frame, 1.0, 5000.0, true);
    assert_eq!(frame.pixels, after);
}

#[test]
fn dan_gameplay_exam_panel_tracks_only_the_current_medley_segment() {
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let exam = tja_core::DanExamResult {
        exam: tja_core::DanExam {
            individual: true,
            slot: 1,
            kind: tja_core::DanExamType::JudgePerfect,
            red_value: 100,
            gold_value: 150,
            less: false,
        },
        song_index: 1,
        song_title: "segment two".into(),
        value: 25.0,
        status: tja_core::DanExamStatus::Failure,
    };
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw_dan_certificate_exams(
        &mut frame,
        1.0,
        std::slice::from_ref(&exam),
        0,
        2,
        5000.0,
        false,
    );
    assert!(frame.pixels.iter().all(|pixel| *pixel == 0));
    skin.draw_dan_certificate_exams(&mut frame, 1.0, &[exam], 1, 2, 5000.0, false);
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
}

#[test]
fn pocket_dan_panel_displays_global_and_current_exams() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = GameSkin::load(&dir).unwrap();
    let exam = tja_core::DanExamResult {
        exam: tja_core::DanExam {
            individual: false,
            slot: 1,
            kind: tja_core::DanExamType::JudgeBad,
            red_value: 30,
            gold_value: 15,
            less: true,
        },
        song_index: 0,
        song_title: "First".into(),
        value: 12.0,
        status: tja_core::DanExamStatus::BetterSuccess,
    };
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw_dan_certificate_exams(&mut frame, 1.0, &[exam], 1, 3, 5000.0, false);
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
}

#[test]
fn dan_number_clips_a_one_pixel_short_sprite_sheet() {
    let Some(skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let texture = Texture::from_argb(360, 43, vec![0xFFFFFFFF; 360 * 43]);
    let mut pixels = vec![0; 200 * 100];
    let mut frame = Frame::new(&mut pixels, 200, 100);
    skin.dan_certificate_exams.draw_digits(
        &mut frame,
        Some(&texture),
        (36, 44),
        97,
        (40.0, 60.0),
        36.0,
        1.0,
        1.0,
        false,
        true,
        1.0,
    );
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
}

#[test]
fn legacy_gauge_crops_base_and_selects_one_embedded_clear_label() {
    let Some(skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let below = skin.gauge_taiko_sprite_commands(79.0, [0; 4], 1.0);
    let base = below[0].unwrap();
    assert_eq!(base.source, (0, 0, 700, 44));
    assert_eq!(base.destination.3, 44.0);
    let dark = below[2].unwrap();
    assert_eq!(dark.texture, GameplaySpriteTexture::GaugeFill);
    assert_eq!(dark.source, (58, 44, 58, 24));
    let cleared = skin.gauge_taiko_sprite_commands(80.0, [0; 4], 1.0)[2].unwrap();
    assert_eq!(cleared.source, (0, 44, 58, 24));
    assert_eq!(cleared.destination.0, 1038.0);
    assert_eq!(cleared.destination.1, 144.0);
}

fn nijiiro_skin() -> Option<GameSkin> {
    GameSkin::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro"),
    )
    .ok()
}

/// CActImplDancer reads the legacy Nijiiro strip (`2_Dancer/{1..5}`: 5
/// dancers x 15 frames of 348x396) with the bundled SkinConfig.ini
/// `Game_Dancer_*` keys, and CActImplCharacter reads sheet set 0
/// (`11_Characters/0`: Normal 119 / GoGo 118 / Clear 59 frames of
/// 360x184) with its CharaConfig.txt values.
#[test]
fn nijiiro_dancer_and_character_actors_load_their_legacy_assets() {
    let Some(skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };

    let dancer = skin.dancer.as_ref().expect("nijiiro dancer actor");
    assert_eq!(dancer.frames.len(), 5, "one strip per Game_Dancer_X entry");
    assert!(dancer.frames.iter().all(|frames| frames.len() == 15));
    assert_eq!(
        (dancer.frames[0][0].width, dancer.frames[0][0].height),
        (348, 396)
    );
    assert_eq!(dancer.x, vec![640.0, 430.0, 856.0, 215.0, 1070.0]);
    assert!(dancer.y.iter().all(|y| *y == 503.0));
    assert_eq!(dancer.gauge, vec![0.0, 0.0, 0.0, 40.0, 80.0]);
    assert_eq!(dancer.beat, 15.0);
    assert_eq!(dancer.motion.len(), 68, "Game_Dancer_Motion enumeration");
    assert_eq!(dancer.states, vec![DANCER_HIDDEN; 5]);
    assert!(dancer.legacy_strips);
    assert_eq!(dancer.in_interval, 0.0);
    assert_eq!(dancer.out_interval, 0.0);
    assert!(dancer.entrances.iter().all(Vec::is_empty));
    assert!(dancer.exits.iter().all(Vec::is_empty));

    let chara = skin.chara.as_ref().expect("nijiiro character actor");
    assert_eq!(chara.normal.len(), 119);
    assert_eq!(chara.gogo.len(), 118);
    assert_eq!(chara.clear.len(), 59);
    assert_eq!((chara.normal[0].width, chara.normal[0].height), (360, 184));
    assert_eq!(chara.pos, (0.0, 0.0), "Game_Chara_X/Y for 1P");
    assert_eq!(
        chara.resolution,
        (1280.0, 720.0),
        "Chara_Resolution default"
    );
    assert_eq!(chara.motion_normal.len(), 119);
    assert_eq!(chara.motion_gogo.len(), 118);
    assert_eq!(chara.motion_clear.len(), 59);
    assert_eq!(chara.beat_normal, 4.0);
    assert_eq!(chara.beat_gogo, 4.0);
    assert_eq!(chara.beat_clear, 2.0);
}

/// Legacy `2_Dancer/{1..}` strips can add `{n}_In`/`{n}_Out` next to the
/// loop strip and drive them with the same `Game_Dancer_In_*` /
/// `Game_Dancer_Out_*` keys as a current `DancerConfig.txt` set.
#[test]
fn legacy_dancer_strips_load_in_and_out_sets() {
    let root = std::env::temp_dir().join(format!(
        "tjaskin_legacy_dancer_in_out_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let dancer_root = root.join("Graphics/5_Game/2_Dancer");
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/2_Dancer/1/0.png");
    if !source.is_file() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let copy = |name: &str| {
        let path = dancer_root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::copy(&source, path).unwrap();
    };
    copy("1/0.png");
    copy("1/1.png");
    copy("2/0.png");
    copy("1_In/0.png");
    copy("1_In/1.png");
    copy("2_In/0.png");
    copy("1_Out/0.png");
    std::fs::write(
        root.join("SkinConfig.ini"),
        "TjaPocket_SkinFormat=opentaiko-0.5\n\
         Game_Dancer_Motion=0,1\n\
         Game_Dancer_Beat=4\n\
         Game_Dancer_Gauge=0,0\n\
         Game_Dancer_In_Motion=0,1\n\
         Game_Dancer_Out_Motion=0\n\
         Game_Dancer_In_Interval=2\n\
         Game_Dancer_Out_Interval=1\n",
    )
    .unwrap();

    let config = super::SkinConfig::load(&root).unwrap();
    let dancer = super::load_dancer_actor(&root, &config).expect("legacy dancer");
    assert!(dancer.legacy_strips);
    assert_eq!(dancer.frames.len(), 2);
    assert_eq!(dancer.entrances.len(), 2);
    assert_eq!(dancer.entrances[0].len(), 2);
    assert_eq!(dancer.entrances[1].len(), 1);
    assert_eq!(dancer.exits.len(), 2);
    assert_eq!(dancer.exits[0].len(), 1);
    assert!(dancer.exits[1].is_empty());
    assert_eq!(dancer.in_motion, vec![0, 1]);
    assert_eq!(dancer.out_motion, vec![0]);
    assert_eq!(dancer.in_interval, 2.0);
    assert_eq!(dancer.out_interval, 1.0);
    assert!(dancer.has_entrance(0));
    assert!(dancer.has_entrance(1));
    assert!(dancer.has_exit(0));
    assert!(!dancer.has_exit(1));

    let _ = std::fs::remove_dir_all(&root);
}

/// New-format sets keep OpenTaiko's unconditional In/Out states; legacy
/// strips without `_In`/`_Out` keep the immediate hidden<->loop pop, and
/// legacy strips with them animate through the same counter math.
#[test]
fn dancer_state_machine_adds_legacy_in_out_without_changing_current_sets() {
    fn dancer(legacy: bool, entrance: bool, exit: bool, interval: f32) -> super::DancerActor {
        let texture = || tja_render::Texture::from_argb(2, 2, vec![0xFFFF_FFFF; 4]);
        super::DancerActor {
            format: crate::config::SkinFormat::Current,
            legacy_strips: legacy,
            frames: vec![vec![texture(); 3]],
            x: vec![0.0],
            y: vec![0.0],
            motion: vec![0, 1, 2],
            beat: 1.0,
            gauge: vec![50.0],
            states: vec![super::DANCER_HIDDEN],
            entrances: vec![if entrance {
                vec![texture(); 2]
            } else {
                Vec::new()
            }],
            exits: vec![if exit { vec![texture(); 2] } else { Vec::new() }],
            in_motion: vec![0, 1],
            out_motion: vec![0, 1],
            in_interval: if entrance { interval } else { 0.0 },
            out_interval: if exit { interval } else { 0.0 },
            transition: vec![0.0],
            counter: 0.0,
            last_ms: None,
        }
    }

    let mut legacy = dancer(true, true, true, 1.0);
    assert_eq!(
        super::advance_dancer_state(&mut legacy, 0, 100.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::In(0))
    );
    assert_eq!(
        super::advance_dancer_state(&mut legacy, 0, 100.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::In(1))
    );
    assert_eq!(legacy.states, vec![super::DANCER_LOOP]);
    assert_eq!(
        super::advance_dancer_state(&mut legacy, 0, 100.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::Loop(2))
    );
    assert_eq!(
        super::advance_dancer_state(&mut legacy, 0, 0.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::Out(0))
    );
    assert_eq!(
        super::advance_dancer_state(&mut legacy, 0, 0.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::Out(1))
    );
    assert_eq!(
        super::advance_dancer_state(&mut legacy, 0, 0.0, 2.0, 0.25, 2),
        None
    );

    // A legacy strip without entrance art still pops in on the threshold
    // frame, exactly like before this change.
    let mut plain_legacy = dancer(true, false, false, 1.0);
    assert_eq!(
        super::advance_dancer_state(&mut plain_legacy, 0, 100.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::Loop(2))
    );

    // Current sets always enter In, even when the strip is absent, and an
    // interval of 0 settles on Loop without drawing an entrance frame.
    let mut current = dancer(false, false, true, 1.0);
    assert_eq!(
        super::advance_dancer_state(&mut current, 0, 100.0, 2.0, 0.25, 2),
        None
    );
    assert_eq!(current.states, vec![super::DANCER_LOOP]);
    assert_eq!(
        super::advance_dancer_state(&mut current, 0, 100.0, 2.0, 0.25, 2),
        Some(super::DancerFrameSource::Loop(2))
    );
}

/// SimpleStyle ships `2_Dancer/0` as an EMPTY marker and no
/// `11_Characters`, so both actors stay absent and the gameplay pixels
/// match OpenTaiko's missing-preset no-op.
#[test]
fn simplestyle_keeps_the_dancer_and_character_absent() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = GameSkin::load(&dir).expect("bundled skin loads");
    assert!(skin.dancer.is_none(), "2_Dancer/0 is EMPTY");
    assert!(skin.chara.is_none(), "no 11_Characters sheet set");
}

/// CActImplDancer reveals dancer `i` once the gauge reaches
/// `Game_Dancer_Gauge[i]`; the last threshold (80) exhausts the set.
#[test]
fn dancer_visibility_follows_the_gauge_thresholds() {
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let (width, height) = (1280, 720);
    let draw = |skin: &mut GameSkin, gauge: f32| {
        let mut pixels = vec![0u32; width * height];
        skin.draw_game_dancer(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            0.0,
            gauge,
            120.0,
        );
        pixels
    };
    let frames: Vec<_> = [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
        .into_iter()
        .map(|gauge| draw(&mut skin, gauge))
        .collect();
    assert!(
        frames[0].iter().any(|pixel| *pixel != 0),
        "dancer 1 (threshold 0) dances at gauge 0"
    );
    assert!(
        frames[0] == frames[1],
        "the first three dancers already appear at gauge zero"
    );
    assert!(frames[1] != frames[2], "gauge 40 reveals dancer four");
    assert!(frames[2] == frames[3], "no threshold at gauge 60");
    assert!(frames[3] != frames[4], "gauge 80 reveals dancer five");
    assert!(
        frames[4] == frames[5],
        "no dancer is left above the last threshold"
    );
}

/// CActImplDancer: `|BPM|/60 * dt / beat` with the counter resetting at 1
/// before the frame pick, so the last motion entry never shows;
/// CActImplCharacter loops through every motion entry instead.
#[test]
fn training_character_and_dancer_keep_animating_after_rewind() {
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let mut first = vec![0u32; 1280 * 720];
    skin.training_background_ms = Some(1000.0);
    skin.draw_gameplay_characters(
        &mut Frame::new(&mut first, 1280, 720),
        1.0,
        20000.0,
        0.0,
        false,
        120.0,
        false,
    );
    skin.draw_game_dancer(
        &mut Frame::new(&mut first, 1280, 720),
        1.0,
        20000.0,
        0.0,
        120.0,
    );
    let before_character = skin.chara.as_ref().unwrap().legacy_counters;
    let before_dancer = skin.dancer.as_ref().unwrap().counter;
    let mut after = vec![0u32; 1280 * 720];
    for step in 1..=6 {
        after.fill(0);
        skin.training_background_ms = Some(1000.0 + step as f64 * 100.0);
        skin.draw_gameplay_characters(
            &mut Frame::new(&mut after, 1280, 720),
            1.0,
            1000.0 + step as f64 * 100.0,
            0.0,
            false,
            120.0,
            false,
        );
        skin.draw_game_dancer(
            &mut Frame::new(&mut after, 1280, 720),
            1.0,
            1000.0 + step as f64 * 100.0,
            0.0,
            120.0,
        );
    }
    assert_ne!(
        skin.chara.as_ref().unwrap().legacy_counters,
        before_character,
        "rewinding must not freeze the character until song time catches up"
    );
    assert_ne!(
        skin.dancer.as_ref().unwrap().counter,
        before_dancer,
        "dancer must use the same continuous animation clock"
    );
    assert_ne!(first, after, "actual actor pixels must change after rewind");
    let before_pause = skin.chara.as_ref().unwrap().legacy_counters;
    skin.training_background_ms = Some(1900.0);
    skin.draw_gameplay_characters(
        &mut Frame::new(&mut after, 1280, 720),
        1.0,
        1600.0,
        0.0,
        false,
        120.0,
        false,
    );
    assert_ne!(
        skin.chara.as_ref().unwrap().legacy_counters,
        before_pause,
        "character must animate with fixed chart time while training is paused"
    );
}

#[test]
fn dancer_and_character_frames_follow_the_bpm_counter() {
    assert!((advance_beat_counter(0.0, 120.0, 1.0, 15.0) - 2.0 / 15.0).abs() < 1e-6);
    assert_eq!(
        dancer_loop_frame(advance_beat_counter(0.0, 120.0, 1.0, 15.0), 69),
        9
    );
    assert_eq!(
        dancer_loop_frame(advance_beat_counter(0.0, 60.0, 1.0, 15.0), 69),
        4,
        "half the BPM advances the strip half as fast"
    );
    assert_eq!(
        dancer_loop_frame(0.999, 69),
        67,
        "the final entry is skipped"
    );

    assert!((advance_beat_counter(0.0, 120.0, 1.0, 4.0) - 0.5).abs() < 1e-6);
    assert_eq!(chara_looped_frame(0.5, 119), 59);
    assert_eq!(
        chara_looped_frame(0.999, 119),
        118,
        "the loop shows the last entry"
    );
    assert_eq!(
        chara_looped_frame(1.5, 119),
        59,
        "the counter keeps the remainder"
    );

    // Through the draw path: 100ms steps advance both actors (each step
    // stays under the 0.1s delta cap the background clock applies).
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let (width, height) = (1280, 720);
    let mut first = vec![0u32; width * height];
    skin.draw_game_dancer(
        &mut Frame::new(&mut first, width, height),
        1.0,
        0.0,
        100.0,
        120.0,
    );
    let mut stepped = first.clone();
    for step in 1..=20 {
        let mut pixels = vec![0u32; width * height];
        skin.draw_game_dancer(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            step as f64 * 100.0,
            100.0,
            120.0,
        );
        stepped = pixels;
    }
    assert_ne!(
        first, stepped,
        "the dancer strip advances with the BPM clock"
    );

    let mut first = vec![0u32; 720 * 240];
    skin.draw_game_chara(
        &mut Frame::new(&mut first, 720, 240),
        1.0,
        0.0,
        120.0,
        false,
        false,
    );
    let mut half_loop = first.clone();
    for step in 1..=10 {
        let mut pixels = vec![0u32; 720 * 240];
        skin.draw_game_chara(
            &mut Frame::new(&mut pixels, 720, 240),
            1.0,
            step as f64 * 100.0,
            120.0,
            false,
            false,
        );
        half_loop = pixels;
    }
    assert_ne!(
        first, half_loop,
        "the Normal animation advances one Game_Chara_Beat_Normal/2"
    );
}

/// `ReturnDefaultAnime` priority: GoGo time outranks the cleared state,
/// and each state swaps in its own CharaConfig motion strip.
#[test]
fn character_animation_follows_the_gogo_and_clear_state() {
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let (width, height) = (720, 240);
    let draw = |skin: &mut GameSkin, is_clear: bool, is_gogo: bool| {
        let mut pixels = vec![0u32; width * height];
        skin.draw_game_chara(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            0.0,
            120.0,
            is_clear,
            is_gogo,
        );
        pixels
    };
    let normal = draw(&mut skin, false, false);
    let gogo = draw(&mut skin, false, true);
    let clear = draw(&mut skin, true, false);
    let both = draw(&mut skin, true, true);
    assert_ne!(normal, gogo, "GoGo time swaps in the GoGo strip");
    assert_ne!(normal, clear, "the cleared state swaps in the Clear strip");
    assert_ne!(gogo, clear);
    assert_eq!(gogo, both, "GoGo outranks the cleared state");
}

/// A host that records each frame it is asked for. An action ends after `end_after` frames.
type HostCalls = Vec<(&'static str, bool, bool)>;
struct RecordingHost {
    calls: std::sync::Arc<std::sync::Mutex<HostCalls>>,
    end_after: usize,
    played: usize,
}

impl GameplayCharaHost for RecordingHost {
    fn available(&self, _animation: &str) -> bool {
        true
    }

    fn play(&mut self, _frame: &mut Frame, play: CharaPlay) -> bool {
        self.calls
            .lock()
            .unwrap()
            .push((play.animation, play.looping, play.reset_counter));
        if play.looping {
            return false;
        }
        self.played += 1;
        self.played >= self.end_after
    }
}

#[test]
fn scripted_character_plays_the_clear_edge_then_returns_to_the_loop() {
    // CStagePlayScreenCommon.cs:1824 (clear in: the cue of the judgement), CCharacterController.Update (the loop after
    // an action, reset): the cue is applied before the frame that holds it, as the play raises it in that frame
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    skin.set_gameplay_chara_host(Some(Box::new(RecordingHost {
        calls: calls.clone(),
        end_after: 2,
        played: 0,
    })));
    let mut pixels = vec![0; 1280 * 720];
    skin.draw_game_chara(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        0.0,
        120.0,
        false,
        false,
    );
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::Gauge {
        maxed: false,
        cleared: true,
        decrease: false,
        hard: false,
    })]);
    skin.draw_game_chara(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        100.0,
        120.0,
        true,
        false,
    );
    skin.draw_game_chara(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        200.0,
        120.0,
        true,
        false,
    );
    skin.draw_game_chara(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        300.0,
        120.0,
        true,
        false,
    );
    assert_eq!(
        *calls.lock().unwrap(),
        vec![
            ("Game/Normal", true, false),
            ("Game/Clear_In", false, true),
            ("Game/Clear_In", false, false),
            ("Game/Clear", true, true),
            ("Game/Clear", true, false),
        ]
    );
}

#[test]
fn scripted_route_with_no_character_art_asks_the_host_for_nothing() {
    // `00 - None`: no legacy character, so the route has no state and draws nothing (i)
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.chara = None;
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    skin.set_gameplay_chara_host(Some(Box::new(RecordingHost {
        calls: calls.clone(),
        end_after: 1,
        played: 0,
    })));
    let mut pixels = vec![0; 1280 * 720];
    skin.draw_game_chara(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        100.0,
        120.0,
        true,
        false,
    );
    assert!(calls.lock().unwrap().is_empty());
    assert!(pixels.iter().all(|pixel| *pixel == 0));
}

/// One call the CharaScript host received.
#[derive(Clone, Debug, PartialEq)]
struct Trace {
    animation: &'static str,
    looping: bool,
    action: bool,
    place: CharaPlace,
    beat_ms: f64,
}

/// A host that records every frame with its place and beat. A non-looping animation ends after `end_after` calls.
struct TraceHost {
    calls: std::sync::Arc<std::sync::Mutex<Vec<Trace>>>,
    end_after: usize,
    played: usize,
}

impl GameplayCharaHost for TraceHost {
    fn available(&self, _animation: &str) -> bool {
        true
    }

    fn play(&mut self, _frame: &mut Frame, play: CharaPlay) -> bool {
        self.calls.lock().unwrap().push(Trace {
            animation: play.animation,
            looping: play.looping,
            action: play.action,
            place: play.place,
            beat_ms: play.beat_ms,
        });
        if play.looping {
            return false;
        }
        self.played += 1;
        self.played >= self.end_after
    }
}

fn trace_skin(
    end_after: usize,
) -> Option<(GameSkin, std::sync::Arc<std::sync::Mutex<Vec<Trace>>>)> {
    let mut skin = nijiiro_skin()?;
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    skin.set_gameplay_chara_host(Some(Box::new(TraceHost {
        calls: calls.clone(),
        end_after,
        played: 0,
    })));
    Some((skin, calls))
}

fn draw_trace(skin: &mut GameSkin, now_ms: f64, bpm: f32, is_clear: bool, is_gogo: bool) {
    let mut pixels = vec![0; 1280 * 720];
    skin.draw_game_chara(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        now_ms,
        bpm,
        is_clear,
        is_gogo,
    );
}

#[test]
fn scripted_beat_is_the_tempo_over_the_chart_speed_and_follows_the_bpm() {
    // CActPlayPlayInfo.cs:12 msPerGameBeatAbs = |TjaDurationToGameDuration(60000 / dbBPM)| with CTja.cs:4779 (÷ speed)
    let Some((mut skin, calls)) = trace_skin(1) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let mut scene = tja_render::SceneState::empty();
    scene.chart_speed = 0.5;
    skin.set_gameplay_actor_state(&scene);
    draw_trace(&mut skin, 0.0, 120.0, false, false); // 60000 / (120 × 0.5)
    scene.chart_speed = 1.0;
    skin.set_gameplay_actor_state(&scene);
    draw_trace(&mut skin, 100.0, 120.0, false, false); // 60000 / 120
    draw_trace(&mut skin, 200.0, 60.0, false, false); // the BPM change of the chart (CStagePlayScreenCommon.cs:3185)
    let beats: Vec<f64> = calls
        .lock()
        .unwrap()
        .iter()
        .map(|call| call.beat_ms)
        .collect();
    assert_eq!(beats, vec![1000.0, 500.0, 1000.0]);
}

#[test]
fn scripted_failure_loops_the_miss_down_over_go_go_and_clear() {
    // CActImplCharacter.cs:751-762: a failed stage is MISS_DOWN before the go-go loop; the go-go cue recomputes the loop
    // (CStagePlayScreenCommon.cs:3220-3222), and the failure is the tower's (CFloorManagement, FailedStop)
    let Some((mut skin, calls)) = trace_skin(1) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.apply_chara_cues(&[
        cue(tja_core::CharaCue::StageFailed),
        cue(tja_core::CharaCue::GogoStart),
    ]);
    draw_trace(&mut skin, 0.0, 120.0, true, true);
    let last = calls.lock().unwrap().last().cloned().unwrap();
    assert_eq!((last.animation, last.looping), ("Game/Miss_Down", true));
    assert!(calls
        .lock()
        .unwrap()
        .iter()
        .all(|call| call.animation != "Game/Gogo" && call.animation != "Game/Clear"));

    // the same go-go without the failure keeps the go-go loop
    let Some((mut skin, calls)) = trace_skin(1) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::GogoStart)]);
    draw_trace(&mut skin, 0.0, 120.0, true, true);
    assert_eq!(calls.lock().unwrap().last().unwrap().animation, "Game/Gogo");
}

#[test]
fn a_hard_gauge_that_loses_its_clear_fails_the_stage_and_loops_the_miss_down() {
    // CStagePlayScreenCommon.cs:1844-1856: CLEAR_OUT (its update recomputes the loop at cs:1846), then SetStageFailed
    // (cs:1854). The loop is not recomputed again by the action's end, so the failed loop (MISS_DOWN, CActImplCharacter
    // .cs:751-762) shows at the next recompute, here the go-go end (cs:3233)
    let Some((mut skin, calls)) = trace_skin(1) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.apply_chara_cues(&[
        cue(tja_core::CharaCue::Start { cleared: true }),
        cue(tja_core::CharaCue::Gauge {
            maxed: false,
            cleared: false,
            decrease: true,
            hard: true,
        }),
    ]);
    draw_trace(&mut skin, 0.0, 120.0, false, false);
    let calls_after_fall = calls.lock().unwrap().clone();
    assert_eq!(
        (calls_after_fall[0].animation, calls_after_fall[0].action),
        ("Game/Clear_Out", true)
    );
    assert_eq!(
        (calls_after_fall[1].animation, calls_after_fall[1].looping),
        ("Game/Normal", true)
    );
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::GogoEnd)]);
    draw_trace(&mut skin, 100.0, 120.0, false, false);
    let last = calls.lock().unwrap().last().cloned().unwrap();
    assert_eq!((last.animation, last.looping), ("Game/Miss_Down", true));
}

#[test]
fn scripted_balloon_roll_breaks_at_the_balloon_place_and_its_broke_action_then_returns_to_the_stage(
) {
    // CStagePlayScreenCommon.cs:1570 (BALLOON_BREAKING at each hit), 4213-4219 (the roll is removed, then BALLOON_BROKE),
    // CActImplCharacter.cs:485-499 (the placement), 739-742 and 271-279 (the loop after the removal)
    let Some((mut skin, calls)) = trace_skin(2) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::RollHit {
        kusudama: false,
        hits: 1,
    })]);
    draw_trace(&mut skin, 0.0, 120.0, false, false);
    let roll = calls.lock().unwrap().clone();
    assert_eq!(roll.len(), 1, "the breaking action plays first");
    assert_eq!(
        (
            roll[0].animation,
            roll[0].looping,
            roll[0].action,
            roll[0].place
        ),
        ("Game/Balloon_Breaking", false, true, CharaPlace::Balloon)
    );

    // the roll ends broken: the broke action plays at the balloon place, then the loop at the stage
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::RollEnd {
        kusudama: false,
        broken: true,
        hits: 1,
    })]);
    draw_trace(&mut skin, 100.0, 120.0, false, false);
    let all = calls.lock().unwrap().clone();
    assert_eq!(all.len(), 3);
    assert_eq!(
        (all[1].animation, all[1].action, all[1].place),
        ("Game/Balloon_Broke", true, CharaPlace::Balloon)
    );
    assert_eq!(
        (all[2].animation, all[2].looping, all[2].place),
        ("Game/Normal", true, CharaPlace::Stage)
    );
}

/// CActImplCharacter.cs:514-528 for player 1 (the x sign flips on the `i % 2 == 0` side), at 1280x720.
#[test]
fn kusudama_offset_follows_the_entry_success_and_miss_counters() {
    let res = (1280.0, 720.0);
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5;
    // the entry counter at 0 ms (0 ticks): x = (1 - sin 0) × 640 → -640; y = -cos 0 × 360 → -360 (cs:520-521)
    assert!(near(
        kusudama_chara_offset(0.0, None, None, res),
        (-640.0, -360.0)
    ));
    // at 400 ms (1000 ticks, the counter's end) the entry offset is at rest
    assert!(near(
        kusudama_chara_offset(400.0, None, None, res),
        (0.0, 0.0)
    ));
    // the success counter at 200 ms (500 ticks): x = (1 - cos(π/4)) × 640 → -187.5; y = -sin(π/4) × 360 (cs:514-515)
    assert!(near(
        kusudama_chara_offset(400.0, Some(200.0), None, res),
        (-187.5, -254.56)
    ));
    // a finished success counter gives way to the entry counter (cs:514 null after its end)
    assert!(near(
        kusudama_chara_offset(400.0, Some(400.0), None, res),
        (0.0, 0.0)
    ));
    // the miss counter at 300 ms (750 ticks): y = (max(0.75 × 2, 1) - 1) × 720 × 2 = 720 (cs:517-518); x stays 0
    assert!(near(
        kusudama_chara_offset(400.0, None, Some(300.0), res),
        (0.0, 720.0)
    ));
}

#[test]
fn scripted_kusudama_idles_at_its_entry_offset_and_breaks_at_its_success_offset() {
    // CActImplCharacter.cs:745-748 (IDLE while in kusudama), 507-528 (the placement), 4217 (KUSUDAMA_BROKE), then the
    // removal's loop at the stage (cs:4275-4278)
    let Some((mut skin, calls)) = trace_skin(2) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let mut scene = tja_render::SceneState::empty();
    scene.balloon_actor = Some(tja_render::BalloonActorDraw {
        kind: tja_core::NoteType::Kusudama,
        phase: 0,
        elapsed_ms: 0.0,
        entry_elapsed_ms: 0.0,
        position_offset: (0.0, 0.0),
    });
    skin.set_gameplay_actor_state(&scene);
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::KusudamaIn)]);
    draw_trace(&mut skin, 0.0, 120.0, false, false);
    let idle = calls.lock().unwrap().last().cloned().unwrap();
    assert_eq!((idle.animation, idle.looping), ("Game/Kusudama_Idle", true));
    let CharaPlace::Kusudama { offset } = idle.place else {
        panic!("the kusudama is placed by its counters")
    };
    assert!(
        (offset.0 + 640.0).abs() < 0.5 && (offset.1 + 360.0).abs() < 0.5,
        "entry offset {offset:?}"
    );

    calls.lock().unwrap().clear();
    scene.balloon_actor = Some(tja_render::BalloonActorDraw {
        phase: 1,
        elapsed_ms: 200.0,
        ..scene.balloon_actor.unwrap()
    });
    skin.set_gameplay_actor_state(&scene);
    skin.apply_chara_cues(&[cue(tja_core::CharaCue::RollEnd {
        kusudama: true,
        broken: true,
        hits: 1,
    })]);
    draw_trace(&mut skin, 100.0, 120.0, false, false);
    draw_trace(&mut skin, 200.0, 120.0, false, false);
    let broke = calls.lock().unwrap().clone();
    assert_eq!(
        (broke[0].animation, broke[0].action),
        ("Game/Kusudama_Broke", true)
    );
    assert!(matches!(broke[0].place, CharaPlace::Kusudama { .. }));
    // the broke action runs over two frames (end_after 2), then the loop at the stage
    assert_eq!(broke.len(), 3);
    assert_eq!(
        (broke[2].animation, broke[2].place),
        ("Game/Normal", CharaPlace::Stage)
    );
}

#[test]
fn each_kusudama_hit_plays_its_breaking_action_in_the_kusudama_place() {
    // CStagePlayScreenCommon.cs:1556-1559: KUSUDAMA_BREAKING on each hit of the roll (update true, so the loop is
    // recomputed first), and nothing before the first hit (KusudamaRollCount > 0); the place is cs:507-528
    let Some((mut skin, calls)) = trace_skin(9) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.apply_chara_cues(&[
        cue(tja_core::CharaCue::KusudamaIn),
        cue(tja_core::CharaCue::RollHit {
            kusudama: true,
            hits: 1,
        }),
        cue(tja_core::CharaCue::RollHit {
            kusudama: true,
            hits: 2,
        }),
    ]);
    draw_trace(&mut skin, 0.0, 120.0, false, false);
    let played = calls.lock().unwrap().clone();
    assert_eq!(
        played.len(),
        1,
        "the two hits of one frame play one action (the second replaces the first)"
    );
    assert_eq!(
        (played[0].animation, played[0].action),
        ("Game/Kusudama_Breaking", true)
    );
    assert!(matches!(played[0].place, CharaPlace::Kusudama { .. }));

    let Some((mut skin, calls)) = trace_skin(9) else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.apply_chara_cues(&[
        cue(tja_core::CharaCue::KusudamaIn),
        cue(tja_core::CharaCue::RollHit {
            kusudama: true,
            hits: 0,
        }),
    ]);
    draw_trace(&mut skin, 0.0, 120.0, false, false);
    let idle = calls.lock().unwrap().clone();
    assert_eq!(idle.len(), 1);
    assert_eq!(
        (idle[0].animation, idle[0].looping, idle[0].action),
        ("Game/Kusudama_Idle", true, false)
    );
}

#[test]
fn a_first_miss_recomputes_the_loop_before_its_flag_is_set() {
    // CStagePlayScreenCommon.cs:1846 (CLEAR_OUT recomputes the loop while bIsMiss is still false), cs:2051 (the flag),
    // cs:2053-2054 and cs:1864-1872 (the first miss's reaction, which recomputes the loop again)
    let always: &dyn Fn(&str) -> bool = &|_: &str| true;
    let mut f = CharaFlags::default();
    chara_apply_cue(&mut f, tja_core::CharaCue::Start { cleared: true }, always);
    chara_apply_cue(
        &mut f,
        tja_core::CharaCue::Gauge {
            maxed: false,
            cleared: false,
            decrease: true,
            hard: false,
        },
        always,
    );
    assert_eq!(f.loop_name, "Game/Normal");
    assert_eq!(f.action, Some("Game/Clear_Out"));
    chara_apply_cue(&mut f, tja_core::CharaCue::MissFlag, always);
    assert_eq!(
        f.loop_name, "Game/Normal",
        "the flag alone does not recompute the loop"
    );
    chara_apply_cue(&mut f, tja_core::CharaCue::CountMiss, always);
    assert_eq!(f.loop_name, "Game/Miss");
    assert_eq!(f.action, Some("Game/Miss_In"));
}

/// A cue raised at time 0.
fn cue(cue: tja_core::CharaCue) -> tja_core::CharaCueEvent {
    tja_core::CharaCueEvent { time_ms: 0.0, cue }
}

#[test]
fn character_actions_trigger_once_and_return_to_independent_max_motion() {
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    let chara = skin.chara.as_mut().unwrap();
    chara.format = crate::config::SkinFormat::Current;
    chara.clear_max = vec![
        Texture::solid(2, 2, 0xFFAA0000),
        Texture::solid(2, 2, 0xFF00AA00),
    ];
    chara.motion_clear_max = vec![1, 0];
    chara.beat_clear_max = 4.0;
    chara.actions = std::array::from_fn(|index| CharacterAnimation {
        frames: vec![Texture::solid(2, 2, 0xFF000001 + index as u32)],
        motion: vec![0],
        beat: 1.0,
    });
    chara.miss_loops = std::array::from_fn(|index| CharacterAnimation {
        frames: vec![Texture::solid(2, 2, 0xFF00000A + index as u32)],
        motion: vec![0],
        beat: 1.0,
    });
    let draw = |skin: &mut GameSkin, time, clear, maxed| {
        let mut pixels = vec![0; 4];
        skin.draw_game_chara_with_max(
            &mut Frame::new(&mut pixels, 2, 2),
            1.0,
            time,
            120.0,
            clear,
            false,
            maxed,
        );
        pixels[0]
    };
    assert_eq!(draw(&mut skin, 0.0, true, false), 0xFF000001, "Clearin");
    assert_eq!(draw(&mut skin, 100.0, true, true), 0xFF000002, "Soulin");
    assert_eq!(
        draw(&mut skin, 600.0, true, true),
        0xFF000002,
        "final Soulin frame"
    );
    assert_eq!(
        draw(&mut skin, 600.0, true, true),
        0xFF00AA00,
        "MAX uses its own motion rather than Clear's motion indices"
    );
    assert_eq!(draw(&mut skin, 700.0, true, false), 0xFF000003, "Soulout");
    assert_eq!(draw(&mut skin, 800.0, false, false), 0xFF000004, "Clearout");
    let mut scene = tja_render::SceneState::empty();
    scene.combo = 11;
    skin.set_gameplay_actor_state(&scene);
    assert_eq!(
        draw(&mut skin, 900.0, false, false),
        0xFF000005,
        "10combo survives a display frame that skips combo 10"
    );
    scene.combo = 20;
    skin.set_gameplay_actor_state(&scene);
    assert_eq!(draw(&mut skin, 1000.0, false, false), 0xFF000005);
    assert!(
        skin.chara.as_ref().unwrap().action.unwrap().0 > 0.0,
        "the same running combo animation is not restarted"
    );
    scene.character_misses = 1;
    skin.set_gameplay_actor_state(&scene);
    assert_eq!(draw(&mut skin, 1100.0, false, false), 0xFF000007, "MissIn");
    draw(&mut skin, 1600.0, false, false);
    assert_eq!(
        draw(&mut skin, 1600.0, false, false),
        0xFF00000A,
        "Miss loop"
    );
    scene.character_misses = 6;
    skin.set_gameplay_actor_state(&scene);
    assert_eq!(
        draw(&mut skin, 1700.0, false, false),
        0xFF000008,
        "MissDownIn"
    );
    draw(&mut skin, 2200.0, false, false);
    assert_eq!(
        draw(&mut skin, 2200.0, false, false),
        0xFF00000B,
        "MissDown loop"
    );
    scene.character_misses = 0;
    skin.set_gameplay_actor_state(&scene);
    assert_eq!(draw(&mut skin, 2300.0, false, false), 0xFF000009, "Return");
}

#[test]
fn judgement_meter_uses_small_digits_when_optional_large_row_is_empty() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = GameSkin::load(&root).unwrap();
    skin.result_number_large_row = false;
    let numbers = Texture::from_argb(
        44,
        8,
        (0..352)
            .map(|i| if i < 176 { 0xFFFFFFFF } else { 0 })
            .collect(),
    );
    let mut pixels = vec![0; 40 * 8];
    skin.draw_game_number(
        &mut Frame::new(&mut pixels, 40, 8),
        &numbers,
        0,
        (10., 0.),
        4.,
        0.,
        true,
        false,
        1.,
    );
    assert!(pixels.contains(&0xFFFFFFFF));
}

#[test]
fn judgement_meter_multidigit_counts_read_left_to_right() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let skin = GameSkin::load(&root).unwrap();
    let numbers = Texture::from_argb(
        44,
        8,
        (0..352)
            .map(|i| 0xFF000000 | (((i % 44 / 4 + 1) as u32) << 8) | 1)
            .collect(),
    );
    let mut pixels = vec![0; 40 * 8];
    skin.draw_game_number(
        &mut Frame::new(&mut pixels, 40, 8),
        &numbers,
        123,
        (16., 0.),
        4.,
        0.,
        false,
        false,
        1.,
    );
    // OpenTaiko anchors the least significant digit at the right edge.
    assert_eq!(pixels[2 * 40 + 15], 0xFF000201);
    assert_eq!(pixels[2 * 40 + 19], 0xFF000301);
    assert_eq!(pixels[2 * 40 + 23], 0xFF000401);
}

#[test]
fn balloon_character_switch_is_committed_in_the_same_foreground_actor_pass() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = GameSkin::load(&root).unwrap();
    skin.roll_skin.actor[0] = vec![Texture::solid(16, 16, 0xFFFF00FF)];
    let mut pixels = vec![0; 1280 * 720];
    let actor = tja_render::BalloonActorDraw {
        kind: tja_core::NoteType::Balloon,
        phase: 0,
        elapsed_ms: 50.0,
        entry_elapsed_ms: 50.0,
        position_offset: (0.0, 0.0),
    };
    for active in [false, true, true, false, true, false] {
        skin.set_balloon_actor(active.then_some(actor));
        pixels.fill(0);
        skin.draw_gameplay_characters(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            100.0,
            0.0,
            false,
            120.0,
            false,
        );
        assert_eq!(
            pixels.contains(&0xFFFF00FF),
            active,
            "balloon pose must switch with the normal character in one published bitmap"
        );
    }
}

#[test]
fn character_one_shot_sampling_preserves_legacy_and_current_terminal_frames() {
    let animation = CharacterAnimation {
        frames: vec![
            Texture::solid(1, 1, 0xFF000001),
            Texture::solid(1, 1, 0xFF000002),
        ],
        motion: vec![1, 0, 1],
        beat: 1.5,
    };
    assert!(
        !animation.sample(0.75, false).1,
        "current ends at counter 1"
    );
    assert!(animation.sample(1.0, false).1);
    assert!(
        animation.sample(0.5, true).1,
        "legacy stops on last direct frame"
    );
    assert_eq!(animation.sample(2.0, false).0.unwrap().width, 1);
}

#[test]
fn rainbow_frames_beyond_android_cache_remain_available_to_cpu_renderer() {
    let Some(mut skin) = nijiiro_skin() else {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    };
    skin.gauge_rainbow = (0..130)
        .map(|i| Texture::solid(2, 2, 0xFF000000 | i))
        .collect();
    let mut indices = Vec::new();
    assert!(
        skin.visit_gauge_fill_sprites(100.0, 129.0 * 50.0, 1.0, |draw| {
            if draw.texture == GameplaySpriteTexture::GaugeRainbow {
                indices.push(draw.dynamic_texture_index.unwrap());
                assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut [0; 4], 2, 2), draw));
            }
            true
        })
    );
    assert_eq!(
        indices,
        vec![129, 0],
        "animation length is independent of Android cache capacity"
    );
}

#[test]
fn character_loader_reads_original_skin_values_and_official_current_beat_keys() {
    let dir = std::env::temp_dir().join(format!("character-keys-{}", std::process::id()));
    let root = dir.join("Graphics/5_Game/1_Chara");
    std::fs::create_dir_all(root.join("Normal")).unwrap();
    let image = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/1_Chara/Normal/0.png");
    if !image.is_file() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    std::fs::copy(image, root.join("Normal/0.png")).unwrap();
    std::fs::write(
        dir.join("SkinConfig.ini"),
        "Game_Chara_Beat_Normal=7\nGame_Chara_X=123,0\n",
    )
    .unwrap();
    std::fs::write(root.join("CharaConfig.txt"),
        "Game_Chara_Beat_Normal=3\nGame_Chara_Beat_GoGoStartMax=3.25\nGame_Chara_Beat_GoGoStartClear=4.5\n").unwrap();
    let actor = load_chara_actor(&dir, &SkinConfig::load(&dir).unwrap()).unwrap();
    assert_eq!(actor.beat_normal, 7.0, "legacy source uses SkinConfig");
    assert_eq!(actor.pos.0, 123.0);
    assert_eq!(actor.beat_gogo_start_max, 3.25);
    assert_eq!(actor.beat_gogo_start_clear, 4.5);
    std::fs::rename(root.join("Normal"), root.join("GoGo")).unwrap();
    let actor = load_chara_actor(&dir, &SkinConfig::load(&dir).unwrap()).unwrap();
    assert!(
        actor.normal.is_empty() && actor.gogo.len() == 1,
        "missing optional Normal art must not suppress other character actions"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn additive_effect_blend_uses_open_taiko_default_and_flag() {
    assert_eq!(configured_blend_mode(None), BlendMode::Add);
    assert_eq!(configured_blend_mode(Some("OFF")), BlendMode::Normal);
    assert_eq!(configured_blend_mode(Some("ON")), BlendMode::Add);
}

fn dan_exam(
    kind: tja_core::DanExamType,
    red: i32,
    gold: i32,
    less: bool,
    value: f64,
    status: tja_core::DanExamStatus,
) -> tja_core::DanExamResult {
    tja_core::DanExamResult {
        exam: tja_core::DanExam {
            slot: 1,
            individual: false,
            kind,
            red_value: red,
            gold_value: gold,
            less,
        },
        song_index: 0,
        song_title: String::new(),
        value,
        status,
    }
}

fn dan_live(amount: i64, after_last_chip: bool) -> tja_core::DanExamLive {
    tja_core::DanExamLive {
        amount,
        notes_max: 100.0,
        notes_remaining: 50.0,
        after_last_chip,
        ..Default::default()
    }
}

/// The skin draws the core's reach status: at the last chip it is the clear
/// status derived from `Dan_C.Amount`, so a failed exam shows the Failed
/// overlay and grey digits.
#[test]
fn dan_reach_final_judge_follows_the_clear_status() {
    use tja_core::{DanExamStatus as S, DanExamType as T};
    for (amount, expected) in [
        (50, DanReachStatus::Failure),
        (100, DanReachStatus::SuccessOrBetter),
        (150, DanReachStatus::BetterSuccess),
    ] {
        let exam = dan_exam(T::JudgePerfect, 100, 150, false, amount as f64, S::Failure);
        assert_eq!(
            tja_core::update_dan_reach(
                &exam.exam,
                &dan_live(amount, true),
                DanReachStatus::Unknown
            ),
            expected,
            "amount {amount}"
        );
    }
    // A Gauge exam only finalises at the last note, so a mid-song value
    // stays on the percentage ladder (40 of 80 is exactly 50%: High).
    let gauge = dan_exam(T::Gauge, 80, 100, false, 40.0, S::Failure);
    assert_eq!(
        tja_core::update_dan_reach(&gauge.exam, &dan_live(40, false), DanReachStatus::Unknown),
        DanReachStatus::High
    );
    assert_eq!(
        tja_core::update_dan_reach(&gauge.exam, &dan_live(39, false), DanReachStatus::Unknown),
        DanReachStatus::Low
    );
}

/// GetIdxExamGaugeTexture: Normal / Reach / Clear, with `Unknown` counted
/// as Clear only for less-than exams.
#[test]
fn dan_gauge_texture_rows_match_the_reach_status_table() {
    use DanReachStatus as R;
    assert_eq!(R::Failure.gauge_texture_row(false), 0);
    assert_eq!(R::Danger.gauge_texture_row(false), 0);
    assert_eq!(R::Low.gauge_texture_row(false), 0);
    assert_eq!(R::High.gauge_texture_row(false), 1);
    assert_eq!(R::NearerSuccess.gauge_texture_row(false), 1);
    assert_eq!(R::SuccessOrBetter.gauge_texture_row(false), 2);
    assert_eq!(R::NearBetterSuccess.gauge_texture_row(false), 2);
    assert_eq!(R::BetterSuccess.gauge_texture_row(false), 2);
    assert_eq!(R::Unknown.gauge_texture_row(false), 0);
    assert_eq!(R::Unknown.gauge_texture_row(true), 2);
    // Flash speeds: 2 for the nearer states, 1 for near/danger only.
    assert_eq!(R::NearerBetterSuccess.flash_speed(), 2.0);
    assert_eq!(R::Danger.flash_speed(), 1.0);
    assert_eq!(R::High.flash_speed(), 0.0);
    assert_eq!(R::Failure.flash_speed(), 0.0);
}

/// `Dan_Cert`'s rainbow counters tick once per displayed gold exam row,
/// 30ms per frame, so a frozen capture that repeats the same segment time
/// would otherwise keep the first frame forever.
/// `Dan_Cert.Start` creates the rainbow counters for the segment, and the frames of
/// a rainbow segment tick them to the segment clock. When the counter runs from the
/// segment start, the phase is the number of 30 ms steps since then, mod the frame
/// count (150000 / 30 = 5000, 5000 mod 74 = 42), whatever the frame cadence.
#[test]
fn dan_rainbow_phase_is_the_segment_clock_in_30ms_steps() {
    let phase_at = |cadence_ms: f64, legacy: bool| {
        let mut anim = DanExamAnimation::default();
        anim.start_rainbow(74, 50.0, legacy);
        let mut t = 0.0;
        while t < 150_000.0 {
            t += cadence_ms;
            anim.tick_rainbow(t);
        }
        anim.rainbow_index(74)
    };
    assert_eq!(phase_at(10.0, false), 42);
    assert_eq!(phase_at(25.0, false), 42);
    assert_eq!(phase_at(50.0, false), 42);
    assert_eq!(phase_at(10.0, true), 42);
    assert_eq!(phase_at(50.0, true), 42);
}

/// A rainbow that starts late (124.55 s, the roll gold border of the 十段 probe) takes
/// the whole lag at its first tick. 0.7.0.7 `TickLoop` takes eight steps, then
/// `TickLoopJump` adds `4143 % 74 = 73` once: 8 + 73 > 73, so the value resets to
/// `Begin` (CCounter.cs:239-240). The phase is then counted from that tick, and at
/// 150 s it is 35, not the 42 of a counter running from the segment start.
#[test]
fn dan_rainbow_late_start_catch_up_resets_to_begin_in_0_7() {
    let mut anim = DanExamAnimation::default();
    anim.start_rainbow(74, 50.0, false);
    anim.tick_rainbow(124_550.0);
    assert_eq!(anim.rainbow_index(74), 0);
    anim.tick_rainbow(124_560.0);
    assert_eq!(anim.rainbow_index(74), 1);
    let mut t = 124_560.0;
    while t < 150_000.0 {
        t += 10.0;
        anim.tick_rainbow(t);
    }
    // (150000 - 124530) / 30 = 849 steps from the reset, 849 mod 74 = 35.
    assert_eq!(anim.rainbow_index(74), 35);
}

/// The number of rainbow rows in a frame does not change the counter: `draw` ticks once
/// when any row is rainbow, and the same clock value makes a second tick a no-op.
#[test]
fn dan_rainbow_row_count_does_not_change_the_speed() {
    let run = |rows_per_frame: usize| {
        let mut anim = DanExamAnimation::default();
        anim.start_rainbow(74, 50.0, false);
        let rows = vec![true; rows_per_frame];
        let mut t = 0.0;
        while t < 60_000.0 {
            t += 10.0;
            if rows.iter().any(|&rainbow| rainbow) {
                anim.tick_rainbow(t);
            }
        }
        (anim.rainbow_anime.value, anim.rainbow_opacity.value)
    };
    assert_eq!(run(1), run(2));
    assert_eq!(run(1), run(5));
    // 60000 / 30 = 2000 steps, 2000 mod 74 = 2.
    assert_eq!(run(1).0, 2);
}

/// `TickLoopJump` (0.7.0.7) adds `steps % period` once and resets an overflow to
/// `Begin` (CCounter.cs:239-240). 0.5.3 steps one whole interval at a time, so the
/// same 20-step gap wraps to 6 there.
#[test]
fn dan_rainbow_long_gap_resets_to_begin_in_0_7_and_wraps_in_0_5_3() {
    let mut current = RainbowCounter::start(0, 73, 30.0, 0.0, false);
    let mut legacy = RainbowCounter::start(0, 73, 30.0, 0.0, true);
    current.value = 60;
    legacy.value = 60;
    // 600 ms = 20 steps: eight in the loop (60 -> 68), then 12 in TickLoopJump (68 + 12 = 80 > 73).
    current.tick_loop(600.0);
    legacy.tick_loop(600.0);
    assert_eq!(current.value, 0);
    assert_eq!(legacy.value, 6);
}

#[test]
fn dan_rainbow_opacity_uses_integer_crossfade_like_ctrainbowopacity() {
    let mut anim = DanExamAnimation::default();
    anim.start_rainbow(74, 50.0, false);
    anim.rainbow_opacity.value = 25;
    // 25 * 255 / 49 = 130 (integer division), as `CurrentValue * 255 / EndValue`.
    assert_eq!(anim.rainbow_crossfade(), 130.0 / 255.0);
}

/// Dan_Cert.DrawExam origins with the Open-World Memories GameConfig
/// values (`Game_DanC_Y=174,438`, `Size=1509,138`, `Padding=14`).
#[test]
fn dan_gauge_rows_use_the_dan_cert_origin_and_three_row_pitch() {
    let dir = std::env::temp_dir().join(format!("tja-dan-geometry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SkinConfig.ini"),
        "Resolution=1920,1080\n\
         Game_DanC_Size=1509,138\n\
         Game_DanC_X=1211,105,105,105\n\
         Game_DanC_Y=174,438,438,438\n\
         Game_DanC_Base_Offset_X=0,754\n\
         Game_DanC_Base_Offset_Y=0,0\n\
         Game_DanC_Padding=14\n\
         Game_DanC_Offset=389,41\n\
         Game_DanC_Number_Small_Number_Offset=428,57\n\
         Game_DanC_Exam_Offset=333,41\n",
    )
    .unwrap();
    let config = SkinConfig::load(&dir).unwrap();
    let exams = DanCertificateExams::load(&dir, &config);
    let rows: Vec<_> = (0..4).map(|position| exams.row_layout(position)).collect();
    assert_eq!(
        rows[0],
        DanRowLayout {
            bar_x: 105.0,
            bar_y: 590.0,
            lower_y: 742.0
        }
    );
    assert_eq!(
        rows[1],
        DanRowLayout {
            bar_x: 105.0,
            bar_y: 742.0,
            lower_y: 894.0
        }
    );
    assert_eq!(
        rows[2],
        DanRowLayout {
            bar_x: 105.0,
            bar_y: 894.0,
            lower_y: 1046.0
        }
    );
    // The fourth exam starts the small-gauge column.
    assert_eq!(
        rows[3],
        DanRowLayout {
            bar_x: 859.0,
            bar_y: 590.0,
            lower_y: 742.0
        }
    );
    // Gauge fill: bottom-based at lower_y - Game_DanC_Offset[1], spanning
    // the rail texture height (81px in this skin family).
    let gauge_bottom = rows[0].lower_y - exams.dan_offset.1;
    assert_eq!(gauge_bottom, 701.0);
    assert_eq!(exams.dan_offset.0, 389.0);
    assert_eq!(exams.number_offset, (428.0, 57.0));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Counter_Text opens only after Counter_Wait: 2299ms from the first song
/// start, 3299ms after a curtain close between songs.
#[test]
fn dan_song_title_window_follows_counter_wait() {
    assert_eq!(dan_song_title_opacity(true, 2298.0), None);
    assert_eq!(dan_song_title_opacity(true, 2299.0), Some(1.0));
    assert_eq!(dan_song_title_opacity(true, 4299.0), Some(1.0));
    assert!(dan_song_title_opacity(true, 5150.0).unwrap() < 0.2);
    assert_eq!(dan_song_title_opacity(true, 5199.0), None);
    assert_eq!(dan_song_title_opacity(false, 3298.0), None);
    assert_eq!(dan_song_title_opacity(false, 3299.0), Some(1.0));
    assert_eq!(dan_song_title_opacity(false, 6198.0), Some(0.0));
    assert_eq!(dan_song_title_opacity(false, 6199.0), None);
}

/// `Dan_Cert.IsAnimating` stays set through both counters: the game panel
/// is hidden until the song title ends (CActPlayPanelString.cs:186).
#[test]
fn dan_certificate_animation_spans_both_counters() {
    assert!(dan_certificate_animating(true, 0.0));
    assert!(dan_certificate_animating(true, 5197.0));
    assert!(!dan_certificate_animating(true, 5198.0));
    assert!(dan_certificate_animating(false, 0.0));
    assert!(dan_certificate_animating(false, 6196.0));
    assert!(!dan_certificate_animating(false, 6197.0));
}

/// MiniNumber.png is 344px wide for ten 35px cells: the tenth cell and the
/// one-pixel cell offset must clip instead of dropping the whole number.
#[test]
fn dan_mini_number_uses_the_short_sheet_cells() {
    let sheet = Texture::from_argb(344, 84, vec![0xFFFF_FFFF; 344 * 84]);
    let mut pixels = vec![0u32; 200 * 100];
    let mut frame = Frame::new(&mut pixels, 200, 100);
    DanCertificateExams::draw_mini_number(
        &mut frame,
        Some(&sheet),
        (35, 42),
        65,
        (60.0, 60.0),
        14.0,
        true,
        1.0,
        1.0,
    );
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
}
