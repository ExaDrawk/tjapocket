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
use crate::fonts::SkinFonts;
use crate::lua::{LuaDrawCommand, LuaScript};
use crate::nameplate::NameplateSkin;
use crate::numbers;
use crate::select::{
    genre_index, SelectionHud, CUSTOM_CHARTS_BACKGROUND_COLOR, CUSTOM_CHARTS_BACKGROUND_TYPE,
    CUSTOM_CHARTS_BAR_COLOR,
};
use crate::texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DifficultyBar {
    pub index: i32,
    pub level: i32,
}

pub struct DifficultySkin {
    background: Texture,
    nameplate_skin: Option<NameplateSkin>,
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
    title_font: Option<GlyphFont>,
    title_pos: (f32, f32),
    subtitle_pos: (f32, f32),
    title_font_size: f32,
    subtitle_font_size: f32,
    bar_x: Vec<f32>,
    bar_y: Vec<f32>,
    bar_rects: Vec<(u32, u32, u32, u32)>,
    star_x: Vec<f32>,
    star_y: Vec<f32>,
    star_interval: (f32, f32),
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
    difficulty_back_pos: (f32, f32),
    transition_durations_ms: [f64; 2],
    transition_to_extra: Option<LuaScript>,
    transition_to_ex: Option<LuaScript>,
    transition: Option<TransitionDirection>,
    transition_clock: Option<TransitionClock>,
    /// Reused for the update/draw command phases while a skin transition runs.
    transition_commands: Vec<LuaDrawCommand>,
    transition_cache: HashMap<String, Texture>,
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

impl DifficultySkin {
    /// Reuse the song's OpenTaiko genre backdrop on the difficulty sheet.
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
            background: Texture::solid(4, 4, 0xFF10_1010),
            nameplate_skin: None,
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
            difficulty_number: None,
            difficulty_star: None,
            title_font: None,
            title_pos: (960.0, 210.0),
            subtitle_pos: (960.0, 270.0),
            title_font_size: 33.0,
            subtitle_font_size: 20.0,
            bar_x: Vec::new(),
            bar_y: Vec::new(),
            bar_rects: Vec::new(),
            star_x: Vec::new(),
            star_y: Vec::new(),
            star_interval: (15.0, 0.0),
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
            difficulty_back_pos: (960.0, 435.0),
            transition_durations_ms: [150.0, 150.0],
            transition_to_extra: None,
            transition_to_ex: None,
            transition: None,
            transition_clock: None,
            transition_commands: Vec::new(),
            transition_cache: HashMap::new(),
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

        Ok(Self {
            background: texture::from_file(&base.join("Background.png"))
                .map_err(|error| error.to_string())?,
            nameplate_skin: Some(NameplateSkin::load(dir, &config)),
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
            difficulty_number: optional(
                base.join("Difficulty_Select/Difficulty_Number.png"),
                "number",
            ),
            difficulty_star: optional(base.join("Difficulty_Select/Difficulty_Star.png"), "star"),
            title_font,
            title_pos: point("SongSelect_Difficulty_Select_Title", (960.0, 210.0)),
            subtitle_pos: point("SongSelect_Difficulty_Select_SubTitle", (960.0, 270.0)),
            // GlyphFont's Japanese glyphs occupy less of their em box than
            // OpenTaiko's FreeType texture rendered at font size 30.
            title_font_size: font_size("SongSelect_MusicName_Scale", 33.0) * (4.0 / 3.0),
            subtitle_font_size: font_size("SongSelect_Subtitle_Scale", 20.0),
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
            difficulty_back_pos: point("SongSelect_Difficulty_Back", (960.0, 435.0)),
            transition_durations_ms: [transition_duration(0), transition_duration(1)],
            transition_to_extra,
            transition_to_ex,
            transition: None,
            transition_clock: None,
            transition_commands: Vec::new(),
            transition_cache: HashMap::new(),
        })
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
        let enter_elapsed_ms =
            transition_elapsed_ms.clamp(0.0, DIFFICULTY_CARD_ENTRY_COMPLETE_MS) as f32;
        let enter_counter = enter_elapsed_ms / 4.0;
        let enter_alpha = ((enter_counter - 80.0) * 2.84 / 255.0).clamp(0.0, 1.0);
        let enter_offset_y = -((enter_counter / 170.0 * std::f32::consts::PI).cos() + 1.0)
            * self.select_bar_animation_in.1;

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

        draw_tiled(
            {
                self.load_genre_background(self.background_type);
                &self.genre_backgrounds
            },
            frame,
            gs,
            self.background_type,
            0.0,
            1.0,
            self.background_color,
        );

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

