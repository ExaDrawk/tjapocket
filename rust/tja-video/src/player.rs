//! One video player: a clock, a seek, and the picture at the current position.

use std::path::Path;

use crate::{VideoError, VideoFrame, VideoInfo};

/// The decoding engine exists when this build has Android's MediaCodec.
#[cfg(all(target_os = "android", feature = "media"))]
pub struct Player {
    info: Option<VideoInfo>,
    position_ms: f64,
    playing: bool,
    speed: f64,
    engine: Option<engine::Engine>,
    current: Option<VideoFrame>,
}

/// On other targets there is no decoder: the methods stay harmless.
#[cfg(not(all(target_os = "android", feature = "media")))]
pub struct Player {
    info: Option<VideoInfo>,
    position_ms: f64,
    playing: bool,
    speed: f64,
}

impl Player {
    /// Opens `path`. The file is read once; decoding runs on its own thread.
    pub fn open(path: &Path) -> Result<Player, VideoError> {
        #[cfg(all(target_os = "android", feature = "media"))]
        {
            return engine::open(path);
        }
        #[cfg(not(all(target_os = "android", feature = "media")))]
        {
            let _ = path;
            Err(VideoError::unsupported(
                "no video decoder is available on this platform",
            ))
        }
    }

    pub fn info(&self) -> Option<VideoInfo> {
        self.info
    }

    pub fn position_ms(&self) -> f64 {
        self.position_ms
    }

    pub fn set_position_ms(&mut self, ms: f64) {
        let ms = ms.max(0.0);
        #[cfg(all(target_os = "android", feature = "media"))]
        {
            if let Some(engine) = self.engine.as_mut() {
                // A jump (a new chart position, a rewind, a training seek) restarts the decoder at
                // the keyframe before the target; ordinary playback just moves the clock.
                let jump = (ms - self.position_ms).abs() > 250.0 || ms + 1.0 < self.position_ms;
                if jump {
                    engine.seek(ms);
                    self.current = None;
                }
            }
        }
        self.position_ms = ms;
    }

    pub fn seek_ms(&mut self, ms: f64) {
        let ms = ms.max(0.0);
        #[cfg(all(target_os = "android", feature = "media"))]
        {
            if let Some(engine) = self.engine.as_mut() {
                engine.seek(ms);
                self.current = None;
            }
        }
        self.position_ms = ms;
    }

