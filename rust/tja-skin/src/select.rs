//! Song select skin: background, genre bars and selection frame laid out by
//! SongSelectConfig.ini's 9-slot coordinates (OpenTaiko CStageSongSelect).

#![allow(clippy::items_after_test_module)]

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use tja_render::font::{draw_text, GlyphFont};
use tja_render::ini::parse_hex_color;
use tja_render::{Frame, Texture};

use crate::backdrop::{draw_tiled, GENRE_BACKGROUND_COUNT, GENRE_BACKGROUND_FADE_MS};
use crate::config::SkinConfig;
use crate::fonts::SkinFonts;
use crate::nameplate::NameplateSkin;
use crate::numbers;
use crate::texture;

/// Neutral fallbacks for charts that do not declare a genre. Real entries
/// derive their backdrop from `GENRE` in `SelectSession`.
pub const CUSTOM_CHARTS_BACKGROUND_TYPE: usize = 0;
pub const CUSTOM_CHARTS_BACKGROUND_COLOR: u32 = 0xFFFF_FFFF;
pub const CUSTOM_CHARTS_BAR_COLOR: u32 = 0xFFFF_FFFF;
// Defaults from OpenTaiko CSkin.cs SongSelect_ForeColor/BackColor fields.
const OPEN_TAIKO_DEFAULT_SONG_TEXT_COLORS: [(u32, u32); 8] = [
    (0xFFFF_FFFF, 0xFF01_455B), // J-POP
    (0xFFFF_FFFF, 0xFF99_001F), // Anime
    (0xFFFF_FFFF, 0xFF5B_6278), // Vocaloid
    (0xFFFF_FFFF, 0xFF9D_3800), // Children
    (0xFFFF_FFFF, 0xFF36_6600), // Variety
    (0xFFFF_FFFF, 0xFF87_5600), // Classic
    (0xFFFF_FFFF, 0xFF41_2080), // Game music
    (0xFFFF_FFFF, 0xFF98_0E00), // Namco
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SongBarKind {
    #[default]
    Song,
    Box,
    BackBox,
    Random,
}

/// One song row shown in the bar list.
#[derive(Clone, Debug)]
pub struct SongBar {
    pub kind: SongBarKind,
    pub title: String,
    pub subtitle: String,
    /// Index into the skin's Bar_Genre textures (wraps around).
    pub genre: usize,
    /// Highest course level in the song (0 = unknown).
    pub level: i32,
    /// ASCII course label of the displayed difficulty (ONI/URA/DAN/...).
    pub course: String,
    /// Course index (0=EASY..4=URA, 5=DAN, 6=TOWER) driving the label colour.
    pub course_index: i32,
    /// Levels for the five regular course cards (Easy..Ura), -1 when absent.
    pub levels: [i32; 5],
    /// Base BPM shown in the select information panel.
    pub bpm: i32,
    /// Optional TJA MAKER text shown in the information panel.
    pub maker: String,
    /// OpenTaiko folder-level backdrop and bar styling.
    pub background_type: usize,
    pub background_color: u32,
    pub bar_color: u32,
    /// `(ForeColor, BackColor)` from OpenTaiko's genre-specific text palette.
    pub text_colors: (u32, u32),
    /// Best clear per course in OpenTaiko table form (`CSongSelectTableEntry
    /// .ClearStatuses`, SaveFile.cs L363: `EClearStatus + 1`, so 0 = none,
    /// 1 = assisted, 2 = clear, 3 = full combo, 4 = all perfect).
    pub clears: [i32; 5],
    /// Best score rank per course in OpenTaiko table form
    /// (`CSongSelectTableEntry.ScoreRanks`, SaveFile.cs L362, so 0 = none and
    /// 1..=7 = `score_rank + 1`).
    pub ranks: [i32; 5],
}

/// `displayRegularCrowns` best-course pick (CActSelect曲リスト L2864-2869):
/// the highest course with a non-zero song-select table value.
pub fn best_table_course(values: &[i32; 5]) -> Option<usize> {
    (0..5).rev().find(|&course| values[course] > 0)
}

/// Song-select bar crown sprite column: `(ClearStatuses[best] - 1)` of the
/// 4-column `SongSelect_Crown.png` sheet (L2872-2875).
pub fn crown_cell(table_value: i32) -> usize {
    (table_value - 1).clamp(0, 3) as usize
}

/// Score rank sprite row: `(ScoreRanks[best] - 1)` of the 7-row sheet
/// (L2878-2883; rows follow `CActImplScoreRank` tiers 500k..1M).
pub fn score_rank_cell(table_value: i32) -> usize {
    (table_value - 1).clamp(0, 6) as usize
}

/// Centre-bar crown scale `0.8f + BarAnimeCount / 620f` (L1458).
pub fn center_crown_scale(bar_anime_count: f32) -> f32 {
    0.8 + bar_anime_count / 620.0
}

/// Whole-pixel source span of one sprite sheet cell, so fractional sheet
/// geometries (ScoreRank.png is 299px over 7 rows) keep every cell's full
/// coverage without drifting across the sheet.
pub fn cell_span(start: f32, len: f32, total: usize) -> (usize, usize) {
    let first = (start.round() as usize).min(total);
    let last = ((start + len).round() as usize).clamp(first, total);
    (first, last - first)
}

/// OpenTaiko's current song-list movement; progress is the eased 0..1 value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongScroll {
    pub direction: i32,
    pub progress: f32,
}

/// OpenTaiko's centre-bar settle counter (`ctBarOpen`, 2ms per step).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongBarOpen {
    pub counter: u16,
}

/// OpenTaiko's decide/box-open frame flash (`ctBarFlash`,
/// `Start(0, 2700, 1)`): the upper half of Bar_Select.png fades out while the
/// lower half blinks in 100-tick ramps (CActSelect曲リスト L1339-1372).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarFlash {
    /// Raw `ctBarFlash.CurrentValue` (0..2700, 1ms per tick).
    pub counter: u16,
}

impl BarFlash {
    pub const END_VALUE: u16 = 2700;

    /// `(top, bottom)` frame opacity in 0..=1 for one counter value, following
    /// the C# branches exactly: the top half holds full until 700 and fades
    /// over 700..800; the bottom half runs eight 100-tick ramps and stays dark.
    pub fn frame_alphas(counter: u16) -> (f32, f32) {
        let counter = f32::from(counter.min(Self::END_VALUE));
        let top = (255.0 - (counter - 700.0) * 2.55).clamp(0.0, 255.0) / 255.0;
        let bottom = if counter <= 800.0 {
            let segment = (counter / 100.0) as u32;
            let progress = counter - f32::from(segment as u16) * 100.0;
            let value = if segment.is_multiple_of(2) {
                progress * 2.55
            } else {
                255.0 - progress * 2.55
            };
            value.clamp(0.0, 255.0) / 255.0
        } else {
            0.0
        };
        (top, bottom)
    }
}

/// OpenTaiko's `ctScoreFrameAnime` card breathing (CActSelect曲リスト
/// L1575-1580): a `Start(0, 6000, 1)` TickLoop whose opacity hides for
/// 0..2745, fades in over 2745..3000 and out over 5745..6000.
pub fn score_frame_breathing(counter: u16) -> f32 {
    let counter = f32::from(counter % 6000);
    if counter <= 3000.0 {
        (counter - 2745.0).max(0.0) / 255.0
    } else {
        (255.0 - (counter - 5745.0)).clamp(0.0, 255.0) / 255.0
    }
}

/// OpenTaiko's folder transition counter (`ctBoxOpen`, `Start(200, 2700, 1.3)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxMotion {
    Open,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxTransition {
    pub motion: BoxMotion,
    /// Raw `ctBoxOpen.CurrentValue` (200..2700, interval schedule 1.3/0.65ms).
    pub value: f64,
}

impl BoxTransition {
    /// ctBoxOpen starts at 200; integrate its three interval regions exactly
    /// instead of multiplying an entire skipped frame by the current region.
    pub fn value_at(elapsed_ms: f64) -> f64 {
        let t = if elapsed_ms.is_finite() {
            elapsed_ms.max(0.0)
        } else {
            0.0
        };
        let first = (1300.0 - 200.0) * 1.3;
        let second = (1940.0 - 1300.0) * 0.65;
        if t < first {
            200.0 + (t / 1.3).floor()
        } else if t < first + second {
            1300.0 + ((t - first) / 0.65).floor()
        } else {
            (1940.0 + ((t - first - second) / 1.3).floor()).min(Self::END_VALUE)
        }
    }

    /// Interval OpenTaiko's draw loop applies for the current counter value.
    pub fn tick_interval_ms(value: f64) -> f64 {
        if (1300.0..1940.0).contains(&value) {
            0.65
        } else {
            1.3
        }
    }

    /// `tOpenBOX`/`tCloseBOX` run once the flying bars cover the swap.
    pub const SWAP_VALUE: f64 = 1620.0;
    pub const END_VALUE: f64 = 2700.0;

    /// `DrawBarCenter` openAnime: the centre bar collapses and re-expands.
    pub fn center_open_anime(value: f64) -> f32 {
        if (1300.0..=1940.0).contains(&value) {
            1.0 - (((value - 1300.0) * 0.28125f64).to_radians().sin() as f32)
        } else {
            1.0
        }
    }

