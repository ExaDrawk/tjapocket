package com.drawk.tjapocket

import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.ui.visibleCourseMetas
import org.junit.Assert.assertEquals
import org.junit.Test

/** 2P mode course visibility: NORMAL/EX courses appear only in 2P mode. */
class TwoPlayerFilterTest {
    private fun meta(index: Int, side: String) =
        CourseMeta(index = index, label = "", level = 1, hasBranch = false, side = side)

    @Test fun onePlayerModeHidesSideAssignedCourses() {
        val courses = listOf(meta(1, "BOTH"), meta(9, "NORMAL"), meta(10, "EX"))
        val visible = visibleCourseMetas(courses, twoPlayer = false)
        assertEquals(listOf(1), visible.map { it.index })
    }

    @Test fun twoPlayerModeShowsEveryCourse() {
        val courses = listOf(meta(1, "BOTH"), meta(9, "NORMAL"), meta(10, "EX"))
        val visible = visibleCourseMetas(courses, twoPlayer = true)
        assertEquals(listOf(1, 9, 10), visible.map { it.index })
    }

    @Test fun sideOnlySongsStayVisibleInOnePlayerMode() {
        val courses = listOf(meta(9, "NORMAL"), meta(10, "EX"))
        val visible = visibleCourseMetas(courses, twoPlayer = false)
        assertEquals(courses, visible)
    }
}
