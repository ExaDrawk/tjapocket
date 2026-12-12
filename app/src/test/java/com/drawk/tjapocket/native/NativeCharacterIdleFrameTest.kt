package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.File
import java.nio.file.Files

class NativeCharacterIdleFrameTest {
    private fun pack(withConfig: String? = null, folder: String = "Normal", vararg frames: String): File {
        val dir = Files.createTempDirectory("chara-idle").toFile()
        val normal = File(dir, folder).apply { mkdirs() }
        frames.forEach { File(normal, it).writeBytes(byteArrayOf(1)) }
        if (withConfig != null) File(dir, "CharaConfig.txt").writeText(withConfig)
        return dir
    }

    @Test fun firstNumberedFrameWhenNoMotionIsListed() {
        val dir = pack(null, "Normal", "10.png", "2.png", "0.png", "cover.png")
        try {
            assertEquals(File(dir, "Normal/0.png"), NativeCharacterPreview.idleFrame(dir))
        } finally { dir.deleteRecursively() }
    }

    @Test fun motionListPicksItsFirstFrame() {
        val dir = pack("Game_Chara_Motion_Normal=2,1\n", "Normal", "0.png", "1.png", "2.png")
        try {
            assertEquals(File(dir, "Normal/2.png"), NativeCharacterPreview.idleFrame(dir))
        } finally { dir.deleteRecursively() }
    }

    @Test fun outOfRangeMotionEntriesAreIgnored() {
        val dir = pack("Game_Chara_Motion_Normal=99,1\n", "Normal", "0.png", "1.png")
        try {
            assertEquals(File(dir, "Normal/1.png"), NativeCharacterPreview.idleFrame(dir))
        } finally { dir.deleteRecursively() }
    }

    @Test fun fullyOutOfRangeMotionFallsBackToFirstFrame() {
        val dir = pack("Game_Chara_Motion_Normal=99\n", "Normal", "0.png", "1.png")
        try {
            assertEquals(File(dir, "Normal/0.png"), NativeCharacterPreview.idleFrame(dir))
        } finally { dir.deleteRecursively() }
    }

    @Test fun folderNameIsCaseInsensitive() {
        val dir = pack(null, "normal", "0.png")
        try {
            assertEquals(File(dir, "normal/0.png"), NativeCharacterPreview.idleFrame(dir))
        } finally { dir.deleteRecursively() }
    }

    @Test fun noNormalFramesMeansNoIdleFrame() {
        val empty = pack(null, "Normal")
        val noFolder = Files.createTempDirectory("chara-idle").toFile()
        try {
            assertNull(NativeCharacterPreview.idleFrame(empty))
            assertNull(NativeCharacterPreview.idleFrame(noFolder))
            assertNull(NativeCharacterPreview.idleFrame(File(noFolder, "gone")))
        } finally {
            empty.deleteRecursively(); noFolder.deleteRecursively()
        }
    }
}
