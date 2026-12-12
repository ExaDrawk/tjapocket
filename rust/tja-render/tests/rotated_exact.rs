//! `Texture::blit_rotated_linear` must produce the same bits as the per-pixel rotated loop it was
//! written from. The reference below keeps the original expressions and order: the inverse rotation,
//! the u/v test, the texel coordinate, the clamp and the 8-bit bilinear mix, all per pixel.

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
        fx = ((fx * 256.0) + 0.5).floor() * (1.0 / 256.0);
        fy = ((fy * 256.0) + 0.5).floor() * (1.0 / 256.0);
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

/// The original `blit_rotated_linear_flip` body for no tint, opacity 1, Normal blend and no flip.
#[allow(clippy::too_many_arguments)]
fn reference_rotated(
    texture: &Texture,
    target: &mut [u32],
    frame_w: usize,
    frame_h: usize,
    (sx, sy, sw, sh): (usize, usize, usize, usize),
    center_x: f32,
    center_y: f32,
    dw: f32,
    dh: f32,
    angle_degrees: f32,
) {
    let minified = dw < sw as f32 || dh < sh as f32;
    let radians = angle_degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let half_w = dw / 2.0;
    let half_h = dh / 2.0;
    let bound_x = half_w * cos.abs() + half_h * sin.abs();
    let bound_y = half_w * sin.abs() + half_h * cos.abs();
    let x_start = (center_x - bound_x).floor().max(0.0) as usize;
    let y_start = (center_y - bound_y).floor().max(0.0) as usize;
    let x_end = (center_x + bound_x).ceil().min(frame_w as f32) as usize;
    let y_end = (center_y + bound_y).ceil().min(frame_h as f32) as usize;
    if x_start >= x_end || y_start >= y_end {
        return;
    }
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
            let tx = sx as f32 + u * sw as f32 - 0.5;
            let ty = sy as f32 + v * sh as f32 - 0.5;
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
fn blit_rotated_linear_matches_the_per_pixel_reference_bit_for_bit() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let (frame_w, frame_h) = (48usize, 40usize);
    for case in 0..4000 {
        let tw = 1 + rng.below(17) as usize;
        let th = 1 + rng.below(15) as usize;
        let pixels: Vec<u32> = (0..tw * th)
            .map(|_| {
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
        let dw = sw as f32 * (0.3 + rng.unit() * 2.4);
        let dh = sh as f32 * (0.3 + rng.unit() * 2.4);
        let center_x = 8.0 + rng.unit() * (frame_w as f32 - 16.0);
        let center_y = 8.0 + rng.unit() * (frame_h as f32 - 16.0);
        let angle = (rng.unit() - 0.5) * 720.0;

        let mut expected = vec![0x0A0B_0C0Du32; frame_w * frame_h];
        reference_rotated(
            &texture,
            &mut expected,
            frame_w,
            frame_h,
            (sx, sy, sw, sh),
            center_x,
            center_y,
            dw,
            dh,
            angle,
        );
        let mut actual = vec![0x0A0B_0C0Du32; frame_w * frame_h];
        let mut frame = Frame::new(&mut actual, frame_w, frame_h);
        texture.blit_rotated_linear(
            &mut frame,
            sx,
            sy,
            sw,
            sh,
            center_x,
            center_y,
            dw,
            dh,
            angle,
            1.0,
            None,
            tja_render::BlendMode::Normal,
        );
        assert_eq!(
            actual, expected,
            "case {case}: tex {tw}x{th} src ({sx},{sy},{sw},{sh}) center ({center_x},{center_y}) size ({dw},{dh}) angle {angle}"
        );
    }
}
