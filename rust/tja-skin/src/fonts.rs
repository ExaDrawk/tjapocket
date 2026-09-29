//! OpenTaiko and TJA Pocket font resolution for skin text.

use std::path::{Path, PathBuf};

use tja_render::font::GlyphFont;

use crate::config::SkinConfig;

#[derive(Default)]
pub struct SkinFonts {
    pub main: Option<GlyphFont>,
    pub boxed: Option<GlyphFont>,
}

impl SkinFonts {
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
    let configured = overlay_path
        .into_iter()
        .chain(config.get(localized_key))
        .chain(config.get(generic_key));
    for relative in configured {
        if let Some(font) = load_skin_file(dir, relative) {
            return Some(font);
        }
    }
    for relative in fallbacks {
        if let Some(font) =
            load_skin_file(dir, relative).or_else(|| load_bundled_asset_sibling(dir, relative))
        {
            return Some(font);
        }
    }
    None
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
    use super::{language_code, GlyphFont, SkinFonts};
    use crate::SkinConfig;
    use std::path::Path;

    fn temp_skin(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tjaskin_fonts_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Fonts")).unwrap();
        dir
    }

    fn bundle_font(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/fonts")
            .join(name)
    }

    fn bundled_japanese_font(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/fonts/ja")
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
        let configured_main = GlyphFont::from_file(&dir.join("Fonts/box.ttf")).unwrap();
        let configured_box = GlyphFont::from_file(&dir.join("Fonts/main.ttf")).unwrap();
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
