package com.drawk.tjapocket.native

import android.os.Build
import android.os.Process
import android.os.SystemClock
import android.view.Choreographer
import android.view.ViewGroup
import android.widget.ImageView
import com.drawk.tjapocket.BuildConfig
import kotlin.concurrent.thread
import androidx.core.view.isVisible

    /** Exchange ready buffers on the display thread. Native rasterization stays
     *  on its worker; this callback only swaps indices and schedules View
     *  invalidation, so the UI compositor sees the same vsync as the game. */
internal fun NativeGameActivity.startRenderLoop() {
        if (renderChoreographer != null) return
        renderActive = true
        renderChoreographer = Choreographer.getInstance()
        renderChoreographer?.postFrameCallback(this)
    }

internal fun NativeGameActivity.stopRenderLoop() {
        renderActive = false
        renderChoreographer?.removeFrameCallback(this)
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

    /**
     * The gameplay GPU present path: one thread replays the complete gameplay
     * composition onto the surface each vsync (the UI thread's [doFrame] is
     * the vsync, as on the Lua screens). It attaches the surface itself and
     * falls back to the CPU layers once when that fails.
     */
internal fun NativeGameActivity.startGameplayGpuLoop() {
        val gate = if (gameGpuResultMode) resultPresent else gamePresent
        if (!gate.useGpu || gate.failed || handle == 0L) return
        val existing = gameGpuThread
        if (existing != null && existing.isAlive) {
            gameGpuRunning = true
            synchronized(gameGpuLock) { gameGpuLock.notifyAll() }
            if (gameGpuAttached && !gameGpuActive) {
                gameGpuActive = true
                endingBitmapView.visibility = android.view.View.GONE
            }
            return
        }
        if (gameGpuAttached) {
            gameGpuActive = true
            endingBitmapView.visibility = android.view.View.GONE
        }
        val screen = handle
        gameGpuRunning = true
        gameGpuSeenTicks = 0L
        gameGpuThread = thread(start = true, name = "tja-game-gpu") {
            runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_DISPLAY) }
            while (gameGpuRunning && playing && (!resultShown || gameGpuResultMode)) {
                val gate = if (gameGpuResultMode) resultPresent else gamePresent
                synchronized(gameGpuLock) {
                    while (gameGpuRunning && playing && (!resultShown || gameGpuResultMode) &&
                        gameGpuTicks == gameGpuSeenTicks && !gameGpuDetachPending
                    ) {
                        gameGpuLock.wait(50)
                    }
                    gameGpuSeenTicks = gameGpuTicks
                }
                if (!gameGpuRunning || !playing || (resultShown && !gameGpuResultMode)) break
                var attachTarget: android.view.Surface? = null
                var attachWidth = 0
                var attachHeight = 0
                synchronized(gameGpuLock) {
                    if (gameGpuDetachPending) {
                        if (gameGpuAttached) {
                            NativeBridge.nativeGameplayGpuDetach(screen)
                            gameGpuAttached = false
                        }
                        gameGpuDetachPending = false
                        gameGpuLock.notifyAll()
                    } else if (
                        gate.shouldAttach(
                            surfaceAvailable = gameGpuWindowSurface != null &&
                                gameGpuSurfaceWidth > 0 && gameGpuSurfaceHeight > 0,
                            attached = gameGpuAttached,
                        )
                    ) {
                        attachTarget = gameGpuWindowSurface
                        attachWidth = gameGpuSurfaceWidth
                        attachHeight = gameGpuSurfaceHeight
                    }
                }
                if (attachTarget != null) {
                    val ok = NativeBridge.nativeGameplayGpuAttach(
                        screen,
                        attachTarget,
                        attachWidth,
                        attachHeight,
                        renderWidth,
                        renderHeight,
                        NativeWindow.currentAspectMode() == StageAspectMode.STRETCH,
                    )
                    synchronized(gameGpuLock) {
                        gameGpuAttached = ok
                        gameGpuAppliedWidth = attachWidth
                        gameGpuAppliedHeight = attachHeight
                    }
                    gate.onAttach(ok)
                    if (!ok) {
                        val reason = NativeBridge.nativeGameplayGpuLastError()
                        android.util.Log.w("TjaGpu", "GPU present unavailable, using the CPU layers: $reason")
                        runOnUiThread { fallBackToCpuGameplay() }
                        break
                    }
                    runOnUiThread {
                        if (gameGpuAttached) {
                            gameGpuActive = true
                            endingBitmapView.visibility = android.view.View.GONE
                            if (BuildConfig.DEBUG) android.util.Log.i(
                                "TjaGpu",
                                "attached surface=${attachWidth}x$attachHeight frame=${renderWidth}x$renderHeight",
                            )
                        }
                    }
                } else if (
                    gameGpuAttached &&
                    (gameGpuSurfaceWidth != gameGpuAppliedWidth || gameGpuSurfaceHeight != gameGpuAppliedHeight)
                ) {
                    gameGpuAppliedWidth = gameGpuSurfaceWidth
                    gameGpuAppliedHeight = gameGpuSurfaceHeight
                    NativeBridge.nativeGameplayGpuResize(screen, gameGpuAppliedWidth, gameGpuAppliedHeight)
                }
                if (!gameGpuAttached) {
                    Thread.sleep(2)
                    continue
                }
                val code = NativeBridge.nativeGameplayGpuRender(screen)
                if (code != 0) {
                    if (BuildConfig.DEBUG) android.util.Log.w("TjaGpu", "GPU render stopped code=$code")
                    break
                }
                if (resultShown) recordGpuPresentedFrame(System.nanoTime())
                if (resultGpuNeedsFront) {
                    // The retried GPU surface has a drawn frame now; the bitmap was in front until here.
                    resultGpuNeedsFront = false
                    runOnUiThread {
                        gameGpuSurface?.bringToFront()
                        touchDrum?.bringToFront()
                    }
                }
                if (resultShown && gameGpuResultMode && !resultLayerRaised) {
                    runOnUiThread { revealGpuResult() }
                }
            }
            synchronized(gameGpuLock) {
                gameGpuRunning = false
                gameGpuLock.notifyAll()
            }
        }
    }

    /** Stops the GPU present thread and releases its surface. */
