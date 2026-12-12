//! Android AVC decoding through the NDK's `MediaCodec`, with the output read back on the CPU.
//!
//! The container is read by this crate's MP4 parser (one access unit at a time); this module only
//! replaces the H.264 decoder. Input is one access unit in Annex B form (4-byte start codes), the
//! parameter sets go in `csd-0`/`csd-1` as MediaCodec expects. Output goes to an `AImageReader`
//! surface in `YUV_420_888`: the one output shape the NDK documents for every device, so the
//! device-specific plane strides and the crop rect are handled here instead of assuming a private
//! colour format. From there each picture is copied to a tightly packed [`Picture`] and converted
//! by [`crate::convert`].
//!
//! `AMediaCodec_createDecoderByType` returns the platform's preferred decoder for the type, which
//! on Android is the hardware decoder when the device has one (the NDK has no codec list or
//! `isHardwareAccelerated` query; that is a Java `MediaCodecList` API). If configure/start fails or
//! the stream cannot be decoded, the video ends and the caller keeps running without it (see
//! `player.rs`).

use std::ffi::CString;
use std::ptr;

use ndk_sys::*;

use crate::color::VideoColor;
use crate::mp4::Mp4Video;

use crate::picture::{color_from_format, Picture};

const START_CODE: [u8; 4] = [0, 0, 0, 1];
/// Images the reader may hold at once (the codec's output queue depth is a few pictures).
const MAX_IMAGES: i32 = 4;

// The MediaFormat key strings, written here rather than read from the NDK's exported
// `AMEDIAFORMAT_KEY_*` pointers: `csd-0`, `csd-1`, `color-standard` and `color-range` are only
// exported from API 28, while the app supports API 24. The names are the documented key values.
const KEY_MIME: &[u8] = b"mime\0";
const KEY_WIDTH: &[u8] = b"width\0";
const KEY_HEIGHT: &[u8] = b"height\0";
const KEY_CSD_0: &[u8] = b"csd-0\0";
const KEY_CSD_1: &[u8] = b"csd-1\0";
const KEY_COLOR_STANDARD: &[u8] = b"color-standard\0";
const KEY_COLOR_RANGE: &[u8] = b"color-range\0";

fn key(name: &'static [u8]) -> *const std::os::raw::c_char {
    name.as_ptr() as *const std::os::raw::c_char
}

pub(crate) struct MediaCodecDecoder {
    codec: *mut AMediaCodec,
    reader: *mut AImageReader,
    width: usize,
    height: usize,
    color: VideoColor,
    eos_input: bool,
    eos_output: bool,
    /// Presentation time of the last sample queued, for images that carry no timestamp.
    last_pts_us: i64,
    /// The parameter sets, sent again after a flush (MediaCodec requires it).
    config: Vec<Vec<u8>>,
    needs_config: bool,
}

// The decoder is created, used and dropped on the one decode thread; the raw pointers never
// cross a thread boundary (the player's shared state is the queue of finished frames).
unsafe impl Send for MediaCodecDecoder {}

fn ok(status: media_status_t) -> bool {
    status.0 == media_status_t::AMEDIA_OK.0
}

fn csd(nals: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for nal in nals {
        out.extend_from_slice(&START_CODE);
        out.extend_from_slice(nal);
    }
    out
}

