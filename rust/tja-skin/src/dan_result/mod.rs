//! OpenTaiko 0.7 `Modules/ROActivities/results_dan` renderer.
//!
//! The current 0.7-format result screen is a Lua ROActivity.  Its
//! layout, timeline and textures are data files next to the module, so the
//! native renderer reads the same JSON instead of duplicating coordinates in
//! Rust.  Only the module's documented surface is implemented: the verdict
//! (ticket, stamp, exam tiles), the details sheet (song rows, exam grid, gauge)
//! and the grade screen.  Missing textures stay absent; no other skin's assets
//! are substituted.

use std::path::Path;

use serde_json::Value;
use tja_core::{DanExamResult, DanExamStatus, DanExamType, PlayResultTja};
use tja_render::font::GlyphFont;
use tja_render::gpu::{GpuFilter, GpuSpriteDst};
use tja_render::{BlendMode, Frame, Texture};

use crate::fonts::{open_taiko_outline_radius, open_taiko_text_size};
use crate::nameplate::current_player_name;
use crate::texture;

#[derive(Clone, Debug)]
pub(crate) struct GroupedExam {
    pub(crate) exam: DanExamResult,
    pub(crate) songs: Vec<f64>,
    pub(crate) statuses: Vec<DanExamStatus>,
    pub(crate) worst: DanExamStatus,
}

pub(crate) fn grouped_exams(
    exams: &[DanExamResult],
    song_reached: Option<usize>,
) -> Vec<GroupedExam> {
    let reached = |exam: &DanExamResult| {
        !exam.exam.individual || song_reached.is_none_or(|last| exam.song_index <= last)
    };
    let mut groups: Vec<GroupedExam> = Vec::new();
    for exam in exams {
        let key = (exam.exam.slot, exam.exam.kind, exam.exam.individual);
        if let Some(group) = groups.iter_mut().find(|group| {
            (
                group.exam.exam.slot,
                group.exam.exam.kind,
                group.exam.exam.individual,
            ) == key
        }) {
            group.songs.push(exam.value);
            group.statuses.push(exam.status);
            if reached(exam) && status_rank(exam.status) < status_rank(group.worst) {
                group.worst = exam.status;
            }
            if reached(exam) {
                // `shown = tExamInfo(stPlayRecord.Dan_C[i])`: the last reached
                // song's exam is the one the result presents.
                group.exam = exam.clone();
                group.exam.status = group.worst;
            }
        } else {
            groups.push(GroupedExam {
                exam: exam.clone(),
                songs: vec![exam.value],
                statuses: vec![exam.status],
                worst: exam.status,
            });
        }
    }
    // CStageResult.cs:219-229 presents the exams by slot (for i in 0..cMaxExam), while the chart's
    // EXAM lines can be in another order (a per-song EXAM2 after EXAM3).
    groups.sort_by_key(|group| (group.exam.exam.slot, !group.exam.exam.individual));
    groups
}

fn status_rank(status: DanExamStatus) -> u8 {
    match status {
        DanExamStatus::Failure => 0,
        DanExamStatus::Success => 1,
        DanExamStatus::BetterSuccess => 2,
    }
}

mod best_store;
mod modern_exams;
mod modern_grade;
mod plate;
mod text;
pub use best_store::*;
pub(crate) use modern_grade::*;
pub(crate) use plate::*;
pub use plate::{lua_color, lua_color_channel};
pub(crate) use text::*;

mod modern_rows;
mod modern_ticket;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanResultAction {
    Advance,
    Swap,
    Back,
}

#[derive(Clone, Debug, Default)]
pub struct DanResultUi {
    /// 1 = verdict, 2 = details.
    pub view: u8,
    pub clock_offset_ms: f64,
    pub swap_at_ms: Option<f64>,
    pub grade_at_ms: Option<f64>,
    /// `skip()` on the grade screen before the character lands: the clock at
    /// which the grade jumped straight to its character jump (`jumpNow`).
    pub grade_skip_ms: Option<f64>,
    pub finished: bool,
    /// The saved best score before this play (0 when there was none).
    pub previous_best_score: i64,
    /// `info:IsSaved(0)`: only a saved play can be a new best.
    pub score_saved: bool,
    /// The best amount saved before this play per exam, indexed by the exam's
    /// 1-based slot, then by song for a per-song exam (one entry otherwise).
    pub exam_bests: Vec<Vec<Option<f64>>>,
    /// `info.DanSongReached`: the last played song index (None = all of them).
    pub song_reached: Option<usize>,
    /// `info.PreviousNameplateDan`: the dan on the nameplate before this play,
    /// shown while the grade screen has not put the new one on yet.
    pub previous_dan: Option<DanPreviousDan>,
    /// `PlayStrings.get("song_loading_dan_bg")`: a stage's own dan background,
    /// relative to the skin's `Modules/` folder (the pagoda sets
    /// `Stages/pagoda/Textures/loading/dan.jpg`).
    pub stage_background: Option<String>,
}

/// `LuaResultDanGrade`: the nameplate dan before a play.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DanPreviousDan {
    pub title: String,
    pub gold: bool,
    pub tier: u8,
}

/// The shared `danplate_style` string, keyed by the chart it was stamped for
/// (`PlayStrings.forTitle`).  The pagoda sets it to "rainbow" for its roof
/// floors; a chart with no entry keeps the DANTICKCOLOR tint.
static DAN_PLATE_STYLES: std::sync::OnceLock<
    std::sync::RwLock<std::collections::HashMap<String, String>>,
> = std::sync::OnceLock::new();

fn dan_plate_styles() -> &'static std::sync::RwLock<std::collections::HashMap<String, String>> {
    DAN_PLATE_STYLES.get_or_init(|| std::sync::RwLock::new(std::collections::HashMap::new()))
}

/// `SHARED:SetSharedString("danplate_style", ...)` + `PlayStrings.stamp()`:
/// the style applies to the chart title it was set for.
pub fn set_danplate_style(title: &str, style: &str) {
    let mut styles = dan_plate_styles()
        .write()
        .unwrap_or_else(|error| error.into_inner());
    if style.is_empty() {
        styles.remove(title);
    } else {
        styles.insert(title.to_owned(), style.to_owned());
    }
}

fn danplate_style_is_rainbow(title: &str) -> bool {
    dan_plate_styles()
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .get(title)
        .is_some_and(|style| style == "rainbow")
}

/// `gradeCharacters()`: the dan plate's characters (the title's first four),
/// drawn as the grade screen's kanji and put on the nameplate.
pub(crate) fn grade_characters(title: &str) -> Vec<char> {
    title.chars().take(4).collect()
}

/// The dan clear value of a play (`CStageResult.cs:376-405`): 1 red pass,
/// 2 gold pass, 3/4 full combo, 5/6 all perfect — gold is the even value and
/// the nameplate tier is `(clearValue - 1) / 2`.
pub fn dan_clear_value(status: tja_core::DanExamStatus, bad: i64, good: i64) -> u8 {
    use tja_core::DanExamStatus;
    if status == DanExamStatus::Failure {
        return 0;
    }
    let mut value = 1;
    if status == DanExamStatus::BetterSuccess {
        value += 1;
    }
    if bad == 0 {
        value += 2;
        if good == 0 {
            value += 2;
        }
    }
    value
}

