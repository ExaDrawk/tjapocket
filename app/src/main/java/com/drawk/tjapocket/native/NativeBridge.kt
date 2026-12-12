package com.drawk.tjapocket.native

/** JNI surface of the Rust core (rust/tja-app). One gameplay session at a time. */
object NativeBridge {
    external fun nativePlayerProfileDefaults(): Array<String>
    external fun nativeSetPlayerProfile(title: String, dan: String, name: String)
    external fun nativeInitializeDanBest(path: String, legacyJson: String)
    external fun nativeSetDanChart(handle: Long, chart: String)
    external fun nativeRecordDanBest(handle: Long, chart: String): String?
    external fun nativeSelectTextSearchFolder(handle: Long): Boolean
    external fun nativeSelectTextSearch(handle: Long, query: String, field: Int)
    external fun nativeSelectCancelSearch(handle: Long): Boolean
    external fun nativeMenuAudioOwner(): Long
    external fun nativeSelectSetPlayOptions(handle: Long, encoded: String)
    external fun nativeRunnerPath(handle: Long): String?
    external fun nativeSetSkinLocale(locale: String)
    external fun nativeLocalizedAssetPath(path: String): String
    /** kind: 0 = Explosion, 1 = Explosion_Big, 2 = FireWorks (resolved like OpenTaiko TextureLoader: pack, first pack, legacy). */
    external fun nativeHitEffectPath(skinDir: String, pack: Int, kind: Int): String?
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

    /**
     * Warms the shared skin cache with the gameplay skin while the song-loading curtain is up,
     * and decodes the song audio so the session create reuses it.
     * Best effort and asynchronous; returns false when a prefetch is already running.
     */
    external fun nativePrefetchGameSkin(skinDir: String, chartPath: String, audioPath: String, notesPack: Int, judgesPack: Int): Boolean

    /** Sets the decoded-pixel budget of the Rust skin texture cache (see SkinCachePolicy). */
    external fun nativeSetSkinCacheBudget(bytes: Long)

    /** Sets the byte budget of the GPU texture cache (see SkinCachePolicy). */
    external fun nativeSetGpuTextureBudget(bytes: Long)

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
    external fun nativeInputScheduleCount(handle: Long): Int
    external fun nativeInputSchedule(handle: Long, out: FloatArray): Int
    external fun nativeTapAtSongTime(handle: Long, kindCode: Int, songTimeMs: Long): Int
    external fun nativeDanExamInfo(handle: Long): String
    external fun nativeSetPreviousDanStatus(handle: Long, status: Int)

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

    /** Drops the GPU ending skin once the result is presented. */
    external fun nativeReleaseEndingGpu()

    /** Runtime audio-clock readings: clock counters plus hit-SE diagnostics. */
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

    /** Debug builds: hold the result clock at [sceneMs] (negative = live). */
    external fun nativeSetDebugSceneMs(handle: Long, sceneMs: Double)

    /** Debug builds: render exactly at [chartMs] (negative = the audio clock). */
    external fun nativeSetDebugChartMs(handle: Long, chartMs: Double)

    /** Debug builds: force the dan result page (1 = verdict, 2 = details). */
    external fun nativeSetDebugResultPage(handle: Long, page: Int)

    /** `[chart ms, result presentation ms]` for the per-frame scene log. */
    external fun nativeSceneClock(handle: Long, out: DoubleArray)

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
    /** Latest results_dan: 0 decide/advance, 1 left/right swap, 2 back. */
    external fun nativeResultAction(handle: Long, action: Int): Boolean
    external fun nativeDanResultModern(handle: Long): Boolean

