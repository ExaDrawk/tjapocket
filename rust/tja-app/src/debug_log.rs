//! Verification-only logging to logcat. Off until the app enables it (nativeSetDebugLog, debug builds only).
//! stderr from the app process does not reach logcat, so the Android path calls __android_log_write directly.

#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "android")]
static ENABLED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "android")]
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    // The skin's trace goes to logcat with the same switch.
    tja_skin::trace::install_sink(skin_trace_sink);
    tja_skin::trace::set_enabled(enabled);
}

#[cfg(target_os = "android")]
fn skin_trace_sink(message: &str) {
    log("TjaDanRainbow", message);
}

#[cfg(target_os = "android")]
pub fn log(tag: &str, message: &str) {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int};

    #[link(name = "log")]
    extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }
    const ANDROID_LOG_INFO: c_int = 4;

    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let tag = CString::new(tag).unwrap_or_default();
    let text = CString::new(message.replace('\0', " ")).unwrap_or_default();
    // SAFETY: both pointers come from live CStrings that outlive the call.
    unsafe {
        __android_log_write(ANDROID_LOG_INFO, tag.as_ptr(), text.as_ptr());
    }
}

#[cfg(not(target_os = "android"))]
pub fn log(_tag: &str, _message: &str) {}
