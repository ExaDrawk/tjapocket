//! JNI entry points for the Lua screens hosted on the device: the dan list (`NativeLuaDanActivity`) and the
//! song select (`NativeLuaSelectActivity`). The screens live behind one lock: the World is
//! single-threaded, so every call takes the lock for its whole body.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use jni::objects::{JClass, JIntArray, JShortArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::JNIEnv;
use tja_lua::api::input::Pad;

use crate::lua_dan::{global_for_skin, LuaDanExit, LuaDanScreen};
use crate::lua_process::LuaProcess;
use crate::lua_select::{LuaSelectExit, LuaSelectPaths, LuaSelectScreen};
use crate::lua_sound::SharedBank;

/// One hosted Lua screen. The lock serialises every use of its `Rc` state.
enum Screen {
    Dan(LuaDanScreen),
    Select(LuaSelectScreen),
}

// SAFETY: a screen is only touched inside `with_screen`, which holds `SLOTS`' lock, so its `Rc`s are
// never used from two threads at once.
unsafe impl Send for Screen {}

impl Screen {
    fn bank(&self) -> SharedBank {
        match self {
            Screen::Dan(screen) => screen.audio(),
            Screen::Select(screen) => screen.audio(),
        }
    }

    /// One frame: `None` while it runs, or the exit code (1 play, 2 leave/cancel).
    fn render(&mut self, buf: &mut [u32], width: usize, height: usize, now_ms: f64) -> Option<i32> {
        match self {
            Screen::Dan(screen) => match screen.render(buf, width, height, now_ms) {
                Some(LuaDanExit::Play) => Some(1),
                Some(LuaDanExit::Leave) => Some(2),
                Some(LuaDanExit::Failed) => {
                    set_error(
                        screen
                            .error()
                            .unwrap_or("the dan list could not start")
                            .to_string(),
                    );
                    Some(3)
                }
                None => None,
            },
            Screen::Select(screen) => match screen.render(buf, width, height, now_ms) {
                Some(LuaSelectExit::Play) => Some(1),
                Some(LuaSelectExit::Cancel) => Some(2),
                None => None,
            },
        }
    }

    /// One frame recorded for the GPU present path: `None` while it runs, or
    /// the exit code (1 play, 2 leave/cancel).
    fn render_gpu(
        &mut self,
        recorder: &mut tja_render::gpu::GpuFrameRecorder,
        now_ms: f64,
    ) -> Option<i32> {
        match self {
            Screen::Dan(screen) => match screen.render_gpu(recorder, now_ms) {
                Some(LuaDanExit::Play) => Some(1),
                Some(LuaDanExit::Leave) => Some(2),
                Some(LuaDanExit::Failed) => {
                    set_error(
                        screen
                            .error()
                            .unwrap_or("the dan list could not start")
                            .to_string(),
                    );
                    Some(3)
                }
                None => None,
            },
            Screen::Select(screen) => match screen.render_gpu(recorder, now_ms) {
                Some(LuaSelectExit::Play) => Some(1),
                Some(LuaSelectExit::Cancel) => Some(2),
                None => None,
            },
        }
    }

    /// Deactivates the screen's activity or stage before it is dropped (the modules stay loaded).
    fn close(&mut self) {
        match self {
            Screen::Dan(screen) => screen.close(),
            Screen::Select(screen) => screen.close(),
        }
    }

    fn pad(&mut self, pad: Pad, down: bool) {
        match self {
            Screen::Dan(screen) => screen.pad(pad, down),
            Screen::Select(screen) => screen.pad(pad, down),
        }
    }

    fn notices(&mut self) -> String {
        match self {
            Screen::Dan(screen) => screen.notices().join("\n"),
            Screen::Select(screen) => screen.notices().join("\n"),
        }
    }

    fn profile(&mut self) -> String {
        match self {
            Screen::Dan(screen) => screen.profile_report(),
            Screen::Select(screen) => screen.profile_report(),
        }
    }

    fn diag(&self) -> String {
        match self {
            Screen::Dan(screen) => {
                format!(
                    "frames={} crashed={} {}",
                    screen.frames(),
                    screen.is_crashed(),
                    screen.sound_summary()
                )
            }
            Screen::Select(screen) => {
                let (loaded, playing) = screen.audio_counts();
                let (cpu_textures, cpu_bytes) = tja_render::live_texture_stats();
                let (gpu_textures, gpu_bytes) = tja_render_gpu::gpu_texture_stats();
                let (_, _, _, skin_bytes, skin_budget) = tja_skin::file_cache_stats();
                format!(
                    "sounds={loaded} playing={playing} cpuTextures={cpu_textures} cpuMiB={:.1} gpuTextures={gpu_textures} gpuMiB={:.1} skinCacheMiB={:.1}/{:.1} made[{}] origins[{}]",
                    cpu_bytes as f64 / 1048576.0,
                    gpu_bytes as f64 / 1048576.0,
                    skin_bytes as f64 / 1048576.0,
                    skin_budget as f64 / 1048576.0,
                    tja_lua::api::texture::origin_counts(),
                    tja_render::live_texture_origins(),
                )
            }
        }
    }

