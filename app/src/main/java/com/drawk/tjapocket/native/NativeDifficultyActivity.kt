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
import android.view.View
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import com.drawk.tjapocket.BuildConfig
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withTranslation

/** Rust-rendered OpenTaiko difficulty selection screen. */
class NativeDifficultyActivity : Activity(), Choreographer.FrameCallback {
    // The raster worker thread reads the session handle every frame.
    @Volatile private var handle = 0L
    private var selectHandle = 0L
    private var rendering = false
    private var activityResumed = false
    private var rasterWorker: NativeMenuRasterWorker? = null
    private var transitionFrame: MenuTransitionFrame? = null
    // The raster worker thread reads the scene clock fields every frame.
    @Volatile private var selectSceneFrameTimeNanos = 0L
    @Volatile private var transitionStartedAtNanos = 0L
    private var transitionSpeed = 1.0
    private var sceneVisibleStartedAtNanos = 0L
    @Volatile private var underlayAnchorNanos = 0L
    private val transitionBitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile private var activityDestroyed = false

    // CActFIFOStart FadeOut: after decide() the scene keeps animating for
    // 2580 ms, the curtain overlay closes over it, then the loading frame
    // hands off to NativeGameActivity (CStage曲読み込み).
    private var curtainActive = false
    private var leaving = false
    private var curtainStartNanos = 0L
    private var curtainSkinDir: String? = null
    private var curtainOverlay: Bitmap? = null
    private var curtainTextures = arrayOfNulls<Bitmap>(5)
    private val curtainCommands = FloatArray(60)
    private val curtainSource = android.graphics.Rect()
    private val curtainDestination = android.graphics.RectF()
    private var curtainOverlayPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private var pendingGameIntent: android.content.Intent? = null
    private var pendingLoadingFrame: Bitmap? = null
    private var preparedLoadingFrame: Bitmap? = null
    private lateinit var surface: SurfaceView
    private lateinit var stageHost: NativeStageHost
    private var touchDrumView: TouchDrumView? = null
    private var autoPlayEnabled = false
    private var playOptionsVisible = false
    private var systemBackCallback: android.window.OnBackInvokedCallback? = null
    private val rasterViewport = FittedRasterViewport()
    private var requestedRefreshRateHz = 0f
    private val frameRateMeter = ChoreographerRateMeter()
    private val menuAudio by lazy { NativeMenuAudioPlayer.shared(this) }
    private var transitionCover: android.widget.ImageView? = null
    private val transitionCoverCommit = MenuFrameCommitGate()
    private fun menuAudioEvent(code: Int) {
        val owner = intent.getLongExtra(EXTRA_SELECT_HANDLE, 0L)
        if (owner != 0L) NativeBridge.nativeMenuAudioEvent(owner, code)
    }
    private var debugTransitionPhase = -1

    // DifficultySkin stays in OpenTaiko's 1920x1080 logical space. Raster
    // density follows the display budget; native drawing stays off the UI thread.
    @Volatile private var renderWidth = 1920
    @Volatile private var renderHeight = 1080
    private var rasterWidth = 0
    private var rasterHeight = 0

    override fun attachBaseContext(base: android.content.Context) = super.attachBaseContext(NativeLanguage.wrap(base))

