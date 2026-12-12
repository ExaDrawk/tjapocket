//! Host test of the Lua song select (`song_select_core`) on the real OWM skin: it draws, takes a decide and
//! raises no notice. Set `TJA_OWM_CONTENT` to the content root to run it.
//!
//! Not yet covered (stage 2 continues): walking the list to the difficulty bars and reaching `"play"`. Tried
//! decide/right rounds (25), the `songOnly` config and a slot-0 save: the screen reacts and draws, but no song
//! mounts. Next: a host-side diagnostic of the activity's state (the sandbox has no Lua `debug` library).

use std::path::PathBuf;

use tja_app::lua_select::LuaSelectScreen;
use tja_lua::api::input::Pad;
use tja_lua::api::sound::SoundGroup;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

/// Draws one frame through the tee (CPU logical frame and GPU list) and
/// compares the replayed GPU frame with the CPU one. Texel-boundary sampling
/// may differ by design; position, shape and presence may not.
fn assert_gpu_matches(screen: &mut LuaSelectScreen, now: f64) {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping the GPU parity frame");
        return;
    };
    let mut recorder = GpuFrameRecorder::new(1920, 1080);
    let mut out = vec![0u32; 960 * 540];
    screen.render_tee(&mut recorder, &mut out, 960, 540, now);
    let cpu = screen.logical();
    let gpu = renderer.render(&recorder);
    let (mut over, mut mask, mut max) = (0usize, 0usize, 0i32);
    for (a, b) in cpu.iter().zip(&gpu) {
        if a == b {
            continue;
        }
        let ca = [
            (a >> 24) as i32,
            ((a >> 16) & 255) as i32,
            ((a >> 8) & 255) as i32,
            (a & 255) as i32,
        ];
        let cb = [
            (b >> 24) as i32,
            ((b >> 16) & 255) as i32,
            ((b >> 8) & 255) as i32,
            (b & 255) as i32,
        ];
        let delta = ca.iter().zip(cb).map(|(x, y)| (x - y).abs()).max().unwrap();
        max = max.max(delta);
        if delta > 8 {
            over += 1;
        }
        if (ca[0] == 0) != (cb[0] == 0) {
            mask += 1;
        }
    }
    eprintln!(
        "select GPU parity: draws={} over8={over} mask={mask} max={max}",
        recorder.draws.len()
    );
    assert_eq!(mask, 0, "structural alpha mismatch");
    assert!(
        over * 50 < 1920 * 1080,
        "too many pixels over tolerance {over}"
    );
}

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

#[test]
fn the_lua_select_draws_and_takes_a_decide() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut screen = LuaSelectScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&root.join("Songs")),
        "ja",
        false,
    )
    .expect("the select opens");
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;
    for _ in 0..30 {
        screen.render(&mut pixels, 960, 540, now);
        now += 16.667;
    }
    assert!(pixels.iter().any(|&p| p != 0), "the select drew nothing");
    assert_gpu_matches(&mut screen, now);
    // a decide on the first entry: the activity reacts without an error
    screen.pad(Pad::DECIDE, true);
    screen.render(&mut pixels, 960, 540, now);
    now += 16.667;
    screen.pad(Pad::DECIDE, false);
    for _ in 0..30 {
        screen.render(&mut pixels, 960, 540, now);
        now += 16.667;
    }
    let notices = screen.notices();
    assert!(
        notices.is_empty(),
        "the select raised notices: {notices:#?}"
    );
}

/// Walks OWM's song select with the pads a player really has (P1's direct keys: the right rim to move,
/// the right/left face to decide: `Global/Modules/Lib/Input/NavInput.lua`) and waits out the folder and
/// screen animations, then checks that a difficulty choice mounts the song and answers `"play"`.
#[test]
fn the_lua_select_reaches_a_play_with_the_player_one_pads() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut screen = LuaSelectScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&root.join("Songs")),
        "ja",
        false,
    )
    .expect("the select opens");
    // the publish save has no song unlocks; C# IgnoreSongUnlockables opens every song
    screen.set_ignore_song_unlockables(true);
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;
    run(&mut screen, &mut pixels, &mut now, 1000.0);
    // open the first folder, wait for its animation
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    // the opened folder starts on its "Return" entry: move to the first song
    press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
    run(&mut screen, &mut pixels, &mut now, 200.0);
    // choose the first song, wait for the difficulty screen transition (0.5 s)
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 900.0);
    // move off the "back" bar to the first real difficulty, then choose it
    for _ in 0..3 {
        press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
        run(&mut screen, &mut pixels, &mut now, 150.0);
    }
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    let request = screen.play_request();
    let notices = screen.notices();
    assert!(
        notices.is_empty(),
        "the select raised notices: {notices:#?}"
    );
    assert!(
        request.is_some(),
        "no song mounted after the difficulty choice"
    );
}

