//! DATABASE (`LuaDataStorageFunc` / `LuaRODataStorageFunc`, `src/Lua/Classes/DataPersistence/
//! LuaDataStorage.cs`) and SQL (`LuaSQLFunc` / `LuaSQL`, `.../LuaSQL.cs`).
//!
//! Desktop OpenTaiko uses LMDB for DATABASE and Microsoft.Data.Sqlite for SQL; on the phone both
//! share one SQLite implementation (`rusqlite`, already a crate dependency). A DATABASE store keeps
//! its string key/value pairs in a `kv` table of its own SQLite file; SQL opens a SQLite file and
//! runs the statement text unchanged, exactly like `SQL:OpenSQLDatabase` (:55-58).
//!
//! The C# stores live under the module folder (`OpenLocalDatabase`) or
//! `Global/ApplicationData/LMDB/` (`OpenGlobalDatabase`). Neither is writable inside an Android
//! app, so both resolve against [`DataPaths::root`], a host-configured private folder; unset it
//! falls back to the process temp folder so tests never touch the skin.

use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, Result, UserData, UserDataMethods, Value};
use rusqlite::{Connection, OpenFlags};

use crate::api::json::{net_dict, JKey, JVal};
use crate::ctx::Ctx;

/// Where the phone keeps what desktop OpenTaiko writes next to the game (`Global/ApplicationData`,
/// module-local stores and lobby codes) and where `Lang/` lives. The host sets both once
/// (`world.state::<DataPaths>()`); without a root every store goes below the temp folder.
#[derive(Default)]
pub struct DataPaths {
    root: RefCell<Option<PathBuf>>,
    lang_dir: RefCell<Option<PathBuf>>,
}

impl DataPaths {
    /// The writable data folder (DATABASE stores, SQL global data, `Global/Lobbycodes`).
    pub fn set_root(&self, root: impl Into<PathBuf>) {
        *self.root.borrow_mut() = Some(root.into());
    }

    pub fn root(&self) -> PathBuf {
        self.root
            .borrow()
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("tja-pocket"))
    }

    /// `<game>/Lang`, the folder holding `<code>/lang.json`.
    pub fn set_lang_dir(&self, dir: impl Into<PathBuf>) {
        *self.lang_dir.borrow_mut() = Some(dir.into());
    }

    pub fn lang_dir(&self) -> Option<PathBuf> {
        self.lang_dir.borrow().clone()
    }
}

/// `this` table for DATABASE is stateless apart from these stores; nothing to keep here.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let writable = ctx.writable();
    let module_key = module_key(ctx);
    let root = ctx.world().state::<DataPaths>().root();

    let table = lua.create_table()?;

    let c = ctx.clone();
    let local_base = root.join("local").join(&module_key);
    let local_base_for_read = local_base.clone();
    let local_root = root.clone();
    table.set(
        "OpenLocalDatabase",
        lua.create_function(move |lua, (_this, path): (Value, String)| {
            open_database(lua, &c, &local_root, &local_base, &path, writable)
        })?,
    )?;

    let c = ctx.clone();
    let global_base = root.join("Global").join("ApplicationData").join("LMDB");
    table.set(
        "OpenGlobalDatabase",
        lua.create_function(move |lua, (_this, path): (Value, String)| {
            open_database(lua, &c, &root, &global_base, &path, writable)
        })?,
    )?;

    // LuaRODataStorageFunc.AsReadOnly: a read-only store at the module's own base path
    let c = ctx.clone();
    table.set(
        "AsReadOnly",
        lua.create_function(move |lua, _this: Value| {
            let handle = DatabaseHandle {
                path: local_base_for_read.clone(),
                writable: false,
                ctx: c.clone(),
            };
            lua.create_userdata(handle).map(Value::UserData)
        })?,
    )?;

    lua.globals().set("DATABASE", table)?;

    let c = ctx.clone();
    let sql = lua.create_table()?;
    sql.set(
        "OpenSQLDatabase",
        lua.create_function(move |lua, (_this, path): (Value, String)| {
            // `LuaSQLFunc.OpenSQLDatabase` concatenates the module folder and the path, so a path
            // built with `..` (Shop.Catalog reaches the skin's Databases from a Global Lib) works;
            // a rooted path is kept as-is, unlike the C# string concatenation
            let path = if Path::new(&path).is_absolute() {
                PathBuf::from(&path)
            } else {
                c.dir().join(&path)
            };
            let handle = SqlHandle {
                path,
                read_only: !c.writable(),
                ctx: c.clone(),
            };
            lua.create_userdata(handle).map(Value::UserData)
        })?,
    )?;
    lua.globals().set("SQL", sql)
}

