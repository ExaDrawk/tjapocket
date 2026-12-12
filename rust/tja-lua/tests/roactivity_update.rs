//! A ROActivity's `update` runs only while its owner has it activated: the C# callers update it after
//! `Activate` and stop at `Deactivate` (CStageCutScene.Draw, CNamePlate.Update, CModalManager, ...).

mod common;

use common::{logs, Tree};
use tja_lua::modules::ModuleStore;
use tja_lua::ModuleRegistry;

#[test]
fn roactivity_update_runs_only_while_activated() {
    let tree = Tree::new("ro-update-gate");
    tree.write(
        "skin/Modules/ROActivities/clock/Script.lua",
        "function update(ts) debugLog('update ' .. tostring(ts)) end\nfunction draw() end\n",
    );
    let world = tree.world();
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let stage = tree.stage(&world, "gate", "function draw() end\n");
    let clock = world
        .state::<ModuleStore>()
        .roactivity("clock", false)
        .expect("clock is loaded");

    world.set_time(100, 0.016);
    stage.borrow_mut().draw_frame();
    assert!(
        logs(&world).is_empty(),
        "an inactive ROActivity is not updated"
    );

    clock.borrow_mut().activate(());
    world.set_time(116, 0.016);
    stage.borrow_mut().draw_frame();
    assert_eq!(logs(&world), vec!["update 116".to_string()]);

    clock.borrow_mut().deactivate(());
    world.set_time(132, 0.016);
    stage.borrow_mut().draw_frame();
    assert!(
        logs(&world).is_empty(),
        "a deactivated ROActivity stops updating"
    );
}
