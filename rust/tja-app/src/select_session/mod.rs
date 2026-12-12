//! Song select session: the OpenTaiko song-select scene driven by the Rust
//! skin loader. The shell only forwards navigation input and blits frames.

use std::cell::Cell;
use std::collections::HashMap;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tja_library::score_store::{HudCounts, ScoreStore};
use tja_skin::select::BarFlash;
use tja_skin::{
    genre_index, BoxMotion, BoxTransition, SelectAnimation, SelectSkin, SelectionHudStats, SongBar,
    SongBarKind, SongBarOpen, SongScroll, CUSTOM_CHARTS_BACKGROUND_COLOR,
    CUSTOM_CHARTS_BACKGROUND_TYPE, CUSTOM_CHARTS_BAR_COLOR,
};

/// Shared save-file store handle (JNI owns the authoritative copy).
pub type SharedScoreStore = std::sync::Arc<std::sync::Mutex<ScoreStore>>;
pub type SharedSelectSession = std::sync::Arc<std::sync::Mutex<SelectSession>>;

/// A retired Activity must not render or destroy a newer menu session.
#[cfg(any(target_os = "android", test))]
pub(crate) struct MenuSessionSlot<T> {
    generation: i64,
    session: Option<std::sync::Arc<std::sync::Mutex<T>>>,
}

#[cfg(any(target_os = "android", test))]
pub(crate) type SelectSessionSlot = MenuSessionSlot<SelectSession>;

#[cfg(any(target_os = "android", test))]
impl<T> MenuSessionSlot<T> {
    pub const fn new() -> Self {
        Self {
            generation: 0,
            session: None,
        }
    }

    pub fn install(&mut self, session: T) -> i64 {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("menu handle exhausted");
        self.session = Some(std::sync::Arc::new(std::sync::Mutex::new(session)));
        self.generation
    }

    pub fn current(&self) -> Option<std::sync::Arc<std::sync::Mutex<T>>> {
        self.session.clone()
    }

    pub fn get(&self, handle: i64) -> Option<std::sync::Arc<std::sync::Mutex<T>>> {
        if handle != self.generation || handle == 0 {
            return None;
        }
        self.session.clone()
    }

    pub fn retire(&mut self, handle: i64) -> Option<std::sync::Arc<std::sync::Mutex<T>>> {
        if handle != self.generation || handle == 0 {
            return None;
        }
        self.session.take()
    }
}

#[derive(Clone, Debug)]
pub struct SelectEntry {
    pub metadata: tja_core::model::SongMetadata,
    pub title: String,
    pub genre: String,
    pub level: i32,
    pub course_index: i32,
    pub course: String,
    pub path: String,
    pub audio: Option<String>,
    pub preimage: Option<String>,
    pub subtitle: String,
    pub levels: [i32; 5],
    /// The level as written with its decimals (`LEVELtaikoDecimal`); `None`
    /// when the chart gives only the integer level.
    pub level_decimal: Option<f64>,
    /// Base/min/max BPM from the library scan.
    pub bpms: [i32; 3],
    /// Per-course Gen4 rank ceilings; zero means unavailable/legacy metadata.
    pub rank_ceilings: [i64; 5],
    pub maker: String,
    pub dan_songs: Vec<tja_core::DanSong>,
    /// OpenTaiko `DANTICK` for this course (the dan list's plate frame).
    pub dan_tick: i32,
    /// OpenTaiko `DANTICKCOLOR` for this course.
    pub dan_tick_color: tja_core::DanTickColor,
}

/// What a back/cancel press in the dan stage did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanBack {
    /// The stage consumed it (the list went back to the boards, or a flight ignored it).
    Handled,
    /// Nothing is behind the boards: leave the dan mode (PC exits to the title).
    Leave,
}

/// `nativeMenuAudioEvent` codes (menu_audio::event): the dan Lua's SHARED sounds.
const DAN_SFX_MOVE: i32 = 3;
const DAN_SFX_CANCEL: i32 = 5;
const DAN_SFX_DECIDE: i32 = 6;
/// The dan list's bar tick (the module's `Sounds/tick.ogg`), see [`crate::menu_audio`].
const DAN_SFX_TICK: i32 = 13;

