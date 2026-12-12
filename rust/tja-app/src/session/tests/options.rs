use super::super::*;
use super::bgm;

#[test]
fn play_options_reach_the_gameplay_chart_layout_and_audio() {
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    options.values[0] = 11;
    options.values[1] = 1;
    options.values[2] = 1;
    options.values[9] = 15;
    let session = Session::new_with_skin_course_options(
        "BPM:120\nCOURSE:Oni\n#START\n1234,\n#END\n",
        "",
        Some(DecodedAudio {
            samples: vec![0.0; 192000],
            channels: 2,
            sample_rate: 48000,
        }),
        None,
        None,
        0.0,
        None,
        false,
        Some(3),
        Some(&options),
    )
    .unwrap();
    assert_eq!(
        session.layout.px_per_beat,
        GameplayLayout::default().px_per_beat * 2.0
    );
    assert_eq!(session.layout.stealth, 1);
    assert_eq!(
        session.engine.course().notes[0].kind,
        tja_core::NoteType::Kat
    );
    assert_eq!(session.engine.course().bpm, 240.0);
    assert_eq!(session.mixer.bgm_duration_frames(), 48000);
    assert!(!option_note_is_visible(
        1,
        tja_skin::GameplaySpriteTexture::Notes
    ));
    assert!(option_note_is_visible(
        1,
        tja_skin::GameplaySpriteTexture::Senotes
    ));
    assert!(!option_note_is_visible(
        2,
        tja_skin::GameplaySpriteTexture::Senotes
    ));
}

