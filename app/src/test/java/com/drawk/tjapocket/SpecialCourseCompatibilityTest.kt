package com.drawk.tjapocket

import com.drawk.tjapocket.core.CourseId
import com.drawk.tjapocket.core.DanExamType
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SpecialCourseCompatibilityTest {
    @Test fun danCourseParsesAsAnOrdinaryPlayableCourse() {
        val song = TjaParser.parse(
            """
            TITLE:Dan Gate
            BPM:120
            COURSE:Dan
            LEVEL:1
            #START
            1,
            #END
            """.trimIndent(),
            "dan.tja"
        )

        assertTrue("Dan must enter the normal single-song path", song.courses.isNotEmpty())
        assertEquals(5, song.courses.first().course.index)
        assertEquals("段位", song.courses.first().course.displayName)
    }

    @Test fun towerCoursesParseWithTheirOwnMetadata() {
        for (raw in listOf("Tower", "6")) {
            val song = TjaParser.parse(
                """
                TITLE:Tower Gate
                BPM:120
                COURSE:$raw
                LEVEL:1
                LIFE:5
                TOWERTYPE:Drum
                #START
                1111,
                #END
                """.trimIndent(),
                "tower.tja"
            )
            val tower = song.courses.single()
            assertTrue("Tower must enter the playable course list", tower.notes.isNotEmpty())
            assertTrue(tower.course.isTower)
            assertEquals(6, tower.course.index)
            assertEquals("タワー", tower.course.displayName)
            assertEquals(5, tower.towerLives)
            assertEquals("Drum", tower.towerType)
        }
    }

    @Test fun ordinaryTowerCoursesOmitTowerMetadata() {
        val song = TjaParser.parse(
            """
            TITLE:No Meta Tower
            BPM:120
            COURSE:Tower
            #START
            1111,
            #END
            """.trimIndent(),
            "tower-meta.tja"
        )
        val tower = song.courses.single()
        assertEquals(null, tower.towerLives)
        assertEquals(null, tower.towerType)
    }

    @Test fun ordinaryCoursesKeepTowerMetadataEmpty() {
        val song = TjaParser.parse(
            """
            TITLE:Plain
            BPM:120
            COURSE:Oni
            LIFE:9
            TOWERTYPE:Drum
            #START
            1111,
            #END
            """.trimIndent(),
            "plain.tja"
        )
        val oni = song.courses.single()
        assertEquals(null, oni.towerLives)
        assertEquals(null, oni.towerType)
    }

    @Test fun numericDanIsFiveAndTowerIsSix() {
        assertEquals(5, CourseId.parse("5").index)
        assertEquals(6, CourseId.parse("6").index)
        assertEquals(6, CourseId.parse("Tower").index)
        assertEquals(5, CourseId.parse("Dan").index)
        assertTrue(CourseId.parse("Dan").isDan)
        assertTrue(CourseId.parse("Tower").isTower)
    }
}
