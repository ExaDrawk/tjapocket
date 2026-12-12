//! Process-wide runtime state shared by every script VM (what C# keeps in statics / `OpenTaiko.*`).

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use tja_render::Frame;

use crate::error::Notice;
use crate::lifecycle::ExitRequest;

/// Paths and fixed facts of the running skin.
#[derive(Debug, Clone)]
pub struct Env {
    /// The skin folder (`CSkin.Path("")`): contains `Modules/`, `Graphics/`, `Locales/`...
    pub skin_dir: PathBuf,
    /// The `Global` folder (contains `Modules/Lib`, `Modules/Stages`...), when installed.
    pub global_dir: Option<PathBuf>,
    /// The skin's logical resolution (SkinConfig `Resolution`).
    pub resolution: (u32, u32),
    /// UI language code (`Locales/<code>/`).
    pub lang: String,
}

impl Env {
    pub fn new(skin_dir: impl Into<PathBuf>) -> Env {
        Env {
            skin_dir: skin_dir.into(),
            global_dir: None,
            resolution: (1920, 1080),
            lang: "en".into(),
        }
    }
}

pub struct World {
    env: RefCell<Env>,
    frame: Cell<*mut Frame<'static>>,
    frame_busy: Cell<bool>,
    states: RefCell<HashMap<TypeId, Rc<dyn Any>>>,
    notices: RefCell<Vec<Notice>>,
    logs: RefCell<Vec<String>>,
    exit: RefCell<Option<ExitRequest>>,
    time_ms: Cell<i64>,
    delta_time: Cell<f32>,
    /// The scripts whose Lua code runs now (innermost last): `(name, writable)`.
    running: RefCell<Vec<(String, bool)>>,
    /// The logical resolution the running stage draws in (STAGES:SetResolution), else the skin's.
    logical: Cell<(u32, u32)>,
}

crate::single_thread!(World);

impl World {
    pub fn new(env: Env) -> Rc<World> {
        let logical = env.resolution;
        Rc::new(World {
            env: RefCell::new(env),
            frame: Cell::new(std::ptr::null_mut()),
            frame_busy: Cell::new(false),
            states: RefCell::new(HashMap::new()),
            notices: RefCell::new(Vec::new()),
            logs: RefCell::new(Vec::new()),
            exit: RefCell::new(None),
            time_ms: Cell::new(0),
            delta_time: Cell::new(1.0 / 60.0),
            running: RefCell::new(Vec::new()),
            logical: Cell::new(logical),
        })
    }

    pub fn env(&self) -> std::cell::Ref<'_, Env> {
        self.env.borrow()
    }
    pub fn env_mut(&self) -> std::cell::RefMut<'_, Env> {
        self.env.borrow_mut()
    }

    /// A process-wide state object keyed by its type, created on first use. API modules keep their
    /// own state here (interior mutability inside `T`), so no central struct has to know them.
    pub fn state<T: Default + 'static>(&self) -> Rc<T> {
        let id = TypeId::of::<T>();
        if let Some(found) = self.states.borrow().get(&id) {
            return found.clone().downcast::<T>().expect("state type");
        }
        let created = Rc::new(T::default());
        self.states.borrow_mut().insert(id, created.clone());
        created
    }

    // ---- time (Game.TimeMs / fps.deltaTime) -------------------------------------------------

    pub fn set_time(&self, time_ms: i64, delta_seconds: f32) {
        self.time_ms.set(time_ms);
        self.delta_time.set(delta_seconds);
    }
    pub fn time_ms(&self) -> i64 {
        self.time_ms.get()
    }
    pub fn delta_time(&self) -> f32 {
        self.delta_time.get()
    }

    // ---- logical resolution -----------------------------------------------------------------

    pub fn logical_resolution(&self) -> (u32, u32) {
        self.logical.get()
    }
    pub fn set_logical_resolution(&self, size: (u32, u32)) {
        self.logical.set(size);
    }

    // ---- frame (drawing target, valid only while the host draws) ----------------------------

    /// Makes `frame` the drawing target for the duration of `run`; `with_frame` is a no-op outside.
    // The intermediate cast launders the frame lifetime to 'static for the stored pointer.
    #[allow(clippy::unnecessary_cast)]
    pub fn scope_frame<R>(&self, frame: &mut Frame, run: impl FnOnce() -> R) -> R {
        struct Reset<'a>(&'a World, *mut Frame<'static>);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                self.0.frame.set(self.1);
            }
        }
        let previous = self.frame.get();
        // SAFETY: the pointer is only dereferenced inside `with_frame` while `run` executes on this
        // thread, and `Reset` restores the previous value before `frame`'s borrow ends.
        let ptr = frame as *mut Frame as *mut Frame<'static>;
        self.frame.set(ptr);
        let _reset = Reset(self, previous);
        run()
    }

    /// Runs `draw` on the current frame; `None` when nothing is being drawn (or a draw is already
    /// running), which makes drawing calls outside `draw()` harmless no-ops.
    pub fn with_frame<R>(&self, draw: impl FnOnce(&mut Frame) -> R) -> Option<R> {
        let ptr = self.frame.get();
        if ptr.is_null() || self.frame_busy.replace(true) {
            return None;
        }
        // SAFETY: see `scope_frame`; `frame_busy` rules out aliasing &mut.
        let result = draw(unsafe { &mut *ptr });
        self.frame_busy.set(false);
        Some(result)
    }

    pub fn has_frame(&self) -> bool {
        !self.frame.get().is_null()
    }

    // ---- notices (LogNotification.PopError) -------------------------------------------------

    pub fn pop_error(&self, script: &str, message: impl Into<String>) {
        self.notices.borrow_mut().push(Notice {
            script: script.to_string(),
            message: message.into(),
        });
    }
    pub fn notice_count(&self) -> usize {
        self.notices.borrow().len()
    }
    pub fn drain_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.notices.borrow_mut())
    }

    /// `Trace.TraceInformation`: script `debugLog` output (not an error card).
    pub fn log(&self, message: impl Into<String>) {
        self.logs.borrow_mut().push(message.into());
    }
    pub fn drain_logs(&self) -> Vec<String> {
        std::mem::take(&mut *self.logs.borrow_mut())
    }

    // ---- exit requests ------------------------------------------------------------------------

    pub fn request_exit(&self, request: ExitRequest) {
        *self.exit.borrow_mut() = Some(request);
    }
    pub fn take_exit(&self) -> Option<ExitRequest> {
        self.exit.borrow_mut().take()
    }

    // ---- read-only modules (CLuaScript._running / BlockedInReadOnly) -----------------------------

    pub(crate) fn enter_script(&self, name: &str, writable: bool) {
        self.running.borrow_mut().push((name.to_string(), writable));
    }
    pub(crate) fn leave_script(&self) {
        self.running.borrow_mut().pop();
    }

    /// True, after logging the read-only error, when the Lua code running now belongs to a
    /// read-only module (for calls on objects that are not per-script globals).
    pub fn blocked_in_read_only(&self, member: &str) -> bool {
        let running = self.running.borrow();
        match running.last() {
            Some((name, false)) => {
                let name = name.clone();
                drop(running);
                self.block_write(&name, member);
                true
            }
            _ => false,
        }
    }

    /// `CLuaScript.BlockWrite`.
    pub fn block_write(&self, script: &str, member: &str) {
        self.pop_error(
            script,
            format!("[ROActivity] '{member}' is a write operation and is not allowed in a read-only module."),
        );
    }
}
