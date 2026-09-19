package com.drawk.tjapocket.skin

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import android.graphics.Rect
import android.graphics.RectF
import java.io.Closeable
import java.io.File
import java.util.Locale

/**
 * Direct OpenTaiko skin reader.
 *
 * Files stay in their original format on disk. Android decodes the common
 * formats and the local decoder handles OpenTaiko's TGA, DDS, PPM, DIB, HDR
 * and PFM formats only when a frame needs them; no bundled or re-encoded copy
 * of an OpenTaiko asset is created by the app.
 */
class OpenTaikoSkin private constructor(
    val root: File,
    val graphicsRoot: File,
    val config: OpenTaikoSkinConfig
) : Closeable {
    private val files = HashMap<String, File>()
    private val bitmaps = HashMap<String, Bitmap>()
    // Dither stays off: it slows the software canvas and the hardware canvas ignores it.
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    // Dedicated paint for tinted draws so the shared one keeps no filter state.
    private val tintPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    // Draw-path scratch objects; the skin is only touched from the UI thread.
    private val scratchDestination = RectF()
    private val scratchSource = Rect()
    private var closed = false

    init {
        graphicsRoot.walkTopDown()
            .maxDepth(16)
            .filter { it.isFile }
            .forEach { file ->
                val relative = file.relativeTo(graphicsRoot).path.replace('\\', '/')
                files[normalize(relative)] = file
            }
    }

    val isLoaded: Boolean get() = !closed

    /** Resolves a sound file relative to the skin root (e.g. Sounds/Taiko/dong.ogg). */
    fun soundFile(relativePath: String): File? {
        if (relativePath.isEmpty()) return null
        val file = File(root, relativePath)
        if (!file.isFile) return null
        val length = file.length()
        return if (length in 1..MAX_SOUND_BYTES) file else null
    }

    fun has(relativePath: String): Boolean = files.containsKey(normalize(relativePath))

    /** Sub-directory names under a skin directory, sorted by name. */
    fun directoryNames(directory: String): List<String> =
        File(root, directory).listFiles()?.filter { it.isDirectory }?.map { it.name }?.sorted() ?: emptyList()

    /** Numbered combo voices under a skin directory, e.g. Sounds/Combo/50.ogg → 50.
     *  Mirrors OpenTaiko's character voice layout (Characters/<dir>/Sounds/Combo). */
    fun numberedSoundFiles(directory: String): List<Pair<Int, File>> {
        val dir = File(root, directory)
        if (!dir.isDirectory) return emptyList()
        return dir.listFiles()
            ?.mapNotNull { file ->
                val number = file.nameWithoutExtension.toIntOrNull()
                if (number != null && number > 0 && file.isFile && file.length() in 1..MAX_SOUND_BYTES) {
                    number to file
                } else null
            }
            ?.sortedBy { it.first }
            ?: emptyList()
    }

    fun resolve(vararg relativePaths: String): String? =
        relativePaths.asSequence().mapNotNull { request ->
            findFile(normalize(request))?.second?.relativeTo(graphicsRoot)?.path?.replace('\\', '/')
        }.firstOrNull()

    fun bitmap(relativePath: String): Bitmap? {
        if (closed) return null
        val requestedKey = normalize(relativePath)
        val (key, file) = findFile(requestedKey) ?: return null
        bitmaps[key]?.let { if (!it.isRecycled) return it }
        if (!isSafeImageFile(file)) return null

        if (OpenTaikoImageDecoder.supports(file.name)) {
            decodeCustom(file)?.let { decoded ->
                if (isSafeImageBounds(decoded.width, decoded.height) &&
                    decoded.allocationByteCount.toLong() <= MAX_BITMAP_BYTES
                ) {
                    bitmaps[key] = decoded
                    return decoded
                }
                if (!decoded.isRecycled) decoded.recycle()
            }
        }

        val bounds = BitmapFactory.Options().apply {
            inJustDecodeBounds = true
            inScaled = false
        }
        decodeSafely(file, bounds)
        if (!isSafeImageBounds(bounds.outWidth, bounds.outHeight) ||
            !isSupportedOpenTaikoImageMime(bounds.outMimeType) ||
            !isSafeImageFile(file)
        ) return null

        val options = BitmapFactory.Options().apply { inScaled = false }
        val decoded = decodeSafely(file, options) ?: return null
        if (!isSafeImageBounds(decoded.width, decoded.height) ||
            decoded.allocationByteCount.toLong() > MAX_BITMAP_BYTES
        ) {
            if (!decoded.isRecycled) decoded.recycle()
            return null
        }
        bitmaps[key] = decoded
        return decoded
    }

    /** Decode the selection-screen source assets before the first Canvas frame. */
    fun preloadSongSelect() {
        val paths = buildList {
            add(OpenTaikoAsset.SONG_BACKGROUND)
            add(OpenTaikoAsset.SONG_HEADER)
            add(OpenTaikoAsset.SONG_BAR)
            add(OpenTaikoAsset.SONG_BAR_OVERLAY)
            add(OpenTaikoAsset.SONG_BAR_SELECTED)
            add(OpenTaikoAsset.SONG_HIGH_SCORE)
            add(OpenTaikoAsset.SONG_BOARD_NUMBER)
            add(OpenTaikoAsset.SONG_FAVORITE)
            add(OpenTaikoAsset.SONG_SEARCH_WINDOW)
            add(OpenTaikoAsset.SONG_SEARCH_ARROW)
            add(OpenTaikoAsset.SONG_SEARCH_ARROW_GLOW)
            add(OpenTaikoAsset.SONG_DIFFICULTY_SYMBOL)
            add(OpenTaikoAsset.SONG_DIFFICULTY_SYMBOL_FALLBACK)
            add(OpenTaikoAsset.SONG_DIFFICULTY_BACK)
            add(OpenTaikoAsset.SONG_DIFFICULTY_BAR)
            add(OpenTaikoAsset.SONG_DIFFICULTY_NUMBER)
            add(OpenTaikoAsset.SONG_DIFFICULTY_STAR)
            add(OpenTaikoAsset.SONG_BRANCH_TEXT)
            for (genre in 0..8) add("${OpenTaikoAsset.SONG_BAR_GENRE_PREFIX}$genre.png")
        }
        paths.forEach { path -> runCatching { bitmap(path) } }
    }

    private fun decodeCustom(file: File): Bitmap? = try {
        val decoded = OpenTaikoImageDecoder.decode(file.readBytes(), file.name) ?: return null
        Bitmap.createBitmap(decoded.width, decoded.height, Bitmap.Config.ARGB_8888).also { bitmap ->
            bitmap.setPixels(decoded.pixels, 0, decoded.width, 0, 0, decoded.width, decoded.height)
        }
    } catch (_: Exception) {
        null
    } catch (_: OutOfMemoryError) {
        null
    }

    /** Resolve a requested image to the same path with a supported extension. */
    private fun findFile(key: String): Pair<String, File>? {
        files[key]?.let { return key to it }
        val dot = key.lastIndexOf('.')
        if (dot <= key.lastIndexOf('/')) return null
        if (key.substring(dot + 1) !in IMAGE_EXTENSIONS) return null
        val base = key.substring(0, dot)
        IMAGE_EXTENSIONS.asSequence()
            .map { "$base.$it" }
            .firstNotNullOfOrNull { candidate -> files[candidate]?.let { candidate to it } }
            ?.let { return it }
        return null
    }

    fun draw(
        canvas: Canvas,
        relativePath: String,
        destination: RectF,
        source: Rect? = null,
        alpha: Int = 255
    ): Boolean {
        val image = bitmap(relativePath) ?: return false
        paint.alpha = alpha.coerceIn(0, 255)
        canvas.drawBitmap(image, source, destination, paint)
        paint.alpha = 255
        return true
    }

    /** Draws the sprite multiplied by [tint], the way OpenTaiko recolors its
     *  grayscale genre bars with each song's genre color. */
    fun drawTinted(
        canvas: Canvas,
        relativePath: String,
        destination: RectF,
        tint: Int
    ): Boolean {
        val image = bitmap(relativePath) ?: return false
        tintPaint.colorFilter = PorterDuffColorFilter(tint, PorterDuff.Mode.MULTIPLY)
        canvas.drawBitmap(image, null, destination, tintPaint)
        return true
    }

    fun drawNative(canvas: Canvas, relativePath: String, left: Float, top: Float, alpha: Int = 255): Boolean {
        val image = bitmap(relativePath) ?: return false
        scratchDestination.set(left, top, left + image.width, top + image.height)
        return draw(canvas, relativePath, scratchDestination, alpha = alpha)
    }

    fun drawCell(
        canvas: Canvas,
        relativePath: String,
        column: Int,
        row: Int,
        cellWidth: Int,
        cellHeight: Int,
        destination: RectF,
        alpha: Int = 255
    ): Boolean {
        if (column < 0 || row < 0) return false
        scratchSource.set(
            column * cellWidth,
            row * cellHeight,
            (column + 1) * cellWidth,
            (row + 1) * cellHeight
        )
        val image = bitmap(relativePath) ?: return false
        if (scratchSource.right > image.width || scratchSource.bottom > image.height) return false
        return draw(canvas, relativePath, destination, scratchSource, alpha)
    }

    /** Decode the gameplay-screen assets before the first Canvas frame so no
     *  sprite decodes mid-song (a first-draw decode stalls the frame). */
    fun preloadGameplay() {
        val paths = buildList {
            add(OpenTaikoAsset.GAME_NOTES)
            add(OpenTaikoAsset.GAME_MINE)
            add(OpenTaikoAsset.GAME_SWAP)
            add(OpenTaikoAsset.GAME_SENOTES)
            add(OpenTaikoAsset.GAME_SENOTES_EXTENSION)
            add(OpenTaikoAsset.GAME_ADLIB)
            add(OpenTaikoAsset.GAME_KUSU)
            add(OpenTaikoAsset.GAME_FUSE_ROLL)
            add(OpenTaikoAsset.GAME_NOTES_ARM)
            add(OpenTaikoAsset.GAME_BALLOON_ROLL)
            add(OpenTaikoAsset.GAME_BALLOON_BALLOON)
            add(OpenTaikoAsset.GAME_BALLOON_NUMBER_ROLL)
            repeat(4) { add("${OpenTaikoAsset.GAME_BALLOON_BREAKING_PREFIX}$it.png") }
            add(OpenTaikoAsset.GAME_AUTO)
            add(OpenTaikoAsset.GAME_LANE_MAIN)
            add(OpenTaikoAsset.GAME_LANE_SUB)
            add(OpenTaikoAsset.GAME_LANE_GOGO)
            add(OpenTaikoAsset.GAME_LANE_NORMAL)
            add(OpenTaikoAsset.GAME_LANE_EXPERT)
            add(OpenTaikoAsset.GAME_LANE_MASTER)
            add(OpenTaikoAsset.GAME_LANE_RED)
            add(OpenTaikoAsset.GAME_LANE_BLUE)
            add(OpenTaikoAsset.GAME_LANE_YELLOW)
            add(OpenTaikoAsset.GAME_JUDGE)
            add(OpenTaikoAsset.GAME_JUDGE_METER)
            add(OpenTaikoAsset.GAME_CHIP_EFFECT)
            add(OpenTaikoAsset.GAME_BAR)
            add(OpenTaikoAsset.GAME_BAR_BRANCH)
            add(OpenTaikoAsset.TAIKO_BACKGROUND)
            add(OpenTaikoAsset.TAIKO_BASE)
            add(OpenTaikoAsset.TAIKO_DON)
            add(OpenTaikoAsset.TAIKO_KA)
            add(OpenTaikoAsset.TAIKO_SCORE)
            add(OpenTaikoAsset.TAIKO_COMBO)
            add(OpenTaikoAsset.TAIKO_COMBO_BIG)
            add(OpenTaikoAsset.TAIKO_COMBO_MIDIUM)
            add(OpenTaikoAsset.TAIKO_COMBO_HUGE)
            add(OpenTaikoAsset.TAIKO_COMBO_TEXT)
            add(OpenTaikoAsset.GAUGE_BASE)
            add(OpenTaikoAsset.GAUGE)
            add(OpenTaikoAsset.GAUGE_SOUL)
            add(OpenTaikoAsset.GAUGE_FIRE)
        }
        paths.forEach { path -> runCatching { bitmap(path) } }
    }

    override fun close() {
        if (closed) return
        closed = true
        bitmaps.values.forEach { if (!it.isRecycled) it.recycle() }
        bitmaps.clear()
    }

    companion object {
        private const val MAX_IMAGE_FILE_BYTES = 64L * 1024L * 1024L
        private const val MAX_IMAGE_DIMENSION = 8192
        private const val MAX_IMAGE_PIXELS = 16L * 1024L * 1024L
        private const val MAX_BITMAP_BYTES = 64L * 1024L * 1024L
        private const val MAX_SOUND_BYTES = 16L * 1024L * 1024L

        fun fromDirectory(directory: File): OpenTaikoSkin? {
            if (!directory.exists()) return null
            val configFile = findConfig(directory) ?: return null
            val graphics = findGraphics(directory, configFile) ?: return null
            if (!graphics.resolve("5_Game").isDirectory) return null
            val config = OpenTaikoSkinConfig.load(configFile).getOrNull() ?: return null
            return OpenTaikoSkin(directory.canonicalFile, graphics.canonicalFile, config)
        }

        private fun findConfig(root: File): File? {
            if (root.isFile && root.name.equals("SkinConfig.ini", true)) return root
            val direct = root.listFiles()?.firstOrNull { it.isFile && it.name.equals("SkinConfig.ini", true) }
            if (direct != null) return direct
            return root.walkTopDown().maxDepth(6).firstOrNull {
                it.isFile && it.name.equals("SkinConfig.ini", true)
            }
        }

        private fun findGraphics(root: File, config: File): File? {
            val configParent = config.parentFile
            val candidates = listOfNotNull(
                configParent?.resolve("Graphics"),
                configParent,
                root.resolve("Graphics"),
                root
            )
            candidates.firstOrNull { it.isDirectory && it.resolve("5_Game").isDirectory }?.let { return it }
            return root.walkTopDown().maxDepth(7).firstOrNull {
                it.isDirectory && it.name.equals("Graphics", true) && it.resolve("5_Game").isDirectory
            }
        }

        private fun normalize(path: String): String = path
            .replace('\\', '/')
            .trimStart('/')
            .lowercase(Locale.ROOT)

        private fun isSafeImageFile(file: File): Boolean =
            file.isFile && file.canRead() && file.length() in 1L..MAX_IMAGE_FILE_BYTES

        private fun decodeSafely(file: File, options: BitmapFactory.Options): Bitmap? = try {
            BitmapFactory.decodeFile(file.absolutePath, options)
        } catch (_: Exception) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }

        internal fun isSafeImageBounds(width: Int, height: Int): Boolean {
            if (width <= 0 || height <= 0) return false
            if (width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION) return false
            return width.toLong() * height.toLong() <= MAX_IMAGE_PIXELS
        }

        internal fun isSupportedOpenTaikoImageMime(mimeType: String?): Boolean =
            mimeType == null || mimeType.lowercase(Locale.ROOT) in SUPPORTED_IMAGE_MIME_TYPES

        internal fun isSupportedOpenTaikoImageExtension(fileName: String): Boolean =
            OpenTaikoImageDecoder.supports(fileName)

        private val SUPPORTED_IMAGE_MIME_TYPES = setOf(
            "image/png",
            "image/jpeg",
            "image/webp",
            "image/gif",
            "image/bmp",
            "image/x-ms-bmp",
            "image/vnd.wap.wbmp"
        )

        private val IMAGE_EXTENSIONS = listOf(
            "png", "jpg", "jpeg", "webp", "gif", "bmp", "wbmp", "tga", "dds", "ppm", "pfm", "hdr", "dib"
        )
    }
}

