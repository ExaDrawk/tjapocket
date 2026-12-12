//! Video playback for Pocket: a narrow window over the platform AVC decoder.
//!
//! On Android the decoder is the platform's `MediaCodec`, fed one access unit at a time by the
//! MP4 reader in [`mp4`]. The public face is [`Player`]: one sample in, one decoded picture and its
//! presentation time out. Decoding runs on its own thread with a small bounded look-ahead queue;
//! the drawing side asks for the frame at a position and only ever receives a finished RGBA
//! picture (the conversion happens once per new frame, on the decode thread).
//!
//! Other targets have no decoder: [`Player::open`] reports [`VideoError::Unsupported`] and callers
//! keep running with no video, exactly like the old no-op.

use std::fmt;

mod color;

/// The MP4 reader shared by the decoder (container parsing only, no H.264 decoding).
pub mod mp4;

pub mod player;

/// The fast YUV to RGBA conversion of the decoded pictures.
pub mod convert;

/// Planar picture read back from the MediaCodec output.
#[cfg(all(target_os = "android", feature = "media"))]
mod picture;

/// Android hardware decoding through NDK MediaCodec.
#[cfg(all(target_os = "android", feature = "media"))]
mod media_codec;

pub use player::Player;

/// What the decoder thread has done so far, for the on-device timing record.
/// The times are totals; divide by [`VideoStats::frames`] for one frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoStats {
    /// Pictures the decoder produced (converted or skipped as seek catch-up).
    pub frames: u64,
    /// Pictures the clock had already passed when the drawing side asked: dropped, never shown.
    pub dropped: u64,
    /// Time inside the decoder for the pushed samples.
    pub decode_ns: u64,
    /// Time converting YUV to RGBA (the decode thread).
    pub convert_ns: u64,
    /// Presentation time of the picture currently held.
    pub frame_timestamp_ms: f64,
}

impl VideoStats {
    pub fn decode_ms_per_frame(&self) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            self.decode_ns as f64 / 1e6 / self.frames as f64
        }
    }

    pub fn convert_ms_per_frame(&self) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            self.convert_ns as f64 / 1e6 / self.frames as f64
        }
    }
}

/// One decoded picture, already converted to RGBA for drawing.
#[derive(Clone)]
pub struct VideoFrame {
    pub rgba: std::sync::Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    /// Presentation time in the video's own milliseconds.
    pub timestamp_ms: f64,
}

/// What a video file is, known as soon as it opened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_ms: f64,
    pub fps: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoError {
    Unsupported(String),
    Io(String),
}

impl VideoError {
    pub fn unsupported(what: impl Into<String>) -> VideoError {
        VideoError::Unsupported(what.into())
    }
}

impl fmt::Display for VideoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VideoError::Unsupported(what) => write!(f, "unsupported video: {what}"),
            VideoError::Io(what) => write!(f, "video I/O: {what}"),
        }
    }
}

impl std::error::Error for VideoError {}
