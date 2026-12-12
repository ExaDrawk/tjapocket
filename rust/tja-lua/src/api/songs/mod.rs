//! Song list API: `RequestSongList` / `GenerateSongListSettings`, the song list handle, song nodes,
//! charts, dan songs and exams, and `SONGMOUNT`. Mirrors the C# `LuaSongList`, `LuaSongListSettings`,
//! `LuaSongNode`, `LuaSongChart`, `LuaSongDanSong`, `LuaSongDanExam`, `LuaDanBestPlay` and
//! `LuaSongMountFunc` (src/Lua/Classes/SongsManagement, src/Lua/Classes/LuaSongMount.cs).
//!
//! The tree is built from a `tja-library` scan that the host hands over with
//! [`SongLibrary::set_index`]; the song select is then driven entirely by Lua. Deviations from the
//! C# source, each taken where the Pocket has no equivalent yet:
//! - unique id: the chart's folder path. C# gives every chart in a folder the random key of that
//!   folder's `uniqueID.json` (CTja.cs:1101), so the tree shows one of them (see [`folder_unique_id`]).
//!   The Pocket writes no `uniqueID.json` into the user's song folders, so the path stands in for the key.
//! - `ChartMd5`, `GetPreimage`, `GetPlayerBestScore`, the custom commands, the video and demo fields,
//!   `Side`, the box text, the box types and the unlock data (locks, hidden index) have no source in
//!   `tja-library` yet; they return the C# defaults (nil, "", 0, false) instead.
//! - `Random Song (…)` / `Return (…)` titles use the English lang strings.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use mlua::{
    AnyUserData, Function, IntoLua, Lua, Result, Table, UserData, UserDataFields, UserDataMethods,
    Value,
};
use tja_core::{DanExam, DanExamType, DanSong, TjaSong};

/// `Difficulty.Dan` (CSongDict / Difficulty enum: Easy 0 … Oni 3, Edit 4, Tower 5, Dan 6).
pub(crate) const DAN_DIFFICULTY: i32 = 6;
use tja_library::{BoxRecord, CourseSummary, ScanReport, SongRecord};

use crate::api::color::{color_value, LuaColor};
use crate::api::config::ConfigStore;
use crate::api::unlock::{ChartFact, SongUnlockRow, SongUnlocks};
use crate::ctx::Ctx;
use crate::world::World;

/// C# `Difficulty` indices (src/Common/CConstants.cs:5-14): Easy, Normal, Hard, Oni, Edit, Tower, Dan, Total.
const DIFF_TOWER: i32 = 5;
const DIFF_DAN: i32 = 6;
const DIFF_TOTAL: i32 = 7;
/// `OpenTaiko.MAX_PLAYERS` (src/Common/OpenTaiko.cs:24).
const MAX_PLAYERS: usize = 5;
/// `ELevelIcon` (src/Songs/CTja.cs): eMinus = 0, eNone = 1, ePlus = 2.
const LEVEL_ICON_MINUS: i32 = 0;
const LEVEL_ICON_NONE: i32 = 1;
const LEVEL_ICON_PLUS: i32 = 2;
/// `DBSongUnlockables.EHiddenIndex`: DISPLAYED = 0, HIDDEN = 3.
const HIDDEN_INDEX_DISPLAYED: i32 = 0;
const HIDDEN_INDEX_HIDDEN: i32 = 3;
/// `CSongListNode` colour defaults (src/Songs/CSongListNode.cs:26-28): fore White, back Black, box White.
const DEFAULT_COLORS: [u32; 3] = [0x00FF_FFFF, 0x0000_0000, 0x00FF_FFFF];
/// `SONGSELECT_RANDOM_PATH` / `SONGSELECT_RETURN_PATH` in publish/Lang/en/lang.json.
const RANDOM_TITLE: &str = "Random Song ({0})";
const RETURN_TITLE: &str = "Return ({0})";
/// Exam slots per dan course (`EXAM1`..`EXAM7`).
const EXAM_SLOTS: i32 = 7;

// ---- song data (what the tja-library scan provides) ----------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `ENodeType.BOX`: a folder.
    Box,
    /// `ENodeType.SCORE`: a chart file.
    Score,
    /// `ENodeType.BACKBOX`: the generated "return" entry.
    BackBox,
    /// `ENodeType.RANDOM`: the generated random entry.
    Random,
}

/// One course of a chart file (`LuaSongChart` data).
#[derive(Clone, Debug)]
struct Chart {
    /// The C# `Difficulty` index: TJA course 5 (Dan) is 6, course 6 (Tower) is 5.
    difficulty: i32,
    /// `ELevelIcon` as C# stores it per chart.
    level_icon: i32,
    course: CourseSummary,
    /// Song-select base, min and max BPM of the file (`SongRecord::bpms`).
    bpms: [i32; 3],
}

/// The chart file behind a `Score` entry.
#[derive(Debug)]
struct SongFile {
    path: PathBuf,
    unique_id: String,
    /// The uniqueID.json id: the key of the song's unlock row.
    unlock_key: Option<String>,
    /// The `.KEY` headers before the first COURSE (`SongNode.GetCustomCommand`).
    custom_commands: BTreeMap<String, String>,
    wave: Option<PathBuf>,
    preimage: Option<PathBuf>,
    /// `#DEMOSTART` in milliseconds (`ChartInfo.nDemoBGMOffset`).
    demo_start_ms: Option<f64>,
    explicit: bool,
    movie: bool,
    charts: Vec<Chart>,
}

