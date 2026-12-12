use super::*;

impl SelectSkin {
    pub fn menu_character_epoch_ms(&self) -> Option<f64> {
        self.menu_epoch_ms
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_list_text(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        width: f32,
    ) {
        let colors = self.text_override.unwrap_or((0xFF193544, 0xFFEAF3F6));
        self.draw_genre_text(
            frame,
            text,
            x * gs,
            y * gs,
            size * gs,
            width * gs,
            2.0 * gs,
            0.0,
            colors,
        );
    }

    /// A bounded list has one row per entry. Folder colours and carousel
    /// expansion never resize it; all row and detail assets are skin supplied.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_list(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        rect: (u32, u32, u32, u32),
        dan_songs: &[tja_core::DanSong],
        now_ms: f64,
    ) {
        let (x, y, width, height) = (rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32);
        let rows = self.list_rows.unwrap_or(self.slot_y.len()).max(1);
        let pitch = height / rows as f32;
        let first = cursor
            .saturating_sub(rows / 2)
            .min(songs.len().saturating_sub(rows));
        for (row, song) in songs.iter().skip(first).take(rows).enumerate() {
            let selected = first + row == cursor;
            let top = y + row as f32 * pitch;
            let texture = if selected {
                self.bar_select.as_ref().or(self.bar_genres.first())
            } else {
                self.bar_genres.first()
            };
            if let Some(texture) = texture {
                let source_height = if selected && self.bar_select.is_some() {
                    texture.height / 2
                } else {
                    texture.height
                };
                texture.blit(
                    frame,
                    0,
                    0,
                    texture.width,
                    source_height,
                    x * gs,
                    top * gs,
                    width * gs,
                    self.bar_size.1.min(pitch) * gs,
                );
            }
            if let Some(icons) = &self.list_icons {
                let cell = icons.width / 4;
                let index = match song.kind {
                    SongBarKind::Song => 0,
                    SongBarKind::Box => 1,
                    SongBarKind::BackBox => 2,
                    SongBarKind::Random => 3,
                };
                icons.blit(
                    frame,
                    index * cell,
                    0,
                    cell,
                    icons.height,
                    (x + 16.0) * gs,
                    (top + 16.0) * gs,
                    32.0 * gs,
                    32.0 * gs,
                );
            }
            self.draw_list_text(
                frame,
                gs,
                &song.title,
                x + 56.0 + (width - 176.0) / 2.0,
                top + self.bar_size.1.min(pitch) / 2.0,
                self.song_title_size,
                width - 176.0,
            );
            if song.kind == SongBarKind::Song && song.course_index == 5 {
                if let Some(badge) = &self.dan_list_badge {
                    badge.blit(
                        frame,
                        0,
                        0,
                        badge.width,
                        badge.height,
                        (x + width - 127.0) * gs,
                        (top + 17.0) * gs,
                        110.0 * gs,
                        30.0 * gs,
                    );
                } else {
                    self.draw_list_text(
                        frame,
                        gs,
                        "段位認定",
                        x + width - 72.0,
                        top + 32.0,
                        14.0,
                        100.0,
                    );
                }
            } else if song.kind == SongBarKind::Song {
                self.draw_regular_crowns(frame, gs, song, x + width - 76.0, top + 32.0, 0.65, 0.0);
            }
        }
        let count = if songs.is_empty() {
            "0 / 0".to_owned()
        } else {
            format!("{} / {}", cursor + 1, songs.len())
        };
        self.draw_list_text(frame, gs, &count, x + width - 40.0, y - 30.0, 15.0, 100.0);
        if songs.len() > rows {
            let track_height = height - (pitch - self.bar_size.1.min(pitch));
            let thumb_height = track_height * rows as f32 / songs.len() as f32;
            let thumb_y =
                y + (track_height - thumb_height) * first as f32 / (songs.len() - rows) as f32;
            let color = self.text_override.map_or(0xFF193544, |colors| colors.0);
            frame.fill_rect(
                (x + width + 8.0) * gs,
                thumb_y * gs,
                3.0 * gs,
                thumb_height * gs,
                color,
            );
        }
        let (dx, dy, dw, _) = self.list_detail_rect;
        let (dx, dy, dw) = (dx as f32, dy as f32, dw as f32);
        let Some(song) = songs.get(cursor) else {
            self.draw_list_text(
                frame,
                gs,
                "曲がありません",
                dx + dw / 2.0,
                dy + 90.0,
                26.0,
                dw - 48.0,
            );
            return;
        };
        let title_width = dw - 48.0;
        let split = self.title_font.as_ref().and_then(|font| {
            if font.measure_text(&song.title, 26.0 * gs) <= title_width * gs {
                return None;
            }
            let mut width = 0.0;
            let mut buffer = [0; 4];
            song.title.char_indices().find_map(|(index, ch)| {
                width += font.measure_text(ch.encode_utf8(&mut buffer), 26.0 * gs);
                (width > title_width * gs && index > 0).then_some(index)
            })
        });
        if let Some(split) = split {
            self.draw_list_text(
                frame,
                gs,
                &song.title[..split],
                dx + dw / 2.0,
                dy + 71.0,
                26.0,
                title_width,
            );
            self.draw_list_text(
                frame,
                gs,
                &song.title[split..],
                dx + dw / 2.0,
                dy + 105.0,
                26.0,
                title_width,
            );
        } else {
            self.draw_list_text(
                frame,
                gs,
                &song.title,
                dx + dw / 2.0,
                dy + 85.0,
                26.0,
                title_width,
            );
        }
        if song.kind == SongBarKind::Song {
            if song.course_index == 5 {
                let page = (now_ms.max(0.0) / 4000.0) as usize % dan_songs.len().div_ceil(5).max(1);
                for (index, item) in dan_songs.iter().enumerate().skip(page * 5).take(5) {
                    let title = if self.legacy_format && item.title_show {
                        "???"
                    } else {
                        &item.title
                    };
                    self.draw_list_text(
                        frame,
                        gs,
                        &format!("{}  {}", index + 1, title),
                        dx + dw / 2.0,
                        dy + 154.0 + (index % 5) as f32 * 34.0,
                        16.0,
                        title_width,
                    );
                }
                return;
            }
            self.draw_list_text(
                frame,
                gs,
                &song.subtitle,
                dx + dw / 2.0,
                dy + 145.0,
                15.0,
                title_width,
            );
            if self.show_bpm && song.bpms[0] > 0 {
                let bpm = if song.bpms[1] == song.bpms[2] {
                    format!("BPM {}", song.bpms[0])
                } else {
                    format!("BPM {}  ({}–{})", song.bpms[0], song.bpms[1], song.bpms[2])
                };
                self.draw_list_text(
                    frame,
                    gs,
                    &bpm,
                    dx + dw / 2.0,
                    dy + 170.0,
                    16.0,
                    title_width,
                );
            }
            self.draw_difficulty_cards(frame, gs, song, 1.0, None);
            if let Some((_, score)) = self.selected_high_score.filter(|(_, score)| *score > 0) {
                self.draw_list_text(
                    frame,
                    gs,
                    &format!("ベストスコア  {score}"),
                    dx + dw / 2.0,
                    dy + 202.0,
                    14.0,
                    title_width,
                );
            }
        }
    }

