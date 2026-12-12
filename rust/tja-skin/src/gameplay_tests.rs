#[test]
fn hit_explosion_pack_two_rows_and_legacy_four_rows_cover_full_cells() {
    let root = std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = super::GameSkin::load(root).unwrap();
    skin.hit_explosion_pos = (0.0, 0.0);
    skin.hit_explosion_blend = tja_render::BlendMode::Normal;
    for (pack, rows) in [(true, 2usize), (false, 4)] {
        skin.modern_notes_pack = pack;
        let colors = [0xff112233, 0xff445566, 0xff778899, 0xffaabbcc];
        let mut pixels = vec![0; 28 * rows * 4];
        for (row, &color) in colors.iter().enumerate().take(rows) {
            for y in row * 4..row * 4 + 4 {
                pixels[y * 28..(y + 1) * 28].fill(color);
            }
        }
        skin.hit_explosion = Some(tja_render::Texture::from_argb(28, rows * 4, pixels));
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
                let row = usize::from(good) + usize::from(big && rows == 4) * 2;
                assert_eq!(command.source, (0, row * 4, 4, 4));
                assert_eq!(command.destination, (0.0, 0.0, 4.0, 4.0));
                let mut output = vec![0; 16];
                assert!(skin
                    .draw_gameplay_sprite(&mut tja_render::Frame::new(&mut output, 4, 4), command));
                assert_eq!(output[0], colors[row]);
                assert_eq!(output[12], colors[row], "lower half must be drawn");
            }
        }
    }
}

#[test]
fn training_number_cells_match_pocket_sprite_sheets() {
    let root = std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
    let config = super::SkinConfig::load(root).unwrap();
    for (name, default) in [("BigNumber", 20), ("SmallNumber", 17)] {
        let file =
            std::fs::File::open(root.join(format!("Graphics/5_Game/19_Training/{name}.png")))
                .unwrap();
        let reader = png::Decoder::new(file).read_info().unwrap();
        let cell = config.int2(&format!("Game_Training_{name}_Width"), default);
        assert_eq!(
            reader.info().width,
            cell as u32 * 10,
            "{name}: prevent neighbouring digits from entering the crop"
        );
    }
}
#[test]
fn training_background_moves_under_retained_foreground_at_fixed_song_time() {
    let root = std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = super::GameSkin::load(root).unwrap();
    skin.activate_training(root);
    skin.background_up_1st = Some(tja_render::Texture::from_argb(
        2,
        1,
        vec![0xffff0000, 0xff0000ff],
    ));
    skin.training_background.as_mut().unwrap().up_y = 0.0;
    let layout = tja_render::GameplayLayout::default();
    let mut first = vec![0; 1280 * 720];
    let mut second = first.clone();
    skin.training_background_ms = Some(0.0);
    skin.draw_gameplay_static(
        &mut super::Frame::new(&mut first, 1280, 720),
        &layout,
        0xff000000,
        1.0,
        2000.0,
        0.0,
        false,
        120.0,
        false,
        "",
        "",
        3,
        false,
    );
    skin.training_background_ms = Some(16.0);
    skin.draw_gameplay_static(
        &mut super::Frame::new(&mut second, 1280, 720),
        &layout,
        0xff000000,
        1.0,
        2000.0,
        0.0,
        false,
        120.0,
        false,
        "",
        "",
        3,
        false,
    );
    assert_ne!(
        first[0], second[0],
        "cached foreground must not freeze paused background"
    );
}
#[test]
fn training_background_keeps_skin_title_and_matches_cpu_gpu_layers() {
    for name in ["open-taiko", "skins/pocket-simple"] {
        let root = std::path::Path::new("../../app/src/main/assets").join(name);
        if !root.is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let mut skin = super::GameSkin::load(&root).unwrap();
        let title = (skin.music_name_pos, skin.music_name_max_width);
        skin.activate_training(&root);
        assert_eq!(
            (skin.music_name_pos, skin.music_name_max_width),
            title,
            "training must not reposition the song title"
        );
        let layout = skin.training_background.unwrap();
        let writer = skin.static_gameplay_background_sprite_writer().unwrap();
        let paths = skin
            .background_sprite_asset_paths()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for now in [0.0, 16.0, 1000.0] {
            let mut draws = Vec::new();
            assert!(writer.write(0.5, now, |d| {
                draws.push(d);
                true
            }));
            let path = |d: &super::GameplaySpriteDraw| {
                paths[d.dynamic_texture_index.unwrap() as usize].as_str()
            };
            let up = draws
                .iter()
                .filter(|d| path(d).ends_with("19_Training/Background_Up.png"))
                .collect::<Vec<_>>();
            assert!(!up.is_empty());
            assert!(
                up.iter().all(|d| d.destination.1 == layout.up_y * 0.5),
                "no vertical tiling"
            );
            {
                let (filename, position) = ("Down.png", layout.down);
                let draw = draws
                    .iter()
                    .find(|d| path(d).ends_with(&format!("19_Training/{filename}")))
                    .unwrap();
                assert_eq!(
                    (draw.destination.0, draw.destination.1),
                    (position.0 * 0.5, position.1 * 0.5)
                );
            }
            assert!(
                !draws
                    .iter()
                    .any(|d| path(d).ends_with("19_Training/BigTaiko.png")),
                "no static Play/Pause guide"
            );
            let w = (skin.resolution.0 * 0.5) as usize;
            let h = (skin.resolution.1 * 0.5) as usize;
            let mut cpu = vec![0; w * h];
            let mut gpu = cpu.clone();
            skin.draw_static_game_background(&mut super::Frame::new(&mut cpu, w, h), 0, 0.5, now);
            for draw in draws {
                assert!(skin.draw_gameplay_sprite(&mut super::Frame::new(&mut gpu, w, h), draw));
            }
            assert_eq!(cpu, gpu, "{name}: background CPU/GPU parity at {now}");
        }
        skin.background_up_1st = None;
        skin.static_background_sprite_slots[0] = None;
        let mut count = 0;
        assert!(skin
            .static_gameplay_background_sprite_writer()
            .unwrap()
            .write(1.0, 0.0, |_| {
                count += 1;
                true
            }));
        assert_eq!(count, 1, "missing upper image must not suppress Down");
    }
}

