//! tja-skin: OpenTaiko skin loading — SkinConfig.ini with recursive
//! `#include`, resolution handling, texture decoding, and per-note sprite
//! cell math matching OpenTaiko's NotesManager (reference commit `56904e4`).

mod backdrop;
mod gogo;
mod score_rank;
pub mod scene;
mod mod_icons;
mod menu_assets;
mod runner;
pub mod config;
pub mod difficulty;
pub mod ending;
pub mod fonts;
pub mod lua;
mod kusudama;
mod menu_character;
mod puchi;
mod nameplate;
mod numbers;
pub mod play_options;
pub mod result;
mod roll;
pub mod select;
pub mod song_loading;
pub mod texture;

use std::collections::HashMap;
use std::time::Instant;
use tja_core::NoteType;
use tja_render::font::GlyphFont;
use tja_render::{decimal_digits, draw_decimal, BlendMode, ComboAnimationFrame, Frame, Texture};

use crate::lua::{LuaDrawCommand, LuaScript, LuaScriptError, ResolvedLuaDraw};
use crate::nameplate::NameplateSkin;

pub use config::SkinConfig;
pub use nameplate::{set_player_profile, DEFAULT_PLAYER_PROFILE};
pub use difficulty::{DifficultyBar, DifficultySkin};
pub use fonts::SkinFonts;
pub use menu_character::MenuCharacterCue;
pub use result::ResultSkin;
pub use select::{
    genre_index, BoxMotion, BoxTransition, SelectAnimation, SelectSkin, SelectionHudStats, SongBar,
    SongBarKind, SongBarOpen, SongScroll, SpecialSelectMode, CUSTOM_CHARTS_BACKGROUND_COLOR,
    CUSTOM_CHARTS_BACKGROUND_TYPE, CUSTOM_CHARTS_BAR_COLOR,
};
pub use texture::{decode_png, from_file, LoadError};

/// Fit optional character art into a skin-authored region, bottom aligned.
fn fitted_actor_rect(texture: &Texture, bounds: (u32,u32,u32,u32), gs: f32) -> (f32,f32,f32,f32) {
    let (x,y,w,h)=bounds;
    let scale=(w as f32/texture.width.max(1) as f32).min(h as f32/texture.height.max(1) as f32);
    // Snap logical extents before raster scaling so roundoff cannot spill a row.
    let width=(texture.width as f32*scale).round().min(w as f32);
    let height=(texture.height as f32*scale).round().min(h as f32);
    ((x as f32+(w as f32-width)/2.0)*gs,(y as f32+h as f32-height)*gs,width*gs,height*gs)
}

pub fn genre_panel_color(genre: &str) -> u32 {
    match genre.trim() {
        "アニメ" | "Anime" => 0xFFFF_A0FF,
        "クラシック" | "Classical" => 0xFFEC_B414,
        "バラエティ" | "Variety" => 0xFF30_E458,
        "どうよう" | "キッズ" | "Children & Folk" => 0xFFFE_C010,
        "ボーカロイド" | "VOCALOID" | "Vocaloid" => 0xFFC0_C8E0,
        "ゲームミュージック" | "ゲームバラエティ" | "Game Music" => 0xFFC0_82F0,
        "J-POP" | "POP" | "ポップス" => 0xFF40_C8E0,
        "ナムコオリジナル" => 0xFFFF_461C,
        "OpenTaikoオリジナル" | "OpenTaiko Original" => 0xFFF8_E828,
        "太鼓タワー" | "Taiko Towers" => 0xFFFE_C010,
        "段位道場" => 0xFF2A_78A0,
        _ => 0xFFE8_609C,
    }
}

impl GameSkin {
    /// Notes.png frame selection from CStage演奏ドラム画面.GetPxFaceTextureOffset.
    /// `musical_phase` is the current chart sixteenth-note index; the milestone
    /// age is measured from the 50- or 300-combo trigger.
    pub fn note_animation_row(
        &self,
        combo: u32,
        musical_phase: i64,
        milestone_elapsed_ms: Option<f64>,
    ) -> usize {
        note_animation_row(
            self.notes_animated,
            self.notes.height / self.notes_cell_h.max(1) as usize,
            combo,
            musical_phase,
            milestone_elapsed_ms,
        )
    }

    /// Draw the judge popup row (0=良, 1=可, 2=不可) with OpenTaiko's
    /// 410ms slide + fade timing. Judge.png is five rows of judge text
    /// images (CActImplJudgeText), not a persistent gameplay frame.
    pub fn draw_judge_popup(
        &self,
        frame: &mut Frame,
        row: usize,
        x: f32,
        y: f32,
        gs: f32,
        elapsed_ms: f32,
    ) {
        self.visit_judge_popup_sprites(row, x, y, gs, elapsed_ms, |command| {
            self.draw_gameplay_sprite(frame, command)
        });
    }

    /// Draw a normal SENote row above the note top-left (x, y).
    pub fn draw_senote(&self, frame: &mut Frame, row: usize, x: f32, y: f32, gs: f32) {
        let Some(tex) = &self.senotes else { return };
        draw_senote_texture(frame, tex, row, self.senote_cell, x, y, gs);
    }

    /// Draw the SENote sheet selected by OpenTaiko's note-type rules.
    pub fn draw_senote_for_note(
        &self,
        frame: &mut Frame,
        kind: NoteType,
        fixed_row: Option<i32>,
        x: f32,
        y: f32,
        gs: f32,
    ) {
        let Some((sheet, row)) = self.senote_sprite_for_note(kind, fixed_row) else {
            return;
        };
        let texture = match sheet {
            SenoteSheet::Main => self.senotes.as_ref(),
            SenoteSheet::Extension => self.senotes_extension.as_ref(),
        };
        if let Some(texture) = texture {
            draw_senote_texture(frame, texture, row, self.senote_cell, x, y, gs);
        }
    }

    /// Source sheet and row for the exact SENote sprite used by the software
    /// renderer; Android's hardware Canvas uses the same selection contract.
    pub fn senote_sprite_for_note(
        &self,
        kind: NoteType,
        fixed_row: Option<i32>,
    ) -> Option<(SenoteSheet, usize)> {
        let (sheet, row) = senote_source(kind, fixed_row)?;
        let texture = match sheet {
            SenoteSheet::Main => self.senotes.as_ref(),
            SenoteSheet::Extension => self.senotes_extension.as_ref(),
        }?;
        let (cell_w, cell_h) = (self.senote_cell.0 as usize, self.senote_cell.1 as usize);
        let top = row.checked_mul(cell_h)?;
        (cell_w > 0 && cell_h > 0 && cell_w <= texture.width && top + cell_h <= texture.height)
            .then_some((sheet, row))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn note_sprite_commands(
        &self,
        kind: NoteType,
        anim_row: usize,
        head: (f32, f32),
        roll_tail: Option<(f32, f32)>,
        target_radius: f32,
        show_body_tail: bool,
        fixed_senote: Option<i32>,
        show_adlib: bool,
        anchor_time_ms: f32,
        velocity: (f32, f32),
    ) -> Option<[Option<GameplaySpriteDraw>; 7]> {
        let cell_w = self.notes_cell_w as usize;
        let cell_h = self.notes_cell_h as usize;
        if cell_w == 0 || cell_h == 0 || !target_radius.is_finite() || target_radius <= 0.0 {
            return None;
        }
        let scale = target_radius * 2.0 / cell_h as f32;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let rows = self.notes.height / cell_h;
        if rows == 0 {
            return None;
        }
        let row = anim_row.min(rows - 1);
        let source_y = row * cell_h;
        let width = cell_w as f32 * scale;
        let height = cell_h as f32 * scale;
        let mut commands = [None; 7];
        let mut note_drawn = false;

        if let Some(tail) = roll_tail {
            match kind {
                NoteType::Balloon => {
                    let (sx, sy, sw, sh) = roll_cell_rect(&self.notes, 11, row, cell_w, cell_h, 2)?;
                    commands[0] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Notes,
                        (sx, sy, sw, sh),
                        (head.0, head.1, sw as f32 * scale, sh as f32 * scale),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    note_drawn = true;
                }
                NoteType::Kusudama => {
                    let texture = self.kusu.as_ref()?;
                    let kusu_rows = texture.height / cell_h;
                    let kusu_row = row.min(kusu_rows.saturating_sub(1));
                    let (sx, sy, sw, sh) = roll_cell_rect(texture, 0, kusu_row, cell_w, cell_h, 2)?;
                    commands[0] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Kusudama,
                        (sx, sy, sw, sh),
                        (head.0, head.1, sw as f32 * scale, sh as f32 * scale),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    note_drawn = true;
                }
                _ => {
                    if let Some(columns) = roll_columns(kind) {
                        let (texture, texture_slot) = match columns.texture {
                            RollTextureKind::Notes => (&self.notes, GameplaySpriteTexture::Notes),
                            RollTextureKind::FuseRoll => {
                                (self.fuse_roll.as_ref()?, GameplaySpriteTexture::FuseRoll)
                            }
                        };
                        let texture_rows = texture.height / cell_h;
                        if texture_rows == 0 {
                            return None;
                        }
                        if let Some(roll_commands) = roll_sprite_commands(
                            texture,
                            texture_slot,
                            columns,
                            cell_w,
                            cell_h,
                            row.min(texture_rows - 1),
                            head,
                            tail,
                            scale,
                            anchor_time_ms,
                            velocity,
                            show_body_tail,
                        ) {
                            commands[..3].copy_from_slice(&roll_commands);
                            note_drawn = true;
                        }
                    }
                }
            }
        }

        if !note_drawn {
            match kind {
                NoteType::Mine => {
                    let texture = self.mine.as_ref()?;
                    commands[0] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Mine,
                        (0, 0, texture.width, texture.height),
                        (
                            head.0,
                            head.1,
                            texture.width as f32 * scale,
                            texture.height as f32 * scale,
                        ),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    note_drawn = true;
                }
                NoteType::Kadon => {
                    let texture = self.swap.as_ref()?;
                    let swap_rows = texture.height / cell_h;
                    if swap_rows == 0 || texture.width < cell_w {
                        return None;
                    }
                    commands[0] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Swap,
                        (0, row.min(swap_rows - 1) * cell_h, cell_w, cell_h),
                        (head.0, head.1, width, height),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    note_drawn = true;
                }
                NoteType::Adlib => {
                    if show_adlib {
                        let texture = self.adlib.as_ref()?;
                        let adlib_rows = texture.height / cell_h;
                        if adlib_rows == 0 || texture.width < cell_w {
                            return None;
                        }
                        commands[0] = Some(animated_gameplay_sprite(
                            GameplaySpriteTexture::Adlib,
                            (0, row.min(adlib_rows - 1) * cell_h, cell_w, cell_h),
                            (head.0, head.1, width, height),
                            50.0 / 255.0,
                            anchor_time_ms,
                            velocity,
                            0.0,
                            false,
                        ));
                    }
                    note_drawn = true;
                }
                NoteType::Kusudama => {
                    let texture = self.kusu.as_ref()?;
                    let kusu_rows = texture.height / cell_h;
                    if kusu_rows == 0 || texture.width < cell_w {
                        return None;
                    }
                    commands[0] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Kusudama,
                        (0, row.min(kusu_rows - 1) * cell_h, cell_w, cell_h),
                        (head.0, head.1, width, height),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    note_drawn = true;
                }
                _ => {}
            }
        }

        if !note_drawn {
            let source_x = note_column(kind) * cell_w;
            if source_x.checked_add(cell_w)? > self.notes.width
                || source_y + cell_h > self.notes.height
            {
                return None;
            }
            commands[0] = Some(animated_gameplay_sprite(
                GameplaySpriteTexture::Notes,
                (source_x, source_y, cell_w, cell_h),
                (head.0, head.1, width, height),
                1.0,
                anchor_time_ms,
                velocity,
                0.0,
                false,
            ));
        }

        if kind.is_roll() && !kind.is_balloon() && kind != NoteType::FuseRoll {
            if let (Some(tail), Some(texture)) = (roll_tail, self.senotes.as_ref()) {
                let sw = self.senote_cell.0 as usize;
                let sh = self.senote_cell.1 as usize;
                let cut60 = sw * 60 / 136;
                let cut58 = sw * 58 / 136;
                let cut78 = sw * 78 / 136;
                let shift = if kind.big() { 26.0 } else { 0.0 };
                let y = head.1 + self.senote_offset.1 * scale;
                if show_body_tail && texture.height >= 10 * sh && texture.width >= cut58 + cut78 {
                    commands[4] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Senotes,
                        (cut60, 8 * sh, 1, sh),
                        (
                            head.0 + (90.0 + shift) * scale,
                            y,
                            (tail.0 - head.0 - (44.0 + shift) * scale).max(0.0),
                            sh as f32 * scale,
                        ),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    commands[5] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Senotes,
                        (0, 8 * sh, cut60, sh),
                        (
                            head.0 + (30.0 + shift) * scale,
                            y,
                            cut60 as f32 * scale,
                            sh as f32 * scale,
                        ),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                    commands[6] = Some(animated_gameplay_sprite(
                        GameplaySpriteTexture::Senotes,
                        (cut58, 9 * sh, cut78, sh),
                        (
                            tail.0 + 56.0 * scale,
                            tail.1 + self.senote_offset.1 * scale,
                            cut78 as f32 * scale,
                            sh as f32 * scale,
                        ),
                        1.0,
                        anchor_time_ms,
                        velocity,
                        0.0,
                        false,
                    ));
                }
            }
        }
        if let Some((sheet, senote_row)) = self.senote_sprite_for_note(kind, fixed_senote) {
            let senote_size = (self.senote_cell.0 as usize, self.senote_cell.1 as usize);
            let senote_height = self.senote_cell.1 as usize;
            let texture = match sheet {
                SenoteSheet::Main => GameplaySpriteTexture::Senotes,
                SenoteSheet::Extension => GameplaySpriteTexture::SenotesExtension,
            };
            commands[3] = Some(animated_gameplay_sprite(
                texture,
                (0, senote_row * senote_height, senote_size.0, senote_size.1),
                (
                    head.0 + self.senote_offset.0 * scale,
                    head.1 + self.senote_offset.1 * scale,
                    senote_size.0 as f32 * scale,
                    senote_size.1 as f32 * scale,
                ),
                1.0,
                anchor_time_ms,
                velocity,
                0.0,
                false,
            ));
        }
        if kind.is_roll() && !kind.is_balloon() && kind != NoteType::FuseRoll {
            commands.swap(3, 6);
            if kind.big() {
                if let Some(label) = commands[6].as_mut() {
                    label.destination.0 -= 2.0 * scale;
                }
            }
        }
        Some(commands)
    }

    pub fn tint_roll_commands(
        &self,
        commands: &mut [Option<GameplaySpriteDraw>],
        kind: NoteType,
        tint: u32,
        show_body: bool,
    ) {
        if !kind.is_roll() || kind.is_balloon() || self.roll_color_mode == 0 {
            return;
        }
        for (index, command) in commands.iter_mut().take(3).enumerate() {
            if self.roll_color_mode == 2 || (show_body && index < 2) {
                if let Some(command) = command {
                    command.tint = tint;
                }
            }
        }
    }

    /// Apply one sprite command with the same source alpha, opacity, and tint
    /// rules used by both the software and Android hardware paths.
    pub fn draw_gameplay_sprite(&self, frame: &mut Frame, command: GameplaySpriteDraw) -> bool {
        if matches!(command.texture, GameplaySpriteTexture::LuaBackground | GameplaySpriteTexture::KusudamaLua) {
            if let Some(asset) = command.dynamic_texture_index
                .and_then(|index| self.background_sprite_assets.get(index as usize))
                .filter(|asset| asset.texture.is_none())
            {
                // Host/software sprite replay only. Android uploads this path
                // during stage loading and never decodes it in this method.
                return texture::from_file(&asset.source_path)
                    .is_ok_and(|texture| draw_texture_gameplay_sprite(frame, &texture, command));
            }
        }
        let texture = match command.texture {
            GameplaySpriteTexture::Notes => Some(&self.notes),
            GameplaySpriteTexture::Senotes => self.senotes.as_ref(),
            GameplaySpriteTexture::SenotesExtension => self.senotes_extension.as_ref(),
            GameplaySpriteTexture::SoulExplosion => self.soul_explosion.as_ref(),
            GameplaySpriteTexture::HitExplosion => self.hit_explosion.as_ref(),
            GameplaySpriteTexture::HitExplosionBig => self.hit_explosion_big.as_ref(),
            GameplaySpriteTexture::Fireworks => self.roll_skin.fireworks.as_ref(),
            GameplaySpriteTexture::BalloonRainbow => self.roll_skin.rainbow.as_ref(),
            GameplaySpriteTexture::RollFrame => self.roll_skin.frame.as_ref(),
            GameplaySpriteTexture::BalloonFrame => self.roll_skin.balloon.as_ref(),
            GameplaySpriteTexture::RollNumber => self.roll_skin.number.as_ref(),
            GameplaySpriteTexture::BalloonPuchi => self.puchi.as_ref().map(|p| &p.texture),
            GameplaySpriteTexture::FuseBalloonFrame => self.roll_skin.fuse_frame.as_ref(),
            GameplaySpriteTexture::FuseBalloonNumber => self.roll_skin.fuse_number.as_ref(),
            GameplaySpriteTexture::KusudamaNumber => self.roll_skin.kusudama_number.as_ref(),
            GameplaySpriteTexture::KusudamaCharaBreaking
            | GameplaySpriteTexture::KusudamaCharaBroke
            | GameplaySpriteTexture::KusudamaCharaMiss
            | GameplaySpriteTexture::KusudamaCharaIdle => command.dynamic_texture_index.and_then(|index| {
                let phase = (command.texture as usize - GameplaySpriteTexture::KusudamaCharaBreaking as usize) / 128;
                self.roll_skin.kusudama_actor.get(phase).and_then(|frames| frames.get(index as usize))
            }),
            GameplaySpriteTexture::BalloonBreaking => command
                .dynamic_texture_index
                .and_then(|index| self.roll_skin.breaking.get(index as usize))
                .and_then(Option::as_ref),
            GameplaySpriteTexture::BalloonChara => {
                command.dynamic_texture_index.and_then(|index| {
                    self.roll_skin
                        .actor
                        .get(index as usize / 128)
                        .and_then(|frames| frames.get(index as usize % 128))
                })
            }
            GameplaySpriteTexture::HitFace => command
                .dynamic_texture_index
                .and_then(|index| self.hit_faces.get(index as usize))
                .and_then(Option::as_ref),
            GameplaySpriteTexture::ChipEffect => self.chip_effect.as_ref(),
            GameplaySpriteTexture::GogoLane => self.lane_gogo.as_ref(),
            GameplaySpriteTexture::GogoFire => self.gogo_effects.fire.as_ref(),
            GameplaySpriteTexture::GogoSplash => self.gogo_effects.splash.as_ref(),
            GameplaySpriteTexture::ScoreRankPopup => self.score_rank_popup.texture.as_ref(),
            GameplaySpriteTexture::LaneFlashRed => self.lane_flashes[0].as_ref(),
            GameplaySpriteTexture::LaneFlashBlue => self.lane_flashes[1].as_ref(),
            GameplaySpriteTexture::LaneFlashHit => self.lane_flashes[2].as_ref(),
            GameplaySpriteTexture::LaneFrame => self.taiko_frame.as_ref(),
            GameplaySpriteTexture::LaneFrameTower => self.tower_taiko_frame.as_ref().or(self.taiko_frame.as_ref()),
            GameplaySpriteTexture::LaneMainEdge => self.lane.as_ref().or(self.lane_gogo.as_ref()),
            GameplaySpriteTexture::LaneSubEdge => self.lane_sub.as_ref(),
            GameplaySpriteTexture::BarBranch => self.bar_branch.as_ref(),
            GameplaySpriteTexture::LevelUp => self.level_change[0].as_ref(),
            GameplaySpriteTexture::LevelDown => self.level_change[1].as_ref(),
            GameplaySpriteTexture::BranchBaseNormal => self.branch_bases[0].as_ref(),
            GameplaySpriteTexture::BranchBaseExpert => self.branch_bases[1].as_ref(),
            GameplaySpriteTexture::BranchBaseMaster => self.branch_bases[2].as_ref(),
            GameplaySpriteTexture::BranchTextNormal => self.branch_texts[0].as_ref(),
            GameplaySpriteTexture::BranchTextExpert => self.branch_texts[1].as_ref(),
            GameplaySpriteTexture::BranchTextMaster => self.branch_texts[2].as_ref(),
            GameplaySpriteTexture::ComboBalloon => self.roll_skin.combo.as_ref(),
            GameplaySpriteTexture::ComboBalloonNumber => self.roll_skin.combo_number.as_ref(),
            GameplaySpriteTexture::Runner => self.runner.as_ref().map(|runner|&runner.texture),
            GameplaySpriteTexture::HitBomb => self.hit_bomb.as_ref(),
            GameplaySpriteTexture::GaugeNormaBase => self.gauge_norma_base.as_ref(),
            GameplaySpriteTexture::GaugeKillzone => self.gauge_killzone.as_ref(),
            GameplaySpriteTexture::GaugeBase => self.gauge_base.as_ref(),
            GameplaySpriteTexture::GaugeFill => self.gauge.as_ref(),
            GameplaySpriteTexture::GaugeClear => self.clear.as_ref(),
            GameplaySpriteTexture::GaugeSoul => self.soul.as_ref(),
            GameplaySpriteTexture::GaugeSoulFire => self.soul_fire.as_ref(),
            GameplaySpriteTexture::GaugeRainbow => self.gauge_rainbow.get(command.dynamic_texture_index.unwrap_or(0) as usize),
            GameplaySpriteTexture::GaugeLine => self.gauge_line.as_ref(),
            GameplaySpriteTexture::EndingLua => None,
            GameplaySpriteTexture::TaikoDonFlash => self.taiko_don.as_ref(),
            GameplaySpriteTexture::TaikoKaFlash => self.taiko_ka.as_ref(),
            GameplaySpriteTexture::Score => self.score.as_ref(),
            GameplaySpriteTexture::ScoreAdd => self.score_add.as_ref(),
            GameplaySpriteTexture::Combo => self.combo.as_ref(),
            GameplaySpriteTexture::ComboBig => self.combo_big.as_ref(),
            GameplaySpriteTexture::ComboMidium => self.combo_midium.as_ref(),
            GameplaySpriteTexture::ComboHuge => self.combo_huge.as_ref(),
            GameplaySpriteTexture::ComboText => self.combo_text.as_ref(),
            GameplaySpriteTexture::ComboGuide0 => self.combo_guides[0].as_ref(),
            GameplaySpriteTexture::ComboGuide1 => self.combo_guides[1].as_ref(),
            GameplaySpriteTexture::ComboGuide2 => self.combo_guides[2].as_ref(),
            GameplaySpriteTexture::ComboEffect => self.combo_effect.as_ref(),
            GameplaySpriteTexture::JudgePopup => self.judge.as_ref(),
            GameplaySpriteTexture::Mine => self.mine.as_ref(),
            GameplaySpriteTexture::Swap => self.swap.as_ref(),
            GameplaySpriteTexture::Adlib => self.adlib.as_ref(),
            GameplaySpriteTexture::Kusudama => self.kusu.as_ref(),
            GameplaySpriteTexture::FuseRoll => self.fuse_roll.as_ref(),
            GameplaySpriteTexture::Bar => self.bar.as_ref(),
            GameplaySpriteTexture::LuaBackground | GameplaySpriteTexture::KusudamaLua => command
                .dynamic_texture_index
                .and_then(|index| self.background_sprite_assets.get(index as usize))
                .and_then(|asset| asset.texture.as_ref()),
            // The FIFO curtain is drawn from song_loading::FifoStart by the
            // session, never through GameSkin's sprite table.
            GameplaySpriteTexture::FifoFade
            | GameplaySpriteTexture::FifoBg
            | GameplaySpriteTexture::FifoBgWait
            | GameplaySpriteTexture::FifoPlate
            | GameplaySpriteTexture::FifoChara
            | GameplaySpriteTexture::PanelLabels
            | GameplaySpriteTexture::TaikoHud | GameplaySpriteTexture::CharacterLayer => None,
        };
        let Some(texture) = texture else { return false };
        draw_texture_gameplay_sprite(frame, texture, command)
    }

    /// The P1 dynamic gauge/labels and drum flash as immutable sprite draws.
    /// Both software and Android Canvas paths share these exact crops/anchors.
    pub fn gauge_taiko_sprite_commands(
        &self,
        gauge_value: f32,
        taiko_pad_brightness: [u8; 4],
        gs: f32,
    ) -> [Option<GameplaySpriteDraw>; 8] {
        let mut commands = [None; 8];
        let (x, y) = self.gauge_pos;
        if let Some(base) = &self.gauge_base {
            let (width, height) = if self.format == crate::config::SkinFormat::OpenTaiko05 {
                (
                    (self.gauge_rect.2 as usize).min(base.width),
                    (self.gauge_rect.3 as usize).min(base.height),
                )
            } else {
                (base.width, base.height)
            };
            commands[0] = Some(static_gameplay_sprite(
                GameplaySpriteTexture::GaugeBase,
                (0, 0, width, height),
                (x * gs, y * gs, width as f32 * gs, height as f32 * gs),
                1.0,
            ));
        }
        if let Some(fill) = &self.gauge {
            let (sx, sy, sw, sh) = self.gauge_rect;
            let source_x = sx as usize;
            let source_y = sy as usize;
            let source_w = (sw as usize).min(fill.width.saturating_sub(source_x));
            let source_h = (sh as usize).min(fill.height.saturating_sub(source_y));
            let fill_w = (gauge_value.clamp(0.0, 100.0) / 2.0) as usize * (source_w / 50);
            if fill_w > 0 && source_h > 0 {
                commands[1] = Some(static_gameplay_sprite(
                    GameplaySpriteTexture::GaugeFill,
                    (source_x, source_y, fill_w, source_h),
                    (
                        (x + sx as f32) * gs,
                        (y + sy as f32) * gs,
                        fill_w as f32 * gs,
                        source_h as f32 * gs,
                    ),
                    1.0,
                ));
            }
        }
        let embedded_clear =
            (self.format == crate::config::SkinFormat::OpenTaiko05 && self.clear.is_none())
            || self.clear.as_ref().is_some_and(|t|t.width >= (self.gauge_rect.0+self.gauge_rect.2) as usize && t.height >= (self.gauge_rect.1+self.gauge_rect.3) as usize);
        let label = if self.gauge_type != tja_core::GaugeType::Normal {
            self.gauge_killzone.as_ref()
        } else if embedded_clear { self.gauge.as_ref() } else { self.clear.as_ref() };
        if let Some(clear) = label
        {
            let cleared = if self.gauge_type==tja_core::GaugeType::Normal {gauge_value >= self.gauge_norma} else {gauge_value<30.};
            let (sx, sy, sw, sh) = if cleared {
                if embedded_clear {
                    self.clear_text_rect
                } else {
                    self.clear_text_clear_rect
                }
            } else if embedded_clear {
                self.clear_text_clear_rect
            } else {
                self.clear_text_rect
            };
            if sw > 0 && sh > 0 && (sx as usize) < clear.width && (sy as usize) < clear.height {
                let sw = (sw as usize).min(clear.width - sx as usize);
                let sh = (sh as usize).min(clear.height - sy as usize);
                commands[2] = Some(static_gameplay_sprite(
                    if self.gauge_type != tja_core::GaugeType::Normal {
                        GameplaySpriteTexture::GaugeKillzone
                    } else if embedded_clear {
                        GameplaySpriteTexture::GaugeFill
                    } else {
                        GameplaySpriteTexture::GaugeClear
                    },
                    (sx as usize, sy as usize, sw, sh),
                    (
                        self.clear_text_pos.0 * gs,
                        self.clear_text_pos.1 * gs,
                        sw as f32 * gs,
                        sh as f32 * gs,
                    ),
                    1.0,
                ));
            }
        }
        if let Some(soul) = &self.soul {
            let source_h = (soul.height / 2).max(1);
            commands[3] = Some(static_gameplay_sprite(
                GameplaySpriteTexture::GaugeSoul,
                (0, if gauge_value >= self.gauge_norma { 0 } else { source_h }, soul.width, source_h),
                (
                    self.soul_pos.0 * gs,
                    self.soul_pos.1 * gs,
                    soul.width as f32 * gs,
                    source_h as f32 * gs,
                ),
                1.0,
            ));
        }
        // OpenTaiko draws Ka-left, Ka-right, Don-left, then Don-right. Each
        // input owns one half of its source sheet and its own fade counter.
        let pads = [
            (
                2,
                false,
                GameplaySpriteTexture::TaikoKaFlash,
                self.taiko_ka.as_ref(),
            ),
            (
                3,
                true,
                GameplaySpriteTexture::TaikoKaFlash,
                self.taiko_ka.as_ref(),
            ),
            (
                0,
                false,
                GameplaySpriteTexture::TaikoDonFlash,
                self.taiko_don.as_ref(),
            ),
            (
                1,
                true,
                GameplaySpriteTexture::TaikoDonFlash,
                self.taiko_don.as_ref(),
            ),
        ];
        for (index, (pad, right, slot, texture)) in pads.into_iter().enumerate() {
            let Some(texture) = texture else { continue };
            let brightness = taiko_pad_brightness[pad].min(8);
            if brightness == 0 {
                continue;
            }
            let half_width = texture.width / 2;
            if half_width == 0 {
                continue;
            }
            let source_x = if right { half_width } else { 0 };
            let width = half_width.min(texture.width - source_x);
            let x = self.taiko_pos.0 + if right { half_width as f32 } else { 0.0 };
            let opacity = (f32::from(brightness) * 73.0 / 255.0).min(1.0);
            commands[4 + index] = Some(static_gameplay_sprite(
                slot,
                (source_x, 0, width, texture.height),
                (
                    x * gs,
                    self.taiko_pos.1 * gs,
                    width as f32 * gs,
                    texture.height as f32 * gs,
                ),
                opacity,
            ));
        }
        commands
    }

    /// CActImplGauge: base/fill, two cross-faded rainbow frames at MAX, then line.
    pub fn visit_gauge_fill_sprites(&self, gauge: f32, now_ms: f64, gs: f32,
        emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        self.visit_gauge_with_perfect(gauge, now_ms, gs, 0, emit)
    }

    pub fn visit_gauge_with_perfect(&self, gauge: f32, now_ms: f64, gs: f32, perfect: i64,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        let layers = self.gauge_taiko_sprite_commands(gauge, [0;4], gs);
        if let Some(base) = layers[0] { if !emit(base) { return false; } }
        if self.gauge_type == tja_core::GaugeType::Normal {
            if let Some(texture) = &self.gauge_norma_base {
                let (sx,sy,w,h)=self.gauge_rect;
                let start=(w as f32 * (self.gauge_norma-2.).max(0.)/100.) as usize;
                let sw=(w as usize-start).min(texture.width.saturating_sub(sx as usize+start));
                if sw>0 && !emit(static_gameplay_sprite(GameplaySpriteTexture::GaugeNormaBase,
                    (sx as usize+start,sy as usize,sw,(h as usize).min(texture.height.saturating_sub(sy as usize))),
                    ((self.gauge_pos.0+start as f32)*gs,self.gauge_pos.1*gs,sw as f32*gs,h as f32*gs),1.)) {return false;}
            }
        }
        let separate_clear=self.clear.as_ref().filter(|texture|self.format==crate::config::SkinFormat::Current
            && texture.width >= (self.gauge_rect.0+self.gauge_rect.2) as usize && texture.height >= (self.gauge_rect.1+self.gauge_rect.3) as usize);
        if let Some(mut fill) = layers[1] {
            if self.gauge_type==tja_core::GaugeType::Normal && separate_clear.is_some() {
                let width=(self.gauge_rect.2 as f32*(self.gauge_norma-2.).max(0.)/100.) as usize;
                fill.source.2=fill.source.2.min(width); fill.destination.2=fill.source.2 as f32*gs;
            }
            if fill.source.2>0 && !emit(fill) {return false;}
        }
        if self.gauge_type==tja_core::GaugeType::Normal && gauge>=self.gauge_norma && !(gauge>=100. && !self.gauge_rainbow.is_empty()) {
            if let Some(texture)=separate_clear {
                let (sx,sy,w,h)=self.gauge_rect;
                let start=(w as f32*(self.gauge_norma-2.).max(0.)/100.) as usize;
                let filled=((gauge.clamp(0.,100.)/2.).floor()*(w as f32/50.)) as usize;
                let width=filled.saturating_sub(start).min(texture.width.saturating_sub(sx as usize+start));
                let height=(h as usize).min(texture.height.saturating_sub(sy as usize));
                if width>0 && height>0 && !emit(static_gameplay_sprite(GameplaySpriteTexture::GaugeClear,
                    (sx as usize+start,sy as usize,width,height),((self.gauge_pos.0+start as f32)*gs,self.gauge_pos.1*gs,width as f32*gs,height as f32*gs),1.)){return false;}
            }
        }
        if self.gauge_type == tja_core::GaugeType::Normal && gauge >= 100.0 && !self.gauge_rainbow.is_empty() {
            let timer = self.gauge_rainbow_timer;
            let time = now_ms.max(0.0).floor();
            let index = (time / timer).floor() as usize % self.gauge_rainbow.len();
            let alpha = ((time % timer) * 255.0 / (timer - 1.0)).floor() as f32 / 255.0;
            for (index, opacity) in [(index, 1.0), ((index + 1) % self.gauge_rainbow.len(), alpha)] {
                let texture = &self.gauge_rainbow[index];
                let mut command = static_gameplay_sprite(GameplaySpriteTexture::GaugeRainbow,
                    (0, 0, texture.width, texture.height),
                    (self.gauge_pos.0 * gs, self.gauge_pos.1 * gs,
                        texture.width as f32 * gs, texture.height as f32 * gs), opacity);
                command.dynamic_texture_index = Some(index as u16);
                if !emit(command) { return false; }
            }
        }
        if self.gauge_type == tja_core::GaugeType::Extreme {
            if let Some(texture) = &self.gauge_killzone {
                let (sx,sy,w,h)=self.gauge_rect;
                let width=(w as f32*self.gauge_norma/100.*(perfect.max(0) as f32/self.gauge_total.max(1) as f32).min(1.)) as usize;
                let width=width.min(texture.width.saturating_sub(sx as usize));
                let height=(h as usize).min(texture.height.saturating_sub(sy as usize));
                if width>0 && height>0 && !emit(static_gameplay_sprite(GameplaySpriteTexture::GaugeKillzone,
                    (sx as usize,sy as usize,width,height),
                    (self.gauge_pos.0*gs,self.gauge_pos.1*gs,width as f32*gs,height as f32*gs),1.)) {return false;}
            }
        }
        if let Some(line) = &self.gauge_line {
            if !emit(static_gameplay_sprite(GameplaySpriteTexture::GaugeLine,
                (0, 0, line.width, line.height),
                (self.gauge_pos.0 * gs, self.gauge_pos.1 * gs,
                    line.width as f32 * gs, line.height as f32 * gs), 1.0)) { return false; }
        }
        true
    }

    pub fn draw_gauge_animated(&self, frame: &mut Frame, gauge: f32, now_ms: f64, gs: f32) {
        self.visit_gauge_fill_sprites(gauge, now_ms, gs, |command| self.draw_gameplay_sprite(frame, command));
    }

    pub fn gauge_soul_fire_sprite(&self, gauge: f32, now_ms: f64, gs: f32) -> Option<GameplaySpriteDraw> {
        if gauge < 100.0 { return None; }
        let texture = self.soul_fire.as_ref()?;
        let width = texture.width / 8;
        if width == 0 { return None; }
        let index = (now_ms.max(0.0) / 50.0).floor() as usize % 7;
        Some(static_gameplay_sprite(GameplaySpriteTexture::GaugeSoulFire,
            (index * width, 0, width, texture.height),
            (self.soul_fire_pos.0 * gs, self.soul_fire_pos.1 * gs,
                width as f32 * gs, texture.height as f32 * gs), 1.0))
    }

    /// CActImplLaneTaiko: GOGO base, then red/blue/hit flashes, below chips.
    pub fn visit_lane_underlay_sprites(&self, gogo: bool, gogo_elapsed_ms: f32,
        opacity: [u8; 3], scale: f32, course_index: i32, emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        self.visit_lane_underlay_sprites_with_branch(gogo,gogo_elapsed_ms,opacity,scale,course_index,None,emit)
    }

    pub fn visit_lane_underlay_sprites_with_branch(&self, gogo: bool, gogo_elapsed_ms: f32,
        opacity: [u8; 3], scale: f32, course_index: i32, branch: Option<(i32,i32,f32)>,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        // Opaque lane bases must share the GPU's coverage grid with its other
        // quads. Scaling a transparent full-scene CPU bitmap can otherwise
        // expose a one-pixel gap beside the separately composed player panel.
        // Translucent bases retain their single CPU composition.
        for (kind, texture, pos) in [
            (GameplaySpriteTexture::LaneMainEdge, self.lane.as_ref().or(self.lane_gogo.as_ref()), self.lane_pos),
            (GameplaySpriteTexture::LaneSubEdge, self.lane_sub.as_ref(), self.lane_sub_pos),
        ] {
            if let Some(texture)=texture.filter(|texture|texture.opaque) {
                if !emit(static_gameplay_sprite(kind,(0,0,texture.width,texture.height),
                    (pos.0*scale,pos.1*scale,texture.width as f32*scale,texture.height as f32*scale),1.0)) {
                    return false;
                }
            }
        }
        if !self.visit_branch_sprites(branch,scale,false,&mut emit) { return false; }
        if gogo && self.lane.is_some() {
            if let Some(texture) = self.lane_gogo.as_ref() {
                let (scale_y, offset_y) = gogo_lane_reveal(gogo_elapsed_ms);
                if !emit(static_gameplay_sprite(GameplaySpriteTexture::GogoLane,
                    (0,0,texture.width,texture.height),
                    (self.lane_pos.0*scale, (self.lane_pos.1+offset_y)*scale,
                        texture.width as f32*scale,texture.height as f32*scale*scale_y), 1.0)) {
                    return false;
                }
            }
        }
        for (index, kind) in [GameplaySpriteTexture::LaneFlashRed,
            GameplaySpriteTexture::LaneFlashBlue, GameplaySpriteTexture::LaneFlashHit].into_iter().enumerate() {
            if opacity[index] == 0 { continue; }
            let Some(texture) = self.lane_flashes[index].as_ref() else { continue; };
            if !emit(static_gameplay_sprite(kind, (0,0,texture.width,texture.height),
                (self.lane_pos.0*scale,self.lane_pos.1*scale,texture.width as f32*scale,texture.height as f32*scale),
                f32::from(opacity[index])/255.0)) { return false; }
        }
        if !self.visit_branch_sprites(branch,scale,true,&mut emit) { return false; }
        self.visit_lane_frame_sprites(scale, course_index, emit)
    }

    /// CActImplLaneTaiko AC15 transition: higher lane over lower lane,
    /// text slides by 20 logical pixels using the source's Back easing.
    fn visit_branch_sprites(&self, branch: Option<(i32,i32,f32)>, gs:f32, text:bool,
        mut emit:impl FnMut(GameplaySpriteDraw)->bool)->bool {
        let Some((from,to,age))=branch else {return true};
        let from=from.clamp(0,2) as usize; let to=to.clamp(0,2) as usize;
        let textures=if text {&self.branch_texts} else {&self.branch_bases};
        if textures.iter().any(Option::is_none) {return true;}
        let bases=[GameplaySpriteTexture::BranchBaseNormal,GameplaySpriteTexture::BranchBaseExpert,GameplaySpriteTexture::BranchBaseMaster];
        let texts=[GameplaySpriteTexture::BranchTextNormal,GameplaySpriteTexture::BranchTextExpert,GameplaySpriteTexture::BranchTextMaster];
        let kinds=if text {texts} else {bases};
        let mut draw=|route:usize,alpha:f32,dy:f32| {
            if alpha<=0.0 {return true;}
            let tex=textures[route].as_ref().unwrap();
            emit(static_gameplay_sprite(kinds[route],(0,0,tex.width,tex.height),
                (self.lane_pos.0*gs,(self.lane_pos.1+dy)*gs,tex.width as f32*gs,tex.height as f32*gs),alpha))
        };
        if from==to || age>=600.0 {return draw(to,1.0,0.0);}
        // The legacy timer begins at 6/255 and first ticks after 30ms,
        // then increments by 10 every 8ms.
        let steps=if age<30.0 {0.0} else {((age-30.0)/8.0).floor()+1.0};
        let alpha=((6.0+10.0*steps)/255.0).min(1.0);
        if text {
            if steps>=20.0 {return draw(to,1.0,0.0);}
            let p=((1.0+steps)/20.0).min(1.0);
            let ease=|v:f32|v*v*(2.70158*v-1.70158);
            let distance=if to>from {-20.0} else {20.0}*self.resolution.1/720.0;
            draw(from,1.0-alpha,distance*ease(p)) && draw(to,alpha,distance*(-1.0+ease(p)))
        } else {
            draw(from.min(to),1.0,0.0) && draw(from.max(to),if to>from {alpha} else {1.0-alpha},0.0)
        }
    }

    pub fn gogo_fire_sprite(&self, active: bool, cue: Option<tja_render::GogoEffectDraw>, gs: f32) -> Option<GameplaySpriteDraw> {
        // The source advances its entrance counter in the GOGO background
        // block, so a missing optional background leaves that counter at 0.
        let cue = cue.map(|mut cue| { if self.lane_gogo.is_none() { cue.elapsed_ms = 0.0; } cue });
        self.gogo_effects.fire_sprite(active, cue, gs)
    }

    pub fn visit_score_rank_sprites(&self, ages:&[Option<f32>;7],gs:f32,course:i32,
        emit:impl FnMut(GameplaySpriteDraw)->bool)->bool {
        self.score_rank_popup.visit(ages,gs,course,self.judge_move,emit)
    }

    pub fn visit_gogo_splash_sprites(&self, cue: Option<tja_render::GogoEffectDraw>, gs: f32,
        course: i32, emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        self.gogo_effects.visit_splash(cue, gs, course, emit)
    }

    pub fn bar_sprite_command(
        &self,
        x: f32,
        note_y: f32,
        gs: f32,
        anchor_time_ms: f32,
        velocity: (f32, f32),
    ) -> Option<GameplaySpriteDraw> {
        self.bar_sprite_with_branch(x, note_y, gs, anchor_time_ms, velocity, false)
    }

    pub fn bar_sprite_with_branch(&self, x: f32, note_y: f32, gs: f32, anchor_time_ms: f32,
        velocity: (f32, f32), branch: bool) -> Option<GameplaySpriteDraw> {
        let (texture, kind) = if branch && self.bar_branch.is_some() {
            (self.bar_branch.as_ref()?, GameplaySpriteTexture::BarBranch)
        } else { (self.bar.as_ref()?, GameplaySpriteTexture::Bar) };
        let cell_w = self.notes_cell_w as usize;
        let cell_h = self.notes_cell_h as usize;
        if cell_w == 0 || cell_h == 0 || texture.width == 0 || texture.height == 0 {
            return None;
        }
        let source_h = cell_h.min(texture.height);
        // x/y and velocity are already raster-space values. Only texture
        // dimensions and the skin-local cell offset need the raster scale.
        // CStage演奏ドラム画面 uses integer division for this offset.
        let cell_offset = (cell_w as i64 - texture.width as i64) / 2;
        let centered_x = x + cell_offset as f32 * gs;
        Some(animated_gameplay_sprite(
            kind,
            (0, 0, texture.width, source_h),
            (
                centered_x,
                note_y,
                texture.width as f32 * gs,
                source_h as f32 * gs,
            ),
            1.0,
            anchor_time_ms,
            velocity,
            0.0,
            false,
        ))
    }

    pub fn compatibility_asset_diagnostics(&self)->String {
        format!("branchBar={} levelUp={} levelDown={} bomb={} norma={} killzone={} dancerActors={} runner={}",
            self.bar_branch.is_some(),self.level_change[0].is_some(),self.level_change[1].is_some(),
            self.hit_bomb.is_some(),self.gauge_norma_base.is_some(),self.gauge_killzone.is_some(),
            self.dancer.as_ref().map_or(0,|d|d.frames.len()),self.runner.is_some())
    }

    pub fn runner_parameters(&self)->Option<(f32,f32)>{self.runner.as_ref().map(|runner|(runner.timer_ms,runner.width))}
    pub fn visit_runner_sprites(&self,cues:&[tja_render::RunnerDraw],gs:f32,emit:impl FnMut(GameplaySpriteDraw)->bool)->bool{
        self.runner.as_ref().is_none_or(|runner|runner.visit(cues,gs,emit))
    }

    pub fn level_change_sprite(&self, branch: Option<(i32,i32,f32)>, gs: f32) -> Option<GameplaySpriteDraw> {
        let (from, to, age) = branch?;
        if from == to || !(0.0..1000.0).contains(&age) || self.level_change.iter().any(Option::is_none) { return None; }
        let index = usize::from(to < from);
        let texture = self.level_change[index].as_ref()?;
        let (alpha, scale) = match age as u32 {
            0..=20 => (60.,1.14), 21..=40 => (60.,1.19), 41..=60 => (220.,1.23),
            61..=80 => (230.,1.19), 81..=100 => (240.,1.14), 101..=120 => (255.,1.04), _ => (255.,1.),
        };
        let w = texture.width as f32 * scale; let h = texture.height as f32 * scale;
        Some(static_gameplay_sprite(if index == 0 { GameplaySpriteTexture::LevelUp } else { GameplaySpriteTexture::LevelDown },
            (0,0,texture.width,texture.height),
            ((self.level_change_pos.0-w/2.)*gs,(self.level_change_pos.1-h/2.)*gs,w*gs,h*gs),alpha/255.))
    }

    pub fn hardware_gameplay_hud_sprites_supported(&self) -> bool {
        // Optional animation-only HUD sheets have sprite fallbacks or are skipped by the
        // shared command builders, so their absence must not disable hardware rendering.
        self.gauge_base.is_some()
            && self.gauge.is_some()
            && self.taiko_base.is_some()
            && self.taiko_don.is_some()
            && self.taiko_ka.is_some()
            && self.score.is_some()
            && self.score_add.is_some()
            && self.combo.is_some()
            && self.combo_big.is_some()
            && self.judge.is_some()
            && self.bar.is_some()
    }

    pub fn visit_score_sprites(
        &self,
        value: u64,
        pulse_elapsed_ms: Option<f32>,
        gs: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some(texture) = &self.score else {
            return false;
        };
        let cell_w = self.score_cell.0 as usize;
        let cell_h = self.score_cell.1 as usize;
        if cell_w == 0 || cell_h == 0 || cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let columns = (texture.width / cell_w).max(1);
        let mut digits = [0u8; 20];
        let full_count = decimal_digits(value, &mut digits);
        let padding = 7usize.saturating_sub(full_count);
        // CAct演奏スコア共通: 12 steps, 13ms each, anchored at the bottom.
        const SCALE: [f32; 12] = [1.0, 1.05, 1.10, 1.11, 1.12, 1.125, 1.12, 1.08, 1.065, 1.03, 1.015, 1.0];
        let scale_y = pulse_elapsed_ms.map_or(1.0, |age| SCALE[((age.max(0.0) / 13.0).floor() as usize).min(11)]);
        let (x, y) = self.score_pos;
        for (index, digit) in digits[..full_count].iter().enumerate() {
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::Score,
                (
                    (*digit as usize).min(columns - 1) * cell_w,
                    0,
                    cell_w,
                    cell_h,
                ),
                (
                    (x + (padding + index) as f32 * self.score_padding) * gs,
                    (y - cell_h as f32 * scale_y) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs * scale_y,
                ),
                1.0,
            )) {
                return false;
            }
        }
        true
    }

    pub fn visit_score_add_sprites(
        &self,
        value: u64,
        elapsed_ms: f32,
        gs: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if value == 0 || elapsed_ms >= 930.0 {
            return true;
        }
        let Some(texture) = &self.score_add else {
            return false;
        };
        let cell_w = self.score_cell.0 as usize;
        let cell_h = self.score_cell.1 as usize;
        if cell_w == 0 || cell_h == 0 || cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let tick = (elapsed_ms / 2.0).floor() as i32;
        let (x_add, y_add, alpha) = if tick < 10 {
            (25.0, 0.0, 150.0 / 255.0)
        } else if tick < 20 {
            (10.0, 0.0, 200.0 / 255.0)
        } else if tick < 30 {
            (-5.0, 0.0, 250.0 / 255.0)
        } else if tick < 40 {
            (-9.0, 0.0, 1.0)
        } else if tick < 50 {
            (-10.0, 0.0, 1.0)
        } else if tick < 60 {
            (-9.0, 0.0, 1.0)
        } else if tick < 70 {
            (-5.0, 0.0, 1.0)
        } else if tick < 80 {
            (-3.0, 0.0, 1.0)
        } else {
            let alpha = if tick > 210 { 0.0 } else { 1.0 };
            let y_add = if tick > 200 {
                12.0
            } else if tick > 190 {
                5.0
            } else if tick > 180 {
                0.0
            } else if tick > 170 {
                -6.0
            } else if tick > 160 {
                -8.0
            } else if tick > 150 {
                -8.0
            } else if tick > 140 {
                -7.0
            } else if tick > 130 {
                -5.0
            } else if tick > 120 {
                -1.0
            } else {
                0.0
            };
            let alpha = if tick > 200 && tick <= 210 { 150.0 / 255.0 }
                else if tick > 190 && tick <= 200 { 200.0 / 255.0 } else { alpha };
            (0.0, y_add, alpha)
        };
        if alpha <= 0.0 {
            return true;
        }
        let mut digits = [0u8; 20];
        let full_count = decimal_digits(value, &mut digits);
        let padding = 7usize.saturating_sub(full_count);
        let columns = (texture.width / cell_w).max(1);
        let (x, y) = self.score_add_pos;
        if self.score_add_plus && columns > 10 && !emit(static_gameplay_sprite(
            GameplaySpriteTexture::ScoreAdd, (10*cell_w,0,cell_w,cell_h),
            ((x+x_add+(padding as f32-1.0)*self.score_padding)*gs,(y+y_add-cell_h as f32)*gs,
                cell_w as f32*gs,cell_h as f32*gs),alpha)) { return false; }
        for (index, digit) in digits[..full_count].iter().enumerate() {
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::ScoreAdd,
                (
                    (*digit as usize).min(columns - 1) * cell_w,
                    0,
                    cell_w,
                    cell_h,
                ),
                (
                    (x + x_add + (padding + index) as f32 * self.score_padding) * gs,
                    (y + y_add - cell_h as f32) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs,
                ),
                alpha,
            )) {
                return false;
            }
        }
        true
    }

    pub fn visit_combo_sprites(
        &self,
        value: u32,
        gs: f32,
        animation: ComboAnimationFrame,
        guide_index: usize,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if value == 0 {
            return true;
        }
        let mut digits = [0u8; 10];
        let digit_count = decimal_digits(value as u64, &mut digits);
        if digit_count == 0 {
            return true;
        }
        let combo_cell = if digit_count <= 2 {
            self.combo_cell
        } else {
            self.combo_cell_ex
        };
        let (cell_w, cell_h) = (combo_cell.0 as usize, combo_cell.1 as usize);
        if cell_w == 0 || cell_h == 0 {
            return false;
        }
        let (texture, texture_slot, position, padding, category) = if digit_count <= 2 {
            let (texture, slot) = if digit_count == 2 && value >= 50 {
                self.combo_midium
                    .as_ref()
                    .map(|texture| (Some(texture), GameplaySpriteTexture::ComboMidium))
                    .unwrap_or((self.combo.as_ref(), GameplaySpriteTexture::Combo))
            } else {
                (self.combo.as_ref(), GameplaySpriteTexture::Combo)
            };
            (texture, slot, self.combo_pos, self.combo_padding.0, 0usize)
        } else if digit_count == 3 {
            let (texture, slot) = self
                .combo_huge
                .as_ref()
                .filter(|_| value >= 300)
                .map(|texture| (Some(texture), GameplaySpriteTexture::ComboHuge))
                .or_else(|| {
                    self.combo_big
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::ComboBig))
                })
                .or_else(|| {
                    self.combo
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::Combo))
                })
                .unwrap_or((None, GameplaySpriteTexture::ComboHuge));
            (
                texture,
                slot,
                self.combo_ex_pos,
                self.combo_padding.1,
                1usize,
            )
        } else {
            let (texture, slot) = self
                .combo_huge
                .as_ref()
                .map(|texture| (Some(texture), GameplaySpriteTexture::ComboHuge))
                .or_else(|| {
                    self.combo_big
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::ComboBig))
                })
                .or_else(|| {
                    self.combo
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::Combo))
                })
                .unwrap_or((None, GameplaySpriteTexture::ComboHuge));
            (
                texture,
                slot,
                (self.combo_ex4_pos.0, self.combo_ex_pos.1),
                self.combo_padding.2,
                2usize,
            )
        };
        let Some(texture) = texture else { return false };
        if cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let right_x = match digit_count {
            1 => position.0,
            2 => position.0 + (padding / 2.0).trunc(),
            3 => position.0 + padding,
            count if count % 2 == 0 => {
                position.0 + (padding / 2.0).trunc() + padding * (count / 2 - 1) as f32
            }
            count => position.0 + padding * ((count - 1) / 2) as f32,
        };
        let combo_tick = animation.bounce_tick.min(12) as usize;
        const COMBO_SCALE: [f32; 13] = [
            0.0, 0.042, 0.120, 0.160, 0.180, 0.120, 0.110, 0.095, 0.086, 0.044, 0.032, 0.011, 0.0,
        ];
        let x_scale = self.combo_scale[category].max(0.01);
        // The original keeps four-plus digit height at 1.0 even when the
        // configured X scale shrinks a long combo to fit the panel.
        let y_scale = (if digit_count >= 4 { 1.0 } else { x_scale }
            + COMBO_SCALE[combo_tick]).max(0.01);
        let mut emit_bottom_center =
            |texture: &Texture, slot: GameplaySpriteTexture, x: f32, y: f32| {
                let width = texture.width as f32 * gs;
                let height = texture.height as f32 * gs;
                emit(static_gameplay_sprite(
                    slot,
                    (0, 0, texture.width, texture.height),
                    (x * gs - width / 2.0, y * gs - height, width, height),
                    1.0,
                ))
            };
        if let Some(text) = &self.combo_text {
            if !emit_bottom_center(
                text,
                GameplaySpriteTexture::ComboText,
                self.combo_text_pos.0,
                self.combo_text_pos.1,
            ) {
                return false;
            }
        }
        if let Some(guide) = self
            .combo_guides
            .get(guide_index.min(2))
            .and_then(Option::as_ref)
        {
            let slot = match guide_index.min(2) {
                0 => GameplaySpriteTexture::ComboGuide0,
                1 => GameplaySpriteTexture::ComboGuide1,
                _ => GameplaySpriteTexture::ComboGuide2,
            };
            if !emit_bottom_center(guide, slot, self.combo_text_pos.0, self.combo_text_pos.1) {
                return false;
            }
        }
        for index in 0..digit_count {
            let digit = digits[digit_count - index - 1].min(9) as usize;
            let x = right_x - padding * index as f32;
            let width = cell_w as f32 * x_scale * gs;
            let height = cell_h as f32 * y_scale * gs;
            if !emit(static_gameplay_sprite(
                texture_slot,
                (digit * cell_w, 0, cell_w, cell_h),
                (x * gs - width / 2.0, position.1 * gs - height, width, height),
                1.0,
            )) {
                return false;
            }
            // Source order is text/guide, then each digit and its sparkles.
            if let Some(effect) = self.combo_effect.as_ref().filter(|_| value >= 50) {
                let effect_tick = animation.effect_tick.min(35) as i32;
                let effect_scale = self.combo_scale[category].max(0.01);
                let effect_x_step = self.combo_cell_ex.0 as f32 / 4.0 * effect_scale;
                let effect_y_step = self.combo_cell_ex.1 as f32 / 4.0 * effect_scale;
                let mut draw_effect = |x: f32, y: f32| {
                    let width = effect.width as f32 * gs;
                    let height = effect.height as f32 * gs;
                    emit(static_gameplay_sprite(
                        GameplaySpriteTexture::ComboEffect,
                        (0, 0, effect.width, effect.height),
                        (x * gs - width / 2.0, y * gs - height, width, height),
                        1.0,
                    ))
                };
                if effect_tick < 13
                    && !draw_effect(
                        x,
                        self.combo_ex_pos.1 - effect_y_step - (effect_tick as f32 * 1.05).trunc() - 13.0,
                    )
                {
                    return false;
                }
                if (8..23).contains(&effect_tick)
                    && !draw_effect(
                        x + effect_x_step,
                        self.combo_ex_pos.1 - effect_y_step - ((effect_tick - 10) as f32 * 1.05).trunc() - 3.0,
                    )
                {
                    return false;
                }
                if (17..32).contains(&effect_tick)
                    && !draw_effect(
                        x - effect_x_step,
                        self.combo_ex_pos.1 - effect_y_step - (effect_tick as f32 * 1.05 - 20.0).trunc() - 8.0,
                    )
                {
                    return false;
                }
            }
        }
        true
    }

    pub fn visit_judgement_sprites(&self,scene:&tja_render::SceneState,
        latest:Option<(usize,f32)>,gs:f32,mut emit:impl FnMut(GameplaySpriteDraw)->bool)->bool {
        if let Some(texture) = &self.hit_bomb {
            let w=texture.width/7; let h=texture.height/4;
            for popup in scene.judge_popups.iter().filter(|p|p.row==4 && p.elapsed_ms<175.) {
                let n=(popup.elapsed_ms.max(0.)/25.).floor() as usize;
                if w>0 && h>0 && !emit(static_gameplay_sprite(GameplaySpriteTexture::HitBomb,(n*w,0,w,h),
                    ((self.hit_explosion_pos.0+scene.judge_position_offset.0)*gs,
                     (self.hit_explosion_pos.1+scene.judge_position_offset.1)*gs,w as f32*gs,h as f32*gs),1.)) {return false;}
            }
        }
        let x=self.judge_pos.0+scene.judge_position_offset.0;
        let y=self.judge_pos.1+scene.judge_position_offset.1;
        if scene.judge_popups.is_empty() {
            if let Some((row,age))=latest {
                return self.visit_judge_popup_sprites(row,x,y,gs,age,emit);
            }
        }
        let popups = if self.judge_overlap { &scene.judge_popups[..] }
            else { &scene.judge_popups[scene.judge_popups.len().saturating_sub(1)..] };
        for popup in popups {
            if !self.visit_judge_popup_sprites(popup.row,x,y,gs,popup.elapsed_ms,&mut emit) {return false;}
        }
        true
    }

    pub fn visit_judge_popup_sprites(
        &self,
        row: usize,
        x: f32,
        y: f32,
        gs: f32,
        elapsed_ms: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some(texture) = &self.judge else {
            return false;
        };
        let rows = if self.format == crate::config::SkinFormat::OpenTaiko05 {
            4
        } else {
            5
        };
        let cell_h = texture.height / rows;
        if cell_h == 0 {
            return false;
        }
        // Old four-row sheets have no mine art. Missing optional artwork
        // must not disable the complete hardware stream.
        if row >= rows {return true;}
        let (move_value, opacity) = judge_animation_values(elapsed_ms);
        if opacity == 0.0 {
            return true;
        }
        let dx = (x + move_value * self.judge_move.0) * gs;
        let dy = (y + move_value * self.judge_move.1) * gs;
        emit(static_gameplay_sprite(
            GameplaySpriteTexture::JudgePopup,
            (0, row * cell_h, texture.width, cell_h),
            (dx, dy, texture.width as f32 * gs, cell_h as f32 * gs),
            opacity,
        ))
    }
}

fn draw_senote_texture(
    frame: &mut Frame,
    tex: &Texture,
    row: usize,
    cell: (u32, u32),
    x: f32,
    y: f32,
    gs: f32,
) {
    let (cw, ch) = (cell.0 as usize, cell.1 as usize);
    if cw == 0 || ch == 0 {
        return;
    }
    let Some(top) = row.checked_mul(ch) else {
        return;
    };
    if top + ch > tex.height || cw > tex.width {
        return;
    }
    let dw = cw as f32 * gs;
    let dh = ch as f32 * gs;
    tex.blit(frame, 0, top, cw, ch, x, y, dw, dh);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SenoteSheet {
    Main,
    Extension,
}

/// Resolve OpenTaiko's additive-effect flag; its default is enabled.
pub(crate) fn configured_blend_mode(value: Option<&str>) -> BlendMode {
    let additive = value
        .map(|value| {
            matches!(
                value
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "1" | "on" | "true"
            )
        })
        .unwrap_or(true);
    if additive {
        BlendMode::Add
    } else {
        BlendMode::Normal
    }
}

/// Stable texture slots shared with Android's `GpuNotesView` command buffer.
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameplaySpriteTexture {
    Notes = 0,
    Senotes = 1,
    SenotesExtension = 2,
    SoulExplosion = 3,
    ChipEffect = 4,
    GogoLane = 5,
    GaugeBase = 6,
    GaugeFill = 7,
    GaugeClear = 8,
    GaugeSoul = 9,
    TaikoDonFlash = 10,
    TaikoKaFlash = 11,
    Score = 12,
    ScoreAdd = 13,
    Combo = 14,
    ComboBig = 15,
    ComboMidium = 16,
    ComboHuge = 17,
    ComboText = 18,
    ComboGuide0 = 19,
    ComboGuide1 = 20,
    ComboGuide2 = 21,
    ComboEffect = 22,
    JudgePopup = 23,
    Mine = 24,
    Swap = 25,
    Adlib = 26,
    Kusudama = 27,
    FuseRoll = 28,
    Bar = 29,
    LuaBackground = 30,
    /// `CActFIFOStart` curtain textures (Graphics/4_SongLoading). The ids sit
    /// above the LuaBackground dynamic range (30..30+128) so the platform
    /// renderer never mistakes them for dynamic background slots.
    FifoFade = 160,
    FifoBg = 161,
    FifoBgWait = 162,
    FifoPlate = 163,
    FifoChara = 164,
    HitExplosion = 165,
    HitExplosionBig = 166,
    PanelLabels = 167,
    /// Four 15-frame judge-face sequences, slots 168..227.
    HitFace = 168,
    CharacterLayer = 1613,
    ComboBalloon = 1614,
    ComboBalloonNumber = 1615,
    TaikoHud = 228,
    RollFrame = 229,
    BalloonFrame = 230,
    RollNumber = 231,
    BalloonBreaking = 232,
    BalloonRainbow = 238,
    Fireworks = 239,
    BalloonChara = 240,
    /// BalloonChara reserves 240..623 for three 128-frame sequences.
    FuseBalloonFrame = 624,
    FuseBalloonNumber = 625,
    KusudamaNumber = 626,
    /// Android caches 128 frames per phase; longer sequences retain the CPU path.
    KusudamaCharaBreaking = 627,
    KusudamaCharaBroke = 755,
    KusudamaCharaMiss = 883,
    KusudamaCharaIdle = 1011,
    /// Same preloaded catalog as backgrounds, drawn in the foreground order.
    KusudamaLua = 1139,
    LaneFlashRed = 1267,
    LaneFlashBlue = 1268,
    LaneFlashHit = 1269,
    LaneFrame = 1270,
    LaneMainEdge = 1271,
    LaneSubEdge = 1272,
    LaneFrameTower = 1273,
    GogoFire = 1274,
    GogoSplash = 1275,
    ScoreRankPopup = 1276,
    GaugeSoulFire = 1277,
    GaugeRainbow = 1278,
    GaugeLine = 1406,
    EndingLua = 1407,
    BranchBaseNormal = 1600,
    BranchBaseExpert = 1601,
    BranchBaseMaster = 1602,
    BranchTextNormal = 1603,
    BranchTextExpert = 1604,
    BranchTextMaster = 1605,
    BarBranch = 1606,
    LevelUp = 1607,
    LevelDown = 1608,
    GaugeNormaBase = 1609,
    GaugeKillzone = 1610,
    HitBomb = 1611,
    Runner = 1612,
    BalloonPuchi = 158,
}

/// One nearest-neighbour sprite draw in the 1920x1080 gameplay coordinate
/// space. The fixed-width form is copied to the platform renderer without
/// allocating a per-frame object list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameplaySpriteDraw {
    pub texture: GameplaySpriteTexture,
    /// Runtime texture index for a Lua background sprite, if any.
    pub dynamic_texture_index: Option<u16>,
    pub source: (usize, usize, usize, usize),
    pub destination: (f32, f32, f32, f32),
    pub opacity: f32,
    pub tint: u32,
    /// Audio-clock anchor and logical pixels/second for a sprite that moves
    /// linearly between producer frames (regular note heads and SENotes).
    pub anchor_time_ms: f32,
    pub velocity: (f32, f32),
    pub rotation_degrees: f32,
    pub flip_x: bool,
    pub blend_mode: BlendMode,
}

#[derive(Clone, Copy, Debug)]
struct StaticGameplayBackgroundLayer {
    texture_slot: Option<u16>,
    width: usize,
    height: usize,
}

#[derive(Clone, Copy, Debug)]
struct TrainingBackgroundLayout {
    width: f32,
    up_y: f32,
    down: (f32, f32),
}

/// Immutable layout for the OpenTaiko static gameplay background layers.
/// Keeping this small value separate lets Android emit GPU sprite commands
/// without contending with the mutable skin renderer that rasterizes actors.
#[derive(Clone, Copy, Debug)]
pub struct StaticGameplayBackgroundSpriteWriter {
    resolution_y: f32,
    training: Option<TrainingBackgroundLayout>,
    layers: [Option<StaticGameplayBackgroundLayer>; 5],
}

impl StaticGameplayBackgroundSpriteWriter {
    pub fn write(
        &self,
        scale: f32,
        now_ms: f64,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let mut emitted = 0;
        let complete = visit_static_gameplay_background_layout(
            self.resolution_y,
            self.training,
            self.layers,
            scale,
            now_ms,
            &mut |_, texture_slot, width, height, x, y| {
                let Some(dynamic_texture_index) = texture_slot else {
                    return false;
                };
                emitted += 1;
                emit(GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::LuaBackground,
                    dynamic_texture_index: Some(dynamic_texture_index),
                    source: (0, 0, width as usize, height as usize),
                    destination: (
                        x,
                        y,
                        width as f32 * scale,
                        height as f32 * scale,
                    ),
                    opacity: 1.0,
                    tint: 0xFFFF_FFFF,
                    anchor_time_ms: now_ms as f32,
                    velocity: (0.0, 0.0),
                    rotation_degrees: 0.0,
                    flip_x: false,
                    blend_mode: BlendMode::Normal,
                })
            },
        );
        complete && emitted > 0
    }
}

fn visit_static_gameplay_background_layout(
    resolution_y: f32,
    training: Option<TrainingBackgroundLayout>,
    layers: [Option<StaticGameplayBackgroundLayer>; 5],
    scale: f32,
    now_ms: f64,
    visit: &mut impl FnMut(usize, Option<u16>, usize, usize, f32, f32) -> bool,
) -> bool {
    if let Some(training) = training {
        // CActImplTrainingMode: one horizontal row, then Down. The static
        // Play/Pause instruction image is omitted; Android supplies the drum.
        if let Some(layer) = layers[0] {
            let width = layer.width.max(1) as f32;
            let scroll = (now_ms.max(0.0) / 16.0).floor().rem_euclid(width as f64) as f32;
            for tile in 0..(training.width / width).ceil() as usize + 2 {
                if !visit(0,layer.texture_slot,layer.width,layer.height,
                    (tile as f32*width-scroll)*scale,training.up_y*scale) {return false;}
            }
        }
        if let Some(layer)=layers[3] {
            if !visit(3,layer.texture_slot,layer.width,layer.height,
                training.down.0*scale,training.down.1*scale) {return false;}
        }
        return true;
    }
    let seconds = (now_ms.max(0.0) / 1000.0) as f32;
    let loop_width = layers[0]
        .map(|layer| layer.width as f32)
        .unwrap_or(492.0);
    let loop_height = layers[0]
        .map(|layer| layer.height as f32)
        .unwrap_or(231.0);
    let scroll_x = -(seconds * 59.0).rem_euclid(loop_width);
    let scroll_y = (seconds * 14.0).rem_euclid(loop_height);

    if let Some(layer) = layers[0] {
        for i in 0..6 {
            let x = scroll_x + loop_width * i as f32;
            for row in -2..=1 {
                if !visit(
                    0,
                    layer.texture_slot,
                    layer.width,
                    layer.height,
                    x * scale,
                    (row as f32 * loop_height + scroll_y) * scale,
                ) {
                    return false;
                }
            }
        }
    }
    if let Some(layer) = layers[1] {
        for i in 0..6 {
            let x = scroll_x + loop_width * i as f32;
            for row in -1..=2 {
                if !visit(
                    1,
                    layer.texture_slot,
                    layer.width,
                    layer.height,
                    x * scale,
                    (row as f32 * loop_height - scroll_y) * scale,
                ) {
                    return false;
                }
            }
        }
    }
    if let Some(layer) = layers[2] {
        let phase = (seconds * 300.0).rem_euclid(600.0);
        let (x, y) = if phase < 270.0 {
            (
                phase * 0.9258,
                (phase * std::f32::consts::PI / 270.0).sin() * 40.0,
            )
        } else {
            let x = 250.0 + (phase - 270.0) * 0.24;
            let y = if phase < 490.0 {
                -((phase - 270.0) * std::f32::consts::PI / 170.0).sin() * 15.0
            } else {
                let end = -(220.0 * std::f32::consts::PI / 170.0).sin() * 15.0;
                end + ((phase - 490.0) / 110.0) * -end
            };
            (x, y)
        };
        for i in 0..6 {
            let tile_x = scroll_x + loop_width * i as f32 - x;
            if !visit(
                2,
                layer.texture_slot,
                layer.width,
                layer.height,
                tile_x * scale,
                (-y) * scale,
            ) {
                return false;
            }
        }
    }
    if let Some(layer) = layers[3] {
        if !visit(
            3,
            layer.texture_slot,
            layer.width,
            layer.height,
            0.0,
            resolution_y / 2.0 * scale,
        ) {
            return false;
        }
    }
    if let Some(layer) = layers[4] {
        let period = layer.width.max(1) as f32;
        let scroll = (seconds * 250.0).rem_euclid(period);
        for i in 0..3 {
            if !visit(
                4,
                layer.texture_slot,
                layer.width,
                layer.height,
                (period * i as f32 - scroll) * scale,
                resolution_y / 2.0 * scale,
            ) {
                return false;
            }
        }
    }
    true
}

impl GameplaySpriteDraw {
    pub const FLOAT_COUNT: usize = 16;
}

const MAX_BACKGROUND_SPRITES: usize = 1024;
const MAX_BACKGROUND_SPRITE_TEXTURES: usize = 128;

#[derive(Clone, Debug)]
struct BackgroundSpriteAsset {
    relative_path: String,
    source_path: std::path::PathBuf,
    texture: Option<Texture>,
}

fn static_gameplay_sprite(
    texture: GameplaySpriteTexture,
    source: (usize, usize, usize, usize),
    destination: (f32, f32, f32, f32),
    opacity: f32,
) -> GameplaySpriteDraw {
    GameplaySpriteDraw {
        texture,
        dynamic_texture_index: None,
        source,
        destination,
        opacity,
        tint: 0xFFFF_FFFF,
        anchor_time_ms: 0.0,
        velocity: (0.0, 0.0),
        rotation_degrees: 0.0,
        flip_x: false,
        blend_mode: BlendMode::Normal,
    }
}

#[allow(clippy::too_many_arguments)]
fn animated_gameplay_sprite(
    texture: GameplaySpriteTexture,
    source: (usize, usize, usize, usize),
    destination: (f32, f32, f32, f32),
    opacity: f32,
    anchor_time_ms: f32,
    velocity: (f32, f32),
    rotation_degrees: f32,
    flip_x: bool,
) -> GameplaySpriteDraw {
    GameplaySpriteDraw {
        texture,
        dynamic_texture_index: None,
        source,
        destination,
        opacity,
        tint: 0xFFFF_FFFF,
        anchor_time_ms,
        velocity,
        rotation_degrees,
        flip_x,
        blend_mode: BlendMode::Normal,
    }
}

fn draw_texture_gameplay_sprite(
    frame: &mut Frame,
    texture: &Texture,
    command: GameplaySpriteDraw,
) -> bool {
    let (sx, sy, sw, sh) = command.source;
    if sw == 0
        || sh == 0
        || sx > texture.width.saturating_sub(sw)
        || sy > texture.height.saturating_sub(sh)
    {
        return false;
    }
    let (x, y, width, height) = command.destination;
    if command.rotation_degrees != 0.0 || command.flip_x {
        texture.blit_rotated_with_opacity_tint_blend_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            x + width / 2.0,
            y + height / 2.0,
            width,
            height,
            command.rotation_degrees,
            command.opacity,
            (command.tint != 0xFFFF_FFFF).then_some(command.tint),
            command.blend_mode,
            command.flip_x,
        );
    } else if command.opacity == 1.0
        && command.tint == 0xFFFF_FFFF
        && command.blend_mode == BlendMode::Normal
    {
        texture.blit(frame, sx, sy, sw, sh, x, y, width, height);
    } else {
        texture.blit_with_opacity_tint_blend(
            frame,
            sx,
            sy,
            sw,
            sh,
            x,
            y,
            width,
            height,
            command.opacity,
            Some(command.tint),
            command.blend_mode,
        );
    }
    true
}

/// OpenTaiko's default SENote rows, including the special extension sheet.
fn senote_source(kind: NoteType, fixed_row: Option<i32>) -> Option<(SenoteSheet, usize)> {
    let extension_row = match kind {
        NoteType::Kadon => Some(0),
        NoteType::Mine => Some(1),
        NoteType::FuseRoll => Some(2),
        NoteType::Kusudama => Some(3),
        _ => None,
    };
    if let Some(row) = extension_row {
        return Some((SenoteSheet::Extension, row));
    }
    let default_row = match kind {
        NoteType::Don => Some(0),
        NoteType::Kat => Some(3),
        NoteType::DonBig | NoteType::DonHand => Some(5),
        NoteType::KatBig | NoteType::KatHand => Some(6),
        NoteType::Roll | NoteType::RollKat => Some(7),
        NoteType::RollBig | NoteType::RollClap => Some(10),
        NoteType::Balloon => Some(11),
        NoteType::Adlib => None,
        _ => Some(0),
    };
    let row = fixed_row
        .and_then(|value| usize::try_from(value).ok())
        .or(default_row)?;
    Some((SenoteSheet::Main, row))
}

/// Return the GOGO lane reveal scale and the top offset in the reference
/// SimpleStyle 195px lane space. CActImplLaneTaiko uses these same 18ms steps.
pub fn gogo_lane_reveal(elapsed_ms: f32) -> (f32, f32) {
    let tick = (elapsed_ms.max(0.0) / 18.0).floor() as usize;
    match tick.min(17) {
        0..=4 => (0.2, 54.0),
        5 => (0.4, 40.0),
        6 => (0.6, 26.0),
        7..=8 => (0.8, 13.0),
        _ => (1.0, 0.0),
    }
}

fn note_animation_row(
    animated: bool,
    rows: usize,
    combo: u32,
    musical_phase: i64,
    milestone_elapsed_ms: Option<f64>,
) -> usize {
    let last_row = rows.saturating_sub(1).min(2);
    if !animated || last_row == 0 || combo < 50 {
        return 0;
    }
    let phase = musical_phase.rem_euclid(4) as usize;
    let milestone_ended = milestone_elapsed_ms.unwrap_or(f64::INFINITY).max(0.0) >= 664.0;
    let row = if combo >= 300 {
        if phase % 2 == 1 {
            if milestone_ended {
                2
            } else {
                1
            }
        } else {
            0
        }
    } else if combo >= 150 {
        usize::from(phase % 2 == 1)
    } else if phase <= 1 && milestone_ended {
        1
    } else {
        0
    };
    row.min(last_row)
}

const JUDGE_TOTAL_MS: f32 = 410.0;
const JUDGE_FADE_START_MS: f32 = 360.0;
const JUDGE_FADE_MS: f32 = JUDGE_TOTAL_MS - JUDGE_FADE_START_MS;

/// Returns the reference judge popup's translation multiplier and opacity.
/// The translation is -1 at the start and eases to 0 at 410ms.
fn judge_animation_values(elapsed_ms: f32) -> (f32, f32) {
    let elapsed_ms = elapsed_ms.max(0.0).floor();
    let progress = (elapsed_ms / JUDGE_TOTAL_MS).clamp(0.0, 1.0);
    let move_value = -(1.0 - progress).powi(3);
    let opacity = if elapsed_ms <= JUDGE_FADE_START_MS {
        1.0
    } else {
        (255.0-((elapsed_ms-JUDGE_FADE_START_MS)/JUDGE_FADE_MS)*255.0).clamp(0.0,255.0).trunc()/255.0
    };
    (move_value, opacity)
}

/// OpenTaiko Notes.png column layout (NotesManager.NoteTextureColumn):
/// 1=ドン, 2=カッ, 3=大ドン, 4=大カッ, 5=連打, 11=風船. Column 0 is unused
/// by the regular path (DrawNoteTexture uses these columns verbatim).
pub fn note_column(kind: NoteType) -> usize {
    match kind {
        NoteType::Don => 1,
        NoteType::Kat => 2,
        NoteType::DonBig | NoteType::DonHand => 3,
        NoteType::KatBig | NoteType::KatHand => 4,
        NoteType::Roll => 5,
        NoteType::RollBig => 6,
        NoteType::Balloon | NoteType::FuseRoll => 11,
        NoteType::Kusudama | NoteType::Mine | NoteType::Adlib | NoteType::Kadon => 0,
        _ => 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RollTextureKind {
    Notes,
    FuseRoll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RollColumns {
    texture: RollTextureKind,
    head: usize,
    body: usize,
    tail: usize,
}

fn roll_columns(kind: NoteType) -> Option<RollColumns> {
    match kind {
        NoteType::Roll | NoteType::RollKat => Some(RollColumns {
            texture: RollTextureKind::Notes,
            head: 5,
            body: 6,
            tail: 7,
        }),
        NoteType::RollBig | NoteType::RollClap => Some(RollColumns {
            texture: RollTextureKind::Notes,
            head: 8,
            body: 9,
            tail: 10,
        }),
        NoteType::FuseRoll => Some(RollColumns {
            texture: RollTextureKind::FuseRoll,
            // FuseRoll.png is the same three-cell roll strip, normalized to
            // column zero instead of Notes.png's roll origin at column five.
            head: 0,
            body: 1,
            tail: 2,
        }),
        _ => None,
    }
}

/// Gameplay sprites cut from an OpenTaiko skin directory.
pub struct GameSkin {
    runner: Option<runner::Runner>,
    format: crate::config::SkinFormat,
    /// Notes.png: 13 columns x N animation rows of Game_Notes_Size cells.
    pub notes: Texture,
    /// OpenTaiko's dedicated non-Notes.png sprites for mines, swap notes,
    /// and optional ADLIB markers.
    pub mine: Option<Texture>,
    pub swap: Option<Texture>,
    pub adlib: Option<Texture>,
    /// Kusudama note sprite (Graphics/5_Game/Kusu.png), normally two cells wide.
    pub kusu: Option<Texture>,
    /// Fuse roll strip (Graphics/5_Game/FuseRoll.png), normally three cells wide.
    pub fuse_roll: Option<Texture>,
    /// Judge frame texture (Graphics/5_Game/Judge.png), optional.
    pub judge: Option<Texture>,
    /// Lane background (Graphics/5_Game/12_Lane/Background_Main.png), optional.
    pub lane: Option<Texture>,
    /// GOGO lane background (12_Lane/Background_GoGo.png), optional.
    pub lane_gogo: Option<Texture>,
    gogo_effects: gogo::GogoEffects,
    score_rank_popup: score_rank::ScoreRankPopup,
    lane_flashes: [Option<Texture>; 3],
    branch_bases: [Option<Texture>; 3],
    branch_texts: [Option<Texture>; 3],
    /// Lower gray lane strip (12_Lane/Background_Sub.png), optional.
    pub lane_sub: Option<Texture>,
    /// OpenTaiko's vertical measure line sprite (Graphics/5_Game/Bar.png).
    pub bar: Option<Texture>,
    bar_branch: Option<Texture>,
    level_change: [Option<Texture>; 2],
    level_change_pos: (f32, f32),
    /// Main SENote labels (Graphics/5_Game/SENotes.png): Game_SENote_Size cells.
    pub senotes: Option<Texture>,
    /// Special SENote labels (Graphics/5_Game/SENotes_Extension.png).
    pub senotes_extension: Option<Texture>,
    pub senote_cell: (u32, u32),
    pub senote_offset: (f32, f32),
    /// OpenTaiko's flying-note arrival effects.
    pub chip_effect: Option<Texture>,
    pub soul_explosion: Option<Texture>,
    hit_bomb: Option<Texture>,
    pub hit_explosion: Option<Texture>,
    pub hit_explosion_big: Option<Texture>,
    hit_faces: Vec<Option<Texture>>,
    hit_face_center: (f32, f32),
    pub hit_explosion_pos: (f32, f32),
    hit_explosion_blend: BlendMode,
    hit_explosion_big_blend: BlendMode,
    pub notes_flash_cell: (u32, u32),
    pub notes_flash_frames: usize,
    pub notes_flash_timer_ms: f32,
    pub flying_notes_start: (f32, f32),
    pub flying_notes_endpoint: (f32, f32),
    pub flying_notes_sine: f32,
    pub flying_notes_timer_ms: f32,
    /// OpenTaiko Game_Lane_X/Y top-left position for player 1.
    pub lane_pos: (f32, f32),
    /// OpenTaiko Game_Lane_Sub_X/Y position for player 1.
    pub lane_sub_pos: (f32, f32),
    /// Judge popup slide (Game_Judge_Move) and position (Game_Judge_X/Y).
    pub judge_move: (f32, f32),
    pub judge_pos: (f32, f32),
    /// Game_Notes_Size = [w, h] per cell (GameConfig.ini).
    pub notes_cell_w: u32,
    pub notes_cell_h: u32,
    judge_frame_blend: BlendMode,
    roll_color_mode: i32,
    notes_animated: bool,
    /// Skin resolution the coordinates refer to (Resolution=1920,1080).
    pub resolution: (f32, f32),
    /// OpenTaiko's four combo digit sheets.  The active sheet changes at the
    /// same 50/300 thresholds as CAct演奏Combo共通.
    pub combo: Option<Texture>,
    pub combo_big: Option<Texture>,
    pub combo_midium: Option<Texture>,
    pub combo_huge: Option<Texture>,
    pub combo_cell: (u32, u32),
    pub combo_cell_ex: (u32, u32),
    pub combo_padding: (f32, f32, f32),
    pub combo_scale: [f32; 3],
    /// P1 positions from Game_Taiko_Combo_X/Y, _Ex_X/Y and _Ex4_X/Y.
    pub combo_pos: (f32, f32),
    pub combo_ex_pos: (f32, f32),
    pub combo_ex4_pos: (f32, f32),
    pub combo_text: Option<Texture>,
    pub combo_guides: [Option<Texture>; 3],
    pub combo_effect: Option<Texture>,
    pub combo_text_pos: (f32, f32),
    /// OpenTaiko gameplay UI textures and their P1 positions.
    pub taiko_background: Option<Texture>,
    tower_taiko_background: Option<Texture>,
    dan_taiko_background: Option<Texture>,
    dan_certificate_background: Option<Texture>,
    dan_certificate_screen: Option<Texture>,
    dan_certificate_exams: DanCertificateExams,
    pub taiko_base: Option<Texture>,
    pub taiko_don: Option<Texture>,
    pub taiko_ka: Option<Texture>,
    pub taiko_frame: Option<Texture>,
    tower_taiko_frame: Option<Texture>,
    gauge_rainbow: Vec<Texture>,
    gauge_rainbow_timer: f64,
    gauge_line: Option<Texture>,
    gauge_norma_base: Option<Texture>,
    gauge_killzone: Option<Texture>,
    gauge_type: tja_core::GaugeType,
    gauge_norma: f32,
    gauge_total: usize,
    pub gauge_base: Option<Texture>,
    pub gauge: Option<Texture>,
    pub score: Option<Texture>,
    /// OpenTaiko gameplay judge meter and its 11-column number sheet.
    pub judge_meter: Option<Texture>,
    pub result_number: Option<Texture>,
    result_number_large_row: bool,
    pub judge_meter_pos: (f32, f32),
    pub judge_count_pos: [(f32, f32); 4],
    pub judge_rate_pos: [(f32, f32); 4],
    pub result_number_interval: (f32, f32),
    /// Automatic-play badge from the gameplay mod-icon strip.
    mod_icons: mod_icons::ModIcons,
    pub auto_icon: Option<Texture>,
    pub auto_icon_pos: (f32, f32),
    /// Red P1 score sheet used by OpenTaiko's transient score-add animation.
    pub score_add: Option<Texture>,
    pub score_add_pos: (f32, f32),
    score_add_plus: bool,
    judge_overlap: bool,
    /// Course symbol sheets indexed Easy, Normal, Hard, Oni, Edit.
    pub course_symbols: [Option<Texture>; 5],
    pub course_symbol_pos: (f32, f32),
    /// Large course symbol drawn behind the lane by `CActImplLaneTaiko`.
    /// SimpleStyle uses this as the prominent difficulty backdrop (for
    /// example the large green Normal mark visible above the lane).
    pub course_symbol_backs: [Option<Texture>; 5],
    pub course_symbol_back_pos: (f32, f32),
    /// Gameplay genre label template and fonts from the SimpleStyle skin.
    pub genre_template: Option<Texture>,
    pub title_font: Option<GlyphFont>,
    genre_font: Option<GlyphFont>,
    pub music_name_pos: (f32, f32),
    pub music_name_max_width: f32,
    pub music_name_font_size: f32,
    panel_text_colors: (u32, u32),
    chara_bounds: Option<(u32, u32, u32, u32)>,
    pub genre_pos: (f32, f32),
    pub genre_text_offset: (f32, f32),
    pub genre_text_font_size: f32,
    pub clear: Option<Texture>,
    pub clear_text_pos: (f32, f32),
    pub clear_text_rect: (u32, u32, u32, u32),
    pub clear_text_clear_rect: (u32, u32, u32, u32),
    pub soul: Option<Texture>,
    pub soul_pos: (f32, f32),
    pub soul_fire: Option<Texture>,
    pub soul_fire_pos: (f32, f32),
    /// SimpleStyle nameplate module shared by select, difficulty and gameplay.
    nameplate: NameplateSkin,
    /// SimpleStyle Normal/Up/0 and Down/0 background layers. These are the
    /// same assets drawn by OpenTaiko's bundled Script.lua.
    pub background_up_1st: Option<Texture>,
    pub background_up_2nd: Option<Texture>,
    pub background_up_3rd: Option<Texture>,
    pub background_down: Option<Texture>,
    pub background_down_scroll: Option<Texture>,
    pub taiko_background_pos: (f32, f32),
    pub taiko_pos: (f32, f32),
    pub taiko_frame_pos: (f32, f32),
    pub gauge_pos: (f32, f32),
    pub gauge_rect: (u32, u32, u32, u32),
    pub score_pos: (f32, f32),
    pub score_cell: (u32, u32),
    pub score_padding: f32,
    /// OpenTaiko background scripts for the default 1P scene.  Keep the
    /// script path intact so an external skin can replace the bundled assets
    /// without a Rust-side filename adapter.
    background_up_script: Option<LuaScript>,
    background_down_script: Option<LuaScript>,
    /// `CActImplMob` dancer script (`Graphics/5_Game/3_Mob/0/Script.lua`).
    /// Skins without it — for example jpn-nijiiro's legacy frame set — keep
    /// the actor absent exactly like OpenTaiko's `ScriptBG.Exists() == false`.
    mob_script: Option<LuaScript>,
    background_up_commands: Vec<LuaDrawCommand>,
    background_down_commands: Vec<LuaDrawCommand>,
    mob_commands: Vec<LuaDrawCommand>,
    background_up_script_textures: HashMap<String, Texture>,
    background_down_script_textures: HashMap<String, Texture>,
    mob_script_textures: HashMap<String, Texture>,
    background_up_sprite_slots: HashMap<String, u16>,
    background_down_sprite_slots: HashMap<String, u16>,
    mob_sprite_slots: HashMap<String, u16>,
    kusudama_sprite_slots: HashMap<String, u16>,
    background_sprite_assets: Vec<BackgroundSpriteAsset>,
    static_background_sprite_slots: [Option<u16>; 5],
    static_background_sprite_stream_enabled: bool,
    training_background: Option<TrainingBackgroundLayout>,
    training_background_ms: Option<f64>,
    background_up_script_last_ms: Option<f64>,
    background_down_script_last_ms: Option<f64>,
    mob_script_last_ms: Option<f64>,
    background_sprite_stream_disabled: bool,
    /// The mob stream degrades independently from the background stream: a
    /// script the GPU path cannot represent keeps the CPU mob pixels while
    /// the background sprites continue.
    mob_sprite_stream_disabled: bool,
    /// `CActImplFooter` static strip drawn flush with the bottom-left corner.
    pub footer: Option<Texture>,
    /// `CActImplDancer` legacy frame actor; None without `2_Dancer/{1..}`.
    dancer: Option<DancerActor>,
    /// `CActImplCharacter` set 0 actor; None without `11_Characters/0`.
    chara: Option<CharaActor>,
    puchi: Option<puchi::PuchiChara>,
    roll_skin: roll::RollSkin,
    kusudama: Option<kusudama::KusudamaSkin>,
    tower_gameplay: TowerGameplaySkin,
    balloon_actor_active: bool,
    balloon_actor: Option<tja_render::BalloonActorDraw>,
    balloon_actor_offset: (f32,f32),
    /// Retained background pixels avoid replaying every tiled Script.lua
    /// sprite on high-refresh displays.  The cache is refreshed at the
    /// 60Hz gameplay clock while notes and judgement continue at display rate.
    gameplay_background_cache: Option<GameplayBackgroundCache>,
    /// The Android playfield presents the lower scrolling background as a
    /// separate high-refresh layer. Keep its viewport cache independent from
    /// the full-frame cache above; alternating 1920x1080 and 1920x540 views
    /// would otherwise invalidate the retained pixels on every callback.
    gameplay_background_overlay_cache: Option<GameplayBackgroundCache>,
    /// Retained gameplay layers that do not change at display rate.  This
    /// keeps the OpenTaiko layer order while avoiding repeated lane/frame,
    /// nameplate, title and taiko-base blits at 120Hz.
    gameplay_static_cache: Option<GameplayStaticCache>,
}

struct TowerFloorSet {
    name: String,
    bases: Vec<Texture>,
    decorations: Vec<Texture>,
    top: Option<Texture>,
}

struct TowerGameplaySkin {
    sky: Option<Texture>,
    miss: Option<Texture>,
    floors: Vec<TowerFloorSet>,
    standing: Vec<Texture>,
    climbing: Vec<Texture>,
    running: Vec<Texture>,
    soul: Option<Texture>,
    fire: Option<Texture>,
    sky_pos: (f32, f32),
    sky_size: (f32, f32),
    body_pos: (f32, f32),
    deco_pos: (f32, f32),
    floor_move: (f32, f32),
    don_pos: (f32, f32),
    don_move: (f32, f32),
    miss_pos: (f32, f32),
    floor_number_pos: (f32, f32),
    life_number_pos: (f32, f32),
    soul_pos: (f32, f32),
    fire_pos: (f32, f32),
}

impl TowerGameplaySkin {
    fn load(dir: &std::path::Path, config: &SkinConfig) -> Self {
        let point = |key: &str, default: (f32, f32)| {
            let mut values = config
                .get(key)
                .into_iter()
                .flat_map(|value| value.split(','))
                .filter_map(|value| value.trim().parse::<f32>().ok());
            (
                values.next().unwrap_or(default.0),
                values.next().unwrap_or(default.1),
            )
        };
        let single = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|value| value.trim().parse::<f32>().ok())
                .unwrap_or(default)
        };
        let mut floors = std::fs::read_dir(dir.join("Graphics/5_Game/20_Tower/Tower_Floors"))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .collect::<Vec<_>>();
        floors.sort_by_key(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .parse::<usize>()
                .unwrap_or(usize::MAX)
        });
        let floors = floors
            .into_iter()
            .map(|entry| {
                let path = entry.path();
                TowerFloorSet {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    bases: numbered_texture_frames(&path.join("Base"), "Base"),
                    decorations: numbered_texture_frames(&path.join("Deco"), "Deco"),
                    top: texture::from_file(&path.join("Top.png")).ok(),
                }
            })
            .collect();
        let actor = dir.join("Graphics/5_Game/20_Tower/Tower_Don/0");
        let sky_size = point("Game_Tower_Sky_Gradient_Size", (1280.0, 316.0));
        Self {
            sky: texture::from_file(&dir.join("Graphics/5_Game/20_Tower/Sky_Gradient.png")).ok(),
            miss: texture::from_file(&dir.join("Graphics/5_Game/20_Tower/Miss.png")).ok(),
            floors,
            standing: numbered_texture_frames(&actor.join("Standing"), "Standing"),
            climbing: numbered_texture_frames(&actor.join("Climbing"), "Climbing"),
            running: numbered_texture_frames(&actor.join("Running"), "Running"),
            soul: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Soul.png")).ok(),
            fire: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Fire.png")).ok(),
            sky_pos: point("Game_Tower_Sky_Gradient", (0.0, 360.0)),
            sky_size,
            body_pos: point("Game_Tower_Floors_Body", (640.0, 676.0)),
            deco_pos: point("Game_Tower_Floors_Deco", (460.0, 640.0)),
            floor_move: point("Game_Tower_Floors_Move", (0.0, 288.0)),
            don_pos: point("Game_Tower_Don", (590.0, 648.0)),
            don_move: point("Game_Tower_Don_Move", (300.0, 0.0)),
            miss_pos: point("Game_Tower_Miss", (640.0, 520.0)),
            floor_number_pos: point("Game_Tower_Floor_Number", (556.0, 84.0)),
            life_number_pos: point("Game_Tower_Life_Number", (996.0, 106.0)),
            soul_pos: (
                single("Gauge_Soul_X_Tower", 958.0),
                single("Gauge_Soul_Y_Tower", 95.0),
            ),
            fire_pos: (
                single("Gauge_Soul_Fire_X_Tower", 886.0),
                single("Gauge_Soul_Fire_Y_Tower", 22.0),
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        floor: i64,
        total_floors: i64,
        floor_progress: f32,
        tower_type: Option<&str>,
        lives: i64,
        max_lives: i64,
        miss_elapsed_ms: Option<f32>,
        combo: Option<&Texture>,
    ) {
        if let Some(sky) = &self.sky {
            let width = self.sky_size.0.min(sky.width as f32);
            let height = self.sky_size.1.min(sky.height as f32);
            if width > 0.0 && height > 0.0 {
                sky.blit(
                    frame,
                    0,
                    0,
                    width as usize,
                    height as usize,
                    self.sky_pos.0 * gs,
                    self.sky_pos.1 * gs,
                    width * gs,
                    height * gs,
                );
            }
        }

        if !self.floors.is_empty() {
            let tower = tower_type
                .and_then(|name| self.floors.iter().position(|set| set.name == name))
                .or_else(|| tower_type.and_then(|name| name.parse::<usize>().ok()))
                .and_then(|index| self.floors.get(index))
                .unwrap_or(&self.floors[0]);
            let measure = floor.saturating_sub(1).max(0) as usize;
            let next_progress = floor_progress.clamp(0.0, 1.0);
            let x_move = self.floor_move.0 * next_progress;
            let y_move = self.floor_move.1 * next_progress;
            let base_offset = if measure == 0 && tower.bases.len() > 1 {
                1
            } else {
                0
            };
            let deco_offset = if measure == 0 && tower.decorations.len() > 1 {
                1
            } else {
                0
            };
            let base_index = (measure / 10 + base_offset) % tower.bases.len().max(1);
            let deco_index = (measure + deco_offset) % tower.decorations.len().max(1);
            if floor >= total_floors.max(1) {
                if let Some(top) = &tower.top {
                    draw_tower_bottom_center(
                        frame,
                        top,
                        self.body_pos.0 + x_move,
                        self.body_pos.1 + y_move,
                        gs,
                    );
                }
            } else if let Some(base) = tower.bases.get(base_index) {
                draw_tower_bottom_center(
                    frame,
                    base,
                    self.body_pos.0 + x_move,
                    self.body_pos.1 + y_move,
                    gs,
                );
            }
            if let Some(deco) = tower.decorations.get(deco_index) {
                draw_tower_bottom_center(
                    frame,
                    deco,
                    self.deco_pos.0 + x_move,
                    self.deco_pos.1 + y_move,
                    gs,
                );
            }
            if measure + 1 < total_floors.max(0) as usize {
                let next_base = ((measure + 1) / 10) % tower.bases.len().max(1);
                let next_deco = (measure + 1) % tower.decorations.len().max(1);
                let reveal = (self.floor_move.1 * (1.0 - next_progress)).round().max(0.0) as usize;
                if let Some(base) = tower.bases.get(next_base) {
                    if reveal < base.height {
                        let crop_height = base.height - reveal;
                        base.blit(
                            frame,
                            0,
                            reveal,
                            base.width,
                            crop_height,
                            (self.body_pos.0 - self.floor_move.0 + x_move
                                - base.width as f32 / 2.0)
                                * gs,
                            (self.body_pos.1 - self.floor_move.1 + y_move - crop_height as f32)
                                * gs,
                            base.width as f32 * gs,
                            crop_height as f32 * gs,
                        );
                    }
                }
                if let Some(deco) = tower.decorations.get(next_deco) {
                    draw_tower_bottom_center(
                        frame,
                        deco,
                        self.deco_pos.0 - self.floor_move.0 + x_move,
                        self.deco_pos.1 - self.floor_move.1 + y_move,
                        gs,
                    );
                }
            }

            let climbing = next_progress < 0.55;
            let running = (0.55..0.82).contains(&next_progress);
            let frames = if climbing {
                &self.climbing
            } else if running {
                &self.running
            } else {
                &self.standing
            };
            if !frames.is_empty() {
                let anim_time = if climbing {
                    next_progress as f64 / 0.55 * 1000.0
                } else if running {
                    (next_progress as f64 - 0.55) / 0.27 * 500.0
                } else {
                    now_ms / 200.0
                };
                let frame_index = (anim_time.max(0.0) / 125.0) as usize % frames.len();
                let don = &frames[frame_index];
                let travel = if climbing {
                    (next_progress / 0.55).clamp(0.0, 1.0)
                } else if running {
                    ((next_progress - 0.55) / 0.27).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                draw_tower_bottom_center(
                    frame,
                    don,
                    self.don_pos.0 + self.don_move.0 * travel,
                    self.don_pos.1 + self.don_move.1 * travel,
                    gs,
                );
            }
        }

        if let (Some(soul), Some(fire)) = (&self.soul, &self.fire) {
            let fire_width = (fire.width / 8).max(1);
            let fire_frame = (now_ms.max(0.0) / 50.0) as usize % 8;
            fire.blit(
                frame,
                fire_frame * fire_width,
                0,
                fire_width,
                fire.height,
                self.fire_pos.0 * gs,
                self.fire_pos.1 * gs,
                fire_width as f32 * gs,
                fire.height as f32 * gs,
            );
            let cell_height = (soul.height / 2).max(1);
            soul.blit(
                frame,
                0,
                cell_height,
                soul.width,
                cell_height,
                self.soul_pos.0 * gs,
                self.soul_pos.1 * gs,
                soul.width as f32 * gs,
                cell_height as f32 * gs,
            );
        }
        if let (Some(miss), Some(elapsed)) = (&self.miss, miss_elapsed_ms.filter(|ms| *ms < 1000.0))
        {
            let opacity = ((1000.0 - elapsed).min(255.0) / 255.0).clamp(0.0, 1.0);
            miss.blit_with_opacity(
                frame,
                0,
                0,
                miss.width,
                miss.height,
                (self.miss_pos.0 - miss.width as f32 / 2.0) * gs,
                (self.miss_pos.1 - miss.height as f32) * gs,
                miss.width as f32 * gs,
                miss.height as f32 * gs,
                opacity,
            );
        }
        if let Some(combo) = combo {
            draw_tower_counter(
                frame,
                combo,
                floor.max(1),
                self.floor_number_pos,
                1.4,
                0xFFFF_9933,
                gs,
                -1.0,
            );
            let lives = lives.clamp(0, 999);
            let life_color = if max_lives > 0 && lives as f32 / max_lives as f32 > 0.5 {
                0xFF33_FF33
            } else if max_lives > 0 && lives as f32 / max_lives as f32 >= 0.2 {
                0xFFFFFF33
            } else {
                0xFFFF3333
            };
            draw_tower_counter(
                frame,
                combo,
                lives,
                self.life_number_pos,
                1.1,
                life_color,
                gs,
                1.0,
            );
        }
    }
}

fn draw_tower_bottom_center(frame: &mut Frame, texture: &Texture, x: f32, y: f32, gs: f32) {
    texture.blit(
        frame,
        0,
        0,
        texture.width,
        texture.height,
        (x - texture.width as f32 / 2.0) * gs,
        (y - texture.height as f32) * gs,
        texture.width as f32 * gs,
        texture.height as f32 * gs,
    );
}

fn numbered_texture_frames(directory: &std::path::Path, prefix: &str) -> Vec<Texture> {
    let mut files = std::fs::read_dir(directory)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?;
            let index = stem.strip_prefix(prefix)?.parse::<usize>().ok()?;
            Some((index, path))
        })
        .collect::<Vec<_>>();
    files.sort_by_key(|(index, _)| *index);
    files
        .into_iter()
        .filter_map(|(_, path)| texture::from_file(&path).ok())
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn draw_tower_counter(
    frame: &mut Frame,
    texture: &Texture,
    value: i64,
    anchor: (f32, f32),
    scale: f32,
    tint: u32,
    gs: f32,
    direction: f32,
) {
    let cell_width = texture.width / 10;
    if cell_width == 0 || texture.height == 0 {
        return;
    }
    let text = value.max(0).to_string();
    let digit_count = text.len();
    for (index, byte) in text.bytes().enumerate() {
        let Some(digit) = byte.checked_sub(b'0').map(usize::from) else {
            continue;
        };
        let x =
            anchor.0 + direction * (cell_width as f32 - 8.0) * (digit_count - index) as f32 * scale;
        texture.blit_tinted(
            frame,
            digit * cell_width,
            0,
            cell_width,
            texture.height,
            x * gs,
            anchor.1 * gs,
            cell_width as f32 * scale * gs,
            texture.height as f32 * scale * gs,
            tint,
        );
    }
}

struct GameplayBackgroundCache {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    last_ms: Option<f64>,
    gauge: f32,
    is_clear: bool,
    is_gogo: bool,
    bpm: f32,
    course_index: i32,
}

struct GameplayStaticCache {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    last_ms: Option<f64>,
}

struct DanCertificateExams {
    base: Option<Texture>,
    base_small: Option<Texture>,
    mini_base: Option<Texture>,
    gauge_base: Option<Texture>,
    gauges: [Option<Texture>; 4],
    number: Option<Texture>,
    small_number: Option<Texture>,
    mini_number: Option<Texture>,
    dan_icon: Option<Texture>,
    exam_type: Option<Texture>,
    exam_range: Option<Texture>,
    bar_size: (u32, u32),
    number_size: (u32, u32),
    small_number_size: (u32, u32),
    mini_number_size: (u32, u32),
    exam_type_size: (u32, u32),
    exam_range_size: (u32, u32),
    exam_font_size: f32,
    x: Vec<f32>,
    y: Vec<f32>,
    base_offset_x: Vec<f32>,
    base_offset_y: Vec<f32>,
    small_base_offset_x: Vec<f32>,
    small_base_offset_y: Vec<f32>,
    dan_offset: (f32, f32),
    dan_icon_offset: (f32, f32),
    dan_icon_mini_offset: (f32, f32),
    dan_icon_title_offset: (f32, f32),
    dan_icon_title_size: f32,
    dan_icon_colors: Vec<u32>,
    number_offset: (f32, f32),
    exam_offset: (f32, f32),
    padding: f32,
    number_padding: f32,
    small_number_padding: f32,
    exam_range_padding: f32,
    number_scale: f32,
    exam_number_scale: f32,
}

fn open_taiko_dan_icon_colors() -> Vec<u32> {
    vec![
        0xFFFF_0000,
        0xFF00_8000,
        0xFF00_00FF,
        0xFFFF_00FF,
        0xFFFF_FF00,
        0xFF00_FFFF,
        0xFFA5_2A2A,
        0xFF80_8080,
        0xFF00_6400,
        0xFF00_0000,
    ]
}

impl DanCertificateExams {
    fn load(dir: &std::path::Path, config: &SkinConfig) -> Self {
        let asset = |name: &str| {
            texture::from_file(&dir.join(format!("Graphics/5_Game/17_DanC/{name}.png"))).ok()
        };
        let values = |key: &str, defaults: &[f32]| {
            let parsed: Vec<f32> = config
                .get(key)
                .into_iter()
                .flat_map(|value| value.split(','))
                .filter_map(|part| part.trim().parse().ok())
                .collect();
            if parsed.is_empty() {
                defaults.to_vec()
            } else {
                parsed
            }
        };
        let scalar = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(default)
        };
        Self {
            base: asset("Base"),
            base_small: asset("Base_Small"),
            mini_base: asset("SmallBase"),
            gauge_base: asset("Gauge_Base"),
            gauges: [
                asset("Gauge_Normal"),
                asset("Gauge_Reach"),
                asset("Gauge_Clear"),
                asset("Gauge_Flush"),
            ],
            number: asset("Number"),
            small_number: asset("Small_Number"),
            mini_number: asset("MiniNumber"),
            dan_icon: texture::from_file(&dir.join("Graphics/3_DaniSelect/DanIcon.png")).ok(),
            exam_type: asset("ExamType"),
            exam_range: asset("ExamRange"),
            bar_size: config.size2("Game_DanC_Size", (1006, 92)),
            number_size: config.size2("Game_DanC_Number_Size", (48, 58)),
            small_number_size: config.size2("Game_DanC_Small_Number_Size", (24, 29)),
            mini_number_size: config.size2("Game_DanC_MiniNumber_Size", (23, 28)),
            exam_type_size: config.size2("Game_DanC_ExamType_Size", (247, 28)),
            exam_range_size: config.size2("Game_DanC_ExamRange_Size", (54, 30)),
            exam_font_size: scalar("Game_DanC_ExamFont_Size", 14.0),
            x: values("Game_DanC_X", &[807.0, 70.0, 70.0, 70.0]),
            y: values("Game_DanC_Y", &[116.0, 292.0, 292.0, 292.0]),
            base_offset_x: values("Game_DanC_Base_Offset_X", &[0.0, 503.0]),
            base_offset_y: values("Game_DanC_Base_Offset_Y", &[0.0, 0.0]),
            small_base_offset_x: values("Game_DanC_SmallBase_Offset_X", &[745.0, 410.0]),
            small_base_offset_y: values("Game_DanC_SmallBase_Offset_Y", &[119.0, 119.0]),
            dan_offset: config_pair_value(config, "Game_DanC_Offset", (259.0, 27.0)),
            dan_icon_offset: config_pair_value(config, "Game_DanC_DanIcon_Offset", (44.0, 57.0)),
            dan_icon_mini_offset: config_pair_value(
                config,
                "Game_DanC_DanIcon_Offset_Mini",
                (-19.0, 11.0),
            ),
            dan_icon_title_offset: config_pair_value(
                config,
                "DaniSelect_DanIconTitle_Offset",
                (0.0, 9.0),
            ),
            dan_icon_title_size: scalar("DaniSelect_DanIconTitle_Size", 27.0),
            dan_icon_colors: config
                .get("DaniSelect_DanIcon_Color")
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(tja_render::ini::parse_hex_color)
                        .collect()
                })
                .unwrap_or_else(open_taiko_dan_icon_colors),
            number_offset: config_pair_value(
                config,
                "Game_DanC_Number_Small_Number_Offset",
                (428.0, 57.0),
            ),
            exam_offset: config_pair_value(config, "Game_DanC_Exam_Offset", (333.0, 41.0)),
            padding: scalar("Game_DanC_Padding", 9.0),
            number_padding: scalar("Game_DanC_Number_Padding", 35.0),
            small_number_padding: scalar("Game_DanC_Number_Small_Padding", 41.0),
            exam_range_padding: scalar("Game_DanC_ExamRange_Padding", 49.0),
            number_scale: scalar("Game_DanC_Number_Small_Scale", 0.92),
            exam_number_scale: scalar("Game_DanC_Exam_Number_Scale", 0.47),
        }
    }

    #[allow(clippy::too_many_arguments, clippy::needless_option_as_deref)]
    fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        exams: &[tja_core::DanExamResult],
        song_index: usize,
        segment_count: usize,
        mut font: Option<&mut GlyphFont>,
    ) {
        if let Some(gauge) = exams.iter().find(|exam| {
            dan_exam_is_visible(exam, exams, song_index, segment_count)
                && exam.exam.kind == tja_core::DanExamType::Gauge
        }) {
            self.draw_gauge_exam(
                frame,
                gs,
                resolution,
                gauge,
                song_index,
                font.as_deref_mut(),
            );
        }
        let count = exams
            .iter()
            .filter(|exam| {
                dan_exam_is_visible(exam, exams, song_index, segment_count)
                    && exam.exam.kind != tja_core::DanExamType::Gauge
            })
            .count();
        for (position, exam) in exams
            .iter()
            .filter(|exam| {
                dan_exam_is_visible(exam, exams, song_index, segment_count)
                    && exam.exam.kind != tja_core::DanExamType::Gauge
            })
            .enumerate()
        {
            let is_small = position >= 3 || (count > 3 && count % 3 > position) || count == 6;
            let y_index = position % 3 + 1;
            let offset_index = if position >= 3 { 1 } else { 0 };
            let origin_x = self.x.get(1).copied().unwrap_or(70.0);
            let origin_y = self.y.get(1).copied().unwrap_or(292.0);
            let bar_x = origin_x + self.base_offset_x.get(offset_index).copied().unwrap_or(0.0);
            let bar_y = origin_y
                + self.base_offset_y.get(offset_index).copied().unwrap_or(0.0)
                + self.bar_size.1 as f32 * y_index as f32
                + y_index as f32 * self.padding;
            let base = if is_small {
                self.base_small.as_ref().or(self.base.as_ref())
            } else {
                self.base.as_ref()
            };
            if let Some(base) = base {
                let cell_h = (self.bar_size.1 as usize).min(base.height / 2);
                let cell_w = if is_small {
                    base.width.min(self.bar_size.0 as usize / 2)
                } else {
                    base.width.min(self.bar_size.0 as usize)
                };
                if cell_h > 0 && cell_w > 0 {
                    base.blit(
                        frame,
                        0,
                        0,
                        cell_w,
                        cell_h,
                        bar_x * gs,
                        bar_y * gs,
                        cell_w as f32 * gs,
                        cell_h as f32 * gs,
                    );
                }
            }

            let lower_y = bar_y + self.bar_size.1 as f32 + self.padding;
            let red = exam.exam.red_value.max(0) as f64;
            let displayed = if exam.exam.less {
                (red - exam.value).max(0.0)
            } else {
                exam.value.max(0.0)
            };
            let percent = if red > 0.0 {
                (displayed / red).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let gauge_row = if exam.status == tja_core::DanExamStatus::BetterSuccess {
                3
            } else if exam.status == tja_core::DanExamStatus::Success {
                2
            } else if percent >= 0.9 {
                1
            } else {
                0
            };
            if let Some(gauge) = self.gauges.get(gauge_row).and_then(Option::as_ref) {
                let x_scale = if is_small { 0.32154 } else { 1.0 };
                let width = (gauge.width as f64 * percent).round() as usize;
                if width > 0 {
                    gauge.blit(
                        frame,
                        0,
                        0,
                        width,
                        gauge.height,
                        (bar_x + self.dan_offset.0) * gs,
                        (lower_y - self.dan_offset.1) * gs,
                        width as f32 * x_scale * gs,
                        gauge.height as f32 * gs,
                    );
                }
            }
            let history = exams
                .iter()
                .filter(|previous| {
                    previous.song_index < song_index
                        && previous.exam.slot == exam.exam.slot
                        && previous.exam.kind != tja_core::DanExamType::Gauge
                })
                .collect::<Vec<_>>();
            if history.iter().any(|previous| previous.exam != exam.exam) {
                let offset_index = usize::from(is_small);
                for previous in history {
                    let mini_x = bar_x
                        + self
                            .small_base_offset_x
                            .get(offset_index)
                            .copied()
                            .unwrap_or(0.0);
                    let mini_y = bar_y
                        + self
                            .small_base_offset_y
                            .get(offset_index)
                            .copied()
                            .unwrap_or(0.0)
                        + (previous.song_index % 2) as f32 * 33.0 * resolution.1 / 720.0
                        - (self.bar_size.1 as f32 + self.padding);
                    let mini_scale = if is_small { 0.34 } else { 1.0 };
                    self.draw_segment_icon(
                        frame,
                        gs,
                        font.as_deref_mut(),
                        previous.song_index + 1,
                        (mini_x, mini_y),
                        self.dan_icon_mini_offset,
                        0.5,
                    );
                    if let Some(base) = &self.mini_base {
                        base.blit(
                            frame,
                            0,
                            0,
                            base.width,
                            base.height,
                            mini_x * gs,
                            mini_y * gs,
                            base.width as f32 * mini_scale * gs,
                            base.height as f32 * gs,
                        );
                    }
                    let value = previous.value.max(0.0);
                    let red = previous.exam.red_value.max(0) as f64;
                    let shown = if previous.exam.less {
                        (red - value).max(0.0)
                    } else {
                        value
                    };
                    let ratio = if red > 0.0 {
                        (shown / red).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let row = if previous.status == tja_core::DanExamStatus::BetterSuccess {
                        3
                    } else if previous.status == tja_core::DanExamStatus::Success {
                        2
                    } else if ratio >= 0.9 {
                        1
                    } else {
                        0
                    };
                    if let Some(gauge) = self.gauges.get(row).and_then(Option::as_ref) {
                        let width = (gauge.width as f64 * ratio).round() as usize;
                        if width > 0 {
                            gauge.blit(
                                frame,
                                0,
                                0,
                                width,
                                gauge.height,
                                (mini_x + 3.0) * gs,
                                (mini_y + 2.0) * gs,
                                width as f32
                                    * 0.23875
                                    * mini_scale
                                    * if is_small { 0.94 } else { 1.0 }
                                    * gs,
                                gauge.height as f32 * 0.35185 * gs,
                            );
                        }
                    }
                    self.draw_digits(
                        frame,
                        self.mini_number.as_ref(),
                        self.mini_number_size,
                        shown.round() as i64,
                        (mini_x + 11.0, mini_y + 20.0),
                        14.0 * resolution.0 / 1280.0,
                        1.0,
                        1.0,
                        previous.status == tja_core::DanExamStatus::BetterSuccess,
                        gs,
                    );
                }
            }
            self.draw_digits(
                frame,
                self.number.as_ref(),
                self.number_size,
                displayed.round() as i64,
                (bar_x + self.number_offset.0, lower_y - self.number_offset.1),
                if is_small {
                    self.number_padding * 0.6
                } else {
                    self.number_padding
                },
                self.number_scale * if is_small { 0.6 } else { 1.0 },
                self.number_scale * if is_small { 0.8 } else { 1.0 },
                exam.status == tja_core::DanExamStatus::BetterSuccess,
                gs,
            );
            self.draw_condition(frame, gs, lower_y, bar_x, exam, font.as_deref_mut());
        }
    }

    fn draw_gauge_exam(
        &self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        exam: &tja_core::DanExamResult,
        song_index: usize,
        mut font: Option<&mut GlyphFont>,
    ) {
        let Some(&origin_x) = self.x.first() else {
            return;
        };
        let origin_y = self.y.first().copied().unwrap_or(116.0);
        let scale = 14.0 * resolution.0 / 1280.0;
        let value = exam.exam.red_value.max(0);
        let mut digits = [0u8; 20];
        let digit_count = decimal_digits(value as u64, &mut digits);
        let x = origin_x - (50.0 - value as f32 / 2.0) * scale + 4.0;
        if let Some(base) = &self.gauge_base {
            base.blit(
                frame,
                0,
                0,
                base.width,
                base.height,
                x * gs,
                origin_y * gs,
                base.width as f32 * gs,
                base.height as f32 * gs,
            );
        }
        if song_index > 0 {
            self.draw_segment_icon(
                frame,
                gs,
                font.as_deref_mut(),
                song_index + 1,
                (x, origin_y),
                self.dan_icon_offset,
                0.6,
            );
        }
        if let Some(font) = font {
            font.draw_text_centered(
                frame,
                "魂ゲージ",
                (x + 104.0 * resolution.0 / 1280.0) * gs,
                (origin_y + 21.0 * resolution.1 / 720.0) * gs,
                self.exam_font_size * gs,
                0xFFFF_FFFF,
            );
        }
        self.draw_digits(
            frame,
            self.small_number.as_ref(),
            self.small_number_size,
            value as i64,
            (
                x + 292.0 * resolution.0 / 1280.0
                    - digit_count as f32 * self.small_number_padding * self.exam_number_scale,
                origin_y - self.exam_offset.1 + 64.0 * resolution.0 / 1280.0,
            ),
            self.small_number_padding * self.exam_number_scale,
            self.exam_number_scale,
            self.exam_number_scale,
            false,
            gs,
        );
    }

    fn draw_segment_icon(
        &self,
        frame: &mut Frame,
        gs: f32,
        font: Option<&mut GlyphFont>,
        count: usize,
        position: (f32, f32),
        offset: (f32, f32),
        scale: f32,
    ) {
        let Some(icon) = self.dan_icon.as_ref() else {
            return;
        };
        let tint = self
            .dan_icon_colors
            .get(count.saturating_sub(1))
            .or_else(|| self.dan_icon_colors.last())
            .copied()
            .unwrap_or(0xFFFF_FFFF);
        let width = icon.width as f32 * scale * gs;
        let height = icon.height as f32 * scale * gs;
        let x = (position.0 + offset.0) * gs;
        let y = (position.1 + offset.1) * gs;
        icon.blit_tinted(
            frame,
            0,
            0,
            icon.width,
            icon.height,
            x - width / 2.0,
            y - height / 2.0,
            width,
            height,
            tint,
        );
        if let Some(font) = font {
            let suffix = match count {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            };
            font.draw_text_centered(
                frame,
                &format!("{count}{suffix}"),
                x + self.dan_icon_title_offset.0 * gs,
                y + self.dan_icon_title_offset.1 * gs,
                self.dan_icon_title_size * scale * gs,
                0xFFFF_FFFF,
            );
        }
    }

    #[allow(clippy::needless_option_as_deref)]
    fn draw_condition(
        &self,
        frame: &mut Frame,
        gs: f32,
        lower_y: f32,
        bar_x: f32,
        exam: &tja_core::DanExamResult,
        mut font: Option<&mut GlyphFont>,
    ) {
        let range_x = bar_x + self.exam_offset.0 - self.exam_range_size.0 as f32;
        let range_y = lower_y - self.exam_offset.1;
        if let Some(range) = &self.exam_range {
            let cell_h = self.exam_range_size.1 as usize;
            let row = usize::from(exam.exam.less);
            if cell_h > 0 && (row + 1) * cell_h <= range.height {
                range.blit(
                    frame,
                    0,
                    row * cell_h,
                    (self.exam_range_size.0 as usize).min(range.width),
                    cell_h,
                    range_x * gs,
                    range_y * gs,
                    self.exam_range_size.0 as f32 * gs,
                    cell_h as f32 * gs,
                );
            }
        }
        let red = exam.exam.red_value.max(0);
        let mut digits = [0u8; 20];
        let digit_count = decimal_digits(red as u64, &mut digits);
        self.draw_digits(
            frame,
            self.small_number.as_ref(),
            self.small_number_size,
            red as i64,
            (
                bar_x + self.exam_offset.0
                    - self.exam_range_padding
                    - digit_count as f32 * self.small_number_padding * self.exam_number_scale,
                range_y - 1.0,
            ),
            self.small_number_padding * self.exam_number_scale,
            self.exam_number_scale,
            self.exam_number_scale,
            false,
            gs,
        );
        let type_width = self.exam_type_size.0 as f32;
        let type_height = self.exam_type_size.1 as f32;
        let type_x = bar_x + self.exam_offset.0 - type_width + 22.0;
        let type_y = lower_y - self.exam_offset.1 - 48.0;
        if let Some(backdrop) = &self.exam_type {
            let width = (self.exam_type_size.0 as usize).min(backdrop.width);
            let height = (self.exam_type_size.1 as usize).min(backdrop.height);
            backdrop.blit(
                frame,
                0,
                0,
                width,
                height,
                type_x * gs,
                type_y * gs,
                width as f32 * gs,
                height as f32 * gs,
            );
        }
        if let Some(font) = font.as_deref_mut() {
            font.draw_text_centered(
                frame,
                dan_exam_label(exam.exam.kind),
                (type_x + type_width / 2.0) * gs,
                (type_y + (type_height - 14.0) / 2.0) * gs,
                self.exam_font_size * gs,
                0xFFFF_FFFF,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_digits(
        &self,
        frame: &mut Frame,
        texture: Option<&Texture>,
        cell: (u32, u32),
        value: i64,
        anchor: (f32, f32),
        padding: f32,
        scale_x: f32,
        scale_y: f32,
        gold: bool,
        gs: f32,
    ) {
        let (Some(texture), (cell_w, cell_h)) = (texture, cell) else {
            return;
        };
        let (cell_w, cell_h) = (cell_w as usize, cell_h as usize);
        if cell_w == 0 || cell_h == 0 || texture.width < cell_w * 10 || value < 0 {
            return;
        }
        let mut digits = [0u8; 20];
        let count = decimal_digits(value as u64, &mut digits);
        let row = usize::from(gold);
        if (row + 1) * cell_h > texture.height {
            return;
        }
        for (index, digit) in digits[..count].iter().enumerate() {
            texture.blit_tinted(
                frame,
                *digit as usize * cell_w,
                row * cell_h,
                cell_w,
                cell_h,
                (anchor.0 + index as f32 * padding - cell_w as f32 * scale_x / 2.0) * gs,
                (anchor.1 - cell_h as f32 * scale_y) * gs,
                cell_w as f32 * scale_x * gs,
                cell_h as f32 * scale_y * gs,
                0xFFFF_FFFF,
            );
        }
    }
}

fn dan_exam_is_visible(
    exam: &tja_core::DanExamResult,
    exams: &[tja_core::DanExamResult],
    song_index: usize,
    segment_count: usize,
) -> bool {
    exam.song_index == song_index
        || (song_index > 0
            && exam.song_index == 0
            && !exams.iter().any(|candidate| {
                candidate.song_index == segment_count.saturating_sub(1)
                    && candidate.exam.slot == exam.exam.slot
            }))
}

fn config_pair_value(config: &SkinConfig, key: &str, default: (f32, f32)) -> (f32, f32) {
    let values: Vec<f32> = config
        .get(key)
        .into_iter()
        .flat_map(|value| value.split(','))
        .filter_map(|part| part.trim().parse().ok())
        .collect();
    (
        values.first().copied().unwrap_or(default.0),
        values.get(1).copied().unwrap_or(default.1),
    )
}

fn dan_exam_label(kind: tja_core::DanExamType) -> &'static str {
    match kind {
        tja_core::DanExamType::Gauge => "魂ゲージ",
        tja_core::DanExamType::Score => "スコア",
        tja_core::DanExamType::Accuracy => "精度",
        tja_core::DanExamType::PercentPerfect => "良率",
        tja_core::DanExamType::Roll => "連打数",
        tja_core::DanExamType::Hit => "叩けた数",
        tja_core::DanExamType::Combo => "コンボ数",
        tja_core::DanExamType::JudgePerfect => "良の数",
        tja_core::DanExamType::JudgeGood => "可の数",
        tja_core::DanExamType::JudgeBad => "不可の数",
        tja_core::DanExamType::JudgeAlib => "ADLIB数",
        tja_core::DanExamType::JudgeMine => "すずどん数",
    }
}

/// `CActImplDancer` states. OpenTaiko also has In(1)/Out(2) entrance/exit
/// states fed by `2_Dancer/{set}/{n}_In|_Out` frame sets that no bundled skin
/// ships, so this port switches hidden/loop directly.
const DANCER_HIDDEN: u8 = 0;
const DANCER_LOOP: u8 = 3;

/// `CActImplDancer`: the legacy Nijiiro strip `2_Dancer/{1..}/{p}.png` read
/// with the SkinConfig `Game_Dancer_*` keys (both bundled skins lack the
/// OpenTaiko 0.6 `DancerConfig.txt` set format).
struct DancerActor {
    format: crate::config::SkinFormat,
    /// Per-dancer frame strips, 1P order left-to-right.
    frames: Vec<Vec<Texture>>,
    /// `Game_Dancer_X/Y` center positions in skin-resolution coordinates.
    x: Vec<f32>,
    y: Vec<f32>,
    /// `Game_Dancer_Motion` frame enumeration.
    motion: Vec<usize>,
    /// `Game_Dancer_Beat`: beats per full motion loop.
    beat: f32,
    /// `Game_Dancer_Gauge` appearance thresholds, one per dancer.
    gauge: Vec<f32>,
    /// Current per-dancer state (`DANCER_HIDDEN`/`DANCER_LOOP`).
    states: Vec<u8>,
    entrances: Vec<Vec<Texture>>,
    exits: Vec<Vec<Texture>>,
    in_motion: Vec<usize>,
    out_motion: Vec<usize>,
    in_interval: f32,
    out_interval: f32,
    transition: Vec<f32>,
    /// BPM-synced loop counter; OpenTaiko resets it to 0 at >= 1 before
    /// picking the frame, so the last motion entry is never displayed.
    counter: f32,
    last_ms: Option<f64>,
}

/// `CActImplCharacter` set 0 (`11_Characters/0`): Normal/GoGo/Clear strips
/// plus the legacy `Game_Chara_*` keys of its `CharaConfig.txt`.
struct CharaActor {
    format: crate::config::SkinFormat,
    normal: Vec<Texture>,
    gogo: Vec<Texture>,
    clear: Vec<Texture>,
    gogo_max: Vec<Texture>,
    clear_max: Vec<Texture>,
    motion_normal: Vec<usize>,
    motion_gogo: Vec<usize>,
    motion_clear: Vec<usize>,
    motion_gogo_max: Vec<usize>,
    motion_clear_max: Vec<usize>,
    beat_normal: f32,
    beat_gogo: f32,
    beat_clear: f32,
    beat_gogo_max: f32,
    beat_clear_max: f32,
    /// `Game_Chara_X/Y` (1P) in the character sheet's own resolution.
    pos: (f32, f32),
    /// `Chara_Resolution` (OpenTaiko default 1280x720) that `pos` refers to.
    resolution: (f32, f32),
    /// Shared loop counter. `ReturnDefaultAnime` re-enters with
    /// `resetCounter: false`, so the phase carries across Normal/GoGo/Clear.
    counter: f32,
    legacy_counters: [f32; 3],
    gogo_start: Vec<Texture>,
    gogo_start_max: Vec<Texture>,
    gogo_start_clear: Vec<Texture>,
    motion_gogo_start: Vec<usize>,
    motion_gogo_start_max: Vec<usize>,
    motion_gogo_start_clear: Vec<usize>,
    beat_gogo_start_max: f32,
    beat_gogo_start_clear: f32,
    beat_gogo_start: f32,
    previous_gogo: bool,
    gogo_intro: Option<(f32, bool, bool)>,
    actions: [CharacterAnimation; 9],
    miss_loops: [CharacterAnimation; 2],
    action: Option<(f32, usize)>,
    previous_clear: bool,
    previous_max: bool,
    combo: u32,
    previous_combo: u32,
    misses: u32,
    previous_misses: u32,
    last_ms: Option<f64>,
}

struct CharacterAnimation {
    frames: Vec<Texture>,
    motion: Vec<usize>,
    beat: f32,
}

impl CharacterAnimation {
    fn sample(&self, counter: f32, legacy: bool) -> (Option<&Texture>, bool) {
        let count = if legacy { self.frames.len() } else { self.motion.len() };
        if count == 0 { return (None, true); }
        let index = ((counter.max(0.0) * count as f32) as usize).min(count - 1);
        let source = if legacy { index } else { self.motion[index] };
        (self.frames.get(source), if legacy { index == count - 1 } else { counter >= 1.0 })
    }
}

fn roll_cell_rect(
    texture: &Texture,
    column: usize,
    row: usize,
    cell_w: usize,
    cell_h: usize,
    width_cells: usize,
) -> Option<(usize, usize, usize, usize)> {
    let sx = column.checked_mul(cell_w)?;
    let sy = row.checked_mul(cell_h)?;
    let sw = width_cells.checked_mul(cell_w)?;
    if sw == 0
        || cell_h == 0
        || sx.checked_add(sw)? > texture.width
        || sy.checked_add(cell_h)? > texture.height
    {
        return None;
    }
    Some((sx, sy, sw, cell_h))
}

#[allow(clippy::too_many_arguments)]
fn draw_roll_cell(
    frame: &mut Frame,
    texture: &Texture,
    column: usize,
    row: usize,
    cell_w: usize,
    cell_h: usize,
    width_cells: usize,
    x: f32,
    y: f32,
    scale: f32,
) -> bool {
    let Some((sx, sy, sw, sh)) = roll_cell_rect(texture, column, row, cell_w, cell_h, width_cells)
    else {
        return false;
    };
    texture.blit_with_opacity_tint_blend(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
        1.0,
        None,
        BlendMode::Normal,
    );
    true
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn draw_roll_cell_rotated(
    frame: &mut Frame,
    texture: &Texture,
    column: usize,
    row: usize,
    cell_w: usize,
    cell_h: usize,
    center: (f32, f32),
    size: (f32, f32),
    angle_degrees: f32,
    flip_x: bool,
) -> bool {
    let Some((sx, sy, sw, sh)) = roll_cell_rect(texture, column, row, cell_w, cell_h, 1) else {
        return false;
    };
    texture.blit_rotated_with_opacity_and_tint_flip(
        frame,
        sx,
        sy,
        sw,
        sh,
        center.0,
        center.1,
        size.0,
        size.1,
        angle_degrees,
        1.0,
        None,
        flip_x,
    );
    true
}

fn opentaiko_roll_body_center(head: (f32, f32), tail: (f32, f32), cell: (f32, f32)) -> (f32, f32) {
    let midpoint = (
        ((head.0 as i64 + tail.0 as i64) / 2) as f32,
        ((head.1 as i64 + tail.1 as i64) / 2) as f32,
    );
    (
        (midpoint.0 + cell.0 / 2.0).trunc(),
        (midpoint.1 + cell.1 / 2.0).trunc(),
    )
}

fn opentaiko_roll_tail_center(
    tail: (f32, f32),
    cell: (f32, f32),
    angle_degrees: f32,
) -> (f32, f32) {
    let radians = angle_degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let anchor = (tail.0 + cell.0 / 2.0, tail.1 + cell.1 / 2.0);
    let origin_x = cos * (-cell.0 / 2.0) + cell.0 / 2.0;
    let origin_y = -sin * (-cell.0 / 2.0) + cell.1 / 2.0;
    let top_left = ((anchor.0 - origin_x).trunc(), (anchor.1 - origin_y).trunc());
    (top_left.0 + cell.0 / 2.0, top_left.1 + cell.1 / 2.0)
}

#[allow(clippy::too_many_arguments)]
fn roll_sprite_commands(
    texture: &Texture,
    texture_slot: GameplaySpriteTexture,
    columns: RollColumns,
    cell_w: usize,
    cell_h: usize,
    anim_row: usize,
    head: (f32, f32),
    tail: (f32, f32),
    scale: f32,
    anchor_time_ms: f32,
    velocity: (f32, f32),
    show_body_tail: bool,
) -> Option<[Option<GameplaySpriteDraw>; 3]> {
    let mut commands = [None; 3];
    let rows = texture.height.checked_div(cell_h)?;
    if rows == 0 || cell_w == 0 || cell_h == 0 || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let anim_row = anim_row.min(rows - 1);
    let (head_x, head_y) = (head.0.trunc(), head.1.trunc());
    let (tail_x, tail_y) = (tail.0.trunc(), tail.1.trunc());
    if !show_body_tail {
        let (sx, sy, sw, sh) = roll_cell_rect(texture, columns.head, anim_row, cell_w, cell_h, 1)?;
        commands[0] = Some(animated_gameplay_sprite(
            texture_slot,
            (sx, sy, sw, sh),
            (head_x, head_y, sw as f32 * scale, sh as f32 * scale),
            1.0,
            anchor_time_ms,
            velocity,
            0.0,
            false,
        ));
        return Some(commands);
    }

    let head_size = (cell_w as f32 * scale, cell_h as f32 * scale);
    let dx = tail_x - head_x;
    let dy = tail_y - head_y;
    let distance = dx.hypot(dy);
    let angle = -dy.atan2(dx).to_degrees();
    let body_size = (distance + 2.0 * scale, head_size.1);
    let body_center = opentaiko_roll_body_center((head_x, head_y), (tail_x, tail_y), head_size);
    let (body_sx, body_sy, body_sw, body_sh) =
        roll_cell_rect(texture, columns.body, 0, cell_w, cell_h, 1)?;
    commands[0] = Some(animated_gameplay_sprite(
        texture_slot,
        (body_sx, body_sy, body_sw, body_sh),
        (
            body_center.0 - body_size.0 / 2.0,
            body_center.1 - body_size.1 / 2.0,
            body_size.0,
            body_size.1,
        ),
        1.0,
        anchor_time_ms,
        velocity,
        angle,
        true,
    ));

    let tail_center = opentaiko_roll_tail_center((tail_x, tail_y), head_size, angle);
    let (tail_sx, tail_sy, tail_sw, tail_sh) =
        roll_cell_rect(texture, columns.tail, anim_row, cell_w, cell_h, 1)?;
    commands[1] = Some(animated_gameplay_sprite(
        texture_slot,
        (tail_sx, tail_sy, tail_sw, tail_sh),
        (
            tail_center.0 - head_size.0 / 2.0,
            tail_center.1 - head_size.1 / 2.0,
            head_size.0,
            head_size.1,
        ),
        1.0,
        anchor_time_ms,
        velocity,
        angle,
        false,
    ));

    let (head_sx, head_sy, head_sw, head_sh) =
        roll_cell_rect(texture, columns.head, anim_row, cell_w, cell_h, 1)?;
    commands[2] = Some(animated_gameplay_sprite(
        texture_slot,
        (head_sx, head_sy, head_sw, head_sh),
        (head_x, head_y, head_size.0, head_size.1),
        1.0,
        anchor_time_ms,
        velocity,
        0.0,
        false,
    ));
    Some(commands)
}

#[allow(clippy::too_many_arguments)]
fn draw_roll_sprites(
    frame: &mut Frame,
    texture: &Texture,
    columns: RollColumns,
    cell_w: usize,
    cell_h: usize,
    anim_row: usize,
    head: (f32, f32),
    tail: (f32, f32),
    scale: f32,
) -> bool {
    let slot = match columns.texture {
        RollTextureKind::Notes => GameplaySpriteTexture::Notes,
        RollTextureKind::FuseRoll => GameplaySpriteTexture::FuseRoll,
    };
    let Some(commands) = roll_sprite_commands(
        texture,
        slot,
        columns,
        cell_w,
        cell_h,
        anim_row,
        head,
        tail,
        scale,
        0.0,
        (0.0, 0.0),
        true,
    ) else {
        return false;
    };
    commands
        .into_iter()
        .flatten()
        .all(|command| draw_texture_gameplay_sprite(frame, texture, command))
}

/// Run one background script frame without constructing a temporary command
/// stream. Each Lua phase is drawn before the next phase reuses the same
/// caller-owned buffer, preserving command order while keeping the steady
/// state allocation-free.
#[allow(clippy::too_many_arguments)]
fn draw_lua_background(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    frame: &mut Frame,
    scale: f32,
    clears: &[bool],
    gauges: &[f32],
    bpms: &[f32],
    delta_seconds: f32,
) -> Result<(), LuaScriptError> {
    script.set_game_context(1, false, clears, gauges, bpms)?;

    script.init_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.update_into(delta_seconds, commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.draw_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;
    Ok(())
}

fn game_background_texture_path(
    skin_root: &std::path::Path,
    section: &str,
    filename: &str,
) -> std::path::PathBuf {
    let scripted = skin_root.join(format!(
        "Graphics/5_Game/5_Background/Normal/{section}/0/{filename}"
    ));
    if scripted.is_file() {
        scripted
    } else {
        skin_root.join(format!("Graphics/5_Game/5_Background/0/{filename}"))
    }
}

fn register_background_sprite_path(
    path: &std::path::Path,
    texture: &Texture,
    skin_root: &std::path::Path,
    assets: &mut Vec<BackgroundSpriteAsset>,
    path_slots: &mut HashMap<String, u16>,
) -> Option<u16> {
    let relative = path.strip_prefix(skin_root).ok()?;
    let relative = relative.to_string_lossy().replace('\\', "/");
    if let Some(&slot) = path_slots.get(&relative) {
        return Some(slot);
    }
    if assets.len() >= MAX_BACKGROUND_SPRITE_TEXTURES {
        return None;
    }
    let slot = assets.len() as u16;
    assets.push(BackgroundSpriteAsset {
        relative_path: relative.clone(),
        source_path: path.to_path_buf(),
        texture: Some(texture.clone()),
    });
    path_slots.insert(relative, slot);
    Some(slot)
}

fn register_background_sprite_asset(
    filename: &str,
    texture: &Texture,
    script_dir: &std::path::Path,
    skin_root: &std::path::Path,
    script_slots: &mut HashMap<String, u16>,
    assets: &mut Vec<BackgroundSpriteAsset>,
    path_slots: &mut HashMap<String, u16>,
) -> bool {
    if script_slots.contains_key(filename) {
        return true;
    }
    let path = script_dir.join(filename);
    let Some(slot) = register_background_sprite_path(
        &path,
        texture,
        skin_root,
        assets,
        path_slots,
    ) else {
        return false;
    };
    script_slots.insert(filename.to_owned(), slot);
    true
}

#[allow(clippy::too_many_arguments)]
fn prime_lua_background_assets(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    script_slots: &mut HashMap<String, u16>,
    skin_root: &std::path::Path,
    assets: &mut Vec<BackgroundSpriteAsset>,
    path_slots: &mut HashMap<String, u16>,
) -> Result<bool, LuaScriptError> {
    let clears = [false];
    let gauges = [0.0];
    let bpms = [120.0];
    let script_dir = script.script_dir().to_path_buf();
    script.set_game_context(1, false, &clears, &gauges, &bpms)?;
    for phase in 0..3 {
        match phase {
            0 => script.init_into(commands)?,
            1 => script.update_into(0.0, commands)?,
            _ => script.draw_into(commands)?,
        }
        let mut supported = true;
        script.visit_resolved_draws(commands, 1.0, textures, |resolved| match resolved {
            ResolvedLuaDraw::Sprite {
                filename,
                texture,
                draw,
            } => {
                if !draw.opacity.is_finite()
                    || !draw.rotation_degrees.is_finite()
                    || draw.blend_mode == BlendMode::Sub
                {
                    supported = false;
                    return;
                }
                supported &= register_background_sprite_asset(
                    filename,
                    texture,
                    &script_dir,
                    skin_root,
                    script_slots,
                    assets,
                    path_slots,
                );
            }
            ResolvedLuaDraw::Text { .. } | ResolvedLuaDraw::Number { .. } => {
                supported = false;
            }
        })?;
        if !supported {
            return Ok(false);
        }
        for command in commands.iter() {
            if let LuaDrawCommand::AddGraph { filename } = command {
                // OpenTaiko stores missing optional Script.lua graphs as null
                // textures; they remain no-op draws and must not disable the
                // other background sprites in the same script.
                let Some(texture) = textures.get(filename) else {
                    continue;
                };
                if !register_background_sprite_asset(
                    filename,
                    texture,
                    &script_dir,
                    skin_root,
                    script_slots,
                    assets,
                    path_slots,
                ) {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn write_lua_background_sprites(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    scale: f32,
    clears: &[bool],
    gauges: &[f32],
    bpms: &[f32],
    sprite_slots: &HashMap<String, u16>,
    delta_seconds: f32,
    now_ms: f64,
    emitted: &mut usize,
    emit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
) -> Result<bool, LuaScriptError> {
    script.set_game_context(1, false, clears, gauges, bpms)?;
    for phase in 0..3 {
        match phase {
            0 => script.init_into(commands)?,
            1 => script.update_into(delta_seconds, commands)?,
            _ => script.draw_into(commands)?,
        }
        let mut supported = true;
        script.visit_resolved_draws(commands, scale, textures, |resolved| match resolved {
            ResolvedLuaDraw::Sprite {
                filename,
                texture: _,
                draw,
            } => {
                let Some(&dynamic_texture_index) = sprite_slots.get(filename) else {
                    supported = false;
                    return;
                };
                if !draw.opacity.is_finite()
                    || !draw.rotation_degrees.is_finite()
                    || draw.blend_mode == BlendMode::Sub
                {
                    supported = false;
                    return;
                }
                if *emitted >= MAX_BACKGROUND_SPRITES {
                    supported = false;
                    return;
                }
                // ScriptBG draws sampled positions directly. Lua may wrap tiles,
                // teleport sprites or reorder commands; a position difference is
                // not a motion contract. Extrapolating it flashes whole layers
                // offscreen at each wrap. Notes keep their authored velocities.
                let command = GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::LuaBackground,
                    dynamic_texture_index: Some(dynamic_texture_index),
                    source: draw.source,
                    destination: draw.destination,
                    opacity: draw.opacity,
                    tint: draw.tint.unwrap_or(0xFFFF_FFFF),
                    anchor_time_ms: now_ms as f32,
                    velocity: (0.0, 0.0),
                    rotation_degrees: draw.rotation_degrees,
                    flip_x: draw.flip_x,
                    blend_mode: draw.blend_mode,
                };
                if emit(command) {
                    *emitted += 1;
                } else {
                    supported = false;
                }
            }
            ResolvedLuaDraw::Text { .. } | ResolvedLuaDraw::Number { .. } => {
                supported = false;
            }
        })?;
        if !supported {
            return Ok(false);
        }
    }
    Ok(true)
}

fn background_delta_seconds(now_ms: f64, last_ms: &mut Option<f64>) -> f32 {
    if !now_ms.is_finite() {
        return 0.0;
    }
    let now_ms = last_ms.map_or(now_ms, |previous| now_ms.max(previous));
    let value = last_ms
        .map(|previous| ((now_ms - previous) / 1000.0) as f32)
        .unwrap_or(0.0);
    *last_ms = Some(now_ms);
    value
}

/// `0.png`, `1.png`, ... frame strip ending at the first missing file.
fn load_numbered_frames(dir: &std::path::Path) -> Vec<Texture> {
    let mut frames = Vec::new();
    let mut index = 0usize;
    while let Ok(texture) = texture::from_file(&dir.join(format!("{index}.png"))) {
        frames.push(texture);
        index += 1;
    }
    frames
}

/// Flat `key=value` ini with `;` comments (CharaConfig.txt dialect).
pub(crate) fn read_kv_ini(path: &std::path::Path) -> HashMap<String, String> {
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    let mut values = HashMap::new();
    for line in tja_core::decode(&bytes).lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(eq) = line.find('=') {
            values.insert(
                line[..eq].trim().to_string(),
                line[eq + 1..].trim().to_string(),
            );
        }
    }
    values
}

pub(crate) fn parse_f32_list(raw: Option<&str>, default: &[f32]) -> Vec<f32> {
    let values: Vec<f32> = raw
        .map(|raw| {
            raw.split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        default.to_vec()
    } else {
        values
    }
}

fn parse_usize_list(raw: Option<&str>, default: &[usize]) -> Vec<usize> {
    let values: Vec<usize> = raw
        .map(|raw| {
            raw.split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        default.to_vec()
    } else {
        values
    }
}

fn parse_f32_single(raw: Option<&str>, default: f32) -> f32 {
    parse_f32_list(raw, &[default])
        .first()
        .copied()
        .unwrap_or(default)
}

fn load_dancer_actor(dir: &std::path::Path, config: &SkinConfig) -> Option<DancerActor> {
    let root = dir.join("Graphics/5_Game/2_Dancer");
    let mut frames = Vec::new();
    for set in 1usize.. {
        let strip = load_numbered_frames(&root.join(set.to_string()));
        if strip.is_empty() {
            break;
        }
        frames.push(strip);
    }
    if frames.is_empty() {
        return None;
    }
    // v0.5.2.1 already uses 1280x720 coordinates. Honor the skin's own
    // centre positions and thresholds, rather than scaled SimpleStyle defaults.
    let get = |key: &str| config.get(key);
    let count = frames.len();
    let x = parse_f32_list(get("Game_Dancer_X"), &[640.0, 430.0, 856.0, 215.0, 1070.0]);
    let y = parse_f32_list(get("Game_Dancer_Y"), &[500.0; 5]);
    let gauge = parse_f32_list(get("Game_Dancer_Gauge"), &[0.0, 0.0, 0.0, 40.0, 80.0]);
    // jpn-nijiiro compatibility default: its 15-frame strip loops once every
    // 15 beats (TjaPocketCompatibility.ini Game_Dancer_Beat=15).
    let beat = parse_f32_single(get("Game_Dancer_Beat"), 15.0);
    Some(DancerActor {
        format: config.format(),
        states: vec![DANCER_HIDDEN; count],
        entrances: Vec::new(), exits: Vec::new(),
        in_motion: vec![0], out_motion: vec![0],
        in_interval: 0.0, out_interval: 0.0, transition: vec![0.0; count],
        x,
        y,
        motion: parse_usize_list(get("Game_Dancer_Motion"), &[0]),
        beat,
        gauge,
        frames,
        counter: 0.0,
        last_ms: None,
    })
}

/// Current OpenTaiko dancer sets define their own actor count and sequences.
fn load_dancer_actor_with_scene(dir: &std::path::Path, config: &SkinConfig, set: Option<&str>) -> Option<DancerActor> {
    let root = dir.join("Graphics/5_Game/2_Dancer").join(set.unwrap_or("0"));
    let path = root.join("DancerConfig.txt");
    if !path.is_file() { return load_dancer_actor(dir, config); }
    let bytes = std::fs::read(path).ok()?;
    let text = tja_core::decode(&bytes);
    let values: std::collections::HashMap<_, _> = text.trim_start_matches('\u{feff}').lines()
        .filter(|line| !line.trim_start().starts_with(';'))
        .filter_map(|line| line.split_once('='))
        .map(|(key,value)| (key.trim(), value.trim())).collect();
    let get = |key: &str| values.get(key).copied();
    let count = get("Game_Dancer_Count").and_then(|v|v.parse::<usize>().ok()).unwrap_or(5).min(128);
    let frames: Vec<_> = (1..=count).map(|n|load_numbered_frames(&root.join(n.to_string()))).collect();
    if frames.iter().all(Vec::is_empty) { return None; }
    Some(DancerActor {
        format: crate::config::SkinFormat::Current,
        frames,
        entrances: (1..=count).map(|n|load_numbered_frames(&root.join(format!("{n}_In")))).collect(),
        exits: (1..=count).map(|n|load_numbered_frames(&root.join(format!("{n}_Out")))).collect(),
        x: parse_f32_list(get("Game_Dancer_X"), &[640.,430.,856.,215.,1070.]),
        y: parse_f32_list(get("Game_Dancer_Y"), &[500.;5]),
        gauge: parse_f32_list(get("Game_Dancer_Gauge"), &[0.,0.,0.,40.,80.]),
        motion: parse_usize_list(get("Game_Dancer_Motion"), &[0]),
        in_motion: parse_usize_list(get("Game_Dancer_In_Motion"), &[0]),
        out_motion: parse_usize_list(get("Game_Dancer_Out_Motion"), &[0]),
        beat: parse_f32_single(get("Game_Dancer_Beat"), 1.),
        in_interval: parse_f32_single(get("Game_Dancer_In_Interval"), 0.),
        out_interval: parse_f32_single(get("Game_Dancer_Out_Interval"), 0.),
        states: vec![DANCER_HIDDEN; count], transition: vec![0.; count],
        counter: 0., last_ms: None,
    })
}

fn load_chara_actor(
    dir: &std::path::Path,
    skin_config: &SkinConfig,
) -> Option<CharaActor> {
    let format = skin_config.character_format(dir);
    let root = skin_config.character_directory(dir);
    let normal = load_numbered_frames(&root.join("Normal"));
    let gogo = load_numbered_frames(&root.join("GoGo"));
    let clear = load_numbered_frames(&root.join("Clear"));
    let config = skin_config.character_values(dir);
    let gogo_start = load_numbered_frames(&root.join("GoGoStart"));
    let gogo_start_max = load_numbered_frames(&root.join("GoGoStart_Max"));
    let gogo_start_clear = load_numbered_frames(&root.join("GoGoStart_Clear"));
    let get = |key: &str| config.get(key).map(String::as_str);
    let gogo_max = load_numbered_frames(&root.join("GoGo_Max"));
    let clear_max = load_numbered_frames(&root.join("Clear_Max"));
    let legacy = format == crate::config::SkinFormat::OpenTaiko05;
    let actions = [("Clearin", "ClearIn", "ClearIn"), ("Soulin", "SoulIn", "SoulIn"),
        ("Soulout", "SoulOut", "SoulOut"), ("Clearout", "ClearOut", "ClearOut"),
        ("10combo", "10Combo", "10Combo"), ("10combo_Max", "10Combo_Max", "10ComboMax"),
        ("MissIn", "MissIn", "MissIn"), ("MissDownIn", "MissDownIn", "MissDownIn"),
        ("Return", "Return", "Return")]
        .map(|(folder, key, beat_key)| {
        let frames = load_numbered_frames(&root.join(folder));
        let motion = parse_usize_list(get(&format!("Game_Chara_Motion_{key}")),
            &(0..frames.len()).collect::<Vec<_>>());
        let beat = parse_f32_single(get(&format!("Game_Chara_Beat_{beat_key}")), 1.5);
        CharacterAnimation { frames, motion, beat }
    });
    let miss_loops = ["Miss", "MissDown"].map(|key| {
        let frames = load_numbered_frames(&root.join(key));
        let motion = parse_usize_list(get(&format!("Game_Chara_Motion_{key}")),
            &(0..frames.len()).collect::<Vec<_>>());
        let beat = parse_f32_single(get(&format!("Game_Chara_Beat_{key}")), 1.0);
        CharacterAnimation { frames, motion, beat }
    });
    if [&normal, &gogo, &clear, &gogo_max, &clear_max,
        &gogo_start, &gogo_start_max, &gogo_start_clear].iter().all(|frames| frames.is_empty())
        && actions.iter().chain(miss_loops.iter()).all(|action| action.frames.is_empty()) {
        return None;
    }
    Some(CharaActor {
        format,
        motion_gogo_max: parse_usize_list(get("Game_Chara_Motion_GoGo_Max"),
            &(0..gogo_max.len()).collect::<Vec<_>>()),
        motion_clear_max: parse_usize_list(get("Game_Chara_Motion_ClearMax"),
            &(0..clear_max.len()).collect::<Vec<_>>()),
        beat_gogo_max: parse_f32_single(get("Game_Chara_Beat_GoGoMax"), 2.0),
        beat_clear_max: parse_f32_single(get("Game_Chara_Beat_ClearMax"), 1.5),
        gogo_max,
        clear_max,
        pos: (
            parse_f32_list(get("Game_Chara_X"), &[0.0, 0.0])
                .first()
                .copied()
                .unwrap_or(0.0),
            parse_f32_list(get("Game_Chara_Y"), &[0.0, 537.0])
                .first()
                .copied()
                .unwrap_or(0.0),
        ),
        resolution: {
            let resolution = parse_f32_list(get("Chara_Resolution"), &[1280.0, 720.0]);
            (
                resolution.first().copied().unwrap_or(1280.0),
                resolution.get(1).copied().unwrap_or(720.0),
            )
        },
        motion_normal: parse_usize_list(
            get("Game_Chara_Motion_Normal"),
            &(0..normal.len()).collect::<Vec<_>>(),
        ),
        motion_gogo: parse_usize_list(
            get("Game_Chara_Motion_GoGo"),
            &(0..gogo.len()).collect::<Vec<_>>(),
        ),
        motion_clear: parse_usize_list(
            get("Game_Chara_Motion_Clear"),
            &(0..clear.len()).collect::<Vec<_>>(),
        ),
        beat_normal: parse_f32_single(get("Game_Chara_Beat_Normal"), 1.0),
        beat_gogo: parse_f32_single(get("Game_Chara_Beat_GoGo"), 2.0),
        beat_clear: parse_f32_single(get("Game_Chara_Beat_Clear"), 2.0),
        normal,
        gogo,
        clear,
        counter: 0.0,
        legacy_counters: [0.0; 3],
        motion_gogo_start: parse_usize_list(
            get("Game_Chara_Motion_GoGoStart"),
            &(0..gogo_start.len()).collect::<Vec<_>>(),
        ),
        beat_gogo_start: parse_f32_single(get("Game_Chara_Beat_GoGoStart"), if legacy { 2.0 } else { 1.5 }),
        gogo_start,
        motion_gogo_start_max: parse_usize_list(
            get("Game_Chara_Motion_GoGoStart_Max"),
            &(0..gogo_start_max.len()).collect::<Vec<_>>(),
        ),
        motion_gogo_start_clear: parse_usize_list(
            get("Game_Chara_Motion_GoGoStart_Clear"),
            &(0..gogo_start_clear.len()).collect::<Vec<_>>(),
        ),
        beat_gogo_start_max: parse_f32_single(get("Game_Chara_Beat_GoGoStartMax")
            .or_else(|| get("Game_Chara_Beat_GoGoStart_Max")), if legacy { 2.0 } else { 1.5 }),
        beat_gogo_start_clear: parse_f32_single(get("Game_Chara_Beat_GoGoStartClear")
            .or_else(|| get("Game_Chara_Beat_GoGoStart_Clear")), if legacy { 2.0 } else { 1.5 }),
        gogo_start_max,
        gogo_start_clear,
        previous_gogo: false,
        gogo_intro: None,
        actions,
        miss_loops,
        action: None,
        previous_clear: false,
        previous_max: false,
        combo: 0,
        previous_combo: 0,
        misses: 0,
        previous_misses: 0,
        last_ms: None,
    })
}

/// `CActImplDancer` beat counter: `|BPM|/60 * dt / beat`. A non-positive beat
/// freezes the counter instead of infinities.
fn advance_beat_counter(counter: f32, bpm: f32, delta_seconds: f32, beat: f32) -> f32 {
    if beat <= 0.0 {
        return counter;
    }
    counter + (bpm.abs() / 60.0) * delta_seconds / beat
}

/// `CActImplDancer` frame pick: the counter wraps at 1 *before* the frame is
/// chosen, so `floor(counter * (len - 1))` never reaches the last entry.
fn dancer_loop_frame(counter: f32, motion_len: usize) -> usize {
    if motion_len < 2 {
        return 0;
    }
    ((counter.max(0.0) * (motion_len - 1) as f32) as usize).min(motion_len - 2)
}

/// `CActImplCharacter.getNowCharaFrameLooped`: `counter %= 1`, then
/// `floor(counter * len)` clamped — unlike the dancer this shows the last
/// motion entry before wrapping.
fn chara_looped_frame(counter: f32, motion_len: usize) -> usize {
    if motion_len == 0 {
        return 0;
    }
    let counter = if counter.is_finite() {
        counter.rem_euclid(1.0)
    } else {
        0.0
    };
    ((counter * motion_len as f32) as usize).min(motion_len - 1)
}

impl GameSkin {
    /// Load from a skin directory (SkinConfig.ini + includes + textures).
    pub fn load(dir: &std::path::Path) -> Result<GameSkin, String> {
        let scene=scene::SkinScene::load(dir,&[],0)?;
        Self::load_with_scene(dir,&scene)
    }

    pub fn load_with_scene(dir: &std::path::Path, scene:&scene::SkinScene) -> Result<GameSkin, String> {
        let config = SkinConfig::load(dir)?;
        let (cw, ch) = config.size2("Game_Notes_Size", (195, 195));
        let notes_animated = config.int2("Game_Notes_Anime", 1) != 0;
        let notes = texture::from_file(&dir.join("Graphics/5_Game/Notes.png"))
            .map_err(|e| e.to_string())?;
        let mine = texture::from_file(&dir.join("Graphics/5_Game/Mine.png")).ok();
        let swap = texture::from_file(&dir.join("Graphics/5_Game/Swap.png")).ok();
        let adlib = texture::from_file(&dir.join("Graphics/5_Game/Adlib.png")).ok();
        let kusu = texture::from_file(&dir.join("Graphics/5_Game/Kusu.png")).ok();
        let fuse_roll = texture::from_file(&dir.join("Graphics/5_Game/FuseRoll.png")).ok();
        let judge = texture::from_file(&dir.join("Graphics/5_Game/Judge.png")).ok();
        let lane =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_Main.png")).ok();
        let lane_gogo =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_GoGo.png")).ok();
        let lane_sub =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_Sub.png")).ok();
        let bar = texture::from_file(&dir.join("Graphics/5_Game/Bar.png")).ok();
        let senotes = texture::from_file(&dir.join("Graphics/5_Game/SENotes.png")).ok();
        let senotes_extension =
            texture::from_file(&dir.join("Graphics/5_Game/SENotes_Extension.png")).ok();
        let (senote_w, senote_h) = config.size2("Game_SENote_Size", (204, 45));
        let senote_offset = {
            let get = |key: &str| -> f32 {
                config
                    .get(key)
                    .and_then(|v| v.split(',').next())
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0.0)
            };
            (get("Game_SENotes_Offset_X"), get("Game_SENotes_Offset_Y"))
        };
        let notes_flash_cell = config.size2("Game_Effect_NotesFlash", (270, 270));
        let notes_flash_frames = config
            .get("Game_Effect_NotesFlash")
            .and_then(|value| value.split(',').nth(2))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(16)
            .max(1);
        let config_single = |key: &str, default: f32| -> f32 {
            config
                .get(key)
                .and_then(|v| v.split(',').next())
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default)
        };
        let config_point = |x_key: &str, y_key: &str, default: (f32, f32)| -> (f32, f32) {
            (
                config_single(x_key, default.0),
                config_single(y_key, default.1),
            )
        };
        let hit_blend = |key: &str| configured_blend_mode(config.get(key));
        let flying_notes_start = config_point(
            "Game_Effect_FlyingNotes_StartPoint_X",
            "Game_Effect_FlyingNotes_StartPoint_Y",
            (621.0, 390.0),
        );
        let config_pair = |key: &str, default: (f32, f32)| -> (f32, f32) {
            let values: Vec<f32> = config
                .get(key)
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            (
                values.first().copied().unwrap_or(default.0),
                values.get(1).copied().unwrap_or(default.1),
            )
        };
        let result_number_interval = config_pair("Result_Number_Interval", (33.0, 0.0));
        let result_number=texture::from_file(&dir.join("Graphics/6_Result/Number.png")).ok();
        let result_number_large_row=result_number.as_ref().is_some_and(|t|
            t.pixels[t.width*(t.height/2)..].iter().any(|pixel|pixel>>24!=0));
        let SkinFonts { main: title_font, boxed: genre_font } = SkinFonts::load(dir, &config);
        let background_script = |section: &str, legacy_source: &str| {
            let set=if section=="Up" {scene.up.as_deref()} else {scene.down.as_deref()};
            let authored=scene.asset(dir,&format!("5_Background/Normal/{section}"),set,"Script.lua");
            if authored.is_file() {return LuaScript::load(&authored).ok();}
            let legacy=dir.join("Graphics/5_Game/5_Background/0");
            let required: &[&str]=if section=="Up" {
                &["1P_Up_1st.png","1P_Up_2nd.png","1P_Up_3rd.png","Clear_Up_1st.png","Clear_Up_2nd.png","Clear_Up_3rd.png"]
            } else { &["Down.png","Down_Clear.png","Down_Scroll.png"] };
            (config.format()==crate::config::SkinFormat::OpenTaiko05 && config.resolution()==(1280.0,720.0)
                && required.iter().all(|name|legacy.join(name).is_file()))
                .then(||LuaScript::from_source(&legacy.join("Script.lua"),legacy_source).ok()).flatten()
        };
        let background_up_script=background_script("Up",include_str!("../../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/5_Background/Normal/Up/0/Script.lua"));
        let background_down_script=background_script("Down",include_str!("../../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/5_Background/Normal/Down/0/Script.lua"));
        // OpenTaiko 0.5 skins keep these textures together in 5_Background/0.
        let background_texture = |section: &str, name: &str| {
            texture::from_file(&game_background_texture_path(dir, section, name)).ok()
        };
        // An empty/null MOB set disables the optional actor.
        let mob_script = if scene.has_preset && scene.mob.is_none() {None} else {
            LuaScript::load(&scene.asset(dir,"3_Mob",scene.mob.as_deref(),"Script.lua")).ok()
        };
        // CActImplFooter loads `8_Footer/{n}.png`; OpenTaiko picks randomly,
        // this takes the first name deterministically ("0.png" in real skins).
        let footer = if scene.has_preset && scene.footer.is_none() { None } else if let Some(set)=scene.footer.as_deref() {
            texture::from_file(&dir.join("Graphics/5_Game/8_Footer").join(format!("{set}.png"))).ok()
        } else {
            let footer_dir = dir.join("Graphics/5_Game/8_Footer");
            let first_png = std::fs::read_dir(&footer_dir).ok().and_then(|entries| {
                let mut names: Vec<_> = entries
                    .flatten()
                    .filter(|entry| {
                        entry
                            .path()
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    })
                    .map(|entry| entry.file_name())
                    .collect();
                names.sort();
                names.first().map(|name| footer_dir.join(name))
            });
            first_png.and_then(|path| texture::from_file(&path).ok())
        };
        // CActImplDancer: legacy `2_Dancer/{1..}/{p}.png` strips with the
        // SkinConfig `Game_Dancer_*` keys. The OpenTaiko 0.6
        // `{set}/DancerConfig.txt` sets are absent from both bundled skins
        // (SimpleStyle's `2_Dancer/0` only holds an EMPTY marker), which
        // keeps the actor absent exactly like OpenTaiko's missing preset.
        let dancer = if scene.has_preset && scene.dancer.is_none() {None} else {load_dancer_actor_with_scene(dir, &config, scene.dancer.as_deref())};
        // Resolve the original legacy tree or current character set once,
        // shared with balloon, kusudama and result loaders.
        let chara = load_chara_actor(dir, &config);
        let lane_pos = (
            config_single("Game_Lane_X", 499.0),
            config_single("Game_Lane_Y", 287.0),
        );
        let lane_sub_pos = config_point(
            "Game_Lane_Sub_X",
            "Game_Lane_Sub_Y",
            (lane_pos.0, lane_pos.1 + 201.0),
        );
        let judge_move = {
            let raw = config.get("Game_Judge_Move");
            let parts: Vec<f32> = raw
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default();
            (
                parts.first().copied().unwrap_or(0.0),
                parts.get(1).copied().unwrap_or(20.0),
            )
        };
        let judge_pos = (
            config_single("Game_Judge_X", 554.0),
            config_single("Game_Judge_Y", 234.0),
        );
        let combo_pos = (
            config_single("Game_Taiko_Combo_X", 401.0),
            config_single("Game_Taiko_Combo_Y", 401.0),
        );
        let combo_padding = {
            let values: Vec<f32> = config
                .get("Game_Taiko_Combo_Padding")
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            (
                values.first().copied().unwrap_or(60.0),
                values.get(1).copied().unwrap_or(60.0),
                values.get(2).copied().unwrap_or(60.0),
            )
        };
        let combo_scale = {
            let values: Vec<f32> = config
                .get("Game_Taiko_Combo_Scale")
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            [
                values.first().copied().unwrap_or(1.0),
                values.get(1).copied().unwrap_or(1.0),
                values.get(2).copied().unwrap_or(0.9),
            ]
        };
        let combo_ex_pos = (
            config_single("Game_Taiko_Combo_Ex_X", combo_pos.0),
            config_single("Game_Taiko_Combo_Ex_Y", combo_pos.1),
        );
        let combo_ex4_pos = (
            config_single("Game_Taiko_Combo_Ex4_X", combo_ex_pos.0),
            config_single("Game_Taiko_Combo_Ex4_Y", combo_ex_pos.1),
        );
        let combo_text_pos = (
            config_single("Game_Taiko_Combo_Text_X", combo_pos.0),
            config_single("Game_Taiko_Combo_Text_Y", combo_pos.1),
        );
        if config_single("Game_Gauge_Rainbow_Timer", 50.0) <= 1.0 {
            return Err("Game_Gauge_Rainbow_Timer must be greater than 1".into());
        }
        let mut skin = GameSkin {
            runner: runner::Runner::load(dir,scene.runner.as_deref(),config.resolution().0),
            format: config.format(),
            notes,
            mine,
            swap,
            adlib,
            kusu,
            fuse_roll,
            judge,
            lane,
            lane_gogo,
            gogo_effects: gogo::GogoEffects::load(dir, &config),
            score_rank_popup: score_rank::ScoreRankPopup::load(dir,&config),
            lane_flashes: ["Red.png", "Blue.png", "Yellow.png"].map(|name|
                texture::from_file(&dir.join("Graphics/5_Game/12_Lane").join(name)).ok()),
            branch_bases: ["Normal","Expert","Master"].map(|name|
                texture::from_file(&dir.join(format!("Graphics/5_Game/12_Lane/Base_{name}.png"))).ok()),
            branch_texts: ["Normal","Expert","Master"].map(|name|
                texture::from_file(&dir.join(format!("Graphics/5_Game/12_Lane/Text_{name}.png"))).ok()),
            lane_sub,
            bar_branch: texture::from_file(&dir.join("Graphics/5_Game/Bar_Branch.png")).ok(),
            level_change: ["LevelUp", "LevelDown"].map(|name| texture::from_file(&dir.join(format!("Graphics/5_Game/6_Taiko/{name}.png"))).ok()),
            level_change_pos: (parse_f32_single(config.get("Game_Taiko_LevelChange_X"),311.), parse_f32_single(config.get("Game_Taiko_LevelChange_Y"),154.)),
            bar,
            senotes,
            senotes_extension,
            senote_cell: (senote_w, senote_h),
            senote_offset,
            chip_effect: texture::from_file(&dir.join("Graphics/5_Game/ChipEffect.png")).ok(),
            soul_explosion: texture::from_file(
                &dir.join("Graphics/5_Game/7_Gauge/1P_Explosion.png"),
            )
            .ok(),
            notes_flash_cell,
            hit_bomb: texture::from_file(&dir.join("Graphics/5_Game/10_Effects/Hit/Bomb.png")).ok(),
            hit_explosion: texture::from_file(
                &dir.join("Graphics/5_Game/10_Effects/Hit/Explosion.png"),
            )
            .ok(),
            hit_explosion_big: texture::from_file(
                &dir.join("Graphics/5_Game/10_Effects/Hit/Explosion_Big.png"),
            )
            .ok(),
            hit_faces: ["Great", "Great_Big", "Good", "Good_Big"]
                .into_iter()
                .flat_map(|kind| {
                    (0..15).map(move |tick| {
                        texture::from_file(
                            &dir.join(format!("Graphics/5_Game/10_Effects/Hit/{kind}/{tick}.png")),
                        )
                        .ok()
                    })
                })
                .collect(),
            hit_face_center: (
                config_single("Game_ScrollField_X", 523.0) + cw as f32 / 2.0,
                config_single("Game_ScrollField_Y", 287.0) + ch as f32 / 2.0,
            ),
            hit_explosion_pos: config_point(
                "Game_Effects_Hit_Explosion_X",
                "Game_Effects_Hit_Explosion_Y",
                (426.0, 189.0),
            ),
            hit_explosion_blend: hit_blend("Game_Effect_HitExplosion_AddBlend"),
            hit_explosion_big_blend: hit_blend("Game_Effect_HitExplosionBig_AddBlend"),
            notes_flash_frames,
            notes_flash_timer_ms: config_single("Game_Effect_NotesFlash_Timer", 20.0).max(1.0),
            flying_notes_start,
            flying_notes_endpoint: config_point(
                "Game_Effect_FlyingNotes_EndPoint_X",
                "Game_Effect_FlyingNotes_EndPoint_Y",
                (1833.0, 246.0),
            ),
            flying_notes_sine: config_single("Game_Effect_FlyingNotes_Sine", 330.0),
            flying_notes_timer_ms: config_single("Game_Effect_FlyingNotes_Timer", 4.0).max(1.0),
            lane_pos,
            lane_sub_pos,
            judge_move,
            judge_pos,
            notes_cell_w: cw,
            notes_cell_h: ch,
            judge_frame_blend: hit_blend("Game_JudgeFrame_AddBlend"),
            roll_color_mode: config.int2("Game_RollColorMode", 2),
            notes_animated,
            resolution: config.resolution(),
            combo: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo.png")).ok(),
            combo_big: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Big.png")).ok(),
            combo_midium: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Midium.png"))
                .ok(),
            combo_huge: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Huge.png"))
                .ok(),
            combo_cell: config.size2("Game_Taiko_Combo_Size", (60, 72)),
            combo_cell_ex: config.size2("Game_Taiko_Combo_Size_Ex", (40, 48)),
            combo_padding,
            combo_scale,
            combo_pos,
            combo_ex_pos,
            combo_ex4_pos,
            combo_text: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Text.png"))
                .ok(),
            combo_guides: [
                texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Guide0.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Guide1.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Guide2.png")).ok(),
            ],
            combo_effect: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Effect.png"))
                .ok(),
            combo_text_pos,
            taiko_background: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/1P_Background.png"),
            )
            .ok(),
            tower_taiko_background: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/Tower_Background.png"),
            )
            .ok(),
            dan_taiko_background: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/Dan_Background.png"),
            )
            .ok(),
            dan_certificate_background: texture::from_file(
                &dir.join("Graphics/5_Game/17_DanC/Background.png"),
            )
            .ok(),
            dan_certificate_screen: texture::from_file(
                &dir.join("Graphics/5_Game/17_DanC/Screen.png"),
            )
            .ok(),
            dan_certificate_exams: DanCertificateExams::load(dir, &config),
            taiko_base: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Base.png")).ok(),
            taiko_don: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Don.png")).ok(),
            taiko_ka: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Ka.png")).ok(),
            taiko_frame: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/1P_Frame.png")).ok(),
            tower_taiko_frame: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/Tower_Frame.png"),
            )
            .ok(),
            gauge_rainbow: load_numbered_frames(&dir.join("Graphics/5_Game/7_Gauge/Rainbow")),
            gauge_rainbow_timer: config_single("Game_Gauge_Rainbow_Timer", 50.0) as f64,
            gauge_line: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/1P_Line.png")).ok(),
            gauge_norma_base: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Norma_Base.png")).ok(),
            gauge_killzone: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Killzone.png")).ok(),
            gauge_type: tja_core::GaugeType::Normal, gauge_norma: 80., gauge_total: 0,
            gauge_base: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/1P_Base.png")).ok(),
            gauge: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/1P.png")).ok(),
            score: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Score.png")).ok(),
            judge_meter: texture::from_file(&dir.join("Graphics/5_Game/Judge_Meter.png")).ok(),
            result_number,
            result_number_large_row,
            judge_meter_pos: config_pair("Game_Judge_Meter", (0.0, 540.0)),
            judge_count_pos: [
                config_pair("Game_Judge_Meter_Perfect", (153.0, 741.0)),
                config_pair("Game_Judge_Meter_Good", (153.0, 798.0)),
                config_pair("Game_Judge_Meter_Miss", (153.0, 855.0)),
                config_pair("Game_Judge_Meter_Roll", (153.0, 951.0)),
            ],
            judge_rate_pos: [
                config_pair("Game_Judge_Meter_HitRate", (309.0, 654.0)),
                config_pair("Game_Judge_Meter_PerfectRate", (309.0, 741.0)),
                config_pair("Game_Judge_Meter_GoodRate", (309.0, 798.0)),
                config_pair("Game_Judge_Meter_MissRate", (309.0, 855.0)),
            ],
            result_number_interval,
            mod_icons: mod_icons::ModIcons::load(dir, &config),
            auto_icon: texture::from_file(&dir.join("Graphics/5_Game/21_ModIcons/Auto.png")).ok(),
            // OpenTaiko reads Game_Taiko_ModIcons_X/Y as per-player arrays
            // (CSkin.cs defaults 80,80 / 236,426).
            auto_icon_pos: config_point(
                "Game_Taiko_ModIcons_X",
                "Game_Taiko_ModIcons_Y",
                (120.0, 354.0),
            ),
            score_add: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Score_1P.png")).ok(),
            score_add_pos: config_point("Game_Score_Add_X", "Game_Score_Add_Y", (20.0, 186.0)),
            score_add_plus: config.int2("Game_Score_Add_Plus", 0) != 0,
            judge_overlap: config.int2("Game_Judge_Overlap", 1) != 0,
            course_symbols: [
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Easy.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Normal.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Hard.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Oni.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Edit.png")).ok(),
            ],
            course_symbol_pos: (
                config_single("Game_CourseSymbol_X", -6.0),
                config_single("Game_CourseSymbol_Y", 350.0),
            ),
            course_symbol_backs: [
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Easy_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Normal_Back.png"))
                    .ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Hard_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Oni_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Edit_Back.png")).ok(),
            ],
            course_symbol_back_pos: (
                config_single("Game_CourseSymbol_Back_X", 420.0),
                config_single("Game_CourseSymbol_Back_Y", -165.0),
            ),
            genre_template: texture::from_file(&dir.join("Graphics/5_Game/13_GENRE/Template.png"))
                .ok(),
            title_font,
            genre_font,
            music_name_pos: config_point("Game_MusicName_X", "Game_MusicName_Y", (1890.0, 36.0)),
            music_name_max_width: config_single("Game_MusicName_MaxWidth", 990.0),
            music_name_font_size: config_single("Game_MusicName_FontSize", 41.0),
            panel_text_colors: {
                let defaults = config.text_colors((0xFFFFFFFF, 0xFF000000));
                (config.get("Game_MusicName_ForeColor").and_then(tja_render::ini::parse_hex_color).unwrap_or(defaults.0),
                 config.get("Game_MusicName_BackColor").and_then(tja_render::ini::parse_hex_color).unwrap_or(defaults.1))
            },
            chara_bounds: config.get("Game_Chara_Bounds").map(|_|config.rect4("Game_Chara_Bounds",(0,0,0,0)))
                .filter(|r|r.2>0 && r.3>0),
            genre_pos: config_point("Game_Genre_X", "Game_Genre_Y", (1523.0, 105.0)),
            genre_text_offset: {
                let values: Vec<f32> = config
                    .get("Game_GenreText_Offset")
                    .map(|value| {
                        value
                            .split(',')
                            .filter_map(|part| part.trim().parse().ok())
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    values.first().copied().unwrap_or(218.0),
                    values.get(1).copied().unwrap_or(35.0),
                )
            },
            genre_text_font_size: config_single("Game_GenreText_FontSize", 18.0),
            clear: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Clear.png")).ok(),
            clear_text_pos: config_point(
                "Game_Gauge_ClearText_X",
                "Game_Gauge_ClearText_Y",
                (1557.0, 216.0),
            ),
            clear_text_rect: config.rect4("Game_Gauge_ClearText_Rect", (0, 66, 87, 36)),
            clear_text_clear_rect: config
                .rect4("Game_Gauge_ClearText_Clear_Rect", (87, 66, 87, 36)),
            soul: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Soul.png")).ok(),
            soul_pos: config_point("Gauge_Soul_X", "Gauge_Soul_Y", (1776.0, 188.0)),
            soul_fire: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Fire.png")).ok(),
            soul_fire_pos: config_point("Gauge_Soul_Fire_X", "Gauge_Soul_Fire_Y", (1668.0, 78.0)),
            nameplate: NameplateSkin::load(dir, &config),
            background_up_1st: background_texture("Up", "1P_Up_1st.png"),
            background_up_2nd: background_texture("Up", "1P_Up_2nd.png"),
            background_up_3rd: background_texture("Up", "1P_Up_3rd.png"),
            background_down: background_texture("Down", "Down.png"),
            background_down_scroll: background_texture("Down", "Down_Scroll.png"),
            taiko_background_pos: config_point(
                "Game_Taiko_Background_X",
                "Game_Taiko_Background_Y",
                (0.0, 276.0),
            ),
            taiko_pos: config_point("Game_Taiko_X", "Game_Taiko_Y", (308.0, 309.0)),
            taiko_frame_pos: config_point(
                "Game_Taiko_Frame_X",
                "Game_Taiko_Frame_Y",
                (494.0, 204.0),
            ),
            gauge_pos: config_point("Game_Gauge_X", "Game_Gauge_Y", (738.0, 216.0)),
            gauge_rect: config.rect4("Game_Gauge_Rect", (0, 0, 1050, 66)),
            score_pos: config_point("Game_Score_X", "Game_Score_Y", (38.0, 344.0)),
            score_cell: config.size2("Game_Score_Size", (39, 51)),
            score_padding: config_single("Game_Score_Padding", 32.0),
            background_up_script,
            background_down_script,
            mob_script,
            background_up_commands: Vec::new(),
            background_down_commands: Vec::new(),
            mob_commands: Vec::new(),
            background_up_script_textures: HashMap::new(),
            background_down_script_textures: HashMap::new(),
            mob_script_textures: HashMap::new(),
            background_up_sprite_slots: HashMap::new(),
            background_down_sprite_slots: HashMap::new(),
            mob_sprite_slots: HashMap::new(),
            kusudama_sprite_slots: HashMap::new(),
            background_sprite_assets: Vec::new(),
            static_background_sprite_slots: [None; 5],
            static_background_sprite_stream_enabled: false,
            training_background: None,
            training_background_ms: None,
            background_up_script_last_ms: None,
            background_down_script_last_ms: None,
            mob_script_last_ms: None,
            background_sprite_stream_disabled: false,
            mob_sprite_stream_disabled: false,
            footer,
            dancer,
            chara,
            puchi: puchi::PuchiChara::load(dir, &config),
            roll_skin: roll::RollSkin::load(dir, &config),
            kusudama: kusudama::KusudamaSkin::new(dir),
            tower_gameplay: TowerGameplaySkin::load(dir, &config),
            balloon_actor_active: false,
            balloon_actor: None,
            balloon_actor_offset: (0.0,0.0),
            gameplay_background_cache: None,
            gameplay_background_overlay_cache: None,
            gameplay_static_cache: None,
        };
        skin.prime_background_sprite_assets(dir);
        Ok(skin)
    }

    /// Training seeks and pauses its chart clock; visual actors keep their own
    /// continuous epoch. Ordinary gameplay retains the chart clock.
    fn animation_time_ms(&self, chart_ms: f64) -> f64 {
        self.training_background_ms.unwrap_or(chart_ms)
    }

    /// Training replaces the normal Lua scene before gameplay background assets are uploaded.
    pub fn activate_training(&mut self, root: &std::path::Path) {
        let config=SkinConfig::load(root).ok();
        let pair=|key:&str,default:(f32,f32)| {
            let mut parts=config.as_ref().and_then(|c|c.get(key)).unwrap_or("").split(',')
                .map(|v|v.trim().parse::<f32>().ok().filter(|v|v.is_finite()));
            (parts.next().flatten().unwrap_or(default.0),parts.next().flatten().unwrap_or(default.1))
        };
        self.training_background=Some(TrainingBackgroundLayout {
            width:self.resolution.0,up_y:pair("Background_Scroll_Y",(0.0,0.0)).0,
            down:pair("Game_Training_DownBG",(0.0,self.resolution.1/2.0)),
        });
        self.background_up_2nd=None;self.background_up_3rd=None;
        self.background_up_script=None;self.background_down_script=None;
        self.mob_script=None;self.mob_sprite_stream_disabled=true;self.footer=None;
        let mut paths=HashMap::new();
        self.static_background_sprite_slots=[None;5];
        let mut load=|filename:&str,index:usize| {
            let path=root.join("Graphics/5_Game/19_Training").join(filename);
            let texture=texture::from_file(&path).ok()?;
            self.static_background_sprite_slots[index]=register_background_sprite_path(&path,&texture,root,&mut self.background_sprite_assets,&mut paths);
            Some(texture)
        };
        self.background_up_1st=load("Background_Up.png",0);
        self.background_down=load("Down.png",3);
        // BigTaiko.png is a static Play/Pause guide, separate from the enabled
        // Android touch drum. Do not display duplicate transport instructions.
        self.background_down_scroll=None;
        self.static_background_sprite_stream_enabled=self.static_background_sprite_slots.iter().any(Option::is_some);
        self.background_sprite_stream_disabled=!self.static_background_sprite_stream_enabled;
        if let Ok(t)=texture::from_file(&root.join("Graphics/5_Game/6_Taiko/Tokkun_Frame.png")) { self.taiko_frame=Some(t); }
        if let Ok(t)=texture::from_file(&root.join("Graphics/5_Game/6_Taiko/1P_Background_Tokkun.png")) { self.taiko_background=Some(t); }
        self.gameplay_background_cache=None; self.gameplay_background_overlay_cache=None; self.gameplay_static_cache=None;
    }

    fn prime_background_sprite_assets(&mut self, skin_root: &std::path::Path) {
        let mut path_slots = HashMap::new();
        if self.background_up_script.is_none() && self.background_down_script.is_none() {
            let static_backgrounds = [
                (
                    "Up",
                    "1P_Up_1st.png",
                    self.background_up_1st.as_ref(),
                ),
                (
                    "Up",
                    "1P_Up_2nd.png",
                    self.background_up_2nd.as_ref(),
                ),
                (
                    "Up",
                    "1P_Up_3rd.png",
                    self.background_up_3rd.as_ref(),
                ),
                ("Down", "Down.png", self.background_down.as_ref()),
                (
                    "Down",
                    "Down_Scroll.png",
                    self.background_down_scroll.as_ref(),
                ),
            ];
            for (index, (section, filename, texture)) in
                static_backgrounds.into_iter().enumerate()
            {
                let Some(texture) = texture else { continue };
                let path = game_background_texture_path(skin_root, section, filename);
                self.static_background_sprite_slots[index] = register_background_sprite_path(
                    &path,
                    texture,
                    skin_root,
                    &mut self.background_sprite_assets,
                    &mut path_slots,
                );
            }
            self.static_background_sprite_stream_enabled =
                self.static_background_sprite_slots.iter().any(Option::is_some);
            if self.static_background_sprite_stream_enabled {
                self.background_sprite_stream_disabled = false;
                self.mob_sprite_stream_disabled = true;
                return;
            }
        }
        let up_ok = if let Some(runtime_script) = &self.background_up_script {
            runtime_script.reload().is_ok_and(|mut probe| {
                prime_lua_background_assets(
                    &mut probe,
                    &mut self.background_up_commands,
                    &mut self.background_up_script_textures,
                    &mut self.background_up_sprite_slots,
                    skin_root,
                    &mut self.background_sprite_assets,
                    &mut path_slots,
                )
                .unwrap_or(false)
            })
        } else {
            false
        };
        let down_ok = up_ok
            && if let Some(runtime_script) = &self.background_down_script {
                runtime_script.reload().is_ok_and(|mut probe| {
                    prime_lua_background_assets(
                        &mut probe,
                        &mut self.background_down_commands,
                        &mut self.background_down_script_textures,
                        &mut self.background_down_sprite_slots,
                        skin_root,
                        &mut self.background_sprite_assets,
                        &mut path_slots,
                    )
                    .unwrap_or(false)
                })
            } else {
                false
            };
        if !down_ok || self.background_sprite_assets.is_empty() {
            self.background_sprite_stream_disabled = true;
            self.background_sprite_assets.clear();
            self.static_background_sprite_slots = [None; 5];
            self.static_background_sprite_stream_enabled = false;
            self.background_up_sprite_slots.clear();
            self.background_down_sprite_slots.clear();
            self.mob_sprite_stream_disabled = true;
            return;
        }
        // The mob rides the same uploaded texture set as the background
        // scripts, but a mob-specific failure must not disable the background
        // sprite stream (and vice versa).
        self.mob_sprite_stream_disabled = !if let Some(runtime_script) = &self.mob_script {
            runtime_script.reload().is_ok_and(|mut probe| {
                prime_lua_background_assets(
                    &mut probe,
                    &mut self.mob_commands,
                    &mut self.mob_script_textures,
                    &mut self.mob_sprite_slots,
                    skin_root,
                    &mut self.background_sprite_assets,
                    &mut path_slots,
                )
                .unwrap_or(false)
            })
        } else {
            false
        };
        if self.mob_sprite_stream_disabled {
            self.mob_sprite_slots.clear();
        }
    }

    pub fn prepare_kusudama_sprite_assets(&mut self, skin_root: &std::path::Path) {
        if !self.kusudama_sprite_slots.is_empty() { return; }
        let Some(effect) = self.kusudama.as_mut() else { return; };
        let Ok(assets) = effect.gpu_assets() else { return; };
        let Ok(root) = std::fs::canonicalize(skin_root) else { return; };
        if self.background_sprite_assets.len() + assets.len() > MAX_BACKGROUND_SPRITE_TEXTURES
            || assets.iter().any(|(_, path)| !path.starts_with(&root)) {
            return;
        }
        for (filename, path) in assets {
            let relative = path.strip_prefix(&root).unwrap();
            let slot = self.background_sprite_assets.len() as u16;
            self.background_sprite_assets.push(BackgroundSpriteAsset {
                relative_path: relative.to_string_lossy().replace('\\', "/"),
                source_path: path,
                texture: None,
            });
            self.kusudama_sprite_slots.insert(filename, slot);
        }
    }

    pub fn background_sprite_asset_paths(&self) -> impl Iterator<Item = &str> {
        self.background_sprite_assets
            .iter()
            .map(|asset| asset.relative_path.as_str())
    }

    /// Emit the OpenTaiko gameplay background scripts as indexed GPU sprites.
    /// If a command needs a CPU-only operation, leave this session on the
    /// established pixel renderer rather than silently omitting that layer.
    #[allow(clippy::too_many_arguments)]
    pub fn write_gameplay_background_sprites(
        &mut self,
        scale: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.write_gameplay_background_sprites_impl(
            scale, now_ms, gauge, is_clear, bpm, true, &mut emit,
        )
    }

    /// Android composites Dancer, Footer, Character and Mob in its transparent
    /// actor bitmap above these GPU backdrops.
    pub fn write_gameplay_backdrop_sprites(
        &mut self,
        scale: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.write_gameplay_background_sprites_impl(
            scale, now_ms, gauge, is_clear, bpm, false, &mut emit,
        )
    }

    /// Copy the immutable part of the default gameplay background layout for
    /// producers that must not share this mutable skin renderer's lock.
    pub fn static_gameplay_background_sprite_writer(
        &self,
    ) -> Option<StaticGameplayBackgroundSpriteWriter> {
        self.static_background_sprite_stream_enabled
            .then_some(StaticGameplayBackgroundSpriteWriter {
                resolution_y: self.resolution.1,
                training: self.training_background,
                layers: self.static_gameplay_background_layers(),
            })
    }

    fn static_gameplay_background_layers(
        &self,
    ) -> [Option<StaticGameplayBackgroundLayer>; 5] {
        [
            self.background_up_1st.as_ref().map(|texture| StaticGameplayBackgroundLayer {
                texture_slot: self.static_background_sprite_slots[0],
                width: texture.width,
                height: texture.height,
            }),
            self.background_up_2nd.as_ref().map(|texture| StaticGameplayBackgroundLayer {
                texture_slot: self.static_background_sprite_slots[1],
                width: texture.width,
                height: texture.height,
            }),
            self.background_up_3rd.as_ref().map(|texture| StaticGameplayBackgroundLayer {
                texture_slot: self.static_background_sprite_slots[2],
                width: texture.width,
                height: texture.height,
            }),
            self.background_down.as_ref().map(|texture| StaticGameplayBackgroundLayer {
                texture_slot: self.static_background_sprite_slots[3],
                width: texture.width,
                height: texture.height,
            }),
            self.background_down_scroll.as_ref().map(|texture| StaticGameplayBackgroundLayer {
                texture_slot: self.static_background_sprite_slots[4],
                width: texture.width,
                height: texture.height,
            }),
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn write_gameplay_background_sprites_impl(
        &mut self,
        scale: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        include_mob: bool,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let now_ms=self.animation_time_ms(now_ms);
        if self.static_background_sprite_stream_enabled {
            let mut emitted = 0;
            let complete = self.visit_static_game_background_sprites(
                scale,
                now_ms,
                &mut |texture, dynamic_texture_index, x, y| {
                    let Some(dynamic_texture_index) = dynamic_texture_index else {
                        return false;
                    };
                    emitted += 1;
                    emit(GameplaySpriteDraw {
                        texture: GameplaySpriteTexture::LuaBackground,
                        dynamic_texture_index: Some(dynamic_texture_index),
                        source: (0, 0, texture.width, texture.height),
                        destination: (
                            x,
                            y,
                            texture.width as f32 * scale,
                            texture.height as f32 * scale,
                        ),
                        opacity: 1.0,
                        tint: 0xFFFF_FFFF,
                        anchor_time_ms: now_ms as f32,
                        velocity: (0.0, 0.0),
                        rotation_degrees: 0.0,
                        flip_x: false,
                        blend_mode: BlendMode::Normal,
                    })
                },
            );
            return complete && emitted > 0;
        }
        if self.background_sprite_stream_disabled {
            return false;
        }

        let clears = [is_clear];
        let gauges = [gauge];
        let bpms = [bpm];
        let up_delta = background_delta_seconds(now_ms, &mut self.background_up_script_last_ms);
        let down_delta = background_delta_seconds(now_ms, &mut self.background_down_script_last_ms);
        let mut emitted = 0;

        let up_ok = if let Some(script) = self.background_up_script.as_mut() {
            write_lua_background_sprites(
                script,
                &mut self.background_up_commands,
                &mut self.background_up_script_textures,
                scale,
                &clears,
                &gauges,
                &bpms,
                &self.background_up_sprite_slots,
                up_delta,
                now_ms,
                &mut emitted,
                &mut emit,
            )
            .unwrap_or(false)
        } else {
            false
        };
        let down_ok = if up_ok {
            if let Some(script) = self.background_down_script.as_mut() {
                write_lua_background_sprites(
                    script,
                    &mut self.background_down_commands,
                    &mut self.background_down_script_textures,
                    scale,
                    &clears,
                    &gauges,
                    &bpms,
                    &self.background_down_sprite_slots,
                    down_delta,
                    now_ms,
                        &mut emitted,
                    &mut emit,
                )
                .unwrap_or(false)
            } else {
                false
            }
        } else {
            false
        };

        if !down_ok || emitted == 0 {
            eprintln!(
                "tja-skin: background Script.lua command set is not hardware-renderable; keeping the CPU background renderer"
            );
            self.background_sprite_stream_disabled = true;
            return false;
        }

        // CActImplMob draws above the background scripts and below the lane,
        // so its sprites join the same background sprite stream after them. A
        // mob the GPU path cannot represent keeps rendering in the CPU
        // background bitmap instead of disabling the whole stream.
        if include_mob && !self.mob_sprite_stream_disabled {
            let mob_delta = background_delta_seconds(now_ms, &mut self.mob_script_last_ms);
            let mob_ok = if let Some(script) = self.mob_script.as_mut() {
                write_lua_background_sprites(
                    script,
                    &mut self.mob_commands,
                    &mut self.mob_script_textures,
                    scale,
                    &clears,
                    &gauges,
                    &bpms,
                    &self.mob_sprite_slots,
                    mob_delta,
                    now_ms,
                        &mut emitted,
                    &mut emit,
                )
                .unwrap_or(false)
            } else {
                true
            };
            if !mob_ok {
                eprintln!(
                    "tja-skin: mob Script.lua command set is not hardware-renderable; keeping the CPU mob renderer"
                );
                self.mob_sprite_stream_disabled = true;
            }
        }
        true
    }

    /// Draw the gameplay labels in the legacy combined order.
    ///
    /// The stage painter uses the two specialized methods below so the gauge
    /// status remains in the gauge layer while the title/genre panel is drawn
    /// at OpenTaiko's late panel-string layer.
    pub fn draw_game_labels(
        &mut self,
        frame: &mut Frame,
        title: &str,
        genre: &str,
        gauge: f32,
        gs: f32,
    ) {
        self.draw_game_panel_labels(frame, title, genre, gs);
        self.draw_game_gauge_labels(frame, gauge, gs);
    }

    /// Draw title and genre at OpenTaiko's late `actPanel` layer.
    pub fn draw_game_panel_labels(&mut self, frame: &mut Frame, title: &str, genre: &str, gs: f32) {
        if let Some(font) = self.title_font.as_mut() {
            fonts::draw_panel_text(font, frame, title, self.music_name_pos,
                (1.0, 0.0), self.music_name_font_size, self.music_name_max_width,
                self.panel_text_colors, 1.0, gs);
        }
        if let Some(font) = self.genre_font.as_mut() {
            if let Some(template) = self.genre_template.as_ref().filter(|_| !genre.trim().is_empty()) {
                let (gx, gy) = self.genre_pos;
                template.blit_tinted(
                    frame,
                    0,
                    0,
                    template.width,
                    template.height,
                    gx * gs,
                    gy * gs,
                    template.width as f32 * gs,
                    template.height as f32 * gs,
                    genre_panel_color(genre),
                );
                fonts::draw_panel_text(font, frame, genre,
                    (gx + self.genre_text_offset.0, gy + self.genre_text_offset.1),
                    (0.5, 0.5), self.genre_text_font_size, 1000.0,
                    (0xFFFFFFFF, 0xFF000000), 1.0, gs);
            }
        }
    }

    /// Draw clear state and soul marker in the gauge layer.
    pub fn draw_game_gauge_labels(&self, frame: &mut Frame, gauge: f32, gs: f32) {
        let commands = self.gauge_taiko_sprite_commands(gauge, [0; 4], gs);
        for command in commands[2..4].iter().flatten().copied() {
            self.draw_gameplay_sprite(frame, command);
        }
    }

    /// Draw the default P1 SimpleStyle nameplate. OpenTaiko's Lua module
    /// composes independent base/title/dan/player sprites and centers each
    /// text item at the configured offsets; keep that same layering here.
    pub fn draw_nameplate(&mut self, frame: &mut Frame, gs: f32) {
        let (x, y) = self.nameplate.position();
        self.draw_nameplate_at(frame, gs, x, y);
    }

    /// Draw the same nameplate at a scene-specific OpenTaiko coordinate.
    pub fn draw_nameplate_at(&mut self, frame: &mut Frame, gs: f32, x: f32, y: f32) {
        self.nameplate
            .draw(frame, gs, x, y, self.title_font.as_mut());
    }

    /// Draw the SimpleStyle Normal background layers from its bundled
    /// OpenTaiko Script.lua. The animation is tied to the audio clock so a
    /// 30/60/120Hz display cannot change its position or timing.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_game_background(
        &mut self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
    ) {
        self.draw_game_background_for_course(
            frame, fallback, gs, now_ms, gauge, is_clear, bpm, is_gogo, -1,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_game_background_for_course(
        &mut self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
        course_index: i32,
    ) {
        let mut cache = self.gameplay_background_cache.take().unwrap_or_else(|| {
            Self::new_background_cache(gauge, is_clear, is_gogo, bpm, course_index)
        });
        self.draw_game_background_cached(
            &mut cache,
            frame,
            fallback,
            gs,
            now_ms,
            gauge,
            is_clear,
            is_gogo,
            bpm,
            course_index,
        );
        self.gameplay_background_cache = Some(cache);
    }

    /// Draw the same background into a logical viewport without sharing the
    /// full-frame cache. The Android shell uses this for the lower 540 logical
    /// pixels, which are not covered by the lane/HUD overlay.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_game_background_overlay(
        &mut self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
    ) {
        let mut cache = self
            .gameplay_background_overlay_cache
            .take()
            .unwrap_or_else(|| Self::new_background_cache(gauge, is_clear, is_gogo, bpm, -1));
        self.draw_game_background_cached(
            &mut cache, frame, fallback, gs, now_ms, gauge, is_clear, is_gogo, bpm, -1,
        );
        self.gameplay_background_overlay_cache = Some(cache);
    }

    fn new_background_cache(
        gauge: f32,
        is_clear: bool,
        is_gogo: bool,
        bpm: f32,
        course_index: i32,
    ) -> GameplayBackgroundCache {
        GameplayBackgroundCache {
            pixels: Vec::new(),
            width: 0,
            height: 0,
            last_ms: None,
            gauge,
            is_clear,
            is_gogo,
            bpm,
            course_index,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_game_background_cached(
        &mut self,
        cache: &mut GameplayBackgroundCache,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        is_gogo: bool,
        bpm: f32,
        course_index: i32,
    ) {
        let now_ms=self.animation_time_ms(now_ms);
        let dimensions_changed = cache.width != frame.width || cache.height != frame.height;
        let clock_due = cache
            .last_ms
            .map(|last| now_ms < last || now_ms - last >= 16.0)
            .unwrap_or(true);
        let context_changed = cache.is_clear != is_clear
            || cache.is_gogo != is_gogo
            || (cache.gauge - gauge).abs() > 0.01
            || (cache.bpm - bpm).abs() > 0.01
            || cache.course_index != course_index;
        if dimensions_changed {
            cache.width = frame.width;
            cache.height = frame.height;
            cache.pixels.resize(frame.width * frame.height, 0);
            cache.last_ms = None;
        }

        if dimensions_changed || clock_due || context_changed {
            let mut cached_frame = Frame::new_viewport(
                &mut cache.pixels,
                cache.width,
                cache.height,
                frame.origin_x,
                frame.origin_y,
            );
            // Script backgrounds move between frames. Reusing the previous
            // raster without clearing leaves trails where tiled sprites were.
            cached_frame.fill(0);
            if !self.draw_script_background(&mut cached_frame, gs, now_ms, gauge, is_clear, bpm) {
                self.draw_static_game_background(&mut cached_frame, fallback, gs, now_ms);
            }
            self.draw_gameplay_background_actors(
                &mut cached_frame,
                gs,
                now_ms,
                gauge,
                is_clear,
                bpm,
                is_gogo,
            );
            if course_index == 5 {
                self.draw_dan_certificate_background(&mut cached_frame, gs);
            }
            cache.last_ms = Some(now_ms);
            cache.gauge = gauge;
            cache.is_clear = is_clear;
            cache.is_gogo = is_gogo;
            cache.bpm = bpm;
            cache.course_index = course_index;
        }

        frame.pixels.copy_from_slice(&cache.pixels);
    }

    /// CStage gameplay order: Dancer -> Footer -> Character -> Mob -> Lane.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_background_actors(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        _is_gogo: bool,
    ) {
        self.roll_skin
            .draw_particles(frame, now_ms, self.resolution, gs);
        self.draw_game_dancer(frame, gs, now_ms, gauge, bpm);
        if let Some(footer) = &self.footer {
            footer.blit(
                frame,
                0,
                0,
                footer.width,
                footer.height,
                0.0,
                (self.resolution.1 - footer.height as f32) * gs,
                footer.width as f32 * gs,
                footer.height as f32 * gs,
            );
        }
        self.draw_script_mob(frame, gs, now_ms, gauge, is_clear, bpm);
    }

    /// One character image, committed above the lane and below foreground HUD.
    /// Both poses use this pass so asynchronous producers cannot race the swap.
    pub fn draw_gameplay_characters(&mut self, frame:&mut Frame,gs:f32,now_ms:f64,
        gauge:f32,is_clear:bool,bpm:f32,is_gogo:bool) {
        self.draw_game_chara_with_max(frame,gs,now_ms,bpm,is_clear,is_gogo,gauge>=100.0);
        if let Some(actor) = self.balloon_actor.filter(|_|self.balloon_actor_active) {
            self.draw_balloon_actor(frame,actor,gs);
        }
    }

    /// Draw and retain the gameplay layers whose pixels do not change at the
    /// display cadence. The retained image is rebuilt from the audio clock at
    /// most 60Hz, then copied for each presentation frame before dynamic
    /// notes/judgement layers are drawn.
    ///
    /// The Android shell uses [`draw_gameplay_static_foreground`] for the
    /// transparent retained surface and draws the Script.lua background in a
    /// separate full-screen layer. Keeping this method as the combined path
    /// preserves the desktop/test renderer and its single-frame golden output.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_static(
        &mut self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        fallback: u32,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        is_gogo: bool,
        title: &str,
        genre: &str,
        course_index: i32,
        auto_play: bool,
    ) {
        let mut cache = self
            .gameplay_static_cache
            .take()
            .unwrap_or(GameplayStaticCache {
                pixels: Vec::new(),
                width: 0,
                height: 0,
                last_ms: None,
            });
        let dimensions_changed = cache.width != frame.width || cache.height != frame.height;
        if dimensions_changed {
            cache.width = frame.width;
            cache.height = frame.height;
            cache.pixels.resize(frame.width * frame.height, 0);
            cache.last_ms = None;
        }
        // The moving background and all gameplay HUD/notes are now separate
        // layers. Once this retained scene exists, rebuilding it at 15Hz only
        // burns CPU and starves the display scheduler without changing a
        // visible pixel.
        if dimensions_changed || cache.last_ms.is_none() {
            let mut cached = Frame::new(&mut cache.pixels, cache.width, cache.height);
            if self.training_background.is_some() {
                cached.fill(0);
            } else if course_index == 6 {
                cached.fill(fallback);
            } else {
                self.draw_game_background_for_course(
                    &mut cached,
                    fallback,
                    gs,
                    now_ms,
                    gauge,
                    is_clear,
                    bpm,
                    is_gogo,
                    course_index,
                );
            }
            self.draw_gameplay_static_foreground(
                &mut cached,
                layout,
                gs,
                title,
                genre,
                course_index,
                auto_play,
            );
            cache.last_ms = Some(now_ms);
        }
        if self.training_background.is_some() {
            self.draw_game_background_for_course(frame,fallback,gs,now_ms,gauge,is_clear,bpm,is_gogo,course_index);
            for (dst,&src) in frame.pixels.iter_mut().zip(&cache.pixels) {
                match src>>24 {
                    0=>{},255=>*dst=src,
                    alpha=>*dst=tja_render::blend_colors(*dst,(src>>16)&255,(src>>8)&255,src&255,alpha as f32/255.0),
                }
            }
        } else {frame.pixels.copy_from_slice(&cache.pixels);}
        self.gameplay_static_cache = Some(cache);
    }

    /// Draw the Tower world and its floor/life HUD below the lane layer.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_tower_gameplay(
        &self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        floor: i64,
        total_floors: i64,
        floor_progress: f32,
        tower_type: Option<&str>,
        lives: i64,
        max_lives: i64,
        miss_elapsed_ms: Option<f32>,
    ) {
        self.tower_gameplay.draw(
            frame,
            gs,
            now_ms,
            floor,
            total_floors,
            floor_progress,
            tower_type,
            lives,
            max_lives,
            miss_elapsed_ms,
            self.combo.as_ref(),
        );
    }

    pub fn draw_dan_certificate_background(&self, frame: &mut Frame, gs: f32) {
        if let Some(background) = &self.dan_certificate_background {
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                0.0,
                0.0,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
        }
    }

    /// Draw the current segment's live OpenTaiko Dan exam rows above gameplay.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_dan_certificate_exams(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        exams: &[tja_core::DanExamResult],
        song_index: usize,
        segment_count: usize,
        segment_elapsed_ms: f64,
        first_segment: bool,
    ) {
        self.dan_certificate_exams.draw(
            frame,
            gs,
            self.resolution,
            exams,
            song_index,
            segment_count,
            self.title_font.as_mut(),
        );
        self.draw_dan_certificate_screen_transition(frame, gs, segment_elapsed_ms, first_segment);
    }

    fn draw_dan_certificate_screen_transition(
        &self,
        frame: &mut Frame,
        gs: f32,
        elapsed_ms: f64,
        first_segment: bool,
    ) {
        let Some(screen) = &self.dan_certificate_screen else {
            return;
        };
        let left = self.lane_pos.0 as f64;
        let right = self.resolution.0 as f64;
        let center = left + (right - left) / 2.0;
        let half_width = screen.width / 2;
        let draw_halves = |frame: &mut Frame, left_point: f64, right_point: f64| {
            screen.blit(
                frame,
                0,
                0,
                half_width,
                screen.height,
                (left_point.ceil() as f32 - half_width as f32) * gs,
                self.lane_pos.1 * gs,
                half_width as f32 * gs,
                screen.height as f32 * gs,
            );
            screen.blit(
                frame,
                half_width,
                0,
                screen.width - half_width,
                screen.height,
                right_point.floor() as f32 * gs,
                self.lane_pos.1 * gs,
                (screen.width - half_width) as f32 * gs,
                screen.height as f32 * gs,
            );
        };
        let draw_full = |frame: &mut Frame| {
            screen.blit(
                frame,
                0,
                0,
                screen.width,
                screen.height,
                self.lane_pos.0 * gs,
                self.lane_pos.1 * gs,
                screen.width as f32 * gs,
                screen.height as f32 * gs,
            );
        };
        if first_segment {
            if elapsed_ms < 2299.0 {
                draw_full(frame);
            } else if elapsed_ms < 2569.0 {
                let angle = ((elapsed_ms - 2299.0) / 3.0).clamp(0.0, 90.0).to_radians();
                let amount = angle.sin() * (right - left) / 2.0;
                draw_halves(frame, center - amount, center + amount);
            }
        } else if elapsed_ms < 1000.0 {
            let smooth_factor: f64 = 1.0 - 1.0 / 180.0;
            let linear_offset = 850.0;
            let mut ratio = 1.0 - smooth_factor.powf(elapsed_ms.min(linear_offset));
            if elapsed_ms > linear_offset {
                ratio += (1.0 - ratio) * (elapsed_ms - linear_offset) / 150.0;
            }
            draw_halves(
                frame,
                ratio * center + (1.0 - ratio) * left,
                ratio * center + (1.0 - ratio) * right,
            );
        } else if elapsed_ms < 3299.0 {
            draw_full(frame);
        } else if elapsed_ms < 3569.0 {
            let angle = ((elapsed_ms - 3299.0) / 3.0).clamp(0.0, 90.0).to_radians();
            let amount = angle.sin() * (right - left) / 2.0;
            draw_halves(frame, center - amount, center + amount);
        }
    }

    /// Draw the retained gameplay foreground without the animated background.
    ///
    /// Android composites this transparent layer above the independently
    /// refreshed Script.lua background. The lane itself remains in the live
    /// overlay because GOGO state, notes and hit effects change with the
    /// audio clock.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_static_foreground(
        &mut self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        gs: f32,
        _title: &str,
        _genre: &str,
        course_index: i32,
        _auto_play: bool,
    ) {
        // OpenTaiko calls DrawBackSymbol from CActImplLaneTaiko before
        // painting the lane background. Keep the large difficulty mark in
        // this retained foreground so it stays above the animated backdrop.
        if course_index < 5 {
            self.draw_course_symbol_back(frame, course_index, gs);
        }

        let fallback_lane_height = layout.note_radius * 2.0 + 24.0;
        let lane_x = self.lane_pos.0 * gs;
        let lane_top = self.lane_pos.1 * gs;
        let lane_texture = self.lane.as_ref().or(self.lane_gogo.as_ref());
        let (lane_left, lane_top, lane_width, lane_height) = match lane_texture {
            Some(lane) => (
                lane_x,
                lane_top,
                lane.width as f32 * gs,
                lane.height as f32 * gs,
            ),
            None => (
                0.0,
                layout.lane_y - fallback_lane_height / 2.0,
                layout.resolution_x,
                fallback_lane_height,
            ),
        };
        match self.lane.as_ref().or(self.lane_gogo.as_ref()) {
            Some(lane) => lane.blit(
                frame,
                0,
                0,
                lane.width,
                lane.height,
                lane_left,
                lane_top,
                lane_width,
                lane_height,
            ),
            None => frame.fill_rect(
                lane_left,
                lane_top,
                lane_width,
                lane_height,
                layout.lane_color,
            ),
        }
        if let Some(sub) = &self.lane_sub {
            sub.blit(
                frame,
                0,
                0,
                sub.width,
                sub.height,
                self.lane_sub_pos.0 * gs,
                self.lane_sub_pos.1 * gs,
                sub.width as f32 * gs,
                sub.height as f32 * gs,
            );
        }
        // The frame follows the live lane underlay so
        // flashes/GOGO cannot tint its border. They precede notes in both paths.

        // The judge frame follows the live note origin (#JPOSSCROLL), so it
        // belongs to the dynamic lane/sprite layer, not this retained bitmap.
    }

    /// CStage draws Mtaiko after scrolling chips and before combo/score.
    pub fn draw_gameplay_taiko_foreground(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        course_index: i32,
        auto_play: bool,
    ) {
        let background = match course_index {
            5 => self
                .dan_taiko_background
                .as_ref()
                .or(self.taiko_background.as_ref()),
            6 => self
                .tower_taiko_background
                .as_ref()
                .or(self.taiko_background.as_ref()),
            _ => self.taiko_background.as_ref(),
        };
        if let Some(background) = background {
            let (x, y) = self.taiko_background_pos;
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                x * gs,
                y * gs,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
        }
        self.draw_taiko(frame, false, false, gs);
        self.draw_gameplay_taiko_labels(frame, gs, course_index, auto_play);
    }

    pub fn configure_course(&mut self, course: &tja_core::TjaCourse) {
        self.gauge_type=course.gauge_type;
        self.gauge_norma=tja_core::engine::clear_gauge_threshold(course.course.index,course.level) as f32;
        self.gauge_total=course.total_notes();
    }

    pub fn configure_play_options(&mut self, options: &play_options::PlayOptions) { self.mod_icons.configure(options); }

    pub fn draw_gameplay_taiko_labels(&mut self, frame: &mut Frame, gs: f32, course_index: i32, auto_play: bool) {
        if course_index < 5 {
            self.draw_course_symbol(frame, course_index, gs);
        }
        self.draw_nameplate(frame, gs);
        self.mod_icons.draw(frame, self.auto_icon_pos, gs, auto_play);
    }

    /// Draw the gameplay pixels that follow the audio clock. The Android
    /// shell composites this compact layer over the retained full-resolution
    /// scene, keeping score, gauge, hit feedback, and notes independent from
    /// the expensive background upload.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_dynamic(
        &self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        scene: &tja_render::SceneState,
        gs: f32,
        judge_anim: Option<(usize, f32)>,
    ) {
        let mut unused_timings = [0u64; 4];
        self.draw_gameplay_dynamic_with_timing(
            frame,
            layout,
            scene,
            gs,
            judge_anim,
            false,
            false,
            false,
            &mut unused_timings,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_dynamic_with_timing(
        &self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        scene: &tja_render::SceneState,
        gs: f32,
        _judge_anim: Option<(usize, f32)>,
        skip_hardware_sprites: bool,
        skip_fireworks: bool,
        skip_taiko_flash: bool,
        timings_ns: &mut [u64; 4],
    ) {
        let stage_start = Instant::now();
        if !skip_hardware_sprites
            && !skip_taiko_flash
            && !self.draw_taiko_flash(frame, scene.taiko_pad_brightness, gs)
        {
            let flash = scene.don_flash || scene.kat_flash;
            let flash_grow = if flash { 14.0 } else { 0.0 };
            frame.fill_circle(
                layout.drum_cx,
                layout.drum_cy,
                layout.drum_radius + flash_grow / 2.0,
                layout.drum_rim_color,
            );
            let face_color = if flash {
                tja_render::blend_colors(layout.drum_face_color, 0xFF, 0xD0, 0x60, 0.45)
            } else {
                layout.drum_face_color
            };
            frame.fill_circle(
                layout.drum_cx,
                layout.drum_cy,
                layout.drum_radius - 14.0 + flash_grow,
                face_color,
            );
        }
        timings_ns[0] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let stage_start = Instant::now();
        if !skip_hardware_sprites {
            let combo_guide = scene.combo_guide_index();
            let combo = layout.displayed_combo(scene.combo);
            if combo > 0
                && !self.draw_combo(
                    frame,
                    combo,
                    gs,
                    scene.combo_animation,
                    combo_guide,
                )
            {
                let (cx, cy, cs) = (layout.combo_x, layout.combo_y, 4.0);
                for (ox, oy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
                    draw_decimal(frame, combo, cx + ox, cy + oy, cs, 0xFF000000);
                }
                draw_decimal(frame, combo, cx, cy, cs, 0xFFFFFFFF);
            }
            self.draw_score(frame, scene.score, scene.score_pulse_elapsed_ms, gs);
            if let Some(actor) = scene.balloon_actor.filter(|a| a.phase == 1 && a.kind != tja_core::NoteType::Kusudama) {
                if let Some(cmd) = self.balloon_rainbow_sprite(actor.elapsed_ms, gs) {
                    self.draw_gameplay_sprite(frame, cmd);
                }
            }
            if !skip_fireworks {
                for flight in &scene.firework_flights {
                    self.visit_fireworks(flight, gs, &mut |command| {
                        self.draw_gameplay_sprite(frame, command);
                        true
                    });
                }
            }
            if scene.hit_effects.is_empty() {
                self.draw_hit_effect(
                    frame,
                    scene.hit_effect_elapsed_ms,
                    scene.hit_effect_column,
                    gs,
                );
            } else {
                for effect in &scene.hit_effects {
                    self.draw_hit_effect(frame, effect.elapsed_ms, effect.column, gs);
                }
            }
        }
        timings_ns[1] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let stage_start = Instant::now();
        if !skip_hardware_sprites {
            for flying in &scene.flying_notes {
                self.draw_flying_note(frame, flying.elapsed_ms, flying.column, gs);
            }
        }
        timings_ns[2] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let stage_start = Instant::now();
        if !skip_hardware_sprites {
            for impact in &scene.hit_impacts {
                for command in self.hit_impact_sprites(impact, gs).into_iter().flatten() {
                    self.draw_gameplay_sprite(frame, command);
                }
            }
        }
        timings_ns[3] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }

    /// Draw one OpenTaiko FlyingNotes sprite between its configured start and
    /// endpoint. The source row is the same row used by DisplayNote's flying
    /// note overload (Game_Notes_Size[1] * 3).
    pub fn draw_flying_note(
        &self,
        frame: &mut Frame,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> bool {
        let Some(command) = self.flying_note_sprite(elapsed_ms, note_column, gs) else {
            return false;
        };
        self.draw_gameplay_sprite(frame, command)
    }

    pub fn flying_note_sprite(
        &self,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        let duration_ms = 140.0 * self.flying_notes_timer_ms.max(1.0);
        if !(0.0..=duration_ms).contains(&elapsed_ms) {
            return None;
        }
        let progress = (elapsed_ms / duration_ms).clamp(0.0, 1.0);
        let x = self.flying_notes_start.0
            + (self.flying_notes_endpoint.0 - self.flying_notes_start.0) * progress;
        let y = self.flying_notes_start.1
            + (self.flying_notes_endpoint.1 - self.flying_notes_start.1) * progress
            - (progress * std::f32::consts::PI).sin() * self.flying_notes_sine;
        let cell_w = self.notes_cell_w as usize;
        let cell_h = self.notes_cell_h as usize;
        let source_x = note_column.saturating_mul(cell_w);
        let source_y = cell_h.saturating_mul(3);
        if cell_w == 0
            || cell_h == 0
            || source_x + cell_w > self.notes.width
            || source_y + cell_h > self.notes.height
        {
            return None;
        }
        let width = cell_w as f32 * gs;
        let height = cell_h as f32 * gs;
        Some(GameplaySpriteDraw {
            texture: GameplaySpriteTexture::Notes,
            dynamic_texture_index: None,
            source: (source_x, source_y, cell_w, cell_h),
            destination: (x * gs - width / 2.0, y * gs - height / 2.0, width, height),
            opacity: 1.0,
            tint: 0xFFFF_FFFF,
            anchor_time_ms: 0.0,
            velocity: (0.0, 0.0),
            rotation_degrees: 0.0,
            flip_x: false,
            blend_mode: BlendMode::Normal,
        })
    }

    /// Legacy CActLaneTaiko: one active face sequence, 0..14 at 20ms.
    pub fn hit_face_sprite(
        &self,
        impact: &tja_render::HitImpactDraw,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        let tick = impact.face_frame?.min(14);
        let kind = usize::from(impact.good) * 2 + usize::from(impact.big);
        let mut index = kind * 15 + tick;
        if self.hit_faces.get(index)?.is_none() && impact.big {
            index -= 15;
        }
        let texture = self.hit_faces.get(index)?.as_ref()?;
        let (w, h) = (texture.width as f32 * gs, texture.height as f32 * gs);
        let mut command = static_gameplay_sprite(
            GameplaySpriteTexture::HitFace,
            (0, 0, texture.width, texture.height),
            (
                self.hit_face_center.0 * gs + impact.position_offset.0 - w / 2.0,
                self.hit_face_center.1 * gs + impact.position_offset.1 - h / 2.0,
                w,
                h,
            ),
            1.0,
        );
        command.dynamic_texture_index = Some(index as u16);
        Some(command)
    }

    /// CActImplFireworks: seven 25ms frames at the judge point and the
    /// additional big-note burst (0..9, 20ms) from the original skin.
    pub fn hit_impact_sprites(
        &self,
        impact: &tja_render::HitImpactDraw,
        gs: f32,
    ) -> [Option<GameplaySpriteDraw>; 2] {
        let mut commands = [None; 2];
        let (x, y) = (
            self.hit_explosion_pos.0 * gs + impact.position_offset.0,
            self.hit_explosion_pos.1 * gs + impact.position_offset.1,
        );
        if let (Some(texture), Some(tick)) = (&self.hit_explosion, impact.small_frame) {
            let (w, h) = (texture.width / 7, texture.height / 4);
            if w > 0 && h > 0 {
                let row = usize::from(impact.big) * 2 + usize::from(impact.good);
                let mut draw = animated_gameplay_sprite(
                    GameplaySpriteTexture::HitExplosion,
                    (tick.min(6) * w, row * h, w, h),
                    (x, y, w as f32 * gs, h as f32 * gs),
                    1.0,
                    0.0,
                    (0.0, 0.0),
                    0.0,
                    false,
                );
                draw.blend_mode = self.hit_explosion_blend;
                commands[0] = Some(draw);
            }
        }
        if let (Some(texture), Some(tick)) = (&self.hit_explosion_big, impact.big_frame) {
            let ratio = 0.5 + tick.min(9) as f32 * 0.5 / 10.0;
            let (w, h) = (texture.width as f32 * gs, texture.height as f32 * gs);
            let mut draw = animated_gameplay_sprite(
                GameplaySpriteTexture::HitExplosionBig,
                (0, 0, texture.width, texture.height),
                (
                    x - w * (ratio - 1.0) / 2.0,
                    y - h * (ratio - 1.0) / 2.0,
                    w * ratio,
                    h * ratio,
                ),
                1.0,
                0.0,
                (0.0, 0.0),
                0.0,
                false,
            );
            draw.blend_mode = self.hit_explosion_big_blend;
            commands[1] = Some(draw);
        }
        commands
    }

    /// Draw OpenTaiko's CActImplChipEffects pair: the soul-gauge explosion
    /// sheet and the yellow/white note-column chip sprite at its endpoint.
    pub fn draw_hit_effect(
        &self,
        frame: &mut Frame,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> bool {
        let commands = self.hit_effect_sprites(elapsed_ms, note_column, gs);
        let mut drawn = false;
        for command in commands.into_iter().flatten() {
            drawn |= self.draw_gameplay_sprite(frame, command);
        }
        drawn
    }

    pub fn hit_effect_sprites(
        &self,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> [Option<GameplaySpriteDraw>; 2] {
        if !(0.0..=408.0).contains(&elapsed_ms) {
            return [None, None];
        }
        let (x, y) = self.flying_notes_endpoint;
        let mut commands = [None, None];
        let (flash_w, flash_h) = self.notes_flash_cell;
        if let Some(explosion) = &self.soul_explosion {
            let available_frames = (explosion.width / flash_w.max(1) as usize).max(1);
            let frame_count = self.notes_flash_frames.min(available_frames).max(1);
            let timer = self.notes_flash_timer_ms.max(1.0);
            let explosion_active = elapsed_ms < timer * frame_count as f32;
            let frame_index = ((elapsed_ms / timer) as usize).min(frame_count - 1);
            if explosion_active
                && flash_w > 0
                && flash_h > 0
                && frame_index * flash_w as usize + flash_w as usize <= explosion.width
                && flash_h as usize <= explosion.height
            {
                let width = flash_w as f32 * gs;
                let height = flash_h as f32 * gs;
                commands[0] = Some(GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::SoulExplosion,
                    dynamic_texture_index: None,
                    source: (
                        frame_index * flash_w as usize,
                        0,
                        flash_w as usize,
                        flash_h as usize,
                    ),
                    destination: (x * gs - width / 2.0, y * gs - height / 2.0, width, height),
                    opacity: 1.0,
                    tint: 0xFFFF_FFFF,
                    anchor_time_ms: 0.0,
                    velocity: (0.0, 0.0),
                    rotation_degrees: 0.0,
                    flip_x: false,
                    blend_mode: BlendMode::Normal,
                });
            }
        }

        if let Some(chip) = &self.chip_effect {
            let cell_w = self.notes_cell_w as usize;
            let cell_h = self.notes_cell_h as usize;
            let tick = ((elapsed_ms / 17.0) as usize).min(23);
            let chip_state = if tick < 12 {
                (tick as f32 * (20.0 / 255.0), 0xFFFFFF00)
            } else if tick > 12 && tick < 24 {
                (
                    (1.0 - (tick.saturating_sub(10) as f32 * (18.0 / 255.0))).max(0.0),
                    0xFFFFFFFF,
                )
            } else {
                (0.0, 0xFFFFFFFF)
            };
            let source_x = note_column.saturating_mul(cell_w);
            if cell_w > 0
                && cell_h > 0
                && source_x + cell_w <= chip.width
                && cell_h <= chip.height
                && chip_state.0 > 0.0
            {
                let width = cell_w as f32 * gs;
                let height = cell_h as f32 * gs;
                commands[1] = Some(GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::ChipEffect,
                    dynamic_texture_index: None,
                    source: (source_x, 0, cell_w, cell_h),
                    destination: (x * gs - width / 2.0, y * gs - height / 2.0, width, height),
                    opacity: chip_state.0,
                    tint: chip_state.1,
                    anchor_time_ms: 0.0,
                    velocity: (0.0, 0.0),
                    rotation_degrees: 0.0,
                    flip_x: false,
                    blend_mode: BlendMode::Normal,
                });
            }
        }
        commands
    }

    /// Draw only the short hit overlay over the retained taiko base.
    pub fn draw_taiko_flash(
        &self,
        frame: &mut Frame,
        taiko_pad_brightness: [u8; 4],
        gs: f32,
    ) -> bool {
        if self.taiko_base.is_none() {
            return false;
        }
        let commands = self.gauge_taiko_sprite_commands(0.0, taiko_pad_brightness, gs);
        for command in commands[4..].iter().flatten().copied() {
            self.draw_gameplay_sprite(frame, command);
        }
        true
    }

    fn draw_script_background(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
    ) -> bool {
        let clears = [is_clear];
        let gauges = [gauge];
        let bpms = [bpm];
        let up_delta = background_delta_seconds(now_ms, &mut self.background_up_script_last_ms);
        let down_delta = background_delta_seconds(now_ms, &mut self.background_down_script_last_ms);

        let up_ok = match self.background_up_script.as_mut() {
            Some(script) => draw_lua_background(
                script,
                &mut self.background_up_commands,
                &mut self.background_up_script_textures,
                frame,
                gs,
                &clears,
                &gauges,
                &bpms,
                up_delta,
            ),
            None => return false,
        };
        if let Err(error) = up_ok {
            eprintln!("tja-skin gameplay up Lua: {error}");
            return false;
        }

        let down_ok = match self.background_down_script.as_mut() {
            Some(script) => draw_lua_background(
                script,
                &mut self.background_down_commands,
                &mut self.background_down_script_textures,
                frame,
                gs,
                &clears,
                &gauges,
                &bpms,
                down_delta,
            ),
            None => return false,
        };
        if let Err(error) = down_ok {
            eprintln!("tja-skin gameplay down Lua: {error}");
            return false;
        }
        true
    }

    /// Run the `CActImplMob` Script.lua (init/update/draw) above the
    /// background layer. Skins without the script — jpn-nijiiro ships only
    /// legacy frame PNGs — draw nothing, matching OpenTaiko's
    /// `ScriptBG.Exists() == false` no-op.
    fn draw_script_mob(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
    ) {
        let Some(script) = self.mob_script.as_mut() else {
            return;
        };
        let delta = background_delta_seconds(now_ms, &mut self.mob_script_last_ms);
        let result = draw_lua_background(
            script,
            &mut self.mob_commands,
            &mut self.mob_script_textures,
            frame,
            gs,
            &[is_clear],
            &[gauge],
            &[bpm],
            delta,
        );
        if let Err(error) = result {
            eprintln!("tja-skin gameplay mob Lua: {error}");
            // OpenTaiko's ScriptBG.Crash disposes a failing script instead of
            // retrying it every frame; keep the same fail-stopped behavior.
            self.mob_script = None;
        }
    }

    /// `CActImplDancer` above the mob and below the footer strip, drawn
    /// center-based (`t2D中心基準描画`) at `Game_Dancer_X/Y`.
    ///
    fn draw_game_dancer(&mut self, frame: &mut Frame, gs: f32, now_ms: f64, gauge: f32, bpm: f32) {
        let now_ms = self.animation_time_ms(now_ms);
        let Some(dancer) = self.dancer.as_mut() else {
            return;
        };
        // OpenTaiko skips the whole actor when the motion list has a single
        // entry ((Length - 1) == 0), not only when assets are missing.
        if dancer.motion.len() < 2 {
            return;
        }
        let delta = background_delta_seconds(now_ms, &mut dancer.last_ms);
        if delta > 0.0 {
            dancer.counter = advance_beat_counter(dancer.counter, bpm, delta, dancer.beat);
            if dancer.counter >= 1.0 {
                dancer.counter = if dancer.format == crate::config::SkinFormat::OpenTaiko05 {
                    dancer.counter.rem_euclid(1.0)
                } else {
                    0.0
                };
            }
        }
        let motion_index = if dancer.format == crate::config::SkinFormat::OpenTaiko05 {
            ((dancer.counter * dancer.motion.len() as f32).floor() as usize)
                .min(dancer.motion.len() - 1)
        } else {
            dancer_loop_frame(dancer.counter, dancer.motion.len())
        };
        let motion_frame = dancer.motion[motion_index];
        for index in 0..dancer.frames.len() {
            let threshold = dancer.gauge.get(index).copied().unwrap_or(0.0);
            let state = &mut dancer.states[index];
            if gauge >= threshold && *state == DANCER_HIDDEN {
                *state = if dancer.format == crate::config::SkinFormat::OpenTaiko05 { DANCER_LOOP } else { 1 };
                dancer.transition[index] = 0.;
            } else if gauge < threshold && *state == DANCER_LOOP {
                *state = if dancer.format == crate::config::SkinFormat::OpenTaiko05 { DANCER_HIDDEN } else { 2 };
                dancer.transition[index] = 0.;
            }
            let texture = match *state {
                1 | 2 => {
                    let entering = *state == 1;
                    let interval = if entering { dancer.in_interval } else { dancer.out_interval };
                    let target = if entering { DANCER_LOOP } else { DANCER_HIDDEN };
                    if interval == 0. { *state = target; None } else {
                        dancer.transition[index] = (dancer.transition[index] + (bpm / interval).abs() * delta).min(1.);
                        if dancer.transition[index] >= 1. { *state = target; }
                        let motion = if entering { &dancer.in_motion } else { &dancer.out_motion };
                        let frames = if entering { &dancer.entrances } else { &dancer.exits };
                        let n = (dancer.transition[index] * motion.len().saturating_sub(1) as f32) as usize;
                        motion.get(n).and_then(|n|frames.get(index)?.get(*n))
                    }
                }
                DANCER_LOOP => dancer.frames[index].get(motion_frame),
                _ => None,
            };
            let Some(texture) = texture else { continue; };
            let width = texture.width as f32 * gs;
            let height = texture.height as f32 * gs;
            let center_x = dancer.x.get(index).copied().unwrap_or(0.0) * gs;
            let center_y = dancer.y.get(index).copied().unwrap_or(0.0) * gs;
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                center_x - width / 2.0,
                center_y - height / 2.0,
                width,
                height,
            );
        }
    }

    /// `CActImplCharacter` (1P, set 0): `ReturnDefaultAnime` priority GoGo >
    /// cleared > Normal, then the shared BPM-synced loop, drawn top-left
    /// (`t2D描画`) at `Game_Chara_X/Y` scaled into the skin resolution.
    ///
    /// Test entry point without the live gauge value.
    #[cfg(test)]
    fn draw_game_chara(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        is_clear: bool,
        is_gogo: bool,
    ) {
        self.draw_game_chara_with_max(frame, gs, now_ms, bpm, is_clear, is_gogo, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_game_chara_with_max(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        is_clear: bool,
        is_gogo: bool,
        is_max: bool,
    ) {
        let now_ms = self.animation_time_ms(now_ms);
        let Some(chara) = self.chara.as_mut() else {
            return;
        };
        let mut gogo_intro_started = false;
        if is_gogo
            && !chara.previous_gogo
            && !self.balloon_actor_active
            && (!chara.gogo_start.is_empty()
                || (is_max && !chara.gogo_start_max.is_empty())
                || (is_clear && !chara.gogo_start_clear.is_empty()))
        {
            chara.gogo_intro = Some((0.0, is_max, is_clear));
            gogo_intro_started = true;
            chara.action = None;
        }
        chara.previous_gogo = is_gogo;
        if !is_gogo {
            chara.gogo_intro = None;
        }
        let combo_action = if is_max { 5 } else { 4 };
        let combo_event = !is_gogo && chara.combo / 10 > chara.previous_combo / 10
            && !chara.actions[combo_action].frames.is_empty();
        let action_event = if combo_event { Some(combo_action) }
            else if is_max && !chara.previous_max { Some(1) }
            else if !is_max && chara.previous_max { Some(2) }
            else if is_clear && !chara.previous_clear { Some(0) }
            else if !is_clear && chara.previous_clear { Some(3) }
            else if !is_gogo && chara.misses >= 6 && chara.previous_misses < 6 { Some(7) }
            else if !is_gogo && chara.misses > 0 && chara.previous_misses == 0 { Some(6) }
            else if !is_gogo && chara.misses == 0 && chara.previous_misses > 0 { Some(8) }
            else { None };
        chara.previous_clear = is_clear;
        chara.previous_max = is_max;
        chara.previous_combo = chara.combo;
        chara.previous_misses = chara.misses;
        let start_action = action_event.filter(|&index|
            !self.balloon_actor_active && !chara.actions[index].frames.is_empty()
                && (index < 4 || !chara.action.is_some_and(|(_, current)| current == index)));
        if let Some(index) = start_action {
            chara.action = Some((0.0, index));
            chara.gogo_intro = None;
        }
        let selection = if is_gogo && (!chara.gogo.is_empty() || (is_max && !chara.gogo_max.is_empty())) {
            0
        } else if is_clear && (!chara.clear.is_empty() || (is_max && !chara.clear_max.is_empty())) {
            1
        } else { 2 };
        let legacy = chara.format == crate::config::SkinFormat::OpenTaiko05;
        let miss_loop = if !is_gogo && chara.misses > 0 && !chara.miss_loops[0].frames.is_empty() {
            Some(if chara.misses >= 6 && !chara.miss_loops[1].frames.is_empty() { 1 } else { 0 })
        } else { None };
        let (motion, beat) = match selection {
            _ if miss_loop.is_some() => {
                let animation = &chara.miss_loops[miss_loop.unwrap()];
                (&animation.motion, animation.beat)
            }
            0 if is_max && !legacy && !chara.gogo_max.is_empty() =>
                (&chara.motion_gogo_max, chara.beat_gogo_max),
            1 if is_max && !legacy && !chara.clear_max.is_empty() =>
                (&chara.motion_clear_max, chara.beat_clear_max),
            0 => (&chara.motion_gogo, chara.beat_gogo),
            1 => (&chara.motion_clear, chara.beat_clear),
            _ => (&chara.motion_normal, chara.beat_normal),
        };
        let delta = background_delta_seconds(now_ms, &mut chara.last_ms);
        if delta > 0.0 {
            chara.counter = advance_beat_counter(chara.counter, bpm, delta, beat);
            for (counter, beat) in chara.legacy_counters.iter_mut().zip([
                chara.beat_gogo,
                chara.beat_clear,
                chara.beat_normal,
            ]) {
                *counter = advance_beat_counter(*counter, bpm, delta, beat).rem_euclid(1.0);
            }
        }
        if self.balloon_actor_active {
            chara.gogo_intro = None;
            chara.action = None;
            return;
        }
        let counter = if legacy {
            chara.legacy_counters[selection]
        } else {
            chara.counter
        };
        let motion_index = chara_looped_frame(counter, motion.len());
        let motion_frame = motion.get(motion_index).copied().unwrap_or(0);
        let mut intro_texture = None;
        if let Some((mut counter, index)) = chara.action {
            let animation = &chara.actions[index];
            if start_action.is_none() {
                counter = advance_beat_counter(counter, bpm, delta, animation.beat);
            }
            let (texture, ended) = animation.sample(counter, legacy);
            intro_texture = texture;
            if ended {
                chara.action = None;
                if !legacy { chara.counter = 0.0; }
            } else {
                chara.action = Some((counter, index));
            }
        }
        if let Some((mut counter, maxed, cleared)) = chara.gogo_intro {
            let (frames, motion, beat) = if maxed && !chara.gogo_start_max.is_empty() {
                (
                    &chara.gogo_start_max,
                    &chara.motion_gogo_start_max,
                    chara.beat_gogo_start_max,
                )
            } else if cleared && !chara.gogo_start_clear.is_empty() {
                (
                    &chara.gogo_start_clear,
                    &chara.motion_gogo_start_clear,
                    chara.beat_gogo_start_clear,
                )
            } else {
                (
                    &chara.gogo_start,
                    &chara.motion_gogo_start,
                    chara.beat_gogo_start,
                )
            };
            if !gogo_intro_started { counter = advance_beat_counter(counter, bpm, delta, beat); }
            let count = if chara.format == crate::config::SkinFormat::OpenTaiko05 {
                frames.len()
            } else {
                motion.len()
            };
            let index = ((counter * count as f32).floor() as usize).min(count.saturating_sub(1));
            let source = if chara.format == crate::config::SkinFormat::OpenTaiko05 {
                index
            } else {
                motion.get(index).copied().unwrap_or(index)
            };
            intro_texture = frames.get(source);
            if if legacy { index >= count.saturating_sub(1) } else { counter >= 1.0 } {
                chara.gogo_intro = None;
                if chara.format == crate::config::SkinFormat::OpenTaiko05 {
                    chara.legacy_counters[0] = 0.5;
                }
            } else {
                chara.gogo_intro = Some((counter, maxed, cleared));
            }
        }
        let texture = intro_texture.or_else(|| if let Some(index) = miss_loop {
            chara.miss_loops[index].frames.get(motion_frame)
        } else { match selection {
            0 if is_max && !chara.gogo_max.is_empty() => chara.gogo_max.get(motion_frame),
            1 if is_max && !chara.clear_max.is_empty() => chara.clear_max.get(motion_frame),
            0 => chara.gogo.get(motion_frame),
            1 => chara.clear.get(motion_frame),
            _ => chara.normal.get(motion_frame),
        }});
        let Some(texture) = texture else {
            return;
        };
        // OpenTaiko scales positions by Skin/Chara_Resolution and the sheet
        // itself by the Y ratio (CActImplCharacter charaScale).
        let scale_x = self.resolution.0 / chara.resolution.0;
        let scale_y = self.resolution.1 / chara.resolution.1;
        let (x, y, width, height) = if let Some(bounds) = self.chara_bounds {
            fitted_actor_rect(texture,bounds,gs)
        } else {
            (chara.pos.0*scale_x*gs,chara.pos.1*scale_y*gs,
                texture.width as f32*scale_y*gs,texture.height as f32*scale_y*gs)
        };
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            x,
            y,
            width,
            height,
        );
    }

    fn draw_static_game_background(&self, frame: &mut Frame, fallback: u32, gs: f32, now_ms: f64) {
        frame.fill(fallback);
        self.visit_static_game_background_sprites(
            gs,
            now_ms,
            &mut |texture, _, x, y| {
                texture.blit(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x,
                    y,
                    texture.width as f32 * gs,
                    texture.height as f32 * gs,
                );
                true
            },
        );
    }

    fn visit_static_game_background_sprites(
        &self,
        gs: f32,
        now_ms: f64,
        visit: &mut impl FnMut(&Texture, Option<u16>, f32, f32) -> bool,
    ) -> bool {
        let textures = [
            self.background_up_1st.as_ref(),
            self.background_up_2nd.as_ref(),
            self.background_up_3rd.as_ref(),
            self.background_down.as_ref(),
            self.background_down_scroll.as_ref(),
        ];
        visit_static_gameplay_background_layout(
            self.resolution.1,
            self.training_background,
            self.static_gameplay_background_layers(),
            gs,
            now_ms,
            &mut |index, texture_slot, _, _, x, y| {
                let Some(texture) = textures[index] else {
                    return false;
                };
                visit(texture, texture_slot, x, y)
            },
        )
    }

    /// Draw the P1 soul gauge using the same base/fill crop as
    /// `CActImplGauge` for a regular (non-Dan, non-Tower) chart.
    pub fn visit_fireworks(
        &self,
        flight: &tja_render::FlyingNoteDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some(tex) = self.roll_skin.fireworks.as_ref() else {
            return true;
        };
        let (w, h, count) = self.roll_skin.fireworks_cell;
        if w == 0 || h == 0 || h > tex.height {
            return true;
        }
        let count = count.min(tex.width / w);
        let timer = self.flying_notes_timer_ms.max(1.0);
        for tick in (self.roll_skin.fireworks_timing..140).step_by(self.roll_skin.fireworks_timing)
        {
            if tick <= 18 {
                continue;
            }
            let elapsed = flight.elapsed_ms - tick as f32 * timer;
            if elapsed < 0.0 {
                break;
            }
            let index = (elapsed / self.roll_skin.fireworks_timer) as usize;
            if index >= count {
                continue;
            }
            let Some(point) = self.flying_note_sprite(tick as f32 * timer, flight.column, gs)
            else {
                continue;
            };
            let (x, y, pw, ph) = point.destination;
            let mut draw = static_gameplay_sprite(
                GameplaySpriteTexture::Fireworks,
                (index * w, 0, w, h),
                (
                    x + pw / 2.0 - w as f32 * gs / 2.0,
                    y + ph / 2.0 - h as f32 * gs / 2.0,
                    w as f32 * gs,
                    h as f32 * gs,
                ),
                1.0,
            );
            draw.blend_mode = self.roll_skin.fireworks_blend;
            if !visit(draw) {
                return false;
            }
        }
        true
    }
    pub fn start_roll_character(&mut self, now: f64) {
        self.roll_skin.start_particle(now);
    }
    pub fn balloon_rainbow_sprite(&self, elapsed: f32, gs: f32) -> Option<GameplaySpriteDraw> {
        self.roll_skin.rainbow_sprite(elapsed, gs)
    }
    pub fn has_active_balloon_actor(&self)->bool {self.balloon_actor_active}
    pub fn set_balloon_actor(&mut self, actor: Option<tja_render::BalloonActorDraw>) {
        let changed=self.balloon_actor.map(|a|(a.kind,a.phase))!=actor.map(|a|(a.kind,a.phase));
        if changed {
            self.gameplay_background_cache=None;
            self.gameplay_background_overlay_cache=None;
            self.gameplay_static_cache=None;
        }
        self.balloon_actor = actor;
        self.balloon_actor_active = actor.is_some_and(|actor| self.roll_skin.actor_active(actor));
        self.balloon_actor_offset = actor.map_or((0.0,0.0), |actor|actor.position_offset);
    }
    pub fn set_gameplay_actor_state(&mut self, scene: &tja_render::SceneState) {
        self.training_background_ms=scene.training_background_ms;
        for script in [&self.background_up_script, &self.background_down_script].into_iter().flatten() {
            if let Err(error) = script.set_gogo_state(scene.gogo) { eprintln!("TjaSkin background context: {error}"); }
        }
        self.set_balloon_actor(scene.balloon_actor);
        if let Some(chara) = self.chara.as_mut() {
            chara.combo = scene.combo;
            chara.misses = scene.character_misses;
        }
    }
    pub fn has_kusudama_script(&self) -> bool { self.kusudama.is_some() }
    pub fn visit_kusudama_sprites(&mut self, cue: Option<tja_render::KusudamaDraw>, scale: f32,
        gauge: f32, clear: bool, bpm: f32, mut emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        if !self.kusudama_script_visible(cue, gauge, clear, bpm) { return true; }
        let slots = &self.kusudama_sprite_slots;
        let mut supported = true;
        let result = self.kusudama.as_mut().unwrap().visit_sprites(scale, |resolved| {
            match resolved {
                ResolvedLuaDraw::Sprite { filename, draw, .. } => {
                    if draw.opacity <= 0.0 { return; }
                    let Some(&slot) = slots.get(filename) else { supported = false; return; };
                    if !draw.opacity.is_finite() || !draw.rotation_degrees.is_finite()
                        || draw.blend_mode == BlendMode::Sub {
                        supported = false;
                        return;
                    }
                    supported &= emit(GameplaySpriteDraw {
                        texture: GameplaySpriteTexture::KusudamaLua,
                        dynamic_texture_index: Some(slot),
                        source: draw.source,
                        destination: draw.destination,
                        opacity: draw.opacity,
                        tint: draw.tint.unwrap_or(0xFFFF_FFFF),
                        anchor_time_ms: 0.0,
                        velocity: (0.0, 0.0),
                        rotation_degrees: draw.rotation_degrees,
                        flip_x: draw.flip_x,
                        blend_mode: draw.blend_mode,
                    });
                }
                _ => supported = false,
            }
        });
        result.is_ok() && supported
    }
    pub fn release_kusudama_script(&mut self) { self.kusudama = None; }
    pub fn kusudama_script_visible(&mut self, cue: Option<tja_render::KusudamaDraw>, gauge: f32, clear: bool, bpm: f32) -> bool {
        let (Some(cue), Some(effect)) = (cue, self.kusudama.as_mut()) else { return false; };
        match effect.update(cue, gauge, clear, bpm) {
            Ok(visible) => visible,
            Err(error) => {
                eprintln!("tja-skin: Kusudama Script.lua disabled: {error}");
                self.kusudama = None;
                false
            }
        }
    }
    pub fn draw_kusudama_script(&mut self, frame: &mut Frame, cue: Option<tja_render::KusudamaDraw>, scale: f32, gauge: f32, clear: bool, bpm: f32) {
        if !self.kusudama_script_visible(cue, gauge, clear, bpm) { return; }
        if let Some(effect) = self.kusudama.as_mut() {
            if let Err(error) = effect.draw(frame, scale) {
                eprintln!("tja-skin: Kusudama Script.lua disabled: {error}");
                self.kusudama = None;
            }
        }
    }
    pub fn visit_roll_hud(
        &self,
        hud: tja_render::RollHudDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.roll_skin.visit_hud(hud, gs, visit)
    }
    pub fn visit_combo_balloon(&self,cue:Option<(i64,f32)>,gs:f32,visit:&mut impl FnMut(GameplaySpriteDraw)->bool)->bool {self.roll_skin.visit_combo(cue,gs,visit)}
    pub fn visit_balloon_actor(
        &self,
        actor: tja_render::BalloonActorDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.roll_skin
            .visit_actor(actor, self.resolution, gs, visit)
    }
    pub fn balloon_puchi_sprite(&self, gs: f32, now_ms: f64, bpm: f32) -> Option<GameplaySpriteDraw> {
        // Puchi stays in one foreground layer through both actor states.
        self.puchi.as_ref().map(|p| if self.balloon_actor_active {
            p.balloon_sprite(gs,now_ms,bpm,self.balloon_actor_offset)
        } else { p.normal_sprite(gs,now_ms,bpm) })
    }
    pub fn draw_roll_hud(&self, frame: &mut Frame, hud: tja_render::RollHudDraw, gs: f32) {
        self.visit_roll_hud(hud, gs, &mut |command| {
            self.draw_gameplay_sprite(frame, command);
            true
        });
    }
    pub fn draw_balloon_actor(
        &self,
        frame: &mut Frame,
        actor: tja_render::BalloonActorDraw,
        gs: f32,
    ) {
        self.visit_balloon_actor(actor, gs, &mut |command| {
            self.draw_gameplay_sprite(frame, command);
            true
        });
    }

    pub fn draw_gauge(&self, frame: &mut Frame, gauge_value: f32, gs: f32) {
        let commands = self.gauge_taiko_sprite_commands(gauge_value, [0; 4], gs);
        for command in commands[..2].iter().flatten().copied() {
            self.draw_gameplay_sprite(frame, command);
        }
    }

    /// Draw the P1 Taiko base and the short hit overlay used by
    /// `CActImplMtaiko`. Returns false when the skin has no base asset.
    pub fn draw_taiko(&self, frame: &mut Frame, don_flash: bool, kat_flash: bool, gs: f32) -> bool {
        let Some(base) = &self.taiko_base else {
            return false;
        };
        let (x, y) = self.taiko_pos;
        base.blit(
            frame,
            0,
            0,
            base.width,
            base.height,
            x * gs,
            y * gs,
            base.width as f32 * gs,
            base.height as f32 * gs,
        );
        let overlay = if don_flash {
            self.taiko_don.as_ref()
        } else if kat_flash {
            self.taiko_ka.as_ref()
        } else {
            None
        };
        if let Some(texture) = overlay {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x * gs,
                y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        }
        true
    }

    /// Draw the OpenTaiko lane frame below the note layer. In the original
    /// stage this belongs to `CActImplLaneTaiko`, before `t進行描画_チップ`;
    /// drawing it after notes clips their upper half.
    pub fn draw_taiko_frame(&self, frame: &mut Frame, gs: f32, course_index: i32) {
        self.visit_lane_frame_sprites(gs, course_index, |command| self.draw_gameplay_sprite(frame, command));
    }

    fn visit_lane_frame_sprites(&self, scale: f32, course_index: i32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool) -> bool {
        let kind = if course_index == 6 { GameplaySpriteTexture::LaneFrameTower } else { GameplaySpriteTexture::LaneFrame };
        let texture = if course_index == 6 { self.tower_taiko_frame.as_ref().or(self.taiko_frame.as_ref()) }
            else { self.taiko_frame.as_ref() };
        if let Some(texture) = texture {
            if !emit(static_gameplay_sprite(kind, (0,0,texture.width,texture.height),
                (self.taiko_frame_pos.0*scale,self.taiko_frame_pos.1*scale,
                    texture.width as f32*scale,texture.height as f32*scale),1.0)) { return false; }
        }
        // CActImplLaneTaiko draws authored rectangles only. Extending the
        // final texture row into the lower background creates a stray line.
        true
    }

    /// Draw OpenTaiko's persistent judge target from the first Notes.png
    /// cell. The cell is positioned at the scroll-field top-left, matching
    /// the original stage instead of centering a procedural ring on the note
    /// origin. That preserves the sprite's optical offset at 1920x1080.
    pub fn draw_judge_frame(
        &self,
        frame: &mut Frame,
        scroll_field_x: f32,
        scroll_field_y: f32,
        gs: f32,
    ) -> bool {
        self.judge_frame_sprite(scroll_field_x, scroll_field_y, gs, 0.0, (0.0, 0.0))
            .is_some_and(|command| self.draw_gameplay_sprite(frame, command))
    }

    /// Judge_Frame = Notes.png cell (0,0), at an already-scaled note origin.
    pub fn judge_frame_sprite(
        &self,
        x: f32,
        y: f32,
        gs: f32,
        anchor_ms: f32,
        velocity: (f32, f32),
    ) -> Option<GameplaySpriteDraw> {
        let w = self.notes_cell_w as usize;
        let h = self.notes_cell_h as usize;
        if w == 0 || h == 0 || w > self.notes.width || h > self.notes.height {
            return None;
        }
        let mut draw = animated_gameplay_sprite(
            GameplaySpriteTexture::Notes,
            (0, 0, w, h),
            (x, y, w as f32 * gs, h as f32 * gs),
            1.0,
            anchor_ms,
            velocity,
            0.0,
            false,
        );
        draw.blend_mode = self.judge_frame_blend;
        Some(draw)
    }

    /// Draw a measure line at OpenTaiko's cell-centred anchor. `x` is the
    /// note-cell top-left; the 4px Bar.png is centred in the 195px note cell
    /// and clipped to that cell's height, matching CActImplLaneTaiko.
    pub fn draw_bar(&self, frame: &mut Frame, x: f32, note_y: f32, gs: f32) -> bool {
        self.bar_sprite_command(x, note_y, gs, 0.0, (0.0, 0.0))
            .is_some_and(|command| self.draw_gameplay_sprite(frame, command))
    }

    /// Draw the current score in the seven-character OpenTaiko score slot.
    pub fn draw_score(&self, frame: &mut Frame, value: u64, pulse_elapsed_ms: Option<f32>, gs: f32) {
        self.visit_score_sprites(value, pulse_elapsed_ms, gs, |command| {
            self.draw_gameplay_sprite(frame, command)
        });
    }

    /// Draw the short-lived red score-add digits using OpenTaiko's 465ms
    /// slide/fade curve. `elapsed_ms` is on the same audio clock as notes.
    pub fn draw_score_add(&self, frame: &mut Frame, value: u64, elapsed_ms: f32, gs: f32) -> bool {
        let mut drew = false;
        let valid = self.visit_score_add_sprites(value, elapsed_ms, gs, |command| {
            drew |= self.draw_gameplay_sprite(frame, command);
            true
        });
        valid && (drew || value != 0 && elapsed_ms < 465.0)
    }

    /// Draw the selected OpenTaiko course symbol at the Mtaiko position.
    pub fn draw_course_symbol(&self, frame: &mut Frame, course_index: i32, gs: f32) -> bool {
        if course_index >= 5 {
            return false;
        }
        let Some(symbol) = self
            .course_symbols
            .get(course_index.clamp(0, 4) as usize)
            .and_then(Option::as_ref)
        else {
            return false;
        };
        symbol.blit(
            frame,
            0,
            0,
            symbol.width,
            symbol.height,
            self.course_symbol_pos.0 * gs,
            self.course_symbol_pos.1 * gs,
            symbol.width as f32 * gs,
            symbol.height as f32 * gs,
        );
        true
    }

    /// Draw OpenTaiko's large course symbol behind the lane.  In the
    /// reference draw order this is emitted by `CActImplLaneTaiko` before the
    /// lane background, so it must remain in the retained static layer.
    pub fn draw_course_symbol_back(&self, frame: &mut Frame, course_index: i32, gs: f32) -> bool {
        if course_index >= 5 {
            return false;
        }
        let Some(symbol) = self
            .course_symbol_backs
            .get(course_index.clamp(0, 4) as usize)
            .and_then(Option::as_ref)
        else {
            return false;
        };
        symbol.blit(
            frame,
            0,
            0,
            symbol.width,
            symbol.height,
            self.course_symbol_back_pos.0 * gs,
            self.course_symbol_back_pos.1 * gs,
            symbol.width as f32 * gs,
            symbol.height as f32 * gs,
        );
        true
    }

    /// Draw OpenTaiko's live gameplay judgement meter and percentage digits.
    /// The number positions intentionally follow the original bottom-left
    /// anchor math from `CActJudgeMeter`, including the percent column.
    pub fn draw_judge_meter(
        &self,
        frame: &mut Frame,
        perfect: i64,
        good: i64,
        bad: i64,
        roll_hits: i64,
        gs: f32,
    ) -> bool {
        let (Some(meter), Some(numbers)) = (&self.judge_meter, &self.result_number) else {
            return false;
        };
        meter.blit(
            frame,
            0,
            0,
            meter.width,
            meter.height,
            self.judge_meter_pos.0 * gs,
            self.judge_meter_pos.1 * gs,
            meter.width as f32 * gs,
            meter.height as f32 * gs,
        );

        let total = perfect.saturating_add(good).saturating_add(bad);
        let rate = |value: i64| -> i64 {
            if total <= 0 {
                0
            } else {
                ((value.max(0) as f64 * 100.0) / total as f64).round() as i64
            }
        };
        let hit_rate = rate(perfect.saturating_add(good));
        let values = [perfect, good, bad, roll_hits];
        let interval_x = self.result_number_interval.0;
        let interval_y = self.result_number_interval.1;
        for (index, value) in values.into_iter().enumerate() {
            self.draw_game_number(
                frame,
                numbers,
                value,
                self.judge_count_pos[index],
                interval_x,
                interval_y,
                false,
                false,
                gs,
            );
        }
        for (index, value) in [hit_rate, rate(perfect), rate(good), rate(bad)]
            .into_iter()
            .enumerate()
        {
            self.draw_game_number(
                frame,
                numbers,
                value,
                self.judge_rate_pos[index],
                interval_x,
                interval_y,
                index == 0,
                true,
                gs,
            );
        }
        true
    }

    /// Draw the OpenTaiko Auto mod icon at its configured gameplay slot.
    pub fn draw_auto_icon(&self, frame: &mut Frame, gs: f32) -> bool {
        let Some(icon) = &self.auto_icon else {
            return false;
        };
        let (x, y) = self.auto_icon_pos;
        icon.blit(
            frame,
            0,
            0,
            icon.width,
            icon.height,
            (x + 315.0) * gs,
            (y + 45.0) * gs,
            icon.width as f32 * gs,
            icon.height as f32 * gs,
        );
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_game_number(
        &self,
        frame: &mut Frame,
        texture: &Texture,
        value: i64,
        anchor: (f32, f32),
        interval_x: f32,
        interval_y: f32,
        large: bool,
        percent: bool,
        gs: f32,
    ) {
        let cell_w = texture.width as f32 / 11.0;
        let cell_h = texture.height as f32 / 2.0;
        if cell_w <= 0.0 || cell_h <= 0.0 {
            return;
        }
        let step_x = interval_x * if large { 1.27 } else { 1.0 };
        let step_y = interval_y * if large { 1.27 } else { 1.0 };
        // Some official skins leave the optional large-number row transparent.
        let source_top = if large && self.result_number_large_row { cell_h } else { 0.0 };
        let mut draw_digit = |digit: usize, x: f32, y: f32| {
            let source_left = (digit as f32 * cell_w) as usize;
            let source_right = (((digit + 1) as f32 * cell_w) as usize).min(texture.width);
            let source_top = source_top as usize;
            let source_bottom = ((source_top as f32 + cell_h) as usize).min(texture.height);
            if source_right > source_left && source_bottom > source_top {
                texture.blit(
                    frame,
                    source_left,
                    source_top,
                    source_right - source_left,
                    source_bottom - source_top,
                    x * gs,
                    y * gs,
                    cell_w * gs,
                    cell_h * gs,
                );
            }
        };
        if percent {
            draw_digit(10, anchor.0 + step_x * 3.0, anchor.1 + step_y * 3.0);
        }
        let mut digits = [0u8; 20];
        let count = decimal_digits(value.max(0) as u64, &mut digits);
        for (index, digit) in digits[..count].iter().rev().enumerate() {
            let offset = index as f32 - 1.5;
            draw_digit(
                *digit as usize,
                anchor.0 - step_x * offset,
                anchor.1 - step_y * offset,
            );
        }
    }

    /// Draw OpenTaiko's combo text, guide and threshold-specific digit sheet.
    /// The coordinates are the same bottom-centre anchors used by
    /// `CAct演奏Combo共通`, so the 1/2/3/4+ digit layouts do not drift toward
    /// the left as the combo grows.
    pub fn draw_combo(
        &self,
        frame: &mut Frame,
        value: u32,
        gs: f32,
        animation: ComboAnimationFrame,
        guide_index: usize,
    ) -> bool {
        self.visit_combo_sprites(value, gs, animation, guide_index, |command| {
            self.draw_gameplay_sprite(frame, command)
        })
    }

    /// Draw an OpenTaiko roll from its head and end-note top-left positions.
    ///
    /// `head` and `tail` are in the same (already scaled) frame space as
    /// `draw_note`; `anim_row` is the combo animation row used by the head and
    /// tail. The body intentionally uses source row zero, matching
    /// `NotesManager.DisplayRoll`. Balloon uses the two-cell Notes.png sprite,
    /// Kusudama uses the two-cell Kusu.png sprite, and FuseRoll uses the
    /// optional three-cell FuseRoll.png strip with origin column zero.
    /// `show_body_tail=false` preserves only the head when OpenTaiko hides an
    /// off-screen-tip roll that would otherwise obscure the judge area.
    ///
    /// Returns `true` when the requested asset and all required source cells
    /// were available. The caller must supply the end position because the
    /// current render snapshot does not carry roll end metadata.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_roll_note(
        &self,
        frame: &mut Frame,
        kind: NoteType,
        anim_row: usize,
        head: (f32, f32),
        tail: (f32, f32),
        target_radius: f32,
        show_body_tail: bool,
    ) -> bool {
        let cell_w = self.notes_cell_w as usize;
        let cell_h = self.notes_cell_h as usize;
        if cell_w == 0 || cell_h == 0 || !target_radius.is_finite() || target_radius <= 0.0 {
            return false;
        }
        let scale = target_radius * 2.0 / cell_h as f32;
        if !scale.is_finite() || scale <= 0.0 {
            return false;
        }
        let notes_rows = self.notes.height / cell_h;
        if notes_rows == 0 {
            return false;
        }
        let anim_row = anim_row.min(notes_rows - 1);

        match kind {
            NoteType::Balloon => draw_roll_cell(
                frame,
                &self.notes,
                11,
                anim_row,
                cell_w,
                cell_h,
                2,
                head.0,
                head.1,
                scale,
            ),
            NoteType::Kusudama => self.kusu.as_ref().is_some_and(|kusu| {
                let rows = kusu.height / cell_h;
                rows > 0
                    && draw_roll_cell(
                        frame,
                        kusu,
                        0,
                        anim_row.min(rows - 1),
                        cell_w,
                        cell_h,
                        2,
                        head.0,
                        head.1,
                        scale,
                    )
            }),
            _ => {
                let Some(columns) = roll_columns(kind) else {
                    return false;
                };
                let texture = match columns.texture {
                    RollTextureKind::Notes => &self.notes,
                    RollTextureKind::FuseRoll => match self.fuse_roll.as_ref() {
                        Some(texture) => texture,
                        None => return false,
                    },
                };
                let rows = texture.height / cell_h;
                if rows == 0 {
                    return false;
                }
                if show_body_tail {
                    draw_roll_sprites(
                        frame,
                        texture,
                        columns,
                        cell_w,
                        cell_h,
                        anim_row.min(rows - 1),
                        head,
                        tail,
                        scale,
                    )
                } else {
                    draw_roll_cell(
                        frame,
                        texture,
                        columns.head,
                        anim_row.min(rows - 1),
                        cell_w,
                        cell_h,
                        1,
                        head.0,
                        head.1,
                        scale,
                    )
                }
            }
        }
    }

    /// Draw the note sprite at the OpenTaiko cell top-left `(x, y)`. The
    /// gameplay caller supplies the scroll-field origin directly; centering
    /// here would move every sprite by half a Notes.png cell.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_note(
        &self,
        frame: &mut Frame,
        kind: NoteType,
        column: usize,
        anim_row: usize,
        x: f32,
        y: f32,
        target_radius: f32,
        show_adlib: bool,
    ) {
        let cell_w = self.notes_cell_w as f32;
        let cell_h = self.notes_cell_h as f32;
        let target = target_radius * 2.0;
        if cell_w <= 0.0 || cell_h <= 0.0 || !target.is_finite() || target <= 0.0 {
            return;
        }
        let scale = target / cell_h;
        let dw = cell_w * scale;
        let dh = cell_h * scale;
        match kind {
            NoteType::Mine => {
                if let Some(texture) = &self.mine {
                    texture.blit(
                        frame,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        x,
                        y,
                        texture.width as f32 * scale,
                        texture.height as f32 * scale,
                    );
                }
                return;
            }
            NoteType::Kadon => {
                if let Some(texture) = &self.swap {
                    let rows = texture.height / self.notes_cell_h as usize;
                    if rows > 0 {
                        texture.blit(
                            frame,
                            0,
                            anim_row.min(rows - 1) * self.notes_cell_h as usize,
                            self.notes_cell_w as usize,
                            self.notes_cell_h as usize,
                            x,
                            y,
                            dw,
                            dh,
                        );
                    }
                }
                return;
            }
            NoteType::Adlib => {
                if show_adlib {
                    if let Some(texture) = &self.adlib {
                        let rows = texture.height / self.notes_cell_h as usize;
                        if rows > 0 {
                            texture.blit_with_opacity(
                                frame,
                                0,
                                anim_row.min(rows - 1) * self.notes_cell_h as usize,
                                self.notes_cell_w as usize,
                                self.notes_cell_h as usize,
                                x,
                                y,
                                dw,
                                dh,
                                50.0 / 255.0,
                            );
                        }
                    }
                }
                return;
            }
            NoteType::Kusudama => {
                if let Some(texture) = &self.kusu {
                    let rows = texture.height / self.notes_cell_h as usize;
                    if rows > 0 {
                        texture.blit(
                            frame,
                            0,
                            anim_row.min(rows - 1) * self.notes_cell_h as usize,
                            self.notes_cell_w as usize,
                            self.notes_cell_h as usize,
                            x,
                            y,
                            dw,
                            dh,
                        );
                    }
                }
                return;
            }
            _ => {}
        }
        let rows = self.notes.height / self.notes_cell_h as usize;
        if rows == 0 || column * self.notes_cell_w as usize >= self.notes.width {
            return;
        }
        let row = anim_row.min(rows - 1);
        self.notes.blit(
            frame,
            column * self.notes_cell_w as usize,
            row * self.notes_cell_h as usize,
            self.notes_cell_w as usize,
            self.notes_cell_h as usize,
            x,
            y,
            dw,
            dh,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_sprites_use_authored_art_and_shared_cpu_gpu_order() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins");
        for name in ["jpn-nijiiro","akira-nijiiro","pocket-simple"] {
            let skin=GameSkin::load(&root.join(name)).unwrap();
            assert!(skin.branch_bases.iter().all(Option::is_some),"{name}");
            assert!(skin.branch_texts.iter().all(Option::is_some),"{name}");
            for (from,to) in [(0,1),(0,2),(2,0),(1,2)] {
                for age in [0.0,30.0,110.0,200.0,600.0,900.0] {
                    let mut draws=Vec::new();
                    skin.visit_lane_underlay_sprites_with_branch(true,1000.0,[255;3],0.5,3,
                        Some((from,to,age)),|draw|{draws.push(draw);true});
                    let base=draws.iter().position(|d|(1600..=1602).contains(&(d.texture as u16))).unwrap();
                    let gogo=draws.iter().position(|d|d.texture==GameplaySpriteTexture::GogoLane).unwrap();
                    let text=draws.iter().position(|d|(1603..=1605).contains(&(d.texture as u16))).unwrap();
                    assert!(base<gogo && gogo<text,"{name}: branch base -> GoGo -> branch text");
                    assert!(draws.iter().all(|d|(0.0..=1.0).contains(&d.opacity)));
                    let mut pixels=vec![0;960*540];
                    for draw in draws {assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels,960,540),draw));}
                    if age>=600.0 {
                        let mut texts=Vec::new();
                        skin.visit_branch_sprites(Some((from,to,age)),0.5,true,|d|{texts.push(d);true});
                        assert_eq!(texts.len(),1);
                        assert_eq!(texts[0].texture as u16,1603+to as u16);
                        assert_eq!(texts[0].destination.1,skin.lane_pos.1*0.5);
                        assert_eq!(texts[0].opacity,1.0);
                    }
                }
            }
            let mut absent=0;
            skin.visit_branch_sprites(None,1.0,true,|_|{absent+=1;true});
            assert_eq!(absent,0,"no branch label on an ordinary chart");
        }
    }

    #[test]
    fn full_gauge_fire_uses_seven_50ms_cells_and_the_authored_anchor() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let skin = GameSkin::load(&root).unwrap();
        assert!(skin.gauge_soul_fire_sprite(99.9, 1000.0, 1.0).is_none());
        for (time, column) in [(0.0, 0), (49.0, 0), (50.0, 1), (300.0, 6), (350.0, 0)] {
            let draw = skin.gauge_soul_fire_sprite(100.0, time, 0.5).unwrap();
            assert_eq!(draw.texture, GameplaySpriteTexture::GaugeSoulFire);
            assert_eq!(draw.source, (230 * column, 0, 230, 230));
            assert_eq!(draw.destination.0, skin.soul_fire_pos.0 * 0.5);
            let mut pixels = vec![0; 640 * 360];
            assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels, 640, 360), draw));
            assert!(pixels.iter().any(|p| *p != 0));
        }
    }

    #[test]
    fn nijiiro_lua_wraps_keep_sampled_positions_without_inventing_velocity() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut skin = GameSkin::load(&root).unwrap();
        assert!(skin.background_up_script.is_some());
        let mut previous: Vec<GameplaySpriteDraw> = Vec::new();
        let mut wraps = 0;
        for tick in 0..400 {
            let mut commands = Vec::new();
            assert!(skin.write_gameplay_backdrop_sprites(
                1.0, tick as f64 * 16.0, 0.0, false, 120.0,
                |draw| { commands.push(draw); true },
            ));
            for (draw, old) in commands.iter().zip(&previous) {
                if draw.dynamic_texture_index == old.dynamic_texture_index &&
                    (draw.destination.0 - old.destination.0).abs() > 100.0 {
                    wraps += 1;
                }
                assert_eq!(draw.velocity, (0.0, 0.0),
                    "Lua tile wraps/reordered commands must not extrapolate offscreen at tick {tick}");
            }
            previous = commands;
        }
        assert!(wraps >= 3, "exercise multiple real Nijiiro scroll wraps: {wraps}");
    }

    #[test]
    fn lane_underlay_sprites_keep_gogo_before_independent_flashes_and_match_cpu_pixels() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let mut skin=GameSkin::load(&root).unwrap();
        skin.lane_pos=(1.0,2.0);
        skin.lane_sub=None;
        skin.lane=Some(Texture::solid(4,2,0xFF000000));
        skin.lane_gogo=Some(Texture::solid(4,2,0xFF000000));
        skin.lane_flashes=[Some(Texture::solid(4,2,0xFFFF0000)),
            Some(Texture::solid(4,2,0xFF0000FF)),Some(Texture::solid(4,2,0xFFFFFF00))];
        let mut draws=Vec::new();
        assert!(skin.visit_lane_underlay_sprites(true,1000.0,[255,191,127],1.0,3,
            |draw| { draws.push(draw);true }));
        assert_eq!(draws.iter().map(|draw|draw.texture).collect::<Vec<_>>(),
            [GameplaySpriteTexture::LaneMainEdge,GameplaySpriteTexture::GogoLane,GameplaySpriteTexture::LaneFlashRed,
                GameplaySpriteTexture::LaneFlashBlue,GameplaySpriteTexture::LaneFlashHit]);
        assert_eq!(draws[0].source,(0,0,4,2),"opaque base uses the complete image, not an edge strip");
        let mut actual=vec![0;10*8];
        for draw in draws { assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut actual,10,8),draw)); }
        let red=0xFFFF0000;
        let blue=tja_render::blend_colors(red,0,0,255,191.0/255.0);
        let expected=tja_render::blend_colors(blue,255,255,0,127.0/255.0);
        assert_eq!(actual[2*10+1],expected);
        assert_eq!(actual[0],0);
        skin.lane_flashes=[None,None,None];
        let mut count=0;
        assert!(skin.visit_lane_underlay_sprites(false,0.0,[255;3],1.0,3, |_| {count+=1;true}));
        assert_eq!(count,1,"only the opaque lane base remains when flash images are absent");
        skin.lane=Some(Texture::solid(4,2,0x80000000));
        count=0;
        skin.visit_lane_underlay_sprites(false,0.0,[255;3],1.0,3, |_| {count+=1;true});
        assert_eq!(count,0,"translucent lanes must not be composed twice");
    }

    #[test]
    fn nijiiro_max_gauge_crossfades_authored_rainbow_before_the_line() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
        let skin=GameSkin::load(&root).unwrap();
        assert_eq!(skin.gauge_rainbow.len(),12);
        let unlit=skin.gauge_taiko_sprite_commands(79.9,[0;4],1.0)[3].unwrap();
        let lit=skin.gauge_taiko_sprite_commands(80.0,[0;4],1.0)[3].unwrap();
        assert_eq!(unlit.source.1,unlit.source.3);
        assert_eq!(lit.source.1,0);
        let collect=|gauge,time| { let mut commands=Vec::new();
            assert!(skin.visit_gauge_fill_sprites(gauge,time,1.0,|draw| {commands.push(draw);true})); commands };
        assert!(collect(99.9,24.0).iter().all(|draw|draw.texture!=GameplaySpriteTexture::GaugeRainbow));
        for (time,index,next,alpha) in [(0.0,0,1,0.0),(24.0,0,1,124.0/255.0),(50.0,1,2,0.0),(599.0,11,0,1.0)] {
            let draws=collect(100.0,time);
            let rainbow=draws.iter().filter(|draw|draw.texture==GameplaySpriteTexture::GaugeRainbow).collect::<Vec<_>>();
            assert_eq!(rainbow.len(),2);
            assert_eq!(rainbow[0].dynamic_texture_index,Some(index));
            assert_eq!(rainbow[1].dynamic_texture_index,Some(next));
            assert!((rainbow[1].opacity-alpha).abs()<0.001);
            assert_eq!(draws.last().unwrap().texture,GameplaySpriteTexture::GaugeLine);
            let mut pixels=vec![0;1280*720];
            for draw in draws { assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels,1280,720),draw)); }
            assert!(pixels.iter().any(|&p|p!=0));
        }
    }

    #[test]
    fn bundled_lane_frames_cover_flash_edges_without_invented_edge_strips() {
        let assets=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets");
        for name in ["skins/jpn-nijiiro","open-taiko"] {
            let skin=GameSkin::load(&assets.join(name)).unwrap();
            if name == "skins/jpn-nijiiro" {
                // CSkin.cs 720p defaults: main ends at the frame's opaque row.
                assert_eq!(skin.lane_pos.1, 192.0);
                assert_eq!(skin.lane_sub_pos.1, 326.0);
                assert_eq!(skin.lane_pos.1 + skin.lane.as_ref().unwrap().height as f32, skin.taiko_frame_pos.1 + 186.0);
            }
            let border=skin.taiko_frame.as_ref().unwrap();
            let (x,y)=(0..border.height).flat_map(|y|(0..border.width).map(move |x|(x,y)))
                .find(|&(x,y)| border.pixels[y*border.width+x]>>24==255).unwrap();
            let mut commands=Vec::new();
            assert!(skin.visit_lane_underlay_sprites(false,0.0,[255,0,0],1.0,3,
                |command| {commands.push(command);true}));
            let red=commands.iter().position(|command|command.texture==GameplaySpriteTexture::LaneFlashRed).unwrap();
            let frame=commands.iter().position(|command|command.texture==GameplaySpriteTexture::LaneFrame).unwrap();
            assert!(red<frame);
            let width=skin.resolution.0 as usize;
            let height=skin.resolution.1 as usize;
            let mut pixels=vec![0xFF304050;width*height];
            for command in commands { assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut pixels,width,height),command)); }
            let px=skin.taiko_frame_pos.0 as usize+x;
            let py=skin.taiko_frame_pos.1 as usize+y;
            assert_eq!(pixels[py*width+px],border.pixels[y*border.width+x],"{name}: flash tinted the opaque frame");
            let mut edges = Vec::new();
            skin.visit_lane_frame_sprites(1.0, 3, |command| { edges.push(command.texture); true });
            assert!(!edges.contains(&GameplaySpriteTexture::LaneMainEdge));
            assert!(!edges.contains(&GameplaySpriteTexture::LaneSubEdge));
        }
    }

    #[test]
    fn original_kusudama_gpu_sprite_replay_matches_opaque_cpu_frame() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko");
        let mut skin = GameSkin::load(&root).unwrap();
        let before = skin.background_sprite_assets.len();
        skin.prepare_kusudama_sprite_assets(&root);
        assert_eq!(skin.background_sprite_assets.len() - before, 11);
        assert!(skin.background_sprite_assets[before..].iter().all(|asset| asset.texture.is_none()));
        for (note_id, start_time_ms, now_ms, outcome) in [
            (1, 0.0, 200.0, None),
            (1, 0.0, 600.0, None),
            (1, 0.0, 900.0, Some((true, 700.0))),
            (2, 2000.0, 2400.0, Some((false, 2200.0))),
        ] {
            let cue = Some(tja_render::KusudamaDraw { note_id, start_time_ms, now_ms, outcome });
            let mut cpu = vec![0xFF30_3030; 1280*720];
            skin.draw_kusudama_script(&mut Frame::new(&mut cpu,1280,720), cue, 2.0/3.0, 80.0, true, 180.0);
            let mut commands = Vec::new();
            assert!(skin.visit_kusudama_sprites(cue, 2.0/3.0, 80.0, true, 180.0,
                |command| { commands.push(command); true }));
            assert!(!commands.is_empty());
            let mut gpu = vec![0xFF30_3030;1280*720];
            for command in commands {
                assert_eq!(command.texture, GameplaySpriteTexture::KusudamaLua);
                assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut gpu,1280,720), command));
            }
            assert!(cpu == gpu, "opaque host replay differs at {now_ms}ms");
        }
    }

    fn cell_sheet(columns: usize, rows: usize, cell: usize) -> Texture {
        let mut pixels = vec![0; columns * rows * cell * cell];
        for row in 0..rows {
            for column in 0..columns {
                let color = 0xFF00_0000 | (((column + 1) as u32) << 8) | ((row + 1) as u32);
                for y in 0..cell {
                    for x in 0..cell {
                        pixels[(row * cell + y) * columns * cell + column * cell + x] = color;
                    }
                }
            }
        }
        Texture::from_argb(columns * cell, rows * cell, pixels)
    }

    fn pixel(frame: &Frame<'_>, x: usize, y: usize) -> u32 {
        frame.pixels[y * frame.width + x]
    }

    #[test]
    fn roll_sprites_draw_head_body_tail_horizontally() {
        let texture = cell_sheet(13, 4, 4);
        let mut pixels = vec![0; 32 * 12];
        let mut frame = Frame::new(&mut pixels, 32, 12);
        assert!(draw_roll_sprites(
            &mut frame,
            &texture,
            roll_columns(NoteType::Roll).unwrap(),
            4,
            4,
            2,
            (2.0, 2.0),
            (14.0, 2.0),
            1.0,
        ));
        assert_eq!(pixel(&frame, 3, 3), 0xFF00_0603); // head, col 5, row 2
        assert_eq!(pixel(&frame, 10, 3), 0xFF00_0701); // body, col 6, row 0
        assert_eq!(pixel(&frame, 18, 3), 0xFF00_0803); // tail, col 7, row 2
    }

    #[test]
    fn roll_anchors_match_opentaiko_integer_rounding() {
        assert_eq!(
            opentaiko_roll_body_center((3.0, 4.0), (14.0, 7.0), (4.0, 4.0)),
            (10.0, 7.0)
        );
        assert_eq!(
            opentaiko_roll_tail_center((14.0, 7.0), (4.0, 4.0), 0.0),
            (18.0, 9.0)
        );
        assert_eq!(
            opentaiko_roll_tail_center((14.0, 7.0), (4.0, 4.0), -45.0),
            (17.0, 10.0)
        );
    }

    #[test]
    fn roll_body_mirrors_source_like_opentaiko_flip_x() {
        let cell = 4;
        let mut pixels = Vec::with_capacity(cell * cell);
        for y in 0..cell {
            for x in 0..cell {
                pixels.push(0xFF00_0000 | (((x + 1) as u32) << 16) | (((y + 1) as u32) << 8));
            }
        }
        let texture = Texture::from_argb(cell, cell, pixels);
        let mut output = vec![0; 16 * 12];
        let mut frame = Frame::new(&mut output, 16, 12);
        assert!(draw_roll_cell_rotated(
            &mut frame,
            &texture,
            0,
            0,
            cell,
            cell,
            (8.0, 6.0),
            (8.0, 4.0),
            0.0,
            true,
        ));
        assert_eq!(pixel(&frame, 4, 6), 0xFF04_0300);
        assert_eq!(pixel(&frame, 11, 6), 0xFF01_0300);
    }

    #[test]
    fn roll_tail_uses_the_angled_endpoint_transform() {
        let texture = cell_sheet(13, 4, 4);
        let mut pixels = vec![0; 40 * 28];
        let mut frame = Frame::new(&mut pixels, 40, 28);
        assert!(draw_roll_sprites(
            &mut frame,
            &texture,
            roll_columns(NoteType::Roll).unwrap(),
            4,
            4,
            1,
            (4.0, 4.0),
            (16.0, 12.0),
            1.0,
        ));
        assert_eq!(pixel(&frame, 5, 5), 0xFF00_0602); // head frame
        assert_eq!(pixel(&frame, 12, 10), 0xFF00_0701); // rotated body center
        assert_eq!(pixel(&frame, 20, 15), 0xFF00_0802);
    }

    #[test]
    fn background_clock_keeps_elapsed_time_after_stalls_without_rewinding_its_epoch() {
        let mut last = None;
        assert_eq!(background_delta_seconds(1000.0, &mut last), 0.0);
        assert_eq!(background_delta_seconds(1350.0, &mut last), 0.35);
        assert_eq!(background_delta_seconds(1300.0, &mut last), 0.0);
        assert_eq!(last, Some(1350.0));
        assert_eq!(background_delta_seconds(f64::NAN, &mut last), 0.0);
        assert_eq!(background_delta_seconds(f64::INFINITY, &mut last), 0.0);
        assert_eq!(last, Some(1350.0));
        assert_eq!(background_delta_seconds(1400.0, &mut last), 0.05);
    }

    #[test]
    fn balloon_and_kusudama_draw_two_cell_sources() {
        let notes = cell_sheet(13, 4, 4);
        let kusu = cell_sheet(2, 4, 4);
        let mut pixels = vec![0; 24 * 12];
        let mut frame = Frame::new(&mut pixels, 24, 12);
        assert!(draw_roll_cell(
            &mut frame, &notes, 11, 1, 4, 4, 2, 2.0, 2.0, 1.0
        ));
        assert_eq!(pixel(&frame, 2, 2), 0xFF00_0C02);
        assert_eq!(pixel(&frame, 9, 2), 0xFF00_0D02);

        assert!(draw_roll_cell(
            &mut frame, &kusu, 0, 3, 4, 4, 2, 12.0, 2.0, 1.0
        ));
        assert_eq!(pixel(&frame, 12, 2), 0xFF00_0104);
        assert_eq!(pixel(&frame, 19, 2), 0xFF00_0204);
    }

    #[test]
    fn fuse_roll_uses_zero_based_three_cell_strip() {
        let texture = cell_sheet(3, 4, 4);
        let mut pixels = vec![0; 32 * 12];
        let mut frame = Frame::new(&mut pixels, 32, 12);
        assert!(draw_roll_sprites(
            &mut frame,
            &texture,
            roll_columns(NoteType::FuseRoll).unwrap(),
            4,
            4,
            2,
            (2.0, 2.0),
            (14.0, 2.0),
            1.0,
        ));
        assert_eq!(pixel(&frame, 3, 3), 0xFF00_0103);
        assert_eq!(pixel(&frame, 10, 3), 0xFF00_0201);
        assert_eq!(pixel(&frame, 18, 3), 0xFF00_0303);
    }

    #[test]
    fn note_columns_match_notes_manager() {
        assert_eq!(note_column(NoteType::Don), 1);
        assert_eq!(note_column(NoteType::Kat), 2);
        assert_eq!(note_column(NoteType::DonBig), 3);
        assert_eq!(note_column(NoteType::KatBig), 4);
        assert_eq!(note_column(NoteType::Roll), 5);
        assert_eq!(note_column(NoteType::Balloon), 11);
        assert_eq!(note_column(NoteType::Mine), 0);
        assert_eq!(note_column(NoteType::Kadon), 0);
        assert_eq!(note_column(NoteType::Adlib), 0);
        assert_eq!(note_column(NoteType::Kusudama), 0);
    }

    #[test]
    fn judge_popup_uses_reference_timing() {
        let (start_move, start_opacity) = judge_animation_values(0.0);
        assert!((start_move + 1.0).abs() < f32::EPSILON);
        assert_eq!(start_opacity, 1.0);

        let (fade_start_move, fade_start_opacity) = judge_animation_values(360.0);
        assert!(fade_start_move < 0.0);
        assert_eq!(fade_start_opacity, 1.0);

        let (end_move, end_opacity) = judge_animation_values(410.0);
        assert!(end_move.abs() < f32::EPSILON);
        assert_eq!(end_opacity, 0.0);
    }

    #[test]
    fn queued_judgements_keep_all_five_rows_jpos_and_integer_counter_opacity() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin=GameSkin::load(&root).unwrap();
        skin.format=crate::config::SkinFormat::Current;
        skin.judge=Some(Texture::solid(5,35,0xFFFFFFFF));
        skin.judge_pos=(100.0,200.0);
        skin.judge_move=(10.0,20.0);
        let mut scene=tja_render::SceneState::empty();
        scene.judge_position_offset=(40.0,-5.0);
        scene.judge_popups=(0..5).map(|row|tja_render::JudgePopupDraw {row,elapsed_ms:361.9}).collect();
        let mut commands=Vec::new();
        assert!(skin.visit_judgement_sprites(&scene,Some((2,0.0)),0.5,|command|{commands.push(command);true}));
        assert_eq!(commands.len(),5,"queued judges replace the latest-only compatibility field");
        let progress=361.0f32/410.0;
        let offset=-(1.0-progress).powi(3);
        for (row,command) in commands.iter().enumerate() {
            assert_eq!(command.source,(0,row*7,5,7));
            assert_eq!(command.opacity,249.0/255.0);
            assert!((command.destination.0-(140.0+10.0*offset)*0.5).abs()<0.00001);
            assert!((command.destination.1-(195.0+20.0*offset)*0.5).abs()<0.00001);
        }
        assert!(!skin.visit_judgement_sprites(&scene,None,1.0,|_|false));
        skin.format=crate::config::SkinFormat::OpenTaiko05;
        let mut count=0;
        assert!(skin.visit_judgement_sprites(&scene,None,1.0,|_|{count+=1;true}));
        assert_eq!(count,4,"a legacy sheet without mine art does not disable hardware rendering");
    }

    #[test]
    fn senote_rows_match_open_taiko_defaults() {
        assert_eq!(
            senote_source(NoteType::Don, None),
            Some((SenoteSheet::Main, 0))
        );
        assert_eq!(
            senote_source(NoteType::Kat, None),
            Some((SenoteSheet::Main, 3))
        );
        assert_eq!(
            senote_source(NoteType::Don, Some(2)),
            Some((SenoteSheet::Main, 2))
        );
        assert_eq!(
            senote_source(NoteType::Kadon, None),
            Some((SenoteSheet::Extension, 0))
        );
        assert_eq!(
            senote_source(NoteType::Mine, None),
            Some((SenoteSheet::Extension, 1))
        );
        assert_eq!(
            senote_source(NoteType::FuseRoll, None),
            Some((SenoteSheet::Extension, 2))
        );
        assert_eq!(
            senote_source(NoteType::Kusudama, None),
            Some((SenoteSheet::Extension, 3))
        );
        assert_eq!(senote_source(NoteType::Adlib, None), None);
    }

    #[test]
    fn gogo_lane_reveal_matches_reference_steps() {
        assert_eq!(gogo_lane_reveal(0.0), (0.2, 54.0));
        assert_eq!(gogo_lane_reveal(90.0), (0.4, 40.0));
        assert_eq!(gogo_lane_reveal(108.0), (0.6, 26.0));
        assert_eq!(gogo_lane_reveal(126.0), (0.8, 13.0));
        assert_eq!(gogo_lane_reveal(324.0), (1.0, 0.0));
    }

    #[test]
    fn gogo_lane_entry_offset_is_not_rescaled_by_the_artwork_height() {
        let mut skin = GameSkin::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko")).unwrap();
        for height in [130, 195, 260] {
            skin.lane_gogo = Some(Texture::solid(2, height, 0xFFFFFFFF));
            skin.lane = Some(Texture::solid(2, height, 0xFF000000));
            skin.visit_lane_underlay_sprites(true, 0.0, [0; 3], 0.5, 3, |draw| {
                if draw.texture == GameplaySpriteTexture::GogoLane {
                    assert_eq!(draw.destination.1, (skin.lane_pos.1 + 54.0) * 0.5);
                }
                true
            });
        }
    }

    #[test]
    fn gogo_character_entry_starts_at_frame_zero_after_a_long_normal_frame() {
        let mut skin = GameSkin::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro")).unwrap();
        let mut pixels = vec![0; 1280 * 720];
        skin.draw_game_chara_with_max(&mut Frame::new(&mut pixels, 1280, 720), 1.0, 0.0, 120.0, false, false, false);
        skin.draw_game_chara_with_max(&mut Frame::new(&mut pixels, 1280, 720), 1.0, 1500.0, 120.0, false, true, false);
        assert_eq!(skin.chara.as_ref().unwrap().gogo_intro.unwrap().0, 0.0);
    }

    #[test]
    fn note_animation_rows_follow_open_taiko_combo_thresholds() {
        assert_eq!(note_animation_row(true, 4, 49, 1, None), 0);
        assert_eq!(note_animation_row(true, 4, 50, 1, Some(663.0)), 0);
        assert_eq!(note_animation_row(true, 4, 50, 1, Some(664.0)), 1);
        assert_eq!(note_animation_row(true, 4, 50, 2, Some(700.0)), 0);
        assert_eq!(note_animation_row(true, 4, 150, 1, None), 1);
        assert_eq!(note_animation_row(true, 4, 150, 2, None), 0);
        assert_eq!(note_animation_row(true, 4, 300, 3, Some(663.0)), 1);
        assert_eq!(note_animation_row(true, 4, 300, 3, Some(664.0)), 2);
        assert_eq!(note_animation_row(false, 4, 300, 3, Some(900.0)), 0);
    }
}

#[cfg(test)]
mod local_probe {
    #[test]
    fn training_number_cells_match_pocket_sprite_sheets() {
        let root=std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
        let config=super::SkinConfig::load(root).unwrap();
        for (name,default) in [("BigNumber",20),("SmallNumber",17)] {
            let file=std::fs::File::open(root.join(format!("Graphics/5_Game/19_Training/{name}.png"))).unwrap();
            let reader=png::Decoder::new(file).read_info().unwrap();
            let cell=config.int2(&format!("Game_Training_{name}_Width"),default);
            assert_eq!(reader.info().width,cell as u32*10,"{name}: prevent neighbouring digits from entering the crop");
        }
    }
    #[test]
    fn training_background_moves_under_retained_foreground_at_fixed_song_time() {
        let root=std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
        let mut skin=super::GameSkin::load(root).unwrap();
        skin.activate_training(root);
        skin.background_up_1st=Some(tja_render::Texture::from_argb(2,1,vec![0xffff0000,0xff0000ff]));
        skin.training_background.as_mut().unwrap().up_y=0.0;
        let layout=tja_render::GameplayLayout::default();
        let mut first=vec![0;1280*720];let mut second=first.clone();
        skin.training_background_ms=Some(0.0);
        skin.draw_gameplay_static(&mut super::Frame::new(&mut first,1280,720),&layout,0xff000000,1.0,2000.0,0.0,false,120.0,false,"","",3,false);
        skin.training_background_ms=Some(16.0);
        skin.draw_gameplay_static(&mut super::Frame::new(&mut second,1280,720),&layout,0xff000000,1.0,2000.0,0.0,false,120.0,false,"","",3,false);
        assert_ne!(first[0],second[0],"cached foreground must not freeze paused background");
    }
    #[test]
    fn training_background_keeps_skin_title_and_matches_cpu_gpu_layers() {
        for name in ["open-taiko","skins/pocket-simple"] {
            let root=std::path::Path::new("../../app/src/main/assets").join(name);
            let mut skin=super::GameSkin::load(&root).unwrap();
            let title=(skin.music_name_pos,skin.music_name_max_width);
            skin.activate_training(&root);
            assert_eq!((skin.music_name_pos,skin.music_name_max_width),title,"training must not reposition the song title");
            let layout=skin.training_background.unwrap();
            let writer=skin.static_gameplay_background_sprite_writer().unwrap();
            let paths=skin.background_sprite_asset_paths().map(str::to_owned).collect::<Vec<_>>();
            for now in [0.0,16.0,1000.0] {
                let mut draws=Vec::new();assert!(writer.write(0.5,now,|d|{draws.push(d);true}));
                let path=|d:&super::GameplaySpriteDraw|paths[d.dynamic_texture_index.unwrap() as usize].as_str();
                let up=draws.iter().filter(|d|path(d).ends_with("19_Training/Background_Up.png")).collect::<Vec<_>>();
                assert!(!up.is_empty());assert!(up.iter().all(|d|d.destination.1==layout.up_y*0.5),"no vertical tiling");
                for (filename,position) in [("Down.png",layout.down)] {
                    let draw=draws.iter().find(|d|path(d).ends_with(&format!("19_Training/{filename}"))).unwrap();
                    assert_eq!((draw.destination.0,draw.destination.1),(position.0*0.5,position.1*0.5));
                }
                assert!(!draws.iter().any(|d|path(d).ends_with("19_Training/BigTaiko.png")),"no static Play/Pause guide");
                let w=(skin.resolution.0*0.5) as usize;let h=(skin.resolution.1*0.5) as usize;
                let mut cpu=vec![0;w*h];let mut gpu=cpu.clone();
                skin.draw_static_game_background(&mut super::Frame::new(&mut cpu,w,h),0,0.5,now);
                for draw in draws {assert!(skin.draw_gameplay_sprite(&mut super::Frame::new(&mut gpu,w,h),draw));}
                assert_eq!(cpu,gpu,"{name}: background CPU/GPU parity at {now}");
            }
            skin.background_up_1st=None;skin.static_background_sprite_slots[0]=None;
            let mut count=0;assert!(skin.static_gameplay_background_sprite_writer().unwrap().write(1.0,0.0,|_|{count+=1;true}));
            assert_eq!(count,1,"missing upper image must not suppress Down");
        }
    }

    #[test]
    fn game_panel_keeps_title_height_and_centers_box_font_at_skin_coordinates() {
        fn bounds(pixels: &[u32], width: usize) -> (usize, usize, usize, usize) {
            let visible: Vec<_> = pixels.iter().enumerate().filter(|(_, p)| **p >> 24 != 0)
                .map(|(i, _)| (i % width, i / width)).collect();
            assert!(!visible.is_empty());
            (visible.iter().map(|p|p.0).min().unwrap(), visible.iter().map(|p|p.1).min().unwrap(),
             visible.iter().map(|p|p.0).max().unwrap(), visible.iter().map(|p|p.1).max().unwrap())
        }
        for name in ["open-taiko", "skins/pocket-simple", "skins/jpn-nijiiro"] {
            let root = std::path::Path::new("../../app/src/main/assets").join(name);
            let mut skin = super::GameSkin::load(&root).unwrap();
            let config = super::SkinConfig::load(&root).unwrap();
            let fonts = super::SkinFonts::load(&root, &config);
            assert_eq!(skin.genre_font.as_ref().unwrap().name(), fonts.boxed.as_ref().unwrap().name());
            for gs in [1.0, 0.75] {
                skin.music_name_pos = (900.0, 20.0);
                skin.music_name_max_width = 220.0;
                let mut short = vec![0; 1000 * 240];
                let mut long = short.clone();
                skin.draw_game_panel_labels(&mut super::Frame::new(&mut short,1000,240), "HHH", "", gs);
                skin.draw_game_panel_labels(&mut super::Frame::new(&mut long,1000,240), &"H".repeat(60), "", gs);
                let a = bounds(&short,1000); let b = bounds(&long,1000);
                assert_eq!((a.1,a.3),(b.1,b.3), "{name}: width fitting must keep glyph height");
                assert!(b.2-b.0 <= (220.0*gs) as usize, "{name}: maximum title width");
                assert!(a.2 < (900.0*gs) as usize && b.2 < (900.0*gs) as usize);
                assert!(a.1 < (45.0*gs) as usize, "{name}: final texture has no top padding");

                // Isolate the text from its panel image and from the main font.
                skin.genre_template = Some(tja_render::Texture::from_argb(1,1,vec![0]));
                skin.genre_pos = (500.0, 100.0);
                skin.genre_text_offset = (0.0, 0.0);
                let main = skin.title_font.take();
                let mut genre = vec![0;1000*240];
                skin.draw_game_panel_labels(&mut super::Frame::new(&mut genre,1000,240), "", "アニメ", gs);
                let g = bounds(&genre,1000);
                assert!((g.1+g.3) as f32/2.0 < 100.0*gs,
                    "{name}: bottom padding participates in texture centering: {g:?}");
                assert!(((g.0+g.2) as f32/2.0-500.0*gs).abs()<5.0*gs,
                    "{name}: genre horizontal center");
                skin.title_font = main;
            }
        }
    }

    #[test]
    fn yuberz_skin_keeps_hardware_hud_with_optional_combo_huge_missing() {
        let skin = super::GameSkin::load(std::path::Path::new(
            "../../app/src/main/assets/skins/yuberz-opentaiko",
        ))
        .unwrap();

        assert!(skin.combo_huge.is_none());
        assert!(skin.hardware_gameplay_hud_sprites_supported());
    }

    #[test]
    fn missing_genre_has_no_panel_and_nijiiro_big_flight_keeps_the_original_cell() {
        let root = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut skin = super::GameSkin::load(root).unwrap();
        assert!(skin.title_font.is_some() && skin.genre_template.is_some());
        let mut pixels = vec![0; 1280 * 720];
        for genre in ["", "  \t"] {
            skin.draw_game_panel_labels(&mut super::Frame::new(&mut pixels,1280,720), "", genre, 1.0);
            assert!(pixels.iter().all(|&pixel| pixel == 0));
        }
        skin.draw_game_panel_labels(&mut super::Frame::new(&mut pixels,1280,720), "", "アニメ", 1.0);
        assert!(pixels.iter().any(|&pixel| pixel != 0));
        for column in [3,4] {
            let draw = skin.flying_note_sprite(280.0,column,1.0).unwrap();
            assert_eq!(draw.source,(column * 130,390,130,130));
            assert_eq!((draw.destination.2,draw.destination.3),(130.0,130.0));
        }
        assert_eq!(skin.judge_frame_sprite(0.0,0.0,1.0,0.0,(0.0,0.0)).unwrap().blend_mode,
            tja_render::BlendMode::Add);
    }

    #[test]
    fn bar_and_judge_frame_use_raster_coordinates_once_at_every_density() {
        let skin =
            super::GameSkin::load(std::path::Path::new("../../app/src/main/assets/open-taiko"))
                .unwrap();
        let bar = skin.bar.as_ref().unwrap();
        for gs in [0.25, 1.0 / 3.0, 0.5, 0.75, 1.0] {
            let x = 523.0 * gs;
            let y = 286.0 * gs;
            let velocity = (-720.0 * gs, 30.0 * gs);
            let command = skin.bar_sprite_command(x, y, gs, 1000.0, velocity).unwrap();
            let offset = (195i64 - bar.width as i64) / 2;
            assert_eq!(command.destination.0, x + offset as f32 * gs);
            assert_eq!(command.destination.1, y);
            assert_eq!(command.destination.2, bar.width as f32 * gs);
            assert_eq!(command.velocity, velocity);
            let judge = skin
                .judge_frame_sprite(x, y, gs, 1000.0, (0.0, 0.0))
                .unwrap();
            assert_eq!(judge.destination, (x, y, 195.0 * gs, 195.0 * gs));
            assert_eq!(judge.source, (0, 0, 195, 195));

            let width = (1920.0 * gs) as usize;
            let height = (1080.0 * gs) as usize;
            let mut actual = vec![0; width * height];
            let mut expected = vec![0; width * height];
            let mut frame = super::Frame::new(&mut actual, width, height);
            skin.draw_bar(&mut frame, x, y, gs);
            skin.draw_judge_frame(&mut frame, x, y, gs);
            let mut reference = super::Frame::new(&mut expected, width, height);
            bar.blit(
                &mut reference,
                0,
                0,
                bar.width,
                195.min(bar.height),
                x + offset as f32 * gs,
                y,
                bar.width as f32 * gs,
                195.min(bar.height) as f32 * gs,
            );
            skin.notes
                .blit_with_opacity_tint_blend(&mut reference, 0, 0, 195, 195, x, y,
                    195.0 * gs, 195.0 * gs, 1.0, None, tja_render::BlendMode::Add);
            assert_eq!(actual, expected, "OpenTaiko origin at scale {gs}");
        }
    }
    use super::*;

    #[test]
    fn special_note_visual_fixture_parses_each_open_taiko_kind() {
        let song = tja_core::parse_with(
            include_str!("../testdata/visual_special_notes.tja"),
            tja_core::ParseOptions::new("special-note-visual-test.tja"),
        )
        .expect("special-note fixture parses");
        assert_eq!(
            song.courses[0]
                .notes
                .iter()
                .map(|note| note.kind)
                .collect::<Vec<_>>(),
            vec![
                NoteType::Don,
                NoteType::Kat,
                NoteType::DonBig,
                NoteType::KatBig,
                NoteType::Kadon,
                NoteType::Mine,
                NoteType::Adlib,
                NoteType::Kusudama
            ]
        );
    }

    #[test]
    fn long_roll_span_fixture_covers_the_stretched_body_path() {
        let song = tja_core::parse_with(
            include_str!("../testdata/long_roll_span.tja"),
            tja_core::ParseOptions::new("long_roll_span.tja"),
        )
        .expect("long-roll fixture parses");
        let roll = song.courses[0]
            .notes
            .iter()
            .find(|note| note.kind == NoteType::Roll)
            .expect("long-roll fixture has a roll head");
        assert_eq!(roll.time_ms, 0.0);
        assert_eq!(roll.end_time_ms, 8000.0);
    }

    #[test]
    fn loads_bundled_skin_when_present() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            println!("skip: no bundled skin");
            return;
        }
        match GameSkin::load(dir) {
            Ok(s) => {
                println!(
                    "skin ok: notes={}x{} cell={}x{} res={:?}",
                    s.notes.width, s.notes.height, s.notes_cell_w, s.notes_cell_h, s.resolution
                );
                assert!(s.combo.is_some(), "bundled skin must include Combo.png");
                assert!(s.soul.is_some(), "bundled skin must include Soul.png");
                assert!(s.kusu.is_some(), "bundled skin must include Kusu.png");
                assert!(s.mine.is_some(), "bundled skin must include Mine.png");
                assert!(s.swap.is_some(), "bundled skin must include Swap.png");
                assert!(s.adlib.is_some(), "bundled skin must include Adlib.png");
                assert!(
                    s.fuse_roll.is_some(),
                    "bundled skin must include FuseRoll.png"
                );
                assert!(
                    s.gauge_base.is_some(),
                    "bundled skin must include 1P_Base.png"
                );
                assert!(s.gauge.is_some(), "bundled skin must include 1P.png");
                assert!(
                    s.hardware_gameplay_hud_sprites_supported(),
                    "bundled skin must include every Android gameplay HUD sheet"
                );
                assert!(
                    s.judge_meter.is_some(),
                    "bundled skin must include Judge_Meter.png"
                );
                assert!(
                    s.result_number.is_some(),
                    "bundled skin must include 6_Result/Number.png"
                );
                assert!(s.auto_icon.is_some(), "bundled skin must include Auto.png");
                assert!(
                    s.chip_effect.is_some(),
                    "bundled skin must include ChipEffect.png"
                );
                assert!(
                    s.soul_explosion.is_some(),
                    "bundled skin must include 1P_Explosion.png"
                );
                assert!(
                    s.score_add.is_some(),
                    "bundled skin must include Score_1P.png"
                );
                assert!(
                    s.course_symbols.iter().all(Option::is_some),
                    "bundled skin must include gameplay course symbols"
                );
                assert!(
                    s.course_symbol_backs.iter().all(Option::is_some),
                    "bundled skin must include gameplay course symbol backdrops"
                );
                assert!(
                    s.senotes_extension.is_some(),
                    "bundled skin must include SENotes_Extension.png"
                );
                assert_eq!(s.lane_pos, (499.0, 287.0));
                assert_eq!(s.lane_sub_pos, (499.0, 488.0));
                assert!(s.notes_animated, "bundled skin enables note animation");
                let mut pixels = vec![0u32; 640 * 360];
                let mut frame = Frame::new(&mut pixels, 640, 360);
                assert!(s.draw_combo(&mut frame, 173, 1.0 / 3.0, ComboAnimationFrame::default(), 2));
                assert!(pixels.iter().any(|pixel| *pixel != 0));
                let mut effect_pixels = vec![0u32; 640 * 360];
                let mut effect_frame = Frame::new(&mut effect_pixels, 640, 360);
                assert!(s.draw_hit_effect(&mut effect_frame, 350.0, 1, 1.0 / 3.0));
                assert!(!s.draw_hit_effect(&mut effect_frame, 409.0, 1, 1.0 / 3.0));
            }
            Err(e) => panic!("skin load failed: {e}"),
        }
    }

    #[test]
    fn gauge_taiko_hardware_commands_match_software_pixels() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            println!("skip: no bundled skin");
            return;
        }
        let skin = GameSkin::load(dir).expect("bundled gameplay skin loads");
        assert!(skin.hardware_gameplay_hud_sprites_supported());
        assert_eq!(GameplaySpriteTexture::GaugeBase as u8, 6);
        assert_eq!(GameplaySpriteTexture::GaugeFill as u8, 7);
        assert_eq!(GameplaySpriteTexture::GaugeClear as u8, 8);
        assert_eq!(GameplaySpriteTexture::GaugeSoul as u8, 9);
        assert_eq!(GameplaySpriteTexture::TaikoDonFlash as u8, 10);
        assert_eq!(GameplaySpriteTexture::TaikoKaFlash as u8, 11);

        let gauge = 67.5;
        let gs = 0.25;
        for pads in [
            [8, 0, 0, 0],
            [0, 8, 0, 0],
            [0, 0, 8, 0],
            [0, 0, 0, 8],
            [8, 0, 3, 0],
        ] {
            let mut software = vec![0; 480 * 270];
            {
                let mut frame = Frame::new(&mut software, 480, 270);
                skin.draw_gauge(&mut frame, gauge, gs);
                skin.draw_game_gauge_labels(&mut frame, gauge, gs);
                assert!(skin.draw_taiko_flash(&mut frame, pads, gs));
            }

            let mut hardware = vec![0; 480 * 270];
            {
                let mut frame = Frame::new(&mut hardware, 480, 270);
                for command in skin
                    .gauge_taiko_sprite_commands(gauge, pads, gs)
                    .into_iter()
                    .flatten()
                {
                    assert!(skin.draw_gameplay_sprite(&mut frame, command));
                }
            }
            assert_eq!(hardware, software, "pads={pads:?}");
        }
    }

    #[test]
    fn normal_combo_odd_padding_uses_reference_integer_halves() {
        let mut skin=super::GameSkin::load(std::path::Path::new("../../app/src/main/assets/skins/pocket-simple")).unwrap();
        skin.combo_padding=(51.,45.,37.);
        for value in [12,1234,123456] {
            let mut draws=Vec::new();
            assert!(skin.visit_combo_sprites(value,1.,ComboAnimationFrame::default(),2,|d|{draws.push(d);true}));
            let digit=draws.iter().find(|d|matches!(d.texture,super::GameplaySpriteTexture::Combo|super::GameplaySpriteTexture::ComboMidium|super::GameplaySpriteTexture::ComboBig|super::GameplaySpriteTexture::ComboHuge)).unwrap();
            let expected=match value {12=>skin.combo_pos.0+25.,1234=>skin.combo_ex4_pos.0+18.+37.,_=>skin.combo_ex4_pos.0+18.+74.};
            assert_eq!(digit.destination.0+digit.destination.2/2.,expected);
        }
    }
    #[test]
    fn combo_sheets_switch_at_50_and_300_and_long_numbers_keep_reference_height() {
        let dir = std::path::Path::new("../../app/src/main/assets/skins/pocket-simple");
        let mut skin = GameSkin::load(dir).unwrap();
        skin.combo_midium = Some(Texture::solid(400, 48, 0xFFFF0000));
        skin.combo_huge = Some(Texture::solid(400, 48, 0xFF00FF00));
        skin.combo_scale[2] = 0.7;
        skin.combo_ex4_pos.1 = 900.0;
        for (combo, expected) in [
            (49, GameplaySpriteTexture::Combo),
            (50, GameplaySpriteTexture::ComboMidium),
            (99, GameplaySpriteTexture::ComboMidium),
            (100, GameplaySpriteTexture::ComboBig),
            (299, GameplaySpriteTexture::ComboBig),
            (300, GameplaySpriteTexture::ComboHuge),
            (999, GameplaySpriteTexture::ComboHuge),
            (1000, GameplaySpriteTexture::ComboHuge),
        ] {
            let mut draws = Vec::new();
            assert!(skin.visit_combo_sprites(combo, 1.0, ComboAnimationFrame::default(), 2, |draw| { draws.push(draw); true }));
            let digit = draws.iter().find(|draw| matches!(draw.texture,
                GameplaySpriteTexture::Combo | GameplaySpriteTexture::ComboBig |
                GameplaySpriteTexture::ComboMidium | GameplaySpriteTexture::ComboHuge)).unwrap();
            assert_eq!(digit.texture, expected, "combo {combo}");
            if combo >= 1000 {
                assert!((digit.destination.2 - 28.0).abs() < 0.001);
                assert_eq!(digit.destination.3, 48.0, "height is independent of X compression");
                assert_eq!(digit.destination.1 + digit.destination.3, skin.combo_ex_pos.1);
            }
        }
    }

    #[test]
    fn combo_sparkle_windows_size_and_draw_order_match_the_source() {
        let mut skin = GameSkin::load(std::path::Path::new("../../app/src/main/assets/skins/pocket-simple")).unwrap();
        skin.combo_effect = Some(Texture::solid(5, 7, 0xFFFFFFFF));
        skin.combo_scale[0] = 0.5;
        for (tick, per_digit) in [(0,1),(8,2),(12,2),(13,1),(16,1),(17,2),(22,2),(23,1),(31,1),(32,0),(35,0)] {
            let mut draws = Vec::new();
            assert!(skin.visit_combo_sprites(50, 1.0, ComboAnimationFrame { bounce_tick: 12, effect_tick: tick }, 2,
                |draw| { draws.push(draw); true }));
            assert_eq!(draws[0].texture, GameplaySpriteTexture::ComboText);
            let effects = draws.iter().filter(|draw| draw.texture == GameplaySpriteTexture::ComboEffect).collect::<Vec<_>>();
            assert_eq!(effects.len(), per_digit * 2, "sparkle tick {tick}");
            if tick == 8 { assert_eq!(effects[1].destination.1, skin.combo_ex_pos.1-14.0, "source sparkles use combo_ex_y and truncate toward zero"); }
            if tick == 17 { assert_eq!(effects[1].destination.1, skin.combo_ex_pos.1-19.0, "left sparkle uses the source expression"); }
            for effect in effects { assert_eq!((effect.destination.2,effect.destination.3), (5.0,7.0)); }
            if tick == 0 {
                assert_eq!(draws.iter().map(|draw| draw.texture).collect::<Vec<_>>(),
                    vec![GameplaySpriteTexture::ComboText, GameplaySpriteTexture::Combo, GameplaySpriteTexture::ComboEffect,
                         GameplaySpriteTexture::Combo, GameplaySpriteTexture::ComboEffect]);
            }
        }
        let mut effects = 0;
        assert!(skin.visit_combo_sprites(49, 1.0, ComboAnimationFrame::default(), 2, |draw| {
            effects += usize::from(draw.texture == GameplaySpriteTexture::ComboEffect); true
        }));
        assert_eq!(effects, 0, "sparkles start at 50 combo");
    }

    #[test]
    fn score_digits_preserve_long_values_and_pulse_from_the_bottom() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let skin = GameSkin::load(&root).unwrap();
        for (value,expected) in [(0u64,"0"),(123,"123"),(12_960_000,"12960000"),(u64::MAX,"18446744073709551615")] {
            let mut commands=Vec::new();
            assert!(skin.visit_score_sprites(value,None,0.5,|c| {commands.push(c);true}));
            assert_eq!(commands.len(),expected.len());
            for (command,digit) in commands.iter().zip(expected.bytes()) {
                assert_eq!(command.source.0, (digit-b'0') as usize*skin.score_cell.0 as usize);
            }
            assert_eq!(commands[0].destination.0,(skin.score_pos.0+7usize.saturating_sub(expected.len()) as f32*skin.score_padding)*0.5);
        }
        for (age,scale) in [(None,1.0),(Some(12.99),1.0),(Some(13.0),1.05),(Some(65.0),1.125),(Some(143.0),1.0),(Some(500.0),1.0)] {
            assert!(skin.visit_score_sprites(1,age,0.5,|c| {
                assert!((c.destination.3-skin.score_cell.1 as f32*0.5*scale).abs()<0.001);
                assert!((c.destination.1+c.destination.3-skin.score_pos.1*0.5).abs()<0.001);
                true
            }));
        }
    }

    #[test]
    fn score_add_matches_source_movement_byte_opacity_and_all_digits() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
        let skin=GameSkin::load(&root).unwrap();
        // Source uses strict > for the exit steps and clamps 256 to byte 255.
        for (age,x,y,alpha) in [(0.0,25.0,0.0,150.0),(20.0,10.0,0.0,200.0),(40.0,-5.0,0.0,250.0),
            (60.0,-9.0,0.0,255.0),(240.0,0.0,0.0,255.0),(242.0,0.0,-1.0,255.0),
            (262.0,0.0,-5.0,255.0),(282.0,0.0,-7.0,255.0),(302.0,0.0,-8.0,255.0),
            (322.0,0.0,-8.0,255.0),(342.0,0.0,-6.0,255.0),(362.0,0.0,0.0,255.0),
            (382.0,0.0,5.0,200.0),(402.0,0.0,12.0,150.0),(420.0,0.0,12.0,150.0)] {
            let mut commands=Vec::new();
            assert!(skin.visit_score_add_sprites(12_960_000,age,1.0,|c| {commands.push(c);true}));
            assert_eq!(commands.len(),8);
            assert_eq!(commands[0].source.0,skin.score_cell.0 as usize);
            assert_eq!(commands[0].destination.0,skin.score_add_pos.0+x);
            assert_eq!(commands[0].destination.1,skin.score_add_pos.1+y-skin.score_cell.1 as f32);
            assert!((commands[0].opacity-alpha/255.0).abs()<0.00001);
        }
        for age in [422.0,464.0,929.0,930.0] {
            let mut count=0;
            assert!(skin.visit_score_add_sprites(1,age,1.0,|_| {count+=1;true}));
            assert_eq!(count,0);
        }
    }

    #[test]
    fn hardware_score_combo_and_judge_commands_match_software_pixels() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            println!("skip: no bundled skin");
            return;
        }
        let skin = GameSkin::load(dir).expect("bundled gameplay skin loads");
        let width = 640;
        let height = 360;
        let gs = 1.0 / 3.0;
        let combo = 123;
        let score = 456_789;
        let score_add = 4_000;
        let score_add_elapsed = 120.0;
        let judge = (1, 140.0);

        let mut software = vec![0; width * height];
        {
            let mut frame = Frame::new(&mut software, width, height);
            assert!(skin.draw_combo(&mut frame, combo, gs, ComboAnimationFrame { bounce_tick: 10, effect_tick: 7 }, 2));
            skin.draw_score(&mut frame, score, Some(65.0), gs);
            assert!(skin.draw_score_add(&mut frame, score_add, score_add_elapsed, gs));
            skin.draw_judge_popup(
                &mut frame,
                judge.0,
                skin.judge_pos.0,
                skin.judge_pos.1,
                gs,
                judge.1,
            );
        }

        let mut hardware = vec![0; width * height];
        {
            let mut frame = Frame::new(&mut hardware, width, height);
            let mut draw = |command| skin.draw_gameplay_sprite(&mut frame, command);
            assert!(skin.visit_combo_sprites(combo, gs, ComboAnimationFrame { bounce_tick: 10, effect_tick: 7 }, 2, &mut draw));
            assert!(skin.visit_score_sprites(score, Some(65.0), gs, &mut draw));
            assert!(skin.visit_score_add_sprites(score_add, score_add_elapsed, gs, &mut draw));
            assert!(skin.visit_judge_popup_sprites(
                judge.0,
                skin.judge_pos.0,
                skin.judge_pos.1,
                gs,
                judge.1,
                &mut draw,
            ));
        }
        assert_eq!(hardware, software);
    }

    #[test]
    fn hardware_note_commands_match_software_for_special_and_roll_notes() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            println!("skip: no bundled skin");
            return;
        }
        let skin = GameSkin::load(dir).expect("bundled gameplay skin loads");
        assert!(skin.hardware_gameplay_hud_sprites_supported());
        let tail = Some((490.0, 104.0));
        let cases = [
            (NoteType::Don, None, false, false),
            (NoteType::Kat, None, false, false),
            (NoteType::DonBig, None, false, false),
            (NoteType::KatBig, None, false, false),
            (NoteType::DonHand, None, false, false),
            (NoteType::KatHand, None, false, false),
            (NoteType::Mine, None, false, false),
            (NoteType::Kadon, None, false, false),
            (NoteType::Adlib, None, false, false),
            (NoteType::Adlib, None, false, true),
            (NoteType::Kusudama, None, false, false),
            (NoteType::Kusudama, tail, true, false),
            (NoteType::Balloon, tail, true, false),
            (NoteType::Roll, tail, true, false),
            (NoteType::RollBig, tail, true, false),
            (NoteType::RollKat, tail, true, false),
            (NoteType::RollClap, tail, true, false),
            (NoteType::FuseRoll, tail, true, false),
            (NoteType::Roll, tail, false, false),
        ];
        let cell_h = skin.notes_cell_h as f32;
        let target_radius = cell_h * 0.25;
        for (kind, roll_tail, show_body_tail, show_adlib) in cases {
            let head = (96.0, 80.0);
            let mut software = vec![0; 640 * 360];
            {
                let mut frame = Frame::new(&mut software, 640, 360);
                let drew_roll = roll_tail.is_some_and(|tail| {
                    skin.draw_roll_note(
                        &mut frame,
                        kind,
                        1,
                        head,
                        tail,
                        target_radius,
                        show_body_tail,
                    )
                });
                if !drew_roll {
                    skin.draw_note(
                        &mut frame,
                        kind,
                        note_column(kind),
                        1,
                        head.0,
                        head.1,
                        target_radius,
                        show_adlib,
                    );
                }
            }

            let commands = skin
                .note_sprite_commands(
                    kind,
                    1,
                    head,
                    roll_tail,
                    target_radius,
                    show_body_tail,
                    Some(2),
                    show_adlib,
                    500.0,
                    (-360.0, 0.0),
                )
                .expect("bundled note sprite contract is hardware-renderable");
            let mut hardware = vec![0; 640 * 360];
            {
                let mut frame = Frame::new(&mut hardware, 640, 360);
                // Compare the note/roll-body layer only: note_sprite_commands
                // additionally emits the SENote chip and the roll-label
                // strips, whose legacy draw helpers subsume differently at
                // cell edges. SENote selection is covered by the session
                // hardware-column and senote-parsing tests.
                for command in commands.into_iter().flatten() {
                    if command.texture == GameplaySpriteTexture::Senotes
                        || command.texture == GameplaySpriteTexture::SenotesExtension
                    {
                        continue;
                    }
                    assert!(skin.draw_gameplay_sprite(&mut frame, command));
                }
            }
            assert_eq!(
                hardware,
                software,
                "hardware note sprite differs for {kind:?} (hw nonzero={}, sw nonzero={})",
                hardware.iter().filter(|&&p| p != 0).count(),
                software.iter().filter(|&&p| p != 0).count(),
            );
        }
    }

    #[test]
    fn bundled_special_notes_use_their_open_taiko_textures() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            println!("skip: no bundled skin");
            return;
        }
        let skin = GameSkin::load(dir).expect("bundled skin loads");
        let width = skin.notes_cell_w as usize;
        let height = skin.notes_cell_h as usize;

        fn render(width: usize, height: usize, draw: impl FnOnce(&mut Frame<'_>)) -> Vec<u32> {
            let mut pixels = vec![0u32; width * height];
            draw(&mut Frame::new(&mut pixels, width, height));
            pixels
        }

        let draw_note = |kind: NoteType, show_adlib: bool| {
            render(width, height, |frame| {
                skin.draw_note(
                    frame,
                    kind,
                    note_column(kind),
                    1,
                    0.0,
                    0.0,
                    height as f32 / 2.0,
                    show_adlib,
                )
            })
        };

        let mine = skin.mine.as_ref().expect("Mine.png");
        let mine_expected = render(width, height, |frame| {
            mine.blit(
                frame,
                0,
                0,
                mine.width,
                mine.height,
                0.0,
                0.0,
                mine.width as f32,
                mine.height as f32,
            )
        });
        assert_eq!(draw_note(NoteType::Mine, false), mine_expected);

        let swap = skin.swap.as_ref().expect("Swap.png");
        let swap_expected = render(width, height, |frame| {
            swap.blit(
                frame,
                0,
                height,
                width,
                height,
                0.0,
                0.0,
                width as f32,
                height as f32,
            )
        });
        assert_eq!(draw_note(NoteType::Kadon, false), swap_expected);

        assert!(draw_note(NoteType::Adlib, false)
            .iter()
            .all(|pixel| *pixel == 0));
        let adlib = skin.adlib.as_ref().expect("Adlib.png");
        let adlib_expected = render(width, height, |frame| {
            adlib.blit_with_opacity(
                frame,
                0,
                height,
                width,
                height,
                0.0,
                0.0,
                width as f32,
                height as f32,
                50.0 / 255.0,
            )
        });
        assert_eq!(draw_note(NoteType::Adlib, true), adlib_expected);

        let kusu = skin.kusu.as_ref().expect("Kusu.png");
        let kusu_expected = render(width, height, |frame| {
            kusu.blit(
                frame,
                0,
                height,
                width,
                height,
                0.0,
                0.0,
                width as f32,
                height as f32,
            )
        });
        assert_eq!(draw_note(NoteType::Kusudama, false), kusu_expected);
    }

    #[test]
    fn legacy_lower_background_uses_clear_art_only_after_clearing_in_cpu_and_gpu() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/akira-nijiiro");
        let mut cpu_skin=GameSkin::load(&root).unwrap();
        let mut gpu_skin=GameSkin::load(&root).unwrap();
        assert!(!gpu_skin.background_sprite_stream_disabled);
        assert!(gpu_skin.background_down_script.as_ref().unwrap().script_dir().ends_with("5_Background/0"));
        let paths=gpu_skin.background_sprite_asset_paths().map(str::to_owned).collect::<Vec<_>>();
        for (now,gauge,clear,visible) in [(0.0,79.0,false,false),(100.0,80.0,true,false),
            (200.0,80.0,true,true),(300.0,80.0,true,true),(500.0,60.0,false,true)] {
            let mut commands=Vec::new();
            assert!(gpu_skin.write_gameplay_background_sprites(1.0,now,gauge,clear,120.0,|draw|{commands.push(draw);true}));
            let contains=|name:&str|commands.iter().any(|draw|draw.opacity>0.0 && paths[draw.dynamic_texture_index.unwrap() as usize].ends_with(name));
            assert_eq!(contains("Down_Clear.png"),visible,"at {now}ms");
            assert_eq!(contains("Down_Scroll.png"),visible,"at {now}ms");
            assert!(contains("Down.png"));
            let mut cpu=vec![0;1280*720];
            assert!(cpu_skin.draw_script_background(&mut Frame::new(&mut cpu,1280,720),1.0,now,gauge,clear,120.0));
            let mut gpu=vec![0;cpu.len()];
            for command in commands {assert!(gpu_skin.draw_gameplay_sprite(&mut Frame::new(&mut gpu,1280,720),command));}
            assert_eq!(cpu,gpu,"clear={clear}: CPU and GPU must select the same lower artwork");
        }
    }

    #[test]
    fn gpu_background_sprite_stream_matches_the_open_taiko_cpu_scene() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko");
        let mut cpu_skin = GameSkin::load(&dir).expect("bundled skin loads");
        let mut sprite_skin = GameSkin::load(&dir).expect("bundled skin loads");
        let background_paths: Vec<String> = sprite_skin
            .background_sprite_asset_paths()
            .map(str::to_string)
            .collect();
        assert!(background_paths
            .contains(&"Graphics/5_Game/5_Background/Normal/Up/0/2P_Up_1st.png".to_string()));
        assert!(background_paths
            .contains(&"Graphics/5_Game/5_Background/Normal/Down/0/Down_Scroll.png".to_string()));
        assert!(background_paths.len() >= 9);
        let (width, height) = (960, 540);
        for (now_ms, gauge, is_clear, is_gogo) in [
            (0.0, 0.0, false, false),
            (16.0, 30.0, false, false),
            (32.0, 75.0, false, true),
            (48.0, 100.0, true, false),
            (500.0, 100.0, true, true),
        ] {
            let mut cpu_pixels = vec![0; width * height];
            cpu_skin.draw_game_background(
                &mut Frame::new(&mut cpu_pixels, width, height),
                0,
                0.5,
                now_ms,
                gauge,
                is_clear,
                120.0,
                is_gogo,
            );
            // The CPU scene composites Dancer/Footer/Character/Mob above the
            // backdrops; the GPU stream intentionally carries only the
            // backdrops (Android composites the actor bitmap separately), so
            // pixels the actor pass touches are excluded from the comparison.
            let mut actor_pixels = vec![0; width * height];
            cpu_skin.draw_gameplay_background_actors(
                &mut Frame::new(&mut actor_pixels, width, height),
                0.5,
                now_ms,
                gauge,
                is_clear,
                120.0,
                is_gogo,
            );

            let mut commands = Vec::with_capacity(64);
            assert!(sprite_skin.write_gameplay_background_sprites(
                0.5,
                now_ms,
                gauge,
                is_clear,
                120.0,
                |command| {
                    commands.push(command);
                    true
                },
            ));
            assert!(!commands.is_empty());
            if now_ms == 16.0 {
                // Slot assignment order follows asset registration, so pin
                // the scrolling layer by its registered path, not by index.
                let down_scroll_slot = background_paths
                    .iter()
                    .position(|path| {
                        path == "Graphics/5_Game/5_Background/Normal/Down/0/Down_Scroll.png"
                    })
                    .expect("Down_Scroll.png registers a background sprite slot")
                    as u16;
                let scrolling = commands
                    .iter()
                    .find(|command| command.dynamic_texture_index == Some(down_scroll_slot))
                    .expect("the scrolling background layer draws on the first frame");
                assert_eq!(scrolling.anchor_time_ms, 16.0);
                assert_eq!(scrolling.texture, GameplaySpriteTexture::LuaBackground);
                assert_eq!(scrolling.velocity, (0.0, 0.0));
            }
            let mut sprite_pixels = vec![0; width * height];
            let mut frame = Frame::new(&mut sprite_pixels, width, height);
            for &command in &commands {
                assert!(sprite_skin.draw_gameplay_sprite(&mut frame, command));
            }
            let differences: Vec<_> = sprite_pixels
                .iter()
                .zip(&cpu_pixels)
                .zip(&actor_pixels)
                .enumerate()
                .filter_map(|(index, ((&sprite, &cpu), &actor))| {
                    (actor == 0 && sprite != cpu).then_some((index, sprite, cpu))
                })
                .take(8)
                .collect();
            assert!(
                differences.is_empty(),
                "background at {now_ms}ms differs; first pixel mismatches: {differences:?}"
            );
        }

        assert_eq!(GameplaySpriteTexture::LuaBackground as u8, 30);
    }

    #[test]
    fn custom_background_graph_names_receive_runtime_texture_slots() {
        use std::time::{SystemTime, UNIX_EPOCH};

        assert_eq!(
            [
                BlendMode::Normal as u8,
                BlendMode::Add as u8,
                BlendMode::Multi as u8,
                BlendMode::Sub as u8,
                BlendMode::Screen as u8,
            ],
            [0, 1, 2, 3, 4],
        );

        let root = std::env::temp_dir().join(format!(
            "tjaskin_background_slots_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let up_dir = root.join("Graphics/5_Game/5_Background/Normal/Up/0");
        let down_dir = root.join("Graphics/5_Game/5_Background/Normal/Down/0");
        std::fs::create_dir_all(up_dir.join("assets")).unwrap();
        std::fs::create_dir_all(down_dir.join("tiles")).unwrap();
        let bundled_asset = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../app/src/main/assets/open-taiko/Graphics/5_Game/5_Background/Normal/Up/0/1P_Up_1st.png",
        );
        std::fs::copy(&bundled_asset, up_dir.join("assets/sky.png")).unwrap();
        std::fs::copy(&bundled_asset, down_dir.join("tiles/ground.png")).unwrap();
        std::fs::write(
            up_dir.join("Script.lua"),
            r#"
local x = 640
function init()
  func:AddGraph("assets/sky.png")
  func:SetOpacity(128, "assets/sky.png")
  func:SetColor(0.7, 0.4, 0.8, "assets/sky.png")
  func:SetScale(0.5, 1.25, "assets/sky.png")
  func:SetRotation(15, "assets/sky.png")
  func:SetBlendMode("Add", "assets/sky.png")
end
function update() x = x + 10 * deltaTime end
function draw() func:DrawGraph(x, 240, "assets/sky.png") end
"#,
        )
        .unwrap();
        std::fs::write(
            down_dir.join("Script.lua"),
            r#"
function init() func:AddGraph("tiles/ground.png") end
function draw() func:DrawGraph(0, 0, "tiles/ground.png") end
"#,
        )
        .unwrap();

        let mut assets = Vec::new();
        let mut path_slots = HashMap::new();
        let mut up_slots = HashMap::new();
        let mut up_script = LuaScript::load(&up_dir.join("Script.lua")).unwrap();
        assert!(prime_lua_background_assets(
            &mut up_script,
            &mut Vec::new(),
            &mut HashMap::new(),
            &mut up_slots,
            &root,
            &mut assets,
            &mut path_slots,
        )
        .unwrap());
        let mut down_slots = HashMap::new();
        let mut down_script = LuaScript::load(&down_dir.join("Script.lua")).unwrap();
        assert!(prime_lua_background_assets(
            &mut down_script,
            &mut Vec::new(),
            &mut HashMap::new(),
            &mut down_slots,
            &root,
            &mut assets,
            &mut path_slots,
        )
        .unwrap());
        assert_eq!(up_slots.get("assets/sky.png"), Some(&0));
        assert_eq!(down_slots.get("tiles/ground.png"), Some(&1));
        assert_eq!(
            assets[0].relative_path,
            "Graphics/5_Game/5_Background/Normal/Up/0/assets/sky.png"
        );
        assert_eq!(
            assets[1].relative_path,
            "Graphics/5_Game/5_Background/Normal/Down/0/tiles/ground.png"
        );

        let mut cpu_script = LuaScript::load(&up_dir.join("Script.lua")).unwrap();
        let mut cpu_commands = Vec::new();
        let mut cpu_textures = HashMap::new();
        let (width, height) = (640, 360);
        let mut cpu_pixels = vec![0xFF182838; width * height];
        draw_lua_background(
            &mut cpu_script,
            &mut cpu_commands,
            &mut cpu_textures,
            &mut Frame::new(&mut cpu_pixels, width, height),
            0.5,
            &[false],
            &[0.0],
            &[120.0],
            0.0,
        )
        .unwrap();

        let mut commands = Vec::new();
        let mut textures = HashMap::new();
        let mut emitted = 0;
        let mut output = Vec::new();
        let render_stream = |stream: &[GameplaySpriteDraw]| {
            let mut pixels = vec![0xFF182838; width * height];
            let mut frame = Frame::new(&mut pixels, width, height);
            for &command in stream {
                let index = command.dynamic_texture_index.unwrap() as usize;
                assert!(draw_texture_gameplay_sprite(
                    &mut frame,
                    assets[index].texture.as_ref().unwrap(),
                    command,
                ));
            }
            pixels
        };
        assert!(write_lua_background_sprites(
            &mut up_script,
            &mut commands,
            &mut textures,
            0.5,
            &[false],
            &[0.0],
            &[120.0],
            &up_slots,
            0.0,
            0.0,
            &mut emitted,
            &mut |command| {
                output.push(command);
                true
            },
        )
        .unwrap());
        assert!(cpu_pixels.iter().any(|pixel| *pixel != 0xFF182838),"background fixture must render visible pixels");
        assert_eq!(render_stream(&output), cpu_pixels);
        output.clear();
        emitted = 0;
        assert!(write_lua_background_sprites(
            &mut up_script,
            &mut commands,
            &mut textures,
            0.5,
            &[false],
            &[0.0],
            &[120.0],
            &up_slots,
            0.016,
            16.0,
            &mut emitted,
            &mut |command| {
                output.push(command);
                true
            },
        )
        .unwrap());
        let mut cpu_pixels = vec![0xFF182838; width * height];
        draw_lua_background(
            &mut cpu_script,
            &mut cpu_commands,
            &mut cpu_textures,
            &mut Frame::new(&mut cpu_pixels, width, height),
            0.5,
            &[false],
            &[0.0],
            &[120.0],
            0.016,
        )
        .unwrap();
        assert_eq!(render_stream(&output), cpu_pixels);
        assert_eq!(output[0].dynamic_texture_index, Some(0));
        // ScriptBG casts DrawGraph's point to int before the 0.5 skin scale:
        // a 0.16px logical step is still the same pixel, with zero measured velocity.
        assert_eq!(output[0].velocity.0, 0.0);
        assert_eq!(output[0].blend_mode, BlendMode::Add);
        assert_eq!(output[0].rotation_degrees, -15.0);
        assert_ne!(output[0].tint, 0xFFFF_FFFF);

        let frame_dir=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/lua-signed-scale-frames");
        std::fs::create_dir_all(&frame_dir).unwrap();
        let save_frame=|name:&str,pixels:&[u32]| {
            std::fs::write(frame_dir.join(name),pixels.iter().flat_map(|pixel|pixel.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        };
        save_frame("positive.argb",&cpu_pixels);
        for (index,(scale_x,scale_y)) in [(-0.5,1.25),(0.5,-1.25),(-0.5,-1.25)].into_iter().enumerate() {
            let state=[LuaDrawCommand::SetScale { x:scale_x,y:scale_y,filename:"assets/sky.png".into() }];
            up_script.apply_state_commands(&state,&mut textures).unwrap();
            cpu_script.apply_state_commands(&state,&mut cpu_textures).unwrap();
            output.clear(); emitted=0;
            assert!(write_lua_background_sprites(&mut up_script,&mut commands,&mut textures,0.5,
                &[false],&[0.0],&[120.0],&up_slots,0.0,32.0+16.0*index as f64,&mut emitted,
                &mut |command| { output.push(command);true }).unwrap());
            let mut cpu_pixels=vec![0xFF182838;width*height];
            draw_lua_background(&mut cpu_script,&mut cpu_commands,&mut cpu_textures,
                &mut Frame::new(&mut cpu_pixels,width,height),0.5,&[false],&[0.0],&[120.0],0.0).unwrap();
            assert!(cpu_pixels.iter().any(|pixel| *pixel != 0xFF182838),"signed background must remain visible");
            assert_eq!(output[0].flip_x,(scale_x<0.0)!=(scale_y<0.0));
            assert_eq!(output[0].rotation_degrees,if scale_y<0.0 {165.0}else{-15.0});
            assert_eq!(output[0].velocity,(0.0,0.0),"a scale/flip/rotation discontinuity is not translational motion");
            assert_eq!(render_stream(&output),cpu_pixels,"signed Lua background ({scale_x},{scale_y})");
            save_frame(&format!("signed-{index}.argb"),&cpu_pixels);
        }

        std::fs::remove_dir_all(root).unwrap();
    }

    /// CActImplMob's bundled Script.lua: the dancer appears only while the
    /// soul gauge holds 100 and exits once it drops below.
    #[test]
    fn mob_script_appears_only_at_full_soul_gauge() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko/Graphics/5_Game/3_Mob/0/Script.lua");
        let mut script = LuaScript::load(&path).expect("bundled mob script loads");
        let context = |script: &mut LuaScript, gauge: f32| {
            script
                .set_game_context(1, false, &[false], &[gauge], &[120.0])
                .expect("game context");
        };
        context(&mut script, 0.0);
        script.init().expect("init");
        script.update(1.0 / 60.0).expect("update");
        assert!(
            script.draw().expect("draw").is_empty(),
            "mob stays hidden while the gauge is below 100"
        );

        // gauge[0] == 100 triggers mobIn: the draw phase starts emitting.
        context(&mut script, 100.0);
        script.update(1.0 / 60.0).expect("update");
        let commands = script.draw().expect("draw");
        assert_eq!(
            commands,
            vec![LuaDrawCommand::DrawGraph {
                x: 0.0,
                y: -600.0,
                filename: "Mob.png".to_string(),
            }],
            "mob enters from the bottom edge at full gauge"
        );

        // Advance the entrance (bpm * deltaTime / 30 > 1 at 120 BPM) into the
        // bouncing state, then drop the gauge: the exit animation still draws
        // before the mob disappears.
        script.update(0.3).expect("update finishes the entrance");
        assert!(!script.draw().expect("draw").is_empty());
        context(&mut script, 50.0);
        script.update(1.0 / 60.0).expect("update starts mobOut");
        assert!(
            !script.draw().expect("draw").is_empty(),
            "the exit animation remains visible"
        );
        script.update(0.3).expect("update finishes mobOut");
        assert!(
            script.draw().expect("draw").is_empty(),
            "mob is gone after the gauge drops below 100"
        );
    }

    /// The mob rides the background sprite stream (CActImplMob draws above the
    /// background scripts and below the lane), so its Lua draws are emitted as
    /// sprites from the same uploaded texture set.
    #[test]
    fn mob_joins_the_gpu_background_sprite_stream_at_full_gauge() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko");
        let mut skin = GameSkin::load(&dir).expect("bundled skin loads");
        let background_paths: Vec<_> = skin.background_sprite_asset_paths().collect();
        assert!(background_paths.contains(&"Graphics/5_Game/3_Mob/0/Mob.png"));
        let mob_index = background_paths
            .iter()
            .position(|path| *path == "Graphics/5_Game/3_Mob/0/Mob.png")
            .unwrap();

        let collect = |skin: &mut GameSkin, gauge: f32| {
            let mut commands = Vec::new();
            assert!(skin.write_gameplay_background_sprites(
                0.5,
                16.0,
                gauge,
                false,
                120.0,
                |command| {
                    commands.push(command);
                    true
                },
            ));
            commands
        };

        let commands = collect(&mut skin, 0.0);
        assert!(
            commands
                .iter()
                .all(|command| command.dynamic_texture_index != Some(mob_index as u16)),
            "no mob sprites while the gauge is below 100"
        );

        let commands = collect(&mut skin, 100.0);
        let mob_sprites: Vec<_> = commands
            .iter()
            .filter(|command| command.dynamic_texture_index == Some(mob_index as u16))
            .collect();
        assert_eq!(mob_sprites.len(), 1, "one Mob.png draw at full gauge");
        assert_eq!(mob_sprites[0].source, (0, 0, 1920, 600));
        assert_eq!(
            mob_sprites[0].texture,
            GameplaySpriteTexture::LuaBackground,
            "the mob shares the LuaBackground dynamic slot range"
        );
    }

    /// CActImplFooter paints `8_Footer/{n}.png` flush with the bottom-left
    /// corner at `(0, Resolution[1] - height)`. The strip joins the
    /// background-actor pass (Dancer -> Footer -> Character -> Mob), so the
    /// placement is verified by differencing a render with and without the
    /// footer texture: the delta must be exactly the footer composited at its
    /// documented position.
    #[test]
    fn footer_draws_flush_with_the_bottom_left_corner() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko");
        let mut skin = GameSkin::load(&dir).expect("bundled skin loads");
        let footer = skin.footer.clone().expect("bundled footer texture");
        assert_eq!((footer.width, footer.height), (1920, 66));

        let (width, height) = (960, 540);
        let gs = 0.5f32;
        let render_actors = |skin: &mut GameSkin| {
            let mut pixels = vec![0u32; width * height];
            skin.draw_gameplay_background_actors(
                &mut Frame::new(&mut pixels, width, height),
                gs,
                0.0,
                0.0,
                false,
                120.0,
                false,
            );
            pixels
        };
        let with_footer = render_actors(&mut skin);
        skin.footer = None;
        let without_footer = render_actors(&mut skin);

        // The footer is the only delta between the two passes, and it must
        // sit exactly where CActImplFooter paints it.
        let mut expected = without_footer.clone();
        footer.blit(
            &mut Frame::new(&mut expected, width, height),
            0,
            0,
            footer.width,
            footer.height,
            0.0,
            (skin.resolution.1 - footer.height as f32) * gs,
            footer.width as f32 * gs,
            footer.height as f32 * gs,
        );
        assert_eq!(
            with_footer, expected,
            "the footer composites flush with the bottom-left corner"
        );
        assert!(
            with_footer[..(width * height - width)]
                .iter()
                .any(|pixel| *pixel != 0),
            "the background actors still render around the footer"
        );
    }

    /// Nijiiro ships only legacy `3_Mob/{n}.png` frames without Script.lua, so
    /// the mob stays absent exactly like OpenTaiko, while its footer strip
    /// loads at the 1280x720 resolution.
    #[test]
    fn nijiiro_skin_preserves_footer_and_adapts_legacy_mob() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut skin = GameSkin::load(&dir).expect("nijiiro skin loads");
        let footer = skin.footer.as_ref().expect("nijiiro footer texture");
        assert_eq!((footer.width, footer.height), (1280, 44));
        assert!(skin.mob_script.is_some());
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        skin.draw_script_mob(&mut frame, 1.0, 0.0, 99.0, true, 120.0);
        assert!(frame.pixels.iter().all(|pixel| *pixel == 0));
        skin.draw_script_mob(&mut frame, 1.0, 0.0, 100.0, true, 120.0);
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
        let dancer = skin.dancer.as_ref().unwrap();
        assert_eq!(dancer.x, [640.0, 430.0, 856.0, 215.0, 1070.0]);
        assert_eq!(dancer.gauge, [0.0, 0.0, 0.0, 40.0, 80.0]);
    }

    #[test]
    fn nijiiro_tower_gameplay_draws_floor_character_and_life_hud() {
        let skin = nijiiro_skin();
        assert_eq!(skin.tower_gameplay.floors.len(), 2);
        assert_eq!(skin.tower_gameplay.standing.len(), 2);
        assert_eq!(skin.tower_gameplay.climbing.len(), 4);
        assert_eq!(skin.tower_gameplay.running.len(), 4);

        let mut pixels = vec![0xFF00_0000; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        skin.draw_tower_gameplay(
            &mut frame,
            1.0,
            875.0,
            5,
            16,
            0.35,
            Some("0"),
            3,
            5,
            Some(500.0),
        );
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0xFF00_0000));
    }

    #[test]
    fn nijiiro_dan_mode_draws_its_background_and_entry_curtain() {
        let skin = nijiiro_skin();
        assert_eq!(
            (
                skin.dan_certificate_background.as_ref().unwrap().width,
                skin.dan_certificate_background.as_ref().unwrap().height
            ),
            (1280, 720)
        );
        assert!(skin.dan_certificate_screen.is_some());
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        skin.draw_dan_certificate_background(&mut frame, 1.0);
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
        let before = frame.pixels.to_vec();
        skin.draw_dan_certificate_screen_transition(&mut frame, 1.0, 0.0, true);
        assert_ne!(frame.pixels, before);
        let after = frame.pixels.to_vec();
        skin.draw_dan_certificate_screen_transition(&mut frame, 1.0, 5000.0, true);
        assert_eq!(frame.pixels, after);
    }

    #[test]
    fn dan_gameplay_exam_panel_tracks_only_the_current_medley_segment() {
        let mut skin = nijiiro_skin();
        let exam = tja_core::DanExamResult {
            exam: tja_core::DanExam {
                slot: 1,
                kind: tja_core::DanExamType::JudgePerfect,
                red_value: 100,
                gold_value: 150,
                less: false,
            },
            song_index: 1,
            song_title: "segment two".into(),
            value: 25.0,
            status: tja_core::DanExamStatus::Failure,
        };
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        skin.draw_dan_certificate_exams(
            &mut frame,
            1.0,
            std::slice::from_ref(&exam),
            0,
            2,
            5000.0,
            false,
        );
        assert!(frame.pixels.iter().all(|pixel| *pixel == 0));
        skin.draw_dan_certificate_exams(&mut frame, 1.0, &[exam], 1, 2, 5000.0, false);
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
    }

    #[test]
    fn legacy_gauge_crops_base_and_selects_one_embedded_clear_label() {
        let skin = nijiiro_skin();
        let below = skin.gauge_taiko_sprite_commands(79.0, [0; 4], 1.0);
        let base = below[0].unwrap();
        assert_eq!(base.source, (0, 0, 700, 44));
        assert_eq!(base.destination.3, 44.0);
        let dark = below[2].unwrap();
        assert_eq!(dark.texture, GameplaySpriteTexture::GaugeFill);
        assert_eq!(dark.source, (58, 44, 58, 24));
        let cleared = skin.gauge_taiko_sprite_commands(80.0, [0; 4], 1.0)[2].unwrap();
        assert_eq!(cleared.source, (0, 44, 58, 24));
        assert_eq!(cleared.destination.0, 1038.0);
        assert_eq!(cleared.destination.1, 144.0);
    }

    fn nijiiro_skin() -> GameSkin {
        GameSkin::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/src/main/assets/skins/jpn-nijiiro"),
        )
        .expect("nijiiro skin loads")
    }

    /// CActImplDancer reads the legacy Nijiiro strip (`2_Dancer/{1..5}`: 5
    /// dancers x 15 frames of 348x396) with the TjaPocketCompatibility.ini
    /// `Game_Dancer_*` keys, and CActImplCharacter reads sheet set 0
    /// (`11_Characters/0`: Normal 119 / GoGo 118 / Clear 59 frames of
    /// 360x184) with its CharaConfig.txt values.
    #[test]
    fn nijiiro_dancer_and_character_actors_load_their_legacy_assets() {
        let skin = nijiiro_skin();

        let dancer = skin.dancer.as_ref().expect("nijiiro dancer actor");
        assert_eq!(dancer.frames.len(), 5, "one strip per Game_Dancer_X entry");
        assert!(dancer.frames.iter().all(|frames| frames.len() == 15));
        assert_eq!(
            (dancer.frames[0][0].width, dancer.frames[0][0].height),
            (348, 396)
        );
        assert_eq!(dancer.x, vec![640.0, 430.0, 856.0, 215.0, 1070.0]);
        assert!(dancer.y.iter().all(|y| *y == 503.0));
        assert_eq!(dancer.gauge, vec![0.0, 0.0, 0.0, 40.0, 80.0]);
        assert_eq!(dancer.beat, 15.0);
        assert_eq!(dancer.motion.len(), 68, "Game_Dancer_Motion enumeration");
        assert_eq!(dancer.states, vec![DANCER_HIDDEN; 5]);

        let chara = skin.chara.as_ref().expect("nijiiro character actor");
        assert_eq!(chara.normal.len(), 119);
        assert_eq!(chara.gogo.len(), 118);
        assert_eq!(chara.clear.len(), 59);
        assert_eq!((chara.normal[0].width, chara.normal[0].height), (360, 184));
        assert_eq!(chara.pos, (0.0, 0.0), "Game_Chara_X/Y for 1P");
        assert_eq!(
            chara.resolution,
            (1280.0, 720.0),
            "Chara_Resolution default"
        );
        assert_eq!(chara.motion_normal.len(), 119);
        assert_eq!(chara.motion_gogo.len(), 118);
        assert_eq!(chara.motion_clear.len(), 59);
        assert_eq!(chara.beat_normal, 4.0);
        assert_eq!(chara.beat_gogo, 4.0);
        assert_eq!(chara.beat_clear, 2.0);
    }

    /// SimpleStyle ships `2_Dancer/0` as an EMPTY marker and no
    /// `11_Characters`, so both actors stay absent and the gameplay pixels
    /// match OpenTaiko's missing-preset no-op.
    #[test]
    fn simplestyle_keeps_the_dancer_and_character_absent() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko");
        let skin = GameSkin::load(&dir).expect("bundled skin loads");
        assert!(skin.dancer.is_none(), "2_Dancer/0 is EMPTY");
        assert!(skin.chara.is_none(), "no 11_Characters sheet set");
    }

    /// CActImplDancer reveals dancer `i` once the gauge reaches
    /// `Game_Dancer_Gauge[i]`; the last threshold (80) exhausts the set.
    #[test]
    fn dancer_visibility_follows_the_gauge_thresholds() {
        let mut skin = nijiiro_skin();
        let (width, height) = (1280, 720);
        let draw = |skin: &mut GameSkin, gauge: f32| {
            let mut pixels = vec![0u32; width * height];
            skin.draw_game_dancer(
                &mut Frame::new(&mut pixels, width, height),
                1.0,
                0.0,
                gauge,
                120.0,
            );
            pixels
        };
        let frames: Vec<_> = [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
            .into_iter()
            .map(|gauge| draw(&mut skin, gauge))
            .collect();
        assert!(
            frames[0].iter().any(|pixel| *pixel != 0),
            "dancer 1 (threshold 0) dances at gauge 0"
        );
        assert!(
            frames[0] == frames[1],
            "the first three dancers already appear at gauge zero"
        );
        assert!(frames[1] != frames[2], "gauge 40 reveals dancer four");
        assert!(frames[2] == frames[3], "no threshold at gauge 60");
        assert!(frames[3] != frames[4], "gauge 80 reveals dancer five");
        assert!(
            frames[4] == frames[5],
            "no dancer is left above the last threshold"
        );
    }

    /// CActImplDancer: `|BPM|/60 * dt / beat` with the counter resetting at 1
    /// before the frame pick, so the last motion entry never shows;
    /// CActImplCharacter loops through every motion entry instead.
    #[test]
    fn training_character_and_dancer_keep_animating_after_rewind() {
        let mut skin = nijiiro_skin();
        let mut first = vec![0u32; 1280 * 720];
        skin.training_background_ms = Some(1000.0);
        skin.draw_gameplay_characters(&mut Frame::new(&mut first,1280,720),1.0,20000.0,0.0,false,120.0,false);
        skin.draw_game_dancer(&mut Frame::new(&mut first,1280,720),1.0,20000.0,0.0,120.0);
        let before_character = skin.chara.as_ref().unwrap().legacy_counters;
        let before_dancer = skin.dancer.as_ref().unwrap().counter;
        let mut after = vec![0u32; 1280 * 720];
        for step in 1..=6 {
            after.fill(0);
            skin.training_background_ms = Some(1000.0 + step as f64 * 100.0);
            skin.draw_gameplay_characters(&mut Frame::new(&mut after,1280,720),1.0,1000.0+step as f64*100.0,0.0,false,120.0,false);
            skin.draw_game_dancer(&mut Frame::new(&mut after,1280,720),1.0,1000.0+step as f64*100.0,0.0,120.0);
        }
        assert_ne!(skin.chara.as_ref().unwrap().legacy_counters,before_character,"rewinding must not freeze the character until song time catches up");
        assert_ne!(skin.dancer.as_ref().unwrap().counter,before_dancer,"dancer must use the same continuous animation clock");
        assert_ne!(first,after,"actual actor pixels must change after rewind");
        let before_pause = skin.chara.as_ref().unwrap().legacy_counters;
        skin.training_background_ms = Some(1900.0);
        skin.draw_gameplay_characters(&mut Frame::new(&mut after,1280,720),1.0,1600.0,0.0,false,120.0,false);
        assert_ne!(skin.chara.as_ref().unwrap().legacy_counters,before_pause,"character must animate with fixed chart time while training is paused");
    }

    #[test]
    fn dancer_and_character_frames_follow_the_bpm_counter() {
        assert!((advance_beat_counter(0.0, 120.0, 1.0, 15.0) - 2.0 / 15.0).abs() < 1e-6);
        assert_eq!(
            dancer_loop_frame(advance_beat_counter(0.0, 120.0, 1.0, 15.0), 69),
            9
        );
        assert_eq!(
            dancer_loop_frame(advance_beat_counter(0.0, 60.0, 1.0, 15.0), 69),
            4,
            "half the BPM advances the strip half as fast"
        );
        assert_eq!(
            dancer_loop_frame(0.999, 69),
            67,
            "the final entry is skipped"
        );

        assert!((advance_beat_counter(0.0, 120.0, 1.0, 4.0) - 0.5).abs() < 1e-6);
        assert_eq!(chara_looped_frame(0.5, 119), 59);
        assert_eq!(
            chara_looped_frame(0.999, 119),
            118,
            "the loop shows the last entry"
        );
        assert_eq!(
            chara_looped_frame(1.5, 119),
            59,
            "the counter keeps the remainder"
        );

        // Through the draw path: 100ms steps advance both actors (each step
        // stays under the 0.1s delta cap the background clock applies).
        let mut skin = nijiiro_skin();
        let (width, height) = (1280, 720);
        let mut first = vec![0u32; width * height];
        skin.draw_game_dancer(
            &mut Frame::new(&mut first, width, height),
            1.0,
            0.0,
            100.0,
            120.0,
        );
        let mut stepped = first.clone();
        for step in 1..=20 {
            let mut pixels = vec![0u32; width * height];
            skin.draw_game_dancer(
                &mut Frame::new(&mut pixels, width, height),
                1.0,
                step as f64 * 100.0,
                100.0,
                120.0,
            );
            stepped = pixels;
        }
        assert_ne!(
            first, stepped,
            "the dancer strip advances with the BPM clock"
        );

        let mut first = vec![0u32; 720 * 240];
        skin.draw_game_chara(
            &mut Frame::new(&mut first, 720, 240),
            1.0,
            0.0,
            120.0,
            false,
            false,
        );
        let mut half_loop = first.clone();
        for step in 1..=10 {
            let mut pixels = vec![0u32; 720 * 240];
            skin.draw_game_chara(
                &mut Frame::new(&mut pixels, 720, 240),
                1.0,
                step as f64 * 100.0,
                120.0,
                false,
                false,
            );
            half_loop = pixels;
        }
        assert_ne!(
            first, half_loop,
            "the Normal animation advances one Game_Chara_Beat_Normal/2"
        );
    }

    /// `ReturnDefaultAnime` priority: GoGo time outranks the cleared state,
    /// and each state swaps in its own CharaConfig motion strip.
    #[test]
    fn character_animation_follows_the_gogo_and_clear_state() {
        let mut skin = nijiiro_skin();
        let (width, height) = (720, 240);
        let draw = |skin: &mut GameSkin, is_clear: bool, is_gogo: bool| {
            let mut pixels = vec![0u32; width * height];
            skin.draw_game_chara(
                &mut Frame::new(&mut pixels, width, height),
                1.0,
                0.0,
                120.0,
                is_clear,
                is_gogo,
            );
            pixels
        };
        let normal = draw(&mut skin, false, false);
        let gogo = draw(&mut skin, false, true);
        let clear = draw(&mut skin, true, false);
        let both = draw(&mut skin, true, true);
        assert_ne!(normal, gogo, "GoGo time swaps in the GoGo strip");
        assert_ne!(normal, clear, "the cleared state swaps in the Clear strip");
        assert_ne!(gogo, clear);
        assert_eq!(gogo, both, "GoGo outranks the cleared state");
    }

    #[test]
    fn character_actions_trigger_once_and_return_to_independent_max_motion() {
        let mut skin = nijiiro_skin();
        let chara = skin.chara.as_mut().unwrap();
        chara.format = crate::config::SkinFormat::Current;
        chara.clear_max = vec![Texture::solid(2, 2, 0xFFAA0000), Texture::solid(2, 2, 0xFF00AA00)];
        chara.motion_clear_max = vec![1, 0];
        chara.beat_clear_max = 4.0;
        chara.actions = std::array::from_fn(|index| CharacterAnimation {
            frames: vec![Texture::solid(2, 2, 0xFF000001 + index as u32)],
            motion: vec![0], beat: 1.0,
        });
        chara.miss_loops = std::array::from_fn(|index| CharacterAnimation {
            frames: vec![Texture::solid(2, 2, 0xFF00000A + index as u32)],
            motion: vec![0], beat: 1.0,
        });
        let draw = |skin: &mut GameSkin, time, clear, maxed| {
            let mut pixels = vec![0; 4];
            skin.draw_game_chara_with_max(&mut Frame::new(&mut pixels, 2, 2),
                1.0, time, 120.0, clear, false, maxed);
            pixels[0]
        };
        assert_eq!(draw(&mut skin, 0.0, true, false), 0xFF000001, "Clearin");
        assert_eq!(draw(&mut skin, 100.0, true, true), 0xFF000002, "Soulin");
        assert_eq!(draw(&mut skin, 600.0, true, true), 0xFF000002, "final Soulin frame");
        assert_eq!(draw(&mut skin, 600.0, true, true), 0xFF00AA00,
            "MAX uses its own motion rather than Clear's motion indices");
        assert_eq!(draw(&mut skin, 700.0, true, false), 0xFF000003, "Soulout");
        assert_eq!(draw(&mut skin, 800.0, false, false), 0xFF000004, "Clearout");
        let mut scene = tja_render::SceneState::empty();
        scene.combo = 11;
        skin.set_gameplay_actor_state(&scene);
        assert_eq!(draw(&mut skin, 900.0, false, false), 0xFF000005,
            "10combo survives a display frame that skips combo 10");
        scene.combo = 20;
        skin.set_gameplay_actor_state(&scene);
        assert_eq!(draw(&mut skin, 1000.0, false, false), 0xFF000005);
        assert!(skin.chara.as_ref().unwrap().action.unwrap().0 > 0.0,
            "the same running combo animation is not restarted");
        scene.character_misses = 1;
        skin.set_gameplay_actor_state(&scene);
        assert_eq!(draw(&mut skin, 1100.0, false, false), 0xFF000007, "MissIn");
        draw(&mut skin, 1600.0, false, false);
        assert_eq!(draw(&mut skin, 1600.0, false, false), 0xFF00000A, "Miss loop");
        scene.character_misses = 6;
        skin.set_gameplay_actor_state(&scene);
        assert_eq!(draw(&mut skin, 1700.0, false, false), 0xFF000008, "MissDownIn");
        draw(&mut skin, 2200.0, false, false);
        assert_eq!(draw(&mut skin, 2200.0, false, false), 0xFF00000B, "MissDown loop");
        scene.character_misses = 0;
        skin.set_gameplay_actor_state(&scene);
        assert_eq!(draw(&mut skin, 2300.0, false, false), 0xFF000009, "Return");
    }

    #[test]
    fn judgement_meter_uses_small_digits_when_optional_large_row_is_empty() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut skin=GameSkin::load(&root).unwrap();
        skin.result_number_large_row=false;
        let numbers=Texture::from_argb(44,8,(0..352).map(|i|if i<176 {0xFFFFFFFF} else {0}).collect());
        let mut pixels=vec![0;40*8];
        skin.draw_game_number(&mut Frame::new(&mut pixels,40,8),&numbers,0,(10.,0.),4.,0.,true,false,1.);
        assert!(pixels.contains(&0xFFFFFFFF));
    }

    #[test]
    fn judgement_meter_multidigit_counts_read_left_to_right() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let skin=GameSkin::load(&root).unwrap();
        let numbers=Texture::from_argb(44,8,(0..352).map(|i|0xFF000000|(((i%44/4+1) as u32)<<8)|1).collect());
        let mut pixels=vec![0;40*8];
        skin.draw_game_number(&mut Frame::new(&mut pixels,40,8),&numbers,123,(16.,0.),4.,0.,false,false,1.);
        // OpenTaiko anchors the least significant digit at the right edge.
        assert_eq!(pixels[2*40+15],0xFF000201);
        assert_eq!(pixels[2*40+19],0xFF000301);
        assert_eq!(pixels[2*40+23],0xFF000401);
    }

    #[test]
    fn balloon_character_switch_is_committed_in_the_same_foreground_actor_pass() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut skin=GameSkin::load(&root).unwrap();
        skin.roll_skin.actor[0]=vec![Texture::solid(16,16,0xFFFF00FF)];
        let mut pixels=vec![0;1280*720];
        let actor=tja_render::BalloonActorDraw {kind:tja_core::NoteType::Balloon,phase:0,
            elapsed_ms:50.0,entry_elapsed_ms:50.0,position_offset:(0.0,0.0)};
        for active in [false,true,true,false,true,false] {
            skin.set_balloon_actor(active.then_some(actor));
            pixels.fill(0);
            skin.draw_gameplay_characters(&mut Frame::new(&mut pixels,1280,720),1.0,100.0,0.0,false,120.0,false);
            assert_eq!(pixels.contains(&0xFFFF00FF),active,
                "balloon pose must switch with the normal character in one published bitmap");
        }
    }

    #[test]
    fn character_one_shot_sampling_preserves_legacy_and_current_terminal_frames() {
        let animation = CharacterAnimation {
            frames: vec![Texture::solid(1, 1, 0xFF000001), Texture::solid(1, 1, 0xFF000002)],
            motion: vec![1, 0, 1], beat: 1.5,
        };
        assert!(!animation.sample(0.75, false).1, "current ends at counter 1");
        assert!(animation.sample(1.0, false).1);
        assert!(animation.sample(0.5, true).1, "legacy stops on last direct frame");
        assert_eq!(animation.sample(2.0, false).0.unwrap().width, 1);
    }

    #[test]
    fn rainbow_frames_beyond_android_cache_remain_available_to_cpu_renderer() {
        let mut skin = nijiiro_skin();
        skin.gauge_rainbow = (0..130).map(|i| Texture::solid(2, 2, 0xFF000000 | i)).collect();
        let mut indices = Vec::new();
        assert!(skin.visit_gauge_fill_sprites(100.0, 129.0 * 50.0, 1.0, |draw| {
            if draw.texture == GameplaySpriteTexture::GaugeRainbow {
                indices.push(draw.dynamic_texture_index.unwrap());
                assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut [0; 4], 2, 2), draw));
            }
            true
        }));
        assert_eq!(indices, vec![129, 0], "animation length is independent of Android cache capacity");
    }

    #[test]
    fn character_loader_reads_original_skin_values_and_official_current_beat_keys() {
        let dir = std::env::temp_dir().join(format!("character-keys-{}", std::process::id()));
        let root = dir.join("Graphics/5_Game/1_Chara");
        std::fs::create_dir_all(root.join("Normal")).unwrap();
        let image = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/1_Chara/Normal/0.png");
        std::fs::copy(image, root.join("Normal/0.png")).unwrap();
        std::fs::write(dir.join("SkinConfig.ini"), "Game_Chara_Beat_Normal=7\nGame_Chara_X=123,0\n").unwrap();
        std::fs::write(root.join("CharaConfig.txt"),
            "Game_Chara_Beat_Normal=3\nGame_Chara_Beat_GoGoStartMax=3.25\nGame_Chara_Beat_GoGoStartClear=4.5\n").unwrap();
        let actor = load_chara_actor(&dir, &SkinConfig::load(&dir).unwrap()).unwrap();
        assert_eq!(actor.beat_normal, 7.0, "legacy source uses SkinConfig");
        assert_eq!(actor.pos.0, 123.0);
        assert_eq!(actor.beat_gogo_start_max, 3.25);
        assert_eq!(actor.beat_gogo_start_clear, 4.5);
        std::fs::rename(root.join("Normal"), root.join("GoGo")).unwrap();
        let actor = load_chara_actor(&dir, &SkinConfig::load(&dir).unwrap()).unwrap();
        assert!(actor.normal.is_empty() && actor.gogo.len() == 1,
            "missing optional Normal art must not suppress other character actions");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn additive_effect_blend_uses_open_taiko_default_and_flag() {
        assert_eq!(configured_blend_mode(None), BlendMode::Add);
        assert_eq!(configured_blend_mode(Some("OFF")), BlendMode::Normal);
        assert_eq!(configured_blend_mode(Some("ON")), BlendMode::Add);
    }
}

#[cfg(test)]
mod compatibility_tests;
