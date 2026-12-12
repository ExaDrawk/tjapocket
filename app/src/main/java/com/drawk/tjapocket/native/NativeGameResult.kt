package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.os.SystemClock
import android.view.SurfaceView
import android.view.ViewGroup
import android.widget.ImageView
import com.drawk.tjapocket.BuildConfig
import java.io.File
import kotlin.concurrent.thread
import androidx.core.graphics.createBitmap
import androidx.core.content.edit
import androidx.core.util.size

internal fun NativeGameActivity.showResult() {
        if (BuildConfig.DEBUG && !resultShown) android.util.Log.i("TjaStage", "stage=result uptimeMs=${SystemClock.uptimeMillis()}")
        if (resultShown || resultTransitionPending) return
        resultTransitionPending = true
        beginResultTransition()
    }

    /** CActImplClearAnimation has faded fully to black at this boundary.
     *  Commit that black frame before saving or allocating the result buffers. */
internal fun NativeGameActivity.beginResultTransition() {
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

internal fun NativeGameActivity.prepareResultStage() {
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
        val luaResult = startLuaResultIfReady()
        backgroundRasterActive = false
        backgroundWorkerEpoch.invalidate()
        synchronized(backgroundFrameLock) { backgroundFrameLock.notifyAll() }
        stopHardwareSpriteCollector()
        if (luaResult) {
            // The Lua result activity owns the screen: its LuaPresentGate alone decides GPU or bitmap,
            // and the Rust result below is shown at once with no cover waiting for a GPU commit.
            revealCpuResultAfterGpuTimeout()
        } else if (!startResultGpu()) {
            stopGameplayGpuLoop()
            gameGpuSurface?.visibility = android.view.View.GONE
        }
        // The result uses the foreground raster worker; the gameplay lane is
        // hidden and must not keep consuming a full-refresh CPU budget.
        laneRasterActive = false
        laneWorkerEpoch.invalidate()
        synchronized(laneFrameLock) { laneFrameLock.notifyAll() }
        pauseButton?.visibility = android.view.View.GONE
        touchDrum?.apply {
            visibility = android.view.View.VISIBLE
            // The result shows only the rim; gameplay and selection keep the fill.
            outlineOnly = true
            invalidate()
        }
        // The GPU surface draws the result at the gameplay composition size;
        // the CPU raster is only prepared when it is the presenter.
        if (!gameGpuResultMode) switchToResultRasterResolution()
        // The drum is the result's only touch surface: a full-window click view would take every touch from it
        // (TouchDrumView yields to clickable parts), so the result adds none. Real buttons above it still win.
        val danResultScreen = intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1) == 5
        touchDrum?.describeOperation(NativeLanguage.text(this, if (danResultScreen) {
            "段位結果。面で進む、縁でページ切替"
        } else {
            "結果。面で演出を省略、もう一度面で選曲へ"
        }))
        touchDrum?.bringToFront()
        resultTransitionCover?.bringToFront()
    }

    /** Raises the opaque result frame above the gameplay overlays once it is
     *  committed, then retires the now-covered gameplay layers. */
internal fun NativeGameActivity.revealDrawnResult() {
        if (resultLayerRaised) return
        // The GPU result is the intended presenter: while it is active the CPU
        // bitmap must stay behind the cover instead of winning the race and
        // leaving the slow CPU raster on top. The GPU timeout calls
        // revealCpuResultAfterGpuTimeout directly when the surface never comes.
        if (gameGpuResultMode) return
        resultLayerRaised = true
        // Reorder and retire gameplay while the opaque cover is still present.
        // Commit that composition before removing the cover.
        staticForegroundBitmapView.bringToFront()
        laneBitmapView.visibility = android.view.View.GONE
        gpuLaneUnderlayView.visibility = android.view.View.GONE
        gpuAdditiveUnderlayView.visibility = android.view.View.GONE
        gpuNotesView.visibility = android.view.View.GONE
        gpuAdditiveNotesView.visibility = android.view.View.GONE
        backgroundBitmapView.visibility = android.view.View.GONE
        backgroundTextureView.visibility = android.view.View.GONE
        endingBitmapView.visibility = android.view.View.GONE
        resultTransitionCover?.bringToFront()
        NativeWindow.afterFrameCommit(staticForegroundBitmapView) {
            if (isDestroyed || isFinishing) return@afterFrameCommit
            NativeBridge.nativeHoldResultPresentation(handle, false)
            resultTransitionCover?.let { root.removeView(it) }
            resultTransitionCover = null
            settingsChrome?.visibility = android.view.View.VISIBLE
            if (BuildConfig.DEBUG) android.util.Log.i("TjaResult", "result layer raised after first frame commit")
        }
    }

    /**
     * Presents the result on the single GPU surface. The same `render_gpu` used
     * by gameplay draws the result composition, so no second renderer or surface
     * is needed. Returns false when the surface is not ready, and the caller
     * keeps the CPU result raster.
     */
