//! Parser comparison against retained Kotlin goldens and source-verified
//! OpenTaiko overrides. Set `GOLDEN_UPDATE=1` to regenerate; optionally set
//! `GOLDEN_UPDATE_ONLY=<fixture>` and `GOLDEN_UPDATE_SOURCE=opentaiko` to
//! update one OpenTaiko override without rewriting the Kotlin audit goldens.

#![allow(clippy::useless_vec)]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use tja_core::model::{
    BoomRule, CourseId, DanExamType, GaugeIncreaseMode, GaugeType, NoteType, ScrollMode, Side,
};
use tja_core::{decode, parse_with, ParseOptions};

fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")); // rust/difftest
    manifest.parent().unwrap().parent().unwrap().to_path_buf()
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn num(value: f64) -> String {
    format!("{}", value.to_bits() as i64)
}

fn fnum(value: f32) -> String {
    format!("{}", (value as f64).to_bits() as i64)
}

fn bool(value: bool) -> &'static str {
    if value {
        "1"
    } else {
        "0"
    }
}

fn opt_i(value: Option<i32>) -> String {
    value
        .map(|v| v.to_string())
        .unwrap_or_else(|| "-".to_string())
}

fn opt_f(value: Option<f64>) -> String {
    value.map(num).unwrap_or_else(|| "-".to_string())
}

fn text(value: &Option<String>) -> String {
    match value {
        Some(v) => escape(v),
        None => "-".to_string(),
    }
}

fn note_type_name(t: NoteType) -> &'static str {
    match t {
        NoteType::Don => "DON",
        NoteType::Kat => "KAT",
        NoteType::DonBig => "DON_BIG",
        NoteType::KatBig => "KAT_BIG",
        NoteType::DonHand => "DON_HAND",
        NoteType::KatHand => "KAT_HAND",
        NoteType::Kadon => "KADON",
        NoteType::Roll => "ROLL",
        NoteType::RollBig => "ROLL_BIG",
        NoteType::RollKat => "ROLL_KAT",
        NoteType::RollClap => "ROLL_CLAP",
        NoteType::Balloon => "BALLOON",
        NoteType::Kusudama => "KUSUDAMA",
        NoteType::FuseRoll => "FUSE_ROLL",
        NoteType::Mine => "MINE",
        NoteType::Adlib => "ADLIB",
    }
}

fn scroll_mode_name(m: ScrollMode) -> &'static str {
    match m {
        ScrollMode::Normal => "NORMAL",
        ScrollMode::Bm => "BM",
        ScrollMode::Hb => "HB",
    }
}

fn gauge_type_name(g: GaugeType) -> &'static str {
    match g {
        GaugeType::Normal => "NORMAL",
        GaugeType::Hard => "HARD",
        GaugeType::Extreme => "EXTREME",
    }
}

fn boom_rule_name(b: BoomRule) -> &'static str {
    match b {
        BoomRule::Scale => "SCALE",
        BoomRule::Ratio => "RATIO",
        BoomRule::Fatal => "FATAL",
    }
}

fn gauge_increase_name(g: GaugeIncreaseMode) -> &'static str {
    match g {
        GaugeIncreaseMode::Normal => "NORMAL",
        GaugeIncreaseMode::Floor => "FLOOR",
        GaugeIncreaseMode::Round => "ROUND",
        GaugeIncreaseMode::Ceiling => "CEILING",
        GaugeIncreaseMode::NotFix => "NOT_FIX",
    }
}

fn side_name(s: Side) -> &'static str {
    match s {
        Side::Normal => "NORMAL",
        Side::Ex => "EX",
        Side::Both => "BOTH",
    }
}

