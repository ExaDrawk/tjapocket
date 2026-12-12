//! The dan list run by the Lua runtime (`dan_select` of the skin, through tja-lua). The host part
//! is what OpenTaiko's engine does around a stage: the skin's modules are loaded, the nameplate and
//! the song library are installed, the stage is activated, and each frame feeds the pad state, draws
//! the stage into its 1920x1080 logical frame and aspect-fits that into the device buffer (the same
//! fit the hand-written path uses, `select_session.rs` `render_impl`).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_lua::api::config::ConfigStore;
use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet};
use tja_lua::api::songs::SongMountState;

use crate::lua_process::LuaProcess;
use crate::lua_sound::SharedBank;
use crate::lua_stage::{StageStep, StageSwitch};
use tja_lua::{ExitRequest, ExitTarget, ModuleRegistry, StageHandle, World};
use tja_render::gpu::GpuFrameRecorder;
use tja_render::Frame;

/// The skin's logical canvas (Open-World Memories and the other 1920x1080 skins).
pub const LOGICAL_WIDTH: usize = 1920;
pub const LOGICAL_HEIGHT: usize = 1080;
/// The frame step the World clock advances by when the host gives no delta (60 fps).
const FRAME_SECONDS: f32 = 1.0 / 60.0;

/// What a finished dan list asked the host to do (`Exit(...)`), in the order the JNI layer reports it.
/// `Exit("stage", name)` is not here: the screen jumps to that stage itself, as C# does
/// (`LuaStageWrapper._StringToReturnValue` → `ForceSetNextRequestedStage`, LuaStageWrapper.cs:154-171).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaDanExit {
    /// `Exit("play")`: the chosen entry plays.
    Play,
    /// `Exit("title")` or a legacy target: leave the dan list.
    Leave,
    /// The screen could not start (the skin has no `dan_select` stage): the caller falls back.
    Failed,
}

/// The content root's `Global` folder for a skin under `<root>/System/...` (the nearest ancestor named
/// `System` names the root, as `ConfigStore`'s global rule does, config.rs `global_directory`).
pub fn global_for_skin(skin: &Path) -> Option<PathBuf> {
    let system = skin
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "System"))?;
    let global = system.parent()?.join("Global");
    global.is_dir().then_some(global)
}

/// The audio of a dan course that names no `WAVE`: its first medley song (`#NEXTSONG`), read from the
/// chart's folder. This is the file the course starts with (`DanSong.file_name`, tja-library's
/// `parse_record` reads the same chart header).
fn medley_audio(chart: &Path) -> Option<PathBuf> {
    let bytes = std::fs::read(chart).ok()?;
    let text = tja_core::decode(&bytes);
    let song = tja_core::parse_with(
        &text,
        tja_core::ParseOptions::new(chart.to_string_lossy().as_ref()),
    )
    .ok()?;
    let first = song
        .courses
        .iter()
        .filter(|course| course.course.is_dan())
        .find_map(|course| course.dan_songs.first())?;
    let path = chart.parent()?.join(first.file_name.trim());
    path.is_file().then_some(path)
}

/// The selected chart's play request, shared by the dan list and the select's stage chain: a dan
/// `DANBUILDER` mount is published for the game activity and plays under the sentinel path, any other
/// selection is its chart file (`SongMountState`).
pub(crate) fn mounted_play_request(world: &World) -> Option<(PathBuf, Option<PathBuf>)> {
    let state = world.state::<SongMountState>();
    if let Some(song) = state.chosen_dan_builder() {
        // DANBUILDER:Mount's dan has no file: its play takes the song from the hand-over, and its audio is the
        // first song's BGM (`DanSong.file_name`, the course's first part)
        let audio = song
            .courses
            .first()
            .and_then(|course| course.dan_songs.first())
            .map(|part| part.file_name.trim())
            .filter(|name| !name.is_empty())
            .map(PathBuf::from);
        tja_core::dan_builder::publish((*song).clone());
        return Some((PathBuf::from(tja_core::dan_builder::SENTINEL_PATH), audio));
    }
    let chart = state.chosen_entry_path()?;
    let audio = state.chosen_entry_audio().or_else(|| medley_audio(&chart));
    Some((chart, audio))
}

// A stage switch running under a Transitions/ module is shared with the select (`lua_stage.rs`).

