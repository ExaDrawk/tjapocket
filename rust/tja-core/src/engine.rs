//! Deterministic chart state machine, ported from Kotlin `GameEngine.kt`.
//! Rendering and audio only observe this struct; all judgement, branch, score,
//! gauge and roll state lives here. `update(audio_time)` + `tap(timestamp)`
//! drive everything; identical chart + identical input stream → identical
//! result (PLAN #10).

use std::collections::{HashMap, HashSet};

use crate::model::{
    dan_exam_value, evaluate_dan_exam, BoomRule, DanCounters, DanExam, DanExamResult,
    DanExamStatus, DanExamType, GaugeIncreaseMode, GaugeType, Judge, NoteType, PlayResultTja,
    ScrollMode, Side, TjaCourse, TjaNote,
};

/// Timing windows in milliseconds: perfect, good, bad.
pub fn judge_windows(score_mode: i32) -> (f64, f64, f64) {
    match score_mode {
        0 => (25.0, 75.0, 125.0),
        2 => (50.0, 100.0, 150.0),
        _ => (25.0, 75.0, 108.0),
    }
}

/// OpenTaiko's soul-gauge clear line for a course.
pub fn clear_gauge_threshold(course_index: i32, course_level: i32) -> f64 {
    if course_level >= 13 {
        96.0
    } else if course_level == 11 {
        88.0
    } else if course_level == 12 {
        92.0
    } else if course_index == 0 {
        60.0
    } else if course_index == 1 || course_index == 2 {
        70.0
    } else {
        80.0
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
    /// Runtime playback rate (practice).
    pub speed: f32,
    /// OpenTaiko Config.ini `BigNotesJudge`; when enabled, judged big notes
    /// require opposite hands on the same drum side.
    pub judge_big_notes: bool,
    /// OpenTaiko Config.ini `BigNotesWaitTime`, clamped to 1..100 ms.
    /// `None` uses OpenTaiko's default 50 ms.
    pub big_note_wait_ms: Option<f64>,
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

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveRoll {
    pub note: TjaNote,
    pub hits: i64,
}

// OpenTaiko reference runs count autoplay roll hits at 70 ms samples.
const OPEN_TAIKO_REFERENCE_ROLL_SAMPLE_MS: f64 = 70.0;
// The body interval is [start, end); scheduled events still use the configured rate.
const AUTOPLAY_ROLL_INTERVAL_MS: f64 = 1000.0 / 15.0;
fn autoplay_regular_roll_budget(duration_ms: f64) -> i64 {
    (duration_ms / OPEN_TAIKO_REFERENCE_ROLL_SAMPLE_MS)
        .round()
        .max(1.0) as i64
}

/// OpenTaiko's `CalculateGen4ShinUchiScoreParameters` / `GetAddScore...`.
/// `IsRoll` intentionally excludes balloons; balloon hits are budgeted
/// separately at 100 points each in Shinuchi mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShinuchiScoreParameters {
    pub score_per_note: i64,
    pub rank_ceiling: i64,
}

impl ShinuchiScoreParameters {
    pub fn for_course(course: &TjaCourse) -> Self {
        // OpenTaiko's master list includes common notes as well as master-only
        // notes. TjaCourse stores those in separate vectors.
        let master = if course.has_branch { course.branch_notes[2].as_slice() } else { &[] };
        let mut note_count = 0i128;
        let mut balloon_hits = 0i128;
        let mut roll_ms = 0i128;
        for note in course.notes.iter().chain(master) {
            note_count += i128::from(note.is_judgeable());
            // CountGen4ShinUchiScoreNotes uses the integer chip timestamps.
            let duration = (note.end_time_ms as i64).saturating_sub(note.time_ms as i64).max(0) as i128;
            if note.kind.is_balloon() {
                balloon_hits += (166 * duration / 10_000).min(i128::from(note.balloon_hits.max(0)));
            } else if note.kind.is_roll() {
                roll_ms += duration;
            }
        }
        let ceil_div = |value: i128, divisor: i128| value.div_euclid(divisor) + i128::from(value.rem_euclid(divisor) != 0);
        let per_note = if note_count == 0 { 1_000_000 } else {
            // Exact 16.6 hits/s budget, rounded up to the next 10 points.
            ceil_div(100_000_000 - balloon_hits * 10_000 - 166 * roll_ms, note_count * 1000) * 10
        };
        let ceiling = (per_note * note_count + balloon_hits * 100 + ceil_div(166 * roll_ms,100_000) * 1000).max(1_000_000);
        Self { score_per_note: per_note.clamp(i64::MIN as i128,i64::MAX as i128) as i64,
            rank_ceiling: ceiling.min(i64::MAX as i128) as i64 }
    }
}

struct DanLive {
    segment: i32,
    exam: DanExam,
    locked: Option<DanExamStatus>,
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
    windows: (f64, f64, f64),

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
    judge_events: Vec<JudgeEvent>,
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
    tower_last_damage_ms: Option<f64>,

    dan_lives: Option<Vec<DanLive>>,
    dan_failure_segment: i32,
}

impl GameEngine {
    pub fn new(course: TjaCourse, settings: GameSettings) -> GameEngine {
        let windows = settings
            .windows_override
            .unwrap_or_else(|| judge_windows(course.score_mode));
        let score_parameters = ShinuchiScoreParameters::for_course(&course);
        let shinuchi_score_per_note = if settings.shinuchi_mode || settings.scoring.is_some_and(|rules| !rules.combo_bonus) {
            score_parameters.score_per_note
        } else {
            0
        };
        GameEngine {
            course,
            settings,
            windows,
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
            judge_events: Vec::new(),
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
            tower_last_damage_ms: None,
            dan_lives: None,
            dan_failure_segment: -1,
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

    pub fn gogo(&self) -> bool {
        self.gogo
    }

    pub fn rank_ceiling(&self) -> i64 { self.rank_ceiling }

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

    /// Move all judgements emitted since the previous drain into a caller
    /// owned buffer without allocating on the normal frame path.
    pub fn drain_judge_events(&mut self, out: &mut Vec<JudgeEvent>) {
        out.clear();
        out.append(&mut self.judge_events);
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
    pub fn tower_last_damage_ms(&self) -> Option<f64> {
        self.tower_last_damage_ms
    }

    pub fn dan_failure_segment(&self) -> i32 {
        self.dan_failure_segment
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
            return self.is_branch_event_active(branch,segment_index);
        }
        self.branch_choices.get(segment_index as usize).copied()
            .unwrap_or(self.current_branch)==branch
    }

    /// Latest target change for the source lane/text animation. No render
    /// callback advances this state; its age is sampled on the audio clock.
    pub fn branch_transition(&self) -> Option<(i32, i32, f64)> {
        if self.course.branch_points.is_empty() { return None; }
        let mut previous = 0;
        let mut transition = (0, 0, f64::NEG_INFINITY);
        for (point, &choice) in self.course.branch_points.iter().zip(&self.branch_choices) {
            if choice != previous { transition = (previous, choice, point.judge_time_ms); }
            previous = choice;
        }
        Some(transition)
    }

    /// Tempo follows explicit commands on the selected chart path. Do not
    /// infer it from note samples: a command can precede a delay/empty measure.
    pub fn bpm_at(&self, time_ms: f64) -> f64 {
        let events=&self.course.tempo_changes;
        let after=events.partition_point(|event|event.time_ms<=time_ms);
        events[..after].iter().rev()
            .find(|event|self.is_branch_event_active(event.branch,event.segment_index))
            .map_or(self.course.bpm,|event|event.bpm)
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
        self.settings
            .big_note_wait_ms
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(1.0, 100.0))
            .unwrap_or(OPEN_TAIKO_MULTI_HIT_WAIT_MS)
    }

    /// The OpenTaiko roll/balloon HUD currently owning the input window.
    pub fn active_roll(&self, time_ms: f64) -> Option<ActiveRoll> {
        for (i, note) in self.active_notes.iter().enumerate() {
            if note.kind.is_roll()
                && self.note_state.get(i).copied() == Some(NoteState::Pending)
                && time_ms >= note.time_ms
                && time_ms < note.end_time_ms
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
        self.active_end_prefix.extend(self.active_notes.iter().map(|note| {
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
        if self.settings.auto_play!=auto_play {
            self.autoplay_started_ms=self.now_ms;
            self.autoplay_roll_anchors.clear();
        }
        self.settings.auto_play=auto_play;
        let Some(branch)=branch.filter(|b|(0..=2).contains(b)) else { return; };
        self.training_branch=Some(branch); self.current_branch=branch;
        self.branch_choices.iter_mut().for_each(|choice|*choice=branch);
        self.rebuild_active();
        for (i,note) in self.active_notes.iter().enumerate() {
            if note.time_ms<self.now_ms && !(note.kind.is_roll() && note.end_time_ms>self.now_ms) {
                self.note_state[i]=NoteState::Done;
                self.state_by_key.insert(Self::key_of(note),NoteState::Done);
            }
        }
        self.pending_from=self.note_state.iter().position(|s|*s==NoteState::Pending).unwrap_or(self.active_notes.len());
    }

    /// Restore a practice position without judging notes before that position.
    pub fn training_seek(&mut self, time: f64, auto_play: bool, branch: i32) {
        self.start();
        self.settings.auto_play = auto_play;
        self.autoplay_started_ms=time;
        self.current_branch = branch.clamp(0,2);
        self.training_branch = Some(self.current_branch);
        self.branch_choices = self.course.branch_points.iter().take_while(|p| p.time_ms <= time)
            .map(|_| self.current_branch).collect();
        self.rebuild_active();
        for (i,note) in self.active_notes.iter().enumerate() {
            if note.time_ms < time && !(note.kind.is_roll() && note.end_time_ms>time) {
                self.note_state[i] = NoteState::Done;
                self.state_by_key.insert(Self::key_of(note), NoteState::Done);
            }
        }
        self.pending_from = self.note_state.iter().position(|s| *s == NoteState::Pending).unwrap_or(self.active_notes.len());
        self.applied_section_events = self.course.section_events.iter().map(|e| e.time_ms < time).collect();
        self.now_ms = time;
    }

    pub fn start(&mut self) {
        self.branch_choices.clear();
        self.built_for_choices = vec![i32::MIN];
        self.active_notes.clear();
        self.note_state.clear();
        self.state_by_key.clear();
        self.pending_multi_hits.clear();
        self.roll_hits.clear();
        self.manual_roll_last_hit.clear();
        self.autoplay_roll_anchors.clear();
        self.autoplay_started_ms=f64::NEG_INFINITY;
        self.roll_effects.clear();
        self.popped_rolls.clear();
        self.active_roll_key = None;
        self.current_branch = 0;
        self.rebuild_active();

        self.now_ms = 0.0;
        self.score = 0;
        self.combo = 0;
        self.max_combo = 0;
        self.count_perfect = 0;
        self.count_good = 0;
        self.count_bad = 0;
        self.count_roll_hits = 0;
        self.count_adlib = 0;
        self.count_mine = 0;
        self.count_mine_avoid = 0;
        self.gauge = if self.course.gauge_type == GaugeType::Normal {
            0.0
        } else {
            100.0
        };
        self.current_branch = 0;
        self.finished = false;
        self.gogo = false;
        self.gogo_start_ms = None;
        self.balloon_pop_count = 0;
        self.reset_branch_metrics();
        self.section_idx = 0;
        self.applied_section_events = vec![false; self.course.section_events.len()];
        self.level_hold_idx = 0;
        self.level_hold = false;
        self.last_judge = None;
        self.last_judge_time = -1e9;
        self.judge_events.clear();
        self.dan_result_events.clear();
        self.dan_lives = None;
        self.dan_failure_segment = -1;
        if self.course.course.is_tower() {
            self.init_tower_lives();
        }
    }

    /// One unrounded great increment for the currently selected OpenTaiko branch.
    fn raw_gauge_unit(&self, branch: i32) -> f64 {
        let effective_branch = if (0..=2).contains(&branch) {
            branch
        } else {
            self.current_branch
        };
        let branch_count = usize::try_from(effective_branch)
            .ok()
            .and_then(|b| self.course.branch_notes.get(b))
            .map(|notes| notes.iter().filter(|n| n.is_judgeable()).count())
            .unwrap_or(0);
        let note_count = (self.course.total_notes() + branch_count).max(1);
        let gauge_rate: f64 = match self.course.level {
            0..=7 => 70.7,
            8 => 70.0,
            9 | 10 => 75.0,
            11 => 78.5,
            12 => 80.5,
            _ => 82.0,
        };
        10000.0 / (note_count as f64 * gauge_rate)
    }

    /// One rounded great increment for the currently selected OpenTaiko branch.
    fn gauge_unit(&self, branch: i32) -> f64 {
        round_gauge_delta(self.raw_gauge_unit(branch), self.course.gauge_increase_mode)
    }

    fn mine_damage(&self, branch: i32) -> f64 {
        match self.course.boom_rule {
            BoomRule::Scale => -self.course.boom_rule_value.abs(),
            BoomRule::Ratio => -(self.course.boom_rule_value * self.gauge_unit(branch)).abs(),
            BoomRule::Fatal => 0.0,
        }
    }

    fn change_gauge(&mut self, delta: f64) {
        self.gauge = ((self.gauge + delta) * 100000.0).round_ties_even() / 100000.0;
        self.gauge = self.gauge.clamp(0.0, 100.0);
        // OpenTaiko stops a Hard/Extreme run as soon as the soul gauge reaches
        // zero; a normal gauge may remain empty until the chart ends.
        if self.course.gauge_type != GaugeType::Normal && self.gauge <= 0.0 {
            self.finished = true;
        }
    }

    /// Advance chart state to an absolute song time. Calls may skip frames safely.
    pub fn update(&mut self, t: f64) {
        if t.is_nan() {
            return;
        }
        self.now_ms = t;
        self.rebuild_active();
        self.process_level_holds_through(t);
        if self.finished {
            (self.gogo, self.gogo_start_ms) = self.gogo_state_at(t);
            return;
        }

        // A large frame jump must still process notes before each branch decision.
        for i in 0..self.course.branch_points.len() {
            if i < self.branch_choices.len() {
                continue;
            }
            let point_time = self.course.branch_points[i].judge_time_ms;
            if t < point_time {
                break;
            }
            self.process_sections_through(point_time);
            self.process_until(point_time);
            let choice = if self.level_hold {
                self.current_branch
            } else {
                self.evaluate_branch(&self.course.branch_points[i])
            };
            self.branch_choices.push(choice);
            self.current_branch = choice;
            if self.course.branch_points[i]
                .level_hold_branches
                .contains(&choice)
            {
                self.level_hold = true;
            }
            self.rebuild_active();
        }

        self.process_sections_through(t);
        self.process_until(t);
        (self.gogo, self.gogo_start_ms) = self.gogo_state_at(t);

        let seg_end = self
            .course
            .segment_end_times
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let last_chart_time = (self.course.chart_end_time_ms)
            .max(if seg_end.is_finite() { seg_end } else { 0.0 })
            .max(self.active_chart_end_ms);
        if t >= last_chart_time + 1500.0 {
            self.finished = true;
        }
    }

    fn process_sections_through(&mut self, t: f64) {
        if !self.course.section_events.is_empty() {
            // Branch-local SECTION events share one timeline, but only become
            // active after that segment's branch choice is known. Do not
            // consume inactive events permanently while resolving a branch.
            for index in 0..self.course.section_events.len() {
                if self.applied_section_events.get(index).copied() == Some(true) {
                    continue;
                }
                let event = self.course.section_events[index].clone();
                if event.time_ms > t {
                    continue;
                }
                if self.is_branch_event_active(event.branch, event.segment_index) {
                    self.reset_branch_metrics();
                    if let Some(flag) = self.applied_section_events.get_mut(index) {
                        *flag = true;
                    }
                }
            }
            self.section_idx = self
                .course
                .section_events
                .iter()
                .rposition(|e| e.time_ms <= t)
                .map_or(0, |p| p + 1);
            return;
        }
        while self.section_idx < self.course.section_times.len()
            && self.course.section_times[self.section_idx] <= t
        {
            self.reset_branch_metrics();
            self.section_idx += 1;
        }
    }

    /// Presentation may use the audio playhead while judgement waits for input delivery.
    pub fn gogo_state_at(&self, t: f64) -> (bool, Option<f64>) {
        let mut active = false;
        let mut start: Option<f64> = None;
        for range in &self.course.gogo_ranges {
            if range.start <= t && self.is_branch_event_active(range.branch, range.segment_index) {
                active |= t < range.end;
                start = Some(start.map_or(range.start, |previous| previous.max(range.start)));
            }
        }
        (active, start)
    }

    fn process_level_holds_through(&mut self, t: f64) {
        while self.level_hold_idx < self.course.level_hold_times.len()
            && self.course.level_hold_times[self.level_hold_idx] <= t
        {
            self.level_hold = true;
            self.level_hold_idx += 1;
        }
    }

    /// Process autoplay, expired notes and roll state without evaluating branches.
    fn process_until(&mut self, t: f64) {
        self.now_ms = t;
        // rebuild_active sorts by song time. Future notes cannot be hit by
        // autoplay or expire yet; do not clone/scan the entire remaining chart
        // on every audio burst (240 frames / 5 ms on Android device).
        let due_end = self.active_notes.partition_point(|note| note.time_ms <= t);
        let judged_time = t + self.settings.input_offset_ms;
        if judged_time.is_finite() {
            let wait_ms = self.multi_hit_wait_ms();
            self.pending_multi_hits
                .retain(|_, pending| judged_time - pending.first_judge_time_ms < wait_ms);
        }
        if self.settings.auto_play {
            for i in self.pending_from..due_end {
                if self.note_state[i] != NoteState::Pending {
                    continue;
                }
                let n = self.active_notes[i].clone();
                if n.is_judgeable() && n.time_ms <= t {
                    self.judge_note(i, Judge::Perfect, n.time_ms, true, false);
                } else if n.kind.is_roll() {
                    self.autoplay_roll(i, t);
                } else if n.kind == NoteType::Adlib && n.time_ms <= t {
                    self.register_adlib(i, n.time_ms);
                } else if n.kind == NoteType::Mine && n.time_ms <= t {
                    self.register_mine_avoid(i);
                }
            }
        }

        let bad_window = self.windows.2;
        for i in self.pending_from..due_end {
            if self.finished {
                break; // a tower abort or hard-gauge death stops the run mid-frame
            }
            if self.note_state[i] != NoteState::Pending {
                continue;
            }
            let n = self.active_notes[i].clone();
            if self.pending_multi_hits.contains_key(&Self::key_of(&n)) {
                continue;
            }
            if n.is_judgeable() && t > n.time_ms + bad_window {
                self.judge_note(i, Judge::Bad, t, false, true);
            } else if n.kind == NoteType::Adlib && t > n.time_ms + bad_window {
                self.mark_done(i);
            } else if n.kind == NoteType::Mine && t > n.time_ms + bad_window {
                self.register_mine_avoid(i);
            } else if n.kind.is_roll() && !self.settings.auto_play && t > n.end_time_ms {
                self.finish_roll(i);
            }
        }
        self.advance_pending();
    }

    fn autoplay_roll(&mut self, idx: usize, t: f64) {
        let n = self.active_notes[idx].clone();
        if t < n.time_ms {
            return;
        }
        let key = Self::key_of(&n);
        let previous = self.roll_hits.get(&key).copied().unwrap_or(0);
        let (start,baseline)=*self.autoplay_roll_anchors.entry(key)
            .or_insert((n.time_ms.max(self.autoplay_started_ms),previous));
        if t<start {return;}
        let duration = (n.end_time_ms - start).max(1.0);
        if n.kind.is_balloon() && n.balloon_hits <= 0 {
            if t >= n.end_time_ms {
                self.finish_roll(idx);
            }
            return;
        }
        let target = if n.kind.is_balloon() {
            (n.balloon_hits as i64).max(1)
        } else {
            baseline+autoplay_regular_roll_budget(duration)
        };
        if previous >= target {
            if n.kind.is_balloon() {
                self.pop_roll(idx);
            } else if t >= n.end_time_ms {
                self.finish_roll(idx);
            }
            return;
        }

        let step = if n.kind.is_balloon() {
            duration / (target-baseline).max(1) as f64
        } else {
            AUTOPLAY_ROLL_INTERVAL_MS
        };
        let until = t.min(n.end_time_ms - 0.000001);
        let desired = baseline+(((until - start) / step).floor() as i64 + 1).clamp(0, target-baseline);
        let mut hits = previous;
        while hits < desired {
            let event_time = start + (hits-baseline) as f64 * step;
            if !self.register_roll_hit(idx, event_time, true) {
                break;
            }
            hits += 1;
        }

        if n.kind.is_balloon() && hits >= target {
            self.pop_roll(idx);
        } else if t >= n.end_time_ms {
            self.finish_roll(idx);
        }
    }

    fn register_roll_hit(&mut self, idx: usize, event_time: f64, don: bool) -> bool {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return false;
        }
        let n = self.active_notes[idx].clone();
        let key = Self::key_of(&n);
        *self.roll_hits.entry(key).or_insert(0) += 1;
        self.count_roll_hits += 1;
        self.bm_roll += 1;
        let is_big_for_branch = n.kind.big() || n.kind == NoteType::Kusudama;
        if is_big_for_branch {
            self.bm_big_roll += 1;
        }
        if n.kind.is_balloon() {
            self.bm_balloon += 1;
            if is_big_for_branch {
                self.bm_big_balloon += 1;
            }
        }
        let level = (self.roll_effect_level(key, event_time) + 10).min(100);
        self.roll_effects.insert(key, (level, event_time));
        self.manual_roll_last_hit.insert(key, event_time);
        let hits = self.roll_hits[&key];
        let points = if self.settings.scoring.is_some_and(|rules| !rules.legacy_roll) ||
            (self.settings.scoring.is_none() && self.settings.shinuchi_mode) {
            100
        } else if n.kind.is_balloon() {
            if hits >= n.balloon_hits as i64 {
                0
            } else {
                300
            }
        } else if self.settings.scoring.is_none() && self.course.score_mode <= 1 {
            if n.kind.big() {
                360
            } else {
                300
            }
        } else if n.kind.big() {
            200
        } else {
            100
        };
        let points = if self.settings.scoring.is_none() && self.shinuchi_score_per_note > 0 {
            points
        } else {
            self.apply_gogo(points as f64, n.gogo) as i64
        };
        let points = self.add_score(points);
        self.active_roll_key = Some(key);
        self.push_judge_event(JudgeEvent {
            combo: self.combo,
            time_ms: event_time,
            kind: n.kind,
            judge: None,
            missed: false,
            roll: true,
            note_id: n.id,
            input_don: don,
            roll_hits: hits,
            balloon_total: n.balloon_hits,
            balloon_result: None,
            big_input: n.kind.big(),
            score_delta: points,
        });
        true
    }

    fn pop_roll(&mut self, idx: usize) {
        if idx >= self.active_notes.len() {
            return;
        }
        let n = self.active_notes[idx].clone();
        let key = Self::key_of(&n);
        if self.popped_rolls.insert(key) {
            self.balloon_pop_count += 1;
            for events in [&mut self.judge_events, &mut self.dan_result_events] {
                if let Some(event) = events
                    .iter_mut()
                    .rev()
                    .find(|event| event.note_id == n.id && event.roll)
                {
                    event.balloon_result = Some(true);
                }
            }
            if n.kind == NoteType::FuseRoll {
                self.count_mine_avoid += 1;
            }
            let bonus_points = if self.settings.scoring.map_or(!self.settings.shinuchi_mode, |rules| rules.legacy_roll) {
                let hit_time = self.judge_events.iter().rev().find(|event| event.note_id == n.id && event.roll)
                    .map_or(self.now_ms, |event| event.time_ms);
                // CTja's default kusudama bonus border is 60% of the roll duration.
                let late_kusudama = self.settings.scoring.is_some() && n.kind == NoteType::Kusudama &&
                    hit_time >= n.time_ms + (n.end_time_ms - n.time_ms) * 0.6;
                let bonus = if late_kusudama { 1000.0 } else { 5000.0 };
                self.apply_gogo(bonus, n.gogo) as i64
            } else {
                0
            };
            let bonus_points = self.add_score(bonus_points);
            for events in [&mut self.judge_events, &mut self.dan_result_events] {
                if let Some(event) = events
                    .iter_mut()
                    .rev()
                    .find(|event| event.note_id == n.id && event.roll)
                {
                    event.score_delta = event.score_delta.saturating_add(bonus_points);
                }
            }
        }
        self.mark_done(idx);
        if self.active_roll_key == Some(key) {
            self.active_roll_key = None;
        }
    }

    fn finish_roll(&mut self, idx: usize) {
        if idx >= self.active_notes.len() {
            return;
        }
        let n = self.active_notes[idx].clone();
        let key = Self::key_of(&n);
        if n.kind.is_balloon() && !self.popped_rolls.contains(&key) {
            self.push_judge_event(JudgeEvent {
            combo: self.combo,
                time_ms: n.end_time_ms,
                kind: n.kind,
                judge: None,
                missed: false,
                roll: false,
                note_id: n.id,
                input_don: true,
                roll_hits: self.roll_hits.get(&key).copied().unwrap_or(0),
                balloon_total: n.balloon_hits,
                balloon_result: Some(false),
                big_input: false,
                score_delta: 0,
            });
        }
        if n.kind == NoteType::FuseRoll && !self.popped_rolls.contains(&key) {
            // OpenTaiko treats an unbroken fuse roll as a mine, not as an
            // ordinary balloon miss. It also breaks the combo and damages
            // the soul gauge without inflating the ordinary BAD count.
            self.count_mine += 1;
            self.combo = 0;
            let branch = n.branch;
            self.change_gauge(self.mine_damage(branch));
            self.last_judge = Some(Judge::Bad);
            self.last_judge_time = self.now_ms;
            if self.course.course.is_dan() {
                self.dan_result_events.push(JudgeEvent {
                    combo: self.combo,
                    time_ms: n.time_ms,
                    kind: n.kind,
                    judge: None,
                    missed: false,
                    roll: false,
                    note_id: n.id,
                    input_don: false,
                    roll_hits: 0,
                    balloon_total: n.balloon_hits,
                    balloon_result: Some(false),
                    big_input: false,
                    score_delta: 0,
                });
            }
        }
        self.mark_done(idx);
        if self.active_roll_key == Some(key) {
            self.active_roll_key = None;
        }
    }

    fn register_adlib(&mut self, idx: usize, event_time: f64) {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        let note = self.active_notes[idx].clone();
        self.count_adlib += 1;
        self.push_judge_event(JudgeEvent {
            combo: self.combo,
            time_ms: event_time,
            kind: NoteType::Adlib,
            judge: None,
            missed: false,
            roll: false,
            note_id: note.id,
            input_don: true,
            roll_hits: 0,
            balloon_total: 0,
            balloon_result: None,
            big_input: false,
            score_delta: 0,
        });
        self.mark_done(idx);
    }

    fn register_mine_avoid(&mut self, idx: usize) {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        self.count_mine_avoid += 1;
        self.mark_done(idx);
    }

    fn mark_done(&mut self, idx: usize) {
        if idx >= self.note_state.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        self.pending_multi_hits
            .remove(&Self::key_of(&self.active_notes[idx]));
        self.note_state[idx] = NoteState::Done;
        self.state_by_key
            .insert(Self::key_of(&self.active_notes[idx]), NoteState::Done);
    }

    fn advance_pending(&mut self) {
        while self.pending_from < self.note_state.len()
            && self.note_state[self.pending_from] != NoteState::Pending
        {
            self.pending_from += 1;
        }
    }

    fn judge_note(&mut self, idx: usize, judge: Judge, event_time: f64, big_input: bool, missed: bool) {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        let n = self.active_notes[idx].clone();
        match judge {
            Judge::Perfect => {
                self.count_perfect += 1;
                self.combo += 1;
                self.bm_great += 1;
                if n.kind.big() {
                    self.bm_big_great += 1;
                }
            }
            Judge::Good => {
                self.count_good += 1;
                self.combo += 1;
                self.bm_good += 1;
                if n.kind.big() {
                    self.bm_big_good += 1;
                }
            }
            Judge::Bad => {
                self.count_bad += 1;
                self.combo = 0;
                self.bm_bad += 1;
                if n.kind.big() {
                    self.bm_big_bad += 1;
                }
            }
        }
        self.max_combo = self.max_combo.max(self.combo);
        let score_delta = if judge != Judge::Bad {
            self.judge_score(judge, &n, self.combo, big_input)
        } else {
            0
        };
        let score_delta = self.add_score(score_delta);
        let branch = n.branch;
        self.update_gauge(judge, branch);
        if judge == Judge::Bad {
            self.tower_damage(event_time);
        }
        self.last_judge = Some(judge);
        self.last_judge_time = event_time;
        self.push_judge_event(JudgeEvent {
            combo: self.combo,
            time_ms: event_time,
            kind: n.kind,
            judge: Some(judge),
            missed,
            roll: false,
            note_id: n.id,
            input_don: matches!(n.kind, NoteType::Don | NoteType::DonBig | NoteType::DonHand),
            roll_hits: 0,
            balloon_total: 0,
            balloon_result: None,
            big_input,
            score_delta,
        });
        self.mark_done(idx);
    }

    // ---- Tower mode: each 不可 costs one life; zero lives aborts the climb ----

    fn tower_damage(&mut self, event_time_ms: f64) {
        if !self.course.course.is_tower() || self.tower_lives <= 0 {
            return;
        }
        self.tower_lives -= 1;
        self.tower_last_damage_ms = Some(event_time_ms);
        if self.tower_lives <= 0 {
            self.tower_failed = true;
            self.finished = true; // CFloorManagement: 0 lives => EStageAbort.FailedStop
        }
    }

    fn init_tower_lives(&mut self) {
        // CTja default: a missing or non-positive LIFE header means 5 lives.
        self.tower_lives_max = match self.course.tower_lives {
            Some(l) if l > 0 => l as i64,
            _ => 5,
        };
        self.tower_lives = self.tower_lives_max;
        self.tower_failed = false;
        self.tower_last_damage_ms = None;
    }

    fn update_gauge(&mut self, judge: Judge, branch: i32) {
        match self.course.gauge_type {
            GaugeType::Normal => {
                let unit = self.raw_gauge_unit(branch);
                let delta = match judge {
                    Judge::Perfect => unit,
                    Judge::Good => 0.5 * unit,
                    Judge::Bad => -0.625 * unit * if self.course.level <= 8 { 1.0 } else { 3.2 },
                };
                self.change_gauge(round_gauge_delta(delta, self.course.gauge_increase_mode));
            }
            GaugeType::Hard | GaugeType::Extreme => {
                let unit = self.raw_gauge_unit(branch);
                match judge {
                    Judge::Perfect => {
                        self.change_gauge(round_gauge_delta(unit, self.course.gauge_increase_mode))
                    }
                    Judge::Good => self.change_gauge(round_gauge_delta(
                        0.5 * unit,
                        self.course.gauge_increase_mode,
                    )),
                    Judge::Bad => self.change_gauge(-hard_gauge_miss_damage(
                        self.course.course.index,
                        self.course.level,
                    )),
                }
            }
        }
    }

    /// OpenTaiko-style score ladders for the three TJA score modes.
    fn judge_score(&self, judge: Judge, n: &TjaNote, combo: i64, big_input: bool) -> i64 {
        if let Some(rules) = self.settings.scoring {
            let base = if rules.combo_bonus {
                let step = match combo { c if c < 10 => 0, c if c < 30 => 1, c if c < 50 => 2, c if c < 100 => 4, _ => 8 };
                (self.course.score_init as i64 + self.course.score_diff as i64 * step) / 10 * 10
            } else { self.shinuchi_score_per_note.max(10) };
            // AC15.2+ truncates 可 and GoGo before applying the big-note multiplier.
            let quality = if judge == Judge::Good { base / 20 * 10 } else { base };
            let gogo = self.apply_gogo(quality as f64, n.gogo) as i64 / 10 * 10;
            let normal = gogo * if rules.big_bonus && n.kind.big() && big_input { 2 } else { 1 };
            return normal + if rules.combo_bonus && combo > 0 && combo % 100 == 0 { 10_000 } else { 0 };
        }
        if self.shinuchi_score_per_note > 0 {
            return if judge == Judge::Perfect {
                self.shinuchi_score_per_note
            } else {
                // OpenTaiko: `(nAddScore / 20) * 10` for 可 in Shinuchi.
                (self.shinuchi_score_per_note / 20) * 10
            };
        }
        let base = match self.course.score_mode {
            0 => {
                if combo < 200 {
                    1000.0
                } else {
                    2000.0
                }
            }
            2 => {
                let multiplier: f64 = match combo {
                    c if c < 10 => 0.0,
                    c if c < 30 => 1.0,
                    c if c < 50 => 2.0,
                    c if c < 100 => 4.0,
                    _ => 8.0,
                };
                self.course.score_init as f64 + self.course.score_diff as f64 * multiplier
            }
            _ => {
                (self.course.score_init as i64
                    + self.course.score_diff as i64 * (combo / 10).min(10)) as f64
            }
        };
        let quality = if judge == Judge::Good { 0.5 } else { 1.0 };
        let multiplier = quality * if n.kind.big() { 2.0 } else { 1.0 };
        let value = self.apply_gogo(base * multiplier, n.gogo);
        let rounded = if self.course.score_mode == 1 || self.course.score_mode == 2 {
            (value / 10.0).floor() * 10.0
        } else {
            value.floor()
        };
        rounded as i64
    }

    fn apply_gogo(&self, value: f64, active: bool) -> f64 {
        if active && self.settings.scoring.is_none_or(|rules| rules.gogo_bonus) {
            value * 1.2
        } else {
            value
        }
    }

    fn add_score(&mut self, value: i64) -> i64 {
        let factor = self
            .settings
            .score_multiplier
            .filter(|value| value.is_finite())
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let value = if factor == 1.0 {
            value.max(0)
        } else {
            (value.max(0) as f64 * factor) as i64
        };
        self.score += value;
        value
    }

    /// Player hit. Returns a judgement for ordinary notes; roll ticks return None.
    pub fn tap(&mut self, t: f64, don: bool) -> Option<Judge> {
        self.tap_with_hand(t, don, false)
    }

    /// Timestamped input with the physical hand retained for optional big-note judging.
    pub fn tap_with_hand(&mut self, t: f64, don: bool, right_hand: bool) -> Option<Judge> {
        if self.settings.auto_play {
            return None;
        }
        self.update(t);
        if self.finished {
            return None;
        }
        let judge_time = t + self.settings.input_offset_ms;
        let bad_window = self.windows.2;

        // OpenTaiko treats G/Kadon as a red+blue two-hit swap even when
        // BigNotesJudge is disabled. With that option enabled, big notes pair
        // opposite hands on one side. The first hit's timestamp sets judgement.
        let multi_hit_wait_ms = self.multi_hit_wait_ms();
        let pending_pair = self
            .pending_multi_hits
            .iter()
            .filter(|(_, pending)| {
                pending.rule.accepts_second(
                    pending.first_don,
                    pending.first_right_hand,
                    don,
                    right_hand,
                ) && judge_time - pending.first_judge_time_ms < multi_hit_wait_ms
            })
            .map(|(&note_id, &pending)| (note_id, pending))
            .min_by_key(|(note_id, _)| *note_id);
        if let Some((note_id, pending)) = pending_pair {
            let matching_index = self.active_notes.iter().position(|note| {
                Self::key_of(note) == note_id
                    && match pending.rule {
                        MultiHitRule::KadonOppositeSide => note.kind == NoteType::Kadon,
                        MultiHitRule::BigNoteOppositeHand => {
                            note.kind.big() && !note.kind.is_roll()
                        }
                    }
            });
            self.pending_multi_hits.remove(&note_id);
            if let Some(idx) =
                matching_index.filter(|&idx| self.note_state[idx] == NoteState::Pending)
            {
                let note_time = self.active_notes[idx].time_ms;
                let judge = self.judge_from_dt((note_time - pending.first_judge_time_ms).abs());
                self.judge_note(idx, judge, pending.first_audio_time_ms, true, false);
                self.advance_pending();
                return Some(judge);
            }
        }

        // Continue the roll already under the player's stick before looking for a chip.
        let active_idx = self.active_roll_key.and_then(|key| {
            self.active_notes
                .iter()
                .position(|n| Self::key_of(n) == key)
        });
        if let Some(idx) = active_idx {
            if self.note_state[idx] == NoteState::Pending {
                let n = self.active_notes[idx].clone();
                if judge_time >= n.time_ms && judge_time < n.end_time_ms {
                    if !n.kind.is_balloon() || don {
                        self.register_roll_hit(idx, judge_time, don);
                        let hits = self.roll_hits.get(&Self::key_of(&n)).copied().unwrap_or(0);
                        if n.kind.is_balloon() && hits >= n.balloon_hits as i64 {
                            self.pop_roll(idx);
                        }
                    }
                    return None;
                }
                self.active_roll_key = None;
            }
        }

        // A roll can be entered by the first tap anywhere in its active interval.
        let mut i = self.pending_from;
        while i < self.active_notes.len() {
            let n = self.active_notes[i].clone();
            if n.time_ms > judge_time {
                break;
            }
            if self.note_state[i] == NoteState::Pending
                && n.kind.is_roll()
                && (!n.kind.is_balloon() || don)
                && judge_time < n.end_time_ms
            {
                let key = Self::key_of(&n);
                self.active_roll_key = Some(key);
                self.manual_roll_last_hit.insert(key, judge_time);
                self.register_roll_hit(i, judge_time, don);
                let hits = self.roll_hits.get(&key).copied().unwrap_or(0);
                if n.kind.is_balloon() && hits >= n.balloon_hits as i64 {
                    self.pop_roll(i);
                }
                return None;
            }
            i += 1;
        }

        let mut best_idx: i64 = -1;
        let mut best_dt = f64::MAX;
        let mut best_priority = (true, true, usize::MAX);
        for i in self.pending_from..self.active_notes.len() {
            let n = &self.active_notes[i];
            if n.time_ms > judge_time + bad_window {
                break;
            }
            if self.note_state[i] != NoteState::Pending || !n.is_judgeable() {
                continue;
            }
            if self.pending_multi_hits.contains_key(&Self::key_of(n)) {
                continue;
            }
            if !Self::matches_side(n, don) {
                continue;
            }
            let dt = (n.time_ms - judge_time).abs();
            let priority = (dt > self.windows.1, n.time_ms > judge_time, i);
            if dt <= bad_window && (if self.settings.judge_nearest { dt < best_dt } else { priority < best_priority }) {
                best_idx = i as i64;
                best_dt = dt;
                best_priority = priority;
            }
        }
        if best_idx >= 0 {
            let idx = best_idx as usize;
            let judge = self.judge_from_dt(best_dt);
            let note = &self.active_notes[idx];
            let multi_hit_rule = if note.kind == NoteType::Kadon {
                Some(MultiHitRule::KadonOppositeSide)
            } else if self.settings.judge_big_notes && note.kind.big() && !note.kind.is_roll() {
                Some(MultiHitRule::BigNoteOppositeHand)
            } else {
                None
            };
            if let Some(rule) = multi_hit_rule.filter(|_| judge != Judge::Bad) {
                let key = Self::key_of(note);
                self.pending_multi_hits.insert(
                    key,
                    PendingMultiHit {
                        first_audio_time_ms: t,
                        first_judge_time_ms: judge_time,
                        first_don: don,
                        first_right_hand: right_hand,
                        rule,
                    },
                );
                return None;
            }
            self.judge_note(idx, judge, t, !self.settings.judge_big_notes, false);
            return Some(judge);
        }

        // Mines are hit-detectable but do not add to the bad counter.
        for i in self.pending_from..self.active_notes.len() {
            let n = self.active_notes[i].clone();
            if n.time_ms > judge_time + bad_window {
                break;
            }
            if self.note_state[i] == NoteState::Pending
                && n.kind == NoteType::Mine
                && (n.time_ms - judge_time).abs() <= bad_window
            {
                self.mark_done(i);
                self.count_mine += 1;
                self.combo = 0;
                let branch = n.branch;
                self.change_gauge(self.mine_damage(branch));
                self.last_judge = Some(Judge::Bad);
                self.last_judge_time = t;
                self.push_judge_event(JudgeEvent {
            combo: self.combo,
                        time_ms: t,
                        kind: n.kind,
                        judge: None,
                        missed: false,
                        roll: false,
                        note_id: n.id,
                        input_don: false,
                        roll_hits: 0,
                        balloon_total: 0,
                        balloon_result: None,
                        big_input: false,
                        score_delta: 0,
                    });
                return Some(Judge::Bad);
            }
        }
        // ADLIBs are nearest-judged and accept either drum side, but do not
        // consume a normal note's judgement or break its combo.
        for i in self.pending_from..self.active_notes.len() {
            let n = self.active_notes[i].clone();
            if n.time_ms > judge_time + bad_window {
                break;
            }
            if self.note_state[i] == NoteState::Pending
                && n.kind == NoteType::Adlib
                && (n.time_ms - judge_time).abs() <= bad_window
            {
                self.register_adlib(i, t);
                return None;
            }
        }
        self.advance_pending();
        None
    }

    fn matches_side(n: &TjaNote, don: bool) -> bool {
        match n.kind {
            NoteType::Don | NoteType::DonBig | NoteType::DonHand => don,
            NoteType::Kat | NoteType::KatBig | NoteType::KatHand => !don,
            NoteType::Kadon => true,
            _ => true,
        }
    }

    fn judge_from_dt(&self, dt: f64) -> Judge {
        if dt <= self.windows.0 {
            Judge::Perfect
        } else if dt <= self.windows.1 {
            if self.settings.justice == 1 {
                Judge::Bad
            } else {
                Judge::Good
            }
        } else {
            if self.settings.justice == 2 {
                Judge::Good
            } else {
                Judge::Bad
            }
        }
    }

    fn evaluate_branch(&self, point: &crate::model::BranchPoint) -> i32 {
        if let Some(branch) = self.training_branch { return branch; }
        if point.cond_type.trim().is_empty() {
            return self.current_branch;
        }
        let use_big = point.big_only;
        let use_regular = point.regular_only;
        let selected = |total: i64, big: i64| -> i64 {
            if use_big {
                big
            } else if use_regular {
                (total - big).max(0)
            } else {
                total
            }
        };
        let great = selected(self.bm_great, self.bm_big_great);
        let good = selected(self.bm_good, self.bm_big_good);
        let bad = selected(self.bm_bad, self.bm_big_bad);
        let judged = great + good + bad;
        let accuracy = if judged == 0 {
            0.0
        } else {
            (great as f64 + good as f64 * 0.5) / judged as f64 * 100.0
        };
        let perfect_percent = if judged == 0 {
            0.0
        } else {
            great as f64 / judged as f64 * 100.0
        };
        let value = match point.cond_type.to_ascii_lowercase().as_str() {
            "p" => accuracy,
            "pp" => perfect_percent,
            "jb" => bad as f64,
            "r" => selected(self.bm_roll, self.bm_big_roll) as f64,
            "rb" => selected(self.bm_balloon, self.bm_big_balloon) as f64,
            "s" => (self.score as f64).max(0.0),
            "d" | "jp" => great as f64,
            "jg" => good as f64,
            _ => return self.current_branch,
        };
        let n = point.threshold_normal;
        let e = point.threshold_expert;
        if !point.less_than {
            if value >= e {
                2
            } else if value >= n {
                1
            } else {
                0
            }
        } else if value < e {
            2
        } else if value < n {
            1
        } else {
            0
        }
    }

    fn reset_branch_metrics(&mut self) {
        self.bm_great = 0;
        self.bm_good = 0;
        self.bm_bad = 0;
        self.bm_roll = 0;
        self.bm_balloon = 0;
        self.bm_big_great = 0;
        self.bm_big_good = 0;
        self.bm_big_bad = 0;
        self.bm_big_roll = 0;
        self.bm_big_balloon = 0;
    }

    /// Marks a #SECTION point (metrics reset).
    pub fn section(&mut self, t: f64) {
        self.process_sections_through(t);
    }

    /// Note state at `idx` for rendering (DONE past the end, like the oracle).
    pub fn state_of(&self, idx: usize) -> NoteState {
        self.note_state.get(idx).copied().unwrap_or(NoteState::Done)
    }

    pub fn is_waiting_for_multi_hit(&self, note_id: u32) -> bool {
        self.pending_multi_hits.contains_key(&note_id)
    }

    pub fn note_at(&self, idx: usize) -> &TjaNote {
        &self.active_notes[idx]
    }

    pub fn active_notes(&self) -> &[TjaNote] {
        &self.active_notes
    }

    /// Indices of visible notes in [from, to] (renderer helper).
    pub fn visible_note_indices(&self, from_ms: f64, to_ms: f64) -> Vec<usize> {
        let mut out = Vec::new();
        for i in self.visible_note_range(from_ms, to_ms) {
            out.push(i);
        }
        out
    }

    /// Allocation-free renderer view of the same interval as
    /// `visible_note_indices`. Sorted heads and prefix maximum tail times
    /// give both bounds in logarithmic time, including completed long notes.
    pub fn visible_note_range(&self, from_ms: f64, to_ms: f64) -> std::ops::Range<usize> {
        // Display lifetime is independent of judgement state. A completed
        // roll's tail can remain onscreen after many later heads were judged.
        let start = self.active_end_prefix.partition_point(|end| *end < from_ms);
        let end = self.active_notes.partition_point(|note| note.time_ms <= to_ms);
        start.min(end)..end
    }

    pub fn roll_hits_of(&self, idx: usize) -> i64 {
        self.active_notes
            .get(idx)
            .map(|n| *self.roll_hits.get(&Self::key_of(n)).unwrap_or(&0))
            .unwrap_or(0)
    }

    fn is_cleared(&self) -> bool {
        if self.course.course.is_tower() {
            !self.tower_failed
        } else if self.course.gauge_type == GaugeType::Normal {
            self.gauge >= clear_gauge_threshold(self.course.course.index, self.course.level)
        } else if self.course.gauge_type == GaugeType::Hard {
            self.gauge > 0.0
        } else {
            let total = (self.course.total_notes() as i64).max(1);
            let kill_zone = clear_gauge_threshold(self.course.course.index, self.course.level)
                * ((self.count_perfect as f64 / total as f64).clamp(0.0, 1.0));
            self.gauge > kill_zone
        }
    }

    pub fn result(&self) -> PlayResultTja {
        let exam_results = self.dan_exam_results();
        PlayResultTja {
            score: self.score,
            rank_ceiling: self.rank_ceiling,
            perfect: self.count_perfect,
            good: self.count_good,
            bad: self.count_bad,
            roll_hits: self.count_roll_hits,
            mine: self.count_mine,
            mine_avoid: self.count_mine_avoid,
            max_combo: self.max_combo,
            gauge: self.gauge,
            cleared: self.is_cleared(),
            total_notes: self.total_judge_notes as i64,
            branch: self.current_branch,
            full_combo: self.count_bad == 0 && self.count_mine == 0,
            all_perfect: self.count_bad == 0
                && self.count_mine == 0
                && self.count_good == 0
                && self.count_perfect == self.total_judge_notes as i64,
            dan_song_results: self.dan_song_results(),
            dan_exam_results: exam_results.clone(),
            dan_failed_segment: self.dan_failure_segment,
            dan_failure_song_title: if self.dan_failure_segment >= 0 {
                self.course
                    .dan_songs
                    .get(self.dan_failure_segment as usize)
                    .map(|s| s.title.clone())
            } else {
                None
            },
            dan_overall_status: Self::dan_overall_status(
                self.course.course.is_dan(),
                self.dan_failure_segment,
                &exam_results,
            ),
            tower_failed: self.tower_failed,
            tower_lives_remaining: if self.course.course.is_tower() {
                self.tower_lives
            } else {
                -1
            },
            tower_lives_max: if self.course.course.is_tower() {
                self.tower_lives_max
            } else {
                -1
            },
        }
    }

    /// Live counter snapshot for in-game dan exam displays.
    pub fn dan_counters(&self) -> DanCounters {
        DanCounters {
            gauge: self.gauge,
            score: self.score,
            perfect: self.count_perfect,
            good: self.count_good,
            bad: self.count_bad,
            roll_hits: self.count_roll_hits,
            adlib: self.count_adlib,
            mine: self.count_mine,
            max_combo: self.max_combo,
            total_notes: self.total_judge_notes as i64,
            combo: self.combo,
        }
    }

    fn dan_individual_exam(&self, exam: &DanExam) -> bool {
        let (Some(first), Some(last)) =
            (self.course.dan_songs.first(), self.course.dan_songs.last())
        else {
            return false;
        };
        first
            .exams
            .iter()
            .any(|candidate| candidate.slot == exam.slot)
            && last
                .exams
                .iter()
                .any(|candidate| candidate.slot == exam.slot)
    }

    fn dan_segment_counters(&self, segment: usize) -> DanCounters {
        let Some(song) = self.course.dan_songs.get(segment) else {
            return self.dan_counters();
        };
        let mut counters = DanCounters {
            gauge: self.gauge,
            total_notes: self
                .active_notes
                .iter()
                .filter(|note| {
                    note.is_judgeable()
                        && note.time_ms >= song.start_time_ms
                        && note.time_ms < song.end_time_ms
                })
                .count() as i64,
            ..DanCounters::default()
        };
        let mut combo = 0;
        for event in self
            .dan_result_events
            .iter()
            .filter(|event| event.time_ms >= song.start_time_ms && event.time_ms < song.end_time_ms)
        {
            counters.score = counters.score.saturating_add(event.score_delta);
            if event.roll {
                counters.roll_hits += 1;
            }
            if event.kind == NoteType::Adlib && !event.roll {
                counters.adlib += 1;
            }
            if event.kind == NoteType::Mine
                || (event.kind == NoteType::FuseRoll && event.balloon_result == Some(false))
            {
                counters.mine += 1;
                combo = 0;
            }
            match event.judge {
                Some(Judge::Perfect) => {
                    counters.perfect += 1;
                    combo += 1;
                    counters.max_combo = counters.max_combo.max(combo);
                }
                Some(Judge::Good) => {
                    counters.good += 1;
                    combo += 1;
                    counters.max_combo = counters.max_combo.max(combo);
                }
                Some(Judge::Bad) => {
                    counters.bad += 1;
                    combo = 0;
                }
                None => {}
            }
        }
        counters.combo = combo;
        counters
    }

    fn dan_segment_pending_judgeable(&self, segment: usize) -> i64 {
        let Some(song) = self.course.dan_songs.get(segment) else {
            return 0;
        };
        self.active_notes
            .iter()
            .zip(&self.note_state)
            .filter(|(note, state)| {
                **state == NoteState::Pending
                    && note.is_judgeable()
                    && note.time_ms >= song.start_time_ms
                    && note.time_ms < song.end_time_ms
            })
            .count() as i64
    }

    fn dan_active_segment(&self) -> Option<usize> {
        self.course
            .dan_songs
            .iter()
            .enumerate()
            .find(|(index, song)| {
                self.now_ms >= song.start_time_ms
                    && (self.now_ms < song.end_time_ms
                        || self
                            .course
                            .dan_songs
                            .get(*index + 1)
                            .is_some_and(|next| self.now_ms < next.start_time_ms))
            })
            .map(|(index, _)| index)
    }

    /// Continuous dan exam judgment (Dan_Cert.cs judgeGeneric/judgeFailure).
    pub fn dan_judge_tick(&mut self) {
        if !self.course.course.is_dan()
            || self.dan_failure_segment >= 0
            || self.course.has_branch
            || self.finished
        {
            return;
        }
        self.init_dan_lives_if_needed();
        let lives_len = self.dan_lives.as_ref().map(|l| l.len()).unwrap_or(0);
        if lives_len == 0 {
            return;
        }
        let active_segment = self.dan_active_segment();
        for live_index in 0..lives_len {
            let (locked, exam, segment) = {
                let live = &self.dan_lives.as_ref().unwrap()[live_index];
                (live.locked, live.exam.clone(), live.segment)
            };
            if locked.is_some()
                || (self.dan_individual_exam(&exam) && active_segment != Some(segment as usize))
            {
                continue;
            }
            let Some(red) = (exam.red_value >= 0).then_some(exam.red_value as f64) else {
                continue;
            };
            let (counters, remaining) = if self.dan_individual_exam(&exam) {
                let segment_index = segment as usize;
                (
                    self.dan_segment_counters(segment_index),
                    self.dan_segment_pending_judgeable(segment_index),
                )
            } else {
                (self.dan_counters(), self.pending_judgeable())
            };
            let value = dan_exam_value(&exam, &counters);
            if exam.less {
                if value > red {
                    self.lock_dan_live(live_index, DanExamStatus::Failure);
                }
            } else if value >= red {
                self.lock_dan_live(live_index, DanExamStatus::Success);
            } else if Self::dan_live_failure_type(exam.kind) {
                let segment_index = self.dan_individual_exam(&exam).then_some(segment as usize);
                let special_remaining = self.dan_pending_exam_notes(exam.kind, segment_index);
                let potential = Self::dan_remaining_potential(
                    exam.kind,
                    &counters,
                    remaining,
                    special_remaining,
                );
                if potential.is_some_and(|potential| potential < red) {
                    self.lock_dan_live(live_index, DanExamStatus::Failure);
                }
            }
        }
    }

    fn lock_dan_live(&mut self, live_index: usize, status: DanExamStatus) {
        if let Some(lives) = self.dan_lives.as_mut() {
            if let Some(live) = lives.get_mut(live_index) {
                live.locked = Some(status);
                if status == DanExamStatus::Failure {
                    self.dan_failure_segment = live.segment;
                    self.finished = true; // the medley aborts like OpenTaiko's 失格
                }
            }
        }
    }

    fn init_dan_lives_if_needed(&mut self) {
        if self.dan_lives.is_some() {
            return;
        }
        let mut lives = Vec::new();
        for (index, song) in self.course.dan_songs.iter().enumerate() {
            for exam in &song.exams {
                lives.push(DanLive {
                    segment: index as i32,
                    exam: exam.clone(),
                    locked: None,
                });
            }
        }
        self.dan_lives = Some(lives);
    }

    /// Types whose failure is monitored live (Dan_Cert judgeFailureEveryTime).
    fn dan_live_failure_type(kind: DanExamType) -> bool {
        !matches!(
            kind,
            DanExamType::Gauge | DanExamType::Score | DanExamType::PercentPerfect
        )
    }

    /// Best-case final value assuming every remaining note helps.
    fn dan_remaining_potential(
        kind: DanExamType,
        counters: &DanCounters,
        remaining: i64,
        special_remaining: i64,
    ) -> Option<f64> {
        match kind {
            DanExamType::Accuracy => {
                let total = counters.total_notes.max(1) as f64;
                Some(
                    ((counters.perfect + remaining) as f64 * 100.0 + counters.good as f64 * 50.0)
                        / total,
                )
            }
            DanExamType::Combo => Some((counters.combo + remaining) as f64),
            DanExamType::Hit if special_remaining == 0 => {
                Some((counters.perfect + counters.good + counters.roll_hits + remaining) as f64)
            }
            DanExamType::Hit => None,
            DanExamType::JudgePerfect => Some((counters.perfect + remaining) as f64),
            DanExamType::JudgeGood => Some((counters.good + remaining) as f64),
            DanExamType::JudgeBad => Some((counters.bad + remaining) as f64),
            DanExamType::JudgeMine => Some((counters.mine + special_remaining) as f64),
            DanExamType::JudgeAlib => Some((counters.adlib + special_remaining) as f64),
            DanExamType::Roll if special_remaining == 0 => Some(counters.roll_hits as f64),
            DanExamType::Roll => None,
            _ => Some(counters.gauge),
        }
    }

    fn dan_pending_exam_notes(&self, kind: DanExamType, segment: Option<usize>) -> i64 {
        let range = segment.and_then(|index| self.course.dan_songs.get(index));
        self.active_notes
            .iter()
            .zip(&self.note_state)
            .filter(|(note, state)| {
                **state == NoteState::Pending
                    && range.is_none_or(|song| {
                        note.time_ms >= song.start_time_ms && note.time_ms < song.end_time_ms
                    })
                    && match kind {
                        DanExamType::Hit | DanExamType::Roll => note.kind.is_roll(),
                        DanExamType::JudgeMine => {
                            matches!(note.kind, NoteType::Mine | NoteType::FuseRoll)
                        }
                        DanExamType::JudgeAlib => note.kind == NoteType::Adlib,
                        _ => false,
                    }
            })
            .count() as i64
    }

    fn pending_judgeable(&self) -> i64 {
        let mut count = 0;
        for i in self.pending_from..self.active_notes.len() {
            if self.note_state[i] == NoteState::Pending && self.active_notes[i].is_judgeable() {
                count += 1;
            }
        }
        count
    }

    /// Final evaluation of every exam slot; continuous locks take precedence.
    fn dan_exam_results(&self) -> Vec<DanExamResult> {
        if !self.course.course.is_dan() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (segment_index, song) in self.course.dan_songs.iter().enumerate() {
            for exam in &song.exams {
                let counters = if self.dan_individual_exam(exam) {
                    self.dan_segment_counters(segment_index)
                } else {
                    self.dan_counters()
                };
                let live = self.dan_lives.as_ref().and_then(|lives| {
                    lives
                        .iter()
                        .find(|l| l.segment == segment_index as i32 && &l.exam == exam)
                });
                let status = live
                    .and_then(|l| l.locked)
                    .unwrap_or_else(|| evaluate_dan_exam(exam, &counters));
                out.push(DanExamResult {
                    exam: exam.clone(),
                    song_index: segment_index,
                    song_title: song.title.clone(),
                    value: dan_exam_value(exam, &counters),
                    status,
                });
            }
        }
        out
    }

    fn dan_song_results(&self) -> Vec<crate::DanSongResult> {
        if !self.course.course.is_dan() {
            return Vec::new();
        }
        self.course
            .dan_songs
            .iter()
            .map(|song| {
                let mut result = crate::DanSongResult {
                    title: song.title.clone(),
                    difficulty: song.difficulty,
                    level: song.level,
                    ..crate::DanSongResult::default()
                };
                let mut combo = 0;
                for event in self.dan_result_events.iter().filter(|event| {
                    event.time_ms >= song.start_time_ms && event.time_ms < song.end_time_ms
                }) {
                    result.score = result.score.saturating_add(event.score_delta);
                    if event.roll {
                        result.roll_hits += 1;
                    }
                    match event.judge {
                        Some(Judge::Perfect) => {
                            result.perfect += 1;
                            combo += 1;
                            result.max_combo = result.max_combo.max(combo);
                        }
                        Some(Judge::Good) => {
                            result.good += 1;
                            combo += 1;
                            result.max_combo = result.max_combo.max(combo);
                        }
                        Some(Judge::Bad) => {
                            result.bad += 1;
                            combo = 0;
                        }
                        None if event.balloon_result == Some(false) => combo = 0,
                        None => {}
                    }
                }
                result
            })
            .collect()
    }

    /// 金合格 / 赤合格 / 失格 for the whole medley; None outside Dan-i.
    fn dan_overall_status(
        is_dan: bool,
        dan_failure_segment: i32,
        rows: &[DanExamResult],
    ) -> Option<DanExamStatus> {
        if !is_dan || rows.is_empty() {
            return None;
        }
        Some(if dan_failure_segment >= 0 {
            DanExamStatus::Failure
        } else if rows
            .iter()
            .all(|r| r.status == DanExamStatus::BetterSuccess)
        {
            DanExamStatus::BetterSuccess
        } else if rows.iter().all(|r| r.status != DanExamStatus::Failure) {
            DanExamStatus::Success
        } else {
            DanExamStatus::Failure
        })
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

// Silence unused warnings for ScrollMode (kept for parity with the oracle).
const _: Option<ScrollMode> = None;

#[allow(non_snake_case)]
mod play_result_alias {
    //! PlayResult lives in model.rs as PlayResultTja to keep the model
    //! self-contained; re-exported here under the canonical engine name.
    pub use crate::model::PlayResultTja as PlayResult;
}
pub use play_result_alias::PlayResult;

#[cfg(test)]
mod tests {
    #[test]
    fn audio_updates_only_process_due_notes_in_a_long_chart() {
        let mut text = String::from("BPM:120\nCOURSE:Oni\n#START\n");
        for _ in 0..10_000 { text.push_str("12,\n"); }
        text.push_str("#END\n");
        let song = parse_min(&text);
        for auto_play in [false, true] {
            let mut engine = GameEngine::new(song.courses[0].clone(), GameSettings { auto_play, ..Default::default() });
            engine.start();
            for frame in 0..200 { engine.update(frame as f64 * 5.0); }
            if auto_play {
                assert_eq!(engine.result().perfect, 1);
            } else {
                assert_eq!(engine.result().bad, 1);
                assert_eq!(engine.tap(1000.0, false), Some(Judge::Perfect));
            }
            assert_eq!(engine.result().good, 0);
            assert_eq!(engine.note_state[2], NoteState::Pending, "future notes remain untouched");
            engine.update(2010.0);
            if auto_play { assert_eq!(engine.result().perfect, 3); }
            else { assert_eq!(engine.result().bad, 1); }
        }
    }

    #[test]
    fn shinuchi_parameters_share_the_gen4_rank_ceiling_and_include_common_master_notes() {
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n111,\n#END");
        let params = ShinuchiScoreParameters::for_course(&song.courses[0]);
        assert_eq!(params.score_per_note,333_340);
        assert_eq!(params.rank_ceiling,1_000_020);
        let mut course = song.courses[0].clone();
        course.has_branch = true;
        course.branch_notes[2] = vec![course.notes.pop().unwrap()];
        assert_eq!(ShinuchiScoreParameters::for_course(&course),params,
            "common notes and master notes form one path");
        let mut engine = GameEngine::new(course,GameSettings { shinuchi_mode:true,..Default::default() });
        engine.start();
        assert_eq!(engine.result().rank_ceiling,params.rank_ceiling);
        assert_eq!(engine.shinuchi_score_per_note,params.score_per_note);
    }

    #[test]
    fn shinuchi_balloon_and_roll_budget_match_integer_chip_duration_and_ceiling() {
        let song = parse_min("BPM:120\nBALLOON:5\nCOURSE:Oni\n#START\n111,\n7008,\n5008,\n#END");
        let params=ShinuchiScoreParameters::for_course(&song.courses[0]);
        // 3 notes, 5 capped balloon hits, 1500ms roll -> 24.9 roll hits.
        // ceil((1M - 500 - 2490)/3/10)*10 = 332340.
        // ceiling = 997020 + 500 + ceil(24.9/10)*1000 = 1000520.
        assert_eq!(params,ShinuchiScoreParameters {score_per_note:332_340,rank_ceiling:1_000_520});
        assert_eq!(crate::score_rank_with_ceiling(1_000_000,params.rank_ceiling),5);
        assert_eq!(crate::score_rank_with_ceiling(1_000_519,params.rank_ceiling),5);
        assert_eq!(crate::score_rank_with_ceiling(1_000_520,params.rank_ceiling),6);
        assert_eq!(crate::score_rank_with_ceiling(499_999,params.rank_ceiling),-1);
        let empty = ShinuchiScoreParameters::for_course(&TjaCourse::default());
        assert_eq!(empty,ShinuchiScoreParameters {score_per_note:1_000_000,rank_ceiling:1_000_000});
    }

    #[test]
    fn gogo_cue_keeps_chart_start_after_a_skipped_short_range_and_resets_on_restart() {
        let mut engine = engine_for("BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n\
            #GOGOSTART\n#DELAY 0.02\n#GOGOEND\n0000,\n#END", GameSettings::default());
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
        let range = |start, branch| crate::TjaRange { start, end: start + 10.0, branch, segment_index: 0 };
        let course = crate::TjaCourse {
            gogo_ranges: vec![range(100.0, -1), range(140.0, 1), range(120.0, 0)],
            chart_end_time_ms: 1000.0, ..Default::default()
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
        let course=song.courses[0].clone();
        assert_eq!(course.tempo_changes.len(),3);
        assert_eq!(course.tempo_changes[0].time_ms,-250.0);
        assert_eq!(course.tempo_changes[1].time_ms,-250.0);
        let last=course.tempo_changes[2].time_ms;
        assert!((last-(750.0+240_000.0/90.0)).abs()<0.000001);
        let engine=super::GameEngine::new(course,super::GameSettings::default());
        assert_eq!(engine.bpm_at(-251.0),120.0);
        assert_eq!(engine.bpm_at(-250.0),90.0);
        assert_eq!(engine.bpm_at(0.0),90.0,"tempo is already active during the delay before all notes");
        assert_eq!(engine.bpm_at(last-0.001),90.0);
        assert_eq!(engine.bpm_at(last),240.0,"a final tempo command needs no following note");
    }

    #[test]
    fn tempo_queries_follow_branch_history_and_do_not_leak_between_courses() {
        let song=crate::parse_with("BPM:120\nCOURSE:Oni\n#START\n0000,\n#BRANCHSTART p,50,80\n#N\n#BPMCHANGE 180\n0000,\n#E\n#BPMCHANGE 240\n0000,\n#M\n#BPMCHANGE 300\n0000,\n#BRANCHEND\n0000,\n#END\nCOURSE:Normal\n#START\n0000,\n#END\n", crate::ParseOptions::new("tempo.tja")).unwrap();
        let course=song.courses.iter().find(|course|course.course==crate::CourseId::parse("Oni")).unwrap().clone();
        assert_eq!(course.tempo_changes.len(),3);
        assert_eq!(course.tempo_changes.iter().map(|event|(event.branch,event.segment_index)).collect::<Vec<_>>(),
            [(0,0),(1,0),(2,0)]);
        for (branch,bpm) in [(0,180.0),(1,240.0),(2,300.0)] {
            let mut engine=super::GameEngine::new(course.clone(),super::GameSettings::default());
            engine.branch_choices.push(branch);
            assert_eq!(engine.bpm_at(1999.0),120.0);
            assert_eq!(engine.bpm_at(2000.0),bpm);
            assert_eq!(engine.bpm_at(5000.0),bpm,"retain the selected historical branch's last tempo");
        }
        let normal=song.courses.iter().find(|course|course.course==crate::CourseId::parse("Normal")).unwrap();
        assert!(normal.tempo_changes.is_empty());
    }

    #[test]
    fn tempo_changes_at_the_embedded_command_boundary() {
        let song=crate::parse_with("BPM:120\nCOURSE:Oni\n#START\n0000\n#BPMCHANGE 240\n0000,\n#END\n", crate::ParseOptions::new("tempo.tja")).unwrap();
        let course=song.courses[0].clone();
        assert_eq!(course.tempo_changes[0].time_ms,1000.0);
        let engine=super::GameEngine::new(course,super::GameSettings::default());
        assert_eq!(engine.bpm_at(999.99),120.0);
        assert_eq!(engine.bpm_at(1000.0),240.0);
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
    use super::*;
    use crate::model::TjaSong;
    use crate::parser::parse_with;
    use crate::parser::ParseOptions;

    fn parse_min(text: &str) -> TjaSong {
        parse_with(text, ParseOptions::new("engine.tja")).expect("parse")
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
    }

    #[test]
    fn taps_score_and_combo_like_the_oracle() {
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
            "COURSE:Dan\nBPM:120\n#START\nEXAM1:jm,1,1\nC,\n#END\n",
            GameSettings::default(),
        );
        assert_eq!(engine.tap(0.0, true), Some(Judge::Bad));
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
        let chart="BPM:120\nCOURSE:Oni\n#START\n5000,\n0008,\n1000,\n#END\n";
        let mut resumed=engine_for(chart,GameSettings::default());
        resumed.training_seek(1000.0,true,0);resumed.update(1001.0);
        assert_eq!(resumed.result().roll_hits,1,"an unfinished roll must survive resume");
        assert_eq!(resumed.result().bad,0);
        let mut live=engine_for(chart,GameSettings::default());
        live.update(1000.0);live.training_live_options(true,None);live.update(1001.0);
        assert_eq!(live.result().roll_hits,1,"turning auto on must not replay earlier roll hits");
        live.update(1071.0);assert_eq!(live.result().roll_hits,2);
        resumed.update(4001.0);assert_eq!(resumed.result().perfect,1);assert_eq!(resumed.result().bad,0);
    }

    #[test]
    fn training_auto_finishes_remaining_balloon_without_a_past_hit_burst() {
        let mut engine=engine_for("BPM:120\nCOURSE:Oni\nBALLOON:8\n#START\n7000,\n0008,\n1000,\n#END\n",GameSettings::default());
        engine.training_seek(1000.0,true,0);engine.update(1001.0);
        assert_eq!(engine.result().roll_hits,1);assert_eq!(engine.balloon_pop_count(),0);
        engine.update(3499.0);assert_eq!(engine.result().roll_hits,8);assert_eq!(engine.balloon_pop_count(),1);
    }

    #[test]
    fn autoplay_regular_roll_budget_matches_reference_frame_cadence() {
        assert_eq!(autoplay_regular_roll_budget(1_108.491), 16);
        assert_eq!(autoplay_regular_roll_budget(825.472), 12);
        assert_eq!(autoplay_regular_roll_budget(259.434), 4);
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
        for (hit, expected) in [(None,0),(Some(60.0),1),(Some(0.0),2)] {
            let mut engine=engine_for(chart,GameSettings::default());
            let point=&engine.course.branch_points[0];
            assert_eq!((point.judge_time_ms,point.time_ms),(2000.0,4000.0));
            assert!(engine.active_notes.iter().any(|n|n.time_ms==4000.0 && n.branch==0));
            if let Some(t)=hit { engine.tap(t,true); }
            engine.update(1999.0);
            assert!(engine.branch_choices.is_empty());
            engine.update(2000.0);
            assert_eq!(engine.branch_choices,[expected]);
            assert!(engine.active_notes.iter().any(|n|n.time_ms==4000.0 && n.branch==expected));
            assert!(!engine.active_notes.iter().any(|n|n.time_ms==4000.0 && n.branch!=expected));
        }
    }

    #[test]
    fn roll_branch_waits_for_the_roll_end() {
        let mut engine=engine_for("BPM:120\nCOURSE:Oni\n#START\n5008,\n#BRANCHSTART r,1,2\n#N\n1,\n#E\n2,\n#M\n3,\n#BRANCHEND\n#END\n",GameSettings::default());
        assert_eq!(engine.course.branch_points[0].judge_time_ms,1500.0);
        engine.tap(1000.0,true); engine.tap(1400.0,true);
        assert!(engine.branch_choices.is_empty());
        engine.update(1500.0);
        assert_eq!(engine.branch_choices,[2]);
    }

    #[test]
    fn mada_saitama_2000_authored_branches_and_levelhold() {
        let chart=crate::decode(include_bytes!("../../difftest/fixtures/real_mada_saitama_2000.tja"));
        let song=parse_min(&chart);
        for course in song.courses.iter().filter(|c| (0..=3).contains(&c.course.index)) {
            for autoplay in [false,true] {
                let mut engine=GameEngine::new(course.clone(),GameSettings{auto_play:autoplay,..Default::default()});
                engine.start();
                let mut t=-3000.0;
                while t<course.chart_end_time_ms+2000.0 {engine.update(t);t+=5.0;}
                assert_eq!(engine.branch_choices,if autoplay {vec![0,2,2]} else {vec![0,0,0]});
                assert_eq!(engine.count_bad==0,autoplay);
                assert!(course.branch_points.iter().all(|p|p.judge_time_ms<=p.time_ms));
                let mut jumped=GameEngine::new(course.clone(),GameSettings{auto_play:autoplay,..Default::default()});
                jumped.start();
                jumped.update(course.chart_end_time_ms+2000.0);
                assert_eq!(jumped.branch_choices,engine.branch_choices,"course {} large jump",course.course.index);
                assert_eq!(jumped.counters(),engine.counters(),"course {} large jump",course.course.index);
            }
        }
    }
}
