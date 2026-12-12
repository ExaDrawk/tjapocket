//! Normal 1P PuchiChara.cs: shared sheet, beat animation and sine motion.
use crate::{config::SkinConfig, texture};
use std::path::Path;
use tja_render::{Frame, Texture};

pub(crate) struct PuchiChara {
    pub(crate) texture: Texture,
    cell: (usize, usize),
    count: usize,
    timer: f64,
    sine_timer: f64,
    sine: f32,
    scale: [f32; 2],
    resolution: (f32, f32),
    menu_offset: (f32, f32),
    game: (f32, f32),
    balloon: (f32, f32),
    kusudama: (f32, f32),
}

impl PuchiChara {
    pub fn load(dir: &Path, config: &SkinConfig) -> Option<Self> {
        let root = config
            .selected_content_asset(dir, "PuchiChara")
            .or_else(|| config.global_directory(dir, "PuchiChara"))?;
        let path = if root.is_file() {
            root.clone()
        } else {
            root.join("Chara.png")
        };
        if !path.is_file() {
            return None;
        }
        let texture = texture::from_file(&path).ok()?;
        let list = |key, default: &[f32]| crate::parse_f32_list(config.get(key), default);
        let first = |key, default| list(key, &[default]).first().copied().unwrap_or(default);
        let sheet = list("Game_PuchiChara", &[256.0, 256.0, 2.0]);
        let cell = (
            sheet[0].max(1.0) as usize,
            sheet.get(1).copied().unwrap_or(256.0).max(1.0) as usize,
        );
        let mut count = sheet.get(2).copied().unwrap_or(2.0).max(1.0) as usize;
        let mut cell = cell;
        if root.is_file() && texture.width < cell.0 * count {
            count = 1;
            cell = (texture.width, texture.height);
        }
        if cell.0.checked_mul(count)? > texture.width || cell.1 > texture.height {
            return None;
        }
        let scale = list("Game_PuchiChara_Scale", &[0.6, 0.8]);
        Some(Self {
            texture,
            cell,
            count,
            timer: first("Game_PuchiChara_Timer", 4800.0).max(1.0) as f64,
            sine_timer: first("Game_PuchiChara_SineTimer", 2.0).max(0.001) as f64,
            sine: first("Game_PuchiChara_Sine", 20.0),
            scale: [scale[0], scale.get(1).copied().unwrap_or(0.8)],
            resolution: config.resolution(),
            menu_offset: (
                first("Adjustments_MenuPuchichara_X", -100.0),
                first("Adjustments_MenuPuchichara_Y", -100.0),
            ),
            game: (
                first("Game_PuchiChara_X", 100.0),
                first("Game_PuchiChara_Y", 140.0),
            ),
            balloon: (
                first("Game_PuchiChara_BalloonX", 300.0),
                first("Game_PuchiChara_BalloonY", 240.0),
            ),
            // CSkin.cs:7261-7262, drawn by CActImplCharacter.cs:530-532 while a kusudama runs.
            kusudama: (
                first("Game_PuchiChara_KusudamaX", 290.0),
                first("Game_PuchiChara_KusudamaY", 420.0),
            ),
        })
    }

    fn phase(&self, now_ms: f64, bpm: Option<f32>) -> (usize, f64) {
        // Chart time is negative during the lead-in; keep both loops moving
        // across zero instead of freezing until the music begins.
        let now = now_ms;
        let (interval, sine_interval) = if let Some(bpm) = bpm.filter(|v| v.is_finite() && *v > 0.0)
        {
            let beat = 60.0 / bpm as f64;
            (
                (self.timer * beat / self.count as f64).floor().max(1.0),
                self.sine_timer * beat * 1000.0 / 180.0,
            )
        } else {
            (self.timer * 0.5, self.sine_timer * 2.0)
        };
        (
            ((now / interval).floor().rem_euclid(self.count as f64)) as usize,
            (((now / sine_interval).floor()).rem_euclid(360.0) + 1.0).to_radians(),
        )
    }

    pub fn draw_menu(&self, frame: &mut Frame, gs: f32, now_ms: f64, anchor: (f32, f32)) {
        self.draw(
            frame,
            gs,
            now_ms,
            None,
            (anchor.0 + self.menu_offset.0, anchor.1 + self.menu_offset.1),
            false,
        );
    }

