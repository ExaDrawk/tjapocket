//! BGM + hit-SE mixer feeding the PCM ring. Runs on the
//! decode/mix thread; the realtime callback only drains the ring.

use crate::wav::DecodedAudio;
use std::sync::Arc;

const MAX_SE_VOICES: usize = 32;

/// The largest chart gain: SONGVOL 200 percent (`CSound.MaximumSongVol`, CSound.cs:18). The output is clipped to full
/// scale where it is written (`to_i16`), as the device output is in OpenTaiko.
const MAX_CHART_GAIN: f32 = 2.0;

/// One shots-style sound effect scheduled relative to the BGM playhead.
pub struct SeVoice {
    audio: Arc<DecodedAudio>,
    /// Volume multiplier (SEVOL × per-sound gain).
    gain: f32,
    /// First frame of playback on the continuous output PCM timeline.
    start_frame: u64,
}

struct BackgroundVoice {
    intro: Option<Arc<DecodedAudio>>,
    loop_audio: Option<Arc<DecodedAudio>>,
    intro_frames: u64,
    elapsed_frames: u64,
    start_frame: u64,
    gain: f32,
}

pub struct Mixer {
    bgm: DecodedAudio,
    next_bgm: Option<(u64, DecodedAudio)>,
    bgm_gain: f32,
    bgm_frame: u64,
    bgm_fraction: f64,
    bgm_rate: f64,
    output_frame: u64,
    voices: Vec<SeVoice>,
    background_voice: Option<BackgroundVoice>,
    se_mixed_frames: u64,
}

impl Mixer {
    /// `chart_gain` is SONGVOL × the user's music volume: a linear gain, which SONGVOL allows up to 200 percent
    /// (`CSound.MaximumSongVol`, CSound.cs:18; the gain is percent/100, CSound.cs:146-157), so 2.0.
    pub fn set_music_gain(&mut self, chart_gain: f32, background_gain: f32) {
        self.bgm_gain = chart_gain.clamp(0.0, MAX_CHART_GAIN);
        if let Some(voice) = self.background_voice.as_mut() {
            voice.gain = background_gain.clamp(0.0, 1.0);
        }
    }
    /// `bgm_gain` already folds SONGVOL × the user's music volume (0..=`MAX_CHART_GAIN`).
    pub fn new(bgm: DecodedAudio, bgm_gain: f32) -> Mixer {
        Mixer {
            bgm,
            next_bgm: None,
            bgm_gain,
            bgm_frame: 0,
            bgm_fraction: 0.0,
            bgm_rate: 1.0,
            output_frame: 0,
            // Keep hit scheduling allocation-free through the bounded voice
            // budget, including dense drum rolls.
            voices: Vec::with_capacity(MAX_SE_VOICES),
            background_voice: None,
            se_mixed_frames: 0,
        }
    }

    pub fn bgm_frame(&self) -> u64 {
        self.bgm_frame
    }

    pub fn output_frame(&self) -> u64 {
        self.output_frame
    }

    pub fn bgm_duration_frames(&self) -> u64 {
        if self.bgm.channels == 0 {
            0
        } else {
            (self.bgm.samples.len() / self.bgm.channels as usize) as u64
        }
    }

    /// Number of stereo frames contributed by one-shot voices. This is a
    /// low-cost diagnostic counter used to prove device-side PCM mixing.
    pub fn se_mixed_frames(&self) -> u64 {
        self.se_mixed_frames
    }

    pub fn set_bgm_rate(&mut self, rate: f64) {
        if rate.is_finite() {
            self.bgm_rate = rate.clamp(0.3, 20.0);
        }
    }

    /// Schedule the next chart audio on the continuous output-frame timeline.
    /// At most one upcoming track is held alongside the currently playing track.
    pub fn schedule_bgm(&mut self, start_frame: u64, audio: DecodedAudio) {
        self.next_bgm = Some((start_frame, audio));
    }

    pub fn has_scheduled_bgm(&self) -> bool {
        self.next_bgm.is_some()
    }

    pub fn seek_frame(&mut self, frame: u64) {
        self.bgm_fraction = 0.0;
        self.bgm_frame = frame;
        self.output_frame = frame;
        self.voices.clear();
        self.background_voice = None;
    }

