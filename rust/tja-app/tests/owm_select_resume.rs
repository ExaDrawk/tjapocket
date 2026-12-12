//! Host diagnostic: the OWM song select after a play (deactivate/reactivate the same activity).
//! Set `TJA_OWM_CONTENT` to the content root to run it.

use std::path::PathBuf;

use tja_app::lua_select::{LuaSelectPaths, LuaSelectScreen};
use tja_lua::api::input::Pad;

fn run(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, ms: f64) {
    let until = *now + ms;
    while *now < until {
        screen.render(pixels, 960, 540, *now);
        *now += 16.667;
    }
}

fn press(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, pad: Pad) {
    screen.pad(pad, true);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
    screen.pad(pad, false);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
}

fn opaque(frame: &[u32]) -> usize {
    frame.iter().filter(|p| **p >> 24 != 0).count()
}

#[test]
fn the_lua_select_redraws_after_a_play() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    if let Some(budget) = std::env::var("TJA_FILE_CACHE_BUDGET")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
    {
        tja_skin::set_file_cache_budget(budget);
        eprintln!("file cache budget set to {budget}");
    }
    let mut screen = LuaSelectScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&root.join("Songs")),
        "ja",
        false,
    )
    .expect("the select opens");
    screen.set_ignore_song_unlockables(true);
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;
    run(&mut screen, &mut pixels, &mut now, 1000.0);
    let before = opaque(screen.logical());
    eprintln!("before: opaque={before} notices={:?}", screen.notices());
    eprintln!(
        "memory at select: cpu={:?} gpu={:?} file={:?} origins={}",
        tja_render::live_texture_stats(),
        tja_render_gpu::gpu_texture_stats(),
        tja_skin::file_cache_stats(),
        tja_render::live_texture_origins()
    );

    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
    run(&mut screen, &mut pixels, &mut now, 200.0);
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 900.0);
    for _ in 0..3 {
        press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
        run(&mut screen, &mut pixels, &mut now, 150.0);
    }
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    let request = screen.play_request();
    eprintln!("play request: {request:?} notices={:?}", screen.notices());
    assert!(request.is_some(), "no song mounted");

    // The activity is reactivated after the play (NativeLuaSelectActivity.onResume).
    screen.resume();
    run(&mut screen, &mut pixels, &mut now, 1000.0);
    let after = opaque(screen.logical());
    let notices = screen.notices();
    eprintln!("after: opaque={after} notices={notices:#?}");
    eprintln!(
        "memory after play: cpu={:?} gpu={:?} file={:?} origins={}",
        tja_render::live_texture_stats(),
        tja_render_gpu::gpu_texture_stats(),
        tja_skin::file_cache_stats(),
        tja_render::live_texture_origins()
    );
    // With the screen gone, what is still alive belongs to the process-wide stores.
    let process_world = screen.world().clone();
    drop(screen);
    eprintln!(
        "memory after screen drop (world alive): cpu={:?} origins={}",
        tja_render::live_texture_stats(),
        tja_render::live_texture_origins()
    );
    drop(process_world);
    eprintln!(
        "memory after world drop: cpu={:?} origins={}",
        tja_render::live_texture_stats(),
        tja_render::live_texture_origins()
    );
    assert!(
        notices.is_empty(),
        "the select raised notices after the play: {notices:#?}"
    );
    assert!(
        after * 2 > before,
        "the select drew much less after the play: {before} -> {after}"
    );
}

/// Enters the title stage through the boot and reactivates it the way the select does on a return
/// from a play (`LuaSelectScreen::resume`). The title must draw its menu again.
#[test]
fn the_title_redraws_after_a_return() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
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
    let mut now = 0.0f64;
    run(&mut screen, &mut pixels, &mut now, 500.0);
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    run(&mut screen, &mut pixels, &mut now, 4000.0);
    eprintln!(
        "stage: {:?} notices={:?}",
        screen.stage_name(),
        screen.notices()
    );
    eprintln!(
        "memory at title: cpu={:?} gpu={:?} file={:?} origins={}",
        tja_render::live_texture_stats(),
        tja_render_gpu::gpu_texture_stats(),
        tja_skin::file_cache_stats(),
        tja_render::live_texture_origins()
    );
    assert_eq!(screen.stage_name().as_deref(), Some("_title"));

    eprintln!("profile before resume: {}", screen.profile_report());
    let started = std::time::Instant::now();
    screen.resume();
    eprintln!("resume took {:?}", started.elapsed());
    run(&mut screen, &mut pixels, &mut now, 2000.0);
    let notices = screen.notices();
    eprintln!(
        "after resume stage: {:?} notices={notices:#?}",
        screen.stage_name()
    );
    eprintln!(
        "memory after resume: cpu={:?} gpu={:?} file={:?} origins={}",
        tja_render::live_texture_stats(),
        tja_render_gpu::gpu_texture_stats(),
        tja_skin::file_cache_stats(),
        tja_render::live_texture_origins()
    );
    eprintln!("profile after resume: {}", screen.profile_report());
    assert!(
        notices.is_empty(),
        "the title raised notices after the return: {notices:#?}"
    );
}

/// The same return while the title's enter transition is still running (the play started
/// before the fade-in finished).
#[test]
fn the_title_redraws_when_resumed_mid_transition() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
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
    let mut now = 0.0f64;
    run(&mut screen, &mut pixels, &mut now, 500.0);
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    run(&mut screen, &mut pixels, &mut now, 200.0);
    eprintln!("stage before resume: {:?}", screen.stage_name());
    screen.resume();
    run(&mut screen, &mut pixels, &mut now, 4000.0);
    let notices = screen.notices();
    eprintln!(
        "after mid-transition resume stage: {:?} notices={notices:#?}",
        screen.stage_name()
    );
    assert!(
        notices.is_empty(),
        "the title raised notices after the return: {notices:#?}"
    );
}
