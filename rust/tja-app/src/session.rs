//! Gameplay session: engine + mixer + audio clock + slice renderer, bound
//! together behind a small state machine the platform shell drives.

use tja_audio::{AudioClock, DecodedAudio, Mixer};
use tja_core::{ChartFingerprint, GameEngine, GameSettings, Judge, NoteState, Replay, ReplayEvent};
use tja_input::{AudioTimeline, InputEvent, InputKind, Timestamp};
use tja_render::{draw_gameplay, draw_text, note_x, Frame, GameplayLayout, SceneState};

pub struct Session {
    engine: GameEngine,
    layout: GameplayLayout,
    mixer: Mixer,
    clock: AudioClock,
    se_don: Option<DecodedAudio>,
    se_kat: Option<DecodedAudio>,
    /// OpenTaiko skin sprites; circles are used when absent.
    skin: Option<tja_skin::GameSkin>,
    /// Result screen skin, loaded alongside the game skin.
    result_skin: Option<tja_skin::ResultSkin>,
    /// Load failure reason, surfaced through JNI diagnostics.
    skin_error: Option<String>,
    frame_counter: u32,
    last_hit_frame: u32,
    /// Judge popup currently animating (row, start render frame).
    judge_anim: Option<(usize, u32)>,
    /// Song-clock time at which the current GOGO lane reveal began.
    gogo_start_ms: Option<f64>,
    /// Frame at which the result screen first rendered (count-up animation).
    result_start_frame: Option<u32>,
    /// Set once the chart end check inside update() flips the engine.
    end_seen: bool,
    chart_fingerprint: ChartFingerprint,
    replay_recording: Option<Replay>,
    replay_playback: Option<(Replay, usize)>,
    input_timeline: Option<AudioTimeline>,
}

#[derive(Debug)]
pub struct CreateError(pub String);

impl Session {
    pub fn new(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
    ) -> Result<Session, CreateError> {
        Session::new_with_skin(chart_text, layout_ini, bgm, se_don, se_kat, lead_in_ms, None, false)
    }

