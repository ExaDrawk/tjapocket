use super::*;
use crate::model::TjaSong;
use crate::parser::{parse_with, ParseOptions};

#[test]
fn audio_updates_only_process_due_notes_in_a_long_chart() {
    let mut text = String::from("BPM:120\nCOURSE:Oni\n#START\n");
    for _ in 0..10_000 {
        text.push_str("12,\n");
    }
    text.push_str("#END\n");
    let song = parse_min(&text);
    for auto_play in [false, true] {
        let mut engine = GameEngine::new(
            song.courses[0].clone(),
            GameSettings {
                auto_play,
                ..Default::default()
            },
        );
        engine.start();
        for frame in 0..200 {
            engine.update(frame as f64 * 5.0);
        }
        if auto_play {
            assert_eq!(engine.result().perfect, 1);
        } else {
            assert_eq!(engine.result().bad, 1);
            assert_eq!(engine.tap(1000.0, false), Some(Judge::Perfect));
        }
        assert_eq!(engine.result().good, 0);
        assert_eq!(
            engine.note_state[2],
            NoteState::Pending,
            "future notes remain untouched"
        );
        engine.update(2010.0);
        if auto_play {
            assert_eq!(engine.result().perfect, 3);
        } else {
            assert_eq!(engine.result().bad, 1);
        }
    }
}

#[test]
fn shinuchi_parameters_share_the_gen4_rank_ceiling_and_include_common_master_notes() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n111,\n#END");
    let params = ShinuchiScoreParameters::for_course(&song.courses[0]);
    assert_eq!(params.score_per_note, 333_340);
    assert_eq!(params.rank_ceiling, 1_000_020);
    let mut course = song.courses[0].clone();
    course.has_branch = true;
    course.branch_notes[2] = vec![course.notes.pop().unwrap()];
    assert_eq!(
        ShinuchiScoreParameters::for_course(&course),
        params,
        "common notes and master notes form one path"
    );
    let mut engine = GameEngine::new(
        course,
        GameSettings {
            shinuchi_mode: true,
            ..Default::default()
        },
    );
    engine.start();
    assert_eq!(engine.result().rank_ceiling, params.rank_ceiling);
    assert_eq!(engine.shinuchi_score_per_note, params.score_per_note);
}

#[test]
fn shinuchi_balloon_and_roll_budget_match_integer_chip_duration_and_ceiling() {
    let song = parse_min("BPM:120\nBALLOON:5\nCOURSE:Oni\n#START\n111,\n7008,\n5008,\n#END");
    let params = ShinuchiScoreParameters::for_course(&song.courses[0]);
    // 3 notes, 5 capped balloon hits, 1500ms roll -> 24.9 roll hits.
    // ceil((1M - 500 - 2490)/3/10)*10 = 332340.
    // ceiling = 997020 + 500 + ceil(24.9/10)*1000 = 1000520.
    assert_eq!(
        params,
        ShinuchiScoreParameters {
            score_per_note: 332_340,
            rank_ceiling: 1_000_520
        }
    );
    assert_eq!(
        crate::score_rank_with_ceiling(1_000_000, params.rank_ceiling),
        5
    );
    assert_eq!(
        crate::score_rank_with_ceiling(1_000_519, params.rank_ceiling),
        5
    );
    assert_eq!(
        crate::score_rank_with_ceiling(1_000_520, params.rank_ceiling),
        6
    );
    assert_eq!(
        crate::score_rank_with_ceiling(499_999, params.rank_ceiling),
        -1
    );
    let empty = ShinuchiScoreParameters::for_course(&TjaCourse::default());
    assert_eq!(
        empty,
        ShinuchiScoreParameters {
            score_per_note: 1_000_000,
            rank_ceiling: 1_000_000
        }
    );
}

#[test]
fn gogo_cue_keeps_chart_start_after_a_skipped_short_range_and_resets_on_restart() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n\
        #GOGOSTART\n#DELAY 0.02\n#GOGOEND\n0000,\n#END",
        GameSettings::default(),
    );
    engine.update(999.0);
    assert_eq!(engine.gogo_start_ms(), None);
    engine.update(1025.0);
    assert!(!engine.gogo());
    assert_eq!(engine.gogo_start_ms(), Some(1000.0));
    engine.start();
    assert_eq!(engine.gogo_start_ms(), None);
    engine.update(1010.0);
    assert!(engine.gogo());
    assert_eq!(engine.gogo_start_ms(), Some(1000.0));
}

#[test]
fn gogo_cue_uses_selected_branch_history_and_the_latest_start() {
    let range = |start, branch| crate::TjaRange {
        start,
        end: start + 10.0,
        branch,
        segment_index: 0,
    };
    let course = crate::TjaCourse {
        gogo_ranges: vec![range(100.0, -1), range(140.0, 1), range(120.0, 0)],
        chart_end_time_ms: 1000.0,
        ..Default::default()
    };
    for (branch, expected) in [(0, 120.0), (1, 140.0), (2, 100.0)] {
        let mut engine = GameEngine::new(course.clone(), GameSettings::default());
        engine.start();
        engine.branch_choices.push(branch);
        engine.update(200.0);
        assert!(!engine.gogo());
        assert_eq!(engine.gogo_start_ms(), Some(expected));
    }
}

#[test]
fn tempo_commands_apply_without_waiting_for_notes_and_preserve_equal_time_order() {
    let song=crate::parse_with("BPM:120\nOFFSET:0.25\nCOURSE:Oni\n#START\n#BPMCHANGE 180\n#BPMCHANGE 90\n#DELAY 1\n0000,\n#BPMCHANGE 240\n#END\n", crate::ParseOptions::new("tempo.tja")).unwrap();
    let course = song.courses[0].clone();
    assert_eq!(course.tempo_changes.len(), 3);
    assert_eq!(course.tempo_changes[0].time_ms, -250.0);
    assert_eq!(course.tempo_changes[1].time_ms, -250.0);
    let last = course.tempo_changes[2].time_ms;
    assert!((last - (750.0 + 240_000.0 / 90.0)).abs() < 0.000001);
    let engine = super::GameEngine::new(course, super::GameSettings::default());
    assert_eq!(engine.bpm_at(-251.0), 120.0);
    assert_eq!(engine.bpm_at(-250.0), 90.0);
    assert_eq!(
        engine.bpm_at(0.0),
        90.0,
        "tempo is already active during the delay before all notes"
    );
    assert_eq!(engine.bpm_at(last - 0.001), 90.0);
    assert_eq!(
        engine.bpm_at(last),
        240.0,
        "a final tempo command needs no following note"
    );
}

#[test]
fn tempo_queries_follow_branch_history_and_do_not_leak_between_courses() {
    let song=crate::parse_with("BPM:120\nCOURSE:Oni\n#START\n0000,\n#BRANCHSTART p,50,80\n#N\n#BPMCHANGE 180\n0000,\n#E\n#BPMCHANGE 240\n0000,\n#M\n#BPMCHANGE 300\n0000,\n#BRANCHEND\n0000,\n#END\nCOURSE:Normal\n#START\n0000,\n#END\n", crate::ParseOptions::new("tempo.tja")).unwrap();
    let course = song
        .courses
        .iter()
        .find(|course| course.course == crate::CourseId::parse("Oni"))
        .unwrap()
        .clone();
    assert_eq!(course.tempo_changes.len(), 3);
    assert_eq!(
        course
            .tempo_changes
            .iter()
            .map(|event| (event.branch, event.segment_index))
            .collect::<Vec<_>>(),
        [(0, 0), (1, 0), (2, 0)]
    );
    for (branch, bpm) in [(0, 180.0), (1, 240.0), (2, 300.0)] {
        let mut engine = super::GameEngine::new(course.clone(), super::GameSettings::default());
        engine.branch_choices.push(branch);
        assert_eq!(engine.bpm_at(1999.0), 120.0);
        assert_eq!(engine.bpm_at(2000.0), bpm);
        assert_eq!(
            engine.bpm_at(5000.0),
            bpm,
            "retain the selected historical branch's last tempo"
        );
    }
    let normal = song
        .courses
        .iter()
        .find(|course| course.course == crate::CourseId::parse("Normal"))
        .unwrap();
    assert!(normal.tempo_changes.is_empty());
}

#[test]
fn tempo_changes_at_the_embedded_command_boundary() {
    let song = crate::parse_with(
        "BPM:120\nCOURSE:Oni\n#START\n0000\n#BPMCHANGE 240\n0000,\n#END\n",
        crate::ParseOptions::new("tempo.tja"),
    )
    .unwrap();
    let course = song.courses[0].clone();
    assert_eq!(course.tempo_changes[0].time_ms, 1000.0);
    let engine = super::GameEngine::new(course, super::GameSettings::default());
    assert_eq!(engine.bpm_at(999.99), 120.0);
    assert_eq!(engine.bpm_at(1000.0), 240.0);
}

