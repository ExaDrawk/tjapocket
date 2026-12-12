//! OpenTaiko's 1P menu sound lifetime. Android only transports the PCM.
//! Preview decoding runs on one worker, never under a render/audio mutex.

use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tja_audio::DecodedAudio;

pub const SAMPLE_RATE: u32 = 48_000;
pub const PREVIEW_WAIT: Duration = Duration::from_millis(270);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewSelection {
    pub chart: String,
    pub audio: String,
}

struct Voice {
    audio: Arc<DecodedAudio>,
    frame: usize,
    loop_from: Option<usize>,
    gain: f32,
    loops: u64,
}

impl Voice {
    fn new(audio: Arc<DecodedAudio>, start: usize, looping: bool, gain: f32) -> Option<Self> {
        let frames = audio.samples.len() / usize::from(audio.channels.max(1));
        if frames == 0 || start >= frames {
            return None;
        }
        Some(Self {
            audio,
            frame: start,
            loop_from: looping.then_some(start),
            gain,
            loops: 0,
        })
    }

    fn next(&mut self) -> Option<[f32; 2]> {
        let channels = usize::from(self.audio.channels.max(1));
        if self.frame >= self.audio.samples.len() / channels {
            self.frame = self.loop_from?;
            self.loops += 1;
        }
        let offset = self.frame * channels;
        self.frame += 1;
        Some([
            self.audio.samples[offset] * self.gain,
            self.audio.samples[offset + usize::from(channels > 1)] * self.gain,
        ])
    }
}

struct PreviewRequest {
    generation: u64,
    selection: Arc<PreviewSelection>,
}

struct Automation {
    started: Instant,
    initial: i32,
    fade_out: bool,
}

impl Automation {
    fn level(&self) -> i32 {
        let ticks = (self.started.elapsed().as_millis() / if self.fade_out { 10 } else { 20 })
            .min(100) as i32;
        (self.initial + if self.fade_out { -ticks } else { ticks }).clamp(0, 100)
    }
}

pub struct MenuAudio {
    config_audio: Option<Arc<DecodedAudio>>,
    intro: Option<Arc<DecodedAudio>>,
    loop_audio: Option<Arc<DecodedAudio>>,
    dan_select: Option<Arc<DecodedAudio>>,
    /// `Modules/Stages/dan_select/Sounds/tick.ogg`: a wooden tok for each bar the list reveals.
    dan_tick: Option<Arc<DecodedAudio>>,
    tower_select: Option<Arc<DecodedAudio>>,
    effects: Vec<Option<Arc<DecodedAudio>>>,
    bgm: Option<Voice>,
    intro_played: bool,
    bgm_enabled: bool,
    bgm_looping: bool,
    automation: Automation,
    preview: Option<Voice>,
    voices: Vec<Voice>,
    selection: Option<Arc<PreviewSelection>>,
    selected_at: Instant,
    generation: u64,
    requested: bool,
    settled: bool,
    stage: i32,
    select_mode: i32,
    difficulty_at: Option<Instant>,
    difficulty_voice_played: bool,
    music_gain: f32,
    effects_gain: f32,
    voice_enabled: bool,
    decoder: mpsc::SyncSender<PreviewRequest>,
    pcm: Vec<i16>,
    filled_frames: u64,
}