/// A stable folder name for one module's local stores: its folder inside the skin or `Global`,
/// prefixed with which of the two so a skin module and a global module of the same path never
/// share a store.
fn module_key(ctx: &Ctx) -> String {
    let env = ctx.world().env();
    let (prefix, base) = if ctx.info().from_global {
        ("global", env.global_dir.clone())
    } else {
        ("skin", Some(env.skin_dir.clone()))
    };
    let dir = ctx.dir();
    let relative = base
        .as_deref()
        .and_then(|b| dir.strip_prefix(b).ok())
        .unwrap_or(dir);
    let mut key = String::from(prefix);
    for part in relative.components() {
        let Component::Normal(name) = part else {
            continue;
        };
        let piece: String = name
            .to_string_lossy()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if piece.is_empty() {
            continue;
        }
        key.push('/');
        key.push_str(&piece);
    }
    key
}

fn open_database(
    lua: &Lua,
    ctx: &Ctx,
    root: &Path,
    base: &Path,
    path: &str,
    writable: bool,
) -> Result<Value> {
    let Some(full) = store_path(root, base, path) else {
        ctx.pop_error(format!("DATABASE: path '{path}' leaves the data folder."));
        return Ok(Value::Nil);
    };
    if writable {
        // the LMDB ctor creates the environment directory and reports a failure once (:29-35)
        if let Some(parent) = full.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                ctx.pop_error(format!("Failed to init the database: {e}"));
            }
        }
    }
    lua.create_userdata(DatabaseHandle {
        path: full,
        writable,
        ctx: ctx.clone(),
    })
    .map(Value::UserData)
}

const KV_SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);";

/// `base/path` with `.`/`..` folded, never above the data root. C# build-joins the module folder
/// and the path (`LuaDataStorage.cs:70-76`), and `my_room/store.lua` reaches the old store with
/// `../../../../System/...`; folding those paths would leave a phone's data folder, so a climb past
/// [`DataPaths::root`] is refused with a notice instead.
fn store_path(root: &Path, base: &Path, path: &str) -> Option<PathBuf> {
    if Path::new(path).is_absolute() {
        return None;
    }
    let relative = base
        .strip_prefix(root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    let combined = if relative.is_empty() {
        path.to_string()
    } else {
        format!("{relative}/{path}")
    };
    crate::ctx::resolve_within(root, &combined)
}

fn open_store(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )?;
    connection.execute_batch(KV_SCHEMA)?;
    Ok(connection)
}

// ---- DATABASE handle -----------------------------------------------------------------------

pub struct DatabaseHandle {
    path: PathBuf,
    writable: bool,
    ctx: Ctx,
}

// SAFETY: handles live in one Lua state on the frame thread; `Send`/`Sync` are compile-time markers
// for `mlua`'s `send` feature (see `lib.rs`).
unsafe impl Sync for DatabaseHandle {}
crate::single_thread!(DatabaseHandle);

