package com.drawk.tjapocket

import com.drawk.tjapocket.core.Side
import com.drawk.tjapocket.core.TjaParser
import com.drawk.tjapocket.core.parseSide
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** OpenTaiko SIDE header: player side assignment for 2P play. */
class SideHeaderTest {
    @Test fun parsesNamesAndNumericValues() {
        assertEquals(Side.NORMAL, parseSide("Normal"))
        assertEquals(Side.NORMAL, parseSide("0"))
        assertEquals(Side.EX, parseSide("ex"))
        assertEquals(Side.EX, parseSide("EXTRA"))
        assertEquals(Side.EX, parseSide("1"))
        assertEquals(Side.BOTH, parseSide("both"))
        assertEquals(Side.BOTH, parseSide("2"))
    }

    @Test fun unrecognizedSideKeepsBothDefault() {
        assertNull(parseSide("left"))
        assertNull(parseSide(""))
        val course = TjaParser.parse(
            """
            TITLE:Side Gate
            BPM:120
            COURSE:Oni
            SIDE:Left
            #START
            1111,
            #END
            """.trimIndent(),
            "side.tja"
        ).courses.single()
        assertEquals(Side.BOTH, course.side)
    }

    @Test fun sideIsPerCourseAndFlowsIntoParsedCourses() {
        val song = TjaParser.parse(
            """
            TITLE:Two Side Song
            BPM:120
            COURSE:Oni
            SIDE:normal
            #START
            1111,
            #END
            COURSE:Oni
            SIDE:ex
            #START
            2111,
            #END
            """.trimIndent(),
            "twoside.tja"
        )
        assertEquals(Side.NORMAL, song.courses[0].side)
        assertEquals(Side.EX, song.courses[1].side)
    }

    @Test fun sideResetsBetweenCoursesWithoutExplicitHeader() {
        val song = TjaParser.parse(
            """
            TITLE:Reset Side
            BPM:120
            COURSE:Oni
            SIDE:ex
            #START
            1111,
            #END
            COURSE:Hard
            #START
            1111,
            #END
            """.trimIndent(),
            "resetside.tja"
        )
        assertEquals(Side.EX, song.courses[0].side)
        assertEquals(Side.BOTH, song.courses[1].side)
    }
}
