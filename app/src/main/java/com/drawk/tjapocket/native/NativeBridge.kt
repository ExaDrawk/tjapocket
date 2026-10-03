package com.drawk.tjapocket.native

/** JNI surface of the Rust core (rust/tja-app). One gameplay session at a time. */
object NativeBridge {
    init {
        System.loadLibrary("tja_app")
    }

    external fun nativeCreateSession(
        chart: ByteArray,
        layoutIni: String,
        bgm: ByteArray,
        don: ByteArray,
        kat: ByteArray,
        skinDir: String,
        autoPlay: Boolean,
        leadInMs: Double,
        courseIndex: Int
    ): Long

    /** Mixes the next buffer of stereo i16 frames; returns frames produced. */
    external fun nativeFill(handle: Long, out: ShortArray): Int

    /** Playback head from the platform audio output, in frames since start. */
    external fun nativeReportPlayed(handle: Long, playedFrames: Long)

    /** Player hit at the current playhead; returns judge ordinal or -1. */
    external fun nativeTap(handle: Long, don: Boolean): Int

    /** Player hit with MotionEvent.eventTime on the shared monotonic clock. */
    external fun nativeTapAt(handle: Long, don: Boolean, eventTimeMs: Long): Int

    /** 0=DonLeft, 1=DonRight, 2=KaLeft, 3=KaRight. */
    external fun nativeTapAtKind(handle: Long, kindCode: Int, eventTimeMs: Long): Int

    /** Map an OS event against the AudioTrack playback head sampled alongside it. */
    external fun nativeTapAtKindWithAudioHead(
        handle: Long,
        kindCode: Int,
        eventTimeNanos: Long,
        sampledAtNanos: Long,
        playedFrames: Long,
    ): Int

    /** Re-anchor OS input timestamps after a lifecycle pause/resume. */
    external fun nativeResetInputTimeline(handle: Long)

    external fun nativeNowMs(handle: Long): Double
    /** Debug probe from the same snapshot/commands as CPU and GPU judge/bar rendering. */
    external fun nativeJudgeBarGeometry(handle: Long, out: FloatArray, width: Int, height: Int): Int

    /** Sample rate of the decoded BGM/PCM stream used by nativeFill. */
    external fun nativeSampleRate(handle: Long): Int

    /** Number of floats in one GameplaySpriteDraw across the JNI boundary. */
    external fun nativeNoteSpriteFloatCount(): Int

    /** Relative skin paths referenced by the active gameplay background scripts. */
    external fun nativeBackgroundSpritePaths(handle: Long): Array<String>?

    /** Collect the latest gameplay sprites without touching or rasterizing the lane bitmap. */
    external fun nativeWriteHardwareSprites(
        handle: Long,
        sprites: FloatArray,
        logicalWidth: Int,
        logicalHeight: Int,
        includeBackgroundSprites: Boolean,
    ): Int

