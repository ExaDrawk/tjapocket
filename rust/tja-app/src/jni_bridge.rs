//! JNI entry points for the Android shell (NativeBridge.kt). One session at
//! a time — the slice is single-player. Selection handles are generation-checked; the
//! Mutex is taken only from Kotlin's audio and render threads.

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::Mutex;
use std::time::Instant;

use jni::objects::{
    JByteArray, JClass, JFloatArray, JIntArray, JLongArray, JObject, JShortArray, JString,
};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong, jobjectArray};
use jni::JNIEnv;
use tja_input::InputKind;

use crate::session::{GameplayRenderer, LaneRenderer, Session};

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
// Skin rasterization is kept outside the gameplay mutex. The session prepares
// an owned snapshot while these independent renderers draw the base and lane
// layers concurrently.
static GAMEPLAY_RENDERER: Mutex<Option<GameplayRenderer>> = Mutex::new(None);
static LANE_RENDERER: Mutex<Option<LaneRenderer>> = Mutex::new(None);
// JNI arrays are fixed-size for the lifetime of each Android activity. Keep
// the native staging buffers alive between callbacks so the audio/render
// threads do not allocate on every pump.
static PCM_SCRATCH: Mutex<Vec<i16>> = Mutex::new(Vec::new());
static PIXEL_SCRATCH: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static NOTE_SPRITE_SCRATCH: Mutex<Vec<f32>> = Mutex::new(Vec::new());

#[inline(always)]
fn argb_to_android_rgba(pixel: u32) -> u32 {
    // Rust's frame buffer stores 0xAARRGGBB. AndroidBitmap's RGBA_8888
    // address order is R,G,B,A, which is 0xAABBGGRR on little-endian ARM.
    (pixel & 0xFF00_FF00) | ((pixel & 0x0000_00FF) << 16) | ((pixel & 0x00FF_0000) >> 16)
}

