//! Gameplay session: engine + mixer + audio clock + slice renderer, bound
//! together behind a small state machine the platform shell drives.

use tja_audio::{decode_audio, AudioClock, DecodedAudio, Mixer};
use tja_core::{GameEngine, GameSettings, Judge, NoteState};
use tja_render::{draw_gameplay, note_x, Frame, GameplayLayout, SceneState};

pub struct Session {
    engine: GameEngine,
    layout: GameplayLayout,
    mixer: Mixer,
    clock: AudioClock,
    se_don: Option<DecodedAudio>,
    se_kat: Option<DecodedAudio>,
    frame_counter: u32,
    last_hit_frame: u32,
    /// Set once the chart end check inside update() flips the engine.
    end_seen: bool,
}

#[derive(Debug)]
pub struct CreateError(pub String);

impl Session {
    /// `lead_in_ms` of silence precedes BGM frame 0 so the first notes have
    /// runway; the clock maps that silence to negative song time.
    pub fn new(
        chart_text: &str,
        layout_ini: &str,
        bgm: Option<DecodedAudio>,
        se_don: Option<DecodedAudio>,
        se_kat: Option<DecodedAudio>,
        lead_in_ms: f64,
    ) -> Result<Session, CreateError> {
        let song = tja_core::parse_with(
            chart_text,
            tja_core::ParseOptions::new("session.tja"),
        )
        .map_err(|e| CreateError(format!("chart: {e}")))?;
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
        let mut engine = GameEngine::new(course, GameSettings::default());
        engine.start();

        let mut clock = AudioClock::new(sample_rate);
        clock.reset(-lead_in_ms / 1000.0);

        Ok(Session {
            engine,
            layout: GameplayLayout::from_ini(layout_ini),
            mixer: Mixer::new(bgm, 1.0),
            clock,
            se_don,
            se_kat,
            frame_counter: 0,
            last_hit_frame: u32::MAX,
            end_seen: false,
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

    /// Final PlayResult for the result screen.
    pub fn result(&self) -> tja_core::PlayResultTja {
        self.engine.result()
    }

    /// Player hit at the current playhead. Returns the judge for popups.
    pub fn tap(&mut self, don: bool) -> Option<Judge> {
        let judge = self.engine.tap(self.now_ms(), don);
        if judge.is_some() || self.engine.active_roll(self.now_ms()).is_some() {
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

    /// Mix the next `out.len()/2` stereo frames (i16). Called from the
    /// platform audio pump.
    pub fn fill(&mut self, out: &mut [i16]) -> usize {
        let mut f32buf = vec![0.0f32; out.len()];
        let consumed_frames;
        let played_song_secs = self.clock.played_time();
        if played_song_secs < 0.0 {
            // lead-in silence still counts toward the timeline
            consumed_frames = 0;
        } else {
            consumed_frames = self.mixer.fill(&mut f32buf);
        }
        for (dst, src) in out.iter_mut().zip(f32buf.iter()) {
            *dst = (src.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
        self.clock.note_written((out.len() / 2) as u64);
        consumed_frames
    }

    /// Render one gameplay frame into an ARGB8888 buffer.
    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize) {
        let t = self.now_ms();
        self.engine.update(t);
        self.engine.dan_judge_tick();
        if self.engine.finished() {
            self.end_seen = true;
        }
        self.frame_counter = self.frame_counter.wrapping_add(1);

        let mut scene = SceneState::empty();
        let course = self.engine.course();
        // Scene coordinates are computed in the scaled space the renderer uses.
        let scale = (width as f32 / self.layout.resolution_x)
            .min(height as f32 / self.layout.resolution_y);
        let layout = self.layout.scaled(scale);
        for idx in self.engine.visible_note_indices(t - 1500.0, t + 6000.0) {
            let n = self.engine.note_at(idx);
            if self.engine.state_of(idx) != NoteState::Pending {
                continue;
            }
            let x = note_x(&layout, n.time_ms, t, n.bpm, n.scroll);
            scene.notes.push(tja_render::NoteDraw {
                x,
                y: layout.lane_y,
                radius: if n.kind.big() {
                    self.layout.big_note_radius
                } else {
                    self.layout.note_radius
                },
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
        scene.don_flash = since_hit < self.layout.drum_flash_frames;
        scene.kat_flash = false;

        // Aspect-fit the 1920x1080 config space into the render buffer.
        let scale = (width as f32 / self.layout.resolution_x)
            .min(height as f32 / self.layout.resolution_y);
        let layout = self.layout.scaled(scale);
        let mut frame = Frame::new(pixels, width, height);
        draw_gameplay(&mut frame, &layout, &scene);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // simulate 3 seconds of playback
        session.report_played(48_000 * 3 / 2); // 1.5s stereo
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
}

#[cfg(test)]
mod debug_probe {
    use super::*;

    #[test]
    fn probe_render_coverage() {
        let mut session = Session::new(
            "BPM:120\nCOURSE:Oni\n#START\n11111111,\n#END\n",
            "",
            Some(DecodedAudio { samples: vec![0.1; 48000 * 2 * 5], channels: 2, sample_rate: 48000 }),
            None,
            None,
            0.0,
        )
        .unwrap();
        session.report_played(48_000); // 1s stereo → played_time = 1.0s
        let mut px = vec![0u32; 1280 * 720];
        session.render(&mut px, 1280, 720);
        let bg = 0xFF20_18_18u32;
        let bg_count = px.iter().filter(|&&p| p == bg).count();
        let zeros = px.iter().filter(|p| **p == 0).count();
        println!("bg={} zeros={} total={}", bg_count, zeros, px.len());
        // find bounding box of non-zero pixels
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        for (i, p) in px.iter().enumerate() {
            if *p != 0 {
                max_x = max_x.max(i % 1280);
                max_y = max_y.max(i / 1280);
            }
        }
        println!("content bbox max_x={} max_y={}", max_x, max_y);
    }
}
