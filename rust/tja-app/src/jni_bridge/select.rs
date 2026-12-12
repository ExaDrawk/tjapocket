use super::*;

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
            level_decimal: None,
            // The legacy TSV API supplies only a constant BPM. The library
            // scan below carries the full base/min/max metadata.
            bpms: [bpm; 3],
            rank_ceilings: [0; 5],
            maker,
            dan_songs: Vec::new(),
            dan_tick: 0,
            dan_tick_color: Default::default(),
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
                        audio: if course.is_dan {
                            match course.dan_songs.first().map(|song| song.file_name.trim()) {
                                Some(name) if !name.is_empty() => tja_library::resolve_audio(
                                    std::path::Path::new(&root),
                                    record
                                        .path
                                        .parent()
                                        .unwrap_or_else(|| std::path::Path::new(".")),
                                    name,
                                ),
                                _ => record.wave.clone(),
                            }
                        } else {
                            record.wave.clone()
                        }
                        .map(|path| path.to_string_lossy().into_owned()),
                        preimage: record
                            .preimage
                            .as_ref()
                            .map(|path| path.to_string_lossy().into_owned()),
                        subtitle: record.subtitle.clone(),
                        levels,
                        level_decimal: course.level_decimal,
                        bpms: record.bpms,
                        rank_ceilings,
                        maker: record.maker.clone(),
                        dan_songs: course.dan_songs.clone(),
                        dan_tick: course.dan_tick,
                        dan_tick_color: course.dan_tick_color,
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
    crate::android_pixels::straight_words(buf);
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
            // OpenTaiko's song select plays Skip.ogg on every cursor step (navigation.lua doMove), so
            // the single step and the longer jumps share it: code 12 = effect 8 (Skip).
            menu.event(12);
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
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanChallengeButtons(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out: JFloatArray,
) -> jint {
    let Some(buttons) =
        with_select_handle(handle, |session| session.dan_challenge_buttons()).flatten()
    else {
        return 0;
    };
    if env.set_float_array_region(&out, 0, &buttons).is_err() {
        return 0;
    }
    (buttons.len() / 4) as jint
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetDanChallenge(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    choice: jint,
) {
    with_select_handle(handle, |session| {
        session.set_dan_challenge(usize::try_from(choice).ok())
    });
}

/// Debug builds: hold the dan stage clock at `scene_ms` (ms since the stage
/// was entered) and the confirm scroll at `confirm_ms` (ms since it opened).
/// Negative values restore the live clock.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetDebugClock(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    scene_ms: jdouble,
    confirm_ms: jdouble,
) {
    with_select_handle(handle, |session| {
        session.set_debug_scene_ms((scene_ms >= 0.0).then_some(scene_ms));
        session.set_debug_confirm_ms((confirm_ms >= 0.0).then_some(confirm_ms));
    });
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanMenuActive(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.dan_menu_active()).unwrap_or(false) as jboolean
}

/// Script.lua `decide()` on the boards: returns 1 when the Exit board was chosen.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanMenuDecide(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    let exit = with_select_handle(handle, |session| session.dan_menu_decide()).unwrap_or(false);
    if exit {
        notify_select_view_changed(handle);
    }
    exit as jint
}

/// standard_dan.lua `_handle_cancel`: returns 1 when the caller should leave the dan mode.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanCancel(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    with_select_handle(handle, |session| session.dan_cancel())
        .is_some_and(|back| back == crate::select_session::DanBack::Leave) as jint
}

/// The confirm scroll takes input only once it has unrolled (standard_dan.lua:587-594).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanConfirmReady(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.dan_confirm_ready()).unwrap_or(false) as jboolean
}

/// The dan stage's queued SHARED sound (Move/Decide/Cancel), -1 when none.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanTakeSound(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    with_select_handle(handle, |session| session.take_dan_sound()).unwrap_or(-1)
}

/// The selected node as a restore key (`s:path\ncourse` / `b:path`), empty when none.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSelectedKey<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> JString<'local> {
    let key = with_select_handle(handle, |session| session.selected_key())
        .flatten()
        .unwrap_or_default();
    env.new_string(key).unwrap_or_default()
}

/// Put the cursor back on a key saved by [`nativeSelectSelectedKey`].
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSelectKey(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    key: JString,
) -> jboolean {
    let Ok(key) = env.get_string(&key) else {
        return false as jboolean;
    };
    let key: String = key.into();
    with_select_handle(handle, |session| session.select_key(&key)).unwrap_or(false) as jboolean
}

/// Whether the dan stage is showing the list (the Activity saves this with its instance state).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanListActive(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.dan_list_active()).unwrap_or(false) as jboolean
}

/// `standard_dan.enter(CB, true)`: the list at the current cursor, with its bar entrance.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanEnterList(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.dan_enter_list()).unwrap_or(false) as jboolean
}

/// Returning from a played dan: Script.lua `activate` re-enters the list (standard_dan.lua:308-323).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectDanReturnFromPlay(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jboolean {
    with_select_handle(handle, |session| session.dan_return_from_play()).unwrap_or(false)
        as jboolean
}

/// The player's layout ini, for the dan speed notice's `user_playback_rate`.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSelectSetPlayLayout(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    layout: JString,
) {
    let Ok(layout) = env.get_string(&layout) else {
        return;
    };
    let layout: String = layout.into();
    with_select_handle(handle, |session| session.configure_play_layout(&layout));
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
    if with_select_handle(handle, |session| session.search_active()).unwrap_or(false) {
        crate::menu_audio::event(handle, 6);
        return env
            .new_string("")
            .unwrap_or_else(|_| JString::from(JObject::null()));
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

/// A hardware key went down or up, by SlimDX key name, for every Lua screen's `INPUT`.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeLuaKey(
    mut env: JNIEnv,
    _class: JClass,
    name: JString,
    down: jboolean,
) {
    let Ok(name) = env.get_string(&name) else {
        return;
    };
    let name = String::from(name);
    tja_lua::api::input::keyboard_key(&name, down != 0);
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
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    music: jfloat,
    effects: jfloat,
    voice: jboolean,
) {
    if let Some(menu) = crate::menu_audio::get(handle) {
        menu.lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings(music, effects, voice != 0);
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePlayerVolumes(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    music: jfloat,
    effects: jfloat,
    voice: jboolean,
) {
    with_session(|session| session.set_player_volumes(music, effects, voice != 0));
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeApplyPlayerSettings(
    mut env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    layout: JString,
) {
    let Ok(layout) = env.get_string(&layout) else {
        return;
    };
    let layout = String::from(layout);
    with_session(|session| session.apply_player_settings(&layout));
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