/// The skin's preview: moving onto a song loads its audio through `SHARED:GetSharedSound("presound")` and
/// plays it (the C# select's preview path is the same shared sound, `song_select_core` Script.lua:800-860).
/// The songs here sit outside the skin and `Global`, as on the device (`files/Songs`), so this also covers
/// the C# absolute-path rule; the counts are for `SongPreview` only, because a cursor move's `Skip` would
/// otherwise satisfy a whole-bank count.
#[test]
fn the_lua_select_previews_the_selected_song() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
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
    // open the first folder, move from its "Return" entry to the first song
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
    run(&mut screen, &mut pixels, &mut now, 1200.0);
    let (loaded, playing) = screen.audio_group_counts(SoundGroup::SongPreview);
    assert!(loaded > 0, "the preview sound was never loaded");
    assert!(
        playing > 0,
        "the preview is not playing ({loaded} loaded, {playing} playing)"
    );
    // the cursor move's Skip has ended by now; only the looping preview can still mix
    run(&mut screen, &mut pixels, &mut now, 1000.0);
    let mut block = vec![0.0f32; 960 * 2];
    screen.mix_audio(&mut block);
    assert!(
        block.iter().any(|sample| sample.abs() > 0.0),
        "the preview mixes silence"
    );
}

/// Records one frame's cost of the Lua select on the host (960x540 output, the logical frame is 1920x1080):
/// the step plus the blit, after a warm-up, as average / p95 / max in ms. The device logs the same per
/// frame in the activity.
#[test]
fn the_lua_select_frame_time_is_recorded() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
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
    let mut times = Vec::new();
    for _ in 0..120 {
        let start = std::time::Instant::now();
        screen.render(&mut pixels, 960, 540, now);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        now += 16.667;
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let average = times.iter().sum::<f64>() / times.len() as f64;
    let p95 = times[times.len() * 95 / 100];
    let max = times[times.len() - 1];
    eprintln!(
        "lua select frame ms: avg={average:.2} p95={p95:.2} max={max:.2} (host, 960x540 output)"
    );
    assert!(average < 1000.0, "a frame takes {average:.1} ms");
}

fn save_shot(dir: &std::path::Path, name: &str, pixels: &[u32], width: u32, height: u32) {
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).expect("the shot file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("the png header");
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for &pixel in pixels {
        data.extend_from_slice(&[
            ((pixel >> 16) & 0xff) as u8,
            ((pixel >> 8) & 0xff) as u8,
            (pixel & 0xff) as u8,
            ((pixel >> 24) & 0xff) as u8,
        ]);
    }
    writer.write_image_data(&data).expect("the png data");
}

/// Diagnostic: writes a PNG after each step (`TJA_SELECT_SHOTS` = output folder), to see which screen the
/// walk is on. Not a gate.
#[test]
fn the_lua_select_walk_screenshots() {
    let (Some(root), Some(shots)) = (
        std::env::var_os("TJA_OWM_CONTENT"),
        std::env::var_os("TJA_SELECT_SHOTS"),
    ) else {
        eprintln!("skipped: TJA_OWM_CONTENT or TJA_SELECT_SHOTS is not set");
        return;
    };
    let root = PathBuf::from(root);
    let shots = PathBuf::from(shots);
    std::fs::create_dir_all(&shots).expect("the shots folder");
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
    save_shot(&shots, "00-start", &pixels, 960, 540);
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    save_shot(&shots, "01-after-decide", &pixels, 960, 540);
    // the opened folder starts on its "Return" entry: move to the first song
    press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
    run(&mut screen, &mut pixels, &mut now, 200.0);
    save_shot(&shots, "01b-after-move", &pixels, 960, 540);
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 900.0);
    save_shot(&shots, "02-after-second-decide", &pixels, 960, 540);
    for step in 1..=3 {
        press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
        run(&mut screen, &mut pixels, &mut now, 150.0);
        save_shot(&shots, &format!("03-right-{step}"), &pixels, 960, 540);
    }
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    save_shot(&shots, "04-after-final-decide", &pixels, 960, 540);
    eprintln!("play request: {:?}", screen.play_request());
}
