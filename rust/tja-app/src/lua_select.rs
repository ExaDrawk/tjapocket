//! The song select hosted by the skin's Lua activity (`song_select_core`), the C# path (LuaActivityWrapper):
//! the activity owns the list, navigation, preview and difficulty select; the host draws it, feeds pads and
//! takes its `update()` answer ("play" once a song is mounted, "cancel" when the player backs out).
//! `select_session` stays the hand-written path for skins without this Lua.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{MultiValue, Value};
use tja_lua::api::config::ConfigStore;
use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet};
use tja_lua::api::songs::SongMountState;
use tja_lua::modules::{ModuleHandle, ModuleStore};
use tja_lua::{ExitRequest, ExitTarget, ModuleRegistry, StageHandle, World};
use tja_render::gpu::GpuFrameRecorder;
use tja_render::Frame;

use crate::lua_dan::{LuaDanScreen, LOGICAL_HEIGHT, LOGICAL_WIDTH};
use crate::lua_process::LuaProcess;
use crate::lua_sound::SharedBank;
use crate::lua_stage::{StageStep, StageSwitch};

/// The frame step the World clock advances by when the host gives no delta (60 fps).
const FRAME_SECONDS: f32 = 1.0 / 60.0;

/// The select activity's `activate` arguments (`song_select_core` Script.lua:391: positional, nil = default).
#[derive(Clone, Copy, Debug)]
pub struct LuaSelectConfig {
    /// Allow the player-count key (nil in C# means true).
    pub allow_player_count: bool,
    /// Force the player count (nil = not forced).
    pub locked_player_count: Option<i64>,
    /// Mount the AI slot onto player 2 (AI battle).
    pub mount_ai_slot_to_p2: bool,
    /// Online lobby: pick the song only, with no difficulty prompt.
    pub song_only: bool,
}

impl Default for LuaSelectConfig {
    fn default() -> Self {
        LuaSelectConfig {
            allow_player_count: true,
            locked_player_count: None,
            mount_ai_slot_to_p2: false,
            song_only: false,
        }
    }
}

/// The folders an open select reads: the skin, the shared `Global` folder, the
/// chart root the list reads, and the app's save file.
#[derive(Clone, Copy, Debug)]
pub struct LuaSelectPaths<'a> {
    pub skin: &'a Path,
    pub global: &'a Path,
    pub songs_root: Option<&'a Path>,
    pub save_path: Option<&'a Path>,
}

/// What the select activity asked the host to do (`update()`'s return value).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LuaSelectExit {
    /// "play": the activity mounted a song (`SONGMOUNT`), the host starts it.
    Play,
    /// "cancel": the player backed out of the select.
    Cancel,
}

/// What a shared-process select still has to do before its activity runs.
enum Pending {
    Load,
    Activate(ModuleHandle),
}

/// `activate(allowPlayerCount, lockedPlayerCount, mountAISlotToP2, songOnly, backgroundMode)` (Script.lua:391).
fn activate_args(
    config: LuaSelectConfig,
) -> (Option<bool>, Option<i64>, Option<bool>, Option<bool>, Value) {
    (
        Some(config.allow_player_count),
        config.locked_player_count,
        Some(config.mount_ai_slot_to_p2),
        Some(config.song_only),
        Value::Nil,
    )
}

fn activate_activity(activity: &ModuleHandle, config: LuaSelectConfig) {
    activity
        .borrow_mut()
        .activate_yieldable(activate_args(config));
}

fn begin_activity(activity: &ModuleHandle, config: LuaSelectConfig) {
    activity.borrow_mut().begin_activate(activate_args(config));
}

