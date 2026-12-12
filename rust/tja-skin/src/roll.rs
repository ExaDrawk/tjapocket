use super::{
    config::SkinFormat, load_numbered_frames, parse_f32_list, parse_f32_single,
    static_gameplay_sprite, GameplaySpriteDraw, GameplaySpriteTexture, SkinConfig,
};
use std::path::Path;
use tja_core::NoteType;
use tja_render::{BalloonActorDraw, BlendMode, RollHudDraw, Texture};

pub(crate) struct RollSkin {
    pub combo: Option<Texture>,
    pub combo_number: Option<Texture>,
    combo_positions: [(f32, f32); 5],
    combo_cell: (u32, u32),
    combo_interval: (f32, f32),
    /// When set, the INI coordinates are the visual center of the digit
    /// strip instead of the left edge of the most-significant cell, so the
    /// whole group stays centered inside the balloon for every digit count.
    combo_number_centered: bool,
    combo_text_rect: (u32, u32, u32, u32),
    pub fireworks: Option<Texture>,
    pub fireworks_cell: (usize, usize, usize),
    pub fireworks_blend: BlendMode,
    pub fireworks_timer: f32,
    pub fireworks_timing: usize,
    pub rainbow: Option<Texture>,
    roll_characters: Vec<Texture>,
    particles: Vec<(usize, f64, f32, f32, f32, f32)>,
    rng: u64,
    particle_x: Vec<f32>,
    particle_y: Vec<f32>,
    particle_vx: Vec<f32>,
    particle_vy: Vec<f32>,
    rainbow_pos: (f32, f32),
    rainbow_timer: f32,
    pub frame: Option<Texture>,
    pub balloon: Option<Texture>,
    pub number: Option<Texture>,
    pub fuse_frame: Option<Texture>,
    pub fuse_number: Option<Texture>,
    pub kusudama_number: Option<Texture>,
    pub breaking: Vec<Option<Texture>>,
    pub actor: [Vec<Texture>; 3],
    pub kusudama_actor: [Vec<Texture>; 4],
    kusudama_actor_pos: (f32, f32),
    kusudama_actor_scale: f32,
    roll_pos: (f32, f32),
    roll_number: (f32, f32),
    balloon_pos: (f32, f32),
    balloon_frame: (f32, f32),
    balloon_number: (f32, f32),
    kusudama_number_pos: (f32, f32),
    number_interval: (f32, f32),
    roll_scale: f32,
    balloon_scale: f32,
    actor_pos: (f32, f32),
    actor_resolution: (f32, f32),
    actor_timer: f32,
    actor_current: bool,
    actor_delay: f32,
    actor_bounds: Option<(u32, u32, u32, u32)>,
}
impl RollSkin {
    #[allow(dead_code)]
    pub fn load(dir: &Path, config: &SkinConfig) -> Self {
        let packs =
            super::PackFiles::for_pack(&dir.join("Graphics/5_Game/Notes Skin (Taiko)"), None);
        Self::load_with_packs(dir, config, &packs)
    }

