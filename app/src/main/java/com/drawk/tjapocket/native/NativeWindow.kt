package com.drawk.tjapocket.native

import android.os.Build
import android.provider.Settings
import android.hardware.display.DisplayManager
import android.app.Activity
import android.view.Display
import android.view.Surface
import android.view.Window
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.drawk.tjapocket.BuildConfig
import kotlin.math.roundToInt

internal data class WindowRefreshHint(val displayModeId: Int, val refreshRateHz: Float)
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
    fun enterFullscreen(window: Window) {
        // These screens are one game stage split across Android Activities;
        // WindowManager animations must not substitute for OpenTaiko's own.
        window.setWindowAnimations(0)
        WindowCompat.setDecorFitsSystemWindows(window, false)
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

    @Suppress("DEPRECATION")
    fun suppressActivityTransition(activity: Activity) {
        activity.overridePendingTransition(0, 0)
    }

    @Suppress("DEPRECATION")
    fun finishWithoutTransition(activity: Activity) {
        activity.finish()
        activity.overridePendingTransition(0, 0)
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
        val supported = if (Build.VERSION.SDK_INT >= 23) {
            display.supportedModes
                .map { it.refreshRate }
                .filter { it.isFinite() && it > 0f }
                .distinctBy { (it * 100).roundToInt() }
                .sorted()
        } else {
            listOf(current)
        }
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
