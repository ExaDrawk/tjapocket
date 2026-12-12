//! SHARED (LuaSharedResourceFunc / LuaSharedResource) and the process-wide shared stores.
//!
//! Mirrors `OpenTaiko/src/Lua/Classes/SharedResources/LuaSharedResource.cs` and
//! `Lua/Classes/Global/LuaGlobalStores.cs`. The stores live in `world.state::<SharedState>()`, so every
//! script of one World sees them. Textures decode on a worker thread and `onCreate` runs once the image
//! is there (`LuaTextureFunc.CreateTexture` sets `CTexture.AsyncLoad`, then `WhenReady`), so a jacket or
//! preview load never blocks a frame; `GetSharedTexture` polls the finished loads. A shared texture
//! keeps its image, so a handle from `GetSharedTexture` is a snapshot of it, not the same object.
//! Shared scenes are not implemented (SCENE3D is unsupported on Android).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

use mlua::{Function, Lua, Table, Value};
use tja_render::{Texture, TextureStorage};

use crate::api::sound::{new_sound, sound_value, SoundGroup, SoundHostSlot, SoundRef};
use crate::api::texture::{texture_from_file, texture_from_image, LuaTexture, TextureState};
use crate::ctx::Ctx;

/// A texture decoding off the Lua thread (`CTexture` queued for its async upload).
struct PendingTexture {
    key: String,
    version: u64,
    /// The file decoded, so the store can reload it after the pixels are evicted.
    path: Option<PathBuf>,
    /// Outer `None` while decoding; `Some(None)` is a file that could not be loaded (the empty texture).
    image: Arc<Mutex<Option<Option<Texture>>>>,
}

/// One shared texture. The pixels are kept weak: the skin file cache owns decoded memory under
/// its budget, and a reader reloads `path` when the entry's image was evicted.
#[derive(Clone)]
struct SharedTexture {
    path: Option<PathBuf>,
    weak: Weak<TextureStorage>,
    failed: bool,
}

impl SharedTexture {
    fn from_image(path: Option<PathBuf>, image: Option<Texture>) -> SharedTexture {
        SharedTexture {
            path,
            weak: image.as_ref().map(Texture::downgrade).unwrap_or_default(),
            failed: image.is_none(),
        }
    }

    /// The current image, reloading the file when the cached pixels are gone.
    fn image(&self) -> Option<Texture> {
        if let Some(storage) = self.weak.upgrade() {
            return Some(Texture::from_shared_storage(storage));
        }
        if self.failed {
            return None;
        }
        self.path
            .as_deref()
            .and_then(|path| tja_skin::texture::from_file(path).ok())
    }
}

/// The process-wide shared stores (`LuaGlobalStores`).
#[derive(Default)]
pub struct SharedState {
    sounds: RefCell<HashMap<String, Rc<SharedSound>>>,
    textures: RefCell<HashMap<String, SharedTexture>>,
    strings: RefCell<HashMap<String, String>>,
    /// Decodes still running; any store read or write moves the finished ones into `textures`.
    pending_textures: RefCell<Vec<PendingTexture>>,
    /// The newest request per texture key: a load that a newer one overtook is dropped.
    texture_versions: RefCell<HashMap<String, u64>>,
    /// The version whose image is now in `textures`, so the matching `onCreate` can run once.
    completed_textures: RefCell<HashMap<String, u64>>,
}

/// The per-Lua `onCreate` callbacks of the shared textures it asked for. They live in this Lua's
/// registry (`LuaTexture.WhenReady` runs in the state that made the request), so a state that is
/// destroyed takes its callbacks with it instead of leaving a dangling function in the shared store.
const TEXTURE_CALLBACKS: &str = "tja.shared.texture_callbacks";

fn texture_callbacks(lua: &Lua) -> mlua::Result<Table> {
    match lua.named_registry_value::<Value>(TEXTURE_CALLBACKS)? {
        Value::Table(table) => Ok(table),
        _ => {
            let table = lua.create_table()?;
            lua.set_named_registry_value(TEXTURE_CALLBACKS, table.clone())?;
            Ok(table)
        }
    }
}

