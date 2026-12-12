//! JSONLOADER (`LuaJsonLoaderFunc`, `src/Lua/Classes/LuaJsonLoader.cs`) and INILOADER
//! (`LuaIniLoaderFunc` / `LuaIni`, `src/Lua/Classes/LuaIniLoader.cs`).
//!
//! Parsed values keep the shape NLua gives the C# objects: an object is a `Dictionary<string,object>`
//! (string keys, 1..n integer keys read through `JsonGet`), an array is a `Dictionary<int,object>`
//! with 1-based integer keys, whole numbers are `long` (a Lua integer), fractional numbers are
//! `double` (a Lua float). Dictionaries are userdata, not Lua tables: `d["key"]`, `d.Count` and
//! `d:GetEnumerator()` with `e:MoveNext()` / `e.Current.Key` / `e.Current.Value`
//! (`publish/docs/api/data.md:9-24`). Direct indexing of a missing key raises, like the .NET indexer.
//!
//! `LoadJson` returns a `System.Text.Json.Nodes.JsonNode` instead: members by name, arrays 0-based,
//! `.Count`, and leaves converted by `ExtractNumber` / `ExtractText`.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, MetaMethod, Result, UserData, UserDataFields, UserDataMethods, Value};

use crate::ctx::Ctx;

// ---- .NET collection shapes ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JKey {
    Str(String),
    Int(i64),
}

impl JKey {
    fn from_lua(key: &Value) -> Option<JKey> {
        match key {
            Value::String(s) => Some(JKey::Str(s.to_string_lossy())),
            Value::Integer(i) => Some(JKey::Int(*i)),
            // the C# dictionary indexer takes an object key: a Lua double that is a whole number
            // selects the int-keyed entry (`(int)d`, LuaJsonLoader.cs:59-63)
            Value::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => Some(JKey::Int(*n as i64)),
            _ => None,
        }
    }

    fn describe(&self) -> String {
        match self {
            JKey::Str(s) => s.clone(),
            JKey::Int(i) => i.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Num(f64),
    Str(String),
    Dict(Rc<Vec<(JKey, JVal)>>),
}

impl JVal {
    /// `ConvertToken` (`LuaJsonLoader.cs:115-139`): objects stay objects, arrays become 1-based
    /// integer-keyed dictionaries, integers are `long`, floats are `double`, null is null.
    pub fn from_json(value: &serde_json::Value, arrays_one_based: bool) -> JVal {
        match value {
            serde_json::Value::Null => JVal::Null,
            serde_json::Value::Bool(b) => JVal::Bool(*b),
            serde_json::Value::Number(n) => match (n.as_i64(), n.is_f64()) {
                (Some(i), false) => JVal::Int(i),
                _ => JVal::Num(n.as_f64().unwrap_or(0.0)),
            },
            serde_json::Value::String(s) => JVal::Str(s.clone()),
            serde_json::Value::Array(items) => {
                let start = if arrays_one_based { 1 } else { 0 };
                let entries = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        (
                            JKey::Int(start + i as i64),
                            JVal::from_json(item, arrays_one_based),
                        )
                    })
                    .collect();
                JVal::Dict(Rc::new(entries))
            }
            serde_json::Value::Object(map) => {
                let entries = map
                    .iter()
                    .map(|(k, v)| (JKey::Str(k.clone()), JVal::from_json(v, arrays_one_based)))
                    .collect();
                JVal::Dict(Rc::new(entries))
            }
        }
    }

    pub fn to_lua(&self, lua: &Lua) -> Result<Value> {
        Ok(match self {
            JVal::Null => Value::Nil,
            JVal::Bool(b) => Value::Boolean(*b),
            JVal::Int(i) => Value::Integer(*i),
            JVal::Num(n) => Value::Number(*n),
            JVal::Str(s) => Value::String(lua.create_string(s)?),
            JVal::Dict(entries) => Value::UserData(lua.create_userdata(NetDict {
                entries: entries.clone(),
            })?),
        })
    }
}

fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// A .NET `Dictionary<K,V>` as NLua shows it: `d[key]`, `.Count`, `:GetEnumerator()`.
pub struct NetDict {
    entries: Rc<Vec<(JKey, JVal)>>,
}

// SAFETY: every value in this crate lives in one Lua state on the frame thread (see `lib.rs`);
// `mlua`'s `send` feature asks for `Send + Sync` only as a compile-time marker.
unsafe impl Sync for NetDict {}
crate::single_thread!(NetDict);

