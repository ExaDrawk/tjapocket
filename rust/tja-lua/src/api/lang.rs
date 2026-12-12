//! LANG (`LuaLangFunc`, `src/Lua/Classes/LuaLocale.cs`) and the localization data it hands out.
//!
//! The game keeps one `CLang` per `Lang/<code>/lang.json` (`src/I18N/ILang.cs`,
//! `src/I18N/CLang.cs`) and the current code in `Config.ini` (`world.env().lang` here). The files
//! are JSON with comments and trailing commas (`CLang.GetCLang` explicitly allows both), so they
//! are read with the same lenient parser as JSONLOADER. `<exe>/Lang` is `DataPaths::set_lang_dir`;
//! unset, the `Lang` folder beside the skin's `System/` parent is used.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, MultiValue, Result, UserData, UserDataMethods, Value};

use crate::api::database::DataPaths;
use crate::api::json::{
    net_array, net_dict, parse_lenient, read_text, JKey, JVal, JsonNode, NetDict,
};
use crate::ctx::Ctx;

const DEFAULT_INVALID_KEY: &str = "KEY NOT FOUND: {0}";

/// Every `Lang/<code>/lang.json`, loaded once (CLangManager.EnsureLangs, `ILang.cs:12-24`).
#[derive(Default)]
pub struct LangState {
    files: RefCell<Option<Rc<Vec<LangFile>>>>,
}

unsafe impl Sync for LangState {}
crate::single_thread!(LangState);

struct LangFile {
    id: String,
    language: String,
    entries: BTreeMap<String, String>,
    invalid_key: String,
}

impl LangState {
    fn all(&self, ctx: &Ctx) -> Rc<Vec<LangFile>> {
        if let Some(files) = self.files.borrow().clone() {
            return files;
        }
        let loaded = Rc::new(load_all(ctx));
        *self.files.borrow_mut() = Some(loaded.clone());
        loaded
    }
}

fn lang_dir(ctx: &Ctx) -> Option<PathBuf> {
    let paths = ctx.world().state::<DataPaths>();
    if let Some(dir) = paths.lang_dir() {
        return Some(dir);
    }
    let env = ctx.world().env();
    let mut starts = vec![env.skin_dir.clone()];
    starts.extend(env.global_dir.clone());
    for start in starts {
        for ancestor in start.ancestors() {
            let candidate = ancestor.join("Lang");
            if has_language(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn has_language(folder: &Path) -> bool {
    let Ok(listing) = std::fs::read_dir(folder) else {
        return false;
    };
    listing
        .flatten()
        .any(|entry| entry.path().join("lang.json").is_file())
}

fn load_all(ctx: &Ctx) -> Vec<LangFile> {
    let Some(folder) = lang_dir(ctx) else {
        return Vec::new();
    };
    let Ok(listing) = std::fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut files: Vec<LangFile> = Vec::new();
    for entry in listing.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if let Some(file) = load_language(&path, &id) {
            files.push(file);
        }
    }
    // the C# order is the folder enumeration order; sorting keeps the language menu stable
    files.sort_by(|a, b| a.id.cmp(&b.id));
    files
}

fn load_language(folder: &Path, id: &str) -> Option<LangFile> {
    let text = read_text(&folder.join("lang.json"))?;
    let value = parse_lenient(&text)?;
    let object = value.as_object()?;
    let language = object
        .get("Language")
        .and_then(|v| v.as_str())
        .unwrap_or(id)
        .to_string();
    let invalid_key = object
        .get("InvalidKey")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_INVALID_KEY)
        .to_string();
    let entries = object
        .get("Entries")
        .and_then(|v| v.as_object())
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| Some((key.clone(), json_text(value)?)))
                .collect()
        })
        .unwrap_or_default();
    Some(LangFile {
        id: id.to_string(),
        language,
        entries,
        invalid_key,
    })
}

fn json_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn current<'a>(files: &'a [LangFile], ctx: &Ctx) -> Option<&'a LangFile> {
    let id = ctx.world().env().lang.clone();
    files
        .iter()
        .find(|f| f.id == id)
        .or_else(|| files.iter().find(|f| f.id == "en"))
        .or_else(|| files.first())
}

fn entry(file: &LangFile, key: &str) -> Option<String> {
    file.entries.get(key).cloned()
}

fn missing_key(file: Option<&LangFile>, key: &str) -> String {
    let invalid = file
        .map(|f| f.invalid_key.clone())
        .unwrap_or_else(|| DEFAULT_INVALID_KEY.to_string());
    dotnet_format(&invalid, &[key.to_string()]).unwrap_or(invalid)
}

