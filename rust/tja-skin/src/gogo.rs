//! CActImplLaneTaiko's judge fire and GoGoSplash, sampled without allocations.
use crate::{
    parse_f32_list, static_gameplay_sprite, texture, GameplaySpriteDraw, GameplaySpriteTexture,
    SkinConfig,
};
use std::path::Path;
use tja_render::{GogoEffectDraw, Texture};

pub(crate) struct GogoEffects {
    pub fire: Option<Texture>,
    pub splash: Option<Texture>,
    fire_blend: tja_render::BlendMode,
    splash_blend: tja_render::BlendMode,
    fire_position: (f32, f32),
    splash_cell: (usize, usize),
    splash_count: usize,
    splash_interval_ms: f64,
    splash_positions: Vec<(f32, f32)>,
    rotate: bool,
}

impl GogoEffects {
    pub fn load(dir: &Path, config: &SkinConfig) -> Self {
        let base = dir.join("Graphics/5_Game/10_Effects");
        let shape = parse_f32_list(config.get("Game_Effect_GoGoSplash"), &[300.0, 400.0, 30.0]);
        let xs = parse_f32_list(
            config.get("Game_Effect_GoGoSplash_X"),
            &[120.0, 300.0, 520.0, 760.0, 980.0, 1160.0],
        );
        let ys = parse_f32_list(
            config.get("Game_Effect_GoGoSplash_Y"),
            &[740.0, 730.0, 720.0, 720.0, 730.0, 740.0],
        );
        let first = |key, default| {
            parse_f32_list(config.get(key), &[default])
                .first()
                .copied()
                .unwrap_or(default)
        };
        Self {
            fire: texture::from_file(&base.join("Fire.png")).ok(),
            splash: texture::from_file(&base.join("GoGoSplash.png")).ok(),
            fire_blend: crate::configured_blend_mode(config.get("Game_Effect_Fire_AddBlend")),
            splash_blend: crate::configured_blend_mode(
                config.get("Game_Effect_GoGoSplash_AddBlend"),
            ),
            fire_position: (
                first("Game_Effect_Fire_X", 240.0),
                first("Game_Effect_Fire_Y", 71.0),
            ),
            splash_cell: (
                shape.first().copied().unwrap_or(0.0).max(0.0) as usize,
                shape.get(1).copied().unwrap_or(0.0).max(0.0) as usize,
            ),
            splash_count: shape.get(2).copied().unwrap_or(0.0).max(0.0) as usize,
            splash_interval_ms: config
                .get("Game_Effect_GoGoSplash_Timer")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(18.0),
            splash_positions: xs
                .into_iter()
                .zip(ys)
                .filter(|(x, y)| x.is_finite() && y.is_finite())
                .collect(),
            rotate: config
                .get("Game_Effect_GoGoSplash_Rotate")
                .is_none_or(|value| value == "1" || value.eq_ignore_ascii_case("true")),
        }
    }

    pub fn fire_sprite(
        &self,
        active: bool,
        cue: Option<GogoEffectDraw>,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        if !active || !gs.is_finite() || gs <= 0.0 {
            return None;
        }
        let cue = cue?;
        if !cue.elapsed_ms.is_finite()
            || cue.elapsed_ms < 0.0
            || !cue.animation_ms.is_finite()
            || cue.animation_ms < 0.0
        {
            return None;
        }
        let texture = self.fire.as_ref()?;
        let width = texture.width / 7;
        if width == 0 || texture.height == 0 {
            return None;
        }
        const SCALE: [f32; 18] = [
            0.8, 1.2, 1.7, 2.5, 2.3, 2.2, 2.0, 1.8, 1.7, 1.6, 1.6, 1.5, 1.5, 1.4, 1.3, 1.2, 1.1,
            1.0,
        ];
        let scale = SCALE[(cue.elapsed_ms / 18.0).floor().min(17.0) as usize];
        let frame = ((cue.animation_ms / 50.0).floor() % 7.0) as usize;
        let mut draw = static_gameplay_sprite(
            GameplaySpriteTexture::GogoFire,
            (frame * width, 0, width, texture.height),
            (
                (self.fire_position.0 + cue.position_offset.0 - width as f32 * (scale - 1.0) / 2.0)
                    * gs,
                (self.fire_position.1 + cue.position_offset.1
                    - texture.height as f32 * (scale - 1.0) / 2.0)
                    * gs,
                width as f32 * scale * gs,
                texture.height as f32 * scale * gs,
            ),
            1.0,
        );
        draw.blend_mode = self.fire_blend;
        Some(draw)
    }

