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

use crate::Frame;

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

#[derive(Debug)]
struct CachedGlyph {
    xmin: i32,
    ymin: i32,
    height: usize,
    advance_width: f32,
    visible_pixels: Vec<VisibleGlyphPixel>,
}

#[derive(Debug)]
struct VisibleGlyphPixel {
    row: u32,
    col: u32,
    coverage: u8,
}

/// A TrueType font with a small raster cache for scene text.
pub struct GlyphFont {
    font: Arc<Font>,
    source: Option<PathBuf>,
    cache: HashMap<(char, u32, u32, u32), CachedGlyph>,
}

/// A round outline is the union of the glyph's coverage expanded by a disc.
/// Cache this mask rather than drawing eight displaced copies of the text:
/// separated copies leave holes and visibly duplicate thin glyph strokes.
fn round_outline(glyph: CachedGlyph, radius: f32) -> CachedGlyph {
    if glyph.visible_pixels.is_empty() || radius <= 0.0 {
        return glyph;
    }
    let padding = radius.ceil() as i32;
    let width = glyph
        .visible_pixels
        .iter()
        .map(|pixel| pixel.col)
        .max()
        .unwrap() as usize
        + 1
        + 2 * padding as usize;
    let height = glyph.height + 2 * padding as usize;
    let mut coverage = vec![0u8; width * height];
    let mut disc = Vec::new();
    for dy in -padding..=padding {
        for dx in -padding..=padding {
            let weight = (radius + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
            if weight > 0.0 {
                disc.push((dx, dy, weight));
            }
        }
    }
    for pixel in &glyph.visible_pixels {
        for &(dx, dy, weight) in &disc {
            let x = (pixel.col as i32 + padding + dx) as usize;
            let y = (pixel.row as i32 + padding + dy) as usize;
            let index = y * width + x;
            coverage[index] = coverage[index].max((pixel.coverage as f32 * weight).round() as u8);
        }
    }
    CachedGlyph {
        xmin: glyph.xmin - padding,
        ymin: glyph.ymin - padding,
        height,
        advance_width: glyph.advance_width,
        visible_pixels: coverage
            .into_iter()
            .enumerate()
            .filter(|(_, alpha)| *alpha != 0)
            .map(|(index, alpha)| VisibleGlyphPixel {
                row: (index / width) as u32,
                col: (index % width) as u32,
                coverage: alpha,
            })
            .collect(),
    }
}

/// Downsample coverage along X only, retaining the original baseline/height.
/// OpenTaiko fits long title textures horizontally rather than shrinking fonts.
fn fit_glyph_width(mut glyph: CachedGlyph, scale: f32) -> CachedGlyph {
    if scale >= 1.0 || glyph.visible_pixels.is_empty() {
        glyph.advance_width *= scale;
        return glyph;
    }
    let source_width = glyph.visible_pixels.iter().map(|p| p.col).max().unwrap() as usize + 1;
    let width = (source_width as f32 * scale).ceil().max(1.0) as usize;
    let mut coverage = vec![0.0f32; width * glyph.height];
    for pixel in &glyph.visible_pixels {
        let left = pixel.col as f32 * scale;
        let right = left + scale;
        for x in left.floor() as usize..(right.ceil() as usize).min(width) {
            let overlap = (right.min(x as f32 + 1.0) - left.max(x as f32)).max(0.0);
            coverage[pixel.row as usize * width + x] += pixel.coverage as f32 * overlap;
        }
    }
    glyph.xmin = (glyph.xmin as f32 * scale).round() as i32;
    glyph.advance_width *= scale;
    glyph.visible_pixels = coverage
        .into_iter()
        .enumerate()
        .filter_map(|(index, alpha)| {
            let alpha = alpha.round().clamp(0.0, 255.0) as u8;
            (alpha > 0).then_some(VisibleGlyphPixel {
                row: (index / width) as u32,
                col: (index % width) as u32,
                coverage: alpha,
            })
        })
        .collect();
    glyph
}

#[derive(Hash, PartialEq, Eq)]
struct FontFileKey {
    path: PathBuf,
    bytes: u64,
    modified: Option<SystemTime>,
    managed_revision: Option<String>,
}

static FILE_FONTS: OnceLock<Mutex<HashMap<FontFileKey, Weak<Font>>>> = OnceLock::new();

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

impl GlyphFont {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let font = Font::from_bytes(bytes, FontSettings::default())
            .map_err(|error| format!("font parse failed: {error}"))?;
        Ok(Self::with_shared(Arc::new(font)))
    }

    pub fn name(&self) -> Option<&str> { self.font.name() }

    pub fn source_path(&self) -> Option<&Path> { self.source.as_deref() }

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
        if let Some(font) = fonts.get(&key).and_then(Weak::upgrade) {
            let mut loaded = Self::with_shared(font);
            loaded.source = Some(key.path);
            return Ok(loaded);
        }
        if fonts.len() >= 128 {
            fonts.retain(|_, font| font.strong_count() > 0);
        }
        let bytes =
            std::fs::read(&key.path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut font = Self::from_bytes(&bytes)?;
        font.source = Some(key.path.clone());
        fonts.insert(key, Arc::downgrade(&font.font));
        Ok(font)
    }

    fn with_shared(font: Arc<Font>) -> Self {
        Self {
            font,
            source: None,
            cache: HashMap::new(),
        }
    }

    fn size_key(size: f32) -> u32 {
        size.clamp(1.0, 4096.0).round() as u32
    }

    fn ensure_glyph(&mut self, ch: char, size: f32) -> &CachedGlyph {
        self.ensure_glyph_layer(ch, size, 0, 1024)
    }

    fn ensure_glyph_layer(
        &mut self,
        ch: char,
        size: f32,
        radius_sixteenths: u32,
        scale_key: u32,
    ) -> &CachedGlyph {
        let key = (ch, Self::size_key(size), radius_sixteenths, scale_key);
        let font = &self.font;
        self.cache.entry(key).or_insert_with(|| {
            let (metrics, coverage) = font.rasterize(ch, key.1 as f32);
            let visible_pixels = if metrics.width == 0 {
                Vec::new()
            } else {
                coverage
                    .into_iter()
                    .enumerate()
                    .filter(|(_, value)| *value != 0)
                    .map(|(index, value)| VisibleGlyphPixel {
                        row: (index / metrics.width) as u32,
                        col: (index % metrics.width) as u32,
                        coverage: value,
                    })
                    .collect()
            };
            let glyph = CachedGlyph {
                xmin: metrics.xmin,
                ymin: metrics.ymin,
                height: metrics.height,
                advance_width: metrics.advance_width,
                visible_pixels,
            };
            fit_glyph_width(
                round_outline(glyph, key.2 as f32 / 16.0),
                key.3 as f32 / 1024.0,
            )
        })
    }

    pub fn measure_text(&self, text: &str, size: f32) -> f32 {
        let size = Self::size_key(size) as f32;
        text.chars()
            .map(|ch| self.font.metrics(ch, size).advance_width)
            .sum()
    }

    pub fn line_height(&self, size: f32) -> f32 {
        let size = Self::size_key(size) as f32;
        self.font
            .horizontal_line_metrics(size)
            .map(|metrics| metrics.new_line_size)
            .unwrap_or(size)
    }

    /// Font body without line gap, matching Skia's descent minus ascent.
    pub fn body_height(&self, size: f32) -> f32 {
        let size = Self::size_key(size) as f32;
        self.font.horizontal_line_metrics(size)
            .map(|metrics| metrics.ascent - metrics.descent).unwrap_or(size)
    }

    /// Populate glyph coverage before a text layer enters its first frame.
    pub fn prewarm_text(&mut self, text: &str, size: f32) {
        for ch in text.chars() {
            self.ensure_glyph(ch, size);
        }
    }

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
        self.draw_text_layer(frame, text, x, y, size, color, 0, 1024);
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
        let radius = if radius.is_finite() {
            radius.clamp(0.0, size.max(1.0))
        } else {
            0.0
        };
        let radius_sixteenths = (radius * 16.0).round() as u32;
        if radius_sixteenths > 0 {
            self.draw_text_layer(frame, text, x, y, size, outline, radius_sixteenths, 1024);
        }
        self.draw_text(frame, text, x, y, size, fill);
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
        self.draw_outlined_text_fitted_anchored(frame, text, center_x, y, size,
            max_width, fill, outline, radius, 0.5);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text_fitted_anchored(
        &mut self, frame: &mut Frame, text: &str, x: f32, y: f32, size: f32,
        max_width: f32, fill: u32, outline: u32, radius: f32, anchor: f32,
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
        self.draw_outlined_text_scaled(frame, text, left, y, size, scale_key as f32 / 1024.0, fill, outline, radius);
    }

    /// Horizontal-only fitting; vertical glyph metrics and outline stay intact.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text_scaled(
        &mut self, frame: &mut Frame, text: &str, x: f32, y: f32,
        size: f32, scale_x: f32, fill: u32, outline: u32, radius: f32,
    ) {
        let radius = if radius.is_finite() { radius.clamp(0.0, size.max(1.0)) } else { 0.0 };
        let scale_key = (scale_x.clamp(1.0/1024.0,1.0)*1024.0).floor() as u32;
        let radius_key = (radius * 16.0).round() as u32;
        if radius_key > 0 {
            self.draw_text_layer(frame, text, x, y, size, outline, radius_key, scale_key);
        }
        self.draw_text_layer(frame, text, x, y, size, fill, 0, scale_key);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_layer(
        &mut self,
        frame: &mut Frame,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: u32,
        radius_sixteenths: u32,
        scale_key: u32,
    ) {
        let color_alpha = ((color >> 24) & 0xFF) as f32 / 255.0 * frame.draw_opacity();
        if color_alpha == 0.0 {
            return;
        }
        let mut pen_x = x;
        let size = Self::size_key(size) as f32;
        let ascent = self
            .font
            .horizontal_line_metrics(size)
            .map_or(size, |metrics| metrics.ascent);
        let red = (color >> 16) & 0xFF;
        let green = (color >> 8) & 0xFF;
        let blue = color & 0xFF;
        let opaque_color = 0xFF00_0000 | red << 16 | green << 8 | blue;
        let origin_x = frame.origin_x.round() as i32;
        let origin_y = frame.origin_y.round() as i32;
        let frame_width = frame.width as i64;
        let frame_height = frame.height as i64;

        for ch in text.chars() {
            let glyph = self.ensure_glyph_layer(ch, size, radius_sixteenths, scale_key);
            // fontdue's ymin is measured upward from the common baseline;
            // coverage rows start at the glyph's top. All characters on a
            // line must share that baseline, including dots and long vowels.
            let baseline_y = y + ascent - glyph.ymin as f32 - glyph.height as f32;
            let glyph_x = pen_x + glyph.xmin as f32;
            let integer_origin = (glyph_x >= 0.0 && baseline_y >= 0.0).then(|| {
                (
                    glyph_x.round() as i64 - origin_x as i64,
                    baseline_y.round() as i64 - origin_y as i64,
                )
            });
            for pixel in &glyph.visible_pixels {
                let alpha = pixel.coverage as f32 / 255.0 * color_alpha;
                if alpha == 0.0 {
                    continue;
                }
                // For visible positive glyph origins, integer columns/rows can be
                // added after rounding. Keep the old per-pixel path for negative
                // clips, where half-pixel rounding is not translation-invariant.
                let (px, py) = integer_origin.map_or_else(
                    || {
                        (
                            (glyph_x + pixel.col as f32).round() as i32 as i64 - origin_x as i64,
                            (baseline_y + pixel.row as f32).round() as i32 as i64 - origin_y as i64,
                        )
                    },
                    |(x, y)| (x + pixel.col as i64, y + pixel.row as i64),
                );
                if px < 0 || py < 0 || px >= frame_width || py >= frame_height {
                    continue;
                }
                let index = py as usize * frame.width + px as usize;
                frame.pixels[index] = if alpha == 1.0 {
                    opaque_color
                } else {
                    crate::blend_colors(frame.pixels[index], red, green, blue, alpha)
                };
            }
            pen_x += glyph.advance_width;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_title_fitting_preserves_height_and_baseline() {
        let glyph = CachedGlyph {
            xmin: -2,
            ymin: 3,
            height: 4,
            advance_width: 8.0,
            visible_pixels: (0..4)
                .flat_map(|row| {
                    (0..6).map(move |col| VisibleGlyphPixel {
                        row,
                        col,
                        coverage: 255,
                    })
                })
                .collect(),
        };
        let fitted = fit_glyph_width(glyph, 0.5);
        assert_eq!((fitted.height, fitted.ymin), (4, 3));
        assert_eq!(fitted.xmin, -1);
        assert_eq!(fitted.advance_width, 4.0);
        assert_eq!(fitted.visible_pixels.len(), 12);
        assert!(fitted
            .visible_pixels
            .iter()
            .all(|pixel| pixel.coverage == 255 && pixel.col < 3));
    }

    #[test]
    fn fitted_japanese_title_keeps_the_same_visible_height() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/akira-nijiiro/Graphics/ipag.ttf");
        let mut font = GlyphFont::from_file(&path).expect("original Akira font");
        let text = "長い曲名".repeat(12);
        let render = |font: &mut GlyphFont, maximum| {
            let mut pixels = vec![0; 2048 * 96];
            font.draw_outlined_text_fitted(
                &mut Frame::new(&mut pixels, 2048, 96),
                &text,
                1024.0,
                20.0,
                28.0,
                maximum,
                0xFFFFFFFF,
                0xFF000000,
                3.0,
            );
            let visible: Vec<_> = pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| **p != 0)
                .map(|(i, _)| (i % 2048, i / 2048))
                .collect();
            let xs = visible.iter().map(|&(x, _)| x);
            let ys = visible.iter().map(|&(_, y)| y);
            (
                xs.clone().min().unwrap(),
                xs.max().unwrap(),
                ys.clone().min().unwrap(),
                ys.max().unwrap(),
            )
        };
        let full = render(&mut font, 2048.0);
        let fitted = render(&mut font, 200.0);
        assert_eq!(
            (fitted.2, fitted.3),
            (full.2, full.3),
            "height and baseline must stay fixed"
        );
        assert!(
            fitted.1 - fitted.0 < 202,
            "fitted texture must stay within its horizontal limit"
        );
        assert!(full.1 - full.0 > 1000);
    }

    #[test]
    fn round_outline_is_continuous_and_preserves_the_glyph_baseline() {
        let glyph = round_outline(
            CachedGlyph {
                xmin: 2,
                ymin: 3,
                height: 1,
                advance_width: 8.0,
                visible_pixels: vec![VisibleGlyphPixel {
                    row: 0,
                    col: 0,
                    coverage: 255,
                }],
            },
            3.0,
        );
        let alpha = |x, y| {
            glyph
                .visible_pixels
                .iter()
                .find(|pixel| pixel.col == x && pixel.row == y)
                .map_or(0, |pixel| pixel.coverage)
        };
        assert_eq!(
            alpha(5, 4),
            255,
            "the area between axial and diagonal copies must be filled"
        );
        assert_eq!(alpha(6, 6), 0, "round strokes must not grow square corners");
        assert_eq!(glyph.xmin, -1);
        assert_eq!(
            glyph.ymin + glyph.height as i32,
            7,
            "outline top moves up by its padding"
        );
        assert_eq!(
            glyph.advance_width, 8.0,
            "outlining must not change text layout"
        );
    }

    #[test]
    fn file_fonts_share_immutable_parse_but_keep_glyph_caches_independent() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Regular.ttf");
        let fonts: Vec<_> = (0..3)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || GlyphFont::from_file(&path).unwrap())
            })
            .map(|thread| thread.join().unwrap())
            .collect();
        assert!(Arc::ptr_eq(&fonts[0].font, &fonts[1].font));
        assert!(Arc::ptr_eq(&fonts[1].font, &fonts[2].font));
        let mut first = GlyphFont::with_shared(fonts[0].font.clone());
        let mut pixels = [0; 256];
        first.draw_text(
            &mut Frame::new(&mut pixels, 16, 16),
            "A",
            0.0,
            0.0,
            12.0,
            0xFFFFFFFF,
        );
        assert!(!first.cache.is_empty());
        assert!(fonts[0].cache.is_empty());
    }

    #[test]
    fn file_font_cache_invalidates_on_managed_revision_or_replaced_content() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("tja-font-cache-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("font.ttf");
        let marker = root.join(".tja-pocket-assets.sha256");
        std::fs::write(
            &path,
            include_bytes!(
                "../../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Regular.ttf"
            ),
        )
        .unwrap();
        std::fs::write(&marker, "a".repeat(64)).unwrap();
        let first = GlyphFont::from_file(&path).unwrap();
        let same = GlyphFont::from_file(&path).unwrap();
        assert!(Arc::ptr_eq(&first.font, &same.font));
        let metadata = std::fs::metadata(&path).unwrap();
        std::fs::write(&marker, "b".repeat(64)).unwrap();
        let updated_revision = GlyphFont::from_file(&path).unwrap();
        assert_eq!(
            metadata.modified().unwrap(),
            std::fs::metadata(&path).unwrap().modified().unwrap()
        );
        assert!(!Arc::ptr_eq(&first.font, &updated_revision.font));
        std::fs::write(
            &path,
            include_bytes!(
                "../../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Medium.ttf"
            ),
        )
        .unwrap();
        let updated_file = GlyphFont::from_file(&path).unwrap();
        assert!(!Arc::ptr_eq(&updated_revision.font, &updated_file.font));
        // Only this test's two files are removed; unexpected files survive.
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(marker).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn draws_ascii_titles() {
        let mut px = vec![0u32; 200 * 20];
        {
            let mut frame = Frame::new(&mut px, 200, 20);
            draw_text(&mut frame, "TJA 2", 2.0, 2.0, 2.0, 0xFFFFFFFF);
        }
        let lit = px.iter().filter(|&&p| p == 0xFFFFFFFF).count();
        assert!(lit > 20, "glyph pixels lit: {lit}");
    }

    #[test]
    fn fully_transparent_text_skips_glyph_work_without_changing_pixels() {
        let mut font = GlyphFont::from_bytes(include_bytes!(
            "../../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Regular.ttf"
        ))
        .unwrap();
        let original = vec![0xFF12_3456; 64 * 24];
        let mut pixels = original.clone();
        {
            let mut frame = Frame::new(&mut pixels, 64, 24);
            frame.with_opacity(0.0, |frame| {
                font.draw_text_centered(frame, "太鼓の達人", 32.0, 2.0, 16.0, 0xFFFF_FFFF);
            });
            font.draw_text_centered(&mut frame, "太鼓の達人", 32.0, 2.0, 16.0, 0x00FF_FFFF);
        }
        assert_eq!(pixels, original);
        assert!(font.cache.is_empty());
    }

    #[test]
    fn positive_glyph_origins_can_be_rounded_once_without_changing_pixel_positions() {
        for whole in 0..64 {
            for fraction in [0.0, 0.125, 0.49, 0.5, 0.51, 0.875] {
                let origin = whole as f32 + fraction;
                for offset in 0..32 {
                    assert_eq!(
                        (origin + offset as f32).round() as i32,
                        origin.round() as i32 + offset,
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_chars_are_skipped_without_panic() {
        let mut px = vec![0u32; 100 * 20];
        let mut frame = Frame::new(&mut px, 100, 20);
        draw_text(&mut frame, "日A本B", 1.0, 1.0, 2.0, 0xFFFFFFFF);
    }

    #[test]
    fn bundled_font_draws_japanese_text() {
        let font = GlyphFont::from_bytes(include_bytes!(
            "../../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Regular.ttf"
        ))
        .unwrap();
        let mut px = vec![0u32; 500 * 100];
        let mut frame = Frame::new(&mut px, 500, 100);
        let mut font = font;
        font.draw_text_centered(
            &mut frame,
            "まださいたま2000",
            250.0,
            10.0,
            32.0,
            0xFFFFFFFF,
        );
        assert!(px.iter().any(|&pixel| pixel != 0));
    }

    #[test]
    fn play_options_text_keeps_long_vowels_and_decimal_points_inside_the_line() {
        let mut font = GlyphFont::from_bytes(include_bytes!(
            "../../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Regular.ttf"
        ))
        .unwrap();
        let size = 17.0;
        let ascent = font.font.horizontal_line_metrics(size).unwrap().ascent;
        for ch in ['ー', '.', 'オ', 'ゲ', '0'] {
            let (metrics, coverage) = font.font.rasterize(ch, size);
            let height = font.line_height(size).ceil() as usize + 6;
            let mut pixels = vec![0; 64 * height];
            font.draw_text(
                &mut Frame::new(&mut pixels, 64, height),
                &ch.to_string(),
                3.0,
                3.0,
                size,
                0xFFFFFFFF,
            );
            assert_eq!(
                pixels.iter().filter(|&&p| p != 0).count(),
                coverage.iter().filter(|&&p| p != 0).count(),
                "clipped {ch}"
            );
            let row = pixels.iter().position(|&p| p != 0).unwrap() / 64;
            let first_coverage_row = coverage.iter().position(|&p| p != 0).unwrap() / metrics.width;
            assert_eq!(
                row,
                (3.0 + ascent - metrics.ymin as f32 - metrics.height as f32
                    + first_coverage_row as f32)
                    .round() as usize,
                "baseline {ch}"
            );
        }
    }
}
