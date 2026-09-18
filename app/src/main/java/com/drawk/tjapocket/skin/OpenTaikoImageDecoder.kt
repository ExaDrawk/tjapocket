package com.drawk.tjapocket.skin

import java.nio.charset.StandardCharsets
import kotlin.math.abs
import kotlin.math.pow

/**
 * Decodes the formats accepted by OpenTaiko's CTexture when Android's
 * BitmapFactory does not provide a decoder. The input is never modified and
 * the result is a plain ARGB pixel buffer so this class stays unit-testable
 * without an Android graphics runtime.
 */
internal data class OpenTaikoDecodedImage(
    val width: Int,
    val height: Int,
    val pixels: IntArray
)

internal object OpenTaikoImageDecoder {
    private val customExtensions = setOf("tga", "dds", "ppm", "pfm", "hdr", "dib")

    fun supports(fileName: String): Boolean =
        fileName.substringAfterLast('.', "").lowercase() in customExtensions

    fun decode(bytes: ByteArray, fileName: String): OpenTaikoDecodedImage? {
        val extension = fileName.substringAfterLast('.', "").lowercase()
        return when (extension) {
            "tga" -> decodeTga(bytes)
            "dds" -> decodeDds(bytes)
            "ppm" -> decodePpm(bytes)
            "pfm" -> decodePfm(bytes)
            "hdr" -> decodeHdr(bytes)
            "dib" -> decodeDib(bytes)
            else -> null
        }
    }