/// One `CSongListNode`: a folder, a chart file, or a generated back / random entry.
#[derive(Debug)]
struct Entry {
    kind: Kind,
    title: String,
    subtitle: String,
    genre: String,
    maker: String,
    /// Fore, back and box colours as `0x00RRGGBB`.
    colors: [u32; 3],
    /// A folder's `#BOXEXPLANATION1..3` lines: language ("default" or a lower-case code) to the three lines.
    box_text: BTreeMap<String, [Option<String>; 3]>,
    children: Vec<Rc<Entry>>,
    song: Option<SongFile>,
}

impl Entry {
    fn generated(kind: Kind) -> Entry {
        Entry {
            kind,
            title: String::new(),
            subtitle: String::new(),
            genre: String::new(),
            maker: String::new(),
            colors: DEFAULT_COLORS,
            box_text: BTreeMap::new(),
            children: Vec::new(),
            song: None,
        }
    }

    /// `CSongListNode.tGetUniqueId()`: "" for anything but a chart file.
    fn unique_id(&self) -> &str {
        self.song
            .as_ref()
            .map_or("", |song| song.unique_id.as_str())
    }
}

fn chart_from_course(
    course: &CourseSummary,
    icons: &[Option<u8>; 5],
    bpms: [i32; 3],
) -> Option<Chart> {
    let (difficulty, icon_index) = match course.index {
        0..=4 => (course.index, Some(course.index as usize)),
        5 => (DIFF_DAN, None),
        6 => (DIFF_TOWER, None),
        _ => return None,
    };
    let level_icon = icon_index
        .and_then(|index| icons[index])
        .map_or(LEVEL_ICON_NONE, i32::from);
    Some(Chart {
        difficulty,
        level_icon,
        course: course.clone(),
        bpms,
    })
}

/// `CBoxDef`'s `#BOXEXPLANATION1..3` of a folder's box.def: `#BOXEXPLANATIONn` is the default text and
/// `#BOXEXPLANATION<LANG>n` the text of one language (`CBoxDef.cs:123-129`).
fn box_explanations(folder: &Path) -> BTreeMap<String, [Option<String>; 3]> {
    let mut texts: BTreeMap<String, [Option<String>; 3]> = BTreeMap::new();
    let Ok(bytes) = fs::read(folder.join("box.def")) else {
        return texts;
    };
    for line in tja_core::decode(&bytes).lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_uppercase();
        let Some(rest) = key.strip_prefix("#BOXEXPLANATION") else {
            continue;
        };
        let Some(index) = rest
            .chars()
            .last()
            .and_then(|c| c.to_digit(10))
            .filter(|n| (1..=3).contains(n))
        else {
            continue;
        };
        let lang = &rest[..rest.len() - 1];
        let lang = if lang.is_empty() {
            "default".to_owned()
        } else {
            lang.to_ascii_lowercase()
        };
        texts.entry(lang).or_insert([None, None, None])[index as usize - 1] =
            Some(value.trim().to_owned());
    }
    texts
}

