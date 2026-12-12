use super::*;

impl ModernDanSkin {
    /// Grade screen player nameplate from Modules/ROActivities/nameplate.
    /// Before the title moment it shows the previous (empty) dan, as do the
    /// module's Draw(4, ...) call and then Draw(0, ...) for the new grade.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_grade_nameplate(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        grade_at: f64,
        title: &str,
        result: &PlayResultTja,
        ui: &DanResultUi,
        font: Option<&mut GlyphFont>,
    ) {
        let g = self.grade();
        let a = self.grade_animation();
        let jump = self.grade_jump_at(ui, grade_at, title);
        if clock < jump {
            return;
        }
        let plate_delay = json_f64(a, "plate_delay", 90.0);
        let jump_ms = json_f64(a, "jump_ms", 650.0).max(1.0);
        let kp = ((clock - jump - plate_delay) / jump_ms).clamp(0.0, 1.0);
        let opacity = (kp * 4.0).clamp(0.0, 1.0) as f32;
        if opacity <= 0.0 {
            return;
        }
        let dy = (1.0 - ease_out_back(kp, json_f64(a, "overshoot", 1.6)))
            * json_f64(g, "jump_from_px", 720.0);
        let (plate_x, plate_y) = json_pair(g, "nameplate", (795.0, 812.0));
        let x = plate_x as f32 * gs;
        let y = (plate_y + dy) as f32 * gs;
        let offset_x = json_f64(&self.nameplate_layout["title_plate"], "offset_x", -3.0) as f32;
        let offset_y = json_f64(&self.nameplate_layout["title_plate"], "offset_y", -3.0) as f32;
        let blit = |frame: &mut Frame, texture: &Texture| {
            texture.blit_with_opacity(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x,
                y,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
                opacity,
            );
        };
        if let Some(base) = &self.nameplate_base {
            blit(frame, base);
        }
        // Nameplate mode 4: the player's own title stays, the dan is overridden.
        if let Some(title_plate) = &self.nameplate_title {
            title_plate.blit_with_opacity(
                frame,
                0,
                0,
                title_plate.width,
                title_plate.height,
                x + offset_x * gs,
                y + offset_y * gs,
                title_plate.width as f32 * gs,
                title_plate.height as f32 * gs,
                opacity,
            );
        }
        let show_dan = clock >= self.grade_title_at(ui, grade_at, title);
        // Before the title moment the plate still shows the dan the player had;
        // after it the save's new dan (the result's clear tier).
        let previous = ui.previous_dan.clone().unwrap_or_default();
        let tier = if show_dan {
            Self::grade_tier(result)
        } else {
            previous.tier.min(2) as usize
        };
        if let Some(dan_base) = &self.nameplate_dan_base {
            blit(frame, dan_base);
        }
        if let Some(gradation) = self
            .nameplate_dan_gradation
            .get(tier)
            .and_then(Option::as_ref)
        {
            blit(frame, gradation);
        }
        if let Some(player) = &self.nameplate_player {
            blit(frame, player);
        }
        let Some(font) = font else {
            return;
        };
        let title_text = crate::nameplate::current_player_title();
        if !title_text.is_empty() {
            let text_title = &self.nameplate_layout["text_title"];
            draw_plate_text_outlined(
                PlateText {
                    font,
                    frame,
                    text: &title_text,
                    x: x / gs + json_f64(text_title, "offset_x", 186.0) as f32,
                    y: y / gs + json_f64(text_title, "offset_y", 35.0) as f32,
                    size: json_f64(&self.nameplate_layout["font_title"], "size", 16.0) as f32,
                    max_width: json_f64(&self.nameplate_layout["font_title"], "max_size", 240.0)
                        as f32,
                    opacity,
                    gs,
                },
                0xFF00_0000,
                false,
            );
        }
        let text_dan = &self.nameplate_layout["text_dan"];
        let dan_x = x / gs + json_f64(text_dan, "offset_x", 103.0) as f32;
        let dan_y = y / gs + json_f64(text_dan, "offset_y", 68.0) as f32;
        let dan_size = json_f64(&self.nameplate_layout["font_dan"], "size", 18.0) as f32;
        let dan_max = json_f64(&self.nameplate_layout["font_dan"], "max_size", 100.0) as f32;
        if show_dan {
            draw_plate_text(
                PlateText {
                    font,
                    frame,
                    text: title,
                    x: dan_x,
                    y: dan_y,
                    size: dan_size,
                    max_width: dan_max,
                    opacity,
                    gs,
                },
                0xFFFF_FFFF,
            );
        } else if !previous.title.is_empty() {
            // The old dan is gold-tagged when it was a gold clear:
            // `<g.#FFE34A.#EA9622>`.
            if previous.gold {
                draw_plate_text_gradient(
                    PlateText {
                        font,
                        frame,
                        text: &previous.title,
                        x: dan_x,
                        y: dan_y,
                        size: dan_size,
                        max_width: dan_max,
                        opacity,
                        gs,
                    },
                    0xFFFF_E34A,
                    0xFFEA_9622,
                );
            } else {
                draw_plate_text(
                    PlateText {
                        font,
                        frame,
                        text: &previous.title,
                        x: dan_x,
                        y: dan_y,
                        size: dan_size,
                        max_width: dan_max,
                        opacity,
                        gs,
                    },
                    0xFFFF_FFFF,
                );
            }
        }
        let name = current_player_name();
        if show_dan {
            let text_name = &self.nameplate_layout["text_name_full"];
            draw_plate_text(
                PlateText {
                    font,
                    frame,
                    text: &name,
                    x: x / gs + json_f64(text_name, "offset_x", 226.0) as f32,
                    y: y / gs + json_f64(text_name, "offset_y", 68.0) as f32,
                    size: json_f64(&self.nameplate_layout["font_name_full"], "size", 18.0) as f32,
                    max_width: json_f64(&self.nameplate_layout["font_name_full"], "max_size", 180.0)
                        as f32,
                    opacity,
                    gs,
                },
                0xFFFF_FFFF,
            );
        } else {
            let text_name = &self.nameplate_layout["text_name_withtitle"];
            draw_plate_text(
                PlateText {
                    font,
                    frame,
                    text: &name,
                    x: x / gs + json_f64(text_name, "offset_x", 199.0) as f32,
                    y: y / gs + json_f64(text_name, "offset_y", 68.0) as f32,
                    size: json_f64(&self.nameplate_layout["font_name_withtitle"], "size", 18.0)
                        as f32,
                    max_width: json_f64(
                        &self.nameplate_layout["font_name_withtitle"],
                        "max_size",
                        240.0,
                    ) as f32,
                    opacity,
                    gs,
                },
                0xFFFF_FFFF,
            );
        }
    }

    /// The flare/pop and twinkles at the new dan text on the nameplate.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_grade_title_effects(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        grade_at: f64,
        skip_ms: Option<f64>,
        title: &str,
        _result: &PlayResultTja,
    ) {
        let jump = Self::grade_jump_with_skip(self.grade_jump_ms(grade_at, title), skip_ms);
        let g = self.grade_animation();
        let title_at = jump + json_f64(g, "jump_ms", 650.0) + json_f64(g, "title_delay", 650.0);
        let since = clock - title_at;
        if since < 0.0 {
            return;
        }
        let g = self.grade();
        let a = self.grade_animation();
        let (plate_x, plate_y) = json_pair(g, "nameplate", (795.0, 812.0));
        let (text_x, text_y) = json_pair(g, "dan_text", (103.0, 68.0));
        let x = (plate_x + text_x) as f32 * gs;
        let y = (plate_y + text_y) as f32 * gs;
        let f = since / 350.0;
        if f < 1.0 {
            if let Some(glow) = &self.glow {
                put_sprite(
                    frame,
                    glow,
                    x,
                    y,
                    (0.5 + 0.8 * f) as f32,
                    (1.0 - f) as f32,
                    0.0,
                    None,
                    BlendMode::Add,
                );
            }
        }
        let white = 0xFFFFFFFF;
        draw_burst(
            frame,
            self.flare.as_ref(),
            self.glitter.as_ref(),
            x,
            y,
            since,
            1.0,
            0.3,
            0.45,
            white,
            a,
        );
        draw_twinkles(
            frame,
            self.glitter.as_ref(),
            x,
            y,
            since,
            json_i64(a, "twinkle_count", 6),
            28.0,
            50.0,
            0.6,
            1.0,
            0.5,
            white,
            a,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_grade(
        &self,
        frame: &mut Frame,
        gs: f32,
        clock: f64,
        grade_at: f64,
        skip_ms: Option<f64>,
        result: &PlayResultTja,
        title: &str,
        font: Option<&mut GlyphFont>,
    ) {
        let g = self.grade();
        let a = self.grade_animation();
        let tier = Self::grade_tier(result);
        let glow_at = json_f64(a, "glow_at", 100.0);
        let glow_ms = json_f64(a, "glow_ms", 550.0).max(1.0);
        // jumpNow() re-arms the light (`grade.glow = min(grade.glow, clock)`).
        let glow_start = match skip_ms {
            Some(skip) => (grade_at + glow_at).min(skip),
            None => grade_at + glow_at,
        };
        // drawBackground (Script.lua:786-798): `since = clock - grade.glow`,
        // the background and light fade in with `easeOut(since / glow_ms)` and
        // the plate turns by the absolute clock, not by `since`.
        if let Some(since) = grade_light_since(clock, glow_start) {
            let light = ease_out((since / glow_ms).clamp(0.0, 1.0)) as f32;
            if let Some(back) = self.back.get(tier).and_then(Option::as_ref) {
                let scale = json_f64(&g["background"], "scale", 2.2) as f32;
                let angle = grade_back_rotation(clock, json_f64(a, "back_deg_per_ms", 0.004));
                back.blit_rotated_with_opacity_tint_blend(
                    frame,
                    0,
                    0,
                    back.width,
                    back.height,
                    960.0 * gs,
                    540.0 * gs,
                    back.width as f32 * scale * gs,
                    back.height as f32 * scale * gs,
                    angle,
                    light,
                    None,
                    BlendMode::Normal,
                );
            }
            let (glow_x, glow_y) = json_pair(&g["background"], "glow", (960.0, 270.0));
            let glow_scale = json_f64(&g["background"], "glow_scale", 2.6) as f32;
            let glow_opacity = json_f64(&g["background"], "glow_opacity", 0.35) as f32;
            let pulse = 1.0
                + 0.05
                    * (clock * json_f64(&self.animation, "twinkle_rad_per_ms", 0.004)).sin() as f32;
            if let Some(glow) = &self.glow {
                put_sprite(
                    frame,
                    glow,
                    glow_x as f32 * gs,
                    glow_y as f32 * gs,
                    glow_scale * pulse * gs,
                    glow_opacity * light,
                    0.0,
                    None,
                    BlendMode::Add,
                );
                // The light floods in behind a flash that expands and fades.
                let flash = (since / json_f64(a, "flash_ms", 700.0)).max(0.0);
                if flash < 1.0 {
                    let from = json_f64(&g["background"], "flash_from", 1.0);
                    let to = json_f64(&g["background"], "flash_to", 9.0);
                    put_sprite(
                        frame,
                        glow,
                        glow_x as f32 * gs,
                        glow_y as f32 * gs,
                        (from + (to - from) * ease_out(flash)) as f32 * gs,
                        (1.0 - flash * flash) as f32,
                        0.0,
                        None,
                        BlendMode::Add,
                    );
                }
            }
        }
        let chars = grade_characters(title);
        // jumpNow(): kanji still to come never show (`grade.kanji[i] = math.huge`).
        let times: Vec<f64> = self
            .grade_times(grade_at, title)
            .into_iter()
            .map(|start| match skip_ms {
                Some(skip) if start > skip => f64::INFINITY,
                _ => start,
            })
            .collect();
        let kanji = &g["kanji"];
        let slam_ms = json_f64(a, "slam_ms", 200.0).max(1.0);
        let shake_ms = json_f64(a, "shake_ms", 380.0);
        let shake_px = json_f64(a, "shake_px", 22.0);
        let (mut shake_x, mut shake_y) = (0.0, 0.0);
        for (index, start) in times.iter().enumerate() {
            let u = clock - start - slam_ms;
            if (0.0..shake_ms).contains(&u) {
                let k = 1.0 - u / shake_ms;
                let amount = shake_px * k * k;
                shake_x += amount * (u * 0.11 + index as f64).sin();
                shake_y += amount * (u * 0.137 + index as f64 * 2.0).cos();
            }
        }
        let fade_ms = json_f64(a, "fade_ms", 450.0).max(1.0);
        // jumpNow() pulls the fade-out forward (`grade.fade = min(grade.fade, clock)`).
        let mut fade_start =
            self.grade_jump_ms(grade_at, title) - fade_ms - json_f64(a, "jump_delay", 100.0);
        if let Some(skip) = skip_ms {
            fade_start = fade_start.min(skip);
        }
        let fade = 1.0 - ((clock - fade_start) / fade_ms).clamp(0.0, 1.0);
        let gold = result.dan_overall_status == Some(DanExamStatus::BetterSuccess);
        let palette = &g["kanji_colors"][if gold { "gold" } else { "red" }];
        let outline = color_value(&palette["outline"], 0xFF42060A);
        let ring = color_value(&palette["ring"], 0xFFFFFBF4);
        let rim = color_value(&palette["rim"], 0xFF8C1018);
        let accent = color_value(&palette["accent"], 0xFFE83430);
        let shadow = color_value(&g["kanji_shadow_color"], 0xFF0A0A1E);
        let base_y = json_f64(kanji, "y", 270.0);
        let pitch = json_f64(kanji, "pitch", 360.0);
        let glow_kanji = json_f64(kanji, "glow_scale", 2.4) as f32;
        let (shadow_x, shadow_y) = json_pair(kanji, "shadow", (7.0, 10.0));
        if let Some(font) = font {
            for (index, ch) in chars.iter().enumerate() {
                let Some(start) = times.get(index).copied() else {
                    break;
                };
                if clock < start {
                    continue;
                }
                let progress = ((clock - start) / slam_ms).clamp(0.0, 1.0);
                let scale = (json_f64(a, "slam_from", 2.4)
                    + (1.0 - json_f64(a, "slam_from", 2.4)) * progress * progress)
                    as f32;
                let slam_age = clock - start - slam_ms;
                let bob = if slam_age > 0.0 {
                    json_f64(kanji, "bob_px", 5.0)
                        * (slam_age * json_f64(&self.animation, "twinkle_rad_per_ms", 0.004) * 0.5)
                            .sin()
                } else {
                    0.0
                };
                let x = 960.0 + (index as f64 - (chars.len() as f64 - 1.0) / 2.0) * pitch + shake_x;
                let y = base_y - bob + shake_y;
                let opacity = (progress * 2.5).clamp(0.0, 1.0) * fade;
                if opacity <= 0.0 {
                    continue;
                }
                if slam_age >= 0.0 {
                    if let Some(glow) = &self.glow {
                        put_sprite(
                            frame,
                            glow,
                            x as f32 * gs,
                            y as f32 * gs,
                            glow_kanji * ease_out(slam_age / 300.0) as f32 * gs,
                            0.45 * fade as f32,
                            0.0,
                            None,
                            BlendMode::Add,
                        );
                    }
                }
                let text = ch.to_string();
                // CreateGlyphCached(200) → TextSize 200 pt * 1.3, its box centred on (x, y + nudge).
                let base = open_taiko_text_size(200.0);
                let text_size = base * scale * gs;
                let width = font.measure_text(&text, text_size);
                let box_height = (font.body_height(base).ceil() + 25.0) * scale * gs;
                let nudge = 11.0 * scale * gs;
                let top = y as f32 * gs + nudge - box_height / 2.0;
                let left = x as f32 * gs - width / 2.0;
                let alpha = opacity as f32;
                font.draw_text(
                    frame,
                    &text,
                    left + shadow_x as f32 * scale * gs,
                    top + shadow_y as f32 * scale * gs,
                    text_size,
                    with_alpha(shadow, alpha * 0.5),
                );
                // results_dan copies the glyph round the rim: a dark outline
                // (16), a light ring (16) and a thin rim (12), then the
                // gradient fill on top.
                let ring_px =
                    |key: &str, default: f64| json_f64(kanji, key, default) as f32 * scale * gs;
                for (radius, copies, color) in [
                    (ring_px("outline_px", 16.0), 16, outline),
                    (ring_px("ring_px", 10.0), 16, ring),
                    (ring_px("rim_px", 4.0), 12, rim),
                ] {
                    for copy in 0..copies {
                        let angle = copy as f32 * std::f32::consts::TAU / copies as f32;
                        let (sx, sy) = (angle.cos() * radius, angle.sin() * radius);
                        font.draw_text(
                            frame,
                            &text,
                            left + sx,
                            top + sy,
                            text_size,
                            with_alpha(color, alpha),
                        );
                    }
                }
                let top_fill = color_value(&palette["fill"][0], 0xFFFF6E5A);
                let bottom_fill = color_value(&palette["fill"][1], 0xFFC8141E);
                font.draw_gradient_text(
                    frame,
                    &text,
                    left,
                    top,
                    text_size,
                    with_alpha(top_fill, alpha),
                    with_alpha(bottom_fill, alpha),
                );
                if slam_age >= 0.0 {
                    draw_burst(
                        frame,
                        self.flare.as_ref(),
                        self.glitter.as_ref(),
                        x as f32 * gs,
                        y as f32 * gs,
                        slam_age,
                        fade as f32,
                        index as f64,
                        1.0,
                        accent,
                        a,
                    );
                    draw_twinkles(
                        frame,
                        self.glitter.as_ref(),
                        x as f32 * gs,
                        y as f32 * gs,
                        slam_age,
                        json_i64(a, "twinkle_count", 6),
                        110.0,
                        60.0,
                        0.9,
                        fade as f32,
                        index as f64 * 0.37,
                        accent,
                        a,
                    );
                }
            }
            let scroll = &g["scroll"];
            let last = times.last().copied().unwrap_or(grade_at);
            let rise_start = last + slam_ms + json_f64(a, "scroll_delay", 450.0);
            let rise_ms = json_f64(a, "rise_ms", 500.0).max(1.0);
            let k = ((clock - rise_start) / rise_ms).clamp(0.0, 1.0);
            let rise_y = 1080.0
                - (1080.0 - json_f64(scroll, "y", 565.0))
                    * (1.0 + 2.1 * (k - 1.0).powi(3) + 1.1 * (k - 1.0).powi(2));
            // jumpNow() hides a scroll that had not started (`grade.rise = math.huge`).
            let scroll_shown = skip_ms.is_none_or(|skip| rise_start <= skip);
            if let Some(scroll_texture) = self
                .scroll_gold
                .get(tier)
                .filter(|_| gold)
                .and_then(Option::as_ref)
                .or_else(|| self.scroll.get(tier).and_then(Option::as_ref))
            {
                if fade > 0.0 && scroll_shown {
                    let left = json_f64(scroll, "x", 232.0) as f32 * gs + shake_x as f32 * gs;
                    let y = (rise_y + shake_y) as f32 * gs;
                    let u = ease_in_out(
                        ((clock - rise_start - rise_ms) / json_f64(a, "unroll_ms", 450.0))
                            .clamp(0.0, 1.0),
                    ) as f32;
                    let roller_w = self
                        .roller
                        .as_ref()
                        .map_or(131.0, |texture| texture.width as f32);
                    let rx = left + (scroll_texture.width as f32 - roller_w) * (1.0 - u);
                    let visible = (scroll_texture.width as f32 - (rx - left)).max(0.0);
                    if u > 0.0 {
                        scroll_texture.blit_with_opacity(
                            frame,
                            (rx - left) as usize,
                            0,
                            visible as usize,
                            scroll_texture.height,
                            rx,
                            y,
                            visible * gs,
                            scroll_texture.height as f32 * gs,
                            fade as f32,
                        );
                    }
                    if let Some(roller) = &self.roller {
                        roller.blit_with_opacity(
                            frame,
                            0,
                            0,
                            roller.width,
                            roller.height,
                            rx,
                            y,
                            roller.width as f32 * gs,
                            roller.height as f32 * gs,
                            fade as f32,
                        );
                    }
                }
            }
        }
    }
}

pub(crate) fn draw_progress(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Scale a colour's alpha by `opacity`, keeping its RGB.
pub(crate) fn with_alpha(color: u32, opacity: f32) -> u32 {
    let alpha = ((color >> 24) & 0xFF) as f32 * opacity.clamp(0.0, 1.0);
    (color & 0x00FF_FFFF) | (((alpha.round() as u32).min(255)) << 24)
}
