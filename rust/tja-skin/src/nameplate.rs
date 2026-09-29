use std::path::Path;
use tja_render::font::GlyphFont;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::texture;

/// The small SimpleStyle module shared by song select, difficulty, and game.
/// Loading it separately avoids decoding every gameplay texture for menus.
pub(crate) struct NameplateSkin {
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
        Self {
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
