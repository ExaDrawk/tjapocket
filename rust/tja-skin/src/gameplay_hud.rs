use super::*;

impl GameSkin {
    pub(crate) fn draw_static_game_background(
        &self,
        frame: &mut Frame,
        fallback: u32,
        gs: f32,
        now_ms: f64,
    ) {
        frame.fill(fallback);
        self.visit_static_game_background_sprites(gs, now_ms, &mut |texture, _, x, y| {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x,
                y,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
            true
        });
    }

    pub(crate) fn visit_static_game_background_sprites(
        &self,
        gs: f32,
        now_ms: f64,
        visit: &mut impl FnMut(&Texture, Option<u16>, f32, f32) -> bool,
    ) -> bool {
        let textures = [
            self.background_up_1st.as_ref(),
            self.background_up_2nd.as_ref(),
            self.background_up_3rd.as_ref(),
            self.background_down.as_ref(),
            self.background_down_scroll.as_ref(),
        ];
        visit_static_gameplay_background_layout(
            self.resolution.1,
            self.training_background,
            self.static_gameplay_background_layers(),
            gs,
            now_ms,
            &mut |index, texture_slot, _, _, x, y| {
                let Some(texture) = textures[index] else {
                    return false;
                };
                visit(texture, texture_slot, x, y)
            },
        )
    }

