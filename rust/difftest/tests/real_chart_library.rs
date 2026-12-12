//! Song-library resolution for the four supplied chart/OGG pairs.
//!
//! The charts in this fixture set have shortened test filenames while their
//! `WAVE:` headers retain the original ZIP audio names, matching the Android
//! test-folder layout that previously caused silent selection.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use tja_library::SongIndex;

const PAIRS: &[(&str, &str)] = &[
    ("real_taiko_drum_monster.tja", "real_taiko_drum_monster.ogg"),
    ("real_mada_saitama_2000.tja", "real_mada_saitama_2000.ogg"),
    ("real_iosys_aki_2024.tja", "real_iosys_aki_2024.ogg"),
    ("real_hypernova.tja", "real_hypernova.ogg"),
];

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

#[test]
fn supplied_chart_wave_names_resolve_in_the_same_song_folder() {
    let fixture = fixture_root();
    let present = PAIRS.iter().all(|(chart, audio)| {
        fixture.join(chart).is_file() && fixture.join("audio").join(audio).is_file()
    });
    if !present {
        eprintln!("skip: the real chart/audio fixtures are not present");
        return;
    }
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "tjapocket_real_chart_library_{}_{}",
        std::process::id(),
        unique
    ));
    fs::create_dir_all(&root).expect("temporary song folder");

    for (chart_name, audio_name) in PAIRS {
        let chart = fixture.join(chart_name);
        let audio = fixture.join("audio").join(audio_name);
        let bytes = fs::read(&chart).unwrap_or_else(|error| panic!("{chart_name}: {error}"));
        let song = tja_core::parse_with(
            &tja_core::decode(&bytes),
            tja_core::ParseOptions::new(chart_name),
        )
        .unwrap_or_else(|error| panic!("{chart_name}: {error}"));
        let wave = song.wave.expect("supplied chart declares WAVE");
        fs::write(root.join(chart_name), bytes)
            .unwrap_or_else(|error| panic!("{chart_name}: {error}"));
        fs::copy(&audio, root.join(&wave))
            .unwrap_or_else(|error| panic!("{}: {error}", audio.display()));
    }

    let report = SongIndex::scan(&root);
    assert!(
        report.failures.is_empty(),
        "scan failures: {:?}",
        report.failures
    );
    assert_eq!(report.records.len(), PAIRS.len());
    let mada = report
        .records
        .iter()
        .find(|song| song.chart_name() == "real_mada_saitama_2000.tja")
        .expect("MADA chart is in the scanned folder");
    assert_eq!(
        mada.title, "まださいたま2000",
        "CP932 chart title is preserved for song select"
    );
    for song in report.records {
        let wave = song
            .wave
            .as_ref()
            .unwrap_or_else(|| panic!("{} has unresolved WAVE", song.chart_name()));
        assert!(wave.is_file(), "{}: {}", song.chart_name(), wave.display());
        assert_eq!(wave.parent(), Some(root.as_path()));
    }

    fs::remove_dir_all(root).expect("remove temporary song folder");
}