internal fun NativeGameActivity.startResultGpu(): Boolean {
        if (BuildConfig.DEBUG) android.util.Log.i(
            "TjaGpu",
            "startResultGpu useGpu=${resultPresent.useGpu} failed=${resultPresent.failed} " +
                "surface=${gameGpuSurface != null} window=${gameGpuWindowSurface != null} " +
                "size=${gameGpuSurfaceWidth}x$gameGpuSurfaceHeight handle=$handle training=$trainingEnabled",
        )
        if (handle == 0L || trainingEnabled) return false
        if (!resultPresent.useGpu || resultPresent.failed) return false
        resultGpuAwaitingSurface = false
        ensureGameGpuSurface()
        gameGpuResultMode = true
        gameGpuSurface?.visibility = android.view.View.VISIBLE
        // The CPU result keeps drawing: the GPU surface is prepared behind it and only comes to the front
        // after its first drawn frame (no cover waiting for a GPU commit).
        startGameplayGpuLoop()
        // A surface that never arrives must not leave the result black: after
        // three seconds without an attached GPU present, go back to the raster.
        root.postDelayed({
            if (gameGpuResultMode && !gameGpuAttached && resultShown && !isFinishing && !isDestroyed) {
                android.util.Log.w("TjaGpu", "result GPU surface did not attach; using the CPU result raster")
                gameGpuResultMode = false
                // Not a permanent fallback: the surface may arrive a moment later, and the result keeps the
                // CPU raster until it does. The surface callback retries then (no wait on the first frame).
                resultGpuAwaitingSurface = true
                stopGameplayGpuLoop()
                switchToResultRasterResolution()
                // The size may be unchanged, in which case the switch returns without restarting the worker:
                // the CPU result must keep drawing now that the GPU surface is gone.
                rasterActive = true
                rasterWorkerEpoch.invalidate()
                synchronized(frameLock) { frameLock.notifyAll() }
                if (rasterThread?.isAlive != true) startRasterLoop()
                revealCpuResultAfterGpuTimeout()
            }
        }, 3000)
        if (BuildConfig.DEBUG) android.util.Log.i("TjaGpu", "result present on the GPU surface")
        return true
    }

    /** Creates the single GPU surface on first use (gameplay GPU or the result). */
internal fun NativeGameActivity.ensureGameGpuSurface(): SurfaceView {
        gameGpuSurface?.let { return it }
        val view = SurfaceView(this).also { surface ->
            surface.holder.addCallback(GameGpuSurfaceCallback())
            root.addView(surface, android.widget.FrameLayout.LayoutParams(-1, -1))
            surface.bringToFront()
        }
        gameGpuSurface = view
        touchDrum?.bringToFront()
        return view
    }

    /**
     * The GPU result missed its 3 s window: the CPU result is the presenter now, so it is shown at once
     * and the cover leaves as soon as its own frame is committed. The GPU reveal only listens to the
     * GPU surface, which is exactly the one that stopped committing (that is what held the cover).
     */
