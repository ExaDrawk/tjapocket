package com.drawk.tjapocket

import com.drawk.tjapocket.native.NativeDisplayPreferences
import com.drawk.tjapocket.native.nativeTouchKind
import org.junit.Assert.assertEquals
import org.junit.Test

class TouchDrumOpacityTest {
    @Test fun fullTransparencyIsSelectable() {
        // Transparency 100% is opacity 0: the setting accepts it, and nothing below it is clamped away.
        assertEquals(0f, NativeDisplayPreferences.clampTouchDrumOpacity(0f), 1e-6f)
        assertEquals(0f, NativeDisplayPreferences.clampTouchDrumOpacity(-0.3f), 1e-6f)
        assertEquals(100, NativeDisplayPreferences.touchDrumTransparencyPercent(0f))
    }

    @Test fun storedOpacityStaysWithinZeroToOne() {
        assertEquals(1f, NativeDisplayPreferences.clampTouchDrumOpacity(1.4f), 1e-6f)
        assertEquals(0.22f, NativeDisplayPreferences.clampTouchDrumOpacity(0.22f), 1e-6f)
    }

    @Test fun transparencyLabelIsRoundedFromTheStoredOpacity() {
        assertEquals(78, NativeDisplayPreferences.touchDrumTransparencyPercent(0.22f))
        assertEquals(5, NativeDisplayPreferences.touchDrumTransparencyPercent(0.95f))
        assertEquals(95, NativeDisplayPreferences.touchDrumTransparencyPercent(0.05f))
    }

    @Test fun touchClassificationDoesNotDependOnOpacity() {
        // The fully transparent drum still takes its touches: the kind comes from the geometry alone
        // (drum centre 960,540, radius 400). Opacity only changes drawing, not this classifier.
        assertEquals(0, nativeTouchKind(950f, 540f, 960f, 540f, 400f)) // face, left half
        assertEquals(1, nativeTouchKind(970f, 540f, 960f, 540f, 400f)) // face, right half
        assertEquals(2, nativeTouchKind(100f, 540f, 960f, 540f, 400f)) // rim, left
        assertEquals(3, nativeTouchKind(1800f, 540f, 960f, 540f, 400f)) // rim, right
    }
}
