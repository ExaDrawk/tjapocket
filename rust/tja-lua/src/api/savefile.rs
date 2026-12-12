//! GetSaveFile (LuaROSaveFile / LuaSaveFile, src/Lua/Classes/PlayerData) and the SaveFile.Data fields
//! they read and write (src/Common/SaveFile.cs:199-275).
//!
//! What the Rust app keeps on disk for the player: the score store (`tja_library::score_store`: medals
//! and each chart's best clear per course) and the content selection in `.tjapocket-content.ini`
//! (`Characters=` and `PuchiChara=`, the equipped character and puchichara). The rest of SaveFile.Data
//! (name, dan titles, nameplate, unlock lists, global triggers, counters and strings) has no file in
//! the Rust app yet: it starts at the C# defaults and changes only in memory for the life of the
//! World. Writes do not reach the disk; see the report.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use mlua::{Lua, Result, UserData, UserDataFields, UserDataMethods, Value};
use tja_library::score_store::ScoreStore;

use crate::api::character::{self, LuaCharacter};
use crate::api::songs::SongLibrary;
use crate::api::unlock::{total_playcount, BestPlays};
use crate::ctx::Ctx;
use crate::world::World;

/// `OpenTaiko.MAX_PLAYERS` (src/Common/OpenTaiko.cs:24).
pub const MAX_PLAYERS: usize = 5;
/// Difficulties (Easy..Edit) and clear statuses (none..perfect) of `GetClearStatusCount`.
const DIFFICULTIES: usize = 5;
const CLEAR_STATUSES: usize = 5;

/// `SaveFile.CDanTitle`: a dan title the player holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DanTitle {
    pub gold: bool,
    pub clear_status: i32,
}

/// One player's save: `SaveFile.Data` (SaveFile.cs:199-275) for the fields the Lua API exposes.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveData {
    pub save_id: i64,
    pub save_uid: String,
    pub name: String,
    pub dan: String,
    pub dan_gold: bool,
    pub dan_type: i32,
    /// `TitleId`: the equipped nameplate's id, "" for none.
    pub title_id: String,
    pub puchichara: String,
    /// `CharacterName`: the equipped character's folder name.
    pub character: String,
    pub hitsounds: String,
    pub medals: i64,
    pub total_earned_medals: i64,
    pub total_playcount: i32,
    pub ai_playcount: i32,
    pub ai_wins: i32,
    /// `[difficulty][clear status]` with C#'s status numbers (0 none .. 4 perfect), counted from the
    /// score store's best clears.
    pub clear_counts: [[i64; CLEAR_STATUSES]; DIFFICULTIES],
    /// `DanTitles` in insertion order.
    pub dan_titles: Vec<(String, DanTitle)>,
    pub unlocked_characters: BTreeSet<String>,
    pub unlocked_puchicharas: BTreeSet<String>,
    pub unlocked_songs: BTreeSet<String>,
    pub unlocked_nameplates: BTreeSet<String>,
    pub triggers: BTreeSet<String>,
    pub counters: BTreeMap<String, f64>,
    pub strings: BTreeMap<String, String>,
    /// The best-play records and their statistics (`bestPlaysStats` and the distinct charts).
    pub best_plays: BestPlays,
}

impl Default for SaveData {
    /// `SaveFile.Data`'s field initialisers for a new save.
    fn default() -> SaveData {
        SaveData {
            save_id: 0,
            save_uid: String::new(),
            name: "プレイヤー1".into(),
            dan: "新人".into(),
            dan_gold: false,
            dan_type: 0,
            title_id: String::new(),
            puchichara: "0".into(),
            character: "0".into(),
            hitsounds: "Taiko".into(),
            medals: 0,
            total_earned_medals: 0,
            total_playcount: 0,
            ai_playcount: 0,
            ai_wins: 0,
            clear_counts: [[0; CLEAR_STATUSES]; DIFFICULTIES],
            dan_titles: Vec::new(),
            unlocked_characters: BTreeSet::new(),
            unlocked_puchicharas: BTreeSet::new(),
            unlocked_songs: BTreeSet::new(),
            unlocked_nameplates: BTreeSet::new(),
            triggers: BTreeSet::new(),
            counters: BTreeMap::new(),
            strings: BTreeMap::new(),
            best_plays: BestPlays::default(),
        }
    }
}

