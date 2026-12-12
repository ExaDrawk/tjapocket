use super::*;

#[test]
fn branch_sprites_use_authored_art_and_shared_cpu_gpu_order() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins");
    for name in ["jpn-nijiiro", "akira-nijiiro", "pocket-simple"] {
        if !root.join(name).is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let skin = GameSkin::load(&root.join(name)).unwrap();
        assert!(skin.branch_bases.iter().all(Option::is_some), "{name}");
        assert!(skin.branch_texts.iter().all(Option::is_some), "{name}");
        for (from, to) in [(0, 1), (0, 2), (2, 0), (1, 2)] {
            for age in [0.0, 30.0, 110.0, 200.0, 600.0, 900.0] {
                let mut draws = Vec::new();
                skin.visit_lane_underlay_sprites_with_branch(
                    true,
                    1000.0,
                    [255; 3],
                    0.5,
                    3,
                    Some((from, to, age)),
                    |draw| {
                        draws.push(draw);
                        true
                    },
                );
                let base = draws
                    .iter()
                    .position(|d| (1600..=1602).contains(&(d.texture as u16)))
                    .unwrap();
                let gogo = draws
                    .iter()
                    .position(|d| d.texture == GameplaySpriteTexture::GogoLane)
                    .unwrap();
                let text = draws
                    .iter()
                    .position(|d| (1603..=1605).contains(&(d.texture as u16)))
                    .unwrap();
                assert!(
                    base < gogo && gogo < text,
                    "{name}: branch base -> GoGo -> branch text"
                );
                assert!(draws.iter().all(|d| (0.0..=1.0).contains(&d.opacity)));
                let mut pixels = vec![0; 960 * 540];
                for draw in draws {
                    assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels, 960, 540), draw));
                }
                if age >= 600.0 {
                    let mut texts = Vec::new();
                    skin.visit_branch_sprites(Some((from, to, age)), 0.5, true, |d| {
                        texts.push(d);
                        true
                    });
                    assert_eq!(texts.len(), 1);
                    assert_eq!(texts[0].texture as u16, 1603 + to as u16);
                    assert_eq!(texts[0].destination.1, skin.lane_pos.1 * 0.5);
                    assert_eq!(texts[0].opacity, 1.0);
                }
            }
        }
        let mut absent = 0;
        skin.visit_branch_sprites(None, 1.0, true, |_| {
            absent += 1;
            true
        });
        assert_eq!(absent, 0, "no branch label on an ordinary chart");
    }
}

#[test]
fn full_gauge_fire_uses_seven_50ms_cells_and_the_authored_anchor() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = GameSkin::load(&root).unwrap();
    assert!(skin.gauge_soul_fire_sprite(99.9, 1000.0, 1.0).is_none());
    for (time, column) in [(0.0, 0), (49.0, 0), (50.0, 1), (300.0, 6), (350.0, 0)] {
        let draw = skin.gauge_soul_fire_sprite(100.0, time, 0.5).unwrap();
        assert_eq!(draw.texture, GameplaySpriteTexture::GaugeSoulFire);
        assert_eq!(draw.source, (230 * column, 0, 230, 230));
        assert_eq!(draw.destination.0, skin.soul_fire_pos.0 * 0.5);
        let mut pixels = vec![0; 640 * 360];
        assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels, 640, 360), draw));
        assert!(pixels.iter().any(|p| *p != 0));
    }
}

#[test]
fn nijiiro_lua_wraps_keep_sampled_positions_without_inventing_velocity() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&root).unwrap();
    assert!(skin.background_up_script.is_some());
    let mut previous: Vec<GameplaySpriteDraw> = Vec::new();
    let mut wraps = 0;
    for tick in 0..400 {
        let mut commands = Vec::new();
        assert!(skin.write_gameplay_backdrop_sprites(
            1.0,
            tick as f64 * 16.0,
            0.0,
            false,
            120.0,
            |draw| {
                commands.push(draw);
                true
            },
        ));
        for (draw, old) in commands.iter().zip(&previous) {
            if draw.dynamic_texture_index == old.dynamic_texture_index
                && (draw.destination.0 - old.destination.0).abs() > 100.0
            {
                wraps += 1;
            }
            assert_eq!(
                draw.velocity,
                (0.0, 0.0),
                "Lua tile wraps/reordered commands must not extrapolate offscreen at tick {tick}"
            );
        }
        previous = commands;
    }
    assert!(
        wraps >= 3,
        "exercise multiple real Nijiiro scroll wraps: {wraps}"
    );
}

