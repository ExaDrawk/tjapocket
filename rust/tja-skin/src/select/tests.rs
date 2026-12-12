#[test]
fn bpm_panel_draws_distinct_values_from_the_units_origin_with_xy_intervals() {
    let mut skin = SelectSkin::empty();
    skin.show_bpm = true;
    skin.bpm_number = Some(Texture::from_argb(
        10,
        1,
        (0..10).map(|digit| 0xFF00_0000 | (digit + 1)).collect(),
    ));
    skin.bpm_x = vec![20.0, 50.0, 90.0];
    skin.bpm_y = vec![10.0; 3];
    skin.bpm_interval = (3.0, 2.0);
    let mut song = SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: String::new(),
        subtitle: String::new(),
        genre: 0,
        level: 1,
        course: "Oni".into(),
        course_index: 3,
        levels: [-1, -1, -1, 1, -1],
        bpms: [123, 89, 4567],
        maker: String::new(),
        background_type: 0,
        background_color: 0,
        bar_color: 0,
        text_colors: (0, 0),
        clears: [0; 5],
        ranks: [0; 5],
    };
    for values in [[123, 89, 4567], [0, 9, 10]] {
        song.bpms = values;
        for scale in [1, 2] {
            let (width, height) = (110 * scale, 16 * scale);
            let mut pixels = vec![0; width * height];
            skin.draw_song_info(
                &mut Frame::new(&mut pixels, width, height),
                scale as f32,
                &song,
            );
            let mut expected = vec![0; pixels.len()];
            for (slot, value) in values.iter().enumerate() {
                for (index, digit) in value.to_string().bytes().rev().enumerate() {
                    let x = ([20, 50, 90][slot] - index * 3) * scale;
                    let y = (10 - index * 2) * scale;
                    for row in y..y + scale {
                        expected[row * width + x..row * width + x + scale]
                            .fill(0xFF00_0000 | u32::from(digit - b'0' + 1));
                    }
                }
            }
            assert_eq!(pixels, expected, "values={values:?}, scale={scale}");
        }
    }
}

#[test]
fn legacy_menu_loads_only_song_select_character_and_latches_its_scene_epoch() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = SelectSkin::load(&root).unwrap();
    assert!(skin.menu_character.is_some());
    assert_eq!(skin.menu_character_epoch_ms(), None);
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut pixels, 1280, 720);
    skin.draw(&mut frame, 1.0, &[], 0, 8_000_000.0);
    assert_eq!(skin.menu_character_epoch_ms(), Some(8_000_000.0));
    skin.draw(&mut frame, 1.0, &[], 0, 8_000_022.0);
    assert_eq!(skin.menu_character_epoch_ms(), Some(8_000_000.0));
    assert!(frame.pixels[330 * 1280..610 * 1280]
        .iter()
        .any(|pixel| *pixel != 0));
}
#[test]
fn box_counter_crosses_interval_boundaries_without_refresh_rate_drift() {
    use super::BoxTransition as B;
    assert_eq!(B::value_at(0.0), 200.0);
    assert_eq!(B::value_at(1430.0), 1300.0);
    assert_eq!(B::value_at(1846.0), 1940.0);
    assert_eq!(B::value_at(2834.0), 2700.0);
    assert_eq!(B::value_at(10000.0), 2700.0);
    assert_eq!(B::value_at(1638.0), 1620.0);
}
use super::{
    animated_slot_position, bar_open_progress, genre_index, Frame, SelectSkin, SongBar,
    SongBarKind, SongScroll, CUSTOM_CHARTS_BACKGROUND_COLOR, CUSTOM_CHARTS_BAR_COLOR,
};
use std::path::Path;
use tja_render::Texture;

#[test]
fn song_select_font_sizes_follow_current_opentaiko() {
    if !Path::new("../../app/src/main/assets/skins/akira-nijiiro").is_dir() {
        eprintln!("skip: akira-nijiiro skin is not present");
        return;
    }
    let skin = SelectSkin::load(Path::new("../../app/src/main/assets/skins/akira-nijiiro"))
        .expect("Akira skin");
    assert!((skin.song_title_size - 28.6).abs() < 0.001);
    assert!((skin.box_title_size - 36.4).abs() < 0.001);
    assert!((skin.subtitle_font_size - 16.9).abs() < 0.001);
}

/// akira-nijiiro has no `Fonts` folder; 0.5.3's system `FontName` default
/// must still give the song list a font instead of drawing no text.
#[test]
fn a_skin_without_fonts_still_draws_the_song_list() {
    if !Path::new("../../app/src/main/assets/skins/akira-nijiiro").is_dir() {
        eprintln!("skip: akira-nijiiro skin is not present");
        return;
    }
    let skin = SelectSkin::load(Path::new("../../app/src/main/assets/skins/akira-nijiiro"))
        .expect("Akira skin");
    assert!(
        skin.title_font.is_some(),
        "the song list font must fall back to the system font"
    );
}

#[test]
fn maps_tja_genres_to_open_taiko_backgrounds() {
    assert_eq!(genre_index("Anime"), 1);
    assert_eq!(genre_index("ゲームバラエティ"), 2);
    assert_eq!(genre_index("Namco Original"), 3);
    assert_eq!(genre_index("ボーカロイド"), 7);
    assert_eq!(genre_index("10"), 10);
    assert_eq!(genre_index("unknown"), 0);
}

#[test]
fn bundled_carousel_uses_open_taiko_scroll_interval_and_fades_selection_frame() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    assert_eq!(skin.scroll_duration_ms(), 120.0);
    assert!(!skin.select_skip_fade);
}

