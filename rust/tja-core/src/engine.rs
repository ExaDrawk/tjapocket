//! Deterministic chart state machine, ported from Kotlin `GameEngine.kt`.
//! Rendering and audio only observe this struct; all judgement, branch, score,
//! gauge and roll state lives here. `update(audio_time)` + `tap(timestamp)`
//! drive everything; identical chart + identical input stream → identical
//! result (PLAN #10).

use std::collections::{HashMap, HashSet};

use crate::model::{
    evaluate_dan_exam, dan_exam_value, BoomRule, DanCounters, DanExam, DanExamResult,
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
    /// Base scroll speed multiplier (user setting, 0.5..4.0).
    pub scroll_speed: f32,
    /// Positive values make the judged time later to compensate for input latency.
    pub input_offset_ms: f64,
    pub auto_play: bool,
    /// Override windows; None = derive from SCOREMODE.
    pub windows_override: Option<(f64, f64, f64)>,
    /// Runtime playback rate (practice).
    pub speed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteState {
    Pending,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveRoll {
    pub note: TjaNote,
    pub hits: i64,
}

const AUTOPLAY_ROLL_INTERVAL_MS: f64 = 60.0;
const MANUAL_ROLL_INTERVAL_MS: f64 = 30.0;

struct DanLive {
    segment: i32,
    exam: DanExam,
    locked: Option<DanExamStatus>,
}

/// Deterministic chart state machine for one player.
pub struct GameEngine {
    course: TjaCourse,
    settings: GameSettings,
    windows: (f64, f64, f64),

    branch_choices: Vec<i32>,
    built_for_choices: Vec<i32>,
    active_notes: Vec<TjaNote>,
    note_state: Vec<NoteState>,
    pending_from: usize,
    state_by_key: HashMap<u32, NoteState>,
    roll_hits: HashMap<u32, i64>,
    manual_roll_last_hit: HashMap<u32, f64>,
    popped_rolls: HashSet<u32>,
    active_roll_key: Option<u32>,

    now_ms: f64,
    score: i64,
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

    last_judge: Option<Judge>,
    last_judge_time: f64,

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
    balloon_pop_count: u64,
    total_judge_notes: usize,
    active_chart_end_ms: f64,
    judgeable_count: usize,

    tower_lives_max: i64,
    tower_lives: i64,
    tower_failed: bool,

    dan_lives: Option<Vec<DanLive>>,
    dan_failure_segment: i32,
}

impl GameEngine {
    pub fn new(course: TjaCourse, settings: GameSettings) -> GameEngine {
        let windows = settings.windows_override.unwrap_or_else(|| judge_windows(course.score_mode));
        GameEngine {
            course,
            settings,
            windows,
            branch_choices: Vec::new(),
            built_for_choices: Vec::new(),
            active_notes: Vec::new(),
            note_state: Vec::new(),
            pending_from: 0,
            state_by_key: HashMap::new(),
            roll_hits: HashMap::new(),
            manual_roll_last_hit: HashMap::new(),
            popped_rolls: HashSet::new(),
            active_roll_key: None,
            now_ms: 0.0,
            score: 0,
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
            last_judge: None,
            last_judge_time: -1e9,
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
            balloon_pop_count: 0,
            total_judge_notes: 0,
            active_chart_end_ms: 0.0,
            judgeable_count: 0,
            tower_lives_max: 0,
            tower_lives: 0,
            tower_failed: false,
            dan_lives: None,
            dan_failure_segment: -1,
        }
    }

    pub fn course(&self) -> &TjaCourse {
        &self.course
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

    pub fn dan_failure_segment(&self) -> i32 {
        self.dan_failure_segment
    }

    pub fn counters(&self) -> (i64, i64, i64, i64, i64) {
        (self.count_perfect, self.count_good, self.count_bad, self.count_roll_hits, self.max_combo)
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

    fn key_of(n: &TjaNote) -> u32 {
        n.id
    }

    /// The OpenTaiko roll/balloon HUD currently owning the input window.
    pub fn active_roll(&self, time_ms: f64) -> Option<ActiveRoll> {
        for (i, note) in self.active_notes.iter().enumerate() {
            if note.kind.is_roll()
                && self.note_state.get(i).copied() == Some(NoteState::Pending)
                && time_ms >= note.time_ms
                && time_ms <= note.end_time_ms
            {
                return Some(ActiveRoll {
                    note: note.clone(),
                    hits: *self.roll_hits.get(&Self::key_of(note)).unwrap_or(&0),
                });
            }
        }
        None
    }

    fn rebuild_active(&mut self) {
        if self.branch_choices == self.built_for_choices && !self.active_notes.is_empty() {
            return;
        }

        let mut previous: HashMap<u32, NoteState> = HashMap::new();
        for (i, note) in self.active_notes.iter().enumerate() {
            let state = self.note_state.get(i).copied().unwrap_or(NoteState::Pending);
            previous.insert(Self::key_of(note), state);
        }

        let mut merged: Vec<TjaNote> = Vec::with_capacity(
            self.course.notes.len()
                + self.course.branch_notes.iter().map(|b| b.len()).sum::<usize>(),
        );
        merged.extend(self.course.notes.iter().cloned());
        for (point_index, point) in self.course.branch_points.iter().enumerate() {
            let choice = match self.branch_choices.get(point_index) {
                Some(c) => *c,
                None => continue,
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
        self.pending_from = self
            .note_state
            .iter()
            .position(|s| *s == NoteState::Pending)
            .unwrap_or(self.active_notes.len());
        self.built_for_choices = self.branch_choices.clone();
        self.judgeable_count = self.active_notes.iter().filter(|n| n.is_judgeable()).count();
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

    pub fn start(&mut self) {
        self.branch_choices.clear();
        self.built_for_choices = vec![i32::MIN];
        self.active_notes.clear();
        self.note_state.clear();
        self.state_by_key.clear();
        self.roll_hits.clear();
        self.manual_roll_last_hit.clear();
        self.popped_rolls.clear();
        self.active_roll_key = None;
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
        self.gauge = if self.course.gauge_type == GaugeType::Normal { 0.0 } else { 100.0 };
        self.current_branch = 0;
        self.finished = false;
        self.gogo = false;
        self.balloon_pop_count = 0;
        self.reset_branch_metrics();
        self.section_idx = 0;
        self.applied_section_events = vec![false; self.course.section_events.len()];
        self.level_hold_idx = 0;
        self.level_hold = false;
        self.last_judge = None;
        self.last_judge_time = -1e9;
        self.dan_lives = None;
        self.dan_failure_segment = -1;
        if self.course.course.is_tower() {
            self.init_tower_lives();
        }
    }

    /// One unrounded great increment for the currently selected OpenTaiko branch.
    fn raw_gauge_unit(&self, branch: i32) -> f64 {
        let effective_branch = if (0..=2).contains(&branch) { branch } else { self.current_branch };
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
            self.gogo = self.gogo_at(t);
            return;
        }

        // A large frame jump must still process notes before each branch decision.
        for i in 0..self.course.branch_points.len() {
            if i < self.branch_choices.len() {
                continue;
            }
            let point_time = self.course.branch_points[i].time_ms;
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
            if self.course.branch_points[i].level_hold_branches.contains(&choice) {
                self.level_hold = true;
            }
            self.rebuild_active();
        }

        self.process_sections_through(t);
        self.process_until(t);
        self.gogo = self.gogo_at(t);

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

    fn gogo_at(&self, t: f64) -> bool {
        self.course.gogo_ranges.iter().any(|r| {
            self.is_branch_event_active(r.branch, r.segment_index) && t >= r.start && t < r.end
        })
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
        if self.settings.auto_play {
            for i in 0..self.active_notes.len() {
                if self.note_state[i] != NoteState::Pending {
                    continue;
                }
                let n = self.active_notes[i].clone();
                if n.is_judgeable() && n.time_ms <= t {
                    self.judge_note(i, Judge::Perfect, n.time_ms);
                } else if n.kind.is_roll() {
                    self.autoplay_roll(i, t);
                } else if n.kind == NoteType::Adlib && n.time_ms <= t {
                    self.register_adlib(i);
                } else if n.kind == NoteType::Mine && n.time_ms <= t {
                    self.register_mine_avoid(i);
                }
            }
        }

        let bad_window = self.windows.2;
        for i in 0..self.active_notes.len() {
            if self.finished {
                break; // a tower abort or hard-gauge death stops the run mid-frame
            }
            if self.note_state[i] != NoteState::Pending {
                continue;
            }
            let n = self.active_notes[i].clone();
            if n.is_judgeable() && t > n.time_ms + bad_window {
                self.judge_note(i, Judge::Bad, t);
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
        let until = t.min(n.time_ms.max(n.end_time_ms));
        let desired = (((until - n.time_ms).max(0.0) / AUTOPLAY_ROLL_INTERVAL_MS).floor() as i64) + 1;
        let cap = if n.kind.is_balloon() { (n.balloon_hits as i64).max(1) } else { desired };
        let target = desired.min(cap);
        let previous = *self.roll_hits.get(&key).unwrap_or(&0);
        for hit in previous..target {
            self.register_roll_hit(idx, n.time_ms + hit as f64 * AUTOPLAY_ROLL_INTERVAL_MS);
        }
        if n.kind.is_balloon() && self.roll_hits.get(&key).copied().unwrap_or(0) >= n.balloon_hits as i64 {
            self.pop_roll(idx);
        } else if t >= n.end_time_ms {
            self.finish_roll(idx);
        }
    }

    fn register_roll_hit(&mut self, idx: usize, event_time: f64) -> bool {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return false;
        }
        let _ = event_time;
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
        let points = if n.kind.big() { 360.0 } else { 300.0 };
        self.add_score(self.apply_gogo(points, n.gogo) as i64);
        self.active_roll_key = Some(key);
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
            if n.kind == NoteType::FuseRoll {
                self.count_mine_avoid += 1;
            }
            let bonus = if n.kind == NoteType::Kusudama { 5000.0 } else { 1000.0 };
            self.add_score(self.apply_gogo(bonus, n.gogo) as i64);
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
        }
        self.mark_done(idx);
        if self.active_roll_key == Some(key) {
            self.active_roll_key = None;
        }
    }

    fn register_adlib(&mut self, idx: usize) {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        self.count_adlib += 1;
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
        self.note_state[idx] = NoteState::Done;
        self.state_by_key.insert(Self::key_of(&self.active_notes[idx]), NoteState::Done);
    }

    fn advance_pending(&mut self) {
        while self.pending_from < self.note_state.len()
            && self.note_state[self.pending_from] != NoteState::Pending
        {
            self.pending_from += 1;
        }
    }

    fn judge_note(&mut self, idx: usize, judge: Judge, event_time: f64) {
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
        if judge != Judge::Bad {
            self.add_score(self.judge_score(judge, &n, self.combo));
        }
        let branch = n.branch;
        self.update_gauge(judge, branch);
        if judge == Judge::Bad {
            self.tower_damage();
        }
        self.last_judge = Some(judge);
        self.last_judge_time = event_time;
        self.mark_done(idx);
    }

    // ---- Tower mode: each 不可 costs one life; zero lives aborts the climb ----

    fn tower_damage(&mut self) {
        if !self.course.course.is_tower() || self.tower_lives <= 0 {
            return;
        }
        self.tower_lives -= 1;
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
                    Judge::Good => self
                        .change_gauge(round_gauge_delta(0.5 * unit, self.course.gauge_increase_mode)),
                    Judge::Bad => self.change_gauge(-hard_gauge_miss_damage(
                        self.course.course.index,
                        self.course.level,
                    )),
                }
            }
        }
    }

    /// OpenTaiko-style score ladders for the three TJA score modes.
    fn judge_score(&self, judge: Judge, n: &TjaNote, combo: i64) -> i64 {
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
            _ => (self.course.score_init as i64 + self.course.score_diff as i64 * (combo / 10).min(10)) as f64,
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
        if active {
            value * 1.2
        } else {
            value
        }
    }

    fn add_score(&mut self, value: i64) {
        self.score += value.max(0);
    }

    /// Player hit. Returns a judgement for ordinary notes; roll ticks return None.
    pub fn tap(&mut self, t: f64, don: bool) -> Option<Judge> {
        if self.settings.auto_play {
            return None;
        }
        self.update(t);
        if self.finished {
            return None;
        }
        let judge_time = t + self.settings.input_offset_ms;
        let bad_window = self.windows.2;

        // Continue the roll already under the player's stick before looking for a chip.
        let active_idx = self
            .active_roll_key
            .and_then(|key| self.active_notes.iter().position(|n| Self::key_of(n) == key));
        if let Some(idx) = active_idx {
            if self.note_state[idx] == NoteState::Pending {
                let n = self.active_notes[idx].clone();
                if judge_time >= n.time_ms && judge_time <= n.end_time_ms {
                    let key = Self::key_of(&n);
                    let last = *self.manual_roll_last_hit.get(&key).unwrap_or(&f64::NEG_INFINITY);
                    if judge_time - last >= MANUAL_ROLL_INTERVAL_MS {
                        self.manual_roll_last_hit.insert(key, judge_time);
                        self.register_roll_hit(idx, judge_time);
                        let hits = self.roll_hits.get(&key).copied().unwrap_or(0);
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
            if self.note_state[i] == NoteState::Pending && n.kind.is_roll() && judge_time <= n.end_time_ms {
                let key = Self::key_of(&n);
                self.active_roll_key = Some(key);
                self.manual_roll_last_hit.insert(key, judge_time);
                self.register_roll_hit(i, judge_time);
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
        for i in self.pending_from..self.active_notes.len() {
            let n = &self.active_notes[i];
            if n.time_ms > judge_time + bad_window {
                break;
            }
            if self.note_state[i] != NoteState::Pending || !n.is_judgeable() {
                continue;
            }
            if !Self::matches_side(n, don) {
                continue;
            }
            let dt = (n.time_ms - judge_time).abs();
            if dt <= bad_window && dt < best_dt {
                best_idx = i as i64;
                best_dt = dt;
            }
        }
        if best_idx >= 0 {
            let idx = best_idx as usize;
            let judge = self.judge_from_dt(best_dt);
            self.judge_note(idx, judge, t);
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
                self.register_adlib(i);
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
            Judge::Good
        } else {
            Judge::Bad
        }
    }

    fn evaluate_branch(&self, point: &crate::model::BranchPoint) -> i32 {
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
        let accuracy = if judged == 0 { 0.0 } else { (great as f64 + good as f64 * 0.5) / judged as f64 * 100.0 };
        let perfect_percent = if judged == 0 { 0.0 } else { great as f64 / judged as f64 * 100.0 };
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

    pub fn note_at(&self, idx: usize) -> &TjaNote {
        &self.active_notes[idx]
    }

    pub fn active_notes(&self) -> &[TjaNote] {
        &self.active_notes
    }

    /// Indices of visible notes in [from, to] (renderer helper).
    pub fn visible_note_indices(&self, from_ms: f64, to_ms: f64) -> Vec<usize> {
        let mut out = Vec::new();
        let start = self.pending_from.saturating_sub(8);
        for i in start..self.active_notes.len() {
            let n = &self.active_notes[i];
            if n.time_ms > to_ms && n.end_time_ms > to_ms {
                break;
            }
            if n.end_time_ms >= from_ms && n.time_ms <= to_ms {
                out.push(i);
            }
        }
        out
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
            dan_overall_status: Self::dan_overall_status(self.course.course.is_dan(), self.dan_failure_segment, &exam_results),
            tower_failed: self.tower_failed,
            tower_lives_remaining: if self.course.course.is_tower() { self.tower_lives } else { -1 },
            tower_lives_max: if self.course.course.is_tower() { self.tower_lives_max } else { -1 },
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
        let counters = self.dan_counters();
        let remaining = self.pending_judgeable();
        for live_index in 0..lives_len {
            let (locked, exam, _segment) = {
                let live = &self.dan_lives.as_ref().unwrap()[live_index];
                (live.locked, live.exam.clone(), live.segment)
            };
            if locked.is_some() {
                continue;
            }
            let Some(red) = (exam.red_value >= 0).then_some(exam.red_value as f64) else {
                continue;
            };
            let value = dan_exam_value(&exam, &counters);
            if exam.less {
                if value > red {
                    self.lock_dan_live(live_index, DanExamStatus::Failure);
                }
            } else if value >= red {
                self.lock_dan_live(live_index, DanExamStatus::Success);
            } else if Self::dan_live_failure_type(exam.kind) {
                let potential = Self::dan_remaining_potential(exam.kind, &counters, remaining);
                if potential < red - value {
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
                lives.push(DanLive { segment: index as i32, exam: exam.clone(), locked: None });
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
    fn dan_remaining_potential(kind: DanExamType, counters: &DanCounters, remaining: i64) -> f64 {
        match kind {
            DanExamType::Accuracy => {
                let total = counters.total_notes.max(1) as f64;
                ((counters.perfect + remaining) as f64 * 100.0 + counters.good as f64 * 50.0) / total
            }
            DanExamType::Combo => (counters.combo + remaining) as f64,
            DanExamType::Hit => (counters.perfect + counters.good + counters.roll_hits + remaining) as f64,
            DanExamType::JudgePerfect => (counters.perfect + remaining) as f64,
            DanExamType::JudgeGood => (counters.good + remaining) as f64,
            DanExamType::JudgeBad | DanExamType::JudgeMine | DanExamType::JudgeAlib => {
                (counters.bad + remaining) as f64
            }
            DanExamType::Roll => (counters.roll_hits + remaining) as f64,
            _ => counters.gauge,
        }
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
        let counters = self.dan_counters();
        let mut out = Vec::new();
        for (segment_index, song) in self.course.dan_songs.iter().enumerate() {
            for exam in &song.exams {
                let live = self
                    .dan_lives
                    .as_ref()
                    .and_then(|lives| {
                        lives.iter().find(|l| l.segment == segment_index as i32 && &l.exam == exam)
                    });
                let status = live
                    .and_then(|l| l.locked)
                    .unwrap_or_else(|| evaluate_dan_exam(exam, &counters));
                out.push(DanExamResult {
                    exam: exam.clone(),
                    song_title: song.title.clone(),
                    value: dan_exam_value(exam, &counters),
                    status,
                });
            }
        }
        out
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
        } else if rows.iter().all(|r| r.status == DanExamStatus::BetterSuccess) {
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
    use super::*;
    use crate::model::TjaSong;
    use crate::parser::parse_with;
    use crate::parser::ParseOptions;

    fn parse_min(text: &str) -> TjaSong {
        parse_with(text, ParseOptions::new("engine.tja")).expect("parse")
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
        let mut engine = engine_for("BPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n", GameSettings::default());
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
    fn wrong_side_is_a_miss_and_breaks_combo() {
        let mut engine = engine_for("BPM:120\nCOURSE:Oni\n#START\n22,\n#END\n", GameSettings::default());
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
    fn autoplay_judges_everything_perfect_and_rolls() {
        let mut engine = engine_for(
            "BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n1157,\n#END\n",
            GameSettings { auto_play: true, ..Default::default() },
        );
        engine.update(10000.0);
        engine.update(12000.0);
        let result = engine.result();
        assert_eq!(result.bad, 0);
        assert!(result.roll_hits > 0);
        assert_eq!(result.max_combo, 2);
    }

    #[test]
    fn branch_choice_uses_accuracy_metrics() {
        // Common measure hit perfectly → accuracy 100 ≥ 100 → master branch.
        let mut engine = engine_for(
            "BPM:120\nCOURSE:Oni\n#START\n11,\n#BRANCHSTART p,50,100\n#N\n11,\n#E\n22,\n#BRANCHEND\n#END\n",
            GameSettings::default(),
        );
        // "11," is a 2-char measure: 1000ms per char at BPM 120.
        engine.tap(0.0, true);
        engine.tap(1000.0, true);
        engine.update(2500.0);
        assert_eq!(engine.current_branch(), 2);
    }
}

