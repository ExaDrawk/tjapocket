#[test]
fn dan_rank_supports_legacy_and_current_sprite_sheets() {
    use super::{dan_rank_cell, dan_rank_sheet_columns};
    let old = dan_rank_sheet_columns(2004, 334);
    let current = dan_rank_sheet_columns(3507, 501);
    assert_eq!((old, current), (6, 7));
    assert_eq!(dan_rank_cell(None, 0), 0);
    assert_eq!(dan_rank_cell(Some(0), 0), 1);
    assert_eq!(dan_rank_cell(Some(1), 2), 6);
    assert!(
        dan_rank_cell(Some(1), 2) >= old,
        "the 6-cell sheet has no cell 6: that stamp is blank"
    );
    assert!(
        dan_rank_cell(Some(1), 2) < current,
        "the 7-cell sheet holds every stamp"
    );
    for (name, columns) in [("jpn-nijiiro", 6), ("akira-nijiiro", 7)] {
        let path = std::path::Path::new("../../app/src/main/assets/skins")
            .join(name)
            .join("Graphics/7_DanResult/Rank.png");
        if path.exists() {
            let sheet = crate::texture::from_file(&path).unwrap();
            assert_eq!(dan_rank_sheet_columns(sheet.width, sheet.height), columns);
        }
    }
}

#[test]
fn dan_c_rows_follow_the_record_and_skip_unreached_songs() {
    use tja_core::{DanExam, DanExamResult, DanExamStatus, DanExamType};
    let make = |slot, kind, individual, song_index| DanExamResult {
        exam: DanExam {
            slot,
            kind,
            individual,
            red_value: 20,
            gold_value: 10,
            less: true,
        },
        song_index,
        song_title: format!("Song {}", song_index + 1),
        value: 0.0,
        status: DanExamStatus::BetterSuccess,
    };
    let mut exams = vec![
        make(1, DanExamType::Gauge, false, 0),
        make(3, DanExamType::JudgeBad, false, 0),
    ];
    for index in 0..3 {
        exams.push(make(2, DanExamType::JudgeGood, true, index));
        exams.push(make(4, DanExamType::Roll, true, index));
    }
    let rows = super::dan_c_rows(&exams, -1);
    // One row per slot: an individual exam shows its last song, the songs before it are mini bars.
    assert_eq!(
        rows.iter()
            .map(|row| (row.exam.exam.slot, row.exam.song_index, row.earlier.len()))
            .collect::<Vec<_>>(),
        vec![(1, 0, 0), (2, 2, 2), (3, 0, 0), (4, 2, 2)]
    );

    // The course failed in its first song: the songs after it are not played, so the rows show song 1.
    let failed = super::dan_c_rows(&exams, 1);
    assert_eq!(
        failed
            .iter()
            .map(|row| (row.exam.exam.slot, row.exam.song_index, row.earlier.len()))
            .collect::<Vec<_>>(),
        vec![(1, 0, 0), (2, 1, 1), (3, 0, 0), (4, 1, 1)]
    );
}

#[test]
fn dan_unplayed_songs_only_follow_an_early_failure() {
    assert!(!super::dan_song_unplayed(-1, 2));
    assert!(!super::dan_song_unplayed(1, 0));
    assert!(!super::dan_song_unplayed(1, 1));
    assert!(super::dan_song_unplayed(1, 2));
}
#[test]
fn result_prewarm_keeps_lua_clock_unadvanced_and_matches_cold_first_frame() {
    use super::*;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut warm = ResultSkin::load(&root).unwrap();
    let mut cold = ResultSkin::load(&root).unwrap();
    assert!(warm.result_script.is_some());
    let mut pixels = vec![0; 640 * 360];
    warm.prewarm(
        &mut Frame::new(&mut pixels, 640, 360),
        0.5,
        "Prewarm real title",
        3,
        5,
        false,
    );
    assert!(warm.result_script.is_some());
    assert_eq!(warm.script_last_ms, None);
    assert!(!warm.script_disabled);
    assert_eq!(
        warm.song_title.cached.as_ref().unwrap().0,
        "Prewarm real title"
    );
    let result = tja_core::GameEngine::new(
        tja_core::TjaCourse::default(),
        tja_core::GameSettings::default(),
    )
    .result();
    let mut expected = vec![0; 640 * 360];
    warm.draw(
        &mut Frame::new(&mut pixels, 640, 360),
        0.5,
        &result,
        "Prewarm real title",
        3,
        5,
        1000.0,
        false,
        None,
        0,
        0,
    );
    cold.draw(
        &mut Frame::new(&mut expected, 640, 360),
        0.5,
        &result,
        "Prewarm real title",
        3,
        5,
        1000.0,
        false,
        None,
        0,
        0,
    );
    assert!(pixels.iter().any(|p| p & 0xFFFFFF != 0));
    assert_eq!(
        pixels, expected,
        "warming must not advance synthetic clear-state Lua into the first real frame"
    );
}