/// Script.lua's boards hand over to the list 1 957ms into the stage; the debug freeze uses it so a
/// device capture lands on the PC reference's pulse phase (`select_pulse` at 46 900ms).
const FROZEN_DAN_LIST_ENTRY_MS: f64 = 1_957.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectFilter {
    #[default]
    All,
    Recent,
    Dan,
    Tower,
}

/// Script.lua `menuEntries`: the Standard board, the Pagoda board and the exit pill. Pocket has no
/// Pagoda stage; its board leads to the existing 太鼓タワー (Tower) select.
const DAN_MENU_ENTRIES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectSort {
    #[default]
    PathAscending,
    PathDescending,
    TitleAscending,
    TitleDescending,
    SubtitleAscending,
    SubtitleDescending,
    LevelAscending,
    LevelDescending,
    RecentDescending,
}

pub fn format_scan_issue_summary(failures: &[tja_library::ScanFailure]) -> String {
    let mut summary = failures.len().to_string();
    for failure in failures.iter().take(10) {
        let path = failure
            .path
            .file_name()
            .unwrap_or_else(|| failure.path.as_os_str())
            .to_string_lossy();
        summary.push('\n');
        summary.push_str(&sanitize_scan_message(&path));
        summary.push('\t');
        summary.push_str(&sanitize_scan_message(&failure.reason));
    }
    summary
}

