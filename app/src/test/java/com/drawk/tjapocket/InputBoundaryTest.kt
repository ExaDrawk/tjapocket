package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.Judge
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Test

class InputBoundaryTest {
    @Test fun exactVirtualBoundaryUsesKatAndAdjacentPixelUsesDon() {
        val song = TjaParser.parse(
            """
            TITLE:Input Boundary Long Gate
            BPM:60
            OFFSET:0
            SCOREMODE:2
            COURSE:Easy
            LEVEL:1
            #START
            #DELAY 8
            1,
            #DELAY 8
            2,
            #END
            """.trimIndent(),
            "input-boundary-long-gate.tja"
        )
        val course = song.courses.single()
        assertEquals(2, course.notes.size)
        assertEquals(listOf(8_000.0, 20_000.0), course.notes.map { it.timeMs })

        val engine = GameEngine(course, GameSettings(windowsOverride = Triple(50.0, 100.0, 150.0)))
        engine.start()
        assertEquals(Judge.PERFECT, engine.tap(8_000.0, don = true))
        assertEquals(Judge.PERFECT, engine.tap(20_000.0, don = false))
        assertEquals(2, engine.countPerfect)
        assertEquals(0, engine.countBad)
    }
}
