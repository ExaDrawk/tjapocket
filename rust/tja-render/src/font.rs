//! Text rasterization used by the CPU scene renderer.
//!
//! The bitmap font remains as a dependency-free fallback for diagnostics, but
//! song-select text uses the same bundled M PLUS Rounded font as OpenTaiko
//! whenever the skin provides it. Glyphs are cached by character and pixel
//! size so the render loop does not rasterize Japanese text every frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::SystemTime;

use fontdue::{Font, FontSettings};

use crate::gpu::{GpuFilter, GpuSpriteDst};
use crate::{BlendMode, Frame, Texture};

mod draw;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_layer_cache_tests;

const GLYPHS: &[(char, [u8; 5])] = &[
    ('A', [0b010, 0b101, 0b111, 0b101, 0b101]),
    ('B', [0b110, 0b101, 0b110, 0b101, 0b110]),
    ('C', [0b011, 0b100, 0b100, 0b100, 0b011]),
    ('D', [0b110, 0b101, 0b101, 0b101, 0b110]),
    ('E', [0b111, 0b100, 0b110, 0b100, 0b111]),
    ('F', [0b111, 0b100, 0b110, 0b100, 0b100]),
    ('G', [0b011, 0b100, 0b101, 0b101, 0b011]),
    ('H', [0b101, 0b101, 0b111, 0b101, 0b101]),
    ('I', [0b111, 0b010, 0b010, 0b010, 0b111]),
    ('J', [0b001, 0b001, 0b001, 0b101, 0b010]),
    ('K', [0b101, 0b101, 0b110, 0b101, 0b101]),
    ('L', [0b100, 0b100, 0b100, 0b100, 0b111]),
    ('M', [0b101, 0b111, 0b111, 0b101, 0b101]),
    ('N', [0b110, 0b101, 0b101, 0b101, 0b101]),
    ('O', [0b010, 0b101, 0b101, 0b101, 0b010]),
    ('P', [0b110, 0b101, 0b110, 0b100, 0b100]),
    ('Q', [0b010, 0b101, 0b101, 0b110, 0b011]),
    ('R', [0b110, 0b101, 0b110, 0b101, 0b101]),
    ('S', [0b011, 0b100, 0b010, 0b001, 0b110]),
    ('T', [0b111, 0b010, 0b010, 0b010, 0b010]),
    ('U', [0b101, 0b101, 0b101, 0b101, 0b111]),
    ('V', [0b101, 0b101, 0b101, 0b101, 0b010]),
    ('W', [0b101, 0b101, 0b111, 0b111, 0b101]),
    ('X', [0b101, 0b101, 0b010, 0b101, 0b101]),
    ('Y', [0b101, 0b101, 0b010, 0b010, 0b010]),
    ('Z', [0b111, 0b001, 0b010, 0b100, 0b111]),
    ('0', [0b111, 0b101, 0b101, 0b101, 0b111]),
    ('1', [0b010, 0b110, 0b010, 0b010, 0b111]),
    ('2', [0b111, 0b001, 0b111, 0b100, 0b111]),
    ('3', [0b111, 0b001, 0b011, 0b001, 0b111]),
    ('4', [0b101, 0b101, 0b111, 0b001, 0b001]),
    ('5', [0b111, 0b100, 0b111, 0b001, 0b111]),
    ('6', [0b111, 0b100, 0b111, 0b101, 0b111]),
    ('7', [0b111, 0b001, 0b001, 0b001, 0b001]),
    ('8', [0b111, 0b101, 0b111, 0b101, 0b111]),
    ('9', [0b111, 0b101, 0b111, 0b001, 0b111]),
    (' ', [0b000, 0b000, 0b000, 0b000, 0b000]),
    ('-', [0b000, 0b000, 0b111, 0b000, 0b000]),
    ('.', [0b000, 0b000, 0b000, 0b000, 0b010]),
    ('!', [0b010, 0b010, 0b010, 0b000, 0b010]),
    ('+', [0b000, 0b010, 0b111, 0b010, 0b000]),
    ('(', [0b010, 0b100, 0b100, 0b100, 0b010]),
    (')', [0b010, 0b001, 0b001, 0b001, 0b010]),
    (':', [0b000, 0b010, 0b000, 0b010, 0b000]),
];

fn glyph(ch: char) -> Option<&'static [u8; 5]> {
    let upper = ch.to_ascii_uppercase();
    GLYPHS
        .iter()
        .find(|(c, _)| *c == upper)
        .map(|(_, rows)| rows)
}

