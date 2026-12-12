package com.drawk.tjapocket.native

import com.drawk.tjapocket.BuildConfig
import androidx.core.util.size

    /** Debug-only wire readings; never reads user chart/audio content. */
internal fun NativeGameActivity.logJudgeBarGeometry(commands: FloatArray, count: Int) {
        if (!BuildConfig.DEBUG || !spriteDiagnosticsEnabled) return
        var judge = -1
        var bar = -1
        val limit = minOf(count, commands.size / noteSpriteStride)
        for (index in 0 until limit) {
            val base = index * noteSpriteStride
            if (judge < 0 && commands[base] == 0f && commands[base + 3] == 0f && commands[base + 4] == 0f) judge = base
            if (bar < 0 && commands[base] == 29f) bar = base
        }
        if (judge < 0) return
        android.util.Log.i("TjaJudgeBarGeometry",
            "raster=${renderWidth}x${renderHeight} t=${commands[judge + 11]} " +
                "judgeX=${commands[judge + 1]} judgeY=${commands[judge + 2]} " +
                "judgeW=${commands[judge + 7]} judgeH=${commands[judge + 8]} " +
                "judgeVx=${commands[judge + 12]} judgeVy=${commands[judge + 13]} " +
                if (bar >= 0) "barX=${commands[bar + 1]} barY=${commands[bar + 2]} barVx=${commands[bar + 12]} barVy=${commands[bar + 13]}"
                else "bar=none")
    }

internal fun NativeGameActivity.recordRenderCost(renderNs: Long, setPixelsNs: Long, canvasNs: Long) {
        if (!BuildConfig.DEBUG) return
        val index = renderCostIdx and 127
        renderCostNs[index] = renderNs
        setPixelsCostNs[index] = setPixelsNs
        canvasCostNs[index] = canvasNs
        renderCostIdx++
        if (renderCostIdx % 128 != 0) return
        fun percentile(values: LongArray, fraction: Double): Long {
            val sorted = values.clone()
            sorted.sort()
            return sorted[(sorted.lastIndex * fraction).toInt()]
        }
        val renderP95 = percentile(renderCostNs, 0.95) / 1_000_000.0
        val setPixelsP95 = percentile(setPixelsCostNs, 0.95) / 1_000_000.0
        val canvasP95 = percentile(canvasCostNs, 0.95) / 1_000_000.0
        val total = LongArray(128) { renderCostNs[it] + setPixelsCostNs[it] + canvasCostNs[it] }
        val totalP95 = percentile(total, 0.95) / 1_000_000.0
        val totalMax = total.maxOrNull()?.div(1_000_000.0) ?: 0.0
        android.util.Log.i(
            "TjaFrameCost",
            "window=128 renderP95=${"%.3f".format(java.util.Locale.US, renderP95)} " +
                "setPixelsP95=${"%.3f".format(java.util.Locale.US, setPixelsP95)} " +
                "canvasP95=${"%.3f".format(java.util.Locale.US, canvasP95)} " +
                "totalP95=${"%.3f".format(java.util.Locale.US, totalP95)} " +
                "totalMax=${"%.3f".format(java.util.Locale.US, totalMax)}"
        )
    }