/// `Shortcuts.speed()`'s dan note (`standard_dan.lua:752-755`): a speed other
/// than 1x keeps no record, and a slower one earns no dan grade either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanSpeedNotice {
    /// `DANSELECT_NOT_RECORDED`: "Not recorded" (a faster speed).
    NotRecorded,
    /// `DANSELECT_NO_GRADE`: "Not recorded, no dan grade" (a slower speed).
    NotRecordedNoGrade,
}

impl DanSpeedNotice {
    /// The skin string the dan select resolves for the note.
    pub fn string_key(self) -> &'static str {
        match self {
            Self::NotRecorded => "DANSELECT_NOT_RECORDED",
            Self::NotRecordedNoGrade => "DANSELECT_NO_GRADE",
        }
    }
}

/// The dan select's speed note; `None` at 1x, where `shortcuts:drawSpeed`
/// draws nothing.
pub fn dan_speed_notice(speed: f64) -> Option<DanSpeedNotice> {
    if speed == 1.0 {
        None
    } else if speed < 1.0 {
        Some(DanSpeedNotice::NotRecordedNoGrade)
    } else {
        Some(DanSpeedNotice::NotRecorded)
    }
}

/// Whether a dan play at this speed enters the records and can earn a grade
/// (`DBSaves.RegisterPlay` with `ModIcons.tPlayIsStock`): only 1x is saved.
pub fn dan_speed_keeps_record(speed: f64) -> bool {
    speed == 1.0
}

/// A numeric line of a session's layout ini (`PlayerSettings`' `key=value`).
fn layout_number(layout: &str, key: &str) -> Option<f64> {
    layout
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(name, value)| {
            (name.trim() == key)
                .then(|| value.trim().parse::<f64>().ok())
                .flatten()
        })
        .filter(|value| value.is_finite())
}

/// `Shortcuts.speed()` / `PlayOptions::song_speed`: a positive
/// `user_playback_rate` layout value overrides the option row, exactly as
/// `Session::new_*` resolves it.
pub fn dan_play_speed(options: &crate::play_options::PlayOptions, layout: &str) -> f64 {
    layout_number(layout, "user_playback_rate")
        .filter(|rate| *rate > 0.0)
        .map(|rate| rate.clamp(0.1, 20.0))
        .unwrap_or_else(|| options.song_speed())
}

/// `ModIcons.tPlayIsStock`: the stock dan mods (speed 1x, ScrollSpeed default,
/// no fun/just/stealth/random/timing/auto).  Values follow PlayOptions:
/// 0 scroll, 1 stealth, 2/3 random, 4 timing, 5 just, 8 auto, 9 song speed,
/// 11 fun.
pub fn dan_play_is_stock(options: &crate::play_options::PlayOptions) -> bool {
    let v = options.values;
    v[0] == 1
        && v[1] == 0
        && v[2] == 0
        && v[3] == 0
        && v[4] == 2
        && v[5] == 0
        && v[8] == 0
        && v[9] == 5
        && v[11] == 0
}

/// `DBSaves.RegisterPlay`'s dan gate: not auto, stock mods, training off and
/// the song at 1x (another speed keeps no record; `standard_dan.lua:752-755`).
pub fn dan_play_enters_save(
    auto_play: bool,
    options: &crate::play_options::PlayOptions,
    layout: &str,
) -> bool {
    !auto_play
        && dan_play_is_stock(options)
        && dan_speed_keeps_record(dan_play_speed(options, layout))
        && layout_number(layout, "training_mode").is_none_or(|mode| mode <= 0.0)
}

/// `CModBalancing`'s SCORE multiplier (`PlayOptions::multipliers().0`) with the
/// layout's playback rate applied: below 1 is an assisted clear.
pub fn dan_play_score_multiplier(options: &crate::play_options::PlayOptions, layout: &str) -> f64 {
    let speed = dan_play_speed(options, layout).min(2.0);
    let timing = options.values[4] as f64 - 2.0;
    let justice = options.values[5];
    (speed.powf(1.3).min(1.0)
        * if justice == 2 { 0.6 } else { 1.0 }
        * (1.0 + timing * 0.2).min(1.0))
    .min(1.0)
}

/// `CStageResult`'s dan grade gate: not auto, not a replay (Pocket has none),
/// a persistent chart id (always) and `!assistedClear` — no score-lowering
/// mod. A slower song is assisted (no grade); a faster one keeps no record but
/// still earns the new/better grade.
pub fn dan_play_earns_grade(
    auto_play: bool,
    options: &crate::play_options::PlayOptions,
    layout: &str,
) -> bool {
    !auto_play
        && layout_number(layout, "training_mode").is_none_or(|mode| mode <= 0.0)
        && dan_play_score_multiplier(options, layout) >= 1.0
}

/// `SaveFile.CDanTitle`: the dan grade a player holds for one title.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DanGrade {
    pub gold: bool,
    /// 0 = Clear, 1 = Full Combo, 2 = All Perfect.
    pub tier: u8,
}

impl DanGrade {
    pub fn from_clear_value(value: u8) -> Option<Self> {
        if value == 0 {
            return None;
        }
        Some(Self {
            gold: value.is_multiple_of(2),
            tier: (value - 1) / 2,
        })
    }
}

/// `BestPlayRecords.CBestPlayRecord` as the dan result and the dan select use
/// it: the score, the DanExam1..7 best amounts and whether the play was saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DanBest {
    pub score: i64,
    pub saved: bool,
    /// Per-slot best amounts, one entry per song for a per-song exam.
    pub exams: Vec<DanExamBest>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DanExamBest {
    pub slot: u8,
    pub individual: bool,
    pub less: bool,
    pub amounts: Vec<i32>,
}

/// What one recorded dan play changed, for the result screen and the nameplate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DanBestCommit {
    /// The record as it was before this play (`bestBefore`).
    pub previous: Option<DanBest>,
    /// `danGradeChange`: 0 none, 1 a new dan, 2 a better one (`CStageResult.cs:431`).
    pub grade_change: u8,
    /// The dan grade after the play (`info:GetDanGrade()`).
    pub grade: Option<DanGrade>,
    /// The nameplate dan after `tSetNameplateDan`, and the grade before it.
    pub nameplate_dan: Option<String>,
    pub previous_nameplate_dan: Option<DanPreviousDan>,
}

#[derive(Default)]
pub(crate) struct DanBestStore {
    bests: std::collections::HashMap<String, DanBest>,
    /// `CDanTitle` per dan title: gold flag and FC/AP tier.
    grades: std::collections::HashMap<String, DanGrade>,
    /// `SaveFile.data.Dan/DanGold/DanType`: the nameplate's equipped dan.
    nameplate: Option<(String, DanGrade)>,
}