#[test]
fn judge_scroll_follows_audio_time_interrupts_and_selected_branch() {
    use crate::model::JPosScroll;
    let event = |time_ms, duration, dx, dy, branch| JPosScroll {
        time_ms,
        move_duration_ms: duration,
        delta_x: dx,
        delta_y: dy,
        direction: 1,
        branch,
        segment_index: -1,
    };
    let course = crate::model::TjaCourse {
        jpos_scrolls: vec![
            event(1000.0, 4000.0, 400.0, 200.0, -1),
            event(2000.0, 1000.0, 900.0, 900.0, 1),
            event(2000.0, 1000.0, -100.0, 50.0, -1),
            event(3500.0, 0.0, 10.0, -20.0, -1),
        ],
        ..Default::default()
    };
    let engine = super::GameEngine::new(course, super::GameSettings::default());
    assert_eq!(engine.judge_scroll_offset_at(999.0), (0.0, 0.0));
    assert_eq!(engine.judge_scroll_offset_at(1500.0), (50.0, 25.0));
    assert_eq!(engine.judge_scroll_offset_at(2000.0), (100.0, 50.0));
    assert_eq!(engine.judge_scroll_offset_at(2500.0), (50.0, 75.0));
    assert_eq!(engine.judge_scroll_offset_at(3000.0), (0.0, 100.0));
    assert_eq!(engine.judge_scroll_offset_at(3500.0), (10.0, 80.0));
    assert_eq!(engine.judge_scroll_offset_at(10000.0), (10.0, 80.0));
    assert_eq!(
        engine.judge_scroll_offset_at(1500.0),
        (50.0, 25.0),
        "rewind is deterministic"
    );
    assert_eq!(engine.judge_scroll_offset_at(f64::NAN), (0.0, 0.0));
}

fn parse_min(text: &str) -> TjaSong {
    parse_with(text, ParseOptions::new("engine.tja")).expect("parse")
}

#[test]
fn extreme_kill_zone_divides_by_the_route_notes_not_the_common_ones() {
    // Common: 4 DON. Route 0 adds 4 DON. C# nNotesCount_Branch[0] = 8, while the common count is 4.
    let song = parse_min(
        ".FORCEGAUGE:extreme\nBPM:120\nCOURSE:Oni\n#START\n1111,\n#BRANCHSTART r,0,0\n#N\n1111,\n#E\n0000,\n#M\n0000,\n#BRANCHEND\n#END\n",
    );
    let course = song.courses[0].clone();
    assert_eq!(course.gauge_type, GaugeType::Extreme);
    let common = course.total_notes();
    let route = common
        + course.branch_notes[0]
            .iter()
            .filter(|n| n.is_judgeable())
            .count();
    assert_eq!((common, route), (4, 8));
    let threshold = clear_gauge_threshold(course.course.index, course.level);
    assert!(threshold > 0.0);
    let mut engine = GameEngine::new(course, GameSettings::default());
    engine.current_branch = 0;
    engine.count_perfect = 4;
    let route_gate = threshold * 4.0 / route as f64;
    let common_gate = threshold * 4.0 / common as f64;
    assert!(route_gate < common_gate);
    // Between the two gates: cleared against the route's kill zone, not against the common one.
    engine.gauge = (route_gate + common_gate) / 2.0;
    assert!(engine.is_cleared());
    engine.gauge = route_gate * 0.9;
    assert!(!engine.is_cleared());
}

#[test]
fn play_options_justice_changes_only_good_and_bad_windows() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n";
    for (mode, dt, expected) in [
        (0, 50.0, Judge::Good),
        (1, 50.0, Judge::Bad),
        (2, 95.0, Judge::Good),
        (1, 10.0, Judge::Perfect),
        (2, 10.0, Judge::Perfect),
    ] {
        let mut engine = engine_for(
            chart,
            GameSettings {
                justice: mode,
                ..Default::default()
            },
        );
        assert_eq!(engine.tap(dt, true), Some(expected));
    }
}

#[test]
fn play_options_score_multiplier_matches_source_truncation_and_event_delta() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\nSCOREMODE:1\nSCOREINIT:450\nSCOREDIFF:0\n#START\n1,\n#END\n",
        GameSettings {
            score_multiplier: Some(0.6),
            ..Default::default()
        },
    );
    assert_eq!(engine.tap(0.0, true), Some(Judge::Perfect));
    assert_eq!(engine.score(), 270);
    let mut events = Vec::new();
    engine.drain_judge_events(&mut events);
    assert_eq!(events[0].score_delta, 270);
}

fn engine_for(text: &str, settings: GameSettings) -> GameEngine {
    let song = parse_min(text);
    let course = song.courses.into_iter().next().unwrap();
    let mut engine = GameEngine::new(course, settings);
    engine.start();
    engine
}

#[test]
fn hard_gauge_ends_the_run_when_soul_gauge_reaches_zero() {
    let mut engine = engine_for(
        ".FORCEGAUGE:Hard\nBPM:60\nCOURSE:Oni\nLEVEL:10\n#START\n1111111111111111,\n#END\n",
        GameSettings::default(),
    );
    engine.update(engine.course().notes.last().unwrap().time_ms + 200.0);
    assert_eq!(engine.result().bad, engine.course().total_notes() as i64);
    assert_eq!(engine.gauge(), 0.0);
    assert!(engine.finished());
    assert!(!engine.result().cleared);
    // the clear is lost on the hard gauge: SetStageFailed (CStagePlayScreenCommon.cs:1844-1856)
    assert!(engine.stage_failed());
}

#[test]
fn a_normal_gauge_run_that_ends_empty_is_not_a_failed_stage_and_the_chart_speed_is_the_practice_rate(
) {
    // CStagePlayScreenCommon.cs:1844 only fails hard/extreme gauges; CTja.cs:4779 divides by SongPlaybackSpeed
    let mut engine = engine_for(
        ".FORCEGAUGE:Normal\nBPM:60\nCOURSE:Oni\nLEVEL:10\n#START\n1111111111111111,\n#END\n",
        GameSettings::default(),
    );
    engine.update(engine.course().notes.last().unwrap().time_ms + 200.0);
    assert!(!engine.stage_failed());
    assert_eq!(engine.chart_speed(), 1.0);

    let slow = engine_for(
        "BPM:60\nCOURSE:Oni\nLEVEL:10\n#START\n1111,\n#END\n",
        GameSettings {
            practice_rate: Some(0.5),
            ..GameSettings::default()
        },
    );
    assert_eq!(slow.chart_speed(), 0.5);
}

#[test]
fn a_missed_note_moves_the_gauge_then_raises_its_miss_flag_then_counts_the_miss() {
    // CStagePlayScreenCommon.cs:1761-1763 (UpdateGauge, then the judge switch), cs:2051 (the flag in the Bad case),
    // cs:2053 (the reaction). The fuse roll is the other order (cs:4120-4122, see its own test).
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n",
        GameSettings::default(),
    );
    engine.update(engine.course().notes.last().unwrap().time_ms + 200.0);
    let mut cues = Vec::new();
    engine.drain_chara_cues(&mut cues);
    let order: Vec<CharaCue> = cues.iter().map(|event| event.cue).collect();
    assert!(matches!(
        order.first(),
        Some(CharaCue::Start { cleared: false })
    ));
    let gauge = order
        .iter()
        .position(|cue| matches!(cue, CharaCue::Gauge { decrease: true, .. }))
        .expect("a miss moves the gauge down");
    assert_eq!(order[gauge + 1], CharaCue::MissFlag);
    assert_eq!(order[gauge + 2], CharaCue::CountMiss);
    // the queue is drained once
    engine.drain_chara_cues(&mut cues);
    assert!(cues.is_empty());
}

