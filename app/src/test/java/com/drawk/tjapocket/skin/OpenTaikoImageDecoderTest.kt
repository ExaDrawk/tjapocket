package com.drawk.tjapocket.skin

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

class OpenTaikoImageDecoderTest {
    @Test
    fun decodesTgaBottomLeftTrueColorWithoutChangingSourceBytes() {
        val source = tga24(
            width = 2,
            height = 2,
            descriptor = 0,
            // TGA origin is bottom-left: blue, white, red, green.
            pixels = intArrayOf(0xff0000ff.toInt(), 0xffffffff.toInt(), 0xffff0000.toInt(), 0xff00ff00.toInt())
        )
        val before = source.copyOf()

        val decoded = OpenTaikoImageDecoder.decode(source, "asset.tga")

        assertNotNull(decoded)
        assertEquals(2, decoded!!.width)
        assertEquals(2, decoded.height)
        assertArrayEquals(
            intArrayOf(
                0xffff0000.toInt(), 0xff00ff00.toInt(),
                0xff0000ff.toInt(), 0xffffffff.toInt()
            ),
            decoded.pixels
        )
        assertArrayEquals(before, source)
    }

    @Test
    fun decodesTgaRleAndTopLeftAlpha() {
        val data = ByteArrayOutputStream().apply {
            write(byteArrayOf(0, 0, 10, 0, 1, 0, 1, 0, 0, 0, 0, 0, 2, 0, 1, 0, 32, 8))
            write(byteArrayOf(0x81.toByte(), 0, 0, 0, 0x80.toByte()))
        }.toByteArray()

        val decoded = OpenTaikoImageDecoder.decode(data, "asset.tga")

        assertNotNull(decoded)
        assertArrayEquals(intArrayOf(0x80000000.toInt(), 0x80000000.toInt()), decoded!!.pixels)
    }

    @Test
    fun decodesDdsUncompressedAndBc1() {
        val uncompressed = ddsHeader(2, 1, "", 32, 8).toMutableList().apply {
            addAll(byteArrayOf(0, 0, 255.toByte(), 255.toByte(), 0, 255.toByte(), 0, 255.toByte()).toList())
        }.toByteArray()
        val packed = OpenTaikoImageDecoder.decode(uncompressed, "asset.dds")
        assertNotNull(packed)
        assertArrayEquals(intArrayOf(0xffff0000.toInt(), 0xff00ff00.toInt()), packed!!.pixels)

        val bc1 = ddsHeader(4, 4, "DXT1", 0, 8).toMutableList().apply {
            addAll(byteArrayOf(0, 0xf8.toByte(), 0x1f, 0, 0, 0, 0, 0).toList())
        }.toByteArray()
        val compressed = OpenTaikoImageDecoder.decode(bc1, "asset.dds")
        assertNotNull(compressed)
        assertEquals(16, compressed!!.pixels.size)
        assertEquals(0xffff0000.toInt(), compressed.pixels[0])
    }

