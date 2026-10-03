//! Song select session: the OpenTaiko song-select scene driven by the Rust
//! skin loader. The shell only forwards navigation input and blits frames.

use std::cell::Cell;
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

/// A retired Activity must not render or destroy a newer selection session.
#[cfg(any(target_os = "android", test))]
pub(crate) struct SelectSessionSlot {
    generation: i64,
    session: Option<SharedSelectSession>,
}

#[cfg(any(target_os = "android", test))]
impl SelectSessionSlot {
    pub const fn new() -> Self {
        Self {
            generation: 0,
            session: None,
        }
    }

    pub fn install(&mut self, session: SelectSession) -> i64 {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("select handle exhausted");
        self.session = Some(std::sync::Arc::new(std::sync::Mutex::new(session)));
        self.generation
    }

    pub fn current(&self) -> Option<SharedSelectSession> {
        self.session.clone()
    }

    pub fn get(&self, handle: i64) -> Option<SharedSelectSession> {
        if handle != self.generation || handle == 0 {
            return None;
        }
        self.session.clone()
    }

    pub fn retire(&mut self, handle: i64) -> Option<SharedSelectSession> {
        if handle != self.generation || handle == 0 {
            return None;
        }
        self.session.take()
    }
}

#[derive(Clone, Debug)]
pub struct SelectEntry {
    pub title: String,
    pub genre: String,
    pub level: i32,
    pub course_index: i32,
    pub course: String,
    pub path: String,
    pub audio: Option<String>,
    pub subtitle: String,
    pub levels: [i32; 5],
    pub bpm: i32,
    pub maker: String,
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
    skin: SelectSkin,
    entries: Vec<SelectEntry>,
    folders: Vec<tja_library::BoxRecord>,
    folder_indices: HashMap<PathBuf, usize>,
    current_folder: Option<PathBuf>,
    folder_stack: Vec<FolderState>,
    nodes: Vec<SelectNode>,
    songs: Vec<SongBar>,
    cursor: usize,
    scroll_animation: Option<ScrollAnimation>,
    center_open_animation: Option<CenterOpenAnimation>,
    box_animation: Option<BoxAnimation>,
    bar_flash: Option<BarFlashAnimation>,
    score_frame_anime: Option<ScoreFrameAnimation>,
    random_choice: Cell<Option<usize>>,
    save: Option<SharedScoreStore>,
    hud_counts: HudCounts,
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
            folders,
            folder_indices,
            current_folder: None,
            folder_stack: Vec::new(),
            nodes: Vec::new(),
            songs: Vec::new(),
            cursor: 0,
            scroll_animation: None,
            center_open_animation: Some(CenterOpenAnimation::pending()),
            box_animation: None,
            bar_flash: None,
            score_frame_anime: None,
            random_choice: Cell::new(None),
            save: None,
            hud_counts: HudCounts::default(),
        };
        session.rebuild_visible_items();
        session
    }

    pub fn move_cursor(&mut self, delta: i32) {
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

    pub fn menu_character_epoch_ms(&self) -> Option<f64> {
        self.skin.menu_character_epoch_ms()
    }

    /// Preserve ctBarFlash's song-decide epoch through asynchronous setup.
    pub fn begin_difficulty(&mut self, now_ms: f64) {
        self.bar_flash = Some(BarFlashAnimation {
            started_at_ms: Some(now_ms),
            last_frame_ms: now_ms,
        });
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
        self.hud_counts = store.lock().unwrap_or_else(|e| e.into_inner()).hud_counts();
        self.save = Some(store);
        self.rebuild_visible_items();
    }

    /// Debug visibility: cached vs live store HUD state.
    pub fn hud_debug(&self) -> String {
        let cached = self.hud_counts.medals;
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
            self.hud_counts = store.lock().unwrap_or_else(|e| e.into_inner()).hud_counts();
            self.rebuild_visible_items();
        }
    }

    fn selected_high_score(&self) -> Option<(usize, i32)> {
        let store = self.save.as_ref()?;
        let index = match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => *index,
            _ => return None,
        };
        let path = self.entries.get(index)?.path.clone();
        let store = store.lock().unwrap_or_else(|e| e.into_inner());
        store
            .high_score(&path)
            .map(|(course, score)| (course, score.min(i32::MAX as i64) as i32))
    }

    /// Chart path of the selected song.
    pub fn decide(&mut self) -> Option<String> {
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
                let folder = self.folders.get(index)?.path.clone();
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
            animation.value = BoxTransition::value_at(now_ms - started);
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

    fn rebuild_visible_items(&mut self) {
        let current_box = self
            .current_folder
            .as_ref()
            .and_then(|path| self.folder_indices.get(path).copied());
        let mut visible = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(parent) = Path::new(&entry.path).parent() else {
                continue;
            };
            if nearest_box_index(parent, &self.folder_indices) == current_box {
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
        if !self.folders.is_empty() {
            visible.sort_by(|left, right| left.0.cmp(&right.0));
        }
        let candidate_indices = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let chart = Path::new(&entry.path);
                let inside = self
                    .current_folder
                    .as_ref()
                    .is_none_or(|folder| chart.starts_with(folder));
                (inside && (0..=4).contains(&entry.course_index)).then_some(index)
            })
            .collect::<Vec<_>>();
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
                song.clears = clears;
                song.ranks = ranks;
            }
        }
        if self.current_folder.is_some() {
            let back_count = item_count / 7 + 1;
            for page in 0..back_count {
                let index = (page * 8).min(self.nodes.len());
                self.nodes.insert(index, SelectNode::BackBox);
                self.songs.insert(index, back_box_bar());
            }
        }
        if item_count > 0 {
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
        let selected_score = self.selected_high_score().or(Some((course, 0)));
        self.skin.draw_foreground(
            &mut tja_render::Frame::new(pixels, width, height),
            gs,
            now_ms,
            cue,
            course,
            selected_score,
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
        frame.fill(0xFF10_1010);
        let scroll = self.scroll_animation_progress(now_ms);
        let center_open = self.center_open_progress(now_ms);
        let box_transition = self.box_animation_progress(now_ms);
        let bar_flash = self.bar_flash_progress(now_ms);
        let score_frame_anime = self.score_frame_progress(now_ms);
        let menu_character = self
            .bar_flash
            .as_ref()
            .and_then(|flash| flash.started_at_ms)
            .map_or(tja_skin::MenuCharacterCue::Loop, |start| {
                tja_skin::MenuCharacterCue::Select {
                    elapsed_ms: (now_ms - start).max(0.0),
                }
            });
        self.skin.set_hud_stats(SelectionHudStats {
            score_rank_counts: self.hud_counts.score_rank_counts,
            crown_counts: self.hud_counts.crown_counts,
            medals: self.hud_counts.medals.min(i32::MAX as i64) as i32,
        });
        self.skin
            .set_selected_high_score(self.selected_high_score());
        self.skin.draw_animated(
            &mut frame,
            gs,
            &self.songs,
            self.cursor,
            now_ms,
            SelectAnimation {
                omit_foreground: difficulty.is_some() && self.skin.legacy_foreground_on_top(),
                difficulty_counter: difficulty.map(|state| state.0),
                selected_course: difficulty.map(|state| state.2),
                menu_character: difficulty.map_or(menu_character, |state| state.1),
                scroll,
                center_open,
                box_transition,
                bar_flash,
                score_frame_anime,
            },
        );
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

fn nearest_box_index(mut directory: &Path, folders: &HashMap<PathBuf, usize>) -> Option<usize> {
    loop {
        if let Some(index) = folders.get(directory) {
            return Some(*index);
        }
        directory = directory.parent()?;
    }
}

fn song_bar(entry: &SelectEntry, background_type: usize, text_colors: (u32, u32)) -> SongBar {
    SongBar {
        kind: SongBarKind::Song,
        title: entry.title.clone(),
        subtitle: entry.subtitle.clone(),
        genre: genre_index(&entry.genre),
        level: entry.level,
        course_index: entry.course_index,
        course: entry.course.clone(),
        levels: entry.levels,
        bpm: entry.bpm,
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
    if let Some(slots) = store.songs.get(path) {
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
        kind: SongBarKind::Box,
        title: folder.title.clone(),
        subtitle: String::new(),
        genre: genre_index(&folder.genre),
        level: 0,
        course_index: 0,
        course: String::new(),
        levels: [-1; 5],
        bpm: 0,
        maker: String::new(),
        background_type,
        background_color: folder.background_color,
        bar_color: folder.bar_color,
        text_colors,
        clears: [0; 5],
        ranks: [0; 5],
    }
}

fn back_box_bar() -> SongBar {
    SongBar {
        kind: SongBarKind::BackBox,
        title: "戻る".into(),
        subtitle: String::new(),
        genre: CUSTOM_CHARTS_BACKGROUND_TYPE,
        level: 0,
        course_index: 0,
        course: String::new(),
        levels: [-1; 5],
        bpm: 0,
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
        kind: SongBarKind::Random,
        title: "Random Song".into(),
        subtitle: String::new(),
        genre: CUSTOM_CHARTS_BACKGROUND_TYPE,
        level: 0,
        course_index: 0,
        course: String::new(),
        levels: [-1; 5],
        bpm: 0,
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
        format_scan_issue_summary, song_table_state, SelectEntry, SelectSession, SelectSessionSlot,
        SharedScoreStore, CUSTOM_CHARTS_BACKGROUND_TYPE,
    };
    use std::path::Path;
    use tja_library::score_store::ScoreStore;
    use tja_skin::{BoxTransition, SongBarKind};

    fn entry(chart: &str, audio: &str) -> SelectEntry {
        SelectEntry {
            title: chart.into(),
            genre: String::new(),
            level: 1,
            course_index: 1,
            course: "NORMAL".into(),
            path: format!("/songs/{chart}.tja"),
            audio: Some(format!("/songs/{audio}.ogg")),
            subtitle: String::new(),
            levels: [-1, 1, -1, -1, -1],
            bpm: 120,
            maker: String::new(),
        }
    }

    fn entry_at(path: &str, title: &str, audio: &str) -> SelectEntry {
        SelectEntry {
            title: title.into(),
            genre: "Anime".into(),
            level: 1,
            course_index: 3,
            course: "ONI".into(),
            path: path.into(),
            audio: Some(audio.into()),
            subtitle: String::new(),
            levels: [-1, -1, -1, 1, -1],
            bpm: 120,
            maker: String::new(),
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
        let folders = vec![tja_library::BoxRecord {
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
            tja_library::BoxRecord {
                path: outer.clone(),
                title: "Folder".into(),
                genre: "Anime".into(),
                background_type: Some(1),
                background_color: 0xFFFF_FFFF,
                bar_color: 0xFFFF_FFFF,
            },
            tja_library::BoxRecord {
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
                entry("shortened_chart", "Original Wave"),
                entry("second", "second"),
            ],
        );

        assert_eq!(session.decide(), Some("/songs/shortened_chart.tja".into()));
        assert_eq!(
            session.decide_audio(),
            Some("/songs/Original Wave.ogg".into())
        );

        session.move_cursor(1);
        finish_scroll(&mut session, 0.0);
        assert_eq!(session.decide(), Some("/songs/second.tja".into()));
        assert_eq!(session.decide_audio(), Some("/songs/second.ogg".into()));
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
        let folders = vec![tja_library::BoxRecord {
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
            .record_result("/songs/first.tja", 3, 10, 1_000_000, 999, 0, 0, true, false);
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result("/songs/second.tja", 0, 3, 400_000, 30, 0, 5, true, false);

        let mut session = SelectSession::new(
            Path::new("__missing_select_skin__"),
            vec![entry("first", "first"), entry("second", "second")],
        );
        assert_eq!(session.songs[0].clears, [0; 5], "no save attached yet");
        session.attach_save(Arc::clone(&store));
        // SaveFile.cs L362-363: table value = EClearStatus + 1 / rank + 1.
        assert_eq!(session.songs[0].clears, [0, 0, 0, 4, 0], "all perfect");
        assert_eq!(session.songs[0].ranks, [0, 0, 0, 7, 0], "1M rank tier");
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
            .record_result("/songs/second.tja", 0, 3, 700_000, 80, 0, 0, true, false);
        session.refresh_hud_counts();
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
    fn song_table_state_maps_the_store_records_to_table_values() {
        let mut store = ScoreStore::default();
        store.record_result("/a.tja", 2, 5, 800_000, 50, 0, 0, true, false);
        store.record_result("/missing-path.tja", 1, 5, 600_000, 20, 5, 0, true, false);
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
