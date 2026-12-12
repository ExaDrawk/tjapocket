//! OpenTaiko song-select difficulty screen.
//!
//! The reference screen is `CActSelect難易度選択画面`: the available course
//! bars come from `Difficulty_Bar.png`, while the moving selection frame and
//! title use the coordinates in `SongSelectConfig.ini`.

use std::collections::HashMap;
use tja_render::font::GlyphFont;

use tja_render::{Frame, Texture};

use crate::backdrop::{draw_tiled, GENRE_BACKGROUND_COUNT};
use crate::config::SkinConfig;
use crate::fonts::{open_taiko_outline_radius, open_taiko_text_size, SkinFonts};
use crate::lua::{LuaDrawCommand, LuaScript};
use crate::nameplate::NameplateSkin;
use crate::numbers;
use crate::select::{
    cell_span, fit_font_size, genre_index, score_rank_cell, SelectionHud,
    CUSTOM_CHARTS_BACKGROUND_COLOR, CUSTOM_CHARTS_BACKGROUND_TYPE, CUSTOM_CHARTS_BAR_COLOR,
};
use crate::texture;

/// One difficulty cell (`index` -2 = close, -1 = options, 0..4 = TJA course).
/// `clear` and `rank` carry the
/// OpenTaiko song-select table values (`CSongSelectTableEntry`, SaveFile.cs
/// L362-363): clear 0 = none..4 = all perfect, rank 0 = none, 1..=7 = tier + 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DifficultyBar {
    pub index: i32,
    pub level: i32,
    pub clear: i32,
    pub rank: i32,
}

pub struct DifficultySkin {
    menu_assets: crate::menu_assets::MenuAssets,
    metadata: tja_core::model::SongMetadata,
    menu_character: Option<crate::menu_character::MenuCharacter>,
    puchi: Option<crate::puchi::PuchiChara>,
    menu_loop_offset_ms: f64,
    menu_jump_started_ms: Option<f64>,
    pub resolution: (f32, f32),
    background: Texture,
    dan_select_background: Option<Texture>,
    tower_select_background: Option<Texture>,
    tower_select_tower: Option<Texture>,
    dan_select_plate_pos: (f32, f32),
    dan_select_title_offset: (f32, f32),
    dan_select_title_size: f32,
    tower_select_bar_x: Vec<f32>,
    tower_select_bar_y: Vec<f32>,
    tower_select_bar_count: usize,
    tower_select_title_offset: (f32, f32),
    tower_select_title_size: f32,
    tower_select_title_max_width: f32,
    tower_select_subtitle_offset: (f32, f32),
    tower_select_subtitle_size: f32,
    tower_select_subtitle_max_width: f32,
    nameplate_skin: Option<NameplateSkin>,
    nameplate_position: (f32, f32),
    genre_backgrounds: Vec<Option<Texture>>,
    genre_background_dir: std::path::PathBuf,
    genre_background_load_attempted: Vec<bool>,
    background_type: usize,
    background_color: u32,
    bar_color: u32,
    selection_hud: SelectionHud,
    difficulty_back: Option<Texture>,
    difficulty_bar: Option<Texture>,
    difficulty_select_bar: Option<Texture>,
    difficulty_number: Option<Texture>,
    difficulty_star: Option<Texture>,
    /// Nijiiro's dedicated red star sheet for levels 11+; skins without it
    /// tint the white star like OpenTaiko's `color4(1, 0.2, 0.2)`.
    difficulty_star_red: Option<Texture>,
    /// `Difficulty_Select/Difficulty_Crown.png`: 5 clear-state columns
    /// (column 0 = no record) drawn per available course cell.
    difficulty_crown: Option<Texture>,
    legacy_crown_sheet: bool,
    /// `3_SongSelect/ScoreRank.png`: 7 rank rows, shared with the select bar
    /// and drawn at OpenTaiko's 0.65 scale on this screen.
    score_rank: Option<Texture>,
    title_font: Option<GlyphFont>,
    title_pos: (f32, f32),
    subtitle_pos: (f32, f32),
    title_font_size: f32,
    subtitle_font_size: f32,
    title_outline_radius: f32,
    subtitle_outline_radius: f32,
    text_outline_color: u32,
    text_color: u32,
    text_max_width: f32,
    show_selection_hud: bool,
    bar_x: Vec<f32>,
    bar_y: Vec<f32>,
    bar_rects: Vec<(u32, u32, u32, u32)>,
    star_x: Vec<f32>,
    star_y: Vec<f32>,
    star_interval: (f32, f32),
    /// 1P `SongSelect_Difficulty_Crown_1P_X/Y` per course (CSkin.cs L8124-8131).
    crown_x: Vec<f32>,
    crown_y: Vec<f32>,
    /// 1P `SongSelect_Difficulty_ScoreRank_1P_X/Y` per course (CSkin.cs
    /// L8133-8139).
    score_rank_x: Vec<f32>,
    score_rank_y: Vec<f32>,
    number_x: Vec<f32>,
    number_y: Vec<f32>,
    number_interval: (f32, f32),
    select_x: Vec<f32>,
    select_y: Vec<f32>,
    select_back_x: Vec<f32>,
    select_back_y: Vec<f32>,
    select_cursor_rect: (u32, u32, u32, u32),
    select_back_rects: [(u32, u32, u32, u32); 2],
    select_bar_animation_in: (f32, f32),
    /// `SongSelect_Difficulty_Select_Bar_Anime` cursor sway amplitude.
    select_bar_animation: (f32, f32),
    /// `ctBarAnime[player]` start time (`Start(0, 180, 1)` per course move).
    sway_started_ms: Option<f64>,
    difficulty_back_pos: (f32, f32),
    transition_durations_ms: [f64; 2],
    transition_to_extra: Option<LuaScript>,
    transition_to_ex: Option<LuaScript>,
    transition: Option<TransitionDirection>,
    transition_clock: Option<TransitionClock>,
    /// Reused for the update/draw command phases while a skin transition runs.
    transition_commands: Vec<LuaDrawCommand>,
    transition_cache: HashMap<String, Texture>,
    /// OpenTaiko 0.7's `song_select_core` difficulty sheet (a floating notepad).
    modern: Option<ModernDifficulty>,
}

struct ModernDifficulty {
    note: Texture,
    bars: Vec<Option<Texture>>,
    layout: serde_json::Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionDirection {
    ToExtra,
    ToEx,
}

#[derive(Clone, Copy, Debug)]
struct TransitionClock {
    started_at_ms: f64,
    duration_ms: f64,
    elapsed_ms: f64,
}

impl TransitionClock {
    fn new(now_ms: f64, duration_ms: f64) -> Self {
        Self {
            started_at_ms: if now_ms.is_finite() { now_ms } else { 0.0 },
            duration_ms: if duration_ms.is_finite() {
                duration_ms.max(0.0)
            } else {
                150.0
            },
            elapsed_ms: 0.0,
        }
    }

