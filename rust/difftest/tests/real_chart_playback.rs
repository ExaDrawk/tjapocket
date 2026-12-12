//! Full-song smoke playback for the four supplied charts.
//!
//! Parser goldens prove structure against the Kotlin implementation. This test drives
//! the Rust engine through every chart event with OpenTaiko-style autoplay so
//! a real long chart cannot pass merely because its first measures parse.

use std::fs;
use std::path::{Path, PathBuf};

use tja_core::{decode, parse_with, GameEngine, GameSettings};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn supplied_charts_finish_with_autoplay() {
    let root = repo_root();
    let names = [
        "real_taiko_drum_monster.tja",
        "real_mada_saitama_2000.tja",
        "real_iosys_aki_2024.tja",
        "real_hypernova.tja",
    ];
    let fixtures = root.join("rust/difftest/fixtures");
    if !names.iter().all(|name| fixtures.join(name).is_file()) {
        eprintln!("skip: the real chart fixtures are not present");
        return;
    }
    for name in names {
        let path = fixtures.join(name);
        let song = parse_with(
            &decode(&fs::read(&path).expect(name)),
            tja_core::ParseOptions::new(name),
        )
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        let course = song.courses.last().cloned().expect("course");
        let end = course.chart_end_time_ms.max(0.0) + 1_600.0;
        let mut engine = GameEngine::new(
            course.clone(),
            GameSettings {
                auto_play: true,
                ..GameSettings::default()
            },
        );
        engine.start();

        // Update at the same cadence as the native render loop. The final
        // extra 1.6 seconds covers OpenTaiko's post-chart completion window.
        let mut time = 0.0;
        while time <= end {
            engine.update(time);
            engine.dan_judge_tick();
            time += 1000.0 / 60.0;
        }
        engine.update(end);
        engine.dan_judge_tick();

        let result = engine.result();
        assert!(
            engine.finished(),
            "{name}: engine did not finish at {end} ms"
        );
        assert!(result.cleared, "{name}: autoplay did not clear");
        assert!(
            result.all_perfect,
            "{name}: autoplay was not all-perfect: {result:?}"
        );
        assert!(result.total_notes > 0, "{name}: no judgeable notes");
    }
}
