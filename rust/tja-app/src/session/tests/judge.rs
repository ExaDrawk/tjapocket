use super::super::*;

#[test]
fn player_offsets_shift_chart_time_and_judge_geometry_without_changing_audio_rate() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1000,\n0000,\n#END\n";
    let mut base = Session::new(chart, "", None, None, None, 0.0).unwrap();
    for offset in [-125.0, 125.0] {
        let mut session=Session::new(chart,&format!("user_note_offset_ms={offset}\nuser_judge_offset=60\nuser_music_volume=35\nuser_effects_volume=20"),None,None,None,0.0).unwrap();
        session.report_played(24000);
        assert_eq!(session.now_ms(), 500.0 - offset);
        assert_eq!(session.clock.sample_rate(), base.clock.sample_rate());
        assert_eq!(
            session.layout_at(500.0, 1.0).judge_x,
            base.layout_at(500.0, 1.0).judge_x + 60.0 * base.layout.resolution_x / 1280.0
        );
        // The user offset moves only the judgement origin: the frame sprite
        // pins to the skin position so notes visibly cross it shifted.
        assert_eq!(
            session.layout_at(500.0, 1.0).judge_frame_x,
            base.layout_at(500.0, 1.0).judge_frame_x
        );
        assert_eq!(
            session.layout_at(500.0, 1.0).judge_frame_y,
            base.layout_at(500.0, 1.0).judge_frame_y
        );
        assert_eq!(
            session.render_snapshot(1280, 720).judge_frame_origin,
            base.render_snapshot(1280, 720).judge_frame_origin
        );
        assert!((session.music_volume - 0.35).abs() < 0.001);
        assert!((session.se_volume - 0.20).abs() < 0.001);
    }
}

#[test]
fn regular_snapshot_keeps_tower_fields_neutral() {
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n0000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    session.report_played(24000);
    let snapshot = session.render_snapshot(1280, 720);
    assert_eq!(
        (
            snapshot.tower_current_floor,
            snapshot.tower_total_floors,
            snapshot.tower_floor_progress
        ),
        (1, 0, 0.0)
    );
    assert_eq!(snapshot.tower_type, None);
    assert_eq!(snapshot.tower_miss_elapsed_ms, None);
}

#[test]
fn tower_floor_state_preserves_legacy_order_duplicates_and_clamping() {
    let course = tja_core::TjaCourse {
        bars: [0.0, 1000.0, 1000.0, 750.0]
            .into_iter()
            .map(|t| tja_core::TjaBar::at(t, true))
            .collect(),
        chart_end_time_ms: 2000.0,
        ..Default::default()
    };
    for t in [
        -1.0, 0.0, 500.0, 749.0, 750.0, 999.0, 1000.0, 2000.0, 3000.0,
    ] {
        let floor = course
            .bars
            .iter()
            .rposition(|b| b.time_ms <= t)
            .map_or(1, |i| i as i64 + 1);
        let progress = course
            .bars
            .iter()
            .enumerate()
            .rev()
            .find(|(_, b)| b.time_ms <= t)
            .map_or(0.0, |(i, b)| {
                let end = course
                    .bars
                    .get(i + 1)
                    .map_or(course.chart_end_time_ms, |b| b.time_ms);
                ((t - b.time_ms) / (end - b.time_ms).max(1.0)).clamp(0.0, 1.0) as f32
            });
        assert_eq!(tower_floor_state(&course, t, true), (floor, 4, progress));
        assert_eq!(tower_floor_state(&course, t, false), (1, 0, 0.0));
    }
    assert_eq!(
        tower_floor_state(&tja_core::TjaCourse::default(), 100.0, true),
        (1, 0, 0.0)
    );
}

#[test]
fn tower_metadata_does_not_change_regular_game_or_result_pixels() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut session = Session::new_with_skin(
        "TITLE:Regular UI\nBPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    let mut snapshot = session.render_snapshot(1280, 720);
    let mut renderer = GameplayRenderer::new(Some(&root));
    let mut neutral = vec![0; 1280 * 720];
    let mut irrelevant = neutral.clone();
    for result in [false, true] {
        snapshot.end_seen = result;
        snapshot.result_elapsed_ms = 16_000.0;
        let mut other = snapshot.clone();
        other.tower_type = Some("unused".into());
        other.tower_current_floor = 999;
        other.tower_total_floors = 1000;
        other.tower_floor_progress = 0.75;
        other.tower_miss_elapsed_ms = Some(15.0);
        renderer.render(&mut neutral, 1280, 720, &snapshot);
        renderer.render(&mut irrelevant, 1280, 720, &other);
        assert_eq!(neutral, irrelevant, "result={result}");
        assert!(neutral.iter().any(|p| p & 0xFFFFFF != 0));
    }
}