#[test]
fn a_mine_left_unhit_is_avoided_and_moves_neither_the_gauge_nor_the_character() {
    // A mine is not a missable note (NotesManager.cs:288-289), so UpdateGauge neither damages it (cs:1796-1797) nor
    // starts a decrease for it (cs:1805); an avoided mine counts as nMineAvoid (cs:1731-1737), not as a miss.
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\nC,\n#END\n",
        GameSettings::default(),
    );
    let before = engine.gauge();
    let mut cues = Vec::new();
    engine.drain_chara_cues(&mut cues);
    engine.update(engine.course().notes.last().unwrap().time_ms + 500.0);
    assert_eq!(
        engine.gauge(),
        before,
        "an avoided mine moves the gauge by nothing"
    );
    let result = engine.result();
    assert_eq!(result.mine_avoid, 1);
    assert_eq!(result.mine, 0);
    assert_eq!(result.bad, 0);
    engine.drain_chara_cues(&mut cues);
    assert!(
        cues.iter()
            .all(|event| matches!(event.cue, CharaCue::Start { .. })),
        "no miss flag, gauge or counted-miss cue: {:?}",
        cues.iter().map(|event| event.cue).collect::<Vec<_>>()
    );
}

#[test]
fn a_mine_hit_moves_the_gauge_then_raises_its_miss_flag_then_counts_the_miss() {
    // A hit mine is judged Bad (CStagePlayScreenCommon.cs:1714-1718): UpdateGauge's MineDamage (cs:1794-1795),
    // then the miss flag (cs:2051) and its reaction (cs:2053). The same order as a missed note, with the mine's
    // own damage; the mine is counted as a mine, not as a bad note (cs:1718 resets the judge to Bad).
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\nC,\n#END\n",
        GameSettings::default(),
    );
    let time = engine.course().notes.last().unwrap().time_ms;
    let mut cues = Vec::new();
    engine.drain_chara_cues(&mut cues);
    assert_eq!(engine.tap(time, true), Some(Judge::Bad));
    engine.drain_chara_cues(&mut cues);
    let order: Vec<CharaCue> = cues.iter().map(|event| event.cue).collect();
    let gauge = order
        .iter()
        .position(|cue| matches!(cue, CharaCue::Gauge { decrease: true, .. }))
        .expect("a mine hit moves the gauge down");
    assert_eq!(order[gauge + 1], CharaCue::MissFlag);
    assert_eq!(order[gauge + 2], CharaCue::CountMiss);
    let result = engine.result();
    assert_eq!(result.mine, 1);
    assert_eq!(result.bad, 0);
}

#[test]
fn a_hard_gauge_play_starts_with_its_clear_held() {
    // CStagePlayScreenCommon.cs:4636-4645: the clear is held from the start on a hard or extreme gauge
    let mut engine = engine_for(
        ".FORCEGAUGE:Hard\nBPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n",
        GameSettings::default(),
    );
    let mut cues = Vec::new();
    engine.drain_chara_cues(&mut cues);
    assert_eq!(
        cues.first().map(|event| event.cue),
        Some(CharaCue::Start { cleared: true })
    );
}

#[test]
fn taps_score_and_combo_like_the_reference_implementation() {
    // One note every 2000ms; tap each exactly on time.
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n",
        GameSettings::default(),
    );
    for k in 0..4 {
        let t = k as f64 * 500.0;
        let judge = engine.tap(t, true);
        assert_eq!(judge, Some(Judge::Perfect), "tap {k}");
    }
    let result = engine.result();
    assert_eq!(result.perfect, 4);
    assert_eq!(result.max_combo, 4);
    assert!(result.cleared);
    assert!(result.all_perfect);
}

#[test]
fn global_exam_failure_records_the_current_song() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\nEXAM1:jb,1,1,l\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\n1000,\n1000,\n#END\n",
        GameSettings::default(),
    );
    let notes = engine.course().notes.clone();
    assert_eq!(engine.tap(notes[0].time_ms, true), Some(Judge::Perfect));
    engine.update(notes[1].time_ms + 200.0);
    engine.dan_judge_tick();
    // The failure is in the last song, so the run is not cut; it still
    // reports the failing segment and title.
    assert!(!engine.finished());
    let result = engine.result();
    assert_eq!(result.dan_failed_segment, 1);
    assert_eq!(result.dan_failure_song_title.as_deref(), Some("Second"));
    assert_eq!(result.dan_song_reached, Some(1));
}

#[test]
fn individual_score_failure_stops_at_the_next_song_boundary() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:s,999999,1000000,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:s,999999,1000000,m\n1000,\n#END\n",
        GameSettings::default(),
    );
    let first_note = engine.course().notes[0].time_ms;
    let first_end = engine.course().dan_songs[0].end_time_ms;
    let second_start = engine.course().dan_songs[1].start_time_ms;
    assert!(
        first_end < second_start,
        "#NEXTSONG sits in the 6.2s curtain"
    );
    assert_eq!(engine.tap(first_note, true), Some(Judge::Perfect));
    engine.dan_judge_tick();
    // Detected at the song's last chip but the song is not stopped there.
    assert!(!engine.finished());
    assert_eq!(engine.result().dan_failed_segment, 0);
    engine.update(first_end - 1.0);
    engine.dan_judge_tick();
    assert!(!engine.finished());
    // CStagePlayScreenCommon: the next #NEXTSONG seeks to the chart end.
    engine.update(first_end);
    assert!(engine.finished());
    let result = engine.result();
    assert_eq!(result.dan_failed_segment, 0);
    assert_eq!(result.dan_failure_song_title.as_deref(), Some("First"));
    assert_eq!(result.dan_exam_results[0].status, DanExamStatus::Failure);
    assert_eq!(result.dan_song_reached, Some(0));
}

#[test]
fn notes_after_a_dan_failure_cut_are_judged_during_the_end_sequence() {
    // OpenTaiko keeps judging notes while the dan end animation and fade run
    // after the failure cut; they land in the next song's hidden row and the
    // summary. The hold is the skin's end sequence length.
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:jp,999,1000,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\n1000,\n1000,\n#END\n",
        GameSettings {
            auto_play: true,
            ..GameSettings::default()
        },
    );
    let notes = engine.course().notes.clone();
    let first_end = engine.course().dan_songs[0].end_time_ms;
    let hold = notes[1].time_ms - first_end + 1000.0;
    engine.set_dan_failed_hold_ms(hold);
    engine.update(notes[0].time_ms);
    engine.dan_judge_tick();
    assert_eq!(engine.result().dan_failed_segment, 0, "failure detected");
    engine.update(first_end);
    assert!(engine.finished(), "the next #NEXTSONG cuts the chart");
    assert_eq!(engine.result().perfect, 1);
    engine.update(notes[1].time_ms);
    let result = engine.result();
    assert_eq!(result.perfect, 2);
    assert_eq!(result.dan_song_results[1].perfect, 1);
    // past the end sequence nothing more is judged
    engine.update(notes[2].time_ms);
    assert_eq!(engine.result().perfect, 2);
}

#[test]
fn notes_after_a_dan_failure_cut_are_not_judged_without_an_end_sequence() {
    // A 0.5 skin (TjaPocket_SkinFormat=opentaiko-0.5): OpenTaiko 0.5.3's chip
    // loop returns on IsDanFailed, so nothing after the cut is judged and the
    // summary stays at the song rows.
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:jp,999,1000,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\n1000,\n1000,\n#END\n",
        GameSettings {
            auto_play: true,
            ..GameSettings::default()
        },
    );
    let notes = engine.course().notes.clone();
    let first_end = engine.course().dan_songs[0].end_time_ms;
    engine.update(notes[0].time_ms);
    engine.dan_judge_tick();
    assert_eq!(engine.result().dan_failed_segment, 0, "failure detected");
    engine.update(first_end);
    assert!(engine.finished(), "the next #NEXTSONG cuts the chart");
    engine.update(notes[1].time_ms);
    assert_eq!(engine.result().perfect, 1);
    assert_eq!(engine.result().dan_song_results[1].perfect, 0);
}

#[test]
fn a_dan_without_exams_passes_its_result() {
    // dan_atstart: one song, no EXAM line. GetResultExamStatus starts at
    // Better_Success and no exam lowers it (CStageResult.cs:1335-1346), so
    // the PC result is a pass (the OWM result showed PERFECT PERFORMANCE).
    let mut engine = engine_for(
        "TITLE:Dan AtStart\nBPM:120\nCOURSE:Dan\n#START\n\
         #NEXTSONG Song One,Sub1,Genre1,dan1.tja,300,100,9\n1111,\n#END\n",
        GameSettings {
            auto_play: true,
            ..GameSettings::default()
        },
    );
    engine.update(engine.course().chart_end_time_ms + 2_000.0);
    let result = engine.result();
    assert!(result.dan_exam_results.is_empty(), "no exams are declared");
    assert_eq!(
        result.dan_overall_status,
        Some(DanExamStatus::BetterSuccess)
    );
    assert_eq!(result.perfect, 4);
}

