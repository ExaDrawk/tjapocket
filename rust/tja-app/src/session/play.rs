use super::*;

impl Session {
    /// Bakes the dan curtain's song texts now (CStageSongLoading.cs:407-421): the skin's
    /// glyph cache keeps each baked line, as C#'s TitleTextureKey dictionary does
    /// (TitleTextureKey.cs:14-22). The dan plate is not baked: its Lua activity advances
    /// on each draw, so drawing it early would shift its frame.
    pub fn warm_dan_curtain_text(&mut self) {
        let songs: Vec<(String, String, String)> = self
            .engine
            .course()
            .dan_songs
            .iter()
            .map(|song| {
                (
                    song.title.clone(),
                    song.subtitle.clone(),
                    song.genre.clone(),
                )
            })
            .collect();
        let Some(skin) = self.skin.as_mut() else {
            return;
        };
        let gs = (1920.0 / skin.resolution.0.max(1.0)).min(1080.0 / skin.resolution.1.max(1.0));
        let mut pixels = vec![0u32; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        for (index, (title, subtitle, genre)) in songs.iter().enumerate() {
            let panel_genre = skin.dan_panel_genre(genre);
            skin.draw_game_panel_labels(&mut frame, title, &panel_genre, 0.0, gs);
            let elapsed_ms = if index == 0 { 3000.0 } else { 4000.0 };
            skin.draw_dan_song_title(&mut frame, gs, title, subtitle, elapsed_ms, index == 0);
        }
    }

    /// `user_note_offset_ms` is a real-time shift (the Android audio clock subtracts it in real ms),
    /// so in practice it is converted to chart ms with the practice rate. Normal play: unchanged.
    pub(super) fn note_offset_chart_ms(&self) -> f64 {
        tja_core::real_ms_to_chart_ms(
            self.training.enabled.then_some(self.training.rate),
            self.note_offset_ms,
        )
    }

    /// Master clock: what the listener hears right now. A debug chart freeze
    /// pins it to the requested chart millisecond exactly.
    pub fn now_ms(&self) -> f64 {
        if let Some(frozen) = self.debug_chart_ms {
            return frozen;
        }
        if let Some(time) = self.training.preview_ms {
            return time;
        }
        let target =
            self.clock.played_time() * 1000.0 * self.training.rate - self.note_offset_chart_ms();
        if self.training.paused {
            if let Some(start) = self.training.scroll_start {
                let p = (start.elapsed().as_secs_f64() * 1000.0
                    / self.training.scroll_ms.max(0.001))
                .clamp(0.0, 1.0);
                return self.training.scroll_from
                    + (target - self.training.scroll_from) * (1.0 - (1.0 - p).powi(2)).sqrt();
            }
        }
        target
    }

    pub fn dan_audio_error(&self) -> Option<&str> {
        self.dan_audio_missing
            .first()
            .map(String::as_str)
            .or_else(|| {
                self.dan_audio
                    .as_ref()
                    .and_then(|loader| loader.error.as_deref())
            })
    }

    /// How many dan songs had no playable audio (missing file or failed decode).
    pub fn dan_audio_missing_count(&self) -> usize {
        self.dan_audio_missing.len()
            + self
                .dan_audio
                .as_ref()
                .map_or(0, |loader| usize::from(loader.error.is_some()))
    }

    /// The play's single audio notice: the first missing song's name, once. Later checks of the
    /// same play (every frame of every activity instance) get None, so one course warns once.
    pub fn take_dan_audio_warning(&mut self) -> Option<String> {
        if self.dan_audio_warning_shown {
            return None;
        }
        let warning = self.dan_audio_error().map(str::to_owned)?;
        self.dan_audio_warning_shown = true;
        Some(warning)
    }
    /// Seek commands require a drained Android audio pump; live options preserve the clock.
    pub fn training_command(&mut self, command: i32, value: f64) {
        if !self.training.enabled || !value.is_finite() {
            return;
        }
        if command == 18 || command == 19 {
            if !self.training.paused {
                return;
            }
            self.training.fixed_bpm = if command == 18 {
                value.clamp(0.0, 2000.0)
            } else {
                0.0
            };
            self.training.fixed_scroll = if command == 19 {
                value.clamp(0.0, 200.0)
            } else {
                0.0
            };
            if self.training.fixed_bpm > 0.0 {
                self.layout.px_per_beat /= self.training.scroll_speed.max(0.1) as f32;
                self.training.scroll_speed = 1.0;
            }
            self.replace_visual_scroll(
                self.training.fixed_bpm / self.training.rate,
                self.training.fixed_scroll,
            );
            self.fixed_scroll_active = self.training.original_course.is_some();
            self.snapshot_dirty = true;
            return;
        }
        if command == 5 {
            let measure = if self.training.paused {
                self.training.measure
            } else {
                self.training
                    .measures
                    .partition_point(|t| *t <= self.now_ms())
                    .saturating_sub(1)
            };
            match self.training.bookmarks.binary_search(&measure) {
                Ok(index) => {
                    self.training.bookmarks.remove(index);
                }
                Err(index) => self.training.bookmarks.insert(index, measure),
            }
            return;
        }
        if matches!(command, 8..=10) {
            match command {
                8 => {
                    self.auto_play = !self.auto_play;
                    self.input_dispatch_ms = None;
                    self.engine.training_live_options(self.auto_play, None);
                }
                9 => {
                    self.training.branch = (value as i32).clamp(0, 2);
                    self.engine
                        .training_live_options(self.auto_play, Some(self.training.branch));
                }
                10 => {
                    let previous = self.training.scroll_speed.max(0.1);
                    self.training.scroll_speed =
                        ((previous * 10.0).round() + value).clamp(1.0, 2000.0) / 10.0;
                    self.layout.px_per_beat *= (self.training.scroll_speed / previous) as f32;
                }
                _ => {}
            }
            self.snapshot_dirty = true;
            return;
        }
        if command == 16 {
            if self.training.paused {
                let end = self.engine.course().chart_end_time_ms.max(1.0);
                let time = value.clamp(0.0, end);
                self.training.preview_ms = Some(time);
                self.training.measure = self
                    .training
                    .measures
                    .partition_point(|t| *t <= time)
                    .saturating_sub(1);
                self.snapshot_dirty = true;
            }
            return;
        }
        let scroll_from = self.now_ms();
        self.training.preview_ms = None;
        if command == 0 {
            let time = self.now_ms();
            self.training.measure = self
                .training
                .measures
                .partition_point(|t| *t <= time)
                .saturating_sub(1);
            self.training.paused = true;
        } else if command == 11 {
            self.training.playback_start_ms = scroll_from;
            self.training.paused = false;
        } else if !self.training.paused {
            return;
        }
        match command {
            1 => {
                self.training.measure = (self.training.measure as i64 + value as i64)
                    .clamp(0, self.training.measures.len() as i64 - 1)
                    as usize
            }
            15 => {
                self.training.measure = self
                    .training
                    .measures
                    .partition_point(|time| *time <= value)
                    .saturating_sub(1)
                    .min(self.training.measures.len() - 1)
            }
            2 => self.training.measure = 0,
            3 => self.training.measure = self.training.measures.len() - 1,
            4 => {
                self.training.rate =
                    ((self.training.rate * 10.0).round() + value).clamp(3.0, 200.0) / 10.0;
                self.engine.set_practice_rate(Some(self.training.rate));
                if self.training.fixed_bpm > 0.0 {
                    self.replace_visual_scroll(self.training.fixed_bpm / self.training.rate, 0.0);
                }
            }
            6 => {
                if let Some(m) = self
                    .training
                    .bookmarks
                    .iter()
                    .rev()
                    .find(|m| self.training.measures[**m] < scroll_from - 0.5)
                {
                    self.training.measure = *m;
                }
            }
            7 => {
                if let Some(m) = self
                    .training
                    .bookmarks
                    .iter()
                    .find(|m| self.training.measures[**m] > scroll_from + 0.5)
                {
                    self.training.measure = *m;
                }
            }
            12 => {
                if let Some(m) = self
                    .training
                    .bookmarks
                    .iter()
                    .rev()
                    .find(|m| **m <= self.training.measure)
                {
                    self.training.measure = *m;
                }
            }
            13 => {
                if let Some(m) = self
                    .training
                    .bookmarks
                    .iter()
                    .find(|m| **m >= self.training.measure)
                {
                    self.training.measure = *m;
                }
            }
            _ => {}
        }
        self.training.scroll_from = scroll_from;
        self.training.scroll_start = if matches!(command, 1..=3) && self.training.scroll_ms > 0.0 {
            Some(Instant::now())
        } else {
            None
        };
        let time = match command {
            0 | 11 => scroll_from,
            17 => self.training.playback_start_ms,
            _ => self.training.measures[self.training.measure],
        };
        self.training.measure = self
            .training
            .measures
            .partition_point(|t| *t <= time)
            .saturating_sub(1);
        self.engine
            .training_seek(time, self.auto_play, self.training.branch);
        let note_offset_chart_ms = self.note_offset_chart_ms();
        self.clock
            .reset((time + note_offset_chart_ms) / 1000.0 / self.training.rate);
        self.mixer.seek_frame(
            ((time + note_offset_chart_ms).max(0.0) * self.clock.sample_rate() as f64 / 1000.0)
                as u64,
        );
        self.last_advanced_frame = 0;
        self.end_seen = false;
        self.result_start_ms = None;
        self.result_wall_start = None;
        self.roll_hud_event = None;
        self.balloon_actor_event = None;
        self.kusudama_result = None;
        self.kusudama_starts.clear();
        self.combo_balloon = None;
        self.judge_anim = None;
        self.character_misses = 0;
        self.score_rank_start_ms = [None; 7];
        self.combo_animation = tja_render::ComboAnimation::new(time);
        self.runners.clear();
        self.flying_hits.clear();
        self.hit_impacts.clear();
        self.drum_requests.clear();
        self.judge_queue.clear();
        self.score_add_value = 0;
        self.score_pulse_start_ms = None;
        self.combo_milestone_start_ms = None;
        self.lane_flash_hit_ms = [f64::NEG_INFINITY; 3];
        self.lane_flash_terminal_seen = [false; 3];
        self.combo_for_animation = 0;
        self.displayed_score = 0;
        self.input_dispatch_ms = None;
        self.reset_input_timeline();
        self.snapshot_dirty = true;
    }

    pub fn background_color(&self) -> u32 {
        self.layout.background_color
    }

    pub fn judge_meter_data(&self, width: usize, height: usize) -> ([i64; 4], f32) {
        let result = self.engine.result();
        (
            [result.perfect, result.good, result.bad, result.roll_hits],
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y),
        )
    }

