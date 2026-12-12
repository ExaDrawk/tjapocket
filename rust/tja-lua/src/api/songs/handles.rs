use super::builder::*;
use super::*;

// ---- Lua handles ---------------------------------------------------------------------------------

/// A song list node (`SongNode` userdata).
#[derive(Clone)]
pub struct NodeHandle(pub(super) Rc<SongNode>);

/// `LuaBestScoreInfo`: one chart's best figures in one player's save, read from the song-select table
/// (`SaveFile.songSelectTableEntries`). Ranks and clear statuses are C#'s "+1" numbers, 0 for none.
#[derive(Clone, Copy, Debug, Default)]
pub struct BestScoreInfo {
    pub(super) score_rank: i64,
    pub(super) clear_status: i64,
    pub(super) high_score: i64,
    pub(super) has_been_played: bool,
    pub(super) play_count: i64,
}

impl BestScoreInfo {
    /// `new LuaBestScoreInfo(songChart, save)`: empty for a save index outside 0..MAX_PLAYERS.
    fn for_chart(world: &World, unique_id: &str, difficulty: usize, save: i64) -> BestScoreInfo {
        let Some(slot) = usize::try_from(save)
            .ok()
            .filter(|slot| *slot < MAX_PLAYERS)
        else {
            return BestScoreInfo::default();
        };
        crate::api::savefile::with_pair(world, slot, slot, |data, _| {
            let best = &data.best_plays;
            let entry = best.song_select.get(unique_id).cloned().unwrap_or_default();
            BestScoreInfo {
                score_rank: entry.score_ranks.get(difficulty).copied().unwrap_or(0),
                clear_status: entry.clear_statuses.get(difficulty).copied().unwrap_or(0),
                high_score: entry.high_score.get(difficulty).copied().unwrap_or(0),
                has_been_played: entry.played.get(difficulty).copied().unwrap_or(false),
                play_count: best
                    .charts
                    .get(&(unique_id.to_owned(), difficulty))
                    .map_or(0, |chart| chart.play_count),
            }
        })
    }
}

impl UserData for BestScoreInfo {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("ScoreRank", |_, this| Ok(this.score_rank));
        fields.add_field_method_get("ClearStatus", |_, this| Ok(this.clear_status));
        fields.add_field_method_get("HighScore", |_, this| Ok(this.high_score));
        fields.add_field_method_get("HasBeenPlayed", |_, this| Ok(this.has_been_played));
        fields.add_field_method_get("PlayCount", |_, this| Ok(this.play_count));
        // The Pocket keeps no tower records, so no tower floor is reached.
        fields.add_field_method_get("TowerReachedFloor", |_, _| Ok(0i64));
    }
}

/// A chart of a node (`SongChart` userdata): course `index` of `parent`'s chart file.
#[derive(Clone)]
pub struct ChartHandle {
    pub(super) parent: Rc<SongNode>,
    pub(super) index: usize,
}

impl ChartHandle {
    fn chart(&self) -> Option<&Chart> {
        self.parent.song()?.charts.get(self.index)
    }

    fn course(&self) -> Option<&CourseSummary> {
        self.chart().map(|chart| &chart.course)
    }

    /// `SongChart.Select(player)`: player 0 also chooses the song.
    fn select(&self, player: i64) -> bool {
        let world = self.parent.ctx.world();
        if world.blocked_in_read_only("SongChart.Select") {
            return false;
        }
        let (Some(entry), Ok(player)) = (self.parent.entry.clone(), usize::try_from(player)) else {
            return false;
        };
        if player >= MAX_PLAYERS || self.chart().is_none() {
            return false;
        }
        world
            .state::<SongMountState>()
            .select(player, &entry, self.index);
        true
    }
}

/// A dan song segment (`SongDanSong` userdata).
#[derive(Clone)]
pub struct DanSongHandle(pub(super) DanSong);

/// A dan exam slot (`SongDanExam` userdata); `None` when the slot is not set.
#[derive(Clone)]
pub struct DanExamHandle(pub(super) Option<DanExam>);

pub use crate::api::unlock::UnlockConditionHandle;

/// `LuaSongListSettings`: shared with every list requested from it, as in C#.
#[derive(Clone)]
pub struct SettingsHandle(pub(super) Rc<RefCell<ListOptions>>);

/// A list handle (`LuaSongList`): its settings and cursor.
#[derive(Clone)]
pub struct ListHandle {
    pub(super) ctx: Ctx,
    pub(super) opts: Rc<RefCell<ListOptions>>,
    pub(super) state: Rc<RefCell<ListState>>,
}

impl ListHandle {
    fn snapshot(&self) -> ListOptions {
        self.opts.borrow().clone()
    }

