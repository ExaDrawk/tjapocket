package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Test

class LuaBackActionTest {
    // The Lua select forwards Back as its Cancel pad, so the skin (song_select_core) decides the
    // destination; the default keeps the platform finish.
    @Test fun theLuaSelectForwardsBackAsCancel() {
        assertEquals(LuaBackAction.CANCEL_PAD, luaBackAction(forwardCancel = true))
        assertEquals(LuaBackAction.FINISH, luaBackAction(forwardCancel = false))
    }
}