    pub fn training_enabled(&self) -> bool {
        self.training.enabled
    }

    pub fn base_bpm(&self) -> f64 {
        self.training.base_bpm
    }

    pub fn training_state(&self) -> String {
        if !self.training.enabled {
            return "{}".into();
        }
        let time = self.now_ms();
        let measure = if self.training.paused {
            self.training.measure
        } else {
            self.training
                .measures
                .partition_point(|t| *t <= time)
                .saturating_sub(1)
        };
        let course = self.engine.course();
        let end = course
            .chart_end_time_ms
            .max(self.mixer.bgm_duration_frames() as f64 * 1000.0 / self.clock.sample_rate() as f64)
            .max(1.0);
        let entering = self.fifo_start.is_some()
            && self.fifo_start_epoch.is_none_or(|epoch| {
                epoch.elapsed().as_secs_f64() * 1000.0
                    < tja_skin::song_loading::FIFO_FADE_IN_VISUAL_MS
            });
        serde_json::json!({"entering":entering,"scrolling":self.training.paused && self.training.scroll_start.is_some_and(|t|t.elapsed().as_secs_f64()*1000.0<self.training.scroll_ms),"paused":self.training.paused,"ended":self.engine.finished(),"measure":measure+1,"course":self.selected_course_index,
            "count":self.training.measures.len(),"rate":self.training.rate,"time":time,"end":end,
            "hasBranches":!course.branch_points.is_empty(),"scrollSpeed":self.training.scroll_speed,"fixedBpm":self.training.fixed_bpm,"fixedScroll":self.training.fixed_scroll,"baseBpm":self.training.base_bpm,"furthest":self.training.furthest,"auto":self.auto_play,"branch":self.training.branch,
            "bookmarks":self.training.bookmarks.iter().map(|i|serde_json::json!([i+1,self.training.measures[*i]])).collect::<Vec<_>>(),
            "playbackStart":self.training.playback_start_ms,"gogoRanges":course.gogo_ranges.iter().map(|r|[r.start,r.end]).collect::<Vec<_>>(),
            "gogo":course.gogo_ranges.iter().map(|r|r.start).collect::<Vec<_>>()}).to_string()
    }

