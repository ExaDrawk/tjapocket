package com.drawk.tjapocket.skin

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.io.File
import java.nio.file.Files
import java.util.Base64

class OpenTaikoSkinImageTest {
    @Test
    fun acceptsApi24BitmapFormatsByDecodedMimeNotFilename() {
        listOf(
            "image/png",
            "image/jpeg",
            "image/webp",
            "image/gif",
            "image/bmp",
            "image/x-ms-bmp",
            "image/vnd.wap.wbmp",
            null
        ).forEach { mime ->
            assertTrue("mime=$mime", OpenTaikoSkin.isSupportedOpenTaikoImageMime(mime))
        }
    }

    @Test
    fun rejectsUnsupportedMimeAndUnsafeDecodedDimensions() {
        assertFalse(OpenTaikoSkin.isSupportedOpenTaikoImageMime("image/svg+xml"))
        listOf("asset.tga", "asset.dds", "asset.ppm", "asset.pfm", "asset.hdr", "asset.dib")
            .forEach { assertTrue("extension=$it", OpenTaikoSkin.isSupportedOpenTaikoImageExtension(it)) }
        assertFalse(OpenTaikoSkin.isSafeImageBounds(0, 1))
        assertFalse(OpenTaikoSkin.isSafeImageBounds(8193, 1))
        assertTrue(OpenTaikoSkin.isSafeImageBounds(4096, 4096))
        assertFalse(OpenTaikoSkin.isSafeImageBounds(4097, 4096))
        assertTrue(OpenTaikoSkin.isSafeImageBounds(1920, 1080))
    }

