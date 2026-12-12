//! Module lifecycle: registry of Transitions/Stages/Activities/ROActivities, the incremental load
//! order of `CSkin.LoadModulesIncrementally`, stage activate/update/draw/exit
//! (`LuaStageWrapper`, `CLuaStageScript`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use mlua::{Lua, Value};

use crate::ctx::{Ctx, ScriptInfo, ScriptKind};
use crate::script::ScriptVm;
use crate::world::World;

// ---- exit -----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyTarget {
    /// `heya`: the `myroom` stage when present, else the title.
    MyRoom,
    Config,
    Exit,
    OnlineLounge,
    /// Anything else maps to the title (`_StringToLegacyValue` default).
    Title,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitTarget {
    Title,
    /// `Exit("play")`: the chosen song/dan is played.
    Play,
    /// `Exit("stage", name)`: jump to a Lua stage.
    Stage(String),
    Legacy(LegacyTarget),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExitRequest {
    /// The stage that asked.
    pub from: String,
    /// A global stage asked (a name in both folders opens the global stage).
    pub from_global: bool,
    pub target: ExitTarget,
    /// The Transitions/ module named by the script (`None`: the default transition / legacy fade).
    pub transition: Option<String>,
}

/// `LuaStageWrapper._StringToReturnValue`: the `Exit(target, name, transition)` arguments → a target.
pub fn exit_target(target: &str, name: Option<&str>, has_myroom: bool) -> ExitTarget {
    match (target, name) {
        ("stage", Some(name)) => ExitTarget::Stage(name.to_string()),
        ("legacy", Some(name)) => ExitTarget::Legacy(match name {
            "heya" if has_myroom => LegacyTarget::MyRoom,
            "heya" => LegacyTarget::Title,
            "config" => LegacyTarget::Config,
            "exit" => LegacyTarget::Exit,
            "onlinelounge" => LegacyTarget::OnlineLounge,
            _ => LegacyTarget::Title,
        }),
        ("play", _) => ExitTarget::Play,
        // "stage" without a name has nothing to jump to; unknown targets go to the title
        _ => ExitTarget::Title,
    }
}

// ---- stage -----------------------------------------------------------------------------------

/// The resolution a stage declared with `STAGES:SetResolution`, shared with its VM's API table.
#[derive(Default)]
pub struct StageDeclaration {
    pub resolution: std::cell::Cell<(u32, u32)>,
    pub namespace: RefCell<String>,
    /// The plain-data info table given to `STAGES:SetNamespace`.
    pub info: RefCell<Option<serde_json::Value>>,
}
crate::single_thread!(StageDeclaration);

const STAGE_CALLBACKS: &[&str] = &[
    "update",
    "draw",
    "activate",
    "deactivate",
    "onStart",
    "afterSongEnum",
    "onDestroy",
];

/// A loaded Lua stage (`LuaStageWrapper` + `CLuaStageScript`).
pub struct Stage {
    pub name: String,
    pub is_global: bool,
    pub vm: ScriptVm,
    pub declaration: Rc<StageDeclaration>,
    activating: bool,
    activated: bool,
    exit_pending: bool,
}
crate::single_thread!(Stage);

pub type StageHandle = Rc<RefCell<Stage>>;

impl Stage {
    pub fn load(world: &Rc<World>, name: &str, dir: PathBuf, is_global: bool) -> StageHandle {
        let display = if is_global {
            format!("[GLOBAL]{name}")
        } else {
            name.to_string()
        };
        let info = ScriptInfo::new(ScriptKind::Stage, &display, dir, is_global);
        let ctx = Ctx::new(world.clone(), info);
        let declaration: Rc<StageDeclaration> = Rc::new(StageDeclaration::default());
        // the STAGES table reads/writes this declaration; it is registered in the world before the
        // script chunk runs (Script.lua may call STAGES:SetResolution at its top)
        world
            .state::<crate::api::stages::StagesState>()
            .register_pending(declaration.clone());
        let stage_name = name.to_string();
        let vm = ScriptVm::new(ctx, STAGE_CALLBACKS, "", move |lua, ctx| {
            install_exit(lua, ctx, &stage_name, is_global)
        });
        world
            .state::<crate::api::stages::StagesState>()
            .clear_pending();
        Rc::new(RefCell::new(Stage {
            name: name.to_string(),
            is_global,
            vm,
            declaration,
            activating: false,
            activated: false,
            exit_pending: false,
        }))
    }

    /// The resolution this stage draws in (its own when declared, else the skin's).
    pub fn logical_resolution(&self, world: &World) -> (u32, u32) {
        let (w, h) = self.declaration.resolution.get();
        if w > 0 && h > 0 {
            (w, h)
        } else {
            world.env().resolution
        }
    }

    fn push_resolution(&self, world: &World) -> (u32, u32) {
        let previous = world.logical_resolution();
        world.set_logical_resolution(self.logical_resolution(world));
        previous
    }

    pub fn is_activated(&self) -> bool {
        self.activated
    }
    pub fn is_crashed(&self) -> bool {
        self.vm.is_crashed()
    }

    // onStart (run just after the skin loads)
    pub fn begin_on_start(&mut self) {
        let world = self.vm.ctx().world().clone();
        let previous = self.push_resolution(&world);
        self.vm.begin_yieldable("onStart", true);
        world.set_logical_resolution(previous);
    }
    pub fn step_on_start(&mut self) -> Option<f32> {
        let world = self.vm.ctx().world().clone();
        let previous = self.push_resolution(&world);
        let progress = self.vm.step_yieldable();
        world.set_logical_resolution(previous);
        progress
    }

    // activate: a coroutine so a heavy activate spreads across frames
    pub fn begin_activate(&mut self) {
        if self.activated {
            self.activating = false;
            return;
        }
        let world = self.vm.ctx().world().clone();
        self.exit_pending = false;
        world.take_exit();
        let previous = self.push_resolution(&world);
        self.vm.begin_yieldable("activate", false);
        world.set_logical_resolution(previous);
        self.activating = true;
    }
    pub fn step_activate(&mut self) -> Option<f32> {
        if !self.activating {
            return None;
        }
        let world = self.vm.ctx().world().clone();
        let previous = self.push_resolution(&world);
        let progress = self.vm.step_yieldable();
        world.set_logical_resolution(previous);
        if progress.is_none() {
            self.activating = false;
        }
        progress
    }
    pub fn finish_activate(&mut self) {
        self.activated = true;
    }
    /// Synchronous mount: begin + drain + finish.
    pub fn activate(&mut self) {
        if self.activated {
            return;
        }
        self.begin_activate();
        while self.step_activate().is_some() {}
        self.finish_activate();
    }

    pub fn deactivate(&mut self) {
        let world = self.vm.ctx().world().clone();
        let previous = self.push_resolution(&world);
        self.vm.call("deactivate", ());
        world.set_logical_resolution(previous);
        self.activated = false;
    }

    /// `LuaStageWrapper.Draw`: `update(Game.TimeMs)` while no exit is pending, then `draw()`.
    /// Returns the exit this frame requested (the host then runs the transition), if any.
    /// A crashed stage asks to go back to the title (not the core stages `_boot`/`_title`).
    pub fn draw_frame(&mut self) -> Option<ExitRequest> {
        let world = self.vm.ctx().world().clone();
        let previous = self.push_resolution(&world);
        // A ROActivity's `update` runs only while its owner has it activated: the C# callers update one
        // after `Activate` and stop at `Deactivate` (CStageCutScene.Draw, CNamePlate.Update, CStageConfig,
        // CModalManager, ...), and `CLuaActivityScript.Update` itself does not check. The nameplate's
        // glitter and flash clocks therefore advance with the frames while the plate is activated.
        for module in world
            .state::<crate::modules::ModuleStore>()
            .all(ModuleFolder::ROActivities)
        {
            let mut module = module.borrow_mut();
            if module.is_active() && !module.is_crashed() {
                module.update(mlua::MultiValue::new());
            }
        }
        if !self.exit_pending {
            let now = world.time_ms();
            self.vm.call("update", now);
        }
        self.vm.call("draw", ());
        world.set_logical_resolution(previous);

        if self.vm.is_crashed()
            && !self.exit_pending
            && !matches!(self.name.as_str(), "_boot" | "_title")
        {
            world.pop_error(
                &self.name,
                format!(
                    "The Lua stage {} stopped after an error, back to the title.",
                    self.name
                ),
            );
            world.request_exit(ExitRequest {
                from: self.name.clone(),
                from_global: self.is_global,
                target: ExitTarget::Title,
                transition: None,
            });
        }
        let request = world.take_exit();
        if request.is_some() {
            self.exit_pending = true;
        }
        request
    }

    pub fn after_song_enum(&mut self) {
        self.vm.call("afterSongEnum", ());
    }
    pub fn on_destroy(&mut self) {
        self.vm.call("onDestroy", ());
    }
}

/// `Exit(target, name, transition)`: any arity, nils allowed; always returns 0.
fn install_exit(lua: &Lua, ctx: &Ctx, stage: &str, is_global: bool) -> mlua::Result<()> {
    let ctx = ctx.clone();
    let stage = stage.to_string();
    lua.globals().set(
        "Exit",
        lua.create_function(move |_, args: mlua::Variadic<Value>| {
            let text = |i: usize| match args.get(i) {
                Some(Value::String(s)) => Some(s.to_string_lossy()),
                Some(Value::Integer(n)) => Some(n.to_string()),
                Some(Value::Number(n)) => Some(n.to_string()),
                _ => None,
            };
            let target = text(0).unwrap_or_else(|| "title".to_string());
            let name = text(1);
            let transition = text(2);
            let has_myroom = ctx
                .world()
                .state::<ModuleRegistryState>()
                .has_stage("myroom", is_global);
            ctx.world().request_exit(ExitRequest {
                from: stage.clone(),
                from_global: is_global,
                target: exit_target(&target, name.as_deref(), has_myroom),
                transition,
            });
            Ok(0)
        })?,
    )
}

// ---- registry --------------------------------------------------------------------------------

/// What every VM can see of the registry (names + handles) through `world.state`.
#[derive(Default)]
pub struct ModuleRegistryState {
    pub skin_stages: RefCell<BTreeMap<String, StageHandle>>,
    pub global_stages: RefCell<BTreeMap<String, StageHandle>>,
}
crate::single_thread!(ModuleRegistryState);

impl ModuleRegistryState {
    /// `LuaStageWrapper.GetLuaStage`: the skin's first unless `prefer_global`.
    pub fn get_stage(&self, name: &str, prefer_global: bool) -> Option<StageHandle> {
        let (first, second) = if prefer_global {
            (&self.global_stages, &self.skin_stages)
        } else {
            (&self.skin_stages, &self.global_stages)
        };
        let found = first.borrow().get(name).cloned();
        found.or_else(|| second.borrow().get(name).cloned())
    }
    pub fn has_stage(&self, name: &str, prefer_global: bool) -> bool {
        self.get_stage_without_borrow_conflict(name, prefer_global)
    }
    // A stage that is currently running (borrowed) still exists: only the maps are consulted.
    fn get_stage_without_borrow_conflict(&self, name: &str, prefer_global: bool) -> bool {
        let (first, second) = if prefer_global {
            (&self.global_stages, &self.skin_stages)
        } else {
            (&self.skin_stages, &self.global_stages)
        };
        first.borrow().contains_key(name) || second.borrow().contains_key(name)
    }
}

/// A Global stage that is a demo (`popui_demo`, `demo_dan_builder`, ...): not part of the game's stage list.
pub fn is_demo_stage(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("demo_") || lower.ends_with("_demo") || lower == "demo"
}

/// Kinds that have their own folder under `Modules/` (`Transitions`, `Stages`, `Activities`, `ROActivities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleFolder {
    Transitions,
    Stages,
    Activities,
    ROActivities,
}

