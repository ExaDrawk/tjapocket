//! Song select session: the OpenTaiko song-select scene driven by the Rust
//! skin loader. The shell only forwards navigation input and blits frames.

use std::cell::Cell;
use std::sync::Arc;
use std::collections::HashMap;
use std::mem;
use std::path::{Path, PathBuf};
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
    /// Base/min/max BPM from the library scan.
    pub bpms: [i32; 3],
    /// Per-course Gen4 rank ceilings; zero means unavailable/legacy metadata.
    pub rank_ceilings: [i64; 5],
    pub maker: String,
    pub dan_songs: Vec<tja_core::DanSong>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectFilter {
    #[default]
    All,
    Recent,
    Dan,
    Tower,
}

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

pub struct SelectSession {
    search_context: Option<[i32;3]>,
    text_search: Option<usize>,
    difficulty_search: Option<(usize,i32)>,
    skin: SelectSkin,
    entries: Vec<SelectEntry>,
    preview_selection_cache: Option<Arc<crate::menu_audio::PreviewSelection>>,
    folders: Vec<tja_library::BoxRecord>,
    folder_indices: HashMap<PathBuf, usize>,
    current_folder: Option<PathBuf>,
    folder_stack: Vec<FolderState>,
    nodes: Vec<SelectNode>,
    songs: Vec<SongBar>,
    cursor: usize,
    query: String,
    filter: SelectFilter,
    sort: SelectSort,
    dan_challenge_choice: Option<usize>,
    scroll_animation: Option<ScrollAnimation>,
    center_open_animation: Option<CenterOpenAnimation>,
    box_animation: Option<BoxAnimation>,
    bar_flash: Option<BarFlashAnimation>,
    score_frame_anime: Option<ScoreFrameAnimation>,
    random_choice: Cell<Option<usize>>,
    save: Option<SharedScoreStore>,
    hud_counts: [HudCounts; 6],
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

impl SelectSession {
    pub fn new(skin_dir: &std::path::Path, entries: Vec<SelectEntry>) -> SelectSession {
        Self::new_with_boxes(skin_dir, entries, Vec::new())
    }

    pub fn new_with_boxes(
        skin_dir: &Path,
        entries: Vec<SelectEntry>,
        folders: Vec<tja_library::BoxRecord>,
    ) -> SelectSession {
        let skin = SelectSkin::load(skin_dir).unwrap_or_else(|e| {
            eprintln!("tja-skin select: {e}");
            SelectSkin::empty()
        });
        let folder_indices = folders
            .iter()
            .enumerate()
            .map(|(index, folder)| (folder.path.clone(), index))
            .collect();
        let mut session = SelectSession {
            skin,
            entries,
            preview_selection_cache: None,
            folders,
            folder_indices,
            current_folder: None,
            folder_stack: Vec::new(),
            nodes: Vec::new(),
            songs: Vec::new(),
            cursor: 0,
            search_context:None, text_search:None, difficulty_search:None,
            query: String::new(),
            filter: SelectFilter::All,
            sort: SelectSort::PathAscending,
            dan_challenge_choice: None,
            scroll_animation: None,
            center_open_animation: Some(CenterOpenAnimation::pending()),
            box_animation: None,
            bar_flash: None,
            score_frame_anime: None,
            random_choice: Cell::new(None),
            save: None,
            hud_counts: [HudCounts::default(); 6],
        };
        session.rebuild_visible_items();
        session
    }

