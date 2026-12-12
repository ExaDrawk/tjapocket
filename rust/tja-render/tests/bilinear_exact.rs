//! `Texture::blit_linear` must produce the same bits as the per-pixel bilinear loop it replaced.
//! The reference below is that loop, kept verbatim in shape: the texel coordinate, the clamp, the
//! 1/256 weight rounding and the 8-bit mix are computed per pixel, in the original order.

use tja_render::{blend_colors, Frame, Texture};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() % 1_000_000) as f32 / 1_000_000.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn subtexel_weight(fraction: f32) -> f32 {
    ((fraction * 256.0) + 0.5).floor() * (1.0 / 256.0)
}

/// The original per-pixel sample (`sample_bilinear_weighted`) on a texture given as raw pixels.
fn reference_sample(
    pixels: &[u32],
    width: usize,
    height: usize,
    tx: f32,
    ty: f32,
    quantized: bool,
) -> u32 {
    let tx = tx.clamp(0.0, (width - 1) as f32);
    let ty = ty.clamp(0.0, (height - 1) as f32);
    let left = tx as usize;
    let top = ty as usize;
    let right = (left + 1).min(width - 1);
    let bottom = (top + 1).min(height - 1);
    let mut fx = tx - left as f32;
    let mut fy = ty - top as f32;
    if quantized {
        fx = subtexel_weight(fx);
        fy = subtexel_weight(fy);
    }
    let samples = [
        pixels[top * width + left],
        pixels[top * width + right],
        pixels[bottom * width + left],
        pixels[bottom * width + right],
    ];
    let channel = |shift: u32| {
        let [a, b, c, d] = samples.map(|sample| ((sample >> shift) & 255) as f32);
        let upper = a + (b - a) * fx;
        let lower = c + (d - c) * fx;
        (upper + (lower - upper) * fy + 0.5) as u32
    };
    (channel(24) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// The original `blit_linear` loop for an unclipped frame at origin 0 and opacity 1.
#[allow(clippy::too_many_arguments)]
fn reference_blit_linear(
    texture: &Texture,
    target: &mut [u32],
    frame_w: usize,
    frame_h: usize,
    (sx, sy, sw, sh): (usize, usize, usize, usize),
    (dx, dy, dw, dh): (f32, f32, f32, f32),
) {
    let ix = sw as f32 / dw;
    let iy = sh as f32 / dh;
    if ix == 1.0 && iy == 1.0 && dx.fract() == 0.0 && dy.fract() == 0.0 {
        // The integral 1:1 placement takes the nearest-neighbour copy path (`blit`) in both versions.
        let mut frame = Frame::new(target, frame_w, frame_h);
        texture.blit(&mut frame, sx, sy, sw, sh, dx, dy, dw, dh);
        return;
    }
    let minified = dw < sw as f32 || dh < sh as f32;
    let x0 = (dx - 0.5).ceil().clamp(0.0, frame_w as f32) as usize;
    let x1 = (dx + dw - 0.5).ceil().clamp(0.0, frame_w as f32) as usize;
    let y0 = (dy - 0.5).ceil().clamp(0.0, frame_h as f32) as usize;
    let y1 = (dy + dh - 0.5).ceil().clamp(0.0, frame_h as f32) as usize;
    for y in y0..y1 {
        let ty = sy as f32 + (y as f32 + 0.5 - dy) * iy - 0.5;
        for x in x0..x1 {
            let tx = sx as f32 + (x as f32 + 0.5 - dx) * ix - 0.5;
            let texel = reference_sample(
                &texture.pixels,
                texture.width,
                texture.height,
                tx,
                ty,
                minified,
            );
            let alpha = (texel >> 24) as f32 / 255.0;
            if alpha > 0.0 {
                let pixel = &mut target[y * frame_w + x];
                *pixel = blend_colors(
                    *pixel,
                    (texel >> 16) & 0xFF,
                    (texel >> 8) & 0xFF,
                    texel & 0xFF,
                    alpha,
                );
            }
        }
    }
}

#[test]
fn blit_linear_matches_the_per_pixel_reference_bit_for_bit() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let (frame_w, frame_h) = (64usize, 48usize);
    let mut checked = 0usize;
    for case in 0..6000 {
        let tw = 1 + rng.below(19) as usize;
        let th = 1 + rng.below(17) as usize;
        let pixels: Vec<u32> = (0..tw * th)
            .map(|_| {
                // Mostly partial alpha, with some opaque and transparent texels.
                let alpha = match rng.below(4) {
                    0 => 0,
                    1 => 255,
                    _ => rng.below(256) as u32,
                };
                alpha << 24
                    | (rng.below(256) as u32) << 16
                    | (rng.below(256) as u32) << 8
                    | rng.below(256) as u32
            })
            .collect();
        let texture = Texture::from_argb(tw, th, pixels);
        let sx = rng.below(tw as u64) as usize;
        let sy = rng.below(th as u64) as usize;
        let sw = 1 + rng.below((tw - sx) as u64) as usize;
        let sh = 1 + rng.below((th - sy) as u64) as usize;
        let dx = rng.unit() * 80.0 - 12.0;
        let dy = rng.unit() * 60.0 - 8.0;
        // Scales from heavy minification to magnification; some exact 1:1 positions take the copy path.
        let dw = sw as f32 * (0.2 + rng.unit() * 2.6);
        let dh = sh as f32 * (0.2 + rng.unit() * 2.6);
        let (dx, dy) = if case % 7 == 0 {
            (dx.round(), dy.round())
        } else {
            (dx, dy)
        };
        let (dw, dh) = if case % 5 == 0 {
            (sw as f32, sh as f32)
        } else {
            (dw, dh)
        };

        let mut expected = vec![0x0102_0304u32; frame_w * frame_h];
        reference_blit_linear(
            &texture,
            &mut expected,
            frame_w,
            frame_h,
            (sx, sy, sw, sh),
            (dx, dy, dw, dh),
        );
        let mut actual = vec![0x0102_0304u32; frame_w * frame_h];
        let mut frame = Frame::new(&mut actual, frame_w, frame_h);
        texture.blit_linear(&mut frame, sx, sy, sw, sh, dx, dy, dw, dh);
        assert_eq!(
            actual, expected,
            "case {case}: tex {tw}x{th} src ({sx},{sy},{sw},{sh}) dst ({dx},{dy},{dw},{dh})"
        );
        checked += 1;
    }
    assert_eq!(checked, 6000);
}
