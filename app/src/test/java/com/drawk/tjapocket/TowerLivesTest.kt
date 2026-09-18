package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Tower mode: every 不可 costs one life; zero lives aborts the run (CFloorManagement). */
class TowerLivesTest {
    private fun parseTower(body: String, headers: String = "LIFE:3") = TjaParser.parse(
        """
        TITLE:Tower Lives Gate
        BPM:120
        COURSE:Tower
        LEVEL:1
        $headers
        #START
        $body
        #END
        """.trimIndent(),
        "tower-lives.tja"
    ).courses.single()

    @Test fun everyMissConsumesOneLifeAndZeroAborts() {
        val course = parseTower("11111111,", headers = "LIFE:3")
        val engine = GameEngine(course, GameSettings())
        engine.start()
        assertEquals(3, engine.towerLives)
        assertEquals(3, engine.towerLivesMax)

        engine.update(course.notes.last().timeMs + 2000.0)

        // 8 un-tapped notes: the run aborts at the third 不可.
        assertTrue(engine.finished)
        assertTrue(engine.towerFailed)
        assertEquals(3, engine.countBad)
        assertEquals(0, engine.towerLives)

        val result = engine.result()
        assertTrue(result.towerFailed)
        assertEquals(0, result.towerLivesRemaining)
        assertFalse(result.cleared)
    }

    @Test fun missingLifeHeaderDefaultsToFiveLives() {
        val course = parseTower("1111,", headers = "")
        val engine = GameEngine(course, GameSettings())
        engine.start()
        assertEquals(5, engine.towerLivesMax)

        engine.update(course.notes.last().timeMs + 2000.0)

        // Only 4 misses: one life remains and the run survives to the end.
        assertEquals(4, engine.countBad)
        assertEquals(1, engine.towerLives)
        assertFalse(engine.towerFailed)
        assertTrue(engine.finished)
        assertTrue(engine.result().cleared)
    }

    @Test fun perfectPlayNeverConsumesLives() {
        val course = parseTower("1111,", headers = "LIFE:2")
        val engine = GameEngine(course, GameSettings())
        engine.start()
        for (note in course.notes) engine.tap(note.timeMs, don = true)
        engine.update(course.notes.last().timeMs + 2000.0)

        assertEquals(2, engine.towerLives)
        assertFalse(engine.towerFailed)
        assertTrue(engine.result().cleared)
    }

    @Test fun nonTowerCoursesHaveNoTowerState() {
        val course = TjaParser.parse(
            """
            TITLE:Plain
            BPM:120
            COURSE:Oni
            #START
            1111,
            #END
            """.trimIndent(),
            "plain.tja"
        ).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.notes.last().timeMs + 2000.0)

        assertEquals(-1, engine.result().towerLivesRemaining)
        assertFalse(engine.result().towerFailed)
    }
}
