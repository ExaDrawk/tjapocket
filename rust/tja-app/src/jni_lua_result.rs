//! JNI entry points for the Lua result screen (NativeLuaResultActivity.kt, NativeBridge.kt). The game takes a
//! snapshot of the finished play (`nativeLuaResultSnapshot`, in `jni_bridge.rs` where the session is), and the
//! result activity opens the screen from that snapshot. The screens sit behind one lock, as in `jni_lua_dan.rs`.

use std::path::PathBuf;
use std::sync::Mutex;

use jni::objects::{JClass, JIntArray, JShortArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::JNIEnv;
use tja_core::PlayResultTja;
use tja_lua::api::input::Pad;

use crate::lua_dan::global_for_skin;
use crate::lua_result::{
    dan_result_info, regular_result_info, LuaResultScreen, ResultHost, RESULTS_DAN,
};
use crate::lua_sound::SharedBank;

/// A finished play waiting to be shown: the result, what the stage knows beyond it, and the activity's name.
pub struct ResultSnapshot {
    pub play: PlayResultTja,
    pub host: ResultHost,
    pub name: &'static str,
}

/// A screen moved between the JNI threads. The lock serialises every use of its `Rc` state.
struct SendScreen(LuaResultScreen);

// SAFETY: a screen is only touched inside `with_screen`, which holds `SLOTS`' lock, so its `Rc`s are
// never used from two threads at once.
unsafe impl Send for SendScreen {}

struct Slots {
    screens: Vec<(jlong, SendScreen)>,
}

static SNAPSHOTS: Mutex<Vec<(jlong, ResultSnapshot)>> = Mutex::new(Vec::new());
static NEXT_SNAPSHOT: Mutex<jlong> = Mutex::new(1);
static SLOTS: Mutex<Slots> = Mutex::new(Slots {
    screens: Vec::new(),
});
/// The voice bank of each screen, kept apart from `SLOTS` so the output thread never waits on a render.
static BANKS: Mutex<Vec<(jlong, SharedBank)>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());
static PIXELS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Stores a finished play for the result activity; the id is what `nativeLuaResultOpen` takes.
pub fn store_snapshot(play: PlayResultTja, host: ResultHost, name: &'static str) -> jlong {
    let mut next = NEXT_SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
    let id = *next;
    *next += 1;
    SNAPSHOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((id, ResultSnapshot { play, host, name }));
    id
}

fn take_snapshot(id: jlong) -> Option<ResultSnapshot> {
    let mut snapshots = SNAPSHOTS.lock().unwrap_or_else(|e| e.into_inner());
    let at = snapshots.iter().position(|(snapshot, _)| *snapshot == id)?;
    Some(snapshots.remove(at).1)
}

fn set_error(message: impl Into<String>) {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = message.into();
}

fn with_screen<R>(handle: jlong, run: impl FnOnce(&mut LuaResultScreen) -> R) -> Option<R> {
    // One shared Lua runtime: every screen use is serialised (the World is single-threaded).
    let _lua = crate::lua_process::lock();
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    slots
        .screens
        .iter_mut()
        .find(|(h, _)| *h == handle)
        .map(|(_, screen)| run(&mut screen.0))
}

/// One frame of the result `handle` recorded for the GPU present path: `None`
/// when the handle is gone, else the exit code (1 once the player left).
pub(crate) fn render_gpu_frame(
    handle: jlong,
    recorder: &mut tja_render::gpu::GpuFrameRecorder,
    now_ms: f64,
) -> Option<Option<i32>> {
    with_screen(handle, |screen| {
        screen.render_gpu(recorder, now_ms);
        if screen.finished() {
            1
        } else {
            0
        }
    })
    .map(Some)
}

fn read(env: &mut JNIEnv, value: &JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    Some(String::from(env.get_string(value).ok()?))
}

/// The last error `nativeLuaResultOpen` reported (empty when none).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultLastError<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::objects::JString<'local> {
    let text = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).unwrap_or_default()
}

/// Opens the result screen of a snapshot and activates it with the play. Returns the handle, or 0 with the reason in
/// `nativeLuaResultLastError` (the skin has no such activity, or it failed to load): the game keeps its Rust result.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultOpen(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    language: JString,
    auto_play: jboolean,
    snapshot: jlong,
) -> jlong {
    let Some(skin) = read(&mut env, &skin_dir).filter(|s| !s.is_empty()) else {
        set_error("the skin folder is not set");
        return 0;
    };
    let skin = PathBuf::from(skin);
    let Some(global) = global_for_skin(&skin) else {
        set_error(format!(
            "no Global folder beside the System folder of {}",
            skin.display()
        ));
        return 0;
    };
    let language = read(&mut env, &language)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());
    let Some(snapshot) = take_snapshot(snapshot) else {
        set_error("the result snapshot is gone");
        return 0;
    };
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _lua = crate::lua_process::lock();
        let mut screen =
            LuaResultScreen::open_shared(&skin, &global, snapshot.name, &language, auto_play != 0)?;
        let info = if snapshot.name == RESULTS_DAN {
            dan_result_info(&snapshot.play, &snapshot.host)
        } else {
            regular_result_info(&snapshot.play, &snapshot.host)
        };
        screen.activate(&info)?;
        Ok::<_, String>(screen)
    }));
    match opened {
        Ok(Ok(screen)) => {
            let bank = screen.audio();
            let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
            let handle = crate::lua_handles::next();
            slots.screens.push((handle, SendScreen(screen)));
            BANKS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((handle, bank));
            handle
        }
        Ok(Err(message)) => {
            set_error(message);
            0
        }
        Err(_) => {
            set_error("the Lua result screen panicked while opening");
            0
        }
    }
}