    /// `ReloadSongList`: rebuilds the tree from the current scan and settings, cursor on the first node.
    pub(super) fn reload(&self, lua: &Lua) {
        let opts = self.snapshot();
        let library = self.ctx.world().state::<SongLibrary>().snapshot();
        let builder = Builder {
            lua,
            ctx: &self.ctx,
            opts: &opts,
        };
        let state = builder.build(library.as_slice());
        *self.state.borrow_mut() = state;
    }
}

/// `SONGMOUNT` (`LuaSongMountFunc`): one per script, relative paths resolve against its folder.
#[derive(Clone)]
pub struct SongMountHandle {
    pub(super) ctx: Ctx,
}

/// The best play of one dan course (`LuaDanBestPlay`). The record is the `DanExam1`..`DanExam7`
/// arrays, slot 1 at index 0; `None` when there is no record.
#[derive(Clone)]
pub struct DanBestPlayHandle(pub(super) Option<Vec<Vec<i32>>>);

/// Builds the `GetDanBestPlay` handle for a save file: `exams` holds the record's `DanExam1`..`7`
/// arrays, or is `None` when the save has no record of the dan song.
pub fn dan_best_play_value(lua: &Lua, exams: Option<Vec<Vec<i32>>>) -> Result<Value> {
    Ok(Value::UserData(
        lua.create_userdata(DanBestPlayHandle(exams))?,
    ))
}

crate::single_thread!(
    NodeHandle,
    ChartHandle,
    DanSongHandle,
    DanExamHandle,
    SettingsHandle,
    ListHandle,
    SongMountHandle,
    DanBestPlayHandle
);
unsafe impl Sync for NodeHandle {}
unsafe impl Sync for ChartHandle {}
unsafe impl Sync for DanSongHandle {}
unsafe impl Sync for DanExamHandle {}
unsafe impl Sync for SettingsHandle {}
unsafe impl Sync for ListHandle {}
unsafe impl Sync for SongMountHandle {}
unsafe impl Sync for DanBestPlayHandle {}

fn exam_type_index(kind: DanExamType) -> i64 {
    // C# `Dan_C.Type` (src/Songs/Dan-C.cs:201-225).
    match kind {
        DanExamType::Gauge => 0,
        DanExamType::JudgePerfect => 1,
        DanExamType::JudgeGood => 2,
        DanExamType::JudgeBad => 3,
        DanExamType::Score => 4,
        DanExamType::Roll => 5,
        DanExamType::Hit => 6,
        DanExamType::Combo => 7,
        DanExamType::Accuracy => 8,
        DanExamType::JudgeAlib => 9,
        DanExamType::JudgeMine => 10,
        DanExamType::PercentPerfect => 12,
    }
}

fn level_first_decimal(level: f64) -> i64 {
    if level < 0.0 {
        0
    } else {
        ((level * 10.0).floor() % 10.0) as i64
    }
}

/// The exam of `slot` the course shows as a whole (CTja's `Dan_C[slot]`): the one the first song
/// that defines the slot declares, individual or not (standard_dan_contents_draw.lua:622-626).
fn global_exam(course: &CourseSummary, slot: i32) -> Option<DanExam> {
    course
        .dan_songs
        .iter()
        .flat_map(|song| song.exams.iter())
        .find(|exam| exam.slot == slot)
        .cloned()
}

/// `LuaSongChart.GetSongExam`: `song_index` is 0-based, `slot` 1-based. The first song keeps every
/// exam of its own (the course's global exams are copied there); the others hold only individual
/// exams, which is what the skin uses to tell an individual slot from a global one.
fn song_exam(course: &CourseSummary, song_index: i64, slot: i64) -> Option<DanExam> {
    let song = course.dan_songs.get(usize::try_from(song_index).ok()?)?;
    song.exams
        .iter()
        .find(|exam| i64::from(exam.slot) == slot && (song_index == 0 || exam.individual))
        .cloned()
}

fn chart_value(lua: &Lua, chart: ChartHandle) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(chart)?))
}