/// One open Lua song select. Not `Send` (the World is single-threaded); the JNI layer keeps it behind a lock.
pub struct LuaSelectScreen {
    process: Rc<LuaProcess>,
    world: Rc<World>,
    /// Owns the loaded modules and the activity; the screen only draws through `activity`.
    _registry: ModuleRegistry,
    /// The activity (None while the shared process loads).
    activity: Option<ModuleHandle>,
    pending: Option<Pending>,
    /// The `activate` arguments, kept so `resume` reactivates the same activity after a play.
    config: LuaSelectConfig,
    /// A stage opened over the select (the tower select, `Exit("stage", ...)` or a host switch): while
    /// it runs, the activity is paused and its frame is replaced by the stage's.
    stage_switch: Option<StageSwitch>,
    /// The skin's `_boot` stage while the startup intro runs (CStageStartup's Lua background): the
    /// select activity is only activated once it exits.
    boot: Option<StageHandle>,
    /// The caller asked for the startup intro and it has not run yet.
    boot_requested: bool,
    /// The boot stage's own clock origin (the select's clock starts after it).
    boot_started_ms: Option<f64>,
    audio: SharedBank,
    logical: Vec<u32>,
    /// Time in the activity's step and in the aspect-fit blit, since the last `profile_report`.
    step_time: std::time::Duration,
    blit_time: std::time::Duration,
    frames: u64,
    frames_at_report: u64,
    pending_pressed: PadSet,
    held: PadSet,
    started_ms: Option<f64>,
    last_ms: Option<f64>,
    exit: Option<LuaSelectExit>,
}

impl LuaSelectScreen {
    /// Loads the skin's modules and activates `song_select_core` (the C# `LuaActivityWrapper` activation).
    /// `songs_root` is the chart folder the list reads; `auto_play` is the play's Auto setting.
    pub fn open(
        skin: &Path,
        global: &Path,
        songs_root: Option<&Path>,
        lang: &str,
        auto_play: bool,
    ) -> Result<LuaSelectScreen, String> {
        Self::open_with_config(
            skin,
            global,
            songs_root,
            lang,
            auto_play,
            LuaSelectConfig::default(),
        )
    }

    /// [`LuaSelectScreen::open`] with the activity's `activate` arguments (`LuaSelectConfig`).
    pub fn open_with_config(
        skin: &Path,
        global: &Path,
        songs_root: Option<&Path>,
        lang: &str,
        auto_play: bool,
        activity_config: LuaSelectConfig,
    ) -> Result<LuaSelectScreen, String> {
        Self::open_with_paths(
            LuaSelectPaths {
                skin,
                global,
                songs_root,
                save_path: None,
            },
            lang,
            auto_play,
            activity_config,
        )
    }

    /// [`LuaSelectScreen::open_with_paths`] with `run_boot`: the skin's `_boot` stage runs first.
    pub fn open_with_paths_and_boot(
        paths: LuaSelectPaths,
        lang: &str,
        auto_play: bool,
        activity_config: LuaSelectConfig,
        run_boot: bool,
    ) -> Result<LuaSelectScreen, String> {
        let LuaSelectPaths {
            skin,
            global,
            songs_root,
            save_path,
        } = paths;
        let process = LuaProcess::standalone(skin, global, lang, save_path);
        Self::open_in_process(
            process,
            songs_root,
            auto_play,
            activity_config,
            false,
            run_boot,
        )
    }

    /// [`LuaSelectScreen::open_with_config`] with the app's save file: the Lua data APIs then read and
    /// write the player's save and keep their stores (favorites) beside it instead of the temp folder.
    pub fn open_with_paths(
        paths: LuaSelectPaths,
        lang: &str,
        auto_play: bool,
        activity_config: LuaSelectConfig,
    ) -> Result<LuaSelectScreen, String> {
        let LuaSelectPaths {
            skin,
            global,
            songs_root,
            save_path,
        } = paths;
        let process = LuaProcess::standalone(skin, global, lang, save_path);
        Self::open_in_process(
            process,
            songs_root,
            auto_play,
            activity_config,
            false,
            false,
        )
    }

    /// [`LuaSelectScreen::open_with_paths`] in the process-wide runtime: the modules load once per
    /// process and this screen advances the load and the activity's activate one unit per frame
    /// behind a cover. The caller holds `lua_process::lock`.
    pub fn open_shared_with_paths(
        paths: LuaSelectPaths,
        lang: &str,
        auto_play: bool,
        activity_config: LuaSelectConfig,
    ) -> Result<LuaSelectScreen, String> {
        let LuaSelectPaths {
            skin,
            global,
            songs_root,
            save_path,
        } = paths;
        let process = LuaProcess::acquire(skin, global, lang, save_path);
        Self::open_in_process(process, songs_root, auto_play, activity_config, true, false)
    }

