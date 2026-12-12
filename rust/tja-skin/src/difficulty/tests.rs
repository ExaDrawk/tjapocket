#[test]
fn difficulty_panel_and_cursor_begin_on_their_own_source_counters() {
    assert_eq!(super::difficulty_panel_opacity(1254.0), 0.0);
    assert_eq!(super::difficulty_panel_opacity(1255.0), 0.0);
    assert!((super::difficulty_panel_opacity(1382.0) - 127.0 / 255.0).abs() < 0.0001);
    assert_eq!(super::difficulty_panel_opacity(1510.0), 1.0);
    assert_eq!(super::DIFFICULTY_CARD_ENTRY_COMPLETE_MS, 1935.0);
    let mut skin = DifficultySkin::empty();
    skin.difficulty_back = Some(Texture::solid(1, 1, 0xFFFFFFFF));
    skin.bar_color = 0xFFFFFFFF;
    skin.difficulty_back_pos = (0.5, 0.5);
    let mut pixels = [0xFF0000FF];
    skin.draw_transition_overlay(
        &mut Frame::new(&mut pixels, 1, 1),
        1.0,
        "",
        "",
        &[],
        0,
        1254.0,
    );
    assert_eq!(pixels[0], 0xFF0000FF, "no new actor before the source gate");
    skin.draw_transition_overlay(
        &mut Frame::new(&mut pixels, 1, 1),
        1.0,
        "",
        "",
        &[],
        0,
        1382.0,
    );
    assert_eq!(
        pixels[0],
        tja_render::blend_colors(0xFF0000FF, 255, 255, 255, 127.0 / 255.0)
    );
}
#[test]
fn legacy_menu_clock_handoff_and_decide_do_not_reset_the_normal_loop() {
    let mut skin = DifficultySkin::empty();
    skin.set_menu_loop_offset(8400.0);
    skin.set_menu_loop_offset(f64::NAN);
    assert_eq!(skin.menu_loop_offset_ms, 8400.0);
    assert_eq!(
        skin.menu_character_cue(1100.0),
        crate::MenuCharacterCue::Select { elapsed_ms: 1100.0 }
    );
    skin.begin_menu_decision(f64::NAN);
    assert!(skin.menu_jump_started_ms.is_none());
    skin.begin_menu_decision(1300.0);
    skin.begin_menu_decision(1400.0);
    assert_eq!(
        skin.menu_character_cue(1322.0),
        crate::MenuCharacterCue::Jump { elapsed_ms: 22.0 }
    );
    assert_eq!(skin.menu_loop_offset_ms + 1322.0, 9722.0);
}
use super::{DifficultyBar, DifficultySkin};
use tja_render::{Frame, Texture};

#[test]
fn difficulty_bar_keeps_course_and_level() {
    let bar = DifficultyBar {
        index: 3,
        level: 10,
        clear: 0,
        rank: 0,
    };
    assert_eq!(bar.index, 3);
    assert_eq!(bar.level, 10);
}

#[test]
fn two_digit_difficulty_level_matches_opentaiko_digit_order() {
    let digit_colors = (0..10).map(|digit| 0xFF00_0000 | digit).collect();
    let mut skin = DifficultySkin::empty();
    skin.difficulty_number = Some(Texture::from_argb(10, 1, digit_colors));
    skin.number_x = vec![10.0];
    skin.number_y = vec![2.0];
    skin.number_interval = (2.0, 0.0);

    let (width, height) = (24, 5);
    let mut pixels = vec![0; width * height];
    let mut frame = Frame::new(&mut pixels, width, height);
    skin.draw_level(
        skin.difficulty_number.as_ref().unwrap(),
        &mut frame,
        1.0,
        0,
        10,
    );

    assert_eq!(pixels[2 * width + 10], 0xFF00_0001);
    assert_eq!(pixels[2 * width + 12], 0xFF00_0000);
}

