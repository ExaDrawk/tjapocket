package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import java.io.File

/**
 * Decodes the gameplay skin's bitmaps into [SkinBitmapCache] ahead of the play, so
 * NativeGameActivity finds them already decoded. Mirrors the options the game screen uses:
 * `inScaled=false` with ARGB_8888 for game graphics, `inScaled=false` for ending sources.
 *
 * Called when the select opens (game graphics only: the course is not chosen yet) and again
 * when the difficulty is confirmed (adds the ending sprites of the chosen course). Jobs run
 * one at a time on a background-priority thread; a request that arrives while one runs is
 * kept and runs next instead of being dropped. Best effort: the cache keeps the most recently
 * decoded files under its budget, so a large skin simply evicts its oldest files.
 */
internal object SkinBitmapPrefetch {
    private data class Job(val skinDir: String, val courseIndex: Int?)

    private val lock = Any()
    private var running = false
    private var pending: Job? = null

    /** Select entry: decode Graphics/5_Game only (the course is not decided yet). */
    fun startGame(skinDir: String) = enqueue(Job(skinDir, null))

    /** Difficulty confirmed: the game graphics (already cached) plus the ending of [courseIndex]. */
    fun start(skinDir: String, courseIndex: Int) = enqueue(Job(skinDir, courseIndex))

    private fun enqueue(job: Job) {
        synchronized(lock) {
            if (running) {
                pending = job
                return
            }
            running = true
        }
        val thread = Thread({ drain(job) }, "skin-bitmap-prefetch")
        thread.isDaemon = true
        thread.start()
    }

    private fun drain(first: Job) {
        android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND)
        var job: Job? = first
        while (job != null) {
            decodeJob(job)
            android.util.Log.i(
                "TjaSkinPrefetch",
                "bitmap done skin=${job.skinDir.substringAfterLast('/')} course=${job.courseIndex}",
            )
            job = synchronized(lock) {
                val next = pending
                pending = null
                if (next == null) running = false
                next
            }
        }
    }

    private fun decodeJob(job: Job) {
        val gameOptions = BitmapFactory.Options().apply {
            inScaled = false
            inPreferredConfig = Bitmap.Config.ARGB_8888
        }
        decodeTree(File(job.skinDir, "Graphics/5_Game"), gameOptions)
        val course = job.courseIndex ?: return
        val endingOptions = BitmapFactory.Options().apply { inScaled = false }
        NativeBridge.nativeEndingSpritePaths(job.skinDir, course).orEmpty().forEach { path ->
            decode(path, endingOptions)
        }
    }

    private fun decodeTree(directory: File, options: BitmapFactory.Options) {
        val files = directory.listFiles() ?: return
        for (file in files) {
            if (file.isDirectory) decodeTree(file, options)
            else if (file.isFile && file.name.substringAfterLast('.', "").lowercase() in IMAGE_EXTENSIONS) {
                decode(file.path, options)
            }
        }
    }

    private fun decode(path: String, options: BitmapFactory.Options) {
        val resolved = NativeBridge.nativeLocalizedAssetPath(path)
        val key = SkinBitmapCache.key(resolved, options.inScaled, options.inPreferredConfig?.name)
        if (SkinBitmapCache.get(key) != null) return
        val decoded = runCatching { BitmapFactory.decodeFile(resolved, options) }.getOrNull() ?: return
        SkinBitmapCache.put(key, decoded)
    }

    private val IMAGE_EXTENSIONS = setOf("png", "bmp", "jpg", "jpeg")
}
