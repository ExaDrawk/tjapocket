//! Song select skin: background, genre bars and selection frame laid out by
//! SongSelectConfig.ini's 9-slot coordinates (OpenTaiko CStageSongSelect).

#![allow(clippy::items_after_test_module)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::OnceLock;
use tja_render::font::{draw_text, GlyphFont};
use tja_render::ini::parse_hex_color;
use tja_render::{decimal_digits, Frame, Texture};

use crate::backdrop::{
    draw_tiled, opaque_tiled_background_covers_frame, GENRE_BACKGROUND_COUNT,
    GENRE_BACKGROUND_FADE_MS,
};
use crate::config::SkinConfig;
use crate::dan_select::DanSelectSkin;
pub use crate::dan_select::{DanBarMeta, DanConfirmView, DanScrollView, DanStage, DanStageAnim};
use crate::fonts::{open_taiko_outline_radius, open_taiko_text_size, SkinFonts};
use crate::lua::{LuaDrawCommand, LuaScript};
use crate::nameplate::NameplateSkin;
use crate::numbers;
use crate::texture;

mod bars;
mod draw;
mod list;
pub(crate) use list::*;

mod dan_details;
mod dan_stage;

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
const PREIMAGE_WAIT_MS: f64 = 100.0;
const PREIMAGE_FADE_MS: f64 = 500.0;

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
    pub favorite: bool,
    pub box_character: String,
    pub metadata: tja_core::model::SongMetadata,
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
    /// Base/min/max BPM shown in the select information panel.
    pub bpms: [i32; 3],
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

