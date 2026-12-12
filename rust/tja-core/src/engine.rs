//! Deterministic chart state machine, ported from Kotlin `GameEngine.kt`.
//! Rendering and audio only observe this struct; all judgement, branch, score,
//! gauge and roll state lives here. `update(audio_time)` + `tap(timestamp)`
//! drive everything; identical chart + identical input stream → identical
//! result.

use std::collections::{HashMap, HashSet};

use crate::model::{
    dan_exam_value, evaluate_dan_exam, update_dan_reach, BoomRule, DanCounters, DanExam,
    DanExamLive, DanExamResult, DanExamStatus, DanReachStatus, GaugeIncreaseMode, GaugeType, Judge,
    NoteType, PlayResultTja, ScrollMode, Side, TjaCourse, TjaNote,
};

mod dan;
mod judging;
mod playback;
mod results;
mod rolls;

/// One-shot Dan-i sounds (`Dan_Cert`'s Sound_Section / Sound_Section_First /
/// Sound_Failed).  The engine only records what became due; the session plays
/// them from the skin's `Sounds/Dan/` folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanSound {
    /// `Section.ogg`: the next song's curtain, at its `#NEXTSONG` boundary.
    Section,
    /// `Section_First.wav`: the first song's curtain at the chart start.
    SectionFirst,
    /// `Failed.ogg`: an exam's live reach status became Failure.
    Failed,
}

/// Timing windows in real milliseconds: perfect, good, bad.
pub fn judge_windows(score_mode: i32) -> (f64, f64, f64) {
    match score_mode {
        0 => (25.0, 75.0, 125.0),
        2 => (50.0, 100.0, 150.0),
        _ => (25.0, 75.0, 108.0),
    }
}

/// Chart milliseconds per real millisecond (OpenTaiko's SongPlaybackSpeed).
/// The only place the practice rate becomes a time factor.
fn chart_ms_per_real_ms(practice_rate: Option<f64>) -> f64 {
    match practice_rate {
        None => 1.0,
        Some(rate) => {
            assert!(
                rate.is_finite() && rate > 0.0,
                "practice_rate {rate} must be a positive finite rate"
            );
            rate
        }
    }
}

/// A real-time length in chart time: OpenTaiko's `CTja.GameDurationToTjaDuration`.
/// The one conversion for every real-time length (session note offset included).
pub fn real_ms_to_chart_ms(practice_rate: Option<f64>, real_ms: f64) -> f64 {
    real_ms * chart_ms_per_real_ms(practice_rate)
}

/// Inverse of `real_ms_to_chart_ms` (OpenTaiko's `TjaDurationToGameDuration`).
fn chart_ms_to_real_ms(practice_rate: Option<f64>, chart_ms: f64) -> f64 {
    chart_ms / chart_ms_per_real_ms(practice_rate)
}

/// Judge windows as the engine compares them against chart time.
fn windows_in_chart_ms(practice_rate: Option<f64>, real: (f64, f64, f64)) -> (f64, f64, f64) {
    (
        real_ms_to_chart_ms(practice_rate, real.0),
        real_ms_to_chart_ms(practice_rate, real.1),
        real_ms_to_chart_ms(practice_rate, real.2),
    )
}

/// OpenTaiko's soul-gauge clear line for a course.
pub fn clear_gauge_threshold(course_index: i32, course_level: i32) -> f64 {
    // OpenTaiko's `tGaugeGetValue` (HGaugeMethods.cs:67-78) with `DifficultyToNorma` and `LevelExtraToNorma`
    // (HGaugeMethods.cs:51-63): the difficulty's norma (6.5 for a difficulty with no entry, as Tower and Dan), then the
    // level's override, with the level capped at 13 (`Math.Min(13, level)`), so a level of 14 or more takes 96.
    let difficulty = match course_index {
        0 => 60.0,
        1 | 2 => 70.0,
        3 | 4 => 80.0,
        _ => 6.5,
    };
    match course_level.min(13) {
        11 => 88.0,
        12 => 92.0,
        13 => 96.0,
        _ => difficulty,
    }
}

/// OpenTaiko's Hard/Extreme gauge damage for one missed judged note.
pub fn hard_gauge_miss_damage(course_index: i32, course_level: i32) -> f64 {
    if course_level >= 13 {
        8.5
    } else if course_level == 12 {
        8.0
    } else if course_level == 11 {
        7.5
    } else {
        match course_index {
            0 => 4.5,
            1 => 5.0,
            2 => 6.0,
            _ => 6.5,
        }
    }
}

/// Apply OpenTaiko's four-decimal per-judgement gauge rounding.
pub fn round_gauge_delta(value: f64, mode: GaugeIncreaseMode) -> f64 {
    let scaled = value * 10000.0;
    let rounded = match mode {
        GaugeIncreaseMode::Normal | GaugeIncreaseMode::Floor => {
            if scaled >= 0.0 {
                scaled.floor()
            } else {
                scaled.ceil()
            }
        }
        GaugeIncreaseMode::Round => scaled.round_ties_even(),
        GaugeIncreaseMode::Ceiling => scaled.ceil(),
        GaugeIncreaseMode::NotFix => return value,
    };
    rounded / 10000.0
}

