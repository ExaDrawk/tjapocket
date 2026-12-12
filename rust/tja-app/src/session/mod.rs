//! Gameplay session: engine + mixer + audio clock + slice renderer, bound
//! together behind a small state machine the platform shell drives.

use crate::skin_audio;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tja_audio::{AudioClock, DecodedAudio, Mixer};

/// `audio` at `percent` of its level (results_dan's `SetVolumePercent`; the skin's volumes are 0..=100).
fn scale_volume(audio: Arc<DecodedAudio>, percent: f32) -> Arc<DecodedAudio> {
    let gain = (percent / 100.0).clamp(0.0, 1.0);
    let mut scaled = (*audio).clone();
    for sample in &mut scaled.samples {
        *sample *= gain;
    }
    Arc::new(scaled)
}
use tja_core::model::UnsupportedTjaCommand;
use tja_core::{
    ChartFingerprint, GameEngine, GameSettings, Judge, JudgeEvent, NoteState, NoteType, Replay,
    ReplayEvent,
};
use tja_input::{AudioTimeline, InputEvent, InputKind, Timestamp};

use tja_render::{
    bar_x, draw_gameplay, note_position, FlyingNoteDraw, Frame, GameplayLayout, HitEffectDraw,
    SceneState,
};

mod create;
mod frame;
mod input;
mod play;
mod render;

pub use render::dan_panel_visible;
pub use render::{GameplayBackgroundSpriteWriter, GameplayRenderer, LaneRenderer};

#[cfg(test)]
use render::draw_skin_notes;

use render::{
    option_note_is_visible, regular_gauge_is_visible, render_lane_overlay_frame, skin_note_origin,
    tower_floor_state, valid_result_prewarm_size, LaneOverlayFrame,
};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "training_tests.rs"]
mod training_tests;

fn gameplay_layout_defaults_for_skin(dir: &std::path::Path) -> Option<GameplayLayout> {
    if dir.join("TjaPocketGameplay.ini").is_file() {
        return None;
    }
    let config = tja_skin::config::SkinConfig::load(dir).ok()?;
    let mut layout = GameplayLayout::default();
    (layout.resolution_x, layout.resolution_y) = config.resolution();
    if !layout.resolution_x.is_finite()
        || !layout.resolution_y.is_finite()
        || layout.resolution_x <= 0.0
        || layout.resolution_y <= 0.0
    {
        return None;
    }
    let (note_w, note_h) = config.size2("Game_Notes_Size", (195, 195));
    let (note_w, note_h) = (note_w.max(1), note_h.max(1));
    layout.judge_x = config.int2("Game_ScrollField_X", layout.judge_x as i32) as f32;
    layout.note_y = config.int2("Game_ScrollField_Y", layout.note_y as i32) as f32;
    layout.lane_y = config.int2("Game_Lane_Y", layout.lane_y as i32) as f32;
    layout.judge_frame_x = layout.judge_x + note_w as f32 / 2.0;
    layout.judge_frame_y = layout.note_y + note_h as f32 / 2.0;
    layout.px_per_beat = config.int2("Game_Notes_Interval", 960).max(1) as f32 / 4.0
        * (layout.resolution_x / 1280.0);
    layout.note_radius = note_w as f32 / 2.0;
    layout.big_note_radius = layout.note_radius;

    // The mobile drum uses the 1920x1080 reference geometry when the skin has
    // no TjaPocket layout. Scale it with the skin's authored coordinate space.
    let scale_x = layout.resolution_x / 1920.0;
    let scale_y = layout.resolution_y / 1080.0;
    layout.drum_cx *= scale_x;
    layout.drum_cy *= scale_y;
    layout.drum_radius *= scale_x.min(scale_y);
    Some(layout)
}

