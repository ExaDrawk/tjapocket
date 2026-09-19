//! BGM + hit-SE mixer feeding the PCM ring (PLAN #12). Runs on the
//! decode/mix thread; the realtime callback only drains the ring.

use crate::wav::DecodedAudio;

/// One shots-style sound effect scheduled relative to the BGM playhead.
pub struct SeVoice {
    audio: DecodedAudio,
    /// Volume multiplier (SEVOL × per-sound gain).
    gain: f32,
    /// First frame of playback, in BGM frames from the current fill position.
    start_frame: u64,
}

pub struct Mixer {
    bgm: DecodedAudio,
    bgm_gain: f32,
    bgm_frame: u64,
    voices: Vec<SeVoice>,
}

impl Mixer {
    /// `bgm_gain` already folds SONGVOL × the user's music volume (0..=1).
    pub fn new(bgm: DecodedAudio, bgm_gain: f32) -> Mixer {
        Mixer { bgm, bgm_gain, bgm_frame: 0, voices: Vec::new() }
    }

    pub fn bgm_frame(&self) -> u64 {
        self.bgm_frame
    }

    pub fn bgm_duration_frames(&self) -> u64 {
        if self.bgm.channels == 0 {
            0
        } else {
            (self.bgm.samples.len() / self.bgm.channels as usize) as u64
        }
    }

    pub fn seek_frame(&mut self, frame: u64) {
        self.bgm_frame = frame;
        self.voices.clear();
    }

    /// Schedule a hit sound. `offset_frames` counts from the NEXT fill call's
    /// first frame, so a callback hit sound never waits a whole buffer.
    pub fn play_se(&mut self, audio: DecodedAudio, gain: f32, offset_frames: u64) {
        self.voices.push(SeVoice { audio, gain, start_frame: self.bgm_frame + offset_frames });
        // keep the voice budget bounded; oldest one-shots drop first
        if self.voices.len() > 32 {
            self.voices.remove(0);
        }
    }

    /// Mix the next `out.len()/2` stereo frames. Returns frames of BGM
    /// consumed (zero when the song has ended; the tail keeps draining SEs).
    pub fn fill(&mut self, out: &mut [f32]) -> usize {
        let channels = 2usize;
        let frame_count = out.len() / channels;
        out.fill(0.0);
        let fill_start = self.bgm_frame; // SE offsets anchor to this fill's start

        // BGM (mono sources duplicate into both channels).
        let remaining = self.bgm_duration_frames().saturating_sub(self.bgm_frame) as usize;
        let bgm_frames = frame_count.min(remaining);
        if bgm_frames > 0 {
            let src = &self.bgm.samples[(self.bgm_frame as usize * self.bgm.channels as usize)..];
            let src_ch = self.bgm.channels as usize;
            for f in 0..bgm_frames {
                let base = f * src_ch;
                let (l, r) = match src_ch {
                    1 => (src[base], src[base]),
                    _ => (src[base], src[base + 1]),
                };
                out[f * 2] += l * self.bgm_gain;
                out[f * 2 + 1] += r * self.bgm_gain;
            }
            self.bgm_frame += bgm_frames as u64;
        }

        // SE voices.
        let mut done = Vec::new();
        for (vi, voice) in self.voices.iter_mut().enumerate() {
            let total_frames = voice.audio.samples.len() / voice.audio.channels.max(1) as usize;
            let begin = voice.start_frame.saturating_sub(fill_start) as usize;
            if begin >= frame_count {
                continue;
            }
            let count = (frame_count - begin).min(total_frames);
            let src_ch = voice.audio.channels.max(1) as usize;
            for f in 0..count {
                let base = f * src_ch;
                let (sl, sr) = if src_ch == 1 {
                    (voice.audio.samples[base], voice.audio.samples[base])
                } else {
                    (voice.audio.samples[base], voice.audio.samples[base + 1])
                };
                out[(begin + f) * 2] += sl * voice.gain * 0.5;
                out[(begin + f) * 2 + 1] += sr * voice.gain * 0.5;
            }
            if begin + count >= total_frames {
                done.push(vi);
            }
        }
        for vi in done.into_iter().rev() {
            self.voices.remove(vi);
        }
        bgm_frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::DecodedAudio;

    #[test]
    fn bgm_advances_and_ends() {
        let bgm = DecodedAudio { samples: vec![0.25; 1000], channels: 2, sample_rate: 48000 };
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
        let bgm = DecodedAudio { samples: vec![0.0; 1000], channels: 1, sample_rate: 48000 };
        let se = DecodedAudio { samples: vec![1.0; 100], channels: 1, sample_rate: 48000 };
        let mut mixer = Mixer::new(bgm, 1.0);
        mixer.play_se(se, 1.0, 0);
        mixer.seek_frame(10);
        let mut out = vec![0.0f32; 4];
        mixer.fill(&mut out);
        assert_eq!(mixer.bgm_frame(), 12);
    }
}