    fn advance(&mut self, now_ms: f64) -> f32 {
        if !now_ms.is_finite() {
            return 0.0;
        }
        let elapsed_ms = (now_ms - self.started_at_ms)
            .clamp(0.0, self.duration_ms)
            .max(self.elapsed_ms);
        let delta_ms = elapsed_ms - self.elapsed_ms;
        self.elapsed_ms = elapsed_ms;
        (delta_ms / 1000.0) as f32
    }

    fn is_complete(self) -> bool {
        self.elapsed_ms >= self.duration_ms
    }
}

fn load_modern_difficulty(dir: &std::path::Path) -> Option<ModernDifficulty> {
    let module = dir.join("Modules/Activities/song_select_core");
    let note = texture::from_file(&module.join("Textures/DifficultyBars/Note.png")).ok()?;
    let layout: serde_json::Value =
        serde_json::from_slice(&std::fs::read(module.join("Config/layout.json")).ok()?).ok()?;
    let bars = (2..=6)
        .map(|index| {
            texture::from_file(&module.join(format!("Textures/DifficultyBars/{index}.png"))).ok()
        })
        .collect();
    Some(ModernDifficulty { note, bars, layout })
}

/// The 0.7 difficulty sheet: a tilted notepad with one bar per available course.
#[allow(clippy::too_many_arguments)]
fn draw_modern_difficulty(
    frame: &mut Frame,
    gs: f32,
    modern: &ModernDifficulty,
    mut title_font: Option<&mut GlyphFont>,
    title: &str,
    subtitle: &str,
    bars: &[DifficultyBar],
    cursor: usize,
) {
    let ds = &modern.layout["difficulty_select"];
    let note_x = ds["note"]["base_x"].as_f64().unwrap_or(-115.0) as f32;
    let note_y = ds["note"]["base_y"].as_f64().unwrap_or(-78.0) as f32;
    let tilt = ds["note"]["fixed_tilt"].as_f64().unwrap_or(5.0) as f32;
    let note_w = modern.note.width as f32;
    let note_h = modern.note.height as f32;
    let pivot = (note_x + note_w / 2.0, note_y + note_h / 2.0);
    modern.note.blit_rotated_with_opacity_and_tint(
        frame,
        0,
        0,
        modern.note.width,
        modern.note.height,
        pivot.0 * gs,
        pivot.1 * gs,
        note_w * gs,
        note_h * gs,
        tilt,
        1.0,
        None,
    );
    let origin_x = ds["difficulty_bars"]["origin_x"].as_f64().unwrap_or(173.0) as f32;
    let origin_y = ds["difficulty_bars"]["origin_y"].as_f64().unwrap_or(332.0) as f32;
    let step_x = ds["difficulty_bars"]["step_x"].as_f64().unwrap_or(39.0) as f32;
    let step_y = ds["difficulty_bars"]["step_y"].as_f64().unwrap_or(140.0) as f32;
    let level_x = ds["level"]["center_x"].as_f64().unwrap_or(399.0) as f32;
    let level_y = ds["level"]["center_y"].as_f64().unwrap_or(108.0) as f32;
    let (sin, cos) = tilt.to_radians().sin_cos();
    let rotate = |x: f32, y: f32| {
        let dx = x - pivot.0;
        let dy = y - pivot.1;
        (pivot.0 + cos * dx - sin * dy, pivot.1 + sin * dx + cos * dy)
    };
    for (index, bar) in bars.iter().enumerate() {
        let Some(texture) = modern
            .bars
            .get(bar.index.clamp(0, 4) as usize)
            .and_then(Option::as_ref)
        else {
            continue;
        };
        let bx = origin_x + index as f32 * step_x;
        let by = origin_y + index as f32 * step_y;
        let center = rotate(
            bx + texture.width as f32 / 2.0,
            by + texture.height as f32 / 2.0,
        );
        let selected = index == cursor;
        texture.blit_rotated_with_opacity_and_tint(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            center.0 * gs,
            center.1 * gs,
            texture.width as f32 * gs,
            texture.height as f32 * gs,
            tilt,
            if selected { 1.0 } else { 0.55 },
            None,
        );
        if bar.level >= 0 {
            let level_center = rotate(bx + level_x, by + level_y);
            if let Some(font) = title_font.as_deref_mut() {
                let size = 74.0 * gs;
                let text = bar.level.to_string();
                let width = font.measure_text(&text, size);
                let outline = match bar.index {
                    0 => 0xFF00_0064,
                    1 => 0xFF00_6400,
                    2 => 0xFF96_6E00,
                    3 => 0xFF8B_0000,
                    _ => 0xFF4B_0082,
                };
                font.draw_outlined_text(
                    frame,
                    &text,
                    level_center.0 * gs - width / 2.0,
                    level_center.1 * gs - size / 2.0,
                    size,
                    if selected { 0xFFFF_FFFF } else { 0xFFC8_C8C8 },
                    outline,
                    (3.0 * gs).max(1.0),
                );
            }
        }
    }
    if let Some(font) = title_font {
        let size = 44.0 * gs;
        let top = 70.0 * gs;
        font.draw_outlined_text(
            frame,
            title,
            120.0 * gs,
            top,
            size,
            0xFF2A_2A40,
            0xFFFF_FFFF,
            2.0 * gs,
        );
        if !subtitle.is_empty() {
            font.draw_outlined_text(
                frame,
                subtitle,
                120.0 * gs,
                top + 52.0 * gs,
                28.0 * gs,
                0xFF4A_4A60,
                0xFFFF_FFFF,
                1.0 * gs,
            );
        }
    }
}

impl DifficultySkin {
    /// Reuse the song's OpenTaiko genre backdrop on the difficulty sheet.
    pub fn set_metadata(&mut self, metadata: tja_core::model::SongMetadata) {
        self.metadata = metadata;
    }

    pub fn set_genre(&mut self, genre: &str) {
        self.background_type = genre_index(genre);
        self.background_color = CUSTOM_CHARTS_BACKGROUND_COLOR;
        self.load_genre_background(self.background_type);
    }

    fn load_genre_background(&mut self, index: usize) {
        if index >= self.genre_backgrounds.len()
            || index >= self.genre_background_load_attempted.len()
            || self.genre_background_load_attempted[index]
        {
            return;
        }
        self.genre_background_load_attempted[index] = true;
        self.genre_backgrounds[index] = texture::from_file(
            &self
                .genre_background_dir
                .join(format!("GenreBackground_{index}.png")),
        )
        .ok();
    }

