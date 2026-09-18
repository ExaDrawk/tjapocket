package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Test

class SafTinyTjaParseTest {
    @Test fun tinySafFixtureEvenDivisionAndOffset() {
        val tja = """
            TITLE:SAF Test Song
            SUBTITLE:SAF add test
            BPM:120
            OFFSET:-1.0
            COURSE:Easy
            LEVEL:1
            #START
            11,
            11,
            11,
            11,
            #END
        """.trimIndent()
        val song = TjaParser.parse(tja, "saf.tja")
        assertEquals(1, song.courses.size)
        val notes = song.courses[0].notes
        // 2 chars per measure = notes every 2 beats (1000ms at BPM120); OFFSET -1s shifts +1000ms
        assertEquals(listOf(1000.0, 2000.0, 3000.0, 4000.0, 5000.0, 6000.0, 7000.0, 8000.0), notes.map { it.timeMs })
    }

    @Test fun negativeOffsetBeyondReasonableSecondsStillHonored() {
        // real-world malformed files use millisecond-looking OFFSET; spec says seconds,
        // parser must not crash and must keep notes monotonically ordered
        val tja = """
            BPM:120
            OFFSET:-1000
            COURSE:Easy
            #START
            11,
            #END
        """.trimIndent()
        val song = TjaParser.parse(tja, "bad.tja")
        val times = song.courses[0].notes.map { it.timeMs }
        assertEquals(listOf(1000000.0, 1001000.0), times)
    }
}
