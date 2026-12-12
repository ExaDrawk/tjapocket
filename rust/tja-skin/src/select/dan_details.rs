use super::*;

impl SelectSkin {
    pub(crate) fn draw_dan_challenge_choice(
        &self,
        frame: &mut Frame,
        gs: f32,
        challenge_choice: Option<usize>,
    ) {
        if let Some(choice) = challenge_choice {
            if let Some(base) = &self.dan_challenge[0] {
                base.blit(
                    frame,
                    0,
                    0,
                    base.width,
                    base.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                );
            }
            let selected = choice.min(2);
            if let (Some(texture), Some(&x), Some(&y)) = (
                &self.dan_challenge[2],
                self.dan_challenge_x.get(2 - selected),
                self.dan_challenge_y.get(2 - selected),
            ) {
                let (sx, sy, sw, sh) = self.dan_challenge_rects[2 - selected];
                texture.blit(
                    frame,
                    sx as usize,
                    sy as usize,
                    sw as usize,
                    sh as usize,
                    x * gs,
                    y * gs,
                    sw as f32 * gs,
                    sh as f32 * gs,
                );
            }
            if let Some(overlay) = &self.dan_challenge[1] {
                overlay.blit(
                    frame,
                    0,
                    0,
                    overlay.width,
                    overlay.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                );
            }
        }
    }