    /// Selected-song title opacity across the folder transition.
    pub fn center_title_alpha(value: f64) -> f32 {
        if (1200.0..=1620.0).contains(&value) {
            ((255.0 - (value - 1200.0) * 2.55) as f32).clamp(0.0, 255.0)
        } else if value >= 2000.0 {
            (((value - 2000.0) * 2.55) as f32).clamp(0.0, 255.0)
        } else if value <= 1200.0 {
            255.0
        } else {
            0.0
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectAnimation {
    pub omit_foreground: bool,
    /// Song-list ctDifficultyIn; fades song actors from 1000 to 1255,
    /// while background/header/menu actors keep their original clocks.
    pub difficulty_counter: Option<f64>,
    pub selected_course: Option<usize>,
    pub menu_character: crate::MenuCharacterCue,
    pub scroll: Option<SongScroll>,
    pub center_open: Option<SongBarOpen>,
    pub box_transition: Option<BoxTransition>,
    /// `ctBarFlash` while a decide/folder transition blinks the frame.
    pub bar_flash: Option<BarFlash>,
    /// `ctScoreFrameAnime` loop value (0..6000) while the centre bar is
    /// settled; `None` keeps the plain BarAnimeCount card fade.
    pub score_frame_anime: Option<u16>,
}

pub fn difficulty_content_opacity(counter: f64) -> f32 {
    (255.0 - (counter - 1000.0).max(0.0)).clamp(0.0, 255.0) as f32 / 255.0
}

fn bar_open_progress(counter: u16) -> f32 {
    let counter = counter.min(260) as f32;
    if counter <= 200.0 {
        0.0
    } else {
        (((counter - 200.0) * 1.5).to_radians()).sin()
    }
}

fn animated_slot_position(
    slot: usize,
    scroll: SongScroll,
    slot_x: &[f32],
    slot_y: &[f32],
) -> Option<(f32, f32)> {
    let x = *slot_x.get(slot)?;
    let y = *slot_y.get(slot)?;
    let progress = scroll.progress.clamp(0.0, 1.0);
    if progress >= 1.0 {
        return Some((x, y));
    }
    let start = (slot as i32).checked_add(scroll.direction)?;
    let (start_x, start_y) = (
        *slot_x.get(usize::try_from(start).ok()?)?,
        *slot_y.get(usize::try_from(start).ok()?)?,
    );
    Some((
        start_x + (x - start_x) * progress,
        start_y + (y - start_y) * progress,
    ))
}

/// OpenTaiko draws only the left half of Coin_Slot.png in single-player mode.
pub(crate) fn draw_single_player_coin_slot(frame: &mut Frame, texture: &Texture, gs: f32) {
    let source_width = texture.width / 2;
    texture.blit(
        frame,
        0,
        0,
        source_width,
        texture.height,
        0.0,
        0.0,
        source_width as f32 * gs,
        texture.height as f32 * gs,
    );
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionHudStats {
    pub score_rank_counts: [i32; 7],
    pub crown_counts: [i32; 4],
    pub medals: i32,
}

/// Shared OpenTaiko select/difficulty profile panel. Keeping its assets and
/// coordinate mapping together prevents the two screens from drifting apart.
pub(crate) struct SelectionHud {
    tables: Vec<Option<Texture>>,
    table_dir: std::path::PathBuf,
    table_load_attempted: Vec<bool>,
    coin_slot: Option<Texture>,
    high_score: Option<Texture>,
    board_number: Option<Texture>,
    difficulty_symbol: Option<Texture>,
    table_pos: (f32, f32),
    high_score_pos: (f32, f32),
    difficulty_symbol_pos: (f32, f32),
    board_number_positions: Vec<(f32, f32)>,
    board_number_interval: (f32, f32),
    stats: SelectionHudStats,
}

struct GenreBackgroundLoader {
    requests: Sender<(usize, PathBuf)>,
    ready: Receiver<(usize, Option<Texture>)>,
}

impl GenreBackgroundLoader {
    fn new() -> Option<Self> {
        let (request_tx, request_rx) = mpsc::channel::<(usize, PathBuf)>();
        let (ready_tx, ready_rx) = mpsc::channel::<(usize, Option<Texture>)>();
        std::thread::Builder::new()
            .name("tja-genre-background".into())
            .spawn(move || {
                while let Ok((index, path)) = request_rx.recv() {
                    let texture = texture::from_file(&path).ok();
                    if ready_tx.send((index, texture)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            requests: request_tx,
            ready: ready_rx,
        })
    }

    fn request(&self, index: usize, path: PathBuf) -> bool {
        self.requests.send((index, path)).is_ok()
    }

    fn try_ready(&self) -> Option<(usize, Option<Texture>)> {
        self.ready.try_recv().ok()
    }
}

impl SelectionHud {
    pub(crate) fn empty() -> Self {
        Self {
            tables: Vec::new(),
            table_dir: std::path::PathBuf::new(),
            table_load_attempted: Vec::new(),
            coin_slot: None,
            high_score: None,
            board_number: None,
            difficulty_symbol: None,
            table_pos: (0.0, 0.0),
            high_score_pos: (186.0, 624.0),
            difficulty_symbol_pos: (69.0, 627.0),
            board_number_positions: Vec::new(),
            board_number_interval: (9.0, 0.0),
            stats: SelectionHudStats::default(),
        }
    }

    pub(crate) fn load(dir: &std::path::Path, config: &SkinConfig) -> Self {
        let base = dir.join("Graphics/3_SongSelect");
        let values = |key: &str| {
            config
                .get(key)
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse::<f32>().ok())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        let point = |x_key: &str, y_key: &str, default: (f32, f32)| {
            let x = values(x_key);
            let y = values(y_key);
            (
                x.first().copied().unwrap_or(default.0),
                y.first().copied().unwrap_or(default.1),
            )
        };
        let board_x = values("SongSelect_BoardNumber_1P_X");
        let board_y = values("SongSelect_BoardNumber_1P_Y");

        Self {
            tables: (0..6).map(|_| None).collect(),
            table_dir: base.join("Table"),
            table_load_attempted: vec![false; 6],
            coin_slot: texture::from_file(&base.join("Coin_Slot.png")).ok(),
            high_score: texture::from_file(&base.join("High_Score.png")).ok(),
            board_number: texture::from_file(&base.join("BoardNumber.png")).ok(),
            difficulty_symbol: texture::from_file(&base.join("Difficulty_Cymbol.png")).ok(),
            table_pos: point("SongSelect_Table_X", "SongSelect_Table_Y", (0.0, 0.0)),
            high_score_pos: point(
                "SongSelect_High_Score_X",
                "SongSelect_High_Score_Y",
                (186.0, 624.0),
            ),
            difficulty_symbol_pos: point(
                "SongSelect_High_Score_Difficulty_Cymbol_X",
                "SongSelect_High_Score_Difficulty_Cymbol_Y",
                (69.0, 627.0),
            ),
            board_number_positions: board_x.into_iter().zip(board_y).collect(),
            board_number_interval: {
                let interval = values("SongSelect_BoardNumber_Interval");
                (
                    interval.first().copied().unwrap_or(9.0),
                    interval.get(1).copied().unwrap_or(0.0),
                )
            },
            stats: SelectionHudStats::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_coin_slot(&mut self, coin_slot: Option<Texture>) {
        self.coin_slot = coin_slot;
    }

    /// Live save-file aggregates (rank/crown counts and the medal wallet).
    pub fn set_stats(&mut self, stats: SelectionHudStats) {
        self.stats = stats;
    }

    pub(crate) fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        table_index: usize,
        high_score: Option<(usize, i32)>,
    ) {
        let table_index = table_index.min(5);
        if !self.table_load_attempted.is_empty() && !self.table_load_attempted[table_index] {
            self.table_load_attempted[table_index] = true;
            self.tables[table_index] =
                texture::from_file(&self.table_dir.join(format!("{table_index}.png"))).ok();
        }
        if let Some(table) = self.tables.get(table_index).and_then(Option::as_ref) {
            table.blit(
                frame,
                0,
                0,
                table.width,
                table.height,
                self.table_pos.0 * gs,
                self.table_pos.1 * gs,
                frame.width as f32,
                frame.height as f32,
            );
        }
        if let Some(coin_slot) = &self.coin_slot {
            draw_single_player_coin_slot(frame, coin_slot, gs);
        }
        if let Some(number) = &self.board_number {
            for (index, value) in self
                .stats
                .score_rank_counts
                .iter()
                .chain(&self.stats.crown_counts)
                .copied()
                .enumerate()
            {
                self.draw_board_number(number, frame, index, value, gs);
            }
            self.draw_board_number(number, frame, 11, self.stats.medals, gs);
        }

        let Some((course, score)) = high_score else {
            return;
        };
        if let Some(plate) = &self.high_score {
            let x = self.high_score_pos.0 * gs - plate.width as f32 * gs / 2.0;
            let y = self.high_score_pos.1 * gs - plate.height as f32 * gs / 2.0;
            plate.blit(
                frame,
                0,
                0,
                plate.width,
                plate.height,
                x,
                y,
                plate.width as f32 * gs,
                plate.height as f32 * gs,
            );
        }
        if let Some(symbol) = &self.difficulty_symbol {
            let symbol_width = symbol.width / 5;
            if symbol_width > 0 {
                let source_x = course.min(4) * symbol_width;
                let x = self.difficulty_symbol_pos.0 * gs - symbol_width as f32 * gs / 2.0;
                let y = self.difficulty_symbol_pos.1 * gs - symbol.height as f32 * gs / 2.0;
                symbol.blit(
                    frame,
                    source_x,
                    0,
                    symbol_width,
                    symbol.height,
                    x,
                    y,
                    symbol_width as f32 * gs,
                    symbol.height as f32 * gs,
                );
            }
        }
        if let Some(number) = &self.board_number {
            self.draw_board_number(number, frame, 12, score, gs);
        }
    }

    fn draw_board_number(
        &self,
        texture: &Texture,
        frame: &mut Frame,
        index: usize,
        value: i32,
        gs: f32,
    ) {
        if let Some(&(x, y)) = self.board_number_positions.get(index) {
            numbers::draw_number_with_offsets(
                texture,
                frame,
                value,
                x,
                y,
                self.board_number_interval,
                gs,
            );
        }
    }
}

fn nearest_score_course(song: &SongBar) -> usize {
    const DEFAULT_COURSE: usize = 1;
    song.levels
        .iter()
        .enumerate()
        .filter(|(_, level)| **level >= 0)
        .min_by_key(|(index, _)| (index.abs_diff(DEFAULT_COURSE), *index))
        .map(|(index, _)| index)
        .unwrap_or_else(|| song.course_index.clamp(0, 4) as usize)
}

/// OpenTaiko course label colours (index 0..6).
pub fn course_color(index: i32) -> u32 {
    match index {
        0 => 0xFF66_CC66, // EASY  (green)
        1 => 0xFFFF_CC44, // NORMAL (gold)
        2 => 0xFFFF_9944, // HARD  (orange)
        3 => 0xFFFF_5544, // ONI   (red)
        4 => 0xFFCC_66FF, // URA   (purple)
        5 => 0xFF66_66FF, // DAN   (blue)
        _ => 0xFF66_CCCC, // TOWER (teal)
    }
}

fn open_taiko_text_genre_index(genre: &str) -> Option<usize> {
    // OpenTaiko CStrジャンルtoNum.ForAC15; this differs from the skin bar index.
    match genre.trim().to_ascii_lowercase().as_str() {
        "ポップス" | "j-pop" | "pops" | "jpop" => Some(0),
        "アニメ" => Some(1),
        "ボーカロイド" | "vocaloid" => Some(2),
        "キッズ" | "どうよう" => Some(3),
        "バラエティ" => Some(4),
        "クラシック" => Some(5),
        "ゲームバラエティ" | "ゲームミュージック" => Some(6),
        "ナムコオリジナル" => Some(7),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_menu_loads_only_song_select_character_and_latches_its_scene_epoch() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut skin = SelectSkin::load(&root).unwrap();
        assert!(skin.menu_character.is_some());
        assert_eq!(skin.menu_character_epoch_ms(), None);
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        skin.draw(&mut frame, 1.0, &[], 0, 8_000_000.0);
        assert_eq!(skin.menu_character_epoch_ms(), Some(8_000_000.0));
        skin.draw(&mut frame, 1.0, &[], 0, 8_000_022.0);
        assert_eq!(skin.menu_character_epoch_ms(), Some(8_000_000.0));
        assert!(frame.pixels[330 * 1280..610 * 1280]
            .iter()
            .any(|pixel| *pixel != 0));
    }
    #[test]
    fn box_counter_crosses_interval_boundaries_without_refresh_rate_drift() {
        use super::BoxTransition as B;
        assert_eq!(B::value_at(0.0), 200.0);
        assert_eq!(B::value_at(1430.0), 1300.0);
        assert_eq!(B::value_at(1846.0), 1940.0);
        assert_eq!(B::value_at(2834.0), 2700.0);
        assert_eq!(B::value_at(10000.0), 2700.0);
        assert_eq!(B::value_at(1638.0), 1620.0);
    }
    use super::{
        animated_slot_position, bar_open_progress, genre_index, Frame, SelectSkin, SongBar,
        SongBarKind, SongScroll, CUSTOM_CHARTS_BACKGROUND_COLOR, CUSTOM_CHARTS_BAR_COLOR,
    };
    use std::path::Path;
    use tja_render::Texture;

    #[test]
    fn maps_tja_genres_to_open_taiko_backgrounds() {
        assert_eq!(genre_index("Anime"), 1);
        assert_eq!(genre_index("ゲームバラエティ"), 2);
        assert_eq!(genre_index("Namco Original"), 3);
        assert_eq!(genre_index("ボーカロイド"), 7);
        assert_eq!(genre_index("10"), 10);
        assert_eq!(genre_index("unknown"), 0);
    }

    #[test]
    fn bundled_carousel_uses_open_taiko_scroll_interval_and_fades_selection_frame() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        assert_eq!(skin.scroll_duration_ms(), 120.0);
        assert!(!skin.select_skip_fade);
    }

    #[test]
    fn bundled_song_title_colors_follow_opentaiko_ac15_genre_palette() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        assert_eq!(
            skin.song_text_colors("ナムコオリジナル"),
            (0xFFFF_FFFF, 0xFF98_0E00)
        );
        assert_eq!(
            skin.song_text_colors("ゲームバラエティ"),
            (0xFFFF_FFFF, 0xFF41_2080)
        );
        assert_eq!(skin.song_text_colors("未分類"), (0xFFFF_FFFF, 0xFF00_0000));
    }

    #[test]
    fn center_bar_open_uses_the_skin_distance_and_opentaiko_counter_curve() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        assert_eq!(skin.bar_center_move, (0.0, 93.0));
        assert!(!skin.shorten_frame_fade);
        assert_eq!(bar_open_progress(0), 0.0);
        assert_eq!(bar_open_progress(200), 0.0);
        assert!((bar_open_progress(230) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
        assert!((bar_open_progress(260) - 1.0).abs() < 0.001);
    }

    #[test]
    fn title_palette_uses_opentaiko_genre_colors_and_defaults_unknown_genres() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        assert_eq!(
            skin.song_text_colors("ナムコオリジナル"),
            (0xFFFF_FFFF, 0xFF98_0E00)
        );
        assert_eq!(
            skin.song_text_colors("ゲームバラエティ"),
            (0xFFFF_FFFF, 0xFF41_2080)
        );
        assert_eq!(skin.song_text_colors("未分類"), (0xFFFF_FFFF, 0xFF00_0000));
    }

    #[test]
    fn carousel_rows_follow_open_taiko_easing_and_hide_the_entering_edge() {
        let xs = [0.0, 10.0, 20.0, 30.0, 40.0];
        let ys = [0.0, 15.0, 30.0, 45.0, 60.0];
        let transition = |direction, progress| SongScroll {
            direction,
            progress,
        };

        assert_eq!(
            animated_slot_position(2, transition(1, 0.0), &xs, &ys),
            Some((30.0, 45.0)),
            "the next entry begins one slot beyond its destination"
        );
        let halfway =
            animated_slot_position(2, transition(1, std::f32::consts::FRAC_1_SQRT_2), &xs, &ys)
                .expect("visible row");
        assert!((halfway.0 - 22.928932).abs() < 0.001);
        assert!((halfway.1 - 34.3934).abs() < 0.001);
        assert_eq!(
            animated_slot_position(2, transition(-1, 0.0), &xs, &ys),
            Some((10.0, 15.0))
        );
        assert_eq!(
            animated_slot_position(4, transition(1, 0.5), &xs, &ys),
            None
        );
        assert_eq!(
            animated_slot_position(4, transition(1, 1.0), &xs, &ys),
            Some((40.0, 60.0))
        );
    }

    #[test]
    fn selected_frame_draws_over_the_bar_and_is_hidden_while_scrolling() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        skin.nameplate_skin = None;
        skin.bar_center_move = (0.0, 0.0);
        skin.background = Texture::solid(320, 180, 0xFF00_0000);
        for background in &mut skin.genre_backgrounds {
            *background = None;
        }
        skin.genre_background_load_attempted.fill(true);
        skin.song_panel = None;
        skin.header = None;
        skin.selection_hud = super::SelectionHud::empty();
        skin.frame_score = None;
        skin.level_number = None;
        skin.bar_genres = vec![Texture::solid(2, 2, 0xFF00_00FF)];
        skin.bar_genre_overlay = None;
        skin.bar_size = (100.0, 100.0);
        skin.slot_x = vec![20.0, 110.0, 200.0];
        skin.slot_y = vec![20.0; 3];
        skin.bar_select = Some(Texture::solid(2, 2, 0xFFFF_0000));
        skin.select_pos = (110.0, 20.0);
        skin.select_size = Some((100.0, 100.0));

        let song = || SongBar {
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpm: 120,
            maker: String::new(),
            background_type: 0,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let songs = [song(), song(), song()];
        let mut stable = vec![0; 320 * 180];
        skin.draw(
            &mut Frame::new(&mut stable, 320, 180),
            1.0,
            &songs,
            1,
            1_000.0,
        );
        assert_eq!(stable[25 * 320 + 115], 0xFFFF_0000);

        let mut moving = vec![0; 320 * 180];
        skin.draw_scrolling(
            &mut Frame::new(&mut moving, 320, 180),
            1.0,
            &songs,
            1,
            1_000.0,
            Some(SongScroll {
                direction: 1,
                progress: 0.0,
            }),
        );
        assert_eq!(moving[25 * 320 + 115], 0xFF00_00FF);
    }

    #[test]
    fn bar_flash_alphas_follow_the_opentaiko_counter_branches() {
        use super::BarFlash;
        // Top half: full until 700, one 100-tick fade, dark afterwards.
        assert_eq!(BarFlash::frame_alphas(0), (1.0, 0.0));
        assert_eq!(BarFlash::frame_alphas(700), (1.0, 1.0));
        assert_eq!(BarFlash::frame_alphas(750).0, 0.5);
        assert_eq!(BarFlash::frame_alphas(800), (0.0, 0.0));
        assert_eq!(BarFlash::frame_alphas(1_500), (0.0, 0.0));
        assert_eq!(BarFlash::frame_alphas(2_699), (0.0, 0.0));
        // Bottom half: eight 100-tick ramps alternating up and down.
        assert_eq!(BarFlash::frame_alphas(100), (1.0, 1.0));
        assert_eq!(BarFlash::frame_alphas(200), (1.0, 0.0));
        assert_eq!(BarFlash::frame_alphas(300), (1.0, 1.0));
        assert_eq!(BarFlash::frame_alphas(400), (1.0, 0.0));
        assert_eq!(BarFlash::frame_alphas(500), (1.0, 1.0));
        assert_eq!(BarFlash::frame_alphas(600), (1.0, 0.0));
        assert_eq!(BarFlash::frame_alphas(50).1, 0.5);
        assert_eq!(BarFlash::frame_alphas(150).1, 0.5);
        assert_eq!(BarFlash::frame_alphas(250).1, 0.5);
    }

    #[test]
    fn score_frame_breathing_matches_the_opentaiko_6000_tick_loop() {
        assert_eq!(super::score_frame_breathing(0), 0.0);
        assert_eq!(super::score_frame_breathing(2_744), 0.0);
        assert_eq!(super::score_frame_breathing(2_745), 0.0);
        assert!((super::score_frame_breathing(2_872) - 127.0 / 255.0).abs() < 0.01);
        assert_eq!(super::score_frame_breathing(3_000), 1.0);
        assert_eq!(super::score_frame_breathing(5_745), 1.0);
        assert!((super::score_frame_breathing(5_872) - 128.0 / 255.0).abs() < 0.01);
        assert_eq!(
            super::score_frame_breathing(6_000),
            0.0,
            "TickLoop wraps to 0"
        );
        assert_eq!(
            super::score_frame_breathing(9_000),
            1.0,
            "counter keeps looping"
        );
    }

    #[test]
    fn bar_select_flashes_both_halves_during_ctbarflash() {
        let mut skin = SelectSkin::empty();
        skin.bar_center_move = (0.0, 0.0);
        skin.background = Texture::solid(320, 180, 0xFF00_0000);
        skin.slot_x = vec![20.0, 110.0, 200.0];
        skin.slot_y = vec![20.0; 3];
        skin.bar_size = (100.0, 100.0);
        skin.bar_genres = vec![Texture::solid(2, 2, 0xFF00_00FF)];
        // Bar_Select.png: upper half red (normal frame), lower half blue (flash).
        skin.bar_select = Some(Texture::from_argb(
            2,
            2,
            vec![0xFFFF_0000, 0xFFFF_0000, 0xFF00_00FF, 0xFF00_00FF],
        ));
        skin.select_pos = (110.0, 20.0);
        skin.select_size = Some((100.0, 100.0));
        let song = SongBar {
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpm: 120,
            maker: String::new(),
            background_type: 0,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let songs = [song.clone(), song.clone(), song];
        let mut render = |flash: Option<super::BarFlash>| {
            let mut pixels = vec![0; 320 * 180];
            let mut frame = Frame::new(&mut pixels, 320, 180);
            skin.draw_animated(
                &mut frame,
                1.0,
                &songs,
                1,
                1_000.0,
                super::SelectAnimation {
                    bar_flash: flash,
                    ..Default::default()
                },
            );
            pixels
        };
        // Sample clear of the neighbouring carousel bars (x 20..120, 200..300).
        let sample = |pixels: &[u32]| pixels[25 * 320 + 150];
        let settled = render(None);
        assert_eq!(sample(&settled), 0xFFFF_0000, "red frame when idle");
        assert_eq!(
            sample(&render(Some(super::BarFlash { counter: 0 }))),
            0xFFFF_0000
        );
        assert_eq!(
            sample(&render(Some(super::BarFlash { counter: 100 }))),
            0xFF00_00FF,
            "the flash frame fully replaces the selection frame at the first peak"
        );
        assert_eq!(
            sample(&render(Some(super::BarFlash { counter: 800 }))),
            0xFF00_0000,
            "both halves are dark once the blink finishes"
        );
        assert_eq!(
            sample(&render(Some(super::BarFlash { counter: 50 }))),
            0xFF7F_007F,
            "the lower half blends over the upper at half opacity"
        );
    }

    #[test]
    fn difficulty_in_fades_song_actors_but_keeps_header_and_backdrop() {
        let mut skin = SelectSkin::empty();
        skin.background = Texture::solid(12, 8, 0xFF0000FF);
        skin.header = Some(Texture::from_argb(
            12,
            8,
            (0..96)
                .map(|i| if i == 95 { 0xFF00FF00 } else { 0 })
                .collect(),
        ));
        skin.slot_x = vec![0.0, 4.0, 8.0];
        skin.slot_y = vec![2.0; 3];
        skin.bar_size = (1.0, 1.0);
        skin.bar_center_move = (0.0, 0.0);
        skin.bar_genres = vec![Texture::solid(1, 1, 0xFFFF0000)];
        skin.bar_select = Some(Texture::solid(1, 2, 0xFFFFFFFF));
        skin.select_pos = (11.0, 6.0);
        let songs = [SongBar {
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1; 5],
            bpm: 120,
            maker: String::new(),
            background_type: 0,
            background_color: 0xFFFFFFFF,
            bar_color: 0xFFFFFFFF,
            text_colors: (0xFFFFFFFF, 0xFF000000),
            clears: [0; 5],
            ranks: [0; 5],
        }];
        for counter in [999.0, 1000.0, 1127.0, 1255.0, 3200.0] {
            let alpha = super::difficulty_content_opacity(counter);
            let mut pixels = [0; 96];
            skin.draw_animated(
                &mut Frame::new(&mut pixels, 12, 8),
                1.0,
                &songs,
                0,
                8400.0 + counter,
                super::SelectAnimation {
                    difficulty_counter: Some(counter),
                    ..Default::default()
                },
            );
            assert_eq!(
                pixels[24],
                tja_render::blend_colors(0xFF0000FF, 255, 0, 0, alpha)
            );
            assert_eq!(
                pixels[95], 0xFF00FF00,
                "header must not fade with song bars"
            );
            assert_eq!(
                pixels[0], 0xFF0000FF,
                "background is outside the fade scope"
            );
            assert_eq!(
                pixels[83], 0xFF0000FF,
                "selected frame must not reappear after flash ends"
            );
        }
    }

    #[test]
    fn genre_backdrops_load_only_current_and_transition_categories() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        assert!(skin.genre_backgrounds.iter().all(Option::is_none));
        let song = |genre| SongBar {
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpm: 120,
            maker: String::new(),
            background_type: genre,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let songs = [song(1), song(5)];
        let mut pixels = vec![0; 320 * 180];
        let mut draw = |skin: &mut SelectSkin, cursor: usize, now_ms: f64| {
            // The genre backdrop decodes on a loader thread; keep polling
            // (bounded) so the test does not depend on decode latency.
            for wait in 0..200 {
                {
                    let mut frame = Frame::new(&mut pixels, 320, 180);
                    skin.draw(&mut frame, 1.0 / 6.0, &songs, cursor, now_ms);
                }
                let settled = match cursor {
                    0 => skin.genre_backgrounds[1].is_some(),
                    _ if now_ms < 1_500.0 => {
                        skin.genre_backgrounds[1].is_some() && skin.genre_backgrounds[5].is_some()
                    }
                    _ => skin.genre_backgrounds[1].is_none(),
                };
                if settled || wait == 199 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        draw(&mut skin, 0, 1_000.0);
        assert!(skin.genre_backgrounds[1].is_some());
        assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 1);

        draw(&mut skin, 1, 1_100.0);
        assert!(skin.genre_backgrounds[1].is_some());
        assert!(skin.genre_backgrounds[5].is_some());
        assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 2);

        draw(&mut skin, 1, 1_700.0);
        assert!(skin.genre_backgrounds[1].is_none());
        assert!(skin.genre_backgrounds[5].is_some());
        assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 1);
    }

    fn draw_select_title(title: &str) -> (Vec<u32>, usize, f32) {
        let skin_dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin = SelectSkin::load(&skin_dir).expect("bundled OpenTaiko select skin");
        assert!(
            skin.title_font.is_some(),
            "bundled Japanese title font loads"
        );
        skin.nameplate_skin = None;

        let width = 720;
        let height = 405;
        let scale = width as f32 / 1920.0;
        let center = skin.slot_y.len() / 2;
        let anchor_y =
            (skin.slot_y[center] + skin.title_offset.1 - skin.bar_center_move.1 / 1.1) * scale;
        let mut pixels = vec![0; width * height];
        let make_song = |title: &str| SongBar {
            kind: SongBarKind::Song,
            title: title.to_string(),
            subtitle: String::new(),
            genre: 4,
            level: 10,
            course: "ONI".to_string(),
            course_index: 3,
            levels: [-1, -1, -1, 10, -1],
            bpm: 280,
            maker: String::new(),
            background_type: 4,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let mut songs = vec![make_song(""); skin.slot_y.len()];
        songs[center] = make_song(title);
        {
            let mut frame = Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, scale, &songs, center, 10_000.0);
        }
        (pixels, width, anchor_y)
    }

    #[test]
    fn japanese_song_title_is_visible_and_centered_on_opentaiko_bar_offset() {
        let (with_title, width, anchor_y) = draw_select_title("まださいたま2000");
        let (without_title, _, _) = draw_select_title("");
        let changed_pixels: Vec<_> = with_title
            .iter()
            .zip(&without_title)
            .enumerate()
            .filter_map(|(index, (with, without))| (with != without).then_some(index))
            .collect();

        assert!(
            !changed_pixels.is_empty(),
            "Japanese chart title must render"
        );
        let min_y = changed_pixels
            .iter()
            .map(|index| index / width)
            .min()
            .unwrap();
        let max_y = changed_pixels
            .iter()
            .map(|index| index / width)
            .max()
            .unwrap();
        let rendered_center_y = (min_y + max_y) as f32 / 2.0;
        assert!(
            (rendered_center_y - anchor_y).abs() <= 4.0,
            "OpenTaiko title offset is a vertical center anchor: rendered center={rendered_center_y}, anchor={anchor_y}"
        );
    }

    #[test]
    fn short_song_list_wraps_neighbor_bars_like_open_taiko() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut single_skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        let mut repeated_skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        single_skin.nameplate_skin = None;
        repeated_skin.nameplate_skin = None;
        let song = SongBar {
            kind: SongBarKind::Song,
            title: "まださいたま2000".to_string(),
            subtitle: String::new(),
            genre: 4,
            level: 10,
            course: "ONI".to_string(),
            course_index: 3,
            levels: [-1, -1, -1, 10, -1],
            bpm: 280,
            maker: String::new(),
            background_type: 4,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let width = 720;
        let height = 405;
        let scale = width as f32 / 1920.0;
        let center = single_skin.slot_y.len() / 2;
        let repeated = vec![song.clone(); single_skin.slot_y.len()];
        let mut single_pixels = vec![0; width * height];
        let mut repeated_pixels = vec![0; width * height];
        {
            let mut frame = Frame::new(&mut single_pixels, width, height);
            single_skin.draw(&mut frame, scale, &[song], 0, 10_000.0);
        }
        {
            let mut frame = Frame::new(&mut repeated_pixels, width, height);
            repeated_skin.draw(&mut frame, scale, &repeated, center, 10_000.0);
        }
        assert_eq!(
            single_pixels, repeated_pixels,
            "OpenTaiko wraps side bars when the current song list is shorter than the visible slots"
        );
    }

    #[test]
    fn random_rows_use_the_random_skin_bar_instead_of_a_genre_bar() {
        let mut skin = SelectSkin::empty();
        skin.bar_center_move = (0.0, 0.0);
        skin.slot_x = vec![2.0];
        skin.slot_y = vec![2.0];
        skin.bar_size = (6.0, 6.0);
        skin.bar_genres = vec![Texture::solid(6, 6, 0xFF00_FF00)];
        skin.bar_random = Some(Texture::solid(6, 6, 0xFFFF_0000));
        let song = SongBar {
            kind: SongBarKind::Random,
            title: "Random Song".into(),
            subtitle: String::new(),
            genre: 0,
            level: 0,
            course: String::new(),
            course_index: 0,
            levels: [-1; 5],
            bpm: 0,
            maker: String::new(),
            background_type: 0,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF00_0000),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let (width, height) = (12, 12);
        let mut pixels = vec![0; width * height];
        {
            let mut frame = Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, 1.0, &[song], 0, 0.0);
        }
        assert_eq!(pixels[4 * width + 4], 0xFFFF_0000);
    }

    #[test]
    fn single_player_coin_slot_does_not_draw_the_two_player_half() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin = SelectSkin::empty();
        skin.slot_x = vec![0.0];
        skin.slot_y = vec![0.0];
        skin.selection_hud.set_coin_slot(Some(
            super::texture::from_file(&dir.join("Graphics/3_SongSelect/Coin_Slot.png"))
                .expect("bundled Coin_Slot.png"),
        ));
        let (width, height) = (1920, 1080);
        let background = 0xFF10_1010;
        skin.background = Texture::solid(4, 4, background);
        let mut pixels = vec![0; width * height];
        {
            let mut frame = Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, 1.0, &[], 0, 0.0);
        }
        assert_ne!(
            pixels[530 * width + 100],
            background,
            "1P coin slot remains visible"
        );
        assert_eq!(
            pixels[530 * width + 1800],
            background,
            "2P coin slot stays hidden"
        );
    }

    #[test]
    fn select_and_difficulty_hud_draw_open_taiko_profile_numbers_at_configured_slots() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let config = crate::config::SkinConfig::load(&dir).expect("bundled skin config");
        let mut hud = super::SelectionHud::load(&dir, &config);
        assert_eq!(hud.board_number_positions.len(), 13);
        assert_eq!(hud.board_number_positions[11], (111.0, 529.0));
        assert_eq!(hud.board_number_positions[12], (171.0, 622.0));
        assert!(!hud.table_load_attempted[1]);
        assert!(!hud.table_load_attempted[0]);

        let (width, height) = (1920, 1080);
        let mut pixels = vec![0xFF10_1010; width * height];
        {
            let mut frame = Frame::new(&mut pixels, width, height);
            hud.draw(&mut frame, 1.0, 1, Some((1, 0)));
        }

        assert!(hud.tables[1].is_some(), "default-course table is loaded");
        assert!(hud.table_load_attempted[1]);
        assert!(
            !hud.table_load_attempted[0],
            "other course tables stay lazy"
        );
        let mut without_numbers = vec![0xFF10_1010; width * height];
        let digits = hud.board_number.take();
        {
            let mut frame = Frame::new(&mut without_numbers, width, height);
            hud.draw(&mut frame, 1.0, 1, Some((1, 0)));
        }
        hud.board_number = digits;
        let digit_width = hud.board_number.as_ref().unwrap().width / 10;
        let digit_height = hud.board_number.as_ref().unwrap().height;
        for slot in [0, 11, 12] {
            let (x, y) = hud.board_number_positions[slot];
            let (x, y) = (x as usize, y as usize);
            assert!(
                (0..digit_height).any(|dy| {
                    (0..digit_width).any(|dx| {
                        pixels[(y + dy) * width + x + dx]
                            != without_numbers[(y + dy) * width + x + dx]
                    })
                }),
                "zero rendered at board slot {slot}"
            );
        }
    }

