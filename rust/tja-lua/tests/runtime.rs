//! M1: the runtime without any drawing: sandbox, require, load order, coroutine budget, Exit, errors.

use std::path::Path;
use std::rc::Rc;

use tja_lua::lifecycle::{exit_target, LegacyTarget, Stage};
use tja_lua::{ExitTarget, ModuleRegistry, World};

mod common;

use common::{logs, Tree};

fn stage(tree: &Tree, world: &Rc<World>, name: &str, script: &str) -> tja_lua::StageHandle {
    tree.stage(world, name, script)
}

#[test]
fn sandbox_hides_dangerous_globals() {
    let tree = Tree::new("sandbox");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local function nilp(x) return x == nil and "nil" or "present" end
        debugLog(table.concat({
            nilp(io), nilp(debug), nilp(loadfile), nilp(dofile), nilp(CLRPackage), nilp(luanet),
            nilp(os.time), nilp(os.difftime), nilp(os.date), nilp(os.execute), nilp(os.getenv), nilp(os.remove),
            nilp(package.cpath ~= "" and package.cpath or nil), nilp(package.loadlib), nilp(package.searchpath),
            type(import),
        }, ","))
        "#,
    );
    assert!(!s.borrow().is_crashed());
    assert_eq!(
        logs(&world),
        // io debug loadfile dofile CLRPackage luanet | os.time difftime date | execute getenv remove | cpath loadlib searchpath | import
        vec!["nil,nil,nil,nil,nil,nil,present,present,present,nil,nil,nil,nil,nil,nil,function"]
    );
}

#[test]
fn sandbox_load_is_text_only() {
    let tree = Tree::new("load");
    let world = tree.world();
    stage(
        &tree,
        &world,
        "s",
        r#"
        local bytecode = string.dump(function() return 1 end)
        local fn, err = load(bytecode, "x", "b")           -- the caller asks for binary: still refused
        debugLog(tostring(fn) .. "|" .. tostring(err ~= nil))
        debugLog(tostring(load("return 7")()))
        "#,
    );
    assert_eq!(logs(&world), vec!["nil|true", "7"]);
}

#[test]
fn require_search_order_and_dotted_names() {
    let tree = Tree::new("require");
    let world = tree.world();
    // the same module name in the three places; the script's own folder wins, then skin Lib, then Global Lib
    tree.write("skin/Modules/Stages/s/pick.lua", "return 'own'");
    tree.write("skin/Modules/Lib/pick.lua", "return 'skin'");
    tree.write("global/Modules/Lib/pick.lua", "return 'global'");
    tree.write("skin/Modules/Lib/only_skin.lua", "return 'skin-only'");
    tree.write("global/Modules/Lib/only_skin.lua", "return 'global-only'");
    tree.write(
        "global/Modules/Lib/Core/Config.lua",
        "return { name = 'cfg', dir = (...) }",
    );
    tree.write("skin/Modules/Lib/standalone.lua", "return 'standalone'");
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local ok_missing, err = pcall(require, "no_such_module")
        debugLog(require("pick") .. "," .. require("only_skin") .. "," .. require("Core.Config").name .. "," .. require("standalone"))
        debugLog(tostring(not ok_missing) .. "|" .. tostring(err:find("no file", 1, true) ~= nil))
        debugLog(tostring(package.loaded == nil) .. "," .. tostring(require("pick") == require("pick")))
        "#,
    );
    assert!(!s.borrow().is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec!["own,skin-only,cfg,standalone", "true|true", "false,true"]
    );

    // a global module prefers Global/Modules/Lib over the skin's
    tree.write(
        "global/Modules/Stages/g/Script.lua",
        "debugLog(require('only_skin'))",
    );
    let _g = Stage::load(&world, "g", tree.global().join("Modules/Stages/g"), true);
    assert_eq!(logs(&world), vec!["global-only"]);
}

#[test]
fn require_cannot_leave_the_search_roots_and_vms_are_isolated() {
    let tree = Tree::new("isolate");
    let world = tree.world();
    tree.write("skin/secret.lua", "return 'secret'");
    tree.write(
        "skin/Modules/Lib/shared_counter.lua",
        "COUNT = (COUNT or 0) + 1; return COUNT",
    );
    let a = stage(
        &tree,
        &world,
        "a",
        r#"
        local ok = pcall(require, "..")
        local ok2 = pcall(require, "../../secret")
        GLOBAL_MARK = 'a'
        debugLog("a:" .. tostring(ok) .. tostring(ok2) .. require("shared_counter"))
        "#,
    );
    let b = stage(
        &tree,
        &world,
        "b",
        "debugLog('b:' .. tostring(GLOBAL_MARK) .. require('shared_counter'))",
    );
    assert!(!a.borrow().is_crashed() && !b.borrow().is_crashed());
    // "..": each segment of the dotted name becomes a folder, `..` segments are refused
    assert_eq!(logs(&world), vec!["a:falsefalse1", "b:nil1"]);
}

