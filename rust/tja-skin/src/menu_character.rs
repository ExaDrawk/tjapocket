//! v0.5.2.1 CStage選曲 Donchan, normal 1P (not the entry screen).
use crate::{
    config::{SkinConfig, SkinFormat},
    load_numbered_frames,
};
use std::path::Path;
use tja_render::{Frame, Texture};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MenuCharacterCue {
    #[default]
    Loop,
    Select {
        elapsed_ms: f64,
    },
    Jump {
        elapsed_ms: f64,
    },
}

pub(crate) struct MenuCharacter {
    frames: [Vec<Texture>; 3],
    offset: (f32, f32),
    resolution: (f32, f32),
    duration_ms: [f64; 3],
    bounds: Option<(u32, u32, u32, u32)>,
}

fn tick(elapsed_ms: f64, duration_ms: f64, frame_count: usize) -> usize {
    if frame_count == 0 {
        return 0;
    }
    if elapsed_ms.is_finite() {
        (elapsed_ms.max(0.0) / (duration_ms / frame_count as f64).max(f64::EPSILON)).floor()
            as usize
    } else {
        0
    }
}

impl MenuCharacter {
    pub fn load(root: &Path, config: &SkinConfig) -> Option<Self> {
        let skin_root = root;
        let legacy = config.character_format(root) == SkinFormat::OpenTaiko05;
        let frames = if !legacy {
            let root = config.character_directory(root);
            [
                ("Menu_Loop", "Normal"),
                ("Menu_Select", "10combo"),
                ("Menu_Start", "10combo"),
            ]
            .map(|(dedicated, substitute)| {
                let frames = load_numbered_frames(&root.join(dedicated));
                if frames.is_empty() {
                    load_numbered_frames(&root.join(substitute))
                } else {
                    frames
                }
            })
        } else {
            let root = config
                .character_skin_directory(skin_root)
                .join("Graphics/3_SongSelect/Donchan");
            ["Loop", "Select", "Start"].map(|name| load_numbered_frames(&root.join(name)))
        };
        if frames[0].is_empty() {
            return None;
        }
        let character = config.character_values(skin_root);
        let first = |key: &str, default: f32| {
            crate::parse_f32_list(character.get(key).map(String::as_str), &[default])
                .first()
                .copied()
                .unwrap_or(default)
        };
        let pair = |key: &str, default: (f32, f32)| {
            let values = crate::parse_f32_list(
                character.get(key).map(String::as_str),
                &[default.0, default.1],
            );
            (values[0], *values.get(1).unwrap_or(&default.1))
        };
        let duration = |key: &str| {
            if first(key, 1000.0).is_finite() {
                first(key, 1000.0).max(1.0) as f64
            } else {
                1000.0
            }
        };
        let mut duration_ms = [
            duration("Chara_Menu_Loop_AnimationDuration"),
            duration("Chara_Menu_Select_AnimationDuration"),
            duration("Chara_Menu_Start_AnimationDuration"),
        ];
        if legacy {
            // 0.5.3 drives every Donchan counter at a fixed 1000 / 45 ms per frame
            // (integer division, 22 ms: CStage選曲.cs ctDonchan_Normal and the
            // ctDonchan_Select / ctDonchan_Jump creations), with no duration config.
            for (slot, frames) in duration_ms.iter_mut().zip(frames.iter()) {
                *slot = frames.len() as f64 * 22.0;
            }
        }
        Some(Self {
            frames,
            bounds: config
                .get("Menu_Chara_Bounds")
                .map(|_| config.rect4("Menu_Chara_Bounds", (0, 0, 0, 0)))
                .filter(|r| r.2 > 0 && r.3 > 0),
            offset: pair("Menu_Offset", (0.0, 0.0)),
            resolution: pair("Chara_Resolution", (1280.0, 720.0)),
            duration_ms,
        })
    }