    #[test]
    fn only_the_selected_song_bar_draws_its_subtitle() {
        let dir =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin = SelectSkin::load(&dir).expect("bundled OpenTaiko select skin");
        skin.nameplate_skin = None;
        skin.genre_background_loader = None;
        skin.genre_background_load_attempted.fill(true);
        let song = |title: &str, subtitle: &str| SongBar {
            kind: SongBarKind::Song,
            title: title.into(),
            subtitle: subtitle.into(),
            genre: 4,
            level: 10,
            course: "ONI".into(),
            course_index: 3,
            levels: [-1, -1, -1, 10, -1],
            bpm: 280,
            maker: String::new(),
            background_type: 4,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears: [0; 5],
            ranks: [0; 5],
        };
        let width = 720;
        let height = 405;
        let scale = width as f32 / 1920.0;
        let render = |skin: &mut SelectSkin, songs: &[SongBar]| {
            let mut pixels = vec![0; width * height];
            let mut frame = Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, scale, songs, 1, 10_000.0);
            pixels
        };
        let base = [song("left", ""), song("center", ""), song("right", "")];
        let baseline = render(&mut skin, &base);
        let side_subtitle = [
            song("left", "SIDE SUBTITLE"),
            base[1].clone(),
            base[2].clone(),
        ];
        assert_eq!(baseline, render(&mut skin, &side_subtitle));
        let selected_subtitle = [
            base[0].clone(),
            song("center", "CENTER SUBTITLE"),
            base[2].clone(),
        ];
        assert_ne!(baseline, render(&mut skin, &selected_subtitle));
    }

    #[test]
    fn crown_cells_follow_the_opentaiko_table_values() {
        use super::{best_table_course, center_crown_scale, crown_cell, score_rank_cell};
        // displayRegularCrowns L2864-2869 picks the highest course recorded.
        assert_eq!(best_table_course(&[0, 2, 4, 0, 0]), Some(2));
        assert_eq!(best_table_course(&[1, 0, 0, 3, 0]), Some(3));
        assert_eq!(best_table_course(&[0; 5]), None);
        // Crown column = ClearStatuses[best] - 1 of 4 (L2875).
        assert_eq!(crown_cell(1), 0, "assisted clear");
        assert_eq!(crown_cell(2), 1, "clear");
        assert_eq!(crown_cell(3), 2, "full combo");
        assert_eq!(crown_cell(4), 3, "all perfect");
        // Score rank row = ScoreRanks[best] - 1 of 7 (L2880-2882).
        assert_eq!(score_rank_cell(1), 0, "500k tier");
        assert_eq!(score_rank_cell(7), 6, "1M tier");
        // L1458: centre scale 0.8f + BarAnimeCount / 620f.
        assert_eq!(center_crown_scale(0.0), 0.8);
        assert!((center_crown_scale(1.0) - 0.8 - 1.0 / 620.0).abs() < 1e-6);
    }

    #[test]
    fn cell_span_snaps_fractional_sheet_rows_without_drift() {
        // ScoreRank.png is 299px over 7 rows (42.71px cells).
        assert_eq!(super::cell_span(0.0, 299.0 / 7.0, 299), (0, 43));
        assert_eq!(
            super::cell_span(6.0 * 299.0 / 7.0, 299.0 / 7.0, 299),
            (256, 43)
        );
        // Out-of-range table values collapse to empty spans inside the sheet.
        assert_eq!(super::cell_span(9.0 * 40.0, 40.0, 299), (299, 0));
        assert_eq!(super::cell_span(-2.0 * 40.0, 40.0, 299), (0, 0));
    }

    #[test]
    fn bundled_nijiiro_skin_reads_the_regular_crown_offsets() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let skin = SelectSkin::load(&dir).expect("bundled Nijiiro select skin");
        // TjaPocketCompatibility.ini SongSelect_RegularCrowns_*.
        assert_eq!(skin.regular_crowns_offset, (30.0, 30.0));
        assert_eq!(skin.crown_mark_offset, (0.0, 0.0));
        assert_eq!(skin.rank_mark_offset, (0.0, 30.0));
        assert!(skin.song_select_crown.is_some());
        assert!(skin.song_select_score_rank.is_some());

        // The SimpleStyle port keeps its 1080p values in SongSelectConfig.ini
        // (SongSelect_RegularCrowns_Offset_X=45,903) and ships the same sheets.
        let simple =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let skin = SelectSkin::load(&simple).expect("bundled SimpleStyle select skin");
        assert_eq!(skin.regular_crowns_offset, (45.0, 45.0));
        assert_eq!(skin.crown_mark_offset, (0.0, 0.0));
        assert_eq!(
            skin.rank_mark_offset,
            (0.0, 45.0),
            "1080p-scaled rank offset"
        );
        assert!(skin.song_select_crown.is_some());
        assert!(skin.song_select_score_rank.is_some());
    }

    #[test]
    fn regular_crowns_draw_best_crown_and_rank_marks_on_the_bars() {
        let mut skin = SelectSkin::empty();
        skin.bar_center_move = (0.0, 0.0);
        skin.background = Texture::solid(320, 180, 0xFF00_0000);
        for background in &mut skin.genre_backgrounds {
            *background = None;
        }
        skin.genre_background_load_attempted.fill(true);
        skin.song_panel = None;
        skin.header = None;
        skin.selection_hud = super::SelectionHud::empty();
        skin.frame_score = None;
        skin.level_number = None;
        skin.bar_genres = vec![Texture::solid(2, 2, 0xFF00_00FF)];
        skin.bar_genre_overlay = None;
        skin.bar_select = None;
        skin.bar_size = (100.0, 100.0);
        skin.slot_x = vec![20.0, 110.0, 200.0];
        skin.slot_y = vec![20.0; 3];
        // Four crown columns, seven rank rows of solid distinct pixels.
        skin.song_select_crown = Some(Texture::from_argb(8, 2, vec![0xFF00_FF00; 16]));
        skin.song_select_score_rank = Some(Texture::from_argb(4, 14, vec![0xFF00_FFFF; 56]));

        let song = |clears: [i32; 5], ranks: [i32; 5]| SongBar {
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpm: 120,
            maker: String::new(),
            background_type: 0,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            text_colors: (0xFFFF_FFFF, 0xFF20_2020),
            clears,
            ranks,
        };
        let (width, height) = (320usize, 180usize);
        let mut render = |songs: &[SongBar]| {
            let mut pixels = vec![0; width * height];
            skin.draw(
                &mut Frame::new(&mut pixels, width, height),
                1.0,
                songs,
                1,
                1_000.0,
            );
            pixels
        };

        // Side slot 0: mark anchor = bar (20, 20) + RegularCrowns (30, 30).
        // Crown cell 3 (all perfect) centred at (50, 50), 0.8 scale. The
        // settled centre bar (slot 1 at x=110) uses the BarAnimeCount==1
        // scale from L1458.
        let (perfect, rainbow) = ([0, 0, 0, 0, 4], [0, 0, 0, 0, 7]);
        let cleared = [
            song(perfect, rainbow),
            song(perfect, rainbow),
            song(perfect, rainbow),
        ];
        let pixels = render(&cleared);
        assert_eq!(pixels[50 * width + 49], 0xFF00_FF00, "side bar crown");
        // Rank mark rides ScoreRank_Offset[1] = (0, 30): centred at (50, 80).
        assert_eq!(pixels[80 * width + 48], 0xFF00_FFFF, "side bar score rank");
        assert_eq!(pixels[50 * width + 140], 0xFF00_FF00, "centre bar crown");

        // A song without records draws no marks (L2871/L2878 best >= 0).
        let unplayed = [
            song([0; 5], [0; 5]),
            song([0; 5], [0; 5]),
            song([0; 5], [0; 5]),
        ];
        let pixels = render(&unplayed);
        assert_ne!(pixels[50 * width + 49], 0xFF00_FF00);
        assert_ne!(pixels[80 * width + 48], 0xFF00_FFFF);
    }
}

