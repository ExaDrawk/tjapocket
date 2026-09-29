use tja_core::model::NoteType;
use tja_core::{parse_with, ParseOptions};

const CHART: &str = include_str!("../../tja-skin/testdata/visual_special_notes_60.tja");

#[test]
fn sixty_bpm_visual_fixture_keeps_all_open_taiko_note_types_visible_together() {
    let song = parse_with(CHART, ParseOptions::new("visual_special_notes_60.tja"))
        .expect("the grouped note-visual fixture must remain a valid TJA chart");
    let course = song
        .courses
        .iter()
        .find(|course| course.course.index == 3)
        .expect("Oni course");
    let first_measure_step_ms = 4_000.0 / 10.0;
    let second_measure_step_ms = 4_000.0 / 12.0;
    let expected = [
        (NoteType::Don, 0.0),
        (NoteType::Kat, first_measure_step_ms),
        (NoteType::DonBig, first_measure_step_ms * 2.0),
        (NoteType::KatBig, first_measure_step_ms * 3.0),
        (NoteType::Roll, first_measure_step_ms * 4.0),
        (NoteType::RollBig, first_measure_step_ms * 6.0),
        (NoteType::Balloon, first_measure_step_ms * 8.0),
        (NoteType::Kusudama, 4_000.0),
        (NoteType::DonHand, 4_000.0 + second_measure_step_ms),
        (NoteType::KatHand, 4_000.0 + second_measure_step_ms * 2.0),
        (NoteType::Mine, 4_000.0 + second_measure_step_ms * 3.0),
        (NoteType::FuseRoll, 4_000.0 + second_measure_step_ms * 4.0),
        (NoteType::Adlib, 4_000.0 + second_measure_step_ms * 6.0),
        (NoteType::Kadon, 4_000.0 + second_measure_step_ms * 7.0),
        (NoteType::RollClap, 4_000.0 + second_measure_step_ms * 8.0),
        (NoteType::RollKat, 4_000.0 + second_measure_step_ms * 10.0),
    ];

    assert_eq!(course.notes.len(), expected.len());
    for (note, (kind, time_ms)) in course.notes.iter().zip(expected) {
        assert_eq!(note.kind, kind);
        assert!((note.time_ms - time_ms).abs() < 0.001);
    }
    assert!((course.chart_end_time_ms - 8_000.0).abs() < 0.001);
}
