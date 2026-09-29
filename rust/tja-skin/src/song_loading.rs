//! Song loading transition scene (OpenTaiko `CStage曲読み込み`): the
//! `Graphics/4_SongLoading` background/character/plate layers with the chosen
//! song's title and subtitle laid out by SongLoadingConfig.ini.

use crate::config::SkinConfig;
use crate::fonts::SkinFonts;
use crate::numbers::draw_outlined_text;
use crate::texture;
use tja_render::font::GlyphFont;
use tja_render::Texture;

#[derive(Debug, Clone, Default)]
pub struct SongLoadingText {
    pub title: String,
    pub subtitle: String,
}

pub struct SongLoadingSkin {
    bg_wait: Option<Texture>,
    chara: Option<Texture>,
    plate: Option<Texture>,
    plate_pos: (f32, f32),
    title_pos: (f32, f32),
    title_max_size: f32,
    title_font_size: f32,
    subtitle_pos: (f32, f32),
    subtitle_max_size: f32,
    subtitle_font_size: f32,
    title_colors: (u32, u32),
    subtitle_colors: (u32, u32),
    font: Option<GlyphFont>,
}

fn config_point(config: &SkinConfig, x_key: &str, y_key: &str, default: (f32, f32)) -> (f32, f32) {
    let value = |key: &str| -> Option<f32> {
        config
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
    };
    (
        value(x_key).unwrap_or(default.0),
        value(y_key).unwrap_or(default.1),
    )
}

fn config_single(config: &SkinConfig, key: &str, default: f32) -> f32 {
    config
        .get(key)
        .and_then(|v| v.split(',').next())
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn parse_hex_color(value: Option<&str>) -> Option<u32> {
    let value = value?;
    let value = value.trim().trim_start_matches('#');
    let parsed = match value.len() {
        6 => u32::from_str_radix(value, 16)
            .ok()
            .map(|rgb| 0xFF00_0000 | rgb),
        8 => u32::from_str_radix(value, 16).ok(),
        _ => None,
    }?;
    // HTML colours are RGBA in OpenTaiko's ColorTranslator; skin INIs use
    // #RRGGBB so this stays ARGB after the alpha fill above.
    Some(parsed)
}

impl SongLoadingSkin {
    pub fn load(dir: &std::path::Path) -> Result<SongLoadingSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/4_SongLoading");
        let optional = |name: &str| texture::from_file(&base.join(name)).ok();
        let fonts = SkinFonts::load(dir, &config);
        Ok(SongLoadingSkin {
            bg_wait: optional("Bg_Wait.png"),
            chara: optional("Chara.png"),
            plate: optional("Plate.png"),
            plate_pos: config_point(
                &config,
                "SongLoading_Plate_X",
                "SongLoading_Plate_Y",
                (960.0, 540.0),
            ),
            title_pos: config_point(
                &config,
                "SongLoading_Title_X",
                "SongLoading_Title_Y",
                (960.0, 420.0),
            ),
            title_max_size: config_single(&config, "SongLoading_Title_MaxSize", 1065.0),
            title_font_size: config_single(&config, "SongLoading_Title_FontSize", 47.0),
            subtitle_pos: config_point(
                &config,
                "SongLoading_SubTitle_X",
                "SongLoading_SubTitle_Y",
                (960.0, 488.0),
            ),
            subtitle_max_size: config_single(&config, "SongLoading_SubTitle_MaxSize", 1065.0),
            subtitle_font_size: config_single(&config, "SongLoading_SubTitle_FontSize", 30.0),
            title_colors: (
                parse_hex_color(config.get("SongLoading_Title_ForeColor")).unwrap_or(0xFFFF_FFFF),
                parse_hex_color(config.get("SongLoading_Title_BackColor")).unwrap_or(0xFF00_0000),
            ),
            subtitle_colors: (
                parse_hex_color(config.get("SongLoading_SubTitle_ForeColor"))
                    .unwrap_or(0xFF00_0000),
                parse_hex_color(config.get("SongLoading_SubTitle_BackColor"))
                    .unwrap_or(0x0000_0000),
            ),
            font: fonts.main,
        })
    }

    /// One loading-scene frame. The SimpleStyle scene has no timed variant;
    /// dan/AI screens layer their own backgrounds on top of the same plate.
    pub fn draw(&mut self, frame: &mut tja_render::Frame, gs: f32, text: &SongLoadingText) {
        let layers = [self.bg_wait.as_ref(), self.chara.as_ref()];
        for texture in layers.into_iter().flatten() {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }
        if let Some(plate) = &self.plate {
            plate.blit(
                frame,
                0,
                0,
                plate.width,
                plate.height,
                (self.plate_pos.0 - plate.width as f32 / 2.0) * gs,
                (self.plate_pos.1 - plate.height as f32 / 2.0) * gs,
                plate.width as f32 * gs,
                plate.height as f32 * gs,
            );
        }
        let Some(font) = self.font.as_mut() else {
            return;
        };
        // OpenTaiko lifts the title by 15 skin px when no subtitle follows it.
        let title_lift = if text.subtitle.is_empty() { 15.0 } else { 0.0 };
        if !text.title.is_empty() {
            let size = self.title_font_size * gs;
            let fitted = fit_size(font, &text.title, size, self.title_max_size * gs);
            let center_x = self.title_pos.0 * gs;
            let center_y = (self.title_pos.1 + title_lift - font.line_height(fitted) / 2.0) * gs;
            let (fill, outline) = self.title_colors;
            draw_outlined_text(
                font,
                frame,
                &text.title,
                center_x,
                center_y,
                fitted,
                fill,
                outline,
                3.0 * gs,
            );
        }
        if !text.subtitle.is_empty() {
            let size = self.subtitle_font_size * gs;
            let fitted = fit_size(font, &text.subtitle, size, self.subtitle_max_size * gs);
            let center_x = self.subtitle_pos.0 * gs;
            let center_y = (self.subtitle_pos.1 - font.line_height(fitted) / 2.0) * gs;
            let (fill, outline) = self.subtitle_colors;
            // The SimpleStyle subtitle outline is transparent; draw the fill
            // through the outlined path only when an outline colour exists.
            if outline & 0xFF00_0000 == 0 {
                font.draw_text_centered(frame, &text.subtitle, center_x, center_y, fitted, fill);
            } else {
                draw_outlined_text(
                    font,
                    frame,
                    &text.subtitle,
                    center_x,
                    center_y,
                    fitted,
                    fill,
                    outline,
                    2.0 * gs,
                );
            }
        }
    }
}

