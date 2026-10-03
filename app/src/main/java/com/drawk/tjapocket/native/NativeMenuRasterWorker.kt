package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.os.Process
import com.drawk.tjapocket.BuildConfig
import java.util.Locale
import kotlin.concurrent.thread

internal data class MenuTransitionFrame(
    val bitmap: Bitmap,
    val startedAtNanos: Long,
    val width: Int,
    val height: Int,
    val selectUnderlay: Boolean = false,
)

/** One immutable select frame shared with the following difficulty Activity. */
internal object MenuTransitionFrameStore {
    @Volatile private var pending: MenuTransitionFrame? = null

    @Synchronized
    fun publish(bitmap: Bitmap?, startedAtNanos: Long, width: Int, height: Int, selectUnderlay: Boolean = false) {
        val previous = pending
        pending = bitmap?.copy(Bitmap.Config.ARGB_8888, false)?.let {
            MenuTransitionFrame(it, startedAtNanos, width, height, selectUnderlay)
        }
        previous?.bitmap?.recycle()
    }

    @Synchronized
    fun take(): MenuTransitionFrame? {
        val frame = pending
        pending = null
        return frame
    }
}

/** Keeps menu JNI rasterization and pixel upload off the Choreographer thread. */
internal class NativeMenuRasterWorker(
    private val screen: String,
    private val width: Int,
    private val height: Int,
    private val requestedHz: Float,
    private val render: (pixels: IntArray, frameTimeNanos: Long) -> Unit,
    private val onClosed: () -> Unit,
    private val renderBitmap: ((bitmap: Bitmap, frameTimeNanos: Long) -> Boolean)? = null,
) {
    private data class Buffer(val pixels: IntArray, val bitmap: Bitmap)

    private val lock = Object()
    private val buffers = Array(BUFFER_COUNT) {
        Buffer(
            IntArray(width * height),
            Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888),
        )
    }
    private val mailbox = MenuFrameMailbox(BUFFER_COUNT)
    private var active = false
    private var closing = false
    private var frameRequest = 0L
    private var consumedRequest = 0L
    private var frameTimeNanos = 0L

    init {
        thread(start = true, name = "tja-$screen-menu-raster", isDaemon = true) {
            try {
                runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY) }
                runLoop()
            } finally {
                onClosed()
            }
        }
    }

    fun resume() {
        synchronized(lock) {
            if (closing) return
            active = true
            frameRequest++
            frameTimeNanos = System.nanoTime()
            lock.notifyAll()
        }
    }

    fun pause() {
        synchronized(lock) {
            active = false
            lock.notifyAll()
        }
    }

    fun request(frameTimeNanos: Long) {
        synchronized(lock) {
            if (!active || closing) return
            this.frameTimeNanos = frameTimeNanos
            frameRequest++
            lock.notifyAll()
        }
    }

    fun latestBitmap(): Bitmap? {
        val index = mailbox.acquireLatest()
        return buffers.getOrNull(index)?.bitmap
    }

    fun close() {
        synchronized(lock) {
            active = false
            closing = true
            lock.notifyAll()
        }
    }

    private fun runLoop() {
        var windowStartNanos = 0L
        var windowFrames = 0
        var windowWorkNanos = 0L
        var maxWorkNanos = 0L
        var windowDirectFrames = 0
        var windowFallbackFrames = 0
        val workSamplesNanos = LongArray(RASTER_WINDOW_SIZE)
        var previousAcquisitionCounts = Triple(0L, 0L, 0L)
        while (true) {
            var index = -1
            var requestedFrameTimeNanos = 0L
            synchronized(lock) {
                while (!closing && (!active || frameRequest <= consumedRequest)) {
                    try {
                        lock.wait()
                    } catch (_: InterruptedException) {
                        if (closing) break
                    }
                }
                if (closing) return
                index = mailbox.takeWorkSlot()
                if (index >= 0) {
                    consumedRequest = frameRequest
                    requestedFrameTimeNanos = frameTimeNanos
                } else {
                    try {
                        lock.wait()
                    } catch (_: InterruptedException) {
                        if (closing) return
                    }
                }
            }
            if (index < 0) continue

            val workStartNanos = System.nanoTime()
            val buffer = buffers[index]
            val renderedDirectly = renderBitmap?.invoke(buffer.bitmap, requestedFrameTimeNanos) == true
            if (!renderedDirectly) {
                render(buffer.pixels, requestedFrameTimeNanos)
                buffer.bitmap.setPixels(buffer.pixels, 0, width, 0, 0, width, height)
            }
            val workNanos = System.nanoTime() - workStartNanos
            val published = synchronized(lock) {
                if (closing || !active) mailbox.cancelWork(index) else mailbox.publish(index)
                lock.notifyAll()
                !closing && active
            }
            if (published && BuildConfig.DEBUG) {
                if (renderedDirectly) windowDirectFrames++ else windowFallbackFrames++
                val now = System.nanoTime()
                if (windowStartNanos == 0L) windowStartNanos = now
                workSamplesNanos[windowFrames] = workNanos
                windowFrames++
                windowWorkNanos += workNanos
                maxWorkNanos = maxOf(maxWorkNanos, workNanos)
                if (windowFrames >= RASTER_WINDOW_SIZE) {
                    val elapsed = (now - windowStartNanos).coerceAtLeast(1L)
                    val measuredHz = windowFrames * 1_000_000_000.0 / elapsed
                    val sorted = workSamplesNanos.copyOf().apply { sort() }
                    val p95WorkMs = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
                    val acquisitions = mailbox.frameAcquisitionCounts()
                    android.util.Log.i(
                        "TjaMenuRasterRate",
                        "screen=$screen window=$windowFrames requestedHz=${"%.2f".format(Locale.US, requestedHz)} " +
                            "measuredHz=${"%.2f".format(Locale.US, measuredHz)} " +
                            "averageWorkMs=${"%.3f".format(Locale.US, windowWorkNanos / windowFrames / 1_000_000.0)} " +
                            "p95WorkMs=${"%.3f".format(Locale.US, p95WorkMs)} " +
                            "maximumWorkMs=${"%.3f".format(Locale.US, maxWorkNanos / 1_000_000.0)} " +
                            "directFrames=$windowDirectFrames fallbackFrames=$windowFallbackFrames " +
                            "freshAcquired=${acquisitions.first - previousAcquisitionCounts.first} " +
                            "repeatedAcquired=${acquisitions.second - previousAcquisitionCounts.second} " +
                            "unacquiredFrames=${acquisitions.third - previousAcquisitionCounts.third}",
                    )
                    previousAcquisitionCounts = acquisitions
                    windowStartNanos = now
                    windowFrames = 0
                    windowWorkNanos = 0L
                    maxWorkNanos = 0L
                    windowDirectFrames = 0
                    windowFallbackFrames = 0
                }
            }
        }
    }

    private companion object {
        const val BUFFER_COUNT = 3
        const val RASTER_WINDOW_SIZE = 128
    }
}

