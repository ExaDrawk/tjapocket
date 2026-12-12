//! The 1P gameplay character of a 0.7 skin, drawn by the character's CharaScript (CActImplCharacter ->
//! CCharacterController -> CCharacterLua). The skin decides the animation and where it is drawn
//! (`tja_skin::GameplayCharaHost`, `tja_skin::CharaPlace`); this host runs it in the folder's script.
//!
//! The theme is the skin's logical resolution scaled by the frame's `gs`, so the script's offsets and scale (which
//! follow `THEME:GetResolution`, CharaScript.lua:412-426) land where they do on the skin's own frame, and each position
//! is the skin's own key scaled the same way (CActImplCharacter.cs:430-431, 485-495, 507-508).

use std::path::Path;
use std::rc::Rc;

use tja_lua::api::character_script::{PerformanceCharacter, Play};
use tja_lua::{Env, World};
use tja_render::Frame;
use tja_skin::config::{SkinConfig, SkinFormat};
use tja_skin::{CharaPlace, CharaPlay, GameplayCharaHost};

/// One place's draw position (logical pixels) and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub position: (f32, f32),
    pub scale: f32,
}

/// The skin's 1P placements for each place the character is drawn at. The defaults are CSkin.cs:6947-6963 where the
/// skin says nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placements {
    pub stage: Placement,
    pub balloon: Placement,
    pub kusudama: Placement,
}

impl Placements {
    /// Reads the keys through `get` (the skin's values, first player's entry for the lists).
    pub fn from_values(get: impl Fn(&str) -> Option<String>) -> Self {
        let first = |key: &str| {
            get(key).and_then(|value| {
                value
                    .split(',')
                    .next()
                    .and_then(|v| v.trim().parse::<f32>().ok())
            })
        };
        let scale = |key: &str| get(key).and_then(|value| value.trim().parse::<f32>().ok());
        Self {
            stage: Placement {
                position: (
                    first("Game_Chara_X").unwrap_or(0.0),
                    first("Game_Chara_Y").unwrap_or(0.0),
                ),
                scale: scale("Game_Chara_Scale").unwrap_or(0.8),
            },
            balloon: Placement {
                position: (
                    first("Game_Chara_Balloon_X").unwrap_or(240.0),
                    first("Game_Chara_Balloon_Y").unwrap_or(0.0),
                ),
                scale: scale("Game_Chara_Balloon_Scale").unwrap_or(0.8),
            },
            kusudama: Placement {
                position: (
                    first("Game_Chara_Kusudama_X").unwrap_or(240.0),
                    first("Game_Chara_Kusudama_Y").unwrap_or(0.0),
                ),
                scale: scale("Game_Chara_Kusudama_Scale").unwrap_or(0.96),
            },
        }
    }

    /// The position and scale of `place`; a kusudama's offset moves its base position (CActImplCharacter.cs:528).
    pub fn of(&self, place: CharaPlace) -> Placement {
        match place {
            CharaPlace::Stage => self.stage,
            CharaPlace::Balloon => self.balloon,
            CharaPlace::Kusudama { offset } => Placement {
                position: (
                    self.kusudama.position.0 + offset.0,
                    self.kusudama.position.1 + offset.1,
                ),
                scale: self.kusudama.scale,
            },
        }
    }
}

pub struct PerformanceCharaHost {
    world: Rc<World>,
    character: PerformanceCharacter,
    placements: Placements,
    /// The skin's logical resolution (`Resolution`).
    logical: (f32, f32),
}

/// The host moved with its skin between the JNI threads. The session's lock serialises every use of its `Rc` state.
pub struct SendCharaHost(PerformanceCharaHost);

// SAFETY: the host is only touched through its skin, which the session owns behind its lock, so its `Rc`s and the
// Lua state are never used from two threads at once (the same rule as `SendScreen` in jni_lua_result.rs).
unsafe impl Send for SendCharaHost {}

impl GameplayCharaHost for SendCharaHost {
    fn available(&self, animation: &str) -> bool {
        self.0.available(animation)
    }

    fn play(&mut self, frame: &mut Frame, play: CharaPlay) -> bool {
        self.0.play(frame, play)
    }
}