#[test]
fn last_song_failure_plays_to_the_end_instead_of_cutting() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:s,0,2,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:s,999999,1000000,m\n1000,\n#END\n",
        GameSettings::default(),
    );
    let first_note = engine.course().notes[0].time_ms;
    assert_eq!(engine.tap(first_note, true), Some(Judge::Perfect));
    let last_end = engine.course().dan_songs[1].end_time_ms;
    let chart_end = engine.course().chart_end_time_ms;
    engine.update(last_end);
    engine.dan_judge_tick();
    assert!(!engine.finished(), "the last song never seeks to the end");
    assert_eq!(engine.result().dan_failed_segment, 1);
    engine.update(chart_end + 2_000.0);
    assert!(engine.finished());
    assert_eq!(engine.result().dan_song_reached, Some(1));
}

#[test]
fn per_song_exam_declared_only_by_later_songs_is_judged_on_song_zero() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:s,1,2,m\n1000,\n#END\n",
        GameSettings::default(),
    );
    // CTja copies the second song's EXAM1 into song 0 before Start(0);
    // missing song 0's only note fails that copy at the song's last chip.
    engine.update(engine.course().dan_songs[0].end_time_ms - 1.0);
    engine.dan_judge_tick();
    let result = engine.result();
    let rows: Vec<_> = result
        .dan_exam_results
        .iter()
        .filter(|row| row.exam.slot == 1)
        .collect();
    assert_eq!(rows.len(), 2, "song 0's copy plus song 1's own row");
    assert!(rows.iter().all(|row| row.exam.individual));
    assert_eq!(rows[0].song_index, 0);
    assert_eq!(rows[0].status, DanExamStatus::Failure);
    assert_eq!(result.dan_failed_segment, 0);
}

#[test]
fn branched_dan_suppresses_only_its_own_live_failure_check() {
    let branched = "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:jp,999999,1000000,m\n\
         #BRANCHSTART r,0,0\n#N\n1000,\n#E\n1000,\n#M\n1000,\n#BRANCHEND\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:jp,0,1,m\n1000,\n#END\n";
    let mut engine = engine_for(branched, GameSettings::default());
    let first_end = engine.course().dan_songs[0].end_time_ms;
    let mid = (engine.course().dan_songs[0].start_time_ms + first_end) / 2.0;
    assert!(engine.course().dan_songs[0]
        .exams
        .iter()
        .any(|exam| exam.individual));
    engine.update(mid);
    engine.dan_judge_tick();
    assert_eq!(
        engine.result().dan_failed_segment,
        -1,
        "a branch's live failure check is suppressed for its own song"
    );
    // The final judge at the song's last chip still fails it.
    engine.update(first_end);
    engine.dan_judge_tick();
    assert_eq!(engine.result().dan_failed_segment, 0);

    // Without the branch the same exam fails as soon as it is unwinnable:
    // a branch in another song must not disable the live check.
    let plain = "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:jp,999999,1000000,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:jp,0,1,m\n1000,\n#END\n";
    let mut engine = engine_for(plain, GameSettings::default());
    engine.update(mid);
    engine.dan_judge_tick();
    assert_eq!(engine.result().dan_failed_segment, 0);
}

#[test]
fn dan_sounds_play_at_the_first_song_the_next_song_and_the_failure() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM1:jp,2,3,m\n1000,\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:jp,0,1,m\n1000,\n#END\n",
        GameSettings::default(),
    );
    // Before the chart starts the first song's curtain has not sounded.
    engine.update(-100.0);
    assert!(engine.drain_dan_sounds().is_empty());
    engine.update(0.0);
    assert_eq!(engine.drain_dan_sounds(), vec![DanSound::SectionFirst]);
    // Resolve the reach status before the failure so the warning is not
    // suppressed by PC's "old status != Unknown" rule.
    engine.dan_judge_tick();
    assert!(engine.drain_dan_sounds().is_empty());
    // Missing both song-0 notes fails the per-song exam at its last chip;
    // the next song's curtain was queued by the same update.
    let first_end = engine.course().dan_songs[0].end_time_ms;
    engine.update(first_end);
    engine.dan_judge_tick();
    assert_eq!(
        engine.drain_dan_sounds(),
        vec![DanSound::Section, DanSound::Failed]
    );
}

#[test]
fn dan_exam_can_improve_from_red_to_gold_during_play() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\nEXAM1:jp,1,2,m\n#START\n#NEXTSONG First,,,first.ogg,100,0\n1100,\n#END\n",
        GameSettings::default(),
    );
    let notes = engine.course().notes.clone();
    assert_eq!(engine.tap(notes[0].time_ms, true), Some(Judge::Perfect));
    engine.dan_judge_tick();
    assert_eq!(
        engine.result().dan_exam_results[0].status,
        DanExamStatus::Success
    );
    assert_eq!(engine.tap(notes[1].time_ms, true), Some(Judge::Perfect));
    engine.dan_judge_tick();
    assert_eq!(
        engine.result().dan_exam_results[0].status,
        DanExamStatus::BetterSuccess
    );
}

#[test]
fn dan_exam_live_reports_pending_notes_and_the_last_chip() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\nEXAM1:jp,1,2,m\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\n1100,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM2:r,1,2,m\n1100,\n#END\n",
        GameSettings::default(),
    );
    let notes = engine.course().notes.clone();
    assert!(notes.len() >= 4);
    engine.update(notes[0].time_ms + 10.0);
    let live = engine.dan_exam_live();
    assert_eq!(
        live.len(),
        3,
        "header exam, song 0's copy of the later song's exam, and its own row"
    );
    // The header exam spans the whole medley and counts every judgement.
    assert_eq!(live[0].amount, 0);
    assert!(live[0].notes_max >= 4.0);
    assert_eq!(live[0].notes_remaining, live[0].notes_max);
    assert!(!live[0].after_last_chip);
    assert!(!live[0].has_branch);
    assert!(live[0].score_remaining_points > 0.0);
    assert!(live[0].score_per_hit_max >= 100.0);
    // The per-song roll exam only covers its own #NEXTSONG segment, and
    // CTja's copy on song 0 covers song 0's notes.
    for row in &live[1..] {
        assert!(row.notes_max > 0.0 && row.notes_max < live[0].notes_max);
        assert_eq!(row.bar_roll_max, 0.0);
    }
    // After the last note the exam is past its last chip and has nothing
    // left to earn. Step the clock like playback so misses land in their
    // own segment.
    let end = engine.course().notes.last().unwrap().time_ms + 2_000.0;
    let mut t = engine.course().notes[0].time_ms + 10.0;
    while t < end {
        t += 100.0;
        engine.update(t);
    }
    let live = engine.dan_exam_live();
    assert!(live[0].after_last_chip);
    assert_eq!(live[0].notes_remaining, 0.0);
    assert_eq!(live[0].score_remaining_points, 0.0);
}

#[test]
fn dan_uses_each_songs_score_parameters() {
    let engine = engine_for(
        "COURSE:Dan\nBPM:120\nSCOREMODE:2\n#START\n\
         #NEXTSONG First,,,first.ogg,1000,0\n1000,\n\
         #NEXTSONG Second,,,second.ogg,2000,0\n1000,\n#END\n",
        GameSettings::default(),
    );
    let notes = &engine.course().notes;
    assert_eq!(
        engine.judge_score(Judge::Perfect, &notes[0], 0, false),
        1000
    );
    assert_eq!(
        engine.judge_score(Judge::Perfect, &notes[1], 0, false),
        2000
    );
}

#[test]
fn dan_result_counters_keep_per_song_data_after_event_drains() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\nEXAM1:g,70,80\n\
         #NEXTSONG First,Artist,,first.ogg,350,80,9,2,true\n1111,\n\
         #NEXTSONG Second,Artist,,second.ogg,350,80,10,4,false\n2222,\n#END\n",
        GameSettings::default(),
    );
    let notes = engine.course().notes.clone();
    let mut drained = Vec::new();
    for note in notes {
        let don = matches!(
            note.kind,
            NoteType::Don | NoteType::DonBig | NoteType::DonHand
        );
        assert_eq!(engine.tap(note.time_ms, don), Some(Judge::Perfect));
        engine.drain_judge_events(&mut drained);
        assert!(!drained.is_empty());
    }

    let songs = engine.result().dan_song_results;
    assert_eq!(songs.len(), 2);
    assert_eq!(songs[0].title, "First");
    assert_eq!(songs[1].title, "Second");
    for song in songs {
        assert_eq!(song.perfect, 4);
        assert_eq!(song.good, 0);
        assert_eq!(song.bad, 0);
        assert_eq!(song.max_combo, 4);
        assert!(song.score > 0);
    }
}

