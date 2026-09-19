package com.drawk.tjapocket.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.os.SystemClock
import android.util.Log
import com.drawk.tjapocket.BuildConfig
import android.view.Choreographer
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import com.drawk.tjapocket.audio.AudioEngine
import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.Judge
import com.drawk.tjapocket.core.NoteType
import com.drawk.tjapocket.core.PlayResult
import com.drawk.tjapocket.core.ReplayEvent
import com.drawk.tjapocket.core.ReplayTape
import com.drawk.tjapocket.core.ScrollMode
import com.drawk.tjapocket.core.TjaCourse
import com.drawk.tjapocket.core.TjaLyric
import com.drawk.tjapocket.core.TjaNote
import com.drawk.tjapocket.core.TjaSong
import com.drawk.tjapocket.core.clearGaugeThreshold
import com.drawk.tjapocket.data.Prefs
import com.drawk.tjapocket.data.ReplayRecords
import com.drawk.tjapocket.skin.OpenTaikoAsset
import com.drawk.tjapocket.skin.OpenTaikoSkin
import com.drawk.tjapocket.skin.OpenTaikoSkinConfig
import com.drawk.tjapocket.skin.SkinPoint
import com.drawk.tjapocket.skin.SkinRect
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.round
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Gameplay screen: dedicated SurfaceView renderer on a 1920x1080 virtual canvas.
 * Layout constants live here as the DEFAULT SKIN (single source; not scattered
 * through game logic — the engine knows nothing about pixels).
 */