impl PerformanceCharaHost {
    /// The host for the skin at `skin_dir` when the skin is the 0.7 layout; `None` keeps the legacy draw
    /// (the 0.5 layout, which reads its own character sheets).
    pub fn for_skin(skin_dir: &Path, logical: (f32, f32)) -> Option<SendCharaHost> {
        let config = SkinConfig::load(skin_dir).ok()?;
        if config.format() != SkinFormat::Current {
            return None;
        }
        let own_dir = config.character_directory(skin_dir);
        let own_folder = own_dir.file_name()?.to_string_lossy().into_owned();
        // the content root holds Global (the default CharaScript.lua and the characters) beside System
        let content = skin_dir.parent()?.parent()?;
        let mut env = Env::new(skin_dir.to_path_buf());
        env.global_dir = Some(content.join("Global"));
        env.resolution = (logical.0.round() as u32, logical.1.round() as u32);
        // a spot mounted to a virtual slot or another save draws that slot's character (CVirtualSlotManager.cs:137-150);
        // a folder without art draws nothing, as its CharaScript has no animations
        let (folder, folder_dir) = match tja_lua::api::virtual_slots::published_character(0) {
            Some(mounted) => {
                let dir = tja_lua::api::character::character_dir(&env, &mounted)
                    .unwrap_or_else(|| content.join("Global").join("Characters").join(&mounted));
                (mounted, dir)
            }
            None => (own_folder, own_dir),
        };
        let world = World::new(env);
        let character = PerformanceCharacter::open(&world, &folder, &folder_dir);
        let placements =
            Placements::from_values(|key| config.get(key).map(|value| value.to_string()));
        Some(SendCharaHost(PerformanceCharaHost {
            world,
            character,
            placements,
            logical,
        }))
    }
}

impl PerformanceCharaHost {
    fn available(&self, animation: &str) -> bool {
        self.character.available(animation)
    }

    fn play(&mut self, frame: &mut Frame, play: CharaPlay) -> bool {
        // the script scales by THEME:GetResolution (the skin's logical size times gs), so position follows gs too
        self.world.env_mut().resolution = (
            (self.logical.0 * play.gs).round() as u32,
            (self.logical.1 * play.gs).round() as u32,
        );
        let placed = self.placements.of(play.place);
        let (x, y) = (placed.position.0 * play.gs, placed.position.1 * play.gs);
        let character = &self.character;
        self.world.scope_frame(frame, || {
            character.play(&Play {
                animation: play.animation,
                looping: play.looping,
                action: play.action,
                reset_counter: play.reset_counter,
                beat_ms: play.beat_ms,
                delta_ms: play.delta_ms,
                x,
                y,
                scale: placed.scale,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn each_place_reads_its_own_skin_keys() {
        let placements = Placements::from_values(values(&[
            ("Game_Chara_X", "250,250"),
            ("Game_Chara_Y", "276,1080"),
            ("Game_Chara_Scale", "0.8"),
            ("Game_Chara_Balloon_X", "300,300"),
            ("Game_Chara_Balloon_Y", "120,400"),
            ("Game_Chara_Balloon_Scale", "0.5"),
            ("Game_Chara_Kusudama_X", "410,410"),
            ("Game_Chara_Kusudama_Y", "60,60"),
            ("Game_Chara_Kusudama_Scale", "0.9"),
        ]));
        assert_eq!(
            placements.of(CharaPlace::Stage),
            Placement {
                position: (250.0, 276.0),
                scale: 0.8
            }
        );
        assert_eq!(
            placements.of(CharaPlace::Balloon),
            Placement {
                position: (300.0, 120.0),
                scale: 0.5
            }
        );
        assert_eq!(
            placements.of(CharaPlace::Kusudama { offset: (0.0, 0.0) }),
            Placement {
                position: (410.0, 60.0),
                scale: 0.9
            }
        );
    }

    #[test]
    fn a_kusudama_offset_moves_its_base_position_and_keeps_its_scale() {
        let placements = Placements::from_values(|_| None);
        let placed = placements.of(CharaPlace::Kusudama {
            offset: (-640.0, -360.0),
        });
        assert_eq!(
            placed,
            Placement {
                position: (-400.0, -360.0),
                scale: 0.96
            }
        );
    }

    #[test]
    fn missing_keys_take_the_source_defaults() {
        // CSkin.cs:6953-6964: Balloon X 240, Y 0, scale 0.8; Kusudama X 240, Y 0, scale 0.96
        let placements = Placements::from_values(|_| None);
        assert_eq!(
            placements.balloon,
            Placement {
                position: (240.0, 0.0),
                scale: 0.8
            }
        );
        assert_eq!(
            placements.kusudama,
            Placement {
                position: (240.0, 0.0),
                scale: 0.96
            }
        );
    }
}
