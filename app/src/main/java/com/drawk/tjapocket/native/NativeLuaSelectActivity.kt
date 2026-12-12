package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Intent
import android.util.Log
import android.view.KeyEvent
import com.drawk.tjapocket.BuildConfig
import java.io.File
import androidx.core.content.edit

/**
 * Which path the song select opens: the skin's Lua `song_select_core` (the default) or the hand-written
 * list. The intent extra wins over the preference, which wins over [DEFAULT]; both accept [LUA] or [HAND].
 */
internal object SongSelectBackend {
    const val LUA = "lua"
    const val HAND = "hand"
    const val DEFAULT = LUA
    const val EXTRA = "songSelectBackend"
    private const val PREFERENCES = "tjapocket.select"
    private const val KEY = "backend"
    private const val IGNORE_UNLOCKABLES = "ignore-unlockables"

    private fun preferences(context: android.content.Context) =
        context.getSharedPreferences(PREFERENCES, android.content.Context.MODE_PRIVATE)

    fun requested(context: android.content.Context, intent: Intent?): String {
        val extra = intent?.getStringExtra(EXTRA)
        if (extra == LUA || extra == HAND) return extra
        val stored = preferences(context).getString(KEY, null)
        return if (stored == LUA || stored == HAND) stored else DEFAULT
    }

    /** The C# `IgnoreSongUnlockables` setting; its default is off (`CConfigIni.cs:834`). */
    fun ignoreUnlockables(context: android.content.Context): Boolean =
        preferences(context).getBoolean(IGNORE_UNLOCKABLES, false)

    fun saveIgnoreUnlockables(context: android.content.Context, enabled: Boolean) {
        preferences(context).edit { putBoolean(IGNORE_UNLOCKABLES, enabled) }
    }

    /**
     * The Lua select needs `song_select_core` in the skin, plus the OpenTaiko `Global/Modules` and `Lang`
     * folders beside `System`. Without them the hand-written list is shown.
     */
    fun luaReady(skinDir: String?): Boolean {
        if (skinDir.isNullOrEmpty()) return false
        val root = luaInstallRoot(skinDir) ?: return false
        if (!File(root, "Global/Modules").isDirectory || !File(root, "Lang").isDirectory) return false
        return File(skinDir, "Modules/Activities/song_select_core/Script.lua").isFile
    }
}

/** What a system Back does on a Lua screen. */
internal enum class LuaBackAction { CANCEL_PAD, FINISH }

/**
 * The Lua screens keep the skin in charge of Back: on the song select it is the screen's Cancel pad
 * (C# Escape/Back), so `song_select_core` returns "cancel" and the host opens the title instead of
 * dropping to the hand-written list. A screen that does not forward it lets the activity finish.
 */
internal fun luaBackAction(forwardCancel: Boolean): LuaBackAction =
    if (forwardCancel) LuaBackAction.CANCEL_PAD else LuaBackAction.FINISH

/**
 * The song select hosted by the Lua runtime (the shared screen of [NativeLuaScreenActivity]). The Rust
 * side (`lua_select.rs`, `jni_lua_screens.rs`) loads the skin and activates `song_select_core`; keys go to
 * the skin as pads (the same path as every Lua screen), and when the activity exits to play the chosen
 * chart starts in [NativeGameActivity] with the mounted course. Coming back from the play reopens the
 * select, so select -> play -> result -> select stays on the Lua path.
 *
 * The caller ([NativeSelectActivity]) keeps the hand-written list behind this screen; a cancel returns
 * to it, and a failed open reports [RESULT_FALLBACK] so the hand-written path runs instead.
 */
class NativeLuaSelectActivity : NativeLuaScreenActivity() {
    companion object {
        const val EXTRA_SKIN = "skinDir"
        const val EXTRA_SONG_ROOT = "songRoot"
        const val EXTRA_LANGUAGE = "language"
        const val EXTRA_AUTO_PLAY = "autoPlay"
        /** The C# `IgnoreSongUnlockables` setting (`DBSongUnlockables.cs:142`). */
        const val EXTRA_IGNORE_UNLOCKABLES = "ignoreUnlockables"
        /** A stage opened over the select right after it opens (the tower select: "tower_select"). */
        const val EXTRA_STAGE = "stage"
        /** The Transitions/ module of [EXTRA_STAGE]; empty uses the default. */
        const val EXTRA_STAGE_TRANSITION = "stageTransition"
        /** The app's score store (`<files>/save/scores.dat`): the Lua save and data APIs use its folder. */
        const val EXTRA_SAVE_PATH = "savePath"
        private const val TAG = "TjaLuaSelect"
        private const val PAD_DECIDE = 6
        private const val PAD_CANCEL = 5
        private const val PAD_LEFT_CHANGE = 37
        private const val PAD_RIGHT_CHANGE = 38
        /** The result when the Lua select cannot run here: the caller shows the hand-written list. */
        const val RESULT_FALLBACK = Activity.RESULT_FIRST_USER + 1
        /** The intro cutscene, started before the game with the chosen song (see [NativeLuaCutSceneActivity]). */
        private const val REQUEST_INTRO = 2
    }

