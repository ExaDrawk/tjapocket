use super::blend_ops::{
    bilinear_axis, bilinear_mix, bilinear_mix_rotated, blend, blue, green, red, rotated_threads,
};
use super::*;

impl super::Texture {
    /// Nearest-neighbour scaled blit of the source rect onto the frame.
    /// Per-pixel alpha compositing; realtime-safe (no allocation).
    #[allow(clippy::too_many_arguments)]
    pub fn blit(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
    ) {
        self.blit_with_opacity(frame, sx, sy, sw, sh, dx, dy, dw, dh, 1.0);
    }

    /// Nearest-neighbour blit with an additional opacity multiplier.
    /// Unlike `blit`, this path composites the source alpha so scene
    /// transitions can fade without replacing the pixels below them.
    /// Linear texture sampling for sprites placed at fractional scales.
    /// GL_LINEAR texel at a pixel-centre texture coordinate: bilinear weights
    /// over the four neighbours, clamped to the texture edge, each channel
    /// rounded to 8 bit like the GL write. Shared by every scaled/rotated
    /// sprite path so linear sampling is defined once.
    ///
    /// `quantized` selects the mobile GPU's minification weight path: the two
    /// subtexel fractions are rounded to 1/256 before the 4-tap sum. Fitted on
    /// the dan-result Rank.png minification (501 -> 180 px): 8-bit rounded
    /// weights match the PC capture on 95.4% of the stamp's opaque pixels
    /// instead of 94.9%, while 7-bit, truncated or fixed-point stage rounding
    /// are all clearly worse (85-93%). Magnification keeps full precision,
    /// which the existing magnified/rotated cross-checks already cover.
    #[cfg(test)]
    #[inline]
    pub(super) fn sample_bilinear(&self, tx: f32, ty: f32) -> u32 {
        self.sample_bilinear_weighted(tx, ty, false)
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn sample_bilinear_minified(&self, tx: f32, ty: f32) -> u32 {
        self.sample_bilinear_weighted(tx, ty, true)
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn sample_bilinear_weighted(&self, tx: f32, ty: f32, quantized: bool) -> u32 {
        if self.width == 0 || self.height == 0 {
            return 0;
        }
        let (left, right, fx) = bilinear_axis(tx, self.width, quantized);
        let (top, bottom, fy) = bilinear_axis(ty, self.height, quantized);
        bilinear_mix(self.bilinear_texels(left, right, top, bottom), fx, fy)
    }

    /// The four texels of a bilinear tap: top-left, top-right, bottom-left, bottom-right.
    #[inline]
    pub(super) fn bilinear_texels(
        &self,
        left: usize,
        right: usize,
        top: usize,
        bottom: usize,
    ) -> [u32; 4] {
        // `bilinear_axis` clamps every index into the texture, so the four reads are in bounds.
        debug_assert!(
            left < self.width && right < self.width && top < self.height && bottom < self.height
        );
        unsafe {
            [
                *self.pixels.get_unchecked(top * self.width + left),
                *self.pixels.get_unchecked(top * self.width + right),
                *self.pixels.get_unchecked(bottom * self.width + left),
                *self.pixels.get_unchecked(bottom * self.width + right),
            ]
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_linear(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
    ) {
        if sw == 0
            || sh == 0
            || !dx.is_finite()
            || !dy.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
            || dw <= 0.0
            || dh <= 0.0
            || sx.saturating_add(sw) > self.width
            || sy.saturating_add(sh) > self.height
        {
            return;
        }
        let dx = dx - frame.origin_x;
        let dy = dy - frame.origin_y;
        let ix = sw as f32 / dw;
        let iy = sh as f32 / dh;
        // The CPU path below is an exact nearest blit when the sprite is not
        // scaled and lands on whole pixels. Record that same nearest draw (the
        // GPU's bilinear weights would otherwise differ on every texel edge).
        if ix == 1.0 && iy == 1.0 && dx.fract() == 0.0 && dy.fract() == 0.0 {
            self.blit(
                frame,
                sx,
                sy,
                sw,
                sh,
                dx + frame.origin_x,
                dy + frame.origin_y,
                dw,
                dh,
            );
            return;
        }
        if frame.record_sprite(
            self.clone(),
            [sx as f32, sy as f32, sw as f32, sh as f32],
            gpu::GpuSpriteDst {
                center_x: dx + dw / 2.0,
                center_y: dy + dh / 2.0,
                width: dw,
                height: dh,
                rotation_degrees: 0.0,
                flip_x: false,
            },
            frame.draw_opacity(),
            None,
            BlendMode::Normal,
            gpu::GpuFilter::Linear,
            false,
        ) {
            return;
        }
        let opacity = frame.draw_opacity();
        if opacity == 0.0 {
            return;
        }
        let minified = is_minified(dw, dh, sw, sh);
        let x0 = (dx - 0.5).ceil().clamp(0.0, frame.width as f32) as usize;
        let x1 = (dx + dw - 0.5).ceil().clamp(0.0, frame.width as f32) as usize;
        let y0 = (dy - 0.5).ceil().clamp(0.0, frame.height as f32) as usize;
        let y1 = (dy + dh - 0.5).ceil().clamp(0.0, frame.height as f32) as usize;
        let Some((x0, x1, y0, y1)) = frame.clip_span(x0, x1, y0, y1) else {
            return;
        };
        // The texel column depends on x only, so it is resolved once per call into the drawing
        // context's work buffer and reused by every row; the texel row is resolved once per row.
        let frame_width = frame.width;
        let taps = &mut frame.column_taps;
        taps.clear();
        taps.extend((x0..x1).map(|x| {
            let tx = sx as f32 + (x as f32 + 0.5 - dx) * ix - 0.5;
            bilinear_axis(tx, self.width, minified)
        }));
        for y in y0..y1 {
            let ty = sy as f32 + (y as f32 + 0.5 - dy) * iy - 0.5;
            let (top, bottom, fy) = bilinear_axis(ty, self.height, minified);
            let destination_row = y * frame_width + x0;
            let destination = &mut frame.pixels[destination_row..destination_row + taps.len()];
            for (dst, &(left, right, fx)) in destination.iter_mut().zip(taps.iter()) {
                // Same bits as `bilinear_mix`, but a transparent tap is skipped
                // before the colour channels and an equal-texel tap returns early.
                let Some(texel) =
                    bilinear_mix_rotated(self.bilinear_texels(left, right, top, bottom), fx, fy)
                else {
                    continue;
                };
                let alpha = (texel >> 24) as f32 / 255.0 * opacity;
                *dst = blend(*dst, red(texel), green(texel), blue(texel), alpha);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_with_opacity(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
    ) {
        self.blit_with_opacity_and_tint(frame, sx, sy, sw, sh, dx, dy, dw, dh, opacity, None);
    }

    /// Nearest-neighbour blit rotated around the destination center.  The
    /// inverse transform keeps the source lookup allocation-free, which is
    /// sufficient for OpenTaiko Lua particle sprites until the GPU batch path
    /// replaces the CPU rasterizer.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_and_tint(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
    ) {
        self.blit_rotated_with_opacity_and_tint_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            false,
        );
    }

    /// Rotated blit with an optional horizontal source flip, matching
    /// OpenTaiko CTexture's flipX path used by stretched roll bodies.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_and_tint_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        flip_x: bool,
    ) {
        self.blit_rotated_with_opacity_tint_blend_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            BlendMode::Normal,
            flip_x,
        );
    }

    /// Rotated blit with an OpenTaiko-compatible sprite blend mode.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_tint_blend(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
    ) {
        self.blit_rotated_with_opacity_tint_blend_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            blend_mode,
            false,
        );
    }

    /// Apply local horizontal mirroring before screen-space rotation, with
    /// the same blend modes as the unmirrored sprite path.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_with_opacity_tint_blend_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
        flip_x: bool,
    ) {
        if angle_degrees == 0.0 {
            self.blit_axis_aligned_with_opacity_tint_blend_flip(
                frame, sx, sy, sw, sh, center_x, center_y, dw, dh, opacity, tint, blend_mode,
                flip_x,
            );
            return;
        }
        if dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || !center_x.is_finite()
            || !center_y.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
            || !angle_degrees.is_finite()
        {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let sx = sx.min(self.width);
        let sy = sy.min(self.height);
        let sw = sw.min(self.width.saturating_sub(sx));
        let sh = sh.min(self.height.saturating_sub(sy));
        if sw == 0 || sh == 0 {
            return;
        }
        if frame.record_sprite(
            self.clone(),
            [sx as f32, sy as f32, sw as f32, sh as f32],
            gpu::GpuSpriteDst {
                center_x: center_x - frame.origin_x,
                center_y: center_y - frame.origin_y,
                width: dw,
                height: dh,
                rotation_degrees: angle_degrees,
                flip_x,
            },
            opacity,
            tint,
            blend_mode,
            gpu::GpuFilter::Nearest,
            false,
        ) {
            return;
        }
        let radians = angle_degrees.to_radians();
        let (sin, cos) = radians.sin_cos();
        let center_x = center_x - frame.origin_x;
        let center_y = center_y - frame.origin_y;
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let bound_x = half_w * cos.abs() + half_h * sin.abs();
        let bound_y = half_w * sin.abs() + half_h * cos.abs();
        let x_start = (center_x - bound_x).floor().max(0.0) as usize;
        let y_start = (center_y - bound_y).floor().max(0.0) as usize;
        let x_end = (center_x + bound_x).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + bound_y).ceil().min(frame.height as f32) as usize;
        let Some((x_start, x_end, y_start, y_end)) =
            frame.clip_span(x_start, x_end, y_start, y_end)
        else {
            return;
        };

        for y in y_start..y_end {
            for x in x_start..x_end {
                let dx = x as f32 + 0.5 - center_x;
                let dy = y as f32 + 0.5 - center_y;
                let local_x = cos * dx + sin * dy;
                let local_y = -sin * dx + cos * dy;
                let u = local_x / dw + 0.5;
                let v = local_y / dh + 0.5;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let source_u = if flip_x { 1.0 - u } else { u };
                let source_x = sx + ((source_u * sw as f32) as usize).min(sw - 1);
                let source_y = sy + ((v * sh as f32) as usize).min(sh - 1);
                let source = self.pixels[source_y * self.width + source_x];
                let alpha_byte = (source >> 24) & 0xFF;
                if alpha_byte == 0 {
                    continue;
                }
                let color = tint.map_or(source, |tint| tint_texel(source, tint));
                let alpha = tint.map_or(alpha_byte as f32 / 255.0, |tint| tint_alpha(source, tint))
                    * opacity;
                let index = y * frame.width + x;
                frame.pixels[index] = blend_colors_with_mode(
                    frame.pixels[index],
                    red(color),
                    green(color),
                    blue(color),
                    alpha,
                    blend_mode,
                );
            }
        }
    }