const FLYING_NOTE_DURATION_MS: f64 = 560.0;
const HIT_EFFECT_DURATION_MS: f64 = 408.0;
const ANDROID_AUDIO_BLOCK_SAMPLES: usize = 256 * 2;
const MTAIKO_PAD_BRIGHTNESS_STEPS: u8 = 8;
const MTAIKO_FRAME_DURATION_MS: f64 = 20.0;
pub const NOTE_SPRITE_STRIDE: usize = tja_skin::GameplaySpriteDraw::FLOAT_COUNT;
const GPU_NOTE_VELOCITY_WINDOW_MS: f64 = 16.0;
const BAR_INDEX_GUARD_PX: f64 = 4.0;
const MAX_BAR_RANGE_GROUPS: usize = 128;

fn mtaiko_pad_brightness(now_ms: f64, hit_ms: f64) -> u8 {
    let elapsed_ms = now_ms - hit_ms;
    let lifetime_ms = f64::from(MTAIKO_PAD_BRIGHTNESS_STEPS) * MTAIKO_FRAME_DURATION_MS;
    if !(0.0..lifetime_ms).contains(&elapsed_ms) {
        return 0;
    }
    let elapsed_frames = (elapsed_ms / MTAIKO_FRAME_DURATION_MS).floor() as u8;
    MTAIKO_PAD_BRIGHTNESS_STEPS.saturating_sub(elapsed_frames)
}

fn lane_flash_opacity(now_ms: f64, hit_ms: f64, terminal_seen: &mut bool) -> u8 {
    let elapsed = now_ms - hit_ms;
    if !elapsed.is_finite() || elapsed < 0.0 || *terminal_seen {
        return 0;
    }
    let counter = elapsed.floor().min(100.0) as u32;
    // LaneFlash draws the terminal counter once, even after a skipped frame.
    *terminal_seen = counter == 100;
    (((150 - counter) * 255) / 100).min(255) as u8
}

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
    fireworks: bool,
}

struct HitImpact {
    time_ms: f64,
    good: bool,
    big: bool,
    small_final_seen: bool,
    big_final_seen: bool,
    face_final_seen: bool,
}

struct RunnerFlight {
    start: f64,
    ticks: u64,
    draw: tja_render::RunnerDraw,
}

fn set_visual_scroll(course: &mut tja_core::TjaCourse, fixed_bpm: f64, fixed_scroll: f64) {
    if fixed_bpm <= 0.0 && fixed_scroll <= 0.0 {
        return;
    }
    let apply = |note: &mut tja_core::model::TjaNote| {
        if fixed_bpm > 0.0 {
            note.bpm = fixed_bpm;
        }
        note.scroll = if fixed_bpm > 0.0 {
            1.0
        } else {
            fixed_scroll as f32
        };
        note.scroll_y = 0.0;
        note.scroll_mode = tja_core::ScrollMode::Normal;
        if fixed_bpm > 0.0 {
            note.scroll_direction = 0;
            note.sudden = false;
            note.sudden_show_ms = f64::INFINITY;
            note.sudden_move_ms = f64::INFINITY;
        }
        if let Some(end) = &mut note.roll_end {
            if fixed_bpm > 0.0 {
                end.bpm = fixed_bpm;
                end.scroll_direction = 0;
                end.sudden = false;
            }
            end.scroll = note.scroll;
            end.scroll_y = 0.0;
            end.scroll_mode = tja_core::ScrollMode::Normal;
        }
    };
    course.notes.iter_mut().for_each(&apply);
    course.branch_notes.iter_mut().flatten().for_each(&apply);
    course
        .branch_segments
        .iter_mut()
        .flat_map(|segment| segment.iter_mut().flatten())
        .for_each(&apply);
    for bar in &mut course.bars {
        if fixed_bpm > 0.0 {
            bar.bpm = fixed_bpm;
        }
        bar.scroll = if fixed_bpm > 0.0 {
            1.0
        } else {
            fixed_scroll as f32
        };
        bar.scroll_mode = tja_core::ScrollMode::Normal;
    }
}

#[derive(Default)]
struct Training {
    animation_epoch: Option<Instant>,
    enabled: bool,
    paused: bool,
    rate: f64,
    measure: usize,
    preview_ms: Option<f64>,
    playback_start_ms: f64,
    scroll_from: f64,
    scroll_ms: f64,
    scroll_start: Option<Instant>,
    scroll_speed: f64,
    measures: Vec<f64>,
    bookmarks: Vec<usize>,
    furthest: f64,
    branch: i32,
    original_course: Option<tja_core::TjaCourse>,
    fixed_bpm: f64,
    fixed_scroll: f64,
    base_bpm: f64,
}

