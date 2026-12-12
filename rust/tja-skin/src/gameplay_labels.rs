use super::*;

impl GameSkin {
    /// Draw the gameplay labels in the legacy combined order.
    ///
    /// The stage painter uses the two specialized methods below so the gauge
    /// status remains in the gauge layer while the title/genre panel is drawn
    /// at OpenTaiko's late panel-string layer.
    pub fn draw_game_labels(
        &mut self,
        frame: &mut Frame,
        title: &str,
        genre: &str,
        gauge: f32,
        now_ms: f64,
        gs: f32,
    ) {
        self.draw_game_panel_labels(frame, title, genre, now_ms, gs);
        self.draw_game_gauge_labels(frame, gauge, gs);
    }

    /// Draw title and genre at OpenTaiko's late `actPanel` layer.
    pub fn draw_game_panel_labels(
        &mut self,
        frame: &mut Frame,
        title: &str,
        genre: &str,
        now_ms: f64,
        gs: f32,
    ) {
        if let Some(font) = self.title_font.as_mut() {
            // CActPlayPanelString bakes the title with `DrawText`.
            fonts::draw_panel_text_string(
                font,
                frame,
                title,
                self.music_name_pos,
                (1.0, 0.0),
                self.music_name_font_size,
                self.music_name_max_width,
                self.panel_text_colors,
                1.0,
                gs,
            );
        }
        if let Some(font) = self.genre_font.as_mut() {
            if let Some(template) = self
                .genre_template
                .as_ref()
                .filter(|_| !genre.trim().is_empty())
            {
                let (gx, gy) = self.genre_pos;
                template.blit_tinted(
                    frame,
                    0,
                    0,
                    template.width,
                    template.height,
                    gx * gs,
                    gy * gs,
                    template.width as f32 * gs,
                    template.height as f32 * gs,
                    genre_panel_color(genre),
                );
                // CAct演奏パネル文字列.cs:250-251: on the 0.5 format the Songs band is drawn untinted over the tinted
                // template, so the visible fill is the Songs colour (the tag colour only shows where Songs is transparent).
                if self.legacy_format {
                    if let Some(songs) = self.genre_songs.as_ref() {
                        let opacity = band_songs_opacity(now_ms);
                        if opacity > 0.0 {
                            songs.blit_tinted_with_opacity(
                                frame,
                                0,
                                0,
                                songs.width,
                                songs.height,
                                gx * gs,
                                gy * gs,
                                songs.width as f32 * gs,
                                songs.height as f32 * gs,
                                opacity,
                                0xFFFF_FFFF,
                            );
                        }
                    }
                }
                // The genre line is a `TitleTextureKey` (`DrawText`).
                fonts::draw_panel_text_string(
                    font,
                    frame,
                    genre,
                    (gx + self.genre_text_offset.0, gy + self.genre_text_offset.1),
                    (0.5, 0.5),
                    self.genre_text_font_size,
                    1000.0,
                    (0xFFFFFFFF, 0xFF000000),
                    1.0,
                    gs,
                );
            }
        }
        // CAct演奏パネル文字列.cs:245-251 (0.5.3) draws the genre template and the "Songs"
        // texture at Game_Genre_X/Y and the genre name at (+145,+23); the stage counter's
        // bitmap is discarded. 0.7.0.7 is the same (CActPlayPanelString.cs:28-53 assigns the
        // "Songs" plate to txStage), so no counter is drawn in either format.
    }

    /// Draw clear state and soul marker in the gauge layer.
    pub fn draw_game_gauge_labels(&self, frame: &mut Frame, gauge: f32, gs: f32) {
        let commands = self.gauge_taiko_sprite_commands(gauge, [0; 4], gs);
        for command in commands[2..4].iter().flatten().copied() {
            self.draw_gameplay_sprite(frame, command);
        }
    }

    /// Draw the default P1 SimpleStyle nameplate. OpenTaiko's Lua module
    /// composes independent base/title/dan/player sprites and centers each
    /// text item at the configured offsets; keep that same layering here.
    pub fn draw_nameplate(&mut self, frame: &mut Frame, gs: f32) {
        let (x, y) = self.nameplate.position();
        self.draw_nameplate_at(frame, gs, x, y);
    }

