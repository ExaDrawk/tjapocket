//! THEME (`LuaThemeFunc`): skin resolution, `ThemeSettings.json` definitions + values, skin-scoped
//! locale strings, notes/judges packs.
//!
//! C# source: src/Lua/Classes/LuaTheme.cs (the Lua surface), src/Databases/DBThemeSettings.cs
//! (definitions/values), src/Common/CSkinLocaleManager.cs (locale fallback), src/Common/CNotesSkins.cs
//! (pack files).
//!
//! PC-only UI is disabled at the API: the shortcut-list key (`songselect_key_help`) reads back as `""`,
//! so `Modules/Lib/Shortcuts.lua` never shows a keyboard helper line or opens its panel (user decision;
//! the skin Lua stays untouched). Every other `key` setting returns its skin default, as C#
//! `DBThemeSettings.GetSetting` does, so the skin's shortcuts (favorite on LeftControl, favorites
//! folder on F2) keep working with a keyboard.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, Result, Value};
use serde_json::Value as Json;

use crate::ctx::Ctx;

/// A language's merged `Entries` (locale id → text).
type LocaleEntries = Rc<HashMap<String, String>>;

/// One row of `ThemeSettings.json` (`CThemeSettingDef`, src/Common/CThemeSettingDef.cs:8-72).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeDefinition {
    pub id: String,
    /// "bool", "int", "double", "string", "enum" or "key".
    pub kind: String,
    /// "global" or "save".
    pub scope: String,
    /// The default value serialized as a string.
    pub default: String,
    /// `session`: in memory only, never written to ThemeSettings.db3.
    pub session: bool,
    /// `hidden`: not listed in the settings menu.
    pub hidden: bool,
}

impl ThemeDefinition {
    pub fn is_save_scoped(&self) -> bool {
        self.scope.eq_ignore_ascii_case("save")
    }
}

/// A theme-setting write, for the host to persist (in order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChange {
    pub id: String,
    /// `None` for a global setting, the player's SaveId for a save-scoped one.
    pub save_id: Option<i64>,
    pub value: String,
    pub revision: u64,
}

/// One notes/judges pack of `Graphics/5_Game/<category>/<n>/` (`CNotesSkins.Pack`).
#[derive(Debug, Clone)]
pub struct NotesPack {
    /// The subfolder name ("1", "2", ...).
    pub folder: String,
    /// Relative to `Graphics/`, with a trailing slash.
    pub rel_dir: String,
    /// `Definition.json`'s `JudgeFrames` (5 when absent or unreadable).
    pub judge_frames: i32,
}

#[derive(Debug, Default)]
struct NotesPacks {
    taiko: Vec<NotesPack>,
    bongo: Vec<NotesPack>,
    judges: Vec<NotesPack>,
}

/// Process-wide theme state: definitions, stored values, per-player save ids and caches.
pub struct ThemeState {
    loaded: Cell<bool>,
    definitions: RefCell<Vec<ThemeDefinition>>,
    /// Global values, including the engine's own raw keys (`@notes_skin_taiko`, ...).
    global: RefCell<HashMap<String, String>>,
    /// Save-scoped values keyed by `(setting id, SaveId)`.
    save: RefCell<HashMap<(String, i64), String>>,
    /// Session values (global or save-scoped, in memory for this run only).
    session: RefCell<HashMap<String, String>>,
    session_save: RefCell<HashMap<(String, i64), String>>,
    /// `SaveFileInstances[player].data.SaveId`, 0 when there is no save.
    save_ids: [Cell<i64>; 5],
    revision: Cell<u64>,
    changes: RefCell<Vec<ThemeChange>>,
    locales: RefCell<HashMap<String, Option<LocaleEntries>>>,
    default_locale: RefCell<Option<String>>,
    packs: RefCell<Option<Rc<NotesPacks>>>,
}

crate::single_thread!(ThemeState);

