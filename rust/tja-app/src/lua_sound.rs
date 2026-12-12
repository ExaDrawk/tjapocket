//! The audio of the Lua dan list: tja-lua's `SoundHost` (its SOUND API) over the same decoder the game uses
//! (`tja_audio::decode_audio`), mixed to 48 kHz stereo for the device's output thread
//! (NativeLuaDanActivity.kt pulls blocks through `nativeLuaDanAudioFill`).
//!
//! The voices sit behind their own lock: the render thread changes them, the output thread mixes them,
//! and neither waits for the other's frame (the screen's lock is not taken by the output thread).
//!
//! Deviations, kept on purpose: `set_speed` is stored and read back but does not change the pitch or the
//! playback rate (no time-stretch yet); the group (`SoundGroup`) does not change any gain. The file is
//! checked when it is loaded (as in C#), but decoded on a worker thread: until that finishes the voice is
//! silent, and a file that fails to decode stays silent rather than failing the load. Decoding on the
//! caller's thread blocked the UI thread for seconds when a dan list loads its sounds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use tja_audio::{decode_audio, DecodedAudio};
use tja_lua::api::sound::{HostHandle, SoundGroup, SoundHost};

/// The device output's sample rate (the same rate the menu audio uses).
pub const OUTPUT_RATE: u32 = 48_000;

struct Voice {
    /// Interleaved stereo at `OUTPUT_RATE`; `None` until the worker has decoded the file.
    audio: Option<Arc<DecodedAudio>>,
    /// Position in frames.
    position: f64,
    playing: bool,
    finished: bool,
    looping: bool,
    /// Whole percent: 100 is unity gain.
    volume: i32,
    /// -100 (left) .. 100 (right).
    pan: i32,
    speed: f64,
    /// The file's name, for the play log.
    name: String,
    /// Whether this play's first mixed block has been logged.
    announced: bool,
    /// The `ESoundGroup` it was loaded in (`CSkin.HoldBack`, CSkin.cs:74).
    group: SoundGroup,
    /// A `play` that arrived while the song playback was held: its looping flag, started when the hold ends.
    held_play: Option<bool>,
}

impl Voice {
    fn new(name: String, audio: Option<Arc<DecodedAudio>>) -> Voice {
        Voice {
            audio,
            position: 0.0,
            playing: false,
            finished: false,
            looping: false,
            volume: 100,
            pan: 0,
            speed: 1.0,
            name,
            announced: false,
            group: SoundGroup::SoundEffect,
            held_play: None,
        }
    }

    fn frames(&self) -> f64 {
        self.audio
            .as_ref()
            .map_or(0.0, |audio| (audio.samples.len() / 2) as f64)
    }
}

/// Sample statistics of the mixed output since the last report.
#[derive(Default)]
struct MixStats {
    blocks: u64,
    silent_blocks: u64,
    samples: u64,
    sum_squares: f64,
    peak: f32,
}

/// Every loaded voice of one dan list.
#[derive(Default)]
pub struct VoiceBank {
    next: u64,
    voices: HashMap<u64, Voice>,
    /// Frames mixed so far: the output clock, which the device plays in order.
    out_frames: u64,
    /// The stage time of the latest frame (`LuaDanScreen::step`).
    pub(crate) script_ms: f64,
    stats: MixStats,
    /// Play calls and first audible blocks since the last report.
    events: Vec<String>,
    /// `CStageTransition.HoldsNewBgm` (CStageTransition.cs:129): song playback started during a stage
    /// transition waits until the target stage is fully on screen.
    song_playback_held: bool,
}

pub type SharedBank = Arc<Mutex<VoiceBank>>;