    /// [`LuaSelectScreen::open_shared_with_paths`] with `run_boot`: the skin's `_boot` stage (the
    /// startup intro and first-time menu, CStageStartup's Lua background) runs first and the select
    /// activity is activated when it exits.
    pub fn open_shared_with_paths_and_boot(
        paths: LuaSelectPaths,
        lang: &str,
        auto_play: bool,
        activity_config: LuaSelectConfig,
        run_boot: bool,
    ) -> Result<LuaSelectScreen, String> {
        let LuaSelectPaths {
            skin,
            global,
            songs_root,
            save_path,
        } = paths;
        let process = LuaProcess::acquire(skin, global, lang, save_path);
        Self::open_in_process(
            process,
            songs_root,
            auto_play,
            activity_config,
            true,
            run_boot,
        )
    }

    fn open_in_process(
        process: Rc<LuaProcess>,
        songs_root: Option<&Path>,
        auto_play: bool,
        activity_config: LuaSelectConfig,
        staged: bool,
        run_boot: bool,
    ) -> Result<LuaSelectScreen, String> {
        if let Some(songs) = songs_root.filter(|p| p.is_dir()) {
            process.install_songs(songs);
        }
        let world = process.world.clone();
        let store = world.state::<ConfigStore>();
        store.set_language(&world.env().lang);
        store.set_auto_status(0, auto_play);
        let registry = ModuleRegistry::new(world.clone());
        // The startup intro: only when the skin has the stage and the caller asked for it.
        let boot_requested = run_boot;
        let boot_available = registry.stage("_boot", false).is_some();
        let mut pending = None;
        let activity = if staged {
            if process.is_loaded() {
                if boot_requested && boot_available {
                    // the select waits behind the intro; start_boot() below activates the stage
                    None
                } else {
                    let activity = world
                        .state::<ModuleStore>()
                        .activity("song_select_core", false)
                        .ok_or_else(|| {
                            "song_select_core is not an activity of this skin".to_string()
                        })?;
                    begin_activity(&activity, activity_config);
                    pending = Some(Pending::Activate(activity));
                    None
                }
            } else {
                pending = Some(Pending::Load);
                None
            }
        } else {
            process.run_load_to_end();
            if boot_requested {
                // the intro runs first; its exit activates the select (step_boot)
                None
            } else {
                let activity = world
                    .state::<ModuleStore>()
                    .activity("song_select_core", false)
                    .ok_or_else(|| {
                        "song_select_core is not an activity of this skin".to_string()
                    })?;
                activate_activity(&activity, activity_config);
                // the scan is done: every stage and activity gets `afterSongEnum` (it builds the select's song list)
                registry.propagate_after_song_enum();
                Some(activity)
            }
        };
        let audio = process.audio.clone();
        let mut screen = LuaSelectScreen {
            process,
            world,
            _registry: registry,
            activity,
            pending,
            config: activity_config,
            stage_switch: None,
            boot: None,
            boot_requested,
            boot_started_ms: None,
            audio,
            logical: vec![0; LOGICAL_WIDTH * LOGICAL_HEIGHT],
            step_time: std::time::Duration::ZERO,
            blit_time: std::time::Duration::ZERO,
            frames: 0,
            frames_at_report: 0,
            pending_pressed: PadSet::EMPTY,
            held: PadSet::EMPTY,
            started_ms: None,
            last_ms: None,
            exit: None,
        };
        if screen.boot_requested && screen.pending.is_none() {
            screen.start_boot();
        }
        Ok(screen)
    }

    /// Activates the skin's `_boot` stage (CStageStartup's `LuaBackgroundWrapper`): its intro video
    /// and first-time menu run before the select. Does nothing when the stage is already running.
    fn start_boot(&mut self) {
        if self.boot.is_some() || !self.boot_requested {
            return;
        }
        self.boot_requested = false;
        let Some(stage) = self._registry.stage("_boot", false) else {
            return;
        };
        self.exit = None;
        {
            let mut stage_ref = stage.borrow_mut();
            stage_ref.begin_activate();
            while stage_ref.step_activate().is_some() {}
            stage_ref.finish_activate();
        }
        self.boot = Some(stage);
        self.boot_started_ms = None;
    }

