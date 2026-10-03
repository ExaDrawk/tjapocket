use std::path::Path;
use tja_render::font::GlyphFont;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::texture;

/// The small SimpleStyle module shared by song select, difficulty, and game.
/// Loading it separately avoids decoding every gameplay texture for menus.
pub(crate) struct NameplateSkin {
    legacy_sheet: Option<Texture>,
    legacy_title: Option<Texture>,
    base: Option<Texture>,
    player: Option<Texture>,
    title_plate: Option<Texture>,
    dan_base: Option<Texture>,
    position: (f32, f32),
    title_offset: (f32, f32),
    dan_offset: (f32, f32),
    name_offset: (f32, f32),
    title_font_size: f32,
    dan_font_size: f32,
    name_font_size: f32,
}

impl NameplateSkin {
    pub(crate) fn load(dir: &Path, config: &SkinConfig) -> Self {
        let pair = |key: &str, default: (f32, f32)| {
            let mut parts = config
                .get(key)
                .into_iter()
                .flat_map(|value| value.split(','))
                .filter_map(|value| value.trim().parse::<f32>().ok());
            (
                parts.next().unwrap_or(default.0),
                parts.next().unwrap_or(default.1),
            )
        };
        let single = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|value| value.split(',').next())
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(default)
        };
        let base = dir.join("Modules/NamePlate/Textures");
        let legacy = config.format() == crate::config::SkinFormat::OpenTaiko05;
        Self {
            legacy_sheet: legacy
                .then(|| texture::from_file(&dir.join("Graphics/NamePlate.png")).ok())
                .flatten(),
            legacy_title: legacy
                .then(|| {
                    texture::from_file(&dir.join("Graphics/9_NamePlateEffect/Title/0/0.png")).ok()
                })
                .flatten(),
            base: texture::from_file(&base.join("Base.png")).ok(),
            player: texture::from_file(&base.join("1P.png")).ok(),
            title_plate: texture::from_file(&base.join("Title/0/0.png")).ok(),
            dan_base: texture::from_file(&base.join("Dan_Base.png")).ok(),
            position: (
                single("Game_Taiko_NamePlate_X", 0.0),
                single("Game_Taiko_NamePlate_Y", 445.0),
            ),
            title_offset: pair("NamePlate_Title_Offset", (186.0, 33.0)),
            dan_offset: pair("NamePlate_Dan_Offset", (103.0, 66.0)),
            name_offset: pair("NamePlate_Name_Offset_Full", (216.0, 66.0)),
            title_font_size: single("NamePlate_Font_Title_Size", 16.0),
            dan_font_size: single("NamePlate_Font_Dan_Size", 18.0),
            name_font_size: single("NamePlate_Font_Name_Size_WithTitle", 18.0),
        }
    }

    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
    ) {
        if let Some(sheet) = &self.legacy_sheet {
            // CNamePlate.tNamePlateDraw, normal 1P TitleType/DanType zero.
            let cell = |frame: &mut Frame, source_y| {
                sheet.blit(
                    frame,
                    0,
                    source_y,
                    220,
                    54,
                    x * gs,
                    y * gs,
                    220.0 * gs,
                    54.0 * gs,
                )
            };
            cell(frame, 3 * 54);
            if let Some(title) = &self.legacy_title {
                title.blit(
                    frame,
                    0,
                    0,
                    title.width,
                    title.height,
                    (x - 2.0) * gs,
                    (y - 2.0) * gs,
                    title.width as f32 * gs,
                    title.height as f32 * gs,
                );
            }
            cell(frame, 7 * 54);
            cell(frame, 8 * 54);
            cell(frame, 0);
            if let Some(font) = font {
                let title_size = 11.0 * 96.0 / 72.0 * gs;
                font.draw_text_centered(
                    frame,
                    "初心者",
                    (x + 124.0) * gs,
                    (y + 22.0) * gs - font.line_height(title_size) / 2.0,
                    title_size,
                    0xFF000000,
                );
                let size = 12.0 * 96.0 / 72.0 * gs;
                for (text, center_x, radius) in
                    [("新人", x + 69.0, 2.5), ("プレイヤー1", x + 144.0, 2.0)]
                {
                    crate::numbers::draw_outlined_text(
                        font,
                        frame,
                        text,
                        center_x * gs,
                        (y + 44.0) * gs - font.line_height(size) / 2.0,
                        size,
                        0xFFFFFFFF,
                        0xFF000000,
                        radius * gs,
                    );
                }
            }
            cell(frame, 4 * 54 + 3);
            return;
        }
        let mut blit = |texture: &Texture, x: f32, y: f32| {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x * gs,
                y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        };
        if let Some(base) = &self.base {
            blit(base, x, y);
        }
        if let Some(title_plate) = &self.title_plate {
            blit(title_plate, x - 3.0, y - 3.0);
        }
        for texture in [&self.dan_base, &self.player].into_iter().flatten() {
            blit(texture, x, y);
        }
        let Some(font) = font else { return };
        let (title, dan, name) = (self.title_offset, self.dan_offset, self.name_offset);
        let (title_size, dan_size, name_size) = (
            self.title_font_size,
            self.dan_font_size,
            self.name_font_size,
        );
        font.draw_text_centered(
            frame,
            "Beginner",
            (x + title.0) * gs,
            (y + title.1 - title_size * 0.55) * gs,
            title_size * gs,
            0xFF202020,
        );
        font.draw_text_centered(
            frame,
            "新人",
            (x + dan.0) * gs,
            (y + dan.1 - dan_size * 0.55) * gs,
            dan_size * gs,
            0xFFFFFFFF,
        );
        font.draw_text_centered(
            frame,
            "P1",
            (x + name.0) * gs,
            (y + name.1 - name_size * 0.55) * gs,
            name_size * gs,
            0xFF202020,
        );
    }

    pub(crate) fn position(&self) -> (f32, f32) {
        self.position
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_nameplate_uses_original_sheet_cells_instead_of_floating_text() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let skin = NameplateSkin::load(&root, &config);
        let sheet = skin.legacy_sheet.as_ref().expect("original NamePlate.png");
        assert_eq!(sheet.width, 220);
        assert!(sheet.height >= 12 * 54);
        assert!(skin.legacy_title.is_some());
        let mut pixels = vec![0; 1280 * 720];
        skin.draw(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            36.0,
            615.0,
            None,
        );
        assert!(pixels.iter().filter(|pixel| **pixel != 0).count() > 5000);
        assert_eq!(pixels[700 * 1280 + 36], 0);
    }
}
