package com.drawk.tjapocket.native

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Build
import com.drawk.tjapocket.BuildConfig
import java.io.File
import android.os.Process
import kotlin.concurrent.thread
import kotlin.math.roundToLong
import androidx.core.util.size

internal fun NativeGameActivity.audioTimeMsForRender(): Float {
        if (trainingEnabled) return NativeBridge.nativeNowMs(handle).toFloat()
        val playedFrames = audioHeadClock.samplePlayedFrames()
        if (playedFrames < 0L) return NativeBridge.nativeNowMs(handle).toFloat()
        val rate = audioRate.coerceAtLeast(1)
        return gameplayAudioTimeMs(playedFrames, rate, sessionLeadInMs, sessionNoteOffsetMs)
    }

internal fun NativeGameActivity.newGameplayAudioTrack(sampleRate: Int, minimumBufferBytes: Int): AudioTrack {
        val audioManager = getSystemService(AudioManager::class.java)
        val framesPerBurst = audioManager
            ?.getProperty(AudioManager.PROPERTY_OUTPUT_FRAMES_PER_BUFFER)
            ?.toIntOrNull()
            ?.takeIf { it > 0 }
        val outputSampleRate = audioManager
            ?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)
            ?.toIntOrNull()
        val minimumBufferFrames = minimumBufferBytes / NativeGameActivity.BYTES_PER_STEREO_FRAME
        audioWriteBlockFrames = gameplayAudioWriteFrames(framesPerBurst, NativeGameActivity.AUDIO_BLOCK_FRAMES)
        val requestedBufferFrames = gameplayAudioBufferFrames(
            framesPerBurst,
            minimumBufferFrames,
            audioWriteBlockFrames,
        )
        val builder = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(sampleRate)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build(),
            )
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(minimumBufferBytes)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            builder.setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
        }

        val track = builder.build()
        // Screen/audio capture can route USAGE_GAME to a normal mixer. Its
        // wake-up period is larger than the advertised FAST output burst.
        val sinkBufferFrames = gameplayAudioSinkBufferFrames(
            requestedBufferFrames, minimumBufferFrames,
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.O &&
                track.performanceMode == AudioTrack.PERFORMANCE_MODE_LOW_LATENCY,
        )
        val appliedBufferFrames = track.setBufferSizeInFrames(sinkBufferFrames)
        if (appliedBufferFrames < 0) {
            android.util.Log.w(
                "TjaAudioSink",
                "buffer resize failed requested=$requestedBufferFrames error=$appliedBufferFrames; " +
                    "keeping ${track.bufferSizeInFrames} frames",
            )
        }
        if (BuildConfig.DEBUG) {
            val performanceMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                track.performanceMode
            } else {
                0 // PERFORMANCE_MODE_NONE
            }
            android.util.Log.i(
                "TjaAudioSink",
                "sampleRate=$sampleRate outputSampleRate=${outputSampleRate ?: 0} " +
                    "burstFrames=${framesPerBurst ?: 0} " +
                    "requestedBufferFrames=$requestedBufferFrames " +
                    "bufferFrames=${track.bufferSizeInFrames} capacityFrames=${track.bufferCapacityInFrames} " +
                    "performanceMode=$performanceMode",
            )
        }
        return track
    }

internal fun NativeGameActivity.audioByteCount(): Int =
        intent.getStringExtra(NativeGameActivity.EXTRA_AUDIO)?.let { runCatching { File(it).length().toInt() }.getOrNull() }
            ?: 0