#[test]
fn game_panel_keeps_title_height_and_centers_box_font_at_skin_coordinates() {
    fn bounds(pixels: &[u32], width: usize) -> (usize, usize, usize, usize) {
        let visible: Vec<_> = pixels
            .iter()
            .enumerate()
            .filter(|(_, p)| **p >> 24 != 0)
            .map(|(i, _)| (i % width, i / width))
            .collect();
        assert!(!visible.is_empty());
        (
            visible.iter().map(|p| p.0).min().unwrap(),
            visible.iter().map(|p| p.1).min().unwrap(),
            visible.iter().map(|p| p.0).max().unwrap(),
            visible.iter().map(|p| p.1).max().unwrap(),
        )
    }
    for name in ["open-taiko", "skins/pocket-simple", "skins/jpn-nijiiro"] {
        let root = std::path::Path::new("../../app/src/main/assets").join(name);
        if !root.is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let mut skin = super::GameSkin::load(&root).unwrap();
        let config = super::SkinConfig::load(&root).unwrap();
        let fonts = super::SkinFonts::load(&root, &config);
        assert_eq!(
            skin.genre_font.as_ref().unwrap().name(),
            fonts.boxed.as_ref().unwrap().name()
        );
        for gs in [1.0, 0.75] {
            skin.music_name_pos = (900.0, 20.0);
            skin.music_name_max_width = 220.0;
            let mut short = vec![0; 1000 * 240];
            let mut long = short.clone();
            skin.draw_game_panel_labels(
                &mut super::Frame::new(&mut short, 1000, 240),
                "HHH",
                "",
                0.0,
                gs,
            );
            skin.draw_game_panel_labels(
                &mut super::Frame::new(&mut long, 1000, 240),
                &"H".repeat(60),
                "",
                0.0,
                gs,
            );
            let a = bounds(&short, 1000);
            let b = bounds(&long, 1000);
            assert_eq!(
                (a.1, a.3),
                (b.1, b.3),
                "{name}: width fitting must keep glyph height"
            );
            assert!(
                b.2 - b.0 <= (220.0 * gs) as usize,
                "{name}: maximum title width"
            );
            assert!(a.2 < (900.0 * gs) as usize && b.2 < (900.0 * gs) as usize);
            assert!(
                a.1 < (45.0 * gs) as usize,
                "{name}: final texture has no top padding"
            );

            // Isolate the text from its panel image and from the main font.
            skin.genre_template = Some(tja_render::Texture::from_argb(1, 1, vec![0]));
            skin.genre_pos = (500.0, 100.0);
            skin.genre_text_offset = (0.0, 0.0);
            let main = skin.title_font.take();
            let mut genre = vec![0; 1000 * 240];
            skin.draw_game_panel_labels(
                &mut super::Frame::new(&mut genre, 1000, 240),
                "",
                "アニメ",
                0.0,
                gs,
            );
            let g = bounds(&genre, 1000);
            assert!(
                (g.1 + g.3) as f32 / 2.0 < 100.0 * gs,
                "{name}: bottom padding participates in texture centering: {g:?}"
            );
            assert!(
                ((g.0 + g.2) as f32 / 2.0 - 500.0 * gs).abs() < 5.0 * gs,
                "{name}: genre horizontal center"
            );
            skin.title_font = main;
        }
    }
}

#[test]
fn yuberz_skin_keeps_hardware_hud_with_optional_combo_huge_missing() {
    if !std::path::Path::new("../../app/src/main/assets/skins/yuberz-opentaiko").is_dir() {
        eprintln!("skip: yuberz-opentaiko skin is not present");
        return;
    }
    let skin = super::GameSkin::load(std::path::Path::new(
        "../../app/src/main/assets/skins/yuberz-opentaiko",
    ))
    .unwrap();

    assert!(skin.combo_huge.is_none());
    assert!(skin.hardware_gameplay_hud_sprites_supported());
}

#[test]
fn missing_genre_has_no_panel_and_nijiiro_big_flight_keeps_the_original_cell() {
    let root = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = super::GameSkin::load(root).unwrap();
    assert!(skin.title_font.is_some() && skin.genre_template.is_some());
    let mut pixels = vec![0; 1280 * 720];
    for genre in ["", "  \t"] {
        skin.draw_game_panel_labels(
            &mut super::Frame::new(&mut pixels, 1280, 720),
            "",
            genre,
            0.0,
            1.0,
        );
        assert!(pixels.iter().all(|&pixel| pixel == 0));
    }
    skin.draw_game_panel_labels(
        &mut super::Frame::new(&mut pixels, 1280, 720),
        "",
        "アニメ",
        0.0,
        1.0,
    );
    assert!(pixels.iter().any(|&pixel| pixel != 0));
    for column in [3, 4] {
        let draw = skin.flying_note_sprite(280.0, column, 1.0).unwrap();
        assert_eq!(draw.source, (column * 130, 390, 130, 130));
        assert_eq!((draw.destination.2, draw.destination.3), (130.0, 130.0));
    }
    assert_eq!(
        skin.judge_frame_sprite(0.0, 0.0, 1.0, 0.0, (0.0, 0.0))
            .unwrap()
            .blend_mode,
        tja_render::BlendMode::Add
    );
}

#[test]
fn bar_and_judge_frame_use_raster_coordinates_once_at_every_density() {
    if !std::path::Path::new("../../app/src/main/assets/open-taiko").is_dir() {
        eprintln!("skip: open-taiko skin is not present");
        return;
    }
    let skin = super::GameSkin::load(std::path::Path::new("../../app/src/main/assets/open-taiko"))
        .unwrap();
    let bar = skin.bar.as_ref().unwrap();
    for gs in [0.25, 1.0 / 3.0, 0.5, 0.75, 1.0] {
        let x = 523.0 * gs;
        let y = 286.0 * gs;
        let velocity = (-720.0 * gs, 30.0 * gs);
        let command = skin.bar_sprite_command(x, y, gs, 1000.0, velocity).unwrap();
        let offset = (195i64 - bar.width as i64) / 2;
        assert_eq!(command.destination.0, x + offset as f32 * gs);
        assert_eq!(command.destination.1, y);
        assert_eq!(command.destination.2, bar.width as f32 * gs);
        assert_eq!(command.velocity, velocity);
        let judge = skin
            .judge_frame_sprite(x, y, gs, 1000.0, (0.0, 0.0))
            .unwrap();
        assert_eq!(judge.destination, (x, y, 195.0 * gs, 195.0 * gs));
        assert_eq!(judge.source, (0, 0, 195, 195));

        let width = (1920.0 * gs) as usize;
        let height = (1080.0 * gs) as usize;
        let mut actual = vec![0; width * height];
        let mut expected = vec![0; width * height];
        let mut frame = super::Frame::new(&mut actual, width, height);
        skin.draw_bar(&mut frame, x, y, gs);
        skin.draw_judge_frame(&mut frame, x, y, gs);
        let mut reference = super::Frame::new(&mut expected, width, height);
        bar.blit(
            &mut reference,
            0,
            0,
            bar.width,
            195.min(bar.height),
            x + offset as f32 * gs,
            y,
            bar.width as f32 * gs,
            195.min(bar.height) as f32 * gs,
        );
        skin.notes.blit_with_opacity_tint_blend(
            &mut reference,
            0,
            0,
            195,
            195,
            x,
            y,
            195.0 * gs,
            195.0 * gs,
            1.0,
            None,
            tja_render::BlendMode::Add,
        );
        assert_eq!(actual, expected, "OpenTaiko origin at scale {gs}");
    }
}
use super::*;

