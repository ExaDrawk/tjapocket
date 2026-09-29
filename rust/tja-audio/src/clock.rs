//! Audio master clock: frames ÷ sample rate = song time (PLAN #11).
//! No wall-clock reads and no MediaPlayer chasing; the platform backend
//! reports written/played frame counters and everything derives from them.

/// Tracks the audio timeline. `frames_written` counts PCM frames handed to
/// the device buffer, `frames_played` counts frames the device reports as
/// already rendered (playback head). Song time follows the played head so
/// notes are judged against what the listener actually hears.
#[derive(Debug, Clone)]
pub struct AudioClock {
    sample_rate: u32,
    frames_written: u64,
    frames_played: u64,
    /// Song-time offset of audio frame 0 (negative during lead-in).
    origin_song_time: f64,
}

impl AudioClock {
    pub fn new(sample_rate: u32) -> AudioClock {
        AudioClock {
            sample_rate: sample_rate.max(1),
            frames_written: 0,
            frames_played: 0,
            origin_song_time: 0.0,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Set the song time that corresponds to the first audio frame. A
    /// negative value gives the lead-in before the first BGM sample.
    pub fn reset(&mut self, origin_song_time: f64) {
        self.origin_song_time = origin_song_time;
        self.frames_written = 0;
        self.frames_played = 0;
    }

    /// Called by the producer after pushing `frames` frames downstream.
    pub fn note_written(&mut self, frames: u64) {
        self.frames_written += frames;
    }

    /// Called from the backend when the playback head advances.
    pub fn note_played(&mut self, played_frames_total: u64) {
        if played_frames_total > self.frames_played {
            self.frames_played = played_frames_total;
        }
    }

    /// Time of everything queued into the device (upper bound).
    pub fn song_time(&self) -> f64 {
        self.origin_song_time + self.frames_written as f64 / self.sample_rate as f64
    }

    /// Time of what the listener hears right now — the master clock.
    pub fn played_time(&self) -> f64 {
        self.origin_song_time + self.frames_played as f64 / self.sample_rate as f64
    }

    pub fn played_frames(&self) -> u64 {
        self.frames_played
    }

    pub fn written_frames(&self) -> u64 {
        self.frames_written
    }

    /// Buffered-but-not-yet-played frames (device latency in frames).
    pub fn buffered_frames(&self) -> u64 {
        self.frames_written.saturating_sub(self.frames_played)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn played_head_never_recedes() {
        let mut clock = AudioClock::new(44100);
        clock.note_played(1000);
        clock.note_played(500); // stale callback must not rewind the head
        assert!((clock.played_time() - 1000.0_f64 / 44100.0).abs() < 1e-9);
    }
}
