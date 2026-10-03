//! Result screen skin: textures + layout values from ResultConfig.ini, drawn
//! per OpenTaiko CStage結果画面 / CActResultParameterPanel (reference commit
//! `56904e4`). Coordinates are in the skin's 1920x1080 space.

#![allow(clippy::items_after_test_module)]

use tja_core::{clear_gauge_threshold, score_rank, PlayResultTja};
use tja_render::font::GlyphFont;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::fonts::SkinFonts;
use crate::lua::{LuaDrawCommand, LuaScript, LuaScriptError};
use crate::nameplate::NameplateSkin;
use crate::numbers;
use crate::texture;

/// Stamp pop easing shared by count_scale/mountain_pop_scale: 1.3 -> 1.0 over
/// 135ms via `1.3 - sin(t / 1.5 deg) * 0.3` (CActResultParameterPanel L550,
/// L805).
fn pop_scale(elapsed: f64, start: f64) -> Option<f32> {
    let t = elapsed - start;
    (t >= 0.0).then(|| {
        if t <= 135.0 {
            1.3 - (t / 1.5).to_radians().sin() as f32 * 0.3
        } else {
            1.0
        }
    })
}

/// Port of CActResultParameterPanel's ctMainCounter/ctゲージアニメ, not a
/// generic count-up. Gauge -> judgment stamps -> score -> rank -> crown.
#[derive(Clone, Copy, Debug)]
pub struct ResultTimeline {
    elapsed: f64,
    gauge_steps: u32,
}

impl ResultTimeline {
    pub fn new(elapsed_ms: f64, gauge: f64) -> Self {
        Self {
            elapsed: if elapsed_ms.is_finite() {
                elapsed_ms.clamp(0.0, 50_000.0).floor()
            } else {
                0.0
            },
            gauge_steps: (gauge.clamp(0.0, 100.0) as u32) / 2,
        }
    }

    pub fn gauge_percent(self) -> f32 {
        (((self.elapsed - 2000.0).max(0.0) / 59.0).floor() as u32).min(self.gauge_steps) as f32
            * 2.0
    }

    pub fn fade_alpha(self) -> f32 {
        let counter = (self.elapsed / 2.0).floor();
        if counter < 200.0 {
            1.0
        } else {
            (((300.0 - counter).max(0.0) * 255.0 / 100.0).floor() / 255.0) as f32
        }
    }

    pub fn counts_start_ms(self) -> f64 {
        3000.0 + self.gauge_steps as f64 * 59.0
    }
    pub fn score_start_ms(self) -> f64 {
        self.counts_start_ms() + 420.0 * 4.0 + 840.0
    }
    pub fn mountain_start_ms(self) -> f64 {
        10275.0 + 66.0 * self.gauge_steps as f64
    }

    pub fn count_scale(self, index: usize) -> Option<f32> {
        pop_scale(self.elapsed, self.counts_start_ms() + index as f64 * 420.0)
    }

    /// Flower / speech-bubble pop after the gauge mountain appears
    /// (CActResultParameterPanel L805/L905: the count-stamp easing anchored at
    /// MountainAppearValue).
    pub fn mountain_pop_scale(self) -> Option<f32> {
        pop_scale(self.elapsed, self.mountain_start_ms())
    }

    pub fn score_scale(self) -> Option<f32> {
        let t = self.elapsed - self.score_start_ms();
        (t >= 0.0).then(|| {
            if t <= 270.0 {
                1.0 + (t / 1.5).to_radians().sin() as f32 * 0.65
            } else if t <= 360.0 {
                1.0 - (t - 270.0).to_radians().sin() as f32 * 0.1
            } else {
                1.0
            }
        })
    }

    /// (scale, opacity) used by ScoreRankEffect/CrownEffect's appearance.
    pub fn badge(self, crown: bool) -> Option<(f32, f32)> {
        let t = self.elapsed - self.score_start_ms() - if crown { 2500.0 } else { 1000.0 };
        (t >= 0.0).then(|| {
            if t <= 180.0 {
                (
                    1.0 + ((t + 90.0) / 1.5).to_radians().sin() as f32 * 1.4,
                    (t / 180.0) as f32,
                )
            } else if t <= 270.0 {
                (0.5 + (t - 180.0).to_radians().sin() as f32 * 0.5, 1.0)
            } else {
                (1.0, 1.0)
            }
        })
    }

    pub fn flash_row(self, crown: bool) -> usize {
        let t = self.elapsed.rem_euclid(3001.0) - if crown { 2000.0 } else { 1500.0 };
        if (0.0..=40.0).contains(&t) || (160.0..=200.0).contains(&t) {
            1
        } else if (40.0..=80.0).contains(&t) || (200.0..=240.0).contains(&t) {
            2
        } else if (80.0..=120.0).contains(&t) || (240.0..=280.0).contains(&t) {
            3
        } else {
            0
        }
    }
}

/// CActResultParameterPanel cherry-blossom constants (reference L1144-1156).
const FLOWER_LOOP_MS: f64 = 1500.0;
const FLOWER_FADE_MS: f64 = 100.0;
const FLOWER_VISIBLE_MS: f64 = 300.0;
const FLOWER_APPEAR_MS: [f64; 5] = [10.0, 30.0, 50.0, 100.0, 190.0];
/// Petal spin speeds in degrees per millisecond: the reference stores
/// `(FlowerTime - appear) / (speed * 360)` turns, i.e. `(t - appear) / speed`
/// degrees (L841, FlowerRotationSpeeds).
const FLOWER_ROTATE_SPEEDS: [f64; 5] = [5.0, 3.0, -6.0, 4.0, -2.0];

/// Plate sparkle blink loop (reference L853-862: 1000ms counter, two groups
/// of three alternating every 500ms, ShinePFade=100ms ramps).
const PLATE_SHINE_LOOP_MS: f64 = 1000.0;
const PLATE_SHINE_FADE_MS: f64 = 100.0;

/// Opacity of rotating petal `appear_ms` at `time_ms` inside the 1500ms loop
/// (CActResultParameterPanel L824-837: 100ms fade-in, 300ms hold, 100ms
/// fade-out).
fn flower_rotate_opacity(time_ms: f64, appear_ms: f64) -> f32 {
    let end_ms = appear_ms + 2.0 * FLOWER_FADE_MS + FLOWER_VISIBLE_MS;
    if !(appear_ms..=end_ms).contains(&time_ms) {
        return 0.0;
    }
    if (appear_ms + FLOWER_FADE_MS..=appear_ms + FLOWER_VISIBLE_MS + FLOWER_FADE_MS)
        .contains(&time_ms)
    {
        return 1.0;
    }
    let gradient = if time_ms >= appear_ms + FLOWER_FADE_MS + FLOWER_VISIBLE_MS {
        FLOWER_FADE_MS - (time_ms - appear_ms - FLOWER_VISIBLE_MS - FLOWER_FADE_MS)
    } else {
        time_ms - appear_ms
    };
    (gradient / FLOWER_FADE_MS) as f32
}

/// Petal rotation angle in degrees at `time_ms` (CActResultParameterPanel
/// L841: turns `(t - appear) / (speed * 360)` scaled by 360).
fn flower_rotate_angle_degrees(time_ms: f64, appear_ms: f64, speed: f64) -> f32 {
    ((time_ms - appear_ms) / speed) as f32
}