/// `LuaSongNode.BoxText`: the lines in the language (else the default), empty lines left out.
fn box_text(texts: &BTreeMap<String, [Option<String>; 3]>, lang: &str) -> String {
    (0..3)
        .filter_map(|index| {
            let pick = |language: &str| texts.get(language).and_then(|lines| lines[index].clone());
            pick(lang).or_else(|| pick("default"))
        })
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `CTja.tInput` (src/Songs/CTja.cs:1101) reads the `uniqueID.json` of the chart's folder, so all the
/// charts of one folder have the same id. `LuaSongList.GatherTree` (LuaSongList.cs:115-137) then keeps
/// one of them. `CSongListNode.tGetUniqueId()` (CSongListNode.cs:115-117) is that file's `id`
/// (`CSongUniqueID.data.id`), which is what skins list in `featured_boxes.json`. Pocket does not write a
/// `uniqueID.json` into the player's folders, so a folder without one falls back to its path.
fn folder_unique_id(chart: &Path) -> String {
    let folder = chart.parent().unwrap_or(Path::new(""));
    read_unique_id(folder).unwrap_or_else(|| folder.to_string_lossy().into_owned())
}

fn score_entry(record: &SongRecord) -> Entry {
    let charts = record
        .courses
        .iter()
        .filter_map(|course| chart_from_course(course, &record.metadata.level_icons, record.bpms))
        .collect();
    Entry {
        kind: Kind::Score,
        title: record.title.clone(),
        subtitle: record.subtitle.clone(),
        genre: record.genre.clone(),
        maker: record.maker.clone(),
        colors: DEFAULT_COLORS,
        box_text: BTreeMap::new(),
        children: Vec::new(),
        song: Some(SongFile {
            path: record.path.clone(),
            unique_id: folder_unique_id(&record.path),
            unlock_key: record.path.parent().and_then(read_unique_id),
            custom_commands: record.metadata.custom_commands.clone(),
            wave: record.wave.clone(),
            preimage: record.preimage.clone(),
            demo_start_ms: record.demo_start_ms,
            explicit: record.metadata.explicit,
            movie: record.metadata.movie,
            charts,
        }),
    }
}

/// The song tree of the last scan (`LuaSongList` reads `OpenTaiko.SongManager.listSongRoot`).
/// The host calls [`SongLibrary::set_index`] after each scan; until then the list is empty.
#[derive(Default)]
pub struct SongLibrary {
    top: RefCell<Rc<Vec<Rc<Entry>>>>,
    charts: RefCell<Rc<Vec<ChartFact>>>,
    song_folders: RefCell<Rc<Vec<(String, PathBuf)>>>,
}

impl SongLibrary {
    /// Replaces the tree with `report` (`SongIndex::scan`). `root` is the scanned song folder:
    /// folders below it become `Box` entries, and each chart file becomes a `Score` entry in its folder.
    pub fn set_index(&self, root: &Path, report: &ScanReport) {
        *self.top.borrow_mut() = Rc::new(build_library(root, &report.records, &report.boxes));
        *self.charts.borrow_mut() = Rc::new(chart_facts(&report.records));
        *self.song_folders.borrow_mut() = Rc::new(song_folders(&report.records));
    }

    /// Empties the tree (no songs until the next scan).
    pub fn clear(&self) {
        *self.top.borrow_mut() = Rc::new(Vec::new());
        *self.charts.borrow_mut() = Rc::new(Vec::new());
        *self.song_folders.borrow_mut() = Rc::new(Vec::new());
    }

    /// Each song folder that has a unique id (uniqueID.json), once, with its folder: the keys of the unlock
    /// database and the folders of the Unlock.json entries.
    pub fn song_folders(&self) -> Rc<Vec<(String, PathBuf)>> {
        self.song_folders.borrow().clone()
    }

    /// Every course of the library's charts, for the unlock conditions' best-play records.
    pub fn chart_facts(&self) -> Rc<Vec<ChartFact>> {
        self.charts.borrow().clone()
    }

    fn snapshot(&self) -> Rc<Vec<Rc<Entry>>> {
        self.top.borrow().clone()
    }

    /// Host support: mount the chart file at `path` with `difficulty`, as the song select's
    /// `SongNode:Mount` does (`SONGMOUNT:ChosenSongNode` then answers it). Used when a screen is opened
    /// without the song select (tests, a direct chart launch). False when the library has no such chart.
    pub fn mount_chart(&self, world: &World, path: &Path, difficulty: i32) -> bool {
        fn find(entries: &[Rc<Entry>], path: &Path) -> Option<Rc<Entry>> {
            for entry in entries {
                if entry.song.as_ref().is_some_and(|song| song.path == path) {
                    return Some(entry.clone());
                }
                if let Some(found) = find(&entry.children, path) {
                    return Some(found);
                }
            }
            None
        }
        let Some(entry) = find(&self.snapshot(), path) else {
            return false;
        };
        let Some(index) = entry.song.as_ref().and_then(|song| {
            song.charts
                .iter()
                .position(|chart| chart.difficulty == difficulty)
        }) else {
            return false;
        };
        let state = world.state::<SongMountState>();
        state.select(0, &entry, index);
        state.choose(&entry);
        true
    }
}

/// Folder entry pending its children (index 0 is the top level of the song folder).
struct Pending {
    entry: Option<Entry>,
    child_ids: Vec<usize>,
}

/// The folder of a chart file below the scanned root (`""` for the root itself or a path outside it).
fn relative_dir(root: &Path, file: &Path) -> PathBuf {
    let dir = file.parent().unwrap_or(Path::new(""));
    dir.strip_prefix(root)
        .unwrap_or(Path::new(""))
        .to_path_buf()
}

/// The folder below the scanned root that a `BoxRecord` describes. Its `path` is the folder itself
/// (`parse_box_def` stores the box.def's parent), not the box.def file.
fn relative_folder(root: &Path, folder: &Path) -> PathBuf {
    folder
        .strip_prefix(root)
        .unwrap_or(Path::new(""))
        .to_path_buf()
}

/// The box a chart in `rel` belongs to: its nearest folder with a box.def, or the root (`""`).
/// A folder without box.def is not a box (`CSongManager.tSongSearchListCreate`, the "c. normal folder"
/// branch: its charts are added to the parent's list), so its charts sit in the parent box.
fn nearest_box(rel: &Path, boxes: &HashMap<PathBuf, &BoxRecord>) -> PathBuf {
    let mut dir = rel;
    while !dir.as_os_str().is_empty() && !boxes.contains_key(dir) {
        dir = dir.parent().unwrap_or(Path::new(""));
    }
    dir.to_path_buf()
}

/// The entry id of the box at `rel` (a folder with box.def), creating it and its parent boxes first.
fn ensure_dir(
    rel: &Path,
    pending: &mut Vec<Pending>,
    dirs: &mut HashMap<PathBuf, usize>,
    boxes: &HashMap<PathBuf, &BoxRecord>,
) -> usize {
    if rel.as_os_str().is_empty() {
        return 0;
    }
    if let Some(&id) = dirs.get(rel) {
        return id;
    }
    let parent_rel = nearest_box(rel.parent().unwrap_or(Path::new("")), boxes);
    let parent = ensure_dir(&parent_rel, pending, dirs, boxes);
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Only folders with box.def reach here (`nearest_box`); the title falls back to the folder name.
    let record = boxes
        .get(rel)
        .expect("ensure_dir is only called for a folder with box.def");
    let entry = Entry {
        kind: Kind::Box,
        title: if record.title.is_empty() {
            name
        } else {
            record.title.clone()
        },
        subtitle: String::new(),
        genre: record.genre.clone(),
        maker: String::new(),
        colors: [
            record.font_color.unwrap_or(DEFAULT_COLORS[0]),
            record.background_color,
            record.bar_color,
        ],
        box_text: box_explanations(&record.path),
        children: Vec::new(),
        song: None,
    };
    let id = pending.len();
    pending.push(Pending {
        entry: Some(entry),
        child_ids: Vec::new(),
    });
    pending[parent].child_ids.push(id);
    dirs.insert(rel.to_path_buf(), id);
    id
}

fn finish(pending: &mut [Pending], id: usize) -> Rc<Entry> {
    let child_ids = std::mem::take(&mut pending[id].child_ids);
    let children = child_ids
        .into_iter()
        .map(|child| finish(pending, child))
        .collect();
    let mut entry = pending[id]
        .entry
        .take()
        .expect("each entry is finished once");
    entry.children = children;
    Rc::new(entry)
}

/// `CTja.tInput` reads the folder's uniqueID.json (CSongUniqueID); its `id` is the song's key in the unlock
/// database. The publish folders carry the name in either case.
fn read_unique_id(folder: &Path) -> Option<String> {
    ["uniqueID.json", "uniqueId.json"]
        .into_iter()
        .find_map(|name| {
            let text = fs::read_to_string(folder.join(name)).ok()?;
            let value: serde_json::Value =
                serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
            value
                .get("id")
                .and_then(serde_json::Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        })
}

/// The song folders with a unique id, once each (the first chart's folder).
fn song_folders(records: &[SongRecord]) -> Vec<(String, PathBuf)> {
    let mut seen = HashSet::new();
    let mut folders = Vec::new();
    for record in records {
        let Some(folder) = record.path.parent() else {
            continue;
        };
        let Some(key) = read_unique_id(folder) else {
            continue;
        };
        if seen.insert(key.clone()) {
            folders.push((key, folder.to_path_buf()));
        }
    }
    folders
}

/// Each course of each chart file as a [`ChartFact`] (the store keys a play by the chart path).
fn chart_facts(records: &[SongRecord]) -> Vec<ChartFact> {
    let mut facts = Vec::new();
    for record in records {
        let key = tja_library::score_store::chart_key(&record.path.to_string_lossy());
        let unique_id = folder_unique_id(&record.path);
        for course in &record.courses {
            let Ok(index) = usize::try_from(course.index) else {
                continue;
            };
            if index > 4 {
                continue;
            }
            facts.push(ChartFact {
                key: key.clone(),
                course: index,
                unique_id: unique_id.clone(),
                title: record.title.clone(),
                genre: record.genre.clone(),
                charter: record.maker.clone(),
                level: course.level,
            });
        }
    }
    facts
}

fn build_library(root: &Path, records: &[SongRecord], box_records: &[BoxRecord]) -> Vec<Rc<Entry>> {
    let boxes: HashMap<PathBuf, &BoxRecord> = box_records
        .iter()
        .map(|record| (relative_folder(root, &record.path), record))
        .collect();
    let mut pending = vec![Pending {
        entry: None,
        child_ids: Vec::new(),
    }];
    let mut dirs = HashMap::new();
    for record in records {
        let parent = ensure_dir(
            &nearest_box(&relative_dir(root, &record.path), &boxes),
            &mut pending,
            &mut dirs,
            &boxes,
        );
        let id = pending.len();
        pending.push(Pending {
            entry: Some(score_entry(record)),
            child_ids: Vec::new(),
        });
        pending[parent].child_ids.push(id);
    }
    let top = std::mem::take(&mut pending[0].child_ids);
    top.into_iter().map(|id| finish(&mut pending, id)).collect()
}

// ---- SONGMOUNT state ------------------------------------------------------------------------------

/// What the player confirmed in the song select (`OpenTaiko.SongMount`). Written by `SongNode:Mount`
/// and `SongChart:Select`; read by the song loading transition through the host accessors below.
#[derive(Default)]
pub struct SongMountState {
    /// `rChoosenSong`.
    chosen: RefCell<Option<Rc<Entry>>>,
    /// `rChosenScore`: the chart file and course index of the last `Select`.
    chosen_chart: RefCell<Option<(Rc<Entry>, usize)>>,
    /// `strChosenSongGenre`.
    genre: RefCell<String>,
    /// `nChoosenSongDifficulty[player]`.
    difficulty: [Cell<i32>; MAX_PLAYERS],
    /// `CActImplBackground.NextUpDir` / `NextDownDir`.
    next_up: RefCell<Option<PathBuf>>,
    next_down: RefCell<Option<PathBuf>>,
    /// The dan `DANBUILDER:Mount` built (`OpenTaiko.DanBuilderPrebuiltTja`); a play of it starts from this song, not a file.
    dan_builder: RefCell<Option<Rc<TjaSong>>>,
}

/// What `DANBUILDER` reads from a song node for one part (`AddSong`, LuaDanBuildFunc.cs:198-215, 561-575): the chart
/// file and its BGM, and the node's plate text.
pub(crate) struct DanChart {
    pub path: PathBuf,
    pub wave: Option<PathBuf>,
    pub title: String,
    pub subtitle: String,
    pub genre: String,
}

impl SongMountState {
    /// The dan that `DANBUILDER:Mount` built, while it is the mounted song.
    pub fn chosen_dan_builder(&self) -> Option<Rc<TjaSong>> {
        self.dan_builder.borrow().clone()
    }

    /// `DANBUILDER:Mount` (cs:117-125): the built dan becomes the chosen song, with the Dan difficulty and genre.
    pub(crate) fn mount_dan_builder(&self, song: TjaSong) {
        *self.dan_builder.borrow_mut() = Some(Rc::new(song));
        *self.chosen.borrow_mut() = None;
        *self.chosen_chart.borrow_mut() = None;
        *self.genre.borrow_mut() = tja_core::dan_builder::DAN_GENRE.to_string();
        self.difficulty[0].set(DAN_DIFFICULTY);
    }

    /// `SongMount.rChoosenSong.tGetUniqueId()`, or "" when nothing is chosen.
    pub fn chosen_unique_id(&self) -> String {
        self.chosen
            .borrow()
            .as_ref()
            .map(|entry| entry.unique_id().to_string())
            .unwrap_or_default()
    }

    /// The chart file of the entry the list chose (`SongNode:Mount` / `rChoosenSong`), the path a
    /// dan play starts from. `None` when nothing was mounted.
    pub fn chosen_entry_path(&self) -> Option<PathBuf> {
        self.chosen
            .borrow()
            .as_ref()
            .and_then(|entry| entry.song.as_ref().map(|s| s.path.clone()))
    }

    /// The WAVE audio of the chosen entry (`AudioPath`), when its chart names one.
    pub fn chosen_entry_audio(&self) -> Option<PathBuf> {
        self.chosen
            .borrow()
            .as_ref()
            .and_then(|entry| entry.song.as_ref().and_then(|s| s.wave.clone()))
    }

    /// The chart file of the last chart selected, when there is one.
    pub fn chosen_song_path(&self) -> Option<PathBuf> {
        self.chosen_chart
            .borrow()
            .as_ref()
            .and_then(|(entry, _)| entry.song.as_ref().map(|s| s.path.clone()))
    }

    /// `nChoosenSongDifficulty[player]`; 0 outside 0..5.
    pub fn chosen_difficulty(&self, player: usize) -> i32 {
        self.difficulty.get(player).map_or(0, Cell::get)
    }

    /// The gameplay backgrounds forced by `SONGMOUNT:SetBackgrounds` (upper, lower).
    pub fn background_dirs(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        (
            self.next_up.borrow().clone(),
            self.next_down.borrow().clone(),
        )
    }

    /// `SongChart.Select(player)` for a chart the caller has validated.
    fn select(&self, player: usize, entry: &Rc<Entry>, index: usize) {
        // a chart mounted from the list replaces a dan that DANBUILDER built
        *self.dan_builder.borrow_mut() = None;
        let Some(chart) = entry.song.as_ref().and_then(|song| song.charts.get(index)) else {
            return;
        };
        if player == 0 {
            self.choose(entry);
        }
        *self.chosen_chart.borrow_mut() = Some((entry.clone(), index));
        if let Some(cell) = self.difficulty.get(player) {
            cell.set(chart.difficulty);
        }
    }

    /// The `rChoosenSong` / genre assignment of `SongChart.Select(0)` and `SongNode.Mount`.
    fn choose(&self, entry: &Rc<Entry>) {
        *self.dan_builder.borrow_mut() = None;
        *self.chosen.borrow_mut() = Some(entry.clone());
        *self.genre.borrow_mut() = entry.genre.clone();
    }
}

// ---- list options (LuaSongListSettings) -------------------------------------------------------------

#[derive(Clone)]
struct ListOptions {
    append_main_random_box: bool,
    append_sub_random_boxes: bool,
    sub_back_box_frequency: i32,
    excluded_genre_folders: Vec<String>,
    root_genre_folder: Option<String>,
    root_genre_folder_node: Option<Rc<SongNode>>,
    tree_song_predicate: Option<Function>,
    tree_folder_predicate: Option<Function>,
    mandatory_difficulty_list: Option<Vec<i32>>,
    mandatory_difficulty_match_all: bool,
    hide_empty_folders: bool,
    flatten_opened_folders: bool,
    modulo_pagination: bool,
    modulo_movement: bool,
    exclude_hidden_songs: bool,
    exclude_locked_songs: bool,
    ignore_unlockables: bool,
}

impl Default for ListOptions {
    fn default() -> Self {
        ListOptions {
            append_main_random_box: true,
            append_sub_random_boxes: true,
            sub_back_box_frequency: 7,
            excluded_genre_folders: Vec::new(),
            root_genre_folder: None,
            root_genre_folder_node: None,
            tree_song_predicate: None,
            tree_folder_predicate: None,
            mandatory_difficulty_list: None,
            mandatory_difficulty_match_all: true,
            hide_empty_folders: true,
            flatten_opened_folders: true,
            modulo_pagination: true,
            modulo_movement: true,
            exclude_hidden_songs: true,
            exclude_locked_songs: false,
            ignore_unlockables: false,
        }
    }
}

/// `LuaSongListSettings.IsNodeExcludedAtGeneration`.
fn excluded_at_generation(entry: &Entry, opts: &ListOptions) -> bool {
    match entry.kind {
        Kind::BackBox | Kind::Random => true,
        Kind::Box => opts.excluded_genre_folders.contains(&entry.genre),
        Kind::Score => match &opts.mandatory_difficulty_list {
            Some(list) if !list.is_empty() => {
                let has = |difficulty: i32| {
                    entry
                        .song
                        .as_ref()
                        .is_some_and(|song| song.charts.iter().any(|c| c.difficulty == difficulty))
                };
                let valid = |difficulty: &&i32| (0..DIFF_TOTAL).contains(*difficulty);
                if opts.mandatory_difficulty_match_all {
                    list.iter()
                        .filter(valid)
                        .any(|&difficulty| !has(difficulty))
                } else {
                    !list.iter().filter(valid).any(|&difficulty| has(difficulty))
                }
            }
            _ => false,
        },
    }
}

/// `LuaSongListSettings.IsNodeExcludedAtExecution`.
fn excluded_at_execution(node: &SongNode, opts: &ListOptions) -> bool {
    if node.is_folder() && opts.hide_empty_folders && node.recursive_visible_song_count() == 0 {
        return true;
    }
    if node.is_song() {
        if opts.exclude_hidden_songs && node.hidden_index() == HIDDEN_INDEX_HIDDEN {
            return true;
        }
        if opts.exclude_locked_songs && !opts.ignore_unlockables && node.is_locked() {
            return true;
        }
    }
    false
}

// ---- song nodes (LuaSongNode) -----------------------------------------------------------------------

/// A wrapper around an entry in one place of one list: the parent, the children and the open state
/// belong to the wrapper, as they do in C#. The root of a list has no entry.
pub struct SongNode {
    entry: Option<Rc<Entry>>,
    parent: Option<Weak<SongNode>>,
    children: RefCell<Vec<Rc<SongNode>>>,
    opened: Cell<bool>,
    /// `IsVirtual`: a folder made by `OpenVirtualFolder` or `InsertVirtualFolder` (LuaSongList.cs:404-426).
    virtual_box: Cell<bool>,
    ctx: Ctx,
}

impl SongNode {
    /// A node without a parent and without children (`new LuaSongNode(node, null, false)`).
    fn detached(ctx: &Ctx, entry: Option<Rc<Entry>>) -> Rc<SongNode> {
        Rc::new(SongNode {
            entry,
            parent: None,
            children: RefCell::new(Vec::new()),
            opened: Cell::new(false),
            virtual_box: Cell::new(false),
            ctx: ctx.clone(),
        })
    }

    fn kind(&self) -> Option<Kind> {
        self.entry.as_ref().map(|entry| entry.kind)
    }

    fn is_folder(&self) -> bool {
        self.kind() == Some(Kind::Box)
    }

    fn is_song(&self) -> bool {
        self.kind() == Some(Kind::Score)
    }

    fn is_random(&self) -> bool {
        self.kind() == Some(Kind::Random)
    }

    fn is_return(&self) -> bool {
        self.kind() == Some(Kind::BackBox)
    }

    /// C# `IsRoot`: a node that was given no parent.
    fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    fn parent(&self) -> Option<Rc<SongNode>> {
        self.parent.as_ref().and_then(Weak::upgrade)
    }

    fn children(&self) -> Vec<Rc<SongNode>> {
        self.children.borrow().clone()
    }

    fn child_at(&self, index: i64) -> Option<Rc<SongNode>> {
        let index = usize::try_from(index).ok()?;
        self.children.borrow().get(index).cloned()
    }

    fn opened(&self) -> bool {
        self.is_folder() && self.opened.get()
    }

    /// C# `Siblings`: the parent's children, or the node itself without a parent.
    fn siblings(this: &Rc<SongNode>) -> Vec<Rc<SongNode>> {
        match this.parent() {
            Some(parent) => parent.children(),
            None => vec![this.clone()],
        }
    }

    /// The `Siblings` list as a live [`NodeList`]: the parent's own list, or a fresh list of the node.
    fn sibling_list(this: &Rc<SongNode>) -> NodeListSource {
        match this.parent() {
            Some(parent) => NodeListSource::Owned(parent),
            None => NodeListSource::Detached(RefCell::new(vec![this.clone()])),
        }
    }

    fn child_count(&self) -> usize {
        if !self.is_folder() && !self.is_root() {
            return 0;
        }
        self.children.borrow().len()
    }

    fn song_count(&self) -> usize {
        if !self.is_folder() && !self.is_root() {
            return 0;
        }
        self.children
            .borrow()
            .iter()
            .filter(|child| child.is_song())
            .count()
    }

    fn recursive_song_count(&self) -> usize {
        if !self.is_folder() && !self.is_root() {
            return 0;
        }
        let children = self.children.borrow();
        children.iter().filter(|child| child.is_song()).count()
            + children
                .iter()
                .map(|child| child.recursive_song_count())
                .sum::<usize>()
    }

    fn visible_song_count(&self) -> usize {
        if !self.is_folder() && !self.is_root() {
            return 0;
        }
        self.children
            .borrow()
            .iter()
            .filter(|child| child.is_song() && child.hidden_index() != HIDDEN_INDEX_HIDDEN)
            .count()
    }

    fn recursive_visible_song_count(&self) -> usize {
        if !self.is_folder() && !self.is_root() {
            return 0;
        }
        let children = self.children.borrow();
        self.visible_song_count()
            + children
                .iter()
                .map(|child| child.recursive_visible_song_count())
                .sum::<usize>()
    }

    fn is_leaf(&self) -> bool {
        (self.child_count() == 0 || !self.opened()) && !self.is_root()
    }

    /// A Lua table of `.KEY` headers (`GetCustomCommands`: the dictionary, empty when there is none).
    fn command_table(lua: &Lua, commands: Option<&BTreeMap<String, String>>) -> Result<Value> {
        let table = lua.create_table()?;
        for (key, value) in commands.into_iter().flatten() {
            table.set(key.as_str(), value.as_str())?;
        }
        Ok(Value::Table(table))
    }

    /// The song's unlock row (DBSongUnlockables.data by its unique id); none for a folder or an unlisted song.
    fn unlock_row(&self) -> Option<Arc<SongUnlockRow>> {
        let key = self.song()?.unlock_key.as_deref()?;
        let world = self.ctx.world();
        world.state::<SongUnlocks>().get(world, key)
    }

    /// `tIsSongLocked` (DBSongUnlockables.cs:141-145): listed, and not unlocked. The unlock sweep that adds
    /// a song to the save's unlocked songs is run here as its check: the condition fulfilled for player 0.
    fn is_locked(&self) -> bool {
        let world = self.ctx.world();
        // `tIsSongLocked` (DBSongUnlockables.cs:142): the IgnoreSongUnlockables config disables song locks
        if world.state::<ConfigStore>().ignore_song_unlockables() {
            return false;
        }
        let (Some(row), Some(key)) = (
            self.unlock_row(),
            self.song().and_then(|song| song.unlock_key.clone()),
        ) else {
            return false;
        };
        let saved = crate::api::savefile::with_pair(world, 0, 0, |primary, _| {
            primary.unlocked_songs.contains(&key)
        });
        if saved {
            return false;
        }
        // the unlock sweep (CStageResult.cs:762): a fulfilled song is unlocked and saved from now on
        if crate::api::unlock::fulfilled_internal(world, 0, &row.raw) {
            crate::api::savefile::record_unlocked_song(world, &key);
            return false;
        }
        true
    }

    /// `tGetSongHiddenIndex`: the row's index while the song is locked, displayed otherwise.
    fn hidden_index(&self) -> i32 {
        match self.unlock_row() {
            Some(row) if self.is_locked() => row.hidden_index.clamp(0, 3) as i32,
            _ => HIDDEN_INDEX_DISPLAYED,
        }
    }

    fn unique_id(&self) -> Option<&str> {
        self.entry.as_ref().map(|entry| entry.unique_id())
    }

    fn title(&self) -> Option<String> {
        match self.kind() {
            None => None,
            Some(Kind::Random) => Some(RANDOM_TITLE.replace("{0}", &self.parent_title())),
            Some(Kind::BackBox) => Some(RETURN_TITLE.replace("{0}", &self.parent_title())),
            Some(_) => self.entry.as_ref().map(|entry| entry.title.clone()),
        }
    }

    fn parent_title(&self) -> String {
        self.parent()
            .and_then(|parent| parent.title())
            .unwrap_or_else(|| "/".to_string())
    }

    fn chart_index(&self, difficulty: i64) -> Option<usize> {
        let song = self.entry.as_ref()?.song.as_ref()?;
        song.charts
            .iter()
            .position(|chart| i64::from(chart.difficulty) == difficulty)
    }

    fn song(&self) -> Option<&SongFile> {
        self.entry.as_ref()?.song.as_ref()
    }

    /// The chart file of `difficulty` and the plate text of this node, for one dan part (`AddSong`).
    /// None when the node is no song or has no chart of that difficulty.
    pub(crate) fn dan_chart(&self, difficulty: i64) -> Option<DanChart> {
        let entry = self.entry.as_ref()?;
        let song = entry.song.as_ref()?;
        self.chart_index(difficulty)?;
        Some(DanChart {
            path: song.path.clone(),
            wave: song.wave.clone(),
            title: self.title().unwrap_or_default(),
            subtitle: entry.subtitle.clone(),
            genre: entry.genre.clone(),
        })
    }

    /// `LuaSongNode.Mount(p1..p5)`: selects the song with one difficulty per player.
    fn mount(&self, difficulties: [i64; MAX_PLAYERS]) -> bool {
        let world = self.ctx.world();
        if world.blocked_in_read_only("SongNode.Mount") {
            return false;
        }
        let Some(entry) = self.entry.clone() else {
            return false;
        };
        if entry.kind != Kind::Score {
            return false;
        }
        let players = world
            .state::<ConfigStore>()
            .player_count()
            .clamp(0, MAX_PLAYERS as i32) as usize;
        let state = world.state::<SongMountState>();
        for (player, &difficulty) in difficulties.iter().enumerate().take(players) {
            if !(0..i64::from(DIFF_TOTAL)).contains(&difficulty) {
                return false;
            }
            let Some(index) = self.chart_index(difficulty) else {
                return false;
            };
            state.select(player, &entry, index);
        }
        state.choose(&entry);
        true
    }
}

pub(crate) fn node_value(lua: &Lua, node: Option<Rc<SongNode>>) -> Result<Value> {
    match node {
        Some(node) => Ok(Value::UserData(lua.create_userdata(NodeHandle(node))?)),
        None => Ok(Value::Nil),
    }
}

/// A .NET array of the given values: 0-based with `.Length`/`.Count` (see `json::LuaArray`).
fn array<T: IntoLua>(lua: &Lua, items: Vec<T>) -> Result<Value> {
    let values = items
        .into_iter()
        .map(|item| item.into_lua(lua))
        .collect::<Result<Vec<Value>>>()?;
    crate::api::json::value_array(lua, values)
}

fn node_array(lua: &Lua, nodes: &[Rc<SongNode>]) -> Result<Value> {
    let mut items = Vec::with_capacity(nodes.len());
    for node in nodes {
        items.push(node_value(lua, Some(node.clone()))?);
    }
    crate::api::json::value_array(lua, items)
}

/// Where a [`NodeList`] keeps its entries: the children of a node, or a list of its own (C# builds
/// `Siblings` fresh for a node without a parent).
enum NodeListSource {
    Owned(Rc<SongNode>),
    Detached(RefCell<Vec<Rc<SongNode>>>),
}

/// C# `List<LuaSongNode>` as `Children` and `Siblings` hand it out. It is a live view: a skin's sort
/// rebuilds the folder with `Clear` / `Add` / `Insert` (sort.lua), and the song list shows that order.
pub struct NodeList(NodeListSource);

unsafe impl Sync for NodeList {}
crate::single_thread!(NodeList);

impl NodeList {
    fn with<T>(&self, f: impl FnOnce(&mut Vec<Rc<SongNode>>) -> T) -> T {
        match &self.0 {
            NodeListSource::Owned(node) => f(&mut node.children.borrow_mut()),
            NodeListSource::Detached(items) => f(&mut items.borrow_mut()),
        }
    }
}

/// The song node an argument names; anything else is a Lua error, as C# rejects a wrong element type.
pub(crate) fn node_arg(value: &Value) -> Result<Rc<SongNode>> {
    if let Value::UserData(ud) = value {
        if let Ok(node) = ud.borrow::<NodeHandle>() {
            return Ok(node.0.clone());
        }
    }
    Err(mlua::Error::runtime("the argument is not a LuaSongNode"))
}

fn node_list(lua: &Lua, source: NodeListSource) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(NodeList(source))?))
}

