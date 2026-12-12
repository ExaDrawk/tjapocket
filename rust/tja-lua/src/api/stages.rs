//! STAGES (LuaStagesFunc): a stage's namespace/resolution declaration and the namespace listing.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{Lua, Result, Table, Value};

use crate::ctx::{Ctx, ScriptKind};
use crate::lifecycle::{ModuleRegistryState, StageDeclaration};

const MAX_INFO_DEPTH: usize = 8;

/// Hands the declaration of the stage being constructed to its `STAGES` table (the stage's script
/// chunk may call `STAGES:SetResolution` at its top, before the stage object exists).
#[derive(Default)]
pub struct StagesState {
    pending: RefCell<Option<Rc<StageDeclaration>>>,
}
crate::single_thread!(StagesState);

impl StagesState {
    pub fn register_pending(&self, declaration: Rc<StageDeclaration>) {
        *self.pending.borrow_mut() = Some(declaration);
    }
    pub fn clear_pending(&self) {
        *self.pending.borrow_mut() = None;
    }
    fn pending(&self) -> Option<Rc<StageDeclaration>> {
        self.pending.borrow().clone()
    }
}

/// A Lua table copied as plain data (strings, numbers, booleans, tables of them).
fn copy_table(table: &Table, depth: usize) -> Option<serde_json::Value> {
    if depth >= MAX_INFO_DEPTH {
        return None;
    }
    let mut map = serde_json::Map::new();
    for pair in table.pairs::<Value, Value>() {
        let Ok((key, value)) = pair else { continue };
        let key = match key {
            Value::String(s) => s.to_string_lossy(),
            Value::Integer(i) => i.to_string(),
            Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => (n as i64).to_string(),
            _ => continue,
        };
        let value = match value {
            Value::String(s) => serde_json::Value::String(s.to_string_lossy()),
            Value::Boolean(b) => serde_json::Value::Bool(b),
            Value::Integer(i) => serde_json::Value::from(i),
            Value::Number(n) => serde_json::Value::from(n),
            Value::Table(t) => match copy_table(&t, depth + 1) {
                Some(v) => v,
                None => continue,
            },
            _ => continue,
        };
        map.insert(key, value);
    }
    Some(serde_json::Value::Object(map))
}

fn to_table(lua: &Lua, value: &serde_json::Value, depth: usize) -> Result<Value> {
    Ok(match value {
        serde_json::Value::String(s) => Value::String(lua.create_string(s)?),
        serde_json::Value::Bool(b) => Value::Boolean(*b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Number(n.as_f64().unwrap_or(0.0)),
        },
        serde_json::Value::Object(map) if depth < MAX_INFO_DEPTH => {
            let table = lua.create_table()?;
            for (k, v) in map {
                let key: Value = match k.parse::<i64>() {
                    Ok(i) => Value::Integer(i),
                    Err(_) => Value::String(lua.create_string(k)?),
                };
                table.set(key, to_table(lua, v, depth + 1)?)?;
            }
            Value::Table(table)
        }
        _ => Value::Nil,
    })
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;
    // only a stage has a namespace/resolution; in another module the calls do nothing and return false
    let declaration = if ctx.info().kind == ScriptKind::Stage {
        ctx.world().state::<StagesState>().pending()
    } else {
        None
    };

    let d = crate::Local::new(declaration.clone());
    table.set(
        "SetNamespace",
        lua.create_function(
            move |_, (_this, ns, info): (Value, Option<String>, Option<Table>)| {
                let Some(d) = d.get() else { return Ok(false) };
                let ns = ns.unwrap_or_default();
                let info = if ns.is_empty() {
                    None
                } else {
                    info.and_then(|t| copy_table(&t, 0))
                };
                *d.namespace.borrow_mut() = ns;
                *d.info.borrow_mut() = info;
                Ok(true)
            },
        )?,
    )?;

    let d = crate::Local::new(declaration);
    table.set(
        "SetResolution",
        lua.create_function(move |_, (_this, width, height): (Value, f64, f64)| {
            let Some(d) = d.get() else { return Ok(false) };
            let set = width > 0.0 && height > 0.0;
            d.resolution.set(if set {
                (width.round() as u32, height.round() as u32)
            } else {
                (0, 0)
            });
            Ok(true)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "ListNamespace",
        lua.create_function(move |lua, (_this, ns): (Value, Option<String>)| {
            let ns = ns.unwrap_or_default();
            let list = lua.create_table()?;
            let state = c.world().state::<ModuleRegistryState>();
            let mut names: Vec<String> = state
                .skin_stages
                .borrow()
                .keys()
                .chain(state.global_stages.borrow().keys())
                .cloned()
                .collect();
            names.sort();
            names.dedup();
            let mut index = 1;
            for name in names {
                // the stage Exit("stage", name) from this module would open, listed when it declared the namespace
                let Some(stage) = state.get_stage(&name, c.info().from_global) else {
                    continue;
                };
                // a running stage is borrowed: its declaration is read through the shared handle instead
                let Ok(stage) = stage.try_borrow() else {
                    continue;
                };
                if ns.is_empty() || *stage.declaration.namespace.borrow() != ns {
                    continue;
                }
                let entry = lua.create_table()?;
                entry.set("name", stage.name.as_str())?;
                entry.set("isGlobal", stage.is_global)?;
                let info = match stage.declaration.info.borrow().as_ref() {
                    Some(v) => to_table(lua, v, 0)?,
                    None => Value::Table(lua.create_table()?),
                };
                entry.set("info", info)?;
                list.set(index, entry)?;
                index += 1;
            }
            Ok(list)
        })?,
    )?;
    lua.globals().set("STAGES", table)
}
