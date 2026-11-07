//! Texture decoding (PNG → RGBA8 in a u32 ARGB buffer) for skin sprites.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::sync::RwLock;

use tja_render::{Texture, TextureStorage};

#[derive(Hash, PartialEq, Eq)]
struct TextureFileKey {
    path: PathBuf,
    size: u64,
    modified: Option<std::time::SystemTime>,
}

static FILE_TEXTURES: OnceLock<Mutex<HashMap<TextureFileKey, Weak<TextureStorage>>>> = OnceLock::new();
static ASSET_LOCALE: OnceLock<RwLock<String>> = OnceLock::new();

pub fn set_asset_locale(locale: &str) {
    let language=locale.split(['-','_']).next().unwrap_or("ja").to_ascii_lowercase();
    if !language.is_empty() && language.chars().all(|c|c.is_ascii_alphabetic()) {
        *ASSET_LOCALE.get_or_init(||RwLock::new("ja".into())).write().unwrap_or_else(|e|e.into_inner())=language;
    }
}

pub fn asset_locale() -> String {
    ASSET_LOCALE.get_or_init(||RwLock::new("ja".into())).read().unwrap_or_else(|e|e.into_inner()).clone()
}

pub fn localized_text(source: &str) -> String {
    static UI: OnceLock<serde_json::Value> = OnceLock::new();
    let language = asset_locale();
    if language == "ja" { return source.into(); }
    let data = UI.get_or_init(|| serde_json::from_str(include_str!("../../../app/src/main/res/raw/ui_translations.json"))
        .expect("bundled UI translations must be valid JSON"));
    data.get(source).and_then(|entry| entry.get(&language)).and_then(|text| text.as_str())
        .unwrap_or(source).to_owned()
}

/// HLocalizedPath.GetAvailableLocalizedPath, shared by pixels and Android uploads.
pub fn localized_path(path: &Path) -> PathBuf {
    let language=ASSET_LOCALE.get_or_init(||RwLock::new("ja".into())).read().unwrap_or_else(|e|e.into_inner());
    let (Some(stem),Some(ext))=(path.file_stem(),path.extension()) else {return path.into()};
    let candidate=path.with_file_name(format!("{}_{}.{}",stem.to_string_lossy(),language,ext.to_string_lossy()));
    if candidate.is_file() {candidate} else {path.into()}
}

/// CTexture's integer-byte opacity, normalized for the CPU/GPU draw APIs.
pub(crate) fn normalize_opacity(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    (value.trunc() / 255.0).clamp(0.0, 1.0)
}

#[derive(Debug)]
pub struct LoadError(pub String);

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "texture: {}", self.0)
    }
}

impl std::error::Error for LoadError {}

/// Read PNG geometry without allocating or decompressing its pixel buffer.
pub(crate) fn dimensions(path: &Path) -> Result<(usize, usize), LoadError> {
    let resolved=localized_path(path); let path=resolved.as_path();
    let file = std::fs::File::open(path)
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    let reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    Ok((reader.info().width as usize, reader.info().height as usize))
}

pub fn from_file(path: &Path) -> Result<Texture, LoadError> {
    let resolved=localized_path(path); let path=resolved.as_path();
    let file = std::fs::File::open(path)
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    let metadata = file.metadata()
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    let key = TextureFileKey {
        path: std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        size: metadata.len(),
        modified: metadata.modified().ok(),
    };
    let cache = FILE_TEXTURES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(storage) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
        .and_then(Weak::upgrade)
    {
        return Ok(Texture::from_shared_storage(storage));
    }

    // Stream compressed bytes instead of retaining another full file buffer
    // alongside the decoded RGBA and ARGB pixels during skin loading.
    let texture = decode_png_reader(std::io::BufReader::new(file))?;
    let storage = texture.shared_storage();
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = cache.get(&key).and_then(Weak::upgrade) {
        return Ok(Texture::from_shared_storage(existing));
    }
    cache.insert(key, Arc::downgrade(&storage));
    if cache.len() > 512 {
        cache.retain(|_, texture| texture.strong_count() > 0);
    }
    Ok(texture)
}

pub fn decode_png(bytes: &[u8]) -> Result<Texture, LoadError> {
    decode_png_reader(std::io::Cursor::new(bytes))
}

fn decode_png_reader(source: impl std::io::Read) -> Result<Texture, LoadError> {
    let mut decoder = png::Decoder::new(source);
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
    Ok(Texture::from_argb(w, h, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Minimal 2x2 RGBA PNG (zlib-stored) built by hand is complex; the PNG
    /// roundtrip is exercised via real skin assets on device. Here we only
    /// verify garbage rejection.
    #[test]
    fn garbage_reports_error() {
        assert!(decode_png(b"notapng").is_err());
        assert!(decode_png(&[]).is_err());
    }

    #[test]
    fn replaced_file_does_not_reuse_stale_texture() {
        let path = std::env::temp_dir().join(format!("tjapocket-texture-replaced-{}-{}.png",
            std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let write_png = |width, rgba: &[u8]| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, width, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(rgba).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            bytes
        };
        write_png(1, &[255, 0, 0, 255]);
        let old = from_file(&path).unwrap();
        let bytes = write_png(2, &[0, 255, 0, 255, 0, 0, 255, 128]);
        let updated = from_file(&path).unwrap();
        assert_eq!(updated.width, 2);
        assert_eq!(updated.pixels, decode_png(&bytes).unwrap().pixels);
        assert!(!Arc::ptr_eq(&old.shared_storage(), &updated.shared_storage()));
        assert_eq!(old.pixels[0], 0xFFFF0000);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn repeated_file_loads_share_immutable_texture_storage() {
        let path = std::env::temp_dir().join(format!(
            "tjapocket-texture-cache-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let mut encoded = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut encoded, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[255, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 255, 128])
                .unwrap();
        }
        std::fs::write(&path, encoded).unwrap();

        let first = from_file(&path).unwrap();
        let second = from_file(&path).unwrap();
        assert!(Arc::ptr_eq(
            &first.shared_storage(),
            &second.shared_storage()
        ));
        assert_eq!(first.pixels, second.pixels);

        drop((first, second));
        std::fs::remove_file(path).unwrap();
    }
}
