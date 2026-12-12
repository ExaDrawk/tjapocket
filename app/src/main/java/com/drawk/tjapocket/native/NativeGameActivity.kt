@file:Suppress("PLATFORM_CLASS_MAPPED_TO_KOTLIN")

package com.drawk.tjapocket.native

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffColorFilter
import android.graphics.PorterDuffXfermode
import android.graphics.Rect
import android.graphics.RectF
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.SystemClock
import android.view.Choreographer
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.widget.ImageView
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import com.drawk.tjapocket.BuildConfig
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong
import androidx.core.graphics.createBitmap
import androidx.core.content.edit
import androidx.core.util.size
import androidx.core.view.isVisible
import androidx.core.graphics.withTranslation
import android.annotation.SuppressLint

/**
 * Rust-native gameplay screen (vertical slice). The Kotlin shell only moves
 * bytes: AudioTrack streams frames the Rust core mixes, a SurfaceView blits
 * frames the Rust core renders, and touches are forwarded with their
 * playhead time. All game state lives in the Rust session.
 */
class NativeGameActivity : Activity(), Choreographer.FrameCallback {
    internal var handle = 0L
    @Volatile internal var audioTrack: AudioTrack? = null
    @Volatile internal var drumAudio: NativeDrumAudio? = null
    internal val uiDrumCommands = FloatArray(256)
    internal val audioHeadClock = AudioHeadClock()
    @Volatile internal var audioHeadBaseFrames = 0L
    @Volatile internal var playing = false
    @Volatile internal var renderActive = false
    internal var paused = false
    internal var pausedByLifecycle = false
    internal var pausedByFocus = false
    internal var audioFocusRequest: AudioFocusRequest? = null
    internal var hasAudioFocus = false
    internal var pauseOverlay: PauseOverlayView? = null
    internal var loadingFinished = false
    internal val trainingStageBounds = RectF()
    internal var settingsChrome: android.view.View? = null
    internal val debugCleanCapture by lazy {
        BuildConfig.DEBUG && intent.getBooleanExtra(EXTRA_DEBUG_CLEAN_CAPTURE, false)
    }
    /// Debug builds: force the game language for this launch (`debugLanguage=ja`).
    internal val debugLanguage by lazy {
        if (!BuildConfig.DEBUG) null else intent.getStringExtra(EXTRA_DEBUG_LANGUAGE)?.trim()
            ?.lowercase()?.substringBefore('-')?.substringBefore('_')
            ?.takeIf { it in setOf("ja", "en", "ko", "zh", "ru") }
    }
    /// Log one `chartMs + exam counters` line per presented frame so frames can
    /// be paired with another build by chart time instead of by image.
    internal val debugPlaybackSync by lazy {
        BuildConfig.DEBUG && intent.getBooleanExtra(EXTRA_DEBUG_PLAYBACK_SYNC, false)
    }
    /// Pause the audio clock once it reaches this chart time (ms) and present a
    /// full frame of that instant, for deterministic comparison captures.
    internal val debugFreezeChartMs by lazy {
        if (BuildConfig.DEBUG) intent.getDoubleExtra(EXTRA_DEBUG_FREEZE_MS, 0.0) else 0.0
    }
    /// Debug builds: hold the result presentation clock at this many ms since
    /// the result appeared (`debugFreezeSceneMs`); negative keeps it live.
    internal val debugFreezeSceneMs by lazy {
        if (BuildConfig.DEBUG) intent.getDoubleExtra(EXTRA_DEBUG_FREEZE_SCENE_MS, -1.0) else -1.0
    }
    /// Debug builds: show one dan result page without the input sequence
    /// (`debugResultPage=summary|details`); null keeps the normal flow.
    internal val debugResultPage by lazy {
        if (!BuildConfig.DEBUG) null else when (intent.getStringExtra(EXTRA_DEBUG_RESULT_PAGE)?.trim()?.lowercase()) {
            "summary", "verdict", "1" -> 1
            "details", "detail", "2" -> 2
            else -> null
        }
    }
    /// Debug builds: name the skin's background preset (`debugBackgroundPreset`,
    /// e.g. `Winter`) so a capture reproduces the PC's random seasonal pick.
    internal val debugBackgroundPreset by lazy {
        if (!BuildConfig.DEBUG) null else intent.getStringExtra(EXTRA_DEBUG_BACKGROUND_PRESET)?.trim()?.takeIf { it.isNotEmpty() }
    }
    internal var debugFreezeHandled = false
    internal var pauseChrome: android.view.View? = null
    internal var pauseButton: PauseButtonView? = null
    internal var touchDrum: TouchDrumView? = null
    internal val mainHandler = Handler(Looper.getMainLooper())
    internal var loadingTransitionFrame: MenuTransitionFrame? = null
    internal var retryLoadingFrame: MenuTransitionFrame? = null
    internal var presentedGogoSplashMask = 0
    internal var loadingTransitionView: ImageView? = null
    internal var loadingTransitionReleasePending = false
    internal var resultTransitionCover: ImageView? = null
    @Volatile internal var activityDestroyed = false
    internal var audioRate = 0
    internal var audioWriteBlockFrames = AUDIO_BLOCK_FRAMES
    internal var audioMinBuffer = 0
    internal var frameBitmaps: Array<Bitmap>? = null
    internal var laneBitmaps: Array<Bitmap>? = null
    internal var backgroundSpriteBitmaps: Array<Bitmap?> = emptyArray()
    internal var backgroundSpriteSourceScaleX = FloatArray(0)
    internal var backgroundSpriteSourceScaleY = FloatArray(0)
    internal val spriteYellowTint = PorterDuffColorFilter(
        0xFFFFFF00.toInt(),
        PorterDuff.Mode.MULTIPLY,
    )
    internal val spriteTintFilters = android.util.SparseArray<PorterDuffColorFilter>().apply {
        put(0xFFFFFF00.toInt(), spriteYellowTint)
    }
    /** Composites an additive layer onto the layers below: dst + premultiplied src. */
    internal val additiveLayerPaint = Paint().apply {
        xfermode = PorterDuffXfermode(PorterDuff.Mode.ADD)
    }
    // Written by the sprite collector for each frame before it is published; read on the UI thread.
    @Volatile internal var additiveUnderlayPresent = false
    @Volatile internal var additiveNotesPresent = false

