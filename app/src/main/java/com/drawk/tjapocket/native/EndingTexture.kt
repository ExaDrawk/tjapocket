package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.os.Build

/** Original source coordinates survive trimming; Lua still sees the full image. */
internal class EndingTexture(val bitmap: Bitmap, val bounds: Rect, val width: Int, val height: Int) {
    private val matrix = Matrix()
    private val transparentShader = if (Build.VERSION.SDK_INT >= 31 &&
        (bitmap.width != width || bitmap.height != height)) {
        BitmapShader(bitmap, Shader.TileMode.DECAL, Shader.TileMode.DECAL)
    } else null

    val hasTransparentShader: Boolean get() = transparentShader != null

    /** MULTIPLY needs the original transparent footprint, in one raster operation. */
    fun drawMultiply(canvas: Canvas, paint: Paint, source: Rect, destination: RectF) {
        val scaleX = destination.width() / source.width()
        val scaleY = destination.height() / source.height()
        matrix.setScale(scaleX, scaleY)
        matrix.postTranslate(destination.left + (bounds.left - source.left) * scaleX,
            destination.top + (bounds.top - source.top) * scaleY)
        transparentShader!!.setLocalMatrix(matrix)
        val previous = paint.shader
        paint.shader = transparentShader
        canvas.drawRect(destination, paint)
        paint.shader = previous
    }
    fun clip(source: Rect, destination: RectF): Boolean {
        val left = maxOf(source.left, bounds.left)
        val top = maxOf(source.top, bounds.top)
        val right = minOf(source.right, bounds.right)
        val bottom = minOf(source.bottom, bounds.bottom)
        if (left >= right || top >= bottom) return false
        val scaleX = destination.width() / source.width()
        val scaleY = destination.height() / source.height()
        destination.set(
            destination.left + (left - source.left) * scaleX,
            destination.top + (top - source.top) * scaleY,
            destination.left + (right - source.left) * scaleX,
            destination.top + (bottom - source.top) * scaleY,
        )
        source.set(left - bounds.left, top - bounds.top, right - bounds.left, bottom - bounds.top)
        return true
    }
}

/** Loading only: remove zero-alpha borders without resampling any visible pixel. */
internal fun trimEndingTexture(original: Bitmap): EndingTexture {
    val width = original.width
    val height = original.height
    // DECAL preserves MULTIPLY's transparent footprint. Older APIs retain
    // original bitmaps and the same bounded GPU/CPU fallback as before.
    if (Build.VERSION.SDK_INT < 31) return EndingTexture(original, Rect(0, 0, width, height), width, height)
    var left = width
    var top = height
    var right = 0
    var bottom = 0
    if (original.hasAlpha()) {
        val row = IntArray(width)
        for (y in 0 until height) {
            original.getPixels(row, 0, width, 0, y, width, 1)
            for (x in 0 until width) if (row[x] ushr 24 != 0) {
                left = minOf(left, x)
                top = minOf(top, y)
                right = maxOf(right, x + 1)
                bottom = y + 1
            }
        }
    } else {
        left = 0; top = 0; right = width; bottom = height
    }
    // A transparent texel around the contents preserves bilinear edge sampling.
    val bounds = if (left < right) Rect(
        (left - 1).coerceAtLeast(0), (top - 1).coerceAtLeast(0),
        (right + 1).coerceAtMost(width), (bottom + 1).coerceAtMost(height),
    ) else Rect(0, 0, 1, 1)
    val bitmap = Bitmap.createBitmap(original, bounds.left, bounds.top, bounds.width(), bounds.height())
    if (bitmap !== original) SkinBitmapCache.recycleIfNotOwned(original)
    return EndingTexture(bitmap, bounds, width, height)
}
