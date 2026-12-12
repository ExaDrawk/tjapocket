//! Unified audio decoder entry: WAV (own decoder) + OGG/Vorbis, MP3, FLAC and
//! AAC/M4A via symphonia. Everything converts to interleaved f32 at the source rate —
//! resampling is a later, measured addition (TJA audio is typically 44.1/48k,
//! matching device output).

use crate::wav::{decode_wav, DecodedAudio, WavError};
use std::borrow::Cow;

pub fn decode_audio(bytes: &[u8]) -> Result<DecodedAudio, WavError> {
    decode(Cow::Borrowed(bytes))
}

/// Decode bytes already owned by the caller without copying the compressed stream.
pub fn decode_owned_audio(bytes: Vec<u8>) -> Result<DecodedAudio, WavError> {
    decode(Cow::Owned(bytes))
}

fn decode(bytes: Cow<'_, [u8]>) -> Result<DecodedAudio, WavError> {
    if let Ok(audio) = decode_wav(&bytes) {
        return Ok(audio);
    }
    decode_symphonia(bytes.into_owned())
}

fn decode_symphonia(bytes: Vec<u8>) -> Result<DecodedAudio, WavError> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let mss = MediaSourceStream::new(
        Box::new(std::io::Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    let hint = Hint::new();
    let probed = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    );
    let mut probed = probed.map_err(|e| WavError(format!("probe: {e}")))?;

    // The first track a decoder exists for: an MP4 may carry a video track first, which
    // symphonia (audio only) cannot decode, so `codec != CODEC_TYPE_NULL` alone would pick it
    // and fail (the video's audio track is the one wanted, CVideoDecoder.OpenAudio).
    let (track_id, sample_rate, mut channels, codec_params) = {
        let mut chosen = None;
        for track in probed.format.tracks() {
            if track.codec_params.codec == CODEC_TYPE_NULL {
                continue;
            }
            if symphonia::default::get_codecs()
                .make(&track.codec_params, &DecoderOptions::default())
                .is_ok()
            {
                chosen = Some((
                    track.id,
                    track.codec_params.sample_rate,
                    track
                        .codec_params
                        .channels
                        .map(|c| c.count() as u16)
                        .unwrap_or(2),
                    track.codec_params.clone(),
                ));
                break;
            }
        }
        chosen.ok_or_else(|| WavError("no audio track".into()))?
    };
    let sample_rate = sample_rate.ok_or_else(|| WavError("unknown sample rate".into()))?;

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|e| WavError(format!("decoder: {e}")))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut packet_samples: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match probed.format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(symphonia::core::errors::Error::ResetRequired) => break,
            Err(e) => return Err(WavError(format!("packet: {e}"))),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                channels = spec.channels.count() as u16;
                let required = decoded.frames() * usize::from(channels);
                if packet_samples
                    .as_ref()
                    .is_none_or(|buf| buf.capacity() < required)
                {
                    packet_samples = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
                }
                let buf = packet_samples.as_mut().unwrap();
                buf.copy_interleaved_ref(decoded);
                samples.extend_from_slice(buf.samples());
            }
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(e) => return Err(WavError(format!("decode: {e}"))),
        }
    }

    if samples.is_empty() {
        return Err(WavError("empty stream".into()));
    }
    if channels == 0 {
        channels = 2;
    }
    Ok(DecodedAudio {
        samples,
        channels,
        sample_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_still_decodes_through_unified_entry() {
        let wav = crate::wav::tests_support::sample_wav();
        let audio = decode_audio(&wav).unwrap();
        assert_eq!(audio.sample_rate, 44100);
    }

    #[test]
    fn garbage_reports_error_without_panicking() {
        assert!(decode_audio(b"JUNKJUNKJUNK").is_err());
        assert!(decode_audio(&[]).is_err());
    }
}

#[cfg(test)]
mod local_probe {
    use super::*;

    /// Throwaway on-demand check against a real skin sound; skipped when the
    /// local asset is absent so CI never depends on it.
    #[test]
    fn decodes_real_ogg_when_present() {
        let path = "../../app/src/main/assets/open-taiko/Sounds/Taiko/dong.ogg";
        let Ok(bytes) = std::fs::read(path) else {
            println!("skip: no local ogg asset");
            return;
        };
        let audio = decode_audio(&bytes).expect("real ogg decodes");
        assert!([32000, 44100, 48000].contains(&audio.sample_rate));
        assert!(audio.duration_secs() > 0.05);
    }

    fn decode_env_asset(name: &str) {
        let Ok(path) = std::env::var(name) else {
            println!("skip: {name} is not set");
            return;
        };
        let bytes = std::fs::read(&path).unwrap_or_else(|error| {
            panic!("{name} {}: {error}", std::path::Path::new(&path).display())
        });
        let audio = decode_audio(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(audio.channels >= 1 && audio.channels <= 8);
        assert!(audio.sample_rate >= 8_000 && audio.sample_rate <= 192_000);
        assert!(audio.duration_secs() > 0.05);
    }

    #[test]
    fn decodes_real_mp3_when_requested() {
        decode_env_asset("TJA_AUDIO_PROBE_MP3");
    }

    #[test]
    fn decodes_real_m4a_when_requested() {
        decode_env_asset("TJA_AUDIO_PROBE_M4A");
    }

    #[test]
    fn decodes_real_flac_when_requested() {
        decode_env_asset("TJA_AUDIO_PROBE_FLAC");
    }
}