impl UserData for NodeList {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.with(|items| items.len() as i64)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(mlua::MetaMethod::Index, |lua, this, key: Value| {
            let index = match key {
                Value::Integer(i) => i,
                Value::Number(n) if n.fract() == 0.0 => n as i64,
                _ => return Ok(Value::Nil),
            };
            let node = this.with(|items| usize::try_from(index).ok().and_then(|i| items.get(i).cloned()));
            match node {
                Some(node) => node_value(lua, Some(node)),
                None => Err(mlua::Error::runtime(format!(
                    "Index was out of range. Must be non-negative and less than the size of the collection. ({index})"
                ))),
            }
        });
        methods.add_method("Clear", |_, this, ()| {
            this.with(|items| items.clear());
            Ok(())
        });
        methods.add_method("Add", |_, this, node: Value| {
            let node = node_arg(&node)?;
            this.with(|items| items.push(node));
            Ok(())
        });
        methods.add_method("Insert", |_, this, (index, node): (i64, Value)| {
            let node = node_arg(&node)?;
            let len = this.with(|items| items.len());
            let at = usize::try_from(index)
                .ok()
                .filter(|at| *at <= len)
                .ok_or_else(|| {
                    mlua::Error::runtime(format!(
                        "Index must be within the bounds of the List. ({index})"
                    ))
                })?;
            this.with(|items| items.insert(at, node));
            Ok(())
        });
        methods.add_method("RemoveAt", |_, this, index: i64| {
            let len = this.with(|items| items.len());
            let at = usize::try_from(index)
                .ok()
                .filter(|at| *at < len)
                .ok_or_else(|| {
                    mlua::Error::runtime(format!("Index was out of range. ({index})"))
                })?;
            this.with(|items| items.remove(at));
            Ok(())
        });
        methods.add_method("Remove", |_, this, node: Value| {
            let node = node_arg(&node)?;
            Ok(this.with(
                |items| match items.iter().position(|item| Rc::ptr_eq(item, &node)) {
                    Some(at) => {
                        items.remove(at);
                        true
                    }
                    None => false,
                },
            ))
        });
        methods.add_method("IndexOf", |_, this, node: Value| {
            let node = node_arg(&node)?;
            Ok(this.with(|items| {
                items
                    .iter()
                    .position(|item| Rc::ptr_eq(item, &node))
                    .map_or(-1, |at| at as i64)
            }))
        });
        methods.add_method("Contains", |_, this, node: Value| {
            let node = node_arg(&node)?;
            Ok(this.with(|items| items.iter().any(|item| Rc::ptr_eq(item, &node))))
        });
    }
}

