//! Gameplay videos (`BGMOVIE`, `#BGA01:` videos, `MOVIEOFFSET`, `#BGAON`/`#BGAOFF`).
//!
//! C# keeps one `CVideoDecoder` per listVD key and switches the single `CActPlayAVI` between them
//! (CTja.cs:3925/3959, 1975/1984; CStagePlayScreenCommon.cs:3051-3067). The observable behavior is
//! modelled here from the chart clock instead of chips: the position of the active video is
//! `start - (chart time at the switch) + chart time now`, exactly what the chip's
//! `VideoStartTimeMs + (now - chip time)` computes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tja_core::model::{TjaCourse, TjaSong, TjaVideoEvent, TjaVideoEventKind};
use tja_video::{Player, VideoFrame};

/// `EClipDispType` (CConstants.cs:361-366).
pub const CLIP_BACKGROUND: i32 = 1;
pub const CLIP_WINDOW: i32 = 2;

/// OpenTaiko defaults (CConfigIni.cs:842-845): background only, BGAlpha 100 (AVI is off too; the
/// settings default `user_movie_display` to 0).
pub const DEFAULT_CLIP: i32 = CLIP_BACKGROUND;
pub const DEFAULT_ALPHA: u8 = 100;

struct Slot {
    player: Option<Player>,
}

pub struct GameplayVideo {
    enabled: bool,
    clip: i32,
    /// `nBGAlpha`: the lane background's opacity while a video shows.
    alpha: u8,
    movie_offset_ms: f64,
    events: Vec<TjaVideoEvent>,
    paths: HashMap<i32, PathBuf>,
    slots: HashMap<i32, Slot>,
    active: Option<i32>,
    shown: bool,
    frame: Option<VideoFrame>,
    /// C# `ShowVideo` (CStagePlayScreenCommon.cs:4777-4782, 3058, 3074, 3082): on from the start when the chart has a
    /// BGMOVIE (before its offset too), and while a `#BGAON` video is shown. While it is on, the background layer is the
    /// video's draw and nothing else (see [`background_layer`]).
    layer: bool,
    /// Chart time of the last timing line (once per second; see `update`).
    last_log_ms: f64,
}

impl GameplayVideo {
    pub fn new(
        song: &TjaSong,
        course: &TjaCourse,
        chart_path: &Path,
        enabled: bool,
        clip: i32,
        alpha: u8,
    ) -> GameplayVideo {
        let base = chart_path.parent().unwrap_or(Path::new("."));
        let mut paths = HashMap::new();
        if let Some(movie) = song.movie.as_deref() {
            paths.insert(1, resolve(base, movie));
        }
        for (index, path) in &song.bga_videos {
            paths.insert(*index, resolve(base, path));
        }
        let mut video = GameplayVideo {
            enabled: enabled && cfg!(feature = "video"),
            clip: clip.clamp(0, 3),
            alpha,
            movie_offset_ms: song.movie_offset_ms,
            events: course.video_events.clone(),
            paths,
            slots: HashMap::new(),
            active: None,
            shown: false,
            frame: None,
            layer: false,
            last_log_ms: f64::NEG_INFINITY,
        };
        if video.enabled {
            // The main video is opened with the chart, like CTja's BGMOVIE decoder.
            video.open_slot(1);
        }
        video
    }

    fn open_slot(&mut self, key: i32) {
        if self.slots.contains_key(&key) {
            return;
        }
        let Some(path) = self.paths.get(&key).cloned() else {
            self.slots.insert(key, Slot { player: None });
            return;
        };
        let player = match Player::open(&path) {
            Ok(player) => Some(player),
            Err(error) => {
                // One line per file, then the play continues without video (never a stall).
                eprintln!(
                    "TjaVideo: '{}': {error}; continuing without video.",
                    path.display()
                );
                None
            }
        };
        self.slots.insert(key, Slot { player });
    }