/// OpenTaiko's built-in genre-to-texture mapping used by the song-select
/// backdrop and genre bars. Numeric values are accepted for old callers that
/// already normalized the TJA metadata.
pub fn genre_index(genre: &str) -> usize {
    let value = genre.trim();
    if let Ok(index) = value.parse::<usize>() {
        return index.min(GENRE_BACKGROUND_COUNT - 1);
    }
    match value.to_ascii_lowercase().as_str() {
        "anime" | "アニメ" => 1,
        "game" | "ゲーム" | "ゲームバラエティ" | "game variety" => 2,
        "namco" | "ナムコオリジナル" | "namco original" => 3,
        "classic" | "クラシック" => 4,
        "variety" | "バラエティ" => 5,
        "kids" | "キッズ" => 6,
        "vocaloid" | "ボーカロイド" => 7,
        "recent" | "最近遊んだ曲" => 8,
        _ => 0,
    }
}

pub struct SelectSkin {
    menu_character: Option<crate::menu_character::MenuCharacter>,
    menu_epoch_ms: Option<f64>,
    pub resolution: (f32, f32),
    pub background: Texture,
    nameplate_skin: Option<NameplateSkin>,
    nameplate_position: (f32, f32),
    song_panel: Option<Texture>,
    header: Option<Texture>,
    selection_hud: SelectionHud,
    bpm_number: Option<Texture>,
    frame_score: Option<Texture>,
    level_number: Option<Texture>,
    /// GenreBackground_0..10 textures. Missing files remain empty so custom
    /// skins can provide only the categories they support. Only the current
    /// and previous transition genres are decoded at once.
    pub genre_backgrounds: Vec<Option<Texture>>,
    genre_background_dir: std::path::PathBuf,
    genre_background_loader: Option<GenreBackgroundLoader>,
    genre_background_load_attempted: Vec<bool>,
    genre_background_load_pending: Vec<bool>,
    pub bar_select: Option<Texture>,
    pub bar_random: Option<Texture>,
    pub bar_back: Option<Texture>,
    pub bar_genre_overlay: Option<Texture>,
    /// `SongSelect_Crown.png`: 4 clear-state columns per bar (L2872-2875).
    song_select_crown: Option<Texture>,
    /// `ScoreRank.png`: 7 rank rows shared with the difficulty screen.
    song_select_score_rank: Option<Texture>,
    /// Bar_Genre_0..N textures (948x138 strips in SimpleStyle).
    pub bar_genres: Vec<Texture>,
    /// Per-slot centre X in skin space (SongSelect_Bar_X).
    pub slot_x: Vec<f32>,
    /// Per-slot centre Y (SongSelect_Bar_Y).
    pub slot_y: Vec<f32>,
    /// Bar_Select top-left position + size (SongSelect_Bar_Select + native).
    pub select_pos: (f32, f32),
    pub select_size: Option<(f32, f32)>,
    /// Box transition flight targets (SongSelect_Bar_Anim_X/Y per slot).
    pub bar_anim_x: Vec<f32>,
    pub bar_anim_y: Vec<f32>,
    /// Save-file high score for the selected chart (set per frame).
    selected_high_score: Option<(usize, i32)>,
    /// Default bar size when no genre art exists (Bar_Genre native size).
    pub bar_size: (f32, f32),
    /// Song title offset inside the bar (SongSelect_Bar_Title_Offset).
    pub title_offset: (f32, f32),
    pub box_title_offset: (f32, f32),
    pub back_title_offset: (f32, f32),
    pub random_title_offset: (f32, f32),
    /// Subtitle offset and font size from SongSelectConfig.ini.
    pub subtitle_offset: (f32, f32),
    pub subtitle_font_size: f32,
    frame_score_x: Vec<f32>,
    frame_score_y: Vec<f32>,
    level_number_x: Vec<f32>,
    level_number_y: Vec<f32>,
    level_number_interval: (f32, f32),
    bpm_x: Vec<f32>,
    bpm_y: Vec<f32>,
    bpm_interval: (f32, f32),
    maker_pos: (f32, f32),
    maker_size: f32,
    maker_max_width: f32,
    box_font: Option<GlyphFont>,
    show_bpm: bool,
    show_maker: bool,
    scroll_duration_ms: f64,
    select_skip_fade: bool,
    shorten_frame_fade: bool,
    bar_center_move: (f32, f32),
    /// 1P `SongSelect_RegularCrowns_Offset_X/Y` (bar top-left to mark anchor).
    regular_crowns_offset: (f32, f32),
    /// 1P `SongSelect_RegularCrowns_ScoreRank_Offset_X/Y[0]`, the crown mark
    /// offset inside the anchor (CSkin.cs default 0, 0).
    crown_mark_offset: (f32, f32),
    /// 1P `SongSelect_RegularCrowns_ScoreRank_Offset_X/Y[1]`, the score rank
    /// mark offset inside the anchor (CSkin.cs default 0, 30).
    rank_mark_offset: (f32, f32),
    song_text_colors: [(u32, u32); 8],
    title_font: Option<GlyphFont>,
    bg_genre_index: Option<usize>,
    bg_previous_genre_index: Option<usize>,
    bg_genre_swap_ms: f64,
}

