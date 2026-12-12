//! Test-only API trace: with `TJA_API_TRACE` set, every method of the engine namespace globals is wrapped
//! once at installation and each call is recorded with its arguments and result. A host test drains the
//! records ([`take`]) and compares them with the C# source. Off by default; the wrappers only exist when the
//! environment variable is set.

use std::cell::RefCell;

use mlua::{Function, Lua, MultiValue, Result, Table, Value};

/// The engine globals the song select (and the rest of the skin Lua) calls through.
const NAMESPACES: &[&str] = &[
    "CONFIG",
    "INPUT",
    "SHARED",
    "SONGMOUNT",
    "SONGLIST",
    "ROACTIVITY",
    "ACTIVITY",
    "VIRTUALSLOTS",
    "TEXTURE",
    "SOUND",
    "COUNTER",
    "GRAPHICS",
    "DANBUILDER",
];

/// The metatable marker that keeps a second install from wrapping the same methods twice.
const WRAPPED: &str = "__tja_api_traced";

thread_local! {
    static TRACE: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The calls recorded on this thread since the last [`take`], oldest first.
pub fn take() -> Vec<String> {
    TRACE.with(|trace| std::mem::take(&mut *trace.borrow_mut()))
}

/// Drops the calls recorded so far on this thread.
pub fn clear() {
    TRACE.with(|trace| trace.borrow_mut().clear());
}

fn record(line: String) {
    TRACE.with(|trace| {
        let mut trace = trace.borrow_mut();
        // a long select run can make millions of calls; keep the first ones, the start is what matters
        if trace.len() < 50_000 {
            trace.push(line);
        }
    });
}

fn summarize(value: &Value) -> String {
    match value {
        Value::Nil => "nil".to_string(),
        Value::Boolean(flag) => flag.to_string(),
        Value::Integer(number) => number.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => format!("\"{}\"", text.to_string_lossy()),
        Value::Table(table) => format!("{{n={}}}", table.raw_len()),
        Value::Function(_) => "<function>".to_string(),
        Value::UserData(_) => "<userdata>".to_string(),
        Value::Thread(_) => "<thread>".to_string(),
        Value::LightUserData(_) => "<lightuserdata>".to_string(),
        Value::Error(error) => format!(
            "<error: {}>",
            error.to_string().lines().next().unwrap_or_default()
        ),
        _ => "<value>".to_string(),
    }
}

fn summarize_all(values: &MultiValue) -> String {
    values.iter().map(summarize).collect::<Vec<_>>().join(", ")
}

fn wrap_function(lua: &Lua, path: String, member: String, original: Function) -> Result<Function> {
    lua.create_function(move |lua, args: MultiValue| {
        let arguments = summarize_all(&args);
        let result = original.call::<MultiValue>(args);
        match &result {
            Ok(returns) => {
                record(format!(
                    "{path}:{member}({arguments}) -> {}",
                    summarize_all(returns)
                ));
                // objects handed out by the API (song nodes, lists, charts) get their methods traced too
                for value in returns.iter() {
                    if let Value::UserData(userdata) = value {
                        wrap_userdata(lua, &format!("{path}:{member}"), userdata)?;
                    }
                }
            }
            Err(error) => record(format!("{path}:{member}({arguments}) !! {error}")),
        }
        result
    })
}

/// Wraps the function values of one `__index` table (a namespace table, or a userdata's methods).
fn wrap_index(lua: &Lua, path: &str, index: &Table) -> Result<()> {
    if index.raw_get::<Option<bool>>(WRAPPED)?.unwrap_or(false) {
        return Ok(());
    }
    index.raw_set(WRAPPED, true)?;
    let mut entries = Vec::new();
    for pair in index.clone().pairs::<Value, Value>() {
        let (key, value) = pair?;
        if let (Value::String(name), Value::Function(function)) = (&key, &value) {
            entries.push((name.to_string_lossy(), function.clone()));
        }
    }
    for (name, function) in entries {
        let wrapped = wrap_function(lua, path.to_string(), name.clone(), function)?;
        index.raw_set(name, wrapped)?;
    }
    Ok(())
}

fn wrap_userdata(lua: &Lua, path: &str, userdata: &mlua::AnyUserData) -> Result<()> {
    let Ok(metatable) = userdata.metatable() else {
        return Ok(());
    };
    match metatable.get::<Value>("__index") {
        Ok(Value::Table(index)) => wrap_index(lua, path, &index),
        _ => Ok(()),
    }
}

fn wrap_value(lua: &Lua, path: &str, value: &Value) -> Result<()> {
    match value {
        Value::Table(table) => wrap_index(lua, path, table),
        Value::UserData(userdata) => wrap_userdata(lua, path, userdata),
        Value::Function(function) => {
            let wrapped = wrap_function(lua, path.to_string(), "()".to_string(), function.clone())?;
            lua.globals().set(path, wrapped)
        }
        _ => Ok(()),
    }
}

/// Wraps every engine namespace global of this VM (called at the end of `install_all` when tracing is on).
pub fn install(lua: &Lua) -> Result<()> {
    let globals = lua.globals();
    for name in NAMESPACES {
        let value: Value = globals.raw_get(*name)?;
        wrap_value(lua, name, &value)?;
    }
    // factory functions hand out the objects (lists, song nodes, save files) whose methods are traced
    for name in ["GetSaveFile", "RequestSongList", "GenerateSongListSettings"] {
        let original: Option<Function> = globals.raw_get(name)?;
        if let Some(original) = original {
            let wrapped = wrap_function(lua, "GLOBAL".to_string(), name.to_string(), original)?;
            globals.set(name, wrapped)?;
        }
    }
    Ok(())
}