/// Write a non-negative decimal value into `out` without allocating.
/// Digits are returned most-significant first; callers can choose their own
/// anchoring without constructing a temporary String.
pub fn decimal_digits(mut value: u64, out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let mut len = 0;
    loop {
        out[len] = (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 || len == out.len() {
            break;
        }
    }
    out[..len].reverse();
    len
}

fn draw_glyph(frame: &mut Frame, ch: char, x: f32, y: f32, scale: f32, color: u32) {
    let Some(rows) = glyph(ch) else {
        return;
    };
    for (row, bits) in rows.iter().enumerate() {
        for col in 0..3 {
            if bits & (0b100 >> col) != 0 {
                frame.fill_rect(
                    x + col as f32 * scale,
                    y + row as f32 * scale,
                    scale,
                    scale,
                    color,
                );
            }
        }
    }
}

/// Draw `text` top-left anchored at (x, y); `scale` = pixel cell size.
pub fn draw_text(frame: &mut Frame, text: &str, x: f32, y: f32, scale: f32, color: u32) {
    let mut pen_x = x;
    for ch in text.chars() {
        draw_glyph(frame, ch, pen_x, y, scale, color);
        pen_x += 4.0 * scale; // 3 columns + 1 spacing
    }
}

/// Draw a decimal value with the same bitmap glyph spacing as `draw_text`.
pub fn draw_decimal(frame: &mut Frame, value: u32, x: f32, y: f32, scale: f32, color: u32) {
    let mut digits = [0u8; 10];
    let len = decimal_digits(value as u64, &mut digits);
    for (index, digit) in digits[..len].iter().enumerate() {
        draw_glyph(
            frame,
            (b'0' + *digit) as char,
            x + index as f32 * 4.0 * scale,
            y,
            scale,
            color,
        );
    }
}

/// A baked glyph bitmap with the exact geometry of OpenTaiko's
/// `CSkiaSharpTextRenderer.DrawGlyph`, which bakes every glyph of the PC's
/// glyph cache: the ascent line is row 0, the pen origin is column `margin`,
/// and the mask is straight-alpha coverage in the PC's own encoding (fills are
/// DirectWrite's 17-level sample counts, edges Skia's 8-bit path coverage, both
/// through the white-paint mask pre-blend).
///
/// `LuaGlyphText` draws that bitmap as a `GL_LINEAR` textured quad, so the
/// compositor samples it bilinearly at the (possibly fractional) pen position
/// instead of snapping glyphs to whole pixels.
#[derive(Debug)]
struct CachedGlyph {
    /// Transparent padding left of the pen origin (the PC's glyph margin).
    margin: f32,
    width: usize,
    height: usize,
    /// Straight-alpha coverage, row-major, `width * height`.
    coverage: Vec<u8>,
    /// Inclusive bounds of the non-zero coverage, `None` when the glyph is blank.
    ink: Option<(usize, usize, usize, usize)>,
    advance_width: f32,
}

impl CachedGlyph {
    fn new(
        margin: f32,
        width: usize,
        height: usize,
        coverage: Vec<u8>,
        advance_width: f32,
    ) -> Self {
        let mut ink: Option<(usize, usize, usize, usize)> = None;
        for row in 0..height {
            let line = &coverage[row * width..(row + 1) * width];
            let Some(first) = line.iter().position(|alpha| *alpha != 0) else {
                continue;
            };
            let last = line.iter().rposition(|alpha| *alpha != 0).unwrap_or(first);
            ink = Some(match ink {
                None => (first, row, last, row),
                Some((x0, y0, x1, _)) => (x0.min(first), y0, x1.max(last), row),
            });
        }
        Self {
            margin,
            width,
            height,
            coverage,
            ink,
            advance_width,
        }
    }

    /// A blank glyph that still advances the pen.
    fn blank(advance_width: f32) -> Self {
        Self {
            margin: 0.0,
            width: 0,
            height: 0,
            coverage: Vec::new(),
            ink: None,
            advance_width,
        }
    }

    /// Bilinear coverage at the texel coordinate `u`/`v` (texel centres sit at
    /// `n + 0.5`), the filter OpenTaiko's textured quad uses.
    fn coverage_at(&self, u: f32, v: f32) -> f32 {
        let x = u - 0.5;
        let y = v - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        let tap = |x: i32, y: i32| -> f32 {
            if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
                0.0
            } else {
                self.coverage[y as usize * self.width + x as usize] as f32
            }
        };
        let top = tap(x0, y0) * (1.0 - tx) + tap(x0 + 1, y0) * tx;
        let bottom = tap(x0, y0 + 1) * (1.0 - tx) + tap(x0 + 1, y0 + 1) * tx;
        (top * (1.0 - ty) + bottom * ty) / 255.0
    }
}

/// One glyph outline in the bitmap space of `DrawGlyph`: the ascent line at
/// y = 0, the pen origin at `origin_x`, y down (the font's outlines are y up).
struct GlyphPathBuilder {
    builder: tiny_skia::PathBuilder,
    scale: f32,
    origin_x: f32,
    origin_y: f32,
}

impl GlyphPathBuilder {
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.origin_x + x * self.scale,
            self.origin_y - y * self.scale,
        )
    }
}