impl SelectSkin {
    /// No-skin fallback: paints a dark background and skips bars.
    pub fn empty() -> SelectSkin {
        SelectSkin {
            menu_character: None,
            menu_epoch_ms: None,
            resolution: (1920.0, 1080.0),
            background: Texture::solid(4, 4, 0xFF10_1010),
            nameplate_skin: None,
            nameplate_position: (54.0, 922.0),
            song_panel: None,
            header: None,
            selection_hud: SelectionHud::empty(),
            bpm_number: None,
            frame_score: None,
            level_number: None,
            genre_backgrounds: Vec::new(),
            genre_background_dir: std::path::PathBuf::new(),
            genre_background_loader: None,
            genre_background_load_attempted: Vec::new(),
            genre_background_load_pending: Vec::new(),
            bar_select: None,
            bar_random: None,
            bar_back: None,
            bar_genre_overlay: None,
            song_select_crown: None,
            song_select_score_rank: None,
            bar_genres: Vec::new(),
            slot_x: Vec::new(),
            slot_y: Vec::new(),
            select_pos: (0.0, 0.0),
            select_size: None,
            bar_anim_x: Vec::new(),
            bar_anim_y: Vec::new(),
            selected_high_score: None,
            bar_size: (948.0, 138.0),
            title_offset: (474.0, 93.0),
            box_title_offset: (474.0, 93.0),
            back_title_offset: (474.0, 93.0),
            random_title_offset: (474.0, 93.0),
            subtitle_offset: (474.0, 135.0),
            subtitle_font_size: 20.0,
            frame_score_x: Vec::new(),
            frame_score_y: Vec::new(),
            level_number_x: Vec::new(),
            level_number_y: Vec::new(),
            level_number_interval: (17.0, 0.0),
            bpm_x: Vec::new(),
            bpm_y: Vec::new(),
            bpm_interval: (33.0, 0.0),
            maker_pos: (1642.0, 285.0),
            maker_size: 34.0,
            maker_max_width: 270.0,
            box_font: None,
            show_bpm: false,
            show_maker: false,
            scroll_duration_ms: 120.0,
            select_skip_fade: false,
            shorten_frame_fade: false,
            bar_center_move: (0.0, 62.0),
            regular_crowns_offset: (30.0, 30.0),
            crown_mark_offset: (0.0, 0.0),
            rank_mark_offset: (0.0, 30.0),
            song_text_colors: OPEN_TAIKO_DEFAULT_SONG_TEXT_COLORS,
            title_font: None,
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
        }
    }

    pub fn load(dir: &std::path::Path) -> Result<SelectSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/3_SongSelect");

        let mut bar_genres = Vec::new();
        let mut genre_index = 0usize;
        while let Ok(t) =
            texture::from_file(&base.join(format!("Bar_Genre/Bar_Genre_{genre_index}.png")))
        {
            bar_genres.push(t);
            genre_index += 1;
        }

        let slot_list = |key: &str| -> Vec<f32> {
            config
                .get(key)
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse::<f32>().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default()
        };

        let slot_x = slot_list("SongSelect_Bar_X");
        let slot_y = slot_list("SongSelect_Bar_Y");
        let bar_anim_x = slot_list("SongSelect_Bar_Anim_X");
        let bar_anim_y = slot_list("SongSelect_Bar_Anim_Y");

        let select_pos = config
            .get("SongSelect_Bar_Select")
            .map(|v| {
                let parts: Vec<f32> = v
                    .split(',')
                    .map(|s| s.trim().parse().unwrap_or(0.0))
                    .collect();
                (
                    parts.first().copied().unwrap_or(0.0),
                    parts.get(1).copied().unwrap_or(0.0),
                )
            })
            .unwrap_or((0.0, 0.0));

        let bar_size = (
            bar_genres.first().map(|t| t.width as f32).unwrap_or(948.0),
            bar_genres.first().map(|t| t.height as f32).unwrap_or(138.0),
        );

        let genre_backgrounds = (0..GENRE_BACKGROUND_COUNT).map(|_| None).collect();

