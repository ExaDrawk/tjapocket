use super::*;

#[test]
fn fully_opaque_sprites_preserve_each_blend_mode_at_generic_and_three_to_two_scales() {
    use super::{blend_colors_with_mode, BlendMode, Frame, Texture};
    let destination = 0xFF204060;
    let source = 0xFF507090;
    for mode in [
        BlendMode::Normal,
        BlendMode::Add,
        BlendMode::Multi,
        BlendMode::Sub,
        BlendMode::Screen,
    ] {
        let expected = blend_colors_with_mode(destination, 0x50, 0x70, 0x90, 1.0, mode);
        for size in [2.0, 3.0, 4.0, 6.0] {
            let texture = Texture::solid(3, 3, source);
            let mut pixels = vec![destination; 8 * 8];
            texture.blit_with_opacity_tint_blend(
                &mut Frame::new(&mut pixels, 8, 8),
                0,
                0,
                3,
                3,
                1.0,
                1.0,
                size,
                size,
                1.0,
                None,
                mode,
            );
            assert_eq!(pixels[2 * 8 + 2], expected, "{mode:?} at size {size}");
            assert_eq!(pixels[0], destination);
        }
    }
}

#[test]
fn mirrored_sprite_rotates_after_its_local_horizontal_flip() {
    let texture = Texture::from_argb(2, 2, vec![0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF]);
    let mut pixels = vec![0; 8 * 8];
    texture.blit_rotated_with_opacity_and_tint_flip(
        &mut Frame::new(&mut pixels, 8, 8),
        0,
        0,
        2,
        2,
        4.0,
        4.0,
        2.0,
        2.0,
        90.0,
        1.0,
        None,
        true,
    );
    assert_eq!(
        [
            pixels[3 * 8 + 3],
            pixels[3 * 8 + 4],
            pixels[4 * 8 + 3],
            pixels[4 * 8 + 4]
        ],
        [0xFFFFFFFF, 0xFF00FF00, 0xFF0000FF, 0xFFFF0000]
    );
}

#[test]
fn mirrored_sprites_preserve_all_blend_modes_with_and_without_rotation() {
    let texture = Texture::from_argb(2, 2, vec![0xFF806040, 0x80705030, 0xFF406080, 0x80903070]);
    let flipped = Texture::from_argb(2, 2, vec![0x80705030, 0xFF806040, 0x80903070, 0xFF406080]);
    for mode in [
        BlendMode::Normal,
        BlendMode::Add,
        BlendMode::Multi,
        BlendMode::Sub,
        BlendMode::Screen,
    ] {
        for angle in [0.0, 90.0, 37.0] {
            let mut actual = vec![0xFF204060; 16 * 16];
            let mut expected = actual.clone();
            texture.blit_rotated_with_opacity_tint_blend_flip(
                &mut Frame::new(&mut actual, 16, 16),
                0,
                0,
                2,
                2,
                8.0,
                8.0,
                4.0,
                6.0,
                angle,
                0.5,
                Some(0xFFE0C0A0),
                mode,
                true,
            );
            flipped.blit_rotated_with_opacity_tint_blend(
                &mut Frame::new(&mut expected, 16, 16),
                0,
                0,
                2,
                2,
                8.0,
                8.0,
                4.0,
                6.0,
                angle,
                0.5,
                Some(0xFFE0C0A0),
                mode,
            );
            assert_eq!(actual, expected, "{mode:?}, angle {angle}");
        }
    }
}

#[test]
fn png_padding_and_partial_source_rectangles_never_escape_storage() {
    let texture = Texture::solid(8, 4, 0xFFFF0000);
    for scale in [0.5, 1.0, 1.5] {
        let mut pixels = vec![0; 32 * 16];
        let mut frame = Frame::new(&mut pixels, 32, 16);
        texture.blit(&mut frame, 8, 0, 1, 4, 0.0, 0.0, scale, 4.0 * scale);
        assert!(frame.pixels.iter().all(|pixel| *pixel == 0));
        texture.blit(
            &mut frame,
            usize::MAX,
            usize::MAX,
            usize::MAX,
            usize::MAX,
            0.0,
            0.0,
            4.0,
            4.0,
        );
        texture.blit(&mut frame, 6, 0, 4, 4, 0.0, 0.0, 4.0 * scale, 4.0 * scale);
        assert_eq!(frame.pixels[0], 0xFFFF0000);
        assert_eq!(frame.pixels[(2.0 * scale).ceil() as usize], 0);
    }
}

#[test]
fn three_to_two_copy_preserves_even_and_fractional_samples() {
    for odd_adjust in [false, true] {
        for pairs in [0, 1, 3, 4, 5, 8, 9] {
            let source: Vec<u32> = (0..pairs * 3)
                .map(|index| 0xFF00_0000 | index as u32)
                .collect();
            let mut destination = vec![0; pairs * 2];
            copy_three_to_two(&source, &mut destination, pairs, odd_adjust);
            let expected: Vec<_> = (0..pairs)
                .flat_map(|pair| {
                    [
                        source[pair * 3],
                        source[pair * 3 + 1 + usize::from(odd_adjust)],
                    ]
                })
                .collect();
            assert_eq!(destination, expected, "pairs={pairs}, odd={odd_adjust}");
        }
    }
}

#[test]
fn scaled_opaque_blit_matches_generic_reference_when_clipped() {
    let width = 19;
    let height = 15;
    let texture = Texture::from_argb(
        width,
        height,
        (0..width * height)
            .map(|index| 0xFF00_0000 | ((index as u32 * 0x0003_0507) & 0x00FF_FFFF))
            .collect(),
    );
    assert!(texture.opaque);

    for (dx, dy, dw, dh) in [
        (-1.25, 2.25, 11.3, 9.7),
        (2.75, -1.5, 10.1, 8.4),
        (8.125, 7.75, 12.25, 9.5),
    ] {
        let initial: Vec<u32> = (0..23 * 17)
            .map(|index| 0xFF10_2030 | ((index as u32 * 0x0001_0307) & 0x000F_0F0F))
            .collect();
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 23, 17);
            texture.blit(&mut frame, 2, 1, 15, 12, dx, dy, dw, dh);
        }
        {
            let mut frame = Frame::new(&mut reference, 23, 17);
            reference_scaled_blit(
                &mut frame, &texture, 2, 1, 15, 12, dx, dy, dw, dh, 1.0, None,
            );
        }
        assert_eq!(optimized, reference, "clipped opaque blit at ({dx}, {dy})");
    }
}

#[test]
fn retained_layers_preserve_alpha_without_black_edges() {
    // Storage is premultiplied: 255 red at half coverage is 128 premultiplied.
    let red_half = blend_colors(0, 255, 0, 0, 0.5);
    assert_eq!(red_half, 0x80800000);
    let stacked = blend_colors(red_half, 0, 255, 0, 0.5);
    assert!((stacked >> 24) >= 191 && (stacked >> 24) <= 192);
    assert_eq!(premultiply_argb(0x80332211), 0x801A1109);
    assert_eq!(premultiply_argb(0xAA0000FF), 0xAA0000AA);
    assert_eq!(premultiply_argb(0x0000FFFF), 0);
    assert_eq!(premultiply_argb(0xFF123456), 0xFF123456);
    assert_eq!(
        blend_colors(0xFF0000FF, 255, 0, 0, 0.5),
        0xFF80007F,
        "the 8-bit premultiplied source and 8-bit destination factor blend"
    );
    assert_eq!(
        blend_colors(0xFFE7A780, 0, 0, 0, 0.6),
        0xFF5C4333,
        "the OpenTaiko confirmation veil keeps (92, 67, 51) at the background origin"
    );
}

#[test]
fn additive_light_on_a_transparent_layer_keeps_its_alpha_and_the_backdrop_adds_it() {
    // A black additive sprite leaves a transparent layer transparent (no black box).
    assert_eq!(blend_colors_with_mode(0, 0, 0, 0, 1.0, BlendMode::Add), 0);
    assert_eq!(
        blend_colors_with_mode(0xFF00_0000, 0, 0, 0, 1.0, BlendMode::Add),
        0xFF00_0000
    );
    // Warm light lands as premultiplied colour with alpha 0.
    let light = blend_colors_with_mode(0, 255, 128, 0, 1.0, BlendMode::Add);
    assert_eq!(light, 0x00FF_8000);
    assert_eq!(straight_argb(light), 0);
    // Source-over onto an opaque backdrop (the device composite) equals OpenTaiko's
    // additive back-buffer draw: backdrop + light, saturated per channel.
    let backdrop = 0xFF40_4040u32;
    let over = |p: u32, b: u32| {
        let a = p >> 24;
        let mut out = 0xFF00_0000u32;
        for shift in [16u32, 8, 0] {
            let v = ((p >> shift) & 0xFF) + ((b >> shift) & 0xFF) * (255 - a) / 255;
            out |= v.min(255) << shift;
        }
        out
    };
    assert_eq!(over(light, backdrop), 0xFFFF_C040);
    // A straight sprite over a transparent layer is unchanged in meaning (Normal).
    assert_eq!(straight_argb(blend_colors(0, 255, 0, 0, 1.0)), 0xFFFF_0000);
}