mod builder;
mod handles;

use builder::ListState;

pub use handles::{
    dan_best_play_value, BestScoreInfo, ChartHandle, DanBestPlayHandle, DanExamHandle,
    DanSongHandle, ListHandle, NodeHandle, SettingsHandle, SongMountHandle,
};

/// Registers `SONGMOUNT`, `GenerateSongListSettings` and `RequestSongList` (CLuaScript.cs:455, 484-485).
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let globals = lua.globals();
    globals.set("SONGMOUNT", SongMountHandle { ctx: ctx.clone() })?;

    let generate = lua.create_function(|lua, ()| {
        let settings = SettingsHandle(Rc::new(RefCell::new(ListOptions::default())));
        Ok(Value::UserData(lua.create_userdata(settings)?))
    })?;
    globals.set("GenerateSongListSettings", generate)?;

    let c = ctx.clone();
    let request = lua.create_function(move |lua, settings: Option<AnyUserData>| {
        let opts = match settings {
            Some(settings) => settings.borrow::<SettingsHandle>()?.0.clone(),
            None => {
                c.pop_error("RequestSongList: no song list settings were given; the default settings are used");
                Rc::new(RefCell::new(ListOptions::default()))
            }
        };
        let list = ListHandle { ctx: c.clone(), opts, state: Rc::new(RefCell::new(ListState::empty(&c))) };
        list.reload(lua);
        Ok(Value::UserData(lua.create_userdata(list)?))
    })?;
    globals.set("RequestSongList", request)?;
    // `IsSongsEnumerating` / `IsSongsEnumDone` (CLuaScript.cs:486-488): the scan is synchronous here, so it is
    // never still running and is always done by the time a script runs.
    globals.set(
        "IsSongsEnumerating",
        lua.create_function(|_, ()| Ok(false))?,
    )?;
    globals.set("IsSongsEnumDone", lua.create_function(|_, ()| Ok(true))?)?;
    Ok(())
}