    pub fn set_player_volumes(&mut self, music: f32, effects: f32, voice: bool) {
        if !music.is_finite() || !effects.is_finite() {
            return;
        }
        self.music_volume = music.clamp(0.0, 1.0);
        self.se_volume = self.base_se_volume * effects.clamp(0.0, 1.0);
        self.voice_enabled = voice;
        self.mixer
            .set_music_gain(self.base_song_volume * self.music_volume, self.music_volume);
    }

    /// Re-apply the user-facing settings parsed from the same layout overlay
    /// the session was created with. Content choices (skin, fonts, actor
    /// images, hit sound banks) and the audio-rate custom speed are left to
    /// the next performance; everything judgement- and audio-timing-related
    /// is applied immediately.
    pub fn apply_player_settings(&mut self, layout_ini: &str) {
        let settings = PlayerSettings::parse(layout_ini);
        // --- Volumes (identical semantics to set_player_volumes) ---
        let music = settings.number("user_music_volume", 100.0, 0.0, 100.0) as f32 / 100.0;
        let effects = settings.number("user_effects_volume", 100.0, 0.0, 100.0) as f32 / 100.0;
        if let Some(voice) = settings.finite_number("user_voice") {
            self.voice_enabled = voice != 0.0;
        }
        self.set_player_volumes(music, effects, self.voice_enabled);
        // --- Timing ---
        self.note_offset_ms = settings.number("user_note_offset_ms", 0.0, -500.0, 500.0);
        self.judge_offset = settings.number("user_judge_offset", 0.0, -250.0, 250.0) as f32;
        // --- Scroll speed (visual spacing multiplier) ---
        let scroll = settings.number("user_scroll_speed", 0.0, 0.0, 20.0);
        let factor = if scroll > 0.0 { scroll as f32 } else { 1.0 };
        if self.fixed_scroll_active {
            // px is raw while fixed scroll is active; track the request so
            // disabling fixed restores the up-to-date factor.
            self.applied_scroll_factor = factor;
        } else if (factor - self.applied_scroll_factor).abs() > 1e-6 {
            self.layout.px_per_beat = self.base_px_per_beat * factor;
            self.applied_scroll_factor = factor;
            self.visible_bar_index = VisibleBarIndex::new(&self.engine.course().bars, &self.layout);
        }
        // --- Engine judgement settings ---
        let judge_big_notes = settings.number("user_big_single", 1.0, 0.0, 1.0) == 0.0;
        let judge_nearest = settings.number("user_judge_nearest", 0.0, 0.0, 1.0) != 0.0;
        if let Some(auto_play) = settings.finite_number("user_auto_play") {
            self.auto_play = auto_play != 0.0;
            self.input_dispatch_ms = None;
        }
        self.engine
            .set_rolls_per_sec(Some(rolls_per_sec_setting(&settings)));
        self.engine
            .set_balloon_hits_per_sec(Some(balloon_hits_per_sec_setting(&settings)));
        self.engine.apply_runtime_settings(
            settings.custom_judge_windows(),
            Some(settings.scoring()),
            Some(self.auto_play),
            Some(judge_nearest),
            Some(judge_big_notes),
        );
        // --- 見た目速度固定 (fixed visual scroll) ---
        let (fixed_bpm, fixed_scroll) = settings.fixed_scroll();
        self.apply_fixed_scroll_settings(fixed_bpm, fixed_scroll);
        self.snapshot_dirty = true;
    }