#[test]
fn result_title_reads_colors_and_all_source_reference_points() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/build/verification/result-title-config");
    std::fs::create_dir_all(&root).unwrap();
    for (reference, anchor) in [(0, 0.5), (1, 0.0), (2, 1.0)] {
        std::fs::write(root.join("SkinConfig.ini"),format!("Result_MusicName_X=400\nResult_MusicName_Y=17\nResult_MusicName_MaxSize=240\nResult_MusicName_FontSize=30\nResult_MusicName_ReferencePoint={reference}\nResult_MusicName_ForeColor=#E92742\nResult_MusicName_BackColor=#193544\n")).unwrap();
        let config = super::SkinConfig::load(&root).unwrap();
        let title = super::ResultSongTitle::load(&config);
        assert_eq!(title.position, (400.0, 17.0));
        assert_eq!(
            (title.points, title.max_width, title.anchor),
            (30.0, 240.0, anchor)
        );
        assert_eq!(title.colors, (0xFFE92742, 0xFF193544));
    }
}

#[test]
fn result_title_preserves_height_colors_and_anchor_when_fitted() {
    use super::*;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let config = SkinConfig::load(&root).unwrap();
    let mut font = SkinFonts::load(&root, &config).main.unwrap();
    let mut title = ResultSongTitle::load(&config);
    title.position = (480.0, 20.0);
    title.max_width = 240.0;
    title.colors = (0xFFE92742, 0xFF193544);
    let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/build/verification/result-title-frames");
    std::fs::create_dir_all(&output).unwrap();
    let mut short_height = 0;
    for text in ["ABCD".to_owned(), "ABCD".repeat(15)] {
        title.cached = None;
        for (name, anchor) in [("center", 0.5), ("left", 0.0), ("right", 1.0)] {
            title.anchor = anchor;
            for gs in [1.0, 0.5] {
                let mut pixels = vec![0; 960 * 200];
                title.draw(&mut font, &mut Frame::new(&mut pixels, 960, 200), &text, gs);
                let texture = &title.cached.as_ref().unwrap().1;
                assert!(texture.width <= 240);
                let rows = (0..texture.height)
                    .filter(|y| {
                        texture.pixels[y * texture.width..(y + 1) * texture.width]
                            .iter()
                            .any(|p| p >> 24 != 0)
                    })
                    .collect::<Vec<_>>();
                let height = rows.last().unwrap() - rows[0] + 1;
                if text.len() == 4 {
                    short_height = height;
                } else {
                    assert_eq!(
                        height, short_height,
                        "horizontal fit must retain glyph height"
                    );
                }
                assert!(texture.pixels.contains(&0xFFE92742));
                assert!(texture.pixels.contains(&0xFF193544));
                let mut expected = vec![0; 960 * 200];
                texture.blit(
                    &mut Frame::new(&mut expected, 960, 200),
                    0,
                    0,
                    texture.width,
                    texture.height,
                    (480.0 - texture.width as f32 * anchor) * gs,
                    20.0 * gs,
                    texture.width as f32 * gs,
                    texture.height as f32 * gs,
                );
                assert_eq!(pixels, expected);
                std::fs::write(
                    output.join(format!("{name}-{}-{gs}.argb", text.len())),
                    pixels
                        .iter()
                        .flat_map(|p| p.to_le_bytes())
                        .collect::<Vec<_>>(),
                )
                .unwrap();
            }
        }
    }
    let old_height = title.cached.as_ref().unwrap().1.height;
    let mut pixels = vec![0; 960 * 200];
    title.draw(
        &mut font,
        &mut Frame::new(&mut pixels, 960, 200),
        "曲名\n二行目",
        1.0,
    );
    assert!(title.cached.as_ref().unwrap().1.height > old_height);
    title.colors = (0x00E92742, 0x00193544);
    title.draw(
        &mut font,
        &mut Frame::new(&mut pixels, 960, 200),
        "Opaque fill",
        1.0,
    );
    assert!(title
        .cached
        .as_ref()
        .unwrap()
        .1
        .pixels
        .contains(&0xFFE92742));
    assert!(!title
        .cached
        .as_ref()
        .unwrap()
        .1
        .pixels
        .contains(&0xFF193544));
}

#[test]
fn result_title_reuses_its_texture_without_frame_allocations() {
    use super::*;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let config = SkinConfig::load(&root).unwrap();
    let mut font = SkinFonts::load(&root, &config).main.unwrap();
    let mut title = ResultSongTitle::load(&config);
    let mut pixels = vec![0; 1280 * 120];
    let mut frame = Frame::new(&mut pixels, 1280, 120);
    title.draw(&mut font, &mut frame, "長い曲名 ABCDEFG 12345", 1.0);
    let pointer = title.cached.as_ref().unwrap().1.pixels.as_ptr();
    let allocated = super::title_allocations::count(|| {
        for index in 0..720 {
            title.draw(
                &mut font,
                &mut frame,
                "長い曲名 ABCDEFG 12345",
                if index % 2 == 0 { 1.0 } else { 0.5 },
            );
        }
    });
    assert_eq!(allocated, 0);
    assert_eq!(pointer, title.cached.as_ref().unwrap().1.pixels.as_ptr());
    println!("result-title: frames=720 allocations={allocated} retained_textures=1");
}

