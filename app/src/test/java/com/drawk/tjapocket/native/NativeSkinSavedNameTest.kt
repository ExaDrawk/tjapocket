package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class NativeSkinSavedNameTest {
    // The copy-count word as corrupted in saved-skin names written by older builds
    // (the intended word is 保存版), plus the junk segment that followed it.
    private val garbledCopy = "井ｿ晏ｭ倡沿"
    private val junk = "噂n"

    @Test fun garbledSavedNameIsCorrectedKeepingTheCopyNumber() {
        assertEquals("あきら Ch. Nijiiro Style・保存版 1",
            correctedSkinDisplayName("あきら Ch. Nijiiro Style・$garbledCopy 1・${junk}default=false"))
        assertEquals("あきら Ch. Nijiiro Style・保存版 2",
            correctedSkinDisplayName("あきら Ch. Nijiiro Style・$garbledCopy 2・${junk}default=false"))
        assertEquals("Nijiiro Style・保存版 1",
            correctedSkinDisplayName("Nijiiro Style・$garbledCopy 1・${junk}default=false"))
    }

    @Test fun literalBackslashSuffixIsCorrectedToo() {
        assertEquals("Nijiiro Style・保存版 1",
            correctedSkinDisplayName("Nijiiro Style・$garbledCopy 1・\\ndefault=false"))
    }

    @Test fun olderTrailingDotFormIsTrimmed() {
        assertEquals("Nijiiro Style・保存版 1", correctedSkinDisplayName("Nijiiro Style・保存版 1・"))
        assertEquals("保存版 1", correctedSkinDisplayName("保存版 1\ndefault=false"))
    }

    @Test fun ordinaryNamesAreUnchanged() {
        assertEquals("Pocket Simple", correctedSkinDisplayName("Pocket Simple"))
        assertEquals("Omo-Daiko", correctedSkinDisplayName("Omo-Daiko"))
        assertEquals("Foo・Bar 1", correctedSkinDisplayName("Foo・Bar 1"))
        assertEquals("あきら Ch. Nijiiro Style・保存版 1",
            correctedSkinDisplayName("あきら Ch. Nijiiro Style・保存版 1"))
    }

    @Test fun savedSkinIniWritesTheIntendedName() {
        val text = savedSkinIniText("akira-nijiiro", "あきら Ch. Nijiiro Style", 1)
        assertEquals("id=akira-nijiiro-saved-1\nname=あきら Ch. Nijiiro Style・保存版 1\n", text)
        assertFalse(text.contains("default=false"))
        assertFalse(text.contains(garbledCopy))
    }
}
