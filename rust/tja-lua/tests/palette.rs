//! Palette gradients: `character:SetPaletteGradient` stores the player's slot, which
//! `CHARACTER:GetPlayerGradientMap` reads back (CLuaCharacter.cs:57-72, :276; PaletteManager.cs).

mod common;

use std::sync::Arc;

use common::{logs, Tree};
use tja_lua::api::color::{palette_cache_key, palette_entry};

#[test]
fn palette_cache_key_matches_csharp_build_cache_key() {
    // blend 2dp, then pos% 2dp and the bytes; the alpha 127.5 rounds to even (128), as Math.Round does.
    let stops = [(0.0, 1.0, 0.0, 0.0, 1.0), (1.0, 0.0, 0.0, 1.0, 0.5)];
    assert_eq!(
        palette_cache_key(&stops, 0.5),
        "0.50|0.00;255;0;0|100.00;0;0;255;128"
    );
}

#[test]
fn the_same_stops_and_blend_share_one_cached_map() {
    let tree = Tree::new("palette-cache");
    let world = tree.world();
    let stops = [(0.0, 1.0, 0.0, 0.0, 1.0), (1.0, 0.0, 0.0, 1.0, 1.0)];
    let first = palette_entry(&world, &stops, 0.5).expect("two stops make a map");
    let second = palette_entry(&world, &stops, 0.5).expect("cached");
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(first.blend, 0.5);
    // a blend above one is clamped in the entry (PaletteGradientEntry's Math.Clamp)
    let loud = palette_entry(&world, &stops, 3.0).expect("a new key");
    assert_eq!(loud.blend, 1.0);
    // fewer than two stops make no map
    assert!(palette_entry(&world, &stops[..1], 0.5).is_none());
}

fn run_on_start(stage: &tja_lua::StageHandle) {
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
}

#[test]
fn player_palette_is_read_back_through_get_player_gradient_map() {
    let tree = Tree::new("palette-lua");
    let world = tree.world();
    let stage = tree.stage(
        &world,
        "pal",
        r#"
        local stops = { {0, 255, 0, 0}, {1, 0, 0, 255} }
        local c = CHARACTER:GetPlayerCharacter(0)
        debugLog(tostring(CHARACTER:GetPlayerGradientMap(0)))
        c:SetPaletteGradient(stops, 0.5)
        local g = CHARACTER:GetPlayerGradientMap(0)
        debugLog(tostring(g ~= nil) .. "," .. tostring(g.BlendStrength))
        debugLog(tostring(CHARACTER:GetPlayerGradientMap(1)))
        -- one stop: the entry is cleared but the slot keeps its map (LuaCharacter.cs:57-64)
        c:SetPaletteGradient({ {0, 0, 0, 0} }, 1.0)
        debugLog(tostring(CHARACTER:GetPlayerGradientMap(0) ~= nil))
        c:SetPaletteGradient(nil)
        debugLog(tostring(CHARACTER:GetPlayerGradientMap(0)))
        debugLog(tostring(CHARACTER:GetPlayerGradientMap(7)))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["nil", "true,0.5", "nil", "true", "nil", "nil"]
    );
}