#[test]
fn bundled_difficulty_assets_render_course_cards() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = DifficultySkin::load(dir).expect("bundled skin");
    let bars = [
        DifficultyBar {
            index: 0,
            level: 3,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: 1,
            level: 5,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: 2,
            level: 7,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: 3,
            level: 10,
            clear: 0,
            rank: 0,
        },
    ];
    let mut pixels = vec![0xFF10_1010; 1920 * 1080];
    {
        let mut frame = tja_render::Frame::new(&mut pixels, 1920, 1080);
        skin.draw(&mut frame, 1.0, "HYPERNOVA", "", &bars, 1, 2_000.0);
    }
    let saturated = pixels
        .iter()
        .filter(|pixel| {
            let red = (**pixel >> 16) & 0xFF;
            let green = (**pixel >> 8) & 0xFF;
            let blue = **pixel & 0xFF;
            let max = red.max(green).max(blue);
            let min = red.min(green).min(blue);
            max > min + 40
        })
        .count();
    assert!(
        saturated > 10_000,
        "difficulty cards were not rendered: {saturated}"
    );

    skin.play_transition(3, 4, 2_000.0);
    let mut frame = tja_render::Frame::new(&mut pixels, 1920, 1080);
    for _ in 0..3 {
        skin.draw(&mut frame, 1.0, "HYPERNOVA", "", &bars, 3, 2_000.0);
    }
    assert!(
        !skin.transition_cache.is_empty(),
        "bundled ExToExtra Lua assets were not resolved"
    );
}

#[test]
fn close_and_options_use_their_skin_cursor_and_short_back_plate() {
    assert_eq!(super::asset_index(i32::MIN), None);
    assert_eq!(super::asset_index(i32::MAX), None);
    let mut skin = DifficultySkin::empty();
    skin.difficulty_select_bar = Some(Texture::solid(1, 1, 0xFF00_FF00));
    skin.select_back_x = vec![1.0, 6.0];
    skin.select_back_y = vec![2.0; 2];
    skin.select_back_rects = [(0, 0, 0, 0), (0, 0, 1, 1)];
    skin.select_x = vec![1.0, 6.0];
    skin.select_y = vec![1.0; 2];
    skin.select_cursor_rect = (0, 0, 1, 1);
    let items = [
        DifficultyBar {
            index: -2,
            level: -1,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: -1,
            level: -1,
            clear: 0,
            rank: 0,
        },
    ];
    for cursor in 0..2 {
        let mut pixels = vec![0; 8 * 4];
        let mut frame = Frame::new(&mut pixels, 8, 4);
        skin.draw_transition_overlay(&mut frame, 1.0, "", "", &items, cursor, 1935.0);
        let x = [1, 6][cursor];
        let other_x = [6, 1][cursor];
        assert_eq!(pixels[8 + x], 0xFF00_FF00, "selected row cursor");
        assert_eq!(pixels[16 + x], 0xFF00_FF00, "short menu back plate");
        assert_eq!(pixels[8 + other_x], 0, "other row stays unselected");
        assert_eq!(pixels[16 + other_x], 0);
    }
}

#[test]
fn difficulty_course_content_draws_over_the_selected_back_plate() {
    let mut skin = DifficultySkin::empty();
    skin.resolution = (8.0, 8.0);
    skin.difficulty_bar = Some(Texture::solid(1, 1, 0xFFFF_0000));
    skin.difficulty_select_bar = Some(Texture::solid(1, 1, 0xFF00_FF00));
    skin.bar_x = vec![0.0, 0.0, 4.0, 0.0, 0.0, 0.0];
    skin.bar_y = vec![0.0, 0.0, 4.0, 0.0, 0.0, 0.0];
    skin.bar_rects = vec![(0, 0, 1, 1); 6];
    skin.select_back_x = vec![0.0, 0.0, 4.0, 0.0, 0.0, 0.0];
    skin.select_back_y = vec![0.0, 0.0, 4.0, 0.0, 0.0, 0.0];
    skin.select_back_rects = [(0, 0, 1, 1); 2];
    let bars = [DifficultyBar {
        index: 0,
        level: 5,
        clear: 0,
        rank: 0,
    }];
    let mut pixels = vec![0xFF10_1010; 8 * 8];
    let mut frame = Frame::new(&mut pixels, 8, 8);
    skin.draw_transition_overlay(&mut frame, 1.0, "", "", &bars, 0, 1935.0);

    assert_eq!(pixels[4 + 4 * 8], 0xFFFF_0000);
}

