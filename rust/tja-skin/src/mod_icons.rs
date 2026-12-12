//! OpenTaiko ModIcons' eight slots, with optional per-skin bitmaps.
use crate::{config::SkinConfig, play_options::PlayOptions, texture};
use std::{collections::HashMap, path::Path};
use tja_render::{Frame, Texture};

pub struct ModIcons {
    textures: HashMap<String, Texture>,
    offsets: [(f32, f32); 8],
    menu_offsets: [(f32, f32); 8],
    selected: [String; 8],
}
impl ModIcons {
    pub fn load(root: &Path, config: &SkinConfig) -> Self {
        let mut names: Vec<String> = [
            "Doron", "Stealth", "Mirror", "Super", "Hyper", "Random", "Auto", "Just", "Safe",
            "None",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        for (folder, count) in [("HS", 14), ("Timing", 5), ("SongSpeed", 2), ("Fun", 3)] {
            names.extend((0..count).map(|n| format!("{folder}/{n}")));
        }
        let textures = names
            .into_iter()
            .filter_map(|name| {
                texture::from_file(&root.join(format!("Graphics/5_Game/21_ModIcons/{name}.png")))
                    .ok()
                    .map(|texture| (name, texture))
            })
            .collect();
        let x = crate::parse_f32_list(
            config.get("ModIcons_OffsetX"),
            &[0., 30., 60., 90., 0., 30., 60., 90.],
        );
        let y = crate::parse_f32_list(
            config.get("ModIcons_OffsetY"),
            &[0., 0., 0., 0., 30., 30., 30., 30.],
        );
        let mx = crate::parse_f32_list(
            config.get("ModIcons_OffsetX_Menu"),
            &[0., 30., 60., 90., 120., 150., 180., 210.],
        );
        let my = crate::parse_f32_list(config.get("ModIcons_OffsetY_Menu"), &[0.; 8]);
        Self {
            textures,
            menu_offsets: std::array::from_fn(|i| {
                (
                    mx.get(i).copied().unwrap_or(0.),
                    my.get(i).copied().unwrap_or(0.),
                )
            }),
            offsets: std::array::from_fn(|i| {
                (
                    x.get(i).copied().unwrap_or(0.),
                    y.get(i).copied().unwrap_or(0.),
                )
            }),
            selected: std::array::from_fn(|_| "None".into()),
        }
    }
    pub fn configure(&mut self, options: &PlayOptions) {
        let v = options.values;
        self.selected = std::array::from_fn(|_| "None".into());
        if v[0] >= 2 {
            self.selected[0] = format!("HS/{}", v[0] - 2);
        }
        self.selected[1] = match v[1] {
            1 => "Doron",
            2 => "Stealth",
            _ => "None",
        }
        .into();
        self.selected[2] = match (v[2], v[3]) {
            (1, 0) => "Mirror",
            (_, 1) => "Random",
            (0, 2) => "Super",
            (1, 2) => "Hyper",
            _ => "None",
        }
        .into();
        if v[11] > 0 {
            self.selected[3] = format!("Fun/{}", v[11]);
        }
        self.selected[4] = match v[5] {
            1 => "Just",
            2 => "Safe",
            _ => "None",
        }
        .into();
        if v[4] != 2 {
            self.selected[5] = format!("Timing/{}", v[4]);
        }
        if v[9] != 5 {
            self.selected[6] = format!("SongSpeed/{}", usize::from(v[9] > 5));
        }
        if v[8] != 0 {
            self.selected[7] = "Auto".into();
        }
    }
    pub fn draw(&self, frame: &mut Frame, position: (f32, f32), scale: f32, auto: bool) {
        self.draw_at(frame, position, scale, auto, false);
    }
    pub fn draw_menu(&self, frame: &mut Frame, position: (f32, f32), scale: f32) {
        self.draw_at(frame, position, scale, false, true);
    }
    pub fn draw_result(&self, frame: &mut Frame, position: (f32, f32), scale: f32, auto: bool) {
        self.draw_at(frame, position, scale, auto, true);
    }
    fn draw_at(&self, frame: &mut Frame, position: (f32, f32), scale: f32, auto: bool, menu: bool) {
        for i in 0..8 {
            let name = if i == 7 && auto {
                "Auto"
            } else {
                &self.selected[i]
            };
            if menu && name == "None" {
                continue;
            }
            let Some(texture) = self.textures.get(name) else {
                continue;
            };
            let (dx, dy) = if menu {
                self.menu_offsets[i]
            } else {
                self.offsets[i]
            };
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                (position.0 + dx) * scale,
                (position.1 + dy) * scale,
                texture.width as f32 * scale,
                texture.height as f32 * scale,
            );
        }
    }
}
