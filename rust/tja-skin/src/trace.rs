//! Verification-only trace hook for the dan rainbow counters. Off unless the app enables it
//! (tja-app `debug_log::set_enabled`, debug builds only). The sink is installed by tja-app, which owns logcat.
//! Nothing is formatted while tracing is off.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static ENABLED: AtomicBool = AtomicBool::new(false);
static SINK: OnceLock<fn(&str)> = OnceLock::new();

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn install_sink(sink: fn(&str)) {
    let _ = SINK.set(sink);
}

/// Emits the message built by `message` only when tracing is on and a sink is installed.
pub fn emit(message: impl FnOnce() -> String) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    if let Some(sink) = SINK.get() {
        sink(&message());
    }
}