    fn play_request(&self) -> Option<(PathBuf, Option<PathBuf>)> {
        match self {
            Screen::Dan(screen) => screen.play_request(),
            Screen::Select(screen) => screen.play_request(),
        }
    }

    /// The course the select mounted (0..4); the dan list always plays course 5.
    fn play_course(&self) -> i32 {
        match self {
            Screen::Dan(_) => 5,
            Screen::Select(screen) => screen.play_course().unwrap_or(0),
        }
    }
}

struct Slots {
    screens: Vec<(jlong, Screen)>,
}

static SLOTS: Mutex<Slots> = Mutex::new(Slots {
    screens: Vec::new(),
});
/// The voice bank of each screen, kept apart from `SLOTS` so the output thread never waits on a render.
static BANKS: Mutex<Vec<(jlong, SharedBank)>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());
static PIXELS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// The startup `_boot` stage runs once per process, before the first select (CStageStartup).
static BOOT_PENDING: AtomicBool = AtomicBool::new(true);

fn set_error(message: impl Into<String>) {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = message.into();
}

fn with_screen<R>(handle: jlong, run: impl FnOnce(&mut Screen) -> R) -> Option<R> {
    // One shared Lua runtime: every screen use is serialised (the World is single-threaded).
    let _lua = crate::lua_process::lock();
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    slots
        .screens
        .iter_mut()
        .find(|(h, _)| *h == handle)
        .map(|(_, screen)| run(screen))
}

/// One frame of the screen `handle` recorded for the GPU present path (the
/// presenter in `jni_lua_gpu`): `None` when the handle is gone, else the exit.
pub(crate) fn render_gpu_frame(
    handle: jlong,
    recorder: &mut tja_render::gpu::GpuFrameRecorder,
    now_ms: f64,
) -> Option<Option<i32>> {
    with_screen(handle, |screen| screen.render_gpu(recorder, now_ms))
}

fn store(screen: Screen) -> jlong {
    let _lua = crate::lua_process::lock();
    let bank = screen.bank();
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    let handle = crate::lua_handles::next();
    slots.screens.push((handle, screen));
    BANKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((handle, bank));
    handle
}

fn read(env: &mut JNIEnv, value: &JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    Some(String::from(env.get_string(value).ok()?))
}

fn bank_of(handle: jlong) -> Option<SharedBank> {
    BANKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(h, _)| *h == handle)
        .map(|(_, bank)| bank.clone())
}

fn render_into(
    env: JNIEnv,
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
            )
        })
    }));
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(_) => {
            set_error("the Lua screen panicked while drawing");
            buf.fill(0xFF00_0000);
            None
        }
    };
    crate::android_pixels::straight_words(buf);
    // SAFETY: u32 and i32 have the same layout; the bytes are copied, not reinterpreted.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
    match outcome {
        None => -1,
        Some(None) => 0,
        Some(Some(code)) => code,
    }
}

fn pad_screen(handle: jlong, pad: jint, down: jboolean) {
    let Some(pad) = Pad::from_name(&pad.to_string()) else {
        return;
    };
    with_screen(handle, |screen| screen.pad(pad, down != 0));
}

fn play_path<'local>(env: JNIEnv<'local>, handle: jlong) -> jni::objects::JString<'local> {
    let path = with_screen(handle, |screen| screen.play_request())
        .flatten()
        .map(|(chart, _)| chart.to_string_lossy().into_owned())
        .unwrap_or_default();
    env.new_string(path).unwrap_or_default()
}

fn play_audio<'local>(env: JNIEnv<'local>, handle: jlong) -> jni::objects::JString<'local> {
    let audio = with_screen(handle, |screen| screen.play_request())
        .flatten()
        .and_then(|(_, audio)| audio)
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    env.new_string(audio).unwrap_or_default()
}

fn notices<'local>(env: JNIEnv<'local>, handle: jlong) -> jni::objects::JString<'local> {
    let text = with_screen(handle, |screen| screen.notices()).unwrap_or_default();
    env.new_string(text).unwrap_or_default()
}

fn profile<'local>(env: JNIEnv<'local>, handle: jlong) -> jni::objects::JString<'local> {
    let text = with_screen(handle, |screen| screen.profile()).unwrap_or_default();
    env.new_string(text).unwrap_or_default()
}

fn diag<'local>(env: JNIEnv<'local>, handle: jlong) -> jni::objects::JString<'local> {
    let text =
        with_screen(handle, |screen| screen.diag()).unwrap_or_else(|| "no screen".to_string());
    env.new_string(text).unwrap_or_default()
}

