package com.drawk.tjapocket.native

import kotlin.math.abs
import kotlin.math.roundToInt
import androidx.core.util.size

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
internal data class RenderBufferState(
    val bufferCount: Int,
    val displayed: Int,
    val ready: Int,
    val inFlight: Int,
    val retired: RetiredFrameIndices? = null,
)

internal fun firstAvailableRenderBuffer(state: RenderBufferState): Int {
    var index = 0
    val limit = state.bufferCount.coerceAtLeast(0)
    while (index < limit) {
        if (index != state.displayed && index != state.ready && index != state.inFlight && state.retired?.contains(index) != true) {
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

internal fun foregroundRasterNeedsFrame(
    result: Boolean,
    ending: Boolean,
    staticPublished: Boolean,
    gpuResultPresented: Boolean = false,
): Boolean = (result && !gpuResultPresented) || ending || !staticPublished

/**
 * The result has two presenters (the CPU bitmap and the GPU surface). Only one
 * may raise its layer: while the GPU result is active the CPU frame must not
 * reveal itself, or the slow CPU raster stays on top and the presented rate
 * falls with its frame cost. The GPU timeout reveals the CPU path explicitly.
 */
internal fun cpuResultShouldReveal(drawnResult: Boolean, gpuResultMode: Boolean): Boolean =
    drawnResult && !gpuResultMode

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
