use super::*;

fn sample_exam(kind: DanExamType, red: i32, gold: i32, less: bool) -> DanExam {
    DanExam {
        slot: 1,
        individual: false,
        kind,
        red_value: red,
        gold_value: gold,
        less,
    }
}

fn sample_live(amount: i64, notes_max: f64, remaining: f64) -> DanExamLive {
    DanExamLive {
        amount,
        notes_max,
        notes_remaining: remaining,
        ..Default::default()
    }
}

/// Dan_Cert.UpdateReachStatus: the more-than percentage ladder including
/// its exact boundaries (<50 Low, <95 High, <100 Near, then the gold
/// thirds).
#[test]
fn dan_reach_more_than_percentage_boundaries() {
    let exam = sample_exam(DanExamType::JudgePerfect, 1000, 1500, false);
    for (amount, expected) in [
        (0, DanReachStatus::Low),
        (499, DanReachStatus::Low),
        (500, DanReachStatus::High),
        (949, DanReachStatus::High),
        (950, DanReachStatus::NearSuccess),
        (999, DanReachStatus::NearSuccess),
        (1000, DanReachStatus::SuccessOrBetter),
        // Better percentage thirds: <33.33 / <66.66 / above.
        (1166, DanReachStatus::SuccessOrBetter),
        (1170, DanReachStatus::NearBetterSuccess),
        (1332, DanReachStatus::NearBetterSuccess),
        (1334, DanReachStatus::NearerBetterSuccess),
        (1500, DanReachStatus::BetterSuccess), // live exam past its gold border
    ] {
        assert_eq!(
            update_dan_reach(
                &exam,
                &sample_live(amount, 2000.0, 1500.0),
                DanReachStatus::Unknown
            ),
            expected,
            "amount {amount}"
        );
    }
}

/// Gauge/Accuracy are only finalised at the last chip, so they never
/// short-circuit to the rainbow state mid-song.
#[test]
fn dan_reach_gauge_and_accuracy_wait_for_the_last_chip() {
    let accuracy = sample_exam(DanExamType::Accuracy, 100, 150, false);
    let mut live = sample_live(100, 100.0, 50.0);
    live.perfect = 100;
    assert_eq!(
        update_dan_reach(&accuracy, &live, DanReachStatus::Unknown),
        DanReachStatus::SuccessOrBetter
    );
    let gauge = sample_exam(DanExamType::Gauge, 80, 100, false);
    assert_eq!(
        update_dan_reach(
            &gauge,
            &sample_live(40, 100.0, 50.0),
            DanReachStatus::Unknown
        ),
        DanReachStatus::High
    );
}

/// The less-than ladder: 20% danger, 30% low, then the remaining-notes
/// success ladder.
#[test]
fn dan_reach_less_than_boundaries() {
    let exam = sample_exam(DanExamType::JudgeBad, 30, 15, true);
    for (amount, remaining, expected) in [
        (25, 50.0, DanReachStatus::Danger),          // 5 of 30 left = 16%
        (22, 50.0, DanReachStatus::Low),             // 8 of 30 left = 26%
        (20, 50.0, DanReachStatus::High),            // cleared, window still open
        (20, 6.0, DanReachStatus::NearSuccess),      // 5..10% notes left
        (20, 4.0, DanReachStatus::NearerSuccess),    // <5% notes left
        (14, 50.0, DanReachStatus::SuccessOrBetter), // below the gold border
        (30, 0.0, DanReachStatus::Failure),          // border reached, final judge
    ] {
        let exam = if amount == 14 {
            sample_exam(DanExamType::JudgeBad, 30, 15, true)
        } else {
            exam.clone()
        };
        assert_eq!(
            update_dan_reach(
                &exam,
                &sample_live(amount, 100.0, remaining),
                DanReachStatus::Unknown
            ),
            expected,
            "amount {amount}, remaining {remaining}"
        );
    }
}

/// Failure and Danger predictions use the notes still to come, not just
/// the current percentage.
#[test]
fn dan_reach_predicts_from_the_remaining_notes() {
    let exam = sample_exam(DanExamType::JudgePerfect, 1000, 1500, false);
    // Even every remaining note cannot reach the border: failure.
    assert_eq!(
        update_dan_reach(
            &exam,
            &sample_live(0, 1000.0, 500.0),
            DanReachStatus::Unknown
        ),
        DanReachStatus::Failure
    );
    // Only a near-perfect remainder still reaches it: danger.
    assert_eq!(
        update_dan_reach(
            &exam,
            &sample_live(600, 1000.0, 400.0),
            DanReachStatus::Unknown
        ),
        DanReachStatus::Danger
    );
    // A branched chart does not lock a failure before the end.
    let mut branched = sample_live(0, 1000.0, 500.0);
    branched.has_branch = true;
    assert_eq!(
        update_dan_reach(&exam, &branched, DanReachStatus::Unknown),
        DanReachStatus::Danger
    );
    // Danger sticks until a success resets it (no danger condition here).
    assert_eq!(
        update_dan_reach(
            &exam,
            &sample_live(600, 1000.0, 1000.0),
            DanReachStatus::Danger
        ),
        DanReachStatus::Danger
    );
    // Combo: a 50-note cushion is the danger edge, and the live combo
    // still counts toward reachability.
    let combo = sample_exam(DanExamType::Combo, 100, 150, false);
    let mut combo_live = sample_live(0, 0.0, 45.0);
    combo_live.combo = 60;
    assert_eq!(
        update_dan_reach(&combo, &combo_live, DanReachStatus::Unknown),
        DanReachStatus::Danger
    );
    combo_live.notes_remaining = 200.0;
    assert_eq!(
        update_dan_reach(&combo, &combo_live, DanReachStatus::Unknown),
        DanReachStatus::Low
    );
}

