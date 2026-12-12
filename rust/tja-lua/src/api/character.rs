//! CHARACTER, CHARACTERLIST and PUCHICHARALIST (LuaCharacterFunc / LuaCharacter in src/Lua/Classes,
//! LuaCharacterDatabase / LuaPuchicharaDatabase in src/Lua/Scripts/Accessors).
//!
//! Catalogues: `Global/Characters/*` and `Global/PuchiChara/*` under the Global folder of the content
//! root (the folder rule config.rs uses for the selection), plus the skin's built-in character
//! `Graphics/11_Characters/0`, listed as folder "0". A missing folder or an unreadable PNG is not an
//! error: the entry is not listed, or its texture is empty (as C# does).
//!
//! Animation, voice and draw calls run the folder's `CharaScript.lua` in its own VM
//! (api/character_script.rs; CLuaCharacter.cs forwards to CLuaCharacterScript the same way). The
//! palette calls (`SetPaletteGradient`, `ClearPaletteGradient`), `SetAnimationCyclesFromBPM`,
//! `DrawRect` and `DrawRectAtAnchor` are still no-ops; they are listed in the unsupported-API report.

use std::cell::{Cell, OnceCell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use mlua::{Lua, MultiValue, Result, Table, UserData, UserDataFields, UserDataMethods, Value};
use serde_json::Value as Json;
use tja_render::Texture;

use crate::api::character_script::{self, resolve_animation, CharaTarget, DrawCall};
use crate::api::color::{
    effective_palette, gradient_value, palette_entry, parse_stops, set_palette_slot, ActiveGradient,
};
use crate::api::math::new_vector2;
use crate::api::savefile::{slot_character, slot_puchichara, MAX_PLAYERS};
use crate::api::texture::{texture_from_image, LuaTexture, TextureState};
use crate::api::unlock::{UnlockConditionHandle, UnlockRaw};
use crate::api::virtual_slots;
use crate::ctx::{resolve_within, Ctx};
use crate::world::{Env, World};

/// Folder name of the skin's built-in character (`CharaConfig` default, `CSkin` `11_Characters/0`).
pub(crate) const BUILTIN_FOLDER: &str = "0";
/// Registry key of the per-VM puchichara texture cache (one texture handle per puchichara and sheet).
const TEXTURE_CACHE: &str = "tja.puchichara.textures";

/// `CCharacter.ANIM_*` (src/Character/CCharacter.cs:9-61) as `CHARACTER` exposes them.
const ANIMATIONS: &[(&str, &str)] = &[
    ("ANIM_PREVIEW", "Preview"),
    ("ANIM_RENDER", "Render"),
    ("ANIM_GAME_NORMAL", "Game/Normal"),
    ("ANIM_GAME_CLEAR", "Game/Clear"),
    ("ANIM_GAME_MAX", "Game/Max"),
    ("ANIM_GAME_GOGO", "Game/Gogo"),
    ("ANIM_GAME_GOGO_MAX", "Game/Gogo_Max"),
    ("ANIM_GAME_MISS", "Game/Miss"),
    ("ANIM_GAME_MISS_DOWN", "Game/Miss_Down"),
    ("ANIM_GAME_10COMBO", "Game/10combo"),
    ("ANIM_GAME_10COMBO_MAX", "Game/10combo_Max"),
    ("ANIM_GAME_CLEARED", "Game/Cleared"),
    ("ANIM_GAME_FAILED", "Game/Failed"),
    ("ANIM_GAME_CLEAR_OUT", "Game/Clear_Out"),
    ("ANIM_GAME_CLEAR_IN", "Game/Clear_In"),
    ("ANIM_GAME_MAX_OUT", "Game/Max_Out"),
    ("ANIM_GAME_MAX_IN", "Game/Max_In"),
    ("ANIM_GAME_MISS_IN", "Game/Miss_In"),
    ("ANIM_GAME_MISS_DOWN_IN", "Game/Miss_Down_In"),
    ("ANIM_GAME_RETURN", "Game/Return"),
    ("ANIM_GAME_GOGOSTART", "Game/GoGoStart"),
    ("ANIM_GAME_GOGOSTART_CLEAR", "Game/GoGoStart_Clear"),
    ("ANIM_GAME_GOGOSTART_MAX", "Game/GoGoStart_Max"),
    ("ANIM_GAME_BALLOON_BREAKING", "Game/Balloon_Breaking"),
    ("ANIM_GAME_BALLOON_BROKE", "Game/Balloon_Broke"),
    ("ANIM_GAME_BALLOON_MISS", "Game/Balloon_Miss"),
    ("ANIM_GAME_KUSUDAMA_BREAKING", "Game/Kusudama_Breaking"),
    ("ANIM_GAME_KUSUDAMA_BROKE", "Game/Kusudama_Broke"),
    ("ANIM_GAME_KUSUDAMA_MISS", "Game/Kusudama_Miss"),
    ("ANIM_GAME_KUSUDAMA_IDLE", "Game/Kusudama_Idle"),
    ("ANIM_GAME_TOWER_STANDING", "Game/Tower/Standing"),
    (
        "ANIM_GAME_TOWER_STANDING_TIRED",
        "Game/Tower/Standing_Tired",
    ),
    ("ANIM_GAME_TOWER_CLIMBING", "Game/Tower/Climbing"),
    (
        "ANIM_GAME_TOWER_CLIMBING_TIRED",
        "Game/Tower/Climbing_Tired",
    ),
    ("ANIM_GAME_TOWER_RUNNING", "Game/Tower/Running"),
    ("ANIM_GAME_TOWER_RUNNING_TIRED", "Game/Tower/Running_Tired"),
    ("ANIM_GAME_TOWER_CLEAR", "Game/Tower/Clear"),
    ("ANIM_GAME_TOWER_CLEAR_TIRED", "Game/Tower/Clear_Tired"),
    ("ANIM_GAME_TOWER_FAIL", "Game/Tower/Fail"),
    ("ANIM_MENU_WAIT", "Menu/Wait"),
    ("ANIM_MENU_START", "Menu/Start"),
    ("ANIM_MENU_NORMAL", "Menu/Normal"),
    ("ANIM_MENU_SELECT", "Menu/Select"),
    ("ANIM_ENTRY_NORMAL", "Entry/Normal"),
    ("ANIM_ENTRY_JUMP", "Entry/Jump"),
    ("ANIM_RESULT_NORMAL", "Result/Normal"),
    ("ANIM_RESULT_CLEAR", "Result/Clear"),
    ("ANIM_RESULT_FAILED_IN", "Result/Failed_In"),
    ("ANIM_RESULT_FAILED", "Result/Failed"),
];

/// `CCharacter.VOICE_*` (src/Character/CCharacter.cs:63-87).
const VOICES: &[(&str, &str)] = &[
    ("VOICE_END_FAILED", "End/Failed"),
    ("VOICE_END_CLEAR", "End/Clear"),
    ("VOICE_END_FULLCOMBO", "End/FullCombo"),
    ("VOICE_END_ALLPERFECT", "End/AllPerfect"),
    ("VOICE_END_AIBATTLE_WIN", "End/AIBattle_Win"),
    ("VOICE_END_AIBATTLE_LOSE", "End/AIBattle_Lose"),
    ("VOICE_MENU_SONGSELECT", "Menu/SongSelect"),
    ("VOICE_MENU_SONGDECIDE", "Menu/SongDecide"),
    ("VOICE_MENU_SONGDECIDE_AI", "Menu/SongDecide_AI"),
    ("VOICE_MENU_DIFFSELECT", "Menu/DiffSelect"),
    ("VOICE_MENU_DANSELECTSTART", "Menu/DanSelectStart"),
    ("VOICE_MENU_DANSELECTPROMPT", "Menu/DanSelectPrompt"),
    ("VOICE_MENU_DANSELECTCONFIRM", "Menu/DanSelectConfirm"),
    ("VOICE_TITLE_SANKA", "Title/Sanka"),
    ("VOICE_TOWER_MISS", "Tower/Miss"),
    ("VOICE_RESULT_BESTSCORE", "Result/BestScore"),
    ("VOICE_RESULT_CLEARFAILED", "Result/ClearFailed"),
    ("VOICE_RESULT_CLEARSUCCESS", "Result/ClearSuccess"),
    ("VOICE_RESULT_DANFAILED", "Result/DanFailed"),
    ("VOICE_RESULT_DANREDPASS", "Result/DanRedPass"),
    ("VOICE_RESULT_DANGOLDPASS", "Result/DanGoldPass"),
];

// ── Catalogues ─────────────────────────────────────────────────────────────────

/// One character folder (`LuaCharacterEntry`): the metadata the list shows.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterInfo {
    pub folder: String,
    pub dir: PathBuf,
    pub name: String,
    pub rarity: String,
    pub author: String,
    pub description: String,
    /// The Unlock.json's condition, when the folder has one.
    unlock: Option<Arc<UnlockRaw>>,
}