impl NetDict {
    pub fn get(&self, key: &JKey) -> Option<&JVal> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn entries(&self) -> &[(JKey, JVal)] {
        &self.entries
    }
}

impl UserData for NetDict {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.entries.len() as i64));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetEnumerator", |lua, this, ()| {
            lua.create_userdata(NetEnumerator {
                entries: this.entries.clone(),
                position: Cell::new(0),
            })
        });
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: Value| {
            let Some(key) = JKey::from_lua(&key) else {
                return Ok(Value::Nil);
            };
            match this.get(&key) {
                Some(value) => value.to_lua(lua),
                // Dictionary indexer: KeyNotFoundException (docs/data.md:129 says JsonGet is for
                // lookups that may fail)
                None => Err(mlua::Error::runtime(format!(
                    "The given key '{}' was not present in the dictionary.",
                    key.describe()
                ))),
            }
        });
    }
}

/// The enumerator `d:GetEnumerator()` returns: `while e:MoveNext() do e.Current.Key ... end`.
pub struct NetEnumerator {
    entries: Rc<Vec<(JKey, JVal)>>,
    position: Cell<usize>,
}

unsafe impl Sync for NetEnumerator {}
crate::single_thread!(NetEnumerator);

impl UserData for NetEnumerator {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Current", |lua, this| {
            let index = this.position.get();
            if index == 0 || index > this.entries.len() {
                return Ok(Value::Nil);
            }
            let (key, value) = &this.entries[index - 1];
            Ok(Value::UserData(lua.create_userdata(NetPair {
                key: key.clone(),
                value: value.clone(),
            })?))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("MoveNext", |_, this, ()| {
            let next = this.position.get() + 1;
            if next > this.entries.len() {
                this.position.set(this.entries.len() + 1);
                return Ok(false);
            }
            this.position.set(next);
            Ok(true)
        });
    }
}

/// One `KeyValuePair<K,V>` handed out by `NetEnumerator.Current`.
pub struct NetPair {
    key: JKey,
    value: JVal,
}

unsafe impl Sync for NetPair {}
crate::single_thread!(NetPair);

impl UserData for NetPair {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Key", |lua, this| match &this.key {
            JKey::Str(s) => Ok(Value::String(lua.create_string(s)?)),
            JKey::Int(i) => Ok(Value::Integer(*i)),
        });
        fields.add_field_method_get("Value", |lua, this| this.value.to_lua(lua));
    }
}

/// A .NET array as NLua shows it: 0-based indexing and `.Length` (docs/data.md:11).
pub struct NetArray {
    values: Vec<JVal>,
}

unsafe impl Sync for NetArray {}
crate::single_thread!(NetArray);

impl UserData for NetArray {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Length", |_, this| Ok(this.values.len() as i64));
        // A `List<T>` shows `Count` (song-node children); the same 0-based storage serves both.
        fields.add_field_method_get("Count", |_, this| Ok(this.values.len() as i64));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: Value| {
            let index = match key {
                Value::Integer(i) => i,
                Value::Number(n) if n.fract() == 0.0 => n as i64,
                _ => return Ok(Value::Nil),
            };
            match usize::try_from(index).ok().and_then(|i| this.values.get(i)) {
                Some(value) => value.to_lua(lua),
                None => Err(mlua::Error::runtime(format!(
                    "Index was outside the bounds of the array ({index} of {}).",
                    this.values.len()
                ))),
            }
        });
    }
}

/// A .NET array or `List<T>` of Lua values (song nodes, strings): 0-based indexing, `.Length` for an
/// array and `.Count` for a list. NLua shows both members on every such object in the skin's code.
pub struct LuaArray {
    items: Vec<Value>,
}

unsafe impl Sync for LuaArray {}
crate::single_thread!(LuaArray);

impl UserData for LuaArray {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Length", |_, this| Ok(this.items.len() as i64));
        fields.add_field_method_get("Count", |_, this| Ok(this.items.len() as i64));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |_, this, key: Value| {
            let index = match key {
                Value::Integer(i) => i,
                Value::Number(n) if n.fract() == 0.0 => n as i64,
                _ => return Ok(Value::Nil),
            };
            match usize::try_from(index).ok().and_then(|i| this.items.get(i)) {
                Some(value) => Ok(value.clone()),
                None => Err(mlua::Error::runtime(format!(
                    "Index was outside the bounds of the array ({index} of {}).",
                    this.items.len()
                ))),
            }
        });
    }
}

/// The 0-based array (or list) of the given Lua values.
pub fn value_array(lua: &Lua, items: Vec<Value>) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(LuaArray { items })?))
}