impl ttf_parser::OutlineBuilder for GlyphPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.builder.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.builder.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.point(x1, y1);
        let (x, y) = self.point(x, y);
        self.builder.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.point(x1, y1);
        let (x2, y2) = self.point(x2, y2);
        let (x, y) = self.point(x, y);
        self.builder.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.builder.close();
    }
}

/// The sRGB transfer function, the mask pre-blend Skia applies to an A8 glyph
/// mask baked with white paint (SkMaskGamma with SkColorSpaceLuminance).
fn pc_coverage_gamma() -> &'static [u8; 256] {
    static TABLE: OnceLock<[u8; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u8; 256];
        for (value, slot) in table.iter_mut().enumerate() {
            let linear = value as f32 / 255.0;
            let encoded = if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            };
            *slot = (encoded * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        table
    })
}

/// The alpha transfer of the PC's whole-string text bitmap: `LuaText`
/// (`TEXT:Create` / `GetText`) bakes a line with `CFontRenderer.DrawText` and
/// uploads it as a `CTexture`, and that texture reaches the screen with less
/// alpha than the same glyph mask carries on the per-glyph path.  The mask is
/// quantised to 17 levels (the 4x4 coverage grid), and every measured string
/// (28 pt digits, 20 pt dashes) maps those levels the same way, so the curve is
/// a fixed function of the mask value rather than of the glyph, size or text
/// colour.  Measured on the PC capture per level:
///
/// ```text
/// mask   71  99 120 137 152 165 177 188 197 207 216 224 233 240 248 255
/// alpha  11  21  32  44  55  67  78  91 103 116 130 145 161 180 204 255
/// ```
///
/// In terms of the linear coverage `c` the curve is `1 - (1 - c)^0.62`
/// (within ~2/255 at every level); the table is kept exact.  Values between
/// the levels are interpolated, which only happens for the anti-aliased edge
/// stroke (a fill always lands on a level).
fn string_texture_alpha(mask: u8) -> u8 {
    const CURVE: [(u8, u8); 16] = [
        (71, 11),
        (99, 21),
        (120, 32),
        (137, 44),
        (152, 55),
        (165, 67),
        (177, 78),
        (188, 91),
        (197, 103),
        (207, 116),
        (216, 130),
        (224, 145),
        (233, 161),
        (240, 180),
        (248, 204),
        (255, 255),
    ];
    let mask = mask as i32;
    let mut previous = (0i32, 0i32);
    for &(level, alpha) in CURVE.iter() {
        let (level, alpha) = (level as i32, alpha as i32);
        if mask <= level {
            let span = level - previous.0;
            if span <= 0 {
                return alpha as u8;
            }
            let crossed = mask - previous.0;
            return (previous.1 + (alpha - previous.1) * crossed / span) as u8;
        }
        previous = (level, alpha);
    }
    255
}

