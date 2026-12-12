use super::super::*;
use super::{bgm, CHART};

#[test]
fn lead_in_plays_don_and_ka_immediately_without_starting_bgm() {
    for don in [true, false] {
        let sound = DecodedAudio {
            samples: vec![0.5, 0.25, -0.25, -0.5],
            channels: 1,
            sample_rate: 48000,
        };
        let mut session = Session::new(
            CHART,
            "",
            Some(bgm()),
            Some(sound.clone()),
            Some(sound),
            1000.0,
        )
        .unwrap();
        assert_eq!(session.tap(don), None);
        let mut out = [0i16; 8];
        session.fill(&mut out);
        assert_eq!(
            out,
            [8191, 8191, 4095, 4095, -4095, -4095, -8191, -8191],
            "lead-in must delay only BGM, not the player's drum sound"
        );
        assert_eq!(session.mixer.bgm_frame(), 0);
        assert_eq!(session.mixer.output_frame(), 4);
        let mut silence = vec![0; (48000 - 4) * 2];
        session.fill(&mut silence);
        assert!(silence.iter().all(|sample| *sample == 0));
        assert_eq!(session.mixer.bgm_frame(), 0);
        session.fill(&mut out);
        assert_eq!(
            out, [3276; 8],
            "the completed lead-in hit must not replay when BGM starts"
        );
        assert_eq!(session.mixer.bgm_frame(), 4);
        assert_eq!(session.clock.written_frames(), session.mixer.output_frame());
        assert_eq!(session.mixer.se_mixed_frames(), 4);
    }
}

#[test]
fn lead_in_keeps_time_negative_before_audio() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 2000.0).unwrap();
    let mut out = vec![0i16; 4800]; // 2400 frames = 50ms
    session.fill(&mut out);
    session.report_played(1200); // half of what was written
    assert!(
        session.now_ms() < 0.0,
        "played during lead-in should be negative"
    );
    assert!(out.iter().all(|v| *v == 0), "lead-in is silent");
}

#[test]
fn pcm_starts_bgm_at_write_head_zero_even_when_playback_head_lags() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 5.0).unwrap();
    let mut out = vec![0i16; 256 * 2]; // 256 frames; lead-in ends at frame 240
    assert_eq!(session.fill(&mut out), 256);
    assert!(out[..240 * 2].iter().all(|sample| *sample == 0));
    assert!(out[240 * 2..].iter().any(|sample| *sample != 0));
    assert_eq!(session.clock.played_frames(), 0);
    assert_eq!(session.mixer.bgm_frame(), 16);
}

#[test]
fn balloon_character_is_drawn_before_the_post_note_taiko_panel() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let root = std::env::temp_dir().join(format!("balloon-occlusion-{}", std::process::id()));
    let character = root.join("Graphics/11_Characters/0");
    std::fs::create_dir_all(character.join("Balloon_Breaking")).unwrap();
    std::fs::create_dir_all(root.join("Graphics/5_Game/6_Taiko")).unwrap();
    std::fs::write(root.join("SkinConfig.ini"),"Game_Chara_Bounds=0,191,349,130\nGame_Taiko_Background_X=0\nGame_Taiko_Background_Y=191\nGame_Taiko_X=0\nGame_Taiko_Y=191\n").unwrap();
    std::fs::write(
        character.join("CharaConfig.txt"),
        "Game_Chara_Balloon_Delay=0\n",
    )
    .unwrap();
    std::fs::copy(
        source.join("Graphics/5_Game/Notes.png"),
        root.join("Graphics/5_Game/Notes.png"),
    )
    .unwrap();
    std::fs::copy(
        source.join("Graphics/5_Game/12_Lane/Background_Main.png"),
        character.join("Balloon_Breaking/0.png"),
    )
    .unwrap();
    std::fs::copy(
        source.join("Graphics/5_Game/6_Taiko/1P_Background.png"),
        root.join("Graphics/5_Game/6_Taiko/1P_Background.png"),
    )
    .unwrap();
    let layout = std::fs::read_to_string(source.join("TjaPocketGameplay.ini")).unwrap();
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n#END\n",
        &layout,
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    let mut snapshot = session.render_snapshot(1280, 720);
    snapshot.t = 500.0;
    snapshot.fifo_counter_ms = 1000.0;
    Arc::make_mut(&mut snapshot.scene).taiko_pad_brightness = [8, 8, 0, 0];
    Arc::make_mut(&mut snapshot.scene).balloon_actor = Some(tja_render::BalloonActorDraw {
        kind: tja_core::NoteType::Balloon,
        phase: 0,
        elapsed_ms: 50.0,
        entry_elapsed_ms: 500.0,
        position_offset: (0.0, 0.0),
    });
    let mut renderer = GameplayRenderer::new(Some(&root));
    let skin = renderer.skin.as_mut().unwrap();
    skin.taiko_don = Some(tja_render::Texture::solid(698, 130, 0xFFFF0000));
    skin.set_gameplay_actor_state(&snapshot.scene);
    let mut actor = vec![0; 1280 * 720];
    skin.draw_gameplay_characters(
        &mut Frame::new(&mut actor, 1280, 720),
        1.0,
        500.0,
        0.0,
        false,
        120.0,
        false,
    );
    let mut pixels = vec![0; actor.len()];
    renderer.render(&mut pixels, 1280, 720, &snapshot);
    let overlap = (191..321)
        .flat_map(|y| (0..349).map(move |x| y * 1280 + x))
        .filter(|&i| actor[i] == 0xFF253D49)
        .collect::<Vec<_>>();
    assert!(
        !overlap.is_empty(),
        "fixture must overlap the opaque TaikoHud"
    );
    // CActImplCharacter.cs:456-593: the character is drawn before the Mtaiko HUD, so the
    // opaque post-note panel covers it where they overlap.
    assert!(
        overlap.iter().all(|&i| pixels[i] != 0xFF253D49),
        "the post-note panel is drawn after the balloon character"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn external_drums_bypass_queued_bgm_without_double_playback_and_fallback_is_audible() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 0.1\n1,\n#END\n";
    let se = DecodedAudio {
        samples: vec![0.5; 480],
        channels: 1,
        sample_rate: 48_000,
    };
    let mut song = bgm();
    song.samples.fill(0.0);
    let mut s = Session::new(chart, "", Some(song), Some(se), None, 0.0).unwrap();
    assert!(
        s.drum_samples().is_none(),
        "incomplete banks retain PCM output"
    );
    s.set_external_drums(true);
    s.fill(&mut [0; 20_000]);
    s.report_played(4_800);
    s.input_event_at_nanos_with_audio_head(InputKind::DonLeft, 100_000_000, 100_000_000, 4_800);
    assert_eq!(s.result().perfect, 1);
    let mut commands = [0.0; 256];
    assert_eq!(s.drain_drum_requests(&mut commands), 1);
    assert_eq!(&commands[..4], &[0.0, 1.0, 0.0, 100_000_000.0]);
    assert_eq!(
        s.drain_drum_requests(&mut commands),
        0,
        "each request drains once"
    );
    let mut pcm = [0; 8];
    s.fill(&mut pcm);
    assert_eq!(pcm, [0; 8], "drum must not also enter the BGM queue");
    crate::input_delivery::InputDelivery::DrumFallback {
        don: true,
        gain: 1.0,
    }
    .apply(&mut s);
    s.fill(&mut pcm);
    assert!(
        pcm[0] > 8000,
        "a rejected platform voice must retain the mixer fallback"
    );
}

