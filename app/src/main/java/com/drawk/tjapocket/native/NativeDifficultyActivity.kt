package com.drawk.tjapocket.native

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Paint
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import com.drawk.tjapocket.BuildConfig
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** Rust-rendered OpenTaiko difficulty selection screen. */
class NativeDifficultyActivity : Activity(), Choreographer.FrameCallback {
    private var handle = 0L
    private var rendering = false
    private var activityResumed = false
    private var rasterWorker: NativeMenuRasterWorker? = null
    private var transitionFrame: MenuTransitionFrame? = null
    private var transitionStartedAtNanos = 0L
    private val transitionBitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile private var activityDestroyed = false

    // CActFIFOStart FadeOut: after decide() the scene keeps animating for
    // 2580 ms, the curtain overlay closes over it, then the loading frame
    // hands off to NativeGameActivity (CStage曲読み込み).
    private var curtainActive = false
    private var curtainStartNanos = 0L
    private var curtainSkinDir: String? = null
    private var curtainOverlay: Bitmap? = null
    private var curtainOverlayPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private var pendingGameIntent: android.content.Intent? = null
    private var pendingLoadingFrame: Bitmap? = null
    private lateinit var surface: SurfaceView
    private var requestedRefreshRateHz = 0f
    private val frameRateMeter = ChoreographerRateMeter()
    private var debugTransitionPhase = -1

    // DifficultySkin stays in OpenTaiko's 1920x1080 logical space. Raster
    // density follows the display budget; native drawing stays off the UI thread.
    private var renderWidth = 1920
    private var renderHeight = 1080

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        surface = SurfaceView(this)
        surface.isClickable = true
        surface.setOnTouchListener { view, event -> handleTouch(event, view) }
        surface.holder.addCallback(SurfaceCallback())
        val root = android.widget.FrameLayout(this)
        root.addView(
            surface,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        )
        root.addView(
            android.view.View(this).apply {
                isClickable = true
                importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
                setOnTouchListener { view, event -> handleTouch(event, view) }
            },
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        )
        setContentView(root)

