package com.drawk.tjapocket

import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.ui.courseIndexAfter
import org.junit.Assert.assertEquals
import org.junit.Test

class SongSelectNavigationTest {
    private val courses = listOf(
        CourseMeta(0, "Easy", 2, false),
        CourseMeta(2, "Hard", 6, false),
        CourseMeta(4, "Edit", 8, true)
    )

    @Test
    fun difficultyNavigationFollowsAvailableOpenTaikoRows() {
        assertEquals(2, courseIndexAfter(courses, 0, 1))
        assertEquals(0, courseIndexAfter(courses, 2, -1))
        assertEquals(0, courseIndexAfter(courses, 4, 1))
    }

    @Test
    fun missingCurrentDifficultyStartsAtNearestEdge() {
        assertEquals(0, courseIndexAfter(courses, 3, 1))
        assertEquals(4, courseIndexAfter(courses, 3, -1))
        assertEquals(null, courseIndexAfter(emptyList(), 0, 1))
    }
}
