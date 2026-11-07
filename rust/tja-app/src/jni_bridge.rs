//! JNI entry points for the Android shell (NativeBridge.kt). One session at
//! a time — the slice is single-player. Selection handles are generation-checked; the
//! Mutex is taken only from Kotlin's audio and render threads.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayerProfileDefaults(
    mut env: JNIEnv, _class: JClass,
) -> jobjectArray {
    string_array(&mut env, &tja_skin::DEFAULT_PLAYER_PROFILE.map(str::to_owned))
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetPlayerProfile(
    mut env: JNIEnv, _class: JClass, title: JString, dan: JString, name: JString,
) {
    let mut values = Vec::new();
    for value in [&title, &dan, &name] {
        let Ok(value) = env.get_string(value) else { return; };
        let value = String::from(value);
        if value.chars().count() > 32 || value.chars().any(char::is_control) { return; }
        values.push(value);
    }
    tja_skin::set_player_profile(values.try_into().unwrap());
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeConfiguredFontPath(
    mut env: JNIEnv, _class: JClass, skin_dir: JString,
) -> jstring {
    (|| {
        let dir = std::path::PathBuf::from(String::from(env.get_string(&skin_dir).ok()?));
        let config = tja_skin::SkinConfig::load(&dir).ok()?;
        let font = tja_skin::SkinFonts::configured_main(&dir, &config)?;
        env.new_string(font.source_path()?.to_str()?).ok().map(JString::into_raw)
    })().unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeFontNames(
    mut env: JNIEnv, _class: JClass, skin_dir: JString,
) -> jobjectArray {
    let names = (|| {
        let dir = std::path::PathBuf::from(String::from(env.get_string(&skin_dir).ok()?));
        let config = tja_skin::SkinConfig::load(&dir).ok()?;
        let fonts = tja_skin::SkinFonts::load(&dir, &config);
        Some([fonts.main, fonts.boxed].iter().map(|font|
            font.as_ref().and_then(|font|font.name()).unwrap_or("unavailable").to_owned()).collect::<Vec<_>>())
    })().unwrap_or_default();
    string_array(&mut env, &names)
}

use jni::objects::{
    JByteArray, JClass, JFloatArray, JIntArray, JLongArray, JObject, JShortArray, JString,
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
    let mut pending = input_batch_scratch().lock().unwrap_or_else(|e| e.into_inner());
    pending.clear();
    pending.extend(pending_input_events().lock().unwrap_or_else(|e| e.into_inner()).drain(..));
    let result = with_session(|session| {
        for event in pending.iter().copied() { event.apply(session); }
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
    _env: JNIEnv, _class: JClass, _handle: jlong,
) -> jboolean {
    with_session(|s|s.drum_samples()).flatten().is_some_and(crate::drum_audio::android::start) as u8
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayDrum(
    _env: JNIEnv, _class: JClass, kind: jint, gain: jfloat, ns: jlong,
) -> jboolean {
    if !(0..=1).contains(&kind) || !gain.is_finite() {return 0;}
    crate::drum_audio::android::submit(kind as usize,gain.clamp(0.0,1.0),ns.max(0) as u64) as u8
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePauseDrumStream(
    _env: JNIEnv, _class: JClass, paused: jboolean,
) {crate::drum_audio::android::pause(paused!=0);}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeStopDrumStream(
    _env: JNIEnv, _class: JClass,
) {crate::drum_audio::android::stop();}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDrumStreamDiag(
    env: JNIEnv, _class: JClass, out: JLongArray,
) {if env.get_array_length(&out).unwrap_or(0)>=8 {let _=env.set_long_array_region(&out,0,&crate::drum_audio::android::diag());}}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeExternalDrums(
    _env: JNIEnv, _class: JClass, _handle: jlong, enabled: jboolean,
) { with_session(|s|s.set_external_drums(enabled!=0)); }

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDrumFallback(
    _env: JNIEnv, _class: JClass, _handle: jlong, kind: jint, gain: jfloat,
) {
    pending_input_events().lock().unwrap_or_else(|e|e.into_inner())
        .push_back(InputDelivery::DrumFallback {don:kind==0,gain:gain.clamp(0.0,1.0)});
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeProcessDrums(
    env: JNIEnv, _class: JClass, _handle: jlong, immediate: jboolean, out: JFloatArray,
) -> jint {
    let mut values = [0.0;256];
    if env.get_array_length(&out).unwrap_or(0)<256 { return -1; }
    let count = if immediate!=0 {
        // UI never waits for the audio or snapshot owners. When free, apply
        // the ordered batch now so the drum can start without the next pump.
        let Ok(mut pending)=input_batch_scratch().try_lock() else {return -1};
        let Ok(mut session)=SESSION.try_lock() else {return -1};
        let Some(session)=session.as_mut() else {return -1};
        pending.clear();
        pending.extend(pending_input_events().lock().unwrap_or_else(|e|e.into_inner()).drain(..));
        for event in pending.iter().copied() {event.apply(session);}
        pending.clear();
        session.drain_drum_requests(&mut values)
    } else {
        with_session(|s|s.drain_drum_requests(&mut values)).unwrap_or(0)
    };
    if env.set_float_array_region(&out,0,&values[..count*4]).is_err() {return -1;}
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

fn with_session<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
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
    let chart_bytes = match env.convert_byte_array(&chart) {
        Ok(bytes) => bytes,
        Err(_) => return 0,
    };
    let chart = tja_core::decode(&chart_bytes);
    let layout: String = match env.get_string(&layout_ini) {
        Ok(s) => s.into(),
        Err(_) => return 0,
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
        Err(_) => return 0,
    };
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    if !options.restore(&encoded) {
        return 0;
    }

    let bgm = if bgm_bytes.is_empty() {
        None
    } else {
        decode_audio_for_android(&bgm_bytes, "bgm").map(|audio| {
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
        decode_audio_for_android(&don_bytes, "don")
    };
    let se_kat = if kat_bytes.is_empty() {
        None
    } else {
        decode_audio_for_android(&kat_bytes, "kat")
    };

    match Session::new_with_skin_course_options(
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
    ) {
        Ok(mut session) => {
            session.guard_input_dispatch();
            let skin_path = skin.as_deref().map(std::path::Path::new);
            let mut renderer = GameplayRenderer::new_with_scene(skin_path, session.skin_scene());
            if session.training_enabled() { renderer.configure_training(skin_path); }
            renderer.configure_play_options(&options);
            session.configure_renderer(&mut renderer);
            *GAMEPLAY_BACKGROUND_SPRITE_WRITER
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = renderer.background_sprite_writer();
            *GAMEPLAY_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = Some(renderer);
            let mut lane=LaneRenderer::new_with_scene(skin_path,session.skin_scene());
            if session.training_enabled() { lane.configure_training(skin_path); }
            *LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner())=Some(lane);
            clear_pending_input_events();
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            1
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeGameplayDisplaySettings(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JFloatArray,
) -> jboolean {
    let Some(length)=env.get_array_length(&out).ok().filter(|length|matches!(*length,5|6)) else {
        return 0;
    };
    let Some(settings) = with_session(|session| session.gameplay_display_settings()) else {
        return 0;
    };
    env.set_float_array_region(&out, 0, &settings[..length as usize]).is_ok() as u8
}

fn decode_audio_for_android(bytes: &[u8], label: &str) -> Option<tja_audio::DecodedAudio> {
    match tja_audio::decode_audio(bytes) {
        Ok(audio) => Some(audio),
        Err(error) => {
            eprintln!("TjaAudio {label} decode failed: {error}");
            None
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeFill(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JShortArray,
) -> jint {
    let len = match _env.get_array_length(&out) {
        Ok(l) => l as usize,
        Err(_) => return 0,
    };
    let mut scratch = PCM_SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    if scratch.len() < len {
        scratch.resize(len, 0);
    }
    let written = with_dispatched_input(|session| session.fill(&mut scratch[..len]))
    .unwrap_or(0);
    if _env
        .set_short_array_region(&out, 0, &scratch[..len])
        .is_err()
    {
        return 0;
    }
    written as jint
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeReportPlayed(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    played_frames: jlong,
) {
    with_dispatched_input(|session| session.report_played(played_frames.max(0) as u64));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTap(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    don: jboolean,
) -> jint {
    let judge = with_session(|session| session.tap(don != 0)).flatten();
    match judge {
        Some(tja_core::Judge::Perfect) => 2,
        Some(tja_core::Judge::Good) => 1,
        Some(tja_core::Judge::Bad) => 0,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTapAt(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    don: jboolean,
    event_time_ms: jlong,
) -> jint {
    if event_time_ms < 0 {
        return -1;
    }
    let kind = if don != 0 {
        InputKind::DonLeft
    } else {
        InputKind::KaLeft
    };
    let judge =
        with_session(|session| session.input_event_at_millis(kind, event_time_ms as u64)).flatten();
    match judge {
        Some(tja_core::Judge::Perfect) => 2,
        Some(tja_core::Judge::Good) => 1,
        Some(tja_core::Judge::Bad) => 0,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTapAtKind(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    kind_code: jint,
    event_time_ms: jlong,
) -> jint {
    if event_time_ms < 0 {
        return -1;
    }
    let kind = match kind_code {
        0 => InputKind::DonLeft,
        1 => InputKind::DonRight,
        2 => InputKind::KaLeft,
        3 => InputKind::KaRight,
        _ => return -1,
    };
    let judge =
        with_session(|session| session.input_event_at_millis(kind, event_time_ms as u64)).flatten();
    match judge {
        Some(tja_core::Judge::Perfect) => 2,
        Some(tja_core::Judge::Good) => 1,
        Some(tja_core::Judge::Bad) => 0,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTapAtKindWithAudioHead(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    kind_code: jint,
    event_time_nanos: jlong,
    sampled_at_nanos: jlong,
    played_frames: jlong,
) -> jint {
    if event_time_nanos < 0 || sampled_at_nanos < 0 || played_frames < 0 {
        return -1;
    }
    let kind = match kind_code {
        0 => InputKind::DonLeft,
        1 => InputKind::DonRight,
        2 => InputKind::KaLeft,
        3 => InputKind::KaRight,
        _ => return -1,
    };
    pending_input_events()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(InputDelivery::Tap {
            kind,
            event_ns: event_time_nanos as u64,
            sampled_ns: sampled_at_nanos as u64,
            played_frames: played_frames as u64,
        });
    1
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInputDispatched(
    _env: JNIEnv, _class: JClass, _handle: jlong,
    through_nanos: jlong, sampled_nanos: jlong, played_frames: jlong,
) {
    if through_nanos < 0 || sampled_nanos < through_nanos || played_frames < 0 { return; }
    pending_input_events().lock().unwrap_or_else(|e| e.into_inner())
        .push_back(InputDelivery::Dispatched {
            through_ns: through_nanos as u64, sampled_ns: sampled_nanos as u64,
            played_frames: played_frames as u64,
        });
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeResetInputTimeline(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) {
    clear_pending_input_events();
    with_session(|session| session.reset_input_timeline());
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeNowMs(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jdouble {
    with_session(|session| session.now_ms()).unwrap_or(0.0)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSampleRate(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jint {
    with_session(|session| session.sample_rate() as jint).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeNoteSpriteFloatCount(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    crate::session::NOTE_SPRITE_STRIDE as jint
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeBackgroundSpritePaths<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> jobjectArray {
    let paths = with_session(|session| session.background_sprite_asset_paths()).unwrap_or_default();
    string_array(&mut env, &paths)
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

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeEndingSpritePaths(
    mut env: JNIEnv, _class: JClass, skin_dir: JString, course: jint,
) -> jobjectArray {
    let paths = (|| {
        let root = std::path::PathBuf::from(String::from(env.get_string(&skin_dir).ok()?));
        if !tja_skin::ending::EndingSkin::available(&root) { return None; }
        let mut ending = tja_skin::ending::EndingSkin::new(&root);
        let paths = ending.gpu_assets(course).map_err(|e|eprintln!("TjaEndingGPU prepare: {e}")).ok()?
            .iter().map(|p|p.to_string_lossy().into_owned()).collect::<Vec<_>>();
        *ENDING_GPU_SKIN.lock().unwrap_or_else(|e|e.into_inner()) = Some(ending);
        Some(paths)
    })().unwrap_or_default();
    string_array(&mut env, &paths)
}

/// Update the audio-anchored GPU sprite command stream without rasterizing a
/// software bitmap. Called from Choreographer so notes, rolls and HUD sprites
/// use the current AudioTrack snapshot on every presentation frame.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeWriteHardwareSprites(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    mut note_sprites: JFloatArray,
    logical_width: jint,
    logical_height: jint,
    include_background_sprites: jboolean,
    background_only: jboolean,
    include_ending_sprites: jboolean,
) -> jint {
    #[cfg(target_os = "android")]
    {
        if logical_width <= 0 || logical_height <= 0 {
            return -1;
        }
        let sprite_capacity = match env.get_array_length(&note_sprites) {
            Ok(length) => length as usize,
            Err(_) => return -1,
        };
        // Lua backgrounds have their own producer/buffer. A slow user script
        // must not hold the note command buffer or delay its next publication.
        let storage = if background_only != 0 && include_background_sprites != 0 {
            &BACKGROUND_SPRITE_SCRATCH
        } else { &NOTE_SPRITE_SCRATCH };
        let mut scratch = storage
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if scratch.len() < sprite_capacity {
            scratch.resize(sprite_capacity, 0.0);
        }
        let include_background = include_background_sprites != 0;
        let mut result_boundary = false;
        let mut ending_snapshot = None;
        let collected: Option<usize> = if include_background {
            let snapshot = if background_only != 0 {
                // This caller is the dedicated background worker, never the UI
                // or audio pump. Wait for the short snapshot handoff instead
                // of discarding an entire vsync whenever audio owns Session.
                // Lua and raster work still run after releasing this lock.
                let Some(snapshot)=with_session(|session|session.render_snapshot(logical_width as usize,logical_height as usize)) else {return -1;};
                snapshot
            } else {match try_with_session(|session| {
                session.render_snapshot(logical_width as usize, logical_height as usize)
            }) {
                Ok(Some(snapshot)) => snapshot,
                Ok(None) => return -1,
                Err(()) => {
                    // If the realtime audio pump owns Session, keep drawing the last
                    // sprite command set rather than blocking the display callback.
                    return -2;
                }
            }};

            if snapshot.end_seen { return -2; }
            if include_ending_sprites != 0 && background_only == 0 {ending_snapshot=Some(snapshot.clone());}
            // Lua backdrop updates can be much more expensive than collecting
            // notes and HUD sprites. Run them on the independent renderer skin,
            // never while holding Session's lock that the audio pump needs.
            let background_count = {
                let writer = GAMEPLAY_BACKGROUND_SPRITE_WRITER
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(writer) = writer.as_ref() {
                    writer.write(&snapshot, &mut scratch[..])
                } else {
                    drop(writer);
                    GAMEPLAY_RENDERER
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .as_mut()
                        .and_then(|renderer| {
                            renderer.write_background_hardware_sprites(&snapshot, &mut scratch[..])
                        })
                }
            };
            let Some(background_count) = background_count else {
                return -1;
            };
            if background_only != 0 {
                Some(background_count)
            } else {
                let foreground_start = background_count
                    .saturating_mul(crate::session::NOTE_SPRITE_STRIDE);
                let Some(foreground_out) = scratch.get_mut(foreground_start..) else {
                    return -1;
                };
                match try_with_session(|session| {
                    session.write_hardware_sprites(
                        &snapshot,
                        foreground_out,
                        false,
                        false,
                    )
                }) {
                    Ok(Some(Some(foreground_count))) => Some(background_count + foreground_count),
                    Ok(_) => return -1,
                    Err(()) => return -2,
                }
            }
        } else {
            match try_with_session(|session| {
                let snapshot =
                    session.render_snapshot(logical_width as usize, logical_height as usize);
                if snapshot.end_seen {
                    result_boundary = true;
                    return None;
                }
                let count=session.write_hardware_sprites(
                    &snapshot,
                    &mut scratch[..sprite_capacity],
                    false,
                    background_only != 0,
                );
                if include_ending_sprites != 0 {ending_snapshot=Some(snapshot);}
                count
            }) {
                Ok(collected) => collected.flatten(),
                Err(()) => {
                    // If the realtime audio pump owns Session, keep drawing the last
                    // sprite command set rather than blocking the display callback.
                    return -2;
                }
            }
        };
        let Some(mut count) = collected else {
            return if result_boundary { -2 } else { -1 };
        };
        if include_ending_sprites != 0 && background_only == 0 {
            // Reuse the exact note snapshot. A second try_lock used to throw
            // away an already-built note/ending frame on an audio collision.
            let Some(snapshot)=ending_snapshot else {return -1;};
            if snapshot.end_seen { return -2; }
            if let Some(elapsed) = snapshot.ending_elapsed_ms {
                let mut ending = ENDING_GPU_SKIN.lock().unwrap_or_else(|e|e.into_inner());
                let supported = ending.as_mut().is_some_and(|ending| ending.visit_gpu(snapshot.scale,elapsed,
                    &snapshot.result,snapshot.course_index,(logical_width as f32,logical_height as f32),
                    |draw|crate::session::write_note_sprite_command(&mut scratch[..],&mut count,draw))
                    .unwrap_or_else(|e|{eprintln!("TjaEndingGPU frame: {e}");false}));
                if !supported { return -3; }
            }
        }
        let float_count = count * crate::session::NOTE_SPRITE_STRIDE;
        if float_count > 0
            && env
                .set_float_array_region(&mut note_sprites, 0, &scratch[..float_count])
                .is_err()
        {
            return -1;
        }
        count as jint
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            env,
            note_sprites,
            logical_width,
            logical_height,
            include_background_sprites,
            background_only,
            include_ending_sprites,
        );
        -1
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeJudgeBarGeometry(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JFloatArray,
    width: jint,
    height: jint,
) -> jint {
    if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
        return -1;
    }
    let capacity = match env.get_array_length(&out) {
        Ok(size) if size > 0 => (size as usize).min(4096),
        _ => return -1,
    };
    let mut commands = vec![0.0; capacity];
    let count = with_session(|session| {
        let snapshot = session.render_snapshot(width as usize, height as usize);
        session.write_judge_bar_geometry(&snapshot, &mut commands)
    })
    .flatten();
    match count {
        Some(count)
            if env
                .set_float_array_region(
                    &out,
                    0,
                    &commands[..count * crate::session::NOTE_SPRITE_STRIDE],
                )
                .is_ok() =>
        {
            count as jint
        }
        _ => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRender(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
) {
    let len = match env.get_array_length(&pixels) {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    let mut scratch = PIXEL_SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    if scratch.len() < len {
        scratch.resize(len, 0);
    }
    let buf = &mut scratch[..len];
    with_session(|session| session.render(buf, width as usize, height as usize));
    // SAF: u32 and i32 have identical layout; reinterpret for the JNI copy.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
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

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeBackgroundColor(
    _env: JNIEnv,_class: JClass,_handle: jlong,
)->jint { with_session(|session| session.background_color() as jint).unwrap_or(0xff000000u32 as jint) }

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderJudgeMeter(
    env: JNIEnv,_class: JClass,_handle: jlong,bitmap: JObject,width: jint,height: jint,
)->jboolean {
    #[cfg(target_os="android")]
    { render_android_bitmap(env.get_native_interface(),bitmap.as_raw(),width,height,|pixels,w,h| {
        let data=with_session(|session|session.judge_meter_data(w,h));
        if let (Some((counts,scale)),Some(renderer))=(data,GAMEPLAY_RENDERER.lock().unwrap_or_else(|e|e.into_inner()).as_ref()) {
            renderer.render_judge_meter(pixels,w,h,counts,scale);
        } else { pixels.fill(0); }
    }) }
    #[cfg(not(target_os="android"))]
    {let _=(env,bitmap,width,height);0}
}

/// Rasterizes the result scene once ahead of the song so the first
/// ending→result frame does not hitch on cold glyph work. Called from the
/// session loader while the loading scene is displayed.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePrewarmResult(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    width: jint,
    height: jint,
) {
    let (width,height)=(width.max(0) as usize,height.max(0) as usize);
    let Some(snapshot)=with_session(|session| session.result_prewarm_snapshot(width,height)).flatten() else {return;};
    if let Some(renderer)=GAMEPLAY_RENDERER.lock().unwrap_or_else(|e|e.into_inner()).as_mut() {
        renderer.prewarm_result(width,height,&snapshot);
    }
}

/// Render only the retained gameplay foreground into a transparent bitmap.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeHoldResultPresentation(
    _env: JNIEnv, _class: JClass, _handle: jlong, held: jboolean,
) {
    with_session(|session| session.hold_result_presentation(held != 0));
}

/// Render only the retained gameplay foreground into a transparent bitmap.
/// The Android shell places this media-overlay surface above the independently
/// animated Script.lua background and below the live lane surface. Compose at
/// the session's skin-specific logical size before one shared final resample.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderStaticBitmap(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
    panel_only: jboolean,
    taiko_only: jboolean,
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
                if taiko_only != 0 {
                    let data = with_session(|session| session.game_taiko_data(width, height));
                    if let (Some((course, auto_play, scale)), Some(renderer)) = (
                        data,
                        GAMEPLAY_RENDERER
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_mut(),
                    ) {
                        renderer.render_taiko(pixels, width, height, course, auto_play, scale, panel_only != 0);
                    } else {
                        pixels.fill(0);
                    }
                    return;
                }
                if panel_only != 0 {
                    let data = with_session(|session| session.game_panel_data(width, height));
                    if let (Some((title, genre, scale)), Some(renderer)) = (
                        data,
                        GAMEPLAY_RENDERER
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_mut(),
                    ) {
                        renderer.render_panel(pixels, width, height, &title, &genre, scale);
                    } else {
                        pixels.fill(0);
                    }
                    return;
                }
                let render = with_session(|session| {
                    let (logical_width, logical_height) = session.logical_resolution()?;
                    let snapshot = session.render_snapshot(logical_width, logical_height);
                    Some(((logical_width, logical_height), snapshot))
                })
                .flatten();
                let Some(((logical_width, logical_height), snapshot)) = render else {
                    pixels.fill(0);
                    return;
                };
                if let Some(renderer) = GAMEPLAY_RENDERER
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    let source_len = logical_width * logical_height;
                    let mut composite = LOGICAL_FOREGROUND_SCRATCH
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    composite.resize(source_len, 0);
                    renderer.render_static_foreground(
                        &mut composite,
                        logical_width,
                        logical_height,
                        &snapshot,
                    );
                    scale_composite_nearest(
                        &composite,
                        logical_width,
                        logical_height,
                        pixels,
                        width,
                        height,
                    );
                } else {
                    pixels.fill(0);
                }
            },
        )
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, bitmap, width, height, panel_only, taiko_only);
        0
    }
}

/// Attach the persistent save file to the song-select HUD.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectAttachSave(
    mut env: JNIEnv,
    _class: JClass,
    save_path: JString,
) -> jboolean {
    let path: String = match env.get_string(&save_path) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let store = score_save_for(std::path::Path::new(&path));
    with_select(|session| session.attach_save(store));
    *LAST_SAVE_PATH.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    1
}

/// Debug visibility into the select session's save wiring: `medals,has_save,songs`.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectHudDebug<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    let text = with_select(|session| session.hud_debug()).unwrap_or_else(|| "no-session".into());
    match env.new_string(text) {
        Ok(value) => value,
        Err(_) => JString::from(
            env.new_object("java/lang/String", "()V", &[])
                .unwrap_or_else(|_| jni::objects::JObject::null()),
        ),
    }
}

/// Record a finished play, persist it, and refresh the select HUD. Returns
/// the medals earned (0 when the store could not be written).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRecordGameResult(
    mut env: JNIEnv,
    _class: JClass,
    save_path: JString,
    chart_path: JString,
    course: jint,
    level: jint,
    score: jlong,
    perfect: jlong,
    good: jlong,
    bad: jlong,
    mine: jlong,
    cleared: jboolean,
    auto_play: jboolean,
    rank_ceiling: jlong,
) -> jlong {
    // Assisted probes must not rewrite legacy saves after in-memory rank
    // reconciliation or a schema extension, even when no play is recorded.
    if auto_play != 0 { return 0; }
    let path: String = match env.get_string(&save_path) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let chart: String = match env.get_string(&chart_path) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let store = score_save_for(std::path::Path::new(&path));
    let medals = {
        let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
        let earned = store.record_result(
            &chart,
            course.clamp(0, 4) as usize,
            level,
            score,
            perfect,
            good,
            bad,
            mine,
            cleared != 0,
            auto_play != 0,
            rank_ceiling,
        );
        if store.save(std::path::Path::new(&path)).is_err() {
            return 0;
        }
        earned
    };
    with_select(|session| session.refresh_hud_counts());
    medals
}

/// Render one OpenTaiko song-loading transition frame (CStage曲読み込み)
/// into a bitmap the shell can hold while the gameplay session prepares.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderSongLoadingBitmap(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    title: JString,
    subtitle: JString,
    bitmap: JObject,
    width: jint,
    height: jint,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        let skin: String = match env.get_string(&skin_dir) {
            Ok(s) => s.into(),
            Err(_) => return 0,
        };
        let title: String = match env.get_string(&title) {
            Ok(s) => s.into(),
            Err(_) => return 0,
        };
        let subtitle: String = match env.get_string(&subtitle) {
            Ok(s) => s.into(),
            Err(_) => return 0,
        };
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        let skin_path = std::path::PathBuf::from(skin);
        render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                let Some(mut cached) = cached_song_loading_skin(&skin_path) else {
                    pixels.fill(0xFF00_0000);
                    return;
                };
                let Some((_, skin)) = cached.as_mut() else {
                    pixels.fill(0xFF00_0000);
                    return;
                };
                let mut frame = tja_render::Frame::new(pixels, width, height);
                frame.fill(0xFF00_0000);
                let gs = (width as f32 / skin.resolution.0).min(height as f32 / skin.resolution.1);
                let text = tja_skin::song_loading::SongLoadingText { title, subtitle };
                skin.draw(&mut frame, gs, &text);
            },
        )
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, skin_dir, title, subtitle, bitmap, width, height);
        0
    }
}

/// Render the `CActFIFOStart` FadeOut curtain (transparent where nothing is
/// visible) so the difficulty screen can composite the closing curtain over
/// its live frame, matching the original select-stage overlay. `counter_ms`
/// is the original 0..3580 counter value.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeFifoStartCommands(
    mut env: JNIEnv, _class: JClass, skin_dir: JString, counter_ms: jfloat,
    width: jint, height: jint, output: JFloatArray,
) -> jint {
    let Ok(skin) = env.get_string(&skin_dir).map(String::from) else { return -1; };
    let path = std::path::PathBuf::from(skin);
    let mut cached = FIFO_START_SKIN.lock().unwrap_or_else(|e| e.into_inner());
    if !matches!(cached.as_ref(), Some((root, _)) if root == &path) {
        let Ok(fifo) = tja_skin::song_loading::FifoStart::load(&path) else { return -1; };
        *cached = Some((path, fifo));
    }
    let Some((_, fifo)) = cached.as_ref() else { return -1; };
    let mut commands = [0.0f32; 60];
    let Some(count) = fifo.write_fade_out_commands(counter_ms as f64,
        fifo.gs_for(width as f32, height as f32), &mut commands) else { return -1; };
    if env.set_float_array_region(&output, 0, &commands[..count * 10]).is_err() { return -1; }
    count as jint
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderFifoStartBitmap(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    counter_ms: jfloat,
    bitmap: JObject,
    width: jint,
    height: jint,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        let skin: String = match env.get_string(&skin_dir) {
            Ok(s) => s.into(),
            Err(_) => return 0,
        };
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        let skin_path = std::path::PathBuf::from(skin);
        render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                let mut cached = FIFO_START_SKIN.lock().unwrap_or_else(|e| e.into_inner());
                if !matches!(cached.as_ref(), Some((path, _)) if path == &skin_path) {
                    match tja_skin::song_loading::FifoStart::load(&skin_path) {
                        Ok(fifo) => *cached = Some((skin_path.clone(), fifo)),
                        Err(_) => *cached = None,
                    }
                }
                let Some((_, fifo)) = cached.as_mut() else {
                    pixels.fill(0);
                    return;
                };
                let mut frame = tja_render::Frame::new(pixels, width, height);
                frame.fill(0);
                let gs = fifo.gs_for(width as f32, height as f32);
                fifo.draw_fade_out(&mut frame, gs, counter_ms as f64);
            },
        )
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, skin_dir, counter_ms, bitmap, width, height);
        0
    }
}

/// Render the lower scrolling background into a cropped bitmap. The Android
/// shell places this hardware-drawn view above the retained base and below
/// the transparent lane layer, so the moving background does not force a
/// full 1080p CPU raster or upload on every display callback.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderBackgroundBitmap(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
    logical_width: jint,
    logical_height: jint,
    origin_y: jint,
    actors_only: jboolean,
    characters_only: jboolean,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        let mut snapshot_ready = false;
        let rendered = render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                // This runs on the background raster worker. Waiting for the
                // short session snapshot avoids dropping every display frame
                // when the audio pump briefly owns SESSION at a vsync edge.
                let snapshot = with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                });
                let Some(snapshot) = snapshot else {
                    pixels.fill(0);
                    return;
                };
                snapshot_ready = true;
                if let Some(renderer) = GAMEPLAY_RENDERER
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    renderer.render_background(
                        pixels,
                        width,
                        height,
                        origin_y as f32,
                        &snapshot,
                        actors_only != 0,
                        characters_only != 0,
                    );
                } else {
                    pixels.fill(0);
                }
            },
        );
        if snapshot_ready {
            rendered
        } else {
            0
        }
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            env,
            bitmap,
            width,
            height,
            logical_width,
            logical_height,
            origin_y,
            actors_only,
        );
        0
    }
}

/// Render the moving gameplay lane into a transparent Bitmap. The Android
/// shell composites this over the last complete frame so the full-resolution
/// skin does not have to be rerasterized at every high-refresh callback.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderLaneOverlayBitmap(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
    logical_width: jint,
    logical_height: jint,
    origin_y: jint,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        let mut snapshot_ready = false;
        let rendered = render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                let snapshot = try_with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                });
                let Ok(Some(snapshot)) = snapshot else {
                    pixels.fill(0);
                    return;
                };
                snapshot_ready = true;
                if let Some(renderer) = LANE_RENDERER
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    renderer.render(pixels, width, height, origin_y as f32, &snapshot);
                } else {
                    pixels.fill(0);
                }
            },
        );
        if snapshot_ready {
            rendered
        } else {
            0
        }
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            env,
            bitmap,
            width,
            height,
            logical_width,
            logical_height,
            origin_y,
        );
        0
    }
}