    pub(crate) fn draw_dan_song_details(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        dan_songs: &[tja_core::DanSong],
        now_ms: f64,
    ) {
        if dan_songs.is_empty() {
            return;
        }
        let phase = {
            let epoch = *self.dan_exam_anim_epoch_ms.get_or_insert(now_ms);
            (now_ms - epoch).max(0.0).rem_euclid(4000.0)
        };
        let exam_count = dan_songs
            .iter()
            .flat_map(|song| song.exams.iter())
            .map(|exam| exam.slot)
            .filter(|slot| (1..=7).contains(slot))
            .max()
            .unwrap_or(0);
        if let Some(exam) = dan_songs
            .first()
            .and_then(|song| song.exams.iter().find(|exam| exam.slot == 1))
        {
            if let Some(block) = self.dan_exam_blocks[2].as_ref() {
                block.blit(
                    frame,
                    0,
                    0,
                    block.width,
                    block.height,
                    self.dan_gauge_block_position.0 * gs,
                    self.dan_gauge_block_position.1 * gs,
                    block.width as f32 * gs,
                    block.height as f32 * gs,
                );
            }
            if let Some(font) = self.title_font.as_mut() {
                numbers::draw_outlined_text(
                    font,
                    frame,
                    list_exam_label(self.legacy_format, exam.kind),
                    self.dan_gauge_title_position.0 * gs,
                    // The label's ink sits 12 px (720p) above the configured anchor (measured on the reference).
                    (self.dan_gauge_title_position.1 - 12.0) * gs,
                    self.dan_exam_size * DAN_EXAM_POINT_TO_PX * gs,
                    // CActSelect段位リスト.cs:68 / Dan_Cert.cs:135 ttkExams: TitleTextureKey(…, White, SaddleBrown):
                    // forecolor is the glyph fill (CPrivateFont.cs:251), backcolor the edge.
                    0xFFFF_FFFF,
                    0xFF8B_4513,
                    1.0 * gs,
                );
            }
            if let Some(sheet) = self.dan_soul_number.as_ref() {
                draw_dan_sheet_value(
                    sheet,
                    frame,
                    exam.red_value,
                    self.dan_gauge_value_position,
                    self.dan_soul_number_interval,
                    self.dan_soul_number_text_width,
                    None,
                    true,
                    0xFFFF_FFFF,
                    gs,
                );
            } else if let Some(font) = self.title_font.as_mut() {
                numbers::draw_outlined_text(
                    font,
                    frame,
                    &format!(
                        "{} {}",
                        list_exam_label(self.legacy_format, exam.kind),
                        exam.red_value
                    ),
                    self.dan_gauge_value_position.0 * gs,
                    self.dan_gauge_value_position.1 * gs,
                    self.dan_exam_size * DAN_EXAM_POINT_TO_PX * gs,
                    0xFFFFFFFF,
                    0xFF302010,
                    1.0 * gs,
                );
            }
        }
        for (slot, song) in dan_songs.iter().enumerate() {
            let positions = slot % 3;
            let opacity = dan_song_opacity(slot, dan_songs.len(), phase);
            if opacity == 0 {
                continue;
            }
            let tint = (opacity << 24) | 0x00FF_FFFF;
            let title_x = self.dan_title_x.get(positions).copied();
            let title_y = self.dan_title_y.get(positions).copied();
            // Hidden titles ("???") are a v0.5.3 list rule (CActSelect段位リスト.cs:535); 0.7.0.7 shows them here.
            let visible_title = if self.legacy_format && song.title_show {
                "???"
            } else {
                &song.title
            };
            if let (Some(font), Some(x), Some(y)) = (self.title_font.as_mut(), title_x, title_y) {
                let size = self.dan_title_size * gs;
                let width = font.measure_text(visible_title, size);
                let available = ((self.resolution.0 - x - 64.0) * gs).max(1.0);
                let scale = (available / width.max(1.0)).min(1.0);
                numbers::draw_outlined_text(
                    font,
                    frame,
                    visible_title,
                    x * gs + width * scale * 0.5,
                    y * gs,
                    size * scale,
                    // TitleTextureKey(title, pfDanSong, Color.White, Color.Black, 700): white fill, black edge.
                    tint,
                    opacity << 24,
                    // CPrivateFont.cs:419 (0.5.3): the edge pen is 10*pt/Font_Edge_Ratio (CSkin.cs:3031, default 30),
                    // i.e. radius size*4/30. The fixed 3px was thinner than the reference.
                    open_taiko_outline_radius(size * scale) * gs,
                );
            }
            if let (Some(symbol), Some(&x), Some(&y)) = (
                &self.dan_difficulty_symbol,
                self.dan_difficulty_x.get(positions),
                self.dan_difficulty_y.get(positions),
            ) {
                let cell_width = (symbol.width / 5).max(1);
                let difficulty = song.difficulty.clamp(0, 4) as usize;
                symbol.blit_tinted(
                    frame,
                    difficulty * cell_width,
                    0,
                    cell_width,
                    symbol.height,
                    (x - cell_width as f32 * 0.5) * gs,
                    (y - symbol.height as f32 * 0.5) * gs,
                    cell_width as f32 * gs,
                    symbol.height as f32 * gs,
                    tint,
                );
            }
            if let (Some(level), Some(&x), Some(&y)) = (
                &self.dan_level_number,
                self.dan_level_x.get(positions),
                self.dan_level_y.get(positions),
            ) {
                if self.legacy_format {
                    draw_dan_level_number(
                        level,
                        frame,
                        song.level,
                        (x, y),
                        self.dan_level_interval,
                        gs,
                        tint,
                    );
                } else {
                    numbers::draw_number_tinted(
                        level,
                        frame,
                        song.level,
                        (x * gs, y * gs),
                        self.dan_level_interval.0 * gs,
                        gs,
                        tint,
                    );
                }
            }
        }

        let multiple_exam_pages = exam_count > 4;
        for slot in 2..=exam_count {
            let row = (slot as usize - 2) % 3;
            let opacity = dan_exam_opacity(slot, multiple_exam_pages, phase);
            if opacity == 0 {
                continue;
            }
            let tint = (opacity << 24) | 0x00FF_FFFF;
            let condition = dan_songs
                .iter()
                .flat_map(|song| song.exams.iter())
                .find(|condition| condition.slot == slot);
            let Some(condition) = condition else { continue };
            let individual = dan_songs
                .last()
                .is_some_and(|song| song.exams.iter().any(|exam| exam.slot == slot));
            let song_count = dan_songs.len();
            let block_index = if individual {
                match song_count {
                    0..=1 => 0,
                    2..=3 => 1,
                    _ => 3,
                }
            } else {
                0
            };
            if let (Some(block), Some(&x), Some(&y)) = (
                self.dan_exam_blocks
                    .get(block_index)
                    .and_then(Option::as_ref),
                self.dan_exam_block_x.get(row),
                self.dan_exam_block_y.get(row),
            ) {
                block.blit_tinted(
                    frame,
                    0,
                    0,
                    block.width,
                    block.height,
                    x * gs,
                    y * gs,
                    block.width as f32 * gs,
                    block.height as f32 * gs,
                    tint,
                );
            }
            if let (Some(font), Some(&x), Some(&y)) = (
                self.title_font.as_mut(),
                self.dan_exam_title_x.get(row),
                self.dan_exam_title_y.get(row),
            ) {
                numbers::draw_outlined_text(
                    font,
                    frame,
                    list_exam_label(self.legacy_format, condition.kind),
                    x * gs,
                    (y - 12.0) * gs,
                    self.dan_exam_size * DAN_EXAM_POINT_TO_PX * gs,
                    // CActSelect段位リスト.cs:68 ttkExams: TitleTextureKey(…, pfExamFont, White, SaddleBrown).
                    // forecolor (White) is the glyph fill and backcolor (SaddleBrown) the edge (CPrivateFont.cs:251).
                    (opacity << 24) | 0x00FF_FFFF,
                    (opacity << 24) | 0x008B_4513,
                    1.0 * gs,
                );
            }
            let extended = individual && song_count > 3;
            let (value_x, value_y) = if extended {
                (&self.dan_exam_x_ex, &self.dan_exam_y_ex)
            } else {
                (&self.dan_exam_x, &self.dan_exam_y)
            };
            let (Some(&x), Some(&y)) = (value_x.get(row), value_y.get(row)) else {
                continue;
            };
            let interval = if extended {
                (
                    self.dan_exam_interval.0 / 2.0,
                    self.dan_exam_interval.1 / 2.0,
                )
            } else {
                self.dan_exam_interval
            };
            let mut draw_value = |segment: usize, value: &tja_core::DanExam| {
                if let Some(sheet) = self.dan_exam_number.as_ref() {
                    draw_dan_sheet_value(
                        sheet,
                        frame,
                        value.red_value,
                        (
                            x + interval.0 * segment as f32,
                            y + interval.1 * segment as f32,
                        ),
                        self.dan_exam_number_interval,
                        self.dan_exam_number_text_width,
                        Some(value.less),
                        false,
                        tint,
                        gs,
                    );
                }
            };
            if individual {
                for (segment, song) in dan_songs.iter().take(6).enumerate() {
                    if let Some(value) = song.exams.iter().find(|exam| exam.slot == slot) {
                        draw_value(segment, value);
                    }
                }
            } else if let Some(value) = dan_songs[0].exams.iter().find(|exam| exam.slot == slot) {
                draw_value(0, value);
            }
        }
    }

