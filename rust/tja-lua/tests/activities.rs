//! ACTIVITY / ROACTIVITY handles, MODICONS, the transition runner and the unsupported no-op tables.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use tja_lua::api::activities::SkinResolution;
use tja_lua::api::unsupported::unsupported_globals;
use tja_lua::lifecycle::{ModuleFolder, Stage};
use tja_lua::modules::{create_module, ModuleStore};
use tja_lua::transition::{
    LoadStatus, LoadStep, LuaTransition, StageLoad, StageTransitionHost, TransitionEffect,
    TransitionHost, TransitionPhase, TransitionResult, TransitionRunner, DEFAULT_FADE_SECONDS,
};
use tja_lua::{Env, ModuleRegistry, World};

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("tja-lua-act-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("skin")).unwrap();
        fs::create_dir_all(root.join("global")).unwrap();
        Tree { root }
    }
    fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }
    fn global(&self) -> PathBuf {
        self.root.join("global")
    }
    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn world(&self) -> Rc<World> {
        let mut env = Env::new(self.skin());
        env.global_dir = Some(self.global());
        World::new(env)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stage(tree: &Tree, world: &Rc<World>, name: &str, script: &str) -> tja_lua::StageHandle {
    tree.write(&format!("skin/Modules/Stages/{name}/Script.lua"), script);
    Stage::load(
        world,
        name,
        tree.skin().join("Modules/Stages").join(name),
        false,
    )
}

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|l| l.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

fn loaded(world: &Rc<World>) -> ModuleRegistry {
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    registry
}

// ---- ACTIVITY / ROACTIVITY --------------------------------------------------------------------

#[test]
fn activity_handle_passes_arguments_and_multiple_returns() {
    let tree = Tree::new("handle");
    let world = tree.world();
    tree.write(
        "skin/Modules/Activities/dialog/Script.lua",
        r#"
        function activate(a, b) debugLog("activate " .. tostring(a) .. "," .. tostring(b)); return a, "second" end
        function deactivate() debugLog("deactivate") end
        function draw(x, y, label) debugLog("draw " .. tostring(x) .. "," .. tostring(y) .. "," .. tostring(label)); return x + 100 end
        function update(ms, extra) debugLog("update " .. tostring(ms) .. "," .. tostring(extra)) end
        function skip() debugLog("skip"); return true end
        "#,
    );
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            local a = ACTIVITY:GetActivity("dialog")
            debugLog(tostring(a ~= nil) .. "," .. tostring(a.IsActive) .. "," .. tostring(a.IsCrashed))
            local r1, r2 = a:Activate(7, "x")
            debugLog(tostring(r1) .. "," .. tostring(r2) .. "," .. tostring(a.IsActive))
            debugLog(tostring(a:Draw(10, 20, "menu")))
            a:Update("extra")
            debugLog(tostring(a:Call("skip")))
            a:Deactivate()
            debugLog(tostring(a.IsActive))
            debugLog(tostring(ACTIVITY:GetActivity("missing")))
        end
        "#,
    );
    let _registry = loaded(&world);
    world.set_time(4242, 0.016);
    s.borrow_mut().activate();
    assert!(
        !world
            .drain_notices()
            .iter()
            .any(|n| n.message.contains("Error")),
        "no script error"
    );
    assert_eq!(
        logs(&world),
        vec![
            "true,false,false",
            "activate 7,x",
            "7,second,true",
            "draw 10,20,menu",
            "110",
            "update 4242,extra",
            "skip",
            "true",
            "deactivate",
            "false",
            "nil",
        ]
    );
}

#[test]
fn deactivate_global_closes_the_module_and_the_handle_sees_it() {
    let tree = Tree::new("deactivate");
    let world = tree.world();
    tree.write(
        "skin/Modules/Activities/panel/Script.lua",
        r#"
        function activate() debugLog("panel activate") end
        function deactivate(reason) debugLog("panel deactivate " .. tostring(reason)) end
        function close(reason) DEACTIVATE(reason) end
        "#,
    );
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            local a = ACTIVITY:GetActivity("panel")
            a:Activate()
            debugLog(tostring(a.IsActive))
            a:Call("close", "esc")
            debugLog(tostring(a.IsActive))
        end
        "#,
    );
    let _registry = loaded(&world);
    s.borrow_mut().activate();
    assert_eq!(
        logs(&world),
        vec!["panel activate", "true", "panel deactivate esc", "false"]
    );
}