    @Test
    fun decodesPpmPfmDibAndHdr() {
        val ppm = concat("P6\n2 1\n255\n".toByteArray(), byteArrayOf(255.toByte(), 0, 0, 0, 255.toByte(), 0))
        val ppmImage = OpenTaikoImageDecoder.decode(ppm, "asset.ppm")
        assertNotNull(ppmImage)
        assertArrayEquals(intArrayOf(0xffff0000.toInt(), 0xff00ff00.toInt()), ppmImage!!.pixels)

        val pfm = concat(
            "Pf\n1 2\n-1.0\n".toByteArray(),
            floatLe(0f), // bottom row
            floatLe(1f)  // top row
        )
        val pfmImage = OpenTaikoImageDecoder.decode(pfm, "asset.pfm")
        assertNotNull(pfmImage)
        assertArrayEquals(intArrayOf(0xffffffff.toInt(), 0xff000000.toInt()), pfmImage!!.pixels)

        val dib = ByteArrayOutputStream().apply {
            write(intLe(40))
            write(intLe(2)); write(intLe(1)); write(shortLe(1)); write(shortLe(8))
            write(intLe(0)); write(intLe(4)); write(intLe(0)); write(intLe(0)); write(intLe(2)); write(intLe(0))
            // palette index 0 = blue, index 1 = red
            write(byteArrayOf(255.toByte(), 0, 0, 0, 0, 0, 255.toByte(), 0))
            write(byteArrayOf(1, 0, 0, 0))
        }.toByteArray()
        val dibImage = OpenTaikoImageDecoder.decode(dib, "asset.dib")
        assertNotNull(dibImage)
        assertArrayEquals(intArrayOf(0xffff0000.toInt(), 0xff0000ff.toInt()), dibImage!!.pixels)

        val hdr = concat(
            "#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n".toByteArray(),
            byteArrayOf(128.toByte(), 0, 0, 129.toByte())
        )
        val hdrImage = OpenTaikoImageDecoder.decode(hdr, "asset.hdr")
        assertNotNull(hdrImage)
        assertEquals(0xffff0000.toInt(), hdrImage!!.pixels[0])
    }

    @Test
    fun rejectsTruncatedAndUnsupportedCustomImages() {
        assertNull(OpenTaikoImageDecoder.decode(byteArrayOf(1, 2, 3), "asset.tga"))
        assertNull(OpenTaikoImageDecoder.decode("not an image".toByteArray(), "asset.dds"))
        assertNull(OpenTaikoImageDecoder.decode(byteArrayOf(), "asset.png"))
    }

    private fun tga24(width: Int, height: Int, descriptor: Int, pixels: IntArray): ByteArray =
        ByteArrayOutputStream().apply {
            write(byteArrayOf(0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0))
            write(byteArrayOf(width.toByte(), (width shr 8).toByte(), height.toByte(), (height shr 8).toByte(), 24, descriptor.toByte()))
            pixels.forEach { color -> write(byteArrayOf((color and 0xff).toByte(), ((color ushr 8) and 0xff).toByte(), ((color ushr 16) and 0xff).toByte())) }
        }.toByteArray()

    private fun ddsHeader(width: Int, height: Int, fourCc: String, bits: Int, pitch: Int): ByteArray {
        val header = ByteArray(128)
        header[0] = 'D'.code.toByte(); header[1] = 'D'.code.toByte(); header[2] = 'S'.code.toByte(); header[3] = ' '.code.toByte()
        putInt(header, 4, 124)
        putInt(header, 8, 0x1007)
        putInt(header, 12, height); putInt(header, 16, width); putInt(header, 20, pitch); putInt(header, 28, 1)
        putInt(header, 76, 32)
        if (fourCc.isNotEmpty()) {
            putInt(header, 80, 0x4)
            fourCc.toByteArray().copyInto(header, 84)
        } else {
            putInt(header, 80, 0x41)
            putInt(header, 88, bits)
            putInt(header, 92, 0x00ff0000)
            putInt(header, 96, 0x0000ff00)
            putInt(header, 100, 0x000000ff)
            putInt(header, 104, 0xff000000.toInt())
        }
        return header
    }

    private fun putInt(target: ByteArray, offset: Int, value: Int) {
        target[offset] = value.toByte()
        target[offset + 1] = (value ushr 8).toByte()
        target[offset + 2] = (value ushr 16).toByte()
        target[offset + 3] = (value ushr 24).toByte()
    }

    private fun intLe(value: Int): ByteArray = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(value).array()
    private fun shortLe(value: Int): ByteArray = ByteBuffer.allocate(2).order(ByteOrder.LITTLE_ENDIAN).putShort(value.toShort()).array()
    private fun floatLe(value: Float): ByteArray = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putFloat(value).array()
    private fun concat(vararg arrays: ByteArray): ByteArray = arrays.fold(ByteArray(0)) { result, next -> result + next }
}
