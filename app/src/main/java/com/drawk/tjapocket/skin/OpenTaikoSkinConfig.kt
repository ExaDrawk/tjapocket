package com.drawk.tjapocket.skin

import java.io.File
import java.nio.ByteBuffer
import java.nio.charset.Charset
import java.nio.charset.CharsetDecoder
import java.nio.charset.CodingErrorAction
import java.util.Locale

data class SkinPoint(val x: Float, val y: Float)

data class SkinRect(val left: Float, val top: Float, val right: Float, val bottom: Float)

/**
 * The small part of OpenTaiko's INI contract needed by the Android renderer.
 * Includes are resolved relative to the file that declares them and values are
 * kept as text so image paths and future skin keys remain lossless.
 */
class OpenTaikoSkinConfig private constructor(
    val values: Map<String, String>,
    val includedFiles: List<File>
) {
    val name: String get() = value("Name", "OpenTaiko skin")
    val resolution: SkinPoint get() = point("Resolution", default = SkinPoint(1920f, 1080f))
    // CSkin.cs defaults; a skin may override these in GameConfig.ini.
    val notesSize: SkinPoint get() = point("Game_Notes_Size", default = SkinPoint(130f, 130f))
    val noteInterval: Int get() = integer("Game_Notes_Interval", 960)

    // The config is immutable after load, and the draw path queries it every
    // frame; memoize so lookups don't re-scan the INI and re-split strings.
    private val valueCache = HashMap<String, String>()
    private val numberCache = HashMap<String, List<Float>>()

    fun value(key: String, default: String = ""): String {
        val cacheKey = key.lowercase(Locale.ROOT)
        return valueCache.getOrPut(cacheKey) {
            values.entries.firstOrNull { it.key.equals(key, ignoreCase = true) }?.value ?: default
        }
    }

    fun integer(key: String, default: Int = 0, index: Int = 0): Int =
        numberList(key).getOrNull(index)?.toInt() ?: default

    fun decimal(key: String, default: Float = 0f, index: Int = 0): Float =
        numberList(key).getOrNull(index) ?: default

    /** Reads a two-player coordinate array such as Game_ScrollField_X. */
    fun point(key: String, player: Int = 0, default: SkinPoint = SkinPoint(0f, 0f)): SkinPoint {
        val numbers = numberList(key)
        if (numbers.isEmpty()) return default
        val pairStart = (player.coerceAtLeast(0) * 2).coerceAtMost(numbers.size - 2)
        return SkinPoint(numbers[pairStart], numbers.getOrElse(pairStart + 1) { default.y })
    }

    fun rectangle(key: String, default: SkinRect = SkinRect(0f, 0f, 0f, 0f)): SkinRect {
        val numbers = numberList(key)
        if (numbers.size < 4) return default
        return SkinRect(numbers[0], numbers[1], numbers[2], numbers[3])
    }

    /** OpenTaiko Rect values are x,y,width,height; return Canvas-style edges. */
    fun rectangleXYWH(key: String, default: SkinRect = SkinRect(0f, 0f, 0f, 0f)): SkinRect {
        val numbers = numberList(key)
        if (numbers.size < 4) return default
        return SkinRect(
            numbers[0],
            numbers[1],
            numbers[0] + numbers[2],
            numbers[1] + numbers[3]
        )
    }

    fun numberList(key: String): List<Float> =
        numberCache.getOrPut(key.lowercase(Locale.ROOT)) {
            value(key).split(',', ' ', '\t').mapNotNull { it.trim().toFloatOrNull() }
        }

    companion object {
        private const val MAX_CONFIG_BYTES = 2L * 1024L * 1024L
        private const val MAX_INCLUDE_DEPTH = 16

        fun load(fileOrDirectory: File): Result<OpenTaikoSkinConfig> = runCatching {
            val file = if (fileOrDirectory.isDirectory) {
                fileOrDirectory.listFiles()?.firstOrNull { it.isFile && it.name.equals("SkinConfig.ini", true) }
                    ?: throw IllegalArgumentException("SkinConfig.ini がありません")
            } else fileOrDirectory
            require(file.isFile) { "SkinConfig.ini がありません" }

            val root = file.parentFile?.canonicalFile ?: throw IllegalArgumentException("スキンの場所を特定できません")
            val values = LinkedHashMap<String, String>()
            val visited = LinkedHashSet<String>()
            val loadedFiles = ArrayList<File>()
            readIni(file.canonicalFile, root, values, visited, loadedFiles, 0)
            OpenTaikoSkinConfig(values.toMap(), loadedFiles.toList())
        }

        private fun readIni(
            file: File,
            root: File,
            values: MutableMap<String, String>,
            visited: MutableSet<String>,
            loadedFiles: MutableList<File>,
            depth: Int
        ) {
            require(depth <= MAX_INCLUDE_DEPTH) { "SkinConfig.ini の include が深すぎます" }
            val canonical = file.canonicalFile
            require(isInside(root, canonical)) { "スキン外の include は読めません" }
            if (!visited.add(canonical.path.lowercase(Locale.ROOT))) return
            require(canonical.isFile) { "include ファイルがありません: ${file.name}" }
            require(canonical.length() <= MAX_CONFIG_BYTES) { "設定ファイルが大きすぎます: ${file.name}" }
            loadedFiles += canonical

            val text = decode(canonical.readBytes())
            for (rawLine in text.lineSequence()) {
                val line = rawLine.trim()
                if (line.isEmpty() || line.startsWith(";") || line.startsWith("//")) continue
                if (line.startsWith("#include", ignoreCase = true)) {
                    val name = line.substring(8).trim().trim('"', '\'')
                    require(name.isNotEmpty()) { "空の include" }
                    readIni(File(canonical.parentFile, name), root, values, visited, loadedFiles, depth + 1)
                    continue
                }
                val separator = line.indexOf('=')
                if (separator <= 0) continue
                val key = line.substring(0, separator).trim()
                val value = line.substring(separator + 1).substringBefore(';').trim()
                if (key.isNotEmpty()) values[key] = value
            }
        }

        private fun isInside(root: File, file: File): Boolean {
            val rootPath = root.canonicalPath.trimEnd(File.separatorChar) + File.separator
            return file.canonicalPath == root.canonicalPath || file.canonicalPath.startsWith(rootPath)
        }

        private fun decode(bytes: ByteArray): String {
            if (bytes.size >= 3 && bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() && bytes[2] == 0xBF.toByte()) {
                return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
            }
            if (bytes.size >= 2 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) {
                return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
            }
            if (bytes.size >= 2 && bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()) {
                return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
            }
            val utf8 = runCatching {
                val decoder: CharsetDecoder = Charsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                decoder.decode(ByteBuffer.wrap(bytes)).toString()
            }.getOrNull()
            return utf8 ?: String(bytes, Charset.forName("windows-31j"))
        }
    }
}