    external fun nativeCharacterRelativeDirectory(skinDir: String): String?
    external fun nativePuchiPath(skinDir: String): String?
    external fun nativeSkinError(handle: Long): String?
    external fun nativeDanAudioError(handle: Long): String?
    external fun nativeDanAudioMissingCount(handle: Long): Int
    external fun nativeSessionError(): String?
    /** Why the last session could not start (debug log only; see jni_bridge.rs LAST_SESSION_REASON). */
    external fun nativeSessionReason(): String
    /** Verification logging to logcat from the Rust side; the app enables it only in debug builds. */
    external fun nativeSetDebugLog(enabled: Boolean)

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
    external fun nativeSelectDanChallengeButtons(handle: Long, out: FloatArray): Int
    external fun nativeSelectSetDanChallenge(handle: Long, choice: Int)
    /**
     * Debug builds: hold the dan stage clock at [sceneMs] (ms since entering the stage) and the
     * confirm scroll at [confirmMs] (ms since it opened). Negative values keep the live clock.
     */
    external fun nativeSelectSetDebugClock(handle: Long, sceneMs: Double, confirmMs: Double)
    /** The dan mode's board menu (Standard / Exit) is showing. */
    external fun nativeSelectDanMenuActive(handle: Long): Boolean
    /** Decides the board menu; 1 means Exit was chosen and the dan mode should close. */
    external fun nativeSelectDanMenuDecide(handle: Long): Int
    /** standard_dan.lua `_handle_cancel`: 1 means the dan mode should close (nothing behind). */
    external fun nativeSelectDanCancel(handle: Long): Int
    /** The confirm scroll takes input only once it has unrolled. */
    external fun nativeSelectDanConfirmReady(handle: Long): Boolean
    /** The dan stage's queued SHARED sound (nativeMenuAudioEvent code), -1 when none. */
    external fun nativeSelectDanTakeSound(handle: Long): Int
    /** The selected node as a restore key (`s:path\ncourse` / `b:path`), null when none. */
    external fun nativeSelectSelectedKey(handle: Long): String?
    /** Put the cursor back on a key saved by [nativeSelectSelectedKey]. */
    external fun nativeSelectSelectKey(handle: Long, key: String): Boolean
    /** Whether the dan stage is showing the list (saved with the Activity's instance state). */
    external fun nativeSelectDanListActive(handle: Long): Boolean
    /** `standard_dan.enter(CB, true)`: the list at the current cursor, with its bar entrance. */
    external fun nativeSelectDanEnterList(handle: Long): Boolean
    /** Returning from a played dan: Script.lua re-enters the list at the same cursor. */
    external fun nativeSelectDanReturnFromPlay(handle: Long): Boolean
    /** The player's layout ini (the dan speed notice's user_playback_rate). */
    external fun nativeSelectSetPlayLayout(handle: Long, layout: String)
    external fun nativeSelectSetSort(handle: Long, sort: Int)
    external fun nativeSelectDetail(handle: Long): String?
    external fun nativeSelectViewSummary(handle: Long): String?
    /** Newline/tab-separated summary of TJA files that the latest scan could not parse. */
    external fun nativeSelectScanIssues(): String?
    external fun nativeSelectDestroy(handle: Long)

    /** A hardware key went down or up, by SlimDX key name, for every Lua screen's INPUT. */
    external fun nativeLuaKey(name: String, down: Boolean)

    // ---- GPU present path of the Lua screens (NativeLuaScreenActivity, opt-in) ----

    /** Attaches the view's window surface to the screen; false when the GPU path cannot run. */
    external fun nativeLuaGpuAttach(handle: Long, surface: android.view.Surface, width: Int, height: Int): Boolean
    /** The reason the last [nativeLuaGpuAttach] failed. */
    external fun nativeLuaGpuLastError(): String
    external fun nativeLuaGpuResize(handle: Long, width: Int, height: Int)
    /** Draws and presents one frame: -1 unknown handle, 0 running, a positive exit code. */
    external fun nativeLuaGpuRender(handle: Long, nowMs: Double): Int
    external fun nativeLuaGpuDetach(handle: Long)

    // ---- GPU present path of the gameplay screen (NativeGameActivity, default on) ----