/// Render the software lane while exposing its native and Android bitmap costs.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderLaneOverlayBitmapWithTimings(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    mut lane_timing_ns: JLongArray,
    width: jint,
    height: jint,
    logical_width: jint,
    logical_height: jint,
    origin_y: jint,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        if width <= 0 || height <= 0 || logical_width <= 0 || logical_height <= 0 {
            return 0;
        }
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        let mut stage_times = [0i64; 13];
        let mut bitmap_times = [0u64; 5];
        let mut snapshot_ready = false;
        let rendered = render_android_bitmap_with_timings(
            raw_env,
            raw_bitmap,
            width,
            height,
            Some(&mut bitmap_times),
            |pixels, width, height| {
                let snapshot_start = Instant::now();
                let Ok(Some(snapshot)) = try_with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                }) else {
                    pixels.fill(0);
                    return;
                };
                snapshot_ready = true;
                stage_times[0] = snapshot_start.elapsed().as_nanos().min(i64::MAX as u128) as i64;
                let mut lane_renderer = LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner());
                let Some(renderer) = lane_renderer.as_mut() else {
                    pixels.fill(0);
                    return;
                };
                let mut render_parts = [0u64; 6];
                renderer.render_with_timings(
                    pixels,
                    width,
                    height,
                    origin_y as f32,
                    &snapshot,
                    &mut render_parts,
                );
                stage_times[1..7]
                    .copy_from_slice(&render_parts.map(|value| value.min(i64::MAX as u64) as i64));
            },
        );
        if rendered == 0 || !snapshot_ready {
            return 0;
        }
        for (index, value) in bitmap_times.into_iter().enumerate() {
            stage_times[7 + index] = value.min(i64::MAX as u64) as i64;
        }
        if env
            .set_long_array_region(&mut lane_timing_ns, 0, &stage_times)
            .is_err()
        {
            return 0;
        }
        1
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            env,
            bitmap,
            lane_timing_ns,
            width,
            height,
            logical_width,
            logical_height,
            origin_y,
        );
        0
    }
}

