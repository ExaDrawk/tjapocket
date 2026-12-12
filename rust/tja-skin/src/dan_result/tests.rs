use super::*;

/// The dan store, nameplate and commit slots are process-wide; the tests
/// that touch them run one at a time.
static DAN_STORE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn slot_best(chart: &str, slot: u8) -> Vec<i32> {
    dan_best(chart)
        .and_then(|best| {
            best.exams
                .iter()
                .find(|exam| exam.slot == slot)
                .map(|exam| exam.amounts.clone())
        })
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn dan_play(
    score: i64,
    perfect: i64,
    bad: i64,
    status: tja_core::DanExamStatus,
    roll: f64,
) -> PlayResultTja {
    PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        score,
        rank_ceiling: 1_000_000,
        perfect,
        good: 0,
        bad,
        roll_hits: roll as i64,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: perfect,
        gauge: 100.0,
        cleared: true,
        total_notes: perfect,
        branch: 0,
        full_combo: bad == 0,
        all_perfect: bad == 0 && perfect > 0,
        dan_song_results: Vec::new(),
        dan_exam_results: vec![
            DanExamResult {
                exam: tja_core::DanExam {
                    slot: 1,
                    individual: false,
                    kind: tja_core::DanExamType::Gauge,
                    red_value: 97,
                    gold_value: 100,
                    less: false,
                },
                song_index: 0,
                song_title: String::new(),
                value: 100.0,
                status,
            },
            DanExamResult {
                exam: tja_core::DanExam {
                    slot: 4,
                    individual: true,
                    kind: tja_core::DanExamType::Roll,
                    red_value: 29,
                    gold_value: 33,
                    less: false,
                },
                song_index: 0,
                song_title: String::new(),
                value: roll,
                status,
            },
        ],
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: Some(status),
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

#[test]
fn timeline_and_actions_follow_the_latest_module() {
    let layout: Value = serde_json::from_str(
        r#"{
        "verdict":{"tiles":{"per_row":4}},
        "tile":{"width":220,"range_y":63,"name_y":32,"value_y":94},
        "details":{"grid":{"x":36,"y":369,"gap":1}},
        "grade":{}
    }"#,
    )
    .unwrap();
    let animation: Value = serde_json::from_str(
        r#"{
        "verdict":{"tiles_at":950,"tile_step":110,"tile_ms":280,"stamp_delay":250,
                   "stamp_ms":260,"end_delay":300,"plate_ms":450,"ticket_at":200,
                   "ticket_ms":450,"best_at":750,"pop_ms":300,"overshoot":1.15,
                   "stamp_from_scale":1.9},
        "swap_ms":640,
        "grade":{"kanji_at":900,"kanji_step":700,"slam_ms":200,"scroll_delay":450,
                 "rise_ms":500,"unroll_ms":450,"hold_ms":2200,"fade_ms":450,
                 "jump_delay":100,"jump_ms":650,"title_delay":650,"title_ms":900}
    }"#,
    )
    .unwrap();
    let skin = ModernDanSkin {
        layout,
        animation,
        ..Default::default()
    };
    let done = skin.timeline_done_ms(3);
    assert!((done - (950.0 + 2.0 * 110.0 + 280.0 + 250.0 + 260.0 + 300.0)).abs() < 0.001);
    let mut ui = DanResultUi {
        view: 1,
        ..Default::default()
    };
    assert!(!skin.action(&mut ui, DanResultAction::Advance, 10.0, 3, "初段", true));
    assert!(ui.clock(10.0) >= done);
    assert!(!skin.action(&mut ui, DanResultAction::Advance, 10.0, 3, "初段", true));
    assert_eq!(ui.view, 2);
    assert!(!skin.action(&mut ui, DanResultAction::Advance, 10.0, 3, "初段", true));
    assert!(ui.grade_at_ms.is_some());
    let mut failed = DanResultUi {
        view: 2,
        ..Default::default()
    };
    assert!(skin.action(
        &mut failed,
        DanResultAction::Advance,
        done,
        3,
        "初段",
        false
    ));
    assert!(failed.finished);
    let mut ui = DanResultUi {
        view: 1,
        ..Default::default()
    };
    assert!(skin.action(&mut ui, DanResultAction::Back, 0.0, 3, "初段", false));
    assert!(ui.finished);
}