#[test]
fn lane_underlay_sprites_keep_gogo_before_independent_flashes_and_match_cpu_pixels() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = GameSkin::load(&root).unwrap();
    skin.lane_pos = (1.0, 2.0);
    skin.lane_sub = None;
    skin.lane = Some(Texture::solid(4, 2, 0xFF000000));
    skin.lane_gogo = Some(Texture::solid(4, 2, 0xFF000000));
    skin.lane_flashes = [
        Some(Texture::solid(4, 2, 0xFFFF0000)),
        Some(Texture::solid(4, 2, 0xFF0000FF)),
        Some(Texture::solid(4, 2, 0xFFFFFF00)),
    ];
    let mut draws = Vec::new();
    assert!(
        skin.visit_lane_underlay_sprites(true, 1000.0, [255, 191, 127], 1.0, 3, |draw| {
            draws.push(draw);
            true
        })
    );
    assert_eq!(
        draws.iter().map(|draw| draw.texture).collect::<Vec<_>>(),
        [
            GameplaySpriteTexture::LaneMainEdge,
            GameplaySpriteTexture::GogoLane,
            GameplaySpriteTexture::LaneFlashRed,
            GameplaySpriteTexture::LaneFlashBlue,
            GameplaySpriteTexture::LaneFlashHit
        ]
    );
    assert_eq!(
        draws[0].source,
        (0, 0, 4, 2),
        "opaque base uses the complete image, not an edge strip"
    );
    let mut actual = vec![0; 10 * 8];
    for draw in draws {
        assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut actual, 10, 8), draw));
    }
    let red = 0xFFFF0000;
    let blue = tja_render::blend_colors(red, 0, 0, 255, 191.0 / 255.0);
    let expected = tja_render::blend_colors(blue, 255, 255, 0, 127.0 / 255.0);
    assert_eq!(actual[2 * 10 + 1], expected);
    assert_eq!(actual[0], 0);
    skin.lane_flashes = [None, None, None];
    let mut count = 0;
    assert!(
        skin.visit_lane_underlay_sprites(false, 0.0, [255; 3], 1.0, 3, |_| {
            count += 1;
            true
        })
    );
    assert_eq!(
        count, 1,
        "only the opaque lane base remains when flash images are absent"
    );
    skin.lane = Some(Texture::solid(4, 2, 0x80000000));
    count = 0;
    skin.visit_lane_underlay_sprites(false, 0.0, [255; 3], 1.0, 3, |_| {
        count += 1;
        true
    });
    assert_eq!(count, 0, "translucent lanes must not be composed twice");
}

#[test]
fn nijiiro_dan_uses_its_authored_gauge_and_exam_threshold() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let song = tja_core::parse(
        "TITLE:QA\nCOURSE:Dan\nEXAM1:g,97,100,m\n#START\n#NEXTSONG First,,,x.ogg,0,0\n11,\n#END",
        "qa.tja",
        &std::collections::HashMap::new(),
        "ja",
    )
    .unwrap();
    let mut skin = GameSkin::load(&root).unwrap();
    skin.configure_gauge_for_course(&song.courses[0]);
    assert!(skin.has_dan_gauge());
    assert_eq!(skin.gauge_norma, 97.0);
    let mut commands = Vec::new();
    skin.visit_gauge_fill_sprites(98.0, 0.0, 1.0, |draw| {
        commands.push(draw);
        true
    });
    let clear = commands
        .iter()
        .find(|draw| draw.texture == GameplaySpriteTexture::GaugeClear)
        .unwrap();
    assert_eq!(clear.source.0, 672);
    assert_eq!(clear.source.2, 14);
}

