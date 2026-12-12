//! Host cost probe of the Open-World Memories Lua result screen for a 7-song dan:
//! the per-frame breakdown the device shows as 60 Hz frames.
//!
//! The APK's Rust side is a release build, so run this in release:
//! `cargo test -p tja-app --release --test lua_result_frame_cost -- --ignored --nocapture`
//!
//! Per frame it prints the Lua step (the whole draw call), the GPU recording
//! part inside it (texture/text/bake sections from the profile), and the wgpu
//! replay of the recorded list (the GPU submit on the device).

use std::path::PathBuf;

use tja_app::lua_result::{dan_result_info, LuaResultScreen, ResultHost};
use tja_core::{
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSongResult, DanTickColor, PlayResultTja,
};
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
const W: usize = 2400;
const H: usize = 1080;
const FRAMES: usize = 240;

// Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
#[allow(clippy::too_many_arguments)]
fn exam(
    slot: i32,
    kind: DanExamType,
    individual: bool,
    red: i32,
    gold: i32,
    less: bool,
    song_index: usize,
    value: f64,
    status: DanExamStatus,
) -> DanExamResult {
    DanExamResult {
        exam: DanExam {
            slot,
            kind,
            individual,
            red_value: red,
            gold_value: gold,
            less,
        },
        song_index,
        song_title: String::new(),
        value,
        status,
    }
}

/// Seven songs, the shape of the OWM 七曲 courses: per-song rows and per-song exams.
fn seven_song_play() -> PlayResultTja {
    let titles = [
        "RPG",
        "季曲",
        "Kill My Fortune",
        "Phoenix",
        "Taiko Time",
        "Mada Saitama",
        "IOSYS",
    ];
    let song = |index: usize| DanSongResult {
        title: titles[index].to_string(),
        subtitle: String::new(),
        difficulty: 3,
        level: 7,
        level_decimal: Some(7.0),
        score: 1_000_000,
        perfect: 400,
        good: 0,
        bad: 0,
        roll_hits: 20,
        max_combo: 400,
        tick: index as i32,
        tick_color: DanTickColor::WHITE,
        title_show: false,
    };
    let mut exams = vec![
        exam(
            1,
            DanExamType::Gauge,
            false,
            92,
            100,
            false,
            0,
            100.0,
            DanExamStatus::BetterSuccess,
        ),
        exam(
            2,
            DanExamType::JudgeBad,
            false,
            35,
            16,
            true,
            0,
            0.0,
            DanExamStatus::BetterSuccess,
        ),
        exam(
            3,
            DanExamType::Accuracy,
            false,
            88,
            94,
            false,
            0,
            100.0,
            DanExamStatus::BetterSuccess,
        ),
    ];
    for index in 0..7 {
        exams.push(exam(
            4,
            DanExamType::Roll,
            true,
            18,
            24,
            false,
            index,
            22.0,
            DanExamStatus::Success,
        ));
        exams.push(exam(
            5,
            DanExamType::JudgeBad,
            true,
            10,
            5,
            true,
            index,
            0.0,
            DanExamStatus::BetterSuccess,
        ));
    }
    PlayResultTja {
        regular: Default::default(),
        score: 7_000_000,
        rank_ceiling: 7_000_000,
        perfect: 2800,
        good: 0,
        bad: 0,
        roll_hits: 140,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 2800,
        gauge: 100.0,
        cleared: true,
        total_notes: 2800,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        dan_song_results: (0..7).map(song).collect(),
        dan_exam_results: exams,
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: Some(6),
        dan_overall_status: Some(DanExamStatus::Success),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn host() -> ResultHost {
    ResultHost {
        title: "七段".into(),
        player_side: 0,
        saved: false,
        previous_best_score: 0,
        ..Default::default()
    }
}

#[test]
#[ignore = "cost probe, run in release with --ignored --nocapture"]
fn owm_dan_result_frame_cost() {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let mut screen = LuaResultScreen::open(&skin, &global, "results_dan", "ja", true)
        .expect("the dan result opens");
    screen
        .activate(&dan_result_info(&seven_song_play(), &host()))
        .expect("the result activates");
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let mut recorder = GpuFrameRecorder::new(1920, 1080);
    let mut out = vec![0u32; W * H];
    let mut now = 0.0;
    let (mut step_sum, mut replay_sum) = (0.0f64, 0.0f64);
    for frame in 0..FRAMES {
        recorder.clear();
        let start = std::time::Instant::now();
        screen.render_gpu(&mut recorder, now);
        let step = start.elapsed();
        let replay_start = std::time::Instant::now();
        let _ = renderer.render(&recorder);
        let replay = replay_start.elapsed();
        let profile = screen.profile_report();
        step_sum += step.as_secs_f64() * 1000.0;
        replay_sum += replay.as_secs_f64() * 1000.0;
        if frame % 30 == 0 || frame < 6 {
            println!(
                "frame={frame:3} now={now:7.0}ms draws={:4} step_ms={:7.2} replay_ms={:6.2} {profile}",
                recorder.draws.len(),
                step.as_secs_f64() * 1000.0,
                replay.as_secs_f64() * 1000.0,
            );
        }
        now += 1000.0 / 60.0;
    }
    println!(
        "average over {FRAMES} frames: step_ms={:.2} replay_ms={:.2}",
        step_sum / FRAMES as f64,
        replay_sum / FRAMES as f64
    );
    // The bitmap blit the CPU path also pays (once per frame).
    let start = std::time::Instant::now();
    screen.render(&mut out, W, H, now);
    println!(
        "cpu render+blit_ms={:.2}",
        start.elapsed().as_secs_f64() * 1000.0
    );
}
