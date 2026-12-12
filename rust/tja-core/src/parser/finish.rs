use super::parse_impl::{convert_note, normalize_dan_exam_scopes};
use super::*;

impl super::Parser {
    pub(super) fn finish_course(&mut self, external_lyrics: &[TjaLyric]) {
        if !self.in_course {
            return;
        }
        if self.in_branch_block && !self.branch_segs.is_empty() {
            self.end_branch();
        }
        let t = self.cur_time();
        // close any rolls still open at the course end
        let mut closures: Vec<(u32, f64, TjaRollEnd)> = Vec::new();
        for (clock_index, roll) in self.open_rolls.iter().enumerate() {
            if let Some(rn) = roll {
                if rn.end_time_ms < 0.0 {
                    let end = rn.time_ms.max(self.clocks[clock_index].note_time());
                    let clock = &self.clocks[clock_index];
                    closures.push((
                        rn.id,
                        end,
                        TjaRollEnd {
                            time_ms: end,
                            bpm: clock.bpm,
                            scroll: clock.scroll,
                            scroll_y: clock.scroll_y,
                            scroll_mode: clock.scroll_mode,
                            scroll_position: clock.scroll_position(),
                            sudden: rn.sudden,
                            sudden_move_ms: rn.sudden_move_ms,
                            scroll_direction: clock.scroll_direction,
                        },
                    ));
                }
            }
        }
        for (id, end, roll_end) in closures {
            self.patch_note_end(id, end, roll_end);
        }
        let close_ranges = |ranges: &mut Vec<Rng>, open: &HashMap<Scope, usize>, t: f64| {
            for idx in open.values() {
                if let Some(r) = ranges.get_mut(*idx) {
                    r.end = t;
                }
            }
        };
        close_ranges(&mut self.gogo, &self.gogo_open_by_scope, t);
        close_ranges(&mut self.sudden, &self.sudden_open_by_scope, t);
        close_ranges(&mut self.jp, &self.jp_open_by_scope, t);
        close_ranges(&mut self.hb, &self.hb_open_by_scope, t);
        self.gogo_open_by_scope.clear();
        self.sudden_open_by_scope.clear();
        self.jp_open_by_scope.clear();
        self.hb_open_by_scope.clear();

        // OFFSET: audio lead-in; positive OFFSET = notes earlier relative to audio start
        let shift = -self.offset_ms;
        let convert_all = |notes: &[RawNote]| -> Vec<TjaNote> {
            notes.iter().map(|rn| convert_note(rn, shift)).collect()
        };
        let mut common_notes = convert_all(&self.common.notes);
        common_notes.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let branch_segments: Vec<[Vec<TjaNote>; 3]> = self
            .branch_segs
            .iter()
            .map(|arr| {
                let mut out: [Vec<TjaNote>; 3] = Default::default();
                for b in 0..3 {
                    let mut notes: Vec<RawNote> = match &arr[b] {
                        Some(seg) => seg.notes.clone(),
                        None => Vec::new(),
                    };
                    notes.sort_by(|a, b| {
                        a.time_ms
                            .partial_cmp(&b.time_ms)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    out[b] = notes.iter().map(|rn| convert_note(rn, shift)).collect();
                }
                out
            })
            .collect();
        let branch_notes: [Vec<TjaNote>; 3] = if self.branch_segs.is_empty() {
            Default::default()
        } else {
            let mut out: [Vec<TjaNote>; 3] = Default::default();
            for seg in &branch_segments {
                for b in 0..3 {
                    out[b].extend(seg[b].iter().cloned());
                }
            }
            out
        };
        let mut bars_out: Vec<TjaBar> = self.common.bars.clone();
        for arr in &self.branch_segs {
            for seg in arr.iter().flatten() {
                bars_out.extend(seg.bars.iter().cloned());
            }
        }
        bars_out.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let bars_shifted: Vec<TjaBar> = bars_out
            .into_iter()
            .map(|mut b| {
                b.time_ms += shift;
                b
            })
            .collect();

        let has_branch = !self.branch_segs.is_empty();

        // Dan-i medley: close the trailing segment; times shift with OFFSET like notes.
        // A dan without #NEXTSONG has no medley entries at all (CTja.cs:2504-2567 adds
        // DanSongs only on #NEXTSONG), so the parser's implicit note owner stays
        // internal and is not published.
        if self.course.is_dan() && !self.dan_songs.is_empty() {
            let last = self.dan_songs.len() - 1;
            if self.dan_songs[last].end_time_ms < 0.0 {
                self.dan_songs[last].end_time_ms = t;
            }
        }
        let mut dan_songs_out: Vec<DanSong> = if self.course.is_dan() && self.dan_nextsong_seen {
            self.dan_songs
                .iter()
                .map(|b| DanSong {
                    title: if b.title.is_empty() {
                        self.title.clone()
                    } else {
                        b.title.clone()
                    },
                    subtitle: b.subtitle.clone(),
                    genre: b.genre.clone(),
                    file_name: b.file_name.clone(),
                    score_init: b.score_init,
                    score_diff: b.score_diff,
                    level: b.level,
                    level_decimal: b.level_decimal,
                    difficulty: b.difficulty,
                    title_show: b.title_show,
                    exams: b.exams.clone(),
                    tick: self.dan_tick,
                    tick_color: self.dan_tick_color,
                    start_time_ms: b.start_time_ms + shift,
                    end_time_ms: b.end_time_ms + shift,
                })
                .collect()
        } else {
            Vec::new()
        };
        normalize_dan_exam_scopes(&mut dan_songs_out);

        let points: Vec<BranchPoint> = self
            .branch_points
            .iter()
            .enumerate()
            .map(|(index, bp)| BranchPoint {
                time_ms: bp.time_ms + shift,
                judge_time_ms: bp.judge_time_ms + shift,
                level_hold_branches: self
                    .level_hold_branches
                    .get(index)
                    .map(|s| s.iter().copied().collect())
                    .unwrap_or_default(),
                ..bp.clone()
            })
            .collect();

        let range_out = |ranges: &[Rng]| -> Vec<TjaRange> {
            ranges
                .iter()
                .map(|r| TjaRange {
                    start: r.start + shift,
                    end: (if r.end < 0.0 { t } else { r.end }) + shift,
                    branch: r.branch,
                    segment_index: r.segment_index,
                })
                .collect()
        };

        let mut lyrics_out: Vec<TjaLyric> = if self.use_external_lyrics {
            external_lyrics.to_vec()
        } else {
            self.lyrics.clone()
        };
        for l in lyrics_out.iter_mut() {
            l.time_ms += shift;
        }
        lyrics_out.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut section_events: Vec<TjaSection> = self.section_events.clone();
        for s in section_events.iter_mut() {
            s.time_ms += shift;
        }
        section_events.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut video_events = self.video_events.clone();
        for event in video_events.iter_mut() {
            event.time_ms += shift;
        }
        video_events.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));

        let mut jpos = self.jpos_scrolls.clone();
        for j in jpos.iter_mut() {
            j.time_ms += shift;
        }
        jpos.sort_by(|left, right| left.time_ms.total_cmp(&right.time_ms));
        let mut scroll_points = self.scroll_points.clone();
        for sp in scroll_points.iter_mut() {
            sp.time_ms += shift;
        }

        let mut course = TjaCourse {
            custom_commands: self.custom_course.clone(),
            course: self.course.clone(),
            level: self.level,
            level_decimal: self.level_decimal,
            notes: common_notes,
            branch_segments,
            branch_notes,
            bars: bars_shifted,
            common_measures: self.common_measures,
            branch_section_measures: self.section_measures.values().copied().collect(),
            branch_points: points,
            score_init: if self.score_init >= 0 {
                self.score_init
            } else {
                300
            },
            score_diff: if self.score_diff >= 0 {
                self.score_diff
            } else {
                120
            },
            score_mode: if self.score_mode >= 0 {
                self.score_mode
            } else {
                1
            },
            has_branch,
            segment_end_times: self.seg_end_times.iter().map(|t| t + shift).collect(),
            gogo_ranges: range_out(&self.gogo),
            jp_ranges: range_out(&self.jp),
            hb_ranges: range_out(&self.hb),
            section_times: self.section_times.iter().map(|t| t + shift).collect(),
            section_events,
            video_events,
            lyrics: lyrics_out,
            level_hold_times: self.level_hold_times.iter().map(|t| t + shift).collect(),
            jpos_scrolls: jpos,
            scroll_points,
            tempo_changes: self
                .tempo_changes
                .iter()
                .map(|event| TjaTempo {
                    time_ms: event.time_ms + shift,
                    ..*event
                })
                .collect(),
            bpm: if self.bpm > 0.0 { self.bpm } else { 120.0 },
            gauge_type: self.gauge_type,
            boom_rule: self.boom_rule,
            boom_rule_value: self.boom_rule_value,
            chart_end_time_ms: t + shift,
            gauge_increase_mode: self.gauge_increase_mode,
            dan_songs: dan_songs_out,
            tower_lives: if self.course.is_tower() {
                self.tower_lives
            } else {
                None
            },
            tower_type: if self.course.is_tower() {
                self.tower_type.clone()
            } else {
                None
            },
            dan_tick: self.dan_tick,
            dan_tick_color: self.dan_tick_color,
            side: self.side,
            ..Default::default()
        };
        course.init_derived();
        self.courses.push(course);
        self.in_course = false;
    }
}
