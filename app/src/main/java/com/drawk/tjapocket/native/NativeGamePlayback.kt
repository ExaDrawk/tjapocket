package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.view.ViewGroup
import android.widget.ImageView
import com.drawk.tjapocket.BuildConfig
import kotlin.concurrent.thread
import kotlin.math.roundToInt
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withTranslation

internal fun NativeGameActivity.stopEverything() {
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
        laneBitmapView.visibility = android.view.View.GONE
        backgroundBitmapView.visibility = android.view.View.GONE
        backgroundTextureView.visibility = android.view.View.GONE
        staticForegroundBitmapView.visibility = android.view.View.GONE
        pauseButton?.visibility = android.view.View.GONE
        stopRenderLoop()
        stopGameplayGpuLoop()
        abandonAudioFocus()
        releasePausedScene()
        pauseOverlay?.let { (it.parent as? ViewGroup)?.removeView(it) }
        pauseOverlay = null
    }

internal fun NativeGameActivity.releasePausedScene() {
        resumeCoverPending=false;resumeCoverCommitPending=false
        pausedSceneView?.let { view ->
            (view.parent as? ViewGroup)?.removeView(view)
            (view.drawable as? android.graphics.drawable.BitmapDrawable)?.bitmap?.recycle()
        }
        pausedSceneView = null
    }
internal fun NativeGameActivity.pausePlayback() {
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
        stopGameplayGpuLoop()
        NativeBridge.nativeResetInputTimeline(handle)
        releasePausedScene()
        val frozen = createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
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
            val dan = intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1) == 5
            val overlay = PauseOverlayView(this, dan, ::resumePlayback, ::retryFromSongLoading, { NativeWindow.finishWithoutTransition(this) })
            pauseOverlay = overlay
            stageHost.addWindowOverlay(overlay)
            settingsChrome?.bringToFront()
        }
    }

internal fun NativeGameActivity.resumePlayback() {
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

internal fun NativeGameActivity.requestHighRefresh(holder: android.view.SurfaceHolder? = null) {
        val request = NativeWindow.requestHighRefresh(window, holder?.surface, "game") ?: return
        requestedRefreshRate = request.requestedHz
        backgroundSurface?.let {
            if (Build.VERSION.SDK_INT >= 30 && it.isValid) applyRefreshRate(it)
        }
    }

    @Suppress("DEPRECATION")
internal fun NativeGameActivity.activeDisplay(): android.view.Display? =
        if (Build.VERSION.SDK_INT >= 30) {
            window.decorView.display
                ?: getSystemService(android.hardware.display.DisplayManager::class.java)
                    ?.getDisplay(android.view.Display.DEFAULT_DISPLAY)
        } else {
            windowManager.defaultDisplay
        }

internal fun NativeGameActivity.applyRefreshRate(target: android.view.Surface?) {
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