@SuppressLint("ViewConstructor")
class GameView(
    context: Context,
    private val song: TjaSong,
    private val course: TjaCourse,
    private val prefs: Prefs,
    private val audio: AudioEngine,
    private val onFinish: (PlayResult) -> Unit,
    private val onFinish2: ((PlayResult) -> Unit)? = null,
    private val onExit: () -> Unit,
    private var practiceMode: Boolean = false,
    private val onPracticeModeChanged: () -> Unit = {},
    private val skin: OpenTaikoSkin? = null,
    private val replay: ReplayTape? = null,
    private val onReplayCaptured: (List<ReplayEvent>) -> Unit = {},
    private val course2: TjaCourse? = null
) : SurfaceView(context), SurfaceHolder.Callback, Choreographer.FrameCallback {

    // ------- virtual canvas -------
    companion object {
        const val VW = 1920f
        const val VH = 1080f
        const val JUDGE_X = 560f
        const val LANE_Y = 560f
        // OpenTaiko culls note drawing at the field's right edge (Resolution[0]);
        // notes appear at the screen edge, never inside the letterbox.
        const val SPAWN_X = 1920f
        const val PX_PER_BEAT = 180f
        const val NOTE_R = 56f
        const val NOTE_R_BIG = 74f
        // Original skin palette: ink, vermilion, cyan and lacquer-gold.
        val BG_TOP = UiTheme.Background
        val BG_BOTTOM = UiTheme.BackgroundRaised
        val DON_RED = UiTheme.Vermilion
        val DON_RED_D = UiTheme.VermilionDeep
        val KAT_BLUE = UiTheme.Cyan
        val KAT_BLUE_D = UiTheme.CyanDeep
        val ROLL_Y = UiTheme.Gold
        val BALLOON_PINK = UiTheme.Balloon
        val PERFECT_TXT = UiTheme.Gold
        val GOOD_TXT = UiTheme.Cyan
        val BAD_TXT = UiTheme.Bad
        val GAUGE_GREEN = UiTheme.Green
        val GOLD = UiTheme.Gold
    }

    private val engine = GameEngine(course, GameSettings(
        scrollSpeed = prefs.scrollSpeed,
        inputOffsetMs = prefs.inputOffsetMs.toDouble(),
        autoPlay = prefs.autoPlay,
        speed = prefs.playbackSpeed
    ))

    /** 2P: second player engine over the side-assigned or shared course. */
    private val engine2: GameEngine? = course2?.let {
        GameEngine(it, GameSettings(
            scrollSpeed = prefs.scrollSpeed,
            inputOffsetMs = prefs.inputOffsetMs.toDouble(),
            autoPlay = prefs.autoPlay,
            speed = prefs.playbackSpeed
        ))
    }

    /** The engine the drawing functions render; swapped for the P2 lane in 2P. */
    private var viewEngine: GameEngine = engine

    private val drumLayout: DrumLayout = DrumLayout.fromSkin(skin?.config, VW, VH)
    /** Per-player bottom drums in 2P: P1 left, P2 right. */
    private val drumLayoutP1: DrumLayout = drumLayout.copy(cx = VW * 0.25f)
    private val drumLayoutP2: DrumLayout = drumLayout.copy(cx = VW * 0.75f)

    // Draw-path snapshot of user settings: SharedPreferences reads are a
    // binder/file round-trip and the render loop would issue them per frame.
    private val scrollSpeedF = prefs.scrollSpeed
    private val playbackSpeedF = prefs.playbackSpeed
    private val autoPlayEnabled = prefs.autoPlay
    private val showJudgeCountsF = prefs.showJudgeCounts
    private val showTouchAreasF = prefs.showTouchAreas
    private val motionPref = prefs.drumMotion
    private val particlesPref = prefs.drumParticles
    /** Daijiro 3's per-note ド/カッ tap guides; a skin may turn them off. */
    private val noteLabelsF = skin?.config?.value("TjaPocket_NoteLabels", "1") != "0"

    /** User settings win over the skin config; empty pref = follow the skin/default. */
    private val effectiveMotion: String
        get() = when (motionPref) {
            "flash", "bounce", "none" -> motionPref
            else -> drumLayout.motion
        }
    private val effectiveParticleCount: Int
        get() = when (particlesPref) {
            "none" -> 0
            "few" -> 6
            "normal" -> 12
            else -> drumLayout.particleCount
        }

    private var running = false
    private var scale = 1f; private var offX = 0f; private var offY = 0f
    private var paused = false
    private var resultSent = false
    private var failureFxStartMs = -1L
    private val hitParticles = ArrayList<Particle>()
    private var lastParticleFrameMs = 0L
    private var replayIndex = 0
    private val recordedReplay = ArrayList<ReplayEvent>()
    private val recordsReplay: Boolean
        get() = replay == null && !practiceMode && !autoPlayEnabled

    // fx state
    private var judgeFx: Judge? = null
    private var judgeFxTime = -1e9
    private var observedJudgeTime = -1e9
    private var hitFxDon = -1e9
    private var hitFxKat = -1e9
    // OpenTaiko Mtaiko pads: left/right halves of the judge drum light up
    // independently (stパッド状態 0=Ka_L 1=Ka_R 2=Don_L 3=Don_R).
    private var hitFxDonL = -1e9
    private var hitFxDonR = -1e9
    private var hitFxKatL = -1e9
    private var hitFxKatR = -1e9
    private var comboScale = 1f
    private var lastCombo = 0
    private var seenBalloonPopCount = 0
    private var gogoVisualActive = false
    private var gogoVisualStartMs = 0.0

    // pause menu
    private var menuIdx = 0
    private val pauseButtons = listOf("もどる", "やりなおす", "演奏中止")
    private var pauseBtnRects = ArrayList<RectF>()

    // paints (reused, zero alloc per frame)
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    private val pStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        textAlign = Paint.Align.CENTER
    }
    private val pText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
        textAlign = Paint.Align.CENTER
    }
    private val rect = RectF()
    // Draw-path scratch objects and cached shaders; the view is UI-thread bound,
    // so reuse here keeps the frame loop allocation-free.
    private val bgPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private val scratchRectF = RectF()
    private var cachedBackgroundGradient: LinearGradient? = null
    private var drumGradientKey = 0L
    private var drumGradient: RadialGradient? = null
    private var bottomDrumGradientKey = 0L
    private var bottomDrumGradient: RadialGradient? = null

    /** Formats only when the value changed; the frame loop calls these every frame. */
    private class MemoString(private val format: (Int) -> String) {
        private var last = Int.MIN_VALUE
        private var text = format(Int.MIN_VALUE)
        fun of(value: Int): String {
            if (value != last) { last = value; text = format(value) }
            return text
        }
    }

    /** Caches fitText trimming per text/width/size so measureText stays off the frame loop. */
    private class MemoFit {
        private var lastValue = ""
        private var lastMax = Float.NaN
        private var lastSize = Float.NaN
        private var text = ""
        fun of(value: String, maxWidth: Float, size: Float, compute: () -> String): String {
            if (value != lastValue || maxWidth != lastMax || size != lastSize) {
                lastValue = value; lastMax = maxWidth; lastSize = size
                text = compute()
            }
            return text
        }
    }

    private val scoreMemo = MemoString { "%7d".format(it.coerceAtLeast(0)) }
    private val scoreFallbackMemo = MemoString { "%07d".format(it) }
    private val gaugeMemo = MemoString { it.toString() + "%" }
    private val comboTextMemo = MemoString { it.coerceAtLeast(1).toString() }
    private val comboRevMemo = MemoString { it.coerceAtLeast(1).toString().reversed() }
    private val judgeCountMemos = Array(4) { MemoString(Int::toString) }
    private val towerFloorMemo = MemoString { it.toString() + "F" }
    private val towerLivesMemo = MemoString { "×" + it.toString() }
    private val titleFitMemo = MemoFit()
    private val lyricFitMemo = MemoFit()
    private val scratchRect = Rect()

    private fun backgroundGradient(): LinearGradient {
        cachedBackgroundGradient?.let { return it }
        return LinearGradient(0f, 0f, 0f, VH, BG_TOP, BG_BOTTOM, Shader.TileMode.CLAMP)
            .also { cachedBackgroundGradient = it }
    }
    private val path = Path()

    private val skinResolution: SkinPoint = skin?.config?.resolution ?: SkinPoint(VW, VH)
    private val skinNotesSize: SkinPoint = skin?.config?.notesSize ?: SkinPoint(NOTE_R * 2f, NOTE_R * 2f)
    private val skinSENoteSize: SkinPoint = skin?.config?.point(
        "Game_SENote_Size", default = SkinPoint(136f, 30f)
    ) ?: SkinPoint(136f, 30f)
    private val skinSENoteOffsetX: Float = skin?.config?.decimal("Game_SENotes_Offset_X", -3f) ?: -3f
    private val skinSENoteOffsetY: Float = skin?.config?.decimal("Game_SENotes_Offset_Y", 197f) ?: 197f
    private val skinScrollField = skin?.config?.point("Game_ScrollField_X")?.let { x ->
        val y = skin.config.point("Game_ScrollField_Y")
        SkinPoint(x.x, y.x)
    } ?: SkinPoint(JUDGE_X, LANE_Y)
    private val skinLane = skin?.config?.point("Game_Lane_X")?.let { x ->
        val y = skin.config.point("Game_Lane_Y")
        SkinPoint(x.x, y.x)
    } ?: SkinPoint(JUDGE_X, LANE_Y)
    private val skinSubLane = skin?.config?.point("Game_Lane_Sub_X")?.let { x ->
        val y = skin.config.point("Game_Lane_Sub_Y")
        SkinPoint(x.x, y.x)
    } ?: skinLane
    private val skinJudge = skin?.config?.point("Game_Judge_X")?.let { x ->
        val y = skin.config.point("Game_Judge_Y")
        SkinPoint(x.x, y.x)
    } ?: skinScrollField
    private val skinTaiko = skin?.config?.point("Game_Taiko_X")?.let { x ->
        val y = skin.config.point("Game_Taiko_Y")
        SkinPoint(x.x, y.x)
    } ?: SkinPoint(300f, LANE_Y)

    private fun renderJudgeX(): Float = if (skin == null) JUDGE_X + judgeOffsetX else skinScrollField.x + judgeOffsetX
    private fun renderLaneY(): Float = if (skin == null) LANE_Y + judgeOffsetY else skinScrollField.y + judgeOffsetY

    private fun skinCoordinate(
        activeSkin: OpenTaikoSkin,
        xKey: String,
        yKey: String,
        default: SkinPoint
    ): SkinPoint = SkinPoint(
        activeSkin.config.decimal(xKey, default.x),
        activeSkin.config.decimal(yKey, default.y)
    )

    // input cooldown for roll ticks handled in engine
    private var lastTapMs = 0.0

    private var startTimeReal = 0L
    private var pausedAtReal = 0L
    private var pausedAccumulatedMs = 0L
    private var audioStartPending = false
    private var audioStartThread: Thread? = null
    private var judgeOffsetX = 0f
    private var judgeOffsetY = 0f
    private var frameScheduled = false

    init {
        holder.addCallback(this)
        setFocusable(true)
        setFocusableInTouchMode(true)
        updateContentDescription()
    }

    private fun updateContentDescription() {
        val mode = if (practiceMode) "練習モード（記録なし）。" else ""
        val replayMode = if (replay != null) "リプレイ。" else ""
        contentDescription = if (paused) {
            "${replayMode}${mode}ポーズ。選択中 ${pauseButtons.getOrElse(menuIdx) { pauseButtons.first() }}。上下で項目移動、決定で実行"
        } else {
            val towerLives = if (course.course.isTower) "残機 ${engine.towerLives}。" else ""
            "${replayMode}${mode}演奏画面。${towerLives}下部の太鼓の面がドン、そのほかは縁でカッ。端末の戻るでポーズ"
        }
    }

    fun startGame() {
        stopAudioStartThread()
        requestFocus()
        audio.pause()
        engine.start()
        // Decode every gameplay sprite before the first frame so a first-draw
        // decode never stalls the render loop mid-song.
        skin?.preloadGameplay()
        skin?.let { activeSkin ->
            listOfNotNull(
                drumLayout.image, drumLayout.faceImage,
                drumLayout.donFlashImage, drumLayout.kaFlashImage
            ).forEach { runCatching { activeSkin.bitmap(it) } }
        }
        paused = false
        updateContentDescription()
        resultSent = false
        failureFxStartMs = -1L
        replayIndex = 0
        recordedReplay.clear()
        judgeFx = null
        judgeFxTime = -1e9
        hitFxDon = -1e9; hitFxKat = -1e9
        hitFxDonL = -1e9; hitFxDonR = -1e9; hitFxKatL = -1e9; hitFxKatR = -1e9
        seenBalloonPopCount = 0
        gogoVisualActive = false
        gogoVisualStartMs = 0.0
        lastCombo = 0; comboScale = 1f
        startTimeReal = SystemClock.elapsedRealtime()
        pausedAtReal = 0L
        pausedAccumulatedMs = 0L
        audioStartPending = audioReady
        running = true
        if (audioReady) {
            val firstNote = course.notes.firstOrNull()?.timeMs ?: 0.0
            val delay = if (firstNote < 2500) 2200.0 else 200.0
            audioStartThread = Thread {
                try {
                    while (running && !resultSent) {
                        val logicalElapsed = logicalElapsedMs()
                        val remaining = delay - logicalElapsed
                        if (remaining > 0.0) {
                            Thread.sleep(min(remaining, 60.0).toLong().coerceAtLeast(1L))
                        } else if (!paused) {
                            audio.startSong(0.0)
                            audioStartPending = false
                            return@Thread
                        } else {
                            Thread.sleep(60L)
                        }
                    }
                } catch (_: InterruptedException) {
                    // restart/exit cancelled the pending start
                }
            }.also { it.start() }
        }
        scheduleFrame()
    }

    /** set by MainActivity before startGame */
    var audioReady = false

    // ---- clock: audio-anchored with lead-in ----
    private fun songTime(): Double {
        if (audio.isPlaying) return audio.songTime()
        if (paused && audioReady && !audioStartPending) return audio.songTime()
        // before audio starts, run a virtual clock from -leadin to 0
        val firstNote = course.notes.firstOrNull()?.timeMs ?: 0.0
        val delay = if (firstNote < 2500) 2200.0 else 200.0
        val virtual = logicalElapsedMs() - delay
        return virtual
    }

    private fun logicalElapsedMs(): Double {
        if (startTimeReal == 0L) return 0.0
        val now = SystemClock.elapsedRealtime()
        val pausedNow = if (paused && pausedAtReal > 0L) now - pausedAtReal else 0L
        return (now - startTimeReal - pausedAccumulatedMs - pausedNow).toDouble()
    }

    private fun stopAudioStartThread() {
        audioStartThread?.interrupt()
        audioStartThread = null
    }

    private fun scheduleFrame() {
        if (running && !frameScheduled) {
            frameScheduled = true
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    // ---- frame pacing instrumentation (debug builds) ----
    private val frameDeltasMs = LongArray(128)
    private var frameDeltaIdx = 0
    private var lastFrameNs = 0L

    private fun recordFrameDelta(frameTimeNanos: Long) {
        if (lastFrameNs != 0L) {
            frameDeltasMs[frameDeltaIdx and 127] = (frameTimeNanos - lastFrameNs) / 1_000_000L
            frameDeltaIdx++
            if (frameDeltaIdx % 128 == 0 && BuildConfig.DEBUG) {
                val sb = StringBuilder(640).append("frame-ms:")
                for (i in 0 until 128) sb.append(' ').append(frameDeltasMs[i])
                Log.d("TjaFrame", sb.toString())
            }
        }
        lastFrameNs = frameTimeNanos
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        scheduleFrame()
    }
    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        scale = min(width / skinResolution.x, height / skinResolution.y)
        offX = (width - skinResolution.x * scale) / 2f
        offY = (height - skinResolution.y * scale) / 2f
    }
    override fun surfaceDestroyed(holder: SurfaceHolder) {
        Choreographer.getInstance().removeFrameCallback(this)
        frameScheduled = false
    }

    override fun doFrame(frameTimeNanos: Long) {
        frameScheduled = false
        if (!running) return
        recordFrameDelta(frameTimeNanos)
        val t = songTime()
        if (!paused) {
            replay?.let { tape ->
                while (replayIndex < tape.events.size && tape.events[replayIndex].timeMs <= t) {
                    val event = tape.events[replayIndex++]
                    if (event.player == 1 && engine2 != null) {
                        tap(event.don, event.timeMs, fromReplay = true, eng = engine2, fxLayout = drumLayoutP2)
                    } else {
                        tap(event.don, event.timeMs, fromReplay = true)
                    }
                }
            }
            engine.update(t)
            engine2?.update(t)
            engine.danJudgeTick()
            // Autoplay judgments bypass tap(); surface them as judge popups
            // the same way OpenTaiko shows 良/可/不可 for auto hits.
            if (engine.lastJudgeTime != observedJudgeTime && engine.lastJudge != null) {
                observedJudgeTime = engine.lastJudgeTime
                judgeFx = engine.lastJudge
                judgeFxTime = SystemClock.elapsedRealtime().toDouble()
            }
            if (engine.balloonPopCount > seenBalloonPopCount) {
                seenBalloonPopCount = engine.balloonPopCount
                audio.playBalloonSe()
            }
            // Dan-i failure curtain: hold the 失格 overlay briefly before the result.
            if (engine.danFailureSegment >= 0 && failureFxStartMs < 0) {
                failureFxStartMs = SystemClock.elapsedRealtime()
                audio.pause()
            }
            if (engine.finished && !resultSent && t > 0) {
                val fxElapsed = SystemClock.elapsedRealtime() - failureFxStartMs
                if (failureFxStartMs < 0 || fxElapsed >= DAN_FAILURE_FX_MS) {
                    resultSent = true
                    post {
                        if (recordsReplay) onReplayCaptured(recordedReplay.toList())
                        onFinish2?.invoke(engine2!!.result())
                        onFinish(engine.result())
                    }
                }
            }
        }
        val holder = holder
        if (!holder.surface.isValid) { scheduleFrame(); return }
        // Hardware canvas moves rasterization to the GPU; software canvas stays
        // as the pre-API-29 fallback.
        val c = try {
            if (android.os.Build.VERSION.SDK_INT >= 29) holder.lockHardwareCanvas()
            else holder.lockCanvas()
        } catch (e: Exception) { null }
        if (c != null) {
            try {
                c.drawColor(Color.BLACK)
                c.save()
                c.translate(offX, offY); c.scale(scale, scale)
                drawFrame(c, t)
                c.restore()
            } finally {
                try { holder.unlockCanvasAndPost(c) } catch (e: Exception) {}
            }
        }
        scheduleFrame()
    }

    // ================= drawing =================

    private fun drawFrame(c: Canvas, t: Double) {
        computeJudgePosition(t)
        // Layer order follows OpenTaiko's CStage演奏ドラム画面: background →
        // lane/taiko → gauge → notes → combo/score/judge → overlays.
        drawBackground(c, t)
        drawSongInfo(c, t)
        drawDanSegmentTitle(c, t)
        drawLyric(c, t)
        drawLaneAndNotes(c, t)
        drawGauge(c)
        drawOpenTaikoRollHud(c, t)
        drawDrum(c)
        if (engine2 != null) {
            drawBottomDrum(c, drumLayoutP1)
            drawBottomDrum(c, drumLayoutP2)
        } else {
            drawBottomDrum(c, drumLayout)
        }
        drawHitParticles(c)
        drawInputLegend(c)
        drawJudgeFx(c, t)
        drawCombo(c)
        drawScore(c)
        drawJudgeCounts(c)
        drawBranch(c)
        if (autoPlayEnabled) drawAuto(c)
        drawTowerColumn(c)
        drawDanCurtain(c, t)

        // 2P: render the second player's lane stack in the lower field.
        val e2 = engine2
        if (e2 != null) {
            c.save()
            c.translate(60f, 380f)
            c.scale(0.8f, 0.8f)
            viewEngine = e2
            drawLaneAndNotes(c, t)
            drawGauge(c)
            drawCombo(c)
            viewEngine = engine
            c.restore()
        }

        if (failureFxStartMs >= 0) drawDanFailureOverlay(c)
        if (paused) drawPauseMenu(c)
    }

    /** Vertical tower column: climb progress, floor ticks, lives and TOWERTYPE art. */
    private fun drawTowerColumn(c: Canvas) {
        if (!course.course.isTower) return
        val activeSkin = skin
        val shaftW = 130f
        val x0 = VW - 250f
        val x1 = x0 + shaftW
        val yTop = 230f
        val yBottom = 900f

        rect.set(x0 - 26f, yTop - 56f, x1 + 26f, yBottom + 56f)
        p.color = UiTheme.alpha(Color.BLACK, 120)
        c.drawRoundRect(rect, 16f, 16f, p)

        rect.set(x0, yTop, x1, yBottom)
        p.color = UiTheme.alpha(UiTheme.Ink, 170)
        c.drawRoundRect(rect, 12f, 12f, p)

        pStroke.strokeWidth = 3f
        pStroke.color = UiTheme.alpha(Color.WHITE, 70)
        for (f in 1..9) {
            val fy = yTop + (yBottom - yTop) * f / 10f
            c.drawLine(x0 + 8f, fy, x1 - 8f, fy, pStroke)
        }

        val total = viewEngine.totalJudgeNotes.coerceAtLeast(1)
        val hits = viewEngine.countPerfect + viewEngine.countGood
        val progress = (hits.toDouble() / total).coerceIn(0.0, 1.0).toFloat()
        val floor = towerFloorOf(progress.toDouble())

        // climbed region tint + floor label
        val climbedBottom = yTop + (yBottom - yTop) * progress
        p.color = UiTheme.alpha(towerFloorTint(floor), 90)
        c.drawRect(x0 + 6f, climbedBottom, x1 - 6f, yBottom, p)
        pText.textAlign = Paint.Align.LEFT
        pText.textSize = 30f
        pText.color = Color.WHITE
        c.drawText(towerFloorMemo.of(floor), x1 + 12f, yTop + 24f, pText)

        val artPath = activeSkin?.config?.value("TjaPocket_Tower_Image")?.ifEmpty { null }
            ?: course.towerType?.let { type -> "5_Game/Tower/$type.png" }
        val art = artPath?.let { path -> activeSkin?.bitmap(path) }
        val markerR = shaftW * 0.30f
        val markerY = yTop + markerR + (yBottom - yTop - 2 * markerR) * progress
        if (art != null && artPath != null && activeSkin != null) {
            val w = shaftW * 0.9f
            val h = w * art.height / art.width
            activeSkin.drawCell(c, artPath, 0, 0, art.width, art.height,
                RectF(x0 + shaftW * 0.05f, markerY - h / 2f, x1 - shaftW * 0.05f, markerY + h / 2f))
        } else {
            p.color = UiTheme.Vermilion
            c.drawCircle(x0 + shaftW / 2f, markerY, markerR, p)
            p.color = UiTheme.alpha(Color.BLACK, 60)
            c.drawCircle(x0 + shaftW / 2f, markerY, markerR * 0.55f, p)
        }

        val livesMax = viewEngine.towerLivesMax.coerceAtLeast(1)
        val livesNow = viewEngine.towerLives
        val dotR = 9f
        val dots = min(livesMax, 10)
        val startY = yBottom + 30f
        for (i in 0 until dots) {
            val cx = x0 + 14f + i * (dotR * 2f + 6f)
            p.color = if (i < livesNow) UiTheme.Vermilion else UiTheme.alpha(UiTheme.Ink, 160)
            c.drawCircle(cx, startY, dotR, p)
        }
        if (livesMax > 10) {
            pText.textAlign = Paint.Align.LEFT
            pText.textSize = 26f
            pText.color = Color.WHITE
            c.drawText(towerLivesMemo.of(livesNow), x0 + 14f + dots * (dotR * 2f + 6f), startY + 9f, pText)
        }

        val type = course.towerType
        if (!type.isNullOrEmpty()) {
            pText.textAlign = Paint.Align.CENTER
            pText.textSize = 26f
            pText.color = UiTheme.alpha(Color.WHITE, 200)
            c.drawText(type, x0 + shaftW / 2f, yTop - 20f, pText)
        }
    }

    /** OpenTaiko's msDanNextSongDelay window doubles as the song-change curtain. */
    private fun drawDanCurtain(c: Canvas, t: Double) {
        if (!course.course.isDan) return
        val incoming = course.danSongs.firstOrNull {
            t >= it.startTimeMs - 6200.0 && t < it.startTimeMs
        } ?: return
        val progress = ((t - (incoming.startTimeMs - 6200.0)) / 6200.0).coerceIn(0.0, 1.0)
        val bandHeight = (VH * 0.22 * progress).toFloat()
        val top = (VH - bandHeight) / 2f
        p.color = UiTheme.alpha(Color.BLACK, (200 * progress).toInt().coerceAtMost(200))
        c.drawRect(0f, top, VW, top + bandHeight, p)
        if (progress < 0.25) return
        val title = incoming.title.ifEmpty { return }
        pText.textAlign = Paint.Align.CENTER
        pText.textSize = 46f
        pText.color = Color.WHITE
        c.drawText(title, VW / 2f, VH / 2f + 16f, pText)
        pText.textSize = 26f
        pText.color = UiTheme.alpha(Color.WHITE, 190)
        c.drawText("次の曲", VW / 2f, VH / 2f - 34f, pText)
    }

    /** 失格 curtain shown for DAN_FAILURE_FX_MS before the result transition. */
    private fun drawDanFailureOverlay(c: Canvas) {
        val failedTitle = course.danSongs.getOrNull(viewEngine.danFailureSegment)?.title
        p.color = UiTheme.alpha(Color.BLACK, 165)
        c.drawRect(0f, 0f, VW, VH, p)
        val bandTop = VH * 0.36f
        val bandHeight = VH * 0.24f
        rect.set(0f, bandTop, VW, bandTop + bandHeight)
        p.color = UiTheme.VermilionDeep
        c.drawRect(rect, p)
        p.color = UiTheme.Vermilion
        c.drawRect(0f, bandTop, VW, bandTop + 10f, p)
        c.drawRect(0f, bandTop + bandHeight - 10f, VW, bandTop + bandHeight, p)
        pText.textAlign = Paint.Align.CENTER
        pText.textSize = 120f
        pText.color = Color.WHITE
        c.drawText("失格", VW / 2f, bandTop + bandHeight * 0.62f, pText)
        if (!failedTitle.isNullOrEmpty()) {
            pText.textSize = 34f
            pText.color = UiTheme.alpha(Color.WHITE, 210)
            c.drawText(failedTitle, VW / 2f, bandTop + bandHeight + 56f, pText)
        }
    }

    /** Interpolated JPOSSCROLL movement; overlapping moves accumulate naturally.
     *  Writes straight into the judge offset fields to stay allocation-free. */
    private fun computeJudgePosition(t: Double) {
        var x = 0f
        var y = 0f
        for (move in course.jposScrolls) {
            if (!viewEngine.isBranchEventActive(move.branch, move.segmentIndex)) continue
            if (t <= move.timeMs) continue
            val progress = if (move.moveDurationMs <= 0.0) 1.0
            else ((t - move.timeMs) / move.moveDurationMs).coerceIn(0.0, 1.0)
            x += move.deltaX * progress.toFloat()
            y += move.deltaY * progress.toFloat()
        }
        judgeOffsetX = x
        judgeOffsetY = y
    }

    private fun drawBackground(c: Canvas, t: Double) {
        val activeSkin = skin
        if (activeSkin != null) {
            c.drawColor(Color.BLACK)
            var towerFloor = 0
            if (course.course.isTower) {
                // Floors change the tower's backdrop; skins may ship per-floor art.
                towerFloor = towerFloorOf(
                    (engine.countPerfect + engine.countGood).toDouble() /
                        engine.totalJudgeNotes.coerceAtLeast(1)
                )
                val floorArt = "5_Game/Tower/Floor$towerFloor.png"
                if (activeSkin.bitmap(floorArt) != null) {
                    scratchRectF.set(0f, 0f, skinResolution.x, skinResolution.y)
                    activeSkin.draw(c, floorArt, scratchRectF)
                    return
                }
            }
            val pattern = backgroundPattern(activeSkin) ?: return
            // SimpleStyle ships the curtain pattern as stacked 492x231 alpha layers sized for
            // ~2x tiling; drawing it fullscreen-stretched made the gaps look like giant black bands.
            val scale = 2f
            val tw = pattern.width * scale
            val th = pattern.height * scale
            if (tw < 1f || th < 1f) return
            val drift = -((t / 1000.0 * 24.0) % tw).toFloat()
            var y = 0f
            while (y < skinResolution.y) {
                var x = drift
                while (x < skinResolution.x) {
                    scratchRectF.set(x, y, x + tw, y + th)
                    c.drawBitmap(pattern, null, scratchRectF, bgPaint)
                    x += tw
                }
                y += th
            }
            if (towerFloor > 0) {
                bgPaint.color = UiTheme.alpha(towerFloorTint(towerFloor), 42)
                c.drawRect(0f, 0f, skinResolution.x, skinResolution.y, bgPaint)
            }
            return
        }
        p.shader = backgroundGradient()
        c.drawRect(0f, 0f, VW, VH, p)
        p.shader = null
        // Quiet drafting-grid marks make the empty field feel intentional without
        // competing with the notes.
        p.color = UiTheme.alpha(UiTheme.Cyan, 12)
        for (i in 0..11) {
            val x = 64f + i * 160f
            c.drawRect(x, 150f, x + 2f, 960f, p)
        }
        p.color = UiTheme.alpha(UiTheme.Vermilion, 12)
        c.drawRect(0f, 150f, VW, 154f, p)
        c.drawRect(0f, 965f, VW, 969f, p)

        val bpm = song.bpm.coerceAtLeast(1.0)
        val beatMs = 60000.0 / bpm
        val phase = ((t % beatMs) + beatMs) % beatMs / beatMs
        p.color = UiTheme.alpha(UiTheme.Gold, 24)
        for (i in 0..3) {
            val x = (((phase + i) / 4.0) * VW).toFloat()
            c.drawRect(x, VH - 18f, x + 72f, VH, p)
        }
    }

    private fun drawLane(c: Canvas, t: Double) {
        val activeSkin = skin
        if (activeSkin != null) {
            drawOpenTaikoLane(c, activeSkin, t)
            return
        }
        val jx = JUDGE_X + judgeOffsetX
        val jy = LANE_Y + judgeOffsetY
        rect.set(jx - 18f, jy - 122f, SPAWN_X, jy + 122f)
        p.color = UiTheme.alpha(Color.BLACK, 90)
        c.drawRoundRect(rect, 24f, 24f, p)
        rect.set(jx - 10f, jy - 112f, SPAWN_X, jy + 112f)
        p.color = UiTheme.Surface
        c.drawRoundRect(rect, 18f, 18f, p)
        p.color = UiTheme.alpha(UiTheme.Vermilion, 28)
        c.drawRect(jx, jy - 104f, SPAWN_X, jy - 100f, p)
        p.color = UiTheme.alpha(UiTheme.Cyan, 28)
        c.drawRect(jx, jy + 100f, SPAWN_X, jy + 104f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.Rule
        c.drawRoundRect(rect, 18f, 18f, pStroke)
        pStroke.strokeWidth = 1f
        pStroke.color = UiTheme.alpha(UiTheme.Ink, 20)
        c.drawLine(jx, jy, SPAWN_X, jy, pStroke)
    }

    /** 1st+2nd curtain layers composited once; owned (and recycled) by this view. */
    private var bgPattern: Bitmap? = null

    private fun backgroundPattern(s: OpenTaikoSkin): Bitmap? {
        bgPattern?.let { if (!it.isRecycled) return it }
        val first = s.bitmap("5_Game/5_Background/Normal/Up/0/1P_Up_1st.png") ?: return null
        val comp = first.copy(Bitmap.Config.ARGB_8888, true)
        val layerCanvas = Canvas(comp)
        s.bitmap("5_Game/5_Background/Normal/Up/0/1P_Up_2nd.png")?.let { second ->
            layerCanvas.drawBitmap(
                second,
                Rect(0, 0, second.width, second.height),
                RectF(0f, 0f, comp.width.toFloat(), comp.height.toFloat()),
                null
            )
        }
        bgPattern = comp
        return comp
    }

    private fun drawOpenTaikoLane(c: Canvas, activeSkin: OpenTaikoSkin, t: Double) {
        val main = activeSkin.bitmap(OpenTaikoAsset.GAME_LANE_MAIN)
        val mainWidth = main?.width?.toFloat() ?: 1420f
        val mainHeight = main?.height?.toFloat() ?: 195f
        val mainRect = RectF(skinLane.x, skinLane.y, skinLane.x + mainWidth, skinLane.y + mainHeight)
        activeSkin.draw(c, OpenTaikoAsset.GAME_LANE_MAIN, mainRect)
        val basePath = when (viewEngine.currentBranch) {
            1 -> OpenTaikoAsset.GAME_LANE_EXPERT
            2 -> OpenTaikoAsset.GAME_LANE_MASTER
            else -> OpenTaikoAsset.GAME_LANE_NORMAL
        }
        activeSkin.draw(c, basePath, mainRect)
        if (viewEngine.gogo) {
            if (!gogoVisualActive) {
                gogoVisualActive = true
                gogoVisualStartMs = t
            }
            val frame = gogoLaneFrame(t - gogoVisualStartMs, mainHeight)
            activeSkin.draw(
                c,
                OpenTaikoAsset.GAME_LANE_GOGO,
                RectF(
                    skinLane.x,
                    skinLane.y + frame.offsetY,
                    skinLane.x + mainWidth,
                    skinLane.y + frame.offsetY + mainHeight * frame.scaleY
                )
            )
        } else {
            gogoVisualActive = false
        }

        val sub = activeSkin.bitmap(OpenTaikoAsset.GAME_LANE_SUB)
        if (sub != null) {
            activeSkin.draw(c, OpenTaikoAsset.GAME_LANE_SUB,
                RectF(skinSubLane.x, skinSubLane.y, skinSubLane.x + sub.width, skinSubLane.y + sub.height))
        }
    }

    private fun scrollMode(n: TjaNote): ScrollMode =
        if (n.hb) ScrollMode.HB else n.scrollMode

    private fun scrollIntervalX(): Float = if (skin == null) {
        PX_PER_BEAT * 4f
    } else {
        skin!!.config.noteInterval * (skinResolution.x / 1280f)
    }

    private fun scrollIntervalY(): Float = if (skin == null) {
        PX_PER_BEAT * 4f
    } else {
        skin!!.config.noteInterval * (skinResolution.y / 720f)
    }

    /** OpenTaiko's GetNoteX input, expressed in four-beat units. */
    private fun horizontalOffset(
        targetTimeMs: Double,
        targetScrollPosition: Double,
        mode: ScrollMode,
        scroll: Float,
        bpm: Double,
        branch: Int,
        t: Double,
        referenceTimeMs: Double = t
    ): Float {
        val safeBpm = bpm.takeIf { it > 0.0 } ?: song.bpm
        val activeBranch = if (branch in 0..2) branch else viewEngine.currentBranch
        // OpenTaiko's NotesManager pins BM scroll to 1.0; only normal/HB use
        // the chart's horizontal scroll multiplier.
        val effectiveScroll = if (mode == ScrollMode.BM) 1f else scroll
        val n4Beats = if (mode == ScrollMode.BM || mode == ScrollMode.HB) {
            (targetScrollPosition - course.musicalPositionAt(referenceTimeMs, activeBranch)) / 16.0
        } else {
            (targetTimeMs - referenceTimeMs) * safeBpm / 240000.0
        }
        return (n4Beats * effectiveScroll * scrollSpeedF * playbackSpeedF * scrollIntervalX()).toFloat()
    }

    /** OpenTaiko's GetNoteY input. BM scroll intentionally has no vertical motion. */
    private fun verticalOffset(
        targetTimeMs: Double,
        targetScrollPosition: Double,
        mode: ScrollMode,
        scrollY: Float,
        bpm: Double,
        branch: Int,
        t: Double
    ): Float {
        if (mode == ScrollMode.BM || scrollY == 0f) return 0f
        val safeBpm = bpm.takeIf { it > 0.0 } ?: song.bpm
        val activeBranch = if (branch in 0..2) branch else viewEngine.currentBranch
        val n4Beats = if (mode == ScrollMode.HB) {
            (targetScrollPosition - course.musicalPositionAt(t, activeBranch)) / 16.0
        } else {
            (targetTimeMs - t) * safeBpm / 240000.0
        }
        return (n4Beats * scrollY * scrollSpeedF * playbackSpeedF * scrollIntervalY()).toFloat()
    }

    private fun noteX(n: TjaNote, t: Double): Float =
        renderJudgeX() + directedOffsetsInto(n, t)[0]

    private fun noteY(n: TjaNote, t: Double): Float {
        val originY = if (skin == null) LANE_Y else skinScrollField.y
        return originY + judgeOffsetY + directedOffsetsInto(n, t)[1]
    }

    /** Scratch pair for directedOffsetsInto; read the component right after
     *  each call before any other call can overwrite it. */
    private val offsetsTmp = FloatArray(2)
    private val offsetsTmp2 = FloatArray(2)

    /** OpenTaiko CStage演奏ドラム画面's nScrollDirection transform. */
    private fun directedOffsetsInto(
        n: TjaNote,
        t: Double,
        targetTimeMs: Double = n.timeMs,
        targetScrollPosition: Double = n.scrollPosition,
        applyDirection: Boolean = true,
        out: FloatArray = offsetsTmp
    ): FloatArray {
        val horizontalReference = if (
            n.suddenMoveMs.isFinite() && t < n.timeMs - n.suddenMoveMs
        ) t + n.suddenMoveMs else t
        val horizontal = horizontalOffset(
            targetTimeMs = targetTimeMs,
            targetScrollPosition = targetScrollPosition,
            mode = scrollMode(n),
            scroll = n.scroll,
            bpm = n.bpm,
            branch = n.branch,
            t = t,
            referenceTimeMs = horizontalReference
        )
        val vertical = verticalOffset(
            targetTimeMs = targetTimeMs,
            targetScrollPosition = targetScrollPosition,
            mode = scrollMode(n),
            scrollY = n.scrollY,
            bpm = n.bpm,
            branch = n.branch,
            t = t
        )
        if (!applyDirection) {
            out[0] = horizontal; out[1] = vertical
            return out
        }
        when (n.scrollDirection) {
            1 -> { out[0] = 0f; out[1] = -horizontal }
            2 -> { out[0] = 0f; out[1] = horizontal }
            3 -> { out[0] = horizontal; out[1] = -horizontal }
            4 -> { out[0] = horizontal; out[1] = horizontal }
            5 -> { out[0] = -horizontal; out[1] = 0f }
            6 -> { out[0] = -horizontal; out[1] = -horizontal }
            7 -> { out[0] = -horizontal; out[1] = horizontal }
            else -> { out[0] = horizontal; out[1] = vertical }
        }
        return out
    }

    private fun noteOriginY(): Float = if (skin == null) LANE_Y else skinScrollField.y

    /** Roll/balloon tail position in canvas coordinates. OpenTaiko's roll path
     *  bypasses nScrollDirection; only ordinary chips use that transform. */
    private fun rollEndPositionInto(n: TjaNote, t: Double, endScrollPosition: Double, out: FloatArray): FloatArray {
        directedOffsetsInto(n, t, n.endTimeMs, endScrollPosition, applyDirection = false, out = out)
        out[0] += renderJudgeX()
        out[1] += noteOriginY() + judgeOffsetY
        return out
    }

    private fun drawLaneAndNotes(c: Canvas, t: Double) {
        drawLane(c, t)
        // bar lines
        pStroke.strokeWidth = 2f
        val jx = renderJudgeX()
        val jy = noteOriginY() + judgeOffsetY
        for (bar in course.bars) {
            if (!bar.visible) continue
            val branch = if (bar.branch >= 0) bar.branch else viewEngine.currentBranch
            val x = jx + horizontalOffset(
                targetTimeMs = bar.timeMs,
                targetScrollPosition = bar.scrollPosition,
                mode = bar.scrollMode,
                scroll = bar.scroll,
                bpm = bar.bpm,
                branch = branch,
                t = t
            )
            if (x < jx - 8f || x > SPAWN_X) continue
            if (skin == null) {
                pStroke.color = UiTheme.alpha(UiTheme.Ink, 90)
                c.drawLine(x, jy - 110f, x, jy + 110f, pStroke)
            } else {
                // OpenTaiko t進行描画_チップ_小節線: the bar sprite is centred
                // on the note cell (x + (Notes_Size_W - Bar_W) / 2), drawn at
                // NoteOriginY and clipped to the note cell height.
                val barPath = if (bar.branch >= 0) OpenTaikoAsset.GAME_BAR_BRANCH else OpenTaikoAsset.GAME_BAR
                val barTex = skin?.bitmap(barPath)
                if (barTex != null) {
                    val cellW = skinNotesSize.x
                    val cellH = skinNotesSize.y.toInt().coerceAtLeast(1)
                    val left = x + (cellW - barTex.width) / 2f
                    scratchRectF.set(left, jy, left + barTex.width, jy + cellH)
                    skin?.draw(c, barPath, scratchRectF, Rect(0, 0, barTex.width, cellH))
                }
            }
        }
        // GOGO is a lane state, not a full-screen flash.
        if (viewEngine.gogo && skin == null) {
            val jx = JUDGE_X + judgeOffsetX
            val jy = LANE_Y + judgeOffsetY
            p.color = UiTheme.alpha(UiTheme.Gold, 18)
            c.drawRect(jx, jy - 104f, SPAWN_X, jy + 104f, p)
            p.color = UiTheme.alpha(UiTheme.Gold, 150)
            c.drawRect(jx, jy - 104f, SPAWN_X, jy - 100f, p)
        }

        val visible = viewEngine.visibleNoteIndices(t - 500, t + 6000)
        for (k in visible.indices) {
            val idx = visible[k]
            val n = viewEngine.noteAt(idx)
            val st = viewEngine.stateOf(idx)
            val x = noteX(n, t)
            val y = noteY(n, t)
            if (n.type.isRoll) {
                val rollOff = directedOffsetsInto(n, t, applyDirection = false)
                val rollX = renderJudgeX() + rollOff[0]
                val rollY = noteOriginY() + judgeOffsetY + rollOff[1]
                drawRoll(c, n, t, st != com.drawk.tjapocket.core.NoteState.PENDING)
                drawOpenTaikoSENote(c, n, rollX, rollY, suddenAlpha(n, t, rollX))
                // Daijiro 3 guides rolls too (カッ for the rim); the label rides
                // the roll's head while it is still pending.
                if (noteLabelsF && st == com.drawk.tjapocket.core.NoteState.PENDING) {
                    drawNoteTapLabel(c, n.type, rollX + 60f, suddenAlpha(n, t, rollX))
                }
                continue
            }
            // notes before judge already judged: fade out quickly
            if (x < renderJudgeX() - 40 && st != com.drawk.tjapocket.core.NoteState.PENDING) continue
            val alpha = suddenAlpha(n, t, x)
            drawNote(c, n.type, x, y, alpha)
            drawOpenTaikoSENote(c, n, x, y, alpha)
            // Daijiro 3 shows a ド/カッ tap guide under every note; mobile
            // players read where to hit straight off the lane.
            if (noteLabelsF) drawNoteTapLabel(c, n.type, x, alpha)
        }
        // judge frame on top
        drawJudgeFrame(c)
    }

    /** ド/カッ(大) tap guide under the note's lane position. Rolls are rim
     *  hits (カッ) like Daijiro 3 shows; balloons pop with the face (ド). */
    private fun drawNoteTapLabel(c: Canvas, type: NoteType, x: Float, alpha: Int) {
        val label = when (type) {
            NoteType.DON, NoteType.DON_HAND, NoteType.KADON -> "ド"
            NoteType.DON_BIG -> "ド(大)"
            NoteType.KAT, NoteType.KAT_HAND -> "カッ"
            NoteType.KAT_BIG -> "カッ(大)"
            NoteType.ROLL, NoteType.ROLL_KAT, NoteType.ROLL_CLAP -> "カッ"
            NoteType.ROLL_BIG -> "カッ(大)"
            NoteType.BALLOON, NoteType.KUSUDAMA -> "ド"
            NoteType.FUSE_ROLL -> "カッ"
            else -> return
        }
        pText.textSize = 30f
        pText.color = UiTheme.alpha(Color.WHITE, alpha)
        pText.setShadowLayer(6f, 2f, 2f, Color.BLACK)
        c.drawText(label, x, noteOriginY() + judgeOffsetY + 170f, pText)
        pText.clearShadowLayer()
    }

    private fun drawNote(c: Canvas, type: NoteType, x: Float, y: Float, alpha: Int) {
        if (skin != null && drawOpenTaikoNote(c, type, x, y, alpha)) return
        val big = type.big
        val r = if (big) NOTE_R_BIG else NOTE_R
        when (type) {
            NoteType.DON, NoteType.DON_BIG, NoteType.DON_HAND -> {
                drawDrumNote(c, x, y, r, DON_RED, DON_RED_D, alpha)
            }
            NoteType.KAT, NoteType.KAT_BIG, NoteType.KAT_HAND -> {
                drawDrumNote(c, x, y, r, KAT_BLUE, KAT_BLUE_D, alpha)
                pStroke.strokeWidth = 10f
                pStroke.color = UiTheme.alpha(UiTheme.Gold, alpha)
                c.drawCircle(x, y, r * 0.62f, pStroke)
            }
            NoteType.KADON -> {
                drawDrumNote(c, x, y, r, DON_RED, DON_RED_D, alpha)
                p.color = UiTheme.alpha(KAT_BLUE, alpha)
                c.drawCircle(x, y, r * 0.44f, p)
                pStroke.strokeWidth = 5f
                pStroke.color = UiTheme.alpha(UiTheme.Ink, alpha)
                c.drawCircle(x, y, r * 0.44f, pStroke)
            }
            NoteType.MINE -> drawMine(c, x, y, alpha)
            NoteType.ROLL, NoteType.ROLL_BIG, NoteType.ROLL_KAT, NoteType.ROLL_CLAP,
            NoteType.BALLOON, NoteType.KUSUDAMA, NoteType.FUSE_ROLL, NoteType.ADLIB -> Unit
        }
    }

    private fun drawOpenTaikoNote(c: Canvas, type: NoteType, x: Float, y: Float, alpha: Int): Boolean {
        val activeSkin = skin ?: return false
        val cellW = skinNotesSize.x.toInt().coerceAtLeast(1)
        val cellH = skinNotesSize.y.toInt().coerceAtLeast(1)
        if (type == NoteType.MINE) {
            return activeSkin.drawNative(c, OpenTaikoAsset.GAME_MINE, x, y, alpha = alpha)
        }
        if (type == NoteType.ADLIB) {
            return activeSkin.draw(
                c, OpenTaikoAsset.GAME_ADLIB,
                RectF(x, y, x + cellW, y + cellH),
                Rect(0, 0, cellW, cellH), alpha
            )
        }
        if (type == NoteType.KADON) {
            return activeSkin.draw(
                c, OpenTaikoAsset.GAME_SWAP,
                RectF(x, y, x + cellW, y + cellH),
                Rect(0, cellH * 3, cellW, cellH), alpha
            )
        }
        val column = when (type) {
            NoteType.KAT, NoteType.KAT_HAND -> 2
            NoteType.DON_BIG, NoteType.DON_HAND -> 3
            NoteType.KAT_BIG -> 4
            else -> 1
        }
        return activeSkin.drawCell(
            c,
            OpenTaikoAsset.GAME_NOTES,
            column,
            0,
            cellW,
            cellH,
            noteDestination(x, y, center = false),
            alpha
        )
    }

    /** Draw the original OpenTaiko SENote strip under the chip. */
    private fun drawOpenTaikoSENote(c: Canvas, n: TjaNote, x: Float, y: Float, alpha: Int) {
        val activeSkin = skin ?: return
        if (n.type == NoteType.ADLIB) return
        val cellWidth = skinSENoteSize.x.toInt().coerceAtLeast(1)
        val cellHeight = skinSENoteSize.y.toInt().coerceAtLeast(1)
        val left = x + skinSENoteOffsetX
        val top = y + skinSENoteOffsetY
        val extensionRow = when (n.type) {
            NoteType.KADON -> 0
            NoteType.MINE -> 1
            NoteType.FUSE_ROLL -> 2
            NoteType.KUSUDAMA -> 3
            else -> -1
        }
        if (extensionRow >= 0) {
            activeSkin.draw(
                c,
                OpenTaikoAsset.GAME_SENOTES_EXTENSION,
                RectF(left, top, left + cellWidth, top + cellHeight),
                Rect(0, extensionRow * cellHeight, cellWidth, (extensionRow + 1) * cellHeight),
                alpha
            )
            return
        }
        val row = n.fixedSenote ?: when (n.type) {
            NoteType.DON, NoteType.KADON -> 0
            NoteType.KAT -> 3
            NoteType.DON_BIG, NoteType.DON_HAND -> 5
            NoteType.KAT_BIG, NoteType.KAT_HAND -> 6
            NoteType.ROLL, NoteType.ROLL_KAT -> 7
            NoteType.ROLL_BIG, NoteType.ROLL_CLAP -> 10
            NoteType.BALLOON, NoteType.FUSE_ROLL -> 11
            else -> return
        }
        activeSkin.draw(
            c,
            OpenTaikoAsset.GAME_SENOTES,
            RectF(left, top, left + cellWidth, top + cellHeight),
            Rect(0, row * cellHeight, cellWidth, (row + 1) * cellHeight),
            alpha
        )
    }

    private fun noteDestination(x: Float, y: Float, center: Boolean = true): RectF = RectF(
        if (center) x - skinNotesSize.x / 2f else x,
        y,
        if (center) x + skinNotesSize.x / 2f else x + skinNotesSize.x,
        y + skinNotesSize.y
    )

    private fun suddenAlpha(n: TjaNote, t: Double, x: Float): Int {
        if (!n.sudden) return 255
        // This is the documented TJAP3/OpenTaiko quirk: a generic roll with
        // a show offset but no move offset remains hidden for the whole roll.
        if (n.type.isRoll && n.suddenShowMs.isFinite() && !n.suddenMoveMs.isFinite()) return 0
        if (n.suddenShowMs.isFinite()) {
            if (t < n.timeMs - n.suddenShowMs) return 0
            return 255
        }
        return (255 * min(1.0, (SPAWN_X - x) / 500.0)).toInt().coerceIn(0, 255)
    }

    private fun drawMine(c: Canvas, x: Float, y: Float, alpha: Int) {
        if (skin != null && skin.draw(c, OpenTaikoAsset.GAME_MINE, noteDestination(x, y), alpha = alpha)) return
        p.color = UiTheme.alpha(UiTheme.Bad, alpha)
        path.reset()
        for (i in 0 until 12) {
            val angle = i * Math.PI / 6.0
            val radius = if (i % 2 == 0) NOTE_R * 0.96f else NOTE_R * 0.48f
            val px = x + (kotlin.math.cos(angle) * radius).toFloat()
            val py = y + (kotlin.math.sin(angle) * radius).toFloat()
            if (i == 0) path.moveTo(px, py) else path.lineTo(px, py)
        }
        path.close()
        c.drawPath(path, p)
        pStroke.strokeWidth = 4f
        pStroke.color = UiTheme.alpha(UiTheme.Ink, alpha)
        c.drawCircle(x, y, NOTE_R * 0.32f, pStroke)
    }

    private fun drawDrumNote(c: Canvas, x: Float, y: Float, r: Float, color: Int, dark: Int, alpha: Int) {
        p.color = UiTheme.alpha(dark, alpha)
        c.drawCircle(x + 5f, y + 7f, r, p)
        p.color = UiTheme.alpha(color, alpha)
        c.drawCircle(x, y, r, p)
        pStroke.strokeWidth = if (r > NOTE_R) 7f else 5f
        pStroke.color = UiTheme.alpha(UiTheme.Ink, alpha)
        c.drawCircle(x, y, r * 0.78f, pStroke)
        p.color = UiTheme.alpha(UiTheme.Ink, (alpha * 0.34f).toInt())
        c.drawCircle(x - r * 0.28f, y - r * 0.30f, r * 0.18f, p)
        p.color = UiTheme.alpha(dark, alpha)
        c.drawCircle(x, y, r * 0.12f, p)
        if (r > NOTE_R) {
            pStroke.strokeWidth = 3f
            pStroke.color = UiTheme.alpha(UiTheme.Gold, alpha)
            c.drawCircle(x, y, r * 0.94f, pStroke)
        }
    }

    private fun drawJudgeFrame(c: Canvas) {
        val activeSkin = skin
        if (activeSkin != null) {
            activeSkin.drawCell(
                c,
                OpenTaikoAsset.GAME_NOTES,
                0,
                0,
                skinNotesSize.x.toInt().coerceAtLeast(1),
                skinNotesSize.y.toInt().coerceAtLeast(1),
                noteDestination(renderJudgeX(), renderLaneY(), center = false)
            )
            return
        }
        val x = JUDGE_X + judgeOffsetX; val y = LANE_Y + judgeOffsetY
        p.color = UiTheme.alpha(Color.BLACK, 105)
        c.drawCircle(x + 5f, y + 8f, NOTE_R + 34f, p)
        p.color = UiTheme.VermilionDeep
        c.drawCircle(x, y, NOTE_R + 28f, p)
        p.color = UiTheme.Ink
        c.drawCircle(x, y, NOTE_R + 19f, p)
        p.color = UiTheme.Vermilion
        c.drawCircle(x, y, NOTE_R + 11f, p)
        p.color = UiTheme.Surface
        c.drawCircle(x, y, NOTE_R + 2f, p)
        pStroke.strokeWidth = 4f
        pStroke.color = UiTheme.Cyan
        c.drawCircle(x, y, NOTE_R * 0.73f, pStroke)
        p.color = UiTheme.Vermilion
        c.drawCircle(x, y, NOTE_R * 0.27f, p)
        pStroke.strokeWidth = 3f
        pStroke.color = UiTheme.Gold
        c.drawLine(x - 16f, y, x + 16f, y, pStroke)
        c.drawLine(x, y - 16f, x, y + 16f, pStroke)
    }

    private fun drawDrum(c: Canvas) {
        val activeSkin = skin
        if (activeSkin != null) {
            drawOpenTaikoDrum(c, activeSkin)
            return
        }
        val x = 300f + judgeOffsetX; val y = LANE_Y + judgeOffsetY
        val r = 136f
        val hitDon = (SystemClock.elapsedRealtime().toDouble() - hitFxDon) < 120
        val hitKat = (SystemClock.elapsedRealtime().toDouble() - hitFxKat) < 120
        p.color = UiTheme.alpha(Color.BLACK, 125)
        c.drawCircle(x + 9f, y + 12f, r + 22f, p)
        p.color = UiTheme.VermilionDeep
        c.drawCircle(x, y, r + 20f, p)
        p.color = UiTheme.Ink
        c.drawCircle(x, y, r + 11f, p)
        p.color = if (hitKat) UiTheme.Gold else UiTheme.Surface
        c.drawCircle(x, y, r, p)
        val gradKey = (x.toRawBits().toLong() shl 32) or (y.toRawBits().toLong() and 0xFFFFFFFFL)
        if (gradKey != drumGradientKey) {
            drumGradientKey = gradKey
            drumGradient = RadialGradient(x - r * 0.28f, y - r * 0.35f, r * 1.2f,
                UiTheme.alpha(UiTheme.Ink, 100), UiTheme.SurfaceStrong, Shader.TileMode.CLAMP)
        }
        p.shader = drumGradient
        c.drawCircle(x, y, r - 12f, p)
        p.shader = null
        pStroke.strokeWidth = 8f
        pStroke.color = if (hitDon) UiTheme.Vermilion else UiTheme.CyanDeep
        scratchRectF.set(x - r + 12f, y - r + 12f, x + r - 12f, y + r - 12f)
        c.drawArc(scratchRectF, 205f, 130f, false, pStroke)
        pStroke.color = if (hitKat) UiTheme.Gold else UiTheme.Cyan
        c.drawArc(scratchRectF, 25f, 130f, false, pStroke)
        pStroke.strokeWidth = 3f
        pStroke.color = UiTheme.alpha(UiTheme.Ink, 110)
        c.drawLine(x - r * 0.58f, y - r * 0.20f, x + r * 0.58f, y + r * 0.20f, pStroke)
        c.drawLine(x - r * 0.58f, y + r * 0.20f, x + r * 0.58f, y - r * 0.20f, pStroke)
        p.color = if (hitDon) UiTheme.Vermilion else UiTheme.VermilionDeep
        c.drawCircle(x, y, r * 0.16f, p)
        pText.textSize = 22f
        pText.color = UiTheme.Ink
        c.drawText("DON", x, y + r + 52f, pText)
    }

    private fun drawOpenTaikoDrum(c: Canvas, activeSkin: OpenTaikoSkin) {
        val background = skinCoordinate(
            activeSkin,
            "Game_Taiko_Background_X",
            "Game_Taiko_Background_Y",
            SkinPoint(0f, 276f)
        )
        activeSkin.drawNative(c, OpenTaikoAsset.TAIKO_BACKGROUND, background.x, background.y)
        val x = skinTaiko.x + judgeOffsetX
        val y = skinTaiko.y + judgeOffsetY
        activeSkin.drawNative(c, OpenTaikoAsset.TAIKO_BASE, x, y)
        // OpenTaiko Mtaiko (CActImplMtaiko): Don/Ka sprites split into left and
        // right halves, each pad fading linearly over 8 x 20ms frames.
        val now = SystemClock.elapsedRealtime().toDouble()
        drawTaikoPad(c, activeSkin, OpenTaikoAsset.TAIKO_DON, x, y, now, hitFxDonL, hitFxDonR)
        drawTaikoPad(c, activeSkin, OpenTaikoAsset.TAIKO_KA, x, y, now, hitFxKatL, hitFxKatR)
    }

    private fun mtaikoPadAlpha(now: Double, hitAt: Double): Int {
        val fade = (now - hitAt) / 160.0
        return if (fade >= 1.0) 0 else (255.0 * (1.0 - fade)).toInt().coerceIn(0, 255)
    }

    private fun drawTaikoPad(
        c: Canvas, activeSkin: OpenTaikoSkin, path: String,
        x: Float, y: Float, now: Double, leftAt: Double, rightAt: Double
    ) {
        val image = activeSkin.bitmap(path) ?: return
        val halfW = image.width / 2f
        val alphaL = mtaikoPadAlpha(now, leftAt)
        if (alphaL > 0) {
            scratchRectF.set(x, y, x + halfW, y + image.height)
            activeSkin.drawCell(c, path, 0, 0, image.width / 2, image.height, scratchRectF, alphaL)
        }
        val alphaR = mtaikoPadAlpha(now, rightAt)
        if (alphaR > 0) {
            scratchRectF.set(x + halfW, y, x + halfW * 2f, y + image.height)
            activeSkin.drawCell(c, path, 1, 0, image.width / 2, image.height, scratchRectF, alphaR)
        }
    }

    /** Dan-i medleys show which #NEXTSONG song is currently playing. */
    private fun drawDanSegmentTitle(c: Canvas, t: Double) {
        if (!course.course.isDan) return
        val segment = course.danSongs.firstOrNull { t >= it.startTimeMs && t < it.endTimeMs } ?: return
        val title = segment.title.ifEmpty { return }
        val x = skin?.config?.decimal("Game_MusicName_X", VW - 30f) ?: (VW - 30f)
        pText.textAlign = Paint.Align.RIGHT
        pText.textSize = 26f
        pText.color = if (skin != null) UiTheme.alpha(Color.WHITE, 220) else UiTheme.alpha(UiTheme.Ink, 200)
        c.drawText(title, x, 120f, pText)
        pText.textAlign = Paint.Align.CENTER
    }

    /** Daijiro-style touch drum: face tap = DON, the rim and the rest of the screen = KA.
     *  A skin may replace the whole drawing via TjaPocket_Drum_Image. */    private fun drawBottomDrum(c: Canvas, layout: DrumLayout = drumLayout) {
        val now = SystemClock.elapsedRealtime().toDouble()
        val showFlash = effectiveMotion != "none"
        val hitDon = showFlash && (now - hitFxDon) < layout.flashMs
        val hitKat = showFlash && (now - hitFxKat) < layout.flashMs
        val bounce = if (effectiveMotion == "bounce") {
            drumBounceFactor((SystemClock.elapsedRealtime() - maxOf(hitFxDon, hitFxKat)).toFloat(), layout.flashMs)
        } else 1f
        val activeSkin = skin
        if (activeSkin != null && layout.image != null) {
            val image = activeSkin.bitmap(layout.image) ?: return
            val w = layout.bodyR * 2f * bounce
            val h = w * image.height / image.width
            val rect = RectF(layout.cx - w / 2f, layout.cy - h / 2f, layout.cx + w / 2f, layout.cy + h / 2f)
            activeSkin.drawCell(c, layout.image, 0, 0, image.width, image.height, rect)
            if (layout.faceImage != null) drawFaceImage(c, activeSkin, layout.faceImage, layout)
            val flash = when {
                hitDon -> layout.donFlashImage
                hitKat -> layout.kaFlashImage
                else -> null
            }
            if (flash != null && activeSkin.bitmap(flash) != null) {
                activeSkin.drawCell(c, flash, 0, 0, image.width, image.height, rect)
            }
            return
        }
        val x = layout.cx; val y = layout.cy
        val r = layout.bodyR * bounce
        // Daijiro 3 look: black outer rim, huge white face.
        p.color = Color.argb(255, 34, 34, 34)
        c.drawCircle(x, y, r, p)
        val faceR = layout.faceR * bounce
        if (layout.faceImage != null && activeSkin != null && activeSkin.bitmap(layout.faceImage) != null) {
            drawFaceImage(c, activeSkin, layout.faceImage, layout)
        } else {
            p.color = if (hitDon) 0xFFE63C28.toInt() else Color.WHITE
            c.drawCircle(x, y, faceR, p)
            pStroke.strokeWidth = r * 0.05f
            pStroke.color = if (hitKat) 0xFFFFE0A0.toInt() else Color.argb(255, 34, 34, 34)
            c.drawCircle(x, y, faceR, pStroke)
        }
    }

    private fun drawFaceImage(c: Canvas, activeSkin: OpenTaikoSkin, path: String, layout: DrumLayout) {
        val image = activeSkin.bitmap(path) ?: return
        val d = layout.faceR * 2f
        val rect = RectF(layout.cx - d / 2f, layout.cy - d / 2f, layout.cx + d / 2f, layout.cy + d / 2f)
        activeSkin.drawCell(c, path, 0, 0, image.width, image.height, rect)
    }

    private fun drawInputLegend(c: Canvas) {
        if (!showTouchAreasF) return
        // The zones are the exact rule used by handleTap(): the bottom drum's face
        // is DON, every other point of the SurfaceView is the KA rim.
        p.color = UiTheme.alpha(UiTheme.Vermilion, 40)
        c.drawCircle(drumLayout.cx, drumLayout.cy, drumLayout.faceR, p)
        pStroke.strokeWidth = 3f
        pStroke.color = UiTheme.alpha(UiTheme.Vermilion, 200)
        c.drawCircle(drumLayout.cx, drumLayout.cy, drumLayout.faceR, pStroke)
        pText.textSize = 26f
        pText.color = UiTheme.Vermilion
        c.drawText("ドン（面）", drumLayout.cx, drumLayout.cy - drumLayout.bodyR - 18f, pText)
        pText.color = UiTheme.Cyan
        c.drawText("カッ（縁）", drumLayout.cx + drumLayout.bodyR + 96f, drumLayout.cy + 8f, pText)
    }

    private fun drawRoll(c: Canvas, n: TjaNote, t: Double, done: Boolean) {
        if (skin != null) {
            drawOpenTaikoRoll(c, n, t, done)
            return
        }
        val mode = scrollMode(n)
        val endScrollPosition = if (mode == ScrollMode.BM || mode == ScrollMode.HB) {
            course.musicalPositionAt(n.endTimeMs, n.branch)
        } else n.scrollPosition
        // OpenTaiko's roll renderer bypasses the ordinary #DIRECTION
        // transform. Only the chart chip path uses direction values.
        val startOff = directedOffsetsInto(n, t, applyDirection = false, out = offsetsTmp)
        val startX = startOff[0]
        val startY = startOff[1]
        val endOff = rollEndPositionInto(n, t, endScrollPosition, offsetsTmp2)
        val endX = endOff[0]
        val endY = endOff[1]
        val x1 = renderJudgeX() + startX
        val y = noteOriginY() + judgeOffsetY + startY
        val x2 = if (n.type.isBalloon) x1 + NOTE_R * 2 else endX
        val y2 = if (n.type.isBalloon) y else endY
        val col = when (n.type) {
            NoteType.ROLL_BIG, NoteType.ROLL_CLAP -> ROLL_Y
            NoteType.ROLL_KAT -> KAT_BLUE
            NoteType.BALLOON -> BALLOON_PINK
            NoteType.KUSUDAMA, NoteType.FUSE_ROLL -> UiTheme.Purple
            else -> ROLL_Y
        }
        val h = if (n.type.big) 40f else 34f
        if (n.type.isBalloon) {
            p.color = UiTheme.alpha(Color.BLACK, if (done) 40 else 100)
            c.drawCircle(x1 + 5f, y + 7f, NOTE_R * 0.98f, p)
            p.color = UiTheme.alpha(col, if (done) 80 else 255)
            c.drawCircle(x1, y, NOTE_R * 0.98f, p)
            pStroke.strokeWidth = 4f
            pStroke.color = UiTheme.alpha(UiTheme.Ink, if (done) 55 else 210)
            c.drawCircle(x1, y, NOTE_R * 0.78f, pStroke)
            pText.textSize = 44f
            pText.color = UiTheme.alpha(UiTheme.Ink, if (done) 80 else 255)
            c.drawText("${n.balloonHits}", x1, y + 16f, pText)
            pStroke.strokeWidth = 3f
            pStroke.color = UiTheme.alpha(UiTheme.Ink, if (done) 60 else 190)
            c.drawLine(x1, y + NOTE_R, x1, y + NOTE_R + 18f, pStroke)
        } else {
            val dx = x2 - x1
            val dy = y2 - y
            val length = hypot(dx.toDouble(), dy.toDouble()).toFloat()
            if (length > 1f) {
                val angle = Math.toDegrees(atan2(dy.toDouble(), dx.toDouble())).toFloat()
                c.save()
                c.rotate(angle, x1, y)
                rect.set(x1, y - h, x1 + length, y + h)
                p.color = UiTheme.alpha(col, if (done) 65 else 235)
                c.drawRoundRect(rect, h, h, p)
                pStroke.strokeWidth = 4f
                pStroke.color = UiTheme.alpha(UiTheme.Ink, if (done) 50 else 190)
                c.drawRoundRect(rect, h, h, pStroke)
                p.color = UiTheme.alpha(UiTheme.Ink, if (done) 30 else 120)
                var sx = x1 + 10f
                while (sx < x1 + length - 8f) {
                    c.drawRect(sx, y - h + 7f, sx + 9f, y + h - 7f, p)
                    sx += 42f
                }
                c.restore()
            }
        }
    }

    private fun drawOpenTaikoRoll(c: Canvas, n: TjaNote, t: Double, done: Boolean) {
        val activeSkin = skin ?: return
        val mode = scrollMode(n)
        val endScrollPosition = if (mode == ScrollMode.BM || mode == ScrollMode.HB) {
            course.musicalPositionAt(n.endTimeMs, n.branch)
        } else n.scrollPosition
        // OpenTaiko draws generic rolls through a separate path; DIRECTION is
        // intentionally not applied to their head/body/tail coordinates.
        val startOff = directedOffsetsInto(n, t, applyDirection = false, out = offsetsTmp)
        val endOff = rollEndPositionInto(n, t, endScrollPosition, offsetsTmp2)
        val alpha = if (done) 85 else 255
        val cellW = skinNotesSize.x.toInt().coerceAtLeast(1)
        val cellH = skinNotesSize.y.toInt().coerceAtLeast(1)
        var x1 = renderJudgeX() + startOff[0]
        var y1 = noteOriginY() + judgeOffsetY + startOff[1]
        if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA) {
            // OpenTaiko holds a balloon at the judgement origin while its
            // window is active, then places it at the roll end.
            if (t in n.timeMs..n.endTimeMs) {
                x1 = renderJudgeX()
                y1 = noteOriginY() + judgeOffsetY
            } else if (t > n.endTimeMs) {
                x1 = endOff[0]
                y1 = endOff[1]
            }
            val width = cellW * 2
            val destination = RectF(x1, y1, x1 + width, y1 + cellH)
            val drawn = if (n.type == NoteType.KUSUDAMA) {
                val image = activeSkin.bitmap(OpenTaikoAsset.GAME_KUSU)
                val sourceWidth = minOf(width, image?.width ?: 0)
                sourceWidth > 0 && activeSkin.draw(
                    c, OpenTaikoAsset.GAME_KUSU, destination,
                    Rect(0, 0, sourceWidth, cellH), alpha
                )
            } else {
                val image = activeSkin.bitmap(OpenTaikoAsset.GAME_NOTES)
                val sourceLeft = cellW * 11
                val sourceWidth = minOf(width, (image?.width ?: 0) - sourceLeft)
                sourceWidth > 0 && activeSkin.draw(
                    c, OpenTaikoAsset.GAME_NOTES, destination,
                    Rect(sourceLeft, 0, sourceLeft + sourceWidth, cellH), alpha
                )
            }
            if (!drawn) {
                activeSkin.drawCell(
                    c, OpenTaikoAsset.GAME_NOTES, 11, 0, cellW, cellH,
                    RectF(x1, y1, x1 + cellW, y1 + cellH), alpha
                )
            }
            return
        }

        val x2 = endOff[0]
        val y2 = endOff[1]
        val length = hypot((x2 - x1).toDouble(), (y2 - y1).toDouble()).toFloat()
        val angle = Math.toDegrees(atan2((y2 - y1).toDouble(), (x2 - x1).toDouble())).toFloat()
        val isFuse = n.type == NoteType.FUSE_ROLL
        val texture = if (isFuse) OpenTaikoAsset.GAME_FUSE_ROLL else OpenTaikoAsset.GAME_NOTES
        val headColumn = if (isFuse) 0 else if (n.type == NoteType.ROLL_CLAP || n.type == NoteType.ROLL_BIG) 8 else 5
        val bodyColumn = if (isFuse) 1 else if (n.type == NoteType.ROLL_CLAP || n.type == NoteType.ROLL_BIG) 9 else 6
        val tailColumn = if (isFuse) 2 else if (n.type == NoteType.ROLL_CLAP || n.type == NoteType.ROLL_BIG) 10 else 7
        if (length > 1f) {
            c.save()
            c.rotate(angle, x1, y1)
            activeSkin.draw(
                c, texture,
                RectF(x1 + cellW / 2f - 1f, y1, x1 + cellW / 2f + length + 1f, y1 + cellH),
                Rect(bodyColumn * cellW, 0, (bodyColumn + 1) * cellW, cellH), alpha
            )
            c.restore()
        }
        activeSkin.draw(
            c, texture, RectF(x1, y1, x1 + cellW, y1 + cellH),
            Rect(headColumn * cellW, 0, (headColumn + 1) * cellW, cellH), alpha
        )
        if (length > 8f) {
            activeSkin.draw(
                c, texture, RectF(x2, y2, x2 + cellW, y2 + cellH),
                Rect(tailColumn * cellW, 0, (tailColumn + 1) * cellW, cellH), alpha
            )
        }
    }

    /** OpenTaiko CActImplRoll/CActImplBalloon HUD sprites, positioned by the skin. */
    private fun drawOpenTaikoRollHud(c: Canvas, t: Double) {
        val activeSkin = skin ?: return
        val active = viewEngine.activeRoll(t) ?: return
        val note = active.note
        val duration = (t - note.timeMs).coerceAtLeast(0.0)
        val animationCounter = (duration / 40.0).toInt() % 61
        val frame = when (animationCounter) {
            0, 60 -> 0
            1, 59 -> 1
            2, 58 -> 2
            3, 57 -> 3
            else -> 4
        }
        val numberAnimation = NUMBER_ANIMATION_SCALE[(duration / 40.0).toInt() % NUMBER_ANIMATION_SCALE.size]

        when (note.type) {
            NoteType.ROLL, NoteType.ROLL_BIG, NoteType.ROLL_KAT, NoteType.ROLL_CLAP -> {
                val roll = activeSkin.bitmap(OpenTaikoAsset.GAME_BALLOON_ROLL) ?: return
                val frameWidth = roll.width / 5
                if (frameWidth <= 0) return
                val point = activeSkin.config.point(
                    "Game_Balloon_Roll_Frame",
                    default = SkinPoint(327f, -5f)
                )
                val frameRect = Rect(frame * frameWidth, 0, (frame + 1) * frameWidth, roll.height)
                val alpha = when (animationCounter) {
                    0, 60 -> 64
                    1, 59 -> 128
                    2, 58 -> 192
                    else -> 255
                }
                activeSkin.draw(
                    c,
                    OpenTaikoAsset.GAME_BALLOON_ROLL,
                    RectF(point.x, point.y, point.x + frameWidth, point.y + roll.height),
                    frameRect,
                    alpha
                )
                drawOpenTaikoRollNumber(
                    c,
                    activeSkin,
                    active.hits,
                    activeSkin.config.point(
                        "Game_Balloon_Roll_Number",
                        default = SkinPoint(470f, 183f)
                    ),
                    activeSkin.config.decimal("Game_Balloon_Number_Interval", 83f),
                    activeSkin.config.decimal("Game_Balloon_Number_Interval", 0f, 1),
                    activeSkin.config.decimal("Game_Balloon_Roll_Number_Scale", 1f) + numberAnimation,
                    alpha
                )
            }
            NoteType.BALLOON -> {
                if (active.hits <= 0) return
                val required = note.balloonHits.coerceAtLeast(1)
                val frameIndex = balloonBreakingFrame(required, active.hits)
                val balloonPoint = activeSkin.config.point(
                    "Game_Balloon_Balloon",
                    default = SkinPoint(573f, 173f)
                )
                if (frameIndex != null) {
                    activeSkin.drawNative(
                        c,
                        OpenTaikoAsset.GAME_BALLOON_BREAKING_PREFIX + frameIndex + ".png",
                        balloonPoint.x + judgeOffsetX,
                        balloonPoint.y + judgeOffsetY
                    )
                }
                val framePoint = activeSkin.config.point(
                    "Game_Balloon_Balloon_Frame",
                    default = SkinPoint(573f, 120f)
                )
                activeSkin.drawNative(
                    c,
                    OpenTaikoAsset.GAME_BALLOON_BALLOON,
                    framePoint.x + judgeOffsetX,
                    framePoint.y + judgeOffsetY
                )
                drawOpenTaikoRollNumber(
                    c,
                    activeSkin,
                    (required - active.hits).coerceAtLeast(0),
                    activeSkin.config.point(
                        "Game_Balloon_Balloon_Number",
                        default = SkinPoint(635f, 281f)
                    ),
                    activeSkin.config.decimal("Game_Balloon_Number_Interval", 83f),
                    activeSkin.config.decimal("Game_Balloon_Number_Interval", 0f, 1),
                    activeSkin.config.decimal("Game_Balloon_Balloon_Number_Scale", 0.879f) + numberAnimation,
                    255
                )
            }
            else -> Unit
        }
    }

    private fun drawOpenTaikoRollNumber(
        c: Canvas,
        activeSkin: OpenTaikoSkin,
        value: Int,
        anchor: SkinPoint,
        intervalX: Float,
        intervalY: Float,
        scale: Float,
        alpha: Int
    ) {
        val image = activeSkin.bitmap(OpenTaikoAsset.GAME_BALLOON_NUMBER_ROLL) ?: return
        val cellWidth = image.width / 10f
        val cellHeight = image.height.toFloat()
        if (cellWidth <= 0f || cellHeight <= 0f) return
        val digits = value.coerceAtLeast(0).toString()
        digits.forEachIndexed { index, character ->
            val offset = index - digits.length / 2f
            val x = anchor.x - intervalX * offset + judgeOffsetX
            val y = anchor.y - intervalY * offset + judgeOffsetY
            val digit = character - '0'
            val sourceLeft = (digit * cellWidth).toInt()
            val sourceRight = ((digit + 1) * cellWidth).toInt().coerceAtMost(image.width)
            if (sourceRight > sourceLeft) {
                activeSkin.draw(
                    c,
                    OpenTaikoAsset.GAME_BALLOON_NUMBER_ROLL,
                    RectF(
                        x,
                        y - cellHeight * scale,
                        x + cellWidth * scale,
                        y
                    ),
                    Rect(sourceLeft, 0, sourceRight, image.height),
                    alpha
                )
            }
        }
    }

    private fun balloonBreakingFrame(required: Int, hits: Int): Int? {
        val thresholds = if (required < 5) {
            intArrayOf(4, 3, 2, 1, 0)
        } else {
            intArrayOf(
                (required / 5) * 4,
                (required / 5) * 3,
                (required / 5) * 2,
                required / 5,
                0
            )
        }
        return thresholds.indexOfFirst { it < hits }.takeIf { it >= 0 }
    }

    private val NUMBER_ANIMATION_SCALE = floatArrayOf(
        0.000f,
        0.123f,
        0.164f,
        0.164f,
        0.164f,
        0.137f,
        0.110f,
        0.082f,
        0.055f,
        0.000f
    )

    private fun drawGauge(c: Canvas) {
        if (skin != null) {
            drawOpenTaikoGauge(c, skin!!)
            return
        }
        val x = 64f; val y = 62f; val w = 610f; val h = 28f
        pText.textSize = 27f
        pText.textAlign = Paint.Align.LEFT
        pText.color = GOLD
        c.drawText("魂", x, y - 7f, pText)
        rect.set(x + 58f, y - h, x + 58f + w, y)
        p.color = UiTheme.SurfaceStrong
        c.drawRoundRect(rect, h / 2, h / 2, p)
        val clear = viewEngine.gauge >= clearGaugeThreshold(course.course.index, course.level)
        val g = (viewEngine.gauge / 100.0 * w).toFloat()
        if (g > 2) {
            rect.set(x + 58f, y - h, x + 58f + g, y)
            p.color = if (clear) GOLD else GAUGE_GREEN
            c.drawRoundRect(rect, h / 2, h / 2, p)
            p.color = UiTheme.alpha(UiTheme.Ink, 75)
            rect.set(x + 58f + g * 0.4f, y - h * 0.72f, x + 58f + g, y - h * 0.30f)
            c.drawRoundRect(rect, h / 4, h / 4, p)
        }
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.alpha(UiTheme.Ink, 180)
        val tx = x + 58f + w * 0.8f
        c.drawLine(tx, y - h - 3f, tx, y + 3f, pStroke)
        pText.textAlign = Paint.Align.RIGHT
        pText.textSize = 22f
        pText.color = UiTheme.Ink
        c.drawText(gaugeMemo.of(viewEngine.gauge.toInt()), x + 58f + w - 12f, y - 5f, pText)
        pText.textAlign = Paint.Align.CENTER
    }

    private fun drawOpenTaikoGauge(c: Canvas, activeSkin: OpenTaikoSkin) {
        val gaugeOrigin = activeSkin.config.point("Game_Gauge_X")
        val gaugeY = activeSkin.config.point("Game_Gauge_Y").x
        val base = activeSkin.bitmap(OpenTaikoAsset.GAUGE_BASE)
        val fill = activeSkin.bitmap(OpenTaikoAsset.GAUGE)
        // OpenTaiko draws the configured source rectangle, not the complete
        // two-row texture.  The second row contains the clear label and must
        // never bleed into the regular gauge.
        val configured = activeSkin.config.rectangleXYWH(
            "Game_Gauge_Rect",
            default = SkinRect(0f, 0f, (base?.width ?: fill?.width ?: 1050).toFloat(), 66f)
        )
        val sourceLeft = configured.left.coerceAtLeast(0f)
        val sourceTop = configured.top.coerceAtLeast(0f)
        val sourceWidth = (configured.right - configured.left).coerceAtLeast(0f)
        val sourceHeight = (configured.bottom - configured.top).coerceAtLeast(0f)
        if (sourceWidth <= 0f || sourceHeight <= 0f) return
        val gaugeRect = RectF(
            gaugeOrigin.x,
            gaugeY,
            gaugeOrigin.x + sourceWidth,
            gaugeY + sourceHeight
        )
        val source = Rect(
            sourceLeft.toInt(),
            sourceTop.toInt(),
            (sourceLeft + sourceWidth).toInt(),
            (sourceTop + sourceHeight).toInt()
        )
        if (base != null) activeSkin.draw(c, OpenTaikoAsset.GAUGE_BASE, gaugeRect, source)
        if (fill != null) {
            val visible = (sourceWidth * viewEngine.gauge.coerceIn(0.0, 100.0) / 100.0).toInt()
            if (visible > 0) {
                activeSkin.draw(
                    c,
                    OpenTaikoAsset.GAUGE,
                    RectF(gaugeOrigin.x, gaugeY, gaugeOrigin.x + visible, gaugeY + sourceHeight),
                    Rect(source.left, source.top, source.left + visible, source.bottom)
                )
            }
        }
        val soul = activeSkin.bitmap(OpenTaikoAsset.GAUGE_SOUL)
        if (soul != null) {
            val soulPoint = activeSkin.config.point("Gauge_Soul_X")
            val soulY = activeSkin.config.point("Gauge_Soul_Y").x
            val frameHeight = soul.height / 2
            activeSkin.draw(c, OpenTaikoAsset.GAUGE_SOUL,
                RectF(soulPoint.x, soulY, soulPoint.x + soul.width, soulY + frameHeight),
                Rect(0, 0, soul.width, frameHeight))
        }
        pText.textAlign = Paint.Align.CENTER
    }

    /** 良 / 可 / 不可 / 連打 counters (user-facing feature). */
    private fun drawJudgeCounts(c: Canvas) {
        if (!showJudgeCountsF) return
        if (skin != null) {
            if (drawOpenTaikoJudgeMeter(c, skin!!)) return
        }
        val x = 64f; val y = 110f; val w = 132f; val h = 62f; val gap = 10f
        val rows = listOf(
            Triple("良", PERFECT_TXT, viewEngine.countPerfect),
            Triple("可", GOOD_TXT, viewEngine.countGood),
            Triple("不可", BAD_TXT, viewEngine.countBad),
            Triple("連打", GOLD, viewEngine.countRollHits)
        )
        for ((i, row) in rows.withIndex()) {
            val left = x + i * (w + gap)
            rect.set(left, y, left + w, y + h)
            p.color = UiTheme.alpha(UiTheme.Surface, 235)
            c.drawRoundRect(rect, 13f, 13f, p)
            pStroke.strokeWidth = 2f
            pStroke.color = UiTheme.alpha(row.second, 160)
            c.drawRoundRect(rect, 13f, 13f, pStroke)
            pText.textAlign = Paint.Align.LEFT
            pText.textSize = 18f
            pText.color = row.second
            c.drawText(row.first, left + 14f, y + 23f, pText)
            pText.textAlign = Paint.Align.RIGHT
            pText.textSize = 25f
            pText.color = UiTheme.Ink
            c.drawText(judgeCountMemos[i].of(row.third), left + w - 14f, y + 47f, pText)
        }
        pText.textAlign = Paint.Align.CENTER
    }

    /** OpenTaiko's Judge_Meter plus its native small/large digit strip. */
    private fun drawOpenTaikoJudgeMeter(c: Canvas, activeSkin: OpenTaikoSkin): Boolean {
        if (activeSkin.bitmap(OpenTaikoAsset.GAME_JUDGE_METER) == null ||
            activeSkin.bitmap(OpenTaikoAsset.RESULT_NUMBER) == null
        ) return false
        val origin = activeSkin.config.point("Game_Judge_Meter", default = SkinPoint(0f, 540f))
        if (!activeSkin.drawNative(c, OpenTaikoAsset.GAME_JUDGE_METER, origin.x, origin.y)) return false

        val intervalX = activeSkin.config.decimal("Result_Number_Interval", 33f)
        val intervalY = activeSkin.config.decimal("Result_Number_Interval", 0f, 1)
        fun point(key: String, fallback: SkinPoint): SkinPoint =
            activeSkin.config.point(key, default = fallback)

        drawOpenTaikoNumber(
            c, activeSkin, viewEngine.countPerfect,
            point("Game_Judge_Meter_Perfect", SkinPoint(153f, 741f)),
            intervalX, intervalY
        )
        drawOpenTaikoNumber(
            c, activeSkin, viewEngine.countGood,
            point("Game_Judge_Meter_Good", SkinPoint(153f, 798f)),
            intervalX, intervalY
        )
        drawOpenTaikoNumber(
            c, activeSkin, viewEngine.countBad,
            point("Game_Judge_Meter_Miss", SkinPoint(153f, 855f)),
            intervalX, intervalY
        )
        drawOpenTaikoNumber(
            c, activeSkin, viewEngine.countRollHits,
            point("Game_Judge_Meter_Roll", SkinPoint(153f, 951f)),
            intervalX, intervalY
        )

        val total = viewEngine.countPerfect + viewEngine.countGood + viewEngine.countBad
        val hitRate = if (total == 0) 0 else round(100.0 * (viewEngine.countPerfect + viewEngine.countGood) / total).toInt()
        val perfectRate = if (total == 0) 0 else round(100.0 * viewEngine.countPerfect / total).toInt()
        val goodRate = if (total == 0) 0 else round(100.0 * viewEngine.countGood / total).toInt()
        val badRate = if (total == 0) 0 else round(100.0 * viewEngine.countBad / total).toInt()
        drawOpenTaikoNumber(
            c, activeSkin, hitRate,
            point("Game_Judge_Meter_HitRate", SkinPoint(309f, 654f)),
            intervalX, intervalY, large = true
        )
        drawOpenTaikoNumber(
            c, activeSkin, perfectRate,
            point("Game_Judge_Meter_PerfectRate", SkinPoint(309f, 741f)),
            intervalX, intervalY, percent = true
        )
        drawOpenTaikoNumber(
            c, activeSkin, goodRate,
            point("Game_Judge_Meter_GoodRate", SkinPoint(309f, 798f)),
            intervalX, intervalY, percent = true
        )
        drawOpenTaikoNumber(
            c, activeSkin, badRate,
            point("Game_Judge_Meter_MissRate", SkinPoint(309f, 855f)),
            intervalX, intervalY, percent = true
        )
        return true
    }

    /** Draws the exact OpenTaiko Result_Number strip using bottom-left anchors. */
    private fun drawOpenTaikoNumber(
        c: Canvas,
        activeSkin: OpenTaikoSkin,
        number: Int,
        anchor: SkinPoint,
        intervalX: Float,
        intervalY: Float,
        large: Boolean = false,
        percent: Boolean = false
    ) {
        val image = activeSkin.bitmap(OpenTaikoAsset.RESULT_NUMBER) ?: return
        val cellWidth = image.width / 11f
        val cellHeight = image.height / 2f
        val stepX = intervalX * if (large) 1.27f else 1f
        val stepY = intervalY * if (large) 1.27f else 1f
        val sourceTop = if (large) cellHeight else 0f

        fun drawDigit(digit: Int, x: Float, y: Float): Boolean {
            val sourceLeft = (digit * cellWidth).toInt()
            val sourceRight = ((digit + 1) * cellWidth).toInt().coerceAtMost(image.width)
            scratchRectF.set(x, y, x + cellWidth, y + cellHeight)
            scratchRect.set(sourceLeft, sourceTop.toInt(), sourceRight, (sourceTop + cellHeight).toInt())
            return sourceRight > sourceLeft && activeSkin.draw(
                c,
                OpenTaikoAsset.RESULT_NUMBER,
                scratchRectF,
                scratchRect
            )
        }

        if (percent) drawDigit(10, anchor.x + stepX * 3f, anchor.y + stepY * 3f)
        number.coerceAtLeast(0).toString().reversed().forEachIndexed { index, character ->
            val digit = character - '0'
            val offset = index - 1.5f
            drawDigit(digit, anchor.x - stepX * offset, anchor.y - stepY * offset)
        }
    }

    /** OpenTaiko's seven-character score string: leading positions are blank. */
    private fun drawOpenTaikoScore(c: Canvas, activeSkin: OpenTaikoSkin): Boolean {
        val image = activeSkin.bitmap(OpenTaikoAsset.TAIKO_SCORE) ?: return false
        val size = activeSkin.config.point(
            "Game_Score_Size",
            default = SkinPoint(image.width / 10f, image.height.toFloat())
        )
        val origin = skinCoordinate(activeSkin, "Game_Score_X", "Game_Score_Y", SkinPoint(38f, 344f))
        val padding = activeSkin.config.decimal("Game_Score_Padding", size.x)
        val sourceCellWidth = image.width / 10f
        var drawn = false
        scoreMemo.of(viewEngine.score).forEachIndexed { index, character ->
            if (character in '0'..'9') {
                val digit = character - '0'
                val sourceLeft = (digit * sourceCellWidth).toInt()
                val sourceRight = ((digit + 1) * sourceCellWidth).toInt().coerceAtMost(image.width)
                if (sourceRight > sourceLeft) {
                    scratchRectF.set(
                        origin.x + index * padding,
                        origin.y - size.y,
                        origin.x + index * padding + size.x,
                        origin.y
                    )
                    scratchRect.set(sourceLeft, 0, sourceRight, image.height)
                    drawn = activeSkin.draw(
                        c,
                        OpenTaikoAsset.TAIKO_SCORE,
                        scratchRectF,
                        scratchRect
                    ) || drawn
                }
            }
        }
        return drawn
    }

    private fun drawScore(c: Canvas) {
        if (skin != null) {
            if (drawOpenTaikoScore(c, skin!!)) return
        }
        pText.textAlign = Paint.Align.RIGHT
        pText.textSize = 16f
        pText.color = UiTheme.Muted
        c.drawText("SCORE", VW - 150f, 34f, pText)
        pText.textSize = 46f
        pText.color = UiTheme.Ink
        c.drawText(scoreFallbackMemo.of(viewEngine.score), VW - 150f, 78f, pText)
        pText.textAlign = Paint.Align.CENTER
        // pause button
        val bx = VW - 70f
        p.color = UiTheme.SurfaceRaised
        c.drawCircle(bx, 58f, 34f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.Rule
        c.drawCircle(bx, 58f, 34f, pStroke)
        p.color = UiTheme.Cyan
        c.drawRoundRect(RectF(bx - 13f, 44f, bx - 5f, 72f), 3f, 3f, p)
        c.drawRoundRect(RectF(bx + 5f, 44f, bx + 13f, 72f), 3f, 3f, p)
    }

    /** OpenTaiko CAct演奏パネル文字列.tTagDict: the canonical genre colours
     *  used to tint the gameplay genre panel. */
    private val panelGenreColors = mapOf(
        "アニメ" to 0xFFFFA0FF.toInt(), "Anime" to 0xFFFFA0FF.toInt(), // (253,145,208)
        "クラシック" to 0xFFECB414.toInt(), "Classical" to 0xFFECB414.toInt(), // (221,172,4)
        "バラエティ" to 0xFF30E458.toInt(), "Variety" to 0xFF30E458.toInt(), // (32,218,56)
        "どうよう" to 0xFFFEC010.toInt(), "キッズ" to 0xFFFEC010.toInt(), // (254,191,3)
        "Children & Folk" to 0xFFFEC010.toInt(),
        "ボーカロイド" to 0xFFC0C8E0.toInt(), "VOCALOID" to 0xFFC0C8E0.toInt(),
        "Vocaloid" to 0xFFC0C8E0.toInt(), // (204,207,222)
        "ゲームミュージック" to 0xFFC082F0.toInt(), "ゲームバラエティ" to 0xFFC082F0.toInt(),
        "Game Music" to 0xFFC082F0.toInt(), // (205,138,237)
        "J-POP" to 0xFF40C8E0.toInt(), "POP" to 0xFF40C8E0.toInt(), // (68,192,209)
        "ナムコオリジナル" to 0xFFFF461C.toInt(), // (255,70,28)
        "OpenTaikoオリジナル" to 0xFFF8E828.toInt(), "OpenTaiko Original" to 0xFFF8E828.toInt(), // (249,255,40)
        "ポップス" to 0xFF40C8E0.toInt(), // (68,192,209)
        "太鼓タワー" to 0xFFFEC010.toInt(), "Taiko Towers" to 0xFFFEC010.toInt(),
        "段位道場" to 0xFF2A78A0.toInt(), // (42,122,169)
    )

    private fun panelGenreColor(genre: String?): Int =
        panelGenreColors[genre] ?: 0xFFE8609C.toInt()

    private fun drawSongInfo(c: Canvas, t: Double) {
        if (skin != null) {
            val titleX = skin.config.decimal("Game_MusicName_X", VW - 30f)
            val titleY = skin.config.decimal("Game_MusicName_Y", 36f)
            val titleSize = skin.config.decimal("Game_MusicName_FontSize", 32f)
            val maxWidth = skin.config.decimal("Game_MusicName_MaxWidth", 960f)
            pText.textAlign = Paint.Align.RIGHT
            pText.textSize = titleSize
            pText.color = Color.WHITE
            c.drawText(titleFitMemo.of(song.title, maxWidth, titleSize) { fitText(song.title, maxWidth, pText) }, titleX, titleY, pText)
            // OpenTaiko CAct演奏パネル文字列: the genre panel sprite is tinted
            // with the genre's canonical color and the genre text sits centred
            // on it (Game_GenreText_Offset), white with a black outline.
            val genre = song.genre?.takeIf { it.isNotBlank() }
            if (genre != null) {
                val genreX = skin.config.decimal("Game_Genre_X", 1523f)
                val genreY = skin.config.decimal("Game_Genre_Y", 105f)
                val template = skin.bitmap(OpenTaikoAsset.GENRE_TEMPLATE)
                if (template != null) {
                    skin.drawTinted(c, OpenTaikoAsset.GENRE_TEMPLATE,
                        RectF(genreX, genreY, genreX + template.width, genreY + template.height),
                        panelGenreColor(genre))
                }
                val offset = skin.config.point("Game_GenreText_Offset", default = SkinPoint(218f, 35f))
                pText.textAlign = Paint.Align.CENTER
                pText.textSize = skin.config.decimal("Game_GenreText_FontSize", 18f)
                pStroke.strokeWidth = 2.5f
                pStroke.color = Color.BLACK
                c.drawText(genre, genreX + offset.x, genreY + offset.y, pStroke)
                pText.color = Color.WHITE
                c.drawText(genre, genreX + offset.x, genreY + offset.y, pText)
            }
            pText.textAlign = Paint.Align.CENTER
            return
        }
        pText.textAlign = Paint.Align.LEFT
        rect.set(48f, 864f, 514f, 1034f)
        p.color = UiTheme.alpha(UiTheme.Surface, 225)
        c.drawRoundRect(rect, 16f, 16f, p)
        p.color = UiTheme.Vermilion
        c.drawRect(48f, 864f, 54f, 1034f, p)
        pText.textSize = 27f
        pText.color = UiTheme.Ink
        c.drawText(song.title, 76f, 930f, pText)
        pText.textSize = 18f
        pText.color = UiTheme.Muted
        c.drawText(course.course.displayName + "  ★" + course.level, 76f, 966f, pText)
        if (course.hasBranch) {
            pText.textSize = 15f
            pText.color = UiTheme.Gold
            c.drawText("分岐あり", 76f, 997f, pText)
        }
        pText.textAlign = Paint.Align.CENTER
        val lastT = maxOf(
            1.0,
            course.chartEndTimeMs,
            viewEngine.activeChartEndMs,
        )
        val prog = (t / maxOf(1.0, lastT)).coerceIn(0.0, 1.0)
        rect.set(590f, VH - 34f, VW - 500f, VH - 22f)
        p.color = UiTheme.SurfaceStrong
        c.drawRoundRect(rect, 6f, 6f, p)
        rect.set(590f, VH - 34f, 590f + ((VW - 1090f) * prog).toFloat(), VH - 22f)
        p.color = if (viewEngine.gogo) UiTheme.Gold else UiTheme.Cyan
        c.drawRoundRect(rect, 6f, 6f, p)
    }

    /** OpenTaiko emits #LYRIC at the cursor and keeps it until the next lyric. */
    private fun drawLyric(c: Canvas, t: Double) {
        val lyric = course.lyrics.asSequence()
            .filter { it.timeMs <= t && viewEngine.isBranchEventActive(it.branch, it.segmentIndex) }
            .lastOrNull() ?: return
        if (lyric.text.isEmpty()) return
        val x = skin?.config?.decimal("Game_Lyric_X", VW / 2f) ?: (VW / 2f)
        val y = skin?.config?.decimal("Game_Lyric_Y", VH - 45f) ?: (VH - 45f)
        val size = skin?.config?.decimal("Game_Lyric_FontSize", 32f) ?: 32f
        val maxWidth = skin?.config?.decimal("Game_Lyric_MaxWidth", VW - 160f) ?: (VW - 160f)
        pText.textAlign = Paint.Align.CENTER
        pText.textSize = size.coerceAtLeast(1f)
        pText.color = Color.WHITE
        val text = lyricFitMemo.of(lyric.text, maxWidth, size.coerceAtLeast(1f)) { fitText(lyric.text, maxWidth, pText) }
        pText.setShadowLayer(6f, 2f, 3f, Color.BLACK)
        c.drawText(text, x, y, pText)
        pText.clearShadowLayer()
    }

    private fun fitText(value: String, maxWidth: Float, paint: Paint): String {
        if (value.isEmpty() || paint.measureText(value) <= maxWidth) return value
        val ellipsis = "…"
        var end = value.length
        while (end > 0 && paint.measureText(value, 0, end) + paint.measureText(ellipsis) > maxWidth) end--
        return if (end == 0) ellipsis else value.substring(0, end) + ellipsis
    }

    private fun drawJudgeFx(c: Canvas, t: Double) {
        if (skin != null) {
            drawOpenTaikoJudgeFx(c)
            return
        }
        val el = (SystemClock.elapsedRealtime().toDouble() - judgeFxTime)
        if (judgeFx != null && el < 380) {
            val j = judgeFx!!
            val colr = when (j) {
                Judge.PERFECT -> PERFECT_TXT
                Judge.GOOD -> GOOD_TXT
                Judge.BAD -> BAD_TXT
            }
            val label = when (j) {
                Judge.PERFECT -> "良"
                Judge.GOOD -> "可"
                Judge.BAD -> "不可"
            }
            val prog = el / 380.0
            val a = (255 * (1 - prog)).toInt()
            val fxX = JUDGE_X + judgeOffsetX + 134f
            val fxY = LANE_Y + judgeOffsetY - 170f
            pText.textSize = (54 + 12 * (1 - prog)).toFloat()
            pText.color = UiTheme.alpha(colr, a)
            pStroke.strokeWidth = 6f
            pStroke.color = UiTheme.alpha(colr, a)
            c.drawCircle(fxX, fxY, 42f + (prog * 22f).toFloat(), pStroke)
            c.drawText(label, fxX, fxY + 18f, pText)
        }
    }

    private fun drawOpenTaikoJudgeFx(c: Canvas) {
        val elapsed = SystemClock.elapsedRealtime().toDouble() - judgeFxTime
        val judge = judgeFx ?: return
        if (elapsed >= 380.0) return
        val row = when (judge) {
            Judge.PERFECT -> 0
            Judge.GOOD -> 1
            Judge.BAD -> 2
        }
        val alpha = (255.0 * (1.0 - elapsed / 380.0)).toInt().coerceIn(0, 255)
        val x = skinJudge.x
        val y = skinJudge.y
        // Cell size follows OpenTaiko's Tx.Judge convention (height/5 rows,
        // full sprite width per cell) with a Game_Judge_Size override.
        val judgeImage = skin?.bitmap(OpenTaikoAsset.GAME_JUDGE)
        val cellW = skin?.config?.decimal("Game_Judge_Size",
            (judgeImage?.width?.toFloat() ?: 135f), 0)?.coerceAtLeast(1f) ?: 135f
        val cellH = skin?.config?.decimal("Game_Judge_Size",
            (judgeImage?.height?.toFloat() ?: 450f) / 5f, 1)?.coerceAtLeast(1f) ?: 90f
        if (judgeImage != null && skin?.drawCell(c, OpenTaikoAsset.GAME_JUDGE, 0, row,
                cellW.toInt(), cellH.toInt(),
                RectF(x, y, x + cellW, y + cellH), alpha) != true) {
            pText.textAlign = Paint.Align.LEFT
            pText.textSize = 32f
            pText.color = Color.argb(alpha, 255, 255, 255)
            c.drawText(when (judge) {
                Judge.PERFECT -> "良"
                Judge.GOOD -> "可"
                Judge.BAD -> "不可"
            }, x, y + 34f, pText)
            pText.textAlign = Paint.Align.CENTER
        }
    }

    private fun drawCombo(c: Canvas) {
        if (viewEngine.combo < 5) return
        if (skin != null) {
            if (drawOpenTaikoCombo(c, skin!!)) return
            pText.textAlign = Paint.Align.CENTER
            pText.textSize = 68f
            pText.color = if (viewEngine.gogo) Color.rgb(255, 220, 94) else Color.WHITE
            c.drawText(viewEngine.combo.toString(), renderJudgeX() + 260f, renderLaneY() - 160f, pText)
            pText.textSize = 18f
            pText.color = Color.WHITE
            c.drawText("コンボ", renderJudgeX() + 260f, renderLaneY() - 128f, pText)
            return
        }
        if (viewEngine.combo != lastCombo) {
            comboScale = 1.25f
            lastCombo = viewEngine.combo
        }
        comboScale += (1f - comboScale) * 0.25f
        val cx = JUDGE_X + judgeOffsetX + 264f
        val cy = LANE_Y + judgeOffsetY - 188f
        c.save()
        c.scale(comboScale, comboScale, cx, cy)
        rect.set(cx - 110f, cy - 68f, cx + 110f, cy + 52f)
        p.color = UiTheme.alpha(UiTheme.SurfaceRaised, 235)
        c.drawRoundRect(rect, 18f, 18f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.alpha(if (viewEngine.gogo) GOLD else UiTheme.Cyan, 180)
        c.drawRoundRect(rect, 18f, 18f, pStroke)
        pText.textSize = 70f
        pText.color = if (viewEngine.gogo) GOLD else UiTheme.Ink
        val txt = "${viewEngine.combo}"
        c.drawText(txt, cx, cy, pText)
        pText.textSize = 15f
        pText.color = UiTheme.Muted
        c.drawText("COMBO", cx, cy + 31f, pText)
        c.restore()
    }

    /** OpenTaiko CAct演奏Combo共通: native sprite cells with its right-anchored layout. */
    private fun drawOpenTaikoCombo(c: Canvas, activeSkin: OpenTaikoSkin): Boolean {
        val value = viewEngine.combo.coerceAtLeast(1)
        val digitText = comboTextMemo.of(value)
        val digitRev = comboRevMemo.of(value)
        val digitCount = digitText.length
        val paddingValues = activeSkin.config.numberList("Game_Taiko_Combo_Padding")
        val pad0 = paddingValues.getOrNull(0) ?: 51f
        val pad1 = paddingValues.getOrNull(1) ?: pad0
        val pad2 = paddingValues.getOrNull(2) ?: pad1
        val combo = skinCoordinate(activeSkin, "Game_Taiko_Combo_X", "Game_Taiko_Combo_Y", SkinPoint(401f, 401f))
        val comboEx = skinCoordinate(activeSkin, "Game_Taiko_Combo_Ex_X", "Game_Taiko_Combo_Ex_Y", SkinPoint(401f, 411f))
        val comboEx4 = skinCoordinate(activeSkin, "Game_Taiko_Combo_Ex4_X", "Game_Taiko_Combo_Ex4_Y", SkinPoint(401f, 404f))
        val layout = when {
            digitCount == 1 -> ComboLayout(combo.x, combo.y, pad0, "Game_Taiko_Combo_Size", 0)
            digitCount == 2 -> ComboLayout(combo.x + pad0 / 2f, combo.y, pad0, "Game_Taiko_Combo_Size", 0)
            digitCount == 3 -> ComboLayout(comboEx.x + pad1, comboEx.y, pad1, "Game_Taiko_Combo_Size_Ex", 1)
            digitCount == 4 -> ComboLayout(comboEx4.x + pad2 / 2f + pad2, comboEx.y, pad2, "Game_Taiko_Combo_Size_Ex", 2)
            else -> {
                val rightDigit = if (digitCount % 2 == 0) digitCount / 2 - 1 else (digitCount - 1) / 2
                val evenOffset = if (digitCount % 2 == 0) pad2 / 2f else 0f
                ComboLayout(comboEx4.x + evenOffset + pad2 * rightDigit, comboEx.y, pad2, "Game_Taiko_Combo_Size_Ex", 2)
            }
        }
        val selectedAsset = when {
            digitCount <= 2 && value < 50 -> OpenTaikoAsset.TAIKO_COMBO
            digitCount <= 2 -> OpenTaikoAsset.TAIKO_COMBO_MIDIUM
            value >= 300 -> OpenTaikoAsset.TAIKO_COMBO_HUGE
            else -> OpenTaikoAsset.TAIKO_COMBO_BIG
        }
        val image = activeSkin.bitmap(selectedAsset) ?: activeSkin.bitmap(OpenTaikoAsset.TAIKO_COMBO) ?: return false
        val size = activeSkin.config.point(layout.sizeKey, default = SkinPoint(60f, 72f))
        val scaleRatio = activeSkin.config.decimal("Game_Taiko_Combo_Scale", 1f, layout.scaleIndex)
        val destinationWidth = size.x * scaleRatio
        val destinationHeight = size.y * scaleRatio
        val sourceCellWidth = image.width / 10f
        var drawn = false
        digitRev.forEachIndexed { index, character ->
            val digit = character - '0'
            val sourceLeft = (digit * sourceCellWidth).toInt()
            val sourceRight = ((digit + 1) * sourceCellWidth).toInt().coerceAtMost(image.width)
            if (sourceRight > sourceLeft) {
                scratchRectF.set(
                    layout.rightX - layout.padding * index - destinationWidth / 2f,
                    layout.y - destinationHeight,
                    layout.rightX - layout.padding * index + destinationWidth / 2f,
                    layout.y
                )
                scratchRect.set(sourceLeft, 0, sourceRight, image.height)
                drawn = activeSkin.draw(
                    c,
                    selectedAsset.takeIf { activeSkin.bitmap(it) != null } ?: OpenTaikoAsset.TAIKO_COMBO,
                    scratchRectF,
                    scratchRect
                ) || drawn
            }
        }
        val comboText = activeSkin.bitmap(OpenTaikoAsset.TAIKO_COMBO_TEXT)
        if (comboText != null) {
            val textPoint = skinCoordinate(activeSkin, "Game_Taiko_Combo_Text_X", "Game_Taiko_Combo_Text_Y", SkinPoint(402f, 447f))
            drawn = activeSkin.drawNative(
                c,
                OpenTaikoAsset.TAIKO_COMBO_TEXT,
                textPoint.x - comboText.width / 2f,
                textPoint.y - comboText.height
            ) || drawn
        }
        return drawn
    }

    private data class ComboLayout(
        val rightX: Float,
        val y: Float,
        val padding: Float,
        val sizeKey: String,
        val scaleIndex: Int
    )

    private fun drawBranch(c: Canvas) {
        if (!course.hasBranch) return
        if (skin != null) {
            val label = when (viewEngine.currentBranch) { 0 -> "普通"; 1 -> "玄人"; else -> "達人" }
            pText.textAlign = Paint.Align.CENTER
            pText.textSize = 26f
            pText.color = when (viewEngine.currentBranch) {
                0 -> Color.WHITE
                1 -> Color.rgb(255, 220, 94)
                else -> Color.rgb(255, 115, 80)
            }
            c.drawText(label, VW / 2f, 74f, pText)
            return
        }
        val labelX = VW / 2f
        rect.set(labelX - 116f, 24f, labelX + 116f, 82f)
        p.color = UiTheme.alpha(UiTheme.SurfaceRaised, 225)
        c.drawRoundRect(rect, 18f, 18f, p)
        pStroke.strokeWidth = 2f
        val label = when (viewEngine.currentBranch) { 0 -> "普通"; 1 -> "玄人"; else -> "達人" }
        val colr = when (viewEngine.currentBranch) { 0 -> UiTheme.Cyan; 1 -> UiTheme.Gold; else -> UiTheme.Vermilion }
        pStroke.color = UiTheme.alpha(colr, 170)
        c.drawRoundRect(rect, 18f, 18f, pStroke)
        pText.textSize = 27f
        pText.color = colr
        c.drawText(label, labelX, 62f, pText)
    }

    private fun drawAuto(c: Canvas) {
        if (skin != null) {
            val point = skin.config.point("Game_Taiko_ModIcons", default = SkinPoint(120f, 354f))
            val x = point.x + 315f + judgeOffsetX
            val y = point.y + 45f + judgeOffsetY
            if (skin.drawNative(c, OpenTaikoAsset.GAME_AUTO, x, y)) return
        }
        pText.textSize = 16f
        pText.color = UiTheme.alpha(UiTheme.Cyan, 190)
        c.drawText("AUTO PLAY", 1280f, 972f, pText)
    }

    private fun drawPauseMenu(c: Canvas) {
        if (skin != null) {
            val activeSkin = skin!!
            val menuTitle = activeSkin.config.point(
                "PopupMenu_Menu_Title",
                default = SkinPoint(690f, 60f)
            )
            activeSkin.drawNative(c, OpenTaikoAsset.MENU_TITLE, menuTitle.x, menuTitle.y)

            val title = activeSkin.config.point(
                "PopupMenu_Title",
                default = SkinPoint(810f, 66f)
            )
            val itemOrigin = activeSkin.config.point(
                "PopupMenu_MenuItem_Name",
                default = SkinPoint(720f, 115f)
            )
            val rowMove = activeSkin.config.point(
                "PopupMenu_Move",
                default = SkinPoint(0f, 48f)
            )
            val highlightOrigin = activeSkin.config.point(
                "PopupMenu_Menu_Highlight",
                default = SkinPoint(720f, 69f)
            )
            val fontSize = activeSkin.config.decimal("PopupMenu_Font_Size", 27f)

            pText.textAlign = Paint.Align.LEFT
            pText.textSize = fontSize
            pText.color = Color.WHITE
            c.drawText("ポーズ", title.x, title.y - pText.fontMetrics.ascent, pText)

            pauseBtnRects.clear()
            val highlight = activeSkin.bitmap(OpenTaikoAsset.MENU_HIGHLIGHT)
            if (highlight != null && highlight.width >= 2 && highlight.height > 0) {
                val halfWidth = highlight.width / 2
                val y = highlightOrigin.y + rowMove.y * (menuIdx + 1)
                val left = highlightOrigin.x + rowMove.x * (menuIdx + 1)
                activeSkin.draw(
                    c,
                    OpenTaikoAsset.MENU_HIGHLIGHT,
                    RectF(left, y, left + halfWidth, y + highlight.height),
                    Rect(0, 0, halfWidth, highlight.height)
                )
                val middleSource = Rect(halfWidth / 2, 0, halfWidth + halfWidth / 2, highlight.height)
                var middleX = left + halfWidth
                repeat(16) {
                    activeSkin.draw(
                        c,
                        OpenTaikoAsset.MENU_HIGHLIGHT,
                        RectF(middleX, y, middleX + halfWidth, y + highlight.height),
                        middleSource
                    )
                    middleX += halfWidth
                }
                activeSkin.draw(
                    c,
                    OpenTaikoAsset.MENU_HIGHLIGHT,
                    RectF(middleX, y, middleX + halfWidth, y + highlight.height),
                    Rect(halfWidth, 0, highlight.width, highlight.height)
                )
            }

            for ((i, label) in pauseButtons.withIndex()) {
                val itemX = itemOrigin.x + rowMove.x * i
                val itemY = itemOrigin.y + rowMove.y * i
                pText.color = Color.WHITE
                c.drawText(label, itemX, itemY - pText.fontMetrics.ascent, pText)
                rect.set(itemX - 30f, itemY - 10f, itemX + 432f, itemY + 48f)
                pauseBtnRects.add(RectF(rect))
            }
            return
        }
        p.color = UiTheme.alpha(UiTheme.Background, 218)
        c.drawRect(0f, 0f, VW, VH, p)
        rect.set(VW / 2f - 390f, 136f, VW / 2f + 390f, 850f)
        p.color = UiTheme.Surface
        c.drawRoundRect(rect, 28f, 28f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.Rule
        c.drawRoundRect(rect, 28f, 28f, pStroke)
        pText.textSize = 15f
        pText.color = UiTheme.Cyan
        c.drawText("PLAY MENU", VW / 2f, 202f, pText)
        pText.textSize = 52f
        pText.color = UiTheme.Ink
        c.drawText("一時停止", VW / 2f, 276f, pText)
        pauseBtnRects.clear()
        pText.textSize = 25f
        var y = 360f
        for ((i, label) in pauseButtons.withIndex()) {
            rect.set(VW / 2 - 300f, y, VW / 2 + 300f, y + 86f)
            p.color = if (i == menuIdx) UiTheme.SurfaceStrong else UiTheme.BackgroundRaised
            c.drawRoundRect(rect, 16f, 16f, p)
            pStroke.strokeWidth = 2f
            pStroke.color = UiTheme.alpha(if (i == menuIdx) UiTheme.Cyan else UiTheme.Rule, 220)
            c.drawRoundRect(rect, 16f, 16f, pStroke)
            pText.color = if (i == menuIdx) UiTheme.Ink else UiTheme.Muted
            c.drawText(label, VW / 2f, y + 55f, pText)
            pauseBtnRects.add(RectF(rect))
            y += 112f
        }
    }

    // ================= input =================

    override fun onTouchEvent(ev: MotionEvent): Boolean {
        val vx = (ev.x - offX) / scale
        val vy = (ev.y - offY) / scale
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val pi = ev.actionIndex
                handleTap(
                    vxFor(ev, pi),
                    vyFor(ev, pi),
                    allowPause = pauseControlCanTrigger(ev.actionMasked)
                )
            }
            MotionEvent.ACTION_UP -> performClick()
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    private fun vxFor(ev: MotionEvent, i: Int): Float = (ev.getX(i) - offX) / scale
    private fun vyFor(ev: MotionEvent, i: Int): Float = (ev.getY(i) - offY) / scale

    private fun handleTap(vx: Float, vy: Float, allowPause: Boolean) {
        if (paused) {
            for ((i, r) in pauseBtnRects.withIndex()) {
                if (r.contains(vx, vy)) { menuIdx = i; activatePauseMenu(); return }
            }
            return
        }
        // pause button
        if (allowPause && abs(vx - (VW - 70f)) < 60f && abs(vy - 60f) < 60f) {
            pause(true)
            return
        }
        if (!running) return
        val partner = engine2
        if (partner != null) {
            // Two drums: the left half drives P1, the right half drives P2.
            if (vx < VW / 2f) {
                tap(drumLayoutP1.faceIsDon(vx, vy), eng = engine, fxLayout = drumLayoutP1, touchX = vx)
            } else {
                tap(drumLayoutP2.faceIsDon(vx, vy), eng = partner, fxLayout = drumLayoutP2, touchX = vx)
            }
            return
        }
        val don = drumLayout.faceIsDon(vx, vy)
        tap(don, touchX = vx)
    }

    private fun tap(
        don: Boolean,
        eventTimeMs: Double? = null,
        fromReplay: Boolean = false,
        eng: GameEngine = engine,
        fxLayout: DrumLayout = drumLayout,
        touchX: Float? = null
    ) {
        if (replay != null && !fromReplay) return
        val t = eventTimeMs ?: songTime()
        if (!fromReplay && recordsReplay && recordedReplay.size < ReplayRecords.MAX_EVENTS) {
            recordedReplay.add(ReplayEvent(t, don, if (eng == engine2) 1 else 0))
        }
        audio.playSe(don)
        val now = SystemClock.elapsedRealtime().toDouble()
        if (don) hitFxDon = now else hitFxKat = now
        // Touch side drives which half of the judge drum flashes; inputs
        // without a position (keyboard, replay) light both halves.
        when (touchX?.let { it <= fxLayout.cx }) {
            true -> if (don) hitFxDonL = now else hitFxKatL = now
            false -> if (don) hitFxDonR = now else hitFxKatR = now
            null -> {
                if (don) { hitFxDonL = now; hitFxDonR = now } else { hitFxKatL = now; hitFxKatR = now }
            }
        }
        val j = eng.tap(t, don)
        if (j != null) {
            judgeFx = j; judgeFxTime = SystemClock.elapsedRealtime().toDouble()
            if (j != Judge.BAD) audio.playSe(true) // small layering
        }
        // Combo milestone chime, independently volume-controlled (Daijiro コンボ音量).
        if (eng.combo > 0 && eng.combo % 50 == 0) audio.playComboSe(eng.combo)
        spawnHitParticles(don, fxLayout)
    }

    private class Particle(
        var x: Float, var y: Float,
        var vx: Float, var vy: Float,
        val born: Long, val color: Int, val radius: Float
    )

    private fun spawnHitParticles(don: Boolean, layout: DrumLayout = drumLayout) {
        val count = effectiveParticleCount
        if (count <= 0) return
        val color = if (don) 0xFFE63C28.toInt() else 0xFF2FA8DC.toInt()
        repeat(count) {
            val angle = kotlin.random.Random.nextDouble() * 2.0 * Math.PI
            val speed = 0.35 + kotlin.random.Random.nextDouble() * 0.45
            hitParticles.add(Particle(
                x = layout.cx,
                y = layout.cy,
                vx = (Math.cos(angle) * speed).toFloat(),
                vy = (Math.sin(angle) * speed).toFloat(),
                born = SystemClock.elapsedRealtime(),
                color = color,
                radius = 5f + kotlin.random.Random.nextFloat() * 5f
            ))
        }
        if (hitParticles.size > 120) hitParticles.subList(0, hitParticles.size - 120).clear()
    }

    private fun drawHitParticles(c: Canvas) {
        if (hitParticles.isEmpty()) return
        val now = SystemClock.elapsedRealtime()
        val lifeMs = 420f
        val dt = if (lastParticleFrameMs in 1 until now) (now - lastParticleFrameMs).coerceAtMost(50L).toFloat() else 16f
        val iter = hitParticles.iterator()
        while (iter.hasNext()) {
            val pt = iter.next()
            val age = (now - pt.born).toFloat()
            if (age > lifeMs) { iter.remove(); continue }
            pt.x += pt.vx * dt
            pt.y += pt.vy * dt
            pt.vy += 0.0012f * dt
            p.color = UiTheme.alpha(pt.color, (255 * (1f - age / lifeMs)).toInt().coerceIn(0, 255))
            c.drawCircle(pt.x, pt.y, pt.radius, p)
        }
        lastParticleFrameMs = now
    }

    override fun onKeyDown(keyCode: Int, ev: KeyEvent?): Boolean {
        // BlueStacks keyboard: F/D = don, J/K = kat; Esc/Back = pause
        when (keyCode) {
            KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_F, KeyEvent.KEYCODE_DPAD_LEFT -> { if (!paused) tap(true); return true }
            KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_K, KeyEvent.KEYCODE_DPAD_RIGHT -> { if (!paused) tap(false); return true }
            KeyEvent.KEYCODE_DPAD_UP -> {
                if (paused) {
                    menuIdx = (menuIdx - 1 + pauseButtons.size) % pauseButtons.size
                    updateContentDescription()
                    return true
                }
            }
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                if (paused) {
                    menuIdx = (menuIdx + 1) % pauseButtons.size
                    updateContentDescription()
                    return true
                }
            }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_DPAD_CENTER -> { if (paused) { activatePauseMenu() } else pause(true); return true }
            KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> { pause(true); return true }
        }
        return super.onKeyDown(keyCode, ev)
    }

    fun pause(byUser: Boolean) {
        if (paused) return
        paused = true
        menuIdx = 0
        pausedAtReal = SystemClock.elapsedRealtime()
        audio.pause()
        updateContentDescription()
    }

    /** Freeze gameplay after a decoder failure so no silent scored run continues. */
    fun handleAudioPlaybackFailure() {
        if (!running || resultSent) return
        audioStartPending = false
        audioReady = false
        pause(byUser = false)
    }

    /** Explicitly continue the already-paused run as an unrecorded practice run. */
    fun continueWithoutAudio() {
        if (!running || resultSent) return
        practiceMode = true
        onPracticeModeChanged()
        audioReady = false
        audioStartPending = false
        if (paused) resumeGame() else updateContentDescription()
        scheduleFrame()
    }

    fun resumeGame() {
        if (!paused) return
        val now = SystemClock.elapsedRealtime()
        if (pausedAtReal > 0L) pausedAccumulatedMs += now - pausedAtReal
        pausedAtReal = 0L
        paused = false
        updateContentDescription()
        if (!audioStartPending) audio.resumeSong()
    }

    /** Handle the Activity back action without leaving a paused game inert. */
    fun handleBackPress() {
        if (paused) resumeGame() else pause(true)
    }

    private fun activatePauseMenu() {
        when (menuIdx) {
            0 -> resumeGame()
            1 -> { restart() }
            2 -> { running = false; audio.releaseSong(); post { onExit() } }
        }
    }

    fun restart() {
        startGame()
    }

    fun cleanup() {
        running = false
        Choreographer.getInstance().removeFrameCallback(this)
        frameScheduled = false
        stopAudioStartThread()
        audio.releaseSong()
        bgPattern?.recycle()
        bgPattern = null
    }
}

/** A second finger must never turn an ordinary gameplay touch into a pause. */
internal fun pauseControlCanTrigger(actionMasked: Int): Boolean =
    actionMasked == MotionEvent.ACTION_DOWN

internal const val DAN_FAILURE_FX_MS = 1400L
internal const val TOWER_FLOORS = 10

/** Current tower floor (1..floors) from the hit ratio. */
internal fun towerFloorOf(hitRatio: Double, floors: Int = TOWER_FLOORS): Int =
    (kotlin.math.floor(hitRatio * floors).toInt() + 1).coerceIn(1, floors)

/** Distinct subtle tint per floor so the climb reads on the background. */
internal fun towerFloorTint(floor: Int): Int = when (((floor - 1).mod(5))) {
    0 -> 0xFF8E2E3C.toInt()
    1 -> 0xFF2E5E8E.toInt()
    2 -> 0xFF2E8E57.toInt()
    3 -> 0xFF8E7A2E.toInt()
    else -> 0xFF6A2E8E.toInt()
}

/** Squash factor for the bounce motion: peaks at the hit instant, decays to 1. */
internal fun drumBounceFactor(elapsedMs: Float, flashMs: Int): Float {
    if (flashMs <= 0 || elapsedMs < 0f || elapsedMs >= flashMs) return 1f
    return 1f + 0.15f * (1f - elapsedMs / flashMs)
}

/** Bottom touch drum, placed in the empty field below the lane like Daijiro 3.
 *  Geometry, images and flash timing are all skin-configurable (GameConfig.ini,
 *  TjaPocket_Drum_* keys); the defaults follow Daijiro 3's 中 size on a 1080p field. */
internal data class DrumLayout(
    val cx: Float,
    val cy: Float,
    val bodyR: Float,
    val faceR: Float,
    val flashMs: Int = 120,
    val image: String? = null,
    val faceImage: String? = null,
    val donFlashImage: String? = null,
    val kaFlashImage: String? = null,
    /** Daijiro 太鼓の動き: bounce (squash), flash (overlay only), none (static). */
    val motion: String = "flash",
    /** Daijiro パーティクル: none / few / normal hit-burst count. */
    val particles: String = "normal"
) {
    val particleCount: Int
        get() = when (particles) {
            "none" -> 0
            "few" -> 6
            else -> 12
        }
    /** The face is DON; every other point of the screen is the KA rim. */
    fun faceIsDon(vx: Float, vy: Float): Boolean {
        val dx = vx - cx
        val dy = vy - cy
        return dx * dx + dy * dy <= faceR * faceR
    }

    companion object {
        // Daijiro 3 exact geometry, circle-fitted from its sample-song capture:
        // face center at (49.94% width, 95.22% height — center just above the
        // bottom edge), white face r=39.03% of height, thin dark outline out
        // to 40.11%. X follows the field width, Y and radii the height.
        fun relative(fieldW: Float, fieldH: Float): DrumLayout = DrumLayout(
            cx = fieldW * 0.4994f,
            cy = fieldH * 0.9522f,
            bodyR = fieldH * 0.4011f,
            faceR = fieldH * 0.3903f
        )

        val DEFAULT = relative(1920f, 1080f)

        fun fromSkin(config: OpenTaikoSkinConfig?, fieldW: Float = 1920f, fieldH: Float = 1080f): DrumLayout {
            val fallback = relative(fieldW, fieldH)
            if (config == null) return fallback
            val bodyR = config.decimal("TjaPocket_Drum_BodyR", fallback.bodyR).coerceAtLeast(60f)
            return DrumLayout(
                cx = config.decimal("TjaPocket_Drum_X", fallback.cx),
                cy = config.decimal("TjaPocket_Drum_Y", fallback.cy),
                bodyR = bodyR,
                faceR = config.decimal("TjaPocket_Drum_FaceR", fallback.faceR)
                    .coerceIn(30f, bodyR),
                flashMs = config.integer("TjaPocket_Drum_FlashMs", DEFAULT.flashMs).coerceAtLeast(1),
                image = config.value("TjaPocket_Drum_Image").ifEmpty { null },
                faceImage = config.value("TjaPocket_Drum_FaceImage").ifEmpty { null },
                donFlashImage = config.value("TjaPocket_Drum_DonImage").ifEmpty { null },
                kaFlashImage = config.value("TjaPocket_Drum_KaImage").ifEmpty { null },
                motion = when (config.value("TjaPocket_Drum_Motion").trim()
                    .lowercase(java.util.Locale.ROOT)) {
                    "bounce" -> "bounce"
                    "none" -> "none"
                    else -> "flash"
                },
                particles = when (config.value("TjaPocket_Drum_Particles").trim()
                    .lowercase(java.util.Locale.ROOT)) {
                    "none" -> "none"
                    "few" -> "few"
                    else -> "normal"
                }
            )
        }
    }
}