#[test]
fn result_badge_uses_the_chart_ceiling_instead_of_a_fixed_million() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = super::ResultSkin::load(&root).unwrap();
    let colors = [
        0xFF110001, 0xFF220002, 0xFF330003, 0xFF440004, 0xFF550005, 0xFF660006, 0xFF770007,
    ];
    skin.score_rank_effect = Some(tja_render::Texture::from_argb(
        70,
        40,
        (0..40)
            .flat_map(|_| colors.into_iter().flat_map(|color| [color; 10]))
            .collect(),
    ));
    let engine = tja_core::GameEngine::new(
        tja_core::TjaCourse::default(),
        tja_core::GameSettings::default(),
    );
    let mut result = engine.result();
    result.rank_ceiling = 1_000_020;
    let mut pixels = vec![0; 1280 * 720];
    for (score, expected) in [
        (1_000_000, colors[5]),
        (1_000_019, colors[5]),
        (1_000_020, colors[6]),
    ] {
        result.score = score;
        skin.draw(
            &mut tja_render::Frame::new(&mut pixels, 1280, 720),
            1.0,
            &result,
            "Rank ceiling",
            3,
            5,
            14_000.0,
            false,
            None,
            0,
            0,
        );
        let (x, y) = skin.pos("Result_ScoreRankEffect", 0);
        assert_eq!(
            pixels[y as usize * 1280 + x as usize],
            expected,
            "score={score}"
        );
    }
}

#[test]
fn optional_result_character_states_do_not_hide_normal_or_panic() {
    let mut actor = super::ResultCharacter {
        frames: [
            vec![tja_render::Texture::solid(1, 1, 0xFFFFFFFF)],
            vec![],
            vec![],
            vec![],
        ],
        duration_ms: [1000.0; 4],
        skin_resolution: (1280.0, 720.0),
        chara_resolution: (1280.0, 720.0),
        result_offset: (0.0, 0.0),
        failed_in_overlay: false,
        legacy_art: false,
        bounds: None,
    };
    let mut pixels = vec![0; 16];
    actor.draw(
        &mut tja_render::Frame::new(&mut pixels, 4, 4),
        1.0,
        0.0,
        1000.0,
        true,
        (0.5, 1.0),
        0.0,
    );
    assert_eq!(pixels[0], 0xFFFFFFFF);
    pixels.fill(0);
    actor.draw(
        &mut tja_render::Frame::new(&mut pixels, 4, 4),
        1.0,
        2000.0,
        1000.0,
        true,
        (0.5, 1.0),
        0.0,
    );
    actor.draw(
        &mut tja_render::Frame::new(&mut pixels, 4, 4),
        1.0,
        2000.0,
        1000.0,
        false,
        (0.5, 1.0),
        0.0,
    );
    assert!(pixels.iter().all(|pixel| *pixel == 0));
}

#[test]
fn result_character_uses_skin_cadence_and_failed_entrance() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/akira-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the akira-nijiiro asset is not present");
        return;
    }
    let config = crate::config::SkinConfig::load(&dir).unwrap();
    let character = super::ResultCharacter::load(&dir, &config).unwrap();
    assert_eq!(character.frames[0].len(), 28);
    assert_eq!(character.frames[1].len(), 38);
    assert!(character.failed_in_overlay);
    let dedicated =
        crate::texture::from_file(&dir.join("Graphics/6_Result/Result_Donchan_Normal/0.png"))
            .unwrap();
    assert_eq!(character.frames[0][0].pixels, dedicated.pixels);
    assert_eq!(character.duration_ms[0], 28.0 * 16.0);
    assert!(character.legacy_art);
    let mut character = character;
    let mut actual = vec![0; 1280 * 720];
    character.draw(
        &mut tja_render::Frame::new(&mut actual, 1280, 720),
        1.0,
        0.0,
        1000.0,
        true,
        (28.0, 621.0),
        220.0,
    );
    let mut expected = vec![0; 1280 * 720];
    dedicated.blit(
        &mut tja_render::Frame::new(&mut expected, 1280, 720),
        0,
        0,
        400,
        400,
        2.0,
        332.0,
        320.0,
        320.0,
    );
    assert_eq!(
        actual, expected,
        "legacy result art uses its own 0.8 scale and centre anchor"
    );
    assert_eq!(character.frame_at(0.0, 1000.0, true), (0, 0));
    assert_eq!(character.frame_at(16.0, 2000.0, true), (0, 1));
    assert_eq!(character.frame_at(1000.0, 1000.0, true), (1, 0));
    assert_eq!(character.frame_at(1016.0, 1000.0, true), (1, 1));
    assert_eq!(
        character.frame_at(1100.0, 1000.0, false),
        (2, character.frame_for(2, 100.0, false))
    );
    let entrance = character.duration_ms[2] * (character.frames[2].len() - 1) as f64
        / character.frames[2].len() as f64;
    assert_eq!(
        character.frame_at(1000.0 + entrance + 1.0, 1000.0, false),
        (3, 0)
    );
}

