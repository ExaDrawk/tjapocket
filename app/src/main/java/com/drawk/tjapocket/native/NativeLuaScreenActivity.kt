@file:Suppress("PLATFORM_CLASS_MAPPED_TO_KOTLIN")

package com.drawk.tjapocket.native

import android.app.Activity
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Bundle
import android.util.Log
import android.view.Choreographer
import android.view.KeyEvent
import android.widget.ImageView
import com.drawk.tjapocket.BuildConfig
import androidx.core.graphics.createBitmap

/**
 * The Lua pad ids (tja-lua `Pad`, OpenTaiko's EPad) of the four drum areas, in [NativePlayerPreferences.keyKind]
 * and [TouchDrumView] order: 0 left face (F, DonLeft = LRed), 1 right face (J, DonRight = RRed),
 * 2 left rim (D, KaLeft = LBlue), 3 right rim (K, KaRight = RBlue). Both keys and drum touches go through this.
 */
internal fun luaPadForDrumKind(kind: Int): Int? = when (kind) {
    0 -> 12
    1 -> 13
    2 -> 14
    3 -> 15
    else -> null
}

/**
 * A Lua screen the device shows full-screen: the dan list (`NativeLuaDanActivity`) and the result (`NativeLuaResultActivity`).
 * The Rust side loads the skin, activates the stage or activity and draws each frame into a buffer. This base owns
 * what both share: the open on a background thread, the render thread (it draws into a back buffer and swaps it in
 * when a frame is complete), the UI thread's copy of the finished frame at each vsync, the audio output thread, the
 * drum touches and the keys as pads. A subclass supplies its native calls and what each exit means.
 */
abstract class NativeLuaScreenActivity : Activity(), Choreographer.FrameCallback {
    companion object {
        /** How long the renderer waits for a vsync before it re-checks that it is still running. */
        private const val VSYNC_WAIT_MS = 50L
        /** A draw longer than this misses its vsync; debug builds log it. */
        private const val SLOW_FRAME_MS = 16.0
        private const val AUDIO_RATE = 48_000
        private const val AUDIO_BLOCK_FRAMES = 960
        private const val AUDIO_REPORT_BLOCKS = 50
        private const val REPORT_EVERY_FRAMES = 60
        /** Vsyncs between GPU attach retries while the bitmap presents (about two seconds at 120 Hz). */
        private const val RETRY_FRAMES = 240
        /** The intent extra that forces the bitmap present path (the GPU path is the default). */
        const val EXTRA_CPU_PRESENT = "cpuPresent"
        /** A file in the app's files dir with the same effect, for the screens started from another activity. */
        const val CPU_PRESENT_MARKER = "lua-cpu-present"
    }

    /** The native screen; 0 until it opened. */
    protected var handle = 0L
    @Volatile private var track: AudioTrack? = null
    private var audioThread: Thread? = null
    private var image: ImageView? = null
    /** The view root, so a failed GPU attach can take the surface view out again. */
    private var contentRoot: android.widget.FrameLayout? = null
    /** The GPU present path's view (created unless the CPU path was forced). */
    private var surfaceView: android.view.SurfaceView? = null
    /**
     * Whether this screen presents on a window surface: the GPU path is the default, and a failed
     * attach keeps the screen on the bitmap path for the rest of its life ([LuaPresentGate]).
     */
    private val present: LuaPresentGate by lazy {
        // The extra for a directly started activity; the marker file for the screens it
        // starts in turn (the result comes from the game activity, which cannot pass it).
        val cpuForced = intent.getBooleanExtra(EXTRA_CPU_PRESENT, false) ||
            java.io.File(filesDir, CPU_PRESENT_MARKER).isFile
        LuaPresentGate(!cpuForced)
    }
    /** The view's surface and size (guarded by [frameLock]); null while the view has none. */
    private var windowSurface: android.view.Surface? = null
    private var surfaceWidth = 0
    private var surfaceHeight = 0
    /** The render thread's attachment state (guarded by [frameLock] except for [attached]). */
    @Volatile private var attached = false
    private var appliedWidth = 0
    private var appliedHeight = 0
    /** The view's surface is going away: the render thread detaches (holding [frameLock]) before it does. */
    private var detachPending = false
    private var drum: TouchDrumView? = null
    /** Presses still down per drum area: two fingers on one area send one pad down and one pad up. */
    private val drumHeld = IntArray(4)
    /** Hardware keys forwarded to the shared Lua keyboard state. */
    private val luaKeys = LuaKeyForwarder()
    private var bitmap: Bitmap? = null
    private val frameLock = Object()
    /** The completed frame the UI copies (guarded by [frameLock]). */
    private var front = IntArray(0)
    private var frameWidth = 0
    private var frameHeight = 0
    private var frameReady = false
    /** Count of display vsyncs the UI thread has seen (guarded by [frameLock]); the renderer draws once per tick. */
    private var vsyncTicks = 0L
    @Volatile private var viewWidth = 0
    @Volatile private var viewHeight = 0
    @Volatile protected var running = false
    @Volatile private var rendering = false
    private var renderer: Thread? = null
    private var resumed = false
    private var destroyed = false
    /** Set once the activity asked to close (the exit was taken, or it failed). */
    protected var finished = false
    @Volatile private var presentNanos = 0L
    private var presented = 0