    pub fn move_cursor(&mut self, delta: i32) {
        if let Some(state)=self.search_context.as_mut(){
            let index=state[2] as usize;
            state[index]=(state[index]+delta).clamp(if index==0 {0}else{1},if index==0 {3}else{13});return;
        }
        if let Some(choice) = self.dan_challenge_choice.as_mut() {
            if delta != 0 {
                *choice = (*choice as i32 + delta).rem_euclid(3) as usize;
            }
            return;
        }
        if self.nodes.is_empty()
            || self.scroll_animation.is_some()
            || self.box_animation.is_some()
            || delta == 0
        {
            return;
        }
        let previous = self.cursor;
        let len = self.nodes.len() as i32;
        let next = self.cursor as i32 + delta;
        let next = ((next % len) + len) % len;
        self.cursor = next as usize;
        self.random_choice.set(None);
        if self.cursor != previous && matches!(delta, -1 | 1) {
            self.scroll_animation = Some(ScrollAnimation {
                direction: delta,
                started_at_ms: None,
                last_frame_ms: f64::NEG_INFINITY,
            });
        }
        if self.cursor != previous {
            self.center_open_animation = Some(CenterOpenAnimation::pending());
            // t次に移動/t前に移動 restart ctScoreFrameAnime; its TickLoop only
            // runs again once the centre bar settles.
            self.score_frame_anime = Some(ScoreFrameAnimation {
                started_at_ms: None,
                last_frame_ms: f64::NEG_INFINITY,
            });
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn configure_play_options(&mut self,options:&tja_skin::play_options::PlayOptions){self.skin.configure_play_options(options);}

    pub fn text_search_folder(&self)->bool {
        matches!(self.nodes.get(self.cursor),Some(SelectNode::Box(index)) if self.folders.get(*index).is_some_and(|folder|folder.genre=="SearchT"))
    }
    pub fn set_text_search(&mut self, query:&str, field:usize) {
        self.text_search=Some(field.min(2));self.query.clear();self.set_search_query(query);
    }
    pub fn set_search_query(&mut self, query: &str) {
        let query = query.trim().chars().take(128).collect::<String>();
        if self.query == query {
            return;
        }
        self.query = query;
        self.rebuild_preserving_selection();
    }

    pub fn set_filter(&mut self, filter: SelectFilter) {
        if self.filter == filter {
            return;
        }
        self.dan_challenge_choice = None;
        self.filter = filter;
        self.rebuild_preserving_selection();
    }

    pub fn set_sort(&mut self, sort: SelectSort) {
        if self.sort == sort {
            return;
        }
        self.sort = sort;
        self.rebuild_preserving_selection();
    }

    pub fn filter(&self) -> SelectFilter {
        self.filter
    }

    pub fn sort(&self) -> SelectSort {
        self.sort
    }

    pub fn selected_detail(&self) -> Option<String> {
        let SelectNode::Song(index) = self.nodes.get(self.cursor)? else {
            return None;
        };
        let entry = self.entries.get(*index)?;
        let mut detail = format!(
            "{}\n{}\n{}\nBPM {}\n{}",
            entry.title, entry.subtitle, entry.genre, entry.bpms[0], entry.maker,
        );
        let labels = ["EASY", "NORMAL", "HARD", "ONI", "URA"];
        for (course, level) in entry.levels.iter().enumerate() {
            if *level >= 0 {
                detail.push_str(&format!("\n{}: Lv{}", labels[course], level));
            }
        }
        if let Some(store) = &self.save {
            let store = store.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(courses) = store.course_bests(&entry.path) {
                for (course, best) in courses.iter().enumerate() {
                    let Some(best) = best else { continue };
                    let clear = match best.clear {
                        tja_library::score_store::CLEAR_PERFECT => "全良",
                        tja_library::score_store::CLEAR_FULL_COMBO => "フルコンボ",
                        tja_library::score_store::CLEAR_CLEARED => "クリア",
                        tja_library::score_store::CLEAR_ASSISTED => "アシスト",
                        _ => "未クリア",
                    };
                    let rank = if best.rank < 0 {
                        "ランク未到達".to_string()
                    } else {
                        format!("ランク{}", best.rank + 1)
                    };
                    detail.push_str(&format!(
                        "\n{}記録: {}点 / {}回 / {} / {}",
                        labels[course], best.score, best.play_count, clear, rank
                    ));
                }
            }
        }
        Some(detail.trim().to_string())
    }

    pub fn view_summary(&self) -> String {
        let filter = match self.filter {
            SelectFilter::All => "すべて",
            SelectFilter::Recent => "最近遊んだ曲",
            SelectFilter::Dan => "段位道場",
            SelectFilter::Tower => "太鼓タワー",
        };
        let sort = match self.sort {
            SelectSort::PathAscending => "パス昇順",
            SelectSort::PathDescending => "パス降順",
            SelectSort::TitleAscending => "曲名昇順",
            SelectSort::TitleDescending => "曲名降順",
            SelectSort::SubtitleAscending => "副題昇順",
            SelectSort::SubtitleDescending => "副題降順",
            SelectSort::LevelAscending => "難易度昇順",
            SelectSort::LevelDescending => "難易度降順",
            SelectSort::RecentDescending => "最近遊んだ順",
        };
        format!(
            "{filter}\t{sort}\t{} / {}",
            self.cursor + 1,
            self.nodes.len()
        )
    }

    pub fn navigation_locked(&self) -> bool {
        self.scroll_animation.is_some() || self.box_animation.is_some()
    }

    pub fn preview_ready(&self) -> bool {
        // CActSelectPresound gates on CStageSongSelect.bCurrentlyScrolling,
        // which only reads ctScrollCounter; ctBarOpen is independent.
        self.scroll_animation.is_none()
    }

    pub fn preview_selection(&mut self) -> Option<Arc<crate::menu_audio::PreviewSelection>> {
        if self.search_context.is_some(){return None;}
        // RANDOM is not previewed until its chart is actually decided.
        let SelectNode::Song(index) = self.nodes.get(self.cursor)? else {
            return None;
        };
        self.preview_selection_for(*index)
    }

    pub fn decided_preview_selection(&mut self) -> Option<Arc<crate::menu_audio::PreviewSelection>> {
        self.preview_selection_for(self.selected_chart_index()?)
    }

    fn preview_selection_for(&mut self, index: usize) -> Option<Arc<crate::menu_audio::PreviewSelection>> {
        let entry = self.entries.get(index)?;
        let audio = entry.audio.as_ref()?;
        if let Some(cached) = &self.preview_selection_cache {
            if cached.chart == entry.path && cached.audio == *audio {
                return Some(Arc::clone(cached));
            }
        }
        let selected = Arc::new(crate::menu_audio::PreviewSelection {
            chart: entry.path.clone(),
            audio: audio.clone(),
        });
        self.preview_selection_cache = Some(Arc::clone(&selected));
        Some(selected)
    }

    pub fn menu_character_epoch_ms(&self) -> Option<f64> {
        self.skin.menu_character_epoch_ms()
    }

    fn menu_character_cue(&self, now_ms: f64, cue: Option<tja_skin::MenuCharacterCue>) -> tja_skin::MenuCharacterCue {
        if let Some(cue @ tja_skin::MenuCharacterCue::Jump { .. }) = cue { return cue; }
        self.bar_flash.as_ref().and_then(|flash| flash.started_at_ms)
            .map_or(tja_skin::MenuCharacterCue::Loop, |start| tja_skin::MenuCharacterCue::Select {
                elapsed_ms: (now_ms - start).max(0.0),
            })
    }

    /// Preserve ctBarFlash's song-decide epoch through asynchronous setup.
    pub fn begin_difficulty(&mut self, now_ms: f64) {
        let flash = self.bar_flash.get_or_insert(BarFlashAnimation {
            started_at_ms: Some(now_ms),
            last_frame_ms: now_ms,
        });
        flash.started_at_ms.get_or_insert(now_ms);
    }

    pub fn resolution(&self) -> (usize, usize) {
        (
            self.skin.resolution.0 as usize,
            self.skin.resolution.1 as usize,
        )
    }

    /// Kind of the carousel node at `cursor` (tests and debug tooling).
    pub fn cursor_kind(&self) -> tja_skin::SongBarKind {
        self.songs
            .get(self.cursor)
            .map(|song| song.kind)
            .unwrap_or(tja_skin::SongBarKind::Song)
    }

    /// Attach the persistent save file; the HUD (including the bar crown and
    /// score rank marks) immediately reflects it.
    pub fn attach_save(&mut self, store: SharedScoreStore) {
        self.save = Some(store);
        self.refresh_hud_counts();
    }

    /// Debug visibility: cached vs live store HUD state.
    pub fn hud_debug(&self) -> String {
        let cached = self.hud_counts[0].medals;
        match &self.save {
            Some(store) => {
                let store = store.lock().unwrap_or_else(|e| e.into_inner());
                format!(
                    "cached={cached} store={} save=1 songs={}",
                    store.medals,
                    store.songs.len()
                )
            }
            None => format!("cached={cached} store=-1 save=0 songs=0"),
        }
    }

    /// Re-read HUD aggregates after a recorded result. The bar crown/score
    /// rank marks read the same save file, so the song list rebuilds with
    /// them (OpenTaiko refills stバー情報 from `tGetSongSelectTableEntry`).
    pub fn refresh_hud_counts(&mut self) {
        if let Some(store) = &self.save {
            {
                let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
                for entry in &self.entries {
                    store.reconcile_rank_ceilings(&entry.path, &entry.rank_ceilings);
                }
                self.hud_counts = std::array::from_fn(|table| store.hud_counts(table));
            }
            self.rebuild_visible_items();
        }
    }

    fn selected_high_score(&self, selected_course: Option<usize>) -> Option<(usize, i32)> {
        let index = match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => *index,
            _ => return None,
        };
        let path = &self.entries.get(index)?.path;
        let pad = self.skin.hud_table_index(selected_course);
        // The combined Oni/Ura pad uses the chart nearest the Normal anchor.
        // Individual pads, including difficulty selection, read that course
        // even when it has no saved record (CStageSongSelect's HiScore plate).
        let course = if pad == 5 {
            selected_course.filter(|course| *course < 5).unwrap_or(tja_skin::select::nearest_score_course(
                self.songs.get(self.cursor)?,
            ))
        } else {
            pad
        };
        let score = self.save.as_ref().and_then(|store| {
            let store = store.lock().unwrap_or_else(|e| e.into_inner());
            store.course_bests(path)?[course.min(4)].as_ref().map(|record| record.score)
        }).unwrap_or(0);
        Some((course.min(4), score.min(i32::MAX as i64) as i32))
    }

    /// Chart path of the selected song.
    pub fn search_active(&self)->bool{self.search_context.is_some()}
    pub fn cancel_search(&mut self)->bool {
        if self.search_context.take().is_some(){return true;}
        if self.difficulty_search.take().is_some(){self.rebuild_visible_items();return true;}
        if self.text_search.take().is_some(){self.query.clear();self.rebuild_visible_items();return true;}
        false
    }
    pub fn decide(&mut self) -> Option<String> {
        if let Some(mut state)=self.search_context {
            if state[2]==0 {state[2]=1;state[1]=[1,3,6,8][state[0] as usize];self.search_context=Some(state);}
            else {self.search_context=None;self.difficulty_search=Some((state[0] as usize,state[1]));self.rebuild_visible_items();}
            return None;
        }
        if self.scroll_animation.is_some() || self.box_animation.is_some() {
            return None;
        }
        if self.filter == SelectFilter::Dan {
            if let Some(choice) = self.dan_challenge_choice.take() {
                if choice != 1 {
                    return None;
                }
            } else {
                self.dan_challenge_choice = Some(0);
                return None;
            }
        }
        if self.scroll_animation.is_some() || self.box_animation.is_some() {
            return None;
        }
        match self.nodes.get(self.cursor).cloned()? {
            SelectNode::Song(index) => {
                self.start_bar_flash();
                self.entries.get(index).map(|entry| entry.path.clone())
            }
            SelectNode::Random(candidates) => {
                self.start_bar_flash();
                self.random_choice_index(&candidates)
                    .and_then(|index| self.entries.get(index).map(|entry| entry.path.clone()))
            }
            SelectNode::Box(index) => {
                if self.folders.get(index)?.genre=="SearchD" {self.search_context=Some([3,8,0]);return None;}
                let folder = self.folders.get(index)?.path.clone();
                if !self.skin.box_animation_enabled {
                    self.run_box_action(BoxAction::Enter(folder));
                    return None;
                }
                self.start_bar_flash();
                self.box_animation = Some(BoxAnimation {
                    started_at_ms: None,
                    last_frame_ms: f64::NEG_INFINITY,
                    value: 200.0,
                    action: BoxAction::Enter(folder),
                    swapped: false,
                });
                None
            }
            SelectNode::BackBox => {
                if self.difficulty_search.take().is_some(){self.rebuild_visible_items();return None;}
                if self.text_search.take().is_some(){self.query.clear();self.rebuild_visible_items();return None;}
                if !self.skin.box_animation_enabled {
                    self.run_box_action(BoxAction::Exit);
                    return None;
                }
                self.start_bar_flash();
                self.box_animation = Some(BoxAnimation {
                    started_at_ms: None,
                    last_frame_ms: f64::NEG_INFINITY,
                    value: 200.0,
                    action: BoxAction::Exit,
                    swapped: false,
                });
                None
            }
        }
    }

    /// `CStageSongSelect` starts `ctBarFlash` on every song decide and folder
    /// open/close (`Start(0, 2700, SongSelect_Box_Opening_Interval)`).
    fn start_bar_flash(&mut self) {
        self.bar_flash = Some(BarFlashAnimation {
            started_at_ms: None,
            last_frame_ms: f64::NEG_INFINITY,
        });
    }

    fn run_box_action(&mut self, action: BoxAction) {
        match action {
            BoxAction::Enter(folder) => {
                self.folder_stack.push(FolderState {
                    folder: self.current_folder.take(),
                    nodes: mem::take(&mut self.nodes),
                    songs: mem::take(&mut self.songs),
                    cursor: self.cursor,
                });
                self.current_folder = Some(folder);
                self.cursor = 0;
                self.scroll_animation = None;
                self.center_open_animation = Some(CenterOpenAnimation::pending());
                // tUpdateCurSong stops ctScoreFrameAnime on the folder swap.
                self.score_frame_anime = None;
                self.random_choice.set(None);
                self.rebuild_visible_items();
            }
            BoxAction::Exit => {
                if let Some(previous) = self.folder_stack.pop() {
                    self.current_folder = previous.folder;
                    self.nodes = previous.nodes;
                    self.songs = previous.songs;
                    self.cursor = previous.cursor.min(self.nodes.len().saturating_sub(1));
                    self.scroll_animation = None;
                    self.center_open_animation = Some(CenterOpenAnimation::pending());
                    self.score_frame_anime = None;
                    self.random_choice.set(None);
                }
            }
        }
    }

    /// Advance OpenTaiko's `ctBoxOpen` (200..2700, 1.3ms per tick with a
    /// 0.65ms window while the bars hold off-screen). `None` when idle.
    fn box_animation_progress(&mut self, now_ms: f64) -> Option<BoxTransition> {
        {
            let animation = self.box_animation.as_mut()?;
            let now_ms = if now_ms.is_finite() {
                now_ms.max(animation.last_frame_ms)
            } else {
                animation.started_at_ms.unwrap_or(0.0)
            };
            animation.last_frame_ms = now_ms;
            let started = *animation.started_at_ms.get_or_insert(now_ms);
            animation.value =
                BoxTransition::value_at_interval(now_ms - started, self.skin.box_opening_interval());
        }
        if self.box_animation.as_ref()?.value >= BoxTransition::SWAP_VALUE {
            let animation = self.box_animation.as_mut().unwrap();
            if !animation.swapped {
                animation.swapped = true;
                let action = mem::replace(&mut animation.action, BoxAction::Exit);
                self.run_box_action(action);
            }
        }
        let animation = self.box_animation.as_mut()?;
        if animation.value >= BoxTransition::END_VALUE {
            self.box_animation = None;
            return None;
        }
        Some(BoxTransition {
            motion: BoxMotion::Open,
            value: animation.value,
        })
    }

    pub fn decide_audio(&self) -> Option<String> {
        self.selected_chart_index()
            .and_then(|index| self.entries.get(index)?.audio.clone())
    }

    pub fn decide_course(&self) -> Option<i32> {
        self.selected_chart_index()
            .and_then(|index| self.entries.get(index).map(|entry| entry.course_index))
    }

    fn selected_chart_index(&self) -> Option<usize> {
        match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => self.entries.get(*index).map(|_| *index),
            SelectNode::Random(candidates) => self.random_choice_index(candidates),
            SelectNode::Box(_) | SelectNode::BackBox => None,
        }
    }

