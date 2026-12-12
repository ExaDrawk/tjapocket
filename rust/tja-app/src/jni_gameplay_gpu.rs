//! The GPU present path of the gameplay screen: instead of rasterizing the
//! gameplay composition into several CPU bitmaps (background, static
//! foreground, lane, notes, ending), the same composition is recorded as GPU
//! commands and replayed straight onto the `SurfaceView`'s window surface
//! (`tja_render_gpu::GpuRenderer::present`).
//!
//! The present flow (attach from the Java `Surface`, resize, replay, detach) is
//! the same as [`crate::jni_lua_gpu`]'s; it is kept in its own presenter list
//! because gameplay is keyed by the session handle, which shares no counter
//! with the Lua screen handles. Every call happens on the gameplay GPU thread,
//! so one lock serialises the presenter with the surface slots.

use std::ffi::c_void;
use std::sync::Mutex;

use jni::objects::{JClass, JObject};
use jni::sys::{jboolean, jint, jlong};
use jni::JNIEnv;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

/// One attached gameplay screen: its surface renderer, the window the surface
/// was made from (released on detach) and the recorder reused every frame.
struct Presenter {
    renderer: GpuRenderer,
    window: *mut c_void,
    recorder: GpuFrameRecorder,
}

// SAFETY: a presenter is only touched behind `PRESENTERS`' lock, and wgpu's
// device, queue and surface are themselves `Send`.
unsafe impl Send for Presenter {}

static PRESENTERS: Mutex<Vec<(jlong, Presenter)>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn set_error(message: impl Into<String>) {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = message.into();
}

/// The reason the last attach failed (empty when it succeeded).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayGpuLastError<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::objects::JString<'local> {
    let text = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).unwrap_or_default()
}

/// Attaches a window surface to the gameplay session `handle`. `width` and
/// `height` are the surface size; `frame_width` and `frame_height` are the
/// composition size the recorder replays (the same size the CPU raster uses).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayGpuAttach(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    surface: JObject,
    width: jint,
    height: jint,
    frame_width: jint,
    frame_height: jint,
    stretch: jboolean,
) -> jboolean {
    if surface.is_null() || width <= 0 || height <= 0 || frame_width <= 0 || frame_height <= 0 {
        set_error("the surface or its size is invalid");
        return 0;
    }
    let window =
        unsafe { ndk_sys::ANativeWindow_fromSurface(env.get_native_interface(), surface.as_raw()) };
    if window.is_null() {
        set_error("ANativeWindow_fromSurface returned null");
        return 0;
    }
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = presenters.iter().position(|(h, _)| *h == handle) {
        let (_, old) = presenters.remove(at);
        unsafe { ndk_sys::ANativeWindow_release(old.window as *mut ndk_sys::ANativeWindow) };
    }
    let renderer =
        unsafe { GpuRenderer::new_for_window(window as *mut c_void, width as u32, height as u32) };
    let mut renderer = match renderer {
        Ok(renderer) => renderer,
        Err(reason) => {
            unsafe { ndk_sys::ANativeWindow_release(window) };
            set_error(reason);
            return 0;
        }
    };
    renderer.set_present_stretch(stretch != 0);
    presenters.push((
        handle,
        Presenter {
            renderer,
            window: window as *mut c_void,
            recorder: GpuFrameRecorder::new(frame_width as usize, frame_height as usize),
        },
    ));
    set_error("");
    1
}

/// The view's surface changed size.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayGpuResize(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, presenter)) = presenters.iter_mut().find(|(h, _)| *h == handle) {
        presenter
            .renderer
            .resize_surface(width.max(1) as u32, height.max(1) as u32);
    }
}

/// The composition size changed (the result switches the raster resolution).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayGpuFrameSize(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, presenter)) = presenters.iter_mut().find(|(h, _)| *h == handle) {
        if width > 0 && height > 0 {
            presenter.recorder = GpuFrameRecorder::new(width as usize, height as usize);
        }
    }
}

/// Draws the next complete gameplay frame and presents it. Returns -1 for an
/// unknown handle, 0 while the screen runs.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayGpuRender(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, presenter)) = presenters.iter_mut().find(|(h, _)| *h == handle) else {
        return -1;
    };
    let (width, height) = (presenter.recorder.width, presenter.recorder.height);
    presenter.recorder.clear();
    if !crate::jni_bridge::render_gameplay_gpu(&mut presenter.recorder, width, height) {
        return -1;
    }
    // A failed present keeps the screen running: the next vsync tries again
    // (the surface may be between buffers, e.g. while it is being resized).
    presenter.renderer.present(&presenter.recorder);
    0
}

/// Releases the window surface (the view's surface is going away).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayGpuDetach(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(at) = presenters.iter().position(|(h, _)| *h == handle) else {
        return;
    };
    let (_, presenter) = presenters.remove(at);
    unsafe { ndk_sys::ANativeWindow_release(presenter.window as *mut ndk_sys::ANativeWindow) };
}

/// Drops a session's presenter when the session itself is destroyed.
#[allow(dead_code)]
pub(crate) fn detach(handle: jlong) {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(at) = presenters.iter().position(|(h, _)| *h == handle) else {
        return;
    };
    let (_, presenter) = presenters.remove(at);
    unsafe { ndk_sys::ANativeWindow_release(presenter.window as *mut ndk_sys::ANativeWindow) };
}