    /** Renders the CPU-only lane/bar underlay after HUD and notes move to Canvas. */
    external fun nativeRenderLaneHardwareBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        timingNs: LongArray,
        width: Int,
        height: Int,
        logicalWidth: Int,
        logicalHeight: Int,
        originY: Int,
    ): Boolean

    /** Runtime audio-clock evidence: clock counters plus hit-SE diagnostics. */
    external fun nativeAudioDiag(handle: Long, out: LongArray)

    /** Renders one ARGB8888 frame into [pixels] (width*height entries). */
    external fun nativeRender(handle: Long, pixels: IntArray, width: Int, height: Int)

    /** Renders one ARGB_8888 frame directly into the bitmap's native pixels. */
    external fun nativeRenderBitmap(handle: Long, bitmap: android.graphics.Bitmap, width: Int, height: Int): Boolean

    /** Renders the retained gameplay foreground into a transparent bitmap. */
    external fun nativeRenderStaticBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
    ): Boolean

    /** Renders the moving gameplay background into a logical viewport. */
    external fun nativeRenderBackgroundBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
        logicalWidth: Int,
        logicalHeight: Int,
        originY: Int,
    ): Boolean

    /** Renders only the moving gameplay lane into a transparent ARGB_8888 bitmap. */
    external fun nativeRenderLaneOverlayBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
        logicalWidth: Int,
        logicalHeight: Int,
        originY: Int,
    ): Boolean

    /** Draw the non-note lane to the bitmap and return regular Notes.png cells for hardware Canvas. */
    external fun nativeRenderLaneOverlayBitmapWithNoteSprites(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        noteSprites: FloatArray,
        stageTimesNs: LongArray,
        width: Int,
        height: Int,
        logicalWidth: Int,
        logicalHeight: Int,
        originY: Int,
    ): Int

    external fun nativeDiag(handle: Long, out: IntArray)

    /** Final PlayResult packed into 20 longs (gauge as bits, flags as 0/1). */
    external fun nativeResult(handle: Long, out: LongArray)

    external fun nativeEndSeen(handle: Long): Boolean
    external fun nativeEnding(handle: Long): Boolean
    external fun nativeResultConfirm(handle: Long): Boolean

    external fun nativeSkinError(handle: Long): String?

    /** OpenTaiko-recognized chart effects with no implementation in this runtime. */
    external fun nativeUnsupportedCommands(handle: Long): String?

    external fun nativeDestroy(handle: Long)

    // ---- song select session ----

    external fun nativeCreateSelect(skinDir: String, entries: String): Long
    external fun nativeCreateSelectFromRoot(skinDir: String, chartRoot: String): Long
    external fun nativeExtractSongZip(archivePath: String, destination: String): Int
    external fun nativeSelectRender(handle: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double)
    /** Rasterizes directly into a mutable ARGB_8888 bitmap, avoiding two full-frame pixel copies. */
    external fun nativeSelectRenderBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
        nowMs: Double,
    ): Boolean
    external fun nativeSelectMove(handle: Long, delta: Int)
    external fun nativeSelectCursor(handle: Long): Int
    external fun nativeSelectDecide(handle: Long): String?
    external fun nativeSelectAudio(handle: Long): String?
    /** Newline/tab-separated summary of TJA files that the latest scan could not parse. */
    external fun nativeSelectScanIssues(): String?
    external fun nativeSelectDestroy(handle: Long)

    // ---- difficulty selection screen ----

    external fun nativeCreateDifficultyFromChart(
        skinDir: String,
        chartPath: String,
    ): Long

    external fun nativeDifficultyRender(
        handle: Long,
        pixels: IntArray,
        width: Int,
        height: Int,
        transitionElapsedMs: Double,
    )
    external fun nativeDifficultyRenderBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
        transitionElapsedMs: Double,
    ): Boolean
    external fun nativeDifficultyMove(handle: Long, delta: Int, transitionElapsedMs: Double)
    external fun nativeDifficultyDecide(handle: Long, transitionElapsedMs: Double): Int
    external fun nativeDifficultySetMenuLoopOffset(handle: Long, elapsedMs: Double)
    external fun nativeSelectMenuEpochMs(handle: Long): Double
    external fun nativeMenuResolution(handle: Long, difficulty: Boolean, out: IntArray): Boolean
    external fun nativeDifficultyAttachSelect(handle: Long, selectHandle: Long, epochMs: Double): Boolean
    external fun nativeDifficultyDestroy(handle: Long)

    /** `title\tsubtitle` of the chart loaded into the difficulty session. */
    external fun nativeDifficultySongMeta(handle: Long): String?

    /** Star level of `course` in the difficulty session (-1 when absent). */
    external fun nativeDifficultyCourseLevel(handle: Long, course: Int): Int

    /** Renders one OpenTaiko song-loading transition frame into the bitmap. */
    external fun nativeRenderSongLoadingBitmap(
        skinDir: String,
        title: String,
        subtitle: String,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
    ): Boolean

    /**
     * Renders the OpenTaiko CActFIFOStart FadeOut curtain for `counterMs`
     * (0..3580) into a transparent bitmap; nothing is drawn before 2580.
     */
    external fun nativeRenderFifoStartBitmap(
        skinDir: String,
        counterMs: Float,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
    ): Boolean

    /** Attaches the persistent save file to the song-select HUD. */
    external fun nativeSelectAttachSave(savePath: String): Boolean

    /** Debug: cached vs live save-store HUD state of the select session. */
    external fun nativeSelectHudDebug(): String?

    /** Records a finished play; returns the medals earned. */
    external fun nativeRecordGameResult(
        savePath: String,
        chartPath: String,
        course: Int,
        level: Int,
        score: Long,
        perfect: Long,
        good: Long,
        bad: Long,
        cleared: Boolean,
        autoPlay: Boolean,
    ): Long
}
