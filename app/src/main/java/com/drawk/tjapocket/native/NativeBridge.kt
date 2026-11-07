package com.drawk.tjapocket.native

/** JNI surface of the Rust core (rust/tja-app). One gameplay session at a time. */
object NativeBridge {
    external fun nativePlayerProfileDefaults(): Array<String>
    external fun nativeSetPlayerProfile(title: String, dan: String, name: String)
    external fun nativeSelectTextSearchFolder(handle: Long): Boolean
    external fun nativeSelectTextSearch(handle: Long, query: String, field: Int)
    external fun nativeSelectCancelSearch(handle: Long): Boolean
    external fun nativeMenuAudioOwner(): Long
    external fun nativeSelectSetPlayOptions(handle: Long, encoded: String)
    external fun nativeRunnerPath(handle: Long): String?
    external fun nativeSetSkinLocale(locale: String)
    external fun nativeLocalizedAssetPath(path: String): String
    external fun nativeFontNames(skinDir: String): Array<String>
    external fun nativeConfiguredFontPath(skinDir: String): String?
    init {
        System.loadLibrary("tja_app")
        nativeSetSkinLocale(java.util.Locale.getDefault().language)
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
        courseIndex: Int,
        playOptions: String,
        outputSampleRate: Int,
    ): Long

    /** Mixes the next buffer of stereo i16 frames; returns frames produced. */
    external fun nativeFill(handle: Long, out: ShortArray): Int

    external fun nativeStartDrumStream(handle: Long): Boolean
    external fun nativePlayDrum(kind: Int, gain: Float, requestedNanos: Long): Boolean
    external fun nativePauseDrumStream(paused: Boolean)
    external fun nativeStopDrumStream()
    external fun nativeDrumStreamDiag(out: LongArray)
    external fun nativeExternalDrums(handle: Long, enabled: Boolean)
    external fun nativeProcessDrums(handle: Long, immediate: Boolean, out: FloatArray): Int
    external fun nativeDrumFallback(handle: Long, kind: Int, gain: Float)

    /** Playback head from the platform audio output, in frames since start. */
    external fun nativeReportPlayed(handle: Long, playedFrames: Long)

    external fun nativeSongBaseBpm(handle: Long): Double

