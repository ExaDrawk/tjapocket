use super::*;

impl ModernDanSkin {
    /// The ticket's score and six counts, positioned from the module's layout.json.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_ticket_text(
        &self,
        frame: &mut Frame,
        font: &mut GlyphFont,
        gs: f32,
        x: f32,
        y: f32,
        scale: f32,
        opacity: f32,
        offset: f32,
        result: &PlayResultTja,
    ) {
        let ticket = &self.layout["ticket"];
        let ink = color(&self.layout["ticket_ink_color"], 0xFF344460);
        let score = &ticket["score"];
        let score_x = x + json_f64(score, "x", 243.0) as f32 * scale;
        let score_y = y + json_f64(score, "y", 100.0) as f32 * scale;
        let max_width = json_f64(score, "max_width", 400.0) as f32 * scale;
        let style = |max_w| {
            DanTextStyle::new(ink)
                .scale(scale)
                .opacity(opacity)
                .no_shadow()
                .max_width(max_w)
        };
        text_center(
            frame,
            font,
            gs,
            &result.score.to_string(),
            score_x * gs + offset,
            score_y * gs,
            json_f64(&self.layout["font_sizes"], "ticket_score", 52.0) as f32,
            style(max_width),
            &self.layout,
        );
        let right = ticket["count_right"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let rows = ticket["count_rows"].as_array().cloned().unwrap_or_default();
        let counts = [
            result.perfect,
            result.good,
            result.bad,
            result.roll_hits,
            result.max_combo,
            result.perfect + result.good + result.roll_hits,
        ];
        for (index, value) in counts.iter().enumerate() {
            let column = usize::from(index >= 3);
            let row = index % 3;
            let Some(right_x) = right.get(column).and_then(Value::as_f64) else {
                continue;
            };
            let Some(row_y) = rows.get(row).and_then(Value::as_f64) else {
                continue;
            };
            text_right(
                frame,
                font,
                gs,
                &value.to_string(),
                (x + right_x as f32 * scale) * gs + offset,
                (y + row_y as f32 * scale) * gs,
                json_f64(&self.layout["font_sizes"], "ticket_count", 34.0) as f32,
                style(0.0),
                &self.layout,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_ticket(
        &self,
        frame: &mut Frame,
        font: Option<&mut GlyphFont>,
        gs: f32,
        x: f32,
        y: f32,
        scale: f32,
        opacity: f32,
        offset: f32,
        result: &PlayResultTja,
    ) {
        let Some(ticket) = &self.ticket else { return };
        let rect = json_rect(
            &self.layout["ticket"],
            "rect",
            [443.0, 128.0, 1443.0, 254.0],
        );
        frame.with_opacity(opacity, |frame| {
            ticket.blit_linear(
                frame,
                rect[0] as usize,
                rect[1] as usize,
                rect[2] as usize,
                rect[3] as usize,
                x * gs + offset,
                y * gs,
                rect[2] as f32 * scale * gs,
                rect[3] as f32 * scale * gs,
            );
        });
        if let Some(font) = font {
            self.draw_ticket_text(frame, font, gs, x, y, scale, opacity, offset, result);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_verdict(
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
        let v = self.verdict();
        let a = self.verdict_animation();
        let (plate_x, plate_y) = json_pair(v, "plate", (290.0, 410.0));
        let plate_rise = 1.0
            - ease_out_back(
                (clock / json_f64(a, "plate_ms", 450.0)).clamp(0.0, 1.0),
                1.2,
            );
        let plate_y =
            plate_y as f32 + plate_rise as f32 * json_f64(a, "plate_from_px", -700.0) as f32;
        self.draw_plate(
            frame,
            gs,
            (plate_x as f32 + offset / gs, plate_y),
            title,
            font.as_deref_mut(),
            clock,
            1.0,
            dan_plate_tick(result),
        );

        if self.ticket.is_some() {
            let times = &v["ticket"];
            let rect = json_rect(
                &self.layout["ticket"],
                "rect",
                [443.0, 128.0, 1443.0, 254.0],
            );
            let scale = json_f64(times, "scale", 0.86);
            let tx = json_f64(times, "x", 1190.0) - rect[2] * scale / 2.0;
            let ty = json_f64(times, "y", 400.0);
            let appear = ease_out(
                ((clock - json_f64(a, "ticket_at", 200.0)) / json_f64(a, "ticket_ms", 450.0))
                    .clamp(0.0, 1.0),
            );
            let slide = (1.0 - appear) * json_f64(a, "ticket_from_px", 1100.0);
            self.draw_ticket(
                frame,
                font.as_deref_mut(),
                gs,
                (tx + slide) as f32,
                ty as f32,
                scale as f32,
                (appear * 1.5).min(1.0) as f32,
                offset,
                result,
            );
            self.draw_best(
                frame,
                font.as_deref_mut(),
                gs,
                tx as f32 + json_f64(&v["best"], "dx", 30.0) as f32 + offset / gs,
                json_f64(&v["best"], "y", 652.0) as f32,
                clock,
                ui,
                result,
            );
        }

        let grouped = grouped_exams(&result.dan_exam_results, result.dan_song_reached);
        let n = grouped.len();
        let stamp = &v["stamp"];
        let stamp_x = json_f64(stamp, "x", 1190.0) as f32 * gs + offset;
        let stamp_y = json_f64(stamp, "y", 215.0) as f32 * gs;
        let stamp_scale = json_f64(stamp, "scale", 0.72) as f32;
        let timeline_stamp = stamp_at_ms(a, n);
        if clock >= timeline_stamp {
            let progress =
                ((clock - timeline_stamp) / json_f64(a, "stamp_ms", 260.0)).clamp(0.0, 1.0) as f32;
            let scale = stamp_scale
                * (json_f64(a, "stamp_from_scale", 1.9) as f32
                    + (1.0 - json_f64(a, "stamp_from_scale", 1.9) as f32)
                        * ease_out(progress as f64) as f32);
            let opacity = (progress * 2.0).clamp(0.0, 1.0);
            self.draw_rank(
                frame,
                gs,
                stamp_x,
                stamp_y,
                scale,
                opacity,
                result.dan_overall_status,
                result,
            );
        }

        // Exam tiles: up to four per row, centred, staggered from tiles_at.
        let tiles = &v["tiles"];
        let per_row = json_i64(tiles, "per_row", 4).max(1) as usize;
        let tile_layout = self.tile();
        let width = json_f64(tile_layout, "width", 220.0) as f32;
        let gap = json_f64(tiles, "gap", 18.0) as f32;
        let row_gap = json_f64(tiles, "row_gap", 20.0) as f32;
        let range_y = json_f64(tile_layout, "range_y", 63.0) as f32;
        let range_h = self
            .exam_range
            .as_ref()
            .map_or(62.0, |texture| texture.height as f32);
        let height = range_y + range_h;
        let base_x = json_f64(tiles, "x", 1190.0) as f32;
        let base_y = json_f64(tiles, "y", 690.0) as f32;
        for (index, group) in grouped.iter().enumerate() {
            let row = index / per_row;
            let first = row * per_row;
            let in_row = per_row.min(n.saturating_sub(first));
            let column = index - first;
            let x = base_x - (in_row as f32 * width + in_row.saturating_sub(1) as f32 * gap) / 2.0
                + column as f32 * (width + gap)
                + width / 2.0;
            let y = base_y + row as f32 * (height + row_gap) + height / 2.0;
            let start =
                json_f64(a, "tiles_at", 950.0) + index as f64 * json_f64(a, "tile_step", 110.0);
            if clock < start {
                continue;
            }
            let progress = ((clock - start) / json_f64(a, "tile_ms", 280.0)).clamp(0.0, 1.0);
            let scale = pop_scale(progress, json_f64(a, "overshoot", 1.15)) as f32;
            let opacity = (progress * 2.0).clamp(0.0, 1.0) as f32;
            self.draw_tile(
                frame,
                gs,
                clock,
                group,
                x * gs + offset,
                y * gs,
                scale,
                opacity,
                font.as_deref_mut(),
            );
        }
        let hint = json_pair(v, "hint", (1880.0, 1040.0));
        if let Some(font) = font {
            let visible = ((clock - self.timeline_done_ms(n)) / 400.0).clamp(0.0, 1.0) as f32;
            text_right(
                frame,
                font,
                gs,
                texture::skin_string(
                    &self.strings,
                    "DAN_RESULTS_DETAILS",
                    "Left / Right: details",
                ),
                hint.0 as f32 * gs + offset,
                hint.1 as f32 * gs,
                json_f64(&self.layout["font_sizes"], "hint", 20.0) as f32,
                DanTextStyle::new(color(&self.layout["note_color"], 0xFF2C3A5C))
                    .opacity(visible)
                    .no_shadow(),
                &self.layout,
            );
        }
    }

    /// `tagWidth`: the New best! label plus its horizontal padding.
    pub(crate) fn tag_width(&self, font: &GlyphFont) -> f32 {
        let pad = json_f64(&self.layout["tag"], "pad_x", 16.0) as f32;
        font.measure_text(
            texture::skin_string(&self.strings, "DAN_RESULTS_NEW_BEST", "New best!"),
            open_taiko_text_size(json_f64(&self.layout["font_sizes"], "tag", 19.0) as f32),
        ) + 2.0 * pad
    }

    /// `pill`: a rounded bar, a disc at each end and the body stretched between.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_pill(
        &self,
        frame: &mut Frame,
        gs: f32,
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        tint: u32,
        opacity: f32,
    ) {
        let (Some(end), Some(body)) = (&self.fill_end, &self.fill_body) else {
            return;
        };
        let half = ((w - h) / 2.0).max(0.0);
        if half > 0.0 {
            let body_h = body.height.max(4) - 4;
            // The module scales the *full* texture (transparent rows included),
            // so the drawn box is h * H / (H - 4) tall.
            let scale_y = h / body_h as f32;
            body.blit_tinted_with_opacity(
                frame,
                0,
                0,
                body.width,
                body.height,
                cx * gs - half * gs,
                cy * gs - body.height as f32 * scale_y * gs / 2.0,
                half * 2.0 * gs,
                body.height as f32 * scale_y * gs,
                opacity,
                tint,
            );
        }
        let s = h / (end.height.saturating_sub(4)).max(1) as f32;
        for direction in [-1.0f32, 1.0] {
            end.blit_tinted_with_opacity(
                frame,
                0,
                0,
                end.width,
                end.height,
                (cx + direction * half) * gs - end.width as f32 * s * gs / 2.0,
                cy * gs - end.height as f32 * s * gs / 2.0,
                end.width as f32 * s * gs,
                end.height as f32 * s * gs,
                opacity,
                tint,
            );
        }
    }

    /// `drawTag`: the gold pill, its rim, the label and the two sparkles.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_tag(
        &self,
        frame: &mut Frame,
        font: &mut GlyphFont,
        gs: f32,
        cx: f32,
        cy: f32,
        s: f32,
        opacity: f32,
        clock: f64,
    ) {
        let tag = &self.layout["tag"];
        let height = json_f64(tag, "height", 34.0) as f32;
        let rim = json_f64(tag, "rim", 3.0) as f32;
        let w = self.tag_width(font) * s;
        let h = height * s;
        self.draw_pill(
            frame,
            gs,
            cx,
            cy,
            w + 2.0 * rim * s,
            h + 2.0 * rim * s,
            color(&tag["rim_color"], 0xFFA8_6010),
            opacity,
        );
        self.draw_pill(
            frame,
            gs,
            cx,
            cy,
            w,
            h,
            color(&tag["fill_color"], 0xFFF4_B228),
            opacity,
        );
        text_center(
            frame,
            font,
            gs,
            texture::skin_string(&self.strings, "DAN_RESULTS_NEW_BEST", "New best!"),
            cx * gs,
            cy * gs,
            json_f64(&self.layout["font_sizes"], "tag", 19.0) as f32,
            DanTextStyle::new(color(&tag["text_color"], 0xFFFF_FFFF))
                .scale(s)
                .opacity(opacity)
                .shadow(
                    json_f64(&self.layout, "shadow_px", 2.0) as f32,
                    color(&tag["shadow_color"], 0xFF78_3E00),
                    json_f64(&self.layout, "shadow_opacity", 0.55) as f32,
                ),
            &self.layout,
        );
        let twinkle = 1.0
            + 0.25 * (clock * json_f64(&self.animation, "twinkle_rad_per_ms", 0.004)).sin() as f32;
        let dx = json_f64(tag, "sparkle_dx", 6.0) as f32;
        let dy = json_f64(tag, "sparkle_dy", 12.0) as f32;
        if let Some(sparkle) = &self.sparkle {
            put_sprite(
                frame,
                sparkle,
                (cx - w / 2.0 - dx * s) * gs,
                (cy - dy * s) * gs,
                s * twinkle * gs,
                opacity,
                0.0,
                None,
                BlendMode::Normal,
            );
            put_sprite(
                frame,
                sparkle,
                (cx + w / 2.0 + dx * s) * gs,
                (cy + dy * s) * gs,
                s * (2.0 - twinkle) * 0.8 * gs,
                opacity,
                20.0,
                None,
                BlendMode::Normal,
            );
        }
    }
}
