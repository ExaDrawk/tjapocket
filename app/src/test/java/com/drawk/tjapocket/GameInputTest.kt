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
        assertTrue(d.faceIsDon(d.cx - 60f, d.cy + 40f))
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

    @Test fun defaultDrumCoversDaijiroScale() {
        // Daijiro 3's 中 drum is ~600px wide on a 1280 field; ours must stay in that league.
        val d = DrumLayout.DEFAULT
        assertTrue(d.bodyR * 2f >= 600f)
    }

    @Test fun bounceMotionPeaksAtTheHitAndDecays() {
        val peak = com.drawk.tjapocket.ui.drumBounceFactor(0f, 120)
        assertEquals(1.15f, peak, 0.001f)
        assertEquals(1f, com.drawk.tjapocket.ui.drumBounceFactor(120f, 120), 0.001f)
        val mid = com.drawk.tjapocket.ui.drumBounceFactor(60f, 120)
        assertTrue(mid > 1f && mid < peak)
    }
}
