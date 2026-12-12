//! GRAPHICS (LuaGraphicsFunc): a scissor clip in logical coordinates, `SetClip` / `ClearClip`.
//! `SetClip` replaces the previous rectangle (no stack); the frame starts with no clip, which is the
//! `ScissorTest` reset the C# frame loop does. Logical rounding is `Frame::set_clip`'s (floor/ceil).

use mlua::{Lua, Result, Value};

use crate::ctx::Ctx;

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "SetClip",
        lua.create_function(move |_, (_this, x, y, w, h): (Value, f64, f64, f64, f64)| {
            c.world()
                .with_frame(|frame| frame.set_clip(x as f32, y as f32, w as f32, h as f32));
            Ok(())
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "ClearClip",
        lua.create_function(move |_, _this: Value| {
            c.world().with_frame(|frame| frame.clear_clip());
            Ok(())
        })?,
    )?;

    lua.globals().set("GRAPHICS", table)
}