#[test]
fn dan_individual_exams_use_only_their_medley_segment() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,Artist,,first.ogg,350,80,9,2,true\n\
         EXAM1:jp,4,8\n1111,\n\
         #NEXTSONG Second,Artist,,second.ogg,350,80,10,4,false\n\
         EXAM1:jp,4,8\n2222,\n#END\n",
        GameSettings::default(),
    );
    let (first_start, first_end) = {
        let first = &engine.course().dan_songs[0];
        (first.start_time_ms, first.end_time_ms)
    };
    let first_notes: Vec<_> = engine
        .course()
        .notes
        .iter()
        .filter(|note| note.time_ms >= first_start && note.time_ms < first_end)
        .map(|note| note.time_ms)
        .collect();
    assert_eq!(first_notes.len(), 4);
    for time_ms in first_notes {
        assert_eq!(engine.tap(time_ms, true), Some(Judge::Perfect));
        engine.dan_judge_tick();
    }
    let end_ms = engine.course().chart_end_time_ms + 1_000.0;
    engine.update(end_ms);
    let exams = engine.result().dan_exam_results;
    assert_eq!(exams.len(), 2);
    assert_eq!(exams[0].value, 4.0);
    assert_eq!(exams[1].value, 0.0);
    assert_eq!(exams[0].status, DanExamStatus::Success);
    assert_eq!(exams[1].status, DanExamStatus::Failure);
}

#[test]
fn dan_mine_exam_counts_hit_mines() {
    let mut engine = engine_for(
        "COURSE:Dan\nBPM:120\n#START\n#NEXTSONG First,Artist,,first.ogg,350,80,9,2,true\nEXAM1:jm,1,1\nC,\n#END\n",
        GameSettings::default(),
    );
    let mine_ms = engine.course().notes[0].time_ms;
    assert_eq!(engine.tap(mine_ms, true), Some(Judge::Bad));
    assert_eq!(engine.result().dan_exam_results[0].value, 1.0);
}

#[test]
fn kadon_pair_uses_opposite_sides_and_first_hit_timing() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\nG,\n#END\n",
        GameSettings::default(),
    );
    let note_id = engine.active_notes()[0].id;

    assert_eq!(engine.tap(30.0, true), None);
    assert!(engine.is_waiting_for_multi_hit(note_id));
    assert_eq!(engine.result().perfect, 0);
    assert_eq!(engine.tap(79.0, false), Some(Judge::Good));
    assert!(!engine.is_waiting_for_multi_hit(note_id));
    assert_eq!(engine.result().good, 1);
    let mut events = Vec::new();
    engine.drain_judge_events(&mut events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, NoteType::Kadon);
    assert_eq!(events[0].time_ms, 30.0);
}

#[test]
fn accepted_adlib_input_emits_a_sound_event_without_a_judgement() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\nF,\n#END\n",
        GameSettings::default(),
    );
    assert_eq!(engine.tap(0.0, true), None);
    let mut events = Vec::new();
    engine.drain_judge_events(&mut events);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, NoteType::Adlib);
    assert_eq!(events[0].time_ms, 0.0);
}

#[test]
fn kadon_same_side_hit_does_not_complete_and_wait_timeout_allows_miss() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\nG,\n#END\n",
        GameSettings::default(),
    );
    let note_id = engine.active_notes()[0].id;
    assert_eq!(engine.tap(0.0, true), None);
    assert_eq!(engine.tap(20.0, true), None);
    assert!(engine.is_waiting_for_multi_hit(note_id));
    assert_eq!(engine.result().perfect, 0);

    engine.update(50.0);
    assert!(!engine.is_waiting_for_multi_hit(note_id));
    assert_eq!(engine.state_of(0), NoteState::Pending);
    engine.update(109.0);
    assert_eq!(engine.result().bad, 1);
}

#[test]
fn kadon_pair_timeout_boundary_is_exclusive() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\nG,\n#END\n",
        GameSettings::default(),
    );
    let note_id = engine.active_notes()[0].id;
    assert_eq!(engine.tap(0.0, true), None);
    // Exactly 50ms times out the first press; this input starts a new wait.
    assert_eq!(engine.tap(50.0, false), None);
    assert!(engine.is_waiting_for_multi_hit(note_id));
    assert_eq!(engine.result().good, 0);
    assert_eq!(engine.tap(99.0, true), Some(Judge::Good));
    assert!(!engine.is_waiting_for_multi_hit(note_id));
    assert_eq!(engine.result().good, 1);
}

#[test]
fn wrong_side_is_a_miss_and_breaks_combo() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\n22,\n#END\n",
        GameSettings::default(),
    );
    assert_eq!(engine.tap(0.0, true), None); // kat note, don hit → no chip match
    let judge = engine.tap(2000.0 + 900.0, true); // past bad window → auto miss first
    assert_eq!(judge, None);
    let result = engine.result();
    assert_eq!(result.bad, 2);
    assert!(!result.cleared);
}

#[test]
fn balloon_pops_after_required_hits() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\nBALLOON:4\n#START\n7,\n#END\n",
        GameSettings::default(),
    );
    for k in 0..4 {
        engine.tap(k as f64 * 100.0, true);
    }
    assert_eq!(engine.balloon_pop_count(), 1);
    let result = engine.result();
    assert_eq!(result.roll_hits, 4);
}

#[test]
fn balloon_ignores_blue_hits_in_taiko_mode_like_open_taiko() {
    // NotesManager.IsAcceptRed admits generic balloons unconditionally,
    // while IsAcceptBlue admits them only for Konga; blue inputs are
    // no-ops against a balloon in Taiko mode.
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n7,\n#END\n",
        GameSettings::default(),
    );
    engine.tap(100.0, false);
    assert_eq!(engine.balloon_pop_count(), 0);
    assert_eq!(engine.result().roll_hits, 0);
    engine.tap(200.0, true);
    engine.tap(300.0, true);
    assert_eq!(engine.balloon_pop_count(), 1);
    assert_eq!(engine.result().roll_hits, 2);
}

#[test]
fn autoplay_judges_everything_perfect_and_rolls() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n1157,\n#END\n",
        GameSettings {
            auto_play: true,
            ..Default::default()
        },
    );
    for t in (0..=2_500).step_by(16) {
        engine.update(t as f64);
    }
    let result = engine.result();
    assert_eq!(result.bad, 0);
    assert!(result.roll_hits > 0);
    assert_eq!(result.max_combo, 2);
}

#[test]
fn training_auto_resume_inside_roll_keeps_future_hits_without_catch_up() {
    let chart = "BPM:120\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
    let mut resumed = engine_for(chart, GameSettings::default());
    resumed.training_seek(1000.0, true, 0);
    resumed.update(1001.0);
    assert_eq!(
        resumed.result().roll_hits,
        1,
        "an unfinished roll must survive resume"
    );
    assert_eq!(resumed.result().bad, 0);
    let mut live = engine_for(chart, GameSettings::default());
    live.update(1000.0);
    live.training_live_options(true, None);
    live.update(1001.0);
    assert_eq!(
        live.result().roll_hits,
        1,
        "turning auto on must not replay earlier roll hits"
    );
    live.update(1071.0);
    assert_eq!(live.result().roll_hits, 2);
    resumed.update(4001.0);
    assert_eq!(resumed.result().perfect, 1);
    assert_eq!(resumed.result().bad, 0);
}

#[test]
fn training_auto_finishes_remaining_balloon_without_a_past_hit_burst() {
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\nBALLOON:8\n#START\n7000,\n0008,\n1000,\n#END\n",
        GameSettings::default(),
    );
    engine.training_seek(1000.0, true, 0);
    engine.update(1001.0);
    assert_eq!(engine.result().roll_hits, 1);
    assert_eq!(engine.balloon_pop_count(), 0);
    engine.update(3499.0);
    assert_eq!(engine.result().roll_hits, 8);
    assert_eq!(engine.balloon_pop_count(), 1);
}

#[test]
fn autoplay_regular_roll_budget_matches_reference_frame_cadence() {
    assert_eq!(autoplay_regular_roll_budget(1_108.491, 15), 17);
    assert_eq!(autoplay_regular_roll_budget(825.472, 15), 13);
    assert_eq!(autoplay_regular_roll_budget(259.434, 15), 4);
    assert_eq!(autoplay_regular_roll_budget(1_138.889, 15), 18);
    assert_eq!(
        autoplay_regular_roll_budget(805.556, 15) + autoplay_regular_roll_budget(1_138.889, 15),
        31
    );
}