#[test]
fn special_note_visual_fixture_parses_each_open_taiko_kind() {
    let song = tja_core::parse_with(
        include_str!("../testdata/visual_special_notes.tja"),
        tja_core::ParseOptions::new("special-note-visual-test.tja"),
    )
    .expect("special-note fixture parses");
    assert_eq!(
        song.courses[0]
            .notes
            .iter()
            .map(|note| note.kind)
            .collect::<Vec<_>>(),
        vec![
            NoteType::Don,
            NoteType::Kat,
            NoteType::DonBig,
            NoteType::KatBig,
            NoteType::Kadon,
            NoteType::Mine,
            NoteType::Adlib,
            NoteType::Kusudama
        ]
    );
}

#[test]
fn long_roll_span_fixture_covers_the_stretched_body_path() {
    let song = tja_core::parse_with(
        include_str!("../testdata/long_roll_span.tja"),
        tja_core::ParseOptions::new("long_roll_span.tja"),
    )
    .expect("long-roll fixture parses");
    let roll = song.courses[0]
        .notes
        .iter()
        .find(|note| note.kind == NoteType::Roll)
        .expect("long-roll fixture has a roll head");
    assert_eq!(roll.time_ms, 0.0);
    assert_eq!(roll.end_time_ms, 8000.0);
}

/// CActImplMtaiko draws `Couse_Symbol[course]` for whatever difficulty the
/// chart has, including Dan (5) and Tower (6); the score panel's Dojo
/// emblem is that texture.
#[test]
fn dan_and_tower_course_symbols_are_loaded_and_drawn() {
    let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.join("Graphics/5_Game/4_CourseSymbol/Dan.png").exists() {
        println!("skip: no skin with Dan/Tower course symbols");
        return;
    }
    let skin = GameSkin::load(dir).expect("jpn-nijiiro skin loads");
    for course in [5, 6] {
        let mut pixels = vec![0u32; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        assert!(
            skin.draw_course_symbol(&mut frame, course, 1.0),
            "course {course} symbol is drawn"
        );
        assert!(pixels.iter().any(|pixel| *pixel != 0));
    }
}

#[test]
fn loads_bundled_skin_when_present() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        println!("skip: no bundled skin");
        return;
    }
    match GameSkin::load(dir) {
        Ok(s) => {
            println!(
                "skin ok: notes={}x{} cell={}x{} res={:?}",
                s.notes.width, s.notes.height, s.notes_cell_w, s.notes_cell_h, s.resolution
            );
            assert!(s.combo.is_some(), "bundled skin must include Combo.png");
            assert!(s.soul.is_some(), "bundled skin must include Soul.png");
            assert!(s.kusu.is_some(), "bundled skin must include Kusu.png");
            assert!(s.mine.is_some(), "bundled skin must include Mine.png");
            assert!(s.swap.is_some(), "bundled skin must include Swap.png");
            assert!(s.adlib.is_some(), "bundled skin must include Adlib.png");
            assert!(
                s.fuse_roll.is_some(),
                "bundled skin must include FuseRoll.png"
            );
            assert!(
                s.gauge_base.is_some(),
                "bundled skin must include 1P_Base.png"
            );
            assert!(s.gauge.is_some(), "bundled skin must include 1P.png");
            assert!(
                s.hardware_gameplay_hud_sprites_supported(),
                "bundled skin must include every Android gameplay HUD sheet"
            );
            assert!(
                s.judge_meter.is_some(),
                "bundled skin must include Judge_Meter.png"
            );
            assert!(
                s.result_number.is_some(),
                "bundled skin must include 6_Result/Number.png"
            );
            assert!(s.auto_icon.is_some(), "bundled skin must include Auto.png");
            assert!(
                s.chip_effect.is_some(),
                "bundled skin must include ChipEffect.png"
            );
            assert!(
                s.soul_explosion.is_some(),
                "bundled skin must include 1P_Explosion.png"
            );
            assert!(
                s.score_add.is_some(),
                "bundled skin must include Score_1P.png"
            );
            assert!(
                s.course_symbols[..5].iter().all(Option::is_some),
                "bundled skin must include gameplay course symbols"
            );
            assert!(
                s.course_symbol_backs[..5].iter().all(Option::is_some),
                "bundled skin must include gameplay course symbol backdrops"
            );
            assert!(
                s.senotes_extension.is_some(),
                "bundled skin must include SENotes_Extension.png"
            );
            assert_eq!(s.lane_pos, (499.0, 287.0));
            assert_eq!(s.lane_sub_pos, (499.0, 488.0));
            assert!(s.notes_animated, "bundled skin enables note animation");
            let mut pixels = vec![0u32; 640 * 360];
            let mut frame = Frame::new(&mut pixels, 640, 360);
            assert!(s.draw_combo(
                &mut frame,
                173,
                1.0 / 3.0,
                ComboAnimationFrame::default(),
                2
            ));
            assert!(pixels.iter().any(|pixel| *pixel != 0));
            let mut effect_pixels = vec![0u32; 640 * 360];
            let mut effect_frame = Frame::new(&mut effect_pixels, 640, 360);
            assert!(s.draw_hit_effect(&mut effect_frame, 350.0, 1, 1.0 / 3.0));
            assert!(!s.draw_hit_effect(&mut effect_frame, 409.0, 1, 1.0 / 3.0));
        }
        Err(e) => panic!("skin load failed: {e}"),
    }
}

#[test]
fn gauge_taiko_hardware_commands_match_software_pixels() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        println!("skip: no bundled skin");
        return;
    }
    let skin = GameSkin::load(dir).expect("bundled gameplay skin loads");
    assert!(skin.hardware_gameplay_hud_sprites_supported());
    assert_eq!(GameplaySpriteTexture::GaugeBase as u8, 6);
    assert_eq!(GameplaySpriteTexture::GaugeFill as u8, 7);
    assert_eq!(GameplaySpriteTexture::GaugeClear as u8, 8);
    assert_eq!(GameplaySpriteTexture::GaugeSoul as u8, 9);
    assert_eq!(GameplaySpriteTexture::TaikoDonFlash as u8, 10);
    assert_eq!(GameplaySpriteTexture::TaikoKaFlash as u8, 11);

    let gauge = 67.5;
    let gs = 0.25;
    for pads in [
        [8, 0, 0, 0],
        [0, 8, 0, 0],
        [0, 0, 8, 0],
        [0, 0, 0, 8],
        [8, 0, 3, 0],
    ] {
        let mut software = vec![0; 480 * 270];
        {
            let mut frame = Frame::new(&mut software, 480, 270);
            skin.draw_gauge(&mut frame, gauge, gs);
            skin.draw_game_gauge_labels(&mut frame, gauge, gs);
            assert!(skin.draw_taiko_flash(&mut frame, pads, gs));
        }

        let mut hardware = vec![0; 480 * 270];
        {
            let mut frame = Frame::new(&mut hardware, 480, 270);
            for command in skin
                .gauge_taiko_sprite_commands(gauge, pads, gs)
                .into_iter()
                .flatten()
            {
                assert!(skin.draw_gameplay_sprite(&mut frame, command));
            }
        }
        assert_eq!(hardware, software, "pads={pads:?}");
    }
}