    pub fn play(&mut self) {
        self.playing = true;
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.seek_ms(0.0);
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn set_speed(&mut self, speed: f64) {
        if speed > 0.0 && speed.is_finite() {
            self.speed = speed;
        }
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Moves the clock by `dt_ms` of wall time while playing.
    pub fn advance(&mut self, dt_ms: f64) {
        if self.playing && dt_ms.is_finite() && dt_ms > 0.0 {
            self.position_ms += dt_ms * self.speed;
        }
    }

    /// The picture shown at the current position: the newest frame not after it. Frames passed by
    /// are discarded; nothing is converted here.
    pub fn current_frame(&mut self) -> Option<VideoFrame> {
        #[cfg(all(target_os = "android", feature = "media"))]
        {
            if let Some(engine) = self.engine.as_mut() {
                if let Some(frame) = engine.take_until(self.position_ms) {
                    self.current = Some(frame);
                }
            }
            self.current.clone()
        }
        #[cfg(not(all(target_os = "android", feature = "media")))]
        {
            None
        }
    }

    /// The stream was read to its end and every queued frame has been shown.
    pub fn is_finished(&self) -> bool {
        #[cfg(all(target_os = "android", feature = "media"))]
        {
            self.engine
                .as_ref()
                .is_some_and(|engine| engine.is_finished())
        }
        #[cfg(not(all(target_os = "android", feature = "media")))]
        {
            true
        }
    }

    pub fn duration_ms(&self) -> f64 {
        self.info.map_or(0.0, |info| info.duration_ms)
    }

    /// The decoder thread's totals so far (None without a decoder).
    pub fn stats(&self) -> Option<crate::VideoStats> {
        #[cfg(all(target_os = "android", feature = "media"))]
        {
            self.engine.as_ref().map(|engine| crate::VideoStats {
                frame_timestamp_ms: self
                    .current
                    .as_ref()
                    .map_or(0.0, |frame| frame.timestamp_ms),
                ..engine.stats()
            })
        }
        #[cfg(not(all(target_os = "android", feature = "media")))]
        {
            None
        }
    }
}

#[cfg(all(target_os = "android", feature = "media"))]
impl Drop for Player {
    fn drop(&mut self) {
        if let Some(mut engine) = self.engine.take() {
            engine.stop();
        }
    }
}

#[cfg(all(target_os = "android", feature = "media"))]
mod engine {
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::JoinHandle;
    use std::time::Instant;

    use crate::media_codec::MediaCodecDecoder;
    use crate::mp4::{Codec, Mp4Video, Sample};

    use super::Player;
    use crate::{VideoError, VideoFrame, VideoInfo};

    /// One line to logcat on Android (stderr from the app process does not reach it; the app's
    /// own verification log writes with the same `__android_log_write`).
    fn log_warn(message: &str) {
        use std::ffi::CString;
        use std::os::raw::{c_char, c_int};

        #[link(name = "log")]
        extern "C" {
            fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
        }
        const ANDROID_LOG_WARN: c_int = 5;

        let tag = CString::new("TjaVideo").unwrap_or_default();
        let text = CString::new(message.replace('\0', " ")).unwrap_or_default();
        // SAFETY: both pointers come from live CStrings that outlive the call.
        unsafe {
            __android_log_write(ANDROID_LOG_WARN, tag.as_ptr(), text.as_ptr());
        }
    }

    /// How many finished frames may wait ahead of the clock before decoding pauses.
    const LOOKAHEAD: usize = 6;

    #[derive(Default)]
    struct Control {
        frames: VecDeque<VideoFrame>,
        ended: bool,
        generation: u64,
        seek_ms: Option<f64>,
        stop: bool,
        // The playback clock the display side last asked for; the decode thread
        // uses it to skip non-reference pictures it has fallen behind on.
        clock_ms: f64,
        // Totals for the timing record (VideoStats); they survive seeks.
        decoded: u64,
        dropped: u64,
        decode_ns: u64,
        convert_ns: u64,
    }

    struct Shared {
        control: Mutex<Control>,
        cond: Condvar,
    }

    pub struct Engine {
        shared: Arc<Shared>,
        thread: Option<JoinHandle<()>>,
    }

    impl Engine {
        pub(super) fn seek(&mut self, ms: f64) {
            let mut control = self.shared.control.lock().unwrap();
            control.generation = control.generation.wrapping_add(1);
            control.seek_ms = Some(ms);
            control.frames.clear();
            control.ended = false;
            drop(control);
            self.shared.cond.notify_all();
        }

        /// Pops the frames at or before `position`, keeping the newest one.
        pub(super) fn take_until(&mut self, position: f64) -> Option<VideoFrame> {
            let mut control = self.shared.control.lock().unwrap();
            control.clock_ms = position;
            let mut newest = None;
            while let Some(front) = control.frames.front() {
                if front.timestamp_ms > position {
                    break;
                }
                // A due frame replaced by a newer due frame is a dropped picture, like
                // CVideoDecoder.GetNowFrame's RemoveFrameAt on the ones it passes (CVideoDecoder.cs:393-400).
                if newest.is_some() {
                    control.dropped += 1;
                }
                newest = control.frames.pop_front();
            }
            drop(control);
            if newest.is_some() {
                self.shared.cond.notify_all();
            }
            newest
        }

        pub(super) fn stats(&self) -> crate::VideoStats {
            let control = self.shared.control.lock().unwrap();
            crate::VideoStats {
                frames: control.decoded,
                dropped: control.dropped,
                decode_ns: control.decode_ns,
                convert_ns: control.convert_ns,
                frame_timestamp_ms: 0.0,
            }
        }

        pub(super) fn is_finished(&self) -> bool {
            let control = self.shared.control.lock().unwrap();
            control.ended && control.frames.is_empty()
        }

        pub(super) fn stop(&mut self) {
            {
                let mut control = self.shared.control.lock().unwrap();
                control.stop = true;
                control.frames.clear();
            }
            self.shared.cond.notify_all();
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    pub fn open(path: &Path) -> Result<Player, VideoError> {
        let data = std::fs::read(path)
            .map_err(|error| VideoError::Io(format!("{}: {error}", path.display())))?;
        let data = Arc::new(data);

        // Read the container facts up front so the caller can size the picture before the first frame.
        let video = Mp4Video::parse(&data)
            .map_err(|error| VideoError::Unsupported(format!("MP4: {error}")))?;
        // `avc1` (parameter sets in avcC) and `avc3` (also in-band) are both AVC (see `mp4::Codec`).
        if !matches!(video.codec(), Codec::Avc1 | Codec::Avc3) {
            return Err(VideoError::unsupported(format!(
                "video codec {:?}",
                video.codec()
            )));
        }
        let timescale = f64::from(video.timescale().max(1));
        let duration_ms = video.duration() as f64 * 1000.0 / timescale;
        let fps = video
            .samples()
            .first()
            .map(|sample| timescale / f64::from(sample.duration.max(1)))
            .unwrap_or(30.0);
        let info = VideoInfo {
            width: u32::from(video.width()),
            height: u32::from(video.height()),
            duration_ms,
            fps,
        };
        drop(video);

        let shared = Arc::new(Shared {
            control: Mutex::new(Control::default()),
            cond: Condvar::new(),
        });
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("tja-video-decode".into())
            .spawn(move || decode_loop(data, thread_shared))
            .map_err(|error| VideoError::Io(format!("decode thread: {error}")))?;

        Ok(Player {
            info: Some(info),
            position_ms: 0.0,
            playing: false,
            speed: 1.0,
            engine: Some(Engine {
                shared,
                thread: Some(thread),
            }),
            current: None,
        })
    }

    /// The last keyframe at or before `target_pts` (the seek restart point), else the first sample.
    fn keyframe_before(samples: &[Sample], target_pts: f64) -> usize {
        samples
            .iter()
            .rposition(|sample| sample.sync && sample.pts() as f64 <= target_pts)
            .unwrap_or(0)
    }

    /// Where one converted picture goes: the seek catch-up is dropped here, the rest is queued.
    struct FrameSink<'a> {
        skip_before: &'a mut f64,
        frame_ms: f64,
        convert_ns: &'a mut u64,
        out: &'a mut Vec<VideoFrame>,
    }

    impl FrameSink<'_> {
        fn push(&mut self, timestamp_ms: f64, rgba: Vec<u8>, width: usize, height: usize) {
            if *self.skip_before > 0.0 && timestamp_ms + self.frame_ms <= *self.skip_before {
                return;
            }
            *self.skip_before = 0.0;
            self.out.push(VideoFrame {
                rgba: Arc::new(rgba),
                width: width as u32,
                height: height as u32,
                timestamp_ms,
            });
        }
    }

    /// The decode thread: demux sequentially, convert each new picture once, and wait while the
    /// look-ahead queue is full. A seek bumps the generation and restarts from the keyframe before
    /// the target, dropping the pictures in between without converting them.
    fn decode_loop(data: Arc<Vec<u8>>, shared: Arc<Shared>) {
        let Ok(video) = Mp4Video::parse(&data) else {
            mark_ended(&shared);
            return;
        };
        let timescale = f64::from(video.timescale().max(1));
        let samples = video.samples().to_vec();
        let frame_ms = samples
            .first()
            .map(|sample| f64::from(sample.duration) * 1000.0 / timescale)
            .unwrap_or(1000.0 / 30.0);

        let mut decoder = match MediaCodecDecoder::new(&video) {
            Ok(decoder) => decoder,
            Err(reason) => {
                log_warn(&format!("TjaVideo: MediaCodec unavailable ({reason})."));
                mark_ended(&shared);
                return;
            }
        };
        let mut index = 0usize;
        let mut generation = 0u64;
        let mut skip_before = 0.0f64;
        let mut clock_ms;

        loop {
            // ---- control: stop, seek, or wait for room -------------------------------------------------
            {
                let mut control = shared.control.lock().unwrap();
                if control.stop {
                    return;
                }
                if control.generation != generation {
                    generation = control.generation;
                    let target = control.seek_ms.take().unwrap_or(0.0);
                    control.frames.clear();
                    control.ended = false;
                    drop(control);
                    decoder.reset();
                    let target_pts = target * timescale / 1000.0;
                    index = keyframe_before(&samples, target_pts);
                    skip_before = target;
                    continue;
                }
                if control.frames.len() >= LOOKAHEAD && !control.ended {
                    let _unused = shared.cond.wait(control).unwrap();
                    continue;
                }
                if control.ended {
                    let _unused = shared.cond.wait(control).unwrap();
                    continue;
                }
                clock_ms = control.clock_ms;
            }

            if index >= samples.len() {
                let mut out = Vec::new();
                let mut convert_ns = 0u64;
                let started = Instant::now();
                let result = {
                    let mut sink = FrameSink {
                        skip_before: &mut skip_before,
                        frame_ms,
                        convert_ns: &mut convert_ns,
                        out: &mut out,
                    };
                    decoder.finish(&mut |picture, timestamp_ms| {
                        let started = Instant::now();
                        if let Ok(rgba) = picture.to_rgba() {
                            *sink.convert_ns += started.elapsed().as_nanos() as u64;
                            sink.push(timestamp_ms, rgba, picture.width, picture.height);
                        }
                    })
                };
                let decode_ns = started.elapsed().as_nanos() as u64;
                let mut control = shared.control.lock().unwrap();
                control.decoded += out.len() as u64;
                control.decode_ns += decode_ns;
                control.convert_ns += convert_ns;
                control.frames.extend(out);
                control.ended = true;
                let _ = result;
                shared.cond.notify_all();
                continue;
            }

            let sample = samples[index];
            index += 1;
            let sample_ms = sample.pts() as f64 * 1000.0 / timescale;
            // Behind the playback clock, a picture that nothing references is
            // work for a frame the display side would drop anyway: do not decode it.
            if clock_ms - sample_ms > frame_ms && sample_is_non_reference(&video, index - 1) {
                let mut control = shared.control.lock().unwrap();
                control.dropped += 1;
                drop(control);
                continue;
            }
            let pts_us =
                ((sample.pts() as i128) * 1_000_000 / i128::from(video.timescale().max(1))) as i64;
            let mut nals = Vec::new();
            if let Ok(iter) = video.nals(index - 1) {
                for nal in iter.flatten() {
                    nals.push(nal);
                }
            }
            let mut out = Vec::new();
            let mut convert_ns = 0u64;
            let started = Instant::now();
            let result = {
                let mut sink = FrameSink {
                    skip_before: &mut skip_before,
                    frame_ms,
                    convert_ns: &mut convert_ns,
                    out: &mut out,
                };
                decoder.queue(&nals, pts_us, &mut |picture, timestamp_ms| {
                    let started = Instant::now();
                    if let Ok(rgba) = picture.to_rgba() {
                        *sink.convert_ns += started.elapsed().as_nanos() as u64;
                        sink.push(timestamp_ms, rgba, picture.width, picture.height);
                    }
                })
            };
            let decode_ns = started.elapsed().as_nanos() as u64;

            let mut control = shared.control.lock().unwrap();
            control.decoded += out.len() as u64;
            control.decode_ns += decode_ns;
            control.convert_ns += convert_ns;
            control.frames.extend(out);
            if let Err(error) = result {
                // A broken stream or a failed codec is the end of the video, not a crash:
                // the caller keeps the last picture and gameplay continues.
                log_warn(&format!("TjaVideo: MediaCodec decode failed ({error})."));
                control.ended = true;
            }
            drop(control);
            shared.cond.notify_all();
        }
    }

    /// True when every VCL NAL of the access unit has nal_ref_idc == 0 (a picture no
    /// later picture can reference, such as a non-reference B).
    fn sample_is_non_reference(video: &Mp4Video<'_>, index: usize) -> bool {
        let Ok(nals) = video.nals(index) else {
            return false;
        };
        let mut saw_vcl = false;
        for nal in nals {
            let Ok(nal) = nal else { return false };
            let Some(&header) = nal.first() else { continue };
            match header & 0x1f {
                1 => {
                    saw_vcl = true;
                    if header & 0x60 != 0 {
                        return false;
                    }
                }
                5 => return false,
                _ => {}
            }
        }
        saw_vcl
    }

    fn mark_ended(shared: &Shared) {
        let mut control = shared.control.lock().unwrap();
        control.ended = true;
        shared.cond.notify_all();
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sample(dts: u64, sync: bool) -> Sample {
            Sample {
                offset: 0,
                size: 1,
                dts,
                cts: 0,
                duration: 1,
                sync,
            }
        }

        #[test]
        fn a_seek_restarts_at_the_last_keyframe_before_the_target() {
            let samples = [
                sample(0, true),
                sample(10, false),
                sample(20, true),
                sample(30, false),
                sample(40, true),
            ];
            assert_eq!(keyframe_before(&samples, 0.0), 0);
            assert_eq!(keyframe_before(&samples, 19.0), 0);
            assert_eq!(keyframe_before(&samples, 20.0), 2);
            assert_eq!(keyframe_before(&samples, 39.0), 2);
            assert_eq!(keyframe_before(&samples, 100.0), 4);
        }
    }
}