/// Host settings for the save: the score store file (the app's `save_path`). Set it before the first
/// GetSaveFile call; the slots load once per World.
#[derive(Default)]
pub struct SaveFileSource {
    score_store: RefCell<Option<PathBuf>>,
}

impl SaveFileSource {
    pub fn set_score_store(&self, path: impl Into<PathBuf>) {
        *self.score_store.borrow_mut() = Some(path.into());
    }
    /// The score store the save is read from (the host's, once set).
    pub fn score_store(&self) -> Option<PathBuf> {
        self.score_store.borrow().clone()
    }
}

/// The player slots of one World, loaded from the host's files on first use.
#[derive(Default)]
pub struct SaveState {
    slots: RefCell<Option<Vec<SaveData>>>,
}

impl SaveState {
    /// Runs `change` on one slot. `change` must not call back into the save.
    pub fn with<R>(
        &self,
        world: &World,
        slot: usize,
        change: impl FnOnce(&mut SaveData) -> R,
    ) -> R {
        let mut slots = self.slots.borrow_mut();
        let slots = slots.get_or_insert_with(|| load_slots(world));
        change(&mut slots[slot])
    }

    /// Reads two slots at once (they may be the same one). `read` must not call back into the save.
    pub fn with_pair<R>(
        &self,
        world: &World,
        first: usize,
        second: usize,
        read: impl FnOnce(&SaveData, &SaveData) -> R,
    ) -> R {
        let mut slots = self.slots.borrow_mut();
        let slots = slots.get_or_insert_with(|| load_slots(world));
        read(&slots[first], &slots[second])
    }
}

/// `DBSaves.RegisterStringUnlockedAsset(SaveId, "unlocked_songs", key)` (DBSongUnlockables.cs:106): a song
/// unlocked by the unlock sweep. It is kept in `unlocked_songs.txt` beside the score file, one key a line,
/// which an earlier build never reads or rewrites.
pub fn record_unlocked_song(world: &World, key: &str) {
    let fresh = world
        .state::<SaveState>()
        .with(world, 0, |data| data.unlocked_songs.insert(key.to_owned()));
    if !fresh {
        return;
    }
    let Some(score) = world.state::<SaveFileSource>().score_store.borrow().clone() else {
        return;
    };
    let path = score.with_file_name(UNLOCKED_SONGS_FILE);
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{key}");
    }
}

/// The file of the unlocked songs' keys, beside the score file.
const UNLOCKED_SONGS_FILE: &str = "unlocked_songs.txt";

/// Reads the save of two slots (`first` for the messages, `second` for the player the call names).
pub fn with_pair<R>(
    world: &World,
    first: usize,
    second: usize,
    read: impl FnOnce(&SaveData, &SaveData) -> R,
) -> R {
    world
        .state::<SaveState>()
        .with_pair(world, first, second, read)
}

/// The equipped character's folder name of a slot (`SaveFile.Data.CharacterName`).
pub fn slot_character(world: &World, slot: usize) -> String {
    world
        .state::<SaveState>()
        .with(world, slot, |data| data.character.clone())
}

/// The equipped character's folder name for a skin, from the content root's `Characters` selection
/// (`SaveFile.Data.CharacterName`); the default when none is selected. The host counts the play against this folder.
pub fn character_folder_of_skin(skin_dir: &std::path::Path) -> String {
    let mut name = SaveData::default().character;
    if let Some(root) = content_root(skin_dir) {
        let ini = read_kv(&root.join(".tjapocket-content.ini"));
        if let Some(selected) = selection(ini.get("Characters")) {
            name = selected;
        }
    }
    name
}