#[test]
fn linear_blit_samples_pixel_centers_and_clamps_texture_edges() {
    let texture = Texture::from_argb(2, 1, vec![0xFFFF0000, 0xFF0000FF]);
    let mut pixels = vec![0xFF000000; 3];
    texture.blit_linear(
        &mut Frame::new(&mut pixels, 3, 1),
        0,
        0,
        2,
        1,
        0.0,
        0.0,
        3.0,
        1.0,
    );
    assert_eq!(pixels, [0xFFFF0000, 0xFF800080, 0xFF0000FF]);
}

#[test]
fn identity_white_tint_matches_untinted_copy_spans_and_rotated_blits() {
    let texture = Texture::from_argb(
        3,
        2,
        vec![
            0xFF123456, 0x80765432, 0, 0xFFFFFFFF, 0xFF334455, 0x20445566,
        ],
    );
    assert_eq!(non_identity_tint(Some(0xFFFFFFFF)), None);
    assert_eq!(non_identity_tint(Some(0x00FFFFFF)), None);
    assert_eq!(non_identity_tint(Some(0xFF808080)), Some(0xFF808080));
    for white in [0xFFFFFFFF, 0x00FFFFFF] {
        for opacity in [0.5, 1.0] {
            for scale in [1.0, 1.5] {
                let mut plain = [0xFF102030; 80];
                let mut tinted = plain;
                texture.blit_with_opacity(
                    &mut Frame::new(&mut plain, 10, 8),
                    0,
                    0,
                    3,
                    2,
                    0.0,
                    0.0,
                    3.0 * scale,
                    2.0 * scale,
                    opacity,
                );
                texture.blit_tinted_with_opacity(
                    &mut Frame::new(&mut tinted, 10, 8),
                    0,
                    0,
                    3,
                    2,
                    0.0,
                    0.0,
                    3.0 * scale,
                    2.0 * scale,
                    opacity,
                    white,
                );
                assert_eq!(plain, tinted);
            }
            for angle in [0.0, 27.0] {
                for flip in [false, true] {
                    let mut plain = [0xFF102030; 80];
                    let mut tinted = plain;
                    texture.blit_rotated_with_opacity_and_tint_flip(
                        &mut Frame::new(&mut plain, 10, 8),
                        0,
                        0,
                        3,
                        2,
                        5.0,
                        4.0,
                        3.0,
                        2.0,
                        angle,
                        opacity,
                        None,
                        flip,
                    );
                    texture.blit_rotated_with_opacity_and_tint_flip(
                        &mut Frame::new(&mut tinted, 10, 8),
                        0,
                        0,
                        3,
                        2,
                        5.0,
                        4.0,
                        3.0,
                        2.0,
                        angle,
                        opacity,
                        Some(white),
                        flip,
                    );
                    assert_eq!(plain, tinted);
                }
            }
        }
    }
}

#[test]
fn scoped_actor_opacity_composites_each_overlapping_texture_and_restores_state() {
    let red_texture = Texture::solid(1, 1, 0xFFFF0000);
    let green_texture = Texture::solid(1, 1, 0xFF00FF00);
    let mut pixels = [0xFF0000FF; 2];
    let mut frame = Frame::new(&mut pixels, 2, 1);
    frame.with_opacity(0.5, |frame| {
        red_texture.blit(frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0);
        green_texture.blit(frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0);
        frame.with_opacity(0.5, |frame| {
            red_texture.blit(frame, 0, 0, 1, 1, 1.0, 0.0, 1.0, 1.0);
        });
        assert_eq!(frame.draw_opacity(), 0.5);
    });
    assert_eq!(frame.draw_opacity(), 1.0);
    let red_over_blue = blend_colors(0xFF0000FF, 255, 0, 0, 0.5);
    assert_eq!(pixels[0], blend_colors(red_over_blue, 0, 255, 0, 0.5));
    assert_eq!(pixels[1], blend_colors(0xFF0000FF, 255, 0, 0, 0.25));
}

#[test]
fn scoped_opacity_matches_explicit_rotated_and_axis_aligned_sprite_opacity() {
    let texture = Texture::from_argb(2, 2, vec![0x80FF0000, 0xFF00FF00, 0xFFFFFFFF, 0]);
    for angle in [0.0, 27.0] {
        for flip_x in [false, true] {
            let mut scoped = [0xFF102030; 64];
            let mut explicit = scoped;
            Frame::new(&mut scoped, 8, 8).with_opacity(0.5, |frame| {
                texture.blit_rotated_with_opacity_and_tint_flip(
                    frame, 0, 0, 2, 2, 4.0, 4.0, 4.0, 4.0, angle, 0.8, None, flip_x,
                );
            });
            texture.blit_rotated_with_opacity_and_tint_flip(
                &mut Frame::new(&mut explicit, 8, 8),
                0,
                0,
                2,
                2,
                4.0,
                4.0,
                4.0,
                4.0,
                angle,
                0.4,
                None,
                flip_x,
            );
            assert_eq!(scoped, explicit, "angle={angle}, flip={flip_x}");
        }
    }
}
use tja_core::NoteType;

/// A 1:1 blit at any (possibly fractional) origin. GL samples linearly,
/// so a fractional origin blends the two neighbouring texels; an integral
/// origin samples exactly (bilinear weights 0/1).
#[allow(clippy::too_many_arguments)]
fn reference_unit_scale_blit(
    frame: &mut Frame,
    texture: &Texture,
    sx: usize,
    sy: usize,
    sw: usize,
    sh: usize,
    dx: f32,
    dy: f32,
) {
    let dx = dx - frame.origin_x;
    let dy = dy - frame.origin_y;
    let x0 = (dx - 0.5).ceil().max(0.0);
    let y0 = (dy - 0.5).ceil().max(0.0);
    let x1 = (dx + sw as f32 - 0.5).ceil().min(frame.width as f32);
    let y1 = (dy + sh as f32 - 0.5).ceil().min(frame.height as f32);
    let x_start = x0 as usize;
    let y_start = y0 as usize;
    let x_count = (x1 - x0).ceil() as usize;
    let y_count = (y1 - y0).ceil() as usize;
    for row in 0..y_count {
        let ty = (y_start as f32 + row as f32 + 0.5 - dy) + sy as f32 - 0.5;
        let target_start = (y_start + row) * frame.width + x_start;
        for column in 0..x_count {
            let tx = (x_start as f32 + column as f32 + 0.5 - dx) + sx as f32 - 0.5;
            let color = texture.sample_bilinear(tx, ty);
            let alpha = color >> 24;
            if alpha == 0 {
                continue;
            }
            let destination = &mut frame.pixels[target_start + column];
            if alpha == 0xFF {
                *destination = color;
            } else {
                *destination = blend(
                    *destination,
                    red(color),
                    green(color),
                    blue(color),
                    alpha as f32 / 255.0,
                );
            }
        }
    }
}

/// The generic scaled path's bilinear compositor, written out
/// independently of the production loop.
#[allow(clippy::too_many_arguments)]
fn reference_scaled_blit(
    frame: &mut Frame,
    texture: &Texture,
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
    let ix = sw as f32 / dw;
    let iy = sh as f32 / dh;
    let dx = dx - frame.origin_x;
    let dy = dy - frame.origin_y;
    let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
    let tint = non_identity_tint(tint);
    let x0 = (dx - 0.5).ceil().max(0.0);
    let y0 = (dy - 0.5).ceil().max(0.0);
    let x1 = (dx + dw - 0.5).ceil().min(frame.width as f32);
    let y1 = (dy + dh - 0.5).ceil().min(frame.height as f32);
    let x_start = x0 as usize;
    let y_start = y0 as usize;
    let x_count = (x1 - x0).ceil() as usize;
    let y_count = (y1 - y0).ceil() as usize;
    let minified = is_minified(dw, dh, sw, sh);
    for row in 0..y_count {
        let ty = sy as f32 + (y_start as f32 + row as f32 + 0.5 - dy) * iy - 0.5;
        for column in 0..x_count {
            let tx = sx as f32 + (x_start as f32 + column as f32 + 0.5 - dx) * ix - 0.5;
            let color = if minified {
                texture.sample_bilinear_minified(tx, ty)
            } else {
                texture.sample_bilinear(tx, ty)
            };
            let alpha = tint.map_or((color >> 24) as f32 / 255.0, |tint| tint_alpha(color, tint));
            if alpha != 0.0 {
                let color = tint.map_or(color, |tint| tint_texel(color, tint));
                let destination =
                    &mut frame.pixels[(y_start + row) * frame.width + x_start + column];
                *destination = blend_colors_with_mode(
                    *destination,
                    red(color),
                    green(color),
                    blue(color),
                    alpha * opacity,
                    BlendMode::Normal,
                );
            }
        }
    }
}