#[test]
fn nijiiro_countdown_uses_720p_intervals_for_all_three_digits() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = SelectSkin::load(&root).unwrap();
    // CSkin.cs:6576 SongSelect_Timer_Interval = { 46, 0 } (the skin no longer overrides it).
    assert!((skin.timer_interval.0 - 46.0).abs() < 0.001);
    skin.select_epoch_ms = Some(0.0);
    let mut actual = vec![0; 1280 * 720];
    skin.draw_countdown_timer(&mut Frame::new(&mut actual, 1280, 720), 1.0, 0.0);
    let mut expected = vec![0; 1280 * 720];
    let mut frame = Frame::new(&mut expected, 1280, 720);
    let timer = skin.timer.as_ref().unwrap();
    // draw_countdown_timer's x = position - trunc(interval * offset), with position 1148 and interval 46.
    for (digit, x) in [(0, 1217.0), (0, 1171.0), (1, 1125.0)] {
        timer.blit(&mut frame, digit * 46, 0, 46, 64, x, 57.0, 46.0, 64.0);
    }
    assert_eq!(actual, expected);
}

#[test]
fn bundled_song_title_colors_follow_opentaiko_ac15_genre_palette() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    assert_eq!(
        skin.song_text_colors("ナムコオリジナル"),
        (0xFFFF_FFFF, 0xFF98_0E00)
    );
    assert_eq!(
        skin.song_text_colors("ゲームバラエティ"),
        (0xFFFF_FFFF, 0xFF41_2080)
    );
    assert_eq!(skin.song_text_colors("未分類"), (0xFFFF_FFFF, 0xFF00_0000));
}

#[test]
fn center_bar_open_uses_the_skin_distance_and_opentaiko_counter_curve() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    assert_eq!(skin.bar_center_move, (0.0, 93.0));
    assert!(!skin.shorten_frame_fade);
    assert_eq!(bar_open_progress(0), 0.0);
    assert_eq!(bar_open_progress(200), 0.0);
    assert!((bar_open_progress(230) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
    assert!((bar_open_progress(260) - 1.0).abs() < 0.001);
}

#[test]
fn center_bar_nine_slice_covers_non_divisible_texture_remainders() {
    let skin = SelectSkin::empty();
    let color = 0xFFFF_0000;
    let texture = Texture::solid(7, 5, color);
    let (width, height) = (16, 16);
    let mut pixels = vec![0; width * height];

    skin.draw_bar_center(
        &mut Frame::new(&mut pixels, width, height),
        1.0,
        &texture,
        2.0,
        3.0,
        0.0,
        0.0,
        None,
        false,
        false,
        1.0,
    );

    for y in 3..8 {
        for x in 2..9 {
            assert_eq!(
                pixels[y * width + x],
                color,
                "unpainted pixel at ({x}, {y})"
            );
        }
    }
}

#[test]
fn title_palette_uses_opentaiko_genre_colors_and_defaults_unknown_genres() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    assert_eq!(
        skin.song_text_colors("ナムコオリジナル"),
        (0xFFFF_FFFF, 0xFF98_0E00)
    );
    assert_eq!(
        skin.song_text_colors("ゲームバラエティ"),
        (0xFFFF_FFFF, 0xFF41_2080)
    );
    assert_eq!(skin.song_text_colors("未分類"), (0xFFFF_FFFF, 0xFF00_0000));
}

#[test]
fn carousel_rows_follow_open_taiko_easing_and_hide_the_entering_edge() {
    let xs = [0.0, 10.0, 20.0, 30.0, 40.0];
    let ys = [0.0, 15.0, 30.0, 45.0, 60.0];
    let transition = |direction, progress| SongScroll {
        direction,
        progress,
    };

    assert_eq!(
        animated_slot_position(2, transition(1, 0.0), &xs, &ys),
        Some((30.0, 45.0)),
        "the next entry begins one slot beyond its destination"
    );
    let halfway =
        animated_slot_position(2, transition(1, std::f32::consts::FRAC_1_SQRT_2), &xs, &ys)
            .expect("visible row");
    assert!((halfway.0 - 22.928932).abs() < 0.001);
    assert!((halfway.1 - 34.3934).abs() < 0.001);
    assert_eq!(
        animated_slot_position(2, transition(-1, 0.0), &xs, &ys),
        Some((10.0, 15.0))
    );
    assert_eq!(
        animated_slot_position(4, transition(1, 0.5), &xs, &ys),
        None
    );
    assert_eq!(
        animated_slot_position(4, transition(1, 1.0), &xs, &ys),
        Some((40.0, 60.0))
    );
}

#[test]
fn selected_frame_draws_over_the_bar_and_is_hidden_while_scrolling() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    skin.nameplate_skin = None;
    skin.bar_center_move = (0.0, 0.0);
    skin.background = Texture::solid(320, 180, 0xFF00_0000);
    for background in &mut skin.genre_backgrounds {
        *background = None;
    }
    skin.genre_background_load_attempted.fill(true);
    skin.song_panel = None;
    skin.header = None;
    skin.selection_hud = super::SelectionHud::empty();
    skin.frame_score = None;
    skin.level_number = None;
    skin.bar_genres = vec![Texture::solid(2, 2, 0xFF00_00FF)];
    skin.bar_genre_overlay = None;
    skin.bar_size = (100.0, 100.0);
    skin.slot_x = vec![20.0, 110.0, 200.0];
    skin.slot_y = vec![20.0; 3];
    skin.bar_select = Some(Texture::solid(2, 2, 0xFFFF_0000));
    skin.select_pos = (110.0, 20.0);
    skin.select_size = Some((100.0, 100.0));

    let song = || SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: String::new(),
        subtitle: String::new(),
        genre: 0,
        level: 1,
        course: "NORMAL".into(),
        course_index: 1,
        levels: [-1, 1, -1, -1, -1],
        bpms: [120; 3],
        maker: String::new(),
        background_type: 0,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let songs = [song(), song(), song()];
    let mut stable = vec![0; 320 * 180];
    skin.draw(
        &mut Frame::new(&mut stable, 320, 180),
        1.0,
        &songs,
        1,
        1_000.0,
    );
    assert_eq!(stable[25 * 320 + 115], 0xFFFF_0000);

    let mut moving = vec![0; 320 * 180];
    skin.draw_scrolling(
        &mut Frame::new(&mut moving, 320, 180),
        1.0,
        &songs,
        1,
        1_000.0,
        Some(SongScroll {
            direction: 1,
            progress: 0.0,
        }),
    );
    assert_eq!(moving[25 * 320 + 115], 0xFF00_00FF);
}