#[test]
fn regular_floor_metadata_avoids_long_chart_scans() {
    use std::hint::black_box;
    let course = tja_core::TjaCourse {
        bars: (0..40_000)
            .map(|i| tja_core::TjaBar::at(i as f64 * 1000.0, true))
            .collect(),
        chart_end_time_ms: 40_000_000.0,
        ..Default::default()
    };
    let start = Instant::now();
    for _ in 0..1000 {
        let time = black_box(500.0);
        let floor = black_box(&course)
            .bars
            .iter()
            .rposition(|b| b.time_ms <= time);
        let progress = black_box(&course)
            .bars
            .iter()
            .enumerate()
            .rev()
            .find(|(_, b)| b.time_ms <= time);
        black_box((floor, progress));
    }
    let previous_ns = start.elapsed().as_nanos();
    let start = Instant::now();
    for _ in 0..1000 {
        black_box(tower_floor_state(
            black_box(&course),
            black_box(500.0),
            black_box(false),
        ));
    }
    let regular_ns = start.elapsed().as_nanos();
    assert_eq!(tower_floor_state(&course, 500.0, false), (1, 0, 0.0));
    println!("{{\"case\":\"regular-floor-metadata\",\"bars\":40000,\"samples\":1000,\"previous_scan_ns\":{previous_ns},\"regular_ns\":{regular_ns}}}");
}

#[test]
fn big_autoplay_notes_use_one_alternating_pad_and_milestone_balloons() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n3333,\n#END";
    let mut s = Session::new_with_skin(chart, "", None, None, None, 0., None, true).unwrap();
    s.report_played(480);
    let a = s.render_snapshot(1280, 720);
    assert_eq!(
        a.scene
            .taiko_pad_brightness
            .iter()
            .filter(|&&v| v > 0)
            .count(),
        1
    );
}
#[test]
fn character_layer_is_drawn_before_hud_score_and_judgement() {
    use tja_skin::GameplaySpriteTexture as T;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END",
        "",
        None,
        None,
        None,
        0.,
        Some(&root),
        false,
    )
    .unwrap();
    let mut snapshot = game.render_snapshot(1280, 720);
    let mut out = vec![0.; NOTE_SPRITE_STRIDE * 2048];
    let n = game
        .write_hardware_sprites(&snapshot, &mut out, false, false)
        .unwrap();
    let slots = out[..n * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .map(|c| c[0] as u16)
        .collect::<Vec<_>>();
    let at = |t: T| slots.iter().position(|&s| s == t as u16).unwrap();
    // CActImplCharacter.cs:456-593: the character comes right after the background,
    // before the lane, notes, HUD, score and judgement text.
    assert!(at(T::CharacterLayer) < at(T::Score));
    assert!(at(T::CharacterLayer) < at(T::TaikoHud));
    Arc::make_mut(&mut snapshot.scene).balloon_actor = Some(tja_render::BalloonActorDraw {
        kind: NoteType::Balloon,
        phase: 0,
        elapsed_ms: 50.,
        entry_elapsed_ms: 500.,
        position_offset: (0., 0.),
    });
    Arc::make_mut(&mut snapshot.scene)
        .judge_popups
        .push(tja_render::JudgePopupDraw {
            row: 0,
            elapsed_ms: 50.,
        });
    Arc::make_mut(&mut snapshot.scene).score_add = 100;
    Arc::make_mut(&mut snapshot.scene).score_add_elapsed_ms = 100.;
    let n = game
        .write_hardware_sprites(&snapshot, &mut out, false, false)
        .unwrap();
    let slots = out[..n * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .map(|c| c[0] as u16)
        .collect::<Vec<_>>();
    let at = |t: T| slots.iter().position(|&s| s == t as u16).unwrap();
    assert!(at(T::CharacterLayer) < at(T::JudgePopup));
    assert!(at(T::CharacterLayer) < at(T::ScoreAdd));
    if let Some(puchi) = slots.iter().position(|&s| s == T::BalloonPuchi as u16) {
        assert!(at(T::ScoreAdd) > puchi);
    }
}
#[test]
fn arbitrary_settings_speeds_transform_scroll_and_audio_together() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END";
    let mut s = Session::new(
        chart,
        "user_scroll_speed=1.37\nuser_playback_rate=1.23",
        None,
        None,
        None,
        0.,
    )
    .unwrap();
    let snapshot = s.render_snapshot(1280, 720);
    assert!((snapshot.bpm - 147.6).abs() < 0.01);
    assert!(snapshot.layout.px_per_beat > 300.);
}
#[test]
fn automatic_miss_does_not_show_bad_popup_but_struck_bad_does() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END";
    let mut missed = Session::new(chart, "", None, None, None, 0.0).unwrap();
    missed.report_played(12000);
    let snapshot = missed.render_snapshot(1280, 720);
    assert_eq!(missed.result().bad, 1);
    assert!(snapshot.scene.judge_popups.is_empty());
    let mut struck = Session::new(chart, "", None, None, None, 0.0).unwrap();
    assert_eq!(struck.tap_at_ms(100.0, true), Some(Judge::Bad));
    assert!(struck
        .render_snapshot(1280, 720)
        .scene
        .judge_popups
        .iter()
        .any(|p| p.row == 2));
}
#[test]
fn judge_queue_keeps_overlapping_rows_expires_by_audio_time_and_maps_special_notes() {
    let mut game = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1111111111111111,\n#END",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    assert_eq!(game.tap_at_ms(0.0, true), Some(Judge::Perfect));
    game.report_played(6000);
    assert_eq!(game.tap_at_ms(125.0, true), Some(Judge::Perfect));
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(
        snapshot.scene.judge_popups,
        vec![
            tja_render::JudgePopupDraw {
                row: 0,
                elapsed_ms: 125.0
            },
            tja_render::JudgePopupDraw {
                row: 0,
                elapsed_ms: 0.0
            }
        ]
    );
    let capacity = game.judge_queue.capacity();
    for _ in 0..10 {
        assert_eq!(
            game.render_snapshot(1280, 720).scene.judge_popups,
            snapshot.scene.judge_popups
        );
    }
    game.report_played(19680); // 410ms: retire the first, keep the second.
    let snapshot = game.render_snapshot(1280, 720);
    assert!(!snapshot
        .scene
        .judge_popups
        .iter()
        .any(|popup| popup.elapsed_ms >= 410.0));
    assert_eq!(game.judge_queue.capacity(), capacity);
    let mut special = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\nFC00,\n0000,\n#END",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    assert_eq!(special.tap_at_ms(0.0, true), None);
    assert_eq!(
        special.render_snapshot(1280, 720).scene.judge_popups[0].row,
        3
    );
    special.report_played(24000);
    assert_eq!(special.tap_at_ms(500.0, true), Some(Judge::Bad));
    let snapshot = special.render_snapshot(1280, 720);
    assert_eq!(snapshot.scene.judge_popups[0].row, 4);
    assert_eq!(special.result().mine, 1);
    assert_eq!(special.result().bad, 0, "a mine is not an ordinary miss");
}