#[test]
fn activity_is_nil_in_read_only_scripts_and_roactivity_is_always_there() {
    let tree = Tree::new("writable");
    let world = tree.world();
    tree.write(
        "skin/Modules/Activities/rw/Script.lua",
        r#"debugLog(tostring(ACTIVITY ~= nil) .. "," .. type(ACTIVITY.GetActivity) .. "," .. type(ACTIVITY.GetROActivity))"#,
    );
    // a ROActivity may still look up another ROActivity, and has no ACTIVITY at all
    tree.write(
        "skin/Modules/ROActivities/other/Script.lua",
        "function draw() debugLog('other draw') end",
    );
    tree.write(
        "skin/Modules/ROActivities/ro/Script.lua",
        r#"
        debugLog(tostring(ACTIVITY) .. "," .. tostring(ROACTIVITY ~= nil) .. "," .. type(ROACTIVITY.GetROActivity))
        function draw()
            local other = ROACTIVITY:GetROActivity("other")
            debugLog(tostring(other ~= nil))
            other:Draw()
        end
        "#,
    );
    let _registry = loaded(&world);
    let ro = world
        .state::<ModuleStore>()
        .roactivity("ro", false)
        .unwrap();
    ro.borrow_mut().vm.call("draw", ());
    assert_eq!(
        logs(&world),
        vec![
            "true,function,function",
            "nil,true,function",
            "true",
            "other draw"
        ]
    );
}

#[test]
fn handles_prefer_the_skin_unless_the_caller_is_a_global_module() {
    let tree = Tree::new("global");
    let world = tree.world();
    tree.write(
        "skin/Modules/Activities/pick/Script.lua",
        "function draw() debugLog('skin activity') end",
    );
    tree.write(
        "global/Modules/Activities/pick/Script.lua",
        "function draw() debugLog('global activity') end",
    );
    tree.write(
        "skin/Modules/ROActivities/ro/Script.lua",
        "function draw() debugLog('skin ro') end",
    );
    tree.write(
        "global/Modules/ROActivities/ro/Script.lua",
        "function draw() debugLog('global ro') end",
    );
    let skin = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            ACTIVITY:GetActivity("pick"):Draw()
            ROACTIVITY:GetROActivity("ro"):Draw()
            debugLog(tostring(ACTIVITY:GetActivity("pick").IsGlobal))
        end
        "#,
    );
    tree.write(
        "global/Modules/Stages/g/Script.lua",
        r#"
        function activate()
            ACTIVITY:GetActivity("pick"):Draw()
            ROACTIVITY:GetROActivity("ro"):Draw()
            debugLog(tostring(ACTIVITY:GetActivity("pick").IsGlobal))
        end
        "#,
    );
    let g = Stage::load(&world, "g", tree.global().join("Modules/Stages/g"), true);
    let _registry = loaded(&world);
    skin.borrow_mut().activate();
    g.borrow_mut().activate();
    assert_eq!(
        logs(&world),
        vec![
            "skin activity",
            "skin ro",
            "false",
            "global activity",
            "global ro",
            "true"
        ]
    );
}

