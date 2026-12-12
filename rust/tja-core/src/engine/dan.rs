use super::*;

impl super::GameEngine {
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

    pub(super) fn dan_individual_exam(&self, exam: &DanExam) -> bool {
        exam.individual
    }

    pub(super) fn dan_segment_counters(&self, segment: usize) -> DanCounters {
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

    pub(super) fn dan_active_segment(&self) -> Option<usize> {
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

    /// Cross the medley boundaries at `t`: the first song's curtain at the
    /// chart start, `Section.ogg` at each `#NEXTSONG`, and the PC's failure
    /// cut (`nCurrentTopChip = last, finishedPlaying`) at the failing song's
    /// next `#NEXTSONG`.  The last song is never cut.
    pub(super) fn advance_dan_sections(&mut self, t: f64) {
        if self.finished || !self.course.course.is_dan() {
            return;
        }
        if !self.dan_first_section_fired && t >= 0.0 {
            self.dan_first_section_fired = true;
            self.dan_sounds.push(DanSound::SectionFirst);
        }
        while let Some(song) = self.course.dan_songs.get(self.dan_sections_fired) {
            if t < song.end_time_ms {
                break;
            }
            let boundary = self.dan_sections_fired;
            self.dan_sections_fired += 1;
            if boundary + 1 >= self.course.dan_songs.len() {
                break; // the last segment has no next song to announce
            }
            if self.dan_failure_segment == boundary as i32 {
                self.finished = true;
                self.dan_failed_judging_until = t + self.dan_failed_hold_ms;
                return;
            }
            self.dan_sounds.push(DanSound::Section);
        }
        // A late failure (e.g. a jump that skipped its #NEXTSONG) cuts at once.
        if self.dan_failure_segment >= 0 {
            let segment = self.dan_failure_segment as usize;
            if segment + 1 < self.course.dan_songs.len()
                && self
                    .course
                    .dan_songs
                    .get(segment)
                    .is_some_and(|song| t >= song.end_time_ms)
            {
                self.finished = true;
                self.dan_failed_judging_until = t + self.dan_failed_hold_ms;
            }
        }
    }

    /// `Section` / `Section_First` / `Failed` sounds that became due since the
    /// previous call; the session plays them from the skin's `Sounds/Dan/`.
    pub fn drain_dan_sounds(&mut self) -> Vec<DanSound> {
        std::mem::take(&mut self.dan_sounds)
    }

    /// Continuous dan exam judgment: the exact `Dan_Cert.UpdateReachStatus`
    /// ladder (`update_dan_reach`), shared with the HUD.  A failure stops the
    /// medley at the failing song's next `#NEXTSONG` (`advance_dan_sections`),
    /// not at the moment it is detected.
    pub fn dan_judge_tick(&mut self) {
        if !self.course.course.is_dan() || self.finished {
            return;
        }
        self.init_dan_lives_if_needed();
        let lives_len = self.dan_lives.as_ref().map_or(0, |lives| lives.len());
        if lives_len == 0 {
            return;
        }
        // One row per live, in the same order: init_dan_lives_if_needed walks
        // the songs and their exams exactly like dan_exam_live.
        let rows = self.dan_exam_live();
        for (live_index, live_row) in rows.iter().enumerate().take(lives_len) {
            let (exam, segment, previous) = {
                let live = &self.dan_lives.as_ref().unwrap()[live_index];
                (live.exam.clone(), live.segment, live.reach)
            };
            // Dan_Cert.Update only judges the current song's Challenge slot;
            // a later song's per-song exam starts with its own #NEXTSONG.
            if exam.individual {
                let boundary = usize::try_from(segment)
                    .ok()
                    .filter(|segment| *segment > 0)
                    .and_then(|segment| self.course.dan_songs.get(segment - 1))
                    .map_or(f64::NEG_INFINITY, |song| song.end_time_ms);
                if self.now_ms < boundary {
                    continue;
                }
            }
            if previous == DanReachStatus::Failure {
                continue;
            }
            let reach = update_dan_reach(&exam, live_row, previous);
            if let Some(live) = self
                .dan_lives
                .as_mut()
                .and_then(|lives| lives.get_mut(live_index))
            {
                live.reach = reach;
            }
            if reach == DanReachStatus::Failure {
                // Dan_Cert.Update: Sound_Failed plays on a change to Failure
                // from a status other than Unknown.
                if previous != DanReachStatus::Unknown {
                    self.dan_sounds.push(DanSound::Failed);
                }
                self.lock_dan_live(live_index, DanExamStatus::Failure);
            }
        }
    }

    pub(super) fn lock_dan_live(&mut self, live_index: usize, status: DanExamStatus) {
        let active_segment = self.dan_active_segment();
        if let Some(lives) = self.dan_lives.as_mut() {
            if let Some(live) = lives.get_mut(live_index) {
                live.locked = Some(status);
                if status == DanExamStatus::Failure && self.dan_failure_segment < 0 {
                    // The first failure decides where the medley is cut
                    // (GetFailedAllChallenges at the next #NEXTSONG).
                    self.dan_failure_segment = if live.exam.individual {
                        live.segment
                    } else {
                        active_segment.map_or(live.segment, |segment| segment as i32)
                    };
                }
            }
        }
    }

    pub(super) fn init_dan_lives_if_needed(&mut self) {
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
                    final_value: None,
                    reach: DanReachStatus::Unknown,
                });
            }
        }
        self.dan_lives = Some(lives);
    }

    /// `CTja.bHasBranchDan[i]`: a branch starts inside this medley segment.
    pub(super) fn dan_song_has_branch(&self, segment: usize) -> bool {
        self.course.dan_songs.get(segment).is_some_and(|song| {
            self.course.branch_points.iter().any(|point| {
                point.time_ms >= song.start_time_ms && point.time_ms < song.end_time_ms
            })
        })
    }

    /// Every input `Dan_Cert.UpdateReachStatus` reads, one row per exam and in
    /// the same order as `PlayResultTja.dan_exam_results`.
    pub fn dan_exam_live(&self) -> Vec<DanExamLive> {
        if !self.course.course.is_dan() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (segment_index, song) in self.course.dan_songs.iter().enumerate() {
            for exam in &song.exams {
                out.push(self.dan_exam_live_row(exam, segment_index));
            }
        }
        out
    }

    pub(super) fn dan_exam_live_row(&self, exam: &DanExam, segment_index: usize) -> DanExamLive {
        let individual = exam.individual;
        let counters = if individual {
            self.dan_segment_counters(segment_index)
        } else {
            self.dan_counters()
        };
        let value = dan_exam_value(exam, &counters);
        let notes_max = counters.total_notes as f64;
        let judged = counters.perfect + counters.good + counters.bad;
        let in_range = |note: &TjaNote| {
            !individual
                || self.course.dan_songs.get(segment_index).is_none_or(|song| {
                    note.time_ms >= song.start_time_ms && note.time_ms < song.end_time_ms
                })
        };
        let mut bar_roll_max = 0.0;
        let mut bar_roll_pass = 0.0;
        let mut ms_bar_roll_max = 0.0;
        let mut ms_bar_roll_pass = 0.0;
        let mut balloon_hit_max = 0.0;
        let mut balloon_hit_pass = 0.0;
        let mut adlib_max = 0.0;
        let mut mine_max = 0.0;
        let mut after_last_chip = true;
        let mut last_hittable: Option<(usize, &TjaNote)> = None;
        for (index, note) in self.active_notes.iter().enumerate() {
            if !in_range(note) {
                continue;
            }
            let state = self
                .note_state
                .get(index)
                .copied()
                .unwrap_or(NoteState::Pending);
            let hittable = note.is_judgeable() || note.kind.is_roll();
            if hittable {
                last_hittable = Some((index, note));
            }
            if note.kind.is_balloon() {
                balloon_hit_max += note.balloon_hits.max(0) as f64;
                balloon_hit_pass += *self.roll_hits.get(&Self::key_of(note)).unwrap_or(&0) as f64;
            } else if note.kind.is_roll() {
                bar_roll_max += 1.0;
                let duration = (note.end_time_ms - note.time_ms).max(0.0);
                ms_bar_roll_max += duration;
                if state == NoteState::Done {
                    bar_roll_pass += 1.0;
                    ms_bar_roll_pass += duration;
                }
            }
            if matches!(note.kind, NoteType::Adlib) {
                adlib_max += 1.0;
            }
            if matches!(note.kind, NoteType::Mine | NoteType::FuseRoll) {
                mine_max += 1.0;
            }
        }
        if let Some((index, note)) = last_hittable {
            let state = self
                .note_state
                .get(index)
                .copied()
                .unwrap_or(NoteState::Pending);
            after_last_chip = state == NoteState::Done || self.now_ms > note.end_time_ms;
        }
        let current_bar_roll_ms = self
            .active_roll(self.now_ms)
            .filter(|roll| in_range(&roll.note))
            .map(|roll| {
                (self.now_ms - roll.note.time_ms)
                    .clamp(0.0, (roll.note.end_time_ms - roll.note.time_ms).max(0.0))
            })
            .unwrap_or(0.0);
        // `Score` predicts with the Gen4 Shin-uchi per-note value of every
        // segment the exam still covers.
        let segment_count = self.course.dan_songs.len();
        let (first, last) = if individual {
            (
                segment_index.min(segment_count),
                (segment_index + 1).min(segment_count),
            )
        } else {
            (0, segment_count)
        };
        let mut score_remaining_points = 0.0;
        for index in first..last {
            let segment = self.dan_segment_counters(index);
            let remaining = (segment.total_notes - (segment.perfect + segment.good + segment.bad))
                .max(0) as f64;
            score_remaining_points += self
                .dan_shinuchi_scores
                .get(index)
                .copied()
                .unwrap_or(0)
                .max(0) as f64
                * remaining;
        }
        let score_per_hit_max = self
            .dan_shinuchi_scores
            .iter()
            .skip(first)
            .copied()
            .max()
            .unwrap_or(0)
            .max(100) as f64;
        DanExamLive {
            amount: value as i64,
            perfect: counters.perfect,
            good: counters.good,
            bad: counters.bad,
            adlib: counters.adlib,
            mine: counters.mine,
            score: counters.score,
            roll_hits: counters.roll_hits,
            combo: counters.combo,
            high_combo: counters.max_combo,
            notes_max,
            notes_remaining: (notes_max - judged as f64).max(0.0),
            has_branch: if individual {
                self.dan_song_has_branch(segment_index)
            } else {
                self.course.has_branch
            },
            after_last_chip,
            bar_roll_max,
            bar_roll_pass,
            ms_bar_roll_max,
            ms_bar_roll_pass,
            current_bar_roll_ms,
            balloon_hit_max,
            balloon_hit_pass,
            adlib_max,
            adlib_miss: (adlib_max - counters.adlib as f64).max(0.0),
            mine_max,
            mine_avoid: (mine_max - counters.mine as f64).max(0.0),
            shinuchi: self.settings.shinuchi_mode,
            score_remaining_points,
            score_per_hit_max,
        }
    }

    /// Final evaluation of every exam slot; continuous locks take precedence.
    pub(super) fn dan_exam_results(&self) -> Vec<DanExamResult> {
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
                    value: live
                        .and_then(|live| live.final_value)
                        .unwrap_or_else(|| dan_exam_value(exam, &counters)),
                    status,
                });
            }
        }
        out
    }

    pub(super) fn dan_song_results(&self) -> Vec<crate::DanSongResult> {
        if !self.course.course.is_dan() {
            return Vec::new();
        }
        self.course
            .dan_songs
            .iter()
            .map(|song| {
                let mut result = crate::DanSongResult {
                    title: song.title.clone(),
                    subtitle: song.subtitle.clone(),
                    difficulty: song.difficulty,
                    level: song.level,
                    level_decimal: song.level_decimal,
                    tick: song.tick,
                    tick_color: song.tick_color,
                    title_show: song.title_show,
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

    /// `LuaResultInfo.songReached`: `actDan.NowShowingNumber`, the last medley
    /// song that started.  A failure cut leaves it on the failed song; a
    /// finished medley reached every song.
    pub(super) fn dan_song_reached(&self) -> Option<usize> {
        let last = self.course.dan_songs.len().checked_sub(1)?;
        if !self.course.course.is_dan() {
            return None;
        }
        Some(if self.dan_failure_segment >= 0 {
            (self.dan_failure_segment as usize).min(last)
        } else {
            last
        })
    }

    /// 金合格 / 赤合格 / 失格 for the whole medley; None outside Dan-i.
    pub(super) fn dan_overall_status(
        is_dan: bool,
        dan_failure_segment: i32,
        rows: &[DanExamResult],
    ) -> Option<DanExamStatus> {
        if !is_dan {
            return None;
        }
        // GetResultExamStatus starts at Better_Success and only lowers it per
        // exam (CStageResult.cs:1335-1346): a dan that declares no exam keeps
        // it, so its result passes (0.5.3's Dan_Cert.GetExamStatus is the same).
        if rows.is_empty() {
            return Some(DanExamStatus::BetterSuccess);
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