/// What a shared-process screen still has to do before it can run its stage.
enum Pending {
    /// The process modules are loading (one unit per frame, C#: CStageTransition's Load).
    Load,
    /// The stage's `activate` coroutine is running (8 ms per frame).
    Activate(StageHandle),
}

/// One open dan list. Not `Send` (the World is single-threaded); the JNI layer keeps it behind a lock.
pub struct LuaDanScreen {
    /// The process-wide runtime (shared on the device, standalone in the host constructors).
    process: Rc<LuaProcess>,
    world: Rc<World>,
    /// Owns the loaded modules and stages; the screen only draws through `switch`.
    _registry: ModuleRegistry,
    /// The running stage and any `Exit("stage", ...)` switch in progress (None while loading).
    switch: Option<StageSwitch>,
    /// The staged start of a shared-process screen (drawn as a cover while it runs).
    pending: Option<Pending>,
    audio: SharedBank,
    logical: Vec<u32>,
    /// Time in the stage's `draw_frame` and in the aspect-fit blit, since the last `profile_report`.
    step_time: std::time::Duration,
    blit_time: std::time::Duration,
    frames_at_report: u64,
    pending_pressed: PadSet,
    held: PadSet,
    started_ms: Option<f64>,
    last_ms: Option<f64>,
    exit: Option<ExitRequest>,
    /// Why the staged start could not run its stage (the skin has no `dan_select`).
    error: Option<String>,
    frames: u64,
}

impl LuaDanScreen {
    /// Loads the skin's modules like the host does and activates `dan_select`. `songs_root` is the
    /// chart folder the song list reads; `auto_play` is the dan run's Auto setting.
    pub fn open(
        skin: &Path,
        global: &Path,
        songs_root: Option<&Path>,
        lang: &str,
        auto_play: bool,
    ) -> Result<LuaDanScreen, String> {
        let process = LuaProcess::standalone(skin, global, lang, None);
        Self::open_with_process(process, songs_root, auto_play, false)
    }

    /// [`LuaDanScreen::open`] in the process-wide runtime: the modules load once per process and
    /// the screen advances the load (and the stage's activate) one unit per frame behind a cover.
    /// The caller holds `lua_process::lock`.
    pub fn open_shared(
        skin: &Path,
        global: &Path,
        songs_root: Option<&Path>,
        lang: &str,
        auto_play: bool,
    ) -> Result<LuaDanScreen, String> {
        let process = LuaProcess::acquire(skin, global, lang, None);
        Self::open_with_process(process, songs_root, auto_play, true)
    }

    fn open_with_process(
        process: Rc<LuaProcess>,
        songs_root: Option<&Path>,
        auto_play: bool,
        staged: bool,
    ) -> Result<LuaDanScreen, String> {
        if let Some(songs) = songs_root.filter(|p| p.is_dir()) {
            process.install_songs(songs);
        }
        let world = process.world.clone();
        let store = world.state::<ConfigStore>();
        store.set_language(&world.env().lang);
        store.set_auto_status(0, auto_play);
        let registry = ModuleRegistry::new(world.clone());
        let mut pending = None;
        let switch = if staged {
            if process.is_loaded() {
                let stage = registry
                    .stage("dan_select", false)
                    .ok_or_else(|| "dan_select is not a stage of this skin".to_string())?;
                stage.borrow_mut().begin_activate();
                pending = Some(Pending::Activate(stage));
                None
            } else {
                pending = Some(Pending::Load);
                None
            }
        } else {
            process.run_load_to_end();
            let stage = registry
                .stage("dan_select", false)
                .ok_or_else(|| "dan_select is not a stage of this skin".to_string())?;
            stage.borrow_mut().activate();
            // The host finishes song enumeration and tells every stage (`afterSongEnum`).
            registry.propagate_after_song_enum();
            Some(StageSwitch::new(stage))
        };
        let audio = process.audio.clone();
        Ok(LuaDanScreen {
            process,
            world,
            _registry: registry,
            switch,
            pending,
            audio,
            logical: vec![0; LOGICAL_WIDTH * LOGICAL_HEIGHT],
            step_time: std::time::Duration::ZERO,
            blit_time: std::time::Duration::ZERO,
            frames_at_report: 0,
            pending_pressed: PadSet::EMPTY,
            held: PadSet::EMPTY,
            started_ms: None,
            last_ms: None,
            exit: None,
            error: None,
            frames: 0,
        })
    }