#[test]
fn single_player_difficulty_draw_hides_the_coin_slot_two_player_half() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = DifficultySkin::load(dir).expect("bundled skin");
    skin.nameplate_skin = None;
    let bars = [DifficultyBar {
        index: 0,
        level: 5,
        clear: 0,
        rank: 0,
    }];
    let (width, height) = (1920, 1080);
    let render = |skin: &mut DifficultySkin| {
        let mut pixels = vec![0xFF10_1010; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw(&mut frame, 1.0, "MADA", "", &bars, 0, 2_000.0);
        pixels
    };
    let with_coin = render(&mut skin);
    skin.selection_hud.set_coin_slot(None);
    let without_coin = render(&mut skin);
    assert_ne!(
        with_coin[530 * width + 100],
        without_coin[530 * width + 100]
    );
    assert_eq!(
        with_coin[530 * width + 1800],
        without_coin[530 * width + 1800]
    );
}

#[test]
fn difficulty_lua_transition_duration_is_independent_of_refresh_rate() {
    const SIMPLESTYLE_TRANSITION_DURATION_MS: f64 = 150.0;
    for refresh_rate_hz in [60.0_f64, 90.0, 120.0, 144.0] {
        let mut clock = super::TransitionClock::new(1_000.0, SIMPLESTYLE_TRANSITION_DURATION_MS);
        let frame_interval_ms = 1_000.0 / refresh_rate_hz;
        let mut frame = 0_u32;
        while !clock.is_complete() {
            frame += 1;
            clock.advance(1_000.0 + frame as f64 * frame_interval_ms);
            assert!(
                frame < 100,
                "transition did not finish at {refresh_rate_hz} Hz"
            );
        }
        assert_eq!(clock.elapsed_ms, SIMPLESTYLE_TRANSITION_DURATION_MS);
        assert_eq!(frame, (refresh_rate_hz * 0.15).ceil() as u32);
    }
}

#[test]
fn difficulty_lua_transition_clock_ignores_duplicate_and_backward_frames() {
    let mut clock = super::TransitionClock::new(100.0, 150.0);
    assert!((clock.advance(120.0) - 0.02).abs() < 0.000_001);
    assert_eq!(clock.advance(120.0), 0.0);
    assert_eq!(clock.advance(110.0), 0.0);
    assert!((clock.advance(135.0) - 0.015).abs() < 0.000_001);
    assert!((clock.advance(1_000.0) - 0.115).abs() < 0.000_001);
    assert!(clock.is_complete());
}

#[test]
fn bundled_open_taiko_transition_duration_comes_from_skin_config() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = DifficultySkin::load(dir).expect("bundled skin");
    assert_eq!(skin.transition_durations_ms, [150.0, 150.0]);
    assert!(skin.genre_backgrounds.iter().all(Option::is_none));
    skin.set_genre("Namco Original");
    assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 1);
}

#[test]
fn bundled_difficulty_title_font_matches_opentaiko_texture_scale() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = DifficultySkin::load(dir).expect("bundled skin");
    assert!((skin.title_font_size - 42.9).abs() < 0.001);
}

#[test]
fn difficulty_font_matches_053_for_legacy_skin() {
    // CActSelect難易度選択画面.cs:112-118 (0.5.3) hard-codes pfTitle 28 pt
    // and pfSubTitle 16 pt; the song bar's SongSelect_MusicName_Scale does
    // not apply to this screen.
    let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = DifficultySkin::load(dir).expect("bundled legacy skin");
    assert!((skin.title_font_size - 36.4).abs() < 0.001);
    assert!((skin.subtitle_font_size - 20.8).abs() < 0.001);
    assert!((skin.title_outline_radius - 4.8533333).abs() < 0.001);
    assert!((skin.subtitle_outline_radius - 2.7733333).abs() < 0.001);
    assert_eq!(skin.text_outline_color, 0xFF000000);
}

