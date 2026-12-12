use super::*;

impl Session {
    /// Player hit at the current playhead. Returns the judge for popups.
    pub fn tap(&mut self, don: bool) -> Option<Judge> {
        let audio_ms = self.now_ms();
        let kind = if don {
            InputKind::DonLeft
        } else {
            InputKind::KaLeft
        };
        let event = ReplayEvent::new(self.audio_frame_for_ms(audio_ms), kind);
        self.tap_at_ms_with_event(audio_ms, kind, Some(event))
    }

    /// Player hit at an audio-timeline timestamp rather than UI arrival time.
    pub fn tap_at_ms(&mut self, audio_ms: f64, don: bool) -> Option<Judge> {
        let kind = if don {
            InputKind::DonLeft
        } else {
            InputKind::KaLeft
        };
        self.tap_at_ms_with_event(audio_ms, kind, None)
    }

    /// Explicit-hand hit for the automated input verifier.
    pub fn tap_at_song_ms(&mut self, audio_ms: f64, kind: InputKind) -> Option<Judge> {
        self.tap_at_ms_with_event(audio_ms, kind, None)
    }

    pub fn input_schedule(&self) -> Vec<(f64, u8)> {
        self.engine.input_schedule()
    }

    /// Debug dump for the on-device dan-input verifier: slot, kind, song,
    /// value, status per exam row.
    pub fn dan_exam_info(&self) -> String {
        use tja_core::{DanExamStatus, DanExamType};
        let result = self.engine.result();
        result
            .dan_exam_results
            .iter()
            .map(|exam| {
                let kind = match exam.exam.kind {
                    DanExamType::Gauge => 0,
                    DanExamType::Score => 1,
                    DanExamType::Accuracy => 2,
                    DanExamType::PercentPerfect => 3,
                    DanExamType::Roll => 4,
                    DanExamType::Hit => 5,
                    DanExamType::Combo => 6,
                    DanExamType::JudgePerfect => 7,
                    DanExamType::JudgeGood => 8,
                    DanExamType::JudgeBad => 9,
                    DanExamType::JudgeAlib => 10,
                    DanExamType::JudgeMine => 11,
                };
                let status = match exam.status {
                    DanExamStatus::Failure => 0,
                    DanExamStatus::Success => 1,
                    DanExamStatus::BetterSuccess => 2,
                };
                format!(
                    "{}:{}:{}:{:.3}:{}",
                    exam.exam.slot, kind, exam.song_index, exam.value, status
                )
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    pub(super) fn tap_at_ms_with_event(
        &mut self,
        audio_ms: f64,
        kind: InputKind,
        replay_event: Option<ReplayEvent>,
    ) -> Option<Judge> {
        let (don, right_hand) = match kind {
            InputKind::DonLeft => (true, false),
            InputKind::DonRight => (true, true),
            InputKind::KaLeft => (false, false),
            InputKind::KaRight => (false, true),
            InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => {
                return None;
            }
        };
        if let Some(event) = replay_event {
            self.record_replay_event(event);
        }
        let judge = self.engine.tap_with_hand(audio_ms, don, right_hand);
        // Verification trace (debug builds only, through debug_log): the judgement with the signed offset and the
        // windows the engine used, so the practice speed and the opacity runs can be checked against the rule.
        if let Some(judged) = judge {
            let (w0, w1, w2) = self.engine.windows();
            crate::debug_log::log(
                "TjaJudge",
                &format!(
                    "kind={kind:?} audioMs={audio_ms:.3} offsetMs={:.3} rate={:.2} windows={w0:.3}/{w1:.3}/{w2:.3} justice={} judge={judged:?}",
                    self.engine.last_judge_offset_ms(),
                    self.training.rate,
                    self.engine.justice(),
                ),
            );
        }
        let pad = match kind {
            InputKind::DonLeft => 0,
            InputKind::DonRight => 1,
            InputKind::KaLeft => 2,
            InputKind::KaRight => 3,
            InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => {
                return None
            }
        };
        // Keep Mtaiko feedback anchored to the observed playhead. The event
        // timestamp can lead `now_ms` by the queued output latency, so using it
        // here postpones the visible flash until playback catches up. Judging
        // and hit-sound scheduling still use `audio_ms` unchanged.
        self.taiko_pad_visual_hit_ms[pad] = self.now_ms();
        self.start_lane_flash(if don { 0 } else { 1 });
        self.consume_judge_events();
        self.update_combo_animation(audio_ms);
        let now = self.now_ms();
        self.observe_finished(now);
        self.observe_score(now);
        // Mtaiko responds to every drum input, including an empty hit.
        self.last_hit_frame = self.frame_counter;
        // Mixer::output_frame is already the PCM write head. The next fill starts
        // after all frames currently queued to AudioTrack, so adding
        // buffered_frames here would count that queue a second time and make
        // the hit sound noticeably late. Schedule at the next unqueued frame.
        // Balloon completion replaces the final Don with the source pop sound.
        let special_sound_played = self.judge_events.iter().any(|event| {
            event.time_ms == audio_ms
                && (event.kind == tja_core::NoteType::Adlib && self.se_adlib.is_some()
                    || event.roll
                        && event.kind == tja_core::NoteType::RollClap
                        && self.se_clap.is_some()
                    || event.balloon_result == Some(true) && self.has_balloon_sound(event.kind))
        });
        if !special_sound_played {
            self.play_drum_sound(don, true);
        }
        self.snapshot_dirty = true;
        judge
    }

    pub(super) fn record_auto_taiko_pad(&mut self, don: bool) {
        // OpenTaiko AutoplayDoHit switches hands before dispatching each hit.
        self.auto_right_hand = !self.auto_right_hand;
        let pad = if don { 0 } else { 2 } + usize::from(self.auto_right_hand);
        self.taiko_pad_visual_hit_ms[pad] = self.now_ms();
    }

    pub(super) fn start_lane_flash(&mut self, index: usize) {
        self.lane_flash_hit_ms[index] = self.now_ms();
        self.lane_flash_terminal_seen[index] = false;
    }

    pub(super) fn play_drum_sound(&mut self, don: bool, immediate: bool) {
        let bank = if don {
            self.se_don.clone()
        } else {
            self.se_kat.clone()
        };
        if let Some(se) = bank {
            if immediate && self.external_drums && self.drum_requests.len() < 64 {
                self.drum_requests
                    .push((don, self.se_volume, self.drum_input_ns));
                self.se_triggers = self.se_triggers.saturating_add(1);
                return;
            }
            self.play_se(se);
        }
    }

    /// The platform plays predecoded drum samples outside the BGM write queue.
    /// Special replacement sounds still pass through the ordinary judge path.
    pub fn set_external_drums(&mut self, enabled: bool) {
        self.external_drums = enabled;
    }

    pub fn drum_samples(&self) -> Option<[Arc<DecodedAudio>; 2]> {
        Some([self.se_don.clone()?, self.se_kat.clone()?])
    }

    pub fn drain_drum_requests(&mut self, out: &mut [f32]) -> usize {
        let count = self.drum_requests.len().min(out.len() / 4);
        for (dest, &(don, gain, input_ns)) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.drum_requests.iter())
            .take(count)
        {
            dest.copy_from_slice(&[
                if don { 0.0 } else { 1.0 },
                gain,
                (input_ns / 1_000_000_000) as f32,
                (input_ns % 1_000_000_000) as f32,
            ]);
        }
        self.drum_requests.drain(..count);
        count
    }

    pub fn fallback_drum(&mut self, don: bool, gain: f32) {
        let sound = if don { &self.se_don } else { &self.se_kat };
        if let Some(sound) = sound {
            self.mixer.play_se(sound.clone(), gain, 0);
        }
    }

    pub(super) fn play_se(&mut self, sound: Arc<DecodedAudio>) {
        self.mixer.play_se(sound, self.se_volume, 0);
        self.se_triggers = self.se_triggers.saturating_add(1);
    }

    /// `Dan_Cert`'s own sounds: the first song's curtain, each next song's
    /// curtain at its `#NEXTSONG`, and the warning when an exam fails.
    pub(super) fn play_dan_sounds(&mut self) {
        for sound in self.engine.drain_dan_sounds() {
            let bank = match sound {
                tja_core::DanSound::Section => &self.se_dan_section,
                tja_core::DanSound::SectionFirst => &self.se_dan_section_first,
                tja_core::DanSound::Failed => &self.se_dan_failed,
            };
            if let Some(sound) = bank.clone() {
                self.play_se(sound);
            }
        }
    }

    pub(super) fn has_balloon_sound(&self, kind: tja_core::NoteType) -> bool {
        if kind == tja_core::NoteType::Kusudama {
            self.se_kusudama.is_some()
        } else {
            self.se_balloon.is_some()
        }
    }

    pub(super) fn enqueue_judge_popup(&mut self, row: usize, time_ms: f64) {
        self.judge_anim = Some((row, time_ms));
        self.judge_queue
            .retain(|(_, start)| time_ms - *start < 410.0);
        self.judge_queue.push((row, time_ms));
    }

    pub(super) fn consume_judge_events(&mut self) {
        self.engine.drain_judge_events(&mut self.judge_events);
        // the 1P character's cues, in the order the play raised them (CStagePlayScreenCommon.cs cues; see CharaCue)
        self.engine.drain_chara_cues(&mut self.chara_cues);
        if let Some(skin) = self.skin.as_mut() {
            skin.apply_chara_cues(&self.chara_cues);
        }
        for index in 0..self.judge_events.len() {
            let event = self.judge_events[index];
            if !self.auto_play
                && !event.roll
                && event.judge.is_some()
                && self
                    .skin
                    .as_ref()
                    .and_then(|skin| skin.runner_parameters())
                    .is_some()
                && self.runners.len() < 128
            {
                self.runners.push(RunnerFlight {
                    start: event.time_ms,
                    ticks: 0,
                    draw: tja_render::RunnerDraw {
                        x: 0.,
                        elapsed_ms: 0.,
                        miss: event.judge == Some(Judge::Bad),
                        seed: event.note_id,
                    },
                });
            }
            if self.voice_enabled
                && !event.roll
                && matches!(event.judge, Some(Judge::Perfect | Judge::Good))
            {
                if let Some(voice) = self.combo_voices.get(&event.combo).cloned() {
                    self.play_se(voice);
                    self.combo_voice_triggers = self.combo_voice_triggers.saturating_add(1);
                }
            }
            if event.kind == NoteType::Mine
                || (event.kind == NoteType::FuseRoll && event.balloon_result == Some(false))
                || (!event.roll && event.judge == Some(Judge::Bad))
            {
                self.character_misses = self.character_misses.saturating_add(1);
            } else if !event.roll
                && event.kind != NoteType::Adlib
                && matches!(event.judge, Some(Judge::Perfect | Judge::Good))
            {
                self.character_misses = 0;
            }
            if event.kind == tja_core::NoteType::Adlib {
                self.enqueue_judge_popup(3, event.time_ms);
                if let Some(sound) = self.se_adlib.clone() {
                    self.play_se(sound);
                }
                if self.auto_play {
                    self.record_auto_taiko_pad(true);
                    self.start_lane_flash(if event.input_don { 0 } else { 1 });
                }
                self.start_lane_flash(2);
                self.last_hit_frame = self.frame_counter;
                continue;
            }
            // A balloon replaces the previous regular-roll HUD permanently.
            // Clear on judgement delivery, not just while rendering a balloon:
            // a whole balloon can begin and pop between two display frames.
            if event.kind.is_balloon() {
                self.roll_hud_event = None;
                // Own the pose from the first hit through the terminal event.
                // The visual clock can cross the tail before guarded judging,
                // or an input can advance judging ahead of that clock. Neither
                // changes a character back to Normal between these events.
                if event.roll && event.balloon_result.is_none() {
                    self.balloon_actor_event = Some((event.kind, 0, event.time_ms));
                }
            }
            if event.kind == tja_core::NoteType::Mine
                || (event.kind == tja_core::NoteType::FuseRoll
                    && event.balloon_result == Some(false))
            {
                self.enqueue_judge_popup(4, event.time_ms);
                if let Some(sound) = self.se_bomb.clone() {
                    self.play_se(sound);
                }
            }
            if let Some(popped) = event.balloon_result {
                // Failure is committed after pending input delivery. Start its
                // one-shot when committed so its initial frames are not skipped.
                let actor_start = if !popped && event.kind != tja_core::NoteType::Kusudama {
                    self.now_ms().max(event.time_ms)
                } else {
                    event.time_ms
                };
                // ProcessRollEnd only starts Balloon_Miss after a struck balloon.
                if popped || event.roll_hits > 0 || event.kind == tja_core::NoteType::Kusudama {
                    self.balloon_actor_event =
                        Some((event.kind, if popped { 1 } else { 2 }, actor_start));
                }
                if event.kind == tja_core::NoteType::Kusudama {
                    if let Some(&start_time_ms) = self.kusudama_starts.get(&event.note_id) {
                        self.kusudama_result = Some(tja_render::KusudamaDraw {
                            note_id: event.note_id,
                            start_time_ms,
                            now_ms: event.time_ms,
                            outcome: Some((popped, event.time_ms)),
                        });
                    }
                }
                let sound = match (event.kind, popped) {
                    (tja_core::NoteType::Kusudama, true) => self.se_kusudama.clone(),
                    (tja_core::NoteType::Kusudama, false) => self.se_kusudama_miss.clone(),
                    (_, true) => self.se_balloon.clone(),
                    _ => None,
                };
                if let Some(sound) = sound {
                    self.play_se(sound);
                }
            }
            if event.roll && event.kind == tja_core::NoteType::RollClap {
                if let Some(sound) = self.se_clap.clone() {
                    self.play_se(sound);
                }
            }
            if event.roll && !event.kind.is_balloon() {
                if let Some(skin) = self.skin.as_mut() {
                    skin.start_roll_character(event.time_ms);
                }
                let first = match self.roll_hud_event {
                    Some((id, _, start, _)) if id == event.note_id => {
                        if event.time_ms - start >= 240.0 {
                            event.time_ms - 200.0
                        } else {
                            start
                        }
                    }
                    _ => event.time_ms,
                };
                self.roll_hud_event = Some((event.note_id, event.roll_hits, first, event.time_ms));
            }
            if let Some(judge) = event.judge {
                if !event.roll
                    && event.kind != tja_core::NoteType::Mine
                    && matches!(judge, Judge::Perfect | Judge::Good)
                {
                    self.start_lane_flash(2);
                }
                if !event.roll && matches!(judge, Judge::Perfect | Judge::Good) {
                    self.combo_animation.note_hit(event.time_ms);
                    if event.combo == 50 || event.combo > 0 && event.combo % 100 == 0 {
                        self.combo_balloon = Some((event.combo, event.time_ms));
                    }
                }
                let row = match event.kind {
                    tja_core::NoteType::Mine => 4,
                    tja_core::NoteType::Adlib => 3,
                    _ => match judge {
                        Judge::Perfect => 0,
                        Judge::Good => 1,
                        Judge::Bad => 2,
                    },
                };
                if !event.missed {
                    self.enqueue_judge_popup(row, event.time_ms);
                }
                if matches!(judge, Judge::Perfect | Judge::Good) && self.hit_impacts.len() < 12 {
                    self.hit_impacts.push(HitImpact {
                        time_ms: event.time_ms,
                        good: judge == Judge::Good,
                        big: event.kind.big() && event.big_input,
                        small_final_seen: false,
                        big_final_seen: false,
                        face_final_seen: false,
                    });
                }
            }
            if !event.roll && !matches!(event.judge, Some(Judge::Perfect | Judge::Good)) {
                continue;
            }
            let special_roll =
                event.roll && event.kind == tja_core::NoteType::RollClap && self.se_clap.is_some();
            let special_balloon =
                event.balloon_result == Some(true) && self.has_balloon_sound(event.kind);
            if self.auto_play {
                self.start_lane_flash(if event.input_don { 0 } else { 1 });
                if !special_roll && !special_balloon {
                    // Autoplay follows the BGM PCM timeline; only live input
                    // bypasses its queued output frames.
                    self.play_drum_sound(event.input_don, false);
                }
                self.record_auto_taiko_pad(event.input_don);
            }
            self.last_hit_frame = self.frame_counter;
            // Kusudama has its own screen effect; ordinary balloon/fuse pops
            // alone send the big Don and firework to Soul.
            if event.kind == tja_core::NoteType::Kusudama
                || matches!(
                    event.kind,
                    tja_core::NoteType::Adlib | tja_core::NoteType::Mine
                )
                || (event.kind.is_balloon() && event.balloon_result != Some(true))
            {
                continue;
            }
            let column = if event.balloon_result == Some(true) {
                3
            } else if event.roll {
                if event.input_don {
                    if event.kind.big() {
                        3
                    } else {
                        1
                    }
                } else if event.kind.big() {
                    4
                } else {
                    2
                }
            } else {
                tja_skin::note_column(event.kind)
            };
            let hit = FlyingHit {
                time_ms: event.time_ms,
                column,
                fireworks: event.balloon_result == Some(true)
                    || (!event.roll && event.kind.big() && event.big_input),
            };
            if self.flying_hits.len() < 128 {
                self.flying_hits.push(hit);
            } else {
                let mut oldest = 0;
                for index in 1..self.flying_hits.len() {
                    if self.flying_hits[index].time_ms < self.flying_hits[oldest].time_ms {
                        oldest = index;
                    }
                }
                self.flying_hits[oldest] = hit;
            }
            self.last_hit_frame = self.frame_counter;
        }
    }

    /// Convert a timestamped drum event into the deterministic audio time
    /// used by `GameEngine`. Navigation events are intentionally ignored here.
    pub fn input_event(&mut self, event: InputEvent, timeline: AudioTimeline) -> Option<Judge> {
        if !matches!(
            event.kind,
            InputKind::DonLeft | InputKind::DonRight | InputKind::KaLeft | InputKind::KaRight
        ) {
            return None;
        }
        let frame = timeline.frame_for(event);
        let audio_ms = self.audio_ms_at_frame(frame, timeline.sample_rate());
        // Replay frames are song-relative, not AudioTrack-relative: device
        // lead-in silence can differ between the recording and playback.
        let replay_frame = self.audio_frame_for_ms(audio_ms);
        self.tap_at_ms_with_event(
            audio_ms,
            event.kind,
            Some(ReplayEvent::new(replay_frame, event.kind)),
        )
    }

    /// Anchor OS monotonic input time to the current played audio frame once,
    /// then reuse that anchor for later events from the same platform clock.
    pub fn input_event_at(&mut self, event: InputEvent) -> Option<Judge> {
        if !matches!(
            event.kind,
            InputKind::DonLeft | InputKind::DonRight | InputKind::KaLeft | InputKind::KaRight
        ) {
            return None;
        }
        let timeline = match self.input_timeline {
            Some(timeline) => timeline,
            None => {
                let timeline = AudioTimeline::new(
                    event.timestamp,
                    self.clock.played_frames() as i64,
                    self.clock.sample_rate(),
                )
                .expect("AudioClock always has a non-zero sample rate");
                self.input_timeline = Some(timeline);
                timeline
            }
        };
        self.input_event(event, timeline)
    }

    pub fn input_event_at_millis(&mut self, kind: InputKind, timestamp_ms: u64) -> Option<Judge> {
        self.input_event_at(InputEvent::new(kind, Timestamp::from_millis(timestamp_ms)))
    }

    /// Map an OS event to the exact audio frame sampled from AudioTrack near
    /// dispatch time. This avoids anchoring the first input timestamp to a
    /// playback head sampled several milliseconds later by a render/audio
    /// callback.
    pub fn input_event_at_nanos_with_audio_head(
        &mut self,
        kind: InputKind,
        event_time_nanos: u64,
        sampled_at_nanos: u64,
        played_frame: u64,
    ) -> Option<Judge> {
        self.input_received = self.input_received.saturating_add(1);
        self.max_input_age_ms = self
            .max_input_age_ms
            .max(sampled_at_nanos.saturating_sub(event_time_nanos) as f64 / 1_000_000.0);
        let timeline = AudioTimeline::new(
            Timestamp::from_nanos(sampled_at_nanos),
            played_frame.min(i64::MAX as u64) as i64,
            self.clock.sample_rate(),
        )
        .ok()?;
        let event = InputEvent::new(kind, Timestamp::from_nanos(event_time_nanos));
        self.drum_input_ns = sampled_at_nanos;
        let judge = self.input_event(event, timeline);
        self.drum_input_ns = 0;
        judge
    }

    pub fn reset_input_timeline(&mut self) {
        self.input_timeline = None;
        self.snapshot_dirty = true;
    }

    pub(super) fn audio_ms_at_frame(&self, frame: i64, sample_rate: u32) -> f64 {
        let current_frame = self.clock.played_frames() as i64;
        let delta_frames = frame.saturating_sub(current_frame);
        self.now_ms() + delta_frames as f64 * 1000.0 * self.training.rate / sample_rate as f64
    }

    pub(super) fn apply_replay_until(&mut self, audio_ms: f64) {
        let Some((replay, mut next)) = self.replay_playback.take() else {
            return;
        };
        while let Some(event) = replay.events().get(next).copied() {
            let event_ms = event.audio_frame as f64 * 1000.0 / self.clock.sample_rate() as f64;
            if event_ms > audio_ms {
                break;
            }
            let don = match event.kind {
                InputKind::DonLeft | InputKind::DonRight => Some(true),
                InputKind::KaLeft | InputKind::KaRight => Some(false),
                InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => None,
            };
            if let Some(don) = don {
                self.tap_at_ms(event_ms, don);
            }
            next += 1;
        }
        if next < replay.events().len() {
            self.replay_playback = Some((replay, next));
        }
    }
}