fn sanitize_scan_message(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

/// A curated box from the skin's `song_select_core/Config/featured_boxes.json`
/// (`featured.lua`): a virtual folder of songs picked by `uniqueID.json` id, shown first.
#[derive(Clone, Debug)]
struct FeaturedBox {
    /// The synthetic folder path; it is never an ancestor of a chart.
    path: PathBuf,
    /// Entry indices, in the config's uid order (`GetSongByUniqueId` per uid).
    songs: Vec<usize>,
}

pub struct SelectSession {
    search_context: Option<[i32; 3]>,
    text_search: Option<usize>,
    difficulty_search: Option<(usize, i32)>,
    skin: SelectSkin,
    entries: Vec<SelectEntry>,
    preview_selection_cache: Option<Arc<crate::menu_audio::PreviewSelection>>,
    folders: Vec<tja_library::BoxRecord>,
    folder_indices: HashMap<PathBuf, usize>,
    /// The skin's curated boxes, in file order (`featured.lua`).
    featured: Vec<FeaturedBox>,
    current_folder: Option<PathBuf>,
    folder_stack: Vec<FolderState>,
    nodes: Vec<SelectNode>,
    songs: Vec<SongBar>,
    cursor: usize,
    query: String,
    filter: SelectFilter,
    dan_challenge_choice: Option<usize>,
    dan: DanState,
    sort: SelectSort,
    scroll_animation: Option<ScrollAnimation>,
    center_open_animation: Option<CenterOpenAnimation>,
    box_animation: Option<BoxAnimation>,
    bar_flash: Option<BarFlashAnimation>,
    score_frame_anime: Option<ScoreFrameAnimation>,
    random_choice: Cell<Option<usize>>,
    save: Option<SharedScoreStore>,
    hud_counts: [HudCounts; 6],
    /// The last CONFIG the app pushed (`nativeSelectSetPlayOptions`), for the dan speed notice.
    play_options: tja_skin::play_options::PlayOptions,
    /// The player's layout ini (`user_playback_rate`), pushed with the play options.
    play_layout: String,
    /// Debug builds can hold the dan stage's animation clock at a fixed
    /// elapsed time (`debugFreezeSceneMs`) and the confirm scroll at a fixed
    /// age (`debugFreezeConfirmMs`), so device captures match the PC frames.
    debug_scene_ms: Option<f64>,
    debug_confirm_ms: Option<f64>,
}

/// The dan stage's own state: Script.lua's menu flight, then standard_dan.lua's list, its scroll
/// slide and the confirm scroll.
struct DanState {
    stage: tja_skin::select::DanStage,
    has_board_menu: bool,
    menu_choice: usize,
    /// Time base of the boards' current flight; `None` stamps it on the next frame.
    menu_started_ms: Option<f64>,
    menu_last_ms: f64,
    menu_out: bool,
    /// What the boards hand over to once their flight out ends.
    menu_target: DanMenuTarget,
    hover: [f32; 3],
    /// When the list appeared; `None` stamps it on the next frame.
    entered_ms: Option<f64>,
    scroll: Option<DanScrollState>,
    /// The dan songs the list is sliding away from (empty when not scrolling).
    prev_songs: Vec<tja_core::DanSong>,
    /// `DANTICK` / `DANTICKCOLOR` per visible bar, for the SideBars art.
    meta: Vec<tja_skin::select::DanBarMeta>,
    confirm: Option<DanConfirmState>,
    /// The OpenTaiko effects the dan stage queued (the caller plays them in order).
    sfx: Vec<i32>,
    /// Bar slots whose tick has been queued (standard_dan.lua's snd_tick).
    ticked_slots: usize,
}

impl Default for DanState {
    fn default() -> Self {
        Self {
            stage: tja_skin::select::DanStage::List,
            has_board_menu: false,
            menu_choice: 0,
            menu_started_ms: None,
            menu_last_ms: f64::NEG_INFINITY,
            menu_out: false,
            menu_target: DanMenuTarget::Standard,
            hover: [1.0, 0.0, 0.0],
            entered_ms: None,
            scroll: None,
            prev_songs: Vec::new(),
            meta: Vec::new(),
            confirm: None,
            sfx: Vec::new(),
            ticked_slots: 0,
        }
    }
}

impl DanState {
    fn with_board_menu() -> Self {
        Self {
            stage: tja_skin::select::DanStage::Menu,
            has_board_menu: true,
            ..Self::default()
        }
    }
}

struct DanScrollState {
    direction: i32,
    started_at_ms: Option<f64>,
}

struct DanConfirmState {
    choice: usize,
    phase: DanConfirmPhase,
    since_ms: Option<f64>,
    open: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DanConfirmPhase {
    Opening,
    Open,
    Closing,
}

/// The board the Script.lua menu is handing over to once its flight out ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DanMenuTarget {
    Standard,
    Tower,
}

/// The list swap performed halfway through OpenTaiko's ctBoxOpen flight.
enum BoxAction {
    Enter(PathBuf),
    Exit,
}

struct BoxAnimation {
    started_at_ms: Option<f64>,
    last_frame_ms: f64,
    value: f64,
    action: BoxAction,
    swapped: bool,
}

struct ScrollAnimation {
    direction: i32,
    started_at_ms: Option<f64>,
    last_frame_ms: f64,
}

/// OpenTaiko's `ctBarFlash` (`Start(0, 2700, 1)` on decide/folder open/close).
struct BarFlashAnimation {
    started_at_ms: Option<f64>,
    last_frame_ms: f64,
}

/// OpenTaiko's `ctScoreFrameAnime` (`Start(0, 6000, 1)`, TickLoop only once
/// the centre bar settles — `BarAnimeCount == 1.0`).
struct ScoreFrameAnimation {
    started_at_ms: Option<f64>,
    last_frame_ms: f64,
}

struct CenterOpenAnimation {
    started_at_ms: Option<f64>,
    last_frame_ms: f64,
}

impl CenterOpenAnimation {
    fn pending() -> CenterOpenAnimation {
        CenterOpenAnimation {
            started_at_ms: None,
            last_frame_ms: f64::NEG_INFINITY,
        }
    }
}

struct FolderState {
    folder: Option<PathBuf>,
    nodes: Vec<SelectNode>,
    songs: Vec<SongBar>,
    cursor: usize,
}

#[derive(Clone)]
enum SelectNode {
    Song(usize),
    Box(usize),
    BackBox,
    Random(Vec<usize>),
}

mod build;
mod dan;
mod decide;
mod rebuild;
mod render;
mod view;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub(crate) fn nearest_box_index(
    mut directory: &Path,
    folders: &HashMap<PathBuf, usize>,
) -> Option<usize> {
    loop {
        if let Some(index) = folders.get(directory) {
            return Some(*index);
        }
        directory = directory.parent()?;
    }
}

fn dan_songs_of<'a>(
    nodes: &[SelectNode],
    entries: &'a [SelectEntry],
    cursor: usize,
) -> &'a [tja_core::DanSong] {
    match nodes.get(cursor) {
        Some(SelectNode::Song(index)) => entries
            .get(*index)
            .map(|entry| entry.dan_songs.as_slice())
            .unwrap_or_default(),
        _ => &[],
    }
}