impl ModuleFolder {
    fn dir_name(self) -> &'static str {
        match self {
            ModuleFolder::Transitions => "Transitions",
            ModuleFolder::Stages => "Stages",
            ModuleFolder::Activities => "Activities",
            ModuleFolder::ROActivities => "ROActivities",
        }
    }
}

/// Owner of the loaded modules and the incremental loader.
pub struct ModuleRegistry {
    world: Rc<World>,
}

impl ModuleRegistry {
    pub fn new(world: Rc<World>) -> ModuleRegistry {
        ModuleRegistry { world }
    }

    pub fn world(&self) -> &Rc<World> {
        &self.world
    }

    pub fn stage(&self, name: &str, prefer_global: bool) -> Option<StageHandle> {
        self.world
            .state::<ModuleRegistryState>()
            .get_stage(name, prefer_global)
    }

    /// Starts the load of every module (`CSkin.LoadModulesIncrementally`).
    pub fn loader(&self) -> ModuleLoader {
        ModuleLoader::new(self.world.clone())
    }

    /// `CSkin.DestroyModulesOnExit`: Stages → ROActivities/Activities → Transitions `onDestroy`.
    pub fn destroy_all(&self) {
        let state = self.world.state::<ModuleRegistryState>();
        let stages: Vec<StageHandle> = state
            .skin_stages
            .borrow()
            .values()
            .chain(state.global_stages.borrow().values())
            .cloned()
            .collect();
        for stage in stages {
            stage.borrow_mut().on_destroy();
        }
        crate::modules::destroy_all(&self.world);
        for stage in state.skin_stages.borrow_mut().values() {
            stage.borrow_mut().vm.dispose();
        }
        for stage in state.global_stages.borrow_mut().values() {
            stage.borrow_mut().vm.dispose();
        }
        state.skin_stages.borrow_mut().clear();
        state.global_stages.borrow_mut().clear();
    }

