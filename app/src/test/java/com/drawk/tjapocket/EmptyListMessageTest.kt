package com.drawk.tjapocket

import com.drawk.tjapocket.ui.emptyListMessage
import org.junit.Assert.assertEquals
import org.junit.Test

class EmptyListMessageTest {
    @Test fun combinedSearchAndRecentNamesBothScopes() {
        assertEquals(
            "最近遊んだ曲に一致する検索結果はありません",
            emptyListMessage(query = "Direction", recentOnly = true, favoriteOnly = false)
        )
    }

    @Test fun combinedSearchAndFavoritesNamesBothScopes() {
        assertEquals(
            "お気に入りに一致する検索結果はありません",
            emptyListMessage(query = "Direction", recentOnly = false, favoriteOnly = true)
        )
    }

    @Test fun plainSearchKeepsKnownWording() {
        assertEquals("検索結果がありません", emptyListMessage("Direction", false, false))
    }

    @Test fun singleScopeMessagesAreUnchanged() {
        assertEquals("最近遊んだ曲はありません", emptyListMessage("", true, false))
        assertEquals("お気に入りはありません", emptyListMessage("", false, true))
        assertEquals("曲がありません", emptyListMessage("", false, false))
    }
}