/// Warms the shared process and the result's assets for a later real open: opens the screen of
/// [snapshot], drives the staged load and the first draws to completion on this (background)
/// thread, then discards the screen. The process, its texture cache and its decoded sounds stay
/// loaded, so the real open at the result does not pay the module load or the first-draw decodes
/// behind its black cover. Returns false when the skin has no such activity (the caller then
/// keeps its usual path); the snapshot is consumed either way.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultPreload(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    language: JString,
    auto_play: jboolean,
    snapshot: jlong,
) -> jboolean {
    let Some(skin) = read(&mut env, &skin_dir).filter(|s| !s.is_empty()) else {
        return 0;
    };
    let skin = PathBuf::from(skin);
    let Some(global) = global_for_skin(&skin) else {
        return 0;
    };
    let language = read(&mut env, &language)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());
    let Some(snapshot) = take_snapshot(snapshot) else {
        return 0;
    };
    let warmed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _lua = crate::lua_process::lock();
        let mut screen =
            LuaResultScreen::open_shared(&skin, &global, snapshot.name, &language, auto_play != 0)?;
        let info = if snapshot.name == RESULTS_DAN {
            dan_result_info(&snapshot.play, &snapshot.host)
        } else {
            regular_result_info(&snapshot.play, &snapshot.host)
        };
        screen.activate(&info)?;
        // Drive the staged load (and the activation it releases) to completion, then a few
        // frames so the first draws' decodes and bakes also happen here.
        let width = crate::lua_dan::LOGICAL_WIDTH;
        let height = crate::lua_dan::LOGICAL_HEIGHT;
        let mut scratch = vec![0u32; width * height];
        let mut now_ms = 0.0f64;
        let mut guard = 0usize;
        while screen.is_starting() && guard < 20_000 {
            screen.render(&mut scratch, width, height, now_ms);
            now_ms += 16.7;
            guard += 1;
        }
        for _ in 0..8 {
            screen.render(&mut scratch, width, height, now_ms);
            now_ms += 16.7;
        }
        screen.close();
        Ok::<_, String>(())
    }));
    match warmed {
        Ok(Ok(())) => 1,
        Ok(Err(message)) => {
            set_error(message);
            0
        }
        Err(_) => {
            set_error("the Lua result preload panicked");
            0
        }
    }
}

/// Runs one frame into `pixels` (`width` x `height`, 0xAARRGGBB). Returns -1 for an unknown handle, 0 while the
/// result runs, 1 once the player left it.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultRender(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
    now_ms: jdouble,
) -> jint {
    let len = match env.get_array_length(&pixels) {
        Ok(len) => len as usize,
        Err(_) => return -1,
    };
    let mut scratch = PIXELS.lock().unwrap_or_else(|e| e.into_inner());
    if scratch.len() < len {
        scratch.resize(len, 0);
    }
    let buf = &mut scratch[..len];
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_screen(handle, |screen| {
            screen.render(
                &mut *buf,
                width.max(0) as usize,
                height.max(0) as usize,
                now_ms,
            );
            screen.finished()
        })
    }));
    let finished = match outcome {
        Ok(Some(finished)) => finished,
        Ok(None) => return -1,
        Err(_) => {
            set_error("the Lua result screen panicked while drawing");
            buf.fill(0xFF00_0000);
            true
        }
    };
    crate::android_pixels::straight_words(buf);
    // SAFETY: u32 and i32 have the same layout; the bytes are copied, not reinterpreted.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
    if finished {
        1
    } else {
        0
    }
}

/// Errors and notices the Lua side raised since the last call, joined by newlines (a per-call cut-off is one).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultNotices<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let text = with_screen(handle, |screen| screen.notices().join("\n")).unwrap_or_default();
    env.new_string(text).unwrap_or_default()
}

/// A pad went down (`down` != 0) or up. `pad` is the EPad id (`Pad.DECIDE` = 6, `LEFT_CHANGE` = 37).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultPad(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pad: jint,
    down: jboolean,
) {
    let Some(pad) = Pad::from_name(&pad.to_string()) else {
        return;
    };
    with_screen(handle, |screen| screen.pad(pad, down != 0));
}

/// Closes a screen.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    {
        let _lua = crate::lua_process::lock();
        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, screen)) = slots.screens.iter_mut().find(|(h, _)| *h == handle) {
            screen.0.close();
        }
        slots.screens.retain(|(h, _)| *h != handle);
        BANKS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(h, _)| *h != handle);
    }
    // After the slots lock is released: a render holds the presenter lock first.
    crate::jni_lua_gpu::detach(handle);
}

/// Fills `out` (interleaved stereo, 48 kHz, 16-bit) with the screen's mixed sounds, for the device's output thread.
/// Silence when the handle is unknown.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultAudioFill(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JShortArray,
) {
    let Ok(len) = env.get_array_length(&out) else {
        return;
    };
    let len = len as usize;
    let bank = BANKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(h, _)| *h == handle)
        .map(|(_, bank)| bank.clone());
    let mut mixed = vec![0f32; len];
    if let Some(bank) = bank {
        bank.lock()
            .unwrap_or_else(|e| e.into_inner())
            .mix(&mut mixed);
    }
    let mut pcm = vec![0i16; len];
    crate::lua_sound::to_i16(&mixed, &mut pcm);
    let _ = env.set_short_array_region(&out, 0, &pcm);
}