    pub(crate) fn draw_bar_title(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        left: f32,
        top: f32,
        opacity: f32,
    ) {
        let (offset, size) = match song.kind {
            SongBarKind::Random => (self.random_title_offset, self.song_title_size),
            SongBarKind::BackBox => (self.back_title_offset, self.song_title_size),
            SongBarKind::Box => (self.box_title_offset, self.box_title_size),
            SongBarKind::Song => (self.title_offset, self.song_title_size),
        };
        let fade = opacity.clamp(0.0, 1.0);
        let alpha = ((fade * 255.0).round() as u32) << 24;
        let (foreground, outline) = self.text_override.unwrap_or(song.text_colors);
        self.draw_genre_text(
            frame,
            &song.title,
            left + offset.0 * gs,
            top + offset.1 * gs,
            size * gs,
            self.title_max_width * gs,
            3.0 * gs,
            open_taiko_outline_radius(size) * gs,
            (
                alpha | (foreground & 0xFF_FFFF),
                alpha | (outline & 0xFF_FFFF),
            ),
        );
    }

    pub(crate) fn draw_bar_subtitle(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        left: f32,
        top: f32,
        opacity: f32,
    ) {
        if song.subtitle.is_empty() {
            return;
        }
        // OpenTaiko fades the settled subtitle in with BarAnimeCount.
        let fade = opacity.clamp(0.0, 1.0);
        if fade <= 0.0 {
            return;
        }
        let alpha = ((fade * 255.0).round() as u32) << 24;
        let (foreground, outline) = self.text_override.unwrap_or(song.text_colors);
        self.draw_genre_text(
            frame,
            &song.subtitle,
            left + self.subtitle_offset.0 * gs,
            top + self.subtitle_offset.1 * gs,
            self.subtitle_font_size * gs,
            self.subtitle_max_width * gs,
            2.0 * gs,
            open_taiko_outline_radius(self.subtitle_font_size) * gs,
            (
                alpha | (foreground & 0xFF_FFFF),
                alpha | (outline & 0xFF_FFFF),
            ),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_genre_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        center_x: f32,
        center_y: f32,
        size: f32,
        max_width: f32,
        fallback_scale: f32,
        outline_radius: f32,
        (foreground, outline): (u32, u32),
    ) {
        let outline_radius = outline_radius * self.text_outline_scale;
        if text.is_empty() {
            return;
        }
        if let Some(font) = self.title_font.as_mut() {
            // The default font stands in for 0.5.3's MS UI Gothic: place it
            // with the PC's metrics and CPrivateFont.DrawPrivateFont's Near
            // layout (CSkin.cs:3031 default edge ratio, CPrivateFont.cs:432-447).
            let top_y = crate::fonts::pc_near_text_top(font, center_y, size)
                .unwrap_or_else(|| center_y - font.line_height(size) / 2.0);
            font.draw_outlined_text_fitted(
                frame,
                text,
                center_x,
                top_y,
                size,
                max_width,
                foreground,
                outline,
                outline_radius,
            );
            return;
        }

        let text_width = text.chars().count() as f32 * 4.0 * fallback_scale;
        let left = center_x - text_width / 2.0;
        let top = center_y - 2.5 * fallback_scale;
        for (dx, dy) in [
            (-outline_radius, -outline_radius),
            (0.0, -outline_radius),
            (outline_radius, -outline_radius),
            (-outline_radius, 0.0),
            (outline_radius, 0.0),
            (-outline_radius, outline_radius),
            (0.0, outline_radius),
            (outline_radius, outline_radius),
        ] {
            draw_text(frame, text, left + dx, top + dy, fallback_scale, outline);
        }
        draw_text(frame, text, left, top, fallback_scale, foreground);
    }

    pub(crate) fn draw_genre_backdrop(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        genre: usize,
        tint: u32,
        now_ms: f64,
        background_elapsed_ms: f64,
    ) {
        self.collect_genre_backgrounds(now_ms);
        let genre = genre.min(GENRE_BACKGROUND_COUNT - 1);
        if self.bg_genre_index != Some(genre) {
            let previous = self.bg_genre_index;
            self.bg_previous_genre_index = previous;
            self.bg_genre_index = Some(genre);
            self.bg_genre_swap_ms = now_ms;
            for (index, texture) in self.genre_backgrounds.iter_mut().enumerate() {
                if Some(index) != previous && index != genre {
                    *texture = None;
                    if !self
                        .genre_background_load_pending
                        .get(index)
                        .copied()
                        .unwrap_or(false)
                    {
                        if let Some(attempted) = self.genre_background_load_attempted.get_mut(index)
                        {
                            *attempted = false;
                        }
                    }
                }
            }
        }

        if let Some(index) = self.bg_genre_index {
            self.load_genre_background(index);
            draw_tiled(
                &self.genre_backgrounds,
                frame,
                gs,
                index,
                self.resolution,
                background_elapsed_ms,
                1.0,
                tint,
            );
        }
        let elapsed = (now_ms - self.bg_genre_swap_ms).max(0.0);
        if elapsed < GENRE_BACKGROUND_FADE_MS {
            if let Some(index) = self.bg_previous_genre_index {
                self.load_genre_background(index);
                let opacity = ((GENRE_BACKGROUND_FADE_MS - elapsed).min(255.0) / 255.0)
                    .clamp(0.0, 1.0) as f32;
                draw_tiled(
                    &self.genre_backgrounds,
                    frame,
                    gs,
                    index,
                    self.resolution,
                    background_elapsed_ms,
                    opacity,
                    tint,
                );
            }
        } else if let Some(previous) = self.bg_previous_genre_index.take() {
            if Some(previous) != self.bg_genre_index {
                self.genre_backgrounds[previous] = None;
                if !self.genre_background_load_pending[previous] {
                    self.genre_background_load_attempted[previous] = false;
                }
            }
        }
    }

    pub(crate) fn collect_genre_backgrounds(&mut self, now_ms: f64) {
        let mut ready = Vec::new();
        if let Some(loader) = &self.genre_background_loader {
            while let Some(result) = loader.try_ready() {
                ready.push(result);
            }
        }
        for (index, background) in ready {
            if index >= self.genre_backgrounds.len() {
                continue;
            }
            self.genre_background_load_pending[index] = false;
            if Some(index) == self.bg_genre_index || Some(index) == self.bg_previous_genre_index {
                self.genre_backgrounds[index] = background;
                if Some(index) == self.bg_genre_index && self.genre_backgrounds[index].is_some() {
                    // Start the crossfade when the new art is ready instead of
                    // making decode time part of the visible carousel animation.
                    self.bg_genre_swap_ms = now_ms;
                }
            } else {
                self.genre_backgrounds[index] = None;
                self.genre_background_load_attempted[index] = false;
            }
        }
    }

    pub(crate) fn load_genre_background(&mut self, index: usize) {
        if index >= self.genre_backgrounds.len()
            || index >= self.genre_background_load_attempted.len()
        {
            return;
        }
        if self.genre_background_load_attempted[index] {
            return;
        }
        self.genre_background_load_attempted[index] = true;
        let Some(loader) = &self.genre_background_loader else {
            return;
        };
        let path = self
            .genre_background_dir
            .join(format!("GenreBackground_{index}.png"));
        if loader.request(index, path) {
            self.genre_background_load_pending[index] = true;
        } else {
            self.genre_background_load_attempted[index] = false;
        }
    }

    /// `CActSelect曲リスト` score cards. Regular cards fade with BarAnimeCount;
    /// the switching-Ura card (Edit slot while Omote exists) instead follows
    /// the ctScoreFrameAnime breathing loop (L1575-1590).
    pub(crate) fn draw_difficulty_cards(
        &self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        opacity: f32,
        score_frame_anime: Option<u16>,
    ) {
        let (Some(frame_score), Some(level_number)) = (&self.frame_score, &self.level_number)
        else {
            return;
        };
        let cell_width = (frame_score.width / 5).max(1);
        for (course, level) in song.levels.iter().enumerate() {
            if *level < 0 {
                continue;
            }
            // OpenTaiko keeps the Ura card at the Oni slot while Omote exists
            // and drives its opacity from ctScoreFrameAnime instead.
            let switching_ura = self.list_rect.is_none() && course == 4 && song.levels[3] >= 0;
            let ura_alpha = score_frame_anime.map_or(0.0, score_frame_breathing);
            let alpha = if switching_ura {
                opacity * ura_alpha
            } else {
                opacity
            };
            let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
            if alpha == 0 {
                continue;
            }
            let tint = (alpha << 24) | 0x00FF_FFFF;
            let displaying = if self.list_rect.is_some() {
                course
            } else {
                course.min(3)
            };
            let Some(&x) = self.frame_score_x.get(displaying) else {
                continue;
            };
            let y = self.frame_score_y.get(displaying).copied().unwrap_or(342.0);
            frame_score.blit_tinted_with_opacity(
                frame,
                course * cell_width,
                0,
                cell_width.min(frame_score.width.saturating_sub(course * cell_width)),
                frame_score.height,
                x * gs,
                y * gs,
                cell_width as f32 * gs,
                frame_score.height as f32 * gs,
                alpha as f32 / 255.0,
                0x00FF_FFFF,
            );
            if song.metadata.branches[course] {
                // Omote and Ura occupy one card. Retire the underlying mark as
                // Ura appears so an Omote-only branch label cannot leak through.
                let branch_alpha = if self.list_rect.is_none() && course == 3 && song.levels[4] >= 0
                {
                    1. - ura_alpha
                } else {
                    1.
                };
                self.menu_assets.branch(
                    frame,
                    (x, y),
                    gs,
                    false,
                    alpha as f32 / 255. * branch_alpha,
                );
            }
            let level_x = self
                .level_number_x
                .get(displaying)
                .copied()
                .unwrap_or(x + 128.0);
            let level_y = self
                .level_number_y
                .get(displaying)
                .copied()
                .unwrap_or(600.0);
            numbers::draw_number_tinted(
                level_number,
                frame,
                *level,
                (level_x, level_y),
                self.level_number_interval.0,
                gs,
                tint,
            );
            if let Some(colored) = self.menu_assets.texture("Level_Number_Colored") {
                numbers::draw_number_tinted(
                    colored,
                    frame,
                    *level,
                    (level_x, level_y),
                    self.level_number_interval.0,
                    gs,
                    (alpha << 24) | (self.menu_assets.color(course) & 0x00ffffff),
                );
            }
            let count = if *level > 0 { level.ilog10() + 1 } else { 1 } as f32;
            self.menu_assets.level_icon(
                frame,
                "Level_Number_Icon",
                song.metadata.level_icons[course],
                level_x
                    + self.level_number_interval.0 * (count / 2.)
                    + level_number.width as f32 / 10.,
                level_y,
                gs,
            );
        }
    }

    pub(crate) fn draw_song_info(&mut self, frame: &mut Frame, gs: f32, song: &SongBar) {
        self.menu_assets.info(frame, gs, &song.metadata);
        if self.show_bpm {
            if let Some(number) = &self.bpm_number {
                for (index, bpm) in song.bpms.iter().copied().enumerate() {
                    numbers::draw_number_from_right(
                        number,
                        frame,
                        bpm,
                        (
                            self.bpm_x.get(index).copied().unwrap_or(1860.0),
                            self.bpm_y.get(index).copied().unwrap_or(30.0),
                        ),
                        self.bpm_interval,
                        gs,
                    );
                }
            }
        }
        if self.show_maker && !song.maker.is_empty() {
            if let Some(font) = self.box_font.as_mut() {
                let fitted = fit_font_size(
                    font,
                    &song.maker,
                    self.maker_size * gs,
                    self.maker_max_width * gs,
                );
                font.draw_text(
                    frame,
                    &song.maker,
                    self.maker_pos.0 * gs,
                    self.maker_pos.1 * gs,
                    fitted,
                    0xFFFFFFFF,
                );
            }
        }
    }

    pub(crate) fn draw_song_number(
        &self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
    ) {
        let Some(number) = &self.song_number else {
            return;
        };
        let (Some(&current_x), Some(&total_x), Some(&current_y), Some(&total_y)) = (
            self.song_number_x.first(),
            self.song_number_x.get(1),
            self.song_number_y.first(),
            self.song_number_y.get(1),
        ) else {
            return;
        };
        let current = songs
            .iter()
            .take(cursor.saturating_add(1))
            .filter(|song| song.kind == SongBarKind::Song)
            .count();
        let total = songs
            .iter()
            .filter(|song| song.kind == SongBarKind::Song)
            .count();
        numbers::draw_number(
            number,
            frame,
            current.min(i32::MAX as usize) as i32,
            current_x,
            current_y,
            self.song_number_interval,
            gs,
        );
        numbers::draw_number(
            number,
            frame,
            total.min(i32::MAX as usize) as i32,
            total_x,
            total_y,
            self.song_number_interval,
            gs,
        );
    }
}

/// Whole-pixel destination rect for one nine-slice tile.
///
/// `Frame::blit` starts a scaled blit at `floor(dx)` but covers
/// `ceil(width)` pixels, so two tiles whose fractional edges meet would each
/// paint the shared boundary pixel. Opaque art hides that, but the
/// semi-transparent `Bar_Genre_Overlay.png` composites twice there and the
/// seam shows as a 1px bright line. Rounding both edges to whole pixels keeps
/// neighbouring tiles contiguous without double-painting the shared column
/// or row.
pub(crate) fn nine_slice_rect(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    gs: f32,
) -> (f32, f32, f32, f32) {
    let left = (x * gs).round();
    let top = (y * gs).round();
    let right = ((x + width) * gs).round();
    let bottom = ((y + height) * gs).round();
    (left, top, (right - left).max(1.0), (bottom - top).max(1.0))
}

pub(crate) fn thirds_slice(size: usize, index: usize) -> (usize, usize) {
    if size < 3 {
        return if size == 0 {
            (0, 0)
        } else {
            (index.min(size - 1), 1)
        };
    }
    let start = index * size / 3;
    let end = (index + 1) * size / 3;
    (start, end - start)
}

/// The condition names of the dan list: v0.5.3 uses the Dan_Cert names (`CLang` 1010+type); the
/// 0.7 dan module keeps its own short names.
pub(crate) fn list_exam_label(legacy: bool, kind: tja_core::DanExamType) -> &'static str {
    if legacy {
        crate::dan_exam_label(kind)
    } else {
        dan_exam_label(kind)
    }
}