#[test]
fn bar_flash_alphas_follow_the_opentaiko_counter_branches() {
    use super::BarFlash;
    // Top half: full until 700, one 100-tick fade, dark afterwards.
    assert_eq!(BarFlash::frame_alphas(0), (1.0, 0.0));
    assert_eq!(BarFlash::frame_alphas(700), (1.0, 1.0));
    assert_eq!(BarFlash::frame_alphas(750).0, 0.5);
    assert_eq!(BarFlash::frame_alphas(800), (0.0, 0.0));
    assert_eq!(BarFlash::frame_alphas(1_500), (0.0, 0.0));
    assert_eq!(BarFlash::frame_alphas(2_699), (0.0, 0.0));
    // Bottom half: eight 100-tick ramps alternating up and down.
    assert_eq!(BarFlash::frame_alphas(100), (1.0, 1.0));
    assert_eq!(BarFlash::frame_alphas(200), (1.0, 0.0));
    assert_eq!(BarFlash::frame_alphas(300), (1.0, 1.0));
    assert_eq!(BarFlash::frame_alphas(400), (1.0, 0.0));
    assert_eq!(BarFlash::frame_alphas(500), (1.0, 1.0));
    assert_eq!(BarFlash::frame_alphas(600), (1.0, 0.0));
    assert_eq!(BarFlash::frame_alphas(50).1, 0.5);
    assert_eq!(BarFlash::frame_alphas(150).1, 0.5);
    assert_eq!(BarFlash::frame_alphas(250).1, 0.5);
}

#[test]
fn score_frame_breathing_matches_the_opentaiko_6000_tick_loop() {
    assert_eq!(super::score_frame_breathing(0), 0.0);
    assert_eq!(super::score_frame_breathing(2_744), 0.0);
    assert_eq!(super::score_frame_breathing(2_745), 0.0);
    assert!((super::score_frame_breathing(2_872) - 127.0 / 255.0).abs() < 0.01);
    assert_eq!(super::score_frame_breathing(3_000), 1.0);
    assert_eq!(super::score_frame_breathing(5_745), 1.0);
    assert!((super::score_frame_breathing(5_872) - 128.0 / 255.0).abs() < 0.01);
    assert_eq!(
        super::score_frame_breathing(6_000),
        0.0,
        "TickLoop wraps to 0"
    );
    assert_eq!(
        super::score_frame_breathing(9_000),
        1.0,
        "counter keeps looping"
    );
}

#[test]
fn bar_select_flashes_both_halves_during_ctbarflash() {
    let mut skin = SelectSkin::empty();
    skin.bar_center_move = (0.0, 0.0);
    skin.background = Texture::solid(320, 180, 0xFF00_0000);
    skin.slot_x = vec![20.0, 110.0, 200.0];
    skin.slot_y = vec![20.0; 3];
    skin.bar_size = (100.0, 100.0);
    skin.bar_genres = vec![Texture::solid(2, 2, 0xFF00_00FF)];
    // Bar_Select.png: upper half red (normal frame), lower half blue (flash).
    // Both halves are drawn into one half-height rect, so a 100x100 sheet
    // keeps the 1:1 sampling the source art has.
    let mut sheet = vec![0u32; 100 * 100];
    sheet[..100 * 50].fill(0xFFFF_0000);
    sheet[100 * 50..].fill(0xFF00_00FF);
    skin.bar_select = Some(Texture::from_argb(100, 100, sheet));
    skin.select_pos = (110.0, 20.0);
    skin.select_size = None;
    let song = SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: String::new(),
        subtitle: String::new(),
        genre: 0,
        level: 1,
        course: "NORMAL".into(),
        course_index: 1,
        levels: [-1, 1, -1, -1, -1],
        bpms: [120; 3],
        maker: String::new(),
        background_type: 0,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let songs = [song.clone(), song.clone(), song];
    let mut render = |flash: Option<super::BarFlash>| {
        let mut pixels = vec![0; 320 * 180];
        let mut frame = Frame::new(&mut pixels, 320, 180);
        skin.draw_animated(
            &mut frame,
            1.0,
            &songs,
            1,
            1_000.0,
            super::SelectAnimation {
                bar_flash: flash,
                ..Default::default()
            },
        );
        pixels
    };
    // Sample clear of the neighbouring carousel bars (x 20..120, 200..300).
    let sample = |pixels: &[u32]| pixels[25 * 320 + 150];
    let settled = render(None);
    assert_eq!(sample(&settled), 0xFFFF_0000, "red frame when idle");
    assert_eq!(
        sample(&render(Some(super::BarFlash { counter: 0 }))),
        0xFFFF_0000
    );
    assert_eq!(
        sample(&render(Some(super::BarFlash { counter: 100 }))),
        0xFF00_00FF,
        "the flash frame fully replaces the selection frame at the first peak"
    );
    assert_eq!(
        sample(&render(Some(super::BarFlash { counter: 800 }))),
        0xFF00_0000,
        "both halves are dark once the blink finishes"
    );
    assert_eq!(
        sample(&render(Some(super::BarFlash { counter: 50 }))),
        0xFF7F_0080,
        "the half-opacity flash blends with the 8-bit destination and source-alpha factors"
    );
}

#[test]
fn genre_background_clock_keeps_advancing_after_song_selection() {
    let mut skin = SelectSkin::empty();

    assert_eq!(skin.background_elapsed_ms(1_000.0), 0.0);
    assert_eq!(skin.background_elapsed_ms(1_300.0), 300.0);
    assert_eq!(skin.background_elapsed_ms(1_800.0), 800.0);
    assert_eq!(skin.background_elapsed_ms(2_000.0), 1_000.0);
    assert_eq!(skin.background_elapsed_ms(3_125.0), 2_125.0);
}