impl UserData for NodeHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("NotNull", |_, this| Ok(this.0.entry.is_some()));
        fields.add_field_method_get("IsFolder", |_, this| Ok(this.0.is_folder()));
        fields.add_field_method_get("IsRandom", |_, this| Ok(this.0.is_random()));
        fields.add_field_method_get("IsReturn", |_, this| Ok(this.0.is_return()));
        fields.add_field_method_get("IsSong", |_, this| Ok(this.0.is_song()));
        fields.add_field_method_get("IsRoot", |_, this| Ok(this.0.is_root()));
        fields.add_field_method_get("IsVirtual", |_, this| Ok(this.0.virtual_box.get()));
        fields.add_field_method_get("IsLeaf", |_, this| Ok(this.0.is_leaf()));
        fields.add_field_method_get("Opened", |_, this| Ok(this.0.opened()));
        fields.add_field_method_set("Opened", |_, this: &mut NodeHandle, value: bool| {
            this.0.opened.set(value);
            Ok(())
        });
        fields.add_field_method_get("ChildrenCount", |_, this| Ok(this.0.child_count()));
        fields.add_field_method_get("SongCount", |_, this| Ok(this.0.song_count()));
        fields.add_field_method_get("RecursiveSongCount", |_, this| {
            Ok(this.0.recursive_song_count())
        });
        fields.add_field_method_get("VisibleSongCount", |_, this| {
            Ok(this.0.visible_song_count())
        });
        fields.add_field_method_get("RecursiveVisibleSongCount", |_, this| {
            Ok(this.0.recursive_visible_song_count())
        });
        fields.add_field_method_get("Parent", |lua, this| node_value(lua, this.0.parent()));
        fields.add_field_method_get("Children", |lua, this| {
            node_list(lua, NodeListSource::Owned(this.0.clone()))
        });
        fields.add_field_method_get("Siblings", |lua, this| {
            node_list(lua, SongNode::sibling_list(&this.0))
        });
        fields.add_field_method_get("Title", |_, this| Ok(this.0.title()));
        fields.add_field_method_get("Subtitle", |_, this| {
            Ok(this.0.entry.as_ref().map(|e| e.subtitle.clone()))
        });
        fields.add_field_method_get("Genre", |_, this| {
            Ok(this.0.entry.as_ref().map(|e| e.genre.clone()))
        });
        fields.add_field_method_get("Maker", |_, this| {
            Ok(this.0.entry.as_ref().map(|e| e.maker.clone()))
        });
        fields.add_field_method_get("Charters", |lua, this| {
            let maker = this
                .0
                .entry
                .as_ref()
                .map_or_else(String::new, |e| e.maker.clone());
            array(lua, split_commas(&maker))
        });
        fields.add_field_method_get("Side", |_, _| Ok(0i64));
        fields.add_field_method_get("Explicit", |_, this| Ok(this.0.song().map(|s| s.explicit)));
        fields.add_field_method_get("HasVideo", |_, this| Ok(this.0.song().map(|s| s.movie)));
        fields.add_field_method_get("VideoPath", |_, _| Ok(String::new()));
        fields.add_field_method_get("VideoOffsetMs", |_, _| Ok(0i64));
        // LuaSongNode.DemoStart: the first chart's `#DEMOSTART`, 0 for a node that is no song.
        fields.add_field_method_get("DemoStart", |_, this| {
            Ok(this
                .0
                .song()
                .and_then(|song| song.demo_start_ms)
                .map_or(0, |ms| ms.round() as i64))
        });
        fields.add_field_method_get("AudioPath", |_, this| {
            Ok(this
                .0
                .song()
                .and_then(|s| s.wave.as_ref())
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned()))
        });
        fields.add_field_method_get("HasPreimage", |_, this| {
            Ok(this.0.song().is_some_and(|s| s.preimage.is_some()))
        });
        fields.add_field_method_get("PreimagePath", |_, this| {
            Ok(this
                .0
                .song()
                .and_then(|s| s.preimage.as_ref())
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned()))
        });
        fields.add_field_method_get("ChartMd5", |_, _| Ok(String::new()));
        fields.add_field_method_get("UniqueId", |_, this| {
            Ok(this.0.unique_id().map(str::to_string))
        });
        fields.add_field_method_get("BoxType", |_, _| Ok(Value::Nil));
        fields.add_field_method_get("BgType", |_, _| Ok(Value::Nil));
        fields.add_field_method_get("BoxChara", |_, _| Ok(Value::Nil));
        fields.add_field_method_get("BoxText", |_, this| {
            let lang = this.0.ctx.world().env().lang.clone();
            Ok(this
                .0
                .entry
                .as_ref()
                .map_or(String::new(), |entry| box_text(&entry.box_text, &lang)))
        });
        fields.add_field_method_get("ForeColor", |lua, this| node_color(lua, &this.0, 0));
        fields.add_field_method_get("BackColor", |lua, this| node_color(lua, &this.0, 1));
        fields.add_field_method_get("BoxColor", |lua, this| node_color(lua, &this.0, 2));
        // SongNode.UnlockCondition (LuaSongNode.cs:193): the song's row condition, none for an unlisted song.
        fields.add_field_method_get("UnlockCondition", |lua, this| {
            let raw = this.0.unlock_row().map(|row| row.raw.clone());
            Ok(Value::UserData(lua.create_userdata(
                UnlockConditionHandle::new(&this.0.ctx, raw),
            )?))
        });
        // LuaSongNode.UnlockText: the row's custom text, else its condition's message.
        fields.add_field_method_get("UnlockText", |_, this| {
            let raw = this.0.unlock_row().map(|row| row.raw.clone());
            Ok(UnlockConditionHandle::new(&this.0.ctx, raw).condition_message())
        });
        fields.add_field_method_get("IsLocked", |_, this| Ok(this.0.is_locked()));
        fields.add_field_method_get("HiddenIndex", |_, this| {
            Ok(i64::from(this.0.hidden_index()))
        });
        fields.add_field_method_get("Rarity", |_, this| {
            Ok(if this.0.is_song() { "Common" } else { "-" })
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // `LuaSongList.GetSelectedSongNode` returns the same `LuaSongNode` object every call
        // (LuaSongList.cs:326-328), so a skin compares nodes by identity (`navigation.lua:48,101,108`).
        // Rust hands out a fresh userdata per call: identity is the node it wraps.
        methods.add_meta_method(mlua::MetaMethod::Eq, |_, this, other: Value| {
            let same = match other {
                Value::UserData(data) => data
                    .borrow::<NodeHandle>()
                    .is_ok_and(|other| Rc::ptr_eq(&this.0, &other.0)),
                _ => false,
            };
            Ok(same)
        });
        methods.add_method("Child", |lua, this, index: i64| {
            node_value(lua, this.0.child_at(index))
        });
        methods.add_method("GetChart", |lua, this, difficulty: i64| {
            match this.0.chart_index(difficulty) {
                Some(index) => chart_value(
                    lua,
                    ChartHandle {
                        parent: this.0.clone(),
                        index,
                    },
                ),
                None => Ok(Value::Nil),
            }
        });
        // LuaSongNode.GetCustomCommand: the song's `.KEY` headers before the first COURSE (customMetadataGScope).
        methods.add_method("GetCustomCommand", |_, this, key: String| {
            Ok(this
                .0
                .song()
                .and_then(|song| song.custom_commands.get(&key).cloned()))
        });
        methods.add_method("GetCustomCommands", |lua, this, ()| {
            SongNode::command_table(lua, this.0.song().map(|song| &song.custom_commands))
        });
        // LuaSongNode.GetPreimage: the preimage texture, or nil when the song has none.
        methods.add_method("GetPreimage", |lua, this, ()| {
            let Some(path) = this.0.song().and_then(|song| song.preimage.clone()) else {
                return Ok(Value::Nil);
            };
            match tja_skin::texture::from_file(&path) {
                Ok(image) => crate::api::texture::texture_from_file(lua, &this.0.ctx, &path, image),
                Err(_) => Ok(Value::Nil),
            }
        });
        type MountArgs = (
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
        );
        methods.add_method("Mount", |_, this, (p1, p2, p3, p4, p5): MountArgs| {
            Ok(this.0.mount(difficulties([p1, p2, p3, p4, p5])))
        });
        methods.add_method(
            "MountIfNotLocked",
            |_, this, (p1, p2, p3, p4, p5): MountArgs| {
                Ok(!this.0.is_locked() && this.0.mount(difficulties([p1, p2, p3, p4, p5])))
            },
        );
    }
}

