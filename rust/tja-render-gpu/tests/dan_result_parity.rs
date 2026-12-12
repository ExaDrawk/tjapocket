//! CPU vs GPU parity for the Open-World Memories dan result screen.
//!
//! The result renderer writes some layers pixel by pixel (the rainbow plate
//! ramp and the stage background's luma stops). On a GPU frame those layers
//! are rasterized into a scratch surface and recorded as one premultiplied
//! sprite; this test replays the recorded list and compares it with the CPU
//! raster.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_core::{
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSongResult, DanTickColor, PlayResultTja,
};
use tja_render::gpu::GpuFrameRecorder;
use tja_render::Frame;
use tja_render_gpu::GpuRenderer;
use tja_skin::ResultSkin;

fn skin_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko")
}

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

fn pc_result() -> PlayResultTja {
    use DanExamStatus::{BetterSuccess, Success};
    let song_rows = vec![
        DanSongResult {
            title: "RPG".into(),
            subtitle: String::new(),
            difficulty: 3,
            level: 6,
            level_decimal: Some(6.0),
            score: 1_028_604,
            perfect: 345,
            good: 0,
            bad: 0,
            roll_hits: 65,
            max_combo: 345,
            tick: 0,
            tick_color: DanTickColor::WHITE,
            title_show: false,
        },
        DanSongResult {
            title: "季曲".into(),
            subtitle: "～Seasons of Asia～".into(),
            difficulty: 3,
            level: 7,
            level_decimal: Some(7.0),
            score: 1_069_527,
            perfect: 536,
            good: 0,
            bad: 0,
            roll_hits: 80,
            max_combo: 536,
            tick: 2,
            tick_color: DanTickColor(0x00FF_FFFF),
            title_show: false,
        },
        DanSongResult {
            title: "Kill My Fortune".into(),
            subtitle: "アリスシャッハと魔法の楽団".into(),
            difficulty: 3,
            level: 7,
            level_decimal: Some(7.0),
            score: 906_959,
            perfect: 627,
            good: 0,
            bad: 0,
            roll_hits: 31,
            max_combo: 627,
            tick: 4,
            tick_color: DanTickColor(0x00FF_FFFF),
            title_show: false,
        },
    ];
    let dan_exam_results = vec![
        exam(
            1,
            DanExamType::Gauge,
            false,
            97,
            100,
            false,
            0,
            100.0,
            BetterSuccess,
        ),
        exam(
            2,
            DanExamType::JudgePerfect,
            false,
            934,
            980,
            false,
            0,
            1508.0,
            BetterSuccess,
        ),
        exam(
            3,
            DanExamType::JudgeBad,
            false,
            30,
            15,
            true,
            0,
            0.0,
            BetterSuccess,
        ),
        exam(
            4,
            DanExamType::Roll,
            true,
            29,
            33,
            false,
            0,
            65.0,
            BetterSuccess,
        ),
        exam(4, DanExamType::Roll, true, 29, 33, false, 1, 80.0, Success),
        exam(4, DanExamType::Roll, true, 29, 33, false, 2, 31.0, Success),
    ];
    PlayResultTja {
        regular: Default::default(),
        score: 3_005_090,
        rank_ceiling: 3_005_090,
        perfect: 1508,
        good: 0,
        bad: 0,
        roll_hits: 176,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 1508,
        gauge: 100.0,
        cleared: true,
        total_notes: 1684,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        dan_song_results: song_rows,
        dan_exam_results,
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: Some(DanExamStatus::Success),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn write_png(path: &Path, pixels: &[u32], width: usize, height: usize) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
        .collect();
    writer.write_image_data(&rgba).unwrap();
}

fn compare(cpu: &[u32], gpu: &[u32]) -> (usize, i32, usize, usize) {
    let mut over = 0;
    let mut max = 0;
    let mut mask = 0;
    let mut exact = 0;
    for (a, b) in cpu.iter().zip(gpu) {
        if a == b {
            exact += 1;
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
    (over, max, mask, exact)
}

#[test]
fn owm_dan_result_matches() {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let root = skin_root();
    if !root.exists() {
        eprintln!("skip: missing OWM skin at {}", root.display());
        return;
    }
    let mut cpu_skin = ResultSkin::load(&root).unwrap();
    let mut gpu_skin = ResultSkin::load(&root).unwrap();
    let result = pc_result();
    let (w, h) = (1920usize, 1080usize);
    let out = std::env::var_os("TJA_GPU_OUT").map(PathBuf::from);
    for page in [1u8, 2u8] {
        for ms in [3000.0f64, 15000.0] {
            let mut cpu_pixels = vec![0u32; w * h];
            cpu_skin.set_debug_dan_page(page);
            cpu_skin.draw(
                &mut Frame::new(&mut cpu_pixels, w, h),
                1.0,
                &result,
                "初段",
                5,
                10,
                ms,
                false,
                None,
                -1,
                -1,
            );
            let mut recorder = GpuFrameRecorder::new(w, h);
            gpu_skin.set_debug_dan_page(page);
            gpu_skin.draw(
                &mut Frame::new_gpu(&mut recorder, 0.0, 0.0),
                1.0,
                &result,
                "初段",
                5,
                10,
                ms,
                false,
                None,
                -1,
                -1,
            );
            let gpu_pixels = renderer.render(&recorder);
            if let Some(dir) = &out {
                std::fs::create_dir_all(dir).unwrap();
                let name = format!("dan-result-p{page}-{ms}");
                write_png(&dir.join(format!("{name}-cpu.png")), &cpu_pixels, w, h);
                write_png(&dir.join(format!("{name}-gpu.png")), &gpu_pixels, w, h);
            }
            let (over, max, mask, exact) = compare(&cpu_pixels, &gpu_pixels);
            let total = w * h;
            eprintln!(
                "page {page} at {ms}ms: draws={} exact={:.2}% over8={} ({:.2}%) mask={mask} max={max}",
                recorder.draws.len(),
                exact as f64 * 100.0 / total as f64,
                over,
                over as f64 * 100.0 / total as f64,
            );
            assert!(
                mask * 1000 < total,
                "page {page} {ms}ms: structural alpha mismatch {mask}"
            );
            assert!(
                over * 20 < total,
                "page {page} {ms}ms: too many pixels over tolerance {over}"
            );
        }
    }
}