#[test]
fn difficulty_in_fades_song_actors_but_keeps_header_and_backdrop() {
    let mut skin = SelectSkin::empty();
    skin.background = Texture::solid(12, 8, 0xFF0000FF);
    skin.header = Some(Texture::from_argb(
        12,
        8,
        (0..96)
            .map(|i| if i == 95 { 0xFF00FF00 } else { 0 })
            .collect(),
    ));
    skin.slot_x = vec![0.0, 4.0, 8.0];
    skin.slot_y = vec![2.0; 3];
    skin.bar_size = (1.0, 1.0);
    skin.bar_center_move = (0.0, 0.0);
    skin.bar_genres = vec![Texture::solid(1, 1, 0xFFFF0000)];
    skin.bar_select = Some(Texture::solid(1, 2, 0xFFFFFFFF));
    skin.select_pos = (11.0, 6.0);
    let songs = [SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: String::new(),
        subtitle: String::new(),
        genre: 0,
        level: 1,
        course: "NORMAL".into(),
        course_index: 1,
        levels: [-1; 5],
        bpms: [120; 3],
        maker: String::new(),
        background_type: 0,
        background_color: 0xFFFFFFFF,
        bar_color: 0xFFFFFFFF,
        text_colors: (0xFFFFFFFF, 0xFF000000),
        clears: [0; 5],
        ranks: [0; 5],
    }];
    for counter in [999.0, 1000.0, 1127.0, 1255.0, 3200.0] {
        let alpha = super::difficulty_content_opacity(counter);
        let mut pixels = [0; 96];
        skin.draw_animated(
            &mut Frame::new(&mut pixels, 12, 8),
            1.0,
            &songs,
            0,
            8400.0 + counter,
            super::SelectAnimation {
                difficulty_counter: Some(counter),
                ..Default::default()
            },
        );
        assert_eq!(
            pixels[24],
            tja_render::blend_colors(0xFF0000FF, 255, 0, 0, alpha)
        );
        assert_eq!(
            pixels[95], 0xFF00FF00,
            "header must not fade with song bars"
        );
        assert_eq!(
            pixels[0], 0xFF0000FF,
            "background is outside the fade scope"
        );
        assert_eq!(
            pixels[83], 0xFF0000FF,
            "selected frame must not reappear after flash ends"
        );
    }
}

#[test]
fn center_bar_overlay_does_not_repaint_the_nine_slice_seam() {
    let mut skin = SelectSkin::empty();
    // Opaque base: a doubled base tile just paints the same colour twice.
    let base = Texture::from_argb(632, 92, vec![0xFF20_60A0; 632 * 92]);
    // Bar_Genre_Overlay.png is a white band with alpha 140, inset by 52px.
    let mut overlay = vec![0u32; 632 * 92];
    for y in 26..78 {
        for x in 52..580 {
            overlay[y * 632 + x] = 0x8CFF_FFFF;
        }
    }
    skin.bar_genre_overlay = Some(Texture::from_argb(632, 92, overlay));

    // Three render scales, including a fractional one like the 1280x720
    // Android stage (2/3) and a larger stage, so the whole-pixel tile
    // rounding is exercised where fractional edges meet.
    for (frame_w, frame_h, gs, x, y, move_y) in [
        (1280usize, 720usize, 1.0f32, 324.0f32, 200.0f32, 62.0f32),
        (1280, 720, 2.0 / 3.0, 486.0, 300.0, 93.0),
        (1920, 1080, 1.5, 486.0, 300.0, 93.0),
    ] {
        let mut pixels = vec![0xFF00_0000u32; frame_w * frame_h];
        skin.draw_bar_center(
            &mut Frame::new(&mut pixels, frame_w, frame_h),
            gs,
            &base,
            x,
            y,
            0.0,
            move_y,
            None,
            true,
            true,
            1.0,
        );

        // The overlay's middle row fills the band below and its content
        // spans the inset band across. Nothing else is drawn there, so
        // every pixel must be the same single composite. A seam written
        // by two tiles would blend the 140-alpha white twice and stand
        // out.
        let tile_h = 92.0 / 3.0;
        let top = ((y + tile_h) * gs).ceil() as usize + 2;
        // The bottom overlay slice is shifted down by move_y and starts
        // inside the middle band on purpose; stop before that overlap.
        let bottom = ((y + 2.0 * tile_h + move_y) * gs).floor() as usize - 2;
        let left = ((x + 52.0) * gs).ceil() as usize + 2;
        let right = ((x + 580.0) * gs).floor() as usize - 2;
        let expectation = pixels[((top + bottom) / 2) * frame_w + (left + right) / 2];
        let row = (top + bottom) / 2;
        for col in left..right {
            assert_eq!(
                pixels[row * frame_w + col],
                expectation,
                "scale {gs}: column {col} double-composited the overlay seam"
            );
        }
        let col = (left + right) / 2;
        for row in top..bottom {
            assert_eq!(
                pixels[row * frame_w + col],
                expectation,
                "scale {gs}: row {row} double-composited the overlay seam"
            );
        }
    }
}

#[test]
fn genre_backdrops_load_only_current_and_transition_categories() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    assert!(skin.genre_backgrounds.iter().all(Option::is_none));
    let song = |genre| SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: String::new(),
        subtitle: String::new(),
        genre,
        level: 1,
        course: "NORMAL".into(),
        course_index: 1,
        levels: [-1, 1, -1, -1, -1],
        bpms: [120; 3],
        maker: String::new(),
        background_type: genre,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let songs = [song(1), song(5)];
    let mut pixels = vec![0; 320 * 180];
    let mut draw = |skin: &mut SelectSkin, cursor: usize, now_ms: f64| {
        // The genre backdrop decodes on a loader thread; keep polling
        // (bounded) so the test does not depend on decode latency.
        for wait in 0..200 {
            {
                let mut frame = Frame::new(&mut pixels, 320, 180);
                skin.draw(&mut frame, 1.0 / 6.0, &songs, cursor, now_ms);
            }
            let settled = match cursor {
                0 => skin.genre_backgrounds[1].is_some(),
                _ if now_ms < 1_500.0 => {
                    skin.genre_backgrounds[1].is_some() && skin.genre_backgrounds[5].is_some()
                }
                _ => skin.genre_backgrounds[1].is_none(),
            };
            if settled || wait == 199 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    draw(&mut skin, 0, 1_000.0);
    assert!(skin.genre_backgrounds[1].is_some());
    assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 1);

    draw(&mut skin, 1, 1_100.0);
    assert!(skin.genre_backgrounds[1].is_some());
    assert!(skin.genre_backgrounds[5].is_some());
    assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 2);

    draw(&mut skin, 1, 1_700.0);
    assert!(skin.genre_backgrounds[1].is_none());
    assert!(skin.genre_backgrounds[5].is_some());
    assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 1);
}