    /// Schedule a hit sound. `offset_frames` counts from the NEXT fill call's
    /// first frame, so a callback hit sound never waits a whole buffer.
    pub fn play_se(&mut self, audio: Arc<DecodedAudio>, gain: f32, offset_frames: u64) {
        // Drop before push: a temporary 33rd entry would grow the reserved Vec
        // on the audio path, even though it was removed immediately afterward.
        if self.voices.len() == MAX_SE_VOICES {
            self.voices.remove(0);
        }
        self.voices.push(SeVoice {
            audio,
            gain,
            start_frame: self.output_frame + offset_frames,
        });
    }

    /// Replace the chart WAVE with a stage intro followed by its looping BGM.
    /// `None` assets are allowed so skins can provide either file independently.
    pub fn play_background(
        &mut self,
        intro: Option<Arc<DecodedAudio>>,
        loop_audio: Option<Arc<DecodedAudio>>,
        gain: f32,
    ) {
        let intro_frames = intro.as_ref().map_or(0, |audio| {
            (audio.samples.len() / usize::from(audio.channels.max(1))) as u64
        });
        let intro = intro.filter(|_| intro_frames > 0);
        let loop_audio = loop_audio.filter(|audio| !audio.samples.is_empty() && audio.channels > 0);
        self.next_bgm = None;
        self.bgm_frame = self.bgm_duration_frames();
        self.background_voice =
            (intro.is_some() || loop_audio.is_some()).then_some(BackgroundVoice {
                intro,
                loop_audio,
                intro_frames,
                elapsed_frames: 0,
                start_frame: self.output_frame,
                gain,
            });
    }

    /// Mix the next `out.len()/2` stereo frames. Returns frames of BGM
    /// consumed (zero when the song has ended; the tail keeps draining SEs).
    pub fn fill(&mut self, out: &mut [f32]) -> usize {
        self.fill_with_bgm_delay(out, 0)
    }

    /// Delay only the chart WAVE within this block. Drum/other stage sounds
    /// still advance on every output frame, including the pre-song lead-in.
    pub fn fill_with_bgm_delay(&mut self, out: &mut [f32], delay_frames: usize) -> usize {
        let channels = 2usize;
        let frame_count = out.len() / channels;
        out.fill(0.0);
        let fill_start = self.output_frame;

        // Split once at the scheduled change, even when it falls inside lead-in silence.
        let delay_frames = delay_frames.min(frame_count);
        let split = self.next_bgm.as_ref().map_or(frame_count, |(start, _)| {
            start.saturating_sub(fill_start).min(frame_count as u64) as usize
        });
        let mut bgm_frames = self.mix_bgm(&mut out[delay_frames.min(split) * 2..split * 2]);
        if split < frame_count {
            let (start, audio) = self.next_bgm.take().unwrap();
            self.bgm = audio;
            self.bgm_frame = (fill_start + split as u64).saturating_sub(start);
            self.bgm_fraction = 0.0;
            bgm_frames += self.mix_bgm(&mut out[delay_frames.max(split) * 2..frame_count * 2]);
        }
        // The PCM timeline continues through silence after EOF. Ending SEs
        // must progress instead of replaying their first block forever.
        self.output_frame += frame_count as u64;

        // SE voices.
        for voice in &mut self.voices {
            let total_frames = voice.audio.samples.len() / voice.audio.channels.max(1) as usize;
            let begin = voice.start_frame.saturating_sub(fill_start) as usize;
            if begin >= frame_count {
                continue;
            }
            let source_offset = fill_start.saturating_sub(voice.start_frame) as usize;
            let count = (frame_count - begin).min(total_frames.saturating_sub(source_offset));
            self.se_mixed_frames = self.se_mixed_frames.saturating_add(count as u64);
            let src_ch = voice.audio.channels.max(1) as usize;
            for f in 0..count {
                let base = (source_offset + f) * src_ch;
                let (sl, sr) = if src_ch == 1 {
                    (voice.audio.samples[base], voice.audio.samples[base])
                } else {
                    (voice.audio.samples[base], voice.audio.samples[base + 1])
                };
                out[(begin + f) * 2] += sl * voice.gain * 0.5;
                out[(begin + f) * 2 + 1] += sr * voice.gain * 0.5;
            }
        }
        let mut background_ended = false;
        if let Some(voice) = self.background_voice.as_mut() {
            for output_offset in 0..frame_count {
                if fill_start + (output_offset as u64) < voice.start_frame {
                    continue;
                }
                let (audio, frame) = if voice.elapsed_frames < voice.intro_frames {
                    let Some(intro) = voice.intro.as_ref() else {
                        voice.elapsed_frames = voice.intro_frames;
                        continue;
                    };
                    (intro, voice.elapsed_frames as usize)
                } else if let Some(loop_audio) = voice.loop_audio.as_ref() {
                    let channels = usize::from(loop_audio.channels.max(1));
                    let frames = loop_audio.samples.len() / channels;
                    if frames == 0 {
                        background_ended = true;
                        break;
                    }
                    (
                        loop_audio,
                        ((voice.elapsed_frames - voice.intro_frames) as usize) % frames,
                    )
                } else {
                    background_ended = true;
                    break;
                };
                let channels = usize::from(audio.channels.max(1));
                let source = frame * channels;
                let (left, right) = if channels == 1 {
                    (audio.samples[source], audio.samples[source])
                } else {
                    (audio.samples[source], audio.samples[source + 1])
                };
                out[output_offset * 2] += left * voice.gain;
                out[output_offset * 2 + 1] += right * voice.gain;
                voice.elapsed_frames += 1;
            }
        }
        if background_ended {
            self.background_voice = None;
        }
        // Retain in place: this does not allocate on the mixer hot path.
        let next_frame = self.output_frame;
        self.voices.retain(|voice| {
            let total_frames = voice.audio.samples.len() / voice.audio.channels.max(1) as usize;
            voice.start_frame.saturating_add(total_frames as u64) > next_frame
        });
        bgm_frames
    }