fn difficulties(args: [Option<i64>; MAX_PLAYERS]) -> [i64; MAX_PLAYERS] {
    args.map(|value| value.unwrap_or(0))
}

impl UserData for ChartHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("NotNull", |_, this| Ok(this.chart().is_some()));
        fields.add_field_method_get("Parent", |lua, this| {
            node_value(lua, Some(this.parent.clone()))
        });
        fields.add_field_method_get("Difficulty", |_, this| {
            Ok(this.chart().map(|c| i64::from(c.difficulty)))
        });
        fields.add_field_method_get("DifficultyAsInt", |_, this| {
            Ok(this.chart().map(|c| i64::from(c.difficulty)))
        });
        fields.add_field_method_get("Level", |_, this| {
            Ok(this.course().map(|c| i64::from(c.level)))
        });
        fields.add_field_method_get("LevelDecimal", |_, this| {
            Ok(this
                .course()
                .map(|c| c.level_decimal.unwrap_or(f64::from(c.level))))
        });
        fields.add_field_method_get("LevelFirstDecimal", |_, this| {
            Ok(this
                .course()
                .map(|c| level_first_decimal(c.level_decimal.unwrap_or(f64::from(c.level)))))
        });
        fields.add_field_method_get("LevelIcon", |_, this| {
            Ok(this.chart().map(|c| i64::from(c.level_icon)))
        });
        fields.add_field_method_get("IsPlus", |_, this| {
            Ok(this.chart().map(|c| c.level_icon == LEVEL_ICON_PLUS))
        });
        fields.add_field_method_get("IsMinus", |_, this| {
            Ok(this.chart().map(|c| c.level_icon == LEVEL_ICON_MINUS))
        });
        // LuaSongChart.NotesDesigner: the song file's maker (the Pocket keeps one maker per file).
        fields.add_field_method_get("NotesDesigner", |_, this| {
            Ok(this
                .parent
                .entry
                .as_ref()
                .map_or(String::new(), |entry| entry.maker.clone()))
        });
        fields.add_field_method_get("Charters", |lua, _| array::<String>(lua, Vec::new()));
        fields.add_field_method_get("BPM", |_, this| {
            Ok(this.chart().map(|c| f64::from(c.bpms[0])))
        });
        fields.add_field_method_get("BaseBPM", |_, this| {
            Ok(this.chart().map(|c| f64::from(c.bpms[0])))
        });
        fields.add_field_method_get("MinBPM", |_, this| {
            Ok(this.chart().map(|c| f64::from(c.bpms[1])))
        });
        fields.add_field_method_get("MaxBPM", |_, this| {
            Ok(this.chart().map(|c| f64::from(c.bpms[2])))
        });
        // Tower fields (LuaSongChart.cs:134-150). Life is the chart's LIFE header, 0 when absent (CSongManager.cs:622 with
        // CTja's default 0); TowerType is nil when the chart names none (CSongManager.cs:624).
        fields.add_field_method_get("Life", |_, this| {
            Ok(this.course().map(|c| i64::from(c.tower_lives.unwrap_or(0))))
        });
        // TotalFloorCount: one more than the largest measure number of the Tower chart's 0x50 bar lines (CSongManager.cs:
        // 629-637, CTja.cs:3155-3157); 0 on the other courses, nil with no course (`_chartInfo?.nTotalFloor ?? null`).
        fields.add_field_method_get("TotalFloorCount", |_, this| {
            Ok(this.course().map(|c| c.tower_floor_count))
        });
        fields.add_field_method_get("TowerType", |_, this| {
            Ok(this.course().and_then(|c| c.tower_type.clone()))
        });
        fields.add_field_method_get("DanTick", |_, this| {
            Ok(this.course().map(|c| i64::from(c.dan_tick)))
        });
        fields.add_field_method_get("DanTickColor", |lua, this| match this.course() {
            Some(course) => color_from_bits(lua, course.dan_tick_color.rgb()),
            None => color_from_bits(lua, DEFAULT_COLORS[0]),
        });
        fields.add_field_method_get("DanSongs", |lua, this| {
            let songs = this.course().map_or_else(Vec::new, |c| c.dan_songs.clone());
            let mut items = Vec::with_capacity(songs.len());
            for song in songs {
                items.push(Value::UserData(lua.create_userdata(DanSongHandle(song))?));
            }
            array(lua, items)
        });
        fields.add_field_method_get("DanExams", |lua, this| {
            let mut items = Vec::new();
            for slot in 1..=EXAM_SLOTS {
                let exam = this.course().and_then(|c| global_exam(c, slot));
                items.push(Value::UserData(lua.create_userdata(DanExamHandle(exam))?));
            }
            array(lua, items)
        });
        fields.add_field_method_get("UniqueId", |_, this| {
            Ok(this
                .parent
                .unique_id()
                .map_or_else(String::new, str::to_string))
        });
        fields.add_field_method_get("SongFolder", |_, this| {
            Ok(this
                .parent
                .song()
                .and_then(|s| s.path.parent())
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned()))
        });
        fields.add_field_method_get("ChartPath", |_, this| {
            Ok(this
                .parent
                .song()
                .map_or_else(String::new, |s| s.path.to_string_lossy().into_owned()))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "GetSongExam",
            |lua, this, (song_index, slot): (i64, i64)| {
                let exam = this.course().and_then(|c| song_exam(c, song_index, slot));
                Ok(Value::UserData(lua.create_userdata(DanExamHandle(exam))?))
            },
        );
        // LuaSongChart.GetPlayerBestScore: always an object (LuaBestScoreInfo), empty for a bad save index.
        methods.add_method("GetPlayerBestScore", |_, this, save: i64| {
            let difficulty = this.chart().map_or(0, |chart| chart.difficulty as usize);
            let unique_id = this
                .parent
                .song()
                .map_or(String::new(), |song| song.unique_id.clone());
            Ok(BestScoreInfo::for_chart(
                this.parent.ctx.world(),
                &unique_id,
                difficulty,
                save,
            ))
        });
        // LuaSongChart.GetCustomCommand: the course's `.KEY` headers (customMetadataCScope of the chart).
        methods.add_method("GetCustomCommand", |_, this, key: String| {
            Ok(this
                .chart()
                .and_then(|chart| chart.course.custom_commands.get(&key).cloned()))
        });
        methods.add_method("GetCustomCommands", |lua, this, ()| {
            SongNode::command_table(lua, this.chart().map(|chart| &chart.course.custom_commands))
        });
        methods.add_method("Select", |_, this, player: i64| Ok(this.select(player)));
    }
}