/// The pre-bilinear nearest sampler, kept for the 3:2 fast paths.
#[allow(clippy::too_many_arguments)]
fn reference_nearest_scaled_blit(
    frame: &mut Frame,
    texture: &Texture,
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
    let xr = sw as f32 / dw;
    let yr = sh as f32 / dh;
    let opacity = opacity.clamp(0.0, 1.0) * frame.draw_opacity();
    let tint = non_identity_tint(tint);
    let x0 = dx.max(0.0);
    let y0 = dy.max(0.0);
    let x1 = (dx + dw).min(frame.width as f32);
    let y1 = (dy + dh).min(frame.height as f32);
    let x_start = x0 as usize;
    let y_start = y0 as usize;
    let x_count = (x1 - x0).ceil() as usize;
    let y_count = (y1 - y0).ceil() as usize;
    let mut source_y = ((y0 - dy) * yr).max(0.0);
    for row in 0..y_count {
        let sy_i = sy + (source_y as usize).min(sh - 1);
        let mut source_x = ((x0 - dx) * xr).max(0.0);
        for column in 0..x_count {
            let sx_i = sx + (source_x as usize).min(sw - 1);
            let color = texture.pixels[sy_i * texture.width + sx_i];
            let alpha = color >> 24;
            if alpha != 0 {
                let tinted = tint.map_or(color, |tint| tint_texel(color, tint));
                let alpha = tint.map_or(alpha as f32 / 255.0, |tint| tint_alpha(color, tint));
                let destination =
                    &mut frame.pixels[(y_start + row) * frame.width + x_start + column];
                *destination = if alpha == 1.0 && opacity == 1.0 {
                    tinted
                } else {
                    blend_colors_with_mode(
                        *destination,
                        red(tinted),
                        green(tinted),
                        blue(tinted),
                        alpha * opacity,
                        BlendMode::Normal,
                    )
                };
            }
            source_x += xr;
        }
        source_y += yr;
    }
}

#[test]
fn arbitrary_scale_indexed_spans_preserve_accumulated_samples() {
    let source: Vec<u32> = (0..256 * 12)
        .map(|index| {
            let x = index % 256;
            let alpha = if (32..70).contains(&x) {
                255
            } else if (155..178).contains(&x) {
                127
            } else {
                0
            };
            (alpha << 24) | ((index as u32 * 0x010307) & 0x00FFFFFF)
        })
        .collect();
    let texture = Texture::from_argb(256, 12, source);
    assert!(texture.alpha_spans_indexed);
    for (scale_x, scale_y) in [(0.65, 0.65), (0.43, 1.3), (1.7, 3.5), (0.1, 0.37)] {
        for (dx, dy) in [(-13.75, -1.25), (7.3, 2.7), (200.25, 46.5)] {
            for opacity in [0.37, 1.0] {
                for tint in [None, Some(0xFF80C060)] {
                    let mut actual = vec![0xFF193357; 211 * 51];
                    let mut expected = actual.clone();
                    texture.blit_with_opacity_tint_blend(
                        &mut Frame::new(&mut actual, 211, 51),
                        8,
                        2,
                        244,
                        9,
                        dx,
                        dy,
                        244.0 * scale_x,
                        9.0 * scale_y,
                        opacity,
                        tint,
                        BlendMode::Normal,
                    );
                    reference_scaled_blit(
                        &mut Frame::new(&mut expected, 211, 51),
                        &texture,
                        8,
                        2,
                        244,
                        9,
                        dx,
                        dy,
                        244.0 * scale_x,
                        9.0 * scale_y,
                        opacity,
                        tint,
                    );
                    assert_eq!(actual, expected, "scale={scale_x},{scale_y} position={dx},{dy} opacity={opacity} tint={tint:?}");
                }
            }
        }
    }
}

fn reference_fill_rect(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, color: u32) {
    let x0 = (x - frame.origin_x).max(0.0) as i32;
    let y0 = (y - frame.origin_y).max(0.0) as i32;
    let x1 = ((x + w - frame.origin_x).min(frame.width as f32)) as i32;
    let y1 = ((y + h - frame.origin_y).min(frame.height as f32)) as i32;
    for yy in y0..y1 {
        for xx in x0..x1 {
            frame.set(xx, yy, color);
        }
    }
}

fn reference_fill_circle(frame: &mut Frame, cx: f32, cy: f32, radius: f32, color: u32) {
    if radius <= 0.0 {
        return;
    }
    let cx = cx - frame.origin_x;
    let cy = cy - frame.origin_y;
    let y0 = (cy - radius).floor().max(0.0) as i32;
    let y1 = ((cy + radius).ceil() as i32).min(frame.height as i32 - 1);
    let alpha = ((color >> 24) & 0xFF) as f32 / 255.0;
    let (nr, ng, nb) = (red(color), green(color), blue(color));
    for yy in y0..=y1 {
        let dy = yy as f32 - cy;
        let half_width = (radius * radius - dy * dy).sqrt();
        if !half_width.is_finite() || half_width < 0.0 {
            continue;
        }
        let x0 = (cx - half_width).ceil().max(0.0) as i32;
        let x1 = ((cx + half_width).floor() as i32).min(frame.width as i32 - 1);
        for xx in x0..=x1 {
            let idx = yy as usize * frame.width + xx as usize;
            frame.pixels[idx] = blend(frame.pixels[idx], nr, ng, nb, alpha);
        }
    }
}

#[test]
fn notes_approach_the_judge_line_over_time() {
    let layout = GameplayLayout::default();
    let x_future = note_x(&layout, 1000.0, 500.0, 120.0, 1.0);
    let x_now = note_x(&layout, 1000.0, 1000.0, 120.0, 1.0);
    assert!(x_future > layout.judge_x);
    assert_eq!(x_now, layout.judge_x);
    // 500ms at 120bpm = exactly one beat
    assert!((x_future - layout.judge_x - layout.px_per_beat).abs() < 1e-3);
}

#[test]
fn normal_bar_position_matches_note_timing() {
    let layout = GameplayLayout::default();
    let course = TjaCourse::default();
    let bar = TjaBar {
        time_ms: 1000.0,
        bpm: 120.0,
        ..TjaBar::at(1000.0, true)
    };
    assert!(
        (bar_x(&layout, &course, &bar, 500.0, 0) - note_x(&layout, 1000.0, 500.0, 120.0, 1.0))
            .abs()
            < 1e-3
    );
}

#[test]
fn note_and_bar_distances_use_opentaiko_integer_chip_positions() {
    let layout = GameplayLayout::default();
    let course = TjaCourse::default();
    let mut note = TjaNote::at(1234.567, NoteType::Don);
    note.bpm = 123.0;
    note.scroll = 1.17;
    note.scroll_y = 0.35;
    let (x, y) = note_position(&layout, &course, &note, 321.987, -1);
    assert_eq!((x - layout.judge_x).fract(), 0.0);
    assert_eq!((y - layout.note_y).fract(), 0.0);

    let bar = TjaBar {
        time_ms: 1234.567,
        bpm: 123.0,
        scroll: 1.17,
        ..TjaBar::at(1234.567, true)
    };
    assert_eq!(
        (bar_x(&layout, &course, &bar, 321.987, -1) - layout.judge_x).fract(),
        0.0
    );
}

#[test]
fn complex_scroll_y_is_independent_of_horizontal_scroll() {
    let layout = GameplayLayout::default();
    let course = TjaCourse::default();
    let mut note = TjaNote::at(1000.0, NoteType::Don);
    note.bpm = 120.0;
    note.scroll = 2.0;
    note.scroll_y = 3.0;
    let (x, y) = note_position(&layout, &course, &note, 0.0, -1);
    assert_eq!(x - layout.judge_x, 1440.0);
    assert_eq!(y - layout.note_y, 2160.0);
}