    fn random_choice_index(&self, candidates: &[usize]) -> Option<usize> {
        if candidates.is_empty() {
            return None;
        }
        Some(self.random_choice.get().unwrap_or_else(|| {
            let ticks = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let index = candidates[(ticks % candidates.len() as u128) as usize];
            self.random_choice.set(Some(index));
            index
        }))
    }

    fn selected_node_path(&self) -> Option<PathBuf> {
        match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => self
                .entries
                .get(*index)
                .map(|entry| PathBuf::from(&entry.path)),
            SelectNode::Box(index) => self.folders.get(*index).map(|folder| folder.path.clone()),
            SelectNode::BackBox | SelectNode::Random(_) => None,
        }
    }

    fn rebuild_preserving_selection(&mut self) {
        let selected = self.selected_node_path();
        self.rebuild_visible_items();
        if let Some(path) = selected {
            if let Some(cursor) = self.nodes.iter().position(|node| match node {
                SelectNode::Song(index) => self
                    .entries
                    .get(*index)
                    .is_some_and(|entry| Path::new(&entry.path) == path),
                SelectNode::Box(index) => self
                    .folders
                    .get(*index)
                    .is_some_and(|folder| folder.path == path),
                SelectNode::BackBox | SelectNode::Random(_) => false,
            }) {
                self.cursor = cursor;
            }
        }
    }

