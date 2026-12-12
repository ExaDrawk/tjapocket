package com.drawk.tjapocket.native

import android.content.Context
import com.drawk.tjapocket.BuildConfig

/**
 * Warms the gameplay skin when the select opens: C# loads its skin textures at startup and keeps
 * them for the whole process (TextureLoader), so the first play finds them ready. Runs off the UI
 * thread at background priority so browsing the select stays smooth; the difficulty-confirmed
 * prefetch still adds the chart scene and the ending sprites of the chosen course.
 */
internal object GameplaySkinPrefetch {
    fun startAtSelect(context: Context, skinDir: String) {
        if (skinDir.isEmpty() || !SelloadTuning.enabled(context)) return
        SkinCachePolicy.configure(context)
        if (BuildConfig.DEBUG) {
            // The Rust prefetch only logs when the native debug log is on (it is turned on in the game).
            NativeBridge.nativeSetDebugLog(true)
            android.util.Log.i("TjaSkinPrefetch", "select start skin=${skinDir.substringAfterLast('/')}")
        }
        SkinBitmapPrefetch.startGame(skinDir)
        val notes = NativePlayerPreferences.notesPack(context)
        val judges = NativePlayerPreferences.judgesPack(context)
        val thread = Thread({
            android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_BACKGROUND)
            // Empty chart and audio: warm the skin itself; the chart scene and audio follow at decide.
            NativeBridge.nativePrefetchGameSkin(skinDir, "", "", notes, judges)
        }, "gameplay-skin-prefetch")
        thread.isDaemon = true
        thread.start()
    }
}
