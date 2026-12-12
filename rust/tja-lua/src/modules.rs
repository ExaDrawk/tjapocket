//! Transitions, Activities and ROActivities: the non-stage modules (`LuaActivityWrapper`,
//! `LuaROActivityWrapper`, `CLuaTransitionScript`). Lua-side handles live in `api::activities`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use mlua::{IntoLuaMulti, Lua, MultiValue, Value};

use crate::ctx::{Ctx, ScriptInfo, ScriptKind};
use crate::lifecycle::ModuleFolder;
use crate::script::ScriptVm;
use crate::world::World;

const ACTIVITY_CALLBACKS: &[&str] = &[
    "activate",
    "deactivate",
    "update",
    "draw",
    "onStart",
    "afterSongEnum",
    "onDestroy",
];
const TRANSITION_CALLBACKS: &[&str] = &["onStart", "fadeOut", "loading", "fadeIn", "onDestroy"];

/// State a module's `DEACTIVATE()` global shares with its host handle.
#[derive(Default)]
pub struct ModuleShared {
    pub active: Cell<bool>,
    pub crashed: Cell<bool>,
}
crate::single_thread!(ModuleShared);

pub struct Module {
    pub name: String,
    pub kind: ScriptKind,
    pub is_global: bool,
    pub vm: ScriptVm,
    pub shared: Rc<ModuleShared>,
}
crate::single_thread!(Module);

pub type ModuleHandle = Rc<RefCell<Module>>;

#[derive(Default)]
pub struct ModuleStore {
    transitions: RefCell<BTreeMap<(bool, String), ModuleHandle>>,
    activities: RefCell<BTreeMap<(bool, String), ModuleHandle>>,
    roactivities: RefCell<BTreeMap<(bool, String), ModuleHandle>>,
}
crate::single_thread!(ModuleStore);

impl ModuleStore {
    fn map(&self, folder: ModuleFolder) -> &RefCell<BTreeMap<(bool, String), ModuleHandle>> {
        match folder {
            ModuleFolder::Transitions => &self.transitions,
            ModuleFolder::Activities => &self.activities,
            ModuleFolder::ROActivities => &self.roactivities,
            ModuleFolder::Stages => unreachable!("stages are held by ModuleRegistryState"),
        }
    }

    /// The module as a caller reaches it: the skin's first, unless `prefer_global`.
    pub fn get(
        &self,
        folder: ModuleFolder,
        name: &str,
        prefer_global: bool,
    ) -> Option<ModuleHandle> {
        let map = self.map(folder).borrow();
        let order = if prefer_global {
            [true, false]
        } else {
            [false, true]
        };
        order
            .iter()
            .find_map(|global| map.get(&(*global, name.to_string())).cloned())
    }

    /// The activity lookup `ACTIVITY:GetActivity` makes: Activities only.
    pub fn activity(&self, name: &str, prefer_global: bool) -> Option<ModuleHandle> {
        self.get(ModuleFolder::Activities, name, prefer_global)
    }
    /// `ROACTIVITY:GetROActivity`: ROActivities only.
    pub fn roactivity(&self, name: &str, prefer_global: bool) -> Option<ModuleHandle> {
        self.get(ModuleFolder::ROActivities, name, prefer_global)
    }
    /// `LuaTransitionWrapper.Get`: a named transition, else the `default` one, else none.
    pub fn transition(&self, name: Option<&str>, prefer_global: bool) -> Option<ModuleHandle> {
        name.and_then(|n| self.get(ModuleFolder::Transitions, n, prefer_global))
            .or_else(|| self.get(ModuleFolder::Transitions, "default", prefer_global))
    }

    pub fn all(&self, folder: ModuleFolder) -> Vec<ModuleHandle> {
        self.map(folder).borrow().values().cloned().collect()
    }
}

impl Module {
    pub fn is_active(&self) -> bool {
        self.shared.active.get()
    }
    pub fn is_crashed(&self) -> bool {
        self.vm.is_crashed() || self.shared.crashed.get()
    }

    pub fn activate(&mut self, args: impl IntoLuaMulti) -> Option<MultiValue> {
        self.shared.active.set(true);
        self.vm.call("activate", args)
    }
    /// `activate(args)` run the way a stage's activate runs (`CLuaScript`: a coroutine with an 8 ms resume budget,
    /// not a call under the per-call limit): a long load cannot be cut off. A cut-off `loadGrade` leaves `chara` nil,
    /// and then the dan grade screen never leaves (results_dan Script.lua:1110, 1219).
    pub fn activate_yieldable(&mut self, args: impl IntoLuaMulti) {
        self.shared.active.set(true);
        self.vm.begin_yieldable_with("activate", false, args);
        while self.vm.step_yieldable().is_some() {}
    }
    /// Starts `activate(args)` as a coroutine the host resumes one 8 ms slice per frame (the
    /// staged screen start, CStageTransition's Load).
    pub fn begin_activate(&mut self, args: impl IntoLuaMulti) {
        self.shared.active.set(true);
        self.vm.begin_yieldable_with("activate", false, args);
    }
    /// One slice of [`Module::begin_activate`]: Some(progress) while it runs, None once done.
    pub fn step_activate(&mut self) -> Option<f32> {
        self.vm.step_yieldable()
    }
    pub fn deactivate(&mut self, args: impl IntoLuaMulti) -> Option<MultiValue> {
        self.shared.active.set(false);
        self.vm.call("deactivate", args)
    }
    /// `name()` with no arguments, its first result as a flag: `skip`, `advance` and `swap` answer `true` when they
    /// acted (CStageResult.cs:943-986 reads `Call(...) is [true, ..]`). False when the function is missing or
    /// answers anything else.
    pub fn call_flag(&mut self, name: &str) -> bool {
        self.call(name, ())
            .and_then(|values| values.into_iter().next())
            .is_some_and(|value| matches!(value, mlua::Value::Boolean(true)))
    }

