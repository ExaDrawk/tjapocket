//! JNI entry points for the Android shell (NativeBridge.kt). One session at
//! a time — the slice is single-player. Handles are opaque (always 1); the
//! Mutex is taken only from Kotlin's audio and render threads.

use std::sync::Mutex;

use jni::objects::{JByteArray, JClass, JIntArray, JLongArray, JShortArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::JNIEnv;
use tja_input::InputKind;

use crate::session::Session;

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn with_session<R>(f: impl FnOnce(&mut Session) -> R) -> R {
    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    let session = guard.as_mut().expect("session not created");
    f(session)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCreateSession(
    mut env: JNIEnv,
    _class: JClass,
    chart: JString,
    layout_ini: JString,
    bgm: JByteArray,
    don: JByteArray,
    kat: JByteArray,
    skin_dir: JString,
    auto_play: jboolean,
    lead_in_ms: jdouble,
) -> jlong {
    let chart: String = match env.get_string(&chart) {
        Ok(s) => s.into(),
        Err(_) => return 0,
    };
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

    let bgm = if bgm_bytes.is_empty() { None } else { tja_audio::decode_audio(&bgm_bytes).ok() };
    let se_don = if don_bytes.is_empty() { None } else { tja_audio::decode_audio(&don_bytes).ok() };
    let se_kat = if kat_bytes.is_empty() { None } else { tja_audio::decode_audio(&kat_bytes).ok() };

    match Session::new_with_skin(
        &chart,
        &layout,
        bgm,
        se_don,
        se_kat,
        lead_in_ms,
        skin.as_deref().map(std::path::Path::new),
        auto_play != 0,
    ) {
        Ok(session) => {
            *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            1
        }
        Err(_) => 0,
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
    let mut buf = vec![0i16; len];
    with_session(|session| session.fill(&mut buf));
    let written = buf.len() as jint;
    if _env.set_short_array_region(&out, 0, &buf).is_err() {
        return 0;
    }
    written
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
    let judge = with_session(|session| session.tap(don != 0));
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
    let kind = if don != 0 { InputKind::DonLeft } else { InputKind::KaLeft };
    let judge = with_session(|session| session.input_event_at_millis(kind, event_time_ms as u64));
    match judge {
        Some(tja_core::Judge::Perfect) => 2,
        Some(tja_core::Judge::Good) => 1,
        Some(tja_core::Judge::Bad) => 0,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeNowMs(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jdouble {
    with_session(|session| session.now_ms())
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
    let mut buf = vec![0u32; len];
    with_session(|session| session.render(&mut buf, width as usize, height as usize));
    // SAF: u32 and i32 have identical layout; reinterpret for the JNI copy.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) {
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Diagnostics for the slice: [len, bg_count, frame_counter, played_ms_bits].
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
        let mut probe = vec![7u32; 100 * 100];
        session.render(&mut probe, 100, 100);
        diag[0] = probe.len() as i32;
        diag[1] = probe.iter().filter(|&&p| p == 0xFF20_18_18).count() as i32;
        diag[2] = session.now_ms() as i32;
        diag[3] = session.score() as i32;
        diag[4] = session.skin_loaded() as i32;
    });
    if len >= 5 {
        let _ = env.set_int_array_region(&out, 0, &diag);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSkinError<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> JString<'local> {
    let text = with_session(|session| session.skin_error()).unwrap_or_default();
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
    with_session(|session| session.end_seen()) as u8
}

// ---- song select session ----

use crate::select_session::SelectSession;

static SELECT: Mutex<Option<SelectSession>> = Mutex::new(None);

fn with_select<R>(f: impl FnOnce(&mut SelectSession) -> R) -> R {
    let mut guard = SELECT.lock().unwrap_or_else(|e| e.into_inner());
    let session = guard.as_mut().expect("select session not created");
    f(session)
}

/// Entries are "\n"-separated lines of "title<TAB>genre<TAB>level<TAB>course_index<TAB>course<TAB>path".
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCreateSelect(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    entries: JString,
) -> jlong {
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
        list.push((title, genre, level, course_index, course, path));
    }
    let path = std::path::PathBuf::from(&skin);
    *SELECT.lock().unwrap_or_else(|e| e.into_inner()) = Some(SelectSession::new(&path, list));
    1
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectRender(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    pixels: JIntArray,
    width: jint,
    height: jint,
    now_ms: jdouble,
) {
    let len = match env.get_array_length(&pixels) {
        Ok(l) => l as usize,
        Err(_) => return,
    };
    let mut buf = vec![0u32; len];
    with_select(|session| session.render(&mut buf, width as usize, height as usize, now_ms));
    // SAF: u32/i32 share layout; reinterpret for the JNI bulk copy.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectMove(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    delta: jint,
) {
    with_select(|session| session.move_cursor(delta));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDecide<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> JString<'local> {
    let path = with_select(|session| session.decide()).unwrap_or_default();
    match env.new_string(&path) {
        Ok(s) => s,
        Err(_) => match env.new_string("") {
            Ok(s) => s,
            Err(_) => return JString::default(),
        },
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDestroy(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) {
    *SELECT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