/// The equipped puchichara's folder name of a slot (`SaveFile.Data.PuchiChara`).
pub fn slot_puchichara(world: &World, slot: usize) -> String {
    world
        .state::<SaveState>()
        .with(world, slot, |data| data.puchichara.clone())
}

/// The `SaveId` of the primary player's save. The Pocket save has no `saves` table, so it is the `SaveData` default,
/// and the triggers are keyed by it in the table below.
pub const PRIMARY_SAVE_ID: i64 = 0;

/// OpenTaiko's `Saves.db3` (DBSaves.cs:10-12), kept in the save folder beside the score store. The global triggers
/// are its `active_triggers` table (DBSaves.cs:331-351).
pub fn triggers_db_in(save_dir: &Path) -> PathBuf {
    save_dir.join("Saves.db3")
}

/// The triggers database of the save whose score store is `score_store`.
pub fn triggers_db_beside(score_store: &Path) -> PathBuf {
    triggers_db_in(score_store.parent().unwrap_or(Path::new(".")))
}

/// The `active_triggers` table with C#'s columns (the `saves` table it references is not in the Pocket save, and
/// SQLite does not enforce the reference unless asked).
const ACTIVE_TRIGGERS_TABLE: &str = r#"CREATE TABLE IF NOT EXISTS "active_triggers" (
	"EntryId" INTEGER NOT NULL UNIQUE,
	"Trigger" TEXT NOT NULL DEFAULT 0,
	"SaveId" INTEGER,
	PRIMARY KEY("EntryId" AUTOINCREMENT)
)"#;

fn open_triggers(db: &Path) -> rusqlite::Result<rusqlite::Connection> {
    let connection = rusqlite::Connection::open(db)?;
    connection.execute(ACTIVE_TRIGGERS_TABLE, [])?;
    Ok(connection)
}

/// The save's active triggers (`GetActiveTriggersSet`, DBSaves.cs). A missing file is an empty set.
pub fn read_active_triggers(db: &Path, save_id: i64) -> rusqlite::Result<BTreeSet<String>> {
    if !db.is_file() {
        return Ok(BTreeSet::new());
    }
    let connection = open_triggers(db)?;
    let mut statement =
        connection.prepare("SELECT Trigger FROM active_triggers WHERE SaveId = ?1")?;
    let names = statement.query_map([save_id], |row| row.get::<_, String>(0))?;
    names.collect()
}

/// `DBToggleGlobalTrigger` (DBSaves.cs:337-351), with the same two statements. Clearing a trigger when there is no
/// file changes nothing, so no file is made for it.
pub fn set_active_trigger(
    db: &Path,
    save_id: i64,
    name: &str,
    value: bool,
) -> rusqlite::Result<()> {
    if !value && !db.is_file() {
        return Ok(());
    }
    let connection = open_triggers(db)?;
    if value {
        connection.execute(
            "INSERT INTO active_triggers (Trigger, SaveId) SELECT ?1, ?2 WHERE NOT EXISTS (SELECT 1 FROM active_triggers WHERE Trigger = ?1 AND SaveId = ?2)",
            rusqlite::params![name, save_id],
        )?;
    } else {
        connection.execute(
            "DELETE FROM active_triggers WHERE Trigger = ?1 AND SaveId = ?2",
            rusqlite::params![name, save_id],
        )?;
    }
    Ok(())
}

/// Writes one trigger to the save's `Saves.db3` (`DBToggleGlobalTrigger`), so `SetGlobalTrigger` and the cutscene stage
/// (`cutscene.rs`) share one set. A failed write is reported to the log and the in-memory set keeps the change.
fn persist_trigger(ctx: &Ctx, save_id: i64, name: &str, value: bool) {
    let world = ctx.world();
    let Some(score_store) = world.state::<SaveFileSource>().score_store() else {
        return;
    };
    if let Err(error) = set_active_trigger(&triggers_db_beside(&score_store), save_id, name, value)
    {
        world.pop_error("SaveFile", format!("SetGlobalTrigger: {error}"));
    }
}

