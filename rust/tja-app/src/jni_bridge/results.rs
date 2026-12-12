use super::*;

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
    if auto_play != 0 || !(0..=4).contains(&course) {
        return 0;
    }
    let path: String = match env.get_string(&save_path) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let chart: String = match env.get_string(&chart_path) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    // a built dan is not registered (DBSaves.cs:458-459)
    if !tja_core::dan_builder::records_plays(&chart) {
        return 0;
    }
    let store = score_save_for(std::path::Path::new(&path));
    let medals = {
        let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
        // the best of this course before the play (`bestBefore`), for the regular result screen
        let previous_best = store
            .course_bests(&tja_library::score_store::chart_key(&chart))
            .and_then(|bests| bests[course.clamp(0, 4) as usize].as_ref())
            .map(|best| best.score);
        *PREVIOUS_REGULAR_BEST
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(previous_best);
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

/// Counts one play of the equipped character (`.character_playcount_<folder>`, CStageResult.cs:711-716) in the score
/// totals. The caller passes only plays that are not auto play; a built dan is counted too (the C# block is not gated
/// by `RegisterPlay`).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRecordCharacterPlay(
    mut env: JNIEnv,
    _class: JClass,
    save_path: JString,
    skin_dir: JString,
) {
    let (Ok(path), Ok(skin)) = (env.get_string(&save_path), env.get_string(&skin_dir)) else {
        return;
    };
    let path: String = path.into();
    let skin: String = skin.into();
    let folder = tja_lua::api::savefile::character_folder_of_skin(std::path::Path::new(&skin));
    if folder.is_empty() {
        return;
    }
    let store = score_save_for(std::path::Path::new(&path));
    let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
    store.record_character_play(&folder);
    let _ = store.save(std::path::Path::new(&path));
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
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    counter_ms: jfloat,
    width: jint,
    height: jint,
    output: JFloatArray,
) -> jint {
    let Ok(skin) = env.get_string(&skin_dir).map(String::from) else {
        return -1;
    };
    let path = std::path::PathBuf::from(skin);
    let mut cached = FIFO_START_SKIN.lock().unwrap_or_else(|e| e.into_inner());
    if !matches!(cached.as_ref(), Some((root, _)) if root == &path) {
        let Ok(fifo) = tja_skin::song_loading::FifoStart::load(&path) else {
            return -1;
        };
        *cached = Some((path, fifo));
    }
    let Some((_, fifo)) = cached.as_ref() else {
        return -1;
    };
    let mut commands = [0.0f32; 60];
    let Some(count) = fifo.write_fade_out_commands(
        counter_ms as f64,
        fifo.gs_for(width as f32, height as f32),
        &mut commands,
    ) else {
        return -1;
    };
    if env
        .set_float_array_region(&output, 0, &commands[..count * 10])
        .is_err()
    {
        return -1;
    }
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
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeReleaseEndingGpu(
    _env: JNIEnv,
    _class: JClass,
) {
    *ENDING_GPU_SKIN.lock().unwrap_or_else(|e| e.into_inner()) = None;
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
            let _ = env.set_long_array_region(&out, 11, &values.map(|v| v as jlong));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeHitEffectPath(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    pack: jint,
    kind: jint,
) -> jstring {
    let Some(root) = env.get_string(&skin_dir).ok().map(String::from) else {
        return std::ptr::null_mut();
    };
    let pack = (pack > 0).then_some(pack as u32);
    let kind = match kind {
        0 => tja_skin::HitEffectTexture::Explosion,
        1 => tja_skin::HitEffectTexture::ExplosionBig,
        2 => tja_skin::HitEffectTexture::Fireworks,
        _ => return std::ptr::null_mut(),
    };
    let Some(path) = tja_skin::hit_effect_path(std::path::Path::new(&root), pack, kind) else {
        return std::ptr::null_mut();
    };
    env.new_string(path.to_string_lossy())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativePuchiPath(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
) -> jstring {
    let Some(value) = env.get_string(&skin_dir).ok().map(String::from) else {
        return std::ptr::null_mut();
    };
    let root = std::path::Path::new(&value);
    let Ok(config) = tja_skin::SkinConfig::load(root) else {
        return std::ptr::null_mut();
    };
    let Some(path) = config
        .selected_content_asset(root, "PuchiChara")
        .or_else(|| config.global_directory(root, "PuchiChara"))
    else {
        return std::ptr::null_mut();
    };
    let path = if path.is_file() {
        path
    } else {
        path.join("Chara.png")
    };
    if !path.is_file() {
        return std::ptr::null_mut();
    }
    env.new_string(path.to_string_lossy())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeCharacterRelativeDirectory(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
) -> jstring {
    let value = env.get_string(&skin_dir).ok().map(|s| String::from(s));
    let Some(value) = value else {
        return std::ptr::null_mut();
    };
    let root = std::path::Path::new(&value);
    let Ok(config) = tja_skin::SkinConfig::load(root) else {
        return std::ptr::null_mut();
    };
    env.new_string(config.character_relative_directory(root))
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDanAudioError<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    _handle: jlong,
) -> JString<'local> {
    // Once per play: the notice of one dan course is shown once, whatever instance asks.
    let error = with_session(|session| session.take_dan_audio_warning())
        .flatten()
        .unwrap_or_default();
    env.new_string(error).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDanAudioMissingCount(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jint {
    with_session(|session| session.dan_audio_missing_count() as jint).unwrap_or(0)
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

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeResultAction(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    action: jint,
) -> jboolean {
    let action = match action {
        1 => tja_skin::dan_result::DanResultAction::Swap,
        2 => tja_skin::dan_result::DanResultAction::Back,
        _ => tja_skin::dan_result::DanResultAction::Advance,
    };
    let finished = GAMEPLAY_RENDERER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .is_some_and(|renderer| renderer.dan_result_action(action));
    finished as u8
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeDanResultModern(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jboolean {
    GAMEPLAY_RENDERER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|renderer| renderer.has_modern_dan_result()) as u8
}

// ---- song select session ----
