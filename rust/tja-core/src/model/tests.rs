use super::*;

fn select_bpms(chart: &str) -> [i32; 3] {
    crate::parse_with(chart, crate::ParseOptions::new("bpm-panel.tja"))
        .expect("valid BPM fixture")
        .select_bpms()
}

#[test]
fn select_bpms_truncate_constant_metadata_and_handle_missing_courses() {
    assert_eq!(TjaSong::new("empty.tja").select_bpms(), [120; 3]);
    assert_eq!(
        select_bpms("BPM:199.9\nCOURSE:Oni\n#START\n0,\n#END"),
        [199; 3]
    );
}

#[test]
fn select_bpms_use_the_first_available_difficulty_not_file_order_or_all_courses() {
    let chart = "BPM:120.9\nCOURSE:Oni\n#START\n#BPMCHANGE 400\n0,\n#END\n\
                 COURSE:Easy\n#START\n#BPMCHANGE 90.7\n0,\n#BPMCHANGE 150.9\n#END";
    assert_eq!(select_bpms(chart), [120, 90, 150]);
}

#[test]
fn select_bpms_include_every_branch_and_commands_without_following_notes() {
    let chart = "BPM:120.9\nCOURSE:Oni\n#START\n#BPMCHANGE 999\n0,\n#END\n\
                 COURSE:Normal\n#START\n#BRANCHSTART p,50,80\n\
                 #N\n#BPMCHANGE 60.4\n0,\n\
                 #E\n#BPMCHANGE 300.8\n0,\n\
                 #M\n#BPMCHANGE 90.3\n0,\n\
                 #BRANCHEND\n#BPMCHANGE 400.9\n#END";
    assert_eq!(select_bpms(chart), [120, 60, 400]);
}

#[test]
fn course_id_parse_matches_kotlin_implementation() {
    assert_eq!(
        CourseId::parse("3"),
        CourseId {
            index: 3,
            label: String::new()
        }
    );
    assert_eq!(
        CourseId::parse("5"),
        CourseId {
            index: 5,
            label: "Dan".into()
        }
    );
    assert_eq!(
        CourseId::parse("99"),
        CourseId {
            index: 6,
            label: "Tower".into()
        }
    );
    assert_eq!(
        CourseId::parse("Oni"),
        CourseId {
            index: 3,
            label: String::new()
        }
    );
    assert_eq!(
        CourseId::parse("Edit"),
        CourseId {
            index: 4,
            label: String::new()
        }
    );
    // Unknown strings fall through to Oni like the Kotlin implementation.
    assert_eq!(
        CourseId::parse("whatever"),
        CourseId {
            index: 3,
            label: String::new()
        }
    );
    assert!(CourseId::parse("5").is_dan());
    assert!(CourseId::parse("Tower").is_tower());
}

#[test]
fn side_parsing() {
    assert_eq!(parse_side("ex"), Some(Side::Ex));
    assert_eq!(parse_side("BOTH"), Some(Side::Both));
    assert_eq!(parse_side("junk"), None);
}

#[test]
fn dan_exam_evaluation_red_and_gold() {
    let exam = DanExam {
        slot: 1,
        individual: false,
        kind: DanExamType::Score,
        red_value: 700_000,
        gold_value: 900_000,
        less: false,
    };
    let mut c = DanCounters::default();
    assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::Failure);
    c.score = 700_000;
    assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::Success);
    c.score = 900_000;
    assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::BetterSuccess);
    let less = DanExam {
        red_value: 30,
        gold_value: 15,
        less: true,
        ..exam
    };
    c.score = 0;
    assert_eq!(evaluate_dan_exam(&less, &c), DanExamStatus::BetterSuccess);
    c.score = 14;
    assert_eq!(evaluate_dan_exam(&less, &c), DanExamStatus::BetterSuccess);
    c.score = 15;
    assert_eq!(evaluate_dan_exam(&less, &c), DanExamStatus::Success);
    c.score = 30;
    assert_eq!(evaluate_dan_exam(&less, &c), DanExamStatus::Failure);
}

#[test]
fn dan_accuracy_uses_judged_notes_not_the_whole_chart() {
    let exam = DanExam {
        slot: 1,
        individual: false,
        kind: DanExamType::Accuracy,
        red_value: 80,
        gold_value: 90,
        less: false,
    };
    let mut c = DanCounters {
        perfect: 8,
        good: 2,
        bad: 0,
        total_notes: 100,
        ..DanCounters::default()
    };
    // (8*100 + 2*50) / 10 = 90, not 900/100 = 9.
    assert_eq!(dan_exam_value(&exam, &c), 90.0);
    assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::BetterSuccess);
    c.perfect = 8;
    c.good = 1;
    c.bad = 1;
    // (800 + 50) / 10 = 85: red but not gold.
    assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::Success);
    c.perfect = 8;
    c.good = 2;
    c.bad = 1;
    // (800 + 100) / 11 = 81.81...
    assert!((dan_exam_value(&exam, &c) - 900.0 / 11.0).abs() < 1e-9);
    c.perfect = 0;
    c.good = 0;
    c.bad = 0;
    assert_eq!(dan_exam_value(&exam, &c), 0.0);
    assert_eq!(evaluate_dan_exam(&exam, &c), DanExamStatus::Failure);
}

#[test]
fn musical_position_falls_back_to_bpm_interpolation() {
    let mut course = TjaCourse {
        bpm: 120.0,
        ..TjaCourse::default()
    };
    course.init_derived();
    // Empty clock: time * bpm / 15000 like the Kotlin implementation.
    assert_eq!(course.musical_position_at(15000.0, 0), 120.0);

    course.scroll_points = vec![
        TjaScrollPoint {
            time_ms: 0.0,
            scroll_position: 0.0,
            bpm: 120.0,
            branch: -1,
        },
        TjaScrollPoint {
            time_ms: 1000.0,
            scroll_position: 8.0,
            bpm: 120.0,
            branch: -1,
        },
    ];
    course.init_derived();
    assert_eq!(course.musical_position_at(500.0, 0), 4.0);
    // Per-branch views include the common (branch < 0) samples, so branch 1
    // interpolates the same clock like the Kotlin implementation.
    assert_eq!(course.musical_position_at(500.0, 1), 4.0);
}

#[test]
fn note_kinds_carry_open_taiko_flags() {
    assert!(NoteType::DonBig.big());
    assert!(!NoteType::Don.big());
    assert!(NoteType::Balloon.is_roll() && NoteType::Balloon.is_balloon());
    assert!(NoteType::FuseRoll.is_balloon());
    assert!(!NoteType::Mine.is_roll());
    let n = TjaNote::at(100.0, NoteType::Mine);
    assert!(!n.is_judgeable());
    let n = TjaNote::at(100.0, NoteType::Don);
    assert!(n.is_judgeable() && n.scroll == 1.0 && n.branch == -1);
}
