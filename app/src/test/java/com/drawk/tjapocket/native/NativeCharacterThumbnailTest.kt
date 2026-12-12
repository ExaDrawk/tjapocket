package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class NativeCharacterThumbnailTest {
    @Test fun sampleSizeKeepsBothDimensionsBounded() {
        // 644x644 into a 322x322 request decodes at exactly 322x322.
        assertEquals(2, NativeCharacterThumbnail.sampleSize(644, 644, 322, 322))
        assertEquals(4, NativeCharacterThumbnail.sampleSize(800, 800, 200, 200))
        // Large square sources are never decoded at full size for a small request.
        assertEquals(8, NativeCharacterThumbnail.sampleSize(4000, 4000, 322, 322))
    }

    @Test fun sampleSizeDownsamplesWideAndTallPictures() {
        // Wide pack art (849x440) must shrink too, not decode at full size.
        assertEquals(2, NativeCharacterThumbnail.sampleSize(849, 440, 322, 322))
        // Tall pack art (884x1543).
        assertEquals(4, NativeCharacterThumbnail.sampleSize(884, 1543, 322, 322))
        // Extreme strip: the long side is bounded even though the short side collapses.
        assertEquals(16, NativeCharacterThumbnail.sampleSize(10000, 50, 322, 322))
    }

    @Test fun sampleSizeLeavesSmallPicturesAlone() {
        assertEquals(1, NativeCharacterThumbnail.sampleSize(100, 80, 322, 322))
        assertEquals(1, NativeCharacterThumbnail.sampleSize(322, 322, 322, 322))
    }

    @Test fun sampleSizeRejectsNonPositiveSizes() {
        assertThrows(IllegalArgumentException::class.java) {
            NativeCharacterThumbnail.sampleSize(0, 100, 100, 100)
        }
        assertThrows(IllegalArgumentException::class.java) {
            NativeCharacterThumbnail.sampleSize(100, 100, 0, 100)
        }
    }

    @Test fun renderImageFindsExactAndLowercaseNames() {
        val dir = Files.createTempDirectory("chara-thumb").toFile()
        try {
            assertNull(NativeCharacterThumbnail.renderImage(dir))
            File(dir, "Render.png").writeBytes(byteArrayOf(1))
            assertEquals(File(dir, "Render.png"), NativeCharacterThumbnail.renderImage(dir))
            File(dir, "Render.png").delete()
            File(dir, "render.png").writeBytes(byteArrayOf(1))
            assertEquals(File(dir, "render.png"), NativeCharacterThumbnail.renderImage(dir))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test fun renderImageIsNullForAMissingDirectory() {
        val gone = File(Files.createTempDirectory("chara-thumb").toFile(), "gone")
        assertNull(NativeCharacterThumbnail.renderImage(gone))
    }

    @Test fun boundedCacheEvictsEldestBeyondTheCap() {
        val cache = BoundedCache<String, Int>(100) { _, value -> value }
        assertEquals(emptyList<Int>(), cache.put("a", 60))
        // Storing b (60) would reach 120 bytes, so a is evicted.
        assertEquals(listOf(60), cache.put("b", 60))
        assertNull(cache.get("a"))
        assertEquals(60, cache.get("b"))
        assertEquals(60, cache.sizeBytes())
    }

    @Test fun boundedCacheAccountsReplacementsAndClear() {
        val cache = BoundedCache<String, Int>(100) { _, value -> value }
        cache.put("a", 30)
        cache.put("b", 30)
        // Replacing a with a larger value must not double-count the old size.
        assertEquals(emptyList<Int>(), cache.put("a", 40))
        assertEquals(70, cache.sizeBytes())
        assertEquals(true, cache.get("a") == 40)
        assertEquals(listOf(30, 40), cache.clear().sorted())
        assertEquals(0, cache.sizeBytes())
        assertNull(cache.get("b"))
    }

    @Test fun cacheKeyReflectsFileAndRequestSize() {
        val dir = Files.createTempDirectory("chara-thumb").toFile()
        try {
            val file = File(dir, "Render.png").apply { writeBytes(byteArrayOf(1, 2, 3)) }
            val key = NativeCharacterThumbnail.cacheKey(file, 322, 322)
            assertTrue(key.contains("322x322"))
            assertEquals(key, NativeCharacterThumbnail.cacheKey(file, 322, 322))
            assertTrue(key != NativeCharacterThumbnail.cacheKey(file, 161, 161))
        } finally {
            dir.deleteRecursively()
        }
    }
}
