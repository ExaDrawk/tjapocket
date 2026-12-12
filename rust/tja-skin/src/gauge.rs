use super::*;

impl GameSkin {
    /// `route_total`: the notes of the route the player is on (`SceneState::gauge_route_total`), the kill
    /// zone's denominator; it is read each frame, so a chosen branch changes the zone's width.
    pub fn visit_gauge_with_perfect(
        &self,
        gauge: f32,
        now_ms: f64,
        gs: f32,
        perfect: i64,
        route_total: usize,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let layers = self.gauge_taiko_sprite_commands(gauge, [0; 4], gs);
        let [_, _, norma_base, clear] = self.gauge_textures();
        let cells = self.gauge_rect.2 as usize / 50;
        let clear_start = if self.dan_gauge_active {
            (self.gauge_norma.clamp(0.0, 100.0) / 2.0).floor() as usize * cells
        } else {
            (self.gauge_rect.2 as f32 * (self.gauge_norma - 2.0).max(0.0) / 100.0) as usize
        };
        if let Some(base) = layers[0] {
            if !emit(base) {
                return false;
            }
        }
        if self.gauge_type == tja_core::GaugeType::Normal {
            if let Some(texture) = norma_base {
                let (sx, sy, w, h) = self.gauge_rect;
                let start = clear_start;
                let sw =
                    (w as usize - start).min(texture.width.saturating_sub(sx as usize + start));
                if sw > 0
                    && !emit(static_gameplay_sprite(
                        GameplaySpriteTexture::GaugeNormaBase,
                        (
                            sx as usize + start,
                            sy as usize,
                            sw,
                            (h as usize).min(texture.height.saturating_sub(sy as usize)),
                        ),
                        (
                            (self.gauge_pos.0 + start as f32) * gs,
                            self.gauge_pos.1 * gs,
                            sw as f32 * gs,
                            h as f32 * gs,
                        ),
                        1.,
                    ))
                {
                    return false;
                }
            }
        }
        let separate_clear = clear.filter(|texture| {
            (self.dan_gauge_active || self.format == crate::config::SkinFormat::Current)
                && texture.width >= (self.gauge_rect.0 + self.gauge_rect.2) as usize
                && texture.height >= (self.gauge_rect.1 + self.gauge_rect.3) as usize
        });
        if let Some(mut fill) = layers[1] {
            if !self.dan_gauge_active
                && self.gauge_type == tja_core::GaugeType::Normal
                && separate_clear.is_some()
            {
                fill.source.2 = fill.source.2.min(clear_start);
                fill.destination.2 = fill.source.2 as f32 * gs;
            }
            if fill.source.2 > 0 && !emit(fill) {
                return false;
            }
        }
        // At a full gauge the rainbow band replaces the clear band. The norma
        // check rejects NaN, so De Morgan form keeps the original meaning.
        if self.gauge_type == tja_core::GaugeType::Normal
            && gauge >= self.gauge_norma
            && (gauge < 100. || self.gauge_rainbow.is_empty())
        {
            if let Some(texture) = separate_clear {
                let (sx, sy, w, h) = self.gauge_rect;
                let start = clear_start;
                let filled = ((gauge.clamp(0., 100.) / 2.).floor() * (w as f32 / 50.)) as usize;
                let width = filled
                    .saturating_sub(start)
                    .min(texture.width.saturating_sub(sx as usize + start));
                let height = (h as usize).min(texture.height.saturating_sub(sy as usize));
                if width > 0
                    && height > 0
                    && !emit(static_gameplay_sprite(
                        GameplaySpriteTexture::GaugeClear,
                        (sx as usize + start, sy as usize, width, height),
                        (
                            (self.gauge_pos.0 + start as f32) * gs,
                            self.gauge_pos.1 * gs,
                            width as f32 * gs,
                            height as f32 * gs,
                        ),
                        1.,
                    ))
                {
                    return false;
                }
            }
        }
        // CActImplGauge (0.5.3): the 80-100% flash is for non-dan songs only (CAct演奏Drumsゲージ.cs:273-281).
        // The counter is CCounter(0, 532, 1 ms): 0 to 365 hidden, 365-448 fades in, 448-531 fades out.
        if self.legacy_format && !self.course_is_dan && (80.0..100.0).contains(&gauge) {
            if let Some(flash) = &self.gauge_flash {
                let phase = now_ms.max(0.0).floor() % 532.0;
                let opacity = if phase <= 365.0 {
                    0.0
                } else if phase <= 448.0 {
                    ((phase - 365.0) / 83.0 * 255.0) as i32 as f32 / 255.0
                } else if phase <= 531.0 {
                    (255 - ((phase - 448.0) / 83.0 * 255.0) as i32) as f32 / 255.0
                } else {
                    0.0
                };
                if opacity > 0.0
                    && !emit(static_gameplay_sprite(
                        GameplaySpriteTexture::GaugeFlash,
                        (0, 0, flash.width, flash.height),
                        (
                            self.gauge_pos.0 * gs,
                            self.gauge_pos.1 * gs,
                            flash.width as f32 * gs,
                            flash.height as f32 * gs,
                        ),
                        opacity,
                    ))
                {
                    return false;
                }
            }
        }
        if self.gauge_type == tja_core::GaugeType::Normal
            && gauge >= 100.0
            && !self.gauge_rainbow.is_empty()
        {
            let timer = self.gauge_rainbow_timer;
            let time = now_ms.max(0.0).floor();
            let index = (time / timer).floor() as usize % self.gauge_rainbow.len();
            let alpha = ((time % timer) * 255.0 / (timer - 1.0)).floor() as f32 / 255.0;
            // CAct演奏Drumsゲージ.cs:295-307: a dan stage draws the rainbow 22 px lower and cuts its top 22 px.
            let dan_offset: usize = if self.legacy_dan_active() { 22 } else { 0 };
            for (index, opacity) in [
                (index, 1.0),
                ((index + 1) % self.gauge_rainbow.len(), alpha),
            ] {
                let texture = &self.gauge_rainbow[index];
                let height = texture.height.saturating_sub(dan_offset);
                let mut command = static_gameplay_sprite(
                    GameplaySpriteTexture::GaugeRainbow,
                    (0, dan_offset, texture.width, height),
                    (
                        self.gauge_pos.0 * gs,
                        (self.gauge_pos.1 + dan_offset as f32) * gs,
                        texture.width as f32 * gs,
                        height as f32 * gs,
                    ),
                    opacity,
                );
                command.dynamic_texture_index = Some(index as u16);
                if !emit(command) {
                    return false;
                }
            }
        }
        if self.gauge_type == tja_core::GaugeType::Extreme {
            if let Some(texture) = &self.gauge_killzone {
                let (sx, sy, w, h) = self.gauge_rect;
                let width = (w as f32 * self.gauge_norma / 100.
                    * (perfect.max(0) as f32 / route_total.max(1) as f32).min(1.))
                    as usize;
                let width = width.min(texture.width.saturating_sub(sx as usize));
                let height = (h as usize).min(texture.height.saturating_sub(sy as usize));
                if width > 0
                    && height > 0
                    && !emit(static_gameplay_sprite(
                        GameplaySpriteTexture::GaugeKillzone,
                        (sx as usize, sy as usize, width, height),
                        (
                            self.gauge_pos.0 * gs,
                            self.gauge_pos.1 * gs,
                            width as f32 * gs,
                            height as f32 * gs,
                        ),
                        1.,
                    ))
                {
                    return false;
                }
            }
        }
        if let Some(line) = &self.gauge_line {
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::GaugeLine,
                (0, 0, line.width, line.height),
                (
                    self.gauge_pos.0 * gs,
                    self.gauge_pos.1 * gs,
                    line.width as f32 * gs,
                    line.height as f32 * gs,
                ),
                1.0,
            )) {
                return false;
            }
        }
        true
    }

    pub fn draw_gauge_animated(&self, frame: &mut Frame, gauge: f32, now_ms: f64, gs: f32) {
        self.visit_gauge_fill_sprites(gauge, now_ms, gs, |command| {
            self.draw_gameplay_sprite(frame, command)
        });
    }

    pub fn gauge_soul_fire_sprite(
        &self,
        gauge: f32,
        now_ms: f64,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        if gauge < 100.0 {
            return None;
        }
        let texture = self.soul_fire.as_ref()?;
        let width = texture.width / 8;
        if width == 0 {
            return None;
        }
        let index = (now_ms.max(0.0) / 50.0).floor() as usize % 7;
        Some(static_gameplay_sprite(
            GameplaySpriteTexture::GaugeSoulFire,
            (index * width, 0, width, texture.height),
            (
                self.soul_fire_pos.0 * gs,
                self.soul_fire_pos.1 * gs,
                width as f32 * gs,
                texture.height as f32 * gs,
            ),
            1.0,
        ))
    }

    /// CActImplLaneTaiko: GOGO base, then red/blue/hit flashes, below chips.
    pub fn visit_lane_underlay_sprites(
        &self,
        gogo: bool,
        gogo_elapsed_ms: f32,
        opacity: [u8; 3],
        scale: f32,
        course_index: i32,
        emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.visit_lane_underlay_sprites_with_branch(
            gogo,
            gogo_elapsed_ms,
            opacity,
            scale,
            course_index,
            None,
            emit,
        )
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub fn visit_lane_underlay_sprites_with_branch(
        &self,
        gogo: bool,
        gogo_elapsed_ms: f32,
        opacity: [u8; 3],
        scale: f32,
        course_index: i32,
        branch: Option<(i32, i32, f32)>,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        // Opaque lane bases must share the GPU's coverage grid with its other
        // quads. Scaling a transparent full-scene CPU bitmap can otherwise
        // expose a one-pixel gap beside the separately composed player panel.
        // Translucent bases retain their single CPU composition.
        for (kind, texture, pos) in [
            (
                GameplaySpriteTexture::LaneMainEdge,
                self.lane.as_ref().or(self.lane_gogo.as_ref()),
                self.lane_pos,
            ),
            (
                GameplaySpriteTexture::LaneSubEdge,
                self.lane_sub.as_ref(),
                self.lane_sub_pos,
            ),
        ] {
            if let Some(texture) = texture.filter(|texture| texture.opaque) {
                // CActImplLaneTaiko.cs:283-293 draws the lane background once with
                // `Opacity = nBGAlpha` while a video shows. The retained foreground
                // leaves opaque bases to this per-frame path so that opacity applies.
                let opacity = f32::from(self.lane_background_opacity) / 255.0;
                if !emit(static_gameplay_sprite(
                    kind,
                    (0, 0, texture.width, texture.height),
                    (
                        pos.0 * scale,
                        pos.1 * scale,
                        texture.width as f32 * scale,
                        texture.height as f32 * scale,
                    ),
                    opacity,
                )) {
                    return false;
                }
            }
        }
        if !self.visit_branch_sprites(branch, scale, false, &mut emit) {
            return false;
        }
        if gogo && self.lane.is_some() {
            if let Some(texture) = self.lane_gogo.as_ref() {
                let (scale_y, offset_y) = gogo_lane_reveal(gogo_elapsed_ms);
                if !emit(static_gameplay_sprite(
                    GameplaySpriteTexture::GogoLane,
                    (0, 0, texture.width, texture.height),
                    (
                        self.lane_pos.0 * scale,
                        (self.lane_pos.1 + offset_y) * scale,
                        texture.width as f32 * scale,
                        texture.height as f32 * scale * scale_y,
                    ),
                    1.0,
                )) {
                    return false;
                }
            }
        }
        for (index, kind) in [
            GameplaySpriteTexture::LaneFlashRed,
            GameplaySpriteTexture::LaneFlashBlue,
            GameplaySpriteTexture::LaneFlashHit,
        ]
        .into_iter()
        .enumerate()
        {
            if opacity[index] == 0 {
                continue;
            }
            let Some(texture) = self.lane_flashes[index].as_ref() else {
                continue;
            };
            if !emit(static_gameplay_sprite(
                kind,
                (0, 0, texture.width, texture.height),
                (
                    self.lane_pos.0 * scale,
                    self.lane_pos.1 * scale,
                    texture.width as f32 * scale,
                    texture.height as f32 * scale,
                ),
                f32::from(opacity[index]) / 255.0,
            )) {
                return false;
            }
        }
        if !self.visit_branch_sprites(branch, scale, true, &mut emit) {
            return false;
        }
        self.visit_lane_frame_sprites(scale, course_index, emit)
    }

    /// CActImplLaneTaiko AC15 transition: higher lane over lower lane,
    /// text slides by 20 logical pixels using the source's Back easing.
    pub(crate) fn visit_branch_sprites(
        &self,
        branch: Option<(i32, i32, f32)>,
        gs: f32,
        text: bool,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some((from, to, age)) = branch else {
            return true;
        };
        let from = from.clamp(0, 2) as usize;
        let to = to.clamp(0, 2) as usize;
        let textures = if text {
            &self.branch_texts
        } else {
            &self.branch_bases
        };
        if textures.iter().any(Option::is_none) {
            return true;
        }
        let bases = [
            GameplaySpriteTexture::BranchBaseNormal,
            GameplaySpriteTexture::BranchBaseExpert,
            GameplaySpriteTexture::BranchBaseMaster,
        ];
        let texts = [
            GameplaySpriteTexture::BranchTextNormal,
            GameplaySpriteTexture::BranchTextExpert,
            GameplaySpriteTexture::BranchTextMaster,
        ];
        let kinds = if text { texts } else { bases };
        let mut draw = |route: usize, alpha: f32, dy: f32| {
            if alpha <= 0.0 {
                return true;
            }
            let tex = textures[route].as_ref().unwrap();
            emit(static_gameplay_sprite(
                kinds[route],
                (0, 0, tex.width, tex.height),
                (
                    self.lane_pos.0 * gs,
                    (self.lane_pos.1 + dy) * gs,
                    tex.width as f32 * gs,
                    tex.height as f32 * gs,
                ),
                alpha,
            ))
        };
        if from == to || age >= 600.0 {
            return draw(to, 1.0, 0.0);
        }
        // The legacy timer begins at 6/255 and first ticks after 30ms,
        // then increments by 10 every 8ms.
        let steps = if age < 30.0 {
            0.0
        } else {
            ((age - 30.0) / 8.0).floor() + 1.0
        };
        let alpha = ((6.0 + 10.0 * steps) / 255.0).min(1.0);
        if text {
            if steps >= 20.0 {
                return draw(to, 1.0, 0.0);
            }
            let p = ((1.0 + steps) / 20.0).min(1.0);
            let ease = |v: f32| v * v * (2.70158 * v - 1.70158);
            let distance = if to > from { -20.0 } else { 20.0 } * self.resolution.1 / 720.0;
            draw(from, 1.0 - alpha, distance * ease(p))
                && draw(to, alpha, distance * (-1.0 + ease(p)))
        } else {
            draw(from.min(to), 1.0, 0.0)
                && draw(
                    from.max(to),
                    if to > from { alpha } else { 1.0 - alpha },
                    0.0,
                )
        }
    }

    pub fn gogo_fire_sprite(
        &self,
        active: bool,
        cue: Option<tja_render::GogoEffectDraw>,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        // The source advances its entrance counter in the GOGO background
        // block, so a missing optional background leaves that counter at 0.
        let cue = cue.map(|mut cue| {
            if self.lane_gogo.is_none() {
                cue.elapsed_ms = 0.0;
            }
            cue
        });
        self.gogo_effects.fire_sprite(active, cue, gs)
    }

    pub fn visit_score_rank_sprites(
        &self,
        ages: &[Option<f32>; 7],
        gs: f32,
        course: i32,
        emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.score_rank_popup
            .visit(ages, gs, course, self.judge_move, emit)
    }

    pub fn visit_gogo_splash_sprites(
        &self,
        cue: Option<tja_render::GogoEffectDraw>,
        gs: f32,
        course: i32,
        emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.gogo_effects.visit_splash(cue, gs, course, emit)
    }

    pub fn bar_sprite_command(
        &self,
        x: f32,
        note_y: f32,
        gs: f32,
        anchor_time_ms: f32,
        velocity: (f32, f32),
    ) -> Option<GameplaySpriteDraw> {
        self.bar_sprite_with_branch(x, note_y, gs, anchor_time_ms, velocity, false)
    }

    pub fn bar_sprite_with_branch(
        &self,
        x: f32,
        note_y: f32,
        gs: f32,
        anchor_time_ms: f32,
        velocity: (f32, f32),
        branch: bool,
    ) -> Option<GameplaySpriteDraw> {
        let (texture, kind) = if branch && self.bar_branch.is_some() {
            (self.bar_branch.as_ref()?, GameplaySpriteTexture::BarBranch)
        } else {
            (self.bar.as_ref()?, GameplaySpriteTexture::Bar)
        };
        let cell_w = self.notes_cell_w as usize;
        let cell_h = self.notes_cell_h as usize;
        if cell_w == 0 || cell_h == 0 || texture.width == 0 || texture.height == 0 {
            return None;
        }
        let source_h = cell_h.min(texture.height);
        // x/y and velocity are already raster-space values. Only texture
        // dimensions and the skin-local cell offset need the raster scale.
        // CStage演奏ドラム画面 uses integer division for this offset.
        let cell_offset = (cell_w as i64 - texture.width as i64) / 2;
        let centered_x = x + cell_offset as f32 * gs;
        Some(animated_gameplay_sprite(
            kind,
            (0, 0, texture.width, source_h),
            (
                centered_x,
                note_y,
                texture.width as f32 * gs,
                source_h as f32 * gs,
            ),
            1.0,
            anchor_time_ms,
            velocity,
            0.0,
            false,
        ))
    }

    pub fn compatibility_asset_diagnostics(&self) -> String {
        format!("branchBar={} levelUp={} levelDown={} bomb={} norma={} killzone={} dancerActors={} runner={}",
            self.bar_branch.is_some(),self.level_change[0].is_some(),self.level_change[1].is_some(),
            self.hit_bomb.is_some(),self.gauge_norma_base.is_some(),self.gauge_killzone.is_some(),
            self.dancer.as_ref().map_or(0,|d|d.frames.len()),self.runner.is_some())
    }

    pub fn runner_parameters(&self) -> Option<(f32, f32)> {
        self.runner
            .as_ref()
            .map(|runner| (runner.timer_ms, runner.width))
    }
    pub fn visit_runner_sprites(
        &self,
        cues: &[tja_render::RunnerDraw],
        gs: f32,
        emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.runner
            .as_ref()
            .is_none_or(|runner| runner.visit(cues, gs, emit))
    }

    pub fn level_change_sprite(
        &self,
        branch: Option<(i32, i32, f32)>,
        gs: f32,
    ) -> Option<GameplaySpriteDraw> {
        let (from, to, age) = branch?;
        if from == to
            || !(0.0..1000.0).contains(&age)
            || self.level_change.iter().any(Option::is_none)
        {
            return None;
        }
        let index = usize::from(to < from);
        let texture = self.level_change[index].as_ref()?;
        let (alpha, scale) = match age as u32 {
            0..=20 => (60., 1.14),
            21..=40 => (60., 1.19),
            41..=60 => (220., 1.23),
            61..=80 => (230., 1.19),
            81..=100 => (240., 1.14),
            101..=120 => (255., 1.04),
            _ => (255., 1.),
        };
        let w = texture.width as f32 * scale;
        let h = texture.height as f32 * scale;
        Some(static_gameplay_sprite(
            if index == 0 {
                GameplaySpriteTexture::LevelUp
            } else {
                GameplaySpriteTexture::LevelDown
            },
            (0, 0, texture.width, texture.height),
            (
                (self.level_change_pos.0 - w / 2.) * gs,
                (self.level_change_pos.1 - h / 2.) * gs,
                w * gs,
                h * gs,
            ),
            alpha / 255.,
        ))
    }

    pub fn hardware_gameplay_hud_sprites_supported(&self) -> bool {
        // Optional animation-only HUD sheets have sprite fallbacks or are skipped by the
        // shared command builders, so their absence must not disable hardware rendering.
        self.gauge_base.is_some()
            && self.gauge.is_some()
            && self.taiko_base.is_some()
            && self.taiko_don.is_some()
            && self.taiko_ka.is_some()
            && self.score.is_some()
            && self.score_add.is_some()
            && self.combo.is_some()
            && self.combo_big.is_some()
            && self.judge.is_some()
            && self.bar.is_some()
    }

    pub fn visit_score_sprites(
        &self,
        value: u64,
        pulse_elapsed_ms: Option<f32>,
        gs: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some(texture) = &self.score else {
            return false;
        };
        let cell_w = self.score_cell.0 as usize;
        let cell_h = self.score_cell.1 as usize;
        if cell_w == 0 || cell_h == 0 || cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let columns = (texture.width / cell_w).max(1);
        let mut digits = [0u8; 20];
        let full_count = decimal_digits(value, &mut digits);
        let padding = 7usize.saturating_sub(full_count);
        // CAct演奏スコア共通: 12 steps, 13ms each, anchored at the bottom.
        const SCALE: [f32; 12] = [
            1.0, 1.05, 1.10, 1.11, 1.12, 1.125, 1.12, 1.08, 1.065, 1.03, 1.015, 1.0,
        ];
        let scale_y = pulse_elapsed_ms.map_or(1.0, |age| {
            SCALE[((age.max(0.0) / 13.0).floor() as usize).min(11)]
        });
        let (x, y) = self.score_pos;
        for (index, digit) in digits[..full_count].iter().enumerate() {
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::Score,
                (
                    (*digit as usize).min(columns - 1) * cell_w,
                    0,
                    cell_w,
                    cell_h,
                ),
                (
                    (x + (padding + index) as f32 * self.score_padding) * gs,
                    (y - cell_h as f32 * scale_y) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs * scale_y,
                ),
                1.0,
            )) {
                return false;
            }
        }
        true
    }

    pub fn visit_score_add_sprites(
        &self,
        value: u64,
        elapsed_ms: f32,
        gs: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if value == 0 || elapsed_ms >= 930.0 {
            return true;
        }
        let Some(texture) = &self.score_add else {
            return false;
        };
        let cell_w = self.score_cell.0 as usize;
        let cell_h = self.score_cell.1 as usize;
        if cell_w == 0 || cell_h == 0 || cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let tick = (elapsed_ms / 2.0).floor() as i32;
        let (x_add, y_add, alpha) = if tick < 10 {
            (25.0, 0.0, 150.0 / 255.0)
        } else if tick < 20 {
            (10.0, 0.0, 200.0 / 255.0)
        } else if tick < 30 {
            (-5.0, 0.0, 250.0 / 255.0)
        } else if tick < 40 {
            (-9.0, 0.0, 1.0)
        } else if tick < 50 {
            (-10.0, 0.0, 1.0)
        } else if tick < 60 {
            (-9.0, 0.0, 1.0)
        } else if tick < 70 {
            (-5.0, 0.0, 1.0)
        } else if tick < 80 {
            (-3.0, 0.0, 1.0)
        } else {
            let alpha = if tick > 210 { 0.0 } else { 1.0 };
            let y_add = if tick > 200 {
                12.0
            } else if tick > 190 {
                5.0
            } else if tick > 180 {
                0.0
            } else if tick > 170 {
                -6.0
            } else if tick > 150 {
                -8.0
            } else if tick > 140 {
                -7.0
            } else if tick > 130 {
                -5.0
            } else if tick > 120 {
                -1.0
            } else {
                0.0
            };
            let alpha = if tick > 200 && tick <= 210 {
                150.0 / 255.0
            } else if tick > 190 && tick <= 200 {
                200.0 / 255.0
            } else {
                alpha
            };
            (0.0, y_add, alpha)
        };
        if alpha <= 0.0 {
            return true;
        }
        let mut digits = [0u8; 20];
        let full_count = decimal_digits(value, &mut digits);
        let padding = 7usize.saturating_sub(full_count);
        let columns = (texture.width / cell_w).max(1);
        let (x, y) = self.score_add_pos;
        if self.score_add_plus
            && columns > 10
            && !emit(static_gameplay_sprite(
                GameplaySpriteTexture::ScoreAdd,
                (10 * cell_w, 0, cell_w, cell_h),
                (
                    (x + x_add + (padding as f32 - 1.0) * self.score_padding) * gs,
                    (y + y_add - cell_h as f32) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs,
                ),
                alpha,
            ))
        {
            return false;
        }
        for (index, digit) in digits[..full_count].iter().enumerate() {
            if !emit(static_gameplay_sprite(
                GameplaySpriteTexture::ScoreAdd,
                (
                    (*digit as usize).min(columns - 1) * cell_w,
                    0,
                    cell_w,
                    cell_h,
                ),
                (
                    (x + x_add + (padding + index) as f32 * self.score_padding) * gs,
                    (y + y_add - cell_h as f32) * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs,
                ),
                alpha,
            )) {
                return false;
            }
        }
        true
    }

    pub fn visit_combo_sprites(
        &self,
        value: u32,
        gs: f32,
        animation: ComboAnimationFrame,
        guide_index: usize,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if value == 0 {
            return true;
        }
        let mut digits = [0u8; 10];
        let digit_count = decimal_digits(value as u64, &mut digits);
        if digit_count == 0 {
            return true;
        }
        let combo_cell = if digit_count <= 2 {
            self.combo_cell
        } else {
            self.combo_cell_ex
        };
        let (cell_w, cell_h) = (combo_cell.0 as usize, combo_cell.1 as usize);
        if cell_w == 0 || cell_h == 0 {
            return false;
        }
        let (texture, texture_slot, position, padding, category) = if digit_count <= 2 {
            let (texture, slot) = if digit_count == 2 && value >= 50 {
                self.combo_midium
                    .as_ref()
                    .map(|texture| (Some(texture), GameplaySpriteTexture::ComboMidium))
                    .unwrap_or((self.combo.as_ref(), GameplaySpriteTexture::Combo))
            } else {
                (self.combo.as_ref(), GameplaySpriteTexture::Combo)
            };
            (texture, slot, self.combo_pos, self.combo_padding.0, 0usize)
        } else if digit_count == 3 {
            let (texture, slot) = self
                .combo_huge
                .as_ref()
                .filter(|_| value >= 300)
                .map(|texture| (Some(texture), GameplaySpriteTexture::ComboHuge))
                .or_else(|| {
                    self.combo_big
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::ComboBig))
                })
                .or_else(|| {
                    self.combo
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::Combo))
                })
                .unwrap_or((None, GameplaySpriteTexture::ComboHuge));
            (
                texture,
                slot,
                self.combo_ex_pos,
                self.combo_padding.1,
                1usize,
            )
        } else {
            let (texture, slot) = self
                .combo_huge
                .as_ref()
                .map(|texture| (Some(texture), GameplaySpriteTexture::ComboHuge))
                .or_else(|| {
                    self.combo_big
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::ComboBig))
                })
                .or_else(|| {
                    self.combo
                        .as_ref()
                        .map(|texture| (Some(texture), GameplaySpriteTexture::Combo))
                })
                .unwrap_or((None, GameplaySpriteTexture::ComboHuge));
            (
                texture,
                slot,
                (self.combo_ex4_pos.0, self.combo_ex_pos.1),
                self.combo_padding.2,
                2usize,
            )
        };
        let Some(texture) = texture else { return false };
        if cell_w > texture.width || cell_h > texture.height {
            return false;
        }
        let right_x = match digit_count {
            1 => position.0,
            2 => position.0 + (padding / 2.0).trunc(),
            3 => position.0 + padding,
            count if count % 2 == 0 => {
                position.0 + (padding / 2.0).trunc() + padding * (count / 2 - 1) as f32
            }
            count => position.0 + padding * ((count - 1) / 2) as f32,
        };
        let combo_tick = animation.bounce_tick.min(12) as usize;
        const COMBO_SCALE: [f32; 13] = [
            0.0, 0.042, 0.120, 0.160, 0.180, 0.120, 0.110, 0.095, 0.086, 0.044, 0.032, 0.011, 0.0,
        ];
        let x_scale = self.combo_scale[category].max(0.01);
        // The original keeps four-plus digit height at 1.0 even when the
        // configured X scale shrinks a long combo to fit the panel.
        let y_scale =
            (if digit_count >= 4 { 1.0 } else { x_scale } + COMBO_SCALE[combo_tick]).max(0.01);
        let mut emit_bottom_center =
            |texture: &Texture, slot: GameplaySpriteTexture, x: f32, y: f32| {
                let width = texture.width as f32 * gs;
                let height = texture.height as f32 * gs;
                emit(static_gameplay_sprite(
                    slot,
                    (0, 0, texture.width, texture.height),
                    (x * gs - width / 2.0, y * gs - height, width, height),
                    1.0,
                ))
            };
        if let Some(text) = &self.combo_text {
            if !emit_bottom_center(
                text,
                GameplaySpriteTexture::ComboText,
                self.combo_text_pos.0,
                self.combo_text_pos.1,
            ) {
                return false;
            }
        }
        if let Some(guide) = self
            .combo_guides
            .get(guide_index.min(2))
            .and_then(Option::as_ref)
        {
            let slot = match guide_index.min(2) {
                0 => GameplaySpriteTexture::ComboGuide0,
                1 => GameplaySpriteTexture::ComboGuide1,
                _ => GameplaySpriteTexture::ComboGuide2,
            };
            if !emit_bottom_center(guide, slot, self.combo_text_pos.0, self.combo_text_pos.1) {
                return false;
            }
        }
        for index in 0..digit_count {
            let digit = digits[digit_count - index - 1].min(9) as usize;
            let x = right_x - padding * index as f32;
            let width = cell_w as f32 * x_scale * gs;
            let height = cell_h as f32 * y_scale * gs;
            if !emit(static_gameplay_sprite(
                texture_slot,
                (digit * cell_w, 0, cell_w, cell_h),
                (
                    x * gs - width / 2.0,
                    position.1 * gs - height,
                    width,
                    height,
                ),
                1.0,
            )) {
                return false;
            }
            // Source order is text/guide, then each digit and its sparkles.
            if let Some(effect) = self.combo_effect.as_ref().filter(|_| value >= 50) {
                let effect_tick = animation.effect_tick.min(35) as i32;
                let effect_scale = self.combo_scale[category].max(0.01);
                let effect_x_step = self.combo_cell_ex.0 as f32 / 4.0 * effect_scale;
                let effect_y_step = self.combo_cell_ex.1 as f32 / 4.0 * effect_scale;
                let mut draw_effect = |x: f32, y: f32| {
                    let width = effect.width as f32 * gs;
                    let height = effect.height as f32 * gs;
                    emit(static_gameplay_sprite(
                        GameplaySpriteTexture::ComboEffect,
                        (0, 0, effect.width, effect.height),
                        (x * gs - width / 2.0, y * gs - height, width, height),
                        1.0,
                    ))
                };
                if effect_tick < 13
                    && !draw_effect(
                        x,
                        self.combo_ex_pos.1
                            - effect_y_step
                            - (effect_tick as f32 * 1.05).trunc()
                            - 13.0,
                    )
                {
                    return false;
                }
                if (8..23).contains(&effect_tick)
                    && !draw_effect(
                        x + effect_x_step,
                        self.combo_ex_pos.1
                            - effect_y_step
                            - ((effect_tick - 10) as f32 * 1.05).trunc()
                            - 3.0,
                    )
                {
                    return false;
                }
                if (17..32).contains(&effect_tick)
                    && !draw_effect(
                        x - effect_x_step,
                        self.combo_ex_pos.1
                            - effect_y_step
                            - (effect_tick as f32 * 1.05 - 20.0).trunc()
                            - 8.0,
                    )
                {
                    return false;
                }
            }
        }
        true
    }

    pub fn visit_judgement_sprites(
        &self,
        scene: &tja_render::SceneState,
        latest: Option<(usize, f32)>,
        gs: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        if let Some(texture) = &self.hit_bomb {
            let w = texture.width / 7;
            let h = texture.height / 4;
            for popup in scene
                .judge_popups
                .iter()
                .filter(|p| p.row == 4 && p.elapsed_ms < 175.)
            {
                let n = (popup.elapsed_ms.max(0.) / 25.).floor() as usize;
                if w > 0
                    && h > 0
                    && !emit(static_gameplay_sprite(
                        GameplaySpriteTexture::HitBomb,
                        (n * w, 0, w, h),
                        (
                            (self.hit_explosion_pos.0 + scene.judge_position_offset.0) * gs,
                            (self.hit_explosion_pos.1 + scene.judge_position_offset.1) * gs,
                            w as f32 * gs,
                            h as f32 * gs,
                        ),
                        1.,
                    ))
                {
                    return false;
                }
            }
        }
        let x = self.judge_pos.0 + scene.judge_position_offset.0;
        let y = self.judge_pos.1 + scene.judge_position_offset.1;
        if scene.judge_popups.is_empty() {
            if let Some((row, age)) = latest {
                return self.visit_judge_popup_sprites(row, x, y, gs, age, emit);
            }
        }
        let popups = if self.judge_overlap {
            &scene.judge_popups[..]
        } else {
            &scene.judge_popups[scene.judge_popups.len().saturating_sub(1)..]
        };
        for popup in popups {
            if !self.visit_judge_popup_sprites(popup.row, x, y, gs, popup.elapsed_ms, &mut emit) {
                return false;
            }
        }
        true
    }

    pub fn visit_judge_popup_sprites(
        &self,
        row: usize,
        x: f32,
        y: f32,
        gs: f32,
        elapsed_ms: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let Some(texture) = &self.judge else {
            return false;
        };
        let rows = if self.format == crate::config::SkinFormat::OpenTaiko05 {
            4
        } else {
            self.judge_rows
        };
        let cell_h = texture.height / rows;
        if cell_h == 0 {
            return false;
        }
        // Old four-row sheets have no mine art. Missing optional artwork
        // must not disable the complete hardware stream.
        if row >= rows {
            return true;
        }
        let (move_value, opacity) = judge_animation_values(elapsed_ms);
        if opacity == 0.0 {
            return true;
        }
        let dx = (x + move_value * self.judge_move.0) * gs;
        let dy = (y + move_value * self.judge_move.1) * gs;
        emit(static_gameplay_sprite(
            GameplaySpriteTexture::JudgePopup,
            (0, row * cell_h, texture.width, cell_h),
            (dx, dy, texture.width as f32 * gs, cell_h as f32 * gs),
            opacity,
        ))
    }
}