#[test]
fn external_drums_preserve_balloon_final_hit_replacement_and_capacity_fallback() {
    let chart = "BPM:120\nCOURSE:Oni\nBALLOON:1\n#START\n7008,\n#END\n";
    let se = DecodedAudio {
        samples: vec![0.5; 480],
        channels: 1,
        sample_rate: 48_000,
    };
    let mut s = Session::new(chart, "", Some(bgm()), Some(se.clone()), None, 0.0).unwrap();
    s.se_balloon = Some(Arc::new(se));
    s.set_external_drums(true);
    s.tap_at_ms(0.0, true);
    assert!(
        s.drum_requests.is_empty(),
        "pop replaces the final Don on both output paths"
    );
    assert_eq!(s.result().roll_hits, 1);
    for _ in 0..65 {
        s.play_drum_sound(true, true);
    }
    assert_eq!(
        s.drum_requests.len(),
        64,
        "queue stays bounded without dropping excess hits"
    );
    let mut pcm = [0; 8];
    s.fill(&mut pcm);
    assert!(pcm[0] > 8000, "overflow retains the ordinary PCM path");
}

#[test]
fn hit_se_starts_at_the_next_unqueued_pcm_frame() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 0.1\n1,\n#END\n";
    let se = DecodedAudio {
        samples: vec![0.5; 480],
        channels: 1,
        sample_rate: 48_000,
    };
    let mut session = Session::new(chart, "", Some(bgm()), Some(se), None, 0.0).unwrap();
    let mut queued = vec![0i16; 20_000]; // 10k frames queued to the device
    session.fill(&mut queued);
    session.report_played(4_800); // leave a deliberately large device queue
    assert_eq!(session.clock.buffered_frames(), 5_200);
    assert_eq!(session.tap_at_ms(100.0, true), Some(Judge::Perfect));

    let mut next_block = [0i16; 8];
    session.fill(&mut next_block);
    assert!(
        next_block[0] > 8_000,
        "SE should be mixed into the first frame of the next unqueued block: {next_block:?}"
    );
}

#[test]
fn repeated_hits_share_decoded_effect_samples() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n";
    let se = DecodedAudio {
        samples: vec![0.5; 480],
        channels: 1,
        sample_rate: 48_000,
    };
    let mut session = Session::new(chart, "", Some(bgm()), Some(se), None, 0.0).unwrap();
    let samples_ptr = session.se_don.as_ref().unwrap().samples.as_ptr();
    assert_eq!(Arc::strong_count(session.se_don.as_ref().unwrap()), 1);

    session.tap_at_ms(0.0, true);
    session.tap_at_ms(1.0, true);

    let don = session.se_don.as_ref().unwrap();
    assert_eq!(don.samples.as_ptr(), samples_ptr);
    assert_eq!(
        Arc::strong_count(don),
        3,
        "each active voice shares the cached PCM"
    );
    assert_eq!(session.se_triggers, 2);
}

#[test]
fn notes_flow_through_renderer_once_playhead_reaches_them() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    session.report_played(48_000 * 3);
    let mut px = vec![0u32; 640 * 360];
    session.render(&mut px, 640, 360);
    assert!(px.iter().any(|p| *p != 0), "frame has content");
}

#[test]
fn untouched_lane_has_no_startup_hit_effect() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    let snapshot = session.render_snapshot(1920, 1080);
    assert!(snapshot.scene.hit_effects.is_empty());
    assert!(snapshot.scene.hit_effect_elapsed_ms < 0.0);
}

#[test]
fn note_viewport_culling_keeps_crossing_rolls_and_gameplay_state() {
    let layout = GameplayLayout::default();
    let offscreen_note = SkinNote {
        kind: tja_core::NoteType::Don,
        x: 3_000.0,
        y: layout.note_y,
        fixed_senote: None,
        roll_tint: 0xFFFF_FFFF,
        roll_tail: None,
        roll_body_visible: false,
        start_ms: 0.0,
        end_ms: 0.0,
        velocity: (0.0, 0.0),
    };
    assert!(!skin_note_intersects_view(
        &offscreen_note,
        &layout,
        None,
        1.0
    ));
    let crossing_roll = SkinNote {
        kind: tja_core::NoteType::Roll,
        x: layout.resolution_x + 100.0,
        y: layout.note_y,
        fixed_senote: None,
        roll_tint: 0xFFFF_FFFF,
        roll_tail: Some((layout.resolution_x - 200.0, layout.note_y)),
        roll_body_visible: true,
        start_ms: 0.0,
        end_ms: 0.0,
        velocity: (0.0, 0.0),
    };
    assert!(skin_note_intersects_view(
        &crossing_roll,
        &layout,
        None,
        1.0
    ));
    let active_balloon = SkinNote {
        kind: tja_core::NoteType::Balloon,
        x: 3_000.0,
        y: layout.note_y,
        fixed_senote: None,
        roll_tint: 0xFFFF_FFFF,
        roll_tail: None,
        roll_body_visible: true,
        start_ms: 500.0,
        end_ms: 1_500.0,
        velocity: (0.0, 0.0),
    };
    let (balloon_x, balloon_y) = skin_note_origin(&active_balloon, &layout, 1_000.0);
    assert_eq!((balloon_x, balloon_y), (layout.judge_x, layout.note_y));
    let active_balloon_at_judge = SkinNote {
        x: balloon_x,
        y: balloon_y,
        ..active_balloon
    };
    assert!(skin_note_intersects_view(
        &active_balloon_at_judge,
        &layout,
        None,
        1.0
    ));

    let measure = "1".repeat(64);
    let chart = format!("BPM:300\nCOURSE:Oni\n#START\n{measure},\n{measure},\n#END\n");
    let mut session = Session::new(&chart, "", Some(bgm()), None, None, 0.0).unwrap();
    let snapshot = session.render_snapshot(1920, 1080);
    assert_eq!(session.engine.active_notes().len(), 128);
    assert!(!snapshot.scene.notes.is_empty());
    assert!(snapshot.scene.notes.len() < session.engine.active_notes().len());
}