    /// Same as [`Session::new`] with an optional OpenTaiko skin directory.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_skin(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
        skin_dir: Option<&std::path::Path>,
        auto_play: bool,
    ) -> Result<Session, CreateError> {
        let song = tja_core::parse_with(
            chart_text,
            tja_core::ParseOptions::new("session.tja"),
        )
        .map_err(|e| CreateError(format!("chart: {e}")))?;
        let chart_fingerprint = ChartFingerprint::from_chart_bytes(chart_text.as_bytes());
        let course = song
            .courses
            .last()
            .cloned()
            .ok_or_else(|| CreateError("no course".into()))?;
        let sample_rate = bgm.as_ref().map(|b| b.sample_rate).unwrap_or(48000);
        let bgm = bgm.unwrap_or(DecodedAudio {
            samples: Vec::new(),
            channels: 2,
            sample_rate,
        });
        let mut engine = GameEngine::new(
            course,
            GameSettings { auto_play, ..GameSettings::default() },
        );
        engine.start();

        let mut clock = AudioClock::new(sample_rate);
        clock.reset(-lead_in_ms / 1000.0);

        let mut skin_error: Option<String> = None;
        let skin = skin_dir.and_then(|dir| match tja_skin::GameSkin::load(dir) {
            Ok(s) => Some(s),
            Err(e) => {
                skin_error = Some(e);
                None
            }
        });
        let result_skin = skin_dir.and_then(|dir| match tja_skin::ResultSkin::load(dir) {
            Ok(s) => Some(s),
            Err(e) => {
                if skin_error.is_none() {
                    skin_error = Some(e);
                }
                None
            }
        });

        Ok(Session {
            engine,
            layout: GameplayLayout::from_ini(layout_ini),
            mixer: Mixer::new(bgm, 1.0),
            clock,
            se_don,
            se_kat,
            skin,
            result_skin,
            skin_error,
            frame_counter: 0,
            last_hit_frame: u32::MAX,
            judge_anim: None,
            gogo_start_ms: None,
            result_start_frame: None,
            end_seen: false,
            chart_fingerprint,
            replay_recording: None,
            replay_playback: None,
            input_timeline: None,
        })
    }

    /// Master clock: what the listener hears right now.
    pub fn now_ms(&self) -> f64 {
        self.clock.played_time() * 1000.0
    }

    pub fn report_played(&mut self, played_frames_total: u64) {
        self.clock.note_played(played_frames_total);
    }

    pub fn score(&self) -> i64 {
        self.engine.score()
    }

    pub fn combo(&self) -> i64 {
        self.engine.combo()
    }

    pub fn finished(&self) -> bool {
        self.engine.finished()
    }

    pub fn end_seen(&self) -> bool {
        self.end_seen
    }

    pub fn skin_loaded(&self) -> bool {
        self.skin.is_some()
    }

    pub fn skin_error(&self) -> Option<String> {
        self.skin_error.clone()
    }

    /// Final PlayResult for the result screen.
    pub fn result(&self) -> tja_core::PlayResultTja {
        self.engine.result()
    }

    pub fn chart_fingerprint(&self) -> ChartFingerprint {
        self.chart_fingerprint
    }

    pub fn start_replay_recording(&mut self) {
        self.replay_recording = Some(Replay::new(self.chart_fingerprint));
    }

    pub fn take_replay(&mut self) -> Option<Replay> {
        self.replay_recording.take()
    }

    /// Load a replay only when it was recorded against this exact chart text.
    pub fn load_replay(&mut self, replay: Replay) -> bool {
        if !replay.matches_chart(self.chart_fingerprint) {
            return false;
        }
        self.replay_playback = Some((replay, 0));
        true
    }

    fn audio_frame_for_ms(&self, audio_ms: f64) -> i64 {
        if !audio_ms.is_finite() {
            return 0;
        }
        let frames = audio_ms / 1000.0 * self.clock.sample_rate() as f64;
        frames.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64
    }

    fn record_replay_event(&mut self, event: ReplayEvent) {
        if let Some(replay) = &mut self.replay_recording {
            replay.push(event);
        }
    }

    /// Player hit at the current playhead. Returns the judge for popups.
    pub fn tap(&mut self, don: bool) -> Option<Judge> {
        let audio_ms = self.now_ms();
        let kind = if don {
            InputKind::DonLeft
        } else {
            InputKind::KaLeft
        };
        let event = ReplayEvent::new(self.audio_frame_for_ms(audio_ms), kind);
        self.tap_at_ms_with_event(audio_ms, don, Some(event))
    }

    /// Player hit at an audio-timeline timestamp rather than UI arrival time.
    pub fn tap_at_ms(&mut self, audio_ms: f64, don: bool) -> Option<Judge> {
        self.tap_at_ms_with_event(audio_ms, don, None)
    }

    fn tap_at_ms_with_event(
        &mut self,
        audio_ms: f64,
        don: bool,
        replay_event: Option<ReplayEvent>,
    ) -> Option<Judge> {
        if let Some(event) = replay_event {
            self.record_replay_event(event);
        }
        let judge = self.engine.tap(audio_ms, don);
        if let Some(j) = judge {
            let row = match j {
                Judge::Perfect => 0,
                Judge::Good => 1,
                Judge::Bad => 2,
            };
            self.judge_anim = Some((row, self.frame_counter));
        }
        if judge.is_some() || self.engine.active_roll(audio_ms).is_some() {
            self.last_hit_frame = self.frame_counter;
        }
        // Hit sound lands exactly at the playhead: offset by what is already
        // buffered inside the device pipeline.
        let bank = if don { self.se_don.clone() } else { self.se_kat.clone() };
        if let Some(se) = bank {
            let offset = self.clock.buffered_frames();
            self.mixer.play_se(se, 1.0, offset);
        }
        judge
    }

    /// Convert a timestamped drum event into the deterministic audio time
    /// used by `GameEngine`. Navigation events are intentionally ignored here.
    pub fn input_event(&mut self, event: InputEvent, timeline: AudioTimeline) -> Option<Judge> {
        let don = match event.kind {
            InputKind::DonLeft | InputKind::DonRight => true,
            InputKind::KaLeft | InputKind::KaRight => false,
            InputKind::Decide | InputKind::Back | InputKind::Pause | InputKind::Option => {
                return None;
            }
        };
        let frame = timeline.frame_for(event);
        let audio_ms = self.audio_ms_at_frame(frame, timeline.sample_rate());
        self.tap_at_ms_with_event(
            audio_ms,
            don,
            Some(ReplayEvent::new(frame, event.kind)),
        )
    }

    /// Anchor OS monotonic input time to the current played audio frame once,
    /// then reuse that anchor for later events from the same platform clock.
    pub fn input_event_at(&mut self, event: InputEvent) -> Option<Judge> {
        if !matches!(
            event.kind,
            InputKind::DonLeft
                | InputKind::DonRight
                | InputKind::KaLeft
                | InputKind::KaRight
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

    fn audio_ms_at_frame(&self, frame: i64, sample_rate: u32) -> f64 {
        let current_frame = self.clock.played_frames() as i64;
        let delta_frames = frame.saturating_sub(current_frame);
        self.now_ms() + delta_frames as f64 * 1000.0 / sample_rate as f64
    }

    fn apply_replay_until(&mut self, audio_ms: f64) {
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

    /// Mix the next `out.len()/2` stereo frames (i16). Called from the
    /// platform audio pump. Silence during the lead-in (negative song time).
    pub fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut f32buf = vec![0.0f32; out.len()];
        if self.clock.played_time() >= 0.0 {
            self.mixer.fill(&mut f32buf);
        }
        for (dst, src) in out.iter_mut().zip(f32buf.iter()) {
            *dst = (src.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        self.clock.note_written((out.len() / 2) as u64);
        0
    }

    /// Render one gameplay frame into an ARGB8888 buffer.
    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize) {
        let t = self.now_ms();
        self.apply_replay_until(t);
        self.engine.update(t);
        self.engine.dan_judge_tick();
        if self.engine.finished() {
            self.end_seen = true;
        }
        self.frame_counter = self.frame_counter.wrapping_add(1);
        if self.end_seen && self.result_start_frame.is_none() {
            self.result_start_frame = Some(self.frame_counter);
        }

        // Aspect-fit the 1920x1080 config space into the render buffer.
        let scale = (width as f32 / self.layout.resolution_x)
            .min(height as f32 / self.layout.resolution_y);
        let layout = self.layout.scaled(scale);
        let mut scene = SceneState::empty();
        let mut skin_notes: Vec<(tja_core::NoteType, f32, f32, f32, Option<i32>)> = Vec::new();
        let course = self.engine.course();
        for idx in self.engine.visible_note_indices(t - 1500.0, t + 6000.0) {
            let n = self.engine.note_at(idx);
            if self.engine.state_of(idx) != NoteState::Pending {
                continue;
            }
            let x = note_x(&layout, n.time_ms, t, n.bpm, n.scroll);
            let radius = if n.kind.big() { layout.big_note_radius } else { layout.note_radius };
            skin_notes.push((n.kind, x, layout.lane_y, radius, n.fixed_senote));
            scene.notes.push(tja_render::NoteDraw {
                x,
                y: layout.lane_y,
                radius,
                don: matches!(
                    n.kind,
                    tja_core::NoteType::Don
                        | tja_core::NoteType::DonBig
                        | tja_core::NoteType::DonHand
                        | tja_core::NoteType::Kadon
                        | tja_core::NoteType::Balloon
                ),
            });
        }
        for bar in &course.bars {
            if !bar.visible {
                continue;
            }
            let x = note_x(&layout, bar.time_ms, t, bar.bpm, bar.scroll);
            if (-10.0..layout.resolution_x + 10.0).contains(&x) {
                scene.bars.push(x);
            }
        }
        let since_hit = self.frame_counter.wrapping_sub(self.last_hit_frame);
        scene.don_flash = since_hit < layout.drum_flash_frames;
        scene.kat_flash = false;
        if let Some((_, start)) = self.judge_anim {
            let elapsed_ms = self.frame_counter.wrapping_sub(start) as f32 * (1000.0 / 60.0);
            if elapsed_ms > 410.0 {
                self.judge_anim = None;
            }
        }
        scene.gogo = self.engine.gogo();
        scene.combo = self.engine.combo().max(0) as u32;
        let gogo_elapsed_ms = if scene.gogo {
            let start = *self.gogo_start_ms.get_or_insert(t);
            (t - start).max(0.0)
        } else {
            self.gogo_start_ms = None;
            0.0
        };

        let mut frame = Frame::new(pixels, width, height);
        if self.end_seen {
            // Result screen: skin background/panel/numbers over the play.
            // Numbers count up over the first ~1.2s (75 frames at 60fps).
            if let (Some(_game), Some(result_skin)) = (&self.skin, &self.result_skin) {
                let elapsed = self
                    .result_start_frame
                    .map(|s| self.frame_counter.wrapping_sub(s))
                    .unwrap_or(0);
                let anim = (elapsed as f32 / 75.0).clamp(0.0, 1.0);
                result_skin.draw(&mut frame, scale, &self.engine.result(), t, anim);
                return;
            }
        }
        if let Some(skin) = &self.skin {
            let judge_anim = self.judge_anim.map(|(row, start)| {
                (
                    row,
                    self.frame_counter.wrapping_sub(start) as f32 * (1000.0 / 60.0),
                )
            });
            draw_skin_gameplay(
                &mut frame,
                &layout,
                skin,
                &scene,
                &skin_notes,
                t,
                scale,
                gogo_elapsed_ms,
                judge_anim,
            );
            return;
        }
        draw_gameplay(&mut frame, &layout, &scene);
    }
}

/// Skin-driven gameplay painter: lane textures, sprite notes, judge popup and
/// touch drum follow the same draw order as the circle fallback.
fn draw_skin_gameplay(
    frame: &mut Frame,
    layout: &tja_render::GameplayLayout,
    skin: &tja_skin::GameSkin,
    scene: &SceneState,
    skin_notes: &[(tja_core::NoteType, f32, f32, f32, Option<i32>)],
    now_ms: f64,
    scale: f32,
    gogo_elapsed_ms: f64,
    judge_anim: Option<(usize, f32)>,
) {
    frame.fill(layout.background_color);

    let fallback_lane_height = layout.note_radius * 2.0 + 24.0;
    let lane_x = skin.lane_pos.0 * scale;
    let lane_top = skin.lane_pos.1 * scale;
    let lane_texture = skin.lane.as_ref().or(skin.lane_gogo.as_ref());
    let (lane_left, lane_top, lane_width, lane_height) = match lane_texture {
        Some(lane) => (
            lane_x,
            lane_top,
            lane.width as f32 * scale,
            lane.height as f32 * scale,
        ),
        None => (
            0.0,
            layout.lane_y - fallback_lane_height / 2.0,
            layout.resolution_x,
            fallback_lane_height,
        ),
    };
    match skin.lane.as_ref().or(skin.lane_gogo.as_ref()) {
        Some(lane) => lane.blit(
            frame,
            0,
            0,
            lane.width,
            lane.height,
            lane_left,
            lane_top,
            lane_width,
            lane_height,
        ),
        None => frame.fill_rect(lane_left, lane_top, lane_width, lane_height, layout.lane_color),
    }

    // OpenTaiko keeps the main lane visible and reveals the GOGO layer in
    // 18ms steps instead of swapping the two textures instantly.
    if scene.gogo && skin.lane.is_some() {
        if let Some(gogo) = &skin.lane_gogo {
            let (scale_y, offset_y) = tja_skin::gogo_lane_reveal(gogo_elapsed_ms as f32);
            let reference_scale = gogo.height as f32 / 195.0;
            gogo.blit(
                frame,
                0,
                0,
                gogo.width,
                gogo.height,
                lane_x,
                lane_top + offset_y * reference_scale * scale,
                gogo.width as f32 * scale,
                gogo.height as f32 * scale * scale_y,
            );
        }
    }

    for x in &scene.bars {
        frame.fill_rect(*x, lane_top, 3.0, lane_height, layout.bar_color);
    }

    // The last sprite row is the hit-flash image; animation cycles rows 0..n-1
    // (OpenTaiko Game_Notes_Anime frames).
    let rows = (skin.notes.height / skin.notes_cell_h as usize).max(1);
    let anim_rows = if rows >= 4 { rows - 1 } else { rows };
    let anim_row = (now_ms.max(0.0) as usize / 64) % anim_rows;
    let cell_scale = (layout.note_radius * 2.0) / skin.notes_cell_h as f32;
    for (kind, x, y, radius, senote) in skin_notes {
        let big_scale = if kind.big() { 1.35f32 } else { 1.0 };
        skin.draw_note(
            frame,
            *kind,
            tja_skin::note_column(*kind),
            anim_row,
            *x,
            *y,
            skin.notes_cell_h as f32 * cell_scale * big_scale / 2.0,
        );
        // SENote label above the note. The skin resolves the chart override,
        // default row, and special extension sheet exactly once.
        skin.draw_senote_for_note(
            frame,
            *kind,
            *senote,
            x - radius + skin.senote_offset.0 * scale,
            y - radius + skin.senote_offset.1 * scale,
            scale,
        );
    }

    // Keep the target marker when a custom skin omits its optional judge-frame
    // asset. Judge.png itself is event-driven and is drawn below only after a
    // hit, matching CActImplJudgeText.
    if skin.judge.is_none() {
        frame.fill_circle(layout.judge_x, layout.lane_y, layout.note_radius + 10.0, 0xFF30_30_30);
        frame.fill_circle(layout.judge_x, layout.lane_y, layout.note_radius - 4.0, 0xFF18_18_18);
    }

    if scene.combo > 0 {
        if !skin.draw_combo(frame, scene.combo, scale) {
            // Optional Combo.png fallback: keep the readable outlined text
            // used by skins that do not ship gameplay combo digits.
            let text = scene.combo.to_string();
            let (cx, cy, cs) = (layout.combo_x, layout.combo_y, 4.0);
            for (ox, oy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
                draw_text(frame, &text, cx + ox, cy + oy, cs, 0xFF000000);
            }
            draw_text(frame, &text, cx, cy, cs, 0xFFFFFFFF);
        }
    }

    // Judge popup (良/可/不可 image) sliding over the lane (CActImplJudgeText).
    if let Some((row, elapsed_ms)) = judge_anim {
        skin.draw_judge_popup(
            frame,
            row,
            skin.judge_pos.0,
            skin.judge_pos.1,
            scale,
            elapsed_ms,
        );
    }

    let flash = scene.don_flash || scene.kat_flash;
    let flash_grow = if flash { 14.0 } else { 0.0 };
    frame.fill_circle(
        layout.drum_cx,
        layout.drum_cy,
        layout.drum_radius + flash_grow / 2.0,
        layout.drum_rim_color,
    );
    let face_color = if flash {
        tja_render::blend_colors(layout.drum_face_color, 0xFF, 0xD0, 0x60, 0.45)
    } else {
        layout.drum_face_color
    };
    frame.fill_circle(
        layout.drum_cx,
        layout.drum_cy,
        layout.drum_radius - 14.0 + flash_grow,
        face_color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use tja_input::Timestamp;

    const CHART: &str = "BPM:120\nCOURSE:Oni\n#START\n1111,\n#END\n";

    fn bgm() -> DecodedAudio {
        DecodedAudio { samples: vec![0.1; 48000 * 2 * 5], channels: 2, sample_rate: 48000 }
    }

    #[test]
    fn lead_in_keeps_time_negative_before_audio() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 2000.0).unwrap();
        let mut out = vec![0i16; 4800]; // 2400 frames = 50ms
        session.fill(&mut out);
        session.report_played(1200); // half of what was written
        assert!(session.now_ms() < 0.0, "played during lead-in should be negative");
        assert!(out.iter().all(|v| *v == 0), "lead-in is silent");
    }

    #[test]
    fn notes_flow_through_renderer_once_playhead_reaches_them() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        session.report_played(48_000 * 3);
        let mut px = vec![0u32; 640 * 360];
        session.render(&mut px, 640, 360);
        assert!(px.iter().any(|p| *p != 0), "frame has content");
    }

    #[test]
    fn fill_produces_pcm16_samples() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        let mut out = vec![0i16; 4800];
        session.fill(&mut out);
        assert!(out.iter().any(|v| *v != 0), "bgm samples present");
    }

    #[test]
    fn fallback_circle_paints_pure_note_colour() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        session.report_played(48_000); // 1.0s: first note at the judge line
        let mut px = vec![0u32; 640 * 360];
        session.render(&mut px, 640, 360);
        let reds = px.iter().filter(|&&p| p == 0xFFE63C28).count();
        assert!(reds > 50, "fallback don circle should paint pure red pixels");
    }

    #[test]
    fn timestamped_input_reaches_the_audio_playhead() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
        let event = InputEvent::new(InputKind::DonLeft, Timestamp::default());

        assert_eq!(session.input_event(event, timeline), Some(Judge::Perfect));
    }

    #[test]
    fn replay_records_audio_frames_and_replays_matching_chart() {
        let mut recorder = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        recorder.start_replay_recording();
        let timeline = AudioTimeline::new(Timestamp::default(), 0, 48_000).unwrap();
        let event = InputEvent::new(InputKind::DonLeft, Timestamp::default());
        assert_eq!(recorder.input_event(event, timeline), Some(Judge::Perfect));

        let replay = recorder.take_replay().unwrap();
        assert_eq!(replay.events(), &[ReplayEvent::new(0, InputKind::DonLeft)]);

        let mut different_chart =
            Session::new("BPM:120\nCOURSE:Oni\n#START\n2222,\n#END\n", "", Some(bgm()), None, None, 0.0)
                .unwrap();
        assert!(!different_chart.load_replay(replay.clone()));

        let mut player = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();
        assert!(player.load_replay(replay));
        let mut pixels = vec![0u32; 640 * 360];
        player.render(&mut pixels, 640, 360);
        assert_eq!(player.result().perfect, 1);
    }

    #[test]
    fn os_timestamp_anchor_tracks_later_input_on_audio_time() {
        let mut session = Session::new(CHART, "", Some(bgm()), None, None, 0.0).unwrap();

        assert_eq!(
            session.input_event_at_millis(InputKind::DonLeft, 1_000),
            Some(Judge::Perfect)
        );
        assert_eq!(
            session.input_event_at_millis(InputKind::DonLeft, 1_500),
            Some(Judge::Perfect)
        );
    }
}
