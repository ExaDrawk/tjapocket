use super::*;

#[test]
fn training_background_clock_survives_pause_seek_and_rate_changes() {
    let mut s = practice();
    s.training_command(0, 0.0);
    let song = s.now_ms();
    s.training.animation_epoch = Some(Instant::now() - std::time::Duration::from_secs(2));
    let first = s
        .render_snapshot(1280, 720)
        .scene
        .training_background_ms
        .unwrap();
    assert!(first >= 2000.0);
    assert_eq!(s.now_ms(), song);
    s.training_command(4, 1.0);
    s.training_command(15, 4000.0);
    let next = s
        .render_snapshot(1280, 720)
        .scene
        .training_background_ms
        .unwrap();
    assert!(
        next >= first && next - first < 1000.0,
        "seek and rate must not reset or scale the clock"
    );
    assert_eq!(s.now_ms(), 4000.0);
}
#[test]
fn judge_windows_are_real_time_in_practice_and_unchanged_in_normal_play() {
    // Note at 2000 ms of the authored chart. Practice keeps the chart uncompressed and
    // runs its clock at `rate`; normal play compresses the chart so chart ms are real ms.
    // A session takes its windows from the play options (Oni default: 25 / 75 / 108 ms).
    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n0000,\n1000,\n#END\n";
    let cases = [
        (0.0, Some(Judge::Perfect)),
        (25.0, Some(Judge::Perfect)),
        (25.5, Some(Judge::Good)),
        (75.0, Some(Judge::Good)),
        (75.5, Some(Judge::Bad)),
        (108.0, Some(Judge::Bad)),
        (108.5, None),
    ];
    for rate in [0.5, 1.0, 2.0] {
        for (real_offset, expected) in cases {
            let mut practice = Session::new(
                CHART,
                &format!("training_mode=1\nuser_playback_rate={rate}"),
                None,
                None,
                None,
                0.0,
            )
            .unwrap();
            assert_eq!(
                practice.tap_at_ms(2000.0 + real_offset * rate, true),
                expected,
                "practice rate={rate} offset={real_offset}"
            );
            let mut normal = Session::new(
                CHART,
                &format!("user_playback_rate={rate}"),
                None,
                None,
                None,
                0.0,
            )
            .unwrap();
            assert_eq!(
                normal.tap_at_ms(2000.0 / rate + real_offset, true),
                expected,
                "normal rate={rate} offset={real_offset}"
            );
        }
    }
}

#[test]
fn note_offset_is_real_time_in_practice_and_unchanged_in_normal_play() {
    // user_note_offset_ms = 100 shifts the audio clock by 100 real ms, so an on-time tap is at
    // 2000 / rate + 100 real ms in both modes: practice keeps the note at 2000 ms, normal play
    // compresses it to 2000 / rate.
    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n0000,\n1000,\n#END\n";
    let cases = [
        (0.0, Some(Judge::Perfect)),
        (25.5, Some(Judge::Good)),
        (108.5, None),
    ];
    for rate in [0.5_f64, 1.0, 2.0] {
        for (real_offset, expected) in cases {
            let played_ms = 2000.0 / rate + 100.0 + real_offset;
            let frames = (played_ms * 48.0).round() as u64;
            let mut practice = Session::new(
                CHART,
                &format!("training_mode=1\nuser_playback_rate={rate}\nuser_note_offset_ms=100"),
                None,
                None,
                None,
                0.0,
            )
            .unwrap();
            practice.report_played(frames);
            assert_eq!(
                practice.tap(true),
                expected,
                "practice rate={rate} offset={real_offset}"
            );
            let mut normal = Session::new(
                CHART,
                &format!("user_playback_rate={rate}\nuser_note_offset_ms=100"),
                None,
                None,
                None,
                0.0,
            )
            .unwrap();
            normal.report_played(frames);
            assert_eq!(
                normal.tap(true),
                expected,
                "normal rate={rate} offset={real_offset}"
            );
        }
    }
}

#[test]
fn practice_rate_change_rescales_judge_windows_in_real_time() {
    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n0000,\n1000,\n#END\n";
    let mut s = Session::new(CHART, "training_mode=1", None, None, None, 0.0).unwrap();
    s.training_command(0, 0.0);
    s.training_command(4, -5.0); // 1.0x -> 0.5x while paused
    assert_eq!(s.training.rate, 0.5);
    // 25.5 real ms is outside PERFECT at 0.5x; the old 1.0x window would call it PERFECT.
    assert_eq!(s.tap_at_ms(2000.0 + 25.5 * 0.5, true), Some(Judge::Good));
}

