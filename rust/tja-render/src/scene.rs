use super::*;

/// Note snapshot the scene draws (plain data so any engine snapshot can feed it).
#[derive(Clone, Copy, Debug)]
pub struct NoteDraw {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub don: bool,
}

/// One OpenTaiko FlyingNotes animation currently in flight.
#[derive(Clone, Copy, Debug)]
pub struct FlyingNoteDraw {
    pub elapsed_ms: f32,
    pub column: usize,
}

/// One OpenTaiko CActImplChipEffects animation after a flying note arrives.
#[derive(Clone, Copy, Debug)]
pub struct HitEffectDraw {
    pub elapsed_ms: f32,
    pub column: usize,
}

/// CActImplFireworks at the judgement point, separate from soul arrival FX.
#[derive(Clone, Copy, Debug)]
pub struct HitImpactDraw {
    pub face_frame: Option<usize>,
    pub small_frame: Option<usize>,
    pub big_frame: Option<usize>,
    pub good: bool,
    pub big: bool,
    pub position_offset: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JudgePopupDraw {
    pub row: usize,
    pub elapsed_ms: f32,
}

/// One gameplay frame's drawable state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunnerDraw {
    pub x: f32,
    pub elapsed_ms: f32,
    pub miss: bool,
    pub seed: u32,
}

#[derive(Clone)]
pub struct SceneState {
    /// Independent training background clock; notes continue to use audio time.
    pub training_background_ms: Option<f64>,
    pub runners: Vec<RunnerDraw>,
    /// (previous route, target route, audio-clock age in milliseconds).
    pub branch: Option<(i32, i32, f32)>,
    pub judge_popups: Vec<JudgePopupDraw>,
    /// Authored-coordinate JPOS displacement, shared by all queued popups.
    pub judge_position_offset: (f32, f32),
    pub notes: Vec<NoteDraw>,
    pub flying_notes: Vec<FlyingNoteDraw>,
    pub hit_effects: Vec<HitEffectDraw>,
    pub hit_impacts: Vec<HitImpactDraw>,
    /// Bar-line x positions at the current clock time.
    pub bars: Vec<f32>,
    /// Audio-clock pixels/second for each matching bar position.
    pub bar_velocities: Vec<f32>,
    pub branch_bars: Vec<bool>,
    pub don_flash: bool,
    pub kat_flash: bool,
    /// OpenTaiko Mtaiko pad brightness in Don-left, Don-right, Ka-left,
    /// Ka-right order. Each pad decays independently after an input.
    /// Input order: Don-left, Don-right, Ka-left, Ka-right. The skin renderer
    /// reorders these four independent counters to OpenTaiko's draw order.
    pub taiko_pad_brightness: [u8; 4],
    /// LaneFlash draw order: red, blue, then the successful-hit yellow layer.
    pub lane_flash_opacity: [u8; 3],
    /// GOGO time active (lane background swap).
    pub gogo: bool,
    pub gogo_effect: Option<GogoEffectDraw>,
    /// Current combo count (0 hides the counter).
    pub combo: u32,
    /// CStage Chara_MissCount, independent of score counters and rolls.
    pub character_misses: u32,
    /// `IsStageFailed` of the player (CStagePlayScreenCommon.cs:2756): the hard/extreme gauge ran out, or the tower's
    /// lives did. Stays set for the rest of the play.
    pub stage_failed: bool,
    /// OpenTaiko's SongPlaybackSpeed (CTja.cs:4779): chart time per real time, 1 at normal speed.
    pub chart_speed: f32,
    pub combo_animation: ComboAnimationFrame,
    pub combo_balloon: Option<(i64, f32)>,
    /// Current score shown by the gameplay skin.
    pub score: u64,
    /// CActImplScore bounce counter age (13ms steps); absent before any add.
    pub score_pulse_elapsed_ms: Option<f32>,
    /// Ages of independently triggered CActImplScoreRank counters.
    pub score_rank_elapsed_ms: [Option<f32>; 7],
    /// Most recent score increment and its audio-clock age.
    pub score_add: u64,
    pub score_add_elapsed_ms: f32,
    /// Soul gauge percentage in OpenTaiko's 0..100 space.
    pub gauge: f32,
    /// OpenTaiko chip/soul effect age measured on the audio clock.
    pub hit_effect_elapsed_ms: f32,
    /// Notes.png column used by the hit effect (the same lane column as the
    /// flying note which reached the soul gauge).
    pub hit_effect_column: usize,
    /// Live judgement totals used by OpenTaiko's gameplay judge meter.
    pub perfect: i64,
    pub good: i64,
    pub bad: i64,
    pub mine: i64,
    pub roll_hits: i64,
    /// The notes of the route the player is on now (`UNSAFE_RouteNotesCount`): the EXTREME kill zone's
    /// denominator, changed when a branch is chosen.
    pub gauge_route_total: usize,
    pub firework_flights: Vec<FlyingNoteDraw>,
    pub roll_hud: Option<RollHudDraw>,
    pub balloon_actor: Option<BalloonActorDraw>,
    pub kusudama: Option<KusudamaDraw>,
}

