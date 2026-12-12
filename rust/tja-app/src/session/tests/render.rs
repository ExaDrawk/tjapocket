use super::super::*;

#[test]
fn raster_lane_keeps_the_opening_curtain_above_its_effects() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n1212,\n#END",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    game.training.enabled = true;
    let entering = |game: &Session| {
        serde_json::from_str::<serde_json::Value>(&game.training_state()).unwrap()["entering"]
            .as_bool()
            .unwrap()
    };
    assert!(
        entering(&game),
        "training UI must stay hidden before the first gameplay frame"
    );
    let mut snapshot = game.render_snapshot(1280, 720);
    assert!(
        entering(&game),
        "training UI must stay hidden behind the opening curtain"
    );
    game.fifo_start_epoch = Some(Instant::now() - std::time::Duration::from_millis(801));
    assert!(
        !entering(&game),
        "training UI becomes available when the curtain finishes"
    );
    game.fifo_start = None;
    game.fifo_start_epoch = None;
    assert!(
        !entering(&game),
        "skins without a curtain need no artificial delay"
    );
    game.fifo_start = tja_skin::song_loading::FifoStart::load(&root).ok();
    let mut out = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    for time in [0.0, 400.0, 799.0] {
        snapshot.fifo_counter_ms = time;
        let count = game
            .write_dynamic_overlay_sprites(&snapshot, &mut out)
            .unwrap();
        let slots = out[..count * NOTE_SPRITE_STRIDE]
            .as_chunks::<NOTE_SPRITE_STRIDE>()
            .0
            .iter()
            .map(|c| c[0] as u16)
            .collect::<Vec<_>>();
        let first = slots
            .iter()
            .position(|&slot| (160..=164).contains(&slot))
            .expect("raster path must include entrance curtain");
        assert!(
            slots[first..].iter().all(|slot| (160..=164).contains(slot)),
            "curtain must be topmost"
        );
    }
    snapshot.fifo_counter_ms = 3580.0;
    let count = game
        .write_dynamic_overlay_sprites(&snapshot, &mut out)
        .unwrap();
    assert!(out[..count * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .all(|c| !(160..=164).contains(&(c[0] as u16))));
}