#[test]
fn note_motion_per_second_matches_opentaiko_scroll_modes() {
    let layout = GameplayLayout::default();
    assert_eq!(
        note_motion_per_second(&layout, 120.0, 120.0, 2.0, 3.0, ScrollMode::Normal, 0),
        (-1440.0, -2160.0)
    );
    assert_eq!(
        note_motion_per_second(&layout, 120.0, 120.0, 2.0, 3.0, ScrollMode::Bm, 0),
        (-720.0, 0.0)
    );
    assert_eq!(
        note_motion_per_second(&layout, 120.0, 120.0, 2.0, 3.0, ScrollMode::Hb, 0),
        (-1440.0, -2160.0)
    );
}

#[test]
fn screen_obscuring_rolls_follow_opentaiko_hide_rule() {
    let args = (
        (-200.0, 286.0),
        (2200.0, 286.0),
        1500.0,
        2000.0,
        (1920.0, 1080.0),
        (195.0, 195.0),
        (523.0, 286.0),
    );
    assert!(!show_roll_body(
        args.0,
        args.1,
        (-300.0, 0.0),
        (-300.0, 0.0),
        args.2,
        args.3,
        3000.0,
        args.4,
        args.5,
        args.6,
    ));
    assert!(show_roll_body(
        args.0,
        args.1,
        (0.0, -300.0),
        (0.0, -300.0),
        args.2,
        args.3,
        3000.0,
        args.4,
        args.5,
        args.6,
    ));
    assert!(show_roll_body(
        args.0,
        args.1,
        (-300.0, 0.0),
        (-300.0, 0.0),
        2500.0,
        args.3,
        3000.0,
        args.4,
        args.5,
        args.6,
    ));
    assert!(show_roll_body(
        (200.0, 286.0),
        (1700.0, 286.0),
        (-300.0, 0.0),
        (-300.0, 0.0),
        args.2,
        args.3,
        3000.0,
        args.4,
        args.5,
        args.6,
    ));
}

#[test]
fn circle_rasterizer_stays_inside_bounds() {
    let mut px = vec![0xFF00_0000_u32; 100 * 100];
    {
        let mut frame = Frame::new(&mut px, 100, 100);
        frame.fill_circle(50.0, 50.0, 30.0, 0xFFFF0000);
        frame.fill_circle(-10.0, 50.0, 30.0, 0xFF00FF00); // clipped
    }
    let reds = px.iter().filter(|&&p| p == 0xFFFF0000).count();
    assert!(reds > 1000 && reds < 100 * 100);
    // clipped circle drew nothing off-screen (no panic is the real check)
}

#[test]
fn optimized_primitives_preserve_reference_pixels() {
    let initial = 0xFF12_3456;
    let mut optimized = vec![initial; 31 * 23];
    let mut reference = optimized.clone();
    {
        let mut frame = Frame::new_viewport(&mut optimized, 31, 23, 10.0, 20.0);
        frame.fill_rect(-5.0, 17.0, 12.0, 8.0, 0xFFEEDDCC);
        frame.fill_rect(13.25, 21.5, 8.75, 4.5, 0xFF102030);
        frame.fill_circle(19.0, 27.0, 6.5, 0xFFCC3311);
        frame.fill_circle(8.0, 21.0, 7.0, 0x8011AAEE);
    }
    {
        let mut frame = Frame::new_viewport(&mut reference, 31, 23, 10.0, 20.0);
        reference_fill_rect(&mut frame, -5.0, 17.0, 12.0, 8.0, 0xFFEEDDCC);
        reference_fill_rect(&mut frame, 13.25, 21.5, 8.75, 4.5, 0xFF102030);
        reference_fill_circle(&mut frame, 19.0, 27.0, 6.5, 0xFFCC3311);
        reference_fill_circle(&mut frame, 8.0, 21.0, 7.0, 0x8011AAEE);
    }
    assert_eq!(optimized, reference);
}

#[test]
fn texture_opacity_composites_source_alpha() {
    let mut px = vec![0xFF00_00FFu32];
    let texture = Texture::solid(1, 1, 0x80FF_0000);
    {
        let mut frame = Frame::new(&mut px, 1, 1);
        texture.blit_with_opacity(&mut frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0, 1.0);
    }
    let red = (px[0] >> 16) & 0xFF;
    let blue = px[0] & 0xFF;
    assert!((127..=128).contains(&red));
    assert!((126..=128).contains(&blue));
}

#[test]
fn tint_matches_the_reference_rounding_and_keeps_its_alpha() {
    // Pixel-comparison REPORT §3: the Gauge ramp at 251 under a 200 tint.
    assert_eq!(tint_mul(251, 200), 197);
    assert_eq!(tint_mul(247, 200), 194);
    assert_eq!(tint_mul(253, 139), 138);
    assert_eq!(tint_texel(0xC8FB9633, 0xFFC80000) & 0x00FF_FFFF, 0x00C50000);
    // Tint alpha is the shader's `tex.a * color.a`, not dropped.
    let texture = Texture::from_argb(1, 1, vec![0x80FF8040]);
    let mut pixels = vec![0xFF00_0000u32];
    texture.blit_tinted_with_opacity(
        &mut Frame::new(&mut pixels, 1, 1),
        0,
        0,
        1,
        1,
        0.0,
        0.0,
        1.0,
        1.0,
        1.0,
        0x80C0_4020,
    );
    // a = 128/255 * 128/255; rgb = round(texel * tint / 255).
    let expected = blend_colors(
        0xFF00_0000,
        tint_mul(0xFF, 0xC0),
        tint_mul(0x80, 0x40),
        tint_mul(0x40, 0x20),
        (128.0 / 255.0) * (128.0 / 255.0),
    );
    assert_eq!(pixels[0], expected);
    // `0x00RRGGBB` is the codebase's SetColor form: alpha unset, opaque.
    let mut plain = vec![0xFF00_0000u32];
    Texture::from_argb(1, 1, vec![0x80FF8040]).blit_tinted_with_opacity(
        &mut Frame::new(&mut plain, 1, 1),
        0,
        0,
        1,
        1,
        0.0,
        0.0,
        1.0,
        1.0,
        1.0,
        0x00C0_4020,
    );
    assert_eq!(
        plain[0],
        blend_colors(
            0xFF00_0000,
            tint_mul(0xFF, 0xC0),
            tint_mul(0x80, 0x40),
            tint_mul(0x40, 0x20),
            128.0 / 255.0
        )
    );
}

#[test]
fn minified_sprites_use_eight_bit_subtexel_weights() {
    // A 2x2 texture: R = 0/64, G = 0/64, so the horizontal mix shows the
    // weight directly.
    let texture = Texture::from_argb(
        2,
        2,
        vec![0xFF00_0000, 0xFF40_0000, 0xFF00_0000, 0xFF40_0000],
    );
    // Full-precision texel coordinate: 10% into the first texel.
    let full = texture.sample_bilinear(0.1, 0.0);
    assert_eq!((full >> 16) & 0xFF, 6); // 64 * 0.1 = 6.4 -> 6
                                        // Minified: weights land on the 1/256 grid (26/256 -> 6.5 -> 6).
    let minified = texture.sample_bilinear_minified(0.25, 0.0);
    let quantized: f32 = 64.0 * 64.0 / 256.0;
    assert_eq!((minified >> 16) & 0xFF, quantized.round() as u32);
    assert_eq!(subtexel_weight(0.25), 64.0 / 256.0);
    assert_eq!(subtexel_weight(0.1), 26.0 / 256.0);
    assert_eq!(subtexel_weight(0.5), 0.5);
    // A weight that rounds up to the next texel (255.5/256).
    assert_eq!(subtexel_weight(0.9985), 1.0);
    // Halfway weights are identical in both models.
    assert_eq!(
        texture.sample_bilinear(0.5, 0.5),
        texture.sample_bilinear_minified(0.5, 0.5)
    );

    // The minified blit path picks the quantized weights; a magnified one
    // keeps full precision.
    let source: Vec<u32> = (0..7 * 7)
        .map(|index| 0xFF00_0000 | (((index * 37) as u32) & 0x00FF_FFFF))
        .collect();
    let texture = Texture::from_argb(7, 7, source);
    let mut minified = vec![0u32; 3 * 3];
    texture.blit_linear(
        &mut Frame::new(&mut minified, 3, 3),
        0,
        0,
        7,
        7,
        0.0,
        0.0,
        3.0,
        3.0,
    );
    for y in 0..3 {
        for x in 0..3 {
            let tx = 0.5 * (7.0 / 3.0) - 0.5 + x as f32 * (7.0 / 3.0);
            let ty = 0.5 * (7.0 / 3.0) - 0.5 + y as f32 * (7.0 / 3.0);
            assert_eq!(
                minified[y * 3 + x],
                texture.sample_bilinear_minified(tx, ty),
                "minified sample {x},{y}"
            );
        }
    }
    let mut magnified = vec![0u32; 14 * 14];
    texture.blit_linear(
        &mut Frame::new(&mut magnified, 14, 14),
        0,
        0,
        7,
        7,
        0.0,
        0.0,
        14.0,
        14.0,
    );
    for y in 0..14 {
        for x in 0..14 {
            let tx = 0.5 * 0.5 - 0.5 + x as f32 * 0.5;
            let ty = 0.5 * 0.5 - 0.5 + y as f32 * 0.5;
            assert_eq!(
                magnified[y * 14 + x],
                texture.sample_bilinear(tx, ty),
                "magnified sample {x},{y}"
            );
        }
    }
}