    private var renderedLanguage = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        renderedLanguage = NativeLanguage.tag(this)
        NativeLanguage.sync(this)
        NativeWindow.configureNoActivityTransitions(this)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback = android.window.OnBackInvokedCallback { handleBack() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                systemBackCallback!!,
            )
        }
        autoPlayEnabled = PlayOptionPreferences.autoPlay(
            this,
            intent.getBooleanExtra(EXTRA_AUTO_PLAY, false),
        )
        transitionFrame = MenuTransitionFrameStore.take()
        surface = SurfaceView(this)
        surface.holder.addCallback(SurfaceCallback())
        val root = android.widget.FrameLayout(this)
        root.isFocusableInTouchMode = true
        root.addView(
            surface,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        )
        transitionFrame?.let { frame ->
            transitionCover = android.widget.ImageView(this).apply {
                setImageBitmap(frame.bitmap)
                scaleType = if (NativeWindow.currentAspectMode() == StageAspectMode.STRETCH) {
                    android.widget.ImageView.ScaleType.FIT_XY
                } else {
                    android.widget.ImageView.ScaleType.FIT_CENTER
                }
                importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }.also { cover ->
                root.addView(
                    cover,
                    android.widget.FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.MATCH_PARENT,
                    ),
                )
            }
        }
        val drumView = TouchDrumView(
                this,
                ::handleDrumTouch,
            )
        drumView.outlineOnly = true
        drumView.describeOperation(NativeLanguage.text(this, "難易度。縁で選び、面で決定"))
        touchDrumView = drumView
        root.addView(
            drumView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        stageHost = NativeWindow.setStageContent(this, root)
        stageHost.addWindowOverlay(drumView)
        NativeChrome.settings(this, stageHost) {
            if (!curtainActive) startActivity(android.content.Intent(this, NativeSettingsActivity::class.java)
                .putExtra("fixedScrollBaseBpm",if(handle!=0L) NativeBridge.nativeDifficultyBaseBpm(handle).toFloat() else 0f))
        }
        root.requestFocus()

        val chartPath = intent.getStringExtra(EXTRA_CHART)
        if (chartPath.isNullOrEmpty()) {
            finish()
            return
        }
        if (BuildConfig.DEBUG) {
            android.util.Log.i("TjaDifficulty", "load chart=${java.io.File(chartPath).name}")
        }
        val skinDir = NativeStorageGate.screen(this, NativeStorageGate.Policy.CLOSE) {
            NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))
        } ?: return
        transitionSpeed = java.io.File(skinDir, "SkinConfig.ini").useLines { lines ->
            lines.map { it.substringBefore(';').trim().split('=', limit = 2) }
                .lastOrNull { it.size == 2 && it[0].trim() == "SongSelect_Difficulty_Transition_Speed" }
                ?.get(1)?.trim()?.toDoubleOrNull()?.takeIf { it.isFinite() && it in 0.25..8.0 } ?: 1.0
        }
        selectSceneFrameTimeNanos = intent.getLongExtra(EXTRA_SELECT_EPOCH, 0L).takeIf { it > 0L }
            ?: transitionFrame?.frameTimeNanos
            ?: (System.nanoTime() - DIFFICULTY_CARD_ENTRY_COMPLETE_MS.toLong() * 1_000_000L)
        transitionStartedAtNanos = selectSceneFrameTimeNanos
        selectHandle = intent.getLongExtra(EXTRA_SELECT_HANDLE, 0L)
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaSceneClock",
                "event=difficulty-create systemNs=${System.nanoTime()} selectEpochNs=$selectSceneFrameTimeNanos " +
                    "transitionCoverEpochNs=${transitionFrame?.frameTimeNanos}",
            )
        }
        // OpenTaiko keeps the song-select scene animating behind ctDifficultyIn,
        // so the retained select session is rasterized immediately instead of
        // holding the handed-off frame still while the chart session decodes.
        startSelectUnderlayRaster()
        // Keep the selected-song frame responsive while native PNG/TJA setup
        // runs. The difficulty JNI singleton is serialized with its matching
        // create/destroy operations so a cancelled launch cannot replace the
        // next Activity's session.
        beginLoadingAnimation()
        NATIVE_SESSION_EXECUTOR.execute {
            val loadStartNs = System.nanoTime()
            val createdHandle = NativeBridge.nativeCreateDifficultyFromChart(skinDir, chartPath)
            val preparedWidth = renderWidth
            val preparedHeight = renderHeight
            val loadingFrame = if (createdHandle != 0L) renderSongLoadingFrame(createdHandle, skinDir,
                preparedWidth, preparedHeight) else null
            val preparedTextures = if (loadingFrame != null) {
                val options = android.graphics.BitmapFactory.Options().apply { inScaled = false }
                arrayOf("Fade.png", "Bg.png", "Bg_Wait.png", "Plate.png", "Chara.png").map { name ->
                    android.graphics.BitmapFactory.decodeFile(java.io.File(skinDir, "Graphics/4_SongLoading/$name").path, options)
                        ?.apply { prepareToDraw() }
                }.toTypedArray().also {
                    NativeBridge.nativeFifoStartCommands(skinDir, 0f, preparedWidth, preparedHeight, FloatArray(60))
                }
            } else arrayOfNulls<Bitmap>(5)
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
                        val now = System.nanoTime()
                        if (underlayAnchorNanos != 0L && sceneVisibleStartedAtNanos == 0L) {
                            selectSceneFrameTimeNanos += (now - underlayAnchorNanos).coerceAtLeast(0L)
                            underlayAnchorNanos = now
                        }
                        preparedLoadingFrame = loadingFrame
                        curtainTextures = preparedTextures
                        curtainSkinDir = skinDir
                        check(NativeBridge.nativeDifficultySetPlayOptions(createdHandle,
                            PlayOptionPreferences.options(this@NativeDifficultyActivity, autoPlayEnabled)))
                        accepted.set(true)
                        val selectedCourse = intent.getIntExtra(EXTRA_SELECTED_COURSE, -1)
                        if (selectedCourse >= 5) {
                            NativeBridge.nativeDifficultySelectCourse(createdHandle, selectedCourse)
                        }
                        // Keep the song-decide epoch. Resetting it here restarts
                        // the source counters after every mobile asset decode.
                        if (selectHandle != 0L) {
                            check(NativeBridge.nativeDifficultyAttachSelect(
                                createdHandle,
                                selectHandle,
                                selectSceneFrameTimeNanos / 1_000_000.0,
                            ))
                        }
                        // The raster worker must never observe a standalone
                        // difficulty scene between creation and select attachment.
                        if (sceneVisibleStartedAtNanos == 0L) {
                            sceneVisibleStartedAtNanos = now
                            transitionStartedAtNanos = now
                            debugTransitionPhase = -1
                        }
                        handle = createdHandle
                        startRender()
                        if (selectedCourse >= 5) {
                            surface.post {
                                if (!activityDestroyed && !isFinishing && handle == createdHandle) {
                                    decide()
                                }
                            }
                        }
                    } else if (!activityDestroyed && createdHandle == 0L) {
                        finish()
                    }
                } finally {
                    resumed.countDown()
                }
            }
            resumed.await()
            if (!accepted.get() && createdHandle != 0L) {
                loadingFrame?.recycle()
                preparedTextures.forEach { it?.recycle() }
                NativeBridge.nativeDifficultyDestroy(createdHandle)
            }
        }
    }

    /** Rasterizes the retained select scene until the difficulty session owns
     *  the worker, so the scene never freezes between the two activities. */
    private fun startSelectUnderlayRaster() {
        if (rasterWorker != null || (selectHandle == 0L && transitionFrame == null)) return
        transitionFrame?.let { frame ->
            if (frame.width > 0 && frame.height > 0) {
                renderWidth = frame.width
                renderHeight = frame.height
            }
        }
        rasterWidth = renderWidth
        rasterHeight = renderHeight
        if (selectHandle == 0L) return
        underlayAnchorNanos = System.nanoTime()
        rasterWorker = createRasterWorker()
        requestedRefreshRateHz = NativeWindow.requestHighRefresh(window, null, "difficulty")?.requestedHz ?: 0f
        rasterWorker?.resume(selectSceneFrameTimeNanos)
    }

    private fun createRasterWorker(): NativeMenuRasterWorker =
        NativeMenuRasterWorker(
            screen = "difficulty",
            width = renderWidth,
            height = renderHeight,
            requestedHz = requestedRefreshRateHz,
            render = { output, frameTimeNanos ->
                renderDifficultyFrame(output, frameTimeNanos)
            },
            renderBitmap = { bitmap, frameTimeNanos ->
                renderDifficultyFrameBitmap(bitmap, frameTimeNanos)
            },
            onClosed = {},
        )

    /** Select-scene raster until the difficulty session exists, then the
     *  difficulty entry animation over the same absolute scene clock. */
    private fun renderDifficultyFrameBitmap(bitmap: Bitmap, frameTimeNanos: Long): Boolean =
        if (handle != 0L) {
            NativeBridge.nativeDifficultyRenderBitmap(
                handle,
                bitmap,
                renderWidth,
                renderHeight,
                elapsedTransitionMs(frameTimeNanos),
            ).also { if (it) logTransitionFrame(frameTimeNanos) }
        } else {
            NativeBridge.nativeSelectRenderBitmap(
                selectHandle,
                bitmap,
                renderWidth,
                renderHeight,
                menuSceneTimeMillis(selectSceneFrameTimeNanos, underlayElapsedMs(frameTimeNanos)),
            )
        }

    private fun renderDifficultyFrame(output: IntArray, frameTimeNanos: Long) {
        if (handle != 0L) {
            NativeBridge.nativeDifficultyRender(
                handle,
                output,
                renderWidth,
                renderHeight,
                elapsedTransitionMs(frameTimeNanos),
            )
            logTransitionFrame(frameTimeNanos)
        } else {
            NativeBridge.nativeSelectRender(
                selectHandle,
                output,
                renderWidth,
                renderHeight,
                menuSceneTimeMillis(selectSceneFrameTimeNanos, underlayElapsedMs(frameTimeNanos)),
            )
        }
    }

    private fun underlayElapsedMs(frameTimeNanos: Long): Double =
        if (underlayAnchorNanos == 0L) 0.0
        else (frameTimeNanos - underlayAnchorNanos).coerceAtLeast(0L) / 1_000_000.0

    private fun beginLoadingAnimation() {
        if (rendering) return
        rendering = true
        if (activityResumed) Choreographer.getInstance().postFrameCallback(this)
    }

    private fun startRender() {
        if (handle == 0L || !activityResumed || !surface.holder.surface.isValid) return
        if (sceneVisibleStartedAtNanos == 0L) {
            // Keep the selected-song frame's clock frozen during chart loading.
            // Difficulty transitions begin when their first live frame can appear.
            sceneVisibleStartedAtNanos = System.nanoTime()
            transitionStartedAtNanos = sceneVisibleStartedAtNanos
            debugTransitionPhase = -1
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaSceneClock",
                    "event=difficulty-visible systemNs=$sceneVisibleStartedAtNanos " +
                        "selectEpochNs=$selectSceneFrameTimeNanos",
                )
            }
        }
        val logical = IntArray(2)
        check(NativeBridge.nativeMenuResolution(handle, true, logical))
        stageHost.setDesignResolution(logical[0], logical[1])
        val raster = viewportRenderResolution(logical[0], logical[1], surface.width, surface.height)
        val existing = rasterWorker
        if (existing == null || rasterWidth != raster.first || rasterHeight != raster.second) {
            existing?.close()
            renderWidth = raster.first
            renderHeight = raster.second
            rasterWidth = renderWidth
            rasterHeight = renderHeight
            rasterWorker = createRasterWorker()
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaRefresh",
                    "screen=difficulty raster=${renderWidth}x$renderHeight viewport=${surface.width}x${surface.height}",
                )
            }
        }
        beginLoadingAnimation()
        frameRateMeter.reset()
        rasterWorker?.resume()
        // beginLoadingAnimation/onResume already own the one callback chain.
        // Posting again here redraws each vsync twice and consumes its budget.
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!rendering) return
        if (playOptionsVisible && handle != 0L) syncPlayOptions(frameTimeNanos)
        val workStartNanos = if (BuildConfig.DEBUG) System.nanoTime() else 0L
        val worker = rasterWorker
        if (surface.holder.surface.isValid) {
            worker?.let {
                it.request(frameTimeNanos)
            }
            val bmp = worker?.latestBitmap()
            val canvas = NativeWindow.lockFrameCanvas(surface.holder)
            if (canvas != null) {
                var gameTransitionReady = false
                var framePosted = false
                try {
                    canvas.drawColor(android.graphics.Color.BLACK)
                    val previous = transitionFrame
                    val transitionElapsedMs = elapsedTransitionMs(frameTimeNanos)
                    if (previous?.selectUnderlay == true) {
                        transitionBitmapPaint.alpha = 255
                        if (bmp != null) drawFittedBitmap(canvas, bmp, renderWidth, renderHeight)
                        else drawFittedBitmap(canvas, previous.bitmap, previous.width, previous.height)
                        if (bmp != null && transitionCover == null && transitionElapsedMs >= DIFFICULTY_SCENE_FADE_COMPLETE_MS) {
                            if (previous.ownsBitmap) NativeWindow.afterFrameCommit(surface) { previous.bitmap.recycle() }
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
                            if (previous != null && transitionCover == null && alpha >= 1f) {
                                if (previous.ownsBitmap) NativeWindow.afterFrameCommit(surface) { previous.bitmap.recycle() }
                                transitionFrame = null
                            }
                        } else if (previous == null) {
                            transitionBitmapPaint.alpha = 255
                        }
                    }
                    if (curtainActive) {
                        val counterMs = (frameTimeNanos - curtainStartNanos) / 1_000_000.0 * transitionSpeed
                        if (counterMs >= FIFO_FADE_OUT_END_MS) {
                            // Post the same covered loading scene that the next
                            // Activity receives. Starting it here used to skip
                            // the curtain and expose the difficulty scene for
                            // one frame before WindowManager completed the swap.
                            transitionBitmapPaint.alpha = 255
                            pendingLoadingFrame?.let {
                                drawFittedBitmap(canvas, it, renderWidth, renderHeight)
                            } ?: drawCurtainOverlay(canvas, FIFO_FADE_OUT_END_MS)
                            gameTransitionReady = true
                        } else if (counterMs >= FIFO_FADE_OUT_START_MS) {
                            drawCurtainOverlay(canvas, counterMs)
                        }
                    }
                } finally {
                    framePosted = runCatching { surface.holder.unlockCanvasAndPost(canvas) }.isSuccess
                }
                if (framePosted && bmp != null && transitionCover != null && !transitionCoverCommit.pending) {
                    val cover = transitionCover
                    val ticket = transitionCoverCommit.reserve()
                    NativeWindow.afterFrameCommit(surface) {
                        if (transitionCoverCommit.accepts(ticket) && transitionCover === cover && activityResumed && !activityDestroyed) {
                            cover?.let { (it.parent as? ViewGroup)?.removeView(it) }
                            transitionCover = null
                            if (BuildConfig.DEBUG) android.util.Log.i("TjaDifficulty", "entry cover removed after frame commit")
                        }
                        transitionCoverCommit.reset()
                    }
                }
                if (gameTransitionReady && framePosted) completeCurtainTransition()
            }
        }
        if (BuildConfig.DEBUG) {
            frameRateMeter.record(frameTimeNanos, requestedRefreshRateHz, System.nanoTime() - workStartNanos)?.let {
                logScreenFrameWindow(if (curtainActive) "difficulty-confirmed" else "difficulty", it)
            }
        }
        if (rendering) Choreographer.getInstance().postFrameCallback(this)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        return true
    }

    private fun handleDrumTouch(event: MotionEvent, kind: Int): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) handlePad(kind)
        return true
    }

    private fun handlePad(kind: Int) {
        if (!activityResumed || leaving || isFinishing || handle == 0L || curtainActive) return
        if (playOptionsVisible) {
            playOptionsInput(when (kind) { 0, 1 -> 4; 2 -> 0; else -> 1 })
            return
        }
        when (kind) {
            0, 1 -> decide()
            2 -> moveDifficultyCursor(-1)
            else -> moveDifficultyCursor(1)
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val pad = NativePlayerPreferences.keyKind(this, event.keyCode)
        if (pad != null && handle != 0L) {
            if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) handlePad(pad)
            return true
        }
        if (isNativeMenuNavigationKey(event.keyCode) && handle != 0L) {
            if (event.action == KeyEvent.ACTION_DOWN) return onKeyDown(event.keyCode, event)
            if (event.action == KeyEvent.ACTION_UP) return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        if (leaving || isFinishing || curtainActive) return true
        if (playOptionsVisible) {
            val command = when (keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT -> 0
                KeyEvent.KEYCODE_DPAD_RIGHT -> 1
                KeyEvent.KEYCODE_DPAD_UP -> 2
                KeyEvent.KEYCODE_DPAD_DOWN -> 3
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> 4
                KeyEvent.KEYCODE_ESCAPE -> 5
                else -> -1
            }
            if (command >= 0) { playOptionsInput(command); return true }
            return super.onKeyDown(keyCode, event)
        }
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
            KeyEvent.KEYCODE_MENU -> {
                openPlayOptions()
                return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    // API 33+ uses the registered OnBackInvokedCallback; retain the legacy fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Suppress("DEPRECATION")
    @Deprecated("Legacy back fallback; the API 33+ callback is registered separately")
    override fun onBackPressed() {
        handleBack()
    }

    private fun handleBack() {
        if (curtainActive) return
        if (playOptionsVisible) playOptionsInput(5) else returnToSelection()
    }

    private fun returnToSelection(audioEvent: Int = 5) {
        if (leaving || isFinishing || curtainActive) return
        leaving = true
        menuAudioEvent(0)
        menuAudioEvent(audioEvent)
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
        publishSelectionReturnFrame()
        NativeWindow.finishWithoutTransition(this)
    }

    private fun publishSelectionReturnFrame() {
        val selectHandle = intent.getLongExtra(EXTRA_SELECT_HANDLE, 0L)
        if (selectHandle == 0L) return
        val width = transitionFrame?.width?.takeIf { it > 0 } ?: renderWidth
        val height = transitionFrame?.height?.takeIf { it > 0 } ?: renderHeight
        if (width <= 0 || height <= 0) return
        val bitmap = createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val nowNanos = System.nanoTime()
        val sceneElapsedNanos = if (sceneVisibleStartedAtNanos > 0L) {
            (nowNanos - sceneVisibleStartedAtNanos).coerceAtLeast(0L)
        } else {
            0L
        }
        val frameTimeNanos = selectSceneFrameTimeNanos + sceneElapsedNanos
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaSceneClock",
                "event=difficulty-return systemNs=$nowNanos visibleStartNs=$sceneVisibleStartedAtNanos " +
                    "visibleElapsedNs=$sceneElapsedNanos selectEpochNs=$selectSceneFrameTimeNanos " +
                    "returnFrameNs=$frameTimeNanos",
            )
        }
        val rendered = runCatching {
            NativeBridge.nativeSelectRenderBitmap(
                selectHandle,
                bitmap,
                width,
                height,
                frameTimeNanos / 1_000_000.0,
            )
        }.getOrDefault(false)
        if (rendered) {
            MenuTransitionFrameStore.publish(
                bitmap,
                frameTimeNanos,
                width,
                height,
                selectUnderlay = true,
            )
            if (BuildConfig.DEBUG) {
                android.util.Log.i("TjaDifficulty", "selection return frame published=${width}x$height")
            }
        }
        bitmap.recycle()
    }

    private fun openPlayOptions() {
        if (curtainActive || handle == 0L) return
        playOptionsVisible = NativeBridge.nativeDifficultyPlayOptionsInput(handle, 6,
            elapsedTransitionMs(System.nanoTime()))
    }

    private fun playOptionsInput(command: Int) {
        if (NativeBridge.nativeDifficultyPlayOptionsInput(handle, command,
                elapsedTransitionMs(System.nanoTime()))) {
            menuAudioEvent(if (command >= 4) 6 else 4)
        }
    }

    private fun syncPlayOptions(frameTimeNanos: Long) {
        val state = NativeBridge.nativeDifficultyPlayOptionsState(handle, elapsedTransitionMs(frameTimeNanos))
        if (!state.startsWith("0;")) return
        playOptionsVisible = false
        val encoded = state.substringAfter(';')
        PlayOptionPreferences.saveOptions(this, encoded)
        menuAudio.refreshSettings(selectHandle)
        NativeStorageGate.action(this) {
            val root = NativeStorageGate.require(this)
            NativeContent.choices(root, "HitSounds").getOrNull(encoded.split(',')[10].toInt())?.let {
                NativeContent.select(root, "HitSounds", it.id)
                if (BuildConfig.DEBUG) android.util.Log.i("TjaPlayOptions", "hitSound=${it.id} options=$encoded")
            }
        }
        autoPlayEnabled = PlayOptionPreferences.autoPlay(this)
        intent.putExtra(EXTRA_AUTO_PLAY, autoPlayEnabled)
    }

    private fun decide() {
        if (leaving || isFinishing || curtainActive || handle == 0L) return
        val decideStarted = System.nanoTime()
        if (playOptionsVisible) { playOptionsInput(4); return }
        val course = NativeBridge.nativeDifficultyDecide(handle, elapsedTransitionMs(System.nanoTime()))
        when (course) {
            NativeBridge.DIFFICULTY_BACK -> {
                returnToSelection(6)
                return
            }
            NativeBridge.DIFFICULTY_OPTIONS -> {
                menuAudioEvent(6)
                openPlayOptions()
                return
            }
        }
        val chart = intent.getStringExtra(EXTRA_CHART)
        if (course < 0 || chart.isNullOrEmpty()) return
        // 遷移先のゲームに渡すスキン。保存先が使えなければ、ゲームは開かず案内する。
        val skinPath = NativeStorageGate.optional<String?>(null) {
            intent.getStringExtra(EXTRA_SKIN) ?: NativeSkin.ensure(this)
        }
        if (skinPath == null) {
            NativeStorageGate.notifyUnavailable(this)
            return
        }
        menuAudioEvent(2)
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
        val loadingMeta = NativeBridge.nativeDifficultySongMeta(handle).orEmpty()
        // C# builds the game stage under the song-loading door (OpenTaiko.cs:502-518,
        // CStageTransition.cs:185-288): warm the gameplay skin while the curtain runs.
        if (SelloadTuning.enabled(this)) {
            NativeBridge.nativePrefetchGameSkin(
                skinPath,
                chart,
                intent.getStringExtra(EXTRA_AUDIO).orEmpty(),
                NativePlayerPreferences.notesPack(this),
                NativePlayerPreferences.judgesPack(this),
            )
            SkinBitmapPrefetch.start(skinPath, course)
        }
        val next = intent.apply {
            putExtra("loadingSongMeta", loadingMeta)
            putExtra(NativeGameActivity.EXTRA_SKIN, skinPath)
            setClass(this@NativeDifficultyActivity, NativeGameActivity::class.java)
            putExtra(NativeGameActivity.EXTRA_CHART, chart)
            putExtra(NativeGameActivity.EXTRA_COURSE, course)
            putExtra(
                NativeGameActivity.EXTRA_COURSE_LEVEL,
                runCatching { NativeBridge.nativeDifficultyCourseLevel(handle, course) }
                    .getOrDefault(-1),
            )
            putExtra(NativeGameActivity.EXTRA_TRAINING, PlayOptionPreferences.training(this@NativeDifficultyActivity))
            putExtra(NativeGameActivity.EXTRA_AUTO_PLAY, autoPlayEnabled)
            intent.getStringExtra(EXTRA_AUDIO)?.let { putExtra(NativeGameActivity.EXTRA_AUDIO, it) }
        }
        // OpenTaiko's CActFIFOStart FadeOut: the scene keeps animating for
        // 2580 ms, the song-loading curtain closes over it (doFrame), and the
        // finished curtain hands the static loading scene to the game stage.
        val loadingFrame = preparedLoadingFrame
        preparedLoadingFrame = null
        if (loadingFrame == null) {
            leaving = true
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
        pendingGameIntent = next
        pendingLoadingFrame = loadingFrame
        frameRateMeter.reset()
        if (BuildConfig.DEBUG) android.util.Log.i("TjaStageBoundary", "difficultyConfirmed workMs=${(System.nanoTime()-decideStarted)/1_000_000.0} uptimeMs=${android.os.SystemClock.uptimeMillis()}")
    }

    /** Renders the skin's 4_SongLoading scene with the chosen song's titles. */
    private fun renderSongLoadingFrame(handle: Long, skinDir: String, renderWidth: Int, renderHeight: Int): Bitmap? {
        if (handle == 0L || renderWidth <= 0 || renderHeight <= 0) return null
        val meta = runCatching { NativeBridge.nativeDifficultySongMeta(handle) }.getOrNull()
            ?: return null
        val parts = meta.split('\t')
        val title = parts.getOrElse(0) { "" }
        val subtitle = parts.getOrElse(1) { "" }
        if (title.isEmpty() && subtitle.isEmpty()) return null
        val bitmap = runCatching {
            createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }.getOrNull() ?: return null
        val drawn = runCatching {
            NativeBridge.nativeRenderSongLoadingBitmap(skinDir, title, subtitle, bitmap, renderWidth, renderHeight)
        }.getOrDefault(false)
        return if (drawn) bitmap else bitmap.also { it.recycle() }.let { null }
    }

    /** Composites the closing CActFIFOStart curtain over the live scene. */
    private fun drawCurtainOverlay(canvas: android.graphics.Canvas, counterMs: Double) {
        val skinDir = curtainSkinDir ?: return
        val count = NativeBridge.nativeFifoStartCommands(skinDir, counterMs.toFloat(), renderWidth, renderHeight, curtainCommands)
        val supported = count in 0..6 && (0 until count).all { curtainTextures.getOrNull(curtainCommands[it * 10].toInt()) != null }
        if (supported) {
            rasterViewport.update(canvas.width, canvas.height, renderWidth, renderHeight)
            canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                for (index in 0 until count) {
                    val start = index * 10
                    val values = curtainCommands
                    val bitmap = curtainTextures[values[start].toInt()] ?: continue
                    curtainSource.set(values[start + 1].toInt(), values[start + 2].toInt(),
                        (values[start + 1] + values[start + 3]).toInt(), (values[start + 2] + values[start + 4]).toInt())
                    curtainDestination.set(values[start + 5], values[start + 6],
                        values[start + 5] + values[start + 7], values[start + 6] + values[start + 8])
                    curtainOverlayPaint.alpha = (values[start + 9] * 255f).toInt().coerceIn(0, 255)
                    canvas.drawBitmap(bitmap, curtainSource, curtainDestination, curtainOverlayPaint)
                }
            }
            return
        }
        val overlay = curtainOverlay ?: createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
            .also { curtainOverlay = it }
        val drawn = runCatching {
            NativeBridge.nativeRenderFifoStartBitmap(skinDir, counterMs.toFloat(), overlay, renderWidth, renderHeight)
        }.getOrDefault(false)
        if (drawn) {
            drawFittedBitmap(canvas, overlay, renderWidth, renderHeight)
        }
    }

    /** Hands the static loading scene to NativeGameActivity (CStage曲読み込み). */
    private fun completeCurtainTransition() {
        rendering = false
        curtainActive = false
        if (BuildConfig.DEBUG) {
            android.util.Log.i("TjaStage", "stage=loading coveredFramePosted=true uptimeMs=${android.os.SystemClock.uptimeMillis()}")
        }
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
        curtainTextures.forEach { it?.recycle() }
        curtainTextures = arrayOfNulls(5)
        NativeWindow.finishWithoutTransition(this)
    }

    private fun moveDifficultyCursor(delta: Int) {
        if (NativeBridge.nativeDifficultyMove(handle, delta, elapsedTransitionMs(System.nanoTime()))) {
            // OpenTaiko's difficulty select steps with Skip.ogg (diffselect.lua), not Change.ogg (code 4).
            menuAudioEvent(12)
        }
    }

    override fun onPause() {
        transitionCoverCommit.reset()
        menuAudio.pause()
        super.onPause()
        activityResumed = false
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
    }

    override fun onResume() {
        super.onResume()
        if (renderedLanguage != NativeLanguage.tag(this)) { recreate(); return }
        if (::stageHost.isInitialized) stageHost.setAspectMode(NativeWindow.aspectMode(this))
        if (handle != 0L && !curtainActive) {
            autoPlayEnabled = PlayOptionPreferences.autoPlay(this)
            NativeBridge.nativeDifficultySetPlayOptions(handle, PlayOptionPreferences.options(this))
        }
        touchDrumView?.refreshIllustrationSettings()
        activityResumed = true
        menuAudio.resume(intent.getLongExtra(EXTRA_SELECT_HANDLE, 0L))
        requestHighRefresh(surface.holder.surface.takeIf { it.isValid })
        if (rendering) Choreographer.getInstance().postFrameCallback(this)
        startRender()
    }

    override fun onDestroy() {
        // onPause releases audio; this Activity may be destroyed after selection has resumed the shared player.
        activityDestroyed = true
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            systemBackCallback = null
        }
        super.onDestroy()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
        if (handle != 0L) {
            val renderHandle = handle
            handle = 0
            rasterWorker?.close()
            NATIVE_SESSION_EXECUTOR.execute {
                NativeBridge.nativeDifficultyDestroy(renderHandle)
            }
        } else {
            rasterWorker?.close()
        }
        transitionCover?.let { (it.parent as? ViewGroup)?.removeView(it) }
        transitionCover = null
        transitionFrame?.takeIf { it.ownsBitmap }?.bitmap?.recycle()
        transitionFrame = null
        pendingLoadingFrame?.recycle()
        pendingLoadingFrame = null
        preparedLoadingFrame?.recycle()
        preparedLoadingFrame = null
        curtainOverlay?.recycle()
        curtainOverlay = null
        pendingGameIntent = null
        curtainActive = false
        curtainTextures.forEach { it?.recycle() }
        curtainTextures = arrayOfNulls(5)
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
        (frameTimeNanos - transitionStartedAtNanos).coerceAtLeast(0L) / 1_000_000.0 * transitionSpeed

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
        rasterViewport.update(canvas.width, canvas.height, width, height)
        canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
            canvas.drawBitmap(bitmap, 0f, 0f, transitionBitmapPaint)
        }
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
        const val EXTRA_SELECTED_COURSE = "difficultySelectedCourse"
        private const val DIFFICULTY_SCENE_FADE_START_MS = 1255.0
        private const val DIFFICULTY_SCENE_FADE_COMPLETE_MS = 1510.0
        private const val DIFFICULTY_CARD_ENTRY_COMPLETE_MS = 1935.0

        // OpenTaiko CActFIFOStart FadeOut: the select screen holds for 2580 ms,
        // then the curtain closes until the 3580 ms counter completes.
        private const val FIFO_FADE_OUT_START_MS = 2580.0
        private const val FIFO_FADE_OUT_END_MS = 3580.0
    }
}
