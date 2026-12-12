//! Minimal RIFF/WAVE decoder for the TJA audio path.
//!
//! Supports the encodings real-world TJA audio uses in WAV form: PCM16 and
//! IEEE float, mono or stereo, arbitrary sample rate. Larger format families
//! (OGG/MP3/FLAC) go through symphonia in `decode.rs`.

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedAudio {
    /// Interleaved samples, converted to f32 in [-1, 1].
    pub samples: Vec<f32>,
    pub channels: u16,
    pub sample_rate: u32,
}

impl DecodedAudio {
    /// Convert a decoded source to the output clock's sample rate before it
    /// enters the realtime mixer.  TJA files commonly pair 44.1 kHz music
    /// with 48 kHz hit sounds; treating those samples as if they had the
    /// output rate changes both pitch and SE duration.
    pub fn resampled_to(self, target_rate: u32) -> DecodedAudio {
        if target_rate == 0 || self.sample_rate == 0 || target_rate == self.sample_rate {
            return self;
        }
        let channels = self.channels.max(1) as usize;
        let source_frames = self.samples.len() / channels;
        if source_frames == 0 {
            return DecodedAudio {
                sample_rate: target_rate,
                ..self
            };
        }
        let target_frames =
            ((source_frames as u64 * target_rate as u64) / self.sample_rate as u64).max(1) as usize;
        let mut samples = vec![0.0f32; target_frames.saturating_mul(channels)];
        let ratio = self.sample_rate as f64 / target_rate as f64;
        for frame in 0..target_frames {
            let source = (frame as f64 * ratio).min((source_frames - 1) as f64);
            let left = source.floor() as usize;
            let right = (left + 1).min(source_frames - 1);
            let weight = (source - left as f64) as f32;
            for channel in 0..channels {
                let a = self.samples[left * channels + channel];
                let b = self.samples[right * channels + channel];
                samples[frame * channels + channel] = a + (b - a) * weight;
            }
        }
        DecodedAudio {
            samples,
            channels: self.channels,
            sample_rate: target_rate,
        }
    }
}

impl DecodedAudio {
    pub fn duration_secs(&self) -> f64 {
        if self.sample_rate == 0 || self.channels == 0 {
            0.0
        } else {
            self.samples.len() as f64 / self.channels as f64 / self.sample_rate as f64
        }
    }
}

#[derive(Debug)]
pub struct WavError(pub String);

impl std::fmt::Display for WavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "wav: {}", self.0)
    }
}

impl std::error::Error for WavError {}

fn err<T>(msg: &str) -> Result<T, WavError> {
    Err(WavError(msg.to_string()))
}

/// Decode a RIFF/WAVE byte stream.
pub fn decode_wav(bytes: &[u8]) -> Result<DecodedAudio, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return err("not a RIFF/WAVE stream");
    }
    let mut pos = 12usize;
    let mut format: u16 = 0;
    let mut channels: u16 = 0;
    let mut sample_rate: u32 = 0;
    let mut data: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        let body = &bytes[body_start..body_end];
        match id {
            b"fmt " => {
                if body.len() < 16 {
                    return err("fmt chunk too small");
                }
                format = u16::from_le_bytes(body[0..2].try_into().unwrap());
                channels = u16::from_le_bytes(body[2..4].try_into().unwrap());
                sample_rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                let bits = u16::from_le_bytes(body[14..16].try_into().unwrap());
                // WAVE_FORMAT_EXTENSIBLE: real format lives in the subformat GUID.
                if format == 0xFFFE {
                    if body.len() < 40 {
                        return err("extensible fmt too small");
                    }
                    format = u16::from_le_bytes(body[24..26].try_into().unwrap());
                }
                if bits != 16 && bits != 32 {
                    return err("unsupported bit depth");
                }
            }
            b"data" => data = Some(body),
            _ => {}
        }
        pos = body_start + size + (size & 1); // chunks are word-aligned
    }

    let Some(data) = data else {
        return err("no data chunk");
    };
    if channels == 0 || sample_rate == 0 {
        return err("missing fmt chunk");
    }

    let samples: Vec<f32> = match format {
        1 => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes(*c) as f32 / 32768.0)
            .collect(),
        3 => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect(),
        other => return Err(WavError(format!("unsupported format tag {other}"))),
    };
    Ok(DecodedAudio {
        samples,
        channels,
        sample_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_bytes(fmt: u16, bits: u16, channels: u16, rate: u32, frames: &[i16]) -> Vec<u8> {
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(b"RIFF");
        let data_size = frames.len() * 2;
        let riff_size = (36 + data_size) as u32;
        b.extend_from_slice(&riff_size.to_le_bytes());
        b.extend_from_slice(b"WAVE");
        b.extend_from_slice(b"fmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&fmt.to_le_bytes());
        b.extend_from_slice(&channels.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * channels as u32 * bits as u32 / 8).to_le_bytes());
        b.extend_from_slice(&(channels * bits / 8).to_le_bytes());
        b.extend_from_slice(&bits.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(data_size as u32).to_le_bytes());
        for f in frames {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b
    }

    #[test]
    fn decodes_pcm16_stereo() {
        let bytes = wav_bytes(1, 16, 2, 44100, &[0, 16384, -16384, 32767]);
        let audio = decode_wav(&bytes).unwrap();
        assert_eq!(audio.channels, 2);
        assert_eq!(audio.sample_rate, 44100);
        assert_eq!(audio.samples.len(), 4);
        assert!((audio.samples[1] - 0.5).abs() < 1e-3);
        assert!((audio.samples[2] + 0.5).abs() < 1e-3);
        assert!((audio.duration_secs() - 2.0 / 44100.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        assert!(decode_wav(b"not a wav at all").is_err());
        assert!(decode_wav(&[]).is_err());
        let mut b = wav_bytes(1, 16, 1, 44100, &[100]);
        b.truncate(20); // truncated mid-stream
        assert!(decode_wav(&b).is_err());
    }

    #[test]
    fn decodes_float_mono() {
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&44u32.to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&48000u32.to_le_bytes());
        b.extend_from_slice(&48000u32.to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&32u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&0.25f32.to_le_bytes());
        let audio = decode_wav(&b).unwrap();
        assert!((audio.samples[0] - 0.25).abs() < 1e-6);
    }
}

/// Test support: a minimal valid PCM16 stereo WAV used across modules.
#[cfg(test)]
pub(crate) mod tests_support {
    pub fn sample_wav() -> Vec<u8> {
        let frames: [i16; 4] = [0, 16384, -16384, 32767];
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&((36 + frames.len() * 2) as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&44100u32.to_le_bytes());
        b.extend_from_slice(&(44100u32 * 2 * 2).to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&((frames.len() * 2) as u32).to_le_bytes());
        for f in frames {
            b.extend_from_slice(&f.to_le_bytes());
        }
        b
    }
}
