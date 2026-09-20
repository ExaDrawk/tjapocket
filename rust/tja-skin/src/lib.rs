//! tja-skin: OpenTaiko skin loading — SkinConfig.ini with recursive
//! `#include`, resolution handling, texture decoding, and per-note sprite
//! cell math matching OpenTaiko's NotesManager (reference commit `56904e4`).

pub mod config;
pub mod result;
pub mod select;
pub mod texture;

use tja_core::NoteType;
use tja_render::{Frame, Texture};

pub use config::SkinConfig;
pub use result::ResultSkin;
pub use select::{genre_index, SelectSkin, SongBar};
pub use texture::{decode_png, from_file, LoadError};

impl GameSkin {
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
        let Some(tex) = &self.judge else { return };
        let rows = 5usize;
        let ch = tex.height / rows;
        if ch == 0 || row >= rows {
            return;
        }
        let (move_value, opacity) = judge_animation_values(elapsed_ms);
        if opacity == 0.0 {
            return;
        }
        let dx = (x + move_value * self.judge_move.0) * gs;
        let dy = (y + move_value * self.judge_move.1) * gs;
        tex.blit_with_opacity(
            frame,
            0,
            row * ch,
            tex.width,
            ch,
            dx,
            dy,
            tex.width as f32 * gs,
            ch as f32 * gs,
            opacity,
        );
    }

    /// Draw the SENote label for `row` above the note top-left (x, y).
    pub fn draw_senote(&self, frame: &mut Frame, row: usize, x: f32, y: f32, gs: f32) {
        let Some(tex) = &self.senotes else { return };
        let (cw, ch) = (self.senote_cell.0 as usize, self.senote_cell.1 as usize);
        if row * ch + ch > tex.height {
            return;
        }
        let dw = cw as f32 * gs;
        let dh = ch as f32 * gs;
        tex.blit(frame, 0, row * ch, cw, ch, x, y, dw, dh);
    }
}

const JUDGE_TOTAL_MS: f32 = 410.0;
const JUDGE_FADE_START_MS: f32 = 360.0;
const JUDGE_FADE_MS: f32 = JUDGE_TOTAL_MS - JUDGE_FADE_START_MS;

/// Returns the reference judge popup's translation multiplier and opacity.
/// The translation is -1 at the start and eases to 0 at 410ms.
fn judge_animation_values(elapsed_ms: f32) -> (f32, f32) {
    let elapsed_ms = elapsed_ms.max(0.0);
    let progress = (elapsed_ms / JUDGE_TOTAL_MS).clamp(0.0, 1.0);
    let move_value = -(1.0 - progress).powi(3);
    let opacity = if elapsed_ms <= JUDGE_FADE_START_MS {
        1.0
    } else {
        ((JUDGE_TOTAL_MS - elapsed_ms) / JUDGE_FADE_MS).clamp(0.0, 1.0)
    };
    (move_value, opacity)
}

/// OpenTaiko Notes.png column layout (NotesManager.NoteTextureColumn):
/// 1=ドン, 2=カッ, 3=大ドン, 4=大カッ, 5=連打, 11=風船. Column 0 is unused
/// by the regular path (DrawNoteTexture uses these columns verbatim).
pub fn note_column(kind: NoteType) -> usize {
    match kind {
        NoteType::Don | NoteType::Kadon => 1,
        NoteType::Kat => 2,
        NoteType::DonBig | NoteType::DonHand => 3,
        NoteType::KatBig | NoteType::KatHand => 4,
        NoteType::Roll => 5,
        NoteType::RollBig => 6,
        NoteType::Balloon | NoteType::Kusudama | NoteType::FuseRoll => 11,
        _ => 1,
    }
}

/// Gameplay sprites cut from an OpenTaiko skin directory.
pub struct GameSkin {
    /// Notes.png: 13 columns x N animation rows of Game_Notes_Size cells.
    pub notes: Texture,
    /// Judge frame texture (Graphics/5_Game/Judge.png), optional.
    pub judge: Option<Texture>,
    /// Lane background (Graphics/5_Game/12_Lane/Background_Main.png), optional.
    pub lane: Option<Texture>,
    /// GOGO lane background swap (12_Lane/Background_GoGo.png), optional.
    pub lane_gogo: Option<Texture>,
    /// SENote labels (Graphics/5_Game/SENotes.png): Game_SENote_Size cells.
    pub senotes: Option<Texture>,
    pub senote_cell: (u32, u32),
    pub senote_offset: (f32, f32),
    /// Judge popup slide (Game_Judge_Move) and position (Game_Judge_X/Y).
    pub judge_move: (f32, f32),
    pub judge_pos: (f32, f32),
    /// Game_Notes_Size = [w, h] per cell (GameConfig.ini).
    pub notes_cell_w: u32,
    pub notes_cell_h: u32,
    /// Skin resolution the coordinates refer to (Resolution=1920,1080).
    pub resolution: (f32, f32),
    /// Combo.png: ten horizontal digit cells for the gameplay combo counter.
    pub combo: Option<Texture>,
    pub combo_cell: (u32, u32),
    pub combo_padding: (f32, f32, f32),
    /// P1 centre position from Game_Taiko_Combo_X/Y.
    pub combo_pos: (f32, f32),
}

