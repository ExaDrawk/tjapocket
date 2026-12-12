use super::super::*;

#[test]
fn android_result_prewarm_preserves_ending_assets_and_player_state() {
    let mut session = Session::new(
        "TITLE:Prewarm target\nBPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    let snapshot = session.result_prewarm_snapshot(640, 360).unwrap();
    assert!(
        session.fifo_start_epoch.is_none(),
        "result warm-up must not consume the gameplay entrance"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut renderer = GameplayRenderer::new(Some(&root));
    renderer.ending_skin = Some(tja_skin::ending::EndingSkin::new(&root));
    renderer.prewarm_result(640, 360, &snapshot);
    assert!(
        renderer.ending_skin.is_some(),
        "warming must not take the real result handoff path"
    );
    assert!(renderer.skin.is_some());
    assert!(!snapshot.end_seen);
    assert!(!session.end_seen);
    assert_eq!((session.engine.score(), session.engine.combo()), (0, 0));
    assert_eq!(
        snapshot.result.score, 0,
        "synthetic scores stay inside the result skin"
    );
    assert!(session.result_prewarm_snapshot(usize::MAX, 2).is_none());
    assert!(session.result_prewarm_snapshot(0, 360).is_none());
}

#[test]
fn result_animation_waits_for_the_first_committed_frame() {
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    session.end_seen = true;
    session.ending_duration_ms = 1000.0;
    session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(5000));
    session.hold_result_presentation(true);
    let frame = session.render_snapshot(320, 180);
    assert!(frame.end_seen);
    assert_eq!(frame.result_elapsed_ms, 0.0);
    session.hold_result_presentation(false);
    let frame = session.render_snapshot(320, 180);
    assert!(
        frame.result_elapsed_ms < 100.0,
        "cold rendering must not consume the result entrance"
    );
}

#[test]
fn result_pcm_keeps_bgm_and_scheduled_effects_after_gameplay_finishes() {
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    let audio = Arc::new(DecodedAudio {
        samples: vec![0.4; 48000],
        channels: 1,
        sample_rate: 48000,
    });
    session.result_bgm = Some(audio.clone());
    session.result_sounds = std::array::from_fn(|_| Some(audio.clone()));
    session.end_seen = true;
    session.ending_duration_ms = 0.0;
    session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(16000));
    session.start_result_bgm_if_ready();
    session.observe_result_sounds();
    let triggers = session.se_triggers;
    assert!(
        triggers >= 7,
        "gauge, five count stamps, score and result voice are scheduled"
    );
    session.observe_result_sounds();
    assert_eq!(
        session.se_triggers, triggers,
        "result effects must not repeat every audio callback"
    );
    let mut pcm = [0; 480];
    session.fill(&mut pcm);
    assert!(
        pcm.iter().any(|sample| *sample != 0),
        "result mixer must emit audible PCM after #END"
    );
    session.result_sounds.fill(None);
    let mut pcm = vec![0; 48000 * 4];
    session.fill(&mut pcm);
    assert!(
        pcm[pcm.len() - 480..].iter().any(|sample| *sample != 0),
        "result BGM loops after one-shot effects finish"
    );
}

#[test]
fn result_handoff_releases_ending_assets_in_both_renderer_entrypoints() {
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    let mut sample = session.render_snapshot(1280, 720);
    sample.ending_elapsed_ms = Some(2300.0);
    sample.result.cleared = true;
    sample.result.full_combo = true;
    sample.result.all_perfect = false;
    let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
    if !dir.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut pixels = vec![0; 1280 * 720];
    for foreground in [false, true] {
        let mut renderer = GameplayRenderer::new(None);
        renderer.ending_skin = Some(tja_skin::ending::EndingSkin::new(dir));
        sample.end_seen = false;
        renderer.render_static_foreground(&mut pixels, 1280, 720, &sample);
        assert!(pixels.iter().any(|pixel| *pixel != 0));
        sample.end_seen = true;
        if foreground {
            renderer.render_static_foreground(&mut pixels, 1280, 720, &sample);
        } else {
            renderer.render(&mut pixels, 1280, 720, &sample);
        }
        assert!(
            renderer.ending_skin.is_none(),
            "ending cache retained on result screen"
        );
    }
}

