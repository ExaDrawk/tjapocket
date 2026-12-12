package com.drawk.tjapocket.native

import android.os.Build
import android.provider.Settings
import android.hardware.display.DisplayManager
import android.app.Activity
import android.view.Display
import android.view.Surface
import android.view.SurfaceHolder
import android.view.Window
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.drawk.tjapocket.BuildConfig
import kotlin.math.roundToInt
import androidx.core.content.edit
import androidx.core.graphics.drawable.toDrawable
import android.annotation.SuppressLint

internal data class WindowRefreshHint(val displayModeId: Int, val refreshRateHz: Float)
internal enum class StageAspectMode { FIT, STRETCH }

internal data class DisplayRefreshRequest(
    val currentHz: Float,
    val supportedHz: List<Float>,
    val peakHz: Float?,
    val requestedHz: Float,
)
internal data class ScreenFrameWindow(
    val windowSize: Int,
    val requestedHz: Float,
    val measuredHz: Float,
    val averageWorkMs: Float,
    val maximumWorkMs: Float,
    val jankFrames: Int,
    val missedVsyncs: Int,
)

/** CActFIFOBlack: counter 0..100, one step per 5 ms, integer opacity. */
internal fun openTaikoBlackFadeOpacity(elapsedMs: Long, fadeIn: Boolean): Int {
    val counter = (elapsedMs.coerceAtLeast(0L) / 5L).coerceAtMost(100L).toInt()
    return (if (fadeIn) 100 - counter else counter) * 255 / 100
}

/** One-shot handoff between the result and its retained selection Activity. */
internal object ResultReturnFade {
    private var pending = false
    fun publish() { pending = true }
    fun take(): Boolean = pending.also { pending = false }
}

@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class OpenTaikoBlackFadeView(
    context: android.content.Context,
    skinDir: String?,
    private val logicalWidth: Float,
) : android.view.View(context) {
    private val tile = skinDir?.let {
        android.graphics.BitmapFactory.decodeFile(java.io.File(it, "Graphics/Tile_Black.png").path)
    }
    private val paint = android.graphics.Paint().apply {
        shader = tile?.let {
            android.graphics.BitmapShader(it, android.graphics.Shader.TileMode.REPEAT, android.graphics.Shader.TileMode.REPEAT)
        }
        color = android.graphics.Color.BLACK
    }
    private val shaderMatrix = android.graphics.Matrix()
    private var startedAtMs: Long? = null
    private var fadeIn = true
    private var completed = false
    private val completionGate = MenuFrameCommitGate()
    private var completionTicket = 0L
    private var onComplete: (() -> Unit)? = null

    init {
        isClickable = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun start(fadeIn: Boolean, onComplete: () -> Unit) {
        this.fadeIn = fadeIn
        this.onComplete = onComplete
        completed = false
        completionGate.reset()
        completionTicket = completionGate.reserve()
        startedAtMs = android.os.SystemClock.uptimeMillis()
        if (BuildConfig.DEBUG) android.util.Log.i("TjaResultFade", "start fadeIn=$fadeIn")
        invalidate()
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        val elapsed = startedAtMs?.let { android.os.SystemClock.uptimeMillis() - it }
        paint.alpha = elapsed?.let { openTaikoBlackFadeOpacity(it, fadeIn) } ?: 255
        val scale = width / logicalWidth.coerceAtLeast(1f)
        paint.shader?.setLocalMatrix(shaderMatrix.apply { setScale(scale, scale) })
        // Match the source's optional Tile_Black texture, including its alpha.
        if (tile != null) canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), paint)
        if (elapsed != null && !completed) {
            if (elapsed >= 500L) {
                completed = true
                val ticket = completionTicket
                val completion = onComplete
                NativeWindow.afterFrameCommit(this) {
                    if (completionGate.accepts(ticket) && isAttachedToWindow) {
                        if (BuildConfig.DEBUG) android.util.Log.i("TjaResultFade", "committed fadeIn=$fadeIn")
                        completion?.invoke()
                    }
                }
            } else postInvalidateOnAnimation()
        }
    }
}

/** Fixed-window Choreographer cadence meter with no per-frame storage allocation. */
internal class ChoreographerRateMeter(private val windowSize: Int = 128) {
    private var requestedHz = 0f
    private var windowStartNanos = 0L
    private var lastFrameNanos = 0L
    private var frameCount = 0
    private var jankFrames = 0
    private var missedVsyncs = 0
    private var totalWorkNanos = 0L
    private var maximumWorkNanos = 0L

    fun reset() {
        windowStartNanos = 0L
        lastFrameNanos = 0L
        frameCount = 0
        jankFrames = 0
        missedVsyncs = 0
        totalWorkNanos = 0L
        maximumWorkNanos = 0L
    }

