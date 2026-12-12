//! The norma of the normal gauge, `clear_gauge_threshold(course_index, course_level)`, pinned to OpenTaiko's
//! `HGaugeMethods.tGaugeGetValue` with `DifficultyToNorma` and `LevelExtraToNorma` (HGaugeMethods.cs:51-78):
//!
//! - the difficulty's norma: Easy 60, Normal 70, Hard 70, Oni 80, Edit 80; a difficulty with no entry (Tower, Dan)
//!   takes the default 6.5 (`float damage = 6.5f`, line 68);
//! - the level's override, with the level capped at 13 (`Math.Min(13, level)`, line 73): 11 -> 88, 12 -> 92, 13 -> 96,
//!   so a level of 14 or more takes 96, and a level of 10 or less keeps the difficulty's norma.
//!
//! Pocket's course indices are the C# `Difficulty` values for Easy..Edit (0..4); Dan is 5 here (C# Dan is 6), and it
//! has no table entry, so it takes 6.5 as C# does.

use tja_core::clear_gauge_threshold;

#[test]
fn norma_follows_the_difficulty_table() {
    assert_eq!(clear_gauge_threshold(0, 1), 60.0, "Easy");
    assert_eq!(clear_gauge_threshold(1, 1), 70.0, "Normal");
    assert_eq!(clear_gauge_threshold(2, 1), 70.0, "Hard");
    assert_eq!(clear_gauge_threshold(3, 1), 80.0, "Oni");
    assert_eq!(clear_gauge_threshold(4, 1), 80.0, "Edit");
}

#[test]
fn a_difficulty_without_an_entry_takes_the_default_norma() {
    // Tower and Dan have no DifficultyToNorma entry (HGaugeMethods.cs:51-57): the default 6.5 (line 68).
    assert_eq!(clear_gauge_threshold(5, 1), 6.5, "Dan (Pocket index 5)");
    assert_eq!(
        clear_gauge_threshold(6, 1),
        6.5,
        "Tower and anything beyond"
    );
}

#[test]
fn levels_up_to_ten_keep_the_difficulty_norma() {
    assert_eq!(clear_gauge_threshold(3, 10), 80.0);
    assert_eq!(clear_gauge_threshold(0, 0), 60.0);
}

#[test]
fn levels_eleven_to_thirteen_take_their_override() {
    assert_eq!(clear_gauge_threshold(3, 11), 88.0);
    assert_eq!(clear_gauge_threshold(1, 12), 92.0);
    assert_eq!(clear_gauge_threshold(4, 13), 96.0);
}

#[test]
fn a_level_above_thirteen_takes_the_thirteen_override() {
    // `Math.Min(13, level)`: 14 and above are read as 13 (HGaugeMethods.cs:73), not as the difficulty's norma.
    assert_eq!(clear_gauge_threshold(3, 14), 96.0, "level 14 reads as 13");
    assert_eq!(
        clear_gauge_threshold(0, 20),
        96.0,
        "level 20 reads as 13, whatever the difficulty"
    );
    assert_eq!(
        clear_gauge_threshold(5, 15),
        96.0,
        "a dan at level 15 reads as 13"
    );
}