        let title_offset = config
            .get("SongSelect_Bar_Title_Offset")
            .map(|v| {
                let parts: Vec<f32> = v
                    .split(',')
                    .map(|s| s.trim().parse().unwrap_or(0.0))
                    .collect();
                (
                    parts.first().copied().unwrap_or(0.0),
                    parts.get(1).copied().unwrap_or(0.0),
                )
            })
            .unwrap_or((474.0, 93.0));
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
        let config_bool = |key: &str| {
            config.get(key).is_some_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "on" | "true"
                )
            })
        };
        // Per-player comma columns collapse to the single-player index here;
        // TJA Pocket renders one profile on the select screens.
        let player_offset = |key: &str, index: usize, default: f32| -> f32 {
            config
                .get(key)
                .and_then(|value| value.split(',').nth(index))
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(default)
        };
        let genre_names = [
            "JPOP",
            "Anime",
            "VOCALOID",
            "Children",
            "Variety",
            "Classic",
            "GameMusic",
            "Namco",
        ];
        let song_text_colors = std::array::from_fn(|index| {
            let name = genre_names[index];
            let default = OPEN_TAIKO_DEFAULT_SONG_TEXT_COLORS[index];
            let color = |key: &str, fallback| {
                config
                    .get(&format!("SongSelect_{key}_{name}"))
                    .and_then(parse_hex_color)
                    .unwrap_or(fallback)
            };
            (color("ForeColor", default.0), color("BackColor", default.1))
        });
        let scroll_duration_ms = config
            .get("SongSelect_Scroll_Interval")
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0)
            // SimpleStyle's OpenTaiko CSkin default is 0.12; CCounter advances
            // 1000 steps at that millisecond interval, for a 120ms carousel.
            .unwrap_or(0.12)
            * 1000.0;
        let optional = |path: std::path::PathBuf| texture::from_file(&path).ok();

        let fonts = SkinFonts::load(dir, &config);
        let title_font = fonts.main;
        let box_font = fonts.boxed;

        Ok(SelectSkin {
            menu_character: crate::menu_character::MenuCharacter::load(dir, &config),
            menu_epoch_ms: None,
            resolution: config.resolution(),
            background: texture::from_file(&base.join("Background.png"))
                .map_err(|e| e.to_string())?,
            nameplate_skin: Some(NameplateSkin::load(dir, &config)),
            nameplate_position: (
                player_offset("SongSelect_NamePlate_X", 0, 54.0),
                player_offset("SongSelect_NamePlate_Y", 0, 922.0),
            ),
            song_panel: optional(base.join("Song_Panel/Song_Panel_Song.png")),
            header: optional(base.join("Header.png")),
            selection_hud: SelectionHud::load(dir, &config),
            bpm_number: optional(base.join("Bpm_Number.png")),
            frame_score: optional(base.join("Frame_Score.png")),
            level_number: optional(base.join("Level_Number.png")),
            genre_backgrounds,
            genre_background_dir: base.join("Genre_Background"),
            genre_background_loader: GenreBackgroundLoader::new(),
            genre_background_load_attempted: vec![false; GENRE_BACKGROUND_COUNT],
            genre_background_load_pending: vec![false; GENRE_BACKGROUND_COUNT],
            bar_select: texture::from_file(&base.join("Bar_Select.png")).ok(),
            bar_random: optional(base.join("Bar_Genre_Random.png")),
            bar_back: optional(base.join("Bar_Genre_Back.png")),
            bar_genre_overlay: texture::from_file(&base.join("Bar_Genre_Overlay.png")).ok(),
            // displayRegularCrowns returns early when either sheet is missing
            // (CActSelect曲リスト L2850-2852), so both stay optional.
            song_select_crown: optional(base.join("SongSelect_Crown.png")),
            song_select_score_rank: optional(base.join("ScoreRank.png")),
            bar_genres,
            slot_x,
            slot_y,
            select_pos,
            select_size: None,
            bar_anim_x,
            bar_anim_y,
            selected_high_score: None,
            bar_size,
            title_offset,
            box_title_offset: config_pair("SongSelect_Bar_Box_Offset", title_offset),
            back_title_offset: config_pair("SongSelect_Bar_BackBox_Offset", title_offset),
            random_title_offset: config_pair("SongSelect_Bar_Random_Offset", title_offset),
            subtitle_offset: config_pair("SongSelect_Bar_SubTitle_Offset", (474.0, 135.0)),
            subtitle_font_size: config
                .get("SongSelect_Subtitle_Scale")
                .and_then(|value| value.split(',').next())
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(20.0),
            frame_score_x: slot_list("SongSelect_Frame_Score_X"),
            frame_score_y: slot_list("SongSelect_Frame_Score_Y"),
            level_number_x: slot_list("SongSelect_Level_Number_X"),
            level_number_y: slot_list("SongSelect_Level_Number_Y"),
            level_number_interval: config_pair("SongSelect_Level_Number_Interval", (17.0, 0.0)),
            bpm_x: slot_list("SongSelect_Bpm_X"),
            bpm_y: slot_list("SongSelect_Bpm_Y"),
            bpm_interval: config_pair("SongSelect_Bpm_Interval", (33.0, 0.0)),
            maker_pos: config_pair("SongSelect_Maker", (1642.0, 285.0)),
            maker_size: config
                .get("SongSelect_Maker_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(34.0),
            maker_max_width: config
                .get("SongSelect_Maker_MaxSize")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(270.0),
            box_font,
            show_bpm: config_bool("SongSelect_Bpm_Show"),
            show_maker: config_bool("SongSelect_Maker_Show"),
            scroll_duration_ms,
            select_skip_fade: config_bool("SongSelect_Bar_Select_Skip_Fade"),
            shorten_frame_fade: config_bool("SongSelect_Shorten_Frame_Fade"),
            bar_center_move: (
                config
                    .get("SongSelect_Bar_Center_Move_X")
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(0.0),
                config
                    .get("SongSelect_Bar_Center_Move")
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(62.0),
            ),
            regular_crowns_offset: (
                player_offset("SongSelect_RegularCrowns_Offset_X", 0, 30.0),
                player_offset("SongSelect_RegularCrowns_Offset_Y", 0, 30.0),
            ),
            // CSkin.cs L7946-7951: ScoreRank_Offset_X {0, 0}, _Y {0, 30}.
            crown_mark_offset: (
                player_offset("SongSelect_RegularCrowns_ScoreRank_Offset_X", 0, 0.0),
                player_offset("SongSelect_RegularCrowns_ScoreRank_Offset_Y", 0, 0.0),
            ),
            rank_mark_offset: (
                player_offset("SongSelect_RegularCrowns_ScoreRank_Offset_X", 1, 0.0),
                player_offset("SongSelect_RegularCrowns_ScoreRank_Offset_Y", 1, 30.0),
            ),
            song_text_colors,
            title_font,
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
        })
    }

    /// Save-file best score for the selected song, shown on the High_Score
    /// plate. `(course tier, score)`; `None` leaves the plate hidden.
    pub fn set_selected_high_score(&mut self, high_score: Option<(usize, i32)>) {
        self.selected_high_score = high_score;
    }

    /// Save-file rank/crown counters and medals for the profile panels.
    pub fn set_hud_stats(&mut self, stats: SelectionHudStats) {
        self.selection_hud.set_stats(stats);
    }

    /// Draw the select screen. `cursor` is the selected list-entry index; the
    /// centre slot holds it, and neighbouring entries radiate outward.
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
    ) {
        self.draw_scrolling(frame, gs, songs, cursor, now_ms, None);
    }

    pub fn scroll_duration_ms(&self) -> f64 {
        self.scroll_duration_ms
    }

    pub fn song_text_colors(&self, genre: &str) -> (u32, u32) {
        open_taiko_text_genre_index(genre)
            .and_then(|index| self.song_text_colors.get(index).copied())
            .unwrap_or((0xFFFF_FFFF, 0xFF00_0000))
    }

    pub fn draw_scrolling(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        scroll: Option<SongScroll>,
    ) {
        self.draw_animated(
            frame,
            gs,
            songs,
            cursor,
            now_ms,
            SelectAnimation {
                scroll,
                center_open: None,
                box_transition: None,
                bar_flash: None,
                score_frame_anime: None,
                menu_character: crate::MenuCharacterCue::Loop,
                omit_foreground: false,
                difficulty_counter: None,
                selected_course: None,
            },
        );
    }

    pub fn draw_animated(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        animation: SelectAnimation,
    ) {
        let content_opacity = animation
            .difficulty_counter
            .map_or(1.0, difficulty_content_opacity);
        let scrolling = animation
            .scroll
            .filter(|transition| transition.progress < 1.0);
        let center_open = animation.center_open;
        let center_progress = center_open
            .map(|transition| bar_open_progress(transition.counter))
            .unwrap_or(1.0);
        let box_transition = animation.box_transition;
        let box_value = box_transition
            .map(|transition| transition.value)
            .unwrap_or(0.0);
        let box_active = box_transition.is_some();
        // DrawBarCenter's openAnime collapses the centre bar mid-transition.
        let center_open_anime = if box_active {
            BoxTransition::center_open_anime(box_value)
        } else {
            1.0
        };
        let selected_title_alpha = if box_active {
            BoxTransition::center_title_alpha(box_value)
        } else {
            255.0
        };
        let center_move = if scrolling.is_some() {
            (0.0, 0.0)
        } else {
            (
                self.bar_center_move.0 * center_progress,
                self.bar_center_move.1 * center_progress,
            )
        };
        self.background.blit(
            frame,
            0,
            0,
            self.background.width,
            self.background.height,
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
        );

        if let Some(song) = songs.get(cursor) {
            self.draw_genre_backdrop(
                frame,
                gs,
                song.background_type,
                song.background_color,
                now_ms,
            );
            if scrolling.is_none() {
                if let Some(panel) = &self.song_panel {
                    panel.blit_with_opacity(
                        frame,
                        0,
                        0,
                        panel.width,
                        panel.height,
                        0.0,
                        0.0,
                        frame.width as f32,
                        frame.height as f32,
                        content_opacity,
                    );
                }
            }
        }

        if self.slot_x.is_empty() || self.slot_y.is_empty() {
            return;
        }
        let center_slot = self.slot_y.len() / 2;
        let bar_size = self.bar_size;
        let song_count = songs.len() as i64;

        frame.with_opacity(content_opacity, |frame| {
            for slot in 0..self.slot_x.len() {
                let sx = self.slot_x[slot];
                let sy = match self.slot_y.get(slot) {
                    Some(y) => *y,
                    None => continue,
                };
                let (sx, sy) = match scrolling {
                    Some(transition) => {
                        match animated_slot_position(slot, transition, &self.slot_x, &self.slot_y) {
                            Some(position) => position,
                            None => continue,
                        }
                    }
                    None => (sx, sy),
                };
                let offset = slot as i64 - center_slot as i64;
                if song_count == 0 {
                    continue;
                }
                // OpenTaiko's GetFromFlattenList wraps adjacent bars at both ends.
                let song_index = (cursor as i64 + offset).rem_euclid(song_count) as usize;
                let song = &songs[song_index];
                let special_texture = match song.kind {
                    SongBarKind::Random => self.bar_random.as_ref(),
                    SongBarKind::BackBox => self.bar_back.as_ref(),
                    SongBarKind::Song | SongBarKind::Box => None,
                };
                let genre_texture = self
                    .bar_genres
                    .get(song.genre % self.bar_genres.len().max(1));
                let Some(tex) = special_texture.or(genre_texture) else {
                    continue;
                };
                let (native_w, native_h) = special_texture
                    .map(|texture| (texture.width as f32, texture.height as f32))
                    .unwrap_or(bar_size);
                let w = native_w * gs;
                let h = native_h * gs;
                // SongSelect_Bar_X/Y are top-left coordinates in the reference
                // CActSelect曲リスト, not centre anchors. The settled centre row is
                // drawn later by draw_center_bar as OpenTaiko's DrawBarCenter
                // nine-slice, so the carousel pass skips it.
                let center_row = scrolling.is_none() && slot == center_slot;
                if center_row {
                    continue;
                }
                // ctBoxOpen flies the inner slots toward SongSelect_Bar_Anim_X/Y
                // while the folder list swaps underneath.
                let (box_dx, box_dy) = if box_active {
                    self.box_slot_offset(slot, box_value)
                } else {
                    (0.0, 0.0)
                };
                let bar_left = (sx - box_dx) * gs;
                let bar_top = (sy - box_dy) * gs;
                if special_texture.is_some() {
                    tex.blit(frame, 0, 0, tex.width, tex.height, bar_left, bar_top, w, h);
                } else {
                    tex.blit_tinted(
                        frame,
                        0,
                        0,
                        tex.width,
                        tex.height,
                        bar_left,
                        bar_top,
                        w,
                        h,
                        song.bar_color,
                    );
                }
                if special_texture.is_none() {
                    if let Some(overlay) = &self.bar_genre_overlay {
                        overlay.blit(
                            frame,
                            0,
                            0,
                            overlay.width,
                            overlay.height,
                            bar_left,
                            bar_top,
                            w,
                            h,
                        );
                    }
                }
                // displayRegularCrowns rides every unselected song bar at 0.8
                // scale (L2803); folders and the random bar never carry marks.
                if song.kind == SongBarKind::Song {
                    self.draw_regular_crowns(
                        frame,
                        gs,
                        song,
                        sx - box_dx + self.regular_crowns_offset.0,
                        sy - box_dy + self.regular_crowns_offset.1,
                        0.8,
                    );
                }
                // OpenTaiko draws side titles in the carousel pass; the settled
                // center title/subtitle are drawn after its difficulty cards.
                if scrolling.is_some() || slot != center_slot {
                    self.draw_bar_title(frame, gs, song, bar_left, bar_top, 1.0);
                }
            }
        });

        // OpenTaiko hides the selected-bar frame during movement unless the
        // skin opts out of that fade. Bar_Select.png is drawn above the rows;
        // during ctBarFlash the upper half fades out while the lower half
        // blinks over the same rect (the two halves are alternates).
        if !songs.is_empty() && (scrolling.is_none() || self.select_skip_fade) {
            if let Some(select) = &self.bar_select {
                let (dw, dh) = self
                    .select_size
                    .unwrap_or((select.width as f32, select.height as f32 / 2.0));
                let top_opacity = match animation.bar_flash {
                    Some(flash) => BarFlash::frame_alphas(flash.counter).0,
                    None if animation.difficulty_counter.is_some() => 0.0,
                    None => {
                        if self.select_skip_fade {
                            1.0
                        } else {
                            center_progress
                        }
                    }
                };
                if animation.bar_flash.is_some() {
                    // The flash halves fade through the renderer's real
                    // opacity channel (the tint path ignores tint alpha).
                    select.blit_tinted_with_opacity(
                        frame,
                        0,
                        0,
                        select.width,
                        (select.height / 2).max(1),
                        self.select_pos.0 * gs,
                        self.select_pos.1 * gs,
                        dw * gs,
                        dh * gs,
                        top_opacity.clamp(0.0, 1.0),
                        0x00FF_FFFF,
                    );
                } else {
                    select.blit_tinted_with_opacity(
                        frame,
                        0,
                        0,
                        select.width,
                        (select.height / 2).max(1),
                        self.select_pos.0 * gs,
                        self.select_pos.1 * gs,
                        dw * gs,
                        dh * gs,
                        top_opacity.clamp(0.0, 1.0),
                        0x00FF_FFFF,
                    );
                }
                if let Some(flash) = animation.bar_flash {
                    let bottom_opacity = BarFlash::frame_alphas(flash.counter).1;
                    if bottom_opacity > 0.0 {
                        select.blit_tinted_with_opacity(
                            frame,
                            0,
                            (select.height / 2).max(1),
                            select.width,
                            (select.height / 2).max(1),
                            self.select_pos.0 * gs,
                            self.select_pos.1 * gs,
                            dw * gs,
                            dh * gs,
                            bottom_opacity,
                            0x00FF_FFFF,
                        );
                    }
                }
            }
        }

        frame.with_opacity(content_opacity, |frame| {
            // Settled centre bar: OpenTaiko's DrawBarCenter nine-slice, drawn
            // after Bar_Select and before the difficulty cards.
            if scrolling.is_none() {
                if let (Some(song), Some(&x), Some(&y)) = (
                    songs.get(cursor),
                    self.slot_x.get(center_slot),
                    self.slot_y.get(center_slot),
                ) {
                    self.draw_center_bar(
                        frame,
                        gs,
                        song,
                        x,
                        y,
                        center_move.0,
                        center_move.1,
                        center_open_anime,
                    );
                    // The selected bar's marks follow the settle counter: scale
                    // 0.8 + BarAnimeCount / 620 and the /1.1 damped centre move
                    // (CActSelect曲リスト L1455-1458).
                    if song.kind == SongBarKind::Song {
                        self.draw_regular_crowns(
                            frame,
                            gs,
                            song,
                            x + self.regular_crowns_offset.0 - center_move.0 / 1.1,
                            y + self.regular_crowns_offset.1 - center_move.1 / 1.1,
                            center_crown_scale(center_progress),
                        );
                    }
                }
            }

            if scrolling.is_none() {
                if let Some(song) = songs.get(cursor) {
                    if song.kind == SongBarKind::Song {
                        let show_cards = center_open
                            .is_none_or(|open| open.counter >= 100 || self.shorten_frame_fade);
                        if show_cards {
                            let opacity = if self.shorten_frame_fade {
                                1.0
                            } else {
                                center_progress
                            };
                            self.draw_difficulty_cards(
                                frame,
                                gs,
                                song,
                                opacity,
                                animation.score_frame_anime,
                            );
                        }
                        self.draw_song_info(frame, gs, song);
                    }
                    if let (Some(&x), Some(&y)) =
                        (self.slot_x.get(center_slot), self.slot_y.get(center_slot))
                    {
                        let ratio = match song.kind {
                            SongBarKind::Box => 1.0,
                            SongBarKind::BackBox => 0.0,
                            SongBarKind::Song | SongBarKind::Random => 1.0 / 1.1,
                        };
                        let title_x = (x + center_move.0 * ratio) * gs;
                        let title_y = (y - center_move.1 * ratio) * gs;
                        let title_opacity = if box_active {
                            selected_title_alpha / 255.0
                        } else {
                            1.0
                        };
                        self.draw_bar_title(frame, gs, song, title_x, title_y, title_opacity);
                        if song.kind == SongBarKind::Song {
                            let subtitle_opacity = if self.shorten_frame_fade {
                                1.0
                            } else {
                                center_progress
                            };
                            self.draw_bar_subtitle(
                                frame,
                                gs,
                                song,
                                title_x,
                                title_y,
                                subtitle_opacity,
                            );
                        }
                    }
                }
            }
        });
        if let Some(header) = &self.header {
            header.blit(
                frame,
                0,
                0,
                header.width,
                header.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }
        let selected_score = songs.get(cursor).and_then(|song| {
            (song.kind == SongBarKind::Song)
                .then_some(())
                .and_then(|_| {
                    self.selected_high_score
                        .or_else(|| Some((nearest_score_course(song), 0)))
                })
        });
        if self.menu_character.is_some() {
            self.menu_epoch_ms.get_or_insert(now_ms);
        }
        if animation.omit_foreground {
            return;
        }
        self.draw_foreground(
            frame,
            gs,
            now_ms,
            animation.menu_character,
            animation.selected_course.unwrap_or(1),
            selected_score,
        );
    }

    pub fn legacy_foreground_on_top(&self) -> bool {
        self.menu_character.is_some()
    }

    /// v0.5.2.1 draws Donchan and the pad display after the difficulty actor.
    pub fn draw_foreground(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        cue: crate::MenuCharacterCue,
        course: usize,
        selected_score: Option<(usize, i32)>,
    ) {
        if let Some(character) = &self.menu_character {
            let epoch = *self.menu_epoch_ms.get_or_insert(now_ms);
            character.draw(frame, gs, (now_ms - epoch).max(0.0), cue);
        }
        self.selection_hud.draw(frame, gs, course, selected_score);
        if let Some(nameplate) = self.nameplate_skin.as_mut() {
            nameplate.draw(
                frame,
                gs,
                self.nameplate_position.0,
                self.nameplate_position.1,
                self.title_font.as_mut(),
            );
        }
    }

    pub fn menu_character_epoch_ms(&self) -> Option<f64> {
        self.menu_epoch_ms
    }

    fn draw_bar_title(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        left: f32,
        top: f32,
        opacity: f32,
    ) {
        let offset = match song.kind {
            SongBarKind::Random => self.random_title_offset,
            SongBarKind::BackBox => self.back_title_offset,
            SongBarKind::Box => self.box_title_offset,
            SongBarKind::Song => self.title_offset,
        };
        let fade = opacity.clamp(0.0, 1.0);
        let alpha = ((fade * 255.0).round() as u32) << 24;
        let (foreground, outline) = song.text_colors;
        self.draw_genre_text(
            frame,
            &song.title,
            left + offset.0 * gs,
            top + offset.1 * gs,
            33.0 * gs,
            825.0 * gs,
            3.0 * gs,
            2.0 * gs,
            (
                alpha | (foreground & 0xFF_FFFF),
                alpha | (outline & 0xFF_FFFF),
            ),
        );
    }

    fn draw_bar_subtitle(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        left: f32,
        top: f32,
        opacity: f32,
    ) {
        if song.subtitle.is_empty() {
            return;
        }
        // OpenTaiko fades the settled subtitle in with BarAnimeCount.
        let fade = opacity.clamp(0.0, 1.0);
        if fade <= 0.0 {
            return;
        }
        let alpha = ((fade * 255.0).round() as u32) << 24;
        let (foreground, outline) = song.text_colors;
        self.draw_genre_text(
            frame,
            &song.subtitle,
            left + self.subtitle_offset.0 * gs,
            top + self.subtitle_offset.1 * gs,
            self.subtitle_font_size * gs,
            825.0 * gs,
            2.0 * gs,
            1.5 * gs,
            (
                alpha | (foreground & 0xFF_FFFF),
                alpha | (outline & 0xFF_FFFF),
            ),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_genre_text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        center_x: f32,
        center_y: f32,
        size: f32,
        max_width: f32,
        fallback_scale: f32,
        outline_radius: f32,
        (foreground, outline): (u32, u32),
    ) {
        if text.is_empty() {
            return;
        }
        if let Some(font) = self.title_font.as_mut() {
            let fitted = fit_font_size(font, text, size, max_width);
            let top_y = center_y - font.line_height(fitted) / 2.0;
            numbers::draw_outlined_text(
                font,
                frame,
                text,
                center_x,
                top_y,
                fitted,
                foreground,
                outline,
                outline_radius,
            );
            return;
        }

        let text_width = text.chars().count() as f32 * 4.0 * fallback_scale;
        let left = center_x - text_width / 2.0;
        let top = center_y - 2.5 * fallback_scale;
        for (dx, dy) in [
            (-outline_radius, -outline_radius),
            (0.0, -outline_radius),
            (outline_radius, -outline_radius),
            (-outline_radius, 0.0),
            (outline_radius, 0.0),
            (-outline_radius, outline_radius),
            (0.0, outline_radius),
            (outline_radius, outline_radius),
        ] {
            draw_text(frame, text, left + dx, top + dy, fallback_scale, outline);
        }
        draw_text(frame, text, left, top, fallback_scale, foreground);
    }

    fn draw_genre_backdrop(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        genre: usize,
        tint: u32,
        now_ms: f64,
    ) {
        self.collect_genre_backgrounds(now_ms);
        let genre = genre.min(GENRE_BACKGROUND_COUNT - 1);
        if self.bg_genre_index != Some(genre) {
            let previous = self.bg_genre_index;
            self.bg_previous_genre_index = previous;
            self.bg_genre_index = Some(genre);
            self.bg_genre_swap_ms = now_ms;
            for (index, texture) in self.genre_backgrounds.iter_mut().enumerate() {
                if Some(index) != previous && index != genre {
                    *texture = None;
                    if !self
                        .genre_background_load_pending
                        .get(index)
                        .copied()
                        .unwrap_or(false)
                    {
                        if let Some(attempted) = self.genre_background_load_attempted.get_mut(index)
                        {
                            *attempted = false;
                        }
                    }
                }
            }
        }

        if let Some(index) = self.bg_genre_index {
            self.load_genre_background(index);
            draw_tiled(&self.genre_backgrounds, frame, gs, index, now_ms, 1.0, tint);
        }
        let elapsed = (now_ms - self.bg_genre_swap_ms).max(0.0);
        if elapsed < GENRE_BACKGROUND_FADE_MS {
            if let Some(index) = self.bg_previous_genre_index {
                self.load_genre_background(index);
                let opacity = ((GENRE_BACKGROUND_FADE_MS - elapsed).min(255.0) / 255.0)
                    .clamp(0.0, 1.0) as f32;
                draw_tiled(
                    &self.genre_backgrounds,
                    frame,
                    gs,
                    index,
                    now_ms,
                    opacity,
                    tint,
                );
            }
        } else if let Some(previous) = self.bg_previous_genre_index.take() {
            if Some(previous) != self.bg_genre_index {
                self.genre_backgrounds[previous] = None;
                if !self.genre_background_load_pending[previous] {
                    self.genre_background_load_attempted[previous] = false;
                }
            }
        }
    }

    fn collect_genre_backgrounds(&mut self, now_ms: f64) {
        let mut ready = Vec::new();
        if let Some(loader) = &self.genre_background_loader {
            while let Some(result) = loader.try_ready() {
                ready.push(result);
            }
        }
        for (index, background) in ready {
            if index >= self.genre_backgrounds.len() {
                continue;
            }
            self.genre_background_load_pending[index] = false;
            if Some(index) == self.bg_genre_index || Some(index) == self.bg_previous_genre_index {
                self.genre_backgrounds[index] = background;
                if Some(index) == self.bg_genre_index && self.genre_backgrounds[index].is_some() {
                    // Start the crossfade when the new art is ready instead of
                    // making decode time part of the visible carousel animation.
                    self.bg_genre_swap_ms = now_ms;
                }
            } else {
                self.genre_backgrounds[index] = None;
                self.genre_background_load_attempted[index] = false;
            }
        }
    }

    fn load_genre_background(&mut self, index: usize) {
        if index >= self.genre_backgrounds.len()
            || index >= self.genre_background_load_attempted.len()
        {
            return;
        }
        if self.genre_background_load_attempted[index] {
            return;
        }
        self.genre_background_load_attempted[index] = true;
        let Some(loader) = &self.genre_background_loader else {
            return;
        };
        let path = self
            .genre_background_dir
            .join(format!("GenreBackground_{index}.png"));
        if loader.request(index, path) {
            self.genre_background_load_pending[index] = true;
        } else {
            self.genre_background_load_attempted[index] = false;
        }
    }

    /// `CActSelect曲リスト` score cards. Regular cards fade with BarAnimeCount;
    /// the switching-Ura card (Edit slot while Omote exists) instead follows
    /// the ctScoreFrameAnime breathing loop (L1575-1590).
    fn draw_difficulty_cards(
        &self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        opacity: f32,
        score_frame_anime: Option<u16>,
    ) {
        let (Some(frame_score), Some(level_number)) = (&self.frame_score, &self.level_number)
        else {
            return;
        };
        let cell_width = (frame_score.width / 5).max(1);
        for (course, level) in song.levels.iter().enumerate() {
            if *level < 0 {
                continue;
            }
            // OpenTaiko keeps the Ura card at the Oni slot while Omote exists
            // and drives its opacity from ctScoreFrameAnime instead.
            let switching_ura = course == 4 && song.levels[3] >= 0;
            let alpha = if switching_ura {
                score_frame_anime.map_or(0.0, score_frame_breathing)
            } else {
                opacity
            };
            let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
            if alpha == 0 {
                continue;
            }
            let tint = (alpha << 24) | 0x00FF_FFFF;
            let displaying = course.min(3);
            let Some(&x) = self.frame_score_x.get(displaying) else {
                continue;
            };
            let y = self.frame_score_y.get(displaying).copied().unwrap_or(342.0);
            frame_score.blit_tinted_with_opacity(
                frame,
                course * cell_width,
                0,
                cell_width.min(frame_score.width.saturating_sub(course * cell_width)),
                frame_score.height,
                x * gs,
                y * gs,
                cell_width as f32 * gs,
                frame_score.height as f32 * gs,
                alpha as f32 / 255.0,
                0x00FF_FFFF,
            );
            let level_x = self
                .level_number_x
                .get(displaying)
                .copied()
                .unwrap_or(x + 128.0);
            let level_y = self
                .level_number_y
                .get(displaying)
                .copied()
                .unwrap_or(600.0);
            numbers::draw_number_tinted(
                level_number,
                frame,
                *level,
                (level_x, level_y),
                self.level_number_interval.0,
                gs,
                tint,
            );
        }
    }

    fn draw_song_info(&mut self, frame: &mut Frame, gs: f32, song: &SongBar) {
        if self.show_bpm {
            if let Some(number) = &self.bpm_number {
                let count = song.bpm.max(0).to_string().chars().count();
                for index in 0..3 {
                    let x = self.bpm_x.get(index).copied().unwrap_or(1860.0)
                        - self.bpm_interval.0 * count.saturating_sub(1) as f32;
                    numbers::draw_number(
                        number,
                        frame,
                        song.bpm,
                        x,
                        self.bpm_y.get(index).copied().unwrap_or(30.0),
                        self.bpm_interval.0,
                        gs,
                    );
                }
            }
        }
        if self.show_maker && !song.maker.is_empty() {
            if let Some(font) = self.box_font.as_mut() {
                let fitted = fit_font_size(
                    font,
                    &song.maker,
                    self.maker_size * gs,
                    self.maker_max_width * gs,
                );
                font.draw_text(
                    frame,
                    &song.maker,
                    self.maker_pos.0 * gs,
                    self.maker_pos.1 * gs,
                    fitted,
                    0xFFFFFFFF,
                );
            }
        }
    }
}

fn fit_font_size(font: &GlyphFont, text: &str, base_size: f32, max_width: f32) -> f32 {
    let width = font.measure_text(text, base_size);
    if width <= max_width || width == 0.0 {
        base_size
    } else {
        (base_size * max_width / width).max(1.0)
    }
}

impl SelectSkin {
    /// OpenTaiko `CActSelect曲リスト.DrawBarCenter`: the settled centre bar is
    /// a 3x3 nine-slice of the bar texture whose middle row/column stretch
    /// with `SongSelect_Bar_Center_Move` so the bar opens around its centre.
    #[allow(clippy::too_many_arguments)]
    fn draw_bar_center(
        &self,
        frame: &mut Frame,
        gs: f32,
        texture: &Texture,
        x: f32,
        y: f32,
        move_x: f32,
        move_y: f32,
        tint: Option<u32>,
        draw_overlay: bool,
        full_scale_overlay: bool,
        open_anime: f32,
    ) {
        let tile_w_f = (texture.width / 3).max(1) as f32;
        let tile_h_f = (texture.height / 3).max(1) as f32;
        let tile_w = (texture.width / 3).max(1);
        let tile_h = (texture.height / 3).max(1);
        // The box-open counter (ctBoxOpen) shrinks the bar during folder
        // transitions; outside that window OpenTaiko uses openAnime = 1.
        let texture_xoffset = tile_w_f * (1.0 - open_anime);
        let mid_col_scale_x = (1.0 + (move_x / tile_w_f) * 2.0) * open_anime;
        let mid_row_scale_y = 1.0 + (move_y / tile_h_f) * 2.0;

        // Column baselines with openAnime = 1 (see the C# expressions).
        let col_x = [
            x + texture_xoffset * 1.5 - move_x,
            x + texture_xoffset / 2.0 - move_x + tile_w_f,
            x - texture_xoffset / 2.0 + move_x + tile_w_f * 2.0,
        ];
        let col_scale_x = [open_anime, mid_col_scale_x, open_anime];
        // Row baselines: the middle row stretches both up and down.
        let row_y = [
            y - move_y,
            y + tile_h_f - move_y,
            y + tile_h_f * 2.0 + move_y,
        ];
        let row_scale_y = [1.0, mid_row_scale_y, 1.0];

        for (row, &ry) in row_y.iter().enumerate() {
            for (col, &cx) in col_x.iter().enumerate() {
                let w = tile_w_f * col_scale_x[col] * gs;
                let h = tile_h_f * row_scale_y[row] * gs;
                // Textures smaller than three tiles (degenerate skins/tests)
                // clamp the source rect instead of sampling out of bounds.
                let sx = (col * tile_w).min(texture.width.saturating_sub(1));
                let sy = (row * tile_h).min(texture.height.saturating_sub(1));
                let sw = tile_w.min(texture.width - sx);
                let sh = tile_h.min(texture.height - sy);
                match tint {
                    Some(tint) => {
                        texture.blit_tinted(frame, sx, sy, sw, sh, cx * gs, ry * gs, w, h, tint)
                    }
                    None => texture.blit(frame, sx, sy, sw, sh, cx * gs, ry * gs, w, h),
                }
            }
        }

        if draw_overlay {
            if let Some(overlay) = &self.bar_genre_overlay {
                let overlay_xoffset = tile_w_f * (1.0 - open_anime);
                // Non-full overlays keep the middle row anchored at y + tile_h
                // and stretch it with (move / tile_h) instead of twice that.
                let (overlay_row_y, overlay_row_scale) = if full_scale_overlay {
                    (
                        [
                            y - move_y,
                            y + tile_h_f - move_y,
                            y + tile_h_f * 2.0 + move_y,
                        ],
                        [1.0, mid_row_scale_y, 1.0],
                    )
                } else {
                    (
                        [y - move_y, y + tile_h_f, y + tile_h_f * 2.0 + move_y],
                        [1.0, 1.0 + (move_y / tile_h_f), 1.0],
                    )
                };
                for (row, &ry) in overlay_row_y.iter().enumerate() {
                    for (col, &cx) in col_x.iter().enumerate() {
                        let w = tile_w_f * col_scale_x[col] * gs;
                        let h = tile_h_f * overlay_row_scale[row] * gs;
                        overlay.blit(
                            frame,
                            col * tile_w,
                            row * tile_h,
                            tile_w,
                            tile_h,
                            (cx + overlay_xoffset) * gs,
                            ry * gs,
                            w,
                            h,
                        );
                    }
                }
            }
        }
    }

    /// `CActSelect曲リスト.displayRegularCrowns` (L2849-2913): the song's best
    /// crown and score rank marks, centre-anchored at the skin-space position
    /// `x, y` (the bar position plus `SongSelect_RegularCrowns_Offset`).
    fn draw_regular_crowns(
        &self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        x: f32,
        y: f32,
        scale: f32,
    ) {
        let (Some(crown), Some(rank)) = (&self.song_select_crown, &self.song_select_score_rank)
        else {
            return;
        };
        // The crown mark rides `ScoreRank_Offset[0]`, the rank mark
        // `ScoreRank_Offset[1]` (L2874, L2881), both centre-based.
        if let Some(best) = best_table_course(&song.clears) {
            let cell = crown_cell(song.clears[best]);
            let cell_width = crown.width as f32 / 4.0;
            let (sx, sw) = cell_span(cell as f32 * cell_width, cell_width, crown.width);
            let dw = cell_width * scale * gs;
            let dh = crown.height as f32 * scale * gs;
            crown.blit(
                frame,
                sx,
                0,
                sw,
                crown.height,
                (x + self.crown_mark_offset.0) * gs - dw / 2.0,
                (y + self.crown_mark_offset.1) * gs - dh / 2.0,
                dw,
                dh,
            );
        }
        if let Some(best) = best_table_course(&song.ranks) {
            let cell = score_rank_cell(song.ranks[best]);
            let cell_height = rank.height as f32 / 7.0;
            let (sy, sh) = cell_span(cell as f32 * cell_height, cell_height, rank.height);
            let dw = rank.width as f32 * scale * gs;
            let dh = cell_height * scale * gs;
            rank.blit(
                frame,
                0,
                sy,
                rank.width,
                sh,
                (x + self.rank_mark_offset.0) * gs - dw / 2.0,
                (y + self.rank_mark_offset.1) * gs - dh / 2.0,
                dw,
                dh,
            );
        }
    }

    /// The settled centre bar for the selected node kind, matching the
    /// DrawBarCenter call sites in OpenTaiko's score/box/backbox/random blocks.
    #[allow(clippy::too_many_arguments)]
    fn draw_center_bar(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        x: f32,
        y: f32,
        move_x: f32,
        move_y: f32,
        open_anime: f32,
    ) {
        let genre_index = song.genre % self.bar_genres.len().max(1);
        let (texture, tint, overlay, full_scale): (&Texture, Option<u32>, bool, bool) =
            match song.kind {
                SongBarKind::Random => match self.bar_random.as_ref() {
                    Some(texture) => (texture, None, false, false),
                    None => return,
                },
                SongBarKind::BackBox => match self.bar_back.as_ref() {
                    Some(texture) => (texture, None, false, false),
                    None => return,
                },
                SongBarKind::Box => match self.bar_genres.get(genre_index) {
                    Some(texture) => (texture, Some(song.bar_color), true, false),
                    None => return,
                },
                SongBarKind::Song => match self.bar_genres.get(genre_index) {
                    Some(texture) => (texture, Some(song.bar_color), true, true),
                    None => return,
                },
            };
        self.draw_bar_center(
            frame, gs, texture, x, y, move_x, move_y, tint, overlay, full_scale, open_anime,
        );
    }

    /// `CActSelect曲リスト` ctBoxOpen flight offset for one carousel slot:
    /// fly-out (1000..1560), hold at the anim target (1300..1940), fly-in
    /// (1840..2300). Edge slots and the centre never move.
    fn box_slot_offset(&self, slot: usize, value: f64) -> (f32, f32) {
        let count = self.slot_x.len();
        let center = count / 2;
        if count == 0 || slot == 0 || slot == center || slot + 1 >= count {
            return (0.0, 0.0);
        }
        let aim_x = self.bar_anim_x.get(slot).copied().unwrap_or(0.0);
        let aim_y = self.bar_anim_y.get(slot).copied().unwrap_or(0.0);
        if aim_x == 0.0 && aim_y == 0.0 {
            return (0.0, 0.0);
        }
        let value = value as f32;
        let gap = (count.saturating_sub(3)).max(1) as f32;
        let maxfs = center.saturating_sub(1) as f32;
        let movfs = slot.saturating_sub(1) as f32;
        if (1000.0..=1560.0).contains(&value) {
            let curve = 1000.0 + (150.0 / gap) * (maxfs - movfs);
            let rise = (((value - curve) / 4.0 + 90.0).to_radians()).sin();
            (aim_x - rise * aim_x, aim_y - rise * aim_y)
        } else if (1300.0..1940.0).contains(&value) {
            (aim_x, aim_y)
        } else if (1840.0..=2300.0).contains(&value) {
            let curve = 1940.0 - (100.0 / gap) * (maxfs - movfs);
            let fall = (((value - curve) / 4.0).to_radians()).sin();
            (aim_x - fall * aim_x, aim_y - fall * aim_y)
        } else {
            (0.0, 0.0)
        }
    }
}
