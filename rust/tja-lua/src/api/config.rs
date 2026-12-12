//! CONFIG (`LuaConfigIniFunc` / `LuaROConfigIniFunc`): the game configuration as the skins see it.
//!
//! The values live in [`ConfigStore`], one process-wide store (the host reads/writes it and can see
//! which members changed through [`ConfigStore::drain_changes`]). Defaults are C# `CConfigIni`'s
//! constructor values (src/Common/CConfigIni.cs:831-1073) unless a comment says otherwise.
//!
//! Writes follow the C# source exactly: clamps and enum checks (`LuaConfigIni.cs`), defaults for
//! out-of-range players, and `BlockWrite` + no change in read-only modules (`LuaROConfigIni.cs`).

use std::cell::{Cell, RefCell};

use mlua::{Error, Lua, Result, Table, Value};

use crate::ctx::Ctx;

/// `OpenTaiko.MAX_PLAYERS` (src/Common/OpenTaiko.cs:24).
const MAX_PLAYERS: usize = 5;

// src/Common/CConfigIni.cs:69-72
const MINIMUM_SONG_SPEED: i32 = 2;
const MAXIMUM_SONG_SPEED: i32 = 200;
const MINIMUM_SCROLL_SPEED: i32 = 0;
const MAXIMUM_SCROLL_SPEED: i32 = 99;

// src/Common/CConfigIni.cs:281-285, 360-363
const SONG_SPEED_NORMAL: i32 = 20;
const SONG_SPEED_SCALE_FROM_ACTUAL: f64 = 20.0;
const SCROLL_SPEED_NORMAL: i32 = 9;
const SCROLL_SPEED_SCALE_FROM_ACTUAL: f64 = 10.0;

// CSound.MinimumGroupLevel / MaximumGroupLevel (FDK src/03.Sound/CSound.cs:26-27).
const MINIMUM_GROUP_LEVEL: i32 = 0;
const MAXIMUM_GROUP_LEVEL: i32 = 100;
// CSound.DefaultMasterLevel is not in the extracted FDK; the 0.7.0.7 Config.ini ships
// MasterLevel=20 (publish/Config.ini:188) while the other volume defaults below match CSound.
const DEFAULT_MASTER_LEVEL: i32 = 20;
// CSound.DefaultSoundEffectLevel / DefaultVoiceLevel / DefaultSongPreviewLevel /
// DefaultSongPlaybackLevel (FDK src/03.Sound/CSound.cs:29-32).
const DEFAULT_SOUND_EFFECT_LEVEL: i32 = 80;
const DEFAULT_VOICE_LEVEL: i32 = 90;
const DEFAULT_SONG_PREVIEW_LEVEL: i32 = 90;
const DEFAULT_SONG_PLAYBACK_LEVEL: i32 = 90;

// EGameType (src/Common/CConstants.cs:237-240)
const GAME_TYPE_TAIKO: i32 = 0;
const GAME_TYPE_KONGA: i32 = 1;
// Difficulty (src/Common/CConstants.cs:5-14)
const DIFFICULTY_EASY: i32 = 0;
const DIFFICULTY_NORMAL: i32 = 1;
// ESpecialMod (src/Common/CConstants.cs:23-29)
const SPECIAL_MOD_AUTO: i32 = 1;

/// One recorded write, in order. `member` is the C#/Lua member name (`SongSpeed`, `SetScrollSpeed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigChange {
    pub member: &'static str,
    pub revision: u64,
}

/// The process-wide configuration (the parts of `CConfigIni` the Lua API exposes).
///
/// Every setter mirrors the C# clamp/range rule, records a [`ConfigChange`] and bumps
/// [`ConfigStore::revision`] when the value actually changes. The host seeds it with the player's
/// saved settings and persists whatever [`ConfigStore::drain_changes`] reports.
pub struct ConfigStore {
    config_is_new: Cell<bool>,
    language: RefCell<String>,
    player_count: Cell<i32>,
    ai_battle_mode: Cell<bool>,
    ai_level: Cell<i32>,
    training_mode: Cell<bool>,
    modern_scoring: Cell<bool>,
    legacy_scoring: Cell<i32>,
    ignore_song_unlockables: Cell<bool>,
    allow_lua_networking: Cell<bool>,
    show_puchi_chara: Cell<bool>,
    song_speed: Cell<i32>,
    master_volume: Cell<i32>,
    sound_effect_volume: Cell<i32>,
    voice_volume: Cell<i32>,
    song_volume: Cell<i32>,
    preview_volume: Cell<i32>,
    game_type: [Cell<i32>; MAX_PLAYERS],
    default_course: Cell<i32>,
    scroll_speed: [Cell<i32>; MAX_PLAYERS],
    timing_zone: [Cell<i32>; MAX_PLAYERS],
    auto_play: [Cell<bool>; MAX_PLAYERS],
    /// `OpenTaiko.bReplayMode` (src/Common/OpenTaiko.cs:110): makes `GetAutoStatus` true too.
    replay_mode: [Cell<bool>; MAX_PLAYERS],
    special_mod: [Cell<i32>; MAX_PLAYERS],
    random_mod: [Cell<i32>; MAX_PLAYERS],
    fun_mod: [Cell<i32>; MAX_PLAYERS],
    stealth_mod: [Cell<i32>; MAX_PLAYERS],
    justice_mod: [Cell<i32>; MAX_PLAYERS],
    revision: Cell<u64>,
    changes: RefCell<Vec<ConfigChange>>,
}

