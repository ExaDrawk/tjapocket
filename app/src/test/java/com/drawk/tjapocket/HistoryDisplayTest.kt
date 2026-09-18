package com.drawk.tjapocket

import com.drawk.tjapocket.data.PlayHistoryEntry
import com.drawk.tjapocket.data.historyForDisplay
import com.drawk.tjapocket.data.playHistoryKeyWithoutPlayerSuffix
import org.junit.Assert.assertEquals
import org.junit.Test

class HistoryDisplayTest {
    private fun entry(key: String, playedAt: Long) =
        PlayHistoryEntry(key, 100, 1, 0, 0, 0, 0, 0, 0, 0.0, true, playedAt)

    @Test fun onePlayerModeHidesP2Entries() {
        val entries = listOf(entry("song#3", 200L), entry("song#3#p2", 100L))
        val visible = historyForDisplay(entries, includeP2 = false)
        assertEquals(listOf("song#3"), visible.map { it.key })
    }

    @Test fun twoPlayerModeMergesBothNewestFirst() {
        val entries = listOf(entry("song#3", 200L), entry("song#3#p2", 100L))
        val visible = historyForDisplay(entries, includeP2 = true)
        assertEquals(listOf("song#3", "song#3#p2"), visible.map { it.key })
    }

    @Test fun playerSuffixIsStrippedForDisplay() {
        assertEquals("song#3", playHistoryKeyWithoutPlayerSuffix("song#3#p2"))
        assertEquals("song#3", playHistoryKeyWithoutPlayerSuffix("song#3"))
    }
}
