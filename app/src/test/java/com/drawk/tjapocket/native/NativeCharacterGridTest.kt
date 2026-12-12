package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class NativeCharacterGridTest {
    @Test fun landscapeDialogGetsSevenColumns() {
        // 520dp dialog, 40dp side margins, 8dp gaps, 60dp minimum cell (density-independent units).
        assertEquals(7, characterGridColumns(480, 8, 60))
        assertEquals(61, characterCellWidthPx(480, 8, 7))
    }

    @Test fun portraitDialogGetsFourColumns() {
        // 351dp-wide dialog leaves 311dp for the grid.
        assertEquals(4, characterGridColumns(311, 8, 60))
        assertEquals(71, characterCellWidthPx(311, 8, 4))
        // The narrowest dialog (320dp) still fits four columns.
        assertEquals(4, characterGridColumns(280, 8, 60))
        assertEquals(64, characterCellWidthPx(280, 8, 4))
    }

    @Test fun cellsNeverDropBelowTheMinimumUnlessForced() {
        assertEquals(3, characterGridColumns(200, 8, 60))
        assertEquals(3, characterGridColumns(100, 8, 60))
        // With room to spare, the chosen column count keeps cells at or above the minimum.
        val columns = characterGridColumns(480, 8, 60)
        assertTrue(characterCellWidthPx(480, 8, columns) >= 60)
    }

    @Test fun frameHeightIsEightNinthsRatio() {
        assertEquals(68, characterFrameHeightPx(61))
        assertEquals(79, characterFrameHeightPx(71))
    }

    @Test fun nameSplitsAtTheLastSeparator() {
        assertEquals("あきら Ch. Nijiiro Style" to "標準キャラクター",
            characterNameParts("あきら Ch. Nijiiro Style / 標準キャラクター"))
        assertEquals("Omo-Daiko" to "標準キャラクター",
            characterNameParts("Omo-Daiko / 標準キャラクター"))
    }

    @Test fun nameBodyStopsAtNewlineAndDropsTrailingDot() {
        assertEquals("あきら Ch. Nijiiro Style・保存版 1" to "標準キャラクター",
            characterNameParts("あきら Ch. Nijiiro Style・保存版 1・\ndefault=false / 標準キャラクター"))
    }

    @Test fun kindDisplayShortensKnownKinds() {
        assertEquals("標準", characterKindShort("標準キャラクター"))
        assertEquals("キャラ 2", characterKindShort("キャラクター 2"))
        assertEquals("キャラ", characterKindShort("キャラクター"))
        assertEquals("その他", characterKindShort("その他"))
    }

    @Test fun plainPackNamesDoNotSplit() {
        assertNull(characterNameParts("02v2 - Student (A)"))
        assertNull(characterNameParts("25 - Dreamseeker Paku"))
        assertNull(characterNameParts(" / 標準キャラクター"))
        assertNull(characterNameParts("Omo-Daiko / "))
    }

    @Test fun gridRejectsNonPositiveSizes() {
        assertThrows(IllegalArgumentException::class.java) { characterGridColumns(0, 8, 60) }
        assertThrows(IllegalArgumentException::class.java) { characterGridColumns(480, -1, 60) }
        assertThrows(IllegalArgumentException::class.java) { characterGridColumns(480, 8, 0) }
        assertThrows(IllegalArgumentException::class.java) { characterCellWidthPx(480, 8, 0) }
        assertThrows(IllegalArgumentException::class.java) { characterFrameHeightPx(0) }
    }
}
