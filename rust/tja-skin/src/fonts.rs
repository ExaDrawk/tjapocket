//! OpenTaiko and TJA Pocket font resolution for skin text.

use std::path::{Path, PathBuf};

use tja_render::font::GlyphFont;

use crate::config::SkinConfig;

/// CSkiaSharpTextRenderer.Initialize uses point size * 1.3, and the
/// song-select actors draw a round stroke with edge_Ratio = 30.
pub(crate) fn open_taiko_text_size(points: f32) -> f32 {
    points * 1.3
}

pub(crate) fn open_taiko_outline_radius(pixel_size: f32) -> f32 {
    pixel_size * 4.0 / 30.0
}

/// CSkiaSharpTextRenderer stacks each line at -25px: the final texture has
/// 25px left/right padding, no top padding and 25px bottom padding.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_panel_text(
    font: &mut GlyphFont, frame: &mut tja_render::Frame, text: &str,
    position: (f32, f32), anchor: (f32, f32), points: f32,
    max_width: f32, colors: (u32, u32), outline_scale: f32, gs: f32,
) {
    if text.is_empty() { return; }
    let size = open_taiko_text_size(points) * gs;
    let padding = 25.0 * gs;
    let width = (font.measure_text(text, size) / gs).ceil() * gs + padding * 2.0;
    let height = (font.body_height(size) / gs).ceil() * gs + padding;
    let scale = ((max_width * gs / width).clamp(1.0 / 1024.0, 1.0) * 1024.0).floor() / 1024.0;
    font.draw_outlined_text_scaled(frame, text,
        position.0 * gs - width * scale * anchor.0 + padding * scale,
        position.1 * gs - height * anchor.1,
        size, scale, colors.0, colors.1, open_taiko_outline_radius(size) * outline_scale);
}

#[derive(Default)]
pub struct SkinFonts {
    pub main: Option<GlyphFont>,
    pub boxed: Option<GlyphFont>,
}

impl SkinFonts {
    pub fn configured_main(dir: &Path, config: &SkinConfig) -> Option<GlyphFont> {
        let overlay = read_overlay(dir);
        let language = language_code(overlay.get("font_locale").map(String::as_str).unwrap_or("ja"));
        load_configured_font(dir, config, overlay.get("font_main").map(String::as_str),
            &format!("FontName{language}"), "FontName")
    }

    pub fn load(dir: &Path, config: &SkinConfig) -> SkinFonts {
        let overlay = read_overlay(dir);
        let locale = overlay
            .get("font_locale")
            .map(String::as_str)
            .unwrap_or("ja");
        let language = language_code(locale);
        let main = load_font(
            dir,
            config,
            overlay.get("font_main").map(String::as_str),
            &format!("FontName{language}"),
            "FontName",
            &[
                "Fonts/NotoSansJP-Medium.ttf",
                "fonts/NotoSansJP-Medium.ttf",
                "fonts/ja/NotoSansJP-Medium.ttf",
                "Fonts/MPLUSRounded1c-Medium.ttf",
                "Fonts/MPLUSRounded1c-Regular.ttf",
                "fonts/MPLUSRounded1c-Medium.ttf",
                "fonts/MPLUSRounded1c-Regular.ttf",
            ],
        );
        let boxed = load_font(
            dir,
            config,
            overlay.get("font_box").map(String::as_str),
            &format!("BoxFontName{language}"),
            "BoxFontName",
            &[
                "Fonts/NotoSansJP-Regular.ttf",
                "fonts/NotoSansJP-Regular.ttf",
                "fonts/ja/NotoSansJP-Regular.ttf",
                "Fonts/MPLUSRounded1c-Regular.ttf",
                "Fonts/MPLUSRounded1c-Medium.ttf",
                "fonts/MPLUSRounded1c-Regular.ttf",
                "fonts/MPLUSRounded1c-Medium.ttf",
            ],
        );
        SkinFonts { main, boxed }
    }
}

fn load_font(
    dir: &Path,
    config: &SkinConfig,
    overlay_path: Option<&str>,
    localized_key: &str,
    generic_key: &str,
    fallbacks: &[&str],
) -> Option<GlyphFont> {
    if let Some(font) = load_selected_font(dir) { return Some(font); }
    if let Some(font) = load_configured_font(dir, config, overlay_path, localized_key, generic_key) {
        return Some(font);
    }
    for relative in fallbacks {
        if let Some(font) = load_skin_file(dir, relative) {
            return Some(font);
        }
    }
    for path in skin_font_files(dir) {
        if let Ok(font) = GlyphFont::from_file(&path) { return Some(font); }
    }
    for relative in fallbacks {
        if let Some(font) = load_bundled_asset_sibling(dir, relative) { return Some(font); }
    }
    load_default_font(dir)
}

