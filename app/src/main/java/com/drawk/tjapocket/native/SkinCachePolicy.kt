package com.drawk.tjapocket.native

import android.app.ActivityManager
import android.content.Context
import java.io.File

/**
 * One decoded-pixel budget shared by both skin caches: the Rust texture cache (Lua screens and
 * the lane overlay) and [SkinBitmapCache] (Android bitmaps for the game views). It follows the
 * device's free memory instead of a fixed number, and the total is split between the two caches
 * so their sum never exceeds it. C# keeps every loaded texture for the process lifetime
 * (TextureLoader); Android has to leave room for the rest of the app, hence the reserve and the
 * cap: a whole large 1920x1080 skin is hundreds of MB, and holding it twice killed other
 * apps (lowmemorykiller) on memory-constrained devices.
 *
 * The policy lives here only: the Rust side receives its share through
 * NativeBridge.nativeSetSkinCacheBudget and evicts least recently used files above it.
 */
internal object SkinCachePolicy {
    /** Room for the session, audio, in-use bitmaps and the rest of the process. */
    private const val RESERVE_BYTES = 512L * 1024 * 1024
    private const val MIN_BYTES = 64L * 1024 * 1024
    /** Ceiling for both caches together, not per cache. */
    private const val MAX_BYTES = 768L * 1024 * 1024
    /** Sixths of the total: the texture cache must fit one large skin whole. */
    private const val TEXTURE_SIXTHS = 5
    /** Divisor of the total for the GPU texture cache: it shares the bitmap cache's share. */
    private const val GPU_SHARE_DIVISOR = 24

    private var configured = false

    fun configure(context: Context) {
        if (configured) return
        synchronized(this) {
            if (configured) return
            val total = if (SelloadTuning.enabled(context)) budgetBytes(context) else 1L
            // The Rust texture cache must hold one large skin (a large 1920x1080 skin is about
            // 600 MB) so the select prefetch survives into the play; the bitmap cache only
            // warms the game views and takes the rest. The GPU texture cache shares the
            // bitmap cache's sixth: when the GPU draws the composition the bitmap views are
            // not used, and when they are (GPU unavailable) the GPU cache is empty.
            val texture = textureShare(total)
            val gpu = gpuBudgetOverride(context) ?: gpuShare(total)
            val bitmap = (total - texture - gpu).coerceAtLeast(1)
            SkinBitmapCache.configure(bitmap)
            runCatching { NativeBridge.nativeSetSkinCacheBudget(texture) }
            runCatching { NativeBridge.nativeSetGpuTextureBudget(gpu) }
            configured = true
        }
    }

    /** The Rust texture cache's share of the total; the bitmap cache gets the rest. */
    fun textureShare(total: Long): Long = (total * TEXTURE_SIXTHS / 6).coerceAtLeast(1)

    /** The GPU texture cache's share of the total (see [GPU_SHARE_DIVISOR]). */
    fun gpuShare(total: Long): Long = (total / GPU_SHARE_DIVISOR).coerceAtLeast(1)

    /**
     * Measurement override: `adb shell settings put global tjapocket_gpu_tex_mb <n>`
     * sets the GPU texture cache to n MiB (0 or unset keeps the policy's share).
     */
    private fun gpuBudgetOverride(context: Context): Long? =
        runCatching {
            android.provider.Settings.Global.getInt(context.contentResolver, "tjapocket_gpu_tex_mb", 0)
        }.getOrDefault(0).takeIf { it > 0 }?.toLong()?.times(1024 * 1024)

    fun budgetBytes(context: Context): Long {
        val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
        val info = ActivityManager.MemoryInfo()
        manager?.getMemoryInfo(info)
        val available = if (info.availMem > 0) info.availMem else MIN_BYTES + RESERVE_BYTES
        return (available - RESERVE_BYTES).coerceIn(MIN_BYTES, MAX_BYTES)
    }

    /** The skin a decoded file belongs to: the nearest ancestor holding a `SkinConfig.ini`. */
    fun skinRoot(path: String): String? {
        var current: File? = File(path).absoluteFile
        while (current != null) {
            if (File(current, "SkinConfig.ini").isFile) return current.path
            current = current.parentFile
        }
        return File(path).absoluteFile.parent
    }
}

/**
 * Debug switch for the measurement: `adb shell settings put global tjapocket_selload 0`
 * turns the skin prefetch and both skin caches off (default on). Used to record the
 * "before" side of the select→play comparison on the same build.
 */
internal object SelloadTuning {
    private const val SETTING = "tjapocket_selload"

    fun enabled(context: Context): Boolean = runCatching {
        android.provider.Settings.Global.getInt(context.contentResolver, SETTING, 1) != 0
    }.getOrDefault(true)
}