impl MenuAudio {
    pub fn settings(&mut self, music: f32, effects: f32, voice: bool) {
        self.music_gain = if music.is_finite() {
            music.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.effects_gain = if effects.is_finite() {
            effects.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.voice_enabled = voice;
    }
    pub fn load(skin: &Path) -> Arc<Mutex<Self>> {
        let (sender, receiver) = mpsc::sync_channel::<PreviewRequest>(1);
        let menu = Arc::new(Mutex::new(Self {
            config_audio: crate::skin_audio::load_skin_audio(
                skin,
                "Sounds/BGM/Config",
                SAMPLE_RATE,
            ),
            intro: crate::skin_audio::load_skin_audio(
                skin,
                "Sounds/BGM/SongSelect_Start",
                SAMPLE_RATE,
            ),
            loop_audio: crate::skin_audio::load_skin_audio(
                skin,
                "Sounds/BGM/SongSelect",
                SAMPLE_RATE,
            ),
            dan_select: crate::skin_audio::load_skin_audio(
                skin,
                "Sounds/Dan/DanSelectBGM",
                SAMPLE_RATE,
            ),
            dan_tick: crate::skin_audio::load_skin_audio(
                skin,
                "Modules/Stages/dan_select/Sounds/tick.ogg",
                SAMPLE_RATE,
            ),
            tower_select: crate::skin_audio::load_skin_audio(skin, "Sounds/Tower/BGM", SAMPLE_RATE),
            // Indices match the JNI event codes. DiffSelect is the legacy
            // generic voice; absent files remain absent in current skins.
            effects: [
                "Move",
                "Change",
                "Cancel",
                "Decide",
                "SongDecide",
                "DiffSelect",
                "SongSelect",
                "Error",
                "Skip",
            ]
            .iter()
            .map(|name| {
                crate::skin_audio::load_stage_sound(skin, &format!("Sounds/{name}"), SAMPLE_RATE)
            })
            .collect(),
            bgm: None,
            intro_played: false,
            bgm_enabled: true,
            bgm_looping: false,
            automation: Automation {
                started: Instant::now(),
                initial: 100,
                fade_out: false,
            },
            preview: None,
            voices: Vec::with_capacity(16),
            selection: None,
            selected_at: Instant::now(),
            generation: 0,
            requested: false,
            settled: false,
            stage: 0,
            select_mode: 0,
            difficulty_at: None,
            difficulty_voice_played: false,
            music_gain: 1.0,
            effects_gain: 1.0,
            voice_enabled: true,
            decoder: sender,
            pcm: Vec::new(),
            filled_frames: 0,
        }));
        let weak = Arc::downgrade(&menu);
        std::thread::Builder::new()
            .name("tja-menu-decode".into())
            .spawn(move || {
                while let Ok(request) = receiver.recv() {
                    let Some(menu) = weak.upgrade() else { break };
                    if menu.lock().unwrap_or_else(|e| e.into_inner()).generation
                        != request.generation
                    {
                        continue;
                    }
                    // WAVE is already safely resolved by SongIndex. Read the
                    // chart headers with the same UTF-8/Shift_JIS parser as play.
                    let headers = std::fs::read(&request.selection.chart)
                        .ok()
                        .and_then(|bytes| {
                            tja_core::parse(
                                &tja_core::decode(&bytes),
                                &request.selection.chart,
                                &Default::default(),
                                "ja",
                            )
                            .ok()
                        });
                    let voice = headers.and_then(|song| {
                        let audio = crate::skin_audio::load_audio_file(
                            Path::new(&request.selection.audio),
                            SAMPLE_RATE,
                        )?;
                        let start_ms = song.demo_start_ms.unwrap_or(0.0);
                        let start = if start_ms.is_finite() {
                            (start_ms.max(0.0) * SAMPLE_RATE as f64 / 1000.0) as usize
                        } else {
                            0
                        };
                        Voice::new(
                            audio,
                            start,
                            true,
                            song.song_volume.clamp(0, tja_core::model::MAX_SONG_VOL) as f32 / 100.0,
                        )
                    });
                    let mut menu = menu.lock().unwrap_or_else(|e| e.into_inner());
                    if menu.generation == request.generation && menu.stage != 2 {
                        if let Some(voice) = voice {
                            eprintln!(
                                "TjaMenuAudio preview generation={} startFrame={} gain={}",
                                request.generation, voice.frame, voice.gain
                            );
                            menu.preview = Some(voice);
                            // CSongSelectSongManager.disable stops both intro and
                            // loop immediately once the preview is created.
                            menu.bgm = None;
                            menu.intro_played = false;
                            menu.bgm_enabled = false;
                            menu.automation = Automation {
                                started: Instant::now(),
                                initial: menu.automation.level(),
                                fade_out: true,
                            };
                        }
                    }
                }
            })
            .expect("menu decode worker");
        menu
    }

    pub fn observe(&mut self, selection: Option<Arc<PreviewSelection>>, settled: bool) {
        if self.stage != 0 || self.select_mode != 0 {
            return;
        }
        self.settled = settled;
        if self.selection == selection {
            return;
        }
        self.selection = selection;
        self.automation = Automation {
            started: Instant::now(),
            initial: self.automation.level(),
            fade_out: false,
        };
        self.selected_at = Instant::now();
        self.generation = self.generation.wrapping_add(1);
        self.requested = false;
        // A cursor move invalidates the old demo at once; never keep playing
        // the previous song while the newly selected chart is being decoded.
        self.preview = None;
    }

    pub fn event(&mut self, code: i32) {
        match code {
            0 => {
                if self.stage == 2 {
                    self.selection = None;
                    self.preview = None;
                    self.bgm = None;
                    self.intro_played = false;
                    self.bgm_enabled = true;
                    self.generation = self.generation.wrapping_add(1);
                    self.requested = false;
                    self.settled = false;
                    self.selected_at = Instant::now();
                    self.voices.clear();
                    self.automation = Automation {
                        started: Instant::now(),
                        initial: 100,
                        fade_out: false,
                    };
                }
                if self.stage != 1 && (self.stage != 0 || !self.intro_played) {
                    self.play_effect(6);
                }
                self.stage = 0;
                self.difficulty_at = None;
            }
            1 => {
                self.stage = 1;
                self.difficulty_at = Some(Instant::now());
                self.difficulty_voice_played = false;
                self.play_effect(3);
            }
            2 => {
                self.stage = 2;
                self.generation = self.generation.wrapping_add(1);
                self.preview = None;
                self.bgm = None;
                self.play_effect(if self.effects[4].is_some() { 4 } else { 3 });
            }
            3..=6 => self.play_effect((code - 3) as usize),
            7 | 8 => {
                self.preview = None;
                self.generation = self.generation.wrapping_add(1);
                self.requested = false;
                self.selected_at = Instant::now();
                self.set_bgm_enabled(code == 8);
                self.play_effect(if code == 7 { 3 } else { 2 });
            }
            9 | 10 => {
                self.stage = if code == 9 { 3 } else { 0 };
                self.preview = None;
                self.bgm = None;
                self.generation = self.generation.wrapping_add(1);
                self.requested = false;
                self.selected_at = Instant::now();
                self.voices.clear();
                self.bgm_enabled = true;
                self.difficulty_at = None;
            }
            11 => self.play_effect(7),
            12 => self.play_effect(8),
            // The dan list's `Sounds/tick.ogg` (standard_dan.lua's `snd_tick`).
            13 => self.play_dan_tick(),
            _ => {}
        }
    }

    pub fn set_bgm_enabled(&mut self, enabled: bool) {
        self.bgm_enabled = enabled;
        if !enabled {
            self.bgm = None;
            self.intro_played = false;
        }
    }

    pub fn set_select_mode(&mut self, mode: i32) {
        let mode = mode.clamp(0, 2);
        if self.select_mode == mode {
            return;
        }
        self.select_mode = mode;
        self.generation = self.generation.wrapping_add(1);
        self.preview = None;
        self.requested = false;
        self.selection = None;
        self.bgm = None;
        self.intro_played = false;
        self.bgm_enabled = true;
        self.selected_at = Instant::now();
    }

    pub fn diagnostics(&self) -> [i64; 14] {
        let assets = i64::from(self.intro.is_some())
            | (i64::from(self.loop_audio.is_some()) << 1)
            | self
                .effects
                .iter()
                .enumerate()
                .fold(0, |mask, (index, audio)| {
                    mask | (i64::from(audio.is_some()) << (index + 2))
                });
        [
            self.stage as i64,
            self.generation as i64,
            self.preview.as_ref().map_or(-1, |voice| voice.frame as i64),
            self.preview
                .as_ref()
                .and_then(|voice| voice.loop_from)
                .map_or(-1, |start| start as i64),
            self.preview.as_ref().map_or(0, |voice| voice.loops as i64),
            self.bgm.as_ref().map_or(-1, |voice| voice.frame as i64),
            self.voices.len() as i64,
            i64::from(self.requested),
            i64::from(self.settled),
            self.selected_at.elapsed().as_millis().min(i64::MAX as u128) as i64,
            assets,
            i64::from(self.bgm_enabled),
            self.filled_frames as i64,
            self.preview
                .as_ref()
                .map_or(-1, |voice| (voice.gain * 1000.0).round() as i64),
        ]
    }

    fn play_dan_tick(&mut self) {
        let Some(audio) = self.dan_tick.clone() else {
            return;
        };
        if self.voices.len() >= 16 {
            self.voices.remove(0);
        }
        if let Some(voice) = Voice::new(audio, 0, false, self.effects_gain) {
            self.voices.push(voice);
        }
    }

    fn play_effect(&mut self, index: usize) {
        if (4..=6).contains(&index) && !self.voice_enabled {
            return;
        }
        let Some(audio) = self.effects.get(index).and_then(Clone::clone) else {
            return;
        };
        if self.voices.len() >= 16 {
            self.voices.remove(0);
        }
        if let Some(voice) = Voice::new(audio, 0, false, self.effects_gain) {
            self.voices.push(voice);
        }
    }

    /// Keeps a reusable JNI buffer. No file IO or decode on the audio thread.
    pub fn fill(&mut self, samples: usize) -> &[i16] {
        if self.stage != 2
            && self.stage != 3
            && self.settled
            && !self.requested
            && self.selected_at.elapsed() >= PREVIEW_WAIT
        {
            if let Some(selection) = self.selection.clone() {
                self.requested = self
                    .decoder
                    .try_send(PreviewRequest {
                        generation: self.generation,
                        selection,
                    })
                    .is_ok();
            }
        }
        if !self.difficulty_voice_played
            && self
                .difficulty_at
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(1255))
        {
            self.difficulty_voice_played = true;
            self.play_effect(5);
        }
        self.pcm.resize(samples, 0);
        self.pcm.fill(0);
        let loop_gain = self.automation.level() as f32 / 100.0;
        for output in self.pcm.as_chunks_mut::<2>().0.iter_mut() {
            if self.stage != 2 && self.bgm_enabled && self.preview.is_none() && self.bgm.is_none() {
                let (audio, looping) = if self.stage == 3 {
                    (self.config_audio.clone(), true)
                } else {
                    match self.select_mode {
                        1 => (self.dan_select.clone(), true),
                        2 => (self.tower_select.clone(), true),
                        _ if !self.intro_played => {
                            self.intro_played = true;
                            if self.intro.is_some() {
                                (self.intro.clone(), false)
                            } else {
                                (self.loop_audio.clone(), true)
                            }
                        }
                        _ => (self.loop_audio.clone(), true),
                    }
                };
                if let Some(audio) = audio {
                    self.bgm = Voice::new(audio, 0, looping, 1.0);
                    self.bgm_looping = looping;
                }
            }
            let mut mixed = [0.0f32; 2];
            let source = if self.preview.is_some() {
                &mut self.preview
            } else {
                &mut self.bgm
            };
            if let Some(voice) = source {
                if let Some(value) = voice.next() {
                    mixed = [value[0] * self.music_gain, value[1] * self.music_gain];
                    if self.preview.is_none() && self.bgm_looping {
                        mixed[0] *= loop_gain;
                        mixed[1] *= loop_gain;
                    }
                } else {
                    *source = None;
                    // Seamless intro -> loop handoff on the same sample.
                    if self.stage != 2 && self.bgm_enabled {
                        let audio = match self.select_mode {
                            1 => self.dan_select.clone(),
                            2 => self.tower_select.clone(),
                            _ => self.loop_audio.clone(),
                        };
                        self.bgm = audio.and_then(|audio| Voice::new(audio, 0, true, 1.0));
                        self.bgm_looping = true;
                        if let Some(value) = self.bgm.as_mut().and_then(Voice::next) {
                            mixed = [value[0] * loop_gain, value[1] * loop_gain];
                        }
                    }
                }
            }
            self.voices.retain_mut(|voice| {
                if let Some(value) = voice.next() {
                    mixed[0] += value[0];
                    mixed[1] += value[1];
                    true
                } else {
                    false
                }
            });
            output[0] = (mixed[0].clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            output[1] = (mixed[1].clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        }
        self.filled_frames += (samples / 2) as u64;
        &self.pcm
    }
}

static MENU: Mutex<Option<(i64, Arc<Mutex<MenuAudio>>)>> = Mutex::new(None);

pub fn install(handle: i64, skin: &Path) {
    let menu = MenuAudio::load(skin);
    *MENU.lock().unwrap_or_else(|e| e.into_inner()) = Some((handle, menu));
}

pub fn owner() -> i64 {
    MENU.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map_or(0, |(owner, _)| *owner)
}

pub fn get(handle: i64) -> Option<Arc<Mutex<MenuAudio>>> {
    MENU.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(owner, _)| *owner == handle)
        .map(|(_, menu)| menu.clone())
}

pub fn retire(handle: i64) {
    let mut slot = MENU.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_some_and(|(owner, _)| *owner == handle) {
        *slot = None;
    }
}

pub fn event(handle: i64, code: i32) {
    if let Some(menu) = get(handle) {
        menu.lock().unwrap_or_else(|e| e.into_inner()).event(code);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_config_uses_config_bgm_without_song_preview_and_returns_to_select() {
        let mut menu = audio();
        menu.config_audio = Some(Arc::new(DecodedAudio {
            samples: vec![0.25; 480],
            channels: 2,
            sample_rate: SAMPLE_RATE,
        }));
        menu.event(9);
        assert_eq!(menu.stage, 3);
        assert!(menu.fill(8).iter().all(|value| *value > 0));
        assert!(menu.preview.is_none());
        menu.event(10);
        assert_eq!(menu.stage, 0);
        assert!(menu.bgm.is_none());
    }

    #[test]
    fn music_effects_and_voice_settings_are_independent() {
        let mut menu = audio();
        menu.settings(0.0, 1.0, false);
        assert!(menu.fill(8).iter().all(|sample| *sample == 0));
        assert_eq!(menu.preview.as_ref().unwrap().frame, 4);
        let sound = Some(Arc::new(DecodedAudio {
            samples: vec![0.5; 32],
            channels: 2,
            sample_rate: SAMPLE_RATE,
        }));
        menu.effects = vec![sound; 6];
        menu.play_effect(5);
        assert!(
            menu.voices.is_empty(),
            "disabled announcer voice must not be queued"
        );
        menu.play_effect(0);
        assert!(
            menu.fill(8).iter().any(|sample| *sample != 0),
            "effects remain audible with muted music"
        );
        menu.settings(1.0, 0.0, true);
        menu.voices.clear();
        menu.play_effect(5);
        assert_eq!(menu.voices.len(), 1, "enabled voice is available");
        assert_eq!(menu.voices[0].gain, 0.0);
    }

    fn audio() -> MenuAudio {
        let (decoder, _receiver) = mpsc::sync_channel(1);
        MenuAudio {
            config_audio: None,
            intro: None,
            loop_audio: None,
            dan_select: None,
            dan_tick: None,
            tower_select: None,
            effects: Vec::new(),
            bgm: None,
            intro_played: false,
            bgm_enabled: true,
            bgm_looping: false,
            automation: Automation {
                started: Instant::now(),
                initial: 100,
                fade_out: false,
            },
            preview: Voice::new(
                Arc::new(DecodedAudio {
                    samples: vec![0.5; 32],
                    channels: 2,
                    sample_rate: SAMPLE_RATE,
                }),
                0,
                true,
                1.0,
            ),
            voices: Vec::new(),
            selection: Some(Arc::new(PreviewSelection {
                chart: "old.tja".into(),
                audio: "old.ogg".into(),
            })),
            selected_at: Instant::now(),
            generation: 0,
            requested: true,
            settled: true,
            stage: 0,
            select_mode: 0,
            difficulty_at: None,
            difficulty_voice_played: false,
            decoder,
            music_gain: 1.0,
            effects_gain: 1.0,
            voice_enabled: true,
            pcm: Vec::new(),
            filled_frames: 0,
        }
    }

    #[test]
    fn returning_from_game_rearms_the_same_song_preview_and_menu_mixer() {
        let mut menu = audio();
        menu.effects = vec![None; 6];
        let selected = menu.selection.clone();
        menu.event(2);
        menu.bgm_enabled = false;
        menu.event(0);
        assert_eq!(menu.stage, 0);
        assert!(menu.bgm_enabled && !menu.requested && !menu.settled);
        assert_eq!(menu.automation.level(), 100);
        menu.observe(selected, true);
        assert!(menu.selection.is_some() && !menu.requested && menu.settled);
        let (sender, _receiver) = mpsc::sync_channel(1);
        menu.decoder = sender;
        menu.selected_at = Instant::now() - PREVIEW_WAIT;
        menu.fill(8);
        assert!(
            menu.requested,
            "the same selected chart must be decoded again after gameplay"
        );
    }

    #[test]
    fn cursor_change_stops_current_preview_before_replacement_is_decoded() {
        let mut menu = audio();
        menu.observe(
            Some(Arc::new(PreviewSelection {
                chart: "next.tja".into(),
                audio: "next.ogg".into(),
            })),
            false,
        );

        assert!(menu.preview.is_none());
        assert_eq!(menu.selection.as_ref().unwrap().audio, "next.ogg");
        assert_eq!(menu.generation, 1);
        assert!(!menu.requested);
    }

    #[test]
    fn cursor_change_stops_preview_even_when_two_charts_share_audio() {
        let mut menu = audio();
        menu.observe(
            Some(Arc::new(PreviewSelection {
                chart: "next.tja".into(),
                audio: "old.ogg".into(),
            })),
            false,
        );

        assert!(menu.preview.is_none());
        assert_eq!(menu.selection.as_ref().unwrap().chart, "next.tja");
        assert_eq!(menu.generation, 1);
    }

    #[test]
    fn repeated_shared_selection_updates_settling_without_restarting_the_voice() {
        let mut menu = audio();
        let selected = Arc::clone(menu.selection.as_ref().unwrap());
        menu.settled = false;
        menu.observe(Some(Arc::clone(&selected)), true);
        assert!(menu.settled && menu.preview.is_some());
        assert_eq!(menu.generation, 0);
        assert!(Arc::ptr_eq(&selected, menu.selection.as_ref().unwrap()));
        menu.fill(8);
        assert_eq!(menu.preview.as_ref().unwrap().frame, 4);
        menu.observe(Some(selected), true);
        assert_eq!(menu.preview.as_ref().unwrap().frame, 4);
    }

    #[test]
    fn leaving_song_rows_stops_the_preview() {
        let mut menu = audio();
        menu.observe(None, false);

        assert!(menu.preview.is_none());
        assert!(menu.selection.is_none());
    }
}
