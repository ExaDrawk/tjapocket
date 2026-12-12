//! Texture decoding (PNG → RGBA8 in a u32 ARGB buffer) for skin sprites.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::RwLock;
use std::sync::{Arc, Mutex, OnceLock};

use tja_render::{Texture, TextureStorage};

#[derive(Clone, Hash, PartialEq, Eq)]
struct TextureFileKey {
    path: PathBuf,
    size: u64,
    modified: Option<std::time::SystemTime>,
}

/// A decoded skin image retained by the process-wide file cache. Unlike the
/// old weak-only cache, a texture survives its skin so the next play of the
/// same skin does not decode every file again (C# keeps its loaded textures
/// for the life of the process, TextureLoader.cs).
struct CachedTexture {
    storage: Arc<TextureStorage>,
    bytes: usize,
    last_used: u64,
}

struct TextureFileCache {
    entries: HashMap<TextureFileKey, CachedTexture>,
    bytes: usize,
    tick: u64,
    budget: usize,
}

/// Initial decoded pixel budget until Android reports the device's free memory
/// (`set_file_cache_budget`, called from the JNI bridge). It is not a policy of its own:
/// the Android side computes one budget from `ActivityManager.MemoryInfo` and gives it to
/// both this cache and the Kotlin bitmap cache.
const DEFAULT_TEXTURE_CACHE_BUDGET: usize = 192 * 1024 * 1024;

static FILE_TEXTURES: OnceLock<Mutex<TextureFileCache>> = OnceLock::new();
static CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static CACHE_MISSES: AtomicU64 = AtomicU64::new(0);
static CACHE_EVICTIONS: AtomicU64 = AtomicU64::new(0);
static CACHE_BUDGET: AtomicUsize = AtomicUsize::new(DEFAULT_TEXTURE_CACHE_BUDGET);
static ASSET_LOCALE: OnceLock<RwLock<String>> = OnceLock::new();

/// Sets the decoded pixel budget from the device's free memory. Shared with the Kotlin
/// bitmap cache through the Android policy, so both caches hold whole skins under the
/// same number. Clears "too big" verdicts: a skin rejected under a smaller budget may fit now.
pub fn set_file_cache_budget(bytes: usize) {
    let budget = bytes.max(1);
    CACHE_BUDGET.store(budget, Ordering::Relaxed);
    if let Some(cache) = FILE_TEXTURES.get() {
        let mut cache = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.budget = budget;
        trim_to_budget(&mut cache);
    }
}

pub fn file_cache_budget() -> usize {
    CACHE_BUDGET.load(Ordering::Relaxed)
}

/// Drops the least recently used files until the cache fits its budget.
///
/// Eviction is per file, not per skin: a skin slightly larger than the budget
/// keeps all but its oldest files instead of being dropped whole, and the
/// retained bytes never exceed the budget no matter how large a skin is.
fn trim_to_budget(cache: &mut TextureFileCache) {
    if cache.bytes <= cache.budget {
        return;
    }
    let mut order: Vec<(u64, TextureFileKey)> = cache
        .entries
        .iter()
        .map(|(key, entry)| (entry.last_used, key.clone()))
        .collect();
    order.sort_by_key(|(last_used, _)| *last_used);
    let mut removed = 0u64;
    for (_, key) in order {
        if cache.bytes <= cache.budget {
            break;
        }
        if let Some(entry) = cache.entries.remove(&key) {
            cache.bytes -= entry.bytes;
            removed += 1;
        }
    }
    CACHE_EVICTIONS.fetch_add(removed, Ordering::Relaxed);
}

pub fn set_asset_locale(locale: &str) {
    let language = locale
        .split(['-', '_'])
        .next()
        .unwrap_or("ja")
        .to_ascii_lowercase();
    if !language.is_empty() && language.chars().all(|c| c.is_ascii_alphabetic()) {
        *ASSET_LOCALE
            .get_or_init(|| RwLock::new("ja".into()))
            .write()
            .unwrap_or_else(|e| e.into_inner()) = language;
    }
}