    /// Advances the staged start by one unit. Some(progress) while the screen is still starting
    /// (the caller draws the cover), None once it can run its stage.
    fn step_pending(&mut self) -> Option<f32> {
        let pending = self.pending.as_mut()?;
        let mut done = false;
        let progress = match pending {
            Pending::Load => {
                if self.process.step_load() {
                    done = true;
                }
                self.process.load_progress()
            }
            Pending::Activate(stage) => {
                if stage.borrow_mut().step_activate().is_none() {
                    stage.borrow_mut().finish_activate();
                    done = true;
                }
                0.95
            }
        };
        if done {
            match self.pending.take() {
                Some(Pending::Load) => {
                    // The stage is the skin's own; a skin without it must fail here (the caller
                    // falls back) instead of running an empty screen forever.
                    match self._registry.stage("dan_select", false) {
                        Some(stage) => {
                            stage.borrow_mut().begin_activate();
                            self.pending = Some(Pending::Activate(stage));
                        }
                        None => {
                            self.error = Some("dan_select is not a stage of this skin".to_string())
                        }
                    }
                }
                Some(Pending::Activate(stage)) => {
                    self._registry.propagate_after_song_enum();
                    self.switch = Some(StageSwitch::new(stage));
                }
                None => {}
            }
        }
        Some(progress)
    }

    /// Advances the staged start and draws its cover into `out`. True while the screen is still
    /// starting: the caller blits the cover and returns.
    fn advance_pending(
        &mut self,
        gpu: Option<&mut GpuFrameRecorder>,
        out: &mut [u32],
        width: usize,
        height: usize,
    ) -> bool {
        let Some(progress) = self.step_pending() else {
            return false;
        };
        let _ = (gpu, progress);
        // The process loads behind the app's own startup screen (NativeLoadingOverlay);
        // no Lua-side cover is drawn over it.
        self.logical.fill(0);
        self.blit(out, width, height);
        true
    }

    /// A pad went down or up. A press between two renders is kept, so a tap shorter than a frame
    /// still counts (`InputFrame::pressed`).
    pub fn pad(&mut self, pad: Pad, down: bool) {
        if down {
            self.held.insert(pad);
            self.pending_pressed.insert(pad);
        } else {
            self.held.remove(pad);
        }
    }

    /// Runs one frame at `now_ms` (the host's clock) and draws it into `out` (`width` x `height`,
    /// 0xAARRGGBB). Returns the exit the stage requested, once it has.
    pub fn render(
        &mut self,
        out: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
    ) -> Option<LuaDanExit> {
        if self.error.is_some() {
            return Some(LuaDanExit::Failed);
        }
        if self.exit.is_none() {
            if self.advance_pending(None, out, width, height) {
                return None;
            }
            self.step(now_ms, None, false);
        }
        let blit_start = std::time::Instant::now();
        self.blit(out, width, height);
        self.blit_time += blit_start.elapsed();
        self.exit.as_ref().map(|request| match request.target {
            ExitTarget::Play => LuaDanExit::Play,
            _ => LuaDanExit::Leave,
        })
    }

    /// One frame recorded for the GPU present path: no CPU frame and no blit,
    /// only the recorded draw list (the window surface scales it).
    pub fn render_gpu(
        &mut self,
        recorder: &mut GpuFrameRecorder,
        now_ms: f64,
    ) -> Option<LuaDanExit> {
        if self.error.is_some() {
            return Some(LuaDanExit::Failed);
        }
        if self.exit.is_none() {
            if self.step_pending().is_some() {
                return None;
            }
            self.step(now_ms, Some(recorder), false);
        }
        self.exit.as_ref().map(|request| match request.target {
            ExitTarget::Play => LuaDanExit::Play,
            _ => LuaDanExit::Leave,
        })
    }

    /// One frame that also records its drawing into `recorder` (GPU parity
    /// tests). The logical frame starts empty so the recorded list is the
    /// whole frame: the stage draws over a cleared surface.
    pub fn render_tee(
        &mut self,
        recorder: &mut GpuFrameRecorder,
        now_ms: f64,
    ) -> Option<LuaDanExit> {
        if self.error.is_some() {
            return Some(LuaDanExit::Failed);
        }
        if self.exit.is_none() {
            if self.step_pending().is_some() {
                self.logical.fill(0);
                return None;
            }
            self.logical.fill(0);
            self.step(now_ms, Some(recorder), true);
        }
        self.exit.as_ref().map(|request| match request.target {
            ExitTarget::Play => LuaDanExit::Play,
            _ => LuaDanExit::Leave,
        })
    }

