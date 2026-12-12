//! OpenTaiko global API tables. One file per API group; every group exposes
//! `install(lua, ctx)` which registers its globals for one script VM.

pub mod activities;
pub mod canvas;
pub mod character;
pub mod character_script;
pub mod color;
pub mod config;
pub mod counter;
mod customize_catalog;
pub mod dan_builder;
pub mod database;
pub mod graphics;
pub mod input;
pub mod json;
pub mod lang;
pub mod math;
pub mod nameplate;
pub mod playstate;
pub mod replays;
pub mod result_info;
pub mod savefile;
pub mod shared;
pub mod songs;
pub mod sound;
pub mod stages;
pub mod storage;
pub mod text;
pub mod texture;
pub mod theme;
pub mod trace;
pub mod unlock;
pub mod unsupported;
pub mod video;
pub mod virtual_slots;

use std::path::PathBuf;

use mlua::{Lua, Result};

use crate::ctx::Ctx;

/// An absolute file path from a skin, as C# takes it: `LuaTexture.cs:220-221`
/// (`CreateTextureFromAbsolutePath`) and `LuaSound.cs:151-152` (`CreateSoundFromAbsolutePath`) only
/// normalise the separators and hand the path to the file loader. They do not confine it to the skin
/// or `Global`: the song select reads the song's jacket and ogg from the content root's `Songs`.
/// Relative paths stay rooted at the script's folder (`Ctx::resolve_asset`).
pub(crate) fn resolve_absolute_path(path: &str) -> Option<PathBuf> {
    let path = std::path::Path::new(path);
    (!path.as_os_str().is_empty() && path.is_absolute()).then(|| path.to_path_buf())
}

/// Installs every API global on a freshly secured state (CLuaScript constructor, :410-488).
pub fn install_all(lua: &Lua, ctx: &Ctx) -> Result<()> {
    texture::install(lua, ctx)?;
    canvas::install(lua, ctx)?;
    graphics::install(lua, ctx)?;
    text::install(lua, ctx)?;
    color::install(lua, ctx)?;
    math::install(lua, ctx)?;
    counter::install(lua, ctx)?;
    input::install(lua, ctx)?;
    sound::install(lua, ctx)?;
    shared::install(lua, ctx)?;
    json::install(lua, ctx)?;
    storage::install(lua, ctx)?;
    database::install(lua, ctx)?;
    lang::install(lua, ctx)?;
    config::install(lua, ctx)?;
    theme::install(lua, ctx)?;
    playstate::install(lua, ctx)?;
    songs::install(lua, ctx)?;
    dan_builder::install(lua, ctx)?;
    savefile::install(lua, ctx)?;
    nameplate::install(lua, ctx)?;
    virtual_slots::install(lua, ctx)?;
    replays::install(lua, ctx)?;
    customize_catalog::install(lua, ctx)?;
    character::install(lua, ctx)?;
    activities::install(lua, ctx)?;
    video::install(lua, ctx)?;
    unsupported::install(lua, ctx)?;
    stages::install(lua, ctx)?;
    if std::env::var_os("TJA_API_TRACE").is_some() {
        trace::install(lua)?;
    }
    Ok(())
}