/// Frozen CAct演奏Combo共通 counters, shared by CPU and sprite rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComboAnimationFrame {
    pub bounce_tick: u8,
    pub effect_tick: u8,
}

impl Default for ComboAnimationFrame {
    fn default() -> Self {
        Self {
            bounce_tick: 12,
            effect_tick: 0,
        }
    }
}

/// Advance the source's 12 ms bounce and 16 ms/36-step sparkle on song time.
/// Sampling is read-only; extra display callbacks cannot change either phase.
pub struct ComboAnimation {
    epoch_ms: f64,
    boundary_ms: f64,
    bounce_tick: u8,
}

impl ComboAnimation {
    pub fn new(epoch_ms: f64) -> Self {
        Self {
            epoch_ms,
            boundary_ms: epoch_ms,
            bounce_tick: 0,
        }
    }

    fn bounce_steps(&self, time_ms: f64) -> f64 {
        ((time_ms - self.boundary_ms).max(0.0) / 12.0).floor()
    }

    pub fn note_hit(&mut self, time_ms: f64) {
        let steps = self.bounce_steps(time_ms);
        // Setting CurrentValue in the original does not reset the timer's
        // fractional phase. A hit while running restarts at 1, otherwise 0.
        self.bounce_tick = if self.bounce_tick as f64 + steps < 12.0 {
            1
        } else {
            0
        };
        self.boundary_ms += steps * 12.0;
    }

    pub fn frame(&self, time_ms: f64) -> ComboAnimationFrame {
        ComboAnimationFrame {
            bounce_tick: (self.bounce_tick as f64 + self.bounce_steps(time_ms)).min(12.0) as u8,
            effect_tick: (((time_ms - self.epoch_ms).max(0.0) / 16.0).floor() % 36.0) as u8,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RollHudDraw {
    pub kind: tja_core::NoteType,
    pub hits: i64,
    pub total: i32,
    pub frame_elapsed_ms: f32,
    pub hit_elapsed_ms: f32,
    /// JPOS displacement in the authored skin coordinate space.
    pub position_offset: (f32, f32),
}

/// One audio-clocked GOGO cue, shared by CPU and sprite renderers. The splash
/// outlives its range; the looping fire phase belongs to stage activation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GogoEffectDraw {
    pub elapsed_ms: f64,
    pub animation_ms: f64,
    /// JPOS displacement in authored skin coordinates.
    pub position_offset: (f32, f32),
}
#[derive(Clone, Copy, Debug)]
pub struct BalloonActorDraw {
    pub kind: tja_core::NoteType,
    pub phase: usize,
    pub elapsed_ms: f32,
    /// Time since the note head; Kusudama's 0..1000 entry counter ticks at 0.4ms.
    pub entry_elapsed_ms: f32,
    pub position_offset: (f32, f32),
}

/// The note head and its result survive missed display frames; renderers own
/// the Lua VM and never run script/image work in the judgement/audio callback.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KusudamaDraw {
    pub note_id: u32,
    pub start_time_ms: f64,
    pub now_ms: f64,
    pub outcome: Option<(bool, f64)>,
}

/// Stable gameplay draw order shared by the CPU renderer and future GPU
/// backends.  Keeping this as data makes visual-regression audits able to
/// compare layer order without duplicating the renderer's comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameplayLayer {
    Background,
    Lane,
    Bars,
    Notes,
    Combo,
    Judge,
    Drum,
}