fn practice() -> Session {
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n#GOGOSTART\n2000,\n#GOGOEND\n5008,\n1000,\n#END",
        "training_mode=1",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    session.training.scroll_ms = 0.0;
    session
}
#[test]
fn enabling_auto_mid_measure_discards_manual_input_guard_and_tracks_audio() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1111,\n1111,\n#END";
    let mut s = Session::new(chart, "training_mode=1", None, None, None, 0.0).unwrap();
    s.report_played(12_000); // 250 ms, halfway to the next note
    s.guard_input_dispatch();
    assert!(s.input_dispatch_ms.is_some());
    s.training_command(0, 0.0);
    s.guard_input_dispatch(); // a delayed manual input boundary can arrive around the pause
    s.training_command(8, 0.0);
    assert_eq!(s.input_dispatch_ms, None);
    s.training_command(11, 0.0);
    s.report_played(48_000); // one second after resuming
    assert!((s.now_ms() - 1250.0).abs() < 0.1);
    assert!(
        s.engine.now_ms() > 1200.0,
        "autoplay judgement must follow the audio head"
    );
    assert!(
        s.result().perfect >= 2,
        "future notes should be judged when reached"
    );
    assert_eq!(s.result().bad, 0);
    s.training_command(8, 0.0);
    s.guard_input_dispatch();
    assert!(
        s.input_dispatch_ms.is_some(),
        "manual mode must retain input protection"
    );
    s.reset_input_timeline();
    assert!(
        s.input_dispatch_ms.is_some(),
        "resetting input mapping must preserve the manual delivery guard"
    );
}
#[test]
fn fixed_modes_preserve_timing_and_restore_chart_speed() {
    let chart =
        "BPM:120\nCOURSE:Oni\n#START\n#SCROLL 2\n1000,\n#BPMCHANGE 240\n#SCROLL 0.5\n1000,\n#END";
    let mut s = Session::new(chart, "training_mode=1", None, None, None, 0.0).unwrap();
    let original = s
        .engine
        .course()
        .notes
        .iter()
        .map(|n| (n.time_ms, n.bpm, n.scroll))
        .collect::<Vec<_>>();
    assert_eq!(
        original.iter().map(|n| n.1).collect::<Vec<_>>(),
        vec![120., 240.]
    );
    s.training_command(0, 0.0);
    s.training_command(18, 180.0);
    assert!(s
        .engine
        .course()
        .notes
        .iter()
        .all(|n| n.bpm == 180. && n.scroll == 1.));
    assert_eq!(
        s.engine
            .course()
            .notes
            .iter()
            .map(|n| n.time_ms)
            .collect::<Vec<_>>(),
        original.iter().map(|n| n.0).collect::<Vec<_>>()
    );
    s.training_command(19, 1.5);
    assert_eq!(
        s.engine
            .course()
            .notes
            .iter()
            .map(|n| n.bpm)
            .collect::<Vec<_>>(),
        vec![120., 240.]
    );
    assert!(s.engine.course().notes.iter().all(|n| n.scroll == 1.5));
    let course = s.engine.course();
    let distance = |note: &tja_core::TjaNote| {
        note_position(&s.layout, course, note, note.time_ms - 500.0, 0).0 - s.layout.judge_x
    };
    let slow = distance(&course.notes[0]);
    let fast = distance(&course.notes[1]);
    assert!(
        (fast - 2.0 * slow).abs() <= 1.0,
        "BPM change must change travel speed: {slow}, {fast}"
    );
    assert_eq!(
        s.engine
            .active_notes()
            .iter()
            .map(|n| n.scroll)
            .collect::<Vec<_>>(),
        vec![1.5, 1.5]
    );
    s.training_command(18, 0.0);
    assert_eq!(
        s.engine
            .course()
            .notes
            .iter()
            .map(|n| (n.time_ms, n.bpm, n.scroll))
            .collect::<Vec<_>>(),
        original
    );
    assert_eq!(
        s.engine
            .active_notes()
            .iter()
            .map(|n| n.scroll)
            .collect::<Vec<_>>(),
        vec![2.0, 0.5]
    );
    for settings in ["user_fixed_bpm=180", "user_training_fixed_scroll=1.5"] {
        let mut restored = Session::new(
            chart,
            &format!("training_mode=1\n{settings}"),
            None,
            None,
            None,
            0.0,
        )
        .unwrap();
        if settings.starts_with("user_fixed_bpm") {
            assert!(restored.engine.course().notes.iter().all(|n| n.bpm == 180.));
        } else {
            assert!(restored
                .engine
                .course()
                .notes
                .iter()
                .all(|n| n.scroll == 1.5));
        }
        restored.training_command(0, 0.0);
        restored.training_command(18, 0.0);
        assert_eq!(
            restored
                .engine
                .course()
                .notes
                .iter()
                .map(|n| (n.time_ms, n.bpm, n.scroll))
                .collect::<Vec<_>>(),
            original
        );
    }
    let normal = Session::new(
        chart,
        "user_training_fixed_scroll=1.5",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    assert!(normal
        .engine
        .course()
        .notes
        .iter()
        .all(|note| note.scroll == 1.5));
    assert_eq!(
        normal
            .engine
            .course()
            .notes
            .iter()
            .map(|note| note.bpm)
            .collect::<Vec<_>>(),
        vec![120., 240.]
    );
}
#[test]
fn fixed_bpm_follows_playback_rate_before_visual_override() {
    let chart = "BPM:137.5\nCOURSE:Oni\n#START\n1000,\n#BPMCHANGE 240\n1000,\n#END";
    let mut s = Session::new(
        chart,
        "training_mode=1\nuser_fixed_bpm=180\nuser_playback_rate=0.5",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    assert_eq!(s.training.base_bpm, 137.5);
    let motion = |s: &Session| {
        let n = &s.engine.course().notes[1];
        let (x, _) = note_position(
            &s.layout,
            s.engine.course(),
            n,
            n.time_ms - 500.0 * s.training.rate,
            0,
        );
        x - s.layout.judge_x
    };
    let expected = motion(&s);
    s.training_command(0, 0.0);
    for rate in [1.0, 2.0, 0.5] {
        let steps = (rate * 10.0 - s.training.rate * 10.0).round();
        s.training_command(4, steps);
        assert!((s.training.rate - rate).abs() < 0.0001);
        assert!(
            (motion(&s) - expected).abs() <= 1.0,
            "fixed visual speed changed at {rate}x"
        );
        assert!((s.engine.course().notes[1].bpm * s.training.rate - 180.0).abs() < 0.001);
    }
    let mut normal = Session::new(
        chart,
        "training_mode=0\nuser_fixed_bpm=180\nuser_playback_rate=2.0",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    let n = &normal.engine.course().notes[1];
    let (x, _) = note_position(
        &normal.layout,
        normal.engine.course(),
        n,
        n.time_ms - 500.0,
        0,
    );
    assert!(((x - normal.layout.judge_x) - expected).abs() <= 1.0);
    normal.training_command(0, 0.0);
}
#[test]
fn fixed_scroll_updates_all_branch_routes() {
    let chart="BPM:120\nCOURSE:Oni\n#START\n1000,\n#BRANCHSTART p,50,80\n#N\n#SCROLL 2\n1000,\n#E\n#SCROLL 0.5\n2000,\n#M\n#SCROLL 3\n3000,\n#BRANCHEND\n#END";
    let mut s = Session::new(chart, "training_mode=1", None, None, None, 0.0).unwrap();
    let original = s.engine.course().branch_segments.clone();
    assert!(
        original
            .iter()
            .flat_map(|routes| routes.iter().flatten())
            .count()
            >= 3
    );
    s.training_command(0, 0.0);
    s.training_command(19, 1.5);
    assert!(s
        .engine
        .course()
        .branch_segments
        .iter()
        .flat_map(|routes| routes.iter().flatten())
        .all(|note| note.scroll == 1.5));
    s.training_command(9, 2.0);
    assert!(s
        .engine
        .active_notes()
        .iter()
        .all(|note| note.scroll == 1.5));
    s.training_command(18, 0.0);
    let expected = original
        .iter()
        .flat_map(|routes| routes.iter().flatten())
        .map(|n| n.scroll)
        .collect::<Vec<_>>();
    let actual = s
        .engine
        .course()
        .branch_segments
        .iter()
        .flat_map(|routes| routes.iter().flatten())
        .map(|n| n.scroll)
        .collect::<Vec<_>>();
    assert_eq!(actual, expected);
}
#[test]
fn restored_bookmarks_are_course_specific_sorted_and_bounded() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1000,\n2000,\n5008,\n1000,\n#END";
    let session = Session::new(
        chart,
        "training_mode=1\ntraining_bookmarks_2=2\ntraining_bookmarks_3=3,1,3,0,99",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    assert_eq!(session.training.bookmarks, vec![0, 2]);
    let state: serde_json::Value = serde_json::from_str(&session.training_state()).unwrap();
    assert_eq!(state["course"], 3);
    assert_eq!(state["bookmarks"][0][0], 1);
    assert_eq!(state["bookmarks"][1][0], 3);
}
#[test]
fn bookmark_toggle_uses_current_measure_without_seeking_and_during_scroll() {
    let mut s = practice();
    s.training_command(0, 0.0);
    s.training_command(15, 2000.0);
    let now = s.now_ms();
    let score = s.score();
    s.training_command(5, 0.0);
    assert_eq!(s.training.bookmarks, vec![1]);
    s.training.scroll_ms = 1000.0;
    s.training.scroll_start = Some(Instant::now());
    s.training_command(5, 0.0);
    assert!(
        s.training.bookmarks.is_empty(),
        "remove while arriving at marked measure"
    );
    s.training.scroll_start = None;
    s.training_command(11, 0.0);
    // The paused measure is deliberately stale while the audible clock advances.
    s.training.measure = 0;
    s.training_command(5, 0.0);
    assert_eq!(s.training.bookmarks, vec![1]);
    assert!(!s.training.paused);
    assert_eq!(s.now_ms(), now);
    assert_eq!(s.score(), score);
    s.training_command(5, 0.0);
    assert!(s.training.bookmarks.is_empty());
    assert_eq!(s.now_ms(), now);
    assert!(!s.training.paused);
}
#[test]
fn transport_pause_retains_exact_time_and_stop_returns_to_play_start() {
    let mut s = practice();
    s.training_command(0, 0.0);
    s.training_command(15, 2000.0);
    s.training_command(11, 0.0);
    let start = s.now_ms();
    s.report_played(17760);
    let before = s.now_ms();
    assert!(before > start + 300.0);
    s.training_command(0, 0.0);
    assert!((s.now_ms() - before).abs() < 0.01);
    s.training_command(11, 0.0);
    assert!((s.now_ms() - before).abs() < 0.01);
    s.report_played(12000);
    s.training_command(0, 0.0);
    s.training_command(17, 0.0);
    assert!((s.now_ms() - before).abs() < 0.01);
    assert!(s.training.paused);
}
#[test]
fn previous_pin_uses_exact_time_inside_its_measure_and_gogo_has_endpoints() {
    let mut s = practice();
    s.training_command(0, 0.0);
    s.training_command(1, 1.0);
    s.training_command(5, 0.0);
    s.training_command(11, 0.0);
    s.report_played(12000);
    s.training_command(0, 0.0);
    assert!(s.now_ms() > 2000.0);
    s.training_command(6, 0.0);
    assert_eq!(s.now_ms(), 2000.0);
    let json: serde_json::Value = serde_json::from_str(&s.training_state()).unwrap();
    assert_eq!(
        json["gogoRanges"].as_array().unwrap().len(),
        s.engine.course().gogo_ranges.len()
    );
}
#[test]
fn seek_clears_roll_balloons_and_character_effects_in_both_directions() {
    let mut s = practice();
    s.training_command(0, 0.0);
    for target in [6000.0, 0.0, 4000.0] {
        s.roll_hud_event = Some((1, 12, 8000., 8100.));
        s.balloon_actor_event = Some((tja_core::NoteType::Balloon, 1, 8000.));
        s.combo_balloon = Some((100, 8000.));
        s.character_misses = 10;
        s.score_rank_start_ms = [Some(8000.); 7];
        s.training_command(15, target);
        let snapshot = s.render_snapshot(1280, 720);
        assert!(snapshot.scene.roll_hud.is_none());
        assert!(snapshot.scene.balloon_actor.is_none());
        assert!(snapshot.scene.combo_balloon.is_none());
        assert!(snapshot.scene.kusudama.is_none());
        assert_eq!(snapshot.scene.character_misses, 0);
        assert!(snapshot
            .scene
            .score_rank_elapsed_ms
            .iter()
            .all(Option::is_none));
    }
}

#[test]
fn drag_preview_moves_notes_without_rebuilding_engine_or_seeking_audio() {
    let mut s = practice();
    s.training_command(0, 0.0);
    s.training_command(15, 4000.0);
    let frames = s.clock.played_frames();
    let engine_time = s.engine.now_ms();
    s.training_command(16, 600.0);
    assert_eq!(s.now_ms(), 600.0);
    let first = s.render_snapshot(1280, 720);
    s.training_command(16, 900.0);
    let second = s.render_snapshot(1280, 720);
    assert!(!first.scene.notes.is_empty());
    assert_ne!(first.scene.notes[0].x, second.scene.notes[0].x);
    assert_eq!(s.clock.played_frames(), frames);
    assert_eq!(s.engine.now_ms(), engine_time);
    s.training_command(15, 2500.0);
    assert!(s.training.preview_ms.is_none());
    assert_eq!(s.now_ms(), 2000.0);
}

#[test]
fn seek_clamps_bookmarks_toggle_and_resets_without_past_misses() {
    let mut s = practice();
    s.training_command(1, 2.0);
    assert_eq!(s.training.measure, 0, "seeking while playing is ignored");
    s.training_command(0, 0.0);
    s.training_command(1, 2.0);
    assert_eq!(s.training.measure, 2);
    assert_eq!(s.result().bad, 0);
    assert_eq!(s.score(), 0);
    s.training_command(5, 0.0);
    assert_eq!(s.training.bookmarks, vec![2]);
    s.training_command(2, 0.0);
    s.training_command(7, 0.0);
    assert_eq!(s.training.measure, 2);
    s.training_command(5, 0.0);
    assert!(s.training.bookmarks.is_empty());
    s.training_command(1, 9999.0);
    assert_eq!(s.training.measure, 3);
    s.training_command(1, -9999.0);
    assert_eq!(s.training.measure, 0);
    s.training_command(1, 1.0);
    s.training_command(11, 0.0);
    s.report_played(4800);
    assert_eq!(s.result().bad, 0, "skipped notes must not become misses");
    assert!(s.tap_at_ms(2000.0, false).is_some());
}
#[test]
fn training_progress_drag_uses_chart_time_and_clamps_at_both_ends() {
    let mut s = practice();
    s.training_command(0, 0.0);
    s.training_command(15, 2500.0);
    assert_eq!(s.training.measure, 1);
    assert_eq!(s.now_ms(), 2000.0);
    s.training_command(15, -100.0);
    assert_eq!(s.training.measure, 0);
    s.training_command(15, 1e9);
    assert_eq!(s.training.measure, 3);
    assert_eq!(s.result().bad, 0);
}
#[test]
fn live_options_preserve_time_and_score() {
    let mut s = practice();
    s.tap_at_ms(0.0, true);
    let score = s.score();
    s.report_played(4800);
    let now = s.now_ms();
    s.training_command(8, 0.0);
    assert!(s.auto_play);
    s.training_command(10, 1.0);
    assert!((s.training.scroll_speed - 1.1).abs() < 0.001);
    s.training_command(10, -1.0);
    assert!((s.training.scroll_speed - 1.0).abs() < 0.001);
    s.training_command(9, 2.0);
    assert_eq!(s.engine.current_branch(), 2);
    assert_eq!(s.now_ms(), now);
    assert_eq!(s.score(), score);
    assert!(!s.training.paused);
}
#[test]
fn speed_limits_clock_resume_and_end_do_not_enter_result() {
    let mut s = practice();
    s.training_command(0, 0.0);
    for _ in 0..300 {
        s.training_command(4, -1.0);
    }
    assert_eq!(s.training.rate, 0.3);
    for _ in 0..300 {
        s.training_command(4, 1.0);
    }
    assert_eq!(s.training.rate, 20.0);
    s.training_command(4, f64::NAN);
    assert_eq!(s.training.rate, 20.0);
    s.training_command(11, 0.0);
    s.report_played(4800);
    assert!((s.now_ms() - 2000.0).abs() < 0.001);
    s.report_played(48000);
    assert!(s.engine.finished());
    assert!(!s.end_seen());
    assert!(!s.ending());
    s.training_command(0, 0.0);
    s.training_command(2, 0.0);
    s.training_command(11, 0.0);
    assert!(!s.engine.finished());
    assert!(!s.end_seen());
}
