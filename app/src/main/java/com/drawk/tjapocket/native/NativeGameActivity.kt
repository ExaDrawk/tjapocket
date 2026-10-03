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
private const val MAX_BACKGROUND_SPRITE_TEXTURES = 128
private const val MAX_BACKGROUND_SPRITE_PIXELS = 8_000_000L

internal fun isBackgroundSpriteSlot(slot: Int, textureCount: Int): Boolean =
    textureCount > 0 && slot >= BACKGROUND_SPRITE_FIRST_SLOT &&
        slot < BACKGROUND_SPRITE_FIRST_SLOT + textureCount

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
    private var pauseButton: PauseButtonView? = null
    private var touchDrum: TouchDrumView? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var loadingTransitionFrame: MenuTransitionFrame? = null
    private var loadingTransitionView: ImageView? = null
    @Volatile private var activityDestroyed = false
    private var audioRate = 0
    private var audioMinBuffer = 0
    private var frameBitmaps: Array<Bitmap>? = null
    private var laneBitmaps: Array<Bitmap>? = null
    private var backgroundSpriteBitmaps: Array<Bitmap?> = emptyArray()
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
    private var senoteBitmap: Bitmap? = null
    private var senoteExtensionBitmap: Bitmap? = null
    private var soulExplosionBitmap: Bitmap? = null
    private var chipEffectBitmap: Bitmap? = null
    private var gogoLaneBitmap: Bitmap? = null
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
    private var hardwareSpriteFrames: HardwareSpriteFramePool? = null
    private var pendingHardwareSpriteFrame: HardwareSpriteFramePool.Slot? = null
    @Volatile private var hardwareSpriteMode = false
    @Volatile private var gpuBackgroundMode = false
    @Volatile private var gpuBackgroundModeKnown = false
    private var hardwareSpriteFallbackRequired = false
    @Volatile private var hardwareSpriteFailureLogged = false
    private val laneNoteCounts = IntArray(3)
    private var gpuNotesLogged = false
    private var spriteDiagnosticsEnabled = false
    private val judgeBarDiagnosticCommands = FloatArray(64 * 16)
    private var lastJudgeBarDiagnosticNs = 0L
    private val spriteTextureCounts = IntArray(30)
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

    private var renderWidth = 1280
    private var renderHeight = 720
    private var configuredRenderWidth = renderWidth
    private var configuredRenderHeight = renderHeight
    private val surfaceRasterViewport = FittedRasterViewport()
    private var sessionLeadInMs = 2000.0
    private var resolutionX = 1920f
    private var resolutionY = 1080f
    // The lane plus OpenTaiko's live HUD occupy the upper 560 logical pixels.
    // Keep the lower background on the retained base surface so score/gauge
    // updates do not require a full 1080p upload.
    private val laneCropTopLogical = 0f
    private val laneCropBottomLogical = 560f
    // Both OpenTaiko Script.lua halves are animated. Keep the complete
    // background in its own normal View so the retained foreground surface
    // cannot freeze the upper scroll while the lower half keeps moving.
    private val backgroundCropTopLogical = 0f
    private var drumCx = 960f
    private var drumCy = 1030f
    private var drumRadius = 434.5f
    private var drumOpacity = 0.22f
    private var drumInnerRatio = 0.95f
    private var touchDrumVisible = true
    private var backCallback: OnBackInvokedCallback? = null

    private fun renderScale(): Float = minOf(renderWidth / resolutionX, renderHeight / resolutionY)

    private fun laneCropTopPx(): Int = (laneCropTopLogical * renderScale()).roundToInt()

    private fun laneCropHeightPx(): Int =
        ((laneCropBottomLogical - laneCropTopLogical) * renderScale()).roundToInt().coerceAtLeast(1)

    private fun backgroundCropTopPx(): Int =
        (backgroundCropTopLogical * renderScale()).roundToInt()

    private fun backgroundCropHeightPx(): Int =
        ((resolutionY - backgroundCropTopLogical) * renderScale()).roundToInt().coerceAtLeast(1)

    private val audioFocusListener = AudioManager.OnAudioFocusChangeListener { change ->
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS,
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                hasAudioFocus = false
                pausedByFocus = true
                if (!paused && !resultShown) pausePlayback()
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                hasAudioFocus = true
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
                t.startsWith("touch_drum_visible=") -> {
                    val value = t.substringAfter('=').trim()
                    touchDrumVisible = value == "1" || value.equals("true", ignoreCase = true)
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        loadingTransitionFrame = MenuTransitionFrameStore.take()
        spriteDiagnosticsEnabled = BuildConfig.DEBUG && intent.getBooleanExtra(EXTRA_DEBUG_SPRITE_DIAGNOSTICS, false)
        noteSpriteStride = NativeBridge.nativeNoteSpriteFloatCount()
        check(noteSpriteStride >= 16) { "Rust note-sprite wire format is too small" }
        laneNoteSprites = Array(3) { FloatArray(MAX_NOTE_SPRITES * noteSpriteStride) }
        hardwareSpriteFrames = HardwareSpriteFramePool(MAX_NOTE_SPRITES * noteSpriteStride)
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
        // Reuse this UI-thread buffer; the overlay may redraw on every vsync.
        val drumGeometry = FloatArray(7)
        val drum = TouchDrumView(
            this,
            {
                drumGeometry[0] = drumCx
                drumGeometry[1] = drumCy
                drumGeometry[2] = drumRadius
                drumGeometry[3] = drumOpacity
                drumGeometry[4] = drumInnerRatio
                drumGeometry[5] = resolutionX
                drumGeometry[6] = resolutionY
                drumGeometry
            },
            ::onGameTouch,
        )
        drum.visibility = android.view.View.GONE
        touchDrum = drum
        root.addView(
            drum,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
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
                scaleType = ImageView.ScaleType.FIT_CENTER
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
        }
        setContentView(root)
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
                    ?: runCatching { File(getExternalFilesDir(null), "bench.wav").readBytes() }
                        .getOrDefault(ByteArray(0))
                // The bundled SimpleStyle skin follows OpenTaiko's hit-sound
                // layout; keep real Don/Ka assets on the ordinary play path.
                val skinDir = ensureSkinExtracted()
                val don = donPath?.let(::readOrNull) ?: readOrNull(File(skinDir, "Sounds/Taiko/dong.ogg").absolutePath) ?: ByteArray(0)
                val kat = katPath?.let(::readOrNull) ?: readOrNull(File(skinDir, "Sounds/Taiko/ka.ogg").absolutePath) ?: ByteArray(0)
                android.util.Log.i(
                    "TjaSlice",
                    "inputBytes audio=${audio.size} don=${don.size} kat=${kat.size}",
                )
                if (BuildConfig.DEBUG) android.util.Log.i("TjaSkin", "screen=game id=${NativeSkin.selectedId(this)} path=$skinDir")
                fun decode(relativePath: String) = loadSkinBitmap(skinDir, relativePath)
                notesBitmap = runCatching {
                    BitmapFactory.decodeFile(
                        File(skinDir, "Graphics/5_Game/Notes.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                senoteBitmap = runCatching {
                    BitmapFactory.decodeFile(
                        File(skinDir, "Graphics/5_Game/SENotes.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                senoteExtensionBitmap = runCatching {
                    BitmapFactory.decodeFile(
                        File(skinDir, "Graphics/5_Game/SENotes_Extension.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                soulExplosionBitmap = runCatching {
                    BitmapFactory.decodeFile(
                        File(skinDir, "Graphics/5_Game/7_Gauge/1P_Explosion.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                chipEffectBitmap = runCatching {
                    BitmapFactory.decodeFile(
                        File(skinDir, "Graphics/5_Game/ChipEffect.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                gogoLaneBitmap = runCatching {
                    BitmapFactory.decodeFile(
                        File(skinDir, "Graphics/5_Game/12_Lane/Background_GoGo.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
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
                val baseLayout = File(skinDir, "TjaPocketGameplay.ini").takeIf { it.isFile }?.readText()
                    ?: assets.open("layout/gameplay.ini").bufferedReader().use { it.readText() }
                val overlay = File(skinDir, "TjaPocketConfig.ini").takeIf { it.isFile }
                    ?.runCatching { readText() }?.getOrNull().orEmpty()
                layout = if (overlay.isBlank()) baseLayout else "$baseLayout\n$overlay"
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
                )
                NativeBridge.nativeUnsupportedCommands(createdHandle)
                    ?.takeIf { it.isNotBlank() }
                    ?.let { commands ->
                        android.util.Log.w("TjaCompatibility", "OpenTaiko effects not implemented: $commands")
                    }
                val backgroundPaths = NativeBridge.nativeBackgroundSpritePaths(createdHandle).orEmpty()
                backgroundSpriteBitmaps = loadBackgroundSpriteBitmaps(skinDir, backgroundPaths)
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
                            touchDrum?.visibility =
                                if (touchDrumVisible) android.view.View.VISIBLE else android.view.View.GONE
                            pauseButton?.visibility = android.view.View.VISIBLE
                            accepted.set(true)
                            startWhenDisplayReady()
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

    private fun recycleUnstartedGameBitmaps() {
        listOfNotNull(
            notesBitmap,
            senoteBitmap,
            senoteExtensionBitmap,
            soulExplosionBitmap,
            chipEffectBitmap,
            gogoLaneBitmap,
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
        ).forEach { runCatching { it.recycle() } }
        backgroundSpriteBitmaps.forEach { bitmap -> bitmap?.let { runCatching { it.recycle() } } }
        backgroundSpriteBitmaps = emptyArray()
    }

    /** Copies the bundled OpenTaiko skin assets to filesDir once. Extraction
     *  goes through a temp dir and is renamed atomically so an interrupted
     *  copy (process death, lifecycle interruption) never looks complete. */
    private fun ensureSkinExtracted(): String = NativeSkin.resolve(this, intent.getStringExtra(EXTRA_SKIN))

    private fun gpuNoteTexturesAvailable(): Boolean =
        // Rust emits optional actors only when that skin supplies their assets.
        // A missing modern-only image must not disable all legacy note sprites.
        // Each submitted command still validates its actual bitmap; unsupported
        // commands trigger the existing CPU fallback, never a silent skip.
        notesBitmap != null && barBitmap != null

    private fun gpuBackgroundTexturesAvailable(): Boolean =
        backgroundSpriteBitmaps.isNotEmpty() && backgroundSpriteBitmaps.all { it != null }

    private fun gameplaySpriteBitmap(slot: Int): Bitmap? = when (slot) {
        0 -> notesBitmap
        1 -> senoteBitmap
        2 -> senoteExtensionBitmap
        3 -> soulExplosionBitmap
        4 -> chipEffectBitmap
        5 -> gogoLaneBitmap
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
        in BACKGROUND_SPRITE_FIRST_SLOT until BACKGROUND_SPRITE_FIRST_SLOT + backgroundSpriteBitmaps.size ->
            backgroundSpriteBitmaps[slot - BACKGROUND_SPRITE_FIRST_SLOT]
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
        canvas: android.graphics.Canvas,
        paint: Paint,
        source: Rect,
        destination: RectF,
        commands: FloatArray,
        base: Int,
        spriteNowMs: Float,
    ): Boolean {
        val slot = commands[base].roundToInt()
        val isBackground = isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)
        val texture = gameplaySpriteBitmap(slot) ?: return false
        val blendMode = if (isBackground) commands[base + 15].roundToInt() else 0
        if (!isHardwareBackgroundBlendCodeSupported(blendMode) ||
            blendMode !in spriteBlendXferModes.indices
        ) return false
        val sourceX = commands[base + 3].roundToInt()
        val sourceY = commands[base + 4].roundToInt()
        val sourceWidth = commands[base + 5].roundToInt()
        val sourceHeight = commands[base + 6].roundToInt()
        if (sourceWidth <= 0 || sourceHeight <= 0 ||
            sourceX < 0 || sourceY < 0 ||
            sourceX + sourceWidth > texture.width ||
            sourceY + sourceHeight > texture.height
        ) return false

        source.set(sourceX, sourceY, sourceX + sourceWidth, sourceY + sourceHeight)
        val anchorMs = commands[base + 11]
        val x = extrapolateSpriteCoordinate(
            commands[base + 1], commands[base + 12], anchorMs, spriteNowMs,
        )
        val y = extrapolateSpriteCoordinate(
            commands[base + 2], commands[base + 13], anchorMs, spriteNowMs,
        )
        destination.set(x, y, x + commands[base + 7], y + commands[base + 8])
        paint.alpha = (commands[base + 9] * 255f).roundToInt().coerceIn(0, 255)
        paint.colorFilter = spriteTintFilter(commands[base + 10].roundToInt())
        paint.xfermode = if (isBackground) spriteBlendXferModes[blendMode] else null
        val rotation = commands[base + 14]
        val flipX = !isBackground && commands[base + 15] >= 0.5f
        if (rotation != 0f || flipX) {
            val centerX = destination.centerX()
            val centerY = destination.centerY()
            val saveCount = canvas.save()
            if (flipX) canvas.scale(-1f, 1f, centerX, centerY)
            if (rotation != 0f) canvas.rotate(rotation, centerX, centerY)
            canvas.drawBitmap(texture, source, destination, paint)
            canvas.restoreToCount(saveCount)
        } else {
            canvas.drawBitmap(texture, source, destination, paint)
        }
        paint.alpha = 255
        paint.colorFilter = null
        paint.xfermode = null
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
            if (isBackground != backgroundOnly || (!backgroundOnly && slot == 5)) continue
            drawHardwareSpriteCommand(
                canvas,
                paint,
                source,
                destination,
                commands,
                base,
                spriteNowMs,
            )
        }
    }

    private fun audioTimeMsForRender(): Float {
        val playedFrames = audioHeadClock.samplePlayedFrames()
        if (playedFrames < 0L) return NativeBridge.nativeNowMs(handle).toFloat()
        val rate = audioRate.coerceAtLeast(1)
        return (playedFrames * 1000.0 / rate - sessionLeadInMs).toFloat()
    }

    private fun readOrNull(path: String?): ByteArray? =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }

    private fun readAssetOrFile(path: String?, asset: String): ByteArray =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }
            ?: runCatching { assets.open(asset).use { it.readBytes() } }.getOrDefault(ByteArray(0))

    private fun loadSkinBitmap(skinDir: String, relativePath: String): Bitmap? =
        runCatching {
            BitmapFactory.decodeFile(
                File(skinDir, relativePath).absolutePath,
                BitmapFactory.Options().apply {
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                },
            )
        }.getOrNull()?.apply { prepareToDraw() }

    private fun loadBackgroundSpriteBitmaps(skinDir: String, paths: Array<out String>): Array<Bitmap?> {
        if (paths.isEmpty() || paths.size > MAX_BACKGROUND_SPRITE_TEXTURES) return emptyArray()
        val root = runCatching { File(skinDir).canonicalFile }.getOrNull() ?: return emptyArray()
        val result = ArrayList<Bitmap>(paths.size)
        var totalPixels = 0L
        for (relativePath in paths) {
            val bitmap = loadBackgroundSpriteBitmap(root, relativePath)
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
            result += bitmap
        }
        return result.toTypedArray()
    }

    private fun loadBackgroundSpriteBitmap(skinRoot: File, relativePath: String): Bitmap? =
        runCatching {
            val file = File(skinRoot, relativePath).canonicalFile
            val rootPath = skinRoot.path.let {
                if (it.endsWith(File.separatorChar)) it else it + File.separator
            }
            if (!file.path.startsWith(rootPath)) return null
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeFile(file.absolutePath, bounds)
            if (bounds.outWidth <= 0 || bounds.outHeight <= 0 ||
                bounds.outWidth.toLong() * bounds.outHeight > MAX_BACKGROUND_SPRITE_PIXELS
            ) return null
            BitmapFactory.decodeFile(
                file.absolutePath,
                BitmapFactory.Options().apply {
                    inScaled = false
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                },
            )?.apply { prepareToDraw() }
        }.getOrNull()

    private fun startAudioAndRender() {
        if (handle == 0L || playing || paused) {
            android.util.Log.i("TjaSlice", "startSkipped handle=$handle playing=$playing paused=$paused")
            return
        }
        if (!hasAudioFocus && !requestAudioFocus()) {
            android.util.Log.w("TjaSlice", "startSkipped audioFocus=false")
            return
        }
        synchronized(audioTrackLock) { playing = true }
        requestHighRefresh(null)
        val rasterSize = renderResolutionForRefreshRate(
            configuredRenderWidth,
            configuredRenderHeight,
            requestedRefreshRate,
        )
        renderWidth = rasterSize.first
        renderHeight = rasterSize.second
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaRefresh",
                "raster=${renderWidth}x$renderHeight logical=${resolutionX.toInt()}x${resolutionY.toInt()}"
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
            val current = audioTrack ?: AudioTrack.Builder()
                .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setBufferSizeInBytes(minBuf)
                .build()
            audioTrack = current
            headBase = audioHeadBaseFrames
            audioHeadClock.replace(headBase) {
                current.playbackHeadPosition.toLong() and 0xFFFF_FFFFL
            }
            runCatching { current.play() }
            current
        }

        // Keep the write quantum small enough that the playback-head clock
        // and Rust judgement loop are refreshed at sub-frame precision while
        // retaining one reusable PCM buffer for the audio thread.
        val shortBuf = ShortArray(AUDIO_BLOCK_FRAMES * 2)
        var framesWritten = 0L
        var activeTrack = track
        var lastAudioDiagNs = 0L
        thread(name = "tja-audio") {
            runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO) }
            while (playing && !resultShown) {
                NativeBridge.nativeFill(handle, shortBuf)
                var offset = 0
                while (offset < shortBuf.size && playing && !resultShown) {
                    val n = activeTrack.write(shortBuf, offset, shortBuf.size - offset)
                    if (n < 0) {
                        // Device sink failed: rebuild the track so the clock and
                        // mix keep flowing (frame continuity via headBase).
                        val recoveredHeadBase = headBase + framesWritten
                        framesWritten = 0
                        val previousTrack = activeTrack
                        val rebuilt = AudioTrack.Builder()
                            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
                            .setTransferMode(AudioTrack.MODE_STREAM)
                            .setBufferSizeInBytes(minBuf)
                            .build()
                        val swapped = synchronized(audioTrackLock) {
                            if (!playing || resultShown || audioTrack !== previousTrack) {
                                false
                            } else {
                                runCatching { previousTrack.stop() }
                                rebuilt.play()
                                audioTrack = rebuilt
                                activeTrack = rebuilt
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
                if (!playing || resultShown) break
                framesWritten += (shortBuf.size / 2).toLong()
                val head = headBase + (activeTrack.playbackHeadPosition.toLong() and 0xFFFFFFFFL)
                NativeBridge.nativeReportPlayed(handle, head)
                // The audio head is the authoritative gameplay clock. Do not
                // wait for a slow full-resolution raster pass to notice #END;
                // that would leave the chart finished while the result
                // transition and audio shutdown visibly lag behind it.
                requestResultIfEnded()
                val nowNs = System.nanoTime()
                if (BuildConfig.DEBUG && (lastAudioDiagNs == 0L || nowNs - lastAudioDiagNs >= 1_000_000_000L)) {
                    val diag = LongArray(11)
                    NativeBridge.nativeAudioDiag(handle, diag)
                    val rate = diag[0].coerceAtLeast(1L)
                    val nowMs = Double.fromBits(diag[6])
                    val chartEndMs = Double.fromBits(diag[7])
                    val heardSongMs = -sessionLeadInMs + head * 1000.0 / rate
                    val streamDriftMs = nowMs - heardSongMs
                    val expectedMixFrame = (diag[1] - (sessionLeadInMs * rate / 1000.0).roundToLong())
                        .coerceAtLeast(0L)
                        .coerceAtMost(diag[5])
                    val mixFrameError = diag[4] - expectedMixFrame
                    android.util.Log.i(
                        "TjaAudioClock",
                        "rate=$rate written=${diag[1]} played=${diag[2]} buffered=${diag[3]} " +
                            "mix=${diag[4]}/${diag[5]} nowMs=${"%.3f".format(java.util.Locale.US, nowMs)} " +
                            "heardMs=${"%.3f".format(java.util.Locale.US, heardSongMs)} " +
                            "driftMs=${"%.3f".format(java.util.Locale.US, streamDriftMs)} " +
                        "mixFrameError=$mixFrameError chartEndMs=${"%.3f".format(java.util.Locale.US, chartEndMs)} " +
                            "seTriggers=${diag[8]} seLoaded=${diag[9]} seMixedFrames=${diag[10]}"
                    )
                    lastAudioDiagNs = nowNs
                }
            }
        }

        // Gameplay uses a transparent retained foreground bitmap. Keep the
        // array lazy as a safe fallback for devices that reject a software
        // ARGB_8888 lock; the animated background is a separate full-screen
        // layer.
        hardwareSpriteMode = hardwareSpriteModeEnabled(
            gpuNoteTexturesAvailable(),
            NativeBridge.nativeSkinError(handle).isNullOrBlank(),
            hardwareSpriteFallbackRequired,
        )
        gpuBackgroundMode = false
        gpuBackgroundModeKnown = false
        frameBitmaps = Array(3) {
            Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }
        laneBitmaps = if (hardwareSpriteMode) null else newLaneBitmapPool()
        backgroundBitmaps = Array(3) {
            Bitmap.createBitmap(renderWidth, backgroundCropHeightPx(), Bitmap.Config.ARGB_8888)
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
        if (hardwareSpriteMode) startHardwareSpriteCollector()
        if (!hardwareSpriteMode) startLaneRasterLoop()
        startRenderLoop()
    }

    private fun newLaneBitmapPool(): Array<Bitmap> = Array(3) {
        Bitmap.createBitmap(renderWidth, laneCropHeightPx(), Bitmap.Config.ARGB_8888)
    }

    private fun switchToSoftwareLaneFallback() {
        if (!hardwareSpriteMode) return
        hardwareSpriteMode = false
        gpuBackgroundMode = false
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
                                foregroundRasterNeedsFrame(resultShown, endingShown, staticPublished)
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
                    val direct = if (resultShown) {
                        NativeBridge.nativeRenderBitmap(handle, bmp, width, height)
                    } else {
                        NativeBridge.nativeRenderStaticBitmap(handle, bmp, width, height)
                    }
                    if (!rasterWorkerEpoch.isCurrent(generation)) break
                    if (!direct) {
                        if (resultShown) {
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
                    val renderCostNs = System.nanoTime() - renderStartNs
                    synchronized(frameLock) {
                        if (rasterWorkerEpoch.isCurrent(generation)) {
                            inFlightFrame = -1
                            if (rasterActive && playing) {
                                // The old ready frame is no longer needed when a newer
                                // frame is published; it becomes the next free buffer.
                                readyFrame = index
                                frameCosts[index] = renderCostNs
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
        val width = renderWidth
        val height = renderHeight
        val cropHeight = backgroundCropHeightPx()
        val cropTop = backgroundCropTopPx()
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
                    val direct = NativeBridge.nativeRenderBackgroundBitmap(
                        handle,
                        bitmap,
                        width,
                        cropHeight,
                        width,
                        height,
                        cropTop,
                    )
                    if (!backgroundWorkerEpoch.isCurrent(generation)) break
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
                                    "lastRenderMs=${"%.3f".format(java.util.Locale.US, renderMs)}"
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
                runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY) }
                var consumedFrameRequest = synchronized(laneFrameLock) { laneFrameRequest }
                var warned = false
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
                        )
                    } else -1
                    val noteCount = if (hardwareNoteCount >= 0) {
                        hardwareNoteCount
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
                    if (rendered && hardwareNoteCount >= 0) {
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
            canvas.scale(surfaceRasterViewport.scale, surfaceRasterViewport.scale)
            canvas.drawBitmap(bitmap, 0f, laneCropTopPx().toFloat(), null)
            canvas.restore()
        } finally {
            runCatching { overlay.unlockCanvasAndPost(canvas) }
        }
        return (System.nanoTime() - startNs) / 1_000_000.0
    }

    private fun requestResultIfEnded() {
        if (resultShown || handle == 0L) return
        endingShown = NativeBridge.nativeEnding(handle)
        if (!NativeBridge.nativeEndSeen(handle)) return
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
                        gpuBackgroundTexturesAvailable(),
                    )
                    if (count != -2) {
                        recordSpriteCollectionCost(System.nanoTime() - startNs, count.coerceAtLeast(0))
                    }
                    if (count >= 0 && hardwareSpriteCollectorActive && playing && !resultShown) {
                        val hasBackgroundSprites = gpuBackgroundTexturesAvailable() &&
                            containsBackgroundSprite(
                                slot.commands,
                                count,
                                noteSpriteStride,
                                backgroundSpriteBitmaps.size,
                            )
                        val published = pool.publish(slot, count)
                        if (published) {
                            if (BuildConfig.DEBUG && spriteDiagnosticsEnabled) {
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
                                            "kusudama=${spriteTextureCounts[27]} fuseRoll=${spriteTextureCounts[28]}",
                                    )
                                    spriteTextureCounts.fill(0)
                                    noteSpriteSourceRectCount = 0
                                    spriteDiagnosticFrames = 0
                                }
                            }
                            if (BuildConfig.DEBUG &&
                                (!gpuBackgroundModeKnown || gpuBackgroundMode != hasBackgroundSprites)
                            ) {
                                android.util.Log.i(
                                    "TjaBackground",
                                    "renderer=${if (hasBackgroundSprites) "hardware-sprites" else "cpu-raster"} " +
                                        "spriteCount=$count",
                                )
                            }
                            gpuBackgroundModeKnown = true
                            gpuBackgroundMode = hasBackgroundSprites
                        }
                        if (BuildConfig.DEBUG && !gpuNotesLogged && count > 0) {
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
                                if (hardwareSpriteMode && playing && !resultShown) {
                                    android.util.Log.w(
                                        "TjaNoteCanvas",
                                        "hardware sprite collection failed; using raster fallback",
                                    )
                                    switchToSoftwareLaneFallback()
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
                if (hardwareSpriteCollectorActive && hardwareSpriteMode && playing && !resultShown) {
                    runOnUiThread {
                        if (hardwareSpriteCollectorActive && hardwareSpriteMode && playing && !resultShown) {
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
        val transition = loadingTransitionFrame
        loadingTransitionView = null
        loadingTransitionFrame = null
        // OpenTaiko's CActFIFOStart FadeIn opens over the gameplay stage from
        // its first frame; the session curtain covers the swap, so the static
        // loading view is dismissed immediately instead of cross-fading.
        (view.parent as? ViewGroup)?.removeView(view)
        transition?.bitmap?.recycle()
        if (BuildConfig.DEBUG) android.util.Log.i("TjaStage", "stage=gameplay uptimeMs=${android.os.SystemClock.uptimeMillis()}")
    }

    private fun audioByteCount(): Int =
        intent.getStringExtra(EXTRA_AUDIO)?.let { runCatching { File(it).length().toInt() }.getOrNull() }
            ?: 0

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).roundToInt().coerceAtLeast(value)

    private var dumpFrames = 0
    @Volatile private var resultShown = false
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
                    "window=128 displayHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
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
        val doFrameStartNs = if (BuildConfig.DEBUG) System.nanoTime() else 0L
        recordFrameDelta(frameTimeNanos)
        if (hardwareSpriteMode && playing && !resultShown) {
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
            if (rasterActive && (resultShown || endingShown || displayedFrame < 0)) {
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
            if (BuildConfig.DEBUG) android.util.Log.i("TjaStage", "stage=ending uptimeMs=${SystemClock.uptimeMillis()}")
            staticForegroundBitmapView.bringToFront()
            touchDrum?.visibility = android.view.View.GONE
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
            if (backgroundRasterActive && !gpuBackgroundMode && playing && !resultShown &&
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
                android.util.Log.i("TjaSlice", "diag skin=${diag[4]} comboAssets=${diag[0]} nowMs=${diag[2]} score=${diag[3]} renderW=$renderWidth renderH=$renderHeight rasterReady=${renderCostNs > 0}")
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
            fadeLoadingTransitionFrame()
            recordRenderCost(renderCostNs, 0L, 0L)
        }
        // Keep the transparent lane in the compositor's vsync loop even
        // when the worker publishes just after this callback. The View then
        // reuses the displayed immutable bitmap for one refresh instead of
        // waiting an extra frame for a new invalidation request.
        if (playing && !resultShown) {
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

    private fun onGameTouch(event: MotionEvent): Boolean {
        if (handle == 0L) return super.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val x = event.getX(event.actionIndex)
                val y = event.getY(event.actionIndex)
                // Daijiro 3 style split: classify and retain each pointer's
                // region independently so simultaneous left/right hits stay
                // distinct until that pointer is released.
                val (chartX, chartY) = logicalPoint(x, y) ?: return true
                // Daijiro 3 semantics: only the face is Don; every other
                // location, including outside the visible drum, is Ka.
                val kind = nativeTouchKind(
                    chartX,
                    chartY,
                    drumCx,
                    drumCy,
                    drumRadius,
                    drumInnerRatio,
                )
                if (BuildConfig.DEBUG && inputDebugCount < 12) {
                    val eventTimeNanos = if (Build.VERSION.SDK_INT >= 34) event.eventTimeNanos else null
                    val judge = tapAtAudioHead(kind, event.eventTime, eventTimeNanos)
                    android.util.Log.i(
                        "TjaInput",
                        "touch kind=$kind x=$chartX y=$chartY eventMs=${event.eventTime} " +
                            "judge=$judge nowMs=${"%.1f".format(java.util.Locale.US, NativeBridge.nativeNowMs(handle))}"
                    )
                    inputDebugCount++
                } else {
                    val eventTimeNanos = if (Build.VERSION.SDK_INT >= 34) event.eventTimeNanos else null
                    tapAtAudioHead(kind, event.eventTime, eventTimeNanos)
                }
                pointerKinds[event.getPointerId(event.actionIndex)] = kind
                touchDrum?.flash(kind == 0 || kind == 1)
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

    private fun tapAtAudioHead(
        kind: Int,
        eventTimeMs: Long,
        eventTimeNanos: Long? = null,
    ): Int {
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
            return NativeBridge.nativeTapAtKind(handle, kind, eventTimeMs)
        }
        val sampledAtNanos = sampleStartNanos + (sampleEndNanos - sampleStartNanos) / 2
        if (BuildConfig.DEBUG && inputDebugCount < 12) {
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
        return NativeBridge.nativeTapAtKindWithAudioHead(
            handle,
            kind,
            eventTimestampNanos,
            sampledAtNanos,
            playedFrames,
        )
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = onGameTouch(event)

    private fun logicalPoint(viewX: Float, viewY: Float): Pair<Float, Float>? =
        gameLogicalPoint(viewX, viewY, root.width, root.height, resolutionX, resolutionY)

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        if (resultShown && keyCode in intArrayOf(KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE,
                KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_K)) {
            confirmResult()
            return true
        }
        val kind = when (keyCode) {
            KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_D -> 0
            KeyEvent.KEYCODE_S, KeyEvent.KEYCODE_F -> 2
            KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_K -> 1
            KeyEvent.KEYCODE_L -> 3
            else -> null
        }
        if (kind != null) {
            tapAtAudioHead(kind, event?.eventTime ?: android.os.SystemClock.uptimeMillis())
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        handleBack()
    }

    private fun handleBack() {
        if (handle == 0L) {
            NativeWindow.finishWithoutTransition(this)
        } else if (resultShown) {
            NativeWindow.finishWithoutTransition(this)
        } else if (paused) {
            resumePlayback()
        } else {
            pausePlayback()
        }
    }

    private fun showResult() {
        if (BuildConfig.DEBUG && !resultShown) android.util.Log.i("TjaStage", "stage=result uptimeMs=${SystemClock.uptimeMillis()}")
        synchronized(audioTrackLock) {
            if (resultShown) return
            resultShown = true
            audioTrack?.let { runCatching { it.pause(); it.flush() } }
        }
        recordSaveData()
        abandonAudioFocus()
        dynamicSurfaceView.visibility = android.view.View.GONE
        laneBitmapView.visibility = android.view.View.GONE
        gpuLaneUnderlayView.visibility = android.view.View.GONE
        gpuNotesView.visibility = android.view.View.GONE
        backgroundBitmapView.visibility = android.view.View.GONE
        backgroundTextureView.visibility = android.view.View.GONE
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
        touchDrum?.visibility = android.view.View.GONE
        switchToResultRasterResolution()
        resultActions?.let { (it.parent as? ViewGroup)?.removeView(it) }
        val actions = ResultActionView(this, ::confirmResult)
        resultActions = actions
        root.addView(
            actions,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        )
    }

    /** Persists the finished play into the select HUD's save file. */
    private fun recordSaveData() {
        val chartPath = intent.getStringExtra(EXTRA_CHART) ?: return
        val course = intent.getIntExtra(EXTRA_COURSE, -1)
        if (course < 0) return
        val result = LongArray(20)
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
                cleared,
                intent.getBooleanExtra(EXTRA_AUTO_PLAY, false),
            )
            if (BuildConfig.DEBUG) {
                android.util.Log.i("TjaGame", "recorded result medals=$medals")
            }
        }
    }

    private fun switchToResultRasterResolution() {
        val size = resultRenderResolution(configuredRenderWidth, configuredRenderHeight)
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
        if (!resultShown && !wasPaused) pausePlayback()
    }

    override fun onResume() {
        super.onResume()
        requestHighRefresh(null)
        val shouldResume = pausedByLifecycle
        pausedByLifecycle = false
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
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            backCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            backCallback = null
        }
        super.onDestroy()
        stopEverything()
        if (handle != 0L) {
            val retiringHandle = handle
            handle = 0
            GAME_SESSION_EXECUTOR.execute { NativeBridge.nativeDestroy(retiringHandle) }
        }
        loadingTransitionView?.let { (it.parent as? ViewGroup)?.removeView(it) }
        loadingTransitionView = null
        loadingTransitionFrame?.bitmap?.recycle()
        loadingTransitionFrame = null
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
        touchDrum?.visibility = android.view.View.GONE
        stopRenderLoop()
        abandonAudioFocus()
        pauseOverlay?.let { (it.parent as? ViewGroup)?.removeView(it) }
        pauseOverlay = null
        resultActions?.let { (it.parent as? ViewGroup)?.removeView(it) }
        resultActions = null
    }

    private fun pausePlayback() {
        if (handle == 0L || paused || resultShown) return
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
        pauseButton?.visibility = android.view.View.GONE
        touchDrum?.visibility = android.view.View.GONE
        stopRenderLoop()
        NativeBridge.nativeResetInputTimeline(handle)
        if (pauseOverlay == null) {
            val overlay = PauseOverlayView(this, ::resumePlayback, { recreate() }, { NativeWindow.finishWithoutTransition(this) })
            pauseOverlay = overlay
            root.addView(
                overlay,
                android.widget.FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT
                )
            )
        }
    }

    private fun resumePlayback() {
        if (handle == 0L || !paused) return
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaPause",
                "phase=resume nowMs=${"%.3f".format(java.util.Locale.US, NativeBridge.nativeNowMs(handle))}"
            )
        }
        synchronized(audioTrackLock) {
            paused = false
            pausedByLifecycle = false
            pausedByFocus = false
        }
        pauseOverlay?.let { (it.parent as? ViewGroup)?.removeView(it) }
        pauseOverlay = null
        NativeBridge.nativeResetInputTimeline(handle)
        pauseButton?.visibility = android.view.View.VISIBLE
        touchDrum?.visibility = android.view.View.VISIBLE
        laneBitmapView.visibility = if (hardwareSpriteMode) android.view.View.GONE else android.view.View.VISIBLE
        backgroundBitmapView.visibility = android.view.View.VISIBLE
        backgroundTextureView.visibility = android.view.View.GONE
        startAudioAndRender()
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
            val bitmap = synchronized(frameLock) {
                frameBitmaps?.getOrNull(displayedFrame)
            } ?: return
            // A normal View already owns a transparent hardware layer. CLEAR
            // here would clear the window render target on Android device and erase
            // the animated background below this view. Only the result needs
            // an opaque black base; gameplay must leave the background intact.
            if (resultShown) canvas.drawColor(android.graphics.Color.BLACK)
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scale, rasterViewport.scale)
            canvas.drawBitmap(bitmap, 0f, 0f, paint)
            canvas.restore()
            recordPresentedFrame(System.nanoTime())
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
                if (!playing || resultShown) return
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
                if (rasterViewport.scale <= 0f) return
                val drawStartNs = if (BuildConfig.DEBUG) System.nanoTime() else 0L
                canvas.save()
                canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
                canvas.scale(rasterViewport.scale, rasterViewport.scale)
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

    /** GOGO lane is the pre-bar gameplay background layer. Keeping it as a
     *  GPU sprite preserves the source draw order without CPU-rasterizing a
     *  full-width translucent lane every frame. */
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
            val texture = gogoLaneBitmap ?: return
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
            var base = -1
            var note = 0
            while (note < count) {
                val offset = note * noteSpriteStride
                if (commands[offset].roundToInt() == 5) {
                    base = offset
                    break
                }
                note++
            }
            if (base < 0) return
            val sourceX = commands[base + 3].roundToInt()
            val sourceY = commands[base + 4].roundToInt()
            val sourceWidth = commands[base + 5].roundToInt()
            val sourceHeight = commands[base + 6].roundToInt()
            if (sourceX < 0 || sourceY < 0 || sourceWidth <= 0 || sourceHeight <= 0 ||
                sourceX + sourceWidth > texture.width || sourceY + sourceHeight > texture.height
            ) return
            source.set(sourceX, sourceY, sourceX + sourceWidth, sourceY + sourceHeight)
            rasterViewport.update(width, height, renderWidth, renderHeight)
            if (rasterViewport.scale <= 0f) return
            val x = commands[base + 1]
            val y = commands[base + 2]
            val paintOpacity = (commands[base + 9] * 255f).roundToInt().coerceIn(0, 255)
            paint.alpha = paintOpacity
            destination.set(x, y, x + commands[base + 7], y + commands[base + 8])
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scale, rasterViewport.scale)
            canvas.drawBitmap(texture, source, destination, paint)
            canvas.restore()
            paint.alpha = 255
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
            val bitmap = synchronized(laneFrameLock) {
                laneBitmaps?.getOrNull(laneDisplayedFrame)
            } ?: return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scale, rasterViewport.scale)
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

    private inner class BackgroundBitmapView(
        context: android.content.Context,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint().apply { isFilterBitmap = false; isAntiAlias = false }
        private val spritePaint = Paint().apply {
            isFilterBitmap = false
            isAntiAlias = false
        }
        private val spriteSource = Rect()
        private val spriteDestination = RectF()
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
            if (gpuBackgroundMode && playing && !resultShown) {
                val frame = pendingHardwareSpriteFrame ?: hardwareSpriteFrames?.acquire()?.also {
                    pendingHardwareSpriteFrame = it
                }
                if (frame != null) {
                    rasterViewport.update(width, height, renderWidth, renderHeight)
                    canvas.save()
                    canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
                    canvas.scale(rasterViewport.scale, rasterViewport.scale)
                    drawHardwareSpriteCommands(
                        canvas,
                        spritePaint,
                        spriteSource,
                        spriteDestination,
                        frame.commands,
                        frame.count,
                        audioTimeMsForRender(),
                        backgroundOnly = true,
                    )
                    canvas.restore()
                    recordBackgroundPresentedFrame(System.nanoTime())
                    postInvalidateOnAnimation()
                    return
                }
            }
            val bitmap = synchronized(backgroundFrameLock) {
                if (backgroundReadyFrame >= 0) {
                    backgroundDisplayedFrame = backgroundReadyFrame
                    backgroundReadyFrame = -1
                    backgroundFrameLock.notifyAll()
                }
                backgroundBitmaps?.getOrNull(backgroundDisplayedFrame)
            } ?: return
            rasterViewport.update(width, height, renderWidth, renderHeight)
            canvas.save()
            canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
            canvas.scale(rasterViewport.scale, rasterViewport.scale)
            canvas.drawBitmap(bitmap, 0f, backgroundCropTopPx().toFloat(), paint)
            canvas.restore()
            recordBackgroundPresentedFrame(System.nanoTime())
            // Keep composition on the display's vsync even when the next
            // raster is still being produced. Reusing the current bitmap is
            // cheaper than allowing a missed vsync to turn into a visible
            // multi-refresh background step.
            if (playing && !resultShown) postInvalidateOnAnimation()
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
            contentDescription = "一時停止"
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

    /** Daijiro 3-style lower touch drum input overlay. */
    private class TouchDrumView(
        context: android.content.Context,
        private val geometry: () -> FloatArray,
        private val input: (MotionEvent) -> Boolean,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        private val viewport = FittedRasterViewport()
        private var donUntil = 0L
        private var katUntil = 0L

        init {
            importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
            isClickable = false
        }

        fun flash(don: Boolean) {
            val until = android.os.SystemClock.uptimeMillis() + 120L
            if (don) donUntil = until else katUntil = until
            invalidate()
        }

        override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
            val handled = input(event)
            if (event.actionMasked == android.view.MotionEvent.ACTION_UP) performClick()
            return handled
        }

        override fun performClick(): Boolean {
            super.performClick()
            return true
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val values = geometry()
            viewport.update(width, height, values[5].toInt(), values[6].toInt())
            val scale = viewport.scale
            if (scale <= 0f) return
            val left = viewport.offsetX
            val top = viewport.offsetY
            val cx = left + values[0] * scale
            val cy = top + values[1] * scale
            val outer = values[2].coerceAtLeast(1f) * scale
            val baseOpacity = values.getOrNull(3)?.coerceIn(0f, 1f) ?: 0.22f
            val innerRatio = values.getOrNull(4)?.coerceIn(0.1f, 1f) ?: 0.648f
            val now = android.os.SystemClock.uptimeMillis()
            val don = now < donUntil
            val kat = now < katUntil
            val opacity = if (don || kat) maxOf(baseOpacity, 0.82f) else baseOpacity
            paint.style = android.graphics.Paint.Style.FILL
            paint.color = withAlpha(if (kat) 0xFFE0A0 else 0x313131, opacity)
            canvas.drawCircle(cx, cy, outer, paint)
            paint.color = withAlpha(if (don) 0xE63C28 else 0xFFFFFF, opacity)
            canvas.drawCircle(cx, cy, outer * innerRatio, paint)
            paint.style = android.graphics.Paint.Style.FILL
            if (now < maxOf(donUntil, katUntil)) postInvalidateOnAnimation()
        }

        private fun withAlpha(rgb: Int, opacity: Float): Int =
            ((opacity * 255f).roundToInt().coerceIn(0, 255) shl 24) or (rgb and 0x00FFFFFF)

    }

    private class PauseOverlayView(
        context: android.content.Context,
        private val resume: () -> Unit,
        private val retry: () -> Unit,
        private val quit: () -> Unit,
    ) : android.view.View(context) {
        private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        private val buttons = arrayOf("もどる", "やりなおす", "演奏中止")
        private val buttonRects = Array(3) { android.graphics.RectF() }

        init {
            isClickable = true
            isFocusable = true
            contentDescription = "ポーズ。もどる、やりなおす、演奏中止"
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val w = width.toFloat()
            val h = height.toFloat()
            paint.color = 0xB0101018.toInt()
            canvas.drawColor(paint.color)
            val panelW = (w * 0.42f).coerceAtLeast(420f)
            val panelH = (h * 0.34f).coerceAtLeast(260f)
            val panelLeft = (w - panelW) / 2f
            val top = (h - panelH) / 2f
            paint.color = 0xEE202027.toInt()
            canvas.drawRoundRect(panelLeft, top, panelLeft + panelW, top + panelH, 18f, 18f, paint)
            paint.color = android.graphics.Color.WHITE
            paint.textAlign = android.graphics.Paint.Align.CENTER
            paint.textSize = (panelH * 0.18f).coerceAtLeast(30f)
            canvas.drawText("ポーズ", w / 2f, top + panelH * 0.24f, paint)
            val gap = (panelW * 0.035f).coerceAtLeast(12f)
            val buttonW = (panelW - gap * 4f) / 3f
            val buttonH = (panelH * 0.25f).coerceAtLeast(68f)
            val buttonTop = top + panelH * 0.48f
            paint.textSize = (buttonH * 0.27f).coerceAtLeast(20f)
            for (i in buttons.indices) {
                val buttonLeft = panelLeft + gap + i * (buttonW + gap)
                buttonRects[i].set(buttonLeft, buttonTop, buttonLeft + buttonW, buttonTop + buttonH)
                paint.color = if (i == 0) 0xFF3B6E63.toInt() else 0xFF302C35.toInt()
                canvas.drawRoundRect(buttonRects[i], 14f, 14f, paint)
                paint.color = android.graphics.Color.WHITE
                canvas.drawText(buttons[i], buttonLeft + buttonW / 2f, buttonTop + buttonH * 0.62f, paint)
            }
            paint.textSize = (panelH * 0.09f).coerceAtLeast(18f)
            paint.color = 0xFFD0C8D0.toInt()
            canvas.drawText("再開", w / 2f, top + panelH * 0.88f, paint)
        }

        override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
            if (event.actionMasked == android.view.MotionEvent.ACTION_UP) {
                val index = buttonRects.indexOfFirst { it.contains(event.x, event.y) }
                when (index) {
                    0 -> resume()
                    1 -> retry()
                    2 -> quit()
                    else -> resume()
                }
                performClick()
            }
            return true
        }

        override fun performClick(): Boolean {
            super.performClick()
            return true
        }
    }

    private fun confirmResult() {
        if (resultShown && NativeBridge.nativeResultConfirm(handle)) NativeWindow.finishWithoutTransition(this)
    }

    /** OpenTaiko decide: skip the result animation, then return to selection. */
    private class ResultActionView(context: android.content.Context, confirm: () -> Unit) : android.view.View(context) {
        init {
            isClickable = true
            isFocusable = true
            contentDescription = "結果。タップでアニメーションを省略、もう一度タップで選曲へ"
            setOnClickListener { confirm() }
        }
    }
    companion object {
        private val GAME_SESSION_EXECUTOR = Executors.newSingleThreadExecutor { runnable ->
            Thread(runnable, "tja-game-session").apply { isDaemon = true }
        }
        private const val AUDIO_BLOCK_FRAMES = 256
        private const val MAX_NOTE_SPRITES = 2048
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

/** Pure touch classifier kept outside the Activity so the input contract is
 * unit-testable without a Window or a running native session. */
internal fun nativeTouchKind(
    chartX: Float,
    chartY: Float,
    drumCx: Float,
    drumCy: Float,
    drumRadius: Float,
    innerRatio: Float,
): Int {
    val dx = chartX - drumCx
    val dy = chartY - drumCy
    val outer = drumRadius.coerceAtLeast(1f)
    val faceRadius = outer * innerRatio.coerceIn(0.1f, 1f)
    val don = dx * dx + dy * dy <= faceRadius * faceRadius
    val right = dx >= 0f
    return when {
        don && !right -> 0
        don -> 1
        !right -> 2
        else -> 3
    }
}

/** Maps view-space touches into the fitted OpenTaiko logical canvas. Ignore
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
    if (viewport.scale <= 0f) return null
    return ((viewX - viewport.offsetX) / viewport.scale) to ((viewY - viewport.offsetY) / viewport.scale)
}

internal fun pauseReleaseShouldActivate(
    pressed: Boolean,
    cancelled: Boolean,
    x: Float,
    y: Float,
    width: Int,
    height: Int,
): Boolean = pressed && !cancelled && x >= 0f && y >= 0f && x < width && y < height

/** One aspect-fit transform shared by every raster-sized Canvas layer. */
internal class FittedRasterViewport {
    var scale = 0f
        private set
    var offsetX = 0f
        private set
    var offsetY = 0f
        private set

    fun update(viewWidth: Int, viewHeight: Int, contentWidth: Int, contentHeight: Int) {
        if (viewWidth <= 0 || viewHeight <= 0 || contentWidth <= 0 || contentHeight <= 0) {
            scale = 0f
            offsetX = 0f
            offsetY = 0f
            return
        }
        scale = minOf(viewWidth.toFloat() / contentWidth, viewHeight.toFloat() / contentHeight)
        offsetX = (viewWidth - contentWidth * scale) / 2f
        offsetY = (viewHeight - contentHeight * scale) / 2f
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

/** Preserve authored pixels at every refresh rate. Performance must come from
 * sprite/cached rendering, never discarding gameplay image detail. */
@Suppress("UNUSED_PARAMETER")
internal fun renderResolutionForRefreshRate(width: Int, height: Int, refreshRate: Float): Pair<Int, Int> {
    return width.coerceAtLeast(1) to height.coerceAtLeast(1)
}

/** Menu skins use authored 1920x1080 pixels; lowering this raster visibly
 * blurs text and note-bar edges without making the AVD meet its frame budget. */
internal fun menuRenderResolution(width: Int, height: Int): Pair<Int, Int> = width to height

internal fun resultRenderResolution(width: Int, height: Int): Pair<Int, Int> =
    width.coerceAtLeast(1) to height.coerceAtLeast(1)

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