#[test]
fn open_taiko_skin_defaults_follow_authored_resolution_and_keep_mobile_overrides() {
    let dir = std::env::temp_dir().join(format!(
        "tjapocket_skin_layout_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SkinConfig.ini"),
        "Resolution=1280,720\n#include GameConfig.ini\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("GameConfig.ini"),
        "Game_ScrollField_X=349,349\nGame_ScrollField_Y=191,368\nGame_Lane_Y=191,368\nGame_Notes_Size=130,130\nGame_Notes_Interval=960\n",
    )
    .unwrap();

    let defaults = gameplay_layout_defaults_for_skin(&dir).unwrap();
    assert_eq!(defaults.resolution_x, 1280.0);
    assert_eq!(defaults.resolution_y, 720.0);
    assert_eq!(defaults.judge_x, 349.0);
    assert_eq!(defaults.note_y, 191.0);
    assert_eq!(defaults.lane_y, 191.0);
    assert_eq!(defaults.judge_frame_x, 414.0);
    assert_eq!(defaults.judge_frame_y, 256.0);
    assert_eq!(defaults.px_per_beat, 240.0);
    assert_eq!(defaults.note_radius, 65.0);
    assert!((defaults.drum_cx - 640.0).abs() < 0.01);
    assert!((defaults.drum_cy - 686.6667).abs() < 0.01);

    let configured = GameplayLayout::from_ini_with_defaults(
        "[Gameplay]\njudge_x=360\n[TjaPocket]\ntouch_drum_cx=600\n",
        defaults,
    );
    assert_eq!(configured.judge_x, 360.0);
    assert_eq!(configured.note_y, 191.0);
    assert_eq!(configured.px_per_beat, 240.0);
    assert_eq!(configured.drum_cx, 600.0);

    std::fs::write(
        dir.join("SkinConfig.ini"),
        "Resolution=1920,1080\n#include GameConfig.ini\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("GameConfig.ini"),
        "Game_ScrollField_X=523,523\nGame_ScrollField_Y=286,552\nGame_Lane_Y=287,552\nGame_Notes_Size=195,195\nGame_Notes_Interval=960\n",
    )
    .unwrap();
    let hd = gameplay_layout_defaults_for_skin(&dir).unwrap();
    assert_eq!(hd.resolution_x, 1920.0);
    assert_eq!(hd.judge_x, 523.0);
    assert_eq!(hd.note_y, 286.0);
    assert_eq!(hd.lane_y, 287.0);
    assert_eq!(hd.judge_frame_x, 620.5);
    assert_eq!(hd.px_per_beat, 360.0);
    assert_eq!(hd.note_radius, 97.5);
    assert_eq!(hd.drum_cx, 960.0);
    assert_eq!(hd.drum_cy, 1030.0);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mtaiko_pad_lights_decay_independently_in_open_taiko_steps() {
    let hit_ms = 1_000.0;
    assert_eq!(mtaiko_pad_brightness(hit_ms, hit_ms), 8);
    assert_eq!(mtaiko_pad_brightness(hit_ms + 19.0, hit_ms), 8);
    assert_eq!(mtaiko_pad_brightness(hit_ms + 20.0, hit_ms), 7);
    assert_eq!(mtaiko_pad_brightness(hit_ms + 80.0, hit_ms), 4);
    assert_eq!(mtaiko_pad_brightness(hit_ms + 160.0, hit_ms), 0);
    assert_eq!(mtaiko_pad_brightness(hit_ms - 1.0, hit_ms), 0);

    let pads = [hit_ms, f64::NEG_INFINITY, hit_ms - 40.0, f64::NEG_INFINITY]
        .map(|pad_hit| mtaiko_pad_brightness(hit_ms + 20.0, pad_hit));
    // A pad struck 40ms before the sampled frame sits three OpenTaiko steps
    // into the 8-step decay, so it still shows brightness 5.
    assert_eq!(pads, [7, 0, 5, 0]);
}

#[test]
fn dan_and_tower_hide_the_regular_soul_gauge() {
    assert!(regular_gauge_is_visible(3));
    assert!(!regular_gauge_is_visible(5));
    assert!(!regular_gauge_is_visible(6));
}

#[test]
fn nijiiro_legacy_skin_uses_its_own_notes_cells_and_logical_resolution() {
    let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let layout = std::fs::read_to_string(dir.join("TjaPocketGameplay.ini")).unwrap();
    assert!(
        tja_render::font::GlyphFont::from_file(&dir.join("Fonts/DF-MaruGothic-Pro-5.otf")).is_ok()
    );
    assert!(
        tja_render::font::GlyphFont::from_file(&dir.join("Fonts/FOT-大江戸勘亭流 Std E.otf"))
            .is_ok()
    );
    let mut session = Session::new_with_skin_course(
        "TITLE:Skin probe\nBPM:120\nCOURSE:Oni\n#START\n1234,\n#END\n",
        &layout,
        Some(bgm()),
        None,
        None,
        0.0,
        Some(dir),
        false,
        Some(3),
    )
    .unwrap();
    assert!(
        session.skin_loaded(),
        "{}",
        session.skin_error.as_deref().unwrap_or("")
    );
    assert!(
        session.result_skin.is_some(),
        "Nijiiro results must load without substituting SimpleStyle"
    );
    let skin = session.skin.as_ref().unwrap();
    assert_eq!(skin.resolution, (1280.0, 720.0));
    assert_eq!(session.logical_resolution(), Some((1280, 720)));
    assert_eq!(skin.notes_cell_w, 130);
    assert_eq!(skin.notes_cell_h, 130);
    let snapshot = session.render_snapshot(1280, 720);
    assert_eq!(snapshot.layout.resolution_x, 1280.0);
    assert_eq!(snapshot.layout.resolution_y, 720.0);
    let mut geometry = vec![0.0; NOTE_SPRITE_STRIDE * 64];
    let count = session
        .write_judge_bar_geometry(&snapshot, &mut geometry)
        .unwrap();
    assert!(count >= 1);
    assert_eq!(geometry[1], snapshot.layout.judge_x);
    assert_eq!(geometry[2], snapshot.layout.note_y);
    assert_eq!(geometry[7], 130.0);
    assert!(
        session
            .skin
            .as_ref()
            .unwrap()
            .hardware_gameplay_hud_sprites_supported(),
        "legacy embedded gauge labels and absent optional Combo_Huge must not disable GPU notes"
    );
    let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    for combo in [1, 50, 99, 100, 999, 1000] {
        let mut sample = snapshot.clone();
        Arc::make_mut(&mut sample.scene).combo = combo;
        Arc::make_mut(&mut sample.scene).gauge = 100.0;
        sample.judge_anim = Some((0, 50.0));
        let count = session
            .write_hardware_sprites(&sample, &mut sprites, false, false)
            .unwrap_or_else(|| panic!("legacy GPU stream failed at combo={combo}"));
        assert!(count > 0);
        for sprite in sprites[..count * NOTE_SPRITE_STRIDE]
            .as_chunks::<NOTE_SPRITE_STRIDE>()
            .0
            .iter()
        {
            let slot = sprite[0].round() as usize;
            assert_ne!(
                slot,
                tja_skin::GameplaySpriteTexture::ComboHuge as usize,
                "the actual legacy Combo_Big fallback slot must be emitted"
            );
        }
    }
    assert_eq!(geometry[8], 130.0);
    let mut pixels = vec![0; 640 * 360];
    session.render(&mut pixels, 640, 360);
    assert!(pixels.iter().any(|p| *p != 0));
}

#[test]
fn mixed_raster_and_gpu_requests_cannot_reuse_a_different_coordinate_scale() {
    let mut session = Session::new(
        "TITLE:Scale\nBPM:120\nCOURSE:Oni\n#START\n1111,\n1111,\n#END\n",
        "",
        Some(bgm()),
        None,
        None,
        0.0,
    )
    .unwrap();
    for (width, height) in [
        (640, 360),
        (1920, 1080),
        (960, 540),
        (1920, 1080),
        (1440, 810),
    ] {
        let snapshot = session.render_snapshot(width, height);
        let gs = width as f32 / 1920.0;
        assert_eq!(snapshot.scale, gs);
        assert_eq!(snapshot.layout.judge_x, 523.0 * gs);
        assert_eq!(snapshot.layout.note_y, 286.0 * gs);
        assert_eq!(snapshot.scene.bars[0], 523.0 * gs);
        assert_eq!(
            session.now_ms(),
            0.0,
            "rendering must not advance judgement time"
        );
    }
}

#[test]
fn pixel_bar_judge_fixture_has_known_motion_and_measure_visibility() {
    let chart = include_str!("../../../../tja-skin/testdata/bar_judge_jpos.tja");
    let song =
        tja_core::parse_with(chart, tja_core::ParseOptions::new("bar_judge_jpos.tja")).unwrap();
    let course = &song.courses[0];
    assert_eq!(course.jpos_scrolls.len(), 2);
    assert_eq!(course.jpos_scrolls[0].time_ms, 0.0);
    assert_eq!(course.jpos_scrolls[1].time_ms, 16000.0);
    assert_eq!(course.bars.len(), 6);
    assert_eq!(course.bars[3].scroll, -1.0);
    assert!(!course.bars[4].visible);
    assert!(course.bars[5].visible);
    assert_eq!(course.chart_end_time_ms, 96_000.0);
}

#[test]
fn jpos_judge_note_and_measure_origin_move_together_and_freeze_without_audio() {
    let chart = "TITLE:Moving origin\nBPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 2 120+60i 1\n1111,\n#JPOSSCROLL 1 -120-60i 1\n1111,\n#END\n";
    let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    session.report_played(48_000);
    let now = session.now_ms();
    for (width, height) in [(1920, 1080), (960, 540), (640, 360)] {
        let snapshot = session.render_snapshot(width, height);
        let gs = width as f32 / 1920.0;
        assert_eq!(snapshot.layout.judge_x, (523.0 + 90.0) * gs);
        assert_eq!(snapshot.layout.note_y, (286.0 + 45.0) * gs);
        assert_eq!(snapshot.layout.judge_frame_x, (619.5 + 90.0) * gs);
        let bar = &session.engine.course().bars[0];
        assert_eq!(
            snapshot.scene.bars[0],
            bar_x(&snapshot.layout, session.engine.course(), bar, now, -1)
        );
        assert_eq!(session.now_ms(), now);
    }
    session.report_played(120_000);
    let returning = session.render_snapshot(1920, 1080);
    assert_eq!(returning.layout.judge_x, 613.0);
    assert_eq!(returning.layout.note_y, 331.0);
    session.report_played(144_000);
    let returned = session.render_snapshot(1920, 1080);
    assert_eq!(returned.layout.judge_x, 523.0);
    assert_eq!(returned.layout.note_y, 286.0);
}

#[test]
fn moved_origin_bar_index_matches_full_scan_at_large_displacements() {
    let layout = GameplayLayout::default();
    let mut course = tja_core::TjaCourse::default();
    for i in 0..2048 {
        course
            .bars
            .push(tja_core::TjaBar::at(i as f64 * 250.0, true));
    }
    let index = VisibleBarIndex::new(&course.bars, &layout);
    let mut candidates = Vec::with_capacity(course.bars.len());
    for offset in [-4000.0, -300.0, 0.0, 400.0, 4000.0] {
        let mut moved = layout.clone();
        moved.judge_x += offset;
        index.collect_candidates(
            &course.bars,
            &course,
            120_000.0,
            -1,
            offset as f64,
            &mut candidates,
        );
        let visible = |i: &usize| {
            (-200.0..moved.resolution_x + 200.0).contains(&bar_x(
                &moved,
                &course,
                &course.bars[*i],
                120_000.0,
                -1,
            ))
        };
        let actual: Vec<_> = candidates.iter().copied().filter(visible).collect();
        let expected: Vec<_> = (0..course.bars.len()).filter(visible).collect();
        assert_eq!(actual, expected, "judge offset={offset}");
    }
}

#[test]
fn result_waits_for_opentaiko_6600ms_ending_and_uses_its_own_epoch() {
    let mut session = Session::new(
        "TITLE:test\nBPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    session.end_seen = true;
    session.ending_duration_ms = tja_skin::ending::END_DURATION_MS;
    session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(6000));
    assert!(session.ending());
    assert!(!session.end_seen());
    session.start_result_bgm_if_ready();
    assert!(
        !session.result_bgm_started,
        "result BGM waits through the ending"
    );
    assert_eq!(session.render_snapshot(320, 180).result_elapsed_ms, 0.0);
    session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(7000));
    assert!(!session.ending());
    assert!(session.end_seen());
    session.start_result_bgm_if_ready();
    assert!(
        session.result_bgm_started,
        "result BGM starts with the result stage"
    );
    let snapshot = session.render_snapshot(320, 180);
    assert!(snapshot.ending_elapsed_ms.is_none());
    assert!(snapshot.result_elapsed_ms >= 400.0);
    assert!(snapshot.result_elapsed_ms < 1000.0);
    assert!(
        !session.confirm_result(),
        "first decide skips the animation"
    );
    let completed = session.render_snapshot(320, 180);
    assert!(
        completed.result_elapsed_ms
            >= tja_skin::result::ResultTimeline::new(0.0, completed.result.gauge)
                .mountain_start_ms()
    );
    assert!(
        session.confirm_result(),
        "second decide can return to select"
    );
}