    /// One frame of the activity: `update()` then `draw()` with no arguments (the host's per-frame call).
    pub fn frame(&mut self) {
        let _ = self.update(MultiValue::new());
        let _ = self.draw(MultiValue::new());
    }

    pub fn update(&mut self, args: MultiValue) -> Option<MultiValue> {
        let mut full = MultiValue::new();
        full.push_back(Value::Integer(self.vm.ctx().world().time_ms()));
        full.extend(args);
        self.vm.call("update", full)
    }
    pub fn draw(&mut self, args: MultiValue) -> Option<MultiValue> {
        self.vm.call("draw", args)
    }
    /// `CallFunction(name, args)`: a global function of the script looked up now.
    pub fn call(&mut self, name: &str, args: impl IntoLuaMulti) -> Option<MultiValue> {
        self.vm.call_global(name, args)
    }
}

/// One module of `kind` run from `dir`: its own VM and state, not yet in any store.
fn build_module(
    world: &Rc<World>,
    kind: ScriptKind,
    name: &str,
    dir: PathBuf,
    is_global: bool,
) -> ModuleHandle {
    let display = if is_global {
        format!("[GLOBAL]{name}")
    } else {
        name.to_string()
    };
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(kind, &display, dir, is_global),
    );
    let shared = Rc::new(ModuleShared::default());
    let callbacks = if kind == ScriptKind::Transition {
        TRANSITION_CALLBACKS
    } else {
        ACTIVITY_CALLBACKS
    };
    let for_deactivate = shared.clone();
    let vm = ScriptVm::new(ctx, callbacks, "", move |lua, ctx| {
        if kind != ScriptKind::Transition {
            install_deactivate(lua, ctx, for_deactivate)?;
        }
        Ok(())
    });
    Rc::new(RefCell::new(Module {
        name: name.to_string(),
        kind,
        is_global,
        vm,
        shared,
    }))
}

/// Creates one module of `folder` (not a stage) and keeps it in the store.
pub fn create_module(
    world: &Rc<World>,
    folder: ModuleFolder,
    name: &str,
    dir: PathBuf,
    is_global: bool,
) {
    let kind = match folder {
        ModuleFolder::Transitions => ScriptKind::Transition,
        ModuleFolder::Activities => ScriptKind::Activity,
        ModuleFolder::ROActivities => ScriptKind::ROActivity,
        ModuleFolder::Stages => return,
    };
    let module = build_module(world, kind, name, dir, is_global);
    world
        .state::<ModuleStore>()
        .map(folder)
        .borrow_mut()
        .insert((is_global, name.to_string()), module);
}

/// A background module (`ScriptKind::Background`, OpenTaiko's `LuaBackgroundWrapper`): the folder's `Script.lua` in
/// its own VM, not in the store (the result stage owns it, `background.rs`).
pub fn create_background(world: &Rc<World>, name: &str, dir: PathBuf) -> ModuleHandle {
    build_module(world, ScriptKind::Background, name, dir, false)
}

/// `DEACTIVATE(...)`: the activity closes itself (runs its `deactivate`, becomes inactive).
fn install_deactivate(lua: &Lua, ctx: &Ctx, shared: Rc<ModuleShared>) -> mlua::Result<()> {
    let ctx = ctx.clone();
    let shared = crate::Local::new(shared);
    lua.globals().set(
        "DEACTIVATE",
        lua.create_function(move |lua, args: MultiValue| {
            shared.get().active.set(false);
            if let Ok(Some(function)) = lua.globals().get::<Option<mlua::Function>>("deactivate") {
                if let Err(e) = function.call::<MultiValue>(args) {
                    shared.get().crashed.set(true);
                    ctx.pop_error(format!("DEACTIVATE - deactivate: {e}"));
                }
            }
            Ok(())
        })?,
    )
}

pub fn begin_on_start(
    world: &Rc<World>,
    folder: ModuleFolder,
    name: &str,
    is_global: bool,
) -> bool {
    let Some(module) = world
        .state::<ModuleStore>()
        .map(folder)
        .borrow()
        .get(&(is_global, name.to_string()))
        .cloned()
    else {
        return false;
    };
    module.borrow_mut().vm.begin_yieldable("onStart", true);
    true
}

pub fn step_on_start(
    world: &Rc<World>,
    folder: ModuleFolder,
    name: &str,
    is_global: bool,
) -> Option<f32> {
    let module = world
        .state::<ModuleStore>()
        .map(folder)
        .borrow()
        .get(&(is_global, name.to_string()))
        .cloned()?;
    let progress = module.borrow_mut().vm.step_yieldable();
    progress
}

pub fn after_song_enum(world: &Rc<World>) {
    let store = world.state::<ModuleStore>();
    for folder in [ModuleFolder::ROActivities, ModuleFolder::Activities] {
        for module in store.all(folder) {
            module.borrow_mut().vm.call("afterSongEnum", ());
        }
    }
}

/// `onDestroy` of ROActivities/Activities, then Transitions; then every state is disposed.
pub fn destroy_all(world: &Rc<World>) {
    let store = world.state::<ModuleStore>();
    for folder in [
        ModuleFolder::ROActivities,
        ModuleFolder::Activities,
        ModuleFolder::Transitions,
    ] {
        for module in store.all(folder) {
            module.borrow_mut().vm.call("onDestroy", ());
        }
    }
    for folder in [
        ModuleFolder::ROActivities,
        ModuleFolder::Activities,
        ModuleFolder::Transitions,
    ] {
        for module in store.all(folder) {
            module.borrow_mut().vm.dispose();
        }
        store.map(folder).borrow_mut().clear();
    }
}