crate::single_thread!(ConfigStore);

impl Default for ConfigStore {
    fn default() -> ConfigStore {
        ConfigStore {
            // OpenTaiko.ConfigIsNew (src/Common/OpenTaiko.cs:429, set at :611 when Config.ini is absent)
            config_is_new: Cell::new(false),
            language: RefCell::new("en".to_string()), // CConfigIni.cs:864
            player_count: Cell::new(1),               // CConfigIni.cs:1048
            ai_battle_mode: Cell::new(false),         // CConfigIni.cs:858
            ai_level: Cell::new(1),                   // CConfigIni.cs:857
            training_mode: Cell::new(false),          // bTokkunMode, CConfigIni.cs:472
            modern_scoring: Cell::new(true),          // ShinuchiMode, CConfigIni.cs:1049
            legacy_scoring: Cell::new(2),             // nScoreMode, CConfigIni.cs:1016
            ignore_song_unlockables: Cell::new(false), // CConfigIni.cs:834
            allow_lua_networking: Cell::new(false),   // CConfigIni.cs:1059
            show_puchi_chara: Cell::new(true),        // CConfigIni.cs:1033
            song_speed: Cell::new(SONG_SPEED_NORMAL), // CConfigIni.cs:912
            master_volume: Cell::new(DEFAULT_MASTER_LEVEL),
            sound_effect_volume: Cell::new(DEFAULT_SOUND_EFFECT_LEVEL),
            voice_volume: Cell::new(DEFAULT_VOICE_LEVEL),
            song_volume: Cell::new(DEFAULT_SONG_PLAYBACK_LEVEL),
            preview_volume: Cell::new(DEFAULT_SONG_PREVIEW_LEVEL),
            game_type: std::array::from_fn(|_| Cell::new(GAME_TYPE_TAIKO)), // CConfigIni.cs:895-897
            default_course: Cell::new(DIFFICULTY_NORMAL),                   // CConfigIni.cs:1017
            scroll_speed: std::array::from_fn(|_| Cell::new(SCROLL_SPEED_NORMAL)), // CConfigIni.cs:893
            timing_zone: std::array::from_fn(|_| Cell::new(2)), // CConfigIni.cs:894
            auto_play: std::array::from_fn(|_| Cell::new(false)), // CConfigIni.cs:917-920
            replay_mode: std::array::from_fn(|_| Cell::new(false)),
            special_mod: std::array::from_fn(|_| Cell::new(0)), // ESpecialMod.None
            random_mod: std::array::from_fn(|_| Cell::new(0)), // ERandomMode.Off, CConfigIni.cs:891-910
            fun_mod: std::array::from_fn(|_| Cell::new(0)), // EFunMods.None, CConfigIni.cs:898-899
            stealth_mod: std::array::from_fn(|_| Cell::new(0)), // EStealthMode.Off, CConfigIni.cs:1035-1038
            justice_mod: std::array::from_fn(|_| Cell::new(0)), // bJust, CConfigIni.cs:473
            revision: Cell::new(0),
            changes: RefCell::new(Vec::new()),
        }
    }
}

fn clamp(value: i64, min: i32, max: i32) -> i32 {
    value.clamp(i64::from(min), i64::from(max)) as i32
}

impl ConfigStore {
    fn changed(&self, member: &'static str, before: i64, after: i64) {
        if before == after {
            return;
        }
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        self.changes
            .borrow_mut()
            .push(ConfigChange { member, revision });
    }

    /// Monotonic counter of value changes (one per changed member write).
    pub fn revision(&self) -> u64 {
        self.revision.get()
    }

    /// Takes the writes recorded since the last call (oldest first).
    pub fn drain_changes(&self) -> Vec<ConfigChange> {
        std::mem::take(&mut *self.changes.borrow_mut())
    }

    // ---- host-facing values the Lua API only reads -------------------------------------------