/// akira-nijiiro ships no `Fonts` folder and no font key, but 0.5.3 still
/// draws the song title: its `FontName` default is a system family
/// (CConfigIni.cs:1365). The title band must not come out empty.
#[test]
fn a_skin_without_fonts_still_draws_the_difficulty_title() {
    let dir = std::path::Path::new("../../app/src/main/assets/skins/akira-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the akira-nijiiro asset is not present");
        return;
    }
    let skin = DifficultySkin::load(dir).expect("bundled legacy skin");
    assert!(
        skin.title_font.is_some(),
        "the song title font must fall back to the system font"
    );
}

#[test]
fn difficulty_transition_reuses_command_buffer_after_warmup() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = DifficultySkin::load(dir).expect("bundled skin");
    skin.play_transition(3, 4, 1_000.0);
    let mut pixels = vec![0; 16];
    let mut storage = None;
    for frame_index in 1..=8 {
        let mut frame = tja_render::Frame::new(&mut pixels, 4, 4);
        skin.draw_transition(&mut frame, 1.0, 1_000.0 + frame_index as f64 * 8.0);
        let current = (
            skin.transition_commands.as_ptr(),
            skin.transition_commands.capacity(),
        );
        if let Some(previous) = storage {
            assert_eq!(current, previous, "transition command buffer reallocated");
        } else {
            storage = Some(current);
        }
    }
}

#[test]
fn cursor_sway_follows_the_opentaiko_ctbaranime_180_tick_counter() {
    let mut skin = DifficultySkin::empty();
    skin.select_bar_animation = (6.0, 10.0);
    assert_eq!(
        skin.bar_sway_offset(1_000.0),
        (0.0, 0.0),
        "a fresh ctBarAnime rests at 0 with no sway"
    );
    skin.start_bar_sway(1_000.0);
    assert_eq!(skin.bar_sway_offset(1_000.0), (0.0, 0.0));
    assert_eq!(
        skin.bar_sway_offset(990.0),
        (0.0, 0.0),
        "backward frame times cannot rewind the sway"
    );
    let peak = skin.bar_sway_offset(1_090.0);
    assert!((peak.0 - 6.0).abs() < 0.001, "sin(90°) scales Anime[0]");
    assert!((peak.1 - 10.0).abs() < 0.001, "sin(90°) scales Anime[1]");
    let settled = skin.bar_sway_offset(1_180.0);
    assert!(
        settled.0.abs() < 0.001 && settled.1.abs() < 0.001,
        "sin(180°) settles back to the rest position"
    );
    let stopped = skin.bar_sway_offset(5_000.0);
    assert!(
        stopped.0.abs() < 0.001 && stopped.1.abs() < 0.001,
        "the 180-tick counter stops instead of looping"
    );
}

#[test]
fn cursor_entry_offset_uses_opentaiko_config_axes_and_is_applied_once() {
    let animation_in = (4.0, 75.0);
    let animation = (2.0, 15.0);
    let start = super::select_cursor_entry_offset(0.0, animation_in, animation);
    assert!((start.0 + 8.0).abs() < 0.001);
    assert!((start.1 + 30.0).abs() < 0.001);

    let halfway = super::select_cursor_entry_offset(340.0, animation_in, animation);
    assert!((halfway.0 + 4.0).abs() < 0.001);
    assert!((halfway.1 + 15.0).abs() < 0.001);

    let settled = super::select_cursor_entry_offset(680.0, animation_in, animation);
    assert!(settled.0.abs() < 0.001 && settled.1.abs() < 0.001);
}

#[test]
fn bundled_skin_reads_the_cursor_sway_from_its_skin_config() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = DifficultySkin::load(dir).expect("bundled skin");
    assert_eq!(
        skin.select_bar_animation,
        (0.0, 15.0),
        "SongSelectConfig.ini SongSelect_Difficulty_Select_Bar_Anime"
    );
    let fallback = DifficultySkin::empty();
    assert_eq!(
        fallback.select_bar_animation,
        (0.0, 10.0),
        "CSkin.cs default SongSelect_Difficulty_Select_Bar_Anime = [0, 10]"
    );
}