    /// Calls `afterSongEnum` on every stage and activity, active or not.
    pub fn propagate_after_song_enum(&self) {
        let state = self.world.state::<ModuleRegistryState>();
        let stages: Vec<StageHandle> = state
            .skin_stages
            .borrow()
            .values()
            .chain(state.global_stages.borrow().values())
            .cloned()
            .collect();
        for stage in stages {
            stage.borrow_mut().after_song_enum();
        }
        crate::modules::after_song_enum(&self.world);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    TransitionsCreate,
    TransitionsStart,
    StagesCreate,
    StagesStart,
    ActivitiesCreate,
    ActivitiesStart,
    ROActivitiesCreate,
    ROActivitiesStart,
    Done,
}

/// The incremental load: every phase "instantiate all → onStart all"; one `step` per frame.
pub struct ModuleLoader {
    world: Rc<World>,
    phase: Phase,
    /// Sub-progress of the module whose `onStart` is running.
    current: Option<Current>,
    /// Modules of the create phase still to instantiate (one per step, as C# yields after each).
    create_queue: Vec<(String, bool)>,
    /// Whether the create queue of the current phase was filled.
    create_started: bool,
    queue: Vec<(String, bool)>,
    /// Phases completed, in order (load-order record for tests and the loading bar).
    pub log: Vec<String>,
}

struct Current {
    folder: ModuleFolder,
    name: String,
    is_global: bool,
}

impl ModuleLoader {
    fn new(world: Rc<World>) -> ModuleLoader {
        ModuleLoader {
            world,
            phase: Phase::TransitionsCreate,
            current: None,
            create_queue: Vec::new(),
            create_started: false,
            queue: Vec::new(),
            log: Vec::new(),
        }
    }