        // CActSelect難易度選択画面 always paints the first two cells of
        // Difficulty_Bar.png before the course cards: back and play options.
        // They are independent of the selected course and must remain visible
        // even when the caller only supplies playable course bars.
        for index in 0..2 {
            let Some(&x) = self.bar_x.get(index) else {
                continue;
            };
            let y = self.bar_y.get(index).copied().unwrap_or(405.0);
            let rect = self.bar_rects.get(index).copied().unwrap_or((
                0,
                0,
                self.difficulty_bar
                    .as_ref()
                    .map(|texture| texture.width as u32)
                    .unwrap_or_default(),
                self.difficulty_bar
                    .as_ref()
                    .map(|texture| texture.height as u32)
                    .unwrap_or_default(),
            ));
            if let Some(texture) = &self.difficulty_bar {
                blit_rect(texture, frame, rect, x * gs, y * gs, gs);
            }
        }

        if let Some(bar) = bars.get(cursor) {
            if let Some(index) = asset_index(bar.index) {
                self.draw_selection_back(frame, gs, index, enter_offset_y, enter_alpha);
            }
        }

        for bar in bars {
            let Some(index) = asset_index(bar.index) else {
                continue;
            };
            self.draw_difficulty_bar(frame, gs, index, bar.level);
        }

        self.draw_title_text(frame, gs, title, subtitle);

        if let Some(bar) = bars.get(cursor) {
            if let Some(index) = asset_index(bar.index) {
                self.draw_selection_cursor(frame, gs, index, enter_offset_y, enter_alpha);
            }
        }

        let selected_score = bars.get(cursor).map(|bar| (bar.index.max(0) as usize, 0));
        self.selection_hud.draw(
            frame,
            gs,
            selected_score.map_or(1, |(course, _)| course),
            selected_score,
        );
        if let Some(nameplate) = self.nameplate_skin.as_mut() {
            nameplate.draw(frame, gs, 54.0, 922.0, self.title_font.as_mut());
        }

        self.draw_transition(frame, gs, transition_elapsed_ms);
    }

    /// Draw the text and animated difficulty cursor over the still-visible
    /// song-select frame during OpenTaiko's first 680 ms of the transition.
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
        let elapsed_ms = transition_elapsed_ms.clamp(0.0, DIFFICULTY_CARD_ENTRY_COMPLETE_MS) as f32;
        let enter_counter = elapsed_ms / 4.0;
        let opacity = ((enter_counter - 80.0) * 2.84 / 255.0).clamp(0.0, 1.0);
        let offset_y = -((enter_counter / 170.0 * std::f32::consts::PI).cos() + 1.0)
            * self.select_bar_animation_in.1;

