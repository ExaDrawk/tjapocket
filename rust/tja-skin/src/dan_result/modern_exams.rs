use super::*;

impl ModernDanSkin {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_gauge_row(
        &self,
        frame: &mut Frame,
        gs: f32,
        sx: f32,
        sy: f32,
        item: &GroupedExam,
        ui: &DanResultUi,
        font: Option<&mut GlyphFont>,
    ) {
        let Some(gauge) = &self.gauge else { return };
        let d = self.details();
        let settings = &d["gauge"];
        let x = sx + json_f64(settings, "x", 421.0) as f32 * gs;
        let y = sy + json_f64(settings, "y", 335.0) as f32 * gs;
        let back = color(&settings["back_color"], 0xFFE4DED6);
        gauge.blit_tinted(
            frame,
            0,
            0,
            gauge.width,
            gauge.height,
            x,
            y,
            gauge.width as f32 * gs,
            gauge.height as f32 * gs,
            back,
        );
        let status = exam_status_index(item.exam.status);
        let percent = if item.exam.exam.kind == DanExamType::Gauge {
            item.exam.value / 100.0
        } else {
            item.exam.value / item.exam.exam.red_value.max(1) as f64
        };
        let width = (gauge.width as f64 * percent.clamp(0.0, 1.0)).floor() as f32;
        if width > 0.0 {
            gauge.blit_tinted(
                frame,
                0,
                0,
                width as usize,
                gauge.height,
                x,
                y,
                width * gs,
                gauge.height as f32 * gs,
                color(&self.layout["status"]["tile"][status], 0xFF46_78CD),
            );
        }
        if item.exam.exam.kind == DanExamType::Gauge {
            if let Some(body) = &self.fill_body {
                let notch_x = x + gauge.width as f32
                    * (item.exam.exam.red_value as f32 / 100.0).clamp(0.0, 1.0)
                    * gs;
                body.blit_tinted_with_opacity(
                    frame,
                    0,
                    0,
                    body.width,
                    body.height.max(4) - 4,
                    notch_x - 1.5 * gs,
                    y - 5.0 * gs,
                    3.0 * gs,
                    (gauge.height as f32 + 10.0) * gs,
                    1.0,
                    color(&settings["notch_color"], 0xFF3C2820),
                );
            }
        }
        if let Some(font) = font {
            let mut line = format!(
                "{}   {}   {}",
                modern_exam_name(item.exam.exam.kind),
                self.condition_text(&item.exam),
                exam_value_text(&item.exam)
            );
            if let Some(best) = exam_best(ui, &item.exam, 0) {
                line.push_str("   ");
                line.push_str(
                    &texture::skin_string(&self.strings, "DAN_RESULTS_BEST", "best {0}").replace(
                        "{0}",
                        &exam_shown_text(
                            item.exam.exam.kind,
                            item.exam.exam.less,
                            item.exam.exam.red_value,
                            best,
                        ),
                    ),
                );
            }
            text_center(
                frame,
                font,
                gs,
                &line,
                x + gauge.width as f32 * gs / 2.0,
                y + gauge.height as f32 * gs / 2.0,
                json_f64(&self.layout["font_sizes"], "gauge", 19.0) as f32,
                DanTextStyle::new(color(&self.layout["text_color"], 0xFFFFF6E4))
                    .max_width(gauge.width as f32 - 24.0),
                &self.layout,
            );
        }
    }