#[cfg(target_arch = "aarch64")]
#[inline]
fn convert_argb_slice(pixels: &mut [u32], premultiply: bool) {
    use std::arch::aarch64::{
        vandq_u32, vceqq_u32, vdupq_n_u32, vld1q_u32, vld1q_u8, vmaxvq_u32, vminvq_u32, vorrq_u32,
        vqtbl1q_u8, vreinterpretq_u8_u32, vshrq_n_u32, vst1q_u8,
    };

    // A lane bitmap is CPU-written ARGB in little-endian memory ([B,G,R,A]);
    // AndroidBitmap RGBA_8888 needs [R,G,B,A]. A single NEON byte-table
    // shuffle swaps red/blue without per-pixel scalar shifts and branches.
    const SWAP_RED_BLUE: [u8; 16] = [2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15];
    let indices = unsafe { vld1q_u8(SWAP_RED_BLUE.as_ptr()) };
    let mut offset = 0usize;
    while offset + 4 <= pixels.len() {
        let source_words = unsafe { vld1q_u32(pixels.as_ptr().add(offset)) };
        if unsafe { vmaxvq_u32(source_words) } != 0 {
            let alpha = unsafe { vshrq_n_u32::<24>(source_words) };
            if !premultiply || unsafe { vminvq_u32(alpha) } == 255 {
                let source = unsafe { vreinterpretq_u8_u32(source_words) };
                let converted = unsafe { vqtbl1q_u8(source, indices) };
                unsafe { vst1q_u8(pixels.as_mut_ptr().add(offset).cast(), converted) };
                offset += 4;
                continue;
            }
            let opaque = unsafe { vceqq_u32(alpha, vdupq_n_u32(255)) };
            let binary_alpha = unsafe { vorrq_u32(opaque, vceqq_u32(alpha, vdupq_n_u32(0))) };
            if !premultiply || unsafe { vminvq_u32(binary_alpha) } == u32::MAX {
                let words = if premultiply {
                    unsafe { vandq_u32(source_words, opaque) }
                } else {
                    source_words
                };
                let source = unsafe { vreinterpretq_u8_u32(words) };
                let converted = unsafe { vqtbl1q_u8(source, indices) };
                unsafe { vst1q_u8(pixels.as_mut_ptr().add(offset).cast(), converted) };
            } else {
                for pixel in &mut pixels[offset..offset + 4] {
                    *pixel = argb_to_android_rgba(tja_render::premultiply_argb(*pixel));
                }
            }
        }
        offset += 4;
    }
    for pixel in &mut pixels[offset..] {
        *pixel = argb_to_android_rgba(if premultiply {
            tja_render::premultiply_argb(*pixel)
        } else {
            *pixel
        });
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
fn convert_argb_slice(pixels: &mut [u32], premultiply: bool) {
    for pixel in pixels {
        *pixel = argb_to_android_rgba(if premultiply {
            tja_render::premultiply_argb(*pixel)
        } else {
            *pixel
        });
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

    let bgm = if bgm_bytes.is_empty() {
        None
    } else {
        decode_audio_for_android(&bgm_bytes, "bgm")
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

    match Session::new_with_skin_course(
        &chart,
        &layout,
        bgm,
        se_don,
        se_kat,
        lead_in_ms,
        skin.as_deref().map(std::path::Path::new),
        auto_play != 0,
        (course_index >= 0).then_some(course_index),
    ) {
        Ok(session) => {
            let skin_path = skin.as_deref().map(std::path::Path::new);
            *GAMEPLAY_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(GameplayRenderer::new(skin_path));
            *LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(LaneRenderer::new(skin_path));
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            1
        }
        Err(_) => 0,
    }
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
    let written = with_session(|session| session.fill(&mut scratch[..len])).unwrap_or(0);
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
    with_session(|session| session.report_played(played_frames as u64));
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
    let judge = with_session(|session| {
        session.input_event_at_nanos_with_audio_head(
            kind,
            event_time_nanos as u64,
            sampled_at_nanos as u64,
            played_frames as u64,
        )
    })
    .flatten();
    match judge {
        Some(tja_core::Judge::Perfect) => 2,
        Some(tja_core::Judge::Good) => 1,
        Some(tja_core::Judge::Bad) => 0,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeResetInputTimeline(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) {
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
        let mut scratch = NOTE_SPRITE_SCRATCH
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if scratch.len() < sprite_capacity {
            scratch.resize(sprite_capacity, 0.0);
        }
        let collected = match try_with_session(|session| {
            let snapshot = session.render_snapshot(logical_width as usize, logical_height as usize);
            session.write_hardware_sprites(
                &snapshot,
                &mut scratch[..sprite_capacity],
                include_background_sprites != 0,
            )
        }) {
            Ok(collected) => collected,
            Err(()) => {
                // If the realtime audio pump owns Session, keep drawing the last
                // sprite command set rather than blocking the display callback.
                return -2;
            }
        };
        let Some(count) = collected.flatten() else {
            return -1;
        };
        let float_count = count * crate::session::NOTE_SPRITE_STRIDE;
        if float_count > 0
            && env
                .set_float_array_region(&mut note_sprites, 0, &scratch[..float_count])
                .is_err()
        {
            return -1;
        }
        return count as jint;
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            env,
            note_sprites,
            logical_width,
            logical_height,
            include_background_sprites,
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
        return render_android_bitmap(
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
        );
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, bitmap, width, height);
        0
    }
}

/// Render only the retained gameplay foreground into a transparent bitmap.
/// The Android shell places this media-overlay surface above the independently
/// animated Script.lua background and below the live lane surface.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderStaticBitmap(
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
        return render_android_bitmap(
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
                    renderer.render_static_foreground(pixels, width, height, &snapshot);
                } else {
                    pixels.fill(0);
                }
            },
        );
    }

    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, bitmap, width, height);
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
                .unwrap_or_else(|_| jni::objects::JObject::null().into()),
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
    cleared: jboolean,
    auto_play: jboolean,
) -> jlong {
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
            cleared != 0,
            auto_play != 0,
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
        return render_android_bitmap(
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
        );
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
        return render_android_bitmap(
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
        );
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
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        let raw_env = env.get_native_interface();
        let raw_bitmap = bitmap.as_raw();
        return render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                let snapshot = with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                });
                let Some(snapshot) = snapshot else {
                    pixels.fill(0);
                    return;
                };
                if let Some(renderer) = GAMEPLAY_RENDERER
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                {
                    renderer.render_background(pixels, width, height, origin_y as f32, &snapshot);
                } else {
                    pixels.fill(0);
                }
            },
        );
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
        return render_android_bitmap(
            raw_env,
            raw_bitmap,
            width,
            height,
            |pixels, width, height| {
                let snapshot = with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                });
                let Some(snapshot) = snapshot else {
                    pixels.fill(0);
                    return;
                };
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
        let rendered = render_android_bitmap_with_timings(
            raw_env,
            raw_bitmap,
            width,
            height,
            Some(&mut bitmap_times),
            |pixels, width, height| {
                let snapshot_start = Instant::now();
                let Some((snapshot, draw_count)) = with_session(|session| {
                    let snapshot =
                        session.render_snapshot(logical_width as usize, logical_height as usize);
                    let count = session.write_hardware_sprites(
                        &snapshot,
                        &mut scratch[..sprite_capacity],
                        false,
                    );
                    (snapshot, count)
                }) else {
                    pixels.fill(0);
                    return;
                };
                stage_times[0] = snapshot_start.elapsed().as_nanos().min(i64::MAX as u128) as i64;
                let mut lane_renderer = LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner());
                let Some(renderer) = lane_renderer.as_mut() else {
                    pixels.fill(0);
                    return;
                };
                let draw_start = Instant::now();
                if let Some(count) = draw_count {
                    let mut render_parts = [0u64; 6];
                    renderer.render_with_hardware_sprites(
                        pixels,
                        width,
                        height,
                        origin_y as f32,
                        &snapshot,
                        &mut render_parts,
                    );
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
        return sprite_count as jint;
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
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *GAMEPLAY_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LANE_RENDERER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Diagnostics for the slice: [combo-assets, reserved, played_ms, score, skin].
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
        Err(_) => match env.new_string("") {
            Ok(s) => s,
            Err(_) => return JString::default(),
        },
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
        Err(_) => match env.new_string("") {
            Ok(s) => s,
            Err(_) => return JString::default(),
        },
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
    format_scan_issue_summary, SelectEntry, SelectSession, SelectSessionSlot,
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
            title,
            genre,
            level,
            course_index,
            course,
            path,
            audio,
            subtitle,
            levels,
            bpm,
            maker,
        });
    }
    let path = std::path::PathBuf::from(&skin);
    let session = SelectSession::new(&path, list);
    let handle = SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .install(session);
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
        .filter_map(|record| {
            let course = record
                .courses
                .iter()
                .find(|course| course.index == 1)
                .or_else(|| {
                    record
                        .courses
                        .iter()
                        .min_by_key(|course| (course.index - 1).abs())
                })?;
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
            let mut levels = [-1; 5];
            for summary in &record.courses {
                if (0..5).contains(&summary.index) {
                    levels[summary.index as usize] = summary.level;
                }
            }
            Some(SelectEntry {
                title: record.title,
                genre: record.genre,
                level: course.level,
                course_index: course.index,
                course: label.to_string(),
                path: record.path.to_string_lossy().into_owned(),
                audio: record.wave.map(|path| path.to_string_lossy().into_owned()),
                subtitle: record.subtitle,
                levels,
                bpm: record.bpm,
                maker: record.maker,
            })
        })
        .collect();
    let path = std::path::PathBuf::from(&skin);
    let session = SelectSession::new_with_boxes(&path, entries, folders);
    SELECT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .install(session)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeExtractSongZip(
    mut env: JNIEnv,
    _class: JClass,
    archive_path: JString,
    destination: JString,
) -> jint {
    let archive_path: String = match env.get_string(&archive_path) {
        Ok(value) => value.into(),
        Err(_) => return -1,
    };
    let destination: String = match env.get_string(&destination) {
        Ok(value) => value.into(),
        Err(_) => return -1,
    };
    tja_library::extract_zip_safely(
        std::path::Path::new(&archive_path),
        std::path::Path::new(&destination),
        tja_library::ZipLimits::default(),
    )
    .map(|count| count.min(jint::MAX as usize) as jint)
    .unwrap_or(-1)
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
        return render_android_bitmap(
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
        );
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
    with_select_handle(handle, |session| session.move_cursor(delta));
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
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDecide<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let path = with_select_handle(handle, |session| session.decide())
        .flatten()
        .unwrap_or_default();
    match env.new_string(&path) {
        Ok(s) => s,
        Err(_) => match env.new_string("") {
            Ok(s) => s,
            Err(_) => return JString::default(),
        },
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
        with_difficulty(|session| session.resolution())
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
        Err(_) => match env.new_string("") {
            Ok(s) => s,
            Err(_) => return JString::default(),
        },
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
}

// ---- difficulty selection session ----

static DIFFICULTY: Mutex<Option<DifficultySession>> = Mutex::new(None);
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

fn with_difficulty<R>(f: impl FnOnce(&mut DifficultySession) -> R) -> Option<R> {
    let mut guard = DIFFICULTY.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_mut().map(f)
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
    let mut session = DifficultySession::new_with_genre(
        std::path::Path::new(&skin),
        song.title,
        song.subtitle,
        &entries,
        song.genre.as_deref().unwrap_or_default(),
    );
    if let Some(save) = LAST_SAVE_PATH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        let store = score_save_for(std::path::Path::new(&save));
        session.attach_save(store, &chart_path);
    }
    *DIFFICULTY.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
    1
}