    pub fn config_is_new(&self) -> bool {
        self.config_is_new.get()
    }
    pub fn set_config_is_new(&self, value: bool) {
        self.config_is_new.set(value);
    }
    pub fn language(&self) -> String {
        self.language.borrow().clone()
    }
    pub fn set_language(&self, value: impl Into<String>) {
        let value = value.into();
        let mut language = self.language.borrow_mut();
        if *language == value {
            return;
        }
        *language = value;
        drop(language);
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        self.changes.borrow_mut().push(ConfigChange {
            member: "Language",
            revision,
        });
    }
    pub fn ignore_song_unlockables(&self) -> bool {
        self.ignore_song_unlockables.get()
    }
    pub fn set_ignore_song_unlockables(&self, value: bool) {
        self.ignore_song_unlockables.set(value);
    }
    pub fn allow_lua_networking(&self) -> bool {
        self.allow_lua_networking.get()
    }
    pub fn set_allow_lua_networking(&self, value: bool) {
        self.allow_lua_networking.set(value);
    }
    pub fn show_puchi_chara(&self) -> bool {
        self.show_puchi_chara.get()
    }
    pub fn set_show_puchi_chara(&self, value: bool) {
        self.show_puchi_chara.set(value);
    }
    /// `OpenTaiko.bReplayMode[player]` (replay playback counts as auto in `GetAutoStatus`).
    pub fn replay_mode(&self, player: usize) -> bool {
        self.replay_mode.get(player).is_some_and(Cell::get)
    }
    pub fn set_replay_mode(&self, player: usize, value: bool) {
        if let Some(cell) = self.replay_mode.get(player) {
            cell.set(value);
        }
    }

    // ---- general ------------------------------------------------------------------------------

    /// `nPlayerCount`: 2 while AI battle mode is on (`CConfigIni.cs:378-387`).
    pub fn player_count(&self) -> i32 {
        if self.ai_battle_mode.get() {
            2
        } else {
            self.player_count.get()
        }
    }
    /// The setter ignores values outside 1..5 (`LuaConfigIni.cs:12-16`).
    pub fn set_player_count(&self, value: i64) {
        if value > 0 && value <= MAX_PLAYERS as i64 {
            let before = i64::from(self.player_count.get());
            self.player_count.set(value as i32);
            self.changed("PlayerCount", before, value);
        }
    }
    pub fn ai_battle_mode(&self) -> bool {
        self.ai_battle_mode.get()
    }
    pub fn set_ai_battle_mode(&self, value: bool) {
        let before = i64::from(self.ai_battle_mode.replace(value));
        self.changed("IsAIBattleMode", before, value as i64);
    }
    pub fn ai_level(&self) -> i32 {
        self.ai_level.get()
    }
    /// Clamped to 1..10 (`LuaConfigIni.cs:29`).
    pub fn set_ai_level(&self, value: i64) {
        let after = clamp(value, 1, 10);
        let before = i64::from(self.ai_level.replace(after));
        self.changed("AILevel", before, i64::from(after));
    }
    pub fn training_mode(&self) -> bool {
        self.training_mode.get()
    }
    pub fn set_training_mode(&self, value: bool) {
        let before = i64::from(self.training_mode.replace(value));
        self.changed("IsTrainingMode", before, value as i64);
    }
    pub fn modern_scoring(&self) -> bool {
        self.modern_scoring.get()
    }
    pub fn set_modern_scoring(&self, value: bool) {
        let before = i64::from(self.modern_scoring.replace(value));
        self.changed("UseModernScoringMethod", before, value as i64);
    }
    pub fn legacy_scoring(&self) -> i32 {
        self.legacy_scoring.get()
    }
    /// Clamped to 0..3 (`LuaConfigIni.cs:50`).
    pub fn set_legacy_scoring(&self, value: i64) {
        let after = clamp(value, 0, 3);
        let before = i64::from(self.legacy_scoring.replace(after));
        self.changed("UsedLegacyScoringMethod", before, i64::from(after));
    }

    // ---- per-player game setup ----------------------------------------------------------------