pub const GAMEPLAY_DRAW_ORDER: [GameplayLayer; 7] = [
    GameplayLayer::Background,
    GameplayLayer::Lane,
    GameplayLayer::Judge,
    GameplayLayer::Bars,
    GameplayLayer::Notes,
    GameplayLayer::Combo,
    GameplayLayer::Drum,
];

impl SceneState {
    pub fn empty() -> SceneState {
        SceneState {
            gauge_route_total: 0,
            training_background_ms: None,
            branch: None,
            runners: Vec::new(),
            judge_popups: Vec::new(),
            judge_position_offset: (0.0, 0.0),
            notes: Vec::new(),
            flying_notes: Vec::new(),
            hit_effects: Vec::new(),
            hit_impacts: Vec::new(),
            bars: Vec::new(),
            bar_velocities: Vec::new(),
            branch_bars: Vec::new(),
            don_flash: false,
            kat_flash: false,
            taiko_pad_brightness: [0; 4],
            lane_flash_opacity: [0; 3],
            gogo: false,
            gogo_effect: None,
            combo: 0,
            character_misses: 0,
            stage_failed: false,
            chart_speed: 1.0,
            combo_animation: ComboAnimationFrame::default(),
            combo_balloon: None,
            score: 0,
            score_rank_elapsed_ms: [None; 7],
            score_add: 0,
            score_pulse_elapsed_ms: None,
            score_add_elapsed_ms: 0.0,
            gauge: 0.0,
            hit_effect_elapsed_ms: -1.0,
            hit_effect_column: 1,
            perfect: 0,
            good: 0,
            bad: 0,
            mine: 0,
            roll_hits: 0,
            firework_flights: Vec::with_capacity(32),
            roll_hud: None,
            balloon_actor: None,
            kusudama: None,
        }
    }

    /// Clear only the per-frame contents while retaining the backing storage.
    /// The gameplay renderer calls this from its hot path; keeping capacity
    /// here avoids a fresh allocation on every frame.
    pub fn clear(&mut self) {
        self.runners.clear();
        self.judge_popups.clear();
        self.judge_position_offset = (0.0, 0.0);
        self.notes.clear();
        self.flying_notes.clear();
        self.hit_effects.clear();
        self.hit_impacts.clear();
        self.bars.clear();
        self.bar_velocities.clear();
        self.branch_bars.clear();
        self.don_flash = false;
        self.kat_flash = false;
        self.taiko_pad_brightness = [0; 4];
        self.lane_flash_opacity = [0; 3];
        self.gogo = false;
        self.gogo_effect = None;
        self.combo = 0;
        self.combo_animation = ComboAnimationFrame::default();
        self.combo_balloon = None;
        self.score = 0;
        self.score_rank_elapsed_ms = [None; 7];
        self.score_add = 0;
        self.score_pulse_elapsed_ms = None;
        self.score_add_elapsed_ms = 0.0;
        self.gauge = 0.0;
        self.hit_effect_elapsed_ms = -1.0;
        self.hit_effect_column = 1;
        self.perfect = 0;
        self.good = 0;
        self.bad = 0;
        self.mine = 0;
        self.roll_hits = 0;
        self.firework_flights.clear();
        self.roll_hud = None;
        self.balloon_actor = None;
        self.kusudama = None;
    }

    /// CAct演奏Combo共通: a miss or mine overrides the good/all-perfect guide.
    pub fn combo_guide_index(&self) -> usize {
        if self.bad > 0 || self.mine > 0 {
            0
        } else if self.good > 0 {
            1
        } else {
            2
        }
    }
}