fn draw_select_title(title: &str) -> Option<(Vec<u32>, usize, f32)> {
    let skin_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !skin_dir.is_dir() {
        return None;
    }
    let mut skin = SelectSkin::load(&skin_dir).expect("bundled OpenTaiko select skin");
    assert!(
        skin.title_font.is_some(),
        "bundled Japanese title font loads"
    );
    skin.nameplate_skin = None;

    let width = 720;
    let height = 405;
    let scale = width as f32 / 1920.0;
    let center = skin.slot_y.len() / 2;
    let anchor_y =
        (skin.slot_y[center] + skin.title_offset.1 - skin.bar_center_move.1 / 1.1) * scale;
    let mut pixels = vec![0; width * height];
    let make_song = |title: &str| SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: title.to_string(),
        subtitle: String::new(),
        genre: 4,
        level: 10,
        course: "ONI".to_string(),
        course_index: 3,
        levels: [-1, -1, -1, 10, -1],
        bpms: [280; 3],
        maker: String::new(),
        background_type: 4,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let mut songs = vec![make_song(""); skin.slot_y.len()];
    songs[center] = make_song(title);
    {
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw(&mut frame, scale, &songs, center, 10_000.0);
    }
    Some((pixels, width, anchor_y))
}

#[test]
fn japanese_song_title_is_visible_and_centered_on_opentaiko_bar_offset() {
    let Some((with_title, width, anchor_y)) = draw_select_title("まださいたま2000") else {
        eprintln!("skip: open-taiko skin is not present");
        return;
    };
    let Some((without_title, _, _)) = draw_select_title("") else {
        eprintln!("skip: open-taiko skin is not present");
        return;
    };
    let changed_pixels: Vec<_> = with_title
        .iter()
        .zip(&without_title)
        .enumerate()
        .filter_map(|(index, (with, without))| (with != without).then_some(index))
        .collect();

    assert!(
        !changed_pixels.is_empty(),
        "Japanese chart title must render"
    );
    let min_y = changed_pixels
        .iter()
        .map(|index| index / width)
        .min()
        .unwrap();
    let max_y = changed_pixels
        .iter()
        .map(|index| index / width)
        .max()
        .unwrap();
    let rendered_center_y = (min_y + max_y) as f32 / 2.0;
    assert!(
        (rendered_center_y - anchor_y).abs() <= 4.0,
        "OpenTaiko title offset is a vertical center anchor: rendered center={rendered_center_y}, anchor={anchor_y}"
    );
}

#[test]
fn short_song_list_wraps_neighbor_bars_like_open_taiko() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut single_skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    let mut repeated_skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    single_skin.nameplate_skin = None;
    repeated_skin.nameplate_skin = None;
    let song = SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: "まださいたま2000".to_string(),
        subtitle: String::new(),
        genre: 4,
        level: 10,
        course: "ONI".to_string(),
        course_index: 3,
        levels: [-1, -1, -1, 10, -1],
        bpms: [280; 3],
        maker: String::new(),
        background_type: 4,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let width = 720;
    let height = 405;
    let scale = width as f32 / 1920.0;
    let center = single_skin.slot_y.len() / 2;
    let repeated = vec![song.clone(); single_skin.slot_y.len()];
    let mut single_pixels = vec![0; width * height];
    let mut repeated_pixels = vec![0; width * height];
    {
        let mut frame = Frame::new(&mut single_pixels, width, height);
        single_skin.draw(&mut frame, scale, &[song], 0, 10_000.0);
    }
    {
        let mut frame = Frame::new(&mut repeated_pixels, width, height);
        repeated_skin.draw(&mut frame, scale, &repeated, center, 10_000.0);
    }
    assert_eq!(
        single_pixels, repeated_pixels,
        "OpenTaiko wraps side bars when the current song list is shorter than the visible slots"
    );
}

#[test]
fn random_rows_use_the_random_skin_bar_instead_of_a_genre_bar() {
    let mut skin = SelectSkin::empty();
    skin.bar_center_move = (0.0, 0.0);
    skin.slot_x = vec![2.0];
    skin.slot_y = vec![2.0];
    skin.bar_size = (6.0, 6.0);
    skin.bar_genres = vec![Texture::solid(6, 6, 0xFF00_FF00)];
    skin.bar_random = Some(Texture::solid(6, 6, 0xFFFF_0000));
    let song = SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Random,
        title: "Random Song".into(),
        subtitle: String::new(),
        genre: 0,
        level: 0,
        course: String::new(),
        course_index: 0,
        levels: [-1; 5],
        bpms: [0; 3],
        maker: String::new(),
        background_type: 0,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF00_0000),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let (width, height) = (12, 12);
    let mut pixels = vec![0; width * height];
    {
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw(&mut frame, 1.0, &[song], 0, 0.0);
    }
    assert_eq!(pixels[4 * width + 4], 0xFFFF_0000);
}

#[test]
fn single_player_coin_slot_does_not_draw_the_two_player_half() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = SelectSkin::empty();
    skin.slot_x = vec![0.0];
    skin.slot_y = vec![0.0];
    skin.selection_hud.set_coin_slot(Some(
        super::texture::from_file(&dir.join("Graphics/3_SongSelect/Coin_Slot.png"))
            .expect("bundled Coin_Slot.png"),
    ));
    let (width, height) = (1920, 1080);
    let background = 0xFF10_1010;
    skin.background = Texture::solid(4, 4, background);
    let mut pixels = vec![0; width * height];
    {
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw(&mut frame, 1.0, &[], 0, 0.0);
    }
    assert_ne!(
        pixels[530 * width + 100],
        background,
        "1P coin slot remains visible"
    );
    assert_eq!(
        pixels[530 * width + 1800],
        background,
        "2P coin slot stays hidden"
    );
}

