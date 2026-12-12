package com.drawk.tjapocket.native

import android.os.Build
import android.os.SystemClock
import android.view.MotionEvent
import com.drawk.tjapocket.BuildConfig

internal fun NativeGameActivity.requestLaneFrameForInput() {
        if (!playing || resultShown) return
        if (gameGpuActive) return
        if (hardwareSpriteMode || backgroundSpriteCollectionEnabled) {
            synchronized(hardwareSpriteRequestLock) {
                hardwareSpriteRequest++
                hardwareSpriteRequestLock.notifyAll()
            }
        }
        if (laneRasterActive) {
            synchronized(laneFrameLock) {
                laneFrameRequest++
                laneFrameLock.notifyAll()
            }
            laneBitmapView.postInvalidateOnAnimation()
        }
        updateAdditiveLayerVisibility()
        gpuLaneUnderlayView.postInvalidateOnAnimation()
        gpuAdditiveUnderlayView.postInvalidateOnAnimation()
        gpuNotesView.postInvalidateOnAnimation()
        gpuAdditiveNotesView.postInvalidateOnAnimation()
    }

internal fun NativeGameActivity.tapAtAudioHead(
        kind: Int,
        eventTimeMs: Long,
        eventTimeNanos: Long? = null,
    ) {
        if (handle!=0L && trainingEnabled && trainingView?.handleDrum(kind)==true) return
        if (handle == 0L || !canSubmitGameplayInput(playing, paused, resultShown, loadingTransitionView != null)) return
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
            NativeBridge.nativeTapAtKind(handle, kind, eventTimeMs)
            drumAudio?.dispatch(handle, true, uiDrumCommands)
            requestLaneFrameForInput()
            return
        }
        val sampledAtNanos = sampleStartNanos + (sampleEndNanos - sampleStartNanos) / 2
        if (BuildConfig.DEBUG && (inputDebugCount < 12 || spriteDiagnosticsEnabled)) {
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
        NativeBridge.nativeTapAtKindWithAudioHead(
            handle,
            kind,
            eventTimestampNanos,
            sampledAtNanos,
            playedFrames,
        )
        drumAudio?.dispatch(handle, true, uiDrumCommands)
        requestLaneFrameForInput()
    }

internal fun NativeGameActivity.logicalPoint(viewX: Float, viewY: Float): Pair<Float, Float>? =
        gameLogicalPoint(viewX, viewY, root.width, root.height, resolutionX, resolutionY)

internal fun NativeGameActivity.handleBack() {
        if (handle == 0L) {
            NativeWindow.finishWithoutTransition(this)
        } else if (resultShown) {
            returnFromResult()
        } else if (paused) {
            if (pauseBackResumes(pauseOverlay != null)) resumePlayback()
        } else {
            pausePlayback()
        }
    }
