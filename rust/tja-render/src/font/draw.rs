use super::*;

impl super::GlyphFont {
    /// Draw `text` with its top edge anchored at `(x, y)`.
    pub fn draw_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
    ) {
        self.draw_text_layer(
            frame,
            text,
            x,
            y,
            size,
            TextFill::Solid(color),
            0,
            1024,
            false,
        );
    }

    /// Draw `text` filled with the vertical top→bottom gradient of
    /// OpenTaiko's `<g.#top.#bottom>` tag, over the line's ink box.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gradient_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        top: u32,
        bottom: u32,
    ) {
        self.draw_text_layer(
            frame,
            text,
            x,
            y,
            size,
            TextFill::Gradient(top, bottom),
            0,
            1024,
            false,
        );
    }

    /// Gradient fill with the skin's round edge stroke, the PC
    /// `DrawText(Gradation | Edge)` pass for one line.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gradient_outlined_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        top: u32,
        bottom: u32,
        outline: u32,
        radius: f32,
    ) {
        self.draw_styled_text(
            frame,
            text,
            x,
            y,
            size,
            TextFill::Gradient(top, bottom),
            Some((outline, radius)),
        );
    }

    /// One PC text token: an optional round edge stroke under a solid or
    /// gradient fill.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_styled_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: TextFill,
        outline: Option<(u32, f32)>,
    ) {
        let radius = outline
            .map(|(_, radius)| {
                if radius.is_finite() {
                    radius.clamp(0.0, size.max(1.0))
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        let radius_sixteenths = (radius * 16.0).round() as u32;
        if let (Some((color, _)), true) = (outline, radius_sixteenths > 0) {
            self.draw_text_layer(
                frame,
                text,
                x,
                y,
                size,
                TextFill::Solid(color),
                radius_sixteenths,
                1024,
                false,
            );
        }
        self.draw_text_layer(frame, text, x, y, size, fill, 0, 1024, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: u32,
        outline: u32,
        radius: f32,
    ) {
        self.draw_styled_text(
            frame,
            text,
            x,
            y,
            size,
            TextFill::Solid(fill),
            Some((outline, radius)),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text_fitted(
        &mut self,
        frame: &mut Frame,
        text: &str,
        center_x: f32,
        y: f32,
        size: f32,
        max_width: f32,
        fill: u32,
        outline: u32,
        radius: f32,
    ) {
        self.draw_outlined_text_fitted_anchored(
            frame, text, center_x, y, size, max_width, fill, outline, radius, 0.5,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text_fitted_anchored(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        max_width: f32,
        fill: u32,
        outline: u32,
        radius: f32,
        anchor: f32,
    ) {
        let width = self.measure_text(text, size);
        let radius = if radius.is_finite() {
            radius.clamp(0.0, size.max(1.0))
        } else {
            0.0
        };
        let scale = (max_width / (width + radius * 2.0)).clamp(1.0 / 1024.0, 1.0);
        let scale_key = (scale * 1024.0).floor() as u32;
        let left = x - width * scale_key as f32 / 1024.0 * anchor;
        self.draw_outlined_text_scaled(
            frame,
            text,
            left,
            y,
            size,
            scale_key as f32 / 1024.0,
            fill,
            outline,
            radius,
        );
    }

    /// Horizontal-only fitting; vertical glyph metrics and outline stay intact.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text_scaled(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        scale_x: f32,
        fill: u32,
        outline: u32,
        radius: f32,
    ) {
        self.draw_outlined_text_scaled_as(
            frame, text, x, y, size, scale_x, fill, outline, radius, false,
        );
    }

    /// The PC's whole-string text path: `LuaText` (`TEXT:Create` / `GetText`)
    /// bakes the line into one bitmap (`CFontRenderer.DrawText`) and draws that
    /// texture, so it composites the same glyph mask through
    /// [`string_texture_alpha`] instead of the per-glyph path's straight mask.
    /// Geometry, fitting and the edge stroke are identical.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_string_texture_text_scaled(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        scale_x: f32,
        fill: u32,
        outline: u32,
        radius: f32,
    ) {
        self.draw_outlined_text_scaled_as(
            frame, text, x, y, size, scale_x, fill, outline, radius, true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_outlined_text_scaled_as(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        scale_x: f32,
        fill: u32,
        outline: u32,
        radius: f32,
        string_texture: bool,
    ) {
        self.draw_fill_scaled(
            frame,
            text,
            x,
            y,
            size,
            scale_x,
            TextFill::Solid(fill),
            outline,
            radius,
            string_texture,
        );
    }

    /// A solid or gradient fill with the round edge stroke, at `scale_x` (the
    /// glyph path's squish).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_styled_text_scaled(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        scale_x: f32,
        fill: TextFill,
        outline: u32,
        radius: f32,
    ) {
        self.draw_fill_scaled(
            frame, text, x, y, size, scale_x, fill, outline, radius, false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_fill_scaled(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        scale_x: f32,
        fill: TextFill,
        outline: u32,
        radius: f32,
        string_texture: bool,
    ) {
        let radius = if radius.is_finite() {
            radius.clamp(0.0, size.max(1.0))
        } else {
            0.0
        };
        let scale_key = (scale_x.clamp(1.0 / 1024.0, 1.0) * 1024.0).floor() as u32;
        let radius_key = (radius * 16.0).round() as u32;
        if radius_key > 0 {
            // The stroke is the texture's outer edge, so the transfer lands on
            // it; the fill sits inside that opaque stroke, where the texture is
            // already opaque and the PC applies no transfer.
            self.draw_text_layer(
                frame,
                text,
                x,
                y,
                size,
                TextFill::Solid(outline),
                radius_key,
                scale_key,
                string_texture,
            );
        }
        let fill_transfer = string_texture && radius_key == 0;
        self.draw_text_layer(frame, text, x, y, size, fill, 0, scale_key, fill_transfer);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_layer(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: TextFill,
        radius_sixteenths: u32,
        scale_key: u32,
        string_texture: bool,
    ) {
        if frame.is_gpu() {
            self.draw_text_layer_gpu(
                frame,
                text,
                x,
                y,
                size,
                fill,
                radius_sixteenths,
                scale_key,
                string_texture,
            );
            // A pure GPU frame is complete; a tee frame also draws on the CPU.
            if !frame.rasterizes() {
                return;
            }
        }
        let (top, bottom) = match fill {
            TextFill::Solid(color) => (color, color),
            TextFill::Gradient(top, bottom) => (top, bottom),
        };
        let opacity = frame.draw_opacity();
        let top_alpha = ((top >> 24) & 0xFF) as f32 / 255.0 * opacity;
        let bottom_alpha = ((bottom >> 24) & 0xFF) as f32 / 255.0 * opacity;
        if top_alpha == 0.0 && bottom_alpha == 0.0 {
            return;
        }
        let gradient = matches!(fill, TextFill::Gradient(..));
        let mut pen_x = x;
        let size = Self::size_px(size);
        // OpenTaiko's <g> shader spans the line's ink box: from the ascent line
        // down `ceil(LineHeight)` px (the 25 px padding cancels out).
        let gradient_span = self.body_height(size).ceil().max(1.0);
        let (top_r, top_g, top_b) = (
            ((top >> 16) & 0xFF) as f32,
            ((top >> 8) & 0xFF) as f32,
            (top & 0xFF) as f32,
        );
        let (bottom_r, bottom_g, bottom_b) = (
            ((bottom >> 16) & 0xFF) as f32,
            ((bottom >> 8) & 0xFF) as f32,
            (bottom & 0xFF) as f32,
        );
        let red = (top >> 16) & 0xFF;
        let green = (top >> 8) & 0xFF;
        let blue = top & 0xFF;
        let opaque_color = 0xFF00_0000 | red << 16 | green << 8 | blue;
        // Coverage is a byte and a solid fill has one alpha scale, so the blend
        // inputs (8-bit alpha and the premultiplied source channels) depend only
        // on the coverage. Computing them once per text layer removes the float
        // math from every pixel; the expressions are exactly `blend`'s.
        let coverage_table: Option<[(u32, u32, u32, u32); 256]> = if gradient {
            None
        } else {
            let mut table = [(0u32, 0u32, 0u32, 0u32); 256];
            for (byte, entry) in table.iter_mut().enumerate() {
                let coverage = if string_texture {
                    string_texture_alpha(byte as u8) as f32 / 255.0
                } else {
                    byte as f32 / 255.0
                };
                let alpha = coverage * top_alpha;
                *entry = (
                    (alpha * 255.0 + 0.5).clamp(0.0, 255.0) as u32,
                    (red as f32 * alpha + 0.5) as u32,
                    (green as f32 * alpha + 0.5) as u32,
                    (blue as f32 * alpha + 0.5) as u32,
                );
            }
            Some(table)
        };
        let frame_width = frame.width as i64;
        let frame_height = frame.height as i64;
        // Cropped frames (gameplay lane bands) keep logical coordinates: a
        // logical position maps to frame pixel `position - origin`.
        let view_x = frame.origin_x.round();
        let view_y = frame.origin_y.round();
        let scale = scale_key as f32 / 1024.0;
        let mut previous: Option<char> = None;

        for ch in text.chars() {
            // OpenTaiko shapes with HarfBuzz FontKerning=1: the pen moves by
            // the pair's kern as well as the glyph advance.
            let kern = previous.map_or(0.0, |left| self.pair_kerning(left, ch, size) * scale);
            let glyph = self.ensure_glyph_layer(ch, size, radius_sixteenths, scale_key);
            // LuaGlyphText draws the baked bitmap (ascent line at its top, the
            // pen origin `margin` inside it) as a GL_LINEAR quad at the pen.
            // The horizontal squish stretches the quad, so the margin and the
            // quad width scale while the mask itself stays untouched.
            let mut dest_x = pen_x - glyph.margin * scale - view_x;
            let mut dest_y = y - view_y;
            if string_texture {
                // The PC's whole-string texture is blitted through 	2DDraw,
                // whose cast truncates: the quad sits on whole pixels and
                // samples 1:1 instead of being filtered.
                dest_x = dest_x.round();
                dest_y = dest_y.round();
            }
            let Some((ink_x0, ink_y0, ink_x1, ink_y1)) = glyph.ink else {
                pen_x += glyph.advance_width * scale + kern;
                previous = Some(ch);
                continue;
            };
            // Text that lands on whole pixels and is not squished skips the
            // filter: the quad's texel centres line up with the pixel centres,
            // which is the common case and keeps a busy screen cheap.
            let integral = (scale - 1.0).abs() < 1e-5
                && (dest_x - dest_x.round()).abs() < 1e-3
                && (dest_y - dest_y.round()).abs() < 1e-3;
            let (origin_x, origin_y) = (dest_x.round() as i64, dest_y.round() as i64);
            let (x0, x1, y0, y1) = if integral {
                // The per-pixel clip test is a rectangle test: intersect it once.
                let [clip_x0, clip_y0, clip_x1, clip_y1] = match frame.clip {
                    Some([cx0, cy0, cx1, cy1]) => [
                        (cx0 as i64).clamp(0, frame_width),
                        (cy0 as i64).clamp(0, frame_height),
                        (cx1 as i64).clamp(0, frame_width),
                        (cy1 as i64).clamp(0, frame_height),
                    ],
                    None => [0, 0, frame_width, frame_height],
                };
                (
                    (origin_x + ink_x0 as i64).max(clip_x0),
                    (origin_x + ink_x1 as i64 + 1).min(clip_x1),
                    (origin_y + ink_y0 as i64).max(clip_y0),
                    (origin_y + ink_y1 as i64 + 1).min(clip_y1),
                )
            } else {
                (
                    (dest_x + ink_x0 as f32 * scale - 1.0).floor().max(0.0) as i64,
                    (dest_x + (ink_x1 + 2) as f32 * scale + 1.0)
                        .ceil()
                        .min(frame_width as f32) as i64,
                    (dest_y + ink_y0 as f32 - 1.0).floor().max(0.0) as i64,
                    (dest_y + (ink_y1 + 2) as f32 + 1.0)
                        .ceil()
                        .min(frame_height as f32) as i64,
                )
            };
            for py in y0..y1 {
                let v = py as f32 + 0.5 - dest_y;
                let vertical = if gradient {
                    (v / gradient_span).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (pixel_r, pixel_g, pixel_b, alpha_scale) = if gradient {
                    let lerp = |a: f32, b: f32| (a + (b - a) * vertical).round() as u32;
                    (
                        lerp(top_r, bottom_r),
                        lerp(top_g, bottom_g),
                        lerp(top_b, bottom_b),
                        top_alpha + (bottom_alpha - top_alpha) * vertical,
                    )
                } else {
                    (red, green, blue, top_alpha)
                };
                if alpha_scale == 0.0 {
                    continue;
                }
                for px in x0..x1 {
                    if let Some(table) = &coverage_table {
                        if integral {
                            let (tex_x, tex_y) = (px - origin_x, py - origin_y);
                            let byte =
                                glyph.coverage[tex_y as usize * glyph.width + tex_x as usize];
                            if byte == 0 {
                                continue;
                            }
                            let index = py as usize * frame.width + px as usize;
                            let destination = frame.pixels[index];
                            let (alpha8, pre_r, pre_g, pre_b) = table[byte as usize];
                            frame.pixels[index] = if destination >> 24 == 255 {
                                crate::blend_opaque_dst_premultiplied(
                                    destination,
                                    pre_r,
                                    pre_g,
                                    pre_b,
                                    alpha8,
                                )
                            } else {
                                let coverage = if string_texture {
                                    string_texture_alpha(byte) as f32 / 255.0
                                } else {
                                    byte as f32 / 255.0
                                };
                                crate::blend_colors(
                                    destination,
                                    red,
                                    green,
                                    blue,
                                    coverage * top_alpha,
                                )
                            };
                            continue;
                        }
                    }
                    let mut coverage = if integral {
                        let (tex_x, tex_y) = (px - origin_x, py - origin_y);
                        glyph.coverage[tex_y as usize * glyph.width + tex_x as usize] as f32 / 255.0
                    } else {
                        let u = (px as f32 + 0.5 - dest_x) / scale;
                        glyph.coverage_at(u, v)
                    };
                    if string_texture {
                        coverage =
                            string_texture_alpha((coverage * 255.0).round() as u8) as f32 / 255.0;
                    }
                    if coverage == 0.0 {
                        continue;
                    }
                    if !integral && !frame.clip_allows(px as i32, py as i32) {
                        continue;
                    }
                    let alpha = coverage * alpha_scale;
                    if alpha <= 0.0 {
                        continue;
                    }
                    let index = py as usize * frame.width + px as usize;
                    frame.pixels[index] = if alpha >= 1.0 {
                        if gradient {
                            0xFF00_0000 | pixel_r << 16 | pixel_g << 8 | pixel_b
                        } else {
                            opaque_color
                        }
                    } else {
                        crate::blend_colors(frame.pixels[index], pixel_r, pixel_g, pixel_b, alpha)
                    };
                }
            }
            pen_x += glyph.advance_width * scale + kern;
            previous = Some(ch);
        }
    }

    /// One coloured quad per glyph of `text`, for the GPU present path: the glyph's pixels come from
    /// [`Self::colored_glyph`] (cached by character, size, effect and fill), and the pen position and the frame
    /// opacity ride on the quad. Moving or fading text therefore never bakes again (LuaGlyphText.Compose in C#).
    #[allow(clippy::too_many_arguments)]
    fn draw_glyph_quads(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: TextFill,
        radius_sixteenths: u32,
        scale_key: u32,
        string_texture: bool,
    ) {
        let scale = scale_key as f32 / 1024.0;
        let opacity = frame.draw_opacity;
        let (view_x, view_y) = (frame.origin_x.round(), frame.origin_y.round());
        let line_height = self.line_height(size);
        let mut pen_x = x;
        let mut line_y = y;
        let mut previous: Option<char> = None;
        for ch in text.chars() {
            if ch == '\n' {
                pen_x = x;
                line_y += line_height;
                previous = None;
                continue;
            }
            let kern = previous.map_or(0.0, |left| self.pair_kerning(left, ch, size) * scale);
            let advance = self.font.metrics(ch, Self::size_px(size)).advance_width;
            if let Some(glyph) =
                self.colored_glyph(ch, size, radius_sixteenths, fill, string_texture)
            {
                let w = glyph.size.0 * scale;
                let h = glyph.size.1;
                let mut dest_x = pen_x + glyph.origin.0 * scale - view_x;
                let mut dest_y = line_y + glyph.origin.1 - view_y;
                if string_texture {
                    // The PC's whole-string texture is blitted through t2DDraw, whose cast truncates.
                    dest_x = dest_x.round();
                    dest_y = dest_y.round();
                }
                let integral = (scale - 1.0).abs() < 1e-5
                    && (dest_x - dest_x.round()).abs() < 1e-3
                    && (dest_y - dest_y.round()).abs() < 1e-3;
                frame.record_sprite(
                    glyph.texture,
                    [0.0, 0.0, glyph.size.0, glyph.size.1],
                    GpuSpriteDst {
                        center_x: dest_x + w / 2.0,
                        center_y: dest_y + h / 2.0,
                        width: w,
                        height: h,
                        rotation_degrees: 0.0,
                        flip_x: false,
                    },
                    opacity,
                    None,
                    BlendMode::Normal,
                    if integral {
                        GpuFilter::Nearest
                    } else {
                        GpuFilter::Linear
                    },
                    false,
                );
            }
            pen_x += advance * scale + kern;
            previous = Some(ch);
        }
    }

    /// The coloured, outlined glyph of one character, cropped to its ink: the pixels depend on the character,
    /// the size, the effect (outline width), the fill and the PC transfer, never on where or how opaque the
    /// quad is drawn.
    fn colored_glyph(
        &mut self,
        ch: char,
        size: f32,
        radius_sixteenths: u32,
        fill: TextFill,
        string_texture: bool,
    ) -> Option<CachedColoredGlyph> {
        let (fill_tag, fill_top, fill_bottom) = match fill {
            TextFill::Solid(color) => (0u8, color, 0),
            TextFill::Gradient(top, bottom) => (1, top, bottom),
        };
        let key = ColoredGlyphKey {
            ch,
            size: Self::size_key(size),
            radius: radius_sixteenths,
            fill_tag,
            fill_top,
            fill_bottom,
            string_texture,
        };
        if let Some(cached) = self.colored_cache.get(&key) {
            return cached.clone();
        }
        let (margin, width, height, coverage) = {
            let glyph = self.ensure_glyph_layer(ch, size, radius_sixteenths, 1024);
            (
                glyph.margin,
                glyph.width,
                glyph.height,
                glyph.coverage.clone(),
            )
        };
        let Some((ink_x0, ink_y0, ink_x1, ink_y1)) = ink_bounds(&coverage, width, height) else {
            self.colored_cache.insert(key, None);
            return None;
        };
        let (w, h) = (ink_x1 - ink_x0 + 1, ink_y1 - ink_y0 + 1);
        let span = self.body_height(size).ceil().max(1.0);
        let (top_r, top_g, top_b, top_a) = argb_parts(fill_top);
        let (bottom_r, bottom_g, bottom_b, bottom_a) = if fill_tag == 1 {
            argb_parts(fill_bottom)
        } else {
            (top_r, top_g, top_b, top_a)
        };
        let mut pixels = Vec::with_capacity(w * h);
        for row in ink_y0..=ink_y1 {
            let vertical = ((row as f32 + 0.5) / span).clamp(0.0, 1.0);
            let lerp = |a: f32, b: f32| (a + (b - a) * vertical).round().clamp(0.0, 255.0) as u32;
            let (r, g, b, a) = (
                lerp(top_r, bottom_r),
                lerp(top_g, bottom_g),
                lerp(top_b, bottom_b),
                (top_a + (bottom_a - top_a) * vertical).clamp(0.0, 1.0),
            );
            for col in ink_x0..=ink_x1 {
                let mut coverage = coverage[row * width + col] as f32 / 255.0;
                if string_texture {
                    coverage =
                        string_texture_alpha((coverage * 255.0).round() as u8) as f32 / 255.0;
                }
                let alpha = (a * coverage * 255.0).round().clamp(0.0, 255.0) as u32;
                pixels.push(alpha << 24 | r << 16 | g << 8 | b);
            }
        }
        let cached = CachedColoredGlyph {
            texture: {
                let texture = Texture::from_argb(w, h, pixels);
                texture.set_report_origin(crate::TextureOrigin::FontText);
                texture
            },
            origin: (ink_x0 as f32 - margin, ink_y0 as f32),
            size: (w as f32, h as f32),
        };
        self.colored_cache.insert(key, Some(cached.clone()));
        Some(cached)
    }

    /// GPU-backed glyph layer: rasterize the layer with the CPU path into a
    /// scratch surface, then record it as one textured quad. The CPU text
    /// rasterizer stays the single definition of the glyph pixels, so the GPU
    /// output matches it by construction.
    #[allow(clippy::too_many_arguments)]
    fn draw_text_layer_gpu(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: TextFill,
        radius_sixteenths: u32,
        scale_key: u32,
        string_texture: bool,
    ) {
        self.draw_glyph_quads(
            frame,
            text,
            x,
            y,
            size,
            fill,
            radius_sixteenths,
            scale_key,
            string_texture,
        );
    }

    #[allow(dead_code)]
    #[allow(clippy::too_many_arguments)]
    fn draw_text_layer_gpu_layer(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: TextFill,
        radius_sixteenths: u32,
        scale_key: u32,
        string_texture: bool,
    ) {
        thread_local! {
            static TEXT_SCRATCH: std::cell::RefCell<Vec<u32>> = const {
                std::cell::RefCell::new(Vec::new())
            };
        }
        let width = frame.width;
        let height = frame.height;
        let (origin_x, origin_y) = (frame.origin_x, frame.origin_y);
        let clip = frame.clip;
        let opacity = frame.draw_opacity;
        // Only the text's neighbourhood is rasterized: a full-frame scratch per text
        // layer costs a 1920x1080 clear and scan on every draw.
        let advance = self.measure_text(text, size) * (scale_key as f32 / 1024.0);
        let pad = size * 2.0;
        let left = (x - pad).floor().max(0.0) as usize;
        let top = (y - pad).floor().max(0.0) as usize;
        let right = ((x + advance + pad).ceil() as usize).min(width);
        let bottom = ((y + self.body_height(size) + pad).ceil() as usize).min(height);
        if right <= left || bottom <= top {
            return;
        }
        let (layer_w, layer_h) = (right - left, bottom - top);
        let (fill_tag, fill_top, fill_bottom) = match fill {
            TextFill::Solid(color) => (0u8, color, 0),
            TextFill::Gradient(top, bottom) => (1, top, bottom),
        };
        let key = TextLayerKey {
            text: text.to_string(),
            size: size.to_bits(),
            fill_tag,
            fill_top,
            fill_bottom,
            radius: radius_sixteenths,
            scale: scale_key,
            string_texture,
            opacity: opacity.to_bits(),
            clip,
            box_left: left as i32 - x.floor() as i32,
            box_top: top as i32 - y.floor() as i32,
            box_width: layer_w as u32,
            box_height: layer_h as u32,
        };
        if let Some(layer) = self.layer_cache.get(&key) {
            let texture = layer.texture.clone();
            let (w, h) = (texture.width as f32, texture.height as f32);
            frame.record_sprite(
                texture,
                [0.0, 0.0, w, h],
                GpuSpriteDst {
                    center_x: x + layer.offset_x + w / 2.0,
                    center_y: y + layer.offset_y + h / 2.0,
                    width: w,
                    height: h,
                    rotation_degrees: 0.0,
                    flip_x: false,
                },
                1.0,
                None,
                BlendMode::Normal,
                GpuFilter::Nearest,
                true,
            );
            return;
        }
        TEXT_SCRATCH.with(|scratch| {
            let mut scratch = scratch.borrow_mut();
            scratch.clear();
            scratch.resize(layer_w * layer_h, 0);
            {
                let mut cpu = Frame::new_viewport(
                    &mut scratch,
                    layer_w,
                    layer_h,
                    origin_x + left as f32,
                    origin_y + top as f32,
                );
                cpu.clip = clip.map(|[x0, y0, x1, y1]| {
                    [
                        x0 - left as i32,
                        y0 - top as i32,
                        x1 - left as i32,
                        y1 - top as i32,
                    ]
                });
                cpu.draw_opacity = opacity;
                self.draw_text_layer(
                    &mut cpu,
                    text,
                    x,
                    y,
                    size,
                    fill,
                    radius_sixteenths,
                    scale_key,
                    string_texture,
                );
            }
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (layer_w, layer_h, 0, 0);
            for yy in 0..layer_h {
                let row = &scratch[yy * layer_w..(yy + 1) * layer_w];
                if let Some(first) = row.iter().position(|pixel| *pixel != 0) {
                    let last = row.iter().rposition(|pixel| *pixel != 0).unwrap_or(first);
                    min_x = min_x.min(first);
                    max_x = max_x.max(last + 1);
                    min_y = min_y.min(yy);
                    max_y = yy + 1;
                }
            }
            if min_x >= max_x || min_y >= max_y {
                return;
            }
            let (w, h) = (max_x - min_x, max_y - min_y);
            let mut pixels = Vec::with_capacity(w * h);
            for yy in min_y..max_y {
                for xx in min_x..max_x {
                    // The scratch surface is premultiplied, like `Frame`; the
                    // GPU composites this texture as premultiplied too.
                    pixels.push(scratch[yy * layer_w + xx]);
                }
            }
            let texture = Texture::from_argb(w, h, pixels);
            texture.set_report_origin(crate::TextureOrigin::FontText);
            let offset_x = (left + min_x) as f32 - x;
            let offset_y = (top + min_y) as f32 - y;
            frame.record_sprite(
                texture.clone(),
                [0.0, 0.0, w as f32, h as f32],
                GpuSpriteDst {
                    center_x: (left + min_x) as f32 + w as f32 / 2.0,
                    center_y: (top + min_y) as f32 + h as f32 / 2.0,
                    width: w as f32,
                    height: h as f32,
                    rotation_degrees: 0.0,
                    flip_x: false,
                },
                1.0,
                None,
                BlendMode::Normal,
                GpuFilter::Nearest,
                true,
            );
            if self.layer_cache.len() >= TEXT_LAYER_CACHE_LIMIT {
                self.layer_cache.clear();
            }
            self.layer_cache.insert(
                key,
                CachedTextLayer {
                    texture,
                    offset_x,
                    offset_y,
                },
            );
        });
    }

    pub fn draw_text_centered(
        &mut self,
        frame: &mut Frame,
        text: &str,
        center_x: f32,
        top_y: f32,
        size: f32,
        color: u32,
    ) {
        if text.is_empty() || color >> 24 == 0 || frame.draw_opacity() == 0.0 {
            return;
        }
        let width = self.measure_text(text, size);
        self.draw_text(frame, text, center_x - width / 2.0, top_y, size, color);
    }
}
