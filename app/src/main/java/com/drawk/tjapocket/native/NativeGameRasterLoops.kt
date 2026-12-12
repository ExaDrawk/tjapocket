package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.os.Process
import android.view.Choreographer
import com.drawk.tjapocket.BuildConfig
import kotlin.concurrent.thread
import androidx.core.graphics.createBitmap
import androidx.core.util.size

internal fun NativeGameActivity.newLaneBitmapPool(): Array<Bitmap> = Array(3) {
        createBitmap(renderWidth, laneCropHeightPx(), Bitmap.Config.ARGB_8888)
    }

    /** The CPU layers' three-deep bitmaps (foreground, background, characters). */
internal fun NativeGameActivity.allocateCpuLayerBitmaps() {
        if (frameBitmaps == null) frameBitmaps = Array(3) {
            createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        }
        if (backgroundBitmaps == null) backgroundBitmaps = Array(3) {
            createBitmap(backgroundRasterWidthPx(), backgroundRasterCropHeightPx(), Bitmap.Config.ARGB_8888)
        }
        if (characterBitmaps == null) characterBitmaps = Array(3) {
            createBitmap(backgroundRasterWidthPx(), backgroundRasterCropHeightPx(), Bitmap.Config.ARGB_8888)
        }
    }

    /** The CPU HUD and label layers; the GPU surface draws them in its one frame. */
internal fun NativeGameActivity.allocateCpuHudBitmaps() {
        taikoHudBitmap = createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888).also {
            NativeBridge.nativeRenderStaticBitmap(handle, it, renderWidth, renderHeight, false, true)
            it.prepareToDraw()
        }
        // Both flags request only Mtaiko's labels, for the post-pad pass.
        taikoLabelsBitmap = createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888).also {
            NativeBridge.nativeRenderStaticBitmap(handle, it, renderWidth, renderHeight, true, true)
        }
        panelLabelsBitmap = createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888).also {
            NativeBridge.nativeRenderStaticBitmap(handle, it, renderWidth, renderHeight, true)
            it.prepareToDraw()
        }
    }

internal fun NativeGameActivity.switchToSoftwareLaneFallback() {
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
internal fun NativeGameActivity.startRasterLoop() {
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
                                foregroundRasterNeedsFrame(
                                    resultShown,
                                    endingShown && !resultShown && !gpuEndingEnabled,
                                    staticPublished,
                                    resultShown && gameGpuResultMode && gameGpuAttached && resultLayerRaised,
                                )
                            if (hasDemand) {
                                val candidate = firstAvailableRenderBuffer(RenderBufferState(bitmaps.size, displayedFrame, readyFrame, inFlightFrame, retiredFrameIndices))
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
internal fun NativeGameActivity.startBackgroundRasterLoop() {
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
                                val candidate = firstAvailableRenderBuffer(RenderBufferState(bitmaps.size, backgroundDisplayedFrame, backgroundReadyFrame, backgroundInFlightFrame))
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

internal fun NativeGameActivity.collectBackgroundSprites() {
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
internal fun NativeGameActivity.startLaneRasterLoop() {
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
                                val candidate = firstAvailableRenderBuffer(RenderBufferState(bitmaps.size, laneDisplayedFrame, laneReadyFrame, laneInFlightFrame))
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
                    synchronized(laneFrameLock) {
                        if (laneWorkerEpoch.isCurrent(generation)) {
                            laneInFlightFrame = -1
                            if (rendered && laneRasterActive && playing) {
                                // Lane is always presented through the normal
                                // hardware bitmap View; doFrame exchanges this
                                // buffer and invalidates it.
                                laneReadyFrame = index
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

internal fun NativeGameActivity.requestResultIfEnded() {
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
