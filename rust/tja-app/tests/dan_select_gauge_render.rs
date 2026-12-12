//! Host render of the legacy dan-select gauge row at 1, 70 and 100 (one, two and
//! three digits), to check that the unit "%以上" baked in SoulNumber.png does not
//! overlap the value. Set `TJA_DAN_SELECT_OUT` to an output directory.

use std::path::Path;

use tja_app::select_session::{SelectEntry, SelectFilter, SelectSession};
use tja_core::{DanExam, DanExamType, DanSong, DanTickColor};

fn entry(gauge_red: i32) -> SelectEntry {
    let exam = |slot, kind, individual, red, gold, less| DanExam {
        slot,
        individual,
        kind,
        red_value: red,
        gold_value: gold,
        less,
    };
    SelectEntry {
        metadata: Default::default(),
        title: "初段".into(),
        genre: "段位道場".into(),
        level: 6,
        course_index: 5,
        course: "DAN".into(),
        path: "/songs/dan/初段.tja".into(),
        audio: None,
        preimage: None,
        subtitle: String::new(),
        levels: [-1; 5],
        level_decimal: None,
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: vec![DanSong {
            title: "RPG".into(),
            subtitle: String::new(),
            genre: "J-POP".into(),
            file_name: "RPG.ogg".into(),
            score_init: 0,
            score_diff: 0,
            level: 6,
            level_decimal: None,
            difficulty: 3,
            title_show: false,
            exams: vec![
                exam(1, DanExamType::Gauge, false, gauge_red, 100, false),
                exam(2, DanExamType::JudgePerfect, false, 934, 980, false),
                exam(3, DanExamType::JudgeBad, false, 30, 15, true),
            ],
            tick: 0,
            tick_color: DanTickColor(0x00FF_FFFF),
            start_time_ms: 0.0,
            end_time_ms: 0.0,
        }],
        dan_tick: 0,
        dan_tick_color: DanTickColor(0x00FF_FFFF),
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
fn render_dan_select_gauge_values() {
    let Some(out) = std::env::var_os("TJA_DAN_SELECT_OUT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    tja_skin::set_player_profile(["初心者".into(), "新人".into(), "プレイヤー1".into()]);
    for red in [1, 70, 100] {
        let mut select = SelectSession::new(&root, vec![entry(red)]);
        select.set_filter(SelectFilter::Dan);
        let mut pixels = vec![0; 1280 * 720];
        select.render(&mut pixels, 1280, 720, 1000.0);
        select.render(&mut pixels, 1280, 720, 1957.0);
        select.render(&mut pixels, 1280, 720, 48857.0);
        write_png(
            &out.join(format!("dan-select-gauge-{red}.png")),
            &pixels,
            1280,
            720,
        );
    }
}