/// Roll exams predict with the bar-roll time still to come.
#[test]
fn dan_reach_roll_uses_the_expected_bar_roll_hits() {
    let exam = sample_exam(DanExamType::Roll, 100, 150, false);
    let mut live = sample_live(50, 100.0, 50.0);
    live.bar_roll_max = 10.0;
    live.bar_roll_pass = 2.0;
    live.ms_bar_roll_max = 10_000.0;
    live.ms_bar_roll_pass = 1_000.0;
    live.current_bar_roll_ms = 0.0;
    // 8 bar rolls left over 9s: 20 hits/s * 9s = 180 expected, so no danger.
    assert_eq!(
        update_dan_reach(&exam, &live, DanReachStatus::Unknown),
        DanReachStatus::High
    );
    // Short remainder cannot reach the border: danger.
    live.ms_bar_roll_max = 1_100.0;
    assert_eq!(
        update_dan_reach(&exam, &live, DanReachStatus::Unknown),
        DanReachStatus::Danger
    );
}

/// Accuracy failure/danger use the live judged pool, as C# does.
#[test]
fn dan_reach_accuracy_uses_the_judged_pool() {
    let exam = sample_exam(DanExamType::Accuracy, 90, 100, false);
    let mut live = sample_live(0, 100.0, 50.0);
    live.good = 0;
    // 50 unjudged notes worth 100 points each cannot reach 90%: failure.
    assert_eq!(
        update_dan_reach(&exam, &live, DanReachStatus::Unknown),
        DanReachStatus::Failure
    );
    live.notes_remaining = 100.0;
    assert_eq!(
        update_dan_reach(&exam, &live, DanReachStatus::Unknown),
        DanReachStatus::Low
    );
}

/// `GetExamStatus` reads the truncated amount against both borders.
#[test]
fn dan_exam_live_status_uses_the_integer_amount() {
    let more = sample_exam(DanExamType::JudgePerfect, 10, 20, false);
    assert_eq!(
        sample_live(9, 100.0, 10.0).status(&more),
        DanExamStatus::Failure
    );
    assert_eq!(
        sample_live(10, 100.0, 10.0).status(&more),
        DanExamStatus::Success
    );
    assert_eq!(
        sample_live(19, 100.0, 10.0).status(&more),
        DanExamStatus::Success
    );
    assert_eq!(
        sample_live(20, 100.0, 10.0).status(&more),
        DanExamStatus::BetterSuccess
    );
    let less = sample_exam(DanExamType::JudgeBad, 30, 15, true);
    assert_eq!(
        sample_live(29, 100.0, 10.0).status(&less),
        DanExamStatus::Success
    );
    assert_eq!(
        sample_live(14, 100.0, 10.0).status(&less),
        DanExamStatus::BetterSuccess
    );
    assert_eq!(
        sample_live(30, 100.0, 10.0).status(&less),
        DanExamStatus::Failure
    );
    // An unset gold border (-1) reads as already better, like C#.
    let gold_only_red = sample_exam(DanExamType::JudgePerfect, 10, -1, false);
    assert_eq!(
        sample_live(10, 100.0, 10.0).status(&gold_only_red),
        DanExamStatus::BetterSuccess
    );
}

/// The percentages C# puts on the number and gauge textures.
#[test]
fn dan_exam_live_percentages_clamp_and_truncate() {
    let more = sample_exam(DanExamType::JudgePerfect, 30, 60, false);
    assert_eq!(sample_live(0, 100.0, 10.0).amount_percent(&more), 0.0);
    assert_eq!(sample_live(1, 100.0, 10.0).amount_percent(&more), 3.0);
    assert_eq!(sample_live(29, 100.0, 10.0).amount_percent(&more), 96.0);
    assert_eq!(sample_live(40, 100.0, 10.0).amount_percent(&more), 100.0);
    assert_eq!(sample_live(30, 100.0, 10.0).better_percent(&more), 0.0);
    assert_eq!(sample_live(45, 100.0, 10.0).better_percent(&more), 50.0);
    assert_eq!(sample_live(99, 100.0, 10.0).better_percent(&more), 100.0);
    let less = sample_exam(DanExamType::JudgeBad, 30, 15, true);
    assert_eq!(sample_live(0, 100.0, 10.0).displayed_amount(&less), 30.0);
    assert_eq!(sample_live(31, 100.0, 10.0).displayed_amount(&less), 0.0);
    // Accuracy uses its own rules for the gold ladder.
    let accuracy = sample_exam(DanExamType::Accuracy, 90, 100, false);
    assert_eq!(sample_live(95, 100.0, 10.0).better_percent(&accuracy), 0.0);
}