#[derive(Clone, Debug, Default)]
pub struct GameSettings {
    /// Explicit scoring rules; None keeps the chart/OpenTaiko legacy contract.
    pub scoring: Option<ScoringRules>,
    /// Base scroll speed multiplier (user setting, 0.5..4.0).
    pub scroll_speed: f32,
    /// Positive values make the judged time later to compensate for input latency.
    pub input_offset_ms: f64,
    pub auto_play: bool,
    /// CActPlayOption justice: 0 normal, 1 Just, 2 Safe.
    pub justice: u8,
    /// CActPlayOption score multiplier; None preserves unmodified scoring.
    pub score_multiplier: Option<f64>,
    /// OpenTaiko Config.ini `ShinuchiMode`. The Android session enables this
    /// because the reference Config.ini used for parity has it enabled.
    pub shinuchi_mode: bool,
    /// Override windows; None = derive from SCOREMODE.
    pub windows_override: Option<(f64, f64, f64)>,
    /// False follows OpenTaiko's past non-BAD note priority; true uses distance.
    pub judge_nearest: bool,
    /// Practice playback rate (`training_mode`). `None` is normal play: its chart
    /// is already compressed to real time (`play_options::apply_course`). When set,
    /// chart time runs at this multiple of real time, and every real-time length
    /// (judge windows, big-note wait, autoplay spacing) is converted with it, as
    /// OpenTaiko's `CTja.GameDurationToTjaDuration` does with SongPlaybackSpeed.
    pub practice_rate: Option<f64>,
    /// OpenTaiko Config.ini `BigNotesJudge`; when enabled, judged big notes
    /// require opposite hands on the same drum side.
    pub judge_big_notes: bool,
    /// OpenTaiko Config.ini `BigNotesWaitTime`, clamped to 1..100 ms.
    /// `None` uses OpenTaiko's default 50 ms.
    pub big_note_wait_ms: Option<f64>,
    /// OpenTaiko Config.ini `RollsPerSec`: autoplay regular-roll hits per
    /// second. `None` uses `OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC`; other values
    /// must lie in `OPEN_TAIKO_ROLLS_PER_SEC_RANGE`: -1 is uncapped (see
    /// `UNCAPPED_ROLLS_PER_SEC_ENGINE_RATE`), 0 makes no autoplay regular-roll hit.
    pub rolls_per_sec: Option<i32>,
    /// OpenTaiko Config.ini `BalloonHitsPerSec`: autoplay balloon hits per second.
    /// `None` uses `OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC`; the range is
    /// `OPEN_TAIKO_BALLOON_HITS_PER_SEC_RANGE` (-1 uncapped, 0 no autoplay hit).
    pub balloon_hits_per_sec: Option<i32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScoringRules {
    pub combo_bonus: bool,
    pub big_bonus: bool,
    pub gogo_bonus: bool,
    pub legacy_roll: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteState {
    Pending,
    Done,
}

/// A judgement or accepted roll tick emitted by the deterministic engine.
/// Consumers drain this queue after each audio-clock update so visual effects
/// do not lose multiple notes judged between two display callbacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JudgeEvent {
    /// Combo immediately after this event, including batched judgements.
    pub combo: i64,
    pub time_ms: f64,
    pub kind: NoteType,
    pub judge: Option<Judge>,
    /// Automatic expiry without a strike; reference hides its judgement popup.
    pub missed: bool,
    pub roll: bool,
    pub note_id: u32,
    pub input_don: bool,
    pub roll_hits: i64,
    pub balloon_total: i32,
    pub balloon_result: Option<bool>,
    /// The accepted input satisfies the big-note rule (autoplay counts as paired).
    pub big_input: bool,
    /// Score contribution attributed to this chart event for medley results.
    pub score_delta: i64,
}

/// One step of the 1P gameplay character, in the order CStagePlayScreenCommon raises it. The engine emits each where the
/// play changes state; the skin applies them as CActImplCharacter does (tja-skin `CharaFlags`). Judgements come in the
/// order of `judge_note`: a counted miss sets its flag before the gauge moves (cs:4120-4122), the gauge's transitions
/// come next (cs:1801-1857), then the hit or the counted miss (cs:1914-1971, 4123-4126).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CharaCue {
    /// The play starts. A hard or extreme gauge starts with its clear held (cs:4636-4645).
    Start {
        cleared: bool,
    },
    /// A counted miss sets the miss flag before its gauge effect (cs:4120-4122).
    MissFlag,
    /// The gauge after a judgement: the max and clear state, whether the judgement lowered it (`decrease`, cs:1803-1805),
    /// and whether the gauge is hard or extreme (a lost clear then fails the stage, cs:1851-1856).
    Gauge {
        maxed: bool,
        cleared: bool,
        decrease: bool,
        hard: bool,
    },
    /// A perfect or good hit: the combo after it, whether it resets the counted misses (not an ad-lib, cs:1919, 1971), and
    /// whether the chip itself is in go-go time (a multiple of ten combo plays its action only outside it, cs:2089-2091).
    Hit {
        combo: i64,
        resets_misses: bool,
        chip_gogo: bool,
    },
    /// A counted miss after its gauge effect (cs:4123-4126).
    CountMiss,
    /// The stage failed for a reason other than the gauge: the tower's lives ran out (CFloorManagement, FailedStop).
    StageFailed,
    /// Go-go time starts (cs:3220-3222) or ends (cs:3231-3233).
    GogoStart,
    GogoEnd,
    /// A kusudama's head is reached (cs:4043-4048): the kusudama is in progress.
    KusudamaIn,
    /// A balloon or kusudama is hit, and the hits so far (cs:1551-1570: kusudama `KusudamaRollCount`, balloon `nRollCount`).
    RollHit {
        kusudama: bool,
        hits: i64,
    },
    /// A balloon or kusudama ends: broken (popped), or missed (cs:4133-4142, 4213-4220).
    RollEnd {
        kusudama: bool,
        broken: bool,
        hits: i64,
    },
}

/// A [`CharaCue`] with the audio-clock time it was raised at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharaCueEvent {
    pub time_ms: f64,
    pub cue: CharaCue,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveRoll {
    pub note: TjaNote,
    pub hits: i64,
}

/// OpenTaiko 0.7.0.7 `CConfigIni.nRollsPerSec` default
/// (`OpenTaiko/src/Common/CConfigIni.cs:855`, `this.nRollsPerSec = 15`).
/// The only place this value is defined on the Rust side.
pub const OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC: i32 = 15;
/// The range OpenTaiko's option UI offers (`CConfigOptionBuilder.cs:260`):
/// -1 = uncapped, 0 = no autoroll, 1..=1000 = hits per second.
pub const OPEN_TAIKO_ROLLS_PER_SEC_RANGE: std::ops::RangeInclusive<i32> = -1..=1000;
/// OpenTaiko's uncapped value (-1) is limited by wall-clock time: `WithinInputFrame`
/// allows about 2 ms of hits per frame (CStagePlayScreenCommon.cs:1176-1193), so the
/// hit count cannot be reproduced. Pocket uses this fixed rate instead, the top of
/// the option range, which keeps the schedule deterministic.
pub const UNCAPPED_ROLLS_PER_SEC_ENGINE_RATE: i32 = 1000;

/// OpenTaiko 0.7.0.7 `CConfigIni.nBalloonHitsPerSec` default
/// (`OpenTaiko/src/Common/CConfigIni.cs:856`, `this.nBalloonHitsPerSec = 30`).
pub const OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC: i32 = 30;
/// Same option range as RollsPerSec (`CConfigOptionBuilder.cs:261`).
pub const OPEN_TAIKO_BALLOON_HITS_PER_SEC_RANGE: std::ops::RangeInclusive<i32> = -1..=1000;