/// Count of a 4x4 sub-pixel sample grid inside the outline: DirectWrite's
/// grayscale text coverage (the PC's glyph textures only hold 17 levels, i.e.
/// 16 samples per pixel), so a fill mask has to be sampled the same way rather
/// than evaluated as an exact area.
fn dw_sample_coverage(path: &tiny_skia::Path, width: usize, height: usize) -> Vec<u8> {
    // 4x4 samples per pixel and 17 coverage levels: the resolution and lattice
    // the PC's glyph textures show, with the samples at the cell centres.
    const SAMPLES: usize = 4;
    const LEVELS: u32 = 16;
    // Curve chords stay far below a sample step, and the coverage only needs
    // the pixel the chord crosses to be right.
    const TOLERANCE: f32 = 0.1;

    // Flatten every contour into chords in device pixels (y down).
    let mut contours: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    let mut last = (0.0f32, 0.0f32);
    fn flatten(from: (f32, f32), points: &[(f32, f32)], current: &mut Vec<(f32, f32)>) {
        let mut length = 0.0;
        let mut previous = from;
        for &point in points {
            length += (point.0 - previous.0).hypot(point.1 - previous.1);
            previous = point;
        }
        let steps = (length / TOLERANCE).ceil().clamp(1.0, 256.0) as usize;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let mt = 1.0 - t;
            let point = if points.len() == 2 {
                (
                    mt * mt * from.0 + 2.0 * mt * t * points[0].0 + t * t * points[1].0,
                    mt * mt * from.1 + 2.0 * mt * t * points[0].1 + t * t * points[1].1,
                )
            } else {
                (
                    mt * mt * mt * from.0
                        + 3.0 * mt * mt * t * points[0].0
                        + 3.0 * mt * t * t * points[1].0
                        + t * t * t * points[2].0,
                    mt * mt * mt * from.1
                        + 3.0 * mt * mt * t * points[0].1
                        + 3.0 * mt * t * t * points[1].1
                        + t * t * t * points[2].1,
                )
            };
            current.push(point);
        }
    }
    for segment in path.segments() {
        match segment {
            tiny_skia::PathSegment::MoveTo(point) => {
                if current.len() > 2 {
                    contours.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                last = (point.x, point.y);
                current.push(last);
            }
            tiny_skia::PathSegment::LineTo(point) => {
                last = (point.x, point.y);
                current.push(last);
            }
            tiny_skia::PathSegment::QuadTo(a, b) => {
                flatten(last, &[(a.x, a.y), (b.x, b.y)], &mut current);
                last = (b.x, b.y);
            }
            tiny_skia::PathSegment::CubicTo(a, b, c) => {
                flatten(last, &[(a.x, a.y), (b.x, b.y), (c.x, c.y)], &mut current);
                last = (c.x, c.y);
            }
            tiny_skia::PathSegment::Close => {
                if current.len() > 2 {
                    contours.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
            }
        }
    }
    if current.len() > 2 {
        contours.push(current);
    }
    let mut coverage = vec![0u8; width * height];
    if contours.is_empty() {
        return coverage;
    }

    // Non-horizontal edges, sorted by their first scanline, walked as an active
    // list so a scanline only tests the edges crossing it. The direction is the
    // contour's winding sign, so overlapping contours fill by non-zero winding.
    let mut edges: Vec<(f32, f32, f32, f32, i32)> = Vec::new();
    for contour in &contours {
        let count = contour.len();
        for index in 0..count {
            let (x0, y0) = contour[index];
            let (x1, y1) = contour[(index + 1) % count];
            if y0 == y1 {
                continue;
            }
            if y0 < y1 {
                edges.push((x0, y0, x1, y1, 1));
            } else {
                edges.push((x1, y1, x0, y0, -1));
            }
        }
    }
    edges.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut active: Vec<usize> = Vec::new();
    let mut cursor = 0usize;
    let mut crossings: Vec<(f32, i32)> = Vec::new();
    let mut runs: Vec<(f32, f32)> = Vec::new();
    let mut counts = vec![0u16; width * height];
    for row in 0..height {
        for sample_row in 0..SAMPLES {
            let y = row as f32 + (sample_row as f32 + 0.5) / SAMPLES as f32;
            while cursor < edges.len() && edges[cursor].1 <= y {
                active.push(cursor);
                cursor += 1;
            }
            active.retain(|&index| edges[index].3 > y);
            crossings.clear();
            for &index in active.iter() {
                let (x0, y0, x1, y1, direction) = edges[index];
                let t = (y - y0) / (y1 - y0);
                crossings.push((x0 + (x1 - x0) * t, direction));
            }
            if crossings.is_empty() {
                continue;
            }
            crossings.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            runs.clear();
            let mut winding = 0i32;
            let mut start = 0.0f32;
            for &(x, direction) in crossings.iter() {
                let was_inside = winding != 0;
                winding += direction;
                let is_inside = winding != 0;
                if !was_inside && is_inside {
                    start = x;
                } else if was_inside && !is_inside {
                    runs.push((start, x));
                }
            }
            // Sample x positions sit at (k + OFFSET) / SAMPLES.
            for &(left, right) in runs.iter() {
                let first = (left * SAMPLES as f32 - 0.5).ceil().max(0.0) as usize;
                let end = (right * SAMPLES as f32 - 0.5).ceil().max(0.0) as usize;
                for sample in first..end {
                    let column = sample / SAMPLES;
                    if column < width {
                        counts[row * width + column] += 1;
                    }
                }
            }
        }
    }
    // DirectWrite reports levels + 1 coverage values per pixel.
    let total = (SAMPLES * SAMPLES) as u32;
    for (value, count) in coverage.iter_mut().zip(counts.iter()) {
        let quantized = (*count as u32 * LEVELS * 2 + total) / (2 * total);
        *value = ((quantized * 255 + LEVELS / 2) / LEVELS).min(255) as u8;
    }
    coverage
}

/// Bake one glyph with the geometry of OpenTaiko's glyph cache:
/// `CSkiaSharpTextRenderer.DrawGlyph` rasterizes the glyph outline at
/// `(margin, |Ascent|)` into a `ceil(advance) + 2*margin` wide,
/// `ceil(Descent - Ascent) + margin` tall bitmap, either filled or stroked with
/// a round-join stroke of `2 * radius` (the edge layer).
///
/// The outline is rasterized by tiny-skia, which is Skia's path rasterizer
/// ported to Rust; against the PC's own libSkiaSharp bitmaps the masks come out
/// identical (checked byte for byte on a sample of the shipped face) apart from
/// a couple of percent of pixels around the flattened curves.
/// The glyph outline in the bitmap space of `DrawGlyph`, with the bitmap's
/// geometry: `(path, margin, width, height, advance)`.
fn glyph_outline(
    data: &[u8],
    ch: char,
    px: f32,
    radius: f32,
) -> Option<(tiny_skia::Path, f32, usize, usize, f32)> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    let upem = face.units_per_em() as f32;
    if !upem.is_finite() || upem <= 0.0 || !px.is_finite() || px <= 0.0 {
        return None;
    }
    let glyph_id = face.glyph_index(ch)?;
    let scale = px / upem;
    let advance_width = face.glyph_hor_advance(glyph_id)? as f32 * scale;
    let ascent = face.ascender() as f32 * scale;
    let descent = -(face.descender() as f32) * scale;
    // The PC's glyph cache draws with `SKFont` subpixel positioning off, so
    // Skia snaps the glyph origin to whole pixels (the 55.9 px ascent line
    // rasterizes at 56): bake at the snapped origin, exactly like the atlas.
    let origin_y = ascent.round();
    // The PC's glyph-cache margin: half its default edge stroke plus 3 px slack,
    // grown when a tag asks for a wider outline.
    let margin = (radius.max(px * 4.0 / 30.0)).ceil().max(0.0) + 3.0;
    let width = advance_width.ceil().max(1.0) as usize + 2 * margin as usize;
    let height = (ascent + descent).ceil().max(1.0) as usize + margin as usize;
    if width == 0 || height == 0 || width.checked_mul(height).is_none() {
        return None;
    }
    let mut builder = GlyphPathBuilder {
        builder: tiny_skia::PathBuilder::new(),
        scale,
        origin_x: margin,
        origin_y,
    };
    face.outline_glyph(glyph_id, &mut builder)?;
    let path = builder.builder.finish()?;
    Some((path, margin, width, height, advance_width))
}