    /** Input phase completed through this vsync; queued taps precede the boundary. */
    external fun nativeInputDispatched(handle: Long, throughNanos: Long, sampledNanos: Long, playedFrames: Long)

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
    external fun nativeTrainingCommand(handle: Long, command: Int, value: Double)
    external fun nativeSongLibrary(root: String): String
    external fun nativeFolderBoxes(root: String): String
    external fun nativeHitSoundChoices(root: String): String
    external fun nativeTrainingState(handle: Long): String
    external fun nativeTrainingSkinConfig(directory: String): String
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
        backgroundOnly: Boolean,
        includeEndingSprites: Boolean = false,
    ): Int

    external fun nativeEndingSpritePaths(skinDir: String, course: Int): Array<String>?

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

    /** Warms the result scene's glyph caches while the loading screen shows,
     *  so the ending→result swap does not hitch on first-use rasterization. */
    external fun nativeBackgroundColor(handle: Long): Int
    external fun nativeRenderJudgeMeter(handle: Long, bitmap: android.graphics.Bitmap, width: Int, height: Int): Boolean

    external fun nativePrewarmResult(handle: Long, width: Int, height: Int)
    external fun nativeHoldResultPresentation(handle: Long, held: Boolean)

    /** Renders the retained gameplay foreground into a transparent bitmap. */
    external fun nativeRenderStaticBitmap(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        width: Int,
        height: Int,
        panelOnly: Boolean,
        taikoOnly: Boolean = false,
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
        actorsOnly: Boolean,
        charactersOnly: Boolean = false,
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

    /** Renders the software lane and returns the native stage timings for diagnostics. */
    external fun nativeRenderLaneOverlayBitmapWithTimings(
        handle: Long,
        bitmap: android.graphics.Bitmap,
        stageTimesNs: LongArray,
        width: Int,
        height: Int,
        logicalWidth: Int,
        logicalHeight: Int,
        originY: Int,
    ): Boolean

    /** Draw the lane and return dynamic overlay sprites for the hardware Canvas when requested. */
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
        separateDynamicOverlays: Boolean,
    ): Int

    external fun nativeDiag(handle: Long, out: IntArray)

    /** Final PlayResult packed into 20 longs (gauge as bits, flags as 0/1). */
    external fun nativeResult(handle: Long, out: LongArray)

    external fun nativeEndSeen(handle: Long): Boolean
    external fun nativeEnding(handle: Long): Boolean
    external fun nativeResultConfirm(handle: Long): Boolean

    external fun nativeCharacterRelativeDirectory(skinDir: String): String?
    external fun nativePuchiPath(skinDir: String): String?
    external fun nativeSkinError(handle: Long): String?

    /** OpenTaiko-recognized chart effects with no implementation in this runtime. */
    external fun nativeUnsupportedCommands(handle: Long): String?

    external fun nativeDestroy(handle: Long)

    // ---- song select session ----

    external fun nativeCreateSelect(skinDir: String, entries: String): Long
    external fun nativeCreateSelectFromRoot(skinDir: String, chartRoot: String): Long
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
    external fun nativeSelectDecideCourse(handle: Long): Int
    external fun nativeSelectAudio(handle: Long): String?
    external fun nativeSelectSetSearch(handle: Long, query: String)
    external fun nativeSelectSetFilter(handle: Long, filter: Int)
    external fun nativeSelectSetSort(handle: Long, sort: Int)
    external fun nativeSelectDetail(handle: Long): String?
    external fun nativeSelectViewSummary(handle: Long): String?
    /** Newline/tab-separated summary of TJA files that the latest scan could not parse. */
    external fun nativeSelectScanIssues(): String?
    external fun nativeSelectDestroy(handle: Long)

    /** Menu stage/events: select=0, difficulty=1, song decide=2, move/change/cancel/decide=3..6, box open/close=7..8. */
    external fun nativeMenuAudioEvent(selectHandle: Long, event: Int)
    external fun nativeMenuAudioFill(selectHandle: Long, pcm: ShortArray): Boolean
    /** stage,generation,preview frame/start/loops,bgm frame,voices,requested,settled,wait ms,asset mask,bgm enabled,filled frames,gain*1000. */
    external fun nativeMenuAudioDiag(selectHandle: Long, out: LongArray): Boolean

    // ---- difficulty selection screen ----

    external fun nativeResolvePlayOptions(encoded: String, autoPlay: Boolean): String
    external fun nativePlayOptionRows(skinDir: String, encoded: String): Array<String>
    external fun nativeMenuAudioSettings(selectHandle: Long, music: Float, effects: Float, voice: Boolean)
    external fun nativePlayerVolumes(handle: Long, music: Float, effects: Float, voice: Boolean)

    external fun nativeDifficultySetPlayOptions(handle: Long, encoded: String): Boolean
    /** Left/right rim, up/down keyboard, face, close, open = 0..6. */
    external fun nativeDifficultyPlayOptionsInput(handle: Long, command: Int, nowMs: Double): Boolean

    external fun nativeDifficultyBaseBpm(handle: Long): Double
    /** Active flag followed by semicolon and the source option indexes. */
    external fun nativeDifficultyPlayOptionsState(handle: Long, nowMs: Double): String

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
    external fun nativeDifficultyMove(handle: Long, delta: Int, transitionElapsedMs: Double): Boolean
    /** OpenTaiko selection: back/options actions, course 0..6, or -1 while unavailable. */
    const val DIFFICULTY_BACK = -2
    const val DIFFICULTY_OPTIONS = -3
    external fun nativeDifficultyDecide(handle: Long, transitionElapsedMs: Double): Int
    external fun nativeDifficultySetMenuLoopOffset(handle: Long, elapsedMs: Double)
    external fun nativeSelectMenuEpochMs(handle: Long): Double
    external fun nativeMenuResolution(handle: Long, difficulty: Boolean, out: IntArray): Boolean
    external fun nativeGameplayDisplaySettings(handle: Long, out: FloatArray): Boolean
    external fun nativeDifficultyAttachSelect(handle: Long, selectHandle: Long, epochMs: Double): Boolean
    external fun nativeDifficultyDestroy(handle: Long)

    /** `title\tsubtitle` of the chart loaded into the difficulty session. */
    external fun nativeDifficultySongMeta(handle: Long): String?

    /** Star level of `course` in the difficulty session (-1 when absent). */
    external fun nativeDifficultyCourseLevel(handle: Long, course: Int): Int
    external fun nativeDifficultySelectCourse(handle: Long, course: Int)

    /** Renders one OpenTaiko song-loading transition frame into the bitmap. */
    external fun nativeInvalidateSongLoading()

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

    external fun nativeFifoStartCommands(
        skinDir: String, counterMs: Float, width: Int, height: Int, output: FloatArray,
    ): Int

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
        mine: Long,
        cleared: Boolean,
        autoPlay: Boolean,
        rankCeiling: Long,
    ): Long
}
