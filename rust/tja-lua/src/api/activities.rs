//! ACTIVITY / ROACTIVITY handles and MODICONS.
//!
//! `LuaActivityFunc`/`LuaROActivityFunc` name a loaded `Modules/Activities` or `Modules/ROActivities`
//! module and hand out a Lua handle (`LuaActivityWrapper`/`LuaROActivityWrapper`) whose members call
//! straight into that module's own Lua state: `Activate`, `Deactivate`, `Draw`, `Update`, `Call`,
//! `IsActive`, `IsCrashed` (and `IsGlobal`, `DisposeActivity`).
//!
//! A handle lives in the *calling* script's state, so every argument and return value crosses Lua
//! states here. C# passes `object[]` through NLua untouched; this port copies plain values and tables
//! and drops values that belong to their state (functions, threads, userdata), logging it once.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use mlua::{Function, Lua, MultiValue, Result, UserData, UserDataFields, UserDataMethods, Value};

use crate::ctx::Ctx;
use crate::modules::{ModuleHandle, ModuleShared, ModuleStore};
use crate::world::World;

/// How deep a table is copied across states. Skins pass small option/position tables through a
/// handle; a deeper one is cut off (and logged) instead of walking a whole song list.
const MAX_CROSS_DEPTH: usize = 8;

/// `LuaROActivityWrapper.EnterSkinResolution`: a skin module opened from a stage drawn in a
/// resolution of its own (`STAGES:SetResolution`) keeps drawing in the skin's resolution; a global
/// module stays in its caller's (LuaROActivityWrapper.cs:92-102).
pub struct SkinResolution {
    world: Rc<World>,
    previous: Option<(u32, u32)>,
}

impl SkinResolution {
    pub fn push(world: &Rc<World>, is_global: bool) -> SkinResolution {
        let base = world.env().resolution;
        let current = world.logical_resolution();
        if is_global || current == base {
            return SkinResolution {
                world: world.clone(),
                previous: None,
            };
        }
        world.set_logical_resolution(base);
        SkinResolution {
            world: world.clone(),
            previous: Some(current),
        }
    }
}

impl Drop for SkinResolution {
    fn drop(&mut self) {
        if let Some(previous) = self.previous {
            self.world.set_logical_resolution(previous);
        }
    }
}

/// One module of another Lua state, as a Lua handle (`LuaROActivityWrapper`).
pub struct ActivityHandle {
    world: Rc<World>,
    module: ModuleHandle,
    shared: Rc<ModuleShared>,
    is_global: bool,
    /// `Modules/.../<name>` for the cross-state log lines.
    label: String,
}

crate::single_thread!(ActivityHandle);
// mlua's userdata bounds ask for both marks; still one thread (see lib.rs `single_thread!`).
unsafe impl Sync for ActivityHandle {}

enum Call {
    Activate,
    Deactivate,
    Update,
    Draw,
    /// `Call(name, ...)`: a global function of the module's script.
    Named(String),
}

impl ActivityHandle {
    fn new(world: Rc<World>, module: ModuleHandle) -> ActivityHandle {
        let (shared, is_global, label) = match module.try_borrow() {
            Ok(module) => (module.shared.clone(), module.is_global, module.name.clone()),
            Err(_) => (Rc::new(ModuleShared::default()), false, String::new()),
        };
        ActivityHandle {
            world,
            module,
            shared,
            is_global,
            label,
        }
    }

    fn is_crashed(&self) -> bool {
        match self.module.try_borrow() {
            Ok(module) => module.is_crashed(),
            Err(_) => self.shared.crashed.get(),
        }
    }

    /// Runs one member in the module's state and hands its multiple returns back to the caller.
    fn invoke(&self, caller: &Lua, call: Call, args: MultiValue) -> Result<MultiValue> {
        // C# wraps Activate/Deactivate/Draw/Update (but not Call) in EnterSkinResolution
        let _resolution = SkinResolution::push(&self.world, self.is_global);
        let Ok(mut module) = self.module.try_borrow_mut() else {
            // the module's own script is running and called back into itself: nothing to do
            return Ok(MultiValue::new());
        };
        let state = module.vm.lua.clone();
        let mut carried = MultiValue::with_capacity(args.len());
        for value in args {
            carried.push_back(self.to_state(&state, &value)?);
        }
        let result = match call {
            Call::Activate => module.activate(carried),
            Call::Deactivate => module.deactivate(carried),
            Call::Update => module.update(carried),
            Call::Draw => module.draw(carried),
            Call::Named(name) => module.call(&name, carried),
        };
        match result {
            Some(values) => self.back_to_caller(caller, values),
            None => Ok(MultiValue::new()),
        }
    }