    /// Draw the P1 soul gauge using the same base/fill crop as
    /// `CActImplGauge` for a regular (non-Dan, non-Tower) chart.
    pub fn visit_fireworks(
        &self,
        flight: &tja_render::FlyingNoteDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some(tex) = self.roll_skin.fireworks.as_ref() else {
            return true;
        };
        let (w, h, count) = self.roll_skin.fireworks_cell;
        if w == 0 || h == 0 || h > tex.height {
            return true;
        }
        let count = count.min(tex.width / w);
        let timer = self.flying_notes_timer_ms.max(1.0);
        for tick in (self.roll_skin.fireworks_timing..140).step_by(self.roll_skin.fireworks_timing)
        {
            if tick <= 18 {
                continue;
            }
            let elapsed = flight.elapsed_ms - tick as f32 * timer;
            if elapsed < 0.0 {
                break;
            }
            let index = (elapsed / self.roll_skin.fireworks_timer) as usize;
            if index >= count {
                continue;
            }
            let Some(point) = self.flying_note_sprite(tick as f32 * timer, flight.column, gs)
            else {
                continue;
            };
            let (x, y, pw, ph) = point.destination;
            let mut draw = static_gameplay_sprite(
                GameplaySpriteTexture::Fireworks,
                (index * w, 0, w, h),
                (
                    x + pw / 2.0 - w as f32 * gs / 2.0,
                    y + ph / 2.0 - h as f32 * gs / 2.0,
                    w as f32 * gs,
                    h as f32 * gs,
                ),
                1.0,
            );
            draw.blend_mode = self.roll_skin.fireworks_blend;
            if !visit(draw) {
                return false;
            }
        }
        true
    }
    pub fn start_roll_character(&mut self, now: f64) {
        self.roll_skin.start_particle(now);
    }
    pub fn balloon_rainbow_sprite(&self, elapsed: f32, gs: f32) -> Option<GameplaySpriteDraw> {
        self.roll_skin.rainbow_sprite(elapsed, gs)
    }
    pub fn has_active_balloon_actor(&self) -> bool {
        self.balloon_actor_active
    }
    pub fn set_balloon_actor(&mut self, actor: Option<tja_render::BalloonActorDraw>) {
        let changed =
            self.balloon_actor.map(|a| (a.kind, a.phase)) != actor.map(|a| (a.kind, a.phase));
        if changed {
            self.gameplay_background_cache = None;
            self.gameplay_background_overlay_cache = None;
            self.gameplay_static_cache = None;
        }
        self.balloon_actor = actor;
        self.balloon_actor_active = actor.is_some_and(|actor| self.roll_skin.actor_active(actor));
        self.balloon_actor_offset = actor.map_or((0.0, 0.0), |actor| actor.position_offset);
    }
    pub fn set_gameplay_actor_state(&mut self, scene: &tja_render::SceneState) {
        self.training_background_ms = scene.training_background_ms;
        for script in [&self.background_up_script, &self.background_down_script]
            .into_iter()
            .flatten()
        {
            if let Err(error) = script.set_gogo_state(scene.gogo) {
                eprintln!("TjaSkin background context: {error}");
            }
        }
        self.set_balloon_actor(scene.balloon_actor);
        if let Some(chara) = self.chara.as_mut() {
            chara.combo = scene.combo;
            chara.misses = scene.character_misses;
            chara.chart_speed = f64::from(scene.chart_speed.max(f32::MIN_POSITIVE));
        }
    }
    /// Debug captures: anchor the foreground animation clocks at chart 0 so a
    /// frozen frame depends on the chart time, not the pre-roll/first frame.
    pub fn reset_background_epoch(&mut self) {
        self.background_up_script_last_ms = Some(0.0);
        self.background_down_script_last_ms = Some(0.0);
        self.mob_script_last_ms = Some(0.0);
        if let Some(dancer) = self.dancer.as_mut() {
            dancer.last_ms = Some(0.0);
        }
        if let Some(chara) = self.chara.as_mut() {
            chara.last_ms = Some(0.0);
        }
    }
    pub fn has_kusudama_script(&self) -> bool {
        self.kusudama.is_some()
    }
    pub fn visit_kusudama_sprites(
        &mut self,
        cue: Option<tja_render::KusudamaDraw>,
        scale: f32,
        gauge: f32,
        clear: bool,
        bpm: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if !self.kusudama_script_visible(cue, gauge, clear, bpm) {
            return true;
        }
        let slots = &self.kusudama_sprite_slots;
        let mut supported = true;
        let result =
            self.kusudama
                .as_mut()
                .unwrap()
                .visit_sprites(scale, |resolved| match resolved {
                    ResolvedLuaDraw::Sprite { filename, draw, .. } => {
                        if draw.opacity <= 0.0 {
                            return;
                        }
                        let Some(&slot) = slots.get(filename) else {
                            supported = false;
                            return;
                        };
                        if !draw.opacity.is_finite()
                            || !draw.rotation_degrees.is_finite()
                            || draw.blend_mode == BlendMode::Sub
                        {
                            supported = false;
                            return;
                        }
                        supported &= emit(GameplaySpriteDraw {
                            texture: GameplaySpriteTexture::KusudamaLua,
                            dynamic_texture_index: Some(slot),
                            source: draw.source,
                            destination: draw.destination,
                            opacity: draw.opacity,
                            tint: draw.tint.unwrap_or(0xFFFF_FFFF),
                            anchor_time_ms: 0.0,
                            velocity: (0.0, 0.0),
                            rotation_degrees: draw.rotation_degrees,
                            flip_x: draw.flip_x,
                            blend_mode: draw.blend_mode,
                        });
                    }
                    _ => supported = false,
                });
        result.is_ok() && supported
    }
    pub fn release_kusudama_script(&mut self) {
        self.kusudama = None;
    }
    pub fn kusudama_script_visible(
        &mut self,
        cue: Option<tja_render::KusudamaDraw>,
        gauge: f32,
        clear: bool,
        bpm: f32,
    ) -> bool {
        let (Some(cue), Some(effect)) = (cue, self.kusudama.as_mut()) else {
            return false;
        };
        match effect.update(cue, gauge, clear, bpm) {
            Ok(visible) => visible,
            Err(error) => {
                eprintln!("tja-skin: Kusudama Script.lua disabled: {error}");
                self.kusudama = None;
                false
            }
        }
    }
    pub fn draw_kusudama_script(
        &mut self,
        frame: &mut Frame,
        cue: Option<tja_render::KusudamaDraw>,
        scale: f32,
        gauge: f32,
        clear: bool,
        bpm: f32,
    ) {
        if !self.kusudama_script_visible(cue, gauge, clear, bpm) {
            return;
        }
        if let Some(effect) = self.kusudama.as_mut() {
            if let Err(error) = effect.draw(frame, scale) {
                eprintln!("tja-skin: Kusudama Script.lua disabled: {error}");
                self.kusudama = None;
            }
        }
    }
    /// A 0.5-format skin with no kusudama art draws note 9 as its balloon:
    /// 0.5.3 has no kusudama and reads 9 as a balloon (CDTX.cs:5298-5299), so
    /// drawing nothing leaves only the hit sound. Judgement and score are the
    /// kusudama's; only the look falls back.
    pub(crate) fn kusudama_visual_fallback(&self) -> bool {
        self.legacy_format
            && self.kusu.is_none()
            && self.roll_skin.kusudama_number.is_none()
            && self
                .roll_skin
                .kusudama_actor
                .iter()
                .all(|frames| frames.is_empty())
    }