#[test]
fn dan_clear_value_and_grade_follow_cstage_result() {
    use tja_core::DanExamStatus;
    assert_eq!(dan_clear_value(DanExamStatus::Failure, 0, 0), 0);
    assert_eq!(dan_clear_value(DanExamStatus::Success, 3, 2), 1);
    assert_eq!(dan_clear_value(DanExamStatus::BetterSuccess, 3, 2), 2);
    assert_eq!(dan_clear_value(DanExamStatus::Success, 0, 2), 3);
    assert_eq!(dan_clear_value(DanExamStatus::BetterSuccess, 0, 2), 4);
    assert_eq!(dan_clear_value(DanExamStatus::Success, 0, 0), 5);
    assert_eq!(dan_clear_value(DanExamStatus::BetterSuccess, 0, 0), 6);
    assert_eq!(
        DanGrade::from_clear_value(1),
        Some(DanGrade {
            gold: false,
            tier: 0
        })
    );
    assert_eq!(
        DanGrade::from_clear_value(6),
        Some(DanGrade {
            gold: true,
            tier: 2
        })
    );
    assert_eq!(DanGrade::from_clear_value(0), None);
    // tUpdateDanTitle's "changed": new, or gold/clear upgraded.
    assert_eq!(grade_change(None, 1), 1);
    assert_eq!(grade_change(None, 0), 0);
    assert_eq!(
        grade_change(
            Some(DanGrade {
                gold: false,
                tier: 0
            }),
            1
        ),
        0
    );
    assert_eq!(
        grade_change(
            Some(DanGrade {
                gold: false,
                tier: 0
            }),
            2
        ),
        2
    );
    assert_eq!(
        grade_change(
            Some(DanGrade {
                gold: true,
                tier: 0
            }),
            5
        ),
        2
    );
    assert_eq!(
        grade_change(
            Some(DanGrade {
                gold: true,
                tier: 2
            }),
            6
        ),
        0
    );
    assert_eq!(
        grade_change(
            Some(DanGrade {
                gold: false,
                tier: 1
            }),
            3
        ),
        0
    );
}

#[test]
fn dan_speed_notice_and_record_gate_match_the_select_module() {
    use crate::play_options::PlayOptions;
    assert_eq!(dan_speed_notice(1.0), None);
    assert_eq!(
        dan_speed_notice(0.95),
        Some(DanSpeedNotice::NotRecordedNoGrade)
    );
    assert_eq!(dan_speed_notice(1.5), Some(DanSpeedNotice::NotRecorded));
    assert_eq!(
        DanSpeedNotice::NotRecordedNoGrade.string_key(),
        "DANSELECT_NO_GRADE"
    );
    assert_eq!(
        DanSpeedNotice::NotRecorded.string_key(),
        "DANSELECT_NOT_RECORDED"
    );
    assert!(dan_speed_keeps_record(1.0));
    assert!(!dan_speed_keeps_record(0.5));
    assert!(!dan_speed_keeps_record(2.0));

    let options = PlayOptions::new(false);
    assert!(dan_play_enters_save(false, &options, ""));
    assert!(!dan_play_enters_save(true, &options, ""), "auto play");
    // Another speed keeps no record, faster or slower.
    assert!(!dan_play_enters_save(
        false,
        &options,
        "user_playback_rate=1.5"
    ));
    assert!(!dan_play_enters_save(
        false,
        &options,
        "user_playback_rate=0.5"
    ));
    assert!(dan_play_enters_save(
        false,
        &options,
        "user_playback_rate=1.0"
    ));
    assert!(dan_play_enters_save(
        false,
        &options,
        " user_playback_rate = 1.0 "
    ));
    // The option row's speed is the fallback (1.0 is index 5).
    let mut fast = PlayOptions::new(false);
    fast.values[9] = 6;
    assert_eq!(dan_play_speed(&fast, ""), 1.1);
    assert!(!dan_play_enters_save(false, &fast, ""));
    // Training never records (its 1x override is not a real 1x play).
    assert!(!dan_play_enters_save(false, &options, "training_mode=1"));
    // A non-stock mod blocks the save too.
    let mut fun = PlayOptions::new(false);
    fun.values[11] = 1;
    assert!(!dan_play_enters_save(false, &fun, ""));
}