#[test]
fn nijiiro_embedded_yellow_clear_segment_survives_missing_separate_sheet() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = super::ResultSkin::load(&dir).unwrap();
    assert!(skin.gauge_clear.is_none());
    let expected = skin.gauge_fill.pixels[28 * skin.gauge_fill.width + 420];
    assert!((expected >> 16) & 255 > 180 && (expected >> 8) & 255 > 180);
    let result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_000_000,
        score: 0,
        perfect: 1,
        good: 0,
        bad: 0,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 1,
        gauge: 90.0,
        cleared: true,
        total_notes: 1,
        branch: 0,
        full_combo: true,
        all_perfect: false,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: None,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    let mut pixels = vec![0; 1280 * 720];
    skin.draw(
        &mut tja_render::Frame::new(&mut pixels, 1280, 720),
        1.0,
        &result,
        "Yellow segment",
        3,
        5,
        14_000.0,
        false,
        None,
        0,
        0,
    );
    assert_eq!(pixels[(140 + 28) * 1280 + 57 + 420], expected);
}
#[test]
fn legacy_result_cells_follow_v0521_not_current_sheets() {
    use crate::config::SkinFormat::{Current, OpenTaiko05};
    assert_eq!(
        super::crown_sheet_cell(OpenTaiko05, false, false, false),
        (3, 0)
    );
    assert_eq!(
        super::crown_sheet_cell(OpenTaiko05, false, true, false),
        (3, 1)
    );
    assert_eq!(
        super::crown_sheet_cell(OpenTaiko05, true, true, true),
        (3, 2)
    );
    assert_eq!(super::crown_sheet_cell(Current, true, true, true), (4, 0));
    assert_eq!(super::crown_sheet_cell(Current, true, true, false), (4, 3));
    assert_eq!(super::legacy_soul_column(60.0, 0), 0);
    assert_eq!(super::legacy_soul_column(62.0, 0), 1);
    assert_eq!(super::legacy_soul_column(100.0, 0), 2);
    assert_eq!(super::legacy_soul_column(100.0, 1), 1);
    assert_eq!(super::result_soul_frame(OpenTaiko05, 4950.0, 50), 0);
    assert_eq!(super::result_soul_frame(OpenTaiko05, 5214.0, 50), 8);
    assert_eq!(super::result_soul_frame(OpenTaiko05, 5247.0, 50), 0);
}

#[test]
fn repacked_canonical_sheets_do_not_change_legacy_source_cells() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let config = SkinConfig::load(&root).unwrap();
    let crown = texture::from_file(&config.result_asset_path(&root, "CrownEffect.png")).unwrap();
    let soul = texture::from_file(&config.result_asset_path(&root, "Soul_Text.png")).unwrap();
    assert_eq!((crown.width, crown.height), (339, 448));
    assert_eq!((soul.width, soul.height), (111, 37));
    let canonical = texture::from_file(&root.join("Graphics/6_Result/CrownEffect.png")).unwrap();
    assert_eq!((canonical.width, canonical.height), (452, 448));
    for y in 0..448 {
        for x in 0..339 {
            let old_column = x / 113;
            let source_x = x % 113;
            let new_x = (old_column + 1) * 113 + source_x;
            assert_eq!(crown.pixels[y * 339 + x], canonical.pixels[y * 452 + new_x]);
        }
    }
    let canonical_soul = texture::from_file(&root.join("Graphics/6_Result/Soul_Text.png")).unwrap();
    assert_eq!((canonical_soul.width, canonical_soul.height), (37, 74));
    for y in 0..37 {
        for x in 0..37 {
            assert_eq!(
                soul.pixels[y * 111 + 37 + x],
                canonical_soul.pixels[y * 37 + x]
            );
            assert_eq!(
                soul.pixels[y * 111 + x],
                canonical_soul.pixels[(y + 37) * 37 + x]
            );
        }
    }
}
#[test]
fn result_phases_match_opentaiko_counter_constants_not_generic_countup() {
    use super::ResultTimeline as T;
    assert_eq!(T::new(1999.0, 100.0).gauge_percent(), 0.0);
    assert_eq!(T::new(2058.0, 100.0).gauge_percent(), 0.0);
    assert_eq!(T::new(2059.0, 100.0).gauge_percent(), 2.0);
    assert_eq!(T::new(4950.0, 100.0).gauge_percent(), 100.0);
    assert_eq!(T::new(0.0, 100.0).counts_start_ms(), 5950.0);
    assert_eq!(T::new(0.0, 100.0).score_start_ms(), 8470.0);
    assert_eq!(T::new(5949.0, 100.0).count_scale(0), None);
    assert_eq!(T::new(5950.0, 100.0).count_scale(0), Some(1.3));
    assert_eq!(T::new(6369.0, 100.0).count_scale(1), None);
    assert_eq!(T::new(6370.0, 100.0).count_scale(1), Some(1.3));
    assert!((T::new(8605.0, 100.0).score_scale().unwrap() - 1.65).abs() < 0.00001);
    assert_eq!(T::new(9469.0, 100.0).badge(false), None);
    assert_eq!(T::new(10969.0, 100.0).badge(true), None);
    assert_eq!(T::new(16000.0, 100.0).badge(true), Some((1.0, 1.0)));
    assert_eq!(T::new(1500.0, 0.0).flash_row(false), 1);
    assert_eq!(T::new(1540.0, 0.0).flash_row(false), 1);
    assert_eq!(T::new(1541.0, 0.0).flash_row(false), 2);
    assert_eq!(T::new(1581.0, 0.0).flash_row(false), 3);
    assert_eq!(T::new(1621.0, 0.0).flash_row(false), 0);
    assert_eq!(T::new(2059.0, 1.9).gauge_percent(), 0.0);
    assert_eq!(T::new(400.0, 0.0).fade_alpha(), 1.0);
    assert_eq!(T::new(402.0, 0.0).fade_alpha(), 252.0 / 255.0);
    assert_eq!(T::new(600.0, 0.0).fade_alpha(), 0.0);
}