/// `NET Dictionary` from entries (JSON objects/arrays, SQL rows, language maps).
pub fn net_dict(lua: &Lua, entries: Vec<(JKey, JVal)>) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(NetDict {
        entries: Rc::new(entries),
    })?))
}

/// `NET array` from values (`string[]`, `int[]`, `double[]`; 0-based + `.Length`).
pub fn net_array(lua: &Lua, values: Vec<JVal>) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(NetArray { values })?))
}

// ---- JsonNode (LoadJson) -------------------------------------------------------------------

/// A `System.Text.Json.Nodes.JsonNode`: object members by name, arrays 0-based, `.Count`.
pub struct JsonNode {
    value: serde_json::Value,
}

impl JsonNode {
    fn new(value: serde_json::Value) -> JsonNode {
        JsonNode { value }
    }

    fn get(&self, key: &Value) -> Option<&serde_json::Value> {
        match (&self.value, key) {
            (serde_json::Value::Object(map), Value::String(s)) => map.get(&s.to_string_lossy()),
            (serde_json::Value::Array(items), Value::Integer(i)) => {
                items.get(usize::try_from(*i).ok()?)
            }
            (serde_json::Value::Array(items), Value::Number(n)) if n.fract() == 0.0 => {
                items.get(usize::try_from(*n as i64).ok()?)
            }
            _ => None,
        }
    }

    fn count(&self) -> Option<i64> {
        match &self.value {
            serde_json::Value::Object(map) => Some(map.len() as i64),
            serde_json::Value::Array(items) => Some(items.len() as i64),
            _ => None,
        }
    }

    fn as_leaf(&self) -> &serde_json::Value {
        &self.value
    }

    /// The JSON tree behind the handle (LANG:AsLocalizationData re-reads it).
    pub fn value(&self) -> &serde_json::Value {
        &self.value
    }
}

impl UserData for JsonNode {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.count()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: Value| {
            if let Some(child) = this.get(&key) {
                // a JSON null is a null JsonNode reference in System.Text.Json.Nodes
                if child.is_null() {
                    return Ok(Value::Nil);
                }
                return Ok(Value::UserData(
                    lua.create_userdata(JsonNode::new(child.clone()))?,
                ));
            }
            Ok(Value::Nil)
        });
    }
}

fn json_node_value(lua: &Lua, value: &serde_json::Value) -> Result<Value> {
    Ok(Value::UserData(
        lua.create_userdata(JsonNode::new(value.clone()))?,
    ))
}

/// `ExtractNumber` (`LuaJsonLoader.cs:21-25`): null/non-numeric is 0, numeric text parses.
fn extract_number(value: &Value) -> f64 {
    match value {
        Value::Nil => 0.0,
        Value::Integer(i) => *i as f64,
        Value::Number(n) => *n,
        Value::String(s) => s.to_string_lossy().trim().parse().unwrap_or(0.0),
        Value::UserData(ud) => match ud.borrow::<JsonNode>() {
            Ok(node) => match node.as_leaf() {
                serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0),
                serde_json::Value::String(s) => s.trim().parse().unwrap_or(0.0),
                _ => 0.0,
            },
            Err(_) => 0.0,
        },
        _ => 0.0,
    }
}

/// `ExtractText` (`LuaJsonLoader.cs:27-31`): null is nil, anything else its text form.
fn extract_text(lua: &Lua, value: &Value) -> Result<Value> {
    let text = match value {
        Value::Nil => None,
        Value::String(s) => Some(s.to_string_lossy()),
        Value::Integer(i) => Some(i.to_string()),
        Value::Number(n) => Some(format_number(*n)),
        Value::Boolean(b) => Some(if *b { "True".into() } else { "False".into() }),
        Value::UserData(ud) => match ud.borrow::<JsonNode>() {
            Ok(node) => match node.as_leaf() {
                serde_json::Value::Null => None,
                serde_json::Value::String(s) => Some(s.clone()),
                other => Some(other.to_string()),
            },
            Err(_) => None,
        },
        _ => None,
    };
    match text {
        Some(text) => Ok(Value::String(lua.create_string(&text)?)),
        None => Ok(Value::Nil),
    }
}

// ---- files ---------------------------------------------------------------------------------

/// `File.ReadAllText` with BOM detection: UTF-8, BOM stripped, `None` when unreadable.
pub fn read_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

