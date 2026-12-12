//! The intro and outro cutscenes for the Lua runtime. `cutscene.rs` decides what plays and which triggers it writes;
//! `lua_cutscene.rs` runs the skin's `cutscene` ROActivity. The game asks for the intro when a song is chosen, before
//! its loading (OpenTaiko.cs:1078-1086, CStageCutScene IntroFinished -> EnterSongLoad, :889-890), and for the outro
//! when the results close, before song select (OpenTaiko.cs:1030-1038, OutroFinishedFadeOut -> NextSongSelectStage,
//! :894-896).
//!
//! A handle of 0 means "no cutscene here" (no video in the list, the skin has no such ROActivity, or the open failed):
//! the game then goes on as C# does when `LoadCutScenes` is false (OpenTaiko.cs:1080) or the skin lacks the activity
//! (CStageCutScene.cs:38-39). The reason is in `nativeCutSceneLastError`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jni::objects::{JClass, JIntArray, JShortArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::JNIEnv;
use tja_lua::api::input::Pad;

use crate::cutscene::{self, CutSceneMode, CutScenePlan, CutScenePlay};
use crate::lua_cutscene::{CutSceneStep, LuaCutScene};
use crate::lua_dan::{global_for_skin, LuaDanScreen};
use crate::lua_sound::SharedBank;
use tja_lua::api::savefile::{
    read_active_triggers, set_active_trigger, triggers_db_in, PRIMARY_SAVE_ID,
};

/// A screen moved between the JNI threads. The lock serialises every use of its `Rc` state.
struct SendCutScene(LuaCutScene);

// SAFETY: a screen is only touched inside `with_screen`, which holds the Lua runtime's lock, so its `Rc`s are never
// used from two threads at once.
unsafe impl Send for SendCutScene {}

static SLOTS: Mutex<Vec<(jlong, SendCutScene)>> = Mutex::new(Vec::new());
/// The voice bank of each screen, kept apart from `SLOTS` so the output thread never waits on a render.
static BANKS: Mutex<Vec<(jlong, SharedBank)>> = Mutex::new(Vec::new());
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());
static PIXELS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn set_error(message: impl Into<String>) {
    *LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = message.into();
}

fn with_screen<R>(handle: jlong, run: impl FnOnce(&mut LuaCutScene) -> R) -> Option<R> {
    // One shared Lua runtime: every screen use is serialised (the World is single-threaded).
    let _lua = crate::lua_process::lock();
    let mut slots = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
    slots
        .iter_mut()
        .find(|(h, _)| *h == handle)
        .map(|(_, screen)| run(&mut screen.0))
}

fn read(env: &mut JNIEnv, value: &JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    Some(String::from(env.get_string(value).ok()?))
}