#[test]
fn fractional_origins_bilinear_and_integral_ones_copy_exactly() {
    let source: Vec<u32> = (0..8 * 2)
        .map(|index| 0xFF00_0000 | (((index as u32) * 0x0001_0307) & 0x00FF_FFFF))
        .collect();
    let texture = Texture::from_argb(8, 2, source.clone());
    let mut integral = vec![0x8000_0000u32; 10 * 4];
    texture.blit_with_opacity_tint_blend(
        &mut Frame::new(&mut integral, 10, 4),
        0,
        0,
        8,
        2,
        1.0,
        1.0,
        8.0,
        2.0,
        1.0,
        None,
        BlendMode::Normal,
    );
    for y in 0..2 {
        for x in 0..8 {
            assert_eq!(
                integral[(y + 1) * 10 + x + 1],
                source[y * 8 + x],
                "1:1 integral copy at {x},{y}"
            );
        }
    }
    // A half-pixel origin is a 50/50 blend under GL_LINEAR.
    let mut fractional = vec![0u32; 10 * 4];
    texture.blit_with_opacity_tint_blend(
        &mut Frame::new(&mut fractional, 10, 4),
        0,
        0,
        8,
        2,
        1.5,
        1.0,
        8.0,
        2.0,
        1.0,
        None,
        BlendMode::Normal,
    );
    let left = source[0];
    let right = source[1];
    let blended = fractional[10 + 2];
    assert_ne!(blended, left);
    for shift in [16, 8, 0] {
        let a = (left >> shift) & 0xFF;
        let b = (right >> shift) & 0xFF;
        let expected = (a as f32 * 0.5 + b as f32 * 0.5 + 0.5) as u32;
        assert_eq!((blended >> shift) & 0xFF, expected, "channel {shift}");
    }
}

#[test]
fn rotated_linear_blit_blends_between_texels() {
    let texture = Texture::from_argb(
        2,
        2,
        vec![0xFFFF_FFFF, 0xFF00_0000, 0xFF00_0000, 0xFFFF_FFFF],
    );
    let mut nearest = vec![0u32; 32 * 32];
    let mut linear = vec![0u32; 32 * 32];
    texture.blit_rotated_with_opacity_and_tint_flip(
        &mut Frame::new(&mut nearest, 32, 32),
        0,
        0,
        2,
        2,
        16.0,
        16.0,
        28.0,
        28.0,
        30.0,
        1.0,
        None,
        false,
    );
    texture.blit_rotated_linear(
        &mut Frame::new(&mut linear, 32, 32),
        0,
        0,
        2,
        2,
        16.0,
        16.0,
        28.0,
        28.0,
        30.0,
        1.0,
        None,
        BlendMode::Normal,
    );
    // Nearest keeps the checker hard; bilinear produces intermediate greys.
    assert!(linear
        .iter()
        .any(|pixel| pixel >> 24 == 0xFF && (1..255).contains(&(pixel & 0xFF))));
    assert!(!nearest
        .iter()
        .any(|pixel| pixel >> 24 == 0xFF && (1..255).contains(&(pixel & 0xFF))));
    assert!(linear.contains(&0xFFFF_FFFF));
}

#[test]
fn clip_rectangles_cut_rect_fills_textures_and_restore_after_scope() {
    let texture = Texture::solid(8, 8, 0xFFFF_FFFF);
    let mut pixels = vec![0u32; 16 * 16];
    let mut frame = Frame::new(&mut pixels, 16, 16);
    frame.set_clip(4.0, 4.0, 6.0, 6.0);
    frame.fill_rect(0.0, 0.0, 16.0, 16.0, 0xFFFF_0000);
    texture.blit_with_opacity_tint_blend(
        &mut frame,
        0,
        0,
        8,
        8,
        0.0,
        0.0,
        8.0,
        8.0,
        1.0,
        None,
        BlendMode::Normal,
    );
    assert_eq!(frame.pixels[0], 0);
    assert_eq!(frame.pixels[3 * 16 + 3], 0);
    assert_eq!(frame.pixels[4 * 16 + 4], 0xFFFF_FFFF);
    assert_eq!(frame.pixels[7 * 16 + 7], 0xFFFF_FFFF);
    // The fill covers the rest of the clip; the texture stops at 8.
    assert_eq!(frame.pixels[8 * 16 + 8], 0xFFFF_0000);
    assert_eq!(frame.pixels[9 * 16 + 9], 0xFFFF_0000);
    assert_eq!(frame.pixels[10 * 16 + 10], 0);
    frame.clear_clip();
    // `with_clip` restores the outer rectangle even after a nested one.
    frame.with_clip(0.0, 0.0, 2.0, 2.0, |frame| {
        frame.with_clip(0.0, 0.0, 1.0, 1.0, |frame| {
            frame.fill_rect(0.0, 0.0, 16.0, 16.0, 0xFF00_FF00);
        });
        frame.fill_rect(1.0, 1.0, 8.0, 8.0, 0xFF00_00FF);
    });
    assert_eq!(frame.pixels[0], 0xFF00_FF00);
    assert_eq!(frame.pixels[16 + 1], 0xFF00_00FF);
    assert_eq!(frame.pixels[2 * 16 + 2], 0);
}

#[test]
fn unit_scale_blit_keeps_nearest_clipping() {
    let texture = Texture::solid(3, 2, 0xFFFF_0000);
    let mut px = vec![0xFF00_00FFu32; 5 * 4];
    {
        let mut frame = Frame::new(&mut px, 5, 4);
        texture.blit(&mut frame, 0, 0, 3, 2, 1.25, 1.5, 3.0, 2.0);
    }
    for y in 0..4 {
        for x in 0..5 {
            let expected = if (1..4).contains(&x) && (1..3).contains(&y) {
                0xFFFF_0000
            } else {
                0xFF00_00FF
            };
            assert_eq!(px[y * 5 + x], expected, "pixel ({x},{y})");
        }
    }
}

#[test]
fn opaque_fullscreen_three_to_two_blit_keeps_nearest_samples() {
    let texture = Texture::from_argb(6, 6, (0..36).map(|pixel| 0xFF00_0000 | pixel).collect());
    let mut pixels = vec![0; 4 * 4];
    {
        let mut frame = Frame::new(&mut pixels, 4, 4);
        texture.blit(&mut frame, 0, 0, 6, 6, 0.0, 0.0, 4.0, 4.0);
    }

    let samples = [0, 1, 3, 4];
    let expected = samples
        .iter()
        .flat_map(|&y| samples.iter().map(move |&x| 0xFF00_0000 | (y * 6 + x)))
        .collect::<Vec<_>>();
    assert_eq!(pixels, expected);

    let mut repeated = vec![0xFF12_3456; 4 * 4];
    {
        let mut frame = Frame::new(&mut repeated, 4, 4);
        texture.blit(&mut frame, 0, 0, 6, 6, 0.0, 0.0, 4.0, 4.0);
    }
    assert_eq!(repeated, expected);
}

#[test]
fn tiled_three_to_two_blit_matches_fractional_scroll_reference() {
    let texture = Texture::from_argb(
        48,
        27,
        (0..48 * 27)
            .map(|pixel| 0xFF00_0000 | pixel as u32)
            .collect(),
    );
    assert!(texture.prepare_tiled_three_to_two());
    let width = 32;
    let height = 18;
    let tile_width = texture.width as f32 * 1080.0 / texture.height as f32;
    let gs = height as f32 / 1080.0;
    for scroll in [0.0, 0.25, 0.49, 0.5, 0.99, 1.0, 1.5, 2.9, 3.0, 47.99] {
        let initial = vec![0xFF12_3456; width * height];
        let mut optimized = initial.clone();
        let mut reference = initial;
        let logical_scroll = scroll * tile_width / texture.width as f32;
        let source_scroll = logical_scroll * texture.width as f32 / tile_width;
        let first_tile_x = -logical_scroll;
        let second_tile_x = first_tile_x + tile_width;
        {
            let mut frame = Frame::new(&mut optimized, width, height);
            assert!(texture.blit_tiled_three_to_two(&mut frame, source_scroll, second_tile_x * gs,));
        }
        {
            let mut frame = Frame::new(&mut reference, width, height);
            for x in [first_tile_x, second_tile_x] {
                // The tiled background keeps the 3:2 nearest sequence.
                reference_nearest_scaled_blit(
                    &mut frame,
                    &texture,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * gs,
                    0.0,
                    tile_width * gs,
                    1080.0 * gs,
                    1.0,
                    Some(0xFFFF_FFFF),
                );
            }
        }
        if optimized != reference {
            let index = optimized
                .iter()
                .zip(&reference)
                .position(|(optimized, reference)| optimized != reference)
                .unwrap();
            panic!(
                "scroll={scroll}, pixel=({}, {}), optimized={:#X}, reference={:#X}",
                index % width,
                index / width,
                optimized[index],
                reference[index]
            );
        }
    }
}

