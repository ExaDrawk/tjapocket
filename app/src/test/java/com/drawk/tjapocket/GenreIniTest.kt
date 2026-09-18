package com.drawk.tjapocket

import com.drawk.tjapocket.data.GenreIni
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class GenreIniTest {
    @Test fun readsGenreNameOnlyInsideGenreSection() {
        val text = """
            [Other]
            GenreName=ignored
            [Genre]
            GenreName=ゲーム
        """.trimIndent()
        assertEquals("ゲーム", GenreIni.name(text))
    }

    @Test fun acceptsWhitespaceQuotesAndComments() {
        val text = """
            ; comment
            [Genre]
            GenreName = "  ボーカロイド  "
        """.trimIndent()
        assertEquals("ボーカロイド", GenreIni.name(text))
    }

    @Test fun missingOrEmptyNameIsIgnored() {
        assertNull(GenreIni.name("[Genre]\nGenreColor=#66cc66"))
        assertNull(GenreIni.name("GenreName=未分類"))
    }

    @Test fun laterSectionDoesNotLeakGenreName() {
        assertNull(GenreIni.name("[Genre]\nGenreName=\n[Other]\nGenreName=wrong"))
    }
}
