package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.view.View
import android.widget.ImageView
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

/** Bounded LRU cache. The eldest entry is evicted while the total size exceeds [maxBytes]. */
internal class BoundedCache<K, V>(private val maxBytes: Int, private val sizeOf: (K, V) -> Int) {
    private val entries = LinkedHashMap<K, V>(16, 0.75f, true)
    private var totalBytes = 0

    @Synchronized
    fun get(key: K): V? = entries[key]

    /** Stores [value]; returns the evicted entries (eldest first) so the caller can release them. */
    @Synchronized
    fun put(key: K, value: V): List<V> {
        val replaced = entries.put(key, value)
        if (replaced != null) totalBytes -= sizeOf(key, replaced)
        totalBytes += sizeOf(key, value)
        val evicted = ArrayList<V>()
        val iterator = entries.entries.iterator()
        while (totalBytes > maxBytes && iterator.hasNext()) {
            val eldest = iterator.next()
            if (eldest.key == key) continue
            iterator.remove()
            totalBytes -= sizeOf(eldest.key, eldest.value)
            evicted += eldest.value
        }
        return evicted
    }

    @Synchronized
    fun clear(): List<V> {
        val values = entries.values.toList()
        entries.clear()
        totalBytes = 0
        return values
    }

    @Synchronized
    fun sizeBytes(): Int = totalBytes
}

/**
 * Loads one character pack's standing picture (Render.png) as a downsampled thumbnail.
 * Decoding runs off the UI thread with bounds-first sampling, the cache is capped,
 * and [close] releases every bitmap when the picker is dismissed.
 */
internal class NativeCharacterThumbnail(private val maxBytes: Int = MAX_BYTES) {
    private val cache = BoundedCache<String, Bitmap>(maxBytes) { _, value -> value.byteCount }
    private val executor = Executors.newSingleThreadExecutor { job ->
        Thread(job, "TjaCharaThumb").apply { isDaemon = true }
    }
    private val views = HashMap<String, ImageView>()
    private val requested = HashSet<String>()
    @Volatile private var closed = false

    fun load(view: ImageView, file: File, reqWidth: Int, reqHeight: Int) {
        if (closed) return
        val requireWidth = reqWidth.coerceAtLeast(1)
        val requireHeight = reqHeight.coerceAtLeast(1)
        val key = cacheKey(file, requireWidth, requireHeight)
        view.tag = key
        views[key] = view
        cache.get(key)?.let { view.setImageBitmap(it); return }
        if (!requested.add(key)) return
        try {
            executor.execute {
                val bitmap = runCatching { decode(file, requireWidth, requireHeight) }.getOrNull()
                if (bitmap == null) return@execute
                if (closed) {
                    bitmap.recycle()
                    return@execute
                }
                // Evicted bitmaps are not recycled here: their rows stay in the hierarchy
                // and may still display them. close() clears every view before recycling.
                cache.put(key, bitmap)
                view.post {
                    if (!closed && view.tag == key && !bitmap.isRecycled) view.setImageBitmap(bitmap)
                }
            }
        } catch (_: RejectedExecutionException) {
            // The picker was dismissed while this load was being queued.
        }
    }

    fun close() {
        closed = true
        executor.shutdownNow()
        views.values.forEach { it.tag = null; it.setImageDrawable(null) }
        views.clear()
        cache.clear().forEach { it.recycle() }
    }

    private fun decode(file: File, reqWidth: Int, reqHeight: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val options = BitmapFactory.Options().apply {
            inSampleSize = sampleSize(bounds.outWidth, bounds.outHeight, reqWidth, reqHeight)
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        return BitmapFactory.decodeFile(file.path, options)
    }

    companion object {
        const val MAX_BYTES = 8 * 1024 * 1024

        /**
         * The largest power-of-two sample that keeps the decoded size bounded: sampling
         * stops only when halving again would bring both dimensions below the request,
         * so each decoded dimension stays under twice the requested size. A very wide
         * or very tall picture is still downsampled (never decoded at full size), and
         * the fitCenter display only ever needs the smaller, limiting dimension.
         */
        fun sampleSize(width: Int, height: Int, reqWidth: Int, reqHeight: Int): Int {
            require(width > 0 && height > 0) { "source size must be positive" }
            require(reqWidth > 0 && reqHeight > 0) { "requested size must be positive" }
            var sample = 1
            while (width / (sample * 2) >= reqWidth || height / (sample * 2) >= reqHeight) sample *= 2
            return sample
        }

        /** The pack's standing picture, or null when the pack has none (the row then shows the placeholder). */
        fun renderImage(directory: File): File? {
            val exact = File(directory, "Render.png")
            if (exact.isFile) return exact
            return directory.listFiles()?.firstOrNull {
                it.isFile && it.name.equals("Render.png", ignoreCase = true)
            }
        }

        fun cacheKey(file: File, reqWidth: Int, reqHeight: Int): String =
            "${file.canonicalPath}|${file.length()}|${file.lastModified()}|${reqWidth}x$reqHeight"
    }
}