impl VoiceBank {
    /// Mixes the playing voices into `out` (interleaved stereo, `OUTPUT_RATE`), advancing them. The
    /// output is first cleared, so an idle bank writes silence.
    pub fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        let block_ms = self.out_frames as f64 * 1000.0 / OUTPUT_RATE as f64;
        for voice in self.voices.values_mut().filter(|voice| voice.playing) {
            let Some(audio) = voice.audio.clone() else {
                continue;
            };
            if !voice.announced {
                voice.announced = true;
                self.events
                    .push(format!("audible {} out_ms={:.1}", voice.name, block_ms));
            }
            let gain = voice.volume.clamp(0, 400) as f32 / 100.0;
            let pan = voice.pan.clamp(-100, 100) as f32 / 100.0;
            let left = gain * (1.0 - pan).min(1.0);
            let right = gain * (1.0 + pan).min(1.0);
            let total = (audio.samples.len() / 2) as f64;
            for frame in 0..frames {
                if voice.position >= total {
                    if voice.looping && total > 0.0 {
                        voice.position -= total;
                    } else {
                        voice.playing = false;
                        voice.finished = true;
                        break;
                    }
                }
                let index = voice.position as usize * 2;
                out[frame * 2] += audio.samples[index] * left;
                out[frame * 2 + 1] += audio.samples[index + 1] * right;
                voice.position += 1.0;
            }
        }
        self.account(out);
    }

    /// Accounts for the block just mixed: its sample statistics, and the output clock moves on.
    fn account(&mut self, out: &[f32]) {
        let mut sum_squares = 0.0f64;
        let mut peak = 0.0f32;
        for sample in out {
            sum_squares += (*sample as f64) * (*sample as f64);
            peak = peak.max(sample.abs());
        }
        self.stats.blocks += 1;
        if peak == 0.0 {
            self.stats.silent_blocks += 1;
        }
        self.stats.samples += out.len() as u64;
        self.stats.sum_squares += sum_squares;
        self.stats.peak = self.stats.peak.max(peak);
        self.out_frames += (out.len() / 2) as u64;
    }

    /// `(loaded, playing)` voice counts, for the diagnostics line.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.voices.len(),
            self.voices.values().filter(|voice| voice.playing).count(),
        )
    }

    /// `(loaded, playing)` voices of one `ESoundGroup`, for a test or diagnostic that must tell the
    /// song preview (`SongPreview`) apart from the skin's sound effects.
    pub fn group_counts(&self, group: SoundGroup) -> (usize, usize) {
        let voices = self.voices.values().filter(|voice| voice.group == group);
        let (mut loaded, mut playing) = (0, 0);
        for voice in voices {
            loaded += 1;
            if voice.playing {
                playing += 1;
            }
        }
        (loaded, playing)
    }

    /// The output clock in ms (frames mixed so far at `OUTPUT_RATE`).
    pub fn out_ms(&self) -> f64 {
        self.out_frames as f64 * 1000.0 / OUTPUT_RATE as f64
    }

    /// One line for the device log: the output clock, the stage clock, the block and sample statistics
    /// (RMS in dBFS, peak in full-scale units) and the play events. Resets the statistics and events.
    pub fn take_report(&mut self) -> String {
        let stats = std::mem::take(&mut self.stats);
        let rms_dbfs = if stats.samples > 0 && stats.sum_squares > 0.0 {
            20.0 * (stats.sum_squares / stats.samples as f64).sqrt().log10()
        } else {
            f64::NEG_INFINITY
        };
        let events = std::mem::take(&mut self.events).join("; ");
        format!(
            "out_ms={:.1} script_ms={:.1} blocks={} silent_blocks={} rms_dbfs={:.1} peak={:.3} events=[{}]",
            self.out_ms(),
            self.script_ms,
            stats.blocks,
            stats.silent_blocks,
            rms_dbfs,
            stats.peak,
            events,
        )
    }

    fn voice(&mut self, handle: HostHandle) -> Option<&mut Voice> {
        self.voices.get_mut(&handle.0)
    }

    /// `CSkin.HoldBack`: while held, a song playback `play` is remembered instead of started.
    pub fn set_song_playback_held(&mut self, held: bool) {
        self.song_playback_held = held;
        if held {
            return;
        }
        let block_ms = self.out_frames as f64 * 1000.0 / OUTPUT_RATE as f64;
        for voice in self.voices.values_mut() {
            let Some(looping) = voice.held_play.take() else {
                continue;
            };
            voice.position = 0.0;
            voice.playing = true;
            voice.finished = false;
            voice.looping = looping;
            voice.announced = false;
            self.events.push(format!(
                "play {} script_ms={:.1} out_ms={:.1} loop={} held",
                voice.name, self.script_ms, block_ms, looping
            ));
        }
    }
}