/// Resolves a per-second autoplay setting; `None` keeps the OpenTaiko default.
/// Out-of-range values fail here, at the source, rather than being clamped.
fn resolve_per_sec(
    value: Option<i32>,
    default: i32,
    range: &std::ops::RangeInclusive<i32>,
    key: &str,
) -> i32 {
    let rate = value.unwrap_or(default);
    assert!(range.contains(&rate), "{key} {rate} is outside {range:?}");
    rate
}

pub fn resolve_rolls_per_sec(value: Option<i32>) -> i32 {
    resolve_per_sec(
        value,
        OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC,
        &OPEN_TAIKO_ROLLS_PER_SEC_RANGE,
        "RollsPerSec",
    )
}

pub fn resolve_balloon_hits_per_sec(value: Option<i32>) -> i32 {
    resolve_per_sec(
        value,
        OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC,
        &OPEN_TAIKO_BALLOON_HITS_PER_SEC_RANGE,
        "BalloonHitsPerSec",
    )
}

/// Sample spacing of AutorollBalloon's autoplay: `GameDurationToTjaDuration(1000 / rollSpeed)`
/// (CStagePlayScreenCommon.cs:1392). Rate 0 makes no hit (`:1375-1377`). Uncapped (-1) takes
/// the limit of that spacing, 0: balloons have no wall-clock limit (`WithinInputFrame()` at `:1412`
/// without a forced skip, and `bTaikoAutoCanSkipHit` defaults to false), so the spacing is set
/// only by the remaining-time term in `autoplay_balloon_schedule`. This is exact, not an approximation.
fn autoplay_balloon_spacing_ms(hits_per_sec: i32) -> Option<f64> {
    match hits_per_sec {
        0 => None,
        rate if rate < 0 => Some(0.0),
        rate => Some(1000.0 / f64::from(rate)),
    }
}

/// OpenTaiko AutorollBalloon's autoplay hit times for a balloon of `hits` hits from `start` to `end`.
/// Each hit is `max(spacing, remaining / hits_left)` after the previous one (CStagePlayScreenCommon.cs:1392-1396).
/// The term is computed at the time the hit fires, so the hit time T is the fixed point
/// `T = last + max(spacing, (end - T) / R)`, R being the hits still to make. That solves to
/// `T = max(last + spacing, (last * R + end) / (R + 1))`. The roll-end flush (at `end`, spacing only)
/// adds nothing beyond the loop: a hit past `end` has `last + spacing > end`, so the flush cannot fire it.
fn autoplay_balloon_schedule(start: f64, end: f64, hits: i64, spacing: f64) -> Vec<f64> {
    let mut times = Vec::new();
    if hits <= 0 {
        return times;
    }
    times.push(start);
    let mut last = start;
    while (times.len() as i64) < hits {
        let remaining = (hits - times.len() as i64) as f64;
        let fired = (last + spacing).max((last * remaining + end) / (remaining + 1.0));
        if fired > end {
            break;
        }
        times.push(fired);
        last = fired;
    }
    times
}

/// The rate per second the autoplay schedule uses. -1 maps to the engine rate.
fn autoplay_roll_rate(rolls_per_sec: i32) -> i32 {
    if rolls_per_sec < 0 {
        UNCAPPED_ROLLS_PER_SEC_ENGINE_RATE
    } else {
        rolls_per_sec
    }
}

/// AutorollRoll's sample spacing `1000 / RollsPerSec` ms, the first hit at the roll start.
fn autoplay_roll_interval_ms(rate: i32) -> f64 {
    1000.0 / f64::from(rate)
}

/// Autoplay hits for a regular roll of `duration_ms`: the samples at 0, step, 2*step, ...
/// up to and including the roll end (the roll is flushed at its end time,
/// CStagePlayScreenCommon.cs:3758-3762 and 3835-3839). Rate 0 makes no hit at all
/// (CStagePlayScreenCommon.cs:1336-1338).
fn autoplay_regular_roll_budget(duration_ms: f64, rate: i32) -> i64 {
    if rate <= 0 {
        return 0;
    }
    // Multiply before dividing: 1000 * 15 / 1000 is exactly 15, while 1000 / (1000 / 15)
    // can land just below 15. Tails such as 1138.9ms give 18 at 15/s, not 17.
    (duration_ms * f64::from(rate) / 1000.0).floor().max(0.0) as i64 + 1
}

/// Time of the autoplay hit for the sample at `nominal_ms`. OpenTaiko keeps every
/// autoplay hit before the whole-millisecond roll end, `BitDecrement(end.nSoundTimems)`
/// (CStagePlayScreenCommon.cs:1349-1351); `nSoundTimems` is `floor(dbSoundTimems)` (CChip.cs:88).
fn autoplay_roll_hit_time(nominal_ms: f64, end_ms: f64) -> f64 {
    nominal_ms.min(end_ms.floor().next_down())
}

/// OpenTaiko's `JudgeWindows.MsBalloonHeadWindow`: a balloon takes hits this many game
/// ms before its head (CStagePlayScreenCommon.cs:1148-1149).
const OPEN_TAIKO_BALLOON_HEAD_WINDOW_MS: f64 = 17.0;

/// The balloon head window in chart ms. OpenTaiko casts it with `(int)` (`:1148`), so it truncates.
fn balloon_head_window_chart_ms(practice_rate: Option<f64>) -> i64 {
    real_ms_to_chart_ms(practice_rate, OPEN_TAIKO_BALLOON_HEAD_WINDOW_MS).trunc() as i64
}

/// First whole-ms chart time at which a manual tap can land on the roll or balloon.
/// A balloon takes hits from its head minus the head window (`evaluateNodeJudge`,
/// CStagePlayScreenCommon.cs:1147-1149); a roll takes hits from its head (`:1146`).
fn manual_hit_start_ms(note: &TjaNote, practice_rate: Option<f64>) -> i64 {
    let head = if note.kind.is_balloon() {
        balloon_head_window_chart_ms(practice_rate)
    } else {
        0
    };
    note.time_ms.floor() as i64 - head
}

/// Whether a manual tap at `time_ms` lands on the roll. OpenTaiko compares whole
/// milliseconds with the end exclusive: `(long)t >= nSoundTimems && (long)t < end.nSoundTimems`
/// (CStagePlayScreenCommon.cs:1447). Taps before the start (less the balloon head window) are outside.
fn roll_contains_manual_hit(note: &TjaNote, time_ms: f64, practice_rate: Option<f64>) -> bool {
    let t = time_ms as i64;
    t >= manual_hit_start_ms(note, practice_rate) && t < note.end_time_ms.floor() as i64
}

