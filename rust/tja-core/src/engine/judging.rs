use super::*;

impl super::GameEngine {
    pub(super) fn judge_note(
        &mut self,
        idx: usize,
        judge: Judge,
        event_time: f64,
        big_input: bool,
        missed: bool,
    ) {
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
        // UpdateGauge runs before the judge switch (CStagePlayScreenCommon.cs:1761-1763), and the miss flag is set
        // in the Bad case after it (cs:2051), so the gauge's loop changes see the flag as it was before this miss.
        self.update_gauge(judge, branch);
        self.push_gauge_cue(event_time, judge == Judge::Bad);
        if judge == Judge::Bad {
            self.push_chara_cue(event_time, CharaCue::MissFlag);
        }
        match judge {
            Judge::Bad => self.push_chara_cue(event_time, CharaCue::CountMiss),
            _ => self.push_chara_cue(
                event_time,
                CharaCue::Hit {
                    combo: self.combo,
                    resets_misses: n.kind != NoteType::Adlib,
                    chip_gogo: n.gogo,
                },
            ),
        }
        if judge == Judge::Bad {
            self.tower_damage(event_time);
        }
        self.last_judge = Some(judge);
        self.last_judge_time = event_time;
        self.last_judge_offset_ms = event_time + self.settings.input_offset_ms - n.time_ms;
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

    pub(super) fn tower_damage(&mut self, event_time_ms: f64) {
        if !self.course.course.is_tower() || self.tower_lives <= 0 {
            return;
        }
        self.tower_lives -= 1;
        self.tower_last_damage_ms = Some(event_time_ms);
        if self.tower_lives <= 0 {
            self.tower_failed = true;
            self.stage_failed = true;
            self.finished = true; // CFloorManagement: 0 lives => EStageAbort.FailedStop
            self.push_chara_cue(event_time_ms, CharaCue::StageFailed);
        }
    }

    /// The gauge after a judgement: its max and clear state (`IsRainbow`, `UNSAFE_FastNormaCheck`, cs:1801-1802).
    pub(super) fn push_gauge_cue(&mut self, time_ms: f64, decrease: bool) {
        let cue = CharaCue::Gauge {
            maxed: self.gauge >= 100.0,
            cleared: self.is_cleared(),
            decrease,
            hard: self.course.gauge_type != GaugeType::Normal,
        };
        self.push_chara_cue(time_ms, cue);
    }

    /// Go-go time as of `t`, raising its cue when it starts or ends (cs:3220-3233 raise them where the chart passes them).
    pub(super) fn update_gogo(&mut self, t: f64) {
        let was = self.gogo;
        (self.gogo, self.gogo_start_ms) = self.gogo_state_at(t);
        if self.gogo != was {
            self.push_chara_cue(
                t,
                if self.gogo {
                    CharaCue::GogoStart
                } else {
                    CharaCue::GogoEnd
                },
            );
        }
    }

    /// The kusudama heads reached by `t` (cs:4039-4048 `ProcessRollHeadEffects`), each raised once.
    pub(super) fn raise_kusudama_heads(&mut self, t: f64) {
        for index in 0..self.active_notes.len() {
            let note = &self.active_notes[index];
            if note.kind == NoteType::Kusudama
                && note.time_ms <= t
                && self.kusudama_heads.insert(note.id)
            {
                let time = note.time_ms;
                self.push_chara_cue(time, CharaCue::KusudamaIn);
            }
        }
    }

    pub(super) fn init_tower_lives(&mut self) {
        // CTja default: a missing or non-positive LIFE header means 5 lives.
        self.tower_lives_max = match self.course.tower_lives {
            Some(l) if l > 0 => l as i64,
            _ => 5,
        };
        self.tower_lives = self.tower_lives_max;
        self.tower_failed = false;
        self.tower_last_damage_ms = None;
    }

    pub(super) fn update_gauge(&mut self, judge: Judge, branch: i32) {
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
    pub(super) fn judge_score(
        &self,
        judge: Judge,
        n: &TjaNote,
        combo: i64,
        big_input: bool,
    ) -> i64 {
        // After a dan failure cut the plate stays on the failed song
        // (NowShowingNumber), and OpenTaiko keeps that song's per-note score
        // (Dan_Cert.Start set nAddScoreGen4ShinUchi from it), while the notes
        // judged in the end sequence are time-wise in the next song.
        let segment_index = if self.finished
            && self.now_ms < self.dan_failed_judging_until
            && self.dan_failure_segment >= 0
        {
            Some(self.dan_failure_segment as usize)
        } else {
            dan_song_at(&self.course, n.time_ms)
        };
        let segment = segment_index.map(|index| &self.course.dan_songs[index]);
        let shinuchi = segment_index
            .and_then(|index| self.dan_shinuchi_scores.get(index))
            .copied()
            .unwrap_or(self.shinuchi_score_per_note);
        let score_init = segment
            .map(|song| song.score_init)
            .filter(|value| *value >= 0)
            .unwrap_or(self.course.score_init);
        let score_diff = segment
            .map(|song| song.score_diff)
            .filter(|value| *value >= 0)
            .unwrap_or(self.course.score_diff);
        if let Some(rules) = self.settings.scoring {
            let base = if rules.combo_bonus {
                let step = match combo {
                    c if c < 10 => 0,
                    c if c < 30 => 1,
                    c if c < 50 => 2,
                    c if c < 100 => 4,
                    _ => 8,
                };
                (score_init as i64 + score_diff as i64 * step) / 10 * 10
            } else {
                shinuchi.max(10)
            };
            // AC15.2+ truncates 可 and GoGo before applying the big-note multiplier.
            let quality = if judge == Judge::Good {
                base / 20 * 10
            } else {
                base
            };
            let gogo = self.apply_gogo(quality as f64, n.gogo) as i64 / 10 * 10;
            let normal = gogo
                * if rules.big_bonus && n.kind.big() && big_input {
                    2
                } else {
                    1
                };
            return normal
                + if rules.combo_bonus && combo > 0 && combo % 100 == 0 {
                    10_000
                } else {
                    0
                };
        }
        if self.shinuchi_score_per_note > 0 {
            return if judge == Judge::Perfect {
                shinuchi
            } else {
                // OpenTaiko: `(nAddScore / 20) * 10` for 可 in Shinuchi.
                (shinuchi / 20) * 10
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
                score_init as f64 + score_diff as f64 * multiplier
            }
            _ => (score_init as i64 + score_diff as i64 * (combo / 10).min(10)) as f64,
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

    pub(super) fn apply_gogo(&self, value: f64, active: bool) -> f64 {
        if active && self.settings.scoring.is_none_or(|rules| rules.gogo_bonus) {
            value * 1.2
        } else {
            value
        }
    }

    pub(super) fn add_score(&mut self, value: i64) -> i64 {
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
                if roll_contains_manual_hit(&n, judge_time, self.settings.practice_rate) {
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
        // Notes are sorted by start, and no note can be entered before its start minus the balloon head window.
        let earliest_entry = balloon_head_window_chart_ms(self.settings.practice_rate);
        while i < self.active_notes.len() {
            let n = self.active_notes[i].clone();
            if n.time_ms.floor() as i64 - earliest_entry > judge_time as i64 {
                break;
            }
            if self.note_state[i] == NoteState::Pending
                && n.kind.is_roll()
                && (!n.kind.is_balloon() || don)
                && roll_contains_manual_hit(&n, judge_time, self.settings.practice_rate)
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
            if dt <= bad_window
                && (if self.settings.judge_nearest {
                    dt < best_dt
                } else {
                    priority < best_priority
                })
            {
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
                // a mine hit is judged Bad (cs:1716-1718): UpdateGauge (MineDamage, cs:1794-1795), then the flag (cs:2051)
                self.change_gauge(self.mine_damage(branch));
                self.push_gauge_cue(t, true);
                self.push_chara_cue(t, CharaCue::MissFlag);
                self.push_chara_cue(t, CharaCue::CountMiss);
                self.last_judge = Some(Judge::Bad);
                self.last_judge_time = t;
                self.last_judge_offset_ms = t + self.settings.input_offset_ms - n.time_ms;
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

    pub(super) fn matches_side(n: &TjaNote, don: bool) -> bool {
        match n.kind {
            NoteType::Don | NoteType::DonBig | NoteType::DonHand => don,
            NoteType::Kat | NoteType::KatBig | NoteType::KatHand => !don,
            NoteType::Kadon => true,
            _ => true,
        }
    }

    pub(super) fn judge_from_dt(&self, dt: f64) -> Judge {
        if dt <= self.windows.0 {
            Judge::Perfect
        } else if dt <= self.windows.1 {
            if self.settings.justice == 1 {
                Judge::Bad
            } else {
                Judge::Good
            }
        } else if self.settings.justice == 2 {
            Judge::Good
        } else {
            Judge::Bad
        }
    }

    pub(super) fn evaluate_branch(&self, point: &crate::model::BranchPoint) -> i32 {
        if let Some(branch) = self.training_branch {
            return branch;
        }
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

    pub(super) fn reset_branch_metrics(&mut self) {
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
}
