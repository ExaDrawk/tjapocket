package com.drawk.tjapocket.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.os.SystemClock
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
import com.drawk.tjapocket.core.TjaCourse
import com.drawk.tjapocket.core.TjaNote
import com.drawk.tjapocket.core.TjaSong
import com.drawk.tjapocket.data.Prefs
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.min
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
    private val onExit: () -> Unit
) : SurfaceView(context), SurfaceHolder.Callback, Choreographer.FrameCallback {

    // ------- virtual canvas -------
    companion object {
        const val VW = 1920f
        const val VH = 1080f
        const val JUDGE_X = 560f
        const val LANE_Y = 560f
        const val SPAWN_X = 2000f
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

    private var running = false
    private var scale = 1f; private var offX = 0f; private var offY = 0f
    private var paused = false
    private var resultSent = false

    // fx state
    private var judgeFx: Judge? = null
    private var judgeFxTime = -1e9
    private var hitFxDon = -1e9
    private var hitFxKat = -1e9
    private var comboScale = 1f
    private var lastCombo = 0
    private var balloonPopFx = -1e9

    // pause menu
    private var menuIdx = 0
    private val pauseButtons = listOf("つづける", "はじめから", "もどる")
    private var pauseBtnRects = ArrayList<RectF>()

    // paints (reused, zero alloc per frame)
    private val p = Paint(Paint.ANTI_ALIAS_FLAG)
    private val pStroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val pText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
        textAlign = Paint.Align.CENTER
    }
    private val rect = RectF()
    private val path = Path()

    // input cooldown for roll ticks handled in engine
    private var lastTapMs = 0.0

    private var startTimeReal = 0L
    private var leadInEnd = 0.0

    init {
        holder.addCallback(this)
        setFocusable(true)
        setFocusableInTouchMode(true)
        contentDescription = "演奏画面。左半分がカッ、右半分がドン"
    }

    fun startGame() {
        engine.start()
        paused = false
        resultSent = false
        judgeFx = null
        judgeFxTime = -1e9
        hitFxDon = -1e9; hitFxKat = -1e9
        balloonPopFx = -1e9
        lastCombo = 0; comboScale = 1f
        startTimeReal = SystemClock.elapsedRealtime()
        running = true
        if (audioReady) {
            val firstNote = course.notes.firstOrNull()?.timeMs ?: 0.0
            val delay = if (firstNote < 2500) 2200.0 else 200.0
            Thread {
                try { Thread.sleep(delay.toLong()); audio.startSong(0.0) } catch (e: Exception) {}
            }.start()
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    /** set by MainActivity before startGame */
    var audioReady = false

    // ---- clock: audio-anchored with lead-in ----
    private fun songTime(): Double {
        if (audio.isPlaying) return audio.songTime()
        val real = (SystemClock.elapsedRealtime() - startTimeReal).toDouble()
        // before audio starts, run a virtual clock from -leadin to 0
        val firstNote = course.notes.firstOrNull()?.timeMs ?: 0.0
        val delay = if (firstNote < 2500) 2200.0 else 200.0
        val virtual = real - delay
        return virtual
    }

    override fun surfaceCreated(holder: SurfaceHolder) {}
    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        scale = min(width / VW, height / VH)
        offX = (width - VW * scale) / 2f
        offY = (height - VH * scale) / 2f
    }
    override fun surfaceDestroyed(holder: SurfaceHolder) {}

    override fun doFrame(frameTimeNanos: Long) {
        if (!running) return
        val t = songTime()
        if (!paused) {
            engine.update(t)
            if (engine.finished && !resultSent && t > 0) {
                resultSent = true
                post { onFinish(engine.result()) }
            }
        }
        val holder = holder
        if (!holder.surface.isValid) { Choreographer.getInstance().postFrameCallback(this); return }
        val c = try { holder.lockCanvas() } catch (e: Exception) { null }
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
        Choreographer.getInstance().postFrameCallback(this)
    }

    // ================= drawing =================

    private fun drawFrame(c: Canvas, t: Double) {
        drawBackground(c, t)
        drawGauge(c)
        drawJudgeCounts(c)
        drawScore(c)
        drawSongInfo(c, t)
        drawLaneAndNotes(c, t)
        drawDrum(c)
        drawInputLegend(c)
        drawJudgeFx(c, t)
        drawCombo(c)
        drawBranch(c)
        drawBalloonFx(c, t)
        if (prefs.autoPlay) drawAuto(c)
        if (paused) drawPauseMenu(c)
    }

    private fun drawBackground(c: Canvas, t: Double) {
        p.shader = LinearGradient(0f, 0f, 0f, VH, BG_TOP, BG_BOTTOM, Shader.TileMode.CLAMP)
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

    private fun drawLane(c: Canvas) {
        rect.set(JUDGE_X - 18f, LANE_Y - 122f, SPAWN_X, LANE_Y + 122f)
        p.color = UiTheme.alpha(Color.BLACK, 90)
        c.drawRoundRect(rect, 24f, 24f, p)
        rect.set(JUDGE_X - 10f, LANE_Y - 112f, SPAWN_X, LANE_Y + 112f)
        p.color = UiTheme.Surface
        c.drawRoundRect(rect, 18f, 18f, p)
        p.color = UiTheme.alpha(UiTheme.Vermilion, 28)
        c.drawRect(JUDGE_X, LANE_Y - 104f, SPAWN_X, LANE_Y - 100f, p)
        p.color = UiTheme.alpha(UiTheme.Cyan, 28)
        c.drawRect(JUDGE_X, LANE_Y + 100f, SPAWN_X, LANE_Y + 104f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.Rule
        c.drawRoundRect(rect, 18f, 18f, pStroke)
        pStroke.strokeWidth = 1f
        pStroke.color = UiTheme.alpha(UiTheme.Ink, 20)
        c.drawLine(JUDGE_X, LANE_Y, SPAWN_X, LANE_Y, pStroke)
    }

    private fun noteX(n: TjaNote, t: Double): Float {
        val bpm = n.bpm.takeIf { it > 0.0 } ?: song.bpm
        var pxPerBeat = PX_PER_BEAT * prefs.scrollSpeed * n.scroll * prefs.playbackSpeed
        if (n.hb) pxPerBeat *= (bpm / 120.0).toFloat()
        if (n.jp) {
            // position by beat (JPOSSCROLL): use time-based bpm conversion
            val nowBeat = t * bpm / 60000.0
            val noteBeat = n.timeMs * bpm / 60000.0
            return JUDGE_X + ((noteBeat - nowBeat) * pxPerBeat).toFloat()
        }
        return JUDGE_X + ((n.timeMs - t) / 1000.0 * pxPerBeat * bpm / 60.0).toFloat()
    }

    private fun drawLaneAndNotes(c: Canvas, t: Double) {
        drawLane(c)
        // bar lines
        pStroke.strokeWidth = 2f
        for (bar in course.bars) {
            if (!bar.visible) continue
            val x = JUDGE_X + ((bar.timeMs - t) / 1000.0 * PX_PER_BEAT * prefs.scrollSpeed * song.bpm / 60.0).toFloat()
            if (x < JUDGE_X - 8f || x > SPAWN_X) continue
            pStroke.color = UiTheme.alpha(UiTheme.Ink, 90)
            c.drawLine(x, LANE_Y - 110f, x, LANE_Y + 110f, pStroke)
        }
        // GOGO is a lane state, not a full-screen flash.
        if (engine.gogo) {
            p.color = UiTheme.alpha(UiTheme.Gold, 18)
            c.drawRect(JUDGE_X, LANE_Y - 104f, SPAWN_X, LANE_Y + 104f, p)
            p.color = UiTheme.alpha(UiTheme.Gold, 150)
            c.drawRect(JUDGE_X, LANE_Y - 104f, SPAWN_X, LANE_Y - 100f, p)
        }

        val visible = engine.visibleNotes(t - 500, t + 6000)
        for ((idx, n) in visible) {
            val st = engine.stateOf(idx)
            val x = noteX(n, t)
            if (n.type.isRoll) {
                drawRoll(c, n, t, st != com.drawk.tjapocket.core.NoteState.PENDING)
                continue
            }
            if (n.type == NoteType.ADLIB) continue
            // notes before judge already judged: fade out quickly
            if (x < JUDGE_X - 40 && st != com.drawk.tjapocket.core.NoteState.PENDING) continue
            var alpha = 255
            if (n.sudden && x > JUDGE_X + 700) {
                alpha = ((255) * min(1.0, (SPAWN_X - x) / 500.0)).toInt().coerceIn(0, 255)
            }
            drawNote(c, n.type, x, LANE_Y, alpha)
        }
        // judge frame on top
        drawJudgeFrame(c)
    }

    private fun drawNote(c: Canvas, type: NoteType, x: Float, y: Float, alpha: Int) {
        val big = type.big
        val r = if (big) NOTE_R_BIG else NOTE_R
        when (type) {
            NoteType.DON, NoteType.DON_BIG -> {
                drawDrumNote(c, x, y, r, DON_RED, DON_RED_D, alpha)
            }
            NoteType.KAT, NoteType.KAT_BIG -> {
                drawDrumNote(c, x, y, r, KAT_BLUE, KAT_BLUE_D, alpha)
                pStroke.strokeWidth = 10f
                pStroke.color = UiTheme.alpha(UiTheme.Gold, alpha)
                c.drawCircle(x, y, r * 0.62f, pStroke)
            }
            else -> {}
        }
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
        val x = JUDGE_X; val y = LANE_Y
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
        val x = 300f; val y = LANE_Y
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
        p.shader = RadialGradient(x - r * 0.28f, y - r * 0.35f, r * 1.2f,
            UiTheme.alpha(UiTheme.Ink, 100), UiTheme.SurfaceStrong, Shader.TileMode.CLAMP)
        c.drawCircle(x, y, r - 12f, p)
        p.shader = null
        pStroke.strokeWidth = 8f
        pStroke.color = if (hitDon) UiTheme.Vermilion else UiTheme.CyanDeep
        c.drawArc(RectF(x - r + 12f, y - r + 12f, x + r - 12f, y + r - 12f), 205f, 130f, false, pStroke)
        pStroke.color = if (hitKat) UiTheme.Gold else UiTheme.Cyan
        c.drawArc(RectF(x - r + 12f, y - r + 12f, x + r - 12f, y + r - 12f), 25f, 130f, false, pStroke)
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

    private fun drawInputLegend(c: Canvas) {
        val top = 938f
        val bottom = 1016f
        rect.set(610f, top, 872f, bottom)
        p.color = UiTheme.alpha(UiTheme.Surface, 220)
        c.drawRoundRect(rect, 15f, 15f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.alpha(UiTheme.Cyan, 180)
        c.drawRoundRect(rect, 15f, 15f, pStroke)
        rect.set(896f, top, 1158f, bottom)
        p.color = UiTheme.alpha(UiTheme.Surface, 220)
        c.drawRoundRect(rect, 15f, 15f, p)
        pStroke.color = UiTheme.alpha(UiTheme.Vermilion, 190)
        c.drawRoundRect(rect, 15f, 15f, pStroke)
        pText.textAlign = Paint.Align.LEFT
        pText.textSize = 22f
        pText.color = UiTheme.Cyan
        c.drawText("KAT", 638f, 972f, pText)
        pText.textSize = 14f
        pText.color = UiTheme.Muted
        c.drawText("左半分", 638f, 996f, pText)
        pText.textSize = 22f
        pText.color = UiTheme.Vermilion
        c.drawText("DON", 924f, 972f, pText)
        pText.textSize = 14f
        pText.color = UiTheme.Muted
        c.drawText("右半分", 924f, 996f, pText)
        pText.textAlign = Paint.Align.CENTER
    }

    private fun drawRoll(c: Canvas, n: TjaNote, t: Double, done: Boolean) {
        val x1 = noteX(n, t)
        val bpm = n.bpm.takeIf { it > 0.0 } ?: song.bpm
        var pxPerBeat = PX_PER_BEAT * prefs.scrollSpeed * n.scroll * prefs.playbackSpeed
        if (n.hb) pxPerBeat *= (bpm / 120.0).toFloat()
        val endX = JUDGE_X + ((n.endTimeMs - t) / 1000.0 * pxPerBeat * bpm / 60.0).toFloat()
        val x2 = if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA) x1 + NOTE_R * 2 else endX
        val y = LANE_Y
        val col = when (n.type) {
            NoteType.ROLL_BIG -> ROLL_Y
            NoteType.BALLOON, NoteType.KUSUDAMA -> BALLOON_PINK
            else -> ROLL_Y
        }
        val h = if (n.type.big) 40f else 34f
        if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA) {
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
            rect.set(min(x1, JUDGE_X), y - h, maxOf(x1 + 18f, x2), y + h)
            p.color = UiTheme.alpha(col, if (done) 65 else 235)
            c.drawRoundRect(rect, h, h, p)
            pStroke.strokeWidth = 4f
            pStroke.color = UiTheme.alpha(UiTheme.Ink, if (done) 50 else 190)
            c.drawRoundRect(rect, h, h, pStroke)
            p.color = UiTheme.alpha(UiTheme.Ink, if (done) 30 else 120)
            var sx = x1 - 60f
            while (sx < maxOf(x1 + 18f, x2)) {
                if (sx > JUDGE_X - 40) c.drawRect(sx, y - h + 7f, sx + 9f, y + h - 7f, p)
                sx += 42f
            }
        }
    }

    private fun drawGauge(c: Canvas) {
        val x = 64f; val y = 62f; val w = 610f; val h = 28f
        pText.textSize = 27f
        pText.textAlign = Paint.Align.LEFT
        pText.color = GOLD
        c.drawText("魂", x, y - 7f, pText)
        rect.set(x + 58f, y - h, x + 58f + w, y)
        p.color = UiTheme.SurfaceStrong
        c.drawRoundRect(rect, h / 2, h / 2, p)
        val clear = engine.gauge >= 80.0
        val g = (engine.gauge / 100.0 * w).toFloat()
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
        c.drawText("${engine.gauge.toInt()}%", x + 58f + w - 12f, y - 5f, pText)
        pText.textAlign = Paint.Align.CENTER
    }

    /** 良 / 可 / 不可 / 連打 counters (user-facing feature). */
    private fun drawJudgeCounts(c: Canvas) {
        if (!prefs.showJudgeCounts) return
        val x = 64f; val y = 110f; val w = 132f; val h = 62f; val gap = 10f
        val rows = listOf(
            Triple("良", PERFECT_TXT, engine.countPerfect),
            Triple("可", GOOD_TXT, engine.countGood),
            Triple("不可", BAD_TXT, engine.countBad),
            Triple("連打", GOLD, engine.countRollHits)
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
            c.drawText(row.third.toString(), left + w - 14f, y + 47f, pText)
        }
        pText.textAlign = Paint.Align.CENTER
    }

    private fun drawScore(c: Canvas) {
        pText.textAlign = Paint.Align.RIGHT
        pText.textSize = 16f
        pText.color = UiTheme.Muted
        c.drawText("SCORE", VW - 150f, 34f, pText)
        pText.textSize = 46f
        pText.color = UiTheme.Ink
        c.drawText("%07d".format(engine.score), VW - 150f, 78f, pText)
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

    private fun drawSongInfo(c: Canvas, t: Double) {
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
        val lastT = engine.activeNotes.maxOfOrNull { maxOf(it.timeMs, it.endTimeMs) } ?: 1.0
        val prog = (t / maxOf(1.0, lastT)).coerceIn(0.0, 1.0)
        rect.set(590f, VH - 34f, VW - 500f, VH - 22f)
        p.color = UiTheme.SurfaceStrong
        c.drawRoundRect(rect, 6f, 6f, p)
        rect.set(590f, VH - 34f, 590f + ((VW - 1090f) * prog).toFloat(), VH - 22f)
        p.color = if (engine.gogo) UiTheme.Gold else UiTheme.Cyan
        c.drawRoundRect(rect, 6f, 6f, p)
    }

    private fun drawJudgeFx(c: Canvas, t: Double) {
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
            val fxX = JUDGE_X + 134f
            val fxY = LANE_Y - 170f
            pText.textSize = (54 + 12 * (1 - prog)).toFloat()
            pText.color = UiTheme.alpha(colr, a)
            pStroke.strokeWidth = 6f
            pStroke.color = UiTheme.alpha(colr, a)
            c.drawCircle(fxX, fxY, 42f + (prog * 22f).toFloat(), pStroke)
            c.drawText(label, fxX, fxY + 18f, pText)
        }
    }

    private fun drawCombo(c: Canvas) {
        if (engine.combo < 5) return
        if (engine.combo != lastCombo) {
            comboScale = 1.25f
            lastCombo = engine.combo
        }
        comboScale += (1f - comboScale) * 0.25f
        val cx = JUDGE_X + 264f
        val cy = LANE_Y - 188f
        c.save()
        c.scale(comboScale, comboScale, cx, cy)
        rect.set(cx - 110f, cy - 68f, cx + 110f, cy + 52f)
        p.color = UiTheme.alpha(UiTheme.SurfaceRaised, 235)
        c.drawRoundRect(rect, 18f, 18f, p)
        pStroke.strokeWidth = 2f
        pStroke.color = UiTheme.alpha(if (engine.gogo) GOLD else UiTheme.Cyan, 180)
        c.drawRoundRect(rect, 18f, 18f, pStroke)
        pText.textSize = 70f
        pText.color = if (engine.gogo) GOLD else UiTheme.Ink
        val txt = "${engine.combo}"
        c.drawText(txt, cx, cy, pText)
        pText.textSize = 15f
        pText.color = UiTheme.Muted
        c.drawText("COMBO", cx, cy + 31f, pText)
        c.restore()
    }

    private fun drawBranch(c: Canvas) {
        if (!course.hasBranch) return
        val labelX = VW / 2f
        rect.set(labelX - 116f, 24f, labelX + 116f, 82f)
        p.color = UiTheme.alpha(UiTheme.SurfaceRaised, 225)
        c.drawRoundRect(rect, 18f, 18f, p)
        pStroke.strokeWidth = 2f
        val label = when (engine.currentBranch) { 0 -> "普通"; 1 -> "玄人"; else -> "達人" }
        val colr = when (engine.currentBranch) { 0 -> UiTheme.Cyan; 1 -> UiTheme.Gold; else -> UiTheme.Vermilion }
        pStroke.color = UiTheme.alpha(colr, 170)
        c.drawRoundRect(rect, 18f, 18f, pStroke)
        pText.textSize = 27f
        pText.color = colr
        c.drawText(label, labelX, 62f, pText)
    }

    private fun drawBalloonFx(c: Canvas, t: Double) {
        val el = SystemClock.elapsedRealtime().toDouble() - balloonPopFx
        if (el < 500) {
            val a = (255 * (1 - el / 500)).toInt()
            pText.textSize = (60 + el * 0.15).toFloat()
            pText.color = UiTheme.alpha(BALLOON_PINK, a)
            c.drawText("割れ!", JUDGE_X + 20f, LANE_Y - 220f, pText)
        }
    }

    private fun drawAuto(c: Canvas) {
        pText.textSize = 16f
        pText.color = UiTheme.alpha(UiTheme.Cyan, 190)
        c.drawText("AUTO PLAY", 1280f, 972f, pText)
    }

    private fun drawPauseMenu(c: Canvas) {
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

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(ev: MotionEvent): Boolean {
        val vx = (ev.x - offX) / scale
        val vy = (ev.y - offY) / scale
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val pi = ev.actionIndex
                handleTap(vxFor(ev, pi), vyFor(ev, pi))
            }
        }
        return true
    }

    private fun vxFor(ev: MotionEvent, i: Int): Float = (ev.getX(i) - offX) / scale
    private fun vyFor(ev: MotionEvent, i: Int): Float = (ev.getY(i) - offY) / scale

    private fun handleTap(vx: Float, vy: Float) {
        if (paused) {
            for ((i, r) in pauseBtnRects.withIndex()) {
                if (r.contains(vx, vy)) { menuIdx = i; activatePauseMenu(); return }
            }
            return
        }
        // pause button
        if (abs(vx - (VW - 70f)) < 60f && abs(vy - 60f) < 60f) { pause(true); return }
        if (!running) return
        val don = vx > VW * 0.5f
        tap(don)
    }

    private fun tap(don: Boolean) {
        val t = songTime()
        audio.playSe(don)
        if (don) hitFxDon = SystemClock.elapsedRealtime().toDouble() else hitFxKat = SystemClock.elapsedRealtime().toDouble()
        val j = engine.tap(t, don)
        if (j != null) {
            judgeFx = j; judgeFxTime = SystemClock.elapsedRealtime().toDouble()
            if (j != Judge.BAD) audio.playSe(true) // small layering
        }
    }

    override fun onKeyDown(keyCode: Int, ev: KeyEvent?): Boolean {
        // BlueStacks keyboard: F/D = don, J/K = kat; Esc/Back = pause
        when (keyCode) {
            KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_F, KeyEvent.KEYCODE_DPAD_LEFT -> { if (!paused) tap(true); return true }
            KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_K, KeyEvent.KEYCODE_DPAD_RIGHT -> { if (!paused) tap(false); return true }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_DPAD_CENTER -> { if (paused) { activatePauseMenu() } else pause(true); return true }
            KeyEvent.KEYCODE_BACK -> { pause(true); return true }
        }
        return super.onKeyDown(keyCode, ev)
    }

    fun pause(byUser: Boolean) {
        if (paused) return
        paused = true
        audio.pause()
    }

    fun resumeGame() {
        if (!paused) return
        paused = false
        audio.resumeSong()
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
        audio.releaseSong()
    }
}