    /// Taiko for out-of-range players (`LuaROConfigIni.cs:66-69`).
    pub fn game_type(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.game_type.get(p))
            .map_or(GAME_TYPE_TAIKO, Cell::get)
    }
    /// Ignored unless the value is a defined `EGameType` (`LuaConfigIni.cs:54-57`).
    pub fn set_game_type(&self, player: i64, game_type: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS {
            return;
        }
        let value = game_type as i32;
        if value != GAME_TYPE_TAIKO && value != GAME_TYPE_KONGA {
            return;
        }
        let before = i64::from(self.game_type[p].replace(value));
        self.changed("SetGameType", before, i64::from(value));
    }
    /// Normal for out-of-range players (`LuaROConfigIni.cs:80-83`).
    pub fn default_course(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .filter(|p| *p < MAX_PLAYERS)
            .map_or(DIFFICULTY_NORMAL, |_| self.default_course.get())
    }
    /// Clamped from Easy to `Difficulty.Edit + 1` (the combined Extreme / Extra Extreme display,
    /// `LuaConfigIni.cs:59-63`).
    pub fn set_default_course(&self, player: i64, difficulty: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS {
            return;
        }
        let after = clamp(difficulty, DIFFICULTY_EASY, DIFFICULTY_EASY + 5);
        let before = i64::from(self.default_course.replace(after));
        self.changed("SetDefaultCourse", before, i64::from(after));
    }

    // ---- gameplay mods ------------------------------------------------------------------------

    pub fn song_speed(&self) -> i32 {
        self.song_speed.get()
    }
    /// Clamped to 2..200 (`LuaConfigIni.cs:69-75`).
    pub fn set_song_speed(&self, value: i64) {
        let after = clamp(value, MINIMUM_SONG_SPEED, MAXIMUM_SONG_SPEED);
        let before = i64::from(self.song_speed.replace(after));
        self.changed("SongSpeed", before, i64::from(after));
    }
    /// 9 for out-of-range players (`LuaROConfigIni.cs:132-135`).
    pub fn scroll_speed(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.scroll_speed.get(p))
            .map_or(SCROLL_SPEED_NORMAL, Cell::get)
    }
    /// Clamped to 0..99 (`LuaConfigIni.cs:77-81`).
    pub fn set_scroll_speed(&self, player: i64, speed: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS {
            return;
        }
        let after = clamp(speed, MINIMUM_SCROLL_SPEED, MAXIMUM_SCROLL_SPEED);
        let before = i64::from(self.scroll_speed[p].replace(after));
        self.changed("SetScrollSpeed", before, i64::from(after));
    }
    /// 2 for out-of-range players (`LuaROConfigIni.cs:146-149`).
    pub fn timing_zone(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.timing_zone.get(p))
            .map_or(2, Cell::get)
    }
    /// Clamped to 0..4 (`LuaConfigIni.cs:83-87`).
    pub fn set_timing_zone(&self, player: i64, zone: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS {
            return;
        }
        let after = clamp(zone, 0, 4);
        let before = i64::from(self.timing_zone[p].replace(after));
        self.changed("SetTimingZone", before, i64::from(after));
    }
    /// Auto-play or replay playback (`LuaROConfigIni.cs:152-156`).
    pub fn auto_status(&self, player: i32) -> bool {
        usize::try_from(player)
            .ok()
            .filter(|p| *p < MAX_PLAYERS)
            .is_some_and(|p| self.auto_play[p].get() || self.replay_mode[p].get())
    }
    pub fn set_auto_status(&self, player: i64, is_auto: bool) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if let Some(cell) = self.auto_play.get(p) {
            let before = i64::from(cell.replace(is_auto));
            self.changed("SetAutoStatus", before, is_auto as i64);
        }
    }
    /// Auto (1) while auto-play is on, else the stored special mod; None for out-of-range players
    /// (`LuaROConfigIni.cs:159-163`, `CConfigIni.cs:394-395`).
    pub fn special_mod(&self, player: i32) -> i32 {
        let Some(p) = usize::try_from(player).ok().filter(|p| *p < MAX_PLAYERS) else {
            return 0;
        };
        if self.auto_play[p].get() {
            SPECIAL_MOD_AUTO
        } else {
            self.special_mod[p].get()
        }
    }
    /// Only defined values apply; Auto turns auto-play on, anything else turns it off
    /// (`LuaConfigIni.cs:94-97`, `CConfigIni.cs:397-400`).
    pub fn set_special_mod(&self, player: i64, special_mod: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS || !(0..=4).contains(&special_mod) {
            return;
        }
        let value = special_mod as i32;
        let auto = value == SPECIAL_MOD_AUTO;
        let stored = if auto { 0 } else { value };
        let before = i64::from(self.special_mod[p].replace(stored));
        self.auto_play[p].set(auto);
        self.changed("SetSpecialMod", before, i64::from(stored));
    }
    /// Off (0) for out-of-range players (`LuaROConfigIni.cs:174-177`).
    pub fn random_mod(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.random_mod.get(p))
            .map_or(0, Cell::get)
    }
    pub fn set_random_mod(&self, player: i64, mode: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS || !(0..=4).contains(&mode) {
            return;
        }
        let before = i64::from(self.random_mod[p].replace(mode as i32));
        self.changed("SetRandomMod", before, mode);
    }
    /// None (0) for out-of-range players (`LuaROConfigIni.cs:188-191`).
    pub fn fun_mod(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.fun_mod.get(p))
            .map_or(0, Cell::get)
    }
    pub fn set_fun_mod(&self, player: i64, fun_mod: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS || !(0..=4).contains(&fun_mod) {
            return;
        }
        let before = i64::from(self.fun_mod[p].replace(fun_mod as i32));
        self.changed("SetFunMod", before, fun_mod);
    }
    /// Off (0) for out-of-range players (`LuaROConfigIni.cs:202-205`).
    pub fn stealth_mod(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.stealth_mod.get(p))
            .map_or(0, Cell::get)
    }
    pub fn set_stealth_mod(&self, player: i64, mode: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS || !(0..=4).contains(&mode) {
            return;
        }
        let before = i64::from(self.stealth_mod[p].replace(mode as i32));
        self.changed("SetStealthMod", before, mode);
    }
    /// 0 for out-of-range players (`LuaROConfigIni.cs:214-217`).
    pub fn justice_mod(&self, player: i32) -> i32 {
        usize::try_from(player)
            .ok()
            .and_then(|p| self.justice_mod.get(p))
            .map_or(0, Cell::get)
    }
    /// Clamped to 0..2 (`LuaConfigIni.cs:114-118`).
    pub fn set_justice_mod(&self, player: i64, mode: i64) {
        let Ok(p) = usize::try_from(player) else {
            return;
        };
        if p >= MAX_PLAYERS {
            return;
        }
        let after = clamp(mode, 0, 2);
        let before = i64::from(self.justice_mod[p].replace(after));
        self.changed("SetJusticeMod", before, i64::from(after));
    }

    /// The 7 mod bytes as `ModState` packs them: scroll, stealth, random, song speed, timing zone,
    /// justice, unused, fun (`LuaROConfigIni.cs:220-248`). `BitConverter.ToInt64` is little-endian
    /// on every platform Pocket runs on.
    pub fn mod_flags(&self, player: i32) -> i64 {
        let bytes = [
            self.scroll_speed(player).min(255) as u8,
            self.stealth_mod(player) as u8,
            self.random_mod(player) as u8,
            self.song_speed().min(255) as u8,
            self.timing_zone(player) as u8,
            self.justice_mod(player) as u8,
            0,
            self.fun_mod(player) as u8,
        ];
        i64::from_le_bytes(bytes)
    }
    /// `LuaConfigIni.cs:120-130`: every mod is applied, song speed being the global one. A
    /// non-existent player still changes the song speed, as in C#.
    pub fn set_mod_flags(&self, player: i64, flags: i64) {
        let [scroll, stealth, random, song, timing, justice, _unused, fun] = flags.to_le_bytes();
        self.set_scroll_speed(player, i64::from(scroll));
        self.set_stealth_mod(player, i64::from(stealth));
        self.set_random_mod(player, i64::from(random));
        self.set_song_speed(i64::from(song));
        self.set_timing_zone(player, i64::from(timing));
        self.set_justice_mod(player, i64::from(justice));
        self.set_fun_mod(player, i64::from(fun));
    }

    // ---- volume -------------------------------------------------------------------------------

    pub fn master_volume(&self) -> i32 {
        self.master_volume.get()
    }
    pub fn set_master_volume(&self, value: i64) {
        let after = clamp(value, MINIMUM_GROUP_LEVEL, MAXIMUM_GROUP_LEVEL);
        let before = i64::from(self.master_volume.replace(after));
        self.changed("MasterVolume", before, i64::from(after));
    }
    pub fn sound_effect_volume(&self) -> i32 {
        self.sound_effect_volume.get()
    }
    pub fn set_sound_effect_volume(&self, value: i64) {
        let after = clamp(value, MINIMUM_GROUP_LEVEL, MAXIMUM_GROUP_LEVEL);
        let before = i64::from(self.sound_effect_volume.replace(after));
        self.changed("SoundEffectVolume", before, i64::from(after));
    }
    pub fn voice_volume(&self) -> i32 {
        self.voice_volume.get()
    }
    pub fn set_voice_volume(&self, value: i64) {
        let after = clamp(value, MINIMUM_GROUP_LEVEL, MAXIMUM_GROUP_LEVEL);
        let before = i64::from(self.voice_volume.replace(after));
        self.changed("VoiceVolume", before, i64::from(after));
    }
    pub fn song_volume(&self) -> i32 {
        self.song_volume.get()
    }
    pub fn set_song_volume(&self, value: i64) {
        let after = clamp(value, MINIMUM_GROUP_LEVEL, MAXIMUM_GROUP_LEVEL);
        let before = i64::from(self.song_volume.replace(after));
        self.changed("SongVolume", before, i64::from(after));
    }
    pub fn preview_volume(&self) -> i32 {
        self.preview_volume.get()
    }
    pub fn set_preview_volume(&self, value: i64) {
        let after = clamp(value, MINIMUM_GROUP_LEVEL, MAXIMUM_GROUP_LEVEL);
        let before = i64::from(self.preview_volume.replace(after));
        self.changed("PreviewVolume", before, i64::from(after));
    }
}

