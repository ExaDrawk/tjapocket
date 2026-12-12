//! Host probe of the Open-World Memories dan promotion screen (results_dan Script.lua's `grade` page):
//! renders it at 120 Hz with the pocket-simple character, on the CPU and the GPU present path from the
//! same drawing pass (`render_tee`), and prints the per-frame cost profile.
//!
//! Run in release (the APK's Rust side is release):
//! `cargo test -p tja-app --release --test dan_promotion_probe -- --ignored --nocapture`
//! It writes the frames under `TJAPOCKET_PROBE_OUT` (or a temporary folder) when that folder exists.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_app::lua_result::{dan_result_info, LuaResultScreen, ResultHost};
use tja_core::{DanSongResult, DanTickColor, PlayResultTja};
use tja_lua::api::input::Pad;
use tja_lua::api::result_info::ResultDanGrade;
use tja_lua::api::savefile::SaveState;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}
fn pocket_chara_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple/Graphics/11_Characters/0")
}
fn out_dir() -> PathBuf {
    std::env::var_os("TJAPOCKET_PROBE_OUT")
        .map(PathBuf::from)
        .map(|root| root.join("dan-promo/host"))
        .unwrap_or_else(|| std::env::temp_dir().join("tjapocket-dan-promo-host"))
}
const W: usize = 1920;
const H: usize = 1080;

fn play() -> PlayResultTja {
    let song = DanSongResult {
        title: "CITYSCAPE".into(),
        subtitle: String::new(),
        difficulty: 3,
        level: 7,
        level_decimal: Some(7.0),
        score: 0,
        perfect: 10,
        good: 0,
        bad: 0,
        roll_hits: 0,
        max_combo: 10,
        tick: 0,
        tick_color: DanTickColor::WHITE,
        title_show: false,
    };
    PlayResultTja {
        regular: Default::default(),
        score: 125_000,
        rank_ceiling: 125_000,
        perfect: 10,
        good: 0,
        bad: 0,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 10,
        gauge: 18.0,
        cleared: true,
        total_notes: 10,
        branch: 0,
        full_combo: false,
        all_perfect: false,
        dan_song_results: vec![song],
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: Some(0),
        dan_overall_status: Some(tja_core::DanExamStatus::Success),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn write_png(path: &Path, pixels: &[u32]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), W as u32, H as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
        .collect();
    writer.write_image_data(&rgba).unwrap();
}

fn press(
    screen: &mut LuaResultScreen,
    recorder: &mut GpuFrameRecorder,
    pixels: &mut [u32],
    now: &mut f64,
    pad: Pad,
) {
    screen.pad(pad, true);
    screen.render_tee(recorder, pixels, W, H, *now);
    recorder.clear();
    *now += 1000.0 / 120.0;
    screen.pad(pad, false);
    screen.render_tee(recorder, pixels, W, H, *now);
    recorder.clear();
    *now += 1000.0 / 120.0;
}

#[test]
#[ignore = "host probe, run in release with --ignored --nocapture"]
fn dan_promotion_grade_page_120hz() {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let out = out_dir();

    // The character the device selected: pocket-simple's, under Global/Characters.
    let chara_root =
        std::env::temp_dir().join(format!("tja-dan-promo-chara-{}", std::process::id()));
    let _ = fs::remove_dir_all(&chara_root);
    copy_dir(&global, &chara_root.join("Global"));
    if let Ok(script) = fs::read(pc_reference_dir().join("CharaScript.lua")) {
        fs::write(chara_root.join("CharaScript.lua"), script).unwrap();
    }
    let chara = chara_root.join("Global/Characters/00 - Nijiiro");
    copy_dir(&pocket_chara_dir(), &chara);

    let mut screen = LuaResultScreen::open(
        &skin,
        &chara_root.join("Global"),
        "results_dan",
        "ja",
        false,
    )
    .expect("the dan result opens");
    let world = screen.world().clone();
    world
        .state::<SaveState>()
        .with(&world, 0, |data| data.character = "00 - Nijiiro".into());
    let mut host = ResultHost {
        title: "Final Grade Test".into(),
        saved: true,
        dan_grade_change: 1,
        dan_grade: ResultDanGrade {
            title: "Fina".into(),
            gold: false,
            tier: 0,
        },
        ..Default::default()
    };
    host.previous_nameplate_dan = ResultDanGrade {
        title: "初段".into(),
        gold: false,
        tier: 0,
    };
    screen
        .activate(&dan_result_info(&play(), &host))
        .expect("the result activates");

    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let mut recorder = GpuFrameRecorder::new(W, H);
    let mut pixels = vec![0u32; W * H];
    // GPU-only cost run: records the frame exactly as the device's GPU present path does, without the CPU raster.
    let gpu_only = std::env::var_os("TJA_DAN_PROMO_GPU_ONLY").is_some();
    let mut now = 0.0;
    while now <= 8000.0 {
        screen.render_tee(&mut recorder, &mut pixels, W, H, now);
        recorder.clear();
        now += 500.0;
    }
    press(
        &mut screen,
        &mut recorder,
        &mut pixels,
        &mut now,
        Pad::DECIDE,
    );
    press(
        &mut screen,
        &mut recorder,
        &mut pixels,
        &mut now,
        Pad::DECIDE,
    );

    let mut ms = 0.0;
    let mut frame_no = 0i64;
    while ms <= 12_000.0 {
        recorder.clear();
        let start = std::time::Instant::now();
        if gpu_only {
            screen.render_gpu(&mut recorder, now);
        } else {
            screen.render_tee(&mut recorder, &mut pixels, W, H, now);
        }
        let step = start.elapsed();
        let replay_start = std::time::Instant::now();
        let gpu = renderer.render(&recorder);
        let replay = replay_start.elapsed();
        let profile = screen.profile_report();
        let (tex_count, tex_bytes) = renderer.texture_cache_stats();
        let (late, max) = if gpu_only {
            (0, 0)
        } else {
            let mut late = 0usize;
            let mut max = 0i32;
            for (a, b) in pixels.iter().zip(gpu.iter()) {
                let d = (0..4)
                    .map(|s| (((a >> (s * 8)) & 255) as i32 - ((b >> (s * 8)) & 255) as i32).abs())
                    .max()
                    .unwrap_or(0);
                max = max.max(d);
                if d > 8 {
                    late += 1;
                }
            }
            (late, max)
        };
        println!(
            "ms={ms:7.0} draws={:4} gpu_tex={tex_count} gpu_tex_mb={:.1} step_ms={:7.2} replay_ms={:7.2} gpu_diff_px={late} gpu_max={max} {profile}",
            recorder.draws.len(),
            tex_bytes as f64 / (1024.0 * 1024.0),
            step.as_secs_f64() * 1000.0,
            replay.as_secs_f64() * 1000.0,
        );
        if out.is_dir() && !gpu_only && frame_no % 60 == 0 {
            write_png(&out.join(format!("cpu-{ms:06.0}ms.png")), &pixels);
            write_png(&out.join(format!("gpu-{ms:06.0}ms.png")), &gpu);
        }
        now += 1000.0 / 120.0;
        ms += 1000.0 / 120.0;
        frame_no += 1;
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    eprintln!("notices {notices:?}");
    let _ = fs::remove_dir_all(&chara_root);
}
