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
}

fn tick(elapsed_ms: f64) -> usize {
    if elapsed_ms.is_finite() {
        (elapsed_ms.max(0.0) / 22.0).floor() as usize
    } else {
        0
    }
}

impl MenuCharacter {
    pub fn load(root: &Path, config: &SkinConfig) -> Option<Self> {
        if config.format() != SkinFormat::OpenTaiko05 {
            return None;
        }
        let root = root.join("Graphics/3_SongSelect/Donchan");
        let frames = ["Loop", "Select", "Start"].map(|name| load_numbered_frames(&root.join(name)));
        if frames.iter().any(Vec::is_empty) {
            return None;
        }
        Some(Self { frames })
    }

    pub fn frame_at(&self, loop_elapsed_ms: f64, cue: MenuCharacterCue) -> (usize, usize) {
        match cue {
            // CStage選曲 checks IsNotEnded before drawing Select; its last
            // counter value returns to the uninterrupted normal loop.
            MenuCharacterCue::Select { elapsed_ms }
                if tick(elapsed_ms) < self.frames[1].len() - 1 =>
            {
                (1, tick(elapsed_ms))
            }
            // Jump counter zero still shows Loop; 17 is held during decide.
            MenuCharacterCue::Jump { elapsed_ms } if tick(elapsed_ms) > 0 => {
                (2, tick(elapsed_ms).min(self.frames[2].len() - 1))
            }
            _ => (0, tick(loop_elapsed_ms) % self.frames[0].len()),
        }
    }

    pub fn draw(&self, frame: &mut Frame, gs: f32, loop_elapsed_ms: f64, cue: MenuCharacterCue) {
        let (strip, index) = self.frame_at(loop_elapsed_ms, cue);
        let texture = &self.frames[strip][index];
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            0.0,
            330.0 * gs,
            texture.width as f32 * gs,
            texture.height as f32 * gs,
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
        }
    }
    #[test]
    fn legacy_menu_counter_keeps_integer_1000_div_45_timing_and_priority() {
        let actor = actor();
        assert_eq!(actor.frame_at(21.0, MenuCharacterCue::Loop), (0, 0));
        assert_eq!(actor.frame_at(22.0, MenuCharacterCue::Loop), (0, 1));
        assert_eq!(actor.frame_at(1078.0, MenuCharacterCue::Loop), (0, 0));
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Select { elapsed_ms: 0.0 }),
            (1, 0)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Select { elapsed_ms: 1011.0 }),
            (1, 45)
        );
        assert_eq!(
            actor.frame_at(1012.0, MenuCharacterCue::Select { elapsed_ms: 1012.0 }),
            (0, 46)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Jump { elapsed_ms: 0.0 }),
            (0, 36)
        );
        assert_eq!(
            actor.frame_at(800.0, MenuCharacterCue::Jump { elapsed_ms: 22.0 }),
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
        actor.draw(&mut frame, 1.0, 0.0, MenuCharacterCue::Loop);
        assert_eq!(frame.pixels[330 * 1280], 0xFFFFFFFF);
        assert_eq!(frame.pixels[329 * 1280], 0);
    }
    #[test]
    fn bundled_legacy_menu_assets_are_used_without_entry_images() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let actor = MenuCharacter::load(&root, &config).unwrap();
        assert_eq!(actor.frames.map(|strip| strip.len()), [49, 47, 18]);
        let simple =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        assert!(MenuCharacter::load(&simple, &SkinConfig::load(&simple).unwrap()).is_none());
    }
}