// ---- Lua glue ---------------------------------------------------------------------------------

fn int(value: &Value) -> i64 {
    match value {
        Value::Integer(i) => *i,
        Value::Number(n) => *n as i64,
        Value::String(s) => s.to_string_lossy().trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn boolean(value: &Value) -> bool {
    match value {
        Value::Boolean(b) => *b,
        Value::Integer(i) => *i != 0,
        Value::Number(n) => *n != 0.0,
        _ => false,
    }
}

fn float(value: &Value) -> f64 {
    match value {
        Value::Integer(i) => *i as f64,
        Value::Number(n) => *n,
        Value::String(s) => s.to_string_lossy().trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Math.Round (banker's rounding) then `(int)`, as `ISpeedFunc.FromActual` does.
fn round_to_int(value: f64) -> i32 {
    value.round_ties_even() as i32
}

fn speed_table(
    lua: &Lua,
    normal: i32,
    scale: f64,
    to_actual: fn(f64) -> f64,
    from_actual: fn(f64) -> f64,
) -> Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("Normal", normal)?;
    table.raw_set("ScaleFromActual", scale)?;
    table.raw_set(
        "ToActual",
        lua.create_function(move |_, (_this, value): (Value, Value)| Ok(to_actual(float(&value))))?,
    )?;
    table.raw_set(
        "dbFromActual",
        lua.create_function(move |_, (_this, value): (Value, Value)| {
            Ok(from_actual(float(&value)))
        })?,
    )?;
    table.raw_set(
        "FromActual",
        lua.create_function(move |_, (_this, value): (Value, Value)| {
            Ok(round_to_int(from_actual(float(&value))))
        })?,
    )?;
    Ok(table)
}

fn song_speed_to_actual(value: f64) -> f64 {
    // CConfigIni.SongSpeedToActual: nSongSpeed / 20.0 (CConfigIni.cs:284)
    value / SONG_SPEED_SCALE_FROM_ACTUAL
}

fn song_speed_from_actual(value: f64) -> f64 {
    // CConfigIni.SongSpeedFromActual: 20.0 * actual (CConfigIni.cs:285)
    SONG_SPEED_SCALE_FROM_ACTUAL * value
}

fn scroll_speed_to_actual(value: f64) -> f64 {
    // CConfigIni.ScrollSpeedToActual: (nScrollSpeed + 1) / 10.0 (CConfigIni.cs:362)
    (value + 1.0) / SCROLL_SPEED_SCALE_FROM_ACTUAL
}

fn scroll_speed_from_actual(value: f64) -> f64 {
    // CConfigIni.ScrollSpeedFromActual: 10 * actual - 1 (CConfigIni.cs:363)
    SCROLL_SPEED_SCALE_FROM_ACTUAL * value - 1.0
}

fn constants(lua: &Lua, pairs: &[(&str, i32)]) -> Result<Table> {
    let table = lua.create_table()?;
    for (name, value) in pairs {
        table.raw_set(*name, *value)?;
    }
    Ok(table)
}

/// Registers `CONFIG` (`LuaConfigIniFunc` when the module is writable, `LuaROConfigIniFunc`
/// otherwise).
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;
    // Methods and constant tables are resolved by `__index`, so the table itself stays empty and
    // every write goes through `__newindex` (writable property, read-only property or unknown).
    let methods = lua.create_table()?;
    let constants_table = lua.create_table()?;

    macro_rules! get_player {
        ($name:literal, $method:ident) => {{
            let c = ctx.clone();
            let f = lua.create_function(move |_lua, (_this, player): (Value, Value)| {
                Ok(c.world()
                    .state::<ConfigStore>()
                    .$method(int(&player) as i32))
            })?;
            methods.raw_set($name, f)?;
        }};
    }
    macro_rules! set_player {
        ($name:literal, $member:literal, $method:ident, $conv:ident) => {{
            let c = ctx.clone();
            let writable = ctx.writable();
            let f =
                lua.create_function(move |_lua, (_this, player, value): (Value, Value, Value)| {
                    if !writable {
                        c.block_write(concat!("CONFIG.", $member));
                    } else {
                        c.world()
                            .state::<ConfigStore>()
                            .$method(int(&player), $conv(&value));
                    }
                    Ok(())
                })?;
            methods.raw_set($name, f)?;
        }};
    }

    get_player!("GetGameType", game_type);
    set_player!("SetGameType", "SetGameType", set_game_type, int);
    get_player!("GetDefaultCourse", default_course);
    set_player!(
        "SetDefaultCourse",
        "SetDefaultCourse",
        set_default_course,
        int
    );
    get_player!("GetScrollSpeed", scroll_speed);
    set_player!("SetScrollSpeed", "SetScrollSpeed", set_scroll_speed, int);
    get_player!("GetTimingZone", timing_zone);
    set_player!("SetTimingZone", "SetTimingZone", set_timing_zone, int);
    get_player!("GetAutoStatus", auto_status);
    set_player!("SetAutoStatus", "SetAutoStatus", set_auto_status, boolean);
    get_player!("GetSpecialMod", special_mod);
    set_player!("SetSpecialMod", "SetSpecialMod", set_special_mod, int);
    get_player!("GetRandomMod", random_mod);
    set_player!("SetRandomMod", "SetRandomMod", set_random_mod, int);
    get_player!("GetFunMod", fun_mod);
    set_player!("SetFunMod", "SetFunMod", set_fun_mod, int);
    get_player!("GetStealthMod", stealth_mod);
    set_player!("SetStealthMod", "SetStealthMod", set_stealth_mod, int);
    get_player!("GetJusticeMod", justice_mod);
    set_player!("SetJusticeMod", "SetJusticeMod", set_justice_mod, int);
    get_player!("GetModFlags", mod_flags);
    set_player!("SetModFlags", "SetModFlags", set_mod_flags, int);

    // ModState round trips (LuaROConfigIni.cs:220-238). The state is plain data, as it is in C#.
    methods.raw_set(
        "ModFlagsToState",
        lua.create_function(move |lua, (_this, flags): (Value, Value)| {
            let flags = int(&flags);
            let state = lua.create_table()?;
            state.raw_set("Flags", flags)?;
            state.raw_set("ScrollSpeed", flags & 0xff)?;
            state.raw_set("StealthMod", (flags >> 8) & 0xff)?;
            state.raw_set("RandomMod", (flags >> 16) & 0xff)?;
            state.raw_set("SongSpeed", (flags >> 24) & 0xff)?;
            state.raw_set("TimingZone", (flags >> 32) & 0xff)?;
            state.raw_set("JusticeMod", (flags >> 40) & 0xff)?;
            state.raw_set("FunMod", (flags >> 56) & 0xff)?;
            Ok(state)
        })?,
    )?;
    methods.raw_set(
        "ModFlagsFromState",
        lua.create_function(move |_, (_this, state): (Value, Table)| {
            let byte = |name: &str| -> Option<u8> {
                state
                    .raw_get::<Option<i64>>(name)
                    .ok()
                    .flatten()
                    .map(|value| value as u8)
            };
            // `state.Flags` is the packed value; `ModFlagsToState` also fills the byte fields.
            // Prefer the bytes when present so a state edited field-by-field round-trips.
            let fields = [
                byte("ScrollSpeed"),
                byte("StealthMod"),
                byte("RandomMod"),
                byte("SongSpeed"),
                byte("TimingZone"),
                byte("JusticeMod"),
                byte("FunMod"),
            ];
            if fields.iter().all(Option::is_none) {
                return Ok(state
                    .raw_get::<Option<i64>>("Flags")
                    .ok()
                    .flatten()
                    .unwrap_or(0));
            }
            let [scroll, stealth, random, song, timing, justice, fun] = fields;
            let flags = [
                scroll.unwrap_or(0),
                stealth.unwrap_or(0),
                random.unwrap_or(0),
                song.unwrap_or(0),
                timing.unwrap_or(0),
                justice.unwrap_or(0),
                0,
                fun.unwrap_or(0),
            ];
            Ok(i64::from_le_bytes(flags))
        })?,
    )?;

    // ---- constant tables (LuaROConfigIni.cs:49-238) ----
    constants_table.raw_set(
        "LEGACY_SCORING",
        constants(
            lua,
            &[("Gen1Oni", 0), ("Gen1_2", 1), ("Gen2", 1), ("Gen3", 2)],
        )?,
    )?;
    constants_table.raw_set(
        "GAMETYPE",
        constants(
            lua,
            &[("Taiko", GAME_TYPE_TAIKO), ("Konga", GAME_TYPE_KONGA)],
        )?,
    )?;
    constants_table.raw_set(
        "DEFAULT_COURSE",
        constants(
            lua,
            &[
                ("Easy", DIFFICULTY_EASY),
                ("Normal", DIFFICULTY_NORMAL),
                ("Hard", 2),
                ("Oni", 3),
                ("Edit", 4),
            ],
        )?,
    )?;
    constants_table.raw_set(
        "SONGSPEED",
        speed_table(
            lua,
            SONG_SPEED_NORMAL,
            SONG_SPEED_SCALE_FROM_ACTUAL,
            song_speed_to_actual,
            song_speed_from_actual,
        )?,
    )?;
    constants_table.raw_set(
        "SCROLLSPEED",
        speed_table(
            lua,
            SCROLL_SPEED_NORMAL,
            SCROLL_SPEED_SCALE_FROM_ACTUAL,
            scroll_speed_to_actual,
            scroll_speed_from_actual,
        )?,
    )?;
    // TIMINGZONE is the offset from Normal, not the 0..4 value Get/SetTimingZone use
    // (LuaROConfigIni.cs:138-144).
    constants_table.raw_set(
        "TIMINGZONE",
        constants(
            lua,
            &[
                ("Loose", -2),
                ("Lenient", -1),
                ("Normal", 0),
                ("Strict", 1),
                ("Rigorous", 2),
            ],
        )?,
    )?;
    // ERandomMode / EFunMods / EStealthMode (CConstants.cs:221-235, 299-305)
    constants_table.raw_set(
        "RANDOM",
        constants(
            lua,
            &[
                ("Off", 0),
                ("Random", 1),
                ("Mirror", 2),
                ("SuperRandom", 3),
                ("MirrorRandom", 4),
            ],
        )?,
    )?;
    constants_table.raw_set(
        "FUN",
        constants(
            lua,
            &[
                ("None", 0),
                ("Avalanche", 1),
                ("Minesweeper", 2),
                ("DynamicBeat", 3),
                ("Total", 4),
            ],
        )?,
    )?;
    constants_table.raw_set(
        "STEALTH",
        constants(
            lua,
            &[
                ("Off", 0),
                ("Doron", 1),
                ("Stealth", 2),
                ("Hidden", 3),
                ("Flashlight", 4),
            ],
        )?,
    )?;
    constants_table.raw_set(
        "JUSTICE",
        constants(lua, &[("None", 0), ("Just", 1), ("Safe", 2)])?,
    )?;

    // ---- property access ----
    let writable = ctx.writable();
    let c = ctx.clone();
    let properties = lua.create_table()?;
    properties.raw_set(
        "__index",
        lua.create_function(move |lua, (_, key): (Value, String)| {
            let store = c.world().state::<ConfigStore>();
            Ok(match key.as_str() {
                "ConfigIsNew" => Value::Boolean(store.config_is_new()),
                "Language" => Value::String(lua.create_string(store.language())?),
                "PlayerCount" => Value::Integer(i64::from(store.player_count())),
                "IsAIBattleMode" => Value::Boolean(store.ai_battle_mode()),
                "AILevel" => Value::Integer(i64::from(store.ai_level())),
                "IsTrainingMode" => Value::Boolean(store.training_mode()),
                "UseModernScoringMethod" => Value::Boolean(store.modern_scoring()),
                "UsedLegacyScoringMethod" => Value::Integer(i64::from(store.legacy_scoring())),
                "AreSongUnlockablesDisabled" => Value::Boolean(store.ignore_song_unlockables()),
                "AreLuaNetworkingConnectionsAllowed" => {
                    Value::Boolean(store.allow_lua_networking())
                }
                "ShowPuchiChara" => Value::Boolean(store.show_puchi_chara()),
                "SongSpeed" => Value::Integer(i64::from(store.song_speed())),
                "MasterVolume" => Value::Integer(i64::from(store.master_volume())),
                "SoundEffectVolume" => Value::Integer(i64::from(store.sound_effect_volume())),
                "VoiceVolume" => Value::Integer(i64::from(store.voice_volume())),
                "SongVolume" => Value::Integer(i64::from(store.song_volume())),
                "PreviewVolume" => Value::Integer(i64::from(store.preview_volume())),
                name => match methods.raw_get::<Option<Value>>(name)? {
                    Some(value) => value,
                    None => constants_table
                        .raw_get::<Option<Value>>(name)?
                        .unwrap_or(Value::Nil),
                },
            })
        })?,
    )?;

    let c = ctx.clone();
    properties.raw_set(
        "__newindex",
        lua.create_function(move |_, (_, key, value): (Value, String, Value)| {
            let store = c.world().state::<ConfigStore>();
            let writable_property = matches!(
                key.as_str(),
                "PlayerCount"
                    | "IsAIBattleMode"
                    | "AILevel"
                    | "IsTrainingMode"
                    | "UseModernScoringMethod"
                    | "UsedLegacyScoringMethod"
                    | "SongSpeed"
                    | "MasterVolume"
                    | "SoundEffectVolume"
                    | "VoiceVolume"
                    | "SongVolume"
                    | "PreviewVolume"
            );
            if writable_property {
                if !writable {
                    // LuaROConfigIniFunc.BlockWrite (LuaROConfigIni.cs:7-9).
                    c.block_write(&format!("CONFIG.{key}"));
                    return Ok(());
                }
                match key.as_str() {
                    "PlayerCount" => store.set_player_count(int(&value)),
                    "IsAIBattleMode" => store.set_ai_battle_mode(boolean(&value)),
                    "AILevel" => store.set_ai_level(int(&value)),
                    "IsTrainingMode" => store.set_training_mode(boolean(&value)),
                    "UseModernScoringMethod" => store.set_modern_scoring(boolean(&value)),
                    "UsedLegacyScoringMethod" => store.set_legacy_scoring(int(&value)),
                    "SongSpeed" => store.set_song_speed(int(&value)),
                    "MasterVolume" => store.set_master_volume(int(&value)),
                    "SoundEffectVolume" => store.set_sound_effect_volume(int(&value)),
                    "VoiceVolume" => store.set_voice_volume(int(&value)),
                    "SongVolume" => store.set_song_volume(int(&value)),
                    "PreviewVolume" => store.set_preview_volume(int(&value)),
                    _ => unreachable!(),
                }
                return Ok(());
            }
            // A getter-only property raises in NLua too (no setter on the C# side).
            if matches!(
                key.as_str(),
                "ConfigIsNew"
                    | "Language"
                    | "AreSongUnlockablesDisabled"
                    | "AreLuaNetworkingConnectionsAllowed"
                    | "ShowPuchiChara"
            ) {
                return Err(Error::RuntimeError(format!(
                    "property '{key}' is read only"
                )));
            }
            Err(Error::RuntimeError(format!("CONFIG has no member '{key}'")))
        })?,
    )?;
    table.set_metatable(Some(properties))?;
    lua.globals().set("CONFIG", table)
}

/// Every C# member is implemented; kept for the crate-wide unsupported listing contract.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}
