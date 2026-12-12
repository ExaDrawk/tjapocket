use super::*;

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeBackgroundColor(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
) -> jint {
    with_session(|session| session.background_color() as jint).unwrap_or(0xff000000u32 as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeRenderJudgeMeter(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    bitmap: JObject,
    width: jint,
    height: jint,
) -> jboolean {
    #[cfg(target_os = "android")]
    {
        render_android_bitmap(
            env.get_native_interface(),
            bitmap.as_raw(),
            width,
            height,
            |pixels, w, h| {
                let data = with_session(|session| session.judge_meter_data(w, h));
                if let (Some((counts, scale)), Some(renderer)) = (
                    data,
                    GAMEPLAY_RENDERER
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref(),
                ) {
                    renderer.render_judge_meter(pixels, w, h, counts, scale);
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
    let (width, height) = (width.max(0) as usize, height.max(0) as usize);
    let Some(snapshot) =
        with_session(|session| session.result_prewarm_snapshot(width, height)).flatten()
    else {
        return;
    };
    if let Some(renderer) = GAMEPLAY_RENDERER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        renderer.prewarm_result(width, height, &snapshot);
    }
}

/// Render only the retained gameplay foreground into a transparent bitmap.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeHoldResultPresentation(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    held: jboolean,
) {
    with_session(|session| session.hold_result_presentation(held != 0));
}

/// Debug builds: hold the result presentation clock at `scene_ms` since the
/// result appeared (the dan result host probe's 5133ms / 6333ms frames).
/// Negative restores the live clock.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetDebugSceneMs(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    scene_ms: jdouble,
) {
    with_session(|session| session.set_debug_scene_ms((scene_ms >= 0.0).then_some(scene_ms)));
}

/// Debug builds: render the chart at exactly `ms` (negative restores the
/// played audio clock); judging and animations step to `ms` in one go.
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetDebugChartMs(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    chart_ms: jdouble,
) {
    with_session(|session| session.set_debug_chart_ms((chart_ms >= 0.0).then_some(chart_ms)));
}

/// Debug builds: force the dan result page (1 = verdict, 2 = details; 0 or
/// negative clears it).
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSetDebugResultPage(
    _env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    page: jint,
) {
    let page = (page >= 1).then(|| page.clamp(1, 2) as u8);
    with_session(|session| session.set_debug_result_page(page));
    // The active frame is drawn from the shared gameplay renderer.
    if let Some(renderer) = GAMEPLAY_RENDERER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .as_mut()
    {
        renderer.set_debug_result_page(page);
    }
}
#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeSceneClock(
    env: JNIEnv,
    _class: JClass,
    _handle: jlong,
    out: JDoubleArray,
) {
    let Ok(len) = env.get_array_length(&out) else {
        return;
    };
    let mut clocks = [0.0f64; 2];
    with_session(|session| {
        clocks[0] = session.now_ms();
        clocks[1] = session.result_clock_ms();
    });
    if len >= 2 {
        let _ = env.set_double_array_region(&out, 0, &clocks);
    }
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
                        renderer.render_taiko(
                            pixels,
                            width,
                            height,
                            course,
                            auto_play,
                            scale,
                            panel_only != 0,
                        );
                    } else {
                        pixels.fill(0);
                    }
                    return;
                }
                if panel_only != 0 {
                    let data = with_session(|session| {
                        (
                            session.game_panel_data(width, height),
                            session.now_ms(),
                            session.dan_panel_shown(),
                        )
                    });
                    if let (Some(((title, genre, scale), now_ms, shown)), Some(renderer)) = (
                        data,
                        GAMEPLAY_RENDERER
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_mut(),
                    ) {
                        renderer.render_panel(
                            pixels, width, height, &title, &genre, now_ms, scale, shown,
                        );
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
