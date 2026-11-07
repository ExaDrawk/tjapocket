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

private const val BACKGROUND_SPRITE_FIRST_SLOT = 30
private const val KUSUDAMA_LUA_FIRST_SLOT = 1139
private const val MAX_BACKGROUND_SPRITE_TEXTURES = 128
private const val MAX_BACKGROUND_SPRITE_PIXELS = 8_000_000L
private const val MAX_BACKGROUND_SPRITE_SOURCE_PIXELS = 512_000_000L

internal fun canPublishForegroundFrame(renderingResult: Boolean, resultReady: Boolean): Boolean =
    renderingResult || !resultReady

internal fun isBackgroundSpriteSlot(slot: Int, textureCount: Int): Boolean =
    textureCount > 0 && slot >= BACKGROUND_SPRITE_FIRST_SLOT &&
        slot < BACKGROUND_SPRITE_FIRST_SLOT + textureCount

/** Shared uploaded PNG catalog; foreground Lua must stay out of the backdrop pass. */
internal fun gameplayCatalogTextureIndex(slot: Int, textureCount: Int): Int = when {
    isBackgroundSpriteSlot(slot, textureCount) -> slot - BACKGROUND_SPRITE_FIRST_SLOT
    slot >= KUSUDAMA_LUA_FIRST_SLOT && slot < KUSUDAMA_LUA_FIRST_SLOT + textureCount ->
        slot - KUSUDAMA_LUA_FIRST_SLOT
    else -> -1
}

/** Rust emits this marker after judge text and before balloon HUD. */
internal fun isGameplayCharacterBoundary(slot: Int): Boolean = slot == 1613

internal fun isGameplayLaneUnderlaySlot(slot: Int): Boolean = slot == 5 || slot in 1267..1273 || slot in 1600..1605

/** Scan the fixed sprite buffer without allocating an IntRange/iterator per frame. */
internal fun containsBackgroundSprite(
    commands: FloatArray,
    count: Int,
    stride: Int,
    textureCount: Int,
): Boolean {
    if (stride <= 0 || textureCount <= 0) return false
    val safeCount = count.coerceIn(0, commands.size / stride)
    var index = 0
    while (index < safeCount) {
        if (isBackgroundSpriteSlot(commands[index * stride].roundToInt(), textureCount)) return true
        index++
    }
    return false
}

internal fun accumulateSpriteTextureCounts(
    commands: FloatArray,
    count: Int,
    stride: Int,
    totals: IntArray,
) {
    if (stride <= 0) return
    val safeCount = count.coerceIn(0, commands.size / stride)
    var index = 0
    while (index < safeCount) {
        val texture = commands[index * stride].roundToInt()
        if (texture >= 0 && texture < totals.size) totals[texture]++
        index++
    }
}

/** Collect distinct Notes.png source rectangles in a fixed caller-owned buffer. */
internal fun accumulateSpriteNoteSourceRects(
    commands: FloatArray,
    count: Int,
    stride: Int,
    notesTextureSlot: Int,
    rects: IntArray,
    existingCount: Int,
): Int {
    val capacity = rects.size / 4
    var uniqueCount = existingCount.coerceIn(0, capacity)
    if (stride < 7 || capacity == 0) return uniqueCount
    val safeCount = count.coerceIn(0, commands.size / stride)
    for (index in 0 until safeCount) {
        val base = index * stride
        if (commands[base].roundToInt() != notesTextureSlot) continue
        val sourceX = commands[base + 3].roundToInt()
        val sourceY = commands[base + 4].roundToInt()
        val sourceWidth = commands[base + 5].roundToInt()
        val sourceHeight = commands[base + 6].roundToInt()
        var found = false
        for (known in 0 until uniqueCount) {
            val offset = known * 4
            if (rects[offset] == sourceX && rects[offset + 1] == sourceY &&
                rects[offset + 2] == sourceWidth && rects[offset + 3] == sourceHeight
            ) {
                found = true
                break
            }
        }
        if (!found && uniqueCount < capacity) {
            val offset = uniqueCount * 4
            rects[offset] = sourceX
            rects[offset + 1] = sourceY
            rects[offset + 2] = sourceWidth
            rects[offset + 3] = sourceHeight
            uniqueCount++
        }
    }
    return uniqueCount
}

internal fun isHardwareBackgroundBlendCodeSupported(code: Int): Boolean =
    code == 0 || code == 1 || code == 2 || code == 4

internal fun gameplaySpriteBlendCode(flags: Int, isBackground: Boolean): Int =
    if (isBackground) flags and 7 else flags ushr 1

internal fun gameplaySpriteFlipX(flags: Int, isBackground: Boolean): Boolean =
    flags and (if (isBackground) 8 else 1) != 0

/** Triple-buffered, single-reader handoff for sprites prepared off the UI thread. */
internal class HardwareSpriteFramePool(capacity: Int, bufferCount: Int = 3) {
    internal class Slot(capacity: Int) {
        val commands = FloatArray(capacity)
        internal var count = 0
        internal var readers = 0
        internal var writing = false
    }

    private val lock = Any()
    private val slots = Array(bufferCount.coerceAtLeast(2)) { Slot(capacity.coerceAtLeast(0)) }
    @Volatile private var published: Slot? = null

    fun beginWrite(): Slot? = synchronized(lock) {
        slots.firstOrNull { it !== published && !it.writing && it.readers == 0 }
            ?.apply { writing = true }
    }

    fun publish(slot: Slot, count: Int): Boolean = synchronized(lock) {
        if (!slot.writing || slot !in slots) return@synchronized false
        slot.count = count.coerceIn(0, slot.commands.size)
        slot.writing = false
        published = slot
        true
    }

    fun cancelWrite(slot: Slot) = synchronized(lock) {
        if (slot in slots) slot.writing = false
    }

    fun acquire(): Slot? = synchronized(lock) {
        published?.takeIf { it.readers == 0 }?.apply { readers = 1 }
    }

    fun discardPublishedFrame()=synchronized(lock) { published=null }

    fun hasPublishedFrame(): Boolean = synchronized(lock) { published?.count?.let { it > 0 } == true }

    fun release(slot: Slot) = synchronized(lock) {
        if (slot in slots && slot.readers > 0) {
            slot.readers--
        }
    }
}

internal class AudioHeadClock {
    internal data class Source(val baseFrames: Long, val readHead: () -> Long)

    private val lock = Any()
    private var source: Source? = null

    fun replace(baseFrames: Long, readHead: () -> Long) = synchronized(lock) {
        source = Source(baseFrames, readHead)
    }

    fun clear() = synchronized(lock) { source = null }

    fun samplePlayedFrames(): Long = synchronized(lock) {
        source?.let { it.baseFrames + it.readHead() } ?: -1L
    }
}

internal fun hardwareSpriteModeEnabled(
    texturesAvailable: Boolean,
    skinHealthy: Boolean,
    runtimeFallbackRequired: Boolean,
): Boolean = texturesAvailable && skinHealthy && !runtimeFallbackRequired

internal fun hardwareBackgroundSpriteModeEnabled(
    texturesAvailable: Boolean,
    skinHealthy: Boolean,
): Boolean = texturesAvailable && skinHealthy

internal class RenderWorkerEpoch {
    @Volatile private var generation = 0L

    fun current(): Long = generation
    fun invalidate() { generation++ }
    fun isCurrent(candidate: Long): Boolean = generation == candidate
}

/**
 * Rust-native gameplay screen (vertical slice). The Kotlin shell only moves
 * bytes: AudioTrack streams frames the Rust core mixes, a SurfaceView blits
 * frames the Rust core renders, and touches are forwarded with their
 * playhead time. All game state lives in the Rust session.
 */
class NativeGameActivity : Activity(), Choreographer.FrameCallback {
    private var handle = 0L
    @Volatile private var audioTrack: AudioTrack? = null
    @Volatile private var drumAudio: NativeDrumAudio? = null
    private val uiDrumCommands = FloatArray(256)
    private val audioHeadClock = AudioHeadClock()
    @Volatile private var audioHeadBaseFrames = 0L
    @Volatile private var playing = false
    @Volatile private var renderActive = false
    private var paused = false
    private var pausedByLifecycle = false
    private var pausedByFocus = false
    private var audioFocusRequest: AudioFocusRequest? = null
    private var hasAudioFocus = false
    private var pauseOverlay: PauseOverlayView? = null
    private var resultActions: ResultActionView? = null
    private var loadingMrec: NativeAdBannerView? = null
    private var loadingMrecOverlay: android.widget.FrameLayout? = null
    private var loadingFinished = false
    private var trainingBanner: NativeAdBannerView? = null
    private var trainingBannerOverlay: android.widget.FrameLayout? = null
    private val trainingStageBounds = RectF()
    private var settingsChrome: android.view.View? = null
    private var pauseChrome: android.view.View? = null
    private var pauseButton: PauseButtonView? = null
    private var touchDrum: TouchDrumView? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var loadingTransitionFrame: MenuTransitionFrame? = null
    private var retryLoadingFrame: MenuTransitionFrame? = null
    private var presentedGogoSplashMask = 0
    private var loadingTransitionView: ImageView? = null
    private var loadingTransitionReleasePending = false
    private var resultTransitionCover: ImageView? = null
    @Volatile private var activityDestroyed = false
    private var audioRate = 0
    private var audioWriteBlockFrames = AUDIO_BLOCK_FRAMES
    private var audioMinBuffer = 0
    private var frameBitmaps: Array<Bitmap>? = null
    private var laneBitmaps: Array<Bitmap>? = null
    private var backgroundSpriteBitmaps: Array<Bitmap?> = emptyArray()
    private var backgroundSpriteSourceScaleX = FloatArray(0)
    private var backgroundSpriteSourceScaleY = FloatArray(0)
    private val spriteYellowTint = PorterDuffColorFilter(
        0xFFFFFF00.toInt(),
        PorterDuff.Mode.MULTIPLY,
    )
    private val spriteTintFilters = android.util.SparseArray<PorterDuffColorFilter>().apply {
        put(0xFFFFFF00.toInt(), spriteYellowTint)
    }
    private val spriteBlendXferModes = arrayOf(
        null,
        PorterDuffXfermode(PorterDuff.Mode.ADD),
        PorterDuffXfermode(PorterDuff.Mode.MULTIPLY),
        null,
        PorterDuffXfermode(PorterDuff.Mode.SCREEN),
    )
    private var notesBitmap: Bitmap? = null
    private var endingTextures = emptyArray<EndingTexture>()
    private var gpuWarmupPending = false
    @Volatile private var gpuEndingEnabled = false
    private var senoteBitmap: Bitmap? = null
    private var senoteExtensionBitmap: Bitmap? = null
    private var soulExplosionBitmap: Bitmap? = null
    private var hitExplosionBitmap: Bitmap? = null
    private var hitExplosionBigBitmap: Bitmap? = null
    private var gogoFireBitmap: Bitmap? = null
    private var gaugeSoulFireBitmap: Bitmap? = null
    private var gaugeRainbowBitmaps = emptyArray<Bitmap>()
    private var gaugeLineBitmap: Bitmap? = null
    private var gogoSplashBitmap: Bitmap? = null
    private var scoreRankPopupBitmap: Bitmap? = null
    private var hitFaceBitmaps: Array<Bitmap?> = emptyArray()
    private var presentedHitFaceMask = 0
    private var presentedJudgeRowMask = 0
    private var panelLabelsBitmap: Bitmap? = null
    private var taikoHudBitmap: Bitmap? = null
    private var taikoLabelsBitmap: Bitmap? = null
    private var rollFrameBitmap: Bitmap? = null
    private val presentedGaugeWidths = HashSet<Int>()
    private val presentedRollSlots = HashSet<Int>()
    private var fireworksBitmap: Bitmap? = null
    private var balloonRainbowBitmap: Bitmap? = null
    private var balloonFrameBitmap: Bitmap? = null
    private var rollNumberBitmap: Bitmap? = null
    private var balloonPuchiBitmap: Bitmap? = null
    private var fuseBalloonFrameBitmap: Bitmap? = null
    private var fuseBalloonNumberBitmap: Bitmap? = null
    private var kusudamaNumberBitmap: Bitmap? = null
    private var balloonBreakingBitmaps: Array<Bitmap?> = emptyArray()
    private var balloonCharaBitmaps: Array<Bitmap?> = emptyArray()
    private var kusudamaCharaBitmaps: Array<Bitmap?> = emptyArray()
    @Volatile private var retainedGameplayStaticBitmap: Bitmap? = null
    private var frameIsResult = BooleanArray(6)
    private var frameIsEnding = BooleanArray(6)
    private lateinit var endingBitmapView: EndingBitmapView
    private var resultLayerRaised = false
    private var chipEffectBitmap: Bitmap? = null
    private var gogoLaneBitmap: Bitmap? = null
    private var laneFlashBitmaps: Array<Bitmap?> = emptyArray()
    private var laneFrameBitmap: Bitmap? = null
    private var laneMainBitmap: Bitmap? = null
    private var compatibilityBitmaps: Array<Bitmap?> = emptyArray()
    private var branchBitmaps: Array<Bitmap?> = emptyArray()
    private var presentedBranchRoute = -1
    private var laneSubBitmap: Bitmap? = null
    private var gaugeBaseBitmap: Bitmap? = null
    private var gaugeFillBitmap: Bitmap? = null
    private var gaugeClearBitmap: Bitmap? = null
    private var gaugeSoulBitmap: Bitmap? = null
    private var taikoDonFlashBitmap: Bitmap? = null
    private var taikoKaFlashBitmap: Bitmap? = null
    private var scoreBitmap: Bitmap? = null
    private var scoreAddBitmap: Bitmap? = null
    private var comboBitmap: Bitmap? = null
    private var comboBigBitmap: Bitmap? = null
    private var comboMidiumBitmap: Bitmap? = null
    private var comboHugeBitmap: Bitmap? = null
    private var comboTextBitmap: Bitmap? = null
    private var comboGuide0Bitmap: Bitmap? = null
    private var comboGuide1Bitmap: Bitmap? = null
    private var comboGuide2Bitmap: Bitmap? = null
    private var comboEffectBitmap: Bitmap? = null
    private var judgePopupBitmap: Bitmap? = null
    private var mineBitmap: Bitmap? = null
    private var swapBitmap: Bitmap? = null
    private var adlibBitmap: Bitmap? = null
    private var kusudamaBitmap: Bitmap? = null
    private var fuseRollBitmap: Bitmap? = null
    private var barBitmap: Bitmap? = null

    // CActFIFOStart curtain textures (Graphics/4_SongLoading, slots 160..164).
    // A skin without them just skips the curtain; the GPU path stays active.
    private var fifoFadeBitmap: Bitmap? = null
    private var fifoBgBitmap: Bitmap? = null
    private var fifoBgWaitBitmap: Bitmap? = null
    private var fifoPlateBitmap: Bitmap? = null
    private var fifoCharaBitmap: Bitmap? = null
    private var noteSpriteStride = 0
    private var laneNoteSprites = Array(3) { FloatArray(0) }
    private var cachedBackgroundSpriteCommands = FloatArray(0)
    private var cachedBackgroundSpriteCount = 0
    private var hardwareSpriteFrames: HardwareSpriteFramePool? = null
    private var backgroundSpriteFrames: HardwareSpriteFramePool? = null
    private var pendingHardwareSpriteFrame: HardwareSpriteFramePool.Slot? = null
    @Volatile private var hardwareSpriteMode = false
    @Volatile private var backgroundSpriteCollectionEnabled = false
    @Volatile private var gpuBackgroundMode = false
    @Volatile private var gpuBackgroundModeRequested = false
    @Volatile private var gpuBackgroundModeKnown = false
    private var hardwareSpriteFallbackRequired = false
    @Volatile private var hardwareSpriteFailureLogged = false
    private val laneNoteCounts = IntArray(3)
    private var gpuNotesLogged = false
    private var presentedHitEffectMask = 0
    private var presentedGaugeFireMask = 0
    private var presentedFifoMask = 0
    private var spriteDiagnosticsEnabled = false
    private val judgeBarDiagnosticCommands = FloatArray(64 * 16)
    private var lastJudgeBarDiagnosticNs = 0L
    private val spriteTextureCounts = IntArray(168)
    private val noteSpriteSourceRects = if (BuildConfig.DEBUG) IntArray(64 * 4) else IntArray(0)
    private var noteSpriteSourceRectCount = 0
    private var spriteDiagnosticFrames = 0
    private val laneStageTimesNs = LongArray(13)
    private val laneStageSamplesNs = Array(14) { LongArray(128) }
    private var laneStageSampleCount = 0
    private val gpuNoteDrawCostNs = LongArray(128)
    private var gpuNoteDrawCostCount = 0
    private val gpuNoteFrameDeltasUs = LongArray(128)
    private var gpuNoteFrameDeltaCount = 0
    private var lastGpuNoteFrameNs = 0L
    @Volatile private var lastContinuousGpuNoteFrameNs = 0L
    private val doFrameCostNs = LongArray(128)
    private var doFrameCostCount = 0
    private val spriteCollectCostNs = LongArray(128)
    private var spriteCollectCostCount = 0
    private var spriteCollectCount = 0L
    private var renderChoreographer: Choreographer? = null
    @Volatile private var hardwareSpriteCollectorThread: Thread? = null
    @Volatile private var hardwareSpriteCollectorActive = false
    @Volatile private var rasterThread: Thread? = null
    @Volatile private var rasterActive = false
    private var backgroundBitmaps: Array<Bitmap>? = null
    private var characterBitmaps: Array<Bitmap>? = null
    @Volatile private var backgroundFallbackBitmap: Bitmap? = null
    @Volatile private var backgroundRasterThread: Thread? = null
    @Volatile private var backgroundRasterActive = false
    @Volatile private var laneRasterThread: Thread? = null
    @Volatile private var laneRasterActive = false
    private val frameLock = Object()
    private val backgroundFrameLock = Object()
    private val laneFrameLock = Object()
    private val hardwareSpriteRequestLock = Object()
    private val audioTrackLock = Object()
    private val rasterWorkerEpoch = RenderWorkerEpoch()
    private val backgroundWorkerEpoch = RenderWorkerEpoch()
    private val laneWorkerEpoch = RenderWorkerEpoch()
    // Each raster worker consumes the newest display-vsync request rather
    // than sleeping against a guessed refresh interval. Requests coalesce if
    // a worker misses a deadline, so stale frames never build up in a queue.
    private var foregroundFrameRequest = 0L
    private var backgroundFrameRequest = 0L
    private var laneFrameRequest = 0L
    private val laneRasterRateGate = RefreshRateGate(maxRateHz = 144f)
    private val backgroundRasterRateGate = RefreshRateGate(maxRateHz = 144f)
    private var hardwareSpriteRequest = 0L
    private var displayedFrame = -1
    private var readyFrame = -1
    private var inFlightFrame = -1
    private var frameRenderCostNs = LongArray(3)
    private var retiredFrameIndices = RetiredFrameIndices(0)
    private var resultRasterResizeGeneration = 0L
    private var backgroundDisplayedFrame = -1
    private var backgroundReadyFrame = -1
    private val backgroundActorsOnly = BooleanArray(3)
    private var backgroundInFlightFrame = -1
    private var laneDisplayedFrame = -1
    private var laneReadyFrame = -1
    private var laneInFlightFrame = -1
    private lateinit var surface: SurfaceView
    private lateinit var dynamicSurfaceView: SurfaceView
    private var dynamicSurface: android.view.Surface? = null
    private lateinit var backgroundBitmapView: BackgroundBitmapView
    private lateinit var backgroundTextureView: android.view.TextureView
    private var backgroundSurface: android.view.Surface? = null
    private lateinit var staticForegroundBitmapView: StaticForegroundBitmapView
    private lateinit var gpuLaneUnderlayView: GpuLaneUnderlayView
    private lateinit var gpuNotesView: GpuNotesView
    private lateinit var laneBitmapView: LaneBitmapView
    private lateinit var laneTextureView: android.view.TextureView
    private lateinit var root: android.widget.FrameLayout
    private lateinit var stageHost: NativeStageHost

    private var renderWidth = 1280
    private var renderHeight = 720
    private var configuredRenderWidth = renderWidth
    private var configuredRenderHeight = renderHeight
    private val surfaceRasterViewport = FittedRasterViewport()
    private var sessionLeadInMs = 2000.0
    private var sessionNoteOffsetMs = 0
    private var resolutionX = 1920f
    private var resolutionY = 1080f
    // OpenTaiko actors may draw anywhere in the authored skin viewport.
    private val laneCropTopLogical = 0f
    private var laneCropBottomLogical = resolutionY
    // Both OpenTaiko Script.lua halves are animated. Keep the complete
    // background in its own normal View so the retained foreground surface
    // cannot freeze the upper scroll while the lower half keeps moving.
    private val backgroundCropTopLogical = 0f
    private var drumCx = 960f
    private var drumCy = 1030f
    private var drumRadius = 434.5f
    private var drumOpacity = 0.22f
    private var drumInnerRatio = 0.95f
    private var backCallback: OnBackInvokedCallback? = null

    private fun renderScale(): Float = minOf(renderWidth / resolutionX, renderHeight / resolutionY)

    private fun laneCropTopPx(): Int = (laneCropTopLogical * renderScale()).roundToInt()

    private fun laneCropHeightPx(): Int =
        ((laneCropBottomLogical - laneCropTopLogical) * renderScale()).roundToInt().coerceAtLeast(1)

    private fun backgroundCropTopPx(): Int =
        (backgroundCropTopLogical * renderScale()).roundToInt()

    private fun backgroundCropHeightPx(): Int =
        ((resolutionY - backgroundCropTopLogical) * renderScale()).roundToInt().coerceAtLeast(1)

    private val backgroundRasterScale = 1f

    private fun backgroundRasterPx(value: Int): Int =
        if (value <= 0) 0 else (value * backgroundRasterScale).roundToInt().coerceAtLeast(1)

    private fun backgroundRasterWidthPx(): Int = backgroundRasterPx(renderWidth)

    private fun backgroundRasterLogicalHeightPx(): Int = backgroundRasterPx(renderHeight)

    private fun backgroundRasterCropTopPx(): Int = backgroundRasterPx(backgroundCropTopPx())

    private fun backgroundRasterCropHeightPx(): Int = backgroundRasterPx(backgroundCropHeightPx())

