use super::*;

impl GameSkin {
    /// Draw the retained gameplay foreground without the animated background.
    ///
    /// Android composites this transparent layer above the independently
    /// refreshed Script.lua background. The lane itself remains in the live
    /// overlay because GOGO state, notes and hit effects change with the
    /// audio clock.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_static_foreground(
        &mut self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        gs: f32,
        _title: &str,
        _genre: &str,
        course_index: i32,
        _auto_play: bool,
    ) {
        // OpenTaiko calls DrawBackSymbol from CActImplLaneTaiko before
        // painting the lane background. Keep the large difficulty mark in
        // this retained foreground so it stays above the animated backdrop.
        if course_index < 5 {
            self.draw_course_symbol_back(frame, course_index, gs);
        }

        let fallback_lane_height = layout.note_radius * 2.0 + 24.0;
        let lane_x = self.lane_pos.0 * gs;
        let lane_top = self.lane_pos.1 * gs;
        let lane_texture = self.lane.as_ref().or(self.lane_gogo.as_ref());
        let (lane_left, lane_top, lane_width, lane_height) = match lane_texture {
            Some(lane) => (
                lane_x,
                lane_top,
                lane.width as f32 * gs,
                lane.height as f32 * gs,
            ),
            None => (
                0.0,
                layout.lane_y - fallback_lane_height / 2.0,
                layout.resolution_x,
                fallback_lane_height,
            ),
        };
        match self.lane.as_ref().or(self.lane_gogo.as_ref()) {
            // An opaque base is drawn by the lane underlay of the same frame with
            // nBGAlpha (visit_lane_underlay_sprites_with_branch); a second copy here
            // would make it opaque while a video shows (C# draws it once).
            Some(lane) if lane.opaque => {}
            Some(lane) => {
                let opacity = f32::from(self.lane_background_opacity) / 255.0;
                if opacity >= 1.0 {
                    lane.blit(
                        frame,
                        0,
                        0,
                        lane.width,
                        lane.height,
                        lane_left,
                        lane_top,
                        lane_width,
                        lane_height,
                    )
                } else {
                    lane.blit_with_opacity(
                        frame,
                        0,
                        0,
                        lane.width,
                        lane.height,
                        lane_left,
                        lane_top,
                        lane_width,
                        lane_height,
                        opacity,
                    )
                }
            }
            None => frame.fill_rect(
                lane_left,
                lane_top,
                lane_width,
                lane_height,
                layout.lane_color,
            ),
        }
        if let Some(sub) = self.lane_sub.as_ref().filter(|sub| !sub.opaque) {
            sub.blit(
                frame,
                0,
                0,
                sub.width,
                sub.height,
                self.lane_sub_pos.0 * gs,
                self.lane_sub_pos.1 * gs,
                sub.width as f32 * gs,
                sub.height as f32 * gs,
            );
        }
        // The frame follows the live lane underlay so
        // flashes/GOGO cannot tint its border. They precede notes in both paths.

        // The judge frame follows the live note origin (#JPOSSCROLL), so it
        // belongs to the dynamic lane/sprite layer, not this retained bitmap.
    }

    /// CStage draws Mtaiko after scrolling chips and before combo/score.
    pub fn draw_gameplay_taiko_foreground(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        course_index: i32,
        auto_play: bool,
    ) {
        let background = match course_index {
            5 => self
                .dan_taiko_background
                .as_ref()
                .or(self.taiko_background.as_ref()),
            6 => self
                .tower_taiko_background
                .as_ref()
                .or(self.taiko_background.as_ref()),
            _ => self.taiko_background.as_ref(),
        };
        if let Some(background) = background {
            let (x, y) = self.taiko_background_pos;
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                x * gs,
                y * gs,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
        }
        self.draw_taiko(frame, false, false, gs);
        self.draw_gameplay_taiko_labels(frame, gs, course_index, auto_play);
    }

    pub fn configure_gauge_for_course(&mut self, course: &tja_core::TjaCourse) {
        self.dan_gauge_active =
            course.course.is_dan() && self.dan_gauge[..2].iter().all(Option::is_some);
        self.gauge_type = course.gauge_type;
        self.gauge_norma =
            tja_core::engine::clear_gauge_threshold(course.course.index, course.level) as f32;
        if self.dan_gauge_active {
            self.gauge_type = tja_core::GaugeType::Normal;
            if let Some(gauge) = course
                .dan_songs
                .iter()
                .flat_map(|song| &song.exams)
                .find(|exam| exam.kind == tja_core::DanExamType::Gauge && exam.red_value >= 0)
            {
                self.gauge_norma = gauge.red_value as f32;
            }
        }
    }

    /// The chart's folder, whose `Dan_Plate.png` the v0.5.3 dan certificate shows (Dan_Cert.cs:323).
    pub fn set_dan_course_dir(&mut self, dir: Option<&std::path::Path>) {
        self.dan_certificate_exams.set_course_dir(dir);
    }

    /// `TjaPocket_SkinFormat=opentaiko-0.5`; the 0.7 format follows OpenTaiko 0.7.0.7 instead.
    pub fn is_legacy_format(&self) -> bool {
        self.format == crate::config::SkinFormat::OpenTaiko05
    }

    /// The game panel's genre during a dan. v0.5.3 passes the dan dojo name for every medley song
    /// (Dan_Cert.cs:93, CLang 101 "段位道場"), which the reference shows beside the stage counter
    /// (ref-053 D2); the 0.7 path keeps the medley song's genre.
    pub fn dan_panel_genre(&self, medley_genre: &str) -> String {
        if self.is_legacy_format() {
            "段位道場".to_owned()
        } else {
            medley_genre.to_owned()
        }
    }

    pub fn configure_course(&mut self, course: &tja_core::TjaCourse) {
        self.configure_gauge_for_course(course);
        self.course_is_dan = course.course.is_dan();
        if course.course.index == 5 && !self.dan_background_active {
            if let Some(script) = self
                .dan_background_up_path
                .as_deref()
                .and_then(|path| LuaScript::load(path).ok())
            {
                self.background_up_script = Some(script);
                self.background_down_script = self
                    .dan_background_down_path
                    .as_deref()
                    .and_then(|path| LuaScript::load(path).ok());
                self.background_down_legacy = false;
                self.background_up_script_textures.clear();
                self.background_down_script_textures.clear();
                self.background_sprite_assets.clear();
                self.background_up_sprite_slots.clear();
                self.background_down_sprite_slots.clear();
                self.mob_sprite_slots.clear();
                self.mob_sprite_stream_disabled = true;
                self.background_up_script_last_ms = None;
                self.background_down_script_last_ms = None;
                self.background_sprite_stream_disabled = true;
                self.static_background_sprite_stream_enabled = false;
                self.gameplay_background_cache = None;
                self.gameplay_background_overlay_cache = None;
                self.dan_background_active = true;
            }
        }
    }

    pub fn configure_play_options(&mut self, options: &play_options::PlayOptions) {
        self.mod_icons.configure(options);
    }

    pub fn draw_gameplay_taiko_labels(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        course_index: i32,
        auto_play: bool,
    ) {
        self.draw_course_symbol(frame, course_index, gs);
        self.draw_nameplate(frame, gs);
        self.mod_icons
            .draw(frame, self.auto_icon_pos, gs, auto_play);
    }

    /// Draw the gameplay pixels that follow the audio clock. The Android
    /// shell composites this compact layer over the retained full-resolution
    /// scene, keeping score, gauge, hit feedback, and notes independent from
    /// the expensive background upload.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_dynamic(
        &self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        scene: &tja_render::SceneState,
        gs: f32,
        judge_anim: Option<(usize, f32)>,
    ) {
        let mut unused_timings = [0u64; 4];
        self.draw_gameplay_dynamic_with_timing(
            frame,
            layout,
            scene,
            gs,
            judge_anim,
            false,
            false,
            false,
            &mut unused_timings,
        );
    }

    #[allow(clippy::too_many_arguments)]
    /// A dan stage on the 0.5 format follows v0.5.3's draw order and the 0.7 path keeps its own.
    pub fn legacy_dan_active(&self) -> bool {
        self.course_is_dan && self.legacy_format
    }

    fn draw_hit_effects(&self, frame: &mut Frame, scene: &tja_render::SceneState, gs: f32) {
        if scene.hit_effects.is_empty() {
            self.draw_hit_effect(
                frame,
                scene.hit_effect_elapsed_ms,
                scene.hit_effect_column,
                gs,
            );
        } else {
            for effect in &scene.hit_effects {
                self.draw_hit_effect(frame, effect.elapsed_ms, effect.column, gs);
            }
        }
    }

    /// The hit effects of a legacy dan stage, drawn after Dan_Cert's rows: CStage演奏ドラム画面.cs:509
    /// draws the dan plate before the chip effects at :525, so the soul row is not covered by an explosion.
    pub fn draw_deferred_hit_effects(
        &self,
        frame: &mut Frame,
        scene: &tja_render::SceneState,
        gs: f32,
    ) {
        if self.legacy_dan_active() {
            self.draw_hit_effects(frame, scene, gs);
        }
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_gameplay_dynamic_with_timing(
        &self,
        frame: &mut Frame,
        layout: &tja_render::GameplayLayout,
        scene: &tja_render::SceneState,
        gs: f32,
        _judge_anim: Option<(usize, f32)>,
        skip_hardware_sprites: bool,
        skip_fireworks: bool,
        skip_taiko_flash: bool,
        timings_ns: &mut [u64; 4],
    ) {
        let stage_start = Instant::now();
        if !skip_hardware_sprites
            && !skip_taiko_flash
            && !self.draw_taiko_flash(frame, scene.taiko_pad_brightness, gs)
        {
            let flash = scene.don_flash || scene.kat_flash;
            let flash_grow = if flash { 14.0 } else { 0.0 };
            frame.fill_circle(
                layout.drum_cx,
                layout.drum_cy,
                layout.drum_radius + flash_grow / 2.0,
                layout.drum_rim_color,
            );
            let face_color = if flash {
                tja_render::blend_colors(layout.drum_face_color, 0xFF, 0xD0, 0x60, 0.45)
            } else {
                layout.drum_face_color
            };
            frame.fill_circle(
                layout.drum_cx,
                layout.drum_cy,
                layout.drum_radius - 14.0 + flash_grow,
                face_color,
            );
        }
        timings_ns[0] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let stage_start = Instant::now();
        if !skip_hardware_sprites {
            let combo_guide = scene.combo_guide_index();
            let combo = layout.displayed_combo(scene.combo);
            if combo > 0 && !self.draw_combo(frame, combo, gs, scene.combo_animation, combo_guide) {
                let (cx, cy, cs) = (layout.combo_x, layout.combo_y, 4.0);
                for (ox, oy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
                    draw_decimal(frame, combo, cx + ox, cy + oy, cs, 0xFF000000);
                }
                draw_decimal(frame, combo, cx, cy, cs, 0xFFFFFFFF);
            }
            self.draw_score(frame, scene.score, scene.score_pulse_elapsed_ms, gs);
            if let Some(actor) = scene
                .balloon_actor
                .filter(|a| a.phase == 1 && a.kind != tja_core::NoteType::Kusudama)
            {
                if let Some(cmd) = self.balloon_rainbow_sprite(actor.elapsed_ms, gs) {
                    self.draw_gameplay_sprite(frame, cmd);
                }
            }
            if !skip_fireworks {
                for flight in &scene.firework_flights {
                    self.visit_fireworks(flight, gs, &mut |command| {
                        self.draw_gameplay_sprite(frame, command);
                        true
                    });
                }
            }
            if !self.legacy_dan_active() {
                self.draw_hit_effects(frame, scene, gs);
            }
        }
        timings_ns[1] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let stage_start = Instant::now();
        if !skip_hardware_sprites {
            for flying in &scene.flying_notes {
                self.draw_flying_note(frame, flying.elapsed_ms, flying.column, gs);
            }
        }
        timings_ns[2] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;

        let stage_start = Instant::now();
        if !skip_hardware_sprites {
            for impact in &scene.hit_impacts {
                for command in self.hit_impact_sprites(impact, gs).into_iter().flatten() {
                    self.draw_gameplay_sprite(frame, command);
                }
            }
        }
        timings_ns[3] = stage_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }

    /// Draw one OpenTaiko FlyingNotes sprite between its configured start and
    /// endpoint. Current packs choose the source row in Definition.json;
    /// the legacy combined sheet uses row three.
    pub fn draw_flying_note(
        &self,
        frame: &mut Frame,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> bool {
        let Some(command) = self.flying_note_sprite(elapsed_ms, note_column, gs) else {
            return false;
        };
        self.draw_gameplay_sprite(frame, command)
    }

    pub fn flying_note_sprite(
        &self,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        let duration_ms = 140.0 * self.flying_notes_timer_ms.max(1.0);
        if !(0.0..=duration_ms).contains(&elapsed_ms) {
            return None;
        }
        let progress = (elapsed_ms / duration_ms).clamp(0.0, 1.0);
        let x = self.flying_notes_start.0
            + (self.flying_notes_endpoint.0 - self.flying_notes_start.0) * progress;
        let y = self.flying_notes_start.1
            + (self.flying_notes_endpoint.1 - self.flying_notes_start.1) * progress
            - (progress * std::f32::consts::PI).sin() * self.flying_notes_sine;
        let cell_w = self.notes_cell_w as usize;
        let cell_h = self.notes_cell_h as usize;
        let (texture, slot, source_x) = if note_column == 0 {
            (self.swap.as_ref()?, GameplaySpriteTexture::Swap, 0)
        } else {
            (
                &self.notes,
                GameplaySpriteTexture::Notes,
                note_column.saturating_mul(cell_w),
            )
        };
        let rows = texture.height / cell_h.max(1);
        let source_y = cell_h.saturating_mul(self.flying_notes_frame.min(rows.saturating_sub(1)));
        if cell_w == 0
            || cell_h == 0
            || source_x + cell_w > texture.width
            || source_y + cell_h > texture.height
        {
            return None;
        }
        let width = cell_w as f32 * gs;
        let height = cell_h as f32 * gs;
        Some(GameplaySpriteDraw {
            texture: slot,
            dynamic_texture_index: None,
            source: (source_x, source_y, cell_w, cell_h),
            destination: (x * gs - width / 2.0, y * gs - height / 2.0, width, height),
            opacity: 1.0,
            tint: 0xFFFF_FFFF,
            anchor_time_ms: 0.0,
            velocity: (0.0, 0.0),
            rotation_degrees: 0.0,
            flip_x: false,
            blend_mode: BlendMode::Normal,
        })
    }

    /// Legacy CActLaneTaiko: one active face sequence, 0..14 at 20ms.
    pub fn hit_face_sprite(
        &self,
        impact: &tja_render::HitImpactDraw,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        let tick = impact.face_frame?.min(14);
        let kind = usize::from(impact.good) * 2 + usize::from(impact.big);
        let mut index = kind * 15 + tick;
        if self.hit_faces.get(index)?.is_none() && impact.big {
            index -= 15;
        }
        let texture = self.hit_faces.get(index)?.as_ref()?;
        let (w, h) = (texture.width as f32 * gs, texture.height as f32 * gs);
        let mut command = static_gameplay_sprite(
            GameplaySpriteTexture::HitFace,
            (0, 0, texture.width, texture.height),
            (
                self.hit_face_center.0 * gs + impact.position_offset.0 - w / 2.0,
                self.hit_face_center.1 * gs + impact.position_offset.1 - h / 2.0,
                w,
                h,
            ),
            1.0,
        );
        command.dynamic_texture_index = Some(index as u16);
        Some(command)
    }

    /// CActImplFireworks: seven 25ms frames at the judge point and the
    /// additional big-note burst (0..9, 20ms) from the original skin.
    pub fn hit_impact_sprites(
        &self,
        impact: &tja_render::HitImpactDraw,
        gs: f32,
    ) -> [Option<GameplaySpriteDraw>; 2] {
        let mut commands = [None; 2];
        let (x, y) = (
            self.hit_explosion_pos.0 * gs + impact.position_offset.0,
            self.hit_explosion_pos.1 * gs + impact.position_offset.1,
        );
        if let (Some(texture), Some(tick)) = (&self.hit_explosion, impact.small_frame) {
            let w = texture.width / 7;
            // CActImplFireworks.cs:137-140 uses two rows for square-frame
            // note packs and the legacy four rows otherwise.
            let rows = if self.modern_notes_pack
                && w > 0
                && (texture.height as f64 / w as f64).round_ties_even() <= 2.0
            {
                2
            } else {
                4
            };
            let h = texture.height / rows;
            if w > 0 && h > 0 {
                let row = usize::from(impact.big && rows == 4) * 2 + usize::from(impact.good);
                let mut draw = animated_gameplay_sprite(
                    GameplaySpriteTexture::HitExplosion,
                    (tick.min(6) * w, row * h, w, h),
                    (x, y, w as f32 * gs, h as f32 * gs),
                    1.0,
                    0.0,
                    (0.0, 0.0),
                    0.0,
                    false,
                );
                draw.blend_mode = self.hit_explosion_blend;
                commands[0] = Some(draw);
            }
        }
        if let (Some(texture), Some(tick)) = (&self.hit_explosion_big, impact.big_frame) {
            let ratio = 0.5 + tick.min(9) as f32 * 0.5 / 10.0;
            let (w, h) = (texture.width as f32 * gs, texture.height as f32 * gs);
            let mut draw = animated_gameplay_sprite(
                GameplaySpriteTexture::HitExplosionBig,
                (0, 0, texture.width, texture.height),
                (
                    x - w * (ratio - 1.0) / 2.0,
                    y - h * (ratio - 1.0) / 2.0,
                    w * ratio,
                    h * ratio,
                ),
                1.0,
                0.0,
                (0.0, 0.0),
                0.0,
                false,
            );
            draw.blend_mode = self.hit_explosion_big_blend;
            commands[1] = Some(draw);
        }
        commands
    }

    /// Draw OpenTaiko's CActImplChipEffects pair: the soul-gauge explosion
    /// sheet and the yellow/white note-column chip sprite at its endpoint.
    pub fn draw_hit_effect(
        &self,
        frame: &mut Frame,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> bool {
        let commands = self.hit_effect_sprites(elapsed_ms, note_column, gs);
        let mut drawn = false;
        for command in commands.into_iter().flatten() {
            drawn |= self.draw_gameplay_sprite(frame, command);
        }
        drawn
    }

    pub fn hit_effect_sprites(
        &self,
        elapsed_ms: f32,
        note_column: usize,
        gs: f32,
    ) -> [Option<GameplaySpriteDraw>; 2] {
        if !(0.0..=408.0).contains(&elapsed_ms) {
            return [None, None];
        }
        let (x, y) = self.flying_notes_endpoint;
        let mut commands = [None, None];
        let (flash_w, flash_h) = self.notes_flash_cell;
        if let Some(explosion) = &self.soul_explosion {
            let available_frames = (explosion.width / flash_w.max(1) as usize).max(1);
            let frame_count = self.notes_flash_frames.min(available_frames).max(1);
            let timer = self.notes_flash_timer_ms.max(1.0);
            let explosion_active = elapsed_ms < timer * frame_count as f32;
            let frame_index = ((elapsed_ms / timer) as usize).min(frame_count - 1);
            if explosion_active
                && flash_w > 0
                && flash_h > 0
                && frame_index * flash_w as usize + flash_w as usize <= explosion.width
                && flash_h as usize <= explosion.height
            {
                let width = flash_w as f32 * gs;
                let height = flash_h as f32 * gs;
                commands[0] = Some(GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::SoulExplosion,
                    dynamic_texture_index: None,
                    source: (
                        frame_index * flash_w as usize,
                        0,
                        flash_w as usize,
                        flash_h as usize,
                    ),
                    destination: (x * gs - width / 2.0, y * gs - height / 2.0, width, height),
                    opacity: 1.0,
                    tint: 0xFFFF_FFFF,
                    anchor_time_ms: 0.0,
                    velocity: (0.0, 0.0),
                    rotation_degrees: 0.0,
                    flip_x: false,
                    blend_mode: BlendMode::Normal,
                });
            }
        }

        if let Some(chip) = &self.chip_effect {
            let cell_w = self.notes_cell_w as usize;
            let cell_h = self.notes_cell_h as usize;
            let tick = ((elapsed_ms / 17.0) as usize).min(23);
            let chip_state = if tick < 12 {
                (tick as f32 * (20.0 / 255.0), 0xFFFFFF00)
            } else if tick > 12 && tick < 24 {
                (
                    (1.0 - (tick.saturating_sub(10) as f32 * (18.0 / 255.0))).max(0.0),
                    0xFFFFFFFF,
                )
            } else {
                (0.0, 0xFFFFFFFF)
            };
            let column = if self.modern_notes_pack {
                if note_column == 0 {
                    4
                } else {
                    note_column - 1
                }
            } else if note_column == 0 {
                3
            } else {
                note_column
            };
            let source_x = column.saturating_mul(cell_w);
            if cell_w > 0
                && cell_h > 0
                && source_x + cell_w <= chip.width
                && cell_h <= chip.height
                && chip_state.0 > 0.0
            {
                let width = cell_w as f32 * gs;
                let height = cell_h as f32 * gs;
                commands[1] = Some(GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::ChipEffect,
                    dynamic_texture_index: None,
                    source: (source_x, 0, cell_w, cell_h),
                    destination: (x * gs - width / 2.0, y * gs - height / 2.0, width, height),
                    opacity: chip_state.0,
                    tint: chip_state.1,
                    anchor_time_ms: 0.0,
                    velocity: (0.0, 0.0),
                    rotation_degrees: 0.0,
                    flip_x: false,
                    blend_mode: BlendMode::Normal,
                });
            }
        }
        commands
    }

    /// Draw only the short hit overlay over the retained taiko base.
    pub fn draw_taiko_flash(
        &self,
        frame: &mut Frame,
        taiko_pad_brightness: [u8; 4],
        gs: f32,
    ) -> bool {
        if self.taiko_base.is_none() {
            return false;
        }
        let commands = self.gauge_taiko_sprite_commands(0.0, taiko_pad_brightness, gs);
        for command in commands[4..].iter().flatten().copied() {
            self.draw_gameplay_sprite(frame, command);
        }
        true
    }

    /// CAct演奏Drums背景.cs:545-568, the dan's upper background: layer 0 at the origin, layers 1-3 and 5
    /// tiled and scrolled left, layer 4 scrolled left and up. Each counter steps every `interval` ms and
    /// wraps at its texture's width (layer 4 wraps at its width + 200). Positions are 720p units.
    fn draw_dan_legacy_up(&self, frame: &mut Frame, gs: f32, now_ms: f64) {
        let layers = &self.dan_legacy_up;
        let width = |index: usize| layers[index].width as f32;
        let counter = |interval: f64, period: f32| {
            ((now_ms / interval).floor().rem_euclid(f64::from(period))) as f32
        };
        let fill = |frame: &mut Frame, index: usize, offset: f32, y: f32| {
            let texture = &layers[index];
            let (w, h) = (texture.width as f32, texture.height as f32);
            for i in 0..(1280.0 / w).ceil() as i32 + 2 {
                let x = i as f32 * w - offset;
                texture.blit(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * gs,
                    y * gs,
                    w * gs,
                    h * gs,
                );
            }
        };
        let base = &layers[0];
        base.blit(
            frame,
            0,
            0,
            base.width,
            base.height,
            0.0,
            0.0,
            base.width as f32 * gs,
            base.height as f32 * gs,
        );
        fill(frame, 1, counter(8.453 * 2.0, width(1)), 0.0);
        fill(frame, 2, counter(10.885 * 2.0, width(2)), 0.0);
        fill(frame, 3, counter(11.4 * 2.0, width(3)), 0.0);
        // Layer 4 (2stDan) drifts diagonally: x = i * w - n, y = -200 + n, with n wrapping at w + 200.
        let n = counter(10.0, width(4) + 200.0);
        fill(frame, 4, n, -200.0 + n);
        fill(frame, 5, counter(33.88, width(5)), 0.0);
    }

    pub(crate) fn draw_script_background(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
    ) -> bool {
        let clears = [is_clear];
        let gauges = [gauge];
        let bpms = [bpm];
        let up_delta = background_delta_seconds(now_ms, &mut self.background_up_script_last_ms);
        let down_delta = background_delta_seconds(now_ms, &mut self.background_down_script_last_ms);

        let dan_legacy = self.course_is_dan && self.dan_legacy_up.len() == 6;
        if dan_legacy {
            self.draw_dan_legacy_up(frame, gs, now_ms);
        }
        let up_ok = match self.background_up_script.as_mut() {
            _ if dan_legacy => Ok(()),
            Some(script) => draw_lua_background(
                script,
                &mut self.background_up_commands,
                &mut self.background_up_script_textures,
                frame,
                gs,
                &clears,
                &gauges,
                &bpms,
                up_delta,
            ),
            None => return false,
        };
        if let Err(error) = up_ok {
            eprintln!("tja-skin gameplay up Lua: {error}");
            return false;
        }

        let down_ok = match self.background_down_script.as_mut() {
            // Pocket has no 2P play, so `bDoublePlay` is always false here.
            Some(_)
                if self.background_down_legacy
                    && !legacy_down_visible(false, self.course_is_dan) =>
            {
                return true
            }
            Some(script) => draw_lua_background(
                script,
                &mut self.background_down_commands,
                &mut self.background_down_script_textures,
                frame,
                gs,
                &clears,
                &gauges,
                &bpms,
                down_delta,
            ),
            None if self.dan_background_active => return true,
            None => return false,
        };
        if let Err(error) = down_ok {
            eprintln!("tja-skin gameplay down Lua: {error}");
            return false;
        }
        true
    }

    /// Run the `CActImplMob` Script.lua (init/update/draw) above the
    /// background layer. Skins without the script — jpn-nijiiro ships only
    /// legacy frame PNGs — draw nothing, matching OpenTaiko's
    /// `ScriptBG.Exists() == false` no-op.
    pub(crate) fn draw_script_mob(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
    ) {
        let Some(script) = self.mob_script.as_mut() else {
            return;
        };
        let delta = background_delta_seconds(now_ms, &mut self.mob_script_last_ms);
        let result = draw_lua_background(
            script,
            &mut self.mob_commands,
            &mut self.mob_script_textures,
            frame,
            gs,
            &[is_clear],
            &[gauge],
            &[bpm],
            delta,
        );
        if let Err(error) = result {
            eprintln!("tja-skin gameplay mob Lua: {error}");
            // OpenTaiko's ScriptBG.Crash disposes a failing script instead of
            // retrying it every frame; keep the same fail-stopped behavior.
            self.mob_script = None;
        }
    }

    /// `CActImplDancer` above the mob and below the footer strip, drawn
    /// center-based (`t2D中心基準描画`) at `Game_Dancer_X/Y`.
    ///
    pub(crate) fn draw_game_dancer(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        gauge: f32,
        bpm: f32,
    ) {
        let now_ms = self.animation_time_ms(now_ms);
        let Some(dancer) = self.dancer.as_mut() else {
            return;
        };
        // OpenTaiko skips the whole actor when the motion list has a single
        // entry ((Length - 1) == 0), not only when assets are missing.
        if dancer.motion.len() < 2 {
            return;
        }
        let delta = background_delta_seconds(now_ms, &mut dancer.last_ms);
        if delta > 0.0 {
            dancer.counter = advance_beat_counter(dancer.counter, bpm, delta, dancer.beat);
            if dancer.counter >= 1.0 {
                dancer.counter = if dancer.format == crate::config::SkinFormat::OpenTaiko05 {
                    dancer.counter.rem_euclid(1.0)
                } else {
                    0.0
                };
            }
        }
        let motion_index = if dancer.format == crate::config::SkinFormat::OpenTaiko05 {
            ((dancer.counter * dancer.motion.len() as f32).floor() as usize)
                .min(dancer.motion.len() - 1)
        } else {
            dancer_loop_frame(dancer.counter, dancer.motion.len())
        };
        let motion_frame = dancer.motion[motion_index];
        for index in 0..dancer.frames.len() {
            let Some(source) = advance_dancer_state(dancer, index, gauge, bpm, delta, motion_frame)
            else {
                continue;
            };
            let texture = match source {
                DancerFrameSource::In(frame) => dancer
                    .entrances
                    .get(index)
                    .and_then(|strip| strip.get(frame)),
                DancerFrameSource::Out(frame) => {
                    dancer.exits.get(index).and_then(|strip| strip.get(frame))
                }
                DancerFrameSource::Loop(frame) => dancer.frames[index].get(frame),
            };
            let Some(texture) = texture else {
                continue;
            };
            let width = texture.width as f32 * gs;
            let height = texture.height as f32 * gs;
            let center_x = dancer.x.get(index).copied().unwrap_or(0.0) * gs;
            let center_y = dancer.y.get(index).copied().unwrap_or(0.0) * gs;
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                center_x - width / 2.0,
                center_y - height / 2.0,
                width,
                height,
            );
        }
    }

    /// `CActImplCharacter` (1P, set 0): `ReturnDefaultAnime` priority GoGo >
    /// cleared > Normal, then the shared BPM-synced loop, drawn top-left
    /// (`t2D描画`) at `Game_Chara_X/Y` scaled into the skin resolution.
    ///
    /// Test entry point without the live gauge value.
    #[cfg(test)]
    pub(crate) fn draw_game_chara(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        is_clear: bool,
        is_gogo: bool,
    ) {
        self.draw_game_chara_with_max(frame, gs, now_ms, bpm, is_clear, is_gogo, false);
    }

    /// Hands the 1P gameplay character to a CharaScript host (0.7 skins); `None` keeps the legacy draw.
    pub fn set_gameplay_chara_host(&mut self, host: Option<Box<dyn GameplayCharaHost>>) {
        self.chara_available = host
            .as_deref()
            .map_or(CharaAvailability::default(), |host| CharaAvailability {
                actions: CHARA_ACTION_ANIMATIONS.map(|animation| host.available(animation)),
                gogo_start: [
                    "Game/GoGoStart",
                    "Game/GoGoStart_Max",
                    "Game/GoGoStart_Clear",
                ]
                .map(|animation| host.available(animation)),
            });
        self.chara_host = host;
    }

    /// Applies the 1P character's cues from the engine, in the order the play raised them (the scripted route; the legacy
    /// draw keeps its own edges). Nothing changes without a CharaScript host.
    pub fn apply_chara_cues(&mut self, cues: &[tja_core::CharaCueEvent]) {
        let (Some(chara), Some(host)) = (self.chara.as_mut(), self.chara_host.as_deref()) else {
            return;
        };
        let available = |name: &str| host.available(name);
        for cue in cues {
            chara_apply_cue(&mut chara.flags, cue.cue, &available);
        }
    }

    /// The 1P gameplay character through its CharaScript host (CCharacterController.Update and Draw, cs:43-59): the
    /// action (if any) plays to its end, then its loop is drawn with the counter reset (cs:49-53). The placement follows the
    /// flags (`chara_place`). The host draws each frame (CActImplCharacter.cs:137-139, 447).
    fn draw_game_chara_scripted(&mut self, frame: &mut Frame, gs: f32, now_ms: f64, bpm: f32) {
        let now_ms = self.animation_time_ms(now_ms);
        let actor = self.balloon_actor.filter(|_| self.balloon_actor_active);
        let resolution = self.resolution;
        let (Some(chara), Some(host)) = (self.chara.as_mut(), self.chara_host.as_mut()) else {
            return;
        };
        let delta_ms = f64::from(background_delta_seconds(now_ms, &mut chara.last_ms)) * 1000.0;
        // `msPerGameBeatAbs` = |TjaDurationToGameDuration(60000 / dbBPM)| (CActPlayPlayInfo.cs:12): the tempo of the frame,
        // divided by SongPlaybackSpeed (CTja.cs:4779-4780)
        let beat_ms = 60_000.0 / (f64::from(bpm.max(1.0)) * chara.chart_speed);
        let play = |animation: &'static str,
                    looping: bool,
                    reset_counter: bool,
                    action: bool,
                    place: CharaPlace| CharaPlay {
            animation,
            looping,
            action,
            reset_counter,
            beat_ms,
            delta_ms,
            gs,
            place,
        };
        let flags = &mut chara.flags;
        let offset = kusudama_offset(actor, resolution);
        let Some(place) = chara_place(flags, offset) else {
            return;
        };
        if let Some(name) = flags.action {
            let reset = std::mem::take(&mut flags.action_reset);
            if !host.play(frame, play(name, false, reset, true, place)) {
                return;
            }
            // the action has ended: its loop resumes with its counter reset, in the place the flags now give
            flags.action = None;
            if let Some(place) = chara_place(flags, offset) {
                host.play(
                    frame,
                    play(flags.loop_name, flags.loop_looping, true, false, place),
                );
            }
            return;
        }
        host.play(
            frame,
            play(flags.loop_name, flags.loop_looping, false, false, place),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_game_chara_with_max(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        now_ms: f64,
        bpm: f32,
        is_clear: bool,
        is_gogo: bool,
        is_max: bool,
    ) {
        if self.chara_host.is_some() {
            self.draw_game_chara_scripted(frame, gs, now_ms, bpm);
            return;
        }
        let now_ms = self.animation_time_ms(now_ms);
        let Some(chara) = self.chara.as_mut() else {
            return;
        };
        let available = CharaAvailability {
            actions: std::array::from_fn(|index| !chara.actions[index].frames.is_empty()),
            gogo_start: [
                !chara.gogo_start.is_empty(),
                !chara.gogo_start_max.is_empty(),
                !chara.gogo_start_clear.is_empty(),
            ],
        };
        let (gogo_intro_started, start_action) = step_chara_events(
            chara,
            self.balloon_actor_active,
            available,
            is_gogo,
            is_clear,
            is_max,
        );
        let selection = if is_gogo
            && (!chara.gogo.is_empty() || (is_max && !chara.gogo_max.is_empty()))
        {
            0
        } else if is_clear && (!chara.clear.is_empty() || (is_max && !chara.clear_max.is_empty())) {
            1
        } else {
            2
        };
        let legacy = chara.format == crate::config::SkinFormat::OpenTaiko05;
        let miss_loop = if !is_gogo && chara.misses > 0 && !chara.miss_loops[0].frames.is_empty() {
            Some(
                if chara.misses >= 6 && !chara.miss_loops[1].frames.is_empty() {
                    1
                } else {
                    0
                },
            )
        } else {
            None
        };
        let (motion, beat) = match selection {
            _ if miss_loop.is_some() => {
                let animation = &chara.miss_loops[miss_loop.unwrap()];
                (&animation.motion, animation.beat)
            }
            0 if is_max && !legacy && !chara.gogo_max.is_empty() => {
                (&chara.motion_gogo_max, chara.beat_gogo_max)
            }
            1 if is_max && !legacy && !chara.clear_max.is_empty() => {
                (&chara.motion_clear_max, chara.beat_clear_max)
            }
            0 => (&chara.motion_gogo, chara.beat_gogo),
            1 => (&chara.motion_clear, chara.beat_clear),
            _ => (&chara.motion_normal, chara.beat_normal),
        };
        let delta = background_delta_seconds(now_ms, &mut chara.last_ms);
        if delta > 0.0 {
            chara.counter = advance_beat_counter(chara.counter, bpm, delta, beat);
            for (counter, beat) in chara.legacy_counters.iter_mut().zip([
                chara.beat_gogo,
                chara.beat_clear,
                chara.beat_normal,
            ]) {
                *counter = advance_beat_counter(*counter, bpm, delta, beat).rem_euclid(1.0);
            }
        }
        if self.balloon_actor_active {
            chara.gogo_intro = None;
            chara.action = None;
            return;
        }
        let counter = if legacy {
            chara.legacy_counters[selection]
        } else {
            chara.counter
        };
        let motion_index = chara_looped_frame(counter, motion.len());
        let motion_frame = motion.get(motion_index).copied().unwrap_or(0);
        let mut intro_texture = None;
        if let Some((mut counter, index)) = chara.action {
            let animation = &chara.actions[index];
            if start_action.is_none() {
                counter = advance_beat_counter(counter, bpm, delta, animation.beat);
            }
            let (texture, ended) = animation.sample(counter, legacy);
            intro_texture = texture;
            if ended {
                chara.action = None;
                if !legacy {
                    chara.counter = 0.0;
                }
            } else {
                chara.action = Some((counter, index));
            }
        }
        if let Some((mut counter, maxed, cleared)) = chara.gogo_intro {
            let (frames, motion, beat) = if maxed && !chara.gogo_start_max.is_empty() {
                (
                    &chara.gogo_start_max,
                    &chara.motion_gogo_start_max,
                    chara.beat_gogo_start_max,
                )
            } else if cleared && !chara.gogo_start_clear.is_empty() {
                (
                    &chara.gogo_start_clear,
                    &chara.motion_gogo_start_clear,
                    chara.beat_gogo_start_clear,
                )
            } else {
                (
                    &chara.gogo_start,
                    &chara.motion_gogo_start,
                    chara.beat_gogo_start,
                )
            };
            if !gogo_intro_started {
                counter = advance_beat_counter(counter, bpm, delta, beat);
            }
            let count = if chara.format == crate::config::SkinFormat::OpenTaiko05 {
                frames.len()
            } else {
                motion.len()
            };
            let index = ((counter * count as f32).floor() as usize).min(count.saturating_sub(1));
            let source = if chara.format == crate::config::SkinFormat::OpenTaiko05 {
                index
            } else {
                motion.get(index).copied().unwrap_or(index)
            };
            intro_texture = frames.get(source);
            if if legacy {
                index >= count.saturating_sub(1)
            } else {
                counter >= 1.0
            } {
                chara.gogo_intro = None;
                if chara.format == crate::config::SkinFormat::OpenTaiko05 {
                    chara.legacy_counters[0] = 0.5;
                }
            } else {
                chara.gogo_intro = Some((counter, maxed, cleared));
            }
        }
        let texture = intro_texture.or_else(|| {
            if let Some(index) = miss_loop {
                chara.miss_loops[index].frames.get(motion_frame)
            } else {
                match selection {
                    0 if is_max && !chara.gogo_max.is_empty() => chara.gogo_max.get(motion_frame),
                    1 if is_max && !chara.clear_max.is_empty() => chara.clear_max.get(motion_frame),
                    0 => chara.gogo.get(motion_frame),
                    1 => chara.clear.get(motion_frame),
                    _ => chara.normal.get(motion_frame),
                }
            }
        });
        let Some(texture) = texture else {
            return;
        };
        // OpenTaiko scales positions by Skin/Chara_Resolution and the sheet
        // itself by the Y ratio (CActImplCharacter charaScale).
        let scale_x = self.resolution.0 / chara.resolution.0;
        let scale_y = self.resolution.1 / chara.resolution.1;
        let (x, y, width, height) = if let Some(bounds) = self.chara_bounds {
            fitted_actor_rect(texture, bounds, gs)
        } else {
            (
                chara.pos.0 * scale_x * gs,
                chara.pos.1 * scale_y * gs,
                texture.width as f32 * scale_y * gs,
                texture.height as f32 * scale_y * gs,
            )
        };
        texture.blit(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            x,
            y,
            width,
            height,
        );
    }
}