#[test]
fn gauge_clear_band_yields_to_rainbow_only_at_full_gauge() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&root).unwrap();
    skin.format = crate::config::SkinFormat::Current;
    skin.gauge_type = tja_core::GaugeType::Normal;
    skin.gauge_norma = 80.0;
    skin.clear = Some(Texture::solid(4096, 4096, 0xFF00FF00));
    let bands = |skin: &GameSkin, gauge: f32| {
        let mut clear = false;
        let mut rainbow = false;
        skin.visit_gauge_fill_sprites(gauge, 0.0, 1.0, |draw| {
            match draw.texture {
                GameplaySpriteTexture::GaugeClear => clear = true,
                GameplaySpriteTexture::GaugeRainbow => rainbow = true,
                _ => {}
            }
            true
        });
        (clear, rainbow)
    };
    skin.gauge_rainbow = vec![Texture::solid(16, 16, 0xFFFF0000)];
    assert_eq!(bands(&skin, 99.9), (true, false));
    assert_eq!(bands(&skin, 100.0), (false, true));
    skin.gauge_rainbow = Vec::new();
    assert_eq!(bands(&skin, 100.0), (true, false));
    assert_eq!(bands(&skin, f32::NAN), (false, false));
}

#[test]
fn legacy_gauge_flash_and_dan_rainbow_follow_0_5_3() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&root).unwrap();
    let collect = |skin: &GameSkin, gauge: f32, time: f64| {
        let mut out = Vec::new();
        skin.visit_gauge_with_perfect(gauge, time, 1.0, 0, 0, |draw| {
            out.push(draw);
            true
        });
        out
    };
    let has_flash = |draws: &[GameplaySpriteDraw]| {
        draws
            .iter()
            .any(|d| d.texture == GameplaySpriteTexture::GaugeFlash)
    };
    // Non-dan: visible in the 365-531 ms window of its 532 ms cycle, only at 80-100%.
    assert!(collect(&skin, 90.0, 400.0)
        .iter()
        .any(|d| d.texture == GameplaySpriteTexture::GaugeFlash && d.opacity > 0.0));
    assert!(!has_flash(&collect(&skin, 90.0, 100.0)));
    assert!(!has_flash(&collect(&skin, 100.0, 400.0)));
    // The band's Songs fill: hidden before 745 counts (1490 ms), full at 2000 ms, 218/255 at 3564 ms (n=1782).
    assert_eq!(band_songs_opacity(0.0), 0.0);
    assert_eq!(band_songs_opacity(2000.0), 1.0);
    assert!((band_songs_opacity(3564.0) - 218.0 / 255.0).abs() < 1e-6);
    // Dan: no Flash, and the rainbow is drawn 22 px lower with its top 22 px cut (CAct演奏Drumsゲージ.cs:295-307).
    skin.course_is_dan = true;
    assert!(!has_flash(&collect(&skin, 90.0, 400.0)));
    let rainbow = collect(&skin, 100.0, 0.0)
        .into_iter()
        .find(|d| d.texture == GameplaySpriteTexture::GaugeRainbow)
        .unwrap();
    assert_eq!(rainbow.source.1, 22);
    assert_eq!(rainbow.destination.1, skin.gauge_pos.1 + 22.0);
}

#[test]
fn legacy_genre_band_shows_songs_over_the_tinted_template_by_phase() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&root).unwrap();
    let (gx, gy) = (skin.genre_pos.0 as usize, skin.genre_pos.1 as usize);
    let (w, h) = (gx + 320, gy + 40);
    let mut sample = |now: f64| {
        let mut px = vec![0u32; w * h];
        skin.draw_game_panel_labels(
            &mut super::Frame::new(&mut px, w, h),
            "",
            "段位道場",
            now,
            1.0,
        );
        // x=60 is opaque in both Template and Songs and left of the centred genre text (x≈121-169).
        px[(gy + 16) * w + gx + 60]
    };
    // Phase 0 (ct進行用 < 745): only the tinted template (CAct演奏パネル文字列.cs:118-132) shows.
    assert_eq!(sample(0.0), genre_panel_color("段位道場"));
    // Phase 2000 ms (ct進行用 = 1000): Songs.png at full opacity covers the tint, as in the 0.5.3 reference at 23.5 s.
    assert_eq!(sample(2000.0), 0xFFFF_FFFF);
}

