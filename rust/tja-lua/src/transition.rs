//! `CStageTransition`: FadeOut → Load → FadeIn driven by a Transitions/ module.
//!
//! The port is a pure state machine: [`TransitionRunner`] never reads a clock, never draws and never
//! loads on its own. The host passes the current time, draws the outgoing/target stage through
//! [`TransitionHost`], supplies the load as a [`LoadStep`], and receives the transition's visuals
//! through [`TransitionEffect`] (the Lua callbacks `fadeOut(t)` / `loading(progress, elapsed)` /
//! `fadeIn(t)`). Rules are taken from `OpenTaiko/src/Stages/11.Transition/CStageTransition.cs`.

use std::rc::Rc;

use mlua::{Lua, Value};

use crate::lifecycle::{ExitRequest, StageHandle};
use crate::modules::{ModuleHandle, ModuleStore};
use crate::world::World;

/// `CStageTransition.DefaultFadeSeconds` (CStageTransition.cs:89).
pub const DEFAULT_FADE_SECONDS: f64 = 0.5;
/// `CStageTransition.LoadingScreenDelaySeconds` (:90): a shorter load never shows the loading screen.
pub const LOADING_SCREEN_DELAY_SECONDS: f64 = 0.5;
/// `CStageTransition.SettleSeconds` (:91): the cover stays up this long after the load finished.
pub const SETTLE_SECONDS: f64 = 0.2;
/// `CStageTransition.ActivateBarSpan` (:93): source fills 0..0.8 of the bar, asset drain 0.8..1.
pub const ACTIVATE_BAR_SPAN: f32 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionPhase {
    Idle,
    FadeOut,
    Load,
    FadeIn,
}

/// What one [`TransitionRunner::draw`] did (`CStageTransition.Draw`'s return value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionResult {
    /// Still transitioning.
    Continue,
    /// Finished: the host swaps its current stage to the target.
    Done,
    /// The load was canceled and there is nowhere to go back to (:240-242).
    Canceled,
}

/// `LoadStatus` (Async/IStepLoad.cs:6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    More,
    Done,
    Canceled,
}

/// `IStepLoad`: one slice of work per frame, reporting 0..1 progress.
pub trait LoadStep {
    fn step(&mut self) -> (LoadStatus, f32);
}

/// The transition's Lua visuals (`LuaTransitionWrapper.FadeOut/Loading/FadeIn`).
pub trait TransitionEffect {
    /// The transition's `FADE_OUT_SECONDS`, else the default (:96).
    fn fade_out_seconds(&self) -> f64 {
        DEFAULT_FADE_SECONDS
    }
    /// The transition's `FADE_IN_SECONDS`, else the default (:97).
    fn fade_in_seconds(&self) -> f64 {
        DEFAULT_FADE_SECONDS
    }
    fn fade_out(&mut self, t: f64);
    fn loading(&mut self, progress: f32, elapsed: f64);
    fn fade_in(&mut self, t: f64);
}

/// A transition without a Lua script: the default durations and no visuals (the legacy fade).
impl TransitionEffect for () {
    fn fade_out(&mut self, _t: f64) {}
    fn loading(&mut self, _progress: f32, _elapsed: f64) {}
    fn fade_in(&mut self, _t: f64) {}
}

/// The stages behind the cover, drawn by the host each frame.
pub trait TransitionHost {
    /// Draw the outgoing stage (`_outgoing?.Draw()`). `true` when it asked to leave early
    /// (a non-Continuation return), which ends the fade-out at once.
    fn draw_outgoing(&mut self) -> bool;
    /// Draw the target stage (`Target?.Draw()`), same contract.
    fn draw_target(&mut self) -> bool;
    /// The outgoing stage is fully covered and unmounted (:193).
    fn unmount_outgoing(&mut self) {}
    /// A canceled load has a place to go back to: mount it as the new target (:227-232).
    fn mount_cancel_target(&mut self) -> bool {
        false
    }
}

