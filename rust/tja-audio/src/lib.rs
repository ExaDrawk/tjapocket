//! tja-audio: decode → PCM ring buffer → realtime mixer, plus the audio
//! master clock.
//!
//! The game clock is derived from frames actually handed to the audio device:
//! `played frames ÷ sample rate = audio timeline`. The platform backend
//! (AudioTrack / AAudio / OpenSL / Core Audio) only moves bytes and reports
//! playback positions; all timing decisions live here.

pub mod clock;
pub mod decode;
pub mod mixer;
pub mod ring;
pub mod wav;

pub use clock::AudioClock;
pub use decode::{decode_audio, decode_owned_audio};
pub use mixer::{Mixer, SeVoice};
pub use ring::SpscRing;
pub use wav::{decode_wav, DecodedAudio, WavError};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_converts_frames_to_song_time() {
        let mut clock = AudioClock::new(48000);
        clock.note_written(48_000);
        assert!((clock.song_time() - 1.0).abs() < 1e-9);
        clock.note_played(24_000);
        assert!((clock.played_time() - 0.5).abs() < 1e-9);
        clock.reset(0.0);
        assert_eq!(clock.song_time(), 0.0);
    }

    #[test]
    fn unified_decode_reads_wav() {
        let wav = wav::tests_support::sample_wav();
        let audio = decode_audio(&wav).unwrap();
        assert_eq!(audio.sample_rate, 44100);
        assert_eq!(audio.channels, 2);
    }

    #[test]
    fn mixer_places_se_at_request_offset() {
        let bgm = DecodedAudio {
            samples: vec![0.0; 4800],
            channels: 2,
            sample_rate: 48000,
        };
        let se = DecodedAudio {
            samples: vec![0.5, -0.5, 0.5, -0.5],
            channels: 2,
            sample_rate: 48000,
        };
        let mut mixer = Mixer::new(bgm, 0.8);
        mixer.play_se(se.into(), 1.0, 240); // 240 frames = 2.5ms
        let mut out = vec![0.0f32; 960]; // 480 stereo frames
        mixer.fill(&mut out);
        // SE starts exactly at frame 240 (sample 480): everything before stays BGM-only.
        assert_eq!(out[478], 0.0);
        assert!((out[480] - 0.5 * 1.0 * 0.5).abs() < 1e-6);
        assert!((out[483] - (-0.5) * 1.0 * 0.5).abs() < 1e-6);
        assert_eq!(mixer.se_mixed_frames(), 2);
    }
}