#[test]
fn indexed_alpha_fullscreen_three_to_two_blit_matches_nearest_samples() {
    let mut source = vec![0; 24 * 24];
    for y in 0..24 {
        source[y * 24] = 0x80FF_0000;
        source[y * 24 + 1] = 0x40CC_0000;
        source[y * 24 + 6] = 0xFF00_FF00;
        source[y * 24 + 7] = 0xFF00_8800;
    }
    let texture = Texture::from_argb(24, 24, source);
    assert!(texture.alpha_spans_indexed);

    let initial = vec![0xFF12_3456; 16 * 16];
    let mut pixels = initial.clone();
    {
        let mut frame = Frame::new(&mut pixels, 16, 16);
        texture.blit(&mut frame, 0, 0, 24, 24, 0.0, 0.0, 16.0, 16.0);
    }

    let mut expected = initial;
    for y in 0..16 {
        let source_y = y / 2 * 3 + y % 2;
        for x in 0..16 {
            let source_x = x / 2 * 3 + x % 2;
            let color = texture.pixels[source_y * texture.width + source_x];
            let alpha = color >> 24;
            if alpha == 0xFF {
                expected[y * 16 + x] = color;
            } else if alpha != 0 {
                expected[y * 16 + x] = blend(
                    expected[y * 16 + x],
                    red(color),
                    green(color),
                    blue(color),
                    alpha as f32 / 255.0,
                );
            }
        }
    }
    assert_eq!(pixels, expected);
}

#[test]
fn scrolling_opaque_three_to_two_blit_matches_general_compositor() {
    let opaque = Texture::from_argb(
        6,
        6,
        (0..36)
            .map(|index| 0xFF00_0000 | ((index as u32 * 0x0003_0507) & 0x00FF_FFFF))
            .collect(),
    );
    let cases = [
        (-0.25, 0.0, 0x00FF_FFFF),
        (-0.35, 0.0, 0x00BD_79A3),
        (-1.75, 0.0, 0xFF33_7AC1),
        (3.75, 0.0, 0x00C0_F060),
    ];

    for (dx, dy, tint) in cases {
        let initial: Vec<u32> = (0..4 * 4)
            .map(|index| 0xFF00_0000 | ((index as u32 * 0x0007_0B0D) & 0x00FF_FFFF))
            .collect();
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 4, 4);
            opaque.blit_tinted_with_opacity(&mut frame, 0, 0, 6, 6, dx, dy, 4.0, 4.0, 1.0, tint);
        }
        {
            let mut frame = Frame::new(&mut reference, 4, 4);
            reference_scaled_blit(
                &mut frame,
                &opaque,
                0,
                0,
                6,
                6,
                dx,
                dy,
                4.0,
                4.0,
                1.0,
                Some(tint),
            );
        }
        assert_eq!(optimized, reference, "scroll at ({dx}, {dy})");
    }
}

#[test]
fn three_to_two_partial_triplets_never_read_past_the_last_source_row() {
    for width in [13, 14, 31, 32, 1280] {
        let texture = Texture::solid(width, 3, 0xFF123456);
        for dx in [0.0, -0.25] {
            let dw = width as f32 / 1.5;
            let frame_width = dw.ceil() as usize + 2;
            let mut actual = vec![0xFFABCDEF; frame_width * 3];
            let mut expected = actual.clone();
            texture.blit(
                &mut Frame::new(&mut actual, frame_width, 3),
                0,
                0,
                width,
                3,
                dx,
                0.0,
                dw,
                2.0,
            );
            let reference = if dx.fract() == 0.0 {
                // Integer offsets keep the exact 3:2 nearest sequence.
                reference_nearest_scaled_blit
            } else {
                reference_scaled_blit
            };
            reference(
                &mut Frame::new(&mut expected, frame_width, 3),
                &texture,
                0,
                0,
                width,
                3,
                dx,
                0.0,
                dw,
                2.0,
                1.0,
                None,
            );
            assert_eq!(actual, expected, "width={width}, dx={dx}");
        }
    }
}

#[test]
fn scaled_three_to_two_alpha_spans_match_general_compositor() {
    let mut source = vec![0; 16 * 14];
    for y in 0..14 {
        for x in 3..13 {
            let alpha = if y % 3 == 0 && (8..10).contains(&x) {
                0x80
            } else {
                0xFF
            };
            source[y * 16 + x] =
                (alpha << 24) | (((y as u32 * 16 + x as u32) * 0x0003_0507) & 0x00FF_FFFF);
        }
    }
    let texture = Texture::from_argb(16, 14, source);
    assert!(texture.alpha_spans_indexed);

    let cases = [
        (-1.25, 0.25, 1.0, 0x00FF_FFFF),
        (-0.35, 1.3, 0.6, 0x00BD_79A3),
        (-0.33333334, 0.5, 0.8, 0x00CC_8833),
        (-0.3, 2.75, 0.9, 0xFF33_AA71),
        (-1.5, 1.25, 0.7, 0x0077_BBDD),
        (3.75, -0.45, 1.0, 0xFF33_7AC1),
    ];
    for (dx, dy, opacity, tint) in cases {
        let initial: Vec<u32> = (0..11 * 10)
            .map(|index| 0xFF00_0000 | ((index as u32 * 0x0007_0B0D) & 0x00FF_FFFF))
            .collect();
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 11, 10);
            texture.blit_tinted_with_opacity(
                &mut frame, 2, 1, 12, 12, dx, dy, 8.0, 8.0, opacity, tint,
            );
        }
        {
            let mut frame = Frame::new(&mut reference, 11, 10);
            reference_scaled_blit(
                &mut frame,
                &texture,
                2,
                1,
                12,
                12,
                dx,
                dy,
                8.0,
                8.0,
                opacity,
                Some(tint),
            );
        }
        assert_eq!(
            optimized, reference,
            "scaled alpha blit at ({dx}, {dy}) with opacity {opacity}"
        );
    }
}

#[test]
fn scaled_three_to_two_fragmented_alpha_matches_general_compositor() {
    let width = 24;
    let height = 24;
    let pixels = (0..width * height)
        .map(|index| {
            let x = index % width;
            let alpha = match x % 3 {
                0 => 0,
                1 => 0x80,
                _ => 0xFF,
            };
            (alpha << 24) | ((index as u32 * 0x0003_0507) & 0x00FF_FFFF)
        })
        .collect();
    let texture = Texture::from_argb(width, height, pixels);
    assert!(!texture.alpha_spans_indexed);

    let cases = [
        (-1.25, 0.25, 1.0, 0x00FF_FFFF),
        (-0.35, 1.3, 0.6, 0x00BD_79A3),
        (-0.33333334, 0.5, 0.8, 0x00CC_8833),
        (3.75, -0.45, 1.0, 0xFF33_7AC1),
    ];
    for (dx, dy, opacity, tint) in cases {
        let initial: Vec<u32> = (0..20 * 18)
            .map(|index| 0xFF00_0000 | ((index as u32 * 0x0007_0B0D) & 0x00FF_FFFF))
            .collect();
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 20, 18);
            texture.blit_tinted_with_opacity(
                &mut frame, 0, 0, width, height, dx, dy, 16.0, 16.0, opacity, tint,
            );
        }
        {
            let mut frame = Frame::new(&mut reference, 20, 18);
            reference_scaled_blit(
                &mut frame,
                &texture,
                0,
                0,
                width,
                height,
                dx,
                dy,
                16.0,
                16.0,
                opacity,
                Some(tint),
            );
        }
        assert_eq!(
            optimized, reference,
            "fragmented scaled alpha blit at ({dx}, {dy}) with opacity {opacity}"
        );
    }
}