        val chartPath = intent.getStringExtra(EXTRA_CHART)
        if (chartPath.isNullOrEmpty()) {
            finish()
            return
        }
        if (BuildConfig.DEBUG) {
            android.util.Log.i("TjaDifficulty", "load chart=${java.io.File(chartPath).name}")
        }
        val skinDir = NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))
        transitionFrame = MenuTransitionFrameStore.take()
        transitionStartedAtNanos = intent.getLongExtra(EXTRA_SELECT_EPOCH, 0L).takeIf { it > 0L }
            ?: transitionFrame?.startedAtNanos
            ?: (System.nanoTime() - DIFFICULTY_CARD_ENTRY_COMPLETE_MS.toLong() * 1_000_000L)
        // Keep the selected-song frame responsive while native PNG/TJA setup
        // runs. The difficulty JNI singleton is serialized with its matching
        // create/destroy operations so a cancelled launch cannot replace the
        // next Activity's session.
        beginLoadingAnimation()
        NATIVE_SESSION_EXECUTOR.execute {
            val loadStartNs = System.nanoTime()
            val createdHandle = NativeBridge.nativeCreateDifficultyFromChart(skinDir, chartPath)
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaDifficulty",
                    "session chart=${java.io.File(chartPath).name} handle=$createdHandle " +
                        "loadMs=${(System.nanoTime() - loadStartNs) / 1_000_000L}",
                )
            }
            val accepted = AtomicBoolean(false)
            val resumed = CountDownLatch(1)
            mainHandler.post {
                try {
                    if (!activityDestroyed && !isFinishing && createdHandle != 0L) {
                        handle = createdHandle
                        accepted.set(true)
                        // Keep the song-decide epoch. Resetting it here restarts
                        // the source counters after every mobile asset decode.
                        val selectHandle = intent.getLongExtra(EXTRA_SELECT_HANDLE, 0L)
                        if (selectHandle != 0L) {
                            check(NativeBridge.nativeDifficultyAttachSelect(handle, selectHandle,
                                transitionStartedAtNanos / 1_000_000.0))
                        }
                        startRender()
                    } else if (!activityDestroyed && createdHandle == 0L) {
                        finish()
                    }
                } finally {
                    resumed.countDown()
                }
            }
            resumed.await()
            if (!accepted.get() && createdHandle != 0L) {
                NativeBridge.nativeDifficultyDestroy(createdHandle)
            }
        }
    }

    private fun beginLoadingAnimation() {
        if (rendering) return
        rendering = true
        if (activityResumed) Choreographer.getInstance().postFrameCallback(this)
    }

    private fun startRender() {
        if (handle == 0L || !activityResumed || !surface.holder.surface.isValid) return
        if (rasterWorker != null) {
            rasterWorker?.resume()
            beginLoadingAnimation()
            return
        }
        val logical = IntArray(2)
        check(NativeBridge.nativeMenuResolution(handle, true, logical))
        val raster = menuRenderResolution(logical[0], logical[1])
        renderWidth = raster.first
        renderHeight = raster.second
        if (BuildConfig.DEBUG) {
            android.util.Log.i("TjaRefresh", "screen=difficulty raster=${renderWidth}x$renderHeight")
        }
        beginLoadingAnimation()
        frameRateMeter.reset()
        if (rasterWorker == null) {
            val renderHandle = handle
            rasterWorker = NativeMenuRasterWorker(
                screen = "difficulty",
                width = renderWidth,
                height = renderHeight,
                requestedHz = requestedRefreshRateHz,
                render = { output, frameTimeNanos ->
                    NativeBridge.nativeDifficultyRender(
                        renderHandle,
                        output,
                        renderWidth,
                        renderHeight,
                        elapsedTransitionMs(frameTimeNanos),
                    )
                    logTransitionFrame(frameTimeNanos)
                },
                renderBitmap = { bitmap, frameTimeNanos ->
                    NativeBridge.nativeDifficultyRenderBitmap(
                        renderHandle,
                        bitmap,
                        renderWidth,
                        renderHeight,
                        elapsedTransitionMs(frameTimeNanos),
                    ).also { if (it) logTransitionFrame(frameTimeNanos) }
                },
                onClosed = { if (renderHandle != 0L) NativeBridge.nativeDifficultyDestroy(renderHandle) },
            )
        }
        rasterWorker?.resume()
        // beginLoadingAnimation/onResume already own the one callback chain.
        // Posting again here redraws each vsync twice and consumes its budget.
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!rendering) return
        val workStartNanos = if (BuildConfig.DEBUG) System.nanoTime() else 0L
        val worker = rasterWorker
        if (surface.holder.surface.isValid) {
            worker?.let {
                it.request(frameTimeNanos)
            }
            val bmp = worker?.latestBitmap()
            val canvas = if (android.os.Build.VERSION.SDK_INT >= 26) {
                surface.holder.lockHardwareCanvas()
            } else {
                surface.holder.lockCanvas()
            }
            if (canvas != null) {
                try {
                    canvas.drawColor(android.graphics.Color.BLACK)
                    val previous = transitionFrame
                    val transitionElapsedMs = elapsedTransitionMs(frameTimeNanos)
                    if (previous?.selectUnderlay == true) {
                        transitionBitmapPaint.alpha = 255
                        if (bmp != null) drawFittedBitmap(canvas, bmp, renderWidth, renderHeight)
                        else drawFittedBitmap(canvas, previous.bitmap, previous.width, previous.height)
                        if (bmp != null && transitionElapsedMs >= DIFFICULTY_SCENE_FADE_COMPLETE_MS) {
                            previous.bitmap.recycle()
                            transitionFrame = null
                        }
                    } else {
                        if (previous != null) {
                            transitionBitmapPaint.alpha = 255
                            drawFittedBitmap(canvas, previous.bitmap, previous.width, previous.height)
                        }
                        if (bmp != null) {
                            val alpha = if (previous == null) 1f else {
                                ((transitionElapsedMs - DIFFICULTY_SCENE_FADE_START_MS) /
                                    (DIFFICULTY_SCENE_FADE_COMPLETE_MS - DIFFICULTY_SCENE_FADE_START_MS))
                                    .coerceIn(0.0, 1.0)
                                    .toFloat()
                            }
                            transitionBitmapPaint.alpha = (alpha * 255f).toInt()
                            drawFittedBitmap(canvas, bmp, renderWidth, renderHeight)
                            if (previous != null && alpha >= 1f) {
                                previous.bitmap.recycle()
                                transitionFrame = null
                            }
                        } else if (previous == null) {
                            transitionBitmapPaint.alpha = 255
                        }
                    }
                    if (curtainActive) {
                        val counterMs = (frameTimeNanos - curtainStartNanos) / 1_000_000.0
                        if (counterMs >= FIFO_FADE_OUT_END_MS) {
                            completeCurtainTransition()
                        } else if (counterMs >= FIFO_FADE_OUT_START_MS) {
                            drawCurtainOverlay(canvas, counterMs)
                        }
                    }
                } finally {
                    runCatching { surface.holder.unlockCanvasAndPost(canvas) }
                }
            }
        }
        if (BuildConfig.DEBUG) {
            frameRateMeter.record(frameTimeNanos, requestedRefreshRateHz, System.nanoTime() - workStartNanos)?.let {
                logScreenFrameWindow("difficulty", it)
            }
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        return handleTouch(event)
    }

    private fun handleTouch(event: MotionEvent, clickView: android.view.View? = null): Boolean {
        if (handle == 0L) return super.onTouchEvent(event)
        if (curtainActive) return true
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            when {
                event.x < window.decorView.width / 3f -> moveDifficultyCursor(-1)
                event.x > window.decorView.width * 2f / 3f -> moveDifficultyCursor(1)
                else -> decide()
            }
            clickView?.performClick()
            return true
        }
        return true
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        if (curtainActive) return true
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> {
                moveDifficultyCursor(-1)
                return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> {
                moveDifficultyCursor(1)
                return true
            }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> {
                decide()
                return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        NativeWindow.finishWithoutTransition(this)
    }

    private fun decide() {
        val course = NativeBridge.nativeDifficultyDecide(handle, elapsedTransitionMs(System.nanoTime()))
        val chart = intent.getStringExtra(EXTRA_CHART)
        if (course < 0 || chart.isNullOrEmpty()) return
        if (BuildConfig.DEBUG) {
            val audio = intent.getStringExtra(EXTRA_AUDIO)
                ?.takeIf { it.isNotEmpty() }
                ?.let { java.io.File(it) }
            android.util.Log.i(
                "TjaDifficulty",
                "launch chart=${java.io.File(chart).name} audio=${audio?.name ?: "none"} " +
                    "audioBytes=${audio?.let { runCatching { it.length() }.getOrDefault(0L) } ?: 0L}",
            )
        }
        val next = intent.apply {
            putExtra(NativeGameActivity.EXTRA_SKIN, intent.getStringExtra(EXTRA_SKIN) ?: NativeSkin.ensure(this@NativeDifficultyActivity))
            setClass(this@NativeDifficultyActivity, NativeGameActivity::class.java)
            putExtra(NativeGameActivity.EXTRA_CHART, chart)
            putExtra(NativeGameActivity.EXTRA_COURSE, course)
            putExtra(
                NativeGameActivity.EXTRA_COURSE_LEVEL,
                runCatching { NativeBridge.nativeDifficultyCourseLevel(handle, course) }
                    .getOrDefault(-1),
            )
            putExtra(NativeGameActivity.EXTRA_AUTO_PLAY, intent.getBooleanExtra(EXTRA_AUTO_PLAY, false))
            intent.getStringExtra(EXTRA_AUDIO)?.let { putExtra(NativeGameActivity.EXTRA_AUDIO, it) }
        }
        // OpenTaiko's CActFIFOStart FadeOut: the scene keeps animating for
        // 2580 ms, the song-loading curtain closes over it (doFrame), and the
        // finished curtain hands the static loading scene to the game stage.
        val loadingFrame = renderSongLoadingFrame()
        if (loadingFrame == null) {
            MenuTransitionFrameStore.publish(
                rasterWorker?.latestBitmap(),
                System.nanoTime(),
                renderWidth,
                renderHeight,
            )
            startActivity(next)
            NativeWindow.suppressActivityTransition(this)
            NativeWindow.finishWithoutTransition(this)
            return
        }
        curtainActive = true
        curtainStartNanos = System.nanoTime()
        curtainSkinDir = NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))
        curtainOverlay = runCatching {
            Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }.getOrNull()
        pendingGameIntent = next
        pendingLoadingFrame = loadingFrame
    }

    /** Renders the skin's 4_SongLoading scene with the chosen song's titles. */
    private fun renderSongLoadingFrame(): Bitmap? {
        val handle = handle
        if (handle == 0L || renderWidth <= 0 || renderHeight <= 0) return null
        val skinDir = NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))
        val meta = runCatching { NativeBridge.nativeDifficultySongMeta(handle) }.getOrNull()
            ?: return null
        val parts = meta.split('\t')
        val title = parts.getOrElse(0) { "" }
        val subtitle = parts.getOrElse(1) { "" }
        if (title.isEmpty() && subtitle.isEmpty()) return null
        val bitmap = runCatching {
            Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }.getOrNull() ?: return null
        val drawn = runCatching {
            NativeBridge.nativeRenderSongLoadingBitmap(skinDir, title, subtitle, bitmap, renderWidth, renderHeight)
        }.getOrDefault(false)
        return if (drawn) bitmap else bitmap.also { it.recycle() }.let { null }
    }

    /** Composites the closing CActFIFOStart curtain over the live scene. */
    private fun drawCurtainOverlay(canvas: android.graphics.Canvas, counterMs: Double) {
        val overlay = curtainOverlay ?: return
        val skinDir = curtainSkinDir ?: return
        val drawn = runCatching {
            NativeBridge.nativeRenderFifoStartBitmap(skinDir, counterMs.toFloat(), overlay, renderWidth, renderHeight)
        }.getOrDefault(false)
        if (drawn) {
            drawFittedBitmap(canvas, overlay, renderWidth, renderHeight)
        }
    }

    /** Hands the static loading scene to NativeGameActivity (CStage曲読み込み). */
    private fun completeCurtainTransition() {
        curtainActive = false
        pendingGameIntent?.let { next ->
            pendingLoadingFrame?.let { loadingFrame ->
                MenuTransitionFrameStore.publish(loadingFrame, System.nanoTime(), renderWidth, renderHeight)
                loadingFrame.recycle()
            }
            startActivity(next)
            NativeWindow.suppressActivityTransition(this)
        }
        pendingGameIntent = null
        pendingLoadingFrame = null
        curtainOverlay?.recycle()
        curtainOverlay = null
        NativeWindow.finishWithoutTransition(this)
    }

    private fun moveDifficultyCursor(delta: Int) {
        NativeBridge.nativeDifficultyMove(handle, delta, elapsedTransitionMs(System.nanoTime()))
    }

    override fun onPause() {
        super.onPause()
        activityResumed = false
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
    }

    override fun onResume() {
        super.onResume()
        activityResumed = true
        requestHighRefresh(surface.holder.surface.takeIf { it.isValid })
        if (rendering) Choreographer.getInstance().postFrameCallback(this)
        startRender()
    }

    override fun onDestroy() {
        activityDestroyed = true
        super.onDestroy()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
        if (handle != 0L) {
            val renderHandle = handle
            handle = 0L
            if (rasterWorker != null) {
                rasterWorker?.close()
            } else {
                NATIVE_SESSION_EXECUTOR.execute {
                    NativeBridge.nativeDifficultyDestroy(renderHandle)
                }
            }
        }
        transitionFrame?.bitmap?.recycle()
        transitionFrame = null
        pendingLoadingFrame?.recycle()
        pendingLoadingFrame = null
        curtainOverlay?.recycle()
        curtainOverlay = null
        pendingGameIntent = null
        curtainActive = false
    }

    private inner class SurfaceCallback : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
            requestHighRefresh(holder.surface)
            startRender()
        }
        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
            requestHighRefresh(holder.surface)
        }
        override fun surfaceDestroyed(holder: SurfaceHolder) {
            rendering = false
            frameRateMeter.reset()
            Choreographer.getInstance().removeFrameCallback(this@NativeDifficultyActivity)
            rasterWorker?.pause()
        }
    }

    private fun requestHighRefresh(surface: android.view.Surface?) {
        requestedRefreshRateHz = NativeWindow.requestHighRefresh(window, surface, "difficulty")?.requestedHz ?: 0f
    }

    private fun elapsedTransitionMs(frameTimeNanos: Long): Double =
        (frameTimeNanos - transitionStartedAtNanos).coerceAtLeast(0L) / 1_000_000.0

    private fun logTransitionFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) return
        val counterMs = elapsedTransitionMs(frameTimeNanos)
        val phase = when {
            counterMs < 1000.0 -> 0
            counterMs < 1255.0 -> 1
            counterMs < 1510.0 -> 2
            counterMs < 1935.0 -> 3
            else -> 4
        }
        if (phase == debugTransitionPhase) return
        debugTransitionPhase = phase
        android.util.Log.i("TjaDifficultyFrame", "phase=$phase counterMs=$counterMs frameNs=$frameTimeNanos " +
            "epochNs=$transitionStartedAtNanos raster=${renderWidth}x$renderHeight")
    }

    private fun drawFittedBitmap(canvas: android.graphics.Canvas, bitmap: Bitmap, width: Int, height: Int) {
        val scale = minOf(canvas.width.toFloat() / width, canvas.height.toFloat() / height)
        val offsetX = (canvas.width - width * scale) / 2f
        val offsetY = (canvas.height - height * scale) / 2f
        canvas.save()
        canvas.translate(offsetX, offsetY)
        canvas.scale(scale, scale)
        canvas.drawBitmap(bitmap, 0f, 0f, transitionBitmapPaint)
        canvas.restore()
    }

    companion object {
        private val NATIVE_SESSION_EXECUTOR = Executors.newSingleThreadExecutor { runnable ->
            Thread(runnable, "tja-difficulty-session").apply { isDaemon = true }
        }
        const val EXTRA_CHART = "difficultyChart"
        const val EXTRA_AUDIO = "difficultyAudio"
        const val EXTRA_SKIN = "difficultySkin"
        const val EXTRA_SELECT_HANDLE = "selectHandle"
        const val EXTRA_SELECT_EPOCH = "selectEpochNanos"
        const val EXTRA_AUTO_PLAY = "difficultyAutoPlay"
        private const val DIFFICULTY_SCENE_FADE_START_MS = 1255.0
        private const val DIFFICULTY_SCENE_FADE_COMPLETE_MS = 1510.0
        private const val DIFFICULTY_CARD_ENTRY_COMPLETE_MS = 1935.0

        // OpenTaiko CActFIFOStart FadeOut: the select screen holds for 2580 ms,
        // then the curtain closes until the 3580 ms counter completes.
        private const val FIFO_FADE_OUT_START_MS = 2580.0
        private const val FIFO_FADE_OUT_END_MS = 3580.0
    }
}