impl UserData for DanSongHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Title", |_, this| Ok(this.0.title.clone()));
        fields.add_field_method_get("SubTitle", |_, this| Ok(this.0.subtitle.clone()));
        fields.add_field_method_get("Genre", |_, this| Ok(this.0.genre.clone()));
        fields.add_field_method_get("Level", |_, this| Ok(i64::from(this.0.level)));
        fields.add_field_method_get("LevelDecimal", |_, this| Ok(this.0.level_with_decimals()));
        fields.add_field_method_get("Difficulty", |_, this| Ok(i64::from(this.0.difficulty)));
        fields.add_field_method_get("DifficultyAsInt", |_, this| {
            Ok(i64::from(this.0.difficulty))
        });
    }
}

impl UserData for DanExamHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("IsSet", |_, this| Ok(this.0.is_some()));
        fields.add_field_method_get("RedValue", |_, this| {
            Ok(this.0.as_ref().map_or(0, |e| i64::from(e.red_value)))
        });
        fields.add_field_method_get("GoldValue", |_, this| {
            Ok(this.0.as_ref().map_or(0, |e| i64::from(e.gold_value)))
        });
        fields.add_field_method_get("TypeAsInt", |_, this| {
            Ok(this.0.as_ref().map_or(0, |e| exam_type_index(e.kind)))
        });
        fields.add_field_method_get("RangeAsInt", |_, this| {
            // C# `Exam.Range`: More = 0, Less = 1.
            Ok(this.0.as_ref().map_or(0i64, |e| i64::from(e.less)))
        });
    }
}