#[test]
fn nijiiro_max_gauge_crossfades_authored_rainbow_before_the_line() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = GameSkin::load(&root).unwrap();
    assert_eq!(skin.gauge_rainbow.len(), 12);
    let unlit = skin.gauge_taiko_sprite_commands(79.9, [0; 4], 1.0)[3].unwrap();
    let lit = skin.gauge_taiko_sprite_commands(80.0, [0; 4], 1.0)[3].unwrap();
    assert_eq!(unlit.source.1, unlit.source.3);
    assert_eq!(lit.source.1, 0);
    let collect = |gauge, time| {
        let mut commands = Vec::new();
        assert!(skin.visit_gauge_fill_sprites(gauge, time, 1.0, |draw| {
            commands.push(draw);
            true
        }));
        commands
    };
    assert!(collect(99.9, 24.0)
        .iter()
        .all(|draw| draw.texture != GameplaySpriteTexture::GaugeRainbow));
    for (time, index, next, alpha) in [
        (0.0, 0, 1, 0.0),
        (24.0, 0, 1, 124.0 / 255.0),
        (50.0, 1, 2, 0.0),
        (599.0, 11, 0, 1.0),
    ] {
        let draws = collect(100.0, time);
        let rainbow = draws
            .iter()
            .filter(|draw| draw.texture == GameplaySpriteTexture::GaugeRainbow)
            .collect::<Vec<_>>();
        assert_eq!(rainbow.len(), 2);
        assert_eq!(rainbow[0].dynamic_texture_index, Some(index));
        assert_eq!(rainbow[1].dynamic_texture_index, Some(next));
        assert!((rainbow[1].opacity - alpha).abs() < 0.001);
        assert_eq!(
            draws.last().unwrap().texture,
            GameplaySpriteTexture::GaugeLine
        );
        let mut pixels = vec![0; 1280 * 720];
        for draw in draws {
            assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels, 1280, 720), draw));
        }
        assert!(pixels.iter().any(|&p| p != 0));
    }
}

#[test]
fn bundled_lane_frames_cover_flash_edges_without_invented_edge_strips() {
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets");
    for name in ["skins/jpn-nijiiro", "open-taiko"] {
        if !assets.join(name).is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let skin = GameSkin::load(&assets.join(name)).unwrap();
        if name == "skins/jpn-nijiiro" {
            // CSkin.cs 720p defaults: main ends at the frame's opaque row.
            assert_eq!(skin.lane_pos.1, 192.0);
            assert_eq!(skin.lane_sub_pos.1, 326.0);
            assert_eq!(
                skin.lane_pos.1 + skin.lane.as_ref().unwrap().height as f32,
                skin.taiko_frame_pos.1 + 186.0
            );
        }
        let border = skin.taiko_frame.as_ref().unwrap();
        let (x, y) = (0..border.height)
            .flat_map(|y| (0..border.width).map(move |x| (x, y)))
            .find(|&(x, y)| border.pixels[y * border.width + x] >> 24 == 255)
            .unwrap();
        let mut commands = Vec::new();
        assert!(
            skin.visit_lane_underlay_sprites(false, 0.0, [255, 0, 0], 1.0, 3, |command| {
                commands.push(command);
                true
            })
        );
        let red = commands
            .iter()
            .position(|command| command.texture == GameplaySpriteTexture::LaneFlashRed)
            .unwrap();
        let frame = commands
            .iter()
            .position(|command| command.texture == GameplaySpriteTexture::LaneFrame)
            .unwrap();
        assert!(red < frame);
        let width = skin.resolution.0 as usize;
        let height = skin.resolution.1 as usize;
        let mut pixels = vec![0xFF304050; width * height];
        for command in commands {
            assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels, width, height), command));
        }
        let px = skin.taiko_frame_pos.0 as usize + x;
        let py = skin.taiko_frame_pos.1 as usize + y;
        assert_eq!(
            pixels[py * width + px],
            border.pixels[y * border.width + x],
            "{name}: flash tinted the opaque frame"
        );
        let mut edges = Vec::new();
        skin.visit_lane_frame_sprites(1.0, 3, |command| {
            edges.push(command.texture);
            true
        });
        assert!(!edges.contains(&GameplaySpriteTexture::LaneMainEdge));
        assert!(!edges.contains(&GameplaySpriteTexture::LaneSubEdge));
    }
}

