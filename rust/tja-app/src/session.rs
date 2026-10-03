//! Gameplay session: engine + mixer + audio clock + slice renderer, bound
//! together behind a small state machine the platform shell drives.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tja_audio::{AudioClock, DecodedAudio, Mixer};
use tja_core::model::UnsupportedTjaCommand;
use tja_core::{
    ChartFingerprint, GameEngine, GameSettings, Judge, JudgeEvent, NoteState, Replay, ReplayEvent,
};
use tja_input::{AudioTimeline, InputEvent, InputKind, Timestamp};

use tja_render::{
    bar_x, draw_gameplay, note_position, FlyingNoteDraw, Frame, GameplayLayout, HitEffectDraw,
    SceneState,
};

const FLYING_NOTE_DURATION_MS: f64 = 560.0;
const HIT_EFFECT_DURATION_MS: f64 = 408.0;
const ANDROID_AUDIO_BLOCK_SAMPLES: usize = 256 * 2;
pub const NOTE_SPRITE_STRIDE: usize = tja_skin::GameplaySpriteDraw::FLOAT_COUNT;
const GPU_NOTE_VELOCITY_WINDOW_MS: f64 = 16.0;
const BAR_INDEX_GUARD_PX: f64 = 4.0;
const MAX_BAR_RANGE_GROUPS: usize = 128;

#[derive(Clone, Copy)]
struct IndexedBar {
    coordinate: f64,
    index: usize,
}

#[derive(Clone, Copy)]
struct BarVisibilityInterval {
    lower: f64,
    upper: f64,
    index: usize,
}

#[derive(Default)]
struct BarIntervalIndex {
    intervals: Vec<BarVisibilityInterval>,
    max_end_tree: Vec<f64>,
    leaf_count: usize,
}

impl BarIntervalIndex {
    fn new(mut intervals: Vec<BarVisibilityInterval>) -> BarIntervalIndex {
        intervals.retain(|interval| {
            !interval.lower.is_nan() && !interval.upper.is_nan() && interval.lower <= interval.upper
        });
        intervals.sort_by(|a, b| a.lower.total_cmp(&b.lower));
        if intervals.is_empty() {
            return BarIntervalIndex::default();
        }

        let leaf_count = intervals.len().next_power_of_two();
        let mut max_end_tree = vec![f64::NEG_INFINITY; leaf_count * 2];
        for (index, interval) in intervals.iter().enumerate() {
            max_end_tree[leaf_count + index] = interval.upper;
        }
        for node in (1..leaf_count).rev() {
            max_end_tree[node] = max_end_tree[node * 2].max(max_end_tree[node * 2 + 1]);
        }
        BarIntervalIndex {
            intervals,
            max_end_tree,
            leaf_count,
        }
    }

    fn append_at(&self, point: f64, out: &mut Vec<usize>) {
        if self.leaf_count == 0 || !point.is_finite() {
            return;
        }
        let prefix = self
            .intervals
            .partition_point(|interval| interval.lower <= point);
        self.append_node(1, 0, self.leaf_count, prefix, point, out);
    }

    fn append_node(
        &self,
        node: usize,
        start: usize,
        end: usize,
        prefix: usize,
        point: f64,
        out: &mut Vec<usize>,
    ) {
        if start >= prefix || self.max_end_tree[node] < point {
            return;
        }
        if end - start == 1 {
            if let Some(interval) = self.intervals.get(start) {
                if interval.upper >= point {
                    out.push(interval.index);
                }
            }
            return;
        }
        let middle = start + (end - start) / 2;
        self.append_node(node * 2, start, middle, prefix, point, out);
        self.append_node(node * 2 + 1, middle, end, prefix, point, out);
    }
}

#[derive(Hash, PartialEq, Eq)]
enum BarGroupKey {
    Normal(u64),
    Scrolling { branch: i32, slope_bits: u64 },
}

struct NormalBarGroup {
    slope: f64,
    bars: Vec<IndexedBar>,
}

struct ScrollingBarGroup {
    slope: f64,
    branch: i32,
    bars: Vec<IndexedBar>,
}

/// Coarse, immutable spatial indexes keep ordinary gameplay snapshots from
/// walking every measure bar. The final `bar_x` check remains authoritative.
struct VisibleBarIndex {
    normal: Vec<IndexedBar>,
    scrolling: Vec<IndexedBar>,
    normal_groups: Vec<NormalBarGroup>,
    scrolling_groups: Vec<ScrollingBarGroup>,
    interval_normal: BarIntervalIndex,
    interval_scrolling_current: BarIntervalIndex,
    interval_scrolling_fixed: [BarIntervalIndex; 3],
    zero_normal: Vec<usize>,
    zero_scrolling: Vec<usize>,
    wide_normal: Vec<usize>,
    wide_scrolling: Vec<usize>,
    normal_delta_range: Option<(f64, f64)>,
    scroll_offset_range: Option<(f64, f64)>,
    left_bound_from_judge: f64,
    right_bound_from_judge: f64,
    uses_current_branch_scroll: bool,
    fixed_branch_scroll: [bool; 3],
    use_speed_groups: bool,
    use_interval_fallback: bool,
    indexed: bool,
}

impl VisibleBarIndex {
    fn new(bars: &[tja_core::model::TjaBar], layout: &GameplayLayout) -> Self {
        let layout_is_finite = layout.resolution_x.is_finite()
            && layout.judge_x.is_finite()
            && layout.px_per_beat.is_finite()
            && layout.px_per_beat > 0.0;
        let mut index = Self {
            normal: Vec::new(),
            scrolling: Vec::new(),
            normal_groups: Vec::new(),
            scrolling_groups: Vec::new(),
            interval_normal: BarIntervalIndex::default(),
            interval_scrolling_current: BarIntervalIndex::default(),
            interval_scrolling_fixed: std::array::from_fn(|_| BarIntervalIndex::default()),
            zero_normal: Vec::new(),
            zero_scrolling: Vec::new(),
            wide_normal: Vec::new(),
            wide_scrolling: Vec::new(),
            normal_delta_range: None,
            scroll_offset_range: None,
            left_bound_from_judge: 0.0,
            right_bound_from_judge: 0.0,
            uses_current_branch_scroll: false,
            fixed_branch_scroll: [false; 3],
            use_speed_groups: false,
            use_interval_fallback: false,
            // A small-chart scan avoids index setup. Above 128 distinct
            // speed/branch pairs, the conservative merged range is a simpler
            // bounded fallback; profile pathological charts before refining it.
            indexed: bars.len() >= 64 && layout_is_finite,
        };
        if !index.indexed {
            return index;
        }

        let left = -200.0 - BAR_INDEX_GUARD_PX - layout.judge_x as f64;
        let right = layout.resolution_x as f64 + 200.0 + BAR_INDEX_GUARD_PX - layout.judge_x as f64;
        index.left_bound_from_judge = left;
        index.right_bound_from_judge = right;
        let pixels_per_beat = layout.px_per_beat as f64;
        let mut groups: HashMap<BarGroupKey, (f64, i32, Vec<IndexedBar>)> = HashMap::new();
        for (bar_index, bar) in bars.iter().enumerate() {
            if !bar.visible {
                continue;
            }
            match bar.scroll_mode {
                tja_core::ScrollMode::Normal => {
                    if !bar.time_ms.is_finite() {
                        continue;
                    }
                    let slope = bar.bpm / 240_000.0 * bar.scroll as f64 * 4.0 * pixels_per_beat;
                    if slope == 0.0 {
                        index.zero_normal.push(bar_index);
                    } else if let Some(bounds) = offsets_for_slope(slope, left, right) {
                        merge_bounds(&mut index.normal_delta_range, bounds);
                        let indexed_bar = IndexedBar {
                            coordinate: bar.time_ms,
                            index: bar_index,
                        };
                        index.normal.push(indexed_bar);
                        groups
                            .entry(BarGroupKey::Normal(slope.to_bits()))
                            .or_insert_with(|| (slope, -1, Vec::new()))
                            .2
                            .push(indexed_bar);
                    } else {
                        index.wide_normal.push(bar_index);
                    }
                }
                tja_core::ScrollMode::Bm | tja_core::ScrollMode::Hb => {
                    if !bar.scroll_position.is_finite() {
                        continue;
                    }
                    match bar.branch {
                        0..=2 => index.fixed_branch_scroll[bar.branch as usize] = true,
                        _ => index.uses_current_branch_scroll = true,
                    }
                    let multiplier = if bar.scroll_mode == tja_core::ScrollMode::Bm {
                        1.0
                    } else {
                        bar.scroll as f64
                    };
                    let slope = multiplier * pixels_per_beat / 4.0;
                    if slope == 0.0 {
                        index.zero_scrolling.push(bar_index);
                    } else if let Some(bounds) = offsets_for_slope(slope, left, right) {
                        merge_bounds(&mut index.scroll_offset_range, bounds);
                        let indexed_bar = IndexedBar {
                            coordinate: bar.scroll_position,
                            index: bar_index,
                        };
                        index.scrolling.push(indexed_bar);
                        let group_branch = if (0..=2).contains(&bar.branch) {
                            bar.branch
                        } else {
                            -1
                        };
                        groups
                            .entry(BarGroupKey::Scrolling {
                                branch: group_branch,
                                slope_bits: slope.to_bits(),
                            })
                            .or_insert_with(|| (slope, group_branch, Vec::new()))
                            .2
                            .push(indexed_bar);
                    } else {
                        index.wide_scrolling.push(bar_index);
                    }
                }
            }
        }
        index
            .normal
            .sort_by(|a, b| a.coordinate.total_cmp(&b.coordinate));
        index
            .scrolling
            .sort_by(|a, b| a.coordinate.total_cmp(&b.coordinate));
        if groups.len() <= MAX_BAR_RANGE_GROUPS {
            index.use_speed_groups = true;
            for (key, (slope, branch, mut group_bars)) in groups {
                group_bars.sort_by(|a, b| a.coordinate.total_cmp(&b.coordinate));
                match key {
                    BarGroupKey::Normal(_) => index.normal_groups.push(NormalBarGroup {
                        slope,
                        bars: group_bars,
                    }),
                    BarGroupKey::Scrolling { .. } => {
                        index.scrolling_groups.push(ScrollingBarGroup {
                            slope,
                            branch,
                            bars: group_bars,
                        })
                    }
                }
            }
            index.normal.clear();
            index.scrolling.clear();
            index.normal_delta_range = None;
            index.scroll_offset_range = None;
        } else {
            let mut normal_intervals = Vec::new();
            let mut scrolling_current = Vec::new();
            let mut scrolling_fixed: [Vec<BarVisibilityInterval>; 3] =
                std::array::from_fn(|_| Vec::new());
            for (bar_index, bar) in bars.iter().enumerate() {
                if !bar.visible {
                    continue;
                }
                let (slope, coordinate) = match bar.scroll_mode {
                    tja_core::ScrollMode::Normal => (
                        bar.bpm / 240_000.0 * bar.scroll as f64 * 4.0 * pixels_per_beat,
                        bar.time_ms,
                    ),
                    tja_core::ScrollMode::Bm | tja_core::ScrollMode::Hb => {
                        let multiplier = if bar.scroll_mode == tja_core::ScrollMode::Bm {
                            1.0
                        } else {
                            bar.scroll as f64
                        };
                        (multiplier * pixels_per_beat / 4.0, bar.scroll_position)
                    }
                };
                let Some(interval) =
                    bar_visibility_interval(coordinate, slope, left, right, bar_index)
                else {
                    continue;
                };
                match bar.scroll_mode {
                    tja_core::ScrollMode::Normal => normal_intervals.push(interval),
                    tja_core::ScrollMode::Bm | tja_core::ScrollMode::Hb => {
                        let branch = if (0..=2).contains(&bar.branch) {
                            bar.branch as usize
                        } else {
                            usize::MAX
                        };
                        if branch == usize::MAX {
                            scrolling_current.push(interval);
                        } else {
                            scrolling_fixed[branch].push(interval);
                        }
                    }
                }
            }
            index.interval_normal = BarIntervalIndex::new(normal_intervals);
            index.interval_scrolling_current = BarIntervalIndex::new(scrolling_current);
            index.interval_scrolling_fixed = scrolling_fixed.map(BarIntervalIndex::new);
            index.use_interval_fallback = true;
            index.normal = Vec::new();
            index.scrolling = Vec::new();
            index.normal_groups = Vec::new();
            index.scrolling_groups = Vec::new();
            index.zero_normal = Vec::new();
            index.zero_scrolling = Vec::new();
            index.wide_normal = Vec::new();
            index.wide_scrolling = Vec::new();
            index.normal_delta_range = None;
            index.scroll_offset_range = None;
        }
        index
    }

    fn collect_candidates(
        &self,
        bars: &[tja_core::model::TjaBar],
        course: &tja_core::model::TjaCourse,
        now_ms: f64,
        current_branch: i32,
        origin_shift_x: f64,
        out: &mut Vec<usize>,
    ) {
        out.clear();
        if !self.indexed
            || origin_shift_x != 0.0 && (!self.use_speed_groups || self.use_interval_fallback)
        {
            // the rare merged/interval fallback was built for a
            // fixed origin; scan its preallocated candidates while JPOS moves.
            // Regular speed groups below use translated bounds with no scan.
            out.extend(0..bars.len());
            return;
        }

        if self.use_interval_fallback {
            self.interval_normal.append_at(now_ms, out);
            self.interval_scrolling_current
                .append_at(course.musical_position_at(now_ms, current_branch), out);
            for (branch, index) in self.interval_scrolling_fixed.iter().enumerate() {
                index.append_at(course.musical_position_at(now_ms, branch as i32), out);
            }
            out.sort_unstable();
            return;
        }

        if self.use_speed_groups {
            for group in &self.normal_groups {
                if let Some((min_delta, max_delta)) = offsets_for_slope(
                    group.slope,
                    self.left_bound_from_judge - origin_shift_x,
                    self.right_bound_from_judge - origin_shift_x,
                ) {
                    append_indexed_range(&group.bars, now_ms + min_delta, now_ms + max_delta, out);
                }
            }
        } else if let Some((min_delta, max_delta)) = self.normal_delta_range {
            append_indexed_range(&self.normal, now_ms + min_delta, now_ms + max_delta, out);
        }
        out.extend_from_slice(&self.zero_normal);
        out.extend_from_slice(&self.wide_normal);

        if self.use_speed_groups {
            for group in &self.scrolling_groups {
                let branch = if group.branch < 0 {
                    current_branch
                } else {
                    group.branch
                };
                let musical_position = course.musical_position_at(now_ms, branch);
                if !musical_position.is_finite() {
                    continue;
                }
                if let Some((min_offset, max_offset)) = offsets_for_slope(
                    group.slope,
                    self.left_bound_from_judge - origin_shift_x,
                    self.right_bound_from_judge - origin_shift_x,
                ) {
                    append_indexed_range(
                        &group.bars,
                        musical_position + min_offset,
                        musical_position + max_offset,
                        out,
                    );
                }
            }
        } else if let Some((min_offset, max_offset)) = self.scroll_offset_range {
            let mut min_musical_position = f64::INFINITY;
            let mut max_musical_position = f64::NEG_INFINITY;
            if self.uses_current_branch_scroll {
                merge_position(
                    course.musical_position_at(now_ms, current_branch),
                    &mut min_musical_position,
                    &mut max_musical_position,
                );
            }
            for (branch, used) in self.fixed_branch_scroll.iter().enumerate() {
                if *used {
                    merge_position(
                        course.musical_position_at(now_ms, branch as i32),
                        &mut min_musical_position,
                        &mut max_musical_position,
                    );
                }
            }
            if min_musical_position.is_finite() && max_musical_position.is_finite() {
                append_indexed_range(
                    &self.scrolling,
                    min_musical_position + min_offset,
                    max_musical_position + max_offset,
                    out,
                );
            }
        }
        out.extend_from_slice(&self.zero_scrolling);
        out.extend_from_slice(&self.wide_scrolling);
        out.sort_unstable();
    }
}