internal fun NativeGameActivity.revealCpuResultAfterGpuTimeout() {
        staticForegroundBitmapView.bringToFront()
        NativeBridge.nativeHoldResultPresentation(handle, false)
        // No frame-commit gate: the bitmap already holds the last result frame, and waiting for a commit from a
        // view that the GPU path had stopped could leave the cover (and the empty GPU surface) in front.
        resultTransitionCover?.let { root.removeView(it) }
        resultTransitionCover = null
        settingsChrome?.visibility = android.view.View.VISIBLE
        if (BuildConfig.DEBUG) android.util.Log.i("TjaGpu", "result CPU raster revealed after the GPU timeout")
    }

    /** Raises the GPU result surface once its first frame is committed. */
internal fun NativeGameActivity.revealGpuResult() {        if (resultLayerRaised || isDestroyed || isFinishing) return
        resultLayerRaised = true
        laneBitmapView.visibility = android.view.View.GONE
        gpuLaneUnderlayView.visibility = android.view.View.GONE
        gpuAdditiveUnderlayView.visibility = android.view.View.GONE
        gpuNotesView.visibility = android.view.View.GONE
        gpuAdditiveNotesView.visibility = android.view.View.GONE
        backgroundBitmapView.visibility = android.view.View.GONE
        backgroundTextureView.visibility = android.view.View.GONE
        endingBitmapView.visibility = android.view.View.GONE
        staticForegroundBitmapView.visibility = android.view.View.GONE
        releaseEndingResources()
        restoreGameplayOverlayOrder()
        resultTransitionCover?.bringToFront()
        val surface = gameGpuSurface ?: return
        NativeWindow.afterFrameCommit(surface) {
            if (isDestroyed || isFinishing) return@afterFrameCommit
            NativeBridge.nativeHoldResultPresentation(handle, false)
            resultTransitionCover?.let { root.removeView(it) }
            resultTransitionCover = null
            settingsChrome?.visibility = android.view.View.VISIBLE
            if (BuildConfig.DEBUG) android.util.Log.i("TjaGpu", "result GPU layer raised after first frame commit")
        }
    }

    /** The ending is never shown again once the result is up: free its bitmaps
     *  and the GPU ending skin instead of holding them until onDestroy. */
internal fun NativeGameActivity.releaseEndingResources() {
        endingTextures.forEach { if (!it.bitmap.isRecycled) recycleSkinBitmap(it.bitmap) }
        endingTextures = emptyArray()
        gpuEndingEnabled = false
        runCatching { NativeBridge.nativeReleaseEndingGpu() }
    }

internal fun NativeGameActivity.logNativeResult(result: LongArray) {
        android.util.Log.i("TjaSlice",
            "result score=${result[0]} perfect=${result[1]} good=${result[2]} bad=${result[3]} roll=${result[4]} " +
                "combo=${result[7]} gauge=${java.lang.Double.longBitsToDouble(result[8])} " +
                "cleared=${result[9]} allPerfect=${result[13]}")
    }

    /** Persists the finished play into the select HUD's save file. */
internal fun NativeGameActivity.recordSaveData() {
        if (trainingEnabled) return
        val chartPath = intent.getStringExtra(NativeGameActivity.EXTRA_CHART) ?: return
        val autoPlay = intent.getBooleanExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false)
        // CStageResult.cs:711-716: the equipped character's play count, for every play that is not auto play (a built dan too,
        // since the C# block is not gated by RegisterPlay)
        if (!autoPlay) {
            runCatching {
                NativeBridge.nativeRecordCharacterPlay(
                    java.io.File(filesDir, "save/scores.dat").absolutePath,
                    ensureSkinExtracted(),
                )
            }
        }
        val course = intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1)
        if (course < 0) return
        // a built dan registers nothing (DBSaves.RegisterPlay, DBSaves.cs:458-459)
        if (!recordsChart(chartPath)) return
        val result = LongArray(21)
        NativeBridge.nativeResult(handle, result)
        if (BuildConfig.DEBUG) logNativeResult(result)
        // `DBSaves.RegisterPlay`: the dan record (best score, per-exam amounts
        // and the dan grade) is written before the result screen paints, so
        // its New best / best N / grade change match the PC.
        if (course == 5 && !autoPlay) recordDanBest(chartPath, course, result[19].toInt())
        val cleared = result[9] != 0L
        runCatching {
            val medals = NativeBridge.nativeRecordGameResult(
                java.io.File(filesDir, "save/scores.dat").absolutePath,
                chartPath,
                course,
                intent.getIntExtra(NativeGameActivity.EXTRA_COURSE_LEVEL, -1),
                result[0],
                result[1],
                result[2],
                result[3],
                result[5],
                cleared,
                autoPlay,
                result[20],
            )
            if (BuildConfig.DEBUG) {
                android.util.Log.i("TjaGame", "recorded result medals=$medals")
            }
        }
    }