    pub fn empty() -> Self {
        Self {
            menu_character: None,
            puchi: None,
            menu_loop_offset_ms: 0.0,
            menu_jump_started_ms: None,
            resolution: (1920.0, 1080.0),
            background: Texture::solid(4, 4, 0xFF10_1010),
            dan_select_background: None,
            tower_select_background: None,
            tower_select_tower: None,
            dan_select_plate_pos: (173.0, 301.0),
            dan_select_title_offset: (0.0, -50.0),
            dan_select_title_size: 60.0,
            tower_select_bar_x: vec![-260.0, 40.0, 340.0, 640.0, 940.0, 1240.0, 1540.0],
            tower_select_bar_y: vec![420.0, 400.0, 380.0, 360.0, 380.0, 400.0, 420.0],
            tower_select_bar_count: 7,
            tower_select_title_offset: (0.0, -30.0),
            tower_select_title_size: 30.0,
            tower_select_title_max_width: 230.0,
            tower_select_subtitle_offset: (0.0, 10.0),
            tower_select_subtitle_size: 30.0,
            tower_select_subtitle_max_width: 230.0,
            nameplate_skin: None,
            nameplate_position: (54.0, 922.0),
            genre_backgrounds: Vec::new(),
            genre_background_dir: std::path::PathBuf::new(),
            genre_background_load_attempted: Vec::new(),
            background_type: CUSTOM_CHARTS_BACKGROUND_TYPE,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            selection_hud: SelectionHud::empty(),
            difficulty_back: None,
            difficulty_bar: None,
            difficulty_select_bar: None,
            menu_assets: Default::default(),
            metadata: Default::default(),
            difficulty_number: None,
            difficulty_star: None,
            difficulty_star_red: None,
            difficulty_crown: None,
            legacy_crown_sheet: false,
            score_rank: None,
            title_font: None,
            title_pos: (960.0, 210.0),
            subtitle_pos: (960.0, 270.0),
            title_font_size: 33.0,
            subtitle_font_size: 20.0,
            title_outline_radius: 2.0,
            subtitle_outline_radius: 1.5,
            text_outline_color: 0xFF202020,
            text_color: 0xFFFFFFFF,
            text_max_width: f32::INFINITY,
            show_selection_hud: true,
            bar_x: Vec::new(),
            bar_y: Vec::new(),
            bar_rects: Vec::new(),
            star_x: Vec::new(),
            star_y: Vec::new(),
            star_interval: (15.0, 0.0),
            crown_x: Vec::new(),
            crown_y: Vec::new(),
            score_rank_x: Vec::new(),
            score_rank_y: Vec::new(),
            number_x: Vec::new(),
            number_y: Vec::new(),
            number_interval: (17.0, 0.0),
            select_x: Vec::new(),
            select_y: Vec::new(),
            select_back_x: Vec::new(),
            select_back_y: Vec::new(),
            select_cursor_rect: (0, 0, 0, 0),
            select_back_rects: [(0, 0, 0, 0), (0, 0, 0, 0)],
            select_bar_animation_in: (0.0, 75.0),
            select_bar_animation: (0.0, 10.0),
            sway_started_ms: None,
            difficulty_back_pos: (960.0, 435.0),
            transition_durations_ms: [150.0, 150.0],
            transition_to_extra: None,
            transition_to_ex: None,
            transition: None,
            transition_clock: None,
            transition_commands: Vec::new(),
            transition_cache: HashMap::new(),
            modern: None,
        }
    }

    pub fn load(dir: &std::path::Path) -> Result<Self, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/3_SongSelect");
        let list = |key: &str| -> Vec<f32> {
            config
                .get(key)
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse::<f32>().ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let point = |key: &str, default: (f32, f32)| {
            let values = list(key);
            (
                values.first().copied().unwrap_or(default.0),
                values.get(1).copied().unwrap_or(default.1),
            )
        };
        let font_size = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|value| value.split(',').next())
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(default)
        };
        let legacy = config.format() == crate::config::SkinFormat::OpenTaiko05;
        // CActSelect難易度選択画面.cs:112-118 (0.5.3) hard-codes 28 pt / 16 pt for this
        // screen; it does not read the song bar's SongSelect_MusicName_Scale.
        let title_font_size = if legacy {
            open_taiko_text_size(28.0)
        } else {
            open_taiko_text_size(font_size("SongSelect_MusicName_Scale", 22.0))
        };
        let subtitle_font_size = if legacy {
            open_taiko_text_size(16.0)
        } else {
            open_taiko_text_size(font_size("SongSelect_Subtitle_Scale", 13.0))
        };
        let transition_durations = list("SongSelect_Difficulty_Bar_ExExtra_AnimeDuration");
        let transition_duration = |index: usize| {
            transition_durations
                .get(index)
                .copied()
                .filter(|duration| duration.is_finite() && *duration >= 0.0)
                .map(f64::from)
                .unwrap_or(150.0)
        };
        let rect = |key: &str| config.rect4(key, (0, 0, 0, 0));
        let title_font = SkinFonts::load(dir, &config).main;

        let optional = |path: std::path::PathBuf, label: &str| match texture::from_file(&path) {
            Ok(value) => Some(value),
            Err(error) => {
                eprintln!("tja-skin difficulty asset {label}: {error}");
                None
            }
        };

        let genre_backgrounds = (0..GENRE_BACKGROUND_COUNT).map(|_| None).collect();

        let mut transition_to_extra =
            load_transition_script(&base.join("Difficulty_Select/ExToExtra/0/Script.lua"));
        let mut transition_to_ex =
            load_transition_script(&base.join("Difficulty_Select/ExtraToEx/0/Script.lua"));
        // OpenTaiko's init registers the graph handles before the first draw.
        // The Rust renderer resolves the same filenames relative to each
        // script directory, so the returned registration commands only need
        // to be executed for validation here.
        if let Some(script) = transition_to_extra.as_mut() {
            let _ = script.init();
        }
        if let Some(script) = transition_to_ex.as_mut() {
            let _ = script.init();
        }

        let tower_select_bar_x = list("TowerSelect_Bar_X");
        let tower_select_bar_x = if tower_select_bar_x.is_empty() {
            vec![-260.0, 40.0, 340.0, 640.0, 940.0, 1240.0, 1540.0]
        } else {
            tower_select_bar_x
        };
        let tower_select_bar_y = list("TowerSelect_Bar_Y");
        let tower_select_bar_y = if tower_select_bar_y.is_empty() {
            vec![420.0, 400.0, 380.0, 360.0, 380.0, 400.0, 420.0]
        } else {
            tower_select_bar_y
        };