fn offsets_for_slope(slope: f64, left: f64, right: f64) -> Option<(f64, f64)> {
    if !slope.is_finite() || slope == 0.0 {
        return None;
    }
    let a = left / slope;
    let b = right / slope;
    (!a.is_nan() && !b.is_nan()).then(|| (a.min(b), a.max(b)))
}

fn bar_visibility_interval(
    coordinate: f64,
    slope: f64,
    left: f64,
    right: f64,
    index: usize,
) -> Option<BarVisibilityInterval> {
    if !coordinate.is_finite() || !slope.is_finite() {
        return None;
    }
    let (lower, upper) = if slope == 0.0 {
        (f64::NEG_INFINITY, f64::INFINITY)
    } else {
        let (min_offset, max_offset) = offsets_for_slope(slope, left, right)?;
        (coordinate - max_offset, coordinate - min_offset)
    };
    (!lower.is_nan() && !upper.is_nan()).then_some(BarVisibilityInterval {
        lower,
        upper,
        index,
    })
}

fn merge_bounds(target: &mut Option<(f64, f64)>, bounds: (f64, f64)) {
    *target = Some(match *target {
        Some((min, max)) => (min.min(bounds.0), max.max(bounds.1)),
        None => bounds,
    });
}

fn merge_position(position: f64, min: &mut f64, max: &mut f64) {
    if position.is_finite() {
        *min = min.min(position);
        *max = max.max(position);
    }
}

fn append_indexed_range(bars: &[IndexedBar], lower: f64, upper: f64, out: &mut Vec<usize>) {
    let lower = if lower.is_nan() {
        f64::NEG_INFINITY
    } else {
        lower
    };
    let upper = if upper.is_nan() { f64::INFINITY } else { upper };
    if lower > upper {
        return;
    }
    let start = bars.partition_point(|bar| bar.coordinate < lower);
    let end = bars.partition_point(|bar| bar.coordinate <= upper);
    out.extend(bars[start..end].iter().map(|bar| bar.index));
}

#[derive(Clone, Copy)]
struct FlyingHit {
    time_ms: f64,
    column: usize,
}

pub struct Session {
    engine: GameEngine,
    layout: GameplayLayout,
    visible_bar_index: VisibleBarIndex,
    visible_bar_candidates: Vec<usize>,
    mixer: Mixer,
    clock: AudioClock,
    // Hit sounds are immutable and shared by active voices. Keeping the
    // decoded buffers behind Arc avoids cloning their PCM on every touch.
    se_don: Option<Arc<DecodedAudio>>,
    se_kat: Option<Arc<DecodedAudio>>,
    /// OpenTaiko skin sprites; circles are used when absent.
    skin: Option<tja_skin::GameSkin>,
    /// Result screen skin, loaded alongside the game skin.
    result_skin: Option<tja_skin::ResultSkin>,
    ending_skin: Option<tja_skin::ending::EndingSkin>,
    ending_duration_ms: f64,
    ending_sounds: [Option<Arc<DecodedAudio>>; 4],
    /// Load failure reason, surfaced through JNI diagnostics.
    skin_error: Option<String>,
    /// OpenTaiko-known chart effects that this runtime still cannot reproduce.
    unsupported_commands: Vec<UnsupportedTjaCommand>,
    frame_counter: u32,
    last_hit_frame: u32,
    /// Judge popup currently animating (row, start render frame).
    judge_anim: Option<(usize, f64)>,
    /// Song-clock time at which the current GOGO lane reveal began.
    gogo_start_ms: Option<f64>,
    /// Audio time at which the result screen first became available.
    result_start_ms: Option<f64>,
    result_wall_start: Option<Instant>,
    /// Set once the chart end check inside update() flips the engine.
    end_seen: bool,
    /// Audio frame through which deterministic chart state has been advanced.
    /// Judgement must not depend on how often a render surface requests a
    /// snapshot.
    last_advanced_frame: u64,
    chart_fingerprint: ChartFingerprint,
    replay_recording: Option<Replay>,
    replay_playback: Option<(Replay, usize)>,
    input_timeline: Option<AudioTimeline>,
    song_title: String,
    song_genre: String,
    auto_play: bool,
    selected_course_index: i32,
    displayed_score: u64,
    score_add_value: u64,
    score_add_start_ms: f64,
    combo_for_animation: u32,
    combo_milestone_start_ms: Option<f64>,
    last_hit_ms: f64,
    last_hit_don: bool,
    judge_events: Vec<JudgeEvent>,
    flying_hits: Vec<FlyingHit>,
    se_triggers: u64,
    /// Reused PCM conversion buffer. The audio pump must not allocate once
    /// steady-state playback has begun.
    mix_scratch: Vec<f32>,
    snapshot_cache: Option<(u64, RenderSnapshot)>,
    snapshot_dirty: bool,
    /// `CActFIFOStart` curtain assets for the FadeIn over the first gameplay
    /// frames; None when the skin has no 4_SongLoading curtain.
    fifo_start: Option<tja_skin::song_loading::FifoStart>,
    fifo_start_epoch: Option<Instant>,
}

/// Owned, immutable input to the display layers. Building this once per audio
/// clock quantum keeps the background, lane and full-frame fallbacks on the
/// same chart time even when their Android surfaces present at different rates.
#[derive(Clone)]
pub struct RenderSnapshot {
    pub t: f64,
    pub layout: GameplayLayout,
    pub scale: f32,
    pub gogo_elapsed_ms: f64,
    pub scene: Arc<SceneState>,
    pub skin_notes: Arc<Vec<SkinNote>>,
    pub judge_anim: Option<(usize, f32)>,
    pub judge_origin_velocity: (f32, f32),
    pub end_seen: bool,
    pub result_elapsed_ms: f64,
    pub ending_elapsed_ms: Option<f64>,
    pub result: tja_core::PlayResultTja,
    pub title: Arc<String>,
    pub genre: Arc<String>,
    pub course_index: i32,
    pub course_level: i32,
    pub bpm: f32,
    pub note_animation_phase: i64,
    pub combo_milestone_elapsed_ms: Option<f64>,
    pub auto_play: bool,
    /// `CActFIFOStart` FadeIn counter, frozen per snapshot so the CPU pixels
    /// and the hardware sprite commands draw identical curtain geometry.
    pub fifo_counter_ms: f64,
}

#[derive(Clone, Copy)]
pub struct SkinNote {
    kind: tja_core::NoteType,
    x: f32,
    y: f32,
    fixed_senote: Option<i32>,
    roll_tail: Option<(f32, f32)>,
    roll_body_visible: bool,
    start_ms: f64,
    end_ms: f64,
    velocity: (f32, f32),
}

fn write_judge_bar_sprites(
    skin: &tja_skin::GameSkin,
    snapshot: &RenderSnapshot,
    out: &mut [f32],
    count: &mut usize,
) -> Option<()> {
    let judge = skin.judge_frame_sprite(
        snapshot.layout.judge_x,
        snapshot.layout.note_y,
        snapshot.scale,
        snapshot.t as f32,
        snapshot.judge_origin_velocity,
    )?;
    if !write_note_sprite_command(out, count, judge) {
        return None;
    }
    if snapshot.scene.bars.len() != snapshot.scene.bar_velocities.len() {
        return None;
    }
    for (x, velocity) in snapshot
        .scene
        .bars
        .iter()
        .zip(&snapshot.scene.bar_velocities)
    {
        let command = skin.bar_sprite_command(
            *x,
            snapshot.layout.note_y,
            snapshot.scale,
            snapshot.t as f32,
            (*velocity, snapshot.judge_origin_velocity.1),
        )?;
        if !write_note_sprite_command(out, count, command) {
            return None;
        }
    }
    Some(())
}

fn write_note_sprite_command(
    out: &mut [f32],
    count: &mut usize,
    command: tja_skin::GameplaySpriteDraw,
) -> bool {
    let start = *count * NOTE_SPRITE_STRIDE;
    if start + NOTE_SPRITE_STRIDE > out.len() {
        return false;
    }
    let (source_x, source_y, source_width, source_height) = command.source;
    let (x, y, width, height) = command.destination;
    let texture_slot = command
        .dynamic_texture_index
        .map(|index| tja_skin::GameplaySpriteTexture::LuaBackground as u16 + index)
        .unwrap_or(command.texture as u8 as u16);
    let values = [
        texture_slot as f32,
        x,
        y,
        source_x as f32,
        source_y as f32,
        source_width as f32,
        source_height as f32,
        width,
        height,
        command.opacity,
        command.tint as i32 as f32,
        command.anchor_time_ms,
        command.velocity.0,
        command.velocity.1,
        command.rotation_degrees,
        if command.dynamic_texture_index.is_some() {
            command.blend_mode as u8 as f32
        } else {
            command.flip_x as u8 as f32
        },
    ];
    out[start..start + NOTE_SPRITE_STRIDE].copy_from_slice(&values);
    *count += 1;
    true
}

fn skin_note_intersects_view(
    note: &SkinNote,
    layout: &GameplayLayout,
    skin: Option<&tja_skin::GameSkin>,
    scale: f32,
) -> bool {
    let radius = if note.kind.big() {
        layout.big_note_radius
    } else {
        layout.note_radius
    };
    let cell = skin
        .map(|skin| {
            (
                skin.notes_cell_w as f32 * scale,
                skin.notes_cell_h as f32 * scale,
            )
        })
        .unwrap_or((radius * 2.0, radius * 2.0));
    let (sprite_width, sprite_height) = match (note.kind, skin) {
        (tja_core::NoteType::Mine, Some(skin)) => skin
            .mine
            .as_ref()
            .map(|texture| (texture.width as f32 * scale, texture.height as f32 * scale))
            .unwrap_or(cell),
        (tja_core::NoteType::Balloon | tja_core::NoteType::Kusudama, _) => (cell.0 * 2.0, cell.1),
        _ => cell,
    };

    let has_stretched_roll = note.roll_body_visible
        && note.kind.is_roll()
        && !matches!(
            note.kind,
            tja_core::NoteType::Balloon | tja_core::NoteType::Kusudama
        );
    let (mut left, mut top, mut right, mut bottom) = if has_stretched_roll {
        if let Some((tail_x, tail_y)) = note.roll_tail {
            (
                note.x.min(tail_x),
                note.y.min(tail_y),
                note.x.max(tail_x) + cell.0,
                note.y.max(tail_y) + cell.1,
            )
        } else {
            (
                note.x,
                note.y,
                note.x + sprite_width,
                note.y + sprite_height,
            )
        }
    } else {
        (
            note.x,
            note.y,
            note.x + sprite_width,
            note.y + sprite_height,
        )
    };

    if let Some(skin) =
        skin.filter(|skin| skin.senotes.is_some() || skin.senotes_extension.is_some())
    {
        let senote_x = note.x + skin.senote_offset.0 * scale;
        let senote_y = note.y + skin.senote_offset.1 * scale;
        let senote_width = skin.senote_cell.0 as f32 * scale;
        let senote_height = skin.senote_cell.1 as f32 * scale;
        left = left.min(senote_x);
        top = top.min(senote_y);
        right = right.max(senote_x + senote_width);
        bottom = bottom.max(senote_y + senote_height);
    }

    right >= 0.0 && bottom >= 0.0 && left <= layout.resolution_x && top <= layout.resolution_y
}

#[derive(Debug)]
pub struct CreateError(pub String);

impl Session {
    fn layout_at(&self, time_ms: f64, scale: f32) -> GameplayLayout {
        let offset = self.engine.judge_scroll_offset_at(time_ms);
        // GetJPOSCROLLX/Y convert the original 1280x720 units to skin pixels
        // with integer truncation before the final raster-density transform.
        let dx = (offset.0 * self.layout.resolution_x as f64 / 1280.0).trunc() as f32 * scale;
        let dy = (offset.1 * self.layout.resolution_y as f64 / 720.0).trunc() as f32 * scale;
        let mut layout = self.layout.scaled(scale);
        layout.judge_x += dx;
        layout.note_y += dy;
        layout.judge_frame_x += dx;
        layout.judge_frame_y += dy;
        layout
    }
    pub fn new(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
    ) -> Result<Session, CreateError> {
        Session::new_with_skin(
            chart_text, layout_ini, bgm, se_don, se_kat, lead_in_ms, None, false,
        )
    }