    override val logTag: String get() = TAG
    override val failureResultCode: Int get() = RESULT_FALLBACK

    /** The play started a game: the next resume reopens the select instead of drawing the exited screen. */
    private var awaitingReturn = false

    /** The game to start once the intro cutscene is over. */
    private var pendingGame: Intent? = null

    override fun intentError(): String? =
        if (intent.getStringExtra(EXTRA_SKIN).isNullOrEmpty()) "the song select was opened without a skin folder" else null

    override fun openScreen(): Long {
        val screen = NativeBridge.nativeLuaSelectOpen(
            intent.getStringExtra(EXTRA_SKIN).orEmpty(),
            intent.getStringExtra(EXTRA_SONG_ROOT).orEmpty(),
            intent.getStringExtra(EXTRA_LANGUAGE) ?: "ja",
            intent.getBooleanExtra(EXTRA_AUTO_PLAY, false),
            intent.getBooleanExtra(EXTRA_IGNORE_UNLOCKABLES, false),
            intent.getStringExtra(EXTRA_SAVE_PATH).orEmpty(),
        )
        // The tower select (or another stage) opens over the select, as `Exit("stage", name)` does.
        val stage = intent.getStringExtra(EXTRA_STAGE)
        if (screen != 0L && !stage.isNullOrEmpty()) {
            val switched = NativeBridge.nativeLuaSelectSwitchStage(
                screen,
                stage,
                intent.getStringExtra(EXTRA_STAGE_TRANSITION).orEmpty(),
            )
            if (BuildConfig.DEBUG) Log.i(TAG, "stage=$stage switched=$switched")
        }
        return screen
    }

    override fun openError(): String = NativeBridge.nativeLuaSelectLastError()

