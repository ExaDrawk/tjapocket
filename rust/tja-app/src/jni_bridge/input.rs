use super::*;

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
    let written = with_dispatched_input(|session| session.fill(&mut scratch[..len])).unwrap_or(0);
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
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetPreviousDanStatus(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    status: jint,
) {
    let status = match status {
        1 => Some(tja_core::DanExamStatus::Failure),
        2 => Some(tja_core::DanExamStatus::Success),
        3 => Some(tja_core::DanExamStatus::BetterSuccess),
        _ => None,
    };
    with_session(|session| session.set_previous_dan_status(status));
}

/// Load the dan best/grade records (and the legacy `dan-best` map) once.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInitializeDanBest(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
    legacy: JString,
) {
    let path: String = match env.get_string(&path) {
        Ok(value) => value.into(),
        Err(_) => return,
    };
    let legacy: String = env.get_string(&legacy).map(Into::into).unwrap_or_default();
    tja_skin::dan_result::initialize_dan_best(Some(std::path::Path::new(&path)), &legacy);
}

/// The dan chart whose result is about to be shown (`info.Title` key).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetDanChart(
    mut env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    chart: JString,
) {
    let chart: String = match env.get_string(&chart) {
        Ok(value) => value.into(),
        Err(_) => return,
    };
    tja_skin::dan_result::set_current_dan_chart(&chart);
}

/// `DBSaves.RegisterPlay` and `CStageResult`'s dan grade for the result:
/// records the best play when saved, upgrades the dan grade/nameplate when
/// graded, and returns what changed as JSON:
/// `{"dan":"初段","change":2,"saved":1,"status":3}`.
/// Whether the regular result is shown by the Lua `results_regular` (see `nativeLuaResultSnapshot`).
/// On: `LuaResultScreen` hosts the `Graphics/6_Result` background module too (CStageResult.cs:790-792), and a
/// skin without the activity falls back to the Rust result.
const REGULAR_LUA_RESULT_HOSTED: bool = true;

/// The dan record commit of the play that just ended (`nativeRecordDanBest`), for the Lua result screen's snapshot
/// (`nativeLuaResultSnapshot`), which takes it.
static LAST_DAN_COMMIT: Mutex<Option<tja_skin::dan_result::DanBestCommit>> = Mutex::new(None);