/// Draw one gameplay frame per OpenTaiko's draw order:
/// background → lane → bar lines → notes → judge frame → drum → hit flash.
pub fn draw_gameplay(frame: &mut Frame, layout: &GameplayLayout, state: &SceneState) {
    let lane_height = layout.note_radius * 2.0 + 24.0;
    for layer in GAMEPLAY_DRAW_ORDER {
        match layer {
            GameplayLayer::Background => frame.fill(layout.background_color),
            GameplayLayer::Lane => frame.fill_rect(
                0.0,
                layout.lane_y - lane_height / 2.0,
                layout.resolution_x,
                lane_height,
                layout.lane_color,
            ),
            GameplayLayer::Bars => {
                for x in &state.bars {
                    frame.fill_rect(
                        *x,
                        layout.lane_y - lane_height / 2.0,
                        3.0,
                        lane_height,
                        layout.bar_color,
                    );
                }
            }
            GameplayLayer::Notes => {
                for note in &state.notes {
                    let color = if note.don {
                        layout.note_color_don
                    } else {
                        layout.note_color_kat
                    };
                    frame.fill_circle(note.x, note.y, note.radius, color);
                }
            }
            GameplayLayer::Combo => {
                // Temporary font drawing until Combo textures land: dark
                // outline offsets keep it readable over the lane.
                let combo = layout.displayed_combo(state.combo);
                if combo > 0 {
                    let (cx, cy, cs) = (layout.combo_x, layout.combo_y, 4.0);
                    for (ox, oy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
                        draw_decimal(frame, combo, cx + ox, cy + oy, cs, 0xFF000000);
                    }
                    draw_decimal(frame, combo, cx, cy, cs, 0xFFFFFFFF);
                }
            }
            GameplayLayer::Judge => {
                draw_judge_frame(frame, layout);
            }
            GameplayLayer::Drum => {
                // Daijiro-style lower drum (config-placed mobile overlay).
                let flash = state.don_flash || state.kat_flash;
                let flash_grow = if flash { 14.0 } else { 0.0 };
                frame.fill_circle(
                    layout.drum_cx,
                    layout.drum_cy,
                    layout.drum_radius + flash_grow / 2.0,
                    layout.drum_rim_color,
                );
                let face_color = if flash {
                    blend(layout.drum_face_color, 0xFF, 0xD0, 0x60, 0.45)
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
        }
    }
}

/// OpenTaiko's persistent double-ring judge frame. The bundled SimpleStyle
/// skin does not ship a Judge_Frame texture, so keep the same geometry as its
/// 720p reference asset in the shared renderer instead of dropping the target
/// marker entirely.
pub fn draw_judge_frame(frame: &mut Frame, layout: &GameplayLayout) {
    let outer = (layout.note_radius - 8.0).max(1.0);
    let outer_hole = (outer - 8.0).max(1.0);
    let inner = (layout.note_radius - 33.0).max(1.0);
    let inner_hole = (inner - 7.0).max(1.0);
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        outer,
        0xFF727272,
    );
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        outer_hole,
        layout.lane_color,
    );
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        inner,
        0xFF9A9A9A,
    );
    frame.fill_circle(
        layout.judge_frame_x,
        layout.judge_frame_y,
        inner_hole,
        layout.lane_color,
    );
}

/// x of a chip at `chip_time` judged at `now`, per OpenTaiko normal scroll
/// (one beat = px_per_beat at scroll 1).
pub fn note_x(
    layout: &GameplayLayout,
    chip_time_ms: f64,
    now_ms: f64,
    bpm: f64,
    scroll: f32,
) -> f32 {
    let beats = (chip_time_ms - now_ms) * bpm / 60000.0;
    layout.judge_x + (beats as f32) * layout.px_per_beat * scroll
}

