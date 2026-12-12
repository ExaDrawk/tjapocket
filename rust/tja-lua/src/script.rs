//! `CLuaScript`: one Lua state per module script, named callbacks, failed-call memoization,
//! and the time-budgeted coroutine runner for `onStart`/`activate`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use mlua::thread::ThreadStatus;
use mlua::{Function, HookTriggers, IntoLuaMulti, Lua, MultiValue, Thread, Value, VmState};

use crate::ctx::{Ctx, ScriptKind};
use crate::error::describe_args;
use crate::sandbox;

/// VM instructions between wall-clock checks (CLuaScript.YieldCheckInstructions).
pub const YIELD_CHECK_INSTRUCTIONS: u32 = 2000;
/// A resume keeps running until this much wall-time has elapsed (CLuaScript.YieldBudgetMs = 8.0).
static YIELD_BUDGET_MICROS: AtomicU64 = AtomicU64::new(8000);

/// Overrides the 8 ms load-time budget (tests and diagnostics only).
pub fn set_yield_budget_ms(ms: f64) {
    YIELD_BUDGET_MICROS.store((ms * 1000.0) as u64, Ordering::Relaxed);
}

/// A normal (non-coroutine) call that runs longer than this is aborted with an error, so a runaway
/// script cannot freeze the frame thread. C# has no such guard (a hang there freezes the game);
/// this is the planned safety deviation for a phone (04-pocket-integration 4.8).
pub const CALL_TIME_LIMIT_MS: u128 = 1500;

/// The error text of a call cut off by the per-call limit; the cut-off is logged with its call name.
const CUT_OFF_NOTICE: &str = "script exceeded the per-call time limit";