#[test]
fn original_kusudama_gpu_sprite_replay_matches_opaque_cpu_frame() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    if !root.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&root).unwrap();
    let before = skin.background_sprite_assets.len();
    skin.prepare_kusudama_sprite_assets(&root);
    assert_eq!(skin.background_sprite_assets.len() - before, 11);
    assert!(skin.background_sprite_assets[before..]
        .iter()
        .all(|asset| asset.texture.is_none()));
    for (note_id, start_time_ms, now_ms, outcome) in [
        (1, 0.0, 200.0, None),
        (1, 0.0, 600.0, None),
        (1, 0.0, 900.0, Some((true, 700.0))),
        (2, 2000.0, 2400.0, Some((false, 2200.0))),
    ] {
        let cue = Some(tja_render::KusudamaDraw {
            note_id,
            start_time_ms,
            now_ms,
            outcome,
        });
        let mut cpu = vec![0xFF30_3030; 1280 * 720];
        skin.draw_kusudama_script(
            &mut Frame::new(&mut cpu, 1280, 720),
            cue,
            2.0 / 3.0,
            80.0,
            true,
            180.0,
        );
        let mut commands = Vec::new();
        assert!(
            skin.visit_kusudama_sprites(cue, 2.0 / 3.0, 80.0, true, 180.0, |command| {
                commands.push(command);
                true
            })
        );
        assert!(!commands.is_empty());
        let mut gpu = vec![0xFF30_3030; 1280 * 720];
        for command in commands {
            assert_eq!(command.texture, GameplaySpriteTexture::KusudamaLua);
            assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut gpu, 1280, 720), command));
        }
        assert!(cpu == gpu, "opaque host replay differs at {now_ms}ms");
    }
}

fn cell_sheet(columns: usize, rows: usize, cell: usize) -> Texture {
    let mut pixels = vec![0; columns * rows * cell * cell];
    for row in 0..rows {
        for column in 0..columns {
            let color = 0xFF00_0000 | (((column + 1) as u32) << 8) | ((row + 1) as u32);
            for y in 0..cell {
                for x in 0..cell {
                    pixels[(row * cell + y) * columns * cell + column * cell + x] = color;
                }
            }
        }
    }
    Texture::from_argb(columns * cell, rows * cell, pixels)
}

fn pixel(frame: &Frame<'_>, x: usize, y: usize) -> u32 {
    frame.pixels[y * frame.width + x]
}

#[test]
fn roll_sprites_draw_head_body_tail_horizontally() {
    let texture = cell_sheet(13, 4, 4);
    let mut pixels = vec![0; 32 * 12];
    let mut frame = Frame::new(&mut pixels, 32, 12);
    assert!(draw_roll_sprites(
        &mut frame,
        &texture,
        roll_columns(NoteType::Roll).unwrap(),
        4,
        4,
        2,
        (2.0, 2.0),
        (14.0, 2.0),
        1.0,
    ));
    assert_eq!(pixel(&frame, 3, 3), 0xFF00_0603); // head, col 5, row 2
    assert_eq!(pixel(&frame, 10, 3), 0xFF00_0701); // body, col 6, row 0
    assert_eq!(pixel(&frame, 18, 3), 0xFF00_0803); // tail, col 7, row 2
}