    pub fn frame_at(&self, loop_elapsed_ms: f64, cue: MenuCharacterCue) -> (usize, usize) {
        match cue {
            // CStage選曲 checks IsNotEnded before drawing Select; its last
            // counter value returns to the uninterrupted normal loop.
            MenuCharacterCue::Select { elapsed_ms }
                if !self.frames[1].is_empty()
                    && tick(elapsed_ms, self.duration_ms[1], self.frames[1].len())
                        < self.frames[1].len() - 1 =>
            {
                (
                    1,
                    tick(elapsed_ms, self.duration_ms[1], self.frames[1].len()),
                )
            }
            // Jump counter zero still shows Loop; 17 is held during decide.
            MenuCharacterCue::Jump { elapsed_ms }
                if !self.frames[2].is_empty()
                    && tick(elapsed_ms, self.duration_ms[2], self.frames[2].len()) > 0 =>
            {
                (
                    2,
                    tick(elapsed_ms, self.duration_ms[2], self.frames[2].len())
                        .min(self.frames[2].len() - 1),
                )
            }
            _ => (
                0,
                tick(loop_elapsed_ms, self.duration_ms[0], self.frames[0].len())
                    % self.frames[0].len(),
            ),
        }
    }

    pub fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        skin_resolution: (f32, f32),
        anchor: (f32, f32),
        loop_elapsed_ms: f64,
        cue: MenuCharacterCue,
    ) {
        let (strip, index) = self.frame_at(loop_elapsed_ms, cue);
        let texture = &self.frames[strip][index];
        if let Some(bounds) = self.bounds {
            let (x, y, w, h) = crate::fitted_actor_rect(texture, bounds, gs);
            texture.blit(frame, 0, 0, texture.width, texture.height, x, y, w, h);
            return;
        }
        let ratio_x = skin_resolution.0 / self.resolution.0.max(1.0);
        let ratio_y = skin_resolution.1 / self.resolution.1.max(1.0);
        let width = texture.width as f32 * ratio_x * gs;
        let height = texture.height as f32 * ratio_y * gs;
        let center_x = (anchor.0 + self.offset.0 * ratio_x) * gs;
        let bottom_y = (anchor.1 + self.offset.1 * ratio_y) * gs;
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            center_x - width / 2.0,
            bottom_y - height,
            width,
            height,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actor() -> MenuCharacter {
        MenuCharacter {
            frames: [49, 47, 18].map(|count| {
                (0..count)
                    .map(|_| Texture::solid(1, 1, 0xFFFFFFFF))
                    .collect()
            }),
            offset: (0.0, 0.0),
            resolution: (1280.0, 720.0),
            duration_ms: [1000.0; 3],
            bounds: None,
        }
    }
    #[test]
    fn global_actors_use_source_substitutes_when_menu_art_is_missing() {
        let root = std::env::temp_dir().join(format!("global-menu-{}", std::process::id()));
        let skin = root.join("System/Test");
        let chara = root.join("Global/Characters/Hero");
        std::fs::create_dir_all(&skin).unwrap();
        std::fs::create_dir_all(&chara).unwrap();
        std::fs::write(skin.join("SkinConfig.ini"), "Resolution=1280,720\n").unwrap();
        std::fs::write(chara.join("CharaConfig.txt"), "Chara_Resolution=1280,720\n").unwrap();
        for (folder, count) in [("Normal", 2), ("10combo", 3)] {
            std::fs::create_dir_all(chara.join(folder)).unwrap();
            for index in 0..count {
                let file =
                    std::fs::File::create(chara.join(folder).join(format!("{index}.png"))).unwrap();
                let mut encoder = png::Encoder::new(file, 1, 1);
                encoder.set_color(png::ColorType::Rgba);
                encoder
                    .write_header()
                    .unwrap()
                    .write_image_data(&[255, 0, 0, 255])
                    .unwrap();
            }
        }
        let config = SkinConfig::load(&skin).unwrap();
        let actor = MenuCharacter::load(&skin, &config).unwrap();
        assert_eq!(actor.frames.map(|frames| frames.len()), [2, 3, 3]);
        std::fs::remove_dir_all(chara.join("10combo")).unwrap();
        let actor = MenuCharacter::load(&skin, &config).unwrap();
        assert_eq!(
            actor
                .frame_at(500.0, MenuCharacterCue::Select { elapsed_ms: 50.0 })
                .0,
            0
        );
        assert_eq!(
            actor
                .frame_at(500.0, MenuCharacterCue::Jump { elapsed_ms: 50.0 })
                .0,
            0
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn menu_counter_uses_configured_duration_and_transition_priority() {
        let actor = actor();
        assert_eq!(actor.frame_at(0.0, MenuCharacterCue::Loop), (0, 0));
        assert_eq!(actor.frame_at(21.0, MenuCharacterCue::Loop), (0, 1));
        assert_eq!(actor.frame_at(1000.0, MenuCharacterCue::Loop), (0, 0));
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Select { elapsed_ms: 0.0 }),
            (1, 0)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Select { elapsed_ms: 950.0 }),
            (1, 44)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Select { elapsed_ms: 1000.0 }),
            (0, 39)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Jump { elapsed_ms: 0.0 }),
            (0, 39)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Jump { elapsed_ms: 56.0 }),
            (2, 1)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Jump { elapsed_ms: 3580.0 }),
            (2, 17)
        );
    }
    #[test]
    fn origin_stays_in_authored_space_and_invalid_time_never_indexes_outside_strip() {
        let actor = actor();
        assert_eq!(actor.frame_at(f64::NAN, MenuCharacterCue::Loop), (0, 0));
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        actor.draw(
            &mut frame,
            1.0,
            actor.resolution,
            (0.5, 331.0),
            0.0,
            MenuCharacterCue::Loop,
        );
        assert_eq!(frame.pixels[330 * 1280], 0xFFFFFFFF);
        assert_eq!(frame.pixels[329 * 1280], 0);
    }
    #[test]
    fn bundled_legacy_menu_assets_are_used_without_entry_images() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        if !root.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let config = SkinConfig::load(&root).unwrap();
        let actor = MenuCharacter::load(&root, &config).unwrap();
        assert_eq!(
            [
                actor.frames[0].len(),
                actor.frames[1].len(),
                actor.frames[2].len()
            ],
            [49, 47, 18]
        );
        // 0.5.3 runs every Donchan counter at 1000 / 45 = 22 ms per frame:
        // the 49-frame loop wraps at 1078 ms, not at a configured duration.
        assert_eq!(actor.frame_at(21.0, MenuCharacterCue::Loop), (0, 0));
        assert_eq!(actor.frame_at(22.0, MenuCharacterCue::Loop), (0, 1));
        assert_eq!(actor.frame_at(1077.0, MenuCharacterCue::Loop), (0, 48));
        assert_eq!(actor.frame_at(1078.0, MenuCharacterCue::Loop), (0, 0));
        assert_eq!(
            actor.frame_at(1077.0, MenuCharacterCue::Select { elapsed_ms: 990.0 }),
            (1, 45)
        );
        assert_eq!(
            actor.frame_at(1077.0, MenuCharacterCue::Jump { elapsed_ms: 22.0 }),
            (2, 1)
        );
        assert_eq!(
            actor.frame_at(1077.0, MenuCharacterCue::Jump { elapsed_ms: 21.0 }),
            (0, 48)
        );
        let simple =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        assert!(MenuCharacter::load(&simple, &SkinConfig::load(&simple).unwrap()).is_none());
    }

    #[test]
    fn optional_bounds_fit_wide_and_tall_external_actors() {
        for (w, h) in [(400, 100), (100, 400)] {
            let mut actor = actor();
            actor.frames[0] = vec![Texture::solid(w, h, 0xFFFFFFFF)];
            actor.bounds = Some((20, 30, 120, 80));
            let mut pixels = vec![0; 200 * 150];
            actor.draw(
                &mut Frame::new(&mut pixels, 200, 150),
                1.0,
                actor.resolution,
                (999.0, 999.0),
                0.0,
                MenuCharacterCue::Loop,
            );
            let painted: Vec<_> = pixels
                .iter()
                .enumerate()
                .filter(|(_, p)| **p != 0)
                .map(|(i, _)| (i % 200, i / 200))
                .collect();
            assert!(!painted.is_empty());
            assert!(painted
                .iter()
                .all(|&(x, y)| (20..140).contains(&x) && (30..110).contains(&y)));
            assert_eq!(painted.iter().map(|p| p.1).max(), Some(109));
        }
    }
}