/// An OpenTaiko per-second autoplay setting (`RollsPerSec`, `BalloonHitsPerSec`)
/// read from `key`, clamped to its option range. A missing key takes the OpenTaiko default.
fn per_sec_setting(
    settings: &PlayerSettings,
    key: &str,
    default: i32,
    range: &std::ops::RangeInclusive<i32>,
) -> i32 {
    settings
        .number(
            key,
            f64::from(default),
            f64::from(*range.start()),
            f64::from(*range.end()),
        )
        .round() as i32
}

fn rolls_per_sec_setting(settings: &PlayerSettings) -> i32 {
    per_sec_setting(
        settings,
        "user_rolls_per_sec",
        tja_core::engine::OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC,
        &tja_core::engine::OPEN_TAIKO_ROLLS_PER_SEC_RANGE,
    )
}

fn balloon_hits_per_sec_setting(settings: &PlayerSettings) -> i32 {
    per_sec_setting(
        settings,
        "user_balloon_hits_per_sec",
        tja_core::engine::OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC,
        &tja_core::engine::OPEN_TAIKO_BALLOON_HITS_PER_SEC_RANGE,
    )
}

struct PlayerSettings<'a>(HashMap<&'a str, &'a str>);

impl<'a> PlayerSettings<'a> {
    fn parse(layout: &'a str) -> Self {
        Self(
            layout
                .lines()
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.trim(), value.trim()))
                .collect(),
        )
    }

    fn value(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).copied()
    }

    fn finite_number(&self, key: &str) -> Option<f64> {
        self.value(key)?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    }

    fn number(&self, key: &str, default: f64, min: f64, max: f64) -> f64 {
        self.finite_number(key).unwrap_or(default).clamp(min, max)
    }

    fn scoring(&self) -> tja_core::ScoringRules {
        let enabled = |key| self.number(key, 0.0, 0.0, 1.0) != 0.0;
        tja_core::ScoringRules {
            combo_bonus: enabled("user_score_combo"),
            big_bonus: enabled("user_score_big"),
            gogo_bonus: enabled("user_score_gogo"),
            legacy_roll: enabled("user_score_roll"),
        }
    }

    fn custom_judge_windows(&self) -> Option<(f64, f64, f64)> {
        if self.number("user_judge_custom", 0.0, 0.0, 1.0) == 0.0 {
            return None;
        }
        let great = self.number("user_judge_great", 25.0, 1.0, 2000.0);
        let good = self.number("user_judge_good", 75.0, great, 2000.0);
        let bad = self.number("user_judge_bad", 108.0, good, 2000.0);
        Some((great, good, bad))
    }

    fn fixed_scroll(&self) -> (f64, f64) {
        let bpm = self.number("user_fixed_bpm", 0.0, 0.0, 2000.0);
        let scroll = if bpm == 0.0 {
            self.number("user_training_fixed_scroll", 0.0, 0.0, 200.0)
        } else {
            0.0
        };
        (bpm, scroll)
    }
}

