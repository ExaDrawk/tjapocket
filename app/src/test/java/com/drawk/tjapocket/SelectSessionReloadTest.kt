package com.drawk.tjapocket

import com.drawk.tjapocket.native.selectSessionNeedsReload
import com.drawk.tjapocket.native.sameSelectPath
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SelectSessionReloadTest {
    private val debugSkin = "/storage/emulated/0/Android/data/com.drawk.tjapocket.debug/files/" +
        "System/PC-Parity-0707/Open-World Memories"

    @Test
    fun aDebugSkinOverrideIsNotASelectionChange() {
        // The capture launches with this path while the stored skin id is another skin. The
        // effective skin a new session would use is still this path, so the session must stay.
        assertFalse(
            selectSessionNeedsReload(
                hasSession = true,
                loading = false,
                contentChanged = false,
                sessionSkinPath = debugSkin,
                currentSkinPath = debugSkin,
            )
        )
        assertTrue(sameSelectPath(debugSkin, "$debugSkin/"))
    }

    @Test
    fun aSkinPickedInSettingsReloadsTheSession() {
        assertTrue(
            selectSessionNeedsReload(
                hasSession = true,
                loading = false,
                contentChanged = false,
                sessionSkinPath = debugSkin,
                currentSkinPath = "/data/user/0/com.drawk.tjapocket/files/System/jpn-nijiiro",
            )
        )
    }

    @Test
    fun aContentFolderChangeReloadsTheSession() {
        assertTrue(
            selectSessionNeedsReload(
                hasSession = true,
                loading = false,
                contentChanged = true,
                sessionSkinPath = debugSkin,
                currentSkinPath = debugSkin,
            )
        )
    }

    @Test
    fun loadingOrMissingSessionsHaveNothingToCompare() {
        assertFalse(
            selectSessionNeedsReload(
                hasSession = false,
                loading = false,
                contentChanged = true,
                sessionSkinPath = null,
                currentSkinPath = debugSkin,
            )
        )
        assertFalse(
            selectSessionNeedsReload(
                hasSession = true,
                loading = true,
                contentChanged = true,
                sessionSkinPath = debugSkin,
                currentSkinPath = "other",
            )
        )
    }
}
