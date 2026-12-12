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

fn dan_song_unplayed(failed_segment: i32, song_index: usize) -> bool {
    failed_segment >= 0 && song_index > failed_segment as usize
}

/// Average luminance of a background texture, sampled sparsely. Used to pick
/// readable legacy dan-result text when a skin ships no colour keys.
fn texture_luma(texture: &Texture) -> f32 {
    let mut sum = 0.0;
    let mut count = 0.0;
    let step = (texture.width.max(1) * texture.height.max(1) / 256).max(1);
    for pixel in texture.pixels.iter().step_by(step) {
        if ((pixel >> 24) & 0xFF) < 128 {
            continue;
        }
        let r = ((pixel >> 16) & 0xFF) as f32;
        let g = ((pixel >> 8) & 0xFF) as f32;
        let b = (pixel & 0xFF) as f32;
        sum += 0.299 * r + 0.587 * g + 0.114 * b;
        count += 1.0;
    }
    if count > 0.0 {
        sum / count
    } else {
        0.0
    }
}

fn plain_exam_name(kind: tja_core::DanExamType) -> &'static str {
    use tja_core::DanExamType::*;
    match kind {
        Gauge => "GAUGE",
        Score => "SCORE",
        Accuracy => "ACCURACY",
        PercentPerfect => "PERFECT %",
        Roll => "ROLLS",
        Hit => "HITS",
        Combo => "COMBO",
        JudgePerfect => "GOOD",
        JudgeGood => "OK",
        JudgeBad => "BAD",
        JudgeAlib => "ADLIB",
        JudgeMine => "MINE",
    }
}

fn exam_value_plain(exam: &tja_core::DanExamResult) -> String {
    let value = exam.value.max(0.0);
    if matches!(
        exam.exam.kind,
        tja_core::DanExamType::Accuracy | tja_core::DanExamType::PercentPerfect
    ) {
        format!("{value:.0}%")
    } else {
        format!("{value:.0}")
    }
}

// Older skins have six pass sprites and no failure sprite; newer sheets have
// seven square cells with failure first.
fn dan_rank_sheet_columns(width: usize, height: usize) -> usize {
    if height > 0 && width == height * 6 {
        6
    } else {
        7
    }
}

/// CStage結果.cs:1218 and :1238: a pass draws cell 2 * comboType + successType + 1, and a failure
/// draws cell 0 (Fugoukaku), whatever the sheet is. A cell past the sheet is blank, as 0.5.3's
/// Rectangle is outside the texture.
fn dan_rank_cell(pass: Option<usize>, combo: usize) -> usize {
    pass.map_or(0, |success| 2 * combo + success + 1)
}

/// Rows per condition page: Dan_Cert.cs DrawExam lays out three rows in each of two columns.
const DAN_C_ROWS_PER_PAGE: usize = 6;

/// CStage結果.cs ftDanDisplaySongInfo: the song row `index` starts at (255, 100 + 183 * index).
fn legacy_song_origin(index: usize) -> (f32, f32) {
    (255.0, 100.0 + 183.0 * index as f32)
}

/// One DrawExam row: an exam slot's record. An individual exam's row shows the last song it was played
/// on, and each earlier song of it is a mini bar (Dan_Cert.cs:580-700).
pub(crate) struct DanCRow<'a> {
    exam: &'a tja_core::DanExamResult,
    /// The earlier songs of the same individual exam, oldest first.
    earlier: Vec<&'a tja_core::DanExamResult>,
}

/// The rows DrawExam(isResult: true) draws: one per exam slot of the record. Individual exams are kept
/// per song, so a slot folds its played songs into one row. The songs no one reached are dropped.
fn dan_c_rows(exams: &[tja_core::DanExamResult], failed_segment: i32) -> Vec<DanCRow<'_>> {
    let mut played: Vec<&tja_core::DanExamResult> = exams
        .iter()
        .filter(|exam| {
            !(exam.exam.individual && dan_song_unplayed(failed_segment, exam.song_index))
        })
        .collect();
    played.sort_by_key(|exam| (exam.exam.slot, exam.song_index));
    let mut rows: Vec<DanCRow<'_>> = Vec::new();
    for exam in played {
        if exam.exam.individual {
            let same_slot = rows
                .iter_mut()
                .rev()
                .find(|row| row.exam.exam.individual && row.exam.exam.slot == exam.exam.slot);
            if let Some(row) = same_slot {
                let previous = std::mem::replace(&mut row.exam, exam);
                row.earlier.push(previous);
                continue;
            }
        }
        rows.push(DanCRow {
            exam,
            earlier: Vec::new(),
        });
    }
    rows
}