    @Test
    fun loadingSkinDoesNotRewriteOriginalGraphicsBytes() {
        val root = Files.createTempDirectory("tjapocket-skin-image-").toFile()
        try {
            File(root, "SkinConfig.ini").writeText("Name=Test\n")
            val graphics = File(root, "Graphics/5_Game").apply { mkdirs() }
            val original = Base64.getDecoder().decode(
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
            )
            val image = File(graphics, "asset.jpg").apply { writeBytes(original) }

            assertTrue(OpenTaikoSkin.fromDirectory(root) != null)
            assertArrayEquals(original, image.readBytes())
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun resolvesTheRequestedImageByBaseNameWhenSkinUsesAnotherOpenTaikoFormat() {
        val root = Files.createTempDirectory("tjapocket-skin-extension-").toFile()
        try {
            File(root, "SkinConfig.ini").writeText("Name=Test\n")
            val graphics = File(root, "Graphics/5_Game").apply { mkdirs() }
            File(graphics, "asset.tga").writeBytes(byteArrayOf(1))
            val skin = OpenTaikoSkin.fromDirectory(root)

            assertTrue(skin != null)
            assertEquals("5_Game/asset.tga", skin!!.resolve("5_Game/asset.png"))
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun bundledSpecialNoteAssetsRemainByteIdenticalToSimpleStyle() {
        val root = generateSequence(File(System.getProperty("user.dir")).absoluteFile) { it.parentFile }
            .firstOrNull { File(it, "app/src/main/assets/open-taiko").isDirectory }
            ?: File(System.getProperty("user.dir")).absoluteFile
        val source = File(root, "OpenTaiko/publish/System/SimpleStyle (1080p)")
        val bundled = File(root, "app/src/main/assets/open-taiko")
        val names = listOf(
            "Graphics/Menu_Title.png",
            "Graphics/Menu_Highlight.png",
            "Graphics/3_SongSelect/Background.png",
            "Graphics/3_SongSelect/Header.png",
            "Graphics/3_SongSelect/Bar_Select.png",
            "Graphics/3_SongSelect/Bar_Genre_Overlay.png",
            "Graphics/3_SongSelect/Bar_Genre/Bar_Genre_0.png",
            "Graphics/3_SongSelect/Difficulty_Select/Difficulty_Bar.png",
            "Graphics/3_SongSelect/Difficulty_Select/Difficulty_Number.png",
            "Graphics/3_SongSelect/Difficulty_Select/Difficulty_Star.png",
            "Graphics/3_SongSelect/Difficulty_Select/Difficulty_Select_Bar.png",
            "Graphics/3_SongSelect/Difficulty_Select/Difficulty_Back/Difficulty_Back_0.png",
            "Graphics/5_Game/Adlib.png",
            "Graphics/5_Game/Kusu.png",
            "Graphics/5_Game/FuseRoll.png",
            "Graphics/5_Game/SENotes_Extension.png",
            "Graphics/5_Game/Swap.png",
            "Graphics/5_Game/Notes_Arm.png",
            "Graphics/5_Game/Judge_Meter.png",
            "Graphics/5_Game/6_Taiko/Score.png",
            "Graphics/5_Game/6_Taiko/Combo.png",
            "Graphics/5_Game/6_Taiko/Combo_Big.png",
            "Graphics/5_Game/6_Taiko/Combo_Midium.png",
            "Graphics/5_Game/6_Taiko/Combo_Huge.png",
            "Graphics/5_Game/6_Taiko/Combo_Text.png",
            "Graphics/5_Game/6_Taiko/1P_Background.png",
            "Graphics/6_Result/Number.png",
            "Graphics/6_Result/Header.png",
            "Graphics/6_Result/DifficultyBar.png",
            "Graphics/6_Result/Gauge_Clear_Base.png",
            "Graphics/6_Result/Gauge_Clear.png",
            "Graphics/6_Result/Gauge_Killzone.png",
            "Graphics/6_Result/Gauge_Frame.png",
            "Graphics/6_Result/Score_Number.png",
            "Graphics/6_Result/Result_Soul_Fire.png",
            "Graphics/6_Result/Soul_Text.png"
        )
        names.forEach { relative ->
            val original = File(source, relative)
            val copy = File(bundled, relative)
            assertTrue("source asset is missing: ${original.path}", original.isFile)
            assertTrue("bundled asset is missing: ${copy.path}", copy.isFile)
            assertArrayEquals(relative, original.readBytes(), copy.readBytes())
        }
    }

    @Test
    fun decodesOpenTaikoNonAndroidImageFormats() {
        val tga = ByteArray(18 + 6).also { bytes ->
            bytes[2] = 2.toByte()
            bytes[12] = 2.toByte()
            bytes[14] = 1.toByte()
            bytes[16] = 24.toByte()
            bytes[18] = 0; bytes[19] = 0; bytes[20] = 255.toByte()
            bytes[21] = 0; bytes[22] = 255.toByte(); bytes[23] = 0
        }
        assertPixels(OpenTaikoImageDecoder.decode(tga, "sample.tga"), 2, 1, intArrayOf(0xffff0000.toInt(), 0xff00ff00.toInt()))

        val ppm = "P3\n2 1\n255\n255 0 0 0 0 255\n".toByteArray()
        assertPixels(OpenTaikoImageDecoder.decode(ppm, "sample.ppm"), 2, 1, intArrayOf(0xffff0000.toInt(), 0xff0000ff.toInt()))

        val dds = ByteArray(136).also { bytes ->
            "DDS ".toByteArray().copyInto(bytes)
            writeLe(bytes, 4, 124)
            writeLe(bytes, 12, 1)
            writeLe(bytes, 16, 2)
            writeLe(bytes, 20, 8)
            writeLe(bytes, 76, 32)
            writeLe(bytes, 80, 0x41)
            writeLe(bytes, 88, 32)
            writeLe(bytes, 92, 0x00ff0000)
            writeLe(bytes, 96, 0x0000ff00)
            writeLe(bytes, 100, 0x000000ff)
            writeLe(bytes, 104, 0xff000000.toInt())
            writeLe(bytes, 128, 0xffff0000.toInt())
            writeLe(bytes, 132, 0xff0000ff.toInt())
        }
        assertPixels(OpenTaikoImageDecoder.decode(dds, "sample.dds"), 2, 1, intArrayOf(0xffff0000.toInt(), 0xff0000ff.toInt()))

        val dib = ByteArray(44).also { bytes ->
            writeLe(bytes, 0, 40)
            writeLe(bytes, 4, 1)
            writeLe(bytes, 8, 1)
            writeLe(bytes, 12, 1)
            writeLe(bytes, 14, 24)
            writeLe(bytes, 20, 0)
            bytes[40] = 0; bytes[41] = 0; bytes[42] = 255.toByte(); bytes[43] = 0
        }
        assertPixels(OpenTaikoImageDecoder.decode(dib, "sample.dib"), 1, 1, intArrayOf(0xffff0000.toInt()))

        val pfm = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN).apply {
            put("Pf\n1 1\n-1.0\n".toByteArray())
            putFloat(1.0f)
        }.array()
        assertPixels(OpenTaikoImageDecoder.decode(pfm, "sample.pfm"), 1, 1, intArrayOf(0xffffffff.toInt()))

        val hdr = "#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n".toByteArray() + byteArrayOf(255.toByte(), 0, 0, 128.toByte())
        val hdrImage = OpenTaikoImageDecoder.decode(hdr, "sample.hdr")
        assertTrue(hdrImage != null)
        assertEquals(1, hdrImage!!.width)
        assertEquals(1, hdrImage.height)
        assertTrue((hdrImage.pixels[0] ushr 16 and 0xff) >= 250)
    }

    private fun writeLe(bytes: ByteArray, offset: Int, value: Int) {
        for (i in 0 until 4) bytes[offset + i] = (value ushr (i * 8)).toByte()
    }

    private fun assertPixels(image: OpenTaikoDecodedImage?, width: Int, height: Int, pixels: IntArray) {
        assertTrue(image != null)
        assertEquals(width, image!!.width)
        assertEquals(height, image.height)
        assertArrayEquals(pixels, image.pixels)
    }
}
