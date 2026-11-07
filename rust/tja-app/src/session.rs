//! Gameplay session: engine + mixer + audio clock + slice renderer, bound
//! together behind a small state machine the platform shell drives.

use crate::skin_audio;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tja_audio::{AudioClock, DecodedAudio, Mixer};
use tja_core::model::UnsupportedTjaCommand;
use tja_core::{
    ChartFingerprint, GameEngine, GameSettings, Judge, JudgeEvent, NoteState, NoteType, Replay, ReplayEvent,
};
use tja_input::{AudioTimeline, InputEvent, InputKind, Timestamp};

use tja_render::{
    bar_x, draw_gameplay, note_position, FlyingNoteDraw, Frame, GameplayLayout, HitEffectDraw,
    SceneState,
};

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
    if !elapsed.is_finite() || elapsed < 0.0 || *terminal_seen { return 0; }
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

struct RunnerFlight { start:f64, ticks:u64, draw:tja_render::RunnerDraw }

fn set_visual_scroll(course: &mut tja_core::TjaCourse, fixed_bpm: f64, fixed_scroll: f64) {
    if fixed_bpm <= 0.0 && fixed_scroll <= 0.0 { return; }
    let apply = |note: &mut tja_core::model::TjaNote| {
        if fixed_bpm > 0.0 { note.bpm = fixed_bpm; }
        note.scroll = if fixed_bpm > 0.0 { 1.0 } else { fixed_scroll as f32 };
        note.scroll_y = 0.0;
        note.scroll_mode = tja_core::ScrollMode::Normal;
        if fixed_bpm > 0.0 {
            note.scroll_direction = 0;
            note.sudden = false;
            note.sudden_show_ms = f64::INFINITY;
            note.sudden_move_ms = f64::INFINITY;
        }
        if let Some(end) = &mut note.roll_end {
            if fixed_bpm > 0.0 { end.bpm = fixed_bpm; end.scroll_direction = 0; end.sudden = false; }
            end.scroll = note.scroll;
            end.scroll_y = 0.0;
            end.scroll_mode = tja_core::ScrollMode::Normal;
        }
    };
    course.notes.iter_mut().for_each(&apply);
    course.branch_notes.iter_mut().flatten().for_each(&apply);
    course.branch_segments.iter_mut().flat_map(|segment| segment.iter_mut().flatten()).for_each(&apply);
    for bar in &mut course.bars {
        if fixed_bpm > 0.0 { bar.bpm = fixed_bpm; }
        bar.scroll = if fixed_bpm > 0.0 { 1.0 } else { fixed_scroll as f32 };
        bar.scroll_mode = tja_core::ScrollMode::Normal;
    }
}

#[derive(Default)]
struct Training {
    animation_epoch: Option<Instant>,
    enabled: bool, paused: bool, rate: f64, measure: usize,
    preview_ms: Option<f64>,
    playback_start_ms: f64,
    scroll_from: f64, scroll_ms: f64, scroll_start: Option<Instant>, scroll_speed: f64,
    measures: Vec<f64>, bookmarks: Vec<usize>, furthest: f64, branch: i32,
    original_course: Option<tja_core::TjaCourse>, fixed_bpm: f64, fixed_scroll: f64, base_bpm: f64,
}