fn get_string(ctx: &Ctx, key: &str, args: &MultiValue) -> String {
    let texts: Vec<String> = args.iter().map(arg_text).collect();
    lang_format(ctx, key, &texts)
}

/// `CLangManager.GetString(key, args)` for Rust callers: the current language's template, formatted with
/// the arguments, or the missing-key text.
pub fn lang_format(ctx: &Ctx, key: &str, args: &[String]) -> String {
    let files = ctx.world().state::<LangState>().all(ctx);
    let file = current(&files, ctx);
    match file.and_then(|f| entry(f, key)) {
        Some(template) => dotnet_format(&template, args).unwrap_or(template),
        None => missing_key(file, key),
    }
}

fn arg_text(value: &Value) -> String {
    match value {
        Value::Nil => String::new(),
        Value::Boolean(b) => (if *b { "True" } else { "False" }).to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Number(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Value::String(s) => s.to_string_lossy(),
        other => other.type_name().to_string(),
    }
}

/// `String.Format` for the `{0}` / `{1}` templates in lang.json: `{{` and `}}` are literal braces.
/// A malformed template returns `None`, which the caller answers with the template unchanged
/// (C# `SafeFormat` catches the FormatException, `ObjectExtensions.cs:202-208`).
fn dotnet_format(template: &str, args: &[String]) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let mut spec = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    spec.push(c);
                }
                if !closed {
                    return None;
                }
                let index = match spec.split_once(':') {
                    Some((index, _format)) => index,
                    None => spec.as_str(),
                };
                let index: usize = index.trim().parse().ok()?;
                out.push_str(args.get(index)?);
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    out.push('}');
                    continue;
                }
                return None;
            }
            c => out.push(c),
        }
    }
    Some(out)
}

/// `Exam.Type` (`src/Songs/Dan-C.cs`) to the `DAN_CONDITION_NAME_*` keys of `CLang.GetExamName`
/// (`CLang.cs:95-122`); every unlisted value names the gauge condition.
fn exam_key(exam: i64) -> &'static str {
    match exam {
        1 => "DAN_CONDITION_NAME_GOOD",
        2 => "DAN_CONDITION_NAME_OK",
        3 => "DAN_CONDITION_NAME_BAD",
        4 => "DAN_CONDITION_NAME_SCORE",
        5 => "DAN_CONDITION_NAME_ROLL",
        6 => "DAN_CONDITION_NAME_HIT",
        7 => "DAN_CONDITION_NAME_COMBO",
        8 => "DAN_CONDITION_NAME_ACCURACY",
        9 => "DAN_CONDITION_NAME_ADLIB",
        10 => "DAN_CONDITION_NAME_BOMB",
        _ => "DAN_CONDITION_NAME_SOUL",
    }
}

fn exam_name(ctx: &Ctx, exam: i64) -> String {
    let files = ctx.world().state::<LangState>().all(ctx);
    let file = current(&files, ctx);
    let key = exam_key(exam);
    match file.and_then(|f| entry(f, key)) {
        Some(text) => text,
        None => missing_key(file, key),
    }
}

fn language_value(exam: Value) -> i64 {
    match exam {
        Value::Integer(i) => i,
        Value::Number(n) if n.fract() == 0.0 => n as i64,
        Value::String(s) => s.to_string_lossy().trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn jval_text(value: &JVal) -> String {
    match value {
        JVal::Null => String::new(),
        JVal::Bool(b) => (if *b { "True" } else { "False" }).to_string(),
        JVal::Int(i) => i.to_string(),
        JVal::Num(n) => format!("{n}"),
        JVal::Str(s) => s.clone(),
        JVal::Dict(_) => String::new(),
    }
}

/// `CLocalizationData` (`src/Components/CLocalizationData.cs`): per-language strings with
/// `GetString()` picking the current language, then `"default"`.
pub struct Localization {
    ctx: Ctx,
    strings: RefCell<Vec<(String, String)>>,
}

unsafe impl Sync for Localization {}
crate::single_thread!(Localization);

impl Localization {
    fn new(ctx: &Ctx, strings: Vec<(String, String)>) -> Localization {
        Localization {
            ctx: ctx.clone(),
            strings: RefCell::new(strings),
        }
    }
}

impl UserData for Localization {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetAllStrings", |lua, this, ()| {
            let values = this
                .strings
                .borrow()
                .iter()
                .map(|(_, value)| JVal::Str(value.clone()))
                .collect();
            net_array(lua, values)
        });
        methods.add_method("GetString", |_, this, default: Option<String>| {
            let lang = this.ctx.world().env().lang.clone();
            let strings = this.strings.borrow();
            let found = strings
                .iter()
                .find(|(code, _)| *code == lang)
                .or_else(|| strings.iter().find(|(code, _)| code == "default"))
                .map(|(_, value)| value.clone());
            Ok(found.or(default).unwrap_or_default())
        });
        methods.add_method("SetString", |_, this, (lang, value): (String, String)| {
            let mut strings = this.strings.borrow_mut();
            match strings.iter_mut().find(|(code, _)| *code == lang) {
                Some(entry) => entry.1 = value,
                None => strings.push((lang, value)),
            }
            Ok(())
        });
    }
}