#[test]
fn autoplay_regular_roll_budget_follows_configured_rolls_per_sec() {
    // floor(duration * rate / 1000) + 1; 1000/20 = 50 ms is exact in f64.
    assert_eq!(autoplay_regular_roll_budget(1_000.0, 20), 21);
    assert_eq!(autoplay_regular_roll_budget(1_138.889, 20), 23);
    assert_eq!(autoplay_regular_roll_budget(0.0, 20), 1);
}

#[test]
fn autoplay_roll_hits_follow_configured_rolls_per_sec() {
    // Roll from 0 ms to 3230.77 ms (BPM 130: one beat is 461.54 ms, and the
    // end is slot 3 of measure 2). Expected floor(3230.77 * rate / 1000) + 1,
    // with the duration kept off the 1000/rate grid so the check does not
    // depend on whether a sample lands exactly on the roll end.
    const CHART: &str = "BPM:130\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
    for (rolls_per_sec, expected) in [(None, 49), (Some(15), 49), (Some(20), 65)] {
        let mut engine = engine_for(
            CHART,
            GameSettings {
                auto_play: true,
                rolls_per_sec,
                ..Default::default()
            },
        );
        let mut t = 0.0;
        while t <= 4_000.0 {
            engine.update(t);
            t += 16.0;
        }
        engine.update(4_000.0);
        assert_eq!(
            engine.result().roll_hits,
            expected,
            "rolls_per_sec={rolls_per_sec:?}"
        );
    }
}

#[test]
fn autoplay_roll_end_sample_is_hit_just_before_the_end() {
    // BPM 120: the roll runs 0..3500 ms, so the 20/s sample grid lands on the end.
    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
    let mut engine = engine_for(
        CHART,
        GameSettings {
            auto_play: true,
            rolls_per_sec: Some(20),
            ..Default::default()
        },
    );
    let mut t = 0.0;
    while t <= 4_000.0 {
        engine.update(t);
        t += 16.0;
    }
    engine.update(4_000.0);
    assert_eq!(
        engine.result().roll_hits,
        71,
        "the sample at the roll end counts"
    );
    let mut events = Vec::new();
    engine.drain_judge_events(&mut events);
    let roll_times: Vec<f64> = events
        .iter()
        .filter(|e| e.roll)
        .map(|e| e.time_ms)
        .collect();
    assert_eq!(roll_times.len(), 71);
    assert_eq!(roll_times[69], 3_450.0);
    assert_eq!(
        roll_times[70],
        3_500.0_f64.next_down(),
        "the end sample is clamped before the end"
    );
}

#[test]
fn judge_windows_are_real_time_at_every_practice_rate() {
    // Taps `d` real ms after the note (boundaries 25 / 75 / 108 ms, the default
    // windows of this chart). Practice runs chart time at `rate` x real
    // time, so the tap is at chart time `d * rate`; the judgement must depend on `d`.
    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n";
    let cases = [
        (0.0, Some(Judge::Perfect)),
        (25.0, Some(Judge::Perfect)),
        (25.5, Some(Judge::Good)),
        (75.0, Some(Judge::Good)),
        (75.5, Some(Judge::Bad)),
        (108.0, Some(Judge::Bad)),
        (108.5, None),
    ];
    for practice_rate in [None, Some(0.5), Some(1.0), Some(2.0)] {
        let rate = practice_rate.unwrap_or(1.0);
        for (real_offset, expected) in cases {
            let mut engine = engine_for(
                CHART,
                GameSettings {
                    practice_rate,
                    ..Default::default()
                },
            );
            assert_eq!(
                engine.tap(real_offset * rate, true),
                expected,
                "practice_rate={practice_rate:?} real offset={real_offset}"
            );
        }
    }
}

#[test]
fn practice_big_note_wait_is_real_time() {
    // OpenTaiko's IsAcceptMultiHit uses GameDurationToTjaDuration(BigNoteWaitTime),
    // so the 50 real ms wait is exclusive at every rate.
    const KADON: &str = "BPM:120\nCOURSE:Oni\n#START\nG,\n#END\n";
    for practice_rate in [None, Some(0.5), Some(1.0), Some(2.0)] {
        let rate = practice_rate.unwrap_or(1.0);
        for (real_gap, paired) in [(49.5, true), (50.0, false)] {
            let mut engine = engine_for(
                KADON,
                GameSettings {
                    practice_rate,
                    ..Default::default()
                },
            );
            let note_id = engine.active_notes()[0].id;
            assert_eq!(engine.tap(0.0, true), None);
            let second = engine.tap(real_gap * rate, false);
            assert_eq!(
                second.is_some(),
                paired,
                "practice_rate={practice_rate:?} gap={real_gap}"
            );
            assert_eq!(
                engine.is_waiting_for_multi_hit(note_id),
                !paired,
                "practice_rate={practice_rate:?} gap={real_gap}"
            );
        }
    }
}

#[test]
fn balloon_head_window_is_real_time_and_truncated_like_open_taiko() {
    // OpenTaiko: a balloon takes hits from its head minus `(int)GameDurationToTjaDuration(17)`
    // (CStagePlayScreenCommon.cs:1148-1149). A tap `e` real ms before the head is at chart
    // time `head - e * rate`. Practice head = trunc(17 * rate) chart ms: 8 at 0.5x (16 real ms
    // after truncation), 17 at 1x, 34 at 2x.
    const CHART: &str = "BPM:120\nCOURSE:Oni\nBALLOON:8\n#START\n0070,\n0008,\n#END\n";
    let cases = [
        (None, 17.0, true),
        (None, 18.0, false),
        (Some(0.5), 16.0, true),
        (Some(0.5), 16.5, false),
        (Some(1.0), 17.0, true),
        (Some(1.0), 18.0, false),
        (Some(2.0), 17.0, true),
        (Some(2.0), 17.5, false),
    ];
    for (practice_rate, early_real, accepted) in cases {
        let rate = practice_rate.unwrap_or(1.0);
        let mut engine = engine_for(
            CHART,
            GameSettings {
                practice_rate,
                ..Default::default()
            },
        );
        engine.tap(1_000.0 - early_real * rate, true);
        assert_eq!(
            engine.result().roll_hits > 0,
            accepted,
            "practice_rate={practice_rate:?} early real={early_real}"
        );
    }
}

#[test]
fn practice_autoplay_rolls_and_balloons_keep_real_time_cadence() {
    // The practice chart keeps its authored times (chart ms = real ms x rate). The
    // normal chart is the same music compressed to real time, i.e. BPM x rate. At the
    // same real time both must make the same autoplay hits.
    const ROLL: &str = "BPM:120\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
    const BALLOON: &str = "BPM:120\nCOURSE:Oni\nBALLOON:8\n#START\n7000,\n0008,\n1000,\n#END\n";
    for (chart, rolls_per_sec, balloon_hits_per_sec) in
        [(ROLL, Some(20), None), (BALLOON, None, Some(5))]
    {
        for rate in [0.5, 2.0] {
            let compressed = chart.replace("BPM:120", &format!("BPM:{}", 120.0 * rate));
            let mut practice = engine_for(
                chart,
                GameSettings {
                    auto_play: true,
                    practice_rate: Some(rate),
                    rolls_per_sec,
                    balloon_hits_per_sec,
                    ..Default::default()
                },
            );
            let mut normal = engine_for(
                &compressed,
                GameSettings {
                    auto_play: true,
                    rolls_per_sec,
                    balloon_hits_per_sec,
                    ..Default::default()
                },
            );
            let mut real = 0.0;
            while real <= 4_000.0 {
                practice.update(real * rate);
                normal.update(real);
                assert_eq!(
                    practice.result().roll_hits,
                    normal.result().roll_hits,
                    "rate={rate} real={real} chart={chart:?}"
                );
                real += 16.0;
            }
            assert!(normal.result().roll_hits > 0);
        }
    }
}

#[test]
fn uncapped_autoplay_roll_hits_at_the_engine_rate() {
    const CHART: &str = "BPM:130\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
    let mut engine = engine_for(
        CHART,
        GameSettings {
            auto_play: true,
            rolls_per_sec: Some(-1),
            ..Default::default()
        },
    );
    let mut t = 0.0;
    while t <= 4_000.0 {
        engine.update(t);
        t += 16.0;
    }
    engine.update(4_000.0);
    // Roll 0..3230.77 ms at the engine's fixed 1000/s: floor(3230.77) + 1 samples.
    assert_eq!(engine.result().roll_hits, 3_231);
}

