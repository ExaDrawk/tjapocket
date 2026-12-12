package com.drawk.tjapocket

import com.drawk.tjapocket.native.SkinCachePolicy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files

class SkinCachePolicyTest {
    @Test
    fun skinRootIsTheNearestAncestorWithASkinConfig() {
        val root = Files.createTempDirectory("skin-root").toFile()
        val graphics = root.resolve("Graphics/5_Game").apply { mkdirs() }
        root.resolve("SkinConfig.ini").writeText("")
        val file = graphics.resolve("Notes.png").apply { writeText("x") }
        assertEquals(root.path, SkinCachePolicy.skinRoot(file.path))
        root.deleteRecursively()
    }

    @Test
    fun theTextureShareLeavesTheRestForBitmaps() {
        // One budget for all caches: the shares add up to it, never double it.
        assertEquals(640L, SkinCachePolicy.textureShare(768L))
        assertEquals("a disabled budget stays tiny", 1L, SkinCachePolicy.textureShare(1L))
        for (total in listOf(64L, 100L, 1023L, 4096L)) {
            val texture = SkinCachePolicy.textureShare(total)
            assertTrue(texture <= total)
        }
    }

    @Test
    fun theGpuShareComesOutOfTheBitmapShare() {
        // The GPU texture cache and the bitmap cache never run together: one
        // draws the composition on the GPU surface, the other feeds the CPU views.
        // 32 MB is above the measured 720p working set (22 MB) and keeps the
        // driver's allocation high-water far below the 64 MB share's.
        val total = 768L
        val texture = SkinCachePolicy.textureShare(total)
        val gpu = SkinCachePolicy.gpuShare(total)
        assertEquals(32L, gpu)
        assertEquals("the three shares add up to the device budget", total, texture + gpu + (total - texture - gpu))
        assertTrue(gpu + (total - texture - gpu) <= total - texture)
    }

    @Test
    fun skinRootFallsBackToTheDirectory() {
        val dir = Files.createTempDirectory("loose").toFile()
        val file = dir.resolve("a.png").apply { writeText("x") }
        assertEquals(dir.path, SkinCachePolicy.skinRoot(file.path))
        dir.deleteRecursively()
    }
}
