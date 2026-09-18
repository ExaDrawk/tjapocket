package com.drawk.tjapocket

import com.drawk.tjapocket.ui.gogoLaneFrame
import org.junit.Assert.assertEquals
import org.junit.Test

class GogoLaneAnimationTest {
    @Test fun followsOpenTaikoEntranceFramesAndSettles() {
        assertEquals(0.2f, gogoLaneFrame(0.0, 195f).scaleY)
        assertEquals(0.2f, gogoLaneFrame(80.0, 195f).scaleY)
        assertEquals(0.4f, gogoLaneFrame(90.0, 195f).scaleY)
        assertEquals(0.6f, gogoLaneFrame(108.0, 195f).scaleY)
        assertEquals(0.8f, gogoLaneFrame(126.0, 195f).scaleY)
        assertEquals(1.0f, gogoLaneFrame(162.0, 195f).scaleY)
        assertEquals(0.0f, gogoLaneFrame(162.0, 195f).offsetY)
        assertEquals(1.0f, gogoLaneFrame(10_000.0, 195f).scaleY)
    }

    @Test fun entranceOffsetNeverExceedsShortLane() {
        assertEquals(10.0f, gogoLaneFrame(0.0, 10f).offsetY)
    }
}