    /// Same as [`Session::new`] with an optional OpenTaiko skin directory.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
    ) -> Result<Session, CreateError> {
        Session::new_with_skin_course(
            chart_text, layout_ini, bgm, se_don, se_kat, lead_in_ms, skin_dir, auto_play, None,
        )
    }

    /// Same as [`Session::new_with_skin`] with an explicit 0..6 course index.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin_course(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
        course_index: Option<i32>,
    ) -> Result<Session, CreateError> {
        let song = tja_core::parse_with(chart_text, tja_core::ParseOptions::new("session.tja"))
            .map_err(|e| CreateError(format!("chart: {e}")))?;
        let unsupported_commands = song.unsupported_commands.clone();
        let chart_fingerprint = ChartFingerprint::from_chart_bytes(chart_text.as_bytes());
        let selected_position = course_index
            .and_then(|wanted| {
                song.courses
                    .iter()
                    .position(|course| course.course.index == wanted)
            })
            .or_else(|| song.courses.len().checked_sub(1))
            .ok_or_else(|| CreateError("no course".into()))?;
        let course = song
            .courses
            .get(selected_position)
            .cloned()
            .ok_or_else(|| CreateError("no course".into()))?;
        let selected_course_index = course.course.index;
        let song_title = song.title.clone();
        let song_genre = song.genre.clone().unwrap_or_default();
        let sample_rate = bgm.as_ref().map(|b| b.sample_rate).unwrap_or(48000);
        let bgm = bgm.unwrap_or(DecodedAudio {
            samples: Vec::new(),
            channels: 2,
            sample_rate,
        });
        let layout = GameplayLayout::from_ini(layout_ini);
        let mut engine = GameEngine::new(
            course,
            GameSettings {
                auto_play,
                judge_big_notes: layout.judge_big_notes,
                big_note_wait_ms: Some(layout.big_note_wait_ms),
                ..GameSettings::default()
            },
        );
        engine.start();

        let mut clock = AudioClock::new(sample_rate);
        clock.reset(-lead_in_ms / 1000.0);
        let visible_bar_index = VisibleBarIndex::new(&engine.course().bars, &layout);
        let visible_bar_candidates = Vec::with_capacity(engine.course().bars.len());

        let mut skin_error: Option<String> = None;
        let skin = skin_dir.and_then(|dir| match tja_skin::GameSkin::load(dir) {
            Ok(s) => Some(s),
            Err(e) => {
                skin_error = Some(e);
                None
            }
        });
        let result_skin = skin_dir.and_then(|dir| match tja_skin::ResultSkin::load(dir) {
            Ok(s) => Some(s),
            Err(e) => {
                if skin_error.is_none() {
                    skin_error = Some(e);
                }
                None
            }
        });

        Ok(Session {
            engine,
            layout,
            visible_bar_index,
            visible_bar_candidates,
            mixer: Mixer::new(bgm, 1.0),
            clock,
            se_don: se_don.map(Arc::new),
            se_kat: se_kat.map(Arc::new),
            skin,
            result_skin,
            ending_skin: skin_dir
                .filter(|dir| tja_skin::ending::EndingSkin::available(dir))
                .map(tja_skin::ending::EndingSkin::new),
            ending_duration_ms: if skin_dir.is_some_and(tja_skin::ending::EndingSkin::available) {
                tja_skin::ending::END_DURATION_MS
            } else {
                0.0
            },
            ending_sounds: std::array::from_fn(|index| {
                let name = ["Failed", "Clear", "FullCombo", "AllPerfect"][index];
                let path = skin_dir?.join("Sounds").join(format!("{name}.ogg"));
                let bytes = std::fs::read(path).ok()?;
                let audio = tja_audio::decode_audio(&bytes)
                    .ok()?
                    .resampled_to(sample_rate);
                Some(Arc::new(audio))
            }),
            skin_error,
            unsupported_commands,
            frame_counter: 0,
            last_hit_frame: u32::MAX,
            judge_anim: None,
            gogo_start_ms: None,
            result_start_ms: None,
            result_wall_start: None,
            end_seen: false,
            last_advanced_frame: u64::MAX,
            chart_fingerprint,
            replay_recording: None,
            replay_playback: None,
            input_timeline: None,
            song_title,
            song_genre,
            auto_play,
            selected_course_index,
            displayed_score: 0,
            score_add_value: 0,
            score_add_start_ms: 0.0,
            combo_for_animation: 0,
            combo_milestone_start_ms: None,
            last_hit_ms: f64::NEG_INFINITY,
            last_hit_don: true,
            judge_events: Vec::with_capacity(32),
            flying_hits: Vec::with_capacity(128),
            se_triggers: 0,
            mix_scratch: Vec::with_capacity(ANDROID_AUDIO_BLOCK_SAMPLES),
            fifo_start: skin_dir.and_then(|dir| tja_skin::song_loading::FifoStart::load(dir).ok()),
            fifo_start_epoch: None,
            snapshot_cache: None,
            snapshot_dirty: true,
        })
    }

    /// Master clock: what the listener hears right now.
    pub fn now_ms(&self) -> f64 {
        self.clock.played_time() * 1000.0
    }

    pub fn report_played(&mut self, played_frames_total: u64) {
        self.clock.note_played(played_frames_total);
        self.advance_playhead();
    }

    /// Advance chart state from the audio clock, independently of rendering.
    /// This is called from the platform playback-head callback, so 60/90/120/
    /// 144 Hz presentation cannot change judgement, branching, autoplay, or
    /// result timing.
    fn advance_playhead(&mut self) {
        let played_frame = self.clock.played_frames();
        if played_frame == self.last_advanced_frame {
            return;
        }
        self.last_advanced_frame = played_frame;
        let t = self.now_ms();
        self.apply_replay_until(t);
        self.engine.update(t);
        self.consume_judge_events();
        self.update_combo_animation(t);
        self.engine.dan_judge_tick();
        self.observe_finished(t);
        self.observe_score(t);
        if self.engine.gogo() {
            self.gogo_start_ms.get_or_insert(t);
        } else {
            self.gogo_start_ms = None;
        }
        self.snapshot_dirty = true;
    }

    fn observe_finished(&mut self, t: f64) {
        if self.engine.finished() {
            self.end_seen = true;
            if self.result_start_ms.is_none() {
                self.result_start_ms = Some(t);
                self.result_wall_start = Some(Instant::now());
                let result = self.engine.result();
                let mode = if !result.cleared {
                    0
                } else if result.all_perfect {
                    3
                } else if result.full_combo {
                    2
                } else {
                    1
                };
                if let Some(sound) = self.ending_sounds[mode].clone() {
                    self.mixer.play_se(sound, 1.0, 0);
                }
            }
        }
    }

    fn observe_score(&mut self, t: f64) {
        let current_score = self.engine.score().max(0) as u64;
        if current_score > self.displayed_score {
            self.score_add_value = current_score - self.displayed_score;
            self.score_add_start_ms = t;
            self.displayed_score = current_score;
        }
    }

    fn update_combo_animation(&mut self, t: f64) {
        let combo = self.engine.combo().max(0) as u32;
        for threshold in [50, 300] {
            if self.combo_for_animation < threshold && combo >= threshold {
                self.combo_milestone_start_ms = Some(t);
            }
        }
        self.combo_for_animation = combo;
    }

    pub fn score(&self) -> i64 {
        self.engine.score()
    }

    pub fn combo(&self) -> i64 {
        self.engine.combo()
    }

    pub fn finished(&self) -> bool {
        self.engine.finished()
    }

    pub fn end_seen(&self) -> bool {
        self.end_seen && self.ending_elapsed_ms() >= self.ending_duration_ms
    }

    pub fn ending(&self) -> bool {
        self.end_seen && !self.end_seen()
    }
    /// CStage結果: first decide skips to MountainAppearValue, next returns.
    pub fn confirm_result(&mut self) -> bool {
        if !self.end_seen() {
            return false;
        }
        let result = self.engine.result();
        let threshold =
            tja_skin::result::ResultTimeline::new(0.0, result.gauge).mountain_start_ms();
        if self.ending_elapsed_ms() - self.ending_duration_ms >= threshold {
            return true;
        }
        self.result_wall_start = Some(
            Instant::now()
                - std::time::Duration::from_secs_f64(
                    (self.ending_duration_ms + threshold) / 1000.0,
                ),
        );
        self.snapshot_dirty = true;
        if let Some(skin) = &mut self.result_skin {
            skin.skip_animation(result.gauge);
        }
        false
    }

    fn ending_elapsed_ms(&self) -> f64 {
        self.result_wall_start
            .map(|start| start.elapsed().as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }

    pub fn skin_loaded(&self) -> bool {
        self.skin.is_some()
    }

    pub fn skin_error(&self) -> Option<String> {
        self.skin_error.clone()
    }

    pub fn unsupported_commands(&self) -> &[UnsupportedTjaCommand] {
        &self.unsupported_commands
    }

    /// Final PlayResult for the result screen.
    pub fn result(&self) -> tja_core::PlayResultTja {
        self.engine.result()
    }

    pub fn chart_fingerprint(&self) -> ChartFingerprint {
        self.chart_fingerprint
    }

    pub fn start_replay_recording(&mut self) {
        self.replay_recording = Some(Replay::new(self.chart_fingerprint));
    }

    pub fn take_replay(&mut self) -> Option<Replay> {
        self.replay_recording.take()
    }

    /// Load a replay only when it was recorded against this exact chart text.
    pub fn load_replay(&mut self, replay: Replay) -> bool {
        if !replay.matches_chart(self.chart_fingerprint) {
            return false;
        }
        self.replay_playback = Some((replay, 0));
        self.snapshot_dirty = true;
        true
    }

    fn audio_frame_for_ms(&self, audio_ms: f64) -> i64 {
        if !audio_ms.is_finite() {
            return 0;
        }
        let frames = audio_ms / 1000.0 * self.clock.sample_rate() as f64;
        frames.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64
    }

    fn record_replay_event(&mut self, event: ReplayEvent) {
        if let Some(replay) = &mut self.replay_recording {
            replay.push(event);
        }
    }

    /// Player hit at the current playhead. Returns the judge for popups.
    pub fn tap(&mut self, don: bool) -> Option<Judge> {
        let audio_ms = self.now_ms();
        let kind = if don {
            InputKind::DonLeft
        } else {
            InputKind::KaLeft
        };
        let event = ReplayEvent::new(self.audio_frame_for_ms(audio_ms), kind);
        self.tap_at_ms_with_event(audio_ms, kind, Some(event))
    }

    /// Player hit at an audio-timeline timestamp rather than UI arrival time.
    pub fn tap_at_ms(&mut self, audio_ms: f64, don: bool) -> Option<Judge> {
        let kind = if don {
            InputKind::DonLeft
        } else {
            InputKind::KaLeft
        };
        self.tap_at_ms_with_event(audio_ms, kind, None)
    }

    fn tap_at_ms_with_event(
        &mut self,
        audio_ms: f64,
        kind: InputKind,
        replay_event: Option<ReplayEvent>,
    ) -> Option<Judge> {
        let (don, right_hand) = match kind {
            InputKind::DonLeft => (true, false),
            InputKind::DonRight => (true, true),
            InputKind::KaLeft => (false, false),
            InputKind::KaRight => (false, true),
            InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => {
                return None;
            }
        };
        if let Some(event) = replay_event {
            self.record_replay_event(event);
        }
        let judge = self.engine.tap_with_hand(audio_ms, don, right_hand);
        self.consume_judge_events();
        self.update_combo_animation(audio_ms);
        let now = self.now_ms();
        self.observe_finished(now);
        self.observe_score(now);
        let rolling = self.engine.active_roll(audio_ms).is_some();
        if judge.is_some() || rolling {
            self.last_hit_frame = self.frame_counter;
            self.last_hit_ms = audio_ms;
            self.last_hit_don = don;
        }
        // Mixer::bgm_frame is already the PCM write head. The next fill starts
        // after all frames currently queued to AudioTrack, so adding
        // buffered_frames here would count that queue a second time and make
        // the hit sound noticeably late. Schedule at the next unqueued frame.
        let bank = if don {
            self.se_don.clone()
        } else {
            self.se_kat.clone()
        };
        if let Some(se) = bank {
            self.mixer.play_se(se, 1.0, 0);
            self.se_triggers = self.se_triggers.saturating_add(1);
        }
        self.snapshot_dirty = true;
        judge
    }

    fn consume_judge_events(&mut self) {
        self.engine.drain_judge_events(&mut self.judge_events);
        for index in 0..self.judge_events.len() {
            let event = self.judge_events[index];
            if let Some(judge) = event.judge {
                let row = match judge {
                    Judge::Perfect => 0,
                    Judge::Good => 1,
                    Judge::Bad => 2,
                };
                self.judge_anim = Some((row, event.time_ms));
            }
            if !event.roll && !matches!(event.judge, Some(Judge::Perfect | Judge::Good)) {
                continue;
            }
            let column = tja_skin::note_column(event.kind);
            let hit = FlyingHit {
                time_ms: event.time_ms,
                column,
            };
            if self.flying_hits.len() < 128 {
                self.flying_hits.push(hit);
            } else {
                let mut oldest = 0;
                for index in 1..self.flying_hits.len() {
                    if self.flying_hits[index].time_ms < self.flying_hits[oldest].time_ms {
                        oldest = index;
                    }
                }
                self.flying_hits[oldest] = hit;
            }
            self.last_hit_frame = self.frame_counter;
            self.last_hit_ms = event.time_ms;
            self.last_hit_don = matches!(column, 1 | 3 | 6 | 11);
        }
    }

    /// Convert a timestamped drum event into the deterministic audio time
    /// used by `GameEngine`. Navigation events are intentionally ignored here.
    pub fn input_event(&mut self, event: InputEvent, timeline: AudioTimeline) -> Option<Judge> {
        if !matches!(
            event.kind,
            InputKind::DonLeft | InputKind::DonRight | InputKind::KaLeft | InputKind::KaRight
        ) {
            return None;
        }
        let frame = timeline.frame_for(event);
        let audio_ms = self.audio_ms_at_frame(frame, timeline.sample_rate());
        // Replay frames are song-relative, not AudioTrack-relative: device
        // lead-in silence can differ between the recording and playback.
        let replay_frame = self.audio_frame_for_ms(audio_ms);
        self.tap_at_ms_with_event(
            audio_ms,
            event.kind,
            Some(ReplayEvent::new(replay_frame, event.kind)),
        )
    }

    /// Anchor OS monotonic input time to the current played audio frame once,
    /// then reuse that anchor for later events from the same platform clock.
    pub fn input_event_at(&mut self, event: InputEvent) -> Option<Judge> {
        if !matches!(
            event.kind,
            InputKind::DonLeft | InputKind::DonRight | InputKind::KaLeft | InputKind::KaRight
        ) {
            return None;
        }
        let timeline = match self.input_timeline {
            Some(timeline) => timeline,
            None => {
                let timeline = AudioTimeline::new(
                    event.timestamp,
                    self.clock.played_frames() as i64,
                    self.clock.sample_rate(),
                )
                .expect("AudioClock always has a non-zero sample rate");
                self.input_timeline = Some(timeline);
                timeline
            }
        };
        self.input_event(event, timeline)
    }

    pub fn input_event_at_millis(&mut self, kind: InputKind, timestamp_ms: u64) -> Option<Judge> {
        self.input_event_at(InputEvent::new(kind, Timestamp::from_millis(timestamp_ms)))
    }

    /// Map an OS event to the exact audio frame sampled from AudioTrack near
    /// dispatch time. This avoids anchoring the first input timestamp to a
    /// playback head sampled several milliseconds later by a render/audio
    /// callback.
    pub fn input_event_at_nanos_with_audio_head(
        &mut self,
        kind: InputKind,
        event_time_nanos: u64,
        sampled_at_nanos: u64,
        played_frame: u64,
    ) -> Option<Judge> {
        let timeline = AudioTimeline::new(
            Timestamp::from_nanos(sampled_at_nanos),
            played_frame.min(i64::MAX as u64) as i64,
            self.clock.sample_rate(),
        )
        .ok()?;
        let event = InputEvent::new(kind, Timestamp::from_nanos(event_time_nanos));
        self.input_event(event, timeline)
    }

    pub fn reset_input_timeline(&mut self) {
        self.input_timeline = None;
        self.snapshot_dirty = true;
    }

    fn audio_ms_at_frame(&self, frame: i64, sample_rate: u32) -> f64 {
        let current_frame = self.clock.played_frames() as i64;
        let delta_frames = frame.saturating_sub(current_frame);
        self.now_ms() + delta_frames as f64 * 1000.0 / sample_rate as f64
    }

    fn apply_replay_until(&mut self, audio_ms: f64) {
        let Some((replay, mut next)) = self.replay_playback.take() else {
            return;
        };
        while let Some(event) = replay.events().get(next).copied() {
            let event_ms = event.audio_frame as f64 * 1000.0 / self.clock.sample_rate() as f64;
            if event_ms > audio_ms {
                break;
            }
            let don = match event.kind {
                InputKind::DonLeft | InputKind::DonRight => Some(true),
                InputKind::KaLeft | InputKind::KaRight => Some(false),
                InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => None,
            };
            if let Some(don) = don {
                self.tap_at_ms(event_ms, don);
            }
            next += 1;
        }
        if next < replay.events().len() {
            self.replay_playback = Some((replay, next));
        }
    }

    /// Mix the next `out.len()/2` stereo frames (i16). Called from the
    /// platform audio pump. Silence during the lead-in (negative song time).
    pub fn fill(&mut self, out: &mut [i16]) -> usize {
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
        let leading_silence_samples = (leading_silence_frames * 2).min(f32buf.len());
        if leading_silence_samples > 0 {
            f32buf[..leading_silence_samples].fill(0.0);
        }
        if leading_silence_samples < f32buf.len() {
            self.mixer.fill(&mut f32buf[leading_silence_samples..]);
        }
        for (dst, src) in out.iter_mut().zip(f32buf.iter()) {
            *dst = (src.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        self.clock.note_written((out.len() / 2) as u64);
        out.len() / 2
    }

    /// Render one complete frame for the desktop/test path.
    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize) {
        let snapshot = self.render_snapshot(width, height);
        let mut frame = Frame::new(pixels, width, height);
        if snapshot.end_seen {
            if let Some(result_skin) = self.result_skin.as_mut() {
                result_skin.draw(
                    &mut frame,
                    snapshot.scale,
                    &self.engine.result(),
                    snapshot.title.as_str(),
                    snapshot.course_index,
                    snapshot.course_level,
                    snapshot.result_elapsed_ms,
                    snapshot.auto_play,
                );
                return;
            }
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.draw_gameplay_static(
                &mut frame,
                &snapshot.layout,
                snapshot.layout.background_color,
                snapshot.scale,
                snapshot.t,
                snapshot.scene.gauge,
                snapshot.scene.gauge >= 100.0,
                snapshot.bpm,
                snapshot.scene.gogo,
                snapshot.title.as_str(),
                snapshot.genre.as_str(),
                snapshot.course_index,
                snapshot.auto_play,
            );
            render_lane_overlay_frame(&mut frame, &snapshot, Some(skin), false, None);
            if let (Some(ending), Some(elapsed)) =
                (&mut self.ending_skin, snapshot.ending_elapsed_ms)
            {
                if let Err(error) =
                    ending.draw(&mut frame, snapshot.scale, elapsed, &snapshot.result)
                {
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

    fn prepare_render_state(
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

        self.flying_hits
            .retain(|hit| t - hit.time_ms <= FLYING_NOTE_DURATION_MS + HIT_EFFECT_DURATION_MS);
        let mut latest_effect: Option<HitEffectDraw> = None;
        for hit in &self.flying_hits {
            let elapsed_ms = t - hit.time_ms;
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

        for idx in self.engine.visible_note_range(t - 1500.0, t + 6000.0) {
            let note = self.engine.note_at(idx);
            if self.engine.state_of(idx) != NoteState::Pending {
                continue;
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
            let mut skin_note = SkinNote {
                kind: note.kind,
                x,
                y,
                fixed_senote: note.fixed_senote,
                roll_tail,
                roll_body_visible,
                start_ms: note.time_ms,
                end_ms: note.end_time_ms,
                velocity: (0.0, 0.0),
            };
            let (render_x, render_y) = skin_note_origin(&skin_note, &layout, t);
            if !skin_note_intersects_view(&skin_note, &layout, self.skin.as_ref(), scale) {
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
            if self.skin.is_none() {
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
                    .is_branch_event_active(bar.branch, bar.segment_index)
            {
                continue;
            }
            let x = bar_x(&layout, course, bar, t, current_branch);
            if (-200.0..layout.resolution_x + 200.0).contains(&x) {
                scene.bars.push(x);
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

        let flash_ms = layout.drum_flash_frames as f64 * (1000.0 / 60.0);
        let since_hit_ms = t - self.last_hit_ms;
        scene.don_flash = (0.0..flash_ms).contains(&since_hit_ms) && self.last_hit_don;
        scene.kat_flash = (0.0..flash_ms).contains(&since_hit_ms) && !self.last_hit_don;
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

        scene.gogo = self.engine.gogo();
        scene.combo = self.engine.combo().max(0) as u32;
        scene.score = current_score;
        scene.score_add = if (t - self.score_add_start_ms) < 465.0 {
            self.score_add_value
        } else {
            0
        };
        scene.score_add_elapsed_ms = (t - self.score_add_start_ms).max(0.0) as f32;
        scene.gauge = self.engine.gauge().clamp(0.0, 100.0) as f32;
        let live_result = self.engine.result();
        scene.perfect = live_result.perfect;
        scene.good = live_result.good;
        scene.bad = live_result.bad;
        scene.roll_hits = live_result.roll_hits;

        let gogo_elapsed_ms = self
            .gogo_start_ms
            .map(|start| (t - start).max(0.0))
            .unwrap_or(0.0);
        let elapsed = self.ending_elapsed_ms();
        let result_elapsed_ms = (elapsed - self.ending_duration_ms).max(0.0);

        RenderSnapshot {
            t,
            layout,
            scale,
            gogo_elapsed_ms,
            scene: scene_arc,
            skin_notes: skin_notes_arc,
            judge_anim,
            judge_origin_velocity,
            end_seen: self.end_seen(),
            result_elapsed_ms,
            ending_elapsed_ms: self.ending().then_some(elapsed),
            result: live_result,
            title,
            genre,
            course_index: self.selected_course_index,
            course_level: course.level,
            bpm: course.bpm as f32,
            note_animation_phase: course.musical_position_at(t, current_branch).floor() as i64,
            combo_milestone_elapsed_ms: self
                .combo_milestone_start_ms
                .map(|start| (t - start).max(0.0)),
            auto_play: self.auto_play,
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
        if !self.end_seen && !self.snapshot_dirty {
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
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        render_lane_overlay_frame(&mut frame, snapshot, self.skin.as_mut(), false, None);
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

    pub fn write_hardware_sprites(
        &mut self,
        snapshot: &RenderSnapshot,
        out: &mut [f32],
        include_background_sprites: bool,
    ) -> Option<usize> {
        let skin = self.skin.as_mut()?;
        if !skin.hardware_gameplay_hud_sprites_supported() {
            return None;
        }
        let cell_w = skin.notes_cell_w as usize;
        let cell_h = skin.notes_cell_h as usize;
        if cell_w == 0 || cell_h == 0 {
            return None;
        }
        let rows = skin.notes.height / cell_h;
        if rows == 0 {
            return None;
        }
        let row = skin
            .note_animation_row(
                snapshot.scene.combo,
                snapshot.note_animation_phase,
                snapshot.combo_milestone_elapsed_ms,
            )
            .min(rows - 1);
        let scale = snapshot.scale;
        let mut count = 0;
        let background_start = count;
        if include_background_sprites
            && !skin.write_gameplay_background_sprites(
                scale,
                snapshot.t,
                snapshot.scene.gauge,
                snapshot.scene.gauge >= 100.0,
                snapshot.bpm,
                |command| write_note_sprite_command(out, &mut count, command),
            )
        {
            // A skin script that needs CPU-only operations remains on the
            // retained pixel background; do not leave a partial sprite layer.
            count = background_start;
        }
        if snapshot.scene.gogo && skin.lane.is_some() {
            if let Some(gogo) = &skin.lane_gogo {
                let (scale_y, offset_y) =
                    tja_skin::gogo_lane_reveal(snapshot.gogo_elapsed_ms as f32);
                let reference_scale = gogo.height as f32 / 195.0;
                if !write_note_sprite_command(
                    out,
                    &mut count,
                    tja_skin::GameplaySpriteDraw {
                        texture: tja_skin::GameplaySpriteTexture::GogoLane,
                        dynamic_texture_index: None,
                        source: (0, 0, gogo.width, gogo.height),
                        destination: (
                            skin.lane_pos.0 * scale,
                            skin.lane_pos.1 * scale + offset_y * reference_scale * scale,
                            gogo.width as f32 * scale,
                            gogo.height as f32 * scale * scale_y,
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
            }
        }
        write_judge_bar_sprites(skin, snapshot, out, &mut count)?;
        let target_radius = skin.notes_cell_h as f32 * scale / 2.0;
        for note in snapshot.skin_notes.iter() {
            let active_balloon =
                note.kind.is_balloon() && snapshot.t >= note.start_ms && snapshot.t < note.end_ms;
            let head = skin_note_origin(note, &snapshot.layout, snapshot.t);
            let velocity = if active_balloon {
                snapshot.judge_origin_velocity
            } else {
                note.velocity
            };
            let commands = skin.note_sprite_commands(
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
            for command in commands.into_iter().flatten() {
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
        }

        for command in skin
            .gauge_taiko_sprite_commands(
                snapshot.scene.gauge,
                snapshot.scene.don_flash,
                snapshot.scene.kat_flash,
                scale,
            )
            .into_iter()
            .flatten()
        {
            if !write_note_sprite_command(out, &mut count, command) {
                return None;
            }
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
        let combo_guide = if snapshot.scene.bad > 0 {
            0
        } else if snapshot.scene.good > 0 {
            1
        } else {
            2
        };
        let mut append = |command| write_note_sprite_command(out, &mut count, command);
        if !skin.visit_combo_sprites(
            snapshot.scene.combo,
            scale,
            snapshot.scene.score_add_elapsed_ms,
            combo_guide,
            &mut append,
        ) || !skin.visit_score_sprites(snapshot.scene.score, scale, &mut append)
            || !skin.visit_score_add_sprites(
                snapshot.scene.score_add,
                snapshot.scene.score_add_elapsed_ms,
                scale,
                &mut append,
            )
        {
            return None;
        }
        if let Some((row, elapsed_ms)) = snapshot.judge_anim {
            if !skin.visit_judge_popup_sprites(
                row,
                skin.judge_pos.0,
                skin.judge_pos.1,
                scale,
                elapsed_ms,
                &mut append,
            ) {
                return None;
            }
        }
        // CActFIFOStart FadeIn is the topmost actor: emit it after every HUD
        // command so Android's Canvas draws it last. The curtain texture set
        // mirrors the enum ids the platform renderer decodes (160..=164).
        if let Some(fifo) = self.fifo_start.as_ref() {
            let mut draws = Vec::with_capacity(8);
            fifo.fade_in_draws(snapshot.fifo_counter_ms, scale, &mut draws);
            for draw in draws {
                if draw.opacity <= 0.0 {
                    continue;
                }
                let texture = match draw.texture {
                    tja_skin::song_loading::FifoTexture::Fade => {
                        tja_skin::GameplaySpriteTexture::FifoFade
                    }
                    tja_skin::song_loading::FifoTexture::Bg => {
                        tja_skin::GameplaySpriteTexture::FifoBg
                    }
                    tja_skin::song_loading::FifoTexture::BgWait => {
                        tja_skin::GameplaySpriteTexture::FifoBgWait
                    }
                    tja_skin::song_loading::FifoTexture::Plate => {
                        tja_skin::GameplaySpriteTexture::FifoPlate
                    }
                    tja_skin::song_loading::FifoTexture::Chara => {
                        tja_skin::GameplaySpriteTexture::FifoChara
                    }
                };
                let (sx, sy, sw, sh) = draw.source;
                let command = tja_skin::GameplaySpriteDraw {
                    texture,
                    dynamic_texture_index: None,
                    source: (sx as usize, sy as usize, sw as usize, sh as usize),
                    destination: draw.destination,
                    opacity: draw.opacity,
                    tint: 0xFFFF_FFFF,
                    anchor_time_ms: snapshot.t as f32,
                    velocity: (0.0, 0.0),
                    rotation_degrees: 0.0,
                    flip_x: false,
                    blend_mode: tja_render::BlendMode::Normal,
                };
                if !write_note_sprite_command(out, &mut count, command) {
                    return None;
                }
            }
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
}

#[allow(clippy::too_many_arguments)]
fn draw_skin_lane_overlay(
    frame: &mut Frame,
    layout: &tja_render::GameplayLayout,
    skin: &mut tja_skin::GameSkin,
    scene: &SceneState,
    skin_notes: &[SkinNote],
    now_ms: f64,
    scale: f32,
    gogo_elapsed_ms: f64,
    judge_anim: Option<(usize, f32)>,
    note_animation_phase: i64,
    combo_milestone_elapsed_ms: Option<f64>,
    use_hardware_sprite_layer: bool,
    mut stage_times_ns: Option<&mut [u64; 6]>,
) {
    let background_start = Instant::now();
    let fallback_lane_height = layout.note_radius * 2.0 + 24.0;
    let lane_top = skin.lane_pos.1 * scale;
    let lane_height = skin
        .lane
        .as_ref()
        .or(skin.lane_gogo.as_ref())
        .map(|lane| lane.height as f32 * scale)
        .unwrap_or(fallback_lane_height);
    if scene.gogo && skin.lane.is_some() && !use_hardware_sprite_layer {
        if let Some(gogo) = &skin.lane_gogo {
            let (scale_y, offset_y) = tja_skin::gogo_lane_reveal(gogo_elapsed_ms as f32);
            let reference_scale = gogo.height as f32 / 195.0;
            gogo.blit(
                frame,
                0,
                0,
                gogo.width,
                gogo.height,
                skin.lane_pos.0 * scale,
                skin.lane_pos.1 * scale + offset_y * reference_scale * scale,
                gogo.width as f32 * scale,
                gogo.height as f32 * scale * scale_y,
            );
        }
    }
    if !use_hardware_sprite_layer {
        if !skin.draw_judge_frame(frame, layout.judge_x, layout.note_y, scale) {
            tja_render::draw_judge_frame(frame, layout);
        }
        for x in &scene.bars {
            if !skin.draw_bar(frame, *x, layout.note_y, scale) {
                frame.fill_rect(*x, lane_top, 3.0, lane_height, layout.bar_color);
            }
        }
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
    if let Some(times) = stage_times_ns.as_mut() {
        times[1] = note_start.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    }
    let mut dynamic_timings = [0u64; 4];
    skin.draw_gameplay_dynamic_with_timing(
        frame,
        layout,
        scene,
        scale,
        judge_anim,
        use_hardware_sprite_layer,
        &mut dynamic_timings,
    );
    if let Some(times) = stage_times_ns.as_mut() {
        times[2..6].copy_from_slice(&dynamic_timings);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_skin_notes(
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
    for note in skin_notes {
        if !skip_hardware_sprite_notes {
            let target_radius = skin.notes_cell_h as f32 * scale / 2.0;
            let head = skin_note_origin(note, layout, now_ms);
            let drew_roll = note.roll_tail.is_some_and(|tail| {
                skin.draw_roll_note(
                    frame,
                    note.kind,
                    anim_row,
                    head,
                    tail,
                    target_radius,
                    note.roll_body_visible,
                )
            });
            if !drew_roll {
                skin.draw_note(
                    frame,
                    note.kind,
                    tja_skin::note_column(note.kind),
                    anim_row,
                    head.0,
                    head.1,
                    target_radius,
                    layout.show_adlib,
                );
            }
            skin.draw_senote_for_note(
                frame,
                note.kind,
                note.fixed_senote,
                head.0 + skin.senote_offset.0 * scale,
                head.1 + skin.senote_offset.1 * scale,
                scale,
            );
        }
    }
}

fn skin_note_origin(note: &SkinNote, layout: &GameplayLayout, now_ms: f64) -> (f32, f32) {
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

fn render_lane_overlay_frame(
    frame: &mut Frame,
    snapshot: &RenderSnapshot,
    skin: Option<&mut tja_skin::GameSkin>,
    use_hardware_sprite_layer: bool,
    stage_times_ns: Option<&mut [u64; 6]>,
) {
    if snapshot.end_seen {
        return;
    }
    if let Some(skin) = skin {
        draw_skin_lane_overlay(
            frame,
            &snapshot.layout,
            skin,
            &snapshot.scene,
            snapshot.skin_notes.as_ref(),
            snapshot.t,
            snapshot.scale,
            snapshot.gogo_elapsed_ms,
            snapshot.judge_anim,
            snapshot.note_animation_phase,
            snapshot.combo_milestone_elapsed_ms,
            use_hardware_sprite_layer,
            stage_times_ns,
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
    for note in &snapshot.scene.notes {
        let color = if note.don {
            layout.note_color_don
        } else {
            layout.note_color_kat
        };
        frame.fill_circle(note.x, note.y, note.radius, color);
    }
}

pub struct GameplayRenderer {
    skin: Option<tja_skin::GameSkin>,
    result_skin: Option<tja_skin::ResultSkin>,
    ending_skin: Option<tja_skin::ending::EndingSkin>,
}

impl GameplayRenderer {
    pub fn skip_result_animation(&mut self, gauge: f64) {
        if let Some(skin) = &mut self.result_skin {
            skin.skip_animation(gauge);
        }
    }
    pub fn new(skin_dir: Option<&std::path::Path>) -> Self {
        Self {
            skin: skin_dir.and_then(|dir| tja_skin::GameSkin::load(dir).ok()),
            result_skin: skin_dir.and_then(|dir| tja_skin::ResultSkin::load(dir).ok()),
            ending_skin: skin_dir
                .filter(|dir| tja_skin::ending::EndingSkin::available(dir))
                .map(tja_skin::ending::EndingSkin::new),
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
        if snapshot.end_seen {
            if let Some(result_skin) = self.result_skin.as_mut() {
                result_skin.draw(
                    &mut frame,
                    snapshot.scale,
                    &snapshot.result,
                    snapshot.title.as_str(),
                    snapshot.course_index,
                    snapshot.course_level,
                    snapshot.result_elapsed_ms,
                    snapshot.auto_play,
                );
            } else {
                frame.fill(0);
            }
            return;
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.draw_gameplay_static(
                &mut frame,
                &snapshot.layout,
                snapshot.layout.background_color,
                snapshot.scale,
                snapshot.t,
                snapshot.scene.gauge,
                snapshot.scene.gauge >= 100.0,
                snapshot.bpm,
                snapshot.scene.gogo,
                snapshot.title.as_str(),
                snapshot.genre.as_str(),
                snapshot.course_index,
                snapshot.auto_play,
            );
            render_lane_overlay_frame(&mut frame, snapshot, Some(skin), false, None);
            if let (Some(ending), Some(elapsed)) =
                (&mut self.ending_skin, snapshot.ending_elapsed_ms)
            {
                if let Err(error) =
                    ending.draw(&mut frame, snapshot.scale, elapsed, &snapshot.result)
                {
                    eprintln!("TjaEnding: {error}");
                }
            }
        } else {
            draw_gameplay(&mut frame, &snapshot.layout, &snapshot.scene);
        }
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
            return;
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.draw_gameplay_static_foreground(
                &mut frame,
                &snapshot.layout,
                snapshot.scale,
                snapshot.title.as_str(),
                snapshot.genre.as_str(),
                snapshot.course_index,
                snapshot.auto_play,
            );
        }
        if let (Some(ending), Some(elapsed)) = (&mut self.ending_skin, snapshot.ending_elapsed_ms) {
            if let Err(error) = ending.draw(&mut frame, snapshot.scale, elapsed, &snapshot.result) {
                eprintln!("TjaEnding: {error}");
            }
        }
    }

    pub fn render_background(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        origin_y: f32,
        snapshot: &RenderSnapshot,
    ) {
        let mut frame = Frame::new_viewport(pixels, width, height, 0.0, origin_y);
        frame.fill(0);
        if let Some(skin) = self.skin.as_mut() {
            skin.draw_game_background(
                &mut frame,
                snapshot.layout.background_color,
                snapshot.scale,
                snapshot.t,
                snapshot.scene.gauge,
                snapshot.scene.gauge >= 100.0,
                snapshot.bpm,
                snapshot.scene.gogo,
            );
        } else {
            frame.fill(snapshot.layout.background_color);
        }
    }
}

pub struct LaneRenderer {
    skin: Option<tja_skin::GameSkin>,
}

impl LaneRenderer {
    pub fn new(skin_dir: Option<&std::path::Path>) -> Self {
        Self {
            skin: skin_dir.and_then(|dir| tja_skin::GameSkin::load(dir).ok()),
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
        render_lane_overlay_frame(&mut frame, snapshot, self.skin.as_mut(), false, None);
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
        render_lane_overlay_frame(
            &mut frame,
            snapshot,
            self.skin.as_mut(),
            true,
            Some(stage_times_ns),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tja_input::Timestamp;

    #[test]
    fn nijiiro_legacy_skin_uses_its_own_notes_cells_and_logical_resolution() {
        let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        let layout = std::fs::read_to_string(dir.join("TjaPocketGameplay.ini")).unwrap();
        assert!(
            tja_render::font::GlyphFont::from_file(&dir.join("Fonts/DF-MaruGothic-Pro-5.otf"))
                .is_ok()
        );
        assert!(tja_render::font::GlyphFont::from_file(
            &dir.join("Fonts/FOT-大江戸勘亭流 Std E.otf")
        )
        .is_ok());
        let mut session = Session::new_with_skin_course(
            "TITLE:Skin probe\nBPM:120\nCOURSE:Oni\n#START\n1234,\n#END\n",
            &layout,
            Some(bgm()),
            None,
            None,
            0.0,
            Some(dir),
            false,
            Some(3),
        )
        .unwrap();
        assert!(
            session.skin_loaded(),
            "{}",
            session.skin_error.as_deref().unwrap_or("")
        );
        assert!(
            session.result_skin.is_some(),
            "Nijiiro results must load without substituting SimpleStyle"
        );
        let skin = session.skin.as_ref().unwrap();
        assert_eq!(skin.resolution, (1280.0, 720.0));
        assert_eq!(skin.notes_cell_w, 130);
        assert_eq!(skin.notes_cell_h, 130);
        let snapshot = session.render_snapshot(1280, 720);
        assert_eq!(snapshot.layout.resolution_x, 1280.0);
        assert_eq!(snapshot.layout.resolution_y, 720.0);
        let mut geometry = vec![0.0; NOTE_SPRITE_STRIDE * 64];
        let count = session
            .write_judge_bar_geometry(&snapshot, &mut geometry)
            .unwrap();
        assert!(count >= 1);
        assert_eq!(geometry[1], snapshot.layout.judge_x);
        assert_eq!(geometry[2], snapshot.layout.note_y);
        assert_eq!(geometry[7], 130.0);
        assert!(session.skin.as_ref().unwrap().hardware_gameplay_hud_sprites_supported(),
            "legacy embedded gauge labels and absent optional Combo_Huge must not disable GPU notes");
        let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        for combo in [1, 50, 99, 100, 999, 1000] {
            let mut sample = snapshot.clone();
            Arc::make_mut(&mut sample.scene).combo = combo;
            Arc::make_mut(&mut sample.scene).gauge = 100.0;
            sample.judge_anim = Some((0, 50.0));
            let count = session
                .write_hardware_sprites(&sample, &mut sprites, false)
                .unwrap_or_else(|| panic!("legacy GPU stream failed at combo={combo}"));
            assert!(count > 0);
            for sprite in sprites[..count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE) {
                let slot = sprite[0].round() as usize;
                assert_ne!(
                    slot,
                    tja_skin::GameplaySpriteTexture::ComboHuge as usize,
                    "the actual legacy Combo_Big fallback slot must be emitted"
                );
            }
        }
        assert_eq!(geometry[8], 130.0);
        let mut pixels = vec![0; 640 * 360];
        session.render(&mut pixels, 640, 360);
        assert!(pixels.iter().any(|p| *p != 0));
    }

    #[test]
    fn mixed_raster_and_gpu_requests_cannot_reuse_a_different_coordinate_scale() {
        let mut session = Session::new(
            "TITLE:Scale\nBPM:120\nCOURSE:Oni\n#START\n1111,\n1111,\n#END\n",
            "",
            Some(bgm()),
            None,
            None,
            0.0,
        )
        .unwrap();
        for (width, height) in [
            (640, 360),
            (1920, 1080),
            (960, 540),
            (1920, 1080),
            (1440, 810),
        ] {
            let snapshot = session.render_snapshot(width, height);
            let gs = width as f32 / 1920.0;
            assert_eq!(snapshot.scale, gs);
            assert_eq!(snapshot.layout.judge_x, 523.0 * gs);
            assert_eq!(snapshot.layout.note_y, 286.0 * gs);
            assert_eq!(snapshot.scene.bars[0], 523.0 * gs);
            assert_eq!(
                session.now_ms(),
                0.0,
                "rendering must not advance judgement time"
            );
        }
    }

    #[test]
    fn pixel_bar_judge_fixture_has_known_motion_and_measure_visibility() {
        let chart = include_str!("../../tja-skin/testdata/bar_judge_jpos.tja");
        let song =
            tja_core::parse_with(chart, tja_core::ParseOptions::new("bar_judge_jpos.tja")).unwrap();
        let course = &song.courses[0];
        assert_eq!(course.jpos_scrolls.len(), 2);
        assert_eq!(course.jpos_scrolls[0].time_ms, 0.0);
        assert_eq!(course.jpos_scrolls[1].time_ms, 16000.0);
        assert_eq!(course.bars.len(), 6);
        assert_eq!(course.bars[3].scroll, -1.0);
        assert!(!course.bars[4].visible);
        assert!(course.bars[5].visible);
        assert_eq!(course.chart_end_time_ms, 96_000.0);
    }

    #[test]
    fn jpos_judge_note_and_measure_origin_move_together_and_freeze_without_audio() {
        let chart = "TITLE:Moving origin\nBPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 2 120+60i 1\n1111,\n#JPOSSCROLL 1 -120-60i 1\n1111,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        session.report_played(48_000);
        let now = session.now_ms();
        for (width, height) in [(1920, 1080), (960, 540), (640, 360)] {
            let snapshot = session.render_snapshot(width, height);
            let gs = width as f32 / 1920.0;
            assert_eq!(snapshot.layout.judge_x, (523.0 + 90.0) * gs);
            assert_eq!(snapshot.layout.note_y, (286.0 + 45.0) * gs);
            assert_eq!(snapshot.layout.judge_frame_x, (619.5 + 90.0) * gs);
            let bar = &session.engine.course().bars[0];
            assert_eq!(
                snapshot.scene.bars[0],
                bar_x(&snapshot.layout, session.engine.course(), bar, now, -1)
            );
            assert_eq!(session.now_ms(), now);
        }
        session.report_played(120_000);
        let returning = session.render_snapshot(1920, 1080);
        assert_eq!(returning.layout.judge_x, 613.0);
        assert_eq!(returning.layout.note_y, 331.0);
        session.report_played(144_000);
        let returned = session.render_snapshot(1920, 1080);
        assert_eq!(returned.layout.judge_x, 523.0);
        assert_eq!(returned.layout.note_y, 286.0);
    }

    #[test]
    fn moved_origin_bar_index_matches_full_scan_at_large_displacements() {
        let layout = GameplayLayout::default();
        let mut course = tja_core::TjaCourse::default();
        for i in 0..2048 {
            course
                .bars
                .push(tja_core::TjaBar::at(i as f64 * 250.0, true));
        }
        let index = VisibleBarIndex::new(&course.bars, &layout);
        let mut candidates = Vec::with_capacity(course.bars.len());
        for offset in [-4000.0, -300.0, 0.0, 400.0, 4000.0] {
            let mut moved = layout.clone();
            moved.judge_x += offset;
            index.collect_candidates(
                &course.bars,
                &course,
                120_000.0,
                -1,
                offset as f64,
                &mut candidates,
            );
            let visible = |i: &usize| {
                (-200.0..moved.resolution_x + 200.0).contains(&bar_x(
                    &moved,
                    &course,
                    &course.bars[*i],
                    120_000.0,
                    -1,
                ))
            };
            let actual: Vec<_> = candidates.iter().copied().filter(visible).collect();
            let expected: Vec<_> = (0..course.bars.len()).filter(visible).collect();
            assert_eq!(actual, expected, "judge offset={offset}");
        }
    }

    #[test]
    fn result_waits_for_opentaiko_6600ms_ending_and_uses_its_own_epoch() {
        let mut session = Session::new(
            "TITLE:test\nBPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            "",
            None,
            None,
            None,
            0.0,
        )
        .unwrap();
        session.end_seen = true;
        session.ending_duration_ms = tja_skin::ending::END_DURATION_MS;
        session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(6000));
        assert!(session.ending());
        assert!(!session.end_seen());
        assert_eq!(session.render_snapshot(320, 180).result_elapsed_ms, 0.0);
        session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(7000));
        assert!(!session.ending());
        assert!(session.end_seen());
        let snapshot = session.render_snapshot(320, 180);
        assert!(snapshot.ending_elapsed_ms.is_none());
        assert!(snapshot.result_elapsed_ms >= 400.0);
        assert!(snapshot.result_elapsed_ms < 1000.0);
        assert!(
            !session.confirm_result(),
            "first decide skips the animation"
        );
        let completed = session.render_snapshot(320, 180);
        assert!(
            completed.result_elapsed_ms
                >= tja_skin::result::ResultTimeline::new(0.0, completed.result.gauge)
                    .mountain_start_ms()
        );
        assert!(
            session.confirm_result(),
            "second decide can return to select"
        );
    }

    #[test]
    fn visible_bar_index_matches_full_scan_for_scroll_modes_and_branches() {
        let layout = GameplayLayout::default();
        let mut course = tja_core::TjaCourse {
            bpm: 120.0,
            ..Default::default()
        };
        let scrolls = [0.0, -2.0, -0.125, 0.00001, 0.25, 1.0, 4.0];
        for i in 0..2_048 {
            let mut bar = tja_core::model::TjaBar::at(i as f64 * 250.0, i % 11 != 0);
            bar.branch = match i % 4 {
                0 => -1,
                1 => 0,
                2 => 1,
                _ => 2,
            };
            match i % 3 {
                0 => {
                    bar.scroll_mode = tja_core::ScrollMode::Normal;
                    bar.bpm = [60.0, 120.0, 300.0][(i / 3) % 3];
                    bar.scroll = scrolls[(i / 3) % scrolls.len()] as f32;
                }
                1 => {
                    bar.scroll_mode = tja_core::ScrollMode::Bm;
                    bar.scroll_position = ((i * 29 % 4_096) as f64 - 2_048.0) * 16.0;
                }
                _ => {
                    bar.scroll_mode = tja_core::ScrollMode::Hb;
                    bar.scroll_position = ((i * 37 % 4_096) as f64 - 2_048.0) * 16.0;
                    bar.scroll = scrolls[(i / 3) % scrolls.len()] as f32;
                }
            }
            course.bars.push(bar);
        }
        let index = VisibleBarIndex::new(&course.bars, &layout);
        assert!(index.indexed);
        let mut candidates = Vec::with_capacity(course.bars.len());
        for now_ms in [-500.0, 0.0, 1_000.0, 20_000.0, 400_000.0] {
            for branch in [-1, 0, 1, 2] {
                index.collect_candidates(
                    &course.bars,
                    &course,
                    now_ms,
                    branch,
                    0.0,
                    &mut candidates,
                );
                let visible = |bar: &tja_core::model::TjaBar| {
                    bar.visible
                        && (-200.0..layout.resolution_x + 200.0)
                            .contains(&bar_x(&layout, &course, bar, now_ms, branch))
                };
                let indexed: Vec<_> = candidates
                    .iter()
                    .filter_map(|&i| visible(&course.bars[i]).then_some(i))
                    .collect();
                let full_scan: Vec<_> = course
                    .bars
                    .iter()
                    .enumerate()
                    .filter_map(|(i, bar)| visible(bar).then_some(i))
                    .collect();
                assert_eq!(indexed, full_scan, "now_ms={now_ms}, branch={branch}");
            }
        }
    }

    #[test]
    fn visible_bar_index_culls_distant_normal_measures() {
        let layout = GameplayLayout::default();
        let course = tja_core::TjaCourse {
            bpm: 120.0,
            bars: (0..20_000)
                .map(|i| {
                    let mut bar = tja_core::model::TjaBar::at(i as f64 * 500.0, true);
                    if i == 10 {
                        bar.scroll = 0.00001;
                    }
                    bar
                })
                .collect(),
            ..Default::default()
        };
        let index = VisibleBarIndex::new(&course.bars, &layout);
        assert!(index.indexed);
        let mut candidates = Vec::with_capacity(course.bars.len());
        index.collect_candidates(&course.bars, &course, 20_000.0, -1, 0.0, &mut candidates);
        assert!(candidates.len() < 64, "{} candidate bars", candidates.len());
        assert!(
            candidates.contains(&10),
            "the slow-scroll bar remains visible"
        );
        let capacity = candidates.capacity();
        for now_ms in [25_000.0, 100_000.0, 5_000_000.0] {
            index.collect_candidates(&course.bars, &course, now_ms, -1, 0.0, &mut candidates);
            assert!(candidates.len() < 64, "{} candidate bars", candidates.len());
            assert_eq!(candidates.capacity(), capacity);
        }
    }

    #[test]
    fn visible_bar_index_keeps_many_speed_fallback_exact() {
        let layout = GameplayLayout::default();
        let mut course = tja_core::TjaCourse {
            bpm: 120.0,
            ..Default::default()
        };
        for i in 0..512 {
            let mut bar = tja_core::model::TjaBar::at(i as f64 * 400.0, true);
            bar.branch = match i % 4 {
                0 => -1,
                1 => 0,
                2 => 1,
                _ => 2,
            };
            if i % 2 == 0 {
                bar.scroll_mode = tja_core::ScrollMode::Normal;
                bar.scroll = (i as f32 + 1.0) / 1_000.0;
            } else {
                bar.scroll_mode = tja_core::ScrollMode::Hb;
                bar.scroll = (i as f32 + 1.0) / 1_000.0;
                bar.scroll_position = (i as f64 - 256.0) * 16.0;
            }
            course.bars.push(bar);
        }
        let index = VisibleBarIndex::new(&course.bars, &layout);
        assert!(index.indexed);
        assert!(!index.use_speed_groups);
        assert!(index.use_interval_fallback);
        let mut candidates = Vec::with_capacity(course.bars.len());
        for now_ms in [-500.0, 0.0, 5_000.0, 80_000.0] {
            for branch in [-1, 0, 1, 2] {
                index.collect_candidates(
                    &course.bars,
                    &course,
                    now_ms,
                    branch,
                    0.0,
                    &mut candidates,
                );
                let visible = |bar: &tja_core::model::TjaBar| {
                    bar.visible
                        && (-200.0..layout.resolution_x + 200.0)
                            .contains(&bar_x(&layout, &course, bar, now_ms, branch))
                };
                let indexed: Vec<_> = candidates
                    .iter()
                    .filter_map(|&i| visible(&course.bars[i]).then_some(i))
                    .collect();
                let full_scan: Vec<_> = course
                    .bars
                    .iter()
                    .enumerate()
                    .filter_map(|(i, bar)| visible(bar).then_some(i))
                    .collect();
                assert_eq!(indexed, full_scan, "now_ms={now_ms}, branch={branch}");
            }
        }
    }

    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n";

    fn bgm() -> DecodedAudio {
        DecodedAudio {
            samples: vec![0.1; 48000 * 2 * 5],
            channels: 2,
            sample_rate: 48000,
        }
    }

    #[test]
    fn lead_in_keeps_time_negative_before_audio() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 2000.0).unwrap();
        let mut out = vec![0i16; 4800]; // 2400 frames = 50ms
        session.fill(&mut out);
        session.report_played(1200); // half of what was written
        assert!(
            session.now_ms() < 0.0,
            "played during lead-in should be negative"
        );
        assert!(out.iter().all(|v| *v == 0), "lead-in is silent");
    }

    #[test]
    fn pcm_starts_bgm_at_write_head_zero_even_when_playback_head_lags() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 5.0).unwrap();
        let mut out = vec![0i16; 256 * 2]; // 256 frames; lead-in ends at frame 240
        assert_eq!(session.fill(&mut out), 256);
        assert!(out[..240 * 2].iter().all(|sample| *sample == 0));
        assert!(out[240 * 2..].iter().any(|sample| *sample != 0));
        assert_eq!(session.clock.played_frames(), 0);
        assert_eq!(session.mixer.bgm_frame(), 16);
    }

    #[test]
    fn hit_se_starts_at_the_next_unqueued_pcm_frame() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 0.1\n1,\n#END\n";
        let se = DecodedAudio {
            samples: vec![0.5; 480],
            channels: 1,
            sample_rate: 48_000,
        };
        let mut session = Session::new(chart, "", Some(bgm()), Some(se), None, 0.0).unwrap();
        let mut queued = vec![0i16; 20_000]; // 10k frames queued to the device
        session.fill(&mut queued);
        session.report_played(4_800); // leave a deliberately large device queue
        assert_eq!(session.clock.buffered_frames(), 5_200);
        assert_eq!(session.tap_at_ms(100.0, true), Some(Judge::Perfect));

        let mut next_block = [0i16; 8];
        session.fill(&mut next_block);
        assert!(
            next_block[0] > 8_000,
            "SE should be mixed into the first frame of the next unqueued block: {next_block:?}"
        );
    }

    #[test]
    fn repeated_hits_share_decoded_effect_samples() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n";
        let se = DecodedAudio {
            samples: vec![0.5; 480],
            channels: 1,
            sample_rate: 48_000,
        };
        let mut session = Session::new(chart, "", Some(bgm()), Some(se), None, 0.0).unwrap();
        let samples_ptr = session.se_don.as_ref().unwrap().samples.as_ptr();
        assert_eq!(Arc::strong_count(session.se_don.as_ref().unwrap()), 1);

        session.tap_at_ms(0.0, true);
        session.tap_at_ms(1.0, true);

        let don = session.se_don.as_ref().unwrap();
        assert_eq!(don.samples.as_ptr(), samples_ptr);
        assert_eq!(
            Arc::strong_count(don),
            3,
            "each active voice shares the cached PCM"
        );
        assert_eq!(session.se_triggers, 2);
    }

    #[test]
    fn notes_flow_through_renderer_once_playhead_reaches_them() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        session.report_played(48_000 * 3);
        let mut px = vec![0u32; 640 * 360];
        session.render(&mut px, 640, 360);
        assert!(px.iter().any(|p| *p != 0), "frame has content");
    }

    #[test]
    fn untouched_lane_has_no_startup_hit_effect() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        let snapshot = session.render_snapshot(1920, 1080);
        assert!(snapshot.scene.hit_effects.is_empty());
        assert!(snapshot.scene.hit_effect_elapsed_ms < 0.0);
    }

    #[test]
    fn note_viewport_culling_keeps_crossing_rolls_and_gameplay_state() {
        let layout = GameplayLayout::default();
        let offscreen_note = SkinNote {
            kind: tja_core::NoteType::Don,
            x: 3_000.0,
            y: layout.note_y,
            fixed_senote: None,
            roll_tail: None,
            roll_body_visible: false,
            start_ms: 0.0,
            end_ms: 0.0,
            velocity: (0.0, 0.0),
        };
        assert!(!skin_note_intersects_view(
            &offscreen_note,
            &layout,
            None,
            1.0
        ));
        let crossing_roll = SkinNote {
            kind: tja_core::NoteType::Roll,
            x: layout.resolution_x + 100.0,
            y: layout.note_y,
            fixed_senote: None,
            roll_tail: Some((layout.resolution_x - 200.0, layout.note_y)),
            roll_body_visible: true,
            start_ms: 0.0,
            end_ms: 0.0,
            velocity: (0.0, 0.0),
        };
        assert!(skin_note_intersects_view(
            &crossing_roll,
            &layout,
            None,
            1.0
        ));
        let active_balloon = SkinNote {
            kind: tja_core::NoteType::Balloon,
            x: 3_000.0,
            y: layout.note_y,
            fixed_senote: None,
            roll_tail: None,
            roll_body_visible: true,
            start_ms: 500.0,
            end_ms: 1_500.0,
            velocity: (0.0, 0.0),
        };
        let (balloon_x, balloon_y) = skin_note_origin(&active_balloon, &layout, 1_000.0);
        assert_eq!((balloon_x, balloon_y), (layout.judge_x, layout.note_y));
        let active_balloon_at_judge = SkinNote {
            x: balloon_x,
            y: balloon_y,
            ..active_balloon
        };
        assert!(skin_note_intersects_view(
            &active_balloon_at_judge,
            &layout,
            None,
            1.0
        ));

        let measure = "1".repeat(64);
        let chart = format!("BPM:300\nCOURSE:Oni\n#START\n{measure},\n{measure},\n#END\n");
        let mut session = Session::new(&chart, "", Some(bgm()), None, None, 0.0).unwrap();
        let snapshot = session.render_snapshot(1920, 1080);
        assert_eq!(session.engine.active_notes().len(), 128);
        assert!(!snapshot.scene.notes.is_empty());
        assert!(snapshot.scene.notes.len() < session.engine.active_notes().len());
    }

    #[test]
    fn all_note_types_reach_the_gameplay_sprite_stream() {
        use std::collections::HashSet;

        const CHART: &str = include_str!("../../tja-skin/testdata/visual_special_notes_60.tja");
        let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut session = Session::new_with_skin_course(
            CHART,
            "[TjaPocket]\nshow_adlib=1\n",
            Some(bgm()),
            None,
            None,
            0.0,
            Some(skin_dir),
            false,
            Some(3),
        )
        .unwrap();
        let mut seen_notes = HashSet::new();
        let mut seen_textures = HashSet::new();
        let mut seen_notes_source_rects = HashSet::new();
        let mut commands = vec![0.0; NOTE_SPRITE_STRIDE * 1024];
        let mut collect = |session: &mut Session, time_ms: f64| {
            if time_ms > 0.0 {
                session.report_played((time_ms * 48.0) as u64);
            }
            let snapshot = session.render_snapshot(1920, 1080);
            seen_notes.extend(snapshot.skin_notes.iter().map(|note| note.kind));
            let count = session
                .write_hardware_sprites(&snapshot, &mut commands, false)
                .expect("all bundled note types fit the hardware sprite stream");
            seen_textures.extend(
                commands
                    .chunks_exact(NOTE_SPRITE_STRIDE)
                    .take(count)
                    .map(|command| command[0] as u8),
            );
            for command in commands.chunks_exact(NOTE_SPRITE_STRIDE).take(count) {
                if command[0].round() as u8 == tja_skin::GameplaySpriteTexture::Notes as u8 {
                    let source_x = command[3] as usize;
                    let source_width = command[5] as usize;
                    if source_width > 0 {
                        seen_notes_source_rects.insert((source_x, source_width));
                    }
                }
            }
        };
        collect(&mut session, 0.0);
        collect(&mut session, 3_800.0);

        for kind in [
            tja_core::NoteType::Don,
            tja_core::NoteType::Kat,
            tja_core::NoteType::DonBig,
            tja_core::NoteType::KatBig,
            tja_core::NoteType::Roll,
            tja_core::NoteType::RollBig,
            tja_core::NoteType::Balloon,
            tja_core::NoteType::Kusudama,
            tja_core::NoteType::DonHand,
            tja_core::NoteType::KatHand,
            tja_core::NoteType::Mine,
            tja_core::NoteType::FuseRoll,
            tja_core::NoteType::Adlib,
            tja_core::NoteType::Kadon,
            tja_core::NoteType::RollClap,
            tja_core::NoteType::RollKat,
        ] {
            assert!(seen_notes.contains(&kind), "missing visible {kind:?}");
        }
        for texture in [
            tja_skin::GameplaySpriteTexture::Notes,
            tja_skin::GameplaySpriteTexture::Mine,
            tja_skin::GameplaySpriteTexture::Swap,
            tja_skin::GameplaySpriteTexture::Adlib,
            tja_skin::GameplaySpriteTexture::Kusudama,
            tja_skin::GameplaySpriteTexture::FuseRoll,
        ] {
            assert!(
                seen_textures.contains(&(texture as u8)),
                "missing texture command {texture:?}"
            );
        }
        let notes_cell_width = seen_notes_source_rects
            .iter()
            .map(|(_, source_width)| *source_width)
            .min()
            .expect("Notes.png sprites emitted source rectangles");
        let notes_columns: HashSet<_> = seen_notes_source_rects
            .iter()
            .filter_map(|(source_x, _)| {
                (source_x % notes_cell_width == 0).then_some(source_x / notes_cell_width)
            })
            .collect();
        for column in 1..=11 {
            assert!(
                notes_columns.contains(&column),
                "missing Notes.png column {column}"
            );
        }
    }

    #[test]
    fn hardware_note_commands_use_the_open_taiko_notes_sheet_columns() {
        let chart =
            "TITLE:Hardware notes\nBPM:120\nCOURSE:Oni\nBALLOON:3\n#START\n1234,\nGCF9,\n#END\n";
        let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut session = Session::new_with_skin_course(
            chart,
            "",
            Some(bgm()),
            None,
            None,
            0.0,
            Some(skin_dir),
            false,
            Some(3),
        )
        .unwrap();
        let snapshot = session.render_snapshot(1920, 1080);
        let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        let count = session
            .write_hardware_sprites(&snapshot, &mut sprites, true)
            .expect("bundled gameplay skin supports the Notes.png sprite path");
        assert!(count >= 4, "special symbols stay on the software fallback");

        let skin = session.skin.as_ref().unwrap();
        let cell_w = skin.notes_cell_w as usize;
        let cell_h = skin.notes_cell_h as usize;
        let row = skin.note_animation_row(
            snapshot.scene.combo,
            snapshot.note_animation_phase,
            snapshot.combo_milestone_elapsed_ms,
        );
        let standard = [
            (tja_core::NoteType::Don, 1usize),
            (tja_core::NoteType::Kat, 2usize),
            (tja_core::NoteType::DonBig, 3usize),
            (tja_core::NoteType::KatBig, 4usize),
        ];
        let texture_slots: Vec<_> = sprites
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(count)
            .map(|command| command[0] as u8)
            .collect();
        let mut command = sprites
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(count)
            .position(|c| c[0] == tja_skin::GameplaySpriteTexture::Notes as u8 as f32 && c[3] > 0.0)
            .expect("normal note commands follow the bar underlay");
        for (kind, column) in standard {
            let offset = command * NOTE_SPRITE_STRIDE;
            assert_eq!(sprites[offset], 0.0, "regular Notes.png texture");
            assert_eq!(sprites[offset + 3], (column * cell_w) as f32);
            assert_eq!(sprites[offset + 4], (row * cell_h) as f32);
            assert_eq!(sprites[offset + 5], cell_w as f32);
            assert_eq!(sprites[offset + 6], cell_h as f32);
            let note = snapshot
                .skin_notes
                .iter()
                .find(|note| note.kind == kind)
                .expect("standard note is present in the visible-note snapshot");
            assert_eq!(sprites[offset + 11], snapshot.t as f32);
            assert_eq!(sprites[offset + 12], note.velocity.0);
            assert_eq!(sprites[offset + 13], note.velocity.1);
            command += 1;
            if let Some((sheet, senote_row)) = skin.senote_sprite_for_note(kind, None) {
                let expected_sheet = match sheet {
                    tja_skin::SenoteSheet::Main => 1.0,
                    tja_skin::SenoteSheet::Extension => 2.0,
                };
                let senote_offset = command * NOTE_SPRITE_STRIDE;
                assert_eq!(sprites[senote_offset], expected_sheet);
                assert_eq!(
                    sprites[senote_offset + 4],
                    (senote_row * skin.senote_cell.1 as usize) as f32
                );
                command += 1;
            }
        }
        let note_command_count = command;
        assert!(
            count > note_command_count,
            "dynamic HUD sprites follow the note layer"
        );
        let gauge_slot = tja_skin::GameplaySpriteTexture::GaugeBase as u8;
        let clear_slot = tja_skin::GameplaySpriteTexture::GaugeClear as u8;
        let soul_slot = tja_skin::GameplaySpriteTexture::GaugeSoul as u8;
        assert!(texture_slots[note_command_count..].contains(&gauge_slot));
        assert!(texture_slots[note_command_count..].contains(&clear_slot));
        assert!(texture_slots[note_command_count..].contains(&soul_slot));
    }

    #[test]
    fn hardware_sprite_stream_orders_script_background_gogo_then_notes() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n1111,\n#GOGOEND\n#END\n";
        let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut session = Session::new_with_skin_course(
            chart,
            "",
            Some(bgm()),
            None,
            None,
            0.0,
            Some(skin_dir),
            false,
            Some(3),
        )
        .unwrap();
        session.report_played(48_000);
        let snapshot = session.render_snapshot(1920, 1080);
        assert!(snapshot.scene.gogo);

        let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        let count = session
            .write_hardware_sprites(&snapshot, &mut sprites, true)
            .expect("bundled GOGO lane has a hardware sprite command");
        assert!(count > 1);
        let texture_slots: Vec<_> = sprites
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(count)
            .map(|command| command[0] as u8)
            .collect();
        let background_slot_start = tja_skin::GameplaySpriteTexture::LuaBackground as u16;
        let background_slot_end =
            background_slot_start + session.background_sprite_asset_paths().len() as u16;
        let last_script_background = texture_slots
            .iter()
            .rposition(|&slot| {
                (slot as u16) >= background_slot_start && (slot as u16) < background_slot_end
            })
            .expect("OpenTaiko Script.lua backgrounds are first");
        let gogo = texture_slots
            .iter()
            .position(|&slot| slot == tja_skin::GameplaySpriteTexture::GogoLane as u8)
            .expect("GOGO underlay follows the scripted background");
        let first_bar = texture_slots
            .iter()
            .position(|&slot| slot == tja_skin::GameplaySpriteTexture::Bar as u8)
            .expect("measure lines follow the GOGO underlay");
        let first_note = sprites
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(count)
            .position(|c| c[0] == tja_skin::GameplaySpriteTexture::Notes as u8 as f32 && c[3] > 0.0)
            .expect("note sprites follow the measure lines");
        assert!(last_script_background < gogo);
        assert!(gogo < first_bar);
        assert!(first_note > first_bar);

        let mut sprites_without_background = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        let fallback_count = session
            .write_hardware_sprites(&snapshot, &mut sprites_without_background, false)
            .expect("note sprites stay hardware-rendered without background assets");
        let fallback_slots = sprites_without_background
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(fallback_count)
            .map(|command| command[0] as u8);
        let fallback_slots: Vec<_> = fallback_slots.collect();
        assert!(!fallback_slots.iter().any(|slot| {
            (*slot as u16) >= background_slot_start && (*slot as u16) < background_slot_end
        }));
        assert!(fallback_slots.contains(&(tja_skin::GameplaySpriteTexture::GogoLane as u8)));
    }

    #[test]
    fn dynamic_background_wire_reuses_the_flip_float_for_blend_mode() {
        let mut output = [0.0; NOTE_SPRITE_STRIDE];
        let command = tja_skin::GameplaySpriteDraw {
            texture: tja_skin::GameplaySpriteTexture::LuaBackground,
            dynamic_texture_index: Some(7),
            source: (0, 0, 32, 32),
            destination: (10.0, 20.0, 32.0, 32.0),
            opacity: 0.5,
            tint: 0xFF70_4080,
            anchor_time_ms: 16.0,
            velocity: (2.0, -3.0),
            rotation_degrees: 15.0,
            flip_x: false,
            blend_mode: tja_render::BlendMode::Screen,
        };
        let mut count = 0;
        assert!(write_note_sprite_command(&mut output, &mut count, command));
        assert_eq!(count, 1);
        assert_eq!(output[0], 37.0);
        assert_eq!(output[10], 0xFF70_4080u32 as i32 as f32);
        assert_eq!(output[15], tja_render::BlendMode::Screen as u8 as f32);

        let mut note_output = [0.0; NOTE_SPRITE_STRIDE];
        let mut count = 0;
        assert!(write_note_sprite_command(
            &mut note_output,
            &mut count,
            tja_skin::GameplaySpriteDraw {
                texture: tja_skin::GameplaySpriteTexture::Notes,
                dynamic_texture_index: None,
                source: (0, 0, 32, 32),
                destination: (0.0, 0.0, 32.0, 32.0),
                opacity: 1.0,
                tint: 0xFFFF_FFFF,
                anchor_time_ms: 0.0,
                velocity: (0.0, 0.0),
                rotation_degrees: 0.0,
                flip_x: true,
                blend_mode: tja_render::BlendMode::Normal,
            },
        ));
        assert_eq!(note_output[15], 1.0);
    }

    #[test]
    fn render_snapshot_carries_roll_endpoint_position() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n5,\n8,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        let snapshot = session.render_snapshot(1920, 1080);
        let roll = snapshot
            .skin_notes
            .iter()
            .find(|note| note.kind == tja_core::NoteType::Roll)
            .expect("roll head is visible");
        let tail = roll
            .roll_tail
            .expect("roll endpoint is carried to the renderer");
        assert!(tail.0 > roll.x, "forward-scrolling roll has a visible body");
    }

    #[test]
    fn mada_oni_roll_body_is_visible_at_its_real_chart_time() {
        let chart = tja_core::decode(include_bytes!(
            "../../difftest/fixtures/real_mada_saitama_2000.tja"
        ));
        let skin_dir = std::path::Path::new("../../app/src/main/assets/open-taiko");
        let mut session = Session::new_with_skin_course(
            &chart,
            "",
            None,
            None,
            None,
            0.0,
            Some(skin_dir),
            true,
            Some(3),
        )
        .unwrap();
        session.report_played((68_960.0_f64 * 48_000.0 / 1000.0).round() as u64);
        let snapshot = session.render_snapshot(1920, 1080);
        let roll = snapshot
            .skin_notes
            .iter()
            .find(|note| note.kind == tja_core::NoteType::Roll)
            .expect("the authored MADA Oni roll is in the active viewport");
        let tail = roll
            .roll_tail
            .expect("MADA Oni roll end-chip coordinates are retained");
        assert!(roll.x < snapshot.layout.judge_x);
        assert!(tail.0 > roll.x);

        let mut sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        let count = session
            .write_hardware_sprites(&snapshot, &mut sprites, true)
            .expect("MADA Oni fits the hardware sprite stream");
        let texture_slots: Vec<_> = sprites
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(count)
            .map(|command| command[0] as u8)
            .collect();
        let background_slot_start = tja_skin::GameplaySpriteTexture::LuaBackground as u16;
        let background_slot_end =
            background_slot_start + session.background_sprite_asset_paths().len() as u16;
        assert!(texture_slots.iter().any(|&slot| {
            (slot as u16) >= background_slot_start && (slot as u16) < background_slot_end
        }));
        assert!(texture_slots.contains(&(tja_skin::GameplaySpriteTexture::Bar as u8)));
        assert!(texture_slots.contains(&(tja_skin::GameplaySpriteTexture::Notes as u8)));

        let mut pixels = vec![0; 1920 * 1080];
        {
            let skin = session
                .skin
                .as_ref()
                .expect("the bundled OpenTaiko gameplay skin loaded");
            let mut frame = Frame::new(&mut pixels, 1920, 1080);
            draw_skin_notes(
                &mut frame,
                &snapshot.layout,
                skin,
                snapshot.skin_notes.as_ref(),
                snapshot.t,
                snapshot.scale,
                snapshot.scene.combo,
                snapshot.note_animation_phase,
                snapshot.combo_milestone_elapsed_ms,
                false,
            );
        }
        let yellow_roll_pixels = pixels
            .iter()
            .filter(|&&pixel| {
                let red = (pixel >> 16) & 0xFF;
                let green = (pixel >> 8) & 0xFF;
                let blue = pixel & 0xFF;
                red > 220 && green > 120 && blue < 80
            })
            .count();
        assert!(
            yellow_roll_pixels > 1000,
            "expected the OpenTaiko yellow roll body, found {yellow_roll_pixels} pixels"
        );

        // Keep the real authored roll and every other visible chart sprite in
        // the production note pass across the frames that previously exposed
        // a lane-worker native abort on Android device.
        for time_ms in [69_520.0_f64, 69_880.0, 70_500.0, 71_200.0] {
            session.report_played((time_ms * 48_000.0 / 1000.0).round() as u64);
            let sample = session.render_snapshot(1920, 1080);
            pixels.fill(0);
            let skin = session
                .skin
                .as_ref()
                .expect("bundled gameplay skin stays loaded");
            let mut frame = Frame::new(&mut pixels, 1920, 1080);
            draw_skin_notes(
                &mut frame,
                &sample.layout,
                skin,
                sample.skin_notes.as_ref(),
                sample.t,
                sample.scale,
                sample.scene.combo,
                sample.note_animation_phase,
                sample.combo_milestone_elapsed_ms,
                false,
            );
        }

        let skin = session
            .skin
            .as_ref()
            .expect("bundled OpenTaiko gameplay skin stays loaded");
        let course = session.engine.course();
        let current_branch = session.engine.current_branch();
        let source_note = course
            .notes
            .iter()
            .find(|note| note.time_ms == roll.start_ms && note.kind == roll.kind)
            .expect("roll sprite source note remains in the selected course");
        let end = source_note.roll_end.expect("MADA roll has an end chip");
        let mut tail_note = source_note.clone();
        tail_note.time_ms = end.time_ms;
        tail_note.bpm = end.bpm;
        tail_note.scroll = end.scroll;
        tail_note.scroll_y = end.scroll_y;
        tail_note.scroll_mode = end.scroll_mode;
        tail_note.scroll_position = end.scroll_position;
        tail_note.sudden = end.sudden;
        tail_note.sudden_move_ms = end.sudden_move_ms;
        tail_note.scroll_direction = end.scroll_direction;

        let mut roll_pixels = vec![0; 1920 * 1080];
        for time_ms in [68_960.0, 69_520.0, 69_880.0, 70_500.0] {
            roll_pixels.fill(0);
            let head = note_position(
                &snapshot.layout,
                course,
                source_note,
                time_ms,
                current_branch,
            );
            let tail = note_position(
                &snapshot.layout,
                course,
                &tail_note,
                time_ms,
                current_branch,
            );
            let mut frame = Frame::new(&mut roll_pixels, 1920, 1080);
            assert!(skin.draw_roll_note(
                &mut frame,
                roll.kind,
                0,
                head,
                tail,
                skin.notes_cell_h as f32 * snapshot.scale / 2.0,
                true,
            ));
        }
    }

    #[test]
    fn generic_balloon_snaps_to_judge_line_while_active() {
        let note = SkinNote {
            kind: tja_core::NoteType::Balloon,
            x: 200.0,
            y: 300.0,
            fixed_senote: None,
            roll_tail: Some((500.0, 600.0)),
            roll_body_visible: true,
            start_ms: 1000.0,
            end_ms: 2000.0,
            velocity: (0.0, 0.0),
        };
        let layout = GameplayLayout::default();
        assert_eq!(skin_note_origin(&note, &layout, 900.0), (200.0, 300.0));
        assert_eq!(
            skin_note_origin(&note, &layout, 1500.0),
            (layout.judge_x, layout.note_y)
        );
        assert_eq!(skin_note_origin(&note, &layout, 2000.0), (500.0, 600.0));
    }

    #[test]
    fn fill_produces_pcm16_samples() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        let mut out = vec![0i16; 4800];
        assert_eq!(session.fill(&mut out), 2400);
        assert!(out.iter().any(|v| *v != 0), "bgm samples present");
    }

    #[test]
    fn android_audio_block_uses_preallocated_mix_workspace() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        let capacity = session.mix_scratch.capacity();
        let mut out = vec![0i16; ANDROID_AUDIO_BLOCK_SAMPLES];
        session.fill(&mut out);
        session.fill(&mut out);
        assert_eq!(session.mix_scratch.capacity(), capacity);
    }

    #[test]
    fn audio_playhead_advances_game_without_rendering() {
        let mut session =
            Session::new_with_skin(CHART, "", Some(bgm()), None, None, 0.0, None, true).unwrap();
        session.report_played(48_000 * 4);
        assert_eq!(session.result().perfect, 4);
        assert!(session.finished());
    }

    #[test]
    fn only_the_selected_branch_measure_line_is_rendered() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n#BRANCHSTART p,50,70\n#N\n1,\n#E\n2,\n#M\n3,\n#BRANCHEND\n#END\n";
        let mut session =
            Session::new_with_skin(chart, "", Some(bgm()), None, None, 0.0, None, true).unwrap();
        let branch_start_ms = session.engine.course().branch_points[0].time_ms;
        let played_frames = (branch_start_ms * 48_000.0 / 1000.0).round() as u64;
        session.report_played(played_frames);
        assert_eq!(session.engine.branch_choices(), &[2]);

        let snapshot = session.render_snapshot(1920, 1080);
        assert_eq!(snapshot.scene.bars.len(), 1);
    }

    #[test]
    fn mada_saitama_branch_bars_follow_the_autoplay_path() {
        let mada = tja_core::decode(include_bytes!(
            "../../difftest/fixtures/real_mada_saitama_2000.tja"
        ));
        let mut session = Session::new_with_skin_course(
            &mada,
            "",
            Some(bgm()),
            None,
            None,
            0.0,
            None,
            true,
            Some(3),
        )
        .unwrap();
        let course = session.engine.course();
        let branch_point = course
            .branch_points
            .iter()
            .find(|point| {
                let mut counts = [0usize; 3];
                for bar in course
                    .bars
                    .iter()
                    .filter(|bar| bar.segment_index == point.segment_index)
                {
                    if (0..=2).contains(&bar.branch) {
                        counts[bar.branch as usize] += 1;
                    }
                }
                counts.iter().all(|count| *count > 0)
            })
            .cloned()
            .expect("MADA has a branch section with a measure line in each path");

        let played_frames = ((branch_point.time_ms + 1.0) * 48_000.0 / 1000.0).round() as u64;
        session.report_played(played_frames);
        let selected = session.engine.branch_choices()[branch_point.segment_index as usize];
        let snapshot = session.render_snapshot(1920, 1080);
        let layout = GameplayLayout::default();
        let all_visible_bars = session
            .engine
            .course()
            .bars
            .iter()
            .filter(|bar| {
                bar.visible
                    && (-200.0..layout.resolution_x + 200.0).contains(&bar_x(
                        &layout,
                        session.engine.course(),
                        bar,
                        snapshot.t,
                        selected,
                    ))
            })
            .count();
        let expected_visible_bars = session
            .engine
            .course()
            .bars
            .iter()
            .filter(|bar| {
                bar.visible
                    && session
                        .engine
                        .is_branch_event_active(bar.branch, bar.segment_index)
                    && (-200.0..layout.resolution_x + 200.0).contains(&bar_x(
                        &layout,
                        session.engine.course(),
                        bar,
                        snapshot.t,
                        selected,
                    ))
            })
            .count();
        let first_segment_bars_in_view = session
            .engine
            .course()
            .bars
            .iter()
            .filter(|bar| {
                bar.visible
                    && bar.segment_index == branch_point.segment_index
                    && bar.branch >= 0
                    && (-200.0..layout.resolution_x + 200.0).contains(&bar_x(
                        &layout,
                        session.engine.course(),
                        bar,
                        snapshot.t,
                        selected,
                    ))
            })
            .count();
        assert!(first_segment_bars_in_view >= 3);
        assert!(all_visible_bars >= expected_visible_bars + 2);
        assert_eq!(snapshot.scene.bars.len(), expected_visible_bars);
    }

    #[test]
    fn fallback_circle_paints_pure_note_colour() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        session.report_played(48_000); // 1.0s: first note at the judge line
        let mut px = vec![0u32; 640 * 360];
        session.render(&mut px, 640, 360);
        let reds = px.iter().filter(|&&p| p == 0xFFE63C28).count();
        assert!(
            reds > 50,
            "fallback don circle should paint pure red pixels"
        );
    }

    #[test]
    fn timestamped_input_reaches_the_audio_playhead() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
        let event = InputEvent::new(InputKind::DonLeft, Timestamp::default());

        assert_eq!(session.input_event(event, timeline), Some(Judge::Perfect));
    }

    #[test]
    fn open_taiko_unimplemented_effects_are_retained_as_session_diagnostics() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#BGAON 0\n#CAMVMOVESTART 1,2,100\n1111,\n#END\n";
        let session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        assert_eq!(
            session
                .unsupported_commands()
                .iter()
                .map(|warning| (warning.command.as_str(), warning.line_no))
                .collect::<Vec<_>>(),
            vec![("#BGAON", 4), ("#CAMVMOVESTART", 5)]
        );
        assert_eq!(session.engine.course().notes.len(), 4);
    }

    #[test]
    fn audio_timestamped_judgements_are_independent_of_render_refresh_rate() {
        fn play_with_refresh_rate(refresh_rate_hz: u64) -> tja_core::PlayResultTja {
            let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 0.017\n1111,\n#END\n";
            let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
            let base_nanos = 1_000_000_000u64;
            let note_times_ms = [17u64, 517, 1_017, 1_517];
            let mut next_note = 0usize;
            let mut next_frame = 0u64;

            loop {
                let frame_nanos = base_nanos + next_frame * 1_000_000_000 / refresh_rate_hz;
                let input_sample_nanos = note_times_ms
                    .get(next_note)
                    .map(|&time_ms| base_nanos + (time_ms + 2) * 1_000_000);
                if frame_nanos > base_nanos + 2_500_000_000
                    && input_sample_nanos
                        .is_none_or(|sample_nanos| sample_nanos > base_nanos + 2_500_000_000)
                {
                    break;
                }

                if input_sample_nanos.is_some_and(|sample_nanos| sample_nanos <= frame_nanos) {
                    let note_time_ms = note_times_ms[next_note];
                    let event_nanos = base_nanos + note_time_ms * 1_000_000;
                    let sample_nanos = event_nanos + 2_000_000;
                    let played_frames = (note_time_ms + 2) * 48;
                    session.report_played(played_frames);
                    assert_eq!(
                        session.input_event_at_nanos_with_audio_head(
                            InputKind::DonRight,
                            event_nanos,
                            sample_nanos,
                            played_frames,
                        ),
                        Some(Judge::Perfect),
                        "render rate {refresh_rate_hz} Hz at note {note_time_ms} ms"
                    );
                    next_note += 1;
                } else {
                    let elapsed_nanos = frame_nanos - base_nanos;
                    session.report_played(elapsed_nanos * 48_000 / 1_000_000_000);
                    let _ = session.render_snapshot(320, 180);
                    next_frame += 1;
                }
            }

            session.report_played(48_000 * 3);
            session.result()
        }

        let expected = play_with_refresh_rate(60);
        assert_eq!(expected.perfect, 4);
        assert_eq!(expected.good, 0);
        assert_eq!(expected.bad, 0);
        for refresh_rate_hz in [90, 120, 144] {
            assert_eq!(
                play_with_refresh_rate(refresh_rate_hz),
                expected,
                "judgement result changed at {refresh_rate_hz} Hz"
            );
        }
    }

    #[test]
    fn input_timestamp_maps_back_from_the_sampled_audio_head() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1.0\n1,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        // Playback head was sampled at 1005 ms; the event itself occurred at
        // 1000 ms, so convert it to frame 48,000 rather than assigning frame
        // 48,240 to the older MotionEvent timestamp.
        assert_eq!(
            session.input_event_at_nanos_with_audio_head(
                InputKind::DonLeft,
                1_000_000_000,
                1_005_000_000,
                48_240,
            ),
            Some(Judge::Perfect)
        );
    }

    #[test]
    fn audio_timestamped_opposite_side_taps_complete_kadon_with_submillisecond_precision() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\nG,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        assert_eq!(
            session.input_event_at_nanos_with_audio_head(
                InputKind::DonLeft,
                1_000_000_000,
                1_000_000_000,
                0,
            ),
            None
        );
        assert_eq!(
            session.input_event_at_nanos_with_audio_head(
                InputKind::KaRight,
                1_049_500_000,
                1_049_500_000,
                2_376,
            ),
            Some(Judge::Perfect)
        );
        assert_eq!(session.result().perfect, 1);
    }

    #[test]
    fn submillisecond_os_timestamp_is_preserved_in_replay_frames() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1.0\n1,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        session.start_replay_recording();
        assert_eq!(
            session.input_event_at_nanos_with_audio_head(
                InputKind::DonLeft,
                1_000_500_000,
                1_001_000_000,
                48_048,
            ),
            Some(Judge::Perfect)
        );
        let replay = session.take_replay().unwrap();
        assert_eq!(replay.events()[0].audio_frame, 48_024);
    }

    #[test]
    fn replay_records_audio_frames_and_replays_matching_chart() {
        let mut recorder = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        recorder.start_replay_recording();
        let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
        let event = InputEvent::new(InputKind::DonLeft, Timestamp::default());
        assert_eq!(recorder.input_event(event, timeline), Some(Judge::Perfect));

        let replay = recorder.take_replay().unwrap();
        assert_eq!(replay.events(), &[ReplayEvent::new(0, InputKind::DonLeft)]);

        let mut different_chart = Session::new(
            "BPM:120\nCOURSE:Oni\n#START\n2222,\n#END\n",
            "",
            Some(bgm()),
            None,
            None,
            0.0,
        )
        .unwrap();
        assert!(!different_chart.load_replay(replay.clone()));

        let mut player = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        assert!(player.load_replay(replay));
        let mut pixels = vec![0u32; 640 * 360];
        player.render(&mut pixels, 640, 360);
        assert_eq!(player.result().perfect, 1);
    }

    #[test]
    fn replay_song_frame_ignores_different_device_lead_in() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1.0\n1,\n#END\n";
        let mut recorder = Session::new(chart, "", Some(bgm()), None, None, 2000.0).unwrap();
        recorder.start_replay_recording();
        recorder.report_played(144_000); // heard song time = 1.0s
        let timeline = AudioTimeline::new(Timestamp::from_millis(3000), 144_000, 48_000).unwrap();
        assert_eq!(
            recorder.input_event(
                InputEvent::new(InputKind::DonLeft, Timestamp::from_millis(3000)),
                timeline,
            ),
            Some(Judge::Perfect)
        );
        let replay = recorder.take_replay().unwrap();
        assert_eq!(
            replay.events(),
            &[ReplayEvent::new(48_000, InputKind::DonLeft)]
        );

        let mut player = Session::new(chart, "", Some(bgm()), None, None, 500.0).unwrap();
        assert!(player.load_replay(replay));
        player.report_played(72_000); // same song time with a shorter lead-in
        assert_eq!(player.result().perfect, 1);
    }

    #[test]
    fn os_timestamp_anchor_tracks_later_input_on_audio_time() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();

        assert_eq!(
            session.input_event_at_millis(InputKind::DonLeft, 1_000),
            Some(Judge::Perfect)
        );
        assert_eq!(
            session.input_event_at_millis(InputKind::DonLeft, 1_500),
            Some(Judge::Perfect)
        );
    }
}