impl UserData for DatabaseHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // LuaDataStorage.Write (:85-96) / LuaRODataStorage.Write (:37): a read-only store logs the
        // blocked write and stores nothing
        methods.add_method("Write", |_, this, (key, value): (String, String)| {
            if !this.writable {
                this.ctx.block_write("DATABASE.Write");
                return Ok(());
            }
            let result = open_store(&this.path).and_then(|connection| {
                connection.execute(
                    "INSERT INTO kv (key, value) VALUES (?1, ?2)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    rusqlite::params![key, value],
                )
            });
            if let Err(e) = result {
                this.ctx.pop_error(format!(
                    "Failed to write the value '{value}' to the entry '{key}': {e}"
                ));
            }
            Ok(())
        });

        // LuaRODataStorage.Read (:39-51): nil for a missing key or a failed read
        methods.add_method("Read", |_, this, key: String| {
            if !this.path.exists() {
                return Ok(None);
            }
            let connection =
                match Connection::open_with_flags(&this.path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
                    Ok(connection) => connection,
                    Err(e) => {
                        this.ctx
                            .pop_error(format!("Failed to read the entry '{key}': {e}"));
                        return Ok(None);
                    }
                };
            let has_table = connection
                .query_row(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'kv'",
                    [],
                    |_| Ok(()),
                )
                .is_ok();
            if !has_table {
                return Ok(None);
            }
            match connection.query_row("SELECT value FROM kv WHERE key = ?1", [&key], |row| {
                row.get::<_, String>(0)
            }) {
                Ok(value) => Ok(Some(value)),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(e) => {
                    this.ctx
                        .pop_error(format!("Failed to read the entry '{key}': {e}"));
                    Ok(None)
                }
            }
        });

        methods.add_method("AsReadOnly", |lua, this, ()| {
            lua.create_userdata(DatabaseHandle {
                path: this.path.clone(),
                writable: false,
                ctx: this.ctx.clone(),
            })
        });

        // every operation opens its own short-lived environment (:54)
        methods.add_method("Dispose", |_, _this, ()| Ok(()));
    }
}

// ---- SQL handle ----------------------------------------------------------------------------

pub struct SqlHandle {
    path: PathBuf,
    read_only: bool,
    ctx: Ctx,
}

unsafe impl Sync for SqlHandle {}
crate::single_thread!(SqlHandle);

fn sql_value(value: rusqlite::types::ValueRef<'_>) -> JVal {
    use rusqlite::types::ValueRef;
    match value {
        ValueRef::Null => JVal::Null,
        ValueRef::Integer(i) => JVal::Int(i),
        ValueRef::Real(f) => JVal::Num(f),
        // Microsoft.Data.Sqlite returns string for TEXT and byte[] for BLOB; Lua hands both over
        // as text here (a blob is not readable as a Lua table anyway)
        ValueRef::Text(bytes) => JVal::Str(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => JVal::Str(String::from_utf8_lossy(bytes).into_owned()),
    }
}

impl UserData for SqlHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // LuaSQL.Query (:12-42): rows is a 1..n dictionary of column-name dictionaries; a failed
        // statement logs and returns an empty result
        methods.add_method("Query", |lua, this, query: String| {
            let flags = if this.read_only {
                // Mode=ReadOnly: a missing file is not created and a write statement fails
                OpenFlags::SQLITE_OPEN_READ_ONLY
            } else {
                // SQLite creates the file but never its folder; the C# caller's module folder
                // already exists (the skin ships its .db3 there)
                if let Some(parent) = this.path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
            };
            let connection = match Connection::open_with_flags(&this.path, flags) {
                Ok(connection) => connection,
                Err(e) => {
                    this.ctx.pop_error(e.to_string());
                    return net_dict(lua, Vec::new());
                }
            };
            let rows = run_query(&connection, &query);
            match rows {
                Ok(rows) => net_dict(lua, rows),
                Err(e) => {
                    this.ctx.pop_error(e.to_string());
                    net_dict(lua, Vec::new())
                }
            }
        });
    }
}

fn run_query(connection: &Connection, query: &str) -> rusqlite::Result<Vec<(JKey, JVal)>> {
    let mut statement = connection.prepare(query)?;
    // ExecuteReader runs a statement without a result set (CREATE/INSERT/...) as well
    if statement.column_count() == 0 {
        statement.execute([])?;
        return Ok(Vec::new());
    }
    let columns: Vec<String> = statement.column_names().map(str::to_string).collect();
    let mut rows = statement.query([])?;
    let mut result = Vec::new();
    let mut index = 1i64;
    while let Some(row) = rows.next()? {
        let mut entries = Vec::with_capacity(columns.len());
        for (i, name) in columns.iter().enumerate() {
            entries.push((JKey::Str(name.clone()), sql_value(row.get_ref(i)?)));
        }
        result.push((JKey::Int(index), JVal::Dict(Rc::new(entries))));
        index += 1;
    }
    Ok(result)
}

/// Nothing is left out: both stores and SQL are implemented on SQLite.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}