#[test]
fn kusudama_overlay_uses_live_context_and_preserves_gpu_layer_order() {
    use std::path::Path;
    fn copy_fixture(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                copy_fixture(&entry.path(), &to.join(entry.file_name()));
            } else {
                std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let root = std::env::temp_dir().join(format!(
        "kusu-lane-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    copy_fixture(&source, &root);
    std::fs::write(root.join("Graphics/5_Game/11_Balloon/Kusudama/Script.lua"),r#"
local active, finished, age = false, false, 0
function init() func:AddGraph('Kusudama_Number.png') end
function kusuIn() active=true finished=false age=0 end
function kusuBroke() finished=true age=0 end
function kusuMiss() finished=true age=0 end
function update() if finished then age=age+deltaTime if age>=0.25 then active=false end end end
function draw() if active then func:DrawRectGraph(bpm[0],300,0,0,40,48,'Kusudama_Number.png') end end
"#).unwrap();
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\nBALLOON:10\n#START\n#BPMCHANGE 180\n0000,\n90000080,\n0000,\n0000,\n0000,\n#END\n",
        &layout,None,None,None,0.0,Some(&root),false).unwrap();
    assert!(
        game.background_sprite_asset_paths()
            .iter()
            .any(|path| path.ends_with("Kusudama/Kusudama_Number.png")),
        "preload the Lua graph before play"
    );
    let regular = Session::new_with_skin(
        "BPM:180\nCOURSE:Oni\n#START\n1000,\n#END\n",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    assert!(
        !regular
            .background_sprite_asset_paths()
            .iter()
            .any(|path| path.contains("Kusudama/")),
        "ordinary charts must not preload optional Kusudama images"
    );
    assert_eq!(regular.gameplay_display_settings()[5], 0.0);
    let mut commands = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    assert_eq!(
        game.gameplay_display_settings()[5],
        1.0,
        "Kusudama needs the complete foreground canvas, including below the lane"
    );
    game.report_played(4800);
    let before = game.render_snapshot(1280, 720);
    assert!(before.scene.kusudama.is_some());
    assert!(
        game.write_hardware_sprites(&before, &mut commands, false, false)
            .is_some(),
        "lookahead must retain hardware notes"
    );
    game.report_played(76_800);
    game.tap(true); // The source HUD appears only after the first accepted hit.
    let active = game.render_snapshot(1280, 720);
    assert!(
        !active.end_seen,
        "stage ended before the Kusudama head: t={} cue={:?}",
        active.t, active.scene.kusudama
    );
    assert_eq!(active.bpm, 180.0);
    assert_eq!(
        game.engine.course().bpm,
        120.0,
        "the Lua fixture must exercise a BPM change, not a constant header"
    );
    assert!(
        game.write_dynamic_overlay_sprites(&active, &mut [])
            .is_none(),
        "insufficient sprite storage must request the complete CPU fallback"
    );
    for separate in [false, true] {
        let count = if separate {
            game.write_dynamic_overlay_sprites(&active, &mut commands)
        } else {
            game.write_hardware_sprites(&active, &mut commands, false, false)
        }
        .unwrap();
        let draws = commands[..count * NOTE_SPRITE_STRIDE]
            .as_chunks::<NOTE_SPRITE_STRIDE>()
            .0
            .iter()
            .collect::<Vec<_>>();
        let lua_index = draws
            .iter()
            .position(|draw| draw[0] >= 1139.0 && draw[0] < 1267.0)
            .unwrap();
        let lua = draws[lua_index];
        assert_eq!(&lua[1..3], &[180.0, 300.0], "GPU Lua gets the actual BPM");
        assert_eq!(&lua[7..9], &[40.0, 48.0]);
        assert!(
            draws[lua_index + 1..].iter().any(
                |draw| draw[0] == tja_skin::GameplaySpriteTexture::KusudamaNumber as u16 as f32
            ),
            "remaining count must follow the Lua layer, separate={separate}"
        );
    }
    let mut renderer = LaneRenderer::new(Some(&root));
    assert!(renderer.skin.is_some());
    let mut pixels = vec![0; 1280 * 720];
    renderer.render(&mut pixels, 1280, 720, 0.0, &active);
    let texture = tja_skin::texture::from_file(
        &root.join("Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png"),
    )
    .unwrap();
    let (x, y, color) = (0..48)
        .flat_map(|y| (0..40).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let color = texture.pixels[y * texture.width + x];
            (color >> 24 == 255).then_some((x, y, color))
        })
        .unwrap();
    assert_eq!(pixels[(300+y)*1280+180+x],color,"Lua layer must get the actual BPM and occlude earlier lane pixels; scale={} cue={:?} colored={}",active.scale,active.scene.kusudama,pixels.iter().filter(|pixel|**pixel==color).count());
    let mut times = [0; 6];
    renderer.render_with_separate_dynamic_overlays(
        &mut pixels,
        1280,
        720,
        0.0,
        &active,
        true,
        &mut times,
    );
    assert_ne!(
        pixels[(300 + y) * 1280 + 180 + x],
        color,
        "CPU pass must not duplicate the GPU Lua effect"
    );
    game.report_played(192_000);
    let after = game.render_snapshot(1280, 720);
    assert!(after.scene.kusudama.unwrap().outcome.is_some());
    assert!(
        game.write_hardware_sprites(&after, &mut commands, false, false)
            .is_some(),
        "completed script must restore the hardware path"
    );
    let mut finished = after;
    finished.end_seen = true;
    renderer.render(&mut pixels, 1280, 720, 0.0, &finished);
    assert!(
        !renderer.skin.as_ref().unwrap().has_kusudama_script(),
        "result handoff releases the Lua VM and its images even mid-effect"
    );
}

#[test]
fn untouched_balloon_does_not_start_or_replay_character_failure() {
    let make = || {
        Session::new(
            "BPM:120\nCOURSE:Oni\nBALLOON:20,20\n#START\n7008,\n7008,\n0000,\n#END\n",
            "",
            None,
            None,
            None,
            0.0,
        )
        .unwrap()
    };
    let mut untouched = make();
    untouched.report_played(1500 * 48);
    let at_tail = untouched.render_snapshot(1280, 720);
    let note = at_tail
        .skin_notes
        .iter()
        .find(|n| n.kind == tja_core::NoteType::Balloon && n.start_ms == 0.0)
        .unwrap();
    let at_tail_x = skin_note_origin(note, &at_tail.layout, at_tail.t).0;
    untouched.report_played(1800 * 48);
    let after_tail = untouched.render_snapshot(1280, 720);
    let note = after_tail
        .skin_notes
        .iter()
        .find(|n| n.kind == tja_core::NoteType::Balloon && n.start_ms == 0.0)
        .expect("untouched balloon must remain drawable after its failure is committed");
    assert!(
        skin_note_origin(note, &after_tail.layout, after_tail.t).0 < at_tail_x,
        "the untouched balloon scrolls away using its tail, rather than disappearing"
    );
    assert!(
        after_tail.scene.balloon_actor.is_none(),
        "OpenTaiko does not start Balloon_Miss without any hits"
    );

    let mut game = make();
    game.report_played(100 * 48);
    game.tap(true);
    game.report_played(1800 * 48);
    let first = game.render_snapshot(1280, 720).scene.balloon_actor.unwrap();
    assert_eq!(first.phase, 2);
    game.report_played(3600 * 48);
    let next = game.render_snapshot(1280, 720).scene.balloon_actor.unwrap();
    assert_eq!(next.phase, 2);
    assert!(
        (next.elapsed_ms - first.elapsed_ms - 1800.0).abs() < 0.01,
        "an untouched following balloon must not restart the previous failure"
    );
}

#[test]
fn failed_balloon_does_not_restore_normal_pose_before_failure_is_committed() {
    for (bpm, end) in [(120, 1500_u64), (600, 300)] {
        let mut game = Session::new(
            &format!("BPM:{bpm}\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n5008,\n#END\n"),
            "",
            None,
            None,
            None,
            0.0,
        )
        .unwrap();
        game.guard_input_dispatch();
        game.report_played(4_800);
        game.input_event_at_nanos_with_audio_head(
            InputKind::DonLeft,
            100_000_000,
            100_000_000,
            4_800,
        );
        let mut failure_seen = false;
        for ms in (end - 50..end + 400).step_by(10) {
            game.confirm_input_dispatch(ms * 1_000_000, ms * 1_000_000, ms * 48);
            game.report_played(ms * 48);
            let actor = game
                .render_snapshot(1280, 720)
                .scene
                .balloon_actor
                .unwrap_or_else(|| {
                    panic!("normal pose appeared between breaking and failure at {ms} ms")
                });
            if actor.phase == 2 {
                if !failure_seen {
                    assert!(
                        actor.elapsed_ms <= 10.0,
                        "failure animation starts at commitment, not midway through"
                    );
                }
                failure_seen = true;
            } else {
                assert_eq!(actor.phase, 0);
                assert!(!failure_seen, "failure must not return to breaking");
            }
        }
        assert!(failure_seen);
    }
}

#[test]
fn pending_balloon_pose_still_accepts_a_delayed_on_time_final_hit() {
    let mut game = Session::new(
        "BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n7008,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    game.guard_input_dispatch();
    game.report_played(4_800);
    game.input_event_at_nanos_with_audio_head(InputKind::DonLeft, 100_000_000, 100_000_000, 4_800);
    game.confirm_input_dispatch(1_600_000_000, 1_600_000_000, 76_800);
    game.report_played(76_800);
    assert_eq!(
        game.render_snapshot(1280, 720)
            .scene
            .balloon_actor
            .unwrap()
            .phase,
        0
    );
    game.input_event_at_nanos_with_audio_head(
        InputKind::DonRight,
        1_490_000_000,
        1_600_000_000,
        76_800,
    );
    assert_eq!(
        game.render_snapshot(1280, 720)
            .scene
            .balloon_actor
            .unwrap()
            .phase,
        1
    );
    assert_eq!(game.result().roll_hits, 2);
}

#[test]
fn kusudama_character_snapshot_distinguishes_idle_hit_miss_and_pop_without_balloon_flights() {
    let make = |token, hits| {
        Session::new_with_skin(
            &format!("BPM:120\nCOURSE:Oni\nBALLOON:{hits}\n#START\n{token}0000080,\n#END\n"),
            "",
            None,
            None,
            None,
            0.0,
            None,
            false,
        )
        .unwrap()
    };
    let mut game = make('9', 2);
    game.report_played(4_800);
    let idle = game.render_snapshot(1280, 720).scene.balloon_actor.unwrap();
    // CStagePlayDrumsScreen.cs:1552 draws a kusudama from its start, not after a hit.
    assert_eq!(
        game.render_snapshot(1280, 720).scene.roll_hud.unwrap().kind,
        tja_core::NoteType::Kusudama
    );
    let cue = game.render_snapshot(1280, 720).scene.kusudama.unwrap();
    assert_eq!(
        (cue.start_time_ms, cue.now_ms, cue.outcome),
        (0.0, 100.0, None)
    );
    assert_eq!((idle.kind, idle.phase), (tja_core::NoteType::Kusudama, 3));
    assert_eq!(idle.entry_elapsed_ms, 100.0);
    game.input_event_at_millis(InputKind::DonLeft, 100);
    let hit = game.render_snapshot(1280, 720).scene.balloon_actor.unwrap();
    assert_eq!(hit.phase, 0);
    game.report_played(19_200);
    let waiting = game.render_snapshot(1280, 720).scene.balloon_actor.unwrap();
    assert_eq!(waiting.phase, 3);
    assert_eq!(waiting.elapsed_ms, 100.0);
    game.input_event_at_millis(InputKind::DonRight, 400);
    let popped = game.render_snapshot(1280, 720).scene.balloon_actor.unwrap();
    let cue = game.render_snapshot(1280, 720).scene.kusudama.unwrap();
    assert_eq!(cue.outcome, Some((true, 400.0)));
    assert_eq!(cue.start_time_ms, 0.0);
    assert_eq!(
        (popped.kind, popped.phase),
        (tja_core::NoteType::Kusudama, 1)
    );
    assert!(
        game.flying_hits.is_empty(),
        "Kusudama pop must not use ordinary balloon fireworks"
    );
    let mut missed = make('9', 2);
    missed.report_played(76_800);
    let actor = missed
        .render_snapshot(1280, 720)
        .scene
        .balloon_actor
        .unwrap();
    let cue = missed.render_snapshot(1280, 720).scene.kusudama.unwrap();
    assert_eq!(cue.outcome, Some((false, 1500.0)));
    assert_eq!(
        cue.start_time_ms, 0.0,
        "missed head frames retain the original note start"
    );
    assert_eq!((actor.kind, actor.phase), (tja_core::NoteType::Kusudama, 2));
    let mut balloon = make('7', 2);
    balloon.report_played(4_800);
    assert!(
        balloon
            .render_snapshot(1280, 720)
            .scene
            .balloon_actor
            .is_none(),
        "ordinary balloon character starts on the first hit"
    );
    balloon.input_event_at_millis(InputKind::DonLeft, 100);
    assert_eq!(
        balloon
            .render_snapshot(1280, 720)
            .scene
            .balloon_actor
            .unwrap()
            .kind,
        tja_core::NoteType::Balloon
    );
}

#[test]
fn balloon_pop_does_not_restore_the_previous_roll_counter() {
    let chart = "BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n5008,\n7008,\n5008,\n#END\n";
    for batched in [false, true] {
        let mut game =
            Session::new_with_skin(chart, "", None, None, None, 0.0, None, true).unwrap();
        game.report_played(48_000);
        let previous = game.roll_hud_event.expect("regular roll must be visible");
        assert!(game.render_snapshot(1280, 720).scene.roll_hud.unwrap().hits > 2);
        if !batched {
            game.report_played(96_000);
            assert!(game
                .render_snapshot(1280, 720)
                .scene
                .roll_hud
                .unwrap()
                .kind
                .is_balloon());
        }
        game.report_played(134_400);
        let popped = game.render_snapshot(1280, 720);
        assert!(popped.scene.balloon_actor.is_some_and(|a| a.phase == 1));
        assert!(
            game.roll_hud_event.is_none(),
            "balloon must retire regular roll state"
        );
        assert!(
            popped.scene.roll_hud.is_none(),
            "previous count must not reappear after pop"
        );
        game.report_played(196_800);
        let next = game
            .roll_hud_event
            .expect("a new regular roll still shows its own count");
        assert_ne!(previous.0, next.0);
        assert!(game.render_snapshot(1280, 720).scene.roll_hud.is_some());
    }
}

#[test]
fn autoplay_combo_clock_uses_each_judgement_time_when_audio_updates_are_batched() {
    let make = || {
        Session::new_with_skin(
            "BPM:120\nCOURSE:Oni\n#START\n1100,\n#END\n",
            "",
            None,
            None,
            None,
            0.0,
            None,
            true,
        )
        .unwrap()
    };
    let mut batched = make();
    batched.report_played(28_800);
    let a = batched.render_snapshot(1280, 720);
    let mut frequent = make();
    for frame in (0..=28_800).step_by(480) {
        frequent.report_played(frame);
    }
    let b = frequent.render_snapshot(1280, 720);
    assert_eq!(a.scene.combo, 2);
    assert_eq!(a.scene.combo_animation.bounce_tick, 9);
    assert_eq!(a.scene.combo_animation, b.scene.combo_animation);
}

#[test]
fn roll_score_does_not_restart_the_combo_bounce_clock() {
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n15000800,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    session.report_played(0);
    assert_eq!(session.tap_at_ms(0.0, true), Some(Judge::Perfect));
    session.report_played(16_800); // 350 ms, inside the roll
    session.tap_at_ms(350.0, true);
    let snapshot = session.render_snapshot(1280, 720);
    assert_eq!(snapshot.scene.combo, 1);
    assert_eq!(snapshot.scene.roll_hits, 1);
    assert_eq!(snapshot.scene.score_add_elapsed_ms, 0.0);
    assert_eq!(
        snapshot.scene.combo_animation.bounce_tick, 12,
        "roll score must leave the previous note's settled bounce alone"
    );
}

#[test]
fn score_pulse_starts_on_add_and_restarts_active_animation_at_step_one() {
    // Hits at 0, 62.5 and 500ms. No missed intervening notes can capture
    // the last input under the default first-pending-note judgement.
    let chart = "BPM:120\nCOURSE:Oni\n#START\n11000000100000000000000000000000,\n#END\n";
    let mut session = Session::new(chart, "", None, None, None, 0.0).unwrap();
    assert_eq!(
        session
            .render_snapshot(1280, 720)
            .scene
            .score_pulse_elapsed_ms,
        None
    );
    session.report_played(0);
    assert_eq!(session.tap_at_ms(0.0, true), Some(Judge::Perfect));
    assert_eq!(
        session
            .render_snapshot(1280, 720)
            .scene
            .score_pulse_elapsed_ms,
        Some(0.0)
    );
    session.report_played(3000); // 62.5ms at 48kHz; previous pulse unfinished.
    assert_eq!(session.tap_at_ms(62.5, true), Some(Judge::Perfect));
    assert_eq!(
        session
            .render_snapshot(1280, 720)
            .scene
            .score_pulse_elapsed_ms,
        Some(13.0)
    );
    session.report_played(24000);
    assert_eq!(session.tap_at_ms(500.0, true), Some(Judge::Perfect));
    assert_eq!(
        session
            .render_snapshot(1280, 720)
            .scene
            .score_pulse_elapsed_ms,
        Some(0.0)
    );
}