pub struct Session {
    training: Training,
    runners: Vec<RunnerFlight>,
    skin_scene: tja_skin::scene::SkinScene,
    engine: GameEngine,
    layout: GameplayLayout,
    visible_bar_index: VisibleBarIndex,
    /// Scroll-speed multiplier applied to the raw layout spacing at creation.
    applied_scroll_factor: f32,
    /// Normal-play fixed visual scroll state; training carries its own.
    fixed_scroll_active: bool,
    fixed_bpm: f64,
    fixed_scroll: f64,
    base_px_per_beat: f32,
    branch_bar_flags: Vec<bool>,
    auto_senotes: std::collections::HashMap<(i32, u32), i32>,
    visible_bar_candidates: Vec<usize>,
    mixer: Mixer,
    dan_audio: Option<DanAudioLoader>,
    /// The dan songs whose WAVE could not be loaded, in order; the play continues without them
    /// (0.7.0.7 leaves the sound null, CTja.cs:781-796), and the names feed one notice per play.
    dan_audio_missing: Vec<String>,
    /// The one notice of this play has been taken (`take_dan_audio_warning`).
    dan_audio_warning_shown: bool,
    clock: AudioClock,
    // Hit sounds are immutable and shared by active voices. Keeping the
    // decoded buffers behind Arc avoids cloning their PCM on every touch.
    se_don: Option<Arc<DecodedAudio>>,
    se_kat: Option<Arc<DecodedAudio>>,
    se_balloon: Option<Arc<DecodedAudio>>,
    se_kusudama: Option<Arc<DecodedAudio>>,
    se_kusudama_miss: Option<Arc<DecodedAudio>>,
    se_bomb: Option<Arc<DecodedAudio>>,
    se_adlib: Option<Arc<DecodedAudio>>,
    se_clap: Option<Arc<DecodedAudio>>,
    /// `Dan_Cert`'s `Sounds/Dan/Section`, `Section_First` and `Failed`.
    se_dan_section: Option<Arc<DecodedAudio>>,
    se_dan_section_first: Option<Arc<DecodedAudio>>,
    se_dan_failed: Option<Arc<DecodedAudio>>,
    se_volume: f32,
    external_drums: bool,
    drum_requests: Vec<(bool, f32, u64)>,
    drum_input_ns: u64,
    base_song_volume: f32,
    base_se_volume: f32,
    music_volume: f32,
    note_offset_ms: f64,
    judge_offset: f32,
    voice_enabled: bool,
    combo_voices: std::collections::BTreeMap<i64, Arc<DecodedAudio>>,
    combo_voice_triggers: u32,
    combo_balloon: Option<(i64, f64)>,
    _result_best_score_voice: Option<Arc<DecodedAudio>>,
    result_bgm_intro: Option<Arc<DecodedAudio>>,
    result_bgm: Option<Arc<DecodedAudio>>,
    result_sounds: [Option<Arc<DecodedAudio>>; 7],
    result_sound_mask: u16,
    /// results_dan's sounds by skin file name (a dan play only).
    dan_result_sounds: Vec<(String, Arc<DecodedAudio>)>,
    result_presentation_held: bool,
    /// Debug builds hold the result presentation clock at this many ms since
    /// the result screen appeared (`debugFreezeSceneMs`), for device captures.
    debug_scene_ms: Option<f64>,
    /// Debug builds render the chart exactly at this millisecond
    /// (`debugFreezeChartMs`) instead of stopping on the first frame past it.
    debug_chart_ms: Option<f64>,
    /// The frozen chart time already applied to the engine, so one capture
    /// frame is judged once.
    debug_chart_applied: Option<f64>,
    /// Debug builds force the dan result page (1 = verdict, 2 = details).
    debug_result_page: Option<u8>,
    roll_hud_event: Option<(u32, i64, f64, f64)>,
    balloon_actor_event: Option<(tja_core::NoteType, usize, f64)>,
    kusudama_result: Option<tja_render::KusudamaDraw>,
    kusudama_starts: HashMap<u32, f64>,
    /// OpenTaiko skin sprites; circles are used when absent.
    skin: Option<tja_skin::GameSkin>,
    /// Result screen skin, loaded alongside the game skin.
    result_skin: Option<tja_skin::ResultSkin>,
    ending_skin: Option<tja_skin::ending::EndingSkin>,
    ending_duration_ms: f64,
    ending_sounds: HashMap<&'static str, Arc<DecodedAudio>>,
    /// Load failure reason, surfaced through JNI diagnostics.
    skin_error: Option<String>,
    /// OpenTaiko-known chart effects that this runtime still cannot reproduce.
    unsupported_commands: Vec<UnsupportedTjaCommand>,
    frame_counter: u32,
    last_hit_frame: u32,
    /// Judge popup currently animating (row, start render frame).
    judge_anim: Option<(usize, f64)>,
    judge_queue: Vec<(usize, f64)>,
    /// Song-clock time at which the current GOGO lane reveal began.
    /// Audio time at which the result screen first became available.
    result_start_ms: Option<f64>,
    result_wall_start: Option<Instant>,
    result_bgm_started: bool,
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
    /// Live Android input has been dispatched through this song time. Audio
    /// and note positions continue during UI stalls; irreversible judgements
    /// must wait for the input receiver to catch up. None is the host/replay path.
    input_dispatch_ms: Option<f64>,
    input_received: u64,
    max_input_age_ms: f64,
    song_title: String,
    song_genre: String,
    auto_play: bool,
    previous_dan_status: Option<tja_core::DanExamStatus>,
    notes_pack: Option<u32>,
    judges_pack: Option<u32>,
    selected_course_index: i32,
    displayed_score: u64,
    score_add_value: u64,
    score_add_start_ms: f64,
    score_pulse_start_ms: Option<f64>,
    score_rank_start_ms: [Option<f64>; 7],
    combo_for_animation: u32,
    combo_animation: tja_render::ComboAnimation,
    combo_milestone_start_ms: Option<f64>,
    taiko_pad_visual_hit_ms: [f64; 4],
    auto_right_hand: bool,
    lane_flash_hit_ms: [f64; 3],
    lane_flash_terminal_seen: [bool; 3],
    judge_events: Vec<JudgeEvent>,
    /// The 1P character's cues drained from the engine this frame, in order (applied to the skin's character).
    chara_cues: Vec<tja_core::CharaCueEvent>,
    character_misses: u32,
    flying_hits: Vec<FlyingHit>,
    hit_impacts: Vec<HitImpact>,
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
    /// BGMOVIE / #BGA videos, following the chart clock.
    video: crate::gameplay_video::GameplayVideo,
}