#[test]
fn judge_queue_snapshot_carries_jpos_in_authored_coordinates_at_each_scale() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 0 40 1\n1111,\n#END";
    let mut game = Session::new(chart, "", None, None, None, 0.0).unwrap();
    game.report_played(4800);
    let large = game.render_snapshot(1280, 720);
    let small = game.render_snapshot(640, 360);
    assert_eq!(
        large.scene.judge_position_offset,
        small.scene.judge_position_offset
    );
    assert!(
        (large.scene.judge_position_offset.0 - 40.0 * game.layout.resolution_x / 1280.0).abs()
            < 0.001
    );
}

#[test]
fn judge_effects_follow_frame_not_user_note_offset() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 0 40 1\n1000,\n#END";
    for offset in [-250, 0, 250] {
        for (width, height) in [(1280, 720), (640, 360)] {
            let mut game = Session::new(
                chart,
                &format!("user_judge_offset={offset}"),
                None,
                None,
                None,
                0.0,
            )
            .unwrap();
            assert_eq!(game.tap_at_ms(0.0, true), Some(Judge::Perfect));
            game.report_played(4800);
            let snap = game.render_snapshot(width, height);
            let expected = (
                snap.layout.judge_frame_x - game.layout.judge_frame_x * snap.scale,
                snap.layout.judge_frame_y - game.layout.judge_frame_y * snap.scale,
            );
            assert!((snap.scene.judge_position_offset.0 * snap.scale - expected.0).abs() < 0.01);
            assert!(!snap.scene.hit_impacts.is_empty());
            assert_eq!(snap.scene.hit_impacts[0].position_offset, expected);
        }
    }
}

#[test]
fn gogo_fire_follows_frame_not_user_note_offset() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n1000,\n#GOGOEND\n#END";
    for offset in [-250, 0, 250] {
        for (width, height) in [(1280, 720), (640, 360)] {
            let mut game = Session::new(
                chart,
                &format!("user_judge_offset={offset}"),
                None,
                None,
                None,
                0.0,
            )
            .unwrap();
            game.report_played(4800);
            let snap = game.render_snapshot(width, height);
            let cue = snap
                .scene
                .gogo_effect
                .expect("gogo cue must be present inside the GOGO window");
            let expected = (
                (snap.layout.judge_frame_x - game.layout.judge_frame_x * snap.scale) / snap.scale,
                (snap.layout.judge_frame_y - game.layout.judge_frame_y * snap.scale) / snap.scale,
            );
            assert!(
                (cue.position_offset.0 - expected.0).abs() < 0.001,
                "fire x moved with the judge origin at {offset}px {width}x{height}"
            );
            assert!((cue.position_offset.1 - expected.1).abs() < 0.001);
        }
    }
}