    pub fn visit_roll_hud(
        &self,
        hud: tja_render::RollHudDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let hud = if self.kusudama_visual_fallback() && hud.kind == tja_core::NoteType::Kusudama {
            tja_render::RollHudDraw {
                kind: tja_core::NoteType::Balloon,
                ..hud
            }
        } else {
            hud
        };
        self.roll_skin.visit_hud(hud, gs, visit)
    }
    pub fn visit_combo_balloon(
        &self,
        cue: Option<(i64, f32)>,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.roll_skin.visit_combo(cue, gs, visit)
    }
    pub fn visit_balloon_actor(
        &self,
        actor: tja_render::BalloonActorDraw,
        gs: f32,
        visit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let actor = if self.kusudama_visual_fallback() && actor.kind == tja_core::NoteType::Kusudama
        {
            let phase = match actor.phase {
                1 => 1,
                2 => 2,
                // 0.5.3 keeps the balloon's rolling frame up while the count is.
                _ => 0,
            };
            tja_render::BalloonActorDraw {
                kind: tja_core::NoteType::Balloon,
                phase,
                ..actor
            }
        } else {
            actor
        };
        self.roll_skin
            .visit_actor(actor, self.resolution, gs, visit)
    }
    pub fn balloon_puchi_sprite(
        &self,
        gs: f32,
        now_ms: f64,
        bpm: f32,
    ) -> Option<GameplaySpriteDraw> {
        // Puchi stays in one foreground layer through both actor states.
        // A kusudama draws it at Game_PuchiChara_KusudamaX/Y plus the kusudama
        // motion (CActImplCharacter.cs:530-532); a balloon keeps its own anchor.
        self.puchi.as_ref().map(|p| {
            match self.balloon_actor.filter(|_| self.balloon_actor_active) {
                Some(actor)
                    if actor.kind == tja_core::NoteType::Kusudama
                        && !self.kusudama_visual_fallback() =>
                {
                    p.kusudama_sprite(
                        gs,
                        now_ms,
                        bpm,
                        kusudama_offset(Some(actor), self.resolution),
                    )
                }
                Some(_) => p.balloon_sprite(gs, now_ms, bpm, self.balloon_actor_offset),
                None => p.normal_sprite(gs, now_ms, bpm),
            }
        })
    }
    pub fn draw_roll_hud(&self, frame: &mut Frame, hud: tja_render::RollHudDraw, gs: f32) {
        self.visit_roll_hud(hud, gs, &mut |command| {
            self.draw_gameplay_sprite(frame, command);
            true
        });
    }
    pub fn draw_balloon_actor(
        &self,
        frame: &mut Frame,
        actor: tja_render::BalloonActorDraw,
        gs: f32,
    ) {
        self.visit_balloon_actor(actor, gs, &mut |command| {
            self.draw_gameplay_sprite(frame, command);
            true
        });
    }

    pub fn draw_gauge(&self, frame: &mut Frame, gauge_value: f32, gs: f32) {
        let commands = self.gauge_taiko_sprite_commands(gauge_value, [0; 4], gs);
        for command in commands[..2].iter().flatten().copied() {
            self.draw_gameplay_sprite(frame, command);
        }
    }

    /// Draw the P1 Taiko base and the short hit overlay used by
    /// `CActImplMtaiko`. Returns false when the skin has no base asset.
    pub fn draw_taiko(&self, frame: &mut Frame, don_flash: bool, kat_flash: bool, gs: f32) -> bool {
        let Some(base) = &self.taiko_base else {
            return false;
        };
        let (x, y) = self.taiko_pos;
        base.blit(
            frame,
            0,
            0,
            base.width,
            base.height,
            x * gs,
            y * gs,
            base.width as f32 * gs,
            base.height as f32 * gs,
        );
        let overlay = if don_flash {
            self.taiko_don.as_ref()
        } else if kat_flash {
            self.taiko_ka.as_ref()
        } else {
            None
        };
        if let Some(texture) = overlay {
            texture.blit(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x * gs,
                y * gs,
                texture.width as f32 * gs,
                texture.height as f32 * gs,
            );
        }
        true
    }

