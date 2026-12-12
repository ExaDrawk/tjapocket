//! `LuaUnlockCondition` from Lua: a nameplate's `unlock` (Nameplates.json) read through
//! `NAMEPLATESLIST`, judged against the score store's play records (CUnlockConditionFactory, BestPlayRecords).

mod common;

use common::{logs, Tree};
use tja_lua::api::savefile::SaveFileSource;

const NAMEPLATES: &str = r#"{
  "pack": "opentaiko",
  "name": { "strings": { "default": "OpenTaiko" } },
  "nameplates": [
    { "key": "0", "title": "Beginner", "type": 0, "rarity": "Common" },
    { "key": "1", "title": "Clear Oni", "type": 39, "rarity": "Common",
      "unlock": { "condition": "dp", "values": [0, 2, 1], "type": "me", "references": [] } },
    { "key": "2", "title": "FC Oni", "type": 39, "rarity": "Common",
      "unlock": { "condition": "dp", "values": [0, 3, 1], "type": "me", "references": [] } },
    { "key": "3", "title": "Mystery", "type": 39, "rarity": "Rare",
      "unlock": { "condition": "xx", "values": [1], "type": "me", "references": [] } }
  ]
}"#;

#[test]
fn nameplate_conditions_are_judged_against_the_play_records() {
    let tree = Tree::new("unlock-lua");
    tree.write("Databases/Nameplates/Nameplates.json", NAMEPLATES);
    // One Easy chart cleared (stored 1 = clear), so "Easy at clear" is met and "Easy at FC" is not.
    tree.write(
        "score.txt",
        "medals=0\nsong\t/songs/a.tja\ncourse\t0\t800000\t5\t1\t1\t0\n",
    );
    let world = tree.world();
    world
        .state::<SaveFileSource>()
        .set_score_store(tree.path("score.txt"));
    let stage = tree.stage(
        &world,
        "unlock",
        r#"
        local clear = NAMEPLATESLIST:GetById("1").UnlockCondition
        debugLog(tostring(clear.HasCondition) .. "|" .. clear:GetConditionType() .. "|" .. tostring(clear:IsUnlockable(0)) .. "|" .. tostring(clear:GetCoinPrice()))
        local fc = NAMEPLATESLIST:GetById("2").UnlockCondition
        debugLog(tostring(fc:IsUnlockable(0)) .. "|" .. tostring(fc:GetBlockedMessage(0) ~= ""))
        local none = NAMEPLATESLIST:GetById("0").UnlockCondition
        debugLog(tostring(none.HasCondition) .. "|" .. tostring(none:IsUnlockable(0)) .. "|" .. none:GetConditionType() .. "|" .. tostring(none:GetBlockedMessage(0)))
        local unknown = NAMEPLATESLIST:GetById("3").UnlockCondition
        debugLog(unknown:GetConditionType() .. "|" .. tostring(unknown:IsUnlockable(0)) .. "|" .. unknown:GetConditionMessage())
        "#,
    );
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
    let lines = logs(&world);
    // Easy at clear is met; the price is 0 for a non-coin condition
    assert_eq!(lines[0], "true|dp|true|0");
    // Easy at FC is not met; a non-coin condition gives no blocked text (C# null -> "")
    assert_eq!(lines[1], "false|false");
    // no condition: HasCondition false, unlockable, no type, no text
    assert_eq!(lines[2], "false|true||");
    // an unknown condition id is the error condition, with its fixed message
    assert_eq!(lines[3], "error|false|Unlock condition fetching failed");
}