impl MediaCodecDecoder {
    /// Creates, configures and starts a decoder for `video`, writing pictures to `width x height`.
    pub(crate) fn new(video: &Mp4Video<'_>) -> Result<MediaCodecDecoder, String> {
        let width = usize::from(video.width());
        let height = usize::from(video.height());
        let mime = CString::new("video/avc").expect("static");

        unsafe {
            let codec = AMediaCodec_createDecoderByType(mime.as_ptr());
            if codec.is_null() {
                return Err("no H.264 decoder".into());
            }
            let mut decoder = MediaCodecDecoder {
                codec,
                reader: ptr::null_mut(),
                width,
                height,
                color: VideoColor::default(),
                eos_input: false,
                eos_output: false,
                last_pts_us: 0,
                config: video
                    .config()
                    .sps()
                    .iter()
                    .chain(video.config().pps())
                    .map(|nal| nal.to_vec())
                    .collect(),
                needs_config: false,
            };
            // The chosen codec's name is not logged here: `AMediaCodec_getName` is newer than the
            // app's API 24 minimum. The device record reads the decoder name from logcat instead.

            let mut reader: *mut AImageReader = ptr::null_mut();
            let status = AImageReader_new(
                width as i32,
                height as i32,
                AIMAGE_FORMATS::AIMAGE_FORMAT_YUV_420_888.0 as i32,
                MAX_IMAGES,
                &mut reader,
            );
            if !ok(status) || reader.is_null() {
                return Err(format!("AImageReader_new: {}", status.0));
            }
            decoder.reader = reader;

            let mut window: *mut ANativeWindow = ptr::null_mut();
            let status = AImageReader_getWindow(reader, &mut window);
            if !ok(status) || window.is_null() {
                return Err(format!("AImageReader_getWindow: {}", status.0));
            }

            let format = AMediaFormat_new();
            if format.is_null() {
                return Err("AMediaFormat_new".into());
            }
            AMediaFormat_setString(format, key(KEY_MIME), mime.as_ptr());
            AMediaFormat_setInt32(format, key(KEY_WIDTH), width as i32);
            AMediaFormat_setInt32(format, key(KEY_HEIGHT), height as i32);
            let sps = csd(video.config().sps());
            let pps = csd(video.config().pps());
            AMediaFormat_setBuffer(
                format,
                key(KEY_CSD_0),
                sps.as_ptr() as *const std::os::raw::c_void,
                sps.len(),
            );
            AMediaFormat_setBuffer(
                format,
                key(KEY_CSD_1),
                pps.as_ptr() as *const std::os::raw::c_void,
                pps.len(),
            );

            let status = AMediaCodec_configure(codec, format, window, ptr::null_mut(), 0);
            AMediaFormat_delete(format);
            if !ok(status) {
                return Err(format!("configure: {}", status.0));
            }
            let status = AMediaCodec_start(codec);
            if !ok(status) {
                return Err(format!("start: {}", status.0));
            }
            Ok(decoder)
        }
    }

    /// Queues one access unit and hands every picture the codec finishes to `out`.
    pub(crate) fn queue(
        &mut self,
        nals: &[&[u8]],
        pts_us: i64,
        out: &mut dyn FnMut(Picture, f64),
    ) -> Result<(), String> {
        if self.eos_input {
            return Err("sample after end of stream".into());
        }
        let mut data = Vec::new();
        if self.needs_config {
            for nal in &self.config {
                data.extend_from_slice(&START_CODE);
                data.extend_from_slice(nal);
            }
        }
        for nal in nals {
            data.extend_from_slice(&START_CODE);
            data.extend_from_slice(nal);
        }
        // The codec's input queue is short: wait for a free buffer while draining output.
        for attempt in 0..200 {
            self.drain(out, 0)?;
            let index = unsafe { AMediaCodec_dequeueInputBuffer(self.codec, 10_000) };
            if attempt == 100 {
                eprintln!("TjaVideo: no input buffer after 1 s (dequeue {index})");
            }
            if index >= 0 {
                let index = index as usize;
                let mut size = 0usize;
                let buffer = unsafe { AMediaCodec_getInputBuffer(self.codec, index, &mut size) };
                if buffer.is_null() || size < data.len() {
                    return Err(format!("input buffer {size} < {}", data.len()));
                }
                unsafe {
                    ptr::copy_nonoverlapping(data.as_ptr(), buffer, data.len());
                    let status = AMediaCodec_queueInputBuffer(
                        self.codec,
                        index,
                        0,
                        data.len(),
                        pts_us as u64,
                        0,
                    );
                    if !ok(status) {
                        return Err(format!("queue input: {}", status.0));
                    }
                }
                self.last_pts_us = pts_us;
                self.needs_config = false;
                self.drain(out, 0)?;
                return Ok(());
            }
        }
        Err("no input buffer".into())
    }

    /// Signals end of stream and reads the remaining pictures.
    pub(crate) fn finish(&mut self, out: &mut dyn FnMut(Picture, f64)) -> Result<(), String> {
        if !self.eos_input {
            for _ in 0..200 {
                let index = unsafe { AMediaCodec_dequeueInputBuffer(self.codec, 10_000) };
                if index >= 0 {
                    unsafe {
                        let status = AMediaCodec_queueInputBuffer(
                            self.codec,
                            index as usize,
                            0,
                            0,
                            self.last_pts_us as u64,
                            AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM,
                        );
                        if !ok(status) {
                            return Err(format!("queue end of stream: {}", status.0));
                        }
                    }
                    self.eos_input = true;
                    break;
                }
            }
            if !self.eos_input {
                return Err("end of stream was not queued".into());
            }
        }
        for _ in 0..1000 {
            self.drain(out, 10_000)?;
            if self.eos_output {
                return Ok(());
            }
        }
        Err("no end of stream from the decoder".into())
    }

