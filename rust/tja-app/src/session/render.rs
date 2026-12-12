//! Gameplay rendering: skin lane overlays and the sprite renderers.

use super::*;

// Many parameters: the arguments are read once from the snapshot at the call site; a params struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_skin_lane_overlay(
    frame: &mut Frame,
    layout: &tja_render::GameplayLayout,
    skin: &mut tja_skin::GameSkin,
    snapshot: &RenderSnapshot,
    scene: &SceneState,
    skin_notes: &[SkinNote],
    now_ms: f64,
    scale: f32,
    judge_frame_origin: (f32, f32),
    gogo_elapsed_ms: f64,
    judge_anim: Option<(usize, f32)>,
    title: &str,
    genre: &str,
    note_animation_phase: i64,
    combo_milestone_elapsed_ms: Option<f64>,
    use_hardware_sprite_layer: bool,
    separate_dynamic_overlays: bool,
    skip_taiko_flash: bool,
    mut stage_times_ns: Option<&mut [u64; 6]>,
    course_index: i32,
    auto_play: bool,
    bpm: f32,
    cleared: bool,
    draw_characters: bool,
) {
    let background_start = Instant::now();
    // CActImplCharacter draws the character right after the background and its actors,
    // before the mob/game/lane/runner/gauge/panel/combo/score/dan/chip/taiko HUD/effects/
    // judgement text (CActImplCharacter.cs:456-593). It is one act for both the stage and
    // the balloon/kusudama places.
    if draw_characters {
        skin.draw_gameplay_characters(frame, scale, now_ms, scene.gauge, cleared, bpm, scene.gogo);
    }
    let fallback_lane_height = layout.note_radius * 2.0 + 24.0;
    let lane_top = skin.lane_pos.1 * scale;
    let lane_height = skin
        .lane
        .as_ref()
        .or(skin.lane_gogo.as_ref())
        .map(|lane| lane.height as f32 * scale)
        .unwrap_or(fallback_lane_height);
    if !use_hardware_sprite_layer && !separate_dynamic_overlays {
        skin.visit_lane_underlay_sprites_with_branch(
            scene.gogo,
            gogo_elapsed_ms as f32,
            scene.lane_flash_opacity,
            scale,
            course_index,
            scene.branch,
            |command| skin.draw_gameplay_sprite(frame, command),
        );
    }
    if !use_hardware_sprite_layer {
        skin.visit_runner_sprites(&scene.runners, scale, |command| {
            skin.draw_gameplay_sprite(frame, command)
        });
        if regular_gauge_is_visible(course_index) || skin.has_dan_gauge() {
            skin.visit_gauge_with_perfect(
                scene.gauge,
                now_ms,
                scale,
                scene.perfect,
                scene.gauge_route_total,
                |command| skin.draw_gameplay_sprite(frame, command),
            );
            if let Some(command) = skin.gauge_soul_fire_sprite(scene.gauge, now_ms, scale) {
                skin.draw_gameplay_sprite(frame, command);
            }
            skin.draw_game_gauge_labels(frame, scene.gauge, scale);
        }
    }
    if !use_hardware_sprite_layer {
        if !skin.draw_judge_frame(frame, judge_frame_origin.0, judge_frame_origin.1, scale) {
            tja_render::draw_judge_frame(frame, layout);
        }
        if let Some(fire) = skin.gogo_fire_sprite(scene.gogo, scene.gogo_effect, scale) {
            skin.draw_gameplay_sprite(frame, fire);
        }
        for (index, x) in scene.bars.iter().enumerate() {
            if !skin
                .bar_sprite_with_branch(
                    *x,
                    layout.note_y,
                    scale,
                    0.,
                    (0., 0.),
                    scene.branch_bars.get(index).copied().unwrap_or(false),
                )
                .is_some_and(|command| skin.draw_gameplay_sprite(frame, command))
            {
                frame.fill_rect(*x, lane_top, 3.0, lane_height, layout.bar_color);
            }
        }
    }
    if snapshot.course_index == 5 && !skin.legacy_dan_active() {
        draw_dan_lane_overlay(frame, snapshot, skin);
    }
    if let Some(times) = stage_times_ns.as_mut() {
        times[0] = background_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }
    let note_start = Instant::now();
    draw_skin_notes(
        frame,
        layout,
        skin,
        skin_notes,
        now_ms,
        scale,
        scene.combo,
        note_animation_phase,
        combo_milestone_elapsed_ms,
        use_hardware_sprite_layer,
    );
    if snapshot.course_index == 5 && skin.legacy_dan_active() {
        draw_dan_lane_overlay(frame, snapshot, skin);
    }
    if !use_hardware_sprite_layer {
        // C# draws the chip effects after the chips (CStagePlayDrumsScreen.cs:571,
        // 0.5.3 CStage演奏ドラム画面.cs:525).
        if let Some(command) = scene
            .hit_impacts
            .last()
            .and_then(|hit| skin.hit_face_sprite(hit, scale))
        {
            skin.draw_gameplay_sprite(frame, command);
        }
    }
    if let Some(times) = stage_times_ns.as_mut() {
        times[1] = note_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }
    let mut taiko_flash_composed = skip_taiko_flash;
    if !use_hardware_sprite_layer {
        skin.draw_gameplay_taiko_foreground(frame, scale, course_index, auto_play);
    }
    if !use_hardware_sprite_layer && !skip_taiko_flash {
        taiko_flash_composed = skin.draw_taiko_flash(frame, scene.taiko_pad_brightness, scale);
        if let Some(command) = skin.level_change_sprite(scene.branch, scale) {
            skin.draw_gameplay_sprite(frame, command);
        }
        skin.draw_gameplay_taiko_labels(frame, scale, course_index, auto_play);
    }
    if !use_hardware_sprite_layer {
        skin.visit_gogo_splash_sprites(scene.gogo_effect, scale, course_index, |command| {
            skin.draw_gameplay_sprite(frame, command)
        });
    }
    let mut dynamic_timings = [0u64; 4];
    skin.draw_gameplay_dynamic_with_timing(
        frame,
        layout,
        scene,
        scale,
        judge_anim,
        use_hardware_sprite_layer,
        separate_dynamic_overlays,
        taiko_flash_composed, // Pads precede labels/combos; missing art retains the fallback.
        &mut dynamic_timings,
    );
    if course_index == 5 && !use_hardware_sprite_layer {
        skin.draw_deferred_hit_effects(frame, scene, scale);
    }
    if !use_hardware_sprite_layer {
        // CActPlayPanelString.Draw returns while Dan_Cert.IsAnimating (curtain
        // and song title): CActPlayPanelString.cs:186.
        let dan_animating = course_index == 5
            && tja_skin::dan_certificate_animating(
                snapshot.dan_current_segment == 0,
                snapshot.dan_segment_elapsed_ms,
            );
        if !dan_animating {
            skin.draw_game_panel_labels(frame, title, genre, now_ms, scale);
        }
        skin.visit_combo_balloon(scene.combo_balloon, scale, &mut |c| {
            skin.draw_gameplay_sprite(frame, c)
        });
        if let Some(hud) = scene.roll_hud.filter(|hud| !hud.kind.is_balloon()) {
            skin.draw_roll_hud(frame, hud, scale);
        }
        skin.visit_judgement_sprites(scene, judge_anim, scale, |command| {
            skin.draw_gameplay_sprite(frame, command)
        });
    }
    if !use_hardware_sprite_layer && !separate_dynamic_overlays {
        skin.draw_kusudama_script(frame, scene.kusudama, scale, scene.gauge, cleared, bpm);
        if let Some(hud) = scene.roll_hud.filter(|hud| hud.kind.is_balloon()) {
            skin.draw_roll_hud(frame, hud, scale);
        }
        if let Some(puchi) = skin.balloon_puchi_sprite(scale, now_ms, bpm) {
            skin.draw_gameplay_sprite(frame, puchi);
        }
        skin.visit_score_rank_sprites(
            &scene.score_rank_elapsed_ms,
            scale,
            course_index,
            |command| skin.draw_gameplay_sprite(frame, command),
        );
    }
    if !use_hardware_sprite_layer {
        skin.draw_score_add(frame, scene.score_add, scene.score_add_elapsed_ms, scale);
    }
    if let Some(times) = stage_times_ns.as_mut() {
        times[2..6].copy_from_slice(&dynamic_timings);
    }
}