/// OpenTaiko's `CalculateGen4ShinUchiScoreParameters` / `GetAddScore...`.
/// `IsRoll` intentionally excludes balloons; balloon hits are budgeted
/// separately at 100 points each in Shinuchi mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShinuchiScoreParameters {
    pub score_per_note: i64,
    pub rank_ceiling: i64,
}

#[derive(Default)]
struct ShinuchiNoteBudget {
    notes: i128,
    balloon_hits: i128,
    roll_ms: i128,
}

impl ShinuchiScoreParameters {
    pub fn for_course(course: &TjaCourse) -> Self {
        let mut budget = ShinuchiNoteBudget::default();
        for note in Self::score_notes(course) {
            budget.add(note);
        }
        budget.parameters()
    }

    fn score_notes(course: &TjaCourse) -> impl Iterator<Item = &TjaNote> {
        // The reference's master list includes common notes and master-only notes.
        let master = if course.has_branch {
            course.branch_notes[2].as_slice()
        } else {
            &[]
        };
        course.notes.iter().chain(master)
    }

    fn for_dan_songs(course: &TjaCourse) -> Vec<i64> {
        if !course.course.is_dan() || course.dan_songs.is_empty() {
            return Vec::new();
        }
        let mut budgets = Vec::with_capacity(course.dan_songs.len());
        budgets.resize_with(course.dan_songs.len(), ShinuchiNoteBudget::default);
        for note in Self::score_notes(course) {
            if let Some(index) = dan_song_at(course, note.time_ms) {
                budgets[index].add(note);
            }
        }
        budgets
            .iter()
            .map(|budget| budget.parameters().score_per_note)
            .collect()
    }
}

fn dan_song_at(course: &TjaCourse, time_ms: f64) -> Option<usize> {
    course
        .dan_songs
        .partition_point(|song| song.start_time_ms <= time_ms)
        .checked_sub(1)
}

impl ShinuchiNoteBudget {
    fn add(&mut self, note: &TjaNote) {
        self.notes += i128::from(note.is_judgeable());
        // CountGen4ShinUchiScoreNotes uses integer chip timestamps.
        let duration = (note.end_time_ms as i64)
            .saturating_sub(note.time_ms as i64)
            .max(0) as i128;
        if note.kind.is_balloon() {
            self.balloon_hits +=
                (166 * duration / 10_000).min(i128::from(note.balloon_hits.max(0)));
        } else if note.kind.is_roll() {
            self.roll_ms += duration;
        }
    }

    fn parameters(&self) -> ShinuchiScoreParameters {
        let Self {
            notes: note_count,
            balloon_hits,
            roll_ms,
        } = *self;
        let ceil_div = |value: i128, divisor: i128| {
            value.div_euclid(divisor) + i128::from(value.rem_euclid(divisor) != 0)
        };
        let per_note = if note_count == 0 {
            1_000_000
        } else {
            // Exact 16.6 hits/s budget, rounded up to the next 10 points.
            ceil_div(
                100_000_000 - balloon_hits * 10_000 - 166 * roll_ms,
                note_count * 1000,
            ) * 10
        };
        let ceiling =
            (per_note * note_count + balloon_hits * 100 + ceil_div(166 * roll_ms, 100_000) * 1000)
                .max(1_000_000);
        ShinuchiScoreParameters {
            score_per_note: per_note.clamp(i64::MIN as i128, i64::MAX as i128) as i64,
            rank_ceiling: ceiling.min(i64::MAX as i128) as i64,
        }
    }
}

struct DanLive {
    segment: i32,
    exam: DanExam,
    locked: Option<DanExamStatus>,
    final_value: Option<f64>,
    /// `Dan_C.ReachStatus` of the previous frame (Failure and Danger are
    /// sticky inside `update_dan_reach`).
    reach: DanReachStatus,
}

#[derive(Clone, Copy)]
struct PendingMultiHit {
    first_audio_time_ms: f64,
    first_judge_time_ms: f64,
    first_don: bool,
    first_right_hand: bool,
    rule: MultiHitRule,
}

#[derive(Clone, Copy)]
enum MultiHitRule {
    KadonOppositeSide,
    BigNoteOppositeHand,
}

impl MultiHitRule {
    fn accepts_second(
        self,
        first_don: bool,
        first_right_hand: bool,
        don: bool,
        right_hand: bool,
    ) -> bool {
        match self {
            Self::KadonOppositeSide => first_don != don,
            Self::BigNoteOppositeHand => first_don == don && first_right_hand != right_hand,
        }
    }
}

const OPEN_TAIKO_MULTI_HIT_WAIT_MS: f64 = 50.0;

/// Deterministic chart state machine for one player.
pub struct GameEngine {
    course: TjaCourse,
    settings: GameSettings,
    /// Judge windows in chart ms: `real_windows` converted by the practice rate.
    windows: (f64, f64, f64),
    /// Judge windows in real ms, as configured (`judge_windows` or the override).
    real_windows: (f64, f64, f64),

    branch_choices: Vec<i32>,
    built_for_choices: Vec<i32>,
    active_notes: Vec<TjaNote>,
    active_end_prefix: Vec<f64>,
    note_state: Vec<NoteState>,
    pending_from: usize,
    state_by_key: HashMap<u32, NoteState>,
    pending_multi_hits: HashMap<u32, PendingMultiHit>,
    roll_hits: HashMap<u32, i64>,
    manual_roll_last_hit: HashMap<u32, f64>,
    autoplay_roll_anchors: HashMap<u32, (f64, i64)>,
    autoplay_started_ms: f64,
    roll_effects: HashMap<u32, (u32, f64)>,
    popped_rolls: HashSet<u32>,
    active_roll_key: Option<u32>,

    now_ms: f64,
    score: i64,
    shinuchi_score_per_note: i64,
    dan_shinuchi_scores: Vec<i64>,
    rank_ceiling: i64,
    combo: i64,
    max_combo: i64,
    count_perfect: i64,
    count_good: i64,
    count_bad: i64,
    count_roll_hits: i64,
    count_adlib: i64,
    count_mine: i64,
    count_mine_avoid: i64,
    gauge: f64,
    current_branch: i32,
    training_branch: Option<i32>,

    last_judge: Option<Judge>,
    last_judge_time: f64,
    /// Signed ms from the judged note to the tap, input offset included (read by the TjaJudge log).
    last_judge_offset_ms: f64,
    judge_events: Vec<JudgeEvent>,
    /// The 1P character's cues since the last drain (see [`CharaCue`]).
    chara_cues: Vec<CharaCueEvent>,
    /// The kusudamas whose head has been reached (their `KusudamaIn` cue is raised once), by note id.
    kusudama_heads: std::collections::HashSet<u32>,
    dan_result_events: Vec<JudgeEvent>,