    pub(crate) fn condition_text(&self, exam: &DanExamResult) -> String {
        let (key, fallback) = if exam.exam.less {
            ("DAN_RESULTS_EXAM_LESS", "less than {0}")
        } else {
            ("DAN_RESULTS_EXAM_MORE", "{0} or more")
        };
        let threshold = exam_amount_text(exam.exam.kind, exam.exam.red_value as f64);
        texture::skin_string(&self.strings, key, fallback).replace("{0}", &threshold)
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_exam_grid(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        sx: f32,
        sy: f32,
        result: &PlayResultTja,
        ui: &DanResultUi,
        mut font: Option<&mut GlyphFont>,
    ) {
        let d = self.details();
        let grid = &d["grid"];
        let gx = sx + json_f64(grid, "x", 36.0) as f32 * gs;
        let gy = sy + json_f64(grid, "y", 369.0) as f32 * gs;
        let gap = json_f64(grid, "gap", 1.0) as f32 * gs;
        let bar_h = self
            .exam_bar
            .as_ref()
            .map_or(126.0, |texture| texture.height as f32)
            * gs;
        let (_, items) = exam_items(&result.dan_exam_results);
        for row in 0..3usize {
            let a = items.get(row);
            let b = items.get(row + 3);
            let y = gy + row as f32 * (bar_h + gap);
            if let Some(a) = a {
                if let Some(b) = b {
                    let bar_w = self
                        .exam_bar
                        .as_ref()
                        .map_or(569.0, |texture| texture.width as f32)
                        * gs;
                    self.draw_exam_bar(frame, gs, clock, a, gx, y, false, ui, font.as_deref_mut());
                    self.draw_exam_bar(
                        frame,
                        gs,
                        clock,
                        b,
                        gx + bar_w + gap,
                        y,
                        false,
                        ui,
                        font.as_deref_mut(),
                    );
                } else {
                    self.draw_exam_bar(frame, gs, clock, a, gx, y, true, ui, font.as_deref_mut());
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_exam_bar(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        item: &GroupedExam,
        x: f32,
        y: f32,
        long: bool,
        ui: &DanResultUi,
        font: Option<&mut GlyphFont>,
    ) {
        let d = self.details();
        let bar = &d["exam_bar"];
        let texture = if long {
            self.exam_bar_long.as_ref().or(self.exam_bar.as_ref())
        } else {
            self.exam_bar.as_ref()
        };
        let Some(texture) = texture else { return };
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            x,
            y,
            texture.width as f32 * gs,
            texture.height as f32 * gs,
        );
        let status = exam_status_index(item.exam.status);
        let tile_layout = self.tile();
        let range_y = json_f64(tile_layout, "range_y", 63.0) as f32;
        if let Some(tile) = &self.exam_tile {
            tile.blit_tinted_with_opacity(
                frame,
                0,
                0,
                tile.width,
                tile.height,
                x,
                y,
                tile.width as f32 * gs,
                tile.height as f32 * gs,
                1.0,
                color(&self.layout["status"]["tile"][status], 0xFF46_78CD),
            );
        }
        if let Some(range) = &self.exam_range {
            range.blit_with_opacity(
                frame,
                0,
                0,
                range.width,
                range.height,
                x,
                y + range_y * gs,
                range.width as f32 * gs,
                range.height as f32 * gs,
                1.0,
            );
        }
        if let Some(font) = font {
            let (name_x, name_y) = json_pair(bar, "name_text", (110.0, 35.0));
            text_center(
                frame,
                font,
                gs,
                &modern_exam_name(item.exam.exam.kind),
                x + name_x as f32 * gs,
                y + name_y as f32 * gs,
                json_f64(&self.layout["font_sizes"], "exam_name", 21.0) as f32,
                DanTextStyle::new(color(&self.layout["text_color"], 0xFFFFF6E4))
                    .max_width(json_f64(bar, "text_max_width", 200.0) as f32),
                &self.layout,
            );
            let (range_x, range_y_text) = json_pair(bar, "range_text", (110.0, 98.0));
            let condition = self.condition_text(&item.exam);
            text_center(
                frame,
                font,
                gs,
                &condition,
                x + range_x as f32 * gs,
                y + range_y_text as f32 * gs,
                json_f64(&self.layout["font_sizes"], "exam_cond", 18.0) as f32,
                DanTextStyle::new(color(
                    &bar["range_colors"][usize::from(item.exam.exam.less)],
                    if item.exam.exam.less {
                        0xFF000064
                    } else {
                        0xFF8B0000
                    },
                ))
                .no_shadow()
                .max_width(json_f64(bar, "text_max_width", 200.0) as f32),
                &self.layout,
            );
            if item.songs.len() > 1 {
                self.draw_exam_blocks(frame, gs, clock, item, x, y, texture.width, long, ui, font);
            } else {
                let (value_x, value_y) = json_pair(bar, "value", (250.0, 35.0));
                text_left(
                    frame,
                    font,
                    gs,
                    &exam_value_text(&item.exam),
                    x + value_x as f32 * gs,
                    y + value_y as f32 * gs,
                    json_f64(&self.layout["font_sizes"], "exam_value", 30.0) as f32,
                    DanTextStyle::new(color(&self.layout["status"]["value"][status], 0xFF3C2820))
                        .no_shadow(),
                    &self.layout,
                );
                if let Some(best) = exam_best(ui, &item.exam, 0) {
                    let (best_x, best_y) = json_pair(bar, "best", (250.0, 98.0));
                    let line = texture::skin_string(&self.strings, "DAN_RESULTS_BEST", "best {0}")
                        .replace(
                            "{0}",
                            &exam_shown_text(
                                item.exam.exam.kind,
                                item.exam.exam.less,
                                item.exam.exam.red_value,
                                best,
                            ),
                        );
                    text_left(
                        frame,
                        font,
                        gs,
                        &line,
                        x + best_x as f32 * gs,
                        y + best_y as f32 * gs,
                        json_f64(&self.layout["font_sizes"], "exam_best", 17.0) as f32,
                        DanTextStyle::new(color(&self.layout["dim_ink_color"], 0xFF78645A))
                            .no_shadow(),
                        &self.layout,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_exam_blocks(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        item: &GroupedExam,
        x: f32,
        y: f32,
        bar_width: usize,
        long: bool,
        ui: &DanResultUi,
        font: &mut GlyphFont,
    ) {
        let d = self.details();
        let blocks = &d["blocks"];
        let Some(value_texture) = &self.exam_value else {
            return;
        };
        let start_x = json_f64(blocks, "start_x", 220.0) as f32;
        let x1 = x + start_x * gs;
        let x2 = x + (bar_width as f32 - json_f64(blocks, "clip_pad_right", 7.0) as f32) * gs;
        let count = item.songs.len();
        if count == 0 {
            return;
        }
        let scrolling = count
            >= json_i64(
                blocks,
                if long {
                    "scroll_from_long"
                } else {
                    "scroll_from_short"
                },
                if long { 9 } else { 4 },
            )
            .max(1) as usize;
        let block_w = value_texture.width as f32 * gs;
        let period = count as f32 * block_w;
        let off = if scrolling {
            ((clock * json_f64(&self.animation, "blocks_px_per_ms", 0.05)) % period as f64) as f32
        } else {
            0.0
        };
        frame.set_clip(x1, y, x2 - x1, value_texture.height as f32 * gs);
        for index in 0..count {
            let bx = x1 + index as f32 * block_w - off;
            if bx + block_w > x1 && bx < x2 {
                self.draw_block(frame, gs, item, index, bx, y, ui, font);
            }
            if scrolling && bx + period < x2 {
                self.draw_block(frame, gs, item, index, bx + period, y, ui, font);
            }
        }
        frame.clear_clip();
    }

    /// `drawBlock`: a per-song exam's block in the song's stamp colour.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_block(
        &self,
        frame: &mut Frame,
        gs: f32,
        item: &GroupedExam,
        index: usize,
        x: f32,
        y: f32,
        ui: &DanResultUi,
        font: &mut GlyphFont,
    ) {
        let d = self.details();
        let blocks = &d["blocks"];
        let Some(value_texture) = &self.exam_value else {
            return;
        };
        let (ordinal_x, ordinal_y) = json_pair(blocks, "ordinal", (57.0, 22.0));
        let (value_x, value_y) = json_pair(blocks, "value", (57.0, 71.0));
        let (best_x, best_y) = json_pair(blocks, "best", (57.0, 110.0));
        let stamp = stamp_color(&self.layout, index);
        let shade = stamp_shade(&self.layout, index);
        value_texture.blit_tinted(
            frame,
            0,
            0,
            value_texture.width,
            value_texture.height,
            x,
            y,
            value_texture.width as f32 * gs,
            value_texture.height as f32 * gs,
            stamp,
        );
        text_center(
            frame,
            font,
            gs,
            &ordinal(index + 1),
            x + ordinal_x as f32 * gs,
            y + ordinal_y as f32 * gs,
            json_f64(&self.layout["font_sizes"], "block_ordinal", 18.0) as f32,
            DanTextStyle::new(0xFFFF_FFFF).shadow(
                json_f64(&self.layout, "shadow_px", 2.0) as f32,
                shade,
                1.0,
            ),
            &self.layout,
        );
        let Some(value) = item.songs.get(index).copied() else {
            return;
        };
        // A song past the medley's reached one was never played: "--".
        let reached = ui.song_reached.is_none_or(|last| index <= last);
        let status = item
            .statuses
            .get(index)
            .copied()
            .unwrap_or(item.exam.status);
        // results_dan drawBlock: `shown(se, count(se))` with `count` the play's own count for that song (the bad notes
        // hit for a "less than" exam, the amount for a "more than" one), so it is the played value, not what was left.
        text_center(
            frame,
            font,
            gs,
            &if reached {
                exam_amount_text(item.exam.exam.kind, value.max(0.0))
            } else {
                "--".into()
            },
            x + value_x as f32 * gs,
            y + value_y as f32 * gs,
            json_f64(&self.layout["font_sizes"], "block_value", 28.0) as f32,
            DanTextStyle::new(if reached {
                color(
                    &self.layout["status"]["value"][exam_status_index(status)],
                    0xFF3C2820,
                )
            } else {
                color(&self.layout["dim_ink_color"], 0xFF78645A)
            })
            .no_shadow()
            .max_width(value_texture.width as f32 - 12.0),
            &self.layout,
        );
        let best = exam_best(ui, &item.exam, index);
        text_center(
            frame,
            font,
            gs,
            &best.map_or_else(
                || "--".to_string(),
                |best| {
                    exam_shown_text(
                        item.exam.exam.kind,
                        item.exam.exam.less,
                        item.exam.exam.red_value,
                        best,
                    )
                },
            ),
            x + best_x as f32 * gs,
            y + best_y as f32 * gs,
            json_f64(&self.layout["font_sizes"], "block_best", 14.0) as f32,
            DanTextStyle::new(color(&self.layout["dim_ink_color"], 0xFF78645A))
                .no_shadow()
                .max_width(value_texture.width as f32 - 10.0),
            &self.layout,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_stickers(
        &self,
        frame: &mut Frame,
        gs: f32,
        sx: f32,
        sy: f32,
        mut font: Option<&mut GlyphFont>,
    ) {
        let d = self.details();
        let stickers = &d["stickers"];
        let songs = &d["songs"];
        let columns = &d["song_bar"]["columns"];
        let Some(columns) = columns.as_array() else {
            return;
        };
        let frames = stickers["frames"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![Value::from(0)]);
        let angles = stickers["angles"].as_array().cloned().unwrap_or_default();
        let cell_h = self.judge_cell_h;
        if cell_h == 0 {
            return;
        }
        let word_height = json_f64(stickers, "word_height", 46.0) as f32;
        let pad_x = json_f64(stickers, "pad_x", 10.0) as f32;
        let padding = json_f64(stickers, "padding", 4.0) as f32;
        let label_h = json_f64(stickers, "height", 48.0) as f32;
        let shadow_dy = json_f64(stickers, "shadow_dy", 3.0) as f32;
        let shadow_opacity = json_f64(stickers, "shadow_opacity", 0.35) as f32;
        let word_scale = word_height / cell_h as f32;
        let Some(label) = &self.sticker else { return };
        // label(): `SetScale(w / (t.Width - 4), h / (t.Height - 4))`, so the
        // drawn box is the texture's full size times that scale.
        let label_w = |w: f32| label.width as f32 * (w / (label.width as f32 - 4.0)) * gs;
        let label_hpx = |h: f32| label.height as f32 * (h / (label.height as f32 - 4.0)) * gs;
        let song_x = json_f64(songs, "x", 49.0) as f32;
        let sticker_y = json_f64(stickers, "y", 4.0) as f32;
        // The columns' exam types, for a pack without the judge frame.
        let names = [1usize, 2, 3, 5];
        for (index, frame_index) in frames.iter().enumerate() {
            let frame_index = frame_index.as_u64().unwrap_or(0) as usize;
            let Some(column) = columns.get(index).and_then(Value::as_f64) else {
                continue;
            };
            let cx = sx + (song_x + column as f32) * gs;
            let cy = sy + sticker_y * gs;
            let angle = angles.get(index).and_then(Value::as_f64).unwrap_or(0.0) as f32;
            // Lua's SetRotation is counter-clockwise on screen; the renderer's
            // rotated blit turns the other way, so the module's degrees go in
            // negated (results_dan turns every sticker by `angles[k]`).
            let angle = -angle;
            let word = self.judge_words.get(frame_index).and_then(Option::as_ref);
            let w = match word {
                // (word.Width - 2 * padding) * ws + 2 * pad_x: the canvas is
                // the cell plus its padding, so this is the cell's width.
                Some(word) => (word.width as f32 - 2.0 * padding) * word_scale + 2.0 * pad_x,
                None => {
                    let name = font
                        .as_deref_mut()
                        .map(|font| {
                            let text = modern_exam_name(match names.get(index).copied() {
                                Some(1) => DanExamType::JudgeGood,
                                Some(2) => DanExamType::JudgeBad,
                                Some(3) => DanExamType::Roll,
                                _ => DanExamType::JudgePerfect,
                            });
                            font.measure_text(
                                &text,
                                open_taiko_text_size(json_f64(
                                    &self.layout["font_sizes"],
                                    "exam_name",
                                    21.0,
                                ) as f32)
                                    * gs,
                            ) / gs
                        })
                        .unwrap_or(0.0);
                    name + 2.0 * pad_x
                }
            };
            let label_scale = w / (label.width as f32 - 4.0);
            let label_cy_scale = label_h / (label.height as f32 - 4.0);
            let (shadow_cx, shadow_cy) = pc_sprite_center(
                cx + shadow_dy * 0.5 * gs,
                cy + shadow_dy * gs,
                label.width,
                label.height,
                label_scale * gs,
                label_cy_scale * gs,
            );
            label.blit_rotated_linear(
                frame,
                0,
                0,
                label.width,
                label.height,
                shadow_cx,
                shadow_cy,
                label_w(w),
                label_hpx(label_h),
                angle,
                shadow_opacity,
                Some(color(&stickers["shadow_color"], 0xFF28_1E1E)),
                BlendMode::Normal,
            );
            let (label_cx, label_cy) = pc_sprite_center(
                cx,
                cy,
                label.width,
                label.height,
                label_scale * gs,
                label_cy_scale * gs,
            );
            label.blit_rotated_linear(
                frame,
                0,
                0,
                label.width,
                label.height,
                label_cx,
                label_cy,
                label_w(w),
                label_hpx(label_h),
                angle,
                1.0,
                Some(color(&stickers["fill_color"], 0xFFFF_FFFF)),
                BlendMode::Normal,
            );
            if let Some(word) = word {
                // put(word, cx, cy, ws, op, a): the whole padded canvas,
                // centred on the sticker and turned with it.
                let (word_cx, word_cy) = pc_sprite_center(
                    cx,
                    cy,
                    word.width,
                    word.height,
                    word_scale * gs,
                    word_scale * gs,
                );
                word.blit_rotated_linear(
                    frame,
                    0,
                    0,
                    word.width,
                    word.height,
                    word_cx,
                    word_cy,
                    word.width as f32 * word_scale * gs,
                    word.height as f32 * word_scale * gs,
                    angle,
                    1.0,
                    None,
                    BlendMode::Normal,
                );
            }
        }
        let _ = font;
    }

    /// The moment results_dan's character and nameplate start their jump.
    pub fn grade_jump_ms(&self, grade_at: f64, title: &str) -> f64 {
        let g = self.grade_animation();
        let kanji = self
            .grade_times(grade_at, title)
            .last()
            .copied()
            .unwrap_or(grade_at);
        kanji
            + json_f64(g, "slam_ms", 200.0)
            + json_f64(g, "scroll_delay", 450.0)
            + json_f64(g, "rise_ms", 500.0)
            + json_f64(g, "unroll_ms", 450.0)
            + json_f64(g, "hold_ms", 2200.0)
            + json_f64(g, "fade_ms", 450.0)
            + json_f64(g, "jump_delay", 100.0)
    }

    /// The moment the new dan replaces the old one on the nameplate.
    pub fn grade_title_ms(&self, grade_at: f64, title: &str) -> f64 {
        let g = self.grade_animation();
        self.grade_jump_ms(grade_at, title)
            + json_f64(g, "jump_ms", 650.0)
            + json_f64(g, "title_delay", 650.0)
    }

    pub(crate) fn grade_tier(result: &PlayResultTja) -> usize {
        if result.all_perfect {
            2
        } else if result.full_combo {
            1
        } else {
            0
        }
    }

    /// The grade screen's character jump moment, accounting for a `skip()`:
    /// `jumpNow` sets `grade.jump` to the clock when it ran.
    pub fn grade_jump_at(&self, ui: &DanResultUi, grade_at: f64, title: &str) -> f64 {
        Self::grade_jump_with_skip(self.grade_jump_ms(grade_at, title), ui.grade_skip_ms)
    }

    /// `jumpNow()` only runs before the character lands, so a skip is always
    /// earlier than the scheduled jump and becomes the new jump.
    pub(crate) fn grade_jump_with_skip(jump: f64, skip_ms: Option<f64>) -> f64 {
        skip_ms.filter(|skip| *skip < jump).unwrap_or(jump)
    }

    /// The moment the new dan replaces the old one on the nameplate, with the
    /// skip's shift applied (`jumpNow` moves `landed/title/done` by the same
    /// amount the jump moved).
    pub fn grade_title_at(&self, ui: &DanResultUi, grade_at: f64, title: &str) -> f64 {
        let g = self.grade_animation();
        self.grade_jump_at(ui, grade_at, title)
            + json_f64(g, "jump_ms", 650.0)
            + json_f64(g, "title_delay", 650.0)
    }

    /// The end of the grade screen's timeline, with a skip's shift applied.
    pub fn grade_done_at(&self, ui: &DanResultUi, grade_at: f64, title: &str) -> f64 {
        let g = self.grade_animation();
        self.grade_title_at(ui, grade_at, title) + json_f64(g, "title_ms", 900.0)
    }

    /// The character's jump offset in 1920x1080 pixels, or None before the jump.
    pub fn grade_jump_offset_px(&self, clock: f64, grade_at: f64, title: &str) -> Option<f32> {
        self.grade_jump_offset_at(clock, grade_at, title, None)
    }

    /// [`Self::grade_jump_offset_px`] with a grade-screen skip.
    pub fn grade_jump_offset_at(
        &self,
        clock: f64,
        grade_at: f64,
        title: &str,
        skip_ms: Option<f64>,
    ) -> Option<f32> {
        let jump = Self::grade_jump_with_skip(self.grade_jump_ms(grade_at, title), skip_ms);
        if clock < jump {
            return None;
        }
        let a = self.grade_animation();
        let k = ((clock - jump) / json_f64(a, "jump_ms", 650.0).max(1.0)).clamp(0.0, 1.0);
        Some(
            ((1.0 - ease_out_back(k, json_f64(a, "overshoot", 1.6)))
                * json_f64(self.grade(), "jump_from_px", 720.0)) as f32,
        )
    }
}
