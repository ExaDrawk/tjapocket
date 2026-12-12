//! Optional normal-play menu sheets loaded by OpenTaiko's TextureLoader.
use crate::{texture, SkinConfig};
use std::{collections::HashMap, path::Path};
use tja_render::{Frame, Texture};
#[derive(Default)]
pub struct MenuAssets {
    textures: HashMap<String, Texture>,
    mods: Option<crate::mod_icons::ModIcons>,
    mod_position: (f32, f32),
    search_x: Vec<f32>,
    search_y: Vec<f32>,
    difficulty_symbols: Option<Texture>,
    colors: Vec<u32>,
    box_characters: HashMap<String, Texture>,
    box_x: Vec<f32>,
    box_y: Vec<f32>,
    box_move: f32,
    favorite_offset: (f32, f32),
    level_offset: (f32, f32),
    level_interval: (f32, f32),
    level_big_ratio: f32,
    branch_offset: (f32, f32),
    branch_text_offset: (f32, f32),
    info_positions: [(f32, f32); 2],
}

impl MenuAssets {
    pub fn load(root: &Path, config: &SkinConfig) -> Self {
        let names = [
            "Level_Icons",
            "Branch",
            "Branch_Text",
            "Explicit",
            "Movie",
            "Favorite",
            "Level_Number_Colored",
            "Level_Number_Big",
            "Level_Number_Big_Colored",
            "Level_Number_Icon",
            "Level_Number_Big_Icon",
            "Difficulty_Select/Difficulty_Number_Colored",
            "Difficulty_Select/Difficulty_Number_Icon",
            "Search/Search_Arrow",
            "Search/Search_Arrow_Glow",
            "Search/Search_Window",
        ];
        let textures = names
            .into_iter()
            .filter_map(|name| {
                texture::from_file(&root.join(format!("Graphics/3_SongSelect/{name}.png")))
                    .ok()
                    .map(|t| (name.into(), t))
            })
            .collect();
        let pair = |key, default| crate::config_pair_value(config, key, default);
        let defaults = [
            0xff88d2fd, 0xff58de85, 0xffffc224, 0xffd80b2c, 0xff9065e2, 0xffe9943b, 0xff3b55a5,
        ];
        let colors = config
            .get("SongSelect_Difficulty_Colors")
            .map(|v| {
                v.split(',')
                    .enumerate()
                    .map(|(i, v)| {
                        u32::from_str_radix(v.trim().trim_start_matches('#'), 16)
                            .ok()
                            .map(|c| 0xff000000 | c)
                            .unwrap_or(defaults[i.min(6)])
                    })
                    .collect()
            })
            .unwrap_or_else(|| defaults.to_vec());
        let box_characters = std::fs::read_dir(root.join("Graphics/3_SongSelect/Box_Chara"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let name = path
                    .file_stem()?
                    .to_str()?
                    .strip_prefix("Box_Chara_")?
                    .to_owned();
                texture::from_file(&path)
                    .ok()
                    .map(|texture| (name, texture))
            })
            .collect();
        let big =
            texture::dimensions(&root.join("Graphics/3_SongSelect/Level_Number_Big.png")).ok();
        let small = texture::dimensions(&root.join("Graphics/3_SongSelect/Level_Number.png")).ok();
        let ratio = big
            .zip(small)
            .map_or(1., |((big, _), (small, _))| (big / small.max(1)) as f32);
        Self {
            textures,
            colors,
            box_characters,
            mods: Some(crate::mod_icons::ModIcons::load(root, config)),
            search_x: crate::parse_f32_list(config.get("SongSelect_Search_Bar_X"), &[640.; 5]),
            search_y: crate::parse_f32_list(
                config.get("SongSelect_Search_Bar_Y"),
                &[320., 420., 520., 620., 720.],
            ),
            difficulty_symbols: texture::from_file(
                &root.join("Graphics/3_DaniSelect/Difficulty_Cymbol.png"),
            )
            .ok(),
            mod_position: (
                crate::parse_f32_single(config.get("SongSelect_ModIcons_X"), 40.),
                crate::parse_f32_single(config.get("SongSelect_ModIcons_Y"), 672.),
            ),
            level_offset: pair("SongSelect_Level_Offset", (610., 40.)),
            level_interval: pair("SongSelect_Level_Number_Interval", (17., 0.)),
            level_big_ratio: ratio,
            favorite_offset: pair("SongSelect_FavoriteStatus_Offset", (90., 30.)),
            box_x: crate::parse_f32_list(config.get("SongSelect_Box_Chara_X"), &[434., 846.]),
            box_y: crate::parse_f32_list(config.get("SongSelect_Box_Chara_Y"), &[360., 360.]),
            box_move: crate::parse_f32_single(config.get("SongSelect_Box_Chara_Move"), 114.),
            branch_offset: pair("SongSelect_Branch_Offset", (6., 6.)),
            branch_text_offset: pair("SongSelect_Branch_Text_Offset", (276., 6.)),
            info_positions: [
                pair("SongSelect_Explicit", (0., 0.)),
                pair("SongSelect_Movie", (0., 0.)),
            ],
        }
    }
    pub fn folder(
        &self,
        frame: &mut Frame,
        key: &str,
        gs: f32,
        progress: f32,
        counter: Option<i32>,
    ) {
        if key.parse::<i32>().is_ok_and(|n| n < 0) {
            return;
        }
        let Some(texture) = self
            .box_characters
            .get(key)
            .or_else(|| self.box_characters.get("0"))
        else {
            return;
        };
        let alpha = counter
            .map_or(progress, |n| {
                if n <= 1200 {
                    1.
                } else if n <= 1620 {
                    1. - (n - 1200) as f32 / 100.
                } else if n >= 2000 {
                    (n - 2000) as f32 / 100.
                } else {
                    0.
                }
            })
            .clamp(0., 1.);
        let w = texture.width / 2;
        for i in 0..2 {
            let direction = if i == 0 { -1. } else { 1. };
            let x = self.box_x.get(i).copied().unwrap_or(0.) + direction * progress * self.box_move;
            let y = self.box_y.get(i).copied().unwrap_or(0.);
            texture.blit_with_opacity(
                frame,
                i * w,
                0,
                w,
                texture.height,
                (x - w as f32 / 2.) * gs,
                (y - texture.height as f32 / 2.) * gs,
                w as f32 * gs,
                texture.height as f32 * gs,
                alpha,
            );
        }
    }
    pub fn favorite(&self, frame: &mut Frame, bar: (f32, f32), gs: f32, scale: f32) {
        if let Some(texture) = self.texture("Favorite") {
            let w = texture.width as f32 * scale;
            let h = texture.height as f32 * scale;
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                (bar.0 + self.favorite_offset.0 - w / 2.) * gs,
                (bar.1 + self.favorite_offset.1 - h / 2.) * gs,
                w * gs,
                h * gs,
            );
        }
    }
    pub fn big_level(
        &self,
        frame: &mut Frame,
        value: i32,
        course: usize,
        icon: Option<u8>,
        bar: (f32, f32),
        gs: f32,
    ) {
        if value < 0 {
            return;
        }
        let Some(texture) = self.texture("Level_Number_Big") else {
            return;
        };
        let w = texture.width / 10;
        if w == 0 {
            return;
        }
        let mut digits = [0; 20];
        let count = tja_render::decimal_digits(value as u64, &mut digits);
        let expand = 1. / (1. + 0.25 * (count.saturating_sub(1)) as f32);
        let mut right = f32::NEG_INFINITY;
        let mut final_y = bar.1 + self.level_offset.1;
        for (i, digit) in digits[..count].iter().rev().enumerate() {
            let offset = i as f32 - count as f32 / 2.;
            let x =
                bar.0 + self.level_offset.0 - self.level_interval.0 * offset * self.level_big_ratio;
            let y = bar.1 + self.level_offset.1 - self.level_interval.1 * offset;
            right = right.max(x + w as f32 * expand);
            final_y = y;
            for (sheet, color) in [
                (Some(texture), 0xffffffff),
                (self.texture("Level_Number_Big_Colored"), self.color(course)),
            ] {
                if let Some(sheet) = sheet {
                    sheet.blit_tinted(
                        frame,
                        *digit as usize * w,
                        0,
                        w.min(sheet.width.saturating_sub(*digit as usize * w)),
                        texture.height.min(sheet.height),
                        x * gs,
                        y * gs,
                        w as f32 * gs * expand,
                        texture.height as f32 * gs,
                        color,
                    );
                }
            }
        }
        self.level_icon(
            frame,
            "Level_Number_Big_Icon",
            icon,
            right.trunc(),
            final_y.trunc(),
            gs,
        );
    }
    pub fn configure_options(&mut self, options: &crate::play_options::PlayOptions) {
        if let Some(mods) = self.mods.as_mut() {
            mods.configure(options);
        }
    }
    pub fn draw_mods(&self, frame: &mut Frame, gs: f32) {
        if let Some(mods) = &self.mods {
            mods.draw_menu(frame, self.mod_position, gs);
        }
    }
    pub fn search_difficulty(&self, frame: &mut Frame, gs: f32, state: [i32; 3]) {
        if let Some(texture) = self.texture("Search/Search_Window") {
            Self::draw(texture, frame, (0., 0.), gs, 1.);
        }
        for row in 0..=state[2].clamp(0, 1) as usize {
            let x = self.search_x.get(row).copied().unwrap_or(640.);
            let y = self
                .search_y
                .get(row)
                .copied()
                .unwrap_or(320. + 100. * row as f32);
            if let Some(texture) = self.texture(if row == state[2] as usize {
                "Search/Search_Arrow_Glow"
            } else {
                "Search/Search_Arrow"
            }) {
                Self::draw(
                    texture,
                    frame,
                    (
                        x - texture.width as f32 / 2.,
                        y - texture.height as f32 / 2.,
                    ),
                    gs,
                    1.,
                );
            }
            let texture = if row == 0 {
                self.difficulty_symbols.as_ref()
            } else {
                self.texture("Level_Icons")
            };
            if let Some(texture) = texture {
                let cell = texture.height;
                let index = state[row].max(0) as usize;
                let cells = if row == 0 && index == 3 { 2 } else { 1 };
                let w = (cell * cells).min(texture.width.saturating_sub(index * cell));
                if w > 0 {
                    texture.blit(
                        frame,
                        index * cell,
                        0,
                        w,
                        cell,
                        (x - w as f32 / 2.) * gs,
                        (y - cell as f32 / 2.) * gs,
                        w as f32 * gs,
                        cell as f32 * gs,
                    );
                }
            }
        }
    }
    pub fn texture(&self, name: &str) -> Option<&Texture> {
        self.textures.get(name)
    }
    pub fn color(&self, course: usize) -> u32 {
        self.colors.get(course).copied().unwrap_or(0xffffffff)
    }
    fn draw(texture: &Texture, frame: &mut Frame, position: (f32, f32), gs: f32, alpha: f32) {
        texture.blit_with_opacity(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            position.0 * gs,
            position.1 * gs,
            texture.width as f32 * gs,
            texture.height as f32 * gs,
            alpha,
        );
    }
    pub fn branch(&self, frame: &mut Frame, position: (f32, f32), gs: f32, text: bool, alpha: f32) {
        let name = if text { "Branch_Text" } else { "Branch" };
        let offset = if text {
            self.branch_text_offset
        } else {
            self.branch_offset
        };
        if let Some(texture) = self.texture(name) {
            Self::draw(
                texture,
                frame,
                (position.0 + offset.0, position.1 + offset.1),
                gs,
                alpha,
            );
        }
    }
    pub fn info(&self, frame: &mut Frame, gs: f32, metadata: &tja_core::model::SongMetadata) {
        for (i, (name, enabled)) in [("Explicit", metadata.explicit), ("Movie", metadata.movie)]
            .into_iter()
            .enumerate()
        {
            if enabled {
                if let Some(texture) = self.texture(name) {
                    Self::draw(texture, frame, self.info_positions[i], gs, 1.);
                }
            }
        }
    }
    pub fn level_icon(
        &self,
        frame: &mut Frame,
        name: &str,
        icon: Option<u8>,
        right: f32,
        y: f32,
        gs: f32,
    ) {
        let Some(icon) = icon.filter(|i| *i == 0 || *i == 2) else {
            return;
        };
        let Some(texture) = self.texture(name) else {
            return;
        };
        let w = texture.width / 3;
        if w > 0 {
            texture.blit(
                frame,
                icon as usize * w,
                0,
                w,
                texture.height,
                (right - w as f32) * gs,
                y * gs,
                w as f32 * gs,
                texture.height as f32 * gs,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nijiiro_branch_uses_the_original_asset_and_opentaiko_card_offset() {
        for name in ["jpn-nijiiro", "akira-nijiiro"] {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/src/main/assets/skins")
                .join(name);
            if !root.is_dir() {
                eprintln!("skip: {name} skin is not present");
                continue;
            }
            let config = SkinConfig::load(&root).unwrap();
            let menu = MenuAssets::load(&root, &config);
            let texture =
                texture::from_file(&root.join("Graphics/3_SongSelect/Branch.png")).unwrap();
            assert_eq!((texture.width, texture.height), (44, 184));
            let mut actual = vec![0; 1280 * 720];
            menu.branch(
                &mut Frame::new(&mut actual, 1280, 720),
                (400., 228.),
                1.,
                false,
                1.,
            );
            let mut expected = vec![0; 1280 * 720];
            // CActSelect曲リスト: Frame_Score[displayingDiff] + Branch_Offset.
            texture.blit(
                &mut Frame::new(&mut expected, 1280, 720),
                0,
                0,
                44,
                184,
                406.,
                234.,
                44.,
                184.,
            );
            assert_eq!(
                actual, expected,
                "{name}: the vertical label belongs to the skin itself"
            );
        }
    }
}