        Ok(Self {
            menu_character: crate::menu_character::MenuCharacter::load(dir, &config),
            puchi: crate::puchi::PuchiChara::load(dir, &config),
            menu_loop_offset_ms: 0.0,
            menu_jump_started_ms: None,
            resolution: config.resolution(),
            background: texture::from_file(&base.join("Background.png"))
                .or_else(|_| {
                    texture::from_file(&dir.join(
                        "Modules/Activities/song_select_core/Textures/bg_difficultyselect.png",
                    ))
                })
                .or_else(|_| {
                    texture::from_file(
                        &dir.join("Modules/Activities/song_select_core/Textures/bg1.png"),
                    )
                })
                .map_err(|error| error.to_string())?,
            dan_select_background: texture::from_file(
                &dir.join("Graphics/3_DaniSelect/Background.png"),
            )
            .ok(),
            tower_select_background: texture::from_file(
                &dir.join("Graphics/13_TowerSelect/Background.png"),
            )
            .ok(),
            tower_select_tower: texture::from_file(&dir.join("Graphics/13_TowerSelect/Tower.png"))
                .ok(),
            dan_select_plate_pos: point(
                "DaniSelect_DanPlate",
                crate::select::DAN_DETAIL_PLATE_POSITION_DEFAULT,
            ),
            dan_select_title_offset: point(
                "DaniSelect_DanPlateTitle_Offset",
                crate::select::DAN_SELECTED_TITLE_OFFSET_DEFAULT,
            ),
            dan_select_title_size: font_size(
                "DaniSelect_DanPlateTitle_Size",
                crate::select::DAN_PLATE_TITLE_SIZE_DEFAULT,
            ),
            tower_select_bar_x,
            tower_select_bar_y,
            tower_select_bar_count: font_size("TowerSelect_Bar_Count", 7.0).max(0.0) as usize,
            tower_select_title_offset: point("TowerSelect_Title_Offset", (0.0, -30.0)),
            tower_select_title_size: font_size("TowerSelect_Title_Size", 30.0),
            tower_select_title_max_width: font_size("TowerSelect_Title_MaxWidth", 230.0),
            tower_select_subtitle_offset: point("TowerSelect_SubTitle_Offset", (0.0, 10.0)),
            tower_select_subtitle_size: font_size("TowerSelect_SubTitle_Size", 30.0),
            tower_select_subtitle_max_width: font_size("TowerSelect_SubTitle_MaxWidth", 230.0),
            nameplate_skin: Some(NameplateSkin::load(dir, &config)),
            nameplate_position: (
                list("SongSelect_NamePlate_X")
                    .first()
                    .copied()
                    .unwrap_or(54.0),
                list("SongSelect_NamePlate_Y")
                    .first()
                    .copied()
                    .unwrap_or(922.0),
            ),
            genre_backgrounds,
            genre_background_dir: base.join("Genre_Background"),
            genre_background_load_attempted: vec![false; GENRE_BACKGROUND_COUNT],
            background_type: CUSTOM_CHARTS_BACKGROUND_TYPE,
            background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
            bar_color: CUSTOM_CHARTS_BAR_COLOR,
            selection_hud: SelectionHud::load(dir, &config),
            difficulty_back: optional(
                base.join("Difficulty_Select/Difficulty_Back/Difficulty_Back_0.png"),
                "back",
            ),
            difficulty_bar: optional(base.join("Difficulty_Select/Difficulty_Bar.png"), "bar"),
            difficulty_select_bar: optional(
                base.join("Difficulty_Select/Difficulty_Select_Bar.png"),
                "select",
            ),
            menu_assets: crate::menu_assets::MenuAssets::load(dir, &config),
            metadata: Default::default(),
            difficulty_number: optional(
                base.join("Difficulty_Select/Difficulty_Number.png"),
                "number",
            ),
            difficulty_star: optional(base.join("Difficulty_Select/Difficulty_Star.png"), "star"),
            // Silent like OpenTaiko's null-guard: only Nijiiro skins ship the
            // red sheet, so its absence must not spam the log.
            difficulty_star_red: texture::from_file(
                &base.join("Difficulty_Select/Difficulty_Star_Red.png"),
            )
            .ok(),
            difficulty_crown: optional(
                base.join("Difficulty_Select/Difficulty_Crown.png"),
                "crown",
            ),
            legacy_crown_sheet: legacy,
            score_rank: texture::from_file(&base.join("ScoreRank.png")).ok(),
            title_font,
            title_pos: point("SongSelect_Difficulty_Select_Title", (960.0, 210.0)),
            subtitle_pos: point("SongSelect_Difficulty_Select_SubTitle", (960.0, 270.0)),
            title_font_size,
            subtitle_font_size,
            title_outline_radius: open_taiko_outline_radius(title_font_size)
                * config.text_outline_scale(),
            subtitle_outline_radius: open_taiko_outline_radius(subtitle_font_size)
                * config.text_outline_scale(),
            text_outline_color: config.text_colors((0xFFFFFFFF, 0xFF000000)).1,
            text_color: config.text_colors((0xFFFFFFFF, 0xFF000000)).0,
            text_max_width: config
                .get("Text_MaxWidth")
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(f32::INFINITY),
            show_selection_hud: config.int2("SongSelect_Difficulty_Table_Show", 1) != 0,
            bar_x: list("SongSelect_Difficulty_Bar_X"),
            bar_y: list("SongSelect_Difficulty_Bar_Y"),
            bar_rects: [
                rect("SongSelect_Difficulty_Bar_Back_Rect"),
                rect("SongSelect_Difficulty_Bar_Option_Rect"),
                rect("SongSelect_Difficulty_Bar_Easy_Rect"),
                rect("SongSelect_Difficulty_Bar_Normal_Rect"),
                rect("SongSelect_Difficulty_Bar_Hard_Rect"),
                rect("SongSelect_Difficulty_Bar_Oni_Rect"),
                rect("SongSelect_Difficulty_Bar_Edit_Rect"),
            ]
            .into_iter()
            .collect(),
            star_x: list("SongSelect_Difficulty_Star_X"),
            star_y: list("SongSelect_Difficulty_Star_Y"),
            star_interval: point("SongSelect_Difficulty_Star_Interval", (15.0, 0.0)),
            // CSkin.cs L8124-8139 course columns; the per-player keys collapse
            // to the 1P row like the rest of the single-profile screens.
            crown_x: list("SongSelect_Difficulty_Crown_1P_X")
                .iter()
                .copied()
                .chain([445.0, 589.0, 733.0, 877.0, 877.0])
                .take(5)
                .collect(),
            crown_y: list("SongSelect_Difficulty_Crown_1P_Y")
                .iter()
                .copied()
                .chain([284.0; 5])
                .take(5)
                .collect(),
            score_rank_x: list("SongSelect_Difficulty_ScoreRank_1P_X")
                .iter()
                .copied()
                .chain([467.0, 611.0, 755.0, 899.0, 899.0])
                .take(5)
                .collect(),
            score_rank_y: list("SongSelect_Difficulty_ScoreRank_1P_Y")
                .iter()
                .copied()
                .chain([281.0; 5])
                .take(5)
                .collect(),
            number_x: list("SongSelect_Difficulty_Number_X"),
            number_y: list("SongSelect_Difficulty_Number_Y"),
            number_interval: point("SongSelect_Difficulty_Number_Interval", (17.0, 0.0)),
            select_x: list("SongSelect_Difficulty_Select_Bar_X"),
            select_y: list("SongSelect_Difficulty_Select_Bar_Y"),
            select_back_x: list("SongSelect_Difficulty_Select_Bar_Back_X"),
            select_back_y: list("SongSelect_Difficulty_Select_Bar_Back_Y"),
            select_cursor_rect: rect("SongSelect_Difficulty_Select_Bar_Cursor_Rect"),
            select_back_rects: [
                rect("SongSelect_Difficulty_Select_Bar_Back1_Rect"),
                rect("SongSelect_Difficulty_Select_Bar_Back2_Rect"),
            ],
            select_bar_animation_in: point("SongSelect_Difficulty_Select_Bar_AnimeIn", (0.0, 75.0)),
            select_bar_animation: point("SongSelect_Difficulty_Select_Bar_Anime", (0.0, 10.0)),
            sway_started_ms: None,
            difficulty_back_pos: point("SongSelect_Difficulty_Back", (960.0, 435.0)),
            transition_durations_ms: [transition_duration(0), transition_duration(1)],
            transition_to_extra,
            transition_to_ex,
            transition: None,
            transition_clock: None,
            transition_commands: Vec::new(),
            transition_cache: HashMap::new(),
            modern: load_modern_difficulty(dir),
        })
    }

    /// The Android menu raster uses the authored skin resolution. Prepare
    /// title glyphs during session loading so the 1255 ms panel fade does not
    /// rasterize them on its first visible frame.
    pub fn prewarm_title_glyphs(&mut self, title: &str, subtitle: &str) {
        let Some(font) = self.title_font.as_mut() else {
            return;
        };
        font.prewarm_text(title, self.title_font_size);
        if !subtitle.is_empty() {
            font.prewarm_text(subtitle, self.subtitle_font_size);
        }
    }

    /// Start the OpenTaiko Ex↔Extra script animation when the cursor crosses
    /// the two adjacent course cards. Other course moves do not run a script.
    pub fn play_transition(&mut self, from_course: i32, to_course: i32, now_ms: f64) {
        self.transition = match (from_course, to_course) {
            (3, 4) if self.transition_to_extra.is_some() => Some(TransitionDirection::ToExtra),
            (4, 3) if self.transition_to_ex.is_some() => Some(TransitionDirection::ToEx),
            _ => None,
        };
        self.transition_clock = self.transition.map(|direction| {
            let duration_ms = match direction {
                TransitionDirection::ToExtra => self.transition_durations_ms[0],
                TransitionDirection::ToEx => self.transition_durations_ms[1],
            };
            TransitionClock::new(now_ms, duration_ms)
        });
        if let Some(direction) = self.transition {
            let script = match direction {
                TransitionDirection::ToExtra => self.transition_to_extra.as_mut(),
                TransitionDirection::ToEx => self.transition_to_ex.as_mut(),
            };
            if let Some(script) = script {
                if let Err(error) = script.play_anime() {
                    eprintln!("tja-skin difficulty Lua animation: {error}");
                    self.transition = None;
                    self.transition_clock = None;
                }
            }
        }
    }

    /// OpenTaiko restarts `ctBarAnime[player]` (`Start(0, 180, 1, Timer)`) on
    /// every course move; the selection cursor sways with
    /// `SongSelect_Difficulty_Select_Bar_Anime` while it runs
    /// (CActSelect難易度選択画面 L29-69, L474-477).
    pub fn start_bar_sway(&mut self, now_ms: f64) {
        self.sway_started_ms = Some(if now_ms.is_finite() { now_ms } else { 0.0 });
    }

    /// `(move_x, move_y)` of the selection cursor: the `ctBarAnime` sine term
    /// of the C# cursor draw, 1 tick per millisecond up to 180.
    fn bar_sway_offset(&self, transition_elapsed_ms: f64) -> (f32, f32) {
        let Some(started_at_ms) = self.sway_started_ms else {
            return (0.0, 0.0);
        };
        let counter = (transition_elapsed_ms - started_at_ms).max(0.0).floor();
        let sway = (counter.min(180.0) as f32).to_radians().sin();
        (
            sway * self.select_bar_animation.0,
            sway * self.select_bar_animation.1,
        )
    }

    pub fn has_modern_difficulty(&self) -> bool {
        self.modern.is_some() && self.difficulty_bar.is_none()
    }

    /// Draw the 0.7 notepad overlay on top of the select underlay. Returns
    /// false when the skin has no modern difficulty assets.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_modern_panel(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        subtitle: &str,
        bars: &[DifficultyBar],
        cursor: usize,
        elapsed_ms: f64,
    ) -> bool {
        let Some(modern) = self.modern.as_ref() else {
            return false;
        };
        draw_modern_difficulty(
            frame,
            gs,
            modern,
            self.title_font.as_mut(),
            title,
            subtitle,
            bars,
            cursor,
        );
        let _ = elapsed_ms;
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        subtitle: &str,
        bars: &[DifficultyBar],
        cursor: usize,
        transition_elapsed_ms: f64,
    ) {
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
        self.load_genre_background(self.background_type);
        draw_tiled(
            &self.genre_backgrounds,
            frame,
            gs,
            self.background_type,
            self.resolution,
            0.0,
            1.0,
            self.background_color,
        );
        if self.difficulty_bar.is_none() {
            if let Some(modern) = self.modern.as_ref() {
                draw_modern_difficulty(
                    frame,
                    gs,
                    modern,
                    self.title_font.as_mut(),
                    title,
                    subtitle,
                    bars,
                    cursor,
                );
                return;
            }
        }
        self.draw_transition_overlay(
            frame,
            gs,
            title,
            subtitle,
            bars,
            cursor,
            transition_elapsed_ms,
        );
        self.draw_foreground(frame, gs, bars, cursor, transition_elapsed_ms);
    }

    /// Dan and Tower charts have separate OpenTaiko stages; never send their
    /// course indices through the five-column normal difficulty atlas.
    pub fn draw_special_course(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        subtitle: &str,
        course_index: i32,
    ) {
        let background = if course_index == 5 {
            self.dan_select_background.as_ref()
        } else {
            self.tower_select_background.as_ref()
        }
        .unwrap_or(&self.background);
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
        let tower_select_center = {
            let count = self
                .tower_select_bar_count
                .min(self.tower_select_bar_x.len())
                .min(self.tower_select_bar_y.len());
            self.tower_select_bar_x
                .get(count / 2)
                .zip(self.tower_select_bar_y.get(count / 2))
                .map(|(&x, &y)| (x, y))
        };
        if course_index == 6 {
            if let Some(tower) = &self.tower_select_tower {
                if let Some((x, y)) = tower_select_center {
                    tower.blit(
                        frame,
                        0,
                        0,
                        tower.width,
                        tower.height,
                        (x - tower.width as f32 / 2.0) * gs,
                        (y - tower.height as f32 / 2.0) * gs,
                        tower.width as f32 * gs,
                        tower.height as f32 * gs,
                    );
                }
            }
        }
        if let Some(font) = self.title_font.as_mut() {
            if course_index == 5 {
                let title_size = self.dan_select_title_size * gs;
                numbers::draw_outlined_text(
                    font,
                    frame,
                    title,
                    (self.dan_select_plate_pos.0 + self.dan_select_title_offset.0) * gs,
                    (self.dan_select_plate_pos.1 + self.dan_select_title_offset.1) * gs
                        - font.line_height(title_size) / 2.0,
                    title_size,
                    0xFFFFFFFF,
                    self.text_outline_color,
                    self.title_outline_radius * gs,
                );
            } else if let Some((x, y)) = tower_select_center {
                let title_size = fit_font_size(
                    font,
                    title,
                    self.tower_select_title_size * gs,
                    self.tower_select_title_max_width * gs,
                );
                numbers::draw_outlined_text(
                    font,
                    frame,
                    title,
                    (x + self.tower_select_title_offset.0) * gs,
                    (y + self.tower_select_title_offset.1) * gs
                        - font.line_height(title_size) / 2.0,
                    title_size,
                    0xFF101010,
                    0xFFFFFFFF,
                    self.title_outline_radius * gs,
                );
                if !subtitle.is_empty() {
                    let subtitle_size = fit_font_size(
                        font,
                        subtitle,
                        self.tower_select_subtitle_size * gs,
                        self.tower_select_subtitle_max_width * gs,
                    );
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        subtitle,
                        (x + self.tower_select_subtitle_offset.0) * gs,
                        (y + self.tower_select_subtitle_offset.1) * gs
                            - font.line_height(subtitle_size) / 2.0,
                        subtitle_size,
                        0xFF101010,
                        0xFFFFFFFF,
                        self.subtitle_outline_radius * gs,
                    );
                }
            }
        }
    }

    /// CStageSongSelect begins drawing this actor at ctDifficultyIn=1255.
    /// Its ctBarAnimeIn is created on that first draw, not on the song decide.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_transition_overlay(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        subtitle: &str,
        bars: &[DifficultyBar],
        cursor: usize,
        transition_elapsed_ms: f64,
    ) {
        if transition_elapsed_ms < DIFFICULTY_ENTRY_START_MS {
            return;
        }
        let entry_ms = (transition_elapsed_ms - DIFFICULTY_ENTRY_START_MS).max(0.0);
        let enter_counter = (entry_ms / 4.0).floor().min(170.0) as f32;
        let enter_alpha = ((enter_counter - 80.0) * 2.84 / 255.0).clamp(0.0, 1.0);
        let panel_alpha = difficulty_panel_opacity(transition_elapsed_ms);
        let selected_index = bars.get(cursor).and_then(|bar| asset_index(bar.index));

        frame.with_opacity(panel_alpha, |frame| {
            if let Some(back) = &self.difficulty_back {
                let x = self.difficulty_back_pos.0 * gs - back.width as f32 * gs / 2.0;
                let y = self.difficulty_back_pos.1 * gs - back.height as f32 * gs / 2.0;
                back.blit_tinted(
                    frame,
                    0,
                    0,
                    back.width,
                    back.height,
                    x,
                    y,
                    back.width as f32 * gs,
                    back.height as f32 * gs,
                    self.bar_color,
                );
            }
        });

        if let Some(index) = selected_index {
            self.draw_selection_back(frame, gs, index, enter_alpha);
        }

        frame.with_opacity(panel_alpha, |frame| {
            // The first two Difficulty_Bar cells are back and options.
            for index in 0..2 {
                let Some(&x) = self.bar_x.get(index) else {
                    continue;
                };
                let y = self.bar_y.get(index).copied().unwrap_or(405.0);
                if let Some(texture) = &self.difficulty_bar {
                    let rect = self.bar_rects.get(index).copied().unwrap_or((
                        0,
                        0,
                        texture.width as u32,
                        texture.height as u32,
                    ));
                    blit_rect(texture, frame, rect, x * gs, y * gs, gs);
                }
            }
        });
        self.draw_transition(frame, gs, transition_elapsed_ms);
        frame.with_opacity(panel_alpha, |frame| {
            for bar in bars {
                if bar.index < 0 {
                    continue;
                }
                if let Some(index) = asset_index(bar.index) {
                    self.draw_difficulty_bar(frame, gs, index, bar);
                }
            }
        });
        self.draw_title_text(frame, gs, title, subtitle);
        if let Some(index) = selected_index {
            let entry = select_cursor_entry_offset(
                entry_ms,
                self.select_bar_animation_in,
                self.select_bar_animation,
            );
            self.draw_selection_cursor(
                frame,
                gs,
                index,
                entry,
                enter_alpha,
                self.bar_sway_offset(transition_elapsed_ms),
            );
        }
    }

    pub fn draw_foreground(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        bars: &[DifficultyBar],
        cursor: usize,
        transition_elapsed_ms: f64,
    ) {
        if let (Some(character), Some(nameplate_width)) = (
            &self.menu_character,
            self.nameplate_skin
                .as_ref()
                .and_then(crate::nameplate::NameplateSkin::base_width),
        ) {
            let cue = self.menu_character_cue(transition_elapsed_ms);
            character.draw(
                frame,
                gs,
                self.resolution,
                (
                    self.nameplate_position.0 + nameplate_width / 2.0,
                    self.nameplate_position.1,
                ),
                (self.menu_loop_offset_ms + transition_elapsed_ms).max(0.0),
                cue,
            );
        }
        if let Some(puchi) = &self.puchi {
            let width = self
                .nameplate_skin
                .as_ref()
                .and_then(NameplateSkin::base_width)
                .unwrap_or(220.0);
            puchi.draw_menu(
                frame,
                gs,
                self.menu_loop_offset_ms + transition_elapsed_ms,
                (
                    self.nameplate_position.0 + width / 2.0,
                    self.nameplate_position.1,
                ),
            );
        }
        let selected_score = bars
            .get(cursor)
            .filter(|bar| bar.index >= 0)
            .map(|bar| (bar.index as usize, 0));
        if self.show_selection_hud {
            self.selection_hud.draw(
                frame,
                gs,
                selected_score.map_or(1, |(course, _)| course),
                selected_score,
            );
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

    pub fn set_menu_loop_offset(&mut self, elapsed_ms: f64) {
        if elapsed_ms.is_finite() {
            self.menu_loop_offset_ms = elapsed_ms.max(0.0);
        }
    }

    pub fn begin_menu_decision(&mut self, now_ms: f64) {
        if now_ms.is_finite() && self.menu_jump_started_ms.is_none() {
            self.menu_jump_started_ms = Some(now_ms.max(0.0));
        }
    }

    pub fn menu_character_cue(&self, now_ms: f64) -> crate::MenuCharacterCue {
        self.menu_jump_started_ms.map_or(
            crate::MenuCharacterCue::Select { elapsed_ms: now_ms },
            |start| crate::MenuCharacterCue::Jump {
                elapsed_ms: (now_ms - start).max(0.0),
            },
        )
    }

    fn draw_title_text(&mut self, frame: &mut Frame, gs: f32, title: &str, subtitle: &str) {
        let Some(font) = self.title_font.as_mut() else {
            return;
        };
        let fit = |font: &GlyphFont, text: &str, size: f32| {
            let width = font.measure_text(text, size);
            if width > self.text_max_width * gs {
                size * self.text_max_width * gs / width
            } else {
                size
            }
        };
        let title_size = fit(font, title, self.title_font_size * gs);
        let title_y = crate::fonts::pc_near_text_top(font, self.title_pos.1 * gs, title_size)
            .unwrap_or_else(|| self.title_pos.1 * gs - font.line_height(title_size) / 2.0);
        numbers::draw_outlined_text(
            font,
            frame,
            title,
            self.title_pos.0 * gs,
            title_y,
            title_size,
            self.text_color,
            self.text_outline_color,
            self.title_outline_radius * gs,
        );
        if !subtitle.is_empty() {
            let subtitle_size = fit(font, subtitle, self.subtitle_font_size * gs);
            let subtitle_y =
                crate::fonts::pc_near_text_top(font, self.subtitle_pos.1 * gs, subtitle_size)
                    .unwrap_or_else(|| {
                        self.subtitle_pos.1 * gs - font.line_height(subtitle_size) / 2.0
                    });
            numbers::draw_outlined_text(
                font,
                frame,
                subtitle,
                self.subtitle_pos.0 * gs,
                subtitle_y,
                subtitle_size,
                self.text_color,
                self.text_outline_color,
                self.subtitle_outline_radius * gs,
            );
        }
    }

    fn draw_transition(&mut self, frame: &mut Frame, gs: f32, now_ms: f64) {
        let Some(direction) = self.transition else {
            return;
        };
        let Some(clock) = self.transition_clock.as_mut() else {
            self.transition = None;
            return;
        };
        let delta_seconds = clock.advance(now_ms);
        let script = match direction {
            TransitionDirection::ToExtra => self.transition_to_extra.as_mut(),
            TransitionDirection::ToEx => self.transition_to_ex.as_mut(),
        };
        let Some(script) = script else {
            self.transition = None;
            self.transition_clock = None;
            return;
        };
        if let Err(error) = script.update_into(delta_seconds, &mut self.transition_commands) {
            eprintln!("tja-skin difficulty Lua animation: {error}");
            self.transition = None;
            self.transition_clock = None;
            return;
        }
        if let Err(error) = script.draw_commands(
            frame,
            &self.transition_commands,
            gs,
            &mut self.transition_cache,
        ) {
            eprintln!("tja-skin difficulty Lua update draw: {error}");
            self.transition = None;
            self.transition_clock = None;
            return;
        }
        if let Err(error) = script.draw_into(&mut self.transition_commands) {
            eprintln!("tja-skin difficulty Lua draw: {error}");
            self.transition = None;
            self.transition_clock = None;
            return;
        }
        if let Err(error) = script.draw_commands(
            frame,
            &self.transition_commands,
            gs,
            &mut self.transition_cache,
        ) {
            eprintln!("tja-skin difficulty Lua draw: {error}");
            self.transition = None;
            self.transition_clock = None;
            return;
        }
        if self
            .transition_clock
            .is_some_and(|clock| clock.is_complete())
        {
            self.transition = None;
            self.transition_clock = None;
        }
    }

    fn draw_difficulty_bar(&self, frame: &mut Frame, gs: f32, index: usize, bar: &DifficultyBar) {
        let Some(texture) = &self.difficulty_bar else {
            return;
        };
        let Some(&x) = self.bar_x.get(index) else {
            return;
        };
        let y = self.bar_y.get(index).copied().unwrap_or(405.0);
        let rect = self.bar_rects.get(index).copied().unwrap_or((
            0,
            0,
            texture.width as u32,
            texture.height as u32,
        ));
        // CActSelect難易度選択画面 L342-347: courses without a chart draw the
        // same bar cell with color4(0.5, 0.5, 0.5) and no number or stars.
        if bar.level >= 0 {
            blit_rect(texture, frame, rect, x * gs, y * gs, gs);
        } else {
            blit_rect_tinted(texture, frame, rect, x * gs, y * gs, gs, GRAYED_COURSE_TINT);
            return;
        }
        // L364-399: Difficulty_Crown column = ClearStatuses[i] of 5 (0 = the
        // no-record cell), and SongSelect_ScoreRank at 0.65 scale (L297-298)
        // only when the course holds a rank.
        let course = index.saturating_sub(2).min(4);
        if let (Some(crown), Some(&cx)) = (&self.difficulty_crown, self.crown_x.get(course)) {
            let cy = self.crown_y.get(course).copied().unwrap_or(284.0);
            let (columns, cell) = if self.legacy_crown_sheet {
                (4.0, (bar.clear - 1).max(0))
            } else {
                (5.0, bar.clear)
            };
            let cell_width = crown.width as f32 / columns;
            let (sx, sw) = cell_span(cell as f32 * cell_width, cell_width, crown.width);
            crown.blit(
                frame,
                sx,
                0,
                sw,
                crown.height,
                cx * gs,
                cy * gs,
                cell_width * gs,
                crown.height as f32 * gs,
            );
        }
        if bar.rank != 0 {
            if let (Some(rank), Some(&rx)) = (&self.score_rank, self.score_rank_x.get(course)) {
                let ry = self.score_rank_y.get(course).copied().unwrap_or(281.0);
                let cell_height = rank.height as f32 / 7.0;
                let (sy, sh) = cell_span(
                    score_rank_cell(bar.rank) as f32 * cell_height,
                    cell_height,
                    rank.height,
                );
                rank.blit(
                    frame,
                    0,
                    sy,
                    rank.width,
                    sh,
                    rx * gs,
                    ry * gs,
                    rank.width as f32 * 0.65 * gs,
                    cell_height * 0.65 * gs,
                );
            }
        }

        if (0..5).contains(&bar.index) && self.metadata.branches[bar.index as usize] {
            self.menu_assets.branch(frame, (x, y), gs, true, 1.);
        }
        let level = bar.level;
        let number_index = index.saturating_sub(2).min(4);
        if let Some(number) = &self.difficulty_number {
            self.draw_level(number, frame, gs, number_index, level);
        }
        if let Some(star) = &self.difficulty_star {
            let x = self.star_x.get(number_index).copied().unwrap_or(0.0);
            let y = self.star_y.get(number_index).copied().unwrap_or(0.0);
            // L407-420: ten star slots; slots whose index falls below
            // level - 10 render red (levels 11..13).
            for star_index in 0..10usize {
                if level <= star_index as i32 {
                    continue;
                }
                let red = level > star_index as i32 + 10;
                let (texture, tint) = match (red, self.difficulty_star_red.as_ref()) {
                    (true, Some(red_star)) => (red_star, 0xFFFF_FFFF),
                    (true, None) => (star, RED_STAR_TINT),
                    (false, _) => (star, 0xFFFF_FFFF),
                };
                texture.blit_tinted(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    (x + star_index as f32 * self.star_interval.0) * gs,
                    (y + star_index as f32 * self.star_interval.1) * gs,
                    texture.width as f32 * gs,
                    texture.height as f32 * gs,
                    tint,
                );
            }
        }
    }

    fn draw_level(&self, texture: &Texture, frame: &mut Frame, gs: f32, index: usize, level: i32) {
        let Some(&x) = self.number_x.get(index) else {
            return;
        };
        let y = self.number_y.get(index).copied().unwrap_or(653.0);
        let cell_width = (texture.width / 10).max(1);
        let mut digits = [0u8; 3];
        let digit_count = tja_render::decimal_digits(level.max(0) as u64, &mut digits);
        // OpenTaiko's SeparateDigits feeds the rightmost digit first, whereas
        // tja_render::decimal_digits returns most-significant first.
        for (digit_index, digit) in digits[..digit_count].iter().rev().enumerate() {
            let offset = digit_index as f32 - digit_count as f32 / 2.0;
            texture.blit(
                frame,
                (*digit as usize).min(9) * cell_width,
                0,
                cell_width.min(texture.width.saturating_sub(*digit as usize * cell_width)),
                texture.height,
                (x - offset * self.number_interval.0) * gs,
                (y - offset * self.number_interval.1) * gs,
                cell_width as f32 * gs,
                texture.height as f32 * gs,
            );
            if let Some(colored) = self
                .menu_assets
                .texture("Difficulty_Select/Difficulty_Number_Colored")
            {
                colored.blit_tinted(
                    frame,
                    *digit as usize * cell_width,
                    0,
                    cell_width.min(colored.width.saturating_sub(*digit as usize * cell_width)),
                    texture.height.min(colored.height),
                    (x - offset * self.number_interval.0) * gs,
                    (y - offset * self.number_interval.1) * gs,
                    cell_width as f32 * gs,
                    texture.height as f32 * gs,
                    self.menu_assets.color(index),
                );
            }
        }
        self.menu_assets.level_icon(
            frame,
            "Difficulty_Select/Difficulty_Number_Icon",
            self.metadata.level_icons[index.min(4)],
            x + self.number_interval.0 * (digit_count as f32 / 2.) + cell_width as f32,
            y,
            gs,
        );
    }

    fn draw_selection_back(&self, frame: &mut Frame, gs: f32, index: usize, opacity: f32) {
        let Some(texture) = &self.difficulty_select_bar else {
            return;
        };
        let x = self.select_back_x.get(index).copied().unwrap_or(0.0);
        let y = self.select_back_y.get(index).copied().unwrap_or(0.0);
        let back = if index >= 2 {
            self.select_back_rects[0]
        } else {
            self.select_back_rects[1]
        };
        blit_rect_with_opacity(texture, frame, back, x * gs, y * gs, gs, opacity);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_selection_cursor(
        &self,
        frame: &mut Frame,
        gs: f32,
        index: usize,
        entry_offset: (f32, f32),
        opacity: f32,
        sway: (f32, f32),
    ) {
        let Some(texture) = &self.difficulty_select_bar else {
            return;
        };
        let x = self.select_x.get(index).copied().unwrap_or(0.0) + entry_offset.0 + sway.0;
        let y = self.select_y.get(index).copied().unwrap_or(0.0) + entry_offset.1 + sway.1;
        blit_rect_with_opacity(
            texture,
            frame,
            self.select_cursor_rect,
            x * gs,
            y * gs,
            gs,
            opacity,
        );
    }
}

/// The first two cells of OpenTaiko's sheet are the back and option buttons;
/// Menu ids -2/-1 select these cells; TJA ids 0..4 begin at Easy.
fn asset_index(course_index: i32) -> Option<usize> {
    (-2..=4)
        .contains(&course_index)
        .then(|| (course_index + 2) as usize)
}

fn select_cursor_entry_offset(
    elapsed_ms: f64,
    animation_in: (f32, f32),
    animation: (f32, f32),
) -> (f32, f32) {
    let counter = (elapsed_ms.max(0.0) / 4.0).min(170.0) as f32;
    let offset = (counter * std::f32::consts::PI / 170.0).cos() + 1.0;
    (-offset * animation_in.0, -offset * animation.1)
}

fn load_transition_script(path: &std::path::Path) -> Option<LuaScript> {
    if !path.is_file() {
        return None;
    }
    match LuaScript::load(path) {
        Ok(script) => Some(script),
        Err(error) => {
            eprintln!("tja-skin difficulty Lua script {}: {error}", path.display());
            None
        }
    }
}

fn blit_rect(
    texture: &Texture,
    frame: &mut Frame,
    rect: (u32, u32, u32, u32),
    x: f32,
    y: f32,
    scale: f32,
) {
    blit_rect_with_opacity(texture, frame, rect, x, y, scale, 1.0);
}

/// OpenTaiko's `Difficulty_Bar.color4 = new Color4(0.5, 0.5, 0.5, 1)` for
/// courses without a chart.
const GRAYED_COURSE_TINT: u32 = 0xFF80_8080;

/// OpenTaiko's `Difficulty_Star.color4 = new Color4(1, 0.2, 0.2, 1)` for the
/// star slots 11..13.
const RED_STAR_TINT: u32 = 0xFFFF_3333;

fn blit_rect_tinted(
    texture: &Texture,
    frame: &mut Frame,
    rect: (u32, u32, u32, u32),
    x: f32,
    y: f32,
    scale: f32,
    tint: u32,
) {
    let sx = (rect.0 as usize).min(texture.width);
    let sy = (rect.1 as usize).min(texture.height);
    let sw = (rect.2 as usize).min(texture.width.saturating_sub(sx));
    let sh = (rect.3 as usize).min(texture.height.saturating_sub(sy));
    if sw == 0 || sh == 0 {
        return;
    }
    texture.blit_tinted(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
        tint,
    );
}

fn blit_rect_with_opacity(
    texture: &Texture,
    frame: &mut Frame,
    rect: (u32, u32, u32, u32),
    x: f32,
    y: f32,
    scale: f32,
    opacity: f32,
) {
    let sx = (rect.0 as usize).min(texture.width);
    let sy = (rect.1 as usize).min(texture.height);
    let sw = (rect.2 as usize).min(texture.width.saturating_sub(sx));
    let sh = (rect.3 as usize).min(texture.height.saturating_sub(sy));
    if sw == 0 || sh == 0 {
        return;
    }
    texture.blit_with_opacity(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
        opacity,
    );
}

pub const DIFFICULTY_ENTRY_START_MS: f64 = 1255.0;
pub const DIFFICULTY_CARD_ENTRY_COMPLETE_MS: f64 = DIFFICULTY_ENTRY_START_MS + 680.0;

pub fn difficulty_panel_opacity(elapsed_ms: f64) -> f32 {
    ((elapsed_ms - DIFFICULTY_ENTRY_START_MS).floor() / 255.0).clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests;