#[test]
fn all_note_types_reach_the_gameplay_sprite_stream() {
    use std::collections::HashSet;

    const CHART: &str = include_str!("../../../../tja-skin/testdata/visual_special_notes_60.tja");
    let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !skin_dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut session = Session::new_with_skin_course(
        CHART,
        "[TjaPocket]\nshow_adlib=1\n",
        Some(bgm()),
        None,
        None,
        0.0,
        Some(skin_dir),
        false,
        Some(3),
    )
    .unwrap();
    let mut seen_notes = HashSet::new();
    let mut seen_textures = HashSet::new();
    let mut seen_notes_source_rects = HashSet::new();
    let mut commands = vec![0.0; NOTE_SPRITE_STRIDE * 1024];
    let mut collect = |session: &mut Session, time_ms: f64| {
        if time_ms > 0.0 {
            session.report_played((time_ms * 48.0) as u64);
        }
        let snapshot = session.render_snapshot(1920, 1080);
        seen_notes.extend(snapshot.skin_notes.iter().map(|note| note.kind));
        let count = session
            .write_hardware_sprites(&snapshot, &mut commands, false, false)
            .expect("all bundled note types fit the hardware sprite stream");
        seen_textures.extend(
            commands
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .take(count)
                .map(|command| command[0] as u8),
        );
        for command in commands
            .as_chunks::<NOTE_SPRITE_STRIDE>()
            .0
            .iter()
            .take(count)
        {
            if command[0].round() as u8 == tja_skin::GameplaySpriteTexture::Notes as u8 {
                let source_x = command[3] as usize;
                let source_width = command[5] as usize;
                if source_width > 0 {
                    seen_notes_source_rects.insert((source_x, source_width));
                }
            }
        }
    };
    collect(&mut session, 0.0);
    collect(&mut session, 3_800.0);

    for kind in [
        tja_core::NoteType::Don,
        tja_core::NoteType::Kat,
        tja_core::NoteType::DonBig,
        tja_core::NoteType::KatBig,
        tja_core::NoteType::Roll,
        tja_core::NoteType::RollBig,
        tja_core::NoteType::Balloon,
        tja_core::NoteType::Kusudama,
        tja_core::NoteType::DonHand,
        tja_core::NoteType::KatHand,
        tja_core::NoteType::Mine,
        tja_core::NoteType::FuseRoll,
        tja_core::NoteType::Adlib,
        tja_core::NoteType::Kadon,
        tja_core::NoteType::RollClap,
        tja_core::NoteType::RollKat,
    ] {
        assert!(seen_notes.contains(&kind), "missing visible {kind:?}");
    }
    for texture in [
        tja_skin::GameplaySpriteTexture::Notes,
        tja_skin::GameplaySpriteTexture::Mine,
        tja_skin::GameplaySpriteTexture::Swap,
        tja_skin::GameplaySpriteTexture::Adlib,
        tja_skin::GameplaySpriteTexture::Kusudama,
        tja_skin::GameplaySpriteTexture::FuseRoll,
    ] {
        assert!(
            seen_textures.contains(&(texture as u8)),
            "missing texture command {texture:?}"
        );
    }
    let notes_cell_width = seen_notes_source_rects
        .iter()
        .map(|(_, source_width)| *source_width)
        .min()
        .expect("Notes.png sprites emitted source rectangles");
    let notes_columns: HashSet<_> = seen_notes_source_rects
        .iter()
        .filter_map(|(source_x, _)| {
            (source_x % notes_cell_width == 0).then_some(source_x / notes_cell_width)
        })
        .collect();
    for column in 1..=11 {
        assert!(
            notes_columns.contains(&column),
            "missing Notes.png column {column}"
        );
    }
}

