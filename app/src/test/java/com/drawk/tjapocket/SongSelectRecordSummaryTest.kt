package com.drawk.tjapocket

import com.drawk.tjapocket.data.PlayHistoryEntry
import com.drawk.tjapocket.ui.playStatsSummary
import org.junit.Assert.assertEquals
import org.junit.Test

class SongSelectRecordSummaryTest {
    @Test fun summaryShowsTheUsefulJudgementCounters() {
        val attempt = PlayHistoryEntry(
            key = "song#0",
            score = 1234,
            perfect = 17,
            good = 3,
            bad = 1,
            rolls = 4,
            mine = 0,
            mineAvoid = 0,
            maxCombo = 16,
            gauge = 92.0,
            cleared = true,
            playedAt = 1L
        )
        assertEquals("前回 良 17 / 可 3 / 不可 1 / 最大コンボ 16", playStatsSummary(attempt))
    }
}