macro_rules! settings_bool {
    ($fields:ident, $name:literal, $member:ident) => {
        $fields.add_field_method_get($name, |_, this: &SettingsHandle| {
            Ok(this.0.borrow().$member)
        });
        $fields.add_field_method_set($name, |_, this: &mut SettingsHandle, value: bool| {
            this.0.borrow_mut().$member = value;
            Ok(())
        });
    };
}

impl UserData for SettingsHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        settings_bool!(fields, "AppendMainRandomBox", append_main_random_box);
        settings_bool!(fields, "AppendSubRandomBoxes", append_sub_random_boxes);
        settings_bool!(
            fields,
            "MandatoryDifficultyMatchAll",
            mandatory_difficulty_match_all
        );
        settings_bool!(fields, "HideEmptyFolders", hide_empty_folders);
        settings_bool!(fields, "FlattenOpenedFolders", flatten_opened_folders);
        settings_bool!(fields, "ModuloPagination", modulo_pagination);
        settings_bool!(fields, "ModuloMovement", modulo_movement);
        settings_bool!(fields, "ExcludeHiddenSongs", exclude_hidden_songs);
        settings_bool!(fields, "ExcludeLockedSongs", exclude_locked_songs);
        settings_bool!(fields, "IgnoreUnlockables", ignore_unlockables);
        fields.add_field_method_get("SubBackBoxFrequency", |_, this| {
            Ok(i64::from(this.0.borrow().sub_back_box_frequency))
        });
        fields.add_field_method_set(
            "SubBackBoxFrequency",
            |_, this: &mut SettingsHandle, value: i64| {
                this.0.borrow_mut().sub_back_box_frequency =
                    value.clamp(0, i64::from(i32::MAX)) as i32;
                Ok(())
            },
        );
        fields.add_field_method_get("RootGenreFolder", |_, this| {
            Ok(this.0.borrow().root_genre_folder.clone())
        });
        fields.add_field_method_set(
            "RootGenreFolder",
            |_, this: &mut SettingsHandle, value: Option<String>| {
                this.0.borrow_mut().root_genre_folder = value;
                Ok(())
            },
        );
        fields.add_field_method_get("RootGenreFolderNode", |lua, this| {
            node_value(lua, this.0.borrow().root_genre_folder_node.clone())
        });
        fields.add_field_method_set(
            "RootGenreFolderNode",
            |_, this: &mut SettingsHandle, value: Value| {
                this.0.borrow_mut().root_genre_folder_node = match value {
                    Value::UserData(ud) => {
                        ud.borrow::<NodeHandle>().ok().map(|node| node.0.clone())
                    }
                    _ => None,
                };
                Ok(())
            },
        );
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("SetExcludedGenreFolders", |_, this, table: Table| {
            let mut genres = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                if let (_, Value::String(text)) = pair? {
                    genres.push(text.to_string_lossy());
                }
            }
            this.0.borrow_mut().excluded_genre_folders = genres;
            Ok(())
        });
        methods.add_method("SetMandatoryDifficultyList", |_, this, table: Table| {
            let mut list = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                match pair? {
                    (_, Value::Integer(value)) => list.push(value as i32),
                    (_, Value::Number(value)) if value.fract() == 0.0 => list.push(value as i32),
                    _ => {}
                }
            }
            this.0.borrow_mut().mandatory_difficulty_list = Some(list);
            Ok(())
        });
        methods.add_method(
            "SetTreeSongPredicate",
            |_, this, predicate: Option<Function>| {
                this.0.borrow_mut().tree_song_predicate = predicate;
                Ok(())
            },
        );
        methods.add_method(
            "SetTreeFolderPredicate",
            |_, this, predicate: Option<Function>| {
                this.0.borrow_mut().tree_folder_predicate = predicate;
                Ok(())
            },
        );
    }
}