/** Three-buffer handoff: one displayed, one ready, and one being rasterized. */
internal class MenuFrameMailbox(private val bufferCount: Int) {
    private var displayed = -1
    private var ready = -1
    private var rendering = -1
    private var freshPresented = 0L
    private var repeatedPresented = 0L
    private var unpresentedFrames = 0L

    @Synchronized
    fun takeWorkSlot(): Int {
        if (rendering >= 0) return -1
        for (index in 0 until bufferCount) {
            // A display callback may wake us before acquiring the latest frame.
            // Keep the published slot readable until its replacement is complete.
            if (index != displayed && index != ready) {
                rendering = index
                return index
            }
        }
        return -1
    }

    @Synchronized
    fun publish(index: Int) {
        if (rendering == index) {
            rendering = -1
            if (ready >= 0) unpresentedFrames++
            ready = index
        }
    }

    @Synchronized
    fun cancelWork(index: Int) {
        if (rendering == index) rendering = -1
    }

    @Synchronized
    fun acquireLatest(): Int {
        if (ready >= 0) {
            displayed = ready
            ready = -1
            freshPresented++
        } else if (displayed >= 0) {
            repeatedPresented++
        }
        return displayed
    }

    /** Real buffer handoffs; Canvas presentation/scan-out is a separate gate. */
    @Synchronized
    fun frameAcquisitionCounts(): Triple<Long, Long, Long> =
        Triple(freshPresented, repeatedPresented, unpresentedFrames)
}
