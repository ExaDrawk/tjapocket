//! JNI entry points for the Android shell (NativeBridge.kt). One session at
//! a time — the slice is single-player. Selection handles are generation-checked; the
//! Mutex is taken only from Kotlin's audio and render threads.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

mod difficulty;
mod input;
mod render;
mod results;
mod select;
mod sprites;

static LAST_SESSION_ERROR: Mutex<Option<String>> = Mutex::new(None);
/// Why the last session could not start, for the debug log (every failure, not only the shown audio errors).
static LAST_SESSION_REASON: Mutex<Option<String>> = Mutex::new(None);

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayerProfileDefaults(
    mut env: JNIEnv,
    _class: JClass,
) -> jobjectArray {
    string_array(
        &mut env,
        &tja_skin::DEFAULT_PLAYER_PROFILE.map(str::to_owned),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetPlayerProfile(
    mut env: JNIEnv,
    _class: JClass,
    title: JString,
    dan: JString,
    name: JString,
) {
    let mut values = Vec::new();
    for value in [&title, &dan, &name] {
        let Ok(value) = env.get_string(value) else {
            return;
        };
        let value = String::from(value);
        if value.chars().count() > 32 || value.chars().any(char::is_control) {
            return;
        }
        values.push(value);
    }
    tja_skin::set_player_profile(values.try_into().unwrap());
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeConfiguredFontPath(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
) -> jstring {
    (|| {
        let dir = std::path::PathBuf::from(String::from(env.get_string(&skin_dir).ok()?));
        let config = tja_skin::SkinConfig::load(&dir).ok()?;
        let font = tja_skin::SkinFonts::configured_main(&dir, &config)?;
        env.new_string(font.source_path()?.to_str()?)
            .ok()
            .map(JString::into_raw)
    })()
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeFontNames(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
) -> jobjectArray {
    let names = (|| {
        let dir = std::path::PathBuf::from(String::from(env.get_string(&skin_dir).ok()?));
        let config = tja_skin::SkinConfig::load(&dir).ok()?;
        let fonts = tja_skin::SkinFonts::load(&dir, &config);
        Some(
            [fonts.main, fonts.boxed]
                .iter()
                .map(|font| {
                    font.as_ref()
                        .and_then(|font| font.name())
                        .unwrap_or("unavailable")
                        .to_owned()
                })
                .collect::<Vec<_>>(),
        )
    })()
    .unwrap_or_default();
    string_array(&mut env, &names)
}

use jni::objects::{
    JByteArray, JClass, JDoubleArray, JFloatArray, JIntArray, JLongArray, JObject, JShortArray,
    JString,
};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong, jobjectArray, jstring};
use jni::JNIEnv;
use tja_input::InputKind;

use crate::android_pixels::convert_argb_slice;
use crate::input_delivery::InputDelivery;
use crate::session::{GameplayBackgroundSpriteWriter, GameplayRenderer, LaneRenderer, Session};

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static PENDING_INPUT_EVENTS: OnceLock<Mutex<VecDeque<InputDelivery>>> = OnceLock::new();
static INPUT_BATCH_SCRATCH: OnceLock<Mutex<Vec<InputDelivery>>> = OnceLock::new();

fn pending_input_events() -> &'static Mutex<VecDeque<InputDelivery>> {
    PENDING_INPUT_EVENTS.get_or_init(|| Mutex::new(VecDeque::with_capacity(64)))
}

fn input_batch_scratch() -> &'static Mutex<Vec<InputDelivery>> {
    INPUT_BATCH_SCRATCH.get_or_init(|| Mutex::new(Vec::with_capacity(64)))
}

// Both audio entry points must apply queued input before advancing judgement.
// The UI only takes the short queue lock; it never waits for Session/rasterization.
fn with_dispatched_input<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let mut pending = input_batch_scratch()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    pending.clear();
    pending.extend(
        pending_input_events()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..),
    );
    let result = with_session(|session| {
        for event in pending.iter().copied() {
            event.apply(session);
        }
        f(session)
    });
    pending.clear();
    result
}