pub(crate) fn dan_exam_label(kind: tja_core::DanExamType) -> &'static str {
    match kind {
        tja_core::DanExamType::Gauge => "魂ゲージ",
        tja_core::DanExamType::Score => "スコア",
        tja_core::DanExamType::Accuracy => "良率",
        tja_core::DanExamType::PercentPerfect => "良率",
        tja_core::DanExamType::Roll => "連打数",
        tja_core::DanExamType::Hit => "良可数",
        tja_core::DanExamType::Combo => "最大コンボ",
        tja_core::DanExamType::JudgePerfect => "良",
        tja_core::DanExamType::JudgeGood => "可",
        tja_core::DanExamType::JudgeBad => "不可",
        tja_core::DanExamType::JudgeAlib => "アドリブ",
        tja_core::DanExamType::JudgeMine => "地雷",
    }
}

/// The dan list's level number, as the v0.5.3 reference draws it (`tLevelNumberDraw`,
/// CActSelect段位リスト.cs:577-586, `tLevelNumberDraw(x, y, level)` at row y = 207 + 73·i):
/// the whole number is one run of cells, `step` apart, that starts at
/// `x - step·len/2 + cell/2` and whose top edge is `y - cell_height/2`.
pub(crate) fn draw_dan_level_number(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    (x, y): (f32, f32),
    step: (f32, f32),
    gs: f32,
    tint: u32,
) {
    let cell_width = texture.width / 10;
    if cell_width == 0 {
        return;
    }
    let digits: Vec<usize> = value
        .max(0)
        .to_string()
        .bytes()
        .map(|b| (b - b'0') as usize)
        .collect();
    let len = digits.len() as f32;
    let left = x - step.0 * len * 0.5 + cell_width as f32 * 0.5;
    let top = y - texture.height as f32 * 0.5;
    for (index, digit) in digits.iter().enumerate() {
        let k = index as f32;
        texture.blit_tinted(
            frame,
            digit * cell_width,
            0,
            cell_width,
            texture.height,
            (left + step.0 * k) * gs,
            top * gs,
            cell_width as f32 * gs,
            texture.height as f32 * gs,
            tint,
        );
    }
}

