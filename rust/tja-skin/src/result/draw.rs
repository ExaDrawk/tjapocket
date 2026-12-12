use super::*;

impl ResultSkin {
    /// Draw the whole result screen into `frame` (already scaled to buffer).
    /// `gs` = global skin-space → buffer scale.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        title: &str,
        course_index: i32,
        course_level: i32,
        elapsed_ms: f64,
        auto_play: bool,
        tower_type: Option<&str>,
        tower_current_floor: i64,
        tower_total_floors: i64,
    ) {
        frame.set_gpu_linear_scaled(true);
        if course_index == 5 {
            self.draw_dan_result(frame, gs, result, title, elapsed_ms, auto_play);
            return;
        }
        if course_index == 6 {
            self.draw_tower_result(
                frame,
                gs,
                result,
                elapsed_ms,
                tower_type,
                tower_current_floor,
                tower_total_floors,
            );
            return;
        }
        let timeline = ResultTimeline::new(elapsed_ms, result.gauge);
        // OpenTaiko starts its looping panel counters when the result stage is
        // activated, so their phase follows the result clock rather than the
        // session/skin load clock.
        let effect_elapsed_ms = result_effect_elapsed_ms(elapsed_ms);
        let p = 0usize; // 1P

        // background + panel + header
        let scripted_background = self.draw_script_background(frame, gs, result, elapsed_ms);
        if !scripted_background {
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
            let result_background = if result.cleared {
                self.background_clear_layer
                    .as_ref()
                    .or(self.background_layer.as_ref())
            } else {
                self.background_layer.as_ref()
            };
            if let Some(background) = result_background {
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
            if result.cleared {
                if let Some(shine) = &self.shine {
                    let shine_time = effect_elapsed_ms.rem_euclid(1000.0);
                    let quadrant = shine_time.rem_euclid(500.0);
                    // CSkin.cs Result_Shine_* (720p space). The bundled
                    // SimpleStyle ships no shine keys, so the 1080p fallbacks
                    // keep its layout; skins like Nijiiro restate the 720p
                    // defaults, and a zero size hides that shine like the
                    // original's zero-width blit.
                    let shine_x = self.shine_list(
                        "Result_Shine_1P_X",
                        [1327.0, 1882.0, 1087.0, 1335.0, 1737.0, 1710.0],
                    );
                    let shine_y = self.shine_list(
                        "Result_Shine_1P_Y",
                        [975.0, 607.0, 967.0, 630.0, 303.0, 877.0],
                    );
                    let shine_sizes =
                        self.shine_list("Result_Shine_Size", [0.44, 0.60, 0.40, 0.15, 0.35, 0.60]);
                    for i in 0..shine_x.len().min(shine_y.len()).min(shine_sizes.len()) {
                        if shine_sizes[i] <= 0.0 {
                            continue;
                        }
                        let active =
                            (i < 2 && shine_time < 500.0) || (i >= 2 && shine_time >= 500.0);
                        if !active {
                            continue;
                        }
                        let opacity: f32 = if (100.0..=400.0).contains(&quadrant) {
                            1.0
                        } else {
                            (quadrant.min(500.0 - quadrant) / 100.0).clamp(0.0, 1.0) as f32
                        };
                        let size = shine_sizes[i];
                        let width = shine.width as f32 * size * gs;
                        let height = shine.height as f32 * size * gs;
                        shine.blit_with_opacity(
                            frame,
                            0,
                            0,
                            shine.width,
                            shine.height,
                            (shine_x[i] * gs) - width / 2.0,
                            (shine_y[i] * gs) - height / 2.0,
                            width,
                            height,
                            opacity,
                        );
                    }
                }
            }
        }
        self.panel.blit(
            frame,
            0,
            0,
            self.panel.width,
            self.panel.height,
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
        );
        if let Some(header) = &self.header {
            header.blit(
                frame,
                0,
                0,
                header.width,
                header.height,
                0.0,
                0.0,
                header.width as f32 * gs,
                header.height as f32 * gs,
            );
        }

        if let Some(font) = self.title_font.as_mut() {
            self.song_title.draw(font, frame, title, gs);
        }

        // difficulty bar (CStage結果.cs:339: Result_Diff_Bar at (18, 101), the
        // course's 54px row of a 185-wide sheet)
        if let Some(bar) = &self.difficulty_bar {
            // The skin keys are Result_DifficultyBar_X / _Y (one value per
            // player); the C# default is (18, 101).
            let axis = |suffix: &str, fallback: f32| -> f32 {
                let Some(value) = self.values.get(&format!("Result_DifficultyBar_{suffix}")) else {
                    return fallback;
                };
                value
                    .split(',')
                    .nth(p)
                    .or_else(|| value.split(',').next())
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(fallback)
            };
            let (bx, by) = (axis("X", 18.0), axis("Y", 101.0));
            let dims: Vec<f32> = self
                .values
                .get("Result_DifficultyBar_Size")
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse::<f32>().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default();
            let source_w = dims.first().copied().unwrap_or(185.0).max(0.0);
            let source_h_f = dims.get(1).copied().unwrap_or(54.0).max(0.0);
            let dw = source_w * gs;
            let dh = source_h_f * gs;
            let source_y = (course_index.clamp(0, 4) as f32 * source_h_f).round() as usize;
            let source_h = (source_h_f.round() as usize).min(bar.height.saturating_sub(source_y));
            if source_h > 0 && source_w > 0.0 {
                bar.blit(
                    frame,
                    0,
                    source_y,
                    (source_w as usize).min(bar.width),
                    source_h,
                    bx * gs,
                    by * gs,
                    dw,
                    dh,
                );
            }
        }

        // CActResultParameterPanel draws the frame first, then HGaugeMethods
        // supplies base/fill layers after its 2000ms gauge-animation gate.
        let (gx, gy) = self.pos("Result_Gauge", p);
        let (base_x, base_y) = (self.gauge_base_x(p), self.gauge_base_y(p));
        let (rx, ry, rw, rh) = self.gauge_fill_rect;
        let percent = timeline.gauge_percent();
        if let Some(border) = &self.gauge_frame {
            border.blit(
                frame,
                0,
                0,
                border.width,
                border.height,
                base_x * gs,
                base_y * gs,
                border.width as f32 * gs,
                border.height as f32 * gs,
            );
        }
        let norma = clear_gauge_threshold(course_index, course_level) as f32;
        let clear_start = if self.gauge_type != tja_core::GaugeType::Normal {
            rw as usize
        } else {
            (rw as f32 * ((norma - 2.0).max(0.0) / 100.0))
                .round()
                .clamp(0.0, rw as f32) as usize
        };
        let fill_w = ((percent / 2.0).floor() * (rw as f32 / 50.0))
            .round()
            .clamp(0.0, rw as f32) as usize;

        if let Some(base) = &self.gauge_base {
            base.blit(
                frame,
                rx as usize,
                ry as usize,
                rw as usize,
                rh as usize,
                base_x * gs,
                base_y * gs,
                rw as f32 * gs,
                rh as f32 * gs,
            );
        }
        if result.cleared {
            if let Some(base) = &self.gauge_clear_base {
                if clear_start < rw as usize {
                    let width = rw as usize - clear_start;
                    base.blit(
                        frame,
                        rx as usize + clear_start,
                        ry as usize,
                        width,
                        rh as usize,
                        (base_x + clear_start as f32) * gs,
                        base_y * gs,
                        width as f32 * gs,
                        rh as f32 * gs,
                    );
                }
            }
        }

        let normal_width = if result.cleared {
            fill_w.min(clear_start)
        } else {
            fill_w
        };
        if normal_width > 0 {
            self.gauge_fill.blit(
                frame,
                rx as usize,
                ry as usize,
                normal_width,
                rh as usize,
                gx * gs,
                gy * gs,
                normal_width as f32 * gs,
                rh as f32 * gs,
            );
        }
        if result.cleared && fill_w > clear_start {
            let clear_texture = self.gauge_clear.as_ref().unwrap_or(&self.gauge_fill);
            let width = fill_w - clear_start;
            clear_texture.blit(
                frame,
                rx as usize + clear_start,
                ry as usize,
                width,
                rh as usize,
                (gx + clear_start as f32) * gs,
                gy * gs,
                width as f32 * gs,
                rh as f32 * gs,
            );
        }

        // A full normal gauge switches to the animated Rainbow sheet.
        if self.gauge_type == tja_core::GaugeType::Normal
            && percent >= 100.0
            && !self.rainbow.is_empty()
        {
            let index = ((elapsed_ms.max(0.0) / 33.0).floor() as usize) % self.rainbow.len();
            let (rainbow_x, rainbow_y) = self.pos("Result_Gauge_Rainbow", p);
            let texture = &self.rainbow[index];
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                rainbow_x * gs,
                rainbow_y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        }

        if self.gauge_type == tja_core::GaugeType::Extreme {
            if let Some(texture) = &self.gauge_killzone {
                let width = (rw as f32 * norma / 100.
                    * (result.perfect.max(0) as f32 / result.total_notes.max(1) as f32).min(1.))
                    as usize;
                let width = width.min(texture.width.saturating_sub(rx as usize));
                let height = (rh as usize).min(texture.height.saturating_sub(ry as usize));
                if width > 0 && height > 0 {
                    texture.blit(
                        frame,
                        rx as usize,
                        ry as usize,
                        width,
                        height,
                        gx * gs,
                        gy * gs,
                        width as f32 * gs,
                        height as f32 * gs,
                    );
                }
            }
        }

        // Clear text, soul flame and soul mark use the dedicated result
        // positions from ResultConfig.ini. OpenTaiko center-anchors the soul
        // sprites while the clear text is top-left anchored.
        // CActResultParameterPanel.cs:404-409 draws the gauge word while the
        // gauge is not full (counter != 50): the left cell below gauge 80
        // (counter < 40), the right cell at or above it. A failed run keeps the
        // left cell, so it is drawn in both states, not only on a clear.
        if percent < 100.0 {
            let (tx, ty) = self.pos("Result_Gauge_ClearText", p);
            let rect = if percent < 80.0 {
                self.rect("Result_Gauge_ClearText_Rect", (0, 35, 42, 20))
            } else {
                self.rect("Result_Gauge_ClearText_Clear_Rect", (42, 35, 42, 20))
            };
            blit_rect_scaled(&self.gauge_fill, frame, rect, tx * gs, ty * gs, gs);
        }
        if result.cleared {
            if percent >= 100.0 {
                if let Some(texture) = &self.soul_fire {
                    let cell_w = (texture.width / 8).max(1);
                    let fire_frame =
                        result_soul_frame(self.format, elapsed_ms, timeline.gauge_steps);
                    let (fx, fy) = self.pos("Result_Soul_Fire", p);
                    texture.blit(
                        frame,
                        fire_frame * cell_w,
                        0,
                        cell_w,
                        texture.height,
                        (fx - cell_w as f32 / 2.0) * gs,
                        (fy - texture.height as f32 / 2.0) * gs,
                        cell_w as f32 * gs,
                        texture.height as f32 * gs,
                    );
                }
            }
            if let Some(texture) = &self.soul_text {
                let (sx, sy) = self.pos("Result_Soul_Text", p);
                let legacy = self.format == crate::config::SkinFormat::OpenTaiko05;
                let (source_x, source_y, cell_w, cell_h) = if legacy {
                    let column = legacy_soul_column(
                        percent,
                        result_soul_frame(self.format, elapsed_ms, timeline.gauge_steps),
                    );
                    (
                        column * (texture.width / 3),
                        0,
                        texture.width / 3,
                        texture.height,
                    )
                } else {
                    let cell_h = (texture.height / 2).max(1);
                    (
                        0,
                        soul_text_row(result.gauge, norma) * cell_h,
                        texture.width,
                        cell_h,
                    )
                };
                texture.blit(
                    frame,
                    source_x,
                    source_y,
                    cell_w,
                    cell_h,
                    (sx - cell_w as f32 / 2.0) * gs,
                    (sy - cell_h as f32 / 2.0) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs,
                );
            }
        }

        // score digits (Result_Score_Number: 10 columns). OpenTaiko uses the
        // configured y as the top edge of each cell.
        let score_interval = self.interval("Result_Score_Number_Interval");
        let score_cell = self.score_number.width as f32 / 10.0;
        let score_h = self.score_number.height as f32;
        if let Some(scale) = timeline.score_scale() {
            self.draw_number_right(
                frame,
                &self.score_number,
                result.score,
                10,
                self.pos("Result_Score", p).0 * gs,
                self.pos("Result_Score", p).1 * gs,
                score_interval * gs,
                score_cell * gs,
                score_h * gs,
                0,
                scale,
            );
        }

        // judgement counts (Result_Number: 11 columns x 2 rows, small row 0)
        let num_cell_w = self.number.width as f32 / 11.0;
        let num_cell_h = self.number.height as f32 / 2.0;
        let count_interval = self.interval("Result_Number_Interval");
        let rows: [(&str, i64); 5] = [
            ("Result_Perfect", result.perfect),
            ("Result_Good", result.good),
            ("Result_Miss", result.bad),
            ("Result_Roll", result.roll_hits),
            ("Result_MaxCombo", result.max_combo),
        ];
        for (index, (key, value)) in rows.into_iter().enumerate() {
            let Some(scale) = timeline.count_scale(index) else {
                continue;
            };
            let (cx, cy) = self.pos(key, p);
            self.draw_count_digits(
                frame,
                value,
                cx * gs,
                cy * gs,
                count_interval * gs,
                num_cell_w * gs,
                num_cell_h * gs,
                scale,
            );
        }

        let nameplate_position = self.pos("Result_NamePlate", p);
        let nameplate_width = self
            .nameplate
            .as_ref()
            .and_then(NameplateSkin::base_width)
            .unwrap_or(220.0);
        if let Some(character) = &mut self.result_character {
            character.draw(
                frame,
                gs,
                elapsed_ms,
                timeline.mountain_start_ms(),
                result.cleared,
                nameplate_position,
                nameplate_width,
            );
        }
        if let Some(puchi) = &self.puchi {
            puchi.draw_menu(
                frame,
                gs,
                elapsed_ms,
                (
                    nameplate_position.0 + nameplate_width / 2.0,
                    nameplate_position.1,
                ),
            );
        }
        // CActResultParameterPanel mountain block (reference L796-960): once
        // the gauge mountain appears, cleared runs add the cherry-blossom
        // fan, its rotating petals and the panel sparkles; the mood bubble
        // shows for every run regardless of the clear state.
        if let Some(pop) = timeline.mountain_pop_scale() {
            let flower_time = effect_elapsed_ms.floor().rem_euclid(FLOWER_LOOP_MS);
            if result.cleared {
                if let Some(texture) = &self.flower {
                    let scale = 0.6 * pop;
                    let cell_h = (texture.height / 2).max(1);
                    let (fx, fy) = self.pos("Result_Flower", p);
                    let dw = texture.width as f32 * scale * gs;
                    let dh = cell_h as f32 * scale * gs;
                    texture.blit(
                        frame,
                        0,
                        0,
                        texture.width,
                        cell_h,
                        fx * gs - dw / 2.0,
                        fy * gs - dh / 2.0,
                        dw,
                        dh,
                    );
                }
                let rotate_x = self.list(&format!("Result_Flower_Rotate_{}P_X", p + 1));
                let rotate_y = self.list(&format!("Result_Flower_Rotate_{}P_Y", p + 1));
                for (i, texture) in self.flower_rotate.iter().enumerate() {
                    let Some(&appear) = FLOWER_APPEAR_MS.get(i) else {
                        break;
                    };
                    let (Some(sx), Some(sy)) = (rotate_x.get(i), rotate_y.get(i)) else {
                        continue;
                    };
                    let opacity = flower_rotate_opacity(flower_time, appear);
                    if opacity <= 0.0 {
                        continue;
                    }
                    let angle =
                        flower_rotate_angle_degrees(flower_time, appear, FLOWER_ROTATE_SPEEDS[i]);
                    let center =
                        flower_rotate_center((*sx, *sy), (texture.width, texture.height), gs);
                    texture.blit_rotated_with_opacity_and_tint(
                        frame,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        center.0,
                        center.1,
                        texture.width as f32 * 0.6 * gs,
                        texture.height as f32 * 0.6 * gs,
                        angle,
                        opacity,
                        None,
                    );
                }
                if let Some(shine) = &self.shine {
                    let plate_x = self.list(&format!("Result_PlateShine_{}P_X", p + 1));
                    let plate_y = self.list(&format!("Result_PlateShine_{}P_Y", p + 1));
                    let count = self.scalar("Result_PlateShine_Count", 6.0).max(0.0) as usize;
                    let shine_time = effect_elapsed_ms.rem_euclid(PLATE_SHINE_LOOP_MS);
                    let quadrant = shine_time.rem_euclid(500.0);
                    let points = plate_x.len().min(plate_y.len()).min(count);
                    for i in 0..points {
                        // First three sparkle while ShineTime < 500, the rest
                        // during the second half (reference L857).
                        let visible = if i < 3 {
                            shine_time < 500.0
                        } else {
                            shine_time >= 500.0
                        };
                        if !visible {
                            continue;
                        }
                        let opacity = if (PLATE_SHINE_FADE_MS..=500.0 - PLATE_SHINE_FADE_MS)
                            .contains(&quadrant)
                        {
                            1.0
                        } else {
                            (quadrant.min(500.0 - quadrant) / PLATE_SHINE_FADE_MS).clamp(0.0, 1.0)
                                as f32
                        };
                        let dw = shine.width as f32 * 0.15 * gs;
                        let dh = shine.height as f32 * 0.15 * gs;
                        shine.blit_with_opacity(
                            frame,
                            0,
                            0,
                            shine.width,
                            shine.height,
                            plate_x[i] * gs - dw / 2.0,
                            plate_y[i] * gs - dh / 2.0,
                            dw,
                            dh,
                            opacity,
                        );
                    }
                }
            }
            if let Some(texture) = &self.speech_bubble {
                let mood = speech_bubble_column(
                    result.cleared,
                    result.all_perfect,
                    result.full_combo,
                    result.gauge,
                );
                let row = self.speech_bubble_row;
                let cell_w = (texture.width / 4).max(1);
                let cell_h = (texture.height / 3).max(1);
                let (bx, by) = self.pos("Result_Speech_Bubble", p);
                let scale = 0.9 * pop;
                let dw = cell_w as f32 * scale * gs;
                let dh = cell_h as f32 * scale * gs;
                texture.blit(
                    frame,
                    mood * cell_w,
                    row * cell_h,
                    cell_w,
                    cell_h,
                    bx * gs - dw / 2.0,
                    by * gs - dh / 2.0,
                    dw,
                    dh,
                );
            }
            if let Some(texture) = &self.speech_bubble_v2 {
                let mood = if result.all_perfect {
                    5
                } else if result.full_combo {
                    4
                } else {
                    speech_bubble_column(result.cleared, false, false, result.gauge)
                };
                let h = texture.height / 6;
                let (x, y) = self.pos("Result_Speech_Bubble_V2", p);
                let scale = 0.9 * pop * gs;
                if h > 0 {
                    texture.blit(
                        frame,
                        0,
                        mood * h,
                        texture.width,
                        h,
                        x * gs - texture.width as f32 * scale / 2.,
                        y * gs - h as f32 * scale / 2.,
                        texture.width as f32 * scale,
                        h as f32 * scale,
                    );
                }
                let size = self.speech_font_size * gs;
                let offset = self.speech_text_offset;
                let max_width = self.speech_max_width * gs;
                if let Some(font) = self.title_font.as_mut() {
                    font.draw_outlined_text_fitted(
                        frame,
                        &self.speech_text[mood],
                        (x + offset.0) * gs,
                        (y + offset.1) * gs - size / 2.,
                        size,
                        max_width,
                        0xffffffff,
                        0xff000000,
                        open_taiko_outline_radius(size),
                    );
                }
            }
        }

        // Source rank is score-based, not inferred from accuracy or a crown.
        let rank = score_rank_with_ceiling(result.score, result.rank_ceiling);
        if let (Some(texture), Some((scale, alpha))) =
            (&self.score_rank_effect, timeline.badge(false))
        {
            if rank >= 0 {
                self.draw_badge(
                    frame,
                    texture,
                    7,
                    rank as usize,
                    timeline.flash_row(false),
                    self.pos("Result_ScoreRankEffect", p),
                    gs,
                    scale,
                    alpha,
                );
            }
        }
        if let (Some(texture), Some((scale, alpha))) = (&self.crown_effect, timeline.badge(true)) {
            if result.cleared {
                let (columns, column) = crown_sheet_cell(
                    self.format,
                    result.all_perfect,
                    result.full_combo,
                    auto_play,
                );
                self.draw_badge(
                    frame,
                    texture,
                    columns,
                    column,
                    timeline.flash_row(true),
                    self.pos("Result_CrownEffect", p),
                    gs,
                    scale,
                    alpha,
                );
            }
        }
        // CStage結果's NamePlate block (L1337): the plate base first, then
        // CActResultModIcons on top of it, all before the FIFO fade.  Skipped
        // entirely when the skin has no NamePlate module textures.
        if let Some(nameplate) = self.nameplate.as_ref() {
            let (nx, ny) = self.pos("Result_NamePlate", p);
            nameplate.draw(frame, gs, nx, ny, self.title_font.as_mut());
        }
        let mod_position = self.pos("Result_ModIcons", p);
        self.mod_icons
            .draw_result(frame, mod_position, gs, auto_play);
        // CActFIFOResult: counter 0..300 at 2ms, hold black to 200,
        // then reveal the result during the remaining 100 ticks.
        let fade = timeline.fade_alpha();
        if fade > 0.0 {
            if let Some(tile) = &self.fade_tile {
                let dw = (tile.width as f32 * gs).max(1.0);
                let dh = (tile.height as f32 * gs).max(1.0);
                for y in (0..frame.height).step_by(dh.ceil() as usize) {
                    for x in (0..frame.width).step_by(dw.ceil() as usize) {
                        tile.blit_with_opacity(
                            frame,
                            0,
                            0,
                            tile.width,
                            tile.height,
                            x as f32,
                            y as f32,
                            dw,
                            dh,
                            fade,
                        );
                    }
                }
            }
        }
    }

    pub(crate) fn rect(&self, key: &str, default: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
        let mut values = self
            .values
            .get(key)
            .map(|value| {
                value
                    .split(',')
                    .filter_map(|item| item.trim().parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if values.len() < 4 {
            return default;
        }
        (
            values.remove(0),
            values.remove(0),
            values.remove(0),
            values.remove(0),
        )
    }

    pub(crate) fn gauge_base_x(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_X")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    pub(crate) fn gauge_base_y(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_Y")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    /// Score digits: right-anchored centre-based runs like tスコア文字表示.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_number_right(
        &self,
        frame: &mut Frame,
        tex: &Texture,
        value: i64,
        columns: usize,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
        _row: usize,
        scale: f32,
    ) {
        let mut digits = [0u8; 20];
        let digit_count = split_digits(value, &mut digits);
        for (j, d) in digits[..digit_count].iter().enumerate() {
            let dx = x - interval * j as f32 - cell_w * scale / 2.0;
            let dy = y + cell_h * (1.0 - scale) / 2.0;
            tex.blit(
                frame,
                (*d as usize) * (tex.width / columns),
                0,
                tex.width / columns,
                tex.height,
                dx,
                dy,
                cell_w * scale,
                cell_h * scale,
            );
        }
    }

    /// Count digits: small row of Number.png with the OpenTaiko right shift.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_count_digits(
        &self,
        frame: &mut Frame,
        value: i64,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
        scale: f32,
    ) {
        let mut digits = [0u8; 20];
        let digit_count = split_digits(value, &mut digits);
        let right_shift = cell_w * 2.0;
        for (j, d) in digits[..digit_count].iter().enumerate() {
            let cx = x - interval * j as f32 + right_shift;
            let cy = y;
            self.number.blit(
                frame,
                (*d as usize) * (self.number.width / 11),
                0,
                self.number.width / 11,
                self.number.height / 2,
                cx + cell_w * (1.0 - scale) / 2.0,
                cy + cell_h * (1.0 - scale) / 2.0,
                cell_w * scale,
                cell_h * scale,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_badge(
        &self,
        frame: &mut Frame,
        texture: &Texture,
        columns: usize,
        column: usize,
        row: usize,
        position: (f32, f32),
        gs: f32,
        scale: f32,
        alpha: f32,
    ) {
        let w = texture.width / columns;
        let h = texture.height / 4;
        let dw = w as f32 * gs * scale;
        let dh = h as f32 * gs * scale;
        texture.blit_with_opacity(
            frame,
            column * w,
            row * h,
            w,
            h,
            position.0 * gs - dw / 2.0,
            position.1 * gs - dh / 2.0,
            dw,
            dh,
            alpha,
        );
    }
}

pub(crate) fn numbered_textures(directory: &std::path::Path) -> Vec<Texture> {
    (0..64)
        .map(|index| directory.join(format!("{index}.png")))
        .take_while(|path| path.is_file())
        .filter_map(|path| texture::from_file(&path).ok())
        .collect()
}

pub(crate) fn tower_names(directory: &std::path::Path) -> Vec<String> {
    let mut names = std::fs::read_dir(directory)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            path.is_dir()
                .then(|| path.file_name()?.to_str().map(str::to_owned))
                .flatten()
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

pub(crate) fn split_digits(mut value: i64, out: &mut [u8; 20]) -> usize {
    // Least-significant digit first (CConversion.SeparateDigits order).
    if value < 0 {
        value = 0;
    }
    let mut len = 0;
    loop {
        out[len] = (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 || len == out.len() {
            break;
        }
    }
    len
}

pub(crate) fn blit_rect_scaled(
    texture: &Texture,
    frame: &mut Frame,
    rect: (u32, u32, u32, u32),
    x: f32,
    y: f32,
    scale: f32,
) {
    let sx = (rect.0 as usize).min(texture.width);
    let sy = (rect.1 as usize).min(texture.height);
    let sw = (rect.2 as usize).min(texture.width.saturating_sub(sx));
    let sh = (rect.3 as usize).min(texture.height.saturating_sub(sy));
    if sw == 0 || sh == 0 {
        return;
    }
    texture.blit(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
    );
}
