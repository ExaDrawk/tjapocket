package com.drawk.tjapocket

import com.drawk.tjapocket.core.DanCounters
import com.drawk.tjapocket.core.DanExam
import com.drawk.tjapocket.core.DanExamStatus
import com.drawk.tjapocket.core.DanExamType
import com.drawk.tjapocket.core.evaluateDanExam
import org.junit.Assert.assertEquals
import org.junit.Test

/** OpenTaiko Dan_Cert exam evaluation semantics. */
class DanExamEvaluationTest {
    private fun counters(
        gauge: Double = 0.0,
        score: Int = 0,
        perfect: Int = 0,
        good: Int = 0,
        bad: Int = 0,
        rollHits: Int = 0,
        maxCombo: Int = 0,
        totalNotes: Int = 100
    ) = DanCounters(gauge, score, perfect, good, bad, rollHits, 0, 0, maxCombo, totalNotes)

    @Test fun gaugeExamPassesAboveTheRedBorder() {
        val exam = DanExam(1, DanExamType.GAUGE, 80, 100, less = false)
        assertEquals(DanExamStatus.FAILURE, evaluateDanExam(exam, counters(gauge = 60.0)))
        assertEquals(DanExamStatus.SUCCESS, evaluateDanExam(exam, counters(gauge = 80.0)))
        assertEquals(DanExamStatus.BETTER_SUCCESS, evaluateDanExam(exam, counters(gauge = 100.0)))
    }

    @Test fun accuracyUsesGreatAndGoodPoints() {
        val exam = DanExam(1, DanExamType.ACCURACY, 90, 95, less = false)
        // 95 great + 5 good = (95*100 + 5*50)/100 = 97.5%
        assertEquals(DanExamStatus.BETTER_SUCCESS, evaluateDanExam(exam, counters(perfect = 95, good = 5)))
        // 90 great + 8 good + 2 bad = 94.0%
        assertEquals(DanExamStatus.SUCCESS, evaluateDanExam(exam, counters(perfect = 90, good = 8, bad = 2)))
        // 80 great + 10 good + 10 bad = 85.0%
        assertEquals(DanExamStatus.FAILURE, evaluateDanExam(exam, counters(perfect = 80, good = 10, bad = 10)))
    }

    @Test fun rollExamCountsRollHits() {
        val exam = DanExam(1, DanExamType.ROLL, 200, 300, less = false)
        assertEquals(DanExamStatus.FAILURE, evaluateDanExam(exam, counters(rollHits = 150)))
        assertEquals(DanExamStatus.SUCCESS, evaluateDanExam(exam, counters(rollHits = 250)))
        assertEquals(DanExamStatus.BETTER_SUCCESS, evaluateDanExam(exam, counters(rollHits = 300)))
    }

    @Test fun lessRangeJudgesBelowTheBorder() {
        val exam = DanExam(1, DanExamType.JUDGE_BAD, 5, 2, less = true)
        assertEquals(DanExamStatus.BETTER_SUCCESS, evaluateDanExam(exam, counters(bad = 1)))
        assertEquals(DanExamStatus.SUCCESS, evaluateDanExam(exam, counters(bad = 4)))
        assertEquals(DanExamStatus.FAILURE, evaluateDanExam(exam, counters(bad = 8)))
    }

    @Test fun unsetBordersDoNotForceSuccess() {
        val exam = DanExam(1, DanExamType.SCORE, -1, -1, less = false)
        assertEquals(DanExamStatus.FAILURE, evaluateDanExam(exam, counters(score = 999999)))
    }
}