/// The 17_DanC sheets DrawExam reads on the result. The sheet cell sizes come from the skin
/// (`Game_DanC_*_Size`, keys 0.5.3 reads too); every position is the fixed Dan_Cert.cs value.
pub(crate) struct DanCArt {
    base: Option<Texture>,
    base_small: Option<Texture>,
    /// Normal, Reach, Clear, Flush, indexed by the gauge type.
    gauge: Vec<Option<Texture>>,
    rainbow: Option<Texture>,
    failed: Option<Texture>,
    number: Option<Texture>,
    number_cell: (u32, u32),
    small_number: Option<Texture>,
    small_number_cell: (u32, u32),
    exam_range: Option<Texture>,
    exam_range_cell: (u32, u32),
    exam_type: Option<Texture>,
    exam_type_size: (u32, u32),
    /// ExamCymbol.png: one 41px strip per song (the icon of an individual exam's row).
    exam_cymbol: Option<Texture>,
    /// Small_ExamCymbol.png: one 28px strip per song (the tag of a mini bar).
    small_cymbol: Option<Texture>,
    small_base: Option<Texture>,
    mini_number: Option<Texture>,
    mini_number_cell: (u32, u32),
}

/// Top-left of digit `k` of the legacy dan score at scale 1. CStage結果.cs:1595
/// passes (x, y) to CActResultParameterPanel.t文字列スコア表示, which calls the
/// centred overload (CTexture.cs:414-417) with (x - 7*33 + 25 + 33k, y + 30):
/// the x is the cell centre, the y is the cell's bottom edge.
fn legacy_score_cell_origin(x: f32, y: f32, k: usize, cell_w: f32, cell_h: f32) -> (f32, f32) {
    let centre_x = x - 7.0 * 33.0 + 25.0 + 33.0 * k as f32;
    (centre_x - cell_w / 2.0, y + 30.0 - cell_h)
}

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

mod draw;

#[cfg(test)]
#[path = "../../../test-support/counting_allocator.rs"]
mod title_allocations;

#[cfg(test)]
mod tests;

mod dan;
#[cfg(test)]
mod v2_compatibility_tests;
pub(crate) use draw::*;

mod dan_c;
pub(crate) use dan_c::*;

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

/// `info.DanGradeChange ~= 0 and info.DanGrade.Title ~= ""`: the grade screen
/// shows when the play earned a grade (independent of the save: a faster-than-
/// 1x play still grades) and that dan grade is new (1) or better (2).
fn dan_grade_screen_available(
    commit: Option<&crate::dan_result::DanBestCommit>,
    graded: bool,
) -> bool {
    graded && commit.is_some_and(|commit| commit.grade_change != 0)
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
    colors: (u32, u32),
    cached: Option<(String, Texture)>,
}