/// Star level of `course` in the loaded difficulty session (-1 when absent).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyCourseLevel<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
    course: jint,
) -> jint {
    with_difficulty(|session| session.course_level(course)).unwrap_or(-1)
}

/// `title<TAB>subtitle` of the loaded chart, for the song-loading transition.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultySongMeta<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> JString<'local> {
    let meta = with_difficulty(|session| {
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
                    .unwrap_or_else(|_| jni::objects::JObject::null().into()),
            ),
        },
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyRender(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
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
    with_difficulty(|session| {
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
    _handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
    transition_elapsed_ms: jdouble,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        return render_android_bitmap(
            env.get_native_interface(),
            bitmap.as_raw(),
            width,
            height,
            |pixels, width, height| {
                with_difficulty(|session| {
                    session.render(pixels, width, height, transition_elapsed_ms)
                });
            },
        );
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
    _handle: jlong,
    delta: jint,
    transition_elapsed_ms: jdouble,
) {
    with_difficulty(|session| session.move_cursor(delta, transition_elapsed_ms));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyDecide(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    transition_elapsed_ms: jdouble,
) -> jint {
    with_difficulty(|session| session.begin_decision(transition_elapsed_ms))
        .flatten()
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultySetMenuLoopOffset(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    elapsed_ms: jdouble,
) {
    with_difficulty(|session| session.set_menu_loop_offset(elapsed_ms));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyAttachSelect(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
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
    with_difficulty(|session| session.attach_select_stage(select, epoch_ms)).unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyDestroy(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) {
    *DIFFICULTY.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::convert_argb_slice;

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
}