    /// Draw the OpenTaiko lane frame below the note layer. In the original
    /// stage this belongs to `CActImplLaneTaiko`, before `t進行描画_チップ`;
    /// drawing it after notes clips their upper half.
    pub fn draw_taiko_frame(&self, frame: &mut Frame, gs: f32, course_index: i32) {
        self.visit_lane_frame_sprites(gs, course_index, |command| {
            self.draw_gameplay_sprite(frame, command)
        });
    }

    pub(crate) fn visit_lane_frame_sprites(
        &self,
        scale: f32,
        course_index: i32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let kind = if course_index == 6 {
            GameplaySpriteTexture::LaneFrameTower
        } else {
            GameplaySpriteTexture::LaneFrame
        };
        let texture = if course_index == 6 {
            self.tower_taiko_frame
                .as_ref()
                .or(self.taiko_frame.as_ref())
        } else {
            self.taiko_frame.as_ref()
        };
        if let Some(texture) = texture {
            if !emit(static_gameplay_sprite(
                kind,
                (0, 0, texture.width, texture.height),
                (
                    self.taiko_frame_pos.0 * scale,
                    self.taiko_frame_pos.1 * scale,
                    texture.width as f32 * scale,
                    texture.height as f32 * scale,
                ),
                1.0,
            )) {
                return false;
            }
        }
        // CActImplLaneTaiko draws authored rectangles only. Extending the
        // final texture row into the lower background creates a stray line.
        true
    }

    /// Draw OpenTaiko's persistent judge target from the first Notes.png
    /// cell. The cell is positioned at the scroll-field top-left, matching
    /// the original stage instead of centering a procedural ring on the note
    /// origin. That preserves the sprite's optical offset at 1920x1080.
    pub fn draw_judge_frame(
        &self,
        frame: &mut Frame,
        scroll_field_x: f32,
        scroll_field_y: f32,
        gs: f32,
    ) -> bool {
        self.judge_frame_sprite(scroll_field_x, scroll_field_y, gs, 0.0, (0.0, 0.0))
            .is_some_and(|command| self.draw_gameplay_sprite(frame, command))
    }

    /// Judge_Frame = Notes.png cell (0,0), at an already-scaled note origin.
    pub fn judge_frame_sprite(
        &self,
        x: f32,
        y: f32,
        gs: f32,
        anchor_ms: f32,
        velocity: (f32, f32),
    ) -> Option<GameplaySpriteDraw> {
        let w = self.notes_cell_w as usize;
        let h = self.notes_cell_h as usize;
        if w == 0 || h == 0 || w > self.notes.width || h > self.notes.height {
            return None;
        }
        let mut draw = animated_gameplay_sprite(
            GameplaySpriteTexture::Notes,
            (0, 0, w, h),
            (x, y, w as f32 * gs, h as f32 * gs),
            1.0,
            anchor_ms,
            velocity,
            0.0,
            false,
        );
        draw.blend_mode = self.judge_frame_blend;
        Some(draw)
    }

    /// Draw a measure line at OpenTaiko's cell-centred anchor. `x` is the
    /// note-cell top-left; the 4px Bar.png is centred in the 195px note cell
    /// and clipped to that cell's height, matching CActImplLaneTaiko.
    pub fn draw_bar(&self, frame: &mut Frame, x: f32, note_y: f32, gs: f32) -> bool {
        self.bar_sprite_command(x, note_y, gs, 0.0, (0.0, 0.0))
            .is_some_and(|command| self.draw_gameplay_sprite(frame, command))
    }

    /// Draw the current score in the seven-character OpenTaiko score slot.
    pub fn draw_score(
        &self,
        frame: &mut Frame,
        value: u64,
        pulse_elapsed_ms: Option<f32>,
        gs: f32,
    ) {
        self.visit_score_sprites(value, pulse_elapsed_ms, gs, |command| {
            self.draw_gameplay_sprite(frame, command)
        });
    }