    pub fn load_with_packs(dir: &Path, config: &SkinConfig, packs: &super::PackFiles) -> Self {
        let texture = |name: &str| {
            super::texture::from_file(&dir.join("Graphics/5_Game/11_Balloon").join(name)).ok()
        };
        let pack_texture = |name: &str| packs.texture(name).or_else(|| texture(name));
        let breaking = packs
            .texture("Breaking.png")
            .and_then(|sheet| {
                let h = sheet.height / 6;
                (h > 0).then(|| {
                    (0..6)
                        .map(|i| {
                            let start = i * h * sheet.width;
                            Some(Texture::from_argb(
                                sheet.width,
                                h,
                                sheet.pixels[start..start + h * sheet.width].to_vec(),
                            ))
                        })
                        .collect()
                })
            })
            .unwrap_or_else(|| {
                (0..6)
                    .map(|i| texture(&format!("Breaking_{i}.png")))
                    .collect()
            });
        let pos = |prefix: &str, x: f32, y: f32| {
            (
                config.int2(&format!("{prefix}_X"), x as i32) as f32,
                config.int2(&format!("{prefix}_Y"), y as i32) as f32,
            )
        };
        let interval = |key: &str, defaults: &[f32]| {
            let values = parse_f32_list(config.get(key), defaults);
            (values[0], *values.get(1).unwrap_or(&values[0]))
        };
        let root = config.character_directory(dir);
        let cfg = config.character_values(dir);
        let first = |key: &str, default: f32| {
            parse_f32_list(cfg.get(key).map(String::as_str), &[default])
                .first()
                .copied()
                .unwrap_or(default)
        };
        Self {
            combo: super::texture::from_file(&dir.join("Graphics/5_Game/11_Balloon/Combo_1P.png"))
                .ok(),
            combo_number: super::texture::from_file(
                &dir.join("Graphics/5_Game/11_Balloon/Number_Combo.png"),
            )
            .ok(),
            combo_positions: [
                pos("Game_Balloon_Combo", 253., -11.),
                pos("Game_Balloon_Combo_Number", 257., 54.),
                pos("Game_Balloon_Combo_Number_Ex", 257., 54.),
                pos("Game_Balloon_Combo_Text", 440., 85.),
                pos("Game_Balloon_Combo_Text_Ex", 440., 85.),
            ],
            combo_cell: config.size2("Game_Balloon_Combo_Number_Size", (53, 62)),
            combo_interval: interval("Game_Balloon_Combo_Number_Interval", &[45., 0.]),
            combo_number_centered: config
                .get("Game_Balloon_Combo_Number_Centered")
                .map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true"))
                .unwrap_or(false),
            combo_text_rect: config.rect4("Game_Balloon_Combo_Text_Rect", (0, 124, 100, 30)),
            fireworks: packs
                .hit_effect_path(dir, super::HitEffectTexture::Fireworks)
                .and_then(|path| super::texture::from_file(&path).ok()),
            fireworks_cell: {
                let v = parse_f32_list(config.get("Game_Effect_FireWorks"), &[180.0, 180.0, 30.0]);
                (
                    v.first().copied().unwrap_or(180.0) as usize,
                    v.get(1).copied().unwrap_or(180.0) as usize,
                    v.get(2).copied().unwrap_or(30.0) as usize,
                )
            },
            fireworks_blend: super::configured_blend_mode(
                config.get("Game_Effect_FireWorks_AddBlend"),
            ),
            fireworks_timer: config.int2("Game_Effect_FireWorks_Timer", 5).max(1) as f32,
            fireworks_timing: config.int2("Game_Effect_FireWorks_Timing", 8).max(1) as usize,
            rainbow: super::texture::from_file(&dir.join("Graphics/5_Game/10_Effects/Rainbow.png"))
                .ok(),
            roll_characters: load_numbered_frames(&dir.join("Graphics/5_Game/10_Effects/Roll")),
            particles: Vec::with_capacity(128),
            rng: 0x7F4A7C15D9E3779B,
            particle_x: parse_f32_list(
                config.get("Game_Effect_Roll_StartPoint_X"),
                &[
                    56.0, -10.0, 200.0, 345.0, 100.0, 451.0, 600.0, 260.0, -30.0, 534.0, 156.0,
                    363.0,
                ],
            ),
            particle_y: parse_f32_list(config.get("Game_Effect_Roll_StartPoint_Y"), &[720.0]),
            particle_vx: parse_f32_list(config.get("Game_Effect_Roll_Speed_X"), &[0.6]),
            particle_vy: parse_f32_list(config.get("Game_Effect_Roll_Speed_Y"), &[-0.6]),
            rainbow_pos: pos("Game_Effect_Rainbow", 360.0, -100.0),
            rainbow_timer: config.int2("Game_Effect_Rainbow_Timer", 8).max(1) as f32,
            frame: pack_texture("Roll.png"),
            balloon: pack_texture("Balloon.png"),
            number: texture("Number_Roll.png"),
            fuse_frame: pack_texture("Fuseroll/Fuse.png"),
            fuse_number: pack_texture("Fuseroll/Number_Fuse.png"),
            kusudama_number: pack_texture("Kusudama/Kusudama_Number.png"),
            breaking,
            actor: ["Balloon_Breaking", "Balloon_Broke", "Balloon_Miss"]
                .map(|name| load_numbered_frames(&root.join(name))),
            kusudama_actor: [
                "Kusudama_Breaking",
                "Kusudama_Broke",
                "Kusudama_Miss",
                "Kusudama_Idle",
            ]
            .map(|name| load_numbered_frames(&root.join(name))),
            // CSkin.cs:6963-6964,6954: the kusudama character sits at 240,0 with scale 0.96,
            // not at the puchi character's 290,420. These are skin keys, so read the skin
            // config (a CharaConfig.txt value must not win over it).
            kusudama_actor_pos: (
                config.int2("Game_Chara_Kusudama_X", 240) as f32,
                config.int2("Game_Chara_Kusudama_Y", 0) as f32,
            ),
            kusudama_actor_scale: parse_f32_single(config.get("Game_Chara_Kusudama_Scale"), 0.96),
            roll_pos: pos("Game_Balloon_Roll_Frame", 218.0, -3.0),
            roll_number: pos("Game_Balloon_Roll_Number", 313.0, 122.0),
            balloon_pos: pos("Game_Balloon_Balloon", 382.0, 115.0),
            balloon_frame: pos("Game_Balloon_Balloon_Frame", 382.0, 80.0),
            balloon_number: pos("Game_Balloon_Balloon_Number", 423.0, 187.0),
            kusudama_number_pos: pos("Game_Kusudama_Number", 960.0, 540.0),
            number_interval: interval("Game_Balloon_Number_Interval", &[55., 0.]),
            roll_scale: parse_f32_single(config.get("Game_Balloon_Roll_Number_Scale"), 1.0),
            balloon_scale: parse_f32_single(config.get("Game_Balloon_Balloon_Number_Scale"), 0.879),
            actor_pos: (
                first("Game_Chara_Balloon_X", 0.0),
                first("Game_Chara_Balloon_Y", 0.0),
            ),
            actor_resolution: {
                let r = parse_f32_list(
                    cfg.get("Chara_Resolution").map(String::as_str),
                    &[1280.0, 720.0],
                );
                (
                    r.first().copied().unwrap_or(1280.0).max(1.0),
                    r.get(1).copied().unwrap_or(720.0).max(1.0),
                )
            },
            actor_timer: first("Game_Chara_Balloon_Timer", 16.0).max(1.0),
            actor_current: config.character_format(dir) == SkinFormat::Current,
            actor_delay: first("Game_Chara_Balloon_Delay", 500.0).max(0.0),
            actor_bounds: config
                .get("Game_Chara_Bounds")
                .map(|_| config.rect4("Game_Chara_Bounds", (0, 0, 0, 0)))
                .filter(|r| r.2 > 0 && r.3 > 0),
        }
    }
    pub fn visit_combo(
        &self,
        cue: Option<(i64, f32)>,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some((combo, elapsed)) = cue.filter(|(_, t)| *t >= 0. && *t < 2870.) else {
            return true;
        };
        let (Some(plate), Some(_number)) = (&self.combo, &self.combo_number) else {
            return true;
        };
        let tick = 1 + (elapsed / 70.).floor() as usize;
        let edge = tick.min(43 - tick);
        let cell = if edge <= 2 {
            0
        } else if edge == 3 {
            1
        } else {
            2
        };
        let alpha = if edge == 1 {
            64. / 255.
        } else if edge == 2 {
            128. / 255.
        } else {
            1.
        };
        let na = if edge <= 2 {
            0.
        } else if edge == 3 {
            128. / 255.
        } else {
            1.
        };
        let w = plate.width / 3;
        let p = self.combo_positions[0];
        if !visit(static_gameplay_sprite(
            GameplaySpriteTexture::ComboBalloon,
            (cell * w, 0, w, plate.height),
            (p.0 * gs, p.1 * gs, w as f32 * gs, plate.height as f32 * gs),
            alpha,
        )) {
            return false;
        }
        let digits = open_taiko_digit_order(combo);
        let n = digits.len() as f32;
        let p = self.combo_positions[if combo < 1000 { 1 } else { 2 }];
        // OpenTaiko draws the least-significant digit right-anchored at
        // `p.0 + interval * n`. Skins that author `Game_Balloon_Combo_Number_Centered`
        // instead center the whole strip on p.0.
        let strip_left = if self.combo_number_centered {
            p.0 - ((n - 1.0) * self.combo_interval.0 + self.combo_cell.0 as f32) / 2.0
        } else {
            p.0 + self.combo_interval.0
        };
        for (i, d) in digits.bytes().enumerate() {
            let x = strip_left + self.combo_interval.0 * (n - 1.0 - i as f32);
            let y = p.1 - self.combo_interval.1 * (i as f32 - n);
            let (cw, ch) = self.combo_cell;
            if !visit(static_gameplay_sprite(
                GameplaySpriteTexture::ComboBalloonNumber,
                (
                    (d - b'0') as usize * cw as usize,
                    0,
                    cw as usize,
                    ch as usize,
                ),
                (x * gs, y * gs, cw as f32 * gs, ch as f32 * gs),
                na,
            )) {
                return false;
            }
        }
        let p = self.combo_positions[if combo < 1000 { 3 } else { 4 }];
        let r = self.combo_text_rect;
        let text_x = p.0 + 6. - cell as f32 * 3.;
        visit(static_gameplay_sprite(
            GameplaySpriteTexture::ComboBalloonNumber,
            (r.0 as usize, r.1 as usize, r.2 as usize, r.3 as usize),
            (text_x * gs, p.1 * gs, r.2 as f32 * gs, r.3 as f32 * gs),
            na,
        ))
    }
    pub fn start_particle(&mut self, now: f64) {
        if self.roll_characters.is_empty() || self.particles.len() >= 128 {
            return;
        }
        let mut next = |len: usize| {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            self.rng as usize % len.max(1)
        };
        let (x, y, vx, vy) = (
            self.particle_x
                .get(next(self.particle_x.len()))
                .copied()
                .unwrap_or(0.0),
            self.particle_y
                .get(next(self.particle_y.len()))
                .copied()
                .unwrap_or(720.0),
            self.particle_vx
                .get(next(self.particle_vx.len()))
                .copied()
                .unwrap_or(0.6),
            self.particle_vy
                .get(next(self.particle_vy.len()))
                .copied()
                .unwrap_or(-0.6),
        );
        self.particles
            .push((next(self.roll_characters.len()), now, x, y, vx, vy));
    }
    pub fn draw_particles(
        &mut self,
        frame: &mut tja_render::Frame,
        now: f64,
        resolution: (f32, f32),
        gs: f32,
    ) {
        self.particles.retain(|&(index, start, x, y, vx, vy)| {
            let age = (now - start).max(0.0) as f32;
            let tex = &self.roll_characters[index];
            let (x, y) = (x + vx * age, y + vy * age);
            if age >= 5000.0
                || x < -(tex.width as f32)
                || x > resolution.0
                || y < -(tex.height as f32)
                || y > resolution.1
            {
                return false;
            }
            tex.blit(
                frame,
                0,
                0,
                tex.width,
                tex.height,
                x * gs,
                y * gs,
                tex.width as f32 * gs,
                tex.height as f32 * gs,
            );
            true
        });
    }
    pub fn rainbow_sprite(&self, elapsed: f32, gs: f32) -> Option<GameplaySpriteDraw> {
        let tex = self.rainbow.as_ref()?;
        let counter = (elapsed / self.rainbow_timer) as usize;
        if elapsed < 0.0 || counter >= 164 {
            return None;
        }
        let crop = if counter < 82 {
            counter * tex.width / 85
        } else {
            (counter - 82) * tex.width / 85
        };
        let (sx, w) = if counter < 82 {
            (0, crop)
        } else {
            (crop, tex.width.saturating_sub(crop))
        };
        (w > 0).then(|| {
            static_gameplay_sprite(
                GameplaySpriteTexture::BalloonRainbow,
                (sx, 0, w, tex.height),
                (
                    (self.rainbow_pos.0 + sx as f32) * gs,
                    self.rainbow_pos.1 * gs,
                    w as f32 * gs,
                    tex.height as f32 * gs,
                ),
                1.0,
            )
        })
    }
    pub fn actor_active(&self, actor: BalloonActorDraw) -> bool {
        if actor.kind == NoteType::Kusudama {
            return match actor.phase {
                1 => actor.elapsed_ms < 1000.0,
                2 => actor.elapsed_ms < 500.0,
                _ => true,
            };
        }
        let frames = &self.actor[actor.phase.min(2)];
        !frames.is_empty()
            && (actor.phase == 0
                || actor.elapsed_ms < self.actor_duration(frames.len()).max(self.actor_delay))
    }
    fn actor_duration(&self, frames: usize) -> f32 {
        if self.actor_current {
            200.0
        } else {
            frames.saturating_sub(1) as f32 * self.actor_timer
        }
    }
    pub fn visit_actor(
        &self,
        actor: BalloonActorDraw,
        resolution: (f32, f32),
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if actor.kind == NoteType::Kusudama {
            return self.visit_kusudama_actor(actor, resolution, gs, visit);
        }
        let phase = actor.phase.min(2);
        let frames = &self.actor[phase];
        if frames.is_empty() || !self.actor_active(actor) {
            return true;
        }
        // Current OpenTaiko's updateBalloon advances the whole animation in
        // 0.2 seconds. The legacy timer is milliseconds per image instead.
        let interval = if self.actor_current {
            200.0 / frames.len() as f32
        } else {
            self.actor_timer
        };
        let index = (actor.elapsed_ms / interval) as usize;
        let index = index.min(frames.len() - 1);
        let tex = &frames[index];
        let ratio_x = resolution.0 / self.actor_resolution.0;
        let ratio_y = resolution.1 / self.actor_resolution.1;
        let (x, y, w, h) = if let Some(bounds) = self.actor_bounds {
            super::fitted_actor_rect(tex, bounds, gs)
        } else {
            (
                self.actor_pos.0 * ratio_x * gs,
                self.actor_pos.1 * ratio_y * gs,
                tex.width as f32 * ratio_y * gs,
                tex.height as f32 * ratio_y * gs,
            )
        };
        let mut command = static_gameplay_sprite(
            GameplaySpriteTexture::BalloonChara,
            (0, 0, tex.width, tex.height),
            (
                x + actor.position_offset.0,
                y + actor.position_offset.1,
                w,
                h,
            ),
            1.0,
        );
        command.dynamic_texture_index = Some((phase * 128 + index) as u16);
        visit(command)
    }
    fn visit_kusudama_actor(
        &self,
        actor: BalloonActorDraw,
        resolution: (f32, f32),
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let phase = actor.phase.min(3);
        let frames = &self.kusudama_actor[phase];
        if frames.is_empty() || !self.actor_active(actor) {
            return true;
        }
        let duration = [200.0, 1000.0, 500.0, 400.0][phase];
        let progress = if phase == 3 {
            actor.elapsed_ms.rem_euclid(duration) / duration
        } else {
            (actor.elapsed_ms / duration).clamp(0.0, 1.0)
        };
        let speed = if phase == 2 { 2.0 } else { 1.0 };
        let index = ((progress * speed * frames.len() as f32) as usize).min(frames.len() - 1);
        let tex = &frames[index];
        let rx = resolution.0 / self.actor_resolution.0;
        let ry = resolution.1 / self.actor_resolution.1;
        let pi = std::f32::consts::PI;
        let (x, y) = match phase {
            1 => (
                self.kusudama_actor_pos.0 * rx
                    - (1.0 - (progress * pi).cos()) * resolution.0 / 2.0 * rx,
                self.kusudama_actor_pos.1 * ry
                    - (progress * pi / 2.0).sin() * resolution.1 / 2.0 * ry,
            ),
            // CActImplCharacter.cs:518: (max(p*2,1)-1) * ResY * 2 = (p-0.5) * ResY * 4.
            2 => (
                self.kusudama_actor_pos.0 * rx,
                self.kusudama_actor_pos.1 * ry
                    + (progress - 0.5).max(0.0) * resolution.1 * 4.0 * ry,
            ),
            _ => {
                let counter = (actor.entry_elapsed_ms / 0.4).floor().clamp(0.0, 1000.0);
                (
                    self.kusudama_actor_pos.0 * rx
                        - (1.0 - (counter / 2000.0 * pi).sin()) * resolution.0 / 2.0 * rx,
                    self.kusudama_actor_pos.1 * ry
                        - (counter / 1000.0 * pi / 2.0).cos() * resolution.1 / 2.0 * ry,
                )
            }
        };
        let texture = [
            GameplaySpriteTexture::KusudamaCharaBreaking,
            GameplaySpriteTexture::KusudamaCharaBroke,
            GameplaySpriteTexture::KusudamaCharaMiss,
            GameplaySpriteTexture::KusudamaCharaIdle,
        ][phase];
        let scale = self.kusudama_actor_scale;
        let mut command = static_gameplay_sprite(
            texture,
            (0, 0, tex.width, tex.height),
            (
                x * gs,
                y * gs,
                tex.width as f32 * ry * scale * gs,
                tex.height as f32 * ry * scale * gs,
            ),
            1.0,
        );
        command.dynamic_texture_index = Some(index as u16);
        visit(command)
    }
    pub fn visit_hud(
        &self,
        hud: RollHudDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let mut number_opacity = 1.0;
        let balloon = hud.kind.is_balloon();
        let kusudama = hud.kind == NoteType::Kusudama;
        let (number_texture, number_slot) = match hud.kind {
            NoteType::FuseRoll => (
                self.fuse_number.as_ref(),
                GameplaySpriteTexture::FuseBalloonNumber,
            ),
            NoteType::Kusudama => (
                self.kusudama_number.as_ref(),
                GameplaySpriteTexture::KusudamaNumber,
            ),
            _ => (self.number.as_ref(), GameplaySpriteTexture::RollNumber),
        };
        let (number, pos, number_scale) = if balloon {
            let remaining = (hud.total as i64 - hud.hits).max(0);
            if remaining == 0 {
                return true;
            }
            let thresholds = if hud.total < 5 {
                [4, 3, 2, 1, 0]
            } else {
                let fifth = hud.total / 5;
                [fifth * 4, fifth * 3, fifth * 2, fifth, 0]
            };
            let phase = thresholds
                .iter()
                .position(|limit| (*limit as i64) < remaining)
                .unwrap_or(4);
            if let Some(tex) = self.breaking[phase]
                .as_ref()
                .filter(|_| hud.kind == NoteType::Balloon)
            {
                let offset = if (hud.frame_elapsed_ms / 100.0) as usize % 2 == 1 {
                    3.0
                } else {
                    0.0
                };
                let mut cmd = static_gameplay_sprite(
                    GameplaySpriteTexture::BalloonBreaking,
                    (0, 0, tex.width, tex.height),
                    (
                        (self.balloon_pos.0 + offset + hud.position_offset.0) * gs,
                        (self.balloon_pos.1 + hud.position_offset.1) * gs,
                        tex.width as f32 * gs,
                        tex.height as f32 * gs,
                    ),
                    1.0,
                );
                cmd.dynamic_texture_index = Some(phase as u16);
                if !visit(cmd) {
                    return false;
                }
            }
            let (frame_texture, frame_slot) = match hud.kind {
                NoteType::Balloon => (self.balloon.as_ref(), GameplaySpriteTexture::BalloonFrame),
                NoteType::FuseRoll => (
                    self.fuse_frame.as_ref(),
                    GameplaySpriteTexture::FuseBalloonFrame,
                ),
                _ => (None, GameplaySpriteTexture::BalloonFrame),
            };
            if let Some(tex) = frame_texture {
                if !visit(static_gameplay_sprite(
                    frame_slot,
                    (0, 0, tex.width, tex.height),
                    (
                        (self.balloon_frame.0 + hud.position_offset.0) * gs,
                        (self.balloon_frame.1 + hud.position_offset.1) * gs,
                        tex.width as f32 * gs,
                        tex.height as f32 * gs,
                    ),
                    1.0,
                )) {
                    return false;
                }
            }
            let pos = if kusudama {
                self.kusudama_number_pos
            } else {
                (
                    self.balloon_number.0 + hud.position_offset.0,
                    self.balloon_number.1 + hud.position_offset.1,
                )
            };
            (remaining, pos, self.balloon_scale)
        } else {
            let counter = (hud.frame_elapsed_ms / 40.0) as usize;
            if counter >= 60 {
                return true;
            }
            let phase = match counter {
                0..=3 => counter,
                57 => 3,
                58 => 2,
                59 => 1,
                _ => 4,
            };
            number_opacity = match phase {
                0 => 64.0 / 255.0,
                1 => 128.0 / 255.0,
                2 => 192.0 / 255.0,
                _ => 1.0,
            };
            if let Some(tex) = self.frame.as_ref() {
                let width = tex.width / 5;
                if !visit(static_gameplay_sprite(
                    GameplaySpriteTexture::RollFrame,
                    (phase * width, 0, width, tex.height),
                    (
                        self.roll_pos.0 * gs,
                        self.roll_pos.1 * gs,
                        width as f32 * gs,
                        tex.height as f32 * gs,
                    ),
                    1.0,
                )) {
                    return false;
                }
            }
            (hud.hits, self.roll_number, self.roll_scale)
        };
        if let Some(tex) = number_texture {
            let digits = open_taiko_digit_order(number);
            let count = digits.len();
            // CActImplRoll derives cells from the actual sheet, not the INI.
            let (cw, ch) = (tex.width as f32 / 10.0, tex.height);
            if cw < 1.0 || ch == 0 {
                return true;
            }
            let bump = if kusudama {
                0.0
            } else {
                [
                    0.0, 0.123, 0.164, 0.164, 0.164, 0.137, 0.110, 0.082, 0.055, 0.0,
                ][((hud.hit_elapsed_ms / 14.0) as usize).min(9)]
            };
            for (index, byte) in digits.bytes().enumerate() {
                let digit = (byte - b'0') as f32;
                let sx = (digit * cw).floor() as usize;
                let source_width = ((digit + 1.0) * cw).floor() as usize - sx;
                if sx + source_width > tex.width || ch > tex.height {
                    continue;
                }
                let offset = index as f32 - (count as f32 - if kusudama { 2.0 } else { 0.0 }) / 2.0;
                let interval = if kusudama {
                    (cw, 0.0)
                } else {
                    self.number_interval
                };
                let x = pos.0 - interval.0 * offset;
                let y = pos.1 - interval.1 * offset;
                let height = ch as f32 * (number_scale + bump);
                if !visit(static_gameplay_sprite(
                    number_slot,
                    (sx, 0, source_width, ch),
                    (
                        x * gs,
                        (y - height) * gs,
                        cw * number_scale * gs,
                        height * gs,
                    ),
                    number_opacity,
                )) {
                    return false;
                }
            }
        }
        true
    }
}

