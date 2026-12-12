package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class NativeRollsPerSecTest {
    @Test fun defaultsAreOpenTaikoValues() {
        assertEquals(15, NativePlayerPreferences.OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC)
        assertEquals(15, NativePlayerPreferences.defaultValue("rolls-per-sec"))
        assertEquals(30, NativePlayerPreferences.OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC)
        assertEquals(30, NativePlayerPreferences.defaultValue("balloon-hits-per-sec"))
    }

    @Test fun rangeIsOpenTaikoOptionRange() {
        assertEquals(-1, NativePlayerPreferences.PER_SEC_MIN)
        assertEquals(1000, NativePlayerPreferences.PER_SEC_MAX)
        assertEquals("uncapped", -1L, NativePlayerPreferences.checkedPerSec(-1).toLong())
        assertEquals("no autoroll", 0L, NativePlayerPreferences.checkedPerSec(0).toLong())
        assertEquals(20, NativePlayerPreferences.checkedPerSec(20))
    }

    @Test fun rejectsValuesOutsideTheOptionRange() {
        assertThrows(IllegalArgumentException::class.java) { NativePlayerPreferences.checkedPerSec(-2) }
        assertThrows(IllegalArgumentException::class.java) { NativePlayerPreferences.checkedPerSec(1001) }
    }

    @Test fun namesUncappedAndNoneInsteadOfNumbers() {
        assertEquals("無制限", NativePlayerPreferences.describeRollsPerSec(-1))
        assertEquals("連打しない", NativePlayerPreferences.describeRollsPerSec(0))
        assertEquals("15回/秒", NativePlayerPreferences.describeRollsPerSec(15))
        assertEquals("無制限", NativePlayerPreferences.describeBalloonHitsPerSec(-1))
        assertEquals("自動で打たない", NativePlayerPreferences.describeBalloonHitsPerSec(0))
        assertEquals("30回/秒", NativePlayerPreferences.describeBalloonHitsPerSec(30))
    }
}