/// A chart's relative path made absolute beside the chart, as C# builds `FullPath` (CTja.cs:4001-4005).
fn resolve(base: &Path, relative: &str) -> PathBuf {
    let relative = relative.replace('\\', "/");
    let path = Path::new(&relative);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Plans one mode for the chart and writes the triggers the plan sets, as `LoadCutScenes` does. None when nothing
/// plays (the intro's one entry is missing or judged out, or no outro qualifies).
fn plan_for(
    chart: &Path,
    save_dir: &Path,
    mode: CutSceneMode,
    play: CutScenePlay,
) -> Result<Option<CutScenePlan>, String> {
    let bytes = std::fs::read(chart).map_err(|error| format!("{}: {error}", chart.display()))?;
    let text = tja_core::decode(&bytes);
    let song = tja_core::parse_with(&text, tja_core::ParseOptions::new(&chart.to_string_lossy()))
        .map_err(|_| format!("{}: the chart did not parse", chart.display()))?;
    let base = chart.parent().unwrap_or(Path::new("."));
    let uid = chart.to_string_lossy().into_owned();
    let entries: Vec<_> = match mode {
        CutSceneMode::Intro => song
            .cut_scene_intro
            .iter()
            .map(|cutscene| (cutscene.clone(), resolve(base, &cutscene.path)))
            .collect(),
        CutSceneMode::Outro => song
            .cut_scene_outros
            .iter()
            .map(|cutscene| (cutscene.clone(), resolve(base, &cutscene.path)))
            .collect(),
    };
    if entries.is_empty() {
        return Ok(None);
    }
    // The save's global triggers, in the same `Saves.db3` the Lua `SaveFile` reads (DBSaves.cs:331-351).
    let db = triggers_db_in(save_dir);
    let triggers =
        read_active_triggers(&db, PRIMARY_SAVE_ID).map_err(|error| format!("triggers: {error}"))?;
    let plan = cutscene::plan(mode, &uid, &entries, play, &triggers);
    // The judge's writes persist even when the cutscene itself cannot open (C# writes them before ChangeStage).
    for (name, value) in &plan.writes {
        set_active_trigger(&db, PRIMARY_SAVE_ID, name, *value)
            .map_err(|error| format!("triggers: {error}"))?;
    }
    Ok(if plan.paths.is_empty() {
        None
    } else {
        Some(plan)
    })
}

/// The outro's play: the finished play's clear status as the save keeps it (`ClearStatusesSaved[0]`, CStageCutScene
/// :96), and whether a score registered (`IsScoreValid[0]`, :93: an auto play registers none).
fn outro_play(auto_play: bool) -> Option<CutScenePlay> {
    crate::jni_bridge::with_session(|session| {
        let result = session.result();
        let saved = tja_library::score_store::clear_status(
            result.cleared,
            result.good,
            result.bad,
            result.mine,
        );
        CutScenePlay {
            auto_play,
            score_valid: !auto_play,
            saved_clear_status: saved,
        }
    })
}

/// Opens the skin's cutscene activity with the plan. The activity starts at once, as `Activate` does.
fn open_screen(skin: &Path, language: &str, plan: &CutScenePlan) -> Result<LuaCutScene, String> {
    let global = global_for_skin(skin).ok_or_else(|| {
        format!(
            "no Global folder beside the System folder of {}",
            skin.display()
        )
    })?;
    let mut screen = LuaCutScene::open(skin, &global, language)?;
    screen.activate(&plan.paths, plan.fade_seconds)?;
    Ok(screen)
}

/// Plans and opens one cutscene. Returns the handle, or 0 when nothing plays (the reason goes to the last error).
fn start(
    env: &mut JNIEnv,
    skin_dir: &JString,
    language: &JString,
    save_dir: &JString,
    chart: &JString,
    mode: CutSceneMode,
    play: Option<CutScenePlay>,
) -> jlong {
    let Some(skin) = read(env, skin_dir)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
    else {
        set_error("the skin folder is not set");
        return 0;
    };
    let language = read(env, language)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ja".to_string());
    let Some(save_dir) = read(env, save_dir)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
    else {
        set_error("the save folder is not set");
        return 0;
    };
    let Some(chart) = read(env, chart)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
    else {
        set_error("the chart is not set");
        return 0;
    };
    let Some(play) = play else {
        set_error("no play to judge (no session)");
        return 0;
    };
    let plan = match plan_for(&chart, &save_dir, mode, play) {
        Ok(Some(plan)) => plan,
        Ok(None) => {
            set_error("");
            return 0;
        }
        Err(message) => {
            set_error(message);
            return 0;
        }
    };
    let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _lua = crate::lua_process::lock();
        open_screen(&skin, &language, &plan)
    }));
    match opened {
        Ok(Ok(screen)) => {
            let bank = screen.audio();
            let handle = crate::lua_handles::next();
            SLOTS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((handle, SendCutScene(screen)));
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
            set_error("the cutscene panicked while opening");
            0
        }
    }
}