    /// Draw the same nameplate at a scene-specific OpenTaiko coordinate.
    pub fn draw_nameplate_at(&mut self, frame: &mut Frame, gs: f32, x: f32, y: f32) {
        self.nameplate
            .draw(frame, gs, x, y, self.title_font.as_mut());
    }

    /// Draw the SimpleStyle Normal background layers from its bundled
    /// OpenTaiko Script.lua. The animation is tied to the audio clock so a
    /// 30/60/120Hz display cannot change its position or timing.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_game_background(
        &mut self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
    ) {
        self.draw_game_background_for_course(
            frame, fallback, gs, now_ms, gauge, is_clear, bpm, is_gogo, -1,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_game_background_for_course(
        &mut self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
        course_index: i32,
    ) {
        let mut cache = self.gameplay_background_cache.take().unwrap_or_else(|| {
            Self::new_background_cache(gauge, is_clear, is_gogo, bpm, course_index)
        });
        self.draw_game_background_cached(
            &mut cache,
            frame,
            fallback,
            gs,
            now_ms,
            gauge,
            is_clear,
            is_gogo,
            bpm,
            course_index,
        );
        self.gameplay_background_cache = Some(cache);
    }

    /// Draw the same background into a logical viewport without sharing the
    /// full-frame cache. The Android shell uses this for the lower 540 logical
    /// pixels, which are not covered by the lane/HUD overlay.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_game_background_overlay(
        &mut self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
    ) {
        let mut cache = self
            .gameplay_background_overlay_cache
            .take()
            .unwrap_or_else(|| Self::new_background_cache(gauge, is_clear, is_gogo, bpm, -1));
        self.draw_game_background_cached(
            &mut cache, frame, fallback, gs, now_ms, gauge, is_clear, is_gogo, bpm, -1,
        );
        self.gameplay_background_overlay_cache = Some(cache);
    }

    fn new_background_cache(
        gauge: f32,
        is_clear: bool,
        is_gogo: bool,
        bpm: f32,
        course_index: i32,
    ) -> GameplayBackgroundCache {
        GameplayBackgroundCache {
            pixels: Vec::new(),
            width: 0,
            height: 0,
            last_ms: None,
            gauge,
            is_clear,
            is_gogo,
            bpm,
            course_index,
            generation: 0,
            gpu_layer: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_game_background_cached(
        &mut self,
        cache: &mut GameplayBackgroundCache,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        is_gogo: bool,
        bpm: f32,
        course_index: i32,
    ) {
        let now_ms = self.animation_time_ms(now_ms);
        let dimensions_changed = cache.width != frame.width || cache.height != frame.height;
        let clock_due = cache
            .last_ms
            .map(|last| now_ms < last || now_ms - last >= 16.0)
            .unwrap_or(true);
        let context_changed = cache.is_clear != is_clear
            || cache.is_gogo != is_gogo
            || (cache.gauge - gauge).abs() > 0.01
            || (cache.bpm - bpm).abs() > 0.01
            || cache.course_index != course_index;
        if dimensions_changed {
            cache.width = frame.width;
            cache.height = frame.height;
            cache.pixels.resize(frame.width * frame.height, 0);
            cache.last_ms = None;
        }

        if dimensions_changed || clock_due || context_changed {
            let mut cached_frame = Frame::new_viewport(
                &mut cache.pixels,
                cache.width,
                cache.height,
                frame.origin_x,
                frame.origin_y,
            );
            // Script backgrounds move between frames. Reusing the previous
            // raster without clearing leaves trails where tiled sprites were.
            cached_frame.fill(0);
            if !self.draw_script_background(&mut cached_frame, gs, now_ms, gauge, is_clear, bpm) {
                self.draw_static_game_background(&mut cached_frame, fallback, gs, now_ms);
            }
            self.draw_gameplay_background_actors(
                &mut cached_frame,
                gs,
                now_ms,
                gauge,
                is_clear,
                bpm,
                is_gogo,
            );
            if course_index == 5 {
                self.draw_dan_certificate_background(&mut cached_frame, gs);
            }
            cache.last_ms = Some(now_ms);
            cache.gauge = gauge;
            cache.is_clear = is_clear;
            cache.is_gogo = is_gogo;
            cache.bpm = bpm;
            cache.course_index = course_index;
            cache.generation = cache.generation.wrapping_add(1);
        }

        composite_cached_layer(frame, &cache.pixels, cache.generation, &mut cache.gpu_layer);
    }

    /// CStage gameplay order: Dancer -> Footer -> Character -> Mob -> Lane.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_background_actors(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        _is_gogo: bool,
    ) {
        self.roll_skin
            .draw_particles(frame, now_ms, self.resolution, gs);
        // CAct演奏DrumsDancer.cs:52: no dancers on a Tower or a Dan song (0.5 format; 0.7 keeps them).
        if !self.legacy_dan_active() {
            self.draw_game_dancer(frame, gs, now_ms, gauge, bpm);
        }
        if let Some(footer) = &self.footer {
            footer.blit(
                frame,
                0,
                0,
                footer.width,
                footer.height,
                0.0,
                (self.resolution.1 - footer.height as f32) * gs,
                footer.width as f32 * gs,
                footer.height as f32 * gs,
            );
        }
        self.draw_script_mob(frame, gs, now_ms, gauge, is_clear, bpm);
    }

    /// One character image, committed above the lane and below foreground HUD.
    /// Both poses use this pass so asynchronous producers cannot race the swap.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_characters(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
    ) {
        self.draw_game_chara_with_max(frame, gs, now_ms, bpm, is_clear, is_gogo, gauge >= 100.0);
        if let Some(actor) = self.balloon_actor.filter(|_| self.balloon_actor_active) {
            self.draw_balloon_actor(frame, actor, gs);
        }
    }

    /// Draw and retain the gameplay layers whose pixels do not change at the
    /// display cadence. The retained image is rebuilt from the audio clock at
    /// most 60Hz, then copied for each presentation frame before dynamic
    /// notes/judgement layers are drawn.
    ///
    /// The Android shell uses [`draw_gameplay_static_foreground`] for the
    /// transparent retained surface and draws the Script.lua background in a
    /// separate full-screen layer. Keeping this method as the combined path
    /// preserves the desktop/test renderer and its single-frame golden output.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_static(
        &mut self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
        title: &str,
        genre: &str,
        course_index: i32,
        auto_play: bool,
    ) {
        let mut cache = self
            .gameplay_static_cache
            .take()
            .unwrap_or(GameplayStaticCache {
                pixels: Vec::new(),
                width: 0,
                height: 0,
                last_ms: None,
                generation: 0,
                gpu_layer: None,
            });
        let dimensions_changed = cache.width != frame.width || cache.height != frame.height;
        if dimensions_changed {
            cache.width = frame.width;
            cache.height = frame.height;
            cache.pixels.resize(frame.width * frame.height, 0);
            cache.last_ms = None;
        }
        // The moving background and all gameplay HUD/notes are now separate
        // layers. Once this retained scene exists, rebuilding it at 15Hz only
        // burns CPU and starves the display scheduler without changing a
        // visible pixel.
        if dimensions_changed || cache.last_ms.is_none() {
            let mut cached = Frame::new(&mut cache.pixels, cache.width, cache.height);
            if self.training_background.is_some() {
                cached.fill(0);
            } else if course_index == 6 {
                cached.fill(fallback);
            } else {
                self.draw_game_background_for_course(
                    &mut cached,
                    fallback,
                    gs,
                    now_ms,
                    gauge,
                    is_clear,
                    bpm,
                    is_gogo,
                    course_index,
                );
            }
            self.draw_gameplay_static_foreground(
                &mut cached,
                layout,
                gs,
                title,
                genre,
                course_index,
                auto_play,
            );
            cache.last_ms = Some(now_ms);
            cache.generation = cache.generation.wrapping_add(1);
        }
        if self.training_background.is_some() {
            self.draw_game_background_for_course(
                frame,
                fallback,
                gs,
                now_ms,
                gauge,
                is_clear,
                bpm,
                is_gogo,
                course_index,
            );
            if frame.rasterizes() {
                for (dst, &src) in frame.pixels.iter_mut().zip(&cache.pixels) {
                    match src >> 24 {
                        0 => {}
                        255 => *dst = src,
                        alpha => {
                            *dst = tja_render::blend_colors(
                                *dst,
                                (src >> 16) & 255,
                                (src >> 8) & 255,
                                src & 255,
                                alpha as f32 / 255.0,
                            )
                        }
                    }
                }
            }
            record_cached_layer(frame, &cache.pixels, cache.generation, &mut cache.gpu_layer);
        } else {
            composite_cached_layer(frame, &cache.pixels, cache.generation, &mut cache.gpu_layer);
        }
        self.gameplay_static_cache = Some(cache);
    }

    /// Draw the Tower world and its floor/life HUD below the lane layer.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_tower_gameplay(
        &self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        floor: i64,
        total_floors: i64,
        floor_progress: f32,
        tower_type: Option<&str>,
        lives: i64,
        max_lives: i64,
        miss_elapsed_ms: Option<f32>,
    ) {
        self.tower_gameplay.draw(
            frame,
            gs,
            now_ms,
            floor,
            total_floors,
            floor_progress,
            tower_type,
            lives,
            max_lives,
            miss_elapsed_ms,
            self.combo.as_ref(),
        );
    }

    pub fn draw_dan_certificate_background(&self, frame: &mut Frame, gs: f32) {
        if let Some(background) = &self.dan_certificate_background {
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                0.0,
                0.0,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
        }
    }

    /// Draw the current segment's live OpenTaiko Dan exam rows above gameplay.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_dan_certificate_exams(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        exams: &[tja_core::DanExamResult],
        song_index: usize,
        segment_count: usize,
        segment_elapsed_ms: f64,
        _first_segment: bool,
    ) {
        self.draw_dan_certificate_exams_with_live(
            frame,
            gs,
            exams,
            &[],
            song_index,
            segment_count,
            segment_elapsed_ms,
            _first_segment,
        );
    }

    /// Same rows with the engine's live `Dan_Cert` inputs, which decide the
    /// gauge colour, the danger blink and the 400ms white flash exactly as
    /// `Dan_Cert.UpdateReachStatus` does. `live` is aligned with `exams`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_dan_certificate_exams_with_live(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        exams: &[tja_core::DanExamResult],
        live: &[tja_core::DanExamLive],
        song_index: usize,
        segment_count: usize,
        segment_elapsed_ms: f64,
        _first_segment: bool,
    ) {
        self.dan_certificate_exams.draw(
            frame,
            gs,
            self.resolution,
            exams,
            live,
            song_index,
            segment_count,
            segment_elapsed_ms,
            self.title_font.as_mut(),
        );
    }

    /// Dan_Cert's closing curtain and waiting screen. It runs before
    /// `Counter_Text`, so the song title is painted over it.
    pub fn draw_dan_certificate_curtain_close(
        &self,
        frame: &mut Frame,
        gs: f32,
        segment_elapsed_ms: f64,
        first_segment: bool,
    ) {
        self.draw_dan_certificate_screen(frame, gs, segment_elapsed_ms, first_segment, true, false);
    }

    /// Dan_Cert's `Counter_Out`: the opening halves are drawn after
    /// `Counter_Text` and therefore cover the song title.
    pub fn draw_dan_certificate_curtain_open(
        &self,
        frame: &mut Frame,
        gs: f32,
        segment_elapsed_ms: f64,
        first_segment: bool,
    ) {
        self.draw_dan_certificate_screen(frame, gs, segment_elapsed_ms, first_segment, false, true);
    }

    #[cfg(test)]
    pub(crate) fn draw_dan_certificate_screen_transition(
        &self,
        frame: &mut Frame,
        gs: f32,
        elapsed_ms: f64,
        first_segment: bool,
    ) {
        self.draw_dan_certificate_screen(frame, gs, elapsed_ms, first_segment, true, true);
    }

    pub fn draw_dan_song_title(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        subtitle: &str,
        segment_elapsed_ms: f64,
        first_segment: bool,
    ) {
        self.dan_certificate_exams.draw_song_title(
            frame,
            gs,
            title,
            subtitle,
            segment_elapsed_ms,
            first_segment,
            self.title_font.as_mut(),
        );
    }

    /// `Dan_Cert.Draw` draws the danplate Lua activity with the chart's
    /// `DANTICK`/`DANTICKCOLOR`, the selected dan's title and a constant 255
    /// opacity; the Lua script owns the frame cycling and the title layout.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_dan_gameplay_plate_styled(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        tick: i32,
        tick_color: tja_core::DanTickColor,
        now_ms: f64,
    ) {
        let dan = &self.dan_certificate_exams;
        if let Some(position) = dan.plate_position {
            if let Some(course_plate) = dan.course_plate.as_ref().filter(|_| dan.legacy_format) {
                // Dan_Cert.cs:490 tDisplayDanPlate(Dan_Plate): the course's own plate, centred, with no frame or title.
                let (width, height) = (course_plate.width as f32, course_plate.height as f32);
                course_plate.blit(
                    frame,
                    0,
                    0,
                    course_plate.width,
                    course_plate.height,
                    (position.0 - width * 0.5) * gs,
                    (position.1 - height * 0.5) * gs,
                    width * gs,
                    height * gs,
                );
            } else if let Some(plate) = dan
                .plate
                .get_or_init(|| dan_result::DanPlate::load(&dan.skin_root))
            {
                plate.draw_styled(
                    frame,
                    gs,
                    position,
                    title,
                    self.title_font.as_mut(),
                    tick,
                    tick_color,
                    false,
                    now_ms,
                    1.0,
                );
            }
        }
    }

    fn draw_dan_certificate_screen(
        &self,
        frame: &mut Frame,
        gs: f32,
        elapsed_ms: f64,
        first_segment: bool,
        close: bool,
        open: bool,
    ) {
        let Some(screen) = &self.dan_certificate_screen else {
            return;
        };
        let left = self.lane_pos.0 as f64;
        let right = self.resolution.0 as f64;
        let center = left + (right - left) / 2.0;
        let half_width = screen.width / 2;
        let draw_halves = |frame: &mut Frame, left_point: f64, right_point: f64| {
            screen.blit(
                frame,
                0,
                0,
                half_width,
                screen.height,
                (left_point.ceil() as f32 - half_width as f32) * gs,
                self.lane_pos.1 * gs,
                half_width as f32 * gs,
                screen.height as f32 * gs,
            );
            screen.blit(
                frame,
                half_width,
                0,
                screen.width - half_width,
                screen.height,
                right_point.floor() as f32 * gs,
                self.lane_pos.1 * gs,
                (screen.width - half_width) as f32 * gs,
                screen.height as f32 * gs,
            );
        };
        let draw_full = |frame: &mut Frame| {
            screen.blit(
                frame,
                0,
                0,
                screen.width,
                screen.height,
                self.lane_pos.0 * gs,
                self.lane_pos.1 * gs,
                screen.width as f32 * gs,
                screen.height as f32 * gs,
            );
        };
        if first_segment {
            if close && elapsed_ms < 2299.0 {
                draw_full(frame);
            } else if open && (2299.0..2569.0).contains(&elapsed_ms) {
                let angle = ((elapsed_ms - 2299.0) / 3.0).clamp(0.0, 90.0).to_radians();
                let amount = angle.sin() * (right - left) / 2.0;
                draw_halves(frame, center - amount, center + amount);
            }
        } else if close && elapsed_ms < 1000.0 {
            let smooth_factor: f64 = 1.0 - 1.0 / 180.0;
            let linear_offset = 850.0;
            let mut ratio = 1.0 - smooth_factor.powf(elapsed_ms.min(linear_offset));
            if elapsed_ms > linear_offset {
                ratio += (1.0 - ratio) * (elapsed_ms - linear_offset) / 150.0;
            }
            draw_halves(
                frame,
                ratio * center + (1.0 - ratio) * left,
                ratio * center + (1.0 - ratio) * right,
            );
        } else if close && elapsed_ms < 3299.0 {
            draw_full(frame);
        } else if open && (3299.0..3569.0).contains(&elapsed_ms) {
            let angle = ((elapsed_ms - 3299.0) / 3.0).clamp(0.0, 90.0).to_radians();
            let amount = angle.sin() * (right - left) / 2.0;
            draw_halves(frame, center - amount, center + amount);
        }
    }

    /// `nBGAlpha` while a BGA video covers the background (CActImplLaneTaiko.cs:283-293 sets the lane
    /// backgrounds to it); 255 restores the opaque lane.
    pub fn set_lane_background_opacity(&mut self, opacity: u8) {
        self.lane_background_opacity = opacity;
    }
}
