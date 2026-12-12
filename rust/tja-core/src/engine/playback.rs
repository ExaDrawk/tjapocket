use super::*;

impl super::GameEngine {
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
        self.autoplay_started_ms = f64::NEG_INFINITY;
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
        self.stage_failed = false;
        self.gogo = false;
        self.gogo_start_ms = None;
        self.kusudama_heads.clear();
        self.chara_cues.push(CharaCueEvent {
            time_ms: 0.0,
            cue: CharaCue::Start {
                cleared: self.course.gauge_type != GaugeType::Normal,
            },
        });
        self.balloon_pop_count = 0;
        self.reset_branch_metrics();
        self.section_idx = 0;
        self.applied_section_events = vec![false; self.course.section_events.len()];
        self.level_hold_idx = 0;
        self.level_hold = false;
        self.last_judge = None;
        self.last_judge_time = -1e9;
        self.last_judge_offset_ms = 0.0;
        self.judge_events.clear();
        self.dan_result_events.clear();
        self.dan_lives = None;
        self.dan_failure_segment = -1;
        self.dan_sounds.clear();
        self.dan_sections_fired = 0;
        self.dan_first_section_fired = false;
        self.dan_failed_judging_until = 0.0;
        if self.course.course.is_tower() {
            self.init_tower_lives();
        }
    }

    /// The notes of one route, common notes included: C# `nNotesCount_Branch[route]`. A `branch` outside
    /// 0..=2 means the current route (C# `UNSAFE_RouteNotesCount`, HGaugeMethods.cs:437-438).
    pub(super) fn route_note_count(&self, branch: i32) -> usize {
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
        self.course.total_notes() + branch_count
    }

    /// The notes of the route the player is on now (common notes included): the denominator of the
    /// EXTREME kill zone (HGaugeMethods.cs:541-542 `UNSAFE_RouteNotesCount`), read on every frame.
    pub fn current_route_note_count(&self) -> usize {
        self.route_note_count(self.current_branch)
    }

    /// One unrounded great increment for the currently selected OpenTaiko branch.
    pub(super) fn raw_gauge_unit(&self, branch: i32) -> f64 {
        let note_count = self.route_note_count(branch).max(1);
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
    pub(super) fn gauge_unit(&self, branch: i32) -> f64 {
        round_gauge_delta(self.raw_gauge_unit(branch), self.course.gauge_increase_mode)
    }

    pub(super) fn mine_damage(&self, branch: i32) -> f64 {
        match self.course.boom_rule {
            BoomRule::Scale => -self.course.boom_rule_value.abs(),
            BoomRule::Ratio => -(self.course.boom_rule_value * self.gauge_unit(branch)).abs(),
            BoomRule::Fatal => 0.0,
        }
    }

    pub(super) fn change_gauge(&mut self, delta: f64) {
        self.gauge = ((self.gauge + delta) * 100000.0).round_ties_even() / 100000.0;
        self.gauge = self.gauge.clamp(0.0, 100.0);
        // OpenTaiko stops a Hard/Extreme run as soon as the soul gauge reaches
        // zero; a normal gauge may remain empty until the chart ends.
        if self.course.gauge_type != GaugeType::Normal && self.gauge <= 0.0 {
            // the clear is lost on a hard/extreme gauge: SetStageFailed (CStagePlayScreenCommon.cs:1844-1856)
            self.finished = true;
            self.stage_failed = true;
        }
    }

    /// Advance chart state to an absolute song time. Calls may skip frames safely.
    pub fn update(&mut self, t: f64) {
        if t.is_nan() {
            return;
        }
        self.now_ms = t;
        self.advance_dan_sections(t);
        self.rebuild_active();
        self.process_level_holds_through(t);
        if self.finished {
            // A dan failure cut only stops the chart events: OpenTaiko keeps
            // judging notes through its end animation and fade-out (the notes
            // fall into the next song's hidden row and the summary counts).
            if t < self.dan_failed_judging_until {
                self.process_until(t);
            }
            self.update_gogo(t);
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
        self.update_gogo(t);
        self.raise_kusudama_heads(t);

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

    pub(super) fn process_sections_through(&mut self, t: f64) {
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

    pub(super) fn process_level_holds_through(&mut self, t: f64) {
        while self.level_hold_idx < self.course.level_hold_times.len()
            && self.course.level_hold_times[self.level_hold_idx] <= t
        {
            self.level_hold = true;
            self.level_hold_idx += 1;
        }
    }

    /// Process autoplay, expired notes and roll state without evaluating branches.
    pub(super) fn process_until(&mut self, t: f64) {
        self.now_ms = t;
        // rebuild_active sorts by song time. Future notes cannot be hit by
        // autoplay or expire yet; do not clone/scan the entire remaining chart
        // on every audio burst (240 frames / 5 ms on the device).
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
}