    pub fn is_done(&self) -> bool {
        self.phase == Phase::Done
    }

    /// 0..1 overall progress (8 phases).
    pub fn progress(&self) -> f32 {
        let index = match self.phase {
            Phase::TransitionsCreate => 0,
            Phase::TransitionsStart => 1,
            Phase::StagesCreate => 2,
            Phase::StagesStart => 3,
            Phase::ActivitiesCreate => 4,
            Phase::ActivitiesStart => 5,
            Phase::ROActivitiesCreate => 6,
            Phase::ROActivitiesStart => 7,
            Phase::Done => 8,
        };
        index as f32 / 8.0
    }

    /// Runs the loader to completion.
    pub fn run_to_end(&mut self) {
        while !self.is_done() {
            self.step();
        }
    }

    /// Does one unit of work (one module instantiation, or one `onStart` resume).
    pub fn step(&mut self) {
        match self.phase {
            Phase::TransitionsCreate => {
                self.create_all(ModuleFolder::Transitions, Phase::TransitionsStart)
            }
            Phase::TransitionsStart => {
                self.start_all(ModuleFolder::Transitions, Phase::StagesCreate)
            }
            Phase::StagesCreate => self.create_all(ModuleFolder::Stages, Phase::StagesStart),
            Phase::StagesStart => self.start_all(ModuleFolder::Stages, Phase::ActivitiesCreate),
            Phase::ActivitiesCreate => {
                self.create_all(ModuleFolder::Activities, Phase::ActivitiesStart)
            }
            Phase::ActivitiesStart => {
                self.start_all(ModuleFolder::Activities, Phase::ROActivitiesCreate)
            }
            Phase::ROActivitiesCreate => {
                self.create_all(ModuleFolder::ROActivities, Phase::ROActivitiesStart)
            }
            Phase::ROActivitiesStart => self.start_all(ModuleFolder::ROActivities, Phase::Done),
            Phase::Done => {}
        }
    }

