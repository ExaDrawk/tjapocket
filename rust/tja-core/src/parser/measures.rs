use super::parse_impl::split_on_separator_runs;
use super::*;

impl super::Parser {
    pub(super) fn in_ranges(list: &[Rng], t: f64, branch: i32, segment: i32) -> bool {
        list.iter().any(|r| {
            (r.branch < 0 || (r.branch == branch && r.segment_index == segment))
                && t >= r.start
                && (r.end < 0.0 || t < r.end)
        })
    }

    pub(super) fn balloon_list_for(&self, branch: i32) -> &[i32] {
        match branch {
            0 => &self.balloons_branch[0],
            1 => &self.balloons_branch[1],
            2 => &self.balloons_branch[2],
            _ => &self.balloons_common,
        }
    }

    // ---- buffered note feeding: a measure ends ONLY at ',' and may span lines ----

    pub(super) fn flush_measure(&mut self) {
        let buffer = std::mem::take(&mut self.note_buffer);
        let chars: String = buffer.replace(',', "");
        let embedded = std::mem::take(&mut self.pending_embedded);
        let chars_vec: Vec<char> = chars.chars().collect();
        let char_count = chars_vec.len();

        let (clock_count, clock_idx_arr) = self.clock_idxs();
        for &ci in &clock_idx_arr[..clock_count] {
            let c = &mut self.clocks[ci];
            c.char_idx = 0;
            c.char_count = (char_count as i32).max(1);
            c.measure_elapsed_ms = 0.0;
            c.measure_elapsed_scroll = 0.0;
        }

        // content is emitted ONCE (common seg or the targeted branch seg);
        // all common clocks advance in sync so branch clocks stay aligned
        let emit_clock = if self.branch_target < 0 {
            0
        } else {
            self.branch_target as usize
        };
        {
            let c = self.clocks[emit_clock].clone();
            let bar = TjaBar {
                time_ms: c.measure_start_ms + c.delay_ms,
                visible: c.bar_visible,
                branch: self.branch_target,
                segment_index: self.event_segment(),
                scroll_position: c.scroll_position(),
                scroll_mode: c.scroll_mode,
                scroll: c.scroll,
                bpm: c.bpm,
            };
            self.seg_for(emit_clock).bars.push(bar);
            // the measure numbering of CTja.cs:3155-3181: a common measure counts on; a branch measure counts on within its
            // section's path, and each section ends at the longest of its paths (CTja.cs:2955-2972, 3003)
            if self.branch_target < 0 {
                self.common_measures += 1;
            } else {
                let section = self.event_segment().max(0) as usize;
                self.section_measures.entry(section).or_default()[self.branch_target as usize] += 1;
            }
        }

        let mut emb_idx = 0usize;
        for (idx, ch) in chars_vec.iter().take(char_count).enumerate() {
            // run embedded commands up to and including this cursor position
            loop {
                if emb_idx >= embedded.len() || (embedded[emb_idx].0 as i32) > idx as i32 {
                    break;
                }
                let (pos, cm, ar) = embedded[emb_idx].clone();
                emb_idx += 1;
                if cm.eq_ignore_ascii_case("SECTION") {
                    let time = self.cur_time();
                    self.section_times.push(time);
                    self.section_events.push(TjaSection {
                        time_ms: time,
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                } else {
                    let mid = pos > 0 && pos < char_count;
                    self.apply_command(&cm, &ar, mid);
                }
            }
            let ch = *ch;
            let c = self.clocks[emit_clock].clone();
            self.scroll_points.push(TjaScrollPoint {
                time_ms: c.note_time(),
                scroll_position: c.scroll_position(),
                bpm: c.bpm,
                branch: self.branch_target,
            });
            if ch == '8' {
                self.close_roll(emit_clock, c.note_time(), true);
            } else if let Some(kind) = note_type_for(ch) {
                let repeated_roll_head = kind.is_roll()
                    && self.open_rolls[emit_clock]
                        .as_ref()
                        .is_some_and(|open| open.end_time_ms < 0.0);
                if !repeated_roll_head {
                    // TaikoJiro/OpenTaiko compatibility: any non-roll chip
                    // implicitly terminates an unended roll at this cursor.
                    if !kind.is_roll() {
                        self.close_roll(emit_clock, c.note_time(), false);
                    }
                    let mut rn =
                        RawNote::new(kind, c.note_time(), self.branch_target, self.measure_idx);
                    rn.scroll = c.scroll;
                    rn.scroll_y = c.scroll_y;
                    rn.scroll_mode = c.scroll_mode;
                    rn.scroll_position = c.scroll_position();
                    rn.bpm = c.bpm;
                    rn.sudden = c.sudden_show_ms.is_finite()
                        || c.sudden_move_ms.is_finite()
                        || Self::in_ranges(
                            &self.sudden,
                            rn.time_ms,
                            self.branch_target,
                            self.branch_segs.len().wrapping_sub(1) as i32,
                        );
                    rn.jp = self.jp_open_by_scope.contains_key(&self.event_scope())
                        || Self::in_ranges(
                            &self.jp,
                            rn.time_ms,
                            self.branch_target,
                            self.branch_segs.len().wrapping_sub(1) as i32,
                        );
                    rn.hb = c.scroll_mode == ScrollMode::Hb
                        || Self::in_ranges(
                            &self.hb,
                            rn.time_ms,
                            self.branch_target,
                            self.branch_segs.len().wrapping_sub(1) as i32,
                        );
                    rn.sudden_show_ms = c.sudden_show_ms;
                    rn.sudden_move_ms = c.sudden_move_ms;
                    rn.gogo = c.gogo;
                    rn.fixed_senote = self.fixed_senote;
                    rn.partner_note =
                        self.partner_note || kind == NoteType::DonHand || kind == NoteType::KatHand;
                    rn.scroll_direction = c.scroll_direction;
                    rn.id = self.next_note_id;
                    self.next_note_id += 1;
                    if kind.is_balloon() {
                        self.close_roll(emit_clock, c.note_time(), false);
                        let list = self.balloon_list_for(self.branch_target);
                        let bi_idx = (self.branch_target + 1) as usize;
                        let bi =
                            (self.balloon_idx[bi_idx] as usize).min(list.len().saturating_sub(1));
                        rn.balloon_hits = if list.is_empty() { 5 } else { list[bi] };
                        self.balloon_idx[bi_idx] += 1;
                        self.open_rolls[emit_clock] = Some(rn.clone());
                    } else if kind.is_roll() {
                        self.close_roll(emit_clock, c.note_time(), false);
                        self.open_rolls[emit_clock] = Some(rn.clone());
                    }
                    self.seg_for(emit_clock).notes.push(rn);
                }
            } else if ch != '0' {
                // OpenTaiko keeps unknown symbols as timed blanks, but still
                // closes an active roll at that subdivision.
                self.close_roll(emit_clock, c.note_time(), false);
            }
            // OpenTaiko's SENote/partner commands are one-shot note-symbol commands.
            self.fixed_senote = None;
            self.partner_note = false;
            // Advance exactly as CTja.cs does: the next character uses the
            // timing and measure ratio active after this character.
            for &ci in &clock_idx_arr[..clock_count] {
                let advance = &mut self.clocks[ci];
                advance.measure_elapsed_ms += 15000.0 / advance.bpm
                    * (advance.num as f64 / advance.den as f64)
                    * (16.0 / advance.char_count as f64);
                advance.measure_elapsed_scroll +=
                    (advance.num as f64 / advance.den as f64) * (16.0 / advance.char_count as f64);
                advance.char_idx += 1;
            }
        }
        // embedded commands at position len-1 or later-but-≤len-1 that have not run
        while emb_idx < embedded.len() && (embedded[emb_idx].0 as i32) < char_count as i32 {
            let (pos, cm, ar) = embedded[emb_idx].clone();
            emb_idx += 1;
            if cm.eq_ignore_ascii_case("SECTION") {
                let time = self.cur_time();
                self.section_times.push(time);
                self.section_events.push(TjaSection {
                    time_ms: time,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                });
            } else {
                let mid = pos > 0 && pos < char_count;
                self.apply_command(&cm, &ar, mid);
            }
        }
        for &ci in &clock_idx_arr[..clock_count] {
            let c = &mut self.clocks[ci];
            if char_count == 0 {
                c.measure_elapsed_ms = c.measure_dur();
                c.measure_elapsed_scroll = c.measure_scroll_dur();
                let point = TjaScrollPoint {
                    time_ms: c.measure_start_ms + c.delay_ms,
                    scroll_position: c.scroll_position(),
                    bpm: c.bpm,
                    branch: self.branch_target,
                };
                self.scroll_points.push(point);
            }
            c.measure_start_ms += c.measure_elapsed_ms;
            c.measure_start_scroll += c.measure_elapsed_scroll;
            c.char_idx = 0;
            c.char_count = 1;
            c.measure_elapsed_ms = 0.0;
            c.measure_elapsed_scroll = 0.0;
        }
        // A command immediately before the comma belongs to the next cursor.
        while emb_idx < embedded.len() && (embedded[emb_idx].0 as i32) <= char_count as i32 {
            let (pos, cm, ar) = embedded[emb_idx].clone();
            emb_idx += 1;
            if cm.eq_ignore_ascii_case("SECTION") {
                let time = self.cur_time();
                self.section_times.push(time);
                self.section_events.push(TjaSection {
                    time_ms: time,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                });
            } else {
                let mid = pos > 0 && pos < char_count;
                self.apply_command(&cm, &ar, mid);
            }
        }
        self.measure_idx += 1;
        self.pending_embedded = Vec::new();
        if self.in_branch_block && self.branch_style == 2 {
            self.round_robin = (self.round_robin + 1) % 3;
            self.branch_target = -1;
        }
    }

    pub(super) fn feed_note_text(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '#' {
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '#' && chars[j] != ',' {
                    j += 1;
                }
                let body = normalize_whitespace(&chars[i + 1..j].iter().collect::<String>());
                let sp = body.find(char::is_whitespace);
                let cmd = match sp {
                    Some(s) => body[..s].to_ascii_uppercase(),
                    None => body.to_ascii_uppercase(),
                };
                let arg = match sp {
                    Some(s) => body[s..].trim().to_string(),
                    None => String::new(),
                };
                if self.note_buffer.is_empty() {
                    self.apply_command(&cmd, &arg, false);
                } else {
                    self.pending_embedded
                        .push((self.note_buffer.chars().count(), cmd, arg));
                }
                i = j;
            } else {
                if !ch.is_whitespace() {
                    self.note_buffer.extend(ch.to_uppercase());
                }
                if ch == ',' {
                    self.flush_measure();
                }
                i += 1;
            }
        }
    }

    pub(super) fn start_branch(&mut self, arg: &str) {
        // CTja resets one-shot note-symbol commands when a branch section starts.
        // An unended common roll cannot cross a branch boundary. Close it at
        // the split cursor before branch-local clocks start accumulating.
        let branch_start_time = self.cur_time();
        let has_open_roll = self
            .open_rolls
            .iter()
            .flatten()
            .any(|n| n.end_time_ms < 0.0);
        for clock in 0..3 {
            self.close_roll(clock, branch_start_time, false);
        }
        // Kotlin max(): close_roll only applies when end < 0, matching the
        // `if (note.endTimeMs < 0) note.endTimeMs = maxOf(...)` guard.
        self.open_rolls = [None, None, None];
        self.fixed_senote = None;
        self.partner_note = false;
        let normalized_arg = normalize_whitespace(arg);
        // Kotlin split(Regex("[,\\s]+")): separator runs collapse to one split,
        // and a leading separator yields a leading empty token.
        let parts: Vec<&str> = split_on_separator_runs(&normalized_arg);
        let raw_token = parts.first().copied().unwrap_or("");
        let normalized = raw_token.to_ascii_lowercase();
        let less_prefix = normalized.starts_with('l');
        let condition_token = normalized
            .strip_prefix('l')
            .unwrap_or(&normalized)
            .split('-')
            .next()
            .unwrap_or("")
            .to_string();
        let regular_only_token = normalized
            .split_once('-')
            .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(&condition_token));
        let parsed_normal = parts
            .get(1)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let parsed_expert = parts
            .get(2)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let valid_condition = matches!(
            condition_token.as_str(),
            "p" | "pp" | "jb" | "r" | "rb" | "s" | "d" | "jp" | "jg"
        ) && parsed_normal.is_some()
            && parsed_expert.is_some();
        self.cond_type = if valid_condition {
            condition_token.clone()
        } else {
            String::new()
        };
        self.cond_less = valid_condition
            && (less_prefix
                || parts
                    .get(3)
                    .map(|s| s.eq_ignore_ascii_case("l"))
                    .unwrap_or(false));
        self.cond_n = parsed_normal.unwrap_or(0.0);
        self.cond_e = parsed_expert.unwrap_or(0.0);
        self.cond_regular_only = valid_condition && regular_only_token;
        self.cond_big_only = valid_condition
            && condition_token != "s"
            && !self.cond_regular_only
            && (condition_token == "d"
                || raw_token
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_uppercase())
                    .unwrap_or(false));
        self.in_branch_block = true;
        self.round_robin = 0;
        self.branch_style = 0;
        // CTja.GetBranchJudgeChipTime: decide at the last real bar line;
        // roll conditions include the end of the last roll in that measure.
        // Hidden bar lines still count. Do this before adding the new segment.
        let segments = std::iter::once(&self.common).chain(
            self.branch_segs
                .iter()
                .flat_map(|branches| branches.iter().flatten()),
        );
        let last_bar = segments
            .clone()
            .flat_map(|seg| &seg.bars)
            .map(|bar| bar.time_ms)
            .reduce(f64::max)
            .unwrap_or(-4.0 * 60_000.0 / self.bpm);
        let mut judge_time_ms = last_bar;
        if matches!(self.cond_type.as_str(), "r" | "rb") {
            let last_end = segments
                .flat_map(|seg| &seg.notes)
                .filter(|note| note.end_time_ms >= 0.0)
                .map(|note| note.end_time_ms)
                .reduce(f64::max)
                .unwrap_or(last_bar);
            judge_time_ms = if has_open_roll {
                branch_start_time
            } else {
                last_end.max(last_bar).min(branch_start_time).max(last_bar)
            };
        }
        self.branch_segs.push([None, None, None]);
        self.level_hold_branches.push(Default::default());
        self.branch_points.push(BranchPoint {
            time_ms: self.cur_time(),
            judge_time_ms,
            cond_type: self.cond_type.clone(),
            threshold_normal: self.cond_n,
            threshold_expert: self.cond_e,
            less_than: self.cond_less,
            segment_index: (self.branch_segs.len() - 1) as i32,
            big_only: self.cond_big_only,
            regular_only: self.cond_regular_only,
            level_hold_branches: Vec::new(),
        });
    }

    pub(super) fn end_branch(&mut self) {
        // Do not carry a pending SENote/partner marker into the common chart.
        self.fixed_senote = None;
        self.partner_note = false;
        let end_idx = if (0..=2).contains(&self.branch_target) {
            self.branch_target as usize
        } else {
            // Kotlin maxByOrNull: first index reaching the maximum note time.
            let mut best = 0usize;
            let mut best_time = f64::NEG_INFINITY;
            for (i, clock) in self.clocks.iter().enumerate() {
                let t = clock.note_time();
                if t > best_time {
                    best_time = t;
                    best = i;
                }
            }
            best
        };
        // #BRANCHEND is a hard cursor boundary. A roll started in one
        // branch must not remain open while post-branch common notes advance.
        let branch_end_time = self.clocks[end_idx].note_time();
        for clock in 0..3 {
            self.close_roll(clock, branch_end_time, false);
        }
        self.open_rolls = [None, None, None];
        self.in_branch_block = false;
        self.branch_target = -1;
        if !self.branch_segs.is_empty() {
            let end_clock = self.clocks[end_idx].clone();
            for slot in &mut self.clocks {
                *slot = end_clock.clone();
            }
            self.seg_end_times.push(end_clock.note_time());
        }
    }
}