struct DanAudioLoader {
    requests: std::sync::mpsc::Sender<(u64, std::path::PathBuf)>,
    responses: std::sync::mpsc::Receiver<(u64, Result<DecodedAudio, String>)>,
    remaining: std::collections::VecDeque<(u64, std::path::PathBuf)>,
    waiting: bool,
    scheduled: bool,
    error: Option<String>,
}

impl DanAudioLoader {
    fn new(
        tasks: std::collections::VecDeque<(u64, std::path::PathBuf)>,
        sample_rate: u32,
        rate: f64,
    ) -> Self {
        let (requests, task_rx) = std::sync::mpsc::channel::<(u64, std::path::PathBuf)>();
        let (result_tx, responses) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((frame, path)) = task_rx.recv() {
                let audio = std::fs::read(&path)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| {
                        tja_audio::decode_owned_audio(bytes).map_err(|error| error.to_string())
                    })
                    .map(|audio| {
                        let mut audio =
                            audio.resampled_to((sample_rate as f64 / rate).round() as u32);
                        audio.sample_rate = sample_rate;
                        audio
                    })
                    .map_err(|_| {
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    });
                if result_tx.send((frame, audio)).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            responses,
            remaining: tasks,
            waiting: false,
            scheduled: false,
            error: None,
        }
    }

    fn update(&mut self, mixer: &mut Mixer) {
        if self.scheduled && !mixer.has_scheduled_bgm() {
            self.scheduled = false;
        }
        if self.waiting {
            if let Ok((frame, result)) = self.responses.try_recv() {
                self.waiting = false;
                match result {
                    Ok(audio) => {
                        mixer.schedule_bgm(frame, audio);
                        self.scheduled = true;
                    }
                    // 0.7.0.7 keeps the other songs going when one WAVE fails (each CWAV is
                    // loaded on its own, CTja.cs:752-796): remember the first failure and
                    // move on to the next song instead of stopping the loader.
                    Err(error) => {
                        if self.error.is_none() {
                            self.error = Some(error);
                        }
                    }
                }
            }
        }
        if !self.waiting && !self.scheduled {
            if let Some(task) = self.remaining.pop_front() {
                self.waiting = self.requests.send(task).is_ok();
            }
        }
    }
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
    /// Judge frame sprite top-left: chart scroll applied, user judge offset not.
    pub judge_frame_origin: (f32, f32),
    pub end_seen: bool,
    pub result_elapsed_ms: f64,
    pub ending_elapsed_ms: Option<f64>,
    pub result: tja_core::PlayResultTja,
    pub title: Arc<String>,
    pub genre: Arc<String>,
    pub course_index: i32,
    pub course_level: i32,
    pub dan_current_segment: usize,
    pub dan_segment_count: usize,
    pub dan_segment_elapsed_ms: f64,
    /// The panel's title/genre: the dan medley song's own pair during a dan.
    pub panel_title: Arc<String>,
    pub panel_genre: Arc<String>,
    /// Live `Dan_Cert` inputs per exam row, aligned with
    /// `result.dan_exam_results` (empty outside Dan-i).
    pub dan_exam_live: Vec<tja_core::DanExamLive>,
    pub bpm: f32,
    pub note_animation_phase: i64,
    pub combo_milestone_elapsed_ms: Option<f64>,
    pub auto_play: bool,
    pub previous_dan_status: Option<tja_core::DanExamStatus>,
    pub tower_type: Option<String>,
    pub tower_current_floor: i64,
    pub tower_total_floors: i64,
    pub tower_floor_progress: f32,
    pub tower_miss_elapsed_ms: Option<f32>,
    /// `CActFIFOStart` FadeIn counter, frozen per snapshot so the CPU pixels
    /// and the hardware sprite commands draw identical curtain geometry.
    pub fifo_counter_ms: f64,
    /// The video picture this frame, if AVI is on and a clip type asks for it.
    pub video: Option<VideoSnapshot>,
}