    /// The module folders of one kind: the skin's first, then `Global/Modules` (separate namespaces).
    fn list(&self, folder: ModuleFolder) -> Vec<(String, bool)> {
        let env = self.world.env();
        let mut found = Vec::new();
        let mut scan = |root: &std::path::Path, is_global: bool| {
            let dir = root.join("Modules").join(folder.dir_name());
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            let mut names: Vec<String> = entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            for name in names {
                // Global/Modules demo stages are development samples: they are not listed or loaded.
                if is_global && folder == ModuleFolder::Stages && is_demo_stage(&name) {
                    continue;
                }
                found.push((name, is_global));
            }
        };
        scan(&env.skin_dir, false);
        if let Some(global) = &env.global_dir {
            scan(global, true);
        }
        found
    }

    fn module_dir(&self, folder: ModuleFolder, name: &str, is_global: bool) -> PathBuf {
        let env = self.world.env();
        let root = if is_global {
            env.global_dir.clone().unwrap_or_default()
        } else {
            env.skin_dir.clone()
        };
        root.join("Modules").join(folder.dir_name()).join(name)
    }

    /// One module instantiation per step (`CSkin.LoadModulesIncrementally` yields after each), so a
    /// heavy script's top-level chunk never runs with the others in one frame.
    fn create_all(&mut self, folder: ModuleFolder, next: Phase) {
        if !self.create_started {
            self.create_queue = self.list(folder);
            self.create_queue.reverse();
            self.create_started = true;
        }
        if let Some((name, is_global)) = self.create_queue.pop() {
            let dir = self.module_dir(folder, &name, is_global);
            // `_boot`/`_title` are skin-only: one in Global/Modules/Stages stops the game from starting
            if folder == ModuleFolder::Stages
                && is_global
                && matches!(name.as_str(), "_boot" | "_title")
            {
                self.world.pop_error(
                    &name,
                    format!("Core stage {name} must not be in Global/Modules/Stages."),
                );
            } else {
                match folder {
                    ModuleFolder::Stages => {
                        let stage = Stage::load(&self.world, &name, dir, is_global);
                        let state = self.world.state::<ModuleRegistryState>();
                        let map = if is_global {
                            &state.global_stages
                        } else {
                            &state.skin_stages
                        };
                        map.borrow_mut().insert(name, stage);
                    }
                    other => {
                        crate::modules::create_module(&self.world, other, &name, dir, is_global)
                    }
                }
            }
        }
        if self.create_queue.is_empty() {
            self.create_started = false;
            self.log.push(format!("create:{}", folder.dir_name()));
            self.queue = self.list(folder);
            self.queue.reverse();
            self.current = None;
            self.phase = next;
        }
    }

    fn start_all(&mut self, folder: ModuleFolder, next: Phase) {
        if self.current.is_none() {
            let Some((name, is_global)) = self.queue.pop() else {
                self.log.push(format!("start:{}", folder.dir_name()));
                self.phase = next;
                return;
            };
            if !self.begin_start(folder, &name, is_global) {
                return; // nothing to run for this module (skipped)
            }
            self.current = Some(Current {
                folder,
                name,
                is_global,
            });
        }
        let Some((cfolder, cname, cglobal)) = self
            .current
            .as_ref()
            .map(|c| (c.folder, c.name.clone(), c.is_global))
        else {
            return;
        };
        let more = self.step_start(cfolder, &cname, cglobal);
        if more.is_none() {
            self.current = None;
        }
    }

    fn begin_start(&mut self, folder: ModuleFolder, name: &str, is_global: bool) -> bool {
        match folder {
            ModuleFolder::Stages => {
                let state = self.world.state::<ModuleRegistryState>();
                let map = if is_global {
                    &state.global_stages
                } else {
                    &state.skin_stages
                };
                let Some(stage) = map.borrow().get(name).cloned() else {
                    return false;
                };
                stage.borrow_mut().begin_on_start();
                true
            }
            other => crate::modules::begin_on_start(&self.world, other, name, is_global),
        }
    }

    fn step_start(&mut self, folder: ModuleFolder, name: &str, is_global: bool) -> Option<f32> {
        match folder {
            ModuleFolder::Stages => {
                let state = self.world.state::<ModuleRegistryState>();
                let map = if is_global {
                    &state.global_stages
                } else {
                    &state.skin_stages
                };
                let stage = map.borrow().get(name).cloned()?;
                let progress = stage.borrow_mut().step_on_start();
                progress
            }
            other => crate::modules::step_on_start(&self.world, other, name, is_global),
        }
    }
}
