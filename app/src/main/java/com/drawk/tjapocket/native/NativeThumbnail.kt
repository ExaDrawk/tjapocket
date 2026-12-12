package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.widget.ImageView
import java.io.File
import java.util.concurrent.Executors

/** Decodes bounded preview images off the UI thread and reuses them across recycled cards. */
internal object NativeThumbnail {
    private val cache = object : android.util.LruCache<String, Bitmap>(12 * 1024 * 1024) {
        override fun sizeOf(key: String, value: Bitmap) = value.byteCount
    }
    private val executor = Executors.newFixedThreadPool(2) { job ->
        Thread(job, "TjaThumbnail").apply { isDaemon = true }
    }

    fun clear(view: ImageView) {
        view.tag = null
        view.setImageDrawable(null)
    }

    fun load(view: ImageView, file: File, width: Int, height: Int) {
        val key = "${file.canonicalPath}|${file.length()}|${file.lastModified()}|${width}x$height"
        view.tag = key
        val cached = cache.get(key)
        if (cached != null) {
            view.setImageBitmap(cached)
            return
        }
        view.setImageDrawable(null)
        executor.execute {
            val bitmap = runCatching { decode(file, width, height) }.getOrNull() ?: return@execute
            cache.put(key, bitmap)
            view.post {
                if (view.tag == key) view.setImageBitmap(bitmap)
            }
        }
    }

    private fun decode(file: File, width: Int, height: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        var sample = 1
        while (bounds.outWidth / (sample * 2) >= width && bounds.outHeight / (sample * 2) >= height) sample *= 2
        val options = BitmapFactory.Options().apply {
            inSampleSize = sample
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        return BitmapFactory.decodeFile(file.path, options)
    }
}
