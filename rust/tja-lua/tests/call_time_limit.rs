//! The per-call time limit (`script.rs` CALL_TIME_LIMIT_MS, 1500 ms) cuts off a synchronous call, logs the cut-off with
//! its call, and leaves the script usable. A stage's `activate` runs as a coroutine instead (CLuaScript.cs:210-218,
//! an 8 ms resume budget with no per-call limit), so a long load is not cut off.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, World};

/// A script whose `update` never returns, whose `activate` is a load that takes longer than the limit.
const LONG_CALLS: &str = r#"
state = "set before the long part"
function update() while true do end end
function draw() debugLog("draw sees: " .. state) end
function activate(name)
    local n = 0
    while n < 300000000 do n = n + 1 end
    loaded = name
    debugLog("activated " .. name)
end
"#;

/// A `draw` that is slow only on its first call: a cold texture/font load, say. After the
/// cut-off the next call is cheap, so it must draw.
const SLOW_FIRST_DRAW: &str = r#"
local first = true
function draw()
    if first then
        first = false
        local n = 0
        while n < 300000000 do n = n + 1 end
    end
    debugLog("drawn")
end
"#;

/// Writes `script` as a stage module of a fresh skin and returns the skin folder and the module folder.
fn module_of(name: &str, script: &str) -> (PathBuf, PathBuf) {
    let root =
        std::env::temp_dir().join(format!("tja-lua-call-limit-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let skin = root.join("System/Skin");
    let dir = skin.join("Modules/Test");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    (skin, dir)
}

fn vm_of(world: &std::rc::Rc<World>, dir: PathBuf) -> ScriptVm {
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::Stage, "test", dir, false),
    );
    let vm = ScriptVm::new(ctx, &["update", "draw", "activate"], "", |_, _| Ok(()));
    assert!(
        !vm.is_crashed(),
        "the script crashed while loading: {:?}",
        world.drain_notices()
    );
    vm
}

fn log_lines(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

#[test]
fn a_call_past_the_limit_is_cut_off_logged_and_leaves_the_script_usable() {
    let (skin, dir) = module_of("cut-off", LONG_CALLS);
    let world = World::new(Env::new(skin));
    let mut vm = vm_of(&world, dir);

    let started = Instant::now();
    vm.call("update", ());
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(1500),
        "the call was cut off before the limit ({took:?})"
    );

    let logs = log_lines(&world);
    assert!(
        logs.iter()
            .any(|l| l.contains("per-call time limit") && l.contains("update")),
        "no log of the cut-off: {logs:?}"
    );
    let notices = world.drain_notices();
    assert_eq!(
        notices.len(),
        1,
        "the first cut-off shows one error card: {notices:?}"
    );
    assert!(
        notices[0].message.contains("per-call time limit"),
        "{notices:?}"
    );

    // the state set before the cut-off is still there, and another function still runs
    vm.call("draw", ());
    assert!(log_lines(&world)
        .iter()
        .any(|l| l == "draw sees: set before the long part"));
    assert!(world.drain_notices().is_empty());
}

#[test]
fn a_long_activate_runs_as_a_coroutine_and_is_not_cut_off_while_the_same_call_is() {
    let (skin, dir) = module_of("activate", LONG_CALLS);
    let world = World::new(Env::new(skin));
    let mut vm = vm_of(&world, dir);

    // the stage's way: resumed until it finishes, each resume kept to the 8 ms budget
    let started = Instant::now();
    vm.begin_yieldable_with("activate", false, ("Test".to_string(),));
    while vm.step_yieldable().is_some() {}
    let took = started.elapsed();
    assert!(
        took > Duration::from_millis(1500),
        "the activate must outlast the limit to test it ({took:?})"
    );
    let notices = world.drain_notices();
    assert!(
        notices.is_empty(),
        "a coroutine activate is not cut off: {notices:?}"
    );
    assert!(log_lines(&world).iter().any(|l| l == "activated Test"));

    // the same activate as a synchronous call is cut off (the failure the coroutine avoids)
    vm.call("activate", ("Test".to_string(),));
    let notices = world.drain_notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(
        notices[0].message.contains("per-call time limit"),
        "{notices:?}"
    );
    assert!(!log_lines(&world).iter().any(|l| l == "activated Test"));
}

#[test]
fn a_cut_off_draw_is_retried_on_the_next_frame() {
    let (skin, dir) = module_of("retry-draw", SLOW_FIRST_DRAW);
    let world = World::new(Env::new(skin));
    let mut vm = vm_of(&world, dir);

    vm.call("draw", ());
    assert!(
        !log_lines(&world).iter().any(|l| l == "drawn"),
        "the slow first draw was cut off before its log"
    );
    assert!(world
        .drain_notices()
        .iter()
        .any(|n| n.message.contains("per-call time limit")));

    // the load is warm now: the retry is cheap and must draw (C# always calls draw; the cut-off is
    // a safety deviation, not a script error, so it must not poison the call for good)
    vm.call("draw", ());
    assert!(
        log_lines(&world).iter().any(|l| l == "drawn"),
        "the draw after a cut-off was skipped"
    );
}
