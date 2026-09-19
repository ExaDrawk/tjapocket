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
        let lane = texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_Main.png")).ok();
        Ok(GameSkin {
            notes,
            judge,
            lane,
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