#[test]
fn mountain_pop_scale_matches_count_stamp_easing_at_mountain_start() {
    use super::ResultTimeline as T;
    let start = T::new(0.0, 100.0).mountain_start_ms();
    assert_eq!(T::new(start - 1.0, 100.0).mountain_pop_scale(), None);
    assert_eq!(T::new(start, 100.0).mountain_pop_scale(), Some(1.3));
    let mid = T::new(start + 67.0, 100.0).mountain_pop_scale().unwrap();
    assert!((mid - 1.0891).abs() < 0.001, "mid={mid}");
    // Still inside the 135ms branch at +135 (1.3 - 0.3f32 rounds just
    // under 1.0); the settled value starts at +136.
    let settled = T::new(start + 135.0, 100.0).mountain_pop_scale().unwrap();
    assert!((settled - 1.0).abs() < 0.001, "settled={settled}");
    assert_eq!(T::new(start + 136.0, 100.0).mountain_pop_scale(), Some(1.0));
    assert_eq!(
        T::new(start + 4000.0, 100.0).mountain_pop_scale(),
        Some(1.0)
    );
}

#[test]
fn flower_petals_fade_in_hold_and_fade_out_inside_1500ms_loop() {
    assert_eq!(super::flower_rotate_opacity(5.0, 10.0), 0.0);
    assert_eq!(super::flower_rotate_opacity(10.0, 10.0), 0.0);
    assert_eq!(super::flower_rotate_opacity(60.0, 10.0), 127.0 / 255.0);
    assert_eq!(super::flower_rotate_opacity(110.0, 10.0), 1.0);
    assert_eq!(super::flower_rotate_opacity(400.0, 10.0), 1.0);
    assert_eq!(super::flower_rotate_opacity(450.0, 10.0), 0.6);
    assert_eq!(super::flower_rotate_opacity(460.0, 10.0), 127.0 / 255.0);
    assert_eq!(super::flower_rotate_opacity(510.0, 10.0), 0.0);
    assert_eq!(super::flower_rotate_opacity(1490.0, 10.0), 0.0);
}

#[test]
fn flower_petals_use_source_radians_and_unscaled_center_anchor() {
    assert!((super::flower_rotate_angle_degrees(510.0, 10.0, 5.0) + 15.915494).abs() < 0.0001);
    assert!((super::flower_rotate_angle_degrees(310.0, 10.0, -6.0) - 7.957747).abs() < 0.0001);
    assert_eq!(
        super::flower_rotate_center((10.0, 20.0), (10, 6), 2.0),
        (16.0, 37.6)
    );
    assert_eq!(
        super::flower_rotate_center((10.0, 20.0), (5, 3), 2.0),
        (19.0, 39.8)
    );
}

#[test]
fn dan_grade_screen_needs_a_graded_new_or_better_dan() {
    use crate::dan_result::DanBestCommit;
    let new_dan = DanBestCommit {
        grade_change: 1,
        ..Default::default()
    };
    let better = DanBestCommit {
        grade_change: 2,
        ..Default::default()
    };
    let same = DanBestCommit {
        grade_change: 0,
        ..Default::default()
    };
    assert!(super::dan_grade_screen_available(Some(&new_dan), true));
    assert!(super::dan_grade_screen_available(Some(&better), true));
    assert!(!super::dan_grade_screen_available(Some(&same), true));
    assert!(!super::dan_grade_screen_available(Some(&better), false));
    assert!(!super::dan_grade_screen_available(None, true));
}

#[test]
fn speech_bubble_column_matches_clear_state_and_gauge() {
    assert_eq!(super::speech_bubble_column(false, false, false, 39.9), 0);
    assert_eq!(super::speech_bubble_column(false, false, false, 40.0), 1);
    assert_eq!(super::speech_bubble_column(true, false, false, 99.9), 2);
    assert_eq!(super::speech_bubble_column(true, false, false, 100.0), 3);
    assert_eq!(super::speech_bubble_column(true, false, true, 0.0), 3);
    assert_eq!(super::speech_bubble_column(true, true, false, 0.0), 3);
}