internal fun NativeGameActivity.recordDanBest(chartPath: String, course: Int, status: Int) {
        // The full record (score, per-exam bests, dan grade) lives in the
        // native dan-best file; the legacy int only mirrors a play that
        // actually entered the save (a faster speed keeps no record).
        val json = runCatching { NativeBridge.nativeRecordDanBest(handle, chartPath) }.getOrNull()
            ?: return
        val record = runCatching { org.json.JSONObject(json) }.getOrNull() ?: return
        if (status >= 2 && record.optBoolean("saved")) {
            val prefs = getSharedPreferences("dan-best", android.content.Context.MODE_PRIVATE)
            val key = "$chartPath\u0000$course"
            if (status > prefs.getInt(key, 0)) prefs.edit { putInt(key, status) }
        }
        val dan = record.optString("dan")
        if (dan.isNotEmpty()) {
            // `tSetNameplateDan`: the new dan goes onto the player's nameplate.
            val values = NativePlayerPreferences.profile(this).toMutableList()
            values[1] = dan
            NativePlayerPreferences.saveProfile(this, values)
        }
    }

internal fun NativeGameActivity.switchToResultRasterResolution() {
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

internal fun NativeGameActivity.applyResultRasterResolution(size: Pair<Int, Int>) {
        renderWidth = size.first
        renderHeight = size.second
        frameBitmaps = Array(6) {
            createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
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

    /**
     * The result is drawn by the skin's Lua `results_dan` / `results_regular` (NativeLuaResultActivity) when the skin
     * has it beside its System folder (the same rule as the dan list, [DanSelectBackend.luaReady]). The activity
     * covers the Rust result; when it leaves, the game returns to select ([onActivityResult]). Otherwise the Rust
     * result stays.
     */
/**
 * Opens the Lua result once behind the ending so its shared-process load and asset decode
 * finish there instead of behind the result's black cover (C# hides the same work inside the
 * result fade-in's black hold). The screen is discarded; the real open at the result reuses
 * the loaded process and caches.
 */
internal fun NativeGameActivity.preloadLuaResultIfReady() {
    if (trainingEnabled || handle == 0L) return
    val skin = intent.getStringExtra(NativeGameActivity.EXTRA_SKIN) ?: return
    if (!DanSelectBackend.luaReady(skin)) return
    val gameHandle = handle
    val course = intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1)
    val autoPlay = intent.getBooleanExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false)
    thread(name = "TjaLuaResultPreload") {
        val snapshot = NativeBridge.nativeLuaResultSnapshot(gameHandle, course, autoPlay)
        if (snapshot == 0L) return@thread
        val startedMs = SystemClock.uptimeMillis()
        val ok = NativeBridge.nativeLuaResultPreload(skin, "ja", autoPlay, snapshot)
        if (BuildConfig.DEBUG) {
            android.util.Log.i("TjaResult", "preload ok=$ok ms=${SystemClock.uptimeMillis() - startedMs}")
        }
    }
}

internal fun NativeGameActivity.startLuaResultIfReady(): Boolean {
        if (trainingEnabled || handle == 0L) return false
        val skin = intent.getStringExtra(NativeGameActivity.EXTRA_SKIN) ?: return false
        if (!DanSelectBackend.luaReady(skin)) return false
        val snapshot = NativeBridge.nativeLuaResultSnapshot(
            handle,
            intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1),
            intent.getBooleanExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false),
        )
        if (snapshot == 0L) return false
        val next = android.content.Intent(this, NativeLuaResultActivity::class.java).apply {
            putExtra(NativeLuaResultActivity.EXTRA_SKIN, skin)
            putExtra(NativeLuaResultActivity.EXTRA_LANGUAGE, "ja")
            putExtra(NativeLuaResultActivity.EXTRA_AUTO_PLAY, intent.getBooleanExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false))
            putExtra(NativeLuaResultActivity.EXTRA_SNAPSHOT, snapshot)
        }
        NativeWindow.suppressActivityTransition(this)
        startActivityForResult(next, NativeGameActivity.REQUEST_LUA_RESULT)
        return true
    }

