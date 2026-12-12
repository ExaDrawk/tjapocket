use super::*;

impl ModernDanSkin {
    /// `drawBest`: the New best! tag and its gain, or the previous best.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_best(
        &self,
        frame: &mut Frame,
        font: Option<&mut GlyphFont>,
        gs: f32,
        x: f32,
        y: f32,
        clock: f64,
        ui: &DanResultUi,
        result: &PlayResultTja,
    ) {
        let a = self.verdict_animation();
        let best_at = json_f64(a, "best_at", 750.0);
        let progress = ((clock - best_at) / json_f64(a, "pop_ms", 300.0)).clamp(0.0, 1.0);
        if progress <= 0.0 {
            return;
        }
        let new_best = ui.score_saved && result.score > ui.previous_best_score;
        let previous = ui.previous_best_score;
        let Some(font) = font else {
            return;
        };
        let best_size = json_f64(&self.layout["font_sizes"], "best", 20.0) as f32;
        if new_best {
            let s = pop_scale(progress, json_f64(a, "overshoot", 1.15)) as f32;
            let rim = json_f64(&self.layout["tag"], "rim", 3.0) as f32;
            let w = self.tag_width(font) + 2.0 * rim;
            self.draw_tag(frame, font, gs, (x + w / 2.0) * gs, y * gs, s, 1.0, clock);
            if previous > 0 {
                let gap = json_f64(&self.layout["verdict"]["best"], "gap", 18.0) as f32;
                text_left(
                    frame,
                    font,
                    gs,
                    &format!("+{}", result.score - previous),
                    (x + w + gap) * gs,
                    y * gs,
                    best_size,
                    DanTextStyle::new(color(&self.layout["gain_color"], 0xFF1E_9646))
                        .opacity(progress as f32)
                        .no_shadow(),
                    &self.layout,
                );
            }
        } else if previous > 0 {
            let line = texture::skin_string(&self.strings, "DAN_RESULTS_BEST", "best {0}")
                .replace("{0}", &previous.to_string());
            text_left(
                frame,
                font,
                gs,
                &line,
                x * gs,
                y * gs,
                best_size,
                DanTextStyle::new(color(&self.layout["note_color"], 0xFF2C3A5C))
                    .opacity(progress as f32)
                    .no_shadow(),
                &self.layout,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_tile(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        group: &GroupedExam,
        cx: f32,
        cy: f32,
        scale: f32,
        opacity: f32,
        font: Option<&mut GlyphFont>,
    ) {
        let exam = &group.exam;
        let tile_layout = self.tile();
        let width = json_f64(tile_layout, "width", 220.0) as f32;
        let range_height = self
            .exam_range
            .as_ref()
            .map_or(62.0, |texture| texture.height as f32);
        let height = range_height + json_f64(tile_layout, "range_y", 63.0) as f32;
        let left = cx - width * scale * gs / 2.0;
        let top = cy - height * scale * gs / 2.0;
        let status = exam_status_index(exam.status);
        let range_y = json_f64(tile_layout, "range_y", 63.0) as f32;
        if let Some(tile) = &self.exam_tile {
            let tint = color(&self.layout["status"]["tile"][status], 0xFF46_78CD);
            tile.blit_tinted_with_opacity(
                frame,
                0,
                0,
                tile.width,
                tile.height,
                left,
                top,
                width * scale * gs,
                range_y * scale * gs,
                opacity,
                tint,
            );
        }
        if let Some(range) = &self.exam_range {
            range.blit_with_opacity(
                frame,
                0,
                0,
                range.width,
                range.height,
                left,
                top + range_y * scale * gs,
                width * scale * gs,
                range.height as f32 * scale * gs,
                opacity,
            );
        }
        let Some(font) = font else {
            return;
        };
        let name_size = json_f64(&self.layout["font_sizes"], "tile_name", 21.0) as f32;
        let value_size = json_f64(&self.layout["font_sizes"], "tile_value", 28.0) as f32;
        text_center(
            frame,
            font,
            gs,
            &modern_exam_name(exam.exam.kind),
            cx,
            top + json_f64(tile_layout, "name_y", 32.0) as f32 * scale * gs,
            name_size,
            DanTextStyle::new(color(&self.layout["text_color"], 0xFFFFF6E4))
                .scale(scale)
                .opacity(opacity)
                .max_width(json_f64(tile_layout, "name_max_width", 196.0) as f32 * scale),
            &self.layout,
        );
        let value_y = top + json_f64(tile_layout, "value_y", 94.0) as f32 * scale * gs;
        if exam.exam.individual && group.songs.len() > 1 {
            let items: Vec<(String, u32)> = group
                .songs
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let song_status = group.statuses.get(index).copied().unwrap_or(exam.status);
                    (
                        // the same count as the whole exam's tile (exam_value_text): a "less than" song shows the
                        // bad notes hit, not red minus that (results_dan Script.lua:227, count(e))
                        exam_amount_text(exam.exam.kind, value.max(0.0)),
                        color(
                            &self.layout["status"]["value"][exam_status_index(song_status)],
                            0xFF3C2820,
                        ),
                    )
                })
                .collect();
            let clip = json_rect(tile_layout, "clip", [10.0, 63.0, 200.0, 62.0]);
            let box_rect = [
                left + clip[0] as f32 * scale * gs,
                top + clip[1] as f32 * scale * gs,
                clip[2] as f32 * scale * gs,
                clip[3] as f32 * scale * gs,
            ];
            self.draw_marquee(
                frame, font, gs, &items, cx, value_y, box_rect, scale, opacity, clock,
            );
        } else {
            text_center(
                frame,
                font,
                gs,
                &exam_value_text(exam),
                cx,
                value_y,
                value_size,
                DanTextStyle::new(color(&self.layout["status"]["value"][status], 0xFF3C2820))
                    .scale(scale)
                    .opacity(opacity)
                    .no_shadow()
                    .max_width((width - 20.0) * scale),
                &self.layout,
            );
        }
    }

    /// `marquee`: values with a dot between them, centred when they fit or
    /// scrolled on a loop inside the tile's clip band.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_marquee(
        &self,
        frame: &mut Frame,
        font: &mut GlyphFont,
        gs: f32,
        items: &[(String, u32)],
        cx: f32,
        cy: f32,
        box_rect: [f32; 4],
        scale: f32,
        opacity: f32,
        clock: f64,
    ) {
        if items.is_empty() {
            return;
        }
        let gap = json_f64(self.tile(), "separator_gap", 10.0) as f32 * scale * gs;
        let dot_size =
            open_taiko_text_size(json_f64(&self.layout["font_sizes"], "tile_value", 28.0) as f32)
                * scale
                * gs;
        let dot_w = font.measure_text(SEPARATOR, dot_size);
        let sep_w = dot_w + 2.0 * gap;
        let widths: Vec<f32> = items
            .iter()
            .map(|(text, _)| font.measure_text(text, dot_size))
            .collect();
        let mut total: f32 = widths.iter().sum();
        total += sep_w * items.len().saturating_sub(1) as f32;
        let value_size = json_f64(&self.layout["font_sizes"], "tile_value", 28.0) as f32;
        let style = |ink: u32| {
            DanTextStyle::new(ink)
                .scale(scale)
                .opacity(opacity)
                .no_shadow()
        };
        let separator_ink = color(&self.layout["dim_ink_color"], 0xFF78645A);
        if total <= box_rect[2] {
            let mut x = cx - total / 2.0;
            for (index, (text, color)) in items.iter().enumerate() {
                text_left(
                    frame,
                    font,
                    gs,
                    text,
                    x,
                    cy,
                    value_size,
                    style(*color),
                    &self.layout,
                );
                x += widths[index];
                if index + 1 < items.len() {
                    text_left(
                        frame,
                        font,
                        gs,
                        SEPARATOR,
                        x + gap,
                        cy,
                        value_size,
                        style(separator_ink),
                        &self.layout,
                    );
                    x += sep_w;
                }
            }
            return;
        }
        let a = self.verdict_animation();
        let period = total + sep_w;
        let off = (clock * json_f64(a, "marquee_px_per_ms", 0.06)) % period as f64;
        let right = box_rect[0] + box_rect[2];
        frame.set_clip(box_rect[0], box_rect[1], box_rect[2], box_rect[3]);
        for repeat in 0..2 {
            let mut x = box_rect[0] - off as f32 + repeat as f32 * period;
            for (index, (text, color)) in items.iter().enumerate() {
                if x < right && x + widths[index] > box_rect[0] {
                    text_left(
                        frame,
                        font,
                        gs,
                        text,
                        x,
                        cy,
                        value_size,
                        style(*color),
                        &self.layout,
                    );
                }
                x += widths[index];
                if x + gap < right && x + gap + dot_w > box_rect[0] {
                    text_left(
                        frame,
                        font,
                        gs,
                        SEPARATOR,
                        x + gap,
                        cy,
                        value_size,
                        style(separator_ink),
                        &self.layout,
                    );
                }
                x += sep_w;
            }
        }
        frame.clear_clip();
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_rank(
        &self,
        frame: &mut Frame,
        gs: f32,
        cx: f32,
        cy: f32,
        scale: f32,
        opacity: f32,
        status: Option<DanExamStatus>,
        result: &PlayResultTja,
    ) {
        if opacity <= 0.0 {
            return;
        }
        let Some(rank) = &self.rank else {
            return;
        };
        let columns = (rank.width / rank.height.max(1)).max(1);
        let combo = if result.all_perfect {
            2
        } else if result.full_combo {
            1
        } else {
            0
        };
        // results_dan: `info.DanResult > 0 and (2*combo + DanResult) or 0`, so a
        // failed dan shows the plain failed stamp whatever its combo.
        let cell = match status {
            Some(DanExamStatus::Success) => combo * 2 + 1,
            Some(DanExamStatus::BetterSuccess) => combo * 2 + 2,
            _ => 0,
        };
        let cell_w = rank.width / columns;
        let w = cell_w as f32 * scale * gs;
        let h = rank.height as f32 * scale * gs;
        // `t:SetOpacity(op * clamp01(p * 2))`: the caller's `opacity` is
        // `clamp01(p * 2)`; the frame carries the screen's own opacity.
        rank.blit_with_opacity(
            frame,
            (cell % columns) * cell_w,
            0,
            cell_w,
            rank.height,
            cx - (cell_w / 2) as f32 * scale * gs,
            cy - (rank.height / 2) as f32 * scale * gs,
            w,
            h,
            opacity,
        );
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_plate(
        &self,
        frame: &mut Frame,
        gs: f32,
        (cx, cy): (f32, f32),
        title: &str,
        font: Option<&mut GlyphFont>,
        clock: f64,
        opacity: f32,
        (tick, tick_color): (i32, tja_core::DanTickColor),
    ) {
        let Some(plate) = &self.plate else { return };
        plate.draw_styled(
            frame,
            gs,
            (cx, cy),
            title,
            font,
            tick,
            tick_color,
            danplate_style_is_rainbow(title),
            clock,
            opacity,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_details(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        ui: &DanResultUi,
        result: &PlayResultTja,
        title: &str,
        mut font: Option<&mut GlyphFont>,
        offset: f32,
    ) {
        let d = self.details();
        if d.get("plate").is_some() {
            let (x, y) = json_pair(d, "plate", (190.0, 470.0));
            self.draw_plate(
                frame,
                gs,
                (x as f32 + offset / gs, y as f32),
                title,
                font.as_deref_mut(),
                clock,
                1.0,
                dan_plate_tick(result),
            );
        }
        if let Some(stamp) = d.get("stamp") {
            self.draw_rank(
                frame,
                gs,
                json_f64(stamp, "x", 190.0) as f32 * gs + offset,
                json_f64(stamp, "y", 830.0) as f32 * gs,
                json_f64(stamp, "scale", 0.36) as f32,
                1.0,
                result.dan_overall_status,
                result,
            );
        }
        let t = &d["ticket"];
        self.draw_ticket(
            frame,
            font.as_deref_mut(),
            gs,
            json_f64(t, "x", 373.0) as f32,
            json_f64(t, "y", 40.0) as f32,
            json_f64(t, "scale", 0.845) as f32,
            1.0,
            offset,
            result,
        );
        let (sheet_x, sheet_y) = json_pair(d, "sheet", (373.0, 287.0));
        let sx = sheet_x as f32 * gs + offset;
        let sy = sheet_y as f32 * gs;
        if let Some(sheet) = &self.sheet {
            sheet.blit(
                frame,
                0,
                0,
                sheet.width,
                sheet.height,
                sx,
                sy,
                sheet.width as f32 * gs,
                sheet.height as f32 * gs,
            );
        }
        self.draw_songs(frame, gs, sx, sy, clock, result, font.as_deref_mut());
        self.draw_stickers(frame, gs, sx, sy, font.as_deref_mut());
        if let Some(item) = bar_item(&result.dan_exam_results) {
            self.draw_gauge_row(frame, gs, sx, sy, &item, ui, font.as_deref_mut());
        }
        self.draw_exam_grid(frame, gs, clock, sx, sy, result, ui, font.as_deref_mut());

        if let Some(font) = font {
            let hint = json_pair(d, "hint", (1880.0, 1040.0));
            text_right(
                frame,
                font,
                gs,
                texture::skin_string(
                    &self.strings,
                    "DAN_RESULTS_SUMMARY",
                    "Left / Right: summary",
                ),
                hint.0 as f32 * gs + offset,
                hint.1 as f32 * gs,
                json_f64(&self.layout["font_sizes"], "hint", 20.0) as f32,
                DanTextStyle::new(color(&self.layout["note_color"], 0xFF2C3A5C)).no_shadow(),
                &self.layout,
            );
        }
    }

    /// `songScroll`: past three songs a row every hold + move, on a loop.
    pub(crate) fn song_scroll(&self, clock: f64, songs: usize) -> f64 {
        let visible = json_i64(&self.details()["songs"], "visible", 3).max(1) as usize;
        if songs <= visible {
            return 0.0;
        }
        let scroll = &self.animation["songs_scroll"];
        let period =
            json_f64(scroll, "hold_ms", 1600.0) + json_f64(scroll, "move_ms", 400.0).max(1.0);
        let cycles = (clock / period).floor();
        let into = clock - cycles * period;
        let hold = json_f64(scroll, "hold_ms", 1600.0);
        let k = if into < hold {
            0.0
        } else {
            ease_in_out((into - hold) / json_f64(scroll, "move_ms", 400.0).max(1.0))
        };
        ((cycles + k) % songs as f64 + songs as f64) % songs as f64
    }

    /// `drawSongs`: the song rows inside the sheet's clip band, scrolled on a loop.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_songs(
        &self,
        frame: &mut Frame,
        gs: f32,
        sx: f32,
        sy: f32,
        clock: f64,
        result: &PlayResultTja,
        mut font: Option<&mut GlyphFont>,
    ) {
        let Some(sheet) = &self.sheet else { return };
        let settings = &self.details()["songs"];
        let songs = &result.dan_song_results;
        let count = songs.len();
        if count == 0 {
            return;
        }
        let pitch = json_f64(settings, "pitch", 100.0) as f32;
        let song_x = sx + json_f64(settings, "x", 49.0) as f32 * gs;
        let song_y = sy + json_f64(settings, "y", 38.0) as f32 * gs;
        let clip = json_rect(settings, "clip", [33.0, 301.0, 0.0, 0.0]);
        let clip_top = sy + clip[0] as f32 * gs;
        let clip_height = clip[1] as f32 * gs;
        let clip_bottom = clip_top + clip_height;
        let scroll = self.song_scroll(clock, count);
        frame.set_clip(sx, clip_top, sheet.width as f32 * gs, clip_height);
        for (index, song) in songs.iter().enumerate() {
            let row = (index as f64 - scroll).rem_euclid(count as f64);
            for offset in [row, row - count as f64] {
                let y = song_y + offset as f32 * pitch * gs;
                let bar_height = self.song.as_ref().map_or(95.0, |bar| bar.height as f32) * gs;
                if y + bar_height > clip_top && y < clip_bottom {
                    self.draw_song_row(
                        frame,
                        gs,
                        index,
                        song,
                        song_x,
                        y,
                        result,
                        font.as_deref_mut(),
                    );
                }
            }
        }
        frame.clear_clip();
    }

    /// `drawSongRow`: one song as the dan select lists it, with its counts.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_song_row(
        &self,
        frame: &mut Frame,
        gs: f32,
        index: usize,
        song: &tja_core::DanSongResult,
        x: f32,
        y: f32,
        result: &PlayResultTja,
        font: Option<&mut GlyphFont>,
    ) {
        let d = self.details();
        let b = &d["song_bar"];
        let ink = color(&self.layout["ink_color"], 0xFF3C2820);
        let dim = color(&self.layout["dim_ink_color"], 0xFF78645A);
        if let Some(bar) = &self.song {
            bar.blit(
                frame,
                0,
                0,
                bar.width,
                bar.height,
                x,
                y,
                bar.width as f32 * gs,
                bar.height as f32 * gs,
            );
        }
        let stamp = stamp_color(&self.layout, index);
        let shade = stamp_shade(&self.layout, index);
        if let Some(nb) = &self.song_nb {
            nb.blit_tinted(
                frame,
                0,
                0,
                nb.width,
                nb.height,
                x,
                y,
                nb.width as f32 * gs,
                nb.height as f32 * gs,
                stamp,
            );
        }
        let difficulty = song.difficulty.clamp(0, 4) as usize;
        if let Some(diff) = self.diff.get(difficulty).and_then(Option::as_ref) {
            let (dx, dy) = json_pair(b, "diff", (94.0, 0.0));
            diff.blit(
                frame,
                0,
                0,
                diff.width,
                diff.height,
                x + dx as f32 * gs,
                y + dy as f32 * gs,
                diff.width as f32 * gs,
                diff.height as f32 * gs,
            );
        }
        let Some(font) = font else {
            return;
        };
        let (nb_x, nb_y) = json_pair(b, "nb_text", (46.0, 49.0));
        text_center(
            frame,
            font,
            gs,
            &ordinal(index + 1),
            x + nb_x as f32 * gs,
            y + nb_y as f32 * gs,
            json_f64(&self.layout["font_sizes"], "ordinal", 26.0) as f32,
            DanTextStyle::new(0xFFFF_FFFF).max_width(80.0).shadow(
                json_f64(&self.layout, "shadow_px", 2.0) as f32,
                shade,
                1.0,
            ),
            &self.layout,
        );
        // The level as the dan select draws it: white with the difficulty's
        // edge, a plus level's "+" over the last digit's top-right corner.
        let (level_x, level_y) = json_pair(b, "level", (156.0, 74.0));
        let plus = song.level_is_plus();
        let plus_settings = &b["level_plus"];
        let shift = if plus {
            json_f64(plus_settings, "shift", -2.0) as f32
        } else {
            0.0
        };
        let level_x = x + (level_x as f32 + shift) * gs;
        let level_y = y + level_y as f32 * gs;
        let level_size =
            open_taiko_text_size(json_f64(&self.layout["font_sizes"], "level", 22.0) as f32) * gs;
        let outline = self.layout["diff_colors"]["list"]
            .get(difficulty)
            .map_or(0xFF00_0064, |value| color(value, 0xFF00_0064));
        let level_text = song.level.to_string();
        let level_width = draw_level_text(
            font,
            frame,
            &level_text,
            level_x,
            level_y,
            level_size,
            json_f64(b, "level_max_width", 80.0) as f32,
            outline,
            gs,
        );
        if plus {
            let dx = json_f64(plus_settings, "dx", -1.0) as f32;
            let dy = json_f64(plus_settings, "dy", -8.0) as f32;
            draw_level_text(
                font,
                frame,
                "+",
                level_x + level_width / 2.0 - 25.0 * gs + dx * gs,
                level_y + dy * gs,
                open_taiko_text_size(
                    json_f64(&self.layout["font_sizes"], "level_plus", 14.0) as f32
                ) * gs,
                json_f64(b, "level_max_width", 80.0) as f32,
                outline,
                gs,
            );
        }
        let title_x = json_pair(b, "title", (250.0, 32.0)).0 as f32;
        let (title_y, count_y) = (
            json_pair(b, "title", (250.0, 32.0)).1 as f32,
            json_f64(b, "count_y", 49.0) as f32,
        );
        let text_right = json_f64(b, "text_right", 719.0) as f32;
        let line_width = text_right - title_x;
        let title_size = json_f64(&self.layout["font_sizes"], "song_title", 30.0) as f32;
        if song.subtitle.is_empty() {
            text_left(
                frame,
                font,
                gs,
                &song.title,
                x + title_x * gs,
                y + count_y * gs,
                title_size,
                DanTextStyle::new(ink).no_shadow().max_width(line_width),
                &self.layout,
            );
        } else {
            text_left(
                frame,
                font,
                gs,
                &song.title,
                x + title_x * gs,
                y + title_y * gs,
                title_size,
                DanTextStyle::new(ink).no_shadow().max_width(line_width),
                &self.layout,
            );
            let (sub_x, sub_y) = json_pair(b, "sub", (250.0, 70.0));
            text_left(
                frame,
                font,
                gs,
                &song.subtitle,
                x + sub_x as f32 * gs,
                y + sub_y as f32 * gs,
                json_f64(&self.layout["font_sizes"], "song_sub", 19.0) as f32,
                DanTextStyle::new(dim)
                    .no_shadow()
                    .max_width(text_right - sub_x as f32),
                &self.layout,
            );
        }
        let reached = result.dan_failed_segment < 0 || index <= result.dan_failed_segment as usize;
        let counts = [song.perfect, song.good, song.bad, song.roll_hits];
        let columns = b["columns"].as_array().cloned().unwrap_or_default();
        let column_width = json_f64(b, "column_width", 92.0) as f32;
        let separator = &b["separator"];
        for (column, count) in columns.iter().zip(counts) {
            let cx = x + column.as_f64().unwrap_or(0.0) as f32 * gs;
            if let Some(body) = &self.fill_body {
                let sep_w = json_f64(separator, "width", 3.0) as f32;
                let sep_h = json_f64(separator, "height", 66.0) as f32;
                // `SetScale(sep.width / body.Width, sep.height / (body.Height - 4))`
                // stretched over the full body and centred on the column edge.
                let drawn_h = body.height as f32 * sep_h / (body.height.max(4) as f32 - 4.0);
                body.blit_tinted_with_opacity(
                    frame,
                    0,
                    0,
                    body.width,
                    body.height,
                    cx - (column_width / 2.0 + sep_w / 2.0) * gs,
                    y + (count_y - drawn_h / 2.0) * gs,
                    sep_w * gs,
                    drawn_h * gs,
                    json_f64(separator, "opacity", 0.6) as f32,
                    color(&separator["color"], 0xFF96_8276),
                );
            }
            text_center(
                frame,
                font,
                gs,
                &if reached {
                    count.to_string()
                } else {
                    "--".into()
                },
                cx,
                y + count_y * gs,
                json_f64(&self.layout["font_sizes"], "count", 26.0) as f32,
                DanTextStyle::new(if reached { ink } else { dim })
                    .no_shadow()
                    .max_width(column_width - 12.0),
                &self.layout,
            );
        }
    }
}
