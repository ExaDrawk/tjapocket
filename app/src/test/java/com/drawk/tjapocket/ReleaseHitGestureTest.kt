package com.drawk.tjapocket

import com.drawk.tjapocket.native.ReleaseHitGesture
import org.junit.Assert.*
import org.junit.Test

class ReleaseHitGestureTest {
    @Test fun stationaryAndSmallMovementDoNotAddHits() {
        val g=ReleaseHitGesture()
        g.down(0,0f,0f,0);assertFalse(g.release(0,0f,0f,0,24f))
        g.down(0,0f,0f,0);assertFalse(g.release(0,23.9f,0f,1,24f))
    }
    @Test fun sameZoneUsesDistanceIncludingDiagonal() {
        val g=ReleaseHitGesture()
        g.down(0,0f,0f,0);assertTrue(g.release(0,24f,0f,1,24f))
        g.down(0,0f,0f,2);assertTrue(g.release(0,18f,18f,3,24f))
    }
    @Test fun faceAndRimTransitionsIgnoreDistance() {
        val g=ReleaseHitGesture()
        g.down(0,0f,0f,0);assertTrue(g.release(0,0.1f,0f,2,24f))
        g.down(0,0f,0f,3);assertTrue(g.release(0,0.1f,0f,1,24f))
    }
    @Test fun pointersAreIndependentAndOnlyFireOnce() {
        val g=ReleaseHitGesture()
        g.down(12,0f,0f,0);g.down(57,0f,0f,2)
        assertTrue(g.release(57,0f,0f,0,24f))
        assertFalse(g.release(12,1f,0f,0,24f))
        assertFalse(g.release(57,0f,0f,0,24f))
    }
    @Test fun cancellationDropsAllPendingReleases() {
        val g=ReleaseHitGesture()
        g.down(0,0f,0f,0);g.clear()
        assertFalse(g.release(0,100f,0f,2,24f))
    }
}