impl ResultSongTitle {
    fn load(config: &SkinConfig) -> Self {
        let scalar = |key, default| {
            config
                .get(key)
                .and_then(|v| v.split(',').next())
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        let color = |key, default| {
            config
                .get(key)
                .and_then(tja_render::ini::parse_hex_color)
                .unwrap_or(default)
        };
        Self {
            position: (
                scalar("Result_MusicName_X", 640.0),
                scalar("Result_MusicName_Y", 30.0),
            ),
            // cap malformed skin dimensions at 8K; validate a larger
            // legitimate title format before raising the bitmap allocation bound.
            points: scalar("Result_MusicName_FontSize", 25.0).clamp(1.0, 1024.0),
            max_width: scalar("Result_MusicName_MaxSize", 660.0).clamp(1.0, 8192.0),
            // CSkin.ReferencePoint: Center=0, Left=1, otherwise Right.
            anchor: config.reference_anchor("Result_MusicName_ReferencePoint"),
            colors: (
                color("Result_MusicName_ForeColor", 0xFFFFFFFF),
                color("Result_MusicName_BackColor", 0xFF000000),
            ),
            cached: None,
        }
    }

    fn draw(&mut self, font: &mut GlyphFont, frame: &mut Frame, title: &str, gs: f32) {
        if self.cached.as_ref().is_none_or(|(text, _)| text != title) {
            let size = open_taiko_text_size(self.points);
            let width = title
                .split('\n')
                .map(|line| font.measure_text(line, size))
                .fold(0.0, f32::max)
                .ceil()
                + 50.0;
            let scale = (self.max_width / width).min(1.0);
            let scale = (scale * 1024.0).floor().max(1.0) / 1024.0;
            // Source adds 50px then removes 25px from each line's height.
            let line_height = font.body_height(size).ceil();
            let height = (line_height * title.split('\n').count() as f32 + 25.0)
                .ceil()
                .min(8192.0) as usize;
            let fitted_width = (width * scale).ceil().min(self.max_width.ceil()) as usize;
            let mut pixels = vec![0; fitted_width * height];
            let mut layer = Frame::new(&mut pixels, fitted_width, height);
            for (line_index, line) in title.split('\n').enumerate() {
                font.draw_outlined_text_scaled(
                    &mut layer,
                    line,
                    25.0 * scale,
                    line_index as f32 * line_height,
                    // Skia constructs the fill from RGB, but retains edge alpha.
                    size,
                    scale,
                    self.colors.0 | 0xFF000000,
                    self.colors.1,
                    open_taiko_outline_radius(size),
                );
            }
            self.cached = Some((
                title.to_owned(),
                Texture::from_argb(fitted_width, height, pixels),
            ));
        }
        let texture = &self.cached.as_ref().unwrap().1;
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            (self.position.0 - texture.width as f32 * self.anchor) * gs,
            self.position.1 * gs,
            texture.width as f32 * gs,
            texture.height as f32 * gs,
        );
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
    speech_text: [String; 6],
    speech_text_offset: (f32, f32),
    speech_font_size: f32,
    speech_max_width: f32,
    gauge_killzone: Option<Texture>,
    gauge_type: tja_core::GaugeType,
    pub values: HashMap<String, String>,
    title_font: Option<GlyphFont>,
    /// Older skins often ship a wider Japanese font separately; the dan result
    /// uses it for condition labels when the main UI font's subset lacks them.
    dan_font: Option<GlyphFont>,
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
    dan_rank: Option<Texture>,
    /// 0.5.3 DanC_ExamRange (以上 / 未満 rows of 27px) and DanC_Small_Number (threshold digits).
    dan_c: DanCArt,
    /// The chart folder's Dan_Plate.png (CStage結果.cs:710), shown on 総合.
    course_plate: Option<Texture>,
    /// Open-World Memories 0.7's `results_dan` module.  Its data files are the
    /// authority for the current result layout and timeline.
    modern_dan: Option<crate::dan_result::ModernDanSkin>,
    dan_ui: crate::dan_result::DanResultUi,
    dan_last_elapsed_ms: f64,
    legacy_verdict_end_ms: f64,
    dan_exam_count: usize,
    dan_title: String,
    dan_grade_available: bool,
    /// The results_dan sound slots already played (bit = slot index in `dan_result_sound_slots`).
    dan_sound_mask: u16,
    dan_previous_status: Option<tja_core::DanExamStatus>,
    dan_page: usize,
    dan_page_manual: bool,
    dan_page_count: usize,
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
    bounds: Option<(u32, u32, u32, u32)>,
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
            (
                "Result_Clear",
                "Result_Donchan_Clear",
                &["10combo", "Normal"][..],
            ),
            (
                "Result_Failed_In",
                "Result_Donchan_Failed_In",
                &["Normal"][..],
            ),
            ("Result_Failed", "Result_Donchan_Failed", &["Normal"][..]),
        ]
        .map(|(modern, legacy, substitutes)| {
            let dedicated = Self::numbered_frames(&character_dir.join(modern));
            if !dedicated.is_empty() {
                return dedicated;
            }
            if config.character_format(skin_dir) != crate::config::SkinFormat::OpenTaiko05 {
                return Self::first_frames(
                    &character_dir,
                    if modern == "Result_Clear" {
                        &["10combo"]
                    } else {
                        &["Normal"]
                    },
                );
            }
            let dedicated =
                Self::numbered_frames(&character_skin.join("Graphics/6_Result").join(legacy));
            if !dedicated.is_empty() {
                return dedicated;
            }
            Self::first_frames(&character_dir, substitutes)
        });
        if frames.iter().all(Vec::is_empty) {
            return None;
        }
        let failed_in_overlay = failed_in_overlay
            || frames[2].first().is_some_and(|path| {
                path.starts_with(character_skin.join("Graphics/6_Result/Result_Donchan_Failed_In"))
            });
        let legacy_art = frames[0].first().is_some_and(|path| {
            path.starts_with(character_skin.join("Graphics/6_Result/Result_Donchan_Normal"))
        });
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
        if frames.iter().all(Vec::is_empty) {
            return None;
        }