    /// Draw the short-lived red score-add digits using OpenTaiko's 465ms
    /// slide/fade curve. `elapsed_ms` is on the same audio clock as notes.
    pub fn draw_score_add(&self, frame: &mut Frame, value: u64, elapsed_ms: f32, gs: f32) -> bool {
        let mut drew = false;
        let valid = self.visit_score_add_sprites(value, elapsed_ms, gs, |command| {
            drew |= self.draw_gameplay_sprite(frame, command);
            true
        });
        valid && (drew || value != 0 && elapsed_ms < 465.0)
    }

    /// Draw the selected OpenTaiko course symbol at the Mtaiko position.
    /// `CActImplMtaiko` indexes `Couse_Symbol` by the chart's difficulty,
    /// including Dan (5) and Tower (6).
    pub fn draw_course_symbol(&self, frame: &mut Frame, course_index: i32, gs: f32) -> bool {
        let Some(symbol) = self
            .course_symbols
            .get(course_index.clamp(0, 6) as usize)
            .and_then(Option::as_ref)
        else {
            return false;
        };
        symbol.blit(
            frame,
            0,
            0,
            symbol.width,
            symbol.height,
            self.course_symbol_pos.0 * gs,
            self.course_symbol_pos.1 * gs,
            symbol.width as f32 * gs,
            symbol.height as f32 * gs,
        );
        true
    }

    /// Draw OpenTaiko's large course symbol behind the lane.  In the
    /// reference draw order this is emitted by `CActImplLaneTaiko` before the
    /// lane background, so it must remain in the retained static layer.
    pub fn draw_course_symbol_back(&self, frame: &mut Frame, course_index: i32, gs: f32) -> bool {
        let Some(symbol) = self
            .course_symbol_backs
            .get(course_index.clamp(0, 6) as usize)
            .and_then(Option::as_ref)
        else {
            return false;
        };
        symbol.blit(
            frame,
            0,
            0,
            symbol.width,
            symbol.height,
            self.course_symbol_back_pos.0 * gs,
            self.course_symbol_back_pos.1 * gs,
            symbol.width as f32 * gs,
            symbol.height as f32 * gs,
        );
        true
    }

    /// Draw OpenTaiko's live gameplay judgement meter and percentage digits.
    /// The number positions intentionally follow the original bottom-left
    /// anchor math from `CActJudgeMeter`, including the percent column.
    pub fn draw_judge_meter(
        &self,
        frame: &mut Frame,
        perfect: i64,
        good: i64,
        bad: i64,
        roll_hits: i64,
        gs: f32,
    ) -> bool {
        let (Some(meter), Some(numbers)) = (&self.judge_meter, &self.result_number) else {
            return false;
        };
        meter.blit(
            frame,
            0,
            0,
            meter.width,
            meter.height,
            self.judge_meter_pos.0 * gs,
            self.judge_meter_pos.1 * gs,
            meter.width as f32 * gs,
            meter.height as f32 * gs,
        );

        let total = perfect.saturating_add(good).saturating_add(bad);
        let rate = |value: i64| -> i64 {
            if total <= 0 {
                0
            } else {
                ((value.max(0) as f64 * 100.0) / total as f64).round() as i64
            }
        };
        let hit_rate = rate(perfect.saturating_add(good));
        let values = [perfect, good, bad, roll_hits];
        let interval_x = self.result_number_interval.0;
        let interval_y = self.result_number_interval.1;
        for (index, value) in values.into_iter().enumerate() {
            self.draw_game_number(
                frame,
                numbers,
                value,
                self.judge_count_pos[index],
                interval_x,
                interval_y,
                false,
                false,
                gs,
            );
        }
        for (index, value) in [hit_rate, rate(perfect), rate(good), rate(bad)]
            .into_iter()
            .enumerate()
        {
            self.draw_game_number(
                frame,
                numbers,
                value,
                self.judge_rate_pos[index],
                interval_x,
                interval_y,
                index == 0,
                true,
                gs,
            );
        }
        true
    }