internal fun NativeGameActivity.returnFromResult() {
        if (resultExitPending || isFinishing || isDestroyed) return
        resultExitPending = true
        // C# order (OpenTaiko.cs:1030-1038): the outro cutscene plays after the results and before song select.
        val skin = intent.getStringExtra(NativeGameActivity.EXTRA_SKIN)
        val chart = intent.getStringExtra(NativeGameActivity.EXTRA_CHART)
        if (NativeLuaCutSceneActivity.available(skin, chart, outro = true)) {
            val gameContext: android.content.Context = this
            val outro = android.content.Intent(this, NativeLuaCutSceneActivity::class.java).apply {
                putExtra(NativeLuaCutSceneActivity.EXTRA_SKIN, skin)
                putExtra(NativeLuaCutSceneActivity.EXTRA_LANGUAGE, NativeLanguage.tag(gameContext))
                putExtra(NativeLuaCutSceneActivity.EXTRA_SAVE_DIR, java.io.File(filesDir, "save").absolutePath)
                putExtra(NativeLuaCutSceneActivity.EXTRA_CHART, chart)
                putExtra(NativeLuaCutSceneActivity.EXTRA_AUTO_PLAY, intent.getBooleanExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false))
                putExtra(NativeLuaCutSceneActivity.EXTRA_OUTRO, true)
            }
            NativeWindow.suppressActivityTransition(this)
            startActivityForResult(outro, NativeGameActivity.REQUEST_OUTRO)
            return
        }
        finishResultReturn()
    }

    /** The outro (if any) is over: the black fade to song select, then the game closes. */
internal fun NativeGameActivity.finishResultReturn() {
        if (isFinishing || isDestroyed) return
        val fade = OpenTaikoBlackFadeView(this, intent.getStringExtra(NativeGameActivity.EXTRA_SKIN), resolutionX)
        stageHost.addWindowOverlay(fade, below = touchDrum)
        fade.start(fadeIn = false) {
            ResultReturnFade.publish()
            NativeWindow.finishWithoutTransition(this)
        }
    }

    /**
     * [kind] is the drum area of a drum or DFJK stroke (0..3, or -1). On the dan result the rims (D, K)
     * swap the verdict and the details and the faces (F, J) skip, as OpenTaiko's results_dan does
     * (`swap()` on left/right, `skip()` on decide).
     */
internal fun NativeGameActivity.confirmResult(source: String, kind: Int) {
        if (resultExitPending || handle == 0L) return
        val rim = kind in 2..3
        // OpenTaiko results_regular: left/right (the rims) change nothing; only decide (the faces) acts.
        if (intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1) != 5 && rim) {
            if (BuildConfig.DEBUG) android.util.Log.i("TjaResultInput", "source=$source kind=$kind rim-no-op leave=false uptimeMs=${android.os.SystemClock.uptimeMillis()}")
            return
        }
        val leave = if (intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1) == 5) {
            NativeBridge.nativeResultAction(handle, if (rim) 1 else 0)
        } else {
            NativeBridge.nativeResultConfirm(handle)
        }
        if (BuildConfig.DEBUG) android.util.Log.i("TjaResultInput", "source=$source kind=$kind leave=$leave uptimeMs=${android.os.SystemClock.uptimeMillis()}")
        if (leave) returnFromResult()
    }
