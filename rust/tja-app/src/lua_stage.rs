//! The stage-switch machinery shared by the Lua screens (`lua_dan.rs`, `lua_select.rs`): a running
//! stage, the `Exit("stage", name)` jump under its Transitions/ module, and CStageTransition's
//! FadeOut → Load → FadeIn (LuaStageWrapper.cs:154-171, CStageTransition.cs:85-288).

use std::rc::Rc;

use tja_lua::transition::{
    LuaTransition, StageLoad, StageTransitionHost, TransitionOptions, TransitionPhase,
    TransitionResult, TransitionRunner,
};
use tja_lua::{ExitRequest, ExitTarget, ModuleRegistry, StageHandle, World};
use tja_render::Frame;

/// A stage switch running under a Transitions/ module, with the outgoing and target stages drawn
/// behind the cover.
struct ActiveTransition {
    runner: TransitionRunner,
    effect: LuaTransition,
    host: StageTransitionHost,
}

/// One frame's result before the exit is resolved.
enum StepOutcome {
    Stage(Option<ExitRequest>),
    Transition(TransitionResult),
}

/// What the switch reports to its owner after a frame.
pub(crate) enum StageStep {
    /// Still running (or switching to another stage).
    Continue,
    /// The stage asked for something the switch does not handle (`Play`, `Title`, a missing stage, ...).
    Exit(ExitRequest),
}

/// A running stage plus any switch in progress. The owner draws it and decides what a reported exit means.
pub(crate) struct StageSwitch {
    stage: StageHandle,
    transition: Option<ActiveTransition>,
}

impl StageSwitch {
    pub fn new(stage: StageHandle) -> StageSwitch {
        StageSwitch {
            stage,
            transition: None,
        }
    }

    /// Starts a switch into `next` with no outgoing stage: the caller was not a stage (the select's activity).
    pub fn begin_into(
        world: &Rc<World>,
        next: StageHandle,
        request: &ExitRequest,
        now_s: f64,
    ) -> StageSwitch {
        let mut switch = StageSwitch {
            stage: next,
            transition: None,
        };
        let target = switch.stage.clone();
        switch.begin_transition(world, target, request, now_s, None);
        switch
    }

    pub fn stage(&self) -> &StageHandle {
        &self.stage
    }

    pub fn stage_name(&self) -> String {
        self.stage.borrow().name.clone()
    }

    /// `BlocksInput` (CStageTransition.cs:132): no input during the fade-in.
    pub fn blocks_input(&self) -> bool {
        self.transition
            .as_ref()
            .is_some_and(|active| active.runner.blocks_input())
    }

    /// `HoldsNewBgm` (CStageTransition.cs:129): the target's song playback waits for Load/FadeIn,
    /// except when the transition reveals gameplay.
    pub fn holds_new_bgm(&self) -> bool {
        self.transition.as_ref().is_some_and(|active| {
            matches!(
                active.runner.phase(),
                TransitionPhase::Load | TransitionPhase::FadeIn
            ) && !active.runner.revealing_gameplay()
        })
    }

    /// Draws one frame of the stage (or of the running transition) and resolves its exit.
    /// `now_s` is the host clock in seconds.
    pub fn draw_frame(
        &mut self,
        world: &Rc<World>,
        registry: &ModuleRegistry,
        frame: &mut Frame,
        now_s: f64,
    ) -> StageStep {
        let transition = self.transition.as_mut();
        let stage = self.stage.clone();
        let outcome = world.scope_frame(frame, || match transition {
            Some(active) => StepOutcome::Transition(active.runner.draw(
                now_s,
                &mut active.host,
                &mut active.effect,
            )),
            None => StepOutcome::Stage(stage.borrow_mut().draw_frame()),
        });
        match outcome {
            StepOutcome::Stage(Some(request)) => self.handle_exit(world, registry, request, now_s),
            StepOutcome::Stage(None) | StepOutcome::Transition(TransitionResult::Continue) => {
                StageStep::Continue
            }
            StepOutcome::Transition(TransitionResult::Done) => {
                // C#: the main loop swaps to the (already mounted) Target once Draw returns 1 (:280-283)
                let (target, pending) = match self.transition.take() {
                    Some(mut active) => (active.host.target.take(), active.host.take_exit()),
                    None => (None, None),
                };
                if let Some(target) = target {
                    self.stage = target;
                }
                match pending {
                    Some(request) => self.handle_exit(world, registry, request, now_s),
                    None => StageStep::Continue,
                }
            }
            StepOutcome::Transition(TransitionResult::Canceled) => {
                // the load was canceled and there is nowhere to go back to (:240-242): the main loop drops it
                self.transition = None;
                let from = self.stage.borrow().name.clone();
                StageStep::Exit(ExitRequest {
                    from,
                    from_global: false,
                    target: ExitTarget::Title,
                    transition: None,
                })
            }
        }
    }

    /// `Exit("stage", name)` starts the stage switch under its transition module
    /// (LuaStageWrapper.cs:175-189); anything else goes back to the owner.
    fn handle_exit(
        &mut self,
        world: &Rc<World>,
        registry: &ModuleRegistry,
        request: ExitRequest,
        now_s: f64,
    ) -> StageStep {
        match &request.target {
            ExitTarget::Stage(name) => match registry.stage(name, request.from_global) {
                Some(next) => {
                    self.begin_transition(world, next, &request, now_s, Some(self.stage.clone()));
                    StageStep::Continue
                }
                None => StageStep::Exit(request),
            },
            _ => StageStep::Exit(request),
        }
    }

    /// `CStageTransition.Begin` with the stage activate as its load (StageActivateStep,
    /// CStageTransition.cs:18-33): the outgoing stage is drawn under the fade-out and unmounted,
    /// the target activates behind the cover, then the fade-in reveals it.
    fn begin_transition(
        &mut self,
        world: &Rc<World>,
        next: StageHandle,
        request: &ExitRequest,
        now_s: f64,
        outgoing: Option<StageHandle>,
    ) {
        crate::debug_log::log(
            "TjaLuaStage",
            &format!("switch -> {} ({:?})", next.borrow().name, request.target),
        );
        // `LuaTransitionWrapper.Get(transitionName, IsGlobal)`: the named transition, else `default`, else none
        let effect = LuaTransition::get(world, request.transition.as_deref(), request.from_global);
        let host = StageTransitionHost::new(outgoing, next);
        let target = host
            .target
            .clone()
            .expect("the transition host holds its target");
        let mut runner = TransitionRunner::new();
        runner.begin(
            now_s,
            Some(Box::new(StageLoad::new(target))),
            TransitionOptions::default(),
        );
        self.transition = Some(ActiveTransition {
            runner,
            effect,
            host,
        });
    }
}
