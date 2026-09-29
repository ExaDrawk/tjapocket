use tja_core::model::NoteType;
use tja_core::{parse_with, ParseOptions};

const CHART: &str = include_str!("../../../docs/verification/pixel_touch_judgement.tja");

#[test]
fn pixel_touch_fixture_places_sparse_don_ka_notes_at_the_verified_audio_times() {
    let song = parse_with(CHART, ParseOptions::new("pixel_touch_judgement.tja"))
        .expect("the Pixel touch fixture must remain a valid OpenTaiko TJA chart");
    let course = song
        .courses
        .iter()
        .find(|course| course.course.index == 3)
        .expect("Oni course");
    let expected = [
        (NoteType::Don, 5_937.5),
        (NoteType::Don, 6_125.0),
        (NoteType::Don, 6_312.5),
        (NoteType::Kat, 7_312.5),
        (NoteType::Kat, 7_625.0),
        (NoteType::Don, 8_187.5),
        (NoteType::Kat, 8_687.5),
        (NoteType::Don, 8_875.0),
        (NoteType::Kat, 10_687.5),
        (NoteType::Don, 10_750.0),
        (NoteType::Kat, 10_812.5),
        (NoteType::Kat, 11_312.5),
        (NoteType::Kat, 13_562.5),
    ];

    assert_eq!(course.bars.len(), 40);
    assert_eq!(course.notes.len(), expected.len());
    for (note, (kind, time_ms)) in course.notes.iter().zip(expected) {
        assert_eq!(note.kind, kind);
        assert!((note.time_ms - time_ms).abs() < 0.001);
    }
    assert!((course.chart_end_time_ms - 45_875.0).abs() < 0.001);
}
