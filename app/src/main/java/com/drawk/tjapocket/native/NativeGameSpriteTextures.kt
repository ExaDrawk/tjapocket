package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import com.drawk.tjapocket.BuildConfig
import java.io.File
import kotlin.math.roundToInt
import androidx.core.graphics.scale
import androidx.core.util.size

internal fun NativeGameActivity.gpuNoteTexturesAvailable(): Boolean =
        // Rust emits optional actors only when that skin supplies their assets.
        // Each submitted command still validates its bitmap and falls back to
        // raster rendering; unsupported sprites are never silently skipped.
        notesBitmap != null && barBitmap != null

internal fun NativeGameActivity.gpuBackgroundTexturesAvailable(): Boolean =
        backgroundSpriteBitmaps.isNotEmpty() && backgroundSpriteBitmaps.all { it != null }

internal fun NativeGameActivity.gameplaySpriteBitmap(slot: Int): Bitmap? = when (slot) {
        in 1407 until (1407 + endingTextures.size) -> endingTextures[slot - 1407].bitmap
        0 -> notesBitmap
        1 -> senoteBitmap
        2 -> senoteExtensionBitmap
        3 -> soulExplosionBitmap
        4 -> chipEffectBitmap
        5 -> gogoLaneBitmap
        in 1267..1269 -> laneFlashBitmaps.getOrNull(slot - 1267)
        1270, 1273 -> laneFrameBitmap
        in 1606..1615 -> compatibilityBitmaps.getOrNull(slot - 1606)
        in 1600..1605 -> branchBitmaps.getOrNull(slot - 1600)
        1271 -> laneMainBitmap
        1272 -> laneSubBitmap
        1274 -> gogoFireBitmap
        1275 -> gogoSplashBitmap
        1276 -> scoreRankPopupBitmap
        1277 -> gaugeSoulFireBitmap
        in 1278..1405 -> gaugeRainbowBitmaps.getOrNull(slot - 1278)
        1406 -> gaugeLineBitmap
        6 -> gaugeBaseBitmap
        7 -> gaugeFillBitmap
        8 -> gaugeClearBitmap
        9 -> gaugeSoulBitmap
        10 -> taikoDonFlashBitmap
        11 -> taikoKaFlashBitmap
        12 -> scoreBitmap
        13 -> scoreAddBitmap
        14 -> comboBitmap
        15 -> comboBigBitmap
        16 -> comboMidiumBitmap
        17 -> comboHugeBitmap
        18 -> comboTextBitmap
        19 -> comboGuide0Bitmap
        20 -> comboGuide1Bitmap
        21 -> comboGuide2Bitmap
        22 -> comboEffectBitmap
        23 -> judgePopupBitmap
        24 -> mineBitmap
        25 -> swapBitmap
        26 -> adlibBitmap
        27 -> kusudamaBitmap
        28 -> fuseRollBitmap
        29 -> barBitmap
        // CActFIFOStart curtain slots; keep them out of the LuaBackground
        // dynamic range (30..30+backgroundSpriteBitmaps.size).
        160 -> fifoFadeBitmap
        161 -> fifoBgBitmap
        162 -> fifoBgWaitBitmap
        163 -> fifoPlateBitmap
        164 -> fifoCharaBitmap
        165 -> hitExplosionBitmap
        166 -> hitExplosionBigBitmap
        167 -> panelLabelsBitmap
        228 -> taikoHudBitmap
        229 -> rollFrameBitmap
        230 -> balloonFrameBitmap
        231 -> rollNumberBitmap
        158 -> balloonPuchiBitmap
        in 232..237 -> balloonBreakingBitmaps.getOrNull(slot - 232)
        239 -> fireworksBitmap
        238 -> balloonRainbowBitmap
        in 240..623 -> balloonCharaBitmaps.getOrNull(slot - 240)
        624 -> fuseBalloonFrameBitmap
        625 -> fuseBalloonNumberBitmap
        626 -> kusudamaNumberBitmap
        in 627..1138 -> kusudamaCharaBitmaps.getOrNull(slot - 627)
        in 168..227 -> hitFaceBitmaps.getOrNull(slot - 168)
        in BACKGROUND_SPRITE_FIRST_SLOT until BACKGROUND_SPRITE_FIRST_SLOT + backgroundSpriteBitmaps.size ->
            backgroundSpriteBitmaps[slot - BACKGROUND_SPRITE_FIRST_SLOT]
        in KUSUDAMA_LUA_FIRST_SLOT until KUSUDAMA_LUA_FIRST_SLOT + backgroundSpriteBitmaps.size ->
            backgroundSpriteBitmaps[slot - KUSUDAMA_LUA_FIRST_SLOT]
        else -> null
    }