#[test]
fn missing_courses_render_the_gray_difficulty_bar_without_numbers() {
    let mut skin = DifficultySkin::empty();
    skin.difficulty_bar = Some(Texture::solid(8, 8, 0xFF00_FF00));
    skin.bar_x = vec![0.0; 6];
    skin.bar_y = vec![0.0; 6];
    let (width, height) = (16, 16);
    let render = |level: i32| {
        let mut pixels = vec![0; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw_difficulty_bar(
            &mut frame,
            1.0,
            2,
            &DifficultyBar {
                index: 2,
                level,
                clear: 0,
                rank: 0,
            },
        );
        pixels
    };
    assert_eq!(
        render(5)[0],
        0xFF00_FF00,
        "available courses keep color4 white"
    );
    assert_eq!(
        render(-1)[0],
        0xFF00_8000,
        "missing courses use color4(0.5, 0.5, 0.5, 1)"
    );
}

#[test]
fn level_thirteen_stars_render_the_eleventh_and_beyond_red() {
    let mut skin = DifficultySkin::empty();
    skin.difficulty_bar = Some(Texture::solid(1, 1, 0xFFFF_FFFF));
    skin.bar_x = vec![0.0; 6];
    skin.bar_y = vec![100.0; 6];
    skin.difficulty_star = Some(Texture::solid(2, 1, 0xFFFF_FFFF));
    skin.star_x = vec![0.0];
    skin.star_y = vec![0.0];
    skin.star_interval = (2.0, 0.0);
    let (width, height) = (32, 2);
    let render = |level: i32| {
        let mut pixels = vec![0; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw_difficulty_bar(
            &mut frame,
            1.0,
            2,
            &DifficultyBar {
                index: 2,
                level,
                clear: 3,
                rank: 0,
            },
        );
        pixels
    };

    let level_ten = render(10);
    for star_index in 0..10usize {
        assert_eq!(
            level_ten[star_index * 2],
            0xFFFF_FFFF,
            "star slot {star_index} stays white at level 10"
        );
    }
    assert_eq!(level_ten[20], 0, "only ten star slots are drawn");

    let level_thirteen = render(13);
    for star_index in 0..3usize {
        assert_eq!(
            level_thirteen[star_index * 2],
            0xFFFF_3333,
            "star slot {star_index} uses color4(1, 0.2, 0.2) at level 13"
        );
    }
    for star_index in 3..10usize {
        assert_eq!(level_thirteen[star_index * 2], 0xFFFF_FFFF);
    }
}

#[test]
fn nijiiro_red_star_sheet_replaces_the_tinted_star() {
    let mut skin = DifficultySkin::empty();
    skin.difficulty_bar = Some(Texture::solid(1, 1, 0xFFFF_FFFF));
    skin.bar_x = vec![0.0; 6];
    skin.bar_y = vec![100.0; 6];
    skin.difficulty_star = Some(Texture::solid(2, 1, 0xFFFF_FFFF));
    skin.difficulty_star_red = Some(Texture::solid(2, 1, 0xFF00_0001));
    skin.star_x = vec![0.0];
    skin.star_y = vec![0.0];
    skin.star_interval = (2.0, 0.0);
    let mut pixels = vec![0; 32 * 2];
    let mut frame = Frame::new(&mut pixels, 32, 2);
    skin.draw_difficulty_bar(
        &mut frame,
        1.0,
        2,
        &DifficultyBar {
            index: 2,
            level: 11,
            clear: 0,
            rank: 0,
        },
    );
    assert_eq!(
        pixels[0], 0xFF00_0001,
        "level 11 draws its eleventh star from the dedicated red sheet"
    );
    assert_eq!(
        pixels[2], 0xFFFF_FFFF,
        "slot 1 stays white below the eleventh star"
    );
    assert_eq!(pixels[4], 0xFFFF_FFFF);
}

#[test]
fn bundled_nijiiro_skin_reads_the_difficulty_crown_positions() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = DifficultySkin::load(&dir).expect("bundled Nijiiro difficulty skin");
    // bundled SkinConfig.ini SongSelect_Difficulty_Crown_1P_* and
    // SongSelect_Difficulty_ScoreRank_1P_* (1P row of the CSkin.cs
    // L8124-8139 course columns).
    assert_eq!(skin.crown_x, vec![445.0, 589.0, 733.0, 877.0, 877.0]);
    assert_eq!(skin.crown_y, vec![284.0; 5]);
    assert_eq!(skin.score_rank_x, vec![467.0, 611.0, 755.0, 899.0, 899.0]);
    assert_eq!(skin.score_rank_y, vec![282.0; 5]);
    assert!(skin.difficulty_crown.is_some());
    assert!(skin.score_rank.is_some());

    // The SimpleStyle port carries the same keys in 1080p space.
    let simple = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    let skin = DifficultySkin::load(&simple).expect("bundled SimpleStyle difficulty skin");
    assert_eq!(skin.crown_x, vec![668.0, 884.0, 1100.0, 1316.0, 1316.0]);
    assert_eq!(skin.crown_y, vec![426.0; 5]);
    assert_eq!(
        skin.score_rank_x,
        vec![701.0, 917.0, 1133.0, 1349.0, 1349.0]
    );
    assert_eq!(skin.score_rank_y, vec![423.0; 5]);
}

#[test]
fn difficulty_crown_and_score_rank_follow_the_course_table_values() {
    use super::DifficultyBar;
    use crate::select::score_rank_cell;
    let mut skin = DifficultySkin::empty();
    skin.difficulty_bar = Some(Texture::solid(4, 4, 0xFF00_00FF));
    skin.bar_x = vec![0.0; 7];
    skin.bar_y = vec![0.0; 7];
    // 5 crown columns of 2x6 px, row-major: column colour encodes the
    // clear table value (column c paints (c + 1) << 4 | 1).
    let crown_columns: Vec<u32> = (0..6u32)
        .flat_map(|_| (0..5u32).flat_map(|column| vec![0xFF00_0000 | (((column + 1) << 4) + 1); 2]))
        .collect();
    skin.difficulty_crown = Some(Texture::from_argb(10, 6, crown_columns));
    skin.crown_x = vec![10.0, 10.0, 10.0, 10.0, 10.0];
    skin.crown_y = vec![4.0; 5];
    // 7 rank rows of one solid colour; 0.65 scale shrinks 4x2 to 2.6x1.3.
    skin.score_rank = Some(Texture::from_argb(4, 14, vec![0xFF0F_0F0F; 56]));
    skin.score_rank_x = vec![40.0; 5];
    skin.score_rank_y = vec![4.0; 5];

    let (width, height) = (64usize, 12usize);
    let render = |bar: &DifficultyBar| {
        let mut pixels = vec![0; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw_difficulty_bar(&mut frame, 1.0, 2, bar);
        pixels
    };

    // Clear table value 2 (cleared) draws crown column 2 at (10, 4),
    // top-left anchored like the C# t2D描画.
    let cleared = render(&DifficultyBar {
        index: 3,
        level: 10,
        clear: 2,
        rank: 0,
    });
    assert_eq!(cleared[4 * width + 10], 0xFF00_0031, "crown column 2");
    assert_eq!(cleared[4 * width + 40], 0, "no rank mark for rank 0");

    // All perfect (table 4) selects the last crown column; rank 7 draws
    // the seventh row at 0.65 scale (L297-298).
    let perfect = render(&DifficultyBar {
        index: 3,
        level: 13,
        clear: 4,
        rank: 7,
    });
    assert_eq!(perfect[4 * width + 10], 0xFF00_0051, "crown column 4");
    let rank_index = score_rank_cell(7);
    assert_eq!(rank_index, 6, "1M tier row");
    assert_eq!(perfect[4 * width + 40], 0xFF0F_0F0F, "score rank mark");

    // Grayed courses (level < 0) draw neither crown nor rank (L360-361).
    let missing = render(&DifficultyBar {
        index: 3,
        level: -1,
        clear: 4,
        rank: 7,
    });
    assert_eq!(missing[4 * width + 10], 0);
    assert_eq!(missing[4 * width + 40], 0);
}
