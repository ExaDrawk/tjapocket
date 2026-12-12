use super::*;

impl SelectSkin {
    /// Draw the select screen. `cursor` is the selected list-entry index; the
    /// centre slot holds it, and neighbouring entries radiate outward.
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
    ) {
        self.draw_scrolling(frame, gs, songs, cursor, now_ms, None);
    }

    pub fn scroll_duration_ms(&self) -> f64 {
        self.scroll_duration_ms
    }

    pub fn box_opening_interval(&self) -> f64 {
        self.box_opening_interval
    }

    pub fn song_text_colors(&self, genre: &str) -> (u32, u32) {
        if let Some(colors) = self.text_override {
            return colors;
        }
        open_taiko_text_genre_index(genre)
            .and_then(|index| self.song_text_colors.get(index).copied())
            .unwrap_or((0xFFFF_FFFF, 0xFF00_0000))
    }

    pub fn draw_scrolling(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        scroll: Option<SongScroll>,
    ) {
        self.draw_animated(
            frame,
            gs,
            songs,
            cursor,
            now_ms,
            SelectAnimation {
                scroll,
                center_open: None,
                box_transition: None,
                bar_flash: None,
                score_frame_anime: None,
                menu_character: crate::MenuCharacterCue::Loop,
                omit_foreground: false,
                difficulty_counter: None,
                selected_course: None,
            },
        );
    }

    pub fn draw_animated(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        animation: SelectAnimation,
    ) {
        self.draw_animated_with_preimage(frame, gs, songs, cursor, now_ms, animation, None, &[]);
    }

    pub(crate) fn background_elapsed_ms(&mut self, now_ms: f64) -> f64 {
        let select_epoch_ms = *self.select_epoch_ms.get_or_insert(now_ms);
        (now_ms - select_epoch_ms).max(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_animated_with_preimage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        animation: SelectAnimation,
        selected_preimage: Option<&std::path::Path>,
        selected_dan_songs: &[tja_core::DanSong],
    ) {
        let background_elapsed_ms = self.background_elapsed_ms(now_ms);
        let content_opacity = animation
            .difficulty_counter
            .map_or(1.0, difficulty_content_opacity);
        let scrolling = animation
            .scroll
            .filter(|transition| transition.progress < 1.0);
        let center_open = animation.center_open;
        let center_progress = center_open
            .map(|transition| bar_open_progress(transition.counter))
            .unwrap_or(1.0);
        let box_transition = animation.box_transition;
        let box_value = box_transition
            .map(|transition| transition.value)
            .unwrap_or(0.0);
        let box_active = box_transition.is_some();
        // DrawBarCenter's openAnime collapses the centre bar mid-transition.
        let center_open_anime = if box_active {
            BoxTransition::center_open_anime(box_value)
        } else {
            1.0
        };
        let selected_title_alpha = if box_active {
            BoxTransition::center_title_alpha(box_value)
        } else {
            255.0
        };
        let center_move = if scrolling.is_some() {
            (0.0, 0.0)
        } else {
            (
                self.bar_center_move.0 * center_progress,
                self.bar_center_move.1 * center_progress,
            )
        };
        let opaque_genre_background = songs
            .get(cursor)
            .and_then(|song| {
                self.genre_backgrounds
                    .get(song.background_type.min(GENRE_BACKGROUND_COUNT - 1))
                    .and_then(Option::as_ref)
            })
            .is_some_and(|texture| {
                opaque_tiled_background_covers_frame(
                    texture,
                    self.resolution,
                    gs,
                    frame.width,
                    frame.height,
                )
            });
        if !opaque_genre_background || self.list_rect.is_some() {
            frame.fill(0xFF10_1010);
            self.background.blit(
                frame,
                0,
                0,
                self.background.width,
                self.background.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }

        if let Some(rect) = self.list_rect {
            frame.with_opacity(content_opacity, |frame| {
                if let Some(background) = &self.list_background {
                    background.blit(
                        frame,
                        0,
                        0,
                        background.width,
                        background.height,
                        0.0,
                        0.0,
                        frame.width as f32,
                        frame.height as f32,
                    );
                }
                if songs
                    .get(cursor)
                    .is_some_and(|song| song.kind == SongBarKind::Song)
                {
                    if let Some(panel) = &self.song_panel {
                        panel.blit(
                            frame,
                            0,
                            0,
                            panel.width,
                            panel.height,
                            0.0,
                            0.0,
                            frame.width as f32,
                            frame.height as f32,
                        );
                    }
                }
                self.draw_list(frame, gs, songs, cursor, rect, selected_dan_songs, now_ms);
            });
            if !animation.omit_foreground {
                self.draw_foreground(
                    frame,
                    gs,
                    now_ms,
                    animation.menu_character,
                    animation.selected_course.unwrap_or(1),
                    None,
                    animation.difficulty_counter.is_some(),
                );
            }
            return;
        }

        if let Some(song) = songs.get(cursor) {
            self.draw_genre_backdrop(
                frame,
                gs,
                song.background_type,
                song.background_color,
                now_ms,
                background_elapsed_ms,
            );
            if scrolling.is_none() {
                if let Some(panel) = &self.song_panel {
                    panel.blit_with_opacity(
                        frame,
                        0,
                        0,
                        panel.width,
                        panel.height,
                        0.0,
                        0.0,
                        frame.width as f32,
                        frame.height as f32,
                        content_opacity,
                    );
                }
            }
        }
        if self.slot_x.is_empty() || self.slot_y.is_empty() {
            return;
        }
        let center_slot = self.slot_y.len() / 2;
        let bar_size = self.bar_size;
        let song_count = songs.len() as i64;

        if content_opacity > 0.0 {
            frame.with_opacity(content_opacity, |frame| {
                for slot in 0..self.slot_x.len() {
                    let sx = self.slot_x[slot];
                    let sy = match self.slot_y.get(slot) {
                        Some(y) => *y,
                        None => continue,
                    };
                    let (sx, sy) = match scrolling {
                        Some(transition) => {
                            match animated_slot_position(
                                slot,
                                transition,
                                &self.slot_x,
                                &self.slot_y,
                            ) {
                                Some(position) => position,
                                None => continue,
                            }
                        }
                        None => (sx, sy),
                    };
                    let offset = slot as i64 - center_slot as i64;
                    if song_count == 0 {
                        continue;
                    }
                    // OpenTaiko's GetFromFlattenList wraps adjacent bars at both ends.
                    let index = cursor as i64 + offset;
                    if !self.list_wrap && !(0..song_count).contains(&index) {
                        continue;
                    }
                    let song_index = index.rem_euclid(song_count) as usize;
                    let song = &songs[song_index];
                    let special_texture = match song.kind {
                        SongBarKind::Random => self.bar_random.as_ref(),
                        SongBarKind::BackBox => self.bar_back.as_ref(),
                        SongBarKind::Song | SongBarKind::Box => None,
                    };
                    let genre_texture = self
                        .bar_genres
                        .get(song.genre % self.bar_genres.len().max(1));
                    let Some(tex) = special_texture.or(genre_texture) else {
                        continue;
                    };
                    let (native_w, native_h) = special_texture
                        .map(|texture| (texture.width as f32, texture.height as f32))
                        .unwrap_or(bar_size);
                    let w = native_w * gs;
                    let h = native_h * gs;
                    // SongSelect_Bar_X/Y are top-left coordinates in the reference
                    // CActSelect曲リスト, not centre anchors. The settled centre row is
                    // drawn later by draw_center_bar as OpenTaiko's DrawBarCenter
                    // nine-slice, so the carousel pass skips it.
                    let center_row = scrolling.is_none() && slot == center_slot;
                    if center_row {
                        continue;
                    }
                    // ctBoxOpen flies the inner slots toward SongSelect_Bar_Anim_X/Y
                    // while the folder list swaps underneath.
                    let (box_dx, box_dy) = if box_active {
                        self.box_slot_offset(slot, box_value)
                    } else {
                        (0.0, 0.0)
                    };
                    let bar_left = (sx - box_dx) * gs;
                    let bar_top = (sy - box_dy) * gs;
                    if special_texture.is_some() {
                        tex.blit(frame, 0, 0, tex.width, tex.height, bar_left, bar_top, w, h);
                    } else {
                        tex.blit_tinted(
                            frame,
                            0,
                            0,
                            tex.width,
                            tex.height,
                            bar_left,
                            bar_top,
                            w,
                            h,
                            song.bar_color,
                        );
                    }
                    if special_texture.is_none() {
                        if let Some(overlay) = &self.bar_genre_overlay {
                            overlay.blit(
                                frame,
                                0,
                                0,
                                overlay.width,
                                overlay.height,
                                bar_left,
                                bar_top,
                                w,
                                h,
                            );
                        }
                    }
                    // displayRegularCrowns rides every unselected song bar at 0.8
                    // scale (L2803); folders and the random bar never carry marks.
                    if song.kind == SongBarKind::Song {
                        self.draw_regular_crowns(
                            frame,
                            gs,
                            song,
                            sx - box_dx + self.regular_crowns_offset.0,
                            sy - box_dy + self.regular_crowns_offset.1,
                            0.8,
                            0.0,
                        );
                    }
                    // OpenTaiko draws side titles in the carousel pass; the settled
                    // center title/subtitle are drawn after its difficulty cards.
                    if scrolling.is_some() || slot != center_slot {
                        self.draw_bar_title(frame, gs, song, bar_left, bar_top, 1.0);
                    }
                }
            });
        }

        // OpenTaiko hides the selected-bar frame during movement unless the
        // skin opts out of that fade. Bar_Select.png is drawn above the rows;
        // during ctBarFlash the upper half fades out while the lower half
        // blinks over the same rect (the two halves are alternates).
        if !songs.is_empty() && (scrolling.is_none() || self.select_skip_fade) {
            if let Some(select) = &self.bar_select {
                let (dw, dh) = self
                    .select_size
                    .unwrap_or((select.width as f32, select.height as f32 / 2.0));
                let top_opacity = match animation.bar_flash {
                    Some(flash) => BarFlash::frame_alphas(flash.counter).0,
                    None if animation.difficulty_counter.is_some() => 0.0,
                    None => {
                        if self.select_skip_fade {
                            1.0
                        } else {
                            center_progress
                        }
                    }
                };
                if animation.bar_flash.is_some() {
                    // The flash halves fade through the renderer's real
                    // opacity channel (the tint path ignores tint alpha).
                    select.blit_tinted_with_opacity(
                        frame,
                        0,
                        0,
                        select.width,
                        (select.height / 2).max(1),
                        self.select_pos.0 * gs,
                        self.select_pos.1 * gs,
                        dw * gs,
                        dh * gs,
                        top_opacity.clamp(0.0, 1.0),
                        0x00FF_FFFF,
                    );
                } else {
                    select.blit_tinted_with_opacity(
                        frame,
                        0,
                        0,
                        select.width,
                        (select.height / 2).max(1),
                        self.select_pos.0 * gs,
                        self.select_pos.1 * gs,
                        dw * gs,
                        dh * gs,
                        top_opacity.clamp(0.0, 1.0),
                        0x00FF_FFFF,
                    );
                }
                if let Some(flash) = animation.bar_flash {
                    let bottom_opacity = BarFlash::frame_alphas(flash.counter).1;
                    if bottom_opacity > 0.0 {
                        select.blit_tinted_with_opacity(
                            frame,
                            0,
                            (select.height / 2).max(1),
                            select.width,
                            (select.height / 2).max(1),
                            self.select_pos.0 * gs,
                            self.select_pos.1 * gs,
                            dw * gs,
                            dh * gs,
                            bottom_opacity,
                            0x00FF_FFFF,
                        );
                    }
                }
            }
        }

        if content_opacity > 0.0 {
            frame.with_opacity(content_opacity, |frame| {
                // Settled centre bar: OpenTaiko's DrawBarCenter nine-slice, drawn
                // after Bar_Select and before the difficulty cards.
                if scrolling.is_none() {
                    if let (Some(song), Some(&x), Some(&y)) = (
                        songs.get(cursor),
                        self.slot_x.get(center_slot),
                        self.slot_y.get(center_slot),
                    ) {
                        self.draw_center_bar(
                            frame,
                            gs,
                            song,
                            x,
                            y,
                            center_move.0,
                            center_move.1,
                            center_open_anime,
                        );
                        // The selected bar's marks follow the settle counter: scale
                        // 0.8 + BarAnimeCount / 620 and the /1.1 damped centre move
                        // (CActSelect曲リスト L1455-1458).
                        if song.kind == SongBarKind::Song {
                            self.draw_regular_crowns(
                                frame,
                                gs,
                                song,
                                x + self.regular_crowns_offset.0 - center_move.0 / 1.1,
                                y + self.regular_crowns_offset.1 - center_move.1 / 1.1,
                                center_crown_scale(if self.legacy_crown_sheet {
                                    (center_progress * 62.0).floor()
                                } else {
                                    center_progress
                                }),
                                if self.legacy_crown_sheet {
                                    center_move.1 / 1.1 - center_move.1 / 1.15
                                } else {
                                    0.0
                                },
                            );
                        }
                    }
                }

                if scrolling.is_none() {
                    if let Some(song) = songs.get(cursor) {
                        if song.kind == SongBarKind::Box {
                            self.menu_assets.folder(
                                frame,
                                &song.box_character,
                                gs,
                                center_progress,
                                box_transition.map(|_| box_value as i32),
                            );
                        }
                        if song.kind == SongBarKind::Song {
                            let show_cards = center_open
                                .is_none_or(|open| open.counter >= 100 || self.shorten_frame_fade);
                            if show_cards {
                                let opacity = if self.shorten_frame_fade {
                                    1.0
                                } else {
                                    center_progress
                                };
                                self.draw_difficulty_cards(
                                    frame,
                                    gs,
                                    song,
                                    opacity,
                                    animation.score_frame_anime,
                                );
                            }
                        }
                        if let (Some(&x), Some(&y)) =
                            (self.slot_x.get(center_slot), self.slot_y.get(center_slot))
                        {
                            let ratio = match song.kind {
                                SongBarKind::Box => 1.0,
                                SongBarKind::BackBox => 0.0,
                                SongBarKind::Song | SongBarKind::Random => 1.0 / 1.1,
                            };
                            let title_x = (x + center_move.0 * ratio) * gs;
                            let title_y = (y - center_move.1 * ratio) * gs;
                            let title_opacity = if box_active {
                                selected_title_alpha / 255.0
                            } else {
                                1.0
                            };
                            self.draw_bar_title(frame, gs, song, title_x, title_y, title_opacity);
                            if song.kind == SongBarKind::Song {
                                let subtitle_opacity = if self.shorten_frame_fade {
                                    1.0
                                } else {
                                    center_progress
                                };
                                self.draw_bar_subtitle(
                                    frame,
                                    gs,
                                    song,
                                    title_x,
                                    title_y,
                                    subtitle_opacity,
                                );
                            }
                        }
                    }
                }
            });
        }
        if let Some(header) = &self.header {
            header.blit(
                frame,
                0,
                0,
                header.width,
                header.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }
        if let Some(footer) = &self.footer {
            footer.blit(
                frame,
                0,
                0,
                footer.width,
                footer.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }
        self.draw_countdown_timer(frame, gs, now_ms);
        if let Some(song) = songs
            .get(cursor)
            .filter(|song| song.kind == SongBarKind::Song)
        {
            if !self.info_foreground
                && (animation.difficulty_counter.is_none() || self.difficulty_info_show)
            {
                self.draw_song_info(frame, gs, song);
            }
            self.draw_song_number(frame, gs, songs, cursor);
        }
        self.draw_information(frame, gs, now_ms);
        self.draw_preimage(
            frame,
            gs,
            selected_preimage,
            now_ms,
            content_opacity,
            scrolling.is_some(),
        );
        let selected_score = songs.get(cursor).and_then(|song| {
            (song.kind == SongBarKind::Song)
                .then_some(())
                .and_then(|_| {
                    self.selected_high_score
                        .or_else(|| Some((nearest_score_course(song), 0)))
                })
        });
        if self.menu_character.is_some() {
            self.menu_epoch_ms.get_or_insert(now_ms);
        }
        if !animation.omit_foreground {
            self.draw_foreground(
                frame,
                gs,
                now_ms,
                animation.menu_character,
                animation.selected_course.unwrap_or(1),
                selected_score,
                animation.difficulty_counter.is_some(),
            );
        }
        self.draw_credit(frame, now_ms);
        self.menu_assets.draw_mods(frame, gs);
        if self.info_foreground
            && (animation.difficulty_counter.is_none() || self.difficulty_info_show)
        {
            if let Some(song) = songs
                .get(cursor)
                .filter(|song| song.kind == SongBarKind::Song)
            {
                self.draw_song_info(frame, gs, song);
            }
        }
    }

    pub fn draw_difficulty_search(&self, frame: &mut Frame, gs: f32, state: [i32; 3]) {
        self.menu_assets.search_difficulty(frame, gs, state);
    }

    pub fn configure_play_options(&mut self, options: &crate::play_options::PlayOptions) {
        self.menu_assets.configure_options(options);
        // The dan stage's modicons row reads the live CONFIG too; load the module now so the
        // options chosen before the first dan frame are the ones drawn.
        if self.modern_dan_root.is_some() && self.modern_dan.get().is_none() {
            let root = self.modern_dan_root.clone();
            let _ = self.modern_dan.set(
                root.as_deref()
                    .and_then(crate::dan_select::DanSelectSkin::load),
            );
        }
        if let Some(Some(modern)) = self.modern_dan.get_mut() {
            modern.configure_play_options(options);
        }
    }

    pub(crate) fn draw_preimage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        selected_path: Option<&std::path::Path>,
        now_ms: f64,
        content_opacity: f32,
        scrolling: bool,
    ) {
        let selected = selected_path
            .map(PathBuf::from)
            .unwrap_or_else(|| self.preimage_default_path.clone());
        if self.preimage_selected_path.as_ref() != Some(&selected) {
            self.preimage_selected_path = Some(selected.clone());
            self.preimage_current_path = Some(selected);
            self.preimage_selected_at_ms = Some(now_ms);
            self.preimage_texture = None;
            self.preimage_load_attempted = false;
        }

        if scrolling {
            self.preimage_selected_at_ms = Some(now_ms);
            return;
        }

        let selected_at = *self.preimage_selected_at_ms.get_or_insert(now_ms);
        if !self.preimage_load_attempted && now_ms - selected_at >= PREIMAGE_WAIT_MS {
            if let (Some(loader), Some(path)) = (
                self.preimage_loader.as_ref(),
                self.preimage_current_path.as_ref(),
            ) {
                loader.request(path.clone(), path.clone());
            }
            self.preimage_load_attempted = true;
        }
        if let Some(loader) = &self.preimage_loader {
            while let Some((loaded_path, texture)) = loader.try_ready() {
                if self.preimage_current_path.as_ref() != Some(&loaded_path) {
                    continue;
                }
                if let Some(texture) = texture {
                    self.preimage_texture = Some(texture);
                    self.preimage_selected_at_ms = Some(now_ms);
                } else if loaded_path != self.preimage_default_path
                    && self.preimage_default_path.is_file()
                {
                    self.preimage_current_path = Some(self.preimage_default_path.clone());
                    self.preimage_load_attempted = true;
                    self.preimage_selected_at_ms = Some(now_ms);
                    loader.request(
                        self.preimage_default_path.clone(),
                        self.preimage_default_path.clone(),
                    );
                }
            }
        }
        let Some(image) = self.preimage_texture.as_ref() else {
            return;
        };
        let elapsed = (now_ms - self.preimage_selected_at_ms.unwrap_or(now_ms)).max(0.0);
        let progress = (elapsed / PREIMAGE_FADE_MS).clamp(0.0, 1.0) as f32;
        let scale = 0.9 + progress * 0.1;
        let fit = (self.preimage_size.0 / image.width as f32)
            .min(self.preimage_size.1 / image.height as f32);
        let width = image.width as f32 * fit * scale;
        let height = image.height as f32 * fit * scale;
        let x = self.preimage_position.0 - width / 2.0;
        let y = self.preimage_position.1 - height / 2.0;
        image.blit_with_opacity(
            frame,
            0,
            0,
            image.width,
            image.height,
            x * gs,
            y * gs,
            width * gs,
            height * gs,
            progress * content_opacity,
        );
    }

    pub(crate) fn draw_countdown_timer(&self, frame: &mut Frame, gs: f32, now_ms: f64) {
        let Some(timer) = &self.timer else {
            return;
        };
        let elapsed_ms = (now_ms - self.select_epoch_ms.unwrap_or(now_ms)).max(0.0);
        let remaining = 100 - (elapsed_ms / 1000.0).floor().min(100.0) as i32;
        let mut digits = [0u8; 20];
        let count = decimal_digits(remaining as u64, &mut digits);
        let source_height = (timer.height / 2).max(1);
        for (index, digit) in digits[..count].iter().enumerate() {
            let (source_x, source_width) = cell_span(
                *digit as f32 * timer.width as f32 / 10.0,
                timer.width as f32 / 10.0,
                timer.width,
            );
            let offset = (count - 1 - index) as f32 - count as f32 / 2.0;
            let x = self.timer_position.0 - (self.timer_interval.0 * offset).trunc();
            let y = self.timer_position.1 - (self.timer_interval.1 * offset).trunc();
            timer.blit(
                frame,
                source_x,
                0,
                source_width,
                source_height,
                x * gs,
                y * gs,
                source_width as f32 * gs,
                source_height as f32 * gs,
            );
        }
    }

    pub(crate) fn draw_information(&self, frame: &mut Frame, gs: f32, now_ms: f64) {
        if let Some(background) = &self.information_background {
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                340.0 * gs,
                600.0 * gs,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
        }

        let (Some(front), Some(back)) = (&self.information_front, &self.information_back) else {
            return;
        };
        let elapsed_ms = (now_ms - self.select_epoch_ms.unwrap_or(now_ms)).max(0.0);
        let counter = ((elapsed_ms / 3.0).floor() as u64 + 300) % 3001;
        let (front_opacity, back_opacity) = if counter < 255 {
            (counter as f32 / 255.0, 1.0 - counter as f32 / 255.0)
        } else if counter < 1245 {
            (1.0, 0.0)
        } else if counter < 1500 {
            let progress = (counter - 1245) as f32 / 255.0;
            (1.0 - progress, progress)
        } else {
            (0.0, 1.0)
        };
        for (texture, opacity) in [(front, front_opacity), (back, back_opacity)] {
            texture.blit_with_opacity(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                340.0 * gs,
                600.0 * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
                opacity,
            );
        }
    }

    pub(crate) fn draw_credit(&self, frame: &mut Frame, now_ms: f64) {
        let Some(credit) = &self.credit else {
            return;
        };
        let elapsed_ms = (now_ms - self.select_epoch_ms.unwrap_or(now_ms)).max(0.0);
        let opacity = if elapsed_ms <= 510.0 {
            elapsed_ms / 2.0
        } else if elapsed_ms <= 3990.0 {
            255.0
        } else {
            255.0 - (elapsed_ms - 3990.0) / 2.0
        }
        .clamp(0.0, 255.0) as f32
            / 255.0;
        credit.blit_with_opacity(
            frame,
            0,
            0,
            credit.width,
            credit.height,
            0.0,
            0.0,
            credit.width as f32,
            credit.height as f32,
            opacity,
        );
    }

    pub fn legacy_foreground_on_top(&self) -> bool {
        self.menu_character.is_some()
    }

    /// v0.5.2.1 draws Donchan and the pad display after the difficulty actor.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_foreground(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        cue: crate::MenuCharacterCue,
        course: usize,
        selected_score: Option<(usize, i32)>,
        difficulty: bool,
    ) {
        if let (Some(character), Some(nameplate_width)) = (
            &self.menu_character,
            self.nameplate_skin
                .as_ref()
                .and_then(NameplateSkin::base_width),
        ) {
            let epoch = *self.menu_epoch_ms.get_or_insert(now_ms);
            character.draw(
                frame,
                gs,
                self.resolution,
                (
                    self.nameplate_position.0 + nameplate_width / 2.0,
                    self.nameplate_position.1,
                ),
                (now_ms - epoch).max(0.0),
                cue,
            );
        }
        if let Some(puchi) = &self.puchi {
            let width = self
                .nameplate_skin
                .as_ref()
                .and_then(NameplateSkin::base_width)
                .unwrap_or(220.0);
            let epoch = *self.menu_epoch_ms.get_or_insert(now_ms);
            puchi.draw_menu(
                frame,
                gs,
                (now_ms - epoch).max(0.0),
                (
                    self.nameplate_position.0 + width / 2.0,
                    self.nameplate_position.1,
                ),
            );
        }
        if !difficulty || self.difficulty_info_show {
            self.selection_hud.draw(frame, gs, course, selected_score);
        }
        if let Some(nameplate) = self.nameplate_skin.as_mut() {
            nameplate.draw(
                frame,
                gs,
                self.nameplate_position.0,
                self.nameplate_position.1,
                self.title_font.as_mut(),
            );
        }
    }
}
