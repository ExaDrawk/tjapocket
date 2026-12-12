//! OpenTaiko 0.7.0.7 skin Lua runtime for TJA Pocket.
//!
//! One Lua state per module script (like `CLuaScript`), a Lua-side sandbox identical in effect
//! to `LuaSecurity`, the same `require` search order, the same lifecycle (onStart/activate
//! coroutines on an 8 ms time budget, update/draw, Exit) and the OpenTaiko global API tables.
//!
//! Threading contract: a `Ctx`/`World` and everything that holds one are used from ONE thread
//! (the frame thread). mlua is built with `send` (workspace feature unification), so those
//! single-thread types opt in with [`single_thread!`].

pub mod api;
pub mod background;
pub mod ctx;
pub mod error;
pub mod lifecycle;
pub mod modules;
pub mod profile;
pub mod sandbox;
pub mod script;
pub mod transition;
pub mod world;

pub use ctx::{Ctx, ScriptInfo, ScriptKind};
pub use error::Notice;
pub use lifecycle::{ExitRequest, ExitTarget, ModuleLoader, ModuleRegistry, StageHandle};
pub use script::ScriptVm;
pub use world::{Env, World};

/// Single-thread holder for closures given to mlua (`send` feature): wraps any `Rc`-bearing value.
/// Always go through [`Local::get`] inside the closure so the whole wrapper is captured (edition
/// 2021 closures otherwise capture the inner field and lose the `Send` impl).
pub struct Local<T>(T);
unsafe impl<T> Send for Local<T> {}
impl<T> Local<T> {
    pub fn new(value: T) -> Local<T> {
        Local(value)
    }
    pub fn get(&self) -> &T {
        &self.0
    }
}

/// Marks types that hold `Rc`/raw pointers as `Send` for mlua's `send` feature. Sound only
/// because every Lua state and every value that reaches it lives on the single frame thread.
/// Userdata also need `Sync`: such types add `unsafe impl Sync` next to this macro.
#[macro_export]
macro_rules! single_thread {
    ($($t:ty),* $(,)?) => { $(unsafe impl Send for $t {})* };
}
