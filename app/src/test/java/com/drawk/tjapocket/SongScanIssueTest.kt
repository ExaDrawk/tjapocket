package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import com.drawk.tjapocket.data.SongScanIssue
import org.junit.Assert.assertEquals
import org.junit.Test

class SongScanIssueTest {
    @Test fun noPlayableCourseNamesTheActionableProblem() {
        assertEquals(
            SongScanIssue("broken.tja", "プレイできるコースがありません"),
            SongScanIssue.from("broken.tja", TjaParser.ParseException("no playable course found", 0))
        )
    }

    @Test fun parseFailureIncludesTheNearbyLine() {
        assertEquals(
            SongScanIssue("broken.tja", "譜面の形式を確認してください（7行目付近）"),
            SongScanIssue.from("broken.tja", TjaParser.ParseException("bad value", 7))
        )
    }
}
