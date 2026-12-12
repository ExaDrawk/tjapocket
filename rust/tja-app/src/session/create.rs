use super::*;

impl Session {
    pub fn set_previous_dan_status(&mut self, status: Option<tja_core::DanExamStatus>) {
        self.previous_dan_status = status;
    }

    pub fn previous_dan_status(&self) -> Option<tja_core::DanExamStatus> {
        self.previous_dan_status
    }

    pub fn configure_renderer(&self, renderer: &mut GameplayRenderer) {
        if let Some(skin) = renderer.skin.as_mut() {
            skin.configure_course(self.engine.course());
        }
        if let Some(skin) = renderer.result_skin.as_mut() {
            skin.configure_gauge(self.engine.course().gauge_type);
        }
    }
    pub fn configure_lane_renderer(&self, renderer: &mut LaneRenderer) {
        if self.engine.course().course.is_dan() {
            if let Some(skin) = renderer.skin.as_mut() {
                skin.configure_gauge_for_course(self.engine.course());
            }
        }
    }
    pub fn skin_scene(&self) -> &tja_skin::scene::SkinScene {
        &self.skin_scene
    }
    pub fn pack_selection(&self) -> (Option<u32>, Option<u32>) {
        (self.notes_pack, self.judges_pack)
    }
    pub fn gameplay_display_settings(&self) -> [f32; 6] {
        let full_foreground = self
            .skin
            .as_ref()
            .is_some_and(|skin| skin.has_kusudama_script())
            && !self.kusudama_starts.is_empty();
        [
            self.layout.resolution_x,
            self.layout.resolution_y,
            self.layout.drum_cx,
            self.layout.drum_cy,
            self.layout.drum_radius,
            if full_foreground { 1.0 } else { 0.0 },
        ]
    }

    /// `CActPlayPanelString.Draw` is skipped while `Dan_Cert.IsAnimating`
    /// (`CActPlayPanelString.cs:186`). Shared by the full-frame path and the
    /// Android panel-only path.
    pub fn dan_panel_shown(&self) -> bool {
        dan_panel_visible(self.engine.course(), self.now_ms())
    }

