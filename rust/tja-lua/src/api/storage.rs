//! STORAGE (`LuaStorageFunc`, `src/Lua/Classes/LuaStorage.cs`).
//!
//! File access rooted at the running module's folder. Writes stay inside it: an absolute path or a
//! path that climbs out with `..` is refused (`WriteText`, :36-48). Reads keep the C# reach — an
//! absolute path or `../` is allowed, which is how `pagoda/play_bg/Script.lua` loads the stage
//! folder's own Lua with `STORAGE:ReadText("../" .. name)`.
//!
//! Read-only modules (ROActivities and backgrounds) get the C# `BlockWrite` error and write nothing.

use std::path::{Path, PathBuf};

use mlua::{Lua, Result, Value};

use crate::api::database::DataPaths;
use crate::api::json::{net_array, JVal};
use crate::ctx::Ctx;

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    // LuaStorageFunc.GetFiles (:12-22): names relative to the module folder, including the
    // sub folder, e.g. "Textures/Confirm/0.png"
    let c = ctx.clone();
    table.set(
        "GetFiles",
        lua.create_function(move |lua, (_this, dir, pattern): (Value, String, String)| {
            let full = c.dir().join(&dir);
            let listing = std::fs::read_dir(&full).map_err(|e| {
                mlua::Error::runtime(format!(
                    "Could not find a part of the path '{}': {e}",
                    full.display()
                ))
            })?;
            let mut names = Vec::new();
            for entry in listing.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                    continue;
                };
                if !wildcard_match(&pattern, &name) {
                    continue;
                }
                names.push(name);
            }
            // Directory.GetFiles has no defined order; sorting keeps a skin's list stable
            names.sort();
            let prefix = dir.trim_end_matches(['/', '\\']);
            let values = names
                .into_iter()
                .map(|name| {
                    JVal::Str(if prefix.is_empty() {
                        name
                    } else {
                        format!("{prefix}/{name}")
                    })
                })
                .collect();
            net_array(lua, values)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "FileExists",
        lua.create_function(move |_lua, (_this, path): (Value, String)| {
            Ok(join_read(&c, &path).is_file())
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "DirectoryExists",
        lua.create_function(move |_lua, (_this, path): (Value, String)| {
            Ok(join_read(&c, &path).is_dir())
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "WriteText",
        lua.create_function(
            move |_lua, (_this, name, contents): (Value, String, String)| {
                if !c.writable() {
                    c.block_write("STORAGE.WriteText");
                    return Ok(false);
                }
                if name.trim().is_empty() || Path::new(&name).is_absolute() {
                    return Ok(false);
                }
                let Some(path) = c.resolve_in_dir(&name) else {
                    return Ok(false);
                };
                if let Some(parent) = path.parent() {
                    if std::fs::create_dir_all(parent).is_err() {
                        return Ok(false);
                    }
                }
                Ok(std::fs::write(&path, contents).is_ok())
            },
        )?,
    )?;

    let c = ctx.clone();
    table.set(
        "ReadText",
        lua.create_function(move |lua, (_this, name): (Value, String)| {
            Ok(match crate::api::json::read_text(&join_read(&c, &name)) {
                Some(text) => Value::String(lua.create_string(&text)?),
                None => Value::Nil,
            })
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetFullPath",
        lua.create_function(move |lua, (_this, name): (Value, String)| {
            if name.is_empty() || Path::new(&name).is_absolute() {
                return Ok(Value::Nil);
            }
            // the docs promise a path under the module folder (:58-62); a climb is reported as nil
            // instead of handing a path outside it to the skin
            match c.resolve_in_dir(&name) {
                Some(path) => Ok(Value::String(
                    lua.create_string(path.to_string_lossy().as_bytes())?,
                )),
                None => Ok(Value::Nil),
            }
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "WriteLobbyCode",
        lua.create_function(
            move |_lua, (_this, name, contents): (Value, String, String)| {
                if !c.writable() {
                    c.block_write("STORAGE.WriteLobbyCode");
                    return Ok(false);
                }
                if name.is_empty() || Path::new(&name).is_absolute() || name.contains("..") {
                    return Ok(false);
                }
                let folder = lobby_folder(&c);
                if std::fs::create_dir_all(&folder).is_err() {
                    return Ok(false);
                }
                Ok(std::fs::write(folder.join(&name), contents).is_ok())
            },
        )?,
    )?;

    // UNSUPPORTED: the two Reveal* helpers open the desktop's file browser
    // (`Process.Start(explorer.exe)`, :79-105); a phone has no such window, so they report failure.
    table.set(
        "RevealLobbyCodes",
        lua.create_function(move |_lua, _this: Value| Ok(false))?,
    )?;
    table.set(
        "RevealInExplorer",
        lua.create_function(move |_lua, (_this, _name): (Value, String)| Ok(false))?,
    )?;

    lua.globals().set("STORAGE", table)
}

/// `Path.Combine(DirPath, path)` plus the C# read rule (`Path.IsPathRooted` keeps the path as-is).
fn join_read(ctx: &Ctx, name: &str) -> PathBuf {
    if Path::new(name).is_absolute() {
        PathBuf::from(name)
    } else {
        ctx.dir().join(name)
    }
}

/// `<exe>/Global/Lobbycodes` (:65): the installed `Global` folder, else the host's data root.
fn lobby_folder(ctx: &Ctx) -> PathBuf {
    match ctx.world().env().global_dir.clone() {
        Some(global) => global.join("Lobbycodes"),
        None => ctx.world().state::<DataPaths>().root().join("Lobbycodes"),
    }
}

/// `Directory.GetFiles` search pattern: `*` and `?`, compared like the Windows reference
/// (case-insensitive, `Directory.GetFiles` on the platform OpenTaiko runs on).
fn wildcard_match(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let (mut p, mut n) = (0usize, 0usize);
    let (mut star, mut retry) = (None, 0usize);
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            retry = n;
        } else if let Some(at) = star {
            p = at + 1;
            retry += 1;
            n = retry;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

pub fn unsupported_members() -> &'static [&'static str] {
    &["STORAGE.RevealLobbyCodes", "STORAGE.RevealInExplorer"]
}
