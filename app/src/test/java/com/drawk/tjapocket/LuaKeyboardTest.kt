package com.drawk.tjapocket

import android.view.KeyEvent
import com.drawk.tjapocket.native.LuaKeyboard
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Hardware keys reach the Lua INPUT by the SlimDX names the skins read (OpenTaiko's LuaInput.cs). */
class LuaKeyboardTest {
    @Test fun shortcutKeysUseTheNamesTheSkinWaitsFor() {
        // song_select_core/shortcuts.lua: favorite = LeftControl, favorites_folder = F2.
        assertEquals("LeftControl", LuaKeyboard.name(KeyEvent.KEYCODE_CTRL_LEFT))
        assertEquals("F2", LuaKeyboard.name(KeyEvent.KEYCODE_F2))
        assertEquals("RightControl", LuaKeyboard.name(KeyEvent.KEYCODE_CTRL_RIGHT))
        assertEquals("Tab", LuaKeyboard.name(KeyEvent.KEYCODE_TAB))
        assertEquals("PageUp", LuaKeyboard.name(KeyEvent.KEYCODE_PAGE_UP))
        assertEquals("PageDown", LuaKeyboard.name(KeyEvent.KEYCODE_PAGE_DOWN))
    }

    @Test fun navigationAndLettersUseOpenTaikosNames() {
        assertEquals("Return", LuaKeyboard.name(KeyEvent.KEYCODE_ENTER))
        assertEquals("Escape", LuaKeyboard.name(KeyEvent.KEYCODE_ESCAPE))
        assertEquals("UpArrow", LuaKeyboard.name(KeyEvent.KEYCODE_DPAD_UP))
        assertEquals("DownArrow", LuaKeyboard.name(KeyEvent.KEYCODE_DPAD_DOWN))
        assertEquals("LeftArrow", LuaKeyboard.name(KeyEvent.KEYCODE_DPAD_LEFT))
        assertEquals("RightArrow", LuaKeyboard.name(KeyEvent.KEYCODE_DPAD_RIGHT))
        assertEquals("A", LuaKeyboard.name(KeyEvent.KEYCODE_A))
        assertEquals("D1", LuaKeyboard.name(KeyEvent.KEYCODE_1))
    }

    @Test fun keysWithoutASlimDXNameAreNotForwarded() {
        assertNull(LuaKeyboard.name(KeyEvent.KEYCODE_BACK))
        assertNull(LuaKeyboard.name(KeyEvent.KEYCODE_VOLUME_UP))
    }
}