/// The last reason a cutscene call returned 0 (empty when there was no cutscene to play).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneLastError<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::objects::JString<'local> {
    let text = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(text).unwrap_or_default()
}

/// The intro before a song loads (`CStageCutScene.LoadCutScenes(stage, true)`). `auto_play` plays none.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneIntro(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    language: JString,
    save_dir: JString,
    chart: JString,
    auto_play: jboolean,
) -> jlong {
    let play = CutScenePlay {
        auto_play: auto_play != 0,
        score_valid: false,
        saved_clear_status: 0,
    };
    start(
        &mut env,
        &skin_dir,
        &language,
        &save_dir,
        &chart,
        CutSceneMode::Intro,
        Some(play),
    )
}

/// The outro after the results (`CStageCutScene.LoadCutScenes(stage)`), judged on the session's finished play.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneOutro(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    language: JString,
    save_dir: JString,
    chart: JString,
    auto_play: jboolean,
) -> jlong {
    let play = outro_play(auto_play != 0);
    start(
        &mut env,
        &skin_dir,
        &language,
        &save_dir,
        &chart,
        CutSceneMode::Outro,
        play,
    )
}

/// Runs one frame into `pixels` (`width` x `height`, 0xAARRGGBB). Returns -1 for an unknown handle, 0 while the
/// cutscene runs, 1 once it has finished (the game then goes on).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneRender(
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
            screen.step(now_ms);
            LuaDanScreen::blit_logical(
                screen.logical(),
                buf,
                width.max(0) as usize,
                height.max(0) as usize,
            );
            screen.is_finished()
        })
    }));
    let finished = match outcome {
        Ok(Some(finished)) => finished,
        Ok(None) => return -1,
        Err(_) => {
            set_error("the cutscene panicked while drawing");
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

/// One frame of the cutscene `handle` recorded for the GPU present path (the presenter in
/// `jni_lua_gpu`): `None` when the handle is gone, else the exit code (1 once it finished).
pub(crate) fn render_gpu_frame(
    handle: jlong,
    recorder: &mut tja_render::gpu::GpuFrameRecorder,
    now_ms: f64,
) -> Option<Option<i32>> {
    with_screen(handle, |screen| {
        if screen.step_gpu(recorder, now_ms) == CutSceneStep::Finished {
            1
        } else {
            0
        }
    })
    .map(Some)
}

/// A pad went down or up (Esc or the pad's cancel opens the pause popup, the script handles the rest).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutScenePad(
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

/// The voice bank the output thread mixes for the cutscene's audio (the videos' sounds).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneAudioFill(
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

/// Errors and notices the Lua side raised since the last call, joined by newlines.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneNotices<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jni::objects::JString<'local> {
    let text = with_screen(handle, |screen| screen.notices().join("\n")).unwrap_or_default();
    env.new_string(text).unwrap_or_default()
}

/// Whether the chart lists a cutscene of the mode. Only the chart is read: nothing is judged or written, so the game
/// opens the cutscene activity only where there is something to show.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneHasCandidates(
    mut env: JNIEnv,
    _class: JClass,
    chart: JString,
    outro: jboolean,
) -> jboolean {
    let Some(chart) = read(&mut env, &chart).filter(|s| !s.is_empty()) else {
        return 0;
    };
    let Ok(bytes) = std::fs::read(&chart) else {
        return 0;
    };
    let text = tja_core::decode(&bytes);
    let Ok(song) = tja_core::parse_with(&text, tja_core::ParseOptions::new(&chart)) else {
        return 0;
    };
    let listed = if outro != 0 {
        !song.cut_scene_outros.is_empty()
    } else {
        song.cut_scene_intro.is_some()
    };
    u8::from(listed)
}

/// Closes a cutscene: the script's `deactivate` frees its videos, and the handle goes.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCutSceneDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    with_screen(handle, |screen| screen.close());
    SLOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(h, _)| *h != handle);
    BANKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(h, _)| *h != handle);
}