    fun record(frameTimeNanos: Long, targetHz: Float, workNanos: Long = 0L): ScreenFrameWindow? {
        if (!targetHz.isFinite() || targetHz <= 0f) {
            reset()
            requestedHz = 0f
            return null
        }
        if (requestedHz != targetHz) {
            reset()
            requestedHz = targetHz
        }
        if (lastFrameNanos == 0L) {
            windowStartNanos = frameTimeNanos
            lastFrameNanos = frameTimeNanos
            return null
        }
        // Repeated/backward timestamps are not newly displayed frames; do
        // not reset the denominator and fabricate a many-thousand-Hz window.
        if (frameTimeNanos <= lastFrameNanos) return null

        val intervalNanos = frameTimeNanos - lastFrameNanos
        val expectedNanos = 1_000_000_000.0 / targetHz
        val ratio = intervalNanos / expectedNanos
        if (ratio > 1.5) jankFrames++
        missedVsyncs += (ratio.roundToInt() - 1).coerceAtLeast(0)
        val boundedWorkNanos = workNanos.coerceAtLeast(0L)
        totalWorkNanos += boundedWorkNanos
        maximumWorkNanos = maxOf(maximumWorkNanos, boundedWorkNanos)
        frameCount++
        lastFrameNanos = frameTimeNanos
        if (frameCount < windowSize) return null

        val elapsedNanos = (frameTimeNanos - windowStartNanos).coerceAtLeast(1L)
        val result = ScreenFrameWindow(
            windowSize = frameCount,
            requestedHz = targetHz,
            measuredHz = (frameCount * 1_000_000_000.0 / elapsedNanos).toFloat(),
            averageWorkMs = (totalWorkNanos.toDouble() / frameCount / 1_000_000.0).toFloat(),
            maximumWorkMs = maximumWorkNanos / 1_000_000f,
            jankFrames = jankFrames,
            missedVsyncs = missedVsyncs,
        )
        windowStartNanos = frameTimeNanos
        frameCount = 0
        jankFrames = 0
        missedVsyncs = 0
        totalWorkNanos = 0L
        maximumWorkNanos = 0L
        return result
    }
}

internal fun logScreenFrameWindow(screen: String, window: ScreenFrameWindow) {
    if (!BuildConfig.DEBUG) return
    android.util.Log.i(
        "TjaScreenFrameRate",
        "screen=$screen window=${window.windowSize} requestedHz=${"%.2f".format(java.util.Locale.US, window.requestedHz)} " +
            "measuredHz=${"%.2f".format(java.util.Locale.US, window.measuredHz)} " +
            "averageWorkMs=${"%.3f".format(java.util.Locale.US, window.averageWorkMs)} " +
            "maximumWorkMs=${"%.3f".format(java.util.Locale.US, window.maximumWorkMs)} " +
            "jankFrames=${window.jankFrames}/${window.windowSize} missedVsyncs=${window.missedVsyncs}",
    )
}

internal fun preferredWindowRefreshHint(refreshRateHz: Float) =
    WindowRefreshHint(displayModeId = 0, refreshRateHz = refreshRateHz)

/** Shared fullscreen policy for the Rust-rendered OpenTaiko screens. */
internal object NativeWindow {
    /** Retire/reveal bitmap layers only after their replacement window commits. */
    fun afterFrameCommit(view: android.view.View?, action: () -> Unit) {
        if (view == null || !view.isAttachedToWindow) {
            action()
        } else if (android.os.Build.VERSION.SDK_INT >= 29 && view.isHardwareAccelerated) {
            view.viewTreeObserver.registerFrameCommitCallback {
                android.os.Handler(android.os.Looper.getMainLooper()).post { action() }
            }
            view.invalidate()
        } else {
            view.postOnAnimation { view.postOnAnimation { action() } }
        }
    }
    @Volatile private var currentAspectMode = StageAspectMode.FIT
    @Volatile private var aspectModeLoaded = false

    fun aspectMode(context: android.content.Context): StageAspectMode {
        if (!aspectModeLoaded) synchronized(this) {
            if (!aspectModeLoaded) {
                currentAspectMode = if (
                    context.getSharedPreferences("display", android.content.Context.MODE_PRIVATE)
                        .getString("aspect_mode", "fit") == "stretch"
                ) StageAspectMode.STRETCH else StageAspectMode.FIT
                aspectModeLoaded = true
            }
        }
        return currentAspectMode
    }

    fun saveAspectMode(context: android.content.Context, mode: StageAspectMode) {
        currentAspectMode = mode
        aspectModeLoaded = true
        context.getSharedPreferences("display", android.content.Context.MODE_PRIVATE)
            .edit { putString("aspect_mode", if (mode == StageAspectMode.STRETCH) "stretch" else "fit") }
    }

