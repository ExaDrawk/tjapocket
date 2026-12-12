//! One dedicated low-latency drum stream. Only the callback owns the voices;
//! control producers serialize ring writes, and the callback never locks.
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use tja_audio::{DecodedAudio, SpscRing};

struct Shared {
    requests: SpscRing,
    failed: AtomicBool,
    plays: AtomicU64,
    latency_sum: AtomicU64,
    latency_max: AtomicU64,
}
impl Shared {
    fn new() -> Self {
        Self {
            requests: SpscRing::new(4, 64),
            failed: AtomicBool::new(false),
            plays: AtomicU64::new(0),
            latency_sum: AtomicU64::new(0),
            latency_max: AtomicU64::new(0),
        }
    }
    fn submit(&self, kind: usize, gain: f32, ns: u64) -> bool {
        !self.failed.load(Ordering::Acquire)
            && self.requests.push(&[
                kind as f32,
                gain,
                (ns / 1_000_000_000) as f32,
                (ns % 1_000_000_000) as f32,
            ]) == 1
    }
}
#[derive(Clone, Copy)]
struct Voice {
    kind: usize,
    frame: usize,
    gain: f32,
}
struct Callback {
    shared: Arc<Shared>,
    samples: [Arc<DecodedAudio>; 2],
    voices: [Option<Voice>; 32],
    next: usize,
}
impl Callback {
    fn render(&mut self, out: &mut [f32], now: u64) {
        out.fill(0.0);
        let mut request = [0.0; 4];
        while self.shared.requests.pop(&mut request) == 1 {
            let kind = (request[0] as usize).min(1);
            let slot = self
                .voices
                .iter()
                .position(Option::is_none)
                .unwrap_or(self.next);
            self.voices[slot] = Some(Voice {
                kind,
                frame: 0,
                gain: request[1] * 0.5,
            });
            self.next = (slot + 1) % 32;
            let ns = request[2] as u64 * 1_000_000_000 + request[3] as u64;
            let latency = now.saturating_sub(ns);
            self.shared.plays.fetch_add(1, Ordering::Relaxed);
            self.shared
                .latency_sum
                .fetch_add(latency, Ordering::Relaxed);
            self.shared
                .latency_max
                .fetch_max(latency, Ordering::Relaxed);
        }
        for voice in &mut self.voices {
            let Some(v) = voice else { continue };
            let audio = &self.samples[v.kind];
            let channels = audio.channels as usize;
            let available = audio.samples.len() / channels;
            for frame in out.as_chunks_mut::<2>().0.iter_mut() {
                if v.frame >= available {
                    break;
                }
                frame[0] += audio.samples[v.frame * channels] * v.gain;
                frame[1] += audio.samples[v.frame * channels + usize::from(channels > 1)] * v.gain;
                v.frame += 1;
            }
            if v.frame >= available {
                *voice = None;
            }
        }
        for sample in out {
            *sample = sample.clamp(-1.0, 1.0);
        }
    }
}

