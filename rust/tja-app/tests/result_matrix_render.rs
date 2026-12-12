//! Host matrix of the result screen at device resolution (the 1920x1080 content shown
//! inside a 2400x1080 landscape screenshot), for comparing a skin's
//! result with the OpenTaiko C# reference. Set `TJA_RESULT_SKIN` to a skin folder and
//! `TJA_RESULT_OUT` to an output directory; `TJA_RESULT_GS` overrides the scale
//! (default 1920 / the skin's resolution width).
//!
//! Renders: normal clear / fail / full-combo, and dan gold / red pass / fail on the
//! summary page and the per-song page.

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

fn song(title: &str, level: i32, perfect: i64, good: i64, bad: i64, roll: i64) -> DanSongResult {
    DanSongResult {
        title: title.into(),
        subtitle: String::new(),
        difficulty: 3,
        level,
        level_decimal: Some(level as f64),
        score: 1_000_000,
        perfect,
        good,
        bad,
        roll_hits: roll,
        max_combo: perfect,
        tick: 0,
        tick_color: DanTickColor(0x00FF_FFFF),
        title_show: false,
    }
}

fn base(cleared: bool, full_combo: bool, all_perfect: bool, gauge: f64) -> PlayResultTja {
    PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_005_000,
        score: 1_002_820,
        perfect: 900,
        good: 40,
        bad: 8,
        roll_hits: 120,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 900,
        gauge,
        cleared,
        total_notes: 954,
        branch: 0,
        full_combo,
        all_perfect,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: None,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn dan_result(overall: DanExamStatus) -> PlayResultTja {
    let mut result = base(overall != DanExamStatus::Failure, true, false, 100.0);
    result.dan_song_results = vec![
        song("Dan Basic Song 1", 6, 320, 4, 0, 40),
        song("Dan Basic Song 2", 7, 300, 20, 3, 44),
        song("Dan Basic Song 3", 7, 280, 16, 5, 36),
    ];
    let status = |ok: bool| {
        if ok {
            DanExamStatus::BetterSuccess
        } else {
            DanExamStatus::Failure
        }
    };
    result.dan_exam_results = vec![
        exam(
            1,
            DanExamType::Gauge,
            false,
            92,
            100,
            false,
            0,
            100.0,
            status(overall != DanExamStatus::Failure),
        ),
        exam(
            2,
            DanExamType::JudgePerfect,
            false,
            934,
            980,
            false,
            0,
            900.0,
            status(overall != DanExamStatus::Failure),
        ),
        exam(
            3,
            DanExamType::JudgeBad,
            false,
            30,
            15,
            true,
            0,
            8.0,
            status(overall != DanExamStatus::Failure),
        ),
        exam(
            4,
            DanExamType::Roll,
            true,
            29,
            33,
            false,
            0,
            40.0,
            status(overall != DanExamStatus::Failure),
        ),
        exam(
            4,
            DanExamType::Roll,
            true,
            29,
            33,
            false,
            1,
            44.0,
            status(overall != DanExamStatus::Failure),
        ),
        exam(
            4,
            DanExamType::Roll,
            true,
            29,
            33,
            false,
            2,
            36.0,
            status(overall != DanExamStatus::Failure),
        ),
    ];
    result.dan_failed_segment = if overall == DanExamStatus::Failure {
        0
    } else {
        -1
    };
    result.dan_song_reached = Some(if overall == DanExamStatus::Failure {
        1
    } else {
        3
    });
    result.dan_overall_status = Some(overall);
    result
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

fn render(
    skin: &mut ResultSkin,
    name: &str,
    out: &Path,
    result: &PlayResultTja,
    course: i32,
    ms: f64,
    gs: f32,
) {
    let mut pixels = vec![0u32; 1920 * 1080];
    let title =
        std::env::var("TJA_RESULT_TITLE").unwrap_or_else(|_| "Tja Pocket Result Probe".into());
    skin.draw(
        &mut Frame::new(&mut pixels, 1920, 1080),
        gs,
        result,
        &title,
        course,
        10,
        ms,
        false,
        None,
        -1,
        -1,
    );
    write_png(&out.join(format!("{name}.png")), &pixels, 1920, 1080);
}

#[test]
fn render_result_matrix() {
    let Some(skin_dir) = std::env::var_os("TJA_RESULT_SKIN") else {
        return;
    };
    let out = std::env::var_os("TJA_RESULT_OUT").expect("TJA_RESULT_OUT");
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let gs: f32 = std::env::var("TJA_RESULT_GS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            let config = std::fs::read_to_string(Path::new(&skin_dir).join("SkinConfig.ini"))
                .unwrap_or_default();
            let width = config
                .lines()
                .find_map(|line| line.strip_prefix("Resolution="))
                .and_then(|value| value.split(',').next())
                .and_then(|value| value.trim().parse::<f32>().ok())
                .or_else(|| {
                    let config =
                        std::fs::read_to_string(Path::new(&skin_dir).join("TjaPocketGameplay.ini"))
                            .unwrap_or_default();
                    config
                        .lines()
                        .find_map(|line| line.strip_prefix("resolution_x="))
                        .and_then(|v| v.trim().parse().ok())
                })
                .unwrap_or(1920.0);
            1920.0 / width
        });
    let mut skin = ResultSkin::load(Path::new(&skin_dir)).unwrap();

    render(
        &mut skin,
        "normal-clear",
        &out,
        &base(true, false, false, 100.0),
        3,
        30_000.0,
        gs,
    );
    render(
        &mut skin,
        "normal-fail",
        &out,
        &base(false, false, false, 18.0),
        3,
        30_000.0,
        gs,
    );
    render(
        &mut skin,
        "normal-fullcombo",
        &out,
        &base(true, true, false, 100.0),
        3,
        30_000.0,
        gs,
    );

    for (name, overall) in [
        ("dan-gold", DanExamStatus::BetterSuccess),
        ("dan-red", DanExamStatus::Success),
        ("dan-fail", DanExamStatus::Failure),
    ] {
        // A fresh skin per case: the legacy dan page index lives on the skin.
        let mut skin = ResultSkin::load(Path::new(&skin_dir)).unwrap();
        let mut result = dan_result(overall);
        if std::env::var("TJA_RESULT_VARIANT").as_deref() == Ok("gauge-only") {
            result
                .dan_exam_results
                .retain(|exam| exam.exam.kind == DanExamType::Gauge);
        }
        if std::env::var("TJA_RESULT_VARIANT").as_deref() == Ok("roll-single") {
            result
                .dan_exam_results
                .retain(|exam| exam.exam.kind != DanExamType::Roll || exam.song_index == 0);
        }
        // One-digit mini number next to "1st", the two-digit rows stay for "2nd".
        if std::env::var("TJA_RESULT_VARIANT").as_deref() == Ok("roll-one-digit") {
            for exam in result
                .dan_exam_results
                .iter_mut()
                .filter(|exam| exam.exam.kind == DanExamType::Roll)
            {
                if exam.song_index == 0 {
                    exam.value = 9.0;
                }
            }
        }
        render(
            &mut skin,
            &format!("{name}-page1"),
            &out,
            &result,
            5,
            30_000.0,
            gs,
        );
        if skin.has_modern_dan_result() {
            skin.set_debug_dan_page(2);
        } else {
            skin.dan_result_action(tja_skin::dan_result::DanResultAction::Advance);
        }
        render(
            &mut skin,
            &format!("{name}-page2"),
            &out,
            &result,
            5,
            30_000.0,
            gs,
        );
        if skin.has_modern_dan_result() {
            skin.set_debug_dan_page(1);
        }
    }
}
