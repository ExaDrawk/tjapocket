//! tja-skin: OpenTaiko skin loading — SkinConfig.ini with recursive
//! `#include`, resolution handling, texture decoding, and per-note sprite
//! cell math matching OpenTaiko's NotesManager (reference commit `56904e4`).

mod backdrop;
mod characters;
pub mod config;
mod dan_certificate;
pub mod dan_result;
mod dan_select;
pub mod difficulty;
pub mod ending;
pub mod fonts;
mod gameplay_dan;
mod gameplay_hud;
mod gameplay_labels;
mod gameplay_load;
mod gauge;
mod gogo;
mod kusudama;
pub mod lua;
mod menu_assets;
mod menu_character;
mod mod_icons;
mod nameplate;
mod numbers;
mod pack_files;
pub mod play_options;
mod puchi;
pub mod result;
mod roll;
mod runner;
pub mod scene;
mod score_rank;
pub mod select;
mod skin_types;
pub mod song_loading;
pub mod texture;
pub mod trace;
pub use characters::*;
pub(crate) use dan_certificate::*;
pub use pack_files::*;
pub use skin_types::dan_certificate_animating;
pub(crate) use skin_types::*;

use std::collections::HashMap;
use std::time::Instant;
use tja_core::{DanReachStatus, NoteType};
use tja_render::font::GlyphFont;
use tja_render::gpu::{GpuFilter, GpuSpriteDst};
use tja_render::{decimal_digits, draw_decimal, BlendMode, ComboAnimationFrame, Frame, Texture};

use crate::lua::{LuaDrawCommand, LuaScript, LuaScriptError, ResolvedLuaDraw};
use crate::nameplate::NameplateSkin;

pub use config::SkinConfig;
pub use difficulty::{DifficultyBar, DifficultySkin};
pub use fonts::SkinFonts;
pub use menu_character::MenuCharacterCue;
pub use nameplate::PlayerNameplate;
pub use nameplate::{
    player_nameplate, set_player_dan_gold, set_player_dan_grade, set_player_nameplate_details,
    set_player_nameplate_ring, set_player_profile, NameplateProfile, DEFAULT_PLAYER_PROFILE,
};
pub use result::ResultSkin;
pub use select::{
    genre_index, BoxMotion, BoxTransition, SelectAnimation, SelectSkin, SelectionHudStats, SongBar,
    SongBarKind, SongBarOpen, SongScroll, SpecialSelectMode, CUSTOM_CHARTS_BACKGROUND_COLOR,
    CUSTOM_CHARTS_BACKGROUND_TYPE, CUSTOM_CHARTS_BAR_COLOR,
};
pub use texture::{
    decode_png, file_cache_budget, file_cache_stats, from_file, set_file_cache_budget, LoadError,
};

/// Fit optional character art into a skin-authored region, bottom aligned.
fn fitted_actor_rect(
    texture: &Texture,
    bounds: (u32, u32, u32, u32),
    gs: f32,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = bounds;
    let scale =
        (w as f32 / texture.width.max(1) as f32).min(h as f32 / texture.height.max(1) as f32);
    // Snap logical extents before raster scaling so roundoff cannot spill a row.
    let width = (texture.width as f32 * scale).round().min(w as f32);
    let height = (texture.height as f32 * scale).round().min(h as f32);
    (
        (x as f32 + (w as f32 - width) / 2.0) * gs,
        (y as f32 + h as f32 - height) * gs,
        width * gs,
        height * gs,
    )
}