#[cfg(target_os = "android")]
pub mod android {
    use super::*;
    use std::{
        ffi::{c_char, c_int, c_long, c_void, CStr},
        ptr,
        sync::{Mutex, OnceLock},
    };
    type Ptr = *mut c_void;
    type ResultFn = unsafe extern "C" fn(Ptr) -> i32;
    type Set = unsafe extern "C" fn(Ptr, i32);
    type Data = unsafe extern "C" fn(Ptr, Ptr, Ptr, i32) -> i32;
    type Error = unsafe extern "C" fn(Ptr, Ptr, i32);
    struct Api {
        create: unsafe extern "C" fn(*mut Ptr) -> i32,
        delete: ResultFn,
        rate: Set,
        channels: Set,
        format: Set,
        performance: Set,
        sharing: Set,
        usage: Option<Set>,
        data: unsafe extern "C" fn(Ptr, Data, Ptr),
        error: unsafe extern "C" fn(Ptr, Error, Ptr),
        open: unsafe extern "C" fn(Ptr, *mut Ptr) -> i32,
        start: ResultFn,
        pause: ResultFn,
        close: ResultFn,
        get_rate: ResultFn,
        get_channels: ResultFn,
        get_format: ResultFn,
        get_burst: ResultFn,
        get_buffer: ResultFn,
        get_sharing: ResultFn,
        get_performance: ResultFn,
        get_xruns: ResultFn,
        buffer: unsafe extern "C" fn(Ptr, i32) -> i32,
    }
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> Ptr;
        fn dlsym(handle: Ptr, name: *const c_char) -> Ptr;
    }
    #[repr(C)]
    struct Timespec {
        sec: c_long,
        nsec: c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int;
    }
    fn now_ns() -> u64 {
        let mut ts = Timespec { sec: 0, nsec: 0 };
        unsafe { clock_gettime(1, &mut ts) };
        ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
    }
    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| unsafe {
            // Dynamic lookup keeps API 24/25 installations loadable. The
            // library stays loaded for the process lifetime, including callbacks.
            let lib = dlopen(c"libaaudio.so".as_ptr(), 2);
            if lib.is_null() {
                return None;
            }
            unsafe fn symbol(lib: Ptr, name: &CStr) -> Option<Ptr> {
                let p = unsafe { dlsym(lib, name.as_ptr()) };
                (!p.is_null()).then_some(p)
            }
            macro_rules! f {
                ($name:literal,$ty:ty) => {
                    std::mem::transmute::<Ptr, $ty>(symbol(
                        lib,
                        CStr::from_bytes_with_nul_unchecked(concat!($name, "\0").as_bytes()),
                    )?)
                };
            }
            Some(Api {
                create: f!(
                    "AAudio_createStreamBuilder",
                    unsafe extern "C" fn(*mut Ptr) -> i32
                ),
                delete: f!("AAudioStreamBuilder_delete", ResultFn),
                rate: f!("AAudioStreamBuilder_setSampleRate", Set),
                channels: f!("AAudioStreamBuilder_setChannelCount", Set),
                format: f!("AAudioStreamBuilder_setFormat", Set),
                performance: f!("AAudioStreamBuilder_setPerformanceMode", Set),
                sharing: f!("AAudioStreamBuilder_setSharingMode", Set),
                usage: symbol(lib, c"AAudioStreamBuilder_setUsage")
                    .map(|p| std::mem::transmute::<Ptr, Set>(p)),
                data: f!(
                    "AAudioStreamBuilder_setDataCallback",
                    unsafe extern "C" fn(Ptr, Data, Ptr)
                ),
                error: f!(
                    "AAudioStreamBuilder_setErrorCallback",
                    unsafe extern "C" fn(Ptr, Error, Ptr)
                ),
                open: f!(
                    "AAudioStreamBuilder_openStream",
                    unsafe extern "C" fn(Ptr, *mut Ptr) -> i32
                ),
                start: f!("AAudioStream_requestStart", ResultFn),
                pause: f!("AAudioStream_requestPause", ResultFn),
                close: f!("AAudioStream_close", ResultFn),
                get_rate: f!("AAudioStream_getSampleRate", ResultFn),
                get_channels: f!("AAudioStream_getChannelCount", ResultFn),
                get_format: f!("AAudioStream_getFormat", ResultFn),
                get_burst: f!("AAudioStream_getFramesPerBurst", ResultFn),
                get_buffer: f!("AAudioStream_getBufferSizeInFrames", ResultFn),
                get_sharing: f!("AAudioStream_getSharingMode", ResultFn),
                get_performance: f!("AAudioStream_getPerformanceMode", ResultFn),
                get_xruns: f!("AAudioStream_getXRunCount", ResultFn),
                buffer: f!(
                    "AAudioStream_setBufferSizeInFrames",
                    unsafe extern "C" fn(Ptr, i32) -> i32
                ),
            })
        })
        .as_ref()
    }
    unsafe extern "C" fn data(_stream: Ptr, user: Ptr, audio: Ptr, frames: i32) -> i32 {
        if frames <= 0 || audio.is_null() {
            return 0;
        }
        // AAudio serializes data callbacks; only this thread mutates Callback.
        let state = unsafe { &mut *user.cast::<Callback>() };
        let out =
            unsafe { std::slice::from_raw_parts_mut(audio.cast::<f32>(), frames as usize * 2) };
        state.render(out, now_ns());
        0
    }
    unsafe extern "C" fn error(_stream: Ptr, user: Ptr, _error: i32) {
        // Separate immutable Shared userdata: error/data callbacks may overlap.
        unsafe { &*user.cast::<Shared>() }
            .failed
            .store(true, Ordering::Release);
    }
    struct Stream {
        api: &'static Api,
        stream: Ptr,
        _state: Box<Callback>,
        shared: Arc<Shared>,
    }
    // Control accesses are serialized by OUTPUT. Data only touches its own
    // voices and the atomics/SPSC ring in Shared, never the control mutex.
    unsafe impl Send for Stream {}
    impl Drop for Stream {
        fn drop(&mut self) {
            unsafe {
                (self.api.close)(self.stream);
            }
        }
    }
    static OUTPUT: Mutex<Option<Stream>> = Mutex::new(None);
    pub fn start(samples: [Arc<DecodedAudio>; 2]) -> bool {
        let mut output = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        *output = None;
        let Some(api) = api() else {
            return false;
        };
        if samples
            .iter()
            .any(|s| !matches!(s.channels, 1 | 2) || s.sample_rate == 0 || s.samples.is_empty())
        {
            return false;
        }
        let rate = samples[0].sample_rate;
        let samples = samples.map(|s| {
            if s.sample_rate == rate {
                s
            } else {
                Arc::new((*s).clone().resampled_to(rate))
            }
        });
        let shared = Arc::new(Shared::new());
        let mut state = Box::new(Callback {
            shared: shared.clone(),
            samples,
            voices: [None; 32],
            next: 0,
        });
        unsafe {
            let mut builder = ptr::null_mut();
            if (api.create)(&mut builder) != 0 {
                return false;
            }
            (api.rate)(builder, rate as i32);
            (api.channels)(builder, 2);
            (api.format)(builder, 2);
            (api.performance)(builder, 12);
            (api.sharing)(builder, 0);
            if let Some(usage) = api.usage {
                usage(builder, 14);
            }
            (api.data)(builder, data, (&mut *state as *mut Callback).cast());
            (api.error)(builder, error, Arc::as_ptr(&shared).cast_mut().cast());
            let mut stream = ptr::null_mut();
            let result = (api.open)(builder, &mut stream);
            (api.delete)(builder);
            if result != 0 || stream.is_null() {
                return false;
            }
            if (api.get_rate)(stream) != rate as i32
                || (api.get_channels)(stream) != 2
                || (api.get_format)(stream) != 2
                || (api.get_performance)(stream) != 12
            {
                (api.close)(stream);
                return false;
            }
            (api.buffer)(stream, ((api.get_burst)(stream) * 2).max(1));
            if (api.start)(stream) != 0 {
                (api.close)(stream);
                return false;
            }
            *output = Some(Stream {
                api,
                stream,
                _state: state,
                shared,
            });
        }
        true
    }
    pub fn submit(kind: usize, gain: f32, ns: u64) -> bool {
        let output = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        output.as_ref().is_some_and(|s| {
            s.shared
                .submit(kind, gain, if ns > 0 { ns } else { now_ns() })
        })
    }
    pub fn pause(paused: bool) {
        let output = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = output.as_ref() {
            let result = unsafe {
                if paused {
                    (s.api.pause)(s.stream)
                } else {
                    (s.api.start)(s.stream)
                }
            };
            if result < 0 {
                s.shared.failed.store(true, Ordering::Release);
            }
        }
    }
    pub fn stop() {
        *OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    pub fn diag() -> [i64; 8] {
        let output = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = output.as_ref() else {
            return [0; 8];
        };
        unsafe {
            [
                s.shared.plays.load(Ordering::Relaxed) as i64,
                s.shared.latency_sum.load(Ordering::Relaxed) as i64,
                s.shared.latency_max.load(Ordering::Relaxed) as i64,
                (s.api.get_xruns)(s.stream) as i64,
                (s.api.get_burst)(s.stream) as i64,
                (s.api.get_buffer)(s.stream) as i64,
                (s.api.get_sharing)(s.stream) as i64,
                (s.api.get_rate)(s.stream) as i64,
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_starts_hits_in_the_first_frame_and_mixes_without_a_bgm_queue() {
        let audio = Arc::new(DecodedAudio {
            samples: vec![0.5; 4],
            channels: 1,
            sample_rate: 48000,
        });
        let shared = Arc::new(Shared::new());
        let mut callback = Callback {
            shared: shared.clone(),
            samples: [audio.clone(), audio],
            voices: [None; 32],
            next: 0,
        };
        assert!(shared.submit(0, 0.8, 1000));
        assert!(shared.submit(1, 0.4, 1000));
        let mut out = [0.0; 12];
        callback.render(&mut out, 2000);
        assert!((out[0] - 0.3).abs() < 0.0001);
        assert_eq!(out[0], out[1]);
        assert_eq!(out[8], 0.0);
        callback.render(&mut out, 3000);
        assert_eq!(out, [0.0; 12]);
        assert_eq!(shared.plays.load(Ordering::Relaxed), 2);
        assert_eq!(shared.latency_max.load(Ordering::Relaxed), 1000);
    }
    #[test]
    fn callback_queue_is_bounded_and_rejects_overflow_for_pcm_fallback() {
        let shared = Shared::new();
        for _ in 0..64 {
            assert!(shared.submit(0, 1.0, 0));
        }
        assert!(!shared.submit(0, 1.0, 0));
        shared.failed.store(true, Ordering::Release);
        assert!(!shared.submit(0, 1.0, 0));
    }
}