fn audio_report<'local>(env: JNIEnv<'local>, handle: jlong) -> jni::objects::JString<'local> {
    let text = bank_of(handle)
        .map(|bank| bank.lock().unwrap_or_else(|e| e.into_inner()).take_report())
        .unwrap_or_default();
    env.new_string(text).unwrap_or_default()
}

fn destroy(handle: jlong) {
    {
        let _lua = crate::lua_process::lock();
        let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, screen)) = slots.screens.iter_mut().find(|(h, _)| *h == handle) {
            screen.close();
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

fn audio_fill(env: JNIEnv, handle: jlong, out: JShortArray) {
    let Ok(len) = env.get_array_length(&out) else {
        return;
    };
    let len = len as usize;
    let mut mixed = vec![0f32; len];
    if let Some(bank) = bank_of(handle) {
        bank.lock()
            .unwrap_or_else(|e| e.into_inner())
            .mix(&mut mixed);
    }
    let mut pcm = vec![0i16; len];
    crate::lua_sound::to_i16(&mixed, &mut pcm);
    let _ = env.set_short_array_region(&out, 0, &pcm);
}

// ---- dan list (NativeLuaDanActivity) ------------------------------------------------------------

/// The last error `nativeLuaDanOpen` reported (empty when none).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanLastError<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::objects::JString<'local> {
    let text = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).unwrap_or_default()
}

/// Loads the skin and activates `dan_select`. Returns the handle, or 0 with the reason in
/// `nativeLuaDanLastError`.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanOpen(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    songs_root: JString,
    language: JString,
    auto_play: jboolean,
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
    let songs: Option<PathBuf> = read(&mut env, &songs_root)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let language = read(&mut env, &language)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _lua = crate::lua_process::lock();
        LuaDanScreen::open_shared(&skin, &global, songs.as_deref(), &language, auto_play != 0)
    }));
    match opened {
        Ok(Ok(screen)) => store(Screen::Dan(screen)),
        Ok(Err(message)) => {
            set_error(message);
            0
        }
        Err(_) => {
            set_error("the Lua dan list panicked while opening");
            0
        }
    }
}

/// Runs one frame into `pixels` (`width` x `height`, 0xAARRGGBB). Returns -1 for an unknown handle,
/// 0 while the list runs, 1 once it asked to play, 2 once it asked to leave.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanRender(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
    now_ms: jdouble,
) -> jint {
    render_into(env, handle, pixels, width, height, now_ms)
}

/// A pad went down (`down` != 0) or up. `pad` is the EPad id (`Pad.DECIDE` = 6, `LEFT_CHANGE` = 37).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanPad(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pad: jint,
    down: jboolean,
) {
    pad_screen(handle, pad, down);
}

/// The chart the dan list chose, or "" when it did not ask to play.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanPlayPath<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    play_path(env, handle)
}

/// The audio of the chosen chart, or "" when it names none.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanPlayAudio<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    play_audio(env, handle)
}

/// Errors and notices the Lua side raised since the last call, joined by newlines.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanNotices<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    notices(env, handle)
}

/// The frame profile since the previous call (`LuaDanScreen::profile_report`).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanProfile<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    profile(env, handle)
}

/// Frames drawn, and whether the stage crashed, for the device logs.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanDiag<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    diag(env, handle)
}

/// The output clock, the mixed-output statistics and the play events since the previous call
/// (`VoiceBank::take_report`). "" for an unknown handle.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanAudioReport<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    audio_report(env, handle)
}

/// Closes a screen.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    destroy(handle);
}

/// Fills `out` (interleaved stereo, 48 kHz, 16-bit) with the screen's mixed sounds, for the device's
/// output thread. Silence when the handle is unknown.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaDanAudioFill(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JShortArray,
) {
    audio_fill(env, handle, out);
}

// ---- song select (NativeLuaSelectActivity) ------------------------------------------------------

/// The last error `nativeLuaSelectOpen` reported (empty when none).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectLastError<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::objects::JString<'local> {
    let text = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).unwrap_or_default()
}

/// Loads the skin and activates `song_select_core`. Returns the handle, or 0 with the reason in
/// `nativeLuaSelectLastError`. `ignore_unlockables` is the C# `IgnoreSongUnlockables` setting.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectOpen(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    songs_root: JString,
    language: JString,
    auto_play: jboolean,
    ignore_unlockables: jboolean,
    save_path: JString,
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
    let songs: Option<PathBuf> = read(&mut env, &songs_root)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let language = read(&mut env, &language)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());
    let save: Option<PathBuf> = read(&mut env, &save_path)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _lua = crate::lua_process::lock();
        let run_boot = BOOT_PENDING.swap(false, Ordering::Relaxed);
        LuaSelectScreen::open_shared_with_paths_and_boot(
            LuaSelectPaths {
                skin: &skin,
                global: &global,
                songs_root: songs.as_deref(),
                save_path: save.as_deref(),
            },
            &language,
            auto_play != 0,
            Default::default(),
            run_boot,
        )
    }));
    match opened {
        Ok(Ok(screen)) => {
            screen.set_ignore_song_unlockables(ignore_unlockables != 0);
            store(Screen::Select(screen))
        }
        Ok(Err(message)) => {
            set_error(message);
            0
        }
        Err(_) => {
            set_error("the Lua song select panicked while opening");
            0
        }
    }
}

