//! The TJA intro/outro cutscenes' decisions (`CStageCutScene`, OpenTaiko 0.7.0.7,
//! `OpenTaiko/src/Stages/05.CutScene/CStageCutScene.cs:21-150`).
//!
//! The stage itself only decides *which* cutscenes qualify and remembers which were seen: the
//! videos, their audio, the pause popup and the closing fade are the skin's Lua `cutscene`
//! ROActivity. This module is that decision, kept free of the UI so it can be tested:
//! - `.CUTSCENE_INTRO` plays before the game stage (the song-loading transition covers its end);
//! - `.CUTSCENE_OUTRO` plays after the results, each entry checked against the play's clear status,
//!   and the last frame fades to black (0.6 s) before song select;
//! - a cutscene is skipped while auto play runs, when its "first met" trigger is already set, or
//!   (outro) when the play registered no score or the clear status misses the requirement range;
//! - the repeat mode decides whether it plays again: FirstMet (default) once, EverytimeMet always,
//!   UntilFirstUnmet until its requirement stops being met.
//!
//! The triggers live in the save file's global trigger set (`SaveData.triggers`), under the names
//! C# uses, so the My Room TV can watch a cutscene again.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tja_core::model::{CutSceneDef, CutSceneRepeat};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutSceneMode {
    Intro,
    Outro,
}

impl CutSceneMode {
    /// The word inside the trigger names (`this.mode.ToString()`).
    pub fn name(self) -> &'static str {
        match self {
            CutSceneMode::Intro => "Intro",
            CutSceneMode::Outro => "Outro",
        }
    }

    /// The outro fades to black before song select; the intro hands over at once (:18-19, :42).
    pub fn fade_seconds(self) -> f64 {
        match self {
            CutSceneMode::Intro => 0.0,
            CutSceneMode::Outro => 0.6,
        }
    }
}

/// What the play tells the requirement check.
#[derive(Clone, Copy, Debug)]
pub struct CutScenePlay {
    pub auto_play: bool,
    /// The play registered a score (`stageResults.IsScoreValid[0]`, :93).
    pub score_valid: bool,
    /// The saved clear status of the play, as C# stores it (-1..3): compared as `saved + 1` (:96).
    pub saved_clear_status: i32,
}

/// The registered trigger: `.regcutscene_{uid}_{mode}_{file}` (:68, :82).
pub fn registered_trigger(mode: CutSceneMode, song_uid: &str, path: &str) -> String {
    format!(
        ".regcutscene_{song_uid}_{}_{}",
        mode.name(),
        file_name(path)
    )
}

/// The "requirement met once" trigger: `.metcutscene_{uid}_{mode}_{file}` (:69).
pub fn met_trigger(mode: CutSceneMode, song_uid: &str, path: &str) -> String {
    format!(
        ".metcutscene_{song_uid}_{}_{}",
        mode.name(),
        file_name(path)
    )
}

/// The "watched" trigger: `.seencutscene_{uid}_{mode}_{file}` (:33), re-watchable in My Room.
pub fn seen_trigger(mode: CutSceneMode, song_uid: &str, path: &str) -> String {
    format!(
        ".seencutscene_{song_uid}_{}_{}",
        mode.name(),
        file_name(path)
    )
}

fn file_name(path: &str) -> String {
    Path::new(&path.replace('\\', "/"))
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The triggers a cutscene sets when it plays (:32-35).
pub fn seen_triggers(mode: CutSceneMode, song_uid: &str, cutscenes: &[CutSceneDef]) -> Vec<String> {
    cutscenes
        .iter()
        .map(|c| seen_trigger(mode, song_uid, &c.path))
        .collect()
}

/// A trigger the check wants written: `(name, value)`.
pub type TriggerWrite = (String, bool);

/// `JudgeRequirement`'s answer: whether the cutscene plays, and the triggers it wrote (C# writes
/// them as a side effect; keeping them in the answer makes the decisions testable).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutSceneJudgement {
    pub plays: bool,
    pub writes: Vec<TriggerWrite>,
}