    /// Switch the engine's visual scroll without restarting. Training sessions
    /// divide by the practice rate like commands 18/19; ordinary playback keeps
    /// the raw value. The pristine course is rebuilt in both cases.
    pub(super) fn apply_fixed_scroll_settings(&mut self, fixed_bpm: f64, fixed_scroll: f64) {
        let fixed_bpm = fixed_bpm.clamp(0.0, 2000.0);
        let fixed_scroll = if fixed_bpm > 0.0 {
            0.0
        } else {
            fixed_scroll.clamp(0.0, 200.0)
        };
        let active = fixed_bpm > 0.0 || fixed_scroll > 0.0;
        if !active && !self.fixed_scroll_active {
            return;
        }
        if self.training.enabled {
            if !self.training.paused {
                return;
            }
            let rate = self.training.rate;
            if fixed_bpm > 0.0 && self.training.scroll_speed != 1.0 {
                self.layout.px_per_beat /= self.training.scroll_speed.max(0.1) as f32;
                self.training.scroll_speed = 1.0;
            }
            self.replace_visual_scroll(fixed_bpm / rate, fixed_scroll);
            self.training.fixed_bpm = fixed_bpm;
            self.training.fixed_scroll = fixed_scroll;
            self.fixed_scroll_active = active;
            return;
        }
        if active && !self.fixed_scroll_active {
            self.layout.px_per_beat /= self.applied_scroll_factor.max(0.001);
        } else if !active && self.fixed_scroll_active {
            self.layout.px_per_beat *= self.applied_scroll_factor.max(0.001);
        }
        self.replace_visual_scroll(fixed_bpm, fixed_scroll);
        self.fixed_bpm = fixed_bpm;
        self.fixed_scroll = fixed_scroll;
        self.fixed_scroll_active = active;
    }