#[test]
fn hardware_note_commands_use_the_open_taiko_notes_sheet_columns() {
    let chart =
        "TITLE:Hardware notes\nBPM:120\nCOURSE:Oni\nBALLOON:3\n#START\n1234,\nGCF9,\n#END\n";
    let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !skin_dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut session = Session::new_with_skin_course(
        chart,
        "",
        Some(bgm()),
        None,
        None,
        0.0,
        Some(skin_dir),
        false,
        Some(3),
    )
    .unwrap();
    let snapshot = session.render_snapshot(1920, 1080);
    let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let count = session
        .write_hardware_sprites(&snapshot, &mut sprites, true, false)
        .expect("bundled gameplay skin supports the Notes.png sprite path");
    assert!(count >= 4, "special symbols stay on the software fallback");

    let skin = session.skin.as_ref().unwrap();
    let cell_w = skin.notes_cell_w as usize;
    let cell_h = skin.notes_cell_h as usize;
    let row = skin.note_animation_row(
        snapshot.scene.combo,
        snapshot.note_animation_phase,
        snapshot.combo_milestone_elapsed_ms,
    );
    let standard = [
        (tja_core::NoteType::Don, 1usize),
        (tja_core::NoteType::Kat, 2usize),
        (tja_core::NoteType::DonBig, 3usize),
        (tja_core::NoteType::KatBig, 4usize),
    ];
    let texture_slots: Vec<_> = sprites
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .take(count)
        .map(|command| command[0] as u8)
        .collect();
    // The stream paints newest-first (later notes under earlier ones near
    // the judge line), so locate each note by its Notes.png cell instead
    // of assuming chronological command order.
    let mut last_note_command = 0usize;
    for (kind, column) in standard {
        let note = snapshot
            .skin_notes
            .iter()
            .find(|note| note.kind == kind)
            .expect("standard note is present in the visible-note snapshot");
        let notes_slot = tja_skin::GameplaySpriteTexture::Notes as u8 as f32;
        let command_index = sprites
            .as_chunks::<NOTE_SPRITE_STRIDE>()
            .0
            .iter()
            .take(count)
            .position(|c| {
                c[0] == notes_slot
                    && c[3] == (column * cell_w) as f32
                    && c[4] == (row * cell_h) as f32
            })
            .unwrap_or_else(|| panic!("{kind:?} emits its Notes.png column {column}"));
        let offset = command_index * NOTE_SPRITE_STRIDE;
        assert_eq!(sprites[offset], 0.0, "regular Notes.png texture");
        assert_eq!(sprites[offset + 3], (column * cell_w) as f32);
        assert_eq!(sprites[offset + 4], (row * cell_h) as f32);
        assert_eq!(sprites[offset + 5], cell_w as f32);
        assert_eq!(sprites[offset + 6], cell_h as f32);
        assert_eq!(sprites[offset + 11], snapshot.t as f32);
        assert_eq!(sprites[offset + 12], note.velocity.0);
        assert_eq!(sprites[offset + 13], note.velocity.1);
        last_note_command = last_note_command.max(command_index);
        if let Some((sheet, senote_row)) = skin.senote_sprite_for_note(kind, None) {
            let expected_sheet = match sheet {
                tja_skin::SenoteSheet::Main => 1.0,
                tja_skin::SenoteSheet::Extension => 2.0,
            };
            let senote_row_y = (senote_row * skin.senote_cell.1 as usize) as f32;
            let senote_index = sprites
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .take(count)
                .position(|c| c[0] == expected_sheet && c[4] == senote_row_y)
                .unwrap_or_else(|| panic!("{kind:?} emits its SENote row {senote_row}"));
            last_note_command = last_note_command.max(senote_index);
        }
    }
    assert!(
        count > last_note_command,
        "dynamic HUD sprites follow the note layer"
    );
    // The soul gauge stays on the software layer; the hardware stream's
    // post-note HUD is the Mtaiko occluder that hides chips entering the
    // left player panel.
    let occluder_slot = tja_skin::GameplaySpriteTexture::TaikoHud as u8;
    assert!(
        texture_slots[last_note_command..].contains(&occluder_slot),
        "the Mtaiko occluder follows the note layer"
    );
}

#[test]
fn hardware_sprite_stream_orders_script_background_gogo_then_notes() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n1111,\n#GOGOEND\n#END\n";
    let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    if !skin_dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut session = Session::new_with_skin_course(
        chart,
        "",
        Some(bgm()),
        None,
        None,
        0.0,
        Some(skin_dir),
        false,
        Some(3),
    )
    .unwrap();
    session.report_played(48_000);
    let snapshot = session.render_snapshot(1920, 1080);
    assert!(snapshot.scene.gogo);

    let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let count = session
        .write_hardware_sprites(&snapshot, &mut sprites, true, false)
        .expect("bundled GOGO lane has a hardware sprite command");
    assert!(count > 1);
    let texture_slots: Vec<_> = sprites
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .take(count)
        .map(|command| command[0] as u8)
        .collect();
    let background_slot_start = tja_skin::GameplaySpriteTexture::LuaBackground as u16;
    let background_slot_end =
        background_slot_start + session.background_sprite_asset_paths().len() as u16;
    let last_script_background = texture_slots
        .iter()
        .rposition(|&slot| {
            (slot as u16) >= background_slot_start && (slot as u16) < background_slot_end
        })
        .expect("OpenTaiko Script.lua backgrounds are first");
    let gogo = texture_slots
        .iter()
        .position(|&slot| slot == tja_skin::GameplaySpriteTexture::GogoLane as u8)
        .expect("GOGO underlay follows the scripted background");
    let first_bar = texture_slots
        .iter()
        .position(|&slot| slot == tja_skin::GameplaySpriteTexture::Bar as u8)
        .expect("measure lines follow the GOGO underlay");
    let first_note = sprites
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .take(count)
        .position(|c| c[0] == tja_skin::GameplaySpriteTexture::Notes as u8 as f32 && c[3] > 0.0)
        .expect("note sprites follow the measure lines");
    assert!(last_script_background < gogo);
    assert!(gogo < first_bar);
    assert!(first_note > first_bar);

    let mut sprites_without_background = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let fallback_count = session
        .write_hardware_sprites(&snapshot, &mut sprites_without_background, false, false)
        .expect("note sprites stay hardware-rendered without background assets");
    let fallback_slots = sprites_without_background
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .take(fallback_count)
        .map(|command| command[0] as u8);
    let fallback_slots: Vec<_> = fallback_slots.collect();
    assert!(!fallback_slots.iter().any(|slot| {
        (*slot as u16) >= background_slot_start && (*slot as u16) < background_slot_end
    }));
    assert!(fallback_slots.contains(&(tja_skin::GameplaySpriteTexture::GogoLane as u8)));

    let mut background_sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let background_count = session
        .write_hardware_sprites(&snapshot, &mut background_sprites, true, true)
        .expect("Script.lua backgrounds can be collected without note textures");
    assert!(background_count > 0);
    assert!(background_sprites
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .take(background_count)
        .all(|command| (command[0] as u16) >= background_slot_start
            && (command[0] as u16) < background_slot_end));
}