fn load_configured_font(dir: &Path, config: &SkinConfig, overlay_path: Option<&str>,
    localized_key: &str, generic_key: &str) -> Option<GlyphFont> {
    let configured = config.get(localized_key).into_iter()
        .chain(config.get(generic_key)).chain(overlay_path);
    for relative in configured {
        if let Some(font) = load_skin_file(dir, relative).or_else(|| load_named_skin_font(dir, relative)) {
            return Some(font);
        }
    }
    None
}

fn skin_font_files(dir: &Path) -> Vec<PathBuf> {
    fn collect(root: &Path, path: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        if depth == 0 { return; }
        let Ok(entries) = std::fs::read_dir(path) else { return; };
        for entry in entries.filter_map(Result::ok) {
            let Ok(path) = entry.path().canonicalize() else { continue; };
            if !path.starts_with(root) { continue; }
            if path.is_dir() { collect(root,&path,depth-1,files); }
            else if path.extension().and_then(|s|s.to_str()).is_some_and(|s|
                ["ttf","otf","ttc"].iter().any(|ext|s.eq_ignore_ascii_case(ext))) { files.push(path); }
        }
    }
    let Ok(root) = dir.canonicalize() else { return Vec::new(); };
    let mut files=Vec::new();
    collect(&root,&root.join("Fonts"),3,&mut files);
    collect(&root,&root.join("fonts"),3,&mut files);
    files.sort(); files.dedup(); files
}

fn load_named_skin_font(dir: &Path, name: &str) -> Option<GlyphFont> {
    if name.contains(['/', '\\']) || name.contains("..") { return None; }
    let files=skin_font_files(dir);
    for path in &files {
        if path.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(name))
            || path.file_stem().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(name)) {
            if let Ok(font)=GlyphFont::from_file(path) { return Some(font); }
        }
    }
    files.iter().find_map(|path| {
        let font=GlyphFont::from_file(path).ok()?;
        font.name().is_some_and(|s|s.eq_ignore_ascii_case(name)).then_some(font)
    })
}

fn load_selected_font(dir: &Path) -> Option<GlyphFont> {
    let root=dir.ancestors().find(|root| root.join(".tjapocket-content.ini").is_file())?;
    let values=crate::read_kv_ini(&root.join(".tjapocket-content.ini"));
    let relative=values.get("Font").filter(|s|!s.is_empty())?;
    if let Some(path) = relative.strip_prefix("@system") {
        let path = Path::new(path).canonicalize().ok()?;
        if !["/system", "/product", "/system_ext", "/apex", "/data/fonts"].iter().any(|root| path.starts_with(root))
            || !path.is_file() { return None; }
        return GlyphFont::from_file(&path).ok();
    }
    load_skin_file(root,relative)
}

fn load_skin_file(dir: &Path, relative: &str) -> Option<GlyphFont> {
    let relative = relative.replace('\\', "/");
    let path = Path::new(&relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        return None;
    }
    let root = dir.canonicalize().ok()?;
    let candidate: PathBuf = root.join(path);
    let candidate = candidate.canonicalize().ok()?;
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return None;
    }
    GlyphFont::from_file(&candidate).ok()
}

fn load_bundled_asset_sibling(dir: &Path, relative: &str) -> Option<GlyphFont> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        return None;
    }
    let root = dir.parent()?.canonicalize().ok()?;
    let candidate = root.join(path);
    let candidate = candidate.canonicalize().ok()?;
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return None;
    }
    GlyphFont::from_file(&candidate).ok()
}

/// Bundled Japanese default, staged once by NativeSkin so installed skins can use it too.
fn load_default_font(dir: &Path) -> Option<GlyphFont> {
    let file_name = "NotoSansJP-Medium.ttf";
    let parent = dir.parent()?;
    let candidates = [
        parent.join("_defaults/Fonts").join(file_name),
        parent.join("skins/_defaults/Fonts").join(file_name),
    ];
    candidates
        .iter()
        .find_map(|candidate| GlyphFont::from_file(candidate).ok())
}

fn language_code(locale: &str) -> String {
    match locale
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("ja")
        .to_ascii_lowercase()
        .as_str()
    {
        "ja" | "jp" => "JA".to_string(),
        "zh" | "cn" => "ZH".to_string(),
        "ko" | "kr" => "KO".to_string(),
        language => language.to_ascii_uppercase(),
    }
}