/// OpenTaiko `_nbDisplay` iterates `CConversion.SeparateDigits` output —
/// least significant digit first — through `x - interval * (i - count / 2)`,
/// which places the low digit at the base X and reads the value normally
/// left to right. Return the digits in that draw order; a forward
/// most-significant-first iteration mirrors multi-digit values.
fn open_taiko_digit_order(number: i64) -> String {
    number.max(0).to_string().chars().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kusudama_number_defaults_to_the_0707_position() {
        let root = std::env::temp_dir().join(format!("tja-kusudama-number-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("SkinConfig.ini"), "").unwrap();
        let skin = RollSkin::load(
            Path::new("__missing_skin__"),
            &SkinConfig::load(&root).unwrap(),
        );
        assert_eq!(skin.kusudama_number_pos, (960., 540.), "CSkin.cs:7182-7183");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn number_intervals_keep_negative_values_like_cskin() {
        let root =
            std::env::temp_dir().join(format!("tja-negative-interval-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("SkinConfig.ini"),
            "Game_Balloon_Combo_Number_Interval=-45,-3\nGame_Balloon_Number_Interval=-55,-4\n",
        )
        .unwrap();
        let skin = RollSkin::load(
            Path::new("__missing_skin__"),
            &SkinConfig::load(&root).unwrap(),
        );
        assert_eq!(skin.combo_interval, (-45., -3.));
        assert_eq!(skin.number_interval, (-55., -4.));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn combo_digits_use_reference_coordinates_for_every_skin_and_digit_count() {
        for name in ["skins/pocket-simple", "open-taiko", "skins/jpn-nijiiro"] {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/src/main/assets")
                .join(name);
            if !dir.is_dir() {
                eprintln!("skip: {name} skin is not present");
                continue;
            }
            let mut skin = RollSkin::load(&dir, &SkinConfig::load(&dir).unwrap());
            // Audit the OpenTaiko-parity layout path explicitly; skins may opt
            // into the centered anchor instead (Pocket Simple does).
            skin.combo_number_centered = false;
            // Exercise both Y spacing and distinct four-digit coordinates.
            skin.combo_interval.1 = -3.;
            skin.combo_positions[2] = (191., 67.);
            skin.combo_positions[4] = (333., 91.);
            for combo in [50, 100, 1200, 12300] {
                for (elapsed, cell) in [(140., 1), (210., 2), (500., 2), (2730., 1)] {
                    for gs in [0.5, 1.0] {
                        let mut draws = Vec::new();
                        skin.visit_combo(Some((combo, elapsed)), gs, &mut |d| {
                            draws.push(d);
                            true
                        });
                        let digits = combo.to_string();
                        let n = digits.len();
                        let p = skin.combo_positions[if combo < 1000 { 1 } else { 2 }];
                        assert_eq!(draws.len(), n + 2);
                        for (i, digit) in digits.bytes().rev().enumerate() {
                            let d = draws[i + 1];
                            let delta = (n - i) as f32;
                            assert_eq!(
                                d.source,
                                (
                                    (digit - b'0') as usize * skin.combo_cell.0 as usize,
                                    0,
                                    skin.combo_cell.0 as usize,
                                    skin.combo_cell.1 as usize
                                )
                            );
                            assert_eq!(
                                d.destination,
                                (
                                    (p.0 + skin.combo_interval.0 * delta) * gs,
                                    (p.1 + skin.combo_interval.1 * delta) * gs,
                                    skin.combo_cell.0 as f32 * gs,
                                    skin.combo_cell.1 as f32 * gs
                                )
                            );
                        }
                        let text = skin.combo_positions[if combo < 1000 { 3 } else { 4 }];
                        assert_eq!(
                            draws[n + 1].destination.0,
                            (text.0 + 6. - cell as f32 * 3.) * gs
                        );
                        assert_eq!(draws[n + 1].destination.1, text.1 * gs);
                    }
                }
            }
        }
    }
    #[test]
    fn pocket_simple_combo_digits_stay_centered_in_the_bubble() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let skin = RollSkin::load(&dir, &SkinConfig::load(&dir).unwrap());
        assert!(
            skin.combo_number_centered,
            "Pocket Simple must opt into centered bubble digits"
        );
        let anchor = skin.combo_positions[1].0;
        let anchor_ex = skin.combo_positions[2].0;
        assert_eq!(anchor, anchor_ex);
        let cell = skin.combo_cell.0 as f32;
        let interval = skin.combo_interval.0;
        for combo in [1u32, 50, 123, 999, 1000, 12345] {
            let anchor = if combo < 1000 { anchor } else { anchor_ex };
            for gs in [0.5, 1.0] {
                let mut draws = Vec::new();
                skin.visit_combo(Some((combo as i64, 500.)), gs, &mut |d| {
                    draws.push(d);
                    true
                });
                let n = combo.to_string().len();
                let expected_left = anchor - ((n as f32 - 1.0) * interval + cell) / 2.0;
                let digits = draws[1..n + 1].to_vec();
                assert_eq!(digits.len(), n);
                for (i, d) in digits.iter().enumerate() {
                    assert_eq!(
                        d.destination.0,
                        (expected_left + (n as f32 - 1.0 - i as f32) * interval) * gs
                    );
                    assert_eq!(d.source.2 as f32, cell);
                }
                let ink_center =
                    (digits[0].destination.0 + digits[n - 1].destination.0 + cell * gs) / 2.0;
                assert!(
                    (ink_center - anchor * gs).abs() < 0.001,
                    "strip center {ink_center} must equal {anchor} at {gs} gs for combo {combo}"
                );
            }
        }
    }
    #[test]
    fn combo_balloon_shows_milestone_digits_then_expires() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        if !dir.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let skin = RollSkin::load(&dir, &SkinConfig::load(&dir).unwrap());
        let mut commands = Vec::new();
        skin.visit_combo(Some((100, 500.)), 1., &mut |c| {
            commands.push(c);
            true
        });
        assert_eq!(
            commands
                .iter()
                .filter(|c| c.texture == GameplaySpriteTexture::ComboBalloonNumber)
                .count(),
            4
        );
        assert_eq!(commands[0].texture, GameplaySpriteTexture::ComboBalloon);
        let mut after = 0;
        skin.visit_combo(Some((100, 2870.)), 1., &mut |_| {
            after += 1;
            true
        });
        assert_eq!(after, 0);
    }
    #[test]
    fn current_balloon_character_uses_source_two_tenths_of_a_second() {
        let dir = Path::new("../../app/src/main/assets/skins/pocket-simple");
        if !dir
            .join("Graphics/11_Characters/0/CharaConfig.txt")
            .is_file()
        {
            eprintln!("skip: pocket-simple character art is not present");
            return;
        }
        let skin = RollSkin::load(dir, &SkinConfig::load(dir).unwrap());
        assert!(skin.actor_current);
        assert_eq!(skin.actor_duration(12), 200.0);
        let actor = BalloonActorDraw {
            kind: NoteType::Balloon,
            phase: 0,
            elapsed_ms: 100.0,
            entry_elapsed_ms: 500.0,
            position_offset: (0.0, 0.0),
        };
        let mut index = None;
        skin.visit_actor(actor, (1280.0, 720.0), 1.0, &mut |draw| {
            index = draw.dynamic_texture_index;
            true
        });
        assert_eq!(index, Some(6));
    }
    #[test]
    fn simplestyle_roll_digits_use_actual_sheet_dimensions() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        if !dir.is_dir() {
            eprintln!("skip: the open-taiko asset is not present");
            return;
        }
        let skin = RollSkin::load(&dir, &SkinConfig::load(&dir).unwrap());
        let hud = RollHudDraw {
            kind: NoteType::Roll,
            hits: 123,
            total: 0,
            frame_elapsed_ms: 400.0,
            hit_elapsed_ms: 200.0,
            position_offset: (0.0, 0.0),
        };
        let mut count = 0;
        skin.visit_hud(hud, 1.0, &mut |draw| {
            if draw.texture == GameplaySpriteTexture::RollNumber {
                count += 1;
                assert_eq!(draw.source.3, 112);
            }
            true
        });
        assert_eq!(count, 3);
    }
    #[test]
    fn roll_and_balloon_digits_use_reference_anchors_for_every_digit_count() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let config = SkinConfig::load(&dir).unwrap();
        let skin = RollSkin::load(&dir, &config);
        for kind in [NoteType::Roll, NoteType::Balloon, NoteType::FuseRoll] {
            for number in [1, 12, 123, 1234] {
                let hud = RollHudDraw {
                    kind,
                    hits: if kind.is_balloon() { 1 } else { number },
                    total: if kind.is_balloon() {
                        (number + 1) as i32
                    } else {
                        0
                    },
                    frame_elapsed_ms: 400.0,
                    hit_elapsed_ms: 200.0,
                    position_offset: (0.0, 0.0),
                };
                let mut digits = Vec::new();
                skin.visit_hud(hud, 1.0, &mut |d| {
                    if matches!(
                        d.texture,
                        GameplaySpriteTexture::RollNumber
                            | GameplaySpriteTexture::FuseBalloonNumber
                    ) {
                        digits.push(d)
                    }
                    true
                });
                let n = number.to_string().len();
                assert_eq!(digits.len(), n);
                let pos = if kind.is_balloon() {
                    skin.balloon_number
                } else {
                    skin.roll_number
                };
                let scale = if kind.is_balloon() {
                    skin.balloon_scale
                } else {
                    skin.roll_scale
                };
                for (i, d) in digits.iter().enumerate() {
                    let offset = i as f32 - n as f32 / 2.;
                    assert_eq!(d.destination.0, pos.0 - skin.number_interval.0 * offset);
                    assert_eq!(
                        d.destination.1,
                        pos.1 - skin.number_interval.1 * offset - d.source.3 as f32 * scale
                    );
                }
            }
        }
    }

    #[test]
    fn kusudama_number_matches_cactimplballoon_anchor_and_scale() {
        // CActImplBalloon.cs:236-253: width = sheet/10, offset = j - (len-2)/2,
        // x - width*offset, bottom at Game_Kusudama_Number_Y, scaled by
        // Game_Balloon_Balloon_Number_Scale.
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        if !dir.is_dir() {
            eprintln!("skip: the open-taiko asset is not present");
            return;
        }
        let skin = RollSkin::load(&dir, &SkinConfig::load(&dir).unwrap());
        assert_eq!(
            skin.kusudama_number_pos,
            (960., 530.),
            "OWM SkinConfig's own value"
        );
        let sheet = skin.kusudama_number.as_ref().unwrap();
        let width = sheet.width as f32 / 10.;
        for number in [1, 13, 123] {
            let hud = RollHudDraw {
                kind: NoteType::Kusudama,
                hits: 0,
                total: number,
                frame_elapsed_ms: 400.0,
                hit_elapsed_ms: 200.0,
                position_offset: (0.0, 0.0),
            };
            let mut digits = Vec::new();
            skin.visit_hud(hud, 1.0, &mut |draw| {
                if draw.texture == GameplaySpriteTexture::KusudamaNumber {
                    digits.push(draw);
                }
                true
            });
            let n = number.to_string().len();
            assert_eq!(
                digits.len(),
                n,
                "a kusudama shows its count before the first hit"
            );
            for (index, draw) in digits.iter().enumerate() {
                let offset = index as f32 - (n as f32 - 2.) / 2.;
                assert_eq!(
                    draw.destination.0,
                    skin.kusudama_number_pos.0 - width * offset
                );
                assert_eq!(
                    draw.destination.1,
                    skin.kusudama_number_pos.1 - draw.source.3 as f32 * skin.balloon_scale
                );
                assert_eq!(draw.destination.2, width * skin.balloon_scale);
            }
        }
    }

    #[test]
    fn kusudama_character_uses_dedicated_phases_and_reference_entry_exit_motion() {
        let mut skin = RollSkin::load(Path::new("__missing_skin__"), &SkinConfig::default());
        skin.actor = std::array::from_fn(|_| vec![Texture::solid(2, 2, 0xFFFF0000)]);
        skin.kusudama_actor = std::array::from_fn(|phase| {
            (0..4)
                .map(|frame| Texture::solid(2, 2, 0xFF000000 | (phase * 4 + frame + 1) as u32))
                .collect()
        });
        assert_eq!(skin.kusudama_actor_pos, (240.0, 0.0), "CSkin.cs:6963-6964");
        assert_eq!(skin.kusudama_actor_scale, 0.96, "CSkin.cs:6954");
        skin.kusudama_actor_pos = (400.0, 420.0);
        let mut actor = BalloonActorDraw {
            kind: NoteType::Kusudama,
            phase: 3,
            elapsed_ms: 200.0,
            entry_elapsed_ms: 400.0,
            position_offset: (300.0, 200.0),
        };
        let draw = |actor| {
            let mut draws = Vec::new();
            assert!(skin.visit_actor(actor, (1280.0, 720.0), 1.0, &mut |draw| {
                draws.push(draw);
                true
            }));
            assert_eq!(draws.len(), 1);
            draws[0]
        };
        let idle = draw(actor);
        assert_eq!(idle.texture, GameplaySpriteTexture::KusudamaCharaIdle);
        assert_eq!(idle.dynamic_texture_index, Some(2));
        assert!((idle.destination.0 - 400.0).abs() < 0.001);
        assert!(
            (idle.destination.1 - 420.0).abs() < 0.001,
            "Kusudama must ignore JPOS"
        );
        actor.entry_elapsed_ms = 0.0;
        let entering = draw(actor);
        assert_eq!(entering.destination, (-240.0, 60.0, 1.92, 1.92));
        actor.phase = 0;
        actor.elapsed_ms = 100.0;
        assert_eq!(draw(actor).dynamic_texture_index, Some(2));
        actor.entry_elapsed_ms = 200.0;
        let entry_tick = draw(actor);
        actor.entry_elapsed_ms = 200.3;
        assert_eq!(
            draw(actor).destination,
            entry_tick.destination,
            "entry keeps CCounter's 0.4ms integer ticks"
        );
        actor.phase = 1;
        actor.elapsed_ms = 500.0;
        let broke = draw(actor);
        assert_eq!(broke.texture, GameplaySpriteTexture::KusudamaCharaBroke);
        assert_eq!(broke.dynamic_texture_index, Some(2));
        assert!((broke.destination.0 + 240.0).abs() < 0.001);
        assert!(
            (broke.destination.1 - (420.0 - 360.0 * std::f32::consts::FRAC_1_SQRT_2)).abs() < 0.001
        );
        actor.phase = 2;
        actor.elapsed_ms = 375.0;
        let miss = draw(actor);
        assert_eq!(miss.texture, GameplaySpriteTexture::KusudamaCharaMiss);
        assert_eq!(
            miss.dynamic_texture_index,
            Some(3),
            "miss frames advance at twice the counter"
        );
        // CActImplCharacter.cs:518 falls at twice the rate this used to.
        assert_eq!(miss.destination, (400.0, 1140.0, 1.92, 1.92));
        actor.elapsed_ms = 500.0;
        assert!(!skin.actor_active(actor));
        let mut count = 0;
        assert!(skin.visit_actor(actor, (1280.0, 720.0), 1.0, &mut |_| {
            count += 1;
            true
        }));
        assert_eq!(count, 0);
    }

    #[test]
    fn missing_kusudama_images_do_not_substitute_ordinary_balloon_characters() {
        let mut skin = RollSkin::load(Path::new("__missing_skin__"), &SkinConfig::default());
        skin.actor = std::array::from_fn(|_| vec![Texture::solid(2, 2, 0xFFFF0000)]);
        let actor = BalloonActorDraw {
            kind: NoteType::Kusudama,
            phase: 3,
            elapsed_ms: 100.0,
            entry_elapsed_ms: 400.0,
            position_offset: (0.0, 0.0),
        };
        assert!(
            skin.actor_active(actor),
            "the normal character stays hidden even without dedicated frames"
        );
        let mut count = 0;
        skin.visit_actor(actor, (1280.0, 720.0), 1.0, &mut |_| {
            count += 1;
            true
        });
        assert_eq!(count, 0);
    }

    #[test]
    fn kusudama_phase_commands_draw_the_same_pixels_and_long_strips_remain_cpu_renderable() {
        let root = Path::new("../../app/src/main/assets/skins/pocket-simple");
        let mut game = super::super::GameSkin::load(root).unwrap();
        game.roll_skin.kusudama_actor_pos = (20.0, 20.0);
        game.roll_skin.kusudama_actor_scale = 1.0;
        game.roll_skin.kusudama_actor = std::array::from_fn(|phase| {
            (0..130)
                .map(|index| Texture::solid(2, 2, 0xFF000000 | (phase * 130 + index + 1) as u32))
                .collect()
        });
        for (phase, elapsed, index) in [
            (0, 0.0, 0),
            (1, 0.0, 0),
            (2, 0.0, 0),
            (3, 0.0, 0),
            (3, 399.0, 129),
        ] {
            let actor = BalloonActorDraw {
                kind: NoteType::Kusudama,
                phase,
                elapsed_ms: elapsed,
                entry_elapsed_ms: 400.0,
                position_offset: (100.0, 100.0),
            };
            let mut cpu = vec![0; 64 * 64];
            game.draw_balloon_actor(&mut tja_render::Frame::new(&mut cpu, 64, 64), actor, 1.0);
            let mut commands = vec![0; 64 * 64];
            game.visit_balloon_actor(actor, 1.0, &mut |draw| {
                game.draw_gameplay_sprite(&mut tja_render::Frame::new(&mut commands, 64, 64), draw);
                true
            });
            assert_eq!(cpu, commands);
            assert_eq!(cpu.iter().filter(|pixel| **pixel != 0).count(), 4);
            assert_eq!(
                cpu[20 * 64 + 20],
                0xFF000000 | (phase * 130 + index + 1) as u32
            );
        }
    }

    #[test]
    fn fuse_and_kusudama_hud_use_dedicated_sheets_and_reference_number_geometry() {
        let root = Path::new("../../app/src/main/assets/skins/pocket-simple");
        let config = SkinConfig::load(root).unwrap();
        let mut skin = RollSkin::load(root, &config);
        skin.balloon = Some(Texture::solid(20, 20, 0xFF112233));
        skin.breaking = (0..6)
            .map(|_| Some(Texture::solid(20, 20, 0xFF112233)))
            .collect();
        skin.fuse_frame = Some(Texture::solid(20, 30, 0xFFFF0000));
        skin.fuse_number = Some(Texture::solid(100, 20, 0xFFFF0000));
        skin.kusudama_number = Some(Texture::solid(100, 20, 0xFF00FF00));
        skin.balloon_frame = (50.0, 60.0);
        skin.balloon_number = (70.0, 100.0);
        skin.kusudama_number_pos = (200.0, 300.0);
        skin.number_interval = (9.0, 0.0);
        skin.balloon_scale = 0.5;
        let mut hud = RollHudDraw {
            kind: NoteType::FuseRoll,
            hits: 3,
            total: 15,
            frame_elapsed_ms: 500.0,
            hit_elapsed_ms: 28.0,
            position_offset: (7.0, 11.0),
        };
        let mut draws = Vec::new();
        assert!(skin.visit_hud(hud, 1.0, &mut |draw| {
            draws.push(draw);
            true
        }));
        assert_eq!(draws.len(), 3);
        assert_eq!(draws[0].texture, GameplaySpriteTexture::FuseBalloonFrame);
        assert_eq!(draws[0].destination, (57.0, 71.0, 20.0, 30.0));
        assert_eq!(draws[1].texture, GameplaySpriteTexture::FuseBalloonNumber);
        assert_eq!(draws[1].source, (20, 0, 10, 20)); // low digit 2 of remaining 12
        assert_eq!(draws[1].destination.0, 86.0);
        assert!((draws[1].destination.1 - 97.72).abs() < 0.001);
        assert!((draws[1].destination.3 - 13.28).abs() < 0.001);
        assert_eq!(draws[2].source, (10, 0, 10, 20));
        hud.kind = NoteType::Kusudama;
        draws.clear();
        assert!(skin.visit_hud(hud, 1.0, &mut |draw| {
            draws.push(draw);
            true
        }));
        assert_eq!(
            draws.len(),
            2,
            "kusudama draws neither balloon frame nor breaking images"
        );
        assert!(draws
            .iter()
            .all(|draw| draw.texture == GameplaySpriteTexture::KusudamaNumber));
        assert_eq!(draws[0].destination, (200.0, 290.0, 5.0, 10.0));
        assert_eq!(draws[1].destination, (190.0, 290.0, 5.0, 10.0));
        hud.hits = 15;
        draws.clear();
        assert!(skin.visit_hud(hud, 1.0, &mut |draw| {
            draws.push(draw);
            true
        }));
        assert!(draws.is_empty(), "completed count must disappear");
    }

    /// Mirrors the visit_hud number loop geometry: the draw-order digits from
    /// `open_taiko_digit_order` through the OpenTaiko _nbDisplay offset
    /// formula. Reading the placed digits left-to-right must spell the number
    /// normally.
    fn rendered_left_to_right(number: i64, interval: f32) -> String {
        let digits = open_taiko_digit_order(number);
        let anchor = 100.0_f32;
        let mut placed: Vec<(f32, char)> = digits
            .bytes()
            .enumerate()
            .map(|(index, byte)| {
                let offset = index as f32 - digits.len() as f32 / 2.0;
                (anchor - interval * offset, byte as char)
            })
            .collect();
        placed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        placed.into_iter().map(|(_, digit)| digit).collect()
    }

    #[test]
    fn digits_draw_least_significant_first() {
        assert_eq!(open_taiko_digit_order(12), "21");
        assert_eq!(open_taiko_digit_order(7), "7");
        assert_eq!(open_taiko_digit_order(-3), "0");
    }

    #[test]
    fn multi_digit_balloon_numbers_read_left_to_right() {
        assert_eq!(rendered_left_to_right(12, 55.0), "12");
        assert_eq!(rendered_left_to_right(10, 55.0), "10");
        assert_eq!(rendered_left_to_right(123, 55.0), "123");
        assert_eq!(rendered_left_to_right(7, 55.0), "7");
    }
}
