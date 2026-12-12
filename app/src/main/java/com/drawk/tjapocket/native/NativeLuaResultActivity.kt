package com.drawk.tjapocket.native

import android.view.KeyEvent

/**
 * The result hosted by the Lua runtime (`results_dan` or `results_regular`, `lua_result.rs` / `jni_lua_result.rs`). The
 * game takes a snapshot of the finished play and this activity draws it, on the screen [NativeLuaScreenActivity] shares
 * with the dan list. Keys and drum touches go to the skin as pads: the faces decide (skip, or go on), the rims and the
 * arrows swap the verdict and the details (CStageResult.cs:934-989). When the player leaves, the activity finishes with
 * RESULT_OK and the game returns to select; when the Lua result cannot run here it finishes with RESULT_CANCELED and
 * the game keeps its Rust result.
 */
class NativeLuaResultActivity : NativeLuaScreenActivity() {
    companion object {
        const val EXTRA_SKIN = "skinDir"
        const val EXTRA_LANGUAGE = "language"
        const val EXTRA_AUTO_PLAY = "autoPlay"
        const val EXTRA_SNAPSHOT = "snapshot"
        private const val TAG = "TjaLuaResult"
        private const val PAD_DECIDE = 6
        private const val PAD_LEFT_CHANGE = 37
        private const val PAD_RIGHT_CHANGE = 38
    }

    override val logTag: String get() = TAG

    override fun intentError(): String? {
        val skin = intent.getStringExtra(EXTRA_SKIN)
        return if (skin.isNullOrEmpty() || intent.getLongExtra(EXTRA_SNAPSHOT, 0L) == 0L) {
            "the result was opened without a skin folder or a snapshot"
        } else {
            null
        }
    }

    override fun openScreen(): Long {
        val skin = intent.getStringExtra(EXTRA_SKIN).orEmpty()
        val language = intent.getStringExtra(EXTRA_LANGUAGE) ?: "ja"
        val autoPlay = intent.getBooleanExtra(EXTRA_AUTO_PLAY, false)
        return NativeBridge.nativeLuaResultOpen(skin, language, autoPlay, intent.getLongExtra(EXTRA_SNAPSHOT, 0L))
    }

    override fun openError(): String = NativeBridge.nativeLuaResultLastError()

    override fun renderScreen(screen: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int =
        NativeBridge.nativeLuaResultRender(screen, pixels, width, height, nowMs)

    override fun gpuAttach(screen: Long, surface: android.view.Surface, width: Int, height: Int): Boolean =
        NativeBridge.nativeLuaGpuAttach(screen, surface, width, height)

    override fun gpuResize(screen: Long, width: Int, height: Int) =
        NativeBridge.nativeLuaGpuResize(screen, width, height)

    override fun gpuRender(screen: Long, nowMs: Double): Int = NativeBridge.nativeLuaGpuRender(screen, nowMs)

    override fun gpuDetach(screen: Long) = NativeBridge.nativeLuaGpuDetach(screen)

    override fun padScreen(screen: Long, pad: Int, down: Boolean) = NativeBridge.nativeLuaResultPad(screen, pad, down)

    override fun audioFillScreen(screen: Long, block: ShortArray) = NativeBridge.nativeLuaResultAudioFill(screen, block)

    override fun destroyScreen(screen: Long) = NativeBridge.nativeLuaResultDestroy(screen)

    /** The result asked to close: the player left it. */
    override fun onScreenExit(code: Int) {
        reportNotices()
        finishWith(RESULT_OK)
    }

    override fun debugNotices(screen: Long) = reportNotices()

    /** Logs the Lua errors and notices (a cut-off by the per-call limit among them), like the dan list's. */
    private fun reportNotices() {
        if (handle == 0L) return
        val notices = NativeBridge.nativeLuaResultNotices(handle)
        if (notices.isNotEmpty()) android.util.Log.w(TAG, "notices: $notices")
    }

    /** The keys the skin's NavInput reads: the drum keys, the arrows and Enter (Back is the system's). */
    override fun padForKey(keyCode: Int): Int? = NativePlayerPreferences.keyKind(this, keyCode)?.let(::luaPadForDrumKind) ?: when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> PAD_LEFT_CHANGE
        KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> PAD_RIGHT_CHANGE
        KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> PAD_DECIDE
        else -> null
    }
}