fn regular_mark_course(values: &[i32; 5], legacy: bool, crown: bool) -> Option<usize> {
    if !legacy {
        return best_table_course(values);
    }
    // v0.5.1 song bars show Oni/Ura only. Legacy clear=0 has no crown;
    // current save tables encode that state as 1 rather than 0.
    (3..5)
        .rev()
        .find(|&course| values[course] >= if crown { 2 } else { 1 })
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
        Self::value_at_interval(elapsed_ms, 1.0)
    }

    /// `SongSelect_Box_Opening_Interval` multiplies OpenTaiko's 1.3/0.65ms
    /// counter intervals.
    pub fn value_at_interval(elapsed_ms: f64, interval: f64) -> f64 {
        let t = if elapsed_ms.is_finite() {
            elapsed_ms.max(0.0)
        } else {
            0.0
        };
        let interval = if interval.is_finite() && interval > 0.0 {
            interval
        } else {
            1.0
        };
        let first = (1300.0 - 200.0) * 1.3 * interval;
        let second = (1940.0 - 1300.0) * 0.65 * interval;
        if t < first {
            200.0 + (t / (1.3 * interval)).floor()
        } else if t < first + second {
            1300.0 + ((t - first) / (0.65 * interval)).floor()
        } else {
            (1940.0 + ((t - first - second) / (1.3 * interval)).floor()).min(Self::END_VALUE)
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

fn score_pad_index(legacy: bool, selected_course: Option<usize>) -> usize {
    if legacy {
        5
    } else {
        selected_course.unwrap_or(1).min(5)
    }
}

/// Shared OpenTaiko select/difficulty profile panel. Keeping its assets and
/// coordinate mapping together prevents the two screens from drifting apart.
pub(crate) struct SelectionHud {
    legacy_board: bool,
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

struct TextureLoader<K> {
    requests: Sender<(K, PathBuf)>,
    ready: Receiver<(K, Option<Texture>)>,
}

impl<K: Send + 'static> TextureLoader<K> {
    fn new(name: &'static str, prewarm_tiled_background: bool) -> Option<Self> {
        let (request_tx, request_rx) = mpsc::channel::<(K, PathBuf)>();
        let (ready_tx, ready_rx) = mpsc::channel::<(K, Option<Texture>)>();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok((index, path)) = request_rx.recv() {
                    let texture = texture::from_file(&path).ok();
                    if prewarm_tiled_background {
                        if let Some(texture) = texture.as_ref() {
                            texture.prepare_tiled_three_to_two();
                        }
                    }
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

    fn request(&self, key: K, path: PathBuf) -> bool {
        self.requests.send((key, path)).is_ok()
    }

    fn try_ready(&self) -> Option<(K, Option<Texture>)> {
        self.ready.try_recv().ok()
    }
}

impl SelectionHud {
    pub(crate) fn empty() -> Self {
        Self {
            legacy_board: false,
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
            legacy_board: config.format() == crate::config::SkinFormat::OpenTaiko05,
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
        let table_index = score_pad_index(self.legacy_board, Some(table_index));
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
                table.width as f32 * gs,
                table.height as f32 * gs,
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

pub fn nearest_score_course(song: &SongBar) -> usize {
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
mod tests;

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
    menu_assets: crate::menu_assets::MenuAssets,
    menu_character: Option<crate::menu_character::MenuCharacter>,
    /// v0.5.3 `SongSelect_Donchan_Normal` (Graphics/3_SongSelect/Donchan/Loop), legacy format only.
    dan_donchan_loop: Vec<Texture>,
    /// Start of the dan stage, the origin of v0.5.3's `ctDaniIn` clock. Reset when the dan filter opens.
    dan_intro_epoch_ms: Option<f64>,
    /// v0.5.3 `Dani_Dan_In` (the doors) and `Dani_Dan_Text` (the intro letters), legacy format only.
    dan_intro_doors: Option<Texture>,
    dan_intro_text: Option<Texture>,
    puchi: Option<crate::puchi::PuchiChara>,
    menu_epoch_ms: Option<f64>,
    pub resolution: (f32, f32),
    pub background: Texture,
    nameplate_skin: Option<NameplateSkin>,
    nameplate_position: (f32, f32),
    song_panel: Option<Texture>,
    header: Option<Texture>,
    footer: Option<Texture>,
    information_background: Option<Texture>,
    information_front: Option<Texture>,
    information_back: Option<Texture>,
    credit: Option<Texture>,
    timer: Option<Texture>,
    timer_position: (f32, f32),
    timer_interval: (f32, f32),
    select_epoch_ms: Option<f64>,
    selection_hud: SelectionHud,
    bpm_number: Option<Texture>,
    frame_score: Option<Texture>,
    level_number: Option<Texture>,
    /// GenreBackground_0..10 textures. Missing files remain empty so custom
    /// skins can provide only the categories they support. Only the current
    /// and previous transition genres are decoded at once.
    pub genre_backgrounds: Vec<Option<Texture>>,
    genre_background_dir: std::path::PathBuf,
    genre_background_loader: Option<TextureLoader<usize>>,
    genre_background_load_attempted: Vec<bool>,
    genre_background_load_pending: Vec<bool>,
    preimage_loader: Option<TextureLoader<PathBuf>>,
    preimage_default_path: PathBuf,
    preimage_selected_path: Option<PathBuf>,
    preimage_current_path: Option<PathBuf>,
    preimage_texture: Option<Texture>,
    preimage_selected_at_ms: Option<f64>,
    preimage_load_attempted: bool,
    preimage_position: (f32, f32),
    preimage_size: (f32, f32),
    pub bar_select: Option<Texture>,
    pub bar_random: Option<Texture>,
    pub bar_back: Option<Texture>,
    pub bar_genre_overlay: Option<Texture>,
    song_number: Option<Texture>,
    song_number_x: Vec<f32>,
    song_number_y: Vec<f32>,
    song_number_interval: f32,
    /// `SongSelect_Crown.png`: 4 clear-state columns per bar (L2872-2875).
    song_select_crown: Option<Texture>,
    legacy_crown_sheet: bool,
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
    song_title_size: f32,
    box_title_size: f32,
    title_max_width: f32,
    subtitle_max_width: f32,
    box_opening_interval: f64,
    /// Subtitle offset and font size from SongSelectConfig.ini.
    pub subtitle_offset: (f32, f32),
    pub subtitle_font_size: f32,
    dan_exam_anim_epoch_ms: Option<f64>,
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
    pub list_wrap: bool,
    /// Optional fixed viewport for a compact list, independent of the carousel.
    list_rect: Option<(u32, u32, u32, u32)>,
    list_rows: Option<usize>,
    list_detail_rect: (u32, u32, u32, u32),
    list_icons: Option<Texture>,
    dan_list_badge: Option<Texture>,
    list_background: Option<Texture>,
    pub box_animation_enabled: bool,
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
    crown_difficulty_offsets: [(f32, f32); 2],
    song_text_colors: [(u32, u32); 8],
    text_override: Option<(u32, u32)>,
    info_foreground: bool,
    difficulty_info_show: bool,
    text_outline_scale: f32,
    title_font: Option<GlyphFont>,
    bg_genre_index: Option<usize>,
    bg_previous_genre_index: Option<usize>,
    bg_genre_swap_ms: f64,
    dan_background: Option<Texture>,
    dan_script: Option<LuaScript>,
    modern_dan_root: Option<PathBuf>,
    modern_dan: OnceLock<Option<DanSelectSkin>>,
    dan_script_commands: Vec<LuaDrawCommand>,
    dan_script_cache: HashMap<String, Texture>,
    dan_script_last_ms: Option<f64>,
    dan_plate: Option<Texture>,
    dan_plates: Option<Texture>,
    /// The selected dan course's own `Dan_Plate.png` (CActSelect段位リスト.cs:279-282, 714-727):
    /// when present it replaces the default frame and title on the detail plate.
    dan_course_plate: Option<Texture>,
    dan_course_dir: Option<std::path::PathBuf>,
    /// `TjaPocket_SkinFormat=opentaiko-0.5` (v0.5.3 list) rather than the 0.7 dan module.
    legacy_format: bool,
    dan_sides: Option<Texture>,
    dan_center_bar: Option<Texture>,
    dan_difficulty_symbol: Option<Texture>,
    dan_level_number: Option<Texture>,
    dan_exam_number: Option<Texture>,
    dan_soul_number: Option<Texture>,
    dan_exam_blocks: [Option<Texture>; 4],
    dan_challenge: [Option<Texture>; 3],
    dan_plate_position: (f32, f32),
    dan_plate_move: (f32, f32),
    dan_center_move: (f32, f32),
    dan_plate_title_offset: (f32, f32),
    dan_selected_title_offset: (f32, f32),
    dan_plate_title_size: f32,
    dan_title_size: f32,
    dan_sides_x: Vec<f32>,
    dan_sides_y: Vec<f32>,
    dan_detail_plate_position: (f32, f32),
    dan_title_x: Vec<f32>,
    dan_title_y: Vec<f32>,
    dan_difficulty_x: Vec<f32>,
    dan_difficulty_y: Vec<f32>,
    dan_level_x: Vec<f32>,
    dan_level_y: Vec<f32>,
    dan_level_interval: (f32, f32),
    dan_exam_x: Vec<f32>,
    dan_exam_y: Vec<f32>,
    dan_exam_x_ex: Vec<f32>,
    dan_exam_y_ex: Vec<f32>,
    dan_exam_block_x: Vec<f32>,
    dan_exam_block_y: Vec<f32>,
    dan_exam_title_x: Vec<f32>,
    dan_exam_title_y: Vec<f32>,
    dan_exam_interval: (f32, f32),
    dan_exam_number_interval: (f32, f32),
    dan_exam_number_text_width: f32,
    dan_soul_number_interval: (f32, f32),
    dan_soul_number_text_width: f32,
    dan_exam_size: f32,
    dan_gauge_block_position: (f32, f32),
    dan_gauge_title_position: (f32, f32),
    dan_gauge_value_position: (f32, f32),
    dan_challenge_x: Vec<f32>,
    dan_challenge_y: Vec<f32>,
    dan_challenge_rects: [(u32, u32, u32, u32); 3],
    tower_background: Option<Texture>,
    tower_art: Option<Texture>,
    tower_script: Option<LuaScript>,
    tower_script_commands: Vec<LuaDrawCommand>,
    tower_script_cache: HashMap<String, Texture>,
    tower_script_last_ms: Option<f64>,
    tower_bar_count: usize,
    tower_bar_x: Vec<f32>,
    tower_bar_y: Vec<f32>,
    tower_title_offset: (f32, f32),
    tower_subtitle_offset: (f32, f32),
    tower_title_size: f32,
    tower_title_max_width: f32,
    tower_subtitle_size: f32,
    tower_subtitle_max_width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecialSelectMode {
    Dan,
    Tower,
}

#[cfg(test)]
mod dan_defaults_tests;

// Dan select defaults. Each value is the CSkin.cs field initializer named in its
// comment (OpenTaiko 0.7.0.7 Common/CSkin.cs). `SelectSkin::empty` and `load`
// both read these, so a default is written only once.
pub(crate) const DAN_PLATE_POSITION_DEFAULT: (f32, f32) = (640.0, 10.0); // CSkin.cs:6797 DaniSelect_Plate
pub(crate) const DAN_PLATE_MOVE_DEFAULT: (f32, f32) = (52.0, 0.0); // CSkin.cs:6798 DaniSelect_Plate_Move
pub(crate) const DAN_CENTER_MOVE_DEFAULT: (f32, f32) = (0.0, 15.0); // CSkin.cs:6799 DaniSelect_Plate_Center_Move
pub(crate) const DAN_PLATE_TITLE_OFFSET_DEFAULT: (f32, f32) = (2.0, 36.0); // CSkin.cs:6800 DaniSelect_Plate_Title_Offset
pub(crate) const DAN_SELECTED_TITLE_OFFSET_DEFAULT: (f32, f32) = (0.0, -50.0); // CSkin.cs:6803 DaniSelect_DanPlateTitle_Offset
pub(crate) const DAN_PLATE_TITLE_SIZE_DEFAULT: f32 = 60.0; // CSkin.cs:6802 DaniSelect_DanPlateTitle_Size
pub(crate) const DAN_TITLE_SIZE_DEFAULT: f32 = 24.0; // CSkin.cs:6772 DaniSelect_Font_DanSong_Size
pub(crate) const DAN_DETAIL_PLATE_POSITION_DEFAULT: (f32, f32) = (173.0, 301.0); // CSkin.cs:6743 DaniSelect_DanPlate
pub(crate) const DAN_GAUGE_BLOCK_POSITION_DEFAULT: (f32, f32) = (291.0, 412.0); // CSkin.cs:6745 DaniSelect_Bloc2
pub(crate) const DAN_GAUGE_TITLE_POSITION_DEFAULT: (f32, f32) = (396.0, 429.0); // CSkin.cs:6746 DaniSelect_Text_Gauge
pub(crate) const DAN_GAUGE_VALUE_POSITION_DEFAULT: (f32, f32) = (370.0, 462.0); // CSkin.cs:6747 DaniSelect_Value_Gauge
pub(crate) const DAN_LEVEL_INTERVAL_DEFAULT: (f32, f32) = (10.0, 0.0); // CSkin.cs:6761 DaniSelect_Level_Number_Interval
pub(crate) const DAN_SOUL_NUMBER_INTERVAL_DEFAULT: (f32, f32) = (16.0, 0.0); // CSkin.cs:6763 DaniSelect_Soul_Number_Interval
pub(crate) const DAN_SOUL_NUMBER_TEXT_WIDTH_DEFAULT: f32 = 80.0; // CSkin.cs:6764 DaniSelect_Soul_Number_Text_Width
pub(crate) const DAN_EXAM_NUMBER_INTERVAL_DEFAULT: (f32, f32) = (16.0, 0.0); // CSkin.cs:6766 DaniSelect_Exam_Number_Interval
pub(crate) const DAN_EXAM_NUMBER_TEXT_WIDTH_DEFAULT: f32 = 45.0; // CSkin.cs:6767 DaniSelect_Exam_Number_Text_Width
pub(crate) const DAN_EXAM_SIZE_DEFAULT: f32 = 13.0; // CSkin.cs:6773 DaniSelect_Font_Exam_Size
pub(crate) const DAN_EXAM_INTERVAL_DEFAULT: (f32, f32) = (220.0, 0.0); // CSkin.cs:6784 DaniSelect_Exam_Interval
                                                                       // The title size and offset are read by the gameplay certificate's Dan_Cert ticker (lib.rs), not the list.
pub(crate) const DAN_ICON_TITLE_SIZE_DEFAULT: f32 = 18.0; // CSkin.cs:6805 DaniSelect_DanIconTitle_Size
pub(crate) const DAN_ICON_TITLE_OFFSET_DEFAULT: (f32, f32) = (0.0, 6.0); // CSkin.cs:6806 DaniSelect_DanIconTitle_Offset
pub(crate) const DAN_CHALLENGE_X_DEFAULT: [f32; 3] = [228.0, 456.0, 684.0]; // CSkin.cs:6789 DaniSelect_Challenge_Select_X
pub(crate) const DAN_CHALLENGE_Y_DEFAULT: [f32; 3] = [0.0, 0.0, 0.0]; // CSkin.cs:6790 DaniSelect_Challenge_Select_Y
                                                                      // CSkin.cs:6791-6795 DaniSelect_Challenge_Select_Rect: [Option, Start, Back] as (x, y, w, h).
pub(crate) const DAN_CHALLENGE_RECTS_DEFAULT: [(u32, u32, u32, u32); 3] =
    [(228, 0, 228, 720), (456, 0, 228, 720), (684, 0, 228, 720)];

// DaniSelect_Font_Exam_Size is in points (CPrivateFastFont), drawn at 96 dpi: 13 pt is 13 * 96/72 px.
const DAN_EXAM_POINT_TO_PX: f32 = 96.0 / 72.0;

// v0.5.3 CStage段位選択 timeline, in milliseconds from the stage's start (`ctDaniIn`).
const DAN_INTRO_DOORS_OPEN_MS: f64 = 3834.0;
const DAN_INTRO_LIST_MS: f64 = 5000.0;
const DAN_INTRO_END_MS: f64 = 6000.0;
const DAN_INTRO_LETTER_MS: [f64; 4] = [1645.0, 2188.0, 2646.0, 3152.0];
const DAN_INTRO_LETTER_X: [f32; 2] = [300.0, 980.0];
const DAN_INTRO_LETTER_Y: [f32; 2] = [198.0, 522.0];

impl SelectSkin {
    /// Replays the doors and letters the next time the dan filter opens (v0.5.3 builds `ctDaniIn` anew).
    pub fn restart_dan_intro(&mut self) {
        self.dan_intro_epoch_ms = None;
    }

    /// No-skin fallback: paints a dark background and skips bars.
    pub fn empty() -> SelectSkin {
        SelectSkin {
            menu_character: None,
            dan_donchan_loop: Vec::new(),
            dan_intro_epoch_ms: None,
            dan_intro_doors: None,
            dan_intro_text: None,
            puchi: None,
            menu_assets: Default::default(),
            menu_epoch_ms: None,
            resolution: (1920.0, 1080.0),
            background: Texture::solid(4, 4, 0xFF10_1010),
            nameplate_skin: None,
            nameplate_position: (54.0, 922.0),
            song_panel: None,
            header: None,
            footer: None,
            information_background: None,
            information_front: None,
            information_back: None,
            credit: None,
            timer: None,
            timer_position: (1722.0, 86.0),
            timer_interval: (46.0, 0.0), // CSkin.cs:6576 SongSelect_Timer_Interval
            select_epoch_ms: None,
            selection_hud: SelectionHud::empty(),
            bpm_number: None,
            frame_score: None,
            level_number: None,
            genre_backgrounds: Vec::new(),
            genre_background_dir: std::path::PathBuf::new(),
            genre_background_loader: None,
            genre_background_load_attempted: Vec::new(),
            genre_background_load_pending: Vec::new(),
            preimage_loader: None,
            preimage_default_path: PathBuf::new(),
            preimage_selected_path: None,
            preimage_current_path: None,
            preimage_texture: None,
            preimage_selected_at_ms: None,
            preimage_load_attempted: false,
            preimage_position: (180.0, 165.0),
            preimage_size: (300.0, 300.0),
            bar_select: None,
            bar_random: None,
            bar_back: None,
            bar_genre_overlay: None,
            song_number: None,
            song_number_x: Vec::new(),
            song_number_y: Vec::new(),
            song_number_interval: 24.0,
            song_select_crown: None,
            legacy_crown_sheet: false,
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
            song_title_size: 22.0,
            box_title_size: 28.0,
            title_max_width: 550.0,
            subtitle_max_width: 510.0,
            box_opening_interval: 1.0,
            subtitle_offset: (474.0, 135.0),
            subtitle_font_size: 20.0,
            dan_exam_anim_epoch_ms: None,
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
            list_wrap: true,
            list_rect: None,
            list_rows: None,
            list_detail_rect: (768, 128, 472, 312),
            list_icons: None,
            dan_list_badge: None,
            list_background: None,
            box_animation_enabled: true,
            select_skip_fade: false,
            shorten_frame_fade: false,
            bar_center_move: (0.0, 62.0),
            regular_crowns_offset: (30.0, 30.0),
            crown_mark_offset: (0.0, 0.0),
            rank_mark_offset: (0.0, 30.0),
            crown_difficulty_offsets: [(22.0, 22.0), (22.0, 52.0)],
            song_text_colors: OPEN_TAIKO_DEFAULT_SONG_TEXT_COLORS,
            text_override: None,
            info_foreground: false,
            difficulty_info_show: true,
            text_outline_scale: 1.0,
            title_font: None,
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
            dan_background: None,
            dan_script: None,
            modern_dan_root: None,
            modern_dan: OnceLock::new(),
            dan_script_commands: Vec::new(),
            dan_script_cache: HashMap::new(),
            dan_script_last_ms: None,
            dan_plate: None,
            dan_plates: None,
            dan_course_plate: None,
            dan_course_dir: None,
            legacy_format: false,
            dan_sides: None,
            dan_center_bar: None,
            dan_difficulty_symbol: None,
            dan_level_number: None,
            dan_exam_number: None,
            dan_soul_number: None,
            dan_exam_blocks: [None, None, None, None],
            dan_challenge: [None, None, None],
            dan_plate_position: DAN_PLATE_POSITION_DEFAULT,
            dan_plate_move: DAN_PLATE_MOVE_DEFAULT,
            dan_center_move: DAN_CENTER_MOVE_DEFAULT,
            dan_plate_title_offset: DAN_PLATE_TITLE_OFFSET_DEFAULT,
            dan_selected_title_offset: DAN_SELECTED_TITLE_OFFSET_DEFAULT,
            dan_plate_title_size: open_taiko_text_size(DAN_PLATE_TITLE_SIZE_DEFAULT),
            dan_title_size: open_taiko_text_size(DAN_TITLE_SIZE_DEFAULT),
            dan_sides_x: Vec::new(),
            dan_sides_y: Vec::new(),
            dan_detail_plate_position: DAN_DETAIL_PLATE_POSITION_DEFAULT,
            dan_title_x: Vec::new(),
            dan_title_y: Vec::new(),
            dan_difficulty_x: Vec::new(),
            dan_difficulty_y: Vec::new(),
            dan_level_x: Vec::new(),
            dan_level_y: Vec::new(),
            dan_level_interval: DAN_LEVEL_INTERVAL_DEFAULT,
            dan_exam_x: Vec::new(),
            dan_exam_y: Vec::new(),
            dan_exam_x_ex: Vec::new(),
            dan_exam_y_ex: Vec::new(),
            dan_exam_block_x: Vec::new(),
            dan_exam_block_y: Vec::new(),
            dan_exam_title_x: Vec::new(),
            dan_exam_title_y: Vec::new(),
            dan_exam_interval: DAN_EXAM_INTERVAL_DEFAULT,
            dan_exam_number_interval: DAN_EXAM_NUMBER_INTERVAL_DEFAULT,
            dan_exam_number_text_width: DAN_EXAM_NUMBER_TEXT_WIDTH_DEFAULT,
            dan_soul_number_interval: DAN_SOUL_NUMBER_INTERVAL_DEFAULT,
            dan_soul_number_text_width: DAN_SOUL_NUMBER_TEXT_WIDTH_DEFAULT,
            dan_exam_size: DAN_EXAM_SIZE_DEFAULT,
            dan_gauge_block_position: DAN_GAUGE_BLOCK_POSITION_DEFAULT,
            dan_gauge_title_position: DAN_GAUGE_TITLE_POSITION_DEFAULT,
            dan_gauge_value_position: DAN_GAUGE_VALUE_POSITION_DEFAULT,
            dan_challenge_x: Vec::new(),
            dan_challenge_y: Vec::new(),
            dan_challenge_rects: DAN_CHALLENGE_RECTS_DEFAULT,
            tower_background: None,
            tower_art: None,
            tower_script: None,
            tower_script_commands: Vec::new(),
            tower_script_cache: HashMap::new(),
            tower_script_last_ms: None,
            tower_bar_count: 7,
            tower_bar_x: Vec::new(),
            tower_bar_y: Vec::new(),
            tower_title_offset: (0.0, -30.0),
            tower_subtitle_offset: (0.0, 10.0),
            tower_title_size: 30.0,
            tower_title_max_width: 230.0,
            tower_subtitle_size: 30.0,
            tower_subtitle_max_width: 230.0,
        }
    }

    pub fn load(dir: &std::path::Path) -> Result<SelectSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/3_SongSelect");
        // Open-World Memories 0.7 and later draw the select screen from
        // Modules/Activities/song_select_core with no legacy Graphics/3_SongSelect
        // directory.  Keep the same native list renderer, but resolve the
        // selected skin's modern textures instead of failing on Background.png.
        let modern = dir.join("Modules/Activities/song_select_core");
        let modern_textures = modern.join("Textures");
        let modern_ui = modern_textures.is_dir();

        let mut bar_genres = Vec::new();
        let mut genre_index = 0usize;
        while let Ok(t) =
            texture::from_file(&base.join(format!("Bar_Genre/Bar_Genre_{genre_index}.png")))
        {
            bar_genres.push(t);
            genre_index += 1;
        }
        if bar_genres.is_empty() && modern_ui {
            // The modern list paints one white bar and tints it with the
            // selected skin's genre colour (draw_songselect.lua).  Mirror that
            // by reusing the same texture for all eight configured genres.
            if let Ok(bar) = texture::from_file(&modern_textures.join("bar.png")) {
                bar_genres = (0..8).map(|_| bar.clone()).collect();
            }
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
        let slot_list_with = |key: &str, default: &[f32]| -> Vec<f32> {
            let values = slot_list(key);
            if values.is_empty() {
                default.to_vec()
            } else {
                values
            }
        };

        let slot_x = slot_list("SongSelect_Bar_X");
        let slot_y = slot_list("SongSelect_Bar_Y");
        let configured_bar_count = config
            .get("SongSelect_Bar_Count")
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or_else(|| slot_x.len().min(slot_y.len()));
        let slot_x: Vec<_> = slot_x.into_iter().take(configured_bar_count).collect();
        let slot_y: Vec<_> = slot_y.into_iter().take(configured_bar_count).collect();
        let bar_anim_x = slot_list("SongSelect_Bar_Anim_X");
        let bar_anim_y = slot_list("SongSelect_Bar_Anim_Y");
        let tower_bar_x = slot_list("TowerSelect_Bar_X");
        let tower_bar_y = slot_list("TowerSelect_Bar_Y");
        let tower_bar_count = config
            .get("TowerSelect_Bar_Count")
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(tower_bar_x.len());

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
        let modern_optional = |name: &str| {
            modern_ui
                .then(|| texture::from_file(&modern_textures.join(name)).ok())
                .flatten()
        };
        let background = texture::from_file(&base.join("Background.png"))
            .or_else(|_| texture::from_file(&modern_textures.join("bg1.png")))
            .map_err(|e| e.to_string())?;
        let dan_dir = dir.join("Graphics/3_DaniSelect");
        let tower_dir = dir.join("Graphics/13_TowerSelect");
        let mut dan_script = LuaScript::load(&dan_dir.join("Script.lua")).ok();
        let mut dan_script_commands = Vec::new();
        let dan_script_init_error = dan_script
            .as_mut()
            .and_then(|script| script.init_into(&mut dan_script_commands).err());
        if let Some(error) = dan_script_init_error {
            eprintln!("tja-skin dan select Lua init: {error}");
            dan_script = None;
        }
        let mut tower_script = LuaScript::load(&tower_dir.join("Script.lua")).ok();
        let mut tower_script_commands = Vec::new();
        let tower_script_init_error = tower_script
            .as_mut()
            .and_then(|script| script.init_into(&mut tower_script_commands).err());
        if let Some(error) = tower_script_init_error {
            eprintln!("tja-skin tower select Lua init: {error}");
            tower_script = None;
        }

        // Both assets are needed for the first frame, but can load independently.
        let (fonts, puchi) = std::thread::scope(|scope| {
            let puchi = scope.spawn(|| crate::puchi::PuchiChara::load(dir, &config));
            let fonts = SkinFonts::load(dir, &config);
            (fonts, puchi.join().expect("puchi asset loader panicked"))
        });
        let title_font = fonts.main;
        let box_font = fonts.boxed;

        Ok(SelectSkin {
            menu_assets: crate::menu_assets::MenuAssets::load(dir, &config),
            menu_character: crate::menu_character::MenuCharacter::load(dir, &config),
            dan_donchan_loop: if config.format() == crate::config::SkinFormat::OpenTaiko05 {
                crate::load_numbered_frames(&dir.join("Graphics/3_SongSelect/Donchan/Loop"))
            } else {
                Vec::new()
            },
            dan_intro_epoch_ms: None,
            dan_intro_doors: optional(dan_dir.join("Dan_In.png")),
            dan_intro_text: optional(dan_dir.join("Dan_Text.png")),
            puchi,
            menu_epoch_ms: None,
            resolution: config.resolution(),
            background,
            nameplate_skin: Some(NameplateSkin::load(dir, &config)),
            nameplate_position: (
                player_offset("SongSelect_NamePlate_X", 0, 54.0),
                player_offset("SongSelect_NamePlate_Y", 0, 922.0),
            ),
            song_panel: optional(base.join("Song_Panel/Song_Panel_Song.png")),
            header: optional(base.join("Header.png")),
            footer: optional(base.join("Footer.png")),
            information_background: optional(dir.join("Graphics/5_information_BG.png")),
            information_front: optional(dir.join("Graphics/5_information.png")),
            information_back: optional(dir.join("Graphics/5_information2.png")),
            credit: optional(base.join("Credit.png")),
            timer: optional(base.join("Timer.png")),
            timer_position: config_pair("SongSelect_Timer", (1722.0, 86.0)),
            timer_interval: config_pair("SongSelect_Timer_Interval", (46.0, 0.0)), // CSkin.cs:6576
            select_epoch_ms: None,
            selection_hud: SelectionHud::load(dir, &config),
            bpm_number: optional(base.join("Bpm_Number.png")),
            frame_score: optional(base.join("Frame_Score.png")),
            level_number: optional(base.join("Level_Number.png")),
            genre_backgrounds,
            genre_background_dir: base.join("Genre_Background"),
            genre_background_loader: TextureLoader::new("tja-genre-background", true),
            genre_background_load_attempted: vec![false; GENRE_BACKGROUND_COUNT],
            genre_background_load_pending: vec![false; GENRE_BACKGROUND_COUNT],
            preimage_loader: TextureLoader::new("tja-song-preimage", false),
            preimage_default_path: base.join("PreImageDefault.png"),
            preimage_selected_path: None,
            preimage_current_path: None,
            preimage_texture: None,
            preimage_selected_at_ms: None,
            preimage_load_attempted: false,
            preimage_position: config_pair("SongSelect_Preimage", (180.0, 165.0)),
            preimage_size: config_pair("SongSelect_Preimage_Size", (300.0, 300.0)),
            bar_select: texture::from_file(&base.join("Bar_Select.png"))
                .ok()
                .or_else(|| modern_optional("barleft.png")),
            bar_random: optional(base.join("Bar_Genre_Random.png"))
                .or_else(|| modern_optional("bar_sticker_random.png"))
                .or_else(|| bar_genres.first().cloned()),
            bar_back: optional(base.join("Bar_Genre_Back.png"))
                .or_else(|| modern_optional("bar_sticker_back.png"))
                .or_else(|| bar_genres.first().cloned()),
            bar_genre_overlay: texture::from_file(&base.join("Bar_Genre_Overlay.png")).ok(),
            song_number: optional(base.join("Song_Number.png")),
            song_number_x: slot_list("SongSelect_SongNumber_X"),
            song_number_y: slot_list("SongSelect_SongNumber_Y"),
            song_number_interval: config_pair("SongSelect_SongNumber_Interval", (24.0, 0.0)).0,
            // displayRegularCrowns returns early when either sheet is missing
            // (CActSelect曲リスト L2850-2852), so both stay optional.
            song_select_crown: optional(base.join("SongSelect_Crown.png")),
            legacy_crown_sheet: config.format() == crate::config::SkinFormat::OpenTaiko05,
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
            song_title_size: open_taiko_text_size(
                config
                    .get("SongSelect_MusicName_Scale")
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(22.0),
            ),
            box_title_size: open_taiko_text_size(
                config
                    .get("SongSelect_BoxName_Scale")
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(28.0),
            ),
            title_max_width: config
                .get("SongSelect_Title_MaxSize")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(550.0),
            subtitle_max_width: config
                .get("SongSelect_SubTitle_MaxSize")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(510.0),
            box_opening_interval: config
                .get("SongSelect_Box_Opening_Interval")
                .and_then(|value| value.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(1.0),
            subtitle_offset: config_pair("SongSelect_Bar_SubTitle_Offset", (474.0, 135.0)),
            subtitle_font_size: open_taiko_text_size(
                config
                    .get("SongSelect_Subtitle_Scale")
                    .and_then(|value| value.split(',').next())
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(20.0),
            ),
            dan_exam_anim_epoch_ms: None,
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
            list_wrap: config.get("SongSelect_List_Wrap") != Some("0"),
            list_rect: if modern_ui {
                Some((60, 120, 900, 800))
            } else {
                config
                    .get("SongSelect_List_Rect")
                    .map(|_| config.rect4("SongSelect_List_Rect", (40, 128, 704, 504)))
                    .filter(|r| r.2 > 0 && r.3 > 0)
            },
            list_rows: modern_ui.then_some(7),
            list_detail_rect: if modern_ui {
                (990, 170, 820, 560)
            } else {
                config.rect4("SongSelect_List_Detail_Rect", (768, 128, 472, 312))
            },
            list_icons: optional(base.join("List_Icons.png")),
            dan_list_badge: optional(base.join("Dan_Badge.png"))
                .or_else(|| texture::from_file(&dan_dir.join("DanIcon.png")).ok()),
            list_background: optional(base.join("List_Background.png")),
            box_animation_enabled: config.get("SongSelect_Box_Animation") != Some("0"),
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
            crown_difficulty_offsets: [0, 1].map(|index| {
                (
                    player_offset(
                        "SongSelect_RegularCrowns_Difficulty_Cymbol_Offset_X",
                        index,
                        22.0,
                    ),
                    player_offset(
                        "SongSelect_RegularCrowns_Difficulty_Cymbol_Offset_Y",
                        index,
                        if index == 0 { 22.0 } else { 52.0 },
                    ),
                )
            }),
            song_text_colors,
            text_override: config
                .get("Text_ForeColor")
                .map(|_| config.text_colors((0xFFFFFFFF, 0xFF000000))),
            info_foreground: config.int2("SongSelect_Info_Foreground", 0) != 0,
            difficulty_info_show: config.int2("SongSelect_Difficulty_Table_Show", 1) != 0,
            text_outline_scale: config.text_outline_scale(),
            title_font,
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
            dan_background: optional(dan_dir.join("Background.png")),
            dan_script,
            modern_dan_root: Some(dir.to_path_buf()),
            modern_dan: OnceLock::new(),
            dan_script_commands,
            dan_script_cache: HashMap::new(),
            dan_script_last_ms: None,
            dan_plate: optional(dan_dir.join("Plate.png")),
            dan_plates: optional(dan_dir.join("DanPlates.png")),
            dan_course_plate: None,
            dan_course_dir: None,
            legacy_format: config.format() == crate::config::SkinFormat::OpenTaiko05,
            dan_sides: optional(dan_dir.join("DanSides.png")),
            dan_center_bar: optional(dan_dir.join("Bar_Center.png")),
            dan_difficulty_symbol: optional(dan_dir.join("Difficulty_Cymbol.png")),
            dan_level_number: optional(dan_dir.join("Level_Number.png")),
            dan_exam_number: optional(dan_dir.join("ExamNumber.png")),
            dan_soul_number: optional(dan_dir.join("SoulNumber.png")),
            dan_exam_blocks: [0, 1, 2, 3]
                .map(|index| optional(dan_dir.join(format!("Bloc{index}.png")))),
            dan_challenge: [
                optional(dan_dir.join("Challenge_Select_0.png")),
                optional(dan_dir.join("Challenge_Select_1.png")),
                optional(dan_dir.join("Challenge_Select_2.png")),
            ],
            dan_plate_position: config_pair("DaniSelect_Plate", DAN_PLATE_POSITION_DEFAULT),
            dan_plate_move: config_pair("DaniSelect_Plate_Move", DAN_PLATE_MOVE_DEFAULT),
            dan_center_move: config_pair("DaniSelect_Plate_Center_Move", DAN_CENTER_MOVE_DEFAULT),
            dan_plate_title_offset: config_pair(
                "DaniSelect_Plate_Title_Offset",
                DAN_PLATE_TITLE_OFFSET_DEFAULT,
            ),
            dan_selected_title_offset: config_pair(
                "DaniSelect_DanPlateTitle_Offset",
                DAN_SELECTED_TITLE_OFFSET_DEFAULT,
            ),
            dan_plate_title_size: open_taiko_text_size(
                config
                    .get("DaniSelect_DanPlateTitle_Size")
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(DAN_PLATE_TITLE_SIZE_DEFAULT),
            ),
            dan_title_size: open_taiko_text_size(
                config
                    .get("DaniSelect_Font_DanSong_Size")
                    .and_then(|value| value.trim().parse().ok())
                    .unwrap_or(DAN_TITLE_SIZE_DEFAULT),
            ),
            dan_sides_x: slot_list_with("DaniSelect_DanSides_X", &[243.0, 1199.0]),
            dan_sides_y: slot_list_with("DaniSelect_DanSides_Y", &[143.0, 143.0]),
            dan_detail_plate_position: config_pair(
                "DaniSelect_DanPlate",
                DAN_DETAIL_PLATE_POSITION_DEFAULT,
            ),
            dan_title_x: slot_list_with("DaniSelect_Title_X", &[401.0; 3]),
            dan_title_y: slot_list_with("DaniSelect_Title_Y", &[173.0, 246.0, 319.0]),
            dan_difficulty_x: slot_list_with("DaniSelect_Difficulty_Cymbol_X", &[377.0; 3]),
            dan_difficulty_y: slot_list_with(
                "DaniSelect_Difficulty_Cymbol_Y",
                &[180.0, 253.0, 326.0],
            ),
            dan_level_x: slot_list_with("DaniSelect_Level_Number_X", &[383.0; 3]),
            dan_level_y: slot_list_with("DaniSelect_Level_Number_Y", &[207.0, 280.0, 353.0]),
            dan_level_interval: config_pair(
                "DaniSelect_Level_Number_Interval",
                DAN_LEVEL_INTERVAL_DEFAULT,
            ),
            dan_exam_x: slot_list_with("DaniSelect_Exam_X", &[590.0; 3]),
            dan_exam_y: slot_list_with("DaniSelect_Exam_Y", &[455.0, 543.0, 631.0]),
            dan_exam_x_ex: slot_list_with("DaniSelect_Exam_X_Ex", &[536.0; 3]),
            dan_exam_y_ex: slot_list_with("DaniSelect_Exam_Y_Ex", &[455.0, 543.0, 631.0]),
            dan_exam_block_x: slot_list_with("DaniSelect_Exam_Bloc_X", &[515.0; 3]),
            dan_exam_block_y: slot_list_with("DaniSelect_Exam_Bloc_Y", &[412.0, 500.0, 588.0]),
            dan_exam_title_x: slot_list_with("DaniSelect_Exam_Title_X", &[614.0; 3]),
            dan_exam_title_y: slot_list_with("DaniSelect_Exam_Title_Y", &[429.0, 517.0, 605.0]),
            dan_exam_interval: config_pair("DaniSelect_Exam_Interval", DAN_EXAM_INTERVAL_DEFAULT),
            dan_exam_number_interval: config_pair(
                "DaniSelect_Exam_Number_Interval",
                DAN_EXAM_NUMBER_INTERVAL_DEFAULT,
            ),
            dan_exam_number_text_width: config
                .get("DaniSelect_Exam_Number_Text_Width")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(DAN_EXAM_NUMBER_TEXT_WIDTH_DEFAULT),
            dan_soul_number_interval: config_pair(
                "DaniSelect_Soul_Number_Interval",
                DAN_SOUL_NUMBER_INTERVAL_DEFAULT,
            ),
            dan_soul_number_text_width: config
                .get("DaniSelect_Soul_Number_Text_Width")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(DAN_SOUL_NUMBER_TEXT_WIDTH_DEFAULT),
            dan_exam_size: config
                .get("DaniSelect_Font_Exam_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(DAN_EXAM_SIZE_DEFAULT),
            dan_gauge_block_position: config_pair(
                "DaniSelect_Bloc2",
                DAN_GAUGE_BLOCK_POSITION_DEFAULT,
            ),
            dan_gauge_title_position: config_pair(
                "DaniSelect_Text_Gauge",
                DAN_GAUGE_TITLE_POSITION_DEFAULT,
            ),
            dan_gauge_value_position: config_pair(
                "DaniSelect_Value_Gauge",
                DAN_GAUGE_VALUE_POSITION_DEFAULT,
            ),
            dan_challenge_x: slot_list_with(
                "DaniSelect_Challenge_Select_X",
                &DAN_CHALLENGE_X_DEFAULT,
            ),
            dan_challenge_y: slot_list_with(
                "DaniSelect_Challenge_Select_Y",
                &DAN_CHALLENGE_Y_DEFAULT,
            ),
            dan_challenge_rects: [
                config.rect4(
                    "DaniSelect_Challenge_Select_Rect_Option",
                    DAN_CHALLENGE_RECTS_DEFAULT[0],
                ),
                config.rect4(
                    "DaniSelect_Challenge_Select_Rect_Start",
                    DAN_CHALLENGE_RECTS_DEFAULT[1],
                ),
                config.rect4(
                    "DaniSelect_Challenge_Select_Rect_Back",
                    DAN_CHALLENGE_RECTS_DEFAULT[2],
                ),
            ],
            tower_background: optional(tower_dir.join("Background.png")),
            tower_art: optional(tower_dir.join("Tower.png")),
            tower_script,
            tower_script_commands,
            tower_script_cache: HashMap::new(),
            tower_script_last_ms: None,
            tower_bar_count,
            tower_bar_x,
            tower_bar_y,
            tower_title_offset: config_pair("TowerSelect_Title_Offset", (0.0, -30.0)),
            tower_subtitle_offset: config_pair("TowerSelect_SubTitle_Offset", (0.0, 10.0)),
            tower_title_size: config
                .get("TowerSelect_Title_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(30.0),
            tower_title_max_width: config
                .get("TowerSelect_Title_MaxWidth")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(230.0),
            tower_subtitle_size: config
                .get("TowerSelect_SubTitle_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(30.0),
            tower_subtitle_max_width: config
                .get("TowerSelect_SubTitle_MaxWidth")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(230.0),
        })
    }
}
