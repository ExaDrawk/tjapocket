//! Host diagnostic of the skin's `_boot` stage on the real OWM skin: the startup intro
//! (`Modules/Stages/_boot/Script.lua`) is activated and drawn like OpenTaiko's startup stage
//! (`CStageStartup` -> `LuaBackgroundWrapper`), so its APIs can be checked without a device.
//!
//! Set `TJA_OWM_CONTENT` to the content root (with `System/Open-World Memories`, `Global`, `Songs`).
//! With the `video` feature the intro really decodes; without it VIDEO is the Android no-op.

use std::path::PathBuf;

use tja_app::lua_process::LuaProcess;
use tja_app::lua_select::{LuaSelectPaths, LuaSelectScreen};
use tja_lua::api::input::{InputFrame, InputState, Pad};
use tja_lua::ExitTarget;
use tja_render::Frame;

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;

fn content_root() -> Option<PathBuf> {
    std::env::var_os("TJA_OWM_CONTENT").map(PathBuf::from)
}

#[test]
fn the_boot_stage_activates_and_draws() {
    let Some(root) = content_root() else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let process = LuaProcess::standalone(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        "ja",
        None,
    );
    process.run_load_to_end();
    let world = process.world.clone();
    let stage = process
        .registry
        .stage("_boot", false)
        .expect("the skin has a _boot stage");
    stage.borrow_mut().activate();
    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    let mut now = 0.0f64;
    let mut exit = None;
    let mut drawn = [false; 8];
    for frame_index in 0..360 {
        world
            .state::<InputState>()
            .begin_frame(InputFrame::default());
        world.set_time(now as i64, 0.016);
        let mut frame = Frame::new(&mut pixels, WIDTH, HEIGHT);
        frame.pixels.fill(0);
        let request = world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
        if pixels.iter().any(|&p| p != 0) {
            drawn[(frame_index / 45).min(7)] = true;
        }
        if let Some(request) = request {
            eprintln!("boot exit at {now:.0} ms: {:?}", request.target);
            exit = Some(request.target);
            break;
        }
        now += 16.667;
    }
    let notices = world.drain_notices();
    for notice in &notices {
        eprintln!("notice [{}]: {}", notice.script, notice.message);
    }
    for log in world.drain_logs().iter().take(40) {
        eprintln!("log: {log}");
    }
    eprintln!("drawn per 0.75 s window: {drawn:?}");
    eprintln!("crashed: {}", stage.borrow().is_crashed());
    assert!(notices.is_empty(), "the boot stage raised notices");
    // The no-op VIDEO (no `video` feature) reports itself finished, so the stage leaves at once;
    // with the feature the intro runs for its length.
    match exit {
        Some(ExitTarget::Title) | None => {}
        other => panic!("unexpected boot exit: {other:?}"),
    }
}

/// The select screen runs the `_boot` intro before its activity: with the audio clock advanced by
/// mixing (as the device's output thread does), the video keeps running, and a decide ends it.
#[test]
fn the_select_screen_runs_the_boot_intro_first() {
    let Some(root) = content_root() else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let mut screen = LuaSelectScreen::open_with_paths_and_boot(
        LuaSelectPaths {
            skin: &root.join("System/Open-World Memories"),
            global: &root.join("Global"),
            songs_root: Some(&root.join("Songs")),
            save_path: None,
        },
        "ja",
        false,
        Default::default(),
        true,
    )
    .expect("the select opens");
    let mut pixels = vec![0u32; 960 * 540];
    let mut block = vec![0.0f32; 960 * 2];
    assert!(screen.boot_running(), "the intro starts before the select");
    let mut now = 0.0f64;
    for _ in 0..30 {
        screen.render(&mut pixels, 960, 540, now);
        screen.mix_audio(&mut block);
        now += 16.667;
    }
    if cfg!(feature = "video") {
        assert!(
            screen.boot_running(),
            "the intro runs while the video plays"
        );
    } else {
        eprintln!("no video feature: the no-op intro ends at once");
    }
    // a decide skips the intro (Script.lua:222-225)
    screen.pad(Pad::DECIDE, true);
    screen.render(&mut pixels, 960, 540, now);
    now += 16.667;
    screen.pad(Pad::DECIDE, false);
    for _ in 0..5 {
        screen.render(&mut pixels, 960, 540, now);
        now += 16.667;
    }
    assert!(!screen.boot_running(), "the decide ends the intro");
    let notices = screen.notices();
    assert!(
        notices.is_empty(),
        "the boot intro raised notices: {notices:#?}"
    );
}

/// The intro with the audio mixed (as the device's output thread does): does the sound clock keep
/// the picture running, and at which position does the stage end?
#[test]
fn the_boot_intro_follows_the_mixed_audio() {
    let Some(root) = content_root() else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let process = LuaProcess::standalone(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        "ja",
        None,
    );
    process.run_load_to_end();
    let world = process.world.clone();
    let stage = process
        .registry
        .stage("_boot", false)
        .expect("the skin has a _boot stage");
    stage.borrow_mut().activate();
    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    let mut block = vec![0.0f32; 960 * 2];
    let mut now = 0.0f64;
    let mut last_report = 0;
    let mut exited = false;
    for _ in 0..600 {
        world
            .state::<InputState>()
            .begin_frame(InputFrame::default());
        world.set_time(now as i64, 0.016);
        let mut frame = Frame::new(&mut pixels, WIDTH, HEIGHT);
        frame.pixels.fill(0);
        let exit = world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
        process
            .audio
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mix(&mut block);
        if let Some(exit) = exit {
            let bank = process.audio.lock().unwrap_or_else(|e| e.into_inner());
            eprintln!(
                "boot exit at {now:.0} ms -> {:?}; out_ms={:.0}",
                exit.target,
                bank.out_ms()
            );
            exited = true;
            break;
        }
        if (now as i64) / 2000 != last_report {
            last_report = (now as i64) / 2000;
            let bank = process.audio.lock().unwrap_or_else(|e| e.into_inner());
            eprintln!(
                "t={now:.0} out_ms={:.0} voices={:?}",
                bank.out_ms(),
                bank.counts()
            );
        }
        now += 16.667;
    }
    assert!(!exited, "the intro ended while the audio clock advanced");
}

#[test]
fn a_decide_leaves_the_boot_stage() {
    let Some(root) = content_root() else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let process = LuaProcess::standalone(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        "ja",
        None,
    );
    process.run_load_to_end();
    let world = process.world.clone();
    let stage = process
        .registry
        .stage("_boot", false)
        .expect("the skin has a _boot stage");
    stage.borrow_mut().activate();
    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    let mut now = 0.0f64;
    let mut exit = None;
    for frame_index in 0..120 {
        let pressed = if frame_index == 2 {
            Pad::DECIDE.into()
        } else {
            Default::default()
        };
        world.state::<InputState>().begin_frame(InputFrame {
            pressed,
            ..Default::default()
        });
        world.set_time(now as i64, 0.016);
        let mut frame = Frame::new(&mut pixels, WIDTH, HEIGHT);
        frame.pixels.fill(0);
        if let Some(request) = world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame()) {
            eprintln!("decide exit at {now:.0} ms: {:?}", request.target);
            exit = Some(request.target);
            break;
        }
        now += 16.667;
    }
    for notice in world.drain_notices() {
        eprintln!("notice [{}]: {}", notice.script, notice.message);
    }
    assert_eq!(
        exit,
        Some(ExitTarget::Title),
        "decide leaves the boot stage to the title"
    );
}
