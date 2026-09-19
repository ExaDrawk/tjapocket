package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertTrue
import org.junit.Test

class RollLookChartTest {
    @Test
    fun rollTestChartParsesWithNotes() {
        val text = """
            TITLE:Roll Look Test
            SUBTITLE:cycle
            BPM:120
            WAVE:
            OFFSET:-2000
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
        val notes = course.notes
        assertTrue("notes should exist, got ${notes.size}", notes.isNotEmpty())
        assertTrue("last note should be finite, got ${notes.last().timeMs}", notes.last().timeMs.isFinite())
    }
}