pub(crate) fn dan_song_opacity(index: usize, song_count: usize, phase_ms: f64) -> u32 {
    if song_count <= 3 {
        return 255;
    }
    let sections = song_count.div_ceil(3).max(1);
    let split = 4000.0 / sections as f64;
    let section = index / 3;
    let elapsed = phase_ms - split * section as f64;
    if elapsed < 0.0 || elapsed > split {
        return 0;
    }
    let sine = (phase_ms * std::f64::consts::PI / split).sin().abs();
    if sine <= f64::EPSILON {
        0
    } else {
        (sine.powf(0.2) * 255.0).round() as u32
    }
}

pub(crate) fn dan_exam_opacity(slot: i32, multiple_pages: bool, phase_ms: f64) -> u32 {
    if !multiple_pages {
        return 255;
    }
    let tick = phase_ms.floor() as i32;
    let half = (slot - 2) / 3;
    let opacity = if half == 0 {
        if tick > 3745 {
            tick - 3745
        } else if tick > 1745 {
            2000 - tick
        } else {
            255
        }
    } else if tick > 3745 {
        4000 - tick
    } else if tick > 1745 {
        tick - 1745
    } else {
        0
    };
    opacity.clamp(0, 255) as u32
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_dan_sheet_value(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    position: (f32, f32),
    interval: (f32, f32),
    text_width: f32,
    range_less: Option<bool>,
    soul_sheet: bool,
    tint: u32,
    gs: f32,
) {
    let (cell_w, cell_h) = (texture.width / 10, texture.height / 2);
    if cell_w == 0 || cell_h == 0 {
        return;
    }
    let label_width = (text_width.max(0.0) as usize).min(texture.width);
    let label_x = if let Some(less) = range_less {
        let x = usize::from(less) * label_width;
        if x + label_width <= texture.width {
            x
        } else {
            return;
        }
    } else {
        0
    };
    if label_width > 0 {
        // v0.5.3 tExamDraw: the range label and the digits sit at y - 24/2 (Dani_Exam_Number).
        // tSoulDraw: the unit sits 16 px per digit right of the value; tExamDraw: 19 px per digit.
        let digit_count = value.max(0).to_string().len() as f32;
        let label_origin = if soul_sheet {
            position.0 + interval.0 * digit_count
        } else {
            position.0 + 19.0 * digit_count
        };
        let label_y = position.1 + interval.1 - cell_h as f32 * 0.5;
        texture.blit_tinted(
            frame,
            label_x,
            cell_h,
            label_width,
            cell_h,
            label_origin * gs,
            label_y * gs,
            label_width as f32 * gs,
            cell_h as f32 * gs,
            tint,
        );
    }
    let digits = value.max(0).to_string();
    for (offset, digit) in digits.bytes().rev().enumerate() {
        let Some(digit) = digit.checked_sub(b'0').map(usize::from) else {
            continue;
        };
        let x = if soul_sheet {
            position.0 - interval.0 * offset as f32 + cell_w as f32 * 0.5
        } else {
            // tExamDraw: the digits run left to right from x, 16 px apart, top-left at (x, y - 24/2).
            position.0 + interval.0 * (digits.len() - 1 - offset) as f32
        };
        let y = position.1 - interval.1 * offset as f32 - cell_h as f32 * 0.5;
        texture.blit_tinted(
            frame,
            digit * cell_w,
            0,
            cell_w,
            cell_h,
            x * gs,
            y * gs,
            cell_w as f32 * gs,
            cell_h as f32 * gs,
            tint,
        );
    }
}

pub(crate) fn fit_font_size(font: &GlyphFont, text: &str, base_size: f32, max_width: f32) -> f32 {
    let width = font.measure_text(text, base_size);
    if width <= max_width || width == 0.0 {
        base_size
    } else {
        (base_size * max_width / width).max(1.0)
    }
}