pub fn asset_locale() -> String {
    ASSET_LOCALE
        .get_or_init(|| RwLock::new("ja".into()))
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn localized_text(source: &str) -> String {
    static UI: OnceLock<serde_json::Value> = OnceLock::new();
    let language = asset_locale();
    if language == "ja" {
        return source.into();
    }
    let data = UI.get_or_init(|| {
        serde_json::from_str(include_str!("../ui_translations.json"))
            .expect("bundled UI translations must be valid JSON")
    });
    data.get(source)
        .and_then(|entry| entry.get(&language))
        .and_then(|text| text.as_str())
        .unwrap_or(source)
        .to_owned()
}

/// Current OpenTaiko locale files allow standalone // comments.
pub(crate) fn skin_json(path: &Path) -> Option<serde_json::Value> {
    let source = std::fs::read_to_string(path).ok()?;
    let source = source.trim_start_matches('\u{feff}');
    serde_json::from_str(source).ok().or_else(|| {
        let json = source
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        serde_json::from_str(&json).ok()
    })
}

/// `CSkinLocaleManager.GetString` (src/Common/CSkinLocaleManager.cs:31-48): the current game
/// language first, then the skin's `DefaultLocale` (`SkinConfig.ini`, `en` when absent), else the
/// caller's literal. A language is the merge of `<skin>/Locales/<id>.json` (single-file skins) and
/// every `<skin>/Locales/<id>/*.json` in name order, so any module's key is found and the last file
/// wins a duplicate (`LoadOrGet`, :57-95).
///
/// `module` is kept for the call sites that name their own file; like the PC, the whole locale is
/// searched.
pub(crate) fn skin_strings(dir: &Path, module: &str) -> [Option<serde_json::Value>; 2] {
    let _ = module;
    let current = asset_locale();
    let default = crate::SkinConfig::load(dir)
        .ok()
        .and_then(|config| config.get("DefaultLocale").map(str::to_owned))
        .map(|locale| {
            locale
                .trim()
                .split(['-', '_'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
        })
        .filter(|locale| !locale.is_empty() && locale.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or_else(|| "en".to_owned());
    [current, default].map(|locale| locale_entries(dir, &locale))
}

fn locale_entries(dir: &Path, locale: &str) -> Option<serde_json::Value> {
    let root = dir.join("Locales");
    let mut files = Vec::new();
    let single = root.join(format!("{locale}.json"));
    if single.is_file() {
        files.push(single);
    }
    if let Ok(entries) = std::fs::read_dir(root.join(locale)) {
        let mut names: Vec<std::path::PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
            .collect();
        names.sort_by_key(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
        });
        files.extend(names);
    }
    if files.is_empty() {
        return None;
    }
    let mut entries = serde_json::Map::new();
    for path in files {
        let Some(data) = skin_json(&path) else {
            continue;
        };
        let Some(map) = data.get("Entries").and_then(serde_json::Value::as_object) else {
            continue;
        };
        for (key, value) in map {
            entries.insert(key.clone(), value.clone());
        }
    }
    (!entries.is_empty()).then(|| serde_json::json!({ "Entries": entries }))
}

pub(crate) fn skin_string<'a>(
    strings: &'a [Option<serde_json::Value>; 2],
    key: &str,
    fallback: &'a str,
) -> &'a str {
    // The skin's `tr()` rejects the "[LOCALE NOT FOUND: key]" sentinel and empty strings, so the
    // code literal shows instead — exactly what a missing key does on the PC.
    strings
        .iter()
        .flatten()
        .find_map(|data| {
            let value = data.get("Entries")?.get(key)?.as_str()?;
            (!value.is_empty() && !value.starts_with('[')).then_some(value)
        })
        .unwrap_or(fallback)
}

/// HLocalizedPath.GetAvailableLocalizedPath, shared by pixels and Android uploads.
pub fn localized_path(path: &Path) -> PathBuf {
    let language = ASSET_LOCALE
        .get_or_init(|| RwLock::new("ja".into()))
        .read()
        .unwrap_or_else(|e| e.into_inner());
    let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) else {
        return path.into();
    };
    let candidate = path.with_file_name(format!(
        "{}_{}.{}",
        stem.to_string_lossy(),
        language,
        ext.to_string_lossy()
    ));
    if candidate.is_file() {
        candidate
    } else {
        path.into()
    }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageKind {
    Png,
    Bmp,
    Jpeg,
}

/// Identify a skin image by its content, as `CTexture`'s SkiaSharp codec does: the extension a skin
/// gives a file is not authoritative (Nijiiro names BMP frames `.png`).
fn sniff_image_kind(reader: &mut impl std::io::BufRead) -> Result<ImageKind, LoadError> {
    let head = std::io::BufRead::fill_buf(reader)
        .map_err(|error| LoadError(format!("image read: {error}")))?;
    if head.starts_with(b"BM") {
        Ok(ImageKind::Bmp)
    } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok(ImageKind::Jpeg)
    } else {
        Ok(ImageKind::Png)
    }
}