    /// The logical frame last drawn (`render_tee` parity tests).
    pub fn logical(&self) -> &[u32] {
        &self.logical
    }

    fn step(&mut self, now_ms: f64, gpu: Option<&mut GpuFrameRecorder>, tee: bool) {
        let started = *self.started_ms.get_or_insert(now_ms);
        let delta = match self.last_ms {
            Some(last) => ((now_ms - last) / 1000.0) as f32,
            None => FRAME_SECONDS,
        };
        self.last_ms = Some(now_ms);
        // `BlocksInput` (CStageTransition.cs:132): no input during the fade-in, so a press is kept for after it
        let blocked = self.switch.as_ref().is_some_and(StageSwitch::blocks_input);
        let pressed = if blocked {
            PadSet::EMPTY
        } else {
            std::mem::replace(&mut self.pending_pressed, PadSet::EMPTY)
        };
        let held = if blocked { PadSet::EMPTY } else { self.held };
        self.world.state::<InputState>().begin_frame(InputFrame {
            held,
            pressed,
            ..Default::default()
        });
        self.world
            .set_time((now_ms - started).max(0.0) as i64, delta.max(0.0));
        self.audio
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .script_ms = (now_ms - started).max(0.0);
        let world = self.world.clone();
        // `HoldsNewBgm` (CStageTransition.cs:129): the target stage's song playback waits for Load/FadeIn,
        // except when the transition reveals gameplay (nothing played there may be delayed against the chart).
        // Set before the frame so the target's activate (the Load step) already plays under the hold.
        let holds_new_bgm = self.switch.as_ref().is_some_and(StageSwitch::holds_new_bgm);
        self.audio
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_song_playback_held(holds_new_bgm);
        let now_s = now_ms / 1000.0;
        let mut frame = match gpu {
            Some(recorder) if tee => Frame::new_gpu_tee(
                recorder,
                &mut self.logical,
                LOGICAL_WIDTH,
                LOGICAL_HEIGHT,
                0.0,
                0.0,
            ),
            Some(recorder) => Frame::new_gpu(recorder, 0.0, 0.0),
            None => Frame::new(&mut self.logical, LOGICAL_WIDTH, LOGICAL_HEIGHT),
        };
        let step_start = std::time::Instant::now();
        let Some(switch) = self.switch.as_mut() else {
            self.step_time += step_start.elapsed();
            self.frames += 1;
            return;
        };
        let outcome = switch.draw_frame(&world, &self._registry, &mut frame, now_s);
        self.step_time += step_start.elapsed();
        self.frames += 1;
        if let StageStep::Exit(request) = outcome {
            self.exit = Some(request);
        }
    }

    /// Aspect-fits the logical frame into `out`, centred, black around it (nearest sampling).
    fn blit(&self, out: &mut [u32], width: usize, height: usize) {
        Self::blit_logical(&self.logical, out, width, height);
    }

    /// The fit of a 1920x1080 logical frame into `out` (shared with the result screen, `lua_result.rs`).
    pub(crate) fn blit_logical(logical: &[u32], out: &mut [u32], width: usize, height: usize) {
        if width == 0 || height == 0 || out.len() < width * height {
            out.fill(0xFF00_0000);
            return;
        }
        // The same fit the GPU present path draws with (`tja_render_gpu::present_fit`).
        let fit = tja_render_gpu::present_fit(
            (LOGICAL_WIDTH as u32, LOGICAL_HEIGHT as u32),
            (width as u32, height as u32),
        );
        let scale = fit.scale;
        let dest_w = fit.width as usize;
        let dest_h = fit.height as usize;
        let left = fit.left as usize;
        let top = fit.top as usize;
        // The letterbox is only painted when the frame does not cover the whole output.
        if !(dest_w == width && dest_h == height && out.len() == width * height) {
            out.fill(0xFF00_0000);
        }
        if scale == 1.0 {
            // 1:1 (the 1920x1080 window): every source pixel maps to itself, so the rows are copied directly.
            for (y, dst_row) in out.chunks_exact_mut(width).take(dest_h).enumerate() {
                let src_row = &logical[y * LOGICAL_WIDTH..(y + 1) * LOGICAL_WIDTH];
                for (dst, &src) in dst_row[left..left + dest_w].iter_mut().zip(src_row) {
                    *dst = src | 0xFF00_0000;
                }
            }
            return;
        }
        // The source column of each destination column is computed once per frame (not per pixel).
        let columns: Vec<usize> = (0..dest_w)
            .map(|x| (((x as f32 + 0.5) / scale) as usize).min(LOGICAL_WIDTH - 1))
            .collect();
        for y in 0..dest_h {
            let sy = (((y as f32 + 0.5) / scale) as usize).min(LOGICAL_HEIGHT - 1);
            let src_row = &logical[sy * LOGICAL_WIDTH..(sy + 1) * LOGICAL_WIDTH];
            let dst_row = &mut out[(top + y) * width + left..(top + y) * width + left + dest_w];
            for (dst, &sx) in dst_row.iter_mut().zip(&columns) {
                *dst = src_row[sx] | 0xFF00_0000;
            }
        }
    }

