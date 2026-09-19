//! Texture decoding (PNG → RGBA8 in a u32 ARGB buffer) for skin sprites.

use tja_render::Texture;

#[derive(Debug)]
pub struct LoadError(pub String);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "texture: {}", self.0)
    }
}

impl std::error::Error for LoadError {}

pub fn from_file(path: &std::path::Path) -> Result<Texture, LoadError> {
    let bytes = std::fs::read(path)
        .map_err(|e| LoadError(format!("{}: {e}", path.display())))?;
    decode_png(&bytes)
}

pub fn decode_png(bytes: &[u8]) -> Result<Texture, LoadError> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        // Expand palettes/tRNS and strip 16-bit so the row format is one of a
        // small set we convert below.
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|e| LoadError(format!("png info: {e}")))?;
        let (color, depth) = reader.output_color_type();
        if depth != png::BitDepth::Eight {
            return Err(LoadError("unsupported bit depth".into()));
        }
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader
            .next_frame(&mut buf)
            .map_err(|e| LoadError(format!("png frame: {e}")))?;
        let (w, h) = (info.width as usize, info.height as usize);
        let mut pixels = Vec::with_capacity(w * h);
        let pack = |a: u8, r: u8, g: u8, b: u8| -> u32 {
            ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
        };
        match color {
            png::ColorType::Rgba => {
                for c in buf.chunks_exact(4) {
                    pixels.push(pack(c[3], c[0], c[1], c[2]));
                }
            }
            png::ColorType::Rgb => {
                for c in buf.chunks_exact(3) {
                    pixels.push(pack(255, c[0], c[1], c[2]));
                }
            }
            png::ColorType::Grayscale => {
                for g in &buf {
                    pixels.push(pack(255, *g, *g, *g));
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for c in buf.chunks_exact(2) {
                    pixels.push(pack(c[1], c[0], c[0], c[0]));
                }
            }
            _ => return Err(LoadError("unsupported color type after expand".into())),
        }
        Ok(Texture { width: w, height: h, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal 2x2 RGBA PNG (zlib-stored) built by hand is complex; the PNG
    /// roundtrip is exercised via real skin assets on device. Here we only
    /// verify garbage rejection.
    #[test]
    fn garbage_reports_error() {
        assert!(decode_png(b"notapng").is_err());
        assert!(decode_png(&[]).is_err());
    }
}
