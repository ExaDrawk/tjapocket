package com.drawk.tjapocket

import com.drawk.tjapocket.data.BestRecords
import com.drawk.tjapocket.data.PlayHistoryEntry
import com.drawk.tjapocket.data.PlayHistoryRecords
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BestRecordsTest {
    @Test fun emptyJsonHasNoBest() {
        assertNull(BestRecords.best("{}", "song#0"))
        assertNull(BestRecords.best("not json", "song#0"))
    }

    @Test fun firstRecordIsBestAndStored() {
        val (json, isBest) = BestRecords.record("{}", "s#0", 12345, fullCombo = true, allPerfect = false)
        assertTrue(isBest)
        assertEquals(12345, BestRecords.best(json, "s#0"))
    }

    @Test fun lowerScoreKeepsPreviousBest() {
        val (json1, _) = BestRecords.record("{}", "s#0", 5000, false, false)
        val (json2, isBest) = BestRecords.record(json1, "s#0", 3000, true, true)
        assertFalse(isBest)
        assertEquals(5000, BestRecords.best(json2, "s#0"))
    }

    @Test fun higherScoreReplacesButKeepsBadges() {
        val (json1, _) = BestRecords.record("{}", "s#0", 5000, fullCombo = true, allPerfect = false)
        val (json2, isBest) = BestRecords.record(json1, "s#0", 9000, fullCombo = false, allPerfect = false)
        assertTrue(isBest)
        assertEquals(9000, BestRecords.best(json2, "s#0"))
        assertTrue(json2.contains("\"fc\":true"))
    }

    @Test fun lowerScoreCanPersistNewBadgesWithoutNewBest() {
        val (json1, _) = BestRecords.record("{}", "s#0", 5000, fullCombo = false, allPerfect = false)
        val (json2, isBest) = BestRecords.record(json1, "s#0", 3000, fullCombo = true, allPerfect = true)
        assertFalse(isBest)
        assertEquals(5000, BestRecords.best(json2, "s#0"))
        assertTrue(json2.contains("\"fc\":true"))
        assertTrue(json2.contains("\"ap\":true"))
    }

    @Test fun practiceRunDoesNotChangeBestRecord() {
        val (before, _) = BestRecords.record("{}", "s#0", 5000, false, false)
        val (after, isBest) = BestRecords.recordIfAllowed(before, "s#0", 9000, true, true, practiceMode = true)
        assertFalse(isBest)
        assertEquals(before, after)
        assertEquals(5000, BestRecords.best(after, "s#0"))
    }

    @Test fun coursesAreIndependent() {
        val (json, _) = BestRecords.record("{}", "s#0", 100, false, false)
        assertNull(BestRecords.best(json, "s#1"))
        assertNull(BestRecords.best(json, "s#3"))
    }

    @Test fun historyIsNewestFirstAndBounded() {
        var text = ""
        repeat(PlayHistoryRecords.MAX_ENTRIES + 3) { score ->
            text = PlayHistoryRecords.append(text, historyEntry(score = score, playedAt = score.toLong()))
        }
        val entries = PlayHistoryRecords.read(text)
        assertEquals(PlayHistoryRecords.MAX_ENTRIES, entries.size)
        assertEquals(PlayHistoryRecords.MAX_ENTRIES + 2, entries.first().score)
        assertEquals(3, entries.last().score)
    }

    @Test fun historyRoundTripsEscapedKeysAndStats() {
        val original = historyEntry(
            key = "u:tree/song name#3\t?",
            score = 987654,
            good = 12,
            bad = 2,
            gauge = 87.654,
            cleared = true,
            playedAt = 123456789L
        )
        val restored = PlayHistoryRecords.read(PlayHistoryRecords.append("", original)).single()
        assertEquals(original, restored)
    }

    @Test fun practiceHistoryDoesNotChangeStoredText() {
        val existing = PlayHistoryRecords.append("", historyEntry(score = 100))
        val updated = PlayHistoryRecords.appendIfAllowed(
            existing, historyEntry(score = 9999), practiceMode = true
        )
        assertEquals(existing, updated)
        assertEquals(100, PlayHistoryRecords.read(updated).single().score)
    }

    @Test fun malformedHistoryLinesAreIgnored() {
        val valid = PlayHistoryRecords.append("", historyEntry(score = 42))
        val entries = PlayHistoryRecords.read("bad\n$valid\n1\tbad")
        assertEquals(1, entries.size)
        assertEquals(42, entries.single().score)
    }

    @Test fun latestHistoryEntryCanBeSelectedBySongAndCourse() {
        var text = PlayHistoryRecords.append("", historyEntry(key = "song#0", score = 10, playedAt = 1L))
        text = PlayHistoryRecords.append(text, historyEntry(key = "other#0", score = 99, playedAt = 2L))
        text = PlayHistoryRecords.append(text, historyEntry(key = "song#0", score = 20, playedAt = 3L))
        assertEquals(20, PlayHistoryRecords.latestFor(text, "song#0")?.score)
        assertNull(PlayHistoryRecords.latestFor(text, "song#1"))
    }

    private fun historyEntry(
        key: String = "song#0",
        score: Int = 1000,
        perfect: Int = 10,
        good: Int = 1,
        bad: Int = 0,
        rolls: Int = 2,
        mine: Int = 0,
        mineAvoid: Int = 1,
        maxCombo: Int = 10,
        gauge: Double = 100.0,
        cleared: Boolean = true,
        playedAt: Long = 1L
    ) = PlayHistoryEntry(
        key, score, perfect, good, bad, rolls, mine, mineAvoid,
        maxCombo, gauge, cleared, playedAt
    )
}
