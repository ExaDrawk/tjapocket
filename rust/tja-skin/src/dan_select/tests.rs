use super::*;
use crate::dan_result::{DanBest, DanExamBest};

#[test]
fn best_amounts_follow_the_lua_exam_arrays() {
    let best = DanBest {
        score: 900_000,
        saved: true,
        exams: vec![
            DanExamBest {
                slot: 2,
                individual: false,
                less: false,
                amounts: vec![934],
            },
            DanExamBest {
                slot: 4,
                individual: true,
                less: false,
                amounts: vec![58, 75, 29],
            },
        ],
    };
    assert_eq!(best_amount(Some(&best), 2), Some(934));
    assert_eq!(best_amount(Some(&best), 4), Some(58));
    assert_eq!(best_amount(Some(&best), 3), None);
    assert_eq!(best_song_amount(Some(&best), 4, 1), Some(75));
    assert_eq!(best_song_amount(Some(&best), 4, 3), None);
    let unsaved = DanBest {
        saved: false,
        ..best.clone()
    };
    assert_eq!(best_amount(Some(&unsaved), 2), None);
    let none = DanBest {
        score: 0,
        saved: true,
        exams: vec![DanExamBest {
            slot: 2,
            individual: false,
            less: false,
            amounts: vec![-1],
        }],
    };
    assert_eq!(best_amount(Some(&none), 2), None);
    assert_eq!(best_amount(None, 2), None);
}

#[test]
fn speed_notice_colors_parse_aarrggbb_hex() {
    assert_eq!(speed_color(Some("FF95CCFF"), 0), 0xFF95_CCFF);
    assert_eq!(speed_color(Some("95CCFF"), 0), 0xFF95_CCFF);
    assert_eq!(speed_color(Some("junk"), 7), 7);
    assert_eq!(speed_color(None, 7), 7);
}

#[test]
fn dan_time_defaults_are_the_single_source_for_the_select_fallbacks() {
    assert_eq!(DEFAULT_MENU_OUT_DONE_MS, 570.0);
    assert_eq!(DEFAULT_LIST_SLIDE_MS, 250.0);
    assert_eq!(DEFAULT_CONFIRM_OPEN_MS, 450.0);
    assert_eq!(DEFAULT_CONFIRM_CLOSE_MS, 220.0);
    assert_eq!(DEFAULT_MENU_LANDED_MS, 640.0);
    assert_eq!(DEFAULT_LIST_SETUP_MS, 750.0);
    assert_eq!(DEFAULT_BAR_STAGGER_MS, 50.0);
    assert_eq!(DEFAULT_BAR_RANGE, (7, 8));
}

#[test]
fn scroll_speed_labels_use_the_play_option_table() {
    for (index, label) in crate::play_options::SPEEDS.iter().enumerate() {
        assert_eq!(scroll_speed_label(index as i32), *label);
    }
    assert_eq!(scroll_speed_label(-1), crate::play_options::SPEEDS[0]);
    assert_eq!(scroll_speed_label(99), crate::play_options::SPEEDS[15]);
}