/// `TransitionOptions` (CStageTransition.cs:8-14), minus the asset phase this port has no async
/// loader for (textures load synchronously, so `AssetFraction` is always 1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransitionOptions {
    /// Song load: the load source owns the bar + the screen shows immediately (:10-11).
    pub loader_drives_bar: bool,
    /// Song load into gameplay: the host draws the note chips through the load and fade-in (:12).
    pub reveals_gameplay: bool,
}

/// `CLoadingProgress`'s smoothing state (Common/CLoadingProgress.cs): a monotonic raw target eased
/// toward by [`CLoadingProgress::tick`].
#[derive(Debug, Clone, Copy, Default)]
struct CLoadingProgress {
    target: f32,
    display: f32,
}

impl CLoadingProgress {
    fn begin(&mut self) {
        *self = CLoadingProgress::default();
    }
    /// Monotonic: never moves the bar backwards (:77-82).
    fn report(&mut self, p: f32) {
        let p = p.clamp(0.0, 1.0);
        if p > self.target {
            self.target = p;
        }
    }
    /// One frame of easing + a 3 %/s crawl, `delta_ms` clamped to 100 (:50-63).
    fn tick(&mut self, delta_ms: f64) {
        let dt = (delta_ms.clamp(0.0, 100.0) as f32) / 1000.0;
        let target = self.target;
        self.display += (target - self.display) * (1.0 - (-8.0 * dt).exp());
        let crawl = 0.03 * dt;
        if self.display < target {
            self.display = target.min(self.display + crawl);
        }
        self.display = self.display.clamp(0.0, 1.0);
    }
    fn end(&mut self) {
        self.target = 1.0;
    }
}

/// `CStageTransition` (CStageTransition.cs:85-308) as a time-driven state machine.
pub struct TransitionRunner {
    phase: TransitionPhase,
    load: Option<Box<dyn LoadStep>>,
    loader_drives_bar: bool,
    reveals_gameplay: bool,
    phase_start: f64,
    load_start: f64,
    source_progress: f32,
    source_done: bool,
    /// `_loadDone`: when the load finished; `None` while it runs (:107).
    load_done_at: Option<f64>,
    fade_in_first_frame: bool,
    last_tick: Option<f64>,
    bar: CLoadingProgress,
    canceled: bool,
    target_left_early: bool,
}

crate::single_thread!(TransitionRunner);

impl Default for TransitionRunner {
    fn default() -> Self {
        TransitionRunner::new()
    }
}

impl TransitionRunner {
    pub fn new() -> TransitionRunner {
        TransitionRunner {
            phase: TransitionPhase::Idle,
            load: None,
            loader_drives_bar: false,
            reveals_gameplay: false,
            phase_start: 0.0,
            load_start: 0.0,
            source_progress: 0.0,
            source_done: false,
            load_done_at: None,
            fade_in_first_frame: false,
            last_tick: None,
            bar: CLoadingProgress::default(),
            canceled: false,
            target_left_early: false,
        }
    }

    /// `CStageTransition.Begin`: `load == None` reveals an already-mounted target (:149-174).
    pub fn begin(&mut self, now: f64, load: Option<Box<dyn LoadStep>>, options: TransitionOptions) {
        self.load = load;
        self.loader_drives_bar = options.loader_drives_bar;
        self.reveals_gameplay = options.reveals_gameplay;
        self.phase = TransitionPhase::FadeOut;
        self.phase_start = now;
        self.load_start = now;
        self.source_progress = 0.0;
        self.source_done = false;
        self.load_done_at = None;
        self.fade_in_first_frame = false;
        self.last_tick = None;
        self.bar.begin();
        self.canceled = false;
        self.target_left_early = false;
    }

    pub fn phase(&self) -> TransitionPhase {
        self.phase
    }
    pub fn is_idle(&self) -> bool {
        self.phase == TransitionPhase::Idle
    }
    /// Set when a load was canceled with nowhere to go back to (:240).
    pub fn canceled(&self) -> bool {
        self.canceled
    }
    /// `TargetDrawLoopReturnValue != null`: the target asked to leave during the fade-in.
    pub fn target_left_early(&self) -> bool {
        self.target_left_early
    }
    /// `RevealingGameplay` (:125).
    pub fn revealing_gameplay(&self) -> bool {
        self.reveals_gameplay && self.phase == TransitionPhase::FadeIn
    }
    /// `BlocksInput` (:132): no input until the fade-in ends, except when it reveals gameplay.
    pub fn blocks_input(&self) -> bool {
        self.phase == TransitionPhase::FadeIn && !self.reveals_gameplay
    }
    /// The eased bar value the transition drew last (`CLoadingProgress.DisplayProgress`).
    pub fn progress(&self) -> f32 {
        self.bar.display
    }