/// One puchichara folder (`LuaPuchichara`): metadata and the two sheets.
#[derive(Clone)]
pub struct PuchiInfo {
    pub folder: String,
    pub name: String,
    pub rarity: String,
    pub author: String,
    pub description: String,
    pub has_welcome: bool,
    unlock: Option<Arc<UnlockRaw>>,
    /// `Chara.png`, the sprite sheet.
    pub chara: Option<Texture>,
    /// `Render.png`, the full render.
    pub render: Option<Texture>,
}

/// The characters and puchichara of one World, scanned on first use and shared by every script.
#[derive(Default)]
pub struct CharacterCatalog {
    characters: OnceCell<Rc<Vec<CharacterInfo>>>,
    puchis: OnceCell<Rc<Vec<PuchiInfo>>>,
}

impl CharacterCatalog {
    pub fn characters(&self, world: &World) -> Rc<Vec<CharacterInfo>> {
        self.characters
            .get_or_init(|| Rc::new(scan_characters(&world.env())))
            .clone()
    }

    pub fn puchis(&self, world: &World) -> Rc<Vec<PuchiInfo>> {
        self.puchis
            .get_or_init(|| Rc::new(scan_puchis(&world.env())))
            .clone()
    }
}

/// Whether a character folder has the art a character draws from (`Normal/0.png` or `CharaConfig.txt`,
/// the rule config.rs uses to accept a character).
pub fn has_art(dir: &Path) -> bool {
    dir.is_dir() && (dir.join("Normal/0.png").is_file() || dir.join("CharaConfig.txt").is_file())
}