fn bake_glyph(data: &[u8], ch: char, px: f32, radius: f32) -> Option<CachedGlyph> {
    let (path, margin, width, height, advance_width) = glyph_outline(data, ch, px, radius)?;
    let mut coverage: Vec<u8> = if radius > 0.0 {
        // A framed glyph (`SKPaint.Style = Stroke`) makes Skia rasterize the
        // stroked *path* itself (`SkScalerContext::fGenerateImageFromPath`), so
        // the edge layer is full 8-bit area coverage: tiny-skia is that
        // rasterizer ported to Rust. Verified byte-identical to the PC's
        // libSkiaSharp on most glyphs.
        let mut pixmap = tiny_skia::Pixmap::new(width as u32, height as u32)?;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(255, 255, 255, 255);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width: radius * 2.0,
            line_cap: tiny_skia::LineCap::Butt,
            line_join: tiny_skia::LineJoin::Round,
            ..tiny_skia::Stroke::default()
        };
        pixmap.stroke_path(
            &path,
            &paint,
            &stroke,
            tiny_skia::Transform::identity(),
            None,
        );
        pixmap.data().iter().skip(3).step_by(4).copied().collect()
    } else {
        // Plain fills come from DirectWrite (`SkScalerContext_DW`): grayscale
        // antialiasing of a 4x4 sub-pixel sample grid, i.e. only 17 coverage
        // levels, not an analytic area.
        dw_sample_coverage(&path, width, height)
    };
    // OpenTaiko bakes every glyph white, and Skia's mask pre-blend for an A8
    // mask with white paint is the sRGB transfer function (SkMaskGamma built
    // from the paint's luminance 255 against a black destination). The encoded
    // mask is what the PC uploads, so the sRGB-space framebuffer blend needs no
    // further correction.
    let gamma = pc_coverage_gamma();
    for value in &mut coverage {
        *value = gamma[*value as usize];
    }
    Some(CachedGlyph::new(
        margin,
        width,
        height,
        coverage,
        advance_width,
    ))
}

/// A TrueType font with a small raster cache for scene text.
pub struct GlyphFont {
    font: Arc<Font>,
    /// The font file, kept for the GPOS kerning table and glyph outlines that
    /// fontdue does not expose. Shared with the parsed font between loaders.
    data: Option<Arc<Vec<u8>>>,
    source: Option<PathBuf>,
    /// PC line metrics `(ascent, descent, line spacing)` in em units, when this
    /// face stands in for the PC's default family (see [`MS_UI_GOTHIC_LINE_METRICS`]).
    /// Placement reads them; rasterization keeps the face's own metrics.
    pc_line_metrics: Option<(f32, f32, f32)>,
    cache: HashMap<(char, u32, u32, u32), CachedGlyph>,
    /// Text layers kept from earlier frames. The C# skin keeps its baked text
    /// textures the same way (`TitleTextureKey` dictionary, TitleTextureKey.cs:14-22),
    /// so an unchanged line is not rasterized and uploaded again every frame.
    layer_cache: HashMap<TextLayerKey, CachedTextLayer>,
    /// Coloured glyph quads for the GPU present path, keyed by what the pixels depend on (the character, its
    /// size and effect, the fill) and never by position or opacity: those ride on the recorded quad, so a
    /// moving or fading glyph reuses its baked pixels (LuaGlyphText's `_fills` / `_edges` caches in C#).
    colored_cache: HashMap<ColoredGlyphKey, Option<CachedColoredGlyph>>,
    /// Pair kerning in font units, as the skin's `FontKerning` shaping asks for.
    kerning: std::cell::RefCell<HashMap<(char, char), i32>>,
}