        self.draw_title_text(frame, gs, title, subtitle);
        if let Some(bar) = bars.get(cursor) {
            if let Some(index) = asset_index(bar.index) {
                self.draw_selection_back(frame, gs, index, offset_y, opacity);
                self.draw_selection_cursor(frame, gs, index, offset_y, opacity);
            }
        }
    }

    fn draw_title_text(&mut self, frame: &mut Frame, gs: f32, title: &str, subtitle: &str) {
        let Some(font) = self.title_font.as_mut() else {
            return;
        };
        let title_size = self.title_font_size * gs;
        numbers::draw_outlined_text(
            font,
            frame,
            title,
            self.title_pos.0 * gs,
            self.title_pos.1 * gs - font.line_height(title_size) / 2.0,
            title_size,
            0xFFFFFFFF,
            0xFF202020,
            2.0 * gs,
        );
        if !subtitle.is_empty() {
            let subtitle_size = self.subtitle_font_size * gs;
            numbers::draw_outlined_text(
                font,
                frame,
                subtitle,
                self.subtitle_pos.0 * gs,
                self.subtitle_pos.1 * gs - font.line_height(subtitle_size) / 2.0,
                subtitle_size,
                0xFFFFFFFF,
                0xFF202020,
                1.5 * gs,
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

    fn draw_difficulty_bar(&self, frame: &mut Frame, gs: f32, index: usize, level: i32) {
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
        blit_rect(texture, frame, rect, x * gs, y * gs, gs);

        let number_index = index.saturating_sub(2).min(4);
        if let Some(number) = &self.difficulty_number {
            self.draw_level(number, frame, gs, number_index, level);
        }
        if let Some(star) = &self.difficulty_star {
            let x = self.star_x.get(number_index).copied().unwrap_or(0.0);
            let y = self.star_y.get(number_index).copied().unwrap_or(0.0);
            for star_index in 0..level.clamp(0, 10) {
                star.blit(
                    frame,
                    0,
                    0,
                    star.width,
                    star.height,
                    (x + star_index as f32 * self.star_interval.0) * gs,
                    (y + star_index as f32 * self.star_interval.1) * gs,
                    star.width as f32 * gs,
                    star.height as f32 * gs,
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
        }
    }

    fn draw_selection_back(
        &self,
        frame: &mut Frame,
        gs: f32,
        index: usize,
        enter_offset_y: f32,
        opacity: f32,
    ) {
        let Some(texture) = &self.difficulty_select_bar else {
            return;
        };
        let x = self.select_back_x.get(index).copied().unwrap_or(0.0);
        let y = self.select_back_y.get(index).copied().unwrap_or(0.0) + enter_offset_y;
        let back = if index >= 2 {
            self.select_back_rects[0]
        } else {
            self.select_back_rects[1]
        };
        blit_rect_with_opacity(
            texture,
            frame,
            back,
            x * gs,
            (y + enter_offset_y) * gs,
            gs,
            opacity,
        );
    }

    fn draw_selection_cursor(
        &self,
        frame: &mut Frame,
        gs: f32,
        index: usize,
        enter_offset_y: f32,
        opacity: f32,
    ) {
        let Some(texture) = &self.difficulty_select_bar else {
            return;
        };
        let x = self.select_x.get(index).copied().unwrap_or(0.0);
        let y = self.select_y.get(index).copied().unwrap_or(0.0) + enter_offset_y;
        blit_rect_with_opacity(
            texture,
            frame,
            self.select_cursor_rect,
            x * gs,
            (y + enter_offset_y) * gs,
            gs,
            opacity,
        );
    }
}

/// The first two cells of OpenTaiko's sheet are the back and option buttons;
/// TJA course ids 0..4 begin at the third cell (Easy).
fn asset_index(course_index: i32) -> Option<usize> {
    (0..=4)
        .contains(&course_index)
        .then_some(course_index as usize + 2)
}

fn load_transition_script(path: &std::path::Path) -> Option<LuaScript> {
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

const DIFFICULTY_CARD_ENTRY_COMPLETE_MS: f64 = 1935.0;

#[cfg(test)]
mod tests {
    use super::{DifficultyBar, DifficultySkin};
    use tja_render::{Frame, Texture};

    #[test]
    fn difficulty_bar_keeps_course_and_level() {
        let bar = DifficultyBar {
            index: 3,
            level: 10,
        };
        assert_eq!(bar.index, 3);
        assert_eq!(bar.level, 10);
    }

    #[test]
    fn two_digit_difficulty_level_matches_opentaiko_digit_order() {
        let digit_colors = (0..10).map(|digit| 0xFF00_0000 | digit).collect();
        let mut skin = DifficultySkin::empty();
        skin.difficulty_number = Some(Texture::from_argb(10, 1, digit_colors));
        skin.number_x = vec![10.0];
        skin.number_y = vec![2.0];
        skin.number_interval = (2.0, 0.0);

        let (width, height) = (24, 5);
        let mut pixels = vec![0; width * height];
        let mut frame = Frame::new(&mut pixels, width, height);
        skin.draw_level(
            skin.difficulty_number.as_ref().unwrap(),
            &mut frame,
            1.0,
            0,
            10,
        );

        assert_eq!(pixels[2 * width + 10], 0xFF00_0001);
        assert_eq!(pixels[2 * width + 12], 0xFF00_0000);
    }

    #[test]
    fn bundled_difficulty_assets_render_course_cards() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut skin = DifficultySkin::load(dir).expect("bundled skin");
        let bars = [
            DifficultyBar { index: 0, level: 3 },
            DifficultyBar { index: 1, level: 5 },
            DifficultyBar { index: 2, level: 7 },
            DifficultyBar {
                index: 3,
                level: 10,
            },
        ];
        let mut pixels = vec![0xFF10_1010; 1920 * 1080];
        {
            let mut frame = tja_render::Frame::new(&mut pixels, 1920, 1080);
            skin.draw(&mut frame, 1.0, "HYPERNOVA", "", &bars, 1, 2_000.0);
        }
        let saturated = pixels
            .iter()
            .filter(|pixel| {
                let red = (**pixel >> 16) & 0xFF;
                let green = (**pixel >> 8) & 0xFF;
                let blue = **pixel & 0xFF;
                let max = red.max(green).max(blue);
                let min = red.min(green).min(blue);
                max > min + 40
            })
            .count();
        assert!(
            saturated > 10_000,
            "difficulty cards were not rendered: {saturated}"
        );

        skin.play_transition(3, 4, 2_000.0);
        let mut frame = tja_render::Frame::new(&mut pixels, 1920, 1080);
        for _ in 0..3 {
            skin.draw(&mut frame, 1.0, "HYPERNOVA", "", &bars, 3, 2_000.0);
        }
        assert!(
            !skin.transition_cache.is_empty(),
            "bundled ExToExtra Lua assets were not resolved"
        );
    }

    #[test]
    fn single_player_difficulty_draw_hides_the_coin_slot_two_player_half() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut skin = DifficultySkin::load(dir).expect("bundled skin");
        skin.nameplate_skin = None;
        let bars = [DifficultyBar { index: 0, level: 5 }];
        let (width, height) = (1920, 1080);
        let render = |skin: &mut DifficultySkin| {
            let mut pixels = vec![0xFF10_1010; width * height];
            let mut frame = Frame::new(&mut pixels, width, height);
            skin.draw(&mut frame, 1.0, "MADA", "", &bars, 0, 2_000.0);
            pixels
        };
        let with_coin = render(&mut skin);
        skin.selection_hud.set_coin_slot(None);
        let without_coin = render(&mut skin);
        assert_ne!(
            with_coin[530 * width + 100],
            without_coin[530 * width + 100]
        );
        assert_eq!(
            with_coin[530 * width + 1800],
            without_coin[530 * width + 1800]
        );
    }

    #[test]
    fn difficulty_lua_transition_duration_is_independent_of_refresh_rate() {
        const SIMPLESTYLE_TRANSITION_DURATION_MS: f64 = 150.0;
        for refresh_rate_hz in [60.0_f64, 90.0, 120.0, 144.0] {
            let mut clock =
                super::TransitionClock::new(1_000.0, SIMPLESTYLE_TRANSITION_DURATION_MS);
            let frame_interval_ms = 1_000.0 / refresh_rate_hz;
            let mut frame = 0_u32;
            while !clock.is_complete() {
                frame += 1;
                clock.advance(1_000.0 + frame as f64 * frame_interval_ms);
                assert!(
                    frame < 100,
                    "transition did not finish at {refresh_rate_hz} Hz"
                );
            }
            assert_eq!(clock.elapsed_ms, SIMPLESTYLE_TRANSITION_DURATION_MS);
            assert_eq!(frame, (refresh_rate_hz * 0.15).ceil() as u32);
        }
    }

    #[test]
    fn difficulty_lua_transition_clock_ignores_duplicate_and_backward_frames() {
        let mut clock = super::TransitionClock::new(100.0, 150.0);
        assert!((clock.advance(120.0) - 0.02).abs() < 0.000_001);
        assert_eq!(clock.advance(120.0), 0.0);
        assert_eq!(clock.advance(110.0), 0.0);
        assert!((clock.advance(135.0) - 0.015).abs() < 0.000_001);
        assert!((clock.advance(1_000.0) - 0.115).abs() < 0.000_001);
        assert!(clock.is_complete());
    }

    #[test]
    fn bundled_open_taiko_transition_duration_comes_from_skin_config() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut skin = DifficultySkin::load(dir).expect("bundled skin");
        assert_eq!(skin.transition_durations_ms, [150.0, 150.0]);
        assert!(skin.genre_backgrounds.iter().all(Option::is_none));
        skin.set_genre("Namco Original");
        assert_eq!(skin.genre_backgrounds.iter().flatten().count(), 1);
    }

    #[test]
    fn bundled_difficulty_title_font_matches_opentaiko_texture_scale() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let skin = DifficultySkin::load(dir).expect("bundled skin");
        assert_eq!(skin.title_font_size, 44.0);
    }

    #[test]
    fn difficulty_transition_reuses_command_buffer_after_warmup() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut skin = DifficultySkin::load(dir).expect("bundled skin");
        skin.play_transition(3, 4, 1_000.0);
        let mut pixels = vec![0; 16];
        let mut storage = None;
        for frame_index in 1..=8 {
            let mut frame = tja_render::Frame::new(&mut pixels, 4, 4);
            skin.draw_transition(&mut frame, 1.0, 1_000.0 + frame_index as f64 * 8.0);
            let current = (
                skin.transition_commands.as_ptr(),
                skin.transition_commands.capacity(),
            );
            if let Some(previous) = storage {
                assert_eq!(current, previous, "transition command buffer reallocated");
            } else {
                storage = Some(current);
            }
        }
    }
}