/// Snapshot of the play that just ended for the Lua result screen (`lua_result.rs`): the result, the title and
/// subtitle, the save state and the dan record. 0 when there is no play, or the course has no Lua result yet.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaResultSnapshot(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    course: jint,
    auto_play: jboolean,
) -> jlong {
    let Some((play, (title, subtitle, _))) =
        with_session(|session| (session.result(), session.game_panel_data(0, 0)))
    else {
        return 0;
    };
    if course == 5 {
        let saved = tja_skin::dan_result::dan_play_saved();
        let commit = LAST_DAN_COMMIT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let host = crate::lua_result::dan_host(&title, &subtitle, saved, commit.as_ref());
        return crate::jni_lua_result::store_snapshot(play, host, crate::lua_result::RESULTS_DAN);
    }
    // The regular courses (Easy..Edit). A play on auto is not saved (`IsScoreValid`), and the best before this play
    // was taken by `nativeRecordGameResult` (`bestBefore`, CStageResult.cs:139).
    // Off until the 6_Result background (a Lua background module, CStageResult.cs:790-792) is hosted: without it the
    // Lua regular result would lose its background and show a visible difference from the Rust result.
    if REGULAR_LUA_RESULT_HOSTED && (0..=4).contains(&course) {
        let previous_best = PREVIOUS_REGULAR_BEST
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .flatten();
        let host = crate::lua_result::ResultHost {
            title,
            subtitle,
            saved: auto_play == 0,
            previous_best_score: previous_best.unwrap_or(0),
            ..Default::default()
        };
        return crate::jni_lua_result::store_snapshot(
            play,
            host,
            crate::lua_result::RESULTS_REGULAR,
        );
    }
    0
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRecordDanBest(
    mut env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    chart: JString,
) -> jstring {
    let chart: String = match env.get_string(&chart) {
        Ok(value) => value.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    // a built dan keeps no dan record (DBSaves.cs:458-459, RegisterPlay returns before the dan results)
    if !tja_core::dan_builder::records_plays(&chart) {
        return std::ptr::null_mut();
    }
    let Some((result, title, previous)) = with_session(|session| {
        (
            session.result(),
            session.game_panel_data(0, 0).0,
            session.previous_dan_status(),
        )
    }) else {
        return std::ptr::null_mut();
    };
    let saved = tja_skin::dan_result::dan_play_saved();
    let graded = tja_skin::dan_result::dan_play_graded();
    // A save from before the dan records existed only kept the pass status;
    // seed the grade so the first result can still be "new/better".
    if graded {
        if let Some(status) = previous {
            let gold = status == tja_core::DanExamStatus::BetterSuccess;
            if status != tja_core::DanExamStatus::Failure {
                tja_skin::dan_result::seed_dan_grade(&title, gold);
            }
        }
    }
    let commit = tja_skin::dan_result::record_dan_best(&chart, &title, &result, saved, graded);
    let status = match result.dan_overall_status {
        Some(tja_core::DanExamStatus::Failure) => 1,
        Some(tja_core::DanExamStatus::Success) => 2,
        Some(tja_core::DanExamStatus::BetterSuccess) => 3,
        None => 0,
    };
    let payload = serde_json::json!({
        "dan": commit.nameplate_dan.clone().unwrap_or_default(),
        "change": commit.grade_change,
        // `RegisterPlay`: only a saved play updates the stored best/status.
        "saved": saved,
        "status": status,
        "score": result.score,
    });
    // the result screen (`nativeLuaResultSnapshot`) reads the commit of this play
    *LAST_DAN_COMMIT.lock().unwrap_or_else(|e| e.into_inner()) = Some(commit);
    env.new_string(payload.to_string())
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDanExamInfo(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jstring {
    let info = with_session(|session| session.dan_exam_info()).unwrap_or_default();
    env.new_string(info)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInputScheduleCount(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jint {
    with_session(|session| session.input_schedule().len() as jint).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInputSchedule(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JFloatArray,
) -> jint {
    let len = match env.get_array_length(&out) {
        Ok(l) => l as usize,
        Err(_) => return 0,
    };
    let schedule = with_session(|session| session.input_schedule()).unwrap_or_default();
    let count = (len / 2).min(schedule.len());
    let mut values = Vec::with_capacity(count * 2);
    for (time, kind) in schedule.iter().take(count) {
        values.push(*time as f32);
        values.push(*kind as f32);
    }
    if env.set_float_array_region(&out, 0, &values).is_err() {
        return 0;
    }
    count as jint
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeTapAtSongTime(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    kind_code: jint,
    song_time_ms: jlong,
) -> jint {
    if song_time_ms < 0 {
        return -1;
    }
    let kind = match kind_code {
        0 => InputKind::DonLeft,
        1 => InputKind::DonRight,
        2 => InputKind::KaLeft,
        3 => InputKind::KaRight,
        _ => return -1,
    };
    let judge = with_session(|session| session.tap_at_song_ms(song_time_ms as f64, kind)).flatten();
    match judge {
        Some(tja_core::Judge::Perfect) => 2,
        Some(tja_core::Judge::Good) => 1,
        Some(tja_core::Judge::Bad) => 0,
        None => -1,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeInputDispatched(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    through_nanos: jlong,
    sampled_nanos: jlong,
    played_frames: jlong,
) {
    if through_nanos < 0 || sampled_nanos < through_nanos || played_frames < 0 {
        return;
    }
    pending_input_events()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(InputDelivery::Dispatched {
            through_ns: through_nanos as u64,
            sampled_ns: sampled_nanos as u64,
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