    /// Drops the queued pictures and restarts at the next keyframe (after a seek).
    pub(crate) fn reset(&mut self) {
        unsafe {
            AMediaCodec_flush(self.codec);
            loop {
                let mut image: *mut AImage = ptr::null_mut();
                if !ok(AImageReader_acquireNextImage(self.reader, &mut image)) || image.is_null() {
                    break;
                }
                AImage_delete(image);
            }
        }
        self.eos_input = false;
        self.eos_output = false;
        self.needs_config = true;
    }

    fn drain(&mut self, out: &mut dyn FnMut(Picture, f64), timeout_us: i64) -> Result<(), String> {
        loop {
            let mut info = AMediaCodecBufferInfo {
                offset: 0,
                size: 0,
                presentationTimeUs: 0,
                flags: 0,
            };
            let index =
                unsafe { AMediaCodec_dequeueOutputBuffer(self.codec, &mut info, timeout_us) };
            if index >= 0 {
                // Surface output: the picture is posted to the reader's window on release.
                let status =
                    unsafe { AMediaCodec_releaseOutputBuffer(self.codec, index as usize, true) };
                if !ok(status) {
                    return Err(format!("release output: {}", status.0));
                }
                self.take_images(out)?;
                if info.flags & AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM != 0 {
                    self.eos_output = true;
                }
            } else if index as i32 == AMEDIACODEC_INFO_OUTPUT_FORMAT_CHANGED {
                // The surface already has the size; the colour standard and range are read here.
                let format = unsafe { AMediaCodec_getOutputFormat(self.codec) };
                if !format.is_null() {
                    let mut standard = 0i32;
                    let mut range = 0i32;
                    unsafe {
                        let _ =
                            AMediaFormat_getInt32(format, key(KEY_COLOR_STANDARD), &mut standard);
                        let _ = AMediaFormat_getInt32(format, key(KEY_COLOR_RANGE), &mut range);
                        AMediaFormat_delete(format);
                    }
                    self.color = color_from_format(standard, range);
                }
            } else if index as i32 == AMEDIACODEC_INFO_TRY_AGAIN_LATER {
                return Ok(());
            } else if index as i32 == AMEDIACODEC_INFO_OUTPUT_BUFFERS_CHANGED {
                // Deprecated for surface output.
            } else {
                return Err(format!("dequeue output: {index}"));
            }
        }
    }

    fn take_images(&mut self, out: &mut dyn FnMut(Picture, f64)) -> Result<(), String> {
        loop {
            let mut image: *mut AImage = ptr::null_mut();
            let status = unsafe { AImageReader_acquireNextImage(self.reader, &mut image) };
            if !ok(status) || image.is_null() {
                return Ok(());
            }
            let picture =
                unsafe { read_image(image, self.width, self.height, self.color, self.last_pts_us) };
            unsafe { AImage_delete(image) };
            let (picture, timestamp_ms) = picture?;
            out(picture, timestamp_ms);
        }
    }
}

impl Drop for MediaCodecDecoder {
    fn drop(&mut self) {
        unsafe {
            if !self.codec.is_null() {
                // Return every buffer first: stop waits for them, and a failed decode may leave some.
                AMediaCodec_flush(self.codec);
                AMediaCodec_stop(self.codec);
                AMediaCodec_delete(self.codec);
            }
            if !self.reader.is_null() {
                AImageReader_delete(self.reader);
            }
        }
    }
}

