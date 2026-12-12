use super::*;

impl SelectSkin {
    /// OpenTaiko's separate DaniSelect and TowerSelect stage layouts.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_special_stage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        mode: SpecialSelectMode,
        now_ms: f64,
        challenge_choice: Option<usize>,
        dan_songs: &[tja_core::DanSong],
        dan_meta: &[DanBarMeta],
    ) {
        match mode {
            SpecialSelectMode::Dan => self.draw_dan_select(
                frame,
                gs,
                songs,
                cursor,
                now_ms,
                challenge_choice,
                dan_songs,
                dan_meta,
            ),
            SpecialSelectMode::Tower => self.draw_tower_select(frame, gs, songs, cursor, now_ms),
        }
    }

    /// The current skin's animated Dan stage: the board menu or the bar list, its nameplate, and
    /// the confirm scroll on top. Returns false when the skin has no modern dan_select module.
    #[allow(clippy::too_many_arguments)]
    /// Select the dan course folder whose `Dan_Plate.png` the list draws (CActSelect段位リスト.cs:714-727
    /// loads it from the chart's own folder). Reloads only when the folder changes.
    pub fn set_dan_course_dir(&mut self, dir: Option<&std::path::Path>) {
        if self.dan_course_dir.as_deref() == dir {
            return;
        }
        self.dan_course_dir = dir.map(std::path::Path::to_path_buf);
        self.dan_course_plate =
            dir.and_then(|dir| texture::from_file(&dir.join("Dan_Plate.png")).ok());
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_dan_stage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        dan_songs: &[tja_core::DanSong],
        prev_dan_songs: &[tja_core::DanSong],
        meta: &[crate::dan_select::DanBarMeta],
        best: Option<&crate::dan_result::DanBest>,
        anim: crate::dan_select::DanStageAnim,
        confirm: Option<crate::dan_select::DanConfirmView>,
    ) -> bool {
        let view = crate::dan_select::DanView {
            bars: songs,
            meta,
            cursor,
            songs: dan_songs,
            prev_songs: prev_dan_songs,
            best,
        };
        self.draw_modern_dan(frame, gs, view, anim, confirm)
    }

    /// Time until the boards' flight out finishes (`standard_dan.enter` may follow it).
    pub fn dan_menu_out_done_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_MENU_OUT_DONE_MS, |modern| {
                modern.menu_out_done_ms()
            })
    }

    /// `List.content_slide_s`, the longest dan-list scroll animation.
    pub fn dan_list_slide_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_LIST_SLIDE_MS, |modern| {
                modern.list_slide_ms()
            })
    }

    /// `confirm.open_s`.
    pub fn dan_confirm_open_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_CONFIRM_OPEN_MS, |modern| {
                modern.confirm_open_ms()
            })
    }

    /// `confirm.close_s`.
    pub fn dan_confirm_close_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_CONFIRM_CLOSE_MS, |modern| {
                modern.confirm_close_ms()
            })
    }

    /// Script.lua's boards take their choice once their flight in has landed.
    pub fn dan_menu_landed_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_MENU_LANDED_MS, |modern| {
                modern.menu_landed_ms()
            })
    }

    /// The list's bar stagger, after which it takes input (`standard_dan.lua` `song_select_setup`).
    pub fn dan_list_setup_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_LIST_SETUP_MS, |modern| {
                modern.list_setup_ms()
            })
    }

    pub fn has_dan_board_menu(&self) -> bool {
        self.modern_dan_skin()
            .is_some_and(DanSelectSkin::has_board_menu)
    }

    /// The v0.5.3 stage starts handling input after its visible 6000 ms intro.
    pub fn legacy_dan_intro_ready(&self, now_ms: f64) -> bool {
        !self.legacy_format
            || self.dan_plate.is_none()
            || self
                .dan_intro_epoch_ms
                .is_some_and(|start| now_ms - start >= DAN_INTRO_END_MS)
    }

    /// `List.bar_stagger_s` (ms), for the dan list's per-bar tick sound.
    pub fn dan_bar_stagger_ms(&self) -> f64 {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_BAR_STAGGER_MS, |modern| {
                modern.bar_stagger_ms()
            })
    }

    /// The bar slots around the choice (`visible_before`, `visible_after`).
    pub fn dan_bar_range(&self) -> (isize, isize) {
        self.modern_dan_skin()
            .map_or(crate::dan_select::DEFAULT_BAR_RANGE, |modern| {
                modern.bar_range()
            })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_modern_dan(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        view: crate::dan_select::DanView<'_>,
        anim: crate::dan_select::DanStageAnim,
        confirm: Option<crate::dan_select::DanConfirmView>,
    ) -> bool {
        let Some(modern) = self.modern_dan.get_or_init(|| {
            self.modern_dan_root
                .as_deref()
                .and_then(DanSelectSkin::load)
        }) else {
            return false;
        };
        modern.draw(
            frame,
            gs,
            self.resolution,
            view,
            anim,
            self.title_font.as_mut(),
        );
        let (x, y) = modern.player_position();
        if let Some(nameplate) = self.nameplate_skin.as_mut() {
            nameplate.draw(frame, gs, x, y, self.title_font.as_mut());
        }
        if let Some(confirm) = confirm {
            modern.draw_confirm(
                frame,
                gs,
                self.resolution,
                confirm,
                self.title_font.as_mut(),
            );
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    /// Bounds of the authored choices in stage fractions, in their input order.
    pub fn dan_challenge_buttons(&self) -> Option<Vec<f32>> {
        if let Some(modern) = self.modern_dan_skin() {
            return Some(modern.confirm_buttons(self.resolution));
        }
        let [Some(_), Some(_), Some(highlight)] = &self.dan_challenge else {
            return None;
        };
        let mut buttons = [0.0; 12];
        for (choice, button) in buttons.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let slot = 2 - choice;
            let (sx, sy, width, height) = self.dan_challenge_rects[slot];
            let (&x, &y) = (
                self.dan_challenge_x.get(slot)?,
                self.dan_challenge_y.get(slot)?,
            );
            let (sx, sy, width, height) =
                (sx as usize, sy as usize, width as usize, height as usize);
            let mut edges = (width, height, 0, 0);
            for py in sy..(sy + height).min(highlight.height) {
                for px in sx..(sx + width).min(highlight.width) {
                    if highlight.pixels[py * highlight.width + px] >> 24 != 0 {
                        edges.0 = edges.0.min(px - sx);
                        edges.1 = edges.1.min(py - sy);
                        edges.2 = edges.2.max(px - sx + 1);
                        edges.3 = edges.3.max(py - sy + 1);
                    }
                }
            }
            if edges.0 >= edges.2 || edges.1 >= edges.3 {
                return None;
            }
            button.copy_from_slice(&[
                (x + edges.0 as f32) / self.resolution.0,
                (y + edges.1 as f32) / self.resolution.1,
                (x + edges.2 as f32) / self.resolution.0,
                (y + edges.3 as f32) / self.resolution.1,
            ]);
        }
        Some(buttons.into())
    }

    pub(crate) fn modern_dan_skin(&self) -> Option<&DanSelectSkin> {
        self.modern_dan
            .get_or_init(|| {
                self.modern_dan_root
                    .as_deref()
                    .and_then(DanSelectSkin::load)
            })
            .as_ref()
    }

    pub fn dan_challenge_accepts_choice(&self, choice: usize) -> bool {
        choice
            < if self.modern_dan_skin().is_some() {
                4
            } else {
                3
            }
    }

    /// The v0.5.3 dan stage timeline (CStage段位選択.On進行描画), legacy format only. `elapsed_ms` counts
    /// from the stage's start; the list appears at 5000 ms, the doors open from 3834 ms, and Donchan
    /// slides in from 6000 ms. Coordinates are the reference's 720p base, scaled by `gs`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_legacy_dan_stage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        dan_songs: &[tja_core::DanSong],
        meta: &[DanBarMeta],
        now_ms: f64,
    ) {
        let epoch = *self.dan_intro_epoch_ms.get_or_insert(now_ms);
        let elapsed = (now_ms - epoch).max(0.0);
        let stamp = elapsed.min(DAN_INTRO_END_MS);
        if stamp >= DAN_INTRO_LIST_MS {
            self.draw_legacy_dan_list(frame, gs, songs, cursor, dan_songs, meta, stamp, elapsed);
        }
        if elapsed < DAN_INTRO_END_MS {
            self.draw_legacy_dan_intro(frame, gs, stamp);
        } else {
            self.draw_legacy_dan_characters(frame, gs, elapsed - DAN_INTRO_END_MS, elapsed);
        }
    }

    /// CStage段位選択.cs:93-127: the doors open from 3834 ms, and four letters fade in and grow back
    /// to size on the way (appear at 1645, 2188, 2646, 3152 ms; centred at the given points).
    pub(crate) fn draw_legacy_dan_intro(&self, frame: &mut Frame, gs: f32, stamp: f64) {
        if let Some(doors) = self.dan_intro_doors.as_ref() {
            let half = (doors.width / 2).max(1);
            let open = (stamp - DAN_INTRO_DOORS_OPEN_MS).max(0.0) as f32;
            let (left, right) = (-open, half as f32 + open);
            let height = doors.height as f32;
            doors.blit_tinted_with_opacity(
                frame,
                0,
                0,
                half,
                doors.height,
                left * gs,
                0.0,
                half as f32 * gs,
                height * gs,
                1.0,
                0xFFFF_FFFF,
            );
            doors.blit_tinted_with_opacity(
                frame,
                half,
                0,
                half,
                doors.height,
                right * gs,
                0.0,
                half as f32 * gs,
                height * gs,
                1.0,
                0xFFFF_FFFF,
            );
        }
        if stamp <= DAN_INTRO_DOORS_OPEN_MS {
            if let Some(text) = self.dan_intro_text.as_ref() {
                let quarter = (text.width / 4).max(1);
                for (index, appear) in DAN_INTRO_LETTER_MS.iter().enumerate() {
                    if stamp < *appear {
                        break;
                    }
                    let opacity = (stamp - appear).min(255.0) as f32;
                    let ratio = (255.0 - opacity) / 400.0 + 1.0;
                    let (w, h) = (quarter as f32 * ratio, text.height as f32 * ratio);
                    let centre = (DAN_INTRO_LETTER_X[index % 2], DAN_INTRO_LETTER_Y[index / 2]);
                    text.blit_tinted_with_opacity(
                        frame,
                        quarter * index,
                        0,
                        quarter,
                        text.height,
                        (centre.0 - w / 2.0) * gs,
                        (centre.1 - h / 2.0) * gs,
                        w * gs,
                        h * gs,
                        opacity / 255.0,
                        0xFFFF_FFFF,
                    );
                }
            }
        }
    }

    /// CActSelect段位リスト.cs:153-410: the upper plates, the centre bar, the bar sides (cell = the
    /// course's tick, the right side mirrored), the course plate and the song information. Starts at
    /// 5000 ms; the plates of the neighbouring courses appear 33 ms apart.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_legacy_dan_list(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        dan_songs: &[tja_core::DanSong],
        meta: &[DanBarMeta],
        stamp: f64,
        elapsed: f64,
    ) {
        if let Some(center_bar) = self.dan_center_bar.as_ref() {
            center_bar.blit(
                frame,
                0,
                0,
                center_bar.width,
                center_bar.height,
                0.0,
                0.0,
                center_bar.width as f32 * gs,
                center_bar.height as f32 * gs,
            );
        }
        let bar_meta = meta.get(cursor).copied().unwrap_or_default();
        let tint = 0xFF00_0000 | bar_meta.tint;
        if let Some(sides) = self.dan_sides.as_ref() {
            let unit = (sides.width / 6).max(1);
            let tick = bar_meta.tick.clamp(0, 5) as usize;
            let (w, h) = (unit as f32 * gs, sides.height as f32 * gs);
            sides.blit_tinted_with_opacity(
                frame,
                unit * tick,
                0,
                unit,
                sides.height,
                243.0 * gs,
                143.0 * gs,
                w,
                h,
                1.0,
                tint,
            );
            sides.blit_rotated_with_opacity_and_tint_flip(
                frame,
                unit * tick,
                0,
                unit,
                sides.height,
                (1199.0 + unit as f32 / 2.0) * gs,
                (143.0 + sides.height as f32 / 2.0) * gs,
                w,
                h,
                0.0,
                1.0,
                Some(tint),
                true,
            );
        }
        if let Some(course_plate) = self
            .dan_course_plate
            .as_ref()
            .filter(|_| self.legacy_format)
        {
            let (x, y) = self.dan_detail_plate_position;
            course_plate.blit(
                frame,
                0,
                0,
                course_plate.width,
                course_plate.height,
                (x - course_plate.width as f32 * 0.5) * gs,
                (y - course_plate.height as f32 * 0.5) * gs,
                course_plate.width as f32 * gs,
                course_plate.height as f32 * gs,
            );
        }
        self.draw_dan_song_details(frame, gs, dan_songs, elapsed);
        // The upper plates come last: CActSelect段位リスト.cs:121 draws the centre bar and the
        // exam rows in tDrawDanSelectedLevel, and the plate loop (:160-222) runs after it.
        if let Some(plate) = self.dan_plate.as_ref() {
            let tick_width = (plate.width / 7).max(1);
            let tick_height = plate.height;
            for index in -13i32..=13 {
                if stamp < DAN_INTRO_LIST_MS + f64::from(index + 13) * 33.0 {
                    break;
                }
                let current = cursor as i32 + index;
                if current < 0 {
                    continue;
                }
                let Some(bar) = songs.get(current as usize) else {
                    break;
                };
                let bar_meta = meta.get(current as usize).copied().unwrap_or_default();
                let tick = bar_meta.tick.clamp(0, 5) as usize;
                let tint = 0xFF00_0000 | bar_meta.tint;
                let x = 640.0 + index as f32 * (tick_width as f32 - 4.0);
                let y = if index == 0 { 25.0 } else { 10.0 };
                // CActSelect段位リスト.cs:185 `t2D拡大率中央基準描画(xPos, yPos, rect)`. The reference puts the cell's
                // centre on xPos and its top edge on yPos (measured on the reference's top card).
                plate.blit_tinted_with_opacity(
                    frame,
                    tick * tick_width,
                    0,
                    tick_width,
                    tick_height,
                    (x - tick_width as f32 / 2.0) * gs,
                    y * gs,
                    tick_width as f32 * gs,
                    tick_height as f32 * gs,
                    1.0,
                    tint,
                );
                // The course's two-character grade title, set vertically (ResolveTitleTextureTate).
                if let Some(font) = self.title_font.as_mut() {
                    let title: Vec<char> = bar.title.chars().take(2).collect();
                    let size = self.dan_title_size;
                    // The title's top edge sits at yPos + 36 (`DaniSelect_Plate_Title_Offset`); x is centred on xPos + 2.
                    let top = y + 36.0;
                    // CPrivateFont.cs:583 (0.5.3) advances a vertical line by the glyph's ink
                    // height + 10, not by the font size: stacking at `size` overlapped the
                    // two kanji and pushed the second one out of the plate.
                    let advance = size + 10.0;
                    for (row, ch) in title.iter().enumerate() {
                        numbers::draw_outlined_text(
                            font,
                            frame,
                            &ch.to_string(),
                            (x + 2.0) * gs,
                            (top + row as f32 * advance) * gs,
                            size * gs,
                            0xFF00_0000,
                            0x0000_0000,
                            0.0,
                        );
                    }
                }
                if index == 0 {
                    // The flash: ctDanTick counts 0..510 in 3 ms steps, its opacity |255 - n|.
                    // CActSelect段位リスト.cs:188 resets color4 to white before the flash (:204-205), so the flash is untinted.
                    let count = (elapsed / 3.0) % 511.0;
                    let flash = ((255.0 - count).abs() / 255.0) as f32;
                    plate.blit_tinted_with_opacity(
                        frame,
                        tick_width * 6,
                        0,
                        tick_width,
                        tick_height,
                        (x - tick_width as f32 / 2.0) * gs,
                        y * gs,
                        tick_width as f32 * gs,
                        tick_height as f32 * gs,
                        flash,
                        0xFFFF_FFFF,
                    );
                }
            }
        }
    }

    /// CStage段位選択.cs:186-200 and 143: once the list is up (6000 ms), the 1P nameplate, then Donchan
    /// slides in and settles at top-left (0, 336), and the PuchiChara drum sits at (100, 566). Donchan's
    /// slide is `ctDonchan_In`: 180 counts of 1.25 ms, with the sine offsets of the reference.
    pub(crate) fn draw_legacy_dan_characters(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        since_end_ms: f64,
        elapsed: f64,
    ) {
        if let Some(nameplate) = self.nameplate_skin.as_mut() {
            nameplate.draw(
                frame,
                gs,
                self.nameplate_position.0,
                self.nameplate_position.1 + 7.5,
                self.title_font.as_mut(),
            );
        }
        let counter = ((since_end_ms / 1.25).floor() as i32).clamp(0, 180);
        if counter == 90 {
            return;
        }
        let half = counter / 2;
        let x = -200.0 + (half as f32).to_radians().sin() * 200.0;
        let y = 336.0 - ((90 + half) as f32).to_radians().sin() * 150.0;
        let opacity = (counter * 2).min(255) as f32 / 255.0;
        if !self.dan_donchan_loop.is_empty() {
            // Loop frames at 45 per second from the stage's start (ctDonchan_Normal).
            let index =
                ((elapsed / (1000.0 / 45.0)).floor() as usize) % self.dan_donchan_loop.len();
            let texture = &self.dan_donchan_loop[index];
            texture.blit_tinted_with_opacity(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x * gs,
                y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
                opacity,
                0xFFFF_FFFF,
            );
        }
        if let Some(puchi) = &self.puchi {
            puchi.draw_at(frame, gs, elapsed, (100.0, 566.0));
        }
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_dan_select(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        challenge_choice: Option<usize>,
        dan_songs: &[tja_core::DanSong],
        meta: &[DanBarMeta],
    ) {
        if self.modern_dan_skin().is_some() {
            let view = crate::dan_select::DanView {
                bars: songs,
                meta: &[],
                cursor,
                songs: dan_songs,
                prev_songs: &[],
                best: None,
            };
            let confirm = challenge_choice.map(|choice| crate::dan_select::DanConfirmView {
                choice,
                elapsed_ms: f64::MAX,
                closing: false,
            });
            let _ = now_ms;
            self.draw_modern_dan(
                frame,
                gs,
                view,
                crate::dan_select::DanStageAnim::settled(),
                confirm,
            );
            return;
        }
        let script_error = if let Some(script) = self.dan_script.as_mut() {
            let elapsed = self.dan_script_last_ms.replace(now_ms).map_or(0.0, |last| {
                ((now_ms - last).clamp(0.0, 100.0) / 1000.0) as f32
            });
            script
                .update_into(elapsed, &mut self.dan_script_commands)
                .and_then(|_| {
                    script.draw_commands(
                        frame,
                        &self.dan_script_commands,
                        gs,
                        &mut self.dan_script_cache,
                    )
                })
                .and_then(|_| {
                    script.draw_into(&mut self.dan_script_commands)?;
                    script.draw_commands(
                        frame,
                        &self.dan_script_commands,
                        gs,
                        &mut self.dan_script_cache,
                    )
                })
                .err()
        } else {
            None
        };
        if let Some(error) = script_error {
            eprintln!("tja-skin dan select Lua draw: {error}");
            self.dan_script = None;
        }
        if self.dan_script.is_none() {
            if let Some(background) = &self.dan_background {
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
            } else {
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
        }
        if songs.is_empty() {
            let (width, height) = self.resolution;
            self.draw_list_text(
                frame,
                gs,
                "段位譜面がありません",
                width * 0.5,
                height * 0.5,
                26.0,
                width * 0.75,
            );
            return;
        }
        if self.dan_plate.is_none() {
            let (width, height) = (self.resolution.0 as u32, self.resolution.1 as u32);
            let rect =
                self.list_rect
                    .unwrap_or((width / 25, height / 5, width / 2, height * 2 / 3));
            self.draw_list(frame, gs, songs, cursor, rect, dan_songs, now_ms);
            return;
        }
        if self.legacy_format {
            self.draw_legacy_dan_stage(frame, gs, songs, cursor, dan_songs, meta, now_ms);
            self.draw_dan_challenge_choice(frame, gs, challenge_choice);
            return;
        }

        if let Some(center_bar) = &self.dan_center_bar {
            center_bar.blit(
                frame,
                0,
                0,
                center_bar.width,
                center_bar.height,
                0.0,
                0.0,
                center_bar.width as f32 * gs,
                center_bar.height as f32 * gs,
            );
        }
        let song = &songs[cursor.min(songs.len() - 1)];
        let grade = song.level.clamp(0, 5) as usize;
        if let Some(sides) = &self.dan_sides {
            let cell_width = (sides.width / 6).max(1);
            for side in 0..2 {
                if let (Some(&x), Some(&y)) =
                    (self.dan_sides_x.get(side), self.dan_sides_y.get(side))
                {
                    sides.blit(
                        frame,
                        grade * cell_width,
                        0,
                        cell_width,
                        sides.height,
                        x * gs,
                        y * gs,
                        cell_width as f32 * gs,
                        sides.height as f32 * gs,
                    );
                }
            }
        }
        // Dan_Plate.png and the frame/title split are the v0.5.3 list (legacy format only); the 0.7
        // path keeps the frame and title, as OpenTaiko 0.7.0.7's dan_select module draws them.
        if let Some(course_plate) = self
            .dan_course_plate
            .as_ref()
            .filter(|_| self.legacy_format)
        {
            // CActSelect段位リスト.cs:280-282: the course's own plate, centred; no frame, no title.
            let (x, y) = self.dan_detail_plate_position;
            course_plate.blit(
                frame,
                0,
                0,
                course_plate.width,
                course_plate.height,
                (x - course_plate.width as f32 * 0.5) * gs,
                (y - course_plate.height as f32 * 0.5) * gs,
                course_plate.width as f32 * gs,
                course_plate.height as f32 * gs,
            );
        } else if let Some(plates) = &self.dan_plates {
            let cell_width = (plates.width / 6).max(1);
            let (x, y) = self.dan_detail_plate_position;
            plates.blit(
                frame,
                grade * cell_width,
                0,
                cell_width,
                plates.height,
                (x - cell_width as f32 * 0.5) * gs,
                (y - plates.height as f32 * 0.5) * gs,
                cell_width as f32 * gs,
                plates.height as f32 * gs,
            );
        }
        if let (Some(font), None) = (
            self.title_font.as_mut(),
            self.dan_course_plate
                .as_ref()
                .filter(|_| self.legacy_format),
        ) {
            let plate_pos = self.dan_detail_plate_position;
            numbers::draw_outlined_text(
                font,
                frame,
                &song.title,
                (plate_pos.0 + self.dan_selected_title_offset.0) * gs,
                (plate_pos.1 + self.dan_selected_title_offset.1) * gs,
                self.dan_plate_title_size * gs,
                0xFFFFFFFF,
                0xFF302010,
                1.5 * gs,
            );
        }
        self.draw_dan_song_details(frame, gs, dan_songs, now_ms);
        let center = self.dan_plate_position;
        if let Some(plate) = &self.dan_plate {
            let cell_width = (plate.width / 7).max(1);
            for offset in -13i32..=13 {
                let index = cursor as i32 + offset;
                if !(0..songs.len() as i32).contains(&index) {
                    continue;
                }
                let bar = &songs[index as usize];
                let x = center.0
                    + self.dan_plate_move.0 * offset as f32
                    + if offset == 0 {
                        self.dan_center_move.0
                    } else {
                        0.0
                    };
                let y = center.1
                    + self.dan_plate_move.1 * offset as f32
                    + if offset == 0 {
                        self.dan_center_move.1
                    } else {
                        0.0
                    };
                let cell = bar.level.clamp(0, 6) as usize;
                plate.blit(
                    frame,
                    cell * cell_width,
                    0,
                    cell_width,
                    plate.height,
                    x * gs,
                    y * gs,
                    cell_width as f32 * gs,
                    plate.height as f32 * gs,
                );
                if let Some(font) = self.title_font.as_mut() {
                    let size = self.dan_title_size * gs;
                    let width = font.measure_text(&bar.title, size);
                    let available = self.dan_plate_move.0.abs().max(cell_width as f32) * gs;
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &bar.title,
                        (x + cell_width as f32 * 0.5 + self.dan_plate_title_offset.0) * gs,
                        (y + self.dan_plate_title_offset.1) * gs,
                        size * (available / width.max(1.0)).min(1.0),
                        0xFFFFFFFF,
                        0xFF302010,
                        1.0 * gs,
                    );
                }
            }
        }
        self.draw_dan_challenge_choice(frame, gs, challenge_choice);
    }
}