#[test]
fn roll_anchors_match_opentaiko_integer_rounding() {
    assert_eq!(
        opentaiko_roll_body_center((3.0, 4.0), (14.0, 7.0), (4.0, 4.0)),
        (10.0, 7.0)
    );
    assert_eq!(
        opentaiko_roll_tail_center((14.0, 7.0), (4.0, 4.0), 0.0),
        (18.0, 9.0)
    );
    assert_eq!(
        opentaiko_roll_tail_center((14.0, 7.0), (4.0, 4.0), -45.0),
        (17.0, 10.0)
    );
}

#[test]
fn roll_body_mirrors_source_like_opentaiko_flip_x() {
    let cell = 4;
    let mut pixels = Vec::with_capacity(cell * cell);
    for y in 0..cell {
        for x in 0..cell {
            pixels.push(0xFF00_0000 | (((x + 1) as u32) << 16) | (((y + 1) as u32) << 8));
        }
    }
    let texture = Texture::from_argb(cell, cell, pixels);
    let mut output = vec![0; 16 * 12];
    let mut frame = Frame::new(&mut output, 16, 12);
    assert!(draw_roll_cell_rotated(
        RollCell {
            frame: &mut frame,
            texture: &texture,
            column: 0,
            row: 0,
            cell_w: cell,
            cell_h: cell,
        },
        (8.0, 6.0),
        (8.0, 4.0),
        0.0,
        true,
    ));
    assert_eq!(pixel(&frame, 4, 6), 0xFF04_0300);
    assert_eq!(pixel(&frame, 11, 6), 0xFF01_0300);
}

#[test]
fn roll_tail_uses_the_angled_endpoint_transform() {
    let texture = cell_sheet(13, 4, 4);
    let mut pixels = vec![0; 40 * 28];
    let mut frame = Frame::new(&mut pixels, 40, 28);
    assert!(draw_roll_sprites(
        &mut frame,
        &texture,
        roll_columns(NoteType::Roll).unwrap(),
        4,
        4,
        1,
        (4.0, 4.0),
        (16.0, 12.0),
        1.0,
    ));
    assert_eq!(pixel(&frame, 5, 5), 0xFF00_0602); // head frame
    assert_eq!(pixel(&frame, 12, 10), 0xFF00_0701); // rotated body center
    assert_eq!(pixel(&frame, 20, 15), 0xFF00_0802);
}

#[test]
fn background_clock_keeps_elapsed_time_after_stalls_without_rewinding_its_epoch() {
    let mut last = None;
    assert_eq!(background_delta_seconds(1000.0, &mut last), 0.0);
    assert_eq!(background_delta_seconds(1350.0, &mut last), 0.35);
    assert_eq!(background_delta_seconds(1300.0, &mut last), 0.0);
    assert_eq!(last, Some(1350.0));
    assert_eq!(background_delta_seconds(f64::NAN, &mut last), 0.0);
    assert_eq!(background_delta_seconds(f64::INFINITY, &mut last), 0.0);
    assert_eq!(last, Some(1350.0));
    assert_eq!(background_delta_seconds(1400.0, &mut last), 0.05);
}

#[test]
fn balloon_and_kusudama_draw_two_cell_sources() {
    let notes = cell_sheet(13, 4, 4);
    let kusu = cell_sheet(2, 4, 4);
    let mut pixels = vec![0; 24 * 12];
    let mut frame = Frame::new(&mut pixels, 24, 12);
    assert!(draw_roll_cell(
        RollCell {
            frame: &mut frame,
            texture: &notes,
            column: 11,
            row: 1,
            cell_w: 4,
            cell_h: 4,
        },
        2,
        2.0,
        2.0,
        1.0
    ));
    assert_eq!(pixel(&frame, 2, 2), 0xFF00_0C02);
    assert_eq!(pixel(&frame, 9, 2), 0xFF00_0D02);

    assert!(draw_roll_cell(
        RollCell {
            frame: &mut frame,
            texture: &kusu,
            column: 0,
            row: 3,
            cell_w: 4,
            cell_h: 4,
        },
        2,
        12.0,
        2.0,
        1.0
    ));
    assert_eq!(pixel(&frame, 12, 2), 0xFF00_0104);
    assert_eq!(pixel(&frame, 19, 2), 0xFF00_0204);
}