    fun currentAspectMode(): StageAspectMode = currentAspectMode

    // Keep full-frame menu bitmaps on the Surface's hardware path where it is available.
    fun lockFrameCanvas(holder: SurfaceHolder) = runCatching {
        if (android.os.Build.VERSION.SDK_INT >= 26) holder.lockHardwareCanvas() else holder.lockCanvas()
    }.getOrNull()?.also { NativeFpsOverlay.surfaceFrame() }

    fun setStageContent(activity: Activity, content: android.widget.FrameLayout): NativeStageHost {
        content.setBackgroundColor(android.graphics.Color.BLACK)
        content.clipChildren = true
        val host = NativeStageHost(activity, aspectMode(activity))
        host.addView(content, android.widget.FrameLayout.LayoutParams(
            android.view.ViewGroup.LayoutParams.MATCH_PARENT,
            android.view.ViewGroup.LayoutParams.MATCH_PARENT,
        ))
        activity.setContentView(host)
        NativeFpsOverlay.install(activity)
        return host
    }

    fun enterFullscreen(window: Window) {
        window.setBackgroundDrawable(android.graphics.Color.BLACK.toDrawable())
        // These screens are one game stage split across Android Activities;
        // WindowManager animations must not substitute for OpenTaiko's own.
        window.setWindowAnimations(0)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = android.view.WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller.hide(WindowInsetsCompat.Type.systemBars())
        // A fixed mode id overrides preferredRefreshRate and can ignore the
        // user's refresh cap. Let each screen request a refresh-rate hint.
        val refreshHint = preferredWindowRefreshHint(0f)
        window.attributes = window.attributes.apply {
            preferredDisplayModeId = refreshHint.displayModeId
            preferredRefreshRate = refreshHint.refreshRateHz
        }
    }

    fun configureNoActivityTransitions(activity: Activity) {
        if (Build.VERSION.SDK_INT >= 34) {
            activity.overrideActivityTransition(Activity.OVERRIDE_TRANSITION_OPEN, 0, 0)
            activity.overrideActivityTransition(Activity.OVERRIDE_TRANSITION_CLOSE, 0, 0)
        }
    }

    @Suppress("DEPRECATION")
    fun suppressActivityTransition(activity: Activity) {
        if (Build.VERSION.SDK_INT >= 34) {
            configureNoActivityTransitions(activity)
        } else {
            activity.overridePendingTransition(0, 0)
        }
    }

    @Suppress("DEPRECATION")
    fun finishWithoutTransition(activity: Activity) {
        configureNoActivityTransitions(activity)
        activity.finish()
        if (Build.VERSION.SDK_INT < 34) activity.overridePendingTransition(0, 0)
    }

    @Suppress("DEPRECATION")
    fun requestHighRefresh(window: Window, surface: Surface?, screen: String): DisplayRefreshRequest? {
        val context = window.decorView.context
        val display = if (Build.VERSION.SDK_INT >= 30) {
            window.decorView.display
                ?: context.getSystemService(DisplayManager::class.java)
                    ?.getDisplay(Display.DEFAULT_DISPLAY)
        } else {
            window.windowManager.defaultDisplay
        } ?: return null
        val current = display.refreshRate.takeIf { it.isFinite() && it > 0f } ?: 60f
        val supported = display.supportedModes
            .map { it.refreshRate }
            .filter { it.isFinite() && it > 0f }
            .distinctBy { (it * 100).roundToInt() }
            .sorted()
        val peak = runCatching {
            Settings.System.getFloat(context.contentResolver, "peak_refresh_rate")
        }.getOrNull()
        val requested = preferredGameRefreshRate(supported, current, peak)
        val selection = DisplayRefreshRequest(current, supported, peak, requested)
        val hint = preferredWindowRefreshHint(requested)
        window.attributes = window.attributes.apply {
            preferredDisplayModeId = hint.displayModeId
            preferredRefreshRate = hint.refreshRateHz
        }
        if (Build.VERSION.SDK_INT >= 30 && surface?.isValid == true) {
            if (Build.VERSION.SDK_INT >= 31) {
                surface.setFrameRate(
                    requested,
                    Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
                    Surface.CHANGE_FRAME_RATE_ALWAYS,
                )
            } else {
                surface.setFrameRate(requested, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
            }
        }
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaRefresh",
                "screen=$screen currentHz=${"%.2f".format(java.util.Locale.US, current)} " +
                    "requestedHz=${"%.2f".format(java.util.Locale.US, requested)} " +
                    "supportedHz=${supported.joinToString(",") { "%.2f".format(java.util.Locale.US, it) }}",
            )
        }
        return selection
    }
}
