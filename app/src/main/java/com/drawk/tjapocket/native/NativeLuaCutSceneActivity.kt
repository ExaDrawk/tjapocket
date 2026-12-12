package com.drawk.tjapocket.native

import android.view.KeyEvent
import java.io.File

/**
 * The intro or outro cutscene: the skin's `cutscene` ROActivity, which plays the chart's videos in order with their
 * audio and a pause popup (CStageCutScene.cs, `jni_lua_cutscene.rs`). The intro runs before the song loads
 * (OpenTaiko.cs:1078-1086), the outro after the results and before song select (OpenTaiko.cs:1030-1038).
 *
 * The activity finishes with RESULT_OK when the cutscene has finished, and also when there is nothing to show (no
 * entry in the chart, a skin without the activity, or a failed open): C# goes on in those cases too
 * (CStageCutScene.cs:38-39, 135-137). The caller therefore always continues after RESULT_OK.
 */
class NativeLuaCutSceneActivity : NativeLuaScreenActivity() {
    companion object {
        const val EXTRA_SKIN = "skinDir"
        const val EXTRA_LANGUAGE = "language"
        const val EXTRA_SAVE_DIR = "saveDir"
        const val EXTRA_CHART = "chart"
        const val EXTRA_AUTO_PLAY = "autoPlay"
        /** true for the outro after the results, false for the intro before the song loads. */
        const val EXTRA_OUTRO = "outro"
        private const val TAG = "TjaCutScene"
        private const val PAD_DECIDE = 6
        private const val PAD_CANCEL = 5
        private const val PAD_LEFT_CHANGE = 37
        private const val PAD_RIGHT_CHANGE = 38

        /** The skin has the `cutscene` ROActivity; without it CStageCutScene's UI is null and the cutscene is skipped. */
        fun skinHasCutScene(skinDir: String?): Boolean =
            !skinDir.isNullOrEmpty() && File(skinDir, "Modules/ROActivities/cutscene").isDirectory

        /** The skin can play a cutscene of this mode and the chart lists one, so the activity is worth opening. */
        fun available(skinDir: String?, chart: String?, outro: Boolean): Boolean =
            skinHasCutScene(skinDir) && !chart.isNullOrEmpty() && NativeBridge.nativeCutSceneHasCandidates(chart, outro)
    }

    override val logTag: String get() = TAG

    /** The cutscene plays a video: no settings gear over it. */
    override val showsSettingsChrome: Boolean get() = false

    /** A cutscene that cannot open is skipped, and the game goes on (see the class comment). */
    override val failureResultCode: Int get() = RESULT_OK

    override fun intentError(): String? =
        if (intent.getStringExtra(EXTRA_SKIN).isNullOrEmpty()) "the cutscene was opened without a skin folder" else null

    override fun openScreen(): Long {
        val skin = intent.getStringExtra(EXTRA_SKIN).orEmpty()
        val language = intent.getStringExtra(EXTRA_LANGUAGE) ?: "ja"
        val saveDir = intent.getStringExtra(EXTRA_SAVE_DIR).orEmpty()
        val chart = intent.getStringExtra(EXTRA_CHART).orEmpty()
        val autoPlay = intent.getBooleanExtra(EXTRA_AUTO_PLAY, false)
        return if (intent.getBooleanExtra(EXTRA_OUTRO, false)) {
            NativeBridge.nativeCutSceneOutro(skin, language, saveDir, chart, autoPlay)
        } else {
            NativeBridge.nativeCutSceneIntro(skin, language, saveDir, chart, autoPlay)
        }
    }

    override fun openError(): String = NativeBridge.nativeCutSceneLastError()

    override fun renderScreen(screen: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int =
        NativeBridge.nativeCutSceneRender(screen, pixels, width, height, nowMs)

    override fun gpuAttach(screen: Long, surface: android.view.Surface, width: Int, height: Int): Boolean =
        NativeBridge.nativeLuaGpuAttach(screen, surface, width, height)

    override fun gpuResize(screen: Long, width: Int, height: Int) =
        NativeBridge.nativeLuaGpuResize(screen, width, height)

    override fun gpuRender(screen: Long, nowMs: Double): Int = NativeBridge.nativeLuaGpuRender(screen, nowMs)

    override fun gpuDetach(screen: Long) = NativeBridge.nativeLuaGpuDetach(screen)

    override fun padScreen(screen: Long, pad: Int, down: Boolean) = NativeBridge.nativeCutScenePad(screen, pad, down)

    override fun audioFillScreen(screen: Long, block: ShortArray) = NativeBridge.nativeCutSceneAudioFill(screen, block)

    override fun destroyScreen(screen: Long) = NativeBridge.nativeCutSceneDestroy(screen)

    /** The cutscene reported finished (its last video and the fade are over). */
    override fun onScreenExit(code: Int) {
        reportNotices()
        finishWith(RESULT_OK)
    }

    override fun debugNotices(screen: Long) = reportNotices()

    private fun reportNotices() {
        if (handle == 0L) return
        val notices = NativeBridge.nativeCutSceneNotices(handle)
        if (notices.isNotEmpty()) android.util.Log.w(TAG, "notices: $notices")
    }

    /** The keys the skin's NavInput reads. Esc or Back opens the pause popup (C# CStageCutScene: Esc and F1). */
    @android.annotation.SuppressLint("GestureBackNavigation")
    override fun padForKey(keyCode: Int): Int? = NativePlayerPreferences.keyKind(this, keyCode)?.let(::luaPadForDrumKind) ?: when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> PAD_LEFT_CHANGE
        KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> PAD_RIGHT_CHANGE
        KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> PAD_DECIDE
        KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> PAD_CANCEL
        else -> null
    }
}
