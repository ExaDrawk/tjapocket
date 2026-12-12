use super::*;

impl Session {
    /// Mix the next `out.len()/2` stereo frames (i16). Called from the
    /// platform audio pump. During lead-in only chart BGM waits; drum input
    /// remains audible at the next unqueued output frame.
    pub fn fill(&mut self, out: &mut [i16]) -> usize {
        if !self.end_seen {
            if let Some(loader) = self.dan_audio.as_mut() {
                loader.update(&mut self.mixer);
            }
        }
        if self.mix_scratch.len() < out.len() {
            self.mix_scratch.resize(out.len(), 0.0);
        }
        let f32buf = &mut self.mix_scratch[..out.len()];
        // PCM is queued starting at frames_written, not frames_played. Use
        // that write-head song time to place the lead-in boundary so the
        // AudioTrack's already-buffered silence cannot delay the BGM after
        // the listener's chart clock reaches zero.
        let frame_count = out.len() / 2;
        let leading_silence_frames = if self.clock.song_time() < 0.0 {
            ((-self.clock.song_time()) * self.clock.sample_rate() as f64)
                .ceil()
                .clamp(0.0, frame_count as f64) as usize
        } else {
            0
        };
        self.mixer.set_bgm_rate(self.training.rate);
        self.mixer
            .fill_with_bgm_delay(f32buf, leading_silence_frames);
        for (dst, src) in out.iter_mut().zip(f32buf.iter()) {
            *dst = (src.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        self.clock.note_written((out.len() / 2) as u64);
        out.len() / 2
    }

    /// Lend loading-time metadata, then release the realtime session lock
    /// before warming Android's independently owned renderer.
    pub fn result_prewarm_snapshot(
        &mut self,
        width: usize,
        height: usize,
    ) -> Option<RenderSnapshot> {
        if !valid_result_prewarm_size(width, height) {
            return None;
        }
        let fifo_epoch = self.fifo_start_epoch;
        let snapshot = self.render_snapshot(width, height);
        // Result warm-up happens behind the loading screen. It must not start
        // the gameplay curtain's wall clock before any gameplay frame is shown.
        self.fifo_start_epoch = fifo_epoch;
        self.snapshot_dirty = true;
        Some(snapshot)
    }

    /// Render one complete frame for the desktop/test path.
    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize) {
        let snapshot = self.render_snapshot(width, height);
        let mut frame = Frame::new(pixels, width, height);
        if snapshot.end_seen {
            self.apply_debug_result_page();
            if let Some(result_skin) = self.result_skin.as_mut() {
                result_skin.set_previous_dan_status(snapshot.previous_dan_status);
                result_skin.draw(
                    &mut frame,
                    snapshot.scale,
                    &self.engine.result(),
                    snapshot.title.as_str(),
                    snapshot.course_index,
                    snapshot.course_level,
                    snapshot.result_elapsed_ms,
                    snapshot.auto_play,
                    snapshot.tower_type.as_deref(),
                    snapshot.tower_current_floor,
                    snapshot.tower_total_floors,
                );
                return;
            }
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.set_gameplay_actor_state(&snapshot.scene);
            skin.draw_gameplay_static(
                &mut frame,
                &snapshot.layout,
                snapshot.layout.background_color,
                snapshot.scale,
                snapshot.t,
                snapshot.scene.gauge,
                snapshot.result.cleared,
                snapshot.bpm,
                snapshot.scene.gogo,
                snapshot.title.as_str(),
                snapshot.genre.as_str(),
                snapshot.course_index,
                snapshot.auto_play,
            );
            render_lane_overlay_frame(LaneOverlayFrame {
                frame: &mut frame,
                snapshot: &snapshot,
                skin: Some(skin),
                use_hardware_sprite_layer: false,
                separate_dynamic_overlays: false,
                skip_taiko_flash: false,
                stage_times_ns: None,
                draw_characters: true,
            });
            if let (Some(ending), Some(elapsed)) =
                (&mut self.ending_skin, snapshot.ending_elapsed_ms)
            {
                if let Err(error) = ending.draw(
                    &mut frame,
                    snapshot.scale,
                    elapsed,
                    &snapshot.result,
                    snapshot.course_index,
                ) {
                    self.skin_error = Some(error.to_string());
                }
            }
            // CActFIFOStart FadeIn plays on top of every gameplay actor for
            // the first 800 ms; the platform sprite path draws the same draws.
            if let Some(fifo) = self.fifo_start.as_ref() {
                fifo.draw_fade_in(&mut frame, snapshot.scale, snapshot.fifo_counter_ms);
            }
            return;
        }
        draw_gameplay(&mut frame, &snapshot.layout, &snapshot.scene);
    }

    pub(super) fn prepare_render_state(
        &mut self,
        width: usize,
        height: usize,
        reusable: Option<RenderSnapshot>,
    ) -> RenderSnapshot {
        let t = self.now_ms();
        self.frame_counter = self.frame_counter.wrapping_add(1);

        let current_score = self.engine.score().max(0) as u64;
        let scale =
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y);
        let layout = self.layout_at(t, scale);
        let future_layout = self.layout_at(t + GPU_NOTE_VELOCITY_WINDOW_MS, scale);
        let inverse_window_ms = 1000.0 / GPU_NOTE_VELOCITY_WINDOW_MS as f32;
        let judge_origin_velocity = (
            (future_layout.judge_x - layout.judge_x) * inverse_window_ms,
            (future_layout.note_y - layout.note_y) * inverse_window_ms,
        );
        let course = self.engine.course();
        let current_branch = self.engine.current_branch();
        // Render callbacks are serialized by the JNI session lock. Reclaim
        // the previous snapshot's Arc buffers when no callback still holds a
        // clone, retaining Vec capacity across the high-refresh hot path.
        let (mut scene_arc, mut skin_notes_arc, title, genre) = match reusable {
            Some(previous) => (
                previous.scene,
                previous.skin_notes,
                previous.title,
                previous.genre,
            ),
            None => (
                Arc::new(SceneState::empty()),
                Arc::new(Vec::new()),
                Arc::new(self.song_title.clone()),
                Arc::new(self.song_genre.clone()),
            ),
        };
        if let Some(scene) = Arc::get_mut(&mut scene_arc) {
            scene.clear();
        } else {
            scene_arc = Arc::new(SceneState::empty());
        }
        if let Some(skin_notes) = Arc::get_mut(&mut skin_notes_arc) {
            skin_notes.clear();
        } else {
            skin_notes_arc = Arc::new(Vec::new());
        }
        let scene = Arc::get_mut(&mut scene_arc).expect("scene Arc is unique after reclaim");
        let skin_notes =
            Arc::get_mut(&mut skin_notes_arc).expect("skin-note Arc is unique after reclaim");
        self.judge_queue.retain(|(_, start)| t - *start < 410.0);
        // The render snapshot only needs the active 410ms window. Its Vec
        // retains that high-water capacity, not a second full-chart reserve.
        if let Some((timer, width)) = self.skin.as_ref().and_then(|skin| skin.runner_parameters()) {
            let bpm = self.engine.bpm_at(t) as f32;
            for runner in &mut self.runners {
                runner.draw.elapsed_ms = (t - runner.start).max(0.) as f32;
                let ticks = (runner.draw.elapsed_ms / timer).floor() as u64;
                runner.draw.x += ticks.saturating_sub(runner.ticks) as f32 * bpm / 18.;
                runner.ticks = ticks;
            }
            self.runners
                .retain(|runner| runner.draw.x <= width && runner.draw.elapsed_ms < width * timer);
            scene
                .runners
                .extend(self.runners.iter().map(|runner| runner.draw));
        }
        scene.judge_popups.reserve(self.judge_queue.len());
        scene
            .judge_popups
            .extend(
                self.judge_queue
                    .iter()
                    .map(|&(row, start)| tja_render::JudgePopupDraw {
                        row,
                        elapsed_ms: (t - start).max(0.0) as f32,
                    }),
            );
        scene.judge_position_offset = (
            layout.judge_frame_x / scale - self.layout.judge_frame_x,
            layout.judge_frame_y / scale - self.layout.judge_frame_y,
        );

        self.hit_impacts.retain(|hit| {
            !hit.small_final_seen || (hit.big && !hit.big_final_seen) || !hit.face_final_seen
        });
        for hit in &mut self.hit_impacts {
            let elapsed = (t - hit.time_ms).max(0.0);
            let small_frame =
                (!hit.small_final_seen).then_some((elapsed / 25.0).floor().min(6.0) as usize);
            let big_frame = (hit.big && !hit.big_final_seen)
                .then_some((elapsed / 20.0).floor().min(9.0) as usize);
            scene.hit_impacts.push(tja_render::HitImpactDraw {
                face_frame: (!hit.face_final_seen)
                    .then_some((elapsed / 20.0).floor().min(14.0) as usize),
                small_frame,
                big_frame,
                good: hit.good,
                big: hit.big,
                position_offset: (
                    layout.judge_frame_x - self.layout.judge_frame_x * scale,
                    layout.judge_frame_y - self.layout.judge_frame_y * scale,
                ),
            });
            // The source draws the final counter value once before retiring.
            hit.small_final_seen |= elapsed >= 150.0;
            hit.big_final_seen |= elapsed >= 180.0;
            hit.face_final_seen |= elapsed >= 280.0;
        }

        self.flying_hits
            .retain(|hit| t - hit.time_ms <= FLYING_NOTE_DURATION_MS + HIT_EFFECT_DURATION_MS);
        let mut latest_effect: Option<HitEffectDraw> = None;
        for hit in &self.flying_hits {
            let elapsed_ms = t - hit.time_ms;
            if hit.fireworks {
                scene.firework_flights.push(FlyingNoteDraw {
                    elapsed_ms: elapsed_ms as f32,
                    column: hit.column,
                });
            }
            if (0.0..=FLYING_NOTE_DURATION_MS).contains(&elapsed_ms) {
                scene.flying_notes.push(FlyingNoteDraw {
                    elapsed_ms: elapsed_ms as f32,
                    column: hit.column,
                });
            } else if (FLYING_NOTE_DURATION_MS..=FLYING_NOTE_DURATION_MS + HIT_EFFECT_DURATION_MS)
                .contains(&elapsed_ms)
            {
                let effect = HitEffectDraw {
                    elapsed_ms: (elapsed_ms - FLYING_NOTE_DURATION_MS) as f32,
                    column: hit.column,
                };
                if latest_effect
                    .map(|previous| effect.elapsed_ms > previous.elapsed_ms)
                    .unwrap_or(true)
                {
                    latest_effect = Some(effect);
                }
                scene.hit_effects.push(effect);
            }
        }
        if let Some(effect) = latest_effect {
            scene.hit_effect_elapsed_ms = effect.elapsed_ms;
            scene.hit_effect_column = effect.column;
        }

        scene.kusudama = self.kusudama_result.map(|mut cue| {
            cue.now_ms = t;
            cue
        });
        for idx in self.engine.visible_note_range(t - 1500.0, t + 6000.0) {
            let note = self.engine.note_at(idx);
            if self.training.preview_ms.is_none()
                && self.engine.state_of(idx) != NoteState::Pending
                && (!note.kind.is_roll() || note.kind.is_balloon())
                && !(note.kind == tja_core::NoteType::Balloon
                    && self.engine.roll_last_hit(note.id).is_none())
            {
                continue;
            }
            if note.kind == tja_core::NoteType::Kusudama
                && (scene.kusudama.is_none()
                    || (note.time_ms <= t
                        && scene
                            .kusudama
                            .is_some_and(|cue| cue.start_time_ms < note.time_ms)))
            {
                scene.kusudama = Some(tja_render::KusudamaDraw {
                    note_id: note.id,
                    start_time_ms: note.time_ms,
                    now_ms: t,
                    outcome: None,
                });
            }
            let waiting_for_multi_hit = self.engine.is_waiting_for_multi_hit(note.id);
            let (x, y) = if waiting_for_multi_hit {
                (layout.judge_x, layout.note_y)
            } else {
                note_position(&layout, course, note, t, current_branch)
            };
            let radius = if note.kind.big() {
                layout.big_note_radius
            } else {
                layout.note_radius
            };
            let roll_tail = note.roll_end.map(|end| {
                let mut tail_note = note.clone();
                tail_note.time_ms = end.time_ms;
                tail_note.bpm = end.bpm;
                tail_note.scroll = end.scroll;
                tail_note.scroll_y = end.scroll_y;
                tail_note.scroll_mode = end.scroll_mode;
                tail_note.scroll_position = end.scroll_position;
                tail_note.sudden = end.sudden;
                tail_note.sudden_move_ms = end.sudden_move_ms;
                tail_note.scroll_direction = end.scroll_direction;
                note_position(&layout, course, &tail_note, t, current_branch)
            });
            let roll_body_visible = if note.kind.is_roll()
                && !matches!(
                    note.kind,
                    tja_core::NoteType::Balloon | tja_core::NoteType::Kusudama
                ) {
                match (note.roll_end, roll_tail) {
                    (Some(end), Some(tail)) if self.skin.is_some() => {
                        let size = self
                            .skin
                            .as_ref()
                            .map(|skin| {
                                (
                                    skin.notes_cell_w as f32 * scale,
                                    skin.notes_cell_h as f32 * scale,
                                )
                            })
                            .unwrap_or((radius * 2.0, radius * 2.0));
                        let head_motion = tja_render::note_motion_per_second(
                            &layout,
                            note.bpm,
                            note.bpm,
                            note.scroll,
                            note.scroll_y,
                            note.scroll_mode,
                            note.scroll_direction,
                        );
                        let tail_motion = tja_render::note_motion_per_second(
                            &layout,
                            end.bpm,
                            note.bpm,
                            end.scroll,
                            end.scroll_y,
                            end.scroll_mode,
                            end.scroll_direction,
                        );
                        tja_render::show_roll_body(
                            (x, y),
                            tail,
                            head_motion,
                            tail_motion,
                            t,
                            note.time_ms,
                            end.time_ms,
                            (layout.resolution_x, layout.resolution_y),
                            size,
                            (layout.judge_x, layout.note_y),
                        )
                    }
                    _ => true,
                }
            } else {
                true
            };
            if note.kind.is_balloon()
                && t >= note.time_ms
                && self.engine.roll_last_hit(note.id).is_some()
            {
                continue;
            }
            let mut skin_note = SkinNote {
                kind: note.kind,
                roll_tint: self.engine.roll_tint(note.id, t),
                x,
                y,
                fixed_senote: note.fixed_senote.or_else(|| {
                    self.auto_senotes
                        .get(&(current_branch.clamp(0, 2), note.id))
                        .copied()
                        .filter(|row| *row >= 0)
                }),
                roll_tail,
                roll_body_visible,
                start_ms: note.time_ms,
                end_ms: note.end_time_ms,
                velocity: (0.0, 0.0),
            };
            let (render_x, render_y) = skin_note_origin(&skin_note, &layout, t);
            // Visibility must use the same parked/tail origin as drawing.
            // A balloon's original head can already be far offscreen.
            let visible_note = SkinNote {
                x: render_x,
                y: render_y,
                ..skin_note
            };
            if !skin_note_intersects_view(&visible_note, &layout, self.skin.as_ref(), scale) {
                continue;
            }
            if self.skin.is_some() && !waiting_for_multi_hit {
                let (future_x, future_y) = note_position(
                    &future_layout,
                    course,
                    note,
                    t + GPU_NOTE_VELOCITY_WINDOW_MS,
                    current_branch,
                );
                let inverse_window_ms = 1000.0 / GPU_NOTE_VELOCITY_WINDOW_MS as f32;
                skin_note.velocity = (
                    (future_x - x) * inverse_window_ms,
                    (future_y - y) * inverse_window_ms,
                );
            }
            skin_notes.push(skin_note);
            if self.skin.is_none() && layout.stealth == 0 {
                scene.notes.push(tja_render::NoteDraw {
                    x: render_x + radius,
                    y: render_y + radius,
                    radius,
                    don: matches!(
                        note.kind,
                        tja_core::NoteType::Don
                            | tja_core::NoteType::DonBig
                            | tja_core::NoteType::DonHand
                            | tja_core::NoteType::Kadon
                            | tja_core::NoteType::Balloon
                    ),
                });
            }
        }
        self.visible_bar_index.collect_candidates(
            &course.bars,
            course,
            t,
            current_branch,
            ((layout.judge_x / scale) - self.layout.judge_x) as f64,
            &mut self.visible_bar_candidates,
        );
        for &bar_index in &self.visible_bar_candidates {
            let bar = &course.bars[bar_index];
            if !bar.visible
                || !self
                    .engine
                    .is_branch_event_visible(bar.branch, bar.segment_index)
            {
                continue;
            }
            let x = bar_x(&layout, course, bar, t, current_branch);
            if (-200.0..layout.resolution_x + 200.0).contains(&x) {
                scene.bars.push(x);
                scene.branch_bars.push(self.branch_bar_flags[bar_index]);
                let look_ahead_ms = GPU_NOTE_VELOCITY_WINDOW_MS;
                let future_x = bar_x(
                    &future_layout,
                    course,
                    bar,
                    t + look_ahead_ms,
                    current_branch,
                );
                scene
                    .bar_velocities
                    .push((future_x - x) * (1000.0 / look_ahead_ms as f32));
            }
        }

        for (brightness, last_hit_ms) in scene
            .taiko_pad_brightness
            .iter_mut()
            .zip(self.taiko_pad_visual_hit_ms)
        {
            *brightness = mtaiko_pad_brightness(t, last_hit_ms);
        }
        scene.don_flash = scene.taiko_pad_brightness[0] > 0 || scene.taiko_pad_brightness[1] > 0;
        for index in 0..3 {
            scene.lane_flash_opacity[index] = lane_flash_opacity(
                t,
                self.lane_flash_hit_ms[index],
                &mut self.lane_flash_terminal_seen[index],
            );
        }
        scene.kat_flash = scene.taiko_pad_brightness[2] > 0 || scene.taiko_pad_brightness[3] > 0;
        let judge_anim = match self.judge_anim {
            Some((row, start_ms)) => {
                let elapsed = (t - start_ms).max(0.0);
                if elapsed > 410.0 {
                    self.judge_anim = None;
                    None
                } else {
                    Some((row, elapsed as f32))
                }
            }
            None => None,
        };

        let (visual_gogo, visual_gogo_start) = self.engine.gogo_state_at(t);
        scene.gogo = visual_gogo;
        scene.training_background_ms = self
            .training
            .animation_epoch
            .map(|epoch| epoch.elapsed().as_secs_f64() * 1000.0);
        scene.branch = self
            .engine
            .branch_transition()
            .map(|(from, to, start)| (from, to, (t - start).max(0.0) as f32));
        scene.combo = self.engine.combo().max(0) as u32;
        scene.character_misses = self.character_misses;
        scene.stage_failed = self.engine.stage_failed();
        scene.chart_speed = self.engine.chart_speed() as f32;
        scene.combo_animation = self.combo_animation.frame(t);
        scene.combo_balloon = self
            .combo_balloon
            .map(|(n, start)| (n, (t - start).max(0.) as f32))
            .filter(|(_, age)| *age < 2870.);
        scene.score = current_score;
        scene.score_add = if (t - self.score_add_start_ms) < 930.0 {
            self.score_add_value
        } else {
            0
        };
        scene.score_add_elapsed_ms = (t - self.score_add_start_ms).max(0.0) as f32;
        scene.score_pulse_elapsed_ms = self
            .score_pulse_start_ms
            .map(|start| (t - start).max(0.0) as f32);
        scene.score_rank_elapsed_ms = self
            .score_rank_start_ms
            .map(|start| start.map(|start| (t - start).max(0.0) as f32));
        scene.gauge = self.engine.gauge().clamp(0.0, 100.0) as f32;
        // the kill zone's denominator is the route the player is on now, so a chosen branch changes it
        scene.gauge_route_total = self.engine.current_route_note_count();
        let live_result = self.engine.result();
        scene.perfect = live_result.perfect;
        scene.good = live_result.good;
        scene.bad = live_result.bad;
        scene.mine = live_result.mine;
        scene.roll_hits = live_result.roll_hits;
        if let Some((_, hits, start, last)) = self.roll_hud_event {
            if t - start < 2400.0 {
                scene.roll_hud = Some(tja_render::RollHudDraw {
                    kind: tja_core::NoteType::Roll,
                    hits,
                    total: 0,
                    frame_elapsed_ms: (t - start).max(0.0) as f32,
                    hit_elapsed_ms: (t - last).max(0.0) as f32,
                    position_offset: (0.0, 0.0),
                });
            }
        }
        let position_offset = (
            layout.judge_x - self.layout.judge_x * scale,
            layout.note_y - self.layout.note_y * scale,
        );
        // The GOGO fire is anchored to the judge frame like OpenTaiko's
        // Fire.png draw: it must not drift when the user moves the judge
        // origin (判定位置), only with the chart's own JPOSSCROLL.
        let frame_offset = (
            layout.judge_frame_x - self.layout.judge_frame_x * scale,
            layout.judge_frame_y - self.layout.judge_frame_y * scale,
        );
        scene.gogo_effect = visual_gogo_start.map(|start| tja_render::GogoEffectDraw {
            elapsed_ms: (t - start).max(0.0),
            animation_ms: self.clock.played_frames() as f64 * 1000.0
                / self.clock.sample_rate() as f64,
            position_offset: (frame_offset.0 / scale, frame_offset.1 / scale),
        });
        scene.balloon_actor =
            self.balloon_actor_event
                .map(|(kind, phase, start)| tja_render::BalloonActorDraw {
                    kind,
                    phase,
                    elapsed_ms: (t - start).max(0.0) as f32,
                    entry_elapsed_ms: 0.0,
                    position_offset,
                });
        // An untouched Notes.png balloon parks until its tail, then scrolls away,
        // and CActImplBalloon draws its balloon/count only after the first hit.
        if let Some(active) = self
            .engine
            .active_roll(t)
            .filter(|roll| roll.note.kind.is_balloon())
        {
            let last_hit = self.engine.roll_last_hit(active.note.id);
            let age = t - last_hit.unwrap_or(t);
            // CStagePlayDrumsScreen.cs:1552 keeps a kusudama in the draw from its start
            // (`nRollCount > 0 || IsKusudama`); a balloon shows once it has a hit.
            let kusudama = active.note.kind == tja_core::NoteType::Kusudama;
            scene.roll_hud = ((active.hits > 0 || kusudama) && t < active.note.end_time_ms)
                .then_some(tja_render::RollHudDraw {
                    kind: active.note.kind,
                    hits: active.hits,
                    total: active.note.balloon_hits,
                    frame_elapsed_ms: (t - active.note.time_ms).max(0.0) as f32,
                    hit_elapsed_ms: age.max(0.0) as f32,
                    position_offset: (position_offset.0 / scale, position_offset.1 / scale),
                });
            if kusudama {
                scene.kusudama = Some(tja_render::KusudamaDraw {
                    note_id: active.note.id,
                    start_time_ms: active.note.time_ms,
                    now_ms: t,
                    outcome: None,
                });
            }
            let idle = kusudama && (last_hit.is_none() || age >= 200.0);
            if kusudama {
                scene.balloon_actor = Some(tja_render::BalloonActorDraw {
                    kind: active.note.kind,
                    phase: if idle { 3 } else { 0 },
                    elapsed_ms: if idle {
                        last_hit.map_or(t - active.note.time_ms, |_| age - 200.0)
                    } else {
                        age
                    }
                    .max(0.0) as f32,
                    entry_elapsed_ms: (t - active.note.time_ms).max(0.0) as f32,
                    position_offset,
                });
            }
        }

        let gogo_elapsed_ms = visual_gogo_start
            .map(|start| (t - start).max(0.0))
            .unwrap_or(0.0);
        let result_elapsed_ms = self.result_clock_ms();
        // Dan_Cert.Start(n) runs on the 0x9B chip at the previous song's
        // #NEXTSONG; the song's audio and notes start after its delay. The
        // curtain/title counters therefore run from the clock start, not from
        // the first note.
        let (dan_current_segment, dan_segment_elapsed_ms) = course.dan_segment_at(t);
        // Dan_Cert.Start: the game panel shows the medley song's own title and
        // genre (its folder title), not the dan course's.
        let (panel_title, panel_genre) = match course.dan_songs.get(dan_current_segment) {
            Some(song) if course.course.is_dan() => (
                Arc::new(song.title.clone()),
                Arc::new(match self.skin.as_ref() {
                    Some(skin) => skin.dan_panel_genre(&song.genre),
                    None => song.genre.clone(),
                }),
            ),
            _ => (title.clone(), genre.clone()),
        };

        let tower_enabled = self.selected_course_index == 6;
        let (tower_current_floor, tower_total_floors, tower_floor_progress) =
            tower_floor_state(course, t, tower_enabled);
        let judge_frame_origin = (layout.judge_x - self.user_judge_dx(scale), layout.note_y);
        let dan_exam_live = if self.selected_course_index == 5 {
            self.engine.dan_exam_live()
        } else {
            Vec::new()
        };
        self.video.update(t, current_branch);
        let video = self.video.snapshot();
        RenderSnapshot {
            video,
            dan_exam_live,
            t,
            layout,
            scale,
            gogo_elapsed_ms,
            scene: scene_arc,
            skin_notes: skin_notes_arc,
            judge_anim,
            judge_origin_velocity,
            judge_frame_origin,
            end_seen: self.end_seen(),
            result_elapsed_ms,
            ending_elapsed_ms: self.ending().then_some(self.ending_elapsed_ms()),
            result: live_result,
            title,
            genre,
            course_index: self.selected_course_index,
            course_level: course.level,
            dan_current_segment,
            dan_segment_count: course.dan_songs.len(),
            dan_segment_elapsed_ms,
            bpm: self.engine.bpm_at(t) as f32,
            note_animation_phase: course.musical_position_at(t, current_branch).floor() as i64,
            combo_milestone_elapsed_ms: self
                .combo_milestone_start_ms
                .map(|start| (t - start).max(0.0)),
            auto_play: self.auto_play,
            previous_dan_status: self.previous_dan_status,
            panel_title,
            panel_genre,
            tower_type: if tower_enabled {
                course.tower_type.clone()
            } else {
                None
            },
            tower_current_floor,
            tower_total_floors,
            tower_floor_progress,
            tower_miss_elapsed_ms: if tower_enabled {
                self.engine
                    .tower_last_damage_ms()
                    .map(|last_damage| (t - last_damage).max(0.0) as f32)
            } else {
                None
            },
            fifo_counter_ms: {
                // The original starts FadeIn on the game stage's first draw;
                // the wall-clock epoch is frozen into the snapshot so both
                // render paths agree within one audio quantum.
                let epoch = self.fifo_start_epoch.unwrap_or_else(Instant::now);
                self.fifo_start_epoch = Some(epoch);
                epoch.elapsed().as_secs_f64() * 1000.0
            },
        }
    }

