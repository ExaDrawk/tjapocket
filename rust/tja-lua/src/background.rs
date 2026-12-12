//! A background module of the result stage: OpenTaiko's `LuaBackgroundWrapper` (CStageResult.cs:785-795). The folder's
//! `Script.lua` runs in its own VM. It is activated once (`onStart`), then every frame gets `update(timestamp, state)`
//! and `draw(state)`, where `state` is the `LuaBackgroundState` table the skin reads (player count, the P1 colour, the
//! language and each player's clear). `skipAnime()` (CStageResult.cs:946) and `clearIn`/`clearOut` are forwarded.

use std::path::PathBuf;
use std::rc::Rc;

use mlua::{Lua, MultiValue, Table, Value};

use crate::modules::{create_background, ModuleHandle};
use crate::world::World;

/// The fields of OpenTaiko's `LuaBackgroundState` that the result backgrounds read.
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundState {
    pub player_count: i64,
    pub p1_is_blue: bool,
    pub lang: String,
    /// Each player's clear (`isClear[i]`, 0-based).
    pub is_clear: [bool; 5],
    /// Each player's final gauge (`gauge[i]`, 0-based; LuaBackgroundWrapper.cs:31).
    pub gauge: [f64; 5],
    /// `timeStamp`: the chart-synced time in seconds, -1 when there is none (LuaBackgroundWrapper.cs:34).
    pub timestamp: f64,
}

impl Default for BackgroundState {
    fn default() -> Self {
        BackgroundState {
            player_count: 1,
            p1_is_blue: false,
            lang: "ja".into(),
            is_clear: [false; 5],
            gauge: [0.0; 5],
            timestamp: -1.0,
        }
    }
}

fn state_table(lua: &Lua, state: &BackgroundState) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("playerCount", state.player_count)?;
    table.set("p1IsBlue", state.p1_is_blue)?;
    table.set("lang", state.lang.as_str())?;
    table.set("timeStamp", state.timestamp)?;
    let clear = lua.create_table()?;
    let gauge = lua.create_table()?;
    // C# hands over the live CLR arrays, which Lua indexes from 0.
    for (player, (cleared, value)) in state.is_clear.iter().zip(&state.gauge).enumerate() {
        clear.set(player, *cleared)?;
        gauge.set(player, *value)?;
    }
    table.set("isClear", clear)?;
    table.set("gauge", gauge)?;
    Ok(table)
}

/// One activated background (`Activate`: `onStart` runs at once).
pub struct LuaBackground {
    module: ModuleHandle,
    state: BackgroundState,
}

impl LuaBackground {
    /// Loads the background of `dir` (its `Script.lua`) and runs its `onStart`.
    pub fn open(
        world: &Rc<World>,
        name: &str,
        dir: PathBuf,
        state: BackgroundState,
    ) -> LuaBackground {
        let module = create_background(world, name, dir);
        module.borrow_mut().call("onStart", ());
        LuaBackground { module, state }
    }

    /// The state the next frames are drawn with.
    pub fn set_state(&mut self, state: BackgroundState) {
        self.state = state;
    }

    /// One frame: `update(timestamp, state)` then `draw(state)`.
    pub fn frame(&mut self) {
        let lua = self.module.borrow().vm.lua.clone();
        let Ok(table) = state_table(&lua, &self.state) else {
            return;
        };
        let mut module = self.module.borrow_mut();
        // `update(timestamp, state)`: ModuleHandle::update adds the timestamp, so only the state is passed
        // here (LuaBackgroundWrapper.cs:226; the script reads the chart time from `state.timeStamp`).
        module.update(MultiValue::from_vec(vec![Value::Table(table.clone())]));
        module.draw(MultiValue::from_vec(vec![Value::Table(table)]));
    }

    /// `skipAnime()`: the background jumps to the end of its animation (the decide skip, CStageResult.cs:946).
    pub fn skip_anime(&mut self) {
        self.module.borrow_mut().call("skipAnime", ());
    }

    /// `clearIn(player)` / `clearOut(player)`: a player's clear animation starts or ends.
    pub fn clear_in(&mut self, player: i64) {
        self.module.borrow_mut().call("clearIn", (player,));
    }

    pub fn clear_out(&mut self, player: i64) {
        self.module.borrow_mut().call("clearOut", (player,));
    }
}