#[test]
fn kusudama_character_wire_keeps_phase_slots_and_rejects_uncached_long_strips() {
    use tja_skin::{GameplaySpriteDraw, GameplaySpriteTexture as T};
    let mut draw = GameplaySpriteDraw {
        texture: T::KusudamaCharaBreaking,
        dynamic_texture_index: Some(127),
        source: (0, 0, 2, 2),
        destination: (10.0, 20.0, 2.0, 2.0),
        opacity: 1.0,
        tint: 0xFFFFFFFF,
        anchor_time_ms: 0.0,
        velocity: (0.0, 0.0),
        rotation_degrees: 0.0,
        flip_x: false,
        blend_mode: tja_render::BlendMode::Normal,
    };
    for (texture, slot) in [
        (T::KusudamaCharaBreaking, 754),
        (T::KusudamaCharaBroke, 882),
        (T::KusudamaCharaMiss, 1010),
        (T::KusudamaCharaIdle, 1138),
        (T::GaugeRainbow, 1405),
    ] {
        draw.texture = texture;
        let mut count = 0;
        let mut output = [0.0; NOTE_SPRITE_STRIDE];
        assert!(write_note_sprite_command(&mut output, &mut count, draw));
        assert_eq!(output[0], slot as f32);
        draw.dynamic_texture_index = Some(128);
        count = 0;
        assert!(!write_note_sprite_command(&mut output, &mut count, draw));
        assert_eq!(
            count, 0,
            "long strips must request CPU fallback instead of another phase's image"
        );
        draw.dynamic_texture_index = Some(127);
    }
}

#[test]
fn dynamic_background_wire_reuses_the_flip_float_for_blend_mode() {
    let mut output = [0.0; NOTE_SPRITE_STRIDE];
    let command = tja_skin::GameplaySpriteDraw {
        texture: tja_skin::GameplaySpriteTexture::LuaBackground,
        dynamic_texture_index: Some(7),
        source: (0, 0, 32, 32),
        destination: (10.0, 20.0, 32.0, 32.0),
        opacity: 0.5,
        tint: 0xFF70_4080,
        anchor_time_ms: 16.0,
        velocity: (2.0, -3.0),
        rotation_degrees: 15.0,
        flip_x: false,
        blend_mode: tja_render::BlendMode::Screen,
    };
    let mut count = 0;
    assert!(write_note_sprite_command(&mut output, &mut count, command));
    assert_eq!(count, 1);
    assert_eq!(output[0], 37.0);
    assert_eq!(output[10], 0xFF70_4080u32 as i32 as f32);
    assert_eq!(output[15], tja_render::BlendMode::Screen as u8 as f32);
    for mode in [
        tja_render::BlendMode::Normal,
        tja_render::BlendMode::Add,
        tja_render::BlendMode::Multi,
        tja_render::BlendMode::Sub,
        tja_render::BlendMode::Screen,
    ] {
        for flip in [false, true] {
            let mut count = 0;
            assert!(write_note_sprite_command(
                &mut output,
                &mut count,
                tja_skin::GameplaySpriteDraw {
                    blend_mode: mode,
                    flip_x: flip,
                    ..command
                }
            ));
            let flags = output[15] as u8;
            assert_eq!(flags & 7, mode as u8);
            assert_eq!((flags & 8) != 0, flip);
        }
    }

    let mut note_output = [0.0; NOTE_SPRITE_STRIDE];
    let mut count = 0;
    assert!(write_note_sprite_command(
        &mut note_output,
        &mut count,
        tja_skin::GameplaySpriteDraw {
            texture: tja_skin::GameplaySpriteTexture::Notes,
            dynamic_texture_index: None,
            source: (0, 0, 32, 32),
            destination: (0.0, 0.0, 32.0, 32.0),
            opacity: 1.0,
            tint: 0xFFFF_FFFF,
            anchor_time_ms: 0.0,
            velocity: (0.0, 0.0),
            rotation_degrees: 0.0,
            flip_x: true,
            blend_mode: tja_render::BlendMode::Normal,
        },
    ));
    assert_eq!(note_output[15], 1.0);
}

#[test]
fn render_snapshot_carries_roll_endpoint_position() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n5,\n8,\n#END\n";
    let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    let snapshot = session.render_snapshot(1920, 1080);
    let roll = snapshot
        .skin_notes
        .iter()
        .find(|note| note.kind == tja_core::NoteType::Roll)
        .expect("roll head is visible");
    let tail = roll
        .roll_tail
        .expect("roll endpoint is carried to the renderer");
    assert!(tail.0 > roll.x, "forward-scrolling roll has a visible body");
}

#[test]
fn completed_roll_keeps_scrolling_until_its_tail_leaves_the_view() {
    for auto in [false, true] {
        let mut game = Session::new_with_skin(
            "BPM:120\nCOURSE:Oni\n#START\n5008,\n1111,\n#END\n",
            "",
            None,
            None,
            None,
            0.0,
            None,
            auto,
        )
        .unwrap();
        game.report_played(76_800); // 1600ms, after the 1500ms end chip.
        let snapshot = game.render_snapshot(1280, 720);
        assert_eq!(game.engine.state_of(0), NoteState::Done);
        let roll = snapshot
            .skin_notes
            .iter()
            .find(|n| n.kind == tja_core::NoteType::Roll)
            .expect("judgement completion must not erase a visible roll tail");
        assert!(roll.roll_tail.unwrap().0 > 0.0);
        assert!(roll.x < snapshot.layout.judge_x);
    }
}

#[test]
fn balloon_note_and_inflated_balloon_are_mutually_exclusive() {
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
        None,
        false,
    )
    .unwrap();
    game.report_played(4_800);
    let before = game.render_snapshot(1280, 720);
    assert!(before
        .skin_notes
        .iter()
        .any(|n| n.kind == tja_core::NoteType::Balloon));
    assert!(before.scene.roll_hud.is_none());
    game.input_event_at_millis(InputKind::DonLeft, 100);
    let after = game.render_snapshot(1280, 720);
    assert!(!after
        .skin_notes
        .iter()
        .any(|n| n.kind == tja_core::NoteType::Balloon));
    assert!(after
        .scene
        .roll_hud
        .is_some_and(|h| h.kind == tja_core::NoteType::Balloon && h.hits == 1));
}

