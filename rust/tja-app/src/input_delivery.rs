//! Ordered messages from Android's input/animation phase to the audio owner.
//! A dispatch boundary may never overtake a tap from the same UI iteration.
use crate::Session;
use tja_input::InputKind;

#[derive(Clone, Copy)]
pub(crate) enum InputDelivery {
    Tap {
        kind: InputKind,
        event_ns: u64,
        sampled_ns: u64,
        played_frames: u64,
    },
    Dispatched {
        through_ns: u64,
        sampled_ns: u64,
        played_frames: u64,
    },
    DrumFallback {
        don: bool,
        gain: f32,
    },
}

impl InputDelivery {
    pub(crate) fn apply(self, session: &mut Session) {
        match self {
            Self::DrumFallback { don, gain } => session.fallback_drum(don, gain),
            Self::Tap {
                kind,
                event_ns,
                sampled_ns,
                played_frames,
            } => {
                session.input_event_at_nanos_with_audio_head(
                    kind,
                    event_ns,
                    sampled_ns,
                    played_frames,
                );
            }
            Self::Dispatched {
                through_ns,
                sampled_ns,
                played_frames,
            } => {
                session.confirm_input_dispatch(through_ns, sampled_ns, played_frames);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tja_audio::DecodedAudio;
    use tja_core::Judge;

    fn session() -> Session {
        Session::new(
            "BPM:120\nCOURSE:Oni\n#START\n#DELAY 1\n1,\n#END\n",
            "",
            Some(DecodedAudio {
                sample_rate: 48_000,
                channels: 2,
                samples: vec![0.0; 48_000 * 8],
            }),
            None,
            None,
            0.0,
        )
        .unwrap()
    }

    #[test]
    fn stalled_ui_cannot_expire_an_on_time_hit_and_audio_keeps_advancing() {
        for delay_ms in [20_u64, 100, 500, 2000] {
            let mut s = session();
            s.guard_input_dispatch();
            InputDelivery::Dispatched {
                through_ns: 900_000_000,
                sampled_ns: 900_000_000,
                played_frames: 43_200,
            }
            .apply(&mut s);
            s.report_played((1000 + delay_ms) * 48);
            assert_eq!(s.now_ms(), (1000 + delay_ms) as f64);
            assert_eq!(
                s.result().bad,
                0,
                "premature miss during {delay_ms} ms dispatch stall"
            );
            InputDelivery::Tap {
                kind: InputKind::DonLeft,
                event_ns: 1_000_000_000,
                sampled_ns: (1000 + delay_ms) * 1_000_000,
                played_frames: (1000 + delay_ms) * 48,
            }
            .apply(&mut s);
            InputDelivery::Dispatched {
                through_ns: (1000 + delay_ms) * 1_000_000,
                sampled_ns: (1000 + delay_ms) * 1_000_000,
                played_frames: (1000 + delay_ms) * 48,
            }
            .apply(&mut s);
            s.report_played((1001 + delay_ms) * 48);
            assert_eq!(s.result().perfect, 1);
            assert_eq!(s.result().bad, 0);
        }
    }

    #[test]
    fn input_phase_boundary_cannot_expire_an_event_still_in_android_delivery() {
        // A Choreographer animation callback proves the UI input phase ran;
        // it does not prove Android has delivered every older device event.
        for (event_ms, received_ms, expected) in [
            (1000_u64, 1190_u64, Judge::Perfect),
            (1070, 1170, Judge::Good),
        ] {
            let mut s = session();
            s.guard_input_dispatch();
            s.confirm_input_dispatch(
                received_ms * 1_000_000,
                received_ms * 1_000_000,
                received_ms * 48,
            );
            s.report_played(received_ms * 48);
            assert_eq!(
                s.result().bad,
                0,
                "older hardware event is still deliverable"
            );
            assert_eq!(
                s.input_event_at_nanos_with_audio_head(
                    InputKind::DonLeft,
                    event_ms * 1_000_000,
                    received_ms * 1_000_000,
                    received_ms * 48
                ),
                Some(expected)
            );
            assert_eq!(s.result().bad, 0);
        }
    }

    #[test]
    fn genuinely_late_hits_still_miss_without_widening_windows() {
        let mut s = session();
        s.guard_input_dispatch();
        s.report_played(72_000);
        assert_eq!(
            s.input_event_at_nanos_with_audio_head(
                InputKind::DonLeft,
                1_500_000_000,
                1_500_000_000,
                72_000
            ),
            None
        );
        assert_eq!(s.result().bad, 1);
        assert_eq!(s.result().perfect, 0);
    }

    #[test]
    fn missing_hits_expire_when_dispatch_catches_up() {
        let mut s = session();
        s.guard_input_dispatch();
        s.report_played(72_000);
        assert_eq!(s.result().bad, 0);
        s.confirm_input_dispatch(1_500_000_000, 1_500_000_000, 72_000);
        s.report_played(72_240);
        assert_eq!(s.result().bad, 1);
    }

    #[test]
    fn host_path_retains_existing_judgement_and_reset_does_not_drop_guard() {
        let mut host = session();
        host.report_played(72_000);
        assert_eq!(host.result().bad, 1);
        let mut live = session();
        live.guard_input_dispatch();
        live.reset_input_timeline();
        live.report_played(72_000);
        assert_eq!(live.result().bad, 0);
        assert_eq!(
            live.input_event_at_nanos_with_audio_head(
                InputKind::DonLeft,
                1_000_000_000,
                1_500_000_000,
                72_000
            ),
            Some(Judge::Perfect)
        );
    }
}
