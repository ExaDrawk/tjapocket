//! Text rasterization used by the CPU scene renderer.
//!
//! The bitmap font remains as a dependency-free fallback for diagnostics, but
//! song-select text uses the same bundled M PLUS Rounded font as OpenTaiko
//! whenever the skin provides it. Glyphs are cached by character and pixel
//! size so the render loop does not rasterize Japanese text every frame.

use std::collections::HashMap;
use std::path::Path;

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
    width: usize,
    height: usize,
    advance_width: f32,
    coverage: Vec<u8>,
}

/// A TrueType font with a small raster cache for scene text.
pub struct GlyphFont {
    font: Font,
    cache: HashMap<(char, u32), CachedGlyph>,
}

impl GlyphFont {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let font = Font::from_bytes(bytes, FontSettings::default())
            .map_err(|error| format!("font parse failed: {error}"))?;
        Ok(Self {
            font,
            cache: HashMap::new(),
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::from_bytes(&bytes)
    }

    fn size_key(size: f32) -> u32 {
        size.clamp(1.0, 4096.0).round() as u32
    }

    fn ensure_glyph(&mut self, ch: char, size: f32) -> (char, u32) {
        let key = (ch, Self::size_key(size));
        if !self.cache.contains_key(&key) {
            let (metrics, coverage) = self.font.rasterize(ch, key.1 as f32);
            self.cache.insert(
                key,
                CachedGlyph {
                    xmin: metrics.xmin,
                    ymin: metrics.ymin,
                    width: metrics.width,
                    height: metrics.height,
                    advance_width: metrics.advance_width,
                    coverage,
                },
            );
        }
        key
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
        let mut pen_x = x;
        let size = Self::size_key(size) as f32;
        let red = (color >> 16) & 0xFF;
        let green = (color >> 8) & 0xFF;
        let blue = color & 0xFF;
        let color_alpha = ((color >> 24) & 0xFF) as f32 / 255.0;

        for ch in text.chars() {
            let key = self.ensure_glyph(ch, size);
            let glyph = self.cache.get(&key).expect("cached glyph");
            let baseline_y = y - glyph.ymin as f32;
            for row in 0..glyph.height {
                for col in 0..glyph.width {
                    let coverage = glyph.coverage[row * glyph.width + col] as f32 / 255.0;
                    let alpha = coverage * color_alpha;
                    if alpha == 0.0 {
                        continue;
                    }
                    let px = (pen_x + glyph.xmin as f32 + col as f32).round() as i32
                        - frame.origin_x.round() as i32;
                    let py =
                        (baseline_y + row as f32).round() as i32 - frame.origin_y.round() as i32;
                    if px < 0 || py < 0 || px >= frame.width as i32 || py >= frame.height as i32 {
                        continue;
                    }
                    let index = py as usize * frame.width + px as usize;
                    frame.pixels[index] =
                        crate::blend_colors(frame.pixels[index], red, green, blue, alpha);
                }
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
        let width = self.measure_text(text, size);
        self.draw_text(frame, text, center_x - width / 2.0, top_y, size, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn unknown_chars_are_skipped_without_panic() {
        let mut px = vec![0u32; 100 * 20];
        let mut frame = Frame::new(&mut px, 100, 20);
        draw_text(&mut frame, "日A本B", 1.0, 1.0, 2.0, 0xFFFFFFFF);
    }

    #[test]
    fn bundled_font_draws_japanese_text() {
        let font = GlyphFont::from_bytes(include_bytes!(
            "../../../app/src/main/assets/fonts/MPLUSRounded1c-Regular.ttf"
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
}