#[test]
fn dan_grade_is_separate_from_the_record_at_each_speed() {
    use crate::play_options::PlayOptions;
    let options = PlayOptions::new(false);
    // Slower than 1x: assisted — no record and no grade.
    assert!(!dan_play_enters_save(
        false,
        &options,
        "user_playback_rate=0.5"
    ));
    assert!(!dan_play_earns_grade(
        false,
        &options,
        "user_playback_rate=0.5"
    ));
    // 1x: both.
    assert!(dan_play_enters_save(
        false,
        &options,
        "user_playback_rate=1.0"
    ));
    assert!(dan_play_earns_grade(
        false,
        &options,
        "user_playback_rate=1.0"
    ));
    // Faster than 1x: no record, but the score multiplier is not lowered,
    // so the new/better dan still updates.
    assert!(!dan_play_enters_save(
        false,
        &options,
        "user_playback_rate=1.5"
    ));
    assert!(dan_play_earns_grade(
        false,
        &options,
        "user_playback_rate=1.5"
    ));
    // The option row's speed behaves the same (index 6 is 1.1x).
    let mut fast = PlayOptions::new(false);
    fast.values[9] = 6;
    assert!(!dan_play_enters_save(false, &fast, ""));
    assert!(dan_play_earns_grade(false, &fast, ""));
    // A score-lowering mod is an assisted clear even at 1x.
    let mut loose = PlayOptions::new(false);
    loose.values[4] = 1;
    assert!(dan_play_score_multiplier(&loose, "") < 1.0);
    assert!(!dan_play_earns_grade(false, &loose, ""));
    let mut merciful = PlayOptions::new(false);
    merciful.values[5] = 2;
    assert!(dan_play_score_multiplier(&merciful, "") < 1.0);
    assert!(!dan_play_earns_grade(false, &merciful, ""));
    // Auto never grades (CStageResult's `!bAutoPlay`).
    assert!(!dan_play_earns_grade(true, &options, ""));
}

