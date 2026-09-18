package com.drawk.tjapocket

import com.drawk.tjapocket.core.DanExamType
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Dan-i medley parsing: EXAM headers and #NEXTSONG segments (OpenTaiko CTja.cs). */
class DanChartTest {
    private val danChart = """
        TITLE:Dani Medley
        BPM:120
        COURSE:Dan
        LEVEL:1
        #START
        EXAM1:g,80,100,m
        EXAM2:s,500000,700000
        1011,
        1021,
        #NEXTSONG Second Song,sub2,Genre2,file2.ogg,300,120,9
        2011,
        EXAM1:r,200,300,l
        #END
    """.trimIndent()

    @Test fun examsAttachToTheirOwnSegments() {
        val song = TjaParser.parse(danChart, "dani.tja")
        val dan = song.courses.first()
        assertEquals(2, dan.danSongs.size)

        val first = dan.danSongs[0]
        assertEquals("Dani Medley", first.title)
        assertEquals(DanExamType.GAUGE, first.exams.first { it.slot == 1 }.type)
        assertEquals(80, first.exams.first { it.slot == 1 }.redValue)
        assertEquals(100, first.exams.first { it.slot == 1 }.goldValue)
        assertEquals(false, first.exams.first { it.slot == 1 }.less)
        assertEquals(DanExamType.SCORE, first.exams.first { it.slot == 2 }.type)

        val second = dan.danSongs[1]
        assertEquals("Second Song", second.title)
        assertEquals("sub2", second.subtitle)
        assertEquals("Genre2", second.genre)
        assertEquals("file2.ogg", second.fileName)
        assertEquals(300, second.scoreInit)
        assertEquals(120, second.scoreDiff)
        assertEquals(9, second.level)
        assertEquals(DanExamType.ROLL, second.exams.first { it.slot == 1 }.type)
        assertTrue(second.exams.first { it.slot == 1 }.less)
    }

    @Test fun medleySegmentsSplitAtNextSongBoundary() {
        val song = TjaParser.parse(danChart, "dani.tja")
        val dan = song.courses.first()
        assertEquals(2, dan.danSongs.size)
        val boundary = dan.danSongs[0].endTimeMs
        // CTja's 6.2s curtain delay separates the segments.
        assertEquals(6200.0, dan.danSongs[1].startTimeMs - boundary, 0.001)
        assertTrue(boundary > 0.0)
        assertTrue(dan.danSongs[1].endTimeMs > dan.danSongs[1].startTimeMs)
    }

    @Test fun notesAfterNextSongShiftByTheCurtainDelay() {
        val song = TjaParser.parse(danChart, "dani.tja")
        val dan = song.courses.first()
        val firstSegmentNotes = dan.notes.filter { it.timeMs < dan.danSongs[0].endTimeMs }
        val secondSegmentNotes = dan.notes.filter { it.timeMs >= dan.danSongs[1].startTimeMs }
        assertEquals(6, firstSegmentNotes.size)
        assertEquals(3, secondSegmentNotes.size)
        assertTrue(secondSegmentNotes.all { it.timeMs >= dan.danSongs[0].endTimeMs + 6200.0 })
    }

    @Test fun plainExamsUseSlotOneAndDefaultRange() {
        val song = TjaParser.parse(
            """
            TITLE:Plain Exam
            BPM:120
            COURSE:Dan
            #START
            EXAM:g,50,90
            1,
            #END
            """.trimIndent(),
            "plain.tja"
        )
        val exam = song.courses.first().danSongs.single().exams.single()
        assertEquals(1, exam.slot)
        assertEquals(DanExamType.GAUGE, exam.type)
        assertEquals(false, exam.less)
    }

    @Test fun danCourseWithoutExamsYieldsOneWholeCourseSegment() {
        val song = TjaParser.parse(
            """
            TITLE:Bare Dan
            BPM:120
            COURSE:Dan
            #START
            1011,
            #END
            """.trimIndent(),
            "bare.tja"
        )
        val seg = song.courses.first().danSongs.single()
        assertEquals("Bare Dan", seg.title)
        assertTrue(seg.endTimeMs > seg.startTimeMs)
    }

    @Test fun ordinaryCoursesNeverGainDanSegments() {
        val song = TjaParser.parse(
            """
            TITLE:Normal Song
            BPM:120
            COURSE:Normal
            #START
            1011,
            #END
            """.trimIndent(),
            "normal.tja"
        )
        assertTrue(song.courses.first().danSongs.isEmpty())
    }
}