internal fun NativeGameActivity.stopGameplayGpuLoop() {
        gameGpuRunning = false
        synchronized(gameGpuLock) { gameGpuLock.notifyAll() }
        val thread = gameGpuThread
        gameGpuThread = null
        if (thread != null && thread !== Thread.currentThread()) thread.join()
        if (gameGpuAttached) {
            gameGpuAttached = false
            NativeBridge.nativeGameplayGpuDetach(handle)
        }
        gameGpuActive = false
    }

    /** The GPU attach failed: keep the CPU layers for the rest of the screen. */
internal fun NativeGameActivity.fallBackToCpuGameplay() {
        val wasResult = gameGpuResultMode
        gameGpuResultMode = false
        gameGpuActive = false
        gameGpuSurface?.let { root.removeView(it) }
        gameGpuSurface = null
        endingBitmapView.visibility =
            if (endingShown && !resultShown && !gpuEndingEnabled) android.view.View.VISIBLE else android.view.View.GONE
        if (wasResult) {
            // The result GPU attach failed: draw the same result on the CPU raster.
            // If the GPU result had already been raised, the bitmap view was
            // retired behind it; bring it back or the fallback draws nowhere.
            resultLayerRaised = false
            staticForegroundBitmapView.visibility = android.view.View.VISIBLE
            staticForegroundBitmapView.bringToFront()
            switchToResultRasterResolution()
            return
        }
        allocateCpuLayerBitmaps()
        allocateCpuHudBitmaps()
        startRasterLoop()
        startBackgroundRasterLoop()
        if (hardwareSpriteMode || backgroundSpriteCollectionEnabled) startHardwareSpriteCollector()
        if (!hardwareSpriteMode) startLaneRasterLoop()
    }

    /** The display callback only signals work; Rust snapshot construction and
     * JNI array transfer run on this coalescing worker so input and View
     * traversal are never held behind per-frame gameplay collection. */
internal fun NativeGameActivity.startHardwareSpriteCollector() {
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
                        scanAdditivePresence(slot.commands, count)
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

internal fun NativeGameActivity.stopHardwareSpriteCollector() {
        hardwareSpriteCollectorActive = false
        synchronized(hardwareSpriteRequestLock) { hardwareSpriteRequestLock.notifyAll() }
        releasePendingHardwareSpriteFrame()
    }

internal fun NativeGameActivity.switchToCpuBackgroundFallback() {
        if (!backgroundSpriteCollectionEnabled) return
        backgroundSpriteCollectionEnabled = false
        gpuBackgroundMode = false
        gpuBackgroundModeRequested = false
        stopHardwareSpriteCollector()
        backgroundBitmapView.postInvalidateOnAnimation()
    }

internal fun NativeGameActivity.releasePendingHardwareSpriteFrame() {
        val frame = pendingHardwareSpriteFrame ?: return
        pendingHardwareSpriteFrame = null
        hardwareSpriteFrames?.release(frame)
    }

internal fun NativeGameActivity.recordSpriteCollectionCost(costNs: Long, count: Int) {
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

internal fun NativeGameActivity.recordDoFrameCost(costNs: Long) {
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

internal fun NativeGameActivity.fadeLoadingTransitionFrame() {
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

internal fun NativeGameActivity.releaseLoadingTransitionFrame(view: ImageView) {
        if (loadingTransitionView !== view) return
        loadingTransitionReleasePending = false
        loadingFinished = true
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

internal fun NativeGameActivity.restoreGameplayOverlayOrder() {
        // The physical-window drum stays above every stage raster and curtain.
        touchDrum?.invalidate()
        endingBitmapView.visibility =
            if (!gameGpuActive && endingShown && !resultShown && !gpuEndingEnabled) android.view.View.VISIBLE else android.view.View.GONE
        gpuNotesView.bringToFront()
        gpuAdditiveNotesView.bringToFront()
        touchDrum?.bringToFront()
        if (endingShown && gpuEndingEnabled && !resultShown) gpuNotesView.bringToFront()
        if (endingBitmapView.isVisible) endingBitmapView.bringToFront()
        pauseButton?.bringToFront()
        pauseChrome?.bringToFront()
        settingsChrome?.bringToFront()
        if (gameGpuActive) {
            // The single GPU surface stays below the drum and the controls.
            gameGpuSurface?.bringToFront()
            touchDrum?.bringToFront()
            pauseButton?.bringToFront()
            pauseChrome?.bringToFront()
            settingsChrome?.bringToFront()
        }
        updateJudgeCountDisplay()
        if (trainingEnabled) updateTrainingView()
    }