#[test]
fn load_order_is_create_all_then_start_all_per_kind() {
    let tree = Tree::new("order");
    let world = tree.world();
    for (folder, names) in [
        ("Transitions", vec!["t1", "t2"]),
        ("Stages", vec!["s1", "s2"]),
        ("Activities", vec!["a1", "a2"]),
        ("ROActivities", vec!["r1", "r2"]),
    ] {
        for n in names {
            tree.write(
                &format!("skin/Modules/{folder}/{n}/Script.lua"),
                &format!("debugLog('create {n}')\nfunction onStart() debugLog('start {n}') end"),
            );
        }
    }
    // the core stages in Global/Modules/Stages are refused (the skin alone owns them)
    tree.write(
        "global/Modules/Stages/_title/Script.lua",
        "debugLog('must not load')",
    );
    let registry = ModuleRegistry::new(world.clone());
    let mut loader = registry.loader();
    let mut guard = 0;
    while !loader.is_done() {
        loader.step();
        guard += 1;
        assert!(guard < 200);
    }
    let lines = logs(&world);
    assert_eq!(
        lines,
        vec![
            "create t1",
            "create t2",
            "start t1",
            "start t2",
            "create s1",
            "create s2",
            "start s1",
            "start s2",
            "create a1",
            "create a2",
            "start a1",
            "start a2",
            "create r1",
            "create r2",
            "start r1",
            "start r2",
        ]
    );
    assert!(world
        .drain_notices()
        .iter()
        .any(|n| n.message.contains("_title")));
    assert!(registry.stage("s1", false).is_some() && registry.stage("_title", true).is_none());
    registry.destroy_all();
    assert!(registry.stage("s1", false).is_none());
}

#[test]
fn on_start_is_a_coroutine_that_yields_on_the_time_budget() {
    let tree = Tree::new("budget");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function onStart()
            local n = 0
            for i = 1, 200000 do n = n + i end      -- plain Lua: only the instruction hook can interrupt this
            LOADING:Add("block", 2, function() LOADING:Tick(0.5) end)   -- Tick is meaningful inside a block
            debugLog("sum " .. n)
        end
        "#,
    );
    tja_lua::script::set_yield_budget_ms(0.0);
    s.borrow_mut().begin_on_start();
    let mut steps = 0;
    let mut progress = vec![];
    loop {
        let p = s.borrow_mut().step_on_start();
        steps += 1;
        match p {
            Some(p) => progress.push(p),
            None => break,
        }
        assert!(steps < 10_000);
    }
    tja_lua::script::set_yield_budget_ms(8.0);
    assert!(
        steps > 5,
        "an 8 ms-style budget must split a long onStart across resumes (got {steps})"
    );
    assert!(
        progress.iter().any(|p| (*p - 0.5).abs() < 1e-6),
        "LOADING:Tick(0.5) is reported: {progress:?}"
    );
    assert_eq!(logs(&world), vec!["sum 20000100000"]);
    assert!(!s.borrow().is_crashed());
}

#[test]
fn loading_add_blocks_report_weighted_progress() {
    let tree = Tree::new("loading");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function onStart()
            LOADING:Add("a", 1, function() end)
            LOADING:Add("b", 3, function() LOADING:Tick(0.5) end)
        end
        "#,
    );
    s.borrow_mut().begin_on_start();
    let mut seen = vec![];
    while let Some(p) = s.borrow_mut().step_on_start() {
        seen.push(p);
    }
    // block a done = 1/4; block b halfway = (1 + 0.5*3)/4; block b done = 4/4
    let expect = [0.25, 0.625, 1.0];
    let got: Vec<f32> = seen.into_iter().filter(|p| *p > 0.0).collect();
    assert_eq!(got.len(), 3, "{got:?}");
    for (g, e) in got.iter().zip(expect) {
        assert!((g - e).abs() < 1e-6, "{got:?}");
    }
}