#[test]
fn speech_bubble_choice_is_three_valued_and_replays_only_explicit_reference_choices() {
    for _ in 0..64 {
        assert!(super::speech_bubble_row(&SkinConfig::default()).unwrap() <= 2);
    }
    let root = std::env::temp_dir().join(format!("result-speech-choice-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    for row in 0..3 {
        std::fs::write(
            root.join("SkinConfig.ini"),
            format!("TjaPocket_Result_Speech_Row={row}\n"),
        )
        .unwrap();
        assert_eq!(
            super::speech_bubble_row(&SkinConfig::load(&root).unwrap()).unwrap(),
            row
        );
    }
    std::fs::write(
        root.join("SkinConfig.ini"),
        "TjaPocket_Result_Speech_Row=3\n",
    )
    .unwrap();
    assert!(super::speech_bubble_row(&SkinConfig::load(&root).unwrap()).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn soul_text_row_switches_below_norma() {
    assert_eq!(super::soul_text_row(80.0, 80.0), 0);
    assert_eq!(super::soul_text_row(79.9, 80.0), 1);
    assert_eq!(super::soul_text_row(96.0, 96.0), 0);
}
use super::*;

#[test]
fn legacy_dan_result_pages_before_exit() {
    let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.exists() {
        return;
    }
    let mut skin = ResultSkin::load(dir).unwrap();
    let result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        score: 1_000_000,
        rank_ceiling: 1_000_000,
        perfect: 8,
        good: 0,
        bad: 0,
        roll_hits: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 8,
        gauge: 100.0,
        cleared: true,
        adlib: 0,
        total_notes: 8,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        dan_song_results: vec![tja_core::DanSongResult {
            title: "QA".into(),
            subtitle: String::new(),
            difficulty: 3,
            level: 10,
            score: 1_000_000,
            perfect: 8,
            good: 0,
            bad: 0,
            roll_hits: 0,
            max_combo: 8,
            ..Default::default()
        }],
        dan_exam_results: vec![tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 1,
                individual: false,
                kind: tja_core::DanExamType::Gauge,
                red_value: 0,
                gold_value: 100,
                less: false,
            },
            song_index: 0,
            song_title: "QA".into(),
            value: 100.0,
            status: tja_core::DanExamStatus::BetterSuccess,
        }],
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: Some(tja_core::DanExamStatus::BetterSuccess),
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    let mut pixels = vec![0; 1280 * 720];
    skin.draw(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        &result,
        "QA",
        5,
        10,
        50_000.0,
        false,
        None,
        0,
        0,
    );
    assert_eq!(
        skin.dan_page_count, 2,
        "総合 and one 詳細 page for three songs or fewer"
    );
    assert_eq!(skin.dan_page, 0);
    assert!(!skin.dan_result_action(crate::dan_result::DanResultAction::Swap));
    assert_eq!(skin.dan_page, 1);
    assert!(!skin.dan_result_action(crate::dan_result::DanResultAction::Swap));
    assert_eq!(skin.dan_page, 0);
    assert!(!skin.dan_result_action(crate::dan_result::DanResultAction::Advance));
    assert_eq!(skin.dan_page, 1);
    assert!(skin.dan_result_action(crate::dan_result::DanResultAction::Advance));
}

#[test]
fn bundled_clear_result_draws_gauge_layers() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        return;
    }
    let mut skin = ResultSkin::load(dir).unwrap();
    assert!(
        skin.result_script.is_some(),
        "bundled SimpleStyle result script missing"
    );
    assert_eq!(skin.gauge_fill.width, 730);
    assert_eq!(skin.gauge_clear.as_ref().map(|t| t.width), Some(730));
    let mut pixels = vec![0u32; 1920 * 1080];
    let mut frame = Frame::new(&mut pixels, 1920, 1080);
    let result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_000_000,
        score: 0,
        perfect: 1,
        good: 0,
        bad: 0,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 1,
        gauge: 100.0,
        cleared: true,
        total_notes: 1,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: None,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    skin.draw(
        &mut frame, 1.0, &result, "test", 1, 5, 16000.0, false, None, 0, 0,
    );
    assert!(!skin.script_disabled, "bundled result script failed");
    assert!(
        !skin.script_textures.is_empty(),
        "result script drew no assets"
    );
    assert_ne!(pixels[220 * 1920 + 100], 0xFF00_0000);
    assert!(pixels.iter().any(|pixel| {
        let r = (pixel >> 16) & 0xff;
        let g = (pixel >> 8) & 0xff;
        let b = pixel & 0xff;
        r > 180 && g > 80 && b < 100
    }));
}