fn clear_pending_input_events() {
    pending_input_events()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeStartDrumStream(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jboolean {
    with_session(|s| s.drum_samples())
        .flatten()
        .is_some_and(crate::drum_audio::android::start) as u8
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayDrum(
    _env: JNIEnv,
    _class: JClass,
    kind: jint,
    gain: jfloat,
    ns: jlong,
) -> jboolean {
    if !(0..=1).contains(&kind) || !gain.is_finite() {
        return 0;
    }
    crate::drum_audio::android::submit(kind as usize, gain.clamp(0.0, 1.0), ns.max(0) as u64) as u8
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePauseDrumStream(
    _env: JNIEnv,
    _class: JClass,
    paused: jboolean,
) {
    crate::drum_audio::android::pause(paused != 0);
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeStopDrumStream(
    _env: JNIEnv,
    _class: JClass,
) {
    crate::drum_audio::android::stop();
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDrumStreamDiag(
    env: JNIEnv,
    _class: JClass,
    out: JLongArray,
) {
    if env.get_array_length(&out).unwrap_or(0) >= 8 {
        let _ = env.set_long_array_region(&out, 0, &crate::drum_audio::android::diag());
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeExternalDrums(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    enabled: jboolean,
) {
    with_session(|s| s.set_external_drums(enabled != 0));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDrumFallback(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    kind: jint,
    gain: jfloat,
) {
    pending_input_events()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(InputDelivery::DrumFallback {
            don: kind == 0,
            gain: gain.clamp(0.0, 1.0),
        });
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeProcessDrums(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    immediate: jboolean,
    out: JFloatArray,
) -> jint {
    let mut values = [0.0; 256];
    if env.get_array_length(&out).unwrap_or(0) < 256 {
        return -1;
    }
    let count = if immediate != 0 {
        // UI never waits for the audio or snapshot owners. When free, apply
        // the ordered batch now so the drum can start without the next pump.
        let Ok(mut pending) = input_batch_scratch().try_lock() else {
            return -1;
        };
        let Ok(mut session) = SESSION.try_lock() else {
            return -1;
        };
        let Some(session) = session.as_mut() else {
            return -1;
        };
        pending.clear();
        pending.extend(
            pending_input_events()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .drain(..),
        );
        for event in pending.iter().copied() {
            event.apply(session);
        }
        pending.clear();
        session.drain_drum_requests(&mut values)
    } else {
        with_session(|s| s.drain_drum_requests(&mut values)).unwrap_or(0)
    };
    if env
        .set_float_array_region(&out, 0, &values[..count * 4])
        .is_err()
    {
        return -1;
    }
    count as jint
}

// Skin rasterization is kept outside the gameplay mutex. The session prepares
// an owned snapshot while these independent renderers draw the base and lane
// layers concurrently.
static GAMEPLAY_RENDERER: Mutex<Option<GameplayRenderer>> = Mutex::new(None);
static ENDING_GPU_SKIN: Mutex<Option<tja_skin::ending::EndingSkin>> = Mutex::new(None);
static GAMEPLAY_BACKGROUND_SPRITE_WRITER: Mutex<Option<GameplayBackgroundSpriteWriter>> =
    Mutex::new(None);
static LANE_RENDERER: Mutex<Option<LaneRenderer>> = Mutex::new(None);
// JNI arrays are fixed-size for the lifetime of each Android activity. Keep
// the native staging buffers alive between callbacks so the audio/render
// threads do not allocate on every pump.
static PCM_SCRATCH: Mutex<Vec<i16>> = Mutex::new(Vec::new());
static PIXEL_SCRATCH: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static NOTE_SPRITE_SCRATCH: Mutex<Vec<f32>> = Mutex::new(Vec::new());
static BACKGROUND_SPRITE_SCRATCH: Mutex<Vec<f32>> = Mutex::new(Vec::new());
static LOGICAL_FOREGROUND_SCRATCH: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn scale_composite_nearest(
    source: &[u32],
    source_width: usize,
    source_height: usize,
    destination: &mut [u32],
    destination_width: usize,
    destination_height: usize,
) {
    destination.fill(0);
    if source_width == 0
        || source_height == 0
        || destination_width == 0
        || destination_height == 0
        || source.len() < source_width.saturating_mul(source_height)
        || destination.len() < destination_width.saturating_mul(destination_height)
    {
        return;
    }

    let scale = (destination_width as f32 / source_width as f32)
        .min(destination_height as f32 / source_height as f32);
    if !scale.is_finite() || scale <= 0.0 {
        return;
    }
    for y in 0..destination_height {
        let source_y = ((y as f32 + 0.5) / scale) as usize;
        if source_y >= source_height {
            break;
        }
        for x in 0..destination_width {
            let source_x = ((x as f32 + 0.5) / scale) as usize;
            if source_x >= source_width {
                break;
            }
            destination[y * destination_width + x] = source[source_y * source_width + source_x];
        }
    }
}

#[cfg(target_os = "android")]
#[repr(C)]
struct AndroidBitmapInfo {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}

#[cfg(target_os = "android")]
#[link(name = "jnigraphics")]
unsafe extern "C" {
    fn AndroidBitmap_getInfo(
        env: *mut jni::sys::JNIEnv,
        bitmap: jni::sys::jobject,
        info: *mut AndroidBitmapInfo,
    ) -> jint;
    fn AndroidBitmap_lockPixels(
        env: *mut jni::sys::JNIEnv,
        bitmap: jni::sys::jobject,
        pixels: *mut *mut c_void,
    ) -> jint;
    fn AndroidBitmap_unlockPixels(env: *mut jni::sys::JNIEnv, bitmap: jni::sys::jobject) -> jint;
}

pub(crate) fn with_session<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_mut().map(f)
}

fn try_with_session<R>(f: impl FnOnce(&mut Session) -> R) -> Result<Option<R>, ()> {
    let mut guard = match SESSION.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return Err(()),
    };
    Ok(guard.as_mut().map(f))
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCreateSession(
    mut env: JNIEnv,
    _class: JClass,
    chart: JByteArray,
    layout_ini: JString,
    bgm: JByteArray,
    don: JByteArray,
    kat: JByteArray,
    skin_dir: JString,
    auto_play: jboolean,
    lead_in_ms: jdouble,
    course_index: jint,
    play_options: JString,
    output_sample_rate: jint,
) -> jlong {
    *LAST_SESSION_ERROR
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
    *LAST_SESSION_REASON
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
    let create_start = std::time::Instant::now();
    let chart_bytes = match env.convert_byte_array(&chart) {
        Ok(bytes) => bytes,
        Err(_) => {
            *LAST_SESSION_REASON
                .lock()
                .unwrap_or_else(|error| error.into_inner()) =
                Some("chart bytes not readable".into());
            return 0;
        }
    };
    let chart = tja_core::decode(&chart_bytes);
    let chart_done = create_start.elapsed();
    let layout: String = match env.get_string(&layout_ini) {
        Ok(s) => s.into(),
        Err(_) => {
            *LAST_SESSION_REASON
                .lock()
                .unwrap_or_else(|error| error.into_inner()) =
                Some("layout string not readable".into());
            return 0;
        }
    };
    let skin: Option<String> = match env.get_string(&skin_dir) {
        Ok(s) => {
            let p: String = s.into();
            if p.is_empty() {
                None
            } else {
                Some(p)
            }
        }
        Err(_) => None,
    };
    let read = |arr: &JByteArray| -> Vec<u8> { env.convert_byte_array(arr).unwrap_or_default() };
    let bgm_bytes = read(&bgm);
    let don_bytes = read(&don);
    let kat_bytes = read(&kat);
    let encoded: String = match env.get_string(&play_options) {
        Ok(s) => s.into(),
        Err(_) => {
            *LAST_SESSION_REASON
                .lock()
                .unwrap_or_else(|error| error.into_inner()) =
                Some("play options string not readable".into());
            return 0;
        }
    };
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    if !options.restore(&encoded) {
        *LAST_SESSION_REASON
            .lock()
            .unwrap_or_else(|error| error.into_inner()) =
            Some(format!("play options not restored: {encoded}"));
        return 0;
    }

    let bgm = if bgm_bytes.is_empty() {
        None
    } else {
        decode_audio_for_android(bgm_bytes, "bgm").map(|audio| {
            audio.resampled_to(if (8000..=192000).contains(&output_sample_rate) {
                output_sample_rate as u32
            } else {
                48000
            })
        })
    };
    let se_don = if don_bytes.is_empty() {
        None
    } else {
        decode_audio_for_android(don_bytes, "don")
    };
    let se_kat = if kat_bytes.is_empty() {
        None
    } else {
        decode_audio_for_android(kat_bytes, "kat")
    };
    let audio_done = create_start.elapsed();

    // A dan play enters the save only when it is not auto, its mods are the
    // stock ones (`ModIcons.tPlayIsStock`), training is off and the song runs
    // at 1x; the result screen's `IsSaved` and the dan records use it. The dan
    // grade has its own gate (`!assistedClear`), so a faster-than-1x play
    // records nothing but still earns its new/better dan.
    tja_skin::dan_result::set_dan_play_saved(tja_skin::dan_result::dan_play_enters_save(
        auto_play != 0,
        &options,
        &layout,
    ));
    tja_skin::dan_result::set_dan_play_graded(tja_skin::dan_result::dan_play_earns_grade(
        auto_play != 0,
        &options,
        &layout,
    ));

    // a built dan (DANBUILDER) has no chart bytes: its play takes the song handed over by the dan list (cs:121, 321-324)
    let published = if chart_bytes.is_empty() {
        tja_core::dan_builder::take_published()
    } else {
        None
    };
    let created = match published {
        Some(song) => Session::new_with_song(
            song,
            tja_core::dan_builder::SENTINEL_PATH,
            &layout,
            bgm,
            se_don,
            se_kat,
            lead_in_ms,
            skin.as_deref().map(std::path::Path::new),
            auto_play != 0,
            (course_index >= 0).then_some(course_index),
            Some(&options),
        ),
        None => Session::new_with_skin_course_options(
            &chart,
            &layout,
            bgm,
            se_don,
            se_kat,
            lead_in_ms,
            skin.as_deref().map(std::path::Path::new),
            auto_play != 0,
            (course_index >= 0).then_some(course_index),
            Some(&options),
        ),
    };
    match created {
        Ok(mut session) => {
            let session_done = create_start.elapsed();
            session.guard_input_dispatch();
            let skin_path = skin.as_deref().map(std::path::Path::new);
            let (notes_pack, judges_pack) = session.pack_selection();
            let mut renderer = GameplayRenderer::new_with_scene_packs(
                skin_path,
                session.skin_scene(),
                notes_pack,
                judges_pack,
            );
            if session.training_enabled() {
                renderer.configure_training(skin_path);
            }
            renderer.configure_play_options(&options);
            session.configure_renderer(&mut renderer);
            *GAMEPLAY_BACKGROUND_SPRITE_WRITER
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = renderer.background_sprite_writer();
            *GAMEPLAY_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = Some(renderer);
            let mut lane = LaneRenderer::new_with_scene_packs(
                skin_path,
                session.skin_scene(),
                notes_pack,
                judges_pack,
            );
            if session.training_enabled() {
                lane.configure_training(skin_path);
            }
            session.configure_lane_renderer(&mut lane);
            *LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = Some(lane);
            let (hits, misses, evictions, cached, budget) = tja_skin::file_cache_stats();
            crate::debug_log::log(
                "TjaGameLoad",
                &format!(
                    "native chartMs={} audioMs={} sessionMs={} totalMs={} cacheHits={hits} cacheMisses={misses} cacheEvictions={evictions} cacheMiB={:.1} budgetMiB={:.1}",
                    chart_done.as_millis(),
                    (audio_done - chart_done).as_millis(),
                    (session_done - audio_done).as_millis(),
                    create_start.elapsed().as_millis(),
                    cached as f64 / 1048576.0,
                    budget as f64 / 1048576.0,
                ),
            );
            // One line with the live decoded-memory totals the caches and renderers can see.
            let (cpu_textures, cpu_bytes) = tja_render::live_texture_stats();
            let (gpu_textures, gpu_bytes) = tja_render_gpu::gpu_texture_stats();
            crate::debug_log::log(
                "TjaMemory",
                &format!(
                    "cpuTextures={cpu_textures} cpuMiB={:.1} gpuTextures={gpu_textures} gpuMiB={:.1} skinCacheMiB={:.1}",
                    cpu_bytes as f64 / 1048576.0,
                    gpu_bytes as f64 / 1048576.0,
                    cached as f64 / 1048576.0,
                ),
            );
            clear_pending_input_events();
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            1
        }
        Err(error) => {
            // The reason is kept for the debug log (nativeSessionError); the screen only shows the audio errors.
            let shown = error.0.starts_with("音源");
            crate::debug_log::log("TjaSessionCreate", &format!("failed: {}", error.0));
            if shown {
                *LAST_SESSION_ERROR
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(error.0);
            } else {
                *LAST_SESSION_REASON
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(error.0);
            }
            0
        }
    }
}

/// Warms the shared skin cache with the gameplay skin while the song-loading
/// curtain is still up (C# builds the game stage under the door,
/// OpenTaiko.cs:502-518, CStageTransition.cs:185-288). The decoded textures
/// stay in the process cache, so the session create reuses them instead of
/// decoding the same files again. Best effort: a second request while one is
/// running is ignored.
static PREFETCH_RUNNING: AtomicBool = AtomicBool::new(false);

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePrefetchGameSkin(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    chart_path: JString,
    audio_path: JString,
    notes_pack: jint,
    judges_pack: jint,
) -> jboolean {
    let skin = match env.get_string(&skin_dir) {
        Ok(value) => String::from(value),
        Err(_) => return 0,
    };
    let chart = match env.get_string(&chart_path) {
        Ok(value) => String::from(value),
        Err(_) => return 0,
    };
    let audio = env
        .get_string(&audio_path)
        .map(String::from)
        .unwrap_or_default();
    if skin.is_empty() || PREFETCH_RUNNING.swap(true, Ordering::AcqRel) {
        return 0;
    }
    struct RunningGuard;
    impl Drop for RunningGuard {
        fn drop(&mut self) {
            PREFETCH_RUNNING.store(false, Ordering::Release);
        }
    }
    let spawned = std::thread::Builder::new()
        .name("skin-prefetch".into())
        .spawn(move || {
            let _running = RunningGuard;
            let dir = std::path::Path::new(&skin);
            let chart_path = std::path::Path::new(&chart);
            let requested = std::fs::read(chart_path)
                .ok()
                .and_then(|bytes| {
                    tja_core::parse_with(
                        &tja_core::decode(&bytes),
                        tja_core::ParseOptions::new(&chart),
                    )
                    .ok()
                    .map(|song| song.scene_presets)
                })
                .unwrap_or_default();
            let requested: Vec<&str> = requested.iter().map(String::as_str).collect();
            let scene = tja_skin::scene::SkinScene::load_for_chart(dir, &requested, chart_path, 0)
                .unwrap_or_default();
            let pack = |number: jint| (number > 0).then_some(number as u32);
            let loaded = tja_skin::GameSkin::load_with_scene_packs(
                dir,
                &scene,
                pack(notes_pack),
                pack(judges_pack),
            );
            // Decode the song audio here too, under the door; the session create takes it.
            if !audio.is_empty() {
                if let Ok(bytes) = std::fs::read(&audio) {
                    let key = prefetched_audio_key(&bytes);
                    if let Ok(decoded) = tja_audio::decode_owned_audio(bytes) {
                        *PREFETCHED_AUDIO
                            .lock()
                            .unwrap_or_else(|error| error.into_inner()) = Some((key, decoded));
                    }
                }
            }
            let (hits, misses, _, cached, _) = tja_skin::file_cache_stats();
            crate::debug_log::log(
                "TjaGameLoad",
                &format!(
                    "prefetch ok={} cacheHits={hits} cacheMisses={misses} cacheMiB={:.1}",
                    loaded.is_ok(),
                    cached as f64 / 1048576.0,
                ),
            );
        });
    if spawned.is_err() {
        PREFETCH_RUNNING.store(false, Ordering::Release);
        return 0;
    }
    1
}

/// Enables logcat output from crate::debug_log (the app passes BuildConfig.DEBUG).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetDebugLog(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    crate::debug_log::set_enabled(enabled != 0);
}

/// Gives the skin texture cache the decoded-pixel budget the Android side computed from
/// the device's free memory (shared with the Kotlin bitmap cache by SkinCachePolicy).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetSkinCacheBudget(
    _env: JNIEnv,
    _class: JClass,
    bytes: jlong,
) {
    if bytes > 0 {
        tja_skin::set_file_cache_budget(bytes as usize);
    }
}

/// Gives the GPU texture cache its share of the same device budget
/// (SkinCachePolicy): decoded skin pixels held on the GPU are bounded too, and a
/// texture not drawn recently is evicted instead of kept for the whole process.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetGpuTextureBudget(
    _env: JNIEnv,
    _class: JClass,
    bytes: jlong,
) {
    if bytes > 0 {
        tja_render_gpu::set_gpu_texture_budget(bytes as usize);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSessionReason<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    let reason = LAST_SESSION_REASON
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
        .unwrap_or_default();
    env.new_string(reason).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSessionError<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    let error = LAST_SESSION_ERROR
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
        .unwrap_or_default();
    env.new_string(error).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayDisplaySettings(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JFloatArray,
) -> jboolean {
    let Some(length) = env
        .get_array_length(&out)
        .ok()
        .filter(|length| matches!(*length, 5 | 6))
    else {
        return 0;
    };
    let Some(settings) = with_session(|session| session.gameplay_display_settings()) else {
        return 0;
    };
    env.set_float_array_region(&out, 0, &settings[..length as usize])
        .is_ok() as u8
}

/// One decoded source kept between the door prefetch and the session create. The create
/// takes it (no sample copy), so the decode is not repeated on the critical path; a
/// different file (key mismatch) simply decodes as before.
static PREFETCHED_AUDIO: Mutex<Option<(AudioKey, tja_audio::DecodedAudio)>> = Mutex::new(None);

type AudioKey = (usize, u64);

fn prefetched_audio_key(bytes: &[u8]) -> AudioKey {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (bytes.len(), hash)
}

fn decode_audio_for_android(bytes: Vec<u8>, label: &str) -> Option<tja_audio::DecodedAudio> {
    let key = prefetched_audio_key(&bytes);
    let cached = {
        let mut slot = PREFETCHED_AUDIO
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        match slot.as_ref() {
            Some((cached, _)) if *cached == key => slot.take().map(|(_, audio)| audio),
            _ => None,
        }
    };
    if cached.is_some() {
        return cached;
    }
    match tja_audio::decode_owned_audio(bytes) {
        Ok(audio) => Some(audio),
        Err(error) => {
            eprintln!("TjaAudio {label} decode failed: {error}");
            None
        }
    }
}

fn string_array(env: &mut JNIEnv, paths: &[String]) -> jobjectArray {
    let Ok(string_class) = env.find_class("java/lang/String") else {
        return ptr::null_mut();
    };
    let Ok(array) = env.new_object_array(paths.len() as jint, string_class, JObject::null()) else {
        return ptr::null_mut();
    };
    for (index, path) in paths.iter().enumerate() {
        let Ok(value) = env.new_string(path) else {
            return ptr::null_mut();
        };
        if env
            .set_object_array_element(&array, index as jint, value)
            .is_err()
        {
            return ptr::null_mut();
        }
    }
    array.into_raw()
}

/// Render directly into a software ARGB_8888 Bitmap. This removes the JNI
/// IntArray allocation/copy path from the gameplay frame pump while retaining
/// the array entry point for the select/difficulty screens.
#[cfg(target_os = "android")]
fn render_android_bitmap(
    raw_env: *mut jni::sys::JNIEnv,
    raw_bitmap: jni::sys::jobject,
    width: jint,
    height: jint,
    render: impl FnOnce(&mut [u32], usize, usize),
) -> jboolean {
    render_android_bitmap_with_timings(raw_env, raw_bitmap, width, height, None, render)
}

#[cfg(target_os = "android")]
fn render_android_bitmap_with_timings(
    raw_env: *mut jni::sys::JNIEnv,
    raw_bitmap: jni::sys::jobject,
    width: jint,
    height: jint,
    mut timings_ns: Option<&mut [u64; 5]>,
    render: impl FnOnce(&mut [u32], usize, usize),
) -> jboolean {
    if width <= 0 || height <= 0 {
        return 0;
    }
    let mut info = AndroidBitmapInfo {
        width: 0,
        height: 0,
        stride: 0,
        format: 0,
        flags: 0,
    };
    let info_start = Instant::now();
    let info_result = unsafe { AndroidBitmap_getInfo(raw_env, raw_bitmap, &mut info) };
    if let Some(times) = timings_ns.as_mut() {
        times[0] = info_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }
    // ANDROID_BITMAP_FORMAT_RGBA_8888 == 1. Bitmap.Config.ARGB_8888 is
    // exposed through this native format on Android's little-endian ARM.
    if info_result != 0
        || info.format != 1
        || info.width != width as u32
        || info.height != height as u32
        || info.stride < width as u32 * 4
    {
        return 0;
    }

    let mut address = ptr::null_mut();
    let lock_start = Instant::now();
    if unsafe { AndroidBitmap_lockPixels(raw_env, raw_bitmap, &mut address) } != 0
        || address.is_null()
    {
        return 0;
    }
    if let Some(times) = timings_ns.as_mut() {
        times[1] = lock_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }

    let row_words = info.stride as usize / std::mem::size_of::<u32>();
    let width = width as usize;
    let height = height as usize;
    let mut render_time_ns = 0u64;
    let mut convert_time_ns = 0u64;
    let render_result = catch_unwind(AssertUnwindSafe(|| {
        if row_words == width {
            // SAFETY: AndroidBitmap_lockPixels guarantees a writable region of
            // at least stride*height bytes until the matching unlock.
            let pixels =
                unsafe { std::slice::from_raw_parts_mut(address.cast::<u32>(), width * height) };
            let render_start = Instant::now();
            render(pixels, width, height);
            render_time_ns = render_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            let convert_start = Instant::now();
            convert_argb_slice(pixels, info.flags & 3 == 0);
            convert_time_ns = convert_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        } else {
            let mut scratch = PIXEL_SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
            if scratch.len() < width * height {
                scratch.resize(width * height, 0);
            }
            let render_start = Instant::now();
            render(&mut scratch[..width * height], width, height);
            render_time_ns = render_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            let convert_start = Instant::now();
            convert_argb_slice(&mut scratch[..width * height], info.flags & 3 == 0);
            // Android Bitmap rows can be padded. Copy only the visible pixels
            // and leave the padding bytes untouched.
            for row in 0..height {
                let dst = unsafe { address.cast::<u32>().add(row * row_words) };
                let src = &scratch[row * width..(row + 1) * width];
                unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), dst, width) };
            }
            convert_time_ns = convert_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        }
    }));
    if let Some(times) = timings_ns.as_mut() {
        times[2] = render_time_ns;
        times[3] = convert_time_ns;
    }
    if let Err(payload) = render_result {
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string Rust panic");
        // A rendering bug must not unwind through JNI and abort the whole
        // Android process. Keep the prior published bitmap and surface the
        // exact failing frame in logcat; the audio/judgement clock continues.
        eprintln!("TjaRenderPanic: {message}");
        unsafe { AndroidBitmap_unlockPixels(raw_env, raw_bitmap) };
        return 0;
    }
    let unlock_start = Instant::now();
    let unlock_result = unsafe { AndroidBitmap_unlockPixels(raw_env, raw_bitmap) };
    if let Some(times) = timings_ns.as_mut() {
        times[4] = unlock_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }
    if unlock_result == 0 {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderBitmap(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                let snapshot = with_session(|session| session.render_snapshot(width, height));
                let Some(snapshot) = snapshot else {
                    pixels.fill(0);
                    return;
                };
                if let Some(renderer) = GAMEPLAY_RENDERER
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    renderer.render(pixels, width, height, &snapshot);
                } else {
                    pixels.fill(0);
                }
            },
        )
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, bitmap, width, height);
        0
    }
}

/// Records the complete gameplay composition (the same `render_frame` the CPU
/// raster uses) into a GPU command list. Returns false when the session or the
/// shared renderer is not ready.
pub(crate) fn render_gameplay_gpu(
    recorder: &mut tja_render::gpu::GpuFrameRecorder,
    width: usize,
    height: usize,
) -> bool {
    let Some(snapshot) = with_session(|session| session.render_snapshot(width, height)) else {
        return false;
    };
    let mut renderer = GAMEPLAY_RENDERER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(renderer) = renderer.as_mut() else {
        return false;
    };
    renderer.render_gpu(recorder, &snapshot);
    true
}

use crate::difficulty_session::DifficultySession;
use crate::select_session::{
    format_scan_issue_summary, MenuSessionSlot, SelectEntry, SelectSession, SelectSessionSlot,
};

static SELECT: Mutex<SelectSessionSlot> = Mutex::new(SelectSessionSlot::new());
static SELECT_SCAN_ISSUES: Mutex<Option<String>> = Mutex::new(None);

fn with_select<R>(f: impl FnOnce(&mut SelectSession) -> R) -> Option<R> {
    let session = SELECT.lock().unwrap_or_else(|e| e.into_inner()).current()?;
    let result = f(&mut session.lock().unwrap_or_else(|e| e.into_inner()));
    Some(result)
}

fn with_select_handle<R>(handle: jlong, f: impl FnOnce(&mut SelectSession) -> R) -> Option<R> {
    let session = SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(handle)?;
    let result = f(&mut session.lock().unwrap_or_else(|e| e.into_inner()));
    Some(result)
}

fn notify_select_view_changed(handle: jlong) {
    let Some((selection, kind, mode)) = with_select_handle(handle, |session| {
        let mode = match session.filter() {
            crate::select_session::SelectFilter::Tower => 2,
            _ => 0,
        };
        (session.preview_selection(), session.cursor_kind(), mode)
    }) else {
        return;
    };
    if let Some(menu) = crate::menu_audio::get(handle) {
        let mut menu = menu.lock().unwrap_or_else(|error| error.into_inner());
        menu.set_select_mode(mode);
        menu.observe(selection, false);
        menu.set_bgm_enabled(
            mode != 0
                || !matches!(
                    kind,
                    tja_skin::SongBarKind::Song | tja_skin::SongBarKind::BackBox
                ),
        );
        // The song select's view changes (cursor, filter, mode) play OpenTaiko's Skip.ogg (navigation.lua
        // doMove and the shortcut steps). The tower select keeps its own sound until it is verified.
        menu.event(if mode == 0 { 12 } else { 3 });
    }
}

/// The best score of the course before the play recorded last (`nativeRecordGameResult`); `Some(None)` when the course
/// had no record. Taken by the regular result snapshot (`nativeLuaResultSnapshot`).
static PREVIOUS_REGULAR_BEST: Mutex<Option<Option<i64>>> = Mutex::new(None);

// ---- difficulty selection session ----

static DIFFICULTY: Mutex<MenuSessionSlot<DifficultySession>> = Mutex::new(MenuSessionSlot::new());
/// Last save path attached to the select session; reused when the difficulty
/// session is created so its crown/score-rank page shows the same records.
static LAST_SAVE_PATH: Mutex<Option<String>> = Mutex::new(None);
static SONG_LOADING_SKIN: Mutex<
    Option<(std::path::PathBuf, tja_skin::song_loading::SongLoadingSkin)>,
> = Mutex::new(None);
static FIFO_START_SKIN: Mutex<Option<(std::path::PathBuf, tja_skin::song_loading::FifoStart)>> =
    Mutex::new(None);
static SCORE_SAVE: Mutex<
    Option<(
        std::path::PathBuf,
        std::sync::Arc<std::sync::Mutex<tja_library::score_store::ScoreStore>>,
    )>,
> = Mutex::new(None);

/// Load (or reuse) the persistent score store for `save_path`.
fn score_save_for(
    save_path: &std::path::Path,
) -> std::sync::Arc<std::sync::Mutex<tja_library::score_store::ScoreStore>> {
    let mut cached = SCORE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((path, store)) = cached.as_ref() {
        if path == save_path {
            return store.clone();
        }
    }
    let store = std::sync::Arc::new(std::sync::Mutex::new(
        tja_library::score_store::ScoreStore::load(save_path),
    ));
    *cached = Some((save_path.to_path_buf(), store.clone()));
    store
}

/// Cache keyed by skin directory so repeated decides do not re-decode the
/// song-loading textures.
fn cached_song_loading_skin(
    dir: &std::path::Path,
) -> Option<
    std::sync::MutexGuard<
        'static,
        Option<(std::path::PathBuf, tja_skin::song_loading::SongLoadingSkin)>,
    >,
> {
    let mut cached = SONG_LOADING_SKIN.lock().unwrap_or_else(|e| e.into_inner());
    let needs_load = !matches!(cached.as_ref(), Some((path, _)) if path == dir);
    if needs_load {
        match tja_skin::song_loading::SongLoadingSkin::load(dir) {
            Ok(skin) => *cached = Some((dir.to_path_buf(), skin)),
            Err(error) => {
                eprintln!("tja-skin song loading: {error}");
                *cached = None;
            }
        }
    }
    if cached.is_some() {
        Some(cached)
    } else {
        None
    }
}

fn with_difficulty<R>(handle: jlong, f: impl FnOnce(&mut DifficultySession) -> R) -> Option<R> {
    let session = DIFFICULTY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(handle)?;
    let mut guard = session.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&mut guard))
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetSkinLocale(
    mut env: JNIEnv,
    _class: JClass,
    locale: JString,
) {
    if let Ok(locale) = env.get_string(&locale) {
        tja_skin::texture::set_asset_locale(&String::from(locale));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLocalizedAssetPath(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    (|| {
        let path = std::path::PathBuf::from(String::from(env.get_string(&path).ok()?));
        env.new_string(tja_skin::texture::localized_path(&path).to_string_lossy())
            .ok()
            .map(JString::into_raw)
    })()
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRunnerPath(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jstring {
    let session = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    let Some(scene) = session.as_ref().map(Session::skin_scene) else {
        return ptr::null_mut();
    };
    let Some(set) = scene.runner.as_deref() else {
        return ptr::null_mut();
    };
    // Return a skin-relative path; Kotlin resolves against the selected root.
    env.new_string(format!("Graphics/5_Game/16_Runner/{set}/Runner.png"))
        .ok()
        .map(JString::into_raw)
        .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetPlayOptions(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    encoded: JString,
) {
    let Ok(encoded) = env.get_string(&encoded) else {
        return;
    };
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    if !options.restore(&String::from(encoded)) {
        return;
    }
    with_select_handle(handle, |session| session.configure_play_options(&options));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuAudioOwner(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    crate::menu_audio::owner()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectCancelSearch(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.cancel_search()).unwrap_or(false) as jboolean
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectTextSearchFolder(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.text_search_folder()).unwrap_or(false) as jboolean
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectTextSearch(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    query: JString,
    field: jint,
) {
    if let Ok(query) = env.get_string(&query) {
        with_select_handle(handle, |session| {
            session.set_text_search(&String::from(query), field.max(0) as usize)
        });
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInvalidateSongLoading(
    _env: JNIEnv,
    _class: JClass,
) {
    *SONG_LOADING_SKIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTrainingCommand(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    command: jint,
    value: jdouble,
) {
    clear_pending_input_events();
    with_session(|s| s.training_command(command, value));
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSongBaseBpm(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jdouble {
    with_session(|s| s.base_bpm()).unwrap_or(0.0)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTrainingState(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jni::sys::jstring {
    let text = with_session(|s| s.training_state()).unwrap_or_else(|| "{}".into());
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTrainingSkinConfig(
    mut env: JNIEnv,
    _class: JClass,
    directory: JString,
) -> jni::sys::jstring {
    let text = (|| {
        let dir = String::from(env.get_string(&directory).ok()?);
        let config = tja_skin::config::SkinConfig::load(std::path::Path::new(&dir)).ok()?;
        let keys = [
            "Resolution",
            "Game_Training_DownBG",
            "Game_Training_BigTaiko",
            "Game_Training_Speed_Measure",
            "Game_Training_ScrollTime",
            "Game_Training_ProgressBar_XY",
            "Game_Training_GoGoPoint_Y",
            "Game_Training_JumpPoint_Y",
            "Game_Training_MaxMeasureCount_XY",
            "Game_Training_CurrentMeasureCount_XY",
            "Game_Training_SpeedDisplay_XY",
            "Game_Training_SmallNumber_Width",
            "Game_Training_BigNumber_Width",
            "Game_MusicName_X",
            "Game_MusicName_Y",
            "Game_MusicName_MaxWidth",
            "Game_MusicName_FontSize",
            "Game_Lane_Y",
        ];
        let values: serde_json::Map<String, serde_json::Value> = keys
            .into_iter()
            .filter_map(|k| config.get(k).map(|v| (k.to_owned(), serde_json::json!(v))))
            .collect();
        Some(serde_json::Value::Object(values).to_string())
    })()
    .unwrap_or_else(|| "{}".into());
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