    /** Attaches the view's window surface to the session; the frame size is the CPU raster's composition size. */
    external fun nativeGameplayGpuAttach(
        handle: Long,
        surface: android.view.Surface,
        width: Int,
        height: Int,
        frameWidth: Int,
        frameHeight: Int,
        stretch: Boolean,
    ): Boolean
    /** The reason the last [nativeGameplayGpuAttach] failed. */
    external fun nativeGameplayGpuLastError(): String
    external fun nativeGameplayGpuResize(handle: Long, width: Int, height: Int)
    /** The composition size changed (the result raster resolution). */
    external fun nativeGameplayGpuFrameSize(handle: Long, width: Int, height: Int)
    /** Draws and presents one complete gameplay frame: -1 unknown handle, 0 running. */
    external fun nativeGameplayGpuRender(handle: Long): Int
    external fun nativeGameplayGpuDetach(handle: Long)

    // ---- dan list hosted by the Lua runtime (NativeLuaDanActivity) ----

    /** Loads the skin and activates `dan_select`; 0 means failure, see [nativeLuaDanLastError]. */
    external fun nativeLuaDanOpen(skinDir: String, songsRoot: String, language: String, autoPlay: Boolean): Long
    external fun nativeLuaDanLastError(): String
    /** Draws one frame into [pixels]: -1 unknown handle, 0 running, 1 play, 2 leave. */
    external fun nativeLuaDanRender(handle: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int
    /** A pad went down ([down] true) or up. Ids are the EPad values (Decide 6, Cancel 5, LeftChange 37, RightChange 38). */
    external fun nativeLuaDanPad(handle: Long, pad: Int, down: Boolean)
    external fun nativeLuaDanPlayPath(handle: Long): String
    external fun nativeLuaDanPlayAudio(handle: Long): String
    external fun nativeLuaDanNotices(handle: Long): String
    external fun nativeLuaDanDiag(handle: Long): String
    /** The frame profile since the previous call: per-frame averages of the step, blit and drawing sections. */
    external fun nativeLuaDanProfile(handle: Long): String
    /** The output clock, the output RMS and peak, and the play events since the previous call. */
    external fun nativeLuaDanAudioReport(handle: Long): String
    external fun nativeLuaDanDestroy(handle: Long)
    /** Fills [out] with the screen's mixed sounds: interleaved stereo, 48 kHz, 16-bit. */
    external fun nativeLuaDanAudioFill(handle: Long, out: ShortArray)

    // ---- intro and outro cutscenes hosted by the Lua runtime (NativeLuaCutSceneActivity, jni_lua_cutscene.rs) ----

    /** Whether the chart lists an intro (`outro` false) or an outro cutscene. Reads the chart only. */
    external fun nativeCutSceneHasCandidates(chart: String, outro: Boolean): Boolean

    /** Plans and opens the intro before the song loads; 0 means no cutscene, see [nativeCutSceneLastError]. */
    external fun nativeCutSceneIntro(
        skinDir: String,
        language: String,
        saveDir: String,
        chart: String,
        autoPlay: Boolean,
    ): Long

    /** Plans and opens the outro after the results, judged on the session's play; 0 means no cutscene. */
    external fun nativeCutSceneOutro(
        skinDir: String,
        language: String,
        saveDir: String,
        chart: String,
        autoPlay: Boolean,
    ): Long

    external fun nativeCutSceneLastError(): String

    external fun nativeCutSceneRender(handle: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int

    external fun nativeCutScenePad(handle: Long, pad: Int, down: Boolean)

    external fun nativeCutSceneAudioFill(handle: Long, out: ShortArray)

    external fun nativeCutSceneNotices(handle: Long): String

    external fun nativeCutSceneDestroy(handle: Long)

    // ---- song select hosted by the Lua runtime (NativeLuaSelectActivity) ----

    /** Loads the skin and activates `song_select_core`; 0 means failure, see [nativeLuaSelectLastError]. */
    external fun nativeLuaSelectOpen(
        skinDir: String,
        songsRoot: String,
        language: String,
        autoPlay: Boolean,
        ignoreUnlockables: Boolean,
        savePath: String,
    ): Long
    external fun nativeLuaSelectLastError(): String
    /** Draws one frame into [pixels]: -1 unknown handle, 0 running, 1 play, 2 cancel. */
    external fun nativeLuaSelectRender(handle: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int
    /** The play/result returned: reactivates the same select, keeping its Lua state (the cursor). */
    external fun nativeLuaSelectResume(handle: Long)
    /** A pad went down ([down] true) or up. Ids are the EPad values (Decide 6, Cancel 5, LeftChange 37, RightChange 38). */
    external fun nativeLuaSelectPad(handle: Long, pad: Int, down: Boolean)
    /** Opens a stage over the select (the tower select): whether the skin has that stage. */
    external fun nativeLuaSelectSwitchStage(handle: Long, stage: String, transition: String): Boolean
    external fun nativeLuaSelectPlayPath(handle: Long): String
    external fun nativeLuaSelectPlayAudio(handle: Long): String
    /** The course the select mounted for player 1 (0..4). */
    external fun nativeLuaSelectPlayCourse(handle: Long): Int
    external fun nativeLuaSelectNotices(handle: Long): String
    external fun nativeLuaSelectDiag(handle: Long): String
    external fun nativeLuaSelectProfile(handle: Long): String
    external fun nativeLuaSelectAudioReport(handle: Long): String
    external fun nativeLuaSelectDestroy(handle: Long)
    /** Fills [out] with the select's mixed sounds: interleaved stereo, 48 kHz, 16-bit. */
    external fun nativeLuaSelectAudioFill(handle: Long, out: ShortArray)
    /** The host save every Lua screen reads (the same for all of them): set it before any opens. */
    external fun nativeLuaSetSavePath(savePath: String)
    /** Loads the skin's Lua modules while the startup loading screen runs, so the first Lua screen reuses them. */
    external fun nativeLuaWarmUp(skinDir: String, songsRoot: String, language: String, savePath: String)

    // ---- result hosted by the Lua runtime (NativeLuaResultActivity) ----

    /** Takes a snapshot of the play that just ended for the result of [course]; 0 when there is no Lua result for it. */
    external fun nativeLuaResultSnapshot(handle: Long, course: Int, autoPlay: Boolean): Long
    /** Opens the result screen of [snapshot]; 0 means failure, see [nativeLuaResultLastError]. */
    external fun nativeLuaResultOpen(skinDir: String, language: String, autoPlay: Boolean, snapshot: Long): Long

    /** Warms the shared Lua runtime and the result's decoded assets for [snapshot] on a background thread, then
     *  discards the screen: the real open at the result then reuses the loaded process and texture cache instead
     *  of loading them behind the result's black cover. */
    external fun nativeLuaResultPreload(skinDir: String, language: String, autoPlay: Boolean, snapshot: Long): Boolean
    external fun nativeLuaResultLastError(): String
    /** Draws one frame into [pixels]: -1 unknown handle, 0 running, 1 left. */
    external fun nativeLuaResultRender(handle: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double): Int
    external fun nativeLuaResultPad(handle: Long, pad: Int, down: Boolean)
    /** Errors and notices the Lua side raised since the last call (a per-call cut-off is one). */
    external fun nativeLuaResultNotices(handle: Long): String
    external fun nativeLuaResultDestroy(handle: Long)
    /** Fills [out] with the result's mixed sounds: interleaved stereo, 48 kHz, 16-bit. */
    external fun nativeLuaResultAudioFill(handle: Long, out: ShortArray)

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
    external fun nativeApplyPlayerSettings(handle: Long, layout: String)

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
    /** Counts one play of the equipped character in the score totals (`.character_playcount_<folder>`). */
    external fun nativeRecordCharacterPlay(savePath: String, skinDir: String)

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