    /// Rotated blit with bilinear texture sampling, the OpenTaiko
    /// `GL_LINEAR` min/mag filter for sprites drawn at a non-1:1 scale.
    /// Axis-aligned calls defer to [`Texture::blit_linear`], so the 1:1 path
    /// keeps its exact nearest-neighbour result.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_linear(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
    ) {
        self.blit_rotated_linear_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle_degrees,
            opacity,
            tint,
            blend_mode,
            false,
        );
    }

    /// [`Texture::blit_rotated_linear`] with a local horizontal mirror, like
    /// OpenTaiko's negative-scale sprite draws.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_rotated_linear_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        angle_degrees: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
        flip_x: bool,
    ) {
        if angle_degrees == 0.0 && !flip_x {
            self.blit_linear(
                frame,
                sx,
                sy,
                sw,
                sh,
                center_x - dw / 2.0,
                center_y - dh / 2.0,
                dw,
                dh,
            );
            return;
        }
        if dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || !center_x.is_finite()
            || !center_y.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
            || !angle_degrees.is_finite()
            || sx >= self.width
            || sy >= self.height
        {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let sw = sw.min(self.width - sx);
        let sh = sh.min(self.height - sy);
        if sw == 0 || sh == 0 {
            return;
        }
        let minified = is_minified(dw, dh, sw, sh);
        if frame.record_sprite(
            self.clone(),
            [sx as f32, sy as f32, sw as f32, sh as f32],
            gpu::GpuSpriteDst {
                center_x: center_x - frame.origin_x,
                center_y: center_y - frame.origin_y,
                width: dw,
                height: dh,
                rotation_degrees: angle_degrees,
                flip_x,
            },
            opacity,
            tint,
            blend_mode,
            gpu::GpuFilter::Linear,
            false,
        ) {
            return;
        }
        let radians = angle_degrees.to_radians();
        let (sin, cos) = radians.sin_cos();
        let center_x = center_x - frame.origin_x;
        let center_y = center_y - frame.origin_y;
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let bound_x = half_w * cos.abs() + half_h * sin.abs();
        let bound_y = half_w * sin.abs() + half_h * cos.abs();
        let x_start = (center_x - bound_x).floor().max(0.0) as usize;
        let y_start = (center_y - bound_y).floor().max(0.0) as usize;
        let x_end = (center_x + bound_x).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + bound_y).ceil().min(frame.height as f32) as usize;
        let Some((x_start, x_end, y_start, y_end)) =
            frame.clip_span(x_start, x_end, y_start, y_end)
        else {
            return;
        };

        // A quad wholly off the frame gives an empty span (`clip_span` only checks the clip): nothing to draw.
        if x_start >= x_end || y_start >= y_end {
            return;
        }
        // Source pixel-centre coordinates the destination samples. Every destination row is independent, so a
        // large quad splits its rows over threads; each pixel is computed by the same code either way.
        let width = frame.width;
        let rows = y_end - y_start;
        let threads = rotated_threads(rows * (x_end - x_start));
        let band_rows = rows.div_ceil(threads);
        // The rotated source coordinates of a column depend on x only, and those of a row on y only:
        // `cos*dx + sin*dy` is evaluated once per column and once per row, then added. The operands and
        // the addition are the same, so every sample is bit-identical to the per-pixel expression.
        let columns: Vec<(f32, f32)> = (x_start..x_end)
            .map(|x| {
                let dx = x as f32 + 0.5 - center_x;
                (cos * dx, -sin * dx)
            })
            .collect();
        let draw_rows = |first_row: usize, band: &mut [u32]| {
            for (row, line) in band.chunks_mut(width).enumerate() {
                let y = first_row + row;
                let dy = y as f32 + 0.5 - center_y;
                let row_x = sin * dy;
                let row_y = cos * dy;
                for (x, &(column_x, column_y)) in (x_start..x_end).zip(columns.iter()) {
                    let local_x = column_x + row_x;
                    let local_y = column_y + row_y;
                    let u = local_x / dw + 0.5;
                    let v = local_y / dh + 0.5;
                    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                        continue;
                    }
                    let u = if flip_x { 1.0 - u } else { u };
                    let tx = sx as f32 + u * sw as f32 - 0.5;
                    let ty = sy as f32 + v * sh as f32 - 0.5;
                    let (left, right, fx) = bilinear_axis(tx, self.width, minified);
                    let (top, bottom, fy) = bilinear_axis(ty, self.height, minified);
                    let Some(source_pixel) = bilinear_mix_rotated(
                        self.bilinear_texels(left, right, top, bottom),
                        fx,
                        fy,
                    ) else {
                        continue;
                    };
                    let alpha_byte = source_pixel >> 24;
                    if alpha_byte == 0 {
                        continue;
                    }
                    let color = tint.map_or(source_pixel, |tint| tint_texel(source_pixel, tint));
                    let alpha = tint.map_or(alpha_byte as f32 / 255.0, |tint| {
                        tint_alpha(source_pixel, tint)
                    }) * opacity;
                    line[x] = blend_colors_with_mode(
                        line[x],
                        red(color),
                        green(color),
                        blue(color),
                        alpha,
                        blend_mode,
                    );
                }
            }
        };
        let band_pixels = &mut frame.pixels[y_start * width..y_end * width];
        if threads == 1 {
            draw_rows(y_start, band_pixels);
        } else {
            std::thread::scope(|scope| {
                for (band, pixels) in band_pixels.chunks_mut(band_rows * width).enumerate() {
                    let draw_rows = &draw_rows;
                    scope.spawn(move || draw_rows(y_start + band * band_rows, pixels));
                }
            });
        }
    }

    /// Fast path for the overwhelmingly common horizontal OpenTaiko roll:
    /// it keeps identical pixel-center sampling without evaluating a 2D
    /// inverse rotation for every pixel in the stretched body rectangle.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blit_axis_aligned_with_opacity_tint_blend_flip(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
        flip_x: bool,
    ) {
        if dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || !center_x.is_finite()
            || !center_y.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
        {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let sx = sx.min(self.width);
        let sy = sy.min(self.height);
        let sw = sw.min(self.width.saturating_sub(sx));
        let sh = sh.min(self.height.saturating_sub(sy));
        if sw == 0 || sh == 0 {
            return;
        }

        let center_x = center_x - frame.origin_x;
        let center_y = center_y - frame.origin_y;
        if flip_x
            && blend_mode == BlendMode::Normal
            && opacity == 1.0
            && tint.is_none()
            && dw >= sw as f32 * 2.0
        {
            self.blit_horizontal_flip_spans(frame, sx, sy, sw, sh, center_x, center_y, dw, dh);
            return;
        }
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let x_start = (center_x - half_w).floor().max(0.0) as usize;
        let y_start = (center_y - half_h).floor().max(0.0) as usize;
        let x_end = (center_x + half_w).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + half_h).ceil().min(frame.height as f32) as usize;
        let Some((x_start, x_end, y_start, y_end)) =
            frame.clip_span(x_start, x_end, y_start, y_end)
        else {
            return;
        };

        let opaque_copy = blend_mode == BlendMode::Normal && opacity == 1.0 && tint.is_none();
        for y in y_start..y_end {
            let dy = y as f32 + 0.5 - center_y;
            let v = dy / dh + 0.5;
            if !(0.0..1.0).contains(&v) {
                continue;
            }
            let source_y = sy + ((v * sh as f32) as usize).min(sh - 1);
            for x in x_start..x_end {
                let dx = x as f32 + 0.5 - center_x;
                let u = dx / dw + 0.5;
                if !(0.0..1.0).contains(&u) {
                    continue;
                }
                let source_u = if flip_x { 1.0 - u } else { u };
                let source_x = sx + ((source_u * sw as f32) as usize).min(sw - 1);
                let source = self.pixels[source_y * self.width + source_x];
                let alpha_byte = (source >> 24) & 0xFF;
                if alpha_byte == 0 {
                    continue;
                }
                let index = y * frame.width + x;
                if opaque_copy && alpha_byte == 0xFF {
                    frame.pixels[index] = source;
                    continue;
                }
                let color = tint.map_or(source, |tint| tint_texel(source, tint));
                let alpha = tint.map_or(alpha_byte as f32 / 255.0, |tint| tint_alpha(source, tint))
                    * opacity;
                frame.pixels[index] = blend_colors_with_mode(
                    frame.pixels[index],
                    red(color),
                    green(color),
                    blue(color),
                    alpha,
                    blend_mode,
                );
            }
        }
    }

    /// The flat roll body is a horizontally flipped cell stretched over many
    /// destination pixels. Iterate source columns once and fill each sampled
    /// span, skipping transparent columns entirely instead of inverse-mapping
    /// every destination pixel. The general rotated path remains the fallback.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blit_horizontal_flip_spans(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        center_x: f32,
        center_y: f32,
        dw: f32,
        dh: f32,
    ) {
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let x_start = (center_x - half_w).floor().max(0.0) as usize;
        let y_start = (center_y - half_h).floor().max(0.0) as usize;
        let x_end = (center_x + half_w).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + half_h).ceil().min(frame.height as f32) as usize;
        let Some((x_start, x_end, y_start, y_end)) =
            frame.clip_span(x_start, x_end, y_start, y_end)
        else {
            return;
        };

        let source_width = sw as f32;
        for y in y_start..y_end {
            let v = (y as f32 + 0.5 - center_y) / dh + 0.5;
            if !(0.0..1.0).contains(&v) {
                continue;
            }
            let source_y = sy + ((v * sh as f32) as usize).min(sh - 1);
            let destination_row = y * frame.width;
            for source_x in 0..sw {
                // For flip-X, the source column's inverse-sampled destination
                // interval is lower < x <= upper; floor+1 preserves the
                // generic pixel-center nearest-neighbour boundary exactly.
                let lower = center_x - 0.5 + dw * (0.5 - (source_x + 1) as f32 / source_width);
                let upper = center_x - 0.5 + dw * (0.5 - source_x as f32 / source_width);
                let span_start = (lower.floor() as isize)
                    .saturating_add(1)
                    .max(x_start as isize)
                    .min(x_end as isize) as usize;
                let span_end = (upper.floor() as isize)
                    .saturating_add(1)
                    .max(x_start as isize)
                    .min(x_end as isize) as usize;
                if span_start >= span_end {
                    continue;
                }

                let source = self.pixels[source_y * self.width + sx + source_x];
                let alpha_byte = (source >> 24) & 0xFF;
                if alpha_byte == 0 {
                    continue;
                }
                let destination =
                    &mut frame.pixels[destination_row + span_start..destination_row + span_end];
                if alpha_byte == 0xFF {
                    destination.fill(source);
                } else {
                    let r = red(source);
                    let g = green(source);
                    let b = blue(source);
                    let alpha = alpha_byte as f32 / 255.0;
                    for pixel in destination {
                        *pixel = blend(*pixel, r, g, b, alpha);
                    }
                }
            }
        }
    }

    /// GPU form of tja-skin's white alpha flash (`blit_alpha_white`): the
    /// source alpha is the coverage and the colour is white. Returns false on
    /// a CPU frame, where the caller keeps its pixel loop.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_alpha_white_gpu(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
    ) -> bool {
        if !frame.is_gpu()
            || opacity.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
            || sw == 0
            || sh == 0
            || dw.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
            || dh.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        {
            return false;
        }
        let sw = sw.min(self.width);
        let sh = sh.min(self.height);
        if sw == 0 || sh == 0 {
            return false;
        }
        let opacity = (opacity.clamp(0.0, 1.0) * frame.draw_opacity()).clamp(0.0, 1.0);
        if opacity == 0.0 {
            return false;
        }
        let dx = dx - frame.origin_x;
        let dy = dy - frame.origin_y;
        frame.record_sprite(
            self.clone(),
            [sx as f32, sy as f32, sw as f32, sh as f32],
            gpu::GpuSpriteDst {
                center_x: dx + dw / 2.0,
                center_y: dy + dh / 2.0,
                width: dw,
                height: dh,
                rotation_degrees: 0.0,
                flip_x: false,
            },
            opacity,
            Some(0xFFFF_FFFF),
            BlendMode::Normal,
            gpu::GpuFilter::Nearest,
            false,
        )
    }

    /// Blit a grayscale OpenTaiko sprite with the same multiplicative tint
    /// used by Android's `PorterDuff.Mode.MULTIPLY` path.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_tinted(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        tint: u32,
    ) {
        self.blit_with_opacity_and_tint(frame, sx, sy, sw, sh, dx, dy, dw, dh, 1.0, Some(tint));
    }

    /// Blit a tinted sprite while applying an additional opacity multiplier.
    /// This is used by OpenTaiko's animated genre backdrop fade.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_tinted_with_opacity(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: u32,
    ) {
        self.blit_with_opacity_and_tint(frame, sx, sy, sw, sh, dx, dy, dw, dh, opacity, Some(tint));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn blit_with_opacity_and_tint(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
    ) {
        self.blit_with_opacity_tint_blend(
            frame,
            sx,
            sy,
            sw,
            sh,
            dx,
            dy,
            dw,
            dh,
            opacity,
            tint,
            BlendMode::Normal,
        );
    }

    /// Nearest-neighbour blit with tint, opacity, and an OpenTaiko sprite
    /// blend mode.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_with_opacity_tint_blend(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
        tint: Option<u32>,
        blend_mode: BlendMode,
    ) {
        if !dx.is_finite()
            || !dy.is_finite()
            || !dw.is_finite()
            || !dh.is_finite()
            || !opacity.is_finite()
            || dw <= 0.0
            || dh <= 0.0
            || sw == 0
            || sh == 0
            || sx >= self.width
            || sy >= self.height
        {
            return;
        }
        // Legacy soul sheets deliberately address transparent texture padding.
        // Clip source storage while preserving the original sampling ratio.
        let clipped_sw = sw.min(self.width - sx);
        let clipped_sh = sh.min(self.height - sy);
        let dw = dw * (clipped_sw as f32 / sw as f32);
        let dh = dh * (clipped_sh as f32 / sh as f32);
        let sw = clipped_sw;
        let sh = clipped_sh;
        let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
        let tint = non_identity_tint(tint);
        if opacity == 0.0 {
            return;
        }
        let dx = dx - frame.origin_x;
        let dy = dy - frame.origin_y;
        let unit_scale =
            (dw - sw as f32).abs() < f32::EPSILON && (dh - sh as f32).abs() < f32::EPSILON;
        let three_to_two = dw * 1.5 == sw as f32 && dh * 1.5 == sh as f32;
        let gpu_filter = if frame.gpu_linear_scaled() && !unit_scale && !three_to_two {
            gpu::GpuFilter::Linear
        } else {
            gpu::GpuFilter::Nearest
        };
        if frame.record_sprite(
            self.clone(),
            [sx as f32, sy as f32, sw as f32, sh as f32],
            gpu::GpuSpriteDst {
                center_x: dx + dw / 2.0,
                center_y: dy + dh / 2.0,
                width: dw,
                height: dh,
                rotation_degrees: 0.0,
                flip_x: false,
            },
            opacity,
            tint,
            blend_mode,
            gpu_filter,
            false,
        ) {
            return;
        }
        let x0 = dx.max(0.0);
        let y0 = dy.max(0.0);
        let x1 = (dx + dw).min(frame.width as f32);
        let y1 = (dy + dh).min(frame.height as f32);
        let Some((x0, x1, y0, y1)) = frame.clip_dest(x0, x1, y0, y1) else {
            return;
        };

        // OpenTaiko's 1920x1080 skin is normally rendered at 1:1 on the
        // device.  Keep the exact nearest-neighbour clipping semantics, but
        // remove the per-pixel float stepping for the overwhelmingly common
        // unit-scale sprite blits.  This is especially important for the
        // tiled SimpleStyle background (dozens of 492x231 copies per frame).
        // Fades and tint use the same row spans and source coordinates.
        // A fractional origin blurs under GL_LINEAR even at 1:1, so only an
        // integral placement takes this copy path (REPORT §5.4).
        if blend_mode == BlendMode::Normal
            && (dw - sw as f32).abs() < f32::EPSILON
            && (dh - sh as f32).abs() < f32::EPSILON
            && dx.fract() == 0.0
            && dy.fract() == 0.0
        {
            let x_start = x0 as usize;
            let y_start = y0 as usize;
            let x_count = (x1 - x0).ceil() as usize;
            let y_count = (y1 - y0).ceil() as usize;
            let source_x_start = sx + ((x_start as f32 - dx).max(0.0) as usize);
            let source_y_start = sy + ((y_start as f32 - dy).max(0.0) as usize);
            if source_x_start + x_count <= self.width && source_y_start + y_count <= self.height {
                let copy_opaque = opacity == 1.0 && tint.is_none();
                let compose = |dst: u32, source: u32| {
                    let alpha = source >> 24;
                    if alpha == 0 {
                        return dst;
                    }
                    // Same bits as the general path below for an opaque destination, from the table.
                    if tint.is_none() && opacity == 1.0 && alpha != 255 && dst >> 24 == 255 {
                        return blend_opaque_dst(
                            dst,
                            red(source),
                            green(source),
                            blue(source),
                            alpha,
                        );
                    }
                    let color = tint.map_or(source, |tint| tint_texel(source, tint));
                    let alpha = tint.map_or(alpha as f32 / 255.0, |tint| tint_alpha(source, tint));
                    if alpha == 1.0 && opacity == 1.0 {
                        color
                    } else {
                        blend(dst, red(color), green(color), blue(color), alpha * opacity)
                    }
                };
                if self.opaque && copy_opaque {
                    for row in 0..y_count {
                        let source_start = (source_y_start + row) * self.width + source_x_start;
                        let target_start = (y_start + row) * frame.width + x_start;
                        let source = &self.pixels[source_start..source_start + x_count];
                        let target = &mut frame.pixels[target_start..target_start + x_count];
                        target.copy_from_slice(source);
                    }
                } else if self.alpha_spans_indexed {
                    // Notes.png and most skin sprites contain large
                    // transparent margins plus opaque interiors. Traverse
                    // only nontransparent runs and memcpy fully opaque
                    // spans; blend just antialiased pixels.
                    let source_x_end = source_x_start + x_count;
                    for row in 0..y_count {
                        let source_y = source_y_start + row;
                        let row_start = self.alpha_row_offsets[source_y];
                        let row_end = self.alpha_row_offsets[source_y + 1];
                        let row_spans = &self.alpha_spans[row_start..row_end];
                        let first = row_spans.partition_point(|span| span.end <= source_x_start);
                        for span in &row_spans[first..] {
                            if span.start >= source_x_end {
                                break;
                            }
                            let span_start = span.start.max(source_x_start);
                            let span_end = span.end.min(source_x_end);
                            if span_start >= span_end {
                                continue;
                            }
                            let offset = span_start - source_x_start;
                            let destination_start =
                                (y_start + row) * frame.width + x_start + offset;
                            let length = span_end - span_start;
                            let source_start = source_y * self.width + span_start;
                            let source = &self.pixels[source_start..source_start + length];
                            let target =
                                &mut frame.pixels[destination_start..destination_start + length];
                            if span.opaque && copy_opaque {
                                target.copy_from_slice(source);
                            } else {
                                for (dst, &color) in target.iter_mut().zip(source) {
                                    *dst = compose(*dst, color);
                                }
                            }
                        }
                    }
                } else {
                    for row in 0..y_count {
                        let source_start = (source_y_start + row) * self.width + source_x_start;
                        let target_start = (y_start + row) * frame.width + x_start;
                        let source = &self.pixels[source_start..source_start + x_count];
                        let target = &mut frame.pixels[target_start..target_start + x_count];
                        for (dst, &color) in target.iter_mut().zip(source) {
                            *dst = compose(*dst, color);
                        }
                    }
                }
                return;
            }
        }

        // The clipped bounds are already valid frame coordinates. Iterating
        // integer pixels avoids float loop counters and the second bounds
        // check in Frame::set; this is the hot path for the animated skin
        // background on the Android software renderer.
        let x_start = x0 as usize;
        let y_start = y0 as usize;
        let x_count = (x1 - x0).ceil() as usize;
        let y_count = (y1 - y0).ceil() as usize;
        let opaque =
            blend_mode == BlendMode::Normal && opacity == 1.0 && tint.is_none() && self.opaque;
        let fullscreen_three_to_two = dx == 0.0
            && dy == 0.0
            && dw == frame.width as f32
            && dh == frame.height as f32
            && x0 == 0.0
            && y0 == 0.0
            && x1 == frame.width as f32
            && y1 == frame.height as f32
            && frame.width.is_multiple_of(2)
            && frame.height.is_multiple_of(2)
            && self.width == frame.width + frame.width / 2
            && self.height == frame.height + frame.height / 2
            && sx == 0
            && sy == 0
            && sw == self.width
            && sh == self.height;
        // A 1920x1080 menu background is shown in a 1280x720 SurfaceView on
        // 720p devices. Preserve the exact nearest-neighbour 3:2 samples and
        // avoid float stepping for both opaque backgrounds and sparse HUDs.
        if opaque && fullscreen_three_to_two {
            frame
                .pixels
                .copy_from_slice(self.fullscreen_three_to_two.get_or_init(|| {
                    let width = self.width / 3 * 2;
                    let height = self.height / 3 * 2;
                    let mut scaled = vec![0; width * height];
                    for y in (0..height).step_by(2) {
                        let source_y = y / 2 * 3;
                        for row_offset in 0..2 {
                            let source_row_start = (source_y + row_offset) * self.width;
                            let source_row =
                                &self.pixels[source_row_start..source_row_start + self.width];
                            let target_row_start = (y + row_offset) * width;
                            let target_row =
                                &mut scaled[target_row_start..target_row_start + width];
                            copy_three_to_two(source_row, target_row, width / 2, false);
                        }
                    }
                    scaled.into_boxed_slice()
                }));
            return;
        }
        if blend_mode == BlendMode::Normal
            && opacity == 1.0
            && tint.is_none()
            && self.alpha_spans_indexed
            && fullscreen_three_to_two
        {
            for y in 0..frame.height {
                let source_y = y / 2 * 3 + y % 2;
                let row_start = self.alpha_row_offsets[source_y];
                let row_end = self.alpha_row_offsets[source_y + 1];
                let destination_row_start = y * frame.width;
                for span in &self.alpha_spans[row_start..row_end] {
                    let destination_x_start = (span.start * 2).div_ceil(3);
                    let destination_x_end = (span.end * 2).div_ceil(3);
                    for x in destination_x_start..destination_x_end {
                        let source_x = x / 2 * 3 + x % 2;
                        let color = self.pixels[source_y * self.width + source_x];
                        let destination = &mut frame.pixels[destination_row_start + x];
                        if span.opaque {
                            *destination = color;
                        } else {
                            *destination = blend(
                                *destination,
                                red(color),
                                green(color),
                                blue(color),
                                (color >> 24) as f32 / 255.0,
                            );
                        }
                    }
                }
            }
            return;
        }
        if blend_mode == BlendMode::Normal
            && self.alpha_spans_indexed
            && dw * 1.5 == sw as f32
            && dh * 1.5 == sh as f32
            && dx.fract() == 0.0
            && dy.fract() == 0.0
        {
            // Scaled sprite sheets commonly contain long transparent gaps.
            // Map only their indexed source spans into the destination, while
            // retaining the same nearest-neighbour samples as the full scan.
            let source_x = ((x_start as f32 - dx) * 1.5).max(0.0);
            let source_y = ((y_start as f32 - dy) * 1.5).max(0.0);
            let source_x_base = source_x as usize;
            let source_y_base = source_y as usize;
            let source_x_odd_adjust = source_x - source_x_base as f32 >= 0.5;
            let source_y_odd_adjust = source_y - source_y_base as f32 >= 0.5;
            let first_sample_at_least = |target: usize| {
                let source_delta = target.saturating_sub(source_x_base);
                let pair_start = source_delta / 3 * 2;
                let remainder = source_delta % 3;
                let extra = if source_x_odd_adjust {
                    usize::from(remainder != 0)
                } else {
                    remainder
                };
                pair_start.saturating_add(extra).min(x_count)
            };
            let last_x = x_count - 1;
            let last_source_x_offset = last_x / 2 * 3
                + if last_x % 2 == 1 {
                    1 + usize::from(source_x_odd_adjust)
                } else {
                    0
                };
            let visible_source_x_start = sx + source_x_base.min(sw - 1);
            let visible_source_x_end = sx
                + source_x_base
                    .saturating_add(last_source_x_offset)
                    .min(sw - 1)
                + 1;

            for row in 0..y_count {
                let pair = row / 2;
                let source_y_offset =
                    pair * 3 + row % 2 + usize::from(row % 2 == 1 && source_y_odd_adjust);
                let source_row = sy + (source_y_base + source_y_offset).min(sh - 1);
                let span_start = self.alpha_row_offsets[source_row];
                let span_end = self.alpha_row_offsets[source_row + 1];
                let row_spans = &self.alpha_spans[span_start..span_end];
                let first_span =
                    row_spans.partition_point(|span| span.end <= visible_source_x_start);
                let destination_row = (y_start + row) * frame.width + x_start;
                for span in &row_spans[first_span..] {
                    if span.start >= visible_source_x_end {
                        break;
                    }
                    let source_start = span.start.saturating_sub(sx);
                    let source_end = span.end.saturating_sub(sx).min(sw);
                    if source_start >= source_end {
                        continue;
                    }
                    let destination_start = first_sample_at_least(source_start);
                    let destination_end = if source_end == sw {
                        x_count
                    } else {
                        first_sample_at_least(source_end)
                    };
                    if destination_start >= destination_end {
                        continue;
                    }
                    let mut x = destination_start;
                    while x < destination_end {
                        let pair = x / 2;
                        let source_x_offset = source_x_base
                            + pair * 3
                            + usize::from(x % 2 == 1) * (1 + usize::from(source_x_odd_adjust));
                        let source_column = sx + source_x_offset.min(sw - 1);
                        let source_pixel = self.pixels[source_row * self.width + source_column];
                        let alpha = tint.map_or((source_pixel >> 24) as f32 / 255.0, |tint| {
                            tint_alpha(source_pixel, tint)
                        });
                        let color =
                            tint.map_or(source_pixel, |tint| tint_texel(source_pixel, tint));
                        let destination = &mut frame.pixels[destination_row + x];
                        *destination = if alpha == 1.0 && opacity == 1.0 {
                            color
                        } else {
                            blend_colors_with_mode(
                                *destination,
                                red(color),
                                green(color),
                                blue(color),
                                alpha * opacity,
                                BlendMode::Normal,
                            )
                        };
                        x += 1;
                    }
                }
            }
            return;
        }
        if self.opaque
            && opacity == 1.0
            && blend_mode == BlendMode::Normal
            && dw * 1.5 == sw as f32
            && dh * 1.5 == sh as f32
            && dx.fract() == 0.0
            && dy.fract() == 0.0
        {
            // Keep the exact nearest-neighbour sample pattern for opaque
            // 3:2-scaled images, including fractional scrolling offsets.
            let source_x = ((x_start as f32 - dx) * 1.5).max(0.0);
            let source_y = ((y_start as f32 - dy) * 1.5).max(0.0);
            let source_x_base = source_x as usize;
            let source_y_base = source_y as usize;
            let source_x_odd_adjust = source_x - source_x_base as f32 >= 0.5;
            let source_y_odd_adjust = source_y - source_y_base as f32 >= 0.5;
            let apply_tint = |color: u32, tint: u32| tint_texel(color, tint);
            let tint_opacity = tint.map_or(1.0, |tint| tint_alpha(0xFFFF_FFFF, tint));
            let write_tinted = |destination: &mut u32, source: u32, tint: u32| {
                let color = apply_tint(source, tint);
                *destination = if tint_opacity >= 1.0 {
                    color
                } else {
                    blend_colors(
                        *destination,
                        red(color),
                        green(color),
                        blue(color),
                        tint_opacity,
                    )
                };
            };
            for row in 0..y_count {
                let source_y_offset =
                    row / 2 * 3 + row % 2 + usize::from(row % 2 == 1 && source_y_odd_adjust);
                let source_row = (sy + (source_y_base + source_y_offset).min(sh - 1)) * self.width;
                let destination_row = (y_start + row) * frame.width + x_start;
                let pair_count = x_count / 2;
                if let Some(tint) = tint {
                    for pair in 0..pair_count {
                        let source_pair = source_x_base + pair * 3;
                        let first_x = sx + source_pair.min(sw - 1);
                        let second_x = sx
                            + (source_pair + if source_x_odd_adjust { 2 } else { 1 }).min(sw - 1);
                        let destination_pair = destination_row + pair * 2;
                        write_tinted(
                            &mut frame.pixels[destination_pair],
                            self.pixels[source_row + first_x],
                            tint,
                        );
                        write_tinted(
                            &mut frame.pixels[destination_pair + 1],
                            self.pixels[source_row + second_x],
                            tint,
                        );
                    }
                    if x_count % 2 == 1 {
                        let source_x = sx + (source_x_base + pair_count * 3).min(sw - 1);
                        write_tinted(
                            &mut frame.pixels[destination_row + pair_count * 2],
                            self.pixels[source_row + source_x],
                            tint,
                        );
                    }
                } else {
                    // SIMD consumes complete triplets, including the unused
                    // third pixel. Keep a partial triplet on the scalar tail.
                    let safe_pairs = pair_count.min(sw.saturating_sub(source_x_base) / 3);
                    let vectorized_pairs = if safe_pairs >= 4 {
                        let source_start = source_row + sx + source_x_base;
                        copy_three_to_two(
                            &self.pixels[source_start..],
                            &mut frame.pixels[destination_row..destination_row + safe_pairs * 2],
                            safe_pairs,
                            source_x_odd_adjust,
                        );
                        safe_pairs
                    } else {
                        0
                    };
                    for pair in vectorized_pairs..pair_count {
                        let source_pair = source_x_base + pair * 3;
                        let first_x = sx + source_pair.min(sw - 1);
                        let second_x = sx
                            + (source_pair + if source_x_odd_adjust { 2 } else { 1 }).min(sw - 1);
                        let destination_pair = destination_row + pair * 2;
                        frame.pixels[destination_pair] = self.pixels[source_row + first_x];
                        frame.pixels[destination_pair + 1] = self.pixels[source_row + second_x];
                    }
                    if x_count % 2 == 1 {
                        let source_x = sx + (source_x_base + pair_count * 3).min(sw - 1);
                        frame.pixels[destination_row + pair_count * 2] =
                            self.pixels[source_row + source_x];
                    }
                }
            }
            return;
        }
        if dw * 1.5 == sw as f32 && dh * 1.5 == sh as f32 && dx.fract() == 0.0 && dy.fract() == 0.0
        {
            // Keep their fallback allocation-free, but use the exact 3:2
            // nearest-neighbour sequence instead of float stepping per pixel.
            let source_x = ((x_start as f32 - dx) * 1.5).max(0.0);
            let source_y = ((y_start as f32 - dy) * 1.5).max(0.0);
            let source_x_base = source_x as usize;
            let source_y_base = source_y as usize;
            let source_x_odd_adjust = source_x - source_x_base as f32 >= 0.5;
            let source_y_odd_adjust = source_y - source_y_base as f32 >= 0.5;
            let draw_sample = |source_index: usize, destination: &mut u32| {
                let source = self.pixels[source_index];
                let alpha_byte = source >> 24;
                if alpha_byte == 0 {
                    return;
                }
                let alpha = tint.map_or(alpha_byte as f32 / 255.0, |tint| tint_alpha(source, tint));
                let color = tint.map_or(source, |tint| tint_texel(source, tint));
                *destination = if alpha == 1.0 && opacity == 1.0 && blend_mode == BlendMode::Normal
                {
                    color
                } else {
                    blend_colors_with_mode(
                        *destination,
                        red(color),
                        green(color),
                        blue(color),
                        alpha * opacity,
                        blend_mode,
                    )
                };
            };
            let pair_count = x_count / 2;
            for row in 0..y_count {
                let source_y_offset =
                    row / 2 * 3 + row % 2 + usize::from(row % 2 == 1 && source_y_odd_adjust);
                let source_row =
                    (sy + source_y_base.saturating_add(source_y_offset).min(sh - 1)) * self.width;
                let destination_row = (y_start + row) * frame.width + x_start;
                for pair in 0..pair_count {
                    let source_pair = source_x_base.saturating_add(pair * 3);
                    let first_x = source_pair.min(sw - 1);
                    let second_x = source_pair
                        .saturating_add(1 + usize::from(source_x_odd_adjust))
                        .min(sw - 1);
                    draw_sample(
                        source_row + sx + first_x,
                        &mut frame.pixels[destination_row + pair * 2],
                    );
                    draw_sample(
                        source_row + sx + second_x,
                        &mut frame.pixels[destination_row + pair * 2 + 1],
                    );
                }
                if x_count % 2 == 1 {
                    let source_x = source_x_base.saturating_add(pair_count * 3).min(sw - 1);
                    draw_sample(
                        source_row + sx + source_x,
                        &mut frame.pixels[destination_row + pair_count * 2],
                    );
                }
            }
            return;
        }
        // Non-1:1 sprites are sampled with GL_LINEAR on PC: the texel is
        // bilinear-filtered at the pixel centre, the filter result is rounded
        // to 8 bit (the GL write), then composited with its own alpha.
        // Coverage follows the pixel centre rule (ceil(edge - 0.5)), the same
        // as [`Texture::blit_linear`] and the rotated path's u/v test.
        let x_scale = sw as f32 / dw;
        let y_scale = sh as f32 / dh;
        let minified = is_minified(dw, dh, sw, sh);
        let x_start = (x0 - 0.5).ceil().max(0.0) as usize;
        let y_start = (y0 - 0.5).ceil().max(0.0) as usize;
        let x_count = ((x1 - 0.5).ceil() - x_start as f32).max(0.0).ceil() as usize;
        let y_count = ((y1 - 0.5).ceil() - y_start as f32).max(0.0).ceil() as usize;
        // The column taps depend on x only. They are computed once per chunk of columns (a stack
        // array, no allocation per blit) with the same expressions the per-pixel loop used, so every
        // sample is bit-identical to the per-pixel computation.
        // The column taps depend on x only. They are computed once per blit into the drawing context's
        // work buffer (no allocation once its capacity covers the sprite), with the same expressions
        // the per-pixel loop used, so every sample is bit-identical.
        let frame_width = frame.width;
        let taps = &mut frame.column_taps;
        {
            taps.clear();
            // A sprite never has more columns than the frame it is clipped to: one reservation covers them all.
            taps.reserve(frame_width.max(x_count));
            taps.extend((0..x_count).map(|column| {
                let x = x_start + column;
                let tx = sx as f32 + (x as f32 + 0.5 - dx) * x_scale - 0.5;
                bilinear_axis(tx, self.width, minified)
            }));
            for row in 0..y_count {
                let y = y_start + row;
                let ty = sy as f32 + (y as f32 + 0.5 - dy) * y_scale - 0.5;
                let (top, bottom, fy) = bilinear_axis(ty, self.height, minified);
                let top_offset = top * self.width;
                let bottom_offset = bottom * self.width;
                let destination_row = y * frame.width + x_start;
                let destination = &mut frame.pixels[destination_row..destination_row + x_count];
                for (dst, &(left, right, fx)) in destination.iter_mut().zip(taps.iter()) {
                    let samples = [
                        self.pixels[top_offset + left],
                        self.pixels[top_offset + right],
                        self.pixels[bottom_offset + left],
                        self.pixels[bottom_offset + right],
                    ];
                    let source_pixel = bilinear_mix(samples, fx, fy);
                    let alpha_byte = source_pixel >> 24;
                    if alpha_byte == 0 {
                        continue;
                    }
                    let color = tint.map_or(source_pixel, |tint| tint_texel(source_pixel, tint));
                    let alpha = tint.map_or(alpha_byte as f32 / 255.0, |tint| {
                        tint_alpha(source_pixel, tint)
                    }) * opacity;
                    *dst = if alpha >= 1.0 && blend_mode == BlendMode::Normal {
                        color
                    } else {
                        blend_colors_with_mode(
                            *dst,
                            red(color),
                            green(color),
                            blue(color),
                            alpha,
                            blend_mode,
                        )
                    };
                }
            }
        }
    }
}