#[test]
fn mada_oni_roll_body_is_visible_at_its_real_chart_time() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../difftest/fixtures/real_mada_saitama_2000.tja");
    let Ok(bytes) = std::fs::read(&fixture) else {
        eprintln!("skip: real chart fixture is not present");
        return;
    };
    let chart = tja_core::decode(&bytes);
    let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
    let mut session = Session::new_with_skin_course(
        &chart,
        "",
        None,
        None,
        None,
        0.0,
        Some(skin_dir),
        true,
        Some(3),
    )
    .unwrap();
    session.report_played((68_960.0_f64 * 48_000.0 / 1000.0).round() as u64);
    let snapshot = session.render_snapshot(1920, 1080);
    let roll = snapshot
        .skin_notes
        .iter()
        .find(|note| note.kind == tja_core::NoteType::Roll)
        .expect("the authored MADA Oni roll is in the active viewport");
    let tail = roll
        .roll_tail
        .expect("MADA Oni roll end-chip coordinates are retained");
    assert!(roll.x < snapshot.layout.judge_x);
    assert!(tail.0 > roll.x);

    let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let count = session
        .write_hardware_sprites(&snapshot, &mut sprites, true, false)
        .expect("MADA Oni fits the hardware sprite stream");
    let texture_slots: Vec<_> = sprites
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .take(count)
        .map(|command| command[0] as u8)
        .collect();
    let background_slot_start = tja_skin::GameplaySpriteTexture::LuaBackground as u16;
    let background_slot_end =
        background_slot_start + session.background_sprite_asset_paths().len() as u16;
    assert!(texture_slots.iter().any(|&slot| {
        (slot as u16) >= background_slot_start && (slot as u16) < background_slot_end
    }));
    assert!(texture_slots.contains(&(tja_skin::GameplaySpriteTexture::Bar as u8)));
    assert!(texture_slots.contains(&(tja_skin::GameplaySpriteTexture::Notes as u8)));

    let mut pixels = vec![0; 1920 * 1080];
    {
        let skin = session
            .skin
            .as_ref()
            .expect("the bundled OpenTaiko gameplay skin loaded");
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        draw_skin_notes(
            &mut frame,
            &snapshot.layout,
            skin,
            snapshot.skin_notes.as_ref(),
            snapshot.t,
            snapshot.scale,
            snapshot.scene.combo,
            snapshot.note_animation_phase,
            snapshot.combo_milestone_elapsed_ms,
            false,
        );
    }
    let yellow_roll_pixels = pixels
        .iter()
        .filter(|&&pixel| {
            let red = (pixel >> 16) & 0xFF;
            let green = (pixel >> 8) & 0xFF;
            let blue = pixel & 0xFF;
            red > 220 && green > 120 && blue < 80
        })
        .count();
    assert!(
        yellow_roll_pixels > 1000,
        "expected the OpenTaiko yellow roll body, found {yellow_roll_pixels} pixels"
    );

    // Keep the real authored roll and every other visible chart sprite in
    // the production note pass across the frames that previously exposed
    // a lane-worker native abort on the device.
    for time_ms in [69_520.0_f64, 69_880.0, 70_500.0, 71_200.0] {
        session.report_played((time_ms * 48_000.0 / 1000.0).round() as u64);
        let sample = session.render_snapshot(1920, 1080);
        pixels.fill(0);
        let skin = session
            .skin
            .as_ref()
            .expect("bundled gameplay skin stays loaded");
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        draw_skin_notes(
            &mut frame,
            &sample.layout,
            skin,
            sample.skin_notes.as_ref(),
            sample.t,
            sample.scale,
            sample.scene.combo,
            sample.note_animation_phase,
            sample.combo_milestone_elapsed_ms,
            false,
        );
    }

    let skin = session
        .skin
        .as_ref()
        .expect("bundled OpenTaiko gameplay skin stays loaded");
    let course = session.engine.course();
    let current_branch = session.engine.current_branch();
    let source_note = course
        .notes
        .iter()
        .find(|note| note.time_ms == roll.start_ms && note.kind == roll.kind)
        .expect("roll sprite source note remains in the selected course");
    let end = source_note.roll_end.expect("MADA roll has an end chip");
    let mut tail_note = source_note.clone();
    tail_note.time_ms = end.time_ms;
    tail_note.bpm = end.bpm;
    tail_note.scroll = end.scroll;
    tail_note.scroll_y = end.scroll_y;
    tail_note.scroll_mode = end.scroll_mode;
    tail_note.scroll_position = end.scroll_position;
    tail_note.sudden = end.sudden;
    tail_note.sudden_move_ms = end.sudden_move_ms;
    tail_note.scroll_direction = end.scroll_direction;

    let mut roll_pixels = vec![0; 1920 * 1080];
    for time_ms in [68_960.0, 69_520.0, 69_880.0, 70_500.0] {
        roll_pixels.fill(0);
        let head = note_position(
            &snapshot.layout,
            course,
            source_note,
            time_ms,
            current_branch,
        );
        let tail = note_position(
            &snapshot.layout,
            course,
            &tail_note,
            time_ms,
            current_branch,
        );
        let mut frame = Frame::new(&mut roll_pixels, 1920, 1080);
        assert!(skin.draw_roll_note(
            &mut frame,
            roll.kind,
            0,
            head,
            tail,
            skin.notes_cell_h as f32 * snapshot.scale / 2.0,
            true,
        ));
    }
}

#[test]
fn generic_balloon_snaps_to_judge_line_while_active() {
    let note = SkinNote {
        kind: tja_core::NoteType::Balloon,
        x: 200.0,
        y: 300.0,
        fixed_senote: None,
        roll_tint: 0xFFFF_FFFF,
        roll_tail: Some((500.0, 600.0)),
        roll_body_visible: true,
        start_ms: 1000.0,
        end_ms: 2000.0,
        velocity: (0.0, 0.0),
    };
    let layout = GameplayLayout::default();
    assert_eq!(skin_note_origin(&note, &layout, 900.0), (200.0, 300.0));
    assert_eq!(
        skin_note_origin(&note, &layout, 1500.0),
        (layout.judge_x, layout.note_y)
    );
    assert_eq!(skin_note_origin(&note, &layout, 2000.0), (500.0, 600.0));
}

#[test]
fn fill_produces_pcm16_samples() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    let mut out = vec![0i16; 4800];
    assert_eq!(session.fill(&mut out), 2400);
    assert!(out.iter().any(|v| *v != 0), "bgm samples present");
}

#[test]
fn android_audio_block_uses_preallocated_mix_workspace() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    let capacity = session.mix_scratch.capacity();
    let mut out = vec![0i16; ANDROID_AUDIO_BLOCK_SAMPLES];
    session.fill(&mut out);
    session.fill(&mut out);
    assert_eq!(session.mix_scratch.capacity(), capacity);
}