    pub(super) fn replace_visual_scroll(&mut self, fixed_bpm: f64, fixed_scroll: f64) {
        // Only a session with a visual override needs to keep the authored course.
        let course = if fixed_bpm > 0.0 || fixed_scroll > 0.0 {
            let original = self
                .training
                .original_course
                .get_or_insert_with(|| self.engine.course().clone());
            let mut course = original.clone();
            set_visual_scroll(&mut course, fixed_bpm, fixed_scroll);
            course
        } else if let Some(original) = self.training.original_course.take() {
            original
        } else {
            return;
        };
        self.engine.training_replace_visual_course(course);
        self.visible_bar_index = VisibleBarIndex::new(&self.engine.course().bars, &self.layout);
    }

    /// Integer raster size from the active skin's gameplay layout.
    pub fn logical_resolution(&self) -> Option<(usize, usize)> {
        let dimension = |value: f32| {
            (value.is_finite() && (1.0..=4096.0).contains(&value)).then(|| value.round() as usize)
        };
        Some((
            dimension(self.layout.resolution_x)?,
            dimension(self.layout.resolution_y)?,
        ))
    }

    pub fn report_played(&mut self, played_frames_total: u64) {
        self.clock.note_played(played_frames_total);
        self.advance_playhead();
    }

    pub fn guard_input_dispatch(&mut self) {
        if !self.auto_play && self.replay_playback.is_none() {
            self.input_dispatch_ms = Some(self.now_ms());
        }
    }

    /// Called only after earlier dispatched inputs have been applied, using
    /// the same audio/monotonic mapping as those inputs. Android can deliver
    /// an older hardware event after this UI phase. Reserve one bad-window
    /// interval for that delivery before committing automatic misses. Taps
    /// still use their original timestamps and unchanged judgement windows.
    pub fn confirm_input_dispatch(
        &mut self,
        timestamp_ns: u64,
        sampled_ns: u64,
        played_frame: u64,
    ) {
        let Some(previous) = self.input_dispatch_ms else {
            return;
        };
        let Some(timeline) = AudioTimeline::new(
            Timestamp::from_nanos(sampled_ns),
            played_frame.min(i64::MAX as u64) as i64,
            self.clock.sample_rate(),
        )
        .ok() else {
            return;
        };
        let frame = timeline.frame_for(InputEvent::new(
            InputKind::DonLeft,
            Timestamp::from_nanos(timestamp_ns),
        ));
        let delivered_through =
            self.audio_ms_at_frame(frame, timeline.sample_rate()) - self.engine.windows().2;
        self.input_dispatch_ms = Some(previous.max(delivered_through));
    }