fn song_bar(entry: &SelectEntry, background_type: usize, text_colors: (u32, u32)) -> SongBar {
    SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: entry.metadata.clone(),
        kind: SongBarKind::Song,
        title: entry.title.clone(),
        subtitle: entry.subtitle.clone(),
        genre: genre_index(&entry.genre),
        level: entry.level,
        course_index: entry.course_index,
        course: entry.course.clone(),
        levels: entry.levels,
        bpms: entry.bpms,
        maker: entry.maker.clone(),
        background_type,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors,
        clears: [0; 5],
        ranks: [0; 5],
    }
}

/// OpenTaiko `CSongSelectTableEntry` for one chart path: per-course best
/// clear and rank in table form (SaveFile.cs L362-363 store `EClearStatus + 1`
/// and `ScoreRank + 1`; 0 = no record on that course).
fn song_table_state(store: &ScoreStore, path: &str) -> ([i32; 5], [i32; 5]) {
    let mut clears = [0i32; 5];
    let mut ranks = [0i32; 5];
    if let Some(slots) = store.course_bests(path) {
        for (course, best) in slots.iter().enumerate() {
            if let Some(best) = best {
                clears[course] = best.clear + 1;
                ranks[course] = best.rank + 1;
            }
        }
    }
    (clears, ranks)
}

/// `CSongListNode.tGetUniqueId()` (`CSongListNode.cs:115-117`): the folder's `uniqueID.json` id
/// (`CSongUniqueID.data.id`), which is what a skin lists in `featured_boxes.json`. A Pocket folder
/// without the file falls back to its path, like the Lua song list (`tja-lua` songs.rs).
fn read_unique_id(folder: &Path) -> Option<String> {
    for name in ["uniqueID.json", "uniqueId.json"] {
        let Ok(text) = std::fs::read_to_string(folder.join(name)) else {
            continue;
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            continue;
        };
        if let Some(id) = value
            .get("id")
            .and_then(|id| id.as_str())
            .filter(|id| !id.is_empty())
        {
            return Some(id.to_string());
        }
    }
    None
}

fn box_bar(
    folder: &tja_library::BoxRecord,
    background_type: usize,
    text_colors: (u32, u32),
) -> SongBar {
    SongBar {
        favorite: false,
        box_character: folder.box_character.clone(),
        metadata: Default::default(),
        kind: SongBarKind::Box,
        title: folder.title.clone(),
        subtitle: String::new(),
        genre: genre_index(&folder.genre),
        level: 0,
        course_index: 0,
        course: String::new(),
        levels: [-1; 5],
        bpms: [0; 3],
        maker: String::new(),
        background_type,
        background_color: folder.background_color,
        bar_color: folder.bar_color,
        text_colors: folder
            .font_color
            .map(|color| (color, text_colors.1))
            .unwrap_or(text_colors),
        clears: [0; 5],
        ranks: [0; 5],
    }
}

fn back_box_bar() -> SongBar {
    SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::BackBox,
        title: "戻る".into(),
        subtitle: String::new(),
        genre: CUSTOM_CHARTS_BACKGROUND_TYPE,
        level: 0,
        course_index: 0,
        course: String::new(),
        levels: [-1; 5],
        bpms: [0; 3],
        maker: String::new(),
        background_type: CUSTOM_CHARTS_BACKGROUND_TYPE,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF00_0000),
        clears: [0; 5],
        ranks: [0; 5],
    }
}

fn random_bar() -> SongBar {
    SongBar {
        favorite: false,
        box_character: "0".into(),
        metadata: Default::default(),
        kind: SongBarKind::Random,
        title: "Random Song".into(),
        subtitle: String::new(),
        genre: CUSTOM_CHARTS_BACKGROUND_TYPE,
        level: 0,
        course_index: 0,
        course: String::new(),
        levels: [-1; 5],
        bpms: [0; 3],
        maker: String::new(),
        background_type: CUSTOM_CHARTS_BACKGROUND_TYPE,
        background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
        bar_color: CUSTOM_CHARTS_BAR_COLOR,
        text_colors: (0xFFFF_FFFF, 0xFF00_0000),
        clears: [0; 5],
        ranks: [0; 5],
    }
}