#[test]
fn gogo_hardware_order_places_fire_below_chips_and_splash_below_score() {
    use tja_skin::GameplaySpriteTexture as T;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n1111,\n#GOGOEND\n#END",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    game.report_played(4800);
    let snapshot = game.render_snapshot(1280, 720);
    let mut buffer = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let count = game
        .write_hardware_sprites(&snapshot, &mut buffer, false, false)
        .unwrap();
    let slots = buffer[..count * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .map(|command| command[0] as u16)
        .collect::<Vec<_>>();
    let at = |kind: T| slots.iter().position(|&slot| slot == kind as u16).unwrap();
    let chip = buffer[..count * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .position(|command| command[0] == T::Notes as u16 as f32 && command[3] > 0.0)
        .unwrap();
    assert!(at(T::GaugeBase) < at(T::GogoFire));
    assert!(
        at(T::Notes) < at(T::GogoFire),
        "the zero-cell judge frame precedes fire"
    );
    assert!(at(T::GogoFire) < chip);
    assert!(chip < at(T::TaikoHud));
    assert!(at(T::TaikoHud) < at(T::TaikoDonFlash));
    assert!(at(T::TaikoDonFlash) < at(T::Score));
    assert!(at(T::TaikoHud) < at(T::GogoSplash));
    assert!(at(T::GogoSplash) < at(T::Score));
    assert_eq!(
        slots
            .iter()
            .filter(|&&slot| slot == T::GogoSplash as u16)
            .count(),
        6
    );
    let mut flight = snapshot.clone();
    let scene = std::sync::Arc::make_mut(&mut flight.scene);
    scene.flying_notes.push(tja_render::FlyingNoteDraw {
        elapsed_ms: 120.0,
        column: 3,
    });
    scene.firework_flights.push(tja_render::FlyingNoteDraw {
        elapsed_ms: 120.0,
        column: 3,
    });
    let flight_count = game
        .write_hardware_sprites(&flight, &mut buffer, false, false)
        .unwrap();
    let commands = buffer[..flight_count * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .collect::<Vec<_>>();
    let firework = commands
        .iter()
        .rposition(|c| c[0] == T::Fireworks as u16 as f32)
        .unwrap();
    let flying_note = commands
        .iter()
        .position(|c| c[0] == T::Notes as u16 as f32 && c[4] == 390.0)
        .unwrap();
    assert!(
        firework < flying_note,
        "the face of the big flying note must cover its firework trail"
    );
    let count = game
        .write_dynamic_overlay_sprites(&snapshot, &mut buffer)
        .unwrap();
    assert!(buffer[..count * NOTE_SPRITE_STRIDE].as_chunks::<NOTE_SPRITE_STRIDE>().0.iter()
        .all(|command| ![T::GogoFire as u16, T::GogoSplash as u16, T::TaikoDonFlash as u16, T::TaikoKaFlash as u16].contains(&(command[0] as u16))),
        "separate raster mode keeps these effects inside the lane to preserve gauge/note/score ordering");
}

#[test]
fn render_context_uses_live_tempo_during_an_empty_delay_with_lead_in() {
    let mut game = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n0000,\n#BPMCHANGE 240\n#DELAY 1\n0000,\n#END\n",
        "",
        None,
        None,
        None,
        500.0,
    )
    .unwrap();
    assert_eq!(game.render_snapshot(1280, 720).bpm, 120.0);
    game.report_played(119_999); // chart time just before 2000ms
    assert_eq!(game.render_snapshot(1280, 720).bpm, 120.0);
    game.report_played(120_000); // tempo change, before the delayed next measure
    assert_eq!(game.render_snapshot(1280, 720).bpm, 240.0);
    assert_eq!(
        game.engine.course().bpm,
        120.0,
        "base metadata must not masquerade as live tempo"
    );
}

#[test]
fn lane_underlay_wire_keeps_frame_and_flashes_below_notes_in_both_modes() {
    use tja_skin::GameplaySpriteTexture as T;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n1200,\n#END\n",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    game.skin.as_mut().unwrap().taiko_frame = Some(tja_render::Texture::solid(2, 2, 0xFF123456));
    game.tap(true);
    let mut sample = game.render_snapshot(1280, 720);
    Arc::make_mut(&mut sample.scene).gogo = true;
    sample.gogo_elapsed_ms = 1000.0;
    let mut buffer = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    for separate in [false, true] {
        let count = if separate {
            game.write_dynamic_overlay_sprites(&sample, &mut buffer)
        } else {
            game.write_hardware_sprites(&sample, &mut buffer, false, false)
        }
        .unwrap();
        let slots = buffer[..count * NOTE_SPRITE_STRIDE]
            .as_chunks::<NOTE_SPRITE_STRIDE>()
            .0
            .iter()
            .map(|command| command[0] as u16)
            .collect::<Vec<_>>();
        let index = |texture: T| {
            slots
                .iter()
                .position(|&slot| slot == texture as u16)
                .unwrap()
        };
        assert!(index(T::GogoLane) < index(T::LaneFlashRed));
        assert!(index(T::LaneFlashRed) < index(T::LaneFlashHit));
        assert!(index(T::LaneFlashHit) < index(T::LaneFrame));
        if separate {
            assert!(!slots.contains(&(T::Notes as u16)));
        } else {
            assert!(index(T::LaneFrame) < index(T::Notes));
        }
    }
}

#[test]
fn lane_flash_counter_uses_integer_opacity_and_one_terminal_frame() {
    let mut ended = false;
    assert_eq!(lane_flash_opacity(0.0, f64::NEG_INFINITY, &mut ended), 0);
    assert_eq!(lane_flash_opacity(-1.0, 0.0, &mut ended), 0);
    for (time, opacity) in [
        (0.0, 255),
        (50.0, 255),
        (50.9, 255),
        (51.0, 252),
        (75.0, 191),
        (99.0, 130),
        (100.0, 127),
    ] {
        assert_eq!(lane_flash_opacity(time, 0.0, &mut ended), opacity);
    }
    assert!(ended);
    assert_eq!(lane_flash_opacity(101.0, 0.0, &mut ended), 0);
    ended = false;
    assert_eq!(
        lane_flash_opacity(500.0, 0.0, &mut ended),
        127,
        "a skipped frame still presents the terminal value once"
    );
    assert_eq!(lane_flash_opacity(501.0, 0.0, &mut ended), 0);
}

#[test]
fn lane_flash_inputs_keep_independent_colors_and_success_only_yellow() {
    let mut game = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1200,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    assert_eq!(game.tap(true), Some(Judge::Perfect));
    assert_eq!(
        game.render_snapshot(1280, 720).scene.lane_flash_opacity,
        [255, 0, 255]
    );
    game.report_played(3600);
    assert_eq!(game.tap(false), None, "empty Ka must still flash blue");
    assert_eq!(
        game.render_snapshot(1280, 720).scene.lane_flash_opacity,
        [191, 255, 191]
    );
    game.report_played(4800);
    assert_eq!(
        game.render_snapshot(1280, 720).scene.lane_flash_opacity,
        [127, 255, 127]
    );
    game.report_played(4848);
    assert_eq!(
        game.render_snapshot(1280, 720).scene.lane_flash_opacity,
        [0, 255, 0]
    );
    let mut bad = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    bad.report_played(4320);
    assert_eq!(bad.tap(true), Some(Judge::Bad));
    assert_eq!(
        bad.render_snapshot(1280, 720).scene.lane_flash_opacity,
        [255, 0, 0]
    );
}