impl UserData for ListHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ReloadSongList", |lua, this, ()| {
            this.reload(lua);
            Ok(())
        });
        methods.add_method("GetRoot", |lua, this, ()| {
            node_value(lua, Some(this.state.borrow().root.clone()))
        });
        methods.add_method("GetSelectedSongNode", |lua, this, ()| {
            node_value(lua, this.state.borrow().current.clone())
        });
        methods.add_method("GetSongNodeAtOffset", |lua, this, offset: i64| {
            let opts = this.snapshot();
            let node = node_at_offset(&this.state.borrow(), &opts, offset);
            node_value(lua, node)
        });
        methods.add_method("Move", |_, this, offset: i64| {
            let opts = this.snapshot();
            move_cursor(&mut this.state.borrow_mut(), &opts, offset);
            Ok(())
        });
        methods.add_method("OpenFolder", |_, this, ()| {
            let opts = this.snapshot();
            Ok(open_folder(&mut this.state.borrow_mut(), &opts))
        });
        methods.add_method("CloseFolder", |_, this, ()| {
            let opts = this.snapshot();
            Ok(close_folder(&mut this.state.borrow_mut(), &opts))
        });
        // `LuaSongList.OpenVirtualFolder` (cs:446-490): the virtual folder opens on its first node, and the cursor
        // before it is kept for CloseFolder
        methods.add_method(
            "OpenVirtualFolder",
            |lua, this, (base, songs, title): (Value, Table, String)| {
                let songs = songs_from_table(&songs)?;
                if songs.is_empty() {
                    return Ok(false);
                }
                let opts = this.snapshot();
                let base = optional_node(&base)?;
                let builder = Builder {
                    lua,
                    ctx: &this.ctx,
                    opts: &opts,
                };
                let folder = builder.virtual_folder(base.as_ref(), &songs, title, String::new());
                folder.opened.set(true);
                let mut state = this.state.borrow_mut();
                let before = state.current.clone();
                state.saved = before;
                state.virtual_folder = Some(folder.clone());
                state.current = folder.child_at(0);
                // the page is the folder's own children (cs:488, `_currentPage = _currentNode.Siblings`): the flattened
                // leaves of the tree do not hold a virtual folder's nodes
                state.page = state
                    .current
                    .as_ref()
                    .map_or_else(Vec::new, SongNode::siblings);
                Ok(true)
            },
        );
        // `LuaSongList.InsertVirtualFolder` (cs:435-444): the box goes into the base folder's children at `index`
        // (0 = first); the cursor stays where it is
        methods.add_method(
            "InsertVirtualFolder",
            |lua, this, (base, index, songs, title, genre): (Value, i64, Table, String, Option<String>)| {
                let opts = this.snapshot();
                let mut state = this.state.borrow_mut();
                let base = match optional_node(&base)? {
                    Some(base) => base,
                    None => state.root.clone(),
                };
                let songs = songs_from_table(&songs)?;
                if songs.is_empty() {
                    return Ok(Value::Nil);
                }
                let builder = Builder { lua, ctx: &this.ctx, opts: &opts };
                let folder = builder.virtual_folder(Some(&base), &songs, title, genre.unwrap_or_default());
                {
                    let mut children = base.children.borrow_mut();
                    let at = usize::try_from(index).unwrap_or(0).min(children.len());
                    children.insert(at, folder.clone());
                }
                if state.current.is_some() {
                    state.page = current_page(&state.root, state.current.as_ref(), &opts);
                }
                node_value(lua, Some(folder))
            },
        );
        methods.add_method("GetSongByUniqueId", |lua, this, id: String| {
            let root = this.state.borrow().root.clone();
            let node = find_first(&root, &|node| node.unique_id() == Some(id.as_str()), true);
            node_value(lua, node)
        });
        methods.add_method(
            "GetRandomNodeInFolder",
            |lua,
             this,
             (node, recursive, predicate): (
                Option<AnyUserData>,
                Option<bool>,
                Option<Function>,
            )| {
                let opts = this.snapshot();
                let builder = Builder {
                    lua,
                    ctx: &this.ctx,
                    opts: &opts,
                };
                let Some(node) = node else {
                    return Ok(Value::Nil);
                };
                let node = node.borrow::<NodeHandle>()?.0.clone();
                let include_all_locked = opts.ignore_unlockables;
                let eligible = |candidate: &Rc<SongNode>| {
                    candidate.is_song()
                        && (include_all_locked || !candidate.is_locked())
                        && builder.passes(predicate.as_ref(), candidate)
                };
                let mut pool = Vec::new();
                for sibling in SongNode::siblings(&node) {
                    if eligible(&sibling) {
                        pool.push(sibling.clone());
                    }
                    if recursive.unwrap_or(true) && sibling.is_folder() {
                        find_all(&sibling, &eligible, true, &mut pool);
                    }
                }
                let chosen = if pool.is_empty() {
                    None
                } else {
                    Some(pool[random_index(pool.len())].clone())
                };
                node_value(lua, chosen)
            },
        );
        methods.add_method(
            "SearchSongsByPredicate",
            |lua, this, predicate: Function| {
                let opts = this.snapshot();
                let builder = Builder {
                    lua,
                    ctx: &this.ctx,
                    opts: &opts,
                };
                let root = this.state.borrow().root.clone();
                let mut found = Vec::new();
                find_all(
                    &root,
                    &|node| builder.call_pred(&predicate, node.clone(), None),
                    true,
                    &mut found,
                );
                node_array(lua, &found)
            },
        );
        methods.add_method(
            "SearchFirstSongByPredicate",
            |lua, this, predicate: Function| {
                let opts = this.snapshot();
                let builder = Builder {
                    lua,
                    ctx: &this.ctx,
                    opts: &opts,
                };
                let root = this.state.borrow().root.clone();
                let found = find_first(
                    &root,
                    &|node| builder.call_pred(&predicate, node.clone(), None),
                    true,
                );
                node_value(lua, found)
            },
        );
        methods.add_method(
            "SearchNodesByPredicate",
            |lua, this, predicate: Function| {
                let opts = this.snapshot();
                let builder = Builder {
                    lua,
                    ctx: &this.ctx,
                    opts: &opts,
                };
                let root = this.state.borrow().root.clone();
                let mut found = Vec::new();
                find_all(
                    &root,
                    &|node| builder.call_pred(&predicate, node.clone(), None),
                    false,
                    &mut found,
                );
                node_array(lua, &found)
            },
        );
    }
}