    /// One render frame: follows the chart clock, applying `#BGAON`/`#BGAOFF` up to `t_ms`.
    pub fn update(&mut self, t_ms: f64, branch: i32) {
        if !self.enabled {
            self.frame = None;
            self.layer = false;
            return;
        }
        let main_exists = self.slots.get(&1).is_some_and(|slot| slot.player.is_some());
        // Open any video the events reached before following them (CTja opens them with the chart).
        for event_index in 0..self.events.len() {
            let (event_time, event_branch, kind) = {
                let event = &self.events[event_index];
                (event.time_ms, event.branch, event.kind.clone())
            };
            if event_time > t_ms {
                break;
            }
            if let TjaVideoEventKind::Start { index, .. } = kind {
                if event_branch < 0 || event_branch == branch {
                    self.open_slot(index);
                }
            }
        }
        let available = |index: i32| {
            self.slots
                .get(&index)
                .is_some_and(|slot| slot.player.is_some())
        };
        let state = follow(
            &self.events,
            self.movie_offset_ms,
            t_ms,
            branch,
            main_exists,
            available,
        );
        self.active = state.active;
        self.shown = state.shown;
        // ShowVideo: the BGMOVIE turns the layer on at the start (before its offset), a shown BGA keeps it on.
        self.layer = main_exists || state.shown;
        let position = state.position;
        if !state.shown {
            return;
        }
        let Some(key) = state.active else { return };
        let Some(slot) = self.slots.get_mut(&key) else {
            return;
        };
        let Some(player) = slot.player.as_mut() else {
            return;
        };
        player.set_position_ms(position.max(0.0));
        if let Some(frame) = player.current_frame() {
            // C# keeps the last texture up until the next picture (CVideoDecoder.GetNowFrame).
            self.frame = Some(frame);
        }
        // The on-device timing record (debug log only, once per chart second): the clock against the
        // picture, and the decoder thread's per-frame costs and dropped pictures.
        if t_ms - self.last_log_ms >= 1000.0 {
            self.last_log_ms = t_ms;
            if let Some(stats) = player.stats() {
                crate::debug_log::log(
                    "TjaVideoStats",
                    &format!(
                        "t={t_ms:.0} pos={:.0} fts={:.0} drop={} dec_ms={:.2} conv_ms={:.2} frames={}",
                        player.position_ms(),
                        stats.frame_timestamp_ms,
                        stats.dropped,
                        stats.decode_ms_per_frame(),
                        stats.convert_ms_per_frame(),
                        stats.frames,
                    ),
                );
            }
        }
    }

    /// What the render snapshot carries: the video layer and its picture (only the shown video's picture, and only
    /// while the chart clock says so). None when the layer is off and the window has nothing to show.
    pub fn snapshot(&self) -> Option<crate::session::VideoSnapshot> {
        let window = self.clip & CLIP_WINDOW != 0;
        let frame = if self.enabled && self.shown {
            self.frame.clone()
        } else {
            None
        };
        if !(self.layer || (window && frame.is_some())) {
            return None;
        }
        Some(crate::session::VideoSnapshot {
            frame,
            background: self.clip & CLIP_BACKGROUND != 0,
            window,
            lane_alpha: self.lane_background_alpha(),
            layer: self.layer,
        })
    }

    /// The listVD key of the video the chart clock follows now (1 main, 3.. the `#BGA` videos), if one is shown.
    /// Read by the timeline comparison only.
    #[cfg(test)]
    pub fn active_key(&self) -> Option<i32> {
        if self.shown {
            self.active
        } else {
            None
        }
    }