/// `LuaSharedResource<LuaSound>`: the sound under a key and the version that tells a queued load
/// whether it is still the newest.
struct SharedSound {
    current: RefCell<SoundRef>,
    version: Cell<u64>,
}

/// The sound slot of `key`, created empty when the key is new (`SetSharedSoundGeneric`).
fn shared_sound_for(ctx: &Ctx, key: &str) -> Rc<SharedSound> {
    let shared = ctx.world().state::<SharedState>();
    let host = ctx.world().state::<SoundHostSlot>();
    let mut sounds = shared.sounds.borrow_mut();
    sounds
        .entry(key.to_string())
        .or_insert_with(|| {
            Rc::new(SharedSound {
                current: RefCell::new(SoundRef::empty(&host)),
                version: Cell::new(0),
            })
        })
        .clone()
}

/// `LuaSharedResource.Reload`: creates the sound now (its build runs when the host is up), then swaps
/// it in behind the previous one. A newer reload of the same key drops this one, and `onCreate` runs
/// only for the sound that wins.
fn reload_sound(
    lua: &Lua,
    ctx: &Ctx,
    key: &str,
    path: &str,
    group: SoundGroup,
    absolute: bool,
    on_create: Option<Function>,
) -> mlua::Result<()> {
    let slot = shared_sound_for(ctx, key);
    let captured = slot.version.get() + 1;
    slot.version.set(captured);
    let fresh = new_sound(lua, ctx, path, group, absolute);
    let callback = match on_create {
        Some(function) => Some((function, sound_value(lua, fresh.clone())?)),
        None => None,
    };
    let job_ctx = ctx.clone();
    let host = ctx.world().state::<SoundHostSlot>();
    host.when_ready(Box::new(move || {
        if slot.version.get() != captured {
            // A newer load of this key took over before this one was swapped in.
            fresh.dispose();
            return;
        }
        slot.version.set(captured + 1);
        let old = std::mem::replace(&mut *slot.current.borrow_mut(), fresh.clone());
        old.dispose();
        if let Some((function, argument)) = callback {
            if let Err(error) = function.call::<()>(argument) {
                job_ctx.pop_error(format!("Lua SHARED onCreate failed: {error}"));
            }
        }
    }));
    Ok(())
}

/// The newest texture request for `key`; an older decode that finishes later is dropped.
fn bump_texture_version(ctx: &Ctx, key: &str) -> u64 {
    let shared = ctx.world().state::<SharedState>();
    let mut versions = shared.texture_versions.borrow_mut();
    let next = versions.get(key).copied().unwrap_or(0) + 1;
    versions.insert(key.to_string(), next);
    next
}

/// Starts one shared-texture load (`LuaTextureFunc.CreateTexture` under `CTexture.AsyncLoad`): the
/// decode runs on a worker thread and `onCreate` runs from [`poll_textures`] once the image is there.
fn start_texture_load(ctx: &Ctx, key: &str, path: Option<PathBuf>) -> u64 {
    let shared = ctx.world().state::<SharedState>();
    let version = bump_texture_version(ctx, key);
    let stored_path = path.clone();
    let image = Arc::new(Mutex::new(None));
    match path {
        Some(path) => {
            let slot = image.clone();
            let spawned = std::thread::Builder::new()
                .name("tja-lua-texture".into())
                .spawn(move || {
                    let decoded = tja_skin::texture::from_file(&path).ok();
                    *slot.lock().unwrap_or_else(|error| error.into_inner()) = Some(decoded);
                });
            if spawned.is_err() {
                *image.lock().unwrap_or_else(|error| error.into_inner()) = Some(None);
            }
        }
        None => *image.lock().unwrap_or_else(|error| error.into_inner()) = Some(None),
    }
    shared.pending_textures.borrow_mut().push(PendingTexture {
        key: key.to_string(),
        version,
        path: stored_path,
        image,
    });
    version
}