fn load_slots(world: &World) -> Vec<SaveData> {
    let mut slots = vec![SaveData::default(); MAX_PLAYERS];
    let store = world.state::<SaveFileSource>().score_store.borrow().clone();
    if let Some(path) = store {
        // A missing file is the C# default (no medals, no records), as ScoreStore::load gives it.
        let store = ScoreStore::load(&path);
        slots[0].medals = store.medals;
        slots[0].total_earned_medals = store.total_earned;
        slots[0].ai_playcount = store.ai_playcount;
        slots[0].ai_wins = store.ai_wins;
        // `.character_playcount_<folder>` (CStageResult.cs:711-716), read back by the Lua characters (Student.lua:195)
        for (folder, count) in &store.character_playcounts {
            slots[0]
                .counters
                .insert(format!(".character_playcount_{folder}"), *count as f64);
        }
        slots[0].total_playcount = total_playcount(&store);
        // The global triggers of the save (`tInitSaveFile`: `GetActiveTriggersSet`, SaveFile.cs:28).
        match read_active_triggers(&triggers_db_beside(&path), PRIMARY_SAVE_ID) {
            Ok(triggers) => slots[0].triggers = triggers,
            Err(error) => world.pop_error("SaveFile", format!("GlobalTriggers: {error}")),
        }
        let facts = world.state::<SongLibrary>().chart_facts();
        slots[0].best_plays = BestPlays::build(&store, &facts);
        if let Ok(text) = std::fs::read_to_string(path.with_file_name(UNLOCKED_SONGS_FILE)) {
            slots[0].unlocked_songs = text
                .lines()
                .map(str::trim)
                .filter(|key| !key.is_empty())
                .map(str::to_owned)
                .collect();
        }
        for course in store.songs.values() {
            for (difficulty, best) in course.iter().enumerate() {
                if let Some(best) = best {
                    let status = (best.clear + 1).clamp(0, CLEAR_STATUSES as i32 - 1) as usize;
                    slots[0].clear_counts[difficulty][status] += 1;
                }
            }
        }
    }
    let skin_dir = world.env().skin_dir.clone();
    slots[0].character = character_folder_of_skin(&skin_dir);
    if let Some(root) = content_root(&skin_dir) {
        let ini = read_kv(&root.join(".tjapocket-content.ini"));
        if let Some(name) = selection(ini.get("PuchiChara")) {
            slots[0].puchichara = name;
        }
    }
    slots
}

/// The folder holding `.tjapocket-content.ini`: the parent of the `System` folder that holds the skin.
fn content_root(skin_dir: &Path) -> Option<PathBuf> {
    let system = skin_dir.parent()?;
    if system.file_name()? != "System" {
        return None;
    }
    system.parent().map(Path::to_path_buf)
}

/// A plain folder name from the selection; `@...` entries point into a skin and are not folder names.
fn selection(value: Option<&String>) -> Option<String> {
    value
        .map(String::as_str)
        .filter(|value| !value.is_empty() && !value.starts_with('@'))
        .map(str::to_owned)
}

/// `key=value` lines of a Shift_JIS or UTF-8 ini file; a missing file has no keys.
fn read_kv(path: &Path) -> HashMap<String, String> {
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    tja_core::decode(&bytes)
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('[') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            Some((key.trim().to_owned(), value.trim().to_owned()))
        })
        .collect()
}

/// `DBNameplateUnlockables.tKey`: a nameplate id as text. -1 and nil mean "no nameplate".
pub(super) fn nameplate_key(id: &Value) -> String {
    match id {
        Value::Integer(-1) => String::new(),
        Value::Integer(n) => n.to_string(),
        Value::Number(f) if *f == -1.0 => String::new(),
        Value::Number(f) if f.fract() == 0.0 => (*f as i64).to_string(),
        Value::Number(f) => f.to_string(),
        Value::String(text) => text.to_string_lossy(),
        _ => String::new(),
    }
}