impl GameSkin {
    /// Load from a skin directory (SkinConfig.ini + includes + textures).
    pub fn load(dir: &std::path::Path) -> Result<GameSkin, String> {
        let config = SkinConfig::load(dir).map_err(|e| e)?;
        let (cw, ch) = config.size2("Game_Notes_Size", (195, 195));
        let notes =
            texture::from_file(&dir.join("Graphics/5_Game/Notes.png"))
                .map_err(|e| e.to_string())?;
        let judge = texture::from_file(&dir.join("Graphics/5_Game/Judge.png")).ok();
        let lane =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_Main.png")).ok();
        let lane_gogo =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_GoGo.png")).ok();
        let senotes = texture::from_file(&dir.join("Graphics/5_Game/SENotes.png")).ok();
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
        let judge_single = |key: &str, default: f32| -> f32 {
            config
                .get(key)
                .and_then(|v| v.split(',').next())
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default)
        };
        let judge_move = {
            let raw = config.get("Game_Judge_Move");
            let parts: Vec<f32> = raw
                .map(|v| v.split(',').map(|s| s.trim().parse().unwrap_or(0.0)).collect())
                .unwrap_or_default();
            (
                parts.first().copied().unwrap_or(0.0),
                parts.get(1).copied().unwrap_or(30.0),
            )
        };
        let judge_pos = (judge_single("Game_Judge_X", 546.0), judge_single("Game_Judge_Y", 228.0));
        let combo_pos = (
            judge_single("Game_Taiko_Combo_X", 401.0),
            judge_single("Game_Taiko_Combo_Y", 401.0),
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
        Ok(GameSkin {
            notes,
            judge,
            lane,
            lane_gogo,
            senotes,
            senote_cell: (senote_w, senote_h),
            senote_offset,
            judge_move,
            judge_pos,
            notes_cell_w: cw,
            notes_cell_h: ch,
            resolution: config.resolution(),
            combo: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo.png")).ok(),
            combo_cell: config.size2("Game_Taiko_Combo_Size", (60, 72)),
            combo_padding,
            combo_pos,
        })
    }

    /// Draw skin digits centred on the OpenTaiko combo position. Returns true
    /// when Combo.png was available; callers can keep a text fallback for
    /// skins that do not provide the optional asset.
    pub fn draw_combo(&self, frame: &mut Frame, value: u32, gs: f32) -> bool {
        let Some(texture) = &self.combo else {
            return false;
        };
        if value == 0 {
            return true;
        }
        let (cell_w, cell_h) = (self.combo_cell.0 as usize, self.combo_cell.1 as usize);
        if cell_w == 0 || cell_h == 0 || cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let digits = value.to_string();
        let spacing = match digits.len() {
            0 | 1 => cell_w as f32,
            2 => self.combo_padding.0,
            3 => self.combo_padding.1,
            _ => self.combo_padding.2,
        };
        let total_width = cell_w as f32 + spacing * (digits.len().saturating_sub(1) as f32);
        let left = self.combo_pos.0 * gs - total_width * gs / 2.0;
        let top = self.combo_pos.1 * gs - cell_h as f32 * gs / 2.0;
        for (index, digit) in digits.bytes().take(10).enumerate() {
            let digit = (digit.saturating_sub(b'0') as usize).min(9);
            texture.blit(
                frame,
                digit * cell_w,
                0,
                cell_w,
                cell_h,
                left + index as f32 * spacing * gs,
                top,
                cell_w as f32 * gs,
                cell_h as f32 * gs,
            );
        }
        true
    }

    /// Draw the note sprite for `kind` centred at (x, y) scaled so the cell
    /// matches `radius*2` of the circle renderer's space.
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
    ) {
        let cell_w = self.notes_cell_w as f32;
        let cell_h = self.notes_cell_h as f32;
        let target = target_radius * 2.0;
        let scale = target / cell_h;
        let dw = cell_w * scale;
        let dh = cell_h * scale;
        let row = anim_row.min(self.notes.height / self.notes_cell_h as usize - 1);
        self.notes.blit(
            frame,
            column * self.notes_cell_w as usize,
            row * self.notes_cell_h as usize,
            self.notes_cell_w as usize,
            self.notes_cell_h as usize,
            x - dw / 2.0,
            y - dh / 2.0,
            dw,
            dh,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_columns_match_notes_manager() {
        assert_eq!(note_column(NoteType::Don), 1);
        assert_eq!(note_column(NoteType::Kat), 2);
        assert_eq!(note_column(NoteType::DonBig), 3);
        assert_eq!(note_column(NoteType::KatBig), 4);
        assert_eq!(note_column(NoteType::Roll), 5);
        assert_eq!(note_column(NoteType::Balloon), 11);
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
}

#[cfg(test)]
mod local_probe {
    use super::*;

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
                let mut pixels = vec![0u32; 640 * 360];
                let mut frame = Frame::new(&mut pixels, 640, 360);
                assert!(s.draw_combo(&mut frame, 173, 1.0 / 3.0));
                drop(frame);
                assert!(pixels.iter().any(|pixel| *pixel != 0));
            }
            Err(e) => panic!("skin load failed: {e}"),
        }
    }
}