/// The debug chart freeze renders exactly at the requested millisecond:
/// the snapshot clock equals the target and judging has advanced to it.
#[test]
fn debug_chart_clock_freezes_exactly_on_the_target() {
    let mut game = Session::new_with_skin_course_options(
        "TITLE:test\nBPM:120\nCOURSE:Oni\n#START\n1000,\n1000,\n1000,\n1000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
        None,
        true,
        Some(3),
        None,
    )
    .unwrap();
    game.set_debug_chart_ms(Some(3_000.0));
    assert_eq!(game.now_ms(), 3_000.0);
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(snapshot.t, 3_000.0);
    // Two notes are before 3000ms on this chart; autoplay judged them.
    assert_eq!(snapshot.result.perfect, 2, "{:?}", snapshot.result);
    // A second frame at the same target is stable.
    assert_eq!(game.render_snapshot(1280, 720).t, 3_000.0);
    // A new target steps the engine there in one go.
    game.set_debug_chart_ms(Some(4_500.0));
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(snapshot.t, 4_500.0);
    assert_eq!(snapshot.result.perfect, 3);
    game.set_debug_chart_ms(None);
    assert_ne!(game.now_ms(), 4_500.0);
}

/// The debug freeze holds the result presentation at one clock, which is
/// what the dan result host probe's 5133ms / 6333ms frames mean.
#[test]
fn debug_scene_clock_freezes_the_result_presentation() {
    let mut session = Session::new(
        "TITLE:test\nBPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    session.end_seen = true;
    session.ending_duration_ms = tja_skin::ending::END_DURATION_MS;
    session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(9000));
    session.set_debug_scene_ms(Some(5_133.0));
    assert_eq!(session.result_clock_ms(), 5_133.0);
    assert_eq!(session.render_snapshot(320, 180).result_elapsed_ms, 5_133.0);
    session.set_debug_scene_ms(Some(6_333.0));
    assert_eq!(session.render_snapshot(320, 180).result_elapsed_ms, 6_333.0);
    session.set_debug_scene_ms(None);
    assert!(session.result_clock_ms() > 1_000.0, "live clock resumes");
}