internal fun NativeGameActivity.spriteTintFilter(color: Int): PorterDuffColorFilter? {
        if (color == -1) return null
        spriteTintFilters[color]?.let { return it }
        return PorterDuffColorFilter(color, PorterDuff.Mode.MULTIPLY).also {
            if (spriteTintFilters.size < 256) spriteTintFilters.put(color, it)
        }
    }

internal fun NativeGameActivity.readOrNull(path: String?): ByteArray? =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }

internal fun NativeGameActivity.readAssetOrFile(path: String?, asset: String): ByteArray =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }
            ?: runCatching { assets.open(asset).use { it.readBytes() } }.getOrDefault(ByteArray(0))

internal fun NativeGameActivity.decodeSkinFile(path: String, options: BitmapFactory.Options? = null): Bitmap? {
        val resolved = NativeBridge.nativeLocalizedAssetPath(path)
        // Bounds probes and downsampled decodes are not the final pixels: keep them out of the cache.
        if (options?.inJustDecodeBounds == true || (options?.inSampleSize ?: 1) > 1) {
            return BitmapFactory.decodeFile(resolved, options)
        }
        val key = SkinBitmapCache.key(resolved, options?.inScaled ?: true, options?.inPreferredConfig?.name)
        SkinBitmapCache.get(key)?.let { return it }
        val decoded = BitmapFactory.decodeFile(resolved, options) ?: return null
        SkinBitmapCache.put(key, decoded)
        return decoded
    }

    /** Frees a skin bitmap unless the shared cache still owns it (it is reused by the next screen). */
internal fun NativeGameActivity.recycleSkinBitmap(bitmap: Bitmap) {
        if (!SkinBitmapCache.owns(bitmap)) runCatching { bitmap.recycle() }
    }

internal fun NativeGameActivity.loadSkinBitmap(skinDir: String, relativePath: String): Bitmap? =
        loadSkinBitmapPath(File(skinDir, relativePath).absolutePath)

internal fun NativeGameActivity.loadSkinBitmapPath(path: String): Bitmap? =
        runCatching {
            decodeSkinFile(
                path,
                BitmapFactory.Options().apply {
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                },
            )
        }.getOrNull()?.apply { prepareToDraw() }

