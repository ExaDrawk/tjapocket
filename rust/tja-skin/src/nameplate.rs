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
    module_scale: f32,
    position: (f32, f32),
    title_offset: (f32, f32),
    dan_offset: (f32, f32),
    name_offset: (f32, f32),
    title_font_size: f32,
    dan_font_size: f32,
    name_font_size: f32,
    text_colors: Option<(u32,u32)>,
    text_outline_scale: f32,
}

impl NameplateSkin {
    pub(crate) fn base_width(&self) -> Option<f32> {
        self.legacy_sheet
            .as_ref()
            .map(|texture| texture.width as f32)
            .or_else(|| {
                self.base
                    .as_ref()
                    .map(|texture| texture.width as f32 * self.module_scale)
            })
    }

    pub(crate) fn load(dir: &Path, config: &SkinConfig) -> Self {
        let local_module = dir.join("Modules/NamePlate/Textures");
        let fallback_module = Self::fallback_module_root(dir);
        let uses_fallback_module = !local_module.join("Base.png").is_file()
            && fallback_module
                .as_ref()
                .is_some_and(|root| root.join("Modules/NamePlate/Textures/Base.png").is_file());
        let module_scale = if uses_fallback_module {
            fallback_module
                .as_deref()
                .and_then(|root| SkinConfig::load(root).ok())
                .map(|module_config| {
                    let (skin_width, skin_height) = config.resolution();
                    let (module_width, module_height) = module_config.resolution();
                    (skin_width / module_width).min(skin_height / module_height)
                })
                .filter(|scale| scale.is_finite() && *scale > 0.0)
                .unwrap_or(1.0)
        } else {
            1.0
        };
        let module_config = if uses_fallback_module {
            fallback_module
                .as_ref()
                .map(|root| crate::read_kv_ini(&root.join("NamePlateConfig.ini")))
                .unwrap_or_default()
        } else {
            Default::default()
        };
        let value = |key: &str| {
            config.get(key).map(|value| (value, 1.0)).or_else(|| {
                module_config
                    .get(key)
                    .map(|value| (value.as_str(), module_scale))
            })
        };
        let pair = |key: &str, default: (f32, f32)| {
            let (raw, scale) = value(key).unwrap_or(("", module_scale));
            let mut parts = raw
                .split(',')
                .filter_map(|value| value.trim().parse::<f32>().ok());
            (
                parts.next().unwrap_or(default.0) * scale,
                parts.next().unwrap_or(default.1) * scale,
            )
        };
        let single = |key: &str, default: f32| {
            value(key)
                .and_then(|(value, scale)| {
                    value
                        .split(',')
                        .next()
                        .and_then(|value| value.trim().parse::<f32>().ok())
                        .map(|value| value * scale)
                })
                .unwrap_or(default * module_scale)
        };
        let module_texture = |name: &str| {
            let local = local_module.join(name);
            let fallback = fallback_module
                .as_ref()
                .map(|root| root.join("Modules/NamePlate/Textures").join(name));
            [Some(local), fallback]
                .into_iter()
                .flatten()
                .find_map(|path| texture::from_file(&path).ok())
        };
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
            base: module_texture("Base.png"),
            player: module_texture("1P.png"),
            title_plate: module_texture("Title/0/0.png"),
            dan_base: module_texture("Dan_Base.png"),
            module_scale,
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
            text_colors: config.get("Text_ForeColor").map(|_|config.text_colors((0xFFFFFFFF,0xFF000000))),
            text_outline_scale: config.text_outline_scale(),
        }
    }

    fn fallback_module_root(dir: &Path) -> Option<std::path::PathBuf> {
        let parent = dir.parent()?;
        let candidates = [
            parent.join("_defaults"),
            parent.parent()?.join("open-taiko"),
        ];
        candidates
            .into_iter()
            .find(|root| root.join("Modules/NamePlate/Textures/Base.png").is_file())
    }

    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
    ) {
        if self.legacy_sheet.is_none() {
            let texture_gs = gs * self.module_scale;
            let mut blit = |texture: &Texture, x: f32, y: f32| {
                texture.blit(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * gs,
                    y * gs,
                    texture.width as f32 * texture_gs,
                    texture.height as f32 * texture_gs,
                );
            };
            if let Some(base) = &self.base {
                blit(base, x, y);
            }
            if let Some(title_plate) = &self.title_plate {
                blit(
                    title_plate,
                    x - 3.0 * self.module_scale,
                    y - 3.0 * self.module_scale,
                );
            }
            for texture in [&self.dan_base, &self.player].into_iter().flatten() {
                blit(texture, x, y);
            }
            if let Some(font) = font {
                self.draw_titles(frame, gs, x, y, font);
            }
            return;
        }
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
                self.draw_titles(frame, gs, x, y, font);
            }
            cell(frame, 4 * 54 + 3);
            return;
        }
    }

    fn draw_titles(&self, frame: &mut Frame, gs: f32, x: f32, y: f32, font: &mut GlyphFont) {
        // CLuaScript.LoadFontRenderer -> HPrivateFastFont's main skin font,
        // CSkiaSharpTextRenderer: points * 1.3, TitleTextureKey: edge ratio 30.
        // Lua's normal title has black fill without an edge; dan/name are white/black.
        // SimpleStyle Config.json's title/dan/full-name limits are 240/100/180
        // for its 330px plate. Fit only X, retaining the source font height.
        let plate_scale = self.base_width().unwrap_or(330.0) / 330.0;
        for (text, offset, points, fill, edged, max_width) in [
            ("初心者", self.title_offset, self.title_font_size, 0xFF000000, false, 240.0),
            ("新人", self.dan_offset, self.dan_font_size, 0xFFFFFFFF, true, 100.0),
            ("プレイヤー1", self.name_offset, self.name_font_size, 0xFFFFFFFF, true, 180.0),
        ] {
            let fill = self.text_colors.map_or(fill, |colors|colors.0);
            let size = crate::fonts::open_taiko_text_size(points) * gs;
            let center = (x + offset.0) * gs;
            // Skia creates body+50px, then stacks it at y=-25 into a
            // body+25px texture. AnchorCenter includes that bottom padding.
            let top = (y + offset.1) * gs - (font.body_height(size).ceil() + 25.0 * gs) / 2.0;
            let width = font.measure_text(text, size);
            let scale_x = (max_width * plate_scale * gs / (width.ceil() + 50.0 * gs)).min(1.0);
            let scale_x = (scale_x * 1024.0).floor().max(1.0) / 1024.0;
            font.draw_outlined_text_scaled(frame, text, center - width * scale_x / 2.0, top, size,
                scale_x, fill, self.text_colors.map_or(0xFF000000, |colors|colors.1),
                if edged { crate::fonts::open_taiko_outline_radius(size)*self.text_outline_scale } else { 0.0 });
        }
    }

    pub(crate) fn position(&self) -> (f32, f32) {
        self.position
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nameplate_text_matches_source_point_conversion_outline_and_horizontal_fit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let skin = NameplateSkin::load(&root, &config);
        let path = root.join("Fonts/DF-MaruGothic-Pro-5.otf");
        let mut font = GlyphFont::from_file(&path).unwrap();
        let mut actual = vec![0; 400 * 100];
        skin.draw_titles(&mut Frame::new(&mut actual, 400, 100), 1.0, 0.0, 0.0, &mut font);
        let mut expected = vec![0; 400 * 100];
        let mut frame = Frame::new(&mut expected, 400, 100);
        let mut font = GlyphFont::from_file(&path).unwrap();
        // Source 720p INI sizes 11/12/12; Skia pt*1.3 and stroke width 8/30
        // (half of that stroke extends outside the glyph); fit only horizontally.
        for (text, x, y, size, width, fill, radius) in [
            ("初心者", 124.0, 22.0, 14.3, 160.0, 0xFF000000, 0.0),
            ("新人", 69.0, 44.0, 15.6, 100.0 * 220.0 / 330.0, 0xFFFFFFFF, 2.08),
            ("プレイヤー1", 144.0, 44.0, 15.6, 120.0, 0xFFFFFFFF, 2.08),
        ] {
            let top = y - (font.body_height(size).ceil() + 25.0) / 2.0;
            let measured = font.measure_text(text, size);
            let scale_x = ((width / (measured.ceil() + 50.0)).min(1.0) * 1024.0).floor() / 1024.0;
            font.draw_outlined_text_scaled(&mut frame, text, x - measured * scale_x / 2.0, top, size, scale_x, fill, 0xFF000000, radius);
        }
        assert!(actual.iter().any(|&pixel| pixel == 0xFFFFFFFF));
        assert_eq!(actual, expected);
    }

    #[test]
    fn legacy_nameplate_uses_original_sheet_cells_instead_of_floating_text() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let mut skin = NameplateSkin::load(&root, &config);
        let sheet = skin.legacy_sheet.as_ref().expect("original NamePlate.png");
        assert_eq!(sheet.width, 220);
        assert!(sheet.height >= 12 * 54);
        assert!(skin.legacy_title.is_some());
        assert_eq!(skin.base_width(), Some(220.0));
        // Android's installed shared module can have a different resolution.
        // A present legacy sheet must remain authoritative even then.
        skin.base = Some(Texture::solid(330,81,0xFFFF00FF));
        skin.module_scale = 1.0;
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
        assert!(pixels.chunks_exact(1280).all(|row| row[260..].iter().all(|&pixel| pixel == 0)),
            "legacy sheet must win over the wider fallback module");
    }

    #[test]
    fn akira_scales_opentaiko_module_fallback_to_skin_resolution() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/akira-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let skin = NameplateSkin::load(&root, &config);

        assert_eq!(skin.base.as_ref().map(|texture| texture.width), Some(330));
        assert_eq!(skin.base.as_ref().map(|texture| texture.height), Some(81));
        assert_eq!(skin.base_width(), Some(220.0));
        assert_eq!(skin.title_offset, (124.0, 22.0));
        assert_eq!(skin.dan_offset, (69.0, 44.0));
        assert_eq!(skin.name_offset, (144.0, 44.0));
        assert_eq!(skin.title_font_size, 11.0);
        assert_eq!(skin.dan_font_size, 12.0);
        assert_eq!(skin.name_font_size, 12.0);
    }
}