/// Runs one frame into `pixels` (`width` x `height`, 0xAARRGGBB). Returns -1 for an unknown handle,
/// 0 while the select runs, 1 once it asked to play, 2 once it asked to cancel.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectRender(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
    now_ms: jdouble,
) -> jint {
    render_into(env, handle, pixels, width, height, now_ms)
}

/// A pad went down (`down` != 0) or up (`Pad.DECIDE` = 6, `Cancel` = 5, `LeftChange` = 37, ...).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectPad(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pad: jint,
    down: jboolean,
) {
    pad_screen(handle, pad, down);
}

/// The play or result returned: reactivates the same select (C# keeps latestSongSelect), keeping the
/// Lua state (the cursor) instead of rebuilding the screen.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectResume(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    with_screen(handle, |screen| match screen {
        Screen::Select(select) => select.resume(),
        Screen::Dan(_) => {}
    });
}

/// Opens a stage over the select (`Exit("stage", name)`'s part, LuaStageWrapper.cs:154-171): the
/// tower select is entered with `stage` = "tower_select". `transition` may be empty (the default).
/// Returns whether the skin has that stage.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectSwitchStage(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    stage: JString,
    transition: JString,
) -> jboolean {
    let Some(stage) = read(&mut env, &stage).filter(|name| !name.is_empty()) else {
        return 0;
    };
    let transition = read(&mut env, &transition).filter(|name| !name.is_empty());
    let switched = with_screen(handle, |screen| match screen {
        Screen::Select(select) => select.switch_stage(&stage, transition.as_deref()),
        Screen::Dan(_) => false,
    })
    .unwrap_or(false);
    switched as jboolean
}

/// The chart the select mounted, or "" when it did not ask to play.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectPlayPath<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    play_path(env, handle)
}

/// The audio of the chosen chart, or "" when it names none.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectPlayAudio<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    play_audio(env, handle)
}

/// The course the select mounted for player 1 (`SONGMOUNT:ChosenDifficulty`, 0..4).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectPlayCourse(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    with_screen(handle, |screen| screen.play_course()).unwrap_or(0)
}

/// Errors and notices the Lua side raised since the last call, joined by newlines.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectNotices<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    notices(env, handle)
}

/// The frame profile since the previous call ("" for the select today).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectProfile<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    profile(env, handle)
}

/// The loaded/playing voices and the stage state, for the device logs.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectDiag<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    diag(env, handle)
}

/// The output clock, the mixed-output statistics and the play events since the previous call.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectAudioReport<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    audio_report(env, handle)
}

/// Closes the select.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    destroy(handle);
}

/// Fills `out` (interleaved stereo, 48 kHz, 16-bit) with the select's mixed sounds.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSelectAudioFill(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JShortArray,
) {
    audio_fill(env, handle, out);
}

/// The host save every Lua screen reads (C#: the process-wide `SaveFile`, OpenTaiko.cs:362).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaSetSavePath(
    mut env: JNIEnv,
    _class: JClass,
    save_path: JString,
) {
    let path = read(&mut env, &save_path)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    crate::lua_process::set_save_path(path);
}

/// Loads the skin's Lua modules while the app's startup loading screen runs (C#: the boot stage
/// drives `LoadModulesIncrementally`, CStageStartup.cs:80). Later Lua screens then reuse it.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaWarmUp(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    songs_root: JString,
    language: JString,
    save_path: JString,
) {
    let Some(skin) = read(&mut env, &skin_dir).filter(|s| !s.is_empty()) else {
        return;
    };
    let skin = PathBuf::from(skin);
    let Some(global) = global_for_skin(&skin) else {
        return;
    };
    let save: Option<PathBuf> = read(&mut env, &save_path)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    if save.is_some() {
        crate::lua_process::set_save_path(save.clone());
    }
    let songs: Option<PathBuf> = read(&mut env, &songs_root)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let language = read(&mut env, &language)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());
    let _lua = crate::lua_process::lock();
    let process = LuaProcess::acquire(&skin, &global, &language, save.as_deref());
    if let Some(songs) = songs {
        process.install_songs(&songs);
    }
    process
        .world
        .state::<tja_lua::api::config::ConfigStore>()
        .set_language(&language);
    process.run_load_to_end();
}
