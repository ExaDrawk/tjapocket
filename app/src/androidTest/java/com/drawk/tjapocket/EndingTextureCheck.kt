package com.drawk.tjapocket

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import com.drawk.tjapocket.native.EndingTexture
import com.drawk.tjapocket.native.NativeGameActivity
import com.drawk.tjapocket.native.trimEndingTexture

/** Exercise the production sprite renderer, including its original transform pivot. */
internal fun checkEndingTexturePixels(activity: NativeGameActivity): Int {
    val original = Bitmap.createBitmap(96, 80, Bitmap.Config.ARGB_8888)
    for (y in 25..48) for (x in 30..59) {
        original.setPixel(x, y, ((64 + (x + y) % 192) shl 24) or 0x00ff8030)
    }
    val trimmed = trimEndingTexture(original.copy(Bitmap.Config.ARGB_8888, true))
    check(trimmed.bitmap.width < original.width && trimmed.bitmap.height < original.height)
    val full = EndingTexture(original, Rect(0, 0, 96, 80), 96, 80)
    val field = activity.javaClass.getDeclaredField("endingTextures").apply { isAccessible = true }
    val saved = field.get(activity)
    val draw = activity.javaClass.declaredMethods.single { it.name == "drawHardwareSpriteCommand" }.apply { isAccessible = true }
    val a = Bitmap.createBitmap(256, 256, Bitmap.Config.ARGB_8888)
    val b = Bitmap.createBitmap(256, 256, Bitmap.Config.ARGB_8888)
    val pixelsA = IntArray(256 * 256)
    val pixelsB = IntArray(pixelsA.size)
    var cases = 0
    try {
        for (source in listOf(Rect(0, 0, 96, 80), Rect(40, 32, 80, 70), Rect(0, 0, 10, 10))) {
            for (scale in listOf(.5f, 1f, 2f)) for (rotation in listOf(0f, 37f)) for (flip in listOf(0f, 1f)) for (blend in listOf(0, 1, 2, 4)) {
                val command = floatArrayOf(1407f, 20f, 30f, source.left.toFloat(), source.top.toFloat(),
                    source.width().toFloat(), source.height().toFloat(), source.width() * scale, source.height() * scale,
                    1f, -1f, 0f, 0f, 0f, rotation, flip + (blend shl 1))
                fun render(texture: EndingTexture, output: Bitmap) {
                    output.eraseColor(0xff304050.toInt())
                    field.set(activity, arrayOf(texture))
                    check(draw.invoke(activity, Canvas(output), Paint(Paint.FILTER_BITMAP_FLAG), Rect(), RectF(), command, 0, 0f) == true)
                }
                render(full, a); render(trimmed, b)
                a.getPixels(pixelsA, 0, 256, 0, 0, 256, 256)
                b.getPixels(pixelsB, 0, 256, 0, 0, 256, 256)
                // Skia's shader and bitmap MULTIPLY paths can round a premultiplied
                // channel by one unit; compare in that space, never unpremultiplied RGB.
                fun premultipliedDifference(a: Int, b: Int): Int {
                    val aa = a ushr 24; val ba = b ushr 24
                    var difference = kotlin.math.abs(aa - ba)
                    for (shift in intArrayOf(0, 8, 16)) {
                        val ac = (((a ushr shift) and 255) * aa + 127) / 255
                        val bc = (((b ushr shift) and 255) * ba + 127) / 255
                        difference = maxOf(difference, kotlin.math.abs(ac - bc))
                    }
                    return difference
                }
                val equal = pixelsA.indices.all {
                    premultipliedDifference(pixelsA[it], pixelsB[it]) <= 1
                }
                check(equal) { "Trim changed pixels: source=$source scale=$scale rotation=$rotation flip=$flip blend=$blend" }
                cases++
            }
        }
        val empty = trimEndingTexture(Bitmap.createBitmap(96, 80, Bitmap.Config.ARGB_8888))
        check(empty.bitmap.width == 1 && empty.bitmap.height == 1)
        empty.bitmap.recycle()
    } finally {
        field.set(activity, saved)
        original.recycle(); trimmed.bitmap.recycle(); a.recycle(); b.recycle()
    }
    return cases
}