    private val audioFocusListener = AudioManager.OnAudioFocusChangeListener { change ->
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

    private fun requestAudioFocus(): Boolean {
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

    private fun abandonAudioFocus() {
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

    private fun applyRenderSize(layoutIni: String) {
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

    private fun applyGameplayDisplaySettings(sessionHandle: Long) {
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
        gpuLaneUnderlayView = GpuLaneUnderlayView(this)
        root.addView(
            gpuLaneUnderlayView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        laneBitmapView = LaneBitmapView(this)
        laneTextureView = android.view.TextureView(this).apply {
            // Retained as a lifecycle fallback for devices that cannot draw
            // the transparent bitmap View, but do not use it on the primary
            // path: worker-side Hardware Canvas posts were observed to be
            // consumed below the display refresh rate on Android device.
            isOpaque = false
            surfaceTextureListener = LaneTextureListener()
        }
        root.addView(
            laneBitmapView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuNotesView = GpuNotesView(this)
        root.addView(
            gpuNotesView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        endingBitmapView = EndingBitmapView(this)
        endingBitmapView.visibility = android.view.View.GONE
        root.addView(endingBitmapView, android.widget.FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        // Android device composites a transparent SurfaceView as an opaque black
        // layer even with TRANSLUCENT/MediaOverlay. Keep the old callback
        // object unattached for compatibility; the lane is presented through
        // the normal hardware View above so transparent pixels preserve the
        // two animated layers below it.
        dynamicSurfaceView = SurfaceView(this).apply {
            setZOrderMediaOverlay(true)
            holder.setFormat(android.graphics.PixelFormat.TRANSLUCENT)
            holder.addCallback(DynamicSurfaceCallback())
        }
        val drum = TouchDrumView(this, ::onGameTouch, null, releaseHitAllowed = {
            canSubmitGameplayInput(playing,paused,resultShown,loadingTransitionView!=null)
        })
        drum.visibility = android.view.View.VISIBLE
        touchDrum = drum
        root.addView(
            drum,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        gpuNotesView.bringToFront()
        drum.bringToFront()
        endingBitmapView.bringToFront()
        val button = PauseButtonView(this) {
            if (!paused && !resultShown) pausePlayback()
        }
        button.visibility = android.view.View.GONE
        pauseButton = button
        // Daijiro 3 keeps the compact pause affordance at the upper-left,
        // outside the lane and touch drum. Use physical dp so its hit target
        // remains stable across Pixel sizes.
        val buttonSize = dp(48)
        val buttonParams = android.widget.FrameLayout.LayoutParams(buttonSize, buttonSize).apply {
            gravity = android.view.Gravity.TOP or android.view.Gravity.START
            topMargin = dp(16)
            marginStart = dp(16)
        }
        root.addView(button, buttonParams)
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
        NativeFpsOverlay.install(this,80)
        // Window overlays never reserve space or shrink the fitted game.
        // The drum shares the actual game bounds, including input.
        (drum.parent as? ViewGroup)?.removeView(drum)
        stageHost.addView(drum,android.widget.FrameLayout.LayoutParams(-1,-1))
        if (trainingEnabled) {
            // Training mode keeps the small top banner for the whole session.
            val banner = NativeAdBannerView(this)
            val overlay = android.widget.FrameLayout(this).apply {
                addView(banner, android.widget.FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    android.view.Gravity.TOP or android.view.Gravity.CENTER_HORIZONTAL,
                ))
            }
            stageHost.addWindowOverlay(overlay)
            trainingBanner = banner
            trainingBannerOverlay = overlay
        } else if (!loadingFinished) {
            // Normal play shows an MREC only on the pre-play loading screen.
            val mrec = NativeAdBannerView(this, null, com.unity3d.mediation.LevelPlayAdSize.MEDIUM_RECTANGLE)
            val overlay = android.widget.FrameLayout(this).apply {
                addView(mrec, android.widget.FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    android.view.Gravity.TOP or android.view.Gravity.CENTER_HORIZONTAL,
                ))
            }
            root.addView(overlay, android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                android.view.Gravity.TOP or android.view.Gravity.CENTER_HORIZONTAL,
            ))
            loadingMrec = mrec
            loadingMrecOverlay = overlay
        }

        val pauseLayer = android.widget.FrameLayout(this)
        pauseChrome = pauseLayer
        root.removeView(button)
        pauseLayer.addView(button, buttonParams)
        stageHost.addWindowOverlay(pauseLayer)
        settingsChrome = NativeChrome.settings(this, stageHost) {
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

    private fun startSessionInitialization() {
        val chartPath = intent.getStringExtra(EXTRA_CHART)
        val audioPath = intent.getStringExtra(EXTRA_AUDIO)
        val donPath = intent.getStringExtra(EXTRA_DON)
        val katPath = intent.getStringExtra(EXTRA_KAT)
        val leadIn = (intent.extras?.get(EXTRA_LEAD_IN) as? Number)?.toDouble() ?: 2000.0
        val autoPlay = intent.getBooleanExtra(EXTRA_AUTO_PLAY, false)
        val courseIndex = intent.getIntExtra(EXTRA_COURSE, -1)
        GAME_SESSION_EXECUTOR.execute {
            val loadStartNs = System.nanoTime()
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaGameLoad",
                    "load chart=${chartPath?.let { File(it).name } ?: "bench.tja"} course=$courseIndex",
                )
            }
            val initialized = CountDownLatch(1)
            val accepted = AtomicBoolean(false)
            var createdHandle = 0L
            var layout = ""
            var failure: Exception? = null
            try {
                val chart = chartPath
                    ?.let { runCatching { File(it).readBytes() }.getOrNull() }
                    ?: runCatching { File(getExternalFilesDir(null), "bench.tja").readBytes() }
                        .getOrDefault(ByteArray(0))
                val audio = audioPath?.let(::readOrNull)
                    ?: if (chartPath == null) {
                        runCatching { File(getExternalFilesDir(null), "bench.wav").readBytes() }
                            .getOrDefault(ByteArray(0))
                    } else ByteArray(0)
                // Use the selected skin's optional hit sounds on the ordinary play path.
                val skinDir = ensureSkinExtracted()
                val endingPaths = NativeBridge.nativeEndingSpritePaths(skinDir, courseIndex).orEmpty()
                // Outcome folders often contain byte-identical animation frames.
                // Share those original pixels instead of charging/decoding each
                // path separately and unnecessarily disabling GPU endings.
                val endingKeys=ArrayList<String>(endingPaths.size)
                val endingUniquePixels=HashMap<String,Long>()
                val digestBuffer=ByteArray(65536)
                var endingSourcePixels=0L
                for(path in endingPaths){
                    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                    decodeSkinFile(path, options)
                    val pixels=options.outWidth.coerceAtLeast(0).toLong()*options.outHeight.coerceAtLeast(0)
                    endingSourcePixels+=pixels
                    val digest=java.security.MessageDigest.getInstance("SHA-256")
                    File(NativeBridge.nativeLocalizedAssetPath(path)).inputStream().use {stream->
                        while(true){val read=stream.read(digestBuffer);if(read<0)break;digest.update(digestBuffer,0,read)}
                    }
                    val key=android.util.Base64.encodeToString(digest.digest(),android.util.Base64.NO_WRAP)
                    endingKeys+=key;endingUniquePixels.putIfAbsent(key,pixels)
                }
                var endingPixels = 0L
                val shared = HashMap<String, EndingTexture>()
                val decoded = ArrayList<EndingTexture>(endingPaths.size)
                for ((index, path) in endingPaths.withIndex()) {
                    val key = endingKeys[index]
                    var texture = shared[key]
                    if (texture == null) {
                        // Bound each decode too; trim immediately, before loading the next image.
                        if ((endingUniquePixels[key] ?: 0L) > 64_000_000L) break
                        val original = decodeSkinFile(path, BitmapFactory.Options().apply { inScaled = false }) ?: break
                        val trimmed = trimEndingTexture(original)
                        endingPixels += trimmed.bitmap.width.toLong() * trimmed.bitmap.height
                        shared[key] = trimmed
                        if (endingPixels > 64_000_000L) break
                        trimmed.bitmap.prepareToDraw()
                        texture = trimmed
                    }
                    decoded += texture
                }
                if (endingPaths.isNotEmpty() && decoded.size == endingPaths.size) {
                    endingTextures = decoded.toTypedArray()
                    gpuEndingEnabled = true
                } else shared.values.forEach { it.bitmap.recycle() }
                if (BuildConfig.DEBUG) android.util.Log.i("TjaEndingGPU", "prepared textures=${endingTextures.size} uniqueTextures=${shared.size} sourcePixels=$endingSourcePixels pixels=$endingPixels enabled=$gpuEndingEnabled")
                // Rust resolves the selected Global/HitSounds bank, with legacy skin fallback.
                val don = donPath?.let(::readOrNull) ?: ByteArray(0)
                val kat = katPath?.let(::readOrNull) ?: ByteArray(0)
                android.util.Log.i(
                    "TjaSlice",
                    "inputBytes audio=${audio.size} don=${don.size} kat=${kat.size}",
                )
                if (BuildConfig.DEBUG) android.util.Log.i("TjaSkin", "screen=game id=${NativeSkin.selectedId(this)} path=$skinDir hitSound=${NativeContent.selected(NativeContent.root(this), "HitSounds")}")
                fun decode(relativePath: String) = loadSkinBitmap(skinDir, relativePath)
                hitExplosionBitmap = decode("Graphics/5_Game/10_Effects/Hit/Explosion.png")
                hitExplosionBigBitmap = decode("Graphics/5_Game/10_Effects/Hit/Explosion_Big.png")
                gogoFireBitmap = decode("Graphics/5_Game/10_Effects/Fire.png")
                gaugeSoulFireBitmap = decode("Graphics/5_Game/7_Gauge/Fire.png")
                gaugeRainbowBitmaps = (0 until 128).asSequence()
                    .map { File(skinDir, "Graphics/5_Game/7_Gauge/Rainbow/$it.png") }
                    .takeWhile { it.isFile }.mapNotNull { decode(it.relativeTo(File(skinDir)).invariantSeparatorsPath) }.toList().toTypedArray()
                gaugeLineBitmap = decode("Graphics/5_Game/7_Gauge/1P_Line.png")
                gogoSplashBitmap = decode("Graphics/5_Game/10_Effects/GoGoSplash.png")
                scoreRankPopupBitmap = decode("Graphics/5_Game/ScoreRank.png")
                hitFaceBitmaps = arrayOf("Great", "Great_Big", "Good", "Good_Big").flatMap { kind ->
                    (0..14).map { tick -> decode("Graphics/5_Game/10_Effects/Hit/$kind/$tick.png") }
                }.toTypedArray()
                rollFrameBitmap = decode("Graphics/5_Game/11_Balloon/Roll.png")
                fireworksBitmap = decode("Graphics/5_Game/10_Effects/Hit/FireWorks.png")
                balloonRainbowBitmap = decode("Graphics/5_Game/10_Effects/Rainbow.png")
                balloonFrameBitmap = decode("Graphics/5_Game/11_Balloon/Balloon.png")
                rollNumberBitmap = decode("Graphics/5_Game/11_Balloon/Number_Roll.png")
                balloonPuchiBitmap = NativeBridge.nativePuchiPath(skinDir)?.let { decodeSkinFile(it) }
                fuseBalloonFrameBitmap = decode("Graphics/5_Game/11_Balloon/Fuseroll/Fuse.png")
                fuseBalloonNumberBitmap = decode("Graphics/5_Game/11_Balloon/Fuseroll/Number_Fuse.png")
                kusudamaNumberBitmap = decode("Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png")
                val characterRoot = checkNotNull(NativeBridge.nativeCharacterRelativeDirectory(skinDir)) {
                    "Cannot resolve character assets from skin configuration"
                }
                balloonBreakingBitmaps = Array(6) { decode("Graphics/5_Game/11_Balloon/Breaking_$it.png") }
                balloonCharaBitmaps = arrayOf("Balloon_Breaking","Balloon_Broke","Balloon_Miss").flatMap { kind ->
                    (0 until 128).map { tick ->
                        val path = "$characterRoot/$kind/$tick.png"
                        if (File(skinDir,path).isFile) decode(path) else null
                    }
                }.toTypedArray()
                kusudamaCharaBitmaps = arrayOf("Kusudama_Breaking", "Kusudama_Broke", "Kusudama_Miss", "Kusudama_Idle").flatMap { kind ->
                    (0 until 128).map { tick ->
                        val path = "$characterRoot/$kind/$tick.png"
                        if (File(skinDir, path).isFile) decode(path) else null
                    }
                }.toTypedArray()
                notesBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/Notes.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                senoteBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/SENotes.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                senoteExtensionBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/SENotes_Extension.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                soulExplosionBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/7_Gauge/1P_Explosion.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                chipEffectBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/ChipEffect.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                laneFlashBitmaps = arrayOf("Red", "Blue", "Yellow").map { name ->
                    decode("Graphics/5_Game/12_Lane/$name.png")
                }.toTypedArray()
                gogoLaneBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/12_Lane/Background_GoGo.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                laneFrameBitmap = (if (trainingEnabled) decode("Graphics/5_Game/6_Taiko/Tokkun_Frame.png") else null) ?: (if (courseIndex == 6) decode("Graphics/5_Game/6_Taiko/Tower_Frame.png") else null)
                    ?: decode("Graphics/5_Game/6_Taiko/1P_Frame.png")
                laneMainBitmap = decode("Graphics/5_Game/12_Lane/Background_Main.png") ?: gogoLaneBitmap
                laneSubBitmap = decode("Graphics/5_Game/12_Lane/Background_Sub.png")
                branchBitmaps = arrayOf("Base_Normal", "Base_Expert", "Base_Master", "Text_Normal", "Text_Expert", "Text_Master")
                    .map { decode("Graphics/5_Game/12_Lane/$it.png") }.toTypedArray()
                compatibilityBitmaps = arrayOf("Bar_Branch", "6_Taiko/LevelUp", "6_Taiko/LevelDown", "7_Gauge/Norma_Base", "7_Gauge/Killzone", "10_Effects/Hit/Bomb")
                    .map { decode("Graphics/5_Game/$it.png") }.toTypedArray() + arrayOf<Bitmap?>(null, null, decode("Graphics/5_Game/11_Balloon/Combo_1P.png"), decode("Graphics/5_Game/11_Balloon/Number_Combo.png"))
                gaugeBaseBitmap = decode("Graphics/5_Game/7_Gauge/1P_Base.png")
                gaugeFillBitmap = decode("Graphics/5_Game/7_Gauge/1P.png")
                gaugeClearBitmap = decode("Graphics/5_Game/7_Gauge/Clear.png")
                gaugeSoulBitmap = decode("Graphics/5_Game/7_Gauge/Soul.png")
                taikoDonFlashBitmap = decode("Graphics/5_Game/6_Taiko/Don.png")
                taikoKaFlashBitmap = decode("Graphics/5_Game/6_Taiko/Ka.png")
                scoreBitmap = decode("Graphics/5_Game/6_Taiko/Score.png")
                scoreAddBitmap = decode("Graphics/5_Game/6_Taiko/Score_1P.png")
                comboBitmap = decode("Graphics/5_Game/6_Taiko/Combo.png")
                comboBigBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Big.png")
                comboMidiumBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Midium.png")
                comboHugeBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Huge.png")
                comboTextBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Text.png")
                comboGuide0Bitmap = decode("Graphics/5_Game/6_Taiko/Combo_Guide0.png")
                comboGuide1Bitmap = decode("Graphics/5_Game/6_Taiko/Combo_Guide1.png")
                comboGuide2Bitmap = decode("Graphics/5_Game/6_Taiko/Combo_Guide2.png")
                comboEffectBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Effect.png")
                judgePopupBitmap = decode("Graphics/5_Game/Judge.png")
                mineBitmap = decode("Graphics/5_Game/Mine.png")
                swapBitmap = decode("Graphics/5_Game/Swap.png")
                adlibBitmap = decode("Graphics/5_Game/Adlib.png")
                kusudamaBitmap = decode("Graphics/5_Game/Kusu.png")
                fuseRollBitmap = decode("Graphics/5_Game/FuseRoll.png")
                barBitmap = decode("Graphics/5_Game/Bar.png")
                fifoFadeBitmap = decode("Graphics/4_SongLoading/Fade.png")
                fifoBgBitmap = decode("Graphics/4_SongLoading/Bg.png")
                fifoBgWaitBitmap = decode("Graphics/4_SongLoading/Bg_Wait.png")
                fifoPlateBitmap = decode("Graphics/4_SongLoading/Plate.png")
                fifoCharaBitmap = decode("Graphics/4_SongLoading/Chara.png")
                if (BuildConfig.DEBUG) {
                    android.util.Log.i(
                        "TjaNoteCanvas",
                        "notes=${notesBitmap?.width ?: 0}x${notesBitmap?.height ?: 0} spriteStride=$noteSpriteStride " +
                            "senotes=${senoteBitmap?.width ?: 0}x${senoteBitmap?.height ?: 0} " +
                            "extension=${senoteExtensionBitmap?.width ?: 0}x${senoteExtensionBitmap?.height ?: 0} " +
                            "explosion=${soulExplosionBitmap?.width ?: 0}x${soulExplosionBitmap?.height ?: 0} " +
                            "chip=${chipEffectBitmap?.width ?: 0}x${chipEffectBitmap?.height ?: 0} " +
                            "gogo=${gogoLaneBitmap?.width ?: 0}x${gogoLaneBitmap?.height ?: 0} " +
                            "gauge=${gaugeBaseBitmap?.width ?: 0}x${gaugeBaseBitmap?.height ?: 0}/" +
                            "${gaugeFillBitmap?.width ?: 0}x${gaugeFillBitmap?.height ?: 0} " +
                            "score=${scoreBitmap?.width ?: 0}x${scoreBitmap?.height ?: 0} " +
                            "combo=${comboBitmap?.width ?: 0}x${comboBitmap?.height ?: 0} " +
                            "judge=${judgePopupBitmap?.width ?: 0}x${judgePopupBitmap?.height ?: 0}",
                    )
                }
                val baseLayout = File(skinDir, "TjaPocketGameplay.ini")
                    .takeIf { it.isFile }?.readText().orEmpty()
                val overlay = File(skinDir, "TjaPocketConfig.ini").takeIf { it.isFile }
                    ?.runCatching { readText() }?.getOrNull().orEmpty()
                sessionNoteOffsetMs = NativePlayerPreferences.noteOffset(this)
                layout = (if (overlay.isBlank()) baseLayout else "$baseLayout\n$overlay") + (if (trainingEnabled) "\ntraining_mode=1\n" else "") + NativePlayerPreferences.layoutSettings(this, sessionNoteOffsetMs) + (chartPath?.let { "\nchart_path=$it\n" } ?: "")
                if (trainingEnabled && chartPath != null) {
                    NativeTrainingMarkers.load(File(chartPath)).forEach { (course, markers) ->
                        layout += "\ntraining_bookmarks_$course=${markers.joinToString(",")}\n"
                    }
                }
                sessionLeadInMs = leadIn
                android.util.Log.i("TjaSlice", "courseIndex=$courseIndex")
                createdHandle = NativeBridge.nativeCreateSession(
                    chart,
                    layout,
                    audio,
                    don,
                    kat,
                    skinDir,
                    autoPlay,
                    leadIn,
                    courseIndex,
                    PlayOptionPreferences.options(this@NativeGameActivity, autoPlay),
                    getSystemService(AudioManager::class.java)
                        ?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)
                        ?.toIntOrNull()
                        ?.takeIf { it in 8000..192000 } ?: 48000,
                )
                compatibilityBitmaps[6] = NativeBridge.nativeRunnerPath(createdHandle)?.let { decode(it) }
                drumAudio = NativeDrumAudio.prepare(createdHandle)
                NativeBridge.nativeUnsupportedCommands(createdHandle)
                    ?.takeIf { it.isNotBlank() }
                    ?.let { commands ->
                        android.util.Log.w("TjaCompatibility", "OpenTaiko effects not implemented: $commands")
                    }
                // Warm the result scene's glyph caches while the loading scene
                // is still up; otherwise the ending→result swap hitches on
                // first-use rasterization (measured ~550 ms on this device).
                runCatching {
                    val metrics = resources.displayMetrics
                    val (warmWidth, warmHeight) = viewportRenderResolution(
                        configuredRenderWidth,
                        configuredRenderHeight,
                        metrics.widthPixels,
                        metrics.heightPixels,
                    )
                    NativeBridge.nativePrewarmResult(createdHandle, warmWidth, warmHeight)
                }
                val backgroundPaths = NativeBridge.nativeBackgroundSpritePaths(createdHandle).orEmpty()
                val displaySettings = FloatArray(6)
                NativeBridge.nativeGameplayDisplaySettings(createdHandle, displaySettings)
                val logicalWidth = displaySettings[0].takeIf { it.isFinite() && it > 0f } ?: resolutionX
                val logicalHeight = displaySettings[1].takeIf { it.isFinite() && it > 0f } ?: resolutionY
                backgroundSpriteBitmaps = loadBackgroundSpriteBitmaps(
                    skinDir,
                    backgroundPaths,
                    renderWidth,
                    renderHeight,
                    logicalWidth,
                    logicalHeight,
                )
                android.util.Log.i(
                    "TjaSlice",
                    "sessionHandle=$createdHandle surfaceValid=${surface.holder.surface.isValid}",
                )
                if (BuildConfig.DEBUG) {
                    android.util.Log.i(
                        "TjaGameLoad",
                        "ready chart=${chartPath?.let { File(it).name } ?: "bench.tja"} " +
                            "audioBytes=${audio.size} loadMs=${(System.nanoTime() - loadStartNs) / 1_000_000L}",
                    )
                }
            } catch (error: Exception) {
                failure = error
            }

            mainHandler.post {
                try {
                    when {
                        activityDestroyed || isFinishing -> Unit
                        failure != null -> {
                            android.util.Log.e("TjaSlice", "session initialization failed", failure)
                            android.widget.Toast.makeText(
                                this,
                                "譜面を読み込めませんでした",
                                android.widget.Toast.LENGTH_LONG,
                            ).show()
                            NativeWindow.finishWithoutTransition(this)
                        }
                        createdHandle == 0L -> {
                            android.util.Log.e("TjaSlice", "session initialization returned no session")
                            android.widget.Toast.makeText(
                                this,
                                "譜面を読み込めませんでした",
                                android.widget.Toast.LENGTH_LONG,
                            ).show()
                            NativeWindow.finishWithoutTransition(this)
                        }
                        else -> {
                            handle = createdHandle
                            applyRenderSize(layout)
                            gameplayBackgroundColor=NativeBridge.nativeBackgroundColor(handle)
                            applyGameplayDisplaySettings(handle)
                            stageHost.setDesignResolution(resolutionX.toInt(), resolutionY.toInt())
                            // Keep the lower drum visible as the stage changes.
                            touchDrum?.visibility = android.view.View.VISIBLE
                            pauseButton?.visibility = if (loadingTransitionView == null) {
                                android.view.View.VISIBLE
                            } else android.view.View.INVISIBLE
                            accepted.set(true)
                            warmGameplayGpu { startWhenDisplayReady() }
                        }
                    }
                } finally {
                    initialized.countDown()
                }
            }
            initialized.await()
            if (!accepted.get()) {
                if (createdHandle != 0L) NativeBridge.nativeDestroy(createdHandle)
                recycleUnstartedGameBitmaps()
            }
        }
    }

    /** Compile texture/opacity/blend pipelines on the real window before its audio clock starts. */
    private fun warmGameplayGpu(ready: () -> Unit) {
        gpuWarmupPending = true
        val warmup = object : android.view.View(this) {
            private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
            private val source = Rect()
            private val destination = RectF()
            private var submitted = false
            override fun onDraw(canvas: android.graphics.Canvas) {
                if (submitted) return
                submitted = true
                // A tiny loading-screen tile is intentional: alpha=0 or a covered
                // display list can be culled and would never compile the pipeline.
                for (texture in endingTextures.distinctBy { it.bitmap }) {
                    source.set(0, 0, texture.bitmap.width, texture.bitmap.height)
                    destination.set(0f, 0f, 2f, 2f)
                    for (alpha in intArrayOf(255, 128)) {
                        paint.alpha = alpha
                        canvas.drawBitmap(texture.bitmap, source, destination, paint)
                    }
                }
                notesBitmap?.let { bitmap ->
                    source.set(0, 0, bitmap.width, bitmap.height)
                    destination.set(0f, 0f, 2f, 2f)
                    for (mode in spriteBlendXferModes) {
                        paint.xfermode = mode
                        paint.alpha = 128
                        canvas.drawBitmap(bitmap, source, destination, paint)
                    }
                }
                paint.xfermode = null
                NativeWindow.afterFrameCommit(this) {
                    (parent as? ViewGroup)?.removeView(this)
                    gpuWarmupPending = false
                    if (!activityDestroyed && !isFinishing) ready()
                }
            }
        }
        root.addView(warmup, android.widget.FrameLayout.LayoutParams(2, 2))
    }

    private fun recycleUnstartedGameBitmaps() {
        drumAudio?.close()
        drumAudio = null
        listOfNotNull(
            notesBitmap,
            senoteBitmap,
            senoteExtensionBitmap,
            soulExplosionBitmap,
            hitExplosionBitmap,
            hitExplosionBigBitmap,
            gogoFireBitmap,
            gaugeSoulFireBitmap,
            gaugeLineBitmap,
            gogoSplashBitmap,
            scoreRankPopupBitmap,
            chipEffectBitmap,
            gogoLaneBitmap,
            laneFrameBitmap,
            laneMainBitmap,
            laneSubBitmap,
            gaugeBaseBitmap,
            gaugeFillBitmap,
            gaugeClearBitmap,
            gaugeSoulBitmap,
            taikoDonFlashBitmap,
            taikoKaFlashBitmap,
            scoreBitmap,
            scoreAddBitmap,
            comboBitmap,
            comboBigBitmap,
            comboMidiumBitmap,
            comboHugeBitmap,
            comboTextBitmap,
            comboGuide0Bitmap,
            comboGuide1Bitmap,
            comboGuide2Bitmap,
            comboEffectBitmap,
            judgePopupBitmap,
            mineBitmap,
            swapBitmap,
            adlibBitmap,
            kusudamaBitmap,
            fuseRollBitmap,
            barBitmap,
            fuseBalloonFrameBitmap,
            fuseBalloonNumberBitmap,
            kusudamaNumberBitmap,
            balloonPuchiBitmap,
        ).forEach { runCatching { it.recycle() } }
        gaugeRainbowBitmaps.forEach { runCatching { it.recycle() } }
        gaugeRainbowBitmaps = emptyArray()
        compatibilityBitmaps.forEach { runCatching { it?.recycle() } }
        compatibilityBitmaps = emptyArray()
        branchBitmaps.forEach { runCatching { it?.recycle() } }
        branchBitmaps = emptyArray()
        endingTextures.forEach { if (!it.bitmap.isRecycled) it.bitmap.recycle() }
        endingTextures = emptyArray()
        backgroundSpriteBitmaps.forEach { bitmap -> bitmap?.let { runCatching { it.recycle() } } }
        backgroundSpriteBitmaps = emptyArray()
        backgroundSpriteSourceScaleX = FloatArray(0)
        backgroundSpriteSourceScaleY = FloatArray(0)
        hitFaceBitmaps.forEach { bitmap -> bitmap?.let { runCatching { it.recycle() } } }
        hitFaceBitmaps = emptyArray()
        balloonCharaBitmaps.forEach { bitmap -> bitmap?.let { runCatching { it.recycle() } } }
        balloonCharaBitmaps = emptyArray()
        laneFlashBitmaps.forEach { bitmap -> bitmap?.let { runCatching { it.recycle() } } }
        laneFlashBitmaps = emptyArray()
        kusudamaCharaBitmaps.forEach { bitmap -> bitmap?.let { runCatching { it.recycle() } } }
        kusudamaCharaBitmaps = emptyArray()
    }

    /** Copies the bundled OpenTaiko skin assets to filesDir once. Extraction
     *  goes through a temp dir and is renamed atomically so an interrupted
     *  copy (process death, lifecycle interruption) never looks complete. */
    private fun ensureSkinExtracted(): String = NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))

    private fun gpuNoteTexturesAvailable(): Boolean =
        // Rust emits optional actors only when that skin supplies their assets.
        // Each submitted command still validates its bitmap and falls back to
        // raster rendering; unsupported sprites are never silently skipped.
        notesBitmap != null && barBitmap != null

    private fun gpuBackgroundTexturesAvailable(): Boolean =
        backgroundSpriteBitmaps.isNotEmpty() && backgroundSpriteBitmaps.all { it != null }

    private fun gameplaySpriteBitmap(slot: Int): Bitmap? = when (slot) {
        in 1407 until (1407 + endingTextures.size) -> endingTextures[slot - 1407].bitmap
        0 -> notesBitmap
        1 -> senoteBitmap
        2 -> senoteExtensionBitmap
        3 -> soulExplosionBitmap
        4 -> chipEffectBitmap
        5 -> gogoLaneBitmap
        in 1267..1269 -> laneFlashBitmaps.getOrNull(slot - 1267)
        1270, 1273 -> laneFrameBitmap
        in 1606..1615 -> compatibilityBitmaps.getOrNull(slot - 1606)
        in 1600..1605 -> branchBitmaps.getOrNull(slot - 1600)
        1271 -> laneMainBitmap
        1272 -> laneSubBitmap
        1274 -> gogoFireBitmap
        1275 -> gogoSplashBitmap
        1276 -> scoreRankPopupBitmap
        1277 -> gaugeSoulFireBitmap
        in 1278..1405 -> gaugeRainbowBitmaps.getOrNull(slot - 1278)
        1406 -> gaugeLineBitmap
        6 -> gaugeBaseBitmap
        7 -> gaugeFillBitmap
        8 -> gaugeClearBitmap
        9 -> gaugeSoulBitmap
        10 -> taikoDonFlashBitmap
        11 -> taikoKaFlashBitmap
        12 -> scoreBitmap
        13 -> scoreAddBitmap
        14 -> comboBitmap
        15 -> comboBigBitmap
        16 -> comboMidiumBitmap
        17 -> comboHugeBitmap
        18 -> comboTextBitmap
        19 -> comboGuide0Bitmap
        20 -> comboGuide1Bitmap
        21 -> comboGuide2Bitmap
        22 -> comboEffectBitmap
        23 -> judgePopupBitmap
        24 -> mineBitmap
        25 -> swapBitmap
        26 -> adlibBitmap
        27 -> kusudamaBitmap
        28 -> fuseRollBitmap
        29 -> barBitmap
        // CActFIFOStart curtain slots; keep them out of the LuaBackground
        // dynamic range (30..30+backgroundSpriteBitmaps.size).
        160 -> fifoFadeBitmap
        161 -> fifoBgBitmap
        162 -> fifoBgWaitBitmap
        163 -> fifoPlateBitmap
        164 -> fifoCharaBitmap
        165 -> hitExplosionBitmap
        166 -> hitExplosionBigBitmap
        167 -> panelLabelsBitmap
        228 -> taikoHudBitmap
        229 -> rollFrameBitmap
        230 -> balloonFrameBitmap
        231 -> rollNumberBitmap
        158 -> balloonPuchiBitmap
        in 232..237 -> balloonBreakingBitmaps.getOrNull(slot - 232)
        239 -> fireworksBitmap
        238 -> balloonRainbowBitmap
        in 240..623 -> balloonCharaBitmaps.getOrNull(slot - 240)
        624 -> fuseBalloonFrameBitmap
        625 -> fuseBalloonNumberBitmap
        626 -> kusudamaNumberBitmap
        in 627..1138 -> kusudamaCharaBitmaps.getOrNull(slot - 627)
        in 168..227 -> hitFaceBitmaps.getOrNull(slot - 168)
        in BACKGROUND_SPRITE_FIRST_SLOT until BACKGROUND_SPRITE_FIRST_SLOT + backgroundSpriteBitmaps.size ->
            backgroundSpriteBitmaps[slot - BACKGROUND_SPRITE_FIRST_SLOT]
        in KUSUDAMA_LUA_FIRST_SLOT until KUSUDAMA_LUA_FIRST_SLOT + backgroundSpriteBitmaps.size ->
            backgroundSpriteBitmaps[slot - KUSUDAMA_LUA_FIRST_SLOT]
        else -> null
    }

    private fun spriteTintFilter(color: Int): PorterDuffColorFilter? {
        if (color == -1) return null
        spriteTintFilters[color]?.let { return it }
        return PorterDuffColorFilter(color, PorterDuff.Mode.MULTIPLY).also {
            if (spriteTintFilters.size() < 256) spriteTintFilters.put(color, it)
        }
    }

    private fun drawHardwareSpriteCommand(
        canvas: android.graphics.Canvas?,
        paint: Paint,
        source: Rect,
        destination: RectF,
        commands: FloatArray,
        base: Int,
        spriteNowMs: Float,
    ): Boolean {
        val slot = commands[base].roundToInt()
        val isBackground = isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)
        val texture = gameplaySpriteBitmap(slot)
        if (texture == null) return false
        val endingTexture = endingTextures.getOrNull(slot - 1407)
        val flags = commands[base + 15].roundToInt()
        val blendMode = gameplaySpriteBlendCode(flags, isBackground)
        if (!isHardwareBackgroundBlendCodeSupported(blendMode) ||
            blendMode !in spriteBlendXferModes.indices
        ) return false
        val sourceX = commands[base + 3].roundToInt()
        val sourceY = commands[base + 4].roundToInt()
        val sourceWidth = commands[base + 5].roundToInt()
        val sourceHeight = commands[base + 6].roundToInt()
        val sourceIndex = gameplayCatalogTextureIndex(slot, backgroundSpriteBitmaps.size)
        val sourceScaleX = if (sourceIndex >= 0) backgroundSpriteSourceScaleX.getOrElse(sourceIndex) { 1f } else 1f
        val sourceScaleY = if (sourceIndex >= 0) backgroundSpriteSourceScaleY.getOrElse(sourceIndex) { 1f } else 1f
        val scaledSourceX = (sourceX * sourceScaleX).roundToInt()
        val scaledSourceY = (sourceY * sourceScaleY).roundToInt()
        val scaledSourceRight = ((sourceX + sourceWidth) * sourceScaleX).roundToInt()
        val scaledSourceBottom = ((sourceY + sourceHeight) * sourceScaleY).roundToInt()
        if (sourceWidth <= 0 || sourceHeight <= 0 ||
            scaledSourceX < 0 || scaledSourceY < 0 ||
            scaledSourceRight > (endingTexture?.width ?: texture.width) ||
            scaledSourceBottom > (endingTexture?.height ?: texture.height) ||
            scaledSourceRight <= scaledSourceX || scaledSourceBottom <= scaledSourceY
        ) return false

        source.set(scaledSourceX, scaledSourceY, scaledSourceRight, scaledSourceBottom)
        val anchorMs = commands[base + 11]
        val x = extrapolateSpriteCoordinate(
            commands[base + 1], commands[base + 12], anchorMs, spriteNowMs,
        )
        val y = extrapolateSpriteCoordinate(
            commands[base + 2], commands[base + 13], anchorMs, spriteNowMs,
        )
        destination.set(x, y, x + commands[base + 7], y + commands[base + 8])
        val centerX = destination.centerX()
        val centerY = destination.centerY()
        val multiplyShader = blendMode == 2 && endingTexture?.hasTransparentShader == true
        val visible = endingTexture == null || multiplyShader || endingTexture.clip(source, destination)
        // The raster worker uses the same bitmap/crop/blend validation before
        // publishing a frame, so a failed upload cannot erase a CPU actor.
        if (canvas == null || (!visible && blendMode != 2)) return true
        paint.alpha = (commands[base + 9] * 255f).roundToInt().coerceIn(0, 255)
        paint.colorFilter = spriteTintFilter(commands[base + 10].roundToInt())
        paint.xfermode = spriteBlendXferModes[blendMode]
        val rotation = commands[base + 14]
        val flipX = gameplaySpriteFlipX(flags, isBackground)
        val transformed = rotation != 0f || flipX
        val saveCount = if (transformed) canvas.save() else -1
        if (rotation != 0f) canvas.rotate(rotation, centerX, centerY)
        // R * F mirrors local coordinates before rotation, as in CTexture.
        if (flipX) canvas.scale(-1f, 1f, centerX, centerY)
        if (multiplyShader) endingTexture!!.drawMultiply(canvas, paint, source, destination)
        else if (visible) canvas.drawBitmap(texture, source, destination, paint)
        if (transformed) canvas.restoreToCount(saveCount)
        paint.alpha = 255
        paint.colorFilter = null
        paint.xfermode = null
        if (BuildConfig.DEBUG && slot in 1603..1605 && commands[base + 9] >= 0.99f) {
            val route = slot - 1603
            if (presentedBranchRoute != route) {
                presentedBranchRoute = route
                android.util.Log.i("TjaBranch", "presented route=$route audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot == 1275) {
            val frame = sourceX / sourceWidth
            val bit = 1 shl frame
            if ((presentedGogoSplashMask and bit) == 0) {
                presentedGogoSplashMask = presentedGogoSplashMask or bit
                android.util.Log.i("TjaGogoSplash","presented frame=$frame audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot == 1277) {
            val frame = sourceX / sourceWidth
            val bit = 1 shl frame
            if ((presentedGaugeFireMask and bit) == 0) {
                presentedGaugeFireMask = presentedGaugeFireMask or bit
                android.util.Log.i("TjaGaugeFire", "presented frame=$frame source=$source destination=$destination audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot in 160..164) {
            val bit = 1 shl (slot - 160)
            if ((presentedFifoMask and bit) == 0) {
                presentedFifoMask = presentedFifoMask or bit
                android.util.Log.i("TjaFifoFrame", "presented slot=$slot source=$source destination=$destination audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot in 165..166) {
            val bit = 1 shl (slot - 165)
            if ((presentedHitEffectMask and bit) == 0) {
                presentedHitEffectMask = presentedHitEffectMask or bit
                android.util.Log.i("TjaHitImpact", "presented slot=$slot source=$sourceX,$sourceY,$sourceWidth,$sourceHeight blend=$blendMode destination=$destination")
            }
        }
        if (BuildConfig.DEBUG && slot == 23) {
            val row = sourceY / sourceHeight
            val bit = 1 shl row
            if ((presentedJudgeRowMask and bit) == 0) {
                presentedJudgeRowMask = presentedJudgeRowMask or bit
                android.util.Log.i("TjaJudgePopup", "presented row=$row source=$sourceX,$sourceY,$sourceWidth,$sourceHeight destination=$destination")
            }
        }
        if (BuildConfig.DEBUG && slot in 168..227) {
            val kind = (slot - 168) / 15
            val bit = 1 shl kind
            if ((presentedHitFaceMask and bit) == 0) {
                presentedHitFaceMask = presentedHitFaceMask or bit
                android.util.Log.i("TjaHitFace", "presented kind=$kind frame=${(slot - 168) % 15} source=$sourceWidth,$sourceHeight destination=$destination")
            }
        }
        if (BuildConfig.DEBUG && spriteDiagnosticsEnabled && slot == 7 && presentedGaugeWidths.add(sourceWidth)) {
            android.util.Log.i("TjaGaugeTick", "presented width=$sourceWidth textureWidth=${texture.width} destination=$destination")
        }
        if (BuildConfig.DEBUG && slot in 229..1138 && presentedRollSlots.add(slot)) {
            android.util.Log.i("TjaRollSprite", "presented slot=$slot source=$sourceX,$sourceY,$sourceWidth,$sourceHeight blend=$blendMode destination=$destination")
        }
        return true
    }

    private fun drawHardwareSpriteCommands(
        canvas: android.graphics.Canvas,
        paint: Paint,
        source: Rect,
        destination: RectF,
        commands: FloatArray,
        count: Int,
        spriteNowMs: Float,
        backgroundOnly: Boolean,
    ) {
        for (index in 0 until count) {
            val base = index * noteSpriteStride
            val slot = commands[base].roundToInt()
            val isBackground = isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)
            if (isBackground != backgroundOnly || (!backgroundOnly && (isGameplayLaneUnderlaySlot(slot)))) continue
            drawHardwareSpriteCommand(
                canvas,
                paint,
                source,
                destination,
                commands,
                base,
                spriteNowMs,
            )
            // Mtaiko pads precede the course/nameplate, as in CActImplMtaiko.
            if (!backgroundOnly && slot in 10..11 &&
                (index + 1 == count || commands[base + noteSpriteStride].roundToInt() !in 10..11)) {
                taikoLabelsBitmap?.let { bitmap ->
                    paint.alpha = 255
                    paint.colorFilter = null
                    canvas.drawBitmap(bitmap, 0f, 0f, paint)
                }
            }
            if (!backgroundOnly && isGameplayCharacterBoundary(slot)) drawGameplayCharacters(canvas)
        }
    }

    private fun audioTimeMsForRender(): Float {
        if (trainingEnabled) return NativeBridge.nativeNowMs(handle).toFloat()
        val playedFrames = audioHeadClock.samplePlayedFrames()
        if (playedFrames < 0L) return NativeBridge.nativeNowMs(handle).toFloat()
        val rate = audioRate.coerceAtLeast(1)
        return gameplayAudioTimeMs(playedFrames, rate, sessionLeadInMs, sessionNoteOffsetMs)
    }

    private fun readOrNull(path: String?): ByteArray? =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }

    private fun readAssetOrFile(path: String?, asset: String): ByteArray =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }
            ?: runCatching { assets.open(asset).use { it.readBytes() } }.getOrDefault(ByteArray(0))

    private fun decodeSkinFile(path: String, options: BitmapFactory.Options? = null): Bitmap? =
        BitmapFactory.decodeFile(NativeBridge.nativeLocalizedAssetPath(path), options)

    private fun loadSkinBitmap(skinDir: String, relativePath: String): Bitmap? =
        runCatching {
            decodeSkinFile(
                File(skinDir, relativePath).absolutePath,
                BitmapFactory.Options().apply {
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                },
            )
        }.getOrNull()?.apply { prepareToDraw() }

    private fun loadBackgroundSpriteBitmaps(
        skinDir: String,
        paths: Array<out String>,
        targetWidth: Int,
        targetHeight: Int,
        logicalWidth: Float,
        logicalHeight: Float,
    ): Array<Bitmap?> {
        backgroundSpriteSourceScaleX = FloatArray(0)
        backgroundSpriteSourceScaleY = FloatArray(0)
        if (paths.isEmpty() || paths.size > MAX_BACKGROUND_SPRITE_TEXTURES ||
            targetWidth <= 0 || targetHeight <= 0
        ) return emptyArray()
        val root = runCatching { File(skinDir).canonicalFile }.getOrNull() ?: return emptyArray()
        val rootPath = root.path.let {
            if (it.endsWith(File.separatorChar)) it else it + File.separator
        }
        val renderScale = minOf(
            1f,
            targetWidth / logicalWidth.coerceAtLeast(1f),
            targetHeight / logicalHeight.coerceAtLeast(1f),
        )
        val specs = ArrayList<BackgroundSpriteSpec>(paths.size)
        var predictedPixels = 0L
        for (relativePath in paths) {
            val file = runCatching { File(root, relativePath).canonicalFile }.getOrNull() ?: return emptyArray()
            if (!file.path.startsWith(rootPath)) return emptyArray()
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            decodeSkinFile(file.absolutePath, bounds)
            val width = bounds.outWidth
            val height = bounds.outHeight
            val sourcePixels = width.toLong() * height
            if (width <= 0 || height <= 0 || sourcePixels > MAX_BACKGROUND_SPRITE_SOURCE_PIXELS) {
                return emptyArray()
            }
            val outputScale = renderScale
            predictedPixels +=
                (width * outputScale).roundToInt().coerceAtLeast(1).toLong() *
                    (height * outputScale).roundToInt().coerceAtLeast(1)
            specs += BackgroundSpriteSpec(file, width, height, outputScale)
        }

        var budgetScale = minOf(
            1.0,
            kotlin.math.sqrt(MAX_BACKGROUND_SPRITE_PIXELS.toDouble() / predictedPixels.coerceAtLeast(1L)),
        ).toFloat()
        var outputPixels = 0L
        var attempt = 0
        while (attempt < 6) {
            outputPixels = specs.sumOf { spec ->
                (spec.width * spec.scale * budgetScale).roundToInt().coerceAtLeast(1).toLong() *
                    (spec.height * spec.scale * budgetScale).roundToInt().coerceAtLeast(1)
            }
            if (outputPixels <= MAX_BACKGROUND_SPRITE_PIXELS) break
            budgetScale *= kotlin.math.sqrt(
                MAX_BACKGROUND_SPRITE_PIXELS.toDouble() / outputPixels,
            ).toFloat() * 0.999f
            attempt++
        }
        outputPixels = specs.sumOf { spec ->
            (spec.width * spec.scale * budgetScale).roundToInt().coerceAtLeast(1).toLong() *
                (spec.height * spec.scale * budgetScale).roundToInt().coerceAtLeast(1)
        }
        if (outputPixels > MAX_BACKGROUND_SPRITE_PIXELS) return emptyArray()

        val result = ArrayList<Bitmap>(paths.size)
        val scaleX = FloatArray(paths.size)
        val scaleY = FloatArray(paths.size)
        var totalPixels = 0L
        for ((index, spec) in specs.withIndex()) {
            val bitmap = loadBackgroundSpriteBitmap(spec, budgetScale)
            if (bitmap == null) {
                result.forEach(Bitmap::recycle)
                return emptyArray()
            }
            totalPixels += bitmap.width.toLong() * bitmap.height
            if (totalPixels > MAX_BACKGROUND_SPRITE_PIXELS) {
                bitmap.recycle()
                result.forEach(Bitmap::recycle)
                return emptyArray()
            }
            scaleX[index] = bitmap.width.toFloat() / spec.width
            scaleY[index] = bitmap.height.toFloat() / spec.height
            result += bitmap
        }
        backgroundSpriteSourceScaleX = scaleX
        backgroundSpriteSourceScaleY = scaleY
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaBackgroundTextures",
                "loaded=${result.size} pixels=$totalPixels scale=${scaleX.minOrNull() ?: 1f}..${scaleX.maxOrNull() ?: 1f}",
            )
        }
        return result.toTypedArray()
    }

    private data class BackgroundSpriteSpec(
        val file: File,
        val width: Int,
        val height: Int,
        val scale: Float,
    )

    private fun loadBackgroundSpriteBitmap(spec: BackgroundSpriteSpec, budgetScale: Float): Bitmap? =
        runCatching {
            val outputScale = spec.scale * budgetScale
            val outputWidth = (spec.width * outputScale).roundToInt().coerceAtLeast(1)
            val outputHeight = (spec.height * outputScale).roundToInt().coerceAtLeast(1)
            var inSampleSize = 1
            while (
                (spec.width.toLong() + inSampleSize - 1) / inSampleSize > outputWidth * 2L ||
                (spec.height.toLong() + inSampleSize - 1) / inSampleSize > outputHeight * 2L
            ) {
                if (inSampleSize >= (1 shl 29)) return null
                inSampleSize *= 2
            }
            val decoded = decodeSkinFile(
                spec.file.absolutePath,
                BitmapFactory.Options().apply {
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                    this.inSampleSize = inSampleSize
                },
            ) ?: return null
            val scaled = if (decoded.width == outputWidth && decoded.height == outputHeight) {
                decoded
            } else {
                Bitmap.createScaledBitmap(decoded, outputWidth, outputHeight, true).also {
                    if (it !== decoded) decoded.recycle()
                }
            }
            scaled.prepareToDraw()
            scaled
        }.getOrNull()

    private fun newGameplayAudioTrack(sampleRate: Int, minimumBufferBytes: Int): AudioTrack {
        val audioManager = getSystemService(AudioManager::class.java)
        val framesPerBurst = audioManager
            ?.getProperty(AudioManager.PROPERTY_OUTPUT_FRAMES_PER_BUFFER)
            ?.toIntOrNull()
            ?.takeIf { it > 0 }
        val outputSampleRate = audioManager
            ?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)
            ?.toIntOrNull()
        val minimumBufferFrames = minimumBufferBytes / BYTES_PER_STEREO_FRAME
        audioWriteBlockFrames = gameplayAudioWriteFrames(framesPerBurst, AUDIO_BLOCK_FRAMES)
        val requestedBufferFrames = gameplayAudioBufferFrames(
            framesPerBurst,
            minimumBufferFrames,
            audioWriteBlockFrames,
        )
        val builder = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(sampleRate)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build(),
            )
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(minimumBufferBytes)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            builder.setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
        }

        val track = builder.build()
        // Screen/audio capture can route USAGE_GAME to a normal mixer. Its
        // wake-up period is larger than the advertised FAST output burst.
        val sinkBufferFrames = gameplayAudioSinkBufferFrames(
            requestedBufferFrames, minimumBufferFrames,
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
                track.performanceMode == AudioTrack.PERFORMANCE_MODE_LOW_LATENCY,
        )
        val appliedBufferFrames = track.setBufferSizeInFrames(sinkBufferFrames)
        if (appliedBufferFrames < 0) {
            android.util.Log.w(
                "TjaAudioSink",
                "buffer resize failed requested=$requestedBufferFrames error=$appliedBufferFrames; " +
                    "keeping ${track.bufferSizeInFrames} frames",
            )
        }
        if (BuildConfig.DEBUG) {
            val performanceMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                track.performanceMode
            } else {
                AudioTrack.PERFORMANCE_MODE_NONE
            }
            android.util.Log.i(
                "TjaAudioSink",
                "sampleRate=$sampleRate outputSampleRate=${outputSampleRate ?: 0} " +
                    "burstFrames=${framesPerBurst ?: 0} " +
                    "requestedBufferFrames=$requestedBufferFrames " +
                    "bufferFrames=${track.bufferSizeInFrames} capacityFrames=${track.bufferCapacityInFrames} " +
                    "performanceMode=$performanceMode",
            )
        }
        return track
    }

    private val trainingEnabled get() = intent.getBooleanExtra(EXTRA_TRAINING,false)
    private var trainingView: NativeTrainingView? = null
    private var trainingRevealPending = false
    private var audioPumpThread: Thread? = null
    private var gameplayBackgroundColor=android.graphics.Color.BLACK
    private var resumeCoverPending=false
    private var resumeCoverCommitPending=false
    private var judgeCountView: NativeJudgeCountView?=null
    private var trainingBusy = false
    private var trainingSceneDirty = true
    private var suppressTrainingCue=false
    private var trainingBackgroundNextFrameMs=0L
    internal var trainingPausedFrames=0;private set
    internal var trainingPausedWorkNs=0L;private set
    internal var trainingPausedMaxNs=0L;private set

    internal fun refreshTrainingDisplay() = updateTrainingView()

    private fun updateJudgeCountDisplay() {
        if(handle==0L || !::root.isInitialized) return
        if(NativePlayerPreferences.judgeCountDisplay(this) && !resultShown) {
            if(judgeCountView==null) judgeCountView=NativeJudgeCountView(this,{handle},{renderWidth to renderHeight}).also {
                stageHost.addView(it,android.widget.FrameLayout.LayoutParams(-1,-1))
            }
            judgeCountView?.visibility=android.view.View.VISIBLE
            judgeCountView?.bringToFront()
        } else judgeCountView?.visibility=android.view.View.GONE
    }

    private fun releaseResumeCoverWhenReady() {
        if(!resumeCoverPending || resumeCoverCommitPending || paused || !playing) return
        val foregroundReady=synchronized(frameLock) { displayedFrame>=0 }
        val laneReady=if(hardwareSpriteMode) hardwareSpriteFrames?.hasPublishedFrame()==true
            else synchronized(laneFrameLock) { laneDisplayedFrame>=0 }
        val backgroundReady=synchronized(backgroundFrameLock) { backgroundDisplayedFrame>=0 }
        if(!foregroundReady || !laneReady || !backgroundReady) return
        val cover=pausedSceneView
        resumeCoverCommitPending=true
        NativeWindow.afterFrameCommit(root) {
            if(!paused && playing && pausedSceneView===cover) releasePausedScene()
            resumeCoverCommitPending=false
        }
    }

    private fun updateTrainingView() {
        if (!trainingEnabled || handle==0L || isDestroyed) return
        if (trainingView==null) {
            trainingView=NativeTrainingView(this,ensureSkinExtracted(),stageBounds={ trainingStageBounds.apply {set(root.left.toFloat(),root.top.toFloat(),root.right.toFloat(),root.bottom.toFloat())} },action=::trainingAction).also {
                it.visibility=android.view.View.INVISIBLE
                stageHost.addWindowOverlay(it)
            }
        }
        val state=org.json.JSONObject(NativeBridge.nativeTrainingState(handle))
        if (state.optBoolean("ended") && !paused) { pausePlayback(); return }
        trainingView?.update(state)
        trainingView?.visibility=if(loadingTransitionView==null && !state.optBoolean("entering"))
            android.view.View.VISIBLE else android.view.View.INVISIBLE
        // A hidden view has no onDraw callbacks to refresh its own state.
        if(trainingView?.visibility!=android.view.View.VISIBLE && !trainingRevealPending) {
            trainingRevealPending=true
            root.postDelayed({ trainingRevealPending=false; updateTrainingView() },50L)
        }
        pauseButton?.visibility=android.view.View.GONE
        val backgroundNow=SystemClock.uptimeMillis()
        if (paused && (trainingSceneDirty || state.optBoolean("scrolling") || backgroundNow>=trainingBackgroundNextFrameMs)) {
            trainingSceneDirty=false
            trainingBackgroundNextFrameMs=backgroundNow+33L
            (pausedSceneView?.drawable as? android.graphics.drawable.BitmapDrawable)?.bitmap?.let { bitmap ->
                val started=System.nanoTime()
                NativeBridge.nativeRenderBitmap(handle,bitmap,renderWidth,renderHeight); pausedSceneView?.invalidate()
                val work=System.nanoTime()-started;trainingPausedFrames++;trainingPausedWorkNs+=work;trainingPausedMaxNs=maxOf(trainingPausedMaxNs,work)
            }
        }
        updateJudgeCountDisplay()
        trainingView?.bringToFront()
    }

    private fun trainingAction(command: Int, value: Double) {
        if (trainingBusy || handle==0L || trainingView?.isShown!=true) return
        if (command==-1) { NativeWindow.finishWithoutTransition(this); return }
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
            12,13->trainingView?.playCue(NativeTrainingAudio.Cue.SKIP)
        }
        refreshTrainingScene()
    }