fn read_overlay(dir: &Path) -> std::collections::HashMap<String, String> {
    let Ok(bytes) = std::fs::read(dir.join("TjaPocketConfig.ini")) else {
        return Default::default();
    };
    tja_core::decode(&bytes)
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            matches!(key.as_str(), "font_locale" | "font_main" | "font_box")
                .then(|| (key, value.trim().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{language_code, GlyphFont, SkinFonts, draw_panel_text, open_taiko_text_size, open_taiko_outline_radius};
    use crate::SkinConfig;
    use std::path::Path;

    #[test]
    fn panel_anchors_use_the_final_cropped_texture_not_the_intermediate_bitmap() {
        let mut font=GlyphFont::from_file(&bundle_font("MPLUSRounded1c-Medium.ttf")).unwrap();
        let points=20.0;let size=open_taiko_text_size(points);let text="HHH";
        let width=font.measure_text(text,size).ceil()+50.0;
        let height=font.body_height(size).ceil()+25.0;
        for (anchor,left,top) in [((1.0,0.0),300.0-width+25.0,70.0),
            ((0.5,0.5),300.0-width/2.0+25.0,70.0-height/2.0)] {
            let mut actual=vec![0;400*150];let mut expected=actual.clone();
            draw_panel_text(&mut font,&mut tja_render::Frame::new(&mut actual,400,150),text,
                (300.0,70.0),anchor,points,1000.0,(0xFFFFFFFF,0xFF000000),1.0,1.0);
            font.draw_outlined_text(&mut tja_render::Frame::new(&mut expected,400,150),text,
                left,top,size,0xFFFFFFFF,0xFF000000,open_taiko_outline_radius(size));
            assert!(actual.iter().any(|p|*p!=0));assert_eq!(actual,expected);
        }
    }

    fn temp_skin(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tjaskin_fonts_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Fonts")).unwrap();
        dir
    }

    fn bundle_font(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts")
            .join(name)
    }

    fn bundled_japanese_font(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts")
            .join(name)
    }

    #[test]
    fn selects_skin_configured_locale_fonts_and_tjapocket_overrides() {
        let dir = temp_skin("custom");
        let medium = bundle_font("MPLUSRounded1c-Medium.ttf");
        let regular = bundle_font("MPLUSRounded1c-Regular.ttf");
        std::fs::copy(&medium, dir.join("Fonts/main.ttf")).unwrap();
        std::fs::copy(&regular, dir.join("Fonts/box.ttf")).unwrap();
        std::fs::write(
            dir.join("SkinConfig.ini"),
            "Resolution=1920,1080\nFontNameJA=Fonts/main.ttf\nBoxFontNameJA=Fonts/box.ttf\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("TjaPocketConfig.ini"),
            "[TjaPocket]\nfont_locale=ja-JP\nfont_main=Fonts/box.ttf\nfont_box=Fonts/main.ttf\n",
        )
        .unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        let fonts = SkinFonts::load(&dir, &config);
        let configured_main = GlyphFont::from_file(&dir.join("Fonts/main.ttf")).unwrap();
        let configured_box = GlyphFont::from_file(&dir.join("Fonts/box.ttf")).unwrap();
        let default_main = GlyphFont::from_file(&bundled_japanese_font("NotoSansJP-Medium.ttf"))
            .expect("OpenTaiko Japanese language fallback font");

        assert!(
            (fonts.main.unwrap().measure_text("まださいたま2000", 33.0)
                - configured_main.measure_text("まださいたま2000", 33.0))
            .abs()
                < 0.01
        );
        assert!(
            (fonts.boxed.unwrap().measure_text("まださいたま2000", 33.0)
                - configured_box.measure_text("まださいたま2000", 33.0))
            .abs()
                < 0.01
        );
        assert_ne!(
            configured_main.measure_text("まださいたま2000", 33.0),
            default_main.measure_text("まださいたま2000", 33.0),
            "the custom OpenTaiko font overrides the language fallback"
        );
        std::fs::write(dir.join(".tjapocket-content.ini"),"Font=Fonts/box.ttf").unwrap();
        let selected=SkinFonts::load(&dir,&config);
        for font in [selected.main,selected.boxed] {
            assert!((font.unwrap().measure_text("まださいたま2000",33.)-configured_box.measure_text("まださいたま2000",33.)).abs()<0.01,
                "the user selected font overrides both source faces");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_font_paths_that_escape_the_skin_root_and_uses_local_fallback() {
        let dir = temp_skin("safe");
        std::fs::write(
            dir.join("SkinConfig.ini"),
            "Resolution=1920,1080\nFontNameJA=../private.ttf\n",
        )
        .unwrap();
        std::fs::copy(
            bundle_font("MPLUSRounded1c-Medium.ttf"),
            dir.join("Fonts/MPLUSRounded1c-Medium.ttf"),
        )
        .unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        assert!(SkinFonts::load(&dir, &config).main.is_some());
        assert_eq!(language_code("zh-Hans-CN"), "ZH");
        assert_eq!(language_code("ko_KR"), "KO");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
