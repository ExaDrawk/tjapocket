//! COUNTER (`LuaCounter` / `LuaCounterFunc`, `OpenTaiko/src/Lua/Classes/LuaCounter.cs`).
//!
//! Time base: `OpenTaiko.FPS.DeltaTime` (`FDK/src/00.Common/CFPS.cs:39`) is advanced per `Tick`
//! by the frame delta, so the port reads `world.delta_time()` on every tick (`world.time_ms()`
//! is the same clock; the counter only needs the delta). The easing is HEasingMethods
//! (`OpenTaiko/src/Helpers/HEasingMethods.cs`) ported formula by formula.
//!
//! The handle is a Lua table (the C# object's `Begin`/`End`/`Interval`/`Value` are writable from
//! Lua, and `Value` applies the easing on read); its state lives in this module behind a captured
//! `Rc<RefCell<..>>`, so callbacks can re-enter the counter exactly like C# (`Stop` inside a
//! listener and so on).

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

use mlua::{Lua, Result, Table, Value};

use crate::ctx::Ctx;
use crate::Local;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EaseType {
    In,
    Out,
    InOut,
    OutIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EaseFunction {
    Linear,
    Sine,
    Quad,
    Cubic,
    Quart,
    Quint,
    Expo,
    Circ,
    Elastic,
    Back,
    Bounce,
}

impl EaseType {
    /// `Enum.TryParse<EEaseType>(type, true, ...)` (names case-insensitive, numbers accepted).
    fn parse(value: &str) -> Option<EaseType> {
        match value.trim().to_ascii_uppercase().as_str() {
            "IN" => Some(EaseType::In),
            "OUT" => Some(EaseType::Out),
            "INOUT" => Some(EaseType::InOut),
            "OUTIN" => Some(EaseType::OutIn),
            other => match other.parse::<i64>().ok()? {
                0 => Some(EaseType::In),
                1 => Some(EaseType::Out),
                2 => Some(EaseType::InOut),
                3 => Some(EaseType::OutIn),
                _ => None,
            },
        }
    }
}

impl EaseFunction {
    /// `Enum.TryParse<EEaseFunction>(function, true, ...)` (names case-insensitive, numbers accepted).
    fn parse(value: &str) -> Option<EaseFunction> {
        const NAMES: [&str; 11] = [
            "LINEAR", "SINE", "QUAD", "CUBIC", "QUART", "QUINT", "EXPO", "CIRC", "ELASTIC", "BACK",
            "BOUNCE",
        ];
        if let Some(index) = NAMES
            .iter()
            .position(|n| *n == value.trim().to_ascii_uppercase())
        {
            return Self::from_index(index);
        }
        value
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(Self::from_index)
    }
    fn from_index(index: usize) -> Option<EaseFunction> {
        const ALL: [EaseFunction; 11] = [
            EaseFunction::Linear,
            EaseFunction::Sine,
            EaseFunction::Quad,
            EaseFunction::Cubic,
            EaseFunction::Quart,
            EaseFunction::Quint,
            EaseFunction::Expo,
            EaseFunction::Circ,
            EaseFunction::Elastic,
            EaseFunction::Back,
            EaseFunction::Bounce,
        ];
        ALL.get(index).copied()
    }
}

/// One of the `_easeMethods` functions (`HEasingMethods.cs:51-107`).
fn ease_base(function: EaseFunction, x: f64) -> f64 {
    match function {
        EaseFunction::Linear => x,
        EaseFunction::Sine => 1.0 - (x * PI / 2.0).cos(),
        EaseFunction::Quad => x * x,
        EaseFunction::Cubic => x * x * x,
        EaseFunction::Quart => x * x * x * x,
        EaseFunction::Quint => x * x * x * x * x,
        EaseFunction::Expo => {
            if x == 0.0 {
                0.0
            } else {
                2f64.powf(10.0 * (x - 1.0))
            }
        }
        EaseFunction::Circ => 1.0 - (1.0 - x.powi(2)).sqrt(),
        EaseFunction::Elastic => {
            if x == 0.0 || x == 1.0 {
                x
            } else {
                const C4: f64 = 2.0 * PI / 3.0;
                -2f64.powf(10.0 * x - 10.0) * ((x * 10.0 - 10.75) * C4).sin()
            }
        }
        EaseFunction::Back => x * x * (2.7 * x - 1.7),
        EaseFunction::Bounce => {
            // the current HEasingMethods port adds the offsets to c2*x*x (no shift)
            const C1: f64 = 2.75;
            const C2: f64 = 7.5625;
            let c3 = x * x;
            if x < 1.0 / C1 {
                C2 * c3
            } else if x < 2.0 / C1 {
                C2 * c3 + 0.75
            } else if x < 2.5 / C1 {
                C2 * c3 + 0.9375
            } else {
                C2 * c3 + 0.984375
            }
        }
    }
}

/// `HEasingMethods.tCalculateEaseNorm` (`HEasingMethods.cs:321-333`).
fn ease_norm(kind: EaseType, function: EaseFunction, ratio: f64) -> f64 {
    let f = |x: f64| ease_base(function, x);
    match kind {
        EaseType::In => f(ratio),
        EaseType::Out => 1.0 - f(1.0 - ratio),
        EaseType::InOut => {
            if ratio < 0.5 {
                0.5 * f(ratio * 2.0)
            } else {
                0.5 * (1.0 - f((1.0 - ratio) * 2.0)) + 0.5
            }
        }
        EaseType::OutIn => {
            if ratio < 0.5 {
                0.5 * (1.0 - f((1.0 - ratio) * 2.0))
            } else {
                0.5 * (1.0 - (1.0 - f(1.0 - (1.0 - ratio) * 2.0))) + 0.5
            }
        }
    }
}

struct CounterState {
    begin: f64,
    end: f64,
    interval: f64,
    /// `_rawValue`: linear, before the easing.
    raw: f64,
    ticking: bool,
    looping: bool,
    bounce: bool,
    ease_type: Option<EaseType>,
    ease_function: Option<EaseFunction>,
    ended: Option<mlua::Function>,
    listeners: Vec<mlua::Function>,
}

impl CounterState {
    fn new(begin: f64, end: f64, interval: f64, ended: Option<mlua::Function>) -> CounterState {
        CounterState {
            begin,
            end,
            interval,
            raw: begin,
            ticking: false,
            looping: false,
            bounce: false,
            ease_type: None,
            ease_function: None,
            ended,
            listeners: Vec::new(),
        }
    }
    /// `LuaCounter.Value` getter (`LuaCounter.cs:29-38`).
    fn value(&self) -> f64 {
        match (self.ease_type, self.ease_function) {
            (Some(kind), Some(function)) if self.begin != self.end => {
                let ratio =
                    ((self.raw - self.begin).abs() / (self.end - self.begin).abs()).clamp(0.0, 1.0);
                self.begin + ease_norm(kind, function, ratio) * (self.end - self.begin)
            }
            _ => self.raw,
        }
    }
}

fn call_listeners(state: &Rc<RefCell<CounterState>>) -> Result<()> {
    // the list is cloned first so a listener may add/clear listeners or Stop the counter
    let listeners = state.borrow().listeners.clone();
    for listener in listeners {
        let value = state.borrow().value();
        listener.call::<()>(value)?;
    }
    Ok(())
}

fn call_ended(state: &Rc<RefCell<CounterState>>, times: usize) -> Result<()> {
    let ended = state.borrow().ended.clone();
    if let Some(ended) = ended {
        for _ in 0..times {
            ended.call::<()>(())?;
        }
    }
    Ok(())
}

/// `LuaCounter.DoEnd` (`LuaCounter.cs:248-253`).
fn do_end(state: &Rc<RefCell<CounterState>>) -> Result<()> {
    let end = state.borrow().end;
    state.borrow_mut().raw = end;
    call_listeners(state)?;
    call_ended(state, 1)?;
    state.borrow_mut().ticking = false;
    Ok(())
}

/// `LuaCounter.DoLoop` (`LuaCounter.cs:182-206`).
fn do_loop(state: &Rc<RefCell<CounterState>>, value: f64) -> Result<()> {
    let (min, max) = {
        let s = state.borrow();
        (s.begin.min(s.end), s.begin.max(s.end))
    };
    let range = max - min;
    if value >= min && value <= max {
        state.borrow_mut().raw = value;
        return Ok(());
    }
    let relative = value - min;
    let modulo = ((relative % range) + range) % range;
    let loops = (relative / range).abs() as usize;
    state.borrow_mut().raw = min + modulo;
    call_ended(state, loops)
}

/// `LuaCounter.DoBounce` (`LuaCounter.cs:208-245`).
fn do_bounce(state: &Rc<RefCell<CounterState>>, value: f64) -> Result<()> {
    let (min, max) = {
        let s = state.borrow();
        (s.begin.min(s.end), s.begin.max(s.end))
    };
    let length = max - min;
    let shifted = value - min;
    let period = 2.0 * length;
    let mut modulo = shifted % period;
    if modulo < 0.0 {
        modulo += period;
    }
    let bounces = (shifted / length).abs() as usize;
    let (folded, bounced) = if modulo <= length {
        (modulo, false)
    } else {
        (period - modulo, true)
    };
    {
        let mut s = state.borrow_mut();
        s.raw = min + folded;
        if bounced {
            s.interval = -s.interval;
        }
    }
    call_ended(state, bounces)
}

/// `LuaCounter.Tick` (`LuaCounter.cs:133-164`).
fn tick(ctx: &Ctx, state: &Rc<RefCell<CounterState>>) -> Result<()> {
    let (ticking, interval, begin, end) = {
        let s = state.borrow();
        (s.ticking, s.interval, s.begin, s.end)
    };
    if !ticking {
        return Ok(());
    }
    if interval == 0.0 || begin == end {
        return do_end(state);
    }
    // FixIntegrity (`LuaCounter.cs:166-171`): make the interval sign match the direction
    {
        let mut s = state.borrow_mut();
        let consistent =
            (s.interval > 0.0 && s.end >= s.begin) || (s.interval < 0.0 && s.begin >= s.end);
        if !consistent {
            let begin = s.begin;
            s.begin = s.end;
            s.end = begin;
        }
    }
    let (raw, begin, end, interval, looping, bounce) = {
        let s = state.borrow();
        (s.raw, s.begin, s.end, s.interval, s.looping, s.bounce)
    };
    let next = raw + 1.0 / interval * (ctx.world().delta_time() as f64);
    let reached = if end == begin {
        true
    } else if end > begin {
        next >= end
    } else {
        next <= end
    };
    if reached {
        if looping {
            do_loop(state, next)?;
        } else if bounce {
            do_bounce(state, next)?;
        } else {
            return do_end(state);
        }
    } else {
        state.borrow_mut().raw = next;
    }
    call_listeners(state)
}

/// Builds one `LuaCounter` table (`LuaCounter` + `LuaCounterFunc.CreateCounter`).
fn counter_table(
    lua: &Lua,
    ctx: &Ctx,
    begin: f64,
    end: f64,
    interval: f64,
    ended: Option<mlua::Function>,
) -> Result<Table> {
    let state = Rc::new(RefCell::new(CounterState::new(begin, end, interval, ended)));
    let table = lua.create_table()?;

    // Begin / End / Interval / Value: the C# public fields, Value read through the easing.
    // `Table::set` goes through `__newindex`, so the methods are stored before the metatable is
    // attached and the property metamethods cannot swallow them.
    let metatable = lua.create_table()?;
    let st = Local::new(state.clone());
    metatable.set(
        "__index",
        lua.create_function(move |_, (_this, key): (Table, Value)| {
            let Value::String(key) = key else {
                return Ok(Value::Nil);
            };
            let key = key.to_string_lossy();
            let s = st.get().borrow();
            let value = match key.as_str() {
                "Begin" => s.begin,
                "End" => s.end,
                "Interval" => s.interval,
                "Value" => s.value(),
                _ => return Ok(Value::Nil),
            };
            Ok(Value::Number(value))
        })?,
    )?;
    let st = Local::new(state.clone());
    metatable.set(
        "__newindex",
        lua.create_function(move |_lua, (_this, key, value): (Table, Value, Value)| {
            let Value::String(key) = key else {
                return Ok(());
            };
            let number = match value {
                Value::Integer(i) => i as f64,
                Value::Number(n) => n,
                _ => return Ok(()),
            };
            let key = key.to_string_lossy();
            let mut s = st.get().borrow_mut();
            match key.as_str() {
                "Begin" => s.begin = number,
                "End" => s.end = number,
                "Interval" => s.interval = number,
                "Value" => s.raw = number,
                _ => {}
            }
            Ok(())
        })?,
    )?;

    let st = Local::new(state.clone());
    table.set(
        "Start",
        lua.create_function(move |_, _this: Table| {
            let mut s = st.get().borrow_mut();
            s.raw = s.begin;
            s.ticking = true;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "Stop",
        lua.create_function(move |_, _this: Table| {
            st.get().borrow_mut().ticking = false;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "Resume",
        lua.create_function(move |_, _this: Table| {
            st.get().borrow_mut().ticking = true;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "Pause",
        lua.create_function(move |_, _this: Table| {
            st.get().borrow_mut().ticking = false;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "Reset",
        lua.create_function(move |_, _this: Table| {
            let mut s = st.get().borrow_mut();
            s.raw = s.begin;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "SetLoop",
        lua.create_function(move |_, (_this, looping): (Table, bool)| {
            let mut s = st.get().borrow_mut();
            s.looping = looping;
            s.bounce = false;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "SetBounce",
        lua.create_function(move |_, (_this, bounce): (Table, bool)| {
            let mut s = st.get().borrow_mut();
            s.bounce = bounce;
            s.looping = false;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "GetLoop",
        lua.create_function(move |_, _this: Table| Ok(st.get().borrow().looping))?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "GetBounce",
        lua.create_function(move |_, _this: Table| Ok(st.get().borrow().bounce))?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "SetEasing",
        lua.create_function(move |_, (_this, kind, function): (Table, String, String)| {
            // each name is parsed on its own: an unknown one keeps the previous value
            let mut s = st.get().borrow_mut();
            if let Some(kind) = EaseType::parse(&kind) {
                s.ease_type = Some(kind);
            }
            if let Some(function) = EaseFunction::parse(&function) {
                s.ease_function = Some(function);
            }
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "ClearEasing",
        lua.create_function(move |_, _this: Table| {
            let mut s = st.get().borrow_mut();
            s.ease_type = None;
            s.ease_function = None;
            Ok(())
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "Listen",
        lua.create_function(move |_, (_this, listener): (Table, Value)| match listener {
            Value::Function(function) => {
                st.get().borrow_mut().listeners.push(function);
                Ok(())
            }
            _ => Err(mlua::Error::RuntimeError(
                "COUNTER:Listen expects a function.".into(),
            )),
        })?,
    )?;
    let st = Local::new(state.clone());
    table.set(
        "ClearListeners",
        lua.create_function(move |_, _this: Table| {
            st.get().borrow_mut().listeners.clear();
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    let st = Local::new(state);
    table.set(
        "Tick",
        lua.create_function(move |_, _this: Table| tick(&c, st.get()))?,
    )?;
    table.set_metatable(Some(metatable))?;
    Ok(table)
}

/// `LuaCounterFunc.CreateCounterDuration` (`LuaCounter.cs:263-270`).
fn counter_duration(
    lua: &Lua,
    ctx: &Ctx,
    begin: f64,
    end: f64,
    seconds: f64,
    ended: Option<mlua::Function>,
) -> Result<Table> {
    if seconds <= 0.0 || begin == end {
        return counter_table(lua, ctx, 0.0, 0.0, 0.0, None);
    }
    let mut interval = seconds / (end - begin).abs();
    if end < begin {
        interval = -interval;
    }
    counter_table(lua, ctx, begin, end, interval, ended)
}

/// Nothing in COUNTER is left as a no-op.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let counter = lua.create_table()?;
    let c = ctx.clone();
    counter.set(
        "CreateCounter",
        lua.create_function(
            move |lua,
                  (_this, begin, end, interval, ended): (
                Value,
                f64,
                f64,
                f64,
                Option<mlua::Function>,
            )| { counter_table(lua, &c, begin, end, interval, ended) },
        )?,
    )?;
    let c = ctx.clone();
    counter.set(
        "CreateCounterDuration",
        lua.create_function(
            move |lua,
                  (_this, begin, end, seconds, ended): (
                Value,
                f64,
                f64,
                f64,
                Option<mlua::Function>,
            )| { counter_duration(lua, &c, begin, end, seconds, ended) },
        )?,
    )?;
    let c = ctx.clone();
    counter.set(
        "EmptyCounter",
        lua.create_function(move |lua, _this: Value| counter_table(lua, &c, 0.0, 0.0, 0.0, None))?,
    )?;
    lua.globals().set("COUNTER", counter)
}
