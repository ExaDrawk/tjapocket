package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.util.Log
import android.view.KeyEvent
import com.drawk.tjapocket.BuildConfig
import java.io.File

/**
 * Which path the dan entry opens: the dan list run by the skin's Lua `dan_select` (the default, M3) or
 * the hand-written list (`NativeSelectActivity` dan mode). The intent extra [EXTRA] wins over the
 * preference, which wins over [DEFAULT]; both accept [LUA] or [HAND] only.
 */
internal object DanSelectBackend {
    const val LUA = "lua"
    const val HAND = "hand"
    const val DEFAULT = LUA
    const val EXTRA = "danBackend"
    private const val PREFERENCES = "tjapocket.dan"
    private const val KEY = "backend"

    /** The backend asked for: the intent extra, then the preference, then [DEFAULT]. */
    fun requested(context: Context, intent: Intent?): String {
        val extra = intent?.getStringExtra(EXTRA)
        if (extra == LUA || extra == HAND) return extra
        val stored = context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE).getString(KEY, null)
        return if (stored == LUA || stored == HAND) stored else DEFAULT
    }

    /**
     * The Lua dan list needs the skin's own `Modules/Stages/dan_select` stage, plus the OpenTaiko
     * `Global/Modules` and `Lang` folders that sit beside the `System` folder holding the skin.
     * Without them the hand-written list is shown instead: a 0.5.3-format skin has no dan_select
     * Lua (OpenTaiko 0.5.3 runs CStage段位選択), and Global/Modules alone would open an empty screen.
     */
    fun luaReady(skinDir: String?): Boolean {
        val skin = skinDir?.takeIf { it.isNotEmpty() }?.let(::File) ?: return false
        if (!File(skin, "Modules/Stages/dan_select").isDirectory) return false
        val root = luaInstallRoot(skinDir) ?: return false
        return File(root, "Global/Modules").isDirectory && File(root, "Lang").isDirectory
    }
}

/**
 * The folder that contains `System` (the skin's ancestor named `System`, then its parent): the install
 * root holding `Global` and `Lang`, as the Rust `global_for_skin` finds it.
 */
internal fun luaInstallRoot(skinDir: String?): File? {
    var folder: File? = skinDir?.takeIf { it.isNotEmpty() }?.let { File(it) }
    while (folder != null && folder.name != "System") folder = folder.parentFile
    return folder?.parentFile
}

/**
 * The dan list hosted by the Lua runtime (the shared screen of [NativeLuaScreenActivity]). The Rust side
 * (`lua_dan.rs`, `jni_lua_dan.rs`) loads the skin and activates `dan_select`. Keys go to the skin as pads; when the stage
 * exits to play, the chosen chart starts in [NativeGameActivity] (course 5), as the hand list does.
 */
class NativeLuaDanActivity : NativeLuaScreenActivity() {
    companion object {
        const val EXTRA_SKIN = "skinDir"
        const val EXTRA_SONG_ROOT = "songRoot"
        const val EXTRA_LANGUAGE = "language"
        const val EXTRA_AUTO_PLAY = "autoPlay"
        private const val TAG = "TjaLuaDan"
        private const val PAD_DECIDE = 6
        private const val PAD_CANCEL = 5
        private const val PAD_LEFT_CHANGE = 37
        private const val PAD_RIGHT_CHANGE = 38
        /** The result when the Lua list cannot run here: the select screen then shows the hand-written list. */
        const val RESULT_FALLBACK = Activity.RESULT_FIRST_USER + 1
        private const val COURSE_DAN = 5
    }

    override val logTag: String get() = TAG
    override val failureResultCode: Int get() = RESULT_FALLBACK

    override fun intentError(): String? =
        if (intent.getStringExtra(EXTRA_SKIN).isNullOrEmpty()) "the dan list was opened without a skin folder" else null

    override fun openScreen(): Long {
        val skin = intent.getStringExtra(EXTRA_SKIN).orEmpty()
        val songRoot = intent.getStringExtra(EXTRA_SONG_ROOT).orEmpty()
        val language = intent.getStringExtra(EXTRA_LANGUAGE) ?: "ja"
        val autoPlay = intent.getBooleanExtra(EXTRA_AUTO_PLAY, false)
        return NativeBridge.nativeLuaDanOpen(skin, songRoot, language, autoPlay)
    }

    override fun openError(): String = NativeBridge.nativeLuaDanLastError()