#[test]
fn handle_copies_tables_between_lua_states_and_drops_state_bound_values() {
    let tree = Tree::new("crosstable");
    let world = tree.world();
    tree.write(
        "skin/Modules/Activities/window/Script.lua",
        r#"
        function draw(opts)
            if opts == nil then debugLog("nil args") return end
            debugLog(string.format("%s,%s,%s", tostring(opts.x), tostring(opts.label), tostring(#opts.list)))
            return { status = "ok", n = #opts.list }
        end
        "#,
    );
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            local a = ACTIVITY:GetActivity("window")
            local r = a:Draw{ x = 5, label = "hi", list = { 1, 2, 3 } }
            debugLog(r.status .. "," .. r.n)
            a:Draw(function() end)     -- a function belongs to this state
            a:Draw(function() end)     -- logged once, not every frame
        end
        "#,
    );
    let _registry = loaded(&world);
    s.borrow_mut().activate();
    let lines = logs(&world);
    assert_eq!(&lines[..2], &["5,hi,3", "ok,3"], "{lines:?}");
    assert_eq!(
        lines.iter().filter(|line| *line == "nil args").count(),
        2,
        "{lines:?}"
    );
    let dropped: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains("cannot cross Lua states"))
        .collect();
    assert_eq!(dropped.len(), 1, "{lines:?}");
    assert!(dropped[0].contains("window"), "{lines:?}");
}

#[test]
fn modicons_draws_the_menu_layout_after_activating_once() {
    let tree = Tree::new("modicons");
    let world = tree.world();
    tree.write(
        "skin/Modules/ROActivities/modicons/Script.lua",
        r#"
        function activate() debugLog("modicons activate") end
        function draw(x, y, player, layout, alpha)
            debugLog(string.format("%s,%s,%s,%s,%s", tostring(x), tostring(y), tostring(player), tostring(layout), tostring(alpha)))
        end
        "#,
    );
    // the call the real dan_select makes (standard_dan.lua:745): numbers, "menu", 255
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            MODICONS:Draw(0, 307, 162)
            MODICONS:Draw(1, 310, 162, 128)
        end
        "#,
    );
    let _registry = loaded(&world);
    s.borrow_mut().activate();
    assert_eq!(
        logs(&world),
        vec![
            "modicons activate",
            "307,162,0,menu,255",
            "310,162,1,menu,128"
        ]
    );
}

#[test]
fn modicons_without_the_roactivity_is_a_no_op() {
    let tree = Tree::new("nomodicons");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        "function activate() MODICONS:Draw(0, 1, 2); debugLog('ok') end",
    );
    let _registry = loaded(&world);
    s.borrow_mut().activate();
    assert_eq!(logs(&world), vec!["ok"]);
}

#[test]
fn skin_resolution_is_pushed_for_skin_modules_only() {
    let tree = Tree::new("resolution");
    let world = tree.world();
    world.set_logical_resolution((1280, 720)); // a stage with STAGES:SetResolution(1280, 720)
    {
        let _guard = SkinResolution::push(&world, false);
        assert_eq!(
            world.logical_resolution(),
            (1920, 1080),
            "a skin module draws in the skin's resolution"
        );
    }
    assert_eq!(
        world.logical_resolution(),
        (1280, 720),
        "and the caller gets its own back"
    );
    {
        let _guard = SkinResolution::push(&world, true);
        assert_eq!(
            world.logical_resolution(),
            (1280, 720),
            "a global module stays in its caller's"
        );
    }
    world.set_logical_resolution((1920, 1080));
    {
        let _guard = SkinResolution::push(&world, false);
        assert_eq!(world.logical_resolution(), (1920, 1080));
    }
    // popping the guard restores the caller's stage resolution, not the skin's
    assert_eq!(world.logical_resolution(), (1920, 1080));
    let _ = tree;
}

// ---- transition runner --------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Ev {
    DrawOutgoing,
    DrawTarget,
    Unmount,
    MountCancel,
    FadeOut(f64),
    Loading(f32, f64),
    FadeIn(f64),
}

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<Ev>>>);

