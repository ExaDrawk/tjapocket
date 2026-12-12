//! The intro/outro plan (`CStageCutScene.LoadCutScenes` / `Activate`, OpenTaiko 0.7.0.7, CStageCutScene.cs:21-59) and the
//! save's global triggers, which live in `Saves.db3` (DBSaves.cs:331-351) and are shared with the Lua `SaveFile`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tja_app::cutscene::{plan, CutSceneMode, CutScenePlay};
use tja_core::model::{CutSceneDef, CutSceneRepeat};
use tja_lua::api::savefile::{
    read_active_triggers, set_active_trigger, triggers_db_in, PRIMARY_SAVE_ID,
};

fn def(path: &str, requirement: i32, range: &str, repeat: CutSceneRepeat) -> CutSceneDef {
    CutSceneDef {
        path: path.into(),
        clear_requirement: requirement,
        requirement_range: range.into(),
        repeat,
    }
}

fn play(score_valid: bool, saved: i32) -> CutScenePlay {
    CutScenePlay {
        auto_play: false,
        score_valid,
        saved_clear_status: saved,
    }
}

fn entry(cutscene: CutSceneDef) -> (CutSceneDef, PathBuf) {
    let full = PathBuf::from("songs")
        .join("chart")
        .join(cutscene.path.replace('\\', "/"));
    (cutscene, full)
}

/// A fresh save folder for one test (the process id keeps parallel test runs apart).
fn save_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tja-cutscene-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes a plan's triggers the way the cutscene stage does (one `SetGlobalTrigger` per name).
fn write_plan(db: &Path, writes: &[(String, bool)]) {
    for (name, value) in writes {
        set_active_trigger(db, PRIMARY_SAVE_ID, name, *value).unwrap();
    }
}

#[test]
fn a_first_met_intro_plays_once_then_is_remembered_in_the_save() {
    let db = triggers_db_in(&save_dir("first-met"));
    let entries = [entry(def(
        "Videos/intro.mp4",
        0,
        "me",
        CutSceneRepeat::FirstMet,
    ))];

    let triggers = read_active_triggers(&db, PRIMARY_SAVE_ID).unwrap();
    assert!(triggers.is_empty(), "a new save has no triggers");
    let first = plan(
        CutSceneMode::Intro,
        "song-1",
        &entries,
        play(true, 0),
        &triggers,
    );
    assert_eq!(first.paths, vec![entries[0].1.clone()]);
    assert_eq!(first.fade_seconds, 0.0, "an intro hands over at once");
    assert!(first
        .writes
        .contains(&(".regcutscene_song-1_Intro_intro.mp4".to_string(), true)));
    assert!(first
        .writes
        .contains(&(".seencutscene_song-1_Intro_intro.mp4".to_string(), true)));
    write_plan(&db, &first.writes);

    let again = plan(
        CutSceneMode::Intro,
        "song-1",
        &entries,
        play(true, 0),
        &read_active_triggers(&db, PRIMARY_SAVE_ID).unwrap(),
    );
    assert!(
        again.paths.is_empty(),
        "the FirstMet intro does not play a second time"
    );
}

#[test]
fn an_everytime_met_intro_plays_on_every_play() {
    let entries = [entry(def(
        "intro.mp4",
        0,
        "me",
        CutSceneRepeat::EverytimeMet,
    ))];
    let seen: BTreeSet<String> = [".regcutscene_song-1_Intro_intro.mp4".to_string()].into();
    let plan = plan(
        CutSceneMode::Intro,
        "song-1",
        &entries,
        play(true, 0),
        &seen,
    );
    assert_eq!(plan.paths.len(), 1);
}

#[test]
fn an_outro_fades_for_its_seconds_and_needs_a_registered_score() {
    let entries = [entry(def(
        "outro.mp4",
        0,
        "me",
        CutSceneRepeat::EverytimeMet,
    ))];
    let played = plan(
        CutSceneMode::Outro,
        "song-1",
        &entries,
        play(true, 1),
        &BTreeSet::new(),
    );
    assert_eq!(played.paths.len(), 1);
    assert_eq!(played.fade_seconds, 0.6);

    let no_score = plan(
        CutSceneMode::Outro,
        "song-1",
        &entries,
        play(false, 1),
        &BTreeSet::new(),
    );
    assert!(
        no_score.paths.is_empty(),
        "no score register, no outro (:92-95)"
    );
}

#[test]
fn a_missing_save_database_is_an_empty_set_and_clearing_makes_no_file() {
    let db = triggers_db_in(&save_dir("missing"));
    assert!(read_active_triggers(&db, PRIMARY_SAVE_ID)
        .unwrap()
        .is_empty());
    set_active_trigger(&db, PRIMARY_SAVE_ID, "a", false).unwrap();
    assert!(!db.exists(), "clearing with no database writes nothing");
}

#[test]
fn clearing_a_trigger_removes_it_and_other_saves_keep_theirs() {
    let db = triggers_db_in(&save_dir("clear"));
    set_active_trigger(&db, PRIMARY_SAVE_ID, "a", true).unwrap();
    set_active_trigger(&db, PRIMARY_SAVE_ID, "b", true).unwrap();
    set_active_trigger(&db, 7, "a", true).unwrap();
    set_active_trigger(&db, PRIMARY_SAVE_ID, "a", false).unwrap();
    assert_eq!(
        read_active_triggers(&db, PRIMARY_SAVE_ID).unwrap(),
        BTreeSet::from(["b".to_string()])
    );
    assert_eq!(
        read_active_triggers(&db, 7).unwrap(),
        BTreeSet::from(["a".to_string()])
    );
}
