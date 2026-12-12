//! CActImplRunner's optional, bounded 1P foreground strip.
use crate::{static_gameplay_sprite, texture, GameplaySpriteDraw, GameplaySpriteTexture};
use std::path::Path;
use tja_render::Texture;
pub struct Runner {
    pub texture: Texture,
    pub timer_ms: f32,
    pub width: f32,
    size: (usize, usize),
    patterns: usize,
    types: usize,
    start: (f32, f32),
}
impl Runner {
    pub fn load(root: &Path, set: Option<&str>, width: f32) -> Option<Self> {
        let directory = root.join("Graphics/5_Game/16_Runner").join(set?);
        let texture = texture::from_file(&directory.join("Runner.png")).ok()?;
        let config = crate::read_kv_ini(&directory.join("RunnerConfig.txt"));
        let get = |key: &str| config.get(key).map(String::as_str);
        let size = crate::parse_f32_list(get("Game_Runner_Size"), &[60., 125.]);
        let x = crate::parse_f32_list(get("Game_Runner_StartPoint_X"), &[175., 175.]);
        let y = crate::parse_f32_list(get("Game_Runner_StartPoint_Y"), &[40., 560.]);
        let size = (
            size.first().copied().unwrap_or(60.).max(1.) as usize,
            size.get(1).copied().unwrap_or(125.).max(1.) as usize,
        );
        Some(Self {
            patterns: (crate::parse_f32_single(get("Game_Runner_Ptn"), 48.).max(1.) as usize)
                .min(texture.width / size.0),
            types: (crate::parse_f32_single(get("Game_Runner_Type"), 4.).max(1.) as usize)
                .min((texture.height / size.1).saturating_sub(1)),
            timer_ms: crate::parse_f32_single(get("Game_Runner_Timer"), 16.).max(1.),
            width,
            size,
            start: (
                x.first().copied().unwrap_or(175.),
                y.first().copied().unwrap_or(40.),
            ),
            texture,
        })
    }
    pub fn visit(
        &self,
        cues: &[tja_render::RunnerDraw],
        gs: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if self.patterns == 0 || self.types == 0 {
            return true;
        }
        for cue in cues {
            if cue.x > self.width || cue.elapsed_ms >= self.width * self.timer_ms {
                continue;
            }
            let pattern = (cue.x.max(0.) / (self.width / self.patterns as f32)).floor() as usize;
            if pattern >= self.patterns {
                continue;
            }
            let row = if cue.miss {
                0
            } else {
                1 + cue.seed as usize % self.types
            };
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::Runner,
                (
                    pattern * self.size.0,
                    row * self.size.1,
                    self.size.0,
                    self.size.1,
                ),
                (
                    (self.start.0 + cue.x).trunc() * gs,
                    self.start.1 * gs,
                    self.size.0 as f32 * gs,
                    self.size.1 as f32 * gs,
                ),
                1.,
            )) {
                return false;
            }
        }
        true
    }
}