object OpenTaikoAsset {
    const val MENU_TITLE = "Menu_Title.png"
    const val MENU_HIGHLIGHT = "Menu_Highlight.png"
    const val GAME_NOTES = "5_Game/Notes.png"
    const val GAME_MINE = "5_Game/Mine.png"
    const val GAME_SWAP = "5_Game/Swap.png"
    const val GAME_SENOTES = "5_Game/SENotes.png"
    const val GAME_SENOTES_EXTENSION = "5_Game/SENotes_Extension.png"
    const val GAME_ADLIB = "5_Game/Adlib.png"
    const val GAME_KUSU = "5_Game/Kusu.png"
    const val GAME_FUSE_ROLL = "5_Game/FuseRoll.png"
    const val GAME_NOTES_ARM = "5_Game/Notes_Arm.png"
    const val GAME_BALLOON_ROLL = "5_Game/11_Balloon/Roll.png"
    const val GAME_BALLOON_BALLOON = "5_Game/11_Balloon/Balloon.png"
    const val GAME_BALLOON_NUMBER_ROLL = "5_Game/11_Balloon/Number_Roll.png"
    const val GAME_BALLOON_BREAKING_PREFIX = "5_Game/11_Balloon/Breaking_"
    const val GAME_AUTO = "5_Game/21_ModIcons/Auto.png"
    const val GAME_LANE_MAIN = "5_Game/12_Lane/Background_Main.png"
    const val GAME_LANE_SUB = "5_Game/12_Lane/Background_Sub.png"
    const val GAME_LANE_GOGO = "5_Game/12_Lane/Background_GoGo.png"
    const val GAME_LANE_NORMAL = "5_Game/12_Lane/Base_Normal.png"
    const val GAME_LANE_EXPERT = "5_Game/12_Lane/Base_Expert.png"
    const val GAME_LANE_MASTER = "5_Game/12_Lane/Base_Master.png"
    const val GAME_LANE_RED = "5_Game/12_Lane/Red.png"
    const val GAME_LANE_BLUE = "5_Game/12_Lane/Blue.png"
    const val GAME_LANE_YELLOW = "5_Game/12_Lane/Yellow.png"
    const val GAME_JUDGE = "5_Game/Judge.png"
    const val GENRE_TEMPLATE = "5_Game/13_GENRE/Template.png"
    const val GAME_JUDGE_METER = "5_Game/Judge_Meter.png"
    const val GAME_CHIP_EFFECT = "5_Game/ChipEffect.png"
    const val GAME_BAR = "5_Game/Bar.png"
    const val GAME_BAR_BRANCH = "5_Game/Bar_Branch.png"
    const val TAIKO_BACKGROUND = "5_Game/6_Taiko/1P_Background.png"
    const val TAIKO_BASE = "5_Game/6_Taiko/Base.png"
    const val TAIKO_DON = "5_Game/6_Taiko/Don.png"
    const val TAIKO_KA = "5_Game/6_Taiko/Ka.png"
    const val TAIKO_SCORE = "5_Game/6_Taiko/Score.png"
    const val TAIKO_COMBO = "5_Game/6_Taiko/Combo.png"
    const val TAIKO_COMBO_BIG = "5_Game/6_Taiko/Combo_Big.png"
    const val TAIKO_COMBO_MIDIUM = "5_Game/6_Taiko/Combo_Midium.png"
    const val TAIKO_COMBO_HUGE = "5_Game/6_Taiko/Combo_Huge.png"
    const val TAIKO_COMBO_TEXT = "5_Game/6_Taiko/Combo_Text.png"
    const val GAUGE_BASE = "5_Game/7_Gauge/1P_Base.png"
    const val GAUGE = "5_Game/7_Gauge/1P.png"
    const val GAUGE_SOUL = "5_Game/7_Gauge/Soul.png"
    const val GAUGE_FIRE = "5_Game/7_Gauge/Fire.png"
    const val SONG_BACKGROUND = "3_SongSelect/Background.png"
    const val SONG_HEADER = "3_SongSelect/Header.png"
    const val SONG_BAR = "3_SongSelect/Bar_Genre_Back.png"
    const val SONG_BAR_GENRE_PREFIX = "3_SongSelect/Bar_Genre/Bar_Genre_"
    const val SONG_BAR_OVERLAY = "3_SongSelect/Bar_Genre_Overlay.png"
    const val SONG_BAR_SELECTED = "3_SongSelect/Bar_Select.png"
    const val SONG_HIGH_SCORE = "3_SongSelect/High_Score.png"
    const val SONG_BOARD_NUMBER = "3_SongSelect/BoardNumber.png"
    const val SONG_FAVORITE = "3_SongSelect/Favorite.png"
    const val SONG_SEARCH_WINDOW = "3_SongSelect/Search/Search_Window.png"
    const val SONG_SEARCH_ARROW = "3_SongSelect/Search/Search_Arrow.png"
    const val SONG_SEARCH_ARROW_GLOW = "3_SongSelect/Search/Search_Arrow_Glow.png"
    const val SONG_DIFFICULTY_SYMBOL = "3_SongSelect/Difficulty_Cymbol.png"
    const val SONG_DIFFICULTY_SYMBOL_FALLBACK = "3_DaniSelect/Difficulty_Cymbol.png"
    const val SONG_DIFFICULTY = "3_SongSelect/Difficulty_Select/Difficulty_Select_Bar.png"
    const val SONG_DIFFICULTY_BAR = "3_SongSelect/Difficulty_Select/Difficulty_Bar.png"
    const val SONG_DIFFICULTY_BACK = "3_SongSelect/Difficulty_Select/Difficulty_Back/Difficulty_Back_0.png"
    const val SONG_DIFFICULTY_NUMBER = "3_SongSelect/Difficulty_Select/Difficulty_Number.png"
    const val SONG_DIFFICULTY_STAR = "3_SongSelect/Difficulty_Select/Difficulty_Star.png"
    const val SONG_BRANCH_TEXT = "3_SongSelect/Branch_Text.png"
    const val SONG_LEVEL_NUMBER = "3_SongSelect/Level_Number.png"
    const val RESULT_BACKGROUND = "6_Result/Background.png"
    const val RESULT_HEADER = "6_Result/Header.png"
    const val RESULT_PANEL = "6_Result/Panel.png"
    const val RESULT_DIFFICULTY_BAR = "6_Result/DifficultyBar.png"
    const val RESULT_GAUGE_BASE = "6_Result/Gauge_Base.png"
    const val RESULT_GAUGE_CLEAR_BASE = "6_Result/Gauge_Clear_Base.png"
    const val RESULT_GAUGE_CLEAR = "6_Result/Gauge_Clear.png"
    const val RESULT_GAUGE_KILLZONE = "6_Result/Gauge_Killzone.png"
    const val RESULT_GAUGE_FRAME = "6_Result/Gauge_Frame.png"
    const val RESULT_GAUGE = "6_Result/Gauge.png"
    const val RESULT_SOUL_FIRE = "6_Result/Result_Soul_Fire.png"
    const val RESULT_SOUL_TEXT = "6_Result/Soul_Text.png"
    const val RESULT_NUMBER = "6_Result/Number.png"
    const val RESULT_SCORE_NUMBER = "6_Result/Score_Number.png"
}
