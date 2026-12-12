use super::*;

impl super::GameEngine {
    pub(super) fn autoplay_roll(&mut self, idx: usize, t: f64) {
        let n = self.active_notes[idx].clone();
        if t < n.time_ms {
            return;
        }
        let key = Self::key_of(&n);
        let previous = self.roll_hits.get(&key).copied().unwrap_or(0);
        let (start, baseline) = *self
            .autoplay_roll_anchors
            .entry(key)
            .or_insert((n.time_ms.max(self.autoplay_started_ms), previous));
        if t < start {
            return;
        }
        let duration = chart_ms_to_real_ms(
            self.settings.practice_rate,
            (n.end_time_ms - start).max(1.0),
        );
        if n.kind.is_balloon() && n.balloon_hits <= 0 {
            if t >= n.end_time_ms {
                self.finish_roll(idx);
            }
            return;
        }
        let rate = autoplay_roll_rate(resolve_rolls_per_sec(self.settings.rolls_per_sec));
        let target = if n.kind.is_balloon() {
            (n.balloon_hits as i64).max(1)
        } else {
            baseline + autoplay_regular_roll_budget(duration, rate)
        };
        if previous >= target {
            if n.kind.is_balloon() {
                self.pop_roll(idx);
            } else if t >= n.end_time_ms {
                self.finish_roll(idx);
            }
            return;
        }

        let mut hits = previous;
        if n.kind.is_balloon() {
            let spacing = resolve_balloon_hits_per_sec(self.settings.balloon_hits_per_sec);
            let times = match autoplay_balloon_spacing_ms(spacing) {
                Some(spacing) => autoplay_balloon_schedule(
                    start,
                    n.end_time_ms,
                    target,
                    real_ms_to_chart_ms(self.settings.practice_rate, spacing),
                ),
                None => Vec::new(),
            };
            let until = t.min(n.end_time_ms);
            let due = times.partition_point(|&time| time <= until) as i64;
            let desired = baseline + due.min(target - baseline);
            while hits < desired {
                let event_time =
                    autoplay_roll_hit_time(times[(hits - baseline) as usize], n.end_time_ms);
                if !self.register_roll_hit(idx, event_time, true) {
                    break;
                }
                hits += 1;
            }
        } else {
            // The roll is flushed at its end time, so the sample at the end counts.
            let step =
                real_ms_to_chart_ms(self.settings.practice_rate, autoplay_roll_interval_ms(rate));
            let until = t.min(n.end_time_ms);
            let elapsed = chart_ms_to_real_ms(self.settings.practice_rate, until - start);
            let desired =
                baseline + autoplay_regular_roll_budget(elapsed, rate).min(target - baseline);
            while hits < desired {
                let nominal = start + (hits - baseline) as f64 * step;
                let event_time = autoplay_roll_hit_time(nominal, n.end_time_ms);
                if !self.register_roll_hit(idx, event_time, true) {
                    break;
                }
                hits += 1;
            }
        }

        if n.kind.is_balloon() && hits >= target {
            self.pop_roll(idx);
        } else if t >= n.end_time_ms {
            self.finish_roll(idx);
        }
    }

    pub(super) fn register_roll_hit(&mut self, idx: usize, event_time: f64, don: bool) -> bool {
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
        let points = if self
            .settings
            .scoring
            .is_some_and(|rules| !rules.legacy_roll)
            || (self.settings.scoring.is_none() && self.settings.shinuchi_mode)
        {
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
        if matches!(n.kind, NoteType::Balloon | NoteType::Kusudama) {
            let kusudama = n.kind == NoteType::Kusudama;
            self.push_chara_cue(event_time, CharaCue::RollHit { kusudama, hits });
        }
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

    pub(super) fn pop_roll(&mut self, idx: usize) {
        if idx >= self.active_notes.len() {
            return;
        }
        let n = self.active_notes[idx].clone();
        let key = Self::key_of(&n);
        if self.popped_rolls.insert(key) {
            self.balloon_pop_count += 1;
            if matches!(n.kind, NoteType::Balloon | NoteType::Kusudama) {
                let hits = self.roll_hits.get(&key).copied().unwrap_or(0);
                let kusudama = n.kind == NoteType::Kusudama;
                self.push_chara_cue(
                    self.now_ms,
                    CharaCue::RollEnd {
                        kusudama,
                        broken: true,
                        hits,
                    },
                );
            }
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
            let bonus_points = if self
                .settings
                .scoring
                .map_or(!self.settings.shinuchi_mode, |rules| rules.legacy_roll)
            {
                let hit_time = self
                    .judge_events
                    .iter()
                    .rev()
                    .find(|event| event.note_id == n.id && event.roll)
                    .map_or(self.now_ms, |event| event.time_ms);
                // CTja's default kusudama bonus border is 60% of the roll duration.
                let late_kusudama = self.settings.scoring.is_some()
                    && n.kind == NoteType::Kusudama
                    && hit_time >= n.time_ms + (n.end_time_ms - n.time_ms) * 0.6;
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

    pub(super) fn finish_roll(&mut self, idx: usize) {
        if idx >= self.active_notes.len() {
            return;
        }
        let n = self.active_notes[idx].clone();
        let key = Self::key_of(&n);
        if matches!(n.kind, NoteType::Balloon | NoteType::Kusudama)
            && !self.popped_rolls.contains(&key)
        {
            let hits = self.roll_hits.get(&key).copied().unwrap_or(0);
            let kusudama = n.kind == NoteType::Kusudama;
            self.push_chara_cue(
                n.end_time_ms,
                CharaCue::RollEnd {
                    kusudama,
                    broken: false,
                    hits,
                },
            );
        }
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
            let now = self.now_ms;
            self.push_chara_cue(now, CharaCue::MissFlag);
            self.change_gauge(self.mine_damage(branch));
            self.push_gauge_cue(now, true);
            self.push_chara_cue(now, CharaCue::CountMiss);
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

    pub(super) fn register_adlib(&mut self, idx: usize, event_time: f64) {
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

    pub(super) fn register_mine_avoid(&mut self, idx: usize) {
        if idx >= self.active_notes.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        self.count_mine_avoid += 1;
        self.mark_done(idx);
    }

    pub(super) fn mark_done(&mut self, idx: usize) {
        if idx >= self.note_state.len() || self.note_state[idx] != NoteState::Pending {
            return;
        }
        self.pending_multi_hits
            .remove(&Self::key_of(&self.active_notes[idx]));
        self.note_state[idx] = NoteState::Done;
        self.state_by_key
            .insert(Self::key_of(&self.active_notes[idx]), NoteState::Done);
    }

    pub(super) fn advance_pending(&mut self) {
        while self.pending_from < self.note_state.len()
            && self.note_state[self.pending_from] != NoteState::Pending
        {
            self.pending_from += 1;
        }
    }
}