    pub fn visit_splash(
        &self,
        cue: Option<GogoEffectDraw>,
        gs: f32,
        course: i32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if course == 5 || !gs.is_finite() || gs <= 0.0 {
            return true;
        }
        let Some(cue) = cue else {
            return true;
        };
        if !cue.elapsed_ms.is_finite() || cue.elapsed_ms < 0.0 {
            return true;
        }
        let Some(texture) = self.splash.as_ref() else {
            return true;
        };
        let (width, height) = self.splash_cell;
        if width == 0 || height == 0 || self.splash_count < 2 {
            return true;
        }
        let frame = (cue.elapsed_ms / self.splash_interval_ms).floor();
        // GoGoSplash stops before drawing its terminal counter value.
        if frame >= self.splash_count.saturating_sub(1) as f64 {
            return true;
        }
        let source_x = (frame as usize).saturating_mul(width);
        if source_x >= texture.width || height > texture.height {
            return true;
        }
        let source_width = width.min(texture.width - source_x);
        for (index, &(x, y)) in self.splash_positions.iter().enumerate() {
            let mut command = static_gameplay_sprite(
                GameplaySpriteTexture::GogoSplash,
                (source_x, 0, source_width, height),
                (
                    (x - (width / 2) as f32) * gs,
                    (y - height as f32) * gs,
                    source_width as f32 * gs,
                    height as f32 * gs,
                ),
                1.0,
            );
            // OpenTaiko's GoGoSplash texture takes Game_Effect_GoGoSplash_AddBlend (default additive).
            command.blend_mode = self.splash_blend;
            if self.rotate {
                // CTexture's GL angles are inverted in screen coordinates.
                command.rotation_degrees = if index == 0 {
                    16.0
                } else if index == 1 {
                    8.0
                } else if index + 2 == self.splash_positions.len() {
                    -8.0
                } else if index + 1 == self.splash_positions.len() {
                    -16.0
                } else {
                    0.0
                };
            }
            if !emit(command) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> GogoEffects {
        GogoEffects {
            fire: Some(Texture::solid(21, 4, 0xFFFF0000)),
            splash: Some(Texture::solid(15, 4, 0xFF00FF00)),
            fire_blend: tja_render::BlendMode::Add,
            splash_blend: tja_render::BlendMode::Add,
            fire_position: (240.0, 71.0),
            splash_cell: (3, 4),
            splash_count: 6,
            splash_interval_ms: 15.0,
            splash_positions: [80.0, 300.0, 520.0, 760.0, 980.0, 1160.0]
                .into_iter()
                .map(|x| (x, 720.0))
                .collect(),
            rotate: true,
        }
    }

    fn cue(elapsed_ms: f64, animation_ms: f64) -> Option<GogoEffectDraw> {
        Some(GogoEffectDraw {
            elapsed_ms,
            animation_ms,
            position_offset: (5.0, -3.0),
        })
    }

    #[test]
    fn fire_honors_the_source_additive_default_and_explicit_disable() {
        let root = Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        if !root.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let config = SkinConfig::load(root).unwrap();
        let mut effect = GogoEffects::load(root, &config);
        assert_eq!(
            effect
                .fire_sprite(true, cue(500.0, 0.0), 1.0)
                .unwrap()
                .blend_mode,
            tja_render::BlendMode::Add
        );
        effect.fire_blend = crate::configured_blend_mode(Some("OFF"));
        assert_eq!(
            effect
                .fire_sprite(true, cue(500.0, 0.0), 1.0)
                .unwrap()
                .blend_mode,
            tja_render::BlendMode::Normal
        );
    }

    #[test]
    fn fire_uses_all_18_entrance_steps_and_keeps_its_center_during_jpos() {
        let effect = fixture();
        let scales = [
            0.8, 1.2, 1.7, 2.5, 2.3, 2.2, 2.0, 1.8, 1.7, 1.6, 1.6, 1.5, 1.5, 1.4, 1.3, 1.2, 1.1,
            1.0,
        ];
        for (index, scale) in scales.into_iter().enumerate() {
            let command = effect
                .fire_sprite(true, cue(index as f64 * 18.0, 299.99), 2.0)
                .unwrap();
            assert_eq!(command.source, (15, 0, 3, 4));
            let (x, y, w, h) = command.destination;
            assert!((w - 6.0 * scale).abs() < 0.0001);
            assert!((h - 8.0 * scale).abs() < 0.0001);
            assert!((x + w / 2.0 - 493.0).abs() < 0.0001);
            assert!((y + h / 2.0 - 140.0).abs() < 0.0001);
        }
        assert_eq!(
            effect
                .fire_sprite(true, cue(1000.0, 300.0), 1.0)
                .unwrap()
                .source
                .0,
            18
        );
        assert_eq!(
            effect
                .fire_sprite(true, cue(1000.0, 350.0), 1.0)
                .unwrap()
                .source
                .0,
            0
        );
        assert!(effect.fire_sprite(false, cue(1000.0, 350.0), 1.0).is_none());
    }

    #[test]
    fn splash_uses_the_bottom_center_integer_anchor_rotation_and_terminal_guard() {
        let effect = fixture();
        for (time, frame) in [
            (0.0, Some(0)),
            (14.999, Some(0)),
            (15.0, Some(1)),
            (74.999, Some(4)),
            (75.0, None),
            (1000.0, None),
        ] {
            let mut commands = Vec::new();
            assert!(effect.visit_splash(cue(time, 0.0), 1.5, 3, |command| {
                commands.push(command);
                true
            }));
            let Some(frame) = frame else {
                assert!(commands.is_empty());
                continue;
            };
            assert_eq!(commands.len(), 6);
            for (index, command) in commands.iter().enumerate() {
                assert_eq!(command.source, (frame * 3, 0, 3, 4));
                assert_eq!(
                    command.destination.0,
                    (effect.splash_positions[index].0 - 1.0) * 1.5
                );
                assert_eq!(command.destination.1, 716.0 * 1.5);
                assert_eq!(
                    command.rotation_degrees,
                    [16.0, 8.0, 0.0, 0.0, -8.0, -16.0][index]
                );
            }
        }
    }

    #[test]
    fn optional_assets_course_guard_and_visitor_capacity_are_safe() {
        let mut effect = fixture();
        let mut count = 0;
        assert!(!effect.visit_splash(cue(0.0, 0.0), 1.0, 3, |_| {
            count += 1;
            false
        }));
        assert_eq!(count, 1);
        for elapsed in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(effect.fire_sprite(true, cue(elapsed, 0.0), 1.0).is_none());
            assert!(effect.visit_splash(cue(elapsed, 0.0), 1.0, 3, |_| panic!("invalid cue")));
        }
        assert!(effect.visit_splash(cue(0.0, 0.0), 1.0, 5, |_| panic!("Dan splash")));
        effect.splash = None;
        effect.fire = None;
        assert!(effect.visit_splash(cue(0.0, 0.0), 1.0, 3, |_| panic!("missing sprite")));
        assert!(effect.fire_sprite(true, cue(0.0, 0.0), 1.0).is_none());
        let missing = GogoEffects::load(Path::new("__missing_gogo_skin__"), &SkinConfig::default());
        assert!(missing.splash.is_none() && missing.fire.is_none());
    }

    #[test]
    fn actual_nijiiro_splash_uses_the_original_cell_geometry_and_pixels() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        if !root.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let config = SkinConfig::load(&root).unwrap();
        let effect = GogoEffects::load(&root, &config);
        assert_eq!(effect.splash_cell, (230, 460));
        assert_eq!(effect.splash_count, 31);
        assert_eq!(effect.splash_interval_ms, 15.0);
        assert_eq!(effect.splash.as_ref().unwrap().width, 6900);
        let mut commands = Vec::new();
        effect.visit_splash(cue(105.0, 0.0), 1.0, 3, |command| {
            commands.push(command);
            true
        });
        let command = commands[2];
        assert_eq!(command.source, (1610, 0, 230, 460));
        assert_eq!(command.destination, (405.0, 260.0, 230.0, 460.0));
        let background = 0xFF182838;
        let mut actual = vec![background; 1280 * 720];
        assert!(crate::draw_texture_gameplay_sprite(
            &mut tja_render::Frame::new(&mut actual, 1280, 720),
            effect.splash.as_ref().unwrap(),
            command
        ));
        assert_eq!(command.blend_mode, tja_render::BlendMode::Add);
        let mut expected = vec![background; 1280 * 720];
        effect
            .splash
            .as_ref()
            .unwrap()
            .blit_with_opacity_tint_blend(
                &mut tja_render::Frame::new(&mut expected, 1280, 720),
                1610,
                0,
                230,
                460,
                405.0,
                260.0,
                230.0,
                460.0,
                command.opacity,
                Some(command.tint),
                command.blend_mode,
            );
        assert_eq!(actual, expected);
        assert!(actual.iter().filter(|&&pixel| pixel != background).count() > 1000);
        assert!(
            actual[560 * 1280..]
                .iter()
                .any(|&pixel| pixel != background),
            "authored splash pixels below 560 must reach Android's lane raster"
        );
    }
}