#[test]
fn normal_combo_odd_padding_uses_reference_integer_halves() {
    let mut skin = super::GameSkin::load(std::path::Path::new(
        "../../app/src/main/assets/skins/pocket-simple",
    ))
    .unwrap();
    skin.combo_padding = (51., 45., 37.);
    for value in [12, 1234, 123456] {
        let mut draws = Vec::new();
        assert!(
            skin.visit_combo_sprites(value, 1., ComboAnimationFrame::default(), 2, |d| {
                draws.push(d);
                true
            })
        );
        let digit = draws
            .iter()
            .find(|d| {
                matches!(
                    d.texture,
                    super::GameplaySpriteTexture::Combo
                        | super::GameplaySpriteTexture::ComboMidium
                        | super::GameplaySpriteTexture::ComboBig
                        | super::GameplaySpriteTexture::ComboHuge
                )
            })
            .unwrap();
        let expected = match value {
            12 => skin.combo_pos.0 + 25.,
            1234 => skin.combo_ex4_pos.0 + 18. + 37.,
            _ => skin.combo_ex4_pos.0 + 18. + 74.,
        };
        assert_eq!(digit.destination.0 + digit.destination.2 / 2., expected);
    }
}
#[test]
fn combo_sheets_switch_at_50_and_300_and_long_numbers_keep_reference_height() {
    let dir = std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = GameSkin::load(dir).unwrap();
    skin.combo_midium = Some(Texture::solid(400, 48, 0xFFFF0000));
    skin.combo_huge = Some(Texture::solid(400, 48, 0xFF00FF00));
    skin.combo_scale[2] = 0.7;
    skin.combo_ex4_pos.1 = 900.0;
    for (combo, expected) in [
        (49, GameplaySpriteTexture::Combo),
        (50, GameplaySpriteTexture::ComboMidium),
        (99, GameplaySpriteTexture::ComboMidium),
        (100, GameplaySpriteTexture::ComboBig),
        (299, GameplaySpriteTexture::ComboBig),
        (300, GameplaySpriteTexture::ComboHuge),
        (999, GameplaySpriteTexture::ComboHuge),
        (1000, GameplaySpriteTexture::ComboHuge),
    ] {
        let mut draws = Vec::new();
        assert!(
            skin.visit_combo_sprites(combo, 1.0, ComboAnimationFrame::default(), 2, |draw| {
                draws.push(draw);
                true
            })
        );
        let digit = draws
            .iter()
            .find(|draw| {
                matches!(
                    draw.texture,
                    GameplaySpriteTexture::Combo
                        | GameplaySpriteTexture::ComboBig
                        | GameplaySpriteTexture::ComboMidium
                        | GameplaySpriteTexture::ComboHuge
                )
            })
            .unwrap();
        assert_eq!(digit.texture, expected, "combo {combo}");
        if combo >= 1000 {
            assert!((digit.destination.2 - 28.0).abs() < 0.001);
            assert_eq!(
                digit.destination.3, 48.0,
                "height is independent of X compression"
            );
            assert_eq!(
                digit.destination.1 + digit.destination.3,
                skin.combo_ex_pos.1
            );
        }
    }
}

#[test]
fn combo_sparkle_windows_size_and_draw_order_match_the_source() {
    let mut skin = GameSkin::load(std::path::Path::new(
        "../../app/src/main/assets/skins/pocket-simple",
    ))
    .unwrap();
    skin.combo_effect = Some(Texture::solid(5, 7, 0xFFFFFFFF));
    skin.combo_scale[0] = 0.5;
    for (tick, per_digit) in [
        (0, 1),
        (8, 2),
        (12, 2),
        (13, 1),
        (16, 1),
        (17, 2),
        (22, 2),
        (23, 1),
        (31, 1),
        (32, 0),
        (35, 0),
    ] {
        let mut draws = Vec::new();
        assert!(skin.visit_combo_sprites(
            50,
            1.0,
            ComboAnimationFrame {
                bounce_tick: 12,
                effect_tick: tick
            },
            2,
            |draw| {
                draws.push(draw);
                true
            }
        ));
        assert_eq!(draws[0].texture, GameplaySpriteTexture::ComboText);
        let effects = draws
            .iter()
            .filter(|draw| draw.texture == GameplaySpriteTexture::ComboEffect)
            .collect::<Vec<_>>();
        assert_eq!(effects.len(), per_digit * 2, "sparkle tick {tick}");
        if tick == 8 {
            assert_eq!(
                effects[1].destination.1,
                skin.combo_ex_pos.1 - 14.0,
                "source sparkles use combo_ex_y and truncate toward zero"
            );
        }
        if tick == 17 {
            assert_eq!(
                effects[1].destination.1,
                skin.combo_ex_pos.1 - 19.0,
                "left sparkle uses the source expression"
            );
        }
        for effect in effects {
            assert_eq!((effect.destination.2, effect.destination.3), (5.0, 7.0));
        }
        if tick == 0 {
            assert_eq!(
                draws.iter().map(|draw| draw.texture).collect::<Vec<_>>(),
                vec![
                    GameplaySpriteTexture::ComboText,
                    GameplaySpriteTexture::Combo,
                    GameplaySpriteTexture::ComboEffect,
                    GameplaySpriteTexture::Combo,
                    GameplaySpriteTexture::ComboEffect
                ]
            );
        }
    }
    let mut effects = 0;
    assert!(
        skin.visit_combo_sprites(49, 1.0, ComboAnimationFrame::default(), 2, |draw| {
            effects += usize::from(draw.texture == GameplaySpriteTexture::ComboEffect);
            true
        })
    );
    assert_eq!(effects, 0, "sparkles start at 50 combo");
}

#[test]
fn score_digits_preserve_long_values_and_pulse_from_the_bottom() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let skin = GameSkin::load(&root).unwrap();
    for (value, expected) in [
        (0u64, "0"),
        (123, "123"),
        (12_960_000, "12960000"),
        (u64::MAX, "18446744073709551615"),
    ] {
        let mut commands = Vec::new();
        assert!(skin.visit_score_sprites(value, None, 0.5, |c| {
            commands.push(c);
            true
        }));
        assert_eq!(commands.len(), expected.len());
        for (command, digit) in commands.iter().zip(expected.bytes()) {
            assert_eq!(
                command.source.0,
                (digit - b'0') as usize * skin.score_cell.0 as usize
            );
        }
        assert_eq!(
            commands[0].destination.0,
            (skin.score_pos.0 + 7usize.saturating_sub(expected.len()) as f32 * skin.score_padding)
                * 0.5
        );
    }
    for (age, scale) in [
        (None, 1.0),
        (Some(12.99), 1.0),
        (Some(13.0), 1.05),
        (Some(65.0), 1.125),
        (Some(143.0), 1.0),
        (Some(500.0), 1.0),
    ] {
        assert!(skin.visit_score_sprites(1, age, 0.5, |c| {
            assert!((c.destination.3 - skin.score_cell.1 as f32 * 0.5 * scale).abs() < 0.001);
            assert!((c.destination.1 + c.destination.3 - skin.score_pos.1 * 0.5).abs() < 0.001);
            true
        }));
    }
}