    /// Advance chart state from the audio clock, independently of rendering.
    /// This is called from the platform playback-head callback, so 60/90/120/
    /// 144 Hz presentation cannot change judgement, branching, autoplay, or
    /// result timing.
    pub(super) fn advance_playhead(&mut self) {
        if self.training.enabled && self.training.paused {
            return;
        }
        if let Some(target) = self.debug_chart_ms {
            // One exact step to the frozen chart time: judging, scoring and the
            // score/combo animations all see `target` and nothing in between, so
            // the drawn frame is the state at that chart millisecond.
            if self.debug_chart_applied == Some(target) {
                return;
            }
            self.debug_chart_applied = Some(target);
            self.last_advanced_frame = self.clock.played_frames();
            self.apply_replay_until(target);
            self.engine.update(target);
            self.consume_judge_events();
            self.update_combo_animation(target);
            self.engine.dan_judge_tick();
            self.play_dan_sounds();
            self.observe_finished(target);
            self.observe_score(target);
            self.snapshot_dirty = true;
            return;
        }
        let played_frame = self.clock.played_frames();
        if played_frame == self.last_advanced_frame {
            return;
        }
        self.last_advanced_frame = played_frame;
        let t = self
            .input_dispatch_ms
            .filter(|_| !self.auto_play && self.replay_playback.is_none())
            .map_or(self.now_ms(), |confirmed| self.now_ms().min(confirmed));
        self.apply_replay_until(t);
        self.engine.update(t);
        self.consume_judge_events();
        self.update_combo_animation(t);
        self.engine.dan_judge_tick();
        self.play_dan_sounds();
        self.observe_finished(t);
        self.observe_score(t);
        self.snapshot_dirty = true;
    }

    pub(super) fn observe_finished(&mut self, t: f64) {
        if self.training.enabled {
            self.training.furthest = self.training.furthest.max(t);
            return;
        }
        if self.engine.finished() {
            self.end_seen = true;
            if self.result_start_ms.is_none() {
                self.result_start_ms = Some(t);
                self.result_wall_start = Some(Instant::now());
                let result = self.engine.result();
                let mode =
                    tja_skin::ending::EndingMode::for_result(self.selected_course_index, &result);
                let sound = mode
                    .sound_candidates()
                    .iter()
                    .find_map(|path| self.ending_sounds.get(*path).cloned());
                if let Some(sound) = sound.filter(|_| self.voice_enabled) {
                    self.play_se(sound);
                }
            }
            self.start_result_bgm_if_ready();
            self.observe_result_sounds();
        }
    }

    pub(super) fn start_result_bgm_if_ready(&mut self) {
        if self.result_bgm_started || !self.end_seen() {
            return;
        }
        self.result_bgm_started = true;
        self.ending_skin = None;
        if let Some(skin) = self.skin.as_mut() {
            skin.release_kusudama_script();
        }
        self.mixer.play_background(
            self.result_bgm_intro.clone(),
            self.result_bgm.clone(),
            self.music_volume,
        );
    }

    /// results_dan's sounds at the times OpenTaiko's Lua plays them (`ResultSkin::take_dan_result_sounds`).
    pub(super) fn observe_dan_result_sounds(&mut self, elapsed: f64) {
        let score = self.engine.result().score;
        let due: Vec<(String, Arc<DecodedAudio>)> = {
            let Some(skin) = self.result_skin.as_mut() else {
                return;
            };
            let sounds = skin.take_dan_result_sounds(elapsed, score);
            sounds
                .into_iter()
                .filter_map(|sound| {
                    let (file, _) = skin.dan_result_sound_file(sound)?;
                    self.dan_result_sounds
                        .iter()
                        .find(|(name, _)| *name == file)
                        .map(|(name, audio)| (name.clone(), audio.clone()))
                })
                .collect()
        };
        for (file, audio) in due {
            // Debug note that a dan result sound plays (stderr, logcat). The file names the sound.
            let seconds = audio.samples.len() as f64
                / (audio.sample_rate.max(1) as f64 * audio.channels.max(1) as f64);
            crate::debug_log::log(
                "TjaDanResultSound",
                &format!("played {file} seconds={seconds:.2}"),
            );
            self.play_se(audio);
        }
    }

