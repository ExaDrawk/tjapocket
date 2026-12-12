//! The Rust result screen (tja-skin `ResultSkin`) of the Open-World Memories dan result, with the 例段
//! run of the PC capture `auto-result3.png`, compared with that capture the same way as the Lua run in
//! tja-lua `tests/results_dan_host.rs` (whole frame, and the summary panel). Skipped without the skin/capture.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_core::{
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSongResult, DanTickColor, PlayResultTja,
};
use tja_render::Frame;
use tja_skin::ResultSkin;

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
const SAMPLE_MS: [f64; 2] = [2000.0, 4000.0];

/// One exam entry: `slot` is the EXAM number of the course file, `individual` a per-song exam's entry.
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

/// The capture's run as `PlayResultTja`: the same figures as `lua` (GOOD = perfect 2577, ROLLS 103,
/// COMBO 2577, HITS 2680, score 3004390, gauge 100, Failed).
fn capture_result() -> PlayResultTja {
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
        // ReiDan.tja DANTICK:5 and DANTICKCOLOR:#00aaff (the blue plate), as the course file sets them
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
        // the per-song rolls of the capture (songs 1-3, `24・64・15`); they sum to roll_hits 103
        dan_song_results: vec![song(24), song(64), song(15)],
        // ReiDan.tja EXAM1-EXAM5 (the thresholds red/gold; a per-song exam is one entry per song it has):
        // EXAM1 g,92,100,m | EXAM2 jb,35,16,l | EXAM3 a,88,94,m | EXAM4 r,18,24 / 40,62 / 16,24,m | EXAM5 jb,10,5 / 15,8 / 25,15,l
        dan_exam_results: vec![
            // EXAM3 `a` is Accuracy (Dan-C.cs:201, 精度), not PercentPerfect (良率)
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

fn read_capture() -> Option<Vec<[u8; 3]>> {
    let file = fs::File::open(probe_path("pc/shots/auto-result3.png")).ok()?;
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    if (info.width as usize, info.height as usize) != (W, H) {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None,
    };
    Some(
        buffer[..info.buffer_size()]
            .chunks(channels)
            .map(|px| [px[0], px[1], px[2]])
            .collect(),
    )
}

fn compare(ours: &[u32], theirs: &[[u8; 3]]) -> (f64, f64) {
    let diff = |a: [u8; 3], b: [u8; 3]| {
        (0..3)
            .map(|c| (a[c] as f64 - b[c] as f64).abs())
            .sum::<f64>()
            / 3.0
    };
    let mine: Vec<[u8; 3]> = ours
        .iter()
        .map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    let all = mine
        .iter()
        .zip(theirs)
        .map(|(a, b)| diff(*a, *b))
        .sum::<f64>()
        / (W * H) as f64;
    let (mut sum, mut count) = (0.0, 0usize);
    for y in 410..590 {
        for x in 590..1790 {
            sum += diff(mine[y * W + x], theirs[y * W + x]);
            count += 1;
        }
    }
    (all, sum / count as f64)
}

#[test]
fn rust_result_screen_against_the_capture() {
    let skin = owm_skin();
    if !skin.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let out = std::env::var_os("TJA_RESULT_RUST_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tja-results-rust"));
    let result = capture_result();
    let mut skin = ResultSkin::load(&skin).expect("the result skin loads");
    let capture = read_capture();
    for ms in SAMPLE_MS {
        skin.set_debug_dan_page(1);
        let mut pixels = vec![0u32; W * H];
        skin.draw(
            &mut Frame::new(&mut pixels, W, H),
            1.0,
            &result,
            "例段",
            5,
            10,
            ms,
            true,
            None,
            -1,
            -1,
        );
        let path = out.join(format!("results-dan-rust-{:05}ms.png", ms as i64));
        write_png(&path, &pixels);
        match &capture {
            Some(theirs) => {
                let (all, panel) = compare(&pixels, theirs);
                eprintln!("rust result at {ms} ms: mean |diff| whole={all:.2} summary-panel={panel:.2} -> {}", path.display());
            }
            None => eprintln!(
                "rust result at {ms} ms: no comparison (capture unreadable) -> {}",
                path.display()
            ),
        }
    }
}

/// The details page (page 2) in steady state: forced to the details page, drawn well after the swap (`swap_ms`
/// 640) has settled, so any overlap seen here is in the page itself and not in the switch between pages.
#[test]
fn rust_result_details_page_steady_state() {
    let skin = owm_skin();
    if !skin.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let out = std::env::var_os("TJA_RESULT_RUST_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tja-results-rust"));
    let mut result = capture_result();
    // the device run shows the songs' names: the first song is "Breaking Point" by "Yanokid" (the page-2 screenshot)
    result.dan_song_results[0].title = "Breaking Point".into();
    result.dan_song_results[0].subtitle = "Yanokid".into();
    let mut skin = ResultSkin::load(&skin).expect("the result skin loads");
    skin.set_debug_dan_page(2);
    for ms in [4000.0, 8000.0] {
        let mut pixels = vec![0u32; W * H];
        skin.draw(
            &mut Frame::new(&mut pixels, W, H),
            1.0,
            &result,
            "例段",
            5,
            10,
            ms,
            true,
            None,
            -1,
            -1,
        );
        let path = out.join(format!("results-dan-rust-page2-{:05}ms.png", ms as i64));
        write_png(&path, &pixels);
        eprintln!("rust details page at {ms} ms -> {}", path.display());
    }
}