/// Read image geometry without allocating or decompressing its pixel buffer.
pub(crate) fn dimensions(path: &Path) -> Result<(usize, usize), LoadError> {
    let resolved = localized_path(path);
    let path = resolved.as_path();
    let file = std::fs::File::open(path)
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    let mut reader = std::io::BufReader::new(file);
    match sniff_image_kind(&mut reader)? {
        ImageKind::Png => {
            let reader = png::Decoder::new(reader)
                .read_info()
                .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
            Ok((reader.info().width as usize, reader.info().height as usize))
        }
        ImageKind::Jpeg => {
            let mut decoder = jpeg_decoder::Decoder::new(reader);
            decoder
                .read_info()
                .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
            let info = decoder.info().ok_or_else(|| {
                LoadError(format!("{}: jpeg has no frame header", path.display()))
            })?;
            Ok((info.width as usize, info.height as usize))
        }
        ImageKind::Bmp => {
            let mut header = [0u8; 26];
            std::io::Read::read_exact(&mut reader, &mut header)
                .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
            let width = i32::from_le_bytes([header[18], header[19], header[20], header[21]]);
            let height = i32::from_le_bytes([header[22], header[23], header[24], header[25]]);
            if width <= 0 || height == 0 {
                return Err(LoadError(format!(
                    "{}: unsupported bmp size",
                    path.display()
                )));
            }
            Ok((width as usize, height.unsigned_abs() as usize))
        }
    }
}

pub fn from_file(path: &Path) -> Result<Texture, LoadError> {
    let resolved = localized_path(path);
    let path = resolved.as_path();
    let file = std::fs::File::open(path)
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    let metadata = file
        .metadata()
        .map_err(|error| LoadError(format!("{}: {error}", path.display())))?;
    let key = TextureFileKey {
        path: std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        size: metadata.len(),
        modified: metadata.modified().ok(),
    };
    let cache = FILE_TEXTURES.get_or_init(|| {
        Mutex::new(TextureFileCache {
            entries: HashMap::new(),
            bytes: 0,
            tick: 0,
            budget: file_cache_budget(),
        })
    });
    {
        let mut cache = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.tick += 1;
        let tick = cache.tick;
        if let Some(entry) = cache.entries.get_mut(&key) {
            entry.last_used = tick;
            CACHE_HITS.fetch_add(1, Ordering::Relaxed);
            return Ok(Texture::from_shared_storage(Arc::clone(&entry.storage)));
        }
    }
    CACHE_MISSES.fetch_add(1, Ordering::Relaxed);

    // Stream compressed bytes instead of retaining another full file buffer
    // alongside the decoded RGBA and ARGB pixels during skin loading.
    let texture = decode_skin_image(file)?;
    texture.set_report_origin(tja_render::TextureOrigin::SkinFile);
    let storage = texture.shared_storage();
    let bytes = storage.retained_bytes();
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.tick += 1;
    let tick = cache.tick;
    if let Some(entry) = cache.entries.get_mut(&key) {
        entry.last_used = tick;
        return Ok(Texture::from_shared_storage(Arc::clone(&entry.storage)));
    }
    cache.entries.insert(
        key,
        CachedTexture {
            storage,
            bytes,
            last_used: tick,
        },
    );
    cache.bytes += bytes;
    trim_to_budget(&mut cache);
    Ok(texture)
}

