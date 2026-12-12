//! Diagnostic sweep of the renda tile (連打数) of the dan result, for the Lua route and the Rust route.
//!
//! The PC captures `auto-result2.png` and `auto-result3.png` show the same 例段 run at two moments of the
//! tile's marquee (`15・24・64` and `・64・15・2`). Each frame is compared with both captures inside the value
//! strip of the tile; the CSV in the temp folder lists every frame so the matching moment can be read off.
//! Off unless `TJA_TILE_SWEEP=1` is set, because it renders 12 s of both routes at 60 fps.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use tja_app::lua_result::{dan_result_info, LuaResultScreen, ResultHost};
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
fn probe_path(relative: &str) -> PathBuf {
    std::env::var_os("TJAPOCKET_PROBE_OUT")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(relative)
}
const W: usize = 1920;
const H: usize = 1080;
/// The value strip of the renda tile: inside the clip box (x 1448..1648) below the tile's header.
const X0: usize = 1448;
const X1: usize = 1648;
const Y0: usize = 758;
const Y1: usize = 812;
const END_MS: f64 = 12_000.0;
const STEP_MS: f64 = 1000.0 / 60.0;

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

/// The 例段 run of the captures: the same figures as `lua_result_screen.rs` and `results_dan_rust_vs_pc.rs`.
fn capture_play() -> PlayResultTja {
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

/// Mean absolute difference per channel over the value strip only.
fn strip_difference(ours: &[u32], theirs: &[[u8; 3]]) -> f64 {
    let (mut sum, mut count) = (0.0, 0usize);
    for y in Y0..Y1 {
        for x in X0..X1 {
            let p = ours[y * W + x];
            let a = [(p >> 16) as u8, (p >> 8) as u8, p as u8];
            let b = theirs[y * W + x];
            for c in 0..3 {
                sum += (f64::from(a[c]) - f64::from(b[c])).abs();
            }
            count += 3;
        }
    }
    sum / count as f64
}

fn best(samples: &[(f64, f64, f64)], pick: fn(&(f64, f64, f64)) -> f64) -> (f64, f64) {
    samples
        .iter()
        .map(|s| (s.0, pick(s)))
        .fold(
            (0.0, f64::MAX),
            |acc, (t, d)| if d < acc.1 { (t, d) } else { acc },
        )
}

fn report(route: &str, samples: &[(f64, f64, f64)], out: &mut String) {
    let (t2, d2) = best(samples, |s| s.1);
    let (t3, d3) = best(samples, |s| s.2);
    eprintln!("{route}: best vs auto-result2 at {t2:.1} ms (diff {d2:.2}); best vs auto-result3 at {t3:.1} ms (diff {d3:.2})");
    for (t, a, b) in samples {
        let _ = writeln!(out, "{route},{t:.1},{a:.2},{b:.2}");
    }
}

#[test]
fn sweep_dan_renda_tile() {
    if std::env::var("TJA_TILE_SWEEP").as_deref() != Ok("1") {
        eprintln!("skip: set TJA_TILE_SWEEP=1 to run the renda tile sweep");
        return;
    }
    let skin_root = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin_root.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let auto2 = read_png(&probe_path("pc/shots/auto-result2.png"));
    let auto3 = read_png(&probe_path("pc/shots/auto-result3.png"));
    let play = capture_play();
    let host = ResultHost {
        title: "例段".into(),
        player_side: 0,
        saved: false,
        previous_best_score: 0,
        ..Default::default()
    };
    let mut out = String::from("route,ms,diff_auto2,diff_auto3\n");

    // the Lua route: results_dan with the same clock as the Lua harness (the first render is 0 ms)
    let mut screen = LuaResultScreen::open(&skin_root, &global, "results_dan", "ja", true)
        .expect("the dan result opens");
    screen
        .activate(&dan_result_info(&play, &host))
        .expect("the result activates");
    let mut lua = Vec::new();
    let mut now = 0.0;
    while now <= END_MS {
        let mut pixels = vec![0u32; W * H];
        screen.render(&mut pixels, W, H, now);
        lua.push((
            now,
            strip_difference(&pixels, &auto2),
            strip_difference(&pixels, &auto3),
        ));
        now += STEP_MS;
    }
    report("lua", &lua, &mut out);

    // the Rust route: the same figures through the tja-skin result, at the same moments
    let mut skin = ResultSkin::load(&skin_root).expect("the result skin loads");
    skin.set_debug_dan_page(1);
    let mut rust = Vec::new();
    let mut now = 0.0;
    while now <= END_MS {
        let mut pixels = vec![0u32; W * H];
        skin.draw(
            &mut Frame::new(&mut pixels, W, H),
            1.0,
            &play,
            "例段",
            5,
            10,
            now,
            true,
            None,
            -1,
            -1,
        );
        rust.push((
            now,
            strip_difference(&pixels, &auto2),
            strip_difference(&pixels, &auto3),
        ));
        now += STEP_MS;
    }
    report("rust", &rust, &mut out);

    let csv = std::env::temp_dir().join("tja-renda-tile-sweep.csv");
    fs::write(&csv, out).expect("the sweep CSV writes");
    eprintln!("sweep CSV -> {}", csv.display());
}
