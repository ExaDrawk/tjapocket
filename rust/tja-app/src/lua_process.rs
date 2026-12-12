//! The process-wide Lua runtime shared by the Lua screens (`LuaDanScreen`, `LuaSelectScreen`,
//! `LuaResultScreen`).
//!
//! OpenTaiko keeps one `CSkin` for the process: its modules are loaded once at boot
//! (`CSkin.LoadModulesIncrementally`, CSkin.cs:586), held in the static wrapper dictionaries
//! (`LuaStageWrapper._skinLuaStages`, LuaStageWrapper.cs:5) and only torn down on a skin reload or
//! at exit (`CSkin.CleanupModules`, CSkin.cs:531; `DestroyModulesOnExit`, :543). The `SHARED`
//! stores are process-wide too (`OpenTaiko.GlobalStores`, CLuaScript.cs:457).
//!
//! Pocket used to build a new `World` (and so a new Lua state for every module) each time a Lua
//! screen opened. Entering the result screen therefore paid for every module's chunk, its
//! `onStart` and the nameplate again (about 1.04 s), and entering it a second time paid the same.
//! This module keeps one runtime per (skin, Global, language) for the process, so the second and
//! later screens reuse it. The module load itself can be advanced one unit per frame
//! (`step_load`) so a screen can draw a cover while it runs (CStageTransition's Load phase,
//! CStageTransition.cs:214-264).
//!
//! Threading: a `World` is single-threaded. Every user of a shared process takes [`lock`] for the
//! whole call (the JNI entry points do), and the process registry is only touched under it.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use tja_lua::api::config::ConfigStore;
use tja_lua::api::nameplate;
use tja_lua::api::songs::SongLibrary;
use tja_lua::api::sound::SoundHostSlot;
use tja_lua::lifecycle::{ModuleLoader, ModuleRegistry};
use tja_lua::{Env, World};

use crate::lua_dan::{LOGICAL_HEIGHT, LOGICAL_WIDTH};
use crate::lua_sound::{BankHost, SharedBank, VoiceBank};

/// Serialises every use of a shared Lua process (and of the screens that run in one).
pub fn lock() -> MutexGuard<'static, ()> {
    LUA_LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

static LUA_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, PartialEq, Eq)]
struct ProcessKey {
    skin: PathBuf,
    global: PathBuf,
    lang: String,
}

/// One entry of the process registry. The `Rc` is only used while [`LUA_LOCK`] is held.
struct Entry {
    process: Rc<LuaProcess>,
}
// SAFETY: every access happens under `LUA_LOCK`, so the single-threaded Lua state is never used
// from two threads at once (the same contract the JNI screen slots use).
unsafe impl Send for Entry {}

static PROCESSES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// The host's save (the app's `save/scores.dat`), the same for every screen as C#'s process-wide
/// `SaveFile` (OpenTaiko.cs:362, loaded once at :1460). The Android activities set it before opening.
static DEFAULT_SAVE_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Sets (or clears) the host save every Lua runtime uses when its screen did not pass one.
pub fn set_save_path(path: Option<PathBuf>) {
    *DEFAULT_SAVE_PATH
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = path;
}

