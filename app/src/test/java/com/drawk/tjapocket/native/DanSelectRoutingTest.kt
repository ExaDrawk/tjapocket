package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class DanSelectRoutingTest {
    // OpenTaiko 0.5.3 CActSelect段位挑戦選択画面.cs:54-72: right walks to the previous row and left
    // to the next (rows are drawn right to left), clamped; standard_dan.lua wraps a four-slot walk.
    @Test
    fun theLegacyConfirmWalksLikeOpenTaiko053AndTheModuleConfirmWraps() {
        assertEquals(0, danConfirmChoice(0, 1, 3))
        assertEquals(1, danConfirmChoice(0, -1, 3))
        assertEquals(2, danConfirmChoice(1, -1, 3))
        assertEquals(2, danConfirmChoice(2, -1, 3))
        assertEquals(1, danConfirmChoice(2, 1, 3))
        assertEquals(0, danConfirmChoice(3, 1, 4))
        assertEquals(3, danConfirmChoice(0, -1, 4))
    }

    // A 0.5.3-format skin has no Modules/Stages/dan_select: Global/Modules and Lang alone must not
    // route it to the Lua dan list (that opened an empty screen instead of the hand-written list).
    @Test
    fun aSkinWithoutItsDanSelectStageKeepsTheHandWrittenList() {
        val root = Files.createTempDirectory("dan-route").toFile()
        try {
            val skin = File(root, "System/pocket-simple").apply { mkdirs() }
            File(root, "Global/Modules").mkdirs()
            File(root, "Lang").mkdirs()
            assertFalse(DanSelectBackend.luaReady(skin.path))
            File(skin, "Modules/Stages/dan_select").mkdirs()
            assertTrue(DanSelectBackend.luaReady(skin.path))
        } finally {
            root.deleteRecursively()
        }
    }
}
