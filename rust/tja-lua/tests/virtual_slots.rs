//! VIRTUALSLOTS (LuaVirtualSlotManager.cs, CVirtualSlotManager.cs) and the mounts of the player spots, and the REPLAY
//! global of LuaReplayFunc.cs (no saved replays on the Pocket side).

mod common;

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;

use common::{logs, Tree};
use tja_lua::api::virtual_slots::{
    mount_of, mounted_character, mounted_plate, published_character,
};
use tja_lua::{Ctx, ScriptInfo, ScriptKind, ScriptVm, World};

/// The published mounts are process-wide, so the tests that mount take turns.
static PUBLISHED: Mutex<()> = Mutex::new(());

fn run_on_start(stage: &tja_lua::StageHandle) {
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
}

/// A read-only module (a ROActivity), which runs its script at once (songs.rs `ro_module`).
fn ro_module(world: &Rc<World>, dir: &Path, script: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::ROActivity, "ro", dir, false),
    );
    let _vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
}

#[test]
fn virtual_slot_setters_and_getters_keep_the_source_defaults_and_bounds() {
    let _guard = PUBLISHED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let tree = Tree::new("virtual-slot-fields");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "fields",
        r#"
        VIRTUALSLOTS:SetCharacter(1, "Nijiiro0")
        VIRTUALSLOTS:SetNameplateName(1, "Scout")
        VIRTUALSLOTS:SetNameplateTitle(1, "Hero")
        VIRTUALSLOTS:SetNameplateDan(1, "Gold")
        VIRTUALSLOTS:SetNameplateDanGold(1, true)
        VIRTUALSLOTS:SetNameplateDanType(1, 2)
        VIRTUALSLOTS:SetNameplateType(1, 39)
        VIRTUALSLOTS:SetNameplateRarity(1, 3)
        -- a folder of nil is "None" (LuaVirtualSlotManager.cs:33), a name of nil is "VSlot" (:59)
        VIRTUALSLOTS:SetCharacter(2, nil)
        VIRTUALSLOTS:SetNameplateName(2, nil)
        -- slots outside 1..5 read and write nothing (CVirtualSlotManager.cs:153-155)
        VIRTUALSLOTS:SetCharacter(6, "Nijiiro0")
        debugLog(table.concat({
            VIRTUALSLOTS:GetCharacter(1), VIRTUALSLOTS:GetNameplateName(1), VIRTUALSLOTS:GetNameplateTitle(1),
            VIRTUALSLOTS:GetNameplateDan(1), VIRTUALSLOTS:GetCharacter(2), VIRTUALSLOTS:GetNameplateName(2),
            VIRTUALSLOTS:GetCharacter(6), VIRTUALSLOTS:GetNameplateName(0), VIRTUALSLOTS:GetPuchichara(3),
        }, ","))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["Nijiiro0,Scout,Hero,Gold,None,VSlot,None,VSlot,None".to_string()]
    );
}

#[test]
fn mounts_redirect_a_spot_to_a_virtual_slot_or_another_save_and_back() {
    let _guard = PUBLISHED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let tree = Tree::new("virtual-slot-mounts");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "mounts",
        r#"
        VIRTUALSLOTS:SetCharacter(1, "Nijiiro0")
        VIRTUALSLOTS:SetNameplateName(1, "Scout")
        VIRTUALSLOTS:MountSlot(2, "V1")
        VIRTUALSLOTS:MountSlot(9, "V1")
        "#,
    );
    run_on_start(&stage);
    // spot 2 (index 1) draws V1's character and nameplate (GetCharacterIndex, GetNameplateOverride)
    assert_eq!(mount_of(&world, 1).as_deref(), Some("V1"));
    assert_eq!(mounted_character(&world, 1).as_deref(), Some("Nijiiro0"));
    assert_eq!(
        mounted_plate(&world, 1).map(|plate| plate.name),
        Some("Scout".to_string())
    );
    // the performer of the play screen draws the same character (published with the mount)
    assert_eq!(published_character(1).as_deref(), Some("Nijiiro0"));
    assert_eq!(published_character(0), None);
    // spot 1 is unmounted, and the out-of-range spot 9 mounted nothing
    assert_eq!(mount_of(&world, 0), None);
    assert_eq!(mounted_character(&world, 0), None);
    assert!(mounted_plate(&world, 0).is_none());
    assert_eq!(mount_of(&world, 4), None);

    // a mount to another save draws that save's character and no nameplate override (cs:172-181 for another player)
    let stage = tree.stage(&world, "back", r#"VIRTUALSLOTS:MountSlot(2, "1P")"#);
    run_on_start(&stage);
    assert_eq!(mount_of(&world, 1).as_deref(), Some("1P"));
    assert!(mounted_character(&world, 1).is_some());
    assert!(mounted_plate(&world, 1).is_none());
    assert!(published_character(1).is_some());
}

#[test]
fn a_read_only_module_changes_no_virtual_slot_and_mounts_nothing() {
    // LuaVirtualSlotManager.cs:15-19: the setters and MountSlot log an error and change nothing in a read-only module
    let _guard = PUBLISHED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let tree = Tree::new("virtual-slot-readonly");
    let world = tree.world();
    ro_module(
        &world,
        &tree.path("Modules/ROActivities/ro"),
        r#"
        VIRTUALSLOTS:SetCharacter(1, "Nijiiro0")
        VIRTUALSLOTS:MountSlot(2, "V1")
        "#,
    );
    assert_eq!(mount_of(&world, 1), None);
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|notice| notice.message)
        .collect();
    assert!(
        notices.iter().any(|message| message.contains("read-only")),
        "{notices:?}"
    );
    let stage = tree.stage(&world, "check", r#"debugLog(VIRTUALSLOTS:GetCharacter(1))"#);
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["None".to_string()]);
}

#[test]
fn replay_lists_nothing_and_watches_nothing_on_the_pocket_side() {
    let tree = Tree::new("replay-empty");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "replay",
        r#"
        local handle = REPLAY:ListReplaysAsync("", "", 0, 5, "")
        debugLog(table.concat({
            tostring(#REPLAY:ListReplays("", "", 0, 5)),
            tostring(REPLAY:Watch("replay.tjr")),
            tostring(REPLAY.MODFLAG.Mirror),
            tostring(REPLAY.MODFLAG.TimedHard),
            tostring(handle.IsDone),
            tostring(#handle.Result),
        }, ","))
        "#,
    );
    run_on_start(&stage);
    // LuaReplayFunc.cs:11-13 (an empty array), :37-49 (a file that cannot be watched), :52-69 (the EModFlag bits)
    assert_eq!(logs(&world), vec!["0,false,1,16384,true,0".to_string()]);
}
