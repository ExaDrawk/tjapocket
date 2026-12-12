//! `REPLAY` (LuaReplayFunc.cs): the saved replays of a chart, and watching one. Pocket keeps no replay library: a play's
//! input record (`tja_core::Replay`, the TJRP format) is taken by the session and never saved, so the saved list is empty
//! and no replay can be watched. The functions keep the C# shape, so a skin's best-plays list draws its empty state
//! instead of failing on a missing global. Saving replays (and reading the C# CSongReplay files) is not on the Pocket side.

use mlua::{Lua, MultiValue, Result};

use crate::ctx::Ctx;

/// `LuaReplayFunc.ModFlag` (LuaReplayFunc.cs:52-69), the bit values of `CSongReplay.EModFlag` (CSongReplay.cs:37-53).
const MOD_FLAGS: [(&str, i64); 16] = [
    ("None", 0),
    ("Mirror", 1 << 0),
    ("Random", 1 << 1),
    ("SuperRandom", 1 << 2),
    ("Invisible", 1 << 3),
    ("PerfectMemory", 1 << 4),
    ("Avalanche", 1 << 5),
    ("Minesweeper", 1 << 6),
    ("Just", 1 << 7),
    ("Safe", 1 << 8),
    ("DynamicBeat", 1 << 9),
    ("Hidden", 1 << 10),
    ("Flashlight", 1 << 11),
    ("Flawless", 1 << 12),
    ("Timed", 1 << 13),
    ("TimedHard", 1 << 14),
];

/// `REPLAY`: `ListReplays`, `ListReplaysAsync`, `Watch` and `MODFLAG` (LuaReplayFunc.cs:11-69).
pub fn install(lua: &Lua, _ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;
    // no saved replays: an empty array, as tListReplays gives for a chart without any (LuaReplayFunc.cs:11-13)
    table.set(
        "ListReplays",
        lua.create_function(|lua, _: MultiValue| lua.create_table())?,
    )?;
    // the list is ready at once and empty (LuaReplayFunc.cs:25-32)
    table.set(
        "ListReplaysAsync",
        lua.create_function(|lua, _: MultiValue| {
            let handle = lua.create_table()?;
            handle.set("IsDone", true)?;
            handle.set("Result", lua.create_table()?)?;
            Ok(handle)
        })?,
    )?;
    // nothing to watch: the load fails, so the watch is refused (LuaReplayFunc.cs:37-49 returns false for it)
    table.set("Watch", lua.create_function(|_, _: MultiValue| Ok(false))?)?;
    let flags = lua.create_table()?;
    for (name, bit) in MOD_FLAGS {
        flags.set(name, bit)?;
    }
    table.set("MODFLAG", flags)?;
    lua.globals().set("REPLAY", table)
}