#[test]
fn fuse_roll_uses_zero_based_three_cell_strip() {
    let texture = cell_sheet(3, 4, 4);
    let mut pixels = vec![0; 32 * 12];
    let mut frame = Frame::new(&mut pixels, 32, 12);
    assert!(draw_roll_sprites(
        &mut frame,
        &texture,
        roll_columns(NoteType::FuseRoll).unwrap(),
        4,
        4,
        2,
        (2.0, 2.0),
        (14.0, 2.0),
        1.0,
    ));
    assert_eq!(pixel(&frame, 3, 3), 0xFF00_0103);
    assert_eq!(pixel(&frame, 10, 3), 0xFF00_0201);
    assert_eq!(pixel(&frame, 18, 3), 0xFF00_0303);
}

#[test]
fn note_columns_match_notes_manager() {
    assert_eq!(note_column(NoteType::Don), 1);
    assert_eq!(note_column(NoteType::Kat), 2);
    assert_eq!(note_column(NoteType::DonBig), 3);
    assert_eq!(note_column(NoteType::KatBig), 4);
    assert_eq!(note_column(NoteType::Roll), 5);
    assert_eq!(note_column(NoteType::Balloon), 11);
    assert_eq!(note_column(NoteType::Mine), 0);
    assert_eq!(note_column(NoteType::Kadon), 0);
    assert_eq!(note_column(NoteType::Adlib), 0);
    assert_eq!(note_column(NoteType::Kusudama), 0);
}

#[test]
fn judge_popup_uses_reference_timing() {
    let (start_move, start_opacity) = judge_animation_values(0.0);
    assert!((start_move + 1.0).abs() < f32::EPSILON);
    assert_eq!(start_opacity, 1.0);

    let (fade_start_move, fade_start_opacity) = judge_animation_values(360.0);
    assert!(fade_start_move < 0.0);
    assert_eq!(fade_start_opacity, 1.0);

    let (end_move, end_opacity) = judge_animation_values(410.0);
    assert!(end_move.abs() < f32::EPSILON);
    assert_eq!(end_opacity, 0.0);
}

#[test]
fn queued_judgements_keep_all_five_rows_jpos_and_integer_counter_opacity() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko");
    if !root.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = GameSkin::load(&root).unwrap();
    skin.format = crate::config::SkinFormat::Current;
    skin.judge = Some(Texture::solid(5, 35, 0xFFFFFFFF));
    skin.judge_pos = (100.0, 200.0);
    skin.judge_move = (10.0, 20.0);
    let mut scene = tja_render::SceneState::empty();
    scene.judge_position_offset = (40.0, -5.0);
    scene.judge_popups = (0..5)
        .map(|row| tja_render::JudgePopupDraw {
            row,
            elapsed_ms: 361.9,
        })
        .collect();
    let mut commands = Vec::new();
    assert!(
        skin.visit_judgement_sprites(&scene, Some((2, 0.0)), 0.5, |command| {
            commands.push(command);
            true
        })
    );
    assert_eq!(
        commands.len(),
        5,
        "queued judges replace the latest-only compatibility field"
    );
    let progress = 361.0f32 / 410.0;
    let offset = -(1.0 - progress).powi(3);
    for (row, command) in commands.iter().enumerate() {
        assert_eq!(command.source, (0, row * 7, 5, 7));
        assert_eq!(command.opacity, 249.0 / 255.0);
        assert!((command.destination.0 - (140.0 + 10.0 * offset) * 0.5).abs() < 0.00001);
        assert!((command.destination.1 - (195.0 + 20.0 * offset) * 0.5).abs() < 0.00001);
    }
    assert!(!skin.visit_judgement_sprites(&scene, None, 1.0, |_| false));
    skin.format = crate::config::SkinFormat::OpenTaiko05;
    let mut count = 0;
    assert!(skin.visit_judgement_sprites(&scene, None, 1.0, |_| {
        count += 1;
        true
    }));
    assert_eq!(
        count, 4,
        "a legacy sheet without mine art does not disable hardware rendering"
    );
}

