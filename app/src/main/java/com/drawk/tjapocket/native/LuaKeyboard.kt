package com.drawk.tjapocket.native

import android.view.KeyEvent

/**
 * The hardware keyboard path shared by every Lua screen. OpenTaiko's Lua reads keys by their
 * SlimDX name (`INPUT:KeyboardPressed("LeftControl")`, `LuaInput.cs:83-130`), so an Android key is
 * forwarded under the same name the PC's `DeviceConstantConverter.DIKtoKey` produces.
 */
internal object LuaKeyboard {
    /** The SlimDX key name of [keyCode], or null when the key has none there. */
    fun name(keyCode: Int): String? = when (keyCode) {
        KeyEvent.KEYCODE_ESCAPE -> "Escape"
        KeyEvent.KEYCODE_0 -> "D0"
        KeyEvent.KEYCODE_1 -> "D1"
        KeyEvent.KEYCODE_2 -> "D2"
        KeyEvent.KEYCODE_3 -> "D3"
        KeyEvent.KEYCODE_4 -> "D4"
        KeyEvent.KEYCODE_5 -> "D5"
        KeyEvent.KEYCODE_6 -> "D6"
        KeyEvent.KEYCODE_7 -> "D7"
        KeyEvent.KEYCODE_8 -> "D8"
        KeyEvent.KEYCODE_9 -> "D9"
        KeyEvent.KEYCODE_MINUS -> "Minus"
        KeyEvent.KEYCODE_EQUALS -> "Equals"
        KeyEvent.KEYCODE_DEL -> "Backspace"
        KeyEvent.KEYCODE_TAB -> "Tab"
        KeyEvent.KEYCODE_A -> "A"
        KeyEvent.KEYCODE_B -> "B"
        KeyEvent.KEYCODE_C -> "C"
        KeyEvent.KEYCODE_D -> "D"
        KeyEvent.KEYCODE_E -> "E"
        KeyEvent.KEYCODE_F -> "F"
        KeyEvent.KEYCODE_G -> "G"
        KeyEvent.KEYCODE_H -> "H"
        KeyEvent.KEYCODE_I -> "I"
        KeyEvent.KEYCODE_J -> "J"
        KeyEvent.KEYCODE_K -> "K"
        KeyEvent.KEYCODE_L -> "L"
        KeyEvent.KEYCODE_M -> "M"
        KeyEvent.KEYCODE_N -> "N"
        KeyEvent.KEYCODE_O -> "O"
        KeyEvent.KEYCODE_P -> "P"
        KeyEvent.KEYCODE_Q -> "Q"
        KeyEvent.KEYCODE_R -> "R"
        KeyEvent.KEYCODE_S -> "S"
        KeyEvent.KEYCODE_T -> "T"
        KeyEvent.KEYCODE_U -> "U"
        KeyEvent.KEYCODE_V -> "V"
        KeyEvent.KEYCODE_W -> "W"
        KeyEvent.KEYCODE_X -> "X"
        KeyEvent.KEYCODE_Y -> "Y"
        KeyEvent.KEYCODE_Z -> "Z"
        KeyEvent.KEYCODE_LEFT_BRACKET -> "LeftBracket"
        KeyEvent.KEYCODE_RIGHT_BRACKET -> "RightBracket"
        KeyEvent.KEYCODE_ENTER -> "Return"
        KeyEvent.KEYCODE_CTRL_LEFT -> "LeftControl"
        KeyEvent.KEYCODE_SEMICOLON -> "Semicolon"
        KeyEvent.KEYCODE_APOSTROPHE -> "Apostrophe"
        KeyEvent.KEYCODE_GRAVE -> "Grave"
        KeyEvent.KEYCODE_SHIFT_LEFT -> "LeftShift"
        KeyEvent.KEYCODE_BACKSLASH -> "Backslash"
        KeyEvent.KEYCODE_COMMA -> "Comma"
        KeyEvent.KEYCODE_PERIOD -> "Period"
        KeyEvent.KEYCODE_SLASH -> "Slash"
        KeyEvent.KEYCODE_SHIFT_RIGHT -> "RightShift"
        KeyEvent.KEYCODE_NUMPAD_MULTIPLY -> "NumberPadStar"
        KeyEvent.KEYCODE_ALT_LEFT -> "LeftAlt"
        KeyEvent.KEYCODE_SPACE -> "Space"
        KeyEvent.KEYCODE_CAPS_LOCK -> "CapsLock"
        KeyEvent.KEYCODE_F1 -> "F1"
        KeyEvent.KEYCODE_F2 -> "F2"
        KeyEvent.KEYCODE_F3 -> "F3"
        KeyEvent.KEYCODE_F4 -> "F4"
        KeyEvent.KEYCODE_F5 -> "F5"
        KeyEvent.KEYCODE_F6 -> "F6"
        KeyEvent.KEYCODE_F7 -> "F7"
        KeyEvent.KEYCODE_F8 -> "F8"
        KeyEvent.KEYCODE_F9 -> "F9"
        KeyEvent.KEYCODE_F10 -> "F10"
        KeyEvent.KEYCODE_F11 -> "F11"
        KeyEvent.KEYCODE_F12 -> "F12"
        KeyEvent.KEYCODE_NUM_LOCK -> "NumberLock"
        KeyEvent.KEYCODE_SCROLL_LOCK -> "ScrollLock"
        KeyEvent.KEYCODE_NUMPAD_7 -> "NumberPad7"
        KeyEvent.KEYCODE_NUMPAD_8 -> "NumberPad8"
        KeyEvent.KEYCODE_NUMPAD_9 -> "NumberPad9"
        KeyEvent.KEYCODE_NUMPAD_SUBTRACT -> "NumberPadMinus"
        KeyEvent.KEYCODE_NUMPAD_4 -> "NumberPad4"
        KeyEvent.KEYCODE_NUMPAD_5 -> "NumberPad5"
        KeyEvent.KEYCODE_NUMPAD_6 -> "NumberPad6"
        KeyEvent.KEYCODE_NUMPAD_ADD -> "NumberPadPlus"
        KeyEvent.KEYCODE_NUMPAD_1 -> "NumberPad1"
        KeyEvent.KEYCODE_NUMPAD_2 -> "NumberPad2"
        KeyEvent.KEYCODE_NUMPAD_3 -> "NumberPad3"
        KeyEvent.KEYCODE_NUMPAD_0 -> "NumberPad0"
        KeyEvent.KEYCODE_NUMPAD_DOT -> "NumberPadPeriod"
        KeyEvent.KEYCODE_NUMPAD_EQUALS -> "NumberPadEquals"
        KeyEvent.KEYCODE_NUMPAD_ENTER -> "NumberPadEnter"
        KeyEvent.KEYCODE_CTRL_RIGHT -> "RightControl"
        KeyEvent.KEYCODE_ALT_RIGHT -> "RightAlt"
        KeyEvent.KEYCODE_SYSRQ -> "PrintScreen"
        KeyEvent.KEYCODE_BREAK -> "Pause"
        KeyEvent.KEYCODE_MOVE_HOME -> "Home"
        KeyEvent.KEYCODE_DPAD_UP -> "UpArrow"
        KeyEvent.KEYCODE_PAGE_UP -> "PageUp"
        KeyEvent.KEYCODE_DPAD_LEFT -> "LeftArrow"
        KeyEvent.KEYCODE_DPAD_RIGHT -> "RightArrow"
        KeyEvent.KEYCODE_MOVE_END -> "End"
        KeyEvent.KEYCODE_DPAD_DOWN -> "DownArrow"
        KeyEvent.KEYCODE_PAGE_DOWN -> "PageDown"
        KeyEvent.KEYCODE_INSERT -> "Insert"
        KeyEvent.KEYCODE_FORWARD_DEL -> "Delete"
        KeyEvent.KEYCODE_META_LEFT -> "LeftWindowsKey"
        KeyEvent.KEYCODE_META_RIGHT -> "RightWindowsKey"
        KeyEvent.KEYCODE_MENU -> "Applications"
        else -> null
    }
}

/**
 * Forwards hardware keys to the shared Lua keyboard state and releases them when the screen
 * pauses, so a key held across a screen change does not stay down.
 */
internal class LuaKeyForwarder {
    private val down = HashSet<Int>()

    /** True when the event was a named key (sent down or up). */
    fun forward(event: KeyEvent): Boolean {
        val name = LuaKeyboard.name(event.keyCode) ?: return false
        when (event.action) {
            KeyEvent.ACTION_DOWN -> if (down.add(event.keyCode)) NativeBridge.nativeLuaKey(name, true)
            KeyEvent.ACTION_UP -> if (down.remove(event.keyCode)) NativeBridge.nativeLuaKey(name, false)
            else -> return false
        }
        return true
    }

    fun releaseAll() {
        for (code in down) LuaKeyboard.name(code)?.let { NativeBridge.nativeLuaKey(it, false) }
        down.clear()
    }
}