#[test]
fn audio_playhead_advances_game_without_rendering() {
    let mut session =
        Session::new_with_skin(CHART, "", Some(bgm()), None, None, 0.0, None, true).unwrap();
    session.report_played(48_000 * 4);
    assert_eq!(session.result().perfect, 4);
    assert!(session.finished());
}

#[test]
fn only_the_selected_branch_measure_line_is_rendered() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n#BRANCHSTART p,50,70\n#N\n1,\n#E\n2,\n#M\n3,\n#BRANCHEND\n#END\n";
    let mut session =
        Session::new_with_skin(chart, "", Some(bgm()), None, None, 0.0, None, true).unwrap();
    let branch_start_ms = session.engine.course().branch_points[0].time_ms;
    let played_frames = (branch_start_ms * 48_000.0 / 1000.0).round() as u64;
    session.report_played(played_frames);
    assert_eq!(session.engine.branch_choices(), &[2]);

    let snapshot = session.render_snapshot(1920, 1080);
    assert_eq!(snapshot.scene.bars.len(), 1);
}

#[test]
fn mada_saitama_branch_bars_follow_the_autoplay_path() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../difftest/fixtures/real_mada_saitama_2000.tja");
    let Ok(bytes) = std::fs::read(&fixture) else {
        eprintln!("skip: real chart fixture is not present");
        return;
    };
    let mada = tja_core::decode(&bytes);
    let mut session =
        Session::new_with_skin_course(&mada, "", Some(bgm()), None, None, 0.0, None, true, Some(3))
            .unwrap();
    let course = session.engine.course();
    let branch_point = course
        .branch_points
        .iter()
        .find(|point| {
            let mut counts = [0usize; 3];
            for bar in course
                .bars
                .iter()
                .filter(|bar| bar.segment_index == point.segment_index)
            {
                if (0..=2).contains(&bar.branch) {
                    counts[bar.branch as usize] += 1;
                }
            }
            counts.iter().all(|count| *count > 0)
        })
        .cloned()
        .expect("MADA has a branch section with a measure line in each path");

    let played_frames = ((branch_point.time_ms + 1.0) * 48_000.0 / 1000.0).round() as u64;
    session.report_played(played_frames);
    let selected = session.engine.branch_choices()[branch_point.segment_index as usize];
    let snapshot = session.render_snapshot(1920, 1080);
    let layout = GameplayLayout::default();
    let all_visible_bars = session
        .engine
        .course()
        .bars
        .iter()
        .filter(|bar| {
            bar.visible
                && (-200.0..layout.resolution_x + 200.0).contains(&bar_x(
                    &layout,
                    session.engine.course(),
                    bar,
                    snapshot.t,
                    selected,
                ))
        })
        .count();
    let expected_visible_bars = session
        .engine
        .course()
        .bars
        .iter()
        .filter(|bar| {
            bar.visible
                && session
                    .engine
                    .is_branch_event_active(bar.branch, bar.segment_index)
                && (-200.0..layout.resolution_x + 200.0).contains(&bar_x(
                    &layout,
                    session.engine.course(),
                    bar,
                    snapshot.t,
                    selected,
                ))
        })
        .count();
    let first_segment_bars_in_view = session
        .engine
        .course()
        .bars
        .iter()
        .filter(|bar| {
            bar.visible
                && bar.segment_index == branch_point.segment_index
                && bar.branch >= 0
                && (-200.0..layout.resolution_x + 200.0).contains(&bar_x(
                    &layout,
                    session.engine.course(),
                    bar,
                    snapshot.t,
                    selected,
                ))
        })
        .count();
    assert!(first_segment_bars_in_view >= 3);
    assert!(all_visible_bars >= expected_visible_bars + 2);
    assert_eq!(snapshot.scene.bars.len(), expected_visible_bars);
}

#[test]
fn fallback_circle_paints_pure_note_colour() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    session.report_played(48_000); // 1.0s: first note at the judge line
    let mut px = vec![0u32; 640 * 360];
    session.render(&mut px, 640, 360);
    let reds = px.iter().filter(|&&p| p == 0xFFE63C28).count();
    assert!(
        reds > 50,
        "fallback don circle should paint pure red pixels"
    );
}

#[test]
fn timestamped_input_reaches_the_audio_playhead() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
    let event = InputEvent::new(InputKind::DonLeft, Timestamp::default());

    assert_eq!(session.input_event(event, timeline), Some(Judge::Perfect));
}

#[test]
fn character_miss_state_survives_skipped_display_frames_and_recovers_on_a_hit() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n1,\n1,\n1,\n1,\n1,\n1,\n1,\n#END\n";
    let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    session.report_played(11_000 * 48);
    assert_eq!(session.render_snapshot(1280, 720).scene.character_misses, 6);
    session.report_played(12_000 * 48);
    let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
    let event = InputEvent::new(InputKind::DonLeft, Timestamp::from_nanos(12_000_000_000));
    assert_eq!(session.input_event(event, timeline), Some(Judge::Perfect));
    assert_eq!(session.render_snapshot(1280, 720).scene.character_misses, 0);
}

#[test]
fn open_taiko_unimplemented_effects_are_retained_as_session_diagnostics() {
    // #BGAON is a real video switch now; only the camera effect remains unsupported.
    // The BGA index is two digits: OpenTaiko reads listvdIndex[0] and [1] (CTja.cs:1980-1981), so `0 0` would be
    // refused with `Bad #BGAON arguments` and no event; `00 0` is BGA 0 (listVD key 2).
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#BGAON 00 0\n#CAMVMOVESTART 1,2,100\n1111,\n#END\n";
    let session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    assert_eq!(
        session
            .unsupported_commands()
            .iter()
            .map(|warning| (warning.command.as_str(), warning.line_no))
            .collect::<Vec<_>>(),
        vec![("#CAMVMOVESTART", 5)]
    );
    assert_eq!(session.engine.course().video_events.len(), 1);
    assert_eq!(session.engine.course().notes.len(), 4);
}