/// MS UI Gothic, the 0.5.3 `FontName` default (`CConfigIni.cs:1365`), as
/// `(ascent, descent, line spacing)` in em units. Read from the installed face
/// (`C:\Windows\Fonts\msgothic.ttc`, "MS UI Gothic"): unitsPerEm 256, hhea and
/// OS/2 win ascent 220, descent 36, line gap 0. The font itself is not bundled
/// or copied; only these numbers are kept, for placing text when TJA Pocket's
/// default font has to stand in for the PC's MS UI Gothic.
pub const MS_UI_GOTHIC_LINE_METRICS: (f32, f32, f32) = (220.0 / 256.0, 36.0 / 256.0, 1.0);

/// What a baked text layer depends on: the drawn text, its style, the opacity it
/// was composited with, the effective clip and the scratch box around it.
#[derive(Hash, PartialEq, Eq)]
struct TextLayerKey {
    text: String,
    size: u32,
    fill_tag: u8,
    fill_top: u32,
    fill_bottom: u32,
    radius: u32,
    scale: u32,
    string_texture: bool,
    opacity: u32,
    clip: Option<[i32; 4]>,
    box_left: i32,
    box_top: i32,
    box_width: u32,
    box_height: u32,
}

/// A baked text layer and where its top-left pixel sits relative to the text origin.
struct CachedTextLayer {
    texture: Texture,
    offset_x: f32,
    offset_y: f32,
}

/// Bounded like the glyph cache: a skin cycle reuses a few screens of lines.
const TEXT_LAYER_CACHE_LIMIT: usize = 128;

/// What a coloured glyph quad's pixels depend on: the character, the size and effect (outline width), the fill
/// (solid colour or gradient) and whether the PC whole-string transfer applies. Position and opacity are not
/// here; they are the quad's.
#[derive(Hash, PartialEq, Eq)]
struct ColoredGlyphKey {
    ch: char,
    size: u32,
    radius: u32,
    fill_tag: u8,
    fill_top: u32,
    fill_bottom: u32,
    string_texture: bool,
}

/// A coloured glyph ready to record: its texture is cropped to the ink, and `offset`/`size` place it from the
/// pen origin at scale 1.
#[derive(Clone)]
struct CachedColoredGlyph {
    texture: Texture,
    /// Ink top-left from the pen origin, in font pixels.
    origin: (f32, f32),
    /// Ink size in font pixels.
    size: (f32, f32),
}

/// `(r, g, b, a)` of an ARGB colour: the channels 0..255 and the alpha 0..1.
fn argb_parts(color: u32) -> (f32, f32, f32, f32) {
    (
        ((color >> 16) & 0xFF) as f32,
        ((color >> 8) & 0xFF) as f32,
        (color & 0xFF) as f32,
        ((color >> 24) & 0xFF) as f32 / 255.0,
    )
}

/// The inclusive bounds of the non-zero coverage, `None` for a blank mask.
fn ink_bounds(
    coverage: &[u8],
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    let mut ink: Option<(usize, usize, usize, usize)> = None;
    for row in 0..height {
        let line = &coverage[row * width..(row + 1) * width];
        let Some(first) = line.iter().position(|alpha| *alpha != 0) else {
            continue;
        };
        let last = line.iter().rposition(|alpha| *alpha != 0).unwrap_or(first);
        ink = Some(match ink {
            None => (first, row, last, row),
            Some((x0, y0, x1, _)) => (x0.min(first), y0, x1.max(last), row),
        });
    }
    ink
}