fn default_save_path() -> Option<PathBuf> {
    DEFAULT_SAVE_PATH
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// The Lua runtime of one skin: the `World` (all process-wide state), the loaded modules and the
/// module loader.
pub struct LuaProcess {
    key: ProcessKey,
    pub world: Rc<World>,
    pub registry: ModuleRegistry,
    pub audio: SharedBank,
    loader: RefCell<Option<ModuleLoader>>,
    /// The modules finished their `onStart`.
    loaded: Cell<bool>,
    /// The modules are loaded and the nameplate script is activated: the runtime can run stages.
    ready: Cell<bool>,
    progress: Cell<f32>,
    nameplate_module: RefCell<Option<tja_lua::modules::ModuleHandle>>,
    nameplate_done: Cell<bool>,
}

impl LuaProcess {
    /// The runtime of `skin`/`global`/`lang`, made on first use and reused after that (C#: the
    /// static module dictionaries). `save_path` points the data APIs at the app's save when given.
    /// The caller holds [`lock`].
    pub fn acquire(
        skin: &Path,
        global: &Path,
        lang: &str,
        save_path: Option<&Path>,
    ) -> Rc<LuaProcess> {
        let key = ProcessKey {
            skin: skin.to_path_buf(),
            global: global.to_path_buf(),
            lang: lang.to_string(),
        };
        if let Some(process) = PROCESSES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .find(|entry| entry.process.key == key)
            .map(|entry| entry.process.clone())
        {
            let save = save_path.map(PathBuf::from).or_else(default_save_path);
            crate::lua_data::install(&process.world, global, save.as_deref());
            process.world.state::<ConfigStore>().set_language(lang);
            return process;
        }
        let process = Self::standalone(skin, global, lang, save_path);
        let mut processes = PROCESSES.lock().unwrap_or_else(|error| error.into_inner());
        // One runtime per skin: a different language replaces the old one (open screens keep their Rc).
        processes.retain(|entry| {
            !(entry.process.key.skin == process.key.skin
                && entry.process.key.global == process.key.global)
        });
        processes.push(Entry {
            process: process.clone(),
        });
        process
    }

    /// A runtime that is not registered (host tests and the single-screen constructors): the
    /// caller owns it and it is dropped with the screen.
    pub fn standalone(
        skin: &Path,
        global: &Path,
        lang: &str,
        save_path: Option<&Path>,
    ) -> Rc<LuaProcess> {
        let save_path = save_path.map(PathBuf::from).or_else(default_save_path);
        let save_path = save_path.as_deref();
        let mut env = Env::new(skin.to_path_buf());
        env.global_dir = Some(global.to_path_buf());
        env.resolution = (LOGICAL_WIDTH as u32, LOGICAL_HEIGHT as u32);
        env.lang = lang.to_string();
        let world = World::new(env);
        // before the modules load: their DATABASE / save APIs read these when their VM is created
        crate::lua_data::install(&world, global, save_path);
        let audio: SharedBank = Arc::new(Mutex::new(VoiceBank::default()));
        world
            .state::<SoundHostSlot>()
            .attach(Box::new(BankHost::new(audio.clone())));
        let config = tja_skin::SkinConfig::load(skin).unwrap_or_default();
        nameplate::install_skin_nameplate(&world, skin, &config);
        world.state::<ConfigStore>().set_language(lang);
        let registry = ModuleRegistry::new(world.clone());
        let loader = registry.loader();
        Rc::new(LuaProcess {
            key: ProcessKey {
                skin: skin.to_path_buf(),
                global: global.to_path_buf(),
                lang: lang.to_string(),
            },
            world,
            registry,
            audio,
            loader: RefCell::new(Some(loader)),
            loaded: Cell::new(false),
            ready: Cell::new(false),
            progress: Cell::new(0.0),
            nameplate_module: RefCell::new(None),
            nameplate_done: Cell::new(false),
        })
    }

    /// Points the song list at `root` (a scan per open, as the screens did before).
    pub fn install_songs(&self, root: &Path) {
        if root.is_dir() {
            let report = tja_library::SongIndex::scan(root);
            self.world.state::<SongLibrary>().set_index(root, &report);
        }
    }

    /// The modules are loaded and the nameplate is active: the stages can run.
    pub fn is_loaded(&self) -> bool {
        self.ready.get()
    }

    /// 0..1 of the process start (the module load, then the nameplate).
    pub fn load_progress(&self) -> f32 {
        self.progress.get()
    }

    /// Advances the process start by one unit: one module instantiation or `onStart` resume
    /// (`CSkin.LoadModulesIncrementally`'s next `MoveNext`, 8 ms budget), then the nameplate's
    /// `activate` one slice per call. Returns whether the runtime is ready. The caller holds [`lock`].
    pub fn step_load(&self) -> bool {
        if self.ready.get() {
            return true;
        }
        if !self.loaded.get() {
            let mut slot = self.loader.borrow_mut();
            if let Some(loader) = slot.as_mut() {
                loader.step();
                self.progress.set(loader.progress() * 0.9);
                if loader.is_done() {
                    *slot = None;
                    self.loaded.set(true);
                }
            }
            if !self.loaded.get() {
                return false;
            }
        }
        // The nameplate ROActivity is activated once the modules exist (CNamePlate at start-up).
        let mut installed = self.nameplate_module.borrow_mut();
        if installed.is_none() && !self.nameplate_done.get() {
            match nameplate::begin_script_nameplate(&self.world) {
                Ok(Some(module)) => *installed = Some(module),
                Ok(None) => {
                    self.nameplate_done.set(true);
                    self.world.pop_error(
                        "nameplate",
                        "the skin has no nameplate ROActivity; the Rust nameplate is drawn",
                    );
                }
                Err(error) => {
                    self.nameplate_done.set(true);
                    self.world.pop_error(
                        "nameplate",
                        format!("the nameplate script did not activate: {error}"),
                    );
                }
            }
        }
        if let (Some(module), false) = (installed.as_ref(), self.nameplate_done.get()) {
            match nameplate::step_script_nameplate(&self.world, module) {
                Ok(true) => self.nameplate_done.set(true),
                Ok(false) => {}
                Err(error) => {
                    self.nameplate_done.set(true);
                    self.world.pop_error(
                        "nameplate",
                        format!("the nameplate script did not activate: {error}"),
                    );
                }
            }
        }
        if self.nameplate_done.get() {
            self.progress.set(1.0);
            self.ready.set(true);
        }
        self.ready.get()
    }

    /// Runs the load to completion (the screens' non-staged constructors and tests).
    pub fn run_load_to_end(&self) {
        while !self.step_load() {}
    }

    /// Drops every shared runtime (host tests only; a process keeps them like C# does).
    pub fn reset_shared() {
        let _guard = lock();
        PROCESSES
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
}