fn dan_exam_name(t: DanExamType) -> &'static str {
    match t {
        DanExamType::Gauge => "GAUGE",
        DanExamType::Score => "SCORE",
        DanExamType::Accuracy => "ACCURACY",
        DanExamType::PercentPerfect => "PERCENT_PERFECT",
        DanExamType::Roll => "ROLL",
        DanExamType::Hit => "HIT",
        DanExamType::Combo => "COMBO",
        DanExamType::JudgePerfect => "JUDGE_PERFECT",
        DanExamType::JudgeGood => "JUDGE_GOOD",
        DanExamType::JudgeBad => "JUDGE_BAD",
        DanExamType::JudgeAlib => "JUDGE_ALIB",
        DanExamType::JudgeMine => "JUDGE_MINE",
    }
}

fn note_line(ci: usize, branch: i32, n: &tja_core::TjaNote, out: &mut Vec<String>) {
    let line = vec![
        "NOTE".to_string(),
        ci.to_string(),
        branch.to_string(),
        num(n.time_ms),
        note_type_name(n.kind).to_string(),
        n.balloon_hits.to_string(),
        num(n.end_time_ms),
        n.measure_index.to_string(),
        fnum(n.scroll),
        bool(n.sudden).to_string(),
        bool(n.jp).to_string(),
        bool(n.hb).to_string(),
        num(n.bpm),
        fnum(n.scroll_y),
        scroll_mode_name(n.scroll_mode).to_string(),
        num(n.scroll_position),
        num(n.sudden_show_ms),
        num(n.sudden_move_ms),
        bool(n.gogo).to_string(),
        n.fixed_senote
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string()),
        bool(n.partner_note).to_string(),
        n.scroll_direction.to_string(),
        n.id.to_string(),
    ]
    .join("\t");
    out.push(line);
}