static DAN_BEST_STORE: std::sync::OnceLock<std::sync::Mutex<DanBestStore>> =
    std::sync::OnceLock::new();
/// The commit of the play the result screen is showing (`chart key, commit`),
/// taken before the result info is built like `CStageResult`'s save.
static LAST_DAN_COMMIT: std::sync::OnceLock<std::sync::Mutex<Option<(String, DanBestCommit)>>> =
    std::sync::OnceLock::new();

fn last_commit_cell() -> &'static std::sync::Mutex<Option<(String, DanBestCommit)>> {
    LAST_DAN_COMMIT.get_or_init(|| std::sync::Mutex::new(None))
}

/// The commit recorded for `chart_key` by the last play (None when the play
/// was not registered, so the screen shows no new best / grade).
pub fn last_dan_commit(chart_key: &str) -> Option<DanBestCommit> {
    last_commit_cell()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_ref()
        .filter(|(key, _)| key == chart_key)
        .map(|(_, commit)| commit.clone())
}
static DAN_BEST_PATH: std::sync::OnceLock<std::sync::Mutex<Option<std::path::PathBuf>>> =
    std::sync::OnceLock::new();
/// The dan chart the result screen is showing (`info.Title` lookup key).
static DAN_CURRENT_CHART: std::sync::OnceLock<std::sync::RwLock<String>> =
    std::sync::OnceLock::new();
/// `IsScoreValid[0]`: this play may enter the save (non-auto, stock mods, a
/// persistent chart id).
static DAN_PLAY_SAVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `CStageResult`'s dan grade gate, separate from the save: non-auto, no
/// score-lowering mod (`!assistedClear`). A faster-than-1x song keeps no
/// record but can still earn a new/better dan.
static DAN_PLAY_GRADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl DanResultUi {
    pub fn clock(&self, elapsed_ms: f64) -> f64 {
        if elapsed_ms.is_finite() {
            (elapsed_ms + self.clock_offset_ms).max(0.0)
        } else {
            self.clock_offset_ms.max(0.0)
        }
    }

    pub fn skip_to(&mut self, elapsed_ms: f64, moment_ms: f64) {
        let target = (moment_ms - elapsed_ms.max(0.0)).max(self.clock_offset_ms);
        self.clock_offset_ms = target;
    }
}

/// The sounds of results_dan (`Script.lua`: `play(name)` and the fanfare), named as in its `Config/animation.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanResultSound {
    /// The verdict's new-best jingle (`sounds.best`).
    Best,
    /// The verdict's stamp (`sounds.rank`).
    Rank,
    /// The grade's flash (`sounds.flash`).
    Flash,
    /// One Don per kanji of the grade's title (`sounds.dong`).
    Dong,
    /// The grade's fanfare for its style (`fanfares.red` / `fanfares.gold` by tier).
    Fanfare { gold: bool, tier: usize },
    /// The grade's title jingle (`sounds.title`).
    Title,
}

/// Fixed slots of [`ModernDanSkin::dan_result_sound_slots`]: best, rank, flash, four Dons, fanfare, title.
pub const DAN_RESULT_SOUND_SLOTS: usize = 9;

/// The module's directory in a skin, where `animation.json`'s sound files are relative to.
pub const RESULTS_DAN_MODULE: &str = "Modules/ROActivities/results_dan";

#[derive(Debug, Default)]
#[allow(dead_code)]
pub struct ModernDanSkin {
    layout: Value,
    animation: Value,
    strings: [Option<Value>; 2],
    rank: Option<Texture>,
    ticket: Option<Texture>,
    sheet: Option<Texture>,
    song: Option<Texture>,
    song_nb: Option<Texture>,
    gauge: Option<Texture>,
    exam_bar: Option<Texture>,
    exam_bar_long: Option<Texture>,
    exam_value: Option<Texture>,
    exam_range: Option<Texture>,
    exam_tile: Option<Texture>,
    fill_end: Option<Texture>,
    fill_body: Option<Texture>,
    sticker: Option<Texture>,
    sparkle: Option<Texture>,
    diff: Vec<Option<Texture>>,
    back: Vec<Option<Texture>>,
    scroll: Vec<Option<Texture>>,
    scroll_gold: Vec<Option<Texture>>,
    roller: Option<Texture>,
    glow: Option<Texture>,
    flare: Option<Texture>,
    glitter: Option<Texture>,
    plate: Option<DanPlate>,
    /// The selected notes skin's judge words, one canvas per frame
    /// (`buildJudgeWords`: the frame pasted with its padding, the rows outside
    /// the cell cut away), for the detail sheet's Good/OK/Bad/Rolls stickers.
    judge_words: Vec<Option<Texture>>,
    /// One judge cell's height (`judgeCellH`), the stickers' word scale base.
    judge_cell_h: usize,
    /// The nameplate module layout used by the grade screen.
    nameplate_layout: Value,
    nameplate_base: Option<Texture>,
    nameplate_player: Option<Texture>,
    nameplate_dan_base: Option<Texture>,
    nameplate_title: Option<Texture>,
    nameplate_dan_plate: Option<Texture>,
    nameplate_dan_gradation: Vec<Option<Texture>>,
    /// The skin root, to resolve a stage's `song_loading_dan_bg` path.
    skin_root: std::path::PathBuf,
    /// Stage backgrounds decoded on demand, keyed by their module path.
    stage_backgrounds:
        std::cell::RefCell<std::collections::HashMap<String, Option<std::sync::Arc<Texture>>>>,
}

/// One sparkle of the rainbow plate's glitter (`Rainbow.glitter` state).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DanGlitter {
    u: f64,
    v: f64,
    age: f64,
    life: f64,
    scale: f64,
    rot: f64,
    spin: f64,
}

/// `Rainbow.glitter`'s spawn, taking the values danplate leaves out from
/// `Lib/Config/Rainbow`: `life = life_s + life_range_s * rand`,
/// `s = scale_min + scale_range * rand`, `rot = rand * rot_range_deg` and
/// `spin = (rand * 2 - 1) * spin_deg_per_s`.
fn glitter_particle(seed: f64, layout: &Value, animation: &Value) -> DanGlitter {
    // Deterministic hashes stand in for Lua's random: the module never
    // replays a frame, so only the ranges have to match.
    let rand = |salt: f64| {
        ((seed * 12.9898 + salt * 78.233).sin() * 43758.5453)
            .fract()
            .abs()
    };
    let glitter = &animation["glitter"];
    let look = &layout["glitter"];
    DanGlitter {
        u: rand(1.0),
        v: rand(2.0),
        age: 0.0,
        life: json_f64(glitter, "life_s", 0.45)
            + json_f64(glitter, "life_range_s", 0.4) * rand(3.0),
        scale: json_f64(look, "scale_min", 0.6) + json_f64(look, "scale_range", 0.4) * rand(4.0),
        rot: rand(5.0) * json_f64(look, "rot_range_deg", 90.0),
        spin: (rand(6.0) * 2.0 - 1.0) * json_f64(glitter, "spin_deg_per_s", 120.0),
    }
}

