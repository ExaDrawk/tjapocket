use super::{subtexel_weight, BlendMode};

/// One axis of the GL_LINEAR tap at texel-centre coordinate `t`: the clamped near and far texel indices
/// and the weight of the far one (quantised to the 1/256 grid for minified sprites).
#[inline]
pub(crate) fn bilinear_axis(t: f32, size: usize, quantized: bool) -> (usize, usize, f32) {
    let t = t.clamp(0.0, (size - 1) as f32);
    let near = t as usize;
    let far = (near + 1).min(size - 1);
    let fraction = t - near as f32;
    (
        near,
        far,
        if quantized {
            subtexel_weight(fraction)
        } else {
            fraction
        },
    )
}

/// The 8-bit-rounded bilinear mix of the four texels of a tap (see [`bilinear_axis`]).
#[inline]
pub(crate) fn bilinear_mix(samples: [u32; 4], fx: f32, fy: f32) -> u32 {
    let channel = |shift: u32| {
        let [a, b, c, d] = samples.map(|sample| ((sample >> shift) & 255) as f32);
        let upper = a + (b - a) * fx;
        let lower = c + (d - c) * fx;
        (upper + (lower - upper) * fy + 0.5) as u32
    };
    (channel(24) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// [`bilinear_mix`] for a rotated sprite: the same expressions, but a tap whose four texels are equal
/// returns that texel (the mix of equal values is the value), and the alpha channel is computed first
/// so a fully transparent tap skips the three colour channels. Every returned pixel is bit-identical.
#[inline]
pub(crate) fn bilinear_mix_rotated(samples: [u32; 4], fx: f32, fy: f32) -> Option<u32> {
    if samples[0] == samples[1] && samples[0] == samples[2] && samples[0] == samples[3] {
        return (samples[0] >> 24 != 0).then_some(samples[0]);
    }
    let channel = |shift: u32| {
        let [a, b, c, d] = samples.map(|sample| ((sample >> shift) & 255) as f32);
        let upper = a + (b - a) * fx;
        let lower = c + (d - c) * fx;
        (upper + (lower - upper) * fy + 0.5) as u32
    };
    let alpha = channel(24);
    if alpha == 0 {
        return None;
    }
    Some((alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0))
}

/// Threads for one rotated blit of `pixels` destination pixels: about 128K pixels per thread, at most four,
/// and never more than the cores the device reports (read once: the query is a system call).
pub(crate) fn rotated_threads(pixels: usize) -> usize {
    static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    const PIXELS_PER_THREAD: usize = 128 * 1024;
    let cores = *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()));
    (pixels / PIXELS_PER_THREAD).clamp(1, cores.min(4))
}

pub(crate) fn red(c: u32) -> u32 {
    (c >> 16) & 0xFF
}

pub(crate) fn green(c: u32) -> u32 {
    (c >> 8) & 0xFF
}

pub(crate) fn blue(c: u32) -> u32 {
    c & 0xFF
}

pub fn blend_colors(dst: u32, r: u32, g: u32, b: u32, alpha: f32) -> u32 {
    blend_colors_with_mode(dst, r, g, b, alpha, BlendMode::Normal)
}