#[test]
fn zero_rolls_per_sec_makes_no_autoplay_roll_hit_and_ends_at_the_roll_end() {
    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
    let mut engine = engine_for(
        CHART,
        GameSettings {
            auto_play: true,
            rolls_per_sec: Some(0),
            ..Default::default()
        },
    );
    let mut t = 0.0;
    while t <= 3_400.0 {
        engine.update(t);
        t += 16.0;
    }
    assert_eq!(engine.result().roll_hits, 0);
    assert!(
        engine.active_roll(3_000.0).is_some(),
        "the roll stays open until its end"
    );
    engine.update(3_600.0);
    assert_eq!(engine.result().roll_hits, 0);
    assert!(
        engine.active_roll(3_000.0).is_none(),
        "the roll is finished at its end"
    );
}

#[test]
fn manual_roll_window_uses_whole_milliseconds_and_an_exclusive_end() {
    // BPM 130: the roll starts at 461.54 ms (slot 1 of measure 1) and ends at 3230.77 ms.
    const CHART: &str = "BPM:130\nCOURSE:Oni\n#START\n0500,\n0008,\n#END\n";
    // OpenTaiko compares (long)t: a tap at 461.2 ms is inside the roll starting at 461.54.
    let mut inside_start = engine_for(CHART, GameSettings::default());
    inside_start.tap(461.2, true);
    assert_eq!(inside_start.result().roll_hits, 1);
    let mut before_start = engine_for(CHART, GameSettings::default());
    before_start.tap(460.9, true);
    assert_eq!(before_start.result().roll_hits, 0);
    // The whole-ms end is 3230, which is exclusive.
    let mut at_end = engine_for(CHART, GameSettings::default());
    at_end.tap(461.2, true);
    at_end.tap(3_230.5, true);
    assert_eq!(
        at_end.result().roll_hits,
        1,
        "a tap at 3230.5 ms is past the roll"
    );
    let mut before_end = engine_for(CHART, GameSettings::default());
    before_end.tap(461.2, true);
    before_end.tap(3_229.9, true);
    assert_eq!(before_end.result().roll_hits, 2);
}

#[test]
fn balloon_schedule_is_uniform_when_the_balloon_is_slow() {
    // 2000 ms for 20 hits is 100 ms apart, slower than 1000/30 ms, so the remaining-time term decides.
    let times = autoplay_balloon_schedule(0.0, 2_000.0, 20, 1_000.0 / 30.0);
    assert_eq!(times.len(), 20);
    for (k, time) in times.iter().enumerate() {
        assert!((time - 100.0 * k as f64).abs() < 1e-9, "hit {k} at {time}");
    }
}

#[test]
fn balloon_schedule_follows_the_rate_when_the_balloon_is_fast() {
    // 520 ms for 20 hits: the rate spacing 1000/30 ms applies, and only 16 hits fit before the end.
    let spacing = 1_000.0 / 30.0;
    let times = autoplay_balloon_schedule(0.0, 520.0, 20, spacing);
    assert_eq!(times.len(), 16);
    for pair in times.windows(2) {
        assert!((pair[1] - pair[0] - spacing).abs() < 1e-9);
    }
    assert!(*times.last().unwrap() <= 520.0);
}

#[test]
fn balloon_schedule_steps_through_the_opentaiko_formula() {
    // end 100, 4 hits, spacing 30. Hand evaluation of max(30, (100 - T) / R) at each firing:
    // hit 2 (R=2, last 30): max(60, 53.3) = 60; hit 3 (R=1, last 60): max(90, 80) = 90.
    let times = autoplay_balloon_schedule(0.0, 100.0, 4, 30.0);
    assert_eq!(times.len(), 4);
    for (time, expected) in times.iter().zip([0.0, 30.0, 60.0, 90.0]) {
        assert!((time - expected).abs() < 1e-9, "{times:?}");
    }
    // end 100, 4 hits, spacing 10: the remaining-time term is larger each time, giving 25 apart.
    let times = autoplay_balloon_schedule(0.0, 100.0, 4, 10.0);
    for (time, expected) in times.iter().zip([0.0, 25.0, 50.0, 75.0]) {
        assert!((time - expected).abs() < 1e-9, "{times:?}");
    }
}

#[test]
fn fast_autoplay_balloon_runs_out_of_time_as_opentaiko_does() {
    // BPM 290: the one-measure balloon ends at 620.69 ms. At 30/s the 20th hit would fall at 633 ms,
    // so 19 hits fit and the balloon is not popped. A uniform 31 ms model would pop it.
    const CHART: &str = "BPM:290\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n#END\n";
    let mut engine = engine_for(
        CHART,
        GameSettings {
            auto_play: true,
            ..Default::default()
        },
    );
    let mut t = 0.0;
    while t <= 1_000.0 {
        engine.update(t);
        t += 16.0;
    }
    engine.update(1_000.0);
    assert_eq!(engine.result().roll_hits, 19);
    assert_eq!(engine.balloon_pop_count(), 0);
}

#[test]
fn balloon_hits_per_sec_zero_makes_no_autoplay_hit_and_uncapped_is_uniform() {
    const CHART: &str = "BPM:120\nCOURSE:Oni\nBALLOON:20\n#START\n7000,\n0008,\n1000,\n#END\n";
    let run = |balloon_hits_per_sec: Option<i32>| {
        let mut engine = engine_for(
            CHART,
            GameSettings {
                auto_play: true,
                balloon_hits_per_sec,
                ..Default::default()
            },
        );
        let mut t = 0.0;
        while t <= 4_000.0 {
            engine.update(t);
            t += 16.0;
        }
        engine.update(4_000.0);
        (engine.result().roll_hits, engine.balloon_pop_count())
    };
    assert_eq!(run(Some(0)), (0, 0), "no autoplay balloon hit");
    // 3500 ms for 20 hits is 175 ms apart, slower than any rate, so the uncapped limit stays uniform.
    assert_eq!(run(Some(-1)), (20, 1));
    assert_eq!(run(None), run(Some(30)), "the default is OpenTaiko's 30/s");
    assert_eq!(run(None), (20, 1));
}

#[test]
fn balloon_hits_per_sec_defaults_to_opentaiko_and_accepts_its_range() {
    assert_eq!(resolve_balloon_hits_per_sec(None), 30);
    assert_eq!(resolve_balloon_hits_per_sec(Some(-1)), -1);
    assert_eq!(resolve_balloon_hits_per_sec(Some(0)), 0);
    assert_eq!(resolve_balloon_hits_per_sec(Some(1000)), 1000);
}

#[test]
#[should_panic(expected = "BalloonHitsPerSec")]
fn balloon_hits_per_sec_below_uncapped_fails_at_the_source() {
    resolve_balloon_hits_per_sec(Some(-2));
}

#[test]
fn rolls_per_sec_defaults_to_opentaiko_and_accepts_its_range() {
    assert_eq!(resolve_rolls_per_sec(None), 15);
    assert_eq!(resolve_rolls_per_sec(Some(20)), 20);
    assert_eq!(resolve_rolls_per_sec(Some(1000)), 1000);
    assert_eq!(resolve_rolls_per_sec(Some(-1)), -1, "uncapped");
    assert_eq!(resolve_rolls_per_sec(Some(0)), 0, "no autoplay roll");
}

#[test]
#[should_panic(expected = "outside")]
fn rolls_per_sec_below_uncapped_fails_at_the_source() {
    resolve_rolls_per_sec(Some(-2));
}

#[test]
#[should_panic(expected = "outside")]
fn rolls_per_sec_above_option_range_fails_at_the_source() {
    resolve_rolls_per_sec(Some(1001));
}

#[test]
fn autoplay_roll_hit_time_keeps_hits_before_the_whole_ms_end() {
    // BitDecrement(end.nSoundTimems): the largest f64 below floor(end).
    assert_eq!(
        autoplay_roll_hit_time(3_500.0, 3_500.0),
        3_500.0_f64.next_down()
    );
    assert_eq!(
        autoplay_roll_hit_time(3_200.0, 3_500.0),
        3_200.0,
        "earlier samples are untouched"
    );
    // End 3230.9 has nSoundTimems 3230, so a sample at 3230.769 is clamped below 3230.
    assert_eq!(
        autoplay_roll_hit_time(3_230.769, 3_230.9),
        3_230.0_f64.next_down()
    );
}

#[test]
fn autoplay_regular_roll_budget_counts_the_end_sample_and_rate_zero_makes_none() {
    assert_eq!(
        autoplay_regular_roll_budget(1_000.0, 15),
        16,
        "the sample at the end counts"
    );
    assert_eq!(autoplay_regular_roll_budget(3_500.0, 20), 71);
    assert_eq!(autoplay_regular_roll_budget(3_500.0, 0), 0);
    assert_eq!(
        autoplay_regular_roll_budget(3_000.0, 1000),
        3_001,
        "uncapped uses the engine rate"
    );
}