    pub(crate) fn draw_tower_select(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
    ) {
        let script_error = if let Some(script) = self.tower_script.as_mut() {
            let elapsed = self
                .tower_script_last_ms
                .replace(now_ms)
                .map_or(0.0, |last| {
                    ((now_ms - last).clamp(0.0, 100.0) / 1000.0) as f32
                });
            let result = script
                .update_into(elapsed, &mut self.tower_script_commands)
                .and_then(|_| {
                    script.draw_commands(
                        frame,
                        &self.tower_script_commands,
                        gs,
                        &mut self.tower_script_cache,
                    )
                })
                .and_then(|_| script.draw_into(&mut self.tower_script_commands))
                .and_then(|_| {
                    script.draw_commands(
                        frame,
                        &self.tower_script_commands,
                        gs,
                        &mut self.tower_script_cache,
                    )
                });
            result.err()
        } else {
            None
        };
        if let Some(error) = script_error {
            eprintln!("tja-skin tower select Lua draw: {error}");
            self.tower_script = None;
        }
        if self.tower_script.is_none() {
            let background = self.tower_background.as_ref().unwrap_or(&self.background);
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
        let Some(tower) = &self.tower_art else {
            return;
        };
        let count = self
            .tower_bar_count
            .min(self.tower_bar_x.len())
            .min(self.tower_bar_y.len());
        for slot in 0..count {
            let index = cursor as isize + slot as isize - (count as isize / 2);
            let Some(song) = usize::try_from(index)
                .ok()
                .and_then(|index| songs.get(index))
            else {
                continue;
            };
            let x = self.tower_bar_x[slot];
            let y = self.tower_bar_y[slot];
            tower.blit(
                frame,
                0,
                0,
                tower.width,
                tower.height,
                (x - tower.width as f32 * 0.5) * gs,
                (y - tower.height as f32 * 0.5) * gs,
                tower.width as f32 * gs,
                tower.height as f32 * gs,
            );
            if let Some(font) = self.title_font.as_mut() {
                let title_size = fit_font_size(
                    font,
                    &song.title,
                    self.tower_title_size * gs,
                    self.tower_title_max_width * gs,
                );
                numbers::draw_outlined_text(
                    font,
                    frame,
                    &song.title,
                    (x + self.tower_title_offset.0) * gs,
                    (y + self.tower_title_offset.1) * gs - font.line_height(title_size) / 2.0,
                    title_size,
                    0xFF101010,
                    0xFFFFFFFF,
                    1.0 * gs,
                );
                if !song.subtitle.is_empty() {
                    let subtitle_size = fit_font_size(
                        font,
                        &song.subtitle,
                        self.tower_subtitle_size * gs,
                        self.tower_subtitle_max_width * gs,
                    );
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &song.subtitle,
                        (x + self.tower_subtitle_offset.0) * gs,
                        (y + self.tower_subtitle_offset.1) * gs
                            - font.line_height(subtitle_size) / 2.0,
                        subtitle_size,
                        0xFF101010,
                        0xFFFFFFFF,
                        1.0 * gs,
                    );
                }
            }
        }
    }

    /// Save-file best score for the selected song, shown on the High_Score
    /// plate. `(course tier, score)`; `None` leaves the plate hidden.
    pub fn set_selected_high_score(&mut self, high_score: Option<(usize, i32)>) {
        self.selected_high_score = high_score;
    }

    /// Save-file rank/crown counters and medals for the profile panels.
    pub fn set_hud_stats(&mut self, stats: SelectionHudStats) {
        self.selection_hud.set_stats(stats);
    }

    /// v0.5's fixed board counts Oni/Ura together. Current skins change
    /// score pads with the difficulty cursor (Normal while selecting songs).
    pub fn hud_table_index(&self, selected_course: Option<usize>) -> usize {
        score_pad_index(self.legacy_crown_sheet, selected_course)
    }
}
