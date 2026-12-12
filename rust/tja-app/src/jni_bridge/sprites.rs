use super::*;

#[no_mangle]
pub extern "system" fn Java_com_drawk_tjapocket_native_NativeBridge_nativeEndingSpritePaths(
    mut env: JNIEnv,
    _class: JClass,
    skin_dir: JString,
    course: jint,
) -> jobjectArray {
    let paths = (|| {
        let root = std::path::PathBuf::from(String::from(env.get_string(&skin_dir).ok()?));
        if !tja_skin::ending::EndingSkin::available(&root) {
            return None;
        }
        let mut ending = tja_skin::ending::EndingSkin::new(&root);
        let paths = ending
            .gpu_assets(course)
            .map_err(|e| eprintln!("TjaEndingGPU prepare: {e}"))
            .ok()?
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        *ENDING_GPU_SKIN.lock().unwrap_or_else(|e| e.into_inner()) = Some(ending);
        Some(paths)
    })()
    .unwrap_or_default();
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
        } else {
            &NOTE_SPRITE_SCRATCH
        };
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
                let Some(snapshot) = with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                }) else {
                    return -1;
                };
                snapshot
            } else {
                match try_with_session(|session| {
                    session.render_snapshot(logical_width as usize, logical_height as usize)
                }) {
                    Ok(Some(snapshot)) => snapshot,
                    Ok(None) => return -1,
                    Err(()) => {
                        // If the realtime audio pump owns Session, keep drawing the last
                        // sprite command set rather than blocking the display callback.
                        return -2;
                    }
                }
            };

            if snapshot.end_seen {
                return -2;
            }
            if include_ending_sprites != 0 && background_only == 0 {
                ending_snapshot = Some(snapshot.clone());
            }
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
                let foreground_start =
                    background_count.saturating_mul(crate::session::NOTE_SPRITE_STRIDE);
                let Some(foreground_out) = scratch.get_mut(foreground_start..) else {
                    return -1;
                };
                match try_with_session(|session| {
                    session.write_hardware_sprites(&snapshot, foreground_out, false, false)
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
                let count = session.write_hardware_sprites(
                    &snapshot,
                    &mut scratch[..sprite_capacity],
                    false,
                    background_only != 0,
                );
                if include_ending_sprites != 0 {
                    ending_snapshot = Some(snapshot);
                }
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
            let Some(snapshot) = ending_snapshot else {
                return -1;
            };
            if snapshot.end_seen {
                return -2;
            }
            if let Some(elapsed) = snapshot.ending_elapsed_ms {
                let mut ending = ENDING_GPU_SKIN.lock().unwrap_or_else(|e| e.into_inner());
                let supported = ending.as_mut().is_some_and(|ending| {
                    ending
                        .visit_gpu(
                            snapshot.scale,
                            elapsed,
                            &snapshot.result,
                            snapshot.course_index,
                            (logical_width as f32, logical_height as f32),
                            |draw| {
                                crate::session::write_note_sprite_command(
                                    &mut scratch[..],
                                    &mut count,
                                    draw,
                                )
                            },
                        )
                        .unwrap_or_else(|e| {
                            eprintln!("TjaEndingGPU frame: {e}");
                            false
                        })
                });
                if !supported {
                    return -3;
                }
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
    crate::android_pixels::straight_words(buf);
    // SAF: u32 and i32 have identical layout; reinterpret for the JNI copy.
    let as_i32 = unsafe { std::slice::from_raw_parts(buf.as_ptr() as *const i32, buf.len()) };
    let _ = env.set_int_array_region(&pixels, 0, as_i32);
}
