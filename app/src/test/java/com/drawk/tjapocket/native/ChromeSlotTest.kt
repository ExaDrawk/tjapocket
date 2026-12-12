package com.drawk.tjapocket.native

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ChromeSlotTest {
    // A 2400x1080 window showing a 16:9 stage: 240 px letterbox bars on each side.
    private val fitted = NativeChrome.Bounds(240, 0, 2160, 1080)
    private val stretched = NativeChrome.Bounds(0, 0, 2400, 1080)
    private val margin = 46
    private val gear = 138

    @Test fun gearFitsEntirelyInTheRightBar() {
        val p = NativeChrome.cornerPosition(
            NativeChrome.Corner.BOTTOM_END, 2400, 1080, gear, gear, margin, fitted,
        )
        assertArrayEquals(intArrayOf(2400 - margin - gear, 1080 - margin - gear), p)
        assertTrue("the whole gear is in the bar", p[0] >= fitted.right)
    }

    @Test fun wideButtonThatDoesNotFitInTheBarMovesInsideTheContent() {
        val width = 400
        val p = NativeChrome.cornerPosition(
            NativeChrome.Corner.BOTTOM_START, 2400, 1080, width, gear, margin, fitted,
        )
        assertEquals("inside the content's left edge, not across the boundary", fitted.left + margin, p[0])
        assertTrue(p[0] >= fitted.left)
        assertTrue(p[0] + width <= fitted.right)
    }

    @Test fun startButtonThatFitsStaysInTheLeftBar() {
        val p = NativeChrome.cornerPosition(
            NativeChrome.Corner.BOTTOM_START, 2400, 1080, gear, gear, margin, fitted,
        )
        assertEquals(margin, p[0])
        assertTrue(p[0] + gear <= fitted.left)
    }

    @Test fun stretchedStageUsesTheContentCorner() {
        val end = NativeChrome.cornerPosition(
            NativeChrome.Corner.BOTTOM_END, 2400, 1080, gear, gear, margin, stretched,
        )
        val start = NativeChrome.cornerPosition(
            NativeChrome.Corner.TOP_START, 2400, 1080, gear, gear, margin, stretched,
        )
        assertArrayEquals(intArrayOf(2400 - margin - gear, 1080 - margin - gear), end)
        assertArrayEquals(intArrayOf(margin, margin), start)
    }

    @Test fun theTwoLineDanLabelStaysInTheLeftBar() {
        // At 460 dpi, 2.875 px per dp. The label is capped at LABEL_MAX_WIDTH_DP.
        val density = 2.875f
        val button = NativeChrome.px(density, NativeChrome.LABEL_MAX_WIDTH_DP)
        val p = NativeChrome.cornerPosition(
            NativeChrome.Corner.BOTTOM_START, 2400, 1080, button, gear, margin, fitted,
        )
        assertEquals("the dan button starts at the outer margin, not inside the skin", margin, p[0])
        assertTrue("the whole dan button is in the bar", p[0] + button <= fitted.left)
    }

    @Test fun topBarDecidesTheVerticalAxis() {
        // A short stage in a tall window leaves a 300 px top bar: the pause button sits in it.
        val letterboxedTop = NativeChrome.Bounds(0, 300, 1920, 1080)
        val p = NativeChrome.cornerPosition(
            NativeChrome.Corner.TOP_START, 1920, 1080, gear, gear, margin, letterboxedTop,
        )
        assertEquals(margin, p[1])
        assertTrue(p[1] + gear <= letterboxedTop.top)
    }
}
