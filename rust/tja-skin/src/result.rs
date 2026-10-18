//! Result screen skin: textures + layout values from ResultConfig.ini, drawn
//! per OpenTaiko CStage結果画面 / CActResultParameterPanel (reference commit
//! `56904e4`). Coordinates are in the skin's 1920x1080 space.

#![allow(clippy::items_after_test_module)]

use tja_core::{clear_gauge_threshold, score_rank_with_ceiling, PlayResultTja};
use tja_render::font::GlyphFont;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::fonts::{open_taiko_outline_radius, open_taiko_text_size, SkinFonts};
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
    let time_ms = time_ms.floor();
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
    ((255.0 * gradient / FLOWER_FADE_MS).floor() / 255.0) as f32
}

/// CActResultParameterPanel assigns `(t - appear) / (speed * 360)` directly
/// to CTexture's radian angle. Convert to downward-positive screen degrees.
fn flower_rotate_angle_degrees(time_ms: f64, appear_ms: f64, speed: f64) -> f32 {
    -(((time_ms - appear_ms) as f32 / (speed as f32 * 360.0)).to_degrees())
}

fn flower_rotate_center(point: (f32, f32), size: (usize, usize), gs: f32) -> (f32, f32) {
    // t2D中心基準描画 subtracts the unscaled integer half before applying
    // the 0.6 image scale; its transformed quad is not centred on `point`.
    (
        (point.0 - (size.0 / 2) as f32 + size.0 as f32 * 0.3) * gs,
        (point.1 - (size.1 / 2) as f32 + size.1 as f32 * 0.3) * gs,
    )
}