    /// `PuchiChara.On進行描画(x, y)` at a given centre, without the menu offset (the dan list).
    pub fn draw_at(&self, frame: &mut Frame, gs: f32, now_ms: f64, centre: (f32, f32)) {
        self.draw(frame, gs, now_ms, None, centre, false);
    }

    #[cfg(test)]
    pub fn draw_game(
        &self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        balloon: bool,
        offset: (f32, f32),
    ) {
        let anchor = if balloon {
            (
                self.balloon.0 + offset.0 / gs,
                self.balloon.1 + offset.1 / gs,
            )
        } else {
            self.game
        };
        self.draw(frame, gs, now_ms, Some(bpm), anchor, balloon);
    }

    pub fn balloon_sprite(
        &self,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        offset: (f32, f32),
    ) -> crate::GameplaySpriteDraw {
        self.sprite_at(gs, now_ms, bpm, true, self.balloon, offset)
    }
    pub fn normal_sprite(&self, gs: f32, now_ms: f64, bpm: f32) -> crate::GameplaySpriteDraw {
        self.sprite_at(gs, now_ms, bpm, false, self.game, (0.0, 0.0))
    }
    /// `Game_PuchiChara_KusudamaX/Y` plus the kusudama motion, in the skin's logical pixels
    /// (CActImplCharacter.cs:530-532, CSkin.cs:7261-7262). `offset` is the kusudama
    /// character's offset, already in logical pixels.
    pub fn kusudama_sprite(
        &self,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        offset: (f32, f32),
    ) -> crate::GameplaySpriteDraw {
        // C# passes `(int)kusuX` / `(int)kusuY` here (CActImplCharacter.cs:531-532).
        let offset = (offset.0 as i32 as f32, offset.1 as i32 as f32);
        self.sprite_at(
            gs,
            now_ms,
            bpm,
            true,
            (self.kusudama.0 + offset.0, self.kusudama.1 + offset.1),
            (0.0, 0.0),
        )
    }
    fn sprite_at(
        &self,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        balloon: bool,
        anchor: (f32, f32),
        offset: (f32, f32),
    ) -> crate::GameplaySpriteDraw {
        let (index, sine) = self.phase(now_ms, Some(bpm));
        let scale = self.scale[usize::from(balloon)];
        let w = self.cell.0 as f32 * scale * self.resolution.1 / 720.0;
        let h = self.cell.1 as f32 * scale * self.resolution.1 / 720.0;
        let y = (sine.sin() as f32 * self.sine * scale) as i32 as f32;
        crate::static_gameplay_sprite(
            crate::GameplaySpriteTexture::BalloonPuchi,
            (index * self.cell.0, 0, self.cell.0, self.cell.1),
            (
                (anchor.0 - 32.0 - w / 2.0) * gs + offset.0,
                (anchor.1 - 32.0 + y - h / 2.0) * gs + offset.1,
                w * gs,
                h * gs,
            ),
            1.0,
        )
    }

    fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        bpm: Option<f32>,
        anchor: (f32, f32),
        balloon: bool,
    ) {
        let (index, sine) = self.phase(now_ms, bpm);
        let scale = self.scale[usize::from(balloon)];
        let width = self.cell.0 as f32 * scale * self.resolution.1 / 720.0;
        let height = self.cell.1 as f32 * scale * self.resolution.1 / 720.0;
        let y = (sine.sin() as f32 * self.sine * scale) as i32 as f32;
        self.texture.blit(
            frame,
            index * self.cell.0,
            0,
            self.cell.0,
            self.cell.1,
            (anchor.0 - 32.0 - width / 2.0) * gs,
            (anchor.1 - 32.0 + y - height / 2.0) * gs,
            width * gs,
            height * gs,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_selection_follows_source_menu_and_bpm_intervals() {
        let p = PuchiChara {
            texture: Texture::solid(2, 1, 0xFFFFFFFF),
            cell: (1, 1),
            count: 2,
            timer: 4800.0,
            sine_timer: 2.0,
            sine: 20.0,
            scale: [0.6, 0.8],
            resolution: (1280.0, 720.0),
            menu_offset: (-100.0, -100.0),
            game: (100.0, 140.0),
            balloon: (300.0, 240.0),
            kusudama: (290.0, 420.0),
        };
        assert_eq!(p.phase(2399.0, None).0, 0);
        assert_eq!(p.phase(2400.0, None).0, 1);
        assert_eq!(p.phase(1199.0, Some(120.0)).0, 0);
        assert_eq!(p.phase(1200.0, Some(120.0)).0, 1);
        assert_eq!(p.phase(2400.0, Some(120.0)).0, 0);
        assert_eq!(p.phase(-1.0, Some(120.0)).0, 1);
        assert_ne!(
            p.phase(-500.0, Some(120.0)).1,
            p.phase(-250.0, Some(120.0)).1
        );
        let before = p.phase(-0.01, Some(120.0)).1;
        let after = p.phase(0.0, Some(120.0)).1;
        assert!((before.sin() - after.sin()).abs() < 0.02);
        assert!((p.phase(500.0, Some(120.0)).1.to_degrees() - 91.0).abs() < 0.01);
        assert!((p.phase(1000.0, Some(120.0)).1.to_degrees() - 181.0).abs() < 0.01);
        assert!((p.phase(2000.0, Some(120.0)).1.to_degrees() - 1.0).abs() < 0.01);
        for gs in [0.5, 1.0, 1.5] {
            let mut cpu = vec![0; 640 * 480];
            let mut gpu = cpu.clone();
            p.draw_game(
                &mut Frame::new(&mut cpu, 640, 480),
                gs,
                500.0,
                120.0,
                true,
                (8.0, 10.0),
            );
            let draw = p.balloon_sprite(gs, 500.0, 120.0, (8.0, 10.0));
            let (sx, sy, sw, sh) = draw.source;
            let (x, y, w, h) = draw.destination;
            p.texture.blit(
                &mut Frame::new(&mut gpu, 640, 480),
                sx,
                sy,
                sw,
                sh,
                x,
                y,
                w,
                h,
            );
            assert_eq!(cpu, gpu, "foreground sprite must retain CPU positioning");
        }
    }

    /// CActImplCharacter.cs:530-532 draws the puchi at
    /// Game_PuchiChara_KusudamaX/Y plus the kusudama offset, with the balloon
    /// scale and sine (PuchiChara.cs:75,83 pass isBalloon=true).
    #[test]
    fn kusudama_puchi_uses_its_own_anchor_and_the_kusudama_offset() {
        let p = PuchiChara {
            texture: Texture::solid(2, 1, 0xFFFFFFFF),
            cell: (1, 1),
            count: 2,
            timer: 4800.0,
            sine_timer: 2.0,
            sine: 20.0,
            scale: [0.6, 0.8],
            resolution: (1280.0, 720.0),
            menu_offset: (-100.0, -100.0),
            game: (100.0, 140.0),
            balloon: (300.0, 240.0),
            kusudama: (290.0, 420.0),
        };
        let gs = 1.5;
        let offset = (20.0, 30.0);
        let draw = p.kusudama_sprite(gs, 0.0, 120.0, offset);
        let w = 1.0 * 0.8 * 720.0 / 720.0;
        let h = 1.0 * 0.8 * 720.0 / 720.0;
        assert_eq!(
            draw.destination.0,
            ((290.0 + offset.0) - 32.0 - w / 2.0) * gs
        );
        assert_eq!(
            draw.destination.1,
            ((420.0 + offset.1) - 32.0 - h / 2.0) * gs
        );
        assert_eq!(draw.destination.2, w * gs);
        assert_eq!(
            p.kusudama_sprite(gs, 0.0, 120.0, (-10.6, 5.9))
                .destination
                .0,
            (290.0 - 10.0 - 32.0 - w / 2.0) * gs,
            "C# truncates the offset to int"
        );
        assert_ne!(
            draw.destination.1,
            p.balloon_sprite(gs, 0.0, 120.0, (0.0, 0.0)).destination.1,
            "a kusudama puchi must not sit at the balloon anchor"
        );
    }
}