    // Metrics used by the next branch condition.
    bm_great: i64,
    bm_good: i64,
    bm_bad: i64,
    bm_roll: i64,
    bm_balloon: i64,
    bm_big_great: i64,
    bm_big_good: i64,
    bm_big_bad: i64,
    bm_big_roll: i64,
    bm_big_balloon: i64,
    section_idx: usize,
    applied_section_events: Vec<bool>,
    level_hold_idx: usize,
    level_hold: bool,

    finished: bool,
    gogo: bool,
    gogo_start_ms: Option<f64>,
    balloon_pop_count: u64,
    total_judge_notes: usize,
    active_chart_end_ms: f64,
    judgeable_count: usize,

    tower_lives_max: i64,
    tower_lives: i64,
    tower_failed: bool,
    /// CStagePlayScreenCommon.IsStageFailed: a hard/extreme run that ran out of gauge, or a tower that ran out of lives.
    stage_failed: bool,
    tower_last_damage_ms: Option<f64>,

    dan_lives: Option<Vec<DanLive>>,
    dan_failure_segment: i32,
    /// One-shot `Sounds/Dan/` events that became due since the last drain.
    dan_sounds: Vec<DanSound>,
    /// Medley boundaries (`#NEXTSONG`) already crossed.
    dan_sections_fired: usize,
    dan_first_section_fired: bool,
    /// How long the notes are still judged after a dan failure cut: the skin's
    /// end sequence (hold + fade), during which OpenTaiko keeps judging.
    dan_failed_hold_ms: f64,
    dan_failed_judging_until: f64,
}

impl GameEngine {
    pub fn new(course: TjaCourse, settings: GameSettings) -> GameEngine {
        let real_windows = settings
            .windows_override
            .unwrap_or_else(|| judge_windows(course.score_mode));
        let windows = windows_in_chart_ms(settings.practice_rate, real_windows);
        // a hard or extreme gauge starts with its clear held (cs:4636-4645)
        let start_cleared = course.gauge_type != GaugeType::Normal;
        let score_parameters = ShinuchiScoreParameters::for_course(&course);
        let dan_shinuchi_scores = ShinuchiScoreParameters::for_dan_songs(&course);
        let shinuchi_score_per_note =
            if settings.shinuchi_mode || settings.scoring.is_some_and(|rules| !rules.combo_bonus) {
                score_parameters.score_per_note
            } else {
                0
            };
        GameEngine {
            course,
            settings,
            windows,
            real_windows,
            branch_choices: Vec::new(),
            built_for_choices: Vec::new(),
            active_notes: Vec::new(),
            active_end_prefix: Vec::new(),
            note_state: Vec::new(),
            pending_from: 0,
            state_by_key: HashMap::new(),
            pending_multi_hits: HashMap::with_capacity(4),
            roll_hits: HashMap::new(),
            manual_roll_last_hit: HashMap::new(),
            autoplay_roll_anchors: HashMap::new(),
            autoplay_started_ms: f64::NEG_INFINITY,
            roll_effects: HashMap::new(),
            popped_rolls: HashSet::new(),
            active_roll_key: None,
            now_ms: 0.0,
            score: 0,
            shinuchi_score_per_note,
            dan_shinuchi_scores,
            rank_ceiling: score_parameters.rank_ceiling,
            combo: 0,
            max_combo: 0,
            count_perfect: 0,
            count_good: 0,
            count_bad: 0,
            count_roll_hits: 0,
            count_adlib: 0,
            count_mine: 0,
            count_mine_avoid: 0,
            gauge: 0.0,
            current_branch: 0,
            training_branch: None,
            last_judge: None,
            last_judge_time: -1e9,
            last_judge_offset_ms: 0.0,
            judge_events: Vec::new(),
            chara_cues: vec![CharaCueEvent {
                time_ms: 0.0,
                cue: CharaCue::Start {
                    cleared: start_cleared,
                },
            }],
            kusudama_heads: std::collections::HashSet::new(),
            dan_result_events: Vec::new(),
            bm_great: 0,
            bm_good: 0,
            bm_bad: 0,
            bm_roll: 0,
            bm_balloon: 0,
            bm_big_great: 0,
            bm_big_good: 0,
            bm_big_bad: 0,
            bm_big_roll: 0,
            bm_big_balloon: 0,
            section_idx: 0,
            applied_section_events: Vec::new(),
            level_hold_idx: 0,
            level_hold: false,
            finished: false,
            gogo: false,
            gogo_start_ms: None,
            balloon_pop_count: 0,
            total_judge_notes: 0,
            active_chart_end_ms: 0.0,
            judgeable_count: 0,
            tower_lives_max: 0,
            tower_lives: 0,
            tower_failed: false,
            stage_failed: false,
            tower_last_damage_ms: None,
            dan_lives: None,
            dan_failure_segment: -1,
            dan_sounds: Vec::new(),
            dan_sections_fired: 0,
            dan_first_section_fired: false,
            dan_failed_hold_ms: 0.0,
            dan_failed_judging_until: 0.0,
        }
    }

    pub fn course(&self) -> &TjaCourse {
        &self.course
    }

    /// Replace visual chart properties while preserving judgement and branch state.
    pub fn training_replace_visual_course(&mut self, course: TjaCourse) {
        self.course = course;
        self.built_for_choices.push(i32::MIN);
        self.rebuild_active();
    }

    /// Changes the autoplay roll rate (OpenTaiko `RollsPerSec`) for rolls that
    /// have not finished. Hits already registered stay counted; the new rate
    /// applies from the next scheduled hit. `None` restores the default.
    pub fn set_rolls_per_sec(&mut self, rolls_per_sec: Option<i32>) {
        resolve_rolls_per_sec(rolls_per_sec);
        self.settings.rolls_per_sec = rolls_per_sec;
    }

    /// Changes the autoplay balloon hit rate (OpenTaiko `BalloonHitsPerSec`). Balloons
    /// already in progress keep their hits; the schedule is recomputed from the
    /// balloon's start, so the new rate applies to the hits not yet made.
    pub fn set_balloon_hits_per_sec(&mut self, balloon_hits_per_sec: Option<i32>) {
        resolve_balloon_hits_per_sec(balloon_hits_per_sec);
        self.settings.balloon_hits_per_sec = balloon_hits_per_sec;
    }

