package com.drawk.tjapocket

import com.drawk.tjapocket.audio.mediaClockCorrection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AudioClockTest {
    @Test fun mediaPositionIsNotOffsetTwiceAfterSeek() {
        assertEquals(0.0, mediaClockCorrection(5100.0, 5100) ?: Double.NaN, 0.001)
    }

    @Test fun smallMediaClockDriftIsAppliedGradually() {
        assertEquals(-50.0, mediaClockCorrection(5200.0, 5000) ?: Double.NaN, 0.001)
    }

    @Test fun largeDriftAndInitialZeroAreNotSnapped() {
        assertNull(mediaClockCorrection(5000.0, 0))
        assertNull(mediaClockCorrection(5500.0, 5000))
    }
}