#[test]
fn score_add_matches_source_movement_byte_opacity_and_all_digits() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = GameSkin::load(&root).unwrap();
    // Source uses strict > for the exit steps and clamps 256 to byte 255.
    for (age, x, y, alpha) in [
        (0.0, 25.0, 0.0, 150.0),
        (20.0, 10.0, 0.0, 200.0),
        (40.0, -5.0, 0.0, 250.0),
        (60.0, -9.0, 0.0, 255.0),
        (240.0, 0.0, 0.0, 255.0),
        (242.0, 0.0, -1.0, 255.0),
        (262.0, 0.0, -5.0, 255.0),
        (282.0, 0.0, -7.0, 255.0),
        (302.0, 0.0, -8.0, 255.0),
        (322.0, 0.0, -8.0, 255.0),
        (342.0, 0.0, -6.0, 255.0),
        (362.0, 0.0, 0.0, 255.0),
        (382.0, 0.0, 5.0, 200.0),
        (402.0, 0.0, 12.0, 150.0),
        (420.0, 0.0, 12.0, 150.0),
    ] {
        let mut commands = Vec::new();
        assert!(skin.visit_score_add_sprites(12_960_000, age, 1.0, |c| {
            commands.push(c);
            true
        }));
        assert_eq!(commands.len(), 8);
        assert_eq!(commands[0].source.0, skin.score_cell.0 as usize);
        assert_eq!(commands[0].destination.0, skin.score_add_pos.0 + x);
        assert_eq!(
            commands[0].destination.1,
            skin.score_add_pos.1 + y - skin.score_cell.1 as f32
        );
        assert!((commands[0].opacity - alpha / 255.0).abs() < 0.00001);
    }
    for age in [422.0, 464.0, 929.0, 930.0] {
        let mut count = 0;
        assert!(skin.visit_score_add_sprites(1, age, 1.0, |_| {
            count += 1;
            true
        }));
        assert_eq!(count, 0);
    }
}

#[test]
fn hardware_score_combo_and_judge_commands_match_software_pixels() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        println!("skip: no bundled skin");
        return;
    }
    let skin = GameSkin::load(dir).expect("bundled gameplay skin loads");
    let width = 640;
    let height = 360;
    let gs = 1.0 / 3.0;
    let combo = 123;
    let score = 456_789;
    let score_add = 4_000;
    let score_add_elapsed = 120.0;
    let judge = (1, 140.0);

    let mut software = vec![0; width * height];
    {
        let mut frame = Frame::new(&mut software, width, height);
        assert!(skin.draw_combo(
            &mut frame,
            combo,
            gs,
            ComboAnimationFrame {
                bounce_tick: 10,
                effect_tick: 7
            },
            2
        ));
        skin.draw_score(&mut frame, score, Some(65.0), gs);
        assert!(skin.draw_score_add(&mut frame, score_add, score_add_elapsed, gs));
        skin.draw_judge_popup(
            &mut frame,
            judge.0,
            skin.judge_pos.0,
            skin.judge_pos.1,
            gs,
            judge.1,
        );
    }

    let mut hardware = vec![0; width * height];
    {
        let mut frame = Frame::new(&mut hardware, width, height);
        let mut draw = |command| skin.draw_gameplay_sprite(&mut frame, command);
        assert!(skin.visit_combo_sprites(
            combo,
            gs,
            ComboAnimationFrame {
                bounce_tick: 10,
                effect_tick: 7
            },
            2,
            &mut draw
        ));
        assert!(skin.visit_score_sprites(score, Some(65.0), gs, &mut draw));
        assert!(skin.visit_score_add_sprites(score_add, score_add_elapsed, gs, &mut draw));
        assert!(skin.visit_judge_popup_sprites(
            judge.0,
            skin.judge_pos.0,
            skin.judge_pos.1,
            gs,
            judge.1,
            &mut draw,
        ));
    }
    assert_eq!(hardware, software);
}

#[test]
fn hardware_note_commands_match_software_for_special_and_roll_notes() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        println!("skip: no bundled skin");
        return;
    }
    let skin = GameSkin::load(dir).expect("bundled gameplay skin loads");
    assert!(skin.hardware_gameplay_hud_sprites_supported());
    let tail = Some((490.0, 104.0));
    let cases = [
        (NoteType::Don, None, false, false),
        (NoteType::Kat, None, false, false),
        (NoteType::DonBig, None, false, false),
        (NoteType::KatBig, None, false, false),
        (NoteType::DonHand, None, false, false),
        (NoteType::KatHand, None, false, false),
        (NoteType::Mine, None, false, false),
        (NoteType::Kadon, None, false, false),
        (NoteType::Adlib, None, false, false),
        (NoteType::Adlib, None, false, true),
        (NoteType::Kusudama, None, false, false),
        (NoteType::Kusudama, tail, true, false),
        (NoteType::Balloon, tail, true, false),
        (NoteType::Roll, tail, true, false),
        (NoteType::RollBig, tail, true, false),
        (NoteType::RollKat, tail, true, false),
        (NoteType::RollClap, tail, true, false),
        (NoteType::FuseRoll, tail, true, false),
        (NoteType::Roll, tail, false, false),
    ];
    let cell_h = skin.notes_cell_h as f32;
    let target_radius = cell_h * 0.25;
    for (kind, roll_tail, show_body_tail, show_adlib) in cases {
        let head = (96.0, 80.0);
        let mut software = vec![0; 640 * 360];
        {
            let mut frame = Frame::new(&mut software, 640, 360);
            let drew_roll = roll_tail.is_some_and(|tail| {
                skin.draw_roll_note(
                    &mut frame,
                    kind,
                    1,
                    head,
                    tail,
                    target_radius,
                    show_body_tail,
                )
            });
            if !drew_roll {
                skin.draw_note(
                    &mut frame,
                    kind,
                    note_column(kind),
                    1,
                    head.0,
                    head.1,
                    target_radius,
                    show_adlib,
                );
            }
        }

        let commands = skin
            .note_sprite_commands(
                kind,
                1,
                head,
                roll_tail,
                target_radius,
                show_body_tail,
                None,
                show_adlib,
                500.0,
                (-360.0, 0.0),
            )
            .expect("bundled note sprite contract is hardware-renderable");
        let mut hardware = vec![0; 640 * 360];
        {
            let mut frame = Frame::new(&mut hardware, 640, 360);
            // Compare the note/roll-body layer only: note_sprite_commands
            // additionally emits the SENote chip and the roll-label
            // strips, whose legacy draw helpers subsume differently at
            // cell edges. SENote selection is covered by the session
            // hardware-column and senote-parsing tests.
            for command in commands.into_iter().flatten() {
                assert!(skin.draw_gameplay_sprite(&mut frame, command));
            }
        }
        assert_eq!(
            hardware,
            software,
            "hardware note sprite differs for {kind:?} (hw nonzero={}, sw nonzero={})",
            hardware.iter().filter(|&&p| p != 0).count(),
            software.iter().filter(|&&p| p != 0).count(),
        );
    }
}