/// `(hits, misses, evictions, retained_bytes, budget)` of the skin file cache.
/// Logged by the Android session create so a load can be split into decode vs
/// reuse without a profiler.
pub fn file_cache_stats() -> (u64, u64, u64, usize, usize) {
    let (bytes, budget) = FILE_TEXTURES
        .get()
        .map(|cache| {
            let cache = cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (cache.bytes, cache.budget)
        })
        .unwrap_or((0, 0));
    (
        CACHE_HITS.load(Ordering::Relaxed),
        CACHE_MISSES.load(Ordering::Relaxed),
        CACHE_EVICTIONS.load(Ordering::Relaxed),
        bytes,
        budget,
    )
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
            for c in buf.as_chunks::<4>().0.iter() {
                pixels.push(pack(c[3], c[0], c[1], c[2]));
            }
        }
        png::ColorType::Rgb => {
            for c in buf.as_chunks::<3>().0.iter() {
                pixels.push(pack(255, c[0], c[1], c[2]));
            }
        }
        png::ColorType::Grayscale => {
            for g in &buf {
                pixels.push(pack(255, *g, *g, *g));
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for c in buf.as_chunks::<2>().0.iter() {
                pixels.push(pack(c[1], c[0], c[0], c[0]));
            }
        }
        _ => return Err(LoadError("unsupported color type after expand".into())),
    }
    Ok(Texture::from_argb(w, h, pixels))
}

/// Decodes a skin image by its content, as CTexture does. Some distributed skins name BMP frames
/// `.png` (Nijiiro `17_DanC/Rainbow`), and the v0.5.3 loader reads them as bitmaps.
fn decode_skin_image(file: std::fs::File) -> Result<Texture, LoadError> {
    let mut reader = std::io::BufReader::new(file);
    match sniff_image_kind(&mut reader)? {
        ImageKind::Png => decode_png_reader(reader),
        ImageKind::Bmp => {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut bytes)
                .map_err(|error| LoadError(format!("bmp read: {error}")))?;
            decode_bmp(&bytes)
        }
        ImageKind::Jpeg => {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut reader, &mut bytes)
                .map_err(|error| LoadError(format!("jpeg read: {error}")))?;
            decode_jpeg(&bytes)
        }
    }
}

/// JPEG (baseline and progressive) through `jpeg-decoder`. SkiaSharp's `SKCodec` reads JPEG for the
/// skins that ship `.jpg` textures (Open-World Memories `tower_gate`); the v0.5.3 loader did too.
/// Alpha is opaque: JPEG has no alpha channel.
pub fn decode_jpeg(bytes: &[u8]) -> Result<Texture, LoadError> {
    let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    let data = decoder
        .decode()
        .map_err(|error| LoadError(format!("jpeg: {error}")))?;
    let info = decoder
        .info()
        .ok_or_else(|| LoadError("jpeg: no frame header".into()))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let mut pixels = Vec::with_capacity(w * h);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            for c in data.as_chunks::<3>().0.iter() {
                pixels.push(
                    0xFF00_0000
                        | (u32::from(c[0]) << 16)
                        | (u32::from(c[1]) << 8)
                        | u32::from(c[2]),
                );
            }
        }
        jpeg_decoder::PixelFormat::L8 => {
            for g in &data {
                pixels.push(
                    0xFF00_0000 | (u32::from(*g) << 16) | (u32::from(*g) << 8) | u32::from(*g),
                );
            }
        }
        other => {
            return Err(LoadError(format!(
                "unsupported jpeg pixel format: {other:?}"
            )))
        }
    }
    Ok(Texture::from_argb(w, h, pixels))
}