#[test]
fn visible_bar_index_matches_full_scan_for_scroll_modes_and_branches() {
    let layout = GameplayLayout::default();
    let mut course = tja_core::TjaCourse {
        bpm: 120.0,
        ..Default::default()
    };
    let scrolls = [0.0, -2.0, -0.125, 0.00001, 0.25, 1.0, 4.0];
    for i in 0..2_048 {
        let mut bar = tja_core::model::TjaBar::at(i as f64 * 250.0, i % 11 != 0);
        bar.branch = match i % 4 {
            0 => -1,
            1 => 0,
            2 => 1,
            _ => 2,
        };
        match i % 3 {
            0 => {
                bar.scroll_mode = tja_core::ScrollMode::Normal;
                bar.bpm = [60.0, 120.0, 300.0][(i / 3) % 3];
                bar.scroll = scrolls[(i / 3) % scrolls.len()] as f32;
            }
            1 => {
                bar.scroll_mode = tja_core::ScrollMode::Bm;
                bar.scroll_position = ((i * 29 % 4_096) as f64 - 2_048.0) * 16.0;
            }
            _ => {
                bar.scroll_mode = tja_core::ScrollMode::Hb;
                bar.scroll_position = ((i * 37 % 4_096) as f64 - 2_048.0) * 16.0;
                bar.scroll = scrolls[(i / 3) % scrolls.len()] as f32;
            }
        }
        course.bars.push(bar);
    }
    let index = VisibleBarIndex::new(&course.bars, &layout);
    assert!(index.indexed);
    let mut candidates = Vec::with_capacity(course.bars.len());
    for now_ms in [-500.0, 0.0, 1_000.0, 20_000.0, 400_000.0] {
        for branch in [-1, 0, 1, 2] {
            index.collect_candidates(&course.bars, &course, now_ms, branch, 0.0, &mut candidates);
            let visible = |bar: &tja_core::model::TjaBar| {
                bar.visible
                    && (-200.0..layout.resolution_x + 200.0)
                        .contains(&bar_x(&layout, &course, bar, now_ms, branch))
            };
            let indexed: Vec<_> = candidates
                .iter()
                .filter_map(|&i| visible(&course.bars[i]).then_some(i))
                .collect();
            let full_scan: Vec<_> = course
                .bars
                .iter()
                .enumerate()
                .filter_map(|(i, bar)| visible(bar).then_some(i))
                .collect();
            assert_eq!(indexed, full_scan, "now_ms={now_ms}, branch={branch}");
        }
    }
}