/// Diagnostic, not a gate: prints the autoplay dan result for TJA_REIDAN_PATH.
#[test]
#[ignore = "diagnostic: set TJA_REIDAN_PATH to a dan .tja"]
fn reidan_autoplay_diagnostic() {
    let Ok(path) = std::env::var("TJA_REIDAN_PATH") else {
        return;
    };
    let bytes = std::fs::read(&path).unwrap();
    let text = crate::decode(&bytes);
    let song = crate::parse(&text, &path, &HashMap::new(), "ja").unwrap();
    let course = song
        .courses
        .into_iter()
        .find(|course| course.course.is_dan())
        .expect("dan course");
    eprintln!(
        "score_mode={} notes={}",
        course.score_mode,
        course.notes.len()
    );
    let end = course.notes.last().unwrap().time_ms + 2_000.0;
    // TJA_REIDAN_SCORE_FLAGS="combo,big,gogo,roll" (0/1 each) mirrors the app's score-* prefs.
    let scoring = std::env::var("TJA_REIDAN_SCORE_FLAGS").ok().map(|flags| {
        let f: Vec<bool> = flags.split(',').map(|v| v.trim() == "1").collect();
        super::ScoringRules {
            combo_bonus: f[0],
            big_bonus: f[1],
            gogo_bonus: f[2],
            legacy_roll: f[3],
        }
    });
    let mut engine = GameEngine::new(
        course,
        GameSettings {
            auto_play: true,
            scoring,
            ..Default::default()
        },
    );
    engine.start();
    // TJA_REIDAN_STEP_MS: update cadence (default 16 ms), to test frame-timing sensitivity.
    let step: f64 = std::env::var("TJA_REIDAN_STEP_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16.0);
    let mut t = 0.0;
    while t <= end && !engine.finished() {
        engine.update(t);
        t += step;
    }
    let r = engine.result();
    eprintln!(
        "RESULT score={} hits(perfect+good+bad+roll)={}+{}+{}+{} roll_hits={} max_combo={} songs={:?}",
        r.score, r.perfect, r.good, r.bad, r.roll_hits, r.roll_hits, r.max_combo,
        r.dan_song_results.iter().map(|s| s.score).collect::<Vec<_>>()
    );
    eprintln!(
        "DAN failed_segment={} overall={:?} song_reached={:?}",
        r.dan_failed_segment, r.dan_overall_status, r.dan_song_reached
    );
    for s in &r.dan_song_results {
        eprintln!(
            "SONG {} perfect={} good={} bad={} roll={} maxcombo={} score={}",
            s.title, s.perfect, s.good, s.bad, s.roll_hits, s.max_combo, s.score
        );
    }
    for e in &r.dan_exam_results {
        eprintln!(
            "EXAM song={} value={} status={:?} exam={:?}",
            e.song_index, e.value, e.status, e.exam
        );
    }
}

#[test]
fn supplied_initial_dan_autoplay_rolls_and_score_match_opentaiko_0707() {
    let Ok(root) = std::env::var("TJA_DAN_ARCHIVE_QA_ROOT") else {
        return;
    };
    let path = std::path::Path::new(&root).join("ニジイロ2022/0 Blue/1/初段.tja");
    let Ok(bytes) = std::fs::read(&path) else {
        return;
    };
    let text = crate::decode(&bytes);
    let song = crate::parse(&text, &path.to_string_lossy(), &HashMap::new(), "ja").unwrap();
    let course = song
        .courses
        .into_iter()
        .find(|course| course.course.is_dan())
        .expect("dan course");
    let end = course.notes.last().unwrap().time_ms + 2_000.0;
    let mut engine = GameEngine::new(
        course,
        GameSettings {
            auto_play: true,
            scoring: Some(super::ScoringRules {
                combo_bonus: false,
                big_bonus: false,
                gogo_bonus: false,
                legacy_roll: false,
            }),
            ..Default::default()
        },
    );
    engine.start();
    let mut t = 0.0;
    while t <= end && !engine.finished() {
        engine.update(t);
        t += 16.0;
    }
    let result = engine.result();
    assert_eq!(result.roll_hits, 176);
    assert_eq!(result.score, 3_005_090);
    assert_eq!(
        result
            .dan_song_results
            .iter()
            .map(|song| song.score)
            .collect::<Vec<_>>(),
        [1_000_100, 1_004_960, 1_000_030]
    );
}

#[test]
fn branch_choice_uses_accuracy_metrics() {
    // Common measure hit perfectly → accuracy 100 ≥ 100 → master branch.
    let mut engine = engine_for(
        "BPM:120\nCOURSE:Oni\n#START\n11,\n0,\n#BRANCHSTART p,50,100\n#N\n11,\n#E\n22,\n#BRANCHEND\n#END\n",
        GameSettings::default(),
    );
    // "11," is a 2-char measure: 1000ms per char at BPM 120.
    engine.tap(0.0, true);
    engine.tap(1000.0, true);
    engine.update(2500.0);
    assert_eq!(engine.current_branch(), 2);
}

#[test]
fn branch_decides_before_the_split_and_previews_the_current_route() {
    let chart="BPM:120\nCOURSE:Oni\n#START\n1,\n0,\n#BRANCHSTART p,50,90\n#N\n1,\n#E\n2,\n#M\n3,\n#BRANCHEND\n#END\n";
    for (hit, expected) in [(None, 0), (Some(60.0), 1), (Some(0.0), 2)] {
        let mut engine = engine_for(chart, GameSettings::default());
        let point = &engine.course.branch_points[0];
        assert_eq!((point.judge_time_ms, point.time_ms), (2000.0, 4000.0));
        assert!(engine
            .active_notes
            .iter()
            .any(|n| n.time_ms == 4000.0 && n.branch == 0));
        if let Some(t) = hit {
            engine.tap(t, true);
        }
        engine.update(1999.0);
        assert!(engine.branch_choices.is_empty());
        engine.update(2000.0);
        assert_eq!(engine.branch_choices, [expected]);
        assert!(engine
            .active_notes
            .iter()
            .any(|n| n.time_ms == 4000.0 && n.branch == expected));
        assert!(!engine
            .active_notes
            .iter()
            .any(|n| n.time_ms == 4000.0 && n.branch != expected));
    }
}

#[test]
fn roll_branch_waits_for_the_roll_end() {
    let mut engine=engine_for("BPM:120\nCOURSE:Oni\n#START\n5008,\n#BRANCHSTART r,1,2\n#N\n1,\n#E\n2,\n#M\n3,\n#BRANCHEND\n#END\n",GameSettings::default());
    assert_eq!(engine.course.branch_points[0].judge_time_ms, 1500.0);
    engine.tap(1000.0, true);
    engine.tap(1400.0, true);
    assert!(engine.branch_choices.is_empty());
    engine.update(1500.0);
    assert_eq!(engine.branch_choices, [2]);
}

#[test]
fn mada_saitama_2000_authored_branches_and_levelhold() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../difftest/fixtures/real_mada_saitama_2000.tja");
    let Ok(bytes) = std::fs::read(&fixture) else {
        eprintln!("skip: real chart fixture is not present");
        return;
    };
    let chart = crate::decode(&bytes);
    let song = parse_min(&chart);
    for course in song
        .courses
        .iter()
        .filter(|c| (0..=3).contains(&c.course.index))
    {
        for autoplay in [false, true] {
            let mut engine = GameEngine::new(
                course.clone(),
                GameSettings {
                    auto_play: autoplay,
                    ..Default::default()
                },
            );
            engine.start();
            let mut t = -3000.0;
            while t < course.chart_end_time_ms + 2000.0 {
                engine.update(t);
                t += 5.0;
            }
            assert_eq!(
                engine.branch_choices,
                if autoplay {
                    vec![0, 2, 2]
                } else {
                    vec![0, 0, 0]
                }
            );
            assert_eq!(engine.count_bad == 0, autoplay);
            assert!(course
                .branch_points
                .iter()
                .all(|p| p.judge_time_ms <= p.time_ms));
            let mut jumped = GameEngine::new(
                course.clone(),
                GameSettings {
                    auto_play: autoplay,
                    ..Default::default()
                },
            );
            jumped.start();
            jumped.update(course.chart_end_time_ms + 2000.0);
            assert_eq!(
                jumped.branch_choices, engine.branch_choices,
                "course {} large jump",
                course.course.index
            );
            assert_eq!(
                jumped.counters(),
                engine.counters(),
                "course {} large jump",
                course.course.index
            );
        }
    }
}
