//! Diagnostic sweep of the dan-fail ending (`Graphics/5_Game/9_End/Dan_Fail`: "Course Failed..." over the gates,
//! the two speech bubbles) that runs before the dan result, against the PC capture `auto-result.png`.
//!
//! The ending's speech line is `Speech/ja/<n>.png` with `n` drawn at random (0-4) per play, in OpenTaiko as in
//! Pocket, so the bubble text of one run may differ from the capture's; the bubble region is reported separately.
//! Off unless `TJA_ENDING_SWEEP=1` is set.

use std::fmt::Write as _;
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_core::{
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSongResult, DanTickColor, PlayResultTja,
};
use tja_render::Frame;
use tja_skin::ending::EndingSkin;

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
fn owm_skin() -> PathBuf {
    pc_reference_dir()
        .join("System")
        .join("Open-World Memories")
}
fn probe_path(relative: &str) -> PathBuf {
    std::env::var_os("TJAPOCKET_PROBE_OUT")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(relative)
}
const W: usize = 1920;
const H: usize = 1080;
const END_MS: f64 = 8000.0;
const STEP_MS: f64 = 1000.0 / 30.0;
/// The two bubbles of the capture: left pink (x 20..640, y 700..925), right blue (x 1250..1890, y 805..1065).
const BUBBLES: [(usize, usize, usize, usize); 2] = [(20, 700, 640, 925), (1250, 805, 1890, 1065)];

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

/// The 例段 run that failed (the figures of the capture, as `results_dan_rust_vs_pc.rs`).
fn failed_play() -> PlayResultTja {
    let song = |roll: i64| DanSongResult {
        title: String::new(),
        subtitle: String::new(),
        difficulty: 3,
        level: 7,
        level_decimal: Some(7.0),
        score: 0,
        perfect: 0,
        good: 0,
        bad: 0,
        roll_hits: roll,
        max_combo: 0,
        tick: 5,
        tick_color: DanTickColor(0x0000_AAFF),
        title_show: false,
    };
    PlayResultTja {
        regular: Default::default(),
        score: 3_004_390,
        rank_ceiling: 3_004_390,
        perfect: 2577,
        good: 0,
        bad: 0,
        roll_hits: 103,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 2577,
        gauge: 100.0,
        cleared: false,
        total_notes: 2680,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        dan_song_results: vec![song(24), song(64), song(15)],
        dan_exam_results: vec![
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
            exam(
                4,
                DanExamType::Roll,
                true,
                18,
                24,
                false,
                0,
                24.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                4,
                DanExamType::Roll,
                true,
                40,
                62,
                false,
                1,
                64.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                4,
                DanExamType::Roll,
                true,
                16,
                24,
                false,
                2,
                15.0,
                DanExamStatus::Failure,
            ),
            exam(
                5,
                DanExamType::JudgeBad,
                true,
                10,
                5,
                true,
                0,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                5,
                DanExamType::JudgeBad,
                true,
                15,
                8,
                true,
                1,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                5,
                DanExamType::JudgeBad,
                true,
                25,
                15,
                true,
                2,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
        ],
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: Some(2),
        dan_overall_status: Some(DanExamStatus::Failure),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn read_png(path: &Path) -> Vec<[u8; 3]> {
    let file = fs::File::open(path).expect("the PC capture opens");
    let mut reader = png::Decoder::new(file)
        .read_info()
        .expect("the PNG header reads");
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).expect("the PNG frame reads");
    assert_eq!(
        (info.width as usize, info.height as usize),
        (W, H),
        "{} is not a 1920x1080 capture",
        path.display()
    );
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        other => panic!("unsupported colour type {other:?} in {}", path.display()),
    };
    buffer[..info.buffer_size()]
        .chunks(channels)
        .map(|px| [px[0], px[1], px[2]])
        .collect()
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

/// Mean absolute difference per channel: the whole frame, and the two bubbles.
fn differences(ours: &[u32], theirs: &[[u8; 3]]) -> (f64, f64) {
    let diff = |p: u32, b: [u8; 3]| {
        let a = [(p >> 16) as u8, (p >> 8) as u8, p as u8];
        (0..3)
            .map(|c| (f64::from(a[c]) - f64::from(b[c])).abs())
            .sum::<f64>()
            / 3.0
    };
    let all = ours
        .iter()
        .zip(theirs)
        .map(|(p, b)| diff(*p, *b))
        .sum::<f64>()
        / (W * H) as f64;
    let (mut sum, mut count) = (0.0, 0usize);
    for (x0, y0, x1, y1) in BUBBLES {
        for y in y0..y1 {
            for x in x0..x1 {
                sum += diff(ours[y * W + x], theirs[y * W + x]);
                count += 1;
            }
        }
    }
    (all, sum / count as f64)
}

#[test]
fn sweep_dan_fail_ending() {
    if std::env::var("TJA_ENDING_SWEEP").as_deref() != Ok("1") {
        eprintln!("skip: set TJA_ENDING_SWEEP=1 to run the dan-fail ending sweep");
        return;
    }
    let root = owm_skin();
    if !EndingSkin::available(&root) {
        eprintln!("skip: the skin has no 9_End ending");
        return;
    }
    let theirs = read_png(&probe_path("pc/shots/auto-result.png"));
    let play = failed_play();
    let mut ending = EndingSkin::new(&root);
    let mut csv = String::from("ms,diff_all,diff_bubbles\n");
    let mut best = (f64::MAX, 0.0, Vec::new());
    let mut now = 0.0;
    while now <= END_MS {
        let mut pixels = vec![0u32; W * H];
        ending
            .draw(&mut Frame::new(&mut pixels, W, H), 1.0, now, &play, 5)
            .expect("the ending draws");
        let (all, bubbles) = differences(&pixels, &theirs);
        let _ = writeln!(csv, "{now:.1},{all:.2},{bubbles:.2}");
        if all < best.0 {
            best = (all, now, pixels);
        }
        now += STEP_MS;
    }
    let (best_all, best_ms, best_pixels) = best;
    let (_, best_bubbles) = differences(&best_pixels, &theirs);
    eprintln!("dan-fail ending: best whole-frame match at {best_ms:.1} ms (diff {best_all:.2}, bubbles {best_bubbles:.2})");
    let out = std::env::temp_dir();
    write_png(&out.join("tja-ending-dan-fail-best.png"), &best_pixels);
    let csv_path = out.join("tja-ending-dan-fail-sweep.csv");
    fs::write(&csv_path, csv).expect("the sweep CSV writes");
    eprintln!("sweep CSV -> {}", csv_path.display());
}