pub(super) fn regular_gauge_is_visible(course_index: i32) -> bool {
    !matches!(course_index, 5 | 6)
}

/// `CActPlayPanelString.Draw` returns while `Dan_Cert.IsAnimating`
/// (`CActPlayPanelString.cs:186`): the panel is hidden under the dan curtain
/// and song title.
pub fn dan_panel_visible(course: &tja_core::TjaCourse, t: f64) -> bool {
    if !course.course.is_dan() {
        return true;
    }
    let (segment, elapsed) = course.dan_segment_at(t);
    !tja_skin::dan_certificate_animating(segment == 0, elapsed)
}

// Many parameters: the arguments are read once from the snapshot at the call site; a params struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_skin_notes(
    frame: &mut Frame,
    layout: &tja_render::GameplayLayout,
    skin: &tja_skin::GameSkin,
    skin_notes: &[SkinNote],
    now_ms: f64,
    scale: f32,
    combo: u32,
    note_animation_phase: i64,
    combo_milestone_elapsed_ms: Option<f64>,
    skip_hardware_sprite_notes: bool,
) {
    let anim_row = skin.note_animation_row(combo, note_animation_phase, combo_milestone_elapsed_ms);
    for note in skin_notes.iter().rev() {
        if !skip_hardware_sprite_notes {
            let target_radius = skin.notes_cell_h as f32 * scale / 2.0;
            let head = skin_note_origin(note, layout, now_ms);
            if let Some(mut commands) = skin.note_sprite_commands(
                note.kind,
                anim_row,
                head,
                note.roll_tail,
                target_radius,
                note.roll_body_visible,
                note.fixed_senote,
                layout.show_adlib,
                now_ms as f32,
                note.velocity,
            ) {
                skin.tint_roll_commands(
                    &mut commands,
                    note.kind,
                    note.roll_tint,
                    note.roll_body_visible,
                );
                for command in commands.into_iter().flatten() {
                    if !option_note_is_visible(layout.stealth, command.texture) {
                        continue;
                    }
                    skin.draw_gameplay_sprite(frame, command);
                }
            }
        }
    }
}