impl Log {
    fn push(&self, event: Ev) {
        self.0.borrow_mut().push(event);
    }
    fn take(&self) -> Vec<Ev> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

struct Host {
    log: Log,
    outgoing_early: bool,
    target_early: bool,
    cancel_target: bool,
}

impl TransitionHost for Host {
    fn draw_outgoing(&mut self) -> bool {
        self.log.push(Ev::DrawOutgoing);
        self.outgoing_early
    }
    fn draw_target(&mut self) -> bool {
        self.log.push(Ev::DrawTarget);
        self.target_early
    }
    fn unmount_outgoing(&mut self) {
        self.log.push(Ev::Unmount);
    }
    fn mount_cancel_target(&mut self) -> bool {
        if self.cancel_target {
            self.log.push(Ev::MountCancel);
        }
        self.cancel_target
    }
}

struct Effect {
    log: Log,
    out_seconds: f64,
    in_seconds: f64,
}

impl TransitionEffect for Effect {
    fn fade_out_seconds(&self) -> f64 {
        self.out_seconds
    }
    fn fade_in_seconds(&self) -> f64 {
        self.in_seconds
    }
    fn fade_out(&mut self, t: f64) {
        self.log.push(Ev::FadeOut(thousandths(t)));
    }
    fn loading(&mut self, progress: f32, elapsed: f64) {
        self.log.push(Ev::Loading(progress, thousandths(elapsed)));
    }
    fn fade_in(&mut self, t: f64) {
        self.log.push(Ev::FadeIn(thousandths(t)));
    }
}

/// t rounded to the millisecond, so an expected event compares exactly.
fn thousandths(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

fn rig() -> (Log, Host, Effect) {
    let log = Log::default();
    let host = Host {
        log: log.clone(),
        outgoing_early: false,
        target_early: false,
        cancel_target: false,
    };
    let effect = Effect {
        log: log.clone(),
        out_seconds: DEFAULT_FADE_SECONDS,
        in_seconds: DEFAULT_FADE_SECONDS,
    };
    (log, host, effect)
}

struct Scripted {
    steps: Vec<(LoadStatus, f32)>,
    next: usize,
}

impl Scripted {
    fn new(steps: Vec<(LoadStatus, f32)>) -> Scripted {
        Scripted { steps, next: 0 }
    }
}

impl LoadStep for Scripted {
    fn step(&mut self) -> (LoadStatus, f32) {
        let step = self
            .steps
            .get(self.next)
            .copied()
            .unwrap_or((LoadStatus::Done, 1.0));
        self.next += 1;
        step
    }
}

#[test]
fn fade_out_then_fade_in_over_the_default_half_second() {
    let (log, mut host, mut effect) = rig();
    let mut runner = TransitionRunner::new();
    runner.begin(0.0, None, Default::default());

    assert_eq!(
        runner.draw(0.0, &mut host, &mut effect),
        TransitionResult::Continue
    );
    assert_eq!(
        runner.draw(0.25, &mut host, &mut effect),
        TransitionResult::Continue
    );
    assert_eq!(runner.phase(), TransitionPhase::FadeOut);
    assert_eq!(
        runner.draw(0.5, &mut host, &mut effect),
        TransitionResult::Continue
    );
    assert_eq!(
        runner.phase(),
        TransitionPhase::FadeIn,
        "no load: the target is revealed at once"
    );
    // the fade-in clock starts after the target's first draw
    runner.draw(0.5, &mut host, &mut effect);
    assert_eq!(
        runner.draw(0.8, &mut host, &mut effect),
        TransitionResult::Continue
    );
    assert_eq!(
        runner.draw(1.05, &mut host, &mut effect),
        TransitionResult::Done
    );
    assert!(runner.is_idle());

    assert_eq!(
        log.take(),
        vec![
            Ev::DrawOutgoing,
            Ev::FadeOut(0.0),
            Ev::DrawOutgoing,
            Ev::FadeOut(0.5),
            Ev::DrawOutgoing,
            Ev::FadeOut(1.0),
            Ev::Unmount,
            Ev::DrawTarget,
            Ev::FadeIn(0.0),
            Ev::DrawTarget,
            Ev::FadeIn(0.6),
            Ev::DrawTarget,
            Ev::FadeIn(1.0),
        ]
    );
    assert!(!runner.target_left_early());
    assert!(
        !runner.finish(),
        "a target that stayed keeps its held music"
    );
}

#[test]
fn a_fast_load_never_shows_the_loading_screen() {
    let (log, mut host, mut effect) = rig();
    let mut runner = TransitionRunner::new();
    runner.begin(
        0.0,
        Some(Box::new(Scripted::new(vec![(LoadStatus::Done, 1.0)]))),
        Default::default(),
    );

    runner.draw(0.0, &mut host, &mut effect);
    runner.draw(0.5, &mut host, &mut effect);
    assert_eq!(runner.phase(), TransitionPhase::Load);
    runner.draw(0.6, &mut host, &mut effect); // the load finishes 0.1 s in
    runner.draw(0.7, &mut host, &mut effect);
    runner.draw(0.8, &mut host, &mut effect); // 0.2 s settle elapsed → FadeIn
    assert_eq!(runner.phase(), TransitionPhase::FadeIn);
    runner.draw(0.85, &mut host, &mut effect);
    assert_eq!(
        runner.draw(1.35, &mut host, &mut effect),
        TransitionResult::Done
    );

    let events = log.take();
    assert!(
        !events.iter().any(|e| matches!(e, Ev::Loading(..))),
        "anti-blink: no loading screen: {events:?}"
    );
    // the full cover is what covers the short load: the fade-out's last frame and the three Load frames
    assert_eq!(
        events.iter().filter(|e| **e == Ev::FadeOut(1.0)).count(),
        4,
        "{events:?}"
    );
}

#[test]
fn a_load_longer_than_half_a_second_shows_loading_with_its_elapsed_time() {
    let (log, mut host, mut effect) = rig();
    let mut runner = TransitionRunner::new();
    let load = Scripted::new(vec![
        (LoadStatus::More, 0.4),
        (LoadStatus::More, 0.6),
        (LoadStatus::Done, 1.0),
    ]);
    runner.begin(0.0, Some(Box::new(load)), Default::default());

    runner.draw(0.0, &mut host, &mut effect);
    runner.draw(0.5, &mut host, &mut effect); // fade-out done, load starts
    runner.draw(0.6, &mut host, &mut effect); // 0.1 s: still covered by fadeOut(1.0)
    runner.draw(1.1, &mut host, &mut effect); // 0.6 s: the loading screen appears
    runner.draw(1.6, &mut host, &mut effect); // the load ends, the cover holds 0.2 s
    runner.draw(1.8, &mut host, &mut effect);
    runner.draw(1.85, &mut host, &mut effect); // settle done → FadeIn
    assert_eq!(runner.phase(), TransitionPhase::FadeIn);
    runner.draw(1.9, &mut host, &mut effect); // the fade-in clock starts after the target's first draw
    assert_eq!(
        runner.draw(2.41, &mut host, &mut effect),
        TransitionResult::Done
    );

    let events = log.take();
    let loading: Vec<(f32, f64)> = events
        .iter()
        .filter_map(|e| {
            if let Ev::Loading(p, el) = e {
                Some((*p, *el))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(loading.len(), 4, "{events:?}");
    // bar = 0.8 * source (0.4, 0.6) then 1.0 once the source is done (:248-249), eased by CLoadingProgress
    assert!(
        (loading[0].0 - 0.18).abs() < 0.02,
        "0.8*0.4 eased over 0.5 s: {loading:?}"
    );
    assert!((loading[0].1 - 0.6).abs() < 1e-9, "{loading:?}");
    assert!(
        (loading[1].0 - 0.35).abs() < 0.05,
        "0.8*0.6 eased: {loading:?}"
    );
    assert!(
        loading[3].0 >= 0.6 && loading[3].0 <= 1.0,
        "the bar reaches the cover: {loading:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Ev::Loading(_, el) if *el <= 0.5)),
        "{events:?}"
    );
}

#[test]
fn fade_durations_are_read_from_the_transition_script() {
    let tree = Tree::new("fade");
    let world = tree.world();
    tree.write(
        "skin/Modules/Transitions/slow/Script.lua",
        r#"
        FADE_OUT_SECONDS = 1.5
        FADE_IN_SECONDS = 2
        function fadeOut(t) debugLog("fadeOut " .. string.format("%.3f", t)) end
        function loading(progress, elapsed) debugLog("loading") end
        function fadeIn(t) debugLog("fadeIn " .. string.format("%.3f", t)) end
        "#,
    );
    let _registry = loaded(&world); // creates and onStarts every module, Transitions first

    let mut transition = LuaTransition::get(&world, Some("slow"), false);
    assert!(transition.has_script());
    assert_eq!(transition.fade_out_seconds(), 1.5);
    assert_eq!(transition.fade_in_seconds(), 2.0);
    assert!(
        !LuaTransition::get(&world, Some("missing"), false).has_script(),
        "no default → null"
    );

    let log = Log::default();
    let mut host = Host {
        log: log.clone(),
        outgoing_early: false,
        target_early: false,
        cancel_target: false,
    };
    let mut runner = TransitionRunner::new();
    runner.begin(0.0, None, Default::default());
    runner.draw(0.0, &mut host, &mut effect_only(&log));
    // 0.75 s is halfway through a 1.5 s fade-out, not finished
    assert_eq!(runner.phase(), TransitionPhase::FadeOut);
    runner.draw(0.75, &mut host, &mut transition);
    assert_eq!(runner.phase(), TransitionPhase::FadeOut);
    runner.draw(1.5, &mut host, &mut transition);
    assert_eq!(runner.phase(), TransitionPhase::FadeIn);
    let text = logs(&world);
    assert_eq!(text, vec!["fadeOut 0.500", "fadeOut 1.000"]);
    drop(log);
}

fn effect_only(log: &Log) -> Effect {
    Effect {
        log: log.clone(),
        out_seconds: DEFAULT_FADE_SECONDS,
        in_seconds: DEFAULT_FADE_SECONDS,
    }
}

#[test]
fn zero_or_invalid_fade_globals_fall_back_to_the_default() {
    let tree = Tree::new("fadebad");
    let world = tree.world();
    for (name, script) in [
        ("zero", "FADE_OUT_SECONDS = 0\nFADE_IN_SECONDS = -1"),
        ("text", "FADE_OUT_SECONDS = '0.7'\nFADE_IN_SECONDS = 'nope'"),
        ("none", "FADE_OUT_SECONDS = nil"),
    ] {
        tree.write(
            &format!("skin/Modules/Transitions/{name}/Script.lua"),
            script,
        );
    }
    let _registry = loaded(&world);
    assert_eq!(
        LuaTransition::get(&world, Some("zero"), false).fade_out_seconds(),
        DEFAULT_FADE_SECONDS
    );
    assert_eq!(
        LuaTransition::get(&world, Some("text"), false).fade_out_seconds(),
        0.7
    );
    assert_eq!(
        LuaTransition::get(&world, Some("text"), false).fade_in_seconds(),
        DEFAULT_FADE_SECONDS
    );
    assert_eq!(
        LuaTransition::get(&world, Some("none"), false).fade_out_seconds(),
        DEFAULT_FADE_SECONDS
    );
}

#[test]
fn a_canceled_load_returns_to_the_cancel_target_or_reports_the_cancel() {
    // with somewhere to go back to: mount it and reveal it with the same fade-in
    let (log, mut host, mut effect) = rig();
    host.cancel_target = true;
    let mut runner = TransitionRunner::new();
    runner.begin(
        0.0,
        Some(Box::new(Scripted::new(vec![(LoadStatus::Canceled, 0.0)]))),
        Default::default(),
    );
    runner.draw(0.0, &mut host, &mut effect);
    runner.draw(0.5, &mut host, &mut effect);
    assert_eq!(
        runner.draw(1.0, &mut host, &mut effect),
        TransitionResult::Continue
    );
    assert_eq!(runner.phase(), TransitionPhase::FadeIn);
    runner.draw(1.05, &mut host, &mut effect);
    assert_eq!(
        runner.draw(1.55, &mut host, &mut effect),
        TransitionResult::Done
    );
    assert!(!runner.finish(), "the cancel target arrived normally");
    assert_eq!(
        log.take(),
        vec![
            Ev::DrawOutgoing,
            Ev::FadeOut(0.0),
            Ev::DrawOutgoing,
            Ev::FadeOut(1.0),
            Ev::Unmount,
            Ev::MountCancel,
            Ev::DrawTarget,
            Ev::FadeIn(0.0),
            Ev::DrawTarget,
            Ev::FadeIn(1.0),
        ]
    );

    // nowhere: the host is told to fall back (:240-242)
    let (_, mut host, mut effect) = rig();
    let mut runner = TransitionRunner::new();
    runner.begin(
        0.0,
        Some(Box::new(Scripted::new(vec![(LoadStatus::Canceled, 0.0)]))),
        Default::default(),
    );
    runner.draw(0.0, &mut host, &mut effect);
    runner.draw(0.5, &mut host, &mut effect);
    assert_eq!(
        runner.draw(1.0, &mut host, &mut effect),
        TransitionResult::Canceled
    );
    assert!(runner.canceled());
    assert!(
        runner.finish(),
        "a canceled target must drop its held music"
    );
}

#[test]
fn a_target_that_leaves_during_the_fade_in_ends_the_transition_at_once() {
    let (log, mut host, mut effect) = rig();
    host.target_early = true;
    let mut runner = TransitionRunner::new();
    runner.begin(0.0, None, Default::default());
    runner.draw(0.0, &mut host, &mut effect);
    runner.draw(0.5, &mut host, &mut effect);
    assert_eq!(
        runner.draw(0.55, &mut host, &mut effect),
        TransitionResult::Done
    );
    assert!(runner.target_left_early());
    assert!(runner.finish());
    assert_eq!(log.take().last(), Some(&Ev::FadeIn(1.0)));
}

#[test]
fn the_loader_driven_bar_and_gameplay_reveal_change_the_contract() {
    let (_, mut host, mut effect) = rig();
    let mut runner = TransitionRunner::new();
    let options = tja_lua::transition::TransitionOptions {
        loader_drives_bar: true,
        reveals_gameplay: true,
    };
    runner.begin(
        0.0,
        Some(Box::new(Scripted::new(vec![
            (LoadStatus::More, 0.5),
            (LoadStatus::Done, 1.0),
        ]))),
        options,
    );
    runner.draw(0.0, &mut host, &mut effect);
    runner.draw(0.5, &mut host, &mut effect);
    runner.draw(0.51, &mut host, &mut effect);
    // the song loader owns the bar: loading() is called from the first frame, no anti-blink hold
    assert!(!runner.blocks_input());
    assert!(runner.phase() == TransitionPhase::Load);
    runner.draw(0.52, &mut host, &mut effect);
    runner.draw(0.73, &mut host, &mut effect);
    assert_eq!(runner.phase(), TransitionPhase::FadeIn);
    assert!(
        runner.revealing_gameplay(),
        "the note chips stay visible through the fade-in"
    );
    assert!(!runner.blocks_input(), "gameplay input is not blocked");
}

#[test]
fn stage_load_activates_the_target_incrementally() {
    let tree = Tree::new("stageload");
    let world = tree.world();
    let target = stage(
        &tree,
        &world,
        "t",
        r#"
        function activate()
            debugLog("activate start")
            LOADING:Add("step", function() LOADING:Tick(0.5) end)
            debugLog("activate end")
        end
        "#,
    );
    let mut load = StageLoad::new(target.clone());
    let mut steps = 0;
    let mut last;
    loop {
        let (status, progress) = load.step();
        steps += 1;
        last = progress;
        if status == LoadStatus::Done {
            break;
        }
        assert!(steps < 100);
    }
    assert!(target.borrow().is_activated());
    assert!((last - 1.0).abs() < 1e-6);
    assert_eq!(logs(&world), vec!["activate start", "activate end"]);

    // and it plugs into the runner as the Load phase
    let tree = Tree::new("stageload2");
    let world = tree.world();
    let target = stage(
        &tree,
        &world,
        "t2",
        "function activate() debugLog('mounted') end",
    );
    let mut transition = StageTransitionHost::new(None, target.clone());
    let mut runner = TransitionRunner::new();
    runner.begin(
        0.0,
        Some(Box::new(StageLoad::new(target.clone()))),
        Default::default(),
    );
    let (log, _, mut effect) = rig();
    runner.draw(0.0, &mut transition, &mut effect);
    runner.draw(0.5, &mut transition, &mut effect);
    let mut now = 0.51;
    let mut guard = 0;
    while runner.phase() == TransitionPhase::Load {
        runner.draw(now, &mut transition, &mut effect);
        now += 0.01;
        guard += 1;
        assert!(guard < 1000);
    }
    assert!(target.borrow().is_activated());
    while runner.phase() != TransitionPhase::Idle {
        runner.draw(now, &mut transition, &mut effect);
        now += 0.01;
        guard += 1;
        assert!(guard < 2000);
    }
    assert!(logs(&world).contains(&"mounted".to_string()));
    assert!(log.take().iter().any(|e| matches!(e, Ev::FadeIn(1.0))));
}

// ---- unsupported no-op tables -------------------------------------------------------------------

#[test]
fn unsupported_globals_are_listed_and_installed() {
    let tree = Tree::new("noop-list");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        &format!(
            r#"
            local names = {{{}}}
            local missing = {{}}
            for i, n in ipairs(names) do if type(_G[n]) ~= "table" then missing[#missing + 1] = n end end
            debugLog(table.concat(missing, ","))
            "#,
            unsupported_globals()
                .iter()
                .map(|n| format!("\"{n}\""))
                .collect::<Vec<_>>()
                .join(",")
        ),
    );
    // the 3D camera (GLOBALCAMERA, CLuaScript.cs:424) is one of them, as the 3D scene it steers is;
    // VIDEO is a real table now (api/video.rs), so it is no longer in this list.
    assert_eq!(unsupported_globals().len(), 10);
    assert!(!s.borrow().is_crashed());
    assert_eq!(logs(&world), vec![""]);
}

#[test]
fn calls_into_a_missing_api_never_stop_the_script() {
    let tree = Tree::new("noop");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            -- 3D / physics / colliders / pathfinding / heightmaps
            local scene = SCENE3D:CreateScene(640, 480)
            scene:AddObject("model", 1)
            scene:SetCamera(0, 0, 0)
            local world = PHYSICS:NewWorld()
            world:AddBody(1, 2, 3)
            COLLIDERS:Raycast(0, 0, 0, 1, 0, 0)
            PATHFIND:CreateGraph():AddNode(1)
            HEIGHTMAP:Load("h.png", 4, 4)
            local model = MODEL:Load("Models/x.glb")
            debugLog(tostring(scene + 1) .. "," .. tostring(#scene) .. "," .. tostring(scene))

            -- video: an unavailable decoder reports finished and measures zero
            local video = VIDEO:CreateVideoFromAbsolutePath("Videos/x.mp4", true)
            video:Start(); video:SetSpeed(1); video:SetVolumePercent(50)
            debugLog(tostring(video:IsFinished()) .. "," .. tostring(video.Width) .. "," .. tostring(video.Height))
            local project = AVIUTL2:LoadProjectFromAbsolutePath("x.aup2")
            debugLog(tostring(project:IsFinished()))

            -- networking: offline, alone, no room, no peers
            debugLog(tostring(NET:SelfId()) .. "," .. tostring(NET:PeerCount()) .. "," .. tostring(NET:Connected())
                .. "," .. tostring(NET:IsHost()) .. "," .. tostring(NET:CreateRoom("r", "", 8)))
            debugLog(tostring(NET:PeersJson()) .. "," .. tostring(NET:Poll()) .. "," .. tostring(NET:Broadcast("a", "b")))
            debugLog(tostring(DISCORD:UpdateState("x")))
            debugLog(tostring(MODEL:Load("x")))
        end
        "#,
    );
    let _registry = loaded(&world);
    s.borrow_mut().activate();
    let notices = world.drain_notices();
    assert!(notices.is_empty(), "no error card: {notices:?}");
    assert_eq!(
        logs(&world),
        vec![
            "0,0,",
            // VIDEO is a real API: the bogus absolute path is reported and the script continues.
            "Lua Video: 'Videos/x.mp4' is not an absolute path; no video.",
            "true,-1,-1",
            "true",
            "0,0,false,false,",
            "[],nil,nil",
            "nil",
            "",
        ]
    );
}

// ---- real skin (skipped until CONFIG/TEXTURE exist) ---------------------------------------------

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}
fn owm_skin() -> PathBuf {
    pc_reference_dir()
        .join("System")
        .join("Open-World Memories")
}

/// The dan_select call shape (`standard_dan.lua:745`, `modicons_ro:Draw(NP_X, NP_Y + dy, 0, "menu", 255)`)
/// against the skin's real modicons ROActivity. Needs CONFIG/TEXTURE from other groups: without them
/// the module cannot load, and this test skips instead of failing.
#[test]
fn real_skin_modicons_accepts_the_dan_select_arguments() {
    let skin = owm_skin();
    let dir = skin.join("Modules/ROActivities/modicons");
    if !dir.join("Script.lua").exists() {
        eprintln!("skip: no Open-World Memories skin");
        return;
    }
    let world = World::new(Env::new(skin));
    create_module(&world, ModuleFolder::ROActivities, "modicons", dir, false);
    let module = world
        .state::<ModuleStore>()
        .roactivity("modicons", false)
        .expect("created");
    if module.borrow().is_crashed() {
        eprintln!("skip: the skin's modicons needs CONFIG/TEXTURE (not implemented yet)");
        return;
    }
    // the arguments standard_dan passes: x, y + modicons_dy, player 0, "menu", alpha 255
    assert!(module.borrow_mut().activate(()).is_some() || module.borrow().is_active());
    let before = world.drain_logs().len();
    {
        let mut module = module.borrow_mut();
        let lua = module.vm.lua.clone();
        let mut args = mlua::MultiValue::new();
        args.push_back(mlua::Value::Integer(375));
        args.push_back(mlua::Value::Integer(162));
        args.push_back(mlua::Value::Integer(0));
        args.push_back(mlua::Value::String(lua.create_string("menu").unwrap()));
        args.push_back(mlua::Value::Integer(255));
        module.draw(args);
    }
    assert!(!module.borrow().is_crashed());
    assert!(world.drain_logs().len() >= before);
}