    /// `nBGAlpha` while a video shows (CActImplLaneTaiko.cs:283-293 sets it for every clip type);
    /// 255 (opaque) otherwise.
    pub fn lane_background_alpha(&self) -> u8 {
        if self.enabled && self.shown {
            self.alpha
        } else {
            255
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Follow {
    active: Option<i32>,
    shown: bool,
    position: f64,
}

/// The chip state at `t_ms`: the main video runs from `MOVIEOFFSET`, `#BGAON` switches to its video
/// at `start + (now - event)`, `#BGAOFF` returns to the main one (CTja.cs:2875-2877, 1975/1984,
/// CStagePlayScreenCommon.cs:3051-3067).
fn follow(
    events: &[TjaVideoEvent],
    movie_offset_ms: f64,
    t_ms: f64,
    branch: i32,
    main_exists: bool,
    available: impl Fn(i32) -> bool,
) -> Follow {
    let mut state = Follow {
        active: main_exists.then_some(1),
        shown: main_exists && t_ms >= movie_offset_ms.max(0.0),
        position: t_ms - movie_offset_ms,
    };
    for event in events {
        if event.time_ms > t_ms {
            break;
        }
        if event.branch >= 0 && event.branch != branch {
            continue;
        }
        match event.kind {
            TjaVideoEventKind::Start { index, start_ms } => {
                if available(index) {
                    state.active = Some(index);
                    state.shown = true;
                    state.position = start_ms + (t_ms - event.time_ms);
                }
            }
            TjaVideoEventKind::Stop { index } => {
                if state.active == Some(index) {
                    if main_exists {
                        state.active = Some(1);
                        state.shown = true;
                        state.position = t_ms - movie_offset_ms;
                    } else {
                        state.shown = false;
                    }
                }
            }
        }
    }
    state
}

/// What the background layer draws this frame. The one place every render path asks (the CPU background raster, the
/// retained full frame, and the hardware sprite streams).
///
/// C#: while the video layer is on, the background is the AVI draw (CStagePlayDrumsScreen.cs:443-448:
/// `BGA_Shown` takes `tProgressDraw_AVI` and not the skin's background). `CActPlayAVI.Draw` draws the picture only
/// when the clip type has the background bit and a decoder is attached (CActPlayAVI.cs:40, 48); otherwise it draws
/// nothing, so the layer is black. The skin draws its background only when the layer is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundLayer {
    /// The skin's own background.
    Skin,
    /// Nothing drawn over black: the layer is on but has no picture to show.
    Black,
    /// The video's picture, fitted to the screen.
    Picture,
}

pub fn background_layer(video: Option<&crate::session::VideoSnapshot>) -> BackgroundLayer {
    match video {
        Some(video) if video.layer => {
            if video.background && video.frame.is_some() {
                BackgroundLayer::Picture
            } else {
                BackgroundLayer::Black
            }
        }
        _ => BackgroundLayer::Skin,
    }
}

/// The background picture, when [`background_layer`] is [`BackgroundLayer::Picture`].
pub fn background_frame(video: Option<&crate::session::VideoSnapshot>) -> Option<&VideoFrame> {
    if background_layer(video) == BackgroundLayer::Picture {
        video.and_then(|video| video.frame.as_ref())
    } else {
        None
    }
}

/// The small window picture (CActPlayAVI.tWindowDisplay, drawn after the lane).
pub fn window_frame(video: Option<&crate::session::VideoSnapshot>) -> Option<&VideoFrame> {
    video
        .filter(|video| video.window)
        .and_then(|video| video.frame.as_ref())
}

fn resolve(base: &Path, relative: &str) -> PathBuf {
    let relative = relative.replace('\\', "/");
    let path = Path::new(&relative);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events() -> Vec<TjaVideoEvent> {
        vec![
            TjaVideoEvent {
                time_ms: 2000.0,
                branch: -1,
                segment_index: 0,
                kind: TjaVideoEventKind::Start {
                    index: 3,
                    start_ms: 500.0,
                },
            },
            TjaVideoEvent {
                time_ms: 2500.0,
                branch: 1,
                segment_index: 0,
                kind: TjaVideoEventKind::Start {
                    index: 4,
                    start_ms: 0.0,
                },
            },
            TjaVideoEvent {
                time_ms: 3000.0,
                branch: -1,
                segment_index: 0,
                kind: TjaVideoEventKind::Stop { index: 3 },
            },
        ]
    }

    #[test]
    fn movie_offset_delays_the_main_video_like_the_start_chip() {
        // CTja.cs:2875-2877: the 0x54 chip sits at +MOVIEOFFSET, so the picture is at now - offset.
        let early = follow(&[], 1000.0, 500.0, 0, true, |_| true);
        assert_eq!(
            early,
            Follow {
                active: Some(1),
                shown: false,
                position: -500.0
            }
        );
        let later = follow(&[], 1000.0, 1500.0, 0, true, |_| true);
        assert_eq!(
            later,
            Follow {
                active: Some(1),
                shown: true,
                position: 500.0
            }
        );
    }

    #[test]
    fn bga_on_seeks_and_bga_off_returns_to_the_main_video() {
        let on = follow(&events(), 1000.0, 2500.0, 0, true, |_| true);
        assert_eq!(
            on,
            Follow {
                active: Some(3),
                shown: true,
                position: 1000.0
            }
        );
        let off = follow(&events(), 1000.0, 3200.0, 0, true, |_| true);
        assert_eq!(
            off,
            Follow {
                active: Some(1),
                shown: true,
                position: 2200.0
            }
        );
    }

    #[test]
    fn the_background_frame_follows_the_clip_type() {
        let frame = VideoFrame {
            rgba: std::sync::Arc::new(vec![0; 4]),
            width: 1,
            height: 1,
            timestamp_ms: 0.0,
        };
        let snapshot = |background, window| crate::session::VideoSnapshot {
            frame: Some(frame.clone()),
            background,
            window,
            lane_alpha: 100,
            layer: true,
        };
        // ClipDispType: 1 background, 2 window, 3 both, 0 neither (CConstants.cs:361-366).
        let background_only = snapshot(true, false);
        assert!(background_frame(Some(&background_only)).is_some());
        assert!(window_frame(Some(&background_only)).is_none());
        let window_only = snapshot(false, true);
        assert!(background_frame(Some(&window_only)).is_none());
        assert!(window_frame(Some(&window_only)).is_some());
        let both = snapshot(true, true);
        assert!(background_frame(Some(&both)).is_some() && window_frame(Some(&both)).is_some());
        let off = snapshot(false, false);
        assert!(background_frame(Some(&off)).is_none() && window_frame(Some(&off)).is_none());
        assert!(background_frame(None).is_none());
    }

    #[test]
    fn while_the_video_layer_is_on_the_background_is_the_video_or_black_like_ctja() {
        // CStagePlayDrumsScreen.cs:443-451 and CActPlayAVI.cs:40, 48: with ShowVideo on, the background layer is the AVI
        // draw alone. Before the first picture, and for a clip type without the background bit, it is black, not the skin.
        let frame = VideoFrame {
            rgba: std::sync::Arc::new(vec![0; 4]),
            width: 1,
            height: 1,
            timestamp_ms: 0.0,
        };
        let snap = |layer, background, picture: bool| crate::session::VideoSnapshot {
            frame: picture.then(|| frame.clone()),
            background,
            window: false,
            lane_alpha: 100,
            layer,
        };
        // The BGMOVIE before MOVIEOFFSET: layer on, no picture yet: black.
        assert_eq!(
            background_layer(Some(&snap(true, true, false))),
            BackgroundLayer::Black
        );
        // The picture is up: the video.
        assert_eq!(
            background_layer(Some(&snap(true, true, true))),
            BackgroundLayer::Picture
        );
        // Window only (ClipDispType 2) or none (0): the background is still black, not the skin's.
        assert_eq!(
            background_layer(Some(&snap(true, false, true))),
            BackgroundLayer::Black
        );
        // No video layer at all (no BGMOVIE, no shown BGA): the skin draws its background.
        assert_eq!(
            background_layer(Some(&snap(false, true, false))),
            BackgroundLayer::Skin
        );
        assert_eq!(background_layer(None), BackgroundLayer::Skin);
    }

    #[test]
    fn branch_events_only_apply_on_their_branch() {
        let other = follow(&events(), 0.0, 2600.0, 0, true, |_| true);
        assert_eq!(other.active, Some(3));
        let own = follow(&events(), 0.0, 2600.0, 1, true, |_| true);
        assert_eq!(own.active, Some(4));
    }
}

/// The host-side timeline used for PC comparison: which video key is
/// active, what the background and the window show, every 100 ms of chart time. Runs only when
/// `TJA_COMPARE_CHART` (a chart) and `TJA_COMPARE_OUT` (the output file) are set, with the `video` feature.
#[cfg(all(test, feature = "video"))]
mod compare {
    use super::*;

    #[test]
    fn writes_the_rust_timeline_for_the_pc_comparison() {
        let (Ok(chart), Ok(out)) = (
            std::env::var("TJA_COMPARE_CHART"),
            std::env::var("TJA_COMPARE_OUT"),
        ) else {
            eprintln!("skip: TJA_COMPARE_CHART / TJA_COMPARE_OUT are not set");
            return;
        };
        let chart_path = Path::new(&chart);
        let text = tja_core::decode(&std::fs::read(chart_path).expect("chart"));
        let song =
            tja_core::parse_with(&text, tja_core::ParseOptions::new(&chart)).expect("chart parses");
        let course = &song.courses[0];
        let mut video = GameplayVideo::new(
            &song,
            course,
            chart_path,
            true,
            CLIP_BACKGROUND | CLIP_WINDOW,
            DEFAULT_ALPHA,
        );
        let mut lines = String::new();
        for step in 0..=160 {
            let t = f64::from(step) * 100.0;
            // The decoder runs on its own thread: give it a moment to have the picture for this position.
            for _ in 0..400 {
                video.update(t, 0);
                // Ready when the shown picture is the newest one at or before the player's position (within one
                // 10 fps frame), or when no video is active at this time.
                let snapshot = video.snapshot();
                let ready = match (video.active_key(), window_frame(snapshot.as_ref())) {
                    (Some(key), Some(frame)) => video
                        .slots
                        .get(&key)
                        .and_then(|slot| slot.player.as_ref())
                        .is_some_and(|player| {
                            let position = player.position_ms();
                            // Not later than the position (the picture is the newest at or before it), and not
                            // older than one 10 fps frame; a picture from the previous video is later, so it waits.
                            frame.timestamp_ms <= position + 1.0
                                && frame.timestamp_ms >= position - 100.0
                        }),
                    (None, _) | (Some(_), None) => video.active_key().is_none(),
                };
                if ready {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let key = video
                .active_key()
                .map_or("null".to_string(), |k| k.to_string());
            let snapshot = video.snapshot();
            let bg = background_frame(snapshot.as_ref())
                .map_or("null".to_string(), |f| format!("{:.1}", f.timestamp_ms));
            let win = window_frame(snapshot.as_ref())
                .map_or("null".to_string(), |f| format!("{:.1}", f.timestamp_ms));
            lines.push_str(&format!(
                "{{\"t\":{t},\"active\":{key},\"bg_ts\":{bg},\"win_ts\":{win}}}\n"
            ));
        }
        std::fs::write(out, lines).expect("write timeline");
    }
}