    /// Return one snapshot for all layers sharing the same audio-clock quantum.
    pub fn render_snapshot(&mut self, width: usize, height: usize) -> RenderSnapshot {
        // A desktop/test caller may request the first frame before the audio
        // callback has reported frame zero. Initialise that one quantum for
        // replay/autoplay compatibility; subsequent advancement is audio-only.
        if self.last_advanced_frame == u64::MAX {
            self.advance_playhead();
        }
        let clock_frame = self.clock.played_frames();
        let requested_scale =
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y);
        if !(self.end_seen
            || self.snapshot_dirty
            || (self.training.enabled && self.training.paused))
        {
            if let Some((cached_frame, snapshot)) = &self.snapshot_cache {
                if *cached_frame == clock_frame
                    && snapshot.scale == requested_scale
                    && snapshot.layout.resolution_x > 0.0
                    && snapshot.layout.resolution_y > 0.0
                {
                    return snapshot.clone();
                }
            }
        }
        let reusable = self.snapshot_cache.take().map(|(_, snapshot)| snapshot);
        let snapshot = self.prepare_render_state(width, height, reusable);
        self.snapshot_dirty = false;
        if !snapshot.end_seen {
            self.snapshot_cache = Some((clock_frame, snapshot.clone()));
        } else {
            self.snapshot_cache = None;
        }
        snapshot
    }

    /// Render the high-refresh portion without changing the game clock.
    pub fn render_lane_overlay(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        snapshot: &RenderSnapshot,
    ) {
        let lane_alpha = snapshot
            .video
            .as_ref()
            .map_or(255, |video| video.lane_alpha);
        if let Some(skin) = self.skin.as_mut() {
            skin.set_lane_background_opacity(lane_alpha);
        }
        if tja_render_gpu::enabled() {
            let mut recorder = tja_render::gpu::GpuFrameRecorder::new(width, height);
            {
                let mut frame = Frame::new_gpu(&mut recorder, 0.0, 0.0);
                frame.fill(0);
                render_lane_overlay_frame(LaneOverlayFrame {
                    frame: &mut frame,
                    snapshot,
                    skin: self.skin.as_mut(),
                    use_hardware_sprite_layer: false,
                    separate_dynamic_overlays: false,
                    skip_taiko_flash: false,
                    stage_times_ns: None,
                    draw_characters: true,
                });
            }
            if let Some(rendered) = tja_render_gpu::render(&recorder) {
                pixels.copy_from_slice(&rendered);
                if let Some(skin) = self.skin.as_mut() {
                    skin.set_lane_background_opacity(255);
                }
                return;
            }
        }
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        render_lane_overlay_frame(LaneOverlayFrame {
            frame: &mut frame,
            snapshot,
            skin: self.skin.as_mut(),
            use_hardware_sprite_layer: false,
            separate_dynamic_overlays: false,
            skip_taiko_flash: false,
            stage_times_ns: None,
            draw_characters: true,
        });
        if let Some(skin) = self.skin.as_mut() {
            skin.set_lane_background_opacity(255);
        }
    }

    pub fn background_sprite_asset_paths(&self) -> Vec<String> {
        self.skin
            .as_ref()
            .map(|skin| {
                skin.background_sprite_asset_paths()
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Encode regular Notes.png and SENotes cells for Android's hardware
    /// Canvas. `None` requests the pixel renderer fallback when the skin or
    /// caller buffer is unavailable/too small.
    /// Diagnostic geometry also works when a legacy HUD requires CPU fallback.
    pub fn write_judge_bar_geometry(
        &self,
        snapshot: &RenderSnapshot,
        out: &mut [f32],
    ) -> Option<usize> {
        let mut count = 0;
        write_judge_bar_sprites(self.skin.as_ref()?, snapshot, out, &mut count)?;
        Some(count)
    }

    pub fn write_dynamic_overlay_sprites(
        &mut self,
        snapshot: &RenderSnapshot,
        out: &mut [f32],
    ) -> Option<usize> {
        if snapshot.end_seen {
            return None;
        }
        let skin = self.skin.as_mut()?;
        skin.set_gameplay_actor_state(&snapshot.scene);
        let mut count = 0;
        if !skin.visit_lane_underlay_sprites_with_branch(
            snapshot.scene.gogo,
            snapshot.gogo_elapsed_ms as f32,
            snapshot.scene.lane_flash_opacity,
            snapshot.scale,
            snapshot.course_index,
            snapshot.scene.branch,
            |command| write_note_sprite_command(out, &mut count, command),
        ) {
            return None;
        }
        if !write_firework_sprite_commands(skin, snapshot, out, &mut count) {
            return None;
        }
        let mut append = |command| write_note_sprite_command(out, &mut count, command);
        if !skin.visit_kusudama_sprites(
            snapshot.scene.kusudama,
            snapshot.scale,
            snapshot.scene.gauge,
            snapshot.result.cleared,
            snapshot.bpm,
            &mut append,
        ) {
            return None;
        }
        // Keep the count above the Lua effect even when notes/characters are
        // rasterized. The separate CPU pass omits these same balloon HUDs.
        if let Some(hud) = snapshot.scene.roll_hud.filter(|hud| hud.kind.is_balloon()) {
            if !skin.visit_roll_hud(hud, snapshot.scale, &mut append) {
                return None;
            }
        }
        if let Some(puchi) = skin.balloon_puchi_sprite(snapshot.scale, snapshot.t, snapshot.bpm) {
            if !append(puchi) {
                return None;
            }
        }
        if !skin.visit_score_rank_sprites(
            &snapshot.scene.score_rank_elapsed_ms,
            snapshot.scale,
            snapshot.course_index,
            &mut append,
        ) {
            return None;
        }
        if !write_fifo_start_sprites(self.fifo_start.as_ref(), snapshot, out, &mut count) {
            return None;
        }
        Some(count)
    }

    pub fn write_hardware_sprites(
        &mut self,
        snapshot: &RenderSnapshot,
        out: &mut [f32],
        include_background_sprites: bool,
        background_only: bool,
    ) -> Option<usize> {
        // Keep the last fully faded composition until Android commits its
        // result cover. Publishing gameplay here exposes a one-frame flash.
        if snapshot.end_seen {
            return None;
        }
        let skin = self.skin.as_mut()?;
        skin.set_gameplay_actor_state(&snapshot.scene);
        let cell_w = skin.notes_cell_w as usize;
        let cell_h = skin.notes_cell_h as usize;
        let rows = skin.notes.height.checked_div(cell_h).unwrap_or(0);
        if !background_only
            && (!skin.hardware_gameplay_hud_sprites_supported() || cell_w == 0 || rows == 0)
        {
            return None;
        }
        let scale = snapshot.scale;
        let mut count = 0;
        let background_start = count;
        // While the video layer is on, the skin's backdrop is not drawn (see `background_layer`); the CPU background
        // layer under these sprites draws the video, or black.
        if include_background_sprites
            && crate::gameplay_video::background_layer(snapshot.video.as_ref())
                == crate::gameplay_video::BackgroundLayer::Skin
            && !skin.write_gameplay_backdrop_sprites(
                scale,
                snapshot.t,
                snapshot.scene.gauge,
                snapshot.result.cleared,
                snapshot.bpm,
                |command| write_note_sprite_command(out, &mut count, command),
            )
        {
            // A skin script that needs CPU-only operations remains on the
            // retained pixel background; do not leave a partial sprite layer.
            count = background_start;
            if background_only {
                return None;
            }
        }
        if background_only {
            return Some(count);
        }
        // CActImplCharacter draws the character right after the background and its actors,
        // before the lane, notes, HUD, gauge, effects and judgement text (CActImplCharacter.cs:456-593).
        if !write_note_sprite_command(
            out,
            &mut count,
            tja_skin::GameplaySpriteDraw {
                texture: tja_skin::GameplaySpriteTexture::CharacterLayer,
                dynamic_texture_index: None,
                source: (0, 0, 1, 1),
                destination: (0., 0., 1., 1.),
                opacity: 1.,
                tint: 0xFFFF_FFFF,
                anchor_time_ms: 0.,
                velocity: (0., 0.),
                rotation_degrees: 0.,
                flip_x: false,
                blend_mode: tja_render::BlendMode::Normal,
            },
        ) {
            return None;
        }
        let row = skin
            .note_animation_row(
                snapshot.scene.combo,
                snapshot.note_animation_phase,
                snapshot.combo_milestone_elapsed_ms,
            )
            .min(rows - 1);
        skin.set_lane_background_opacity(
            snapshot
                .video
                .as_ref()
                .map_or(255, |video| video.lane_alpha),
        );
        let lane_sprites = skin.visit_lane_underlay_sprites_with_branch(
            snapshot.scene.gogo,
            snapshot.gogo_elapsed_ms as f32,
            snapshot.scene.lane_flash_opacity,
            scale,
            snapshot.course_index,
            snapshot.scene.branch,
            |command| write_note_sprite_command(out, &mut count, command),
        );
        skin.set_lane_background_opacity(255);
        if !lane_sprites {
            return None;
        }
        if !skin.visit_runner_sprites(&snapshot.scene.runners, scale, |command| {
            write_note_sprite_command(out, &mut count, command)
        }) {
            return None;
        }
        let hud = skin.gauge_taiko_sprite_commands(
            snapshot.scene.gauge,
            snapshot.scene.taiko_pad_brightness,
            scale,
        );
        if regular_gauge_is_visible(snapshot.course_index) || skin.has_dan_gauge() {
            if !skin.visit_gauge_with_perfect(
                snapshot.scene.gauge,
                snapshot.t,
                scale,
                snapshot.scene.perfect,
                snapshot.scene.gauge_route_total,
                |command| write_note_sprite_command(out, &mut count, command),
            ) {
                return None;
            }
            for command in hud[2..3]
                .iter()
                .flatten()
                .copied()
                .chain(skin.gauge_soul_fire_sprite(snapshot.scene.gauge, snapshot.t, scale))
                .chain(hud[3])
            {
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        }
        write_judge_bar_sprites(skin, snapshot, out, &mut count)?;
        let target_radius = skin.notes_cell_h as f32 * scale / 2.0;
        for note in snapshot.skin_notes.iter().rev() {
            let active_balloon =
                note.kind.is_balloon() && snapshot.t >= note.start_ms && snapshot.t < note.end_ms;
            let head = skin_note_origin(note, &snapshot.layout, snapshot.t);
            let velocity = if active_balloon {
                snapshot.judge_origin_velocity
            } else {
                note.velocity
            };
            let mut commands = skin.note_sprite_commands(
                note.kind,
                row,
                head,
                note.roll_tail,
                target_radius,
                note.roll_body_visible,
                note.fixed_senote,
                snapshot.layout.show_adlib,
                snapshot.t as f32,
                velocity,
            )?;
            skin.tint_roll_commands(
                &mut commands,
                note.kind,
                note.roll_tint,
                note.roll_body_visible,
            );
            for command in commands.into_iter().flatten() {
                if !option_note_is_visible(snapshot.layout.stealth, command.texture) {
                    continue;
                }
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        }

        // Mtaiko occludes chips that pass into the left player panel.
        if !write_note_sprite_command(
            out,
            &mut count,
            tja_skin::GameplaySpriteDraw {
                texture: tja_skin::GameplaySpriteTexture::TaikoHud,
                dynamic_texture_index: None,
                source: (
                    0,
                    0,
                    snapshot.layout.resolution_x.round() as usize,
                    snapshot.layout.resolution_y.round() as usize,
                ),
                destination: (
                    0.0,
                    0.0,
                    snapshot.layout.resolution_x,
                    snapshot.layout.resolution_y,
                ),
                opacity: 1.0,
                tint: 0xFFFF_FFFF,
                anchor_time_ms: 0.0,
                velocity: (0.0, 0.0),
                rotation_degrees: 0.0,
                flip_x: false,
                blend_mode: tja_render::BlendMode::Normal,
            },
        ) {
            return None;
        }

        // OpenTaiko draws Mtaiko after the scrolling notes. The TaikoHud sprite
        // above is the occluder that clips notes at the panel edge, so flashes
        // must follow it or the drum face hides them completely.
        if !write_taiko_flash_sprite_commands(
            skin,
            snapshot.scene.taiko_pad_brightness,
            scale,
            out,
            &mut count,
        ) {
            return None;
        }

        if let Some(command) = skin.level_change_sprite(snapshot.scene.branch, scale) {
            if !write_note_sprite_command(out, &mut count, command) {
                return None;
            }
        }
        let combo_guide = snapshot.scene.combo_guide_index();
        let mut append = |command| write_note_sprite_command(out, &mut count, command);
        if !skin.visit_gogo_splash_sprites(
            snapshot.scene.gogo_effect,
            scale,
            snapshot.course_index,
            &mut append,
        ) {
            return None;
        }
        if !skin.visit_combo_sprites(
            snapshot.layout.displayed_combo(snapshot.scene.combo),
            scale,
            snapshot.scene.combo_animation,
            combo_guide,
            &mut append,
        ) || !skin.visit_score_sprites(
            snapshot.scene.score,
            snapshot.scene.score_pulse_elapsed_ms,
            scale,
            &mut append,
        ) {
            return None;
        }
        if let Some(actor) = snapshot
            .scene
            .balloon_actor
            .filter(|a| a.phase == 1 && a.kind != tja_core::NoteType::Kusudama)
        {
            if let Some(command) = skin.balloon_rainbow_sprite(actor.elapsed_ms, scale) {
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        }
        if !write_firework_sprite_commands(skin, snapshot, out, &mut count) {
            return None;
        }
        if snapshot.scene.hit_effects.is_empty() {
            for command in skin
                .hit_effect_sprites(
                    snapshot.scene.hit_effect_elapsed_ms,
                    snapshot.scene.hit_effect_column,
                    scale,
                )
                .into_iter()
                .flatten()
            {
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        } else {
            for effect in &snapshot.scene.hit_effects {
                for command in skin
                    .hit_effect_sprites(effect.elapsed_ms, effect.column, scale)
                    .into_iter()
                    .flatten()
                {
                    if !write_note_sprite_command(out, &mut count, command) {
                        return None;
                    }
                }
            }
        }
        for flying in &snapshot.scene.flying_notes {
            if let Some(command) = skin.flying_note_sprite(flying.elapsed_ms, flying.column, scale)
            {
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        }
        for impact in &snapshot.scene.hit_impacts {
            for command in skin.hit_impact_sprites(impact, scale).into_iter().flatten() {
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        }
        // The cached panel bitmap sits above chip/flying/impact effects and
        // below JudgeText, exactly where CStage calls actPanel.Draw().
        if !write_note_sprite_command(
            out,
            &mut count,
            tja_skin::GameplaySpriteDraw {
                texture: tja_skin::GameplaySpriteTexture::PanelLabels,
                dynamic_texture_index: None,
                source: (
                    0,
                    0,
                    snapshot.layout.resolution_x.round() as usize,
                    snapshot.layout.resolution_y.round() as usize,
                ),
                destination: (
                    0.0,
                    0.0,
                    snapshot.layout.resolution_x,
                    snapshot.layout.resolution_y,
                ),
                opacity: 1.0,
                tint: 0xFFFF_FFFF,
                anchor_time_ms: 0.0,
                velocity: (0.0, 0.0),
                rotation_degrees: 0.0,
                flip_x: false,
                blend_mode: tja_render::BlendMode::Normal,
            },
        ) {
            return None;
        }
        let mut append = |command| write_note_sprite_command(out, &mut count, command);
        if !skin.visit_combo_balloon(snapshot.scene.combo_balloon, scale, &mut append) {
            return None;
        }
        if let Some(hud) = snapshot.scene.roll_hud.filter(|hud| !hud.kind.is_balloon()) {
            if !skin.visit_roll_hud(hud, scale, &mut append) {
                return None;
            }
        }
        if !skin.visit_judgement_sprites(&snapshot.scene, snapshot.judge_anim, scale, &mut append) {
            return None;
        }
        if skin.has_active_balloon_actor()
            && !append(tja_skin::GameplaySpriteDraw {
                texture: tja_skin::GameplaySpriteTexture::CharacterLayer,
                dynamic_texture_index: None,
                source: (0, 0, 1, 1),
                destination: (0., 0., 1., 1.),
                opacity: 1.,
                tint: 0xFFFFFFFF,
                anchor_time_ms: 0.,
                velocity: (0., 0.),
                rotation_degrees: 0.,
                flip_x: false,
                blend_mode: tja_render::BlendMode::Normal,
            })
        {
            return None;
        }

        if !skin.visit_kusudama_sprites(
            snapshot.scene.kusudama,
            scale,
            snapshot.scene.gauge,
            snapshot.result.cleared,
            snapshot.bpm,
            &mut append,
        ) {
            return None;
        }
        if let Some(hud) = snapshot.scene.roll_hud.filter(|hud| hud.kind.is_balloon()) {
            if !skin.visit_roll_hud(hud, scale, &mut append) {
                return None;
            }
        }
        if let Some(puchi) = skin.balloon_puchi_sprite(scale, snapshot.t, snapshot.bpm) {
            if !append(puchi) {
                return None;
            }
        }

        // The floating score increment stays in front of characters/Puchi.
        if !skin.visit_score_add_sprites(
            snapshot.scene.score_add,
            snapshot.scene.score_add_elapsed_ms,
            scale,
            &mut append,
        ) {
            return None;
        }
        // CActFIFOStart FadeIn is the topmost actor: emit it after every HUD
        // command so Android's Canvas draws it last. The curtain texture set
        // mirrors the enum ids the platform renderer decodes (160..=164).
        if !skin.visit_score_rank_sprites(
            &snapshot.scene.score_rank_elapsed_ms,
            scale,
            snapshot.course_index,
            &mut append,
        ) {
            return None;
        }
        if !write_fifo_start_sprites(self.fifo_start.as_ref(), snapshot, out, &mut count) {
            return None;
        }
        Some(count)
    }

    pub fn sample_rate(&self) -> u32 {
        self.clock.sample_rate()
    }

    pub fn combo_asset_mask(&self) -> i32 {
        let Some(skin) = &self.skin else { return 0 };
        (skin.combo.is_some() as i32)
            | ((skin.combo_big.is_some() as i32) << 1)
            | ((skin.combo_midium.is_some() as i32) << 2)
            | ((skin.combo_huge.is_some() as i32) << 3)
    }

    pub fn combo_voice_triggers(&self) -> u32 {
        self.combo_voice_triggers
    }

    pub fn audio_diagnostics(&self) -> [u64; 11] {
        let loaded = (self.se_don.is_some() as u64) | ((self.se_kat.is_some() as u64) << 1);
        [
            self.clock.sample_rate() as u64,
            self.clock.written_frames(),
            self.clock.played_frames(),
            self.clock.buffered_frames(),
            self.mixer.output_frame(),
            self.mixer.bgm_duration_frames(),
            self.now_ms().to_bits(),
            self.engine.course().chart_end_time_ms.to_bits(),
            self.se_triggers,
            loaded,
            self.mixer.se_mixed_frames(),
        ]
    }

    pub fn input_diagnostics(&self) -> [u64; 3] {
        [
            self.input_received,
            self.max_input_age_ms.to_bits(),
            self.input_dispatch_ms
                .map_or(0.0, |t| (self.now_ms() - t).max(0.0))
                .to_bits(),
        ]
    }
}