    /// Write the chart track over a silent stereo block. Only fractional
    /// practice speeds need interpolation between adjacent source frames.
    fn mix_bgm(&mut self, out: &mut [f32]) -> usize {
        let source_frames = self.bgm_duration_frames();
        if self.bgm_frame >= source_frames || out.is_empty() {
            return 0;
        }
        let channels = usize::from(self.bgm.channels);
        let samples = &self.bgm.samples;
        let gain = self.bgm_gain;
        if self.bgm_rate == 1.0 && self.bgm_fraction == 0.0 {
            let start = self.bgm_frame as usize;
            let count = (out.len() / 2).min((source_frames - self.bgm_frame) as usize);
            let source = &samples[start * channels..(start + count) * channels];
            let output = &mut out[..count * 2];
            if channels == 2 {
                if gain == 1.0 {
                    output.copy_from_slice(source);
                } else {
                    for (dst, src) in output.iter_mut().zip(source) {
                        *dst = *src * gain;
                    }
                }
            } else {
                let right = usize::from(channels > 1);
                for (dst, src) in output
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .zip(source.chunks_exact(channels))
                {
                    dst[0] = src[0] * gain;
                    dst[1] = src[right] * gain;
                }
            }
            self.bgm_frame += count as u64;
            return count;
        }

        let right = usize::from(channels > 1);
        let mut count = 0;
        for dst in out.as_chunks_mut::<2>().0.iter_mut() {
            if self.bgm_frame >= source_frames {
                break;
            }
            let base = self.bgm_frame as usize * channels;
            let next = (self.bgm_frame + 1).min(source_frames - 1) as usize * channels;
            for (sample, channel) in dst.iter_mut().zip([0, right]) {
                let a = samples[base + channel];
                let b = samples[next + channel];
                *sample = (a + (b - a) * self.bgm_fraction as f32) * gain;
            }
            let step = self.bgm_fraction + self.bgm_rate;
            self.bgm_frame += step.floor() as u64;
            self.bgm_fraction = step.fract();
            count += 1;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::DecodedAudio;

    fn steady_track(level: f32) -> DecodedAudio {
        DecodedAudio {
            samples: vec![level; 8],
            channels: 2,
            sample_rate: 48_000,
        }
    }

    #[test]
    fn a_song_vol_above_100_amplifies_the_chart_track() {
        // SONGVOL 200 is a linear gain of 2.0 (CSound.cs:146-157): the track doubles, it is not capped at 1.0
        let mut mixer = Mixer::new(steady_track(0.25), 0.0);
        mixer.set_music_gain(2.0, 1.0);
        let mut out = [0.0f32; 8];
        mixer.fill(&mut out);
        assert!(
            out.iter().all(|sample| (sample - 0.5).abs() < 1e-6),
            "{out:?}"
        );
    }

    #[test]
    fn a_chart_gain_is_capped_at_song_vol_200() {
        // CSound.MaximumSongVol = 200 (CSound.cs:18): a larger gain is 2.0
        let mut mixer = Mixer::new(steady_track(0.25), 0.0);
        mixer.set_music_gain(5.0, 1.0);
        let mut out = [0.0f32; 8];
        mixer.fill(&mut out);
        assert!(
            out.iter().all(|sample| (sample - 0.5).abs() < 1e-6),
            "{out:?}"
        );
    }

    #[test]
    fn scheduled_bgm_switches_inside_the_output_block() {
        let track = |sample| DecodedAudio {
            samples: vec![sample; 8],
            channels: 1,
            sample_rate: 8,
        };
        let mut mixer = Mixer::new(track(0.25), 1.0);
        mixer.schedule_bgm(3, track(0.75));
        let mut out = [0.0; 12];
        mixer.fill(&mut out);
        assert_eq!(
            out,
            [0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.75, 0.75, 0.75, 0.75, 0.75, 0.75]
        );
    }

    #[test]
    fn scheduled_bgm_switches_during_lead_in_at_normal_and_practice_rates() {
        for (rate, expected) in [(1.0, 0.75), (0.5, 0.625)] {
            let track = |samples| DecodedAudio {
                samples,
                channels: 1,
                sample_rate: 8,
            };
            let mut mixer = Mixer::new(track(vec![1.0; 8]), 1.0);
            mixer.set_bgm_rate(rate);
            mixer.schedule_bgm(1, track(vec![0.5, 0.75, 1.0]));
            let mut out = [0.0; 8];
            assert_eq!(mixer.fill_with_bgm_delay(&mut out, 2), 2);
            assert_eq!(out, [0.0, 0.0, 0.0, 0.0, 0.5, 0.5, expected, expected]);
            assert!(!mixer.has_scheduled_bgm());
        }
    }

    #[test]
    fn one_shots_advance_between_blocks_and_finish_after_bgm_eof() {
        let bgm = DecodedAudio {
            samples: vec![0.0; 2],
            channels: 2,
            sample_rate: 48000,
        };
        let mut mixer = Mixer::new(bgm, 1.0);
        let se = DecodedAudio {
            samples: vec![0.2, 0.4, 0.6, 0.8],
            channels: 1,
            sample_rate: 48000,
        };
        mixer.play_se(Arc::new(se), 1.0, 0);
        let mut block = [0.0; 4];
        mixer.fill(&mut block);
        assert_eq!(block, [0.1, 0.1, 0.2, 0.2]);
        mixer.fill(&mut block);
        assert_eq!(block, [0.3, 0.3, 0.4, 0.4]);
        mixer.fill(&mut block);
        assert_eq!(block, [0.0; 4]);
        assert_eq!(mixer.bgm_frame(), 1);
        assert_eq!(mixer.output_frame(), 6);
        assert_eq!(mixer.se_mixed_frames(), 4);
    }

    #[test]
    fn bgm_delay_preserves_scheduled_se_across_the_song_start_boundary() {
        let mut mixer = Mixer::new(
            DecodedAudio {
                samples: vec![0.1, 0.2, 0.3],
                channels: 1,
                sample_rate: 48000,
            },
            1.0,
        );
        mixer.play_se(
            Arc::new(DecodedAudio {
                samples: vec![1.0, 0.5, -0.5, -1.0, 0.25],
                channels: 1,
                sample_rate: 48000,
            }),
            1.0,
            1,
        );
        let mut block = [0.0; 8];
        assert_eq!(mixer.fill_with_bgm_delay(&mut block, 2), 2);
        for (actual, expected) in block
            .iter()
            .zip([0.0, 0.0, 0.5, 0.5, 0.35, 0.35, -0.05, -0.05])
        {
            assert!((actual - expected).abs() < 0.000001);
        }
        assert_eq!(mixer.output_frame(), 4);
        assert_eq!(mixer.bgm_frame(), 2);
        let mut tail = [0.0; 4];
        assert_eq!(mixer.fill(&mut tail), 1);
        for (actual, expected) in tail.iter().zip([-0.2, -0.2, 0.125, 0.125]) {
            assert!((actual - expected).abs() < 0.000001);
        }
        assert_eq!(mixer.output_frame(), 6);
        assert_eq!(mixer.bgm_frame(), 3);
        assert_eq!(mixer.se_mixed_frames(), 5);
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn bgm_advances_and_ends() {
        let bgm = DecodedAudio {
            samples: vec![0.25; 1000],
            channels: 2,
            sample_rate: 48000,
        };
        let mut mixer = Mixer::new(bgm, 1.0);
        let mut out = vec![0.0f32; 800];
        assert_eq!(mixer.fill(&mut out), 400);
        assert_eq!(mixer.bgm_frame(), 400);
        assert_eq!(mixer.fill(&mut out), 100); // remaining 100 frames
        assert_eq!(mixer.bgm_frame(), 500);
        assert_eq!(mixer.fill(&mut out), 0); // ended
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn seek_drops_pending_voices() {
        let bgm = DecodedAudio {
            samples: vec![0.0; 1000],
            channels: 1,
            sample_rate: 48000,
        };
        let se = DecodedAudio {
            samples: vec![1.0; 100],
            channels: 1,
            sample_rate: 48000,
        };
        let mut mixer = Mixer::new(bgm, 1.0);
        mixer.play_se(Arc::new(se), 1.0, 0);
        mixer.seek_frame(10);
        let mut out = vec![0.0f32; 4];
        mixer.fill(&mut out);
        assert_eq!(mixer.bgm_frame(), 12);
    }

    #[test]
    fn hit_voice_budget_is_reserved_before_playback() {
        let bgm = DecodedAudio {
            samples: vec![0.0; 1000],
            channels: 1,
            sample_rate: 48000,
        };
        let mut mixer = Mixer::new(bgm, 1.0);
        assert_eq!(mixer.voices.capacity(), 32);
        let se = Arc::new(DecodedAudio {
            samples: vec![0.25; 64],
            channels: 1,
            sample_rate: 48000,
        });
        for hit in 0..1024 {
            mixer.play_se(Arc::clone(&se), hit as f32, 0);
            assert_eq!(
                mixer.voices.capacity(),
                32,
                "voice allocation grew at hit {hit}"
            );
        }
        assert_eq!(mixer.voices.len(), 32);
        assert_eq!(mixer.voices.first().unwrap().gain, 992.0);
        assert_eq!(mixer.voices.last().unwrap().gain, 1023.0);
    }

    #[test]
    fn stage_background_replaces_chart_wave_and_loops_after_intro() {
        let bgm = DecodedAudio {
            samples: vec![0.25; 4],
            channels: 1,
            sample_rate: 48000,
        };
        let intro = Arc::new(DecodedAudio {
            samples: vec![0.5],
            channels: 1,
            sample_rate: 48000,
        });
        let loop_audio = Arc::new(DecodedAudio {
            samples: vec![0.1, 0.2],
            channels: 1,
            sample_rate: 48000,
        });
        let mut mixer = Mixer::new(bgm, 1.0);
        mixer.play_background(Some(intro), Some(loop_audio), 1.0);
        let mut out = [0.0; 8];
        mixer.fill(&mut out);
        assert_eq!(out, [0.5, 0.5, 0.1, 0.1, 0.2, 0.2, 0.1, 0.1]);
        assert_eq!(mixer.bgm_frame(), 4);
    }
}

#[cfg(test)]
mod training_rate_tests {
    use super::*;
    #[test]
    fn fractional_bgm_rate_keeps_effects_at_original_speed_and_seek_resets_fraction() {
        let mut m = Mixer::new(
            DecodedAudio {
                samples: vec![0.0, 0.2, 0.4, 0.6],
                channels: 1,
                sample_rate: 48000,
            },
            1.0,
        );
        m.set_bgm_rate(0.5);
        let mut out = [0.0; 8];
        m.fill(&mut out);
        assert_eq!(out, [0.0, 0.0, 0.1, 0.1, 0.2, 0.2, 0.3, 0.3]);
        assert_eq!(m.bgm_frame(), 2);
        m.seek_frame(0);
        m.set_bgm_rate(2.0);
        m.fill(&mut out);
        assert_eq!(out, [0.0, 0.0, 0.4, 0.4, 0.0, 0.0, 0.0, 0.0]);
        m.set_bgm_rate(f64::NAN);
        m.seek_frame(0);
        m.fill(&mut out);
        assert_eq!(m.bgm_frame(), 4);
    }
}
