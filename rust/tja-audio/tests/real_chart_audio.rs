//! Audio/timeline checks against the four user-supplied OpenTaiko charts.
//!
//! The OGGs stay as test fixtures rather than being synthesized or replaced
//! with a short tone. This catches unsupported containers and the 44.1 kHz
//! versus 48 kHz clock mismatch that would otherwise make a long song drift.

use std::path::{Path, PathBuf};

use tja_audio::{decode_audio, AudioClock};
use tja_core::{decode, parse_with, ParseOptions};

struct Case {
    chart: &'static str,
    audio: &'static str,
    sample_rate: u32,
}

const CASES: &[Case] = &[
    Case {
        chart: "real_taiko_drum_monster.tja",
        audio: "real_taiko_drum_monster.ogg",
        sample_rate: 48_000,
    },
    Case {
        chart: "real_mada_saitama_2000.tja",
        audio: "real_mada_saitama_2000.ogg",
        sample_rate: 48_000,
    },
    Case {
        chart: "real_iosys_aki_2024.tja",
        audio: "real_iosys_aki_2024.ogg",
        sample_rate: 48_000,
    },
    Case {
        chart: "real_hypernova.tja",
        audio: "real_hypernova.ogg",
        sample_rate: 44_100,
    },
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../difftest/fixtures")
}

#[test]
fn supplied_charts_decode_and_share_the_audio_clock() {
    let root = fixtures();
    let present = CASES.iter().all(|case| {
        root.join(case.chart).is_file() && root.join("audio").join(case.audio).is_file()
    });
    if !present {
        eprintln!("skip: the real chart/audio fixtures are not present");
        return;
    }
    for case in CASES {
        let chart_bytes = std::fs::read(root.join(case.chart)).expect(case.chart);
        let song = parse_with(
            &decode(&chart_bytes),
            ParseOptions {
                source_path: case.chart,
                external_lyric_texts: Default::default(),
                locale: "ja",
            },
        )
        .unwrap_or_else(|error| panic!("{}: {error}", case.chart));
        let course = song.courses.last().expect("chart has a course");

        let audio_bytes = std::fs::read(root.join("audio").join(case.audio)).expect(case.audio);
        let audio =
            decode_audio(&audio_bytes).unwrap_or_else(|error| panic!("{}: {error}", case.audio));
        assert_eq!(
            audio.sample_rate, case.sample_rate,
            "{} sample rate",
            case.audio
        );
        assert_eq!(audio.channels, 2, "{} channels", case.audio);
        assert!(
            audio.duration_secs() > 60.0,
            "{} unexpectedly short",
            case.audio
        );

        // The source frame count and the played-frame clock must describe the
        // same duration to sub-sample precision. A fixed 48 kHz sink would
        // fail this invariant for HYPERNOVA's 44.1 kHz source in production.
        let frames = (audio.samples.len() / audio.channels as usize) as u64;
        let mut clock = AudioClock::new(audio.sample_rate);
        clock.note_played(frames);
        let measured_ms = clock.played_time() * 1000.0;
        let decoded_ms = audio.duration_secs() * 1000.0;
        assert!(
            (measured_ms - decoded_ms).abs() < 0.001,
            "{} clock duration",
            case.audio
        );

        // Every chart must finish while its supplied BGM is still available;
        // allow a short authored tail but reject a material clock mismatch.
        assert!(
            course.chart_end_time_ms <= decoded_ms + 2_000.0,
            "{} chart ends at {:.3} ms, audio is {:.3} ms",
            case.chart,
            course.chart_end_time_ms,
            decoded_ms
        );

        if let Some(note) = course.notes.iter().find(|note| note.time_ms >= 0.0) {
            let frame = (note.time_ms / 1000.0 * audio.sample_rate as f64).round();
            let round_trip_ms = frame * 1000.0 / audio.sample_rate as f64;
            assert!(
                (round_trip_ms - note.time_ms).abs() <= 0.011,
                "{} note clock",
                case.chart
            );
        }
    }
}
