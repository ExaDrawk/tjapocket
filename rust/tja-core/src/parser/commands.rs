use super::*;

impl super::Parser {
    pub(super) fn apply_command(&mut self, cmd: &str, arg: &str, _mid_measure: bool) {
        let cmd = cmd.to_ascii_uppercase();
        let (count, idxs) = self.clock_idxs();
        match cmd.as_str() {
            "BPMCHANGE" | "BPM" => {
                if let Some(v) = first_number(arg).filter(|v| v.is_finite() && *v > 0.0) {
                    self.tempo_changes.push(TjaTempo {
                        time_ms: self.cur_time(),
                        bpm: v,
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                    for &i in &idxs[..count] {
                        self.clocks[i].bpm = v;
                    }
                }
            }
            "MEASURE" => {
                let normalized = normalize_whitespace(arg);
                let mut parts = normalized.split('/');
                let n = parts.next().map(str::trim).and_then(first_number);
                let d = parts.next().map(str::trim).and_then(first_number);
                if let (Some(n), Some(d)) = (n, d) {
                    let (n, d) = (truncate_to_i32(n), truncate_to_i32(d));
                    if n > 0 && d > 0 {
                        for &i in &idxs[..count] {
                            self.clocks[i].num = n;
                            self.clocks[i].den = d;
                        }
                    }
                }
            }
            "SCROLL" => {
                let (x, y) = complex_number(arg);
                if x.is_finite() && y.is_finite() {
                    for &i in &idxs[..count] {
                        self.clocks[i].scroll = x as f32;
                        self.clocks[i].scroll_y = y as f32;
                    }
                }
            }
            "DIRECTION" => {
                if let Some(value) = first_number(arg) {
                    // CTja stores scroll direction in the per-branch scroll state.
                    // A direction command inside #E must not leak into #N/#M.
                    for &i in &idxs[..count] {
                        self.clocks[i].scroll_direction = truncate_to_i32(value);
                    }
                }
            }
            "DELAY" => {
                if let Some(v) = first_number(arg).filter(|v| v.is_finite()) {
                    for &i in &idxs[..count] {
                        let c = &mut self.clocks[i];
                        c.delay_ms += v * 1000.0;
                        c.delay_scroll += v * 1000.0 * c.bpm / 15000.0;
                    }
                }
            }
            "GOGOSTART" => {
                for &i in &idxs[..count] {
                    self.clocks[i].gogo = true;
                }
                let scope = self.event_scope();
                let start = self.cur_time();
                self.gogo_open_by_scope.insert(scope, self.gogo.len());
                self.gogo.push(Rng {
                    start,
                    end: -1.0,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                });
            }
            "GOGOEND" => {
                for &i in &idxs[..count] {
                    self.clocks[i].gogo = false;
                }
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.gogo_open_by_scope.remove(&scope) {
                    if let Some(r) = self.gogo.get_mut(idx) {
                        r.end = t;
                    }
                }
            }
            "BARLINE" => {
                for &i in &idxs[..count] {
                    self.clocks[i].bar_visible = true;
                }
                let ci = self.cur_clock_idx();
                let c = self.clocks[ci].clone();
                let bar = TjaBar {
                    time_ms: c.note_time(),
                    visible: true,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                    scroll_position: c.scroll_position(),
                    scroll_mode: c.scroll_mode,
                    scroll: c.scroll,
                    bpm: c.bpm,
                };
                self.seg_for(ci).bars.push(bar);
            }
            "BARLINEON" => {
                for &i in &idxs[..count] {
                    self.clocks[i].bar_visible = true;
                }
            }
            "BARLINEOFF" => {
                for &i in &idxs[..count] {
                    self.clocks[i].bar_visible = false;
                }
            }
            "SUDDEN" => {
                let values = all_numbers(arg);
                if values.len() >= 2 {
                    let show_ms = values[0] * 1000.0;
                    let move_ms = values[1] * 1000.0;
                    // CTja treats sub-millisecond/zero offsets as disabled.
                    let show = if show_ms.is_finite() && show_ms.abs() >= 1.0 {
                        show_ms
                    } else {
                        f64::INFINITY
                    };
                    let move_val = if move_ms.is_finite() && move_ms.abs() >= 1.0 {
                        move_ms.trunc()
                    } else {
                        f64::INFINITY
                    };
                    for &i in &idxs[..count] {
                        self.clocks[i].sudden_show_ms = show;
                        self.clocks[i].sudden_move_ms = move_val;
                    }
                    let scope = self.event_scope();
                    let t = self.cur_time();
                    if let Some(idx) = self.sudden_open_by_scope.remove(&scope) {
                        if let Some(r) = self.sudden.get_mut(idx) {
                            r.end = t;
                        }
                    }
                    if show.is_finite() || move_val.is_finite() {
                        self.sudden_open_by_scope.insert(scope, self.sudden.len());
                        self.sudden.push(Rng {
                            start: t,
                            end: -1.0,
                            branch: self.event_branch(),
                            segment_index: self.event_segment(),
                        });
                    }
                }
            }
            "JPOSSCROLL" => {
                let normalized = normalize_whitespace(arg);
                let parts: Vec<&str> = normalized.split_whitespace().collect();
                let duration = parts.first().and_then(|s| first_number(s));
                let (dx, dy) = complex_number(parts.get(1).copied().unwrap_or(""));
                let direction = parts
                    .get(2)
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(0);
                if let Some(duration) = duration.filter(|_| dx.is_finite() && dy.is_finite()) {
                    let sign = if direction == 0 { -1.0 } else { 1.0 };
                    let time = self.cur_time();
                    let scope_branch = self.event_branch();
                    let scope_segment = self.event_segment();
                    if let Some(previous_index) = self
                        .jpos_scrolls
                        .iter()
                        .rposition(|j| j.branch == scope_branch && j.segment_index == scope_segment)
                    {
                        let previous = self.jpos_scrolls[previous_index].clone();
                        let elapsed = (time - previous.time_ms).max(0.0);
                        if previous.move_duration_ms > 0.0 && elapsed < previous.move_duration_ms {
                            let ratio = elapsed / previous.move_duration_ms;
                            self.jpos_scrolls[previous_index] = JPosScroll {
                                time_ms: previous.time_ms,
                                move_duration_ms: elapsed,
                                delta_x: previous.delta_x * ratio as f32,
                                delta_y: previous.delta_y * ratio as f32,
                                direction: previous.direction,
                                branch: previous.branch,
                                segment_index: previous.segment_index,
                            };
                        }
                    }
                    self.jpos_scrolls.push(JPosScroll {
                        time_ms: time,
                        move_duration_ms: duration.max(0.0) * 1000.0,
                        delta_x: (dx * sign) as f32,
                        delta_y: (dy * sign) as f32,
                        direction,
                        branch: scope_branch,
                        segment_index: scope_segment,
                    });
                }
            }
            "NMSCROLL" => {
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Normal;
                }
                self.hb_mode = false;
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.hb_open_by_scope.remove(&scope) {
                    if let Some(r) = self.hb.get_mut(idx) {
                        r.end = t;
                    }
                }
            }
            "BMSCROLL" => {
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Bm;
                }
                self.hb_mode = false;
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.hb_open_by_scope.remove(&scope) {
                    if let Some(r) = self.hb.get_mut(idx) {
                        r.end = t;
                    }
                }
            }
            "HBSCROLL" => {
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Hb;
                }
                self.hb_mode = true;
                let scope = self.event_scope();
                if !self.hb_open_by_scope.contains_key(&scope) {
                    let start = self.cur_time();
                    self.hb_open_by_scope.insert(scope, self.hb.len());
                    self.hb.push(Rng {
                        start,
                        end: -1.0,
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                }
            }
            "NORM" => {
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.hb_open_by_scope.remove(&scope) {
                    if let Some(r) = self.hb.get_mut(idx) {
                        r.end = t;
                    }
                }
                self.hb_mode = false;
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Normal;
                }
            }
            "SENOTECHANGE" => {
                if let Some(v) = first_number(arg).map(truncate_to_i32).filter(|v| *v >= 1) {
                    self.fixed_senote = Some(v - 1);
                }
            }
            "PARTNERNOTE" => self.partner_note = true,
            "LYRIC" => {
                if !self.use_external_lyrics {
                    self.lyrics.push(TjaLyric {
                        time_ms: self.cur_time(),
                        text: arg.to_string(),
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                }
            }
            "LEVELHOLD" => {
                if (0..=2).contains(&self.branch_target) && !self.level_hold_branches.is_empty() {
                    self.level_hold_branches
                        .last_mut()
                        .unwrap()
                        .insert(self.branch_target);
                } else {
                    self.level_hold_times.push(self.cur_time());
                }
            }
            "NEXTSONG" => {
                // CTja.cs #NEXTSONG: the dan-i medley boundary; fields describe the
                // song that FOLLOWS the boundary. A NEXTSONG before any content
                // names the first song instead of closing it.
                if self.numeric_six_course {
                    self.course = CourseId::parse("Dan");
                }
                if self.course.is_dan() {
                    self.dan_nextsong_seen = true;
                    let parts: Vec<String> = arg
                        .replace('\u{FF0C}', ",")
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .collect();
                    // Kotlin `danActive === danSongs.firstOrNull()`: also true
                    // when BOTH are null (no medley state yet), which makes an
                    // opening #NEXTSONG a complete no-op — no curtain shift.
                    let at_start = self.measure_idx == 0
                        && self.note_buffer.is_empty()
                        && self.cur_time() == 0.0
                        && (self.dan_active == Some(0)
                            || (self.dan_active.is_none() && self.dan_songs.is_empty()));
                    if at_start {
                        // CTja.cs:2516-2520 advances the cursor for the opening
                        // #NEXTSONG too: msDanNextSongDelay 6200, then
                        // AddPreBakedMusicPreTimeMs 2500 (the final MusicPreTimeMs
                        // default, CConfigIni.cs:1055). MusicPreTimeMsOffset 1500
                        // (CConfigIni.cs:582) is added only when a config-file value
                        // is parsed (CConfigIni.cs:2288), so it is not a second shift.
                        // Total 8,700, the same as every later boundary (curtain above).
                        for c in self.clocks.iter_mut() {
                            c.delay_ms += 8_700.0;
                            c.delay_scroll += 8_700.0 * c.bpm / 15000.0;
                        }
                        self.dan_current();
                        let first_start = self.cur_time();
                        if let Some(first) = self.dan_songs.first_mut() {
                            first.start_time_ms = first_start;
                            first.title = parts.first().cloned().unwrap_or_default();
                            first.subtitle = parts.get(1).cloned().unwrap_or_default();
                            first.genre = parts.get(2).cloned().unwrap_or_default();
                            first.file_name = parts.get(3).cloned().unwrap_or_default();
                            if let Some(v) = parts.get(4).and_then(|s| s.parse::<i32>().ok()) {
                                first.score_init = v;
                            }
                            if let Some(v) = parts.get(5).and_then(|s| s.parse::<i32>().ok()) {
                                first.score_diff = v;
                            }
                            if let Some(v) = parts
                                .get(6)
                                .filter(|s| !s.is_empty())
                                .and_then(|s| s.parse::<f64>().ok())
                            {
                                // CTja.cs: Level = max(0, (int)level); the written
                                // value with its decimals is what the skin displays.
                                let level = v.max(0.0);
                                first.level = level as i32;
                                first.level_decimal = Some(level);
                            }
                            if let Some(v) = parts.get(7).and_then(|s| s.parse::<i32>().ok()) {
                                first.difficulty = v.clamp(0, 4);
                            }
                            if let Some(v) = parts.get(8).and_then(|s| parse_csharp_bool(s)) {
                                first.title_show = v;
                            }
                        }
                    } else {
                        let previous = self.dan_current();
                        if self.dan_songs[previous].end_time_ms < 0.0 {
                            self.dan_songs[previous].end_time_ms = self.cur_time();
                        }
                        // Curtain: CTja's msDanNextSongDelay 6200 + the
                        // per-boundary MusicPreTimeMs 2500 shift every later
                        // note (global boundary, unlike branch-scoped #DELAY).
                        for c in self.clocks.iter_mut() {
                            c.delay_ms += 8_700.0;
                            c.delay_scroll += 8_700.0 * c.bpm / 15000.0;
                        }
                        let mut next = DanSongBuilder::new();
                        next.title = parts.first().cloned().unwrap_or_default();
                        next.subtitle = parts.get(1).cloned().unwrap_or_default();
                        next.genre = parts.get(2).cloned().unwrap_or_default();
                        next.file_name = parts.get(3).cloned().unwrap_or_default();
                        next.score_init = parts
                            .get(4)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(-1);
                        next.score_diff = parts
                            .get(5)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(-1);
                        match parts
                            .get(6)
                            .filter(|s| !s.is_empty())
                            .and_then(|s| s.parse::<f64>().ok())
                        {
                            Some(level) => {
                                let level = level.max(0.0);
                                next.level = level as i32;
                                next.level_decimal = Some(level);
                            }
                            None => next.level = 10,
                        }
                        next.difficulty = parts
                            .get(7)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(3)
                            .clamp(0, 4);
                        next.title_show = parts
                            .get(8)
                            .and_then(|s| parse_csharp_bool(s))
                            .unwrap_or(false);
                        next.start_time_ms = self.cur_time();
                        self.dan_songs.push(next);
                        self.dan_active = Some(self.dan_songs.len() - 1);
                    }
                }
            }
            _ => {}
        }
    }
}