    /** The tag of the logs and of the threads. */
    protected abstract val logTag: String

    /**
     * Per-frame logs are opt-in even in debug builds: `adb shell setprop log.tag.<logTag> DEBUG`
     * (Android's default log level is INFO, so this is off unless asked for).
     */
    private val frameLogging: Boolean by lazy { BuildConfig.DEBUG && Log.isLoggable(logTag, Log.DEBUG) }

    /** The intent's problem, or null when it can open. Shown through [fail]. */
    protected abstract fun intentError(): String?

    /** Opens the native screen (on the open thread). 0 means failure, see [openError]. */
    protected abstract fun openScreen(): Long

    /** The reason the last [openScreen] failed. */
    protected abstract fun openError(): String

    /** Draws one frame: -1 for an unknown handle, 0 while the screen runs, a positive code once it asked to exit. */
    protected abstract fun renderScreen(screen: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int

    /**
     * The GPU present path (the default; the `cpuPresent` extra or the `lua-cpu-present` marker
     * forces the bitmap): attaches the view's window surface, resizes it, draws one frame
     * straight onto it and releases it. The base class returns "unavailable" so a screen
     * without the native side keeps the bitmap path.
     */
    protected open fun gpuAttach(screen: Long, surface: android.view.Surface, width: Int, height: Int): Boolean = false

    protected open fun gpuResize(screen: Long, width: Int, height: Int) {}

    protected open fun gpuRender(screen: Long, nowMs: Double): Int = -1

    protected open fun gpuDetach(screen: Long) {}

    /** A pad went down ([down] true) or up. */
    protected abstract fun padScreen(screen: Long, pad: Int, down: Boolean)

    /** Fills [block] with the screen's mixed sounds (interleaved stereo, 48 kHz, 16-bit). */
    protected abstract fun audioFillScreen(screen: Long, block: ShortArray)

    protected abstract fun destroyScreen(screen: Long)

    /** The screen asked to exit with [code] (a positive value of [renderScreen]). Runs on the UI thread. */
    protected abstract fun onScreenExit(code: Int)

    /** The keys the subclass maps to pads; the drum keys by default. */
    protected open fun padForKey(keyCode: Int): Int? = NativePlayerPreferences.keyKind(this, keyCode)?.let(::luaPadForDrumKind)

    /** Debug only: the frame profile of the screen since the previous call. */
    protected open fun debugFrameProfile(screen: Long): String = ""

    /** Debug only: the notices the screen raised since the previous call. */
    protected open fun debugNotices(screen: Long) {}

    /** Debug only: the output clock and the play events since the previous call. */
    protected open fun debugAudioReport(screen: Long): String = ""

    /** Whether this Lua screen has the settings gear. The cutscene is the only one without it. */
    protected open val showsSettingsChrome: Boolean get() = true

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // One game stage split across activities: no WindowManager transition may
        // substitute for the stage's own fades when this screen opens or closes.
        NativeWindow.configureNoActivityTransitions(this)
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                android.window.OnBackInvokedCallback { onSystemBackPressed() },
            )
        }
        // The Lua screens' trace lines (the video clock record) and notices reach logcat in debug builds.
        if (BuildConfig.DEBUG) NativeBridge.nativeSetDebugLog(true)
        // One save for every Lua screen (C#: the process-wide SaveFile): whichever opens first sets it.
        NativeBridge.nativeLuaSetSavePath(java.io.File(filesDir, "save/scores.dat").absolutePath)
        // The same full-screen as the select, difficulty and game screens: OpenTaiko draws under the system bars.
        NativeWindow.enterFullscreen(window)
        // The same keep-awake as the select, difficulty and game screens: a player reads the screen without touching it.
        window.setFlags(
            android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON,
            android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON,
        )
        intentError()?.let {
            fail(it)
            return
        }
        image = ImageView(this).apply {
            scaleType = ImageView.ScaleType.FIT_XY
            setBackgroundColor(0xFF000000.toInt())
        }
        // The lower drum sits over the Lua frame, as on the other menus: the same view and kinds as gameplay.
        val root = android.widget.FrameLayout(this).apply { setBackgroundColor(0xFF000000.toInt()) }
        contentRoot = root
        if (present.useGpu) {
            surfaceView = android.view.SurfaceView(this).apply {
                holder.addCallback(object : android.view.SurfaceHolder.Callback {
                    override fun surfaceCreated(holder: android.view.SurfaceHolder) {
                        synchronized(frameLock) {
                            windowSurface = holder.surface
                            frameLock.notifyAll()
                        }
                        // A transient failure may try again now that a surface exists; the bitmap
                        // keeps presenting until the GPU's first frame is committed.
                        present.retry()
                    }

                    override fun surfaceChanged(holder: android.view.SurfaceHolder, format: Int, width: Int, height: Int) {
                        synchronized(frameLock) {
                            surfaceWidth = width
                            surfaceHeight = height
                            frameLock.notifyAll()
                        }
                        present.retry()
                        NativeWindow.requestHighRefresh(window, holder.surface, "lua")
                    }

                    override fun surfaceDestroyed(holder: android.view.SurfaceHolder) {
                        // The render thread releases the window before the surface goes away.
                        synchronized(frameLock) {
                            detachPending = true
                            frameLock.notifyAll()
                            while (detachPending && rendering) frameLock.wait(1000)
                            windowSurface = null
                        }
                    }
                })
            }
            root.addView(surfaceView, android.widget.FrameLayout.LayoutParams(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.MATCH_PARENT))
        }
        // The bitmap view always exists: it is the fallback when the GPU surface cannot be made, and it
        // sits over the surface until the GPU's first frame is on it. The drum goes above both, so its
        // ring is visible on every present path; the gear goes above the drum.
        root.addView(image, android.widget.FrameLayout.LayoutParams(
            android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.MATCH_PARENT))
        drum = TouchDrumView(this, ::onDrumInput).also {
            it.outlineOnly = true
            root.addView(it, android.widget.FrameLayout.LayoutParams(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT, android.view.ViewGroup.LayoutParams.MATCH_PARENT))
        }
        setContentView(root)
        // The display runs at 120 Hz; the frame rate hint is the same one the other screens ask for.
        NativeWindow.requestHighRefresh(window, null, "lua")
        // Last, over the bitmap and the drum: the gear's layer takes only its button's touches,
        // so the rest still falls through to the drum (NativeControlLayer).
        if (showsSettingsChrome) NativeChrome.settings(this, root)
        // Loading the skin and the sounds takes seconds: it runs off the UI thread, and the frames start once it is
        // done and the activity is resumed.
        Thread({
            val opened = openScreen()
            val error = if (opened == 0L) openError() else ""
            runOnUiThread { onOpened(opened, error) }
        }, "$logTag-open").start()
    }

    private fun onOpened(opened: Long, error: String) {
        if (destroyed) {
            if (opened != 0L) destroyScreen(opened)
            return
        }
        if (opened == 0L) {
            fail(error)
            return
        }
        handle = opened
        if (BuildConfig.DEBUG) Log.i(logTag, "opened")
        startIfReady()
    }

    private fun startIfReady() {
        if (handle != 0L && resumed && !running && !finished) {
            running = true
            startAudio()
            startRenderer(handle)
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        drum?.refreshIllustrationSettings()
        startIfReady()
    }

    override fun onPause() {
        resumed = false
        running = false
        luaKeys.releaseAll()
        Choreographer.getInstance().removeFrameCallback(this)
        stopRenderer()
        stopAudio()
        super.onPause()
    }

    override fun onDestroy() {
        destroyed = true
        running = false
        // Both threads use the handle: they are joined (without a timeout) before it is destroyed.
        stopRenderer()
        stopAudio()
        if (handle != 0L) {
            destroyScreen(handle)
            handle = 0L
        }
        super.onDestroy()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val pad = padForKey(event.keyCode)
        if (pad != null) {
            when (event.action) {
                KeyEvent.ACTION_DOWN -> if (event.repeatCount == 0) sendPad(pad, true)
                KeyEvent.ACTION_UP -> sendPad(pad, false)
            }
            return true
        }
        // Hardware keys the skin reads by name (INPUT:KeyboardPressed): the same shared path on
        // every Lua screen.
        if (luaKeys.forward(event)) return true
        return super.dispatchKeyEvent(event)
    }

    /** Touch strokes on the drum: the same four areas and pads as the DFJK keys. */
    private fun onDrumInput(event: android.view.MotionEvent, kind: Int): Boolean {
        val pad = luaPadForDrumKind(kind)
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN, android.view.MotionEvent.ACTION_POINTER_DOWN -> if (pad != null && ++drumHeld[kind] == 1) sendPad(pad, true)
            android.view.MotionEvent.ACTION_UP, android.view.MotionEvent.ACTION_POINTER_UP -> if (pad != null && drumHeld[kind] > 0 && --drumHeld[kind] == 0) sendPad(pad, false)
            android.view.MotionEvent.ACTION_CANCEL -> for (area in drumHeld.indices) {
                if (drumHeld[area] > 0) {
                    drumHeld[area] = 0
                    luaPadForDrumKind(area)?.let { sendPad(it, false) }
                }
            }
        }
        return true
    }

    protected fun sendPad(pad: Int, down: Boolean) {
        if (handle != 0L && !finished) padScreen(handle, pad, down)
    }

    /** Ends the activity with [resultCode]; the renderer and the audio have stopped by then (see [onPause]). */
    protected fun finishWith(resultCode: Int) {
        if (finished) return
        finished = true
        running = false
        setResult(resultCode)
        NativeWindow.finishWithoutTransition(this)
    }

    /**
     * System Back (button or gesture): handled without the predictive-back
     * preview animation, which would show the Android window motion OpenTaiko
     * never has. The default leaves the screen with RESULT_CANCELED, as the
     * system finish did; subclasses that forward Back to the skin override it.
     */
    protected open fun onSystemBackPressed() {
        finishWith(RESULT_CANCELED)
    }

    /**
     * Publishes the last presented frame as the next activity's cover, then runs
     * [action] on the UI thread exactly once. The game activity shows the cover
     * until its first gameplay frame is composed, so the previous stage stays on
     * screen instead of a black window while the song loads (the hand-written
     * difficulty path hands its loading frame over the same way). The GPU path
     * captures the surface; the bitmap path copies the front buffer.
     */
    protected fun publishPresentFrameThen(action: () -> Unit) {
        var ran = false
        fun proceed() {
            if (!ran) {
                ran = true
                action()
            }
        }
        val view = image
        val w = view?.width ?: 0
        val h = view?.height ?: 0
        if (w <= 0 || h <= 0) {
            proceed()
            return
        }
        val surface = surfaceView
        if (
            present.presentsOnGpu(attached) && surface != null && surface.holder.surface.isValid &&
            android.os.Build.VERSION.SDK_INT >= 26
        ) {
            val bmp = createBitmap(w, h, Bitmap.Config.ARGB_8888)
            val handler = android.os.Handler(android.os.Looper.getMainLooper())
            try {
                android.view.PixelCopy.request(surface, bmp, { result ->
                    if (result == android.view.PixelCopy.SUCCESS) {
                        MenuTransitionFrameStore.publish(bmp, System.nanoTime(), w, h)
                    }
                    bmp.recycle()
                    proceed()
                }, handler)
            } catch (_: Exception) {
                bmp.recycle()
                proceed()
                return
            }
            handler.postDelayed({ bmp.recycle(); proceed() }, 400L)
            return
        }
        val frontCopy = synchronized(frameLock) {
            if (frameWidth == w && frameHeight == h && front.size == w * h) front.copyOf() else null
        }
        if (frontCopy != null) {
            val bmp = createBitmap(w, h, Bitmap.Config.ARGB_8888)
            bmp.setPixels(frontCopy, 0, w, 0, 0, w, h)
            MenuTransitionFrameStore.publish(bmp, System.nanoTime(), w, h)
            bmp.recycle()
        }
        proceed()
    }

    /**
     * The CActFIFOBlack fade-in (500 ms) over this screen: the game activity
     * fades the result out to black and publishes [ResultReturnFade]; the
     * returning screen (the hand-written select already does this) draws the
     * same fade in over itself instead of popping in.
     */
    protected fun startBlackFadeIn(skinDir: String?) {
        val root = contentRoot ?: return
        val fade = OpenTaikoBlackFadeView(this, skinDir, (root.width.takeIf { it > 0 } ?: 1920).toFloat())
        root.addView(fade, android.widget.FrameLayout.LayoutParams(
            android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
            android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
        ))
        fade.start(fadeIn = true) { root.removeView(fade) }
    }

    /** The result code of a failure: the caller's fallback is chosen by it. */
    protected open val failureResultCode: Int get() = RESULT_CANCELED

    /** The native screen could not run: the caller's fallback decides what is shown ([failureResultCode]). */
    protected fun fail(message: String) {
        if (finished) return
        Log.e(logTag, message)
        finishWith(failureResultCode)
    }

    /**
     * Draws one frame per display vsync and publishes each complete one. The UI thread's frame callback is the
     * vsync: it copies the finished frame and bumps [vsyncTicks], which releases the next draw. A draw that fits in
     * one period is shown at the next vsync; a longer one is shown at the vsync after it.
     */
    private fun startRenderer(screen: Long) {
        rendering = true
        renderer = Thread({
            var back = IntArray(0)
            var width = 0
            var height = 0
            var firstNanos = 0L
            var lastNanos = 0L
            var rendered = 0
            var renderSum = 0.0
            var renderMax = 0.0
            var slowFrames = 0
            var seenTicks = 0L
            var retryWaits = 0
            var gpuShown = false
            while (rendering) {
                synchronized(frameLock) {
                    // A pending detach must wake the loop even without a new vsync: the UI thread
                    // waiting in surfaceDestroyed cannot post one (it is the one that waits).
                    while (rendering && vsyncTicks == seenTicks && !detachPending) frameLock.wait(VSYNC_WAIT_MS)
                    seenTicks = vsyncTicks
                }
                if (!rendering) break
                // The GPU present path: attach/resize/release the window surface around drawing.
                var attachTarget: android.view.Surface? = null
                var attachWidth = 0
                var attachHeight = 0
                synchronized(frameLock) {
                    if (detachPending) {
                        // Quick (drops the presenter): the view's surface may go away as soon as we return.
                        if (attached) {
                            gpuDetach(screen)
                            attached = false
                        }
                        // A later re-attach must raise the surface again after its first frame.
                        gpuShown = false
                        detachPending = false
                        frameLock.notifyAll()
                    } else if (
                        present.shouldAttach(
                            surfaceAvailable = windowSurface != null && surfaceWidth > 0 && surfaceHeight > 0,
                            attached = attached,
                        )
                    ) {
                        attachTarget = windowSurface
                        attachWidth = surfaceWidth
                        attachHeight = surfaceHeight
                    }
                }
                if (attachTarget != null) {
                    val ok = gpuAttach(screen, attachTarget, attachWidth, attachHeight)
                    synchronized(frameLock) {
                        attached = ok
                        appliedWidth = attachWidth
                        appliedHeight = attachHeight
                    }
                    present.onAttach(ok)
                    if (!ok) {
                        // Keep the SurfaceView in the hierarchy: its next surface lets the gate retry.
                        // The bitmap keeps presenting meanwhile (it is brought back to the front).
                        val reason = NativeBridge.nativeLuaGpuLastError()
                        Log.w(logTag, "GPU present unavailable for now, keeping the bitmap path and retrying: $reason")
                        runOnUiThread { image?.visibility = android.view.View.VISIBLE }
                    }
                } else if (attached && (surfaceWidth != appliedWidth || surfaceHeight != appliedHeight)) {
                    appliedWidth = surfaceWidth
                    appliedHeight = surfaceHeight
                    gpuResize(screen, appliedWidth, appliedHeight)
                }
                // Retry the GPU every couple of seconds while the bitmap presents (a new surface also
                // retries, through present.retry()). This runs every frame, not only while no surface exists,
                // so a transient attach failure can still recover later.
                if (present.failed) {
                    retryWaits++
                    if (retryWaits >= RETRY_FRAMES) {
                        retryWaits = 0
                        present.retry()
                    }
                }
                val gpuNow = present.useGpu && attached
                val viewW = if (gpuNow) surfaceWidth else viewWidth
                val viewH = if (gpuNow) surfaceHeight else viewHeight
                if (viewW <= 0 || viewH <= 0) {
                    Thread.sleep(4)
                    continue
                }
                if (!gpuNow && (viewW != width || viewH != height)) {
                    width = viewW
                    height = viewH
                    back = IntArray(width * height)
                    // The swap moves the buffers, so both must have the new size before the next swap.
                    synchronized(frameLock) {
                        front = IntArray(width * height)
                        frameReady = false
                    }
                }
                val start = System.nanoTime()
                val cpuStart = if (frameLogging) android.os.Debug.threadCpuTimeNanos() else 0L
                if (firstNanos == 0L) firstNanos = start
                val result = if (gpuNow) {
                    gpuRender(screen, (start - firstNanos) / 1_000_000.0)
                } else {
                    renderScreen(screen, back, width, height, (start - firstNanos) / 1_000_000.0)
                }
                val end = System.nanoTime()
                rendered++
                renderSum += (end - start) / 1_000_000.0
                if (result != 0) {
                    rendering = false
                    runOnUiThread { if (result == -1) fail("the $logTag handle is gone") else onScreenExit(result) }
                    return@Thread
                }
                if (!gpuNow) synchronized(frameLock) {
                    val completed = back
                    back = front
                    front = completed
                    frameWidth = width
                    frameHeight = height
                    frameReady = true
                }
                if (gpuNow && !gpuShown) {
                    // The GPU's first frame is on the surface: hide the bitmap result over it. The
                    // drum and the gear stay above both and keep drawing in the window layer.
                    gpuShown = true
                    runOnUiThread { image?.visibility = android.view.View.INVISIBLE }
                }
                if (frameLogging) {
                    val intervalMs = if (lastNanos == 0L) 0.0 else (start - lastNanos) / 1_000_000.0
                    val renderMs = (end - start) / 1_000_000.0
                    renderMax = maxOf(renderMax, renderMs)
                    Log.i(logTag, "frame=$rendered interval_ms=${"%.2f".format(intervalMs)} render_ms=${"%.2f".format(renderMs)} result=$result")
                    // The profile resets on every call, so one call per frame gives this frame's sections.
                    val profile = debugFrameProfile(screen)
                    if (renderMs > SLOW_FRAME_MS) {
                        slowFrames++
                        val cpuMs = (android.os.Debug.threadCpuTimeNanos() - cpuStart) / 1_000_000.0
                        Log.i(logTag, "slow frame=$rendered render_ms=${"%.2f".format(renderMs)} cpu_ms=${"%.2f".format(cpuMs)} interval_ms=${"%.2f".format(intervalMs)} $profile")
                    }
                    if (rendered % REPORT_EVERY_FRAMES == 0) {
                        val presentMs = presentNanos / 1_000_000.0 / REPORT_EVERY_FRAMES
                        presentNanos = 0L
                        Log.i(logTag, "profile present_ms=${"%.2f".format(presentMs)} render_avg_ms=${"%.2f".format(renderSum / REPORT_EVERY_FRAMES)} render_max_ms=${"%.2f".format(renderMax)} slow_frames=$slowFrames")
                        renderSum = 0.0
                        renderMax = 0.0
                        slowFrames = 0
                        debugNotices(screen)
                    }
                }
                lastNanos = start
            }
        }, "$logTag-render").also { it.start() }
    }

    /** Stops the render thread and waits for its current frame: the thread never blocks on the UI thread. */
    private fun stopRenderer() {
        rendering = false
        synchronized(frameLock) { frameLock.notifyAll() }
        val thread = renderer
        renderer = null
        if (thread != null && thread !== Thread.currentThread()) thread.join()
        // The render thread has left: release the window surface it was drawing on (the next run re-attaches).
        if (attached) {
            attached = false
            gpuDetach(handle)
        }
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!running || finished) return
        // The GPU path presents on the render thread; this callback is only its vsync. The bitmap
        // keeps receiving the frames until the GPU surface is really attached (not merely wanted):
        // during an attach retry the render thread draws the CPU path, and skipping the copy here
        // would freeze the visible bitmap.
        val view = if (present.presentsOnGpu(attached)) null else image ?: return
        if (view != null) {
            // The bitmap is the visible result whenever the GPU is not presenting (attach retry,
            // detached surface): undo the hide done for the GPU's first frame.
            if (view.visibility != android.view.View.VISIBLE) view.visibility = android.view.View.VISIBLE
            val width = view.width
            val height = view.height
            if (width > 0 && height > 0) {
                viewWidth = width
                viewHeight = height
                val target = ensureBitmap(view, width, height)
                var copied = false
                val copyStart = System.nanoTime()
                synchronized(frameLock) {
                    if (frameReady && frameWidth == width && frameHeight == height) {
                        target.setPixels(front, 0, width, 0, 0, width, height)
                        frameReady = false
                        copied = true
                    }
                }
                if (copied) {
                    view.invalidate()
                    presented++
                }
                presentNanos += System.nanoTime() - copyStart
            }
        }
        synchronized(frameLock) {
            vsyncTicks++
            frameLock.notifyAll()
        }
        if (running && !finished) Choreographer.getInstance().postFrameCallback(this)
    }

    private fun ensureBitmap(view: ImageView, width: Int, height: Int): Bitmap {
        val current = bitmap
        if (current != null && current.width == width && current.height == height) return current
        val created = createBitmap(width, height, Bitmap.Config.ARGB_8888)
        bitmap = created
        view.setImageBitmap(created)
        return created
    }

    /** The output thread pulls the screen's mixed sounds in blocks; a blocking write paces it. */
    private fun startAudio() {
        if (track != null || handle == 0L) return
        val minBytes = AudioTrack.getMinBufferSize(
            AUDIO_RATE, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT,
        )
        val output = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setSampleRate(AUDIO_RATE)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .build(),
            )
            .setBufferSizeInBytes(maxOf(minBytes, AUDIO_BLOCK_FRAMES * 4 * 4))
            .setTransferMode(AudioTrack.MODE_STREAM)
            .build()
        output.play()
        track = output
        val screen = handle
        audioThread = Thread({
            val block = ShortArray(AUDIO_BLOCK_FRAMES * 2)
            var blocks = 0
            while (track === output) {
                audioFillScreen(screen, block)
                output.write(block, 0, block.size)
                blocks++
                // About once a second (50 blocks of 20 ms): the output clock, RMS and peak, and the play events.
                if (frameLogging && blocks % AUDIO_REPORT_BLOCKS == 0) {
                    Log.i(logTag, "audio ${debugAudioReport(screen)}")
                }
            }
        }, "$logTag-audio").also { it.start() }
    }

    /** Stops the output and waits for the output thread to leave the handle before it can be destroyed. */
    private fun stopAudio() {
        val output = track ?: return
        track = null
        output.stop()
        audioThread?.join()
        audioThread = null
        output.release()
    }
}