/// Moves finished decodes into the shared store and runs their `onCreate` (`LuaTexture.WhenReady`).
/// Called whenever the store is read or written, so a ready image appears on the next frame.
fn poll_textures(lua: &Lua, ctx: &Ctx) -> mlua::Result<()> {
    let shared = ctx.world().state::<SharedState>();
    {
        let mut pending = shared.pending_textures.borrow_mut();
        let mut index = 0;
        while index < pending.len() {
            let done = pending[index]
                .image
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take();
            match done {
                Some(image) => {
                    let entry = pending.remove(index);
                    let current = shared
                        .texture_versions
                        .borrow()
                        .get(&entry.key)
                        .copied()
                        .unwrap_or(0);
                    if entry.version == current {
                        shared.textures.borrow_mut().insert(
                            entry.key.clone(),
                            SharedTexture::from_image(entry.path, image),
                        );
                        shared
                            .completed_textures
                            .borrow_mut()
                            .insert(entry.key, entry.version);
                    }
                }
                None => index += 1,
            }
        }
    }
    let callbacks = texture_callbacks(lua)?;
    let mut done = Vec::new();
    for entry in callbacks.clone().pairs::<String, Table>() {
        let (key, entry) = entry?;
        let version: u64 = entry.get("version")?;
        let current = shared
            .texture_versions
            .borrow()
            .get(&key)
            .copied()
            .unwrap_or(0);
        if version != current {
            done.push(key);
            continue;
        }
        if shared.completed_textures.borrow().get(&key).copied() == Some(version) {
            let function: Function = entry.get("callback")?;
            let shared_texture = shared.textures.borrow().get(&key).cloned();
            let value = match shared_texture {
                Some(texture) => shared_texture_handle(lua, ctx, &texture)?,
                None => empty_texture(lua, ctx)?,
            };
            if let Err(error) = function.call::<()>(value) {
                ctx.pop_error(format!("Lua SHARED onCreate failed: {error}"));
            }
            done.push(key);
        }
    }
    for key in done {
        callbacks.set(key, Value::Nil)?;
    }
    Ok(())
}

/// A Lua handle over a shared texture: file-backed when the store knows its path, so the handle
/// does not pin the pixels either.
fn shared_texture_handle(lua: &Lua, ctx: &Ctx, texture: &SharedTexture) -> mlua::Result<Value> {
    crate::api::texture::count_origin(crate::api::texture::Origin::Shared);
    match texture.image() {
        Some(image) => match texture.path.as_deref() {
            Some(path) => texture_from_file(lua, ctx, path, image),
            None => texture_from_image(lua, ctx, image),
        },
        None => empty_texture(lua, ctx),
    }
}

