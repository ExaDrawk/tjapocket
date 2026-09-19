package com.drawk.tjapocket

import android.view.MotionEvent
import com.drawk.tjapocket.ui.DrumLayout
import com.drawk.tjapocket.ui.pauseControlCanTrigger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GameInputTest {
    @Test fun onlyThePrimaryPointerCanOpenPause() {
        assertTrue(pauseControlCanTrigger(MotionEvent.ACTION_DOWN))
        assertFalse(pauseControlCanTrigger(MotionEvent.ACTION_POINTER_DOWN))
    }

    @Test fun drumFaceIsDon() {
        val d = DrumLayout.DEFAULT
        assertTrue(d.faceIsDon(d.cx, d.cy))
        assertTrue(d.faceIsDon(d.cx - 20f, d.cy + 15f))
    }

    @Test fun rimAndRestOfScreenAreKat() {
        val d = DrumLayout.DEFAULT
        val rim = d.faceR + 8f
        assertFalse(d.faceIsDon(d.cx + rim, d.cy))
        assertFalse(d.faceIsDon(d.cx, d.cy - rim))
        assertFalse(d.faceIsDon(0f, 0f))
        assertFalse(d.faceIsDon(1919f, 1079f))
    }

    @Test fun faceStaysInsideTheDrumBody() {
        assertTrue(DrumLayout.DEFAULT.faceR < DrumLayout.DEFAULT.bodyR)
    }

    @Test fun defaultDrumMatchesDaijiroPlacement() {
        // Measured from Daijiro 3's own gameplay: the drum sits at (11%, 35%)
        // with a body radius of 10% of the field height, overlapping the lane
        // translucently. Sizes here are the virtual 1920x1080 equivalents.
        val d = DrumLayout.DEFAULT
        assertEquals(214f, d.cx)
        assertEquals(376f, d.cy)
        assertEquals(108f, d.bodyR)
        assertTrue(d.faceIsDon(d.cx, d.cy))
    }

    @Test fun bounceMotionPeaksAtTheHitAndDecays() {
        val peak = com.drawk.tjapocket.ui.drumBounceFactor(0f, 120)
        assertEquals(1.15f, peak, 0.001f)
        assertEquals(1f, com.drawk.tjapocket.ui.drumBounceFactor(120f, 120), 0.001f)
        val mid = com.drawk.tjapocket.ui.drumBounceFactor(60f, 120)
        assertTrue(mid > 1f && mid < peak)
    }
}