impl UserData for SongMountHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ChosenUniqueId", |_, this, ()| {
            Ok(this
                .ctx
                .world()
                .state::<SongMountState>()
                .chosen_unique_id())
        });
        methods.add_method("ChosenDifficulty", |_, this, ()| {
            Ok(i64::from(
                this.ctx
                    .world()
                    .state::<SongMountState>()
                    .chosen_difficulty(0),
            ))
        });
        methods.add_method("ChosenSongNode", |lua, this, ()| {
            let entry = this
                .ctx
                .world()
                .state::<SongMountState>()
                .chosen
                .borrow()
                .clone();
            node_value(
                lua,
                entry.map(|entry| SongNode::detached(&this.ctx, Some(entry))),
            )
        });
        methods.add_method(
            "SetBackgrounds",
            |_, this, (up, down): (Option<String>, Option<String>)| {
                let base = this.ctx.dir().to_path_buf();
                let (up_dir, up_found) = background_dir(&base, up.as_deref());
                let (down_dir, down_found) = background_dir(&base, down.as_deref());
                let state = this.ctx.world().state::<SongMountState>();
                *state.next_up.borrow_mut() = up_dir;
                *state.next_down.borrow_mut() = down_dir;
                Ok(up_found && down_found)
            },
        );
    }
}

impl UserData for DanBestPlayHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("HasRecord", |_, this| Ok(this.0.is_some()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // Slots 1..7 (EXAM1..EXAM7); anything else, or no record, gives an empty array.
        methods.add_method("GetExam", |lua, this, slot: i64| {
            let values = usize::try_from(slot - 1)
                .ok()
                .and_then(|index| this.0.as_ref()?.get(index).cloned())
                .unwrap_or_default();
            array(lua, values)
        });
    }
}

/// `SONGMOUNT:SetBackgrounds` resolution (`LuaSongMountFunc.BackgroundDir`): (folder or None, found).
fn background_dir(base: &Path, dir: Option<&str>) -> (Option<PathBuf>, bool) {
    let Some(dir) = dir.filter(|dir| !dir.is_empty()) else {
        return (None, true);
    };
    let joined = if Path::new(dir).is_absolute() {
        PathBuf::from(dir)
    } else {
        base.join(dir)
    };
    let full = normalize(&joined);
    let found = full.join("Script.lua").is_file();
    (found.then_some(full), found)
}

/// `Path.GetFullPath` without touching the disk: folds `.` and `..` lexically.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