/// `JudgeRequirement` (:80-120). `side_effect` is C#'s flag: false only for `RegisterMetOutros`,
/// which asks without marking.
pub fn judge_requirement(
    cutscene: &CutSceneDef,
    mode: CutSceneMode,
    song_uid: &str,
    play: CutScenePlay,
    triggers: &BTreeSet<String>,
    side_effect: bool,
) -> CutSceneJudgement {
    let registered = registered_trigger(mode, song_uid, &cutscene.path);
    let skip = CutSceneJudgement::default();

    if play.auto_play {
        return skip; // no human player, no cut scene, no repeat status (:84-86)
    }
    if triggers.contains(&registered) && cutscene.repeat != CutSceneRepeat::EverytimeMet {
        return skip; // disabled depending on repeat mode (:87-91)
    }
    if mode != CutSceneMode::Intro {
        if !play.score_valid {
            return skip; // no score register, no cut scene (:92-95)
        }
        let clear_status = play.saved_clear_status + 1; // was -1 to 3 (:96)
        let requirement = cutscene.clear_requirement;
        let met = match cutscene.requirement_range.as_str() {
            "l" => clear_status < requirement,
            "le" => clear_status <= requirement,
            "e" => clear_status == requirement,
            "m" => clear_status > requirement,
            "d" => clear_status != requirement,
            _ => clear_status >= requirement, // "me"
        };
        if !met {
            // First Unmet: does not play AND disables its future plays (:106-112)
            if cutscene.repeat == CutSceneRepeat::UntilFirstUnmet && side_effect {
                return CutSceneJudgement {
                    plays: false,
                    writes: vec![(registered, true)],
                };
            }
            return skip;
        }
    }

    // First Met: does play but disables future plays (:115-118)
    let writes = if cutscene.repeat == CutSceneRepeat::FirstMet && side_effect {
        vec![(registered, true)]
    } else {
        Vec::new()
    };
    CutSceneJudgement {
        plays: true,
        writes,
    }
}

/// `RegisterMetOutros` (:61-78): marks every outro whose requirement is met (or that was already
/// registered), so My Room can show it as met. Returns the triggers to write.
pub fn met_outros_triggers(
    outros: &[CutSceneDef],
    song_uid: &str,
    play: CutScenePlay,
    triggers: &BTreeSet<String>,
) -> Vec<String> {
    let mut writes = Vec::new();
    for cutscene in outros {
        let registered = registered_trigger(CutSceneMode::Outro, song_uid, &cutscene.path);
        if triggers.contains(&registered)
            || judge_requirement(
                cutscene,
                CutSceneMode::Outro,
                song_uid,
                play,
                triggers,
                false,
            )
            .plays
        {
            writes.push(met_trigger(CutSceneMode::Outro, song_uid, &cutscene.path));
        }
    }
    writes
}

/// What one cutscene stage will play, and the triggers it writes while it judges and activates
/// (`LoadCutScenes` then `Activate`, CStageCutScene.cs:21-59).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutScenePlan {
    /// The absolute video paths in play order (`this.cutScenes` after `RemoveAll`).
    pub paths: Vec<PathBuf>,
    /// The fade to black after the last video: `OUTRO_FADE_SECONDS` for an outro, 0 for an intro (:18-19, :42).
    pub fade_seconds: f64,
    /// The judge's side effects in order, then `.seencutscene_` for each video that plays (:32-35).
    pub writes: Vec<TriggerWrite>,
}

/// `LoadCutScenes` (:48-59) with `Activate`'s triggers (:21-35) for one mode. `entries` are the song's cutscenes of
/// that mode, each with its absolute path (the intro has at most one; the outros are in chart order).
pub fn plan(
    mode: CutSceneMode,
    song_uid: &str,
    entries: &[(CutSceneDef, PathBuf)],
    play: CutScenePlay,
    triggers: &BTreeSet<String>,
) -> CutScenePlan {
    let mut plan = CutScenePlan {
        fade_seconds: mode.fade_seconds(),
        ..CutScenePlan::default()
    };
    let mut played = Vec::new();
    for (cutscene, full) in entries {
        let judged = judge_requirement(cutscene, mode, song_uid, play, triggers, true);
        plan.writes.extend(judged.writes);
        if judged.plays {
            plan.paths.push(full.clone());
            played.push(cutscene);
        }
    }
    for cutscene in played {
        plan.writes
            .push((seen_trigger(mode, song_uid, &cutscene.path), true));
    }
    plan
}

