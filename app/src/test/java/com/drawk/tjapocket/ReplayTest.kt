package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.ReplayEvent
import com.drawk.tjapocket.core.ReplayTape
import com.drawk.tjapocket.core.TjaParser
import com.drawk.tjapocket.core.isJudgeable
import com.drawk.tjapocket.core.replayFingerprint
import com.drawk.tjapocket.data.ReplayRecords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReplayTest {
    @Test
    fun storageRoundTripKeepsOrderedInputsAndChartBinding() {
        val tape = ReplayTape(
            fingerprint = "chart-a",
            events = listOf(
                ReplayEvent(-120.5, don = true),
                ReplayEvent(80.25, don = false)
            )
        )

        val stored = ReplayRecords.upsert("", "song#3", tape)

        assertEquals(tape, ReplayRecords.latestFor(stored, "song#3", "chart-a"))
        assertNull(ReplayRecords.latestFor(stored, "song#3", "chart-b"))
    }

    @Test
    fun sameChartReplayProducesTheSameJudgements() {
        val chart = TjaParser.parse(
            """
            TITLE:Replay
            BPM:120
            COURSE:Easy
            LEVEL:1
            #START
            1212,
            #END
            """.trimIndent(),
            "replay.tja"
        ).courses.single()
        val tape = ReplayTape(
            chart.replayFingerprint(),
            chart.notes.filter { it.isJudgeable() }.map { ReplayEvent(it.timeMs, it.type == com.drawk.tjapocket.core.NoteType.DON) }
        )

        fun play(): com.drawk.tjapocket.core.PlayResult {
            val engine = GameEngine(chart, GameSettings())
            engine.start()
            tape.events.forEach { event -> engine.tap(event.timeMs, event.don) }
            engine.update(chart.chartEndTimeMs + 1_000.0)
            return engine.result()
        }

        val original = play()
        val replayed = play()

        assertEquals(original, replayed)
        assertEquals(4, replayed.perfect)
        assertEquals(0, replayed.bad)
    }

    @Test
    fun fingerprintChangesWhenChartTimingChanges() {
        val base = """
            TITLE:Replay
            BPM:120
            COURSE:Easy
            LEVEL:1
            #START
            1,
            #END
        """.trimIndent()
        val changed = base.replace("BPM:120", "BPM:121")
        val first = TjaParser.parse(base, "a.tja").courses.single().replayFingerprint()
        val second = TjaParser.parse(changed, "a.tja").courses.single().replayFingerprint()

        assertNotNull(first)
        assertNotNull(second)
        assertTrue(first != second)
    }
}