#[test]
fn score_table_keeps_authored_size_and_scale_in_a_larger_frame() {
    let mut hud = super::SelectionHud::empty();
    hud.tables = (0..6)
        .map(|_| Some(Texture::solid(4, 3, 0xFFFF_0000)))
        .collect();
    hud.table_load_attempted = vec![true; 6];
    hud.table_pos = (2.0, 1.0);
    let mut pixels = vec![0; 20 * 12];
    hud.draw(&mut Frame::new(&mut pixels, 20, 12), 2.0, 1, None);
    for y in 0..12 {
        for x in 0..20 {
            assert_eq!(
                pixels[y * 20 + x],
                if (4..12).contains(&x) && (2..8).contains(&y) {
                    0xFFFF_0000
                } else {
                    0
                },
                "({x}, {y})"
            );
        }
    }
}

#[test]
fn score_board_maps_distinct_rank_crown_medal_and_score_digits_to_each_slot() {
    let mut hud = super::SelectionHud::empty();
    hud.board_number = Some(Texture::from_argb(
        10,
        1,
        (0..10).map(|digit| 0xFF00_0000 | (digit + 1)).collect(),
    ));
    hud.board_number_positions = (0..13)
        .map(|slot| (20.0 + slot as f32 * 30.0, 2.0))
        .collect();
    hud.board_number_interval = (2.0, 0.0);
    hud.stats = super::SelectionHudStats {
        score_rank_counts: [1, 2, 3, 10, 12, 23, 101],
        crown_counts: [0, 4, 15, 206],
        medals: 7890,
    };
    let mut pixels = vec![0; 420 * 5];
    hud.draw(
        &mut Frame::new(&mut pixels, 420, 5),
        1.0,
        1,
        Some((3, 1_234_567)),
    );
    let values = [1, 2, 3, 10, 12, 23, 101, 0, 4, 15, 206, 7890, 1_234_567];
    let mut expected = vec![0; pixels.len()];
    for (slot, value) in values.iter().enumerate() {
        let digits = value.to_string();
        for (index, digit) in digits.bytes().rev().enumerate() {
            let x = 20 + slot * 30 + digits.len() - index * 2;
            expected[2 * 420 + x] = 0xFF00_0000 | u32::from(digit - b'0' + 1);
        }
    }
    assert_eq!(pixels, expected);
}

#[test]
fn score_pad_selection_matches_current_and_legacy_board_formats() {
    let mut skin = SelectSkin::empty();
    assert_eq!(skin.hud_table_index(None), 1);
    for course in 0..6 {
        assert_eq!(skin.hud_table_index(Some(course)), course);
    }
    skin.legacy_crown_sheet = true;
    assert_eq!(skin.hud_table_index(None), 5);
    for course in 0..5 {
        assert_eq!(skin.hud_table_index(Some(course)), 5);
    }
    let mut hud = super::SelectionHud::empty();
    hud.tables = (0..6)
        .map(|table| Some(Texture::solid(1, 1, 0xFF00_0000 | table)))
        .collect();
    hud.table_load_attempted = vec![true; 6];
    let mut pixels = [0];
    hud.draw(&mut Frame::new(&mut pixels, 1, 1), 1.0, 1, None);
    assert_eq!(pixels[0], 0xFF00_0001, "current Normal table");
    hud.legacy_board = true;
    hud.draw(&mut Frame::new(&mut pixels, 1, 1), 1.0, 1, None);
    assert_eq!(
        pixels[0], 0xFF00_0005,
        "legacy Oni/Ura table matches its counts"
    );
}

#[test]
fn select_and_difficulty_hud_draw_open_taiko_profile_numbers_at_configured_slots() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let config = crate::config::SkinConfig::load(&dir).expect("bundled skin config");
    let mut hud = super::SelectionHud::load(&dir, &config);
    assert_eq!(hud.board_number_positions.len(), 13);
    assert_eq!(hud.board_number_positions[11], (111.0, 529.0));
    assert_eq!(hud.board_number_positions[12], (171.0, 622.0));
    assert!(!hud.table_load_attempted[1]);
    assert!(!hud.table_load_attempted[0]);

    let (width, height) = (1920, 1080);
    let mut pixels = vec![0xFF10_1010; width * height];
    {
        let mut frame = Frame::new(&mut pixels, width, height);
        hud.draw(&mut frame, 1.0, 1, Some((1, 0)));
    }

    assert!(hud.tables[1].is_some(), "default-course table is loaded");
    assert!(hud.table_load_attempted[1]);
    assert!(
        !hud.table_load_attempted[0],
        "other course tables stay lazy"
    );
    let mut without_numbers = vec![0xFF10_1010; width * height];
    let digits = hud.board_number.take();
    {
        let mut frame = Frame::new(&mut without_numbers, width, height);
        hud.draw(&mut frame, 1.0, 1, Some((1, 0)));
    }
    hud.board_number = digits;
    let digit_width = hud.board_number.as_ref().unwrap().width / 10;
    let digit_height = hud.board_number.as_ref().unwrap().height;
    for slot in [0, 11, 12] {
        let (x, y) = hud.board_number_positions[slot];
        let (x, y) = (x as usize, y as usize);
        assert!(
            (0..digit_height).any(|dy| {
                (0..digit_width).any(|dx| {
                    pixels[(y + dy) * width + x + dx] != without_numbers[(y + dy) * width + x + dx]
                })
            }),
            "zero rendered at board slot {slot}"
        );
    }
}

