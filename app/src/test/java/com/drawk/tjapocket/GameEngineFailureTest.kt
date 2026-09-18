package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GameEngineFailureTest {
    @Test
    fun hardGaugeEndsTheRunWhenTheSoulGaugeReachesZero() {
        val course = TjaParser.parse(
            """
            .FORCEGAUGE:Hard
            BPM:60
            COURSE:Oni
            LEVEL:10
            #START
            1111111111111111,
            #END
            """.trimIndent(),
            "hard-failure.tja"
        ).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.notes.last().timeMs + 200.0)

        assertEquals(course.notes.size, engine.countBad)
        assertEquals(0.0, engine.gauge, 0.0)
        assertTrue(engine.finished)
        assertFalse(engine.result().cleared)
    }
}