#[test]
fn bundled_special_notes_use_their_open_taiko_textures() {
    let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !dir.exists() {
        println!("skip: no bundled skin");
        return;
    }
    let skin = GameSkin::load(dir).expect("bundled skin loads");
    let width = skin.notes_cell_w as usize;
    let height = skin.notes_cell_h as usize;

    fn render(width: usize, height: usize, draw: impl FnOnce(&mut Frame<'_>)) -> Vec<u32> {
        let mut pixels = vec![0u32; width * height];
        draw(&mut Frame::new(&mut pixels, width, height));
        pixels
    }

    let draw_note = |kind: NoteType, show_adlib: bool| {
        render(width, height, |frame| {
            skin.draw_note(
                frame,
                kind,
                note_column(kind),
                1,
                0.0,
                0.0,
                height as f32 / 2.0,
                show_adlib,
            )
        })
    };

    let mine = skin.mine.as_ref().expect("Mine.png");
    let mine_expected = render(width, height, |frame| {
        mine.blit(
            frame,
            0,
            0,
            mine.width,
            mine.height,
            0.0,
            0.0,
            mine.width as f32,
            mine.height as f32,
        )
    });
    assert_eq!(draw_note(NoteType::Mine, false), mine_expected);

    let swap = skin.swap.as_ref().expect("Swap.png");
    let swap_expected = render(width, height, |frame| {
        swap.blit(
            frame,
            0,
            height,
            width,
            height,
            0.0,
            0.0,
            width as f32,
            height as f32,
        )
    });
    assert_eq!(draw_note(NoteType::Kadon, false), swap_expected);

    assert!(draw_note(NoteType::Adlib, false)
        .iter()
        .all(|pixel| *pixel == 0));
    let adlib = skin.adlib.as_ref().expect("Adlib.png");
    let adlib_expected = render(width, height, |frame| {
        adlib.blit_with_opacity(
            frame,
            0,
            height,
            width,
            height,
            0.0,
            0.0,
            width as f32,
            height as f32,
            50.0 / 255.0,
        )
    });
    assert_eq!(draw_note(NoteType::Adlib, true), adlib_expected);

    let kusu = skin.kusu.as_ref().expect("Kusu.png");
    let kusu_expected = render(width, height, |frame| {
        kusu.blit(
            frame,
            0,
            height,
            width,
            height,
            0.0,
            0.0,
            width as f32,
            height as f32,
        )
    });
    assert_eq!(draw_note(NoteType::Kusudama, false), kusu_expected);
}

#[test]
fn legacy_lower_background_uses_clear_art_only_after_clearing_in_cpu_and_gpu() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/akira-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the akira-nijiiro asset is not present");
        return;
    }
    let mut cpu_skin = GameSkin::load(&root).unwrap();
    let mut gpu_skin = GameSkin::load(&root).unwrap();
    assert!(!gpu_skin.background_sprite_stream_disabled);
    assert!(gpu_skin
        .background_down_script
        .as_ref()
        .unwrap()
        .script_dir()
        .ends_with("5_Background/0"));
    let paths = gpu_skin
        .background_sprite_asset_paths()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    // CAct演奏Drums背景.cs:713-718 draws the clear art only while bIsAlreadyCleared;
    // dropping below 80 hides it, and reaching 80 again fades in from 0.
    for (now, gauge, clear, visible) in [
        (0.0, 79.0, false, false),
        (100.0, 80.0, true, false),
        (200.0, 80.0, true, true),
        (300.0, 80.0, true, true),
        (500.0, 60.0, false, false),
        (600.0, 80.0, true, false),
        (700.0, 80.0, true, true),
    ] {
        let mut commands = Vec::new();
        assert!(gpu_skin.write_gameplay_background_sprites(
            1.0,
            now,
            gauge,
            clear,
            120.0,
            |draw| {
                commands.push(draw);
                true
            }
        ));
        let contains = |name: &str| {
            commands.iter().any(|draw| {
                draw.opacity > 0.0
                    && paths[draw.dynamic_texture_index.unwrap() as usize].ends_with(name)
            })
        };
        assert_eq!(contains("Down_Clear.png"), visible, "at {now}ms");
        assert_eq!(contains("Down_Scroll.png"), visible, "at {now}ms");
        assert!(contains("Down.png"));
        let mut cpu = vec![0; 1280 * 720];
        assert!(cpu_skin.draw_script_background(
            &mut Frame::new(&mut cpu, 1280, 720),
            1.0,
            now,
            gauge,
            clear,
            120.0
        ));
        let mut gpu = vec![0; cpu.len()];
        for command in commands {
            assert!(gpu_skin.draw_gameplay_sprite(&mut Frame::new(&mut gpu, 1280, 720), command));
        }
        assert_eq!(
            cpu, gpu,
            "clear={clear}: CPU and GPU must select the same lower artwork"
        );
    }
}

#[test]
fn gpu_background_sprite_stream_matches_the_open_taiko_cpu_scene() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut cpu_skin = GameSkin::load(&dir).expect("bundled skin loads");
    let mut sprite_skin = GameSkin::load(&dir).expect("bundled skin loads");
    let background_paths: Vec<String> = sprite_skin
        .background_sprite_asset_paths()
        .map(str::to_string)
        .collect();
    assert!(background_paths
        .contains(&"Graphics/5_Game/5_Background/Normal/Up/0/2P_Up_1st.png".to_string()));
    assert!(background_paths
        .contains(&"Graphics/5_Game/5_Background/Normal/Down/0/Down_Scroll.png".to_string()));
    assert!(background_paths.len() >= 9);
    let (width, height) = (960, 540);
    for (now_ms, gauge, is_clear, is_gogo) in [
        (0.0, 0.0, false, false),
        (16.0, 30.0, false, false),
        (32.0, 75.0, false, true),
        (48.0, 100.0, true, false),
        (500.0, 100.0, true, true),
    ] {
        let mut cpu_pixels = vec![0; width * height];
        cpu_skin.draw_game_background(
            &mut Frame::new(&mut cpu_pixels, width, height),
            0,
            0.5,
            now_ms,
            gauge,
            is_clear,
            120.0,
            is_gogo,
        );
        // The CPU scene composites Dancer/Footer/Character/Mob above the
        // backdrops; the GPU stream intentionally carries only the
        // backdrops (Android composites the actor bitmap separately), so
        // pixels the actor pass touches are excluded from the comparison.
        let mut actor_pixels = vec![0; width * height];
        cpu_skin.draw_gameplay_background_actors(
            &mut Frame::new(&mut actor_pixels, width, height),
            0.5,
            now_ms,
            gauge,
            is_clear,
            120.0,
            is_gogo,
        );

        let mut commands = Vec::with_capacity(64);
        assert!(sprite_skin.write_gameplay_background_sprites(
            0.5,
            now_ms,
            gauge,
            is_clear,
            120.0,
            |command| {
                commands.push(command);
                true
            },
        ));
        assert!(!commands.is_empty());
        if now_ms == 16.0 {
            // Slot assignment order follows asset registration, so pin
            // the scrolling layer by its registered path, not by index.
            let down_scroll_slot = background_paths
                .iter()
                .position(|path| {
                    path == "Graphics/5_Game/5_Background/Normal/Down/0/Down_Scroll.png"
                })
                .expect("Down_Scroll.png registers a background sprite slot")
                as u16;
            let scrolling = commands
                .iter()
                .find(|command| command.dynamic_texture_index == Some(down_scroll_slot))
                .expect("the scrolling background layer draws on the first frame");
            assert_eq!(scrolling.anchor_time_ms, 16.0);
            assert_eq!(scrolling.texture, GameplaySpriteTexture::LuaBackground);
            assert_eq!(scrolling.velocity, (0.0, 0.0));
        }
        let mut sprite_pixels = vec![0; width * height];
        let mut frame = Frame::new(&mut sprite_pixels, width, height);
        for &command in &commands {
            assert!(sprite_skin.draw_gameplay_sprite(&mut frame, command));
        }
        let differences: Vec<_> = sprite_pixels
            .iter()
            .zip(&cpu_pixels)
            .zip(&actor_pixels)
            .enumerate()
            .filter_map(|(index, ((&sprite, &cpu), &actor))| {
                (actor == 0 && sprite != cpu).then_some((index, sprite, cpu))
            })
            .take(8)
            .collect();
        assert!(
            differences.is_empty(),
            "background at {now_ms}ms differs; first pixel mismatches: {differences:?}"
        );
    }

    assert_eq!(GameplaySpriteTexture::LuaBackground as u8, 30);
}