#[test]
fn only_the_selected_song_bar_draws_its_subtitle() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
    skin.nameplate_skin = None;
    skin.genre_background_loader = None;
    skin.genre_background_load_attempted.fill(true);
    let song = |title: &str, subtitle: &str| SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: title.into(),
        subtitle: subtitle.into(),
        genre: 4,
        level: 10,
        course: "ONI".into(),
        course_index: 3,
        levels: [-1, -1, -1, 10, -1],
        bpms: [280; 3],
        maker: String::new(),
        background_type: 4,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears: [0; 5],
        ranks: [0; 5],
    };
    let width = 720;
    let height = 405;
    let scale = width as f32 / 1920.0;
    let render = |skin: &mut SelectSkin, songs: &[SongBar]| {
        let mut pixels = vec![0; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw(&mut frame, scale, songs, 1, 10_000.0);
        pixels
    };
    let base = [song("left", ""), song("center", ""), song("right", "")];
    let baseline = render(&mut skin, &base);
    let side_subtitle = [
        song("left", "SIDE SUBTITLE"),
        base[1].clone(),
        base[2].clone(),
    ];
    assert_eq!(baseline, render(&mut skin, &side_subtitle));
    let selected_subtitle = [
        base[0].clone(),
        song("center", "CENTER SUBTITLE"),
        base[2].clone(),
    ];
    assert_ne!(baseline, render(&mut skin, &selected_subtitle));
}

#[test]
fn crown_cells_follow_the_opentaiko_table_values() {
    use super::{best_table_course, center_crown_scale, crown_cell, score_rank_cell};
    // displayRegularCrowns L2864-2869 picks the highest course recorded.
    assert_eq!(best_table_course(&[0, 2, 4, 0, 0]), Some(2));
    assert_eq!(best_table_course(&[1, 0, 0, 3, 0]), Some(3));
    assert_eq!(best_table_course(&[0; 5]), None);
    // Crown column = ClearStatuses[best] - 1 of 4 (L2875).
    assert_eq!(crown_cell(1), 0, "assisted clear");
    assert_eq!(crown_cell(2), 1, "clear");
    assert_eq!(crown_cell(3), 2, "full combo");
    assert_eq!(crown_cell(4), 3, "all perfect");
    // Score rank row = ScoreRanks[best] - 1 of 7 (L2880-2882).
    assert_eq!(score_rank_cell(1), 0, "500k tier");
    assert_eq!(score_rank_cell(7), 6, "1M tier");
    // L1458: centre scale 0.8f + BarAnimeCount / 620f.
    assert_eq!(center_crown_scale(0.0), 0.8);
    assert!((center_crown_scale(1.0) - 0.8 - 1.0 / 620.0).abs() < 1e-6);
}

#[test]
fn legacy_song_bar_marks_follow_v051_oni_ura_rules() {
    use super::regular_mark_course;
    assert_eq!(regular_mark_course(&[4, 4, 4, 0, 0], true, true), None);
    assert_eq!(regular_mark_course(&[7, 7, 7, 0, 0], true, false), None);
    assert_eq!(
        regular_mark_course(&[0, 0, 0, 4, 1], true, true),
        Some(3),
        "failed Ura must not suppress Oni crown"
    );
    assert_eq!(regular_mark_course(&[0, 0, 0, 4, 2], true, true), Some(4));
    assert_eq!(regular_mark_course(&[0, 0, 0, 7, 1], true, false), Some(4));
    assert!((super::center_crown_scale(62.0) - 0.9).abs() < 1e-6);
    assert_eq!(regular_mark_course(&[4, 4, 4, 0, 0], false, true), Some(2));
}

#[test]
fn cell_span_snaps_fractional_sheet_rows_without_drift() {
    // ScoreRank.png is 299px over 7 rows (42.71px cells).
    assert_eq!(super::cell_span(0.0, 299.0 / 7.0, 299), (0, 43));
    assert_eq!(
        super::cell_span(6.0 * 299.0 / 7.0, 299.0 / 7.0, 299),
        (256, 43)
    );
    // Out-of-range table values collapse to empty spans inside the sheet.
    assert_eq!(super::cell_span(9.0 * 40.0, 40.0, 299), (299, 0));
    assert_eq!(super::cell_span(-2.0 * 40.0, 40.0, 299), (0, 0));
}

#[test]
fn pocket_simple_has_required_song_bar_record_and_course_sheets() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let skin = SelectSkin::load(&dir).expect("Pocket Simple select skin");
    assert!(
        skin.song_select_crown.is_some(),
        "SongSelect_Crown.png is required: its absence also hides score ranks"
    );
    assert!(
        skin.song_select_score_rank.is_some(),
        "ScoreRank.png is required"
    );
    assert!(
        skin.frame_score.is_some(),
        "Frame_Score.png is required for course cards"
    );
    assert!(
        skin.level_number.is_some(),
        "Level_Number.png is required for course levels"
    );
}

#[test]
fn bundled_nijiiro_skin_reads_the_regular_crown_offsets() {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = SelectSkin::load(&dir).expect("bundled Nijiiro select skin");
    // bundled SkinConfig.ini SongSelect_RegularCrowns_*.
    assert_eq!(skin.regular_crowns_offset, (30.0, 30.0));
    assert_eq!(skin.crown_mark_offset, (0.0, 0.0));
    assert_eq!(skin.rank_mark_offset, (0.0, 30.0));
    assert!(skin.song_select_crown.is_some());
    assert!(skin.song_select_score_rank.is_some());

    // The SimpleStyle port keeps its 1080p values in SongSelectConfig.ini
    // (SongSelect_RegularCrowns_Offset_X=45,903) and ships the same sheets.
    let simple = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    let skin = SelectSkin::load(&simple).expect("bundled SimpleStyle select skin");
    assert_eq!(skin.regular_crowns_offset, (45.0, 45.0));
    assert_eq!(skin.crown_mark_offset, (0.0, 0.0));
    assert_eq!(
        skin.rank_mark_offset,
        (0.0, 45.0),
        "1080p-scaled rank offset"
    );
    assert!(skin.song_select_crown.is_some());
    assert!(skin.song_select_score_rank.is_some());
}

