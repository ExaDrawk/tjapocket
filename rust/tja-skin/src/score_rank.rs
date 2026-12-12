//! Regular 1P CActImplScoreRank popup; one shared CPU/Android sprite layout.
use crate::{
    parse_f32_list, static_gameplay_sprite, texture, GameplaySpriteDraw, GameplaySpriteTexture,
    SkinConfig,
};
use std::path::Path;
use tja_render::Texture;

pub(crate) struct ScoreRankPopup {
    pub texture: Option<Texture>,
    position: (i32, i32),
}

impl ScoreRankPopup {
    pub fn load(dir: &Path, config: &SkinConfig) -> Self {
        let first = |key, default| {
            parse_f32_list(config.get(key), &[default])
                .first()
                .copied()
                .unwrap_or(default) as i32
        };
        Self {
            texture: texture::from_file(&dir.join("Graphics/5_Game/ScoreRank.png")).ok(),
            position: (
                first("Game_ScoreRank_X", 87.0),
                first("Game_ScoreRank_Y", 98.0),
            ),
        }
    }

    pub fn visit(
        &self,
        ages: &[Option<f32>; 7],
        gs: f32,
        course: i32,
        judge_move: (f32, f32),
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if !(0..5).contains(&course) || !gs.is_finite() || gs <= 0.0 {
            return true;
        }
        let Some(texture) = &self.texture else {
            return true;
        };
        let (width, height) = (texture.width, texture.height / 7);
        if width == 0 || height == 0 {
            return true;
        }
        for (rank, age) in ages.iter().enumerate() {
            let Some(age) = age.filter(|age| age.is_finite() && *age >= 0.0 && *age < 3000.0)
            else {
                continue;
            };
            let counter = age.floor();
            let (opacity, scale, move_value) = if counter <= 255.0 {
                (counter / 255.0, 1.0, 1.0 - counter / 255.0)
            } else if counter <= 435.0 {
                (
                    1.0,
                    1.0 + ((counter - 255.0) as f64).to_radians().sin() as f32 * 0.2,
                    0.0,
                )
            } else if counter < 2745.0 {
                (1.0, 1.0, 0.0)
            } else {
                ((3000.0 - counter) / 255.0, 1.0, -(counter - 2745.0) / 255.0)
            };
            if opacity <= 0.0 {
                continue;
            }
            // The source truncates only the translated offset before adding
            // it to its integer configured position; no JPOS displacement.
            let x = self.position.0 as f32 + (judge_move.0 * move_value).trunc();
            let y = self.position.1 as f32 + (judge_move.1 * move_value).trunc();
            let dw = width as f32 * scale * gs;
            let dh = height as f32 * scale * gs;
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::ScoreRankPopup,
                (0, rank * height, width, height),
                (x * gs - dw / 2.0, y * gs - dh / 2.0, dw, dh),
                opacity,
            )) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn popup() -> ScoreRankPopup {
        ScoreRankPopup {
            texture: Some(Texture::solid(5, 49, 0xFFFFFFFF)),
            position: (87, 98),
        }
    }

    #[test]
    fn rank_popup_has_source_counter_phases_integer_offsets_and_scaled_center() {
        let popup = popup();
        for (age, alpha, size, offset) in [
            (1.0, 1.0 / 255.0, 1.0, 12.0),
            (127.9, 127.0 / 255.0, 1.0, 6.0),
            (255.0, 1.0, 1.0, 0.0),
            (345.0, 1.0, 1.2, 0.0),
            (435.0, 1.0, 1.0, 0.0),
            (436.0, 1.0, 1.0, 0.0),
            (2745.0, 1.0, 1.0, 0.0),
            (2872.0, 128.0 / 255.0, 1.0, -6.0),
            (2999.0, 1.0 / 255.0, 1.0, -12.0),
        ] {
            let mut draw = None;
            let mut ages = [None; 7];
            ages[4] = Some(age);
            assert!(popup.visit(&ages, 2.0, 3, (0.0, 13.0), |command| {
                draw = Some(command);
                true
            }));
            let command = draw.unwrap();
            assert_eq!(command.source, (0, 28, 5, 7));
            assert!((command.opacity - alpha).abs() < 0.000001);
            assert!((command.destination.2 - 10.0 * size).abs() < 0.00001);
            assert!((command.destination.3 - 14.0 * size).abs() < 0.00001);
            assert!((command.destination.0 + command.destination.2 / 2.0 - 174.0).abs() < 0.00001);
            assert!(
                (command.destination.1 + command.destination.3 / 2.0 - (98.0 + offset) * 2.0).abs()
                    < 0.00001
            );
        }
    }

    #[test]
    fn rank_popup_keeps_all_rows_in_order_and_handles_terminal_invalid_missing_or_excluded_states()
    {
        let popup = popup();
        let mut rows = Vec::new();
        assert!(
            popup.visit(&[Some(500.0); 7], 1.0, 0, (0.0, 20.0), |command| {
                rows.push(command.source.1);
                true
            })
        );
        assert_eq!(rows, vec![0, 7, 14, 21, 28, 35, 42]);
        assert!(!popup.visit(&[Some(500.0); 7], 1.0, 0, (0.0, 20.0), |_| false));
        for age in [0.0, 3000.0, 5000.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(
                popup.visit(&[Some(age); 7], 1.0, 3, (0.0, 20.0), |_| panic!(
                    "hidden age={age}"
                ))
            );
        }
        for course in [5, 6, -1] {
            assert!(
                popup.visit(&[Some(500.0); 7], 1.0, course, (0.0, 20.0), |_| panic!(
                    "excluded course"
                ))
            );
        }
        let missing =
            ScoreRankPopup::load(Path::new("__missing_rank_skin__"), &SkinConfig::default());
        assert!(
            missing.visit(&[Some(500.0); 7], 1.0, 3, (0.0, 20.0), |_| panic!(
                "missing sheet"
            ))
        );
    }

    #[test]
    fn actual_nijiiro_rank_popup_selects_the_source_rows_without_repacking() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        if !root.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let config = SkinConfig::load(&root).unwrap();
        let popup = ScoreRankPopup::load(&root, &config);
        assert_eq!(popup.position, (87, 98));
        let texture = popup.texture.as_ref().unwrap();
        assert_eq!((texture.width, texture.height), (140, 840));
        let mut ages = [None; 7];
        ages[6] = Some(1000.0);
        let mut actual = vec![0xFF182838; 320 * 240];
        popup.visit(&ages, 1.0, 3, (0.0, 13.0), |command| {
            crate::draw_texture_gameplay_sprite(
                &mut tja_render::Frame::new(&mut actual, 320, 240),
                texture,
                command,
            )
        });
        let mut expected = vec![0xFF182838; 320 * 240];
        texture.blit(
            &mut tja_render::Frame::new(&mut expected, 320, 240),
            0,
            720,
            140,
            120,
            17.0,
            38.0,
            140.0,
            120.0,
        );
        assert_eq!(actual, expected);
        assert!(actual.iter().filter(|&&pixel| pixel != 0xFF182838).count() > 1000);
    }
}
