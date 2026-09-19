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
pub use select::{SelectSkin, SongBar};
pub use texture::{decode_png, from_file, LoadError};

impl GameSkin {
    /// Draw the judge popup row (0=良, 1=可, 2=不可) with slide + fade.
    /// Judge.png is 5 rows of judge text images (CActImplJudgeText).
    pub fn draw_judge_popup(
        &self,
        frame: &mut Frame,
        row: usize,
        x: f32,
        y: f32,
        gs: f32,
        progress: f32,
    ) {
        let Some(tex) = &self.judge else { return };
        let rows = 5usize;
        let ch = tex.height / rows;
        // CubicEaseOut(t) - 1 gives the slide-in offset (OpenTaiko moveValue).
        let t = progress.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3) - 1.0;
        let alpha = if progress < 360.0 / 410.0 {
            255.0
        } else {
            (255.0 * (1.0 - (progress - 360.0 / 410.0) / (50.0 / 410.0))).max(0.0)
        };
        let dx = x * gs + ease * self.judge_move.0 * gs;
        let dy = y * gs + ease * self.judge_move.1 * gs;
        let fade = (alpha / 255.0) as f32;
        let mut blended = tex.clone();
        for px in blended.pixels.iter_mut() {
            let a = (((*px >> 24) & 0xFF) as f32 * fade) as u32;
            *px = (a << 24) | (*px & 0x00FF_FFFF);
        }
        blended.blit(frame, 0, row * ch, tex.width, ch, dx, dy, tex.width as f32 * gs, ch as f32 * gs);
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
        })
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
            Ok(s) => println!("skin ok: notes={}x{} cell={}x{} res={:?}", s.notes.width, s.notes.height, s.notes_cell_w, s.notes_cell_h, s.resolution),
            Err(e) => panic!("skin load failed: {e}"),
        }
    }
}
