//! Host probe: the Open-World Memories dan result (summary and details pages) rendered at 1920x1080,
//! for comparison with the PC OpenTaiko 0.7.0.7 result captures.
//!
//! Set `TJA_DAN_RESULT_SKIN` to the Open-World Memories folder and `TJA_DAN_RESULT_OUT` to an output
//! directory. The result data is the 初段 run shown in the PC captures (3 songs, PERFECT).
use std::path::Path;

use tja_core::{
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSongResult, DanTickColor, PlayResultTja,
};
use tja_render::Frame;
use tja_skin::ResultSkin;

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

/// The 初段 run of the PC captures, with the values of `dan_result.rs` fixture_result_data
/// (level 6/7/7 and the per-song rows read from the PC details page).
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
        dan_overall_status: Some(Success),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn write_png(path: &Path, pixels: &[u32], width: u32, height: u32) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
}

#[test]
fn render_owm_dan_result_pages() {
    let Some(skin_dir) = std::env::var_os("TJA_DAN_RESULT_SKIN") else {
        return;
    };
    let out = std::env::var_os("TJA_DAN_RESULT_OUT").expect("TJA_DAN_RESULT_OUT");
    let out = Path::new(&out);
    std::fs::create_dir_all(out).unwrap();
    let times: Vec<f64> = std::env::var("TJA_DAN_RESULT_TIMES")
        .unwrap_or_else(|_| "3000,10000,15000,20000,30000".into())
        .split(',')
        .map(|t| t.trim().parse().unwrap())
        .collect();
    let result = pc_result();
    let mut skin = ResultSkin::load(Path::new(&skin_dir)).unwrap();
    // page 1 = verdict (PC summary, "左右：詳細"), page 2 = details (PC "左右：まとめ")
    for page in [1u8, 2u8] {
        for &ms in &times {
            skin.set_debug_dan_page(page);
            let mut pixels = vec![0u32; 1920 * 1080];
            skin.draw(
                &mut Frame::new(&mut pixels, 1920, 1080),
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
            write_png(
                &out.join(format!("host-dan-result-p{page}-{:05}ms.png", ms as i64)),
                &pixels,
                1920,
                1080,
            );
        }
    }
}
