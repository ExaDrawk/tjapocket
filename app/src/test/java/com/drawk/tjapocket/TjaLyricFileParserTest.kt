package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaLyricFileParser
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TjaLyricFileParserTest {
    @Test fun lrcSupportsMultipleTimestampsAndFractionWidths() {
        val events = TjaLyricFileParser.parse(
            "song.lrc",
            "[00:01.5][00:02:50]one\n[01:02]two"
        )!!

        assertEquals(listOf(1500.0, 2500.0, 62_000.0), events.map { it.timeMs })
        assertEquals(listOf("one", "one", "two"), events.map { it.text })
    }

    @Test fun vttUsesCueStartAndClearsAtCueEnd() {
        val events = TjaLyricFileParser.parse(
            "song.vtt",
            """
                WEBVTT

                00:01.000 --> 00:02.500
                <c.colorE5>hello &amp; bye</c>

                00:04.000 --> 00:05.000
                next
            """.trimIndent()
        )!!

        assertEquals(listOf(1000.0, 2500.0, 4000.0, 5000.0), events.map { it.timeMs })
        assertEquals(listOf("hello & bye", "", "next", ""), events.map { it.text })
    }

    @Test fun vttRejectsNonWebVttAndIgnoresNotes() {
        val events = TjaLyricFileParser.parse("song.vtt", "not a caption")!!
        assertTrue(events.isEmpty())
        val ignored = TjaLyricFileParser.parse(
            "song.vtt",
            "WEBVTT\n\nNOTE ignored\n\n00:00.000 --> 00:01.000\nshown"
        )!!
        assertEquals(listOf("shown", ""), ignored.map { it.text })
    }

    @Test fun externalFileTakesPrecedenceOverInlineLyricAndOffsetIsShared() {
        val song = TjaParser.parse(
            """
                TITLE:External lyric
                BPM:60
                OFFSET:-1.0
                LYRICS: song.lrc
                COURSE:Oni
                #START
                #LYRIC inline must be ignored
                1,
                #END
            """.trimIndent(),
            "song.tja",
            mapOf("song.lrc" to "[00:01.50]external")
        )

        val lyric = song.courses.single().lyrics.single()
        assertEquals("external", lyric.text)
        assertEquals(2500.0, lyric.timeMs, 0.001)
        assertEquals(listOf("song.lrc"), TjaParser.lyricFileReferences("LYRICFILE: song.lrc"))
    }
}