/// `LuaDanBestPlay()` for a save file: the score store has no dan records yet, so the handle reports
/// no record (`songs::dan_best_play_value` with no exams, the same object the song API builds).
fn dan_best_play(lua: &Lua) -> Result<Value> {
    crate::api::songs::dan_best_play_value(lua, None)
}

/// `LuaSaveFile` (writable modules) or `LuaROSaveFile` (ROActivities and backgrounds, `writable == false`)
/// for one player slot.
pub struct LuaSaveFile {
    ctx: Ctx,
    slot: usize,
    writable: bool,
}

crate::single_thread!(LuaSaveFile);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`).
unsafe impl Sync for LuaSaveFile {}

impl LuaSaveFile {
    fn new(ctx: &Ctx, slot: usize, writable: bool) -> LuaSaveFile {
        LuaSaveFile {
            ctx: ctx.clone(),
            slot,
            writable,
        }
    }

    fn read<R>(&self, read: impl FnOnce(&SaveData) -> R) -> R {
        let world = self.ctx.world();
        world
            .state::<SaveState>()
            .with(world, self.slot, |data| read(data))
    }

    /// Applies a write. A read-only module gets the C# write error and nothing changes
    /// (`LuaROSaveFile.BlockWrite`); returns whether the write was applied.
    fn write(&self, member: &str, change: impl FnOnce(&mut SaveData)) -> bool {
        if !self.writable {
            self.ctx
                .block_write(&format!("GetSaveFile(player).{member}"));
            return false;
        }
        let world = self.ctx.world();
        world.state::<SaveState>().with(world, self.slot, change);
        true
    }
}

impl UserData for LuaSaveFile {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Name", |_, this| Ok(this.read(|d| d.name.clone())));
        fields.add_field_method_get("SaveId", |_, this| Ok(this.read(|d| d.save_id)));
        fields.add_field_method_get("SaveUID", |_, this| Ok(this.read(|d| d.save_uid.clone())));
        fields.add_field_method_get("NameplateInfo", |lua, this| {
            let id = this.read(|data| data.title_id.clone());
            super::customize_catalog::equipped_nameplate(lua, &this.ctx, &id)
        });
        fields.add_field_method_get("DanplateInfo", |lua, this| {
            let info = lua.create_table()?;
            this.read(|data| {
                info.set("Title", data.dan.as_str())?;
                info.set("Gold", data.dan_gold)?;
                info.set("ClearStatus", data.dan_type)
            })?;
            Ok(info)
        });
        fields.add_field_method_get("TotalPlaycount", |_, this| {
            Ok(this.read(|d| d.total_playcount))
        });
        fields.add_field_method_get("AIBattlePlaycount", |_, this| {
            Ok(this.read(|d| d.ai_playcount))
        });
        fields.add_field_method_get("AIBattleWins", |_, this| Ok(this.read(|d| d.ai_wins)));
        fields.add_field_method_get("Coins", |_, this| Ok(this.read(|d| d.medals)));
        fields.add_field_method_get("TotalEarnedCoins", |_, this| {
            Ok(this.read(|d| d.total_earned_medals))
        });
        fields.add_field_method_get("CharacterName", |_, this| {
            Ok(this.read(|d| d.character.clone()))
        });
        fields.add_field_method_get("SelectedDan", |_, this| Ok(this.read(|d| d.dan.clone())));
        fields.add_field_method_get("DanTitleCount", |_, this| {
            Ok(this.read(|d| 1 + d.dan_titles.len() as i64))
        });
        fields.add_field_method_get("SelectedHitsounds", |_, this| {
            Ok(this.read(|d| d.hitsounds.clone()))
        });
        fields.add_field_method_set("SelectedHitsounds", |_, this, value: String| {
            this.write("SelectedHitsounds", |d| d.hitsounds = value);
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("AsReadOnly", |lua, this, ()| {
            lua.create_userdata(LuaSaveFile::new(&this.ctx, this.slot, false))
        });

        // ── Coins ──────────────────────────────────────────────────────────────
        methods.add_method("EarnCoins", |_, this, amount: i64| {
            this.write("EarnCoins", |d| {
                d.medals += amount;
                d.total_earned_medals += amount;
            });
            Ok(())
        });
        methods.add_method("SpendCoins", |_, this, price: i64| {
            this.write("SpendCoins", |d| d.medals = (d.medals - price).max(0));
            Ok(())
        });

        // ── Unlockables ────────────────────────────────────────────────────────
        methods.add_method("IsNameplateUnlocked", |_, this, id: Value| {
            let key = nameplate_key(&id);
            Ok(this.read(|d| d.unlocked_nameplates.contains(&key)))
        });
        methods.add_method("UnlockNameplate", |_, this, id: Value| {
            let key = nameplate_key(&id);
            this.write("UnlockNameplate", |d| {
                d.unlocked_nameplates.insert(key);
            });
            Ok(())
        });
        methods.add_method("IsSongUnlocked", |_, this, uid: String| {
            Ok(this.read(|d| d.unlocked_songs.contains(&uid)))
        });
        methods.add_method("UnlockSong", |_, this, uid: String| {
            this.write("UnlockSong", |d| {
                d.unlocked_songs.insert(uid);
            });
            Ok(())
        });

        // ── Triggers, counters and strings ───────────────────────────────────────
        methods.add_method("GetGlobalTrigger", |_, this, name: String| {
            Ok(this.read(|d| d.triggers.contains(&name)))
        });
        methods.add_method(
            "SetGlobalTrigger",
            |_, this, (name, value): (String, bool)| {
                let save_id = this.read(|d| d.save_id);
                let stored = name.clone();
                let applied = this.write("SetGlobalTrigger", |d| {
                    if value {
                        d.triggers.insert(name);
                    } else {
                        d.triggers.remove(&name);
                    }
                });
                if applied {
                    persist_trigger(&this.ctx, save_id, &stored, value);
                }
                Ok(())
            },
        );
        methods.add_method("GetGlobalCounter", |_, this, name: String| {
            Ok(this.read(|d| d.counters.get(&name).copied().unwrap_or(0.0)))
        });
        methods.add_method(
            "SetGlobalCounter",
            |_, this, (name, value): (String, f64)| {
                this.write("SetGlobalCounter", |d| {
                    d.counters.insert(name, value);
                });
                Ok(())
            },
        );
        methods.add_method("GetGlobalString", |_, this, name: String| {
            Ok(this.read(|d| d.strings.get(&name).cloned().unwrap_or_default()))
        });
        methods.add_method(
            "SetGlobalString",
            |_, this, (name, value): (String, Option<String>)| {
                this.write("SetGlobalString", |d| {
                    d.strings.insert(name, value.unwrap_or_default());
                });
                Ok(())
            },
        );

        // ── Clears and dan ─────────────────────────────────────────────────────
        methods.add_method(
            "GetClearStatusCount",
            |_, this, (difficulty, clear): (i64, i64)| {
                let in_range = (0..DIFFICULTIES as i64).contains(&difficulty)
                    && (0..CLEAR_STATUSES as i64).contains(&clear);
                Ok(this.read(|d| {
                    if in_range {
                        d.clear_counts[difficulty as usize][clear as usize]
                    } else {
                        0
                    }
                }))
            },
        );
        methods.add_method("GetDanBestPlay", |lua, _, _node: Value| dan_best_play(lua));
        methods.add_method("GetDanTitleByIndex", |lua, this, index: i64| {
            let found = this.read(|d| match index {
                0 => Some(("新人".to_string(), false, 0)),
                i if i > 0 => d
                    .dan_titles
                    .get((i - 1) as usize)
                    .map(|(title, dan)| (title.clone(), dan.gold, dan.clear_status)),
                _ => None,
            });
            match found {
                Some((title, gold, clear_status)) => {
                    let entry = lua.create_table()?;
                    entry.set("Title", title)?;
                    entry.set("IsGold", gold)?;
                    entry.set("ClearStatus", clear_status)?;
                    Ok(Value::Table(entry))
                }
                None => Ok(Value::Nil),
            }
        });
        methods.add_method("ChangeDan", |_, this, title: String| {
            this.write("ChangeDan", |d| {
                let (gold, clear_status) = d
                    .dan_titles
                    .iter()
                    .find(|entry| entry.0 == title)
                    .map_or((false, 0), |entry| (entry.1.gold, entry.1.clear_status));
                d.dan = title;
                d.dan_gold = gold;
                d.dan_type = clear_status;
            });
            Ok(())
        });

        // ── Name and nameplate ─────────────────────────────────────────────────
        methods.add_method("ChangeName", |_, this, name: String| {
            this.write("ChangeName", |d| {
                if !name.is_empty() && d.name != name {
                    d.name = name;
                }
            });
            Ok(())
        });
        methods.add_method("ChangeNameplate", |_, this, id: Value| {
            let key = nameplate_key(&id);
            this.write("ChangeNameplate", |d| {
                if d.title_id != key {
                    d.title_id = key;
                }
            });
            Ok(())
        });

        // ── Characters and puchicharas ─────────────────────────────────────────
        methods.add_method("GetCharacter", |lua, this, ()| {
            lua.create_userdata(LuaCharacter::player(&this.ctx, this.slot as i64))
        });
        methods.add_method("ChangeCharacter", |_, this, name: String| {
            if !this.writable {
                this.ctx.block_write("GetSaveFile(player).ChangeCharacter");
                return Ok(false);
            }
            if this.read(|d| d.character == name) {
                return Ok(true);
            }
            let world = this.ctx.world();
            if !character::has_character(world, &name) {
                return Ok(false);
            }
            this.write("ChangeCharacter", |d| d.character = name);
            Ok(true)
        });
        methods.add_method("IsCharacterUnlocked", |_, this, folder: String| {
            Ok(this.read(|d| d.unlocked_characters.contains(&folder) || d.character == folder))
        });
        methods.add_method("UnlockCharacter", |_, this, folder: String| {
            this.write("UnlockCharacter", |d| {
                d.unlocked_characters.insert(folder);
            });
            Ok(())
        });
        methods.add_method("GetPuchichara", |lua, this, ()| {
            let folder = this.read(|d| d.puchichara.clone());
            character::puchichara_value(lua, &this.ctx, &folder)
        });
        methods.add_method("IsPuchicharaUnlocked", |_, this, folder: String| {
            Ok(this.read(|d| d.unlocked_puchicharas.contains(&folder)))
        });
        methods.add_method("UnlockPuchichara", |_, this, folder: String| {
            this.write("UnlockPuchichara", |d| {
                d.unlocked_puchicharas.insert(folder);
            });
            Ok(())
        });
        // The name is not validated (C# does not check it either).
        methods.add_method("ChangePuchichara", |_, this, folder: String| {
            this.write("ChangePuchichara", |d| d.puchichara = folder);
            Ok(())
        });
    }
}

/// `GetSaveFile(player)`: the handle of a 0-based player slot, nil (with the C# error) when out of range.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let c = ctx.clone();
    let writable = ctx.writable();
    let get_save_file = lua.create_function(move |lua, player: i64| {
        if player < 0 || player >= MAX_PLAYERS as i64 {
            c.pop_error(format!(
                "Invalid player index in lua module, expected [0,{}]",
                MAX_PLAYERS - 1
            ));
            return Ok(Value::Nil);
        }
        Ok(Value::UserData(lua.create_userdata(LuaSaveFile::new(
            &c,
            player as usize,
            writable,
        ))?))
    })?;
    lua.globals().set("GetSaveFile", get_save_file)
}