internal fun NativeGameActivity.startAudioAndRender() {
    if (isFinishing || isDestroyed) return
    if (gpuWarmupPending) return
    if (handle == 0L || playing || paused) {
        android.util.Log.i("TjaSlice", "startSkipped handle=$handle playing=$playing paused=$paused")
        return
    }
    if (!hasAudioFocus && !requestAudioFocus()) {
        android.util.Log.w("TjaSlice", "startSkipped audioFocus=false")
        return
    }
    synchronized(audioTrackLock) { playing = true }
    loadingFinished = true
    settingsChrome?.visibility = android.view.View.GONE
    requestHighRefresh(null)
    val rasterSize = viewportRenderResolution(
        configuredRenderWidth,
        configuredRenderHeight,
        root.width,
        root.height,
    )
    renderWidth = rasterSize.first
    renderHeight = rasterSize.second
    // The GPU surface draws the HUD and labels itself: the CPU bitmaps are
    // only made for the CPU path (or when a failed GPU attach falls back).
    if (!gamePresent.useGpu) allocateCpuHudBitmaps()
    if (BuildConfig.DEBUG) {
        android.util.Log.i(
            "TjaRefresh",
            "raster=${renderWidth}x$renderHeight logical=${resolutionX.toInt()}x${resolutionY.toInt()} " +
                "viewport=${root.width}x${root.height} surface=${surface.width}x${surface.height}"
        )
    }
    laneBitmapView.visibility = android.view.View.VISIBLE
    gpuLaneUnderlayView.visibility = android.view.View.VISIBLE
    gpuNotesView.visibility = android.view.View.VISIBLE
    additiveUnderlayPresent = false
    additiveNotesPresent = false
    updateAdditiveLayerVisibility()

    // The Rust mixer emits one source frame per output frame. Match the
    // AudioTrack stream rate to the decoded BGM instead of silently
    // playing 44.1 kHz songs at 48 kHz (which drifts the chart clock).
    val rate = if (audioRate != 0) audioRate else NativeBridge.nativeSampleRate(handle).coerceIn(8000, 192000)
    android.util.Log.i("TjaSlice", "audioBytes=${audioByteCount()} audioRate=$rate")
    val minBuf = if (audioMinBuffer != 0) audioMinBuffer else AudioTrack.getMinBufferSize(
        rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT
    ).coerceAtLeast(4096)
    audioRate = rate
    audioMinBuffer = minBuf
    var headBase = audioHeadBaseFrames
    val track = synchronized(audioTrackLock) {
        val current = audioTrack ?: newGameplayAudioTrack(rate, minBuf)
        audioTrack = current
        headBase = audioHeadBaseFrames
        audioHeadClock.replace(headBase) {
            current.playbackHeadPosition.toLong() and 0xFFFF_FFFFL
        }
        if (current.playState == AudioTrack.PLAYSTATE_PAUSED) {
            runCatching { current.play() }
        }
        current
    }

    // Write whole device bursts. A 192-frame write into Pixel's 240-frame
    // single-burst queue repeatedly starves the sink and slows all voices.
    val shortBuf = ShortArray(audioWriteBlockFrames * 2)
    val drumCommands = FloatArray(256)
    var framesWritten = 0L
    var activeTrack = track
    var audioTrackStarted = activeTrack.playState == AudioTrack.PLAYSTATE_PLAYING
    var lastAudioDiagNs = 0L
    audioPumpThread = thread(name = "tja-audio") {
        runCatching { Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO) }
        while (playing) {
            NativeBridge.nativeFill(handle, shortBuf)
            drumAudio?.dispatch(handle, false, drumCommands)
            var offset = 0
            while (offset < shortBuf.size && playing) {
                val n = activeTrack.write(shortBuf, offset, shortBuf.size - offset)
                if (n < 0) {
                    // Device sink failed: rebuild the track so the clock and
                    // mix keep flowing (frame continuity via headBase).
                    val recoveredHeadBase = headBase + framesWritten
                    framesWritten = 0
                    val previousTrack = activeTrack
                    val rebuilt = newGameplayAudioTrack(rate, minBuf)
                    val swapped = synchronized(audioTrackLock) {
                        if (!playing || audioTrack !== previousTrack) {
                            false
                        } else {
                            runCatching { previousTrack.stop() }
                            rebuilt.play()
                            audioTrack = rebuilt
                            activeTrack = rebuilt
                            audioTrackStarted = true
                            headBase = recoveredHeadBase
                            audioHeadBaseFrames = headBase
                            audioHeadClock.replace(headBase) {
                                rebuilt.playbackHeadPosition.toLong() and 0xFFFF_FFFFL
                            }
                            true
                        }
                    }
                    if (!swapped) {
                        runCatching { rebuilt.stop(); rebuilt.release() }
                        break
                    }
                    runCatching { previousTrack.release() }
                    continue
                }
                offset += n
            }
            if (!playing) break
            if (!audioTrackStarted) {
                synchronized(audioTrackLock) {
                    if (playing && audioTrack === activeTrack) {
                        runCatching { activeTrack.play() }
                        audioTrackStarted = activeTrack.playState == AudioTrack.PLAYSTATE_PLAYING
                    }
                }
            }
            framesWritten += (shortBuf.size / 2).toLong()
            val head = headBase + (activeTrack.playbackHeadPosition.toLong() and 0xFFFFFFFFL)
            NativeBridge.nativeReportPlayed(handle, head)
            drumAudio?.dispatch(handle, false, drumCommands)
            // The audio head is the authoritative gameplay clock. Do not
            // wait for a slow full-resolution raster pass to notice #END;
            // that would leave the chart finished while the result
            // transition and audio shutdown visibly lag behind it.
            requestResultIfEnded()
            val nowNs = System.nanoTime()
            if (BuildConfig.DEBUG && (lastAudioDiagNs == 0L || nowNs - lastAudioDiagNs >= 1_000_000_000L)) {
                val diag = LongArray(14)
                NativeBridge.nativeAudioDiag(handle, diag)
                val voiceDiag = IntArray(5)
                NativeBridge.nativeDiag(handle, voiceDiag)
                val rate = diag[0].coerceAtLeast(1L)
                val nowMs = Double.fromBits(diag[6])
                val chartEndMs = Double.fromBits(diag[7])
                val heardSongMs = gameplayAudioTimeMs(head, rate.toInt(), sessionLeadInMs, sessionNoteOffsetMs).toDouble()
                val streamDriftMs = nowMs - heardSongMs
                val expectedMixFrame = (diag[1] - (sessionLeadInMs * rate / 1000.0).roundToLong())
                    .coerceAtLeast(0L)
                    .coerceAtMost(diag[5])
                val mixFrameError = diag[4] - expectedMixFrame
                val underruns = activeTrack.underrunCount
                drumAudio?.logDiagnostics()
                if (resultShown) {
                    val nonzero = shortBuf.count { it.toInt() != 0 }
                    android.util.Log.i("TjaResultAudio", "written=$framesWritten played=$head nonzero=$nonzero/${shortBuf.size} underruns=$underruns")
                }
                android.util.Log.i(
                    "TjaAudioClock",
                    "rate=$rate written=${diag[1]} played=${diag[2]} buffered=${diag[3]} " +
                        "underruns=$underruns " +
                        "mix=${diag[4]}/${diag[5]} nowMs=${"%.3f".format(java.util.Locale.US, nowMs)} " +
                        "heardMs=${"%.3f".format(java.util.Locale.US, heardSongMs)} " +
                        "driftMs=${"%.3f".format(java.util.Locale.US, streamDriftMs)} " +
                    "mixFrameError=$mixFrameError chartEndMs=${"%.3f".format(java.util.Locale.US, chartEndMs)} " +
                        "seTriggers=${diag[8]} seLoaded=${diag[9]} seMixedFrames=${diag[10]} comboVoices=${voiceDiag[1]} " +
                        "inputs=${diag[11]} maxInputAgeMs=${Double.fromBits(diag[12])} dispatchLagMs=${Double.fromBits(diag[13])}"
                )
                lastAudioDiagNs = nowNs
            }
        }
    }

    // Gameplay uses a transparent retained foreground bitmap. Keep the
    // array lazy as a safe fallback for devices that reject a software
    // ARGB_8888 lock; the animated background is a separate full-screen
    // layer.
    val skinHealthy = NativeBridge.nativeSkinError(handle).isNullOrBlank()
    hardwareSpriteMode = hardwareSpriteModeEnabled(
        gpuNoteTexturesAvailable(),
        skinHealthy,
        // The live certification conditions are rasterized with the lane.
        // Keep that layer visible until the sprite renderer supports them.
        // Debug builds can force the sprite path to verify it on course 5.
        hardwareSpriteFallbackRequired ||
            (intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1) == 5 &&
                !(BuildConfig.DEBUG && intent.getBooleanExtra(NativeGameActivity.EXTRA_DEBUG_FORCE_HARDWARE_SPRITES, false))),
    )
    if (BuildConfig.DEBUG) {
        android.util.Log.i(
            "TjaSpritePath",
            "decision hardwareSpriteMode=$hardwareSpriteMode textures=${gpuNoteTexturesAvailable()} " +
                "skinHealthy=$skinHealthy fallback=$hardwareSpriteFallbackRequired",
        )
    }
    gpuEndingEnabled = gpuEndingEnabled && hardwareSpriteMode
    backgroundSpriteCollectionEnabled =
        hardwareBackgroundSpriteModeEnabled(gpuBackgroundTexturesAvailable(), skinHealthy)
    gpuBackgroundMode = false
    gpuBackgroundModeRequested = false
    gpuBackgroundModeKnown = false
    backgroundFallbackBitmap = null
    cachedBackgroundSpriteCount = 0
    laneBitmaps = if (hardwareSpriteMode) null else newLaneBitmapPool()
    // The GPU surface draws the whole composition: the CPU layer bitmaps
    // are only allocated for the CPU path (or when a failed GPU attach
    // falls back to it).
    if (!gamePresent.useGpu) allocateCpuLayerBitmaps()
    synchronized(frameLock) {
        displayedFrame = -1
        readyFrame = -1
        inFlightFrame = -1
        frameRenderCostNs.fill(0L)
    }
    synchronized(laneFrameLock) {
        laneDisplayedFrame = -1
        laneReadyFrame = -1
        laneInFlightFrame = -1
    }
    laneRasterRateGate.reset()
    backgroundRasterRateGate.reset()
    hardwareSpriteFailureLogged = false
    gpuNoteFrameDeltaCount = 0
    lastGpuNoteFrameNs = 0L
    lastContinuousGpuNoteFrameNs = 0L
    doFrameCostCount = 0
    spriteCollectCostCount = 0
    spriteCollectCount = 0L
    synchronized(backgroundFrameLock) {
        backgroundDisplayedFrame = -1
        backgroundReadyFrame = -1
        backgroundInFlightFrame = -1
    }
    backgroundBitmapView.clearBitmap()
    // Publish the CPU-rasterized background through the normal hardware
    // View. Android owns its vsync cadence, while the TextureView remains
    // available as a lifecycle fallback for devices that reject View
    // invalidation during a surface transition.
    backgroundBitmapView.visibility = android.view.View.VISIBLE
    backgroundTextureView.visibility = android.view.View.GONE
    staticForegroundBitmapView.clearBitmap()
    staticForegroundBitmapView.visibility = android.view.View.VISIBLE
    laneBitmapView.visibility = if (hardwareSpriteMode) android.view.View.GONE else android.view.View.VISIBLE
    frameDeltasUs.fill(0L)
    frameDeltaIdx = 0
    lastFrameNs = 0L
    backgroundPresentedDeltasUs.fill(0L)
    backgroundPresentedDeltaIdx = 0
    lastBackgroundPresentedNs = 0L
    laneRenderCostNs.fill(0L)
    laneRenderCostIdx = 0
    laneRasterDeltasUs.fill(0L)
    laneRasterDeltaIdx = 0
    lastLaneRasterNs = 0L
    if (gamePresent.useGpu) {
        // One GPU surface draws the whole composition, so the CPU layer
        // workers stay off and nothing is drawn twice. A failed attach
        // removes the surface and starts the CPU layers instead.
        gameGpuSurface?.visibility = android.view.View.VISIBLE
        // The CPU sprite views are not drawn while the GPU surface is
        // active: keeping them visible would hold their hardware layers
        // and bitmap textures for nothing.
        gpuNotesView.visibility = android.view.View.GONE
        gpuLaneUnderlayView.visibility = android.view.View.GONE
        gpuAdditiveNotesView.visibility = android.view.View.GONE
        gpuAdditiveUnderlayView.visibility = android.view.View.GONE
        startGameplayGpuLoop()
    } else {
        startRasterLoop()
        startBackgroundRasterLoop()
        if (hardwareSpriteMode || backgroundSpriteCollectionEnabled) startHardwareSpriteCollector()
        if (!hardwareSpriteMode) startLaneRasterLoop()
    }
    startRenderLoop()
    updateJudgeCountDisplay()
    if (trainingEnabled) updateTrainingView()
}
