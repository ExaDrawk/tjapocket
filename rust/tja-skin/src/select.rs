//! Song select skin: background, genre bars and selection frame laid out by
//! SongSelectConfig.ini's 9-slot coordinates (OpenTaiko CStageSongSelect).

#![allow(clippy::items_after_test_module)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use tja_render::font::{draw_text, GlyphFont};
use tja_render::ini::parse_hex_color;
use tja_render::{decimal_digits, Frame, Texture};

use crate::backdrop::{
    draw_tiled, opaque_tiled_background_covers_frame, GENRE_BACKGROUND_COUNT,
    GENRE_BACKGROUND_FADE_MS,
};
use crate::config::SkinConfig;
use crate::fonts::{open_taiko_outline_radius, open_taiko_text_size, SkinFonts};
use crate::lua::{LuaDrawCommand, LuaScript};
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
mod tests {
    #[test]
    fn bpm_panel_draws_distinct_values_from_the_units_origin_with_xy_intervals() {
        let mut skin = SelectSkin::empty();
        skin.show_bpm = true;
        skin.bpm_number = Some(Texture::from_argb(10, 1,
            (0..10).map(|digit| 0xFF00_0000 | (digit + 1)).collect()));
        skin.bpm_x = vec![20.0, 50.0, 90.0];
        skin.bpm_y = vec![10.0; 3];
        skin.bpm_interval = (3.0, 2.0);
        let mut song = SongBar {
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(), subtitle: String::new(), genre: 0, level: 1,
            course: "Oni".into(), course_index: 3, levels: [-1, -1, -1, 1, -1],
            bpms: [123, 89, 4567], maker: String::new(),
            background_type: 0, background_color: 0, bar_color: 0,
            text_colors: (0, 0), clears: [0; 5], ranks: [0; 5],
        };
        for values in [[123, 89, 4567], [0, 9, 10]] {
            song.bpms = values;
            for scale in [1, 2] {
                let (width, height) = (110 * scale, 16 * scale);
                let mut pixels = vec![0; width * height];
                skin.draw_song_info(&mut Frame::new(&mut pixels, width, height), scale as f32, &song);
                let mut expected = vec![0; pixels.len()];
                for (slot, value) in values.iter().enumerate() {
                    for (index, digit) in value.to_string().bytes().rev().enumerate() {
                        let x = ([20, 50, 90][slot] - index * 3) * scale;
                        let y = (10 - index * 2) * scale;
                        for row in y..y + scale {
                            expected[row * width + x..row * width + x + scale]
                                .fill(0xFF00_0000 | u32::from(digit - b'0' + 1));
                        }
                    }
                }
                assert_eq!(pixels, expected, "values={values:?}, scale={scale}");
            }
        }
    }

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
    fn song_select_font_sizes_follow_current_opentaiko() {
        let skin = SelectSkin::load(Path::new("../../app/src/main/assets/skins/akira-nijiiro"))
            .expect("Akira skin");
        assert!((skin.song_title_size - 28.6).abs() < 0.001);
        assert!((skin.box_title_size - 36.4).abs() < 0.001);
        assert!((skin.subtitle_font_size - 16.9).abs() < 0.001);
    }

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
    fn nijiiro_countdown_uses_720p_intervals_for_all_three_digits() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut skin = SelectSkin::load(&root).unwrap();
        assert!((skin.timer_interval.0 - 62.0 * 2.0 / 3.0).abs() < 0.001);
        skin.select_epoch_ms = Some(0.0);
        let mut actual = vec![0; 1280 * 720];
        skin.draw_countdown_timer(&mut Frame::new(&mut actual, 1280, 720), 1.0, 0.0);
        let mut expected = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut expected, 1280, 720);
        let timer = skin.timer.as_ref().unwrap();
        // CStageSongSelect's least-significant-first loop, in 720p units.
        for (digit, x) in [(0, 1210.0), (0, 1168.0), (1, 1128.0)] {
            timer.blit(&mut frame, digit * 46, 0, 46, 64, x, 57.0, 46.0, 64.0);
        }
        assert_eq!(actual, expected);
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
    fn center_bar_nine_slice_covers_non_divisible_texture_remainders() {
        let skin = SelectSkin::empty();
        let color = 0xFFFF_0000;
        let texture = Texture::solid(7, 5, color);
        let (width, height) = (16, 16);
        let mut pixels = vec![0; width * height];

        skin.draw_bar_center(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            &texture,
            2.0,
            3.0,
            0.0,
            0.0,
            None,
            false,
            false,
            1.0,
        );

        for y in 3..8 {
            for x in 2..9 {
                assert_eq!(
                    pixels[y * width + x],
                    color,
                    "unpainted pixel at ({x}, {y})"
                );
            }
        }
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpms: [120; 3],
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpms: [120; 3],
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
    fn genre_background_clock_pauses_and_resumes_at_the_same_position() {
        let mut skin = SelectSkin::empty();

        assert_eq!(skin.background_elapsed_ms(1_000.0, false), 0.0);
        assert_eq!(skin.background_elapsed_ms(1_300.0, true), 300.0);
        assert_eq!(skin.background_elapsed_ms(1_800.0, true), 300.0);
        assert_eq!(skin.background_elapsed_ms(2_000.0, false), 300.0);
        assert_eq!(skin.background_elapsed_ms(2_050.0, false), 350.0);
        assert_eq!(skin.background_elapsed_ms(2_060.0, true), 360.0);
        assert_eq!(skin.background_elapsed_ms(3_060.0, true), 360.0);
        assert_eq!(skin.background_elapsed_ms(3_100.0, false), 360.0);
        assert_eq!(skin.background_elapsed_ms(3_125.0, false), 385.0);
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1; 5],
            bpms: [120; 3],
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpms: [120; 3],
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: title.to_string(),
            subtitle: String::new(),
            genre: 4,
            level: 10,
            course: "ONI".to_string(),
            course_index: 3,
            levels: [-1, -1, -1, 10, -1],
            bpms: [280; 3],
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: "まださいたま2000".to_string(),
            subtitle: String::new(),
            genre: 4,
            level: 10,
            course: "ONI".to_string(),
            course_index: 3,
            levels: [-1, -1, -1, 10, -1],
            bpms: [280; 3],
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Random,
            title: "Random Song".into(),
            subtitle: String::new(),
            genre: 0,
            level: 0,
            course: String::new(),
            course_index: 0,
            levels: [-1; 5],
            bpms: [0; 3],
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
    fn score_table_keeps_authored_size_and_scale_in_a_larger_frame() {
        let mut hud = super::SelectionHud::empty();
        hud.tables = (0..6).map(|_| Some(Texture::solid(4, 3, 0xFFFF_0000))).collect();
        hud.table_load_attempted = vec![true; 6];
        hud.table_pos = (2.0, 1.0);
        let mut pixels = vec![0; 20 * 12];
        hud.draw(&mut Frame::new(&mut pixels, 20, 12), 2.0, 1, None);
        for y in 0..12 {
            for x in 0..20 {
                assert_eq!(pixels[y * 20 + x], if (4..12).contains(&x) && (2..8).contains(&y) { 0xFFFF_0000 } else { 0 }, "({x}, {y})");
            }
        }
    }

    #[test]
    fn score_board_maps_distinct_rank_crown_medal_and_score_digits_to_each_slot() {
        let mut hud = super::SelectionHud::empty();
        hud.board_number = Some(Texture::from_argb(10, 1, (0..10).map(|digit| 0xFF00_0000 | (digit + 1)).collect()));
        hud.board_number_positions = (0..13).map(|slot| (20.0 + slot as f32 * 30.0, 2.0)).collect();
        hud.board_number_interval = (2.0, 0.0);
        hud.stats = super::SelectionHudStats {
            score_rank_counts: [1, 2, 3, 10, 12, 23, 101],
            crown_counts: [0, 4, 15, 206],
            medals: 7890,
        };
        let mut pixels = vec![0; 420 * 5];
        hud.draw(&mut Frame::new(&mut pixels, 420, 5), 1.0, 1, Some((3, 1_234_567)));
        let values = [1, 2, 3, 10, 12, 23, 101, 0, 4, 15, 206, 7890, 1_234_567];
        let mut expected = vec![0; pixels.len()];
        for (slot, value) in values.iter().enumerate() {
            let digits = value.to_string();
            for (index, digit) in digits.bytes().rev().enumerate() {
                let x = 20 + slot * 30 + digits.len() - index * 2;
                expected[2 * 420 + x] = 0xFF00_0000 | u32::from(digit - b'0' + 1);
            }
        }
        assert_eq!(pixels, expected);
    }

    #[test]
    fn score_pad_selection_matches_current_and_legacy_board_formats() {
        let mut skin = SelectSkin::empty();
        assert_eq!(skin.hud_table_index(None), 1);
        for course in 0..6 {
            assert_eq!(skin.hud_table_index(Some(course)), course);
        }
        skin.legacy_crown_sheet = true;
        assert_eq!(skin.hud_table_index(None), 5);
        for course in 0..5 {
            assert_eq!(skin.hud_table_index(Some(course)), 5);
        }
        let mut hud = super::SelectionHud::empty();
        hud.tables = (0..6).map(|table| Some(Texture::solid(1, 1, 0xFF00_0000 | table))).collect();
        hud.table_load_attempted = vec![true; 6];
        let mut pixels = [0];
        hud.draw(&mut Frame::new(&mut pixels, 1, 1), 1.0, 1, None);
        assert_eq!(pixels[0], 0xFF00_0001, "current Normal table");
        hud.legacy_board = true;
        hud.draw(&mut Frame::new(&mut pixels, 1, 1), 1.0, 1, None);
        assert_eq!(pixels[0], 0xFF00_0005, "legacy Oni/Ura table matches its counts");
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: title.into(),
            subtitle: subtitle.into(),
            genre: 4,
            level: 10,
            course: "ONI".into(),
            course_index: 3,
            levels: [-1, -1, -1, 10, -1],
            bpms: [280; 3],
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
    fn legacy_song_bar_marks_follow_v051_oni_ura_rules() {
        use super::regular_mark_course;
        assert_eq!(regular_mark_course(&[4, 4, 4, 0, 0], true, true), None);
        assert_eq!(regular_mark_course(&[7, 7, 7, 0, 0], true, false), None);
        assert_eq!(
            regular_mark_course(&[0, 0, 0, 4, 1], true, true),
            Some(3),
            "failed Ura must not suppress Oni crown"
        );
        assert_eq!(regular_mark_course(&[0, 0, 0, 4, 2], true, true), Some(4));
        assert_eq!(regular_mark_course(&[0, 0, 0, 7, 1], true, false), Some(4));
        assert!((super::center_crown_scale(62.0) - 0.9).abs() < 1e-6);
        assert_eq!(regular_mark_course(&[4, 4, 4, 0, 0], false, true), Some(2));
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
    fn pocket_simple_has_required_song_bar_record_and_course_sheets() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let skin = SelectSkin::load(&dir).expect("Pocket Simple select skin");
        assert!(skin.song_select_crown.is_some(), "SongSelect_Crown.png is required: its absence also hides score ranks");
        assert!(skin.song_select_score_rank.is_some(), "ScoreRank.png is required");
        assert!(skin.frame_score.is_some(), "Frame_Score.png is required for course cards");
        assert!(skin.level_number.is_some(), "Level_Number.png is required for course levels");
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
    fn bundled_rank_marks_match_every_sheet_row_and_hide_unranked_records() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins");
        for name in ["jpn-nijiiro", "pocket-simple"] {
            let mut skin = SelectSkin::load(&root.join(name)).unwrap();
            // Isolate the rank artwork from the separate course symbol.
            skin.dan_difficulty_symbol = None;
            let mut song = SongBar {
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
                kind: SongBarKind::Song,
                title: String::new(),
                subtitle: String::new(),
                genre: 0,
                level: 5,
                course: "ONI".into(),
                course_index: 3,
                levels: [-1, -1, -1, 5, -1],
                bpms: [120; 3],
                maker: String::new(),
                background_type: 0,
                background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
                bar_color: CUSTOM_CHARTS_BAR_COLOR,
                text_colors: (0xFFFF_FFFF, 0xFF20_2020),
                clears: [0; 5],
                ranks: [0; 5],
            };
            let rank = skin.song_select_score_rank.as_ref().unwrap();
            let row_height = rank.height as f32 / 7.0;
            for scale in [1.0, 0.75] {
                for table_value in 0..=7 {
                    song.ranks[3] = table_value;
                    let mut actual = vec![0xFF12_3456; 640 * 360];
                    let mut expected = actual.clone();
                    skin.draw_regular_crowns(
                        &mut Frame::new(&mut actual, 640, 360),
                        scale, &song, 300.0, 180.0, 0.8, 0.0,
                    );
                    if table_value > 0 {
                        // Independent row index; do not use score_rank_cell.
                        let start = ((table_value - 1) as f32 * row_height).round() as usize;
                        let end = (table_value as f32 * row_height).round() as usize;
                        let width = rank.width as f32 * 0.8 * scale;
                        let height = row_height * 0.8 * scale;
                        rank.blit(
                            &mut Frame::new(&mut expected, 640, 360),
                            0, start, rank.width, end - start,
                            (300.0 + skin.rank_mark_offset.0) * scale - width / 2.0,
                            (180.0 + skin.rank_mark_offset.1) * scale - height / 2.0,
                            width, height,
                        );
                        assert!(expected.iter().any(|pixel| *pixel != 0xFF12_3456));
                    }
                    assert!(actual == expected,
                        "{name}: table rank {table_value}, render scale {scale}");
                }
            }
        }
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
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
            kind: SongBarKind::Song,
            title: String::new(),
            subtitle: String::new(),
            genre: 0,
            level: 1,
            course: "NORMAL".into(),
            course_index: 1,
            levels: [-1, 1, -1, -1, -1],
            bpms: [120; 3],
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

        drop(render);
        skin.legacy_crown_sheet = true;
        skin.song_select_crown = Some(Texture::solid(45, 3, 0xFF00_FF00));
        skin.dan_difficulty_symbol = Some(Texture::solid(10, 2, 0xFFFF_00FF));
        let mut pixels = vec![0; width * height];
        skin.draw_regular_crowns(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            &cleared[1],
            100.0,
            50.0,
            0.9,
            2.0,
        );
        assert_eq!(pixels[50 * width + 100], 0xFF00_FF00, "legacy crown");
        assert_eq!(
            pixels[82 * width + 100],
            0xFF00_FFFF,
            "legacy rank's independent motion"
        );
        assert!(
            !pixels.contains(&0xFFFF_00FF),
            "v0.5.1 bars must not draw separate difficulty symbols"
        );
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
    menu_assets: crate::menu_assets::MenuAssets,
    menu_character: Option<crate::menu_character::MenuCharacter>,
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
    background_pause_started_ms: Option<f64>,
    background_paused_total_ms: f64,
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
    list_detail_rect: (u32, u32, u32, u32),
    list_icons: Option<Texture>,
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
    dan_script_commands: Vec<LuaDrawCommand>,
    dan_script_cache: HashMap<String, Texture>,
    dan_script_last_ms: Option<f64>,
    dan_plate: Option<Texture>,
    dan_plates: Option<Texture>,
    dan_sides: Option<Texture>,
    dan_center_bar: Option<Texture>,
    dan_difficulty_symbol: Option<Texture>,
    dan_level_number: Option<Texture>,
    dan_exam_number: Option<Texture>,
    dan_soul_number: Option<Texture>,
    dan_exam_blocks: [Option<Texture>; 4],
    dan_icon: Option<Texture>,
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
    dan_icon_x: Vec<f32>,
    dan_icon_y: Vec<f32>,
    dan_icon_colors: Vec<u32>,
    dan_icon_title_offset: (f32, f32),
    dan_icon_title_size: f32,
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

impl SelectSkin {
    /// No-skin fallback: paints a dark background and skips bars.
    pub fn empty() -> SelectSkin {
        SelectSkin {
            menu_character: None,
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
            timer_interval: (62.0, 0.0),
            select_epoch_ms: None,
            background_pause_started_ms: None,
            background_paused_total_ms: 0.0,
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
            list_detail_rect: (768, 128, 472, 312),
            list_icons: None,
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
            dan_script_commands: Vec::new(),
            dan_script_cache: HashMap::new(),
            dan_script_last_ms: None,
            dan_plate: None,
            dan_plates: None,
            dan_sides: None,
            dan_center_bar: None,
            dan_difficulty_symbol: None,
            dan_level_number: None,
            dan_exam_number: None,
            dan_soul_number: None,
            dan_exam_blocks: [None, None, None, None],
            dan_icon: None,
            dan_challenge: [None, None, None],
            dan_plate_position: (960.0, 15.0),
            dan_plate_move: (78.0, 0.0),
            dan_center_move: (0.0, 22.0),
            dan_plate_title_offset: (3.0, 54.0),
            dan_selected_title_offset: (0.0, -50.0),
            dan_plate_title_size: 60.0,
            dan_title_size: 24.0,
            dan_sides_x: Vec::new(),
            dan_sides_y: Vec::new(),
            dan_detail_plate_position: (260.0, 451.0),
            dan_title_x: Vec::new(),
            dan_title_y: Vec::new(),
            dan_difficulty_x: Vec::new(),
            dan_difficulty_y: Vec::new(),
            dan_level_x: Vec::new(),
            dan_level_y: Vec::new(),
            dan_level_interval: (15.0, 0.0),
            dan_exam_x: Vec::new(),
            dan_exam_y: Vec::new(),
            dan_exam_x_ex: Vec::new(),
            dan_exam_y_ex: Vec::new(),
            dan_exam_block_x: Vec::new(),
            dan_exam_block_y: Vec::new(),
            dan_exam_title_x: Vec::new(),
            dan_exam_title_y: Vec::new(),
            dan_exam_interval: (330.0, 0.0),
            dan_exam_number_interval: (24.0, 0.0),
            dan_exam_number_text_width: 67.0,
            dan_soul_number_interval: (24.0, 0.0),
            dan_soul_number_text_width: 120.0,
            dan_exam_size: 18.0,
            dan_gauge_block_position: (436.0, 618.0),
            dan_gauge_title_position: (594.0, 643.0),
            dan_gauge_value_position: (555.0, 693.0),
            dan_icon_x: Vec::new(),
            dan_icon_y: Vec::new(),
            dan_icon_colors: Vec::new(),
            dan_icon_title_offset: (0.0, 6.0),
            dan_icon_title_size: 18.0,
            dan_challenge_x: Vec::new(),
            dan_challenge_y: Vec::new(),
            dan_challenge_rects: [(0, 0, 0, 0); 3],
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

        let fonts = SkinFonts::load(dir, &config);
        let title_font = fonts.main;
        let box_font = fonts.boxed;

        Ok(SelectSkin {
            menu_assets: crate::menu_assets::MenuAssets::load(dir,&config),
            menu_character: crate::menu_character::MenuCharacter::load(dir, &config),
            puchi: crate::puchi::PuchiChara::load(dir, &config),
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
            footer: optional(base.join("Footer.png")),
            information_background: optional(dir.join("Graphics/5_information_BG.png")),
            information_front: optional(dir.join("Graphics/5_information.png")),
            information_back: optional(dir.join("Graphics/5_information2.png")),
            credit: optional(base.join("Credit.png")),
            timer: optional(base.join("Timer.png")),
            timer_position: config_pair("SongSelect_Timer", (1722.0, 86.0)),
            timer_interval: config_pair("SongSelect_Timer_Interval", (62.0, 0.0)),
            select_epoch_ms: None,
            background_pause_started_ms: None,
            background_paused_total_ms: 0.0,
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
            bar_select: texture::from_file(&base.join("Bar_Select.png")).ok(),
            bar_random: optional(base.join("Bar_Genre_Random.png")),
            bar_back: optional(base.join("Bar_Genre_Back.png")),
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
            list_rect: config.get("SongSelect_List_Rect").map(|_| config.rect4("SongSelect_List_Rect", (40, 128, 704, 504)))
                .filter(|r| r.2 > 0 && r.3 > 0),
            list_detail_rect: config.rect4("SongSelect_List_Detail_Rect", (768, 128, 472, 312)),
            list_icons: optional(base.join("List_Icons.png")),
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
            text_override: config.get("Text_ForeColor").map(|_| config.text_colors((0xFFFFFFFF, 0xFF000000))),
            info_foreground: config.int2("SongSelect_Info_Foreground",0)!=0,
            difficulty_info_show: config.int2("SongSelect_Difficulty_Table_Show",1)!=0,
            text_outline_scale: config.text_outline_scale(),
            title_font,
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
            dan_background: optional(dan_dir.join("Background.png")),
            dan_script,
            dan_script_commands,
            dan_script_cache: HashMap::new(),
            dan_script_last_ms: None,
            dan_plate: optional(dan_dir.join("Plate.png")),
            dan_plates: optional(dan_dir.join("DanPlates.png")),
            dan_sides: optional(dan_dir.join("DanSides.png")),
            dan_center_bar: optional(dan_dir.join("Bar_Center.png")),
            dan_difficulty_symbol: optional(dan_dir.join("Difficulty_Cymbol.png")),
            dan_level_number: optional(dan_dir.join("Level_Number.png")),
            dan_exam_number: optional(dan_dir.join("ExamNumber.png")),
            dan_soul_number: optional(dan_dir.join("SoulNumber.png")),
            dan_exam_blocks: [0, 1, 2, 3]
                .map(|index| optional(dan_dir.join(format!("Bloc{index}.png")))),
            dan_icon: optional(dan_dir.join("DanIcon.png")),
            dan_challenge: [
                optional(dan_dir.join("Challenge_Select_0.png")),
                optional(dan_dir.join("Challenge_Select_1.png")),
                optional(dan_dir.join("Challenge_Select_2.png")),
            ],
            dan_plate_position: config_pair("DaniSelect_Plate", (640.0, 10.0)),
            dan_plate_move: config_pair("DaniSelect_Plate_Move", (52.0, 0.0)),
            dan_center_move: config_pair("DaniSelect_Plate_Center_Move", (0.0, 15.0)),
            dan_plate_title_offset: config_pair("DaniSelect_Plate_Title_Offset", (2.0, 36.0)),
            dan_selected_title_offset: config_pair("DaniSelect_DanPlateTitle_Offset", (0.0, -50.0)),
            dan_plate_title_size: config
                .get("DaniSelect_DanPlateTitle_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(60.0),
            dan_title_size: config
                .get("DaniSelect_Font_DanSong_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(24.0),
            dan_sides_x: slot_list_with("DaniSelect_DanSides_X", &[243.0, 1199.0]),
            dan_sides_y: slot_list_with("DaniSelect_DanSides_Y", &[143.0, 143.0]),
            dan_detail_plate_position: config_pair("DaniSelect_DanPlate", (173.0, 301.0)),
            dan_title_x: slot_list_with("DaniSelect_Title_X", &[401.0; 3]),
            dan_title_y: slot_list_with("DaniSelect_Title_Y", &[173.0, 246.0, 319.0]),
            dan_difficulty_x: slot_list_with("DaniSelect_Difficulty_Cymbol_X", &[377.0; 3]),
            dan_difficulty_y: slot_list_with(
                "DaniSelect_Difficulty_Cymbol_Y",
                &[180.0, 253.0, 326.0],
            ),
            dan_level_x: slot_list_with("DaniSelect_Level_Number_X", &[383.0; 3]),
            dan_level_y: slot_list_with("DaniSelect_Level_Number_Y", &[207.0, 280.0, 353.0]),
            dan_level_interval: config_pair("DaniSelect_Level_Number_Interval", (10.0, 0.0)),
            dan_exam_x: slot_list_with("DaniSelect_Exam_X", &[590.0; 3]),
            dan_exam_y: slot_list_with("DaniSelect_Exam_Y", &[455.0, 543.0, 631.0]),
            dan_exam_x_ex: slot_list_with("DaniSelect_Exam_X_Ex", &[536.0; 3]),
            dan_exam_y_ex: slot_list_with("DaniSelect_Exam_Y_Ex", &[455.0, 543.0, 631.0]),
            dan_exam_block_x: slot_list_with("DaniSelect_Exam_Bloc_X", &[515.0; 3]),
            dan_exam_block_y: slot_list_with("DaniSelect_Exam_Bloc_Y", &[412.0, 500.0, 588.0]),
            dan_exam_title_x: slot_list_with("DaniSelect_Exam_Title_X", &[614.0; 3]),
            dan_exam_title_y: slot_list_with("DaniSelect_Exam_Title_Y", &[429.0, 517.0, 605.0]),
            dan_exam_interval: config_pair("DaniSelect_Exam_Interval", (220.0, 0.0)),
            dan_exam_number_interval: config_pair("DaniSelect_Exam_Number_Interval", (16.0, 0.0)),
            dan_exam_number_text_width: config
                .get("DaniSelect_Exam_Number_Text_Width")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(45.0),
            dan_soul_number_interval: config_pair("DaniSelect_Soul_Number_Interval", (16.0, 0.0)),
            dan_soul_number_text_width: config
                .get("DaniSelect_Soul_Number_Text_Width")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(80.0),
            dan_exam_size: config
                .get("DaniSelect_Font_Exam_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(13.0),
            dan_gauge_block_position: config_pair("DaniSelect_Bloc2", (291.0, 412.0)),
            dan_gauge_title_position: config_pair("DaniSelect_Text_Gauge", (396.0, 429.0)),
            dan_gauge_value_position: config_pair("DaniSelect_Value_Gauge", (370.0, 462.0)),
            dan_icon_x: slot_list_with("DaniSelect_DanIcon_X", &[314.0; 3]),
            dan_icon_y: slot_list_with("DaniSelect_DanIcon_Y", &[190.0, 263.0, 336.0]),
            dan_icon_colors: config
                .get("DaniSelect_DanIcon_Color")
                .map(|values| values.split(',').filter_map(parse_hex_color).collect())
                .unwrap_or_else(|| {
                    [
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
                    .to_vec()
                }),
            dan_icon_title_offset: config_pair("DaniSelect_DanIconTitle_Offset", (0.0, 6.0)),
            dan_icon_title_size: config
                .get("DaniSelect_DanIconTitle_Size")
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(18.0),
            dan_challenge_x: slot_list("DaniSelect_Challenge_Select_X"),
            dan_challenge_y: slot_list("DaniSelect_Challenge_Select_Y"),
            dan_challenge_rects: [
                config.rect4("DaniSelect_Challenge_Select_Rect_Option", (0, 0, 0, 0)),
                config.rect4("DaniSelect_Challenge_Select_Rect_Start", (0, 0, 0, 0)),
                config.rect4("DaniSelect_Challenge_Select_Rect_Back", (0, 0, 0, 0)),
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

    /// OpenTaiko's separate DaniSelect and TowerSelect stage layouts.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_special_stage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        mode: SpecialSelectMode,
        now_ms: f64,
        challenge_choice: Option<usize>,
        dan_songs: &[tja_core::DanSong],
    ) {
        match mode {
            SpecialSelectMode::Dan => self.draw_dan_select(
                frame,
                gs,
                songs,
                cursor,
                now_ms,
                challenge_choice,
                dan_songs,
            ),
            SpecialSelectMode::Tower => self.draw_tower_select(frame, gs, songs, cursor, now_ms),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dan_select(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        challenge_choice: Option<usize>,
        dan_songs: &[tja_core::DanSong],
    ) {
        let script_error = if let Some(script) = self.dan_script.as_mut() {
            let elapsed = self.dan_script_last_ms.replace(now_ms).map_or(0.0, |last| {
                ((now_ms - last).clamp(0.0, 100.0) / 1000.0) as f32
            });
            script
                .update_into(elapsed, &mut self.dan_script_commands)
                .and_then(|_| {
                    script.draw_commands(
                        frame,
                        &self.dan_script_commands,
                        gs,
                        &mut self.dan_script_cache,
                    )
                })
                .and_then(|_| {
                    script.draw_into(&mut self.dan_script_commands)?;
                    script.draw_commands(
                        frame,
                        &self.dan_script_commands,
                        gs,
                        &mut self.dan_script_cache,
                    )
                })
                .err()
        } else {
            None
        };
        if let Some(error) = script_error {
            eprintln!("tja-skin dan select Lua draw: {error}");
            self.dan_script = None;
        }
        if self.dan_script.is_none() {
            if let Some(background) = &self.dan_background {
                background.blit(
                    frame,
                    0,
                    0,
                    background.width,
                    background.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                );
            } else {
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
            }
        }
        if songs.is_empty() {
            return;
        }

        if let Some(center_bar) = &self.dan_center_bar {
            center_bar.blit(
                frame,
                0,
                0,
                center_bar.width,
                center_bar.height,
                0.0,
                0.0,
                center_bar.width as f32 * gs,
                center_bar.height as f32 * gs,
            );
        }
        let song = &songs[cursor.min(songs.len() - 1)];
        let grade = song.level.clamp(0, 5) as usize;
        if let Some(sides) = &self.dan_sides {
            let cell_width = (sides.width / 6).max(1);
            for side in 0..2 {
                if let (Some(&x), Some(&y)) =
                    (self.dan_sides_x.get(side), self.dan_sides_y.get(side))
                {
                    sides.blit(
                        frame,
                        grade * cell_width,
                        0,
                        cell_width,
                        sides.height,
                        x * gs,
                        y * gs,
                        cell_width as f32 * gs,
                        sides.height as f32 * gs,
                    );
                }
            }
        }
        if let Some(plates) = &self.dan_plates {
            let cell_width = (plates.width / 6).max(1);
            let (x, y) = self.dan_detail_plate_position;
            plates.blit(
                frame,
                grade * cell_width,
                0,
                cell_width,
                plates.height,
                (x - cell_width as f32 * 0.5) * gs,
                (y - plates.height as f32 * 0.5) * gs,
                cell_width as f32 * gs,
                plates.height as f32 * gs,
            );
        }
        if let Some(font) = self.title_font.as_mut() {
            let plate_pos = self.dan_detail_plate_position;
            numbers::draw_outlined_text(
                font,
                frame,
                &song.title,
                (plate_pos.0 + self.dan_selected_title_offset.0) * gs,
                (plate_pos.1 + self.dan_selected_title_offset.1) * gs,
                self.dan_plate_title_size * gs,
                0xFFFFFFFF,
                0xFF302010,
                1.5 * gs,
            );
        }
        self.draw_dan_song_details(frame, gs, dan_songs, now_ms);
        let center = self.dan_plate_position;
        if let Some(plate) = &self.dan_plate {
            let cell_width = (plate.width / 7).max(1);
            for offset in -13i32..=13 {
                let index = cursor as i32 + offset;
                if !(0..songs.len() as i32).contains(&index) {
                    continue;
                }
                let bar = &songs[index as usize];
                let x = center.0
                    + self.dan_plate_move.0 * offset as f32
                    + if offset == 0 {
                        self.dan_center_move.0
                    } else {
                        0.0
                    };
                let y = center.1
                    + self.dan_plate_move.1 * offset as f32
                    + if offset == 0 {
                        self.dan_center_move.1
                    } else {
                        0.0
                    };
                let cell = bar.level.clamp(0, 6) as usize;
                plate.blit(
                    frame,
                    cell * cell_width,
                    0,
                    cell_width,
                    plate.height,
                    x * gs,
                    y * gs,
                    cell_width as f32 * gs,
                    plate.height as f32 * gs,
                );
                if let Some(font) = self.title_font.as_mut() {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &bar.title,
                        (x + self.dan_plate_title_offset.0) * gs,
                        (y + self.dan_plate_title_offset.1) * gs,
                        self.dan_title_size * gs,
                        0xFFFFFFFF,
                        0xFF302010,
                        1.0 * gs,
                    );
                }
            }
        }
        if let Some(choice) = challenge_choice {
            if let Some(base) = &self.dan_challenge[0] {
                base.blit(
                    frame,
                    0,
                    0,
                    base.width,
                    base.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                );
            }
            let selected = choice.min(2);
            if let (Some(texture), Some(&x), Some(&y)) = (
                &self.dan_challenge[2],
                self.dan_challenge_x.get(2 - selected),
                self.dan_challenge_y.get(2 - selected),
            ) {
                let (sx, sy, sw, sh) = self.dan_challenge_rects[2 - selected];
                texture.blit(
                    frame,
                    sx as usize,
                    sy as usize,
                    sw as usize,
                    sh as usize,
                    x * gs,
                    y * gs,
                    sw as f32 * gs,
                    sh as f32 * gs,
                );
            }
            if let Some(overlay) = &self.dan_challenge[1] {
                overlay.blit(
                    frame,
                    0,
                    0,
                    overlay.width,
                    overlay.height,
                    0.0,
                    0.0,
                    frame.width as f32,
                    frame.height as f32,
                );
            }
        }
    }

    fn draw_dan_song_details(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        dan_songs: &[tja_core::DanSong],
        now_ms: f64,
    ) {
        if dan_songs.is_empty() {
            return;
        }
        let phase = {
            let epoch = *self.dan_exam_anim_epoch_ms.get_or_insert(now_ms);
            (now_ms - epoch).max(0.0).rem_euclid(4000.0)
        };
        let exam_count = dan_songs
            .iter()
            .flat_map(|song| song.exams.iter())
            .map(|exam| exam.slot)
            .filter(|slot| (1..=7).contains(slot))
            .max()
            .unwrap_or(0);
        if let Some(exam) = dan_songs
            .first()
            .and_then(|song| song.exams.iter().find(|exam| exam.slot == 1))
        {
            if let Some(block) = self.dan_exam_blocks[2].as_ref() {
                block.blit(
                    frame,
                    0,
                    0,
                    block.width,
                    block.height,
                    self.dan_gauge_block_position.0 * gs,
                    self.dan_gauge_block_position.1 * gs,
                    block.width as f32 * gs,
                    block.height as f32 * gs,
                );
            }
            if self.dan_soul_number.is_none() {
                if let Some(font) = self.title_font.as_mut() {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        dan_exam_label(exam.kind),
                        self.dan_gauge_title_position.0 * gs,
                        self.dan_gauge_title_position.1 * gs,
                        self.dan_exam_size * gs,
                        0xFFFFFFFF,
                        0xFF302010,
                        1.0 * gs,
                    );
                }
            }
            if let Some(sheet) = self.dan_soul_number.as_ref() {
                draw_dan_sheet_value(
                    sheet,
                    frame,
                    exam.red_value,
                    self.dan_gauge_value_position,
                    self.dan_soul_number_interval,
                    self.dan_soul_number_text_width,
                    None,
                    true,
                    0xFFFF_FFFF,
                    gs,
                );
            } else if let Some(font) = self.title_font.as_mut() {
                numbers::draw_outlined_text(
                    font,
                    frame,
                    &format!("{} {}", dan_exam_label(exam.kind), exam.red_value),
                    self.dan_gauge_value_position.0 * gs,
                    self.dan_gauge_value_position.1 * gs,
                    self.dan_exam_size * gs,
                    0xFFFFFFFF,
                    0xFF302010,
                    1.0 * gs,
                );
            }
        }
        for (slot, song) in dan_songs.iter().enumerate() {
            let positions = slot % 3;
            let opacity = dan_song_opacity(slot, dan_songs.len(), phase);
            if opacity == 0 {
                continue;
            }
            let tint = (opacity << 24) | 0x00FF_FFFF;
            let icon_number = slot + 1;
            if let (Some(icon), Some(&x), Some(&y)) = (
                &self.dan_icon,
                self.dan_icon_x.get(positions),
                self.dan_icon_y.get(positions),
            ) {
                let color = self
                    .dan_icon_colors
                    .get(icon_number.saturating_sub(1))
                    .copied()
                    .unwrap_or(0xFFFF_FFFF);
                icon.blit_tinted(
                    frame,
                    0,
                    0,
                    icon.width,
                    icon.height,
                    (x - icon.width as f32 * 0.5) * gs,
                    (y - icon.height as f32 * 0.5) * gs,
                    icon.width as f32 * gs,
                    icon.height as f32 * gs,
                    (color & 0x00FF_FFFF) | (opacity << 24),
                );
                if let Some(font) = self.title_font.as_mut() {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &icon_number.to_string(),
                        (x + self.dan_icon_title_offset.0) * gs,
                        (y + self.dan_icon_title_offset.1) * gs,
                        self.dan_icon_title_size * gs,
                        tint,
                        (opacity << 24) | 0x0020_2020,
                        1.0 * gs,
                    );
                }
            }
            let title_x = self.dan_title_x.get(positions).copied();
            let title_y = self.dan_title_y.get(positions).copied();
            let visible_title = if song.title_show { "???" } else { &song.title };
            if let (Some(font), Some(x), Some(y)) = (self.title_font.as_mut(), title_x, title_y) {
                numbers::draw_outlined_text(
                    font,
                    frame,
                    visible_title,
                    x * gs,
                    y * gs,
                    self.dan_title_size * gs,
                    tint,
                    (opacity << 24) | 0x0020_2020,
                    1.5 * gs,
                );
            }
            if let (Some(symbol), Some(&x), Some(&y)) = (
                &self.dan_difficulty_symbol,
                self.dan_difficulty_x.get(positions),
                self.dan_difficulty_y.get(positions),
            ) {
                let cell_width = (symbol.width / 5).max(1);
                let difficulty = song.difficulty.clamp(0, 4) as usize;
                symbol.blit_tinted(
                    frame,
                    difficulty * cell_width,
                    0,
                    cell_width,
                    symbol.height,
                    (x - cell_width as f32 * 0.5) * gs,
                    (y - symbol.height as f32 * 0.5) * gs,
                    cell_width as f32 * gs,
                    symbol.height as f32 * gs,
                    tint,
                );
            }
            if let (Some(level), Some(&x), Some(&y)) = (
                &self.dan_level_number,
                self.dan_level_x.get(positions),
                self.dan_level_y.get(positions),
            ) {
                numbers::draw_number_tinted(
                    level,
                    frame,
                    song.level,
                    (x * gs, y * gs),
                    self.dan_level_interval.0 * gs,
                    gs,
                    tint,
                );
            }
        }

        let multiple_exam_pages = exam_count > 4;
        for slot in 2..=exam_count {
            let row = (slot as usize - 2) % 3;
            let opacity = dan_exam_opacity(slot, multiple_exam_pages, phase);
            if opacity == 0 {
                continue;
            }
            let tint = (opacity << 24) | 0x00FF_FFFF;
            let condition = dan_songs
                .iter()
                .flat_map(|song| song.exams.iter())
                .find(|condition| condition.slot == slot);
            let Some(condition) = condition else { continue };
            if let (Some(font), Some(&x), Some(&y)) = (
                self.title_font.as_mut(),
                self.dan_exam_title_x.get(row),
                self.dan_exam_title_y.get(row),
            ) {
                numbers::draw_outlined_text(
                    font,
                    frame,
                    dan_exam_label(condition.kind),
                    x * gs,
                    y * gs,
                    self.dan_exam_size * gs,
                    tint,
                    (opacity << 24) | 0x0030_2010,
                    1.0 * gs,
                );
            }
            let individual = dan_songs
                .last()
                .is_some_and(|song| song.exams.iter().any(|exam| exam.slot == slot));
            let song_count = dan_songs.len();
            let block_index = if individual {
                match song_count {
                    0..=1 => 0,
                    2..=3 => 1,
                    _ => 3,
                }
            } else {
                0
            };
            if let (Some(block), Some(&x), Some(&y)) = (
                self.dan_exam_blocks
                    .get(block_index)
                    .and_then(Option::as_ref),
                self.dan_exam_block_x.get(row),
                self.dan_exam_block_y.get(row),
            ) {
                block.blit_tinted(
                    frame,
                    0,
                    0,
                    block.width,
                    block.height,
                    x * gs,
                    y * gs,
                    block.width as f32 * gs,
                    block.height as f32 * gs,
                    tint,
                );
            }
            let extended = individual && song_count > 3;
            let (value_x, value_y) = if extended {
                (&self.dan_exam_x_ex, &self.dan_exam_y_ex)
            } else {
                (&self.dan_exam_x, &self.dan_exam_y)
            };
            let (Some(&x), Some(&y)) = (value_x.get(row), value_y.get(row)) else {
                continue;
            };
            let interval = if extended {
                (
                    self.dan_exam_interval.0 / 2.0,
                    self.dan_exam_interval.1 / 2.0,
                )
            } else {
                self.dan_exam_interval
            };
            let mut draw_value = |segment: usize, value: &tja_core::DanExam| {
                if let Some(sheet) = self.dan_exam_number.as_ref() {
                    draw_dan_sheet_value(
                        sheet,
                        frame,
                        value.red_value,
                        (
                            x + interval.0 * segment as f32,
                            y + interval.1 * segment as f32,
                        ),
                        self.dan_exam_number_interval,
                        self.dan_exam_number_text_width,
                        Some(value.less),
                        false,
                        tint,
                        gs,
                    );
                }
            };
            if individual {
                for (segment, song) in dan_songs.iter().take(6).enumerate() {
                    if let Some(value) = song.exams.iter().find(|exam| exam.slot == slot) {
                        draw_value(segment, value);
                    }
                }
            } else if let Some(value) = dan_songs[0].exams.iter().find(|exam| exam.slot == slot) {
                draw_value(0, value);
            }
        }
    }

    fn draw_tower_select(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
    ) {
        let script_error = if let Some(script) = self.tower_script.as_mut() {
            let elapsed = self
                .tower_script_last_ms
                .replace(now_ms)
                .map_or(0.0, |last| {
                    ((now_ms - last).clamp(0.0, 100.0) / 1000.0) as f32
                });
            let result = script
                .update_into(elapsed, &mut self.tower_script_commands)
                .and_then(|_| {
                    script.draw_commands(
                        frame,
                        &self.tower_script_commands,
                        gs,
                        &mut self.tower_script_cache,
                    )
                })
                .and_then(|_| script.draw_into(&mut self.tower_script_commands))
                .and_then(|_| {
                    script.draw_commands(
                        frame,
                        &self.tower_script_commands,
                        gs,
                        &mut self.tower_script_cache,
                    )
                });
            result.err()
        } else {
            None
        };
        if let Some(error) = script_error {
            eprintln!("tja-skin tower select Lua draw: {error}");
            self.tower_script = None;
        }
        if self.tower_script.is_none() {
            let background = self.tower_background.as_ref().unwrap_or(&self.background);
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }
        let Some(tower) = &self.tower_art else {
            return;
        };
        let count = self
            .tower_bar_count
            .min(self.tower_bar_x.len())
            .min(self.tower_bar_y.len());
        for slot in 0..count {
            let index = cursor as isize + slot as isize - (count as isize / 2);
            let Some(song) = usize::try_from(index)
                .ok()
                .and_then(|index| songs.get(index))
            else {
                continue;
            };
            let x = self.tower_bar_x[slot];
            let y = self.tower_bar_y[slot];
            tower.blit(
                frame,
                0,
                0,
                tower.width,
                tower.height,
                (x - tower.width as f32 * 0.5) * gs,
                (y - tower.height as f32 * 0.5) * gs,
                tower.width as f32 * gs,
                tower.height as f32 * gs,
            );
            if let Some(font) = self.title_font.as_mut() {
                let title_size = fit_font_size(
                    font,
                    &song.title,
                    self.tower_title_size * gs,
                    self.tower_title_max_width * gs,
                );
                numbers::draw_outlined_text(
                    font,
                    frame,
                    &song.title,
                    (x + self.tower_title_offset.0) * gs,
                    (y + self.tower_title_offset.1) * gs - font.line_height(title_size) / 2.0,
                    title_size,
                    0xFF101010,
                    0xFFFFFFFF,
                    1.0 * gs,
                );
                if !song.subtitle.is_empty() {
                    let subtitle_size = fit_font_size(
                        font,
                        &song.subtitle,
                        self.tower_subtitle_size * gs,
                        self.tower_subtitle_max_width * gs,
                    );
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &song.subtitle,
                        (x + self.tower_subtitle_offset.0) * gs,
                        (y + self.tower_subtitle_offset.1) * gs
                            - font.line_height(subtitle_size) / 2.0,
                        subtitle_size,
                        0xFF101010,
                        0xFFFFFFFF,
                        1.0 * gs,
                    );
                }
            }
        }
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

    /// v0.5's fixed board counts Oni/Ura together. Current skins change
    /// score pads with the difficulty cursor (Normal while selecting songs).
    pub fn hud_table_index(&self, selected_course: Option<usize>) -> usize {
        score_pad_index(self.legacy_crown_sheet, selected_course)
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

    pub fn box_opening_interval(&self) -> f64 {
        self.box_opening_interval
    }

    pub fn song_text_colors(&self, genre: &str) -> (u32, u32) {
        if let Some(colors) = self.text_override { return colors; }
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
        self.draw_animated_with_preimage(frame, gs, songs, cursor, now_ms, animation, None);
    }

    fn background_elapsed_ms(&mut self, now_ms: f64, difficulty_active: bool) -> f64 {
        let select_epoch_ms = *self.select_epoch_ms.get_or_insert(now_ms);
        if difficulty_active {
            let pause_started_ms = *self.background_pause_started_ms.get_or_insert(now_ms);
            (pause_started_ms - select_epoch_ms - self.background_paused_total_ms).max(0.0)
        } else {
            if let Some(pause_started_ms) = self.background_pause_started_ms.take() {
                self.background_paused_total_ms += (now_ms - pause_started_ms).max(0.0);
            }
            (now_ms - select_epoch_ms - self.background_paused_total_ms).max(0.0)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_animated_with_preimage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
        animation: SelectAnimation,
        selected_preimage: Option<&std::path::Path>,
    ) {
        let background_elapsed_ms =
            self.background_elapsed_ms(now_ms, animation.difficulty_counter.is_some());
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
        let opaque_genre_background = songs
            .get(cursor)
            .and_then(|song| {
                self.genre_backgrounds
                    .get(song.background_type.min(GENRE_BACKGROUND_COUNT - 1))
                    .and_then(Option::as_ref)
            })
            .is_some_and(|texture| {
                opaque_tiled_background_covers_frame(
                    texture,
                    self.resolution,
                    gs,
                    frame.width,
                    frame.height,
                )
            });
        if !opaque_genre_background || self.list_rect.is_some() {
            frame.fill(0xFF10_1010);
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
        }

        if let Some(rect) = self.list_rect {
            frame.with_opacity(content_opacity, |frame| {
                if let Some(background) = &self.list_background {
                    background.blit(frame, 0, 0, background.width, background.height,
                        0.0, 0.0, frame.width as f32, frame.height as f32);
                }
                if songs.get(cursor).is_some_and(|song| song.kind == SongBarKind::Song) {
                    if let Some(panel) = &self.song_panel {
                        panel.blit(frame, 0, 0, panel.width, panel.height,
                            0.0, 0.0, frame.width as f32, frame.height as f32);
                    }
                }
                self.draw_list(frame, gs, songs, cursor, rect);
            });
            if !animation.omit_foreground {
                self.draw_foreground(frame, gs, now_ms, animation.menu_character,
                    animation.selected_course.unwrap_or(1), None, animation.difficulty_counter.is_some());
            }
            return;
        }

        if let Some(song) = songs.get(cursor) {
            self.draw_genre_backdrop(
                frame,
                gs,
                song.background_type,
                song.background_color,
                now_ms,
                background_elapsed_ms,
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

        if content_opacity > 0.0 {
            frame.with_opacity(content_opacity, |frame| {
                for slot in 0..self.slot_x.len() {
                    let sx = self.slot_x[slot];
                    let sy = match self.slot_y.get(slot) {
                        Some(y) => *y,
                        None => continue,
                    };
                    let (sx, sy) = match scrolling {
                        Some(transition) => {
                            match animated_slot_position(
                                slot,
                                transition,
                                &self.slot_x,
                                &self.slot_y,
                            ) {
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
                    let index = cursor as i64 + offset;
                    if !self.list_wrap && !(0..song_count).contains(&index) { continue; }
                    let song_index = index.rem_euclid(song_count) as usize;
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
                            0.0,
                        );
                    }
                    // OpenTaiko draws side titles in the carousel pass; the settled
                    // center title/subtitle are drawn after its difficulty cards.
                    if scrolling.is_some() || slot != center_slot {
                        self.draw_bar_title(frame, gs, song, bar_left, bar_top, 1.0);
                    }
                }
            });
        }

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

        if content_opacity > 0.0 {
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
                                center_crown_scale(if self.legacy_crown_sheet {
                                    (center_progress * 62.0).floor()
                                } else {
                                    center_progress
                                }),
                                if self.legacy_crown_sheet {
                                    center_move.1 / 1.1 - center_move.1 / 1.15
                                } else {
                                    0.0
                                },
                            );
                        }
                    }
                }

                if scrolling.is_none() {
                    if let Some(song) = songs.get(cursor) {
                        if song.kind == SongBarKind::Box {
                            self.menu_assets.folder(frame,&song.box_character,gs,center_progress,center_open.map(|open|i32::from(open.counter)));
                        }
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
        }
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
        if let Some(footer) = &self.footer {
            footer.blit(
                frame,
                0,
                0,
                footer.width,
                footer.height,
                0.0,
                0.0,
                frame.width as f32,
                frame.height as f32,
            );
        }
        self.draw_countdown_timer(frame, gs, now_ms);
        if let Some(song) = songs
            .get(cursor)
            .filter(|song| song.kind == SongBarKind::Song)
        {
            if !self.info_foreground && (animation.difficulty_counter.is_none() || self.difficulty_info_show) {
                self.draw_song_info(frame, gs, song);
            }
            self.draw_song_number(frame, gs, songs, cursor);
        }
        self.draw_information(frame, gs, now_ms);
        self.draw_preimage(
            frame,
            gs,
            selected_preimage,
            now_ms,
            content_opacity,
            scrolling.is_some(),
        );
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
        if !animation.omit_foreground {
            self.draw_foreground(
                frame,
                gs,
                now_ms,
                animation.menu_character,
                animation.selected_course.unwrap_or(1),
                selected_score,
                animation.difficulty_counter.is_some(),
            );
        }
        self.draw_credit(frame, now_ms);
        self.menu_assets.draw_mods(frame,gs);
        if self.info_foreground && (animation.difficulty_counter.is_none() || self.difficulty_info_show) {
            if let Some(song)=songs.get(cursor).filter(|song|song.kind==SongBarKind::Song) {
                self.draw_song_info(frame,gs,song);
            }
        }
    }

    pub fn draw_difficulty_search(&self,frame:&mut Frame,gs:f32,state:[i32;3]){self.menu_assets.search_difficulty(frame,gs,state);}

    pub fn configure_play_options(&mut self,options:&crate::play_options::PlayOptions){self.menu_assets.configure_options(options);}

    fn draw_preimage(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        selected_path: Option<&std::path::Path>,
        now_ms: f64,
        content_opacity: f32,
        scrolling: bool,
    ) {
        let selected = selected_path
            .map(PathBuf::from)
            .unwrap_or_else(|| self.preimage_default_path.clone());
        if self.preimage_selected_path.as_ref() != Some(&selected) {
            self.preimage_selected_path = Some(selected.clone());
            self.preimage_current_path = Some(selected);
            self.preimage_selected_at_ms = Some(now_ms);
            self.preimage_texture = None;
            self.preimage_load_attempted = false;
        }

        if scrolling {
            self.preimage_selected_at_ms = Some(now_ms);
            return;
        }

        let selected_at = *self.preimage_selected_at_ms.get_or_insert(now_ms);
        if !self.preimage_load_attempted && now_ms - selected_at >= PREIMAGE_WAIT_MS {
            if let (Some(loader), Some(path)) = (
                self.preimage_loader.as_ref(),
                self.preimage_current_path.as_ref(),
            ) {
                loader.request(path.clone(), path.clone());
            }
            self.preimage_load_attempted = true;
        }
        if let Some(loader) = &self.preimage_loader {
            while let Some((loaded_path, texture)) = loader.try_ready() {
                if self.preimage_current_path.as_ref() != Some(&loaded_path) {
                    continue;
                }
                if let Some(texture) = texture {
                    self.preimage_texture = Some(texture);
                    self.preimage_selected_at_ms = Some(now_ms);
                } else if loaded_path != self.preimage_default_path
                    && self.preimage_default_path.is_file()
                {
                    self.preimage_current_path = Some(self.preimage_default_path.clone());
                    self.preimage_load_attempted = true;
                    self.preimage_selected_at_ms = Some(now_ms);
                    loader.request(
                        self.preimage_default_path.clone(),
                        self.preimage_default_path.clone(),
                    );
                }
            }
        }
        let Some(image) = self.preimage_texture.as_ref() else {
            return;
        };
        let elapsed = (now_ms - self.preimage_selected_at_ms.unwrap_or(now_ms)).max(0.0);
        let progress = (elapsed / PREIMAGE_FADE_MS).clamp(0.0, 1.0) as f32;
        let scale = 0.9 + progress * 0.1;
        let fit = (self.preimage_size.0 / image.width as f32)
            .min(self.preimage_size.1 / image.height as f32);
        let width = image.width as f32 * fit * scale;
        let height = image.height as f32 * fit * scale;
        let x = self.preimage_position.0 - width / 2.0;
        let y = self.preimage_position.1 - height / 2.0;
        image.blit_with_opacity(
            frame,
            0,
            0,
            image.width,
            image.height,
            x * gs,
            y * gs,
            width * gs,
            height * gs,
            progress * content_opacity,
        );
    }

    fn draw_countdown_timer(&self, frame: &mut Frame, gs: f32, now_ms: f64) {
        let Some(timer) = &self.timer else {
            return;
        };
        let elapsed_ms = (now_ms - self.select_epoch_ms.unwrap_or(now_ms)).max(0.0);
        let remaining = 100 - (elapsed_ms / 1000.0).floor().min(100.0) as i32;
        let mut digits = [0u8; 20];
        let count = decimal_digits(remaining as u64, &mut digits);
        let source_height = (timer.height / 2).max(1);
        for (index, digit) in digits[..count].iter().enumerate() {
            let (source_x, source_width) = cell_span(
                *digit as f32 * timer.width as f32 / 10.0,
                timer.width as f32 / 10.0,
                timer.width,
            );
            let offset = (count - 1 - index) as f32 - count as f32 / 2.0;
            let x = self.timer_position.0 - (self.timer_interval.0 * offset).trunc();
            let y = self.timer_position.1 - (self.timer_interval.1 * offset).trunc();
            timer.blit(
                frame,
                source_x,
                0,
                source_width,
                source_height,
                x * gs,
                y * gs,
                source_width as f32 * gs,
                source_height as f32 * gs,
            );
        }
    }

    fn draw_information(&self, frame: &mut Frame, gs: f32, now_ms: f64) {
        if let Some(background) = &self.information_background {
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                340.0 * gs,
                600.0 * gs,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
        }

        let (Some(front), Some(back)) = (&self.information_front, &self.information_back) else {
            return;
        };
        let elapsed_ms = (now_ms - self.select_epoch_ms.unwrap_or(now_ms)).max(0.0);
        let counter = ((elapsed_ms / 3.0).floor() as u64 + 300) % 3001;
        let (front_opacity, back_opacity) = if counter < 255 {
            (counter as f32 / 255.0, 1.0 - counter as f32 / 255.0)
        } else if counter < 1245 {
            (1.0, 0.0)
        } else if counter < 1500 {
            let progress = (counter - 1245) as f32 / 255.0;
            (1.0 - progress, progress)
        } else {
            (0.0, 1.0)
        };
        for (texture, opacity) in [(front, front_opacity), (back, back_opacity)] {
            texture.blit_with_opacity(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                340.0 * gs,
                600.0 * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
                opacity,
            );
        }
    }

    fn draw_credit(&self, frame: &mut Frame, now_ms: f64) {
        let Some(credit) = &self.credit else {
            return;
        };
        let elapsed_ms = (now_ms - self.select_epoch_ms.unwrap_or(now_ms)).max(0.0);
        let opacity = if elapsed_ms <= 510.0 {
            elapsed_ms / 2.0
        } else if elapsed_ms <= 3990.0 {
            255.0
        } else {
            255.0 - (elapsed_ms - 3990.0) / 2.0
        }
        .clamp(0.0, 255.0) as f32
            / 255.0;
        credit.blit_with_opacity(
            frame,
            0,
            0,
            credit.width,
            credit.height,
            0.0,
            0.0,
            credit.width as f32,
            credit.height as f32,
            opacity,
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
        difficulty: bool,
    ) {
        if let (Some(character), Some(nameplate_width)) = (
            &self.menu_character,
            self.nameplate_skin
                .as_ref()
                .and_then(NameplateSkin::base_width),
        ) {
            let epoch = *self.menu_epoch_ms.get_or_insert(now_ms);
            character.draw(
                frame,
                gs,
                self.resolution,
                (
                    self.nameplate_position.0 + nameplate_width / 2.0,
                    self.nameplate_position.1,
                ),
                (now_ms - epoch).max(0.0),
                cue,
            );
        }
        if let Some(puchi) = &self.puchi {
            let width = self.nameplate_skin.as_ref().and_then(NameplateSkin::base_width).unwrap_or(220.0);
            let epoch = *self.menu_epoch_ms.get_or_insert(now_ms);
            puchi.draw_menu(frame, gs, (now_ms - epoch).max(0.0), (self.nameplate_position.0 + width / 2.0, self.nameplate_position.1));
        }
        if !difficulty || self.difficulty_info_show {
            self.selection_hud.draw(frame, gs, course, selected_score);
        }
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

    fn draw_list_text(&mut self, frame: &mut Frame, gs: f32, text: &str,
        x: f32, y: f32, size: f32, width: f32) {
        let colors = self.text_override.unwrap_or((0xFF193544, 0xFFEAF3F6));
        self.draw_genre_text(frame, text, x * gs, y * gs, size * gs,
            width * gs, 2.0 * gs, 0.0, colors);
    }

    /// A bounded list has one row per entry. Folder colours and carousel
    /// expansion never resize it; all row and detail assets are skin supplied.
    fn draw_list(&mut self, frame: &mut Frame, gs: f32, songs: &[SongBar], cursor: usize,
        rect: (u32, u32, u32, u32)) {
        let (x, y, width, height) = (rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32);
        let rows = self.slot_y.len().max(1);
        let pitch = height / rows as f32;
        let first = cursor.saturating_sub(rows / 2).min(songs.len().saturating_sub(rows));
        for (row, song) in songs.iter().skip(first).take(rows).enumerate() {
            let selected = first + row == cursor;
            let top = y + row as f32 * pitch;
            let texture = if selected { self.bar_select.as_ref().or(self.bar_genres.first()) }
                else { self.bar_genres.first() };
            if let Some(texture) = texture {
                let source_height = if selected && self.bar_select.is_some() { texture.height / 2 } else { texture.height };
                texture.blit(frame, 0, 0, texture.width, source_height,
                    x * gs, top * gs, width * gs, self.bar_size.1.min(pitch) * gs);
            }
            if let Some(icons) = &self.list_icons {
                let cell = icons.width / 4;
                let index = match song.kind { SongBarKind::Song => 0, SongBarKind::Box => 1,
                    SongBarKind::BackBox => 2, SongBarKind::Random => 3 };
                icons.blit(frame, index * cell, 0, cell, icons.height,
                    (x + 16.0) * gs, (top + 16.0) * gs, 32.0 * gs, 32.0 * gs);
            }
            self.draw_list_text(frame, gs, &song.title, x + 56.0 + (width - 176.0) / 2.0,
                top + self.bar_size.1.min(pitch) / 2.0, self.song_title_size, width - 176.0);
            if song.kind == SongBarKind::Song {
                self.draw_regular_crowns(frame, gs, song, x + width - 76.0, top + 32.0, 0.65, 0.0);
            }
        }
        let count = if songs.is_empty() { "0 / 0".to_owned() } else { format!("{} / {}", cursor + 1, songs.len()) };
        self.draw_list_text(frame, gs, &count, x + width - 40.0, y - 30.0, 15.0, 100.0);
        if songs.len() > rows {
            let track_height = height - (pitch - self.bar_size.1.min(pitch));
            let thumb_height = track_height * rows as f32 / songs.len() as f32;
            let thumb_y = y + (track_height - thumb_height) * first as f32 / (songs.len() - rows) as f32;
            let color = self.text_override.map_or(0xFF193544, |colors| colors.0);
            frame.fill_rect((x + width + 8.0) * gs, thumb_y * gs, 3.0 * gs, thumb_height * gs, color);
        }
        let (dx, dy, dw, _) = self.list_detail_rect;
        let (dx, dy, dw) = (dx as f32, dy as f32, dw as f32);
        let Some(song) = songs.get(cursor) else {
            self.draw_list_text(frame, gs, "曲がありません", dx + dw / 2.0, dy + 90.0, 26.0, dw - 48.0);
            return;
        };
        let title_width = dw - 48.0;
        let split = self.title_font.as_ref().and_then(|font| {
            if font.measure_text(&song.title, 26.0 * gs) <= title_width * gs { return None; }
            let mut width = 0.0;
            let mut buffer = [0; 4];
            song.title.char_indices().find_map(|(index, ch)| {
                width += font.measure_text(ch.encode_utf8(&mut buffer), 26.0 * gs);
                (width > title_width * gs && index > 0).then_some(index)
            })
        });
        if let Some(split) = split {
            self.draw_list_text(frame, gs, &song.title[..split], dx + dw / 2.0, dy + 71.0, 26.0, title_width);
            self.draw_list_text(frame, gs, &song.title[split..], dx + dw / 2.0, dy + 105.0, 26.0, title_width);
        } else {
            self.draw_list_text(frame, gs, &song.title, dx + dw / 2.0, dy + 85.0, 26.0, title_width);
        }
        if song.kind == SongBarKind::Song {
            self.draw_list_text(frame, gs, &song.subtitle, dx + dw / 2.0, dy + 145.0, 15.0, title_width);
            if self.show_bpm && song.bpms[0] > 0 {
                let bpm = if song.bpms[1] == song.bpms[2] { format!("BPM {}", song.bpms[0]) }
                    else { format!("BPM {}  ({}–{})", song.bpms[0], song.bpms[1], song.bpms[2]) };
                self.draw_list_text(frame, gs, &bpm, dx + dw / 2.0, dy + 170.0, 16.0, title_width);
            }
            self.draw_difficulty_cards(frame, gs, song, 1.0, None);
            if let Some((_, score)) = self.selected_high_score.filter(|(_, score)| *score > 0) {
                self.draw_list_text(frame, gs, &format!("ベストスコア  {score}"), dx + dw / 2.0, dy + 202.0, 14.0, title_width);
            }
        }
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
        let (offset, size) = match song.kind {
            SongBarKind::Random => (self.random_title_offset, self.song_title_size),
            SongBarKind::BackBox => (self.back_title_offset, self.song_title_size),
            SongBarKind::Box => (self.box_title_offset, self.box_title_size),
            SongBarKind::Song => (self.title_offset, self.song_title_size),
        };
        let fade = opacity.clamp(0.0, 1.0);
        let alpha = ((fade * 255.0).round() as u32) << 24;
        let (foreground, outline) = self.text_override.unwrap_or(song.text_colors);
        self.draw_genre_text(
            frame,
            &song.title,
            left + offset.0 * gs,
            top + offset.1 * gs,
            size * gs,
            self.title_max_width * gs,
            3.0 * gs,
            open_taiko_outline_radius(size) * gs,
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
        let (foreground, outline) = self.text_override.unwrap_or(song.text_colors);
        self.draw_genre_text(
            frame,
            &song.subtitle,
            left + self.subtitle_offset.0 * gs,
            top + self.subtitle_offset.1 * gs,
            self.subtitle_font_size * gs,
            self.subtitle_max_width * gs,
            2.0 * gs,
            open_taiko_outline_radius(self.subtitle_font_size) * gs,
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
        let outline_radius=outline_radius*self.text_outline_scale;
        if text.is_empty() {
            return;
        }
        if let Some(font) = self.title_font.as_mut() {
            let top_y = center_y - font.line_height(size) / 2.0;
            font.draw_outlined_text_fitted(
                frame,
                text,
                center_x,
                top_y,
                size,
                max_width,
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
        background_elapsed_ms: f64,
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
            draw_tiled(
                &self.genre_backgrounds,
                frame,
                gs,
                index,
                self.resolution,
                background_elapsed_ms,
                1.0,
                tint,
            );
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
                    self.resolution,
                    background_elapsed_ms,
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
            let switching_ura = self.list_rect.is_none() && course == 4 && song.levels[3] >= 0;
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
            let displaying = if self.list_rect.is_some() { course } else { course.min(3) };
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
            if song.metadata.branches[course] { self.menu_assets.branch(frame,(x,y),gs,false,alpha as f32/255.); }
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
            if let Some(colored)=self.menu_assets.texture("Level_Number_Colored") {
                numbers::draw_number_tinted(colored,frame,*level,(level_x,level_y),self.level_number_interval.0,gs,
                    (alpha<<24)|(self.menu_assets.color(course)&0x00ffffff));
            }
            let count=if *level>0 {level.ilog10()+1}else{1} as f32;
            self.menu_assets.level_icon(frame,"Level_Number_Icon",song.metadata.level_icons[course],
                level_x+self.level_number_interval.0*(count/2.)+level_number.width as f32/10.,level_y,gs);
        }
    }

    fn draw_song_info(&mut self, frame: &mut Frame, gs: f32, song: &SongBar) {
        self.menu_assets.info(frame,gs,&song.metadata);
        if self.show_bpm {
            if let Some(number) = &self.bpm_number {
                for (index, bpm) in song.bpms.iter().copied().enumerate() {
                    numbers::draw_number_from_right(
                        number,
                        frame,
                        bpm,
                        (
                            self.bpm_x.get(index).copied().unwrap_or(1860.0),
                            self.bpm_y.get(index).copied().unwrap_or(30.0),
                        ),
                        self.bpm_interval,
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

    fn draw_song_number(&self, frame: &mut Frame, gs: f32, songs: &[SongBar], cursor: usize) {
        let Some(number) = &self.song_number else {
            return;
        };
        let (Some(&current_x), Some(&total_x), Some(&current_y), Some(&total_y)) = (
            self.song_number_x.first(),
            self.song_number_x.get(1),
            self.song_number_y.first(),
            self.song_number_y.get(1),
        ) else {
            return;
        };
        let current = songs
            .iter()
            .take(cursor.saturating_add(1))
            .filter(|song| song.kind == SongBarKind::Song)
            .count();
        let total = songs
            .iter()
            .filter(|song| song.kind == SongBarKind::Song)
            .count();
        numbers::draw_number(
            number,
            frame,
            current.min(i32::MAX as usize) as i32,
            current_x,
            current_y,
            self.song_number_interval,
            gs,
        );
        numbers::draw_number(
            number,
            frame,
            total.min(i32::MAX as usize) as i32,
            total_x,
            total_y,
            self.song_number_interval,
            gs,
        );
    }
}

fn thirds_slice(size: usize, index: usize) -> (usize, usize) {
    if size < 3 {
        return if size == 0 {
            (0, 0)
        } else {
            (index.min(size - 1), 1)
        };
    }
    let start = index * size / 3;
    let end = (index + 1) * size / 3;
    (start, end - start)
}

fn dan_exam_label(kind: tja_core::DanExamType) -> &'static str {
    match kind {
        tja_core::DanExamType::Gauge => "魂ゲージ",
        tja_core::DanExamType::Score => "スコア",
        tja_core::DanExamType::Accuracy => "良率",
        tja_core::DanExamType::PercentPerfect => "良率",
        tja_core::DanExamType::Roll => "連打数",
        tja_core::DanExamType::Hit => "良可数",
        tja_core::DanExamType::Combo => "最大コンボ",
        tja_core::DanExamType::JudgePerfect => "良",
        tja_core::DanExamType::JudgeGood => "可",
        tja_core::DanExamType::JudgeBad => "不可",
        tja_core::DanExamType::JudgeAlib => "アドリブ",
        tja_core::DanExamType::JudgeMine => "地雷",
    }
}

fn dan_song_opacity(index: usize, song_count: usize, phase_ms: f64) -> u32 {
    if song_count <= 3 {
        return 255;
    }
    let sections = song_count.div_ceil(3).max(1);
    let split = 4000.0 / sections as f64;
    let section = index / 3;
    let elapsed = phase_ms - split * section as f64;
    if elapsed < 0.0 || elapsed > split {
        return 0;
    }
    let sine = (phase_ms * std::f64::consts::PI / split).sin().abs();
    if sine <= f64::EPSILON {
        0
    } else {
        (sine.powf(0.2) * 255.0).round() as u32
    }
}

fn dan_exam_opacity(slot: i32, multiple_pages: bool, phase_ms: f64) -> u32 {
    if !multiple_pages {
        return 255;
    }
    let tick = phase_ms.floor() as i32;
    let half = (slot - 2) / 3;
    let opacity = if half == 0 {
        if tick > 3745 {
            tick - 3745
        } else if tick > 1745 {
            2000 - tick
        } else {
            255
        }
    } else if tick > 3745 {
        4000 - tick
    } else if tick > 1745 {
        tick - 1745
    } else {
        0
    };
    opacity.clamp(0, 255) as u32
}

#[allow(clippy::too_many_arguments)]
fn draw_dan_sheet_value(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    position: (f32, f32),
    interval: (f32, f32),
    text_width: f32,
    range_less: Option<bool>,
    soul_sheet: bool,
    tint: u32,
    gs: f32,
) {
    let (cell_w, cell_h) = (texture.width / 10, texture.height / 2);
    if cell_w == 0 || cell_h == 0 {
        return;
    }
    let label_width = (text_width.max(0.0) as usize).min(texture.width);
    let label_x = if let Some(less) = range_less {
        let x = usize::from(less) * label_width;
        if x + label_width <= texture.width {
            x
        } else {
            return;
        }
    } else {
        0
    };
    if label_width > 0 {
        let label_y = if soul_sheet {
            position.1 + interval.1 - cell_h as f32 * 0.5
        } else {
            position.1 + interval.1 + cell_h as f32 * 0.5
        };
        texture.blit_tinted(
            frame,
            label_x,
            cell_h,
            label_width,
            cell_h,
            (position.0 + interval.0 + cell_w as f32 * 0.5) * gs,
            label_y * gs,
            label_width as f32 * gs,
            cell_h as f32 * gs,
            tint,
        );
    }
    let digits = value.max(0).to_string();
    for (offset, digit) in digits.bytes().rev().enumerate() {
        let Some(digit) = digit.checked_sub(b'0').map(usize::from) else {
            continue;
        };
        let x = if soul_sheet {
            position.0 - interval.0 * offset as f32 + cell_w as f32 * 0.5
        } else {
            position.0 - interval.0 * offset as f32 - cell_w as f32 * 0.5
        };
        let y = if soul_sheet {
            position.1 - interval.1 * offset as f32 - cell_h as f32 * 0.5
        } else {
            position.1 - interval.1 * offset as f32 + cell_h as f32 * 0.5
        };
        texture.blit_tinted(
            frame,
            digit * cell_w,
            0,
            cell_w,
            cell_h,
            x * gs,
            y * gs,
            cell_w as f32 * gs,
            cell_h as f32 * gs,
            tint,
        );
    }
}

pub(crate) fn fit_font_size(font: &GlyphFont, text: &str, base_size: f32, max_width: f32) -> f32 {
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
        // Keep the logical thirds fractional so their total spans the full
        // source texture even when its dimensions are not divisible by three.
        let tile_w_f = (texture.width as f32 / 3.0).max(1.0);
        let tile_h_f = (texture.height as f32 / 3.0).max(1.0);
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
                let (sx, sw) = thirds_slice(texture.width, col);
                let (sy, sh) = thirds_slice(texture.height, row);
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
                        let (sx, sw) = thirds_slice(overlay.width, col);
                        let (sy, sh) = thirds_slice(overlay.height, row);
                        overlay.blit(
                            frame,
                            sx,
                            sy,
                            sw,
                            sh,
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
        rank_y_adjust: f32,
    ) {
        if song.kind==SongBarKind::Song {
            let course=song.course_index.clamp(0,4) as usize;
            self.menu_assets.big_level(frame,song.level,course,song.metadata.level_icons[course],
                (x-self.regular_crowns_offset.0,y-self.regular_crowns_offset.1),gs);
        }
        if song.favorite {
            self.menu_assets.favorite(frame,(x-self.regular_crowns_offset.0,y-self.regular_crowns_offset.1),gs,scale);
        }
        let (Some(crown), Some(rank)) = (&self.song_select_crown, &self.song_select_score_rank)
        else {
            return;
        };
        // The crown mark rides `ScoreRank_Offset[0]`, the rank mark
        // `ScoreRank_Offset[1]` (L2874, L2881), both centre-based.
        if let Some(best) = regular_mark_course(&song.clears, self.legacy_crown_sheet, true) {
            let (cell, columns) = if self.legacy_crown_sheet {
                // Legacy sheet: Easy..Ura, three successful-clear states each.
                // Assisted/failed is no crown; current tables add one to clear.
                (
                    best * 3 + (song.clears[best] - 2).clamp(0, 2) as usize,
                    15.0,
                )
            } else {
                (crown_cell(song.clears[best]), 4.0)
            };
            let cell_width = crown.width as f32 / columns;
            let (sx, sw) = cell_span(cell as f32 * cell_width, cell_width, crown.width);
            let dw = cell_width * scale * gs;
            let dh = crown.height as f32 * scale * gs;
            if !self.legacy_crown_sheet || song.clears[best] >= 2 {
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
        }
        if let Some(best) = regular_mark_course(&song.ranks, self.legacy_crown_sheet, false) {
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
                (y + self.rank_mark_offset.1 + rank_y_adjust) * gs - dh / 2.0,
                dw,
                dh,
            );
        }
        // Difficulty symbols were added by the current format. Drawing them
        // over the old 15-column crown sheet duplicates its course markings.
        if let Some(symbol) = self
            .dan_difficulty_symbol
            .as_ref()
            .filter(|_| !self.legacy_crown_sheet)
        {
            let cell_width = symbol.width / 5;
            if cell_width > 0 {
                for (index, course) in [
                    best_table_course(&song.clears),
                    best_table_course(&song.ranks),
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(course) = course {
                        let (offset_x, offset_y) = self.crown_difficulty_offsets[index];
                        symbol.blit(
                            frame,
                            course * cell_width,
                            0,
                            cell_width,
                            symbol.height,
                            (x + offset_x) * gs - cell_width as f32 * gs * 0.25,
                            (y + offset_y) * gs - symbol.height as f32 * gs * 0.25,
                            cell_width as f32 * 0.5 * gs,
                            symbol.height as f32 * 0.5 * gs,
                        );
                    }
                }
            }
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