#[test]
fn exit_maps_every_target() {
    assert_eq!(exit_target("title", None, false), ExitTarget::Title);
    assert_eq!(exit_target("play", None, false), ExitTarget::Play);
    assert_eq!(
        exit_target("stage", Some("pagoda"), false),
        ExitTarget::Stage("pagoda".into())
    );
    assert_eq!(exit_target("stage", None, false), ExitTarget::Title);
    assert_eq!(exit_target("bogus", Some("x"), false), ExitTarget::Title);
    assert_eq!(
        exit_target("legacy", Some("heya"), true),
        ExitTarget::Legacy(LegacyTarget::MyRoom)
    );
    assert_eq!(
        exit_target("legacy", Some("heya"), false),
        ExitTarget::Legacy(LegacyTarget::Title)
    );
    assert_eq!(
        exit_target("legacy", Some("config"), false),
        ExitTarget::Legacy(LegacyTarget::Config)
    );
    assert_eq!(
        exit_target("legacy", Some("exit"), false),
        ExitTarget::Legacy(LegacyTarget::Exit)
    );
    assert_eq!(
        exit_target("legacy", Some("onlinelounge"), false),
        ExitTarget::Legacy(LegacyTarget::OnlineLounge)
    );
    assert_eq!(
        exit_target("legacy", Some("what"), false),
        ExitTarget::Legacy(LegacyTarget::Title)
    );
}

#[test]
fn exit_from_lua_with_any_arity_and_update_stops_after_it() {
    let tree = Tree::new("exit");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local n = 0
        function update(ms)
            n = n + 1
            debugLog("update " .. n .. " @" .. ms)
            if n == 2 then return Exit("stage", "pagoda", "dan_doors_back") end
        end
        function draw() debugLog("draw") end
        "#,
    );
    world.set_time(1000, 0.016);
    assert!(s.borrow_mut().draw_frame().is_none());
    world.set_time(1016, 0.016);
    let exit = s
        .borrow_mut()
        .draw_frame()
        .expect("exit requested on the second frame");
    assert_eq!(exit.target, ExitTarget::Stage("pagoda".into()));
    assert_eq!(exit.transition.as_deref(), Some("dan_doors_back"));
    assert_eq!(exit.from, "s");
    // draw keeps running through the fade-out, update does not (LuaStageWrapper.Draw)
    world.set_time(1032, 0.016);
    assert!(s.borrow_mut().draw_frame().is_none());
    assert_eq!(
        logs(&world),
        vec!["update 1 @1000", "draw", "update 2 @1016", "draw", "draw"]
    );
}

#[test]
fn exit_with_nils_and_bare_exit() {
    let tree = Tree::new("exit2");
    let world = tree.world();
    let s = stage(&tree, &world, "s", "function update() return Exit() end");
    let exit = s.borrow_mut().draw_frame().unwrap();
    assert_eq!((exit.target, exit.transition), (ExitTarget::Title, None));
    let s = stage(
        &tree,
        &world,
        "t",
        "function update() return Exit('title', nil, 'dan_doors_back') end",
    );
    let exit = s.borrow_mut().draw_frame().unwrap();
    assert_eq!(
        (exit.target, exit.transition.as_deref()),
        (ExitTarget::Title, Some("dan_doors_back"))
    );
}

#[test]
fn debug_log_takes_a_string_and_refuses_a_number_like_csharp() {
    // CLuaScript.cs:385 `DebugLog(string)`: NLua 1.7.3 (the version OpenTaiko.csproj pins) passes a string and
    // refuses a number with "invalid arguments" (checked by calling it from Lua). The call before the number logs.
    let tree = Tree::new("debug-log-types");
    let world = tree.world();
    let _s = stage(
        &tree,
        &world,
        "s",
        r#"debugLog("text"); debugLog(42); debugLog("after")"#,
    );
    assert_eq!(logs(&world), vec!["text"]);
    let notices = world.drain_notices();
    assert!(
        notices.iter().any(|n| n.message.contains("debugLog")),
        "{notices:?}"
    );
}