/// GPOS pair kerning for the `kern` feature of the font's default script, in
/// font units. `None` when the font has no GPOS kern feature at all.
fn gpos_kern_units(data: &[u8], left: char, right: char) -> Option<i32> {
    use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    let gpos = face.tables().gpos?;
    let kern_tag = ttf_parser::Tag::from_bytes(b"kern").0;
    // HarfBuzz takes the kern feature of the run's script; every script of a
    // skin font points at the same pair lookups, so pick the first known one.
    let mut feature = None;
    for tag in [b"DFLT", b"latn", b"kana", b"hani", b"jpan"] {
        let Some(script) = gpos.scripts.find(ttf_parser::Tag::from_bytes(tag)) else {
            continue;
        };
        let Some(language) = script.default_language else {
            continue;
        };
        let mut index = language
            .required_feature
            .filter(|i| gpos.features.get(*i).is_some_and(|f| f.tag.0 == kern_tag));
        if index.is_none() {
            index = language
                .feature_indices
                .into_iter()
                .find(|i| gpos.features.get(*i).is_some_and(|f| f.tag.0 == kern_tag));
        }
        if let Some(feature_index) = index {
            feature = gpos.features.get(feature_index);
            break;
        }
    }
    let feature = feature?;
    let left = face.glyph_index(left)?;
    let right = face.glyph_index(right)?;

    let mut total = 0i32;
    let mut pair_adjustment = |subtable: &PositioningSubtable| {
        let PositioningSubtable::Pair(pair) = subtable else {
            return;
        };
        let advance = match pair {
            PairAdjustment::Format1 { coverage, sets } => coverage
                .get(left)
                .and_then(|index| sets.get(index))
                .and_then(|set| set.get(right))
                .map(|(first, second)| first.x_advance as i32 + second.x_advance as i32),
            PairAdjustment::Format2 {
                coverage,
                classes,
                matrix,
            } => {
                if coverage.get(left).is_none() {
                    return;
                }
                matrix
                    .get((classes.0.get(left), classes.1.get(right)))
                    .map(|(first, second)| first.x_advance as i32 + second.x_advance as i32)
            }
        };
        total += advance.unwrap_or(0);
    };
    for lookup_index in feature.lookup_indices {
        let Some(lookup) = gpos.lookups.get(lookup_index) else {
            continue;
        };
        for subtable in lookup.subtables.into_iter::<PositioningSubtable>() {
            pair_adjustment(&subtable);
        }
    }
    Some(total)
}

#[derive(Hash, PartialEq, Eq)]
struct FontFileKey {
    path: PathBuf,
    bytes: u64,
    modified: Option<SystemTime>,
    managed_revision: Option<String>,
}

type FileFontEntry = (Weak<Font>, Weak<Vec<u8>>);
static FILE_FONTS: OnceLock<Mutex<HashMap<FontFileKey, FileFontEntry>>> = OnceLock::new();