#[test]
fn bundled_rank_marks_match_every_sheet_row_and_hide_unranked_records() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins");
    for name in ["jpn-nijiiro", "pocket-simple"] {
        if !root.join(name).is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let mut skin = SelectSkin::load(&root.join(name)).unwrap();
        // Isolate the rank artwork from the separate course symbol.
        skin.dan_difficulty_symbol = None;
        let mut song = SongBar {
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 5,
            course: "ONI".into(),
            course_index: 3,
            levels: [-1, -1, -1, 5, -1],
            bpms: [120; 3],
            maker: String::new(),
            background_type: 0,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let rank = skin.song_select_score_rank.as_ref().unwrap();
        let row_height = rank.height as f32 / 7.0;
        for scale in [1.0, 0.75] {
            for table_value in 0..=7 {
                song.ranks[3] = table_value;
                let mut actual = vec![0xFF12_3456; 640 * 360];
                let mut expected = actual.clone();
                skin.draw_regular_crowns(
                    &mut Frame::new(&mut actual, 640, 360),
                    scale,
                    &song,
                    300.0,
                    180.0,
                    0.8,
                    0.0,
                );
                if table_value > 0 {
                    // Independent row index; do not use score_rank_cell.
                    let start = ((table_value - 1) as f32 * row_height).round() as usize;
                    let end = (table_value as f32 * row_height).round() as usize;
                    let width = rank.width as f32 * 0.8 * scale;
                    let height = row_height * 0.8 * scale;
                    rank.blit(
                        &mut Frame::new(&mut expected, 640, 360),
                        0,
                        start,
                        rank.width,
                        end - start,
                        (300.0 + skin.rank_mark_offset.0) * scale - width / 2.0,
                        (180.0 + skin.rank_mark_offset.1) * scale - height / 2.0,
                        width,
                        height,
                    );
                    assert!(expected.iter().any(|pixel| *pixel != 0xFF12_3456));
                }
                assert!(
                    actual == expected,
                    "{name}: table rank {table_value}, render scale {scale}"
                );
            }
        }
    }
}

#[test]
fn regular_crowns_draw_best_crown_and_rank_marks_on_the_bars() {
    let mut skin = SelectSkin::empty();
    skin.bar_center_move = (0.0, 0.0);
    skin.background = Texture::solid(320, 180, 0xFF00_0000);
    for background in &mut skin.genre_backgrounds {
        *background = None;
    }
    skin.genre_background_load_attempted.fill(true);
    skin.song_panel = None;
    skin.header = None;
    skin.selection_hud = super::SelectionHud::empty();
    skin.frame_score = None;
    skin.level_number = None;
    skin.bar_genres = vec![Texture::solid(2, 2, 0xFF00_00FF)];
    skin.bar_genre_overlay = None;
    skin.bar_select = None;
    skin.bar_size = (100.0, 100.0);
    skin.slot_x = vec![20.0, 110.0, 200.0];
    skin.slot_y = vec![20.0; 3];
    // Four crown columns, seven rank rows of solid distinct pixels.
    skin.song_select_crown = Some(Texture::from_argb(8, 2, vec![0xFF00_FF00; 16]));
    skin.song_select_score_rank = Some(Texture::from_argb(4, 14, vec![0xFF00_FFFF; 56]));

    let song = |clears: [i32; 5], ranks: [i32; 5]| SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Song,
        title: String::new(),
        subtitle: String::new(),
        genre: 0,
        level: 1,
        course: "NORMAL".into(),
        course_index: 1,
        levels: [-1, 1, -1, -1, -1],
        bpms: [120; 3],
        maker: String::new(),
        background_type: 0,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF20_2020),
        clears,
        ranks,
    };
    let (width, height) = (320usize, 180usize);
    let mut render = |songs: &[SongBar]| {
        let mut pixels = vec![0; width * height];
        skin.draw(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            songs,
            1,
            1_000.0,
        );
        pixels
    };

    // Side slot 0: mark anchor = bar (20, 20) + RegularCrowns (30, 30).
    // Crown cell 3 (all perfect) centred at (50, 50), 0.8 scale. The
    // settled centre bar (slot 1 at x=110) uses the BarAnimeCount==1
    // scale from L1458.
    let (perfect, rainbow) = ([0, 0, 0, 0, 4], [0, 0, 0, 0, 7]);
    let cleared = [
        song(perfect, rainbow),
        song(perfect, rainbow),
        song(perfect, rainbow),
    ];
    let pixels = render(&cleared);
    assert_eq!(pixels[50 * width + 49], 0xFF00_FF00, "side bar crown");
    // Rank mark rides ScoreRank_Offset[1] = (0, 30): centred at (50, 80).
    assert_eq!(pixels[80 * width + 48], 0xFF00_FFFF, "side bar score rank");
    assert_eq!(pixels[50 * width + 140], 0xFF00_FF00, "centre bar crown");

    // A song without records draws no marks (L2871/L2878 best >= 0).
    let unplayed = [
        song([0; 5], [0; 5]),
        song([0; 5], [0; 5]),
        song([0; 5], [0; 5]),
    ];
    let pixels = render(&unplayed);
    assert_ne!(pixels[50 * width + 49], 0xFF00_FF00);
    assert_ne!(pixels[80 * width + 48], 0xFF00_FFFF);

    skin.legacy_crown_sheet = true;
    skin.song_select_crown = Some(Texture::solid(45, 3, 0xFF00_FF00));
    skin.dan_difficulty_symbol = Some(Texture::solid(10, 2, 0xFFFF_00FF));
    let mut pixels = vec![0; width * height];
    skin.draw_regular_crowns(
        &mut Frame::new(&mut pixels, width, height),
        1.0,
        &cleared[1],
        100.0,
        50.0,
        0.9,
        2.0,
    );
    assert_eq!(pixels[50 * width + 100], 0xFF00_FF00, "legacy crown");
    assert_eq!(
        pixels[82 * width + 100],
        0xFF00_FFFF,
        "legacy rank's independent motion"
    );
    assert!(
        !pixels.contains(&0xFFFF_00FF),
        "v0.5.1 bars must not draw separate difficulty symbols"
    );
}
