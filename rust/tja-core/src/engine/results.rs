use super::*;

impl super::GameEngine {
    /// Marks a #SECTION point (metrics reset).
    pub fn section(&mut self, t: f64) {
        self.process_sections_through(t);
    }

    /// Note state at `idx` for rendering (DONE past the end, like the reference implementation).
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
        let end = self
            .active_notes
            .partition_point(|note| note.time_ms <= to_ms);
        start.min(end)..end
    }

    pub fn roll_hits_of(&self, idx: usize) -> i64 {
        self.active_notes
            .get(idx)
            .map(|n| *self.roll_hits.get(&Self::key_of(n)).unwrap_or(&0))
            .unwrap_or(0)
    }

    /// The regular result's figures (`tRegularResultInfo`, CStageResult.cs:128-150): the norma and the kill zone of the
    /// gauge, the clear state (`nClear`, CStageResult.cs:314-324: the play cleared the gauge, a full combo has no bad or
    /// mine, a perfect none good) and the score rank (`nScoreRank`, CStageResult.cs:328-339).
    pub(super) fn regular_result_facts(&self) -> crate::model::RegularResultFacts {
        let norma = clear_gauge_threshold(self.course.course.index, self.course.level) as f32;
        let kill_zone = if self.course.gauge_type == GaugeType::Extreme {
            let total = (self.route_note_count(self.current_branch) as i64).max(1);
            (norma as f64 * (self.count_perfect as f64 / total as f64).clamp(0.0, 1.0)) as f32
        } else {
            0.0
        };
        let clear_type = if !self.is_cleared() {
            0
        } else if self.count_bad == 0 && self.count_mine == 0 {
            if self.count_good == 0 {
                4
            } else {
                3
            }
        } else {
            2
        };
        let score_rank = if self.score < 500_000 {
            0
        } else {
            crate::model::score_rank_with_ceiling(self.score, self.rank_ceiling) + 1
        };
        crate::model::RegularResultFacts {
            difficulty: self.course.course.index,
            gauge_type: self.course.gauge_type,
            norma,
            kill_zone,
            clear_type,
            score_rank,
        }
    }

    pub(super) fn is_cleared(&self) -> bool {
        if self.course.course.is_tower() {
            !self.tower_failed
        } else if self.course.gauge_type == GaugeType::Normal {
            self.gauge >= clear_gauge_threshold(self.course.course.index, self.course.level)
        } else if self.course.gauge_type == GaugeType::Hard {
            self.gauge > 0.0
        } else {
            // The kill zone divides by the route's notes (HGaugeMethods.cs:96, 437-438, 450), common included.
            let total = (self.route_note_count(self.current_branch) as i64).max(1);
            let kill_zone = clear_gauge_threshold(self.course.course.index, self.course.level)
                * ((self.count_perfect as f64 / total as f64).clamp(0.0, 1.0));
            self.gauge > kill_zone
        }
    }

    pub fn result(&self) -> PlayResultTja {
        let exam_results = self.dan_exam_results();
        PlayResultTja {
            regular: self.regular_result_facts(),
            dan_notes_total: self.course.dan_notes_total(),
            score: self.score,
            rank_ceiling: self.rank_ceiling,
            perfect: self.count_perfect,
            good: self.count_good,
            bad: self.count_bad,
            roll_hits: self.count_roll_hits,
            adlib: self.count_adlib,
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
            dan_song_reached: self.dan_song_reached(),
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
}