    pub(super) fn observe_result_sounds(&mut self) {
        if !self.end_seen() || self.result_presentation_held {
            return;
        }
        if self.selected_course_index >= 5 {
            let elapsed = self.result_clock_ms();
            self.observe_dan_result_sounds(elapsed);
            return;
        }
        let result = self.engine.result();
        let elapsed = self.ending_elapsed_ms() - self.ending_duration_ms;
        let timeline = tja_skin::result::ResultTimeline::new(elapsed, result.gauge);
        let counts = timeline.counts_start_ms();
        let score = timeline.score_start_ms();
        let ranked = tja_core::score_rank_with_ceiling(result.score, result.rank_ceiling) > 0;
        let events = [
            (2000.0, 0, true),
            (counts, 1, true),
            (counts + 420.0, 1, true),
            (counts + 840.0, 1, true),
            (counts + 1260.0, 1, true),
            (counts + 1680.0, 1, true),
            (score, 2, true),
            (score + 1180.0, 3, ranked),
            (score + 2680.0, 4, result.cleared),
            (
                timeline.mountain_start_ms(),
                if result.cleared { 5 } else { 6 },
                true,
            ),
        ];
        for (index, (at, sound_index, enabled)) in events.into_iter().enumerate() {
            let bit = 1 << index;
            if elapsed < at || self.result_sound_mask & bit != 0 {
                continue;
            }
            self.result_sound_mask |= bit;
            if !enabled || (sound_index >= 5 && !self.voice_enabled) {
                continue;
            }
            if let Some(sound) = self.result_sounds[sound_index].clone() {
                if sound_index == 0 && result.gauge < 100.0 {
                    let mut sound = (*sound).clone();
                    let frames =
                        (result.gauge.max(0.0).floor() / 2.0 * 59.0 * sound.sample_rate as f64
                            / 1000.0) as usize;
                    sound
                        .samples
                        .truncate(frames.saturating_mul(sound.channels as usize));
                    self.play_se(Arc::new(sound));
                } else {
                    self.play_se(sound);
                }
            }
        }
    }

    pub(super) fn observe_score(&mut self, t: f64) {
        let current_score = self.engine.score().max(0) as u64;
        if current_score > self.displayed_score {
            for (index, threshold) in tja_core::score_rank_thresholds(self.engine.rank_ceiling())
                .into_iter()
                .enumerate()
            {
                if current_score >= threshold as u64 && self.score_rank_start_ms[index].is_none() {
                    self.score_rank_start_ms[index] = Some(t);
                }
            }
            self.score_add_value = current_score - self.displayed_score;
            self.score_add_start_ms = t;
            // OpenTaiko restarts an unfinished bounce at step 1, else step 0.
            let active = self
                .score_pulse_start_ms
                .is_some_and(|start| t - start < 143.0);
            self.score_pulse_start_ms = Some(t - if active { 13.0 } else { 0.0 });
            self.displayed_score = current_score;
        }
    }

    pub(super) fn update_combo_animation(&mut self, t: f64) {
        let combo = self.engine.combo().max(0) as u32;
        for threshold in [50, 300] {
            if self.combo_for_animation < threshold && combo >= threshold {
                self.combo_milestone_start_ms = Some(t);
            }
        }
        self.combo_for_animation = combo;
    }

    pub fn score(&self) -> i64 {
        self.engine.score()
    }

    pub fn combo(&self) -> i64 {
        self.engine.combo()
    }

    pub fn finished(&self) -> bool {
        self.engine.finished()
    }

    pub fn end_seen(&self) -> bool {
        self.end_seen && self.ending_elapsed_ms() >= self.ending_duration_ms
    }

    pub fn hold_result_presentation(&mut self, held: bool) {
        if !held && self.result_presentation_held {
            self.result_wall_start = Some(
                Instant::now()
                    - std::time::Duration::from_secs_f64(self.ending_duration_ms / 1000.0),
            );
        }
        self.result_presentation_held = held;
        self.snapshot_dirty = true;
    }

    /// Debug builds: hold the result presentation clock at `ms` since the
    /// result appeared (the dan result host probe's 5133ms verdict frame and
    /// 6333ms details frame). `None` restores the live clock.
    pub fn set_debug_scene_ms(&mut self, ms: Option<f64>) {
        self.debug_scene_ms = ms.filter(|value| value.is_finite() && *value >= 0.0);
        self.snapshot_dirty = true;
    }

