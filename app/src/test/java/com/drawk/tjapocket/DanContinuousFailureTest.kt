package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.DanExamStatus
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Continuous dan exam judgment (OpenTaiko Dan_Cert.cs judgeGeneric/judgeFailure):
 * exams lock failure as soon as the remaining notes cannot bridge the gap, and
 * less-type exams lock failure on permanent overshoot.
 */
class DanContinuousFailureTest {
    private fun parseChart(body: String) = TjaParser.parse(
        """
        TITLE:Dan Cert Gate
        BPM:120
        COURSE:Dan
        LEVEL:1
        #START
        $body
        #END
        """.trimIndent(),
        "cert.tja"
    ).courses.single()

    @Test fun judgePerfectExamFailsOnceUnreachable() {
        val course = parseChart(
            """
            EXAM1:jp,5,-1
            111,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.danJudgeTick()

        // Only 3 notes exist, so reaching 5 良 is impossible from the start.
        assertEquals(0, engine.danFailureSegment)
        assertTrue("the performance aborts on failure lock", engine.finished)
        val result = engine.result()
        assertEquals(DanExamStatus.FAILURE, result.danExamResults.single().status)
        assertEquals(DanExamStatus.FAILURE, result.danOverallStatus)
    }

    @Test fun failureLockStopsFurtherJudgement() {
        val course = parseChart(
            """
            EXAM1:jp,5,-1
            111,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.danJudgeTick()
        engine.update(60_000.0)

        // Aborted at the lock: the notes are never processed into 不可.
        assertEquals(0, engine.countBad)
    }

    @Test fun lessExamLocksFailureOnOvershoot() {
        val course = parseChart(
            """
            EXAM1:jb,2,-1,l
            11111111,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.notes.last().timeMs + 200.0)
        engine.danJudgeTick()

        assertTrue(engine.countBad > 2)
        assertEquals(0, engine.danFailureSegment)
        assertEquals(DanExamStatus.FAILURE, engine.result().danExamResults.single().status)
    }

    @Test fun successLocksAndSurvivesLaterMisses() {
        val course = parseChart(
            """
            EXAM1:jp,2,-1
            1111,
            1111,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        // Hit the first two notes perfectly; the rest are never tapped.
        for (i in 0..1) engine.tap(course.notes[i].timeMs, don = true)
        engine.danJudgeTick()
        assertEquals(-1, engine.danFailureSegment)

        engine.update(course.notes.last().timeMs + 200.0)
        engine.danJudgeTick()
        assertEquals(-1, engine.danFailureSegment)
        assertEquals(DanExamStatus.SUCCESS, engine.result().danExamResults.single().status)
    }

    @Test fun gaugeExamIsDeferredToTheChartEnd() {
        val course = parseChart(
            """
            EXAM1:g,80,-1
            11,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.danJudgeTick()

        // A gauge exam must not lock failure while notes remain.
        assertEquals(-1, engine.danFailureSegment)
        // At the end the empty gauge is judged and fails.
        engine.update(course.notes.last().timeMs + 200.0)
        assertEquals(DanExamStatus.FAILURE, engine.result().danExamResults.single().status)
    }

    @Test fun secondSongExamFailureReportsItsOwnSegment() {
        val course = TjaParser.parse(
            """
            TITLE:Two Song Cert
            BPM:120
            COURSE:Dan
            LEVEL:1
            #START
            1011,
            #NEXTSONG Second Song,,,
            EXAM1:jp,50,-1
            2011,
            #END
            """.trimIndent(),
            "two-song.tja"
        ).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.danJudgeTick()

        // 50 良 is impossible with only 3 notes, so the live judgment locks
        // failure against the second song's own exam.
        assertEquals(1, engine.danFailureSegment)
        assertEquals("Second Song", engine.result().danFailureSongTitle)
    }

    @Test fun meetingEveryGoldBorderYieldsTheGoldRank() {
        val course = parseChart(
            """
            EXAM1:g,80,100
            1111,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        for (note in course.notes) engine.tap(note.timeMs, don = true)
        engine.update(course.notes.last().timeMs + 200.0)

        val result = engine.result()
        assertEquals(DanExamStatus.BETTER_SUCCESS, result.danOverallStatus)
    }

    @Test fun partialGaugeYieldsTheRedRank() {
        val course = parseChart(
            """
            EXAM1:g,80,100
            11111111,
            """.trimIndent()
        )
        val engine = GameEngine(course, GameSettings())
        engine.start()
        // Hit the first 7 of 8 notes (the gauge clamps at 100 mid-run, the one
        // miss costs 0.625 unit): it lands between the 80 red border and 100 gold.
        for (i in 0..6) engine.tap(course.notes[i].timeMs, don = true)
        engine.update(course.notes.last().timeMs + 200.0)

        val result = engine.result()
        assertTrue(result.gauge >= 80.0)
        assertTrue(result.gauge < 100.0)
        assertEquals(DanExamStatus.SUCCESS, result.danOverallStatus)
    }

    @Test fun ordinaryCoursesHaveNoDanRank() {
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
        engine.update(course.notes.last().timeMs + 200.0)

        assertEquals(null, engine.result().danOverallStatus)
    }
}