internal fun NativeGameActivity.loadBackgroundSpriteBitmaps(
        skinDir: String,
        paths: Array<out String>,
        targetWidth: Int,
        targetHeight: Int,
        logicalWidth: Float,
        logicalHeight: Float,
    ): Array<Bitmap?> {
        backgroundSpriteSourceScaleX = FloatArray(0)
        backgroundSpriteSourceScaleY = FloatArray(0)
        if (paths.isEmpty() || paths.size > MAX_BACKGROUND_SPRITE_TEXTURES ||
            targetWidth <= 0 || targetHeight <= 0
        ) return emptyArray()
        val root = runCatching { File(skinDir).canonicalFile }.getOrNull() ?: return emptyArray()
        val rootPath = root.path.let {
            if (it.endsWith(File.separatorChar)) it else it + File.separator
        }
        val renderScale = minOf(
            1f,
            targetWidth / logicalWidth.coerceAtLeast(1f),
            targetHeight / logicalHeight.coerceAtLeast(1f),
        )
        val specs = ArrayList<BackgroundSpriteSpec>(paths.size)
        var predictedPixels = 0L
        for (relativePath in paths) {
            val file = runCatching { File(root, relativePath).canonicalFile }.getOrNull() ?: return emptyArray()
            if (!file.path.startsWith(rootPath)) return emptyArray()
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            decodeSkinFile(file.absolutePath, bounds)
            val width = bounds.outWidth
            val height = bounds.outHeight
            val sourcePixels = width.toLong() * height
            if (width <= 0 || height <= 0 || sourcePixels > MAX_BACKGROUND_SPRITE_SOURCE_PIXELS) {
                return emptyArray()
            }
            val outputScale = renderScale
            predictedPixels +=
                (width * outputScale).roundToInt().coerceAtLeast(1).toLong() *
                    (height * outputScale).roundToInt().coerceAtLeast(1)
            specs += BackgroundSpriteSpec(file, width, height, outputScale)
        }

        var budgetScale = minOf(
            1.0,
            kotlin.math.sqrt(MAX_BACKGROUND_SPRITE_PIXELS.toDouble() / predictedPixels.coerceAtLeast(1L)),
        ).toFloat()
        var outputPixels = 0L
        var attempt = 0
        while (attempt < 6) {
            outputPixels = specs.sumOf { spec ->
                (spec.width * spec.scale * budgetScale).roundToInt().coerceAtLeast(1).toLong() *
                    (spec.height * spec.scale * budgetScale).roundToInt().coerceAtLeast(1)
            }
            if (outputPixels <= MAX_BACKGROUND_SPRITE_PIXELS) break
            budgetScale *= kotlin.math.sqrt(
                MAX_BACKGROUND_SPRITE_PIXELS.toDouble() / outputPixels,
            ).toFloat() * 0.999f
            attempt++
        }
        outputPixels = specs.sumOf { spec ->
            (spec.width * spec.scale * budgetScale).roundToInt().coerceAtLeast(1).toLong() *
                (spec.height * spec.scale * budgetScale).roundToInt().coerceAtLeast(1)
        }
        if (outputPixels > MAX_BACKGROUND_SPRITE_PIXELS) return emptyArray()

        val result = ArrayList<Bitmap>(paths.size)
        val scaleX = FloatArray(paths.size)
        val scaleY = FloatArray(paths.size)
        var totalPixels = 0L
        for ((index, spec) in specs.withIndex()) {
            val bitmap = loadBackgroundSpriteBitmap(spec, budgetScale)
            if (bitmap == null) {
                result.forEach(Bitmap::recycle)
                return emptyArray()
            }
            totalPixels += bitmap.width.toLong() * bitmap.height
            if (totalPixels > MAX_BACKGROUND_SPRITE_PIXELS) {
                bitmap.recycle()
                result.forEach(Bitmap::recycle)
                return emptyArray()
            }
            scaleX[index] = bitmap.width.toFloat() / spec.width
            scaleY[index] = bitmap.height.toFloat() / spec.height
            result += bitmap
        }
        backgroundSpriteSourceScaleX = scaleX
        backgroundSpriteSourceScaleY = scaleY
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaBackgroundTextures",
                "loaded=${result.size} pixels=$totalPixels scale=${scaleX.minOrNull() ?: 1f}..${scaleX.maxOrNull() ?: 1f}",
            )
        }
        return result.toTypedArray()
    }

internal fun NativeGameActivity.loadBackgroundSpriteBitmap(spec: BackgroundSpriteSpec, budgetScale: Float): Bitmap? =
        runCatching {
            val outputScale = spec.scale * budgetScale
            val outputWidth = (spec.width * outputScale).roundToInt().coerceAtLeast(1)
            val outputHeight = (spec.height * outputScale).roundToInt().coerceAtLeast(1)
            var inSampleSize = 1
            while (
                (spec.width.toLong() + inSampleSize - 1) / inSampleSize > outputWidth * 2L ||
                (spec.height.toLong() + inSampleSize - 1) / inSampleSize > outputHeight * 2L
            ) {
                if (inSampleSize >= (1 shl 29)) return null
                inSampleSize *= 2
            }
            val decoded = decodeSkinFile(
                spec.file.absolutePath,
                BitmapFactory.Options().apply {
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                    this.inSampleSize = inSampleSize
                },
            ) ?: return null
            val scaled = if (decoded.width == outputWidth && decoded.height == outputHeight) {
                decoded
            } else {
                decoded.scale(outputWidth, outputHeight, true).also {
                    if (it !== decoded) recycleSkinBitmap(decoded)
                }
            }
            scaled.prepareToDraw()
            scaled
        }.getOrNull()

internal data class BackgroundSpriteSpec(
    val file: File,
    val width: Int,
    val height: Int,
    val scale: Float,
)