    /// The result presentation's animation clock: its single definition, shared
    /// by the snapshot and the debug scene log.
    pub fn result_clock_ms(&self) -> f64 {
        if let Some(frozen) = self.debug_scene_ms {
            frozen
        } else if self.result_presentation_held {
            0.0
        } else {
            (self.ending_elapsed_ms() - self.ending_duration_ms).max(0.0)
        }
    }

    /// Debug builds: render the chart at exactly `ms`. The playhead, judging,
    /// score and animations all advance to that millisecond in one step, so the
    /// drawn frame is the state at `ms` (the audio is paused by the caller).
    /// `None` returns to the played audio clock.
    pub fn set_debug_chart_ms(&mut self, ms: Option<f64>) {
        let ms = ms.filter(|value| value.is_finite() && *value >= 0.0);
        if self.debug_chart_ms == ms {
            return;
        }
        self.debug_chart_ms = ms;
        self.debug_chart_applied = None;
        self.snapshot_dirty = true;
        self.advance_playhead();
    }

    /// Debug builds: force the dan result page (1 = verdict, 2 = details).
    pub fn set_debug_result_page(&mut self, page: Option<u8>) {
        self.debug_result_page = page.map(|page| page.clamp(1, 2));
        self.snapshot_dirty = true;
        self.apply_debug_result_page();
    }

    pub(super) fn apply_debug_result_page(&mut self) {
        let Some(page) = self.debug_result_page else {
            return;
        };
        if let Some(skin) = self.result_skin.as_mut() {
            skin.set_debug_dan_page(page);
        }
    }

    pub fn ending(&self) -> bool {
        self.end_seen && !self.end_seen()
    }
    /// CStage結果: first decide skips to MountainAppearValue, next returns.
    pub fn confirm_result(&mut self) -> bool {
        if !self.end_seen() {
            return false;
        }
        let result = self.engine.result();
        let threshold =
            tja_skin::result::ResultTimeline::new(0.0, result.gauge).mountain_start_ms();
        if self.ending_elapsed_ms() - self.ending_duration_ms >= threshold {
            return true;
        }
        self.result_wall_start = Some(
            Instant::now()
                - std::time::Duration::from_secs_f64(
                    (self.ending_duration_ms + threshold) / 1000.0,
                ),
        );
        self.start_result_bgm_if_ready();
        self.snapshot_dirty = true;
        if let Some(skin) = &mut self.result_skin {
            skin.skip_animation(result.gauge);
        }
        false
    }

    pub(super) fn ending_elapsed_ms(&self) -> f64 {
        self.result_wall_start
            .map(|start| start.elapsed().as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }

    pub fn skin_loaded(&self) -> bool {
        self.skin.is_some()
    }

    pub fn skin_error(&self) -> Option<String> {
        self.skin_error.clone()
    }

    pub fn unsupported_commands(&self) -> &[UnsupportedTjaCommand] {
        &self.unsupported_commands
    }

    /// Final PlayResult for the result screen.
    pub fn result(&self) -> tja_core::PlayResultTja {
        self.engine.result()
    }

    pub fn chart_fingerprint(&self) -> ChartFingerprint {
        self.chart_fingerprint
    }

    pub fn start_replay_recording(&mut self) {
        self.replay_recording = Some(Replay::new(self.chart_fingerprint));
    }

    pub fn take_replay(&mut self) -> Option<Replay> {
        self.replay_recording.take()
    }

    /// Load a replay only when it was recorded against this exact chart text.
    pub fn load_replay(&mut self, replay: Replay) -> bool {
        if !replay.matches_chart(self.chart_fingerprint) {
            return false;
        }
        self.replay_playback = Some((replay, 0));
        self.snapshot_dirty = true;
        true
    }

    pub(super) fn audio_frame_for_ms(&self, audio_ms: f64) -> i64 {
        if !audio_ms.is_finite() {
            return 0;
        }
        let frames = audio_ms / 1000.0 * self.clock.sample_rate() as f64;
        frames.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64
    }

    pub(super) fn record_replay_event(&mut self, event: ReplayEvent) {
        if let Some(replay) = &mut self.replay_recording {
            replay.push(event);
        }
    }
}
