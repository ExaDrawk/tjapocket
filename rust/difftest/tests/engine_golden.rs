//! Differential golden harness for the deterministic engine: replays the same
//! shared input script over each engine fixture and compares against the
//! Kotlin implementation goldens (`EngineDiffGoldenTest.kt`).

#![allow(clippy::useless_vec)]

use std::fs;
use std::path::{Path, PathBuf};

use tja_core::{decode, parse_with, GameEngine, GameSettings, Judge, PlayResultTja};

fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap().parent().unwrap().to_path_buf()
}

fn num(value: f64) -> String {
    format!("{}", value.to_bits() as i64)
}

fn bool(value: bool) -> &'static str {
    if value {
        "1"
    } else {
        "0"
    }
}

fn judge_name(judge: Option<Judge>) -> String {
    match judge {
        Some(Judge::Perfect) => "PERFECT".to_string(),
        Some(Judge::Good) => "GOOD".to_string(),
        Some(Judge::Bad) => "BAD".to_string(),
        None => "-".to_string(),
    }
}

#[test]
fn rust_engine_matches_kotlin_goldens() {
    let root = repo_root();
    let engine_dir = root.join("rust/difftest/fixtures/engine");
    let goldens_dir = root.join("rust/difftest/goldens-engine");
    let opentaiko_goldens_dir = root.join("rust/difftest/goldens-opentaiko-engine");
    // Source-audited overrides are kept separate from the historical Kotlin
    // implementation so an intentional OpenTaiko correction never rewrites recorded goldens.
    let source_override = std::env::var("OPENTAIKO_ENGINE_GOLDEN_UPDATE").ok();
    let update_kotlin_golden = std::env::var("GOLDEN_UPDATE").ok().as_deref() == Some("1");
    let update = update_kotlin_golden || source_override.is_some();

    let inputs: Vec<(f64, bool)> = fs::read_to_string(engine_dir.join("inputs.txt"))
        .expect("inputs.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let mut parts = line.split('\t');
            let t: f64 = parts.next().unwrap().parse().unwrap();
            let don: u8 = parts.next().unwrap().parse().unwrap();
            (t, don == 1)
        })
        .collect();

    let mut chart_names: Vec<String> = fs::read_dir(&engine_dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (p.is_file() && name.ends_with(".tja")).then_some(name)
        })
        .collect();
    chart_names.sort();
    if let Some(target) = source_override.as_deref() {
        assert!(
            chart_names.iter().any(|name| name == target),
            "unknown OpenTaiko engine fixture override: {target}"
        );
    }

    let mut compared = 0usize;
    for name in &chart_names {
        if source_override
            .as_deref()
            .is_some_and(|target| target != name)
        {
            continue;
        }
        let bytes = fs::read(engine_dir.join(name)).unwrap();
        let text = decode(&bytes);
        let song = parse_with(&text, tja_core::ParseOptions::new(name)).expect("fixture parses");
        let course = song.courses.last().unwrap().clone();
        let mut engine = GameEngine::new(course, GameSettings::default());
        engine.start();

        let mut out: Vec<String> = Vec::new();
        out.push("SETTINGS autoplay=0 offsetBits=".to_string() + &num(0.0));
        for (index, (t, don)) in inputs.iter().enumerate() {
            let judge = engine.tap(*t, *don);
            engine.dan_judge_tick();
            out.push(
                vec![
                    "TAP".to_string(),
                    index.to_string(),
                    num(*t),
                    bool(*don).to_string(),
                    judge_name(judge),
                    engine.score().to_string(),
                    engine.combo().to_string(),
                    num(engine.gauge()),
                    engine.current_branch().to_string(),
                    engine.balloon_pop_count().to_string(),
                    bool(engine.finished()).to_string(),
                ]
                .join("\t"),
            );
        }
        engine.update(60000.0);
        engine.dan_judge_tick();
        let result: PlayResultTja = engine.result();
        out.push(
            vec![
                "RESULT".to_string(),
                result.score.to_string(),
                result.perfect.to_string(),
                result.good.to_string(),
                result.bad.to_string(),
                result.roll_hits.to_string(),
                result.mine.to_string(),
                result.mine_avoid.to_string(),
                result.max_combo.to_string(),
                num(result.gauge),
                bool(result.cleared).to_string(),
                result.total_notes.to_string(),
                result.branch.to_string(),
                bool(result.full_combo).to_string(),
                bool(result.all_perfect).to_string(),
                result.dan_failed_segment.to_string(),
                bool(result.tower_failed).to_string(),
                result.tower_lives_remaining.to_string(),
                result.tower_lives_max.to_string(),
                result.branch.to_string(),
            ]
            .join("\t"),
        );
        for row in &result.dan_exam_results {
            out.push(
                vec![
                    "DANROW".to_string(),
                    format!(
                        "{}:{}:{}:{}:{}",
                        row.exam.slot,
                        dan_type_name(row.exam.kind),
                        row.exam.red_value,
                        row.exam.gold_value,
                        bool(row.exam.less)
                    ),
                    row.song_title.clone(),
                    num(row.value),
                    dan_status_name(row.status).to_string(),
                ]
                .join("\t"),
            );
        }

        let source_golden = opentaiko_goldens_dir.join(format!("{name}.golden"));
        if source_override.as_deref() == Some(name) {
            fs::create_dir_all(&opentaiko_goldens_dir).unwrap();
            fs::write(&source_golden, out.join("\n") + "\n").unwrap();
            continue;
        }
        // Preserve the Kotlin recordings; Dan feature fixtures also cover
        // header conditions, early failure and each song's score parameters.
        let dan_golden = root
            .join("rust/difftest/goldens-dan-engine")
            .join(format!("{name}.golden"));
        let golden = if dan_golden.exists() {
            dan_golden
        } else if source_golden.exists() {
            source_golden
        } else {
            goldens_dir.join(format!("{name}.golden"))
        };
        if update_kotlin_golden {
            fs::write(
                goldens_dir.join(format!("{name}.golden")),
                out.join("\n") + "\n",
            )
            .unwrap();
            continue;
        }
        // Goldens derived from supplied real charts are not shipped with the
        // source tree; skip those fixtures when the golden is absent.
        if name.starts_with("real_") && !golden.is_file() {
            continue;
        }
        let expected = fs::read_to_string(&golden)
            .unwrap_or_else(|_| panic!("missing engine golden for {name}"));
        let expected: Vec<&str> = expected.lines().filter(|l| !l.is_empty()).collect();
        if expected.len() != out.len() {
            panic!(
                "{name}: line count {} != golden {}",
                out.len(),
                expected.len()
            );
        }
        for (i, (got, want)) in out.iter().zip(&expected).enumerate() {
            assert_eq!(got, want, "{name} line {}", i + 1);
        }
        compared += 1;
    }
    if !update {
        assert!(compared > 0, "no engine fixtures compared");
        println!("engine_golden: {compared} fixtures matched");
    }
}

fn dan_type_name(t: tja_core::DanExamType) -> &'static str {
    use tja_core::DanExamType::*;
    match t {
        Gauge => "GAUGE",
        Score => "SCORE",
        Accuracy => "ACCURACY",
        PercentPerfect => "PERCENT_PERFECT",
        Roll => "ROLL",
        Hit => "HIT",
        Combo => "COMBO",
        JudgePerfect => "JUDGE_PERFECT",
        JudgeGood => "JUDGE_GOOD",
        JudgeBad => "JUDGE_BAD",
        JudgeAlib => "JUDGE_ALIB",
        JudgeMine => "JUDGE_MINE",
    }
}

fn dan_status_name(s: tja_core::DanExamStatus) -> &'static str {
    match s {
        tja_core::DanExamStatus::Failure => "FAILURE",
        tja_core::DanExamStatus::Success => "SUCCESS",
        tja_core::DanExamStatus::BetterSuccess => "BETTER_SUCCESS",
    }
}