    /// Re-apply the judgement-related settings while preserving everything
    /// else (score/gauge progress, branch choice, timing windows the caller
    /// did not touch). Used when settings change mid-performance.
    pub fn apply_runtime_settings(
        &mut self,
        windows_override: Option<(f64, f64, f64)>,
        scoring: Option<ScoringRules>,
        auto_play: Option<bool>,
        judge_nearest: Option<bool>,
        judge_big_notes: Option<bool>,
    ) {
        self.real_windows =
            windows_override.unwrap_or_else(|| judge_windows(self.course.score_mode));
        self.windows = windows_in_chart_ms(self.settings.practice_rate, self.real_windows);
        if let Some(rules) = scoring {
            self.settings.scoring = Some(rules);
        }
        if let Some(value) = auto_play {
            self.settings.auto_play = value;
        }
        if let Some(value) = judge_nearest {
            self.settings.judge_nearest = value;
        }
        if let Some(value) = judge_big_notes {
            self.settings.judge_big_notes = value;
        }
        let score_parameters = ShinuchiScoreParameters::for_course(&self.course);
        self.shinuchi_score_per_note = if self.settings.shinuchi_mode
            || self
                .settings
                .scoring
                .is_some_and(|rules| !rules.combo_bonus)
        {
            score_parameters.score_per_note
        } else {
            0
        };
    }

    /// The practice rate changed mid-session. The judge windows follow it at once;
    /// the rest of the judgement state is kept.
    pub fn set_practice_rate(&mut self, practice_rate: Option<f64>) {
        self.settings.practice_rate = practice_rate;
        self.windows = windows_in_chart_ms(practice_rate, self.real_windows);
    }

    pub fn windows(&self) -> (f64, f64, f64) {
        self.windows
    }

    pub fn now_ms(&self) -> f64 {
        self.now_ms
    }

    pub fn score(&self) -> i64 {
        self.score
    }

    pub fn combo(&self) -> i64 {
        self.combo
    }

    pub fn gauge(&self) -> f64 {
        self.gauge
    }

