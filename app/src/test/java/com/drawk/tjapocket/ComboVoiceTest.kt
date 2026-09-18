package com.drawk.tjapocket

import com.drawk.tjapocket.audio.comboVoiceFor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Numbered combo voice selection (OpenTaiko character voice convention). */
class ComboVoiceTest {
    @Test fun picksTheLargestThresholdAtOrBelowTheCombo() {
        val thresholds = listOf(150, 50, 100)
        assertEquals(50, comboVoiceFor(50, thresholds))
        assertEquals(100, comboVoiceFor(120, thresholds))
        assertEquals(150, comboVoiceFor(999, thresholds))
    }

    @Test fun belowEveryThresholdHasNoVoice() {
        val thresholds = listOf(150, 50, 100)
        assertNull(comboVoiceFor(49, thresholds))
        assertNull(comboVoiceFor(0, thresholds))
    }
}