#[test]
fn visible_bar_index_culls_distant_normal_measures() {
    let layout = GameplayLayout::default();
    let course = tja_core::TjaCourse {
        bpm: 120.0,
        bars: (0..20_000)
            .map(|i| {
                let mut bar = tja_core::model::TjaBar::at(i as f64 * 500.0, true);
                if i == 10 {
                    bar.scroll = 0.00001;
                }
                bar
            })
            .collect(),
        ..Default::default()
    };
    let index = VisibleBarIndex::new(&course.bars, &layout);
    assert!(index.indexed);
    let mut candidates = Vec::with_capacity(course.bars.len());
    index.collect_candidates(&course.bars, &course, 20_000.0, -1, 0.0, &mut candidates);
    assert!(candidates.len() < 64, "{} candidate bars", candidates.len());
    assert!(
        candidates.contains(&10),
        "the slow-scroll bar remains visible"
    );
    let capacity = candidates.capacity();
    for now_ms in [25_000.0, 100_000.0, 5_000_000.0] {
        index.collect_candidates(&course.bars, &course, now_ms, -1, 0.0, &mut candidates);
        assert!(candidates.len() < 64, "{} candidate bars", candidates.len());
        assert_eq!(candidates.capacity(), capacity);
    }
}

#[test]
fn visible_bar_index_keeps_many_speed_fallback_exact() {
    let layout = GameplayLayout::default();
    let mut course = tja_core::TjaCourse {
        bpm: 120.0,
        ..Default::default()
    };
    for i in 0..512 {
        let mut bar = tja_core::model::TjaBar::at(i as f64 * 400.0, true);
        bar.branch = match i % 4 {
            0 => -1,
            1 => 0,
            2 => 1,
            _ => 2,
        };
        if i % 2 == 0 {
            bar.scroll_mode = tja_core::ScrollMode::Normal;
            bar.scroll = (i as f32 + 1.0) / 1_000.0;
        } else {
            bar.scroll_mode = tja_core::ScrollMode::Hb;
            bar.scroll = (i as f32 + 1.0) / 1_000.0;
            bar.scroll_position = (i as f64 - 256.0) * 16.0;
        }
        course.bars.push(bar);
    }
    let index = VisibleBarIndex::new(&course.bars, &layout);
    assert!(index.indexed);
    assert!(!index.use_speed_groups);
    assert!(index.use_interval_fallback);
    let mut candidates = Vec::with_capacity(course.bars.len());
    for now_ms in [-500.0, 0.0, 5_000.0, 80_000.0] {
        for branch in [-1, 0, 1, 2] {
            index.collect_candidates(&course.bars, &course, now_ms, branch, 0.0, &mut candidates);
            let visible = |bar: &tja_core::model::TjaBar| {
                bar.visible
                    && (-200.0..layout.resolution_x + 200.0)
                        .contains(&bar_x(&layout, &course, bar, now_ms, branch))
            };
            let indexed: Vec<_> = candidates
                .iter()
                .filter_map(|&i| visible(&course.bars[i]).then_some(i))
                .collect();
            let full_scan: Vec<_> = course
                .bars
                .iter()
                .enumerate()
                .filter_map(|(i, bar)| visible(bar).then_some(i))
                .collect();
            assert_eq!(indexed, full_scan, "now_ms={now_ms}, branch={branch}");
        }
    }
}