impl Default for ThemeState {
    fn default() -> ThemeState {
        ThemeState {
            loaded: Cell::new(false),
            definitions: RefCell::new(Vec::new()),
            global: RefCell::new(HashMap::new()),
            save: RefCell::new(HashMap::new()),
            session: RefCell::new(HashMap::new()),
            session_save: RefCell::new(HashMap::new()),
            save_ids: std::array::from_fn(|_| Cell::new(0)),
            revision: Cell::new(0),
            changes: RefCell::new(Vec::new()),
            locales: RefCell::new(HashMap::new()),
            default_locale: RefCell::new(None),
            packs: RefCell::new(None),
        }
    }
}

impl ThemeState {
    /// Reads `ThemeSettings.json` once. Called by [`install`]; the host may also call it right
    /// after creating the world so values are available before the first module.
    pub fn ensure_loaded(&self, skin: &Path) {
        if self.loaded.replace(true) {
            return;
        }
        let Some(file) = read_json(&skin.join("ThemeSettings.json")) else {
            return;
        };
        // Either a plain array of definitions or { "sections": ..., "settings": [...] }.
        let rows = if file.is_array() {
            file.as_array().cloned().unwrap_or_default()
        } else {
            file.get("settings")
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let definitions = rows.iter().filter_map(parse_definition).collect();
        *self.definitions.borrow_mut() = definitions;
    }

    /// The loaded definitions, in file order.
    pub fn definitions(&self) -> Vec<ThemeDefinition> {
        self.definitions.borrow().clone()
    }

    pub fn definition_count(&self) -> usize {
        self.definitions.borrow().len()
    }

    /// `LuaTheme.GetDefinitionId` (LuaTheme.cs:92-96).
    pub fn definition_id(&self, index: i64) -> String {
        self.definition_at(index).map(|d| d.id).unwrap_or_default()
    }

    /// `LuaTheme.GetDefinitionScope` (LuaTheme.cs:99-103).
    pub fn definition_scope(&self, index: i64) -> String {
        self.definition_at(index)
            .map(|d| d.scope)
            .unwrap_or_default()
    }

    /// `LuaTheme.GetDefinitionType` (LuaTheme.cs:106-110).
    pub fn definition_type(&self, index: i64) -> String {
        self.definition_at(index)
            .map(|d| d.kind)
            .unwrap_or_default()
    }

    fn definition_at(&self, index: i64) -> Option<ThemeDefinition> {
        let index = usize::try_from(index).ok()?;
        self.definitions.borrow().get(index).cloned()
    }

    fn definition(&self, id: &str) -> Option<ThemeDefinition> {
        self.definitions
            .borrow()
            .iter()
            .find(|d| d.id == id)
            .cloned()
    }

    /// `DBThemeSettings.GetSetting` (DBThemeSettings.cs:85-95) + the PC-UI rule for the shortcut list.
    pub fn get(&self, id: &str) -> String {
        let Some(def) = self.definition(id) else {
            return String::new();
        };
        let stored = if def.session {
            self.session.borrow().get(id).cloned()
        } else {
            self.global.borrow().get(id).cloned()
        };
        if hides_pc_shortcut_display(&def, stored.as_deref()) {
            return String::new();
        }
        stored.unwrap_or(def.default)
    }

    /// `DBThemeSettings.GetSettingForSave` (DBThemeSettings.cs:102-113) + the shortcut-list rule.
    pub fn get_for_player(&self, id: &str, player: i64) -> String {
        let Some(def) = self.definition(id) else {
            return String::new();
        };
        let save_id = self.save_id_for(player);
        let key = (id.to_string(), save_id);
        let stored = if def.session {
            self.session_save.borrow().get(&key).cloned()
        } else {
            self.save.borrow().get(&key).cloned()
        };
        if hides_pc_shortcut_display(&def, stored.as_deref()) {
            return String::new();
        }
        stored.unwrap_or(def.default)
    }

    /// `LuaTheme.SetThemeSetting` (LuaTheme.cs:36-42): false for an unknown id.
    pub fn set(&self, id: &str, value: &str) -> bool {
        let Some(def) = self.definition(id) else {
            return false;
        };
        if def.session {
            self.session
                .borrow_mut()
                .insert(id.to_string(), value.to_string());
        } else {
            self.global
                .borrow_mut()
                .insert(id.to_string(), value.to_string());
        }
        self.record(id, None, value);
        true
    }

    /// `LuaTheme.SetThemeSettingForPlayer` (LuaTheme.cs:45-53): false for an unknown id.
    pub fn set_for_player(&self, id: &str, player: i64, value: &str) -> bool {
        if self.definition(id).is_none() {
            return false;
        }
        let save_id = self.save_id_for(player);
        let key = (id.to_string(), save_id);
        self.save
            .borrow_mut()
            .insert(key.clone(), value.to_string());
        self.record(id, Some(save_id), value);
        true
    }

    fn record(&self, id: &str, save_id: Option<i64>, value: &str) {
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        self.changes.borrow_mut().push(ThemeChange {
            id: id.to_string(),
            save_id,
            value: value.to_string(),
            revision,
        });
    }

    /// Monotonic counter of writes made through the Lua API.
    pub fn revision(&self) -> u64 {
        self.revision.get()
    }

    /// Takes the writes made since the last call (oldest first).
    pub fn drain_changes(&self) -> Vec<ThemeChange> {
        std::mem::take(&mut *self.changes.borrow_mut())
    }

    /// Seeds a stored global value (ThemeSettings.db3) without recording a Lua write.
    pub fn seed_global(&self, id: &str, value: &str) {
        self.global
            .borrow_mut()
            .insert(id.to_string(), value.to_string());
    }

    /// Seeds a stored save-scoped value without recording a Lua write.
    pub fn seed_save(&self, id: &str, save_id: i64, value: &str) {
        self.save
            .borrow_mut()
            .insert((id.to_string(), save_id), value.to_string());
    }

    /// An engine-owned key no definition declares (`DBThemeSettings.GetRaw`), e.g. a notes pack.
    pub fn raw(&self, id: &str) -> Option<String> {
        self.global.borrow().get(id).cloned()
    }

    /// `SaveFileInstances[player].data.SaveId`, clamped to a real player slot.
    pub fn save_id(&self, player: usize) -> i64 {
        self.save_ids.get(player).map_or(0, Cell::get)
    }

    pub fn set_save_id(&self, player: usize, save_id: i64) {
        if let Some(cell) = self.save_ids.get(player) {
            cell.set(save_id);
        }
    }

    fn save_id_for(&self, player: i64) -> i64 {
        // Math.Max(0, Math.Min(player, SaveFileInstances.Length - 1)) (LuaTheme.cs:27)
        self.save_id(player.clamp(0, 4) as usize)
    }

    // ---- skin locale (CSkinLocaleManager.cs:31-95) -------------------------------------------

    /// `CSkinLocaleManager.GetString`: current language, then the skin's `DefaultLocale`
    /// (`SkinConfig.ini`, "en" when absent), else `[LOCALE NOT FOUND: key]`.
    pub fn skin_string(&self, skin: &Path, lang: &str, key: &str) -> String {
        if let Some(value) = self.locale(skin, lang).and_then(|e| e.get(key).cloned()) {
            return value;
        }
        let default = self.default_locale(skin);
        if !lang.eq_ignore_ascii_case(&default) {
            if let Some(value) = self
                .locale(skin, &default)
                .and_then(|e| e.get(key).cloned())
            {
                return value;
            }
        }
        format!("[LOCALE NOT FOUND: {key}]")
    }

    fn locale(&self, skin: &Path, lang: &str) -> Option<LocaleEntries> {
        if let Some(cached) = self.locales.borrow().get(lang) {
            return cached.clone();
        }
        let loaded = load_locale(skin, lang).map(Rc::new);
        self.locales
            .borrow_mut()
            .insert(lang.to_string(), loaded.clone());
        loaded
    }

    fn default_locale(&self, skin: &Path) -> String {
        if let Some(cached) = self.default_locale.borrow().clone() {
            return cached;
        }
        let value = tja_skin::SkinConfig::load(skin)
            .ok()
            .and_then(|config| config.get("DefaultLocale").map(str::to_owned))
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "en".to_string()); // CSkinLocaleManager.cs:23
        *self.default_locale.borrow_mut() = Some(value.clone());
        value
    }