#[test]
fn bundled_clear_result_draws_gauge_at_android_render_scale() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        return;
    }
    let mut skin = ResultSkin::load(dir).unwrap();
    let mut pixels = vec![0u32; 960 * 540];
    let mut frame = Frame::new(&mut pixels, 960, 540);
    let result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_000_000,
        score: 0,
        perfect: 1,
        good: 0,
        bad: 0,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 1,
        gauge: 100.0,
        cleared: true,
        total_notes: 1,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: None,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    skin.draw(
        &mut frame, 0.5, &result, "test", 1, 5, 16000.0, false, None, 0, 0,
    );
    let probe = pixels[120 * 960 + 50];
    assert_ne!(probe, 0xFF00_0000, "gauge probe={probe:#010x}");
    let yellow = pixels
        .iter()
        .filter(|pixel| {
            let r = (**pixel >> 16) & 0xff;
            let g = (**pixel >> 8) & 0xff;
            let b = **pixel & 0xff;
            r > 180 && g > 80 && b < 100
        })
        .count();
    assert!(yellow > 1000, "yellow gauge pixels={yellow}");
}

#[test]
fn bundled_result_loads_nameplate_and_mountain_assets() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        return;
    }
    let skin = ResultSkin::load(dir).unwrap();
    assert!(
        skin.nameplate.is_some(),
        "bundled NamePlate module textures missing"
    );
    assert!(skin.flower.is_some(), "bundled Flower.png missing");
    assert_eq!(skin.flower_rotate.len(), 5, "bundled Rotate_1..5 missing");
    assert!(
        skin.speech_bubble.is_some(),
        "bundled Speech_Bubble.png missing"
    );
}