    // ---- values between the caller's state and the module's state --------------------------

    fn to_state(&self, target: &Lua, value: &Value) -> Result<Value> {
        let mut seen = HashSet::new();
        self.copy_into(target, value, 0, &mut seen)
    }

    fn copy_into(
        &self,
        target: &Lua,
        value: &Value,
        depth: usize,
        seen: &mut HashSet<usize>,
    ) -> Result<Value> {
        Ok(match value {
            Value::Nil => Value::Nil,
            Value::Boolean(b) => Value::Boolean(*b),
            Value::Integer(i) => Value::Integer(*i),
            Value::Number(n) => Value::Number(*n),
            Value::String(s) => Value::String(target.create_string(s.as_bytes())?),
            Value::Table(_) if depth >= MAX_CROSS_DEPTH => {
                self.dropped("a table nested deeper than the copy limit");
                Value::Nil
            }
            Value::Table(table) => {
                let pointer = table.to_pointer() as usize;
                if !seen.insert(pointer) {
                    Value::Nil
                } else {
                    let copy = target.create_table()?;
                    for pair in table.clone().pairs::<Value, Value>() {
                        let Ok((key, item)) = pair else { continue };
                        let key = self.copy_into(target, &key, depth + 1, seen)?;
                        let item = self.copy_into(target, &item, depth + 1, seen)?;
                        if !matches!(key, Value::Nil) {
                            copy.set(key, item)?;
                        }
                    }
                    seen.remove(&pointer);
                    Value::Table(copy)
                }
            }
            other => {
                self.dropped(&format!("a {}", other.type_name()));
                Value::Nil
            }
        })
    }

    fn back_to_caller(&self, caller: &Lua, values: MultiValue) -> Result<MultiValue> {
        let mut out = MultiValue::with_capacity(values.len());
        let mut seen = HashSet::new();
        for value in values {
            let copy = self.copy_into(caller, &value, 0, &mut seen)?;
            out.push_back(copy);
        }
        Ok(out)
    }

    /// A value that cannot leave its Lua state. C# would hand the very object over; here it becomes
    /// nil, which the caller's own nil checks handle, and the drop is logged once.
    fn dropped(&self, what: &str) {
        let key = format!("{}:{what}", self.label);
        let state = self.world.state::<CrossStateLog>();
        if state.seen.borrow_mut().insert(key) {
            self.world.log(format!(
                "{}: {what} value cannot cross Lua states and was passed as nil",
                self.label
            ));
        }
    }
}

/// Keys already warned about by [`ActivityHandle::dropped`].
#[derive(Default)]
struct CrossStateLog {
    seen: RefCell<HashSet<String>>,
}

crate::single_thread!(CrossStateLog);

impl UserData for ActivityHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // `public bool IsActive => lcActScript?.IsActive() ?? false`
        fields.add_field_method_get("IsActive", |_, this| Ok(this.shared.active.get()));
        // `public bool IsCrashed => lcActScript?.bCrashed ?? true` (a module that failed to load)
        fields.add_field_method_get("IsCrashed", |_, this| Ok(this.is_crashed()));
        // `public bool IsGlobal { get; ... }`
        fields.add_field_method_get("IsGlobal", |_, this| Ok(this.is_global));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Activate", |lua, this, args: MultiValue| {
            this.invoke(lua, Call::Activate, args)
        });
        methods.add_method("Deactivate", |lua, this, args: MultiValue| {
            this.invoke(lua, Call::Deactivate, args)
        });
        // `Update(params object[] args) => Update(FDK.Game.TimeMs, args)`
        methods.add_method("Update", |lua, this, args: MultiValue| {
            this.invoke(lua, Call::Update, args)
        });
        methods.add_method("Draw", |lua, this, args: MultiValue| {
            this.invoke(lua, Call::Draw, args)
        });
        methods.add_method("Call", |lua, this, mut args: MultiValue| {
            match args.pop_front() {
                Some(Value::String(name)) => {
                    this.invoke(lua, Call::Named(name.to_string_lossy()), args)
                }
                _ => Ok(MultiValue::new()),
            }
        });
        methods.add_method("DisposeActivity", |_, this, ()| {
            if let Ok(mut module) = this.module.try_borrow_mut() {
                module.vm.dispose();
            }
            Ok(())
        });
    }
}

// ---- globals -----------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Lookup {
    Activity,
    ROActivity,
}