fn strings_from_object(map: &serde_json::Map<String, serde_json::Value>) -> Vec<(String, String)> {
    map.iter()
        .filter_map(|(key, value)| Some((key.clone(), json_text(value)?)))
        .collect()
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "GetString",
        lua.create_function(
            move |lua, (_this, key, args): (Value, String, MultiValue)| {
                let text = get_string(&c, &key, &args);
                Ok(Value::String(lua.create_string(&text)?))
            },
        )?,
    )?;

    // LuaLangFunc.ChangeLanguage (:11-19): only a known, different code changes the language.
    // C# then runs reloadLanguage in every script (`CLuaScript.tReloadLanguage`); the module
    // registry does not expose that call here yet, see the report.
    let c = ctx.clone();
    table.set(
        "ChangeLanguage",
        lua.create_function(move |_, (_this, id): (Value, String)| {
            let files = c.world().state::<LangState>().all(&c);
            if files.iter().any(|f| f.id == id) && c.world().env().lang != id {
                c.world().env_mut().lang = id;
                return Ok(true);
            }
            Ok(false)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetLanguageIds",
        lua.create_function(move |lua, _this: Value| {
            let files = c.world().state::<LangState>().all(&c);
            net_array(lua, files.iter().map(|f| JVal::Str(f.id.clone())).collect())
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetLanguageNames",
        lua.create_function(move |lua, _this: Value| {
            let files = c.world().state::<LangState>().all(&c);
            net_array(
                lua,
                files
                    .iter()
                    .map(|f| JVal::Str(f.language.clone()))
                    .collect(),
            )
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetAvailableLanguages",
        lua.create_function(move |lua, _this: Value| {
            let files = c.world().state::<LangState>().all(&c);
            let entries = files
                .iter()
                .map(|f| (JKey::Str(f.id.clone()), JVal::Str(f.language.clone())))
                .collect();
            net_dict(lua, entries)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetLanguageId",
        lua.create_function(move |lua, _this: Value| {
            Ok(Value::String(
                lua.create_string(c.world().env().lang.as_str())?,
            ))
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "GetExamName",
        lua.create_function(move |lua, (_this, exam): (Value, Value)| {
            Ok(Value::String(
                lua.create_string(exam_name(&c, language_value(exam)))?,
            ))
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "AsLocalizationData",
        lua.create_function(move |lua, (_this, node): (Value, Value)| {
            let strings = match node {
                Value::UserData(ud) => match ud.borrow::<JsonNode>() {
                    Ok(node) => node
                        .value()
                        .as_object()
                        .and_then(|object| object.get("strings"))
                        .and_then(|strings| strings.as_object())
                        .map(strings_from_object)
                        .unwrap_or_default(),
                    Err(_) => Vec::new(),
                },
                _ => Vec::new(),
            };
            lua.create_userdata(Localization::new(&c, strings))
                .map(Value::UserData)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "FromDict",
        lua.create_function(move |lua, (_this, dict): (Value, Value)| {
            let strings = match dict {
                Value::UserData(ud) => match ud.borrow::<NetDict>() {
                    Ok(dict) => dict
                        .entries()
                        .iter()
                        .filter_map(|(key, value)| match key {
                            JKey::Str(key) => Some((key.clone(), jval_text(value))),
                            JKey::Int(_) => None,
                        })
                        .collect(),
                    Err(_) => Vec::new(),
                },
                _ => Vec::new(),
            };
            lua.create_userdata(Localization::new(&c, strings))
                .map(Value::UserData)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "FromString",
        lua.create_function(move |lua, (_this, text): (Value, String)| {
            let strings = parse_lenient(&text)
                .as_ref()
                .and_then(|value| value.as_object())
                .map(
                    |object| match object.get("strings").and_then(|s| s.as_object()) {
                        Some(strings) => strings_from_object(strings),
                        None => strings_from_object(object),
                    },
                )
                .unwrap_or_default();
            lua.create_userdata(Localization::new(&c, strings))
                .map(Value::UserData)
        })?,
    )?;

    lua.globals().set("LANG", table)
}

pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}
