package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NativeControlLayerTest {
    // Dan confirm buttons on a 1280x720 stage: left [100,400)x[600,680), right [880,1180)x[600,680).
    private val buttons = listOf(
        floatArrayOf(100f, 600f, 400f, 680f),
        floatArrayOf(880f, 600f, 1180f, 680f),
    )

    // Lower drum: centre (640,360), radius 400 (the face is inside the circle, the rim outside it).
    private fun route(x: Float, y: Float, controls: List<FloatArray>): String {
        val control = nativeControlIndexAt(x, y, controls)
        if (control >= 0) return "control$control"
        return "drum${nativeTouchKind(x, y, 640f, 360f, 400f)}"
    }

    @Test fun tapOnAButtonBelongsToThatButton() {
        assertEquals("control0", route(250f, 640f, buttons))
        assertEquals("control1", route(1000f, 640f, buttons))
    }

    @Test fun tapOutsideEveryButtonReachesTheDrumRimAndFace() {
        assertEquals("drum2", route(100f, 300f, buttons)) // rim, left: Ka
        assertEquals("drum3", route(1200f, 300f, buttons)) // rim, right: Ka
        assertEquals("drum0", route(600f, 640f, buttons)) // face, left half: Don (below the buttons' row)
        assertEquals("drum1", route(680f, 360f, buttons)) // face, right half: Don
    }

    @Test fun buttonAboveTheFaceTakesTheTouchFromTheDrum() {
        // This button lies on the drum's face. Its area is the button's; the same point off the button is the face.
        val overFace = listOf(floatArrayOf(500f, 600f, 700f, 680f))
        assertEquals("control0", route(600f, 640f, overFace))
        assertEquals("drum0", route(600f, 640f, emptyList()))
    }

    @Test fun confirmPadRimsMoveFocusAndFacesPressTheFocusedButton() {
        assertEquals(ConfirmPadStep.PRESS_START, confirmPadStep(0, startFocused = true))
        assertEquals(ConfirmPadStep.PRESS_BACK, confirmPadStep(1, startFocused = false))
        assertEquals(ConfirmPadStep.FOCUS_BACK, confirmPadStep(2, startFocused = true))
        assertEquals(ConfirmPadStep.FOCUS_START, confirmPadStep(3, startFocused = false))
        assertEquals(ConfirmPadStep.NONE, confirmPadStep(4, startFocused = false))
    }

    @Test fun fullScreenGestureLayerIsNotAControl() {
        // The selection's swipe/tap fallback is clickable and full-screen, but it is not a control: if the drum
        // yields to it, every face tap becomes rim navigation (the reported "only the rim works").
        assertFalse(isTouchablePart(
            passThrough = true, hasClickListener = false, clickable = true, longClickable = false, isWidget = false,
        ))
        // A clickable view without a listener stays a control (the pause button overrides performClick).
        assertTrue(isTouchablePart(
            passThrough = false, hasClickListener = false, clickable = true, longClickable = false, isWidget = false,
        ))
        assertTrue(isTouchablePart(
            passThrough = false, hasClickListener = true, clickable = false, longClickable = false, isWidget = false,
        ))
        assertTrue(isTouchablePart(
            passThrough = false, hasClickListener = false, clickable = false, longClickable = false, isWidget = true,
        ))
    }

    @Test fun edgesAreHalfOpen() {
        assertEquals(0, nativeControlIndexAt(100f, 600f, buttons)) // top-left corner is inside
        assertEquals(-1, nativeControlIndexAt(400f, 640f, buttons)) // right edge is outside
        assertEquals(-1, nativeControlIndexAt(250f, 680f, buttons)) // bottom edge is outside
        assertEquals(-1, nativeControlIndexAt(250f, 599.9f, buttons)) // just above the top
    }
}