fn managed_font_revision(path: &Path) -> Option<String> {
    path.ancestors().skip(1).find_map(|parent| {
        let marker = parent.join(".tja-pocket-assets.sha256");
        if std::fs::metadata(&marker).ok()?.len() != 64 {
            return None;
        }
        std::fs::read_to_string(marker).ok().filter(|revision| {
            revision.len() == 64 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    })
}

/// Glyph fill for [`GlyphFont::draw_styled_text`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFill {
    /// A single ARGB colour.
    Solid(u32),
    /// A vertical top→bottom ARGB gradient over the line's ink box, the PC
    /// `<g.#top.#bottom>` tag.
    Gradient(u32, u32),
}

impl GlyphFont {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::from_owned_bytes(bytes.to_vec())
    }

    /// Parse bytes the loader already owns; the vector is shared with glyph
    /// consumers instead of copied (3-15 MB for a CJK face).
    fn from_owned_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let font = Font::from_bytes(bytes.as_slice(), FontSettings::default())
            .map_err(|error| format!("font parse failed: {error}"))?;
        Ok(Self::with_shared(Arc::new(font), Some(Arc::new(bytes))))
    }

    pub fn name(&self) -> Option<&str> {
        self.font.name()
    }

    pub fn source_path(&self) -> Option<&Path> {
        self.source.as_deref()
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let metadata = std::fs::metadata(&canonical)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let key = FontFileKey {
            managed_revision: managed_font_revision(&canonical),
            path: canonical,
            bytes: metadata.len(),
            modified: metadata.modified().ok(),
        };
        // Stage-local glyph caches stay independent; the expensive immutable
        // font parser is shared exactly as OpenTaiko's private font family.
        // Hold this load-only lock through parsing to avoid duplicate parses
        // when menu/background initialization requests the same file together.
        let mut fonts = FILE_FONTS
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some((font, bytes)) = fonts.get(&key) {
            if let (Some(font), Some(bytes)) = (font.upgrade(), bytes.upgrade()) {
                let mut loaded = Self::with_shared(font, Some(bytes));
                loaded.source = Some(key.path);
                return Ok(loaded);
            }
        }
        if fonts.len() >= 128 {
            fonts.retain(|_, (font, bytes)| font.strong_count() > 0 || bytes.strong_count() > 0);
        }
        let bytes =
            std::fs::read(&key.path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut font = Self::from_owned_bytes(bytes)?;
        let shared_bytes = font.data.clone().expect("from_owned_bytes keeps its data");
        font.source = Some(key.path.clone());
        fonts.insert(
            key,
            (Arc::downgrade(&font.font), Arc::downgrade(&shared_bytes)),
        );
        drop(shared_bytes);
        Ok(font)
    }

    fn with_shared(font: Arc<Font>, data: Option<Arc<Vec<u8>>>) -> Self {
        Self {
            font,
            data,
            source: None,
            pc_line_metrics: None,
            cache: HashMap::new(),
            layer_cache: HashMap::new(),
            colored_cache: HashMap::new(),
            kerning: std::cell::RefCell::new(HashMap::new()),
        }
    }

    /// Marks this face as the stand-in for OpenTaiko's PC default family, so
    /// placement uses the PC's vertical metrics while glyphs stay this face's.
    pub fn with_pc_line_metrics(mut self, metrics: (f32, f32, f32)) -> Self {
        self.pc_line_metrics = Some(metrics);
        self
    }

    /// `(ascent, descent, line spacing)` in em units to place text with, when
    /// this face stands in for the PC's default family.
    pub fn pc_line_metrics(&self) -> Option<(f32, f32, f32)> {
        self.pc_line_metrics
    }

    /// Text sizes are kept at 1/64 px, matching OpenTaiko's float `TextSize`
    /// (pt * 1.3) instead of rounding every request to whole pixels.
    fn size_key(size: f32) -> u32 {
        (size.clamp(1.0, 4096.0) * 64.0).round() as u32
    }

    fn size_px(size: f32) -> f32 {
        Self::size_key(size) as f32 / 64.0
    }

    fn size_of_key(key: u32) -> f32 {
        key as f32 / 64.0
    }

    fn ensure_glyph(&mut self, ch: char, size: f32) -> &CachedGlyph {
        self.ensure_glyph_layer(ch, size, 0, 1024)
    }

    fn ensure_glyph_layer(
        &mut self,
        ch: char,
        size: f32,
        radius_sixteenths: u32,
        _scale_key: u32,
    ) -> &CachedGlyph {
        // The bitmap no longer depends on the horizontal squish: LuaGlyphText
        // stretches the whole quad, so the mask stays at the font's size.
        let key = (ch, Self::size_key(size), radius_sixteenths, 1024);
        let font = &self.font;
        let data = self.data.clone();
        self.cache.entry(key).or_insert_with(|| {
            let px = Self::size_of_key(key.1);
            let radius = key.2 as f32 / 16.0;
            data.as_ref()
                .and_then(|data| bake_glyph(data, ch, px, radius))
                .unwrap_or_else(|| CachedGlyph::blank(font.metrics(ch, px).advance_width))
        })
    }

    /// The font's kerning between two neighbours in font units (negative tucks
    /// them together), matching OpenTaiko's `FontKerning=1` shaping.
    fn kerning_units(&self, left: char, right: char) -> i32 {
        if let Some(&units) = self.kerning.borrow().get(&(left, right)) {
            return units;
        }
        let units = self
            .data
            .as_ref()
            .and_then(|data| gpos_kern_units(data, left, right))
            .unwrap_or_else(|| {
                // Legacy `kern` table (fontdue parses it; its value is scaled
                // by px / units_per_em, so ask at one em).
                let upem = self.font.units_per_em();
                self.font
                    .horizontal_kern(left, right, upem)
                    .map(|value| value.round() as i32)
                    .unwrap_or(0)
            });
        self.kerning.borrow_mut().insert((left, right), units);
        units
    }

    /// Pair kerning at `size` in pixels, for callers that lay text out themselves.
    pub fn pair_kerning(&self, left: char, right: char, size: f32) -> f32 {
        let units = self.kerning_units(left, right);
        if units == 0 {
            return 0.0;
        }
        units as f32 * Self::size_px(size) / self.font.units_per_em().max(1.0)
    }

    pub fn measure_text(&self, text: &str, size: f32) -> f32 {
        let size = Self::size_px(size);
        let mut width = 0.0;
        let mut previous: Option<char> = None;
        for ch in text.chars() {
            width += self.font.metrics(ch, size).advance_width;
            if let Some(left) = previous {
                width += self.pair_kerning(left, ch, size);
            }
            previous = Some(ch);
        }
        width
    }

    /// The face's ascent for `size` px (where [`Self::draw_text`] puts the baseline).
    pub fn ascent(&self, size: f32) -> f32 {
        let size = Self::size_px(size);
        self.font
            .horizontal_line_metrics(size)
            .map(|metrics| metrics.ascent)
            .unwrap_or(size)
    }

    /// OpenTaiko's line pitch when stacking `\n`: `Descent - Ascent` (the ink
    /// line height, line gap excluded).
    pub fn line_height(&self, size: f32) -> f32 {
        if let Some((_, _, spacing)) = self.pc_line_metrics {
            return spacing * Self::size_px(size);
        }
        self.body_height(size)
    }

    /// Font body without line gap, matching Skia's descent minus ascent.
    pub fn body_height(&self, size: f32) -> f32 {
        let size = Self::size_px(size);
        if let Some((ascent, descent, _)) = self.pc_line_metrics {
            return (ascent + descent) * size;
        }
        self.font
            .horizontal_line_metrics(size)
            .map(|metrics| metrics.ascent - metrics.descent)
            .unwrap_or(size)
    }

    /// Populate glyph coverage before a text layer enters its first frame.
    pub fn prewarm_text(&mut self, text: &str, size: f32) {
        for ch in text.chars() {
            self.ensure_glyph(ch, size);
        }
    }
}
