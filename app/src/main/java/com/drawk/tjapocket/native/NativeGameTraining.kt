package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.os.SystemClock
import android.widget.ImageView
import java.io.File
import androidx.core.graphics.createBitmap

internal fun NativeGameActivity.updateJudgeCountDisplay() {
        if(handle==0L || !rootInitialized) return
        if(!debugCleanCapture && NativePlayerPreferences.judgeCountDisplay(this) && !resultShown && intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1) != 5) {
            if(judgeCountView==null) judgeCountView=NativeJudgeCountView(this,{handle},{renderWidth to renderHeight}).also {
                stageHost.addView(it,android.widget.FrameLayout.LayoutParams(-1,-1))
            }
            judgeCountView?.visibility=android.view.View.VISIBLE
            judgeCountView?.bringToFront()
        } else judgeCountView?.visibility=android.view.View.GONE
    }

internal fun NativeGameActivity.releaseResumeCoverWhenReady() {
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

internal fun NativeGameActivity.updateTrainingView() {
        if (!trainingEnabled || handle==0L || isDestroyed) return
        if (trainingView==null) {
            // 保存先が使えなければ練習の表示だけを作らず、演奏は続ける（失敗はログに残る）。
            val skinDir = NativeStorageGate.optional<String?>(null) { ensureSkinExtracted() }
            if (skinDir != null) trainingView=NativeTrainingView(this,skinDir,stageBounds={ trainingStageBounds.apply {set(root.left.toFloat(),root.top.toFloat(),root.right.toFloat(),root.bottom.toFloat())} },action=::trainingAction).also {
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
        val resume = pendingTrainingResumeMs
        if (resume != null && resume > 0.0 && trainingView?.isShown == true && !resultShown) {
            // Re-enter at the last training position. This is the exact paused
            // preview used by the progress bar, so playback starts from there.
            pendingTrainingResumeMs = null
            if (!paused) trainingAction(0, 0.0)
            trainingAction(16, resume.coerceAtMost(state.optDouble("end", resume)))
            return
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

internal fun NativeGameActivity.saveTrainingResume() {
        if (!trainingEnabled || handle==0L) return
        val chartPath = intent.getStringExtra(NativeGameActivity.EXTRA_CHART) ?: return
        val resumePending = pendingTrainingResumeMs != null
        runCatching {
            val state=org.json.JSONObject(NativeBridge.nativeTrainingState(handle))
            val course=state.optInt("course",-1)
            if(course !in 0..6) return
            val time=state.optDouble("time",Double.NaN)
            val end=state.optDouble("end",Double.NaN)
            if(!time.isFinite() || !end.isFinite()) return
            val chart=File(chartPath)
            if(state.optBoolean("ended") || time>=end-250.0 || (time<=0.0 && !resumePending)) {
                // The chart is over, or the player returned to the top.
                NativeTrainingMarkers.clearResume(applicationContext,chart,course)
            } else if(time>0.0) {
                NativeTrainingMarkers.saveResume(applicationContext,chart,course,time)
            }
        }.onFailure { error ->
            android.util.Log.e("TjaTraining","Cannot save training resume position",error)
        }
    }

internal fun NativeGameActivity.refreshTrainingScene() {
        trainingSceneDirty=true
        if(pausedSceneView==null) {
            val frozen=createBitmap(renderWidth,renderHeight,Bitmap.Config.ARGB_8888)
            pausedSceneView=ImageView(this).apply {
                scaleType=ImageView.ScaleType.FIT_XY; setImageBitmap(frozen)
                stageHost.addView(this,android.widget.FrameLayout.LayoutParams(-1,-1))
            }
        }
        // Reuse the paused raster, including throughout a drag; no bitmap/View churn.
        touchDrum?.bringToFront()
        updateTrainingView()
    }