/// Converts mixed `f32` samples to the device's `i16` format, clamped.
pub fn to_i16(mixed: &[f32], out: &mut [i16]) {
    for (sample, dst) in mixed.iter().zip(out.iter_mut()) {
        *dst = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
    }
}

/// The decoded file as interleaved stereo at `OUTPUT_RATE`: mono is duplicated, extra channels are dropped.
fn to_output_stereo(audio: DecodedAudio) -> DecodedAudio {
    let audio = audio.resampled_to(OUTPUT_RATE);
    let channels = audio.channels.max(1) as usize;
    let frames = audio.samples.len() / channels;
    let mut samples = Vec::with_capacity(frames * 2);
    for frame in 0..frames {
        let base = frame * channels;
        samples.push(audio.samples[base]);
        samples.push(audio.samples[base + if channels > 1 { 1 } else { 0 }]);
    }
    DecodedAudio {
        samples,
        channels: 2,
        sample_rate: OUTPUT_RATE,
    }
}

/// The `SoundHost` the Lua world attaches: every call locks the bank briefly. Decoding runs on the worker
/// thread that `new` starts; it ends when the host is dropped.
pub struct BankHost {
    bank: SharedBank,
    jobs: Sender<(u64, PathBuf)>,
}

impl BankHost {
    pub fn new(bank: SharedBank) -> BankHost {
        let (jobs, queue) = channel::<(u64, PathBuf)>();
        let worker_bank = bank.clone();
        thread::Builder::new()
            .name("tja-lua-decode".into())
            .spawn(move || {
                for (id, path) in queue {
                    let decoded = std::fs::read(&path)
                        .ok()
                        .and_then(|bytes| decode_audio(&bytes).ok())
                        .map(|audio| Arc::new(to_output_stereo(audio)));
                    let mut guard = worker_bank
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    if let Some(voice) = guard.voices.get_mut(&id) {
                        voice.audio = decoded;
                    }
                }
            })
            .expect("the decode worker starts");
        BankHost { bank, jobs }
    }

    fn with<R>(&self, run: impl FnOnce(&mut VoiceBank) -> R) -> R {
        run(&mut self.bank.lock().unwrap_or_else(|error| error.into_inner()))
    }

    /// `CSkin.HoldBack` (CSkin.cs:74): hold or release the next stage's song playback.
    pub fn set_song_playback_held(&mut self, held: bool) {
        self.with(|bank| bank.set_song_playback_held(held));
    }
}