#[test]
fn debug_log_nil_is_an_empty_line_like_csharp() {
    // CLuaScript.cs:385-387: NLua passes nil to DebugLog as null, and "<Lua Log>: " + null traces an empty message
    // (checked by calling it from Lua). No error is raised.
    let tree = Tree::new("debug-log-nil");
    let world = tree.world();
    let _s = stage(&tree, &world, "s", r#"debugLog(nil); debugLog("after")"#);
    assert_eq!(logs(&world), vec!["", "after"]);
    let notices = world.drain_notices();
    assert!(notices.is_empty(), "{notices:?}");
}

#[test]
fn undefined_callbacks_are_noops_and_errors_are_reported_once() {
    let tree = Tree::new("errors");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local calls = 0
        function draw() calls = calls + 1; debugLog("draw " .. calls); error("boom") end
        "#,
    );
    // no update/activate/deactivate: nothing happens, nothing is reported
    s.borrow_mut().activate();
    assert_eq!(world.notice_count(), 0);
    let first = s.borrow_mut().draw_frame();
    // the failing draw crashes the stage: it asks to go back to the title
    assert_eq!(first.map(|e| e.target), Some(ExitTarget::Title));
    // draw is never called again after it failed, and the error card appeared once
    s.borrow_mut().draw_frame();
    s.borrow_mut().draw_frame();
    assert_eq!(logs(&world), vec!["draw 1"]);
    let notices = world.drain_notices();
    let errors: Vec<_> = notices
        .iter()
        .filter(|n| n.message.contains("boom"))
        .collect();
    assert_eq!(errors.len(), 1, "{notices:?}");
    assert!(errors[0].message.contains("RunLuaCode - draw"));
}

#[test]
fn failed_calls_are_memoized_per_first_string_argument() {
    let tree = Tree::new("memo");
    let world = tree.world();
    tree.write(
        "skin/Modules/Activities/a/Script.lua",
        "function play(name) debugLog('play ' .. name); if name == 'bad' then error('x') end end",
    );
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let module = world
        .state::<tja_lua::modules::ModuleStore>()
        .activity("a", false)
        .unwrap();
    let mut m = module.borrow_mut();
    m.call("play", "good");
    m.call("play", "bad");
    m.call("play", "bad"); // skipped
    m.call("play", "good"); // still runs
    drop(m);
    assert_eq!(logs(&world), vec!["play good", "play bad", "play good"]);
}

#[test]
fn a_runaway_script_is_aborted_by_the_call_time_limit() {
    let tree = Tree::new("runaway");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        "function update() while true do end end",
    );
    let started = std::time::Instant::now();
    // A cut-off is retried (a slow frame recovers); a runaway is given up on after MAX_CUT_OFFS.
    let mut exit = None;
    for _ in 0..8 {
        exit = s.borrow_mut().draw_frame();
        if exit.is_some() {
            break;
        }
    }
    assert!(started.elapsed().as_secs_f64() < 20.0);
    assert!(s.borrow().is_crashed());
    assert_eq!(exit.map(|e| e.target), Some(ExitTarget::Title));
    assert!(world
        .drain_notices()
        .iter()
        .any(|n| n.message.contains("time limit")));
}

#[test]
fn stage_namespace_resolution_and_listing() {
    let tree = Tree::new("stages");
    let world = tree.world();
    tree.write(
        "skin/Modules/Stages/zeta/Script.lua",
        "STAGES:SetNamespace('demo', { title = 'Zeta', n = 3, nested = { a = true } })\nSTAGES:SetResolution(1280, 720)",
    );
    tree.write(
        "skin/Modules/Stages/alpha/Script.lua",
        "STAGES:SetNamespace('demo', { title = 'Alpha' })",
    );
    tree.write(
        "skin/Modules/Stages/other/Script.lua",
        "STAGES:SetNamespace('x')",
    );
    tree.write(
        "skin/Modules/Stages/lister/Script.lua",
        r#"
        function activate()
            local l = STAGES:ListNamespace('demo')
            local parts = {}
            for _, e in ipairs(l) do parts[#parts + 1] = e.name .. ":" .. e.info.title .. ":" .. tostring(e.isGlobal) end
            debugLog(table.concat(parts, ","))
            debugLog(tostring(l[2].info.nested.a) .. tostring(l[2].info.n))
        end
        "#,
    );
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let zeta = registry.stage("zeta", false).unwrap();
    assert_eq!(zeta.borrow().logical_resolution(&world), (1280, 720));
    assert_eq!(
        registry
            .stage("alpha", false)
            .unwrap()
            .borrow()
            .logical_resolution(&world),
        (1920, 1080)
    );
    registry
        .stage("lister", false)
        .unwrap()
        .borrow_mut()
        .activate();
    assert_eq!(
        logs(&world),
        vec!["alpha:Alpha:false,zeta:Zeta:false", "true3"]
    );
}

#[allow(dead_code)]
fn _unused(_: &Path) {}