    pub fn current_branch(&self) -> i32 {
        self.current_branch
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    /// A deterministic tap schedule for the current branch, used by the
    /// on-device input verifier. Unlike autoplay this is only a suggestion:
    /// the caller sends ordinary input events at these song times.
    pub fn input_schedule(&self) -> Vec<(f64, u8)> {
        let mut out = Vec::new();
        for (index, note) in self.active_notes.iter().enumerate() {
            if self.note_state.get(index) != Some(&NoteState::Pending) {
                continue;
            }
            if note.kind == NoteType::Mine || note.kind == NoteType::Adlib {
                continue;
            }
            if !note.kind.is_roll() && !note.is_judgeable() {
                continue;
            }
            let don = !matches!(
                note.kind,
                NoteType::Kat
                    | NoteType::KatBig
                    | NoteType::KatHand
                    | NoteType::RollKat
                    | NoteType::RollClap
            );
            let code = if don { 0u8 } else { 2u8 };
            if note.kind == NoteType::Kadon {
                out.push((note.time_ms, 0));
                out.push((note.time_ms, 2));
            } else if note.kind.is_roll() {
                let end = note.end_time_ms.max(note.time_ms);
                if note.kind.is_balloon() && note.balloon_hits > 0 {
                    let hits = note.balloon_hits as usize;
                    for hit in 0..hits {
                        let fraction = if hits <= 1 {
                            0.0
                        } else {
                            hit as f64 / (hits - 1) as f64
                        };
                        let t = note.time_ms + 2.0 + (end - note.time_ms - 4.0).max(0.0) * fraction;
                        out.push((t, 0));
                    }
                } else {
                    let mut t = note.time_ms + 2.0;
                    let limit = (end - 0.5).max(note.time_ms);
                    while t <= limit {
                        out.push((t, 0));
                        t += 25.0;
                    }
                }
            } else {
                out.push((note.time_ms, code));
            }
        }
        out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    pub fn gogo(&self) -> bool {
        self.gogo
    }

    pub fn rank_ceiling(&self) -> i64 {
        self.rank_ceiling
    }

    /// Latest start on the selected branch, retained after GOGO ends so its
    /// entry animation survives a short range or a skipped display frame.
    pub fn gogo_start_ms(&self) -> Option<f64> {
        self.gogo_start_ms
    }

    pub fn balloon_pop_count(&self) -> u64 {
        self.balloon_pop_count
    }

    pub fn total_judge_notes(&self) -> usize {
        self.total_judge_notes
    }

    pub fn active_chart_end_ms(&self) -> f64 {
        self.active_chart_end_ms
    }

    pub fn last_judge(&self) -> Option<Judge> {
        self.last_judge
    }

    pub fn last_judge_time(&self) -> f64 {
        self.last_judge_time
    }

    /// Signed ms between the last judged note and the tap, input offset included.
    pub fn last_judge_offset_ms(&self) -> f64 {
        self.last_judge_offset_ms
    }

    /// The justice mode (0 normal, 1 Just, 2 Safe) that maps the offset to a judgement.
    pub fn justice(&self) -> u8 {
        self.settings.justice
    }

    /// Move all judgements emitted since the previous drain into a caller
    /// owned buffer without allocating on the normal frame path.
    pub fn drain_judge_events(&mut self, out: &mut Vec<JudgeEvent>) {
        out.clear();
        out.append(&mut self.judge_events);
    }

    /// Move the 1P character's cues raised since the previous drain into a caller-owned buffer, in order.
    pub fn drain_chara_cues(&mut self, out: &mut Vec<CharaCueEvent>) {
        out.clear();
        out.append(&mut self.chara_cues);
    }

    fn push_chara_cue(&mut self, time_ms: f64, cue: CharaCue) {
        self.chara_cues.push(CharaCueEvent { time_ms, cue });
    }

    fn push_judge_event(&mut self, event: JudgeEvent) {
        if self.course.course.is_dan() {
            self.dan_result_events.push(event);
        }
        self.judge_events.push(event);
    }

    pub fn branch_choices(&self) -> &[i32] {
        &self.branch_choices
    }

    pub fn tower_lives(&self) -> i64 {
        self.tower_lives
    }

    pub fn tower_lives_max(&self) -> i64 {
        self.tower_lives_max
    }

    pub fn tower_failed(&self) -> bool {
        self.tower_failed
    }

    /// `IsStageFailed(player)` (CStagePlayScreenCommon.cs:2756) for the one player.
    pub fn stage_failed(&self) -> bool {
        self.stage_failed
    }

    /// OpenTaiko's SongPlaybackSpeed (CTja.cs:4779): chart time per real time, the practice rate or 1.
    pub fn chart_speed(&self) -> f64 {
        chart_ms_per_real_ms(self.settings.practice_rate)
    }
    pub fn tower_last_damage_ms(&self) -> Option<f64> {
        self.tower_last_damage_ms
    }

    pub fn dan_failure_segment(&self) -> i32 {
        self.dan_failure_segment
    }

    /// The length of the dan end sequence (the skin's ending hold + fade). A dan
    /// failure cut finishes the engine so the ending starts, but OpenTaiko's play
    /// screen keeps judging notes while its end animation and fade-out run, so the
    /// engine keeps judging for this long after the cut.
    pub fn set_dan_failed_hold_ms(&mut self, ms: f64) {
        self.dan_failed_hold_ms = if ms.is_finite() && ms > 0.0 { ms } else { 0.0 };
    }

    pub fn counters(&self) -> (i64, i64, i64, i64, i64) {
        (
            self.count_perfect,
            self.count_good,
            self.count_bad,
            self.count_roll_hits,
            self.max_combo,
        )
    }

    /// True when a parser event belongs to the currently selected chart path.
    pub fn is_branch_event_active(&self, branch: i32, segment_index: i32) -> bool {
        branch < 0
            || (segment_index < 0 && branch == self.current_branch)
            || usize::try_from(segment_index)
                .ok()
                .and_then(|i| self.branch_choices.get(i).copied())
                .map(|c| c == branch)
                .unwrap_or(false)
    }

    /// Only rendering previews undecided routes. Inactive future SECTION and
    /// LEVELHOLD events must not affect judgement during a large clock jump.
    pub fn is_branch_event_visible(&self, branch: i32, segment_index: i32) -> bool {
        if branch < 0 || segment_index < 0 {
            return self.is_branch_event_active(branch, segment_index);
        }
        self.branch_choices
            .get(segment_index as usize)
            .copied()
            .unwrap_or(self.current_branch)
            == branch
    }

    /// Latest target change for the source lane/text animation. No render
    /// callback advances this state; its age is sampled on the audio clock.
    pub fn branch_transition(&self) -> Option<(i32, i32, f64)> {
        if self.course.branch_points.is_empty() {
            return None;
        }
        let mut previous = 0;
        let mut transition = (0, 0, f64::NEG_INFINITY);
        for (point, &choice) in self.course.branch_points.iter().zip(&self.branch_choices) {
            if choice != previous {
                transition = (previous, choice, point.judge_time_ms);
            }
            previous = choice;
        }
        Some(transition)
    }

    /// Tempo follows explicit commands on the selected chart path. Do not
    /// infer it from note samples: a command can precede a delay/empty measure.
    pub fn bpm_at(&self, time_ms: f64) -> f64 {
        let events = &self.course.tempo_changes;
        let after = events.partition_point(|event| event.time_ms <= time_ms);
        events[..after]
            .iter()
            .rev()
            .find(|event| self.is_branch_event_active(event.branch, event.segment_index))
            .map_or(self.course.bpm, |event| event.bpm)
    }

    /// CActImplLaneTaiko JPOS motion in the reference 1280x720 units.
    /// Each active event interrupts the previous move at that event's time.
    /// This is a pure audio-time query: pause/replay/render frequency cannot
    /// advance or restart the judge origin.
    pub fn judge_scroll_offset_at(&self, time_ms: f64) -> (f64, f64) {
        if !time_ms.is_finite() {
            return (0.0, 0.0);
        }
        let mut offset = (0.0, 0.0);
        let mut previous: Option<&crate::model::JPosScroll> = None;
        let fraction = |event: &crate::model::JPosScroll, until: f64| {
            let duration = event.move_duration_ms.trunc();
            if duration <= 0.0 {
                1.0
            } else {
                ((until.trunc() - event.time_ms.trunc()) / duration).clamp(0.0, 1.0)
            }
        };
        for event in &self.course.jpos_scrolls {
            if event.time_ms > time_ms
                || !self.is_branch_event_active(event.branch, event.segment_index)
            {
                continue;
            }
            if let Some(last) = previous {
                let progress = fraction(last, event.time_ms);
                offset.0 += last.delta_x as f64 * progress;
                offset.1 += last.delta_y as f64 * progress;
            }
            previous = Some(event);
        }
        if let Some(last) = previous {
            let progress = fraction(last, time_ms);
            offset.0 += last.delta_x as f64 * progress;
            offset.1 += last.delta_y as f64 * progress;
        }
        offset
    }

    fn key_of(n: &TjaNote) -> u32 {
        n.id
    }

    fn multi_hit_wait_ms(&self) -> f64 {
        let real_ms = self
            .settings
            .big_note_wait_ms
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(1.0, 100.0))
            .unwrap_or(OPEN_TAIKO_MULTI_HIT_WAIT_MS);
        real_ms_to_chart_ms(self.settings.practice_rate, real_ms)
    }

    /// The OpenTaiko roll/balloon HUD currently owning the input window.
    pub fn active_roll(&self, time_ms: f64) -> Option<ActiveRoll> {
        for (i, note) in self.active_notes.iter().enumerate() {
            if note.kind.is_roll()
                && self.note_state.get(i).copied() == Some(NoteState::Pending)
                && roll_contains_manual_hit(note, time_ms, self.settings.practice_rate)
            {
                return Some(ActiveRoll {
                    note: note.clone(),
                    hits: *self.roll_hits.get(&Self::key_of(note)).unwrap_or(&0),
                });
            }
        }
        None
    }

    pub fn roll_last_hit(&self, note_id: u32) -> Option<f64> {
        self.manual_roll_last_hit.get(&note_id).copied()
    }
    fn roll_effect_level(&self, id: u32, time: f64) -> u32 {
        let Some((level, last)) = self.roll_effects.get(&id).copied() else {
            return 0;
        };
        let hold = if level >= 100 { 1500.0 } else { 150.0 };
        level.saturating_sub(((time - last - hold).max(0.0) / (1000.0 / 60.0)).floor() as u32)
    }
    pub fn roll_tint(&self, id: u32, time: f64) -> u32 {
        let level = self.roll_effect_level(id, time);
        let gb = ((1.0 - 0.95 * level as f64 / 100.0) * 255.0).round() as u32;
        0xFFFF0000 | gb << 8 | gb
    }
    fn rebuild_active(&mut self) {
        if self.branch_choices == self.built_for_choices && !self.active_notes.is_empty() {
            return;
        }

        let mut previous: HashMap<u32, NoteState> = HashMap::new();
        for (i, note) in self.active_notes.iter().enumerate() {
            let state = self
                .note_state
                .get(i)
                .copied()
                .unwrap_or(NoteState::Pending);
            previous.insert(Self::key_of(note), state);
        }

        let mut merged: Vec<TjaNote> = Vec::with_capacity(
            self.course.notes.len()
                + self
                    .course
                    .branch_notes
                    .iter()
                    .map(|b| b.len())
                    .sum::<usize>(),
        );
        merged.extend(self.course.notes.iter().cloned());
        for (point_index, point) in self.course.branch_points.iter().enumerate() {
            let choice = match self.branch_choices.get(point_index) {
                Some(c) => *c,
                // Before the decision, preview the current route exactly as
                // OpenTaiko does. It cannot be judged yet: the decision chip
                // precedes the first note of this segment.
                None => self.current_branch,
            };
            let branch_index = usize::try_from(choice).ok().filter(|b| *b < 3);
            let seg = usize::try_from(point.segment_index).ok();
            let notes = match (seg, branch_index) {
                (Some(s), Some(b)) => self.course.branch_segments.get(s).map(|arr| &arr[b]),
                _ => None,
            };
            if let Some(notes) = notes {
                merged.extend(notes.iter().cloned());
            }
        }
        merged.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.id.cmp(&b.id))
                .then(a.measure_index.cmp(&b.measure_index))
        });

        self.active_notes = merged;
        self.active_end_prefix.clear();
        let mut end = f64::NEG_INFINITY;
        self.active_end_prefix
            .extend(self.active_notes.iter().map(|note| {
                end = end.max(note.time_ms).max(note.end_time_ms);
                end
            }));
        self.note_state = self
            .active_notes
            .iter()
            .map(|n| {
                previous
                    .get(&Self::key_of(n))
                    .copied()
                    .or_else(|| self.state_by_key.get(&Self::key_of(n)).copied())
                    .unwrap_or(NoteState::Pending)
            })
            .collect();
        let active_notes = &self.active_notes;
        self.pending_multi_hits
            .retain(|key, _| active_notes.iter().any(|note| Self::key_of(note) == *key));
        self.pending_from = self
            .note_state
            .iter()
            .position(|s| *s == NoteState::Pending)
            .unwrap_or(self.active_notes.len());
        self.built_for_choices = self.branch_choices.clone();
        self.judgeable_count = self
            .active_notes
            .iter()
            .filter(|n| n.is_judgeable())
            .count();
        self.total_judge_notes = self.judgeable_count;
        self.active_chart_end_ms = self
            .active_notes
            .iter()
            .map(|n| n.time_ms.max(n.end_time_ms))
            .fold(f64::NEG_INFINITY, f64::max);
        if !(self.active_chart_end_ms.is_finite()) {
            self.active_chart_end_ms = 0.0;
        }

        if let Some(key) = self.active_roll_key {
            if !self.active_notes.iter().any(|n| Self::key_of(n) == key) {
                self.active_roll_key = None;
            }
        }
    }

    pub fn training_live_options(&mut self, auto_play: bool, branch: Option<i32>) {
        if self.settings.auto_play != auto_play {
            self.autoplay_started_ms = self.now_ms;
            self.autoplay_roll_anchors.clear();
        }
        self.settings.auto_play = auto_play;
        let Some(branch) = branch.filter(|b| (0..=2).contains(b)) else {
            return;
        };
        self.training_branch = Some(branch);
        self.current_branch = branch;
        self.branch_choices
            .iter_mut()
            .for_each(|choice| *choice = branch);
        self.rebuild_active();
        for (i, note) in self.active_notes.iter().enumerate() {
            if note.time_ms < self.now_ms
                && !(note.kind.is_roll() && note.end_time_ms > self.now_ms)
            {
                self.note_state[i] = NoteState::Done;
                self.state_by_key
                    .insert(Self::key_of(note), NoteState::Done);
            }
        }
        self.pending_from = self
            .note_state
            .iter()
            .position(|s| *s == NoteState::Pending)
            .unwrap_or(self.active_notes.len());
    }

    /// Restore a practice position without judging notes before that position.
    pub fn training_seek(&mut self, time: f64, auto_play: bool, branch: i32) {
        self.start();
        self.settings.auto_play = auto_play;
        self.autoplay_started_ms = time;
        self.current_branch = branch.clamp(0, 2);
        self.training_branch = Some(self.current_branch);
        self.branch_choices = self
            .course
            .branch_points
            .iter()
            .take_while(|p| p.time_ms <= time)
            .map(|_| self.current_branch)
            .collect();
        self.rebuild_active();
        for (i, note) in self.active_notes.iter().enumerate() {
            if note.time_ms < time && !(note.kind.is_roll() && note.end_time_ms > time) {
                self.note_state[i] = NoteState::Done;
                self.state_by_key
                    .insert(Self::key_of(note), NoteState::Done);
            }
        }
        self.pending_from = self
            .note_state
            .iter()
            .position(|s| *s == NoteState::Pending)
            .unwrap_or(self.active_notes.len());
        self.applied_section_events = self
            .course
            .section_events
            .iter()
            .map(|e| e.time_ms < time)
            .collect();
        self.now_ms = time;
    }
}

/// 2P pairing: an EX-side course pairs with its NORMAL sibling and vice versa;
/// a BOTH course is shared by both players.
pub fn two_player_partner(all: &[TjaCourse], started: &TjaCourse) -> TjaCourse {
    match started.side {
        Side::Ex => all
            .iter()
            .find(|c| c.side == Side::Normal && c.course.index == started.course.index)
            .cloned()
            .unwrap_or_else(|| started.clone()),
        Side::Normal => all
            .iter()
            .find(|c| c.side == Side::Ex && c.course.index == started.course.index)
            .cloned()
            .unwrap_or_else(|| started.clone()),
        Side::Both => started.clone(),
    }
}

// Silence unused warnings for ScrollMode (kept for parity with the reference implementation).
const _: Option<ScrollMode> = None;

#[allow(non_snake_case)]
mod play_result_alias {
    //! PlayResult lives in model.rs as PlayResultTja to keep the model
    //! self-contained; re-exported here under the canonical engine name.
    pub use crate::model::PlayResultTja as PlayResult;
}
pub use play_result_alias::PlayResult;

#[cfg(test)]
mod tests;