impl SoundHost for BankHost {
    fn load(&mut self, path: &Path, group: SoundGroup) -> Result<HostHandle, String> {
        if !path.is_file() {
            return Err(format!("{}: no such file", path.display()));
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let id = self.with(|bank| {
            bank.next += 1;
            let mut voice = Voice::new(name, None);
            voice.group = group;
            bank.voices.insert(bank.next, voice);
            bank.next
        });
        self.jobs
            .send((id, path.to_path_buf()))
            .map_err(|error| error.to_string())?;
        Ok(HostHandle(id))
    }

    fn release(&mut self, handle: HostHandle) {
        self.with(|bank| bank.voices.remove(&handle.0));
    }

    fn play(&mut self, handle: HostHandle, looping: bool) {
        self.with(|bank| {
            let (script_ms, out_ms) = (bank.script_ms, bank.out_ms());
            let held = bank.song_playback_held;
            if let Some(voice) = bank.voices.get_mut(&handle.0) {
                // `CSkin.HoldBack` (CSkin.cs:74): the next stage's song playback waits for the transition
                if held && voice.group == SoundGroup::SongPlayback {
                    voice.held_play = Some(looping);
                    return;
                }
                voice.position = 0.0;
                voice.playing = true;
                voice.finished = false;
                voice.looping = looping;
                voice.announced = false;
                let line = format!(
                    "play {} script_ms={:.1} out_ms={:.1} loop={}",
                    voice.name, script_ms, out_ms, looping
                );
                bank.events.push(line);
            }
        });
    }

    fn resume(&mut self, handle: HostHandle, looping: bool) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.playing = true;
                voice.finished = false;
                voice.looping = looping;
            }
        });
    }

    fn stop(&mut self, handle: HostHandle) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.playing = false;
                voice.held_play = None;
                voice.position = 0.0;
                voice.finished = true;
            }
        });
    }

    fn pause(&mut self, handle: HostHandle) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.playing = false;
                voice.held_play = None;
            }
        });
    }

    fn set_loop(&mut self, handle: HostHandle, looping: bool) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.looping = looping;
            }
        });
    }

    fn set_volume(&mut self, handle: HostHandle, percent: i32) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.volume = percent;
            }
        });
    }

    fn volume(&self, handle: HostHandle) -> f64 {
        self.with(|bank| {
            bank.voices
                .get(&handle.0)
                .map_or(100.0, |voice| voice.volume as f64)
        })
    }

    fn set_pan(&mut self, handle: HostHandle, pan: i32) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.pan = pan;
            }
        });
    }

    fn pan(&self, handle: HostHandle) -> i32 {
        self.with(|bank| bank.voices.get(&handle.0).map_or(0, |voice| voice.pan))
    }

    fn set_speed(&mut self, handle: HostHandle, speed: f64) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.speed = speed;
            }
        });
    }

    fn speed(&self, handle: HostHandle) -> f64 {
        self.with(|bank| bank.voices.get(&handle.0).map_or(1.0, |voice| voice.speed))
    }

    fn seek(&mut self, handle: HostHandle, ms: i64) {
        self.with(|bank| {
            if let Some(voice) = bank.voice(handle) {
                voice.position =
                    (ms as f64 * OUTPUT_RATE as f64 / 1000.0).clamp(0.0, voice.frames());
            }
        });
    }

    fn position(&self, handle: HostHandle) -> f64 {
        self.with(|bank| {
            bank.voices
                .get(&handle.0)
                .map_or(0.0, |voice| voice.position * 1000.0 / OUTPUT_RATE as f64)
        })
    }

    fn duration(&self, handle: HostHandle) -> f64 {
        self.with(|bank| {
            bank.voices
                .get(&handle.0)
                .map_or(0.0, |voice| voice.frames() * 1000.0 / OUTPUT_RATE as f64)
        })
    }

    fn is_playing(&self, handle: HostHandle) -> bool {
        self.with(|bank| {
            bank.voices
                .get(&handle.0)
                .is_some_and(|voice| voice.playing)
        })
    }

    fn is_finished(&self, handle: HostHandle) -> bool {
        self.with(|bank| {
            bank.voices
                .get(&handle.0)
                .is_none_or(|voice| voice.finished)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank_with(samples: Vec<f32>, channels: u16) -> (SharedBank, HostHandle) {
        let bank: SharedBank = Arc::new(Mutex::new(VoiceBank::default()));
        let audio = DecodedAudio {
            samples,
            channels,
            sample_rate: OUTPUT_RATE,
        };
        let handle = {
            let mut guard = bank.lock().unwrap();
            guard.next += 1;
            let id = guard.next;
            guard.voices.insert(
                id,
                Voice::new(
                    "test.ogg".to_string(),
                    Some(Arc::new(to_output_stereo(audio))),
                ),
            );
            HostHandle(id)
        };
        (bank, handle)
    }

    #[test]
    fn the_report_logs_the_play_its_audible_block_and_the_rms() {
        let (bank, handle) = bank_with(vec![0.5; 2 * 960], 2);
        let mut host = BankHost::new(bank.clone());
        bank.lock().unwrap().script_ms = 100.0;
        host.play(handle, false);
        let mut first = vec![0.0f32; 2 * 960];
        bank.lock().unwrap().mix(&mut first);
        let mut second = vec![0.0f32; 2 * 960];
        bank.lock().unwrap().mix(&mut second);
        assert!(
            second.iter().all(|sample| *sample == 0.0),
            "the voice ends after one block"
        );
        let report = bank.lock().unwrap().take_report();
        // 960 frames of 0.5 then silence: mean square 0.125, RMS -9.0 dBFS; the clock is two blocks.
        assert!(
            report.contains(
                "out_ms=40.0 script_ms=100.0 blocks=2 silent_blocks=1 rms_dbfs=-9.0 peak=0.500"
            ),
            "{report}"
        );
        assert!(
            report.contains("play test.ogg script_ms=100.0 out_ms=0.0 loop=false"),
            "{report}"
        );
        assert!(report.contains("audible test.ogg out_ms=0.0"), "{report}");
        // The statistics and events are per report.
        let next = bank.lock().unwrap().take_report();
        assert!(
            next.contains("blocks=0") && next.contains("events=[]"),
            "{next}"
        );
    }

    #[test]
    fn an_idle_bank_reports_silence() {
        let bank: SharedBank = Arc::new(Mutex::new(VoiceBank::default()));
        let mut block = vec![1.0f32; 64];
        bank.lock().unwrap().mix(&mut block);
        assert!(block.iter().all(|sample| *sample == 0.0));
        let report = bank.lock().unwrap().take_report();
        assert!(
            report.contains("blocks=1 silent_blocks=1 rms_dbfs=-inf peak=0.000"),
            "{report}"
        );
    }

    #[test]
    fn a_played_voice_mixes_and_then_finishes() {
        let (bank, handle) = bank_with(vec![0.5, -0.5, 0.25, -0.25], 2);
        let mut host = BankHost::new(bank.clone());
        host.play(handle, false);
        let mut out = vec![0.0f32; 8];
        bank.lock().unwrap().mix(&mut out);
        assert_eq!(&out[..4], &[0.5, -0.5, 0.25, -0.25]);
        assert_eq!(&out[4..], &[0.0, 0.0, 0.0, 0.0]);
        assert!(host.is_finished(handle));
        assert!(!host.is_playing(handle));
    }

    #[test]
    fn mono_is_duplicated_and_a_loop_wraps() {
        let (bank, handle) = bank_with(vec![0.5, 0.25], 1);
        let mut host = BankHost::new(bank.clone());
        host.play(handle, true);
        let mut out = vec![0.0f32; 6];
        bank.lock().unwrap().mix(&mut out);
        assert_eq!(out, vec![0.5, 0.5, 0.25, 0.25, 0.5, 0.5]);
        assert!(host.is_playing(handle));
    }

    #[test]
    fn volume_and_pan_scale_the_channels() {
        let (bank, handle) = bank_with(vec![1.0, 1.0], 2);
        let mut host = BankHost::new(bank.clone());
        host.set_volume(handle, 50);
        host.set_pan(handle, 100);
        host.play(handle, false);
        let mut out = vec![0.0f32; 2];
        bank.lock().unwrap().mix(&mut out);
        assert!(
            (out[0] - 0.0).abs() < 1e-6,
            "left is silent at full right pan"
        );
        assert!((out[1] - 0.5).abs() < 1e-6, "right carries half volume");
    }

    #[test]
    fn song_playback_waits_while_a_transition_holds_it() {
        let bank: SharedBank = Arc::new(Mutex::new(VoiceBank::default()));
        let audio = Arc::new(to_output_stereo(DecodedAudio {
            samples: vec![0.5; 2 * 960],
            channels: 2,
            sample_rate: OUTPUT_RATE,
        }));
        {
            let mut guard = bank.lock().unwrap();
            let mut song = Voice::new("bgm.ogg".to_string(), Some(audio.clone()));
            song.group = SoundGroup::SongPlayback;
            guard.voices.insert(1, song);
            guard
                .voices
                .insert(2, Voice::new("sfx.ogg".to_string(), Some(audio)));
        }
        let mut host = BankHost::new(bank.clone());
        host.set_song_playback_held(true);
        host.play(HostHandle(1), true);
        host.play(HostHandle(2), false);
        // the effect plays, the held song playback does not
        assert!(host.is_playing(HostHandle(2)));
        assert!(!host.is_playing(HostHandle(1)));
        let mut block = vec![0.0f32; 8];
        bank.lock().unwrap().mix(&mut block);
        host.set_song_playback_held(false);
        assert!(
            host.is_playing(HostHandle(1)),
            "the held play starts when the transition ends"
        );
    }

    #[test]
    fn to_i16_clamps_to_the_device_range() {
        let mut out = [0i16; 3];
        to_i16(&[2.0, -2.0, 0.0], &mut out);
        assert_eq!(out, [i16::MAX, -i16::MAX, 0]);
    }
}