    private fun decodeTga(data: ByteArray): OpenTaikoDecodedImage? {
        if (data.size < 18) return null
        val colorMapType = u8(data[1])
        val imageType = u8(data[2])
        val indexed = imageType == 1 || imageType == 9
        val trueColor = imageType == 2 || imageType == 10
        val grayscale = imageType == 3 || imageType == 11
        if ((!indexed && !trueColor && !grayscale) || (colorMapType != 0 && colorMapType != 1)) return null

        val width = u16(data, 12)
        val height = u16(data, 14)
        if (!safeDimensions(width, height)) return null
        val descriptor = u8(data[17])
        val alphaBits = descriptor and 0x0f
        var offset = 18
        val idLength = u8(data[0])
        if (!canRead(data, offset, idLength)) return null
        offset += idLength

        val colorMapFirst = u16(data, 3)
        val colorMapLength = u16(data, 5)
        val colorMapBits = u8(data[7])
        val palette = if (indexed) {
            if (colorMapType != 1 || colorMapLength <= 0 || colorMapBits !in setOf(15, 16, 24, 32)) return null
            val paletteBytes = (colorMapBits + 7) / 8
            if (!canRead(data, offset, colorMapLength * paletteBytes)) return null
            val values = IntArray(colorMapLength)
            for (i in values.indices) {
                values[i] = readTgaColor(data, offset + i * paletteBytes, colorMapBits, alphaBits)
            }
            offset += colorMapLength * paletteBytes
            values
        } else {
            if (colorMapType != 0) return null
            null
        }

        val pixelBits = u8(data[16])
        val pixelBytes = when {
            indexed && pixelBits in setOf(8, 16) -> (pixelBits + 7) / 8
            trueColor && pixelBits in setOf(16, 24, 32) -> pixelBits / 8
            grayscale && pixelBits in setOf(8, 16) -> pixelBits / 8
            else -> return null
        }
        val total = width * height
        val pixels = IntArray(total)
        var written = 0

        fun readPixel(): Int? {
            if (!canRead(data, offset, pixelBytes)) return null
            val color = when {
                indexed -> {
                    val index = if (pixelBytes == 1) u8(data[offset]) else u16(data, offset)
                    val paletteIndex = index - colorMapFirst
                    palette?.getOrNull(paletteIndex)
                }
                trueColor -> readTgaColor(data, offset, pixelBits, alphaBits)
                else -> {
                    val gray = u8(data[offset])
                    if (pixelBytes == 1) argb(255, gray, gray, gray)
                    else argb(u8(data[offset + 1]), gray, gray, gray)
                }
            }
            offset += pixelBytes
            return color
        }

        fun write(color: Int): Boolean {
            val sourceX = written % width
            val sourceY = written / width
            val destinationX = if (descriptor and 0x10 != 0) width - 1 - sourceX else sourceX
            val destinationY = if (descriptor and 0x20 != 0) sourceY else height - 1 - sourceY
            pixels[destinationY * width + destinationX] = color
            written++
            return true
        }

        while (written < total) {
            val packet = if (imageType == 9 || imageType == 10 || imageType == 11) {
                if (!canRead(data, offset, 1)) return null
                u8(data[offset++])
            } else {
                0
            }
            val count = (packet and 0x7f) + 1
            if (count > total - written) return null
            if (packet and 0x80 != 0) {
                val color = readPixel() ?: return null
                repeat(count) { write(color) }
            } else {
                repeat(count) {
                    write(readPixel() ?: return null)
                }
            }
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun readTgaColor(data: ByteArray, offset: Int, bits: Int, alphaBits: Int): Int = when (bits) {
        16 -> {
            val value = u16(data, offset)
            val alpha = if (alphaBits == 0) 255 else if (value and 0x8000 != 0) 255 else 0
            argb(alpha, expand5(value shr 10), expand5(value shr 5), expand5(value))
        }
        24 -> argb(255, u8(data[offset + 2]), u8(data[offset + 1]), u8(data[offset]))
        32 -> argb(u8(data[offset + 3]), u8(data[offset + 2]), u8(data[offset + 1]), u8(data[offset]))
        else -> 0
    }

    private fun decodeDds(data: ByteArray): OpenTaikoDecodedImage? {
        if (!hasAscii(data, 0, "DDS ") || data.size < 128 || i32(data, 4) != 124) return null
        val height = i32(data, 12)
        val width = i32(data, 16)
        if (!safeDimensions(width, height)) return null
        if (i32(data, 76) != 32) return null
        val pixelFlags = i32(data, 80)
        val fourCc = ascii4(data, 84)
        val bits = u32(data, 88).toInt()
        val redMask = u32(data, 92)
        val greenMask = u32(data, 96)
        val blueMask = u32(data, 100)
        val alphaMask = u32(data, 104)
        var dataOffset = 128
        val layout = when {
            fourCc == "DXT1" -> DdsLayout.Bc1
            fourCc == "DXT3" -> DdsLayout.Bc2
            fourCc == "DXT5" -> DdsLayout.Bc3
            fourCc == "DX10" -> {
                if (!canRead(data, dataOffset, 20)) return null
                val dxgi = u32(data, dataOffset).toInt()
                dataOffset += 20
                when (dxgi) {
                    28 -> DdsLayout.Rgba8
                    87 -> DdsLayout.Bgra8
                    71, 72 -> DdsLayout.Bc1
                    74, 75 -> DdsLayout.Bc2
                    77, 78 -> DdsLayout.Bc3
                    85 -> DdsLayout.Rgb565
                    86 -> DdsLayout.Rgba5551
                    else -> return null
                }
            }
            pixelFlags and 0x40 != 0 -> DdsLayout.Uncompressed
            else -> return null
        }
        return when (layout) {
            DdsLayout.Bc1 -> decodeDdsBc(data, dataOffset, width, height, 8, BcMode.Bc1)
            DdsLayout.Bc2 -> decodeDdsBc(data, dataOffset, width, height, 16, BcMode.Bc2)
            DdsLayout.Bc3 -> decodeDdsBc(data, dataOffset, width, height, 16, BcMode.Bc3)
            DdsLayout.Rgb565 -> decodeDdsPacked(data, dataOffset, width, height, 16, 0xF800, 0x07E0, 0x001F, 0)
            DdsLayout.Rgba5551 -> decodeDdsPacked(data, dataOffset, width, height, 16, 0x7C00, 0x03E0, 0x001F, 0x8000)
            DdsLayout.Rgba8 -> decodeDdsPacked(data, dataOffset, width, height, 32, 0x000000FF, 0x0000FF00, 0x00FF0000, 0xFF000000)
            DdsLayout.Bgra8 -> decodeDdsPacked(data, dataOffset, width, height, 32, 0x00FF0000, 0x0000FF00, 0x000000FF, 0xFF000000)
            DdsLayout.Uncompressed -> decodeDdsPacked(
                data, dataOffset, width, height, bits, redMask, greenMask, blueMask, alphaMask
            )
        }
    }

    private fun decodeDdsPacked(
        data: ByteArray,
        dataOffset: Int,
        width: Int,
        height: Int,
        bits: Int,
        redMask: Long,
        greenMask: Long,
        blueMask: Long,
        alphaMask: Long
    ): OpenTaikoDecodedImage? {
        if (bits !in setOf(16, 24, 32)) return null
        val bytesPerPixel = bits / 8
        val minimumPitch = ((width.toLong() * bits + 7L) / 8L).toInt()
        val headerPitch = u32(data, 20).toLong()
        val pitch = if (headerPitch in minimumPitch.toLong()..Int.MAX_VALUE.toLong()) headerPitch.toInt() else minimumPitch
        val required = dataOffset.toLong() + pitch.toLong() * height
        if (required > data.size) return null
        val pixels = IntArray(width * height)
        for (y in 0 until height) {
            val row = dataOffset + y * pitch
            for (x in 0 until width) {
                val offset = row + x * bytesPerPixel
                if (!canRead(data, offset, bytesPerPixel)) return null
                val raw = when (bits) {
                    16 -> u16(data, offset).toLong()
                    24 -> (u8(data[offset]).toLong() or
                        (u8(data[offset + 1]).toLong() shl 8) or
                        (u8(data[offset + 2]).toLong() shl 16))
                    else -> u32(data, offset)
                }
                val red = component(raw, redMask, if (bits == 24 && redMask == 0L) 16 else -1, data, offset, 2)
                val green = component(raw, greenMask, if (bits == 24 && greenMask == 0L) 8 else -1, data, offset, 1)
                val blue = component(raw, blueMask, if (bits == 24 && blueMask == 0L) 0 else -1, data, offset, 0)
                val alpha = if (alphaMask == 0L) 255 else component(raw, alphaMask, -1, data, offset, 3)
                pixels[y * width + x] = argb(alpha, red, green, blue)
            }
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun component(raw: Long, mask: Long, fallbackShift: Int, data: ByteArray, offset: Int, channel: Int): Int {
        if (mask == 0L && fallbackShift >= 0) return u8(data[offset + fallbackShift])
        if (mask == 0L) return 0
        val shift = java.lang.Long.numberOfTrailingZeros(mask)
        val value = (raw and mask) ushr shift
        val maxValue = mask ushr shift
        return if (maxValue == 0L) 0 else ((value * 255L + maxValue / 2L) / maxValue).toInt().coerceIn(0, 255)
    }

    private fun decodeDdsBc(
        data: ByteArray,
        dataOffset: Int,
        width: Int,
        height: Int,
        blockBytes: Int,
        mode: BcMode
    ): OpenTaikoDecodedImage? {
        val blocksWide = (width + 3) / 4
        val blocksHigh = (height + 3) / 4
        val required = dataOffset.toLong() + blocksWide.toLong() * blocksHigh * blockBytes
        if (required > data.size) return null
        val pixels = IntArray(width * height)
        for (by in 0 until blocksHigh) {
            for (bx in 0 until blocksWide) {
                val offset = dataOffset + (by * blocksWide + bx) * blockBytes
                val palette = bcPalette(data, offset + if (mode == BcMode.Bc1) 0 else if (mode == BcMode.Bc2) 8 else 8, forceFourColor = mode != BcMode.Bc1)
                val colorBitsOffset = offset + if (mode == BcMode.Bc1) 4 else 12
                val colorIndices = u32(data, colorBitsOffset)
                var alphaBits = 0L
                if (mode == BcMode.Bc2) {
                    for (i in 0 until 8) alphaBits = alphaBits or (u8(data[offset + i]).toLong() shl (i * 8))
                } else if (mode == BcMode.Bc3) {
                    for (i in 0 until 6) alphaBits = alphaBits or (u8(data[offset + 2 + i]).toLong() shl (i * 8))
                }
                val alphaPalette = if (mode == BcMode.Bc3) bcAlphaPalette(data, offset) else null
                for (py in 0 until 4) {
                    for (px in 0 until 4) {
                        val x = bx * 4 + px
                        val y = by * 4 + py
                        if (x >= width || y >= height) continue
                        val colorIndex = ((colorIndices ushr (2 * (py * 4 + px))) and 3L).toInt()
                        val alpha = when (mode) {
                            BcMode.Bc1 -> (palette[colorIndex] ushr 24) and 0xff
                            BcMode.Bc2 -> ((alphaBits ushr (4 * (py * 4 + px))) and 0x0fL).toInt() * 17
                            BcMode.Bc3 -> alphaPalette!![((alphaBits ushr (3 * (py * 4 + px))) and 7L).toInt()]
                        }
                        pixels[y * width + x] = (palette[colorIndex] and 0x00ffffff) or (alpha shl 24)
                    }
                }
            }
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun bcPalette(data: ByteArray, offset: Int, forceFourColor: Boolean): IntArray {
        val c0 = rgb565(u16(data, offset))
        val c1 = rgb565(u16(data, offset + 2))
        val c2: Int
        val c3: Int
        if (forceFourColor || u16(data, offset) > u16(data, offset + 2)) {
            c2 = mixRgb(c0, c1, 2, 1, 3)
            c3 = mixRgb(c0, c1, 1, 2, 3)
        } else {
            c2 = mixRgb(c0, c1, 1, 1, 2)
            c3 = 0
        }
        return intArrayOf(c0 or (0xff shl 24), c1 or (0xff shl 24), c2 or (0xff shl 24), c3)
    }

    private fun bcAlphaPalette(data: ByteArray, offset: Int): IntArray {
        val a0 = u8(data[offset])
        val a1 = u8(data[offset + 1])
        val result = IntArray(8)
        result[0] = a0
        result[1] = a1
        if (a0 > a1) {
            for (i in 1..6) result[i + 1] = ((7 - i) * a0 + i * a1 + 3) / 7
        } else {
            for (i in 1..4) result[i + 1] = ((5 - i) * a0 + i * a1 + 2) / 5
            result[6] = 0
            result[7] = 255
        }
        return result
    }

    private fun decodePpm(data: ByteArray): OpenTaikoDecodedImage? {
        val scanner = TokenScanner(data)
        val magic = scanner.next() ?: return null
        val grayscale = magic == "P2" || magic == "P5"
        val binary = magic == "P4" || magic == "P5" || magic == "P6"
        if (magic !in setOf("P1", "P2", "P3", "P4", "P5", "P6")) return null
        val width = scanner.nextInt() ?: return null
        val height = scanner.nextInt() ?: return null
        if (!safeDimensions(width, height)) return null
        val maxValue = if (magic in setOf("P1", "P4")) 1 else scanner.nextInt() ?: return null
        if (maxValue !in 1..65535) return null
        val pixels = IntArray(width * height)
        if (!binary || magic == "P1" || magic == "P2" || magic == "P3") {
            for (i in pixels.indices) {
                val red = scanner.nextInt() ?: return null
                val green = if (grayscale) red else scanner.nextInt() ?: return null
                val blue = if (grayscale) red else scanner.nextInt() ?: return null
                pixels[i] = argb(255, scaleSample(red, maxValue), scaleSample(green, maxValue), scaleSample(blue, maxValue))
            }
            return OpenTaikoDecodedImage(width, height, pixels)
        }
        val start = scanner.binaryRasterStart() ?: return null
        val bytesPerSample = if (maxValue < 256) 1 else 2
        val rowBytes = if (magic == "P4") (width + 7) / 8 else width * (if (grayscale) 1 else 3) * bytesPerSample
        if (start.toLong() + rowBytes.toLong() * height > data.size) return null
        var offset = start
        for (y in 0 until height) {
            for (x in 0 until width) {
                if (magic == "P4") {
                    val bit = (u8(data[offset + (x / 8)]) shr (7 - (x and 7))) and 1
                    pixels[y * width + x] = if (bit == 0) 0xffffffff.toInt() else 0xff000000.toInt()
                } else {
                    fun sample(): Int {
                        val value = if (bytesPerSample == 1) u8(data[offset++])
                        else ((u8(data[offset++]) shl 8) or u8(data[offset++]))
                        return scaleSample(value, maxValue)
                    }
                    val red = sample()
                    val green = if (grayscale) red else sample()
                    val blue = if (grayscale) red else sample()
                    pixels[y * width + x] = argb(255, red, green, blue)
                }
            }
            if (magic == "P4") offset += rowBytes
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun decodePfm(data: ByteArray): OpenTaikoDecodedImage? {
        val scanner = TokenScanner(data)
        val magic = scanner.next() ?: return null
        if (magic != "PF" && magic != "Pf") return null
        val channels = if (magic == "PF") 3 else 1
        val width = scanner.nextInt() ?: return null
        val height = scanner.nextInt() ?: return null
        if (!safeDimensions(width, height)) return null
        val scale = scanner.next()?.toFloatOrNull() ?: return null
        if (!scale.isFinite() || scale == 0f) return null
        val littleEndian = scale < 0f
        val start = scanner.binaryRasterStart() ?: return null
        val needed = width.toLong() * height * channels * 4L
        if (start.toLong() + needed > data.size) return null
        val pixels = IntArray(width * height)
        var offset = start
        for (sourceRow in 0 until height) {
            val destinationY = height - 1 - sourceRow
            for (x in 0 until width) {
                val red = pfmSample(data, offset, littleEndian, abs(scale)); offset += 4
                val green = if (channels == 3) pfmSample(data, offset, littleEndian, abs(scale)).also { offset += 4 } else red
                val blue = if (channels == 3) pfmSample(data, offset, littleEndian, abs(scale)).also { offset += 4 } else red
                pixels[destinationY * width + x] = argb(255, linearToSrgb(red), linearToSrgb(green), linearToSrgb(blue))
            }
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun pfmSample(data: ByteArray, offset: Int, littleEndian: Boolean, scale: Float): Float {
        val bits = if (littleEndian) {
            u8(data[offset]).toLong() or
                (u8(data[offset + 1]).toLong() shl 8) or
                (u8(data[offset + 2]).toLong() shl 16) or
                (u8(data[offset + 3]).toLong() shl 24)
        } else {
            (u8(data[offset]).toLong() shl 24) or
                (u8(data[offset + 1]).toLong() shl 16) or
                (u8(data[offset + 2]).toLong() shl 8) or
                u8(data[offset + 3]).toLong()
        }
        return Float.fromBits(bits.toInt()) * scale
    }

    private fun decodeDib(data: ByteArray): OpenTaikoDecodedImage? {
        val hasBmpFileHeader = hasAscii(data, 0, "BM")
        val headerOffset = if (hasBmpFileHeader) 14 else 0
        if (data.size < headerOffset + 12) return null
        val headerSize = i32(data, headerOffset)
        if (headerSize == 12) {
            val width = u16(data, headerOffset + 4)
            val height = u16(data, headerOffset + 6)
            val planes = u16(data, headerOffset + 8)
            val bits = u16(data, headerOffset + 10)
            if (planes != 1 || !safeDimensions(width, height) || bits !in setOf(1, 4, 8, 24)) return null
            val colors = if (bits <= 8) 1 shl bits else 0
            val dataOffset = if (hasBmpFileHeader) i32(data, 10) else headerOffset + 12 + colors * 3
            return decodeDibPixels(data, headerOffset, headerSize, dataOffset, width, height, false, bits, 0, 0L, 0L, 0L, 0L, colors, 3)
        }
        if (headerSize !in setOf(40, 52, 56, 108, 124) || data.size < headerOffset + headerSize) return null
        val width = i32(data, headerOffset + 4)
        val signedHeight = i32(data, headerOffset + 8)
        val height = abs(signedHeight)
        val planes = u16(data, headerOffset + 12)
        val bits = u16(data, headerOffset + 14)
        val compression = i32(data, headerOffset + 16)
        val colorsUsed = u32(data, headerOffset + 32).toInt()
        if (planes != 1 || width <= 0 || height <= 0 || !safeDimensions(width, height)) return null
        if (bits !in setOf(1, 4, 8, 16, 24, 32) || compression !in setOf(0, 3, 6)) return null
        if (compression != 0 && bits !in setOf(16, 32)) return null
        val paletteCount = if (bits <= 8) if (colorsUsed == 0) 1 shl bits else colorsUsed else 0
        val masks = when {
            bits == 16 && compression == 0 -> longArrayOf(0x7c00, 0x03e0, 0x001f, 0)
            bits == 32 && compression == 0 -> longArrayOf(0x00ff0000, 0x0000ff00, 0x000000ff, 0)
            bits in setOf(1, 4, 8, 24) && compression == 0 -> LongArray(4)
            headerSize >= 52 -> longArrayOf(
                u32(data, headerOffset + 40), u32(data, headerOffset + 44),
                u32(data, headerOffset + 48), if (headerSize >= 56) u32(data, headerOffset + 52) else 0
            )
            else -> {
                val maskOffset = headerOffset + headerSize
                val maskCount = if (compression == 6) 4 else 3
                if (!canRead(data, maskOffset, maskCount * 4)) return null
                LongArray(4) { index -> if (index < maskCount) u32(data, maskOffset + index * 4) else 0 }
            }
        }
        val paletteEntryBytes = 4
        val defaultDataOffset = headerOffset + headerSize +
            if (compression != 0 && bits in setOf(16, 32) && headerSize == 40) 12 + if (compression == 6) 4 else 0 else paletteCount * paletteEntryBytes
        val dataOffset = if (hasBmpFileHeader) i32(data, 10) else defaultDataOffset
        return decodeDibPixels(
            data, headerOffset, headerSize, dataOffset, width, height, signedHeight < 0, bits,
            compression, masks[0], masks[1], masks[2], masks[3], paletteCount, paletteEntryBytes
        )
    }

    private fun decodeDibPixels(
        data: ByteArray,
        headerOffset: Int,
        headerSize: Int,
        dataOffset: Int,
        width: Int,
        height: Int,
        topDown: Boolean,
        bits: Int,
        compression: Int,
        redMask: Long,
        greenMask: Long,
        blueMask: Long,
        alphaMask: Long,
        paletteCount: Int,
        paletteEntryBytes: Int
    ): OpenTaikoDecodedImage? {
        if (dataOffset < 0 || paletteCount < 0) return null
        val paletteStart = headerOffset + headerSize
        val palette = if (bits <= 8) {
            if (!canRead(data, paletteStart, paletteCount * paletteEntryBytes)) return null
            IntArray(paletteCount) { i ->
                val p = paletteStart + i * paletteEntryBytes
                if (paletteEntryBytes == 3) argb(255, u8(data[p + 2]), u8(data[p + 1]), u8(data[p]))
                else argb(255, u8(data[p + 2]), u8(data[p + 1]), u8(data[p]))
            }
        } else null
        val rowBytes = (((width.toLong() * bits + 31L) / 32L) * 4L)
        if (rowBytes > Int.MAX_VALUE || dataOffset.toLong() + rowBytes * height > data.size) return null
        if (compression !in setOf(0, 3, 6)) return null
        val pixels = IntArray(width * height)
        for (sourceY in 0 until height) {
            val row = dataOffset + sourceY * rowBytes.toInt()
            val destinationY = if (topDown) sourceY else height - 1 - sourceY
            for (x in 0 until width) {
                val color = when {
                    bits <= 8 -> {
                        val index = when (bits) {
                            1 -> (u8(data[row + x / 8]) shr (7 - (x and 7))) and 1
                            4 -> (u8(data[row + x / 2]) shr (if (x and 1 == 0) 4 else 0)) and 0x0f
                            else -> u8(data[row + x])
                        }
                        palette?.getOrNull(index) ?: return null
                    }
                    bits == 24 -> {
                        val p = row + x * 3
                        argb(255, u8(data[p + 2]), u8(data[p + 1]), u8(data[p]))
                    }
                    else -> {
                        val bytes = bits / 8
                        val p = row + x * bytes
                        val raw = if (bits == 16) u16(data, p).toLong() else u32(data, p)
                        val red = component(raw, redMask, -1, data, p, 0)
                        val green = component(raw, greenMask, -1, data, p, 1)
                        val blue = component(raw, blueMask, -1, data, p, 2)
                        val alpha = if (alphaMask == 0L) 255 else component(raw, alphaMask, -1, data, p, 3)
                        argb(alpha, red, green, blue)
                    }
                }
                pixels[destinationY * width + x] = color
            }
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun decodeHdr(data: ByteArray): OpenTaikoDecodedImage? {
        var offset = 0
        val first = readAsciiLine(data, offset) ?: return null
        offset = first.nextOffset
        if (!first.text.startsWith("#?RADIANCE") && !first.text.startsWith("#?RGBE")) return null
        var blank = false
        while (offset <= data.size) {
            val line = readAsciiLine(data, offset) ?: return null
            offset = line.nextOffset
            if (line.text.isEmpty()) {
                blank = true
                break
            }
        }
        if (!blank) return null
        val resolution = readAsciiLine(data, offset) ?: return null
        offset = resolution.nextOffset
        val parts = resolution.text.trim().split(Regex("\\s+"))
        if (parts.size != 4 || parts[0].length != 2 || parts[2].length != 2) return null
        val height = parts[1].toIntOrNull() ?: return null
        val width = parts[3].toIntOrNull() ?: return null
        if (!safeDimensions(width, height)) return null
        val yPositive = parts[0][0] == '+'
        val xPositive = parts[2][0] == '+'
        val pixels = IntArray(width * height)
        var cursor = offset
        for (sourceY in 0 until height) {
            val channels = Array(4) { ByteArray(width) }
            if (width in 8..0x7fff && canRead(data, cursor, 4) &&
                u8(data[cursor]) == 2 && u8(data[cursor + 1]) == 2 &&
                u8(data[cursor + 2]) * 256 + u8(data[cursor + 3]) == width
            ) {
                cursor += 4
                for (channel in 0..3) {
                    var x = 0
                    while (x < width) {
                        if (!canRead(data, cursor, 1)) return null
                        val count = u8(data[cursor++])
                        if (count == 0) return null
                        if (count > 128) {
                            val run = count - 128
                            if (run > width - x || !canRead(data, cursor, 1)) return null
                            val value = data[cursor++]
                            repeat(run) { channels[channel][x++] = value }
                        } else {
                            if (count > width - x || !canRead(data, cursor, count)) return null
                            repeat(count) { channels[channel][x++] = data[cursor++] }
                        }
                    }
                }
            } else {
                var x = 0
                var previous = byteArrayOf(0, 0, 0, 0)
                var shift = 0
                while (x < width) {
                    if (!canRead(data, cursor, 4)) return null
                    val sample = ByteArray(4)
                    repeat(4) {
                        sample[it] = data[cursor]
                        cursor++
                    }
                    if (u8(sample[0]) == 1 && u8(sample[1]) == 1 && u8(sample[2]) == 1 && u8(sample[3]) < 128) {
                        if (x == 0) return null
                        val run = u8(sample[3]) shl shift
                        if (run <= 0 || run > width - x) return null
                        repeat(run) {
                            channels[0][x] = previous[0]
                            channels[1][x] = previous[1]
                            channels[2][x] = previous[2]
                            channels[3][x] = previous[3]
                            x++
                        }
                        shift += 8
                    } else {
                        channels[0][x] = sample[0]
                        channels[1][x] = sample[1]
                        channels[2][x] = sample[2]
                        channels[3][x] = sample[3]
                        previous = sample
                        x++
                        shift = 0
                    }
                }
            }
            val destinationY = if (yPositive) height - 1 - sourceY else sourceY
            for (sourceX in 0 until width) {
                val destinationX = if (xPositive) sourceX else width - 1 - sourceX
                val red = rgbeToSrgb(channels[0][sourceX], channels[3][sourceX])
                val green = rgbeToSrgb(channels[1][sourceX], channels[3][sourceX])
                val blue = rgbeToSrgb(channels[2][sourceX], channels[3][sourceX])
                pixels[destinationY * width + destinationX] = argb(255, red, green, blue)
            }
        }
        return OpenTaikoDecodedImage(width, height, pixels)
    }

    private fun rgbeToSrgb(value: Byte, exponent: Byte): Int {
        val e = u8(exponent)
        if (e == 0 || u8(value) == 0) return 0
        val linear = (u8(value) + 0.5) / 256.0 * 2.0.pow(e - 128)
        val srgb = if (linear <= 0.0031308) linear * 12.92 else 1.055 * linear.pow(1.0 / 2.4) - 0.055
        return (srgb * 255.0 + 0.5).toInt().coerceIn(0, 255)
    }

    private data class AsciiLine(val text: String, val nextOffset: Int)

    private fun readAsciiLine(data: ByteArray, start: Int): AsciiLine? {
        if (start > data.size) return null
        var end = start
        while (end < data.size && data[end] != '\n'.code.toByte() && data[end] != '\r'.code.toByte()) end++
        val text = String(data, start, end - start, StandardCharsets.US_ASCII)
        var next = end
        if (next < data.size && data[next] == '\r'.code.toByte()) next++
        if (next < data.size && data[next] == '\n'.code.toByte()) next++
        return AsciiLine(text, next)
    }

    private class TokenScanner(private val data: ByteArray) {
        var position = 0
            private set

        fun next(): String? {
            skipTextWhitespaceAndComments()
            if (position >= data.size) return null
            val start = position
            while (position < data.size && data[position] > 0x20 && data[position] != '#'.code.toByte()) position++
            return if (start == position) null else String(data, start, position - start, StandardCharsets.US_ASCII)
        }

        fun nextInt(): Int? = next()?.toIntOrNull()

        fun binaryRasterStart(): Int? {
            if (position >= data.size || data[position] <= 0x20) {
                if (position >= data.size) return null
                if (data[position] == '\r'.code.toByte()) position++
                if (position < data.size && data[position] == '\n'.code.toByte()) position++
                else position++
                return position
            }
            return null
        }

        private fun skipTextWhitespaceAndComments() {
            while (position < data.size) {
                if (data[position] <= 0x20) {
                    position++
                } else if (data[position] == '#'.code.toByte()) {
                    while (position < data.size && data[position] != '\n'.code.toByte()) position++
                } else {
                    break
                }
            }
        }
    }

    private enum class DdsLayout { Uncompressed, Bc1, Bc2, Bc3, Rgb565, Rgba5551, Rgba8, Bgra8 }
    private enum class BcMode { Bc1, Bc2, Bc3 }

    private fun safeDimensions(width: Int, height: Int): Boolean =
        width > 0 && height > 0 && width <= 8192 && height <= 8192 && width.toLong() * height <= 16L * 1024L * 1024L

    private fun canRead(data: ByteArray, offset: Int, length: Int): Boolean =
        offset >= 0 && length >= 0 && offset.toLong() + length <= data.size

    private fun hasAscii(data: ByteArray, offset: Int, value: String): Boolean =
        value.toByteArray(StandardCharsets.US_ASCII).let { bytes ->
            canRead(data, offset, bytes.size) && bytes.indices.all { data[offset + it] == bytes[it] }
        }

    private fun ascii4(data: ByteArray, offset: Int): String =
        String(data, offset, 4, StandardCharsets.US_ASCII)

    private fun u8(value: Byte): Int = value.toInt() and 0xff

    private fun u16(data: ByteArray, offset: Int): Int = u8(data[offset]) or (u8(data[offset + 1]) shl 8)

    private fun i32(data: ByteArray, offset: Int): Int =
        u8(data[offset]) or (u8(data[offset + 1]) shl 8) or (u8(data[offset + 2]) shl 16) or (u8(data[offset + 3]) shl 24)

    private fun u32(data: ByteArray, offset: Int): Long =
        u8(data[offset]).toLong() or (u8(data[offset + 1]).toLong() shl 8) or
            (u8(data[offset + 2]).toLong() shl 16) or (u8(data[offset + 3]).toLong() shl 24)

    private fun argb(alpha: Int, red: Int, green: Int, blue: Int): Int =
        (alpha.coerceIn(0, 255) shl 24) or (red.coerceIn(0, 255) shl 16) or
            (green.coerceIn(0, 255) shl 8) or blue.coerceIn(0, 255)

    private fun expand5(value: Int): Int {
        val v = value and 31
        return (v shl 3) or (v shr 2)
    }

    private fun rgb565(value: Int): Int = argb(255, ((value shr 11) and 31) * 255 / 31, ((value shr 5) and 63) * 255 / 63, (value and 31) * 255 / 31)

    private fun mixRgb(first: Int, second: Int, firstWeight: Int, secondWeight: Int, divisor: Int): Int {
        val r = (((first shr 16) and 0xff) * firstWeight + ((second shr 16) and 0xff) * secondWeight) / divisor
        val g = (((first shr 8) and 0xff) * firstWeight + ((second shr 8) and 0xff) * secondWeight) / divisor
        val b = ((first and 0xff) * firstWeight + (second and 0xff) * secondWeight) / divisor
        return argb(255, r, g, b)
    }

    private fun scaleSample(value: Int, maxValue: Int): Int = (value.coerceIn(0, maxValue) * 255L / maxValue).toInt()

    private fun linearToSrgb(value: Float): Int {
        val linear = value.coerceAtLeast(0f).toDouble()
        val srgb = if (linear <= 0.0031308) linear * 12.92 else 1.055 * linear.pow(1.0 / 2.4) - 0.055
        return (srgb * 255.0 + 0.5).toInt().coerceIn(0, 255)
    }
}