    /// One frame of the transition (`CStageTransition.Draw`).
    pub fn draw(
        &mut self,
        now: f64,
        host: &mut dyn TransitionHost,
        effect: &mut dyn TransitionEffect,
    ) -> TransitionResult {
        match self.phase {
            TransitionPhase::Idle => TransitionResult::Continue,

            TransitionPhase::FadeOut => {
                let end_early = host.draw_outgoing();
                let t = if end_early {
                    1.0
                } else {
                    fraction(now - self.phase_start, effect.fade_out_seconds())
                };
                effect.fade_out(t);
                if t >= 1.0 {
                    host.unmount_outgoing();
                    self.load_start = now;
                    if self.load.is_none() {
                        // nothing to load → reveal the already-mounted target
                        self.phase = TransitionPhase::FadeIn;
                        self.phase_start = self.load_start;
                        self.fade_in_first_frame = true;
                    } else {
                        self.bar.begin();
                        self.last_tick = None;
                        self.phase = TransitionPhase::Load;
                    }
                }
                TransitionResult::Continue
            }

            TransitionPhase::Load => {
                // the transition draws the bar itself, so it ticks the smoothing (:215-219)
                if let Some(last) = self.last_tick {
                    self.bar.tick((now - last) * 1000.0);
                }
                self.last_tick = Some(now);

                let mut more = false;
                let mut load_canceled = false;
                if self.load_done_at.is_none() {
                    if let Some(load) = self.load.as_mut() {
                        let (status, progress) = load.step();
                        match status {
                            LoadStatus::Canceled => load_canceled = true,
                            LoadStatus::Done => {
                                self.source_progress = 1.0;
                                self.source_done = true;
                            }
                            LoadStatus::More => {
                                self.source_progress = progress;
                                more = true;
                            }
                        }
                    }
                }

                if load_canceled {
                    self.load = None;
                    self.bar.end();
                    self.reveals_gameplay = false;
                    if host.mount_cancel_target() {
                        // back where the player came from, revealed like any arrival
                        self.phase = TransitionPhase::FadeIn;
                        self.phase_start = now;
                        self.fade_in_first_frame = true;
                        return TransitionResult::Continue;
                    }
                    self.canceled = true;
                    self.phase = TransitionPhase::Idle;
                    return TransitionResult::Canceled;
                }

                if self.loader_drives_bar {
                    // the loader reports the raw target; the transition draws the eased value
                    effect.loading(self.bar.display, now - self.load_start);
                } else {
                    let bar = if self.source_done {
                        ACTIVATE_BAR_SPAN + (1.0 - ACTIVATE_BAR_SPAN) * 1.0
                    } else {
                        ACTIVATE_BAR_SPAN * self.source_progress
                    };
                    self.bar.report(bar);
                    let elapsed = now - self.load_start;
                    if elapsed > LOADING_SCREEN_DELAY_SECONDS {
                        effect.loading(self.bar.display, elapsed);
                    } else {
                        // anti-blink: a short load holds the full cover instead of flashing a bar
                        effect.fade_out(1.0);
                    }
                }

                if !more && self.load_done_at.is_none() {
                    self.load = None;
                    self.load_done_at = Some(now);
                }
                if let Some(done) = self.load_done_at {
                    if now - done >= SETTLE_SECONDS {
                        self.phase = TransitionPhase::FadeIn;
                        self.phase_start = now;
                        self.fade_in_first_frame = true;
                        self.bar.end();
                    }
                }
                TransitionResult::Continue
            }

            TransitionPhase::FadeIn => {
                let end_early = host.draw_target();
                if end_early {
                    self.target_left_early = true;
                }
                // the target's first draw may be slow: the clock starts after it, cover still up (:272-277)
                if self.fade_in_first_frame {
                    self.fade_in_first_frame = false;
                    self.phase_start = now;
                }
                let t = if end_early {
                    1.0
                } else {
                    fraction(now - self.phase_start, effect.fade_in_seconds())
                };
                effect.fade_in(t);
                if t >= 1.0 {
                    self.phase = TransitionPhase::Idle;
                    return TransitionResult::Done;
                }
                TransitionResult::Continue
            }
        }
    }