    override fun renderScreen(screen: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int =
        if (awaitingReturn) 0
        else NativeBridge.nativeLuaSelectRender(screen, pixels, width, height, nowMs)

    override fun gpuAttach(screen: Long, surface: android.view.Surface, width: Int, height: Int): Boolean =
        NativeBridge.nativeLuaGpuAttach(screen, surface, width, height)

    override fun gpuResize(screen: Long, width: Int, height: Int) =
        NativeBridge.nativeLuaGpuResize(screen, width, height)

    override fun gpuRender(screen: Long, nowMs: Double): Int =
        if (awaitingReturn) 0 else NativeBridge.nativeLuaGpuRender(screen, nowMs)

    override fun gpuDetach(screen: Long) = NativeBridge.nativeLuaGpuDetach(screen)

    override fun padScreen(screen: Long, pad: Int, down: Boolean) = NativeBridge.nativeLuaSelectPad(screen, pad, down)

    override fun audioFillScreen(screen: Long, block: ShortArray) = NativeBridge.nativeLuaSelectAudioFill(screen, block)

    override fun destroyScreen(screen: Long) = NativeBridge.nativeLuaSelectDestroy(screen)

    /** 1 the chosen chart plays, 2 the select is left. */
    override fun onScreenExit(code: Int) {
        when (code) {
            1 -> play()
            2 -> leave()
            else -> fail("the song select handle is gone")
        }
    }

    /** System Back is the skin's Cancel pad (registered by the base screen). */
    override fun onSystemBackPressed() = pressCancel()

    override fun onResume() {
        super.onResume()
        // The intro cutscene has returned: the game starts now. The select is resumed only when the game returns.
        val game = pendingGame
        if (game != null) {
            pendingGame = null
            NativeWindow.suppressActivityTransition(this)
            publishPresentFrameThen { startActivity(game) }
            return
        }
        if (awaitingReturn) {
            awaitingReturn = false
            // The same World stays: C# keeps latestSongSelect and deactivates/activates the same stage
            // (OpenTaiko.cs:45, 1081, 1210-1211), so the list's cursor survives the play and result.
            if (handle != 0L) NativeBridge.nativeLuaSelectResume(handle)
            // The result faded out to black in the game activity; fade back in over the select.
            if (ResultReturnFade.take()) startBlackFadeIn(intent.getStringExtra(EXTRA_SKIN))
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

    override fun debugFrameProfile(screen: Long): String = NativeBridge.nativeLuaSelectProfile(screen)

    override fun debugNotices(screen: Long) {
        Log.i(TAG, "notices_check ${NativeBridge.nativeLuaSelectDiag(screen)}")
    }

    override fun debugAudioReport(screen: Long): String = NativeBridge.nativeLuaSelectAudioReport(screen)

    private fun play() {
        if (finished) return
        val chart = NativeBridge.nativeLuaSelectPlayPath(handle)
        val audio = NativeBridge.nativeLuaSelectPlayAudio(handle)
        val course = NativeBridge.nativeLuaSelectPlayCourse(handle)
        reportNotices()
        if (chart.isEmpty()) {
            fail("the select asked to play without a chosen chart")
            return
        }
        if (BuildConfig.DEBUG) Log.i(TAG, "play chart=$chart course=$course audio=${audio.ifEmpty { "none" }}")
        if (BuildConfig.DEBUG) Log.i("TjaStageBoundary", "selectDecided uptimeMs=${android.os.SystemClock.uptimeMillis()}")
        // Warm the gameplay skin while the select stage is still up; the session create reuses it.
        NativeBridge.nativePrefetchGameSkin(
            NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN)),
            chart,
            audio,
            NativePlayerPreferences.notesPack(this),
            NativePlayerPreferences.judgesPack(this),
        )
        val next = Intent(this, NativeGameActivity::class.java).apply {
            putExtra(NativeGameActivity.EXTRA_SKIN, intent.getStringExtra(EXTRA_SKIN))
            putExtra(NativeGameActivity.EXTRA_CHART, chart)
            putExtra(NativeGameActivity.EXTRA_COURSE, course)
            putExtra("songRoot", intent.getStringExtra(EXTRA_SONG_ROOT))
            putExtra(NativeGameActivity.EXTRA_AUTO_PLAY, intent.getBooleanExtra(EXTRA_AUTO_PLAY, false))
            if (audio.isNotEmpty()) putExtra(NativeGameActivity.EXTRA_AUDIO, audio)
        }
        awaitingReturn = true
        NativeWindow.suppressActivityTransition(this)
        // C# order (OpenTaiko.cs:1078-1086): the intro cutscene plays after the song is chosen, before it loads.
        val skin = intent.getStringExtra(EXTRA_SKIN)
        if (NativeLuaCutSceneActivity.available(skin, chart, outro = false)) {
            pendingGame = next
            startActivityForResult(cutSceneIntent(skin, chart), REQUEST_INTRO)
        } else {
            publishPresentFrameThen { startActivity(next) }
        }
    }

    private fun cutSceneIntent(skin: String?, chart: String): Intent =
        Intent(this, NativeLuaCutSceneActivity::class.java).apply {
            putExtra(NativeLuaCutSceneActivity.EXTRA_SKIN, skin)
            putExtra(NativeLuaCutSceneActivity.EXTRA_LANGUAGE, intent.getStringExtra(EXTRA_LANGUAGE) ?: "ja")
            putExtra(
                NativeLuaCutSceneActivity.EXTRA_SAVE_DIR,
                java.io.File(intent.getStringExtra(EXTRA_SAVE_PATH).orEmpty()).parentFile?.absolutePath.orEmpty(),
            )
            putExtra(NativeLuaCutSceneActivity.EXTRA_CHART, chart)
            putExtra(NativeLuaCutSceneActivity.EXTRA_AUTO_PLAY, intent.getBooleanExtra(EXTRA_AUTO_PLAY, false))
            putExtra(NativeLuaCutSceneActivity.EXTRA_OUTRO, false)
        }

    // Pre-33 fallback for the Back callback registered by the base screen.
    @Suppress("DEPRECATION")
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Deprecated("Legacy back fallback; the API 33+ callback is registered separately")
    override fun onBackPressed() {
        if (luaBackAction(forwardCancel = true) == LuaBackAction.CANCEL_PAD) pressCancel()
        else super.onBackPressed()
    }

    /** Back is the skin's Cancel pad, not a finish: `song_select_core` decides where it goes. */
    private fun pressCancel() {
        sendPad(PAD_CANCEL, true)
        sendPad(PAD_CANCEL, false)
    }

    private fun leave() {
        if (finished) return
        if (BuildConfig.DEBUG) Log.i(TAG, "leave")
        reportNotices()
        finishWith(RESULT_CANCELED)
    }

    private fun reportNotices() {
        if (handle == 0L) return
        val notices = NativeBridge.nativeLuaSelectNotices(handle)
        if (notices.isNotEmpty()) Log.w(TAG, "notices: $notices")
    }
}