fn load_path(ctx: &Ctx, name: &str) -> PathBuf {
    if Path::new(name).is_absolute() {
        PathBuf::from(name)
    } else {
        ctx.dir().join(name)
    }
}

/// Newtonsoft `JToken.Parse` leniency: `//` and `/* */` comments and trailing commas are accepted
/// (`JsonTextReader` defaults; `CLang.GetCLang` explicitly skips comments and trailing commas).
pub fn parse_lenient(text: &str) -> Option<serde_json::Value> {
    let without_comments = strip_comments(text);
    serde_json::from_str(&strip_trailing_commas(&without_comments)).ok()
}

fn strip_comments(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn strip_trailing_commas(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in chars.iter().copied().enumerate() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            continue;
        }
        if c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn invalid_json(name: &str) -> mlua::Error {
    mlua::Error::runtime(format!("JSON could not be parsed from '{name}'"))
}

// ---- JSONLOADER / INILOADER ----------------------------------------------------------------

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let json = lua.create_table()?;

    let c = ctx.clone();
    json.set(
        "LoadJson",
        lua.create_function(move |lua, (_this, name): (Value, String)| {
            let path = load_path(&c, &name);
            let text = read_text(&path).ok_or_else(|| {
                mlua::Error::runtime(format!("Could not find file '{}'.", path.display()))
            })?;
            // JsonNode.Parse: no comments/trailing commas allowed
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| {
                mlua::Error::runtime(format!("'{}' is not valid JSON: {e}", path.display()))
            })?;
            json_node_value(lua, &value)
        })?,
    )?;

    json.set(
        "ExtractNumber",
        lua.create_function(move |_lua, (_this, value): (Value, Value)| {
            Ok(extract_number(&value))
        })?,
    )?;
    json.set(
        "ExtractText",
        lua.create_function(move |lua, (_this, value): (Value, Value)| extract_text(lua, &value))?,
    )?;

    let c = ctx.clone();
    json.set(
        "JsonParseFile",
        lua.create_function(move |lua, (_this, name): (Value, String)| {
            let path = load_path(&c, &name);
            let text = read_text(&path).ok_or_else(|| {
                mlua::Error::runtime(format!("Could not find file '{}'.", path.display()))
            })?;
            if text.trim().is_empty() {
                return net_dict(lua, Vec::new());
            }
            let value = parse_lenient(&text).ok_or_else(|| invalid_json(&name))?;
            root_object(lua, &name, &value)
        })?,
    )?;

    let c = ctx.clone();
    json.set(
        "JsonParseFileAny",
        lua.create_function(move |lua, (_this, name): (Value, String)| {
            let path = load_path(&c, &name);
            // FileExistsCached + blank check (LuaJsonLoader.cs:70-79): missing or blank is nil
            let Some(text) = read_text(&path) else {
                return Ok(Value::Nil);
            };
            if text.trim().is_empty() {
                return Ok(Value::Nil);
            }
            let value = parse_lenient(&text).ok_or_else(|| invalid_json(&name))?;
            any_value(lua, &value)
        })?,
    )?;

    json.set(
        "JsonParseString",
        lua.create_function(move |lua, (_this, text): (Value, String)| {
            if text.trim().is_empty() {
                return net_dict(lua, Vec::new());
            }
            let value = parse_lenient(&text).ok_or_else(|| invalid_json("<string>"))?;
            root_object(lua, "<string>", &value)
        })?,
    )?;

    json.set(
        "JsonParseStringAny",
        lua.create_function(move |lua, (_this, text): (Value, String)| {
            if text.trim().is_empty() {
                return Ok(Value::Nil);
            }
            match parse_lenient(&text) {
                Some(value) => any_value(lua, &value),
                None => Ok(Value::Nil),
            }
        })?,
    )?;

    json.set(
        "JsonGet",
        lua.create_function(move |lua, (_this, dict, key): (Value, Value, Value)| {
            let Value::UserData(ud) = dict else {
                return Ok(Value::Nil);
            };
            let Ok(dict) = ud.borrow::<NetDict>() else {
                return Ok(Value::Nil);
            };
            let Some(key) = JKey::from_lua(&key) else {
                return Ok(Value::Nil);
            };
            match dict.get(&key) {
                Some(value) => value.to_lua(lua),
                None => Ok(Value::Nil),
            }
        })?,
    )?;

    json.set(
        "JsonCount",
        lua.create_function(move |_lua, (_this, dict): (Value, Value)| {
            let Value::UserData(ud) = dict else {
                return Ok(0i64);
            };
            match ud.borrow::<NetDict>() {
                Ok(dict) => Ok(dict.len() as i64),
                Err(_) => Ok(0i64),
            }
        })?,
    )?;

    lua.globals().set("JSONLOADER", json)?;

    let ini = lua.create_table()?;
    let c = ctx.clone();
    ini.set(
        "LoadIni",
        lua.create_function(move |lua, (_this, name): (Value, String)| {
            let path = load_path(&c, &name);
            lua.create_userdata(IniHandle::load(&path))
        })?,
    )?;
    lua.globals().set("INILOADER", ini)
}