    internal fun scanAdditivePresence(commands: FloatArray, count: Int) {
        var underlay = false
        var notes = false
        for (index in 0 until count) {
            val base = index * noteSpriteStride
            val slot = commands[base].roundToInt()
            if (isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)) continue
            if (!isAdditiveSpriteCommand(commands, base)) continue
            if (isGameplayLaneUnderlaySlot(slot)) underlay = true else notes = true
            if (underlay && notes) break
        }
        additiveUnderlayPresent = underlay
        additiveNotesPresent = notes
    }

    /** An additive layer is composited only while the current frame has sprites for it. */
    internal fun updateAdditiveLayerVisibility() {
        // The GPU surface draws every layer itself; the CPU sprite views are
        // hidden while it presents.
        if (gameGpuActive) {
            gpuAdditiveUnderlayView.visibility = android.view.View.GONE
            gpuAdditiveNotesView.visibility = android.view.View.GONE
            return
        }
        gpuAdditiveUnderlayView.visibility =
            if (hardwareSpriteMode && additiveUnderlayPresent) android.view.View.VISIBLE else android.view.View.GONE
        gpuAdditiveNotesView.visibility =
            if (hardwareSpriteMode && additiveNotesPresent) android.view.View.VISIBLE else android.view.View.GONE
    }
    internal val spriteBlendXferModes = arrayOf(
        null,
        PorterDuffXfermode(PorterDuff.Mode.ADD),
        PorterDuffXfermode(PorterDuff.Mode.MULTIPLY),
        null,
        PorterDuffXfermode(PorterDuff.Mode.SCREEN),
    )
    internal var notesBitmap: Bitmap? = null
    internal var endingTextures = emptyArray<EndingTexture>()
    internal var gpuWarmupPending = false
    @Volatile internal var gpuEndingEnabled = false
    internal var senoteBitmap: Bitmap? = null
    internal var senoteExtensionBitmap: Bitmap? = null
    internal var soulExplosionBitmap: Bitmap? = null
    internal var hitExplosionBitmap: Bitmap? = null
    internal var hitExplosionBigBitmap: Bitmap? = null
    internal var gogoFireBitmap: Bitmap? = null
    internal var gaugeSoulFireBitmap: Bitmap? = null
    internal var gaugeRainbowBitmaps = emptyArray<Bitmap>()
    internal var gaugeLineBitmap: Bitmap? = null
    internal var gogoSplashBitmap: Bitmap? = null
    internal var scoreRankPopupBitmap: Bitmap? = null
    internal var hitFaceBitmaps: Array<Bitmap?> = emptyArray()
    internal var presentedHitFaceMask = 0
    internal var presentedJudgeRowMask = 0
    internal var panelLabelsBitmap: Bitmap? = null
    internal var taikoHudBitmap: Bitmap? = null
    internal var taikoLabelsBitmap: Bitmap? = null
    internal var rollFrameBitmap: Bitmap? = null
    internal val presentedGaugeWidths = HashSet<Int>()
    internal val presentedRollSlots = HashSet<Int>()
    internal var fireworksBitmap: Bitmap? = null
    internal var balloonRainbowBitmap: Bitmap? = null
    internal var balloonFrameBitmap: Bitmap? = null
    internal var rollNumberBitmap: Bitmap? = null
    internal var balloonPuchiBitmap: Bitmap? = null
    internal var fuseBalloonFrameBitmap: Bitmap? = null
    internal var fuseBalloonNumberBitmap: Bitmap? = null
    internal var kusudamaNumberBitmap: Bitmap? = null
    internal var balloonBreakingBitmaps: Array<Bitmap?> = emptyArray()
    internal var balloonCharaBitmaps: Array<Bitmap?> = emptyArray()
    internal var kusudamaCharaBitmaps: Array<Bitmap?> = emptyArray()
    @Volatile internal var retainedGameplayStaticBitmap: Bitmap? = null
    internal var frameIsResult = BooleanArray(6)
    internal var frameIsEnding = BooleanArray(6)
    internal lateinit var endingBitmapView: EndingBitmapView
    @Volatile internal var resultLayerRaised = false
    internal var chipEffectBitmap: Bitmap? = null
    internal var gogoLaneBitmap: Bitmap? = null
    internal var laneFlashBitmaps: Array<Bitmap?> = emptyArray()
    internal var laneFrameBitmap: Bitmap? = null
    internal var laneMainBitmap: Bitmap? = null
    internal var compatibilityBitmaps: Array<Bitmap?> = emptyArray()
    internal var branchBitmaps: Array<Bitmap?> = emptyArray()
    internal var presentedBranchRoute = -1
    internal var laneSubBitmap: Bitmap? = null
    internal var gaugeBaseBitmap: Bitmap? = null
    internal var gaugeFillBitmap: Bitmap? = null
    internal var gaugeClearBitmap: Bitmap? = null
    internal var gaugeSoulBitmap: Bitmap? = null
    internal var taikoDonFlashBitmap: Bitmap? = null
    internal var taikoKaFlashBitmap: Bitmap? = null
    internal var scoreBitmap: Bitmap? = null
    internal var scoreAddBitmap: Bitmap? = null
    internal var comboBitmap: Bitmap? = null
    internal var comboBigBitmap: Bitmap? = null
    internal var comboMidiumBitmap: Bitmap? = null
    internal var comboHugeBitmap: Bitmap? = null
    internal var comboTextBitmap: Bitmap? = null
    internal var comboGuide0Bitmap: Bitmap? = null
    internal var comboGuide1Bitmap: Bitmap? = null
    internal var comboGuide2Bitmap: Bitmap? = null
    internal var comboEffectBitmap: Bitmap? = null
    internal var judgePopupBitmap: Bitmap? = null
    internal var mineBitmap: Bitmap? = null
    internal var swapBitmap: Bitmap? = null
    internal var adlibBitmap: Bitmap? = null
    internal var kusudamaBitmap: Bitmap? = null
    internal var fuseRollBitmap: Bitmap? = null
    internal var barBitmap: Bitmap? = null

    // CActFIFOStart curtain textures (Graphics/4_SongLoading, slots 160..164).
    // A skin without them just skips the curtain; the GPU path stays active.
    internal var fifoFadeBitmap: Bitmap? = null
    internal var fifoBgBitmap: Bitmap? = null
    internal var fifoBgWaitBitmap: Bitmap? = null
    internal var fifoPlateBitmap: Bitmap? = null
    internal var fifoCharaBitmap: Bitmap? = null
    internal var noteSpriteStride = 0
    internal var laneNoteSprites = Array(3) { FloatArray(0) }
    internal var cachedBackgroundSpriteCommands = FloatArray(0)
    internal var cachedBackgroundSpriteCount = 0
    internal var hardwareSpriteFrames: HardwareSpriteFramePool? = null
    internal var backgroundSpriteFrames: HardwareSpriteFramePool? = null
    internal var pendingHardwareSpriteFrame: HardwareSpriteFramePool.Slot? = null
    @Volatile internal var hardwareSpriteMode = false
    @Volatile internal var backgroundSpriteCollectionEnabled = false
    @Volatile internal var gpuBackgroundMode = false
    @Volatile internal var gpuBackgroundModeRequested = false
    @Volatile internal var gpuBackgroundModeKnown = false
    internal var hardwareSpriteFallbackRequired = false
    @Volatile internal var hardwareSpriteFailureLogged = false
    internal val laneNoteCounts = IntArray(3)
    internal var gpuNotesLogged = false
    internal var presentedHitEffectMask = 0
    internal var presentedGaugeFireMask = 0
    internal var presentedFifoMask = 0
    internal var spriteDiagnosticsEnabled = false
    internal val judgeBarDiagnosticCommands = FloatArray(64 * 16)
    internal var lastJudgeBarDiagnosticNs = 0L
    internal val spriteTextureCounts = IntArray(168)
    internal val noteSpriteSourceRects = if (BuildConfig.DEBUG) IntArray(64 * 4) else IntArray(0)
    internal var noteSpriteSourceRectCount = 0
    internal var spriteDiagnosticFrames = 0
    internal val laneStageTimesNs = LongArray(13)
    internal val laneStageSamplesNs = Array(14) { LongArray(128) }
    internal var laneStageSampleCount = 0
    internal val gpuNoteDrawCostNs = LongArray(128)
    internal var gpuNoteDrawCostCount = 0
    internal val gpuNoteFrameDeltasUs = LongArray(128)
    internal var gpuNoteFrameDeltaCount = 0
    internal var lastGpuNoteFrameNs = 0L
    @Volatile internal var lastContinuousGpuNoteFrameNs = 0L
    internal val doFrameCostNs = LongArray(128)
    internal var doFrameCostCount = 0
    internal val spriteCollectCostNs = LongArray(128)
    internal var spriteCollectCostCount = 0
    internal var spriteCollectCount = 0L
    internal var renderChoreographer: Choreographer? = null
    @Volatile internal var hardwareSpriteCollectorThread: Thread? = null
    @Volatile internal var hardwareSpriteCollectorActive = false
    @Volatile internal var rasterThread: Thread? = null
    @Volatile internal var rasterActive = false
    internal var backgroundBitmaps: Array<Bitmap>? = null
    internal var characterBitmaps: Array<Bitmap>? = null
    @Volatile internal var backgroundFallbackBitmap: Bitmap? = null
    @Volatile internal var backgroundRasterThread: Thread? = null
    @Volatile internal var backgroundRasterActive = false
    @Volatile internal var laneRasterThread: Thread? = null
    @Volatile internal var laneRasterActive = false
    internal val frameLock = java.lang.Object()
    internal val backgroundFrameLock = java.lang.Object()
    internal val laneFrameLock = java.lang.Object()
    internal val hardwareSpriteRequestLock = java.lang.Object()
    internal val audioTrackLock = java.lang.Object()
    internal val rasterWorkerEpoch = RenderWorkerEpoch()
    internal val backgroundWorkerEpoch = RenderWorkerEpoch()
    internal val laneWorkerEpoch = RenderWorkerEpoch()
    // Each raster worker consumes the newest display-vsync request rather
    // than sleeping against a guessed refresh interval. Requests coalesce if
    // a worker misses a deadline, so stale frames never build up in a queue.
    internal var foregroundFrameRequest = 0L
    internal var backgroundFrameRequest = 0L
    internal var laneFrameRequest = 0L
    internal val laneRasterRateGate = RefreshRateGate(maxRateHz = 144f)
    internal val backgroundRasterRateGate = RefreshRateGate(maxRateHz = 144f)
    internal var hardwareSpriteRequest = 0L
    internal var displayedFrame = -1
    internal var readyFrame = -1
    internal var inFlightFrame = -1
    internal var frameRenderCostNs = LongArray(3)
    internal var retiredFrameIndices = RetiredFrameIndices(0)
    internal var resultRasterResizeGeneration = 0L
    internal var backgroundDisplayedFrame = -1
    internal var backgroundReadyFrame = -1
    internal val backgroundActorsOnly = BooleanArray(3)
    internal var backgroundInFlightFrame = -1
    internal var laneDisplayedFrame = -1
    internal var laneReadyFrame = -1
    internal var laneInFlightFrame = -1
    internal lateinit var surface: SurfaceView
    internal lateinit var backgroundBitmapView: BackgroundBitmapView
    internal lateinit var backgroundTextureView: android.view.TextureView
    internal var backgroundSurface: android.view.Surface? = null
    internal lateinit var staticForegroundBitmapView: StaticForegroundBitmapView
    internal lateinit var gpuLaneUnderlayView: GpuLaneUnderlayView
    internal lateinit var gpuNotesView: GpuNotesView
    // Additive (blend 1) sprites live in their own hardware layers so the
    // platform adds them onto the composited layers below, as C# ADD does.
    internal lateinit var gpuAdditiveUnderlayView: GpuLaneUnderlayView
    internal lateinit var gpuAdditiveNotesView: GpuNotesView
    internal lateinit var laneBitmapView: LaneBitmapView
    internal lateinit var root: android.widget.FrameLayout
    internal lateinit var stageHost: NativeStageHost
    internal val rootInitialized: Boolean get() = ::root.isInitialized

    // ---- GPU present path of the whole gameplay composition (default on) ----
    /** The view that presents the complete composition on one GPU surface. */
    internal var gameGpuSurface: SurfaceView? = null
    /**
     * Whether gameplay presents on a window surface. The CPU layers are the
     * default; the GPU surface is used only when requested (`gpuPresent`), and a
     * failed attach keeps the screen on the CPU layers for the rest of its life
     * ([LuaPresentGate]). Training keeps the CPU layers.
     */
    internal val gamePresent: LuaPresentGate by lazy {
        LuaPresentGate(
            gameplayGpuRequested(
                gpuExtra = intent.getBooleanExtra(EXTRA_GPU_PRESENT, false),
                gpuMarker = java.io.File(filesDir, GPU_PRESENT_MARKER).isFile,
                cpuExtra = intent.getBooleanExtra(EXTRA_CPU_PRESENT, false),
                cpuMarker = java.io.File(filesDir, CPU_PRESENT_MARKER).isFile,
                training = trainingEnabled,
            ),
        )
    }
    /**
     * The result composition is recorded with the same `render_gpu` the gameplay
     * path uses, so it can present on the single GPU surface even when gameplay
     * chose the CPU layers. A failed attach falls back to the CPU result raster.
     */
    internal val resultPresent: LuaPresentGate by lazy {
        LuaPresentGate(
            !trainingEnabled &&
                !intent.getBooleanExtra(EXTRA_RESULT_CPU_PRESENT, false) &&
                !java.io.File(filesDir, RESULT_CPU_PRESENT_MARKER).isFile,
        )
    }
    /** Whether the GPU present loop is serving the result screen. */
    @Volatile internal var gameGpuResultMode = false
    /** The result's GPU surface missed its first 3 s: keep the CPU raster and try again when the surface arrives. */
    internal var resultGpuAwaitingSurface = false
    /** A retried GPU surface must come to the front after its first drawn frame (the bitmap is in front until then). */
    @Volatile internal var resultGpuNeedsFront = false
    internal val gameGpuLock = java.lang.Object()
    internal var gameGpuWindowSurface: android.view.Surface? = null
    internal var gameGpuSurfaceWidth = 0
    internal var gameGpuSurfaceHeight = 0
    @Volatile internal var gameGpuAttached = false
    @Volatile internal var gameGpuRunning = false
    @Volatile internal var gameGpuActive = false
    internal var gameGpuThread: Thread? = null
    internal var gameGpuDetachPending = false
    internal var gameGpuAppliedWidth = 0
    internal var gameGpuAppliedHeight = 0
    internal var gameGpuTicks = 0L
    internal var gameGpuSeenTicks = 0L

    internal var renderWidth = 1280
    internal var renderHeight = 720
    internal var configuredRenderWidth = renderWidth
    internal var configuredRenderHeight = renderHeight
    internal var sessionLeadInMs = 2000.0
    internal var sessionNoteOffsetMs = 0
    internal var resolutionX = 1920f
    internal var resolutionY = 1080f
    // OpenTaiko actors may draw anywhere in the authored skin viewport.
    internal val laneCropTopLogical = 0f
    internal var laneCropBottomLogical = resolutionY
    // Both OpenTaiko Script.lua halves are animated. Keep the complete
    // background in its own normal View so the retained foreground surface
    // cannot freeze the upper scroll while the lower half keeps moving.
    internal val backgroundCropTopLogical = 0f
    internal var drumCx = 960f
    internal var drumCy = 1030f
    internal var drumRadius = 434.5f
    internal var drumOpacity = 0.22f
    internal var drumInnerRatio = 0.95f
    internal var backCallback: OnBackInvokedCallback? = null

    internal fun renderScale(): Float = minOf(renderWidth / resolutionX, renderHeight / resolutionY)

    internal fun laneCropTopPx(): Int = (laneCropTopLogical * renderScale()).roundToInt()

    internal fun laneCropHeightPx(): Int =
        ((laneCropBottomLogical - laneCropTopLogical) * renderScale()).roundToInt().coerceAtLeast(1)

    internal fun backgroundCropTopPx(): Int =
        (backgroundCropTopLogical * renderScale()).roundToInt()

    internal fun backgroundCropHeightPx(): Int =
        ((resolutionY - backgroundCropTopLogical) * renderScale()).roundToInt().coerceAtLeast(1)

    internal val backgroundRasterScale = 1f

    internal fun backgroundRasterPx(value: Int): Int =
        if (value <= 0) 0 else (value * backgroundRasterScale).roundToInt().coerceAtLeast(1)

    internal fun backgroundRasterWidthPx(): Int = backgroundRasterPx(renderWidth)

    internal fun backgroundRasterLogicalHeightPx(): Int = backgroundRasterPx(renderHeight)

    internal fun backgroundRasterCropTopPx(): Int = backgroundRasterPx(backgroundCropTopPx())

    internal fun backgroundRasterCropHeightPx(): Int = backgroundRasterPx(backgroundCropHeightPx())

    internal val audioFocusListener = AudioManager.OnAudioFocusChangeListener { change ->
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                hasAudioFocus = false
                pausedByFocus = true
                if (resultShown) synchronized(audioTrackLock) { audioTrack?.pause() }
                if (!paused && !resultShown) pausePlayback()
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                hasAudioFocus = true
                if (resultShown && pausedByFocus && !pausedByLifecycle) {
                    pausedByFocus = false
                    synchronized(audioTrackLock) { audioTrack?.play() }
                }
                if (pausedByFocus && !pausedByLifecycle && paused && !resultShown) {
                    pausedByFocus = false
                    resumePlayback()
                }
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> Unit
        }
    }

    internal fun requestAudioFocus(): Boolean {
        val manager = getSystemService(AudioManager::class.java) ?: return false
        val granted = if (Build.VERSION.SDK_INT >= 26) {
            val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_GAME)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build()
                )
                .setOnAudioFocusChangeListener(audioFocusListener)
                .build()
            audioFocusRequest = request
            manager.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        } else {
            @Suppress("DEPRECATION")
            manager.requestAudioFocus(
                audioFocusListener,
                AudioManager.STREAM_MUSIC,
                AudioManager.AUDIOFOCUS_GAIN
            ) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        }
        hasAudioFocus = granted
        return granted
    }

    internal fun abandonAudioFocus() {
        val manager = getSystemService(AudioManager::class.java) ?: return
        if (Build.VERSION.SDK_INT >= 26) {
            audioFocusRequest?.let { manager.abandonAudioFocusRequest(it) }
            audioFocusRequest = null
        } else {
            @Suppress("DEPRECATION")
            manager.abandonAudioFocus(audioFocusListener)
        }
        hasAudioFocus = false
    }

    internal fun applyRenderSize(layoutIni: String) {
        var section = ""
        for (line in layoutIni.lineSequence()) {
            val t = line.trim()
            if (t.startsWith("[") && t.endsWith("]")) {
                section = t.substring(1, t.length - 1).trim()
                continue
            }
            if (section != "Gameplay" && section != "TjaPocket") continue
            when {
                t.startsWith("render_width=") -> configuredRenderWidth = t.substringAfter('=').trim().toIntOrNull() ?: configuredRenderWidth
                t.startsWith("render_height=") -> configuredRenderHeight = t.substringAfter('=').trim().toIntOrNull() ?: configuredRenderHeight
                t.startsWith("resolution_x=") -> resolutionX = t.substringAfter('=').trim().toFloatOrNull() ?: resolutionX
                t.startsWith("resolution_y=") -> resolutionY = t.substringAfter('=').trim().toFloatOrNull() ?: resolutionY
                t.startsWith("drum_cx=") -> drumCx = t.substringAfter('=').trim().toFloatOrNull() ?: drumCx
                t.startsWith("drum_cy=") -> drumCy = t.substringAfter('=').trim().toFloatOrNull() ?: drumCy
                t.startsWith("drum_radius=") -> drumRadius = t.substringAfter('=').trim().toFloatOrNull() ?: drumRadius
                t.startsWith("touch_drum_cx=") -> drumCx = t.substringAfter('=').trim().toFloatOrNull() ?: drumCx
                t.startsWith("touch_drum_cy=") -> drumCy = t.substringAfter('=').trim().toFloatOrNull() ?: drumCy
                t.startsWith("touch_drum_radius=") -> drumRadius = t.substringAfter('=').trim().toFloatOrNull() ?: drumRadius
                t.startsWith("touch_drum_opacity=") -> drumOpacity = t.substringAfter('=').trim().toFloatOrNull()?.coerceIn(0f, 1f) ?: drumOpacity
                t.startsWith("touch_drum_inner_ratio=") -> drumInnerRatio = t.substringAfter('=').trim().toFloatOrNull()?.coerceIn(0.1f, 1f) ?: drumInnerRatio
            }
        }
    }

    internal fun applyGameplayDisplaySettings(sessionHandle: Long) {
        val settings = FloatArray(6)
        check(NativeBridge.nativeGameplayDisplaySettings(sessionHandle, settings))
        check(settings.all { it.isFinite() } && settings[0] > 0f && settings[1] > 0f && settings[4] >= 0f)
        resolutionX = settings[0]
        resolutionY = settings[1]
        laneCropBottomLogical = resolutionY
        drumCx = settings[2]
        drumCy = settings[3]
        drumRadius = settings[4]
    }

    override fun attachBaseContext(base: android.content.Context) = super.attachBaseContext(NativeLanguage.wrap(base))

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // The game language (PC's Config.ini Lang) also applies when this
        // activity is started directly for a capture.
        NativeLanguage.sync(this, debugLanguage)
        NativePlayerPreferences.syncProfile(this)
        NativeWindow.configureNoActivityTransitions(this)
        loadingTransitionFrame = MenuTransitionFrameStore.take()
        if (BuildConfig.DEBUG && loadingTransitionFrame != null) {
            android.util.Log.i("TjaStage","stage=loading titleFrame=true uptimeMs=${SystemClock.uptimeMillis()}")
        }
        spriteDiagnosticsEnabled = BuildConfig.DEBUG && intent.getBooleanExtra(EXTRA_DEBUG_SPRITE_DIAGNOSTICS, false)
        noteSpriteStride = NativeBridge.nativeNoteSpriteFloatCount()
        check(noteSpriteStride >= 16) { "Rust note-sprite wire format is too small" }
        cachedBackgroundSpriteCommands = FloatArray(MAX_NOTE_SPRITES * noteSpriteStride)
        laneNoteSprites = Array(3) { FloatArray(MAX_NOTE_SPRITES * noteSpriteStride) }
        hardwareSpriteFrames = HardwareSpriteFramePool(MAX_NOTE_SPRITES * noteSpriteStride)
        backgroundSpriteFrames = HardwareSpriteFramePool(MAX_NOTE_SPRITES * noteSpriteStride)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        root = android.widget.FrameLayout(this)
        surface = SurfaceView(this)
        surface.holder.addCallback(SurfaceCallback())
        backgroundBitmapView = BackgroundBitmapView(this)
        root.addView(
            backgroundBitmapView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        backgroundTextureView = android.view.TextureView(this).apply {
            // The background is a complete opaque scene. Using an opaque
            // TextureView avoids normal-View invalidation throttling without
            // exposing the transparent SurfaceView black-layer bug.
            isOpaque = true
            visibility = android.view.View.GONE
            surfaceTextureListener = BackgroundTextureListener()
        }
        root.addView(
            backgroundTextureView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        staticForegroundBitmapView = StaticForegroundBitmapView(this)
        root.addView(
            staticForegroundBitmapView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuLaneUnderlayView = GpuLaneUnderlayView(this, additive = false)
        root.addView(
            gpuLaneUnderlayView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuAdditiveUnderlayView = GpuLaneUnderlayView(this, additive = true)
        root.addView(
            gpuAdditiveUnderlayView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        // The transparent lane TextureView that used to back the lane is gone.
        // It was labelled a lifecycle fallback but the raster thread drew into
        // it on every frame; on some devices a full-window transparent layer can
        // composite as an opaque black layer, which blacked out the game.
        // The retained lane path is the normal hardware bitmap View below.
        laneBitmapView = LaneBitmapView(this)
        root.addView(
            laneBitmapView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuNotesView = GpuNotesView(this, additive = false)
        root.addView(
            gpuNotesView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuAdditiveNotesView = GpuNotesView(this, additive = true)
        root.addView(
            gpuAdditiveNotesView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        endingBitmapView = EndingBitmapView(this)
        endingBitmapView.visibility = android.view.View.GONE
        root.addView(endingBitmapView, android.widget.FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        // On some devices a transparent SurfaceView/TextureView composites as an
        // opaque black layer; the lane is presented through the normal
        // hardware bitmap View so transparent pixels preserve the layers
        // below it. No unattached fallback SurfaceView is retained.
        val drum = TouchDrumView(this, ::onGameTouch, null,
            illustrationAllowed = { !debugCleanCapture },
            releaseHitAllowed = {
            canSubmitGameplayInput(playing,paused,resultShown,loadingTransitionView!=null)
        })
        // Until the notes start (and again on the result) the drum is a rim only.
        drum.outlineOnly = true
        drum.visibility = android.view.View.VISIBLE
        drum.describeOperation(NativeLanguage.text(this, "演奏。円の中を打つとドン、外を打つとカッ"))
        touchDrum = drum
        root.addView(
            drum,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuNotesView.bringToFront()
        gpuAdditiveNotesView.bringToFront()
        drum.bringToFront()
        endingBitmapView.bringToFront()
        if (gamePresent.useGpu) {
            // Above every CPU gameplay layer, below the drum and the controls:
            // the surface is the one place gameplay is drawn on the GPU.
            gameGpuSurface = SurfaceView(this).also { view ->
                view.holder.addCallback(GameGpuSurfaceCallback())
                root.addView(view, android.widget.FrameLayout.LayoutParams(-1, -1))
                view.bringToFront()
            }
            drum.bringToFront()
        }
        val button = PauseButtonView(this) {
            if (!paused && !resultShown) pausePlayback()
        }
        button.visibility = android.view.View.GONE
        if (!debugCleanCapture) pauseButton = button
        // Daijiro 3 keeps the compact pause affordance at the upper-left,
        // outside the lane and touch drum. Use physical dp so its hit target
        // remains stable across Pixel sizes.
        val buttonSize = dp(48)
        loadingTransitionFrame?.let { previous ->
            loadingTransitionView = ImageView(this).apply {
                setImageBitmap(previous.bitmap)
                scaleType = if (NativeWindow.currentAspectMode() == StageAspectMode.STRETCH) {
                    ImageView.ScaleType.FIT_XY
                } else {
                    ImageView.ScaleType.FIT_CENTER
                }
                importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }.also { image ->
                root.addView(
                    image,
                    android.widget.FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT,
                        ViewGroup.LayoutParams.MATCH_PARENT,
                    ),
                )
            }
            touchDrum?.bringToFront()
            pauseButton?.visibility = android.view.View.INVISIBLE
        }
        stageHost = NativeWindow.setStageContent(this, root)
        if (!debugCleanCapture) NativeFpsOverlay.install(this,80)
        // Window overlays never reserve space or shrink the fitted game.
        // The drum shares the actual game bounds, including input.
        (drum.parent as? ViewGroup)?.removeView(drum)
        stageHost.addView(drum,android.widget.FrameLayout.LayoutParams(-1,-1))

        val pauseLayer = NativeChrome.ChromeSlot(this, NativeChrome.Corner.TOP_START, dp(16))
        pauseChrome = pauseLayer
        pauseLayer.addView(button, android.widget.FrameLayout.LayoutParams(buttonSize, buttonSize))
        stageHost.addWindowOverlay(pauseLayer)
        if (!debugCleanCapture) settingsChrome = NativeChrome.settings(this, stageHost) {
            if (handle != 0L && (paused || resultShown || !playing)) startActivity(android.content.Intent(this, NativeSettingsActivity::class.java)
                .putExtra("fixedScrollBaseBpm",NativeBridge.nativeSongBaseBpm(handle).toFloat()))
        }
        // Orientation is applied after setContentView on Android. Re-read the
        // rotated display here; the early onCreate query can still describe
        // the portrait 60 Hz mode and accidentally pin the game there.
        root.post { requestHighRefresh(null) }
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            backCallback = OnBackInvokedCallback { handleBack() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                backCallback!!
            )
        }

        startSessionInitialization()
    }


    /** Copies the bundled OpenTaiko skin assets to filesDir once. Extraction
     *  goes through a temp dir and is renamed atomically so an interrupted
     *  copy (process death, lifecycle interruption) never looks complete. */
    internal fun ensureSkinExtracted(): String = NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))


    // Debug-only: which additive effects reach the GPU note view, logged every two seconds.
    internal var spritePathWindowNs = 0L
    internal var spritePathCalls = 0
    internal var spritePathFire = 0
    internal var spritePathSplash = 0
    internal var spritePathFirework = 0
    internal var spritePathAdditive = 0
    internal var spritePathNormal = 0


    internal val trainingEnabled get() = intent.getBooleanExtra(EXTRA_TRAINING,false)
    internal var trainingView: NativeTrainingView? = null
    internal var trainingRevealPending = false
    internal var audioPumpThread: Thread? = null
    internal var gameplayBackgroundColor=android.graphics.Color.BLACK
    internal var resumeCoverPending=false
    internal var resumeCoverCommitPending=false
    internal var judgeCountView: NativeJudgeCountView?=null
    internal var trainingBusy = false
    internal var pendingTrainingResumeMs: Double? = null
    internal var trainingSceneDirty = true
    internal var suppressTrainingCue=false
    internal var trainingBackgroundNextFrameMs=0L
    internal var trainingPausedFrames=0
    internal var trainingPausedWorkNs=0L
    internal var trainingPausedMaxNs=0L

    internal fun refreshTrainingDisplay() = updateTrainingView()


    internal fun trainingAction(command: Int, value: Double) {
        if (trainingBusy || handle==0L || trainingView?.isShown!=true) return
        if (command==-1) { saveTrainingResume(); NativeWindow.finishWithoutTransition(this); return }
        if (command==5) {
            NativeBridge.nativeTrainingCommand(handle,command,value)
            val chartPath = intent.getStringExtra(EXTRA_CHART)
            if (chartPath != null) {
                val state = org.json.JSONObject(NativeBridge.nativeTrainingState(handle))
                val course = state.getInt("course")
                val values = state.getJSONArray("bookmarks")
                val marks = (0 until values.length()).map { values.getJSONArray(it).getInt(0) }
                GAME_SESSION_EXECUTOR.execute {
                    runCatching { NativeTrainingMarkers.save(applicationContext, File(chartPath), course, marks) }
                        .onFailure { error ->
                            android.util.Log.e("TjaTraining", "Cannot save training markers", error)
                            mainHandler.post { android.widget.Toast.makeText(this, "目印を保存できません。保存先を確認してください", android.widget.Toast.LENGTH_LONG).show() }
                        }
                }
            }
            trainingView?.playCue(NativeTrainingAudio.Cue.BOOKMARK)
            updateTrainingView()
            return
        }
        if(command==17 || command==6 || command==7) {
            val continuePlaying=!paused && command!=17
            suppressTrainingCue=command!=17
            try {
                if(!paused) pausePlayback()
                if(command==17) saveTrainingResume()
                NativeBridge.nativeTrainingCommand(handle,command,value)
                if(command!=17)trainingView?.playCue(NativeTrainingAudio.Cue.SKIP)
                refreshTrainingScene()
                if(continuePlaying) resumePlayback()
            } finally {suppressTrainingCue=false}
            return
        }
        if (command==0 && !paused) { pausePlayback(); return }
        if (command==11 && paused) { resumePlayback(); return }
        if (!paused) {
            if (command in listOf(8,9,10)) { NativeBridge.nativeTrainingCommand(handle,command,value); updateTrainingView() }
            return
        }
        NativeBridge.nativeTrainingCommand(handle,command,value)
        when(command){
            1,2,3->trainingView?.playCue(NativeTrainingAudio.Cue.SCROLL)
        }
        refreshTrainingScene()
    }


    internal fun retryFromSongLoading() = NativeStorageGate.action(this) {
        intent.putExtra(EXTRA_AUTO_PLAY, PlayOptionPreferences.autoPlay(this))
        intent.putExtra(EXTRA_SKIN, NativeSkin.ensure(this))
        val meta = intent.getStringExtra("loadingSongMeta")?.split('\t')
        var rebuilt: Bitmap? = null
        if (meta != null && meta.firstOrNull()?.isNotEmpty() == true) {
            NativeBridge.nativeInvalidateSongLoading()
            val image=createBitmap(renderWidth,renderHeight,Bitmap.Config.ARGB_8888)
            if (NativeBridge.nativeRenderSongLoadingBitmap(NativeSkin.ensure(this),meta[0],meta.getOrElse(1){""},image,renderWidth,renderHeight)) rebuilt=image
            else image.recycle()
        }
        val frame=retryLoadingFrame
        val loading=rebuilt ?: frame?.bitmap
        if (loading != null) {
            MenuTransitionFrameStore.publish(loading,System.nanoTime(),if (rebuilt!=null) renderWidth else frame!!.width,if (rebuilt!=null) renderHeight else frame!!.height)
            if (BuildConfig.DEBUG) android.util.Log.i("TjaRetry","song loading frame published latestSettings=true auto=${PlayOptionPreferences.autoPlay(this)}")
        }
        rebuilt?.recycle()
        recreate()
    }


    internal fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).roundToInt().coerceAtLeast(value)

    internal var dumpFrames = 0
    @Volatile internal var resultShown = false
    @Volatile internal var resultTransitionPending = false
    @Volatile internal var endingShown = false
    internal var endingLayerRaised = false

    // ---- frame pacing instrumentation (debug builds, TjaFrame equivalent) ----
    internal val frameDeltasUs = LongArray(128)
    internal var frameDeltaIdx = 0
    internal var lastFrameNs = 0L
    @Volatile internal var requestedRefreshRate = 0f
    internal val pointerKinds = HashMap<Int, Int>(4)
    internal var inputDebugCount = 0
    internal val renderCostNs = LongArray(128)
    internal val setPixelsCostNs = LongArray(128)
    internal val canvasCostNs = LongArray(128)
    internal var renderCostIdx = 0
    internal val presentedDeltasUs = LongArray(128)
    internal var presentedDeltaIdx = 0
    internal var lastPresentedNs = 0L
    internal val gpuPresentedDeltasUs = LongArray(128)
    internal var gpuPresentedDeltaIdx = 0
    internal var lastGpuPresentedNs = 0L
    internal val lanePresentedDeltasUs = LongArray(128)
    internal var lanePresentedDeltaIdx = 0
    internal var lastLanePresentedNs = 0L
    internal val laneRasterDeltasUs = LongArray(128)
    internal var laneRasterDeltaIdx = 0
    internal var lastLaneRasterNs = 0L
    internal val laneRenderCostNs = LongArray(128)
    internal var laneRenderCostIdx = 0
    internal val backgroundPresentedDeltasUs = LongArray(128)
    internal var backgroundPresentedDeltaIdx = 0
    internal var lastBackgroundPresentedNs = 0L


    internal var nextDanAudioCheckNanos = 0L

    override fun doFrame(frameTimeNanos: Long) {
        if (!renderActive) return
        // The gameplay GPU thread draws once per display vsync (the tick is
        // unconditional so the first attach can happen before it is active).
        if (gamePresent.useGpu || gameGpuResultMode) synchronized(gameGpuLock) {
            gameGpuTicks++
            gameGpuLock.notifyAll()
        }
        if (handle != 0L && intent.getIntExtra(EXTRA_COURSE, -1) == 5 && frameTimeNanos >= nextDanAudioCheckNanos) {
            nextDanAudioCheckNanos = frameTimeNanos + 500_000_000L
            // The Rust session hands the notice out once per play: 0.7.0.7 keeps playing
            // when a WAVE is missing (CTja.cs:781-796), so this only informs.
            val failed = NativeBridge.nativeDanAudioError(handle)
            if (!failed.isNullOrEmpty()) {
                val count = NativeBridge.nativeDanAudioMissingCount(handle)
                val message = if (count > 1) {
                    NativeLanguage.format(this, "%d 曲の音源が見つかりません（音なしで続行）", count)
                } else {
                    NativeLanguage.format(this, "音源が見つかりません（音なしで続行）: %s", failed)
                }
                android.widget.Toast.makeText(this, message, android.widget.Toast.LENGTH_LONG).show()
            }
        }
        // Choreographer's input phase precedes animation callbacks. Publish a
        // boundary after delivered taps, so audio cannot expire their notes
        // while this input receiver is stalled. Never wait for the game lock.
        if (playing && !paused && !resultShown) {
            val sampleStart = System.nanoTime()
            val played = audioHeadClock.samplePlayedFrames()
            val sampled = sampleStart + (System.nanoTime() - sampleStart) / 2
            if (played >= 0) NativeBridge.nativeInputDispatched(handle, frameTimeNanos.coerceAtMost(sampled), sampled, played)
        }
        val doFrameStartNs = if (BuildConfig.DEBUG) System.nanoTime() else 0L
        recordFrameDelta(frameTimeNanos)
        if ((hardwareSpriteMode || backgroundSpriteCollectionEnabled) && playing && !resultShown) {
            releasePendingHardwareSpriteFrame()
            synchronized(hardwareSpriteRequestLock) {
                hardwareSpriteRequest++
                hardwareSpriteRequestLock.notifyAll()
            }
        } else {
            releasePendingHardwareSpriteFrame()
        }
        // Keep the Choreographer hot path primitive instead of allocating a Triple per frame.
        var frameIndex = -1
        var renderCostNs = 0L
        var newFrame = false
        synchronized(frameLock) {
            var changed = false
            if (readyFrame >= 0) {
                val previousDisplayedFrame = displayedFrame
                displayedFrame = readyFrame
                readyFrame = -1
                if (previousDisplayedFrame >= 0) retiredFrameIndices.retire(previousDisplayedFrame)
                changed = true
                frameLock.notifyAll()
            }
            if (rasterActive && (resultShown || (endingShown && !gpuEndingEnabled) || displayedFrame < 0)) {
                foregroundFrameRequest++
                frameLock.notifyAll()
            }
            val index = displayedFrame
            frameIndex = index
            renderCostNs = if (index >= 0) frameRenderCostNs[index] else 0L
            newFrame = changed
        }
        val bmp = frameBitmaps?.getOrNull(frameIndex)
        if (endingShown && !endingLayerRaised) {
            // CActImplClearAnimation is drawn after the lane/HUD actors.
            endingLayerRaised = true
            gpuNoteFrameDeltaCount = 0
            lastGpuNoteFrameNs = 0L
            spriteCollectCostCount = 0
            spriteCollectCount = 0L
            if (BuildConfig.DEBUG) android.util.Log.i("TjaStage", "stage=ending uptimeMs=${SystemClock.uptimeMillis()}")
            preloadLuaResultIfReady()
            restoreGameplayOverlayOrder()
            pauseButton?.visibility = android.view.View.GONE
        }
        synchronized(laneFrameLock) {
            if (laneReadyFrame >= 0) {
                laneDisplayedFrame = laneReadyFrame
                laneReadyFrame = -1
                laneFrameLock.notifyAll()
            }
            if (laneRasterActive && playing && !resultShown &&
                laneRasterRateGate.shouldRequest(frameTimeNanos, requestedRefreshRate)
            ) {
                laneFrameRequest++
                laneFrameLock.notifyAll()
            }
        }
        synchronized(backgroundFrameLock) {
            if (backgroundRasterActive && playing && !resultShown &&
                backgroundRasterRateGate.shouldRequest(frameTimeNanos, requestedRefreshRate)
            ) {
                backgroundFrameRequest++
                backgroundFrameLock.notifyAll()
            }
        }
        if (gpuBackgroundMode && playing && !resultShown) {
            backgroundBitmapView.postInvalidateOnAnimation()
        }
        if (newFrame && bmp != null) {
            if (debugPlaybackSync && handle != 0L) {
                android.util.Log.i(
                    "TjaDanSync",
                    "frame=$dumpFrames chartMs=${
                        "%.3f".format(java.util.Locale.US, NativeBridge.nativeNowMs(handle))
                    } exams=${NativeBridge.nativeDanExamInfo(handle)}"
                )
            }
            if (BuildConfig.DEBUG && handle != 0L) logSceneClock()
            if (BuildConfig.DEBUG && dumpFrames % 180 == 0) {
                val diag = IntArray(5)
                NativeBridge.nativeDiag(handle, diag)
                android.util.Log.i("TjaSlice", "diag skin=${diag[4]} comboAssets=${diag[0]} comboVoices=${diag[1]} nowMs=${diag[2]} score=${diag[3]} renderW=$renderWidth renderH=$renderHeight rasterReady=${renderCostNs > 0}")
                val result = LongArray(20)
                NativeBridge.nativeResult(handle, result)
                logNativeResult(result)
                android.util.Log.i("TjaSlice", "skinError=${NativeBridge.nativeSkinError(handle)}")
                android.util.Log.i("TjaSlice", "frame=${dumpFrames} surface=${root.width}x${root.height}")
            }
            dumpFrames++
            staticForegroundBitmapView.postInvalidateOnAnimation()
            endingBitmapView.postInvalidateOnAnimation()
            recordRenderCost(renderCostNs, 0L, 0L)
        }
        // Keep the transparent lane in the compositor's vsync loop even
        // when the worker publishes just after this callback. The View then
        // reuses the displayed immutable bitmap for one refresh instead of
        // waiting an extra frame for a new invalidation request.
        if (playing && !resultShown) {
            fadeLoadingTransitionFrame()
            releaseResumeCoverWhenReady()
            if (!gameGpuActive) {
                if (BuildConfig.DEBUG && spriteDiagnosticsEnabled && !hardwareSpriteMode &&
                    frameTimeNanos - lastJudgeBarDiagnosticNs >= 200_000_000L) {
                    lastJudgeBarDiagnosticNs = frameTimeNanos
                    val count = NativeBridge.nativeJudgeBarGeometry(handle, judgeBarDiagnosticCommands, renderWidth, renderHeight)
                    if (count > 0) logJudgeBarGeometry(judgeBarDiagnosticCommands, count)
                }
                if (!hardwareSpriteMode) laneBitmapView.postInvalidateOnAnimation()
                updateAdditiveLayerVisibility()
                gpuLaneUnderlayView.postInvalidateOnAnimation()
                gpuAdditiveUnderlayView.postInvalidateOnAnimation()
                gpuNotesView.postInvalidateOnAnimation()
                gpuAdditiveNotesView.postInvalidateOnAnimation()
            }
        }
        // Deterministic comparison capture: render exactly at the requested
        // chart millisecond; the session steps judging, score and animations to
        // that time in one go, then the audio is paused.
        if (debugFreezeChartMs > 0.0 && !debugFreezeHandled && handle != 0L && playing && !resultShown) {
            val chartMs = NativeBridge.nativeNowMs(handle)
            if (chartMs >= debugFreezeChartMs) {
                debugFreezeHandled = true
                NativeBridge.nativeSetDebugChartMs(handle, debugFreezeChartMs)
                if (debugPlaybackSync) {
                    android.util.Log.i(
                        "TjaDanSync",
                        "freeze chartMs=${"%.3f".format(java.util.Locale.US, NativeBridge.nativeNowMs(handle))} targetMs=${
                            "%.3f".format(java.util.Locale.US, debugFreezeChartMs)
                        } exams=${NativeBridge.nativeDanExamInfo(handle)}"
                    )
                }
                pausePlayback()
                // The clean-capture run needs the frozen gameplay frame only.
                if (debugCleanCapture) pauseOverlay?.visibility = android.view.View.GONE
            }
        }
        if (renderActive) {
            renderChoreographer?.postFrameCallback(this)
        }
        if (BuildConfig.DEBUG) recordDoFrameCost(System.nanoTime() - doFrameStartNs)
    }


internal fun onGameTouch(event: MotionEvent, kind: Int): Boolean {        if (handle == 0L) return super.onTouchEvent(event)
        if (resultShown) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN) confirmResult("touch-drum", kind = kind)
            return true
        }
        if (loadingTransitionView != null) return true
        // The pause menu takes the drum (OpenTaiko's popup): the rims move the choice, the faces decide it.
        // Notes stay frozen: the gameplay input below is gated by paused.
        val menu = pauseOverlay
        if (paused && menu != null) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN) menu.pad(kind)
            return true
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val x = event.getX(event.actionIndex)
                val y = event.getY(event.actionIndex)
                val chartX = x
                val chartY = y
                if (BuildConfig.DEBUG && (inputDebugCount < 12 || spriteDiagnosticsEnabled)) {
                    val eventTimeNanos = if (Build.VERSION.SDK_INT >= 34) event.eventTimeNanos else null
                    tapAtAudioHead(kind, event.eventTime, eventTimeNanos)
                    android.util.Log.i(
                        "TjaInput",
                        "touch kind=$kind x=$chartX y=$chartY eventMs=${event.eventTime}"
                    )
                    inputDebugCount++
                } else {
                    val eventTimeNanos = if (Build.VERSION.SDK_INT >= 34) event.eventTimeNanos else null
                    tapAtAudioHead(kind, event.eventTime, eventTimeNanos)
                }
                pointerKinds[event.getPointerId(event.actionIndex)] = kind
                return true
            }
            MotionEvent.ACTION_POINTER_UP -> {
                pointerKinds.remove(event.getPointerId(event.actionIndex))
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                pointerKinds.clear()
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = true


    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if(trainingEnabled && trainingView?.dispatchPriorityTouch(event)==true)return true
        return super.dispatchTouchEvent(event)
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // The pause menu takes the drum keys, Enter and the arrows the same way as the drum (see onGameTouch).
        val menu = pauseOverlay
        if (handle != 0L && paused && menu != null) {
            val area = NativePlayerPreferences.keyKind(this, event.keyCode) ?: pauseMenuKeyArea(event.keyCode)
            if (area != null) {
                if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) menu.pad(area)
                return true
            }
        }
        // Stage controls take priority over focus navigation in the gameplay view.
        val danResultPageKey = resultShown && intent.getIntExtra(EXTRA_COURSE, -1) == 5 &&
            (event.keyCode == KeyEvent.KEYCODE_DPAD_LEFT || event.keyCode == KeyEvent.KEYCODE_DPAD_RIGHT)
        if (handle != 0L &&
            (danResultPageKey || !paused && NativePlayerPreferences.keyKind(this, event.keyCode) != null)) {
            if (event.action == KeyEvent.ACTION_DOWN) return onKeyDown(event.keyCode, event)
            if (event.action == KeyEvent.ACTION_UP) return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        if (resultShown && keyCode in intArrayOf(KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT)) {
            if (!resultExitPending && (event?.repeatCount ?: 0) == 0 && intent.getIntExtra(EXTRA_COURSE, -1) == 5) {
                val leave = NativeBridge.nativeResultAction(handle, 1)
                if (BuildConfig.DEBUG) android.util.Log.i("TjaResultInput", "source=page-key:$keyCode leave=$leave uptimeMs=${SystemClock.uptimeMillis()}")
                if (leave) returnFromResult()
            }
            return true
        }
        if (trainingEnabled && (event?.repeatCount ?: 0)==0 && trainingView?.handleKey(keyCode)==true) return true
        if (resultShown && (NativePlayerPreferences.keyKind(this, keyCode) in listOf(0,1) || keyCode in intArrayOf(KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE,
                KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_F,
                KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_K))) {
            if ((event?.repeatCount ?: 0) == 0) {
                touchDrum?.pulseIllustration()
                confirmResult("key:$keyCode", kind = NativePlayerPreferences.keyKind(this, keyCode) ?: -1)
            }
            return true
        }
        val kind = if ((event?.repeatCount ?: 0) == 0) NativePlayerPreferences.keyKind(this, keyCode) else null
        if (kind != null) {
            // Keyboard and controller strokes rebound the lower drum just
            // like touch strokes do.
            touchDrum?.pulseIllustration()
            if (trainingEnabled && trainingView?.handleDrum(kind)==true) return true
            if (BuildConfig.DEBUG) android.util.Log.i("TjaInput", "controller key=$keyCode kind=$kind")
            tapAtAudioHead(kind, event?.eventTime ?: android.os.SystemClock.uptimeMillis())
            return true
        }
        // Consume recognized held keys without treating Android auto-repeat
        // as new drum strokes (CInputButtonsBase.ButtonDown ignores repeats).
        return NativePlayerPreferences.keyKind(this, keyCode) != null || super.onKeyDown(keyCode, event)
    }

    // API 33+ uses the registered OnBackInvokedCallback; retain the legacy fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Suppress("DEPRECATION")
    @Deprecated("Legacy back fallback; the API 33+ callback is registered separately")
    override fun onBackPressed() {
        handleBack()
    }


    override fun onPause() {
        if (trainingEnabled) saveTrainingResume()
        // Do not turn an explicit user pause into an implicit resume when the
        // Activity is recreated or covered by another window.
        val wasPaused = paused
        if (!wasPaused && !resultShown) pausedByLifecycle = true
        super.onPause()
        if (resultShown) {
            pausedByLifecycle = true
            synchronized(audioTrackLock) { audioTrack?.pause() }
        }
        if (!resultShown && !wasPaused) pausePlayback()
    }

    override fun onResume() {
        super.onResume()
        if (::stageHost.isInitialized) stageHost.setAspectMode(NativeWindow.aspectMode(this))
        touchDrum?.refreshIllustrationSettings()
        updateJudgeCountDisplay()
        if (handle != 0L) {
            // Apply every live-updatable setting the session honours; the
            // paused scene below is re-rasterized with the new layout.
            sessionNoteOffsetMs = NativePlayerPreferences.noteOffset(this)
            if (!resultShown) intent.putExtra(EXTRA_AUTO_PLAY, PlayOptionPreferences.autoPlay(this))
            NativeBridge.nativeApplyPlayerSettings(handle, NativePlayerPreferences.layoutSettings(this, sessionNoteOffsetMs))
        }
        if (trainingEnabled && paused && handle != 0L && trainingView != null) {
            refreshTrainingScene()
        } else if (paused && pausedSceneView != null && !resultShown && handle != 0L) {
            (pausedSceneView?.drawable as? android.graphics.drawable.BitmapDrawable)?.bitmap?.let { frozen ->
                NativeBridge.nativeRenderBitmap(handle, frozen, renderWidth, renderHeight)
                pausedSceneView?.invalidate()
            }
        }
        requestHighRefresh(null)
        val shouldResume = pausedByLifecycle
        pausedByLifecycle = false
        if (shouldResume && resultShown && !pausedByFocus) {
            synchronized(audioTrackLock) { audioTrack?.play() }
        }
        if (shouldResume && handle != 0L && !resultShown) {
            if (pausedByFocus) return
            if (paused) resumePlayback()
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && !isFinishing) startWhenDisplayReady()
    }

    internal fun startWhenDisplayReady() {
        if (isFinishing || !window.decorView.hasWindowFocus()) return
        val display = activeDisplay()
        val modesReady = display?.supportedModes?.isNotEmpty() == true
        if (root.width <= root.height || !modesReady) {
            root.postDelayed({ startWhenDisplayReady() }, 16L)
            return
        }
        requestHighRefresh(null)
        if (handle != 0L && !playing && !paused && !resultShown) startAudioAndRender()
    }

    override fun onDestroy() {
        if (trainingEnabled) saveTrainingResume()
        activityDestroyed = true
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            backCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            backCallback = null
        }
        super.onDestroy()
        stopEverything()
        drumAudio?.close()
        drumAudio = null
        if (handle != 0L) {
            val retiringHandle = handle
            handle = 0
            GAME_SESSION_EXECUTOR.execute { NativeBridge.nativeDestroy(retiringHandle) }
        }
        loadingTransitionView?.let { (it.parent as? ViewGroup)?.removeView(it) }
        loadingTransitionView = null
        loadingTransitionFrame?.takeIf { it.ownsBitmap }?.bitmap?.recycle()
        loadingTransitionFrame = null
        retryLoadingFrame?.takeIf { it.ownsBitmap }?.bitmap?.recycle()
        retryLoadingFrame = null
        resultTransitionCover?.let { (it.parent as? ViewGroup)?.removeView(it) }
        resultTransitionCover = null
    }


    internal var pausedSceneView: ImageView? = null

    internal val characterPaint = Paint().apply {isFilterBitmap=false}
    internal val characterDestination = RectF()


    internal var resultExitPending = false


    override fun onActivityResult(requestCode: Int, resultCode: Int, data: android.content.Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQUEST_LUA_RESULT && resultCode == RESULT_OK) returnFromResult()
        if (requestCode == REQUEST_OUTRO) finishResultReturn()
    }


    internal inner class GameGpuSurfaceCallback : android.view.SurfaceHolder.Callback {
        override fun surfaceCreated(holder: android.view.SurfaceHolder) {
            synchronized(gameGpuLock) {
                gameGpuWindowSurface = holder.surface
                gameGpuLock.notifyAll()
            }
            requestHighRefresh(holder)
            // The result's GPU present timed out before this surface existed: switch to it now, keeping the
            // CPU raster visible until the GPU's first frame is committed (revealGpuResult).
            if (resultGpuAwaitingSurface && resultShown && !isFinishing && !isDestroyed) {
                resultGpuAwaitingSurface = false
                if (BuildConfig.DEBUG) android.util.Log.i("TjaGpu", "result GPU surface arrived; switching from the CPU raster")
                if (startResultGpu()) {
                    resultGpuNeedsFront = true
                } else {
                    resultGpuAwaitingSurface = true
                }
            }
        }

        override fun surfaceChanged(holder: android.view.SurfaceHolder, format: Int, width: Int, height: Int) {
            synchronized(gameGpuLock) {
                gameGpuSurfaceWidth = width
                gameGpuSurfaceHeight = height
                gameGpuLock.notifyAll()
            }
            requestHighRefresh(holder)
        }

        override fun surfaceDestroyed(holder: android.view.SurfaceHolder) {
            // The GPU thread releases the window before the surface goes away.
            synchronized(gameGpuLock) {
                gameGpuDetachPending = true
                gameGpuLock.notifyAll()
                while (gameGpuDetachPending && gameGpuRunning) gameGpuLock.wait(1000)
                if (gameGpuAttached) {
                    NativeBridge.nativeGameplayGpuDetach(handle)
                    gameGpuAttached = false
                }
                gameGpuWindowSurface = null
            }
        }
    }

    internal inner class SurfaceCallback : android.view.SurfaceHolder.Callback {
        override fun surfaceCreated(holder: android.view.SurfaceHolder) {
            requestHighRefresh(holder)
            startAudioAndRender()
        }
        override fun surfaceChanged(holder: android.view.SurfaceHolder, format: Int, width: Int, height: Int) {
            requestHighRefresh(holder)
        }
        override fun surfaceDestroyed(holder: android.view.SurfaceHolder) {
            stopRenderLoop()
        }
    }

    internal inner class StaticForegroundBitmapView(
        context: android.content.Context,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint().apply { isFilterBitmap = false; isAntiAlias = false }
        private val rasterViewport = FittedRasterViewport()

        init {
            setWillNotDraw(false)
            setBackgroundColor(android.graphics.Color.TRANSPARENT)
            // Gameplay keeps the retained foreground stable. The animated
            // result switches to a hardware layer after retiring old buffers.
            setLayerType(android.view.View.LAYER_TYPE_SOFTWARE, null)
        }

        fun clearBitmap() {
            synchronized(frameLock) {
                displayedFrame = -1
                readyFrame = -1
                inFlightFrame = -1
                frameLock.notifyAll()
            }
            postInvalidateOnAnimation()
        }

        fun useHardwareLayerForResult() {
            setLayerType(android.view.View.LAYER_TYPE_HARDWARE, null)
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            var drawnResult = false
            val bitmap = if (!resultShown && endingShown) retainedGameplayStaticBitmap else synchronized(frameLock) {
                drawnResult = frameIsResult.getOrElse(displayedFrame) { false }
                frameBitmaps?.getOrNull(displayedFrame)
            }
            bitmap ?: return
            // A normal View already owns a transparent hardware layer. CLEAR
            // here would clear the window render target on some devices and erase
            // the animated background below this view. Only the result needs
            // an opaque black base; gameplay must leave the background intact.
            if (resultShown) canvas.drawColor(android.graphics.Color.BLACK)
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                canvas.drawBitmap(bitmap, 0f, 0f, paint)
            }
            recordPresentedFrame(System.nanoTime())
            if (cpuResultShouldReveal(resultShown && drawnResult, gameGpuResultMode)) {
                revealDrawnResult()
            }
        }
    }

    /** CActImplClearAnimation overlays the retained lane and live HUD. */

    internal inner class EndingBitmapView(context: android.content.Context) : android.view.View(context) {
        private val paint = Paint().apply { isFilterBitmap = false; isAntiAlias = false }
        private val viewport = FittedRasterViewport()
        override fun onDraw(canvas: android.graphics.Canvas) {
            if (!endingShown || resultShown || gpuEndingEnabled) return
            val bitmap = synchronized(frameLock) {
                if (displayedFrame >= 0 && frameIsEnding[displayedFrame]) frameBitmaps?.getOrNull(displayedFrame) else null
            } ?: return
            viewport.update(width, height, renderWidth, renderHeight)
            canvas.withTranslation(viewport.offsetX, viewport.offsetY) {
                canvas.scale(viewport.scaleX, viewport.scaleY)
                canvas.drawBitmap(bitmap, 0f, 0f, paint)
            }
        }
    }

    /** Present the latest audio-anchored OpenTaiko sprite stream on each vsync. */

    internal inner class GpuNotesView(
        context: android.content.Context,
        // Additive sprites are drawn into a layer that the platform adds onto the
        // layers below (C# ADD). Normal sprites keep normal source-over.
        private val additive: Boolean,
    ) : android.view.View(context) {
        private val paint = Paint().apply {
            isFilterBitmap = false
            isAntiAlias = false
        }
        private val source = Rect()
        private val destination = RectF()
        private val rasterViewport = FittedRasterViewport()

        init {
            setWillNotDraw(false)
            setBackgroundColor(android.graphics.Color.TRANSPARENT)
            if (additive) setLayerType(android.view.View.LAYER_TYPE_HARDWARE, additiveLayerPaint)
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            val pending = pendingHardwareSpriteFrame
            val temporary = if (hardwareSpriteMode && pending == null) {
                hardwareSpriteFrames?.acquire()
            } else {
                null
            }
            val frame = pending ?: temporary
            try {
                super.onDraw(canvas)
                if (resultTransitionPending || resultShown) {
                    // This view owns the ending fade. Retiring it to transparent
                    // before the cover commits exposes the retained gameplay.
                    if (!additive) canvas.drawColor(android.graphics.Color.BLACK)
                    return
                }
                if (!playing) return
                var count = 0
                var commands = laneNoteSprites[0]
                if (hardwareSpriteMode) {
                    count = frame?.count ?: 0
                    if (frame != null) commands = frame.commands
                } else {
                    synchronized(laneFrameLock) {
                        val index = laneDisplayedFrame
                        if (index in laneNoteCounts.indices) {
                            count = laneNoteCounts[index]
                            commands = laneNoteSprites[index]
                        }
                    }
                }
                if (count <= 0) return

                val spriteNowMs = audioTimeMsForRender()
                rasterViewport.update(width, height, renderWidth, renderHeight)
                if (rasterViewport.scaleX <= 0f || rasterViewport.scaleY <= 0f) return
                val drawStartNs = if (BuildConfig.DEBUG) System.nanoTime() else 0L
                canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                    canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                    drawHardwareSpriteCommands(
                        canvas,
                        paint,
                        source,
                        destination,
                        commands,
                        count,
                        spriteNowMs,
                        backgroundOnly = false,
                        additive = additive,
                    )
                    paint.alpha = 255
                    paint.colorFilter = null
                }
                if (BuildConfig.DEBUG && !additive) {
                    recordGpuNoteDrawCost(System.nanoTime() - drawStartNs)
                }
                if (!additive) recordGpuNoteFrame(System.nanoTime())
            } finally {
                // The additive view is the last sprite view drawn in a frame, so it
                // releases the pinned frame that every earlier layer used.
                if (additive && pending != null && pending === pendingHardwareSpriteFrame) {
                    pendingHardwareSpriteFrame = null
                    hardwareSpriteFrames?.release(pending)
                }
                if (temporary != null) hardwareSpriteFrames?.release(temporary)
            }
        }
    }

    /** GOGO and hit lane flashes sit below bars/notes in both sprite and
     *  raster-note modes. These full-width layers stay on the GPU. */

    internal inner class GpuLaneUnderlayView(
        context: android.content.Context,
        private val additive: Boolean,
    ) : android.view.View(context) {
        private val paint = Paint().apply {
            isFilterBitmap = false
            isAntiAlias = false
        }
        private val source = Rect()
        private val destination = RectF()
        private val rasterViewport = FittedRasterViewport()

        init {
            setWillNotDraw(false)
            setBackgroundColor(android.graphics.Color.TRANSPARENT)
            if (additive) setLayerType(android.view.View.LAYER_TYPE_HARDWARE, additiveLayerPaint)
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            if (!playing || resultShown) return
            val frame = pendingHardwareSpriteFrame ?: if (hardwareSpriteMode) {
                hardwareSpriteFrames?.acquire().also { pendingHardwareSpriteFrame = it }
            } else {
                null
            }
            var count = 0
            var commands = laneNoteSprites[0]
            if (!hardwareSpriteMode) {
                synchronized(laneFrameLock) {
                    val index = laneDisplayedFrame
                    if (index in laneNoteCounts.indices) {
                        count = laneNoteCounts[index]
                        commands = laneNoteSprites[index]
                    }
                }
            } else {
                count = frame?.count ?: 0
                if (frame != null) commands = frame.commands
            }
            if (count == 0) return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            if (rasterViewport.scaleX <= 0f || rasterViewport.scaleY <= 0f) return
            val spriteNowMs = audioTimeMsForRender()
            canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                for (index in 0 until count) {
                    val base = index * noteSpriteStride
                    val slot = commands[base].roundToInt()
                    if ((isGameplayLaneUnderlaySlot(slot) ||
                            (additive && hardwareSpriteMode && slot == NativeGameActivity.NOTES_SPRITE_SLOT)) &&
                        isAdditiveSpriteCommand(commands, base) == additive
                    ) {
                        drawHardwareSpriteCommand(canvas, paint, source, destination, commands, base, spriteNowMs)
                    }
                }
            }
        }
    }

    internal inner class LaneBitmapView(
        context: android.content.Context,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint().apply { isFilterBitmap = false; isAntiAlias = false }
        private val rasterViewport = FittedRasterViewport()

        init {
            setWillNotDraw(false)
            setBackgroundColor(android.graphics.Color.TRANSPARENT)
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val candidateBitmap = synchronized(laneFrameLock) {
                laneBitmaps?.getOrNull(laneDisplayedFrame)
            }
            val bitmap = candidateBitmap ?: return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                canvas.drawBitmap(bitmap, 0f, laneCropTopPx().toFloat(), paint)
            }
            recordLanePresentedFrame(System.nanoTime())
        }
    }

    internal inner class BackgroundTextureListener : android.view.TextureView.SurfaceTextureListener {
        override fun onSurfaceTextureAvailable(
            surface: android.graphics.SurfaceTexture,
            width: Int,
            height: Int,
        ) {
            backgroundSurface?.release()
            backgroundSurface = android.view.Surface(surface)
            backgroundTextureView.visibility = android.view.View.GONE
            backgroundBitmapView.visibility = android.view.View.VISIBLE
            if (requestedRefreshRate > 1f) applyRefreshRate(backgroundSurface)
        }

        override fun onSurfaceTextureSizeChanged(
            surface: android.graphics.SurfaceTexture,
            width: Int,
            height: Int,
        ) {
            if (requestedRefreshRate > 1f) applyRefreshRate(backgroundSurface)
        }

        override fun onSurfaceTextureDestroyed(surface: android.graphics.SurfaceTexture): Boolean {
            backgroundSurface?.release()
            backgroundSurface = null
            backgroundTextureView.visibility = android.view.View.GONE
            backgroundBitmapView.visibility = android.view.View.VISIBLE
            return true
        }

        override fun onSurfaceTextureUpdated(surface: android.graphics.SurfaceTexture) = Unit
    }

    internal inner class BackgroundBitmapView(
        context: android.content.Context,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint().apply {
            isFilterBitmap = backgroundRasterScale < 1f
            isAntiAlias = false
        }
        private val spritePaint = Paint().apply {
            isFilterBitmap = false
            isAntiAlias = false
        }
        private val spriteSource = Rect()
        private val spriteDestination = RectF()
        private val rasterDestination = RectF()
        private val rasterViewport = FittedRasterViewport()

        init {
            setWillNotDraw(false)
            setBackgroundColor(android.graphics.Color.TRANSPARENT)
        }

        fun clearBitmap() {
            synchronized(backgroundFrameLock) {
                backgroundDisplayedFrame = -1
                backgroundReadyFrame = -1
                backgroundFrameLock.notifyAll()
            }
            postInvalidateOnAnimation()
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            if (playing && !resultShown) {
                val frame = if (backgroundSpriteCollectionEnabled) backgroundSpriteFrames?.acquire() else null
                try {
                val displayedActorsOnly = selectBackgroundFrameMode(frame != null)
                if (displayedActorsOnly == true) {
                    // Background sprite streams can cover only the upper half (training skins).
                    // Compose over the same opaque base as the CPU renderer, never the black root.
                    canvas.drawColor(gameplayBackgroundColor)
                    val commands: FloatArray
                    val commandCount: Int
                    if (frame != null) {
                        val floatCount = (frame.count * noteSpriteStride)
                            .coerceIn(0, minOf(frame.commands.size, cachedBackgroundSpriteCommands.size))
                        frame.commands.copyInto(cachedBackgroundSpriteCommands, endIndex = floatCount)
                        cachedBackgroundSpriteCount = floatCount / noteSpriteStride
                        commands = frame.commands
                        commandCount = frame.count
                    } else {
                        commands = cachedBackgroundSpriteCommands
                        commandCount = cachedBackgroundSpriteCount
                    }
                    if (commandCount > 0) {
                        rasterViewport.update(width, height, renderWidth, renderHeight)
                        canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                            drawHardwareSpriteCommands(
                                canvas,
                                spritePaint,
                                spriteSource,
                                spriteDestination,
                                commands,
                                commandCount,
                                audioTimeMsForRender(),
                                backgroundOnly = true,
                            )
                        }
                    }
                    drawRaster(canvas, actorsOnly = true)
                    recordBackgroundPresentedFrame(System.nanoTime())
                    postInvalidateOnAnimation()
                    return
                }
                if (displayedActorsOnly == false) {
                    drawRaster(canvas, actorsOnly = false)
                    recordBackgroundPresentedFrame(System.nanoTime())
                    if (playing && !resultShown) postInvalidateOnAnimation()
                    return
                }
                } finally {
                    if (frame != null) backgroundSpriteFrames?.release(frame)
                }
            }
            if (playing && !resultShown) drawFallbackBackground(canvas) else drawRaster(canvas, actorsOnly = false)
            recordBackgroundPresentedFrame(System.nanoTime())
            if (playing && !resultShown) postInvalidateOnAnimation()
        }

        private fun drawRaster(canvas: android.graphics.Canvas, actorsOnly: Boolean) {
            val bitmap = synchronized(backgroundFrameLock) {
                if (backgroundDisplayedFrame >= 0 &&
                    backgroundActorsOnly[backgroundDisplayedFrame] == actorsOnly
                ) backgroundBitmaps?.getOrNull(backgroundDisplayedFrame) else null
            } ?: return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                val top = backgroundCropTopPx().toFloat()
                rasterDestination.set(
                    0f,
                    top,
                    renderWidth.toFloat(),
                    top + backgroundCropHeightPx().toFloat(),
                )
                canvas.drawBitmap(bitmap, null, rasterDestination, paint)
            }
        }

        private fun drawFallbackBackground(canvas: android.graphics.Canvas) {
            val bitmap = backgroundFallbackBitmap ?: return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.withTranslation(rasterViewport.offsetX, rasterViewport.offsetY) {
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                val top = backgroundCropTopPx().toFloat()
                rasterDestination.set(
                    0f,
                    top,
                    renderWidth.toFloat(),
                    top + backgroundCropHeightPx().toFloat(),
                )
                canvas.drawBitmap(bitmap, null, rasterDestination, paint)
            }
        }

        private fun selectBackgroundFrameMode(hardwareFrameReady: Boolean): Boolean? = synchronized(backgroundFrameLock) {
            val displayedMode = backgroundDisplayedFrame.takeIf { it >= 0 }?.let { backgroundActorsOnly[it] }
            val readyMode = backgroundReadyFrame.takeIf { it >= 0 }?.let { backgroundActorsOnly[it] }
            val selected = selectBackgroundPresentationMode(
                displayedMode,
                readyMode,
                gpuBackgroundMode,
                hardwareFrameReady,
            )
            if (selected != null && readyMode == selected) {
                backgroundDisplayedFrame = backgroundReadyFrame
                backgroundReadyFrame = -1
                backgroundFrameLock.notifyAll()
            }
            selected
        }
    }

    @Volatile internal var backgroundSpriteAttempts=0L
    @Volatile internal var backgroundSpriteSuccesses=0L
    @Volatile internal var backgroundSpriteBusy=0L

    companion object {
        /** `startActivityForResult` request of the Lua result screen ([startLuaResultIfReady]). */
        internal const val REQUEST_LUA_RESULT = 0x4c52
        /** The outro cutscene after the results (see [NativeLuaCutSceneActivity]). */
        internal const val REQUEST_OUTRO = 0x4c53
        internal fun danBestStatus(context: android.content.Context, chartPath: String, course: Int): Int =
            context.getSharedPreferences("dan-best", MODE_PRIVATE)
                .getInt("$chartPath\u0000$course", 0)

        internal val GAME_SESSION_EXECUTOR = Executors.newSingleThreadExecutor { runnable ->
            Thread(runnable, "tja-game-session").apply { isDaemon = true }
        }
        // Keep each fill to one device burst on common 48 kHz Android outputs.
        internal const val AUDIO_BLOCK_FRAMES = 192
        internal const val BYTES_PER_STEREO_FRAME = 4
        internal const val MAX_NOTE_SPRITES = 2048
        /** The Notes texture's slot; the judge frame (a lane-pass sprite) uses it. */
        internal const val NOTES_SPRITE_SLOT = 0
        const val EXTRA_TRAINING = "training"
        const val EXTRA_CHART = "chart"
        const val EXTRA_SKIN = "skinDir"
        const val EXTRA_AUDIO = "audio"
        // Debug builds only: run the GPU sprite path on a course that defaults to the lane raster.
        const val EXTRA_DEBUG_FORCE_HARDWARE_SPRITES = "debugForceHardwareSprites"
        const val EXTRA_DON = "don"
        const val EXTRA_KAT = "kat"
        const val EXTRA_LEAD_IN = "leadIn"
        const val EXTRA_AUTO_PLAY = "autoPlay"
        const val EXTRA_COURSE = "course"
        const val EXTRA_COURSE_LEVEL = "courseLevel"
        const val EXTRA_DEBUG_SPRITE_DIAGNOSTICS = "spriteDiagnostics"
        const val EXTRA_DEBUG_CLEAN_CAPTURE = "debugCleanCapture"
        const val EXTRA_DEBUG_PLAYBACK_SYNC = "debugPlaybackSync"
        /** Debug builds: force the game language for this launch. */
        const val EXTRA_DEBUG_LANGUAGE = "debugLanguage"
        const val EXTRA_DEBUG_FREEZE_MS = "debugFreezeChartMs"
        /** Debug builds: hold a screen's animation clock at this many ms from its start. */
        const val EXTRA_DEBUG_FREEZE_SCENE_MS = "debugFreezeSceneMs"
        /** Debug builds: hold the dan challenge confirm at this age in ms. */
        const val EXTRA_DEBUG_FREEZE_CONFIRM_MS = "debugFreezeConfirmMs"
        /** Debug builds: show one dan result page (`summary` or `details`). */
        const val EXTRA_DEBUG_RESULT_PAGE = "debugResultPage"
        /** Debug builds: background preset name (`Winter`) for parity captures. */
        const val EXTRA_DEBUG_BACKGROUND_PRESET = "debugBackgroundPreset"
        /** Forces the CPU gameplay layers (they are the default). */
        const val EXTRA_CPU_PRESENT = "cpuPresent"
        /** A file in the app's files dir with the same effect, for captures started from another activity. */
        const val CPU_PRESENT_MARKER = "game-cpu-present"
    /** Forces the result screen back to the CPU raster (measurement). */
    const val EXTRA_RESULT_CPU_PRESENT = "resultCpuPresent"
    const val RESULT_CPU_PRESENT_MARKER = "result-cpu-present"
        /** Requests the single GPU surface for gameplay (the CPU layers are the default). */
        const val EXTRA_GPU_PRESENT = "gpuPresent"
        /** A file in the app's files dir with the same effect. */
        const val GPU_PRESENT_MARKER = "game-gpu-present"
    }
}