    /// Draw the OpenTaiko Auto mod icon at its configured gameplay slot.
    pub fn draw_auto_icon(&self, frame: &mut Frame, gs: f32) -> bool {
        let Some(icon) = &self.auto_icon else {
            return false;
        };
        let (x, y) = self.auto_icon_pos;
        icon.blit(
            frame,
            0,
            0,
            icon.width,
            icon.height,
            (x + 315.0) * gs,
            (y + 45.0) * gs,
            icon.width as f32 * gs,
            icon.height as f32 * gs,
        );
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_game_number(
        &self,
        frame: &mut Frame,
        texture: &Texture,
        value: i64,
        anchor: (f32, f32),
        interval_x: f32,
        interval_y: f32,
        large: bool,
        percent: bool,
        gs: f32,
    ) {
        let cell_w = texture.width as f32 / 11.0;
        let cell_h = texture.height as f32 / 2.0;
        if cell_w <= 0.0 || cell_h <= 0.0 {
            return;
        }
        let step_x = interval_x * if large { 1.27 } else { 1.0 };
        let step_y = interval_y * if large { 1.27 } else { 1.0 };
        // Some official skins leave the optional large-number row transparent.
        let source_top = if large && self.result_number_large_row {
            cell_h
        } else {
            0.0
        };
        let mut draw_digit = |digit: usize, x: f32, y: f32| {
            let source_left = (digit as f32 * cell_w) as usize;
            let source_right = (((digit + 1) as f32 * cell_w) as usize).min(texture.width);
            let source_top = source_top as usize;
            let source_bottom = ((source_top as f32 + cell_h) as usize).min(texture.height);
            if source_right > source_left && source_bottom > source_top {
                texture.blit(
                    frame,
                    source_left,
                    source_top,
                    source_right - source_left,
                    source_bottom - source_top,
                    x * gs,
                    y * gs,
                    cell_w * gs,
                    cell_h * gs,
                );
            }
        };
        if percent {
            draw_digit(10, anchor.0 + step_x * 3.0, anchor.1 + step_y * 3.0);
        }
        let mut digits = [0u8; 20];
        let count = decimal_digits(value.max(0) as u64, &mut digits);
        for (index, digit) in digits[..count].iter().rev().enumerate() {
            let offset = index as f32 - 1.5;
            draw_digit(
                *digit as usize,
                anchor.0 - step_x * offset,
                anchor.1 - step_y * offset,
            );
        }
    }

    /// Draw OpenTaiko's combo text, guide and threshold-specific digit sheet.
    /// The coordinates are the same bottom-centre anchors used by
    /// `CAct演奏Combo共通`, so the 1/2/3/4+ digit layouts do not drift toward
    /// the left as the combo grows.
    pub fn draw_combo(
        &self,
        frame: &mut Frame,
        value: u32,
        gs: f32,
        animation: ComboAnimationFrame,
        guide_index: usize,
    ) -> bool {
        self.visit_combo_sprites(value, gs, animation, guide_index, |command| {
            self.draw_gameplay_sprite(frame, command)
        })
    }

    /// Draw an OpenTaiko roll from its head and end-note top-left positions.
    ///
    /// `head` and `tail` are in the same (already scaled) frame space as
    /// `draw_note`; `anim_row` is the combo animation row used by the head and
    /// tail. The body intentionally uses source row zero, matching
    /// `NotesManager.DisplayRoll`. Balloon uses the two-cell Notes.png sprite,
    /// Kusudama uses the two-cell Kusu.png sprite, and FuseRoll uses the
    /// optional three-cell FuseRoll.png strip with origin column zero.
    /// `show_body_tail=false` preserves only the head when OpenTaiko hides an
    /// off-screen-tip roll that would otherwise obscure the judge area.
    ///
    /// Returns `true` when the requested asset and all required source cells
    /// were available. The caller must supply the end position because the
    /// current render snapshot does not carry roll end metadata.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_roll_note(
        &self,
        frame: &mut Frame,
        kind: NoteType,
        anim_row: usize,
        head: (f32, f32),
        tail: (f32, f32),
        target_radius: f32,
        show_body_tail: bool,
    ) -> bool {
        let Some(commands) = self.note_sprite_commands(
            kind,
            anim_row,
            head,
            Some(tail),
            target_radius,
            show_body_tail,
            None,
            true,
            0.0,
            (0.0, 0.0),
        ) else {
            return false;
        };
        let mut drawn = false;
        for command in commands.into_iter().flatten() {
            drawn |= draw_texture_gameplay_sprite(
                frame,
                match command.texture {
                    GameplaySpriteTexture::Notes => &self.notes,
                    GameplaySpriteTexture::Senotes => match self.senotes.as_ref() {
                        Some(texture) => texture,
                        None => continue,
                    },
                    GameplaySpriteTexture::SenotesExtension => {
                        match self.senotes_extension.as_ref() {
                            Some(texture) => texture,
                            None => continue,
                        }
                    }
                    GameplaySpriteTexture::FuseRoll => match self.fuse_roll.as_ref() {
                        Some(texture) => texture,
                        None => continue,
                    },
                    GameplaySpriteTexture::Kusudama => match self.kusu.as_ref() {
                        Some(texture) => texture,
                        None => continue,
                    },
                    _ => continue,
                },
                command,
            );
        }
        drawn
    }