    /// Advances the staged start by one unit. Some(progress) while starting, None when ready.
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
            Pending::Activate(activity) => {
                if activity.borrow_mut().step_activate().is_none() {
                    done = true;
                }
                0.95
            }
        };
        if done {
            match self.pending.take() {
                Some(Pending::Load) => {
                    if self.boot_requested {
                        self.start_boot();
                    }
                    if self.boot.is_none() {
                        if let Some(activity) = self
                            .world
                            .state::<ModuleStore>()
                            .activity("song_select_core", false)
                        {
                            begin_activity(&activity, self.config);
                            self.pending = Some(Pending::Activate(activity));
                        }
                    }
                }
                Some(Pending::Activate(activity)) => {
                    self._registry.propagate_after_song_enum();
                    self.activity = Some(activity);
                }
                None => {}
            }
        }
        Some(progress)
    }

    /// One cover frame while the screen starts (the process load or the activity's activate).
    fn pending_frame(&mut self, gpu: Option<&mut GpuFrameRecorder>, tee: bool) -> bool {
        if self.step_pending().is_none() {
            return false;
        }
        // No Lua-side cover: the process loads behind the app's startup screen.
        let _ = (gpu, tee);
        self.logical.fill(0);
        true
    }

    /// The World the select runs in.
    pub fn world(&self) -> &Rc<World> {
        &self.world
    }

    /// The C# `IgnoreSongUnlockables` config (`tIsSongLocked`, DBSongUnlockables.cs:142): with it set, the
    /// list treats every song as unlocked. The app can wire it to the player's setting; a host test uses it
    /// to reach the difficulty screen without a save full of unlocks.
    pub fn set_ignore_song_unlockables(&self, ignore: bool) {
        self.world
            .state::<ConfigStore>()
            .set_ignore_song_unlockables(ignore);
    }

    /// Whether the startup `_boot` stage is running (the select is not active yet).
    pub fn boot_running(&self) -> bool {
        self.boot.is_some()
    }

    /// The play or result returned: reactivates the same activity instead of rebuilding the screen, so
    /// the list's cursor and state stay (C# keeps `OpenTaiko.latestSongSelect` and
    /// deactivates/activates it, OpenTaiko.cs:45, 1081, 1210-1211). A stage opened over the select is
    /// reactivated instead.
    pub fn resume(&mut self) {
        if self.boot.is_some() {
            return;
        }
        self.exit = None;
        self.pending_pressed = PadSet::EMPTY;
        self.held = PadSet::EMPTY;
        if let Some(switch) = self.stage_switch.as_mut() {
            let mut stage = switch.stage().borrow_mut();
            stage.deactivate();
            stage.activate();
            return;
        }
        // A play from the title's chain left the activity unmounted (open_title): the select is
        // entered again, as C# remounts its stage after a play.
        if self.activity.is_none() {
            if let Some(activity) = self
                .world
                .state::<ModuleStore>()
                .activity("song_select_core", false)
            {
                // The title's stage may have left it active: adopt it instead of activating twice.
                if !activity.borrow().is_active() {
                    activate_activity(&activity, self.config);
                }
                self.activity = Some(activity);
            }
            return;
        }
        let config = self.config;
        if let Some(activity) = self.activity.clone() {
            activity.borrow_mut().deactivate(());
            activate_activity(&activity, config);
        }
    }

    /// Unmounts the activity (and a stage over it) when the screen closes: the modules stay loaded
    /// in the shared process for the next screen (C# keeps the wrappers and deactivates them).
    pub fn close(&mut self) {
        if let Some(boot) = self.boot.take() {
            boot.borrow_mut().deactivate();
        }
        if let Some(switch) = self.stage_switch.as_ref() {
            switch.stage().borrow_mut().deactivate();
        }
        if let Some(activity) = self.activity.clone() {
            activity.borrow_mut().deactivate(());
        }
    }

    /// The voices the output thread mixes (`lua_sound`).
    pub fn audio(&self) -> SharedBank {
        self.audio.clone()
    }

    /// `(loaded, playing)` voices of the skin's sound bank, for diagnostics and tests.
    pub fn audio_counts(&self) -> (usize, usize) {
        self.audio
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .counts()
    }

    /// `(loaded, playing)` voices of one sound group (`SongPreview` is the song preview).
    pub fn audio_group_counts(&self, group: tja_lua::api::sound::SoundGroup) -> (usize, usize) {
        self.audio
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .group_counts(group)
    }

    /// Mixes the playing voices (the device's output does this on its audio thread; a test reads the result).
    pub fn mix_audio(&self, out: &mut [f32]) {
        self.audio
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .mix(out);
    }

    /// The running `song_select_core` activity (diagnostics and tests).
    pub fn activity(&self) -> &ModuleHandle {
        self.activity
            .as_ref()
            .expect("the select's activity is running")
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

    /// A pad went down or up (a press between two renders is kept).
    pub fn pad(&mut self, pad: Pad, down: bool) {
        if down {
            self.held.insert(pad);
            self.pending_pressed.insert(pad);
        } else {
            self.held.remove(pad);
        }
    }

    /// Runs one frame at `now_ms` and draws it into `out` (`width` x `height`, 0xAARRGGBB). Returns the
    /// activity's answer once it gives one.
    pub fn render(
        &mut self,
        out: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
    ) -> Option<LuaSelectExit> {
        if self.exit.is_none() {
            let step_start = std::time::Instant::now();
            if self.pending_frame(None, false) {
                // the cover is drawn; blit it below
            } else if self.stage_switch.is_some() {
                self.step_stage(now_ms, None, false);
            } else {
                self.step(now_ms, None, false);
            }
            self.step_time += step_start.elapsed();
        }
        let blit_start = std::time::Instant::now();
        LuaDanScreen::blit_logical(&self.logical, out, width, height);
        self.blit_time += blit_start.elapsed();
        self.frames += 1;
        self.exit
    }

    /// One frame recorded for the GPU present path: no CPU frame and no blit.
    pub fn render_gpu(
        &mut self,
        recorder: &mut GpuFrameRecorder,
        now_ms: f64,
    ) -> Option<LuaSelectExit> {
        if self.exit.is_none() {
            if self.pending_frame(Some(recorder), false) {
                return None;
            }
            if self.stage_switch.is_some() {
                self.step_stage(now_ms, Some(recorder), false);
            } else {
                self.step(now_ms, Some(recorder), false);
            }
        }
        self.exit
    }

    /// One frame that also records its drawing into `recorder` (GPU parity tests):
    /// the drawing runs once and feeds the CPU logical frame and the GPU list.
    pub fn render_tee(
        &mut self,
        recorder: &mut GpuFrameRecorder,
        out: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
    ) -> Option<LuaSelectExit> {
        if self.exit.is_none() && !self.pending_frame(Some(recorder), true) {
            if self.stage_switch.is_some() {
                self.step_stage(now_ms, Some(recorder), true);
            } else {
                self.step(now_ms, Some(recorder), true);
            }
        }
        LuaDanScreen::blit_logical(&self.logical, out, width, height);
        self.exit
    }

    /// The logical frame last drawn (`render_tee` parity tests).
    pub fn logical(&self) -> &[u32] {
        &self.logical
    }

    /// The frame profile since the previous call, one line: per-frame averages of the step, the blit
    /// and the drawing sections (texture, text, bake), with the call counts per frame. Resets the sums.
    pub fn profile_report(&mut self) -> String {
        let frames = (self.frames - self.frames_at_report).max(1) as f64;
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
        self.frames_at_report = self.frames;
        line
    }

    /// Opens a stage over the select (`Exit("stage", name)`'s part, LuaStageWrapper.cs:154-171): the
    /// switch runs under `transition` (None: the default), and the stage's `Exit("title")` comes back
    /// to the select instead of leaving the screen. False when the skin has no such stage.
    pub fn switch_stage(&mut self, name: &str, transition: Option<&str>) -> bool {
        let Some(next) = self._registry.stage(name, false) else {
            return false;
        };
        let request = ExitRequest {
            from: self
                .activity
                .as_ref()
                .map(|activity| activity.borrow().name.clone())
                .unwrap_or_default(),
            from_global: false,
            target: ExitTarget::Stage(name.to_string()),
            transition: transition.map(str::to_string),
        };
        let now_s = self.last_ms.unwrap_or(0.0) / 1000.0;
        self.stage_switch = Some(StageSwitch::begin_into(&self.world, next, &request, now_s));
        true
    }

    /// The stage running over the select, if one is.
    pub fn stage_name(&self) -> Option<String> {
        self.stage_switch.as_ref().map(StageSwitch::stage_name)
    }

    fn step_stage(&mut self, now_ms: f64, gpu: Option<&mut GpuFrameRecorder>, tee: bool) {
        let started = *self.started_ms.get_or_insert(now_ms);
        let delta = match self.last_ms {
            Some(last) => ((now_ms - last) / 1000.0) as f32,
            None => FRAME_SECONDS,
        };
        self.last_ms = Some(now_ms);
        let switch = self.stage_switch.as_mut().expect("a stage is running");
        // `BlocksInput` (CStageTransition.cs:132): no input during the fade-in, so a press is kept for after it
        let blocked = switch.blocks_input();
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
        let holds_new_bgm = switch.holds_new_bgm();
        self.audio
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_song_playback_held(holds_new_bgm);
        let world = self.world.clone();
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
        frame.pixels.fill(0);
        let step = switch.draw_frame(&world, &self._registry, &mut frame, now_ms / 1000.0);
        if let StageStep::Exit(request) = step {
            self.handle_stage_exit(request, now_ms);
        }
    }

    /// The exit of the stage chain: `Play` plays. `Exit("title")` goes back to `_title` (C#
    /// `BackToTitle` remounts it, OpenTaiko.cs:1061-1067), or to the select when one is running under
    /// the stage. A legacy target or a missing stage falls back the same way.
    fn handle_stage_exit(&mut self, request: ExitRequest, now_ms: f64) {
        crate::debug_log::log("TjaLuaStage", &format!("stage exit {:?}", request.target));
        if matches!(request.target, ExitTarget::Play) {
            self.exit = Some(LuaSelectExit::Play);
            return;
        }
        let back_to_title = matches!(request.target, ExitTarget::Title);
        if let Some(switch) = self.stage_switch.take() {
            switch.stage().borrow_mut().deactivate();
        }
        self.audio
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .set_song_playback_held(false);
        if self.activity.is_some() {
            // A stage opened over the running select (the tower select): the select takes over.
            return;
        }
        if back_to_title && self.start_title(now_ms) {
            return;
        }
        self.exit = Some(LuaSelectExit::Cancel);
    }

    /// One frame of the `_boot` stage (its own clock from the moment it started). On its exit the
    /// stage is deactivated and `_title` (C#'s next stage) or the select activity starts.
    fn step_boot(&mut self, now_ms: f64, gpu: Option<&mut GpuFrameRecorder>, tee: bool) {
        let started = *self.boot_started_ms.get_or_insert(now_ms);
        let delta = match self.last_ms {
            Some(last) => ((now_ms - last) / 1000.0) as f32,
            None => FRAME_SECONDS,
        };
        self.last_ms = Some(now_ms);
        let pressed = std::mem::replace(&mut self.pending_pressed, PadSet::EMPTY);
        self.world.state::<InputState>().begin_frame(InputFrame {
            held: self.held,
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
        frame.pixels.fill(0);
        let exit = {
            let stage = self.boot.as_ref().expect("the boot stage runs");
            let mut stage = stage.borrow_mut();
            world.scope_frame(&mut frame, || stage.draw_frame())
        };
        // The script's trace lines (the video clock record) go to the debug log, not to a notice.
        // `debug_log` is a no-op unless the app enabled it (debug builds), so this costs nothing.
        for line in world.drain_logs() {
            crate::debug_log::log("TjaLuaBoot", &line);
        }
        if exit.is_none() {
            return;
        }
        if let Some(stage) = self.boot.take() {
            stage.borrow_mut().deactivate();
        }
        // The next screen starts its own clock (the boot time does not carry over).
        self.started_ms = None;
        self.last_ms = None;
        self._registry.propagate_after_song_enum();
        // C#: the boot's `Exit("title")` mounts `_title` (OpenTaiko.cs:1061-1067); without one the
        // select opens directly, as before.
        if self.start_title(now_ms) {
            return;
        }
        if self.activity.is_none() {
            if let Some(activity) = self
                .world
                .state::<ModuleStore>()
                .activity("song_select_core", false)
            {
                activate_activity(&activity, self.config);
                self.activity = Some(activity);
            }
        }
    }

    /// Runs the skin's `_title` stage (C# `UnmountAndChangeLuaStageOrError("_title", ...)`,
    /// OpenTaiko.cs:1064): the main menu, whose entries `Exit("stage", ...)` into the select, the dan
    /// list and the rest. False when the skin has no `_title` (the select then opens directly).
    fn start_title(&mut self, now_ms: f64) -> bool {
        if self.stage_switch.is_some() {
            return true;
        }
        let Some(title) = self._registry.stage("_title", false) else {
            return false;
        };
        let request = ExitRequest {
            from: String::new(),
            from_global: false,
            target: ExitTarget::Title,
            transition: None,
        };
        self.stage_switch = Some(StageSwitch::begin_into(
            &self.world,
            title,
            &request,
            now_ms / 1000.0,
        ));
        crate::debug_log::log("TjaLuaStage", "start _title");
        true
    }

    fn step(&mut self, now_ms: f64, gpu: Option<&mut GpuFrameRecorder>, tee: bool) {
        if self.boot.is_some() {
            self.step_boot(now_ms, gpu, tee);
            return;
        }
        let started = *self.started_ms.get_or_insert(now_ms);
        let delta = match self.last_ms {
            Some(last) => ((now_ms - last) / 1000.0) as f32,
            None => FRAME_SECONDS,
        };
        self.last_ms = Some(now_ms);
        let pressed = std::mem::replace(&mut self.pending_pressed, PadSet::EMPTY);
        self.world.state::<InputState>().begin_frame(InputFrame {
            held: self.held,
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
        let Some(activity) = self.activity.clone() else {
            return;
        };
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
        frame.pixels.fill(0);
        let answer = world.scope_frame(&mut frame, || {
            let answer = activity.borrow_mut().update(MultiValue::new());
            activity.borrow_mut().draw(MultiValue::new());
            answer
        });
        // `update()` returns "play" once a song is mounted, "cancel" when the player backs out (Script.lua:11-14)
        if let Some(values) = answer {
            match values.front() {
                Some(Value::String(text)) if text.as_bytes() == b"play" => {
                    self.exit = Some(LuaSelectExit::Play)
                }
                Some(Value::String(text)) if text.as_bytes() == b"cancel" => {
                    // C# regular_song_select Script.lua:29 hands a cancel to the title
                    // (`Exit("title", nil, "pill_clouds_back")`), which the main loop remounts
                    // (OpenTaiko.cs:1061-1067). Without a `_title` stage the screen leaves instead,
                    // so a 0.5-format skin keeps its hand-written select.
                    if !self.open_title(now_ms) {
                        self.exit = Some(LuaSelectExit::Cancel);
                    }
                }
                _ => {}
            }
        }
    }

    /// Unmounts the select activity and runs the skin's `_title` stage: what a cancel does in C#
    /// (`regular_song_select` Script.lua:29 `Exit("title")`, `_title` remounted at
    /// OpenTaiko.cs:1061-1067). False when the skin has no `_title`, so the caller leaves the screen.
    fn open_title(&mut self, now_ms: f64) -> bool {
        if self.stage_switch.is_some() || self._registry.stage("_title", false).is_none() {
            return false;
        }
        // C# unmounts the song select stage on its way to the title; the activity is deactivated so
        // the title's own stage chain is the only one running.
        if let Some(activity) = self.activity.take() {
            activity.borrow_mut().deactivate(());
        }
        let started = self.start_title(now_ms);
        crate::debug_log::log(
            "TjaLuaStage",
            &format!("select cancel -> title started={started}"),
        );
        started
    }

    /// The course the activity mounted for player 1 (`SONGMOUNT:ChosenDifficulty`), once it answered
    /// `Play`: 0..4 for a regular chart, the gameplay's dan course 5 for a `DANBUILDER` dan (the Lua
    /// difficulty index is 6, `songs.rs` `DAN_DIFFICULTY`; the game activity keys dan on 5).
    pub fn play_course(&self) -> Option<i32> {
        if self.exit != Some(LuaSelectExit::Play) {
            return None;
        }
        let state = self.world.state::<SongMountState>();
        let difficulty = state.chosen_difficulty(0);
        Some(if state.chosen_dan_builder().is_some() {
            5
        } else {
            difficulty
        })
    }

    /// The chart the activity mounted, once it answered `Play` (`SONGMOUNT:ChosenSongNode`), as the
    /// dan list reads it: a `DANBUILDER` dan is published and plays under the sentinel path.
    pub fn play_request(&self) -> Option<(PathBuf, Option<PathBuf>)> {
        if self.exit != Some(LuaSelectExit::Play) {
            return None;
        }
        crate::lua_dan::mounted_play_request(&self.world)
    }
}