/// Render the lane and return regular Note/SENote cells for Android's hardware
/// Canvas. Exotic/special notes remain on the exact software-skin path; an
/// undersized array transparently falls back.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderLaneOverlayBitmapWithNoteSprites(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    mut note_sprites: JFloatArray,
    mut lane_timing_ns: JLongArray,
    width: jint,
    height: jint,
    logical_width: jint,
    logical_height: jint,
    origin_y: jint,
    separate_dynamic_overlays: jboolean,
) -> jint {
    #[cfg(target_os = "android")]
    {
        if width <= 0 || height <= 0 || logical_width <= 0 || logical_height <= 0 {
            return -1;
        }
        let sprite_capacity = match env.get_array_length(&note_sprites) {
            Ok(length) => length as usize,
            Err(_) => return -1,
        };
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        let mut scratch = NOTE_SPRITE_SCRATCH
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if scratch.len() < sprite_capacity {
            scratch.resize(sprite_capacity, 0.0);
        }
        let mut sprite_count = 0usize;
        let mut stage_times = [0i64; 13];
        let mut bitmap_times = [0u64; 5];
        let mut snapshot_ready = false;
        let rendered = render_android_bitmap_with_timings(
            raw_env,
            raw_bitmap,
            width,
            height,
            Some(&mut bitmap_times),
            |pixels, width, height| {
                let snapshot_start = Instant::now();
                let Ok(Some((snapshot, draw_count))) = try_with_session(|session| {
                    let snapshot =
                        session.render_snapshot(logical_width as usize, logical_height as usize);
                    let count = if separate_dynamic_overlays != 0 {
                        session.write_dynamic_overlay_sprites(
                            &snapshot,
                            &mut scratch[..sprite_capacity],
                        )
                    } else {
                        session.write_hardware_sprites(
                            &snapshot,
                            &mut scratch[..sprite_capacity],
                            false,
                            false,
                        )
                    };
                    (snapshot, count)
                }) else {
                    pixels.fill(0);
                    return;
                };
                snapshot_ready = true;
                stage_times[0] = snapshot_start.elapsed().as_nanos().min(i64::MAX as u128) as i64;
                let mut lane_renderer = LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner());
                let Some(renderer) = lane_renderer.as_mut() else {
                    pixels.fill(0);
                    return;
                };
                let draw_start = Instant::now();
                if let Some(count) = draw_count {
                    let mut render_parts = [0u64; 6];
                    if separate_dynamic_overlays != 0 {
                        renderer.render_with_separate_dynamic_overlays(
                            pixels,
                            width,
                            height,
                            origin_y as f32,
                            &snapshot,
                            false,
                            &mut render_parts,
                        );
                    } else {
                        renderer.render_with_hardware_sprites(
                            pixels,
                            width,
                            height,
                            origin_y as f32,
                            &snapshot,
                            &mut render_parts,
                        );
                    }
                    sprite_count = count;
                    stage_times[1..7].copy_from_slice(
                        &render_parts.map(|value| value.min(i64::MAX as u64) as i64),
                    );
                } else {
                    renderer.render(pixels, width, height, origin_y as f32, &snapshot);
                    stage_times[1] = draw_start.elapsed().as_nanos().min(i64::MAX as u128) as i64;
                }
            },
        );
        if rendered == 0 {
            return -1;
        }
        if !snapshot_ready {
            return -2;
        }
        for (index, value) in bitmap_times.into_iter().enumerate() {
            stage_times[7 + index] = value.min(i64::MAX as u64) as i64;
        }
        let float_count = sprite_count * crate::session::NOTE_SPRITE_STRIDE;
        let sprite_copy_start = Instant::now();
        if float_count > 0
            && env
                .set_float_array_region(&mut note_sprites, 0, &scratch[..float_count])
                .is_err()
        {
            return -1;
        }
        stage_times[12] = sprite_copy_start.elapsed().as_nanos().min(i64::MAX as u128) as i64;
        if env
            .set_long_array_region(&mut lane_timing_ns, 0, &stage_times)
            .is_err()
        {
            return -1;
        }
        sprite_count as jint
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            env,
            bitmap,
            note_sprites,
            lane_timing_ns,
            width,
            height,
            logical_width,
            logical_height,
            origin_y,
            separate_dynamic_overlays,
        );
        -1
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) {
    // Render callbacks acquire SESSION before either renderer. Drop in the
    // same order so activity teardown cannot deadlock with a final frame.
    clear_pending_input_events();
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *GAMEPLAY_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *ENDING_GPU_SKIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *GAMEPLAY_BACKGROUND_SPRITE_WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    *LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Diagnostics: [combo-assets, combo-voice triggers, played_ms, score, skin].
///
/// This callback is intentionally read-only. Rendering a probe here used to
/// advance the game clock a second time every 90 display frames, causing
/// visible judder and a small gameplay-time skew.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDiag(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JIntArray,
) {
    let len = match env.get_array_length(&out) {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    let mut diag = [0i32; 5];
    with_session(|session| {
        diag[0] = session.combo_asset_mask();
        diag[1] = session.combo_voice_triggers().min(i32::MAX as u32) as i32;
        diag[2] = session.now_ms() as i32;
        diag[3] = session.score() as i32;
        diag[4] = session.skin_loaded() as i32;
    });
    if len >= 5 {
        let _ = env.set_int_array_region(&out, 0, &diag);
    }
}

/// Audio-clock diagnostics: sample rate, written frames, played frames,
/// buffered frames, mixer BGM frame, BGM duration, now-ms bits, chart-end-ms
/// bits, scheduled hit-SE count, loaded hit-SE bitmask (Don=1, Ka=2), and
/// mixed hit-SE frames.
/// The platform uses this only for verification logging.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeAudioDiag(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JLongArray,
) {
    let len = match env.get_array_length(&out) {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    if len < 11 {
        return;
    }
    if let Some(values) = with_session(|session| session.audio_diagnostics()) {
        let values = values.map(|value| value as jlong);
        let _ = env.set_long_array_region(&out, 0, &values);
    }
    if len >= 14 {
        if let Some(values) = with_session(|session| session.input_diagnostics()) {
            let _ = env.set_long_array_region(&out, 11, &values.map(|v|v as jlong));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePuchiPath(
    mut env: JNIEnv, _class: JClass, skin_dir: JString,
) -> jstring {
    let Some(value) = env.get_string(&skin_dir).ok().map(String::from) else { return std::ptr::null_mut(); };
    let root = std::path::Path::new(&value);
    let Ok(config) = tja_skin::SkinConfig::load(root) else { return std::ptr::null_mut(); };
    let Some(path) = config.selected_content_asset(root, "PuchiChara")
        .or_else(|| config.global_directory(root, "PuchiChara")) else { return std::ptr::null_mut(); };
    let path = if path.is_file() { path } else { path.join("Chara.png") };
    if !path.is_file() { return std::ptr::null_mut(); }
    env.new_string(path.to_string_lossy()).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCharacterRelativeDirectory(
    mut env: JNIEnv, _class: JClass, skin_dir: JString,
) -> jstring {
    let value = env.get_string(&skin_dir).ok().map(|s| String::from(s));
    let Some(value) = value else { return std::ptr::null_mut(); };
    let root = std::path::Path::new(&value);
    let Ok(config) = tja_skin::SkinConfig::load(root) else { return std::ptr::null_mut(); };
    env.new_string(config.character_relative_directory(root)).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSkinError<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> JString<'local> {
    let text = with_session(|session| session.skin_error())
        .flatten()
        .unwrap_or_default();
    match env.new_string(&text) {
        Ok(s) => s,
        Err(_) => env.new_string("").unwrap_or_default(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeUnsupportedCommands<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> JString<'local> {
    let text = with_session(|session| {
        session
            .unsupported_commands()
            .iter()
            .map(|warning| format!("{}@{}", warning.command, warning.line_no))
            .collect::<Vec<_>>()
            .join(", ")
    })
    .unwrap_or_default();
    match env.new_string(&text) {
        Ok(s) => s,
        Err(_) => env.new_string("").unwrap_or_default(),
    }
}

/// Final PlayResult for the result screen: 20 longs, gauge as raw bits,
/// booleans as 0/1, dan overall status as ordinal+1 (0 = none).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeResult(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JLongArray,
) {
    use tja_core::DanExamStatus;
    let len = match env.get_array_length(&out) {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    if len < 20 {
        return;
    }
    with_session(|session| {
        let r = session.result();
        let values: [jlong; 20] = [
            r.score,
            r.perfect,
            r.good,
            r.bad,
            r.roll_hits,
            r.mine,
            r.mine_avoid,
            r.max_combo,
            r.gauge.to_bits() as i64,
            r.cleared as i64,
            r.total_notes,
            r.branch as i64,
            r.full_combo as i64,
            r.all_perfect as i64,
            r.dan_failed_segment as i64,
            r.tower_failed as i64,
            r.tower_lives_remaining,
            r.tower_lives_max,
            r.dan_exam_results.len() as i64,
            match r.dan_overall_status {
                Some(DanExamStatus::Failure) => 1,
                Some(DanExamStatus::Success) => 2,
                Some(DanExamStatus::BetterSuccess) => 3,
                None => 0,
            },
        ];
        let _ = env.set_long_array_region(&out, 0, &values);
        if len >= 21 {
            let _ = env.set_long_array_region(&out, 20, &[r.rank_ceiling]);
        }
    });
}

/// True once the chart end check has fired (result screen may show).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeEndSeen(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jboolean {
    with_session(|session| session.end_seen()).unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeEnding(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jboolean {
    with_session(|session| session.ending()).unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeResultConfirm(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jboolean {
    let state = with_session(|session| (session.confirm_result(), session.result().gauge));
    let Some((ready, gauge)) = state else {
        return 0;
    };
    if !ready {
        if let Some(renderer) = GAMEPLAY_RENDERER
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            renderer.skip_result_animation(gauge);
        }
    }
    ready as u8
}

// ---- song select session ----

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
            crate::select_session::SelectFilter::Dan => 1,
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
        menu.event(3);
    }
}
/// Entries are "\n"-separated lines of
/// "title<TAB>genre<TAB>level<TAB>course_index<TAB>course<TAB>chart<TAB>audio<TAB>subtitle<TAB>levels<TAB>bpm<TAB>maker".
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCreateSelect(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    entries: JString,
) -> jlong {
    *SELECT_SCAN_ISSUES
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some("0".into());
    let skin: String = match env.get_string(&skin_dir) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    let raw: String = match env.get_string(&entries) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
    let mut list = Vec::new();
    for line in raw.split('\n').filter(|l| !l.is_empty()) {
        let mut parts = line.split('\t');
        let title = parts.next().unwrap_or("").to_string();
        let genre = parts.next().unwrap_or("").to_string();
        let level: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let course_index: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(-1);
        let course = parts.next().unwrap_or("").to_string();
        let path = parts.next().unwrap_or("").to_string();
        let audio = parts.next().map(str::to_string).filter(|s| !s.is_empty());
        let subtitle = parts.next().unwrap_or("").to_string();
        let levels = parse_level_list(parts.next().unwrap_or(""));
        let bpm = parts
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let maker = parts.next().unwrap_or("").to_string();
        list.push(SelectEntry {
            metadata: Default::default(),
            title,
            genre,
            level,
            course_index,
            course,
            path,
            audio,
            preimage: None,
            subtitle,
            levels,
            // The legacy TSV API supplies only a constant BPM. The library
            // scan below carries the full base/min/max metadata.
            bpms: [bpm; 3],
            rank_ceilings: [0; 5],
            maker,
            dan_songs: Vec::new(),
        });
    }
    let path = std::path::PathBuf::from(&skin);
    let session = SelectSession::new(&path, list);
    let handle = SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .install(session);
    crate::menu_audio::install(handle, &path);
    *SELECT_SCAN_ISSUES
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some("0".into());
    handle
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCreateSelectFromRoot(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    chart_root: JString,
) -> jlong {
    *SELECT_SCAN_ISSUES
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some("0".into());
    let skin: String = match env.get_string(&skin_dir) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let root: String = match env.get_string(&chart_root) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let report = tja_library::SongIndex::scan(std::path::Path::new(&root));
    let scan_issue_summary = format_scan_issue_summary(&report.failures);
    *SELECT_SCAN_ISSUES
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some(scan_issue_summary);
    let folders = report.boxes;
    let entries = report
        .records
        .into_iter()
        .flat_map(|record| {
            let default_course = record
                .courses
                .iter()
                .find(|course| course.index == 1)
                .or_else(|| {
                    record
                        .courses
                        .iter()
                        .filter(|course| (0..=4).contains(&course.index))
                        .min_by_key(|course| (course.index - 1).abs())
                })
                .or_else(|| {
                    record
                        .courses
                        .iter()
                        .find(|course| (5..=6).contains(&course.index))
                });
            let mut course_indices = default_course
                .map(|course| vec![course.index])
                .unwrap_or_default();
            for course in record
                .courses
                .iter()
                .filter(|course| (5..=6).contains(&course.index))
            {
                if !course_indices.contains(&course.index) {
                    course_indices.push(course.index);
                }
            }
            let mut levels = [-1; 5];
            let mut rank_ceilings = [0; 5];
            for summary in &record.courses {
                if (0..5).contains(&summary.index) {
                    levels[summary.index as usize] = summary.level;
                    rank_ceilings[summary.index as usize] = summary.rank_ceiling;
                }
            }
            course_indices
                .into_iter()
                .filter_map(|index| {
                    let course = record.courses.iter().find(|course| course.index == index)?;
                    let label = match course.index {
                        0 => "EASY",
                        1 => "NORMAL",
                        2 => "HARD",
                        3 => "ONI",
                        4 => "URA",
                        5 => "DAN",
                        6 => "TOWER",
                        _ => course.label.as_str(),
                    };
                    Some(SelectEntry {
            metadata: record.metadata.clone(),
                        title: record.title.clone(),
                        genre: record.genre.clone(),
                        level: course.level,
                        course_index: course.index,
                        course: label.to_string(),
                        path: record.path.to_string_lossy().into_owned(),
                        audio: record
                            .wave
                            .as_ref()
                            .map(|path| path.to_string_lossy().into_owned()),
                        preimage: record
                            .preimage
                            .as_ref()
                            .map(|path| path.to_string_lossy().into_owned()),
                        subtitle: record.subtitle.clone(),
                        levels,
                        bpms: record.bpms,
                        rank_ceilings,
                        maker: record.maker.clone(),
                        dan_songs: course.dan_songs.clone(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let path = std::path::PathBuf::from(&skin);
    let session = SelectSession::new_with_boxes(&path, entries, folders);
    let handle = SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .install(session);
    crate::menu_audio::install(handle, &path);
    handle
}

fn parse_level_list(raw: &str) -> [i32; 5] {
    let mut levels = [-1; 5];
    for (index, value) in raw.split(',').take(5).enumerate() {
        if let Ok(level) = value.trim().parse() {
            levels[index] = level;
        }
    }
    levels
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectRender(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
    now_ms: jdouble,
) {
    let len = match env.get_array_length(&pixels) {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    let mut scratch = PIXEL_SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    if scratch.len() < len {
        scratch.resize(len, 0);
    }
    let buf = &mut scratch[..len];
    if with_select_handle(handle, |session| {
        session.render(buf, width as usize, height as usize, now_ms)
    })
    .is_none()
    {
        buf.fill(0);
    }
    // SAF: u32/i32 share layout; reinterpret for the JNI bulk copy.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectRenderBitmap(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
    now_ms: jdouble,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        render_android_bitmap(
            env.get_native_interface(),
            bitmap.as_raw(),
            width,
            height,
            |pixels, width, height| {
                if with_select_handle(handle, |session| {
                    session.render(pixels, width, height, now_ms)
                })
                .is_none()
                {
                    pixels.fill(0);
                }
            },
        )
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, bitmap, width, height, now_ms);
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectMove(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    delta: jint,
) {
    let movement = with_select_handle(handle, |session| {
        let previous = session.cursor();
        session.move_cursor(delta);
        (
            previous != session.cursor(),
            session.preview_selection(),
            session.cursor_kind(),
        )
    });
    if let Some((true, selection, kind)) = movement {
        if let Some(menu) = crate::menu_audio::get(handle) {
            let mut menu = menu.lock().unwrap_or_else(|e| e.into_inner());
            let has_preview = selection.is_some();
            menu.observe(selection, false);
            if !matches!(kind, tja_skin::SongBarKind::Song) || !has_preview {
                menu.set_bgm_enabled(!matches!(kind, tja_skin::SongBarKind::BackBox));
            }
            menu.event(if delta.abs()>1 {12}else{3});
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectCursor(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    with_select_handle(handle, |session| session.cursor() as jint).unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetSearch(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    query: JString,
) {
    let Ok(query) = env.get_string(&query) else {
        return;
    };
    let query: String = query.into();
    if with_select_handle(handle, |session| session.set_search_query(&query)).is_some() {
        notify_select_view_changed(handle);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetFilter(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    filter: jint,
) {
    let filter = match filter {
        0 => crate::select_session::SelectFilter::All,
        1 => crate::select_session::SelectFilter::All,
        2 => crate::select_session::SelectFilter::Recent,
        3 => crate::select_session::SelectFilter::Dan,
        4 => crate::select_session::SelectFilter::Tower,
        _ => return,
    };
    if with_select_handle(handle, |session| session.set_filter(filter)).is_some() {
        notify_select_view_changed(handle);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetSort(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    sort: jint,
) {
    let sort = match sort {
        0 => crate::select_session::SelectSort::PathAscending,
        1 => crate::select_session::SelectSort::PathDescending,
        2 => crate::select_session::SelectSort::TitleAscending,
        3 => crate::select_session::SelectSort::TitleDescending,
        4 => crate::select_session::SelectSort::SubtitleAscending,
        5 => crate::select_session::SelectSort::SubtitleDescending,
        6 => crate::select_session::SelectSort::LevelAscending,
        7 => crate::select_session::SelectSort::LevelDescending,
        8 => crate::select_session::SelectSort::RecentDescending,
        _ => return,
    };
    if with_select_handle(handle, |session| session.set_sort(sort)).is_some() {
        notify_select_view_changed(handle);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDetail<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let detail = with_select_handle(handle, |session| session.selected_detail())
        .flatten()
        .unwrap_or_default();
    env.new_string(detail).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectViewSummary<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let summary = with_select_handle(handle, |session| session.view_summary())
        .unwrap_or_else(|| "すべて\tパス昇順\t0 / 0".into());
    env.new_string(summary).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDecideCourse(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    with_select_handle(handle, |session| session.decide_course())
        .flatten()
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDecide<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let decision = with_select_handle(handle, |session| {
        let accepted = !session.navigation_locked();
        let kind = session.cursor_kind();
        let path = session.decide();
        let preview = if path.is_some() {
            session.decided_preview_selection()
        } else {
            None
        };
        (path, accepted, kind, preview)
    });
    if with_select_handle(handle,|session|session.search_active()).unwrap_or(false) {
        crate::menu_audio::event(handle,6);
        return env.new_string("").unwrap_or_else(|_|JString::from(JObject::null()));
    }
    let path = match decision {
        Some((Some(path), _, _, preview)) => {
            if let Some(menu) = crate::menu_audio::get(handle) {
                let mut menu = menu.lock().unwrap_or_else(|e| e.into_inner());
                menu.observe(preview, true);
                menu.event(1);
            }
            path
        }
        Some((None, true, tja_skin::SongBarKind::Box, _)) => {
            crate::menu_audio::event(handle, 7);
            String::new()
        }
        Some((None, true, tja_skin::SongBarKind::BackBox, _)) => {
            crate::menu_audio::event(handle, 8);
            String::new()
        }
        _ => String::new(),
    };
    match env.new_string(&path) {
        Ok(s) => s,
        Err(_) => env.new_string("").unwrap_or_default(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectMenuEpochMs(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jdouble {
    with_select_handle(handle, |session| session.menu_character_epoch_ms())
        .flatten()
        .unwrap_or(-1.0)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuResolution(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    difficulty: jboolean,
    out: JIntArray,
) -> jboolean {
    let resolution = if difficulty != 0 {
        with_difficulty(handle, |session| session.resolution())
    } else {
        with_select_handle(handle, |session| session.resolution())
    };
    let Some((width, height)) = resolution else {
        return 0;
    };
    if width == 0
        || height == 0
        || width > 4096
        || height > 4096
        || env.get_array_length(&out).ok() != Some(2)
    {
        return 0;
    }
    env.set_int_array_region(&out, 0, &[width as jint, height as jint])
        .is_ok() as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectAudio<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let path = with_select_handle(handle, |session| session.decide_audio())
        .flatten()
        .unwrap_or_default();
    match env.new_string(&path) {
        Ok(s) => s,
        Err(_) => env.new_string("").unwrap_or_default(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectScanIssues<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> JString<'local> {
    let summary = SELECT_SCAN_ISSUES
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
        .unwrap_or_else(|| "0".to_string());
    env.new_string(summary).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let retired = SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retire(handle);
    drop(retired);
    crate::menu_audio::retire(handle);
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuAudioEvent(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    code: jint,
) {
    crate::menu_audio::event(handle, code);
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuAudioFill(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    output: JShortArray,
) -> jboolean {
    let Some(menu) = crate::menu_audio::get(handle) else {
        return 0;
    };
    let Ok(samples) = env.get_array_length(&output) else {
        return 0;
    };
    if samples <= 0 || samples > 16384 || samples % 2 != 0 {
        return 0;
    }
    // Never wait for the raster thread. Preserve the last selection while it
    // owns the stage; the PCM mixer itself has a completely separate mutex.
    let select = SELECT.lock().unwrap_or_else(|e| e.into_inner()).get(handle);
    let snapshot = select.and_then(|select| {
        let mut stage = select.try_lock().ok()?;
        Some((stage.preview_selection(), stage.preview_ready()))
    });
    let mut menu = menu.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((selection, settled)) = snapshot {
        menu.observe(selection, settled);
    }
    env.set_short_array_region(&output, 0, menu.fill(samples as usize))
        .is_ok() as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuAudioSettings(
    _env: JNIEnv, _class: JClass, handle: jlong, music: jfloat, effects: jfloat, voice: jboolean,
) {
    if let Some(menu) = crate::menu_audio::get(handle) {
        menu.lock().unwrap_or_else(|e|e.into_inner()).settings(music,effects,voice!=0);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayerVolumes(
    _env: JNIEnv, _class: JClass, _handle: jlong, music: jfloat, effects: jfloat, voice: jboolean,
) {
    with_session(|session|session.set_player_volumes(music,effects,voice!=0));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuAudioDiag(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    output: JLongArray,
) -> jboolean {
    let Some(menu) = crate::menu_audio::get(handle) else {
        return 0;
    };
    if env.get_array_length(&output).ok() != Some(14) {
        return 0;
    }
    let diagnostics = menu.lock().unwrap_or_else(|e| e.into_inner()).diagnostics();
    env.set_long_array_region(&output, 0, &diagnostics).is_ok() as u8
}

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
    let session = DIFFICULTY.lock().unwrap_or_else(|e| e.into_inner()).get(handle)?;
    let mut guard = session.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&mut guard))
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCreateDifficultyFromChart(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    chart_path: JString,
) -> jlong {
    let skin: String = match env.get_string(&skin_dir) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let chart_path: String = match env.get_string(&chart_path) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let path = std::path::Path::new(&chart_path);
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("tja-skin difficulty: cannot read {chart_path}: {error}");
            return 0;
        }
    };
    let text = tja_core::decode(&bytes);
    let song = match tja_core::parse_with(&text, tja_core::ParseOptions::new(&chart_path)) {
        Ok(song) => song,
        Err(error) => {
            eprintln!("tja-skin difficulty: cannot parse {chart_path}: {error}");
            return 0;
        }
    };
    if song.courses.is_empty() {
        return 0;
    }
    let entries = song
        .courses
        .iter()
        .map(|course| format!("{}\t{}", course.course.index, course.level))
        .collect::<Vec<_>>()
        .join("\n");
    let base_bpm=song.courses.first().map_or(0.0,|course|course.bpm);
    let mut session = DifficultySession::new_with_genre(
        std::path::Path::new(&skin),
        song.title,
        song.subtitle,
        &entries,
        song.genre.as_deref().unwrap_or_default(),
    );
    session.set_base_bpm(base_bpm);
    if let Some(save) = LAST_SAVE_PATH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        let store = score_save_for(std::path::Path::new(&save));
        session.attach_save(store, &chart_path);
    }
    DIFFICULTY.lock().unwrap_or_else(|e| e.into_inner()).install(session)
}

/// Star level of `course` in the loaded difficulty session (-1 when absent).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyCourseLevel<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    course: jint,
) -> jint {
    with_difficulty(handle, |session| session.course_level(course)).unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultySelectCourse(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    course: jint,
) {
    with_difficulty(handle, |session| session.select_course(course, 0.0));
}

/// `title<TAB>subtitle` of the loaded chart, for the song-loading transition.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultySongMeta<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let meta = with_difficulty(handle, |session| {
        let (title, subtitle) = session.song_meta();
        format!("{title}	{subtitle}")
    })
    .unwrap_or_default();
    match env.new_string(meta) {
        Ok(value) => value,
        Err(_) => match env.new_string(String::new()) {
            Ok(fallback) => fallback,
            Err(_) => JString::from(
                env.new_object("java/lang/String", "()V", &[])
                    .unwrap_or_else(|_| jni::objects::JObject::null()),
            ),
        },
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyRender(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
    transition_elapsed_ms: jdouble,
) {
    let len = match env.get_array_length(&pixels) {
        Ok(value) => value as usize,
        Err(_) => return,
    };
    let mut scratch = PIXEL_SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    if scratch.len() < len {
        scratch.resize(len, 0);
    }
    with_difficulty(handle, |session| {
        session.render(
            &mut scratch[..len],
            width as usize,
            height as usize,
            transition_elapsed_ms,
        )
    });
    let as_i32 =
        unsafe { std::slice::from_raw_parts(scratch.as_ptr() as *const i32, scratch.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyRenderBitmap(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
    transition_elapsed_ms: jdouble,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        render_android_bitmap(
            env.get_native_interface(),
            bitmap.as_raw(),
            width,
            height,
            |pixels, width, height| {
                with_difficulty(handle, |session| {
                    session.render(pixels, width, height, transition_elapsed_ms)
                });
            },
        )
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, bitmap, width, height, transition_elapsed_ms);
        0
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyMove(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    delta: jint,
    transition_elapsed_ms: jdouble,
) -> jboolean {
    with_difficulty(handle, |session| {
        let previous = session.selection();
        session.move_cursor(delta, transition_elapsed_ms);
        previous != session.selection()
    })
    .unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyDecide(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    transition_elapsed_ms: jdouble,
) -> jint {
    with_difficulty(handle, |session| session.begin_decision(transition_elapsed_ms))
        .flatten()
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultySetMenuLoopOffset(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    elapsed_ms: jdouble,
) {
    with_difficulty(handle, |session| session.set_menu_loop_offset(elapsed_ms));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultySetPlayOptions(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    encoded: JString,
) -> jboolean {
    let Ok(encoded) = env.get_string(&encoded) else {
        return 0;
    };
    let encoded: String = encoded.into();
    with_difficulty(handle, |session| session.restore_play_options(&encoded)).unwrap_or(false) as u8
}

fn library_box_color(genre: &str, record: Option<&tja_library::BoxRecord>) -> u32 {
    record.map(|b|if b.bar_color!=0xffff_ffff {b.bar_color}else{b.background_color})
        .filter(|c|*c!=0xffff_ffff).unwrap_or_else(||tja_skin::genre_panel_color(genre))
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeFolderBoxes(mut env:JNIEnv,_class:JClass,root:JString)->jstring {
    let root:String=match env.get_string(&root){Ok(s)=>s.into(),Err(_)=>return std::ptr::null_mut()};
    let mut boxes=Vec::new();let mut failures=Vec::new();
    let thread=env.call_static_method("java/lang/Thread","currentThread","()Ljava/lang/Thread;",&[]).and_then(|value|value.l()).ok();
    if let Ok(entries)=std::fs::read_dir(&root) {
        for (index,entry) in entries.flatten().take(50_000).enumerate() {
            if index%64==0 && thread.as_ref().is_some_and(|thread|env.call_method(thread,"isInterrupted","()Z",&[]).and_then(|value|value.z()).unwrap_or(false)){break;}
            if !entry.file_type().is_ok_and(|kind|kind.is_dir()){continue;}
            let Some(definition)=tja_library::box_definition(&entry.path()) else {continue;};
            match tja_library::parse_box_def(&definition) {
                Ok(record)=>boxes.push(serde_json::json!({"path":record.path,"title":record.title,"genre":record.genre,"color":library_box_color(&record.genre,Some(&record))})),
                Err(reason)=>failures.push(serde_json::json!({"path":definition,"reason":reason})),
            }
        }
    }
    env.new_string(serde_json::json!({"boxes":boxes,"failures":failures}).to_string()).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSongLibrary(mut env:JNIEnv,_class:JClass,root:JString)->jstring {
    let root:String=match env.get_string(&root){Ok(s)=>s.into(),Err(_)=>return std::ptr::null_mut()};
    let report=tja_library::SongIndex::scan(std::path::Path::new(&root));
    let indices=report.boxes.iter().enumerate().map(|(i,b)|(b.path.clone(),i)).collect();
    let parent=|path:&std::path::Path|crate::select_session::nearest_box_index(path,&indices).map(|i|report.boxes[i].path.to_string_lossy().into_owned());
    let color=|genre:&str,index:Option<usize>|library_box_color(genre,index.map(|i|&report.boxes[i]));
    let json=serde_json::json!({
        "boxes":report.boxes.iter().enumerate().map(|(i,b)|serde_json::json!({"path":b.path,"title":b.title,"genre":b.genre,"color":color(&b.genre,Some(i)),"parent":b.path.parent().and_then(parent)})).collect::<Vec<_>>(),
        "songs":report.records.iter().filter(|r|!r.courses.is_empty()).map(|r| {
            let box_index=r.path.parent().and_then(|path|crate::select_session::nearest_box_index(path,&indices));
            let (genre,panel_genre)=tja_library::resolve_song_genres(&r.genre,box_index.map(|i|report.boxes[i].genre.as_str()));
            serde_json::json!({"path":r.path,"title":r.title,"genre":genre,"color":color(genre,box_index),"panelGenre":panel_genre,"chartGenre":r.genre,"box":r.path.parent().and_then(parent),"courses":r.courses.iter().map(|c|c.index).collect::<Vec<_>>()})
        }).collect::<Vec<_>>(),
        "failures":report.failures.iter().map(|f|serde_json::json!({"path":f.path,"reason":f.reason})).collect::<Vec<_>>()});
    env.new_string(json.to_string()).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeHitSoundChoices(mut env:JNIEnv,_class:JClass,root:JString)->jstring {
    let root:String=match env.get_string(&root){Ok(s)=>s.into(),Err(_)=>return std::ptr::null_mut()};
    let entries=tja_skin::play_options::hit_sound_entries(&std::path::Path::new(&root).join("System/_catalog"));
    let json=serde_json::Value::Array(entries.into_iter().map(|e|serde_json::json!({"id":e.id,"label":e.label,"directory":e.directory})).collect());
    env.new_string(json.to_string()).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeResolvePlayOptions(
    mut env: JNIEnv,
    _class: JClass,
    encoded: JString,
    auto_play: jboolean,
) -> jstring {
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    let encoded: String = match env.get_string(&encoded) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    if !encoded.is_empty() && !options.restore(&encoded) {
        let _ = env.throw_new(
            "java/lang/IllegalArgumentException",
            "Invalid saved play options",
        );
        return std::ptr::null_mut();
    }
    options.values[8] = i32::from(auto_play != 0);
    env.new_string(options.encode())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayOptionRows(
    mut env: JNIEnv, _class: JClass, skin_dir: JString, encoded: JString,
) -> jobjectArray {
    let skin: String = match env.get_string(&skin_dir) { Ok(s)=>s.into(), Err(_)=>return std::ptr::null_mut() };
    let encoded: String = match env.get_string(&encoded) { Ok(s)=>s.into(), Err(_)=>return std::ptr::null_mut() };
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    options.load_hit_sounds(std::path::Path::new(&skin));
    if !options.restore(&encoded) { return std::ptr::null_mut(); }
    let rows = options.settings_rows().into_iter().map(|(title, index, choices)|
        format!("{title}\n{index}\n{}", choices.join("\n"))).collect::<Vec<_>>();
    string_array(&mut env, &rows)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyBaseBpm(
    _env: JNIEnv, _class: JClass, handle: jlong,
) -> jdouble { with_difficulty(handle, |session|session.base_bpm()).unwrap_or(0.0) }

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyPlayOptionsInput(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    command: jint,
    now_ms: jdouble,
) -> jboolean {
    with_difficulty(handle, |session| session.play_options_input(command, now_ms)).unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyPlayOptionsState(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    now_ms: jdouble,
) -> jstring {
    let state = with_difficulty(handle, |session| session.play_options_state(now_ms)).unwrap_or_default();
    env.new_string(state)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyAttachSelect(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    select_handle: jlong,
    epoch_ms: jdouble,
) -> jboolean {
    let select = SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(select_handle);
    let Some(select) = select else {
        return 0;
    };
    with_difficulty(handle, |session| session.attach_select_stage(select, epoch_ms)).unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let retired = DIFFICULTY.lock().unwrap_or_else(|e| e.into_inner()).retire(handle);
    drop(retired);
}

#[cfg(test)]
mod tests {
    use super::{convert_argb_slice, scale_composite_nearest};

    #[test]
    fn android_bitmap_conversion_swaps_red_and_blue_without_touching_alpha() {
        let mut pixels = [
            0xFF12_3456,
            0x8033_2211,
            0x0000_FF00,
            0xAA00_00FF,
            0xFF00_0000,
        ];
        convert_argb_slice(&mut pixels, false);
        assert_eq!(
            pixels,
            [
                0xFF56_3412,
                0x8011_2233,
                0x0000_FF00,
                0xAAFF_0000,
                0xFF00_0000
            ]
        );
    }

    #[test]
    fn android_bitmap_conversion_premultiplies_partial_alpha_not_opaque_blocks() {
        let mut pixels = [0xFF123456, 0x80332211, 0x0000FF00, 0xAA0000FF, 0xFF123456];
        convert_argb_slice(&mut pixels, true);
        assert_eq!(pixels, [0xFF563412, 0x8009111A, 0, 0xAAAA0000, 0xFF563412]);
    }

    #[test]
    fn composite_downscale_uses_one_fit_transform_for_all_pixels() {
        let source: Vec<u32> = (0..15).collect();
        let mut destination = [u32::MAX; 6];
        scale_composite_nearest(&source, 5, 3, &mut destination, 3, 2);
        assert_eq!(destination, [0, 2, 4, 10, 12, 14]);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetSkinLocale(mut env: JNIEnv, _class: JClass, locale: JString) {
    if let Ok(locale) = env.get_string(&locale) { tja_skin::texture::set_asset_locale(&String::from(locale)); }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLocalizedAssetPath(mut env: JNIEnv, _class: JClass, path: JString) -> jstring {
    (|| {
        let path = std::path::PathBuf::from(String::from(env.get_string(&path).ok()?));
        env.new_string(tja_skin::texture::localized_path(&path).to_string_lossy()).ok().map(JString::into_raw)
    })().unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRunnerPath(env: JNIEnv, _class: JClass, _handle: jlong) -> jstring {
    let session=SESSION.lock().unwrap_or_else(|e|e.into_inner());
    let Some(scene)=session.as_ref().map(Session::skin_scene) else{return ptr::null_mut()};
    let Some(set)=scene.runner.as_deref() else{return ptr::null_mut()};
    // Return a skin-relative path; Kotlin resolves against the selected root.
    env.new_string(format!("Graphics/5_Game/16_Runner/{set}/Runner.png")).ok().map(JString::into_raw).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetPlayOptions(mut env: JNIEnv,_class:JClass,handle:jlong,encoded:JString){
    let Ok(encoded)=env.get_string(&encoded)else{return};
    let mut options=tja_skin::play_options::PlayOptions::new(false);
    if !options.restore(&String::from(encoded)){return;}
    with_select_handle(handle,|session|session.configure_play_options(&options));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeMenuAudioOwner(_env:JNIEnv,_class:JClass)->jlong {
    crate::menu_audio::owner()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectCancelSearch(_env:JNIEnv,_class:JClass,handle:jlong)->jboolean {
    with_select_handle(handle,|session|session.cancel_search()).unwrap_or(false) as jboolean
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectTextSearchFolder(_env:JNIEnv,_class:JClass,handle:jlong)->jboolean {
    with_select_handle(handle,|session|session.text_search_folder()).unwrap_or(false) as jboolean
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectTextSearch(mut env:JNIEnv,_class:JClass,handle:jlong,query:JString,field:jint){
    if let Ok(query)=env.get_string(&query){with_select_handle(handle,|session|session.set_text_search(&String::from(query),field.max(0) as usize));}
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInvalidateSongLoading(_env:JNIEnv,_class:JClass) {
    *SONG_LOADING_SKIN.lock().unwrap_or_else(|e|e.into_inner())=None;
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTrainingCommand(
    _env: JNIEnv, _class: JClass, _handle: jlong, command: jint, value: jdouble,
) { clear_pending_input_events(); with_session(|s|s.training_command(command,value)); }
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSongBaseBpm(
    _env: JNIEnv, _class: JClass, _handle: jlong,
) -> jdouble { with_session(|s|s.base_bpm()).unwrap_or(0.0) }

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTrainingState(
    env: JNIEnv, _class: JClass, _handle: jlong,
) -> jni::sys::jstring {
    let text=with_session(|s|s.training_state()).unwrap_or_else(||"{}".into());
    env.new_string(text).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTrainingSkinConfig(
    mut env: JNIEnv, _class: JClass, directory: JString,
) -> jni::sys::jstring {
    let text = (|| {
        let dir=String::from(env.get_string(&directory).ok()?);
        let config=tja_skin::config::SkinConfig::load(std::path::Path::new(&dir)).ok()?;
        let keys=["Resolution","Game_Training_DownBG","Game_Training_BigTaiko","Game_Training_Speed_Measure",
            "Game_Training_ScrollTime","Game_Training_ProgressBar_XY","Game_Training_GoGoPoint_Y","Game_Training_JumpPoint_Y",
            "Game_Training_MaxMeasureCount_XY","Game_Training_CurrentMeasureCount_XY","Game_Training_SpeedDisplay_XY",
            "Game_Training_SmallNumber_Width","Game_Training_BigNumber_Width",
            "Game_MusicName_X","Game_MusicName_Y","Game_MusicName_MaxWidth","Game_MusicName_FontSize","Game_Lane_Y"];
        let values: serde_json::Map<String,serde_json::Value>=keys.into_iter().filter_map(|k|config.get(k).map(|v|(k.to_owned(),serde_json::json!(v)))).collect();
        Some(serde_json::Value::Object(values).to_string())
    })().unwrap_or_else(||"{}".into());
    env.new_string(text).map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}