    // ---- notes/judges packs (CNotesSkins.cs) ---------------------------------------------------

    fn packs(&self, skin: &Path) -> Rc<NotesPacks> {
        if let Some(cached) = self.packs.borrow().clone() {
            return cached;
        }
        let scanned = Rc::new(scan_packs(skin));
        *self.packs.borrow_mut() = Some(scanned.clone());
        scanned
    }

    /// `CNotesSkins.File_` (CNotesSkins.cs:85-92), through `LuaTheme.GetNotesSkinFile`.
    pub fn notes_skin_file(&self, skin: &Path, kind: &str, file: &str) -> String {
        let packs = self.packs(skin);
        let (pack_list, setting): (&[NotesPack], &str) = match kind.to_ascii_lowercase().as_str() {
            "bongo" => (&packs.bongo, "@notes_skin_bongo"),
            "judges" => (&packs.judges, "@judges_skin"),
            _ => (&packs.taiko, "@notes_skin_taiko"),
        };
        self.selected_pack(pack_list, setting)
            .and_then(|pack| first_existing(skin, [pack, pack_list.first()?], file))
            .unwrap_or_default()
    }

    /// `CNotesSkins.JudgeFrames` (CNotesSkins.cs:32-33).
    pub fn judge_frames(&self, skin: &Path) -> i32 {
        let packs = self.packs(skin);
        self.selected_pack(&packs.judges, "@judges_skin")
            .map_or(5, |pack| pack.judge_frames)
            .max(1)
    }

