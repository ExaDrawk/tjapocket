package com.drawk.tjapocket

import com.drawk.tjapocket.native.DAN_BUILDER_CHART_PATH
import com.drawk.tjapocket.native.recordsChart
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NativeDanBuilderChartTest {
    @Test
    fun theSentinelIsTheSameStringAsTheNativeOne() {
        // tja_core::dan_builder::SENTINEL_PATH
        assertEquals("::dan_builder::", DAN_BUILDER_CHART_PATH)
    }

    @Test
    fun aBuiltDanRegistersNoPlay() {
        // DBSaves.cs:458-459: a DanBuilder chart has no unique ID, so RegisterPlay returns before any record
        assertFalse(recordsChart(DAN_BUILDER_CHART_PATH))
    }

    @Test
    fun aChartFileRegistersItsPlay() {
        assertTrue(recordsChart("/storage/emulated/0/songs/alpha.tja"))
    }
}