    fn rebuild_visible_items(&mut self) {
        let filtered_view = !self.query.is_empty() || self.filter != SelectFilter::All || self.difficulty_search.is_some() || self.text_search.is_some();
        let query = self.query.to_lowercase();
        let recent_played = self.save.as_ref().map_or_else(HashMap::new, |store| {
            let store = store.lock().unwrap_or_else(|error| error.into_inner());
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    store
                        .course_bests(&entry.path)
                        .and_then(|courses| {
                            courses
                                .iter()
                                .flatten()
                                .map(|best| best.last_played_ms)
                                .max()
                        })
                        .filter(|played_at| *played_at > 0)
                        .map(|played_at| (index, played_at))
                })
                .collect::<HashMap<_, _>>()
        });
        let current_box = self
            .current_folder
            .as_ref()
            .and_then(|path| self.folder_indices.get(path).copied());
        let mut visible = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let matches_view = match self.filter {
                SelectFilter::All => (0..=4).contains(&entry.course_index),
                SelectFilter::Recent => {
                    (0..=4).contains(&entry.course_index) && recent_played.contains_key(&index)
                }
                SelectFilter::Dan => entry.course_index == 5,
                SelectFilter::Tower => entry.course_index == 6,
            };
            let matches_query = query.is_empty()
                || (if let Some(field)=self.text_search {
                    [entry.title.as_str(),entry.subtitle.as_str(),entry.maker.as_str()][field].to_lowercase().contains(&query)
                } else {[
                    entry.title.as_str(),
                    entry.subtitle.as_str(),
                    entry.genre.as_str(),
                    entry.maker.as_str(),
                    entry.course.as_str(),
                    entry.path.as_str(),
                ]
                .into_iter()
                .any(|value| value.to_lowercase().contains(&query))});
            let matches_level=self.difficulty_search.is_none_or(|(course,level)|{
                if course==3 {entry.levels[3]==level || entry.levels[4]==level} else {entry.levels[course]==level}
            });
            if !matches_view || !matches_query || !matches_level {
                continue;
            }
            let Some(parent) = Path::new(&entry.path).parent() else {
                continue;
            };
            if filtered_view || nearest_box_index(parent, &self.folder_indices) == current_box {
                visible.push((
                    PathBuf::from(&entry.path),
                    SelectNode::Song(index),
                    song_bar(
                        entry,
                        self.inherited_background_type(parent),
                        self.skin.song_text_colors(&entry.genre),
                    ),
                ));
            }
        }
        for (index, folder) in self.folders.iter().enumerate() {
            if filtered_view {
                break;
            }
            let Some(parent) = folder.path.parent() else {
                continue;
            };
            if nearest_box_index(parent, &self.folder_indices) == current_box {
                visible.push((
                    folder.path.clone(),
                    SelectNode::Box(index),
                    box_bar(
                        folder,
                        self.inherited_background_type(&folder.path),
                        self.skin.song_text_colors(&folder.genre),
                    ),
                ));
            }
        }
        visible.sort_by(|left, right| {
            let path_order = left.0.cmp(&right.0);
            let title_order = left
                .2
                .title
                .to_lowercase()
                .cmp(&right.2.title.to_lowercase());
            let subtitle_order = left
                .2
                .subtitle
                .to_lowercase()
                .cmp(&right.2.subtitle.to_lowercase());
            let level_order = left.2.level.cmp(&right.2.level);
            let recent_order = || {
                let time = |node: &SelectNode| match node {
                    SelectNode::Song(index) => recent_played.get(index).copied().unwrap_or(0),
                    _ => 0,
                };
                time(&right.1).cmp(&time(&left.1)).then(path_order)
            };
            match self.sort {
                SelectSort::PathAscending => path_order,
                SelectSort::PathDescending => path_order.reverse(),
                SelectSort::TitleAscending => title_order.then(path_order),
                SelectSort::TitleDescending => title_order.reverse().then(path_order),
                SelectSort::SubtitleAscending => subtitle_order.then(path_order),
                SelectSort::SubtitleDescending => subtitle_order.reverse().then(path_order),
                SelectSort::LevelAscending => level_order.then(title_order).then(path_order),
                SelectSort::LevelDescending => {
                    level_order.reverse().then(title_order).then(path_order)
                }
                SelectSort::RecentDescending => recent_order(),
            }
        });
        let candidate_indices = if filtered_view {
            visible
                .iter()
                .filter_map(|(_, node, _)| match node {
                    SelectNode::Song(index)
                        if matches!(self.filter, SelectFilter::Dan)
                            && self.entries[*index].course_index == 5
                            || matches!(self.filter, SelectFilter::Tower)
                                && self.entries[*index].course_index == 6
                            || !matches!(self.filter, SelectFilter::Dan | SelectFilter::Tower)
                                && (0..=4).contains(&self.entries[*index].course_index) =>
                    {
                        Some(*index)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        } else {
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let chart = Path::new(&entry.path);
                    let inside = self
                        .current_folder
                        .as_ref()
                        .is_none_or(|folder| chart.starts_with(folder));
                    (inside
                        && match self.filter {
                            SelectFilter::Dan => entry.course_index == 5,
                            SelectFilter::Tower => entry.course_index == 6,
                            _ => (0..=4).contains(&entry.course_index),
                        })
                    .then_some(index)
                })
                .collect::<Vec<_>>()
        };
        let item_count = visible.len();
        self.nodes = visible.iter().map(|item| item.1.clone()).collect();
        self.songs = visible.into_iter().map(|item| item.2).collect();
        // Stamp OpenTaiko's `tGetSongSelectTableEntry` result onto every song
        // bar so the crown/score-rank marks come from the save file.
        if let Some(store) = self.save.as_ref() {
            let store = store.lock().unwrap_or_else(|e| e.into_inner());
            for (node, song) in self.nodes.iter().zip(self.songs.iter_mut()) {
                let SelectNode::Song(index) = node else {
                    continue;
                };
                let Some(entry) = self.entries.get(*index) else {
                    continue;
                };
                let (clears, ranks) = song_table_state(&store, &entry.path);
                song.favorite = store.is_favorite(&entry.path);
                song.clears = clears;
                song.ranks = ranks;
            }
        }
        if (self.current_folder.is_some() && !filtered_view) || self.difficulty_search.is_some() || self.text_search.is_some() {
            let back_count = if self.skin.list_wrap { item_count / 7 + 1 } else { 1 };
            for page in 0..back_count {
                let index = (page * 8).min(self.nodes.len());
                self.nodes.insert(index, SelectNode::BackBox);
                self.songs.insert(index, back_box_bar());
            }
        }
        if !candidate_indices.is_empty() {
            self.nodes.push(SelectNode::Random(candidate_indices));
            self.songs.push(random_bar());
        }
        self.cursor = self.cursor.min(self.nodes.len().saturating_sub(1));
    }

    fn inherited_background_type(&self, directory: &Path) -> usize {
        // OpenTaiko uses CSongListNode.BgType only for an explicit #BGTYPE;
        // HGenreBar falls back to texture "0" for ordinary TJA root entries.
        let mut current = Some(directory);
        while let Some(path) = current {
            if let Some(index) = self.folder_indices.get(path) {
                if let Some(background_type) = self
                    .folders
                    .get(*index)
                    .and_then(|folder| folder.background_type)
                {
                    return background_type;
                }
            }
            current = path.parent();
        }
        CUSTOM_CHARTS_BACKGROUND_TYPE
    }

    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize, now_ms: f64) {
        self.render_impl(pixels, width, height, now_ms, None);
    }

    /// Continue the very same song-select stage behind difficulty selection.
    /// The background/menu epochs stay absolute; only ctDifficultyIn is relative.
    #[allow(clippy::too_many_arguments)]
    pub fn render_difficulty_underlay(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
        counter: f64,
        cue: tja_skin::MenuCharacterCue,
        course: usize,
    ) {
        self.render_impl(pixels, width, height, now_ms, Some((counter, cue, course)));
    }

    /// Legacy stage foreground runs after the difficulty actor, using the
    /// same retained character textures and absolute loop epoch.
    #[allow(clippy::too_many_arguments)]
    pub fn render_difficulty_foreground(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
        cue: tja_skin::MenuCharacterCue,
        course: usize,
    ) {
        if !self.skin.legacy_foreground_on_top() {
            return;
        }
        let gs =
            (width as f32 / self.skin.resolution.0).min(height as f32 / self.skin.resolution.1);
        let selected_score = self.selected_high_score(Some(course));
        let cue = self.menu_character_cue(now_ms, Some(cue));
        self.skin.draw_foreground(
            &mut tja_render::Frame::new(pixels, width, height),
            gs,
            now_ms,
            cue,
            course,
            selected_score,
            true,
        );
    }

    fn render_impl(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
        difficulty: Option<(f64, tja_skin::MenuCharacterCue, usize)>,
    ) {
        // Aspect-fit the 1920x1080 skin space into the buffer.
        let gs =
            (width as f32 / self.skin.resolution.0).min(height as f32 / self.skin.resolution.1);
        let mut frame = tja_render::Frame::new(pixels, width, height);
        let scroll = self.scroll_animation_progress(now_ms);
        let center_open = self.center_open_progress(now_ms);
        let box_transition = self.box_animation_progress(now_ms);
        let bar_flash = self.bar_flash_progress(now_ms);
        let score_frame_anime = self.score_frame_progress(now_ms);
        let menu_character = self.menu_character_cue(now_ms, difficulty.map(|state| state.1));
        let table = self.skin.hud_table_index(difficulty.map(|state| state.2));
        let counts = self.hud_counts[table];
        self.skin.set_hud_stats(SelectionHudStats {
            score_rank_counts: counts.score_rank_counts,
            crown_counts: counts.crown_counts,
            medals: counts.medals.min(i32::MAX as i64) as i32,
        });
        self.skin
            .set_selected_high_score(self.selected_high_score(difficulty.map(|state| state.2)));
        let selected_preimage = match self.nodes.get(self.cursor) {
            Some(SelectNode::Song(index)) => self
                .entries
                .get(*index)
                .and_then(|entry| entry.preimage.as_deref())
                .map(Path::new),
            _ => None,
        };
        let selected_dan_songs = match self.nodes.get(self.cursor) {
            Some(SelectNode::Song(index)) => self
                .entries
                .get(*index)
                .map(|entry| entry.dan_songs.as_slice())
                .unwrap_or_default(),
            _ => &[],
        };
        if let Some(mode) = match self.filter {
            SelectFilter::Dan => Some(tja_skin::SpecialSelectMode::Dan),
            SelectFilter::Tower => Some(tja_skin::SpecialSelectMode::Tower),
            _ => None,
        } {
            frame.fill(0xFF10_1010);
            self.skin.draw_special_stage(
                &mut frame,
                gs,
                &self.songs,
                self.cursor,
                mode,
                now_ms,
                self.dan_challenge_choice,
                selected_dan_songs,
            );
            return;
        }
        self.skin.draw_animated_with_preimage(
            &mut frame,
            gs,
            &self.songs,
            self.cursor,
            now_ms,
            SelectAnimation {
                omit_foreground: difficulty.is_some() && self.skin.legacy_foreground_on_top(),
                difficulty_counter: difficulty.map(|state| state.0),
                selected_course: difficulty.map(|state| state.2),
                menu_character,
                scroll,
                center_open,
                box_transition,
                bar_flash,
                score_frame_anime,
            },
            selected_preimage,
        );
        if let Some(state)=self.search_context{self.skin.draw_difficulty_search(&mut frame,gs,state);}
    }

    fn scroll_animation_progress(&mut self, now_ms: f64) -> Option<SongScroll> {
        let duration_ms = self.skin.scroll_duration_ms();
        let animation = self.scroll_animation.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = (now_ms - started_at_ms).max(0.0);
        if elapsed_ms >= duration_ms {
            self.scroll_animation = None;
            return None;
        }
        let eased = (elapsed_ms / duration_ms * std::f64::consts::FRAC_PI_2).sin() as f32;
        Some(SongScroll {
            direction: animation.direction,
            progress: eased,
        })
    }

    fn center_open_progress(&mut self, now_ms: f64) -> Option<SongBarOpen> {
        let animation = self.center_open_animation.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = (now_ms - started_at_ms).max(0.0);
        let counter = (elapsed_ms / 2.0).floor().min(260.0) as u16;
        if counter >= 260 {
            self.center_open_animation = None;
            return None;
        }
        Some(SongBarOpen { counter })
    }

    /// Advance `ctBarFlash` (0..2700, 1ms per tick); `None` once it ends, like
    /// the C# counter's `IsEnded`.
    fn bar_flash_progress(&mut self, now_ms: f64) -> Option<BarFlash> {
        let animation = self.bar_flash.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let counter = ((now_ms - started_at_ms).max(0.0)).floor().min(2700.0) as u16;
        if counter >= BarFlash::END_VALUE {
            self.bar_flash = None;
            return None;
        }
        Some(BarFlash { counter })
    }

    /// Advance `ctScoreFrameAnime` (0..6000 TickLoop). The C# draw loop only
    /// ticks it while `BarAnimeCount == 1.0`, so the loop freezes whenever the
    /// centre bar is still settling.
    fn score_frame_progress(&mut self, now_ms: f64) -> Option<u16> {
        if self.center_open_animation.is_some() {
            return None;
        }
        let animation = self.score_frame_anime.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = (now_ms - started_at_ms).max(0.0);
        Some((elapsed_ms.floor() as i64).rem_euclid(6000) as u16)
    }
}