/// What a finished cutscene stage hands back (`EReturnValue`, :152-158).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutSceneReturn {
    /// Still playing.
    Continue,
    /// Intro done: go on to the game stage.
    IntroFinished,
    /// Outro done after its fade: back to song select.
    OutroFinishedFadeOut,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(path: &str, requirement: i32, range: &str, repeat: CutSceneRepeat) -> CutSceneDef {
        CutSceneDef {
            path: path.into(),
            clear_requirement: requirement,
            requirement_range: range.into(),
            repeat,
        }
    }

    fn play() -> CutScenePlay {
        CutScenePlay {
            auto_play: false,
            score_valid: true,
            saved_clear_status: 1,
        }
    }

    #[test]
    fn trigger_names_use_the_file_name_and_the_mode_word() {
        let triggers = seen_triggers(
            CutSceneMode::Intro,
            "song-1",
            &[def("Videos/a.mp4", 0, "me", CutSceneRepeat::FirstMet)],
        );
        assert_eq!(
            triggers,
            vec![".seencutscene_song-1_Intro_a.mp4".to_string()]
        );
        assert_eq!(
            registered_trigger(CutSceneMode::Outro, "song-1", "sub\\b.mp4"),
            ".regcutscene_song-1_Outro_b.mp4"
        );
    }

    #[test]
    fn auto_play_never_plays_a_cutscene() {
        let cutscene = def("a.mp4", 0, "me", CutSceneRepeat::FirstMet);
        let mut auto = play();
        auto.auto_play = true;
        assert!(
            !judge_requirement(
                &cutscene,
                CutSceneMode::Intro,
                "u",
                auto,
                &BTreeSet::new(),
                true
            )
            .plays
        );
    }

    #[test]
    fn first_met_plays_once_and_everytime_met_always() {
        let once = def("a.mp4", 0, "me", CutSceneRepeat::FirstMet);
        let judged = judge_requirement(
            &once,
            CutSceneMode::Intro,
            "u",
            play(),
            &BTreeSet::new(),
            true,
        );
        assert!(judged.plays);
        assert_eq!(
            judged.writes,
            vec![(".regcutscene_u_Intro_a.mp4".to_string(), true)]
        );
        let seen: BTreeSet<String> = judged.writes.into_iter().map(|(name, _)| name).collect();
        assert!(!judge_requirement(&once, CutSceneMode::Intro, "u", play(), &seen, true).plays);

        let always = def("a.mp4", 0, "me", CutSceneRepeat::EverytimeMet);
        assert!(judge_requirement(&always, CutSceneMode::Intro, "u", play(), &seen, true).plays);
    }

    #[test]
    fn the_outro_compares_the_saved_status_plus_one_with_the_range() {
        // saved 1 => clear status 2, as C# compares (:96).
        let check = |requirement, range| {
            let cutscene = def("o.mp4", requirement, range, CutSceneRepeat::FirstMet);
            judge_requirement(
                &cutscene,
                CutSceneMode::Outro,
                "u",
                play(),
                &BTreeSet::new(),
                true,
            )
            .plays
        };
        assert!(check(2, "e"));
        assert!(check(2, "le"));
        assert!(check(1, "m"));
        assert!(!check(3, "m"));
        assert!(check(2, "me"));
        assert!(check(3, "l"));
        assert!(check(3, "d"));
        assert!(!check(2, "d"));
    }

    #[test]
    fn an_outro_without_a_registered_score_is_skipped() {
        let cutscene = def("o.mp4", 0, "me", CutSceneRepeat::FirstMet);
        let mut no_score = play();
        no_score.score_valid = false;
        assert!(
            !judge_requirement(
                &cutscene,
                CutSceneMode::Outro,
                "u",
                no_score,
                &BTreeSet::new(),
                true
            )
            .plays
        );
    }

    #[test]
    fn until_first_unmet_remembers_its_last_miss() {
        let cutscene = def("o.mp4", 4, "e", CutSceneRepeat::UntilFirstUnmet);
        let judged = judge_requirement(
            &cutscene,
            CutSceneMode::Outro,
            "u",
            play(),
            &BTreeSet::new(),
            true,
        );
        assert!(!judged.plays);
        assert_eq!(
            judged.writes,
            vec![(".regcutscene_u_Outro_o.mp4".to_string(), true)]
        );
        // Without the side effect (RegisterMetOutros) it only answers no.
        assert!(
            !judge_requirement(
                &cutscene,
                CutSceneMode::Outro,
                "u",
                play(),
                &BTreeSet::new(),
                false
            )
            .plays
        );
    }

    #[test]
    fn met_outros_marks_what_is_registered_or_met() {
        let outros = [
            def("a.mp4", 0, "me", CutSceneRepeat::FirstMet),
            def("b.mp4", 4, "e", CutSceneRepeat::FirstMet),
        ];
        let seen: BTreeSet<String> = [".regcutscene_u_Outro_a.mp4".to_string()].into();
        let met = met_outros_triggers(&outros, "u", play(), &seen);
        // a is registered (so met), b's requirement (4) is not: status 2.
        assert_eq!(met, vec![".metcutscene_u_Outro_a.mp4".to_string()]);
    }
}