    /// `CStageTransition.Finish` (:291-308): whether the target is leaving (it already left early, or
    /// the load was canceled) so its held music must be dropped rather than released.
    pub fn finish(&mut self) -> bool {
        let target_leaving = self.canceled || self.target_left_early;
        self.load = None;
        self.loader_drives_bar = false;
        self.reveals_gameplay = false;
        self.canceled = false;
        self.target_left_early = false;
        self.phase = TransitionPhase::Idle;
        self.fade_in_first_frame = false;
        self.load_done_at = None;
        self.source_done = false;
        self.source_progress = 0.0;
        self.last_tick = None;
        self.bar = CLoadingProgress::default();
        target_leaving
    }
}

/// `elapsed / seconds` clamped to 0..1 (C# `Math.Clamp(Elapsed(..) / Seconds, 0, 1)`).
fn fraction(elapsed: f64, seconds: f64) -> f64 {
    if seconds > 0.0 {
        (elapsed / seconds).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

// ---- Lua transitions -------------------------------------------------------------------------

/// A loaded Transitions/ module as the runner's [`TransitionEffect`]
/// (`LuaTransitionWrapper` + `CLuaTransitionScript`).
pub struct LuaTransition {
    module: Option<ModuleHandle>,
    fade_out_seconds: Option<f64>,
    fade_in_seconds: Option<f64>,
}

crate::single_thread!(LuaTransition);

impl LuaTransition {
    /// `LuaTransitionWrapper.Get`: the named transition, else `default`, else none
    /// (LuaTransitionWrapper.cs:25-30); the skin's first unless `prefer_global`.
    pub fn get(world: &Rc<World>, name: Option<&str>, prefer_global: bool) -> LuaTransition {
        let module = world.state::<ModuleStore>().transition(name, prefer_global);
        let (fade_out_seconds, fade_in_seconds) = match &module {
            Some(m) => read_durations(m),
            None => (None, None),
        };
        LuaTransition {
            module,
            fade_out_seconds,
            fade_in_seconds,
        }
    }

    pub fn has_script(&self) -> bool {
        self.module.is_some()
    }

    fn call(&self, name: &str, args: impl mlua::IntoLuaMulti) {
        let Some(module) = &self.module else { return };
        // a transition never calls itself back; if it is somehow running, skip rather than panic
        let Ok(mut module) = module.try_borrow_mut() else {
            return;
        };
        module.vm.call(name, args);
    }
}

impl TransitionEffect for LuaTransition {
    fn fade_out_seconds(&self) -> f64 {
        self.fade_out_seconds.unwrap_or(DEFAULT_FADE_SECONDS)
    }
    fn fade_in_seconds(&self) -> f64 {
        self.fade_in_seconds.unwrap_or(DEFAULT_FADE_SECONDS)
    }
    fn fade_out(&mut self, t: f64) {
        self.call("fadeOut", t);
    }
    fn loading(&mut self, progress: f32, elapsed: f64) {
        self.call("loading", (f64::from(progress), elapsed));
    }
    fn fade_in(&mut self, t: f64) {
        self.call("fadeIn", t);
    }
}

/// `CLuaTransitionScript.ReadSeconds`: a positive top-level number (or numeric string), read once
/// when the module is created (:40-55).
fn read_durations(module: &ModuleHandle) -> (Option<f64>, Option<f64>) {
    let Ok(module) = module.try_borrow() else {
        return (None, None);
    };
    let lua: &Lua = &module.vm.lua;
    (
        read_seconds(lua, "FADE_OUT_SECONDS"),
        read_seconds(lua, "FADE_IN_SECONDS"),
    )
}

fn read_seconds(lua: &Lua, name: &str) -> Option<f64> {
    let value = match lua.globals().get::<Value>(name) {
        Ok(value) => value,
        Err(_) => return None,
    };
    let seconds = match value {
        Value::Integer(i) => i as f64,
        Value::Number(n) => n,
        Value::String(s) => s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok())?,
        _ => return None,
    };
    if seconds > 0.0 {
        Some(seconds)
    } else {
        None
    }
}

// ---- stage host + load step ---------------------------------------------------------------------

/// `StageActivateStep` (:18-33): activate a Lua stage incrementally as the load.
pub struct StageLoad {
    stage: StageHandle,
    begun: bool,
    finished: bool,
}

crate::single_thread!(StageLoad);

impl StageLoad {
    pub fn new(stage: StageHandle) -> StageLoad {
        StageLoad {
            stage,
            begun: false,
            finished: false,
        }
    }
}

impl LoadStep for StageLoad {
    fn step(&mut self) -> (LoadStatus, f32) {
        if self.finished {
            return (LoadStatus::Done, 1.0);
        }
        if !self.begun {
            self.begun = true;
            match self.stage.try_borrow_mut() {
                Ok(mut stage) => stage.begin_activate(),
                Err(_) => return (LoadStatus::Done, 1.0),
            }
        }
        let progress = self
            .stage
            .try_borrow_mut()
            .ok()
            .and_then(|mut stage| stage.step_activate());
        match progress {
            Some(progress) => (LoadStatus::More, progress),
            None => {
                if let Ok(mut stage) = self.stage.try_borrow_mut() {
                    stage.finish_activate();
                }
                self.finished = true;
                (LoadStatus::Done, 1.0)
            }
        }
    }
}

/// The stages of a transition as [`TransitionHost`]: draws them with their own update/draw rules and
/// keeps the exit a stage requested while it was being drawn.
pub struct StageTransitionHost {
    pub outgoing: Option<StageHandle>,
    pub target: Option<StageHandle>,
    pub cancel_target: Option<StageHandle>,
    pending_exit: Option<ExitRequest>,
}

crate::single_thread!(StageTransitionHost);

impl StageTransitionHost {
    pub fn new(outgoing: Option<StageHandle>, target: StageHandle) -> StageTransitionHost {
        StageTransitionHost {
            outgoing,
            target: Some(target),
            cancel_target: None,
            pending_exit: None,
        }
    }

    /// The exit a stage asked for while the transition drew it.
    pub fn take_exit(&mut self) -> Option<ExitRequest> {
        self.pending_exit.take()
    }
}

impl StageTransitionHost {
    /// One frame of a stage (`LuaStageWrapper.Draw`); the exit it requested ends its part at once.
    fn draw(stage: &Option<StageHandle>) -> Option<ExitRequest> {
        let stage = stage.as_ref()?;
        let mut stage = stage.try_borrow_mut().ok()?;
        stage.draw_frame()
    }
}

impl TransitionHost for StageTransitionHost {
    fn draw_outgoing(&mut self) -> bool {
        let exit = Self::draw(&self.outgoing);
        let left = exit.is_some();
        if exit.is_some() {
            self.pending_exit = exit;
        }
        left
    }

    fn draw_target(&mut self) -> bool {
        let exit = Self::draw(&self.target);
        let left = exit.is_some();
        if exit.is_some() {
            self.pending_exit = exit;
        }
        left
    }

    fn unmount_outgoing(&mut self) {
        // `UnmountActivity(_outgoing)` (CStageTransition.cs:193): the stage leaves and its Lua deactivate runs
        if let Some(outgoing) = self.outgoing.take() {
            if let Ok(mut stage) = outgoing.try_borrow_mut() {
                stage.deactivate();
            }
        }
    }

    fn mount_cancel_target(&mut self) -> bool {
        match self.cancel_target.take() {
            Some(cancel) => {
                self.target = Some(cancel);
                true
            }
            None => false,
        }
    }
}
