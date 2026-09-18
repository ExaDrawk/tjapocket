package com.drawk.tjapocket

import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.data.SongEntry
import com.drawk.tjapocket.ui.songMatchesQuery
import com.drawk.tjapocket.ui.visibleSongEntries
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SongSearchTest {
    @Test fun matchesTitleSubtitleAndGenre() {
        val song = song(title = "Balloon Test", subtitle = "風船", genre = "ゲーム")

        assertTrue(songMatchesQuery(song, "balloon"))
        assertTrue(songMatchesQuery(song, "風船"))
        assertTrue(songMatchesQuery(song, "ゲーム"))
    }

    @Test fun allWhitespaceSeparatedTokensMustMatch() {
        val song = song(title = "Taiko Drum Monster", subtitle = "OpenTaiko", genre = null)

        assertTrue(songMatchesQuery(song, "taiko open"))
        assertFalse(songMatchesQuery(song, "taiko missing"))
    }

    @Test fun blankQueryMatchesEverySong() {
        assertTrue(songMatchesQuery(song(title = "Any Song"), "  \t"))
    }

    @Test fun recentFilterSortsNewestFirstAndComposesWithFavorites() {
        val old = song("Old", lastPlayedAt = 10L)
        val newest = song("Newest", lastPlayedAt = 20L)
        val never = song("Never")
        val songs = listOf(old, newest, never)

        assertTrue(visibleSongEntries(songs, recentOnly = true, favoriteOnly = false).map { it.title } == listOf("Newest", "Old"))
        assertTrue(visibleSongEntries(songs, recentOnly = true, favoriteOnly = true, isFavorite = { it.title == "Old" }) == listOf(old))
    }

    @Test fun visibleListAppliesQueryForTheNativeRendererToo() {
        val songs = listOf(
            song("Taiko Drum Monster"),
            song("Balloon Test", subtitle = "Taiko")
        )

        assertTrue(visibleSongEntries(songs, recentOnly = false, favoriteOnly = false, query = "balloon")
            .map { it.title } == listOf("Balloon Test"))
    }

    private fun song(title: String, subtitle: String = "", genre: String? = null, lastPlayedAt: Long = 0L) = SongEntry(
        id = title,
        title = title,
        subtitle = subtitle,
        genre = genre,
        bpm = 120.0,
        tjaLocation = "test.tja",
        isContentUri = false,
        dirLocation = ".",
        dirIsContentUri = false,
        courses = listOf(CourseMeta(0, "Easy", 1, false)),
        playCount = 0,
        lastPlayedAt = lastPlayedAt
    )
}