thread_local! {
    static RESUME_START: Cell<Option<Instant>> = const { Cell::new(None) };
    static CALL_START: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// A function that raised an error is not called again; a function called with a string first (an
/// animation or voice name) is skipped for that string only, up to this many strings.
const MAX_FAILED_NAMES: usize = 16;

/// Consecutive cut-offs of the same call before it is given up on: one slow frame (a cold texture
/// or font load) is retried, a runaway script is not retried forever.
const MAX_CUT_OFFS: u32 = 5;

/// The skinner LOADING API + the wrapper that runs onStart/activate so queued blocks load and yield
/// around it (CLuaScript.LoadingApiLua, verbatim).
const LOADING_API: &str = r#"
do
	-- defined in bounded local variables
	local _private = { _queue = {}, _base = 0, _w = 0, _total = 1 }
	local _loading = {}
	function _loading:Add(a, b, c)
	  local label, weight, fn
	  if type(a) == 'function' then fn = a
	  elseif type(b) == 'function' then label = a; fn = b
	  else label = a; weight = b; fn = c end
	  _private._queue[#_private._queue + 1] = { label = label, weight = weight or 1, fn = fn }
	end
	function _loading:Tick(sub)
	  sub = tonumber(sub) or 0
	  if sub < 0 then sub = 0 elseif sub > 1 then sub = 1 end
	  coroutine.yield((_private._base + sub * _private._w) / _private._total)
	end

	function _private.__begin()
	  _private._queue = {}; _private._base = 0; _private._w = 0; _private._total = 1
	end
	function _private.__run()
	  local q = _private._queue
	  local total = 0
	  for i = 1, #q do total = total + (q[i].weight or 1) end
	  if total <= 0 then total = 1 end
	  _private._total = total
	  local done = 0
	  for i = 1, #q do
		local item = q[i]
		_private._base = done; _private._w = item.weight or 1
		if type(item.fn) == 'function' then item.fn() end
		done = done + (item.weight or 1)
		coroutine.yield(done / total)
	  end
	  _private._queue = {}
	end

	function __otk_bindload(func)
	  -- the arguments (`activate(info)`) pass through; the stage hooks take none, so they are unchanged there
	  return function(...)
		_private.__begin()
		local f = func
		if type(f) == 'function' then f(...) end
		_private.__run()
	  end
	end

	-- export the API table
	_G.LOADING = _loading
end
"#;

pub struct ScriptVm {
    pub lua: Lua,
    ctx: Ctx,
    functions: HashMap<&'static str, Function>,
    bindload: Option<Function>,
    crashed: bool,
    disposed: bool,
    loaded_assets: bool,
    failed: HashMap<String, Option<HashSet<String>>>,
    reported: HashSet<String>,
    /// Consecutive cut-offs per call name: a slow frame is retried, a runaway is given up on.
    cut_offs: HashMap<String, u32>,
    hook: Option<Thread>,
    hook_collect: bool,
    /// The arguments of the coroutine's first resume (`begin_yieldable_with`).
    hook_args: Option<MultiValue>,
}

crate::single_thread!(ScriptVm);

impl ScriptVm {
    /// Creates the state, secures it, installs the API globals, runs `Script.lua` (or
    /// `fallback_script` when missing) and loads the callbacks named in `callbacks`.
    /// `before_script` runs after the API is installed and before the script chunk (per-kind
    /// globals such as `Exit`). A script that fails to initialise is returned crashed.
    pub fn new(
        ctx: Ctx,
        callbacks: &[&'static str],
        fallback_script: &str,
        before_script: impl FnOnce(&Lua, &Ctx) -> mlua::Result<()>,
    ) -> ScriptVm {
        let lua = Lua::new();
        let mut vm = ScriptVm {
            lua,
            ctx,
            functions: HashMap::new(),
            bindload: None,
            crashed: false,
            disposed: false,
            loaded_assets: false,
            failed: HashMap::new(),
            reported: HashSet::new(),
            cut_offs: HashMap::new(),
            hook: None,
            hook_collect: true,
            hook_args: None,
        };
        if let Err(e) = vm.initialise(callbacks, fallback_script, before_script) {
            vm.crash(&e.to_string(), "initializing CLuaScript");
        }
        vm
    }

    fn initialise(
        &mut self,
        callbacks: &[&'static str],
        fallback_script: &str,
        before_script: impl FnOnce(&Lua, &Ctx) -> mlua::Result<()>,
    ) -> mlua::Result<()> {
        let ctx = self.ctx.clone();
        sandbox::secure(&self.lua, &ctx)?;
        self.install_info(&ctx)?;
        crate::api::install_all(&self.lua, &ctx)?;
        self.lua.load(LOADING_API).set_name("LOADING").exec()?;
        let globals = self.lua.globals();
        self.bindload = globals.get::<Option<Function>>("__otk_bindload")?;
        globals.set("__otk_bindload", Value::Nil)?; // removed from the global table
        before_script(&self.lua, &ctx)?;

        let info = ctx.info().clone();
        // A character's entry is its CharaScript.lua (CLuaCharacterScript.cs:152, DefaultScript when
        // the folder has none); every other kind runs Script.lua.
        let entry = if info.kind == ScriptKind::Character {
            "CharaScript.lua"
        } else {
            "Script.lua"
        };
        let script_path = info.dir.join(entry);
        let (chunk, name) = match std::fs::read(&script_path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                (
                    text.strip_prefix('\u{feff}').unwrap_or(&text).to_string(),
                    info.short.clone(),
                )
            }
            Err(_) => (fallback_script.to_string(), "fallbackScript".to_string()),
        };
        ctx.world().enter_script(&info.short, info.writable);
        let ran = self.lua.load(&chunk).set_name(name).exec();
        ctx.world().leave_script();
        ran?;

        for name in callbacks
            .iter()
            .chain(["loadAssets", "reloadLanguage"].iter())
        {
            if let Ok(Some(func)) = globals.get::<Option<Function>>(*name) {
                self.functions.insert(name, func);
            }
        }
        self.lua
            .set_hook(HookTriggers::new().every_nth_instruction(20_000), |_, _| {
                let elapsed_ms = CALL_START.with(|s| s.get().map(|t| t.elapsed().as_millis()));
                match elapsed_ms {
                    Some(ms) if ms > CALL_TIME_LIMIT_MS => Err(mlua::Error::runtime(format!(
                        "{CUT_OFF_NOTICE} ({ms} ms, limit {CALL_TIME_LIMIT_MS} ms)"
                    ))),
                    _ => Ok(VmState::Continue),
                }
            })?;
        self.lua.gc_collect()?;
        Ok(())
    }

    /// `info`, `fps` and `debugLog` (CLuaInfo / CLuaFps / DebugLog).
    fn install_info(&self, ctx: &Ctx) -> mlua::Result<()> {
        let lua = &self.lua;
        let globals = lua.globals();

        let info = lua.create_table()?;
        let meta = lua.create_table()?;
        let c = ctx.clone();
        meta.set(
            "__index",
            lua.create_function(move |lua, (_, key): (Value, String)| {
                let env = c.world().env();
                Ok(match key.as_str() {
                    "playerCount" => Value::Integer(1),
                    "lang" => Value::String(lua.create_string(&env.lang)?),
                    "simplemode" | "p1IsBlue" | "online" => Value::Boolean(false),
                    "gameVersion" => Value::String(lua.create_string("0.7.0.7")?),
                    "skinName" => {
                        Value::String(lua.create_string(skin_field(&env.skin_dir, "Name"))?)
                    }
                    "skinVersion" => {
                        Value::String(lua.create_string(skin_field(&env.skin_dir, "Version"))?)
                    }
                    "skinCreator" => {
                        Value::String(lua.create_string(skin_field(&env.skin_dir, "Creator"))?)
                    }
                    "dir" => {
                        Value::String(lua.create_string(c.dir().to_string_lossy().as_bytes())?)
                    }
                    _ => Value::Nil,
                })
            })?,
        )?;
        info.set_metatable(Some(meta))?;
        globals.set("info", info)?;

        let fps = lua.create_table()?;
        let meta = lua.create_table()?;
        let c = ctx.clone();
        let started = Instant::now();
        meta.set(
            "__index",
            lua.create_function(move |_, (_, key): (Value, String)| {
                Ok(match key.as_str() {
                    "deltaTime" => Value::Number(f64::from(c.world().delta_time())),
                    "fps" => Value::Integer(
                        (1.0 / f64::from(c.world().delta_time().max(1e-6))).round() as i64,
                    ),
                    "ms" => Value::Number(started.elapsed().as_secs_f64() * 1000.0),
                    _ => Value::Nil,
                })
            })?,
        )?;
        fps.set_metatable(Some(meta))?;
        globals.set("fps", fps)?;

        let c = ctx.clone();
        globals.set(
            "debugLog",
            lua.create_function(move |_, message: Value| {
                // C# `DebugLog(string)` (CLuaScript.cs:385-387): NLua passes a string, passes nil as null, and
                // refuses a number or a boolean with "invalid arguments". A null is traced as an empty message
                // ("<Lua Log>: " + null); the same here.
                let text = match message {
                    Value::String(text) => text.to_str()?.to_string(),
                    Value::Nil => String::new(),
                    _ => {
                        return Err(mlua::Error::runtime(
                            "debugLog: invalid arguments (a string is expected)",
                        ))
                    }
                };
                c.world().log(format!("<Lua Log>: {text}"));
                Ok(())
            })?,
        )?;
        Ok(())
    }

    pub fn ctx(&self) -> &Ctx {
        &self.ctx
    }
    pub fn is_crashed(&self) -> bool {
        self.crashed
    }
    pub fn is_disposed(&self) -> bool {
        self.disposed
    }
    pub fn has_function(&self, name: &str) -> bool {
        self.functions.contains_key(name)
    }

    /// `CLuaScript.Crash`: the first error of a script is reported, the script is marked crashed.
    pub fn crash(&mut self, error: &str, at: &str) {
        self.crashed = true;
        let kind = format!("{:?}", self.ctx.info().kind);
        self.ctx
            .pop_error(format!("CLua{kind}Script Error at {at}: {error}"));
    }

    fn is_failed_call(&self, name: &str, first: Option<&str>) -> bool {
        match self.failed.get(name) {
            None => false,
            Some(None) => true,
            Some(Some(names)) => first.is_some_and(|f| names.contains(f)),
        }
    }

    fn remember_failed_call(&mut self, name: &str, first: Option<&str>) {
        let Some(first) = first else {
            self.failed.insert(name.to_string(), None);
            return;
        };
        let entry = self
            .failed
            .entry(name.to_string())
            .or_insert_with(|| Some(HashSet::new()));
        if let Some(names) = entry {
            names.insert(first.to_string());
            if names.len() > MAX_FAILED_NAMES {
                *entry = None;
            }
        }
    }

    /// `RunLuaCode`: an undefined function is a no-op (`None`); a function that failed before is
    /// skipped; an error reports once per function, memoizes the call and marks the script crashed.
    pub fn call<A: IntoLuaMulti>(&mut self, name: &str, args: A) -> Option<MultiValue> {
        let function = self.functions.get(name)?.clone();
        self.run_function(name, function, args)
    }

    /// `CallFunction(name, args)`: a global of the script resolved at call time (not cached).
    pub fn call_global<A: IntoLuaMulti>(&mut self, name: &str, args: A) -> Option<MultiValue> {
        let function = self
            .lua
            .globals()
            .get::<Option<Function>>(name)
            .ok()
            .flatten()?;
        self.run_function(name, function, args)
    }

    fn run_function<A: IntoLuaMulti>(
        &mut self,
        name: &str,
        function: Function,
        args: A,
    ) -> Option<MultiValue> {
        let args = match args.into_lua_multi(&self.lua) {
            Ok(args) => args,
            Err(e) => {
                self.crash(&e.to_string(), &format!("RunLuaCode - {name}"));
                return None;
            }
        };
        let first: Option<String> = match args.front() {
            Some(Value::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        };
        if !self.failed.is_empty() && self.is_failed_call(name, first.as_deref()) {
            return None;
        }
        let info = self.ctx.info().clone();
        self.ctx.world().enter_script(&info.short, info.writable);
        let outermost = CALL_START.with(|s| s.get().is_none());
        if outermost {
            CALL_START.with(|s| s.set(Some(Instant::now())));
        }
        let result = function.call::<MultiValue>(args.clone());
        if outermost {
            CALL_START.with(|s| s.set(None));
        }
        self.ctx.world().leave_script();
        match result {
            Ok(values) => {
                self.cut_offs.remove(name);
                Some(values)
            }
            Err(error) => {
                let text = error.to_string();
                if text.contains(CUT_OFF_NOTICE) {
                    // A cut-off is the safety limit, not a script error: C# has no limit and calls
                    // the function again next frame. A slow frame (a cold texture or font load) is
                    // retried; only MAX_CUT_OFFS in a row is given up on like a real error - a
                    // memoized draw would freeze the screen on its half-drawn frame for good.
                    let count = self.cut_offs.entry(name.to_string()).or_insert(0);
                    *count += 1;
                    let given_up = *count >= MAX_CUT_OFFS;
                    self.ctx
                        .world()
                        .log(format!("{text}: {name} was cut off in {}", info.short));
                    if self.reported.insert(name.to_string()) {
                        let at = format!("RunLuaCode - {name}({})", describe_args(&args));
                        self.ctx
                            .pop_error(format!("CLua{:?}Script Error at {at}: {text}", info.kind));
                    }
                    if given_up {
                        self.cut_offs.remove(name);
                        self.remember_failed_call(name, first.as_deref());
                        self.crashed = true;
                    }
                } else {
                    self.remember_failed_call(name, first.as_deref());
                    // only a function's first error is shown: a failing update or draw would add an
                    // error card and a log entry every frame
                    if self.reported.insert(name.to_string()) {
                        let at = format!("RunLuaCode - {name}({})", describe_args(&args));
                        self.crash(&text, &at);
                    } else {
                        self.crashed = true;
                    }
                }
                None
            }
        }
    }

    /// The first return value of a call as a bool (Lua truthiness), for callbacks answering yes/no.
    pub fn call_truthy<A: IntoLuaMulti>(&mut self, name: &str, args: A) -> bool {
        self.call(name, args)
            .and_then(|v| v.front().cloned())
            .is_some_and(|v| !matches!(v, Value::Nil | Value::Boolean(false)))
    }

    // ---- coroutine runner (tBeginYieldable / tStepYieldable) ------------------------------------

    /// Starts `name` as an engine-owned coroutine wrapped in the LOADING runner. An undefined hook
    /// is a no-op treated as already finished.
    pub fn begin_yieldable(&mut self, name: &str, collect_when_done: bool) {
        self.begin_yieldable_with(name, collect_when_done, ());
    }

    /// [`ScriptVm::begin_yieldable`] whose first resume passes `args` (the result's `activate(info)`).
    pub fn begin_yieldable_with<A: IntoLuaMulti>(
        &mut self,
        name: &str,
        collect_when_done: bool,
        args: A,
    ) {
        self.end_yieldable();
        self.hook_collect = collect_when_done;
        let args = match args.into_lua_multi(&self.lua) {
            Ok(args) => args,
            Err(e) => {
                self.crash(&e.to_string(), &format!("tBeginYieldable({name})"));
                return;
            }
        };
        let Some(function) = self.functions.get(name).cloned() else {
            return;
        };
        let target = match &self.bindload {
            Some(bind) => match bind.call::<Function>(function) {
                Ok(wrapped) => wrapped,
                Err(e) => {
                    self.ctx
                        .pop_error(format!("{} loader wrap failed: {e}", self.ctx.info().short));
                    return;
                }
            },
            None => function,
        };
        let created = self.lua.create_thread(target).and_then(|thread| {
            thread.set_hook(
                HookTriggers::new().every_nth_instruction(YIELD_CHECK_INSTRUCTIONS),
                |_, _| {
                    let over = RESUME_START.with(|s| {
                        s.get().is_some_and(|t| {
                            t.elapsed().as_micros() as u64
                                >= YIELD_BUDGET_MICROS.load(Ordering::Relaxed)
                        })
                    });
                    Ok(if over {
                        VmState::Yield
                    } else {
                        VmState::Continue
                    })
                },
            )?;
            Ok(thread)
        });
        match created {
            Ok(thread) => {
                self.hook = Some(thread);
                self.hook_args = Some(args);
            }
            Err(e) => {
                self.crash(&e.to_string(), &format!("tBeginYieldable({name})"));
            }
        }
    }

    /// Resumes the coroutine one chunk. `Some(progress)` (0..1, the last `coroutine.yield` value, 0
    /// for an auto-yield) while still running; `None` once it has finished (or crashed).
    pub fn step_yieldable(&mut self) -> Option<f32> {
        let thread = self.hook.clone()?;
        let info = self.ctx.info().clone();
        RESUME_START.with(|s| s.set(Some(Instant::now())));
        self.ctx.world().enter_script(&info.short, info.writable);
        let result = match self.hook_args.take() {
            Some(args) => thread.resume::<Value>(args),
            None => thread.resume::<Value>(()),
        };
        self.ctx.world().leave_script();
        RESUME_START.with(|s| s.set(None));
        match result {
            Ok(value) => {
                if thread.status() == ThreadStatus::Resumable {
                    let progress = match value {
                        Value::Number(n) => n as f32,
                        Value::Integer(i) => i as f32,
                        _ => 0.0,
                    };
                    return Some(progress);
                }
                self.end_yieldable();
                if self.hook_collect {
                    let _ = self.lua.gc_collect();
                }
                None
            }
            Err(e) => {
                self.crashed = true;
                self.ctx
                    .pop_error(format!("{} hook error: {e}", info.short));
                self.end_yieldable();
                None
            }
        }
    }

    fn end_yieldable(&mut self) {
        self.hook = None;
        self.hook_args = None;
    }

    /// Drains a hook to completion (synchronous mounts).
    pub fn run_yieldable_to_end(&mut self, name: &str, collect_when_done: bool) {
        self.begin_yieldable(name, collect_when_done);
        while self.step_yieldable().is_some() {}
    }

    pub fn load_assets(&mut self) {
        if self.loaded_assets {
            return;
        }
        self.call("loadAssets", ());
        self.loaded_assets = true;
        self.disposed = false;
    }

    pub fn reload_language(&mut self, lang: &str) {
        self.call("reloadLanguage", lang.to_string());
    }

    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.end_yieldable();
        self.functions.clear();
        self.bindload = None;
        // CLuaScript: freeDisposableList(SoundList) before the state goes; shared sounds outlive it otherwise.
        crate::api::sound::dispose_script_sounds(&self.lua);
        let _ = self.lua.gc_collect();
        self.disposed = true;
        self.loaded_assets = false;
    }

    pub fn kind(&self) -> ScriptKind {
        self.ctx.info().kind
    }
}

/// `Name=`/`Version=`/`Creator=` of `<skin>/SkinConfig.ini` ("Unknown" when missing).
fn skin_field(skin_dir: &std::path::Path, key: &str) -> String {
    let text = std::fs::read(skin_dir.join("SkinConfig.ini"))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                return v.trim().to_string();
            }
        }
    }
    "Unknown".to_string()
}
