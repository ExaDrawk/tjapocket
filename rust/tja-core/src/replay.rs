//! Deterministic replay storage bound to the chart bytes that produced it.

use tja_input::InputKind;

const MAGIC: &[u8; 4] = b"TJRP";
const VERSION: u8 = 1;
const EVENT_BYTES: usize = 9;

/// Stable, content-derived identity for a chart file.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ChartFingerprint(u64);

impl ChartFingerprint {
    /// FNV-1a over the exact chart bytes. Callers should pass the source file
    /// bytes, so whitespace/encoding changes cannot silently reuse a replay.
    pub fn from_chart_bytes(bytes: &[u8]) -> Self {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in bytes {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self(hash)
    }

    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// One replay action at an audio-clock frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplayEvent {
    pub audio_frame: i64,
    pub kind: InputKind,
}

impl ReplayEvent {
    pub const fn new(audio_frame: i64, kind: InputKind) -> Self {
        Self { audio_frame, kind }
    }
}

/// Replay stream that can only be applied to its matching chart fingerprint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Replay {
    fingerprint: ChartFingerprint,
    events: Vec<ReplayEvent>,
}

impl Replay {
    pub fn new(fingerprint: ChartFingerprint) -> Self {
        Self {
            fingerprint,
            events: Vec::new(),
        }
    }

    pub const fn fingerprint(&self) -> ChartFingerprint {
        self.fingerprint
    }

    pub fn events(&self) -> &[ReplayEvent] {
        &self.events
    }

    pub fn push(&mut self, event: ReplayEvent) {
        self.events.push(event);
    }

    pub fn matches_chart(&self, fingerprint: ChartFingerprint) -> bool {
        self.fingerprint == fingerprint
    }

    /// Compact versioned format: magic, version, fingerprint, count, then
    /// little-endian audio frame + one-byte input kind for each event.
    pub fn encode(&self) -> Result<Vec<u8>, ReplayError> {
        let count = u32::try_from(self.events.len()).map_err(|_| ReplayError::TooManyEvents)?;
        let mut bytes = Vec::with_capacity(17 + self.events.len() * EVENT_BYTES);
        bytes.extend_from_slice(MAGIC);
        bytes.push(VERSION);
        bytes.extend_from_slice(&self.fingerprint.0.to_le_bytes());
        bytes.extend_from_slice(&count.to_le_bytes());
        for event in &self.events {
            bytes.extend_from_slice(&event.audio_frame.to_le_bytes());
            bytes.push(input_kind_code(event.kind));
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, ReplayError> {
        if bytes.len() < 17 || &bytes[..4] != MAGIC {
            return Err(ReplayError::InvalidHeader);
        }
        if bytes[4] != VERSION {
            return Err(ReplayError::UnsupportedVersion(bytes[4]));
        }
        let fingerprint = ChartFingerprint(u64::from_le_bytes(
            bytes[5..13]
                .try_into()
                .map_err(|_| ReplayError::InvalidLength)?,
        ));
        let count = u32::from_le_bytes(
            bytes[13..17]
                .try_into()
                .map_err(|_| ReplayError::InvalidLength)?,
        ) as usize;
        let payload_len = count
            .checked_mul(EVENT_BYTES)
            .ok_or(ReplayError::TooManyEvents)?;
        let expected_len = 17usize
            .checked_add(payload_len)
            .ok_or(ReplayError::TooManyEvents)?;
        if bytes.len() != expected_len {
            return Err(ReplayError::InvalidLength);
        }
        let mut events = Vec::with_capacity(count);
        for chunk in bytes[17..].as_chunks::<EVENT_BYTES>().0 {
            let audio_frame = i64::from_le_bytes(
                chunk[..8]
                    .try_into()
                    .map_err(|_| ReplayError::InvalidLength)?,
            );
            let kind = input_kind_from_code(chunk[8]).ok_or(ReplayError::UnknownInput(chunk[8]))?;
            events.push(ReplayEvent { audio_frame, kind });
        }
        Ok(Self {
            fingerprint,
            events,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayError {
    InvalidHeader,
    InvalidLength,
    UnsupportedVersion(u8),
    UnknownInput(u8),
    TooManyEvents,
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHeader => f.write_str("invalid replay header"),
            Self::InvalidLength => f.write_str("invalid replay length"),
            Self::UnsupportedVersion(version) => write!(f, "unsupported replay version {version}"),
            Self::UnknownInput(code) => write!(f, "unknown replay input code {code}"),
            Self::TooManyEvents => f.write_str("replay contains too many events"),
        }
    }
}

impl std::error::Error for ReplayError {}

fn input_kind_code(kind: InputKind) -> u8 {
    match kind {
        InputKind::DonLeft => 0,
        InputKind::DonRight => 1,
        InputKind::KaLeft => 2,
        InputKind::KaRight => 3,
        InputKind::Decide => 4,
        InputKind::Back => 5,
        InputKind::Pause => 6,
        InputKind::Option => 7,
    }
}

fn input_kind_from_code(code: u8) -> Option<InputKind> {
    Some(match code {
        0 => InputKind::DonLeft,
        1 => InputKind::DonRight,
        2 => InputKind::KaLeft,
        3 => InputKind::KaRight,
        4 => InputKind::Decide,
        5 => InputKind::Back,
        6 => InputKind::Pause,
        7 => InputKind::Option,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_changes_when_chart_bytes_change() {
        assert_ne!(
            ChartFingerprint::from_chart_bytes(b"#START\n1\n"),
            ChartFingerprint::from_chart_bytes(b"#START\n2\n")
        );
    }

    #[test]
    fn replay_round_trips_and_rejects_other_chart() {
        let chart = ChartFingerprint::from_chart_bytes(b"chart-a");
        let mut replay = Replay::new(chart);
        replay.push(ReplayEvent::new(48_000, InputKind::DonLeft));
        replay.push(ReplayEvent::new(72_000, InputKind::KaRight));

        let encoded = replay.encode().unwrap();
        let decoded = Replay::decode(&encoded).unwrap();
        assert_eq!(decoded, replay);
        assert!(decoded.matches_chart(chart));
        assert!(!decoded.matches_chart(ChartFingerprint::from_chart_bytes(b"chart-b")));
    }

    #[test]
    fn malformed_input_code_is_rejected() {
        let chart = ChartFingerprint::from_chart_bytes(b"chart");
        let mut bytes = Replay::new(chart).encode().unwrap();
        bytes.extend_from_slice(&0i64.to_le_bytes());
        bytes.push(99);
        bytes[13..17].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(Replay::decode(&bytes), Err(ReplayError::UnknownInput(99)));
    }
}