    private fun refreshTrainingScene() {
        trainingSceneDirty=true
        if(pausedSceneView==null) {
            val frozen=Bitmap.createBitmap(renderWidth,renderHeight,Bitmap.Config.ARGB_8888)
            pausedSceneView=ImageView(this).apply {
                scaleType=ImageView.ScaleType.FIT_XY; setImageBitmap(frozen)
                stageHost.addView(this,android.widget.FrameLayout.LayoutParams(-1,-1))
            }
        }
        // Reuse the paused raster, including throughout a drag; no bitmap/View churn.
        touchDrum?.bringToFront()
        updateTrainingView()
    }

    private fun startAudioAndRender() {
        if (gpuWarmupPending) return
        if (handle == 0L || playing || paused) {
            android.util.Log.i("TjaSlice", "startSkipped handle=$handle playing=$playing paused=$paused")
            return
        }
        if (!hasAudioFocus && !requestAudioFocus()) {
            android.util.Log.w("TjaSlice", "startSkipped audioFocus=false")
            return
        }
        synchronized(audioTrackLock) { playing = true }
        loadingFinished = true
        hideLoadingMrec()
        settingsChrome?.visibility = android.view.View.GONE
        requestHighRefresh(null)
        val rasterSize = viewportRenderResolution(
            configuredRenderWidth,
            configuredRenderHeight,
            root.width,
            root.height,
        )
        renderWidth = rasterSize.first
        renderHeight = rasterSize.second
        taikoHudBitmap = Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888).also {
            NativeBridge.nativeRenderStaticBitmap(handle, it, renderWidth, renderHeight, false, true)
            it.prepareToDraw()
        }
        // Both flags request only Mtaiko's labels, for the post-pad pass.
        taikoLabelsBitmap = Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888).also {
            NativeBridge.nativeRenderStaticBitmap(handle, it, renderWidth, renderHeight, true, true)
        }
        panelLabelsBitmap = Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888).also {
            NativeBridge.nativeRenderStaticBitmap(handle, it, renderWidth, renderHeight, true)
            it.prepareToDraw()
        }
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaRefresh",
                "raster=${renderWidth}x$renderHeight logical=${resolutionX.toInt()}x${resolutionY.toInt()} " +
                    "viewport=${root.width}x${root.height} surface=${surface.width}x${surface.height}"
            )
        }
        dynamicSurfaceView.visibility = android.view.View.VISIBLE
        laneBitmapView.visibility = android.view.View.VISIBLE
        gpuLaneUnderlayView.visibility = android.view.View.VISIBLE
        gpuNotesView.visibility = android.view.View.VISIBLE

        // The Rust mixer emits one source frame per output frame. Match the
        // AudioTrack stream rate to the decoded BGM instead of silently
        // playing 44.1 kHz songs at 48 kHz (which drifts the chart clock).
        val rate = if (audioRate != 0) audioRate else NativeBridge.nativeSampleRate(handle).coerceIn(8000, 192000)
        android.util.Log.i("TjaSlice", "audioBytes=${audioByteCount()} audioRate=$rate")
        val minBuf = if (audioMinBuffer != 0) audioMinBuffer else AudioTrack.getMinBufferSize(
            rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT
        ).coerceAtLeast(4096)
        audioRate = rate
        audioMinBuffer = minBuf
        var headBase = audioHeadBaseFrames
        val track = synchronized(audioTrackLock) {
            val current = audioTrack ?: newGameplayAudioTrack(rate, minBuf)
            audioTrack = current
            headBase = audioHeadBaseFrames
            audioHeadClock.replace(headBase) {
                current.playbackHeadPosition.toLong() and 0xFFFF_FFFFL
            }
            if (current.playState == AudioTrack.PLAYSTATE_PAUSED) {
                runCatching { current.play() }
            }
            current
        }

        // Write whole device bursts. A 192-frame write into Pixel's 240-frame
        // single-burst queue repeatedly starves the sink and slows all voices.
        val shortBuf = ShortArray(audioWriteBlockFrames * 2)
        val drumCommands = FloatArray(256)
        var framesWritten = 0L
        var activeTrack = track
        var audioTrackStarted = activeTrack.playState == AudioTrack.PLAYSTATE_PLAYING
        var lastAudioDiagNs = 0L
        audioPumpThread = thread(name = "tja-audio") {
            runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO) }
            while (playing) {
                NativeBridge.nativeFill(handle, shortBuf)
                drumAudio?.dispatch(handle, false, drumCommands)
                var offset = 0
                while (offset < shortBuf.size && playing) {
                    val n = activeTrack.write(shortBuf, offset, shortBuf.size - offset)
                    if (n < 0) {
                        // Device sink failed: rebuild the track so the clock and
                        // mix keep flowing (frame continuity via headBase).
                        val recoveredHeadBase = headBase + framesWritten
                        framesWritten = 0
                        val previousTrack = activeTrack
                        val rebuilt = newGameplayAudioTrack(rate, minBuf)
                        val swapped = synchronized(audioTrackLock) {
                            if (!playing || audioTrack !== previousTrack) {
                                false
                            } else {
                                runCatching { previousTrack.stop() }
                                rebuilt.play()
                                audioTrack = rebuilt
                                activeTrack = rebuilt
                                audioTrackStarted = true
                                headBase = recoveredHeadBase
                                audioHeadBaseFrames = headBase
                                audioHeadClock.replace(headBase) {
                                    rebuilt.playbackHeadPosition.toLong() and 0xFFFF_FFFFL
                                }
                                true
                            }
                        }
                        if (!swapped) {
                            runCatching { rebuilt.stop(); rebuilt.release() }
                            break
                        }
                        runCatching { previousTrack.release() }
                        continue
                    }
                    offset += n
                }
                if (!playing) break
                if (!audioTrackStarted) {
                    synchronized(audioTrackLock) {
                        if (playing && audioTrack === activeTrack) {
                            runCatching { activeTrack.play() }
                            audioTrackStarted = activeTrack.playState == AudioTrack.PLAYSTATE_PLAYING
                        }
                    }
                }
                framesWritten += (shortBuf.size / 2).toLong()
                val head = headBase + (activeTrack.playbackHeadPosition.toLong() and 0xFFFFFFFFL)
                NativeBridge.nativeReportPlayed(handle, head)
                drumAudio?.dispatch(handle, false, drumCommands)
                // The audio head is the authoritative gameplay clock. Do not
                // wait for a slow full-resolution raster pass to notice #END;
                // that would leave the chart finished while the result
                // transition and audio shutdown visibly lag behind it.
                requestResultIfEnded()
                val nowNs = System.nanoTime()
                if (BuildConfig.DEBUG && (lastAudioDiagNs == 0L || nowNs - lastAudioDiagNs >= 1_000_000_000L)) {
                    val diag = LongArray(14)
                    NativeBridge.nativeAudioDiag(handle, diag)
                    val voiceDiag = IntArray(5)
                    NativeBridge.nativeDiag(handle, voiceDiag)
                    val rate = diag[0].coerceAtLeast(1L)
                    val nowMs = Double.fromBits(diag[6])
                    val chartEndMs = Double.fromBits(diag[7])
                    val heardSongMs = gameplayAudioTimeMs(head, rate.toInt(), sessionLeadInMs, sessionNoteOffsetMs).toDouble()
                    val streamDriftMs = nowMs - heardSongMs
                    val expectedMixFrame = (diag[1] - (sessionLeadInMs * rate / 1000.0).roundToLong())
                        .coerceAtLeast(0L)
                        .coerceAtMost(diag[5])
                    val mixFrameError = diag[4] - expectedMixFrame
                    val underruns = activeTrack.underrunCount
                    drumAudio?.logDiagnostics()
                    if (resultShown) {
                        val nonzero = shortBuf.count { it.toInt() != 0 }
                        android.util.Log.i("TjaResultAudio", "written=$framesWritten played=$head nonzero=$nonzero/${shortBuf.size} underruns=$underruns")
                    }
                    android.util.Log.i(
                        "TjaAudioClock",
                        "rate=$rate written=${diag[1]} played=${diag[2]} buffered=${diag[3]} " +
                            "underruns=$underruns " +
                            "mix=${diag[4]}/${diag[5]} nowMs=${"%.3f".format(java.util.Locale.US, nowMs)} " +
                            "heardMs=${"%.3f".format(java.util.Locale.US, heardSongMs)} " +
                            "driftMs=${"%.3f".format(java.util.Locale.US, streamDriftMs)} " +
                        "mixFrameError=$mixFrameError chartEndMs=${"%.3f".format(java.util.Locale.US, chartEndMs)} " +
                            "seTriggers=${diag[8]} seLoaded=${diag[9]} seMixedFrames=${diag[10]} comboVoices=${voiceDiag[1]} " +
                            "inputs=${diag[11]} maxInputAgeMs=${Double.fromBits(diag[12])} dispatchLagMs=${Double.fromBits(diag[13])}"
                    )
                    lastAudioDiagNs = nowNs
                }
            }
        }

        // Gameplay uses a transparent retained foreground bitmap. Keep the
        // array lazy as a safe fallback for devices that reject a software
        // ARGB_8888 lock; the animated background is a separate full-screen
        // layer.
        val skinHealthy = NativeBridge.nativeSkinError(handle).isNullOrBlank()
        hardwareSpriteMode = hardwareSpriteModeEnabled(
            gpuNoteTexturesAvailable(),
            skinHealthy,
            hardwareSpriteFallbackRequired,
        )
        gpuEndingEnabled = gpuEndingEnabled && hardwareSpriteMode
        backgroundSpriteCollectionEnabled =
            hardwareBackgroundSpriteModeEnabled(gpuBackgroundTexturesAvailable(), skinHealthy)
        gpuBackgroundMode = false
        gpuBackgroundModeRequested = false
        gpuBackgroundModeKnown = false
        backgroundFallbackBitmap = null
        cachedBackgroundSpriteCount = 0
        frameBitmaps = Array(3) {
            Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }
        laneBitmaps = if (hardwareSpriteMode) null else newLaneBitmapPool()
        backgroundBitmaps = Array(3) {
            Bitmap.createBitmap(backgroundRasterWidthPx(), backgroundRasterCropHeightPx(), Bitmap.Config.ARGB_8888)
        }
        characterBitmaps = Array(3) {
            Bitmap.createBitmap(backgroundRasterWidthPx(),backgroundRasterCropHeightPx(),Bitmap.Config.ARGB_8888)
        }
        synchronized(frameLock) {
            displayedFrame = -1
            readyFrame = -1
            inFlightFrame = -1
            frameRenderCostNs.fill(0L)
        }
        synchronized(laneFrameLock) {
            laneDisplayedFrame = -1
            laneReadyFrame = -1
            laneInFlightFrame = -1
        }
        laneRasterRateGate.reset()
        backgroundRasterRateGate.reset()
        hardwareSpriteFailureLogged = false
        gpuNoteFrameDeltaCount = 0
        lastGpuNoteFrameNs = 0L
        lastContinuousGpuNoteFrameNs = 0L
        doFrameCostCount = 0
        spriteCollectCostCount = 0
        spriteCollectCount = 0L
        synchronized(backgroundFrameLock) {
            backgroundDisplayedFrame = -1
            backgroundReadyFrame = -1
            backgroundInFlightFrame = -1
        }
        backgroundBitmapView.clearBitmap()
        // Publish the CPU-rasterized background through the normal hardware
        // View. Android owns its vsync cadence, while the TextureView remains
        // available as a lifecycle fallback for devices that reject View
        // invalidation during a surface transition.
        backgroundBitmapView.visibility = android.view.View.VISIBLE
        backgroundTextureView.visibility = android.view.View.GONE
        staticForegroundBitmapView.clearBitmap()
        staticForegroundBitmapView.visibility = android.view.View.VISIBLE
        laneBitmapView.visibility = if (hardwareSpriteMode) android.view.View.GONE else android.view.View.VISIBLE
        frameDeltasUs.fill(0L)
        frameDeltaIdx = 0
        lastFrameNs = 0L
        backgroundPresentedDeltasUs.fill(0L)
        backgroundPresentedDeltaIdx = 0
        lastBackgroundPresentedNs = 0L
        laneRenderCostNs.fill(0L)
        laneRenderCostIdx = 0
        laneRasterDeltasUs.fill(0L)
        laneRasterDeltaIdx = 0
        lastLaneRasterNs = 0L
        laneTextureDeltasUs.fill(0L)
        laneTextureDeltaIdx = 0
        lastLaneTextureNs = 0L
        startRasterLoop()
        startBackgroundRasterLoop()
        if (hardwareSpriteMode || backgroundSpriteCollectionEnabled) startHardwareSpriteCollector()
        if (!hardwareSpriteMode) startLaneRasterLoop()
        startRenderLoop()
        updateJudgeCountDisplay()
        if (trainingEnabled) updateTrainingView()
    }

    private fun newLaneBitmapPool(): Array<Bitmap> = Array(3) {
        Bitmap.createBitmap(renderWidth, laneCropHeightPx(), Bitmap.Config.ARGB_8888)
    }

    private fun switchToSoftwareLaneFallback() {
        if (!hardwareSpriteMode) return
        hardwareSpriteMode = false
        gpuEndingEnabled = false
        restoreGameplayOverlayOrder()
        backgroundSpriteCollectionEnabled = false
        gpuBackgroundMode = false
        gpuBackgroundModeRequested = false
        hardwareSpriteFallbackRequired = true
        stopHardwareSpriteCollector()
        laneBitmaps = laneBitmaps ?: newLaneBitmapPool()
        laneBitmapView.visibility = android.view.View.VISIBLE
        synchronized(laneFrameLock) {
            laneDisplayedFrame = -1
            laneReadyFrame = -1
            laneInFlightFrame = -1
        }
        startLaneRasterLoop()
    }

    /** Rasterize the retained foreground ahead of presentation. Three bitmaps
     *  keep the displayed, ready, and in-flight frames independent without
     *  copying. The foreground is stable during gameplay and is rendered once;
     *  after the chart ends the same path follows Choreographer for the result. */
    private fun startRasterLoop() {
        val previous = rasterThread
        if (previous != null && previous.isAlive) {
            rasterActive = true
            synchronized(frameLock) { frameLock.notifyAll() }
            return
        }
        rasterThread = null
        val bitmaps = frameBitmaps ?: return
        val frameCosts = frameRenderCostNs
        val resultFlags = frameIsResult
        val endingFlags = frameIsEnding
        val width = renderWidth
        val height = renderHeight
        val generation = rasterWorkerEpoch.current()
        rasterActive = true
        val thread = thread(start = true, name = "tja-raster") {
            try {
                runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY) }
                var staticPublished = false
                var fallbackPixels: IntArray? = null
                var consumedFrameRequest = synchronized(frameLock) { foregroundFrameRequest }
                while (rasterActive && playing && rasterWorkerEpoch.isCurrent(generation)) {
                    val index = synchronized(frameLock) {
                        while (rasterActive && playing && rasterWorkerEpoch.isCurrent(generation)) {
                            val hasDemand = foregroundFrameRequest > consumedFrameRequest &&
                                foregroundRasterNeedsFrame(resultShown, endingShown && !gpuEndingEnabled, staticPublished)
                            if (hasDemand) {
                                val candidate = firstAvailableRenderBuffer(
                                    bitmaps.size,
                                    displayedFrame,
                                    readyFrame,
                                    inFlightFrame,
                                    retiredFrameIndices,
                                )
                                if (candidate >= 0) {
                                    consumedFrameRequest = foregroundFrameRequest
                                    inFlightFrame = candidate
                                    break
                                }
                            }
                            runCatching { frameLock.wait() }
                        }
                        if (rasterActive && playing && rasterWorkerEpoch.isCurrent(generation)) inFlightFrame else -1
                    }
                    if (index < 0) break
                    val bmp = bitmaps.getOrNull(index) ?: break
                    val renderStartNs = System.nanoTime()
                    val renderingResult = resultShown
                    val renderingEnding = endingShown
                    val direct = if (renderingResult) {
                        NativeBridge.nativeRenderBitmap(handle, bmp, width, height)
                    } else {
                        NativeBridge.nativeRenderStaticBitmap(handle, bmp, width, height, false)
                    }
                    if (!rasterWorkerEpoch.isCurrent(generation)) break
                    if (!direct) {
                        if (renderingResult) {
                            val fallback = fallbackPixels ?: IntArray(width * height).also {
                                fallbackPixels = it
                            }
                            NativeBridge.nativeRender(handle, fallback, width, height)
                            bmp.setPixels(fallback, 0, width, 0, 0, width, height)
                        } else {
                            // A transparent static layer can safely disappear if
                            // Android rejects the direct bitmap lock; falling
                            // back to the opaque combined frame would hide the
                            // animated background underneath it.
                            bmp.eraseColor(android.graphics.Color.TRANSPARENT)
                        }
                    }
                    if (!renderingResult && !renderingEnding && retainedGameplayStaticBitmap == null) {
                        retainedGameplayStaticBitmap = bmp.copy(Bitmap.Config.ARGB_8888, false)
                    }
                    // A native result-boundary snapshot no longer contains
                    // ending pixels. Keep the last presented ending until the
                    // first result frame replaces it under the transition cover.
                    if (!canPublishForegroundFrame(renderingResult, NativeBridge.nativeEndSeen(handle))) {
                        synchronized(frameLock) { inFlightFrame = -1; frameLock.notifyAll() }
                        requestResultIfEnded()
                        continue
                    }
                    val renderCostNs = System.nanoTime() - renderStartNs
                    synchronized(frameLock) {
                        if (rasterWorkerEpoch.isCurrent(generation)) {
                            inFlightFrame = -1
                            if (rasterActive && playing) {
                                // The old ready frame is no longer needed when a newer
                                // frame is published; it becomes the next free buffer.
                                readyFrame = index
                                frameCosts[index] = renderCostNs
                                resultFlags[index] = renderingResult
                                endingFlags[index] = renderingEnding
                                if (!resultShown) staticPublished = true
                            }
                        }
                        frameLock.notifyAll()
                    }
                    if (rasterWorkerEpoch.isCurrent(generation)) requestResultIfEnded()
                }
            } finally {
                if (rasterThread === Thread.currentThread()) rasterThread = null
                if (!rasterWorkerEpoch.isCurrent(generation) && rasterActive && playing && !resultShown) {
                    runOnUiThread {
                        if (rasterActive && playing && !resultShown) startRasterLoop()
                    }
                }
            }
        }
        rasterThread = thread
    }

    /** Rasterize once per display callback; the worker coalesces requests when
     *  a frame exceeds budget instead of queuing stale background frames. */
    private fun startBackgroundRasterLoop() {
        val previous = backgroundRasterThread
        if (previous != null && previous.isAlive) {
            backgroundRasterActive = true
            synchronized(backgroundFrameLock) { backgroundFrameLock.notifyAll() }
            return
        }
        backgroundRasterThread = null
        val bitmaps = backgroundBitmaps ?: return
        val characters = characterBitmaps ?: return
        val width = backgroundRasterWidthPx()
        val height = backgroundRasterLogicalHeightPx()
        val cropHeight = backgroundRasterCropHeightPx()
        val cropTop = backgroundRasterCropTopPx()
        val generation = backgroundWorkerEpoch.current()
        backgroundRasterActive = true
        val thread = thread(start = true, name = "tja-background-raster") {
            try {
                runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY + 2) }
                var consumedFrameRequest = synchronized(backgroundFrameLock) { backgroundFrameRequest }
                var warned = false
                var windowStartNs = 0L
                var windowFrames = 0
                while (backgroundRasterActive && playing && !resultShown &&
                    backgroundWorkerEpoch.isCurrent(generation)
                ) {
                    val index = synchronized(backgroundFrameLock) {
                        while (backgroundRasterActive && playing && !resultShown &&
                            backgroundWorkerEpoch.isCurrent(generation)
                        ) {
                            if (backgroundFrameRequest > consumedFrameRequest) {
                                val candidate = firstAvailableRenderBuffer(
                                    bitmaps.size,
                                    backgroundDisplayedFrame,
                                    backgroundReadyFrame,
                                    backgroundInFlightFrame,
                                )
                                if (candidate >= 0) {
                                    consumedFrameRequest = backgroundFrameRequest
                                    backgroundInFlightFrame = candidate
                                    break
                                }
                            }
                            runCatching { backgroundFrameLock.wait() }
                        }
                        if (backgroundRasterActive && playing && !resultShown &&
                            backgroundWorkerEpoch.isCurrent(generation)
                        ) backgroundInFlightFrame else -1
                    }
                    if (index < 0) break
                    val bitmap = bitmaps.getOrNull(index) ?: break
                    val renderStartNs = System.nanoTime()
                    // Background Lua runs on this lower-priority producer,
                    // independently of the note/HUD command collector.
                    if (backgroundSpriteCollectionEnabled) collectBackgroundSprites()
                    val actorsOnly = gpuBackgroundMode
                    var direct = NativeBridge.nativeRenderBackgroundBitmap(
                        handle,
                        bitmap,
                        width,
                        cropHeight,
                        width,
                        height,
                        cropTop,
                        actorsOnly,
                    )
                    if (!backgroundWorkerEpoch.isCurrent(generation)) break
                    val character = characters.getOrNull(index)
                    if (direct && character != null) {
                        direct = NativeBridge.nativeRenderBackgroundBitmap(handle,character,width,cropHeight,
                            width,height,cropTop,true,true)
                    }
                    if (!backgroundWorkerEpoch.isCurrent(generation)) break
                    if (direct && !actorsOnly && backgroundFallbackBitmap == null) {
                        backgroundFallbackBitmap = runCatching {
                            bitmap.copy(Bitmap.Config.ARGB_8888, false)?.also { it.prepareToDraw() }
                        }.getOrNull()
                        if (gpuBackgroundModeRequested && backgroundFallbackBitmap != null) {
                            gpuBackgroundMode = true
                            backgroundBitmapView.postInvalidateOnAnimation()
                        }
                    }
                    if (direct && BuildConfig.DEBUG) {
                        val now = System.nanoTime()
                        if (windowStartNs == 0L) windowStartNs = now
                        windowFrames++
                        if (windowFrames >= 128) {
                            val elapsed = (now - windowStartNs) / 1_000_000_000.0
                            val renderMs = (now - renderStartNs) / 1_000_000.0
                            android.util.Log.i(
                                "TjaBackgroundRate",
                                "window=128 measuredHz=${"%.2f".format(java.util.Locale.US, windowFrames / elapsed)} " +
                                    "lastRenderMs=${"%.3f".format(java.util.Locale.US, renderMs)} " +
                                    "bitmap=${width}x${cropHeight}"
                            )
                            windowStartNs = now
                            windowFrames = 0
                        }
                    }
                    if (!direct && !warned) {
                        android.util.Log.w("TjaSlice", "background bitmap lock failed")
                        warned = true
                    }
                    synchronized(backgroundFrameLock) {
                        if (backgroundWorkerEpoch.isCurrent(generation)) {
                            backgroundInFlightFrame = -1
                            if (direct && backgroundRasterActive && playing && !resultShown) {
                                backgroundActorsOnly[index] = actorsOnly
                                backgroundReadyFrame = index
                            }
                        }
                        backgroundFrameLock.notifyAll()
                    }
                    if (direct && backgroundWorkerEpoch.isCurrent(generation)) {
                        backgroundBitmapView.postInvalidateOnAnimation()
                    }
                }
            } finally {
                if (backgroundRasterThread === Thread.currentThread()) backgroundRasterThread = null
                if (!backgroundWorkerEpoch.isCurrent(generation) && backgroundRasterActive && playing && !resultShown) {
                    runOnUiThread {
                        if (backgroundRasterActive && playing && !resultShown) startBackgroundRasterLoop()
                    }
                }
            }
        }
        backgroundRasterThread = thread
    }

    @Volatile internal var backgroundSpriteAttempts=0L;private set
    @Volatile internal var backgroundSpriteSuccesses=0L;private set
    @Volatile internal var backgroundSpriteBusy=0L;private set
    private fun collectBackgroundSprites() {
        val pool = backgroundSpriteFrames ?: return
        val slot = pool.beginWrite() ?: return
        if(BuildConfig.DEBUG)backgroundSpriteAttempts++
        val count = NativeBridge.nativeWriteHardwareSprites(handle, slot.commands,
            renderWidth, renderHeight, true, backgroundOnly = true)
        if (count >= 0) {
            if(BuildConfig.DEBUG)backgroundSpriteSuccesses++
            val hasBackground = containsBackgroundSprite(slot.commands, count, noteSpriteStride, backgroundSpriteBitmaps.size)
            pool.publish(slot, count)
            if (BuildConfig.DEBUG && (!gpuBackgroundModeKnown || gpuBackgroundModeRequested != hasBackground)) {
                android.util.Log.i("TjaBackground", "renderer=${if (hasBackground) "hardware-sprites" else "cpu-raster"} spriteCount=$count independentNotes=true")
            }
            gpuBackgroundModeKnown = true
            gpuBackgroundModeRequested = hasBackground
            gpuBackgroundMode = hasBackground && backgroundFallbackBitmap != null
        } else {
            if(BuildConfig.DEBUG && count == -2)backgroundSpriteBusy++
            pool.cancelWrite(slot)
            if (count != -2) {
                android.util.Log.w("TjaBackground", "background sprite collection failed; using CPU raster")
                backgroundSpriteCollectionEnabled = false
                gpuBackgroundModeRequested = false
                gpuBackgroundMode = false
            }
        }
    }

    /** Rasterize only the moving lane off the UI thread. Choreographer is the
     *  frame clock; this worker never sleeps against a nominal Hz value or
     *  queues frames faster than the active display can present them. */
    private fun startLaneRasterLoop() {
        val previous = laneRasterThread
        if (previous != null && previous.isAlive) {
            laneRasterActive = true
            synchronized(laneFrameLock) { laneFrameLock.notifyAll() }
            return
        }
        laneRasterThread = null
        val bitmaps = laneBitmaps ?: return
        val sprites = laneNoteSprites
        val width = renderWidth
        val height = renderHeight
        val cropHeight = laneCropHeightPx()
        val cropTop = laneCropTopPx()
        val generation = laneWorkerEpoch.current()
        laneRasterActive = true
        val thread = thread(start = true, name = "tja-lane-raster") {
            try {
                runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY + 2) }
                var consumedFrameRequest = synchronized(laneFrameLock) { laneFrameRequest }
                var warned = false
                val validationPaint = Paint()
                val validationSource = Rect()
                val validationDestination = RectF()
                while (laneRasterActive && playing && !resultShown && laneWorkerEpoch.isCurrent(generation)) {
                    val index = synchronized(laneFrameLock) {
                        while (laneRasterActive && playing && !resultShown && laneWorkerEpoch.isCurrent(generation)) {
                            if (laneFrameRequest > consumedFrameRequest) {
                                val candidate = firstAvailableRenderBuffer(
                                    bitmaps.size,
                                    laneDisplayedFrame,
                                    laneReadyFrame,
                                    laneInFlightFrame,
                                )
                                if (candidate >= 0) {
                                    consumedFrameRequest = laneFrameRequest
                                    laneInFlightFrame = candidate
                                    break
                                }
                            }
                            runCatching { laneFrameLock.wait() }
                        }
                        if (laneRasterActive && playing && !resultShown && laneWorkerEpoch.isCurrent(generation)) {
                            laneInFlightFrame
                        } else {
                            -1
                        }
                    }
                    if (index < 0) break
                    val bitmap = bitmaps.getOrNull(index) ?: break
                    val renderStartNs = System.nanoTime()
                    var laneStageMeasured = false
                    val hardwareNoteCount = if (gpuNoteTexturesAvailable()) {
                        NativeBridge.nativeRenderLaneOverlayBitmapWithNoteSprites(
                            handle,
                            bitmap,
                            sprites[index],
                            laneStageTimesNs,
                            width,
                            cropHeight,
                            width,
                            height,
                            cropTop,
                            separateDynamicOverlays = false,
                        )
                    } else -1
                    val separateFireworkCount = if (hardwareNoteCount < 0) {
                        NativeBridge.nativeRenderLaneOverlayBitmapWithNoteSprites(
                            handle,
                            bitmap,
                            sprites[index],
                            laneStageTimesNs,
                            width,
                            cropHeight,
                            width,
                            height,
                            cropTop,
                            separateDynamicOverlays = true,
                        ).also { if (it >= 0) laneStageMeasured = true }
                    } else -1
                    var noteCount = if (hardwareNoteCount >= 0) {
                        hardwareNoteCount
                    } else if (separateFireworkCount >= 0) {
                        separateFireworkCount
                    } else if (BuildConfig.DEBUG && NativeBridge.nativeRenderLaneOverlayBitmapWithTimings(
                        handle,
                        bitmap,
                        laneStageTimesNs,
                        width,
                        cropHeight,
                        width,
                        height,
                        cropTop,
                    )) {
                        laneStageMeasured = true
                        0
                    } else if (NativeBridge.nativeRenderLaneOverlayBitmap(
                            handle,
                            bitmap,
                            width,
                            cropHeight,
                            width,
                            height,
                            cropTop,
                        )
                    ) 0 else -1
                    for (command in 0 until noteCount) {
                        if (!drawHardwareSpriteCommand(
                                null, validationPaint, validationSource, validationDestination,
                                sprites[index], command * noteSpriteStride, 0f,
                            )
                        ) {
                            noteCount = if (NativeBridge.nativeRenderLaneOverlayBitmap(
                                    handle, bitmap, width, cropHeight, width, height, cropTop,
                                )) 0 else -1
                            laneStageMeasured = false
                            break
                        }
                    }
                    val rendered = noteCount >= 0
                    if (!laneWorkerEpoch.isCurrent(generation)) break
                    if (rendered) {
                        laneNoteCounts[index] = noteCount
                        if (BuildConfig.DEBUG && !gpuNotesLogged && noteCount > 0) {
                            android.util.Log.i("TjaNoteCanvas", "firstFrameNotes=$noteCount")
                            gpuNotesLogged = true
                        }
                    }
                    val totalCostNs = System.nanoTime() - renderStartNs
                    recordLaneRenderCost(totalCostNs)
                    if (rendered && (hardwareNoteCount >= 0 || laneStageMeasured)) {
                        recordLaneStageCosts(laneStageTimesNs, totalCostNs)
                    }
                    if (rendered) recordLaneRasterOutput(System.nanoTime())
                    if (!rendered && !warned) {
                        android.util.Log.w("TjaSlice", "lane overlay bitmap lock failed")
                        warned = true
                    }
                    val drawMs = if (rendered && laneWorkerEpoch.isCurrent(generation) && dynamicSurface != null) {
                        presentLaneBitmap(bitmap)
                    } else null
                    if (drawMs != null) recordLanePresentedFrame(System.nanoTime())
                    synchronized(laneFrameLock) {
                        if (laneWorkerEpoch.isCurrent(generation)) {
                            laneInFlightFrame = -1
                            if (rendered && laneRasterActive && playing) {
                                if (drawMs == null) {
                                    // Primary path: let doFrame exchange this buffer
                                    // and invalidate the normal hardware View.
                                    laneReadyFrame = index
                                } else {
                                    laneDisplayedFrame = index
                                }
                            }
                        }
                        laneFrameLock.notifyAll()
                    }
                    if (laneWorkerEpoch.isCurrent(generation)) requestResultIfEnded()
                }
            } finally {
                if (laneRasterThread === Thread.currentThread()) laneRasterThread = null
                if (!laneWorkerEpoch.isCurrent(generation) && laneRasterActive && playing && !resultShown) {
                    runOnUiThread {
                        if (laneRasterActive && playing && !resultShown) startLaneRasterLoop()
                    }
                }
            }
        }
        laneRasterThread = thread
    }

    /** Optional fallback for devices where the bitmap View cannot be used. */
    private fun presentLaneBitmap(bitmap: Bitmap): Double? {
        val overlay = dynamicSurface ?: return null
        if (!overlay.isValid) return null
        val startNs = System.nanoTime()
        val canvas = runCatching {
            if (android.os.Build.VERSION.SDK_INT >= 26) {
                overlay.lockHardwareCanvas()
            } else {
                overlay.lockCanvas(null)
            }
        }.getOrNull() ?: return null
        try {
            canvas.drawColor(
                android.graphics.Color.TRANSPARENT,
                android.graphics.PorterDuff.Mode.CLEAR,
            )
            surfaceRasterViewport.update(canvas.width, canvas.height, renderWidth, renderHeight)
            canvas.save()
            canvas.translate(surfaceRasterViewport.offsetX, surfaceRasterViewport.offsetY)
            canvas.scale(surfaceRasterViewport.scaleX, surfaceRasterViewport.scaleY)
            canvas.drawBitmap(bitmap, 0f, laneCropTopPx().toFloat(), null)
            canvas.restore()
        } finally {
            runCatching { overlay.unlockCanvasAndPost(canvas) }
        }
        return (System.nanoTime() - startNs) / 1_000_000.0
    }

    private fun requestResultIfEnded() {
        if (resultShown || handle == 0L) return
        if (trainingEnabled) return
        val nativeEnding = NativeBridge.nativeEnding(handle)
        val resultReady = NativeBridge.nativeEndSeen(handle)
        if (!resultReady) {
            endingShown = endingShown || nativeEnding
            return
        }
        runOnUiThread {
            if (!resultShown && !isFinishing) showResult()
        }
    }

    /** Exchange ready buffers on the display thread. Native rasterization stays
     *  on its worker; this callback only swaps indices and schedules View
     *  invalidation, so the UI compositor sees the same vsync as the game. */
    private fun startRenderLoop() {
        if (renderChoreographer != null) return
        renderActive = true
        renderChoreographer = Choreographer.getInstance()
        renderChoreographer?.postFrameCallback(this@NativeGameActivity)
    }

    private fun stopRenderLoop() {
        renderActive = false
        renderChoreographer?.removeFrameCallback(this@NativeGameActivity)
        renderChoreographer = null
        stopHardwareSpriteCollector()
        rasterActive = false
        rasterWorkerEpoch.invalidate()
        synchronized(frameLock) { frameLock.notifyAll() }
        backgroundRasterActive = false
        backgroundWorkerEpoch.invalidate()
        synchronized(backgroundFrameLock) { backgroundFrameLock.notifyAll() }
        laneRasterActive = false
        laneWorkerEpoch.invalidate()
        synchronized(laneFrameLock) { laneFrameLock.notifyAll() }
    }

    /** The display callback only signals work; Rust snapshot construction and
     * JNI array transfer run on this coalescing worker so input and View
     * traversal are never held behind per-frame gameplay collection. */
    private fun startHardwareSpriteCollector() {
        if (!hardwareSpriteMode) return
        val existing = hardwareSpriteCollectorThread
        if (existing != null && existing.isAlive) {
            hardwareSpriteCollectorActive = true
            synchronized(hardwareSpriteRequestLock) { hardwareSpriteRequestLock.notifyAll() }
            return
        }
        hardwareSpriteCollectorThread = null
        hardwareSpriteCollectorActive = true
        val worker = thread(start = true, name = "tja-sprite-collector") {
            try {
                runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY) }
                var consumedRequest = synchronized(hardwareSpriteRequestLock) { hardwareSpriteRequest }
                val pool = hardwareSpriteFrames ?: return@thread
                while (hardwareSpriteCollectorActive && playing && !resultShown) {
                    val request = synchronized(hardwareSpriteRequestLock) {
                        while (hardwareSpriteCollectorActive && playing && !resultShown &&
                            hardwareSpriteRequest <= consumedRequest
                        ) {
                            runCatching { hardwareSpriteRequestLock.wait() }
                        }
                        if (hardwareSpriteCollectorActive && playing && !resultShown) {
                            hardwareSpriteRequest.also { consumedRequest = it }
                        } else {
                            -1L
                        }
                    }
                    if (request < 0L) break
                    val slot = pool.beginWrite() ?: continue
                    val startNs = System.nanoTime()
                    val count = NativeBridge.nativeWriteHardwareSprites(
                        handle,
                        slot.commands,
                        renderWidth,
                        renderHeight,
                        false,
                        backgroundOnly = false,
                        includeEndingSprites = gpuEndingEnabled && hardwareSpriteMode,
                    )
                    if (count == -3 && gpuEndingEnabled) {
                        gpuEndingEnabled = false
                        pool.cancelWrite(slot)
                        android.util.Log.w("TjaEndingGPU", "unsupported ending draw; retaining CPU renderer")
                        runOnUiThread { if (!isDestroyed && !resultShown) restoreGameplayOverlayOrder() }
                        continue
                    }
                    if (count != -2) {
                        recordSpriteCollectionCost(System.nanoTime() - startNs, count.coerceAtLeast(0))
                    }
                    if (count >= 0 && hardwareSpriteCollectorActive && playing && !resultShown) {
                        val published = pool.publish(slot, count)
                        if (published) {
                            if (BuildConfig.DEBUG && spriteDiagnosticsEnabled && hardwareSpriteMode) {
                                accumulateSpriteTextureCounts(slot.commands, count, noteSpriteStride, spriteTextureCounts)
                                noteSpriteSourceRectCount = accumulateSpriteNoteSourceRects(
                                    slot.commands,
                                    count,
                                    noteSpriteStride,
                                    0,
                                    noteSpriteSourceRects,
                                    noteSpriteSourceRectCount,
                                )
                                spriteDiagnosticFrames++
                                if (spriteDiagnosticFrames % 32 == 0) logJudgeBarGeometry(slot.commands, count)
                                if (spriteDiagnosticFrames == 128) {
                                    val sourceRectSummary = buildString {
                                        for (rect in 0 until noteSpriteSourceRectCount) {
                                            if (rect > 0) append(';')
                                            val offset = rect * 4
                                            append(noteSpriteSourceRects[offset]).append(':')
                                            append(noteSpriteSourceRects[offset + 1]).append(':')
                                            append(noteSpriteSourceRects[offset + 2]).append(':')
                                            append(noteSpriteSourceRects[offset + 3])
                                        }
                                    }
                                    android.util.Log.i(
                                        "TjaSpriteKinds",
                                        "window=128 notes=${spriteTextureCounts[0]} noteSrcRects=$sourceRectSummary " +
                                            "mine=${spriteTextureCounts[24]} " +
                                            "swap=${spriteTextureCounts[25]} adlib=${spriteTextureCounts[26]} " +
                                            "kusudama=${spriteTextureCounts[27]} fuseRoll=${spriteTextureCounts[28]} " +
                                            "hitImpact=${spriteTextureCounts[165]} bigImpact=${spriteTextureCounts[166]} panel=${spriteTextureCounts[167]}",
                                    )
                                    spriteTextureCounts.fill(0)
                                    noteSpriteSourceRectCount = 0
                                    spriteDiagnosticFrames = 0
                                }
                            }
                        }
                        if (BuildConfig.DEBUG && hardwareSpriteMode && !gpuNotesLogged && count > 0) {
                            android.util.Log.i(
                                "TjaNoteCanvas",
                                "firstFrameNotes=$count spriteStride=$noteSpriteStride",
                            )
                            gpuNotesLogged = true
                        }
                    } else {
                        pool.cancelWrite(slot)
                        if (count < 0 && count != -2 && !hardwareSpriteFailureLogged) {
                            hardwareSpriteFailureLogged = true
                            runOnUiThread {
                                if (handle != 0L && NativeBridge.nativeEndSeen(handle)) {
                                    requestResultIfEnded()
                                    return@runOnUiThread
                                }
                                if (hardwareSpriteMode && playing && !resultShown) {
                                    android.util.Log.w(
                                        "TjaNoteCanvas",
                                        "hardware sprite collection failed; using raster fallback",
                                    )
                                    switchToSoftwareLaneFallback()
                                } else if (backgroundSpriteCollectionEnabled && playing && !resultShown) {
                                    android.util.Log.w(
                                        "TjaBackground",
                                        "background sprite collection failed; using CPU raster fallback",
                                    )
                                    switchToCpuBackgroundFallback()
                                }
                            }
                        }
                    }
                }
            } finally {
                val current = Thread.currentThread()
                if (hardwareSpriteCollectorThread === current) {
                    hardwareSpriteCollectorThread = null
                }
                if (hardwareSpriteCollectorActive &&
                    (hardwareSpriteMode || backgroundSpriteCollectionEnabled) && playing && !resultShown
                ) {
                    runOnUiThread {
                        if (hardwareSpriteCollectorActive &&
                            (hardwareSpriteMode || backgroundSpriteCollectionEnabled) && playing && !resultShown
                        ) {
                            startHardwareSpriteCollector()
                        }
                    }
                }
            }
        }
        hardwareSpriteCollectorThread = worker
    }

    private fun stopHardwareSpriteCollector() {
        hardwareSpriteCollectorActive = false
        synchronized(hardwareSpriteRequestLock) { hardwareSpriteRequestLock.notifyAll() }
        releasePendingHardwareSpriteFrame()
    }

    private fun switchToCpuBackgroundFallback() {
        if (!backgroundSpriteCollectionEnabled) return
        backgroundSpriteCollectionEnabled = false
        gpuBackgroundMode = false
        gpuBackgroundModeRequested = false
        stopHardwareSpriteCollector()
        backgroundBitmapView.postInvalidateOnAnimation()
    }

    /** Debug-only wire evidence; never reads user chart/audio content. */
    private fun logJudgeBarGeometry(commands: FloatArray, count: Int) {
        if (!BuildConfig.DEBUG || !spriteDiagnosticsEnabled) return
        var judge = -1
        var bar = -1
        val limit = minOf(count, commands.size / noteSpriteStride)
        for (index in 0 until limit) {
            val base = index * noteSpriteStride
            if (judge < 0 && commands[base] == 0f && commands[base + 3] == 0f && commands[base + 4] == 0f) judge = base
            if (bar < 0 && commands[base] == 29f) bar = base
        }
        if (judge < 0) return
        android.util.Log.i("TjaJudgeBarGeometry",
            "raster=${renderWidth}x${renderHeight} t=${commands[judge + 11]} " +
                "judgeX=${commands[judge + 1]} judgeY=${commands[judge + 2]} " +
                "judgeW=${commands[judge + 7]} judgeH=${commands[judge + 8]} " +
                "judgeVx=${commands[judge + 12]} judgeVy=${commands[judge + 13]} " +
                if (bar >= 0) "barX=${commands[bar + 1]} barY=${commands[bar + 2]} barVx=${commands[bar + 12]} barVy=${commands[bar + 13]}"
                else "bar=none")
    }

    private fun releasePendingHardwareSpriteFrame() {
        val frame = pendingHardwareSpriteFrame ?: return
        pendingHardwareSpriteFrame = null
        hardwareSpriteFrames?.release(frame)
    }

    private fun recordSpriteCollectionCost(costNs: Long, count: Int) {
        if (!BuildConfig.DEBUG) return
        spriteCollectCostNs[spriteCollectCostCount and 127] = costNs
        spriteCollectCount += count
        spriteCollectCostCount++
        if (spriteCollectCostCount % 128 != 0) return
        val sorted = spriteCollectCostNs.clone().apply { sort() }
        val p95 = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        android.util.Log.i(
            "TjaSpriteCollectCost",
            "window=128 p95Ms=${"%.3f".format(java.util.Locale.US, p95)} " +
                "maxMs=${"%.3f".format(java.util.Locale.US, sorted.last() / 1_000_000.0)} " +
                "meanSprites=${spriteCollectCount / 128.0}",
        )
        spriteCollectCount = 0L
    }

    private fun recordDoFrameCost(costNs: Long) {
        if (!BuildConfig.DEBUG) return
        doFrameCostNs[doFrameCostCount and 127] = costNs
        doFrameCostCount++
        if (doFrameCostCount % 128 != 0) return
        val sorted = doFrameCostNs.clone().apply { sort() }
        android.util.Log.i(
            "TjaDoFrameCost",
            "window=128 p95Ms=${"%.3f".format(java.util.Locale.US, sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0)} " +
                "maxMs=${"%.3f".format(java.util.Locale.US, sorted.last() / 1_000_000.0)}",
        )
    }

    private fun fadeLoadingTransitionFrame() {
        val view = loadingTransitionView ?: return
        // The static foreground can arrive before the lane and backdrop.
        // Keep the complete loading scene until all retained layers exist.
        val foregroundReady = synchronized(frameLock) { displayedFrame >= 0 }
        val laneReady = if (hardwareSpriteMode) hardwareSpriteFrames?.hasPublishedFrame() == true
            else synchronized(laneFrameLock) { laneDisplayedFrame >= 0 }
        val backgroundReady = synchronized(backgroundFrameLock) { backgroundDisplayedFrame >= 0 }
        if (!foregroundReady || !laneReady || !backgroundReady || loadingTransitionReleasePending) return
        loadingTransitionReleasePending = true
        // Published bitmaps are not yet a composed window frame. Keep the
        // cover for the GPU draw/commit so the curtain cannot appear a frame late.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && root.isHardwareAccelerated) {
            root.viewTreeObserver.registerFrameCommitCallback {
                root.post { releaseLoadingTransitionFrame(view) }
            }
            root.invalidate()
        } else {
            root.postOnAnimation { root.postOnAnimation { releaseLoadingTransitionFrame(view) } }
        }
    }

    private fun releaseLoadingTransitionFrame(view: ImageView) {
        if (loadingTransitionView !== view) return
        loadingTransitionReleasePending = false
        loadingFinished = true
        hideLoadingMrec()
        val transition = loadingTransitionFrame
        loadingTransitionView = null
        loadingTransitionFrame = null
        // OpenTaiko's CActFIFOStart FadeIn opens over the gameplay stage from
        // its first frame; the session curtain covers the swap, so the static
        // loading view is dismissed immediately instead of cross-fading.
        (view.parent as? ViewGroup)?.removeView(view)
        retryLoadingFrame = transition
        restoreGameplayOverlayOrder()
        // The loading scene and its 800 ms opening curtain have no pause HUD.
        pauseButton?.postDelayed({
            if (playing && !trainingEnabled && !resultShown && !isFinishing && !isDestroyed) {
                pauseButton?.visibility = android.view.View.VISIBLE
            }
        }, 800L)
        if (BuildConfig.DEBUG) android.util.Log.i("TjaStage", "stage=gameplay uptimeMs=${android.os.SystemClock.uptimeMillis()}")
    }

    private fun retryFromSongLoading() {
        intent.putExtra(EXTRA_AUTO_PLAY, PlayOptionPreferences.autoPlay(this))
        intent.putExtra(EXTRA_SKIN, NativeSkin.ensure(this))
        val meta = intent.getStringExtra("loadingSongMeta")?.split('\t')
        var rebuilt: Bitmap? = null
        if (meta != null && meta.firstOrNull()?.isNotEmpty() == true) {
            NativeBridge.nativeInvalidateSongLoading()
            val image=Bitmap.createBitmap(renderWidth,renderHeight,Bitmap.Config.ARGB_8888)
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

    private fun restoreGameplayOverlayOrder() {
        // The physical-window drum stays above every stage raster and curtain.
        touchDrum?.invalidate()
        endingBitmapView.visibility =
            if (endingShown && !resultShown && !gpuEndingEnabled) android.view.View.VISIBLE else android.view.View.GONE
        gpuNotesView.bringToFront()
        touchDrum?.bringToFront()
        if (endingShown && gpuEndingEnabled && !resultShown) gpuNotesView.bringToFront()
        if (endingBitmapView.visibility == android.view.View.VISIBLE) endingBitmapView.bringToFront()
        pauseButton?.bringToFront()
        pauseChrome?.bringToFront()
        settingsChrome?.bringToFront()
        updateJudgeCountDisplay()
        if (trainingEnabled) updateTrainingView()
    }

    private fun audioByteCount(): Int =
        intent.getStringExtra(EXTRA_AUDIO)?.let { runCatching { File(it).length().toInt() }.getOrNull() }
            ?: 0

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).roundToInt().coerceAtLeast(value)

    private var dumpFrames = 0
    @Volatile private var resultShown = false
    @Volatile private var resultTransitionPending = false
    @Volatile private var endingShown = false
    private var endingLayerRaised = false

    // ---- frame pacing instrumentation (debug builds, TjaFrame equivalent) ----
    private val frameDeltasUs = LongArray(128)
    private var frameDeltaIdx = 0
    private var lastFrameNs = 0L
    @Volatile private var requestedRefreshRate = 0f
    private val pointerKinds = HashMap<Int, Int>(4)
    private var inputDebugCount = 0
    private val renderCostNs = LongArray(128)
    private val setPixelsCostNs = LongArray(128)
    private val canvasCostNs = LongArray(128)
    private var renderCostIdx = 0
    private val presentedDeltasUs = LongArray(128)
    private var presentedDeltaIdx = 0
    private var lastPresentedNs = 0L
    private val lanePresentedDeltasUs = LongArray(128)
    private var lanePresentedDeltaIdx = 0
    private var lastLanePresentedNs = 0L
    private val laneRasterDeltasUs = LongArray(128)
    private var laneRasterDeltaIdx = 0
    private var lastLaneRasterNs = 0L
    private val laneRenderCostNs = LongArray(128)
    private var laneRenderCostIdx = 0
    private val laneTextureDeltasUs = LongArray(128)
    private var laneTextureDeltaIdx = 0
    private var lastLaneTextureNs = 0L
    private val backgroundPresentedDeltasUs = LongArray(128)
    private var backgroundPresentedDeltaIdx = 0
    private var lastBackgroundPresentedNs = 0L

    private fun recordRenderCost(renderNs: Long, setPixelsNs: Long, canvasNs: Long) {
        if (!BuildConfig.DEBUG) return
        val index = renderCostIdx and 127
        renderCostNs[index] = renderNs
        setPixelsCostNs[index] = setPixelsNs
        canvasCostNs[index] = canvasNs
        renderCostIdx++
        if (renderCostIdx % 128 != 0) return
        fun percentile(values: LongArray, fraction: Double): Long {
            val sorted = values.clone()
            sorted.sort()
            return sorted[(sorted.lastIndex * fraction).toInt()]
        }
        val renderP95 = percentile(renderCostNs, 0.95) / 1_000_000.0
        val setPixelsP95 = percentile(setPixelsCostNs, 0.95) / 1_000_000.0
        val canvasP95 = percentile(canvasCostNs, 0.95) / 1_000_000.0
        val total = LongArray(128) { renderCostNs[it] + setPixelsCostNs[it] + canvasCostNs[it] }
        val totalP95 = percentile(total, 0.95) / 1_000_000.0
        val totalMax = total.maxOrNull()?.div(1_000_000.0) ?: 0.0
        android.util.Log.i(
            "TjaFrameCost",
            "window=128 renderP95=${"%.3f".format(java.util.Locale.US, renderP95)} " +
                "setPixelsP95=${"%.3f".format(java.util.Locale.US, setPixelsP95)} " +
                "canvasP95=${"%.3f".format(java.util.Locale.US, canvasP95)} " +
                "totalP95=${"%.3f".format(java.util.Locale.US, totalP95)} " +
                "totalMax=${"%.3f".format(java.util.Locale.US, totalMax)}"
        )
    }

    private fun recordFrameDelta(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastFrameNs = frameTimeNanos
            return
        }
        if (lastFrameNs != 0L) {
            frameDeltasUs[frameDeltaIdx and 127] = (frameTimeNanos - lastFrameNs) / 1_000
            frameDeltaIdx++
            if (frameDeltaIdx % 128 == 0) {
                val sorted = frameDeltasUs.clone().apply { sort() }
                val meanUs = frameDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val minUs = sorted.first()
                val maxUs = sorted.last()
                val pacing = framePacingOutliers(frameDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaFrameRate",
                    "window=128 requestedHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
                        "meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us minUs=$minUs maxUs=$maxUs " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastFrameNs = frameTimeNanos
    }

    private fun recordPresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastPresentedNs = frameTimeNanos
            return
        }
        if (lastPresentedNs != 0L) {
            presentedDeltasUs[presentedDeltaIdx and 127] =
                (frameTimeNanos - lastPresentedNs) / 1_000
            presentedDeltaIdx++
            if (presentedDeltaIdx % 128 == 0) {
                val sorted = presentedDeltasUs.clone().apply { sort() }
                val meanUs = presentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(presentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaPresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastPresentedNs = frameTimeNanos
    }

    private fun recordLanePresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastLanePresentedNs = frameTimeNanos
            return
        }
        if (lastLanePresentedNs != 0L) {
            lanePresentedDeltasUs[lanePresentedDeltaIdx and 127] =
                (frameTimeNanos - lastLanePresentedNs) / 1_000
            lanePresentedDeltaIdx++
            if (lanePresentedDeltaIdx % 128 == 0) {
                val sorted = lanePresentedDeltasUs.clone().apply { sort() }
                val meanUs = lanePresentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(lanePresentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaLanePresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastLanePresentedNs = frameTimeNanos
    }

    private fun recordLaneRenderCost(costNs: Long) {
        if (!BuildConfig.DEBUG) return
        laneRenderCostNs[laneRenderCostIdx and 127] = costNs
        laneRenderCostIdx++
        if (laneRenderCostIdx % 128 != 0) return
        val sorted = laneRenderCostNs.clone().apply { sort() }
        val p95 = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        val max = sorted.last() / 1_000_000.0
        android.util.Log.i(
            "TjaLaneCost",
            "window=128 p95Ms=${"%.3f".format(java.util.Locale.US, p95)} " +
                "maxMs=${"%.3f".format(java.util.Locale.US, max)}"
        )
    }

    private fun recordLaneStageCosts(stageTimesNs: LongArray, totalNs: Long) {
        if (!BuildConfig.DEBUG) return
        val sample = laneStageSampleCount and 127
        val sessionStagesNs = stageTimesNs[0] + stageTimesNs[1] + stageTimesNs[2] +
            stageTimesNs[3] + stageTimesNs[4] + stageTimesNs[5] + stageTimesNs[6]
        val frameClearAndOtherNs = (stageTimesNs[9] - sessionStagesNs).coerceAtLeast(0L)
        val accountedNs = sessionStagesNs + stageTimesNs[7] + stageTimesNs[8] +
            frameClearAndOtherNs + stageTimesNs[10] + stageTimesNs[11] + stageTimesNs[12]
        laneStageSamplesNs[0][sample] = stageTimesNs[0]
        laneStageSamplesNs[1][sample] = stageTimesNs[1]
        laneStageSamplesNs[2][sample] = stageTimesNs[2]
        laneStageSamplesNs[3][sample] = stageTimesNs[3]
        laneStageSamplesNs[4][sample] = stageTimesNs[4]
        laneStageSamplesNs[5][sample] = stageTimesNs[5]
        laneStageSamplesNs[6][sample] = stageTimesNs[6]
        laneStageSamplesNs[7][sample] = stageTimesNs[7]
        laneStageSamplesNs[8][sample] = stageTimesNs[8]
        laneStageSamplesNs[9][sample] = frameClearAndOtherNs
        laneStageSamplesNs[10][sample] = stageTimesNs[10]
        laneStageSamplesNs[11][sample] = stageTimesNs[11]
        laneStageSamplesNs[12][sample] = stageTimesNs[12]
        laneStageSamplesNs[13][sample] = (totalNs - accountedNs).coerceAtLeast(0L)
        laneStageSampleCount++
        if (laneStageSampleCount % 128 != 0) return
        val p95 = DoubleArray(laneStageSamplesNs.size)
        for (index in laneStageSamplesNs.indices) {
            val sorted = laneStageSamplesNs[index].clone().apply { sort() }
            p95[index] = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        }
        android.util.Log.i(
            "TjaLaneCostParts",
            "window=128 snapshotP95Ms=${"%.3f".format(java.util.Locale.US, p95[0])} " +
                "backgroundBarsP95Ms=${"%.3f".format(java.util.Locale.US, p95[1])} " +
                "notesSenotesP95Ms=${"%.3f".format(java.util.Locale.US, p95[2])} " +
                "gaugeTaikoP95Ms=${"%.3f".format(java.util.Locale.US, p95[3])} " +
                "hitEffectsP95Ms=${"%.3f".format(java.util.Locale.US, p95[4])} " +
                "flyingNotesP95Ms=${"%.3f".format(java.util.Locale.US, p95[5])} " +
                "scoreJudgeP95Ms=${"%.3f".format(java.util.Locale.US, p95[6])} " +
                "bitmapInfoP95Ms=${"%.3f".format(java.util.Locale.US, p95[7])} " +
                "bitmapLockP95Ms=${"%.3f".format(java.util.Locale.US, p95[8])} " +
                "frameClearOtherP95Ms=${"%.3f".format(java.util.Locale.US, p95[9])} " +
                "pixelConvertP95Ms=${"%.3f".format(java.util.Locale.US, p95[10])} " +
                "bitmapUnlockP95Ms=${"%.3f".format(java.util.Locale.US, p95[11])} " +
                "spriteCopyP95Ms=${"%.3f".format(java.util.Locale.US, p95[12])} " +
                "remainingP95Ms=${"%.3f".format(java.util.Locale.US, p95[13])}"
        )
    }

    private fun recordGpuNoteDrawCost(costNs: Long) {
        if (!BuildConfig.DEBUG) return
        gpuNoteDrawCostNs[gpuNoteDrawCostCount and 127] = costNs
        gpuNoteDrawCostCount++
        if (gpuNoteDrawCostCount % 128 != 0) return
        val sorted = gpuNoteDrawCostNs.clone().apply { sort() }
        val p95 = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        val max = sorted.last() / 1_000_000.0
        android.util.Log.i(
            "TjaGpuNoteCost",
            "window=128 p95Ms=${"%.3f".format(java.util.Locale.US, p95)} " +
                "maxMs=${"%.3f".format(java.util.Locale.US, max)}"
        )
    }

    private fun recordGpuNoteFrame(frameTimeNanos: Long) {
        lastContinuousGpuNoteFrameNs = frameTimeNanos
        if (!BuildConfig.DEBUG) {
            lastGpuNoteFrameNs = frameTimeNanos
            return
        }
        if (lastGpuNoteFrameNs != 0L) {
            gpuNoteFrameDeltasUs[gpuNoteFrameDeltaCount and 127] =
                (frameTimeNanos - lastGpuNoteFrameNs) / 1_000L
            gpuNoteFrameDeltaCount++
            if (gpuNoteFrameDeltaCount % 128 == 0) {
                val sorted = gpuNoteFrameDeltasUs.clone().apply { sort() }
                val meanUs = gpuNoteFrameDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(gpuNoteFrameDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaGpuNoteRate",
                    "phase=${if (endingShown) "ending" else "gameplay"} window=128 displayHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
                        "meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "missedVsyncs=${pacing.missedVsyncs} measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastGpuNoteFrameNs = frameTimeNanos
    }

    /** Measures fresh software lane frames, not View invalidations that may
     * simply repaint an older bitmap while the raster worker is behind. */
    private fun recordLaneRasterOutput(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastLaneRasterNs = frameTimeNanos
            return
        }
        if (lastLaneRasterNs != 0L) {
            laneRasterDeltasUs[laneRasterDeltaIdx and 127] =
                (frameTimeNanos - lastLaneRasterNs) / 1_000
            laneRasterDeltaIdx++
            if (laneRasterDeltaIdx % 128 == 0) {
                val sorted = laneRasterDeltasUs.clone().apply { sort() }
                val meanUs = laneRasterDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(laneRasterDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaLaneRasterRate",
                    "window=128 displayHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
                        "targetHz=${"%.2f".format(java.util.Locale.US, laneRasterRateGate.targetRate(requestedRefreshRate))} " +
                        "meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastLaneRasterNs = frameTimeNanos
    }

    /** Count updates acknowledged by TextureView, after SurfaceTexture has
     * consumed the posted canvas. This distinguishes actual overlay updates
     * from worker-side lock/unlock timing. */
    private fun recordLaneTextureFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastLaneTextureNs = frameTimeNanos
            return
        }
        if (lastLaneTextureNs != 0L) {
            laneTextureDeltasUs[laneTextureDeltaIdx and 127] =
                (frameTimeNanos - lastLaneTextureNs) / 1_000
            laneTextureDeltaIdx++
            if (laneTextureDeltaIdx % 128 == 0) {
                val sorted = laneTextureDeltasUs.clone().apply { sort() }
                val meanUs = laneTextureDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(laneTextureDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaLaneTextureRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastLaneTextureNs = frameTimeNanos
    }

    private fun recordBackgroundPresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastBackgroundPresentedNs = frameTimeNanos
            return
        }
        if (lastBackgroundPresentedNs != 0L) {
            backgroundPresentedDeltasUs[backgroundPresentedDeltaIdx and 127] =
                (frameTimeNanos - lastBackgroundPresentedNs) / 1_000
            backgroundPresentedDeltaIdx++
            if (backgroundPresentedDeltaIdx % 128 == 0) {
                val sorted = backgroundPresentedDeltasUs.clone().apply { sort() }
                val meanUs = backgroundPresentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(backgroundPresentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaBackgroundPresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastBackgroundPresentedNs = frameTimeNanos
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!renderActive) return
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
            if (BuildConfig.DEBUG && dumpFrames % 180 == 0) {
                val diag = IntArray(5)
                NativeBridge.nativeDiag(handle, diag)
                android.util.Log.i("TjaSlice", "diag skin=${diag[4]} comboAssets=${diag[0]} comboVoices=${diag[1]} nowMs=${diag[2]} score=${diag[3]} renderW=$renderWidth renderH=$renderHeight rasterReady=${renderCostNs > 0}")
                val result = LongArray(20)
                NativeBridge.nativeResult(handle, result)
                android.util.Log.i(
                    "TjaSlice",
                    "result score=${result[0]} perfect=${result[1]} good=${result[2]} bad=${result[3]} roll=${result[4]} combo=${result[7]} gauge=${java.lang.Double.longBitsToDouble(result[8])} cleared=${result[9]} allPerfect=${result[13]}"
                )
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
            if (BuildConfig.DEBUG && spriteDiagnosticsEnabled && !hardwareSpriteMode &&
                frameTimeNanos - lastJudgeBarDiagnosticNs >= 200_000_000L) {
                lastJudgeBarDiagnosticNs = frameTimeNanos
                val count = NativeBridge.nativeJudgeBarGeometry(handle, judgeBarDiagnosticCommands, renderWidth, renderHeight)
                if (count > 0) logJudgeBarGeometry(judgeBarDiagnosticCommands, count)
            }
            if (!hardwareSpriteMode) laneBitmapView.postInvalidateOnAnimation()
            gpuLaneUnderlayView.postInvalidateOnAnimation()
            gpuNotesView.postInvalidateOnAnimation()
        }
        if (renderActive) {
            renderChoreographer?.postFrameCallback(this)
        }
        if (BuildConfig.DEBUG) recordDoFrameCost(System.nanoTime() - doFrameStartNs)
    }

    private fun onGameTouch(event: MotionEvent, kind: Int): Boolean {
        if (handle == 0L) return super.onTouchEvent(event)
        if (resultShown) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN) confirmResult("touch-drum")
            return true
        }
        if (loadingTransitionView != null) return true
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

    private fun requestLaneFrameForInput() {
        if (!playing || resultShown) return
        if (hardwareSpriteMode || backgroundSpriteCollectionEnabled) {
            synchronized(hardwareSpriteRequestLock) {
                hardwareSpriteRequest++
                hardwareSpriteRequestLock.notifyAll()
            }
        }
        if (laneRasterActive) {
            synchronized(laneFrameLock) {
                laneFrameRequest++
                laneFrameLock.notifyAll()
            }
            laneBitmapView.postInvalidateOnAnimation()
        }
        gpuLaneUnderlayView.postInvalidateOnAnimation()
        gpuNotesView.postInvalidateOnAnimation()
    }

    private fun tapAtAudioHead(
        kind: Int,
        eventTimeMs: Long,
        eventTimeNanos: Long? = null,
    ) {
        if (handle!=0L && trainingEnabled && trainingView?.handleDrum(kind)==true) return
        if (handle == 0L || !canSubmitGameplayInput(playing, paused, resultShown, loadingTransitionView != null)) return
        // Keep the audio-head sample in the same monotonic nanosecond domain
        // on every supported Android version. Older MotionEvent APIs expose
        // only millisecond event timestamps, so retain that source precision
        // while avoiding a second millisecond-quantized sample window.
        val eventTimestampNanos = audioEventTimestampNanos(Build.VERSION.SDK_INT, eventTimeMs, eventTimeNanos)
        // System.nanoTime uses Android's uptime clock domain and remains
        // available on older supported APIs; SystemClock.uptimeNanos is API 35+.
        val sampleStartNanos = System.nanoTime()
        val playedFrames = audioHeadClock.samplePlayedFrames()
        val sampleEndNanos = System.nanoTime()
        if (playedFrames < 0L) {
            NativeBridge.nativeTapAtKind(handle, kind, eventTimeMs)
            drumAudio?.dispatch(handle, true, uiDrumCommands)
            requestLaneFrameForInput()
            return
        }
        val sampledAtNanos = sampleStartNanos + (sampleEndNanos - sampleStartNanos) / 2
        if (BuildConfig.DEBUG && (inputDebugCount < 12 || spriteDiagnosticsEnabled)) {
            val rate = audioRate.takeIf { it > 0 } ?: NativeBridge.nativeSampleRate(handle)
            val estimatedAudioMs = estimateAudioEventTimeMs(
                playedFrames,
                rate,
                sessionLeadInMs,
                eventTimestampNanos,
                sampledAtNanos,
            )
            android.util.Log.i(
                "TjaInputClock",
                "kind=$kind eventNanos=$eventTimestampNanos sampledNanos=$sampledAtNanos " +
                    "playedFrames=$playedFrames rate=$rate leadInMs=$sessionLeadInMs " +
                    "estimatedAudioMs=${"%.3f".format(java.util.Locale.US, estimatedAudioMs)}",
            )
        }
        NativeBridge.nativeTapAtKindWithAudioHead(
            handle,
            kind,
            eventTimestampNanos,
            sampledAtNanos,
            playedFrames,
        )
        drumAudio?.dispatch(handle, true, uiDrumCommands)
        requestLaneFrameForInput()
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = true

    private fun logicalPoint(viewX: Float, viewY: Float): Pair<Float, Float>? =
        gameLogicalPoint(viewX, viewY, root.width, root.height, resolutionX, resolutionY)

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if(trainingEnabled && trainingView?.dispatchPriorityTouch(event)==true)return true
        return super.dispatchTouchEvent(event)
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        // Registered gamepad confirm buttons must reach the drum before a
        // focused Android control consumes them. Pause keeps normal UI navigation.
        if (handle != 0L && !paused && NativePlayerPreferences.keyKind(this, event.keyCode) != null) {
            if (event.action == KeyEvent.ACTION_DOWN) return onKeyDown(event.keyCode, event)
            if (event.action == KeyEvent.ACTION_UP) return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        if (trainingEnabled && (event?.repeatCount ?: 0)==0 && trainingView?.handleKey(keyCode)==true) return true
        if (resultShown && (NativePlayerPreferences.keyKind(this, keyCode) in listOf(0,1) || keyCode in intArrayOf(KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE,
                KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_F,
                KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_K))) {
            if ((event?.repeatCount ?: 0) == 0) confirmResult("key:$keyCode")
            return true
        }
        val kind = if ((event?.repeatCount ?: 0) == 0) NativePlayerPreferences.keyKind(this, keyCode) else null
        if (kind != null) {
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
    override fun onBackPressed() {
        handleBack()
    }

    private fun handleBack() {
        if (handle == 0L) {
            NativeWindow.finishWithoutTransition(this)
        } else if (resultShown) {
            returnFromResult()
        } else if (paused) {
            resumePlayback()
        } else {
            pausePlayback()
        }
    }

    private fun showResult() {
        if (BuildConfig.DEBUG && !resultShown) android.util.Log.i("TjaStage", "stage=result uptimeMs=${SystemClock.uptimeMillis()}")
        if (resultShown || resultTransitionPending) return
        resultTransitionPending = true
        beginResultTransition()
    }

    /** CActImplClearAnimation has faded fully to black at this boundary.
     *  Commit that black frame before saving or allocating the result buffers. */
    private fun beginResultTransition() {
        val cover = ImageView(this).apply {
            setBackgroundColor(android.graphics.Color.BLACK)
            isClickable = true
        }
        resultTransitionCover = cover
        root.addView(cover, android.widget.FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT,
        ))
        NativeWindow.afterFrameCommit(cover) {
            if (resultTransitionCover !== cover || isDestroyed || isFinishing) return@afterFrameCommit
            if (BuildConfig.DEBUG) android.util.Log.i("TjaResult", "black cover committed; preparing result")
            prepareResultStage()
        }
    }

    private fun prepareResultStage() {
        if (resultShown || isDestroyed || isFinishing) {
            resultTransitionPending = false
            return
        }
        synchronized(audioTrackLock) {
            NativeBridge.nativeHoldResultPresentation(handle, true)
            resultShown = true
            judgeCountView?.visibility=android.view.View.GONE
        }
        recordSaveData()
        backgroundRasterActive = false
        backgroundWorkerEpoch.invalidate()
        synchronized(backgroundFrameLock) { backgroundFrameLock.notifyAll() }
        stopHardwareSpriteCollector()
        // The result uses the foreground raster worker; the gameplay lane is
        // hidden and must not keep consuming a full-refresh CPU budget.
        laneRasterActive = false
        laneWorkerEpoch.invalidate()
        synchronized(laneFrameLock) { laneFrameLock.notifyAll() }
        pauseButton?.visibility = android.view.View.GONE
        switchToResultRasterResolution()
        resultActions?.let { (it.parent as? ViewGroup)?.removeView(it) }
        val actions = ResultActionView(this) { confirmResult("touch") }
        resultActions = actions
        root.addView(
            actions,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
        resultTransitionCover?.bringToFront()
        touchDrum?.visibility = android.view.View.VISIBLE
    }

    /** Raises the opaque result frame above the gameplay overlays once it is
     *  committed, then retires the now-covered gameplay layers. */
    private fun hideLoadingMrec() {
        if (BuildConfig.DEBUG) android.util.Log.i("TjaAds", "hideLoadingMrec overlay=${loadingMrecOverlay != null} mrec=${loadingMrec != null}")
        loadingMrec?.destroyAd()
        loadingMrec = null
        loadingMrecOverlay?.let { overlay ->
            (overlay.parent as? ViewGroup)?.removeView(overlay)
        }
        loadingMrecOverlay = null
    }

    private fun revealDrawnResult() {
        if (resultLayerRaised) return
        resultLayerRaised = true
        // Reorder and retire gameplay while the opaque cover is still present.
        // Commit that composition before removing the cover; TextureView layer
        // retirement may otherwise expose one old gameplay frame.
        staticForegroundBitmapView.bringToFront()
        dynamicSurfaceView.visibility = android.view.View.GONE
        laneBitmapView.visibility = android.view.View.GONE
        laneTextureView.visibility = android.view.View.GONE
        gpuLaneUnderlayView.visibility = android.view.View.GONE
        gpuNotesView.visibility = android.view.View.GONE
        backgroundBitmapView.visibility = android.view.View.GONE
        backgroundTextureView.visibility = android.view.View.GONE
        endingBitmapView.visibility = android.view.View.GONE
        resultTransitionCover?.bringToFront()
        NativeWindow.afterFrameCommit(staticForegroundBitmapView) {
            if (isDestroyed || isFinishing) return@afterFrameCommit
            NativeBridge.nativeHoldResultPresentation(handle, false)
            resultTransitionCover?.let { root.removeView(it) }
            resultTransitionCover = null
            resultActions?.bringToFront()
            settingsChrome?.visibility = android.view.View.VISIBLE
            if (BuildConfig.DEBUG) android.util.Log.i("TjaResult", "result layer raised after first frame commit")
        }
    }

    /** Persists the finished play into the select HUD's save file. */
    private fun recordSaveData() {
        if (trainingEnabled) return
        val chartPath = intent.getStringExtra(EXTRA_CHART) ?: return
        val course = intent.getIntExtra(EXTRA_COURSE, -1)
        if (course < 0) return
        val result = LongArray(21)
        NativeBridge.nativeResult(handle, result)
        val cleared = result[9] != 0L
        runCatching {
            val medals = NativeBridge.nativeRecordGameResult(
                java.io.File(filesDir, "save/scores.dat").absolutePath,
                chartPath,
                course,
                intent.getIntExtra(EXTRA_COURSE_LEVEL, -1),
                result[0],
                result[1],
                result[2],
                result[3],
                result[5],
                cleared,
                intent.getBooleanExtra(EXTRA_AUTO_PLAY, false),
                result[20],
            )
            if (BuildConfig.DEBUG) {
                android.util.Log.i("TjaGame", "recorded result medals=$medals")
            }
        }
    }

    private fun switchToResultRasterResolution() {
        val size = viewportRenderResolution(
            configuredRenderWidth,
            configuredRenderHeight,
            root.width,
            root.height,
        )
        if (size.first == renderWidth && size.second == renderHeight) return
        rasterActive = false
        rasterWorkerEpoch.invalidate()
        synchronized(frameLock) { frameLock.notifyAll() }
        val previousRaster = rasterThread
        if (previousRaster != null && previousRaster.isAlive && Thread.currentThread() !== previousRaster) {
            val generation = ++resultRasterResizeGeneration
            thread(start = true, name = "tja-result-resize") {
                runCatching { previousRaster.join() }
                runOnUiThread {
                    if (generation != resultRasterResizeGeneration || isFinishing || isDestroyed || !resultShown) {
                        return@runOnUiThread
                    }
                    if (rasterThread === previousRaster) rasterThread = null
                    applyResultRasterResolution(size)
                }
            }
            return
        }
        rasterThread = null
        applyResultRasterResolution(size)
    }

    private fun applyResultRasterResolution(size: Pair<Int, Int>) {
        renderWidth = size.first
        renderHeight = size.second
        frameBitmaps = Array(6) {
            Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }
        frameRenderCostNs = LongArray(frameBitmaps!!.size)
        frameIsResult = BooleanArray(frameBitmaps!!.size)
        frameIsEnding = BooleanArray(frameBitmaps!!.size)
        retiredFrameIndices = RetiredFrameIndices(3)
        synchronized(frameLock) {
            displayedFrame = -1
            readyFrame = -1
            inFlightFrame = -1
            frameRenderCostNs.fill(0L)
            frameLock.notifyAll()
        }
        staticForegroundBitmapView.clearBitmap()
        staticForegroundBitmapView.useHardwareLayerForResult()
        if (BuildConfig.DEBUG) android.util.Log.i("TjaRefresh", "resultRaster=${renderWidth}x$renderHeight")
        startRasterLoop()
    }

    override fun onPause() {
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
        if (handle != 0L) NativeBridge.nativePlayerVolumes(handle, NativePlayerPreferences.music(this)/100f,
            NativePlayerPreferences.effects(this)/100f, PlayOptionPreferences.options(this).split(',')[12] != "0")
        if (trainingEnabled && paused && handle != 0L && trainingView != null) {
            val state=org.json.JSONObject(NativeBridge.nativeTrainingState(handle))
            val bpm=NativePlayerPreferences.fixedBpm(this)
            val scroll=NativePlayerPreferences.trainingFixedScroll(this)
            if(kotlin.math.abs(state.optDouble("fixedBpm")-bpm)>0.0001 || kotlin.math.abs(state.optDouble("fixedScroll")-scroll)>0.0001) {
                NativeBridge.nativeTrainingCommand(handle,if(scroll>0f) 19 else 18,if(scroll>0f) scroll.toDouble() else bpm.toDouble())
                refreshTrainingScene()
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

    private fun startWhenDisplayReady() {
        if (isFinishing || !window.decorView.hasWindowFocus()) return
        val display = activeDisplay()
        val modesReady = android.os.Build.VERSION.SDK_INT < 23 ||
            display?.supportedModes?.isNotEmpty() == true
        if (root.width <= root.height || !modesReady) {
            root.postDelayed({ startWhenDisplayReady() }, 16L)
            return
        }
        requestHighRefresh(null)
        if (handle != 0L && !playing && !paused && !resultShown) startAudioAndRender()
    }

    override fun onDestroy() {
        activityDestroyed = true
        hideLoadingMrec()
        trainingBanner?.destroyAd()
        trainingBanner = null
        trainingBannerOverlay?.let { overlay ->
            (overlay.parent as? ViewGroup)?.removeView(overlay)
        }
        trainingBannerOverlay = null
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

    private fun stopEverything() {
        resultRasterResizeGeneration++
        synchronized(audioTrackLock) {
            playing = false
            paused = false
            pausedByLifecycle = false
            pausedByFocus = false
            audioHeadClock.clear()
            audioTrack?.let { try { it.stop(); it.release() } catch (_: Exception) {} }
            audioTrack = null
            audioHeadBaseFrames = 0L
        }
        dynamicSurfaceView.visibility = android.view.View.GONE
        laneBitmapView.visibility = android.view.View.GONE
        backgroundBitmapView.visibility = android.view.View.GONE
        backgroundTextureView.visibility = android.view.View.GONE
        staticForegroundBitmapView.visibility = android.view.View.GONE
        pauseButton?.visibility = android.view.View.GONE
        stopRenderLoop()
        abandonAudioFocus()
        releasePausedScene()
        pauseOverlay?.let { (it.parent as? ViewGroup)?.removeView(it) }
        pauseOverlay = null
        resultActions?.let { (it.parent as? ViewGroup)?.removeView(it) }
        resultActions = null
    }

    private var pausedSceneView: ImageView? = null
    private fun releasePausedScene() {
        resumeCoverPending=false;resumeCoverCommitPending=false
        pausedSceneView?.let { view ->
            (view.parent as? ViewGroup)?.removeView(view)
            (view.drawable as? android.graphics.drawable.BitmapDrawable)?.bitmap?.recycle()
        }
        pausedSceneView = null
    }
    private fun pausePlayback() {
        touchDrum?.cancelReleaseHits()
        if (handle == 0L || paused || resultShown) return
        if(trainingEnabled && !suppressTrainingCue)trainingView?.playCue(NativeTrainingAudio.Cue.PAUSE)
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaPause",
                "phase=pause nowMs=${"%.3f".format(java.util.Locale.US, NativeBridge.nativeNowMs(handle))}"
            )
        }
        synchronized(audioTrackLock) {
            if (paused || resultShown) return
            paused = true
            playing = false
            audioTrack?.let { runCatching { it.pause() } }
        }
        if (trainingEnabled) {
            trainingBusy=true
            synchronized(audioTrackLock) { audioTrack?.let { runCatching { it.flush() } } }
            audioPumpThread?.join()
            synchronized(audioTrackLock) {
                audioTrack?.let { runCatching { it.stop(); it.release() } }
                audioTrack=null; audioHeadBaseFrames=0L
            }
            stopRenderLoop()
            // Drain old producers before seeking or reusing their retained layers.
            listOf(hardwareSpriteCollectorThread,rasterThread,backgroundRasterThread,laneRasterThread)
                .filterNotNull().forEach { if(it!==Thread.currentThread()) it.join() }
            hardwareSpriteFrames?.discardPublishedFrame()
            backgroundSpriteFrames?.discardPublishedFrame()
            cachedBackgroundSpriteCount=0
            NativeBridge.nativeTrainingCommand(handle,0,0.0)
            NativeBridge.nativeResetInputTimeline(handle)
            drumAudio?.pause()
            pauseButton?.visibility=android.view.View.GONE
            refreshTrainingScene()
            trainingBusy=false
            return
        }
        drumAudio?.pause()
        pauseButton?.visibility = android.view.View.GONE
        stopRenderLoop()
        NativeBridge.nativeResetInputTimeline(handle)
        releasePausedScene()
        val frozen = Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        if (NativeBridge.nativeRenderBitmap(handle, frozen, renderWidth, renderHeight)) {
            pausedSceneView = ImageView(this).apply {
                scaleType = ImageView.ScaleType.FIT_XY
                setImageBitmap(frozen)
                stageHost.addView(this, android.widget.FrameLayout.LayoutParams(-1,-1))
                bringToFront()
            }
            touchDrum?.bringToFront()
        } else frozen.recycle()
        settingsChrome?.visibility = android.view.View.VISIBLE
        touchDrum?.visibility = android.view.View.VISIBLE
        if (pauseOverlay == null) {
            val overlay = PauseOverlayView(this, ::resumePlayback, ::retryFromSongLoading, { NativeWindow.finishWithoutTransition(this) })
            pauseOverlay = overlay
            stageHost.addWindowOverlay(overlay)
            settingsChrome?.bringToFront()
        }
    }

    private fun resumePlayback() {
        if (handle == 0L || !paused) return
        if(trainingEnabled && !suppressTrainingCue)trainingView?.playCue(NativeTrainingAudio.Cue.RESUME)
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaPause",
                "phase=resume nowMs=${"%.3f".format(java.util.Locale.US, NativeBridge.nativeNowMs(handle))}"
            )
        }
        if (trainingEnabled) NativeBridge.nativeTrainingCommand(handle,11,0.0)
        synchronized(audioTrackLock) {
            paused = false
            pausedByLifecycle = false
            pausedByFocus = false
        }
        if(trainingEnabled && pausedSceneView!=null) resumeCoverPending=true else releasePausedScene()
        pauseOverlay?.let { (it.parent as? ViewGroup)?.removeView(it) }
        pauseOverlay = null
        NativeBridge.nativeResetInputTimeline(handle)
        pauseButton?.visibility = if(trainingEnabled) android.view.View.GONE else android.view.View.VISIBLE
        drumAudio?.resume()
        touchDrum?.visibility = android.view.View.VISIBLE
        laneBitmapView.visibility = if (hardwareSpriteMode) android.view.View.GONE else android.view.View.VISIBLE
        backgroundBitmapView.visibility = android.view.View.VISIBLE
        backgroundTextureView.visibility = android.view.View.GONE
        startAudioAndRender()
        // Resume may raise the full-window drum/GPU layers. Restore the physical pause hit target last.
        restoreGameplayOverlayOrder()
    }

    private inner class DynamicSurfaceCallback : android.view.SurfaceHolder.Callback {
        override fun surfaceCreated(holder: android.view.SurfaceHolder) {
            dynamicSurface = holder.surface
            if (requestedRefreshRate > 1f) applyRefreshRate(dynamicSurface)
        }

        override fun surfaceChanged(
            holder: android.view.SurfaceHolder,
            format: Int,
            width: Int,
            height: Int,
        ) {
            if (requestedRefreshRate > 1f) applyRefreshRate(holder.surface)
        }

        override fun surfaceDestroyed(holder: android.view.SurfaceHolder) {
            if (dynamicSurface === holder.surface) dynamicSurface = null
        }
    }

    private inner class SurfaceCallback : android.view.SurfaceHolder.Callback {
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

    private fun requestHighRefresh(holder: android.view.SurfaceHolder? = null) {
        val request = NativeWindow.requestHighRefresh(window, holder?.surface, "game") ?: return
        requestedRefreshRate = request.requestedHz
        dynamicSurface?.let {
            if (Build.VERSION.SDK_INT >= 30 && it.isValid) applyRefreshRate(it)
        }
        backgroundSurface?.let {
            if (Build.VERSION.SDK_INT >= 30 && it.isValid) applyRefreshRate(it)
        }
    }

    @Suppress("DEPRECATION")
    private fun activeDisplay(): android.view.Display? =
        if (Build.VERSION.SDK_INT >= 30) {
            window.decorView.display
                ?: getSystemService(android.hardware.display.DisplayManager::class.java)
                    ?.getDisplay(android.view.Display.DEFAULT_DISPLAY)
        } else {
            windowManager.defaultDisplay
        }

    private fun applyRefreshRate(target: android.view.Surface?) {
        if (Build.VERSION.SDK_INT < 30 || target == null || !target.isValid) return
        if (Build.VERSION.SDK_INT >= 31) {
            target.setFrameRate(
                requestedRefreshRate,
                android.view.Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
                android.view.Surface.CHANGE_FRAME_RATE_ALWAYS,
            )
        } else {
            target.setFrameRate(
                requestedRefreshRate,
                android.view.Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
            )
        }
    }

    private inner class StaticForegroundBitmapView(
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
            // here would clear the window render target on Android device and erase
            // the animated background below this view. Only the result needs
            // an opaque black base; gameplay must leave the background intact.
            if (resultShown) canvas.drawColor(android.graphics.Color.BLACK)
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
            canvas.drawBitmap(bitmap, 0f, 0f, paint)
            canvas.restore()
            recordPresentedFrame(System.nanoTime())
            if (resultShown && drawnResult) {
                revealDrawnResult()
            }
        }
    }

    /** CActImplClearAnimation overlays the retained lane and live HUD. */
    private inner class EndingBitmapView(context: android.content.Context) : android.view.View(context) {
        private val paint = Paint().apply { isFilterBitmap = false; isAntiAlias = false }
        private val viewport = FittedRasterViewport()
        override fun onDraw(canvas: android.graphics.Canvas) {
            if (!endingShown || resultShown || gpuEndingEnabled) return
            val bitmap = synchronized(frameLock) {
                if (displayedFrame >= 0 && frameIsEnding[displayedFrame]) frameBitmaps?.getOrNull(displayedFrame) else null
            } ?: return
            viewport.update(width, height, renderWidth, renderHeight)
            val save = canvas.save()
            canvas.translate(viewport.offsetX, viewport.offsetY)
            canvas.scale(viewport.scaleX, viewport.scaleY)
            canvas.drawBitmap(bitmap, 0f, 0f, paint)
            canvas.restoreToCount(save)
        }
    }

    /** Present the latest audio-anchored OpenTaiko sprite stream on each vsync. */
    private inner class GpuNotesView(
        context: android.content.Context,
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
                    canvas.drawColor(android.graphics.Color.BLACK)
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
                canvas.save()
                canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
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
                )
                paint.alpha = 255
                paint.colorFilter = null
                canvas.restore()
                if (BuildConfig.DEBUG) {
                    recordGpuNoteDrawCost(System.nanoTime() - drawStartNs)
                }
                recordGpuNoteFrame(System.nanoTime())
            } finally {
                if (pending != null && pending === pendingHardwareSpriteFrame) {
                    pendingHardwareSpriteFrame = null
                    hardwareSpriteFrames?.release(pending)
                } else if (temporary != null) {
                    hardwareSpriteFrames?.release(temporary)
                }
            }
        }
    }

    /** GOGO and hit lane flashes sit below bars/notes in both sprite and
     *  raster-note modes. These full-width layers stay on the GPU. */
    private inner class GpuLaneUnderlayView(
        context: android.content.Context,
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
            val saved = canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
            for (index in 0 until count) {
                val base = index * noteSpriteStride
                if (isGameplayLaneUnderlaySlot(commands[base].roundToInt())) {
                    drawHardwareSpriteCommand(canvas, paint, source, destination, commands, base, spriteNowMs)
                }
            }
            canvas.restoreToCount(saved)
        }
    }

    private inner class LaneBitmapView(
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
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
            canvas.drawBitmap(bitmap, 0f, laneCropTopPx().toFloat(), paint)
            canvas.restore()
            recordLanePresentedFrame(System.nanoTime())
        }
    }

    private inner class LaneTextureListener : android.view.TextureView.SurfaceTextureListener {
        override fun onSurfaceTextureAvailable(
            surface: android.graphics.SurfaceTexture,
            width: Int,
            height: Int,
        ) {
            dynamicSurface?.release()
            dynamicSurface = android.view.Surface(surface)
            if (requestedRefreshRate > 1f) applyRefreshRate(dynamicSurface)
        }

        override fun onSurfaceTextureSizeChanged(
            surface: android.graphics.SurfaceTexture,
            width: Int,
            height: Int,
        ) {
            if (requestedRefreshRate > 1f) applyRefreshRate(dynamicSurface)
        }

        override fun onSurfaceTextureDestroyed(surface: android.graphics.SurfaceTexture): Boolean {
            dynamicSurface?.release()
            dynamicSurface = null
            return true
        }

        override fun onSurfaceTextureUpdated(surface: android.graphics.SurfaceTexture) {
            recordLaneTextureFrame(System.nanoTime())
        }
    }

    private inner class BackgroundTextureListener : android.view.TextureView.SurfaceTextureListener {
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

    private val characterPaint = Paint().apply {isFilterBitmap=false}
    private val characterDestination = RectF()

    /** Called in logical raster coordinates, after the Mtaiko note occluder. */
    private fun drawGameplayCharacters(canvas: android.graphics.Canvas) {
        val bitmap = synchronized(backgroundFrameLock) {
            characterBitmaps?.getOrNull(backgroundDisplayedFrame)
        } ?: return
        val top=backgroundCropTopPx().toFloat()
        characterDestination.set(0f,top,renderWidth.toFloat(),top+backgroundCropHeightPx())
        canvas.drawBitmap(bitmap,null,characterDestination,characterPaint)
    }

    private inner class BackgroundBitmapView(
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
                        canvas.save()
                        canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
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
                        canvas.restore()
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
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
            val top = backgroundCropTopPx().toFloat()
            rasterDestination.set(
                0f,
                top,
                renderWidth.toFloat(),
                top + backgroundCropHeightPx().toFloat(),
            )
            canvas.drawBitmap(bitmap, null, rasterDestination, paint)
            canvas.restore()
        }

        private fun drawFallbackBackground(canvas: android.graphics.Canvas) {
            val bitmap = backgroundFallbackBitmap ?: return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
            val top = backgroundCropTopPx().toFloat()
            rasterDestination.set(
                0f,
                top,
                renderWidth.toFloat(),
                top + backgroundCropHeightPx().toFloat(),
            )
            canvas.drawBitmap(bitmap, null, rasterDestination, paint)
            canvas.restore()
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

    private class PauseButtonView(
        context: android.content.Context,
        private val pause: () -> Unit,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        private var pressed = false
        private var cancelled = false

        init {
            isClickable = true
            isFocusable = true
            contentDescription = NativeLanguage.text(context,"一時停止")
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            val inset = width * 0.08f
            paint.style = android.graphics.Paint.Style.FILL
            paint.color = if (pressed) 0xFFE8E8E8.toInt() else android.graphics.Color.WHITE
            canvas.drawRoundRect(inset, inset, width - inset, height - inset, width * 0.14f, width * 0.14f, paint)
            paint.style = android.graphics.Paint.Style.STROKE
            paint.strokeWidth = (width * 0.055f).coerceAtLeast(3f)
            paint.color = android.graphics.Color.BLACK
            canvas.drawRoundRect(inset, inset, width - inset, height - inset, width * 0.14f, width * 0.14f, paint)
            paint.style = android.graphics.Paint.Style.FILL
            paint.color = android.graphics.Color.BLACK
            val barW = width * 0.12f
            val barH = height * 0.36f
            val gap = width * 0.10f
            val left = width / 2f - gap / 2f - barW
            val top = (height - barH) / 2f
            canvas.drawRoundRect(left, top, left + barW, top + barH, barW, barW, paint)
            canvas.drawRoundRect(left + gap + barW, top, left + gap + barW * 2f, top + barH, barW, barW, paint)
        }

        override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
            when (event.actionMasked) {
                android.view.MotionEvent.ACTION_DOWN -> {
                    pressed = true
                    cancelled = false
                    invalidate()
                    return true
                }
                android.view.MotionEvent.ACTION_MOVE -> {
                    if (pressed && (event.x < 0f || event.x >= width || event.y < 0f || event.y >= height)) {
                        pressed = false
                        cancelled = true
                        invalidate()
                    }
                    return true
                }
                android.view.MotionEvent.ACTION_UP -> {
                    val activate = pauseReleaseShouldActivate(pressed, cancelled, event.x, event.y, width, height)
                    pressed = false
                    cancelled = false
                    invalidate()
                    if (activate) {
                        performClick()
                        pause()
                    }
                    return true
                }
                android.view.MotionEvent.ACTION_CANCEL -> {
                    pressed = false
                    cancelled = false
                    invalidate()
                    return true
                }
            }
            return true
        }

        override fun performClick(): Boolean {
            super.performClick()
            return true
        }
    }

    private class PauseOverlayView(
        context: android.content.Context,
        resume: () -> Unit,
        retry: () -> Unit,
        quit: () -> Unit,
    ) : android.widget.FrameLayout(context) {
        init {
            isClickable = true
            setBackgroundColor(0xB018343E.toInt())
            val density = resources.displayMetrics.density
            val panel = android.widget.LinearLayout(context).apply {
                orientation = android.widget.LinearLayout.VERTICAL
                setPadding((24*density).toInt(), (20*density).toInt(), (24*density).toInt(), (24*density).toInt())
                background = android.graphics.drawable.GradientDrawable().apply {
                    setColor(NativeChrome.BACKGROUND); cornerRadius = 20*density
                }
                addView(android.widget.TextView(context).apply {
                    text = NativeLanguage.text(context,"ポーズ"); textSize = 24f; typeface = NativeChrome.font(context)
                    setTextColor(NativeChrome.INK); gravity = android.view.Gravity.CENTER
                }, android.widget.LinearLayout.LayoutParams(-1, (56*density).toInt()))
                for ((title, action) in listOf("演奏に戻る" to resume, "やりなおす" to retry, "選曲に戻る" to quit)) {
                    addView(android.widget.TextView(context).apply {
                        text = NativeLanguage.text(context,title); textSize = 15f; typeface = NativeChrome.font(context)
                        setTextColor(if (title == "演奏に戻る") android.graphics.Color.WHITE else NativeChrome.ACCENT)
                        gravity = android.view.Gravity.CENTER; isFocusable = true
                        background = android.graphics.drawable.GradientDrawable().apply {
                            setColor(if (title == "演奏に戻る") NativeChrome.ACCENT else android.graphics.Color.WHITE)
                            cornerRadius = 12*density
                        }
                        setOnClickListener { action() }
                    }, android.widget.LinearLayout.LayoutParams(-1, (48*density).toInt()).apply { topMargin = (8*density).toInt() })
                }
            }
            addView(panel, LayoutParams((340*density).toInt(), -2, android.view.Gravity.CENTER))
        }
    }
    private var resultExitPending = false

    private fun returnFromResult() {
        if (resultExitPending || isFinishing || isDestroyed) return
        resultExitPending = true
        val fade = OpenTaikoBlackFadeView(this, intent.getStringExtra(EXTRA_SKIN), resolutionX)
        stageHost.addWindowOverlay(fade, below = touchDrum)
        fade.start(fadeIn = false) {
            ResultReturnFade.publish()
            NativeWindow.finishWithoutTransition(this)
        }
    }

    private fun confirmResult(source: String) {
        if (resultExitPending || handle == 0L) return
        val leave = resultShown && NativeBridge.nativeResultConfirm(handle)
        if (BuildConfig.DEBUG) android.util.Log.i("TjaResultInput", "source=$source leave=$leave uptimeMs=${android.os.SystemClock.uptimeMillis()}")
        if (leave) returnFromResult()
    }

    /** OpenTaiko decide: skip the result animation, then return to selection. */
    private class ResultActionView(context: android.content.Context, confirm: () -> Unit) : android.view.View(context) {
        init {
            isClickable = true
            isFocusable = true
            contentDescription = NativeLanguage.text(context,"結果。太鼓または画面をタップでアニメーションを省略、もう一度タップで選曲へ")
            setOnClickListener { confirm() }
        }
    }
    companion object {
        private val GAME_SESSION_EXECUTOR = Executors.newSingleThreadExecutor { runnable ->
            Thread(runnable, "tja-game-session").apply { isDaemon = true }
        }
        // Keep each fill to one device burst on common 48 kHz Android outputs.
        private const val AUDIO_BLOCK_FRAMES = 192
        private const val BYTES_PER_STEREO_FRAME = 4
        private const val MAX_NOTE_SPRITES = 2048
        const val EXTRA_TRAINING = "training"
        const val EXTRA_CHART = "chart"
        const val EXTRA_SKIN = "skinDir"
        const val EXTRA_AUDIO = "audio"
        const val EXTRA_DON = "don"
        const val EXTRA_KAT = "kat"
        const val EXTRA_LEAD_IN = "leadIn"
        const val EXTRA_AUTO_PLAY = "autoPlay"
        const val EXTRA_COURSE = "course"
        const val EXTRA_COURSE_LEVEL = "courseLevel"
        const val EXTRA_DEBUG_SPRITE_DIAGNOSTICS = "spriteDiagnostics"
    }
}

/** Shared lower-screen drum for gameplay, selection, difficulty, and results. */
internal class TouchDrumView(
    context: android.content.Context,
    private val input: (android.view.MotionEvent, Int) -> Boolean,
    private val gameplayOverlay: ((android.graphics.Canvas, Int, Int) -> Unit)? = null,
    private val illustrationAllowed: () -> Boolean = { true },
    private val releaseHitAllowed: () -> Boolean = { false },
) : android.view.View(context) {
    private data class ShakePulse(val startedNanos: Long)

    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val viewport = FittedRasterViewport()
    private val playerGeometry = FloatArray(7)
    private var sizePercent = 100
    private var heightPercent = 0
    private var diagnosticInputs = 0
    private var gestureActive = false
    private val releaseGesture=ReleaseHitGesture()
    private var releaseEnabled=false
    private var releaseDistancePx=0f
    fun cancelReleaseHits()=releaseGesture.clear()
    @Volatile private var illustrationVisible = true
    @Volatile private var opacityOverride: Float? = null
    private var motionEnabled = true

    init {
        importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
        isClickable = false
        refreshIllustrationSettings()
    }

    fun refreshIllustrationSettings() {
        releaseGesture.clear()
        releaseEnabled=NativePlayerPreferences.releaseHit(context)
        releaseDistancePx=NativePlayerPreferences.releaseHitDistance(context)*resources.displayMetrics.density
        illustrationVisible = NativeDisplayPreferences.touchDrumVisible(context)
        opacityOverride = NativeDisplayPreferences.touchDrumOpacity(context)
        motionEnabled = NativePlayerPreferences.drumMotion(context)
        if (!motionEnabled) shakePulses.clear()
        sizePercent = NativePlayerPreferences.size(context)
        heightPercent = NativePlayerPreferences.height(context)
        invalidate()
    }

    override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
        val index = event.actionIndex.coerceIn(0, (event.pointerCount - 1).coerceAtLeast(0))
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                requestUnbufferedDispatch(event)
                releaseGesture.clear()
                gestureActive = true
                rememberPress(event,index)
                dispatchInput(event, index)
                return true
            }
            android.view.MotionEvent.ACTION_POINTER_DOWN -> {
                if (!gestureActive) return false
                requestUnbufferedDispatch(event)
                rememberPress(event,index)
                dispatchInput(event, index)
                return true
            }
            android.view.MotionEvent.ACTION_MOVE -> {
                if (!gestureActive) return false
                input(event, 0)
                return true
            }
            android.view.MotionEvent.ACTION_POINTER_UP -> {
                if (!gestureActive) return false
                dispatchRelease(event,index)
                input(event, touchKind(event.getX(index), event.getY(index)))
                return true
            }
            android.view.MotionEvent.ACTION_UP -> {
                if (!gestureActive) return false
                dispatchRelease(event,index)
                input(event, touchKind(event.getX(index), event.getY(index)))
                gestureActive = false
                performClick()
                return true
            }
            android.view.MotionEvent.ACTION_CANCEL -> {
                releaseGesture.clear()
                input(event,0)
                val wasActive = gestureActive
                gestureActive = false
                return wasActive
            }
        }
        return gestureActive
    }

    private fun rememberPress(event: android.view.MotionEvent, index: Int) {
        if(releaseEnabled && releaseHitAllowed()) releaseGesture.down(event.getPointerId(index),
            event.getX(index),event.getY(index),touchKind(event.getX(index),event.getY(index)))
    }
    private fun dispatchRelease(event: android.view.MotionEvent,index: Int) {
        val hit=releaseGesture.release(event.getPointerId(index),event.getX(index),event.getY(index),
            touchKind(event.getX(index),event.getY(index)),releaseDistancePx)
        if(!hit || !releaseEnabled || !releaseHitAllowed() || event.flags and android.view.MotionEvent.FLAG_CANCELED != 0) return
        // Reuse the press path, preserving the release timestamp and changed pointer index.
        val press=android.view.MotionEvent.obtain(event)
        try {
            press.action=if(event.pointerCount==1) android.view.MotionEvent.ACTION_DOWN else
                android.view.MotionEvent.ACTION_POINTER_DOWN or (index shl android.view.MotionEvent.ACTION_POINTER_INDEX_SHIFT)
            dispatchInput(press,index)
        } finally { press.recycle() }
    }
    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        if(!hasWindowFocus) releaseGesture.clear()
        super.onWindowFocusChanged(hasWindowFocus)
    }
    override fun onDetachedFromWindow() {
        releaseGesture.clear()
        super.onDetachedFromWindow()
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        super.onDraw(canvas)
        if (!illustrationVisible || !illustrationAllowed()) {
            gameplayOverlay?.invoke(canvas, width, height)
            return
        }
        val values = playerDrumGeometry(playerGeometry, width, height, sizePercent, heightPercent)
        if (!updateViewport(values)) return
        val scaleX = viewport.scaleX
        val scaleY = viewport.scaleY
        val cx = viewport.offsetX + values[0] * scaleX
        val cy = viewport.offsetY + values[1] * scaleY
        val outerX = values[2].coerceAtLeast(1f) * scaleX
        val outerY = values[2].coerceAtLeast(1f) * scaleY
        val baseOpacity = opacityOverride ?: values.getOrNull(3)?.coerceIn(0f, 1f) ?: 0.22f
        val now = System.nanoTime()
        var sink = 0f
        val iterator = shakePulses.iterator()
        while (iterator.hasNext()) {
            val pulse = iterator.next()
            val ageNanos = now - pulse.startedNanos
            if (ageNanos >= SHAKE_LIFETIME_NANOS) {
                iterator.remove()
                continue
            }
            val progress = ageNanos.coerceAtLeast(0L).toFloat() / SHAKE_LIFETIME_NANOS.toFloat()
            sink += ((1.0 - kotlin.math.cos(progress * Math.PI * 2.0)) * 0.5 * SHAKE_AMPLITUDE).toFloat()
        }
        sink = sink.coerceIn(0f, MAX_SHAKE)
        val save = canvas.save()
        canvas.translate(0f, sink * scaleY)
        drawPlayerDrum(canvas, paint, cx, cy, outerX, outerY, baseOpacity)
        canvas.restoreToCount(save)
        gameplayOverlay?.invoke(canvas, width, height)
        if (shakePulses.isNotEmpty()) postInvalidateOnAnimation()
    }

    private fun dispatchInput(event: android.view.MotionEvent, index: Int) {
        val kind = touchKind(event.getX(index), event.getY(index))
        if (BuildConfig.DEBUG && diagnosticInputs++ < 32) {
            android.util.Log.i("TjaTouch", "screen=${context.javaClass.simpleName} kind=$kind x=${event.getX(index)} y=${event.getY(index)} window=${width}x$height center=${playerGeometry[0]},${playerGeometry[1]} radius=${playerGeometry[2]}")
        }
        input(event, kind)
        val now = System.nanoTime()
        if (motionEnabled) {
            while (shakePulses.size >= MAX_SHAKE_PULSES) shakePulses.removeFirst()
            shakePulses.addLast(ShakePulse(now))
        }
        invalidate()
    }

    private fun touchKind(x: Float, y: Float): Int {
        val values = playerDrumGeometry(playerGeometry, width, height, sizePercent, heightPercent)
        if (!updateViewport(values)) return 3
        val chartX = (x - viewport.offsetX) / viewport.scaleX
        val chartY = (y - viewport.offsetY) / viewport.scaleY
        return nativeTouchKind(chartX, chartY, values[0], values[1], values[2], values[4])
    }

    private fun updateViewport(values: FloatArray): Boolean {
        if (values.size < 7 || width <= 0 || height <= 0) return false
        viewport.update(width, height, values[5].toInt(), values[6].toInt())
        return viewport.scaleX > 0f && viewport.scaleY > 0f
    }

    companion object {
        private const val SHAKE_AMPLITUDE = 12.0
        private const val SHAKE_LIFETIME_NANOS = 110_000_000L
        private const val MAX_SHAKE = 16f
        private const val MAX_SHAKE_PULSES = 16
        private val shakePulses = java.util.ArrayDeque<ShakePulse>()

        fun lowerScreenGeometry(out: FloatArray, width: Int, height: Int): FloatArray {
            val stageWidth = width.coerceAtLeast(1).toFloat()
            val stageHeight = height.coerceAtLeast(1).toFloat()
            out[0] = stageWidth / 2f
            out[1] = stageHeight * 0.9537037f
            out[2] = minOf(stageWidth * 0.226302f, stageHeight * 0.4023148f)
            out[3] = 0.22f
            out[4] = 0.95f
            out[5] = stageWidth
            out[6] = stageHeight
            return out
        }
    }
}

/** Pure touch classifier kept outside the Activity so the input contract is
 * unit-testable without a Window or a running native session. */
internal fun nativeTouchKind(
    chartX: Float,
    chartY: Float,
    drumCx: Float,
    drumCy: Float,
    drumRadius: Float,
    innerRatio: Float = 0.95f,
): Int {
    val dx = chartX - drumCx
    val dy = chartY - drumCy
    val outer = drumRadius.coerceAtLeast(1f)
    // The complete visible drum is Don; only the area outside is Ka. Left and
    // right halves map to OpenTaiko's D/F/J/K pads through kind codes 0..3.
    val faceRadius = outer
    val face = dx * dx + dy * dy <= faceRadius * faceRadius
    val right = dx >= 0f
    return when {
        face && !right -> 0
        face -> 1
        !right -> 2
        else -> 3
    }
}

/** Maps OpenTaiko's default 1P DFJK keys to the same four pads as touch. */
internal fun keyboardInputKind(keyCode: Int, repeatCount: Int = 0): Int? = if (repeatCount != 0) null else when (keyCode) {
    android.view.KeyEvent.KEYCODE_D -> 0
    android.view.KeyEvent.KEYCODE_F -> 2
    android.view.KeyEvent.KEYCODE_J -> 3
    android.view.KeyEvent.KEYCODE_K -> 1
    else -> null
}

internal fun canSubmitGameplayInput(playing: Boolean, paused: Boolean, resultShown: Boolean, loading: Boolean): Boolean =
    playing && !paused && !resultShown && !loading

/** Maps view-space touches into the displayed OpenTaiko logical canvas. Ignore
 * events before Android has measured the gameplay root instead of dividing by
 * the artificial one-pixel dimensions used as a fallback. */
internal fun gameLogicalPoint(
    viewX: Float,
    viewY: Float,
    viewWidth: Int,
    viewHeight: Int,
    resolutionX: Float,
    resolutionY: Float,
): Pair<Float, Float>? {
    if (viewWidth <= 0 || viewHeight <= 0 ||
        !viewX.isFinite() || !viewY.isFinite() ||
        !resolutionX.isFinite() || !resolutionY.isFinite() ||
        resolutionX <= 0f || resolutionY <= 0f
    ) return null

    val viewport = FittedRasterViewport()
    viewport.update(viewWidth, viewHeight, resolutionX.toInt(), resolutionY.toInt())
    if (viewport.scaleX <= 0f || viewport.scaleY <= 0f) return null
    return ((viewX - viewport.offsetX) / viewport.scaleX) to ((viewY - viewport.offsetY) / viewport.scaleY)
}

internal fun pauseReleaseShouldActivate(
    pressed: Boolean,
    cancelled: Boolean,
    x: Float,
    y: Float,
    width: Int,
    height: Int,
): Boolean = pressed && !cancelled && x >= 0f && y >= 0f && x < width && y < height

/** One fit-or-stretch transform shared by every raster-sized Canvas layer. */
internal class FittedRasterViewport {
    var scale = 0f
        private set
    var scaleX = 0f
        private set
    var scaleY = 0f
        private set
    var offsetX = 0f
        private set
    var offsetY = 0f
        private set

    fun update(viewWidth: Int, viewHeight: Int, contentWidth: Int, contentHeight: Int) {
        if (viewWidth <= 0 || viewHeight <= 0 || contentWidth <= 0 || contentHeight <= 0) {
            scale = 0f
            scaleX = 0f
            scaleY = 0f
            offsetX = 0f
            offsetY = 0f
            return
        }
        val widthScale = viewWidth.toFloat() / contentWidth
        val heightScale = viewHeight.toFloat() / contentHeight
        when (NativeWindow.currentAspectMode()) {
            StageAspectMode.FIT -> {
                scale = minOf(widthScale, heightScale)
                scaleX = scale
                scaleY = scale
                offsetX = (viewWidth - contentWidth * scale) / 2f
                offsetY = (viewHeight - contentHeight * scale) / 2f
            }
            StageAspectMode.STRETCH -> {
                scaleX = widthScale
                scaleY = heightScale
                scale = minOf(scaleX, scaleY)
                offsetX = 0f
                offsetY = 0f
            }
        }
    }
}

internal fun extrapolateSpriteCoordinate(
    position: Float,
    velocityPixelsPerSecond: Float,
    anchorTimeMs: Float,
    audioTimeMs: Float,
): Float {
    val elapsedSeconds = (audioTimeMs - anchorTimeMs).coerceAtLeast(0f) / 1000f
    return position + velocityPixelsPerSecond * elapsedSeconds
}

/** Diagnostic estimate for the event's audio-frame timestamp mapping. */
internal fun gameplayAudioWriteFrames(framesPerBurst: Int?, minimumFrames: Int): Int {
    val minimum = minimumFrames.coerceIn(1, 8192)
    val burst = framesPerBurst?.takeIf { it in 1..8192 } ?: return minimum
    return ((minimum + burst - 1) / burst) * burst
}

internal fun gameplayAudioBufferFrames(
    framesPerBurst: Int?,
    minimumBufferFrames: Int,
    writeBlockFrames: Int,
): Int {
    val minimumFrames = writeBlockFrames.coerceAtLeast(1).toLong() * 2
    val preferredFrames = framesPerBurst
        ?.takeIf { it > 0 }
        ?.toLong()
        ?.let { burstFrames -> burstFrames * 2 }
        ?: minimumBufferFrames.coerceAtLeast(1).toLong()
    return maxOf(minimumFrames, preferredFrames).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
}

internal fun gameplayAudioSinkBufferFrames(fastFrames: Int, platformMinimumFrames: Int, lowLatency: Boolean): Int =
    if (lowLatency) fastFrames else maxOf(fastFrames, platformMinimumFrames)

internal fun estimateAudioEventTimeMs(
    playedFrames: Long,
    sampleRate: Int,
    leadInMs: Double,
    eventTimeNanos: Long,
    sampledAtNanos: Long,
): Double {
    if (sampleRate <= 0) return Double.NaN
    val playedMs = playedFrames.toDouble() * 1000.0 / sampleRate
    val eventAgeMs = (sampledAtNanos - eventTimeNanos) / 1_000_000.0
    return playedMs - leadInMs - eventAgeMs
}

internal fun gameplayAudioTimeMs(playedFrames: Long, sampleRate: Int, leadInMs: Double, noteOffsetMs: Int): Float =
    (playedFrames * 1000.0 / sampleRate.coerceAtLeast(1) - leadInMs - noteOffsetMs).toFloat()

internal fun audioEventTimestampNanos(apiLevel: Int, eventTimeMs: Long, eventTimeNanos: Long?): Long =
    if (apiLevel >= 34 && eventTimeNanos != null) eventTimeNanos else eventTimeMs * 1_000_000L

internal class RetiredFrameIndices(capacity: Int) {
    private val frames = IntArray(capacity.coerceAtLeast(0)) { -1 }
    private var next = 0

    fun retire(index: Int) {
        if (frames.isEmpty()) return
        frames[next] = index
        next = (next + 1) % frames.size
    }

    fun contains(index: Int): Boolean {
        var position = 0
        while (position < frames.size) {
            if (frames[position] == index) return true
            position++
        }
        return false
    }
}

/** Pick an unused bitmap slot without creating an IntRange or iterator per render request. */
internal fun firstAvailableRenderBuffer(
    bufferCount: Int,
    displayed: Int,
    ready: Int,
    inFlight: Int,
    retired: RetiredFrameIndices? = null,
): Int {
    var index = 0
    val limit = bufferCount.coerceAtLeast(0)
    while (index < limit) {
        if (index != displayed && index != ready && index != inFlight && retired?.contains(index) != true) {
            return index
        }
        index++
    }
    return -1
}

internal data class FramePacingOutliers(
    val jankFrames: Int,
    val missedVsyncs: Int,
)

/** Coalesces software-layer raster work at the active display cadence, up to
 *  the highest supported gameplay mode. Moving sprites use the same audio time. */
internal class RefreshRateGate(private val maxRateHz: Float) {
    private var lastRequestNanos = Long.MIN_VALUE

    fun reset() {
        lastRequestNanos = Long.MIN_VALUE
    }

    fun shouldRequest(frameTimeNanos: Long, displayRateHz: Float): Boolean {
        val intervalNanos = (1_000_000_000.0 / targetRate(displayRateHz)).toLong().coerceAtLeast(1L)
        val last = lastRequestNanos
        if (last != Long.MIN_VALUE && frameTimeNanos >= last && frameTimeNanos - last < intervalNanos) {
            return false
        }

        lastRequestNanos = if (last == Long.MIN_VALUE || frameTimeNanos < last) {
            frameTimeNanos
        } else {
            val elapsed = frameTimeNanos - last
            val intervals = (elapsed / intervalNanos).coerceAtLeast(1L)
            last + intervals * intervalNanos
        }
        return true
    }

    fun targetRate(displayRateHz: Float): Float {
        val displayRate = displayRateHz.takeIf { it.isFinite() && it > 0f } ?: maxRateHz
        val cap = maxRateHz.takeIf { it.isFinite() && it > 0f } ?: displayRate
        return minOf(displayRate, cap).coerceAtLeast(1f)
    }
}

/** Prefer the user's configured peak, not the idle refresh currently used by
 *  the home screen; otherwise a 60 Hz idle frame can pin gameplay to 60 Hz. */
internal fun preferredGameRefreshRate(
    supportedRates: Collection<Float>,
    currentRate: Float,
    peakRate: Float?,
): Float {
    val rates = supportedRates.filter { it.isFinite() && it > 0f }
    val cap = peakRate?.takeIf { it.isFinite() && it > 0f } ?: currentRate
    val standardModes = listOf(60f, 90f, 120f, 144f)
    return rates
        .filter { rate ->
            rate <= cap + 1f && standardModes.any { abs(rate - it) < 2f }
        }
        .maxOrNull()
        ?: rates.filter { it <= cap + 1f }.maxOrNull()
        ?: currentRate
}

/** Rasterize at the largest size the fitted stage can actually present. */
internal fun viewportRenderResolution(
    width: Int,
    height: Int,
    viewportWidth: Int,
    viewportHeight: Int,
): Pair<Int, Int> {
    if (width <= 0 || height <= 0 || viewportWidth <= 0 || viewportHeight <= 0) {
        return width.coerceAtLeast(1) to height.coerceAtLeast(1)
    }
    val scale = minOf(
        1f,
        viewportWidth.toFloat() / width,
        viewportHeight.toFloat() / height,
    )
    return (width * scale).roundToInt().coerceAtLeast(1) to
        (height * scale).roundToInt().coerceAtLeast(1)
}

/** Counts presentation intervals that exceed the measured median cadence. */
internal fun framePacingOutliers(intervalsUs: LongArray, medianUs: Long): FramePacingOutliers {
    if (medianUs <= 0L) return FramePacingOutliers(0, 0)
    var jankFrames = 0
    var missedVsyncs = 0
    for (intervalUs in intervalsUs) {
        if (intervalUs > medianUs + medianUs / 2) jankFrames++
        missedVsyncs += (intervalUs.toDouble() / medianUs).roundToInt().minus(1).coerceAtLeast(0)
    }
    return FramePacingOutliers(jankFrames, missedVsyncs)
}

internal fun foregroundRasterNeedsFrame(result: Boolean, ending: Boolean, staticPublished: Boolean): Boolean =
    result || ending || !staticPublished

/** Keep a complete CPU scene displayed until the matching GPU background frame is ready. */
internal fun selectBackgroundPresentationMode(
    displayedActorsOnly: Boolean?,
    readyActorsOnly: Boolean?,
    requestedActorsOnly: Boolean,
    hardwareFrameReady: Boolean,
): Boolean? {
    if (readyActorsOnly == requestedActorsOnly && (!requestedActorsOnly || hardwareFrameReady)) {
        return requestedActorsOnly
    }
    if (displayedActorsOnly == requestedActorsOnly) {
        return requestedActorsOnly
    }
    if (displayedActorsOnly == false) return false
    if (displayedActorsOnly == true && requestedActorsOnly && hardwareFrameReady) return true
    return null
}