#[test]
fn nijiiro_dan_and_tower_results_use_their_dedicated_art() {
    let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.exists() {
        return;
    }
    let mut skin = ResultSkin::load(dir).unwrap();
    assert!(skin.dan_song_panel_base.is_some());
    assert!(skin.dan_song_panel_main.is_some());
    assert!(skin.dan_rank.is_some());
    assert!(skin.dan_difficulty_symbol.is_some());
    assert!(skin.dan_level_number.is_some());
    assert!(skin.tower_background.is_some());
    assert!(skin.tower_panel.is_some());

    let mut result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_000_000,
        score: 123_456,
        perfect: 120,
        good: 3,
        bad: 1,
        roll_hits: 24,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 80,
        gauge: 85.0,
        cleared: true,
        total_notes: 124,
        branch: 0,
        full_combo: false,
        all_perfect: false,
        dan_song_results: Vec::new(),
        dan_exam_results: vec![tja_core::DanExamResult {
            exam: tja_core::DanExam {
                individual: false,
                slot: 1,
                kind: tja_core::DanExamType::Gauge,
                red_value: 60,
                gold_value: 80,
                less: false,
            },
            song_index: 0,
            song_title: "test".into(),
            value: 85.0,
            status: tja_core::DanExamStatus::BetterSuccess,
        }],
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: Some(tja_core::DanExamStatus::BetterSuccess),
        tower_failed: false,
        tower_lives_remaining: 3,
        tower_lives_max: 5,
    };
    result.dan_song_results = vec![tja_core::DanSongResult {
        title: "Segment One".into(),
        subtitle: String::new(),
        difficulty: 3,
        level: 10,
        score: 90_000,
        perfect: 40,
        good: 2,
        bad: 1,
        roll_hits: 8,
        max_combo: 32,
        ..Default::default()
    }];
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw(
        &mut frame, 1.0, &result, "Dan", 5, 10, 10_000.0, false, None, 9, 10,
    );
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0xFF00_0000));

    let first_song = result.dan_song_results[0].clone();
    result.dan_song_results = (0..7)
        .map(|index| {
            let mut song = first_song.clone();
            song.title = format!("Song {}", index + 1);
            song
        })
        .collect();
    let mut first_page = vec![0; 1280 * 720];
    let mut second_page = vec![0; 1280 * 720];
    skin.draw(
        &mut Frame::new(&mut first_page, 1280, 720),
        1.0,
        &result,
        "Dan",
        5,
        10,
        10_000.0,
        false,
        None,
        9,
        10,
    );
    skin.draw(
        &mut Frame::new(&mut second_page, 1280, 720),
        1.0,
        &result,
        "Dan",
        5,
        10,
        15_000.0,
        false,
        None,
        9,
        10,
    );
    assert_ne!(
        first_page, second_page,
        "later song results must be visible"
    );
    assert_eq!(
        first_page[0], second_page[0],
        "condition page must keep the selected skin background"
    );

    let current_dir = std::path::Path::new("../../app/src/main/assets/skins/akira-nijiiro");
    if current_dir.exists() {
        let mut current = ResultSkin::load(current_dir).unwrap();
        let mut songs = vec![0; 1280 * 720];
        let mut conditions = vec![0; 1280 * 720];
        current.draw(
            &mut Frame::new(&mut songs, 1280, 720),
            1.0,
            &result,
            "Dan",
            5,
            10,
            10_000.0,
            false,
            None,
            9,
            10,
        );
        current.draw(
            &mut Frame::new(&mut conditions, 1280, 720),
            1.0,
            &result,
            "Dan",
            5,
            10,
            15_000.0,
            false,
            None,
            9,
            10,
        );
        assert_eq!(
            songs[0], conditions[0],
            "current skin background must also remain unchanged"
        );
        assert_ne!(
            songs, conditions,
            "current skin must show conditions separately"
        );
    }

    if let Some(paths) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_SKINS") {
        for path in std::env::split_paths(&paths) {
            let mut fixture = result.clone();
            fixture.dan_song_results.truncate(3);
            for (slot, kind, red, gold, value, less) in [
                (2, tja_core::DanExamType::JudgeGood, 20, 10, 3.0, true),
                (3, tja_core::DanExamType::JudgeBad, 6, 3, 1.0, true),
            ] {
                fixture.dan_exam_results.push(tja_core::DanExamResult {
                    exam: tja_core::DanExam {
                        slot,
                        kind,
                        individual: false,
                        red_value: red,
                        gold_value: gold,
                        less,
                    },
                    song_index: 0,
                    song_title: String::new(),
                    value,
                    status: tja_core::DanExamStatus::BetterSuccess,
                });
            }
            for index in 0..3 {
                fixture.dan_exam_results.push(tja_core::DanExamResult {
                    exam: tja_core::DanExam {
                        slot: 4,
                        kind: tja_core::DanExamType::Roll,
                        individual: true,
                        red_value: 20,
                        gold_value: 30,
                        less: false,
                    },
                    song_index: index,
                    song_title: String::new(),
                    value: 35.0,
                    status: tja_core::DanExamStatus::BetterSuccess,
                });
            }
            let mut external = ResultSkin::load(&path).unwrap();
            let mut songs = vec![0; 1920 * 1080];
            let mut conditions = vec![0; 1920 * 1080];
            external.draw(
                &mut Frame::new(&mut songs, 1920, 1080),
                1.0,
                &fixture,
                "Dan",
                5,
                10,
                10_000.0,
                false,
                None,
                9,
                10,
            );
            external.draw(
                &mut Frame::new(&mut conditions, 1920, 1080),
                1.0,
                &fixture,
                "Dan",
                5,
                10,
                15_000.0,
                false,
                None,
                9,
                10,
            );
            let corner = (1080 - 1) * 1920 + (1920 - 1);
            assert_eq!(
                songs[corner], conditions[corner],
                "external condition page must retain its own background"
            );
            assert_ne!(songs, conditions, "external conditions must be visible");
            let mut game = crate::GameSkin::load(&path).unwrap();
            let mut gameplay = vec![0; 1920 * 1080];
            let mut frame = Frame::new(&mut gameplay, 1920, 1080);
            game.draw_dan_certificate_background(&mut frame, 1.0);
            game.draw_dan_certificate_exams(
                &mut frame,
                1.0,
                &fixture.dan_exam_results,
                0,
                3,
                5000.0,
                true,
            );
            assert!(gameplay.iter().any(|pixel| *pixel != 0));
            let mut selection = vec![0; 1920 * 1080];
            let selection_result = crate::select::SelectSkin::load(&path).map(|mut select| {
                let bar = crate::select::SongBar {
                    favorite: false,
                    box_character: "0".into(),
                    metadata: Default::default(),
                    kind: crate::select::SongBarKind::Song,
                    title: "初段".into(),
                    subtitle: String::new(),
                    genre: 0,
                    level: 0,
                    course: "Dan".into(),
                    course_index: 5,
                    levels: [-1; 5],
                    bpms: [120; 3],
                    maker: String::new(),
                    background_type: 0,
                    background_color: 0,
                    bar_color: 0,
                    text_colors: select.song_text_colors(""),
                    clears: [0; 5],
                    ranks: [0; 5],
                };
                select.draw(
                    &mut Frame::new(&mut selection, 1920, 1080),
                    1.0,
                    &[bar],
                    0,
                    5000.0,
                );
            });
            if let Some(output) = std::env::var_os("TJA_POCKET_EXTERNAL_DAN_OUTPUT") {
                let name = path.file_name().unwrap().to_string_lossy();
                for (suffix, pixels) in [
                    ("selection", selection),
                    ("gameplay", gameplay),
                    ("songs", songs),
                    ("conditions", conditions),
                ] {
                    let file = std::fs::File::create(
                        std::path::Path::new(&output).join(format!("{name}-{suffix}.png")),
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
            selection_result.expect("external selection skin must load");
        }
    }

    result.dan_overall_status = None;
    skin.draw(
        &mut frame,
        1.0,
        &result,
        "Tower",
        6,
        10,
        10_000.0,
        false,
        Some("0"),
        9,
        10,
    );
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0xFF00_0000));
}

#[test]
fn bundled_failed_result_still_draws_mood_bubble_after_mountain() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        return;
    }
    let mut skin = ResultSkin::load(dir).unwrap();
    let mut pixels = vec![0u32; 1920 * 1080];
    let mut frame = Frame::new(&mut pixels, 1920, 1080);
    let result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_000_000,
        score: 0,
        perfect: 1,
        good: 0,
        bad: 9,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 1,
        gauge: 42.0,
        cleared: false,
        total_notes: 10,
        branch: 0,
        full_combo: false,
        all_perfect: false,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: None,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    skin.draw(
        &mut frame, 1.0, &result, "test", 1, 5, 16000.0, false, None, 0, 0,
    );
    assert!(!skin.script_disabled, "bundled result script failed");
}