pub struct Session {
    training: Training,
    runners: Vec<RunnerFlight>,
    skin_scene: tja_skin::scene::SkinScene,
    engine: GameEngine,
    layout: GameplayLayout,
    visible_bar_index: VisibleBarIndex,
    branch_bar_flags: Vec<bool>,
    auto_senotes: std::collections::HashMap<(i32, u32), i32>,
    visible_bar_candidates: Vec<usize>,
    mixer: Mixer,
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
    combo_balloon:Option<(i64,f64)>,
    _result_best_score_voice: Option<Arc<DecodedAudio>>,
    result_bgm_intro: Option<Arc<DecodedAudio>>,
    result_bgm: Option<Arc<DecodedAudio>>,
    result_sounds: [Option<Arc<DecodedAudio>>; 7],
    result_sound_mask: u16,
    result_presentation_held: bool,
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
    judge_queue: Vec<(usize,f64)>,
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
    pub bpm: f32,
    pub note_animation_phase: i64,
    pub combo_milestone_elapsed_ms: Option<f64>,
    pub auto_play: bool,
    pub tower_type: Option<String>,
    pub tower_current_floor: i64,
    pub tower_total_floors: i64,
    pub tower_floor_progress: f32,
    pub tower_miss_elapsed_ms: Option<f32>,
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
    if let Some(fire) = skin.gogo_fire_sprite(snapshot.scene.gogo, snapshot.scene.gogo_effect, snapshot.scale) {
        if !write_note_sprite_command(out, count, fire) { return None; }
    }
    if let Some(face) = snapshot.scene.hit_impacts.last().and_then(|hit| skin.hit_face_sprite(hit, snapshot.scale)) {
        if !write_note_sprite_command(out, count, face) { return None; }
    }
    if snapshot.scene.bars.len() != snapshot.scene.bar_velocities.len() {
        return None;
    }
    for (index, (x, velocity)) in snapshot
        .scene
        .bars
        .iter()
        .zip(&snapshot.scene.bar_velocities).enumerate()
    {
        let command = skin.bar_sprite_with_branch(
            *x,
            snapshot.layout.note_y,
            snapshot.scale,
            snapshot.t as f32,
            (*velocity, snapshot.judge_origin_velocity.1),
            snapshot.scene.branch_bars.get(index).copied().unwrap_or(false),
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
    if matches!(command.texture,
        tja_skin::GameplaySpriteTexture::KusudamaCharaBreaking
        | tja_skin::GameplaySpriteTexture::KusudamaCharaBroke
        | tja_skin::GameplaySpriteTexture::KusudamaCharaMiss
        | tja_skin::GameplaySpriteTexture::KusudamaCharaIdle
        | tja_skin::GameplaySpriteTexture::GaugeRainbow)
        && command.dynamic_texture_index.is_some_and(|index| index >= 128) {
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

fn write_fifo_start_sprites(fifo: Option<&tja_skin::song_loading::FifoStart>, snapshot: &RenderSnapshot,
    out: &mut [f32], count: &mut usize) -> bool {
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

impl Session {
    pub fn configure_renderer(&self, renderer: &mut GameplayRenderer) {
        if let Some(skin) = renderer.skin.as_mut() { skin.configure_course(self.engine.course()); }
        if let Some(skin) = renderer.result_skin.as_mut() { skin.configure_gauge(self.engine.course().gauge_type); }
    }
    pub fn skin_scene(&self) -> &tja_skin::scene::SkinScene { &self.skin_scene }
    pub fn gameplay_display_settings(&self) -> [f32; 6] {
        let full_foreground=self.skin.as_ref().is_some_and(|skin| skin.has_kusudama_script())
            && !self.kusudama_starts.is_empty();
        [
            self.layout.resolution_x,
            self.layout.resolution_y,
            self.layout.drum_cx,
            self.layout.drum_cy,
            self.layout.drum_radius,
            if full_foreground { 1.0 } else { 0.0 },
        ]
    }

    /// Retained labels can be prepared without advancing gameplay/FIFO clocks.
    pub fn game_panel_data(&self, width: usize, height: usize) -> (String, String, f32) {
        (
            self.song_title.clone(),
            self.song_genre.clone(),
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y),
        )
    }
    pub fn game_taiko_data(&self, width: usize, height: usize) -> (i32, bool, f32) {
        (
            self.selected_course_index,
            self.auto_play,
            (width as f32 / self.layout.resolution_x).min(height as f32 / self.layout.resolution_y),
        )
    }
    /// The user judge offset in skin pixels. It moves only the judgement
    /// origin that notes align to; the judge frame sprite stays at the skin
    /// position so notes visibly cross it at the shifted x.
    fn user_judge_dx(&self, scale: f32) -> f32 {
        (self.judge_offset as f64 * self.layout.resolution_x as f64 / 1280.0).trunc() as f32 * scale
    }
    fn layout_at(&self, time_ms: f64, scale: f32) -> GameplayLayout {
        let offset = self.engine.judge_scroll_offset_at(time_ms);
        // GetJPOSCROLLX/Y convert the original 1280x720 units to skin pixels
        // with integer truncation before the final raster-density transform.
        let unit_x = self.layout.resolution_x as f64 / 1280.0;
        let scroll_dx = (offset.0 * unit_x).trunc() as f32 * scale;
        let dy = (offset.1 * self.layout.resolution_y as f64 / 720.0).trunc() as f32 * scale;
        let mut layout = self.layout.scaled(scale);
        layout.judge_x += scroll_dx + self.user_judge_dx(scale);
        layout.note_y += dy;
        // Chart-driven #JPOSSCROLL moves the whole origin including the frame;
        // the user offset must not.
        layout.judge_frame_x += scroll_dx;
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
        Self::new_with_skin_course_options(
            chart_text,
            layout_ini,
            bgm,
            se_don,
            se_kat,
            lead_in_ms,
            skin_dir,
            auto_play,
            course_index,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin_course_options(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
        course_index: Option<i32>,
        options: Option<&tja_skin::play_options::PlayOptions>,
    ) -> Result<Session, CreateError> {
        let chart_path = layout_ini.lines().filter_map(|line|line.split_once('='))
            .filter(|(key,_)|key.trim()=="chart_path").last().map(|(_,value)|value.trim()).unwrap_or("session.tja");
        let song = tja_core::parse_with(chart_text, tja_core::ParseOptions::new(chart_path))
            .map_err(|e| CreateError(format!("chart: {e}")))?;
        let unsupported_commands = song.unsupported_commands.clone();
        let player_number = |key: &str, default: f64, min: f64, max: f64| {
            layout_ini.lines().filter_map(|line| line.split_once('='))
                .filter(|(name,_)| name.trim()==key).last()
                .and_then(|(_,value)|value.trim().parse::<f64>().ok()).filter(|v|v.is_finite())
                .unwrap_or(default).clamp(min,max)
        };
        let mut resolved_options=options.cloned().unwrap_or_else(||tja_skin::play_options::PlayOptions::new(false));
        let custom=|key| {let v=player_number(key,0.,0.,20.);(v>0.).then_some(v.clamp(0.1,20.))};
        resolved_options.custom_scroll=custom("user_scroll_speed").map(|v|v as f32);
        resolved_options.custom_rate=custom("user_playback_rate");
        let training_enabled = player_number("training_mode",0.0,0.0,1.0)>0.0;
        let training_rate = resolved_options.song_speed().clamp(0.3,20.0);
        if training_enabled { resolved_options.custom_rate = Some(1.0); }
        let options=Some(&resolved_options);
        let music_volume = player_number("user_music_volume",100.0,0.0,100.0) as f32 / 100.0;
        let note_offset_ms = player_number("user_note_offset_ms",0.0,-500.0,500.0);
        let judge_offset = player_number("user_judge_offset",0.0,-250.0,250.0) as f32;
        let song_volume = song.song_volume.clamp(0, 100) as f32 / 100.0 * music_volume;
        let se_volume = song.se_volume.clamp(0, 100) as f32 / 100.0
            * player_number("user_effects_volume",100.0,0.0,100.0) as f32 / 100.0;
        let voice_enabled = options.is_none_or(|o|o.values[12]!=0);
        let chart_fingerprint = ChartFingerprint::from_chart_bytes(chart_text.as_bytes());
        let selected_position = course_index
            .and_then(|wanted| {
                song.courses
                    .iter()
                    .position(|course| course.course.index == wanted)
            })
            .or_else(|| song.courses.len().checked_sub(1))
            .ok_or_else(|| CreateError("no course".into()))?;
        let mut course = song
            .courses
            .get(selected_position)
            .cloned()
            .ok_or_else(|| CreateError("no course".into()))?;
        let selected_course_index = course.course.index;
        let base_bpm = course.bpm;
        let mut training_measures: Vec<f64> = course.bars.iter().filter(|b| b.branch<=0).map(|b|b.time_ms).collect();
        training_measures.sort_by(f64::total_cmp);
        training_measures.dedup_by(|a,b| (*a-*b).abs()<0.001);
        if training_measures.is_empty() { training_measures.push(0.0); }
        let bookmarks_key = format!("training_bookmarks_{selected_course_index}");
        let mut training_bookmarks: Vec<usize> = layout_ini.lines().filter_map(|line| line.split_once('='))
            .filter(|(key, _)| key.trim() == bookmarks_key).last()
            .into_iter().flat_map(|(_, value)| value.split(','))
            .filter_map(|value| value.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1)))
            .filter(|index| *index < training_measures.len()).collect();
        training_bookmarks.sort_unstable();
        training_bookmarks.dedup();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        if let Some(options) = options {
            crate::play_options::apply_course(&mut course, options, seed);
        }
        // Fixed visual speed changes chip/bar geometry only. Audio time, BPM
        // events, branching, judgement and score continue to use the chart clock.
        let fixed_bpm = player_number("user_fixed_bpm", 0.0, 0.0, 2000.0);
        let fixed_scroll = if fixed_bpm == 0.0 {
            player_number("user_training_fixed_scroll", 0.0, 0.0, 200.0)
        } else { 0.0 };
        let original_course = training_enabled.then(|| course.clone());
        set_visual_scroll(&mut course, if training_enabled {fixed_bpm / training_rate} else {fixed_bpm}, fixed_scroll);
        let song_title = song.title.clone();
        let song_genre = song.genre.clone().unwrap_or_default();
        let sample_rate = bgm.as_ref().map(|b| b.sample_rate).unwrap_or(48000);
        let skin_audio = |path: &str| {
            skin_dir.and_then(|dir| skin_audio::load_stage_sound(dir, path, sample_rate))
        };
        let hit_sound = |name: &str| {
            skin_dir.and_then(|dir| {
                options.and_then(|options| tja_skin::play_options::hit_sound_choices(dir).get(options.values[10] as usize).cloned())
                    .and_then(|bank| skin_audio::load_skin_audio(&bank, name, sample_rate))
                    .or_else(|| skin_audio::load_hit_sound(dir, name, sample_rate))
            })
        };
        let mut bgm = bgm.unwrap_or(DecodedAudio {
            samples: Vec::new(),
            channels: 2,
            sample_rate,
        });
        let mut layout = skin_dir
            .and_then(gameplay_layout_defaults_for_skin)
            .map(|defaults| GameplayLayout::from_ini_with_defaults(layout_ini, defaults))
            .unwrap_or_else(|| GameplayLayout::from_ini(layout_ini));
        if let Some(options) = options {
            if fixed_bpm == 0.0 { layout.px_per_beat *= options.scroll_speed(); }
            layout.stealth = options.values[1] as u8;
            let rate = options.song_speed();
            if (rate - 1.0).abs() > f64::EPSILON {
                bgm = bgm.resampled_to((sample_rate as f64 / rate).round() as u32);
                bgm.sample_rate = sample_rate;
            }
        }
        let mut engine = GameEngine::new(
            course,
            GameSettings {
                scoring: Some(tja_core::ScoringRules {
                    combo_bonus: player_number("user_score_combo", 0.0, 0.0, 1.0) != 0.0,
                    big_bonus: player_number("user_score_big", 0.0, 0.0, 1.0) != 0.0,
                    gogo_bonus: player_number("user_score_gogo", 0.0, 0.0, 1.0) != 0.0,
                    legacy_roll: player_number("user_score_roll", 0.0, 0.0, 1.0) != 0.0,
                }),
                auto_play,
                judge_big_notes: player_number("user_big_single", 1.0, 0.0, 1.0) == 0.0,
                judge_nearest: player_number("user_judge_nearest", 0.0, 0.0, 1.0) != 0.0,
                big_note_wait_ms: Some(layout.big_note_wait_ms),
                justice: options.map_or(0, |o| o.values[5] as u8),
                score_multiplier: options.map(|o| o.multipliers().0),
                windows_override: if player_number("user_judge_custom", 0.0, 0.0, 1.0) != 0.0 {
                    let great = player_number("user_judge_great", 25.0, 1.0, 2000.0);
                    let good = player_number("user_judge_good", 75.0, great, 2000.0);
                    let bad = player_number("user_judge_bad", 108.0, good, 2000.0);
                    Some((great, good, bad))
                } else { options.map(|o| {
                    let levels = [
                        (75.0, 108.0, 125.0),
                        (58.0, 108.0, 125.0),
                        (42.0, 108.0, 125.0),
                        (42.0, 75.0, 108.0),
                        (25.0, 75.0, 108.0),
                        (25.0, 58.0, 108.0),
                        (17.0, 42.0, 108.0),
                    ];
                    levels[o.values[4] as usize + if selected_course_index <= 1 { 0 } else { 2 }]
                }) },
                ..GameSettings::default()
            },
        );
        engine.start();
        let auto_senotes = tja_core::senotes::senote_rows(engine.course());
        let course=engine.course();
        let kusudama_starts: HashMap<u32, f64>=course.notes.iter().chain(course.branch_segments.iter()
            .flat_map(|segment|segment.iter().flatten()))
            .filter(|note|note.kind==tja_core::NoteType::Kusudama)
            .map(|note|(note.id,note.time_ms)).collect();

        // Every note emits at most one text judgement. Reserve once before
        // playback, including all branches, so dense/batched input cannot
        // grow the display queue inside the audio/judgement callback.
        let judge_queue_capacity = engine.course().notes.len()
            + engine.course().branch_notes.iter().map(Vec::len).sum::<usize>();
        let mut clock = AudioClock::new(sample_rate);
        clock.reset(-lead_in_ms / 1000.0);
        let mut first_branch_bars=HashMap::new();
        for (index,bar) in engine.course().bars.iter().enumerate().filter(|(_,bar)|bar.branch>=0) {
            let first=first_branch_bars.entry((bar.segment_index,bar.branch)).or_insert((bar.time_ms,index));
            if bar.time_ms<first.0 {*first=(bar.time_ms,index);}
        }
        let mut branch_bar_flags=vec![false;engine.course().bars.len()];
        for (_,index) in first_branch_bars.into_values(){branch_bar_flags[index]=true;}
        let visible_bar_index = VisibleBarIndex::new(&engine.course().bars, &layout);
        let visible_bar_candidates = Vec::with_capacity(engine.course().bars.len());

        let requested: Vec<_> = song.scene_presets.iter().map(String::as_str).collect();
        let skin_scene = skin_dir.map(|dir| tja_skin::scene::SkinScene::load_for_chart(dir, &requested, std::path::Path::new(chart_path), seed))
            .transpose().map_err(CreateError)?.unwrap_or_default();
        let mut skin_error: Option<String> = None;
        let mut skin = skin_dir.and_then(|dir| match tja_skin::GameSkin::load_with_scene(dir, &skin_scene) {
            Ok(mut s) => {
                s.configure_course(engine.course());
                eprintln!("TjaSkinAssets scene={skin_scene:?} {}",s.compatibility_asset_diagnostics());
                if let Some(options) = options { s.configure_play_options(options); }
                if !kusudama_starts.is_empty() { s.prepare_kusudama_sprite_assets(dir); }
                Some(s)
            },
            Err(e) => {
                skin_error = Some(e);
                None
            }
        });
        if training_enabled {
            if let (Some(skin),Some(dir))=(skin.as_mut(),skin_dir) {
                skin.activate_training(std::path::Path::new(dir));
            }
        }
        let result_skin = skin_dir.and_then(|dir| match tja_skin::ResultSkin::load(dir) {
            Ok(mut s) => { s.configure_gauge(engine.course().gauge_type); if let Some(options)=options {s.configure_play_options(options);} Some(s) },
            Err(e) => {
                if skin_error.is_none() {
                    skin_error = Some(e);
                }
                None
            }
        });
        let mut ending_sounds = HashMap::new();
        for mode in tja_skin::ending::EndingMode::modes_for_course(selected_course_index) {
            for &path in mode.sound_candidates() {
                if !ending_sounds.contains_key(path) {
                    if let Some(sound) = skin_audio(path) {
                        ending_sounds.insert(path, sound);
                    }
                }
            }
        }

        Ok(Session {
            runners: Vec::with_capacity(128),
            training: Training { animation_epoch:training_enabled.then(Instant::now),enabled: training_enabled, rate: if training_enabled {training_rate} else {1.0}, measures: training_measures, bookmarks: training_bookmarks, scroll_speed: if fixed_bpm > 0.0 {1.0} else {resolved_options.scroll_speed() as f64}, original_course, fixed_bpm, fixed_scroll, base_bpm,
                scroll_ms: skin_dir.and_then(|d|tja_skin::config::SkinConfig::load(d).ok()).and_then(|c|c.get("Game_Training_ScrollTime").and_then(|v|v.parse::<f64>().ok())).filter(|v|v.is_finite()).unwrap_or(350.0).clamp(0.0,10000.0), ..Default::default() },
            skin_scene,
            engine,
            layout,
            visible_bar_index,
            branch_bar_flags,
            auto_senotes,
            visible_bar_candidates,
            mixer: Mixer::new(bgm, song_volume),
            clock,
            se_don: se_don
                .map(|audio| Arc::new(audio.resampled_to(sample_rate)))
                .or_else(|| hit_sound("dong")),
            se_kat: se_kat
                .map(|audio| Arc::new(audio.resampled_to(sample_rate)))
                .or_else(|| hit_sound("ka")),
            se_balloon: skin_audio("Sounds/balloon"),
            se_kusudama: skin_audio("Sounds/Kusudama"),
            se_kusudama_miss: skin_audio("Sounds/KusudamaMiss"),
            se_bomb: skin_audio("Sounds/Bomb"),
            se_adlib: hit_sound("Adlib"),
            se_clap: hit_sound("clap"),
            se_volume,
            external_drums: false,
            drum_requests: Vec::with_capacity(64),
            drum_input_ns: 0,
            base_song_volume: song.song_volume.clamp(0,100) as f32 / 100.0,
            base_se_volume: song.se_volume.clamp(0,100) as f32 / 100.0,
            music_volume,
            note_offset_ms,
            judge_offset,
            voice_enabled,
            combo_voices: skin_dir.map(|dir|skin_audio::load_combo_voices(dir, sample_rate, judge_queue_capacity)).unwrap_or_default(),
            combo_voice_triggers: 0,
            combo_balloon:None,
            // Loaded by TextureLoader; the reference has no playback caller.
            _result_best_score_voice: skin_audio("Sounds/ResultScreen/BestScore"),
            result_bgm_intro: if selected_course_index < 5 {
                skin_audio("Sounds/BGM/Result_In")
            } else {
                None
            },
            result_bgm: match selected_course_index {
                5 => skin_audio("Sounds/Dan/Dan_Result"),
                6 => skin_audio("Sounds/Tower/Tower_Result"),
                _ => skin_audio("Sounds/BGM/Result"),
            },
            result_sounds: ["Sounds/Gauge", "Sounds/Pon", "Sounds/ScoreDon",
                "Sounds/ResultScreen/RankIn", "Sounds/ResultScreen/CrownIn",
                "Sounds/ResultScreen/Donchan_Clear", "Sounds/ResultScreen/Donchan_Miss"]
                .map(skin_audio),
            result_sound_mask: 0,
            result_presentation_held: false,
            roll_hud_event: None,
            balloon_actor_event: None,
            kusudama_result: None,
            kusudama_starts,
            skin,
            result_skin,
            ending_skin: skin_dir
                .filter(|dir| tja_skin::ending::EndingSkin::available(dir))
                .map(tja_skin::ending::EndingSkin::new),
            ending_duration_ms: if skin_dir.is_some_and(tja_skin::ending::EndingSkin::available) {
                tja_skin::ending::EndingTiming::load(skin_dir.unwrap()).total_ms()
            } else {
                0.0
            },
            ending_sounds,
            skin_error,
            unsupported_commands,
            frame_counter: 0,
            last_hit_frame: u32::MAX,
            judge_anim: None,
            judge_queue: Vec::with_capacity(judge_queue_capacity),
            result_start_ms: None,
            result_wall_start: None,
            result_bgm_started: false,
            end_seen: false,
            last_advanced_frame: u64::MAX,
            chart_fingerprint,
            replay_recording: None,
            replay_playback: None,
            input_timeline: None,
            input_dispatch_ms: None,
            input_received: 0,
            max_input_age_ms: 0.0,
            song_title,
            song_genre,
            auto_play,
            selected_course_index,
            displayed_score: 0,
            score_add_value: 0,
            score_add_start_ms: 0.0,
            score_pulse_start_ms: None,
            score_rank_start_ms: [None; 7],
            combo_for_animation: 0,
            combo_animation: tja_render::ComboAnimation::new(-lead_in_ms),
            combo_milestone_start_ms: None,
            taiko_pad_visual_hit_ms: [f64::NEG_INFINITY; 4],
            auto_right_hand: false,
            lane_flash_hit_ms: [f64::NEG_INFINITY; 3],
            lane_flash_terminal_seen: [false; 3],
            judge_events: Vec::with_capacity(32),
            character_misses: 0,
            flying_hits: Vec::with_capacity(128),
            hit_impacts: Vec::with_capacity(12),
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
        if let Some(time)=self.training.preview_ms { return time; }
        let target=self.clock.played_time() * 1000.0 * self.training.rate - self.note_offset_ms;
        if self.training.paused {
            if let Some(start)=self.training.scroll_start {
                let p=(start.elapsed().as_secs_f64()*1000.0/self.training.scroll_ms.max(0.001)).clamp(0.0,1.0);
                return self.training.scroll_from+(target-self.training.scroll_from)*(1.0-(1.0-p).powi(2)).sqrt();
            }
        }
        target
    }
    /// Seek commands require a drained Android audio pump; live options preserve the clock.
    pub fn training_command(&mut self, command: i32, value: f64) {
        if !self.training.enabled || !value.is_finite() { return; }
        if command == 18 || command == 19 {
            if !self.training.paused { return; }
            let Some(mut course) = self.training.original_course.clone() else { return; };
            self.training.fixed_bpm = if command == 18 { value.clamp(0.0, 2000.0) } else { 0.0 };
            self.training.fixed_scroll = if command == 19 { value.clamp(0.0, 200.0) } else { 0.0 };
            if self.training.fixed_bpm > 0.0 {
                self.layout.px_per_beat /= self.training.scroll_speed.max(0.1) as f32;
                self.training.scroll_speed = 1.0;
            }
            set_visual_scroll(&mut course, self.training.fixed_bpm / self.training.rate, self.training.fixed_scroll);
            self.engine.training_replace_visual_course(course);
            self.visible_bar_index = VisibleBarIndex::new(&self.engine.course().bars, &self.layout);
            self.snapshot_dirty = true;
            return;
        }
        if command==5 {
            let measure=if self.training.paused {self.training.measure} else {
                self.training.measures.partition_point(|t|*t<=self.now_ms()).saturating_sub(1)
            };
            match self.training.bookmarks.binary_search(&measure) {
                Ok(index)=>{self.training.bookmarks.remove(index);},
                Err(index)=>self.training.bookmarks.insert(index,measure),
            }
            return;
        }
        if matches!(command,8|9|10) {
            match command {
                8=> { self.auto_play=!self.auto_play; self.input_dispatch_ms=None; self.engine.training_live_options(self.auto_play,None); },
                9=> { self.training.branch=(value as i32).clamp(0,2); self.engine.training_live_options(self.auto_play,Some(self.training.branch)); },
                10=> {
                    let previous=self.training.scroll_speed.max(0.1);
                    self.training.scroll_speed=((previous*10.0).round()+value).clamp(1.0,2000.0)/10.0;
                    self.layout.px_per_beat *= (self.training.scroll_speed/previous) as f32;
                },
                _=>{}
            }
            self.snapshot_dirty=true; return;
        }
        if command==16 {
            if self.training.paused {
                let end=self.engine.course().chart_end_time_ms.max(1.0);
                let time=value.clamp(0.0,end);
                self.training.preview_ms=Some(time);
                self.training.measure=self.training.measures.partition_point(|t|*t<=time).saturating_sub(1);
                self.snapshot_dirty=true;
            }
            return;
        }
        let scroll_from=self.now_ms();
        self.training.preview_ms=None;
        if command==0 {
            let time=self.now_ms();
            self.training.measure=self.training.measures.partition_point(|t|*t<=time).saturating_sub(1);
            self.training.paused=true;
        } else if command==11 {
            self.training.playback_start_ms=scroll_from;
            self.training.paused=false;
        }
        else if !self.training.paused { return; }
        match command {
            1=>self.training.measure=(self.training.measure as i64+value as i64).clamp(0,self.training.measures.len() as i64-1) as usize,
            15=>self.training.measure=self.training.measures.partition_point(|time|*time<=value).saturating_sub(1).min(self.training.measures.len()-1),
            2=>self.training.measure=0,
            3=>self.training.measure=self.training.measures.len()-1,
            4=>{
                self.training.rate=((self.training.rate*10.0).round()+value).clamp(3.0,200.0)/10.0;
                if self.training.fixed_bpm > 0.0 {
                    if let Some(mut course)=self.training.original_course.clone() {
                        set_visual_scroll(&mut course,self.training.fixed_bpm/self.training.rate,0.0);
                        self.engine.training_replace_visual_course(course);
                        self.visible_bar_index=VisibleBarIndex::new(&self.engine.course().bars,&self.layout);
                    }
                }
            },
            6=>if let Some(m)=self.training.bookmarks.iter().rev().find(|m|self.training.measures[**m]<scroll_from-0.5) {self.training.measure=*m;},
            7=>if let Some(m)=self.training.bookmarks.iter().find(|m|self.training.measures[**m]>scroll_from+0.5) {self.training.measure=*m;},
            12=>if let Some(m)=self.training.bookmarks.iter().rev().find(|m|**m<=self.training.measure) {self.training.measure=*m;},
            13=>if let Some(m)=self.training.bookmarks.iter().find(|m|**m>=self.training.measure) {self.training.measure=*m;},
            _=>{}
        }
        self.training.scroll_from=scroll_from;
        self.training.scroll_start=if matches!(command,1|2|3) && self.training.scroll_ms>0.0 {Some(Instant::now())} else {None};
        let time=match command {
            0|11=>scroll_from,
            17=>self.training.playback_start_ms,
            _=>self.training.measures[self.training.measure],
        };
        self.training.measure=self.training.measures.partition_point(|t|*t<=time).saturating_sub(1);
        self.engine.training_seek(time,self.auto_play,self.training.branch);
        self.clock.reset((time+self.note_offset_ms)/1000.0/self.training.rate);
        self.mixer.seek_frame(((time+self.note_offset_ms).max(0.0)*self.clock.sample_rate() as f64/1000.0) as u64);
        self.last_advanced_frame=0;
        self.end_seen=false;
        self.result_start_ms=None; self.result_wall_start=None;
        self.roll_hud_event=None; self.balloon_actor_event=None; self.kusudama_result=None;
        self.kusudama_starts.clear(); self.combo_balloon=None; self.judge_anim=None;
        self.character_misses=0; self.score_rank_start_ms=[None;7];
        self.combo_animation=tja_render::ComboAnimation::new(time);
        self.runners.clear();
        self.flying_hits.clear(); self.hit_impacts.clear(); self.drum_requests.clear();
        self.judge_queue.clear(); self.score_add_value=0; self.score_pulse_start_ms=None;
        self.combo_milestone_start_ms=None; self.lane_flash_hit_ms=[f64::NEG_INFINITY;3];
        self.lane_flash_terminal_seen=[false;3];
        self.combo_for_animation=0; self.displayed_score=0;
        self.input_dispatch_ms=None;
        self.reset_input_timeline(); self.snapshot_dirty=true;
    }

    pub fn background_color(&self)->u32 { self.layout.background_color }

    pub fn judge_meter_data(&self,width: usize,height: usize)->([i64;4],f32) {
        let result=self.engine.result();
        ([result.perfect,result.good,result.bad,result.roll_hits],
            (width as f32/self.layout.resolution_x).min(height as f32/self.layout.resolution_y))
    }

    pub fn training_enabled(&self) -> bool { self.training.enabled }

    pub fn base_bpm(&self) -> f64 { self.training.base_bpm }

    pub fn training_state(&self) -> String {
        if !self.training.enabled { return "{}".into(); }
        let time=self.now_ms();
        let measure=if self.training.paused {self.training.measure} else {self.training.measures.partition_point(|t|*t<=time).saturating_sub(1)};
        let course=self.engine.course();
        let end=course.chart_end_time_ms.max(self.mixer.bgm_duration_frames() as f64*1000.0/self.clock.sample_rate() as f64).max(1.0);
        let entering = self.fifo_start.is_some() && self.fifo_start_epoch.is_none_or(|epoch|
            epoch.elapsed().as_secs_f64()*1000.0 < tja_skin::song_loading::FIFO_FADE_IN_VISUAL_MS);
        serde_json::json!({"entering":entering,"scrolling":self.training.paused && self.training.scroll_start.is_some_and(|t|t.elapsed().as_secs_f64()*1000.0<self.training.scroll_ms),"paused":self.training.paused,"ended":self.engine.finished(),"measure":measure+1,"course":self.selected_course_index,
            "count":self.training.measures.len(),"rate":self.training.rate,"time":time,"end":end,
            "hasBranches":!course.branch_points.is_empty(),"scrollSpeed":self.training.scroll_speed,"fixedBpm":self.training.fixed_bpm,"fixedScroll":self.training.fixed_scroll,"baseBpm":self.training.base_bpm,"furthest":self.training.furthest,"auto":self.auto_play,"branch":self.training.branch,
            "bookmarks":self.training.bookmarks.iter().map(|i|serde_json::json!([i+1,self.training.measures[*i]])).collect::<Vec<_>>(),
            "playbackStart":self.training.playback_start_ms,"gogoRanges":course.gogo_ranges.iter().map(|r|[r.start,r.end]).collect::<Vec<_>>(),
            "gogo":course.gogo_ranges.iter().map(|r|r.start).collect::<Vec<_>>()}).to_string()
    }

    pub fn set_player_volumes(&mut self, music: f32, effects: f32, voice: bool) {
        if !music.is_finite() || !effects.is_finite() { return; }
        self.music_volume = music.clamp(0.0,1.0);
        self.se_volume = self.base_se_volume * effects.clamp(0.0,1.0);
        self.voice_enabled = voice;
        self.mixer.set_music_gain(self.base_song_volume*self.music_volume,self.music_volume);
    }

    /// Integer raster size from the active skin's gameplay layout.
    pub fn logical_resolution(&self) -> Option<(usize, usize)> {
        let dimension = |value: f32| {
            (value.is_finite() && (1.0..=4096.0).contains(&value)).then(|| value.round() as usize)
        };
        Some((
            dimension(self.layout.resolution_x)?,
            dimension(self.layout.resolution_y)?,
        ))
    }

    pub fn report_played(&mut self, played_frames_total: u64) {
        self.clock.note_played(played_frames_total);
        self.advance_playhead();
    }

    pub fn guard_input_dispatch(&mut self) {
        if !self.auto_play && self.replay_playback.is_none() {
            self.input_dispatch_ms = Some(self.now_ms());
        }
    }

    /// Called only after earlier dispatched inputs have been applied, using
    /// the same audio/monotonic mapping as those inputs. Android can deliver
    /// an older hardware event after this UI phase. Reserve one bad-window
    /// interval for that delivery before committing automatic misses. Taps
    /// still use their original timestamps and unchanged judgement windows.
    pub fn confirm_input_dispatch(&mut self, timestamp_ns: u64, sampled_ns: u64, played_frame: u64) {
        let Some(previous) = self.input_dispatch_ms else { return; };
        let Some(timeline) = AudioTimeline::new(
            Timestamp::from_nanos(sampled_ns),
            played_frame.min(i64::MAX as u64) as i64,
            self.clock.sample_rate(),
        ).ok() else { return; };
        let frame = timeline.frame_for(InputEvent::new(InputKind::DonLeft, Timestamp::from_nanos(timestamp_ns)));
        let delivered_through = self.audio_ms_at_frame(frame, timeline.sample_rate()) - self.engine.windows().2;
        self.input_dispatch_ms = Some(previous.max(delivered_through));
    }

    /// Advance chart state from the audio clock, independently of rendering.
    /// This is called from the platform playback-head callback, so 60/90/120/
    /// 144 Hz presentation cannot change judgement, branching, autoplay, or
    /// result timing.
    fn advance_playhead(&mut self) {
        if self.training.enabled && self.training.paused { return; }
        let played_frame = self.clock.played_frames();
        if played_frame == self.last_advanced_frame {
            return;
        }
        self.last_advanced_frame = played_frame;
        let t = self.input_dispatch_ms.filter(|_| !self.auto_play && self.replay_playback.is_none())
            .map_or(self.now_ms(), |confirmed| self.now_ms().min(confirmed));
        self.apply_replay_until(t);
        self.engine.update(t);
        self.consume_judge_events();
        self.update_combo_animation(t);
        self.engine.dan_judge_tick();
        self.observe_finished(t);
        self.observe_score(t);
        self.snapshot_dirty = true;
    }

    fn observe_finished(&mut self, t: f64) {
        if self.training.enabled { self.training.furthest=self.training.furthest.max(t); return; }
        if self.engine.finished() {
            self.end_seen = true;
            if self.result_start_ms.is_none() {
                self.result_start_ms = Some(t);
                self.result_wall_start = Some(Instant::now());
                let result = self.engine.result();
                let mode =
                    tja_skin::ending::EndingMode::for_result(self.selected_course_index, &result);
                let sound = mode
                    .sound_candidates()
                    .iter()
                    .find_map(|path| self.ending_sounds.get(*path).cloned());
                if let Some(sound) = sound.filter(|_|self.voice_enabled) {
                    self.play_se(sound);
                }
            }
            self.start_result_bgm_if_ready();
            self.observe_result_sounds();
        }
    }

    fn start_result_bgm_if_ready(&mut self) {
        if self.result_bgm_started || !self.end_seen() {
            return;
        }
        self.result_bgm_started = true;
        self.ending_skin = None;
        if let Some(skin)=self.skin.as_mut() { skin.release_kusudama_script(); }
        self.mixer
            .play_background(self.result_bgm_intro.clone(), self.result_bgm.clone(), self.music_volume);
    }

    fn observe_result_sounds(&mut self) {
        if !self.end_seen() || self.result_presentation_held || self.selected_course_index >= 5 { return; }
        let result = self.engine.result();
        let elapsed = self.ending_elapsed_ms() - self.ending_duration_ms;
        let timeline = tja_skin::result::ResultTimeline::new(elapsed, result.gauge);
        let counts = timeline.counts_start_ms();
        let score = timeline.score_start_ms();
        let ranked = tja_core::score_rank_with_ceiling(result.score, result.rank_ceiling) > 0;
        let events = [(2000.0, 0, true), (counts, 1, true), (counts+420.0, 1, true),
            (counts+840.0, 1, true), (counts+1260.0, 1, true), (counts+1680.0, 1, true),
            (score, 2, true), (score+1180.0, 3, ranked),
            (score+2680.0, 4, result.cleared),
            (timeline.mountain_start_ms(), if result.cleared {5} else {6}, true)];
        for (index, (at, sound_index, enabled)) in events.into_iter().enumerate() {
            let bit = 1 << index;
            if elapsed < at || self.result_sound_mask & bit != 0 { continue; }
            self.result_sound_mask |= bit;
            if !enabled || (sound_index >= 5 && !self.voice_enabled) { continue; }
            if let Some(sound) = self.result_sounds[sound_index].clone() {
                if sound_index == 0 && result.gauge < 100.0 {
                    let mut sound = (*sound).clone();
                    let frames = (result.gauge.max(0.0).floor() / 2.0 * 59.0
                        * sound.sample_rate as f64 / 1000.0) as usize;
                    sound.samples.truncate(frames.saturating_mul(sound.channels as usize));
                    self.play_se(Arc::new(sound));
                } else { self.play_se(sound); }
            }
        }
    }

    fn observe_score(&mut self, t: f64) {
        let current_score = self.engine.score().max(0) as u64;
        if current_score > self.displayed_score {
            for (index, threshold) in tja_core::score_rank_thresholds(self.engine.rank_ceiling()).into_iter().enumerate() {
                if current_score >= threshold as u64 && self.score_rank_start_ms[index].is_none() {
                    self.score_rank_start_ms[index] = Some(t);
                }
            }
            self.score_add_value = current_score - self.displayed_score;
            self.score_add_start_ms = t;
            // OpenTaiko restarts an unfinished bounce at step 1, else step 0.
            let active = self.score_pulse_start_ms.is_some_and(|start| t - start < 143.0);
            self.score_pulse_start_ms = Some(t - if active { 13.0 } else { 0.0 });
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

    pub fn hold_result_presentation(&mut self, held: bool) {
        if !held && self.result_presentation_held {
            self.result_wall_start = Some(Instant::now()
                - std::time::Duration::from_secs_f64(self.ending_duration_ms / 1000.0));
        }
        self.result_presentation_held = held;
        self.snapshot_dirty = true;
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
        self.start_result_bgm_if_ready();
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
        let pad = match kind {
            InputKind::DonLeft => 0,
            InputKind::DonRight => 1,
            InputKind::KaLeft => 2,
            InputKind::KaRight => 3,
            InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => {
                return None
            }
        };
        // Keep Mtaiko feedback anchored to the observed playhead. The event
        // timestamp can lead `now_ms` by the queued output latency, so using it
        // here postpones the visible flash until playback catches up. Judging
        // and hit-sound scheduling still use `audio_ms` unchanged.
        self.taiko_pad_visual_hit_ms[pad] = self.now_ms();
        self.start_lane_flash(if don { 0 } else { 1 });
        self.consume_judge_events();
        self.update_combo_animation(audio_ms);
        let now = self.now_ms();
        self.observe_finished(now);
        self.observe_score(now);
        // Mtaiko responds to every drum input, including an empty hit.
        self.last_hit_frame = self.frame_counter;
        // Mixer::output_frame is already the PCM write head. The next fill starts
        // after all frames currently queued to AudioTrack, so adding
        // buffered_frames here would count that queue a second time and make
        // the hit sound noticeably late. Schedule at the next unqueued frame.
        // Balloon completion replaces the final Don with the source pop sound.
        let special_sound_played = self.judge_events.iter().any(|event| {
            event.time_ms == audio_ms
                && (event.kind == tja_core::NoteType::Adlib && self.se_adlib.is_some()
                    || event.roll
                        && event.kind == tja_core::NoteType::RollClap
                        && self.se_clap.is_some()
                    || event.balloon_result == Some(true) && self.has_balloon_sound(event.kind))
        });
        if !special_sound_played {
            self.play_drum_sound(don, true);
        }
        self.snapshot_dirty = true;
        judge
    }

    fn record_auto_taiko_pad(&mut self, don: bool) {
        // OpenTaiko AutoplayDoHit switches hands before dispatching each hit.
        self.auto_right_hand = !self.auto_right_hand;
        let pad = if don { 0 } else { 2 } + usize::from(self.auto_right_hand);
        self.taiko_pad_visual_hit_ms[pad] = self.now_ms();
    }

    fn start_lane_flash(&mut self, index: usize) {
        self.lane_flash_hit_ms[index] = self.now_ms();
        self.lane_flash_terminal_seen[index] = false;
    }

    fn play_drum_sound(&mut self, don: bool, immediate: bool) {
        let bank = if don {
            self.se_don.clone()
        } else {
            self.se_kat.clone()
        };
        if let Some(se) = bank {
            if immediate && self.external_drums && self.drum_requests.len() < 64 {
                self.drum_requests.push((don, self.se_volume, self.drum_input_ns));
                self.se_triggers = self.se_triggers.saturating_add(1);
                return;
            }
            self.play_se(se);
        }
    }

    /// The platform plays predecoded drum samples outside the BGM write queue.
    /// Special replacement sounds still pass through the ordinary judge path.
    pub fn set_external_drums(&mut self, enabled: bool) { self.external_drums = enabled; }

    pub fn drum_samples(&self) -> Option<[Arc<DecodedAudio>;2]> {
        Some([self.se_don.clone()?,self.se_kat.clone()?])
    }

    pub fn drain_drum_requests(&mut self, out: &mut [f32]) -> usize {
        let count = self.drum_requests.len().min(out.len()/4);
        for (dest, &(don,gain,input_ns)) in out.chunks_exact_mut(4).zip(self.drum_requests.iter()).take(count) {
            dest.copy_from_slice(&[if don {0.0} else {1.0},gain,
                (input_ns/1_000_000_000) as f32,(input_ns%1_000_000_000) as f32]);
        }
        self.drum_requests.drain(..count);
        count
    }

    pub fn fallback_drum(&mut self, don: bool, gain: f32) {
        let sound = if don {&self.se_don} else {&self.se_kat};
        if let Some(sound) = sound { self.mixer.play_se(sound.clone(), gain, 0); }
    }

    fn play_se(&mut self, sound: Arc<DecodedAudio>) {
        self.mixer.play_se(sound, self.se_volume, 0);
        self.se_triggers = self.se_triggers.saturating_add(1);
    }

    fn has_balloon_sound(&self, kind: tja_core::NoteType) -> bool {
        if kind == tja_core::NoteType::Kusudama {
            self.se_kusudama.is_some()
        } else {
            self.se_balloon.is_some()
        }
    }

    fn enqueue_judge_popup(&mut self,row:usize,time_ms:f64) {
        self.judge_anim=Some((row,time_ms));
        self.judge_queue.retain(|(_,start)|time_ms-*start<410.0);
        self.judge_queue.push((row,time_ms));
    }

    fn consume_judge_events(&mut self) {
        self.engine.drain_judge_events(&mut self.judge_events);
        for index in 0..self.judge_events.len() {
            let event = self.judge_events[index];
            if !self.auto_play && !event.roll && event.judge.is_some()
                && self.skin.as_ref().and_then(|skin|skin.runner_parameters()).is_some() && self.runners.len()<128 {
                self.runners.push(RunnerFlight {start:event.time_ms,ticks:0,
                    draw:tja_render::RunnerDraw{x:0.,elapsed_ms:0.,miss:event.judge==Some(Judge::Bad),seed:event.note_id}});
            }
            if self.voice_enabled && !event.roll && matches!(event.judge, Some(Judge::Perfect | Judge::Good)) {
                if let Some(voice) = self.combo_voices.get(&event.combo).cloned() {
                    self.play_se(voice);
                    self.combo_voice_triggers = self.combo_voice_triggers.saturating_add(1);
                }
            }
            if event.kind == NoteType::Mine
                || (event.kind == NoteType::FuseRoll && event.balloon_result == Some(false))
                || (!event.roll && event.judge == Some(Judge::Bad)) {
                self.character_misses = self.character_misses.saturating_add(1);
            } else if !event.roll && event.kind != NoteType::Adlib
                && matches!(event.judge, Some(Judge::Perfect | Judge::Good)) {
                self.character_misses = 0;
            }
            if event.kind == tja_core::NoteType::Adlib {
                self.enqueue_judge_popup(3,event.time_ms);
                if let Some(sound) = self.se_adlib.clone() {
                    self.play_se(sound);
                }
                if self.auto_play {
                    self.record_auto_taiko_pad(true);
                    self.start_lane_flash(if event.input_don { 0 } else { 1 });
                }
                self.start_lane_flash(2);
                self.last_hit_frame = self.frame_counter;
                continue;
            }
            // A balloon replaces the previous regular-roll HUD permanently.
            // Clear on judgement delivery, not just while rendering a balloon:
            // a whole balloon can begin and pop between two display frames.
            if event.kind.is_balloon() {
                self.roll_hud_event = None;
                // Own the pose from the first hit through the terminal event.
                // The visual clock can cross the tail before guarded judging,
                // or an input can advance judging ahead of that clock. Neither
                // changes a character back to Normal between these events.
                if event.roll && event.balloon_result.is_none() {
                    self.balloon_actor_event = Some((event.kind, 0, event.time_ms));
                }
            }
            if event.kind == tja_core::NoteType::Mine
                || (event.kind == tja_core::NoteType::FuseRoll
                    && event.balloon_result == Some(false))
            {
                self.enqueue_judge_popup(4,event.time_ms);
                if let Some(sound) = self.se_bomb.clone() {
                    self.play_se(sound);
                }
            }
            if let Some(popped) = event.balloon_result {
                // Failure is committed after pending input delivery. Start its
                // one-shot when committed so its initial frames are not skipped.
                let actor_start = if !popped && event.kind != tja_core::NoteType::Kusudama {
                    self.now_ms().max(event.time_ms)
                } else { event.time_ms };
                // ProcessRollEnd only starts Balloon_Miss after a struck balloon.
                if popped || event.roll_hits > 0 || event.kind == tja_core::NoteType::Kusudama {
                    self.balloon_actor_event = Some((event.kind, if popped { 1 } else { 2 }, actor_start));
                }
                if event.kind == tja_core::NoteType::Kusudama {
                    if let Some(&start_time_ms) = self.kusudama_starts.get(&event.note_id) {
                        self.kusudama_result = Some(tja_render::KusudamaDraw {
                            note_id: event.note_id, start_time_ms,
                            now_ms: event.time_ms, outcome: Some((popped, event.time_ms)),
                        });
                    }
                }
                let sound = match (event.kind, popped) {
                    (tja_core::NoteType::Kusudama, true) => self.se_kusudama.clone(),
                    (tja_core::NoteType::Kusudama, false) => self.se_kusudama_miss.clone(),
                    (_, true) => self.se_balloon.clone(),
                    _ => None,
                };
                if let Some(sound) = sound {
                    self.play_se(sound);
                }
            }
            if event.roll && event.kind == tja_core::NoteType::RollClap {
                if let Some(sound) = self.se_clap.clone() {
                    self.play_se(sound);
                }
            }
            if event.roll && !event.kind.is_balloon() {
                if let Some(skin) = self.skin.as_mut() {
                    skin.start_roll_character(event.time_ms);
                }
                let first = match self.roll_hud_event {
                    Some((id, _, start, _)) if id == event.note_id => {
                        if event.time_ms - start >= 240.0 {
                            event.time_ms - 200.0
                        } else {
                            start
                        }
                    }
                    _ => event.time_ms,
                };
                self.roll_hud_event = Some((event.note_id, event.roll_hits, first, event.time_ms));
            }
            if let Some(judge) = event.judge {
                if !event.roll && event.kind != tja_core::NoteType::Mine
                    && matches!(judge, Judge::Perfect | Judge::Good) {
                    self.start_lane_flash(2);
                }
                if !event.roll && matches!(judge, Judge::Perfect | Judge::Good) {
                    self.combo_animation.note_hit(event.time_ms);
                    if event.combo==50 || event.combo>0 && event.combo%100==0 {self.combo_balloon=Some((event.combo,event.time_ms));}
                }
                let row = match event.kind {
                    tja_core::NoteType::Mine => 4,
                    tja_core::NoteType::Adlib => 3,
                    _ => match judge {
                    Judge::Perfect => 0,
                    Judge::Good => 1,
                    Judge::Bad => 2,
                    },
                };
                if !event.missed { self.enqueue_judge_popup(row,event.time_ms); }
                if matches!(judge, Judge::Perfect | Judge::Good) && self.hit_impacts.len() < 12 {
                    self.hit_impacts.push(HitImpact {
                        time_ms: event.time_ms,
                        good: judge == Judge::Good,
                        big: event.kind.big() && event.big_input,
                        small_final_seen: false,
                        big_final_seen: false,
                        face_final_seen: false,
                    });
                }
            }
            if !event.roll && !matches!(event.judge, Some(Judge::Perfect | Judge::Good)) {
                continue;
            }
            let special_roll =
                event.roll && event.kind == tja_core::NoteType::RollClap && self.se_clap.is_some();
            let special_balloon =
                event.balloon_result == Some(true) && self.has_balloon_sound(event.kind);
            if self.auto_play {
                self.start_lane_flash(if event.input_don { 0 } else { 1 });
                if !special_roll && !special_balloon {
                    // Autoplay follows the BGM PCM timeline; only live input
                    // bypasses its queued output frames.
                    self.play_drum_sound(event.input_don, false);
                }
                self.record_auto_taiko_pad(event.input_don);
            }
            self.last_hit_frame = self.frame_counter;
            // Kusudama has its own screen effect; ordinary balloon/fuse pops
            // alone send the big Don and firework to Soul.
            if event.kind == tja_core::NoteType::Kusudama
                || (event.kind.is_balloon() && event.balloon_result != Some(true)) {
                continue;
            }
            let column = if event.balloon_result == Some(true) {
                3
            } else if event.roll {
                if event.input_don {
                    if event.kind.big() {
                        3
                    } else {
                        1
                    }
                } else if event.kind.big() {
                    4
                } else {
                    2
                }
            } else {
                tja_skin::note_column(event.kind)
            };
            let hit = FlyingHit {
                time_ms: event.time_ms,
                column,
                fireworks: event.balloon_result == Some(true)
                    || (!event.roll && event.kind.big() && event.big_input),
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
        self.input_received = self.input_received.saturating_add(1);
        self.max_input_age_ms = self.max_input_age_ms.max(sampled_at_nanos.saturating_sub(event_time_nanos) as f64 / 1_000_000.0);
        let timeline = AudioTimeline::new(
            Timestamp::from_nanos(sampled_at_nanos),
            played_frame.min(i64::MAX as u64) as i64,
            self.clock.sample_rate(),
        )
        .ok()?;
        let event = InputEvent::new(kind, Timestamp::from_nanos(event_time_nanos));
        self.drum_input_ns = sampled_at_nanos;
        let judge = self.input_event(event, timeline);
        self.drum_input_ns = 0;
        judge
    }

    pub fn reset_input_timeline(&mut self) {
        self.input_timeline = None;
        self.snapshot_dirty = true;
    }

    fn audio_ms_at_frame(&self, frame: i64, sample_rate: u32) -> f64 {
        let current_frame = self.clock.played_frames() as i64;
        let delta_frames = frame.saturating_sub(current_frame);
        self.now_ms() + delta_frames as f64 * 1000.0 * self.training.rate / sample_rate as f64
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
    /// platform audio pump. During lead-in only chart BGM waits; drum input
    /// remains audible at the next unqueued output frame.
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
        self.mixer.set_bgm_rate(self.training.rate);
        self.mixer.fill_with_bgm_delay(f32buf, leading_silence_frames);
        for (dst, src) in out.iter_mut().zip(f32buf.iter()) {
            *dst = (src.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        self.clock.note_written((out.len() / 2) as u64);
        out.len() / 2
    }

    /// Lend loading-time metadata, then release the realtime session lock
    /// before warming Android's independently owned renderer.
    pub fn result_prewarm_snapshot(&mut self, width: usize, height: usize) -> Option<RenderSnapshot> {
        if !valid_result_prewarm_size(width,height) {
            return None;
        }
        let fifo_epoch = self.fifo_start_epoch;
        let snapshot = self.render_snapshot(width,height);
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
            render_lane_overlay_frame(&mut frame, &snapshot, Some(skin), false, false, false, None, true);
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
        self.judge_queue.retain(|(_,start)| t-*start < 410.0);
        // The render snapshot only needs the active 410ms window. Its Vec
        // retains that high-water capacity, not a second full-chart reserve.
        if let Some((timer,width))=self.skin.as_ref().and_then(|skin|skin.runner_parameters()) {
            let bpm=self.engine.bpm_at(t) as f32;
            for runner in &mut self.runners {
                runner.draw.elapsed_ms=(t-runner.start).max(0.) as f32;
                let ticks=(runner.draw.elapsed_ms/timer).floor() as u64;
                runner.draw.x+=ticks.saturating_sub(runner.ticks) as f32*bpm/18.;
                runner.ticks=ticks;
            }
            self.runners.retain(|runner|runner.draw.x<=width && runner.draw.elapsed_ms<width*timer);
            scene.runners.extend(self.runners.iter().map(|runner|runner.draw));
        }
        scene.judge_popups.reserve(self.judge_queue.len());
        scene.judge_popups.extend(self.judge_queue.iter().map(|&(row,start)|tja_render::JudgePopupDraw {
            row, elapsed_ms:(t-start).max(0.0) as f32,
        }));
        scene.judge_position_offset = (
            layout.judge_frame_x/scale-self.layout.judge_frame_x,
            layout.judge_frame_y/scale-self.layout.judge_frame_y,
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

        scene.kusudama = self.kusudama_result.map(|mut cue| { cue.now_ms = t; cue });
        for idx in self.engine.visible_note_range(t - 1500.0, t + 6000.0) {
            let note = self.engine.note_at(idx);
            if self.training.preview_ms.is_none() && self.engine.state_of(idx) != NoteState::Pending
                && !(note.kind.is_roll() && !note.kind.is_balloon())
                && !(note.kind == tja_core::NoteType::Balloon && self.engine.roll_last_hit(note.id).is_none()) {
                continue;
            }
            if note.kind == tja_core::NoteType::Kusudama
                && (scene.kusudama.is_none() || (note.time_ms <= t
                    && scene.kusudama.is_some_and(|cue| cue.start_time_ms < note.time_ms))) {
                scene.kusudama = Some(tja_render::KusudamaDraw {
                    note_id: note.id, start_time_ms: note.time_ms, now_ms: t, outcome: None,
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
            let visible_note = SkinNote { x: render_x, y: render_y, ..skin_note };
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
            scene.lane_flash_opacity[index] = lane_flash_opacity(t, self.lane_flash_hit_ms[index],
                &mut self.lane_flash_terminal_seen[index]);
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
        scene.training_background_ms=self.training.animation_epoch.map(|epoch|epoch.elapsed().as_secs_f64()*1000.0);
        scene.branch = self.engine.branch_transition().map(|(from,to,start)| (from,to,(t-start).max(0.0) as f32));
        scene.combo = self.engine.combo().max(0) as u32;
        scene.character_misses = self.character_misses;
        scene.combo_animation = self.combo_animation.frame(t);
        scene.combo_balloon=self.combo_balloon.map(|(n,start)|(n,(t-start).max(0.) as f32)).filter(|(_,age)|*age<2870.);
        scene.score = current_score;
        scene.score_add = if (t - self.score_add_start_ms) < 930.0 {
            self.score_add_value
        } else {
            0
        };
        scene.score_add_elapsed_ms = (t - self.score_add_start_ms).max(0.0) as f32;
        scene.score_pulse_elapsed_ms = self.score_pulse_start_ms.map(|start| (t - start).max(0.0) as f32);
        scene.score_rank_elapsed_ms = self.score_rank_start_ms.map(|start| start.map(|start| (t-start).max(0.0) as f32));
        scene.gauge = self.engine.gauge().clamp(0.0, 100.0) as f32;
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
        scene.gogo_effect = visual_gogo_start.map(|start| tja_render::GogoEffectDraw {
            elapsed_ms: (t - start).max(0.0),
            animation_ms: self.clock.played_frames() as f64 * 1000.0 / self.clock.sample_rate() as f64,
            position_offset: (position_offset.0 / scale, position_offset.1 / scale),
        });
        scene.balloon_actor = self.balloon_actor_event.map(|(kind, phase, start)| tja_render::BalloonActorDraw {
            kind, phase, elapsed_ms: (t - start).max(0.0) as f32,
            entry_elapsed_ms: 0.0, position_offset,
        });
        // CActImplBalloon draws its balloon/count only after the first hit.
        // An untouched Notes.png balloon parks until its tail, then scrolls away.
        if let Some(active) = self
            .engine
            .active_roll(t)
            .filter(|roll| roll.note.kind.is_balloon())
        {
            let last_hit = self.engine.roll_last_hit(active.note.id);
            let age = t - last_hit.unwrap_or(t);
            scene.roll_hud = (active.hits > 0 && t < active.note.end_time_ms).then_some(tja_render::RollHudDraw {
                kind: active.note.kind,
                hits: active.hits,
                total: active.note.balloon_hits,
                frame_elapsed_ms: (t - active.note.time_ms).max(0.0) as f32,
                hit_elapsed_ms: age.max(0.0) as f32,
                position_offset: (position_offset.0 / scale, position_offset.1 / scale),
            });
            let kusudama = active.note.kind == tja_core::NoteType::Kusudama;
            if kusudama {
                scene.kusudama = Some(tja_render::KusudamaDraw {
                    note_id: active.note.id, start_time_ms: active.note.time_ms, now_ms: t, outcome: None,
                });
            }
            let idle = kusudama && (last_hit.is_none() || age >= 200.0);
            if kusudama { scene.balloon_actor = Some(tja_render::BalloonActorDraw {
                kind: active.note.kind,
                phase: if idle { 3 } else { 0 },
                elapsed_ms: if idle { last_hit.map_or(t - active.note.time_ms, |_| age - 200.0) } else { age }.max(0.0) as f32,
                entry_elapsed_ms: (t - active.note.time_ms).max(0.0) as f32,
                position_offset,
            }); }
        }

        let gogo_elapsed_ms = visual_gogo_start
            .map(|start| (t - start).max(0.0))
            .unwrap_or(0.0);
        let elapsed = self.ending_elapsed_ms();
        let result_elapsed_ms = if self.result_presentation_held { 0.0 }
            else { (elapsed - self.ending_duration_ms).max(0.0) };
        let dan_current_segment = course
            .dan_songs
            .iter()
            .rposition(|song| song.start_time_ms <= t)
            .unwrap_or(0);

        let tower_enabled=self.selected_course_index==6;
        let (tower_current_floor,tower_total_floors,tower_floor_progress)=tower_floor_state(course,t,tower_enabled);
        let judge_frame_origin = (layout.judge_x - self.user_judge_dx(scale), layout.note_y);
        RenderSnapshot {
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
            ending_elapsed_ms: self.ending().then_some(elapsed),
            result: live_result,
            title,
            genre,
            course_index: self.selected_course_index,
            course_level: course.level,
            dan_current_segment,
            dan_segment_count: course.dan_songs.len(),
            dan_segment_elapsed_ms: course
                .dan_songs
                .get(dan_current_segment)
                .map_or(0.0, |song| (t - song.start_time_ms).max(0.0)),
            bpm: self.engine.bpm_at(t) as f32,
            note_animation_phase: course.musical_position_at(t, current_branch).floor() as i64,
            combo_milestone_elapsed_ms: self
                .combo_milestone_start_ms
                .map(|start| (t - start).max(0.0)),
            auto_play: self.auto_play,
            tower_type: if tower_enabled {course.tower_type.clone()} else {None},
            tower_current_floor,
            tower_total_floors,
            tower_floor_progress,
            tower_miss_elapsed_ms: if tower_enabled {self.engine.tower_last_damage_ms()
                .map(|last_damage| (t-last_damage).max(0.0) as f32)} else {None},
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
        if !self.end_seen && !self.snapshot_dirty && !(self.training.enabled && self.training.paused) {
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
        render_lane_overlay_frame(&mut frame, snapshot, self.skin.as_mut(), false, false, false, None, false);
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
        if snapshot.end_seen { return None; }
        let skin = self.skin.as_mut()?;
        skin.set_gameplay_actor_state(&snapshot.scene);
        let mut count = 0;
        if !skin.visit_lane_underlay_sprites_with_branch(snapshot.scene.gogo, snapshot.gogo_elapsed_ms as f32,
            snapshot.scene.lane_flash_opacity, snapshot.scale, snapshot.course_index, snapshot.scene.branch,
            |command| write_note_sprite_command(out, &mut count, command)) {
            return None;
        }
        if !write_firework_sprite_commands(skin, snapshot, out, &mut count) {
            return None;
        }
        let mut append = |command| write_note_sprite_command(out, &mut count, command);
        if !skin.visit_kusudama_sprites(snapshot.scene.kusudama, snapshot.scale,
            snapshot.scene.gauge, snapshot.result.cleared, snapshot.bpm, &mut append) {
            return None;
        }
        // Keep the count above the Lua effect even when notes/characters are
        // rasterized. The separate CPU pass omits these same balloon HUDs.
        if let Some(hud) = snapshot.scene.roll_hud.filter(|hud| hud.kind.is_balloon()) {
            if !skin.visit_roll_hud(hud, snapshot.scale, &mut append) { return None; }
        }
        if let Some(puchi) = skin.balloon_puchi_sprite(snapshot.scale, snapshot.t, snapshot.bpm) {
            if !append(puchi) { return None; }
        }
        if !skin.visit_score_rank_sprites(&snapshot.scene.score_rank_elapsed_ms,snapshot.scale,snapshot.course_index,&mut append) {return None;}
        if !write_fifo_start_sprites(self.fifo_start.as_ref(), snapshot, out, &mut count) { return None; }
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
        if snapshot.end_seen { return None; }
        let skin = self.skin.as_mut()?;
        skin.set_gameplay_actor_state(&snapshot.scene);
        let cell_w = skin.notes_cell_w as usize;
        let cell_h = skin.notes_cell_h as usize;
        let rows = if cell_h == 0 {
            0
        } else {
            skin.notes.height / cell_h
        };
        if !background_only
            && (!skin.hardware_gameplay_hud_sprites_supported() || cell_w == 0 || rows == 0)
        {
            return None;
        }
        let scale = snapshot.scale;
        let mut count = 0;
        let background_start = count;
        if include_background_sprites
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
        let row = skin
            .note_animation_row(
                snapshot.scene.combo,
                snapshot.note_animation_phase,
                snapshot.combo_milestone_elapsed_ms,
            )
            .min(rows - 1);
        if !skin.visit_lane_underlay_sprites_with_branch(snapshot.scene.gogo, snapshot.gogo_elapsed_ms as f32,
            snapshot.scene.lane_flash_opacity, scale, snapshot.course_index, snapshot.scene.branch,
            |command| write_note_sprite_command(out, &mut count, command)) {
            return None;
        }
        if !skin.visit_runner_sprites(&snapshot.scene.runners,scale,|command|write_note_sprite_command(out,&mut count,command)){return None;}
        let hud = skin.gauge_taiko_sprite_commands(
            snapshot.scene.gauge,
            snapshot.scene.taiko_pad_brightness,
            scale,
        );
        if regular_gauge_is_visible(snapshot.course_index) {
            if !skin.visit_gauge_with_perfect(snapshot.scene.gauge, snapshot.t, scale, snapshot.scene.perfect,
                |command| write_note_sprite_command(out, &mut count, command)) { return None; }
            for command in hud[2..3].iter().flatten().copied()
                .chain(skin.gauge_soul_fire_sprite(snapshot.scene.gauge, snapshot.t, scale))
                .chain(hud[3]) {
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
            if !write_note_sprite_command(out, &mut count, command) { return None; }
        }
        if !skin.has_active_balloon_actor() && !write_note_sprite_command(out,&mut count,tja_skin::GameplaySpriteDraw {
            texture:tja_skin::GameplaySpriteTexture::CharacterLayer,dynamic_texture_index:None,
            source:(0,0,1,1),destination:(0.,0.,1.,1.),opacity:1.,tint:0xFFFFFFFF,
            anchor_time_ms:0.,velocity:(0.,0.),rotation_degrees:0.,flip_x:false,blend_mode:tja_render::BlendMode::Normal,
        }) {return None;}
        let combo_guide = snapshot.scene.combo_guide_index();
        let mut append = |command| write_note_sprite_command(out, &mut count, command);
        if !skin.visit_gogo_splash_sprites(snapshot.scene.gogo_effect, scale, snapshot.course_index, &mut append) {
            return None;
        }
        if !skin.visit_combo_sprites(
            snapshot.layout.displayed_combo(snapshot.scene.combo),
            scale,
            snapshot.scene.combo_animation,
            combo_guide,
            &mut append,
        ) || !skin.visit_score_sprites(snapshot.scene.score,snapshot.scene.score_pulse_elapsed_ms,scale,&mut append)
        {
            return None;
        }
        if let Some(actor) = snapshot.scene.balloon_actor.filter(|a| a.phase == 1 && a.kind != tja_core::NoteType::Kusudama) {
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
        if !skin.visit_combo_balloon(snapshot.scene.combo_balloon,scale,&mut append) {return None;}
        if let Some(hud) = snapshot.scene.roll_hud.filter(|hud| !hud.kind.is_balloon()) {
            if !skin.visit_roll_hud(hud, scale, &mut append) {
                return None;
            }
        }
        if !skin.visit_judgement_sprites(&snapshot.scene,snapshot.judge_anim,scale,&mut append) {return None;}
        if skin.has_active_balloon_actor() && !append(tja_skin::GameplaySpriteDraw {
            texture:tja_skin::GameplaySpriteTexture::CharacterLayer,dynamic_texture_index:None,
            source:(0,0,1,1),destination:(0.,0.,1.,1.),opacity:1.,tint:0xFFFFFFFF,
            anchor_time_ms:0.,velocity:(0.,0.),rotation_degrees:0.,flip_x:false,blend_mode:tja_render::BlendMode::Normal,
        }) {return None;}

        if !skin.visit_kusudama_sprites(snapshot.scene.kusudama, scale,
            snapshot.scene.gauge, snapshot.result.cleared, snapshot.bpm, &mut append) {
            return None;
        }
        if let Some(hud) = snapshot.scene.roll_hud.filter(|hud| hud.kind.is_balloon()) {
            if !skin.visit_roll_hud(hud, scale, &mut append) {
                return None;
            }
        }
        if let Some(puchi) = skin.balloon_puchi_sprite(scale, snapshot.t, snapshot.bpm) {
            if !append(puchi) { return None; }
        }

        // The floating score increment stays in front of characters/Puchi.
        if !skin.visit_score_add_sprites(snapshot.scene.score_add,snapshot.scene.score_add_elapsed_ms,scale,&mut append) {return None;}
        // CActFIFOStart FadeIn is the topmost actor: emit it after every HUD
        // command so Android's Canvas draws it last. The curtain texture set
        // mirrors the enum ids the platform renderer decodes (160..=164).
        if !skin.visit_score_rank_sprites(&snapshot.scene.score_rank_elapsed_ms,scale,snapshot.course_index,&mut append) {return None;}
        if !write_fifo_start_sprites(self.fifo_start.as_ref(), snapshot, out, &mut count) { return None; }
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

    pub fn combo_voice_triggers(&self) -> u32 { self.combo_voice_triggers }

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
        [self.input_received, self.max_input_age_ms.to_bits(),
            self.input_dispatch_ms.map_or(0.0, |t| (self.now_ms() - t).max(0.0)).to_bits()]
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
    let fallback_lane_height = layout.note_radius * 2.0 + 24.0;
    let lane_top = skin.lane_pos.1 * scale;
    let lane_height = skin
        .lane
        .as_ref()
        .or(skin.lane_gogo.as_ref())
        .map(|lane| lane.height as f32 * scale)
        .unwrap_or(fallback_lane_height);
    if !use_hardware_sprite_layer && !separate_dynamic_overlays {
        skin.visit_lane_underlay_sprites_with_branch(scene.gogo, gogo_elapsed_ms as f32,
            scene.lane_flash_opacity, scale, course_index, scene.branch, |command| skin.draw_gameplay_sprite(frame, command));
    }
    if !use_hardware_sprite_layer {
        skin.visit_runner_sprites(&scene.runners,scale,|command|skin.draw_gameplay_sprite(frame,command));
        if regular_gauge_is_visible(course_index) {
            skin.visit_gauge_with_perfect(scene.gauge,now_ms,scale,scene.perfect,|command|skin.draw_gameplay_sprite(frame,command));
            if let Some(command) = skin.gauge_soul_fire_sprite(scene.gauge, now_ms, scale) {
                skin.draw_gameplay_sprite(frame, command);
            }
            skin.draw_game_gauge_labels(frame, scene.gauge, scale);
        }
        if !skin.draw_judge_frame(frame, judge_frame_origin.0, judge_frame_origin.1, scale) {
            tja_render::draw_judge_frame(frame, layout);
        }
        if let Some(fire) = skin.gogo_fire_sprite(scene.gogo, scene.gogo_effect, scale) {
            skin.draw_gameplay_sprite(frame, fire);
        }
        if let Some(command) = scene
            .hit_impacts
            .last()
            .and_then(|hit| skin.hit_face_sprite(hit, scale))
        {
            skin.draw_gameplay_sprite(frame, command);
        }
        for (index, x) in scene.bars.iter().enumerate() {
            if !skin.bar_sprite_with_branch(*x,layout.note_y,scale,0.,(0.,0.),scene.branch_bars.get(index).copied().unwrap_or(false))
                .is_some_and(|command|skin.draw_gameplay_sprite(frame,command)) {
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
    let mut taiko_flash_composed = skip_taiko_flash;
    if !use_hardware_sprite_layer {
        skin.draw_gameplay_taiko_foreground(frame, scale, course_index, auto_play);
    }
    if !use_hardware_sprite_layer {
        if !skip_taiko_flash {
            taiko_flash_composed = skin.draw_taiko_flash(frame, scene.taiko_pad_brightness, scale);
            if let Some(command) = skin.level_change_sprite(scene.branch, scale) { skin.draw_gameplay_sprite(frame, command); }
            skin.draw_gameplay_taiko_labels(frame, scale, course_index, auto_play);
        }
    }
    if draw_characters && !skin.has_active_balloon_actor() {skin.draw_gameplay_characters(frame,scale,now_ms,scene.gauge,cleared,bpm,scene.gogo);}
    if !use_hardware_sprite_layer {
        skin.visit_gogo_splash_sprites(scene.gogo_effect, scale, course_index,
            |command| skin.draw_gameplay_sprite(frame, command));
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
    if !use_hardware_sprite_layer {
        skin.draw_game_panel_labels(frame, title, genre, scale);
        skin.visit_combo_balloon(scene.combo_balloon,scale,&mut |c|skin.draw_gameplay_sprite(frame,c));
        if let Some(hud) = scene.roll_hud.filter(|hud| !hud.kind.is_balloon()) {
            skin.draw_roll_hud(frame, hud, scale);
        }
        skin.visit_judgement_sprites(scene,judge_anim,scale,|command|skin.draw_gameplay_sprite(frame,command));
        if draw_characters && skin.has_active_balloon_actor() {skin.draw_gameplay_characters(frame,scale,now_ms,scene.gauge,cleared,bpm,scene.gogo);}
    }
    if !use_hardware_sprite_layer {
        if !separate_dynamic_overlays {
            skin.draw_kusudama_script(frame, scene.kusudama, scale, scene.gauge, cleared, bpm);
            if let Some(hud) = scene.roll_hud.filter(|hud| hud.kind.is_balloon()) {
                skin.draw_roll_hud(frame, hud, scale);
            }
            if let Some(puchi) = skin.balloon_puchi_sprite(scale, now_ms, bpm) {
                skin.draw_gameplay_sprite(frame, puchi);
            }
            skin.visit_score_rank_sprites(&scene.score_rank_elapsed_ms,scale,course_index,
                |command|skin.draw_gameplay_sprite(frame,command));
        }
    }
    if !use_hardware_sprite_layer {skin.draw_score_add(frame,scene.score_add,scene.score_add_elapsed_ms,scale);}
    if let Some(times) = stage_times_ns.as_mut() {
        times[2..6].copy_from_slice(&dynamic_timings);
    }
}

fn regular_gauge_is_visible(course_index: i32) -> bool {
    !matches!(course_index, 5 | 6)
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

fn option_note_is_visible(stealth: u8, texture: tja_skin::GameplaySpriteTexture) -> bool {
    stealth == 0
        || (stealth == 1
            && matches!(
                texture,
                tja_skin::GameplaySpriteTexture::Senotes
                    | tja_skin::GameplaySpriteTexture::SenotesExtension
            ))
}

fn render_lane_overlay_frame(
    frame: &mut Frame,
    snapshot: &RenderSnapshot,
    skin: Option<&mut tja_skin::GameSkin>,
    use_hardware_sprite_layer: bool,
    separate_dynamic_overlays: bool,
    skip_taiko_flash: bool,
    stage_times_ns: Option<&mut [u64; 6]>,
    draw_characters: bool,
) {
    if snapshot.end_seen {
        if let Some(skin)=skin { skin.release_kusudama_script(); }
        return;
    }
    if let Some(skin) = skin {
        skin.set_gameplay_actor_state(&snapshot.scene);
        draw_skin_lane_overlay(
            frame,
            &snapshot.layout,
            skin,
            &snapshot.scene,
            snapshot.skin_notes.as_ref(),
            snapshot.t,
            snapshot.scale,
            snapshot.judge_frame_origin,
            snapshot.gogo_elapsed_ms,
            snapshot.judge_anim,
            snapshot.title.as_str(),
            snapshot.genre.as_str(),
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
        if snapshot.course_index == 5 {
            skin.draw_dan_certificate_exams(
                frame,
                snapshot.scale,
                &snapshot.result.dan_exam_results,
                snapshot.dan_current_segment,
                snapshot.dan_segment_count,
                snapshot.dan_segment_elapsed_ms,
                snapshot.dan_current_segment == 0,
            );
        }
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

#[derive(Clone, Copy)]
pub struct GameplayBackgroundSpriteWriter {
    layout: tja_skin::StaticGameplayBackgroundSpriteWriter,
}

impl GameplayBackgroundSpriteWriter {
    pub fn write(&self, snapshot: &RenderSnapshot, out: &mut [f32]) -> Option<usize> {
        let mut count = 0;
        self.layout
            .write(snapshot.scale, snapshot.scene.training_background_ms.unwrap_or(snapshot.t), |command| {
                write_note_sprite_command(out, &mut count, command)
            })
            .then_some(count)
    }
}

fn valid_result_prewarm_size(width: usize, height: usize) -> bool {
    width>0 && height>0 && width.checked_mul(height).is_some_and(|pixels|pixels<=4096*4096)
}

/// Tower-only UI data must not scan a regular chart on the audio snapshot path.
fn tower_floor_state(course: &tja_core::TjaCourse, t: f64, enabled: bool) -> (i64,i64,f32) {
    if !enabled {return (1,0,0.0);}
    let current=course.bars.iter().rposition(|bar|bar.time_ms<=t);
    let (floor,progress)=current.map_or((1,0.0),|index| {
        let start=course.bars[index].time_ms;
        let end=course.bars.get(index+1).map_or(course.chart_end_time_ms,|bar|bar.time_ms);
        (index as i64+1,((t-start)/(end-start).max(1.0)).clamp(0.0,1.0) as f32)
    });
    (floor,course.bars.len() as i64,progress)
}

pub struct GameplayRenderer {
    skin: Option<tja_skin::GameSkin>,
    result_skin: Option<tja_skin::ResultSkin>,
    ending_skin: Option<tja_skin::ending::EndingSkin>,
}

impl GameplayRenderer {
    pub fn configure_training(&mut self, directory: Option<&std::path::Path>) {
        if let (Some(skin),Some(root))=(self.skin.as_mut(),directory) { skin.activate_training(root); }
    }

    pub fn configure_play_options(&mut self, options: &tja_skin::play_options::PlayOptions) {
        if let Some(skin) = self.skin.as_mut() { skin.configure_play_options(options); }
        if let Some(skin) = self.result_skin.as_mut() { skin.configure_play_options(options); }
    }
    pub fn prewarm_result(&mut self, width: usize, height: usize, snapshot: &RenderSnapshot) {
        if !valid_result_prewarm_size(width,height) {return;}
        if let Some(result)=self.result_skin.as_mut() {
            let mut scratch=vec![0;width*height];
            result.prewarm(&mut Frame::new(&mut scratch,width,height),snapshot.scale,
                snapshot.title.as_str(),snapshot.course_index,snapshot.course_level,snapshot.auto_play);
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
        let scene = skin_dir.and_then(|dir| tja_skin::scene::SkinScene::load(dir, &[], 0).ok()).unwrap_or_default();
        Self::new_with_scene(skin_dir, &scene)
    }

    pub fn new_with_scene(skin_dir: Option<&std::path::Path>, scene: &tja_skin::scene::SkinScene) -> Self {
        Self {
            skin: skin_dir.and_then(|dir| tja_skin::GameSkin::load_with_scene(dir, scene).ok()),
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
            self.ending_skin = None;
            if let Some(skin)=self.skin.as_mut() { skin.release_kusudama_script(); }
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
                    snapshot.tower_type.as_deref(),
                    snapshot.tower_current_floor,
                    snapshot.tower_total_floors,
                );
            } else {
                frame.fill(0);
            }
            return;
        }
        if let Some(skin) = self.skin.as_mut() {
            skin.set_gameplay_actor_state(&snapshot.scene);
            skin.draw_game_background_for_course(&mut frame,snapshot.layout.background_color,
                snapshot.scale,snapshot.t,snapshot.scene.gauge,snapshot.result.cleared,
                snapshot.bpm,snapshot.scene.gogo,snapshot.course_index);
            skin.draw_gameplay_static_foreground(&mut frame,&snapshot.layout,snapshot.scale,
                snapshot.title.as_str(),snapshot.genre.as_str(),snapshot.course_index,snapshot.auto_play);
            if snapshot.course_index == 6 {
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
            }
            render_lane_overlay_frame(&mut frame, snapshot, Some(skin), false, false, false, None, true);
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
            self.ending_skin = None;
            if let Some(skin)=self.skin.as_mut() { skin.release_kusudama_script(); }
            return;
        }
        if snapshot.ending_elapsed_ms.is_none() {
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
    }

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

    pub fn render_judge_meter(&self,pixels: &mut [u32],width: usize,height: usize,
        counts: [i64;4],scale: f32) {
        let mut frame=Frame::new(pixels,width,height);
        frame.fill(0);
        if let Some(skin)=self.skin.as_ref() {
            skin.draw_judge_meter(&mut frame,counts[0],counts[1],counts[2],counts[3],scale);
        }
    }

    pub fn render_panel(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        title: &str,
        genre: &str,
        scale: f32,
    ) {
        let mut frame = Frame::new(pixels, width, height);
        frame.fill(0);
        if let Some(skin) = self.skin.as_mut() {
            skin.draw_game_panel_labels(&mut frame, title, genre, scale);
        }
    }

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
        if let Some(skin) = self.skin.as_mut() {
            skin.set_gameplay_actor_state(&snapshot.scene);
            if characters_only {
                skin.draw_gameplay_characters(&mut frame,snapshot.scale,snapshot.t,
                    snapshot.scene.gauge,snapshot.result.cleared,snapshot.bpm,snapshot.scene.gogo);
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
                frame.fill(snapshot.layout.background_color);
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
            } else {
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
        } else {
            frame.fill(snapshot.layout.background_color);
        }
    }
}

pub struct LaneRenderer {
    skin: Option<tja_skin::GameSkin>,
}

impl LaneRenderer {
    pub fn configure_training(&mut self, directory: Option<&std::path::Path>) {
        if let (Some(skin),Some(root))=(self.skin.as_mut(),directory) { skin.activate_training(root); }
    }

    pub fn new(skin_dir: Option<&std::path::Path>) -> Self {
        let scene = skin_dir.and_then(|dir| tja_skin::scene::SkinScene::load(dir, &[], 0).ok()).unwrap_or_default();
        Self::new_with_scene(skin_dir, &scene)
    }

    pub fn new_with_scene(skin_dir: Option<&std::path::Path>, scene: &tja_skin::scene::SkinScene) -> Self {
        Self {
            skin: skin_dir.and_then(|dir| tja_skin::GameSkin::load_with_scene(dir, scene).ok()),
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
        render_lane_overlay_frame(&mut frame, snapshot, self.skin.as_mut(), false, false, false, None, false);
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
        render_lane_overlay_frame(
            &mut frame,
            snapshot,
            self.skin.as_mut(),
            false,
            false,
            false,
            Some(stage_times_ns),
            false,
        );
    }

    /// Render the software lane without effects that Android composites in its
    /// transparent Canvas overlay.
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
        render_lane_overlay_frame(
            &mut frame,
            snapshot,
            self.skin.as_mut(),
            false,
            true,
            skip_taiko_flash,
            Some(stage_times_ns),
            false,
        );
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
            false,
            false,
            Some(stage_times_ns),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tja_input::Timestamp;

    #[test]
    fn player_offsets_shift_chart_time_and_judge_geometry_without_changing_audio_rate() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n1000,\n0000,\n#END\n";
        let mut base=Session::new(chart,"",None,None,None,0.0).unwrap();
        for offset in [-125.0,125.0] {
            let mut session=Session::new(chart,&format!("user_note_offset_ms={offset}\nuser_judge_offset=60\nuser_music_volume=35\nuser_effects_volume=20"),None,None,None,0.0).unwrap();
            session.report_played(24000);
            assert_eq!(session.now_ms(),500.0-offset);
            assert_eq!(session.clock.sample_rate(),base.clock.sample_rate());
            assert_eq!(session.layout_at(500.0,1.0).judge_x,base.layout_at(500.0,1.0).judge_x+60.0*base.layout.resolution_x/1280.0);
            // The user offset moves only the judgement origin: the frame sprite
            // pins to the skin position so notes visibly cross it shifted.
            assert_eq!(session.layout_at(500.0,1.0).judge_frame_x,base.layout_at(500.0,1.0).judge_frame_x);
            assert_eq!(session.layout_at(500.0,1.0).judge_frame_y,base.layout_at(500.0,1.0).judge_frame_y);
            assert_eq!(session.render_snapshot(1280,720).judge_frame_origin,base.render_snapshot(1280,720).judge_frame_origin);
            assert!((session.music_volume-0.35).abs()<0.001);
            assert!((session.se_volume-0.20).abs()<0.001);
        }
    }

    #[test]
    fn regular_snapshot_keeps_tower_fields_neutral() {
        let mut session=Session::new("BPM:120\nCOURSE:Oni\n#START\n1000,\n0000,\n#END\n","",None,None,None,0.0).unwrap();
        session.report_played(24000);
        let snapshot=session.render_snapshot(1280,720);
        assert_eq!((snapshot.tower_current_floor,snapshot.tower_total_floors,snapshot.tower_floor_progress),(1,0,0.0));
        assert_eq!(snapshot.tower_type,None);
        assert_eq!(snapshot.tower_miss_elapsed_ms,None);
    }

    #[test]
    fn tower_floor_state_preserves_legacy_order_duplicates_and_clamping() {
        let mut course=tja_core::TjaCourse::default();
        course.bars=[0.0,1000.0,1000.0,750.0].into_iter().map(|t|tja_core::TjaBar::at(t,true)).collect();
        course.chart_end_time_ms=2000.0;
        for t in [-1.0,0.0,500.0,749.0,750.0,999.0,1000.0,2000.0,3000.0] {
            let floor=course.bars.iter().rposition(|b|b.time_ms<=t).map_or(1,|i|i as i64+1);
            let progress=course.bars.iter().enumerate().rev().find(|(_,b)|b.time_ms<=t).map_or(0.0,|(i,b)| {
                let end=course.bars.get(i+1).map_or(course.chart_end_time_ms,|b|b.time_ms);
                ((t-b.time_ms)/(end-b.time_ms).max(1.0)).clamp(0.0,1.0) as f32
            });
            assert_eq!(tower_floor_state(&course,t,true),(floor,4,progress));
            assert_eq!(tower_floor_state(&course,t,false),(1,0,0.0));
        }
        assert_eq!(tower_floor_state(&tja_core::TjaCourse::default(),100.0,true),(1,0,0.0));
    }

    #[test]
    fn tower_metadata_does_not_change_regular_game_or_result_pixels() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut session=Session::new_with_skin("TITLE:Regular UI\nBPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n","",None,None,None,0.0,Some(&root),false).unwrap();
        let mut snapshot=session.render_snapshot(1280,720);
        let mut renderer=GameplayRenderer::new(Some(&root));
        let mut neutral=vec![0;1280*720];let mut irrelevant=neutral.clone();
        for result in [false,true] {
            snapshot.end_seen=result;snapshot.result_elapsed_ms=16_000.0;
            let mut other=snapshot.clone();
            other.tower_type=Some("unused".into());other.tower_current_floor=999;
            other.tower_total_floors=1000;other.tower_floor_progress=0.75;other.tower_miss_elapsed_ms=Some(15.0);
            renderer.render(&mut neutral,1280,720,&snapshot);
            renderer.render(&mut irrelevant,1280,720,&other);
            assert_eq!(neutral,irrelevant,"result={result}");
            assert!(neutral.iter().any(|p|p&0xFFFFFF!=0));
        }
    }

    #[test]
    fn regular_floor_metadata_avoids_long_chart_scans() {
        use std::hint::black_box;
        let mut course=tja_core::TjaCourse::default();
        course.bars=(0..40_000).map(|i|tja_core::TjaBar::at(i as f64*1000.0,true)).collect();
        course.chart_end_time_ms=40_000_000.0;
        let start=Instant::now();
        for _ in 0..1000 {
            let time=black_box(500.0);
            let floor=black_box(&course).bars.iter().rposition(|b|b.time_ms<=time);
            let progress=black_box(&course).bars.iter().enumerate().rev().find(|(_,b)|b.time_ms<=time);
            black_box((floor,progress));
        }
        let previous_ns=start.elapsed().as_nanos();
        let start=Instant::now();
        for _ in 0..1000 {black_box(tower_floor_state(black_box(&course),black_box(500.0),black_box(false)));}
        let regular_ns=start.elapsed().as_nanos();
        assert_eq!(tower_floor_state(&course,500.0,false),(1,0,0.0));
        println!("{{\"case\":\"regular-floor-metadata\",\"bars\":40000,\"samples\":1000,\"previous_scan_ns\":{previous_ns},\"regular_ns\":{regular_ns}}}");
    }

    #[test]
    fn big_autoplay_notes_use_one_alternating_pad_and_milestone_balloons() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n3333,\n#END";
        let mut s=Session::new_with_skin(chart,"",None,None,None,0.,None,true).unwrap();
        s.report_played(480);
        let a=s.render_snapshot(1280,720);
        assert_eq!(a.scene.taiko_pad_brightness.iter().filter(|&&v|v>0).count(),1);
    }
    #[test]
    fn normal_character_is_behind_score_but_balloon_is_above_judgement() {
        use tja_skin::GameplaySpriteTexture as T;
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\n#START\n1000,\n#END","",None,None,None,0.,Some(&root),false).unwrap();
        let mut snapshot=game.render_snapshot(1280,720);
        let mut out=vec![0.;NOTE_SPRITE_STRIDE*2048];
        let n=game.write_hardware_sprites(&snapshot,&mut out,false,false).unwrap();
        let slots=out[..n*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE).map(|c|c[0] as u16).collect::<Vec<_>>();
        let at=|t:T|slots.iter().position(|&s|s==t as u16).unwrap();
        assert!(at(T::CharacterLayer)<at(T::Score));
        Arc::make_mut(&mut snapshot.scene).balloon_actor=Some(tja_render::BalloonActorDraw {kind:NoteType::Balloon,phase:0,elapsed_ms:50.,entry_elapsed_ms:500.,position_offset:(0.,0.)});
        Arc::make_mut(&mut snapshot.scene).judge_popups.push(tja_render::JudgePopupDraw {row:0,elapsed_ms:50.});
        Arc::make_mut(&mut snapshot.scene).score_add=100;
        Arc::make_mut(&mut snapshot.scene).score_add_elapsed_ms=100.;
        let n=game.write_hardware_sprites(&snapshot,&mut out,false,false).unwrap();
        let slots=out[..n*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE).map(|c|c[0] as u16).collect::<Vec<_>>();
        let at=|t:T|slots.iter().position(|&s|s==t as u16).unwrap();
        assert!(at(T::CharacterLayer)>at(T::JudgePopup));
        assert!(at(T::ScoreAdd)>at(T::CharacterLayer));
        if let Some(puchi)=slots.iter().position(|&s|s==T::BalloonPuchi as u16) {assert!(at(T::ScoreAdd)>puchi);}

    }
    #[test]
    fn arbitrary_settings_speeds_transform_scroll_and_audio_together() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n1000,\n#END";
        let mut s=Session::new(chart,"user_scroll_speed=1.37\nuser_playback_rate=1.23",None,None,None,0.).unwrap();
        let snapshot=s.render_snapshot(1280,720);
        assert!((snapshot.bpm-147.6).abs()<0.01);
        assert!(snapshot.layout.px_per_beat>300.);
    }
    #[test]
    fn automatic_miss_does_not_show_bad_popup_but_struck_bad_does() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n1000,\n#END";
        let mut missed=Session::new(chart,"",None,None,None,0.0).unwrap();
        missed.report_played(12000);
        let snapshot=missed.render_snapshot(1280,720);
        assert_eq!(missed.result().bad,1);
        assert!(snapshot.scene.judge_popups.is_empty());
        let mut struck=Session::new(chart,"",None,None,None,0.0).unwrap();
        assert_eq!(struck.tap_at_ms(100.0,true),Some(Judge::Bad));
        assert!(struck.render_snapshot(1280,720).scene.judge_popups.iter().any(|p|p.row==2));
    }
    #[test]
    fn judge_queue_keeps_overlapping_rows_expires_by_audio_time_and_maps_special_notes() {
        let mut game=Session::new("BPM:120\nCOURSE:Oni\n#START\n1111111111111111,\n#END","",None,None,None,0.0).unwrap();
        assert_eq!(game.tap_at_ms(0.0,true),Some(Judge::Perfect));
        game.report_played(6000);
        assert_eq!(game.tap_at_ms(125.0,true),Some(Judge::Perfect));
        let snapshot=game.render_snapshot(1280,720);
        assert_eq!(snapshot.scene.judge_popups,vec![tja_render::JudgePopupDraw {row:0,elapsed_ms:125.0},
            tja_render::JudgePopupDraw {row:0,elapsed_ms:0.0}]);
        let capacity=game.judge_queue.capacity();
        for _ in 0..10 {assert_eq!(game.render_snapshot(1280,720).scene.judge_popups,snapshot.scene.judge_popups);}
        game.report_played(19680); // 410ms: retire the first, keep the second.
        let snapshot=game.render_snapshot(1280,720);
        assert!(!snapshot.scene.judge_popups.iter().any(|popup|popup.elapsed_ms>=410.0));
        assert_eq!(game.judge_queue.capacity(),capacity);
        let mut special=Session::new("BPM:120\nCOURSE:Oni\n#START\nFC00,\n0000,\n#END","",None,None,None,0.0).unwrap();
        assert_eq!(special.tap_at_ms(0.0,true),None);
        assert_eq!(special.render_snapshot(1280,720).scene.judge_popups[0].row,3);
        special.report_played(24000);
        assert_eq!(special.tap_at_ms(500.0,true),Some(Judge::Bad));
        let snapshot=special.render_snapshot(1280,720);
        assert_eq!(snapshot.scene.judge_popups[0].row,4);
        assert_eq!(special.result().mine,1);
        assert_eq!(special.result().bad,0,"a mine is not an ordinary miss");
    }

    #[test]
    fn judge_queue_snapshot_carries_jpos_in_authored_coordinates_at_each_scale() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 0 40 1\n1111,\n#END";
        let mut game=Session::new(chart,"",None,None,None,0.0).unwrap();
        game.report_played(4800);
        let large=game.render_snapshot(1280,720);
        let small=game.render_snapshot(640,360);
        assert_eq!(large.scene.judge_position_offset,small.scene.judge_position_offset);
        assert!((large.scene.judge_position_offset.0-40.0*game.layout.resolution_x/1280.0).abs()<0.001);
    }

    #[test]
    fn judge_effects_follow_frame_not_user_note_offset() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 0 40 1\n1000,\n#END";
        for offset in [-250, 0, 250] {
            for (width,height) in [(1280,720),(640,360)] {
                let mut game=Session::new(chart,&format!("user_judge_offset={offset}"),None,None,None,0.0).unwrap();
                assert_eq!(game.tap_at_ms(0.0,true),Some(Judge::Perfect));
                game.report_played(4800);
                let snap=game.render_snapshot(width,height);
                let expected=(snap.layout.judge_frame_x-game.layout.judge_frame_x*snap.scale,
                    snap.layout.judge_frame_y-game.layout.judge_frame_y*snap.scale);
                assert!((snap.scene.judge_position_offset.0*snap.scale-expected.0).abs()<0.01);
                assert!(!snap.scene.hit_impacts.is_empty());
                assert_eq!(snap.scene.hit_impacts[0].position_offset,expected);
            }
        }
    }

    #[test]
    fn rank_popups_capture_crossed_thresholds_once_and_survive_skipped_frames() {
        let chart="BPM:120\nCOURSE:Oni\nSCOREMODE:1\nSCOREINIT:1000000\nSCOREDIFF:0\n#START\n111,\n#END";
        // Exercise the authored million-point SCOREINIT, rather than AC16's
        // default per-chart normalization; this test owns popup timing.
        let mut game=Session::new(chart,"user_score_combo=1",None,None,None,0.0).unwrap();
        assert_eq!(game.tap_at_ms(0.0,true),Some(Judge::Perfect));
        assert_eq!(game.score(),1_000_000);
        assert_eq!(game.score_rank_start_ms,[Some(0.0),Some(0.0),Some(0.0),Some(0.0),Some(0.0),Some(0.0),None]);
        game.report_played(32000);
        assert_eq!(game.tap_at_ms(2000.0/3.0,true),Some(Judge::Perfect));
        let start=game.score_rank_start_ms[6].unwrap();
        assert!((start-2000.0/3.0).abs()<0.000001);
        game.report_played(48000);
        let snapshot=game.render_snapshot(1280,720);
        assert_eq!(snapshot.scene.score_rank_elapsed_ms[0],Some(1000.0));
        assert!((snapshot.scene.score_rank_elapsed_ms[6].unwrap()-1000.0/3.0).abs()<0.001);
        for _ in 0..10 {assert_eq!(game.render_snapshot(1280,720).scene.score_rank_elapsed_ms,snapshot.scene.score_rank_elapsed_ms);}
        let starts=game.score_rank_start_ms;
        game.observe_score(2000.0);
        assert_eq!(game.score_rank_start_ms,starts,"counters never rearm while score stays above a tier");
    }

    #[test]
    fn gogo_splash_keeps_all_source_frames_while_input_delivery_is_guarded() {
        for name in ["jpn-nijiiro","akira-nijiiro"] {
            let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins").join(name);
            let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n#GOGOSTART\n0000,\n#GOGOEND\n#END\n",
                "",None,None,None,0.0,Some(&root),false).unwrap();
            game.guard_input_dispatch();
            let mut buffer=vec![0.0;NOTE_SPRITE_STRIDE*4096];
            for elapsed in (0_u64..=450).step_by(15) {
                let ms=1001+elapsed; // Sample inside each 15ms cell, away from float boundaries.
                game.confirm_input_dispatch(ms*1_000_000,ms*1_000_000,ms*48);
                game.report_played(ms*48);
                let snapshot=game.render_snapshot(1280,720);
                assert!(snapshot.scene.gogo);
                assert!((snapshot.scene.gogo_effect.unwrap().elapsed_ms-(elapsed+1) as f64).abs()<0.000001);
                let count=game.write_hardware_sprites(&snapshot,&mut buffer,false,false).unwrap();
                let splash=buffer[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
                    .filter(|c|c[0] as u16==tja_skin::GameplaySpriteTexture::GogoSplash as u16).collect::<Vec<_>>();
                assert_eq!(splash.len(),if elapsed<450 {6}else{0},"{name} at {elapsed} ms");
                for draw in splash {assert_eq!(draw[3],(elapsed/15) as f32*230.0);}
            }
        }
    }

    #[test]
    fn gogo_snapshot_uses_the_chart_cue_and_an_independent_loop_clock() {
        let mut game = Session::new("BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n\
            #GOGOSTART\n#DELAY 0.02\n#GOGOEND\n0000,\n#END", "", None, None, None, 500.0).unwrap();
        assert_eq!(game.render_snapshot(1280,720).scene.gogo_effect, None);
        game.report_played(73_200); // 1525ms playback, 1025ms chart time.
        let snapshot = game.render_snapshot(1280,720);
        assert!(!snapshot.scene.gogo);
        assert_eq!(snapshot.gogo_elapsed_ms, 25.0);
        let cue = snapshot.scene.gogo_effect.unwrap();
        assert_eq!(cue.elapsed_ms, 25.0);
        assert_eq!(cue.animation_ms, 1525.0);
        for _ in 0..10 {
            assert_eq!(game.render_snapshot(1280,720).scene.gogo_effect, Some(cue));
        }
    }

    #[test]
    fn raster_lane_keeps_the_opening_curtain_above_its_effects() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
        let layout=std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
        let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\n#START\n1212,\n#END",&layout,None,None,None,0.0,Some(&root),false).unwrap();
        game.training.enabled=true;
        let entering = |game: &Session| serde_json::from_str::<serde_json::Value>(&game.training_state()).unwrap()["entering"].as_bool().unwrap();
        assert!(entering(&game), "training UI must stay hidden before the first gameplay frame");
        let mut snapshot=game.render_snapshot(1280,720);
        assert!(entering(&game), "training UI must stay hidden behind the opening curtain");
        game.fifo_start_epoch=Some(Instant::now()-std::time::Duration::from_millis(801));
        assert!(!entering(&game), "training UI becomes available when the curtain finishes");
        game.fifo_start=None;
        game.fifo_start_epoch=None;
        assert!(!entering(&game), "skins without a curtain need no artificial delay");
        game.fifo_start=tja_skin::song_loading::FifoStart::load(&root).ok();
        let mut out=vec![0.0;NOTE_SPRITE_STRIDE*2048];
        for time in [0.0,400.0,799.0] {
            snapshot.fifo_counter_ms=time;
            let count=game.write_dynamic_overlay_sprites(&snapshot,&mut out).unwrap();
            let slots=out[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE).map(|c|c[0] as u16).collect::<Vec<_>>();
            let first=slots.iter().position(|&slot|(160..=164).contains(&slot)).expect("raster path must include entrance curtain");
            assert!(slots[first..].iter().all(|slot|(160..=164).contains(slot)),"curtain must be topmost");
        }
        snapshot.fifo_counter_ms=3580.0;
        let count=game.write_dynamic_overlay_sprites(&snapshot,&mut out).unwrap();
        assert!(out[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE).all(|c|!(160..=164).contains(&(c[0] as u16))));
    }

    #[test]
    fn gogo_hardware_order_places_fire_below_chips_and_splash_below_score() {
        use tja_skin::GameplaySpriteTexture as T;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
        let mut game = Session::new_with_skin("BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n1111,\n#GOGOEND\n#END",
            &layout, None, None, None, 0.0, Some(&root), false).unwrap();
        game.report_played(4800);
        let snapshot = game.render_snapshot(1280,720);
        let mut buffer = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        let count = game.write_hardware_sprites(&snapshot, &mut buffer, false, false).unwrap();
        let slots = buffer[..count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
            .map(|command| command[0] as u16).collect::<Vec<_>>();
        let at = |kind:T| slots.iter().position(|&slot|slot == kind as u16).unwrap();
        let chip = buffer[..count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
            .position(|command|command[0] == T::Notes as u16 as f32 && command[3] > 0.0).unwrap();
        assert!(at(T::GaugeBase) < at(T::GogoFire));
        assert!(at(T::Notes) < at(T::GogoFire), "the zero-cell judge frame precedes fire");
        assert!(at(T::GogoFire) < chip);
        assert!(chip < at(T::TaikoHud));
        assert!(at(T::TaikoHud) < at(T::TaikoDonFlash));
        assert!(at(T::TaikoDonFlash) < at(T::Score));
        assert!(at(T::TaikoHud) < at(T::GogoSplash));
        assert!(at(T::GogoSplash) < at(T::Score));
        assert_eq!(slots.iter().filter(|&&slot|slot==T::GogoSplash as u16).count(),6);
        let mut flight = snapshot.clone();
        let scene = std::sync::Arc::make_mut(&mut flight.scene);
        scene.flying_notes.push(tja_render::FlyingNoteDraw { elapsed_ms:120.0, column:3 });
        scene.firework_flights.push(tja_render::FlyingNoteDraw { elapsed_ms:120.0, column:3 });
        let flight_count = game.write_hardware_sprites(&flight, &mut buffer, false, false).unwrap();
        let commands = buffer[..flight_count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE).collect::<Vec<_>>();
        let firework = commands.iter().rposition(|c|c[0] == T::Fireworks as u16 as f32).unwrap();
        let flying_note = commands.iter().position(|c|c[0] == T::Notes as u16 as f32 && c[4] == 390.0).unwrap();
        assert!(firework < flying_note, "the face of the big flying note must cover its firework trail");
        let count = game.write_dynamic_overlay_sprites(&snapshot, &mut buffer).unwrap();
        assert!(buffer[..count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
            .all(|command| ![T::GogoFire as u16, T::GogoSplash as u16, T::TaikoDonFlash as u16, T::TaikoKaFlash as u16].contains(&(command[0] as u16))),
            "separate raster mode keeps these effects inside the lane to preserve gauge/note/score ordering");
    }

    #[test]
    fn render_context_uses_live_tempo_during_an_empty_delay_with_lead_in() {
        let mut game=Session::new("BPM:120\nCOURSE:Oni\n#START\n0000,\n#BPMCHANGE 240\n#DELAY 1\n0000,\n#END\n",
            "",None,None,None,500.0).unwrap();
        assert_eq!(game.render_snapshot(1280,720).bpm,120.0);
        game.report_played(119_999); // chart time just before 2000ms
        assert_eq!(game.render_snapshot(1280,720).bpm,120.0);
        game.report_played(120_000); // tempo change, before the delayed next measure
        assert_eq!(game.render_snapshot(1280,720).bpm,240.0);
        assert_eq!(game.engine.course().bpm,120.0,"base metadata must not masquerade as live tempo");
    }

    #[test]
    fn lane_underlay_wire_keeps_frame_and_flashes_below_notes_in_both_modes() {
        use tja_skin::GameplaySpriteTexture as T;
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let layout=std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
        let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\n#START\n1200,\n#END\n",
            &layout,None,None,None,0.0,Some(&root),false).unwrap();
        game.skin.as_mut().unwrap().taiko_frame=Some(tja_render::Texture::solid(2,2,0xFF123456));
        game.tap(true);
        let mut sample=game.render_snapshot(1280,720);
        Arc::make_mut(&mut sample.scene).gogo=true;
        sample.gogo_elapsed_ms=1000.0;
        let mut buffer=vec![0.0;NOTE_SPRITE_STRIDE*2048];
        for separate in [false,true] {
            let count=if separate { game.write_dynamic_overlay_sprites(&sample,&mut buffer) }
                else { game.write_hardware_sprites(&sample,&mut buffer,false,false) }.unwrap();
            let slots=buffer[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
                .map(|command|command[0] as u16).collect::<Vec<_>>();
            let index=|texture:T| slots.iter().position(|&slot|slot==texture as u16).unwrap();
            assert!(index(T::GogoLane)<index(T::LaneFlashRed));
            assert!(index(T::LaneFlashRed)<index(T::LaneFlashHit));
            assert!(index(T::LaneFlashHit)<index(T::LaneFrame));
            if separate { assert!(!slots.contains(&(T::Notes as u16))); }
            else { assert!(index(T::LaneFrame)<index(T::Notes)); }
        }
    }

    #[test]
    fn lane_flash_counter_uses_integer_opacity_and_one_terminal_frame() {
        let mut ended = false;
        assert_eq!(lane_flash_opacity(0.0, f64::NEG_INFINITY, &mut ended), 0);
        assert_eq!(lane_flash_opacity(-1.0, 0.0, &mut ended), 0);
        for (time, opacity) in [(0.0,255),(50.0,255),(50.9,255),(51.0,252),(75.0,191),(99.0,130),(100.0,127)] {
            assert_eq!(lane_flash_opacity(time,0.0,&mut ended),opacity);
        }
        assert!(ended);
        assert_eq!(lane_flash_opacity(101.0,0.0,&mut ended),0);
        ended=false;
        assert_eq!(lane_flash_opacity(500.0,0.0,&mut ended),127,"a skipped frame still presents the terminal value once");
        assert_eq!(lane_flash_opacity(501.0,0.0,&mut ended),0);
    }

    #[test]
    fn lane_flash_inputs_keep_independent_colors_and_success_only_yellow() {
        let mut game=Session::new("BPM:120\nCOURSE:Oni\n#START\n1200,\n#END\n","",None,None,None,0.0).unwrap();
        assert_eq!(game.tap(true),Some(Judge::Perfect));
        assert_eq!(game.render_snapshot(1280,720).scene.lane_flash_opacity,[255,0,255]);
        game.report_played(3600);
        assert_eq!(game.tap(false),None,"empty Ka must still flash blue");
        assert_eq!(game.render_snapshot(1280,720).scene.lane_flash_opacity,[191,255,191]);
        game.report_played(4800);
        assert_eq!(game.render_snapshot(1280,720).scene.lane_flash_opacity,[127,255,127]);
        game.report_played(4848);
        assert_eq!(game.render_snapshot(1280,720).scene.lane_flash_opacity,[0,255,0]);
        let mut bad=Session::new("BPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n","",None,None,None,0.0).unwrap();
        bad.report_played(4320);
        assert_eq!(bad.tap(true),Some(Judge::Bad));
        assert_eq!(bad.render_snapshot(1280,720).scene.lane_flash_opacity,[255,0,0]);
    }

    #[test]
    fn android_result_prewarm_preserves_ending_assets_and_player_state() {
        let mut session=Session::new("TITLE:Prewarm target\nBPM:120\nCOURSE:Oni\n#START\n1,\n#END\n","",None,None,None,0.0).unwrap();
        let snapshot=session.result_prewarm_snapshot(640,360).unwrap();
        assert!(session.fifo_start_epoch.is_none(), "result warm-up must not consume the gameplay entrance");
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let mut renderer=GameplayRenderer::new(Some(&root));
        renderer.ending_skin=Some(tja_skin::ending::EndingSkin::new(&root));
        renderer.prewarm_result(640,360,&snapshot);
        assert!(renderer.ending_skin.is_some(),"warming must not take the real result handoff path");
        assert!(renderer.skin.is_some());
        assert!(!snapshot.end_seen);
        assert!(!session.end_seen);
        assert_eq!((session.engine.score(),session.engine.combo()),(0,0));
        assert_eq!(snapshot.result.score,0,"synthetic scores stay inside the result skin");
        assert!(session.result_prewarm_snapshot(usize::MAX,2).is_none());
        assert!(session.result_prewarm_snapshot(0,360).is_none());
    }

    #[test]
    fn result_animation_waits_for_the_first_committed_frame() {
        let mut session = Session::new("BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            "", None, None, None, 0.0).unwrap();
        session.end_seen = true;
        session.ending_duration_ms = 1000.0;
        session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(5000));
        session.hold_result_presentation(true);
        let frame = session.render_snapshot(320, 180);
        assert!(frame.end_seen);
        assert_eq!(frame.result_elapsed_ms, 0.0);
        session.hold_result_presentation(false);
        let frame = session.render_snapshot(320, 180);
        assert!(frame.result_elapsed_ms < 100.0, "cold rendering must not consume the result entrance");
    }

    #[test]
    fn result_pcm_keeps_bgm_and_scheduled_effects_after_gameplay_finishes() {
        let mut session = Session::new("BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            "", None, None, None, 0.0).unwrap();
        let audio = Arc::new(DecodedAudio { samples: vec![0.4; 48000], channels: 1, sample_rate: 48000 });
        session.result_bgm = Some(audio.clone());
        session.result_sounds = std::array::from_fn(|_| Some(audio.clone()));
        session.end_seen = true;
        session.ending_duration_ms = 0.0;
        session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(16000));
        session.start_result_bgm_if_ready();
        session.observe_result_sounds();
        let triggers = session.se_triggers;
        assert!(triggers >= 7, "gauge, five count stamps, score and result voice are scheduled");
        session.observe_result_sounds();
        assert_eq!(session.se_triggers, triggers, "result effects must not repeat every audio callback");
        let mut pcm = [0; 480];
        session.fill(&mut pcm);
        assert!(pcm.iter().any(|sample| *sample != 0), "result mixer must emit audible PCM after #END");
        session.result_sounds.fill(None);
        let mut pcm = vec![0; 48000 * 4];
        session.fill(&mut pcm);
        assert!(pcm[pcm.len()-480..].iter().any(|sample| *sample != 0), "result BGM loops after one-shot effects finish");
    }

    #[test]
    fn result_handoff_releases_ending_assets_in_both_renderer_entrypoints() {
        let mut session = Session::new("BPM:120\nCOURSE:Oni\n#START\n1,\n#END\n",
            "", None, None, None, 0.0).unwrap();
        let mut sample = session.render_snapshot(1280, 720);
        sample.ending_elapsed_ms = Some(2300.0);
        sample.result.cleared = true;
        sample.result.full_combo = true;
        sample.result.all_perfect = false;
        let dir = std::path::Path::new("../../app/src/main/assets/skins/jpn-nijiiro");
        let mut pixels = vec![0; 1280 * 720];
        for foreground in [false,true] {
            let mut renderer = GameplayRenderer::new(None);
            renderer.ending_skin = Some(tja_skin::ending::EndingSkin::new(dir));
            sample.end_seen = false;
            renderer.render_static_foreground(&mut pixels, 1280, 720, &sample);
            assert!(pixels.iter().any(|pixel| *pixel != 0));
            sample.end_seen = true;
            if foreground { renderer.render_static_foreground(&mut pixels,1280,720,&sample); }
            else { renderer.render(&mut pixels,1280,720,&sample); }
            assert!(renderer.ending_skin.is_none(), "ending cache retained on result screen");
        }
    }

    #[test]
    fn kusudama_overlay_uses_live_context_and_preserves_gpu_layer_order() {
        use std::path::Path;
        fn copy_fixture(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap() {
                let entry=entry.unwrap();
                if entry.file_type().unwrap().is_dir() { copy_fixture(&entry.path(),&to.join(entry.file_name())); }
                else { std::fs::copy(entry.path(),to.join(entry.file_name())).unwrap(); }
            }
        }
        let source=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let root=std::env::temp_dir().join(format!("kusu-lane-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        copy_fixture(&source,&root);
        std::fs::write(root.join("Graphics/5_Game/11_Balloon/Kusudama/Script.lua"),r#"
local active, finished, age = false, false, 0
function init() func:AddGraph('Kusudama_Number.png') end
function kusuIn() active=true finished=false age=0 end
function kusuBroke() finished=true age=0 end
function kusuMiss() finished=true age=0 end
function update() if finished then age=age+deltaTime if age>=0.25 then active=false end end end
function draw() if active then func:DrawRectGraph(bpm[0],300,0,0,40,48,'Kusudama_Number.png') end end
"#).unwrap();
        let layout=std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
        let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\nBALLOON:10\n#START\n#BPMCHANGE 180\n0000,\n90000080,\n0000,\n0000,\n0000,\n#END\n",
            &layout,None,None,None,0.0,Some(&root),false).unwrap();
        assert!(game.background_sprite_asset_paths().iter().any(|path|
            path.ends_with("Kusudama/Kusudama_Number.png")), "preload the Lua graph before play");
        let regular = Session::new_with_skin("BPM:180\nCOURSE:Oni\n#START\n1000,\n#END\n",
            &layout,None,None,None,0.0,Some(&root),false).unwrap();
        assert!(!regular.background_sprite_asset_paths().iter().any(|path|
            path.contains("Kusudama/")), "ordinary charts must not preload optional Kusudama images");
        assert_eq!(regular.gameplay_display_settings()[5], 0.0);
        let mut commands=vec![0.0;NOTE_SPRITE_STRIDE*2048];
        assert_eq!(game.gameplay_display_settings()[5],1.0,"Kusudama needs the complete foreground canvas, including below the lane");
        game.report_played(4800);
        let before=game.render_snapshot(1280,720);
        assert!(before.scene.kusudama.is_some());
        assert!(game.write_hardware_sprites(&before,&mut commands,false,false).is_some(),"lookahead must retain hardware notes");
        game.report_played(76_800);
        game.tap(true); // The source HUD appears only after the first accepted hit.
        let active=game.render_snapshot(1280,720);
        assert!(!active.end_seen,"stage ended before the Kusudama head: t={} cue={:?}",active.t,active.scene.kusudama);
        assert_eq!(active.bpm,180.0);
        assert_eq!(game.engine.course().bpm,120.0,"the Lua fixture must exercise a BPM change, not a constant header");
        assert!(game.write_dynamic_overlay_sprites(&active, &mut []).is_none(),
            "insufficient sprite storage must request the complete CPU fallback");
        for separate in [false, true] {
            let count = if separate { game.write_dynamic_overlay_sprites(&active,&mut commands) }
                else { game.write_hardware_sprites(&active,&mut commands,false,false) }.unwrap();
            let draws = commands[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
                .collect::<Vec<_>>();
            let lua_index = draws.iter().position(|draw| draw[0] >= 1139.0 && draw[0] < 1267.0).unwrap();
            let lua = draws[lua_index];
            assert_eq!(&lua[1..3], &[180.0,300.0], "GPU Lua gets the actual BPM");
            assert_eq!(&lua[7..9], &[40.0,48.0]);
            assert!(draws[lua_index+1..].iter().any(|draw|
                draw[0] == tja_skin::GameplaySpriteTexture::KusudamaNumber as u16 as f32),
                "remaining count must follow the Lua layer, separate={separate}");
        }
        let mut renderer=LaneRenderer::new(Some(&root));
        assert!(renderer.skin.is_some());
        let mut pixels=vec![0;1280*720];
        renderer.render(&mut pixels,1280,720,0.0,&active);
        let texture=tja_skin::texture::from_file(&root.join("Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png")).unwrap();
        let (x,y,color)=(0..48).flat_map(|y|(0..40).map(move |x|(x,y)))
            .find_map(|(x,y)| { let color=texture.pixels[y*texture.width+x]; (color>>24==255).then_some((x,y,color)) }).unwrap();
        assert_eq!(pixels[(300+y)*1280+180+x],color,"Lua layer must get the actual BPM and occlude earlier lane pixels; scale={} cue={:?} colored={}",active.scale,active.scene.kusudama,pixels.iter().filter(|pixel|**pixel==color).count());
        let mut times=[0;6];
        renderer.render_with_separate_dynamic_overlays(&mut pixels,1280,720,0.0,&active,true,&mut times);
        assert_ne!(pixels[(300+y)*1280+180+x],color,"CPU pass must not duplicate the GPU Lua effect");
        game.report_played(192_000);
        let after=game.render_snapshot(1280,720);
        assert!(after.scene.kusudama.unwrap().outcome.is_some());
        assert!(game.write_hardware_sprites(&after,&mut commands,false,false).is_some(),"completed script must restore the hardware path");
        let mut finished=after;
        finished.end_seen=true;
        renderer.render(&mut pixels,1280,720,0.0,&finished);
        assert!(!renderer.skin.as_ref().unwrap().has_kusudama_script(),"result handoff releases the Lua VM and its images even mid-effect");
    }

    #[test]
    fn untouched_balloon_does_not_start_or_replay_character_failure() {
        let make = || Session::new("BPM:120\nCOURSE:Oni\nBALLOON:20,20\n#START\n7008,\n7008,\n0000,\n#END\n",
            "",None,None,None,0.0).unwrap();
        let mut untouched = make();
        untouched.report_played(1500 * 48);
        let at_tail = untouched.render_snapshot(1280,720);
        let note = at_tail.skin_notes.iter().find(|n|n.kind==tja_core::NoteType::Balloon && n.start_ms==0.0).unwrap();
        let at_tail_x = skin_note_origin(note,&at_tail.layout,at_tail.t).0;
        untouched.report_played(1800 * 48);
        let after_tail = untouched.render_snapshot(1280,720);
        let note = after_tail.skin_notes.iter().find(|n|n.kind==tja_core::NoteType::Balloon && n.start_ms==0.0)
            .expect("untouched balloon must remain drawable after its failure is committed");
        assert!(skin_note_origin(note,&after_tail.layout,after_tail.t).0 < at_tail_x,
            "the untouched balloon scrolls away using its tail, rather than disappearing");
        assert!(after_tail.scene.balloon_actor.is_none(),
            "OpenTaiko does not start Balloon_Miss without any hits");

        let mut game = make();
        game.report_played(100 * 48);
        game.tap(true);
        game.report_played(1800 * 48);
        let first = game.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        assert_eq!(first.phase,2);
        game.report_played(3600 * 48);
        let next = game.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        assert_eq!(next.phase,2);
        assert!((next.elapsed_ms - first.elapsed_ms - 1800.0).abs() < 0.01,
            "an untouched following balloon must not restart the previous failure");
    }

    #[test]
    fn failed_balloon_does_not_restore_normal_pose_before_failure_is_committed() {
        for (bpm,end) in [(120,1500_u64),(600,300)] {
            let mut game=Session::new(&format!("BPM:{bpm}\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n5008,\n#END\n"),
                "",None,None,None,0.0).unwrap();
            game.guard_input_dispatch();
            game.report_played(4_800);
            game.input_event_at_nanos_with_audio_head(InputKind::DonLeft,100_000_000,100_000_000,4_800);
            let mut failure_seen=false;
            for ms in (end-50..end+400).step_by(10) {
                game.confirm_input_dispatch(ms*1_000_000,ms*1_000_000,ms*48);
                game.report_played(ms*48);
                let actor=game.render_snapshot(1280,720).scene.balloon_actor
                    .unwrap_or_else(||panic!("normal pose appeared between breaking and failure at {ms} ms"));
                if actor.phase==2 {
                    if !failure_seen {assert!(actor.elapsed_ms<=10.0,"failure animation starts at commitment, not midway through");}
                    failure_seen=true;
                } else {
                    assert_eq!(actor.phase,0);
                    assert!(!failure_seen,"failure must not return to breaking");
                }
            }
            assert!(failure_seen);
        }
    }

    #[test]
    fn pending_balloon_pose_still_accepts_a_delayed_on_time_final_hit() {
        let mut game=Session::new("BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n7008,\n#END\n",
            "",None,None,None,0.0).unwrap();
        game.guard_input_dispatch();
        game.report_played(4_800);
        game.input_event_at_nanos_with_audio_head(InputKind::DonLeft,100_000_000,100_000_000,4_800);
        game.confirm_input_dispatch(1_600_000_000,1_600_000_000,76_800);
        game.report_played(76_800);
        assert_eq!(game.render_snapshot(1280,720).scene.balloon_actor.unwrap().phase,0);
        game.input_event_at_nanos_with_audio_head(InputKind::DonRight,1_490_000_000,1_600_000_000,76_800);
        assert_eq!(game.render_snapshot(1280,720).scene.balloon_actor.unwrap().phase,1);
        assert_eq!(game.result().roll_hits,2);
    }

    #[test]
    fn kusudama_character_snapshot_distinguishes_idle_hit_miss_and_pop_without_balloon_flights() {
        let make = |token, hits| Session::new_with_skin(
            &format!("BPM:120\nCOURSE:Oni\nBALLOON:{hits}\n#START\n{token}0000080,\n#END\n"),
            "", None, None, None, 0.0, None, false).unwrap();
        let mut game = make('9', 2);
        game.report_played(4_800);
        let idle = game.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        let cue=game.render_snapshot(1280,720).scene.kusudama.unwrap();
        assert_eq!((cue.start_time_ms,cue.now_ms,cue.outcome),(0.0,100.0,None));
        assert_eq!((idle.kind, idle.phase), (tja_core::NoteType::Kusudama, 3));
        assert_eq!(idle.entry_elapsed_ms, 100.0);
        game.input_event_at_millis(InputKind::DonLeft, 100);
        let hit = game.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        assert_eq!(hit.phase, 0);
        game.report_played(19_200);
        let waiting = game.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        assert_eq!(waiting.phase, 3);
        assert_eq!(waiting.elapsed_ms, 100.0);
        game.input_event_at_millis(InputKind::DonRight, 400);
        let popped = game.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        let cue=game.render_snapshot(1280,720).scene.kusudama.unwrap();
        assert_eq!(cue.outcome,Some((true,400.0)));
        assert_eq!(cue.start_time_ms,0.0);
        assert_eq!((popped.kind,popped.phase), (tja_core::NoteType::Kusudama,1));
        assert!(game.flying_hits.is_empty(), "Kusudama pop must not use ordinary balloon fireworks");
        let mut missed = make('9', 2);
        missed.report_played(76_800);
        let actor = missed.render_snapshot(1280,720).scene.balloon_actor.unwrap();
        let cue=missed.render_snapshot(1280,720).scene.kusudama.unwrap();
        assert_eq!(cue.outcome,Some((false,1500.0)));
        assert_eq!(cue.start_time_ms,0.0,"missed head frames retain the original note start");
        assert_eq!((actor.kind,actor.phase), (tja_core::NoteType::Kusudama,2));
        let mut balloon = make('7', 2);
        balloon.report_played(4_800);
        assert!(balloon.render_snapshot(1280,720).scene.balloon_actor.is_none(), "ordinary balloon character starts on the first hit");
        balloon.input_event_at_millis(InputKind::DonLeft,100);
        assert_eq!(balloon.render_snapshot(1280,720).scene.balloon_actor.unwrap().kind, tja_core::NoteType::Balloon);
    }

    #[test]
    fn balloon_pop_does_not_restore_the_previous_roll_counter() {
        let chart="BPM:120\nCOURSE:Oni\nBALLOON:2\n#START\n5008,\n7008,\n5008,\n#END\n";
        for batched in [false, true] {
            let mut game=Session::new_with_skin(chart,"",None,None,None,0.0,None,true).unwrap();
            game.report_played(48_000);
            let previous=game.roll_hud_event.expect("regular roll must be visible");
            assert!(game.render_snapshot(1280,720).scene.roll_hud.unwrap().hits>2);
            if !batched {
                game.report_played(96_000);
                assert!(game.render_snapshot(1280,720).scene.roll_hud.unwrap().kind.is_balloon());
            }
            game.report_played(134_400);
            let popped=game.render_snapshot(1280,720);
            assert!(popped.scene.balloon_actor.is_some_and(|a|a.phase==1));
            assert!(game.roll_hud_event.is_none(),"balloon must retire regular roll state");
            assert!(popped.scene.roll_hud.is_none(),"previous count must not reappear after pop");
            game.report_played(196_800);
            let next=game.roll_hud_event.expect("a new regular roll still shows its own count");
            assert_ne!(previous.0,next.0);
            assert!(game.render_snapshot(1280,720).scene.roll_hud.is_some());
        }
    }

    #[test]
    fn autoplay_combo_clock_uses_each_judgement_time_when_audio_updates_are_batched() {
        let make = || Session::new_with_skin(
            "BPM:120\nCOURSE:Oni\n#START\n1100,\n#END\n",
            "", None, None, None, 0.0, None, true).unwrap();
        let mut batched = make();
        batched.report_played(28_800);
        let a = batched.render_snapshot(1280, 720);
        let mut frequent = make();
        for frame in (0..=28_800).step_by(480) { frequent.report_played(frame); }
        let b = frequent.render_snapshot(1280, 720);
        assert_eq!(a.scene.combo, 2);
        assert_eq!(a.scene.combo_animation.bounce_tick, 9);
        assert_eq!(a.scene.combo_animation, b.scene.combo_animation);
    }

    #[test]
    fn roll_score_does_not_restart_the_combo_bounce_clock() {
        let mut session = Session::new(
            "BPM:120\nCOURSE:Oni\n#START\n15000800,\n#END\n",
            "", None, None, None, 0.0).unwrap();
        session.report_played(0);
        assert_eq!(session.tap_at_ms(0.0, true), Some(Judge::Perfect));
        session.report_played(16_800); // 350 ms, inside the roll
        session.tap_at_ms(350.0, true);
        let snapshot = session.render_snapshot(1280, 720);
        assert_eq!(snapshot.scene.combo, 1);
        assert_eq!(snapshot.scene.roll_hits, 1);
        assert_eq!(snapshot.scene.score_add_elapsed_ms, 0.0);
        assert_eq!(snapshot.scene.combo_animation.bounce_tick, 12,
            "roll score must leave the previous note's settled bounce alone");
    }

    #[test]
    fn score_pulse_starts_on_add_and_restarts_active_animation_at_step_one() {
        // Hits at 0, 62.5 and 500ms. No missed intervening notes can capture
        // the last input under the default first-pending-note judgement.
        let chart = "BPM:120\nCOURSE:Oni\n#START\n11000000100000000000000000000000,\n#END\n";
        let mut session = Session::new(&chart, "", None, None, None, 0.0).unwrap();
        assert_eq!(session.render_snapshot(1280,720).scene.score_pulse_elapsed_ms, None);
        session.report_played(0);
        assert_eq!(session.tap_at_ms(0.0,true),Some(Judge::Perfect));
        assert_eq!(session.render_snapshot(1280,720).scene.score_pulse_elapsed_ms, Some(0.0));
        session.report_played(3000); // 62.5ms at 48kHz; previous pulse unfinished.
        assert_eq!(session.tap_at_ms(62.5,true),Some(Judge::Perfect));
        assert_eq!(session.render_snapshot(1280,720).scene.score_pulse_elapsed_ms, Some(13.0));
        session.report_played(24000);
        assert_eq!(session.tap_at_ms(500.0,true),Some(Judge::Perfect));
        assert_eq!(session.render_snapshot(1280,720).scene.score_pulse_elapsed_ms, Some(0.0));
    }

    #[test]
    fn play_options_reach_the_gameplay_chart_layout_and_audio() {
        let mut options = tja_skin::play_options::PlayOptions::new(false);
        options.values[0] = 11;
        options.values[1] = 1;
        options.values[2] = 1;
        options.values[9] = 15;
        let session = Session::new_with_skin_course_options(
            "BPM:120\nCOURSE:Oni\n#START\n1234,\n#END\n",
            "",
            Some(DecodedAudio {
                samples: vec![0.0; 192000],
                channels: 2,
                sample_rate: 48000,
            }),
            None,
            None,
            0.0,
            None,
            false,
            Some(3),
            Some(&options),
        )
        .unwrap();
        assert_eq!(
            session.layout.px_per_beat,
            GameplayLayout::default().px_per_beat * 2.0
        );
        assert_eq!(session.layout.stealth, 1);
        assert_eq!(
            session.engine.course().notes[0].kind,
            tja_core::NoteType::Kat
        );
        assert_eq!(session.engine.course().bpm, 240.0);
        assert_eq!(session.mixer.bgm_duration_frames(), 48000);
        assert!(!option_note_is_visible(
            1,
            tja_skin::GameplaySpriteTexture::Notes
        ));
        assert!(option_note_is_visible(
            1,
            tja_skin::GameplaySpriteTexture::Senotes
        ));
        assert!(!option_note_is_visible(
            2,
            tja_skin::GameplaySpriteTexture::Senotes
        ));
    }

    #[test]
    fn open_taiko_skin_defaults_follow_authored_resolution_and_keep_mobile_overrides() {
        let dir = std::env::temp_dir().join(format!(
            "tjapocket_skin_layout_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SkinConfig.ini"),
            "Resolution=1280,720\n#include GameConfig.ini\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("GameConfig.ini"),
            "Game_ScrollField_X=349,349\nGame_ScrollField_Y=191,368\nGame_Lane_Y=191,368\nGame_Notes_Size=130,130\nGame_Notes_Interval=960\n",
        )
        .unwrap();

        let defaults = gameplay_layout_defaults_for_skin(&dir).unwrap();
        assert_eq!(defaults.resolution_x, 1280.0);
        assert_eq!(defaults.resolution_y, 720.0);
        assert_eq!(defaults.judge_x, 349.0);
        assert_eq!(defaults.note_y, 191.0);
        assert_eq!(defaults.lane_y, 191.0);
        assert_eq!(defaults.judge_frame_x, 414.0);
        assert_eq!(defaults.judge_frame_y, 256.0);
        assert_eq!(defaults.px_per_beat, 240.0);
        assert_eq!(defaults.note_radius, 65.0);
        assert!((defaults.drum_cx - 640.0).abs() < 0.01);
        assert!((defaults.drum_cy - 686.6667).abs() < 0.01);

        let configured = GameplayLayout::from_ini_with_defaults(
            "[Gameplay]\njudge_x=360\n[TjaPocket]\ntouch_drum_cx=600\n",
            defaults,
        );
        assert_eq!(configured.judge_x, 360.0);
        assert_eq!(configured.note_y, 191.0);
        assert_eq!(configured.px_per_beat, 240.0);
        assert_eq!(configured.drum_cx, 600.0);

        std::fs::write(
            dir.join("SkinConfig.ini"),
            "Resolution=1920,1080\n#include GameConfig.ini\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("GameConfig.ini"),
            "Game_ScrollField_X=523,523\nGame_ScrollField_Y=286,552\nGame_Lane_Y=287,552\nGame_Notes_Size=195,195\nGame_Notes_Interval=960\n",
        )
        .unwrap();
        let hd = gameplay_layout_defaults_for_skin(&dir).unwrap();
        assert_eq!(hd.resolution_x, 1920.0);
        assert_eq!(hd.judge_x, 523.0);
        assert_eq!(hd.note_y, 286.0);
        assert_eq!(hd.lane_y, 287.0);
        assert_eq!(hd.judge_frame_x, 620.5);
        assert_eq!(hd.px_per_beat, 360.0);
        assert_eq!(hd.note_radius, 97.5);
        assert_eq!(hd.drum_cx, 960.0);
        assert_eq!(hd.drum_cy, 1030.0);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mtaiko_pad_lights_decay_independently_in_open_taiko_steps() {
        let hit_ms = 1_000.0;
        assert_eq!(mtaiko_pad_brightness(hit_ms, hit_ms), 8);
        assert_eq!(mtaiko_pad_brightness(hit_ms + 19.0, hit_ms), 8);
        assert_eq!(mtaiko_pad_brightness(hit_ms + 20.0, hit_ms), 7);
        assert_eq!(mtaiko_pad_brightness(hit_ms + 80.0, hit_ms), 4);
        assert_eq!(mtaiko_pad_brightness(hit_ms + 160.0, hit_ms), 0);
        assert_eq!(mtaiko_pad_brightness(hit_ms - 1.0, hit_ms), 0);

        let pads = [hit_ms, f64::NEG_INFINITY, hit_ms - 40.0, f64::NEG_INFINITY]
            .map(|pad_hit| mtaiko_pad_brightness(hit_ms + 20.0, pad_hit));
        // A pad struck 40ms before the sampled frame sits three OpenTaiko steps
        // into the 8-step decay, so it still shows brightness 5.
        assert_eq!(pads, [7, 0, 5, 0]);
    }

    #[test]
    fn dan_and_tower_hide_the_regular_soul_gauge() {
        assert!(regular_gauge_is_visible(3));
        assert!(!regular_gauge_is_visible(5));
        assert!(!regular_gauge_is_visible(6));
    }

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
        assert_eq!(session.logical_resolution(), Some((1280, 720)));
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
                .write_hardware_sprites(&sample, &mut sprites, false, false)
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
        session.start_result_bgm_if_ready();
        assert!(
            !session.result_bgm_started,
            "result BGM waits through the ending"
        );
        assert_eq!(session.render_snapshot(320, 180).result_elapsed_ms, 0.0);
        session.result_wall_start = Some(Instant::now() - std::time::Duration::from_millis(7000));
        assert!(!session.ending());
        assert!(session.end_seen());
        session.start_result_bgm_if_ready();
        assert!(
            session.result_bgm_started,
            "result BGM starts with the result stage"
        );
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
    fn lead_in_plays_don_and_ka_immediately_without_starting_bgm() {
        for don in [true, false] {
            let sound = DecodedAudio {
                samples: vec![0.5, 0.25, -0.25, -0.5], channels: 1, sample_rate: 48000,
            };
            let mut session = Session::new(CHART, "", Some(bgm()), Some(sound.clone()), Some(sound), 1000.0).unwrap();
            assert_eq!(session.tap(don), None);
            let mut out = [0i16; 8];
            session.fill(&mut out);
            assert_eq!(out, [8191,8191,4095,4095,-4095,-4095,-8191,-8191],
                "lead-in must delay only BGM, not the player's drum sound");
            assert_eq!(session.mixer.bgm_frame(), 0);
            assert_eq!(session.mixer.output_frame(), 4);
            let mut silence = vec![0; (48000-4)*2];
            session.fill(&mut silence);
            assert!(silence.iter().all(|sample| *sample == 0));
            assert_eq!(session.mixer.bgm_frame(), 0);
            session.fill(&mut out);
            assert_eq!(out, [3276;8], "the completed lead-in hit must not replay when BGM starts");
            assert_eq!(session.mixer.bgm_frame(), 4);
            assert_eq!(session.clock.written_frames(), session.mixer.output_frame());
            assert_eq!(session.mixer.se_mixed_frames(), 4);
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
    fn balloon_character_is_above_the_post_note_taiko_panel() {
        let source=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let root=std::env::temp_dir().join(format!("balloon-occlusion-{}",std::process::id()));
        let character=root.join("Graphics/11_Characters/0");
        std::fs::create_dir_all(character.join("Balloon_Breaking")).unwrap();
        std::fs::create_dir_all(root.join("Graphics/5_Game/6_Taiko")).unwrap();
        std::fs::write(root.join("SkinConfig.ini"),"Game_Chara_Bounds=0,191,349,130\nGame_Taiko_Background_X=0\nGame_Taiko_Background_Y=191\nGame_Taiko_X=0\nGame_Taiko_Y=191\n").unwrap();
        std::fs::write(character.join("CharaConfig.txt"),"Game_Chara_Balloon_Delay=0\n").unwrap();
        std::fs::copy(source.join("Graphics/5_Game/Notes.png"),root.join("Graphics/5_Game/Notes.png")).unwrap();
        std::fs::copy(source.join("Graphics/5_Game/12_Lane/Background_Main.png"),character.join("Balloon_Breaking/0.png")).unwrap();
        std::fs::copy(source.join("Graphics/5_Game/6_Taiko/1P_Background.png"),root.join("Graphics/5_Game/6_Taiko/1P_Background.png")).unwrap();
        let layout=std::fs::read_to_string(source.join("TjaPocketGameplay.ini")).unwrap();
        let mut session=Session::new("BPM:120\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n#END\n",
            &layout,None,None,None,0.0).unwrap();
        let mut snapshot=session.render_snapshot(1280,720);
        snapshot.t=500.0;
        snapshot.fifo_counter_ms=1000.0;
        Arc::make_mut(&mut snapshot.scene).taiko_pad_brightness=[8,8,0,0];
        Arc::make_mut(&mut snapshot.scene).balloon_actor=Some(tja_render::BalloonActorDraw {
            kind:tja_core::NoteType::Balloon,phase:0,elapsed_ms:50.0,entry_elapsed_ms:500.0,
            position_offset:(0.0,0.0)});
        let mut renderer=GameplayRenderer::new(Some(&root));
        let skin=renderer.skin.as_mut().unwrap();
        skin.taiko_don=Some(tja_render::Texture::solid(698,130,0xFFFF0000));
        skin.set_gameplay_actor_state(&snapshot.scene);
        let mut actor=vec![0;1280*720];
        skin.draw_gameplay_characters(&mut Frame::new(&mut actor,1280,720),1.0,500.0,0.0,false,120.0,false);
        let mut pixels=vec![0;actor.len()];
        renderer.render(&mut pixels,1280,720,&snapshot);
        let overlap=(191..321).flat_map(|y|(0..349).map(move|x|y*1280+x))
            .filter(|&i|actor[i]==0xFF253D49).collect::<Vec<_>>();
        assert!(!overlap.is_empty(),"fixture must overlap the opaque TaikoHud");
        assert!(overlap.iter().any(|&i|pixels[i]==0xFF253D49),
            "the post-note panel must not erase the balloon character");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn external_drums_bypass_queued_bgm_without_double_playback_and_fallback_is_audible() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n#DELAY 0.1\n1,\n#END\n";
        let se=DecodedAudio {samples:vec![0.5;480],channels:1,sample_rate:48_000};
        let mut song=bgm();song.samples.fill(0.0);
        let mut s=Session::new(chart,"",Some(song),Some(se),None,0.0).unwrap();
        assert!(s.drum_samples().is_none(), "incomplete banks retain PCM output");
        s.set_external_drums(true);
        s.fill(&mut [0;20_000]);
        s.report_played(4_800);
        s.input_event_at_nanos_with_audio_head(InputKind::DonLeft,100_000_000,100_000_000,4_800);
        assert_eq!(s.result().perfect,1);
        let mut commands=[0.0;256];
        assert_eq!(s.drain_drum_requests(&mut commands),1);
        assert_eq!(&commands[..4],&[0.0,1.0,0.0,100_000_000.0]);
        assert_eq!(s.drain_drum_requests(&mut commands),0,"each request drains once");
        let mut pcm=[0;8];s.fill(&mut pcm);
        assert_eq!(pcm,[0;8],"drum must not also enter the BGM queue");
        crate::input_delivery::InputDelivery::DrumFallback {don:true,gain:1.0}.apply(&mut s);
        s.fill(&mut pcm);
        assert!(pcm[0]>8000,"a rejected platform voice must retain the mixer fallback");
    }

    #[test]
    fn external_drums_preserve_balloon_final_hit_replacement_and_capacity_fallback() {
        let chart="BPM:120\nCOURSE:Oni\nBALLOON:1\n#START\n7008,\n#END\n";
        let se=DecodedAudio {samples:vec![0.5;480],channels:1,sample_rate:48_000};
        let mut s=Session::new(chart,"",Some(bgm()),Some(se.clone()),None,0.0).unwrap();
        s.se_balloon=Some(Arc::new(se));s.set_external_drums(true);
        s.tap_at_ms(0.0,true);
        assert!(s.drum_requests.is_empty(),"pop replaces the final Don on both output paths");
        assert_eq!(s.result().roll_hits,1);
        for _ in 0..65 {s.play_drum_sound(true,true);}
        assert_eq!(s.drum_requests.len(),64,"queue stays bounded without dropping excess hits");
        let mut pcm=[0;8];s.fill(&mut pcm);
        assert!(pcm[0]>8000,"overflow retains the ordinary PCM path");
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
            roll_tint: 0xFFFF_FFFF,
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
            roll_tint: 0xFFFF_FFFF,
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
            roll_tint: 0xFFFF_FFFF,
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
                .write_hardware_sprites(&snapshot, &mut commands, false, false)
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
            .write_hardware_sprites(&snapshot, &mut sprites, true, false)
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
        // The stream paints newest-first (later notes under earlier ones near
        // the judge line), so locate each note by its Notes.png cell instead
        // of assuming chronological command order.
        let mut last_note_command = 0usize;
        for (kind, column) in standard {
            let note = snapshot
                .skin_notes
                .iter()
                .find(|note| note.kind == kind)
                .expect("standard note is present in the visible-note snapshot");
            let notes_slot = tja_skin::GameplaySpriteTexture::Notes as u8 as f32;
            let command_index = sprites
                .chunks_exact(NOTE_SPRITE_STRIDE)
                .take(count)
                .position(|c| {
                    c[0] == notes_slot
                        && c[3] == (column * cell_w) as f32
                        && c[4] == (row * cell_h) as f32
                })
                .unwrap_or_else(|| panic!("{kind:?} emits its Notes.png column {column}"));
            let offset = command_index * NOTE_SPRITE_STRIDE;
            assert_eq!(sprites[offset], 0.0, "regular Notes.png texture");
            assert_eq!(sprites[offset + 3], (column * cell_w) as f32);
            assert_eq!(sprites[offset + 4], (row * cell_h) as f32);
            assert_eq!(sprites[offset + 5], cell_w as f32);
            assert_eq!(sprites[offset + 6], cell_h as f32);
            assert_eq!(sprites[offset + 11], snapshot.t as f32);
            assert_eq!(sprites[offset + 12], note.velocity.0);
            assert_eq!(sprites[offset + 13], note.velocity.1);
            last_note_command = last_note_command.max(command_index);
            if let Some((sheet, senote_row)) = skin.senote_sprite_for_note(kind, None) {
                let expected_sheet = match sheet {
                    tja_skin::SenoteSheet::Main => 1.0,
                    tja_skin::SenoteSheet::Extension => 2.0,
                };
                let senote_row_y = (senote_row * skin.senote_cell.1 as usize) as f32;
                let senote_index = sprites
                    .chunks_exact(NOTE_SPRITE_STRIDE)
                    .take(count)
                    .position(|c| c[0] == expected_sheet && c[4] == senote_row_y)
                    .unwrap_or_else(|| panic!("{kind:?} emits its SENote row {senote_row}"));
                last_note_command = last_note_command.max(senote_index);
            }
        }
        assert!(
            count > last_note_command,
            "dynamic HUD sprites follow the note layer"
        );
        // The soul gauge stays on the software layer; the hardware stream's
        // post-note HUD is the Mtaiko occluder that hides chips entering the
        // left player panel.
        let occluder_slot = tja_skin::GameplaySpriteTexture::TaikoHud as u8;
        assert!(
            texture_slots[last_note_command..].contains(&occluder_slot),
            "the Mtaiko occluder follows the note layer"
        );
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
            .write_hardware_sprites(&snapshot, &mut sprites, true, false)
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
            .write_hardware_sprites(&snapshot, &mut sprites_without_background, false, false)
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

        let mut background_sprites = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
        let background_count = session
            .write_hardware_sprites(&snapshot, &mut background_sprites, true, true)
            .expect("Script.lua backgrounds can be collected without note textures");
        assert!(background_count > 0);
        assert!(background_sprites
            .chunks_exact(NOTE_SPRITE_STRIDE)
            .take(background_count)
            .all(|command| (command[0] as u16) >= background_slot_start
                && (command[0] as u16) < background_slot_end));
    }

    #[test]
    fn kusudama_character_wire_keeps_phase_slots_and_rejects_uncached_long_strips() {
        use tja_skin::{GameplaySpriteDraw, GameplaySpriteTexture as T};
        let mut draw = GameplaySpriteDraw {
            texture:T::KusudamaCharaBreaking,dynamic_texture_index:Some(127),
            source:(0,0,2,2),destination:(10.0,20.0,2.0,2.0),opacity:1.0,tint:0xFFFFFFFF,
            anchor_time_ms:0.0,velocity:(0.0,0.0),rotation_degrees:0.0,flip_x:false,
            blend_mode:tja_render::BlendMode::Normal,
        };
        for (texture, slot) in [(T::KusudamaCharaBreaking,754),(T::KusudamaCharaBroke,882),
            (T::KusudamaCharaMiss,1010),(T::KusudamaCharaIdle,1138),(T::GaugeRainbow,1405)] {
            draw.texture=texture;
            let mut count=0;
            let mut output=[0.0;NOTE_SPRITE_STRIDE];
            assert!(write_note_sprite_command(&mut output,&mut count,draw));
            assert_eq!(output[0],slot as f32);
            draw.dynamic_texture_index=Some(128);
            count=0;
            assert!(!write_note_sprite_command(&mut output,&mut count,draw));
            assert_eq!(count,0,"long strips must request CPU fallback instead of another phase's image");
            draw.dynamic_texture_index=Some(127);
        }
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
        for mode in [tja_render::BlendMode::Normal,tja_render::BlendMode::Add,tja_render::BlendMode::Multi,tja_render::BlendMode::Sub,tja_render::BlendMode::Screen] {
            for flip in [false,true] {
                let mut count=0;
                assert!(write_note_sprite_command(&mut output,&mut count,tja_skin::GameplaySpriteDraw { blend_mode:mode,flip_x:flip,..command }));
                let flags=output[15] as u8;
                assert_eq!(flags & 7,mode as u8);
                assert_eq!((flags & 8)!=0,flip);
            }
        }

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
    fn completed_roll_keeps_scrolling_until_its_tail_leaves_the_view() {
        for auto in [false, true] {
            let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\n#START\n5008,\n1111,\n#END\n",
                "",None,None,None,0.0,None,auto).unwrap();
            game.report_played(76_800); // 1600ms, after the 1500ms end chip.
            let snapshot=game.render_snapshot(1280,720);
            assert_eq!(game.engine.state_of(0),NoteState::Done);
            let roll=snapshot.skin_notes.iter().find(|n|n.kind==tja_core::NoteType::Roll)
                .expect("judgement completion must not erase a visible roll tail");
            assert!(roll.roll_tail.unwrap().0>0.0);
            assert!(roll.x<snapshot.layout.judge_x);
        }
    }

    #[test]
    fn balloon_note_and_inflated_balloon_are_mutually_exclusive() {
        let mut game=Session::new_with_skin("BPM:120\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n#END\n",
            "",None,None,None,0.0,None,false).unwrap();
        game.report_played(4_800);
        let before=game.render_snapshot(1280,720);
        assert!(before.skin_notes.iter().any(|n|n.kind==tja_core::NoteType::Balloon));
        assert!(before.scene.roll_hud.is_none());
        game.input_event_at_millis(InputKind::DonLeft,100);
        let after=game.render_snapshot(1280,720);
        assert!(!after.skin_notes.iter().any(|n|n.kind==tja_core::NoteType::Balloon));
        assert!(after.scene.roll_hud.is_some_and(|h|h.kind==tja_core::NoteType::Balloon && h.hits==1));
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
            .write_hardware_sprites(&snapshot, &mut sprites, true, false)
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
            roll_tint: 0xFFFF_FFFF,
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
    fn character_miss_state_survives_skipped_display_frames_and_recovers_on_a_hit() {
        let chart = "BPM:120\nCOURSE:Oni\n#START\n1,\n1,\n1,\n1,\n1,\n1,\n1,\n1,\n#END\n";
        let mut session = Session::new(chart, "", Some(bgm()), None, None, 0.0).unwrap();
        session.report_played(11_000 * 48);
        assert_eq!(session.render_snapshot(1280, 720).scene.character_misses, 6);
        session.report_played(12_000 * 48);
        let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
        let event = InputEvent::new(InputKind::DonLeft, Timestamp::from_nanos(12_000_000_000));
        assert_eq!(session.input_event(event, timeline), Some(Judge::Perfect));
        assert_eq!(session.render_snapshot(1280, 720).scene.character_misses, 0);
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

#[cfg(test)]
mod training_tests {
    use super::*;
    #[test]
    fn training_background_clock_survives_pause_seek_and_rate_changes() {
        let mut s=practice();
        s.training_command(0,0.0);
        let song=s.now_ms();
        s.training.animation_epoch=Some(Instant::now()-std::time::Duration::from_secs(2));
        let first=s.render_snapshot(1280,720).scene.training_background_ms.unwrap();
        assert!(first>=2000.0);
        assert_eq!(s.now_ms(),song);
        s.training_command(4,1.0);
        s.training_command(15,4000.0);
        let next=s.render_snapshot(1280,720).scene.training_background_ms.unwrap();
        assert!(next>=first && next-first<1000.0,"seek and rate must not reset or scale the clock");
        assert_eq!(s.now_ms(),4000.0);
    }
    fn practice() -> Session {
        let mut session=Session::new("BPM:120\nCOURSE:Oni\n#START\n1000,\n#GOGOSTART\n2000,\n#GOGOEND\n5008,\n1000,\n#END", "training_mode=1",None,None,None,0.0).unwrap();
        session.training.scroll_ms=0.0; session
    }
    #[test]
    fn enabling_auto_mid_measure_discards_manual_input_guard_and_tracks_audio() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n1111,\n1111,\n#END";
        let mut s=Session::new(chart,"training_mode=1",None,None,None,0.0).unwrap();
        s.report_played(12_000); // 250 ms, halfway to the next note
        s.guard_input_dispatch();
        assert!(s.input_dispatch_ms.is_some());
        s.training_command(0,0.0);
        s.guard_input_dispatch(); // a delayed manual input boundary can arrive around the pause
        s.training_command(8,0.0);
        assert_eq!(s.input_dispatch_ms,None);
        s.training_command(11,0.0);
        s.report_played(48_000); // one second after resuming
        assert!((s.now_ms()-1250.0).abs()<0.1);
        assert!(s.engine.now_ms()>1200.0,"autoplay judgement must follow the audio head");
        assert!(s.result().perfect>=2,"future notes should be judged when reached");
        assert_eq!(s.result().bad,0);
        s.training_command(8,0.0);
        s.guard_input_dispatch();
        assert!(s.input_dispatch_ms.is_some(),"manual mode must retain input protection");
        s.reset_input_timeline();
        assert!(s.input_dispatch_ms.is_some(),"resetting input mapping must preserve the manual delivery guard");
    }
    #[test]
    fn fixed_modes_preserve_timing_and_restore_chart_speed() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n#SCROLL 2\n1000,\n#BPMCHANGE 240\n#SCROLL 0.5\n1000,\n#END";
        let mut s=Session::new(chart,"training_mode=1",None,None,None,0.0).unwrap();
        let original=s.engine.course().notes.iter().map(|n|(n.time_ms,n.bpm,n.scroll)).collect::<Vec<_>>();
        assert_eq!(original.iter().map(|n|n.1).collect::<Vec<_>>(),vec![120.,240.]);
        s.training_command(0,0.0);
        s.training_command(18,180.0);
        assert!(s.engine.course().notes.iter().all(|n|n.bpm==180. && n.scroll==1.));
        assert_eq!(s.engine.course().notes.iter().map(|n|n.time_ms).collect::<Vec<_>>(),original.iter().map(|n|n.0).collect::<Vec<_>>());
        s.training_command(19,1.5);
        assert_eq!(s.engine.course().notes.iter().map(|n|n.bpm).collect::<Vec<_>>(),vec![120.,240.]);
        assert!(s.engine.course().notes.iter().all(|n|n.scroll==1.5));
        let course=s.engine.course();
        let distance = |note: &tja_core::TjaNote| note_position(&s.layout,course,note,note.time_ms-500.0,0).0-s.layout.judge_x;
        let slow=distance(&course.notes[0]); let fast=distance(&course.notes[1]);
        assert!((fast-2.0*slow).abs()<=1.0, "BPM change must change travel speed: {slow}, {fast}");
        assert_eq!(s.engine.active_notes().iter().map(|n|n.scroll).collect::<Vec<_>>(),vec![1.5,1.5]);
        s.training_command(18,0.0);
        assert_eq!(s.engine.course().notes.iter().map(|n|(n.time_ms,n.bpm,n.scroll)).collect::<Vec<_>>(),original);
        assert_eq!(s.engine.active_notes().iter().map(|n|n.scroll).collect::<Vec<_>>(),vec![2.0,0.5]);
        for settings in ["user_fixed_bpm=180", "user_training_fixed_scroll=1.5"] {
            let mut restored=Session::new(chart,&format!("training_mode=1\n{settings}"),None,None,None,0.0).unwrap();
            if settings.starts_with("user_fixed_bpm") { assert!(restored.engine.course().notes.iter().all(|n|n.bpm==180.)); }
            else { assert!(restored.engine.course().notes.iter().all(|n|n.scroll==1.5)); }
            restored.training_command(0,0.0);
            restored.training_command(18,0.0);
            assert_eq!(restored.engine.course().notes.iter().map(|n|(n.time_ms,n.bpm,n.scroll)).collect::<Vec<_>>(),original);
        }
        let normal=Session::new(chart,"user_training_fixed_scroll=1.5",None,None,None,0.0).unwrap();
        assert!(normal.engine.course().notes.iter().all(|note|note.scroll==1.5));
        assert_eq!(normal.engine.course().notes.iter().map(|note|note.bpm).collect::<Vec<_>>(),vec![120.,240.]);
    }
    #[test]
    fn fixed_bpm_follows_playback_rate_before_visual_override() {
        let chart="BPM:137.5\nCOURSE:Oni\n#START\n1000,\n#BPMCHANGE 240\n1000,\n#END";
        let mut s=Session::new(chart,"training_mode=1\nuser_fixed_bpm=180\nuser_playback_rate=0.5",None,None,None,0.0).unwrap();
        assert_eq!(s.training.base_bpm,137.5);
        let motion=|s:&Session| {
            let n=&s.engine.course().notes[1];
            let (x,_)=note_position(&s.layout,s.engine.course(),n,n.time_ms-500.0*s.training.rate,0);
            x-s.layout.judge_x
        };
        let expected=motion(&s);
        s.training_command(0,0.0);
        for rate in [1.0,2.0,0.5] {
            let steps=(rate*10.0-s.training.rate*10.0).round();
            s.training_command(4,steps);
            assert!((s.training.rate-rate).abs()<0.0001);
            assert!((motion(&s)-expected).abs()<=1.0,"fixed visual speed changed at {rate}x");
            assert!((s.engine.course().notes[1].bpm*s.training.rate-180.0).abs()<0.001);
        }
        let mut normal=Session::new(chart,"training_mode=0\nuser_fixed_bpm=180\nuser_playback_rate=2.0",None,None,None,0.0).unwrap();
        let n=&normal.engine.course().notes[1];
        let (x,_)=note_position(&normal.layout,normal.engine.course(),n,n.time_ms-500.0,0);
        assert!(((x-normal.layout.judge_x)-expected).abs()<=1.0);
        normal.training_command(0,0.0);
    }
    #[test]
    fn fixed_scroll_updates_all_branch_routes() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n1000,\n#BRANCHSTART p,50,80\n#N\n#SCROLL 2\n1000,\n#E\n#SCROLL 0.5\n2000,\n#M\n#SCROLL 3\n3000,\n#BRANCHEND\n#END";
        let mut s=Session::new(chart,"training_mode=1",None,None,None,0.0).unwrap();
        let original=s.engine.course().branch_segments.clone();
        assert!(original.iter().flat_map(|routes|routes.iter().flatten()).count()>=3);
        s.training_command(0,0.0); s.training_command(19,1.5);
        assert!(s.engine.course().branch_segments.iter().flat_map(|routes|routes.iter().flatten()).all(|note|note.scroll==1.5));
        s.training_command(9,2.0);
        assert!(s.engine.active_notes().iter().all(|note|note.scroll==1.5));
        s.training_command(18,0.0);
        let expected=original.iter().flat_map(|routes|routes.iter().flatten()).map(|n|n.scroll).collect::<Vec<_>>();
        let actual=s.engine.course().branch_segments.iter().flat_map(|routes|routes.iter().flatten()).map(|n|n.scroll).collect::<Vec<_>>();
        assert_eq!(actual,expected);
    }
    #[test]
    fn restored_bookmarks_are_course_specific_sorted_and_bounded() {
        let chart="BPM:120\nCOURSE:Oni\n#START\n1000,\n2000,\n5008,\n1000,\n#END";
        let session=Session::new(chart, "training_mode=1\ntraining_bookmarks_2=2\ntraining_bookmarks_3=3,1,3,0,99",None,None,None,0.0).unwrap();
        assert_eq!(session.training.bookmarks, vec![0,2]);
        let state: serde_json::Value=serde_json::from_str(&session.training_state()).unwrap();
        assert_eq!(state["course"], 3);
        assert_eq!(state["bookmarks"][0][0], 1);
        assert_eq!(state["bookmarks"][1][0], 3);
    }
    #[test]
    fn bookmark_toggle_uses_current_measure_without_seeking_and_during_scroll() {
        let mut s=practice();
        s.training_command(0,0.0);s.training_command(15,2000.0);
        let now=s.now_ms();let score=s.score();
        s.training_command(5,0.0);assert_eq!(s.training.bookmarks,vec![1]);
        s.training.scroll_ms=1000.0;s.training.scroll_start=Some(Instant::now());
        s.training_command(5,0.0);assert!(s.training.bookmarks.is_empty(),"remove while arriving at marked measure");
        s.training.scroll_start=None;s.training_command(11,0.0);
        // The paused measure is deliberately stale while the audible clock advances.
        s.training.measure=0;
        s.training_command(5,0.0);assert_eq!(s.training.bookmarks,vec![1]);
        assert!(!s.training.paused);assert_eq!(s.now_ms(),now);assert_eq!(s.score(),score);
        s.training_command(5,0.0);assert!(s.training.bookmarks.is_empty());
        assert_eq!(s.now_ms(),now);assert!(!s.training.paused);
    }
    #[test]
    fn transport_pause_retains_exact_time_and_stop_returns_to_play_start() {
        let mut s=practice();
        s.training_command(0,0.0);s.training_command(15,2000.0);
        s.training_command(11,0.0);let start=s.now_ms();
        s.report_played(17760);let before=s.now_ms();
        assert!(before>start+300.0);
        s.training_command(0,0.0);assert!((s.now_ms()-before).abs()<0.01);
        s.training_command(11,0.0);assert!((s.now_ms()-before).abs()<0.01);
        s.report_played(12000);s.training_command(0,0.0);
        s.training_command(17,0.0);
        assert!((s.now_ms()-before).abs()<0.01);
        assert!(s.training.paused);
    }
    #[test]
    fn previous_pin_uses_exact_time_inside_its_measure_and_gogo_has_endpoints() {
        let mut s=practice();s.training_command(0,0.0);s.training_command(1,1.0);s.training_command(5,0.0);
        s.training_command(11,0.0);s.report_played(12000);s.training_command(0,0.0);
        assert!(s.now_ms()>2000.0);s.training_command(6,0.0);assert_eq!(s.now_ms(),2000.0);
        let json: serde_json::Value=serde_json::from_str(&s.training_state()).unwrap();
        assert_eq!(json["gogoRanges"].as_array().unwrap().len(),s.engine.course().gogo_ranges.len());
    }
    #[test]
    fn seek_clears_roll_balloons_and_character_effects_in_both_directions() {
        let mut s=practice();
        s.training_command(0,0.0);
        for target in [6000.0,0.0,4000.0] {
            s.roll_hud_event=Some((1,12,8000.,8100.));
            s.balloon_actor_event=Some((tja_core::NoteType::Balloon,1,8000.));
            s.combo_balloon=Some((100,8000.));
            s.character_misses=10;s.score_rank_start_ms=[Some(8000.);7];
            s.training_command(15,target);
            let snapshot=s.render_snapshot(1280,720);
            assert!(snapshot.scene.roll_hud.is_none());
            assert!(snapshot.scene.balloon_actor.is_none());
            assert!(snapshot.scene.combo_balloon.is_none());
            assert!(snapshot.scene.kusudama.is_none());
            assert_eq!(snapshot.scene.character_misses,0);
            assert!(snapshot.scene.score_rank_elapsed_ms.iter().all(Option::is_none));
        }
    }

    #[test]
    fn drag_preview_moves_notes_without_rebuilding_engine_or_seeking_audio() {
        let mut s=practice();
        s.training_command(0,0.0);
        s.training_command(15,4000.0);
        let frames=s.clock.played_frames();
        let engine_time=s.engine.now_ms();
        s.training_command(16,600.0);
        assert_eq!(s.now_ms(),600.0);
        let first=s.render_snapshot(1280,720);
        s.training_command(16,900.0);
        let second=s.render_snapshot(1280,720);
        assert!(!first.scene.notes.is_empty());
        assert_ne!(first.scene.notes[0].x,second.scene.notes[0].x);
        assert_eq!(s.clock.played_frames(),frames);
        assert_eq!(s.engine.now_ms(),engine_time);
        s.training_command(15,2500.0);
        assert!(s.training.preview_ms.is_none());
        assert_eq!(s.now_ms(),2000.0);
    }

    #[test]
    fn seek_clamps_bookmarks_toggle_and_resets_without_past_misses() {
        let mut s=practice();
        s.training_command(1,2.0); assert_eq!(s.training.measure,0,"seeking while playing is ignored");
        s.training_command(0,0.0);
        s.training_command(1,2.0); assert_eq!(s.training.measure,2);
        assert_eq!(s.result().bad,0); assert_eq!(s.score(),0);
        s.training_command(5,0.0); assert_eq!(s.training.bookmarks,vec![2]);
        s.training_command(2,0.0); s.training_command(7,0.0); assert_eq!(s.training.measure,2);
        s.training_command(5,0.0); assert!(s.training.bookmarks.is_empty());
        s.training_command(1,9999.0); assert_eq!(s.training.measure,3);
        s.training_command(1,-9999.0); assert_eq!(s.training.measure,0);
        s.training_command(1,1.0); s.training_command(11,0.0);
        s.report_played(4800); assert_eq!(s.result().bad,0,"skipped notes must not become misses");
        assert!(s.tap_at_ms(2000.0,false).is_some());
    }
    #[test]
    fn training_progress_drag_uses_chart_time_and_clamps_at_both_ends() {
        let mut s=practice();s.training_command(0,0.0);
        s.training_command(15,2500.0);assert_eq!(s.training.measure,1);assert_eq!(s.now_ms(),2000.0);
        s.training_command(15,-100.0);assert_eq!(s.training.measure,0);
        s.training_command(15,1e9);assert_eq!(s.training.measure,3);
        assert_eq!(s.result().bad,0);
    }
    #[test]
    fn live_options_preserve_time_and_score() {
        let mut s=practice();
        s.tap_at_ms(0.0,true); let score=s.score();
        s.report_played(4800); let now=s.now_ms();
        s.training_command(8,0.0); assert!(s.auto_play);
        s.training_command(10,1.0); assert!((s.training.scroll_speed-1.1).abs()<0.001);
        s.training_command(10,-1.0); assert!((s.training.scroll_speed-1.0).abs()<0.001);
        s.training_command(9,2.0); assert_eq!(s.engine.current_branch(),2);
        assert_eq!(s.now_ms(),now); assert_eq!(s.score(),score); assert!(!s.training.paused);
    }
    #[test]
    fn speed_limits_clock_resume_and_end_do_not_enter_result() {
        let mut s=practice(); s.training_command(0,0.0);
        for _ in 0..300 { s.training_command(4,-1.0); }
        assert_eq!(s.training.rate,0.3);
        for _ in 0..300 { s.training_command(4,1.0); }
        assert_eq!(s.training.rate,20.0);
        s.training_command(4,f64::NAN); assert_eq!(s.training.rate,20.0);
        s.training_command(11,0.0); s.report_played(4800);
        assert!((s.now_ms()-2000.0).abs()<0.001);
        s.report_played(48000); assert!(s.engine.finished()); assert!(!s.end_seen()); assert!(!s.ending());
        s.training_command(0,0.0); s.training_command(2,0.0); s.training_command(11,0.0);
        assert!(!s.engine.finished()); assert!(!s.end_seen());
    }
}
