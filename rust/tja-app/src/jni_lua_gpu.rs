//! The GPU present path of the Lua screens: instead of handing a finished CPU
//! frame to a bitmap (`setPixels` + a scaled copy on the UI thread), the screen
//! records its draw list and the recorded frame is replayed straight onto the
//! `SurfaceView`'s window surface at the device resolution (see
//! `tja_render_gpu::GpuRenderer::present`).
//!
//! Off by default: `NativeLuaScreenActivity` only attaches a surface when the
//! activity was started with the `gpuPresent` extra. Every call happens on the
//! render thread, so one lock serialises the presenter with the screen slots.

use std::ffi::c_void;
use std::sync::Mutex;

use jni::objects::{JClass, JObject};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::JNIEnv;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

/// One attached screen: its surface renderer, the window the surface was made
/// from (released on detach) and the recorder reused every frame.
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
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaGpuLastError<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::objects::JString<'local> {
    let text = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).unwrap_or_default()
}

/// Attaches a window surface to the screen `handle`. The surface is the Java
/// `Surface` of the view; its native window is kept until detach.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaGpuAttach(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    surface: JObject,
    width: jint,
    height: jint,
) -> jboolean {
    if surface.is_null() || width <= 0 || height <= 0 {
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
    let renderer = match renderer {
        Ok(renderer) => renderer,
        Err(reason) => {
            unsafe { ndk_sys::ANativeWindow_release(window) };
            set_error(reason);
            return 0;
        }
    };
    let width = crate::lua_dan::LOGICAL_WIDTH;
    let height = crate::lua_dan::LOGICAL_HEIGHT;
    presenters.push((
        handle,
        Presenter {
            renderer,
            window: window as *mut c_void,
            recorder: GpuFrameRecorder::new(width, height),
        },
    ));
    set_error("");
    1
}

/// The view's surface changed size.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaGpuResize(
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

/// Draws the screen's next frame and presents it. Returns -1 for an unknown
/// handle, 0 while the screen runs, a positive exit code once it asked to exit.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaGpuRender(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    now_ms: jdouble,
) -> jint {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, presenter)) = presenters.iter_mut().find(|(h, _)| *h == handle) else {
        return -1;
    };
    presenter.recorder.clear();
    let outcome = crate::jni_lua_screens::render_gpu_frame(handle, &mut presenter.recorder, now_ms)
        .or_else(|| {
            crate::jni_lua_result::render_gpu_frame(handle, &mut presenter.recorder, now_ms)
        })
        .or_else(|| {
            crate::jni_lua_cutscene::render_gpu_frame(handle, &mut presenter.recorder, now_ms)
        });
    let presented = presenter.renderer.present(&presenter.recorder);
    if !presented && presenter.recorder.draws.is_empty() {
        return -1;
    }
    match outcome {
        None => -1,
        Some(None) => 0,
        Some(Some(code)) => code,
    }
}

/// Releases the window surface (the view's surface is going away).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaGpuDetach(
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

/// Drops a screen's presenter when the screen itself is destroyed.
pub(crate) fn detach(handle: jlong) {
    let mut presenters = PRESENTERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(at) = presenters.iter().position(|(h, _)| *h == handle) else {
        return;
    };
    let (_, presenter) = presenters.remove(at);
    unsafe { ndk_sys::ANativeWindow_release(presenter.window as *mut ndk_sys::ANativeWindow) };
}
