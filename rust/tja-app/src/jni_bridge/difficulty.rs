use super::*;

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
    let base_bpm = song.courses.first().map_or(0.0, |course| course.bpm);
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
    DIFFICULTY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .install(session)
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
    crate::android_pixels::straight_words(&mut scratch[..]);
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
    with_difficulty(handle, |session| {
        session.begin_decision(transition_elapsed_ms)
    })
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
    record
        .map(|b| {
            if b.bar_color != 0xffff_ffff {
                b.bar_color
            } else {
                b.background_color
            }
        })
        .filter(|c| *c != 0xffff_ffff)
        .unwrap_or_else(|| tja_skin::genre_panel_color(genre))
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeFolderBoxes(
    mut env: JNIEnv,
    _class: JClass,
    root: JString,
) -> jstring {
    let root: String = match env.get_string(&root) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let mut boxes = Vec::new();
    let mut failures = Vec::new();
    let thread = env
        .call_static_method(
            "java/lang/Thread",
            "currentThread",
            "()Ljava/lang/Thread;",
            &[],
        )
        .and_then(|value| value.l())
        .ok();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for (index, entry) in entries.flatten().take(50_000).enumerate() {
            if index % 64 == 0
                && thread.as_ref().is_some_and(|thread| {
                    env.call_method(thread, "isInterrupted", "()Z", &[])
                        .and_then(|value| value.z())
                        .unwrap_or(false)
                })
            {
                break;
            }
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Some(definition) = tja_library::box_definition(&entry.path()) else {
                continue;
            };
            match tja_library::parse_box_def(&definition) {
                Ok(record)=>boxes.push(serde_json::json!({"path":record.path,"title":record.title,"genre":record.genre,"color":library_box_color(&record.genre,Some(&record))})),
                Err(reason)=>failures.push(serde_json::json!({"path":definition,"reason":reason})),
            }
        }
    }
    env.new_string(serde_json::json!({"boxes":boxes,"failures":failures}).to_string())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSongLibrary(
    mut env: JNIEnv,
    _class: JClass,
    root: JString,
) -> jstring {
    let root: String = match env.get_string(&root) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let report = tja_library::SongIndex::scan(std::path::Path::new(&root));
    let indices = report
        .boxes
        .iter()
        .enumerate()
        .map(|(i, b)| (b.path.clone(), i))
        .collect();
    let parent = |path: &std::path::Path| {
        crate::select_session::nearest_box_index(path, &indices)
            .map(|i| report.boxes[i].path.to_string_lossy().into_owned())
    };
    let color = |genre: &str, index: Option<usize>| {
        library_box_color(genre, index.map(|i| &report.boxes[i]))
    };
    let json = serde_json::json!({
        "boxes":report.boxes.iter().enumerate().map(|(i,b)|serde_json::json!({"path":b.path,"title":b.title,"genre":b.genre,"color":color(&b.genre,Some(i)),"parent":b.path.parent().and_then(parent)})).collect::<Vec<_>>(),
        "songs":report.records.iter().filter(|r|!r.courses.is_empty()).map(|r| {
            let box_index=r.path.parent().and_then(|path|crate::select_session::nearest_box_index(path,&indices));
            let (genre,panel_genre)=tja_library::resolve_song_genres(&r.genre,box_index.map(|i|report.boxes[i].genre.as_str()));
            serde_json::json!({"path":r.path,"title":r.title,"genre":genre,"color":color(genre,box_index),"panelGenre":panel_genre,"chartGenre":r.genre,"box":r.path.parent().and_then(parent),"courses":r.courses.iter().map(|c|c.index).collect::<Vec<_>>()})
        }).collect::<Vec<_>>(),
        "failures":report.failures.iter().map(|f|serde_json::json!({"path":f.path,"reason":f.reason})).collect::<Vec<_>>()});
    env.new_string(json.to_string())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeHitSoundChoices(
    mut env: JNIEnv,
    _class: JClass,
    root: JString,
) -> jstring {
    let root: String = match env.get_string(&root) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let entries = tja_skin::play_options::hit_sound_entries(
        &std::path::Path::new(&root).join("System/_catalog"),
    );
    let json = serde_json::Value::Array(
        entries
            .into_iter()
            .map(|e| serde_json::json!({"id":e.id,"label":e.label,"directory":e.directory}))
            .collect(),
    );
    env.new_string(json.to_string())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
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
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    encoded: JString,
) -> jobjectArray {
    let skin: String = match env.get_string(&skin_dir) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let encoded: String = match env.get_string(&encoded) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    options.load_hit_sounds(std::path::Path::new(&skin));
    if !options.restore(&encoded) {
        return std::ptr::null_mut();
    }
    let rows = options
        .settings_rows()
        .into_iter()
        .map(|(title, index, choices)| format!("{title}\n{index}\n{}", choices.join("\n")))
        .collect::<Vec<_>>();
    string_array(&mut env, &rows)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyBaseBpm(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jdouble {
    with_difficulty(handle, |session| session.base_bpm()).unwrap_or(0.0)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyPlayOptionsInput(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    command: jint,
    now_ms: jdouble,
) -> jboolean {
    with_difficulty(handle, |session| {
        session.play_options_input(command, now_ms)
    })
    .unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyPlayOptionsState(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    now_ms: jdouble,
) -> jstring {
    let state =
        with_difficulty(handle, |session| session.play_options_state(now_ms)).unwrap_or_default();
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
    with_difficulty(handle, |session| {
        session.attach_select_stage(select, epoch_ms)
    })
    .unwrap_or(false) as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDifficultyDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let retired = DIFFICULTY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retire(handle);
    drop(retired);
}