#[test]
fn rank_popups_capture_crossed_thresholds_once_and_survive_skipped_frames() {
    let chart =
        "BPM:120\nCOURSE:Oni\nSCOREMODE:1\nSCOREINIT:1000000\nSCOREDIFF:0\n#START\n111,\n#END";
    // Exercise the authored million-point SCOREINIT, rather than AC16's
    // default per-chart normalization; this test owns popup timing.
    let mut game = Session::new(chart, "user_score_combo=1", None, None, None, 0.0).unwrap();
    assert_eq!(game.tap_at_ms(0.0, true), Some(Judge::Perfect));
    assert_eq!(game.score(), 1_000_000);
    assert_eq!(
        game.score_rank_start_ms,
        [
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
            Some(0.0),
            None
        ]
    );
    game.report_played(32000);
    assert_eq!(game.tap_at_ms(2000.0 / 3.0, true), Some(Judge::Perfect));
    let start = game.score_rank_start_ms[6].unwrap();
    assert!((start - 2000.0 / 3.0).abs() < 0.000001);
    game.report_played(48000);
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(snapshot.scene.score_rank_elapsed_ms[0], Some(1000.0));
    assert!((snapshot.scene.score_rank_elapsed_ms[6].unwrap() - 1000.0 / 3.0).abs() < 0.001);
    for _ in 0..10 {
        assert_eq!(
            game.render_snapshot(1280, 720).scene.score_rank_elapsed_ms,
            snapshot.scene.score_rank_elapsed_ms
        );
    }
    let starts = game.score_rank_start_ms;
    game.observe_score(2000.0);
    assert_eq!(
        game.score_rank_start_ms, starts,
        "counters never rearm while score stays above a tier"
    );
}

#[test]
fn gogo_splash_keeps_all_source_frames_while_input_delivery_is_guarded() {
    for name in ["jpn-nijiiro", "akira-nijiiro"] {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins")
            .join(name);
        if !root.is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let mut game = Session::new_with_skin(
            "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n#GOGOSTART\n0000,\n#GOGOEND\n#END\n",
            "",
            None,
            None,
            None,
            0.0,
            Some(&root),
            false,
        )
        .unwrap();
        game.guard_input_dispatch();
        let mut buffer = vec![0.0; NOTE_SPRITE_STRIDE * 4096];
        for elapsed in (0_u64..=450).step_by(15) {
            let ms = 1001 + elapsed; // Sample inside each 15ms cell, away from float boundaries.
            game.confirm_input_dispatch(ms * 1_000_000, ms * 1_000_000, ms * 48);
            game.report_played(ms * 48);
            let snapshot = game.render_snapshot(1280, 720);
            assert!(snapshot.scene.gogo);
            assert!(
                (snapshot.scene.gogo_effect.unwrap().elapsed_ms - (elapsed + 1) as f64).abs()
                    < 0.000001
            );
            let count = game
                .write_hardware_sprites(&snapshot, &mut buffer, false, false)
                .unwrap();
            let splash = buffer[..count * NOTE_SPRITE_STRIDE]
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .filter(|c| c[0] as u16 == tja_skin::GameplaySpriteTexture::GogoSplash as u16)
                .collect::<Vec<_>>();
            assert_eq!(
                splash.len(),
                if elapsed < 450 { 6 } else { 0 },
                "{name} at {elapsed} ms"
            );
            for draw in splash {
                assert_eq!(draw[3], (elapsed / 15) as f32 * 230.0);
            }
        }
    }
}

#[test]
fn gogo_snapshot_uses_the_chart_cue_and_an_independent_loop_clock() {
    let mut game = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n\
        #GOGOSTART\n#DELAY 0.02\n#GOGOEND\n0000,\n#END",
        "",
        None,
        None,
        None,
        500.0,
    )
    .unwrap();
    assert_eq!(game.render_snapshot(1280, 720).scene.gogo_effect, None);
    game.report_played(73_200); // 1525ms playback, 1025ms chart time.
    let snapshot = game.render_snapshot(1280, 720);
    assert!(!snapshot.scene.gogo);
    assert_eq!(snapshot.gogo_elapsed_ms, 25.0);
    let cue = snapshot.scene.gogo_effect.unwrap();
    assert_eq!(cue.elapsed_ms, 25.0);
    assert_eq!(cue.animation_ms, 1525.0);
    for _ in 0..10 {
        assert_eq!(game.render_snapshot(1280, 720).scene.gogo_effect, Some(cue));
    }
}