internal fun NativeGameActivity.recordFrameDelta(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastFrameNs = frameTimeNanos
            return
        }
        if (lastFrameNs != 0L) {
            frameDeltasUs[frameDeltaIdx and 127] = (frameTimeNanos - lastFrameNs) / 1_000
            frameDeltaIdx++
            if (frameDeltaIdx % 128 == 0) {
                val sorted = frameDeltasUs.clone().apply { sort() }
                val meanUs = frameDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val minUs = sorted.first()
                val maxUs = sorted.last()
                val pacing = framePacingOutliers(frameDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaFrameRate",
                    "window=128 requestedHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
                        "meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us minUs=$minUs maxUs=$maxUs " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastFrameNs = frameTimeNanos
    }

internal fun NativeGameActivity.recordPresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastPresentedNs = frameTimeNanos
            return
        }
        if (lastPresentedNs != 0L) {
            presentedDeltasUs[presentedDeltaIdx and 127] =
                (frameTimeNanos - lastPresentedNs) / 1_000
            presentedDeltaIdx++
            if (presentedDeltaIdx % 128 == 0) {
                val sorted = presentedDeltasUs.clone().apply { sort() }
                val meanUs = presentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(presentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaPresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastPresentedNs = frameTimeNanos
    }

    /** The GPU surface's actual present cadence: one delta per completed
     * `render_gpu` call, so it shows what the visible result really reaches
     * even when the CPU bitmap view behind it is retired. */
internal fun NativeGameActivity.recordGpuPresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastGpuPresentedNs = frameTimeNanos
            return
        }
        if (lastGpuPresentedNs != 0L) {
            gpuPresentedDeltasUs[gpuPresentedDeltaIdx and 127] =
                (frameTimeNanos - lastGpuPresentedNs) / 1_000
            gpuPresentedDeltaIdx++
            if (gpuPresentedDeltaIdx % 128 == 0) {
                val sorted = gpuPresentedDeltasUs.clone().apply { sort() }
                val meanUs = gpuPresentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(gpuPresentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaGpuPresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastGpuPresentedNs = frameTimeNanos
    }

internal fun NativeGameActivity.recordLanePresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastLanePresentedNs = frameTimeNanos
            return
        }
        if (lastLanePresentedNs != 0L) {
            lanePresentedDeltasUs[lanePresentedDeltaIdx and 127] =
                (frameTimeNanos - lastLanePresentedNs) / 1_000
            lanePresentedDeltaIdx++
            if (lanePresentedDeltaIdx % 128 == 0) {
                val sorted = lanePresentedDeltasUs.clone().apply { sort() }
                val meanUs = lanePresentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(lanePresentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaLanePresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastLanePresentedNs = frameTimeNanos
    }

internal fun NativeGameActivity.recordLaneRenderCost(costNs: Long) {
        if (!BuildConfig.DEBUG) return
        laneRenderCostNs[laneRenderCostIdx and 127] = costNs
        laneRenderCostIdx++
        if (laneRenderCostIdx % 128 != 0) return
        val sorted = laneRenderCostNs.clone().apply { sort() }
        val p95 = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        val max = sorted.last() / 1_000_000.0
        android.util.Log.i(
            "TjaLaneCost",
            "window=128 p95Ms=${"%.3f".format(java.util.Locale.US, p95)} " +
                "maxMs=${"%.3f".format(java.util.Locale.US, max)}"
        )
    }

internal fun NativeGameActivity.recordLaneStageCosts(stageTimesNs: LongArray, totalNs: Long) {
        if (!BuildConfig.DEBUG) return
        val sample = laneStageSampleCount and 127
        val sessionStagesNs = stageTimesNs[0] + stageTimesNs[1] + stageTimesNs[2] +
            stageTimesNs[3] + stageTimesNs[4] + stageTimesNs[5] + stageTimesNs[6]
        val frameClearAndOtherNs = (stageTimesNs[9] - sessionStagesNs).coerceAtLeast(0L)
        val accountedNs = sessionStagesNs + stageTimesNs[7] + stageTimesNs[8] +
            frameClearAndOtherNs + stageTimesNs[10] + stageTimesNs[11] + stageTimesNs[12]
        laneStageSamplesNs[0][sample] = stageTimesNs[0]
        laneStageSamplesNs[1][sample] = stageTimesNs[1]
        laneStageSamplesNs[2][sample] = stageTimesNs[2]
        laneStageSamplesNs[3][sample] = stageTimesNs[3]
        laneStageSamplesNs[4][sample] = stageTimesNs[4]
        laneStageSamplesNs[5][sample] = stageTimesNs[5]
        laneStageSamplesNs[6][sample] = stageTimesNs[6]
        laneStageSamplesNs[7][sample] = stageTimesNs[7]
        laneStageSamplesNs[8][sample] = stageTimesNs[8]
        laneStageSamplesNs[9][sample] = frameClearAndOtherNs
        laneStageSamplesNs[10][sample] = stageTimesNs[10]
        laneStageSamplesNs[11][sample] = stageTimesNs[11]
        laneStageSamplesNs[12][sample] = stageTimesNs[12]
        laneStageSamplesNs[13][sample] = (totalNs - accountedNs).coerceAtLeast(0L)
        laneStageSampleCount++
        if (laneStageSampleCount % 128 != 0) return
        val p95 = DoubleArray(laneStageSamplesNs.size)
        for (index in laneStageSamplesNs.indices) {
            val sorted = laneStageSamplesNs[index].clone().apply { sort() }
            p95[index] = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        }
        android.util.Log.i(
            "TjaLaneCostParts",
            "window=128 snapshotP95Ms=${"%.3f".format(java.util.Locale.US, p95[0])} " +
                "backgroundBarsP95Ms=${"%.3f".format(java.util.Locale.US, p95[1])} " +
                "notesSenotesP95Ms=${"%.3f".format(java.util.Locale.US, p95[2])} " +
                "gaugeTaikoP95Ms=${"%.3f".format(java.util.Locale.US, p95[3])} " +
                "hitEffectsP95Ms=${"%.3f".format(java.util.Locale.US, p95[4])} " +
                "flyingNotesP95Ms=${"%.3f".format(java.util.Locale.US, p95[5])} " +
                "scoreJudgeP95Ms=${"%.3f".format(java.util.Locale.US, p95[6])} " +
                "bitmapInfoP95Ms=${"%.3f".format(java.util.Locale.US, p95[7])} " +
                "bitmapLockP95Ms=${"%.3f".format(java.util.Locale.US, p95[8])} " +
                "frameClearOtherP95Ms=${"%.3f".format(java.util.Locale.US, p95[9])} " +
                "pixelConvertP95Ms=${"%.3f".format(java.util.Locale.US, p95[10])} " +
                "bitmapUnlockP95Ms=${"%.3f".format(java.util.Locale.US, p95[11])} " +
                "spriteCopyP95Ms=${"%.3f".format(java.util.Locale.US, p95[12])} " +
                "remainingP95Ms=${"%.3f".format(java.util.Locale.US, p95[13])}"
        )
    }

internal fun NativeGameActivity.recordGpuNoteDrawCost(costNs: Long) {
        if (!BuildConfig.DEBUG) return
        gpuNoteDrawCostNs[gpuNoteDrawCostCount and 127] = costNs
        gpuNoteDrawCostCount++
        if (gpuNoteDrawCostCount % 128 != 0) return
        val sorted = gpuNoteDrawCostNs.clone().apply { sort() }
        val p95 = sorted[(sorted.lastIndex * 0.95).toInt()] / 1_000_000.0
        val max = sorted.last() / 1_000_000.0
        android.util.Log.i(
            "TjaGpuNoteCost",
            "window=128 p95Ms=${"%.3f".format(java.util.Locale.US, p95)} " +
                "maxMs=${"%.3f".format(java.util.Locale.US, max)}"
        )
    }

internal fun NativeGameActivity.recordGpuNoteFrame(frameTimeNanos: Long) {
        lastContinuousGpuNoteFrameNs = frameTimeNanos
        if (!BuildConfig.DEBUG) {
            lastGpuNoteFrameNs = frameTimeNanos
            return
        }
        if (lastGpuNoteFrameNs != 0L) {
            gpuNoteFrameDeltasUs[gpuNoteFrameDeltaCount and 127] =
                (frameTimeNanos - lastGpuNoteFrameNs) / 1_000L
            gpuNoteFrameDeltaCount++
            if (gpuNoteFrameDeltaCount % 128 == 0) {
                val sorted = gpuNoteFrameDeltasUs.clone().apply { sort() }
                val meanUs = gpuNoteFrameDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(gpuNoteFrameDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaGpuNoteRate",
                    "phase=${if (endingShown) "ending" else "gameplay"} window=128 displayHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
                        "meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "missedVsyncs=${pacing.missedVsyncs} measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastGpuNoteFrameNs = frameTimeNanos
    }

    /** Measures fresh software lane frames, not View invalidations that may
     * simply repaint an older bitmap while the raster worker is behind. */
internal fun NativeGameActivity.recordLaneRasterOutput(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastLaneRasterNs = frameTimeNanos
            return
        }
        if (lastLaneRasterNs != 0L) {
            laneRasterDeltasUs[laneRasterDeltaIdx and 127] =
                (frameTimeNanos - lastLaneRasterNs) / 1_000
            laneRasterDeltaIdx++
            if (laneRasterDeltaIdx % 128 == 0) {
                val sorted = laneRasterDeltasUs.clone().apply { sort() }
                val meanUs = laneRasterDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(laneRasterDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaLaneRasterRate",
                    "window=128 displayHz=${"%.2f".format(java.util.Locale.US, requestedRefreshRate)} " +
                        "targetHz=${"%.2f".format(java.util.Locale.US, laneRasterRateGate.targetRate(requestedRefreshRate))} " +
                        "meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastLaneRasterNs = frameTimeNanos
    }

internal fun NativeGameActivity.recordBackgroundPresentedFrame(frameTimeNanos: Long) {
        if (!BuildConfig.DEBUG) {
            lastBackgroundPresentedNs = frameTimeNanos
            return
        }
        if (lastBackgroundPresentedNs != 0L) {
            backgroundPresentedDeltasUs[backgroundPresentedDeltaIdx and 127] =
                (frameTimeNanos - lastBackgroundPresentedNs) / 1_000
            backgroundPresentedDeltaIdx++
            if (backgroundPresentedDeltaIdx % 128 == 0) {
                val sorted = backgroundPresentedDeltasUs.clone().apply { sort() }
                val meanUs = backgroundPresentedDeltasUs.average()
                val p50Us = sorted[sorted.lastIndex / 2]
                val p95Us = sorted[(sorted.lastIndex * 0.95).toInt()]
                val pacing = framePacingOutliers(backgroundPresentedDeltasUs, p50Us)
                val hz = if (meanUs > 0.0) 1_000_000.0 / meanUs else 0.0
                android.util.Log.i(
                    "TjaBackgroundPresentedRate",
                    "window=128 meanUs=${"%.2f".format(java.util.Locale.US, meanUs)} " +
                        "p50Us=$p50Us p95Us=$p95Us " +
                        "jankFrames=${pacing.jankFrames}/128 missedVsyncs=${pacing.missedVsyncs} " +
                        "measuredHz=${"%.2f".format(java.util.Locale.US, hz)}"
                )
            }
        }
        lastBackgroundPresentedNs = frameTimeNanos
    }

    /** One line per presented frame: which scene and which clock it draws with. */
internal fun NativeGameActivity.logSceneClock() {
        if (handle == 0L) return
        val clocks = DoubleArray(2)
        NativeBridge.nativeSceneClock(handle, clocks)
        val scene = if (resultShown) "result" else "game"
        val sceneMs = if (resultShown && debugFreezeSceneMs >= 0.0) debugFreezeSceneMs else clocks[if (resultShown) 1 else 0]
        android.util.Log.i(
            "TjaScene",
            "scene=$scene sceneMs=${"%.3f".format(java.util.Locale.US, sceneMs)} " +
                "chartMs=${"%.3f".format(java.util.Locale.US, clocks[0])} " +
                "frozen=${debugFreezeSceneMs >= 0.0}",
        )
    }

    /** Debug builds: pin the result presentation clock for deterministic captures. */
internal fun NativeGameActivity.applyDebugSceneClock(gameHandle: Long) {
        if (!BuildConfig.DEBUG) return
        if (debugFreezeSceneMs >= 0.0) {
            NativeBridge.nativeSetDebugSceneMs(gameHandle, debugFreezeSceneMs)
            android.util.Log.i("TjaScene", "clock=result sceneMs=$debugFreezeSceneMs")
        }
        debugResultPage?.let { page ->
            NativeBridge.nativeSetDebugResultPage(gameHandle, page)
            android.util.Log.i("TjaScene", "clock=result page=$page")
        }
    }