/// Speech bubble column from the clear state (CActResultParameterPanel
/// L878-899): all-perfect/full-combo 3, clear 3 at gauge>=100 else 2,
/// failure 1 at gauge>=40 else 0.
fn speech_bubble_column(cleared: bool, all_perfect: bool, full_combo: bool, gauge: f64) -> usize {
    if all_perfect || full_combo || (cleared && gauge >= 100.0) {
        3
    } else if cleared {
        2
    } else {
        usize::from(gauge >= 40.0)
    }
}

/// Pick once per result skin/session, not from the score or every frame.
/// A comparison fixture may replay the reference's recorded choice explicitly.
fn speech_bubble_row(config: &SkinConfig) -> Result<usize, String> {
    if let Some(value) = config.get("TjaPocket_Result_Speech_Row") {
        return value
            .parse::<usize>()
            .ok()
            .filter(|row| *row < 3)
            .ok_or_else(|| "Result speech row must be 0..2".into());
    }
    let random = std::collections::hash_map::RandomState::new();
    Ok((std::hash::BuildHasher::hash_one(&random, 0_u8) % 3) as usize)
}

/// Soul_Text.png carries two rows: norma reached on row 0, below on row 1
/// (HGaugeMethods.tDrawSoulLetter / tNormaCheck).
fn soul_text_row(gauge: f64, norma: f32) -> usize {
    usize::from(gauge < f64::from(norma))
}

/// v0.5.2.1 CActResultParameterPanel: ctSoul starts at full gauge, 0..8 at 33ms.
fn result_soul_frame(
    format: crate::config::SkinFormat,
    elapsed_ms: f64,
    gauge_steps: u32,
) -> usize {
    if format == crate::config::SkinFormat::OpenTaiko05 {
        let start = 2000.0 + f64::from(gauge_steps) * 59.0;
        ((elapsed_ms - start).max(0.0) / 33.0).floor() as usize % 9
    } else {
        (elapsed_ms.max(0.0) / 33.0).floor() as usize % 8
    }
}

fn legacy_soul_column(percent: f32, fire_frame: usize) -> usize {
    if percent >= 100.0 {
        if fire_frame.is_multiple_of(2) {
            2
        } else {
            1
        }
    } else {
        usize::from(percent > 60.0)
    }
}

fn crown_sheet_cell(
    format: crate::config::SkinFormat,
    all_perfect: bool,
    full_combo: bool,
    auto: bool,
) -> (usize, usize) {
    if format == crate::config::SkinFormat::OpenTaiko05 {
        (
            3,
            if all_perfect {
                2
            } else {
                usize::from(full_combo)
            },
        )
    } else {
        (
            4,
            if auto {
                0
            } else if all_perfect {
                3
            } else if full_combo {
                2
            } else {
                1
            },
        )
    }
}

pub struct ResultSkin {
    pub speech_bubble_row: usize,
    format: crate::config::SkinFormat,
    legacy_character: Option<LegacyResultCharacter>,
    fade_tile: Option<Texture>,
    pub background: Texture,
    /// OpenTaiko's 1P result background layer. The Lua result scene draws
    /// this over the neutral gradient before the panel and effects.
    pub background_layer: Option<Texture>,
    /// Clear-state background that fades in after the soul gauge animation.
    pub background_clear_layer: Option<Texture>,
    pub shine: Option<Texture>,
    pub panel: Texture,
    pub header: Option<Texture>,
    /// Count digits: 11 columns x 2 rows (row 0 = small digits).
    pub number: Texture,
    /// Score digits: 10 columns x 1 row.
    pub score_number: Texture,
    pub gauge_base: Option<Texture>,
    pub gauge_fill: Texture,
    pub gauge_fill_rect: (u32, u32, u32, u32),
    pub gauge_frame: Option<Texture>,
    pub gauge_clear_base: Option<Texture>,
    pub gauge_clear: Option<Texture>,
    pub rainbow: Vec<Texture>,
    pub soul_text: Option<Texture>,
    pub soul_fire: Option<Texture>,
    pub difficulty_bar: Option<Texture>,
    pub score_rank_effect: Option<Texture>,
    pub crown_effect: Option<Texture>,
    /// OpenTaiko's result mod icon strip uses this 37x37 Auto badge at the
    /// eighth slot when automatic play is active.
    pub auto_icon: Option<Texture>,
    /// Result nameplate (CStage結果's NamePlate block). Skipped when the skin
    /// ships no NamePlate module textures.
    pub(crate) nameplate: Option<NameplateSkin>,
    /// Cherry-blossom fan above the cleared panel: the top half of
    /// 6_Result/Flower/Flower.png, drawn at 0.6x.
    pub flower: Option<Texture>,
    /// Rotating petals Flower/Rotate_1..5.png looping over 1500ms.
    pub flower_rotate: Vec<Texture>,
    /// Mood bubble sheet: 4 mood columns x 3 random rows.
    pub speech_bubble: Option<Texture>,
    pub values: HashMap<String, String>,
    title_font: Option<GlyphFont>,
    /// The SimpleStyle result background/effect scene is authored as
    /// OpenTaiko Script.lua.  Keep its VM and texture cache separate from the
    /// result panel renderer so the script cannot mutate panel state.
    result_script: Option<LuaScript>,
    script_commands: Vec<LuaDrawCommand>,
    script_textures: HashMap<String, Texture>,
    script_last_ms: Option<f64>,
    script_disabled: bool,
}

use std::collections::HashMap;

struct LegacyResultCharacter {
    frames: [Vec<std::path::PathBuf>; 4],
    cached: Option<(std::path::PathBuf, Texture)>,
}

impl LegacyResultCharacter {
    fn load(root: &std::path::Path) -> Option<Self> {
        let frames = [
            "Result_Donchan_Normal",
            "Result_Donchan_Clear",
            "Result_Donchan_Failed_In",
            "Result_Donchan_Failed",
        ]
        .map(|name| {
            let mut files: Vec<_> = std::fs::read_dir(root.join(name))
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let path = entry.ok()?.path();
                    if path.extension()?.to_str()? != "png" {
                        return None;
                    }
                    let index = path.file_stem()?.to_str()?.parse::<usize>().ok()?;
                    Some((index, path))
                })
                .collect();
            files.sort_by_key(|(index, _)| *index);
            files.into_iter().map(|(_, path)| path).collect::<Vec<_>>()
        });
        if frames.iter().any(Vec::is_empty) {
            return None;
        }
        Some(Self {
            frames,
            cached: None,
        })
    }

    fn frame_at(&self, elapsed: f64, mountain: f64, gauge: f64) -> (usize, usize) {
        if elapsed < mountain {
            return (
                0,
                (elapsed.max(0.0) / 16.0).floor() as usize % self.frames[0].len(),
            );
        }
        let age = (elapsed - mountain).max(0.0);
        if gauge >= 80.0 {
            return (1, (age / 16.0).floor() as usize % self.frames[1].len());
        }
        let entrance = self.frames[2].len().saturating_sub(1) as f64 * 16.0;
        if age < entrance {
            (2, (age / 16.0).floor() as usize)
        } else {
            (
                3,
                ((age - entrance) / 16.0).floor() as usize % self.frames[3].len(),
            )
        }
    }

    fn draw(&mut self, frame: &mut Frame, gs: f32, elapsed: f64, mountain: f64, gauge: f64) {
        let (state, index) = self.frame_at(elapsed, mountain, gauge);
        let path = &self.frames[state][index];
        if self
            .cached
            .as_ref()
            .is_none_or(|(loaded, _)| loaded != path)
        {
            match texture::from_file(path) {
                Ok(texture) => self.cached = Some((path.clone(), texture)),
                Err(error) => {
                    eprintln!("legacy result character: {error}");
                    self.cached = None;
                }
            }
        }
        if let Some((_, texture)) = &self.cached {
            let width = texture.width as f32 * 0.8 * gs;
            let height = texture.height as f32 * 0.8 * gs;
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                202.0 * gs - width / 2.0,
                532.0 * gs - height / 2.0,
                width,
                height,
            );
        }
    }
}