    /// The selected pack of a category: the stored raw folder name, else the first
    /// (`CNotesSkins.Scan` :71-72 sets `_selected` to `Math.Max(0, FindIndex(...))`).
    fn selected_pack<'a>(&self, packs: &'a [NotesPack], setting: &str) -> Option<&'a NotesPack> {
        let stored = self.raw(setting).unwrap_or_default();
        let index = packs
            .iter()
            .position(|pack| pack.folder == stored)
            .unwrap_or(0);
        packs.get(index)
    }
}

/// The one `key` setting that only opens the song select's shortcut list: the PC-only keyboard display
/// (the shortcut UI is not ported to Pocket).
const SHORTCUT_LIST_KEY: &str = "songselect_key_help";

/// True for the shortcut-list key with nothing stored: it reads `""`, so `Shortcuts.lua`'s
/// `helperText()` / `drawHelper()` draw nothing and the panel cannot open. Every other `key` setting
/// falls through to its skin default (`DBThemeSettings.GetSetting`, DBThemeSettings.cs:88-94), which keeps
/// the skin's shortcuts working. An explicitly stored binding is still honored.
fn hides_pc_shortcut_display(def: &ThemeDefinition, stored: Option<&str>) -> bool {
    stored.is_none() && def.kind.eq_ignore_ascii_case("key") && def.id == SHORTCUT_LIST_KEY
}