#[test]
fn unit_scale_partial_alpha_blit_matches_general_compositor() {
    let texture = Texture::from_argb(
        2,
        2,
        vec![0x80FF_0000, 0x0000_FFFF, 0xFF00_FF00, 0x4000_00FF],
    );
    let initial = vec![0xFF12_3456; 4 * 4];
    let mut optimized = initial.clone();
    let mut reference = initial;
    {
        let mut frame = Frame::new(&mut optimized, 4, 4);
        texture.blit(&mut frame, 0, 0, 2, 2, 0.25, 1.25, 2.0, 2.0);
    }
    {
        let mut frame = Frame::new(&mut reference, 4, 4);
        reference_scaled_blit(
            &mut frame, &texture, 0, 0, 2, 2, 0.25, 1.25, 2.0, 2.0, 1.0, None,
        );
    }
    assert_eq!(optimized, reference);
}

#[test]
fn unit_scale_fades_and_tint_keep_reference_pixels() {
    for mask in 0..3 {
        let texture = Texture::from_argb(
            32,
            16,
            (0..512)
                .map(|i| {
                    let alpha = match mask {
                        0 => 255,
                        1 => {
                            if i % 2 == 0 {
                                255
                            } else {
                                0
                            }
                        }
                        _ => [0, 64, 128, 255][i % 32 / 8],
                    };
                    (alpha << 24) | ((i as u32 * 0x030719) & 0xFFFFFF)
                })
                .collect(),
        );
        for opacity in [0.2, 0.5, 0.996, 1.0] {
            for tint in [None, Some(0xFFFFFF), Some(0x39A7DC)] {
                for (x, y) in [(-2.5, 1.25), (12.25, -3.5)] {
                    let initial: Vec<_> = (0..40 * 24)
                        .map(|i| {
                            ([0, 64, 128, 255][i % 4] << 24) | ((i as u32 * 0x070311) & 0xFFFFFF)
                        })
                        .collect();
                    let mut actual = initial.clone();
                    let mut expected = initial;
                    texture.blit_with_opacity_tint_blend(
                        &mut Frame::new(&mut actual, 40, 24),
                        0,
                        0,
                        32,
                        16,
                        x,
                        y,
                        32.0,
                        16.0,
                        opacity,
                        tint,
                        BlendMode::Normal,
                    );
                    reference_scaled_blit(
                        &mut Frame::new(&mut expected, 40, 24),
                        &texture,
                        0,
                        0,
                        32,
                        16,
                        x,
                        y,
                        32.0,
                        16.0,
                        opacity,
                        tint,
                    );
                    assert_eq!(
                        actual, expected,
                        "mask={mask} opacity={opacity} tint={tint:?} at {x},{y}"
                    );
                }
            }
        }
    }
}

#[test]
fn transparent_span_blit_matches_pixel_reference_when_clipped() {
    let width = 13;
    let height = 11;
    let source = (0..width * height)
        .map(|index| {
            let x = index % width;
            let y = index / width;
            let alpha = match x {
                0..=1 => 0,
                2..=3 => {
                    if y % 2 == 0 {
                        0x20
                    } else {
                        0x80
                    }
                }
                4..=7 => 0xFF,
                8 => 0,
                9..=10 => {
                    if y % 2 == 0 {
                        0xFE
                    } else {
                        0x40
                    }
                }
                _ => 0xFF,
            };
            ((alpha as u32) << 24)
                | (((index * 29) as u32 & 0xFF) << 16)
                | (((index * 17) as u32 & 0xFF) << 8)
                | ((index * 11) as u32 & 0xFF)
        })
        .collect();
    let texture = Texture::from_argb(width, height, source);
    assert!(texture.alpha_spans_indexed);
    let cases = [
        (-2.5, 1.25, 2, 1, 10, 9),
        (6.25, -3.5, 1, 2, 11, 8),
        (17.5, 12.25, 4, 0, 9, 10),
    ];

    for (dx, dy, sx, sy, sw, sh) in cases {
        let initial: Vec<u32> = (0..23 * 17)
            .map(|index| 0xFF00_0000 | ((index as u32 * 0x010307) & 0x00FF_FFFF))
            .collect();
        let mut optimized = initial.clone();
        let mut reference = initial;
        {
            let mut frame = Frame::new(&mut optimized, 23, 17);
            texture.blit(&mut frame, sx, sy, sw, sh, dx, dy, sw as f32, sh as f32);
        }
        {
            let mut frame = Frame::new(&mut reference, 23, 17);
            reference_unit_scale_blit(&mut frame, &texture, sx, sy, sw, sh, dx, dy);
        }
        assert_eq!(optimized, reference, "clipped blit at ({dx}, {dy})");
    }
}

#[test]
fn fragmented_alpha_mask_uses_bounded_fallback_with_identical_pixels() {
    let width = 32;
    let height = 16;
    let source = (0..width * height)
        .map(|index| {
            let alpha = if index % width % 2 == 0 { 0xFF } else { 0 };
            ((alpha as u32) << 24) | ((index as u32) & 0x00FF_FFFF)
        })
        .collect();
    let texture = Texture::from_argb(width, height, source);
    assert!(texture.binary_alpha);
    assert!(!texture.alpha_spans_indexed);
    assert!(texture.alpha_spans.is_empty());
    assert!(texture.alpha_row_offsets.is_empty());

    let initial: Vec<u32> = (0..31 * 23)
        .map(|index| 0xFF10_2030 | ((index as u32 * 31) & 0x000F_0F0F))
        .collect();
    let mut optimized = initial.clone();
    let mut reference = initial;
    {
        let mut frame = Frame::new(&mut optimized, 31, 23);
        texture.blit(
            &mut frame,
            0,
            0,
            width,
            height,
            -2.25,
            2.5,
            width as f32,
            height as f32,
        );
    }
    {
        let mut frame = Frame::new(&mut reference, 31, 23);
        reference_unit_scale_blit(&mut frame, &texture, 0, 0, width, height, -2.25, 2.5);
    }
    assert_eq!(optimized, reference);
}

#[test]
fn texture_rotation_keeps_sprite_centered() {
    let mut px = vec![0xFF00_0000u32; 7 * 7];
    let texture = Texture::solid(3, 1, 0xFFFF_0000);
    {
        let mut frame = Frame::new(&mut px, 7, 7);
        texture.blit_rotated_with_opacity_and_tint(
            &mut frame, 0, 0, 3, 1, 3.5, 3.5, 3.0, 1.0, 90.0, 1.0, None,
        );
    }
    assert_eq!(px[2 * 7 + 3], 0xFFFF_0000);
    assert_eq!(px[3 * 7 + 3], 0xFFFF_0000);
    assert_eq!(px[4 * 7 + 3], 0xFFFF_0000);
}

#[test]
fn horizontal_flipped_roll_fast_path_matches_rotated_reference_pixels() {
    let texture = Texture::from_argb(
        4,
        3,
        vec![
            0x80FF_0000,
            0x0000_0000,
            0xFF00_FF00,
            0x4000_00FF,
            0xFF00_00FF,
            0x2000_FF00,
            0x0000_0000,
            0xFFFF_FF00,
            0xFF12_3456,
            0x6000_FFFF,
            0xC0FF_00FF,
            0x0000_0000,
        ],
    );
    let initial = vec![0xFF20_3040; 16 * 6];
    let mut fast = initial.clone();
    let mut reference = initial;
    let (center_x, center_y, dw, dh) = (5.3f32, 2.2f32, 15.7f32, 4.2f32);
    {
        let mut frame = Frame::new(&mut fast, 16, 6);
        texture.blit_rotated_with_opacity_and_tint_flip(
            &mut frame, 0, 0, 4, 3, center_x, center_y, dw, dh, 0.0, 1.0, None, true,
        );
    }
    {
        let frame = Frame::new(&mut reference, 16, 6);
        let half_w = dw / 2.0;
        let half_h = dh / 2.0;
        let x_start = (center_x - half_w).floor().max(0.0) as usize;
        let y_start = (center_y - half_h).floor().max(0.0) as usize;
        let x_end = (center_x + half_w).ceil().min(frame.width as f32) as usize;
        let y_end = (center_y + half_h).ceil().min(frame.height as f32) as usize;
        for y in y_start..y_end {
            for x in x_start..x_end {
                let dx = x as f32 + 0.5 - center_x;
                let dy = y as f32 + 0.5 - center_y;
                let u = dx / dw + 0.5;
                let v = dy / dh + 0.5;
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let source_x = (((1.0 - u) * 4.0) as usize).min(3);
                let source_y = (v * 3.0) as usize;
                let source = texture.pixels[source_y * texture.width + source_x];
                let alpha = (source >> 24) & 0xFF;
                if alpha != 0 {
                    let index = y * frame.width + x;
                    frame.pixels[index] = blend_colors(
                        frame.pixels[index],
                        red(source),
                        green(source),
                        blue(source),
                        alpha as f32 / 255.0,
                    );
                }
            }
        }
    }
    assert_eq!(fast, reference);
}