impl RenderSnapshot {
    /// The background picture, when the video replaces the skin background
    /// (`gameplay_video::background_frame` is the one decision every render path uses).
    pub fn background_video(&self) -> Option<&tja_video::VideoFrame> {
        crate::gameplay_video::background_frame(self.video.as_ref())
    }

    /// The small window picture, drawn after the lane.
    pub fn window_video(&self) -> Option<&tja_video::VideoFrame> {
        crate::gameplay_video::window_frame(self.video.as_ref())
    }
}

/// The video picture and where it goes (`EClipDispType`, `nBGAlpha`).
#[derive(Clone)]
pub struct VideoSnapshot {
    /// The shown video's picture, when one is ready.
    pub frame: Option<tja_video::VideoFrame>,
    /// Full-screen background (`BackgroundOnly`/`Both`).
    pub background: bool,
    /// The small window at the bottom centre (`WindowOnly`/`Both`).
    pub window: bool,
    /// The lane background's opacity while the video covers the background.
    pub lane_alpha: u8,
    /// `ShowVideo`: the video layer is on, so the background layer is the video's draw (see `gameplay_video`).
    pub layer: bool,
}

#[derive(Clone, Copy)]
pub struct SkinNote {
    kind: tja_core::NoteType,
    x: f32,
    y: f32,
    fixed_senote: Option<i32>,
    roll_tint: u32,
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
        snapshot.judge_frame_origin.0,
        snapshot.judge_frame_origin.1,
        snapshot.scale,
        snapshot.t as f32,
        snapshot.judge_origin_velocity,
    )?;
    if !write_note_sprite_command(out, count, judge) {
        return None;
    }
    if let Some(fire) = skin.gogo_fire_sprite(
        snapshot.scene.gogo,
        snapshot.scene.gogo_effect,
        snapshot.scale,
    ) {
        if !write_note_sprite_command(out, count, fire) {
            return None;
        }
    }
    if let Some(face) = snapshot
        .scene
        .hit_impacts
        .last()
        .and_then(|hit| skin.hit_face_sprite(hit, snapshot.scale))
    {
        if !write_note_sprite_command(out, count, face) {
            return None;
        }
    }
    if snapshot.scene.bars.len() != snapshot.scene.bar_velocities.len() {
        return None;
    }
    for (index, (x, velocity)) in snapshot
        .scene
        .bars
        .iter()
        .zip(&snapshot.scene.bar_velocities)
        .enumerate()
    {
        let command = skin.bar_sprite_with_branch(
            *x,
            snapshot.layout.note_y,
            snapshot.scale,
            snapshot.t as f32,
            (*velocity, snapshot.judge_origin_velocity.1),
            snapshot
                .scene
                .branch_bars
                .get(index)
                .copied()
                .unwrap_or(false),
        )?;
        if !write_note_sprite_command(out, count, command) {
            return None;
        }
    }
    Some(())
}