fn parse_definition(value: &Json) -> Option<ThemeDefinition> {
    let id = value.get("id")?.as_str()?.to_string();
    Some(ThemeDefinition {
        id,
        kind: value
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("string")
            .to_string(),
        scope: value
            .get("scope")
            .and_then(|v| v.as_str())
            .unwrap_or("global")
            .to_string(),
        default: value
            .get("default")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        session: value
            .get("session")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        hidden: value
            .get("hidden")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

/// The file in the selected pack, else in the first one (`CNotesSkins.File_`, with the same pack
/// tried twice for the first).
fn first_existing(skin: &Path, packs: [&NotesPack; 2], file: &str) -> Option<String> {
    for pack in packs {
        let rel = format!("{}{}", pack.rel_dir, file);
        if skin.join("Graphics").join(&rel).is_file() {
            return Some(rel.replace('\\', "/"));
        }
    }
    None
}

fn scan_packs(skin: &Path) -> NotesPacks {
    let game = skin.join("Graphics").join("5_Game");
    NotesPacks {
        taiko: scan_pack_dir(&game, "Notes Skin (Taiko)", false),
        bongo: scan_pack_dir(&game, "Notes Skin (Bongo)", false),
        judges: scan_pack_dir(&game, "Judges Skin", true),
    }
}

fn scan_pack_dir(game: &Path, name: &str, judges: bool) -> Vec<NotesPack> {
    let root = game.join(name);
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut packs: Vec<(i32, NotesPack)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let folder = entry.file_name().to_string_lossy().into_owned();
            let number: i32 = folder.parse().ok()?;
            if !entry.path().is_dir() {
                return None;
            }
            let judge_frames = if judges {
                read_json(&entry.path().join("Definition.json"))
                    .and_then(|def| def.get("JudgeFrames").and_then(Json::as_i64))
                    .map_or(5, |frames| frames as i32)
            } else {
                5
            };
            Some((
                number,
                NotesPack {
                    rel_dir: format!("5_Game/{name}/{folder}/"),
                    folder,
                    judge_frames,
                },
            ))
        })
        .collect();
    packs.sort_by_key(|(number, _)| *number);
    packs.into_iter().map(|(_, pack)| pack).collect()
}

// ---- JSON with the files OpenTaiko reads -------------------------------------------------------
//
// `System.Text.Json` in C# skips `//` comments, allows trailing commas and tolerates a UTF-8 BOM
// (`CSkinLocaleManager.LoadOrGet`), so the skin's locale files parse the same way here.

fn read_json(path: &Path) -> Option<Json> {
    let source = fs::read_to_string(path).ok()?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    serde_json::from_str(&strip_jsonc(source)).ok()
}

fn strip_jsonc(source: &str) -> String {
    // Pass 1: drop `//` and `/* */` comments outside strings.
    let mut text = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut in_string = false;
    let mut escape = false;
    while let Some(c) = chars.next() {
        if in_string {
            text.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                text.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                chars.next();
                for next in chars.by_ref() {
                    if next == '\n' {
                        text.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = '\0';
                for next in chars.by_ref() {
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
            }
            _ => text.push(c),
        }
    }
    // Pass 2: drop a comma directly before `}` or `]` (AllowTrailingCommas).
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escape = false;
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            ',' => {
                let mut next = index + 1;
                while next < chars.len() && chars[next].is_whitespace() {
                    next += 1;
                }
                if next < chars.len() && (chars[next] == '}' || chars[next] == ']') {
                    // trailing comma: leave it out
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
        index += 1;
    }
    out
}

/// `CSkinLocaleManager.LoadOrGet` (CSkinLocaleManager.cs:57-95): `<skin>/Locales/<lang>.json`
/// first, then every `<skin>/Locales/<lang>/*.json` in name order, merged with the last file
/// winning a duplicate key.
fn load_locale(skin: &Path, lang: &str) -> Option<HashMap<String, String>> {
    let root = skin.join("Locales");
    let mut files: Vec<PathBuf> = Vec::new();
    let single = root.join(format!("{lang}.json"));
    if single.is_file() {
        files.push(single);
    }
    if let Ok(entries) = fs::read_dir(root.join(lang)) {
        let mut names: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
            .collect();
        names.sort_by_key(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
        });
        files.extend(names);
    }
    if files.is_empty() {
        return None;
    }
    let mut entries = HashMap::new();
    for path in files {
        let Some(data) = read_json(&path) else {
            continue;
        };
        let Some(map) = data.get("Entries").and_then(|value| value.as_object()) else {
            continue;
        };
        for (key, value) in map {
            if let Some(text) = value.as_str() {
                entries.insert(key.clone(), text.to_string());
            }
        }
    }
    Some(entries)
}

/// Registers `THEME` (`LuaThemeFunc(writable)`), LuaTheme.cs:2-111.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    ctx.world()
        .state::<ThemeState>()
        .ensure_loaded(&ctx.world().env().skin_dir);

    let table = lua.create_table()?;

    macro_rules! method {
        ($name:literal, |$c:ident, $lua:ident, $($arg:ident : $ty:ty),+| $body:expr) => {{
            let context = ctx.clone();
            let f = lua.create_function(move |lua, (_this, $($arg),+): (Value, $($ty),+)| {
                #[allow(unused_variables)]
                let $c = &context;
                #[allow(unused_variables)]
                let $lua = lua;
                $body
            })?;
            table.raw_set($name, f)?;
        }};
        ($name:literal, |$c:ident, $lua:ident| $body:expr) => {{
            let context = ctx.clone();
            let f = lua.create_function(move |lua, _this: Value| {
                #[allow(unused_variables)]
                let $c = &context;
                #[allow(unused_variables)]
                let $lua = lua;
                $body
            })?;
            table.raw_set($name, f)?;
        }};
    }

    // `THEME:GetResolution()` — OpenTaiko.Skin.Resolution (LuaTheme.cs:8-10).
    method!("GetResolution", |c, lua| {
        let (width, height) = c.world().env().resolution;
        crate::api::math::new_vector2(lua, f64::from(width), f64::from(height))
    });
    method!("GetThemeSetting", |c, lua, id: Value| {
        let store = c.world().state::<ThemeState>();
        let id = string_arg(&id);
        lua.create_string(store.get(&id))
    });
    method!(
        "GetThemeSettingForPlayer",
        |c, lua, id: Value, player: Value| {
            let store = c.world().state::<ThemeState>();
            let id = string_arg(&id);
            lua.create_string(store.get_for_player(&id, int_arg(&player)))
        }
    );
    let writable = ctx.writable();
    method!("SetThemeSetting", |c, lua, id: Value, value: Value| {
        if !writable {
            c.block_write("THEME.SetThemeSetting"); // LuaTheme.cs:37
            return Ok(false);
        }
        Ok(c.world()
            .state::<ThemeState>()
            .set(&string_arg(&id), &string_arg(&value)))
    });
    let writable = ctx.writable();
    method!(
        "SetThemeSettingForPlayer",
        |c, lua, id: Value, player: Value, value: Value| {
            if !writable {
                c.block_write("THEME.SetThemeSettingForPlayer"); // LuaTheme.cs:46
                return Ok(false);
            }
            Ok(c.world().state::<ThemeState>().set_for_player(
                &string_arg(&id),
                int_arg(&player),
                &string_arg(&value),
            ))
        }
    );
    method!("GetNotesSkinFile", |c, lua, kind: Value, file: Value| {
        let store = c.world().state::<ThemeState>();
        let skin = c.world().env().skin_dir.clone();
        lua.create_string(store.notes_skin_file(&skin, &string_arg(&kind), &string_arg(&file)))
    });
    method!("GetJudgeFrames", |c, lua| {
        let store = c.world().state::<ThemeState>();
        let skin = c.world().env().skin_dir.clone();
        Ok(store.judge_frames(&skin))
    });
    method!("GetSkinString", |c, lua, key: Value| {
        let store = c.world().state::<ThemeState>();
        let skin = c.world().env().skin_dir.clone();
        let lang = c.world().env().lang.clone();
        lua.create_string(store.skin_string(&skin, &lang, &string_arg(&key)))
    });
    method!("GetDefinitionCount", |c, lua| Ok(
        c.world().state::<ThemeState>().definition_count() as i64
    ));
    method!("GetDefinitionId", |c, lua, index: Value| {
        let store = c.world().state::<ThemeState>();
        lua.create_string(store.definition_id(int_arg(&index)))
    });
    method!("GetDefinitionScope", |c, lua, index: Value| {
        let store = c.world().state::<ThemeState>();
        lua.create_string(store.definition_scope(int_arg(&index)))
    });
    method!("GetDefinitionType", |c, lua, index: Value| {
        let store = c.world().state::<ThemeState>();
        lua.create_string(store.definition_type(int_arg(&index)))
    });

    lua.globals().set("THEME", table)?;
    Ok(())
}

fn string_arg(value: &Value) -> String {
    match value {
        Value::String(s) => s.to_string_lossy().to_string(),
        Value::Integer(v) => v.to_string(),
        Value::Number(v) => v.to_string(),
        Value::Boolean(v) => v.to_string(),
        _ => String::new(),
    }
}

fn int_arg(value: &Value) -> i64 {
    match value {
        Value::Integer(v) => *v,
        Value::Number(v) => *v as i64,
        Value::String(s) => s.to_string_lossy().trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Every C# member is implemented; kept for the crate-wide unsupported listing contract.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}