#[test]
fn dan_best_merges_each_exam_and_keeps_the_best_play() {
    use tja_core::DanExamStatus;
    let _guard = DAN_STORE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tjaskin-dan-best-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("dan-best.tsv");
    let _ = std::fs::remove_file(&path);
    initialize_dan_best(Some(&path), r#"{"legacy\t5": 3}"#);
    // The legacy status becomes a saved record without a grade.
    assert!(dan_best("legacy\t5").is_some_and(|best| best.saved));

    let chart = "chart-a";
    let first = dan_play(300_000, 1500, 5, DanExamStatus::Success, 100.0);
    let commit = record_dan_best(chart, "初段", &first, true, true);
    assert_eq!(commit.previous, None);
    assert_eq!(commit.grade_change, 1, "a new dan gets the grade screen");
    assert_eq!(
        dan_grade("初段"),
        Some(DanGrade {
            gold: false,
            tier: 0
        }),
        "a red pass with bad notes is Clear"
    );
    assert_eq!(dan_best(chart).unwrap().score, 300_000);
    assert!(dan_best(chart).unwrap().saved);
    assert_eq!(slot_best(chart, 4), vec![100]);
    // The same play again changes nothing.
    let again = record_dan_best(chart, "初段", &first, true, true);
    assert_eq!(again.previous.unwrap().score, 300_000);
    assert_eq!(again.grade_change, 0);
    // No bad and no good notes is an all-perfect: the tier jumps to AP.
    let better = dan_play(350_000, 1500, 0, DanExamStatus::Success, 120.0);
    let commit = record_dan_best(chart, "初段", &better, true, true);
    assert_eq!(commit.grade_change, 2);
    assert_eq!(
        commit.grade,
        Some(DanGrade {
            gold: false,
            tier: 2
        })
    );
    // A gold all-perfect upgrades gold (and the tier).
    let gold = dan_play(360_000, 1500, 0, DanExamStatus::BetterSuccess, 130.0);
    let commit = record_dan_best(chart, "初段", &gold, true, true);
    assert_eq!(commit.grade_change, 2);
    assert_eq!(
        commit.grade,
        Some(DanGrade {
            gold: true,
            tier: 2
        })
    );
    let best = dan_best(chart).unwrap();
    assert_eq!(best.score, 360_000);
    assert_eq!(slot_best(chart, 4), vec![130], "More exams keep the max");
    // An unsaved, ungraded play never touches the record or the grade.
    let auto = dan_play(999_000, 1500, 0, DanExamStatus::BetterSuccess, 5.0);
    let commit = record_dan_best(chart, "初段", &auto, false, false);
    assert_eq!(commit.grade_change, 0);
    assert_eq!(dan_best(chart).unwrap().score, 360_000);
    // Persistence round-trips the record and the equipped dan.
    initialize_dan_best(Some(&path), "");
    let restored = dan_best(chart).expect("the record survives a reload");
    assert_eq!(restored.score, 360_000);
    let restored_slot = restored
        .exams
        .iter()
        .find(|exam| exam.slot == 4)
        .map(|exam| exam.amounts.clone())
        .unwrap_or_default();
    assert_eq!(restored_slot, vec![130]);
    assert_eq!(
        dan_grade("初段"),
        Some(DanGrade {
            gold: true,
            tier: 2
        })
    );
    assert_eq!(
        nameplate_dan(),
        Some((
            "初段".into(),
            DanGrade {
                gold: true,
                tier: 2
            }
        ))
    );
    // `tSetNameplateDan`: the in-process profile now shows the new dan.
    assert_eq!(
        crate::nameplate::current_player_dan(),
        ("初段".into(), 2, true)
    );
    // A faster-than-1x play keeps no record but still earns the grade and
    // the nameplate (CStageResult updates the grade outside RegisterPlay).
    let fast_chart = "chart-fast";
    let fast = dan_play(990_000, 1500, 0, DanExamStatus::Success, 150.0);
    let commit = record_dan_best(fast_chart, "二段", &fast, false, true);
    assert_eq!(commit.grade_change, 1);
    assert_eq!(
        commit.grade,
        Some(DanGrade {
            gold: false,
            tier: 2
        })
    );
    assert!(dan_best(fast_chart).is_none(), "no best record is written");
    assert_eq!(
        nameplate_dan(),
        Some((
            "二段".into(),
            DanGrade {
                gold: false,
                tier: 2
            }
        ))
    );
    // A slower song is an assisted clear: no record and no grade.
    let slow_chart = "chart-slow";
    let slow = dan_play(990_000, 1500, 0, DanExamStatus::BetterSuccess, 150.0);
    let commit = record_dan_best(slow_chart, "三段", &slow, false, false);
    assert_eq!(commit.grade_change, 0);
    assert_eq!(dan_grade("三段"), None);
    assert!(dan_best(slow_chart).is_none());
    // Both the grade-only dan and the record survive a reload.
    initialize_dan_best(Some(&path), "");
    assert_eq!(
        dan_grade("二段"),
        Some(DanGrade {
            gold: false,
            tier: 2
        })
    );
    assert_eq!(
        nameplate_dan(),
        Some((
            "二段".into(),
            DanGrade {
                gold: false,
                tier: 2
            }
        ))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn rainbow_glitter_takes_its_ranges_from_lib_rainbow() {
    let layout: Value = serde_json::from_str(
        r#"{"glitter":{"scale_min":0.6,"scale_range":0.4,"rot_range_deg":90}}"#,
    )
    .unwrap();
    let animation: Value = serde_json::from_str(
        r#"{"glitter":{"life_s":0.45,"life_range_s":0.4,"spin_deg_per_s":120}}"#,
    )
    .unwrap();
    for seed in [0.0, 0.3, 7.7, 42.0, 1_000.5] {
        let particle = super::glitter_particle(seed, &layout, &animation);
        assert!((0.45..=0.85).contains(&particle.life), "{}", particle.life);
        assert!((0.6..=1.0).contains(&particle.scale), "{}", particle.scale);
        assert!((0.0..90.0).contains(&particle.rot), "{}", particle.rot);
        assert!(
            (-120.0..=120.0).contains(&particle.spin),
            "{}",
            particle.spin
        );
    }
    // The values come from the files, not from literals in the code.
    let slow: Value = serde_json::from_str(
        r#"{"glitter":{"life_s":1.0,"life_range_s":0.0,"spin_deg_per_s":10}}"#,
    )
    .unwrap();
    let small: Value = serde_json::from_str(
        r#"{"glitter":{"scale_min":0.1,"scale_range":0.1,"rot_range_deg":5}}"#,
    )
    .unwrap();
    let particle = super::glitter_particle(3.0, &small, &slow);
    assert_eq!(particle.life, 1.0);
    assert!((0.1..=0.2).contains(&particle.scale));
    assert!((0.0..5.0).contains(&particle.rot));
    assert!((-10.0..=10.0).contains(&particle.spin));

    // And the loader reads them from Modules/Lib/Config/Rainbow.
    let dir = std::env::temp_dir().join(format!("tjaskin-rainbow-{}", std::process::id()));
    let config = dir.join("Modules/Lib/Config/Rainbow");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("layout.json"),
        r#"{"glitter":{"scale_min":0.6,"scale_range":0.4,"rot_range_deg":90}}"#,
    )
    .unwrap();
    std::fs::write(
        config.join("animation.json"),
        r#"{"glitter":{"life_s":0.45,"life_range_s":0.4,"spin_deg_per_s":120}}"#,
    )
    .unwrap();
    let (layout, animation) = super::rainbow_configs(&dir);
    assert_eq!(super::json_f64(&layout["glitter"], "scale_min", 0.0), 0.6);
    assert_eq!(
        super::json_f64(&layout["glitter"], "rot_range_deg", 0.0),
        90.0
    );
    assert_eq!(super::json_f64(&animation["glitter"], "life_s", 0.0), 0.45);
    assert_eq!(
        super::json_f64(&animation["glitter"], "spin_deg_per_s", 0.0),
        120.0
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn grade_light_uses_grade_glow_and_the_absolute_clock() {
    // drawBackground: since = clock - grade.glow, nothing before it.
    assert_eq!(super::grade_light_since(5_099.0, 5_100.0), None);
    assert_eq!(super::grade_light_since(5_100.0, 5_100.0), Some(0.0));
    assert_eq!(super::grade_light_since(5_650.0, 5_100.0), Some(550.0));
    // The fade is easeOut(since / glow_ms).
    assert!((super::ease_out(0.5) - 0.875).abs() < 1e-9);
    // The turn is clock * back_deg_per_ms, not since-based (negated for the
    // renderer's opposite rotation direction).
    assert!((super::grade_back_rotation(1_000.0, 0.004) + 4.0).abs() < 1e-6);
    assert!((super::grade_back_rotation(2_000.0, 0.004) + 8.0).abs() < 1e-6);
}

#[test]
fn stamp_shade_truncates_like_config_color() {
    // 255 * 0.45 = 114.75: Lua's (int) cast keeps 114, not 115.
    assert_eq!(super::shade_color(0xFF00_00FF, 0.45), 0xFF00_0072);
    assert_eq!(super::shade_color(0xFF00_00FF, 0.5), 0xFF00_007F);
    // The PC keeps the stamp's opaque alpha.
    assert_eq!(super::shade_color(0x8000_0000, 0.5), 0xFF00_0000);
    assert_eq!(
        super::stamp_shade(
            &serde_json::json!({"stamp_colors":{"list":[[255,0,0]],"shade":0.45}}),
            0
        ),
        0xFF72_0000
    );
}

#[test]
fn stamp_starts_after_the_last_tile() {
    // buildIntro: tiles[k] = tiles_at + (k - 1) * step; stamp = last + ms + delay.
    let animation: Value =
        serde_json::from_str(r#"{"tiles_at":950,"tile_step":110,"tile_ms":280,"stamp_delay":250}"#)
            .unwrap();
    assert_eq!(super::stamp_at_ms(&animation, 0), 1_480.0);
    assert_eq!(super::stamp_at_ms(&animation, 1), 1_480.0);
    assert_eq!(super::stamp_at_ms(&animation, 3), 1_700.0);
    assert_eq!(super::stamp_at_ms(&animation, 4), 1_810.0);
}

#[test]
fn dan_result_sounds_follow_opentaiko_results_dan_times() {
    // The values of OWM's results_dan/Config/animation.json (sounds and the timing they use).
    let animation = serde_json::json!({
        "verdict": {"best_at": 750, "tiles_at": 950, "tile_step": 110, "tile_ms": 280, "stamp_delay": 250},
        "grade": {"glow_at": 100, "kanji_at": 900, "kanji_step": 700, "slam_ms": 200,
            "scroll_delay": 450, "rise_ms": 500, "unroll_ms": 450, "hold_ms": 2200, "fade_ms": 450,
            "jump_delay": 100, "jump_ms": 650, "title_delay": 650, "title_ms": 900},
        "sounds": {
            "best": {"file": "Sounds/jingle_high.ogg", "volume": 75},
            "rank": {"file": "Sounds/RankIn.ogg", "volume": 100},
            "flash": {"file": "Sounds/Grade/flash.ogg", "volume": 90},
            "dong": {"file": "Sounds/Grade/dong.ogg", "volume": 100},
            "title": {"file": "Sounds/Grade/jingle.ogg", "volume": 80}
        },
        "fanfares": {"red": ["common", "uncommon", "epic"], "gold": ["uncommon", "rare", "legendary"], "volume": 100}
    });
    let skin = ModernDanSkin {
        animation,
        ..Default::default()
    };
    // Two exams, a two-kanji title, a new best, grade started at 10 000 ms, red uncommon style.
    let slots = skin.dan_result_sound_slots(Some(10_000.0), 2, "一段", true, (false, 1));
    let times: Vec<Option<(f64, DanResultSound)>> = slots.to_vec();
    let expected: Vec<Option<(f64, DanResultSound)>> = vec![
        Some((750.0, DanResultSound::Best)),
        Some((950.0 + 110.0 + 280.0 + 250.0, DanResultSound::Rank)),
        Some((10_100.0, DanResultSound::Flash)),
        Some((11_100.0, DanResultSound::Dong)),
        Some((11_800.0, DanResultSound::Dong)),
        None,
        None,
        Some((
            12_250.0,
            DanResultSound::Fanfare {
                gold: false,
                tier: 1,
            },
        )),
        // jump = kanji(11 600) + 200 + 450 + 500 + 450 + 2200 + 450 + 100; landed + 650 + title_delay 650.
        Some((11_600.0 + 4_350.0 + 650.0 + 650.0, DanResultSound::Title)),
    ];
    assert_eq!(times.len(), expected.len());
    for (index, (got, want)) in times.iter().zip(expected.iter()).enumerate() {
        match (got, want) {
            (None, None) => {}
            (Some((a, x)), Some((b, y))) => {
                assert_eq!(x, y, "slot {index}");
                assert!((a - b).abs() < 1e-9, "slot {index}: {a} != {b}");
            }
            _ => panic!("slot {index}: {got:?} != {want:?}"),
        }
    }
    // The files are the module's: the fanfare by style and tier, with the animation's volumes.
    assert_eq!(
        skin.dan_result_sound_file(DanResultSound::Fanfare {
            gold: true,
            tier: 2
        }),
        Some((
            "Modules/ROActivities/results_dan/Sounds/Grade/fanfare_legendary.ogg".to_string(),
            100.0
        )),
    );
    assert_eq!(
        skin.dan_result_sound_file(DanResultSound::Best),
        Some((
            "Modules/ROActivities/results_dan/Sounds/jingle_high.ogg".to_string(),
            75.0
        )),
    );
    // A score that is not a new best plays no best jingle.
    let no_best = skin.dan_result_sound_slots(None, 2, "一段", false, (false, 0));
    assert!(no_best[0].is_none() && no_best[2].is_none() && no_best[1].is_some());
}

#[test]
fn rank_stamp_fades_in_on_the_stamp_progress() {
    let cells = vec![0xFFFF_FFFFu32];
    let skin = ModernDanSkin {
        rank: Some(Texture::from_argb(1, 1, cells)),
        ..Default::default()
    };
    let result = dan_play(0, 1, 0, DanExamStatus::Success, 1.0);
    let mut pixels = vec![0u32; 16];
    skin.draw_rank(
        &mut Frame::new(&mut pixels, 4, 4),
        1.0,
        2.0,
        2.0,
        1.0,
        0.0,
        Some(DanExamStatus::Success),
        &result,
    );
    assert_eq!(pixels[2 * 4 + 2], 0, "op*clamp01(0) draws nothing");
    let mut pixels = vec![0u32; 16];
    skin.draw_rank(
        &mut Frame::new(&mut pixels, 4, 4),
        1.0,
        2.0,
        2.0,
        1.0,
        0.5,
        Some(DanExamStatus::Success),
        &result,
    );
    let alpha = pixels[2 * 4 + 2] >> 24;
    assert!((120..=136).contains(&alpha), "halfway opacity, got {alpha}");
}

#[test]
fn failed_dan_letters_take_the_plain_stamp() {
    // Seven 1x1 cells, each tagged by its index in the red channel.
    let cells: Vec<u32> = (0..7u32)
        .map(|cell| 0xFF00_0000 | ((cell + 1) << 16))
        .collect();
    let skin = ModernDanSkin {
        rank: Some(Texture::from_argb(7, 1, cells)),
        ..Default::default()
    };
    let draw = |status: Option<DanExamStatus>, all_perfect: bool, full_combo: bool| {
        let mut result = dan_play(0, 1, 0, DanExamStatus::Success, 1.0);
        result.all_perfect = all_perfect;
        result.full_combo = full_combo;
        let mut pixels = vec![0u32; 16];
        let mut frame = Frame::new(&mut pixels, 4, 4);
        skin.draw_rank(&mut frame, 1.0, 2.0, 2.0, 1.0, 1.0, status, &result);
        frame.pixels[2 * 4 + 2]
    };
    // Results_dan: DanResult > 0 and 2*combo + DanResult, else cell 0.
    assert_eq!(draw(None, true, true), 0xFF00_0000 | (1 << 16));
    assert_eq!(
        draw(Some(DanExamStatus::Success), false, true),
        0xFF00_0000 | (4 << 16)
    );
    assert_eq!(
        draw(Some(DanExamStatus::BetterSuccess), true, true),
        0xFF00_0000 | (7 << 16)
    );
    assert_eq!(
        draw(Some(DanExamStatus::Success), true, false),
        0xFF00_0000 | (6 << 16)
    );
}

#[test]
fn grade_advance_leaves_once_the_character_has_landed() {
    let layout: Value = serde_json::from_str(
        r#"{
        "verdict":{"tiles":{"per_row":4}},
        "tile":{"width":220,"range_y":63},
        "details":{"grid":{"x":36,"y":369}},
        "grade":{}
    }"#,
    )
    .unwrap();
    let animation: Value = serde_json::from_str(
        r#"{
        "verdict":{"tiles_at":950,"tile_step":110,"tile_ms":280,"stamp_delay":250,
                   "stamp_ms":260,"end_delay":300},
        "swap_ms":640,
        "grade":{"kanji_at":900,"kanji_step":700,"slam_ms":200,"scroll_delay":450,
                 "rise_ms":500,"unroll_ms":450,"hold_ms":2200,"fade_ms":450,
                 "jump_delay":100,"jump_ms":650,"title_delay":650,"title_ms":900}
    }"#,
    )
    .unwrap();
    let skin = ModernDanSkin {
        layout,
        animation,
        ..Default::default()
    };
    let grade_at = 5_000.0;
    let jump = skin.grade_jump_ms(grade_at, "初段");
    let done = skin.grade_done_ms(grade_at, "初段");
    assert!(jump < done);
    // Before the character jumps, a decide is skip() → jumpNow(): the grade
    // goes on to the jump at once and the screen stays.
    let mut ui = DanResultUi {
        view: 2,
        grade_at_ms: Some(grade_at),
        ..Default::default()
    };
    assert!(!skin.action(
        &mut ui,
        DanResultAction::Advance,
        grade_at + 10.0,
        3,
        "初段",
        false
    ));
    assert_eq!(ui.grade_skip_ms, Some(grade_at + 10.0));
    assert!(!ui.finished);
    // jumpNow moves jump/landed/title/done to the skip's clock.
    assert_eq!(skin.grade_jump_at(&ui, grade_at, "初段"), grade_at + 10.0);
    let shift = (grade_at + 10.0) - jump;
    assert_eq!(
        skin.grade_title_at(&ui, grade_at, "初段"),
        skin.grade_title_ms(grade_at, "初段") + shift
    );
    assert_eq!(skin.grade_done_at(&ui, grade_at, "初段"), done + shift);
    // The character is jumping from that clock; the next decide leaves
    // (skip() then advance() both return false on the grade screen).
    assert!(skin
        .grade_jump_offset_at(grade_at + 10.5, grade_at, "初段", ui.grade_skip_ms)
        .is_some());
    assert!(skin
        .grade_jump_offset_at(grade_at + 9.5, grade_at, "初段", ui.grade_skip_ms)
        .is_none());
    assert!(skin.action(
        &mut ui,
        DanResultAction::Advance,
        grade_at + 11.0,
        3,
        "初段",
        false
    ));
    assert!(ui.finished);
    // After the jump a decide is no skip at all: it exits at once.
    let mut later = DanResultUi {
        view: 2,
        grade_at_ms: Some(grade_at),
        ..Default::default()
    };
    assert!(skin.action(
        &mut later,
        DanResultAction::Advance,
        jump + 1.0,
        3,
        "初段",
        false
    ));
    assert!(later.finished);
    assert_eq!(later.grade_skip_ms, None);
}

#[test]
fn grade_and_nameplate_use_the_first_four_title_characters() {
    assert_eq!(grade_characters("初段"), vec!['初', '段']);
    assert_eq!(grade_characters("一二三四五"), vec!['一', '二', '三', '四']);
    assert_eq!(dan_grade_title("一二三四五"), "一二三四");
    assert_eq!(dan_grade_title("初段"), "初段");
}

#[test]
fn ordinal_matches_the_module() {
    assert_eq!(ordinal(1), "1st");
    assert_eq!(ordinal(2), "2nd");
    assert_eq!(ordinal(3), "3rd");
    assert_eq!(ordinal(4), "4th");
    assert_eq!(ordinal(11), "11th");
    assert_eq!(ordinal(22), "22nd");
    assert_eq!(ordinal(113), "113th");
}

#[test]
fn danplate_style_is_stamped_per_chart_title() {
    set_danplate_style("初段", "rainbow");
    assert!(danplate_style_is_rainbow("初段"));
    assert!(!danplate_style_is_rainbow("二段"));
    set_danplate_style("初段", "");
    assert!(!danplate_style_is_rainbow("初段"));
}

#[test]
fn reached_songs_decide_a_per_song_exam_status_but_not_a_total_one() {
    let per_song = |song_index: usize, status: DanExamStatus, value: f64| DanExamResult {
        exam: tja_core::DanExam {
            slot: 4,
            individual: true,
            kind: tja_core::DanExamType::Roll,
            red_value: 10,
            gold_value: 20,
            less: false,
        },
        song_index,
        song_title: String::new(),
        value,
        status,
    };
    let exams = [
        per_song(0, DanExamStatus::BetterSuccess, 21.0),
        per_song(1, DanExamStatus::BetterSuccess, 22.0),
        per_song(2, DanExamStatus::Failure, 0.0),
    ];
    // Song 2 was never reached: its Failure must not colour the exam.
    let all_reached = grouped_exams(&exams, None);
    assert_eq!(all_reached[0].worst, DanExamStatus::Failure);
    assert_eq!(all_reached[0].exam.value, 0.0);
    let reached = grouped_exams(&exams, Some(1));
    assert_eq!(reached[0].worst, DanExamStatus::BetterSuccess);
    assert_eq!(reached[0].exam.status, DanExamStatus::BetterSuccess);
    assert_eq!(reached[0].exam.value, 22.0);
    // A total exam is never masked by the song index.
    let total = DanExamResult {
        exam: tja_core::DanExam {
            individual: false,
            ..exams[0].exam.clone()
        },
        song_index: 2,
        song_title: String::new(),
        value: 21.0,
        status: DanExamStatus::BetterSuccess,
    };
    let groups = grouped_exams(std::slice::from_ref(&total), Some(0));
    assert_eq!(groups[0].exam.status, DanExamStatus::BetterSuccess);
    // The tiles follow the slot order, not the chart's EXAM line order (CStageResult.cs:219-229):
    // a ten段 chart declares EXAM3 before the per-song EXAM2.
    let entry = |slot: i32| DanExamResult {
        exam: tja_core::DanExam {
            slot,
            individual: false,
            ..exams[0].exam.clone()
        },
        song_index: 0,
        song_title: String::new(),
        value: 0.0,
        status: DanExamStatus::Success,
    };
    let ordered = grouped_exams(&[entry(3), entry(2)], None);
    assert_eq!(
        ordered.iter().map(|g| g.exam.exam.slot).collect::<Vec<_>>(),
        vec![2, 3]
    );
}

#[test]
fn lua_colors_keep_the_module_bytes() {
    for channel in 0..=255u8 {
        assert_eq!(lua_color_channel(channel), channel);
    }
    let value: Value = serde_json::from_str("[52, 68, 96, 255]").unwrap();
    assert_eq!(lua_color(&value), Some(0xFF34_4460));
    let value: Value = serde_json::from_str("[250, 196, 60]").unwrap();
    assert_eq!(lua_color(&value), Some(0xFFFA_C43C));
    let value: Value = serde_json::from_str("\"EC960A\"").unwrap();
    assert_eq!(lua_color(&value), Some(0xFFEC_960A));
    let value: Value = serde_json::from_str("[1, 2]").unwrap();
    assert_eq!(lua_color(&value), None);
}