pub(super) fn skin_note_origin(
    note: &SkinNote,
    layout: &GameplayLayout,
    now_ms: f64,
) -> (f32, f32) {
    if !note.kind.is_balloon() {
        return (note.x, note.y);
    }
    if now_ms >= note.start_ms && now_ms < note.end_ms {
        (layout.judge_x, layout.note_y)
    } else if now_ms >= note.end_ms {
        note.roll_tail.unwrap_or((note.x, note.y))
    } else {
        (note.x, note.y)
    }
}

pub(super) fn option_note_is_visible(
    stealth: u8,
    texture: tja_skin::GameplaySpriteTexture,
) -> bool {
    stealth == 0
        || (stealth == 1
            && matches!(
                texture,
                tja_skin::GameplaySpriteTexture::Senotes
                    | tja_skin::GameplaySpriteTexture::SenotesExtension
            ))
}

/// One lane-overlay frame: the target, the snapshot, and which layers the
/// caller wants this pass to draw.
pub(super) struct LaneOverlayFrame<'a, 'b, 'c> {
    pub(super) frame: &'a mut Frame<'b>,
    pub(super) snapshot: &'c RenderSnapshot,
    pub(super) skin: Option<&'c mut tja_skin::GameSkin>,
    pub(super) use_hardware_sprite_layer: bool,
    pub(super) separate_dynamic_overlays: bool,
    pub(super) skip_taiko_flash: bool,
    pub(super) stage_times_ns: Option<&'c mut [u64; 6]>,
    pub(super) draw_characters: bool,
}

pub(super) fn render_lane_overlay_frame(params: LaneOverlayFrame) {
    let LaneOverlayFrame {
        frame,
        snapshot,
        skin,
        use_hardware_sprite_layer,
        separate_dynamic_overlays,
        skip_taiko_flash,
        stage_times_ns,
        draw_characters,
    } = params;
    if snapshot.end_seen {
        if let Some(skin) = skin {
            skin.release_kusudama_script();
        }
        return;
    }
    if let Some(skin) = skin {
        skin.set_gameplay_actor_state(&snapshot.scene);
        draw_skin_lane_overlay(
            frame,
            &snapshot.layout,
            skin,
            snapshot,
            &snapshot.scene,
            snapshot.skin_notes.as_ref(),
            snapshot.t,
            snapshot.scale,
            snapshot.judge_frame_origin,
            snapshot.gogo_elapsed_ms,
            snapshot.judge_anim,
            snapshot.panel_title.as_str(),
            snapshot.panel_genre.as_str(),
            snapshot.note_animation_phase,
            snapshot.combo_milestone_elapsed_ms,
            use_hardware_sprite_layer,
            separate_dynamic_overlays,
            skip_taiko_flash,
            stage_times_ns,
            snapshot.course_index,
            snapshot.auto_play,
            snapshot.bpm,
            snapshot.result.cleared,
            draw_characters,
        );
        return;
    }
    let layout = &snapshot.layout;
    let lane_height = layout.note_radius * 2.0 + 24.0;
    frame.fill_rect(
        0.0,
        layout.lane_y - lane_height / 2.0,
        layout.resolution_x,
        lane_height,
        layout.lane_color,
    );
    for x in &snapshot.scene.bars {
        frame.fill_rect(
            *x,
            layout.lane_y - lane_height / 2.0,
            3.0,
            lane_height,
            layout.bar_color,
        );
    }
    for note in snapshot.scene.notes.iter().rev() {
        let color = if note.don {
            layout.note_color_don
        } else {
            layout.note_color_kat
        };
        frame.fill_circle(note.x, note.y, note.radius, color);
    }
}