/// Whether `Characters` lists a character with this folder name (the `CHARACTERLIST` membership).
pub fn has_character(world: &World, folder: &str) -> bool {
    world
        .state::<CharacterCatalog>()
        .characters(world)
        .iter()
        .any(|c| c.folder == folder)
}

fn scan_characters(env: &Env) -> Vec<CharacterInfo> {
    let mut found = Vec::new();
    let builtin = env.skin_dir.join("Graphics/11_Characters/0");
    if has_art(&builtin) {
        found.push(character_info(BUILTIN_FOLDER, &builtin, &env.lang));
    }
    if let Some(global) = &env.global_dir {
        for (folder, dir) in content_folders(
            &global.join("Characters"),
            &["CharaConfig.txt", "Metadata.json"],
        ) {
            if found.iter().all(|c| c.folder != folder) {
                found.push(character_info(&folder, &dir, &env.lang));
            }
        }
    }
    found
}

fn scan_puchis(env: &Env) -> Vec<PuchiInfo> {
    let Some(global) = &env.global_dir else {
        return Vec::new();
    };
    content_folders(
        &global.join("PuchiChara"),
        &["PuchiConfig.txt", "Metadata.json"],
    )
    .into_iter()
    .map(|(folder, dir)| {
        let meta = read_content_json(&dir.join("Metadata.json"));
        PuchiInfo {
            name: text_or(localized(&meta, "name", &env.lang), &folder),
            rarity: rarity(&meta),
            author: localized(&meta, "author", &env.lang),
            description: localized(&meta, "description", &env.lang),
            has_welcome: dir.join("Welcome.ogg").is_file(),
            unlock: unlock_condition(&dir),
            chara: load_png(&dir.join("Chara.png")),
            render: load_png(&dir.join("Render.png")),
            folder,
        }
    })
    .collect()
}

fn character_info(folder: &str, dir: &Path, lang: &str) -> CharacterInfo {
    let meta = read_content_json(&dir.join("Metadata.json"));
    CharacterInfo {
        folder: folder.to_owned(),
        dir: dir.to_path_buf(),
        name: text_or(localized(&meta, "name", lang), folder),
        rarity: rarity(&meta),
        author: localized(&meta, "author", lang),
        description: localized(&meta, "description", lang),
        unlock: unlock_condition(dir),
    }
}

/// Folder names with a marker file, enabled by the folder policy, sorted by name.
fn content_folders(parent: &Path, markers: &[&str]) -> Vec<(String, PathBuf)> {
    let policy = fs::read_to_string(parent.join(".tjapocket-folders")).ok();
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            let listed = path.is_dir()
                && tja_core::content_folder_enabled(policy.as_deref(), &name)
                && markers.iter().any(|marker| path.join(marker).is_file());
            listed.then_some((name, path))
        })
        .collect();
    found.sort();
    found
}

fn load_png(path: &Path) -> Option<Texture> {
    if !path.is_file() {
        return None;
    }
    tja_skin::texture::from_file(path).ok()
}

pub(crate) fn read_content_json(path: &Path) -> Option<Json> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_str(&tja_core::decode(&bytes)).ok()
}

/// The folder's Unlock.json condition (`CUnlockConditionFactory` input); none when it names no condition.
fn unlock_condition(dir: &Path) -> Option<Arc<UnlockRaw>> {
    read_content_json(&dir.join("Unlock.json"))
        .and_then(|value| UnlockRaw::from_json(&value))
        .filter(|raw| !raw.condition.is_empty())
        .map(Arc::new)
}

/// A localised metadata text: a plain string, or `{"strings": {lang: text, "default": text}}`
/// (`CLocalizationData.GetString`). Empty when absent.
pub(crate) fn localized(meta: &Option<Json>, key: &str, lang: &str) -> String {
    let Some(value) = meta.as_ref().and_then(|meta| meta.get(key)) else {
        return String::new();
    };
    match value {
        Json::String(text) => text.clone(),
        Json::Object(map) => {
            let strings = map.get("strings").and_then(Json::as_object).unwrap_or(map);
            strings
                .get(lang)
                .or_else(|| strings.get("default"))
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned()
        }
        _ => String::new(),
    }
}

fn rarity(meta: &Option<Json>) -> String {
    meta.as_ref()
        .and_then(|meta| meta.get("rarity"))
        .and_then(Json::as_str)
        .filter(|rarity| !rarity.is_empty())
        .unwrap_or("Common")
        .to_owned()
}

fn text_or(text: String, fallback: &str) -> String {
    if text.is_empty() {
        fallback.to_owned()
    } else {
        text
    }
}

// ── Drawing sources ─────────────────────────────────────────────────────────────