fn fit_size(font: &GlyphFont, text: &str, base_size: f32, max_width: f32) -> f32 {
    let width = font.measure_text(text, base_size);
    if width <= max_width || width == 0.0 {
        base_size
    } else {
        (base_size * max_width / width).max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{SongLoadingSkin, SongLoadingText};
    use std::path::Path;

    fn bundled_skin() -> SongLoadingSkin {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        SongLoadingSkin::load(&dir).expect("bundled skin has SongLoadingConfig.ini")
    }

    #[test]
    fn simplestyle_loading_layout_matches_config_values() {
        let skin = bundled_skin();
        assert!(skin.bg_wait.is_some(), "Bg_Wait.png ships with the skin");
        assert!(skin.plate.is_some(), "Plate.png ships with the skin");
        assert_eq!(skin.plate_pos, (960.0, 540.0));
        assert_eq!(skin.title_pos, (960.0, 420.0));
        assert_eq!(skin.title_font_size, 47.0);
        assert_eq!(skin.subtitle_pos, (960.0, 488.0));
        assert_eq!(skin.title_colors, (0xFFFF_FFFF, 0xFF00_0000));
        assert_eq!(skin.subtitle_colors, (0xFF00_0000, 0x0000_0000));
    }

    #[test]
    fn loading_scene_draws_title_over_the_plate_background() {
        let mut skin = bundled_skin();
        let (width, height) = (960, 540);
        let gs = width as f32 / 1920.0;
        let with_title = SongLoadingText {
            title: "まださいたま2000".into(),
            subtitle: String::new(),
        };
        let mut pixels = vec![0; width * height];
        {
            let mut frame = tja_render::Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, gs, &with_title);
        }
        let mut empty = vec![0; width * height];
        {
            let mut frame = tja_render::Frame::new(&mut empty, width, height);
            skin.draw(&mut frame, gs, &SongLoadingText::default());
        }
        assert_ne!(pixels, empty, "the title renders on the loading scene");
        let changed: Vec<usize> = pixels
            .iter()
            .zip(&empty)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(index, _)| index)
            .collect();
        let first = changed.first().copied().unwrap();
        let last = changed.last().copied().unwrap();
        let center_y = (first / width + last / width) / 2;
        // SongLoading_Title_Y=420 (skin) -> 210 at half scale.
        assert!(
            (center_y as i32 - 210).abs() <= 20,
            "title block centers near the configured loading title row: {center_y}"
        );
    }
}
