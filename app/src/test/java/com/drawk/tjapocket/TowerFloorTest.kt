package com.drawk.tjapocket

import com.drawk.tjapocket.ui.towerFloorOf
import com.drawk.tjapocket.ui.towerFloorTint
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Tower floor progression drives the background tint and floor label. */
class TowerFloorTest {
    @Test fun floorsAdvanceWithHitRatio() {
        assertEquals(1, towerFloorOf(0.0))
        assertEquals(1, towerFloorOf(0.05))
        assertEquals(5, towerFloorOf(0.45))
        assertEquals(10, towerFloorOf(0.999))
        assertEquals(10, towerFloorOf(1.0))
    }

    @Test fun floorIsClampedToTheTowerRange() {
        assertEquals(1, towerFloorOf(-1.0))
        assertEquals(10, towerFloorOf(2.0))
    }

    @Test fun tintsCycleOverAStableFiveColorPalette() {
        val tints = (1..10).map { towerFloorTint(it) }
        assertEquals(5, tints.toSet().size)
        assertEquals(tints[0], tints[5])
        assertTrue(tints.all { it != 0 })
    }
}