pub(crate) fn nearest_box_index(mut directory: &Path, folders: &HashMap<PathBuf, usize>) -> Option<usize> {
    loop {
        if let Some(index) = folders.get(directory) {
            return Some(*index);
        }
        directory = directory.parent()?;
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
        text_colors: folder.font_color.map(|color| (color, text_colors.1)).unwrap_or(text_colors),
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

#[cfg(test)]
mod tests {
    #[test]
    fn source_searchd_folder_drives_difficulty_level_filter_and_back(){
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut song=entry_at("/songs/chart.tja","Search target","");song.levels[2]=8;song.levels[3]=10;
        let folder=tja_library::BoxRecord{font_color:None,box_character:"0".into(),path:"/songs/search".into(),title:"Search".into(),genre:"SearchD".into(),
            background_type:None,background_color:0xffffffff,bar_color:0xffffffff};
        let mut select=SelectSession::new_with_boxes(&root,vec![song],vec![folder]);
        select.cursor=select.nodes.iter().position(|node|matches!(node,super::SelectNode::Box(_))).unwrap();
        assert!(select.decide().is_none());assert_eq!(select.search_context,Some([3,8,0]));
        select.move_cursor(-1);select.decide();assert_eq!(select.search_context,Some([2,6,1]));
        select.move_cursor(2);select.decide();assert_eq!(select.difficulty_search,Some((2,8)));
        assert!(select.nodes.iter().any(|node|matches!(node,super::SelectNode::Song(0))));
        select.cursor=0;assert!(matches!(select.nodes[0],super::SelectNode::BackBox));select.decide();
        assert!(select.difficulty_search.is_none());assert!(select.nodes.iter().any(|node|matches!(node,super::SelectNode::Box(_))));
    }

    #[test]
    fn menu_raster_resolution_is_the_authored_skin_canvas_not_a_fixed_1080p_value() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let legacy = SelectSession::new(
            &root.join("../../app/src/main/assets/skins/jpn-nijiiro"),
            Vec::new(),
        );
        assert_eq!(legacy.resolution(), (1280, 720));
        let simple = SelectSession::new(
            &root.join("../../app/src/main/assets/open-taiko"),
            Vec::new(),
        );
        assert_eq!(simple.resolution(), (1920, 1080));
    }
    use super::{
        format_scan_issue_summary, song_table_state, SelectEntry, SelectFilter, SelectSession,
        SelectSessionSlot, SharedScoreStore, CUSTOM_CHARTS_BACKGROUND_TYPE,
    };
    use std::path::Path;
    use tja_library::score_store::ScoreStore;
    use tja_skin::{BoxTransition, SongBarKind};

    fn entry(chart: &str, audio: &str) -> SelectEntry {
        SelectEntry {
            metadata: Default::default(),
            title: chart.into(),
            genre: String::new(),
            level: 1,
            course_index: 1,
            course: "NORMAL".into(),
            path: format!("/songs/{chart}.tja"),
            audio: Some(format!("/songs/{audio}.ogg")),
            preimage: None,
            subtitle: String::new(),
            levels: [-1, 1, -1, -1, -1],
            bpms: [120; 3],
            rank_ceilings: [0; 5],
            maker: String::new(),
            dan_songs: Vec::new(),
        }
    }

    #[test]
    fn dan_and_tower_filters_expose_only_their_selected_course_entries() {
        let root = Path::new("__missing_select_skin__");
        let normal = entry("normal", "normal");
        let mut dan = entry("dan", "dan");
        dan.course_index = 5;
        dan.course = "DAN".into();
        let mut tower = entry("tower", "tower");
        tower.course_index = 6;
        tower.course = "TOWER".into();
        let mut session = SelectSession::new(root, vec![normal, dan, tower]);

        session.set_filter(SelectFilter::Dan);
        assert_eq!(
            session
                .songs
                .iter()
                .filter(|bar| bar.kind == SongBarKind::Song)
                .map(|bar| bar.course_index)
                .collect::<Vec<_>>(),
            vec![5]
        );
        session.set_filter(SelectFilter::Tower);
        assert_eq!(
            session
                .songs
                .iter()
                .filter(|bar| bar.kind == SongBarKind::Song)
                .map(|bar| bar.course_index)
                .collect::<Vec<_>>(),
            vec![6]
        );
        session.set_filter(SelectFilter::All);
        assert_eq!(
            session
                .songs
                .iter()
                .filter(|bar| bar.kind == SongBarKind::Song)
                .map(|bar| bar.course_index)
                .collect::<Vec<_>>(),
            vec![1]
        );
    }

    #[test]
    fn dan_select_requires_challenge_confirmation_and_back_cancels_it() {
        let mut dan = entry("dan", "dan");
        dan.course_index = 5;
        dan.course = "DAN".into();
        let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![dan]);
        session.set_filter(SelectFilter::Dan);

        assert_eq!(session.decide(), None);
        assert_eq!(session.dan_challenge_choice, Some(0));
        assert_eq!(session.decide(), None);
        assert_eq!(session.dan_challenge_choice, None);
        assert_eq!(session.decide(), None);
        session.move_cursor(1);
        assert_eq!(session.dan_challenge_choice, Some(1));
        assert_eq!(session.decide(), Some("/songs/dan.tja".into()));
    }

    fn entry_at(path: &str, title: &str, audio: &str) -> SelectEntry {
        SelectEntry {
            metadata: Default::default(),
            title: title.into(),
            genre: "Anime".into(),
            level: 1,
            course_index: 3,
            course: "ONI".into(),
            path: path.into(),
            audio: Some(audio.into()),
            preimage: None,
            subtitle: String::new(),
            levels: [-1, -1, -1, 1, -1],
            bpms: [120; 3],
            rank_ceilings: [0; 5],
            maker: String::new(),
            dan_songs: Vec::new(),
        }
    }

    fn finish_scroll(session: &mut SelectSession, start_ms: f64) {
        let duration_ms = session.skin.scroll_duration_ms();
        session.scroll_animation_progress(start_ms);
        session.scroll_animation_progress(start_ms + duration_ms);
    }

    /// Decide on a box node and run the ctBoxOpen transition to completion.
    fn decide_box(session: &mut SelectSession, start_ms: f64) {
        assert_eq!(session.decide(), None, "box decide starts the flight");
        let mut now_ms = start_ms;
        while let Some(transition) = session.box_animation_progress(now_ms) {
            now_ms += 16.0;
            let _ = transition;
        }
    }

    fn scroll_sample(session: &mut SelectSession, now_ms: f64) -> Option<(i32, f32)> {
        session
            .scroll_animation_progress(now_ms)
            .map(|scroll| (scroll.direction, scroll.progress))
    }

    fn center_open_sample(session: &mut SelectSession, now_ms: f64) -> Option<u16> {
        session
            .center_open_progress(now_ms)
            .map(|transition| transition.counter)
    }

    #[test]
    fn folder_decide_flies_bars_and_swaps_halfway_through_ctboxopen() {
        let outer = std::path::PathBuf::from("/songs/box");
        let folders = vec![tja_library::BoxRecord { font_color: None,
            box_character: "0".into(),
            path: outer.clone(),
            title: "Folder".into(),
            genre: "Anime".into(),
            background_type: Some(1),
            background_color: 0xFFFF_FFFF,
            bar_color: 0xFFFF_FFFF,
        }];
        let mut session = SelectSession::new_with_boxes(
            Path::new("__missing_select_skin__"),
            vec![
                entry_at("/songs/root.tja", "Root", "/songs/root.wav"),
                entry_at("/songs/box/inside.tja", "Inside", "/songs/box/inside.wav"),
            ],
            folders,
        );
        while session.songs[session.cursor()].kind != SongBarKind::Box {
            session.move_cursor(1);
            finish_scroll(&mut session, 0.0);
        }
        let root_song_count = session.songs.len();
        // Decide starts ctBoxOpen at 200 and locks navigation.
        assert_eq!(session.decide(), None);
        assert_eq!(session.move_cursor(1), ());
        assert_eq!(
            session.box_animation_progress(1_000.0).map(|t| t.value),
            Some(200.0),
            "the first frame only starts the counter"
        );
        assert_eq!(session.decide(), None, "input locks during the flight");
        // Before the swap the root list is still visible.
        let before_swap = session
            .box_animation_progress(1_000.0 + 1_000.0)
            .expect("still flying before the swap");
        assert!(before_swap.value < BoxTransition::SWAP_VALUE);
        assert_eq!(session.songs.len(), root_song_count);
        // Past the swap the folder list replaced the root list.
        session.box_animation_progress(1_000.0 + 2_200.0);
        assert!(session
            .songs
            .iter()
            .any(|song| song.kind == SongBarKind::BackBox));
        // The counter ends at 2700 and clears the transition.
        assert_eq!(session.box_animation_progress(1_000.0 + 4_000.0), None);
        session.box_animation_progress(1_000.0 + 4_100.0);
        assert_eq!(
            session.decide(),
            None,
            "back box decide restarts cleanly after the transition"
        );
        let mut now_ms = 5_000.0;
        while session.box_animation_progress(now_ms).is_some() {
            now_ms += 16.0;
        }
        assert_eq!(
            session.songs.len(),
            root_song_count,
            "close restores the root list"
        );
    }

    #[test]
    fn box_def_folders_open_back_and_keep_song_audio_paired() {
        let outer = std::path::PathBuf::from("/songs/box");
        let nested = outer.join("nested");
        let folders = vec![
            tja_library::BoxRecord { font_color: None,
            box_character: "0".into(),
                path: outer.clone(),
                title: "Folder".into(),
                genre: "Anime".into(),
                background_type: Some(1),
                background_color: 0xFFFF_FFFF,
                bar_color: 0xFFFF_FFFF,
            },
            tja_library::BoxRecord { font_color: None,
            box_character: "0".into(),
                path: nested.clone(),
                title: "Nested".into(),
                genre: "Variety".into(),
                background_type: Some(5),
                background_color: 0xFFFF_FFFF,
                bar_color: 0xFFFF_FFFF,
            },
        ];
        let mut session = SelectSession::new_with_boxes(
            Path::new("__missing_select_skin__"),
            vec![
                entry_at("/songs/root.tja", "Root", "/songs/root.wav"),
                entry_at("/songs/box/direct.tja", "Direct", "/songs/box/direct.wav"),
                entry_at(
                    "/songs/box/nested/inside.tja",
                    "Inside",
                    "/songs/box/nested/inside.wav",
                ),
            ],
            folders,
        );

        assert_eq!(session.songs[0].kind, SongBarKind::Box);
        assert_eq!(session.songs[0].background_type, 1);
        decide_box(&mut session, 1_000.0);
        assert_eq!(session.songs[0].kind, SongBarKind::BackBox);
        assert_eq!(session.songs[1].title, "Direct");
        assert_eq!(session.songs[1].background_type, 1);
        assert_eq!(session.songs[2].kind, SongBarKind::Box);
        assert_eq!(session.songs[2].background_type, 5);
        session.move_cursor(1);
        finish_scroll(&mut session, 0.0);
        assert_eq!(session.decide(), Some("/songs/box/direct.tja".into()));
        assert_eq!(session.decide_audio(), Some("/songs/box/direct.wav".into()));

        session.move_cursor(1);
        finish_scroll(&mut session, 1_000.0);
        decide_box(&mut session, 2_000.0);
        assert_eq!(session.songs[0].kind, SongBarKind::BackBox);
        assert_eq!(session.songs[1].title, "Inside");
        assert_eq!(session.songs[1].background_type, 5);
        decide_box(&mut session, 3_000.0);
        assert_eq!(session.songs[2].kind, SongBarKind::Box);
    }

    #[test]
    fn tja_genre_does_not_override_opentaiko_folder_background_type() {
        let mut chart = entry_at("/songs/hypernova.tja", "HYPERNOVA", "/songs/hypernova.ogg");
        chart.genre = "ナムコオリジナル".into();
        chart.subtitle = "「SUPERNOVA」Remixed by モリモリあつし".into();
        let session = SelectSession::new(Path::new("__missing_select_skin__"), vec![chart]);
        let song = &session.songs[0];
        assert_eq!(song.genre, 3, "GENRE still selects the Namco bar texture");
        assert_eq!(song.subtitle, "「SUPERNOVA」Remixed by モリモリあつし");
        assert_eq!(
            song.background_type, CUSTOM_CHARTS_BACKGROUND_TYPE,
            "OpenTaiko keeps the default background for a root TJA when no box.def overrides it"
        );
    }

    #[test]
    fn selected_chart_and_audio_stay_paired_when_cursor_moves() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![
                entry("second", "second"),
                entry("shortened_chart", "Original Wave"),
            ],
        );
        // Songs render in the default PathAscending order, so "second" sorts
        // ahead of "shortened_chart" regardless of the insertion order.
        assert_eq!(session.decide(), Some("/songs/second.tja".into()));
        assert_eq!(session.decide_audio(), Some("/songs/second.ogg".into()));

        session.move_cursor(1);
        finish_scroll(&mut session, 0.0);
        assert_eq!(session.decide(), Some("/songs/shortened_chart.tja".into()));
        assert_eq!(
            session.decide_audio(),
            Some("/songs/Original Wave.ogg".into())
        );
    }

    #[test]
    fn random_row_is_visible_and_keeps_the_chosen_chart_with_its_audio() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first"), entry("second", "second")],
        );
        assert_eq!(session.songs.len(), 3);
        assert_eq!(session.songs[2].kind, SongBarKind::Random);

        session.move_cursor(2);
        let path = session.decide().expect("random entry chooses a chart");
        let audio = session.decide_audio().expect("chosen chart has audio");
        assert!(
            (path == "/songs/first.tja" && audio == "/songs/first.ogg")
                || (path == "/songs/second.tja" && audio == "/songs/second.ogg"),
            "random chart and audio must remain paired: {path} / {audio}"
        );
        assert_eq!(session.decide_course(), Some(1));
    }

    #[test]
    fn song_select_scroll_matches_skin_timing_easing_and_input_lock() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first"), entry("second", "second")],
        );
        assert_eq!(session.skin.scroll_duration_ms(), 120.0);

        session.move_cursor(1);
        assert_eq!(session.cursor(), 1);
        assert_eq!(
            session.decide(),
            None,
            "OpenTaiko locks decide during scroll"
        );
        assert_eq!(scroll_sample(&mut session, 1_000.0), Some((1, 0.0)));
        let halfway = scroll_sample(&mut session, 1_060.0).expect("scroll remains active halfway");
        assert_eq!(halfway.0, 1);
        assert!((halfway.1 - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
        assert_eq!(
            scroll_sample(&mut session, 1_040.0),
            Some(halfway),
            "backward frame times cannot rewind the animation"
        );

        session.move_cursor(-1);
        assert_eq!(session.cursor(), 1, "input is ignored during movement");
        assert_eq!(scroll_sample(&mut session, 1_120.0), None);
        session.move_cursor(-1);
        assert_eq!(session.cursor(), 0, "input resumes at the skin duration");
    }

    #[test]
    fn center_bar_opens_after_opentaiko_delay_and_settles_at_520ms() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first")],
        );
        assert_eq!(center_open_sample(&mut session, 1_000.0), Some(0));
        assert_eq!(center_open_sample(&mut session, 1_198.0), Some(99));
        assert_eq!(center_open_sample(&mut session, 1_200.0), Some(100));
        assert_eq!(center_open_sample(&mut session, 1_400.0), Some(200));
        assert_eq!(center_open_sample(&mut session, 1_460.0), Some(230));
        assert_eq!(center_open_sample(&mut session, 1_458.0), Some(230));
        assert_eq!(center_open_sample(&mut session, 1_520.0), None);

        session.move_cursor(1);
        assert_eq!(center_open_sample(&mut session, 2_000.0), Some(0));
    }

    #[test]
    fn retained_menu_foreground_uses_the_song_decision_epoch() {
        use tja_skin::MenuCharacterCue as Cue;
        let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![entry("first", "first")]);
        session.begin_difficulty(1000.0);
        assert_eq!(session.menu_character_cue(1350.0, Some(Cue::Select {elapsed_ms: 0.0})),
            Cue::Select {elapsed_ms: 350.0});
        assert_eq!(session.menu_character_cue(1400.0, Some(Cue::Jump {elapsed_ms: 20.0})),
            Cue::Jump {elapsed_ms: 20.0});
    }

    #[test]
    fn preview_cache_reuses_one_selection_and_replaces_changed_chart_or_audio() {
        let mut session=SelectSession::new(Path::new("__missing_select_skin__"),vec![entry("first","first")]);
        let first=session.preview_selection_for(0).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first,&session.preview_selection_for(0).unwrap()));
        session.entries[0].audio=Some("/songs/replaced.ogg".into());
        let replaced_audio=session.preview_selection_for(0).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&first,&replaced_audio));
        assert_eq!(replaced_audio.audio,"/songs/replaced.ogg");
        assert_eq!(first.audio,"/songs/first.ogg","an in-flight decoder keeps its immutable selection");
        session.entries[0].path="/songs/replaced.tja".into();
        let replaced_chart=session.preview_selection_for(0).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&replaced_audio,&replaced_chart));
        assert_eq!(replaced_chart.chart,"/songs/replaced.tja");
        session.entries[0].audio=None;
        assert!(session.preview_selection_for(0).is_none());
    }

    #[test]
    fn song_preview_waits_for_list_scroll_but_not_center_bar_opening() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first"),entry("second","second")],
        );

        assert!(session.preview_ready());
        assert_eq!(center_open_sample(&mut session, 1_000.0), Some(0));
        assert!(session.preview_ready(),"opening the centre bar must not add a second preview wait");
        assert_eq!(center_open_sample(&mut session, 1_520.0), None);
        assert!(session.preview_ready());
        session.move_cursor(1);
        assert!(!session.preview_ready(),"a pending scroll blocks preview immediately");
        assert!(scroll_sample(&mut session,2_000.0).is_some());
        assert!(!session.preview_ready());
        assert!(scroll_sample(&mut session,2_120.0).is_none());
        assert!(session.preview_ready(),"the completed scroll releases preview independently of ctBarOpen");
        assert!(center_open_sample(&mut session,2_120.0).is_some());
        assert!(session.preview_ready());
    }

    #[test]
    fn decide_starts_and_completes_ctbarflash() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first")],
        );
        assert_eq!(
            session.bar_flash_progress(1_000.0),
            None,
            "idle before decide"
        );
        assert_eq!(session.decide().as_deref(), Some("/songs/first.tja"));
        assert_eq!(
            session.bar_flash_progress(1_000.0),
            Some(tja_skin::select::BarFlash { counter: 0 }),
            "the first frame only starts the counter"
        );
        assert_eq!(
            session
                .bar_flash_progress(1_100.0)
                .map(|flash| flash.counter),
            Some(100)
        );
        assert_eq!(
            session
                .bar_flash_progress(1_050.0)
                .map(|flash| flash.counter),
            Some(100),
            "backward frame times cannot rewind the flash"
        );
        assert_eq!(
            session.bar_flash_progress(3_700.0),
            None,
            "IsEnded at 2700 returns to the plain frame"
        );

        session.move_cursor(1);
        assert_eq!(
            session.bar_flash_progress(4_000.0),
            None,
            "cursor moves do not restart the flash"
        );
    }

    #[test]
    fn box_decide_flashes_the_selection_frame_too() {
        let outer = std::path::PathBuf::from("/songs/box");
        let folders = vec![tja_library::BoxRecord { font_color: None,
            box_character: "0".into(),
            path: outer.clone(),
            title: "Folder".into(),
            genre: "Anime".into(),
            background_type: None,
            background_color: 0xFFFF_FFFF,
            bar_color: 0xFFFF_FFFF,
        }];
        let mut session = SelectSession::new_with_boxes(
            Path::new("__missing_select_skin__"),
            vec![entry_at(
                "/songs/box/inside.tja",
                "Inside",
                "/songs/box/inside.wav",
            )],
            folders,
        );
        while session.songs[session.cursor()].kind != SongBarKind::Box {
            session.move_cursor(1);
            finish_scroll(&mut session, 0.0);
        }
        assert_eq!(session.decide(), None);
        assert_eq!(
            session.bar_flash_progress(1_000.0),
            Some(tja_skin::select::BarFlash { counter: 0 }),
            "folder open starts ctBarFlash"
        );
    }

    #[test]
    fn song_bars_carry_the_save_file_crown_and_rank_table() {
        use std::sync::{Arc, Mutex};
        let store: SharedScoreStore = Arc::new(Mutex::new(ScoreStore::default()));
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result("/songs/first.tja", 3, 10, 1_000_000, 999, 0, 0, 0, true, false, 1_000_000);
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result("/songs/second.tja", 0, 3, 400_000, 30, 0, 5, 0, true, false, 1_000_000);

        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first"), entry("second", "second")],
        );
        assert_eq!(session.songs[0].clears, [0; 5], "no save attached yet");
        session.attach_save(Arc::clone(&store));
        // SaveFile.cs L362-363: table value = EClearStatus + 1 / rank + 1.
        assert_eq!(session.songs[0].clears, [0, 0, 0, 4, 0], "all perfect");
        assert_eq!(session.songs[0].ranks, [0, 0, 0, 7, 0], "1M rank tier");
        assert_eq!(session.hud_counts[1].score_rank_counts, [0; 7]);
        assert_eq!(session.hud_counts[5].score_rank_counts, [0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(
            session.songs[1].clears,
            [2, 0, 0, 0, 0],
            "cleared with misses"
        );
        assert_eq!(session.songs[1].ranks, [0, 0, 0, 0, 0], "below 500k");

        // A result recorded after attaching refreshes the bar marks too.
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result("/songs/second.tja", 0, 3, 700_000, 80, 0, 0, 0, true, false, 1_000_000);
        session.refresh_hud_counts();
        assert_eq!(session.hud_counts[0].score_rank_counts, [0, 0, 1, 0, 0, 0, 0]);
        assert_eq!(session.hud_counts[5].score_rank_counts, [0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(
            session.songs[1].clears,
            [4, 0, 0, 0, 0],
            "all perfect on refresh"
        );
        assert_eq!(
            session.songs[1].ranks,
            [3, 0, 0, 0, 0],
            "700k tier on refresh"
        );
    }

    #[test]
    fn indexed_ceiling_repairs_legacy_ranks_before_caching_the_select_board() {
        let path=std::env::temp_dir().join(format!("select-rank-migrate-{}.dat",std::process::id()));
        std::fs::write(&path,"medals=42\nsong\t/songs/ceiling.tja\ncourse\t3\t1000000\t6\t3\t8\t99\n").unwrap();
        let mut chart=entry("ceiling","ceiling");
        chart.course_index=3;
        chart.levels=[-1,-1,-1,5,-1];
        chart.rank_ceilings=[0,0,0,1_000_020,0];
        let store=std::sync::Arc::new(std::sync::Mutex::new(ScoreStore::load(&path)));
        let mut select=SelectSession::new(Path::new("__missing_select_skin__"),vec![chart]);
        select.attach_save(std::sync::Arc::clone(&store));
        assert_eq!(select.hud_counts[5].score_rank_counts,[0,0,0,0,0,1,0]);
        assert_eq!(select.songs[0].ranks[3],6,"source table encodes rank + 1");
        assert_eq!(select.songs[0].clears[3],4);
        let store=store.lock().unwrap();
        let best=store.course_bests("/songs/ceiling.tja").unwrap()[3].unwrap();
        assert_eq!((best.score,best.play_count,best.last_played_ms),(1_000_000,8,99));
        assert_eq!(store.medals,42);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn profile_high_score_follows_selected_course_and_does_not_borrow_another_record() {
        let mut chart = entry("ranks", "ranks");
        chart.levels = [1, 2, 3, 4, 5];
        let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![chart]);
        let mut store = ScoreStore::default();
        for (course, score) in [(0, 500_000), (2, 700_000), (3, 900_000), (4, 1_000_000)] {
            store.record_result("/songs/ranks.tja", course, 5, score, 100, 0, 0, 0, true, false, 1_000_000);
        }
        session.attach_save(std::sync::Arc::new(std::sync::Mutex::new(store)));
        assert_eq!(session.selected_high_score(None), Some((1, 0)), "unplayed Normal must not borrow Easy");
        for (course, score) in [(0, 500_000), (1, 0), (2, 700_000), (3, 900_000), (4, 1_000_000)] {
            assert_eq!(session.selected_high_score(Some(course)), Some((course, score)));
        }
    }

    #[test]
    fn song_table_state_maps_the_store_records_to_table_values() {
        let mut store = ScoreStore::default();
        store.record_result("/a.tja", 2, 5, 800_000, 50, 0, 0, 0, true, false, 1_000_000);
        store.record_result("/missing-path.tja", 1, 5, 600_000, 20, 5, 0, 0, true, false, 1_000_000);
        let (clears, ranks) = song_table_state(&store, "/a.tja");
        assert_eq!(clears, [0, 0, 4, 0, 0], "no-miss clear records all perfect");
        assert_eq!(ranks, [0, 0, 4, 0, 0], "800k is the 4th tier");
        assert_eq!(song_table_state(&store, "/none.tja"), ([0; 5], [0; 5]));
    }

    #[test]
    fn score_frame_breathing_only_ticks_after_the_centre_bar_settles() {
        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first"), entry("second", "second")],
        );
        assert_eq!(
            session.score_frame_progress(1_000.0),
            None,
            "OpenTaiko's fresh ctScoreFrameAnime never ticks before the first move"
        );
        session.move_cursor(1);
        assert_eq!(
            session.score_frame_progress(1_000.0),
            None,
            "TickLoop waits for BarAnimeCount == 1.0"
        );
        finish_scroll(&mut session, 1_000.0);
        let mut now_ms = 1_000.0;
        while session.center_open_progress(now_ms).is_some() {
            now_ms += 16.0;
        }
        assert_eq!(session.score_frame_progress(2_000.0), Some(0));
        assert_eq!(session.score_frame_progress(2_000.0 + 2_745.0), Some(2_745));
        assert_eq!(
            session.score_frame_progress(2_000.0 + 6_000.0),
            Some(0),
            "the 6000-tick loop wraps"
        );
        session.move_cursor(1);
        finish_scroll(&mut session, 9_000.0);
        assert_eq!(
            session.score_frame_progress(9_000.0),
            None,
            "moving restarts ctScoreFrameAnime from zero"
        );
    }

    #[test]
    fn scan_issue_summary_shows_safe_names_and_caps_the_example_list() {
        let failures: Vec<_> = (0..12)
            .map(|index| tja_library::ScanFailure {
                path: Path::new("/songs").join(format!("bad-{index}.tja")),
                reason: if index == 0 {
                    "bad\nchart".to_string()
                } else {
                    "invalid chart".to_string()
                },
            })
            .collect();
        let summary = format_scan_issue_summary(&failures);
        let lines: Vec<_> = summary.lines().collect();
        assert_eq!(lines[0], "12");
        assert_eq!(lines.len(), 11, "at most ten diagnostics are returned");
        assert_eq!(lines[1], "bad-0.tja\tbad chart");
        assert_eq!(lines[10], "bad-9.tja\tinvalid chart");
    }

    #[test]
    fn stale_select_handles_cannot_read_or_retire_replacement() {
        let mut slot = SelectSessionSlot::new();
        let make = || SelectSession::new(Path::new("__missing_select_skin__"), Vec::new());
        let first = slot.install(make());
        let retained = slot
            .get(first)
            .expect("difficulty retains its own generation");
        let second = slot.install(make());
        assert!(second > first);
        assert!(slot.get(0).is_none());
        assert!(slot.get(first).is_none());
        assert!(slot.retire(first).is_none());
        assert!(slot.get(second).is_some());
        assert!(slot.retire(second).is_some());
        assert!(slot.get(second).is_none());
        assert!(slot.retire(second).is_none());
        let third = slot.install(make());
        assert!(third > second);
        assert!(slot.get(second).is_none());
        assert!(slot.current().is_some());
        assert_eq!(
            retained.lock().unwrap().cursor(),
            0,
            "retained actor remains alive after the Activity is replaced"
        );
        assert!(!std::sync::Arc::ptr_eq(&retained, &slot.current().unwrap()));
    }
}