fn dump(text_content: &str, source_path: &str, external: &HashMap<String, String>) -> Vec<String> {
    let song = parse_with(
        text_content,
        ParseOptions {
            source_path,
            external_lyric_texts: external.clone(),
            locale: "ja",
        },
    )
    .expect("fixture must parse");
    let mut out: Vec<String> = Vec::new();
    out.push(
        vec![
            "SONG".to_string(),
            escape(&song.title),
            escape(&song.subtitle),
            num(song.bpm),
            text(&song.wave),
            num(song.offset_ms),
            opt_f(song.demo_start_ms),
            text(&song.genre),
            song.song_volume.to_string(),
            song.se_volume.to_string(),
            fnum(song.head_scroll),
        ]
        .join("\t"),
    );
    for (ci, course) in song.courses.iter().enumerate() {
        let course: &tja_core::TjaCourse = course;
        let CourseId { index, label } = &course.course;
        out.push(
            vec![
                "COURSE".to_string(),
                ci.to_string(),
                escape(label),
                course.level.to_string(),
                course.score_init.to_string(),
                course.score_diff.to_string(),
                course.score_mode.to_string(),
                bool(course.has_branch).to_string(),
                num(course.bpm),
                gauge_type_name(course.gauge_type).to_string(),
                boom_rule_name(course.boom_rule).to_string(),
                num(course.boom_rule_value),
                gauge_increase_name(course.gauge_increase_mode).to_string(),
                num(course.chart_end_time_ms),
                side_name(course.side).to_string(),
                opt_i(course.tower_lives),
                text(&course.tower_type),
                course.total_notes().to_string(),
                course.total_rolls().to_string(),
            ]
            .join("\t"),
        );
        let _ = index;
        for n in &course.notes {
            note_line(ci, n.branch, n, &mut out);
        }
        for (b, branch_notes) in course.branch_notes.iter().enumerate() {
            for n in branch_notes {
                note_line(ci, b as i32, n, &mut out);
            }
        }
        for bar in &course.bars {
            out.push(
                vec![
                    "BAR".to_string(),
                    ci.to_string(),
                    num(bar.time_ms),
                    bool(bar.visible).to_string(),
                    bar.branch.to_string(),
                    num(bar.scroll_position),
                    scroll_mode_name(bar.scroll_mode).to_string(),
                    fnum(bar.scroll),
                    num(bar.bpm),
                ]
                .join("\t"),
            );
        }
        let ranges: [(&str, &Vec<tja_core::TjaRange>); 3] = [
            ("gogo", &course.gogo_ranges),
            ("jp", &course.jp_ranges),
            ("hb", &course.hb_ranges),
        ];
        for (kind, list) in ranges {
            for r in list {
                out.push(
                    vec![
                        "RANGE".to_string(),
                        ci.to_string(),
                        kind.to_string(),
                        num(r.start),
                        num(r.end),
                        r.branch.to_string(),
                        r.segment_index.to_string(),
                    ]
                    .join("\t"),
                );
            }
        }
        for bp in &course.branch_points {
            let holds: Vec<String> = {
                let mut v = bp.level_hold_branches.clone();
                v.sort();
                v.iter().map(|x| x.to_string()).collect()
            };
            out.push(
                vec![
                    "BRANCHP".to_string(),
                    ci.to_string(),
                    num(bp.time_ms),
                    escape(&bp.cond_type),
                    num(bp.threshold_normal),
                    num(bp.threshold_expert),
                    bool(bp.less_than).to_string(),
                    bp.segment_index.to_string(),
                    bool(bp.big_only).to_string(),
                    bool(bp.regular_only).to_string(),
                    holds.join(";"),
                ]
                .join("\t"),
            );
        }
        for s in &course.section_events {
            out.push(
                vec![
                    "SECTION".to_string(),
                    ci.to_string(),
                    num(s.time_ms),
                    s.branch.to_string(),
                    s.segment_index.to_string(),
                ]
                .join("\t"),
            );
        }
        for j in &course.jpos_scrolls {
            out.push(
                vec![
                    "JPOS".to_string(),
                    ci.to_string(),
                    num(j.time_ms),
                    num(j.move_duration_ms),
                    fnum(j.delta_x),
                    fnum(j.delta_y),
                    j.direction.to_string(),
                    j.branch.to_string(),
                    j.segment_index.to_string(),
                ]
                .join("\t"),
            );
        }
        for sp in &course.scroll_points {
            out.push(
                vec![
                    "SCROLLPT".to_string(),
                    ci.to_string(),
                    num(sp.time_ms),
                    num(sp.scroll_position),
                    num(sp.bpm),
                    sp.branch.to_string(),
                ]
                .join("\t"),
            );
        }
        for t in &course.level_hold_times {
            out.push(vec!["LEVELHOLD".to_string(), ci.to_string(), num(*t)].join("\t"));
        }
        for t in &course.segment_end_times {
            out.push(vec!["SEGEND".to_string(), ci.to_string(), num(*t)].join("\t"));
        }
        for ds in &course.dan_songs {
            let mut exams: Vec<String> = ds
                .exams
                .iter()
                .map(|e| {
                    format!(
                        "{}:{}:{}:{}:{}",
                        e.slot,
                        dan_exam_name(e.kind),
                        e.red_value,
                        e.gold_value,
                        bool(e.less)
                    )
                })
                .collect();
            exams.sort();
            out.push(
                vec![
                    "DANSONG".to_string(),
                    ci.to_string(),
                    escape(&ds.title),
                    escape(&ds.subtitle),
                    escape(&ds.genre),
                    escape(&ds.file_name),
                    ds.score_init.to_string(),
                    ds.score_diff.to_string(),
                    ds.level.to_string(),
                    num(ds.start_time_ms),
                    num(ds.end_time_ms),
                    exams.join("|"),
                ]
                .join("\t"),
            );
        }
        for l in &course.lyrics {
            out.push(
                vec![
                    "LYRIC".to_string(),
                    ci.to_string(),
                    num(l.time_ms),
                    escape(&l.text),
                    l.branch.to_string(),
                    l.segment_index.to_string(),
                ]
                .join("\t"),
            );
        }
    }
    out
}