#[test]
fn audio_timestamped_judgements_are_independent_of_render_refresh_rate() {
    fn play_with_refresh_rate(refresh_rate_hz: u64) -> tja_core::PlayResultTja {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 0.017\n1111,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        let base_nanos = 1_000_000_000u64;
        let note_times_ms = [17u64, 517, 1_017, 1_517];
        let mut next_note = 0usize;
        let mut next_frame = 0u64;

        loop {
            let frame_nanos = base_nanos + next_frame * 1_000_000_000 / refresh_rate_hz;
            let input_sample_nanos = note_times_ms
                .get(next_note)
                .map(|&time_ms| base_nanos + (time_ms + 2) * 1_000_000);
            if frame_nanos > base_nanos + 2_500_000_000
                && input_sample_nanos
                    .is_none_or(|sample_nanos| sample_nanos > base_nanos + 2_500_000_000)
            {
                break;
            }

            if input_sample_nanos.is_some_and(|sample_nanos| sample_nanos <= frame_nanos) {
                let note_time_ms = note_times_ms[next_note];
                let event_nanos = base_nanos + note_time_ms * 1_000_000;
                let sample_nanos = event_nanos + 2_000_000;
                let played_frames = (note_time_ms + 2) * 48;
                session.report_played(played_frames);
                assert_eq!(
                    session.input_event_at_nanos_with_audio_head(
                        InputKind::DonRight,
                        event_nanos,
                        sample_nanos,
                        played_frames,
                    ),
                    Some(Judge::Perfect),
                    "render rate {refresh_rate_hz} Hz at note {note_time_ms} ms"
                );
                next_note += 1;
            } else {
                let elapsed_nanos = frame_nanos - base_nanos;
                session.report_played(elapsed_nanos * 48_000 / 1_000_000_000);
                let _ = session.render_snapshot(320, 180);
                next_frame += 1;
            }
        }

        session.report_played(48_000 * 3);
        session.result()
    }

    let expected = play_with_refresh_rate(60);
    assert_eq!(expected.perfect, 4);
    assert_eq!(expected.good, 0);
    assert_eq!(expected.bad, 0);
    for refresh_rate_hz in [90, 120, 144] {
        assert_eq!(
            play_with_refresh_rate(refresh_rate_hz),
            expected,
            "judgement result changed at {refresh_rate_hz} Hz"
        );
    }
}

#[test]
fn input_timestamp_maps_back_from_the_sampled_audio_head() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1.0\n1,\n#END\n";
    let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    // Playback head was sampled at 1005 ms; the event itself occurred at
    // 1000 ms, so convert it to frame 48,000 rather than assigning frame
    // 48,240 to the older MotionEvent timestamp.
    assert_eq!(
        session.input_event_at_nanos_with_audio_head(
            InputKind::DonLeft,
            1_000_000_000,
            1_005_000_000,
            48_240,
        ),
        Some(Judge::Perfect)
    );
}

#[test]
fn audio_timestamped_opposite_side_taps_complete_kadon_with_submillisecond_precision() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\nG,\n#END\n";
    let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    assert_eq!(
        session.input_event_at_nanos_with_audio_head(
            InputKind::DonLeft,
            1_000_000_000,
            1_000_000_000,
            0,
        ),
        None
    );
    assert_eq!(
        session.input_event_at_nanos_with_audio_head(
            InputKind::KaRight,
            1_049_500_000,
            1_049_500_000,
            2_376,
        ),
        Some(Judge::Perfect)
    );
    assert_eq!(session.result().perfect, 1);
}

#[test]
fn submillisecond_os_timestamp_is_preserved_in_replay_frames() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1.0\n1,\n#END\n";
    let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
    session.start_replay_recording();
    assert_eq!(
        session.input_event_at_nanos_with_audio_head(
            InputKind::DonLeft,
            1_000_500_000,
            1_001_000_000,
            48_048,
        ),
        Some(Judge::Perfect)
    );
    let replay = session.take_replay().unwrap();
    assert_eq!(replay.events()[0].audio_frame, 48_024);
}

#[test]
fn replay_records_audio_frames_and_replays_matching_chart() {
    let mut recorder = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    recorder.start_replay_recording();
    let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
    let event = InputEvent::new(InputKind::DonLeft, Timestamp::default());
    assert_eq!(recorder.input_event(event, timeline), Some(Judge::Perfect));

    let replay = recorder.take_replay().unwrap();
    assert_eq!(replay.events(), &[ReplayEvent::new(0, InputKind::DonLeft)]);

    let mut different_chart = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n2222,\n#END\n",
        "",
        Some(bgm()),
        None,
        None,
        0.0,
    )
    .unwrap();
    assert!(!different_chart.load_replay(replay.clone()));

    let mut player = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
    assert!(player.load_replay(replay));
    let mut pixels = vec![0u32; 640 * 360];
    player.render(&mut pixels, 640, 360);
    assert_eq!(player.result().perfect, 1);
}

#[test]
fn replay_song_frame_ignores_different_device_lead_in() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1.0\n1,\n#END\n";
    let mut recorder = Session::new(chart, "", Some(bgm()), None, None, 2000.0).unwrap();
    recorder.start_replay_recording();
    recorder.report_played(144_000); // heard song time = 1.0s
    let timeline = AudioTimeline::new(Timestamp::from_millis(3000), 144_000, 48_000).unwrap();
    assert_eq!(
        recorder.input_event(
            InputEvent::new(InputKind::DonLeft, Timestamp::from_millis(3000)),
            timeline,
        ),
        Some(Judge::Perfect)
    );
    let replay = recorder.take_replay().unwrap();
    assert_eq!(
        replay.events(),
        &[ReplayEvent::new(48_000, InputKind::DonLeft)]
    );

    let mut player = Session::new(chart, "", Some(bgm()), None, None, 500.0).unwrap();
    assert!(player.load_replay(replay));
    player.report_played(72_000); // same song time with a shorter lead-in
    assert_eq!(player.result().perfect, 1);
}

#[test]
fn os_timestamp_anchor_tracks_later_input_on_audio_time() {
    let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();

    assert_eq!(
        session.input_event_at_millis(InputKind::DonLeft, 1_000),
        Some(Judge::Perfect)
    );
    assert_eq!(
        session.input_event_at_millis(InputKind::DonLeft, 1_500),
        Some(Judge::Perfect)
    );
}
