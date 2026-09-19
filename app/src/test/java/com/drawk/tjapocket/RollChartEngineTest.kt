package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertTrue
import org.junit.Test

class RollChartEngineTest {
    @Test
    fun rollChartAccumulatesMissesOnVirtualClock() {
        val text = """
            TITLE:Roll Look Test
            SUBTITLE:cycle
            BPM:120
            WAVE:
            OFFSET:-2
            COURSE:Hard
            LEVEL:3
            #START
            ,
            0202,
            5008,
            0800,
            1111,
            58,
            ,
            0202,
            9,
            0800,
            ,
            5008,
            0888,
            ,
            #END
        """.trimIndent()
        val song = TjaParser.parse(text, "roll.tja")
        val course = song.courses.singleOrNull() ?: song.courses.last()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        val first = course.notes.minOf { it.timeMs }
        assertTrue("first note should be early: $first", first < 10000.0)
        repeat(40) { i -> engine.update(first + 1000.0 * i) }
        assertTrue("misses should accumulate after notes pass", engine.countBad > 0)
    }
}