    override fun renderScreen(screen: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int =
        NativeBridge.nativeLuaDanRender(screen, pixels, width, height, nowMs)

    override fun gpuAttach(screen: Long, surface: android.view.Surface, width: Int, height: Int): Boolean =
        NativeBridge.nativeLuaGpuAttach(screen, surface, width, height)

    override fun gpuResize(screen: Long, width: Int, height: Int) =
        NativeBridge.nativeLuaGpuResize(screen, width, height)

    override fun gpuRender(screen: Long, nowMs: Double): Int = NativeBridge.nativeLuaGpuRender(screen, nowMs)

    override fun gpuDetach(screen: Long) = NativeBridge.nativeLuaGpuDetach(screen)

    override fun padScreen(screen: Long, pad: Int, down: Boolean) = NativeBridge.nativeLuaDanPad(screen, pad, down)

    override fun audioFillScreen(screen: Long, block: ShortArray) = NativeBridge.nativeLuaDanAudioFill(screen, block)

    override fun destroyScreen(screen: Long) = NativeBridge.nativeLuaDanDestroy(screen)

    /** 1 the chosen chart plays, 2 the list is left, 3 the screen could not start. */
    override fun onScreenExit(code: Int) {
        when (code) {
            1 -> play()
            2 -> leave()
            // A skin without its dan_select stage: log the reason once, tell the player briefly,
            // and let the select show its fallback list.
            3 -> {
                android.widget.Toast.makeText(this, "段位画面を開けませんでした。段位一覧に戻ります", android.widget.Toast.LENGTH_LONG).show()
                fail(NativeBridge.nativeLuaDanLastError().ifEmpty { "the dan list could not start" })
            }
            else -> fail("the dan list handle is gone")
        }
    }

    /** The keys the skin's NavInput reads: the drum keys, the arrows, Enter and Escape/Back. */
    @android.annotation.SuppressLint("GestureBackNavigation")
    override fun padForKey(keyCode: Int): Int? = NativePlayerPreferences.keyKind(this, keyCode)?.let(::luaPadForDrumKind) ?: when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> PAD_LEFT_CHANGE
        KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> PAD_RIGHT_CHANGE
        KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> PAD_DECIDE
        KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> PAD_CANCEL
        else -> null
    }

    override fun debugFrameProfile(screen: Long): String = NativeBridge.nativeLuaDanProfile(screen)

    override fun debugNotices(screen: Long) {
        Log.i(TAG, "notices_check ${NativeBridge.nativeLuaDanDiag(screen)}")
    }

    override fun debugAudioReport(screen: Long): String = NativeBridge.nativeLuaDanAudioReport(screen)

    private fun play() {
        if (finished) return
        val chart = NativeBridge.nativeLuaDanPlayPath(handle)
        val audio = NativeBridge.nativeLuaDanPlayAudio(handle)
        reportNotices()
        if (chart.isEmpty()) {
            fail("the dan list asked to play without a chosen chart")
            return
        }
        if (BuildConfig.DEBUG) Log.i(TAG, "play chart=$chart audio=${audio.ifEmpty { "none" }}")
        val next = Intent(this, NativeGameActivity::class.java).apply {
            putExtra(NativeGameActivity.EXTRA_SKIN, intent.getStringExtra(EXTRA_SKIN))
            putExtra(NativeGameActivity.EXTRA_CHART, chart)
            putExtra(NativeGameActivity.EXTRA_COURSE, COURSE_DAN)
            putExtra("songRoot", intent.getStringExtra(EXTRA_SONG_ROOT))
            putExtra(NativeGameActivity.EXTRA_AUTO_PLAY, intent.getBooleanExtra(EXTRA_AUTO_PLAY, false))
            if (audio.isNotEmpty()) putExtra(NativeGameActivity.EXTRA_AUDIO, audio)
        }
        finished = true
        running = false
        NativeWindow.suppressActivityTransition(this)
        publishPresentFrameThen {
            startActivity(next)
            NativeWindow.finishWithoutTransition(this)
        }
    }

    private fun leave() {
        if (finished) return
        if (BuildConfig.DEBUG) Log.i(TAG, "leave")
        reportNotices()
        finishWith(RESULT_CANCELED)
    }

    private fun reportNotices() {
        if (handle == 0L) return
        val notices = NativeBridge.nativeLuaDanNotices(handle)
        if (notices.isNotEmpty()) Log.w(TAG, "notices: $notices")
    }
}