#[test]
fn extreme_horizontal_roll_span_is_clamped_before_integer_conversion() {
    let texture = Texture::solid(4, 4, 0xFFFF_8800);
    let mut pixels = vec![0xFF00_0000; 16 * 8];
    let mut frame = Frame::new(&mut pixels, 16, 8);
    texture.blit_rotated_with_opacity_and_tint_flip(
        &mut frame,
        0,
        0,
        4,
        4,
        8.0,
        4.0,
        f32::MAX / 2.0,
        4.0,
        0.0,
        1.0,
        None,
        true,
    );
    assert!(pixels.contains(&0xFFFF_8800));
}

#[test]
fn config_overrides_apply() {
    let layout = GameplayLayout::from_ini(
        "[Gameplay]\njudge_x=640\nnote_y=400\njudge_frame_x=700\nnote_color_don=#00FF00\n[TjaPocket]\ntouch_drum_cx=960\ntouch_drum_cy=1030\ntouch_drum_radius=435\n",
    );
    assert_eq!(layout.judge_x, 640.0);
    assert_eq!(layout.note_y, 400.0);
    assert_eq!(layout.judge_frame_x, 700.0);
    assert_eq!(layout.note_color_don, 0xFF00FF00); // 6-digit gains opaque alpha
    assert_eq!(layout.drum_cx, 960.0);
    assert_eq!(layout.drum_cy, 1030.0);
    assert_eq!(layout.drum_radius, 435.0);
    assert_eq!(layout.px_per_beat, GameplayLayout::default().px_per_beat);
}

#[test]
fn displayed_combo_matches_open_taiko_defaults_range_and_overlay_precedence() {
    let default = GameplayLayout::default();
    assert_eq!(default.min_displayed_combo, 10);
    assert_eq!(default.displayed_combo(9), 0);
    assert_eq!(default.displayed_combo(10), 10);
    assert_eq!(default.displayed_combo(11), 11);
    let original = GameplayLayout::from_ini("[System]\nMinComboDrums=15\n");
    assert_eq!(original.displayed_combo(14), 0);
    assert_eq!(original.displayed_combo(15), 15);
    let override_ = GameplayLayout::from_ini_with_overlay(
        "[System]\nMinComboDrums=15\n",
        Some("[TjaPocket]\nmin_displayed_combo=1\n"),
    );
    assert_eq!(override_.displayed_combo(1), 1);
    assert_eq!(override_.scaled(0.5).min_displayed_combo, 1);
    for value in ["0", "-1", "100000", "abc", "NaN", "10.5"] {
        let layout =
            GameplayLayout::from_ini(&format!("[TjaPocket]\nmin_displayed_combo={value}\n"));
        assert_eq!(layout.min_displayed_combo, 10, "invalid threshold {value}");
    }
    assert_eq!(
        GameplayLayout::from_ini("[System]\nMinComboDrums=99999").min_displayed_combo,
        99_999
    );
}

#[test]
fn adlib_visibility_defaults_to_open_taiko_and_accepts_mobile_override() {
    assert!(!GameplayLayout::default().show_adlib);
    let layout = GameplayLayout::from_ini_with_overlay("", Some("[TjaPocket]\nshow_adlib=1"));
    assert!(layout.show_adlib);
}

#[test]
fn big_note_judge_overlay_matches_open_taiko_defaults_and_wait_limits() {
    let default = GameplayLayout::default();
    assert!(!default.judge_big_notes);
    assert_eq!(default.big_note_wait_ms, 50.0);

    let configured = GameplayLayout::from_ini_with_overlay(
        "",
        Some("[TjaPocket]\njudge_big_notes=true\nbig_note_wait_ms=75"),
    );
    assert!(configured.judge_big_notes);
    assert_eq!(configured.big_note_wait_ms, 75.0);

    let clamped =
        GameplayLayout::from_ini_with_overlay("", Some("[TjaPocket]\nbig_note_wait_ms=250"));
    assert_eq!(clamped.big_note_wait_ms, 100.0);
    let minimum =
        GameplayLayout::from_ini_with_overlay("", Some("[TjaPocket]\nbig_note_wait_ms=0"));
    assert_eq!(minimum.big_note_wait_ms, 1.0);
}

#[test]
fn bm_scroll_uses_musical_clock_and_direction() {
    let chart = tja_core::parse_with(
        "BPM:120\nCOURSE:Oni\n#START\n#BMSCROLL\n1,\n#DIRECTION 5\n1,\n#END\n",
        tja_core::ParseOptions::new("scroll.tja"),
    )
    .expect("chart");
    let course = &chart.courses[0];
    let normal = course.notes[0].clone();
    let right = course.notes[1].clone();
    let layout = GameplayLayout::default();
    let (normal_x, _) = note_position(&layout, course, &normal, -100.0, -1);
    let (right_x, _) = note_position(&layout, course, &right, -100.0, -1);
    assert!(normal_x > layout.judge_x);
    assert!(right_x < layout.judge_x);
}

#[test]
fn combo_clock_uses_twelve_ms_bounce_and_independent_looping_sparkles() {
    let mut clock = ComboAnimation::new(0.0);
    clock.note_hit(300.5);
    assert_eq!(clock.frame(311.99).bounce_tick, 0);
    assert_eq!(clock.frame(312.0).bounce_tick, 1);
    clock.note_hit(319.5);
    assert_eq!(
        clock.frame(319.5).bounce_tick,
        1,
        "running hit restarts at 1"
    );
    assert_eq!(clock.frame(324.0).bounce_tick, 2, "12 ms phase is retained");
    assert_eq!(clock.frame(444.0).bounce_tick, 12);
    clock.note_hit(500.0);
    assert_eq!(
        clock.frame(500.0).bounce_tick,
        0,
        "settled hit restarts at 0"
    );
    assert_eq!(clock.frame(504.0).bounce_tick, 1);
    assert_eq!(clock.frame(560.0).effect_tick, 35);
    assert_eq!(clock.frame(576.0).effect_tick, 0);
    assert_eq!(clock.frame(592.0).effect_tick, 1);
}

#[test]
fn combo_clock_sampling_is_independent_of_display_frequency() {
    for fps in [30.0, 60.0, 90.0, 120.0, 144.0] {
        let mut clock = ComboAnimation::new(-1000.0);
        let mut expected = ComboAnimation::new(-1000.0);
        let hits = [100.5, 131.5, 149.0, 370.0, 388.0, 900.0];
        let mut next_hit = 0;
        for frame in 0..=(fps as usize) {
            let now = frame as f64 * 1000.0 / fps;
            while next_hit < hits.len() && hits[next_hit] <= now {
                clock.note_hit(hits[next_hit]);
                expected.note_hit(hits[next_hit]);
                next_hit += 1;
            }
            assert_eq!(clock.frame(now), expected.frame(now));
            let before = clock.frame(now);
            for _ in 0..10 {
                let _ = clock.frame(now);
            }
            assert_eq!(clock.frame(now), before);
        }
        assert_eq!(clock.frame(1100.0), expected.frame(1100.0));
    }
}

#[test]
fn combo_guide_includes_mines_and_resets_between_scenes() {
    let mut scene = SceneState::empty();
    assert_eq!(scene.combo_guide_index(), 2);
    scene.good = 1;
    assert_eq!(scene.combo_guide_index(), 1);
    scene.mine = 1;
    assert_eq!(scene.combo_guide_index(), 0);
    scene.good = 0;
    assert_eq!(scene.combo_guide_index(), 0);
    scene.clear();
    assert_eq!(scene.mine, 0);
    assert_eq!(scene.combo_guide_index(), 2);
    scene.bad = 1;
    assert_eq!(scene.combo_guide_index(), 0);
}

#[test]
fn gameplay_draw_order_is_explicit_and_stable() {
    assert_eq!(GAMEPLAY_DRAW_ORDER[0], GameplayLayer::Background);
    assert_eq!(GAMEPLAY_DRAW_ORDER[2], GameplayLayer::Judge);
    assert_eq!(GAMEPLAY_DRAW_ORDER[4], GameplayLayer::Notes);
    assert_eq!(GAMEPLAY_DRAW_ORDER[6], GameplayLayer::Drum);
}

#[test]
fn a_weak_texture_handle_does_not_keep_the_pixels_alive() {
    let texture = Texture::from_argb(1, 1, vec![0xFF12_3456]);
    let weak = texture.downgrade();
    assert!(Texture::from_weak(&weak).is_some());
    drop(texture);
    assert!(
        Texture::from_weak(&weak).is_none(),
        "a weak handle must not own the image"
    );
}