#[test]
fn custom_background_graph_names_receive_runtime_texture_slots() {
    use std::time::{SystemTime, UNIX_EPOCH};

    assert_eq!(
        [
            BlendMode::Normal as u8,
            BlendMode::Add as u8,
            BlendMode::Multi as u8,
            BlendMode::Sub as u8,
            BlendMode::Screen as u8,
        ],
        [0, 1, 2, 3, 4],
    );

    let root = std::env::temp_dir().join(format!(
        "tjaskin_background_slots_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let up_dir = root.join("Graphics/5_Game/5_Background/Normal/Up/0");
    let down_dir = root.join("Graphics/5_Game/5_Background/Normal/Down/0");
    std::fs::create_dir_all(up_dir.join("assets")).unwrap();
    std::fs::create_dir_all(down_dir.join("tiles")).unwrap();
    let bundled_asset = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../app/src/main/assets/open-taiko/Graphics/5_Game/5_Background/Normal/Up/0/1P_Up_1st.png",
    );
    if !bundled_asset.is_file() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    std::fs::copy(&bundled_asset, up_dir.join("assets/sky.png")).unwrap();
    std::fs::copy(&bundled_asset, down_dir.join("tiles/ground.png")).unwrap();
    std::fs::write(
        up_dir.join("Script.lua"),
        r#"
local x = 640
function init()
  func:AddGraph("assets/sky.png")
  func:SetOpacity(128, "assets/sky.png")
  func:SetColor(0.7, 0.4, 0.8, "assets/sky.png")
  func:SetScale(0.5, 1.25, "assets/sky.png")
  func:SetRotation(15, "assets/sky.png")
  func:SetBlendMode("Add", "assets/sky.png")
end
function update() x = x + 10 * deltaTime end
function draw() func:DrawGraph(x, 240, "assets/sky.png") end
"#,
    )
    .unwrap();
    std::fs::write(
        down_dir.join("Script.lua"),
        r#"
function init() func:AddGraph("tiles/ground.png") end
function draw() func:DrawGraph(0, 0, "tiles/ground.png") end
"#,
    )
    .unwrap();

    let mut assets = Vec::new();
    let mut path_slots = HashMap::new();
    let mut up_slots = HashMap::new();
    let mut up_script = LuaScript::load(&up_dir.join("Script.lua")).unwrap();
    assert!(prime_lua_background_assets(
        &mut up_script,
        &mut Vec::new(),
        &mut HashMap::new(),
        &mut up_slots,
        &root,
        &mut assets,
        &mut path_slots,
    )
    .unwrap());
    let mut down_slots = HashMap::new();
    let mut down_script = LuaScript::load(&down_dir.join("Script.lua")).unwrap();
    assert!(prime_lua_background_assets(
        &mut down_script,
        &mut Vec::new(),
        &mut HashMap::new(),
        &mut down_slots,
        &root,
        &mut assets,
        &mut path_slots,
    )
    .unwrap());
    assert_eq!(up_slots.get("assets/sky.png"), Some(&0));
    assert_eq!(down_slots.get("tiles/ground.png"), Some(&1));
    assert_eq!(
        assets[0].relative_path,
        "Graphics/5_Game/5_Background/Normal/Up/0/assets/sky.png"
    );
    assert_eq!(
        assets[1].relative_path,
        "Graphics/5_Game/5_Background/Normal/Down/0/tiles/ground.png"
    );

    let mut cpu_script = LuaScript::load(&up_dir.join("Script.lua")).unwrap();
    let mut cpu_commands = Vec::new();
    let mut cpu_textures = HashMap::new();
    let (width, height) = (640, 360);
    let mut cpu_pixels = vec![0xFF182838; width * height];
    draw_lua_background(
        &mut cpu_script,
        &mut cpu_commands,
        &mut cpu_textures,
        &mut Frame::new(&mut cpu_pixels, width, height),
        0.5,
        &[false],
        &[0.0],
        &[120.0],
        0.0,
    )
    .unwrap();

    let mut commands = Vec::new();
    let mut textures = HashMap::new();
    let mut emitted = 0;
    let mut output = Vec::new();
    let render_stream = |stream: &[GameplaySpriteDraw]| {
        let mut pixels = vec![0xFF182838; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        for &command in stream {
            let index = command.dynamic_texture_index.unwrap() as usize;
            assert!(draw_texture_gameplay_sprite(
                &mut frame,
                assets[index].texture.as_ref().unwrap(),
                command,
            ));
        }
        pixels
    };
    assert!(write_lua_background_sprites(
        &mut up_script,
        &mut commands,
        &mut textures,
        0.5,
        &[false],
        &[0.0],
        &[120.0],
        &up_slots,
        0.0,
        0.0,
        &mut emitted,
        &mut |command| {
            output.push(command);
            true
        },
    )
    .unwrap());
    assert!(
        cpu_pixels.iter().any(|pixel| *pixel != 0xFF182838),
        "background fixture must render visible pixels"
    );
    assert_eq!(render_stream(&output), cpu_pixels);
    output.clear();
    emitted = 0;
    assert!(write_lua_background_sprites(
        &mut up_script,
        &mut commands,
        &mut textures,
        0.5,
        &[false],
        &[0.0],
        &[120.0],
        &up_slots,
        0.016,
        16.0,
        &mut emitted,
        &mut |command| {
            output.push(command);
            true
        },
    )
    .unwrap());
    let mut cpu_pixels = vec![0xFF182838; width * height];
    draw_lua_background(
        &mut cpu_script,
        &mut cpu_commands,
        &mut cpu_textures,
        &mut Frame::new(&mut cpu_pixels, width, height),
        0.5,
        &[false],
        &[0.0],
        &[120.0],
        0.016,
    )
    .unwrap();
    assert_eq!(render_stream(&output), cpu_pixels);
    assert_eq!(output[0].dynamic_texture_index, Some(0));
    // ScriptBG casts DrawGraph's point to int before the 0.5 skin scale:
    // a 0.16px logical step is still the same pixel, with zero measured velocity.
    assert_eq!(output[0].velocity.0, 0.0);
    assert_eq!(output[0].blend_mode, BlendMode::Add);
    assert_eq!(output[0].rotation_degrees, -15.0);
    assert_ne!(output[0].tint, 0xFFFF_FFFF);

    let frame_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/build/verification/lua-signed-scale-frames");
    std::fs::create_dir_all(&frame_dir).unwrap();
    let save_frame = |name: &str, pixels: &[u32]| {
        std::fs::write(
            frame_dir.join(name),
            pixels
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    };
    save_frame("positive.argb", &cpu_pixels);
    for (index, (scale_x, scale_y)) in [(-0.5, 1.25), (0.5, -1.25), (-0.5, -1.25)]
        .into_iter()
        .enumerate()
    {
        let state = [LuaDrawCommand::SetScale {
            x: scale_x,
            y: scale_y,
            filename: "assets/sky.png".into(),
        }];
        up_script
            .apply_state_commands(&state, &mut textures)
            .unwrap();
        cpu_script
            .apply_state_commands(&state, &mut cpu_textures)
            .unwrap();
        output.clear();
        emitted = 0;
        assert!(write_lua_background_sprites(
            &mut up_script,
            &mut commands,
            &mut textures,
            0.5,
            &[false],
            &[0.0],
            &[120.0],
            &up_slots,
            0.0,
            32.0 + 16.0 * index as f64,
            &mut emitted,
            &mut |command| {
                output.push(command);
                true
            }
        )
        .unwrap());
        let mut cpu_pixels = vec![0xFF182838; width * height];
        draw_lua_background(
            &mut cpu_script,
            &mut cpu_commands,
            &mut cpu_textures,
            &mut Frame::new(&mut cpu_pixels, width, height),
            0.5,
            &[false],
            &[0.0],
            &[120.0],
            0.0,
        )
        .unwrap();
        assert!(
            cpu_pixels.iter().any(|pixel| *pixel != 0xFF182838),
            "signed background must remain visible"
        );
        assert_eq!(output[0].flip_x, (scale_x < 0.0) != (scale_y < 0.0));
        assert_eq!(
            output[0].rotation_degrees,
            if scale_y < 0.0 { 165.0 } else { -15.0 }
        );
        assert_eq!(
            output[0].velocity,
            (0.0, 0.0),
            "a scale/flip/rotation discontinuity is not translational motion"
        );
        assert_eq!(
            render_stream(&output),
            cpu_pixels,
            "signed Lua background ({scale_x},{scale_y})"
        );
        save_frame(&format!("signed-{index}.argb"), &cpu_pixels);
    }

    std::fs::remove_dir_all(root).unwrap();
}

/// CActImplMob's bundled Script.lua: the dancer appears only while the
/// soul gauge holds 100 and exits once it drops below.
#[test]
fn mob_script_appears_only_at_full_soul_gauge() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko/Graphics/5_Game/3_Mob/0/Script.lua");
    if !path.is_file() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut script = LuaScript::load(&path).expect("bundled mob script loads");
    let context = |script: &mut LuaScript, gauge: f32| {
        script
            .set_game_context(1, false, &[false], &[gauge], &[120.0])
            .expect("game context");
    };
    context(&mut script, 0.0);
    script.init().expect("init");
    script.update(1.0 / 60.0).expect("update");
    assert!(
        script.draw().expect("draw").is_empty(),
        "mob stays hidden while the gauge is below 100"
    );

    // gauge[0] == 100 triggers mobIn: the draw phase starts emitting.
    context(&mut script, 100.0);
    script.update(1.0 / 60.0).expect("update");
    let commands = script.draw().expect("draw");
    assert_eq!(
        commands,
        vec![LuaDrawCommand::DrawGraph {
            x: 0.0,
            y: -600.0,
            filename: "Mob.png".to_string(),
        }],
        "mob enters from the bottom edge at full gauge"
    );

    // Advance the entrance (bpm * deltaTime / 30 > 1 at 120 BPM) into the
    // bouncing state, then drop the gauge: the exit animation still draws
    // before the mob disappears.
    script.update(0.3).expect("update finishes the entrance");
    assert!(!script.draw().expect("draw").is_empty());
    context(&mut script, 50.0);
    script.update(1.0 / 60.0).expect("update starts mobOut");
    assert!(
        !script.draw().expect("draw").is_empty(),
        "the exit animation remains visible"
    );
    script.update(0.3).expect("update finishes mobOut");
    assert!(
        script.draw().expect("draw").is_empty(),
        "mob is gone after the gauge drops below 100"
    );
}

/// The mob rides the background sprite stream (CActImplMob draws above the
/// background scripts and below the lane), so its Lua draws are emitted as
/// sprites from the same uploaded texture set.
#[test]
fn mob_joins_the_gpu_background_sprite_stream_at_full_gauge() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    if !dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&dir).expect("bundled skin loads");
    let background_paths: Vec<_> = skin.background_sprite_asset_paths().collect();
    assert!(background_paths.contains(&"Graphics/5_Game/3_Mob/0/Mob.png"));
    let mob_index = background_paths
        .iter()
        .position(|path| *path == "Graphics/5_Game/3_Mob/0/Mob.png")
        .unwrap();

    let collect = |skin: &mut GameSkin, gauge: f32| {
        let mut commands = Vec::new();
        assert!(skin.write_gameplay_background_sprites(
            0.5,
            16.0,
            gauge,
            false,
            120.0,
            |command| {
                commands.push(command);
                true
            },
        ));
        commands
    };

    let commands = collect(&mut skin, 0.0);
    assert!(
        commands
            .iter()
            .all(|command| command.dynamic_texture_index != Some(mob_index as u16)),
        "no mob sprites while the gauge is below 100"
    );

    let commands = collect(&mut skin, 100.0);
    let mob_sprites: Vec<_> = commands
        .iter()
        .filter(|command| command.dynamic_texture_index == Some(mob_index as u16))
        .collect();
    assert_eq!(mob_sprites.len(), 1, "one Mob.png draw at full gauge");
    assert_eq!(mob_sprites[0].source, (0, 0, 1920, 600));
    assert_eq!(
        mob_sprites[0].texture,
        GameplaySpriteTexture::LuaBackground,
        "the mob shares the LuaBackground dynamic slot range"
    );
}