    /// Why the screen could not start (`LuaDanExit::Failed`): the host logs it and falls back.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The chart the list chose and the audio to play with it, once the stage asked for `Play`.
    pub fn play_request(&self) -> Option<(PathBuf, Option<PathBuf>)> {
        match self.exit.as_ref()?.target {
            ExitTarget::Play => {}
            _ => return None,
        }
        mounted_play_request(&self.world)
    }

    /// The voices the output thread mixes (`lua_sound`). Cloned out so the output never waits on the screen.
    pub fn audio(&self) -> SharedBank {
        self.audio.clone()
    }

    /// Unmounts the running stage when the screen closes (CStageTransition's UnmountActivity:
    /// its Lua `deactivate` runs; the module itself stays loaded for the next screen).
    pub fn close(&mut self) {
        if let Some(switch) = self.switch.as_ref() {
            switch.stage().borrow_mut().deactivate();
        }
    }

    /// Whether the stage crashed (its error is in `notices`).
    pub fn is_crashed(&self) -> bool {
        self.switch
            .as_ref()
            .is_some_and(|switch| switch.stage().borrow().is_crashed())
    }

    /// The frame profile since the previous call, one line: per-frame averages of the stage step, the blit
    /// and the drawing sections (texture, text, bake), with the call counts per frame. Resets the sums.
    pub fn profile_report(&mut self) -> String {
        let frames = self.timed_frames().max(1) as f64;
        let report = self.world.state::<tja_lua::profile::DrawProfile>().take();
        let per_frame_ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0 / frames;
        let per_frame_calls = |calls: u64| calls as f64 / frames;
        let line = format!(
            "step_ms={:.2} blit_ms={:.2} texture_ms={:.2} texture_calls={:.1} text_ms={:.2} text_calls={:.1} bake_ms={:.2} bake_calls={:.1}",
            per_frame_ms(self.step_time),
            per_frame_ms(self.blit_time),
            per_frame_ms(report.texture.0),
            per_frame_calls(report.texture.1),
            per_frame_ms(report.text.0),
            per_frame_calls(report.text.1),
            per_frame_ms(report.bake.0),
            per_frame_calls(report.bake.1),
        );
        self.step_time = std::time::Duration::ZERO;
        self.blit_time = std::time::Duration::ZERO;
        self.reset_timed_frames();
        line
    }

    /// `sounds=<loaded> playing=<n>`: the voices the Lua side has loaded and is playing.
    pub fn sound_summary(&self) -> String {
        let bank = self.audio.lock().unwrap_or_else(|e| e.into_inner());
        let (loaded, playing) = bank.counts();
        format!(
            "sounds={loaded} playing={playing} out_ms={:.1} script_ms={:.1}",
            bank.out_ms(),
            bank.script_ms
        )
    }

    /// Frames drawn since the screen opened.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    fn timed_frames(&self) -> u64 {
        self.frames - self.frames_at_report
    }

    fn reset_timed_frames(&mut self) {
        self.frames_at_report = self.frames;
    }

    /// The errors and notices the Lua side raised since the last call, for the log.
    pub fn notices(&self) -> Vec<String> {
        self.world
            .drain_notices()
            .into_iter()
            .map(|n| format!("{}: {}", n.script, n.message))
            .collect()
    }

    /// The scripts' `debugLog` lines since the last call.
    pub fn logs(&self) -> Vec<String> {
        self.world
            .drain_logs()
            .into_iter()
            .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
            .collect()
    }
}