/// The directory a character folder draws from: "0" is the skin's built-in character, any other name
/// is `Global/Characters/<name>`. Only a folder with art counts.
pub fn character_dir(env: &Env, folder: &str) -> Option<PathBuf> {
    let dir = if folder == BUILTIN_FOLDER {
        env.skin_dir.join("Graphics/11_Characters/0")
    } else {
        resolve_within(&env.global_dir.as_ref()?.join("Characters"), folder)?
    };
    has_art(&dir).then_some(dir)
}

/// The result speech lines of a character folder (`CCharacter.cs:305` reads `Metadata.json`; `DBCharacter.cs:85-86`
/// `speechtext`, six `CLocalizationData`; `CLocalizationData.GetString`: the current language, else "default", else "").
/// The built-in folder reads the skin's `Graphics/11_Characters/0`; any other folder reads `Global/Characters/<folder>`.
/// Missing lines are "" (C# `GetSpeechText` answers "" for an empty list).
pub fn speech_lines(env: &Env, folder: &str, lang: &str) -> Vec<String> {
    let dir = if folder == BUILTIN_FOLDER {
        Some(env.skin_dir.join("Graphics/11_Characters/0"))
    } else {
        env.global_dir
            .as_ref()
            .and_then(|global| resolve_within(&global.join("Characters"), folder))
    };
    let Some(text) = dir.and_then(|dir| fs::read_to_string(dir.join("Metadata.json")).ok()) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<Json>(&text) else {
        return Vec::new();
    };
    json.get("speechtext")
        .and_then(Json::as_array)
        .map(|lines| {
            lines
                .iter()
                .map(|line| {
                    let strings = line.get("strings");
                    strings
                        .and_then(|s| s.get(lang))
                        .or_else(|| strings.and_then(|s| s.get("default")))
                        .and_then(Json::as_str)
                        .unwrap_or("")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `Global/Characters/<folder>` only (`CHARACTER:CreateCharacter`, which never resolves the built-in).
fn global_character_dir(env: &Env, folder: &str) -> Option<PathBuf> {
    let dir = resolve_within(&env.global_dir.as_ref()?.join("Characters"), folder)?;
    has_art(&dir).then_some(dir)
}

/// What a character handle is bound to.
#[derive(Clone)]
enum Bound {
    /// A player slot: the equipped character, looked up on every use (`LuaCharacter(int player)`).
    Player(i64),
    /// A folder under `Global/Characters` (`CHARACTER:CreateCharacter`, owned: `Dispose` ends it).
    Global(String),
    /// A catalogue entry's folder, the built-in "0" included (`LuaCharacterEntry.Character`).
    Folder(String),
}

/// The per-handle look (`LuaCharacter` setters). Stored for the getters; the draw calls do not use it yet.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    scale: (f32, f32),
    color: (f32, f32, f32),
    rotation: f32,
    blend: String,
    wrap: String,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            scale: (1.0, 1.0),
            color: (1.0, 1.0, 1.0),
            rotation: 0.0,
            blend: "normal".into(),
            wrap: "edge".into(),
        }
    }
}

/// A `LuaCharacter` handle. It resolves its folder and reports `IsValid` from the art on disk; no
/// animation is loaded or drawn (see the module note).
pub struct LuaCharacter {
    ctx: Ctx,
    bound: Bound,
    look: RefCell<Look>,
    disposed: Cell<bool>,
    /// `_paletteEntry` (LuaCharacter.cs:55): the handle's own palette, read when it is not player-bound.
    palette: RefCell<Option<Arc<ActiveGradient>>>,
}

crate::single_thread!(LuaCharacter);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`).
unsafe impl Sync for LuaCharacter {}

impl LuaCharacter {
    fn new(ctx: &Ctx, bound: Bound) -> LuaCharacter {
        LuaCharacter {
            ctx: ctx.clone(),
            bound,
            look: RefCell::new(Look::default()),
            disposed: Cell::new(false),
            palette: RefCell::new(None),
        }
    }

    /// `_player >= 0` (LuaCharacter.cs:111): the player spot a player-bound handle reads and writes.
    fn player_spot(&self) -> Option<usize> {
        match self.bound {
            Bound::Player(slot) => usize::try_from(slot).ok(),
            _ => None,
        }
    }

    /// `DrawGradient` (LuaCharacter.cs:112-114): the player's palette, or the handle's own entry.
    fn draw_gradient(&self) -> Option<Arc<ActiveGradient>> {
        match self.player_spot() {
            Some(spot) => effective_palette(self.ctx.world(), spot),
            None => self.palette.borrow().clone(),
        }
    }

    /// `SetPaletteGradient` / `ClearPaletteGradient` store into the player's slot when player-bound.
    fn store_palette(&self, entry: Option<Arc<ActiveGradient>>) {
        if let Some(spot) = self.player_spot() {
            set_palette_slot(self.ctx.world(), spot, entry.clone());
        }
        *self.palette.borrow_mut() = entry;
    }

    /// `LuaCharacter(player)`: the character equipped in a player slot.
    pub fn player(ctx: &Ctx, slot: i64) -> LuaCharacter {
        LuaCharacter::new(ctx, Bound::Player(slot))
    }

    /// The folder name and directory this handle draws from, when there is one.
    fn resolve(&self) -> Option<(String, PathBuf)> {
        let world = self.ctx.world();
        let env = world.env();
        match &self.bound {
            Bound::Player(slot) => {
                let slot = usize::try_from(*slot)
                    .ok()
                    .filter(|slot| *slot < MAX_PLAYERS)?;
                // CVirtualSlotManager.GetCharacterIndex: a mounted spot draws the mount's character (cs:137-150)
                let folder = virtual_slots::mounted_character(world, slot)
                    .unwrap_or_else(|| slot_character(world, slot));
                character_dir(&env, &folder).map(|dir| (folder, dir))
            }
            Bound::Folder(folder) => character_dir(&env, folder).map(|dir| (folder.clone(), dir)),
            Bound::Global(folder) => {
                if self.disposed.get() {
                    return None;
                }
                global_character_dir(&env, folder).map(|dir| (folder.clone(), dir))
            }
        }
    }

    /// The CharaScript VM this handle runs on, when its folder has art.
    fn target(&self) -> Option<CharaTarget> {
        let (folder, dir) = self.resolve()?;
        Some(character_script::target(&self.ctx, &folder, &dir))
    }

    /// `Draw` / `DrawAtAnchor`: the handle's scale and colour are applied before the script draws
    /// (CLuaCharacter.cs:116-120 `_scaleX * scaleX`, `StoredColor()`, `_rotation`, `_blendMode`).
    fn draw_with(
        &self,
        x: f64,
        y: f64,
        animation: &str,
        scale: (Option<f64>, Option<f64>),
        opacity: Option<f64>,
        anchor: Option<String>,
    ) {
        let Some(target) = self.target() else { return };
        let look = self.look.borrow().clone();
        // CCharacterLua.Draw resolves the animation through its alternatives and passes the requested one as the context
        let resolved = resolve_animation(animation, |name| target.available_animation(name));
        let call = DrawCall {
            animation: resolved,
            context: (resolved != animation).then_some(animation),
            x: x as f32,
            y: y as f32,
            scale: (
                look.scale.0 * scale.0.unwrap_or(1.0) as f32,
                look.scale.1 * scale.1.unwrap_or(1.0) as f32,
            ),
            opacity: opacity.unwrap_or(255.0).clamp(0.0, 255.0) as i64,
            color: look.color,
            anchor: anchor.as_deref(),
            rotation: look.rotation,
            blend: &look.blend,
            wrap: &look.wrap,
            gradient: self.draw_gradient(),
        };
        target.draw(&call);
    }

    fn display_name(&self) -> String {
        match self.resolve() {
            Some((folder, _)) => {
                let world = self.ctx.world();
                let catalog = world.state::<CharacterCatalog>().characters(world);
                catalog
                    .iter()
                    .find(|c| c.folder == folder)
                    .map_or(folder, |c| c.name.clone())
            }
            None => String::new(),
        }
    }
}

impl UserData for LuaCharacter {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("IsValid", |_, this| Ok(this.resolve().is_some()));
        fields.add_field_method_get("FolderName", |_, this| {
            Ok(this.resolve().map(|(folder, _)| folder).unwrap_or_default())
        });
        fields.add_field_method_get("FullPath", |_, this| {
            Ok(this
                .resolve()
                .map(|(_, dir)| dir.to_string_lossy().into_owned())
                .unwrap_or_default())
        });
        fields.add_field_method_get("DisplayName", |_, this| Ok(this.display_name()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // ── Look (stored; the draw calls do not use it yet) ─────────────────────
        methods.add_method("SetOpacity", |_, _, _: f64| Ok(()));
        methods.add_method("SetScale", |_, this, (x, y): (f64, f64)| {
            this.look.borrow_mut().scale = (x as f32, y as f32);
            Ok(())
        });
        methods.add_method("SetColor", |_, this, args: MultiValue| {
            let rgb = match args.len() {
                1 => color_bytes(args.front()).map(|(r, g, b)| (r / 255.0, g / 255.0, b / 255.0)),
                _ => {
                    let number = |i: usize| match args.get(i) {
                        Some(Value::Integer(n)) => Some(*n as f32),
                        Some(Value::Number(n)) => Some(*n as f32),
                        _ => None,
                    };
                    number(0)
                        .zip(number(1))
                        .zip(number(2))
                        .map(|((r, g), b)| (r, g, b))
                }
            };
            if let Some(rgb) = rgb {
                this.look.borrow_mut().color = rgb;
            }
            Ok(())
        });
        methods.add_method("SetRotation", |_, this, degrees: f64| {
            this.look.borrow_mut().rotation = degrees as f32;
            Ok(())
        });
        methods.add_method("SetBlendMode", |_, this, mode: String| {
            this.look.borrow_mut().blend = mode;
            Ok(())
        });
        methods.add_method("SetWrapMode", |_, this, mode: String| {
            this.look.borrow_mut().wrap = mode;
            Ok(())
        });
        methods.add_method("GetScale", |lua, this, ()| {
            let (x, y) = this.look.borrow().scale;
            new_vector2(lua, f64::from(x), f64::from(y))
        });
        methods.add_method("GetColor", |_, this, ()| Ok(this.look.borrow().color));
        methods.add_method("GetRotation", |_, this, ()| {
            Ok(f64::from(this.look.borrow().rotation))
        });
        methods.add_method("GetBlendMode", |_, this, ()| {
            Ok(this.look.borrow().blend.clone())
        });
        methods.add_method("GetWrapMode", |_, this, ()| {
            Ok(this.look.borrow().wrap.clone())
        });
        // LuaCharacter.cs:57-72: nil clears; fewer than two stops leave the slot as it is.
        methods.add_method(
            "SetPaletteGradient",
            |_, this, (stops, blend): (Option<Table>, Option<f64>)| {
                let Some(stops) = stops else {
                    this.store_palette(None);
                    return Ok(());
                };
                let list = parse_stops(&stops)?;
                if list.len() < 2 {
                    *this.palette.borrow_mut() = None;
                    return Ok(());
                }
                let blend = blend.unwrap_or(1.0) as f32;
                this.store_palette(palette_entry(this.ctx.world(), &list, blend));
                Ok(())
            },
        );
        methods.add_method("ClearPaletteGradient", |_, this, ()| {
            this.store_palette(None);
            Ok(())
        });

        // ── Animation, voice and draw: the folder's CharaScript.lua (api/character_script.rs) ──
        methods.add_method(
            "Update",
            |_, this, (animation, looping): (String, Option<bool>)| {
                // The delta is the World's frame time in ms (CLuaCharacter.cs passes its timer's delta).
                let delta_ms = f64::from(this.ctx.world().delta_time()) * 1000.0;
                Ok(this.target().is_some_and(|t| {
                    let resolved =
                        resolve_animation(&animation, |name| t.available_animation(name));
                    t.update(delta_ms, resolved, looping.unwrap_or(true))
                }))
            },
        );
        methods.add_method("AvailableAnimation", |_, this, animation: String| {
            Ok(this.target().is_some_and(|t| {
                character_script::animation_available(&animation, |name| {
                    t.available_animation(name)
                })
            }))
        });
        methods.add_method("GetAnimationSize", |lua, this, animation: String| {
            let (w, h) = this.target().map_or((0.0, 0.0), |t| {
                let resolved = resolve_animation(&animation, |name| t.available_animation(name));
                t.draw_size(resolved)
            });
            new_vector2(lua, w, h)
        });
        methods.add_method("LoadAnimation", |_, this, animation: String| {
            if let Some(t) = this.target() {
                // CCharacter.LoadAnimation (CCharacter.cs:186-189) loads the first of the animation and its
                // alternatives that the script can make available, not the requested name.
                let mut name = animation.as_str();
                for _ in 0..character_script::ALTERNATIVE_MAX_TRY {
                    if name == character_script::ANIM_NONE {
                        break;
                    }
                    t.animation_call("loadAnimation", name);
                    if t.available_animation(name) {
                        break;
                    }
                    name = character_script::alternative_animation(name);
                }
            }
            Ok(())
        });
        methods.add_method("DisposeAnimation", |_, this, animation: String| {
            if let Some(t) = this.target() {
                let resolved = resolve_animation(&animation, |name| t.available_animation(name));
                t.animation_call("disposeAnimation", resolved);
            }
            Ok(())
        });
        methods.add_method("ResetAnimationCounter", |_, this, animation: String| {
            if let Some(t) = this.target() {
                let resolved = resolve_animation(&animation, |name| t.available_animation(name));
                t.animation_call("resetAnimationCounter", resolved);
            }
            Ok(())
        });
        methods.add_method(
            "SetAnimationDuration",
            |_, this, (animation, duration): (String, f64)| {
                if let Some(t) = this.target() {
                    let resolved =
                        resolve_animation(&animation, |name| t.available_animation(name));
                    t.set_animation_duration(resolved, duration);
                }
                Ok(())
            },
        );
        methods.add_method("LoadVoice", |_, this, voice: String| {
            if let Some(t) = this.target() {
                t.voice_call("loadVoice", &voice);
            }
            Ok(())
        });
        methods.add_method("DisposeVoice", |_, this, voice: String| {
            if let Some(t) = this.target() {
                t.voice_call("disposeVoice", &voice);
            }
            Ok(())
        });
        methods.add_method("PlayVoice", |_, this, voice: String| {
            if let Some(t) = this.target() {
                t.voice_call("playVoice", &voice);
            }
            Ok(())
        });
        // Draw(x, y, animation, scaleX, scaleY, opacity) and DrawAtAnchor(x, y, animation, anchor, ...)
        // take the same arguments as CLuaCharacter.cs:116-120.
        methods.add_method(
            "Draw",
            |_,
             this,
             (x, y, animation, sx, sy, opacity): (
                f64,
                f64,
                String,
                Option<f64>,
                Option<f64>,
                Option<f64>,
            )| {
                this.draw_with(x, y, &animation, (sx, sy), opacity, None);
                Ok(())
            },
        );
        type DrawAtAnchorArgs = (
            f64,
            f64,
            String,
            Option<String>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
        );
        methods.add_method(
            "DrawAtAnchor",
            |_, this, (x, y, animation, anchor, sx, sy, opacity): DrawAtAnchorArgs| {
                this.draw_with(
                    x,
                    y,
                    &animation,
                    (sx, sy),
                    opacity,
                    Some(anchor.unwrap_or_else(|| "bottom".into())),
                );
                Ok(())
            },
        );
        // Not run by the script yet (see the module note): SetAnimationCyclesFromBPM, DrawRect and
        // DrawRectAtAnchor.
        for name in ["SetAnimationCyclesFromBPM", "DrawRect", "DrawRectAtAnchor"] {
            methods.add_method(name, |_, _, _: MultiValue| Ok(()));
        }
        methods.add_method("Dispose", |_, this, ()| {
            this.disposed.set(true);
            Ok(())
        });
    }
}

/// `R`, `G`, `B` of a colour table (0..255), as texture.rs reads them.
fn color_bytes(value: Option<&Value>) -> Option<(f32, f32, f32)> {
    let Value::Table(table) = value? else {
        return None;
    };
    let channel = |key: &str| table.get::<f64>(key).ok().map(|v| v as f32);
    Some((channel("R")?, channel("G")?, channel("B")?))
}

/// A `LuaCharacterEntry` (one `CHARACTERLIST` row).
pub struct LuaCharacterEntry {
    ctx: Ctx,
    info: CharacterInfo,
}

crate::single_thread!(LuaCharacterEntry);
unsafe impl Sync for LuaCharacterEntry {}

impl UserData for LuaCharacterEntry {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("FolderName", |_, this| Ok(this.info.folder.clone()));
        fields.add_field_method_get("DisplayName", |_, this| Ok(this.info.name.clone()));
        fields.add_field_method_get("Rarity", |_, this| Ok(this.info.rarity.clone()));
        fields.add_field_method_get("Author", |_, this| Ok(this.info.author.clone()));
        fields.add_field_method_get("Description", |_, this| Ok(this.info.description.clone()));
        fields.add_field_method_get("UnlockCondition", |_, this| {
            Ok(UnlockConditionHandle::new(
                &this.ctx,
                this.info.unlock.clone(),
            ))
        });
        fields.add_field_method_get("Character", |_, this| {
            Ok(LuaCharacter::new(
                &this.ctx,
                Bound::Folder(this.info.folder.clone()),
            ))
        });
    }
}

/// `CHARACTERLIST`.
pub struct LuaCharacterDatabase {
    ctx: Ctx,
}

crate::single_thread!(LuaCharacterDatabase);
unsafe impl Sync for LuaCharacterDatabase {}

impl LuaCharacterDatabase {
    fn list(&self) -> Rc<Vec<CharacterInfo>> {
        let world = self.ctx.world();
        world.state::<CharacterCatalog>().characters(world)
    }

    fn entry(&self, info: &CharacterInfo) -> LuaCharacterEntry {
        LuaCharacterEntry {
            ctx: self.ctx.clone(),
            info: info.clone(),
        }
    }
}

impl UserData for LuaCharacterDatabase {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.list().len() as i64));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetAll", |_, this, ()| {
            Ok(this
                .list()
                .iter()
                .map(|info| this.entry(info))
                .collect::<Vec<_>>())
        });
        methods.add_method("GetByIndex", |_, this, index: i64| {
            Ok(usize::try_from(index)
                .ok()
                .and_then(|index| this.list().get(index).map(|info| this.entry(info))))
        });
        methods.add_method("GetByName", |_, this, name: String| {
            Ok(this
                .list()
                .iter()
                .find(|info| info.folder == name)
                .map(|info| this.entry(info)))
        });
    }
}

/// A `LuaPuchichara`: one puchichara of the catalogue, by its index.
pub struct LuaPuchichara {
    ctx: Ctx,
    index: usize,
}

crate::single_thread!(LuaPuchichara);
unsafe impl Sync for LuaPuchichara {}

impl LuaPuchichara {
    fn info(&self) -> PuchiInfo {
        let world = self.ctx.world();
        world.state::<CharacterCatalog>().puchis(world)[self.index].clone()
    }

    /// `tx` / `render`: the same texture handle for every read in this VM, so its state (opacity,
    /// scale) survives between a SetXxx call and the draw that follows it.
    fn texture(&self, lua: &Lua, render: bool) -> Result<Value> {
        let key = format!("{}:{}", self.index, if render { "render" } else { "tx" });
        let cache: Table = lua.named_registry_value(TEXTURE_CACHE)?;
        let cached: Value = cache.get(key.as_str())?;
        if !cached.is_nil() {
            return Ok(cached);
        }
        let info = self.info();
        let image = if render { info.render } else { info.chara };
        let value = match image {
            Some(image) => {
                image.set_report_origin(tja_render::TextureOrigin::Character);
                texture_from_image(lua, &self.ctx, image)?
            }
            None => Value::UserData(
                lua.create_userdata(LuaTexture::new(self.ctx.world(), TextureState::empty()))?,
            ),
        };
        cache.set(key, value.clone())?;
        Ok(value)
    }
}

impl UserData for LuaPuchichara {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("tx", |lua, this| this.texture(lua, false));
        fields.add_field_method_get("render", |lua, this| this.texture(lua, true));
        fields.add_field_method_get("Name", |_, this| Ok(this.info().name));
        fields.add_field_method_get("Author", |_, this| Ok(this.info().author));
        fields.add_field_method_get("Rarity", |_, this| Ok(this.info().rarity));
        fields.add_field_method_get("Description", |_, this| Ok(this.info().description));
        fields.add_field_method_get("FolderName", |_, this| Ok(this.info().folder));
        fields.add_field_method_get("HasWelcome", |_, this| Ok(this.info().has_welcome));
        fields.add_field_method_get("UnlockCondition", |_, this| {
            Ok(UnlockConditionHandle::new(&this.ctx, this.info().unlock))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // The welcome clip is not played yet (no sound path for character voices); see the report.
        methods.add_method("PlayWelcome", |_, _, ()| Ok(()));
        methods.add_method("StopWelcome", |_, _, ()| Ok(()));
        // LuaPuchichara.cs: the Unlock.json's message (`UnlockCondition.GetConditionMessage()`).
        methods.add_method("GetUnlockMessage", |_, this, ()| {
            Ok(UnlockConditionHandle::new(&this.ctx, this.info().unlock).condition_message())
        });
    }
}

/// `PUCHICHARALIST`.
pub struct LuaPuchicharaDatabase {
    ctx: Ctx,
}

crate::single_thread!(LuaPuchicharaDatabase);
unsafe impl Sync for LuaPuchicharaDatabase {}

impl LuaPuchicharaDatabase {
    fn count(&self) -> usize {
        let world = self.ctx.world();
        world.state::<CharacterCatalog>().puchis(world).len()
    }

    fn handle(&self, index: usize) -> LuaPuchichara {
        LuaPuchichara {
            ctx: self.ctx.clone(),
            index,
        }
    }

    fn position(&self, folder: &str) -> Option<usize> {
        let world = self.ctx.world();
        world
            .state::<CharacterCatalog>()
            .puchis(world)
            .iter()
            .position(|p| p.folder == folder)
    }
}

impl UserData for LuaPuchicharaDatabase {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.count() as i64));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetAll", |_, this, ()| {
            Ok((0..this.count())
                .map(|i| this.handle(i))
                .collect::<Vec<_>>())
        });
        methods.add_method("GetByIndex", |_, this, index: i64| {
            Ok(usize::try_from(index)
                .ok()
                .filter(|index| *index < this.count())
                .map(|index| this.handle(index)))
        });
        methods.add_method("GetByName", |_, this, name: String| {
            Ok(this.position(&name).map(|i| this.handle(i)))
        });
        methods.add_method("GetPlayerPuchichara", |_, this, player: i64| {
            let slot = usize::try_from(player)
                .ok()
                .filter(|slot| *slot < MAX_PLAYERS);
            let folder = slot.map(|slot| slot_puchichara(this.ctx.world(), slot));
            Ok(folder
                .and_then(|folder| this.position(&folder))
                .map(|i| this.handle(i)))
        });
    }
}

/// A `LuaPuchichara` value for the folder (`GetSaveFile(player):GetPuchichara()`), nil when unknown.
pub fn puchichara_value(lua: &Lua, ctx: &Ctx, folder: &str) -> Result<Value> {
    let world = ctx.world();
    let index = world
        .state::<CharacterCatalog>()
        .puchis(world)
        .iter()
        .position(|p| p.folder == folder);
    match index {
        Some(index) => Ok(Value::UserData(lua.create_userdata(LuaPuchichara {
            ctx: ctx.clone(),
            index,
        })?)),
        None => Ok(Value::Nil),
    }
}

/// Installs `CHARACTER`, `CHARACTERLIST` and `PUCHICHARALIST` (read-only data, so every module gets them).
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    lua.set_named_registry_value(TEXTURE_CACHE, lua.create_table()?)?;

    let table = lua.create_table()?;
    for (name, value) in ANIMATIONS.iter().chain(VOICES) {
        table.set(*name, *value)?;
    }
    let c = ctx.clone();
    table.set(
        "CreateCharacter",
        lua.create_function(move |lua, (_this, folder): (Value, String)| {
            lua.create_userdata(LuaCharacter::new(&c, Bound::Global(folder)))
        })?,
    )?;
    let c = ctx.clone();
    table.set(
        "GetPlayerCharacter",
        lua.create_function(move |lua, (_this, player): (Value, i64)| {
            lua.create_userdata(LuaCharacter::player(&c, player))
        })?,
    )?;
    // CLuaCharacter.cs:276: the player's effective palette as a GRADIENT handle, or nil.
    let c = ctx.clone();
    table.set(
        "GetPlayerGradientMap",
        lua.create_function(move |lua, (_this, player): (Value, i64)| {
            let spot = usize::try_from(player).ok();
            match spot.and_then(|spot| effective_palette(c.world(), spot)) {
                Some(map) => gradient_value(lua, map),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    lua.globals().set("CHARACTER", table)?;

    lua.globals().set(
        "CHARACTERLIST",
        lua.create_userdata(LuaCharacterDatabase { ctx: ctx.clone() })?,
    )?;
    lua.globals().set(
        "PUCHICHARALIST",
        lua.create_userdata(LuaPuchicharaDatabase { ctx: ctx.clone() })?,
    )?;
    Ok(())
}
