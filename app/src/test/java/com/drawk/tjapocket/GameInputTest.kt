package com.drawk.tjapocket

import android.view.MotionEvent
import com.drawk.tjapocket.ui.DrumLayout
import com.drawk.tjapocket.ui.pauseControlCanTrigger
import kotlin.math.abs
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
        // Circle-fitted from Daijiro 3's sample-song capture: face center at
        // (49.94% width, 95.22% height), face r=39.03% of height, outline to
        // 40.11%. X is relative to the field width, Y/radii to the height.
        val d = DrumLayout.DEFAULT
        assertEquals(DrumLayout.relative(1920f, 1080f), d)
        assertTrue(abs(d.cx - 958f) < 1f)
        assertTrue(abs(d.cy - 1028f) < 1f)
        assertTrue(abs(d.bodyR - 433f) < 1f)
        assertTrue(abs(d.faceR - 421f) < 1f)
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