fn load_rainbow(dir: &std::path::Path) -> Vec<Texture> {
    let mut entries = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let index = path.file_stem()?.to_str()?.parse::<usize>().ok()?;
            Some((index, path))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|(index, _)| *index);
    entries
        .into_iter()
        .filter_map(|(_, path)| texture::from_file(&path).ok())
        .collect()
}

/// Execute the result background phases into one persistent command buffer.
/// Drawing each phase before reuse keeps the original Lua order without
/// allocating/concatenating a new command vector on every result frame.
#[allow(clippy::too_many_arguments)]
fn draw_lua_result(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    frame: &mut Frame,
    scale: f32,
    delta_seconds: f32,
) -> Result<(), LuaScriptError> {
    script.init_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.update_into(delta_seconds, commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.draw_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;
    Ok(())
}

impl ResultSkin {
    pub fn skip_animation(&mut self, gauge: f64) {
        if let Some(script) = self.result_script.as_mut() {
            let mut clears = [false; 5];
            clears[0] = gauge >= 80.0;
            let mut gauges = [0.0; 5];
            gauges[0] = gauge as f32;
            let result = (|| {
                script.set_result_context(1, false, &clears, &gauges)?;
                script.init_into(&mut self.script_commands)?;
                script.skip_anime()
            })();
            if let Err(error) = result {
                eprintln!("TjaResultSkip: {error}");
            }
            self.script_last_ms = Some(ResultTimeline::new(0.0, gauge).mountain_start_ms());
        }
    }
    pub fn load(dir: &std::path::Path) -> Result<ResultSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/6_Result");
        let title_font = SkinFonts::load(dir, &config).main;
        let nameplate = (dir.join("Modules/NamePlate/Textures/Base.png").is_file()
            || dir.join("Graphics/NamePlate.png").is_file())
        .then(|| NameplateSkin::load(dir, &config));
        let result_script = if base.join("Script.lua").is_file() {
            match LuaScript::load(&base.join("Script.lua")) {
                Ok(script) => Some(script),
                Err(error) => {
                    eprintln!("tja-skin result Lua script: {error}");
                    None
                }
            }
        } else {
            None
        };
        Ok(ResultSkin {
            speech_bubble_row: speech_bubble_row(&config)?,
            format: config.format(),
            legacy_character: (config.format() == crate::config::SkinFormat::OpenTaiko05)
                .then(|| LegacyResultCharacter::load(&base))
                .flatten(),
            fade_tile: texture::from_file(&dir.join("Graphics/Tile_Black.png")).ok(),
            background: texture::from_file(&base.join("Background.png"))
                .map_err(|e| e.to_string())?,
            background_layer: texture::from_file(&base.join("Background_0.png")).ok(),
            background_clear_layer: texture::from_file(&base.join("Background_1.png")).ok(),
            shine: texture::from_file(&base.join("Shine.png")).ok(),
            panel: texture::from_file(&base.join("Panel.png")).map_err(|e| e.to_string())?,
            header: texture::from_file(&base.join("Header.png")).ok(),
            number: texture::from_file(&base.join("Number.png")).map_err(|e| e.to_string())?,
            score_number: texture::from_file(&base.join("Score_Number.png"))
                .map_err(|e| e.to_string())?,
            gauge_base: texture::from_file(&base.join("Gauge_Base.png")).ok(),
            gauge_fill: texture::from_file(&base.join("Gauge.png")).map_err(|e| e.to_string())?,
            gauge_fill_rect: config.rect4("Result_Gauge_Rect", (0, 0, 730, 54)),
            gauge_frame: texture::from_file(&base.join("Gauge_Frame.png")).ok(),
            gauge_clear_base: texture::from_file(&base.join("Gauge_Clear_Base.png")).ok(),
            gauge_clear: texture::from_file(&base.join("Gauge_Clear.png")).ok(),
            rainbow: load_rainbow(&base.join("Rainbow")),
            soul_text: texture::from_file(&config.result_asset_path(dir, "Soul_Text.png")).ok(),
            soul_fire: texture::from_file(&base.join("Result_Soul_Fire.png")).ok(),
            difficulty_bar: texture::from_file(&base.join("DifficultyBar.png")).ok(),
            score_rank_effect: texture::from_file(&base.join("ScoreRankEffect.png")).ok(),
            crown_effect: texture::from_file(&config.result_asset_path(dir, "CrownEffect.png"))
                .ok(),
            auto_icon: texture::from_file(&dir.join("Graphics/5_Game/21_ModIcons/Auto.png")).ok(),
            nameplate,
            flower: texture::from_file(&base.join("Flower/Flower.png")).ok(),
            flower_rotate: (1..=5)
                .filter_map(|index| {
                    texture::from_file(&base.join(format!("Flower/Rotate_{index}.png"))).ok()
                })
                .collect(),
            speech_bubble: texture::from_file(&base.join("Speech_Bubble.png")).ok(),
            values: config.values_snapshot(),
            title_font,
            result_script,
            script_commands: Vec::new(),
            script_textures: HashMap::new(),
            script_last_ms: None,
            script_disabled: false,
        })
    }

    fn draw_script_background(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        elapsed_ms: f64,
    ) -> bool {
        if self.script_disabled {
            return false;
        }
        let Some(script) = self.result_script.as_mut() else {
            return false;
        };

        let mut clears = [false; 5];
        clears[0] = result.cleared;
        let mut gauges = [0.0_f32; 5];
        gauges[0] = result.gauge as f32;
        let delta_time = self
            .script_last_ms
            .map(|previous| ((elapsed_ms - previous).max(0.0) / 1000.0) as f32)
            .unwrap_or((elapsed_ms.max(0.0) / 1000.0) as f32);
        let draw_result = (|| {
            script.set_result_context(1, false, &clears, &gauges)?;
            draw_lua_result(
                script,
                &mut self.script_commands,
                &mut self.script_textures,
                frame,
                gs,
                delta_time,
            )
        })();
        match draw_result {
            Ok(()) => {
                self.script_last_ms = Some(elapsed_ms);
                true
            }
            Err(error) => {
                eprintln!("tja-skin result Lua draw: {error}");
                self.script_disabled = true;
                false
            }
        }
    }

    fn pos(&self, key: &str, player: usize) -> (f32, f32) {
        let x = self
            .values
            .get(&format!("{key}_X"))
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0);
        let y = self
            .values
            .get(&format!("{key}_Y"))
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0);
        (x, y)
    }

    fn interval(&self, key: &str) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    fn scalar(&self, key: &str, default: f32) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    }

    /// Comma list as f32s, skipping unparsable entries (SimpleStyle per-player
    /// arrays like Result_PlateShine_1P_X).
    fn list(&self, key: &str) -> Vec<f32> {
        self.values
            .get(key)
            .map(|value| {
                value
                    .split(',')
                    .filter_map(|item| item.trim().parse::<f32>().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// [`Self::list`] with the SimpleStyle 1080p fallback for skins whose
    /// config omits the key entirely.
    fn shine_list(&self, key: &str, fallback: [f32; 6]) -> Vec<f32> {
        let list = self.list(key);
        if list.is_empty() {
            fallback.to_vec()
        } else {
            list
        }
    }

    /// Draw the whole result screen into `frame` (already scaled to buffer).
    /// `gs` = global skin-space → buffer scale.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        title: &str,
        course_index: i32,
        course_level: i32,
        elapsed_ms: f64,
        auto_play: bool,
    ) {
        let timeline = ResultTimeline::new(elapsed_ms, result.gauge);
        let p = 0usize; // 1P

        // background + panel + header
        let scripted_background = self.draw_script_background(frame, gs, result, elapsed_ms);
        if !scripted_background {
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
            let result_background = if result.cleared {
                self.background_clear_layer
                    .as_ref()
                    .or(self.background_layer.as_ref())
            } else {
                self.background_layer.as_ref()
            };
            if let Some(background) = result_background {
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
            if result.cleared {
                if let Some(shine) = &self.shine {
                    let shine_time = elapsed_ms.rem_euclid(1000.0);
                    let quadrant = shine_time.rem_euclid(500.0);
                    // CSkin.cs Result_Shine_* (720p space). The bundled
                    // SimpleStyle ships no shine keys, so the 1080p fallbacks
                    // keep its layout; skins like Nijiiro restate the 720p
                    // defaults, and a zero size hides that shine like the
                    // original's zero-width blit.
                    let shine_x = self.shine_list(
                        "Result_Shine_1P_X",
                        [1327.0, 1882.0, 1087.0, 1335.0, 1737.0, 1710.0],
                    );
                    let shine_y = self.shine_list(
                        "Result_Shine_1P_Y",
                        [975.0, 607.0, 967.0, 630.0, 303.0, 877.0],
                    );
                    let shine_sizes =
                        self.shine_list("Result_Shine_Size", [0.44, 0.60, 0.40, 0.15, 0.35, 0.60]);
                    for i in 0..shine_x.len().min(shine_y.len()).min(shine_sizes.len()) {
                        if shine_sizes[i] <= 0.0 {
                            continue;
                        }
                        let active =
                            (i < 2 && shine_time < 500.0) || (i >= 2 && shine_time >= 500.0);
                        if !active {
                            continue;
                        }
                        let opacity: f32 = if (100.0..=400.0).contains(&quadrant) {
                            1.0
                        } else {
                            (quadrant.min(500.0 - quadrant) / 100.0).clamp(0.0, 1.0) as f32
                        };
                        let size = shine_sizes[i];
                        let width = shine.width as f32 * size * gs;
                        let height = shine.height as f32 * size * gs;
                        shine.blit_with_opacity(
                            frame,
                            0,
                            0,
                            shine.width,
                            shine.height,
                            (shine_x[i] * gs) - width / 2.0,
                            (shine_y[i] * gs) - height / 2.0,
                            width,
                            height,
                            opacity,
                        );
                    }
                }
            }
        }
        self.panel.blit(
            frame,
            0,
            0,
            self.panel.width,
            self.panel.height,
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
        );
        if let Some(header) = &self.header {
            header.blit(
                frame,
                0,
                0,
                header.width,
                header.height,
                0.0,
                0.0,
                header.width as f32 * gs,
                header.height as f32 * gs,
            );
        }

        // CActResultSongBar: title at the configured centre anchor with the
        // same bounded size used by OpenTaiko for long song names.
        let title_base_size = self.scalar("Result_MusicName_FontSize", 25.0) * gs;
        let title_max_width = self.scalar("Result_MusicName_MaxSize", 660.0) * gs;
        let title_x = self.scalar("Result_MusicName_X", 640.0) * gs;
        let title_y = self.scalar("Result_MusicName_Y", 30.0) * gs;
        if let Some(font) = self.title_font.as_mut() {
            let measured = font.measure_text(title, title_base_size);
            let size = if measured > title_max_width && measured > 0.0 {
                (title_base_size * title_max_width / measured).max(1.0)
            } else {
                title_base_size
            };
            numbers::draw_outlined_text(
                font,
                frame,
                title,
                title_x,
                title_y,
                size,
                0xFFFFFFFF,
                0xFF000000,
                2.0 * gs,
            );
        }

        // difficulty bar
        if let Some(bar) = &self.difficulty_bar {
            let (bx, by) = self.pos("Result_DifficultyBar", p);
            let dims: Vec<f32> = self
                .values
                .get("Result_DifficultyBar_Size")
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse::<f32>().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default();
            let source_w = dims.first().copied().unwrap_or(277.0);
            let source_h_f = dims.get(1).copied().unwrap_or(81.0);
            let dw = source_w * gs;
            let dh = source_h_f * gs;
            let source_y = (course_index.clamp(0, 4) as f32 * source_h_f).round() as usize;
            let source_h = (source_h_f.round() as usize).min(bar.height.saturating_sub(source_y));
            if source_h > 0 {
                bar.blit(
                    frame,
                    0,
                    source_y,
                    bar.width,
                    source_h,
                    bx * gs,
                    by * gs,
                    dw,
                    dh,
                );
            }
        }

        // CActResultParameterPanel draws the frame first, then HGaugeMethods
        // supplies base/fill layers after its 2000ms gauge-animation gate.
        let (gx, gy) = self.pos("Result_Gauge", p);
        let (base_x, base_y) = (self.gauge_base_x(p), self.gauge_base_y(p));
        let (rx, ry, rw, rh) = self.gauge_fill_rect;
        let percent = timeline.gauge_percent();
        if let Some(border) = &self.gauge_frame {
            border.blit(
                frame,
                0,
                0,
                border.width,
                border.height,
                base_x * gs,
                base_y * gs,
                border.width as f32 * gs,
                border.height as f32 * gs,
            );
        }
        let norma = clear_gauge_threshold(course_index, course_level) as f32;
        let clear_start = (rw as f32 * ((norma - 2.0).max(0.0) / 100.0))
            .round()
            .clamp(0.0, rw as f32) as usize;
        let fill_w = ((percent / 2.0).floor() * (rw as f32 / 50.0))
            .round()
            .clamp(0.0, rw as f32) as usize;

        if let Some(base) = &self.gauge_base {
            base.blit(
                frame,
                rx as usize,
                ry as usize,
                rw as usize,
                rh as usize,
                base_x * gs,
                base_y * gs,
                rw as f32 * gs,
                rh as f32 * gs,
            );
        }
        if result.cleared {
            if let Some(base) = &self.gauge_clear_base {
                if clear_start < rw as usize {
                    let width = rw as usize - clear_start;
                    base.blit(
                        frame,
                        rx as usize + clear_start,
                        ry as usize,
                        width,
                        rh as usize,
                        (base_x + clear_start as f32) * gs,
                        base_y * gs,
                        width as f32 * gs,
                        rh as f32 * gs,
                    );
                }
            }
        }

        let normal_width = if result.cleared {
            fill_w.min(clear_start)
        } else {
            fill_w
        };
        if normal_width > 0 {
            self.gauge_fill.blit(
                frame,
                rx as usize,
                ry as usize,
                normal_width,
                rh as usize,
                gx * gs,
                gy * gs,
                normal_width as f32 * gs,
                rh as f32 * gs,
            );
        }
        if result.cleared && fill_w > clear_start {
            if let Some(clear_texture) = &self.gauge_clear {
                let width = fill_w - clear_start;
                clear_texture.blit(
                    frame,
                    rx as usize + clear_start,
                    ry as usize,
                    width,
                    rh as usize,
                    (gx + clear_start as f32) * gs,
                    gy * gs,
                    width as f32 * gs,
                    rh as f32 * gs,
                );
            }
        }

        // A full normal gauge switches to the animated Rainbow sheet.
        if percent >= 100.0 && !self.rainbow.is_empty() {
            let index = ((elapsed_ms.max(0.0) / 33.0).floor() as usize) % self.rainbow.len();
            let (rainbow_x, rainbow_y) = self.pos("Result_Gauge_Rainbow", p);
            let texture = &self.rainbow[index];
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                rainbow_x * gs,
                rainbow_y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        }

        // Clear text, soul flame and soul mark use the dedicated result
        // positions from ResultConfig.ini. OpenTaiko center-anchors the soul
        // sprites while the clear text is top-left anchored.
        if result.cleared {
            let (tx, ty) = self.pos("Result_Gauge_ClearText", p);
            let rect = self.rect("Result_Gauge_ClearText_Clear_Rect", (42, 35, 42, 20));
            blit_rect_scaled(&self.gauge_fill, frame, rect, tx * gs, ty * gs, gs);

            if percent >= 100.0 {
                if let Some(texture) = &self.soul_fire {
                    let cell_w = (texture.width / 8).max(1);
                    let fire_frame =
                        result_soul_frame(self.format, elapsed_ms, timeline.gauge_steps);
                    let (fx, fy) = self.pos("Result_Soul_Fire", p);
                    texture.blit(
                        frame,
                        fire_frame * cell_w,
                        0,
                        cell_w,
                        texture.height,
                        (fx - cell_w as f32 / 2.0) * gs,
                        (fy - texture.height as f32 / 2.0) * gs,
                        cell_w as f32 * gs,
                        texture.height as f32 * gs,
                    );
                }
            }
            if let Some(texture) = &self.soul_text {
                let (sx, sy) = self.pos("Result_Soul_Text", p);
                let legacy = self.format == crate::config::SkinFormat::OpenTaiko05;
                let (source_x, source_y, cell_w, cell_h) = if legacy {
                    let column = legacy_soul_column(
                        percent,
                        result_soul_frame(self.format, elapsed_ms, timeline.gauge_steps),
                    );
                    (
                        column * (texture.width / 3),
                        0,
                        texture.width / 3,
                        texture.height,
                    )
                } else {
                    let cell_h = (texture.height / 2).max(1);
                    (
                        0,
                        soul_text_row(result.gauge, norma) * cell_h,
                        texture.width,
                        cell_h,
                    )
                };
                texture.blit(
                    frame,
                    source_x,
                    source_y,
                    cell_w,
                    cell_h,
                    (sx - cell_w as f32 / 2.0) * gs,
                    (sy - cell_h as f32 / 2.0) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs,
                );
            }
        }

        // score digits (Result_Score_Number: 10 columns). OpenTaiko uses the
        // configured y as the top edge of each cell.
        let score_interval = self.interval("Result_Score_Number_Interval");
        let score_cell = self.score_number.width as f32 / 10.0;
        let score_h = self.score_number.height as f32;
        if let Some(scale) = timeline.score_scale() {
            self.draw_number_right(
                frame,
                &self.score_number,
                result.score,
                10,
                self.pos("Result_Score", p).0 * gs,
                self.pos("Result_Score", p).1 * gs,
                score_interval * gs,
                score_cell * gs,
                score_h * gs,
                0,
                scale,
            );
        }

        // judgement counts (Result_Number: 11 columns x 2 rows, small row 0)
        let num_cell_w = self.number.width as f32 / 11.0;
        let num_cell_h = self.number.height as f32 / 2.0;
        let count_interval = self.interval("Result_Number_Interval");
        let rows: [(&str, i64); 5] = [
            ("Result_Perfect", result.perfect),
            ("Result_Good", result.good),
            ("Result_Miss", result.bad),
            ("Result_Roll", result.roll_hits),
            ("Result_MaxCombo", result.max_combo),
        ];
        for (index, (key, value)) in rows.into_iter().enumerate() {
            let Some(scale) = timeline.count_scale(index) else {
                continue;
            };
            let (cx, cy) = self.pos(key, p);
            self.draw_count_digits(
                frame,
                value,
                cx * gs,
                cy * gs,
                count_interval * gs,
                num_cell_w * gs,
                num_cell_h * gs,
                scale,
            );
        }

        if let Some(character) = &mut self.legacy_character {
            character.draw(
                frame,
                gs,
                elapsed_ms,
                timeline.mountain_start_ms(),
                result.gauge,
            );
        }
        // CActResultParameterPanel mountain block (reference L796-960): once
        // the gauge mountain appears, cleared runs add the cherry-blossom
        // fan, its rotating petals and the panel sparkles; the mood bubble
        // shows for every run regardless of the clear state.
        if let Some(pop) = timeline.mountain_pop_scale() {
            let flower_time = elapsed_ms.rem_euclid(FLOWER_LOOP_MS);
            if result.cleared {
                if let Some(texture) = &self.flower {
                    let scale = 0.6 * pop;
                    let cell_h = (texture.height / 2).max(1);
                    let (fx, fy) = self.pos("Result_Flower", p);
                    let dw = texture.width as f32 * scale * gs;
                    let dh = cell_h as f32 * scale * gs;
                    texture.blit(
                        frame,
                        0,
                        0,
                        texture.width,
                        cell_h,
                        fx * gs - dw / 2.0,
                        fy * gs - dh / 2.0,
                        dw,
                        dh,
                    );
                }
                let rotate_x = self.list(&format!("Result_Flower_Rotate_{}P_X", p + 1));
                let rotate_y = self.list(&format!("Result_Flower_Rotate_{}P_Y", p + 1));
                for (i, texture) in self.flower_rotate.iter().enumerate() {
                    let Some(&appear) = FLOWER_APPEAR_MS.get(i) else {
                        break;
                    };
                    let (Some(sx), Some(sy)) = (rotate_x.get(i), rotate_y.get(i)) else {
                        continue;
                    };
                    let opacity = flower_rotate_opacity(flower_time, appear);
                    if opacity <= 0.0 {
                        continue;
                    }
                    let angle =
                        flower_rotate_angle_degrees(flower_time, appear, FLOWER_ROTATE_SPEEDS[i]);
                    texture.blit_rotated_with_opacity_and_tint(
                        frame,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        sx * gs,
                        sy * gs,
                        texture.width as f32 * 0.6 * gs,
                        texture.height as f32 * 0.6 * gs,
                        angle,
                        opacity,
                        None,
                    );
                }
                if let Some(shine) = &self.shine {
                    let plate_x = self.list(&format!("Result_PlateShine_{}P_X", p + 1));
                    let plate_y = self.list(&format!("Result_PlateShine_{}P_Y", p + 1));
                    let count = self.scalar("Result_PlateShine_Count", 6.0).max(0.0) as usize;
                    let shine_time = elapsed_ms.rem_euclid(PLATE_SHINE_LOOP_MS);
                    let quadrant = shine_time.rem_euclid(500.0);
                    let points = plate_x.len().min(plate_y.len()).min(count);
                    for i in 0..points {
                        // First three sparkle while ShineTime < 500, the rest
                        // during the second half (reference L857).
                        let visible = if i < 3 {
                            shine_time < 500.0
                        } else {
                            shine_time >= 500.0
                        };
                        if !visible {
                            continue;
                        }
                        let opacity = if (PLATE_SHINE_FADE_MS..=500.0 - PLATE_SHINE_FADE_MS)
                            .contains(&quadrant)
                        {
                            1.0
                        } else {
                            (quadrant.min(500.0 - quadrant) / PLATE_SHINE_FADE_MS).clamp(0.0, 1.0)
                                as f32
                        };
                        let dw = shine.width as f32 * 0.15 * gs;
                        let dh = shine.height as f32 * 0.15 * gs;
                        shine.blit_with_opacity(
                            frame,
                            0,
                            0,
                            shine.width,
                            shine.height,
                            plate_x[i] * gs - dw / 2.0,
                            plate_y[i] * gs - dh / 2.0,
                            dw,
                            dh,
                            opacity,
                        );
                    }
                }
            }
            if let Some(texture) = &self.speech_bubble {
                let mood = speech_bubble_column(
                    result.cleared,
                    result.all_perfect,
                    result.full_combo,
                    result.gauge,
                );
                let row = self.speech_bubble_row;
                let cell_w = (texture.width / 4).max(1);
                let cell_h = (texture.height / 3).max(1);
                let (bx, by) = self.pos("Result_Speech_Bubble", p);
                let scale = 0.9 * pop;
                let dw = cell_w as f32 * scale * gs;
                let dh = cell_h as f32 * scale * gs;
                texture.blit(
                    frame,
                    mood * cell_w,
                    row * cell_h,
                    cell_w,
                    cell_h,
                    bx * gs - dw / 2.0,
                    by * gs - dh / 2.0,
                    dw,
                    dh,
                );
            }
        }

        // Source rank is score-based, not inferred from accuracy or a crown.
        let rank = score_rank(result.score);
        if let (Some(texture), Some((scale, alpha))) =
            (&self.score_rank_effect, timeline.badge(false))
        {
            if rank >= 0 {
                self.draw_badge(
                    frame,
                    texture,
                    7,
                    rank as usize,
                    timeline.flash_row(false),
                    self.pos("Result_ScoreRankEffect", p),
                    gs,
                    scale,
                    alpha,
                );
            }
        }
        if let (Some(texture), Some((scale, alpha))) = (&self.crown_effect, timeline.badge(true)) {
            if result.cleared {
                let (columns, column) = crown_sheet_cell(
                    self.format,
                    result.all_perfect,
                    result.full_combo,
                    auto_play,
                );
                self.draw_badge(
                    frame,
                    texture,
                    columns,
                    column,
                    timeline.flash_row(true),
                    self.pos("Result_CrownEffect", p),
                    gs,
                    scale,
                    alpha,
                );
            }
        }
        // CStage結果's NamePlate block (L1337): the plate base first, then
        // CActResultModIcons on top of it, all before the FIFO fade.  Skipped
        // entirely when the skin has no NamePlate module textures.
        if let Some(nameplate) = self.nameplate.as_ref() {
            let (nx, ny) = self.pos("Result_NamePlate", p);
            nameplate.draw(frame, gs, nx, ny, self.title_font.as_mut());
        }
        // CActResultModIcons draws the Auto icon at ModIcons_OffsetX_Menu[7]
        // (=210) right of Result_ModIcons_X.  Skins without the strip draw
        // nothing here, matching the reference.
        if auto_play {
            if let Some(icon) = &self.auto_icon {
                let (mx, my) = self.pos("Result_ModIcons", p);
                icon.blit(
                    frame,
                    0,
                    0,
                    icon.width,
                    icon.height,
                    (mx + 210.0) * gs,
                    my * gs,
                    icon.width as f32 * gs,
                    icon.height as f32 * gs,
                );
            }
        }
        // CActFIFOResult: counter 0..300 at 2ms, hold black to 200,
        // then reveal the result during the remaining 100 ticks.
        let fade = timeline.fade_alpha();
        if fade > 0.0 {
            if let Some(tile) = &self.fade_tile {
                let dw = (tile.width as f32 * gs).max(1.0);
                let dh = (tile.height as f32 * gs).max(1.0);
                for y in (0..frame.height).step_by(dh.ceil() as usize) {
                    for x in (0..frame.width).step_by(dw.ceil() as usize) {
                        tile.blit_with_opacity(
                            frame,
                            0,
                            0,
                            tile.width,
                            tile.height,
                            x as f32,
                            y as f32,
                            dw,
                            dh,
                            fade,
                        );
                    }
                }
            }
        }
    }

    fn rect(&self, key: &str, default: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
        let mut values = self
            .values
            .get(key)
            .map(|value| {
                value
                    .split(',')
                    .filter_map(|item| item.trim().parse::<u32>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if values.len() < 4 {
            return default;
        }
        (
            values.remove(0),
            values.remove(0),
            values.remove(0),
            values.remove(0),
        )
    }

    fn gauge_base_x(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_X")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    fn gauge_base_y(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_Y")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    /// Score digits: right-anchored centre-based runs like tスコア文字表示.
    #[allow(clippy::too_many_arguments)]
    fn draw_number_right(
        &self,
        frame: &mut Frame,
        tex: &Texture,
        value: i64,
        columns: usize,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
        _row: usize,
        scale: f32,
    ) {
        let mut digits = [0u8; 20];
        let digit_count = split_digits(value, &mut digits);
        for (j, d) in digits[..digit_count].iter().enumerate() {
            let dx = x - interval * j as f32 - cell_w * scale / 2.0;
            let dy = y + cell_h * (1.0 - scale) / 2.0;
            tex.blit(
                frame,
                (*d as usize) * (tex.width / columns),
                0,
                tex.width / columns,
                tex.height,
                dx,
                dy,
                cell_w * scale,
                cell_h * scale,
            );
        }
    }

    /// Count digits: small row of Number.png with the OpenTaiko right shift.
    #[allow(clippy::too_many_arguments)]
    fn draw_count_digits(
        &self,
        frame: &mut Frame,
        value: i64,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
        scale: f32,
    ) {
        let mut digits = [0u8; 20];
        let digit_count = split_digits(value, &mut digits);
        let right_shift = cell_w * 2.0;
        for (j, d) in digits[..digit_count].iter().enumerate() {
            let cx = x - interval * j as f32 + right_shift;
            let cy = y;
            self.number.blit(
                frame,
                (*d as usize) * (self.number.width / 11),
                0,
                self.number.width / 11,
                self.number.height / 2,
                cx + cell_w * (1.0 - scale) / 2.0,
                cy + cell_h * (1.0 - scale) / 2.0,
                cell_w * scale,
                cell_h * scale,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_badge(
        &self,
        frame: &mut Frame,
        texture: &Texture,
        columns: usize,
        column: usize,
        row: usize,
        position: (f32, f32),
        gs: f32,
        scale: f32,
        alpha: f32,
    ) {
        let w = texture.width / columns;
        let h = texture.height / 4;
        let dw = w as f32 * gs * scale;
        let dh = h as f32 * gs * scale;
        texture.blit_with_opacity(
            frame,
            column * w,
            row * h,
            w,
            h,
            position.0 * gs - dw / 2.0,
            position.1 * gs - dh / 2.0,
            dw,
            dh,
            alpha,
        );
    }
}

fn split_digits(mut value: i64, out: &mut [u8; 20]) -> usize {
    // Least-significant digit first (CConversion.SeparateDigits order).
    if value < 0 {
        value = 0;
    }
    let mut len = 0;
    loop {
        out[len] = (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 || len == out.len() {
            break;
        }
    }
    len
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_result_character_uses_16ms_frames_and_failed_entrance() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/6_Result");
        let character = super::LegacyResultCharacter::load(&root).unwrap();
        assert_eq!(character.frame_at(0.0, 1000.0, 100.0), (0, 0));
        assert_eq!(character.frame_at(16.0, 1000.0, 100.0), (0, 1));
        assert_eq!(character.frame_at(1000.0, 1000.0, 100.0), (1, 0));
        assert_eq!(character.frame_at(1000.0, 1000.0, 40.0), (2, 0));
        let end = 1000.0 + character.frames[2].len().saturating_sub(1) as f64 * 16.0;
        assert_eq!(character.frame_at(end, 1000.0, 40.0), (3, 0));
        assert_eq!(character.frame_at(end + 16.0, 1000.0, 40.0), (3, 1));
    }
    #[test]
    fn legacy_result_cells_follow_v0521_not_current_sheets() {
        use crate::config::SkinFormat::{Current, OpenTaiko05};
        assert_eq!(
            super::crown_sheet_cell(OpenTaiko05, false, false, false),
            (3, 0)
        );
        assert_eq!(
            super::crown_sheet_cell(OpenTaiko05, false, true, false),
            (3, 1)
        );
        assert_eq!(
            super::crown_sheet_cell(OpenTaiko05, true, true, true),
            (3, 2)
        );
        assert_eq!(super::crown_sheet_cell(Current, true, true, true), (4, 0));
        assert_eq!(super::crown_sheet_cell(Current, true, true, false), (4, 3));
        assert_eq!(super::legacy_soul_column(60.0, 0), 0);
        assert_eq!(super::legacy_soul_column(62.0, 0), 1);
        assert_eq!(super::legacy_soul_column(100.0, 0), 2);
        assert_eq!(super::legacy_soul_column(100.0, 1), 1);
        assert_eq!(super::result_soul_frame(OpenTaiko05, 4950.0, 50), 0);
        assert_eq!(super::result_soul_frame(OpenTaiko05, 5214.0, 50), 8);
        assert_eq!(super::result_soul_frame(OpenTaiko05, 5247.0, 50), 0);
    }

    #[test]
    fn repacked_canonical_sheets_do_not_change_legacy_source_cells() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let crown =
            texture::from_file(&config.result_asset_path(&root, "CrownEffect.png")).unwrap();
        let soul = texture::from_file(&config.result_asset_path(&root, "Soul_Text.png")).unwrap();
        assert_eq!((crown.width, crown.height), (339, 448));
        assert_eq!((soul.width, soul.height), (111, 37));
        let canonical =
            texture::from_file(&root.join("Graphics/6_Result/CrownEffect.png")).unwrap();
        assert_eq!((canonical.width, canonical.height), (452, 448));
        for y in 0..448 {
            for x in 0..339 {
                let old_column = x / 113;
                let source_x = x % 113;
                let new_x = (old_column + 1) * 113 + source_x;
                assert_eq!(crown.pixels[y * 339 + x], canonical.pixels[y * 452 + new_x]);
            }
        }
        let canonical_soul =
            texture::from_file(&root.join("Graphics/6_Result/Soul_Text.png")).unwrap();
        assert_eq!((canonical_soul.width, canonical_soul.height), (37, 74));
        for y in 0..37 {
            for x in 0..37 {
                assert_eq!(
                    soul.pixels[y * 111 + 37 + x],
                    canonical_soul.pixels[y * 37 + x]
                );
                assert_eq!(
                    soul.pixels[y * 111 + x],
                    canonical_soul.pixels[(y + 37) * 37 + x]
                );
            }
        }
    }
    #[test]
    fn result_phases_match_opentaiko_counter_constants_not_generic_countup() {
        use super::ResultTimeline as T;
        assert_eq!(T::new(1999.0, 100.0).gauge_percent(), 0.0);
        assert_eq!(T::new(2058.0, 100.0).gauge_percent(), 0.0);
        assert_eq!(T::new(2059.0, 100.0).gauge_percent(), 2.0);
        assert_eq!(T::new(4950.0, 100.0).gauge_percent(), 100.0);
        assert_eq!(T::new(0.0, 100.0).counts_start_ms(), 5950.0);
        assert_eq!(T::new(0.0, 100.0).score_start_ms(), 8470.0);
        assert_eq!(T::new(5949.0, 100.0).count_scale(0), None);
        assert_eq!(T::new(5950.0, 100.0).count_scale(0), Some(1.3));
        assert_eq!(T::new(6369.0, 100.0).count_scale(1), None);
        assert_eq!(T::new(6370.0, 100.0).count_scale(1), Some(1.3));
        assert!((T::new(8605.0, 100.0).score_scale().unwrap() - 1.65).abs() < 0.00001);
        assert_eq!(T::new(9469.0, 100.0).badge(false), None);
        assert_eq!(T::new(10969.0, 100.0).badge(true), None);
        assert_eq!(T::new(16000.0, 100.0).badge(true), Some((1.0, 1.0)));
        assert_eq!(T::new(1500.0, 0.0).flash_row(false), 1);
        assert_eq!(T::new(1540.0, 0.0).flash_row(false), 1);
        assert_eq!(T::new(1541.0, 0.0).flash_row(false), 2);
        assert_eq!(T::new(1581.0, 0.0).flash_row(false), 3);
        assert_eq!(T::new(1621.0, 0.0).flash_row(false), 0);
        assert_eq!(T::new(2059.0, 1.9).gauge_percent(), 0.0);
        assert_eq!(T::new(400.0, 0.0).fade_alpha(), 1.0);
        assert_eq!(T::new(402.0, 0.0).fade_alpha(), 252.0 / 255.0);
        assert_eq!(T::new(600.0, 0.0).fade_alpha(), 0.0);
    }

    #[test]
    fn mountain_pop_scale_matches_count_stamp_easing_at_mountain_start() {
        use super::ResultTimeline as T;
        let start = T::new(0.0, 100.0).mountain_start_ms();
        assert_eq!(T::new(start - 1.0, 100.0).mountain_pop_scale(), None);
        assert_eq!(T::new(start, 100.0).mountain_pop_scale(), Some(1.3));
        let mid = T::new(start + 67.0, 100.0).mountain_pop_scale().unwrap();
        assert!((mid - 1.0891).abs() < 0.001, "mid={mid}");
        // Still inside the 135ms branch at +135 (1.3 - 0.3f32 rounds just
        // under 1.0); the settled value starts at +136.
        let settled = T::new(start + 135.0, 100.0).mountain_pop_scale().unwrap();
        assert!((settled - 1.0).abs() < 0.001, "settled={settled}");
        assert_eq!(T::new(start + 136.0, 100.0).mountain_pop_scale(), Some(1.0));
        assert_eq!(
            T::new(start + 4000.0, 100.0).mountain_pop_scale(),
            Some(1.0)
        );
    }

    #[test]
    fn flower_petals_fade_in_hold_and_fade_out_inside_1500ms_loop() {
        assert_eq!(super::flower_rotate_opacity(5.0, 10.0), 0.0);
        assert_eq!(super::flower_rotate_opacity(10.0, 10.0), 0.0);
        assert_eq!(super::flower_rotate_opacity(60.0, 10.0), 0.5);
        assert_eq!(super::flower_rotate_opacity(110.0, 10.0), 1.0);
        assert_eq!(super::flower_rotate_opacity(400.0, 10.0), 1.0);
        assert_eq!(super::flower_rotate_opacity(450.0, 10.0), 0.6);
        assert_eq!(super::flower_rotate_opacity(460.0, 10.0), 0.5);
        assert_eq!(super::flower_rotate_opacity(510.0, 10.0), 0.0);
        assert_eq!(super::flower_rotate_opacity(1490.0, 10.0), 0.0);
    }

    #[test]
    fn flower_petals_spin_at_speed_divisor_degrees_per_ms() {
        assert_eq!(super::flower_rotate_angle_degrees(510.0, 10.0, 5.0), 100.0);
        assert_eq!(super::flower_rotate_angle_degrees(310.0, 10.0, -6.0), -50.0);
    }

    #[test]
    fn speech_bubble_column_matches_clear_state_and_gauge() {
        assert_eq!(super::speech_bubble_column(false, false, false, 39.9), 0);
        assert_eq!(super::speech_bubble_column(false, false, false, 40.0), 1);
        assert_eq!(super::speech_bubble_column(true, false, false, 99.9), 2);
        assert_eq!(super::speech_bubble_column(true, false, false, 100.0), 3);
        assert_eq!(super::speech_bubble_column(true, false, true, 0.0), 3);
        assert_eq!(super::speech_bubble_column(true, true, false, 0.0), 3);
    }

    #[test]
    fn speech_bubble_choice_is_three_valued_and_replays_only_explicit_reference_choices() {
        for _ in 0..64 {
            assert!(super::speech_bubble_row(&SkinConfig::default()).unwrap() <= 2);
        }
        let root =
            std::env::temp_dir().join(format!("result-speech-choice-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for row in 0..3 {
            std::fs::write(
                root.join("SkinConfig.ini"),
                format!("TjaPocket_Result_Speech_Row={row}\n"),
            )
            .unwrap();
            assert_eq!(
                super::speech_bubble_row(&SkinConfig::load(&root).unwrap()).unwrap(),
                row
            );
        }
        std::fs::write(
            root.join("SkinConfig.ini"),
            "TjaPocket_Result_Speech_Row=3\n",
        )
        .unwrap();
        assert!(super::speech_bubble_row(&SkinConfig::load(&root).unwrap()).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn soul_text_row_switches_below_norma() {
        assert_eq!(super::soul_text_row(80.0, 80.0), 0);
        assert_eq!(super::soul_text_row(79.9, 80.0), 1);
        assert_eq!(super::soul_text_row(96.0, 96.0), 0);
    }
    use super::*;

    #[test]
    fn bundled_clear_result_draws_gauge_layers() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            return;
        }
        let mut skin = ResultSkin::load(dir).unwrap();
        assert!(
            skin.result_script.is_some(),
            "bundled SimpleStyle result script missing"
        );
        assert_eq!(skin.gauge_fill.width, 730);
        assert_eq!(skin.gauge_clear.as_ref().map(|t| t.width), Some(730));
        let mut pixels = vec![0u32; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        let result = PlayResultTja {
            score: 0,
            perfect: 1,
            good: 0,
            bad: 0,
            roll_hits: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            gauge: 100.0,
            cleared: true,
            total_notes: 1,
            branch: 0,
            full_combo: true,
            all_perfect: true,
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(&mut frame, 1.0, &result, "test", 1, 5, 16000.0, false);
        assert!(!skin.script_disabled, "bundled result script failed");
        assert!(
            !skin.script_textures.is_empty(),
            "result script drew no assets"
        );
        assert_ne!(pixels[220 * 1920 + 100], 0xFF00_0000);
        assert!(pixels.iter().any(|pixel| {
            let r = (pixel >> 16) & 0xff;
            let g = (pixel >> 8) & 0xff;
            let b = pixel & 0xff;
            r > 180 && g > 80 && b < 100
        }));
    }

    #[test]
    fn bundled_clear_result_draws_gauge_at_android_render_scale() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            return;
        }
        let mut skin = ResultSkin::load(dir).unwrap();
        let mut pixels = vec![0u32; 960 * 540];
        let mut frame = Frame::new(&mut pixels, 960, 540);
        let result = PlayResultTja {
            score: 0,
            perfect: 1,
            good: 0,
            bad: 0,
            roll_hits: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            gauge: 100.0,
            cleared: true,
            total_notes: 1,
            branch: 0,
            full_combo: true,
            all_perfect: true,
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(&mut frame, 0.5, &result, "test", 1, 5, 16000.0, false);
        let probe = pixels[120 * 960 + 50];
        assert_ne!(probe, 0xFF00_0000, "gauge probe={probe:#010x}");
        let yellow = pixels
            .iter()
            .filter(|pixel| {
                let r = (**pixel >> 16) & 0xff;
                let g = (**pixel >> 8) & 0xff;
                let b = **pixel & 0xff;
                r > 180 && g > 80 && b < 100
            })
            .count();
        assert!(yellow > 1000, "yellow gauge pixels={yellow}");
    }

    #[test]
    fn bundled_result_loads_nameplate_and_mountain_assets() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            return;
        }
        let skin = ResultSkin::load(dir).unwrap();
        assert!(
            skin.nameplate.is_some(),
            "bundled NamePlate module textures missing"
        );
        assert!(skin.flower.is_some(), "bundled Flower.png missing");
        assert_eq!(skin.flower_rotate.len(), 5, "bundled Rotate_1..5 missing");
        assert!(
            skin.speech_bubble.is_some(),
            "bundled Speech_Bubble.png missing"
        );
    }

    #[test]
    fn bundled_failed_result_still_draws_mood_bubble_after_mountain() {
        let dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        if !dir.exists() {
            return;
        }
        let mut skin = ResultSkin::load(dir).unwrap();
        let mut pixels = vec![0u32; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        let result = PlayResultTja {
            score: 0,
            perfect: 1,
            good: 0,
            bad: 9,
            roll_hits: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            gauge: 42.0,
            cleared: false,
            total_notes: 10,
            branch: 0,
            full_combo: false,
            all_perfect: false,
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(&mut frame, 1.0, &result, "test", 1, 5, 16000.0, false);
        assert!(!skin.script_disabled, "bundled result script failed");
    }
}

fn blit_rect_scaled(
    texture: &Texture,
    frame: &mut Frame,
    rect: (u32, u32, u32, u32),
    x: f32,
    y: f32,
    scale: f32,
) {
    let sx = (rect.0 as usize).min(texture.width);
    let sy = (rect.1 as usize).min(texture.height);
    let sw = (rect.2 as usize).min(texture.width.saturating_sub(sx));
    let sh = (rect.3 as usize).min(texture.height.saturating_sub(sy));
    if sw == 0 || sh == 0 {
        return;
    }
    texture.blit(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
    );
}