pub(super) fn draw_dan_lane_overlay(
    frame: &mut Frame,
    snapshot: &RenderSnapshot,
    skin: &mut tja_skin::GameSkin,
) {
    skin.draw_dan_certificate_exams_with_live(
        frame,
        snapshot.scale,
        &snapshot.result.dan_exam_results,
        &snapshot.dan_exam_live,
        snapshot.dan_current_segment,
        snapshot.dan_segment_count,
        snapshot.dan_segment_elapsed_ms,
        snapshot.dan_current_segment == 0,
    );
    // Dan_Cert order: exams, Counter_In/Wait, Counter_Text, Counter_Out, plate.
    skin.draw_dan_certificate_curtain_close(
        frame,
        snapshot.scale,
        snapshot.dan_segment_elapsed_ms,
        snapshot.dan_current_segment == 0,
    );
    if let Some(song) = snapshot
        .result
        .dan_song_results
        .get(snapshot.dan_current_segment)
    {
        skin.draw_dan_song_title(
            frame,
            snapshot.scale,
            &song.title,
            &song.subtitle,
            snapshot.dan_segment_elapsed_ms,
            snapshot.dan_current_segment == 0,
        );
    }
    skin.draw_dan_certificate_curtain_open(
        frame,
        snapshot.scale,
        snapshot.dan_segment_elapsed_ms,
        snapshot.dan_current_segment == 0,
    );
    skin.draw_dan_gameplay_plate_styled(
        frame,
        snapshot.scale,
        snapshot.title.as_str(),
        snapshot
            .result
            .dan_song_results
            .get(snapshot.dan_current_segment)
            .map_or(0, |song| song.tick),
        snapshot
            .result
            .dan_song_results
            .get(snapshot.dan_current_segment)
            .map_or(tja_core::DanTickColor::WHITE, |song| song.tick_color),
        snapshot.t,
    );
}

#[derive(Clone, Copy)]
pub struct GameplayBackgroundSpriteWriter {
    pub(super) layout: tja_skin::StaticGameplayBackgroundSpriteWriter,
}

impl GameplayBackgroundSpriteWriter {
    pub fn write(&self, snapshot: &RenderSnapshot, out: &mut [f32]) -> Option<usize> {
        if crate::gameplay_video::background_layer(snapshot.video.as_ref())
            != crate::gameplay_video::BackgroundLayer::Skin
        {
            return Some(0);
        }
        let mut count = 0;
        self.layout
            .write(
                snapshot.scale,
                snapshot.scene.training_background_ms.unwrap_or(snapshot.t),
                |command| write_note_sprite_command(out, &mut count, command),
            )
            .then_some(count)
    }
}

pub(super) fn valid_result_prewarm_size(width: usize, height: usize) -> bool {
    width > 0
        && height > 0
        && width
            .checked_mul(height)
            .is_some_and(|pixels| pixels <= 4096 * 4096)
}

/// Tower-only UI data must not scan a regular chart on the audio snapshot path.
pub(super) fn tower_floor_state(
    course: &tja_core::TjaCourse,
    t: f64,
    enabled: bool,
) -> (i64, i64, f32) {
    if !enabled {
        return (1, 0, 0.0);
    }
    let current = course.bars.iter().rposition(|bar| bar.time_ms <= t);
    let (floor, progress) = current.map_or((1, 0.0), |index| {
        let start = course.bars[index].time_ms;
        let end = course
            .bars
            .get(index + 1)
            .map_or(course.chart_end_time_ms, |bar| bar.time_ms);
        (
            index as i64 + 1,
            ((t - start) / (end - start).max(1.0)).clamp(0.0, 1.0) as f32,
        )
    });
    (floor, course.bars.len() as i64, progress)
}

pub struct GameplayRenderer {
    pub(super) skin: Option<tja_skin::GameSkin>,
    pub(super) result_skin: Option<tja_skin::ResultSkin>,
    pub(super) ending_skin: Option<tja_skin::ending::EndingSkin>,
    /// Debug builds: force the dan result page (1 = verdict, 2 = details).
    pub(super) debug_result_page: Option<u8>,
    /// The last video frame converted for drawing, keyed by its pixel buffer: a new frame is
    /// converted once, and every later draw of the same picture reuses the texture.
    pub(super) video_texture: Option<(usize, tja_render::Texture)>,
}

