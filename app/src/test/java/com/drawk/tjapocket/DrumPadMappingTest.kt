package com.drawk.tjapocket

import android.view.KeyEvent
import com.drawk.tjapocket.native.DEFAULT_PAD_KEY_CODES
import com.drawk.tjapocket.native.luaPadForDrumKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The drum areas and DFJK keys reach the Lua menus through one table; these pin it to OpenTaiko's EPad ids. */
class DrumPadMappingTest {
    @Test fun drumAreasReachTheLuaPadsOfOpenTaiko() {
        // tja-lua api/input.rs: LRED = 12, RRED = 13, LBLUE = 14, RBLUE = 15 (EPad).
        assertEquals(listOf(12, 13, 14, 15), (0..3).map { luaPadForDrumKind(it) })
        assertNull(luaPadForDrumKind(4))
        assertNull(luaPadForDrumKind(-1))
    }

    @Test fun defaultKeysSendTheSameAreaAsTheDrum() {
        // F = DonLeft (LRed), J = DonRight (RRed), D = KaLeft (LBlue), K = KaRight (RBlue).
        val keys = DEFAULT_PAD_KEY_CODES.toList()
        assertEquals(listOf(KeyEvent.KEYCODE_F, KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_K), keys)
        assertEquals(listOf(12, 13, 14, 15), keys.indices.map { luaPadForDrumKind(it) })
    }

}