#[test]
fn senote_rows_match_open_taiko_defaults() {
    assert_eq!(
        senote_source(NoteType::Don, None),
        Some((SenoteSheet::Main, 0))
    );
    assert_eq!(
        senote_source(NoteType::Kat, None),
        Some((SenoteSheet::Main, 3))
    );
    assert_eq!(
        senote_source(NoteType::Don, Some(2)),
        Some((SenoteSheet::Main, 2))
    );
    assert_eq!(
        senote_source(NoteType::Kadon, None),
        Some((SenoteSheet::Extension, 0))
    );
    assert_eq!(
        senote_source(NoteType::Mine, None),
        Some((SenoteSheet::Extension, 1))
    );
    assert_eq!(
        senote_source(NoteType::FuseRoll, None),
        Some((SenoteSheet::Extension, 2))
    );
    assert_eq!(
        senote_source(NoteType::Kusudama, None),
        Some((SenoteSheet::Extension, 3))
    );
    assert_eq!(senote_source(NoteType::Adlib, None), None);
}

#[test]
fn gogo_lane_reveal_matches_reference_steps() {
    assert_eq!(gogo_lane_reveal(0.0), (0.2, 54.0));
    assert_eq!(gogo_lane_reveal(90.0), (0.4, 40.0));
    assert_eq!(gogo_lane_reveal(108.0), (0.6, 26.0));
    assert_eq!(gogo_lane_reveal(126.0), (0.8, 13.0));
    assert_eq!(gogo_lane_reveal(324.0), (1.0, 0.0));
}

#[test]
fn gogo_lane_entry_offset_is_not_rescaled_by_the_artwork_height() {
    if !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko")
        .is_dir()
    {
        eprintln!("skip: open-taiko skin is not present");
        return;
    }
    let mut skin = GameSkin::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko"),
    )
    .unwrap();
    for height in [130, 195, 260] {
        skin.lane_gogo = Some(Texture::solid(2, height, 0xFFFFFFFF));
        skin.lane = Some(Texture::solid(2, height, 0xFF000000));
        skin.visit_lane_underlay_sprites(true, 0.0, [0; 3], 0.5, 3, |draw| {
            if draw.texture == GameplaySpriteTexture::GogoLane {
                assert_eq!(draw.destination.1, (skin.lane_pos.1 + 54.0) * 0.5);
            }
            true
        });
    }
}

#[test]
fn gogo_character_entry_starts_at_frame_zero_after_a_long_normal_frame() {
    if !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro")
        .is_dir()
    {
        eprintln!("skip: jpn-nijiiro skin is not present");
        return;
    }
    let mut skin = GameSkin::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro"),
    )
    .unwrap();
    let mut pixels = vec![0; 1280 * 720];
    skin.draw_game_chara_with_max(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        0.0,
        120.0,
        false,
        false,
        false,
    );
    skin.draw_game_chara_with_max(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        1500.0,
        120.0,
        false,
        true,
        false,
    );
    assert_eq!(skin.chara.as_ref().unwrap().gogo_intro.unwrap().0, 0.0);
}

#[test]
fn note_animation_rows_follow_open_taiko_combo_thresholds() {
    assert_eq!(note_animation_row(true, 4, 49, 1, None), 0);
    assert_eq!(note_animation_row(true, 4, 50, 1, Some(663.0)), 0);
    assert_eq!(note_animation_row(true, 4, 50, 1, Some(664.0)), 1);
    assert_eq!(note_animation_row(true, 4, 50, 2, Some(700.0)), 0);
    assert_eq!(note_animation_row(true, 4, 150, 1, None), 1);
    assert_eq!(note_animation_row(true, 4, 150, 2, None), 0);
    assert_eq!(note_animation_row(true, 4, 300, 3, Some(663.0)), 1);
    assert_eq!(note_animation_row(true, 4, 300, 3, Some(664.0)), 2);
    assert_eq!(note_animation_row(false, 4, 300, 3, Some(900.0)), 0);
}