impl GameplayRenderer {
    /// Draws the video picture when the snapshot has one for this layer.
    fn draw_video(&mut self, frame: &mut Frame, snapshot: &RenderSnapshot, background: bool) {
        let picture = if background {
            snapshot.background_video()
        } else {
            snapshot.window_video()
        };
        let Some(picture) = picture else { return };
        if picture.width == 0 || picture.height == 0 {
            return;
        }
        let key = picture.rgba.as_ptr() as usize;
        let texture = match &self.video_texture {
            Some((cached, texture)) if *cached == key => texture.clone(),
            _ => {
                let pixels = picture
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| {
                        (u32::from(c[3]) << 24)
                            | (u32::from(c[0]) << 16)
                            | (u32::from(c[1]) << 8)
                            | u32::from(c[2])
                    })
                    .collect();
                let texture = tja_render::Texture::from_argb(
                    picture.width as usize,
                    picture.height as usize,
                    pixels,
                );
                self.video_texture = Some((key, texture.clone()));
                texture
            }
        };
        let (view_w, view_h) = (frame.width as f32, frame.height as f32);
        let (image_w, image_h) = (picture.width as f32, picture.height as f32);
        let source = (picture.width as usize, picture.height as usize);
        if background {
            // CActPlayAVI.Draw: fit the whole picture, centred.
            let ratio = (view_w / image_w).min(view_h / image_h);
            let (w, h) = (image_w * ratio, image_h * ratio);
            texture.blit(
                frame,
                0,
                0,
                source.0,
                source.1,
                (view_w - w) / 2.0,
                (view_h - h) / 2.0,
                w,
                h,
            );
        } else {
            // CActPlayAVI.tWindowDisplay: at most half the screen, bottom centre.
            let ratio = ((view_w / 2.0 - 4.0) / image_w).min((view_h / 2.0 - 4.0) / image_h);
            let (w, h) = (image_w * ratio, image_h * ratio);
            texture.blit(
                frame,
                0,
                0,
                source.0,
                source.1,
                (view_w - w) / 2.0,
                view_h - h,
                w,
                h,
            );
        }
    }

    /// Debug builds: force the dan result page (1 = verdict, 2 = details).
    pub fn set_debug_result_page(&mut self, page: Option<u8>) {
        self.debug_result_page = page;
        self.apply_debug_result_page();
    }

    fn apply_debug_result_page(&mut self) {
        if let (Some(page), Some(skin)) = (self.debug_result_page, self.result_skin.as_mut()) {
            skin.set_debug_dan_page(page);
        }
    }
    pub fn configure_training(&mut self, directory: Option<&std::path::Path>) {
        if let (Some(skin), Some(root)) = (self.skin.as_mut(), directory) {
            skin.activate_training(root);
        }
    }

    pub fn configure_play_options(&mut self, options: &tja_skin::play_options::PlayOptions) {
        if let Some(skin) = self.skin.as_mut() {
            skin.configure_play_options(options);
        }
        if let Some(skin) = self.result_skin.as_mut() {
            skin.configure_play_options(options);
        }
    }
    pub fn prewarm_result(&mut self, width: usize, height: usize, snapshot: &RenderSnapshot) {
        if !valid_result_prewarm_size(width, height) {
            return;
        }
        if let Some(result) = self.result_skin.as_mut() {
            let mut scratch = vec![0; width * height];
            result.prewarm(
                &mut Frame::new(&mut scratch, width, height),
                snapshot.scale,
                snapshot.title.as_str(),
                snapshot.course_index,
                snapshot.course_level,
                snapshot.auto_play,
            );
        }
    }

    pub fn background_sprite_writer(&self) -> Option<GameplayBackgroundSpriteWriter> {
        self.skin
            .as_ref()?
            .static_gameplay_background_sprite_writer()
            .map(|layout| GameplayBackgroundSpriteWriter { layout })
    }

    pub fn skip_result_animation(&mut self, gauge: f64) {
        if let Some(skin) = &mut self.result_skin {
            skin.skip_animation(gauge);
        }
    }

    /// Latest `results_dan` input. Returns true when the result should close.
    pub fn dan_result_action(&mut self, action: tja_skin::dan_result::DanResultAction) -> bool {
        self.result_skin
            .as_mut()
            .is_some_and(|skin| skin.dan_result_action(action))
    }

    pub fn has_modern_dan_result(&self) -> bool {
        self.result_skin
            .as_ref()
            .is_some_and(tja_skin::ResultSkin::has_modern_dan_result)
    }

    /// Keep mutable Lua backdrop updates outside Session's realtime audio lock.
    /// Android's per-vsync GPU collector uses this independent skin instance;
    /// the audio pump only lends it an immutable, audio-clocked snapshot.
    pub fn write_background_hardware_sprites(
        &mut self,
        snapshot: &RenderSnapshot,
        out: &mut [f32],
    ) -> Option<usize> {
        let skin = self.skin.as_mut()?;
        skin.set_gameplay_actor_state(&snapshot.scene);
        // No background sprites while the video layer is on: the caller then keeps the CPU background raster, which
        // draws the video or black (same decision as every other path, `gameplay_video::background_layer`).
        if crate::gameplay_video::background_layer(snapshot.video.as_ref())
            != crate::gameplay_video::BackgroundLayer::Skin
        {
            return Some(0);
        }
        let mut count = 0;
        skin.write_gameplay_backdrop_sprites(
            snapshot.scale,
            snapshot.t,
            snapshot.scene.gauge,
            snapshot.result.cleared,
            snapshot.bpm,
            |command| write_note_sprite_command(out, &mut count, command),
        )
        .then_some(count)
    }

    pub fn new(skin_dir: Option<&std::path::Path>) -> Self {
        let scene = skin_dir
            .and_then(|dir| tja_skin::scene::SkinScene::load(dir, &[], 0).ok())
            .unwrap_or_default();
        Self::new_with_scene(skin_dir, &scene)
    }

    pub fn new_with_scene(
        skin_dir: Option<&std::path::Path>,
        scene: &tja_skin::scene::SkinScene,
    ) -> Self {
        Self::new_with_scene_packs(skin_dir, scene, None, None)
    }

    pub fn new_with_scene_packs(
        skin_dir: Option<&std::path::Path>,
        scene: &tja_skin::scene::SkinScene,
        notes_pack: Option<u32>,
        judges_pack: Option<u32>,
    ) -> Self {
        Self {
            skin: skin_dir.and_then(|dir| {
                tja_skin::GameSkin::load_with_scene_packs(dir, scene, notes_pack, judges_pack).ok()
            }),
            result_skin: skin_dir
                .and_then(|dir| tja_skin::ResultSkin::load_with_packs(dir, judges_pack).ok()),
            ending_skin: skin_dir
                .filter(|dir| tja_skin::ending::EndingSkin::available(dir))
                .map(tja_skin::ending::EndingSkin::new),
            debug_result_page: None,
            video_texture: None,
        }
    }

    pub fn render(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        snapshot: &RenderSnapshot,
    ) {
        let mut frame = Frame::new(pixels, width, height);
        self.render_frame(&mut frame, snapshot);
    }

    /// Record the same complete gameplay composition into a GPU command list.
    /// The drawing code is shared with [`Self::render`], so content, order and
    /// blending cannot drift between the CPU and GPU paths.
    pub fn render_gpu(
        &mut self,
        recorder: &mut tja_render::gpu::GpuFrameRecorder,
        snapshot: &RenderSnapshot,
    ) {
        let mut frame = Frame::new_gpu(recorder, 0.0, 0.0);
        self.render_frame(&mut frame, snapshot);
    }

    /// Parity harness: one drawing pass feeds the GPU command list and the CPU
    /// rasterizer, so both outputs share the exact same animation state.
    pub fn render_gpu_tee(
        &mut self,
        recorder: &mut tja_render::gpu::GpuFrameRecorder,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        snapshot: &RenderSnapshot,
    ) {
        let mut frame = Frame::new_gpu_tee(recorder, pixels, width, height, 0.0, 0.0);
        self.render_frame(&mut frame, snapshot);
    }

    fn render_frame(&mut self, frame: &mut Frame, snapshot: &RenderSnapshot) {
        if snapshot.end_seen {
            self.ending_skin = None;
            if let Some(skin) = self.skin.as_mut() {
                skin.release_kusudama_script();
            }
            self.apply_debug_result_page();
            if let Some(result_skin) = self.result_skin.as_mut() {
                result_skin.set_previous_dan_status(snapshot.previous_dan_status);
                result_skin.draw(
                    frame,
                    snapshot.scale,
                    &snapshot.result,
                    snapshot.title.as_str(),
                    snapshot.course_index,
                    snapshot.course_level,
                    snapshot.result_elapsed_ms,
                    snapshot.auto_play,
                    snapshot.tower_type.as_deref(),
                    snapshot.tower_current_floor,
                    snapshot.tower_total_floors,
                );
            } else {
                frame.fill(0);
            }
            return;
        }
        // CStagePlayDrumsScreen.cs:443-451: while the video layer is on, the background is the video or black.
        let layer = crate::gameplay_video::background_layer(snapshot.video.as_ref());
        let lane_alpha = snapshot
            .video
            .as_ref()
            .map_or(255, |video| video.lane_alpha);
        if layer == crate::gameplay_video::BackgroundLayer::Black {
            frame.fill(0xFF00_0000);
        }
        if layer == crate::gameplay_video::BackgroundLayer::Picture {
            self.draw_video(frame, snapshot, true);
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.set_gameplay_actor_state(&snapshot.scene);
            if layer == crate::gameplay_video::BackgroundLayer::Skin {
                skin.draw_game_background_for_course(
                    frame,
                    snapshot.layout.background_color,
                    snapshot.scale,
                    snapshot.t,
                    snapshot.scene.gauge,
                    snapshot.result.cleared,
                    snapshot.bpm,
                    snapshot.scene.gogo,
                    snapshot.course_index,
                );
            }
            skin.set_lane_background_opacity(lane_alpha);
            skin.draw_gameplay_static_foreground(
                frame,
                &snapshot.layout,
                snapshot.scale,
                snapshot.title.as_str(),
                snapshot.genre.as_str(),
                snapshot.course_index,
                snapshot.auto_play,
            );
            if snapshot.course_index == 6 {
                skin.draw_tower_gameplay(
                    frame,
                    snapshot.scale,
                    snapshot.t,
                    snapshot.tower_current_floor,
                    snapshot.tower_total_floors,
                    snapshot.tower_floor_progress,
                    snapshot.tower_type.as_deref(),
                    snapshot.result.tower_lives_remaining,
                    snapshot.result.tower_lives_max,
                    snapshot.tower_miss_elapsed_ms,
                );
            }
            render_lane_overlay_frame(LaneOverlayFrame {
                frame,
                snapshot,
                skin: Some(skin),
                use_hardware_sprite_layer: false,
                separate_dynamic_overlays: false,
                skip_taiko_flash: false,
                stage_times_ns: None,
                draw_characters: true,
            });
            skin.set_lane_background_opacity(255);
            if let (Some(ending), Some(elapsed)) =
                (&mut self.ending_skin, snapshot.ending_elapsed_ms)
            {
                if let Err(error) = ending.draw(
                    frame,
                    snapshot.scale,
                    elapsed,
                    &snapshot.result,
                    snapshot.course_index,
                ) {
                    eprintln!("TjaEnding: {error}");
                }
            }
        } else {
            draw_gameplay(frame, &snapshot.layout, &snapshot.scene);
        }
        // CStagePlayDrumsScreen.cs:514-515: the small window after the lane.
        self.draw_video(frame, snapshot, false);
    }

    pub fn render_static_foreground(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        snapshot: &RenderSnapshot,
    ) {
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        if snapshot.end_seen {
            self.ending_skin = None;
            if let Some(skin) = self.skin.as_mut() {
                skin.release_kusudama_script();
            }
            return;
        }
        if snapshot.ending_elapsed_ms.is_none() {
            if let Some(skin) = self.skin.as_mut() {
                skin.set_lane_background_opacity(
                    snapshot
                        .video
                        .as_ref()
                        .map_or(255, |video| video.lane_alpha),
                );
                skin.draw_gameplay_static_foreground(
                    &mut frame,
                    &snapshot.layout,
                    snapshot.scale,
                    snapshot.title.as_str(),
                    snapshot.genre.as_str(),
                    snapshot.course_index,
                    snapshot.auto_play,
                );
                skin.set_lane_background_opacity(255);
            }
        }
        if let (Some(ending), Some(elapsed)) = (&mut self.ending_skin, snapshot.ending_elapsed_ms) {
            if let Err(error) = ending.draw(
                &mut frame,
                snapshot.scale,
                elapsed,
                &snapshot.result,
                snapshot.course_index,
            ) {
                eprintln!("TjaEnding: {error}");
            }
        }
        self.draw_video(&mut frame, snapshot, false);
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn render_taiko(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        course_index: i32,
        auto_play: bool,
        scale: f32,
        labels_only: bool,
    ) {
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        if let Some(skin) = self.skin.as_mut() {
            if labels_only {
                skin.draw_gameplay_taiko_labels(&mut frame, scale, course_index, auto_play);
            } else {
                skin.draw_gameplay_taiko_foreground(&mut frame, scale, course_index, auto_play);
            }
        }
    }

    pub fn render_judge_meter(
        &self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        counts: [i64; 4],
        scale: f32,
    ) {
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        if let Some(skin) = self.skin.as_ref() {
            skin.draw_judge_meter(
                &mut frame, counts[0], counts[1], counts[2], counts[3], scale,
            );
        }
    }

    // Many parameters: the flat shape matches the JNI render entry points (pixels, size, snapshot).
    #[allow(clippy::too_many_arguments)]
    pub fn render_panel(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        title: &str,
        genre: &str,
        now_ms: f64,
        scale: f32,
        shown: bool,
    ) {
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        if shown {
            if let Some(skin) = self.skin.as_mut() {
                skin.draw_game_panel_labels(&mut frame, title, genre, now_ms, scale);
            }
        }
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn render_background(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        origin_y: f32,
        snapshot: &RenderSnapshot,
        actors_only: bool,
        characters_only: bool,
    ) {
        let mut frame = Frame::new_viewport(pixels, width, height, 0.0, origin_y);
        frame.fill(0);
        let layer = crate::gameplay_video::background_layer(snapshot.video.as_ref());
        // The character and actor layers are transparent overlays drawn above the background
        // (C# actChara.Draw / actDancer.Draw on their own textures), never a background of their
        // own: a video there would be an opaque full-screen copy of the picture over every layer
        // below.
        if !actors_only && !characters_only {
            if layer == crate::gameplay_video::BackgroundLayer::Black {
                frame.fill(0xFF00_0000);
            }
            if layer == crate::gameplay_video::BackgroundLayer::Picture {
                self.draw_video(&mut frame, snapshot, true);
            }
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.set_gameplay_actor_state(&snapshot.scene);
            if characters_only {
                skin.draw_gameplay_characters(
                    &mut frame,
                    snapshot.scale,
                    snapshot.t,
                    snapshot.scene.gauge,
                    snapshot.result.cleared,
                    snapshot.bpm,
                    snapshot.scene.gogo,
                );
                return;
            }
            if actors_only {
                skin.draw_gameplay_background_actors(
                    &mut frame,
                    snapshot.scale,
                    snapshot.t,
                    snapshot.scene.gauge,
                    snapshot.result.cleared,
                    snapshot.bpm,
                    snapshot.scene.gogo,
                );
                return;
            }
            if snapshot.course_index == 6 {
                if layer != crate::gameplay_video::BackgroundLayer::Black {
                    frame.fill(snapshot.layout.background_color);
                }
                skin.draw_tower_gameplay(
                    &mut frame,
                    snapshot.scale,
                    snapshot.t,
                    snapshot.tower_current_floor,
                    snapshot.tower_total_floors,
                    snapshot.tower_floor_progress,
                    snapshot.tower_type.as_deref(),
                    snapshot.result.tower_lives_remaining,
                    snapshot.result.tower_lives_max,
                    snapshot.tower_miss_elapsed_ms,
                );
            } else if layer == crate::gameplay_video::BackgroundLayer::Skin {
                skin.draw_game_background_for_course(
                    &mut frame,
                    snapshot.layout.background_color,
                    snapshot.scale,
                    snapshot.t,
                    snapshot.scene.gauge,
                    snapshot.result.cleared,
                    snapshot.bpm,
                    snapshot.scene.gogo,
                    snapshot.course_index,
                );
            }
        } else if layer == crate::gameplay_video::BackgroundLayer::Skin {
            frame.fill(snapshot.layout.background_color);
        }
    }
}

pub struct LaneRenderer {
    pub(super) skin: Option<tja_skin::GameSkin>,
}

impl LaneRenderer {
    pub fn configure_training(&mut self, directory: Option<&std::path::Path>) {
        if let (Some(skin), Some(root)) = (self.skin.as_mut(), directory) {
            skin.activate_training(root);
        }
    }

    pub fn new(skin_dir: Option<&std::path::Path>) -> Self {
        let scene = skin_dir
            .and_then(|dir| tja_skin::scene::SkinScene::load(dir, &[], 0).ok())
            .unwrap_or_default();
        Self::new_with_scene(skin_dir, &scene)
    }

    pub fn new_with_scene(
        skin_dir: Option<&std::path::Path>,
        scene: &tja_skin::scene::SkinScene,
    ) -> Self {
        Self::new_with_scene_packs(skin_dir, scene, None, None)
    }

    pub fn new_with_scene_packs(
        skin_dir: Option<&std::path::Path>,
        scene: &tja_skin::scene::SkinScene,
        notes_pack: Option<u32>,
        judges_pack: Option<u32>,
    ) -> Self {
        Self {
            skin: skin_dir.and_then(|dir| {
                tja_skin::GameSkin::load_with_scene_packs(dir, scene, notes_pack, judges_pack).ok()
            }),
        }
    }

    pub fn render(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        origin_y: f32,
        snapshot: &RenderSnapshot,
    ) {
        let mut frame = Frame::new_viewport(pixels, width, height, 0.0, origin_y);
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

    pub fn render_with_timings(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        origin_y: f32,
        snapshot: &RenderSnapshot,
        stage_times_ns: &mut [u64; 6],
    ) {
        let mut frame = Frame::new_viewport(pixels, width, height, 0.0, origin_y);
        frame.fill(0);
        render_lane_overlay_frame(LaneOverlayFrame {
            frame: &mut frame,
            snapshot,
            skin: self.skin.as_mut(),
            use_hardware_sprite_layer: false,
            separate_dynamic_overlays: false,
            skip_taiko_flash: false,
            stage_times_ns: Some(stage_times_ns),
            draw_characters: true,
        });
    }

    /// Render the software lane without effects that Android composites in its
    /// transparent Canvas overlay.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn render_with_separate_dynamic_overlays(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        origin_y: f32,
        snapshot: &RenderSnapshot,
        skip_taiko_flash: bool,
        stage_times_ns: &mut [u64; 6],
    ) {
        let mut frame = Frame::new_viewport(pixels, width, height, 0.0, origin_y);
        frame.fill(0);
        render_lane_overlay_frame(LaneOverlayFrame {
            frame: &mut frame,
            snapshot,
            skin: self.skin.as_mut(),
            use_hardware_sprite_layer: false,
            separate_dynamic_overlays: true,
            skip_taiko_flash,
            stage_times_ns: Some(stage_times_ns),
            draw_characters: true,
        });
    }

    pub fn render_with_hardware_sprites(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        origin_y: f32,
        snapshot: &RenderSnapshot,
        stage_times_ns: &mut [u64; 6],
    ) {
        let mut frame = Frame::new_viewport(pixels, width, height, 0.0, origin_y);
        frame.fill(0);
        render_lane_overlay_frame(LaneOverlayFrame {
            frame: &mut frame,
            snapshot,
            skin: self.skin.as_mut(),
            use_hardware_sprite_layer: true,
            separate_dynamic_overlays: false,
            skip_taiko_flash: false,
            stage_times_ns: Some(stage_times_ns),
            draw_characters: false,
        });
    }
}
