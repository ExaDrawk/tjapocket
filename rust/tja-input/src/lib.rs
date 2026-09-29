//! Platform-neutral, timestamped input events.
//!
//! Android/iOS shells translate their native event timestamps into
//! [`Timestamp`] before handing events to the game. The core can then anchor
//! those timestamps to the audio clock without depending on a UI thread.

/// Monotonic OS input time represented in nanoseconds.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Timestamp(u64);

impl Timestamp {
    pub const fn from_nanos(nanos: u64) -> Self {
        Self(nanos)
    }

    pub const fn from_micros(micros: u64) -> Self {
        Self(micros.saturating_mul(1_000))
    }

    pub const fn from_millis(millis: u64) -> Self {
        Self(millis.saturating_mul(1_000_000))
    }

    pub const fn as_nanos(self) -> u64 {
        self.0
    }
}

/// Input actions understood by the game shell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputKind {
    DonLeft,
    DonRight,
    KaLeft,
    KaRight,
    Decide,
    Back,
    Pause,
    Option,
}

/// An input action with its original monotonic OS timestamp.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputEvent {
    pub kind: InputKind,
    pub timestamp: Timestamp,
}

impl InputEvent {
    pub const fn new(kind: InputKind, timestamp: Timestamp) -> Self {
        Self { kind, timestamp }
    }
}

/// Error returned when an audio timeline cannot be constructed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimelineError {
    InvalidSampleRate,
}

impl std::fmt::Display for TimelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSampleRate => f.write_str("audio sample rate must be non-zero"),
        }
    }
}

impl std::error::Error for TimelineError {}

/// Converts monotonic input timestamps into the audio clock's frame domain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioTimeline {
    input_anchor: Timestamp,
    audio_anchor_frame: i64,
    sample_rate: u32,
}

impl AudioTimeline {
    pub fn new(
        input_anchor: Timestamp,
        audio_anchor_frame: i64,
        sample_rate: u32,
    ) -> Result<Self, TimelineError> {
        if sample_rate == 0 {
            return Err(TimelineError::InvalidSampleRate);
        }
        Ok(Self {
            input_anchor,
            audio_anchor_frame,
            sample_rate,
        })
    }

    pub const fn sample_rate(self) -> u32 {
        self.sample_rate
    }

    /// Convert an input event time to the nearest audio frame.
    pub fn frame_at(self, timestamp: Timestamp) -> i64 {
        let delta_nanos = timestamp.0 as i128 - self.input_anchor.0 as i128;
        let frame_delta = delta_nanos * self.sample_rate as i128;
        let rounded_delta = round_div(frame_delta, 1_000_000_000);
        self.audio_anchor_frame
            .saturating_add(rounded_delta.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
    }

    pub fn frame_for(self, event: InputEvent) -> i64 {
        self.frame_at(event.timestamp)
    }
}

fn round_div(numerator: i128, denominator: i128) -> i128 {
    debug_assert!(denominator > 0);
    if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        -((-numerator + denominator / 2) / denominator)
    }
}

/// Small timestamp-ordered buffer for events arriving from a platform shell.
#[derive(Clone, Debug, Default)]
pub struct InputQueue {
    events: Vec<InputEvent>,
}

impl InputQueue {
    pub fn push(&mut self, event: InputEvent) {
        self.events.push(event);
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Remove events at or before `timestamp`, ordered by their OS time.
    pub fn drain_through(&mut self, timestamp: Timestamp) -> Vec<InputEvent> {
        self.events.sort_by_key(|event| event.timestamp);
        let split = self
            .events
            .partition_point(|event| event.timestamp <= timestamp);
        self.events.drain(..split).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_constructors_preserve_monotonic_units() {
        assert_eq!(Timestamp::from_micros(12).as_nanos(), 12_000);
        assert_eq!(Timestamp::from_millis(34).as_nanos(), 34_000_000);
    }

    #[test]
    fn audio_timeline_maps_input_time_to_nearest_frame() {
        let timeline = AudioTimeline::new(Timestamp::from_millis(1_000), 48_000, 48_000).unwrap();
        assert_eq!(timeline.frame_at(Timestamp::from_millis(1_010)), 48_480);
        assert_eq!(
            timeline.frame_for(InputEvent::new(
                InputKind::KaLeft,
                Timestamp::from_millis(990),
            )),
            47_520
        );
    }

    #[test]
    fn zero_sample_rate_is_rejected() {
        assert_eq!(
            AudioTimeline::new(Timestamp::default(), 0, 0),
            Err(TimelineError::InvalidSampleRate)
        );
    }

    #[test]
    fn queue_orders_late_events_without_using_arrival_order() {
        let mut queue = InputQueue::default();
        queue.push(InputEvent::new(
            InputKind::DonLeft,
            Timestamp::from_millis(30),
        ));
        queue.push(InputEvent::new(
            InputKind::KaRight,
            Timestamp::from_millis(10),
        ));
        queue.push(InputEvent::new(
            InputKind::DonRight,
            Timestamp::from_millis(20),
        ));

        let ready = queue.drain_through(Timestamp::from_millis(20));
        assert_eq!(ready.len(), 2);
        assert_eq!(ready[0].kind, InputKind::KaRight);
        assert_eq!(ready[1].kind, InputKind::DonRight);
        assert_eq!(queue.len(), 1);
    }
}