/// The name → handle lookup shared by `ACTIVITY:GetActivity`, `ACTIVITY:GetROActivity` and
/// `ROACTIVITY:GetROActivity`: the skin's module first, unless the calling script is a global one.
fn lookup_function(
    lua: &Lua,
    world: &Rc<World>,
    prefer_global: bool,
    lookup: Lookup,
) -> Result<Function> {
    let world = crate::Local::new(world.clone());
    lua.create_function(move |lua, (_this, name): (Value, Option<String>)| {
        let Some(name) = name else {
            return Ok(Value::Nil);
        };
        let world = world.get();
        let store = world.state::<ModuleStore>();
        let module = match lookup {
            Lookup::Activity => store.activity(&name, prefer_global),
            Lookup::ROActivity => store.roactivity(&name, prefer_global),
        };
        match module {
            Some(module) => Ok(Value::UserData(
                lua.create_userdata(ActivityHandle::new(world.clone(), module))?,
            )),
            None => Ok(Value::Nil),
        }
    })
}

/// `MODICONS:Draw(player, x, y, alpha = 255)` (Classes/LuaModIconsFunc.cs:9-13): activates the
/// `modicons` ROActivity once, then draws it with the menu layout.
fn install_modicons(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let world = crate::Local::new(ctx.world().clone());
    let table = lua.create_table()?;
    table.set(
        "Draw",
        // a `:` call passes MODICONS itself as the first argument (NLua instance method)
        lua.create_function(move |_, (_this, args): (Value, mlua::Variadic<Value>)| {
            let arg = |i: usize, default: i64| args.get(i).map_or(default, int_arg);
            let player = arg(0, 0);
            let x = arg(1, 0);
            let y = arg(2, 0);
            let alpha = arg(3, 255);

            let world = world.get();
            // `LuaROActivityWrapper.GetROActivity("modicons")` — no preferGlobal: the skin's first
            let store = world.state::<ModuleStore>();
            let Some(module) = store.roactivity("modicons", false) else {
                return Ok(());
            };
            let is_global = module
                .try_borrow()
                .map(|module| module.is_global)
                .unwrap_or(false);

            {
                let _resolution = SkinResolution::push(world, is_global);
                if let Ok(mut module) = module.try_borrow_mut() {
                    // `if (ro != null && !ro.IsActive) ro.Activate();`
                    if !module.shared.active.get() {
                        module.activate(());
                    }
                }
            }
            {
                let _resolution = SkinResolution::push(world, is_global);
                if let Ok(mut module) = module.try_borrow_mut() {
                    // `ro?.Draw(x, y, player, "menu", alpha)` — built in the module's own state
                    let state = module.vm.lua.clone();
                    let mut draw = MultiValue::with_capacity(5);
                    draw.push_back(Value::Integer(x));
                    draw.push_back(Value::Integer(y));
                    draw.push_back(Value::Integer(player));
                    draw.push_back(Value::String(state.create_string("menu")?));
                    draw.push_back(Value::Integer(alpha));
                    module.draw(draw);
                }
            }
            Ok(())
        })?,
    )?;
    lua.globals().set("MODICONS", table)
}

/// A C# `int` parameter: numbers and numeric strings convert like `lua_tointeger` (truncating).
fn int_arg(value: &Value) -> i64 {
    match value {
        Value::Integer(i) => *i,
        Value::Number(n) => *n as i64,
        Value::String(s) => s
            .to_str()
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .map_or(0, |n| n as i64),
        _ => 0,
    }
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let world = ctx.world().clone();
    let prefer_global = ctx.info().from_global;

    // ROACTIVITY exists in every script (LuaROActivityFunc)
    let roactivity = lua.create_table()?;
    roactivity.set(
        "GetROActivity",
        lookup_function(lua, &world, prefer_global, Lookup::ROActivity)?,
    )?;
    lua.globals().set("ROACTIVITY", roactivity.clone())?;

    // `ACTIVITY` is nil in read-only scripts (ROActivities, backgrounds); its type also has
    // `GetROActivity` because LuaActivityFunc extends LuaROActivityFunc (CLuaScript.cs:470-472)
    if ctx.writable() {
        let activity = lua.create_table()?;
        activity.set(
            "GetActivity",
            lookup_function(lua, &world, prefer_global, Lookup::Activity)?,
        )?;
        activity.set(
            "GetROActivity",
            roactivity.get::<Function>("GetROActivity")?,
        )?;
        lua.globals().set("ACTIVITY", activity)?;
    } else {
        lua.globals().set("ACTIVITY", Value::Nil)?;
    }

    install_modicons(lua, ctx)
}