/// `AnyValue` keeps a scalar root as-is and wraps object/array roots as dictionaries.
fn any_value(lua: &Lua, value: &serde_json::Value) -> Result<Value> {
    JVal::from_json(value, true).to_lua(lua)
}

fn root_object(lua: &Lua, name: &str, value: &serde_json::Value) -> Result<Value> {
    if !value.is_object() {
        return Err(mlua::Error::runtime(format!(
            "JSON root is not an object: '{name}'"
        )));
    }
    any_value(lua, value)
}

// ---- INI handle ----------------------------------------------------------------------------

/// `LuaIni` (`LuaIniLoader.cs:3-67`): a flat key=value map with typed getters.
pub struct IniHandle {
    values: Vec<(String, String)>,
}

impl IniHandle {
    /// `LuaIniLoaderFunc.LoadIni` (:75-102): split each line on `=`, skip lines without one, a
    /// repeated key overwrites the earlier value.
    fn load(path: &Path) -> IniHandle {
        let mut values: Vec<(String, String)> = Vec::new();
        if let Some(text) = read_text(path) {
            for line in text.lines() {
                let mut parts = line.split('=');
                let Some(key) = parts.next() else { continue };
                let Some(value) = parts.next() else { continue };
                match values.iter_mut().find(|(k, _)| k == key) {
                    Some(entry) => entry.1 = value.to_string(),
                    None => values.push((key.to_string(), value.to_string())),
                }
            }
        }
        IniHandle { values }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// `GetInt` (:13-18): the default when missing, 0 when the text is not an `int`.
    fn int(&self, key: &str, default: i64) -> i64 {
        match self.get(key) {
            None => default,
            Some(text) => text.trim().parse::<i32>().map(i64::from).unwrap_or(0),
        }
    }

    fn double(&self, key: &str, default: f64) -> f64 {
        match self.get(key) {
            None => default,
            Some(text) => text.trim().parse::<f64>().unwrap_or(0.0),
        }
    }

    fn split(&self, key: &str) -> Option<Vec<&str>> {
        self.get(key).map(|text| text.split(',').collect())
    }
}

impl UserData for IniHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "GetBool",
            |_, this, (key, default): (String, Option<bool>)| {
                Ok(this.int(&key, if default.unwrap_or(false) { 1 } else { 0 }) == 1)
            },
        );
        methods.add_method(
            "GetInt",
            |_, this, (key, default): (String, Option<i64>)| {
                Ok(this.int(&key, default.unwrap_or(0)))
            },
        );
        methods.add_method(
            "GetDouble",
            |_, this, (key, default): (String, Option<f64>)| {
                Ok(this.double(&key, default.unwrap_or(0.0)))
            },
        );
        methods.add_method(
            "GetString",
            |lua, this, (key, default): (String, Option<String>)| {
                let text = this.get(&key).map(|s| s.to_string()).or(default);
                match text {
                    Some(text) => Ok(Value::String(lua.create_string(&text)?)),
                    None => Ok(Value::Nil),
                }
            },
        );
        methods.add_method("GetStringArray", |lua, this, key: String| {
            let values = this
                .split(&key)
                .unwrap_or_default()
                .into_iter()
                .map(|part| JVal::Str(part.to_string()))
                .collect();
            net_array(lua, values)
        });
        methods.add_method("GetIntArray", |lua, this, key: String| {
            let values = this
                .split(&key)
                .unwrap_or_default()
                .into_iter()
                .map(|part| JVal::Int(part.trim().parse::<i32>().map(i64::from).unwrap_or(0)))
                .collect();
            net_array(lua, values)
        });
        methods.add_method("GetDoubleArray", |lua, this, key: String| {
            let values = this
                .split(&key)
                .unwrap_or_default()
                .into_iter()
                .map(|part| JVal::Num(part.trim().parse::<f64>().unwrap_or(0.0)))
                .collect();
            net_array(lua, values)
        });
    }
}

/// Everything in this group is implemented (no read-only or desktop-only member is hidden here).
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}