pub(crate) fn blend(dst: u32, r: u32, g: u32, b: u32, alpha: f32) -> u32 {
    if alpha <= 0.0 {
        return dst;
    }
    if dst >> 24 != 255 {
        // Retained foreground layers start transparent; their storage is
        // premultiplied, so source-over keeps antialiased edges honest.
        return composite_premultiplied(dst, r, g, b, alpha, BlendMode::Normal);
    }
    // PC: the fragment shader multiplies the sampled colour by its alpha and
    // the framebuffer blend unit converts that premultiplied source to 8 bit
    // before the ONE / ONE_MINUS_SRC_ALPHA add (v2 report F2: the confirm
    // scroll's 10,825 semi-transparent texels match 96.5% this way and 67.4%
    // with a float source). Texels stay straight-alpha: the interpolation runs
    // before the shader's premultiply, so only the blend input is quantised.
    // The 8-bit destination factor is part of the same fixed-point blend.
    let premultiplied = |channel: u32| (channel as f32 * alpha + 0.5) as u32;
    let alpha8 = (alpha * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
    blend_opaque_dst_premultiplied(
        dst,
        premultiplied(r),
        premultiplied(g),
        premultiplied(b),
        alpha8,
    )
}

/// The opaque-destination blend of a premultiplied 8-bit source. Kept separate so a
/// caller with many pixels sharing one colour can precompute the premultiplied
/// channels and the 8-bit alpha instead of repeating the float math per pixel.
#[inline]
pub(crate) fn blend_opaque_dst_premultiplied(
    dst: u32,
    pre_r: u32,
    pre_g: u32,
    pre_b: u32,
    alpha8: u32,
) -> u32 {
    let channel = |d: u32, s: u32| (d * (255 - alpha8) + s * 255 + 127) / 255;
    let dr = channel(red(dst), pre_r).min(255);
    let dg = channel(green(dst), pre_g).min(255);
    let db = channel(blue(dst), pre_b).min(255);
    0xFF00_0000 | (dr << 16) | (dg << 8) | db
}

/// Straight-alpha ARGB to the premultiplied storage `Frame` uses. Opaque and
/// fully transparent pixels are unchanged in meaning.
#[inline]
pub fn premultiply_argb(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    if alpha == 255 {
        return pixel;
    }
    if alpha == 0 {
        return 0;
    }
    let channel = |value: u32| (value * alpha + 127) / 255;
    alpha << 24 | channel(red(pixel)) << 16 | channel(green(pixel)) << 8 | channel(blue(pixel))
}

/// Inverse of `premultiply_argb` for straight-alpha consumers (host output,
/// straight Android bitmaps). A fully transparent pixel has no defined colour.
#[inline]
pub fn straight_argb(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    if alpha == 255 {
        return pixel;
    }
    if alpha == 0 {
        return 0;
    }
    let channel = |value: u32| ((value * 255 + alpha / 2) / alpha).min(255);
    alpha << 24 | channel(red(pixel)) << 16 | channel(green(pixel)) << 8 | channel(blue(pixel))
}

/// The one compositing rule for a premultiplied destination with alpha below
/// 255. `r,g,b` are straight source channels and `alpha` the coverage with
/// opacity.
///
/// - Normal (source-over): colour = dst*(1-a) + src*a, alpha = a + dst_a*(1-a).
/// - Add: colour = dst + src*a with the alpha unchanged. A transparent pixel
///   gains light but no coverage, so the layer's composite over the backdrop
///   adds it, as OpenTaiko's additive back-buffer draw does.
/// - Sub: colour = dst - src*a, alpha unchanged.
/// - Multi / Screen: the separable W3C formulas on premultiplied colour, with
///   alpha = a + dst_a*(1-a).
pub(crate) fn composite_premultiplied(
    dst: u32,
    r: u32,
    g: u32,
    b: u32,
    alpha: f32,
    mode: BlendMode,
) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    let dst_alpha = (dst >> 24) as f32 / 255.0;
    let channel = |d: u32, s: u32| -> u32 {
        let d = d as f32;
        let s = s as f32;
        let value = match mode {
            BlendMode::Normal => d * (1.0 - a) + s * a,
            BlendMode::Add => d + s * a,
            BlendMode::Sub => d - s * a,
            BlendMode::Multi => d * (1.0 - a) + a * (d * s / 255.0 + (1.0 - dst_alpha) * s),
            BlendMode::Screen => d * (1.0 - a) + a * (d + s - d * s / 255.0),
        };
        value.clamp(0.0, 255.0).round() as u32
    };
    let out_alpha = match mode {
        BlendMode::Add | BlendMode::Sub => dst >> 24,
        _ => ((a + dst_alpha * (1.0 - a)) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u32,
    };
    out_alpha << 24
        | channel(red(dst), r) << 16
        | channel(green(dst), g) << 8
        | channel(blue(dst), b)
}

pub fn blend_colors_with_mode(
    dst: u32,
    r: u32,
    g: u32,
    b: u32,
    alpha: f32,
    mode: BlendMode,
) -> u32 {
    if mode == BlendMode::Normal {
        return blend(dst, r, g, b, alpha);
    }
    let alpha = alpha.clamp(0.0, 1.0);
    if dst >> 24 != 255 {
        return composite_premultiplied(dst, r, g, b, alpha, mode);
    }
    // Opaque destination: the straight-alpha arithmetic this path always had,
    // kept byte for byte so opaque frames do not change.
    let blend_channel = |destination: u32, source: u32| -> u32 {
        let destination = destination as f32;
        let source = source as f32;
        let value = match mode {
            BlendMode::Normal => destination * (1.0 - alpha) + source * alpha,
            BlendMode::Add => destination + source * alpha,
            BlendMode::Multi => {
                destination * (1.0 - alpha) + (destination * source / 255.0) * alpha
            }
            BlendMode::Sub => destination - source * alpha,
            BlendMode::Screen => {
                let screen = 255.0 - (255.0 - destination) * (255.0 - source) / 255.0;
                destination * (1.0 - alpha) + screen * alpha
            }
        };
        value.clamp(0.0, 255.0).round() as u32
    };
    0xFF00_0000
        | (blend_channel(red(dst), r) << 16)
        | (blend_channel(green(dst), g) << 8)
        | blend_channel(blue(dst), b)
}