pub(crate) fn write_note_sprite_command(
    out: &mut [f32],
    count: &mut usize,
    command: tja_skin::GameplaySpriteDraw,
) -> bool {
    if matches!(
        command.texture,
        tja_skin::GameplaySpriteTexture::KusudamaCharaBreaking
            | tja_skin::GameplaySpriteTexture::KusudamaCharaBroke
            | tja_skin::GameplaySpriteTexture::KusudamaCharaMiss
            | tja_skin::GameplaySpriteTexture::KusudamaCharaIdle
            | tja_skin::GameplaySpriteTexture::GaugeRainbow
    ) && command
        .dynamic_texture_index
        .is_some_and(|index| index >= 128)
    {
        return false;
    }
    let start = *count * NOTE_SPRITE_STRIDE;
    if start + NOTE_SPRITE_STRIDE > out.len() {
        return false;
    }
    let (source_x, source_y, source_width, source_height) = command.source;
    let (x, y, width, height) = command.destination;
    let texture_slot = command
        .dynamic_texture_index
        .map(|index| command.texture as u16 + index)
        .unwrap_or(command.texture as u16);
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
        if command.texture == tja_skin::GameplaySpriteTexture::LuaBackground {
            (command.blend_mode as u8 | ((command.flip_x as u8) << 3)) as f32
        } else {
            (command.flip_x as u8 | ((command.blend_mode as u8) << 1)) as f32
        },
    ];
    out[start..start + NOTE_SPRITE_STRIDE].copy_from_slice(&values);
    *count += 1;
    true
}

fn write_fifo_start_sprites(
    fifo: Option<&tja_skin::song_loading::FifoStart>,
    snapshot: &RenderSnapshot,
    out: &mut [f32],
    count: &mut usize,
) -> bool {
    if let Some(fifo) = fifo {
        let mut complete = true;
        fifo.visit_fade_in_draws(snapshot.fifo_counter_ms, snapshot.scale, &mut |draw| {
            if !complete || draw.opacity <= 0.0 {
                return;
            }
            let texture = match draw.texture {
                tja_skin::song_loading::FifoTexture::Fade => {
                    tja_skin::GameplaySpriteTexture::FifoFade
                }
                tja_skin::song_loading::FifoTexture::Bg => tja_skin::GameplaySpriteTexture::FifoBg,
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
            if !write_note_sprite_command(out, count, command) {
                complete = false;
            }
        });
        if !complete {
            return false;
        }
    }
    true
}

fn write_taiko_flash_sprite_commands(
    skin: &tja_skin::GameSkin,
    brightness: [u8; 4],
    scale: f32,
    out: &mut [f32],
    count: &mut usize,
) -> bool {
    let active = skin.gauge_taiko_sprite_commands(0.0, brightness, scale);
    let templates = skin.gauge_taiko_sprite_commands(0.0, [8; 4], scale);
    for (template, active) in templates[4..].iter().zip(&active[4..]) {
        let Some(mut command) = *template else {
            continue;
        };
        command.opacity = active.as_ref().map_or(0.0, |active| active.opacity);
        if !write_note_sprite_command(out, count, command) {
            return false;
        }
    }
    true
}

fn write_firework_sprite_commands(
    skin: &tja_skin::GameSkin,
    snapshot: &RenderSnapshot,
    out: &mut [f32],
    count: &mut usize,
) -> bool {
    for flight in &snapshot.scene.firework_flights {
        if !skin.visit_fireworks(flight, snapshot.scale, &mut |command| {
            write_note_sprite_command(out, count, command)
        }) {
            return false;
        }
    }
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