#[test]
fn rust_parser_matches_audited_reference_goldens() {
    let root = repo_root();
    let fixtures_dir = root.join("rust/difftest/fixtures");
    let goldens_dir = root.join("rust/difftest/goldens");
    let opentaiko_goldens_dir = root.join("rust/difftest/goldens-opentaiko");
    let update = std::env::var("GOLDEN_UPDATE").ok().as_deref() == Some("1");
    let update_only = std::env::var("GOLDEN_UPDATE_ONLY").ok();
    let update_opentaiko =
        std::env::var("GOLDEN_UPDATE_SOURCE").ok().as_deref() == Some("opentaiko");

    let mut fixture_names: Vec<String> = fs::read_dir(&fixtures_dir)
        .expect("fixtures dir")
        .filter_map(|e| {
            let p = e.unwrap().path();
            if p.is_file() {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                // This fixture is a short visual/result-screen probe, not a
                // Kotlin implementation chart fixture.
                (name != "visual_clear.tja").then_some(name)
            } else {
                None
            }
        })
        .collect();
    fixture_names.sort();

    let lyrics_dir = fixtures_dir.join("lyrics");
    let external: HashMap<String, String> = if lyrics_dir.is_dir() {
        fs::read_dir(&lyrics_dir)
            .unwrap()
            .filter_map(|e| {
                let p = e.unwrap().path();
                if p.is_file() {
                    Some((
                        p.file_name().unwrap().to_string_lossy().into_owned(),
                        fs::read_to_string(&p).unwrap(),
                    ))
                } else {
                    None
                }
            })
            .collect()
    } else {
        HashMap::new()
    };

    let mut compared = 0usize;
    for name in &fixture_names {
        let bytes = fs::read(fixtures_dir.join(name)).unwrap();
        let text = decode(&bytes);
        let lines = dump(&text, name, &external);
        let legacy_golden = goldens_dir.join(format!("{name}.golden"));
        let opentaiko_golden = opentaiko_goldens_dir.join(format!("{name}.golden"));
        if update
            && update_only
                .as_deref()
                .is_none_or(|only| only == name.as_str())
        {
            let golden = if update_opentaiko {
                fs::create_dir_all(&opentaiko_goldens_dir).unwrap();
                opentaiko_golden.clone()
            } else {
                legacy_golden.clone()
            };
            fs::write(&golden, lines.join("\n") + "\n").unwrap();
            continue;
        }
        // A checked-in OpenTaiko result overrides a known behavior where the
        // historical Kotlin implementation differs from the pinned source.
        // Dan feature expectations are kept separately and follow the pinned
        // 0.7.0.7 CTja.cs #NEXTSONG timing (6200 + MusicPreTimeMs 2500 at every
        // boundary, the opening one included), not the older Kotlin recording.
        let dan_golden = root
            .join("rust/difftest/goldens-dan")
            .join(format!("{name}.golden"));
        let golden = if dan_golden.is_file() {
            dan_golden
        } else if opentaiko_golden.is_file() {
            opentaiko_golden
        } else {
            legacy_golden
        };
        // Goldens derived from supplied real charts are not shipped with the
        // source tree; skip those fixtures when the golden is absent.
        if name.starts_with("real_") && !golden.is_file() {
            continue;
        }
        let expected = fs::read_to_string(&golden).unwrap_or_else(|_| {
            panic!("missing golden for {name}; regenerate via gradle -Dgolden.update=true")
        });
        let expected: Vec<&str> = expected.lines().filter(|l| !l.is_empty()).collect();
        if lines.len() != expected.len() {
            // line-count mismatch: dump both sides to stderr before failing
            eprintln!("--- rust {} lines ---", lines.len());
            for l in &lines {
                eprintln!("{l}");
            }
            eprintln!("--- golden {} lines ---", expected.len());
            for l in &expected {
                eprintln!("{l}");
            }
            panic!("{name}: line count mismatch");
        }
        for (i, (got, want)) in lines.iter().zip(&expected).enumerate() {
            assert_eq!(got, want, "{name} line {}", i + 1);
        }
        compared += 1;
    }
    if !update {
        assert!(compared > 0, "no fixtures compared");
        println!("difftest: {compared} fixtures matched");
    }
}