    /// Draw the note sprite at the OpenTaiko cell top-left `(x, y)`. The
    /// gameplay caller supplies the scroll-field origin directly; centering
    /// here would move every sprite by half a Notes.png cell.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_note(
        &self,
        frame: &mut Frame,
        kind: NoteType,
        column: usize,
        anim_row: usize,
        x: f32,
        y: f32,
        target_radius: f32,
        show_adlib: bool,
    ) {
        let kind = if self.kusudama_visual_fallback() && kind == NoteType::Kusudama {
            NoteType::Balloon
        } else {
            kind
        };
        let cell_w = self.notes_cell_w as f32;
        let cell_h = self.notes_cell_h as f32;
        let target = target_radius * 2.0;
        if cell_w <= 0.0 || cell_h <= 0.0 || !target.is_finite() || target <= 0.0 {
            return;
        }
        let scale = target / cell_h;
        let dw = cell_w * scale;
        let dh = cell_h * scale;
        match kind {
            NoteType::Mine => {
                if let Some(texture) = &self.mine {
                    texture.blit(
                        frame,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        x,
                        y,
                        texture.width as f32 * scale,
                        texture.height as f32 * scale,
                    );
                }
                self.draw_default_senote(frame, kind, x, y, scale);
                return;
            }
            NoteType::Kadon => {
                if let Some(texture) = &self.swap {
                    let rows = texture.height / self.notes_cell_h as usize;
                    if rows > 0 {
                        texture.blit(
                            frame,
                            0,
                            anim_row.min(rows - 1) * self.notes_cell_h as usize,
                            self.notes_cell_w as usize,
                            self.notes_cell_h as usize,
                            x,
                            y,
                            dw,
                            dh,
                        );
                    }
                }
                self.draw_default_senote(frame, kind, x, y, scale);
                return;
            }
            NoteType::Adlib => {
                if show_adlib {
                    if let Some(texture) = &self.adlib {
                        let rows = texture.height / self.notes_cell_h as usize;
                        if rows > 0 {
                            texture.blit_with_opacity(
                                frame,
                                0,
                                anim_row.min(rows - 1) * self.notes_cell_h as usize,
                                self.notes_cell_w as usize,
                                self.notes_cell_h as usize,
                                x,
                                y,
                                dw,
                                dh,
                                50.0 / 255.0,
                            );
                        }
                    }
                }
                self.draw_default_senote(frame, kind, x, y, scale);
                return;
            }
            NoteType::Kusudama => {
                if let Some(texture) = &self.kusu {
                    let rows = texture.height / self.notes_cell_h as usize;
                    if rows > 0 {
                        texture.blit(
                            frame,
                            0,
                            anim_row.min(rows - 1) * self.notes_cell_h as usize,
                            self.notes_cell_w as usize,
                            self.notes_cell_h as usize,
                            x,
                            y,
                            dw,
                            dh,
                        );
                    }
                }
                self.draw_default_senote(frame, kind, x, y, scale);
                return;
            }
            _ => {}
        }
        let rows = self.notes.height / self.notes_cell_h as usize;
        if rows == 0 || column * self.notes_cell_w as usize >= self.notes.width {
            return;
        }
        let row = anim_row.min(rows - 1);
        self.notes.blit(
            frame,
            column * self.notes_cell_w as usize,
            row * self.notes_cell_h as usize,
            self.notes_cell_w as usize,
            self.notes_cell_h as usize,
            x,
            y,
            dw,
            dh,
        );
        self.draw_default_senote(frame, kind, x, y, scale);
    }
}