fn result_effect_elapsed_ms(elapsed_ms: f64) -> f64 {
    if elapsed_ms.is_finite() {
        elapsed_ms.max(0.0)
    } else {
        0.0
    }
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

/// One owned title layer, like CActResultSongBar's activation-time texture.
/// Raster only the fitted width so a long title never requires a wide bitmap.
struct ResultSongTitle {
    position: (f32, f32),
    points: f32,
    max_width: f32,
    anchor: f32,
    colors: (u32,u32),
    cached: Option<(String, Texture)>,
}

impl ResultSongTitle {
    fn load(config: &SkinConfig) -> Self {
        let scalar = |key,default| config.get(key).and_then(|v|v.split(',').next())
            .and_then(|v|v.trim().parse::<f32>().ok()).filter(|v|v.is_finite()).unwrap_or(default);
        let color = |key,default| config.get(key).and_then(tja_render::ini::parse_hex_color).unwrap_or(default);
        Self {
            position: (scalar("Result_MusicName_X",640.0),scalar("Result_MusicName_Y",30.0)),
            // cap malformed skin dimensions at 8K; validate a larger
            // legitimate title format before raising the bitmap allocation bound.
            points: scalar("Result_MusicName_FontSize",25.0).clamp(1.0,1024.0),
            max_width: scalar("Result_MusicName_MaxSize",660.0).clamp(1.0,8192.0),
            // CSkin.ReferencePoint: Center=0, Left=1, otherwise Right.
            anchor: config.reference_anchor("Result_MusicName_ReferencePoint"),
            colors: (color("Result_MusicName_ForeColor",0xFFFFFFFF),color("Result_MusicName_BackColor",0xFF000000)),
            cached: None,
        }
    }

    fn draw(&mut self, font: &mut GlyphFont, frame: &mut Frame, title: &str, gs: f32) {
        if self.cached.as_ref().is_none_or(|(text,_)|text!=title) {
            let size=open_taiko_text_size(self.points);
            let width=title.split('\n').map(|line|font.measure_text(line,size)).fold(0.0,f32::max).ceil()+50.0;
            let scale=(self.max_width/width).min(1.0);
            let scale=(scale*1024.0).floor().max(1.0)/1024.0;
            // Source adds 50px then removes 25px from each line's height.
            let line_height=font.body_height(size).ceil();
            let height=(line_height*title.split('\n').count() as f32+25.0).ceil().min(8192.0) as usize;
            let fitted_width=(width*scale).ceil().min(self.max_width.ceil()) as usize;
            let mut pixels=vec![0;fitted_width*height];
            let mut layer=Frame::new(&mut pixels,fitted_width,height);
            for (line_index,line) in title.split('\n').enumerate() {
                font.draw_outlined_text_scaled(&mut layer,line,25.0*scale,line_index as f32*line_height,
                    // Skia constructs the fill from RGB, but retains edge alpha.
                    size,scale,self.colors.0|0xFF000000,self.colors.1,open_taiko_outline_radius(size));
            }
            self.cached=Some((title.to_owned(),Texture::from_argb(fitted_width,height,pixels)));
        }
        let texture=&self.cached.as_ref().unwrap().1;
        texture.blit(frame,0,0,texture.width,texture.height,
            (self.position.0-texture.width as f32*self.anchor)*gs,self.position.1*gs,
            texture.width as f32*gs,texture.height as f32*gs);
    }
}

pub struct ResultSkin {
    pub speech_bubble_row: usize,
    format: crate::config::SkinFormat,
    result_character: Option<ResultCharacter>,
    puchi: Option<crate::puchi::PuchiChara>,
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
    mod_icons: crate::mod_icons::ModIcons,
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
    speech_bubble_v2: Option<Texture>,
    speech_text: [String;6],
    speech_text_offset:(f32,f32),
    speech_font_size:f32,
    speech_max_width:f32,
    gauge_killzone: Option<Texture>,
    gauge_type: tja_core::GaugeType,
    pub values: HashMap<String, String>,
    title_font: Option<GlyphFont>,
    song_title: ResultSongTitle,
    /// The SimpleStyle result background/effect scene is authored as
    /// OpenTaiko Script.lua.  Keep its VM and texture cache separate from the
    /// result panel renderer so the script cannot mutate panel state.
    result_script: Option<LuaScript>,
    script_commands: Vec<LuaDrawCommand>,
    script_textures: HashMap<String, Texture>,
    script_last_ms: Option<f64>,
    script_disabled: bool,
    dan_background: Option<Texture>,
    dan_song_panel_base: Option<Texture>,
    dan_song_panel_main: Option<Texture>,
    dan_state_panel_base: Option<Texture>,
    dan_state_panel_main: Option<Texture>,
    dan_difficulty_symbol: Option<Texture>,
    dan_level_number: Option<Texture>,
    dan_icon: Option<Texture>,
    dan_rank: Option<Texture>,
    tower_background: Option<Texture>,
    tower_panel: Option<Texture>,
    tower_rank: Option<Texture>,
    tower_art: Vec<Texture>,
    tower_names: Vec<String>,
    tower_soul: Option<Texture>,
}

use std::collections::HashMap;

struct ResultCharacter {
    frames: [Vec<Texture>; 4],
    duration_ms: [f64; 4],
    skin_resolution: (f32, f32),
    chara_resolution: (f32, f32),
    result_offset: (f32, f32),
    failed_in_overlay: bool,
    legacy_art: bool,
    bounds: Option<(u32,u32,u32,u32)>,
}

impl ResultCharacter {
    fn numbered_frames(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                if !path.extension()?.to_str()?.eq_ignore_ascii_case("png") {
                    return None;
                }
                Some((path.file_stem()?.to_str()?.parse::<usize>().ok()?, path))
            })
            .collect();
        files.sort_by_key(|(index, _)| *index);
        files.into_iter().map(|(_, path)| path).collect()
    }

    fn first_frames(root: &std::path::Path, names: &[&str]) -> Vec<std::path::PathBuf> {
        names
            .iter()
            .map(|name| Self::numbered_frames(&root.join(name)))
            .find(|frames| !frames.is_empty())
            .unwrap_or_default()
    }

    fn pair(values: &HashMap<String, String>, key: &str, default: (f32, f32)) -> (f32, f32) {
        let mut parts = values
            .get(key)
            .into_iter()
            .flat_map(|value| value.split(','))
            .filter_map(|value| value.trim().parse::<f32>().ok());
        (
            parts.next().unwrap_or(default.0),
            parts.next().unwrap_or(default.1),
        )
    }

    fn load(skin_dir: &std::path::Path, config: &SkinConfig) -> Option<Self> {
        let character_dir = config.character_directory(skin_dir);
        let character_skin = config.character_skin_directory(skin_dir);
        let failed_in_overlay = character_dir.join("Result_Failed_1P.png").is_file();
        let chara_config = config.character_values(skin_dir);
        // Dedicated result art takes precedence over gameplay substitutions,
        // including the pre-character layout used by Nijiiro 0.5 skins.
        let frames = [
            ("Result_Normal", "Result_Donchan_Normal", &["Normal"][..]),
            ("Result_Clear", "Result_Donchan_Clear", &["10combo", "Normal"][..]),
            ("Result_Failed_In", "Result_Donchan_Failed_In", &["Normal"][..]),
            ("Result_Failed", "Result_Donchan_Failed", &["Normal"][..]),
        ].map(|(modern, legacy, substitutes)| {
            let dedicated = Self::numbered_frames(&character_dir.join(modern));
            if !dedicated.is_empty() { return dedicated; }
            if config.character_format(skin_dir) != crate::config::SkinFormat::OpenTaiko05 {
                return Self::first_frames(&character_dir, if modern == "Result_Clear" { &["10combo"] } else { &["Normal"] });
            }
            let dedicated = Self::numbered_frames(&character_skin.join("Graphics/6_Result").join(legacy));
            if !dedicated.is_empty() { return dedicated; }
            Self::first_frames(&character_dir, substitutes)
        });
        if frames.iter().all(Vec::is_empty) { return None; }
        let failed_in_overlay = failed_in_overlay || frames[2].first().is_some_and(|path|
            path.starts_with(character_skin.join("Graphics/6_Result/Result_Donchan_Failed_In")));
        let legacy_art = frames[0].first().is_some_and(|path|
            path.starts_with(character_skin.join("Graphics/6_Result/Result_Donchan_Normal")));
        let frames = frames.map(|paths| {
            paths
                .into_iter()
                .map(|path| texture::from_file(&path).map_err(|error| error.to_string()))
                .collect::<Result<Vec<_>, String>>()
                .unwrap_or_else(|error| {
                    eprintln!("result character: {error}");
                    Vec::new()
                })
        });
        if frames.iter().all(Vec::is_empty) { return None; }

        let duration = |key: &str, count: usize| {
            if legacy_art { return count as f64 * 16.0; }
            chara_config
                .get(key)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0)
                .unwrap_or(1000.0)
        };
        let mut chara_resolution = Self::pair(&chara_config, "Chara_Resolution", (1280.0, 720.0));
        if !chara_resolution.0.is_finite() || chara_resolution.0 <= 0.0 {
            chara_resolution.0 = 1280.0;
        }
        if !chara_resolution.1.is_finite() || chara_resolution.1 <= 0.0 {
            chara_resolution.1 = 720.0;
        }
        let result_offset = Self::pair(&chara_config, "Result_Offset", (0.0, 0.0));
        let duration_ms = [
            duration("Chara_Result_Normal_AnimationDuration", frames[0].len()),
            duration("Chara_Result_Clear_AnimationDuration", frames[1].len()),
            duration("Chara_Result_Failed_In_AnimationDuration", frames[2].len()),
            duration("Chara_Result_Failed_AnimationDuration", frames[3].len()),
        ];
        Some(Self {
            frames,
            duration_ms,
            skin_resolution: config.resolution(),
            chara_resolution,
            result_offset,
            failed_in_overlay,
            legacy_art,
            bounds: config.get("Result_Chara_Bounds").map(|_|config.rect4("Result_Chara_Bounds",(0,0,0,0))).filter(|r|r.2>0 && r.3>0),
        })
    }

    fn frame_for(&self, state: usize, elapsed: f64, looping: bool) -> usize {
        let count = self.frames[state].len();
        if count == 0 { return 0; }
        let interval = self.duration_ms[state] / count as f64;
        let frame = (elapsed.max(0.0) / interval).floor() as usize;
        if looping {
            frame % count
        } else {
            frame.min(count - 1)
        }
    }

    fn frame_at(&self, elapsed: f64, mountain: f64, cleared: bool) -> (usize, usize) {
        let elapsed = elapsed.max(0.0).floor();
        if elapsed < mountain {
            return (0, self.frame_for(0, elapsed, true));
        }
        let age = elapsed - mountain;
        if cleared {
            return (1, self.frame_for(1, age, true));
        }
        let entrance =
            self.duration_ms[2] * self.frames[2].len().saturating_sub(1) as f64 / self.frames[2].len().max(1) as f64;
        if age < entrance {
            if self.failed_in_overlay {
                (2, self.frame_for(2, age, false))
            } else {
                // OpenTaiko only draws FAILED_IN when Result_Failed_1P.png
                // exists; otherwise its NORMAL counter keeps advancing.
                (0, self.frame_for(0, elapsed, true))
            }
        } else {
            (3, self.frame_for(3, age - entrance, true))
        }
    }

    fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        elapsed: f64,
        mountain: f64,
        cleared: bool,
        nameplate_position: (f32, f32),
        nameplate_width: f32,
    ) {
        let (state, index) = self.frame_at(elapsed, mountain, cleared);
        let Some(texture) = self.frames[state].get(index) else { return; };
        if let Some(bounds)=self.bounds {
            let (x,y,w,h)=crate::fitted_actor_rect(texture,bounds,gs);
            texture.blit(frame,0,0,texture.width,texture.height,x,y,w,h);
            return;
        }
        if self.legacy_art {
            // v0.5.1 Result_Donchan: 16ms frames, scale 0.8, point (202,532).
            // t2D中心基準描画 subtracts the unscaled integer half-size.
            let sx = self.skin_resolution.0 / 1280.0 * gs;
            let sy = self.skin_resolution.1 / 720.0 * gs;
            texture.blit(frame, 0, 0, texture.width, texture.height,
                (202.0 - (texture.width / 2) as f32) * sx,
                (532.0 - (texture.height / 2) as f32) * sy,
                texture.width as f32 * 0.8 * sx, texture.height as f32 * 0.8 * sy);
            return;
        }
        let ratio_x = self.skin_resolution.0 / self.chara_resolution.0;
        let ratio_y = self.skin_resolution.1 / self.chara_resolution.1;
        let width = texture.width as f32 * ratio_x * gs;
        let height = texture.height as f32 * ratio_y * gs;
        let x = nameplate_position.0 + nameplate_width / 2.0 + self.result_offset.0 * ratio_x;
        let y = nameplate_position.1 + self.result_offset.1 * ratio_y;
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            x * gs - width / 2.0,
            y * gs - height,
            width,
            height,
        );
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
    /// Warm text/layout on the instance that will present the result. Do not
    /// advance the real Lua scene with a synthetic clear state or a 3s clock.
    pub fn prewarm(&mut self, frame: &mut Frame, gs: f32, title: &str,
        course: i32, level: i32, auto_play: bool) {
        if let Some(font)=self.title_font.as_mut(){for text in &self.speech_text {font.prewarm_text(text,self.speech_font_size*gs);}}
        let synthetic=PlayResultTja {
            rank_ceiling:1_000_000,score:1_234_567,perfect:340,good:122,bad:56,
            roll_hits:78,mine:1,mine_avoid:2,max_combo:234,gauge:100.0,
            cleared:true,total_notes:567,branch:1,full_combo:false,all_perfect:false,
            dan_song_results:Vec::new(),dan_exam_results:Vec::new(),dan_failed_segment:-1,
            dan_failure_song_title:None,dan_overall_status:None,tower_failed:false,
            tower_lives_remaining:-1,tower_lives_max:-1,
        };
        let script=self.result_script.take();
        self.draw(frame,gs,&synthetic,title,course,level,3000.0,auto_play,None,0,0);
        self.result_script=script;
    }

    pub fn configure_play_options(&mut self, options:&crate::play_options::PlayOptions) { self.mod_icons.configure(options); }
    pub fn configure_gauge(&mut self, gauge_type: tja_core::GaugeType) { self.gauge_type=gauge_type; }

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
            result_character: ResultCharacter::load(dir, &config),
            puchi: crate::puchi::PuchiChara::load(dir, &config),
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
            mod_icons: crate::mod_icons::ModIcons::load(dir,&config),
            nameplate,
            flower: texture::from_file(&base.join("Flower/Flower.png")).ok(),
            flower_rotate: (1..=5)
                .filter_map(|index| {
                    texture::from_file(&base.join(format!("Flower/Rotate_{index}.png"))).ok()
                })
                .collect(),
            speech_bubble_v2: texture::from_file(&base.join("Speech_Bubble_V2_Left.png")).ok(),
            speech_text_offset: crate::config_pair_value(&config,"Result_Speech_Text_Offset",(0.,0.)),
            speech_font_size:open_taiko_text_size(config.int2("Result_Speech_Text_Size",60) as f32),
            speech_max_width:config.int2("Result_Speech_Text_MaxWidth",560) as f32,
            speech_text: {
                let metadata=std::fs::read(config.character_directory(dir).join("Metadata.json")).ok()
                    .and_then(|bytes|serde_json::from_slice::<serde_json::Value>(&bytes).ok());
                let language=crate::texture::asset_locale();
                std::array::from_fn(|i|metadata.as_ref().and_then(|m|m.get("speechtext")?.get(i)?.get("strings"))
                    .and_then(|strings|strings.get(&language).or_else(||strings.get("default")))
                    .and_then(serde_json::Value::as_str).unwrap_or("").to_owned())
            },
            gauge_killzone: texture::from_file(&base.join("Gauge_Killzone.png")).ok(),
            gauge_type: tja_core::GaugeType::Normal,
            speech_bubble: texture::from_file(&base.join("Speech_Bubble.png")).ok(),
            values: config.values_snapshot(),
            title_font,
            song_title: ResultSongTitle::load(&config),
            result_script,
            script_commands: Vec::new(),
            script_textures: HashMap::new(),
            script_last_ms: None,
            script_disabled: false,
            dan_background: texture::from_file(&dir.join("Graphics/7_DanResult/Background.png"))
                .ok(),
            dan_song_panel_base: texture::from_file(
                &dir.join("Graphics/7_DanResult/SongPanel_Base.png"),
            )
            .ok(),
            dan_song_panel_main: texture::from_file(
                &dir.join("Graphics/7_DanResult/SongPanel_Main.png"),
            )
            .ok(),
            dan_state_panel_base: texture::from_file(
                &dir.join("Graphics/7_DanResult/StatePanel_Base.png"),
            )
            .ok(),
            dan_state_panel_main: texture::from_file(
                &dir.join("Graphics/7_DanResult/StatePanel_Main.png"),
            )
            .ok(),
            dan_difficulty_symbol: texture::from_file(
                &dir.join("Graphics/3_DaniSelect/Difficulty_Cymbol.png"),
            )
            .ok(),
            dan_level_number: texture::from_file(
                &dir.join("Graphics/3_DaniSelect/Level_Number.png"),
            )
            .ok(),
            dan_icon: texture::from_file(&dir.join("Graphics/3_DaniSelect/DanIcon.png")).ok(),
            dan_rank: texture::from_file(&dir.join("Graphics/7_DanResult/Rank.png")).ok(),
            tower_background: texture::from_file(
                &dir.join("Graphics/8_TowerResult/Background.png"),
            )
            .ok(),
            tower_panel: texture::from_file(&dir.join("Graphics/8_TowerResult/Panel.png")).ok(),
            tower_rank: texture::from_file(&dir.join("Graphics/8_TowerResult/ScoreRankEffect.png"))
                .ok(),
            tower_art: numbered_textures(&dir.join("Graphics/8_TowerResult/Tower")),
            tower_names: tower_names(&dir.join("Graphics/5_Game/20_Tower/Tower_Floors")),
            tower_soul: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Soul.png")).ok(),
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

    fn draw_dan_result(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        elapsed_ms: f64,
    ) {
        frame.fill(0xFF00_0000);
        let background = self.dan_background.as_ref().unwrap_or(&self.background);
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
        if let Some(panel) = &self.dan_song_panel_base {
            panel.blit(
                frame,
                0,
                0,
                panel.width,
                panel.height,
                0.0,
                0.0,
                panel.width as f32 * gs,
                panel.height as f32 * gs,
            );
        }
        let (panel_x, panel_y) = self.pair_value("DanResult_StatePanel", (0.0, -4.0));
        for panel in [&self.dan_state_panel_base, &self.dan_state_panel_main]
            .into_iter()
            .flatten()
        {
            panel.blit(
                frame,
                0,
                0,
                panel.width,
                panel.height,
                (panel_x + self.scalar("DanResult_StatePanel_Offset_X", 0.0)) * gs,
                (panel_y + self.scalar("DanResult_StatePanel_Offset_Y", 0.0)) * gs,
                panel.width as f32 * gs,
                panel.height as f32 * gs,
            );
        }

        let number_w = (self.number.width / 11) as f32 * gs;
        let number_h = (self.number.height / 2) as f32 * gs;
        let number_interval = self.interval("Result_Number_Interval") * gs;
        for (key, value) in [
            ("Perfect", result.perfect),
            ("Good", result.good),
            ("Miss", result.bad),
            ("Roll", result.roll_hits),
            ("MaxCombo", result.max_combo),
            ("TotalHit", result.perfect + result.good + result.roll_hits),
        ] {
            let (x, y) = self.pair_value(
                &format!("DanResult_{key}"),
                match key {
                    "Perfect" => (720.0, 95.0),
                    "Good" => (720.0, 137.0),
                    "Miss" => (720.0, 179.0),
                    "Roll" => (1022.0, 95.0),
                    "MaxCombo" => (1022.0, 137.0),
                    "TotalHit" => (1022.0, 179.0),
                    _ => (0.0, 0.0),
                },
            );
            self.draw_count_digits(
                frame,
                value,
                x * gs,
                y * gs,
                number_interval,
                number_w,
                number_h,
                1.0,
            );
        }
        let (score_x, score_y) = self.pair_value("DanResult_Score", (566.0, 119.0));
        self.draw_number_right(
            frame,
            &self.score_number,
            result.score,
            10,
            score_x * gs,
            score_y * gs,
            self.interval("Result_Score_Number_Interval") * gs,
            self.score_number.width as f32 / 10.0 * gs,
            self.score_number.height as f32 * gs,
            0,
            1.0,
        );

        let mut title_font = self.title_font.take();
        for (index, song) in result.dan_song_results.iter().take(3).enumerate() {
            if let Some(panel) = &self.dan_song_panel_main {
                let (x, y) = self.indexed_pos("DanResult_SongPanel_Main", index);
                let cell_h = panel.height / 3;
                if cell_h > 0 {
                    panel.blit(
                        frame,
                        0,
                        index.min(2) * cell_h,
                        panel.width,
                        cell_h,
                        x * gs,
                        y * gs,
                        panel.width as f32 * gs,
                        cell_h as f32 * gs,
                    );
                }
            }
            if let Some(font) = title_font.as_mut() {
                let (x, y) = self.indexed_pos("DanResult_DanTitles", index);
                let size = self.scalar("DanResult_Font_DanTitles_Size", 24.0) * gs;
                font.draw_text(frame, &song.title, x * gs, y * gs, size, 0xFFFF_FFFF);
            }
            if let Some(symbols) = &self.dan_difficulty_symbol {
                let (x, y) = self.indexed_pos("DanResult_Difficulty_Cymbol", index);
                let cell_w = symbols.width / 5;
                let column = if (0..5).contains(&song.difficulty) {
                    song.difficulty as usize
                } else {
                    0
                };
                if cell_w > 0 {
                    symbols.blit(
                        frame,
                        column * cell_w,
                        0,
                        cell_w,
                        symbols.height,
                        x * gs - cell_w as f32 * gs / 2.0,
                        y * gs - symbols.height as f32 * gs / 2.0,
                        cell_w as f32 * gs,
                        symbols.height as f32 * gs,
                    );
                }
            }
            if let Some(levels) = &self.dan_level_number {
                let (x, y) = self.indexed_pos("DanResult_Level_Number", index);
                let cell_w = levels.width / 10;
                let cell_h = levels.height;
                let interval = self.list("DaniSelect_Level_Number_Interval");
                let interval_x = interval.first().copied().unwrap_or(10.0);
                let interval_y = interval.get(1).copied().unwrap_or(0.0);
                let mut digits = [0u8; 20];
                let count = split_digits(song.level as i64, &mut digits);
                if cell_w > 0 {
                    for (digit_index, digit) in digits[..count].iter().enumerate() {
                        let step = digit_index as f32;
                        levels.blit(
                            frame,
                            *digit as usize * cell_w,
                            0,
                            cell_w,
                            cell_h,
                            (x - (interval_x * step + cell_w as f32 / 2.0)) * gs,
                            (y - (interval_y * step - cell_w as f32 / 2.0)) * gs,
                            cell_w as f32 * gs,
                            cell_h as f32 * gs,
                        );
                    }
                }
            }
            if let Some(icon) = &self.dan_icon {
                let (x, y) = self.indexed_pos("DanResult_DanIcon", index);
                icon.blit(
                    frame,
                    0,
                    0,
                    icon.width,
                    icon.height,
                    (x - icon.width as f32 / 2.0) * gs,
                    (y - icon.height as f32 / 2.0) * gs,
                    icon.width as f32 * gs,
                    icon.height as f32 * gs,
                );
            }
            for (key, value) in [
                ("Perfect", song.perfect),
                ("Good", song.good),
                ("Miss", song.bad),
                ("Roll", song.roll_hits),
            ] {
                let (x, y) = self.indexed_pos(&format!("DanResult_Sections_{key}"), index);
                self.draw_count_digits(
                    frame,
                    value,
                    x * gs,
                    y * gs,
                    number_interval,
                    number_w,
                    number_h,
                    1.0,
                );
            }
        }
        self.title_font = title_font;

        if !result.dan_exam_results.is_empty() {
            let (origin_x, origin_y) = self.pair_value("DanResult_Exam", (232.0, 254.0));
            let bar_height = self.pair_value("Game_DanC_Size", (1006.0, 92.0)).1;
            let padding = self.scalar("Game_DanC_Padding", 9.0);
            let base_offset_x = self.list_or("Game_DanC_Base_Offset_X", &[0.0, 503.0]);
            let base_offset_y = self.list_or("Game_DanC_Base_Offset_Y", &[0.0, 0.0]);
            let exam_offset = self.pair_value("Game_DanC_Exam_Offset", (333.0, 41.0));
            let exam_font_size = self.scalar("Game_DanC_ExamFont_Size", 14.0);
            let mut row = -1isize;
            let mut title_font = self.title_font.take();
            if let Some(font) = title_font.as_mut() {
                for exam in &result.dan_exam_results {
                    let is_gauge = exam.exam.kind == tja_core::DanExamType::Gauge;
                    if !is_gauge {
                        row += 1;
                    }
                    let row_index = if is_gauge { 0 } else { row as usize % 3 + 1 };
                    let offset_index = if row >= 3 { 1 } else { 0 };
                    let bar_x =
                        origin_x + base_offset_x.get(offset_index).copied().unwrap_or_default();
                    let bar_y = origin_y
                        + base_offset_y.get(offset_index).copied().unwrap_or_default()
                        + bar_height * row_index as f32
                        + row_index as f32 * padding;
                    let lower_bar_y = bar_y + bar_height + padding;
                    let status = match exam.status {
                        tja_core::DanExamStatus::Failure => "失敗",
                        tja_core::DanExamStatus::Success => "合格",
                        tja_core::DanExamStatus::BetterSuccess => "金合格",
                    };
                    let text = format!("{} {}", exam.value.round() as i64, status);
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &text,
                        (bar_x + exam_offset.0) * gs,
                        (lower_bar_y - exam_offset.1) * gs,
                        exam_font_size * gs,
                        0xFFFFFFFF,
                        0xFF202020,
                        1.0 * gs,
                    );
                }
            }
            self.title_font = title_font;
        }

        if let Some(rank) = &self.dan_rank {
            let pass = match result.dan_overall_status {
                Some(tja_core::DanExamStatus::Success) => Some(0),
                Some(tja_core::DanExamStatus::BetterSuccess) => Some(1),
                _ => None,
            };
            let combo = if result.all_perfect {
                2
            } else if result.full_combo {
                1
            } else {
                0
            };
            let cell = pass.map_or(0, |success| 1 + combo * 2 + success);
            let count = result
                .dan_exam_results
                .iter()
                .map(|exam| exam.song_title.as_str())
                .collect::<std::collections::HashSet<_>>()
                .len()
                .max(1);
            let ticks_left = (8200.0 + 300.0 * count as f64 - elapsed_ms).max(0.0);
            if ticks_left <= 270.0 {
                let cell_w = rank.width / 7;
                let alpha = if ticks_left >= 90.0 {
                    ((270.0 - ticks_left) / 180.0).clamp(0.0, 1.0) as f32
                } else {
                    1.0
                };
                let scale = if ticks_left >= 90.0 {
                    1.0 + (((360.0 - ticks_left) / 1.5).to_radians().sin() * 1.4) as f32
                } else {
                    1.0
                };
                let (x, y) = self.pair_value("DanResult_Rank", (130.0, 380.0));
                let width = cell_w as f32 * gs * scale;
                let height = rank.height as f32 * gs * scale;
                let rise = if pass.is_none() {
                    ticks_left / 10.0
                } else {
                    0.0
                };
                rank.blit_with_opacity(
                    frame,
                    cell * cell_w,
                    0,
                    cell_w,
                    rank.height,
                    x * gs - width / 2.0,
                    (y - rise as f32) * gs - height / 2.0,
                    width,
                    height,
                    alpha,
                );
            }
        }
        self.draw_result_fade(frame, gs, elapsed_ms);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tower_result(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        elapsed_ms: f64,
        tower_type: Option<&str>,
        current_floor: i64,
        total_floors: i64,
    ) {
        frame.fill(0xFF00_0000);
        if let Some(background) = &self.tower_background {
            let max_scroll =
                (background.height as f32 - frame.height as f32 / gs.max(0.001)).max(0.0);
            let scroll = ((elapsed_ms.max(0.0) / 25.0).floor() as f32).min(max_scroll);
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                0.0,
                -scroll * gs,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
            let type_index = tower_type
                .and_then(|value| self.tower_names.iter().position(|name| name == value))
                .unwrap_or(0);
            if let Some(tower) = self.tower_art.get(type_index) {
                let y_scale = tower.height as f32 / background.height.max(1) as f32;
                let x = (background.width as f32 - tower.width as f32) / 2.0;
                tower.blit(
                    frame,
                    0,
                    0,
                    tower.width,
                    tower.height,
                    x * gs,
                    -scroll * y_scale * gs,
                    tower.width as f32 * gs,
                    tower.height as f32 * gs,
                );
            }
        }
        if let Some(panel) = &self.tower_panel {
            panel.blit(
                frame,
                0,
                0,
                panel.width,
                panel.height,
                0.0,
                0.0,
                panel.width as f32 * gs,
                panel.height as f32 * gs,
            );
        }

        let ratio = if total_floors > 0 {
            current_floor.max(0) as f64 / total_floors as f64
        } else {
            0.0
        };
        let mut rank = 0usize;
        for condition in [
            ratio >= 0.10,
            ratio >= 0.25,
            ratio >= 0.50,
            ratio >= 0.75,
            ratio >= 1.0 && result.tower_lives_remaining > 0,
            result.bad == 0 && result.mine == 0,
            result.bad == 0 && result.mine == 0 && result.good == 0,
        ] {
            if !condition {
                break;
            }
            rank += 1;
        }
        if let Some(texture) = &self.tower_rank {
            if rank > 0 {
                let cell_w = texture.width / 7;
                let (x, y) = self.pair_value("TowerResult_ScoreRankEffect", (1000.0, 220.0));
                texture.blit(
                    frame,
                    (rank - 1) * cell_w,
                    0,
                    cell_w,
                    texture.height,
                    (x - cell_w as f32 / 2.0) * gs,
                    (y - texture.height as f32 / 2.0) * gs,
                    cell_w as f32 * gs,
                    texture.height as f32 * gs,
                );
            }
        }

        let mut title_font = self.title_font.take();
        if let Some(font) = title_font.as_mut() {
            let labels = [
                (
                    "TowerResult_Toutatsu",
                    "到達階数".to_string(),
                    self.scalar("TowerResult_Font_TowerText48", 48.0),
                    (196.0, 160.0),
                    0xFFFFFFFF,
                    0xFF000000,
                ),
                (
                    "TowerResult_MaxFloors",
                    format!("/{total_floors}階"),
                    self.scalar("TowerResult_Font_TowerText48", 48.0),
                    (616.0, 296.0),
                    0xFF000000,
                    0x00000000,
                ),
                (
                    "TowerResult_Ten",
                    "点".to_string(),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (982.0, 394.0),
                    0xFF000000,
                    0x00000000,
                ),
                (
                    "TowerResult_Score",
                    "スコア".to_string(),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (248.0, 394.0),
                    0xFF000000,
                    0x00000000,
                ),
            ];
            for (key, label, size, (default_x, default_y), fill, outline) in labels {
                let (x, y) = self.pair_value(key, (default_x, default_y));
                let size = size * gs;
                let width = font.measure_text(&label, size);
                if outline != 0 {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &label,
                        (x + width / (2.0 * gs)) * gs,
                        y * gs,
                        size,
                        fill,
                        outline,
                        gs,
                    );
                } else {
                    font.draw_text(frame, &label, x * gs, y * gs, size, fill);
                }
            }
            for (key, text, size, (default_x, default_y), color) in [
                (
                    "TowerResult_CurrentFloor",
                    current_floor.max(0).to_string(),
                    self.scalar("TowerResult_Font_TowerText72", 72.0),
                    (688.0, 258.0),
                    0xFFFF_A500,
                ),
                (
                    "TowerResult_ScoreCount",
                    result.score.to_string(),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (1026.0, 394.0),
                    0xFF000000,
                ),
                (
                    "TowerResult_RemainingLifes",
                    format!(
                        "{} / {}",
                        result.tower_lives_remaining.max(0),
                        result.tower_lives_max.max(0)
                    ),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (1068.0, 490.0),
                    0xFF000000,
                ),
            ] {
                let (x, y) = self.pair_value(key, (default_x, default_y));
                let size = size * gs;
                let width = font.measure_text(&text, size);
                let (fill, outline) = if key == "TowerResult_CurrentFloor" {
                    (color, 0xFF000000)
                } else {
                    (color, 0x00000000)
                };
                if outline != 0 {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &text,
                        (x - width / (2.0 * gs)) * gs,
                        y * gs,
                        size,
                        fill,
                        outline,
                        gs,
                    );
                } else {
                    font.draw_text(frame, &text, (x - width / gs) * gs, y * gs, size, fill);
                }
            }
        }
        self.title_font = title_font;
        if let Some(soul) = &self.tower_soul {
            let (x, y) = self.pair_value("TowerResult_Gauge_Soul", (248.0, 474.0));
            let half_height = (soul.height / 2).max(1);
            soul.blit(
                frame,
                0,
                0,
                soul.width,
                half_height,
                x * gs,
                y * gs,
                soul.width as f32 * gs,
                half_height as f32 * gs,
            );
        }
        self.draw_result_fade(frame, gs, elapsed_ms);
    }

    fn draw_result_fade(&self, frame: &mut Frame, gs: f32, elapsed_ms: f64) {
        let fade = ResultTimeline::new(elapsed_ms, 0.0).fade_alpha();
        if fade <= 0.0 {
            return;
        }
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

    fn pair_value(&self, key: &str, default: (f32, f32)) -> (f32, f32) {
        let mut parts = self
            .values
            .get(key)
            .into_iter()
            .flat_map(|value| value.split(','))
            .filter_map(|value| value.trim().parse::<f32>().ok());
        (
            parts.next().unwrap_or(default.0),
            parts.next().unwrap_or(default.1),
        )
    }

    fn list_or(&self, key: &str, default: &[f32]) -> Vec<f32> {
        let values = self.list(key);
        if values.is_empty() {
            default.to_vec()
        } else {
            values
        }
    }

    fn indexed_pos(&self, key: &str, index: usize) -> (f32, f32) {
        let x = self
            .values
            .get(&format!("{key}_X"))
            .and_then(|value| value.split(',').nth(index))
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(0.0);
        let y = self
            .values
            .get(&format!("{key}_Y"))
            .and_then(|value| value.split(',').nth(index))
            .and_then(|value| value.trim().parse().ok())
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
        tower_type: Option<&str>,
        tower_current_floor: i64,
        tower_total_floors: i64,
    ) {
        if course_index == 5 {
            self.draw_dan_result(frame, gs, result, elapsed_ms);
            return;
        }
        if course_index == 6 {
            self.draw_tower_result(
                frame,
                gs,
                result,
                elapsed_ms,
                tower_type,
                tower_current_floor,
                tower_total_floors,
            );
            return;
        }
        let timeline = ResultTimeline::new(elapsed_ms, result.gauge);
        // OpenTaiko starts its looping panel counters when the result stage is
        // activated, so their phase follows the result clock rather than the
        // session/skin load clock.
        let effect_elapsed_ms = result_effect_elapsed_ms(elapsed_ms);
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
                    let shine_time = effect_elapsed_ms.rem_euclid(1000.0);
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

        if let Some(font) = self.title_font.as_mut() {
            self.song_title.draw(font,frame,title,gs);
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
        let clear_start = if self.gauge_type!=tja_core::GaugeType::Normal {rw as usize} else {(rw as f32 * ((norma - 2.0).max(0.0) / 100.0))
            .round()
            .clamp(0.0, rw as f32) as usize};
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
            let clear_texture = self.gauge_clear.as_ref().unwrap_or(&self.gauge_fill);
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

        // A full normal gauge switches to the animated Rainbow sheet.
        if self.gauge_type==tja_core::GaugeType::Normal && percent >= 100.0 && !self.rainbow.is_empty() {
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

        if self.gauge_type==tja_core::GaugeType::Extreme {
            if let Some(texture)=&self.gauge_killzone {
                let width=(rw as f32*norma/100.*(result.perfect.max(0) as f32/result.total_notes.max(1) as f32).min(1.)) as usize;
                let width=width.min(texture.width.saturating_sub(rx as usize));
                let height=(rh as usize).min(texture.height.saturating_sub(ry as usize));
                if width>0 && height>0 { texture.blit(frame,rx as usize,ry as usize,width,height,
                    gx*gs,gy*gs,width as f32*gs,height as f32*gs); }
            }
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

        let nameplate_position = self.pos("Result_NamePlate", p);
        let nameplate_width = self
            .nameplate
            .as_ref()
            .and_then(NameplateSkin::base_width)
            .unwrap_or(220.0);
        if let Some(character) = &mut self.result_character {
            character.draw(
                frame,
                gs,
                elapsed_ms,
                timeline.mountain_start_ms(),
                result.cleared,
                nameplate_position,
                nameplate_width,
            );
        }
        if let Some(puchi) = &self.puchi {
            puchi.draw_menu(frame, gs, elapsed_ms, (nameplate_position.0 + nameplate_width / 2.0, nameplate_position.1));
        }
        // CActResultParameterPanel mountain block (reference L796-960): once
        // the gauge mountain appears, cleared runs add the cherry-blossom
        // fan, its rotating petals and the panel sparkles; the mood bubble
        // shows for every run regardless of the clear state.
        if let Some(pop) = timeline.mountain_pop_scale() {
            let flower_time = effect_elapsed_ms.floor().rem_euclid(FLOWER_LOOP_MS);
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
                    let center = flower_rotate_center((*sx, *sy), (texture.width, texture.height), gs);
                    texture.blit_rotated_with_opacity_and_tint(
                        frame,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        center.0,
                        center.1,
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
                    let shine_time = effect_elapsed_ms.rem_euclid(PLATE_SHINE_LOOP_MS);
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
            if let Some(texture) = &self.speech_bubble_v2 {
                let mood=if result.all_perfect {5} else if result.full_combo {4} else {
                    speech_bubble_column(result.cleared,false,false,result.gauge)
                };
                let h=texture.height/6;
                let (x,y)=self.pos("Result_Speech_Bubble_V2",p);
                let scale=0.9*pop*gs;
                if h>0 { texture.blit(frame,0,mood*h,texture.width,h,x*gs-texture.width as f32*scale/2.,
                    y*gs-h as f32*scale/2.,texture.width as f32*scale,h as f32*scale); }
                let size=self.speech_font_size*gs;
                let offset=self.speech_text_offset;
                let max_width=self.speech_max_width*gs;
                if let Some(font)=self.title_font.as_mut() {
                    font.draw_outlined_text_fitted(frame,&self.speech_text[mood],(x+offset.0)*gs,
                        (y+offset.1)*gs-size/2.,size,max_width,0xffffffff,0xff000000,open_taiko_outline_radius(size));
                }
            }

        }

        // Source rank is score-based, not inferred from accuracy or a crown.
        let rank = score_rank_with_ceiling(result.score, result.rank_ceiling);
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
        let mod_position = self.pos("Result_ModIcons",p);
        self.mod_icons.draw_result(frame,mod_position,gs,auto_play);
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

fn numbered_textures(directory: &std::path::Path) -> Vec<Texture> {
    (0..64)
        .map(|index| directory.join(format!("{index}.png")))
        .take_while(|path| path.is_file())
        .filter_map(|path| texture::from_file(&path).ok())
        .collect()
}

fn tower_names(directory: &std::path::Path) -> Vec<String> {
    let mut names = std::fs::read_dir(directory)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            path.is_dir()
                .then(|| path.file_name()?.to_str().map(str::to_owned))
                .flatten()
        })
        .collect::<Vec<_>>();
    names.sort();
    names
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
#[path = "../../test-support/counting_allocator.rs"]
mod title_allocations;

#[cfg(test)]
mod tests {
    #[test]
    fn result_prewarm_keeps_lua_clock_unadvanced_and_matches_cold_first_frame() {
        use super::*;
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut warm=ResultSkin::load(&root).unwrap();
        let mut cold=ResultSkin::load(&root).unwrap();
        assert!(warm.result_script.is_some());
        let mut pixels=vec![0;640*360];
        warm.prewarm(&mut Frame::new(&mut pixels,640,360),0.5,"Prewarm real title",3,5,false);
        assert!(warm.result_script.is_some());
        assert_eq!(warm.script_last_ms,None);
        assert!(!warm.script_disabled);
        assert_eq!(warm.song_title.cached.as_ref().unwrap().0,"Prewarm real title");
        let result=tja_core::GameEngine::new(tja_core::TjaCourse::default(),tja_core::GameSettings::default()).result();
        let mut expected=vec![0;640*360];
        warm.draw(&mut Frame::new(&mut pixels,640,360),0.5,&result,"Prewarm real title",3,5,1000.0,false,None,0,0);
        cold.draw(&mut Frame::new(&mut expected,640,360),0.5,&result,"Prewarm real title",3,5,1000.0,false,None,0,0);
        assert!(pixels.iter().any(|p|p&0xFFFFFF!=0));
        assert_eq!(pixels,expected,"warming must not advance synthetic clear-state Lua into the first real frame");
    }

    #[test]
    fn result_title_reads_colors_and_all_source_reference_points() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/result-title-config");
        std::fs::create_dir_all(&root).unwrap();
        for (reference,anchor) in [(0,0.5),(1,0.0),(2,1.0)] {
            std::fs::write(root.join("SkinConfig.ini"),format!("Result_MusicName_X=400\nResult_MusicName_Y=17\nResult_MusicName_MaxSize=240\nResult_MusicName_FontSize=30\nResult_MusicName_ReferencePoint={reference}\nResult_MusicName_ForeColor=#E92742\nResult_MusicName_BackColor=#193544\n")).unwrap();
            let config=super::SkinConfig::load(&root).unwrap();
            let title=super::ResultSongTitle::load(&config);
            assert_eq!(title.position,(400.0,17.0));
            assert_eq!((title.points,title.max_width,title.anchor),(30.0,240.0,anchor));
            assert_eq!(title.colors,(0xFFE92742,0xFF193544));
        }
    }

    #[test]
    fn result_title_preserves_height_colors_and_anchor_when_fitted() {
        use super::*;
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let config=SkinConfig::load(&root).unwrap();
        let mut font=SkinFonts::load(&root,&config).main.unwrap();
        let mut title=ResultSongTitle::load(&config);
        title.position=(480.0,20.0); title.max_width=240.0;title.colors=(0xFFE92742,0xFF193544);
        let output=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/result-title-frames");
        std::fs::create_dir_all(&output).unwrap();
        let mut short_height=0;
        for text in ["ABCD".to_owned(),"ABCD".repeat(15)] {
            title.cached=None;
            for (name,anchor) in [("center",0.5),("left",0.0),("right",1.0)] {
                title.anchor=anchor;
                for gs in [1.0,0.5] {
                    let mut pixels=vec![0;960*200];
                    title.draw(&mut font,&mut Frame::new(&mut pixels,960,200),&text,gs);
                    let texture=&title.cached.as_ref().unwrap().1;
                    assert!(texture.width<=240);
                    let rows=(0..texture.height).filter(|y|texture.pixels[y*texture.width..(y+1)*texture.width].iter().any(|p|p>>24!=0)).collect::<Vec<_>>();
                    let height=rows.last().unwrap()-rows[0]+1;
                    if text.len()==4 {short_height=height;} else {assert_eq!(height,short_height,"horizontal fit must retain glyph height");}
                    assert!(texture.pixels.iter().any(|p|*p==0xFFE92742));
                    assert!(texture.pixels.iter().any(|p|*p==0xFF193544));
                    let mut expected=vec![0;960*200];
                    texture.blit(&mut Frame::new(&mut expected,960,200),0,0,texture.width,texture.height,
                        (480.0-texture.width as f32*anchor)*gs,20.0*gs,texture.width as f32*gs,texture.height as f32*gs);
                    assert_eq!(pixels,expected);
                    std::fs::write(output.join(format!("{name}-{}-{gs}.argb",text.len())),pixels.iter().flat_map(|p|p.to_le_bytes()).collect::<Vec<_>>()).unwrap();
                }
            }
        }
        let old_height=title.cached.as_ref().unwrap().1.height;
        let mut pixels=vec![0;960*200];
        title.draw(&mut font,&mut Frame::new(&mut pixels,960,200),"曲名\n二行目",1.0);
        assert!(title.cached.as_ref().unwrap().1.height>old_height);
        title.colors=(0x00E92742,0x00193544);
        title.draw(&mut font,&mut Frame::new(&mut pixels,960,200),"Opaque fill",1.0);
        assert!(title.cached.as_ref().unwrap().1.pixels.iter().any(|p|*p==0xFFE92742));
        assert!(!title.cached.as_ref().unwrap().1.pixels.iter().any(|p|*p==0xFF193544));
    }

    #[test]
    fn result_title_reuses_its_texture_without_frame_allocations() {
        use super::*;
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let config=SkinConfig::load(&root).unwrap();
        let mut font=SkinFonts::load(&root,&config).main.unwrap();
        let mut title=ResultSongTitle::load(&config);
        let mut pixels=vec![0;1280*120];
        let mut frame=Frame::new(&mut pixels,1280,120);
        title.draw(&mut font,&mut frame,"長い曲名 ABCDEFG 12345",1.0);
        let pointer=title.cached.as_ref().unwrap().1.pixels.as_ptr();
        let allocated=super::title_allocations::count(|| {
            for index in 0..720 {
                title.draw(&mut font,&mut frame,"長い曲名 ABCDEFG 12345",if index%2==0 {1.0}else{0.5});
            }
        });
        assert_eq!(allocated,0);
        assert_eq!(pointer,title.cached.as_ref().unwrap().1.pixels.as_ptr());
        println!("result-title: frames=720 allocations={allocated} retained_textures=1");
    }

    #[test]
    fn result_badge_uses_the_chart_ceiling_instead_of_a_fixed_million() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut skin=super::ResultSkin::load(&root).unwrap();
        let colors=[0xFF110001,0xFF220002,0xFF330003,0xFF440004,0xFF550005,0xFF660006,0xFF770007];
        skin.score_rank_effect=Some(tja_render::Texture::from_argb(70,40,
            (0..40).flat_map(|_| colors.into_iter().flat_map(|color|[color;10])).collect()));
        let engine=tja_core::GameEngine::new(tja_core::TjaCourse::default(),tja_core::GameSettings::default());
        let mut result=engine.result();
        result.rank_ceiling=1_000_020;
        let mut pixels=vec![0;1280*720];
        for (score,expected) in [(1_000_000,colors[5]),(1_000_019,colors[5]),(1_000_020,colors[6])] {
            result.score=score;
            skin.draw(&mut tja_render::Frame::new(&mut pixels,1280,720),1.0,&result,
                "Rank ceiling",3,5,14_000.0,false,None,0,0);
            let (x,y)=skin.pos("Result_ScoreRankEffect",0);
            assert_eq!(pixels[y as usize*1280+x as usize],expected,"score={score}");
        }
    }

    #[test]
    fn optional_result_character_states_do_not_hide_normal_or_panic() {
        let mut actor = super::ResultCharacter {
            frames: [vec![tja_render::Texture::solid(1,1,0xFFFFFFFF)], vec![], vec![], vec![]],
            duration_ms: [1000.0;4], skin_resolution:(1280.0,720.0), chara_resolution:(1280.0,720.0),
            result_offset:(0.0,0.0), failed_in_overlay:false, legacy_art:false, bounds:None,
        };
        let mut pixels=vec![0;16];
        actor.draw(&mut tja_render::Frame::new(&mut pixels,4,4),1.0,0.0,1000.0,true,(0.5,1.0),0.0);
        assert_eq!(pixels[0],0xFFFFFFFF);
        pixels.fill(0);
        actor.draw(&mut tja_render::Frame::new(&mut pixels,4,4),1.0,2000.0,1000.0,true,(0.5,1.0),0.0);
        actor.draw(&mut tja_render::Frame::new(&mut pixels,4,4),1.0,2000.0,1000.0,false,(0.5,1.0),0.0);
        assert!(pixels.iter().all(|pixel|*pixel==0));
    }

    #[test]
    fn result_character_uses_skin_cadence_and_failed_entrance() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/akira-nijiiro");
        let config = crate::config::SkinConfig::load(&dir).unwrap();
        let character = super::ResultCharacter::load(&dir, &config).unwrap();
        assert_eq!(character.frames[0].len(), 28);
        assert_eq!(character.frames[1].len(), 38);
        assert!(character.failed_in_overlay);
        let dedicated = crate::texture::from_file(&dir.join("Graphics/6_Result/Result_Donchan_Normal/0.png")).unwrap();
        assert_eq!(character.frames[0][0].pixels, dedicated.pixels);
        assert_eq!(character.duration_ms[0], 28.0 * 16.0);
        assert!(character.legacy_art);
        let mut character = character;
        let mut actual = vec![0; 1280 * 720];
        character.draw(&mut tja_render::Frame::new(&mut actual, 1280, 720),
            1.0, 0.0, 1000.0, true, (28.0, 621.0), 220.0);
        let mut expected = vec![0; 1280 * 720];
        dedicated.blit(&mut tja_render::Frame::new(&mut expected, 1280, 720),
            0, 0, 400, 400, 2.0, 332.0, 320.0, 320.0);
        assert_eq!(actual, expected, "legacy result art uses its own 0.8 scale and centre anchor");
        assert_eq!(character.frame_at(0.0, 1000.0, true), (0, 0));
        assert_eq!(
            character.frame_at(16.0, 2000.0, true),
            (0, 1)
        );
        assert_eq!(character.frame_at(1000.0, 1000.0, true), (1, 0));
        assert_eq!(character.frame_at(1016.0, 1000.0, true), (1, 1));
        assert_eq!(
            character.frame_at(1100.0, 1000.0, false),
            (2, character.frame_for(2, 100.0, false))
        );
        let entrance = character.duration_ms[2] * (character.frames[2].len() - 1) as f64
            / character.frames[2].len() as f64;
        assert_eq!(
            character.frame_at(1000.0 + entrance + 1.0, 1000.0, false),
            (3, 0)
        );
    }

    #[test]
    fn nijiiro_embedded_yellow_clear_segment_survives_missing_separate_sheet() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut skin = super::ResultSkin::load(&dir).unwrap();
        assert!(skin.gauge_clear.is_none());
        let expected = skin.gauge_fill.pixels[28 * skin.gauge_fill.width + 420];
        assert!((expected >> 16) & 255 > 180 && (expected >> 8) & 255 > 180);
        let result = PlayResultTja {
            rank_ceiling: 1_000_000,
            score: 0,
            perfect: 1,
            good: 0,
            bad: 0,
            roll_hits: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1,
            gauge: 90.0,
            cleared: true,
            total_notes: 1,
            branch: 0,
            full_combo: true,
            all_perfect: false,
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        let mut pixels = vec![0; 1280 * 720];
        skin.draw(&mut tja_render::Frame::new(&mut pixels, 1280, 720), 1.0,
            &result, "Yellow segment", 3, 5, 14_000.0, false, None, 0, 0);
        assert_eq!(pixels[(140 + 28) * 1280 + 57 + 420], expected);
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
        assert_eq!(super::flower_rotate_opacity(60.0, 10.0), 127.0 / 255.0);
        assert_eq!(super::flower_rotate_opacity(110.0, 10.0), 1.0);
        assert_eq!(super::flower_rotate_opacity(400.0, 10.0), 1.0);
        assert_eq!(super::flower_rotate_opacity(450.0, 10.0), 0.6);
        assert_eq!(super::flower_rotate_opacity(460.0, 10.0), 127.0 / 255.0);
        assert_eq!(super::flower_rotate_opacity(510.0, 10.0), 0.0);
        assert_eq!(super::flower_rotate_opacity(1490.0, 10.0), 0.0);
    }

    #[test]
    fn flower_petals_use_source_radians_and_unscaled_center_anchor() {
        assert!((super::flower_rotate_angle_degrees(510.0, 10.0, 5.0) + 15.915494).abs() < 0.0001);
        assert!((super::flower_rotate_angle_degrees(310.0, 10.0, -6.0) - 7.957747).abs() < 0.0001);
        assert_eq!(super::flower_rotate_center((10.0, 20.0), (10, 6), 2.0), (16.0, 37.6));
        assert_eq!(super::flower_rotate_center((10.0, 20.0), (5, 3), 2.0), (19.0, 39.8));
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
            rank_ceiling: 1_000_000,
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
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(
            &mut frame, 1.0, &result, "test", 1, 5, 16000.0, false, None, 0, 0,
        );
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
            rank_ceiling: 1_000_000,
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
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(
            &mut frame, 0.5, &result, "test", 1, 5, 16000.0, false, None, 0, 0,
        );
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
    fn nijiiro_dan_and_tower_results_use_their_dedicated_art() {
        let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        if !dir.exists() {
            return;
        }
        let mut skin = ResultSkin::load(dir).unwrap();
        assert!(skin.dan_song_panel_base.is_some());
        assert!(skin.dan_song_panel_main.is_some());
        assert!(skin.dan_rank.is_some());
        assert!(skin.dan_difficulty_symbol.is_some());
        assert!(skin.dan_level_number.is_some());
        assert!(skin.tower_background.is_some());
        assert!(skin.tower_panel.is_some());

        let mut result = PlayResultTja {
            rank_ceiling: 1_000_000,
            score: 123_456,
            perfect: 120,
            good: 3,
            bad: 1,
            roll_hits: 24,
            mine: 0,
            mine_avoid: 0,
            max_combo: 80,
            gauge: 85.0,
            cleared: true,
            total_notes: 124,
            branch: 0,
            full_combo: false,
            all_perfect: false,
            dan_song_results: Vec::new(),
            dan_exam_results: vec![tja_core::DanExamResult {
                exam: tja_core::DanExam {
                    slot: 1,
                    kind: tja_core::DanExamType::Gauge,
                    red_value: 60,
                    gold_value: 80,
                    less: false,
                },
                song_index: 0,
                song_title: "test".into(),
                value: 85.0,
                status: tja_core::DanExamStatus::BetterSuccess,
            }],
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: Some(tja_core::DanExamStatus::BetterSuccess),
            tower_failed: false,
            tower_lives_remaining: 3,
            tower_lives_max: 5,
        };
        result.dan_song_results = vec![tja_core::DanSongResult {
            title: "Segment One".into(),
            difficulty: 3,
            level: 10,
            score: 90_000,
            perfect: 40,
            good: 2,
            bad: 1,
            roll_hits: 8,
            max_combo: 32,
        }];
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = Frame::new(&mut pixels, 1280, 720);
        skin.draw(
            &mut frame, 1.0, &result, "Dan", 5, 10, 10_000.0, false, None, 9, 10,
        );
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0xFF00_0000));

        result.dan_overall_status = None;
        skin.draw(
            &mut frame,
            1.0,
            &result,
            "Tower",
            6,
            10,
            10_000.0,
            false,
            Some("0"),
            9,
            10,
        );
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0xFF00_0000));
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
            rank_ceiling: 1_000_000,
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
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        skin.draw(
            &mut frame, 1.0, &result, "test", 1, 5, 16000.0, false, None, 0, 0,
        );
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

#[cfg(test)]
mod v2_compatibility_tests {
    #[test]
    fn modern_speech_bubble_uses_six_rows_without_requiring_legacy_art(){
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut skin=super::ResultSkin::load(&root).unwrap();
        skin.speech_bubble=None;skin.result_character=None;skin.result_script=None;
        let colors=[0xff110001,0xff220002,0xff330003,0xff440004,0xff550005,0xff660006];
        skin.speech_bubble_v2=Some(tja_render::Texture::from_argb(20,60,colors.into_iter().flat_map(|color|[color;200]).collect()));
        skin.values.insert("Result_Speech_Bubble_V2_X".into(),"500,500".into());
        skin.values.insert("Result_Speech_Bubble_V2_Y".into(),"500,500".into());
        let engine=tja_core::GameEngine::new(tja_core::TjaCourse::default(),Default::default());let mut result=engine.result();
        for (cleared,gauge,fc,ap,row) in [(false,0.,false,false,0),(false,40.,false,false,1),(true,80.,false,false,2),
            (true,100.,false,false,3),(true,100.,true,false,4),(true,100.,true,true,5)] {
            result.cleared=cleared;result.gauge=gauge;result.full_combo=fc;result.all_perfect=ap;
            let mut pixels=vec![0;1280*720];
            skin.draw(&mut tja_render::Frame::new(&mut pixels,1280,720),1.,&result,"Bubble",3,10,14000.,false,None,0,0);
            assert_eq!(pixels[500*1280+500],colors[row],"mood {row}");
        }
    }
}