/// Uncompressed 24- or 32-bit BMP, the only BMP form the distributed skins use. Alpha is opaque,
/// as a BI_RGB bitmap has none.
pub fn decode_bmp(bytes: &[u8]) -> Result<Texture, LoadError> {
    let truncated = || LoadError("bmp truncated".into());
    let u16_at = |at: usize| -> Result<u16, LoadError> {
        let b = bytes.get(at..at + 2).ok_or_else(truncated)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| -> Result<u32, LoadError> {
        let b = bytes.get(at..at + 4).ok_or_else(truncated)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.get(0..2) != Some(b"BM".as_slice()) {
        return Err(LoadError("bmp signature".into()));
    }
    let data_offset = u32_at(10)? as usize;
    if u32_at(14)? < 40 {
        return Err(LoadError("unsupported bmp header".into()));
    }
    let width = u32_at(18)? as i32;
    let height = u32_at(22)? as i32;
    let bpp = u16_at(28)? as usize;
    let compression = u32_at(30)?;
    if width <= 0 || height == 0 || !matches!(bpp, 24 | 32) || compression != 0 {
        return Err(LoadError("unsupported bmp format".into()));
    }
    let (w, h) = (width as usize, height.unsigned_abs() as usize);
    let bytes_per_pixel = bpp / 8;
    let stride = (w * bytes_per_pixel).div_ceil(4) * 4;
    let mut pixels = Vec::with_capacity(w * h);
    for row in 0..h {
        // A negative height stores rows top-down; otherwise the last row comes first.
        let source_row = if height < 0 { row } else { h - 1 - row };
        let start = data_offset + source_row * stride;
        let line = bytes
            .get(start..start + w * bytes_per_pixel)
            .ok_or_else(|| LoadError("bmp pixel data truncated".into()))?;
        for px in line.chunks_exact(bytes_per_pixel) {
            pixels.push(
                0xFF00_0000 | (u32::from(px[2]) << 16) | (u32::from(px[1]) << 8) | u32::from(px[0]),
            );
        }
    }
    Ok(Texture::from_argb(w, h, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn bmp_frames_decode_by_content_with_row_padding() {
        // 2x1 24-bit BMP: blue then red; each row is padded to 4 bytes (bytes 54..62).
        let mut bmp = Vec::new();
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&62u32.to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&2i32.to_le_bytes());
        bmp.extend_from_slice(&1i32.to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]);
        bmp.extend_from_slice(&[255, 0, 0, 0, 0, 255, 0, 0]);
        let texture = decode_bmp(&bmp).unwrap();
        assert_eq!((texture.width, texture.height), (2, 1));
        assert_eq!(texture.pixels, vec![0xFF00_00FF, 0xFFFF_0000]);
        assert!(decode_bmp(&bmp[..40]).is_err());
    }

    #[test]
    fn jpeg_frames_decode_by_content() {
        // A 2x2 JPEG saved as `.png`: the extension is ignored, as CTexture does.
        let path = std::env::temp_dir().join(format!(
            "tjapocket-texture-jpeg-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, include_bytes!("../tests/fixtures/tiny.jpg")).unwrap();
        let texture = from_file(&path).unwrap();
        assert_eq!((texture.width, texture.height), (2, 2));
        assert!(texture.pixels.iter().all(|pixel| pixel >> 24 == 0xFF));
        assert_eq!(dimensions(&path).unwrap(), (2, 2));
        assert!(decode_jpeg(b"notajpeg").is_err());
        std::fs::remove_file(path).unwrap();
    }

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
        let path = std::env::temp_dir().join(format!(
            "tjapocket-texture-replaced-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let write_png = |width, rgba: &[u8]| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, width, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(rgba)
                .unwrap();
            std::fs::write(&path, &bytes).unwrap();
            bytes
        };
        write_png(1, &[255, 0, 0, 255]);
        let old = from_file(&path).unwrap();
        let bytes = write_png(2, &[0, 255, 0, 255, 0, 0, 255, 128]);
        let updated = from_file(&path).unwrap();
        assert_eq!(updated.width, 2);
        assert_eq!(updated.pixels, decode_png(&bytes).unwrap().pixels);
        assert!(!Arc::ptr_eq(
            &old.shared_storage(),
            &updated.shared_storage()
        ));
        assert_eq!(old.pixels[0], 0xFFFF0000);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn skin_locale_chain_matches_the_pc_manager() {
        // CSkinLocaleManager.cs: current language → DefaultLocale → "[LOCALE NOT FOUND: key]".
        let root = std::env::temp_dir().join(format!(
            "tjapocket-skin-locale-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let locales = root.join("Locales");
        std::fs::create_dir_all(locales.join("ja")).unwrap();
        std::fs::create_dir_all(locales.join("en")).unwrap();
        std::fs::write(root.join("SkinConfig.ini"), "DefaultLocale=en\n").unwrap();
        // Keys live in different files of one language; the whole folder is searched, and a
        // single-file locale (<id>.json) is read too.
        std::fs::write(locales.join("ja.json"), r#"{"Entries":{"SINGLE":"単体"}}"#).unwrap();
        std::fs::write(
            locales.join("ja/a.json"),
            r#"{"Entries":{"JA_KEY":"日本語","DUP":"先"}}"#,
        )
        .unwrap();
        std::fs::write(
            locales.join("ja/b.json"),
            r#"{"Entries":{"DUP":"後","SENTINEL":"[LOCALE NOT FOUND: SENTINEL]"}}"#,
        )
        .unwrap();
        std::fs::write(
            locales.join("en/b.json"),
            r#"{"Entries":{"EN_ONLY":"English"}}"#,
        )
        .unwrap();
        let previous = asset_locale();
        set_asset_locale("ja");
        let strings = skin_strings(&root, "a.json");
        assert_eq!(skin_string(&strings, "JA_KEY", "fallback"), "日本語");
        assert_eq!(skin_string(&strings, "SINGLE", "fallback"), "単体");
        assert_eq!(
            skin_string(&strings, "DUP", "fallback"),
            "後",
            "the last file in name order wins"
        );
        assert_eq!(
            skin_string(&strings, "EN_ONLY", "fallback"),
            "English",
            "DefaultLocale is the second hop"
        );
        assert_eq!(skin_string(&strings, "MISSING", "fallback"), "fallback");
        assert_eq!(
            skin_string(&strings, "SENTINEL", "fallback"),
            "fallback",
            "the sentinel is rejected"
        );
        set_asset_locale(&previous);
        std::fs::remove_dir_all(root).unwrap();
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

    #[test]
    fn the_cache_never_keeps_more_than_its_budget() {
        // A local cache, not the process-wide one, so parallel tests cannot interfere.
        // Opaque 2x2 textures: 4 pixels = 16 retained bytes each, no span index.
        let mut cache = TextureFileCache {
            entries: HashMap::new(),
            bytes: 0,
            tick: 0,
            budget: 40,
        };
        for index in 0..4u32 {
            let texture = Texture::from_argb(2, 2, vec![0xFF00_0000 | index; 4]);
            let storage = texture.shared_storage();
            let bytes = storage.retained_bytes();
            let key = TextureFileKey {
                path: PathBuf::from(format!("file-{index}.png")),
                size: 1,
                modified: None,
            };
            cache.tick += 1;
            cache.entries.insert(
                key,
                CachedTexture {
                    storage,
                    bytes,
                    last_used: cache.tick,
                },
            );
            cache.bytes += bytes;
            // Every insertion may overflow: the bound holds after each trim.
            trim_to_budget(&mut cache);
            assert!(
                cache.bytes <= cache.budget,
                "bytes {} over budget",
                cache.bytes
            );
        }
        // The most recently used file survives; the oldest was evicted first.
        assert!(cache.entries.contains_key(&TextureFileKey {
            path: PathBuf::from("file-3.png"),
            size: 1,
            modified: None,
        }));
        assert!(!cache.entries.contains_key(&TextureFileKey {
            path: PathBuf::from("file-0.png"),
            size: 1,
            modified: None,
        }));
    }
}