impl ModernDanSkin {
    pub fn load(dir: &Path) -> Option<Self> {
        Self::load_with_judge_pack(dir, None)
    }

    pub fn load_with_judge_pack(dir: &Path, judge_pack: Option<u32>) -> Option<Self> {
        let root = dir.join("Modules/ROActivities/results_dan");
        if !root.join("Script.lua").is_file() {
            return None;
        }
        let layout = std::fs::read(root.join("Config/layout.json")).ok()?;
        let animation = std::fs::read(root.join("Config/animation.json")).ok()?;
        let layout: Value = serde_json::from_slice(&layout).ok()?;
        let animation: Value = serde_json::from_slice(&animation).ok()?;
        let textures = root.join("Textures");
        let judge_packs =
            crate::PackFiles::for_pack(&dir.join("Graphics/5_Game/Judges Skin"), judge_pack);
        let judge = judge_packs
            .texture("Judge.png")
            .or_else(|| path_texture(&dir.join("Graphics/5_Game"), "Judge.png"));
        let judge_frames = judge_packs
            .file("Definition.json")
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|json| json.get("JudgeFrames").and_then(Value::as_u64))
            .unwrap_or(5)
            .clamp(1, 64) as usize;
        let judge_padding = 4usize;
        let (judge_words, judge_cell_h) =
            build_judge_words(judge.as_ref(), judge_frames, judge_padding);
        let nameplate_root = dir.join("Modules/ROActivities/nameplate");
        let nameplate_layout = std::fs::read(nameplate_root.join("Config/layout.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        let nameplate_textures = nameplate_root.join("Textures");
        Some(Self {
            layout,
            animation,
            strings: texture::skin_strings(dir, "dan_results.json"),
            rank: path_texture(&textures, "Rank.png"),
            ticket: path_texture(&textures, "StatePanel_Main.png"),
            sheet: path_texture(&textures, "Sheet/Contents.png"),
            song: path_texture(&textures, "Sheet/DanSong.png"),
            song_nb: path_texture(&textures, "Sheet/DanSongNb.png"),
            gauge: path_texture(&textures, "Sheet/Gauge.png"),
            exam_bar: path_texture(&textures, "Sheet/DanExam.png"),
            exam_bar_long: path_texture(&textures, "Sheet/DanExamLong.png"),
            exam_value: path_texture(&textures, "Sheet/ExamValue.png"),
            exam_range: path_texture(&textures, "Sheet/ExamRange.png"),
            exam_tile: path_texture(&textures, "Sheet/ExamTile.png"),
            fill_end: path_texture(&textures, "Tag/fill_end.png"),
            fill_body: path_texture(&textures, "Tag/fill_body.png"),
            sticker: path_texture(&textures, "Tag/sticker.png"),
            sparkle: path_texture(&textures, "Tag/sparkle.png"),
            diff: (0..=4)
                .map(|index| path_texture(&textures, &format!("Sheet/DanSongDiff_{index}.png")))
                .collect(),
            back: ["Silver", "Gold", "Rainbow"]
                .iter()
                .map(|name| path_texture(&textures, &format!("Grade/Back_{name}.png")))
                .collect(),
            scroll: [
                "Scroll_Red_Pass.png",
                "Scroll_Red_FullCombo.png",
                "Scroll_Red_Perfect.png",
            ]
            .iter()
            .map(|name| path_texture(&textures, &format!("Grade/{name}")))
            .collect(),
            scroll_gold: [
                "Scroll_Gold_Pass.png",
                "Scroll_Gold_FullCombo.png",
                "Scroll_Gold_Perfect.png",
            ]
            .iter()
            .map(|name| path_texture(&textures, &format!("Grade/{name}")))
            .collect(),
            roller: path_texture(&textures, "Grade/Scroll_Roller.png"),
            glow: path_texture(&textures, "Grade/glow.png"),
            flare: path_texture(&textures, "Grade/flare.png"),
            glitter: path_texture(&textures, "Grade/glitter.png"),
            plate: DanPlate::load(dir),
            judge_words,
            judge_cell_h,
            nameplate_layout,
            nameplate_base: path_texture(&nameplate_textures, "Base.png"),
            nameplate_player: path_texture(&nameplate_textures, "1P.png"),
            nameplate_dan_base: path_texture(&nameplate_textures, "Dan_Base.png"),
            nameplate_title: path_texture(&nameplate_textures, "Title/0/0.png"),
            nameplate_dan_plate: path_texture(&nameplate_textures, "Title_Dan/0.png"),
            nameplate_dan_gradation: ["Clear", "FC", "AP"]
                .iter()
                .map(|name| path_texture(&nameplate_textures, &format!("Dan_{name}.png")))
                .collect(),
            skin_root: dir.to_path_buf(),
            stage_backgrounds: std::cell::RefCell::new(std::collections::HashMap::new()),
        })
    }

    fn verdict(&self) -> &Value {
        &self.layout["verdict"]
    }

    fn details(&self) -> &Value {
        &self.layout["details"]
    }

    fn tile(&self) -> &Value {
        &self.layout["tile"]
    }

    fn grade(&self) -> &Value {
        &self.layout["grade"]
    }

    fn verdict_animation(&self) -> &Value {
        &self.animation["verdict"]
    }

    fn grade_animation(&self) -> &Value {
        &self.animation["grade"]
    }

    pub fn timeline_done_ms(&self, exams: usize) -> f64 {
        let a = self.verdict_animation();
        let tiles = json_f64(a, "tiles_at", 950.0)
            + exams.saturating_sub(1) as f64 * json_f64(a, "tile_step", 110.0)
            + json_f64(a, "tile_ms", 280.0);
        tiles
            + json_f64(a, "stamp_delay", 250.0)
            + json_f64(a, "stamp_ms", 260.0)
            + json_f64(a, "end_delay", 300.0)
    }

    /// results_dan's sound slots as clock times from the result's start, in OpenTaiko's timing: the verdict's
    /// best and stamp (`Script.lua` buildIntro and updateIntro), then the grade's flash, its Dons, its fanfare and
    /// its title (updateGrade). The grade's times run from `grade_at` (the clock the grade screen started). A slot
    /// that does not apply is `None`; the index is the sound's bit in the session's played mask.
    pub fn dan_result_sound_slots(
        &self,
        grade_at: Option<f64>,
        exams: usize,
        title: &str,
        new_best: bool,
        style: (bool, usize),
    ) -> [Option<(f64, DanResultSound)>; DAN_RESULT_SOUND_SLOTS] {
        let a = self.verdict_animation();
        let g = self.grade_animation();
        let mut slots = [None; DAN_RESULT_SOUND_SLOTS];
        if new_best {
            slots[0] = Some((json_f64(a, "best_at", 750.0), DanResultSound::Best));
        }
        // buildIntro: stamp = the last tile + tile_ms + stamp_delay.
        let last_tile = json_f64(a, "tiles_at", 950.0)
            + exams.saturating_sub(1) as f64 * json_f64(a, "tile_step", 110.0);
        slots[1] = Some((
            last_tile + json_f64(a, "tile_ms", 280.0) + json_f64(a, "stamp_delay", 250.0),
            DanResultSound::Rank,
        ));
        if let Some(grade_at) = grade_at {
            let count = title.chars().count().clamp(1, 4);
            let kanji_at = |index: usize| {
                grade_at
                    + json_f64(g, "kanji_at", 900.0)
                    + index as f64 * json_f64(g, "kanji_step", 700.0)
            };
            let slam = json_f64(g, "slam_ms", 200.0);
            slots[2] = Some((
                grade_at + json_f64(g, "glow_at", 100.0),
                DanResultSound::Flash,
            ));
            for index in 0..count {
                slots[3 + index] = Some((kanji_at(index) + slam, DanResultSound::Dong));
            }
            // updateGrade: g.rise = the last kanji + slam_ms + scroll_delay, where the fanfare starts.
            let rise = kanji_at(count - 1) + slam + json_f64(g, "scroll_delay", 450.0);
            slots[7] = Some((
                rise,
                DanResultSound::Fanfare {
                    gold: style.0,
                    tier: style.1,
                },
            ));
            slots[8] = Some((self.grade_title_ms(grade_at, title), DanResultSound::Title));
        }
        slots
    }

    /// The sound's file (relative to the skin root) and its volume in percent, from `Config/animation.json`.
    pub fn dan_result_sound_file(&self, sound: DanResultSound) -> Option<(String, f32)> {
        let (file, volume) = match sound {
            DanResultSound::Best => self.named_sound("best")?,
            DanResultSound::Rank => self.named_sound("rank")?,
            DanResultSound::Flash => self.named_sound("flash")?,
            DanResultSound::Dong => self.named_sound("dong")?,
            DanResultSound::Title => self.named_sound("title")?,
            DanResultSound::Fanfare { gold, tier } => {
                let fanfares = &self.animation["fanfares"];
                let names = fanfares[if gold { "gold" } else { "red" }].as_array()?;
                let name = names.get(tier)?.as_str()?;
                (
                    format!("Sounds/Grade/fanfare_{name}.ogg"),
                    fanfares["volume"].as_f64()?,
                )
            }
        };
        Some((format!("{RESULTS_DAN_MODULE}/{file}"), volume as f32))
    }

    /// Every file results_dan can play, for loading once: the named sounds and the fanfares of both styles.
    pub fn dan_result_sound_files(&self) -> Vec<(String, f32)> {
        let mut sounds = vec![
            DanResultSound::Best,
            DanResultSound::Rank,
            DanResultSound::Flash,
            DanResultSound::Dong,
            DanResultSound::Title,
        ];
        for gold in [false, true] {
            for tier in 0..3 {
                sounds.push(DanResultSound::Fanfare { gold, tier });
            }
        }
        sounds
            .into_iter()
            .filter_map(|sound| self.dan_result_sound_file(sound))
            .collect()
    }

    fn named_sound(&self, key: &str) -> Option<(String, f64)> {
        let sound = &self.animation["sounds"][key];
        Some((
            sound["file"].as_str()?.to_string(),
            sound["volume"].as_f64()?,
        ))
    }

    fn grade_times(&self, clock: f64, title: &str) -> Vec<f64> {
        let g = self.grade_animation();
        let count = title.chars().count().clamp(1, 4);
        (0..count)
            .map(|index| {
                clock
                    + json_f64(g, "kanji_at", 900.0)
                    + index as f64 * json_f64(g, "kanji_step", 700.0)
            })
            .collect()
    }

    pub fn grade_done_ms(&self, grade_at: f64, title: &str) -> f64 {
        let g = self.grade_animation();
        let kanji = self
            .grade_times(grade_at, title)
            .last()
            .copied()
            .unwrap_or(grade_at);
        kanji
            + json_f64(g, "slam_ms", 200.0)
            + json_f64(g, "scroll_delay", 450.0)
            + json_f64(g, "rise_ms", 500.0)
            + json_f64(g, "unroll_ms", 450.0)
            + json_f64(g, "hold_ms", 2200.0)
            + json_f64(g, "fade_ms", 450.0)
            + json_f64(g, "jump_delay", 100.0)
            + json_f64(g, "jump_ms", 650.0)
            + json_f64(g, "title_delay", 650.0)
            + json_f64(g, "title_ms", 900.0)
    }

    pub fn action(
        &self,
        ui: &mut DanResultUi,
        action: DanResultAction,
        elapsed_ms: f64,
        exams: usize,
        title: &str,
        grade_available: bool,
    ) -> bool {
        let clock = ui.clock(elapsed_ms);
        match action {
            DanResultAction::Back => {
                ui.finished = true;
                true
            }
            DanResultAction::Swap => {
                if ui.grade_at_ms.is_some() || clock < self.timeline_done_ms(exams) {
                    return false;
                }
                let swap_ms = json_f64(&self.animation, "swap_ms", 640.0);
                if ui
                    .swap_at_ms
                    .is_some_and(|started| clock - started < swap_ms)
                {
                    return false;
                }
                ui.view = if ui.view == 2 { 1 } else { 2 };
                ui.swap_at_ms = Some(clock);
                false
            }
            DanResultAction::Advance => {
                let done = self.timeline_done_ms(exams);
                if ui.grade_at_ms.is_none() && clock < done {
                    ui.skip_to(elapsed_ms, done);
                    return false;
                }
                if let Some(grade_at) = ui.grade_at_ms {
                    // results_dan: before the character lands a decide is
                    // skip(), which jumps straight to it (`jumpNow`); once it
                    // has landed both skip() and advance() return false, so the
                    // next decide leaves the screen.
                    let jump = ui
                        .grade_skip_ms
                        .unwrap_or_else(|| self.grade_jump_ms(grade_at, title));
                    if clock < jump {
                        ui.grade_skip_ms = Some(clock);
                        return false;
                    }
                    ui.finished = true;
                    return true;
                }
                if ui.view == 1 {
                    ui.view = 2;
                    ui.swap_at_ms = Some(clock);
                    return false;
                }
                if ui.view == 2 {
                    if !grade_available {
                        ui.finished = true;
                        return true;
                    }
                    ui.grade_at_ms = Some(clock);
                }
                false
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        ui: &mut DanResultUi,
        result: &PlayResultTja,
        title: &str,
        elapsed_ms: f64,
        mut font: Option<&mut GlyphFont>,
    ) {
        let clock = ui.clock(elapsed_ms);
        // A stage's own dan background covers the screen behind everything
        // (`PlayStrings.get("song_loading_dan_bg")`, the grade screen shows it
        // too).
        self.draw_stage_background(frame, gs, ui);
        // The screens before the grade fade out over fade_out_ms while its
        // background floods in; the grade is then drawn over them.
        let fade = ui.grade_at_ms.map_or(1.0, |grade_at| {
            1.0 - ease_out(
                ((clock - grade_at)
                    / json_f64(self.grade_animation(), "fade_out_ms", 350.0).max(1.0))
                .clamp(0.0, 1.0),
            )
        }) as f32;
        if fade > 0.0 {
            let (view, offset) = match (ui.view, ui.swap_at_ms) {
                (2, Some(started)) => (
                    2.0,
                    ease_in_out(
                        ((clock - started) / json_f64(&self.animation, "swap_ms", 640.0))
                            .clamp(0.0, 1.0),
                    ),
                ),
                (1, Some(started)) => (
                    1.0,
                    1.0 - ease_in_out(
                        ((clock - started) / json_f64(&self.animation, "swap_ms", 640.0))
                            .clamp(0.0, 1.0),
                    ),
                ),
                (2, None) => (2.0, 1.0),
                _ => (1.0, 0.0),
            };
            frame.with_opacity(fade, |frame| {
                if view < 1.5 {
                    self.draw_verdict(
                        frame,
                        gs,
                        clock,
                        ui,
                        result,
                        title,
                        font.as_deref_mut(),
                        -(offset as f32) * 1920.0,
                    );
                } else {
                    self.draw_details(
                        frame,
                        gs,
                        clock,
                        ui,
                        result,
                        title,
                        font.as_deref_mut(),
                        (1.0 - offset as f32) * 1920.0,
                    );
                }
            });
        }
        if let Some(grade_at) = ui.grade_at_ms {
            self.draw_grade(
                frame,
                gs,
                clock,
                grade_at,
                ui.grade_skip_ms,
                result,
                title,
                font,
            );
        }
    }

    /// `drawStageBackground`: a stage's own dan background over the result
    /// background, covering the screen's width, its brightness mapped through
    /// `Layout.stage_background.stops`.
    fn draw_stage_background(&self, frame: &mut Frame, gs: f32, ui: &DanResultUi) {
        let Some(path) = ui.stage_background.as_deref() else {
            return;
        };
        let texture = {
            let cached = self.stage_backgrounds.borrow().get(path).cloned();
            match cached {
                Some(hit) => hit,
                None => {
                    let file = self.skin_root.join("Modules").join(path);
                    let loaded = texture::from_file(&file).ok().map(std::sync::Arc::new);
                    self.stage_backgrounds
                        .borrow_mut()
                        .insert(path.to_owned(), loaded.clone());
                    loaded
                }
            }
        };
        let Some(texture) = texture else { return };
        if texture.width == 0 {
            return;
        }
        let scale = frame.width as f32 / (texture.width as f32 * gs);
        let dw = texture.width as f32 * scale * gs;
        let dh = texture.height as f32 * scale * gs;
        let left = frame.width as f32 / 2.0 - dw / 2.0;
        let top = frame.height as f32 / 2.0 - dh / 2.0;
        let stops: Vec<(f64, f64, f64, f64)> = self.layout["stage_background"]["stops"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|entry| {
                        let values = entry.as_array()?;
                        Some((
                            values.first()?.as_f64()?,
                            values.get(1)?.as_f64()?,
                            values.get(2)?.as_f64()?,
                            values.get(3)?.as_f64()?,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if stops.is_empty() {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                left,
                top,
                dw,
                dh,
            );
            return;
        }
        draw_luma_stops(frame, &texture, left, top, dw, dh, &stops);
    }

    pub(crate) fn player_nameplate_position(&self) -> Option<(f32, f32)> {
        let point = self.layout["player"].get("nameplate")?;
        Some((
            point.get(0)?.as_f64()? as f32,
            point.get(1)?.as_f64()? as f32,
        ))
    }

    /// The mod icons' anchor beside the player nameplate (`Layout.player.modicons`).
    pub(crate) fn player_modicons_position(&self) -> Option<(f32, f32)> {
        let point = self.layout["player"].get("modicons")?;
        Some((
            point.get(0)?.as_f64()? as f32,
            point.get(1)?.as_f64()? as f32,
        ))
    }
}
#[cfg(test)]
mod tests;

/// Host-only pixel renderer for the PC reference captures in
/// against the PC reference captures.  It stays inert unless
/// both paths are set, so the workspace tests never need the skin tree.
#[cfg(test)]
mod host_render {
    use super::*;
    use std::path::PathBuf;
    use tja_core::{DanSongResult, DanTickColor};

    fn result_data() -> PlayResultTja {
        let mut result = fixture_result_data();
        if let Some(course) = real_dan_chart() {
            apply_chart_fixture(&mut result, &course);
        }
        result
    }

    /// The chart named by `TJA_POCKET_DAN_HOST_CHART`, decoded and parsed with
    /// the shipped parser. The tuned default fixture mirrors the result screen
    /// the device recorded, so the raw chart is opt-in.
    fn real_dan_chart() -> Option<tja_core::TjaCourse> {
        let path = PathBuf::from(std::env::var_os("TJA_POCKET_DAN_HOST_CHART")?);
        let bytes = std::fs::read(&path).ok()?;
        let text = tja_core::decode(&bytes);
        let song = tja_core::parse_with(
            &text,
            tja_core::ParseOptions::new(path.to_string_lossy().as_ref()),
        )
        .ok()?;
        song.courses
            .into_iter()
            .find(|course| course.course.is_dan())
    }

    /// Replace the hand-written medley/exam rows with the chart's own exams,
    /// titles, levels and DANTICK/colour; the recorded run's totals and
    /// per-song roll hits stay the fixture's (`dan-parity-v2`).
    fn apply_chart_fixture(result: &mut PlayResultTja, course: &tja_core::TjaCourse) {
        let rolls = [65, 80, 31];
        let scores = [1_028_604, 1_069_527, 906_959];
        let perfects = [345, 536, 627];
        result.dan_song_results = course
            .dan_songs
            .iter()
            .enumerate()
            .map(|(index, song)| DanSongResult {
                title: song.title.clone(),
                subtitle: song.subtitle.clone(),
                difficulty: song.difficulty,
                level: song.level,
                level_decimal: song.level_decimal,
                score: scores[index.min(2)],
                perfect: perfects[index.min(2)],
                roll_hits: rolls[index.min(2)],
                max_combo: perfects[index.min(2)],
                tick: song.tick,
                tick_color: song.tick_color,
                ..DanSongResult::default()
            })
            .collect();
        let mut exams = Vec::new();
        for (index, song) in course.dan_songs.iter().enumerate() {
            for row in &song.exams {
                let value = if row.individual {
                    rolls[index.min(2)] as f64
                } else {
                    match row.slot {
                        1 => 100.0,
                        2 => 1508.0,
                        _ => 0.0,
                    }
                };
                let status = if row.individual && index > 0 {
                    DanExamStatus::Success
                } else {
                    DanExamStatus::BetterSuccess
                };
                exams.push(DanExamResult {
                    exam: row.clone(),
                    song_index: index,
                    song_title: song.title.clone(),
                    value,
                    status,
                });
            }
        }
        result.dan_exam_results = exams;
    }

    fn fixture_result_data() -> PlayResultTja {
        let exam =
            |slot, individual, kind, red_value, gold_value, less, song_index, value, status| {
                DanExamResult {
                    exam: tja_core::DanExam {
                        slot,
                        individual,
                        kind,
                        red_value,
                        gold_value,
                        less,
                    },
                    song_index,
                    song_title: String::new(),
                    value,
                    status,
                }
            };
        PlayResultTja {
            regular: Default::default(),
            dan_notes_total: 0,
            score: 3_005_090,
            rank_ceiling: 3_005_090,
            perfect: 1508,
            good: 0,
            bad: 0,
            roll_hits: 176,
            adlib: 0,
            mine: 0,
            mine_avoid: 0,
            max_combo: 1508,
            gauge: 100.0,
            cleared: true,
            total_notes: 1684,
            branch: 0,
            full_combo: true,
            all_perfect: true,
            dan_song_results: vec![
                DanSongResult {
                    title: "RPG".into(),
                    subtitle: String::new(),
                    difficulty: 3,
                    level: 6,
                    level_decimal: Some(6.0),
                    score: 1_028_604,
                    perfect: 345,
                    good: 0,
                    bad: 0,
                    roll_hits: 65,
                    max_combo: 345,
                    tick: 0,
                    tick_color: DanTickColor::WHITE,
                    title_show: false,
                },
                DanSongResult {
                    title: "季曲".into(),
                    subtitle: "～Seasons of Asia～".into(),
                    difficulty: 3,
                    level: 7,
                    level_decimal: Some(7.0),
                    score: 1_069_527,
                    perfect: 536,
                    good: 0,
                    bad: 0,
                    roll_hits: 80,
                    max_combo: 536,
                    tick: 2,
                    tick_color: DanTickColor(0x00FF_FFFF),
                    title_show: false,
                },
                DanSongResult {
                    title: "Kill My Fortune".into(),
                    subtitle: "アリスシャッハと魔法の楽団".into(),
                    difficulty: 3,
                    level: 7,
                    level_decimal: Some(7.0),
                    score: 906_959,
                    perfect: 627,
                    good: 0,
                    bad: 0,
                    roll_hits: 31,
                    max_combo: 627,
                    tick: 4,
                    tick_color: DanTickColor(0x00FF_FFFF),
                    title_show: false,
                },
            ],
            dan_exam_results: vec![
                exam(
                    1,
                    false,
                    DanExamType::Gauge,
                    97,
                    100,
                    false,
                    0,
                    100.0,
                    DanExamStatus::BetterSuccess,
                ),
                exam(
                    2,
                    false,
                    DanExamType::JudgePerfect,
                    934,
                    980,
                    false,
                    0,
                    1508.0,
                    DanExamStatus::BetterSuccess,
                ),
                exam(
                    3,
                    false,
                    DanExamType::JudgeBad,
                    30,
                    15,
                    true,
                    0,
                    0.0,
                    DanExamStatus::BetterSuccess,
                ),
                exam(
                    4,
                    true,
                    DanExamType::Roll,
                    29,
                    33,
                    false,
                    0,
                    65.0,
                    DanExamStatus::BetterSuccess,
                ),
                exam(
                    4,
                    true,
                    DanExamType::Roll,
                    29,
                    33,
                    false,
                    1,
                    80.0,
                    DanExamStatus::Success,
                ),
                exam(
                    4,
                    true,
                    DanExamType::Roll,
                    29,
                    33,
                    false,
                    2,
                    31.0,
                    DanExamStatus::Success,
                ),
            ],
            dan_failed_segment: -1,
            dan_failure_song_title: None,
            dan_song_reached: None,
            dan_overall_status: Some(DanExamStatus::Success),
            tower_failed: false,
            tower_lives_remaining: -1,
            tower_lives_max: -1,
        }
    }

    fn write_png(path: &Path, pixels: &[u32], width: usize, height: usize) {
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let rgba: Vec<u8> = pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
            .collect();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
    }

    /// `debugResultPage=details` must draw the same pixels as the input/clock
    /// sequence (two Advances) at the same clock, so a frozen device capture
    /// shows the details page.
    #[test]
    fn debug_result_page_draws_the_details_frame_without_the_action_sequence() {
        let Some(skin) = std::env::var_os("TJA_POCKET_DAN_HOST_SKIN") else {
            return;
        };
        let skin = std::path::PathBuf::from(skin);
        let result = result_data();
        let clock = std::env::var("TJA_POCKET_DAN_HOST_VERDICT_MS")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(5_133.0)
            + 1_200.0;
        // The reference: the action sequence the host probe uses.
        let mut acted = crate::ResultSkin::load(&skin).expect("Open-World result skin loads");
        let mut reference = vec![0u32; 1920 * 1080];
        let _ = acted.dan_result_action(DanResultAction::Advance);
        let _ = acted.dan_result_action(DanResultAction::Advance);
        acted.draw(
            &mut Frame::new(&mut reference, 1920, 1080),
            1.0,
            &result,
            "初段",
            5,
            8,
            clock,
            true,
            None,
            0,
            0,
        );
        // The debug page: no actions, the page is forced.
        let mut forced = crate::ResultSkin::load(&skin).expect("Open-World result skin loads");
        forced.set_debug_dan_page(2);
        assert_eq!(forced.dan_result_page(), 2);
        let mut drawn = vec![0u32; 1920 * 1080];
        forced.draw(
            &mut Frame::new(&mut drawn, 1920, 1080),
            1.0,
            &result,
            "初段",
            5,
            8,
            clock,
            true,
            None,
            0,
            0,
        );
        let different = reference.iter().zip(&drawn).filter(|(a, b)| a != b).count();
        assert_eq!(
            different, 0,
            "the forced details page must equal the action sequence's frame ({different} pixels differ)"
        );
    }

    /// Writes the two PC-compared frames (verdict, details) plus the grade
    /// screen into `TJA_POCKET_DAN_HOST_OUTPUT` at 1920x1080.
    #[test]
    fn renders_open_world_dan_result_frames() {
        let Some(skin) = std::env::var_os("TJA_POCKET_DAN_HOST_SKIN") else {
            return;
        };
        let Some(output) = std::env::var_os("TJA_POCKET_DAN_HOST_OUTPUT") else {
            return;
        };
        let output = PathBuf::from(output);
        std::fs::create_dir_all(&output).unwrap();
        let skin = std::path::PathBuf::from(skin);
        crate::set_player_profile(["初心者".into(), "新人".into(), "P1".into()]);
        let result = result_data();
        // The PC reference capture's module clock, recovered from the phase
        // of the run tile's scrolling values (0.06 px/ms marquee).
        let verdict_ms = std::env::var("TJA_POCKET_DAN_HOST_VERDICT_MS")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(5_133.0);

        let mut skin_result = crate::ResultSkin::load(&skin).expect("Open-World result skin loads");
        let mut pixels = vec![0u32; 1920 * 1080];
        skin_result.draw(
            &mut Frame::new(&mut pixels, 1920, 1080),
            1.0,
            &result,
            "初段",
            5,
            8,
            verdict_ms,
            true,
            None,
            0,
            0,
        );
        write_png(&output.join("host-verdict.png"), &pixels, 1920, 1080);

        let _ = skin_result.dan_result_action(DanResultAction::Advance);
        let _ = skin_result.dan_result_action(DanResultAction::Advance);
        let mut pixels = vec![0u32; 1920 * 1080];
        skin_result.draw(
            &mut Frame::new(&mut pixels, 1920, 1080),
            1.0,
            &result,
            "初段",
            5,
            8,
            verdict_ms + 1_200.0,
            true,
            None,
            0,
            0,
        );
        write_png(&output.join("host-details.png"), &pixels, 1920, 1080);

        // The New best! tag and its gain, drawn over the verdict frame.
        let modern = ModernDanSkin::load(&skin).expect("Open-World dan module loads");
        let mut ui = DanResultUi {
            view: 1,
            score_saved: true,
            previous_best_score: 2_900_000,
            ..Default::default()
        };
        let mut pixels = vec![0u32; 1920 * 1080];
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        let mut font = GlyphFont::from_file(&skin.join("Fonts/MPLUSRounded1c-Medium.ttf"))
            .expect("the skin's main font loads");
        modern.draw(
            &mut frame,
            1.0,
            &mut ui,
            &result,
            "初段",
            5_000.0,
            Some(&mut font),
        );
        assert!(
            frame.pixels.iter().filter(|pixel| **pixel != 0).count() > 1920 * 100,
            "the New best! verdict must draw"
        );
        write_png(
            &output.join("host-verdict-newbest.png"),
            &pixels,
            1920,
            1080,
        );

        // The grade screen: a new or better dan grade with the character jump.
        // The save must have accepted the play (non-auto, stock mods), as on the
        // PC: register this run in the dan records first.
        set_current_dan_chart("host-grade-chart");
        set_dan_play_saved(true);
        set_dan_play_graded(true);
        let _ = record_dan_best("host-grade-chart", "初段", &result, true, true);
        let mut grade_result =
            crate::ResultSkin::load(&skin).expect("Open-World result skin loads");
        let mut pixels = vec![0u32; 1920 * 1080];
        grade_result.draw(
            &mut Frame::new(&mut pixels, 1920, 1080),
            1.0,
            &result,
            "初段",
            5,
            8,
            200.0,
            false,
            None,
            0,
            0,
        );
        for _ in 0..3 {
            let _ = grade_result.dan_result_action(DanResultAction::Advance);
        }
        for clock in [2_500.0, 6_000.0, 9_000.0, 12_000.0] {
            let mut pixels = vec![0u32; 1920 * 1080];
            grade_result.draw(
                &mut Frame::new(&mut pixels, 1920, 1080),
                1.0,
                &result,
                "初段",
                5,
                8,
                clock,
                false,
                None,
                0,
                0,
            );
            write_png(
                &output.join(format!("host-grade-{clock:.0}.png")),
                &pixels,
                1920,
                1080,
            );
        }
    }
}

#[cfg(test)]
mod gpu_pixel_layers {
    use super::*;
    use serde_json::json;
    use tja_render::gpu::{GpuCommand, GpuFrameRecorder};

    fn ramp_texture() -> Texture {
        let mut pixels = vec![0u32; 32 * 16];
        for y in 0..16 {
            for x in 0..32 {
                let alpha = ((x + y) % 5) as u32 * 60;
                pixels[y * 32 + x] = (alpha.min(255) << 24)
                    | (((x * 8) as u32) << 16)
                    | (((y * 16) as u32) << 8)
                    | 40;
            }
        }
        Texture::from_argb(32, 16, pixels)
    }

    fn recorded_layer(recorder: &GpuFrameRecorder) -> &GpuCommand {
        assert_eq!(recorder.draws.len(), 1, "one recorded layer");
        &recorder.draws[0].command
    }

    #[test]
    fn rainbow_ramp_layer_records_its_cpu_pixels() {
        let ramp = ramp_texture();
        let layout = json!({"rainbow": {"cycles": 1.5, "stops": 18, "saturation": 0.7}});
        let (w, h) = (96usize, 64usize);
        let mut cpu_pixels = vec![0u32; w * h];
        draw_ramp_gradient(
            &mut Frame::new(&mut cpu_pixels, w, h),
            &ramp,
            8.0,
            6.0,
            70.0,
            40.0,
            0.8,
            0.3,
            &layout,
        );
        assert!(
            cpu_pixels.iter().any(|pixel| *pixel != 0),
            "CPU layer drew something"
        );
        let mut recorder = GpuFrameRecorder::new(w, h);
        draw_ramp_gradient(
            &mut Frame::new_gpu(&mut recorder, 0.0, 0.0),
            &ramp,
            8.0,
            6.0,
            70.0,
            40.0,
            0.8,
            0.3,
            &layout,
        );
        let GpuCommand::Sprite {
            texture, dst, text, ..
        } = recorded_layer(&recorder)
        else {
            panic!("expected a sprite");
        };
        assert!(*text, "the layer is premultiplied like a text layer");
        let left = (dst.center_x - dst.width / 2.0) as usize;
        let top = (dst.center_y - dst.height / 2.0) as usize;
        for y in 0..texture.height {
            for x in 0..texture.width {
                assert_eq!(
                    texture.pixels[y * texture.width + x],
                    cpu_pixels[(top + y) * w + left + x],
                    "pixel ({x}, {y})"
                );
            }
        }
    }

    #[test]
    fn luma_stops_layer_records_its_cpu_pixels() {
        let texture = ramp_texture();
        let stops = [
            (0.0, 0.0, 0.0, 0.0),
            (0.5, 255.0, 80.0, 0.0),
            (1.0, 255.0, 255.0, 255.0),
        ];
        let (w, h) = (80usize, 48usize);
        let mut cpu_pixels = vec![0u32; w * h];
        draw_luma_stops(
            &mut Frame::new(&mut cpu_pixels, w, h),
            &texture,
            5.0,
            4.0,
            60.0,
            30.0,
            &stops,
        );
        assert!(
            cpu_pixels.iter().any(|pixel| *pixel != 0),
            "CPU layer drew something"
        );
        let mut recorder = GpuFrameRecorder::new(w, h);
        draw_luma_stops(
            &mut Frame::new_gpu(&mut recorder, 0.0, 0.0),
            &texture,
            5.0,
            4.0,
            60.0,
            30.0,
            &stops,
        );
        let GpuCommand::Sprite {
            texture: recorded,
            dst,
            ..
        } = recorded_layer(&recorder)
        else {
            panic!("expected a sprite");
        };
        let left = (dst.center_x - dst.width / 2.0) as usize;
        let top = (dst.center_y - dst.height / 2.0) as usize;
        for y in 0..recorded.height {
            for x in 0..recorded.width {
                assert_eq!(
                    recorded.pixels[y * recorded.width + x],
                    cpu_pixels[(top + y) * w + left + x],
                    "pixel ({x}, {y})"
                );
            }
        }
    }
}