/// Copies one `AImage` into a tightly packed [`Picture`], honouring the crop rect and the
/// device-specific row/pixel strides. Returns the picture and its timestamp in milliseconds.
unsafe fn read_image(
    image: *mut AImage,
    expected_width: usize,
    expected_height: usize,
    fallback_color: VideoColor,
    fallback_pts_us: i64,
) -> Result<(Picture, f64), String> {
    let mut rect = AImageCropRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut width = 0i32;
    let mut height = 0i32;
    let _ = AImage_getWidth(image, &mut width);
    let _ = AImage_getHeight(image, &mut height);
    if !ok(AImage_getCropRect(image, &mut rect))
        || rect.right <= rect.left
        || rect.bottom <= rect.top
    {
        rect = AImageCropRect {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
    }
    let left = rect.left.max(0) as usize;
    let top = rect.top.max(0) as usize;
    // 4:2:0 needs even dimensions and an even crop origin.
    let width = ((rect.right - rect.left).max(0) as usize & !1).min(expected_width.max(2));
    let height = ((rect.bottom - rect.top).max(0) as usize & !1).min(expected_height.max(2));
    if width < 2 || height < 2 {
        return Err(format!(
            "image crop {}x{}",
            rect.right - rect.left,
            rect.bottom - rect.top
        ));
    }

    let mut picture = Picture::new(width, height, fallback_color);
    for plane in 0..3 {
        let mut data: *mut u8 = ptr::null_mut();
        let mut len: std::os::raw::c_int = 0;
        let mut row_stride: i32 = 0;
        let mut pixel_stride: i32 = 0;
        if !ok(AImage_getPlaneData(image, plane, &mut data, &mut len))
            || data.is_null()
            || !ok(AImage_getPlaneRowStride(image, plane, &mut row_stride))
            || !ok(AImage_getPlanePixelStride(image, plane, &mut pixel_stride))
            || row_stride <= 0
            || pixel_stride <= 0
        {
            return Err(format!("image plane {plane}"));
        }
        let len = len.max(0) as usize;
        let row_stride = row_stride as usize;
        let pixel_stride = pixel_stride as usize;
        let shift = usize::from(plane != 0);
        let plane_width = width >> shift;
        let plane_height = height >> shift;
        let origin_x = left >> shift;
        let origin_y = top >> shift;
        let dst_pitch = if plane == 0 {
            picture.width
        } else {
            picture.width / 2
        };
        for row in 0..plane_height {
            let source_row = origin_y + row;
            let start = source_row * row_stride + origin_x * pixel_stride;
            let last = start + (plane_width - 1) * pixel_stride;
            if last >= len {
                return Err(format!("image plane {plane} row {row} outside {len}"));
            }
            let source = data.add(start);
            let dst = match plane {
                0 => &mut picture.y[row * dst_pitch..(row + 1) * dst_pitch],
                1 => &mut picture.cb[row * dst_pitch..(row + 1) * dst_pitch],
                _ => &mut picture.cr[row * dst_pitch..(row + 1) * dst_pitch],
            };
            if pixel_stride == 1 {
                ptr::copy_nonoverlapping(source, dst.as_mut_ptr(), plane_width);
            } else {
                for (x, value) in dst.iter_mut().enumerate() {
                    *value = *source.add(x * pixel_stride);
                }
            }
        }
    }

    let mut timestamp_ns = 0i64;
    let timestamp_ms = if ok(AImage_getTimestamp(image, &mut timestamp_ns)) && timestamp_ns > 0 {
        timestamp_ns as f64 / 1e6
    } else {
        fallback_pts_us as f64 / 1000.0
    };
    Ok((picture, timestamp_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[link(name = "dl")]
    extern "C" {
        fn dlopen(
            filename: *const std::os::raw::c_char,
            flag: std::os::raw::c_int,
        ) -> *mut std::os::raw::c_void;
        fn dlsym(
            handle: *mut std::os::raw::c_void,
            symbol: *const std::os::raw::c_char,
        ) -> *mut std::os::raw::c_void;
    }

    /// A standalone binary has no binder thread pool (an app gets one from the Android runtime),
    /// and MediaCodec's buffer notifications arrive over binder. Start a small pool for the test.
    fn start_binder_pool() {
        unsafe {
            let lib = dlopen(
                b"libbinder_ndk.so\0".as_ptr() as *const _,
                2, /* RTLD_NOW */
            );
            if lib.is_null() {
                eprintln!("binder_ndk not loadable");
                return;
            }
            let set = dlsym(
                lib,
                b"ABinderProcess_setThreadPoolMaxThreadCount\0".as_ptr() as *const _,
            );
            let start = dlsym(
                lib,
                b"ABinderProcess_startThreadPool\0".as_ptr() as *const _,
            );
            if set.is_null() || start.is_null() {
                eprintln!("binder pool symbols missing");
                return;
            }
            let set: extern "C" fn(u32) -> bool = std::mem::transmute(set);
            let start: extern "C" fn() = std::mem::transmute(start);
            set(4);
            start();
        }
    }

    /// Device check against an FFmpeg reference, run by hand on the Pixel:
    /// `TJA_MC_FIXTURE=<mp4> TJA_MC_REFERENCE=<raw yuv420p, 30 frames> <test binary> --nocapture`.
    /// The YUV of the first 30 decoded pictures is compared plane by plane with FFmpeg's.
    #[test]
    fn the_hardware_decoder_yuv_matches_the_ffmpeg_reference() {
        let Ok(path) = std::env::var("TJA_MC_FIXTURE") else {
            eprintln!("skip: TJA_MC_FIXTURE is not set");
            return;
        };
        let Ok(reference_path) = std::env::var("TJA_MC_REFERENCE") else {
            eprintln!("skip: TJA_MC_REFERENCE is not set");
            return;
        };
        let data = std::fs::read(&path).expect("fixture");
        start_binder_pool();
        let video = Mp4Video::parse(&data).expect("fixture parses");
        let reference = std::fs::read(&reference_path).expect("reference");
        let (width, height) = (usize::from(video.width()), usize::from(video.height()));
        let frame_len = width * height + 2 * (width / 2) * (height / 2);
        let timescale = i64::from(video.timescale().max(1));

        let mut decoder = MediaCodecDecoder::new(&video).expect("hardware decoder starts");
        let mut pictures = Vec::new();
        let mut queue_ns = 0u64;
        let mut convert_ns = 0u64;
        let mut index = 0;
        while pictures.len() < 30 && index < video.sample_count() {
            let sample = video.sample(index).expect("sample");
            let pts_us = sample.pts() * 1_000_000 / timescale;
            let nals: Vec<&[u8]> = video.nals(index).expect("nals").flatten().collect();
            let started = Instant::now();
            decoder
                .queue(&nals, pts_us, &mut |picture, _timestamp| {
                    let started = Instant::now();
                    let _ = picture.to_rgba();
                    convert_ns += started.elapsed().as_nanos() as u64;
                    pictures.push(picture);
                })
                .expect("decodes");
            queue_ns += started.elapsed().as_nanos() as u64;
            index += 1;
        }
        let _ = decoder.finish(&mut |picture, _timestamp| pictures.push(picture));
        println!(
            "pictures={} queued_samples={index} queue_ms_per_picture={:.2} convert_ms_per_picture={:.2}",
            pictures.len(),
            queue_ns as f64 / 1e6 / pictures.len().max(1) as f64,
            convert_ns as f64 / 1e6 / pictures.len().max(1) as f64
        );
        assert!(pictures.len() >= 30, "only {} pictures", pictures.len());

        let mut worst = 0i32;
        let mut differing = 0usize;
        let mut total = 0usize;
        for (n, picture) in pictures.iter().take(30).enumerate() {
            assert_eq!(
                (picture.width, picture.height),
                (width, height),
                "picture {n} size"
            );
            assert_eq!(picture.y.len(), width * height);
            assert_eq!(picture.cb.len(), width / 2 * (height / 2));
            assert_eq!(picture.cr.len(), width / 2 * (height / 2));
            let base = n * frame_len;
            let y_ref = &reference[base..base + width * height];
            let u_ref = &reference
                [base + width * height..base + width * height + (width / 2) * (height / 2)];
            let v_ref =
                &reference[base + width * height + (width / 2) * (height / 2)..base + frame_len];
            for (got, want) in picture.y.iter().zip(y_ref).chain(
                picture
                    .cb
                    .iter()
                    .zip(u_ref)
                    .chain(picture.cr.iter().zip(v_ref)),
            ) {
                let d = (i32::from(*got) - i32::from(*want)).abs();
                worst = worst.max(d);
                differing += usize::from(d != 0);
                total += 1;
            }
        }
        println!("frames=30 max_diff={worst} differing={differing}/{total}");
    }

    /// Pure conversion cost on the device, without a decoder: 30 conversions of a 1080p picture.
    #[test]
    fn the_conversion_of_a_1080p_picture() {
        let mut picture = Picture::new(1920, 1080, VideoColor::default());
        for (i, v) in picture.y.iter_mut().enumerate() {
            *v = (i % 251) as u8;
        }
        for v in picture.cb.iter_mut() {
            *v = 90;
        }
        for v in picture.cr.iter_mut() {
            *v = 160;
        }
        let started = Instant::now();
        for _ in 0..30 {
            let _ = picture.to_rgba().expect("converts");
        }
        println!(
            "convert_1080p_ms={:.2}",
            started.elapsed().as_secs_f64() * 1000.0 / 30.0
        );
    }
}