fn empty_texture(lua: &Lua, ctx: &Ctx) -> mlua::Result<Value> {
    let handle = LuaTexture::new(ctx.world(), TextureState::empty());
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

pub fn install(lua: &Lua, ctx: &Ctx) -> mlua::Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "SetSharedString",
        lua.create_function(move |_, (_this, key, value): (Value, String, String)| {
            let shared = c.world().state::<SharedState>();
            shared.strings.borrow_mut().insert(key, value);
            Ok(())
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetSharedString",
        lua.create_function(move |_, (_this, key): (Value, String)| {
            let shared = c.world().state::<SharedState>();
            let value = shared
                .strings
                .borrow()
                .get(&key)
                .cloned()
                .unwrap_or_default();
            Ok(value)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetSharedSound",
        lua.create_function(move |lua, (_this, key): (Value, String)| {
            let shared = c.world().state::<SharedState>();
            let slot = shared.sounds.borrow().get(&key).cloned();
            let sound = match &slot {
                Some(slot) => slot.current.borrow().clone(),
                None => SoundRef::empty(&c.world().state::<SoundHostSlot>()),
            };
            sound_value(lua, sound)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetSharedTexture",
        lua.create_function(move |lua, (_this, key): (Value, String)| {
            poll_textures(lua, &c)?;
            let shared = c.world().state::<SharedState>();
            let texture = shared.textures.borrow().get(&key).cloned();
            match texture {
                Some(texture) => shared_texture_handle(lua, &c, &texture),
                None => empty_texture(lua, &c),
            }
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "ClearSharedSound",
        lua.create_function(move |_, (_this, key): (Value, String)| {
            let shared = c.world().state::<SharedState>();
            let slot = shared.sounds.borrow().get(&key).cloned();
            if let Some(slot) = slot {
                // `LuaSharedResource.Clear`: a newer load is now stale, and the old sound is disposed.
                slot.version.set(slot.version.get() + 1);
                let empty = SoundRef::empty(&c.world().state::<SoundHostSlot>());
                let old = std::mem::replace(&mut *slot.current.borrow_mut(), empty);
                c.world()
                    .state::<SoundHostSlot>()
                    .when_ready(Box::new(move || old.dispose()));
            }
            Ok(())
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "ClearSharedTexture",
        lua.create_function(move |lua, (_this, key): (Value, String)| {
            poll_textures(lua, &c)?;
            bump_texture_version(&c, &key);
            let shared = c.world().state::<SharedState>();
            shared
                .pending_textures
                .borrow_mut()
                .retain(|pending| pending.key != key);
            shared.completed_textures.borrow_mut().remove(&key);
            shared.textures.borrow_mut().remove(&key);
            texture_callbacks(lua)?.set(key, Value::Nil)?;
            Ok(())
        })?,
    )?;

    for (name, absolute) in [
        ("SetSharedTexture", false),
        ("SetSharedTextureUsingAbsolutePath", true),
    ] {
        let c = ctx.clone();
        table.set(
            name,
            lua.create_function(
                move |lua, (_this, key, path, first, second): (Value, String, Option<String>, Option<Value>, Option<Value>)| {
                    // `(key, path, onCreate)` or `(key, path, options, onCreate)`: the callback is whichever
                    // argument is a function. The options table is accepted; texture.rs ignores maxSize.
                    let on_create = [first, second].into_iter().flatten().find_map(|value| match value {
                        Value::Function(function) => Some(function),
                        _ => None,
                    });
                    poll_textures(lua, &c)?;
                    let path = path.unwrap_or_default();
                    let resolved = if absolute {
                        crate::api::resolve_absolute_path(&path)
                    } else {
                        c.resolve_asset(&path)
                    };
                    if resolved.is_none() {
                        c.world().log(format!("Lua Texture: '{path}' leaves the skin folder, returning empty texture."));
                    }
                    let version = start_texture_load(&c, &key, resolved);
                    if let Some(function) = on_create {
                        let entry = lua.create_table()?;
                        entry.set("version", version)?;
                        entry.set("callback", function)?;
                        texture_callbacks(lua)?.set(key, entry)?;
                    }
                    Ok(())
                },
            )?,
        )?;
    }

    for (name, group, absolute) in [
        ("SetSharedSFX", SoundGroup::SoundEffect, false),
        ("SetSharedBGM", SoundGroup::SongPlayback, false),
        ("SetSharedVoice", SoundGroup::Voice, false),
        ("SetSharedPreview", SoundGroup::SongPreview, false),
        (
            "SetSharedSFXUsingAbsolutePath",
            SoundGroup::SoundEffect,
            true,
        ),
        (
            "SetSharedBGMUsingAbsolutePath",
            SoundGroup::SongPlayback,
            true,
        ),
        ("SetSharedVoiceUsingAbsolutePath", SoundGroup::Voice, true),
        (
            "SetSharedPreviewUsingAbsolutePath",
            SoundGroup::SongPreview,
            true,
        ),
    ] {
        let c = ctx.clone();
        table.set(
            name,
            lua.create_function(
                move |lua,
                      (_this, key, path, on_create): (
                    Value,
                    String,
                    Option<String>,
                    Option<Function>,
                )| {
                    reload_sound(
                        lua,
                        &c,
                        &key,
                        &path.unwrap_or_default(),
                        group,
                        absolute,
                        on_create,
                    )
                },
            )?,
        )?;
    }

    lua.globals().set("SHARED", table)
}
