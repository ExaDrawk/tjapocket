package com.drawk.tjapocket.native

import android.graphics.Bitmap
import java.io.File
import java.util.WeakHashMap

/**
 * Decoded skin bitmaps shared across screens. Each play used to decode the whole game skin again
 * (the select, game and result activities are separate activities), while OpenTaiko keeps its
 * textures loaded for the process lifetime (TextureLoader). Entries are keyed by the resolved file
 * and the decode options, and a changed file (mtime/size) is a new key, so a skin update is picked
 * up.
 *
 * The budget comes from [SkinCachePolicy] (device free memory, split with the Rust texture cache)
 * and the least recently used files are evicted first, so the retained bytes never exceed it,
 * however large a skin is.
 *
 * The cache owns its bitmaps: a screen must never recycle one ([owns]). Dropped entries are not
 * recycled either, because a screen may still hold the bitmap; the garbage collector frees them.
 */
internal object SkinBitmapCache {
    private const val DEFAULT_MAX_BYTES = 96L * 1024 * 1024

    private class Entry(val bitmap: Bitmap, val bytes: Long, var lastUsed: Long)

    private val entries = LinkedHashMap<String, Entry>(64, 0.75f, true)
    private var bytes = 0L
    private var tick = 0L
    private var maxBytes = DEFAULT_MAX_BYTES
    /** Every bitmap the cache handed out, so a screen can tell what it must not recycle. */
    private val cached = java.util.Collections.newSetFromMap(WeakHashMap<Bitmap, Boolean>())

    /** A key for [path] as it is on disk now, separate per decode option that changes the pixels. */
    fun key(path: String, scaled: Boolean, config: String?): String {
        val file = File(path)
        return "$path|${file.lastModified()}|${file.length()}|$scaled|$config"
    }

    @Synchronized
    fun configure(maxBytes: Long) {
        this.maxBytes = maxBytes.coerceAtLeast(1L)
        trim()
    }

    @Synchronized
    fun get(key: String): Bitmap? {
        val entry = entries[key] ?: return null
        entry.lastUsed = ++tick
        return entry.bitmap
    }

    @Synchronized
    fun put(key: String, bitmap: Bitmap) {
        if (entries.containsKey(key)) return
        val size = bitmap.allocationByteCount.toLong()
        if (size <= 0L || size > maxBytes) return
        entries[key] = Entry(bitmap, size, ++tick)
        bytes += size
        cached.add(bitmap)
        trim()
    }

    @Synchronized
    private fun trim() {
        while (bytes > maxBytes) {
            val oldest = entries.entries.minByOrNull { it.value.lastUsed } ?: break
            entries.remove(oldest.key)
            bytes -= oldest.value.bytes
        }
    }

    /** True while a screen still holds a bitmap the cache handed out: it must not be recycled. */
    @Synchronized
    fun owns(bitmap: Bitmap): Boolean = cached.contains(bitmap)

    /** Frees [bitmap] unless the shared cache still owns it (it is reused by the next screen). */
    fun recycleIfNotOwned(bitmap: Bitmap) {
        if (!owns(bitmap)) runCatching { bitmap.recycle() }
    }

    @Synchronized
    fun clear() {
        entries.clear()
        bytes = 0L
    }
}