    /// Retained labels can be prepared without advancing gameplay/FIFO clocks.
    pub fn game_panel_data(&self, width: usize, height: usize) -> (String, String, f32) {
        (
            self.song_title.clone(),
            self.song_genre.clone(),
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y),
        )
    }
    pub fn game_taiko_data(&self, width: usize, height: usize) -> (i32, bool, f32) {
        (
            self.selected_course_index,
            self.auto_play,
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y),
        )
    }
    /// The user judge offset in skin pixels. It moves only the judgement
    /// origin that notes align to; the judge frame sprite stays at the skin
    /// position so notes visibly cross it at the shifted x.
    pub(super) fn user_judge_dx(&self, scale: f32) -> f32 {
        (self.judge_offset as f64 * self.layout.resolution_x as f64 / 1280.0).trunc() as f32 * scale
    }
    pub(super) fn layout_at(&self, time_ms: f64, scale: f32) -> GameplayLayout {
        let offset = self.engine.judge_scroll_offset_at(time_ms);
        // GetJPOSCROLLX/Y convert the original 1280x720 units to skin pixels
        // with integer truncation before the final raster-density transform.
        let unit_x = self.layout.resolution_x as f64 / 1280.0;
        let scroll_dx = (offset.0 * unit_x).trunc() as f32 * scale;
        let dy = (offset.1 * self.layout.resolution_y as f64 / 720.0).trunc() as f32 * scale;
        let mut layout = self.layout.scaled(scale);
        layout.judge_x += scroll_dx + self.user_judge_dx(scale);
        layout.note_y += dy;
        // Chart-driven #JPOSSCROLL moves the whole origin including the frame;
        // the user offset must not.
        layout.judge_frame_x += scroll_dx;
        layout.judge_frame_y += dy;
        layout
    }
    pub fn new(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
    ) -> Result<Session, CreateError> {
        Session::new_with_skin(
            chart_text, layout_ini, bgm, se_don, se_kat, lead_in_ms, None, false,
        )
    }

    /// Same as [`Session::new`] with an optional OpenTaiko skin directory.
    // Many parameters: the flat order mirrors the JNI call sites and the many host/test call sites; grouping them would change this public API.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
    ) -> Result<Session, CreateError> {
        Session::new_with_skin_course(
            chart_text, layout_ini, bgm, se_don, se_kat, lead_in_ms, skin_dir, auto_play, None,
        )
    }

    /// Same as [`Session::new_with_skin`] with an explicit 0..6 course index.
    // Many parameters: the flat order mirrors the JNI call sites and the many host/test call sites; grouping them would change this public API.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin_course(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
        course_index: Option<i32>,
    ) -> Result<Session, CreateError> {
        Self::new_with_skin_course_options(
            chart_text,
            layout_ini,
            bgm,
            se_don,
            se_kat,
            lead_in_ms,
            skin_dir,
            auto_play,
            course_index,
            None,
        )
    }

    // Many parameters: the flat order mirrors the JNI call sites and the many host/test call sites; grouping them would change this public API.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin_course_options(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
        course_index: Option<i32>,
        options: Option<&tja_skin::play_options::PlayOptions>,
    ) -> Result<Session, CreateError> {
        let settings = PlayerSettings::parse(layout_ini);
        let chart_path = settings.value("chart_path").unwrap_or("session.tja");
        let song = tja_core::parse_with(chart_text, tja_core::ParseOptions::new(chart_path))
            .map_err(|e| CreateError(format!("chart: {e}")))?;
        Self::new_with_song(
            song,
            chart_text,
            layout_ini,
            bgm,
            se_don,
            se_kat,
            lead_in_ms,
            skin_dir,
            auto_play,
            course_index,
            options,
        )
    }

    /// The session of a song that is parsed already: a built dan (`DANBUILDER`), whose `chart_text` is its sentinel
    /// path. The rest is `new_with_skin_course_options` after its parse.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_song(
        mut song: tja_core::TjaSong,
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
        course_index: Option<i32>,
        options: Option<&tja_skin::play_options::PlayOptions>,
    ) -> Result<Session, CreateError> {
        let settings = PlayerSettings::parse(layout_ini);
        let chart_path = settings.value("chart_path").unwrap_or("session.tja");
        let unsupported_commands = song.unsupported_commands.clone();
        // OpenTaiko's `Bad <command> arguments` warning (CTja.cs:1770): one line per refused command, and the command
        // has no effect.
        for rejected in &song.rejected_commands {
            eprintln!("TjaChart: {}: {}", song.source_path, rejected.warning());
        }
        let player_number = |key, default, min, max| settings.number(key, default, min, max);
        let pack_number = |key: &str| {
            settings
                .value(key)
                .and_then(|value| value.parse::<u32>().ok())
                .filter(|number| *number > 0)
        };
        let notes_pack = pack_number("notes_pack");
        let judges_pack = pack_number("judges_pack");
        let mut resolved_options = options
            .cloned()
            .unwrap_or_else(|| tja_skin::play_options::PlayOptions::new(false));
        let custom = |key| {
            let v = player_number(key, 0., 0., 20.);
            (v > 0.).then_some(v.clamp(0.1, 20.))
        };
        resolved_options.custom_scroll = custom("user_scroll_speed").map(|v| v as f32);
        resolved_options.custom_rate = custom("user_playback_rate");
        let training_enabled = player_number("training_mode", 0.0, 0.0, 1.0) > 0.0;
        let training_rate = resolved_options.song_speed().clamp(0.3, 20.0);
        if training_enabled {
            resolved_options.custom_rate = Some(1.0);
        }
        let options = Some(&resolved_options);
        let music_volume = player_number("user_music_volume", 100.0, 0.0, 100.0) as f32 / 100.0;
        let note_offset_ms = player_number("user_note_offset_ms", 0.0, -500.0, 500.0);
        let judge_offset = player_number("user_judge_offset", 0.0, -250.0, 250.0) as f32;
        // SONGVOL: CSound.MinimumSongVol..=MaximumSongVol (0..=200), a linear gain of percent/100 (CSound.cs:146-157)
        let song_volume =
            song.song_volume.clamp(0, tja_core::model::MAX_SONG_VOL) as f32 / 100.0 * music_volume;
        let se_volume = song.se_volume.clamp(0, 100) as f32 / 100.0
            * player_number("user_effects_volume", 100.0, 0.0, 100.0) as f32
            / 100.0;
        let voice_enabled = options.is_none_or(|o| o.values[12] != 0);
        let chart_fingerprint = ChartFingerprint::from_chart_bytes(chart_text.as_bytes());
        let selected_position = course_index
            .and_then(|wanted| {
                song.courses
                    .iter()
                    .position(|course| course.course.index == wanted)
            })
            .or_else(|| song.courses.len().checked_sub(1))
            .ok_or_else(|| CreateError("no course".into()))?;
        let mut course = std::mem::take(&mut song.courses).swap_remove(selected_position);
        let selected_course_index = course.course.index;
        let base_bpm = course.bpm;
        let mut training_measures = Vec::new();
        let mut training_bookmarks = Vec::new();
        if training_enabled {
            training_measures.extend(
                course
                    .bars
                    .iter()
                    .filter(|bar| bar.branch <= 0)
                    .map(|bar| bar.time_ms),
            );
            training_measures.sort_by(f64::total_cmp);
            training_measures.dedup_by(|a, b| (*a - *b).abs() < 0.001);
            if training_measures.is_empty() {
                training_measures.push(0.0);
            }
            let bookmarks_key = format!("training_bookmarks_{selected_course_index}");
            training_bookmarks.extend(
                settings
                    .value(&bookmarks_key)
                    .into_iter()
                    .flat_map(|value| value.split(','))
                    .filter_map(|value| value.trim().parse::<usize>().ok()?.checked_sub(1))
                    .filter(|index| *index < training_measures.len()),
            );
            training_bookmarks.sort_unstable();
            training_bookmarks.dedup();
        }
        let seed = settings
            .value("debug_seed")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos() as u64)
            });
        if let Some(options) = options {
            crate::play_options::apply_course(&mut course, options, seed);
        }
        // Fixed visual speed changes chip/bar geometry only. Audio time, BPM
        // events, branching, judgement and score continue to use the chart clock.
        let (fixed_bpm, fixed_scroll) = settings.fixed_scroll();
        let original_course = (fixed_bpm > 0.0 || fixed_scroll > 0.0).then(|| course.clone());
        set_visual_scroll(
            &mut course,
            if training_enabled {
                fixed_bpm / training_rate
            } else {
                fixed_bpm
            },
            fixed_scroll,
        );
        // OpenTaiko's AVI / ClipDispType / BGAlpha (CConfigIni.cs:842-845): the C# defaults unless
        // the player changed them in the settings.
        let video = crate::gameplay_video::GameplayVideo::new(
            &song,
            &course,
            std::path::Path::new(chart_path),
            player_number("user_movie_display", 0.0, 0.0, 1.0) > 0.0,
            player_number(
                "user_movie_clip",
                f64::from(crate::gameplay_video::DEFAULT_CLIP),
                0.0,
                3.0,
            ) as i32,
            player_number(
                "user_movie_alpha",
                f64::from(crate::gameplay_video::DEFAULT_ALPHA),
                0.0,
                255.0,
            ) as u8,
        );
        let song_title = song.title;
        let song_genre = song.genre.unwrap_or_default();
        let sample_rate = bgm.as_ref().map(|b| b.sample_rate).unwrap_or(48000);
        let skin_audio = |path: &str| {
            skin_dir.and_then(|dir| skin_audio::load_stage_sound(dir, path, sample_rate))
        };
        let hit_sound_bank = skin_dir.zip(options).and_then(|(dir, options)| {
            tja_skin::play_options::hit_sound_choices(dir)
                .into_iter()
                .nth(options.values[10] as usize)
        });
        let hit_sound = |name: &str| {
            skin_dir.and_then(|dir| {
                hit_sound_bank
                    .as_deref()
                    .and_then(|bank| skin_audio::load_skin_audio(bank, name, sample_rate))
                    .or_else(|| skin_audio::load_hit_sound(dir, name, sample_rate))
            })
        };
        // 0.7.0.7 does not stop a play whose WAVE is missing: CTja.tWAVLoad catches the
        // failure and leaves rSound null (CTja.cs:781-796), and tChipPlayback skips a null
        // sound (CTja.cs:991-1003). Keep the names for the notice, but play the chart.
        let mut dan_audio_missing: Vec<String> = Vec::new();
        if selected_course_index == 5 && std::path::Path::new(chart_path).is_file() && bgm.is_none()
        {
            let first = course
                .dan_songs
                .first()
                .map(|song| song.file_name.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or("最初の曲");
            dan_audio_missing.push(
                std::path::Path::new(first)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        let mut bgm = bgm.unwrap_or(DecodedAudio {
            samples: Vec::new(),
            channels: 2,
            sample_rate,
        });
        let mut layout = skin_dir
            .and_then(gameplay_layout_defaults_for_skin)
            .map(|defaults| GameplayLayout::from_ini_with_defaults(layout_ini, defaults))
            .unwrap_or_else(|| GameplayLayout::from_ini(layout_ini));
        let base_px_per_beat = layout.px_per_beat;
        let scroll_factor = options.map_or(1.0, |o| o.scroll_speed());
        let applied_scroll_factor = if fixed_bpm == 0.0 { scroll_factor } else { 1.0 };
        if let Some(options) = options {
            if fixed_bpm == 0.0 {
                layout.px_per_beat *= options.scroll_speed();
            }
            layout.stealth = options.values[1] as u8;
            let rate = options.song_speed();
            if (rate - 1.0).abs() > f64::EPSILON {
                bgm = bgm.resampled_to((sample_rate as f64 / rate).round() as u32);
                bgm.sample_rate = sample_rate;
            }
        }
        // The dan end sequence length (hold + fade): after a dan failure cut the
        // 0.7 play screen keeps judging notes while it runs, so the engine does too.
        // OpenTaiko 0.5.3's chip loop returns on IsDanFailed (CStage演奏画面共通.cs:
        // 3119-3126), so a 0.5 skin (TjaPocket_SkinFormat=opentaiko-0.5) judges
        // nothing after the cut.
        let is_05_skin = skin_dir
            .and_then(|dir| tja_skin::config::SkinConfig::load(dir).ok())
            .is_some_and(|config| config.format() == tja_skin::config::SkinFormat::OpenTaiko05);
        let ending_duration_ms = if is_05_skin {
            0.0
        } else if skin_dir.is_some_and(tja_skin::ending::EndingSkin::available) {
            tja_skin::ending::EndingTiming::load(skin_dir.unwrap()).total_ms()
        } else {
            0.0
        };
        let mut engine = GameEngine::new(
            course,
            GameSettings {
                scoring: Some(settings.scoring()),
                practice_rate: training_enabled.then_some(training_rate),
                auto_play,
                judge_big_notes: player_number("user_big_single", 1.0, 0.0, 1.0) == 0.0,
                judge_nearest: player_number("user_judge_nearest", 0.0, 0.0, 1.0) != 0.0,
                big_note_wait_ms: Some(layout.big_note_wait_ms),
                rolls_per_sec: Some(rolls_per_sec_setting(&settings)),
                balloon_hits_per_sec: Some(balloon_hits_per_sec_setting(&settings)),
                justice: options.map_or(0, |o| o.values[5] as u8),
                score_multiplier: options.map(|o| o.multipliers().0),
                windows_override: settings.custom_judge_windows().or_else(|| {
                    options.map(|o| {
                        let levels = [
                            (75.0, 108.0, 125.0),
                            (58.0, 108.0, 125.0),
                            (42.0, 108.0, 125.0),
                            (42.0, 75.0, 108.0),
                            (25.0, 75.0, 108.0),
                            (25.0, 58.0, 108.0),
                            (17.0, 42.0, 108.0),
                        ];
                        levels
                            [o.values[4] as usize + if selected_course_index <= 1 { 0 } else { 2 }]
                    })
                }),
                ..GameSettings::default()
            },
        );
        engine.start();
        engine.set_dan_failed_hold_ms(ending_duration_ms);
        // Dan_Cert's first song also starts after the #NEXTSONG pre-delay
        // (8,700ms: CTja.cs:2516-2520, 6200 + MusicPreTimeMs 2500).
        // The first song's audio is the session's main BGM, so prepend the
        // curtain silence; later songs are scheduled by DanAudioLoader at
        // their own start_time_ms.
        if selected_course_index == 5 {
            if let Some(first) = engine.course().dan_songs.first() {
                let lead_ms = first.start_time_ms + song.offset_ms;
                let frames = (lead_ms * sample_rate as f64 / 1000.0).round().max(0.0) as usize;
                if frames > 0 {
                    let channels = bgm.channels.max(1) as usize;
                    let mut samples = vec![0.0; frames * channels];
                    samples.extend_from_slice(&bgm.samples);
                    bgm.samples = samples;
                }
            }
        }
        let auto_senotes = tja_core::senotes::senote_rows(engine.course());
        let course = engine.course();
        let kusudama_starts: HashMap<u32, f64> = course
            .notes
            .iter()
            .chain(
                course
                    .branch_segments
                    .iter()
                    .flat_map(|segment| segment.iter().flatten()),
            )
            .filter(|note| note.kind == tja_core::NoteType::Kusudama)
            .map(|note| (note.id, note.time_ms))
            .collect();

        // Every note emits at most one text judgement. Reserve once before
        // playback, including all branches, so dense/batched input cannot
        // grow the display queue inside the audio/judgement callback.
        let judge_queue_capacity = engine.course().notes.len()
            + engine
                .course()
                .branch_notes
                .iter()
                .map(Vec::len)
                .sum::<usize>();
        let mut clock = AudioClock::new(sample_rate);
        clock.reset(-lead_in_ms / 1000.0);
        let dan_audio = if selected_course_index == 5 && std::path::Path::new(chart_path).is_file()
        {
            let chart = std::path::Path::new(chart_path);
            let parent = chart.parent().unwrap_or_else(|| std::path::Path::new("."));
            let root = settings
                .value("song_root")
                .map(std::path::Path::new)
                .unwrap_or(parent);
            let rate = options
                .map_or(1.0, |value| value.song_speed())
                .clamp(0.3, 20.0);
            let mut tasks = std::collections::VecDeque::new();
            for segment in engine.course().dan_songs.iter().skip(1) {
                let Some(path) = tja_library::resolve_audio(root, parent, &segment.file_name)
                else {
                    let name = std::path::Path::new(&segment.file_name)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    dan_audio_missing.push(name);
                    continue;
                };
                let time_ms = lead_in_ms + segment.start_time_ms + song.offset_ms / rate;
                let frame = (time_ms.max(0.0) * sample_rate as f64 / 1000.0).round() as u64;
                tasks.push_back((frame, path));
            }
            (!tasks.is_empty()).then(|| DanAudioLoader::new(tasks, sample_rate, rate))
        } else {
            None
        };
        let mut first_branch_bars = HashMap::new();
        for (index, bar) in engine
            .course()
            .bars
            .iter()
            .enumerate()
            .filter(|(_, bar)| bar.branch >= 0)
        {
            let first = first_branch_bars
                .entry((bar.segment_index, bar.branch))
                .or_insert((bar.time_ms, index));
            if bar.time_ms < first.0 {
                *first = (bar.time_ms, index);
            }
        }
        let mut branch_bar_flags = vec![false; engine.course().bars.len()];
        for (_, index) in first_branch_bars.into_values() {
            branch_bar_flags[index] = true;
        }
        let visible_bar_index = VisibleBarIndex::new(&engine.course().bars, &layout);
        let visible_bar_candidates = Vec::with_capacity(engine.course().bars.len());

        let requested: Vec<_> = song.scene_presets.iter().map(String::as_str).collect();
        // Debug builds name the background preset (`debugBackgroundPreset=Winter`)
        // so a capture can reproduce the PC's random seasonal pick.
        let debug_background_preset = settings
            .value("debug_background_preset")
            .map(str::trim)
            .filter(|name| !name.is_empty());
        let mut requested = requested;
        if let Some(preset) = debug_background_preset {
            requested.insert(0, preset);
        }
        let skin_scene = skin_dir
            .map(|dir| {
                tja_skin::scene::SkinScene::load_for_chart(
                    dir,
                    &requested,
                    std::path::Path::new(chart_path),
                    seed,
                )
            })
            .transpose()
            .map_err(CreateError)?
            .unwrap_or_default();
        let mut skin_error: Option<String> = None;
        let mut skin = skin_dir.and_then(|dir| {
            match tja_skin::GameSkin::load_with_scene_packs(
                dir,
                &skin_scene,
                notes_pack,
                judges_pack,
            ) {
                Ok(mut s) => {
                    s.configure_course(engine.course());
                    s.set_dan_course_dir(std::path::Path::new(chart_path).parent());
                    if let Some(host) =
                        crate::chara_host::PerformanceCharaHost::for_skin(dir, s.resolution)
                    {
                        s.set_gameplay_chara_host(Some(Box::new(host)));
                    }
                    eprintln!(
                        "TjaSkinAssets scene={skin_scene:?} {}",
                        s.compatibility_asset_diagnostics()
                    );
                    if let Some(options) = options {
                        s.configure_play_options(options);
                    }
                    if !kusudama_starts.is_empty() {
                        s.prepare_kusudama_sprite_assets(dir);
                    }
                    Some(s)
                }
                Err(e) => {
                    skin_error = Some(e);
                    None
                }
            }
        });
        if training_enabled {
            if let (Some(skin), Some(dir)) = (skin.as_mut(), skin_dir) {
                skin.activate_training(std::path::Path::new(dir));
            }
        }
        // Debug captures set `debug_seed` (device freeze + host): anchor the
        // foreground animation clocks at chart 0 so the frozen frame depends
        // only on the chart time, not the pre-roll/first presented frame.
        if settings.value("debug_seed").is_some() {
            if let Some(skin) = skin.as_mut() {
                skin.reset_background_epoch();
            }
        }
        let result_skin = skin_dir.and_then(|dir| {
            match tja_skin::ResultSkin::load_with_packs(dir, judges_pack) {
                Ok(mut s) => {
                    s.set_dan_course_dir(std::path::Path::new(chart_path).parent());
                    s.configure_gauge(engine.course().gauge_type);
                    if let Some(options) = options {
                        s.configure_play_options(options);
                    }
                    Some(s)
                }
                Err(e) => {
                    if skin_error.is_none() {
                        skin_error = Some(e);
                    }
                    None
                }
            }
        });
        // results_dan's sounds for a dan play, loaded once: the file names come from the skin's animation.json.
        let dan_result_sounds: Vec<(String, Arc<DecodedAudio>)> = match (&result_skin, skin_dir) {
            (Some(skin), Some(dir)) if selected_course_index == 5 => skin
                .dan_result_sound_files()
                .into_iter()
                .filter_map(|(file, volume)| {
                    let audio = crate::skin_audio::load_stage_sound(dir, &file, sample_rate)?;
                    Some((file, scale_volume(audio, volume)))
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut ending_sounds = HashMap::new();
        for mode in tja_skin::ending::EndingMode::modes_for_course(selected_course_index) {
            for &path in mode.sound_candidates() {
                if !ending_sounds.contains_key(path) {
                    if let Some(sound) = skin_audio(path) {
                        ending_sounds.insert(path, sound);
                    }
                }
            }
        }

        let mut session = Session {
            runners: Vec::with_capacity(128),
            training: Training {
                animation_epoch: training_enabled.then(Instant::now),
                enabled: training_enabled,
                rate: if training_enabled { training_rate } else { 1.0 },
                measures: training_measures,
                bookmarks: training_bookmarks,
                scroll_speed: if fixed_bpm > 0.0 {
                    1.0
                } else {
                    resolved_options.scroll_speed() as f64
                },
                original_course,
                fixed_bpm,
                fixed_scroll,
                base_bpm,
                scroll_ms: skin_dir
                    .and_then(|d| tja_skin::config::SkinConfig::load(d).ok())
                    .and_then(|c| {
                        c.get("Game_Training_ScrollTime")
                            .and_then(|v| v.parse::<f64>().ok())
                    })
                    .filter(|v| v.is_finite())
                    .unwrap_or(350.0)
                    .clamp(0.0, 10000.0),
                ..Default::default()
            },
            skin_scene,
            engine,
            layout,
            visible_bar_index,
            branch_bar_flags,
            auto_senotes,
            visible_bar_candidates,
            mixer: Mixer::new(bgm, song_volume),
            dan_audio,
            dan_audio_missing,
            dan_audio_warning_shown: false,
            clock,
            applied_scroll_factor,
            fixed_scroll_active: fixed_bpm > 0.0 || fixed_scroll > 0.0,
            fixed_bpm,
            fixed_scroll,
            base_px_per_beat,
            se_don: se_don
                .map(|audio| Arc::new(audio.resampled_to(sample_rate)))
                .or_else(|| hit_sound("dong")),
            se_kat: se_kat
                .map(|audio| Arc::new(audio.resampled_to(sample_rate)))
                .or_else(|| hit_sound("ka")),
            se_balloon: skin_audio("Sounds/balloon"),
            se_kusudama: skin_audio("Sounds/Kusudama"),
            se_kusudama_miss: skin_audio("Sounds/KusudamaMiss"),
            se_bomb: skin_audio("Sounds/Bomb"),
            se_adlib: hit_sound("Adlib"),
            se_clap: hit_sound("clap"),
            se_dan_section: if selected_course_index == 5 {
                skin_audio("Sounds/Dan/Section")
            } else {
                None
            },
            se_dan_section_first: if selected_course_index == 5 {
                skin_audio("Sounds/Dan/Section_First")
            } else {
                None
            },
            se_dan_failed: if selected_course_index == 5 {
                skin_audio("Sounds/Dan/Failed")
            } else {
                None
            },
            se_volume,
            external_drums: false,
            drum_requests: Vec::with_capacity(64),
            drum_input_ns: 0,
            base_song_volume: song.song_volume.clamp(0, tja_core::model::MAX_SONG_VOL) as f32
                / 100.0,
            base_se_volume: song.se_volume.clamp(0, 100) as f32 / 100.0,
            music_volume,
            note_offset_ms,
            judge_offset,
            voice_enabled,
            combo_voices: skin_dir
                .map(|dir| skin_audio::load_combo_voices(dir, sample_rate, judge_queue_capacity))
                .unwrap_or_default(),
            combo_voice_triggers: 0,
            combo_balloon: None,
            // Loaded by TextureLoader; the reference has no playback caller.
            _result_best_score_voice: skin_audio("Sounds/ResultScreen/BestScore"),
            result_bgm_intro: if selected_course_index < 5 {
                skin_audio("Sounds/BGM/Result_In")
            } else {
                None
            },
            result_bgm: match selected_course_index {
                5 => skin_audio("Sounds/Dan/Dan_Result"),
                6 => skin_audio("Sounds/Tower/Tower_Result"),
                _ => skin_audio("Sounds/BGM/Result"),
            },
            result_sounds: [
                "Sounds/Gauge",
                "Sounds/Pon",
                "Sounds/ScoreDon",
                "Sounds/ResultScreen/RankIn",
                "Sounds/ResultScreen/CrownIn",
                "Sounds/ResultScreen/Donchan_Clear",
                "Sounds/ResultScreen/Donchan_Miss",
            ]
            .map(skin_audio),
            result_sound_mask: 0,
            dan_result_sounds,
            result_presentation_held: false,
            debug_scene_ms: None,
            debug_chart_ms: None,
            debug_chart_applied: None,
            debug_result_page: None,
            roll_hud_event: None,
            balloon_actor_event: None,
            kusudama_result: None,
            kusudama_starts,
            skin,
            result_skin,
            ending_skin: skin_dir
                .filter(|dir| tja_skin::ending::EndingSkin::available(dir))
                .map(tja_skin::ending::EndingSkin::new),
            ending_duration_ms,
            ending_sounds,
            skin_error,
            unsupported_commands,
            frame_counter: 0,
            last_hit_frame: u32::MAX,
            judge_anim: None,
            judge_queue: Vec::with_capacity(judge_queue_capacity),
            result_start_ms: None,
            result_wall_start: None,
            result_bgm_started: false,
            end_seen: false,
            last_advanced_frame: u64::MAX,
            chart_fingerprint,
            replay_recording: None,
            replay_playback: None,
            input_timeline: None,
            input_dispatch_ms: None,
            input_received: 0,
            max_input_age_ms: 0.0,
            song_title,
            song_genre,
            auto_play,
            previous_dan_status: None,
            notes_pack,
            judges_pack,
            selected_course_index,
            displayed_score: 0,
            score_add_value: 0,
            score_add_start_ms: 0.0,
            score_pulse_start_ms: None,
            score_rank_start_ms: [None; 7],
            combo_for_animation: 0,
            combo_animation: tja_render::ComboAnimation::new(-lead_in_ms),
            combo_milestone_start_ms: None,
            taiko_pad_visual_hit_ms: [f64::NEG_INFINITY; 4],
            auto_right_hand: false,
            lane_flash_hit_ms: [f64::NEG_INFINITY; 3],
            lane_flash_terminal_seen: [false; 3],
            judge_events: Vec::with_capacity(32),
            chara_cues: Vec::with_capacity(32),
            character_misses: 0,
            flying_hits: Vec::with_capacity(128),
            hit_impacts: Vec::with_capacity(12),
            se_triggers: 0,
            mix_scratch: Vec::with_capacity(ANDROID_AUDIO_BLOCK_SAMPLES),
            fifo_start: skin_dir.and_then(|dir| tja_skin::song_loading::FifoStart::load(dir).ok()),
            fifo_start_epoch: None,
            video,
            snapshot_cache: None,
            snapshot_dirty: true,
        };
        if selected_course_index == 5 && std::path::Path::new(chart_path).is_file() {
            session.warm_dan_curtain_text();
        }
        Ok(session)
    }
}