/// OpenTaiko's bar-line position uses the bar's captured scroll cursor rather
/// than assuming that every bar is normal time-based scroll. This matters for
/// `#HBSCROLL`, `#BMSCROLL`, and charts that change BPM/scroll between bars.
pub fn bar_x(
    layout: &GameplayLayout,
    course: &TjaCourse,
    bar: &TjaBar,
    now_ms: f64,
    current_branch: i32,
) -> f32 {
    let branch = if (0..=2).contains(&bar.branch) {
        bar.branch
    } else {
        current_branch
    };
    let n4 = match bar.scroll_mode {
        ScrollMode::Bm | ScrollMode::Hb => {
            (bar.scroll_position - course.musical_position_at(now_ms, branch)) / 16.0
        }
        ScrollMode::Normal => (bar.time_ms - now_ms) * bar.bpm / 240_000.0,
    };
    let scroll = if matches!(bar.scroll_mode, ScrollMode::Bm) {
        1.0
    } else {
        bar.scroll as f64
    };
    let distance = (n4 * scroll * 4.0 * layout.px_per_beat as f64) as f32;
    layout.judge_x + distance.trunc()
}

/// OpenTaiko's `NotesManager.GetNoteX/GetNoteY` plus the eight `#DIRECTION`
/// transforms used by `CStage演奏ドラム画面`.  Keeping this calculation in the
/// renderer makes the Rust scene consume the parser's BM/HB musical clock and
/// the note-local scroll metadata instead of silently falling back to normal
/// time-based movement. The returned point is the top-left of the note cell,
/// matching OpenTaiko's `DrawNoteTexture(..., center=false)` path.
pub fn note_position(
    layout: &GameplayLayout,
    course: &TjaCourse,
    note: &TjaNote,
    now_ms: f64,
    branch: i32,
) -> (f32, f32) {
    let scroll = note.scroll as f64;
    let time_delta = note.time_ms - now_ms;
    let mut horizontal_n4 = match note.scroll_mode {
        ScrollMode::Bm | ScrollMode::Hb => {
            (note.scroll_position - course.musical_position_at(now_ms, branch)) / 16.0
        }
        ScrollMode::Normal => time_delta * note.bpm / 240_000.0,
    };
    if matches!(note.scroll_mode, ScrollMode::Bm) {
        horizontal_n4 *= 1.0;
    } else {
        horizontal_n4 *= scroll;
    }

    // OpenTaiko/TJAP3's #SUDDEN keeps a hittable chip at its move offset until
    // it is allowed to travel. This is only the horizontal component; vertical
    // movement continues from the real note time.
    if note.sudden && note.sudden_move_ms.is_finite() && now_ms < note.time_ms - note.sudden_move_ms
    {
        let move_ms = note.sudden_move_ms.max(0.0);
        horizontal_n4 = move_ms * note.bpm / 240_000.0
            * if matches!(note.scroll_mode, ScrollMode::Bm) {
                1.0
            } else {
                scroll
            };
    }

    let vertical_n4 = if matches!(note.scroll_mode, ScrollMode::Bm) {
        0.0
    } else {
        // OpenTaiko CTja passes SCROLL_Y as the independent GetNoteY speed;
        // the horizontal SCROLL multiplier is not applied to the Y axis.
        time_delta * note.bpm / 240_000.0 * note.scroll_y as f64
    };
    // OpenTaiko's `Game_Notes_Interval` is expressed per 16th-note unit
    // (`getN4Beats`), while the Rust layout stores the quarter-note distance.
    // Convert both axes to the same quarter-note pixel distance.
    let mut dx = (horizontal_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    let mut dy = (vertical_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    match note.scroll_direction {
        1 => (dx, dy) = (0.0, -dx),
        2 => (dx, dy) = (0.0, dx),
        3 => (dx, dy) = (dx, -dx),
        4 => (dx, dy) = (dx, dx),
        5 => (dx, dy) = (-dx, 0.0),
        6 => (dx, dy) = (-dx, -dx),
        7 => (dx, dy) = (-dx, dx),
        _ => {}
    }
    // CTja.UpdateScrolledChipPosition casts each chip's relative pixel
    // distance to int before adding the skin's integer scroll-field origin.
    (layout.judge_x + dx.trunc(), layout.note_y + dy.trunc())
}

/// OpenTaiko's chip displacement over one second, including SCROLL_Y and
/// DIRECTION. Roll culling uses the head BPM for the shared music-clock delta
/// and the head/tail chip's own scroll state, matching HideObscuringRoll.
pub fn note_motion_per_second(
    layout: &GameplayLayout,
    bpm: f64,
    reference_bpm: f64,
    scroll: f32,
    scroll_y: f32,
    mode: ScrollMode,
    direction: i32,
) -> (f32, f32) {
    let horizontal_scale = if mode == ScrollMode::Bm {
        1.0
    } else {
        scroll as f64
    };
    let musical_delta = -4.0 * reference_bpm / 60.0;
    let horizontal_n4 = match mode {
        ScrollMode::Normal => -1000.0 * bpm / 240_000.0 * horizontal_scale,
        ScrollMode::Bm | ScrollMode::Hb => musical_delta * horizontal_scale / 16.0,
    };
    let vertical_n4 = match mode {
        ScrollMode::Bm => 0.0,
        ScrollMode::Normal => -1000.0 * bpm / 240_000.0 * scroll_y as f64,
        ScrollMode::Hb => musical_delta * scroll_y as f64 / 16.0,
    };
    let mut dx = (horizontal_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    let mut dy = (vertical_n4 * 4.0 * layout.px_per_beat as f64) as f32;
    match direction {
        1 => (dx, dy) = (0.0, -dx),
        2 => (dx, dy) = (0.0, dx),
        3 => (dx, dy) = (dx, -dx),
        4 => (dx, dy) = (dx, dx),
        5 => (dx, dy) = (-dx, 0.0),
        6 => (dx, dy) = (-dx, -dx),
        7 => (dx, dy) = (-dx, dx),
        _ => {}
    }
    (dx.trunc(), dy.trunc())
}

/// OpenTaiko CStage演奏ドラム画面.HideObscuringRoll. Judging rolls and
/// fully visible rolls are kept; an off-tip roll crossing the judge point is
/// hidden only when its current translation cannot move the body away.
#[allow(clippy::too_many_arguments)]
pub fn show_roll_body(
    head: (f32, f32),
    tail: (f32, f32),
    head_motion: (f32, f32),
    tail_motion: (f32, f32),
    now_ms: f64,
    start_ms: f64,
    end_ms: f64,
    resolution: (f32, f32),
    note_size: (f32, f32),
    judge_origin: (f32, f32),
) -> bool {
    if (start_ms..=end_ms).contains(&now_ms) {
        return true;
    }
    let (min_x, max_x) = (head.0.min(tail.0), head.0.max(tail.0));
    let (min_y, max_y) = (head.1.min(tail.1), head.1.max(tail.1));
    if !(min_x < resolution.0
        && max_x > -note_size.0
        && min_y < resolution.1
        && max_y > -note_size.1)
    {
        return true;
    }
    let in_screen = |point: (f32, f32)| {
        point.0 > -note_size.0
            && point.0 < resolution.0
            && point.1 > -note_size.1
            && point.1 < resolution.1
    };
    if in_screen(head) && in_screen(tail) {
        return true;
    }
    let (dx, dy) = (tail.0 - head.0, tail.1 - head.1);
    let length = dx.hypot(dy);
    if length <= f32::EPSILON {
        return false;
    }
    let unit = (dx / length, dy / length);
    let from_head = (judge_origin.0 - head.0, judge_origin.1 - head.1);
    let projection = from_head.0 * unit.0 + from_head.1 * unit.1;
    let position = projection.clamp(0.0, length) / length;
    let movement = (
        head_motion.0 + (tail_motion.0 - head_motion.0) * position,
        head_motion.1 + (tail_motion.1 - head_motion.1) * position,
    );
    let normal = (dy / length, -dx / length);
    let movement_away = if position > 0.0 && position < 1.0 {
        (movement.0 * normal.0 + movement.1 * normal.1).abs()
    } else {
        movement.0.hypot(movement.1)
    };
    movement_away >= (note_size.0.max(note_size.1) + 1.0) / 2.0
}