/// Opacity of the band's Songs fill, from `ct進行用` (CAct演奏パネル文字列.cs:273-291): a CCounter(0, 2000, 2 ms)
/// that loops, so its value is (time mod 4000 ms) / 2. It is hidden until 745, fades in to 1000, holds to 1745,
/// then fades out by 2000.
pub fn band_songs_opacity(now_ms: f64) -> f32 {
    let n = ((now_ms.max(0.0) % 4000.0) / 2.0).floor();
    let alpha = if n < 745.0 {
        0.0
    } else if n < 1000.0 {
        n - 745.0
    } else if n <= 1745.0 {
        255.0
    } else {
        255.0 - (n - 1745.0)
    };
    (alpha.max(0.0) / 255.0) as f32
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
        "段位" | "Dan" => 0xFF2A_78A0,
        // CAct演奏パネル文字列.cs:43 tTagDict["段位道場"] = (42,122,169), used when the song has no box colour.
        "段位道場" => 0xFF2A_7AA9,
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

    fn draw_default_senote(&self, frame: &mut Frame, kind: NoteType, x: f32, y: f32, scale: f32) {
        self.draw_senote_for_note(
            frame,
            kind,
            None,
            x + self.senote_offset.0 * scale,
            y + self.senote_offset.1 * scale,
            scale,
        );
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
        let kind = if self.kusudama_visual_fallback() && kind == NoteType::Kusudama {
            NoteType::Balloon
        } else {
            kind
        };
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
        if matches!(
            command.texture,
            GameplaySpriteTexture::LuaBackground | GameplaySpriteTexture::KusudamaLua
        ) {
            if let Some(asset) = command
                .dynamic_texture_index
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
            | GameplaySpriteTexture::KusudamaCharaIdle => {
                command.dynamic_texture_index.and_then(|index| {
                    let phase = (command.texture as usize
                        - GameplaySpriteTexture::KusudamaCharaBreaking as usize)
                        / 128;
                    self.roll_skin
                        .kusudama_actor
                        .get(phase)
                        .and_then(|frames| frames.get(index as usize))
                })
            }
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
            GameplaySpriteTexture::LaneFrameTower => self
                .tower_taiko_frame
                .as_ref()
                .or(self.taiko_frame.as_ref()),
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
            GameplaySpriteTexture::Runner => self.runner.as_ref().map(|runner| &runner.texture),
            GameplaySpriteTexture::HitBomb => self.hit_bomb.as_ref(),
            GameplaySpriteTexture::GaugeNormaBase => self.gauge_textures()[2],
            GameplaySpriteTexture::GaugeKillzone => self.gauge_killzone.as_ref(),
            GameplaySpriteTexture::GaugeBase => self.gauge_textures()[0],
            GameplaySpriteTexture::GaugeFill => self.gauge_textures()[1],
            GameplaySpriteTexture::GaugeClear => self.gauge_textures()[3],
            GameplaySpriteTexture::GaugeSoul => self.soul.as_ref(),
            GameplaySpriteTexture::GaugeSoulFire => self.soul_fire.as_ref(),
            GameplaySpriteTexture::GaugeRainbow => self
                .gauge_rainbow
                .get(command.dynamic_texture_index.unwrap_or(0) as usize),
            GameplaySpriteTexture::GaugeFlash => self.gauge_flash.as_ref(),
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
            | GameplaySpriteTexture::TaikoHud
            | GameplaySpriteTexture::CharacterLayer => None,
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
        let [base, fill, _, clear] = self.gauge_textures();
        if let Some(base) = base {
            let (width, height) =
                if self.dan_gauge_active || self.format == crate::config::SkinFormat::OpenTaiko05 {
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
        if let Some(fill) = fill {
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
        let embedded_clear = (self.format == crate::config::SkinFormat::OpenTaiko05
            && self.clear.is_none())
            || self.clear.as_ref().is_some_and(|t| {
                t.width >= (self.gauge_rect.0 + self.gauge_rect.2) as usize
                    && t.height >= (self.gauge_rect.1 + self.gauge_rect.3) as usize
            });
        let label = if self.dan_gauge_active {
            None
        } else if self.gauge_type != tja_core::GaugeType::Normal {
            self.gauge_killzone.as_ref()
        } else if embedded_clear {
            fill
        } else {
            clear
        };
        if let Some(clear) = label {
            let cleared = if self.gauge_type == tja_core::GaugeType::Normal {
                gauge_value >= self.gauge_norma
            } else {
                gauge_value < 30.
            };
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
                (
                    0,
                    if gauge_value >= self.gauge_norma {
                        0
                    } else {
                        source_h
                    },
                    soul.width,
                    source_h,
                ),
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
    pub fn visit_gauge_fill_sprites(
        &self,
        gauge: f32,
        now_ms: f64,
        gs: f32,
        emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.visit_gauge_with_perfect(gauge, now_ms, gs, 0, 0, emit)
    }

    fn gauge_textures(&self) -> [Option<&Texture>; 4] {
        if self.dan_gauge_active {
            return self.dan_gauge.each_ref().map(Option::as_ref);
        }
        [
            self.gauge_base.as_ref(),
            self.gauge.as_ref(),
            self.gauge_norma_base.as_ref(),
            self.clear.as_ref(),
        ]
    }

    pub fn has_dan_gauge(&self) -> bool {
        self.dan_gauge_active
    }
}

/// OpenTaiko's newer skins keep note art in numbered packs instead of the
/// legacy combined sheet. Convert the chosen skin's first Taiko pack to the
/// renderer's existing atlas in memory; no skin files are changed or mixed.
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
    judge_rows: usize,
    /// Lane background (Graphics/5_Game/12_Lane/Background_Main.png), optional.
    pub lane: Option<Texture>,
    /// `nBGAlpha` while a BGA video covers the background: the lane background's opacity.
    lane_background_opacity: u8,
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
    modern_notes_pack: bool,
    flying_notes_frame: usize,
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
    /// v0.5.3 `Background_Up_Dan[0..6]` (5_Background/1), used on the legacy format's dan stage.
    dan_legacy_up: Vec<Texture>,
    /// The dan stage number shown beside the genre ("N曲目", Dan_Cert.cs:93-95), zero-based.
    /// The skin declares the 0.5 format (TjaPocket_SkinFormat=opentaiko-0.5).
    legacy_format: bool,
    dan_certificate_background: Option<Texture>,
    dan_certificate_screen: Option<Texture>,
    dan_certificate_exams: DanCertificateExams,
    pub taiko_base: Option<Texture>,
    pub taiko_don: Option<Texture>,
    pub taiko_ka: Option<Texture>,
    pub taiko_frame: Option<Texture>,
    tower_taiko_frame: Option<Texture>,
    gauge_rainbow: Vec<Texture>,
    /// `Gauge_Flash` (7_Gauge/Flash.png): the 80-100% flash of a non-dan song (CAct演奏Drumsゲージ.cs:273-281).
    gauge_flash: Option<Texture>,
    gauge_rainbow_timer: f64,
    gauge_line: Option<Texture>,
    gauge_norma_base: Option<Texture>,
    dan_gauge: [Option<Texture>; 4],
    dan_gauge_active: bool,
    gauge_killzone: Option<Texture>,
    gauge_type: tja_core::GaugeType,
    gauge_norma: f32,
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
    pub course_symbols: [Option<Texture>; 7],
    pub course_symbol_pos: (f32, f32),
    /// Large course symbol drawn behind the lane by `CActImplLaneTaiko`.
    /// SimpleStyle uses this as the prominent difficulty backdrop (for
    /// example the large green Normal mark visible above the lane).
    pub course_symbol_backs: [Option<Texture>; 7],
    pub course_symbol_back_pos: (f32, f32),
    /// Gameplay genre label template and fonts from the SimpleStyle skin.
    pub genre_template: Option<Texture>,
    /// `13_GENRE/Songs.png`: the band's light fill drawn over the tinted template (CAct演奏パネル文字列.cs:107, 250-251).
    pub genre_songs: Option<Texture>,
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
    /// `background_down_script` is the app-owned legacy fallback
    /// (`legacy_background_down.lua`), which CAct演奏Drums背景.cs:704 hides in Dan.
    background_down_legacy: bool,
    /// The current course is Dan (`CAct演奏Drums背景.cs:704`, `difficulty != Dan`).
    course_is_dan: bool,
    dan_background_up_path: Option<std::path::PathBuf>,
    dan_background_down_path: Option<std::path::PathBuf>,
    dan_background_active: bool,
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
    balloon_actor_offset: (f32, f32),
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
    /// The 1P gameplay character's CharaScript host (0.7 skins); `None` keeps the legacy draw.
    chara_host: Option<Box<dyn GameplayCharaHost>>,
    /// The host's actions and gogo intros, read once when the host is set.
    chara_available: CharaAvailability,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod gameplay_tests;

#[cfg(test)]
mod gameplay_dan_tests;

#[cfg(test)]
mod compatibility_tests;
#[cfg(test)]
mod dan_c_defaults_tests;