        let duration = |key: &str, count: usize| {
            if legacy_art {
                return count as f64 * 16.0;
            }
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
            bounds: config
                .get("Result_Chara_Bounds")
                .map(|_| config.rect4("Result_Chara_Bounds", (0, 0, 0, 0)))
                .filter(|r| r.2 > 0 && r.3 > 0),
        })
    }

    fn frame_for(&self, state: usize, elapsed: f64, looping: bool) -> usize {
        let count = self.frames[state].len();
        if count == 0 {
            return 0;
        }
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
        let entrance = self.duration_ms[2] * self.frames[2].len().saturating_sub(1) as f64
            / self.frames[2].len().max(1) as f64;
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

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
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
        let Some(texture) = self.frames[state].get(index) else {
            return;
        };
        if let Some(bounds) = self.bounds {
            let (x, y, w, h) = crate::fitted_actor_rect(texture, bounds, gs);
            texture.blit(frame, 0, 0, texture.width, texture.height, x, y, w, h);
            return;
        }
        if self.legacy_art {
            // v0.5.1 Result_Donchan: 16ms frames, scale 0.8, point (202,532).
            // t2D中心基準描画 subtracts the unscaled integer half-size.
            let sx = self.skin_resolution.0 / 1280.0 * gs;
            let sy = self.skin_resolution.1 / 720.0 * gs;
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                (202.0 - (texture.width / 2) as f32) * sx,
                (532.0 - (texture.height / 2) as f32) * sy,
                texture.width as f32 * 0.8 * sx,
                texture.height as f32 * 0.8 * sy,
            );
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
    pub fn prewarm(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        course: i32,
        level: i32,
        auto_play: bool,
    ) {
        if let Some(font) = self.title_font.as_mut() {
            for text in &self.speech_text {
                font.prewarm_text(text, self.speech_font_size * gs);
            }
        }
        let synthetic = PlayResultTja {
            regular: Default::default(),
            dan_notes_total: 0,
            rank_ceiling: 1_000_000,
            score: 1_234_567,
            perfect: 340,
            good: 122,
            bad: 56,
            roll_hits: 78,
            mine: 1,
            mine_avoid: 2,
            max_combo: 234,
            gauge: 100.0,
            adlib: 0,
            cleared: true,
            total_notes: 567,
            branch: 1,
            full_combo: false,
            all_perfect: false,
            dan_song_results: Vec::new(),
            dan_exam_results: Vec::new(),
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_song_reached: None,
            dan_overall_status: None,
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        };
        let script = self.result_script.take();
        self.draw(
            frame, gs, &synthetic, title, course, level, 3000.0, auto_play, None, 0, 0,
        );
        self.result_script = script;
    }

    pub fn configure_play_options(&mut self, options: &crate::play_options::PlayOptions) {
        self.mod_icons.configure(options);
    }
    pub fn configure_gauge(&mut self, gauge_type: tja_core::GaugeType) {
        self.gauge_type = gauge_type;
    }
    /// The played chart's folder; its Dan_Plate.png is the course's plate on the dan result.
    pub fn set_dan_course_dir(&mut self, dir: Option<&std::path::Path>) {
        self.course_plate = dir.and_then(|dir| texture::from_file(&dir.join("Dan_Plate.png")).ok());
    }

    /// Open-World Memories `results_dan` input: decide skips the verdict, then
    /// advances to the details and the grade screen; left/right swaps the two
    /// summary views; back leaves the result.  Returns true when the caller
    /// should leave the result screen.
    pub fn dan_result_action(&mut self, action: crate::dan_result::DanResultAction) -> bool {
        let Some(modern) = self.modern_dan.as_ref() else {
            if self.dan_background.is_some() {
                let elapsed = self.dan_last_elapsed_ms;
                if self.dan_ui.clock(elapsed) < self.legacy_verdict_end_ms {
                    match action {
                        crate::dan_result::DanResultAction::Advance => {
                            self.dan_ui.skip_to(elapsed, self.legacy_verdict_end_ms);
                            return false;
                        }
                        crate::dan_result::DanResultAction::Swap => return false,
                        crate::dan_result::DanResultAction::Back => {}
                    }
                }
            } else if !self.dan_page_manual {
                let auto_page = ((self.dan_last_elapsed_ms - 10_000.0).max(0.0) / 5_000.0) as usize;
                self.dan_page = auto_page % self.dan_page_count.max(1);
                self.dan_page_manual = true;
            }
            return match action {
                crate::dan_result::DanResultAction::Back => true,
                crate::dan_result::DanResultAction::Swap => {
                    if self.dan_page_count > 1 {
                        self.dan_page = (self.dan_page + 1) % self.dan_page_count;
                    }
                    false
                }
                crate::dan_result::DanResultAction::Advance => {
                    if self.dan_page + 1 < self.dan_page_count {
                        self.dan_page += 1;
                        false
                    } else {
                        true
                    }
                }
            };
        };
        let title = self.dan_title.clone();
        let elapsed = self.dan_last_elapsed_ms;
        let exams = self.dan_exam_count;
        modern.action(
            &mut self.dan_ui,
            action,
            elapsed,
            exams,
            &title,
            self.dan_grade_available,
        )
    }

    /// results_dan's sounds that are due at `elapsed_ms` (the clock `draw_dan_result` uses) and not yet played, in
    /// OpenTaiko's order. `score` is the play's score (the verdict's new-best check).
    pub fn take_dan_result_sounds(
        &mut self,
        elapsed_ms: f64,
        score: i64,
    ) -> Vec<crate::dan_result::DanResultSound> {
        let Some(modern) = self.modern_dan.as_ref() else {
            return Vec::new();
        };
        let title = self.dan_title.clone();
        let new_best = self.dan_ui.score_saved && score > self.dan_ui.previous_best_score;
        // The fanfare's style is the title's saved grade (`Script.lua` info.DanGrade).
        let style = crate::dan_result::dan_grade(&title).map_or((false, 0), |grade| {
            (grade.gold, (grade.tier as usize).min(2))
        });
        let slots = modern.dan_result_sound_slots(
            self.dan_ui.grade_at_ms,
            self.dan_exam_count,
            &title,
            new_best,
            style,
        );
        let mut due = Vec::new();
        for (index, slot) in slots.iter().enumerate() {
            let bit = 1u16 << index;
            if let Some((at, sound)) = *slot {
                if elapsed_ms >= at && self.dan_sound_mask & bit == 0 {
                    self.dan_sound_mask |= bit;
                    due.push(sound);
                }
            }
        }
        due
    }

    /// Every results_dan sound file (relative to the skin root) and its volume in percent, for loading.
    pub fn dan_result_sound_files(&self) -> Vec<(String, f32)> {
        self.modern_dan
            .as_ref()
            .map_or_else(Vec::new, |modern| modern.dan_result_sound_files())
    }

    /// The file and volume of one results_dan sound.
    pub fn dan_result_sound_file(
        &self,
        sound: crate::dan_result::DanResultSound,
    ) -> Option<(String, f32)> {
        self.modern_dan.as_ref()?.dan_result_sound_file(sound)
    }

    pub fn has_modern_dan_result(&self) -> bool {
        self.modern_dan.is_some()
    }

    /// Debug builds: show one result page (`1` = verdict, `2` = details) with
    /// its swap settled, so a frozen clock draws it without the input/timing
    /// sequence that normally switches pages.
    pub fn set_debug_dan_page(&mut self, page: u8) {
        if self.modern_dan.is_none() {
            return;
        }
        self.dan_ui.view = page.clamp(1, 2);
        self.dan_ui.swap_at_ms = None;
        self.dan_ui.grade_at_ms = None;
        self.dan_ui.finished = false;
    }

    /// The page the dan result is showing: 1 = verdict, 2 = details.
    pub fn dan_result_page(&self) -> u8 {
        self.dan_ui.view
    }

    pub fn set_previous_dan_status(&mut self, status: Option<tja_core::DanExamStatus>) {
        self.dan_previous_status = status;
    }

    pub fn skip_animation(&mut self, gauge: f64) {
        if self.modern_dan.is_some() {
            let title = self.dan_title.clone();
            let Some(modern) = self.modern_dan.as_ref() else {
                return;
            };
            let elapsed = self.dan_last_elapsed_ms;
            let exams = self.dan_exam_count;
            modern.action(
                &mut self.dan_ui,
                crate::dan_result::DanResultAction::Advance,
                elapsed,
                exams,
                &title,
                self.dan_grade_available,
            );
            return;
        }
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
        Self::load_with_packs(dir, None)
    }

    pub fn load_with_packs(
        dir: &std::path::Path,
        judges_pack: Option<u32>,
    ) -> Result<ResultSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/6_Result");
        let module = dir.join("Modules/ROActivities/results_regular/Textures");
        let asset = |name: &str| {
            let legacy = base.join(name);
            let path = if legacy.is_file() {
                legacy
            } else {
                module.join(name)
            };
            texture::from_file(&path)
        };
        let title_font = SkinFonts::load(dir, &config).main;
        let dan_font = GlyphFont::from_file(&dir.join("Fonts/NotoSansJP-Medium.ttf"))
            .ok()
            .or_else(|| GlyphFont::from_file(&dir.join("Fonts/NotoSansJP-Regular.ttf")).ok());
        let nameplate =
            NameplateSkin::exists(dir, &config).then(|| NameplateSkin::load(dir, &config));
        let result_script = if base.join("Script.lua").is_file() {
            // results_regular's background takes the `(timestamp, state)` API (CStageResult.cs:790-793)
            match LuaScript::load_background(&base.join("Script.lua")) {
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
            panel: asset("Panel.png").map_err(|e| e.to_string())?,
            header: asset("Header.png").ok(),
            number: asset("Number.png").map_err(|e| e.to_string())?,
            score_number: asset("Score_Number.png").map_err(|e| e.to_string())?,
            gauge_base: asset("Gauge_Base.png").ok(),
            gauge_fill: asset("Gauge.png").map_err(|e| e.to_string())?,
            gauge_fill_rect: config.rect4("Result_Gauge_Rect", (0, 0, 730, 54)),
            gauge_frame: asset("Gauge_Frame.png").ok(),
            gauge_clear_base: asset("Gauge_Clear_Base.png").ok(),
            gauge_clear: asset("Gauge_Clear.png").ok(),
            rainbow: load_rainbow(&base.join("Rainbow")),
            soul_text: texture::from_file(&config.result_asset_path(dir, "Soul_Text.png")).ok(),
            soul_fire: texture::from_file(&base.join("Result_Soul_Fire.png")).ok(),
            difficulty_bar: texture::from_file(&base.join("DifficultyBar.png")).ok(),
            score_rank_effect: asset("ScoreRankEffect.png").ok(),
            crown_effect: texture::from_file(&config.result_asset_path(dir, "CrownEffect.png"))
                .ok(),
            auto_icon: texture::from_file(&dir.join("Graphics/5_Game/21_ModIcons/Auto.png")).ok(),
            mod_icons: crate::mod_icons::ModIcons::load(dir, &config),
            nameplate,
            flower: texture::from_file(&base.join("Flower/Flower.png")).ok(),
            flower_rotate: (1..=5)
                .filter_map(|index| {
                    texture::from_file(&base.join(format!("Flower/Rotate_{index}.png"))).ok()
                })
                .collect(),
            speech_bubble_v2: texture::from_file(&base.join("Speech_Bubble_V2_Left.png")).ok(),
            speech_text_offset: crate::config_pair_value(
                &config,
                "Result_Speech_Text_Offset",
                (0., 0.),
            ),
            speech_font_size: open_taiko_text_size(
                config.int2("Result_Speech_Text_Size", 60) as f32
            ),
            speech_max_width: config.int2("Result_Speech_Text_MaxWidth", 560) as f32,
            speech_text: {
                let metadata = std::fs::read(config.character_directory(dir).join("Metadata.json"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
                let language = crate::texture::asset_locale();
                std::array::from_fn(|i| {
                    metadata
                        .as_ref()
                        .and_then(|m| m.get("speechtext")?.get(i)?.get("strings"))
                        .and_then(|strings| {
                            strings.get(&language).or_else(|| strings.get("default"))
                        })
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned()
                })
            },
            gauge_killzone: texture::from_file(&base.join("Gauge_Killzone.png")).ok(),
            gauge_type: tja_core::GaugeType::Normal,
            speech_bubble: texture::from_file(&base.join("Speech_Bubble.png")).ok(),
            values: config.values_snapshot(),
            title_font,
            dan_font,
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
            dan_c: DanCArt::load(dir, &config),
            course_plate: None,
            dan_rank: texture::from_file(&dir.join("Graphics/7_DanResult/Rank.png"))
                .or_else(|_| {
                    texture::from_file(
                        &dir.join("Modules/ROActivities/results_dan/Textures/Rank.png"),
                    )
                })
                .ok(),
            modern_dan: crate::dan_result::ModernDanSkin::load_with_judge_pack(dir, judges_pack),
            dan_ui: crate::dan_result::DanResultUi {
                view: 1,
                ..Default::default()
            },
            dan_last_elapsed_ms: 0.0,
            legacy_verdict_end_ms: 0.0,
            dan_exam_count: 0,
            dan_title: String::new(),
            dan_grade_available: false,
            dan_sound_mask: 0,
            dan_previous_status: None,
            dan_page: 0,
            dan_page_manual: false,
            dan_page_count: 1,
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
        let ok = match draw_result {
            Ok(()) => {
                self.script_last_ms = Some(elapsed_ms);
                true
            }
            Err(error) => {
                eprintln!("tja-skin result Lua draw: {error}");
                self.script_disabled = true;
                false
            }
        };
        ok
    }

    fn draw_dan_result(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        title: &str,
        elapsed_ms: f64,
        auto_play: bool,
    ) {
        self.dan_last_elapsed_ms = elapsed_ms;
        self.dan_ui.song_reached = result.dan_song_reached;
        self.dan_exam_count =
            crate::dan_result::grouped_exams(&result.dan_exam_results, result.dan_song_reached)
                .len();
        self.dan_title.clear();
        self.dan_title.push_str(title);
        // The graded screen follows CStageResult's grade change: a new dan (1)
        // or a better gold/FC/AP one (2) on a play that earned a grade. That
        // gate is separate from the save, so a faster-than-1x play keeps no
        // record but still shows its new/better dan.
        let chart = crate::dan_result::current_dan_chart();
        let commit = crate::dan_result::last_dan_commit(&chart);
        let saved = crate::dan_result::dan_play_saved() && !auto_play;
        let graded = crate::dan_result::dan_play_graded() && !auto_play;
        let previous_best = commit
            .as_ref()
            .and_then(|commit| commit.previous.clone())
            .or_else(|| crate::dan_result::dan_best(&chart));
        self.dan_grade_available = dan_grade_screen_available(commit.as_ref(), graded);
        // The nameplate dan before this play, for the grade screen's old dan.
        let previous_nameplate = commit
            .as_ref()
            .and_then(|commit| commit.previous_nameplate_dan.clone())
            .or_else(|| {
                crate::dan_result::nameplate_dan().map(|(title, grade)| {
                    crate::dan_result::DanPreviousDan {
                        title,
                        gold: grade.gold,
                        tier: grade.tier,
                    }
                })
            });
        self.dan_ui.previous_best_score =
            previous_best.as_ref().map_or(0, |best| best.score.max(0));
        self.dan_ui.score_saved = saved;
        self.dan_ui.exam_bests = previous_best
            .as_ref()
            .map(|best| {
                // Indexed by the exam's slot (`exam_best` looks up slot - 1),
                // then by song for a per-song exam.
                let mut slots: Vec<Vec<Option<f64>>> = vec![Vec::new(); 7];
                for exam in &best.exams {
                    let index = (exam.slot as usize).clamp(1, 7) - 1;
                    slots[index] = exam
                        .amounts
                        .iter()
                        .map(|amount| (*amount >= 0).then_some(*amount as f64))
                        .collect();
                }
                slots
            })
            .unwrap_or_default();
        self.dan_ui.previous_dan = previous_nameplate;
        if self.modern_dan.is_some() {
            let Some(modern) = self.modern_dan.as_ref() else {
                return;
            };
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
            modern.draw(
                frame,
                gs,
                &mut self.dan_ui,
                result,
                title,
                elapsed_ms,
                self.title_font.as_mut(),
            );
            if self.dan_ui.grade_at_ms.is_none() {
                if let (Some(nameplate), Some((x, y))) =
                    (&self.nameplate, modern.player_nameplate_position())
                {
                    nameplate.draw_animated(frame, gs, x, y, self.title_font.as_mut(), elapsed_ms);
                }
                if let Some((x, y)) = modern.player_modicons_position() {
                    // results_dan's modicons follows CONFIG:GetAutoStatus (drawPlayer, Script.lua:730-733)
                    self.mod_icons.draw_result(frame, (x, y), gs, auto_play);
                }
            }
            self.draw_modern_grade_character(frame, gs, elapsed_ms, title, result);
            return;
        }
        if self.dan_background.is_none() {
            self.draw_plain_dan_result(frame, gs, result);
            return;
        }
        self.legacy_verdict_end_ms = 8_200.0 + 300.0 * result.dan_song_results.len().max(1) as f64;
        let elapsed_ms = self.dan_ui.clock(elapsed_ms);
        // CStage結果.cs: page 0 is 総合 (the state panel, the judgement counts, the exam rows and the
        // stamp). Every later page is 詳細, three songs each. Swap toggles between 総合 and 詳細.
        let song_pages = result.dan_song_results.len().div_ceil(3).max(1);
        self.dan_page_count = 1 + song_pages;
        let page = self.dan_page % self.dan_page_count;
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
        // CStage結果.cs:1124 draws DanResult_SongPanel_Base at (0, 0) on every page.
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
        // CStage結果.cs:1130 draws Dan_Plate centred at (138, 220) on every page, and the stamp is
        // drawn on every page too (the reference shows both on 総合 and 詳細).
        if let Some(plate) = &self.course_plate {
            let (w, h) = (plate.width as f32, plate.height as f32);
            plate.blit(
                frame,
                0,
                0,
                plate.width,
                plate.height,
                (138.0 - w / 2.0) * gs,
                (220.0 - h / 2.0) * gs,
                w * gs,
                h * gs,
            );
        }
        // CActResultSongBar draws the chart title (DTX.TITLE) at Result_MusicName.
        // CStage結果.cs:1363 draws it after the exam panel, so it stays on top.
        if page == 0 {
            self.draw_legacy_dan_summary(frame, gs, result);
            let rows = dan_c_rows(&result.dan_exam_results, result.dan_failed_segment);
            let notes_done = result.dan_notes_total <= result.perfect + result.good + result.bad;
            self.draw_skin_dan_conditions(frame, gs, &rows, notes_done);
            self.draw_legacy_dan_rank(frame, gs, result, elapsed_ms);
            if let Some(font) = self.title_font.as_mut() {
                self.song_title.draw(font, frame, title, gs);
            }
            // CStage結果.cs:1368-1376: NamePlate.tNamePlateDraw(28, 621) for the player, on every page.
            if let Some(nameplate) = &self.nameplate {
                nameplate.draw_animated(
                    frame,
                    gs,
                    28.0,
                    621.0,
                    self.title_font.as_mut(),
                    elapsed_ms,
                );
            }
            self.draw_result_fade(frame, gs, elapsed_ms);
            return;
        }
        let page = page - 1;
        let song_page_count = result.dan_song_results.len().div_ceil(3).max(1);
        let using_dan_font = self.dan_font.is_some();
        let mut title_font = self.dan_font.take().or_else(|| self.title_font.take());
        for (index, song) in result
            .dan_song_results
            .iter()
            .skip((page % song_page_count) * 3)
            .take(3)
            .enumerate()
        {
            if let Some(panel) = &self.dan_song_panel_main {
                let (x, y) =
                    self.dan_pos("DanResult_SongPanel_Main", index, legacy_song_origin(index));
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
                // CStage結果.cs:1586 draws the song title's TitleTextureKey (white fill, black
                // edge, 24pt → TextSize 31.2, squeezed to 700 wide) with its top-left at the
                // (146, 39) from the song row origin.
                let (x, y) =
                    self.dan_pos("DanResult_SongPanel_Main", index, legacy_song_origin(index));
                let (x, y) = (x + 146.0, y + 39.0);
                let style = crate::fonts::LuaText {
                    anchor: (0.0, 0.0),
                    max_width: 700.0,
                    outline: 0xFF00_0000,
                    path: crate::fonts::TextPath::StringTexture,
                    ..crate::fonts::LuaText::new(
                        if song.title_show { "???" } else { &song.title },
                        (x, y),
                        24.0,
                        0xFFFF_FFFF,
                    )
                };
                crate::fonts::draw_lua_text(font, frame, &style, gs);
            }
            if let Some(symbols) = &self.dan_difficulty_symbol {
                let (x, y) =
                    self.dan_pos("DanResult_SongPanel_Main", index, legacy_song_origin(index));
                let (x, y) =
                    self.dan_pos("DanResult_Difficulty_Cymbol", index, (x + 122.0, y + 46.0));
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
                let (x, y) =
                    self.dan_pos("DanResult_SongPanel_Main", index, legacy_song_origin(index));
                let (x, y) = self.dan_pos("DanResult_Level_Number", index, (x + 128.0, y + 73.0));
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
            // CStage結果.cs:1634-1635 draws the four counts of every song, 0 for one not played.
            let unplayed = dan_song_unplayed(
                result.dan_failed_segment,
                (page % song_page_count) * 3 + index,
            );
            for (key, value) in [
                ("Perfect", if unplayed { 0 } else { song.perfect }),
                ("Good", if unplayed { 0 } else { song.good }),
                ("Miss", if unplayed { 0 } else { song.bad }),
                ("Roll", if unplayed { 0 } else { song.roll_hits }),
            ] {
                let column = ["Perfect", "Good", "Miss", "Roll"]
                    .iter()
                    .position(|name| *name == key)
                    .unwrap_or(0) as f32;
                let (x, y) =
                    self.dan_pos("DanResult_SongPanel_Main", index, legacy_song_origin(index));
                let (x, y) = self.dan_pos(
                    &format!("DanResult_Sections_{key}"),
                    index,
                    (x + 200.0 + 211.0 * column, y + 104.0),
                );
                self.draw_result_small_count(frame, value, 4, x, y, gs);
            }
        }
        if let Some(font) = title_font.as_mut() {
            self.song_title.draw(font, frame, title, gs);
        }
        if using_dan_font {
            self.dan_font = title_font;
        } else {
            self.title_font = title_font;
        }

        self.draw_legacy_dan_rank(frame, gs, result, elapsed_ms);
        if let Some(nameplate) = &self.nameplate {
            nameplate.draw_animated(frame, gs, 28.0, 621.0, self.title_font.as_mut(), elapsed_ms);
        }
        self.draw_result_fade(frame, gs, elapsed_ms);
    }
}
