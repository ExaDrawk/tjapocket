package com.drawk.tjapocket.native

import android.content.Context
import android.content.SharedPreferences
import android.view.KeyEvent
import androidx.core.content.edit
import androidx.core.graphics.withTranslation

/**
 * The default keys of the four drum areas, indexed by the drum area (the same
 * index as [TouchDrumView]'s kind and [keyKind]): 0 = left face (Don, F),
 * 1 = right face (Don, J), 2 = left rim (Ka, D), 3 = right rim (Ka, K).
 * This is OpenTaiko's default 1P DFJK layout; it is the only default table.
 */
internal val DEFAULT_PAD_KEY_CODES = intArrayOf(
    KeyEvent.KEYCODE_F, KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_K,
)

/** Device controls are independent of the skin and the fitted game viewport. */
internal object NativePlayerPreferences {
    val profileLabels = listOf("称号", "段位", "プレイヤー名")
    private val profileDefaults by lazy { NativeBridge.nativePlayerProfileDefaults().toList() }
    fun profile(context: Context): List<String> = profileOf(prefs(context), profileDefaults)
    /** Reads the three profile slots. A stored empty title stays empty. */
    internal fun profileOf(prefs: SharedPreferences, defaults: List<String>): List<String> =
        defaults.mapIndexed { index, default -> prefs.getString("profile-$index", default) ?: default }
    fun syncProfile(context: Context) {
        val values = profile(context)
        NativeBridge.nativeSetPlayerProfile(values[0], values[1], values[2])
        syncDanBest(context)
    }

    /**
     * Loads the native dan best/grade records once per process and imports the
     * legacy `dan-best` status map (chart path -> DanResult) so saves made by
     * older builds keep their dan.
     */
    private var danBestLoaded = false
    private fun syncDanBest(context: Context) {
        if (danBestLoaded) return
        danBestLoaded = true
        val legacy = org.json.JSONObject()
        context.getSharedPreferences("dan-best", Context.MODE_PRIVATE).all.forEach { (key, value) ->
            if (value is Int) {
                // "<chart path>\u0000<course>" -> the stored DanResult (1..3).
                val path = key.substringBefore('\u0000')
                legacy.put(path, value)
            }
        }
        val path = java.io.File(context.filesDir, "save/dan-best.tsv").absolutePath
        runCatching { NativeBridge.nativeInitializeDanBest(path, legacy.toString()) }
    }
    fun saveProfile(context: Context, values: List<String>) {
        storeProfile(prefs(context), values)
        syncProfile(context)
    }
    /** Writes the three profile slots; the title may be empty. */
    internal fun storeProfile(prefs: SharedPreferences, values: List<String>) {
        require(values.size == 3 && values.all { it.length <= 32 && it.none(Char::isISOControl) })
        prefs.edit {
            values.forEachIndexed { index, value -> putString("profile-$index", value) }
        }
    }
    private fun prefs(context: Context) = context.getSharedPreferences("player-controls", Context.MODE_PRIVATE)
    fun number(context: Context, key: String, default: Int, min: Int, max: Int) =
        prefs(context).getInt(key, default).coerceIn(min, max)
    fun save(context: Context, key: String, value: Int) = prefs(context).edit { putInt(key, value) }
    /** OpenTaiko 0.7.0.7 `RollsPerSec` default (`OpenTaiko/src/Common/CConfigIni.cs:855`). The Rust engine holds the same value. */
    const val OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC = 15
    /** OpenTaiko 0.7.0.7 `BalloonHitsPerSec` default (`CConfigIni.cs:856`). The Rust engine holds the same value. */
    const val OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC = 30
    /** OpenTaiko's option range for both (`CConfigOptionBuilder.cs:260-261`): -1 uncapped, 0 none, 1..1000 per second. */
    const val PER_SEC_MIN = -1
    const val PER_SEC_MAX = 1000
    /** Debug launch values are checked, not clamped, so a bad extra fails at its source. */
    fun checkedPerSec(value: Int): Int {
        require(value in PER_SEC_MIN..PER_SEC_MAX) { "per-second value $value is outside $PER_SEC_MIN..$PER_SEC_MAX" }
        return value
    }
    /** The settings row's caption: -1 and 0 are named, not shown as numbers. */
    private fun describePerSec(value: Int, none: String, unit: String): String = when (value) {
        -1 -> "無制限"
        0 -> none
        else -> "$value$unit"
    }
    fun describeRollsPerSec(value: Int): String = describePerSec(value, "連打しない", "回/秒")
    fun describeBalloonHitsPerSec(value: Int): String = describePerSec(value, "自動で打たない", "回/秒")
    fun rollsPerSec(context: Context) = number(context, "rolls-per-sec", defaultValue("rolls-per-sec"), PER_SEC_MIN, PER_SEC_MAX)
    fun balloonHitsPerSec(context: Context) = number(context, "balloon-hits-per-sec", defaultValue("balloon-hits-per-sec"), PER_SEC_MIN, PER_SEC_MAX)
    fun defaultValue(key: String): Int = when (key) {
        "music-volume" -> 60
        "effects-volume" -> 80
        "release-hit-distance-dp" -> 24
        "drum-size" -> 100
        "rolls-per-sec" -> OPEN_TAIKO_DEFAULT_ROLLS_PER_SEC
        "balloon-hits-per-sec" -> OPEN_TAIKO_DEFAULT_BALLOON_HITS_PER_SEC
        "note-offset-ms", "judge-offset", "drum-height" -> 0
        // OpenTaiko CConfigIni default BGAlpha.
        "movie-alpha" -> 100
        else -> error("Unknown slider: $key")
    }
    fun music(context: Context) = number(context, "music-volume", defaultValue("music-volume"), 0, 100)
    fun effects(context: Context) = number(context, "effects-volume", defaultValue("effects-volume"), 0, 100)
    fun noteOffset(context: Context) = number(context, "note-offset-ms", defaultValue("note-offset-ms"), -500, 500)
    fun judgeOffset(context: Context) = number(context, "judge-offset", defaultValue("judge-offset"), -250, 250)
    /** 0 keeps OpenTaiko's default: the skin's first notes/judges pack. */
    fun notesPack(context: Context) = number(context, "notes-pack", 0, 0, 999)
    fun judgesPack(context: Context) = number(context, "judges-pack", 0, 0, 999)
    fun size(context: Context) = number(context, "drum-size", defaultValue("drum-size"), 25, 300)
    fun height(context: Context) = number(context, "drum-height", defaultValue("drum-height"), -100, 200)
    fun judgeCountDisplay(context: Context) = number(context,"judge-count-display",0,0,1)==1
    fun nearest(context: Context) = number(context, "judge-nearest", 0, 0, 1) == 1
    fun singleBig(context: Context) = number(context, "big-single", 1, 0, 1) == 1
    fun releaseHit(context: Context) = number(context,"release-hit",0,0,1)==1
    fun releaseHitDistance(context: Context) = number(context,"release-hit-distance-dp",defaultValue("release-hit-distance-dp"),4,100)
    fun drumMotion(context: Context) = number(context, "drum-motion", 1, 0, 1) == 1
    /** OpenTaiko `AVI` (CConfigIni default: off). */
    fun movieDisplay(context: Context) = number(context, "movie-display", 0, 0, 1) == 1
    /** OpenTaiko `ClipDispType`: 0 off, 1 background, 2 window, 3 both (default 1). */
    fun movieClip(context: Context) = number(context, "movie-clip", 1, 0, 3)
    /** OpenTaiko `BGAlpha`: the lane background's opacity while a video shows (default 100). */
    fun movieAlpha(context: Context) = number(context, "movie-alpha", defaultValue("movie-alpha"), 0, 255)
    fun fixedBpm(context: Context): Float {
        val preferences=prefs(context)
        val value=if(preferences.contains("fixed-bpm-value")) preferences.getFloat("fixed-bpm-value",0f)
            else preferences.getInt("fixed-bpm",0).toFloat()
        return value.takeIf { it.isFinite() && (it==0f || it in 1f..2000f) } ?: 0f
    }
    fun trainingFixedScroll(context: Context) = prefs(context).getFloat("training-fixed-scroll",0f).takeIf { it.isFinite() && it in 0.1f..200f } ?: 0f
    fun saveFixedScrollMode(context: Context, bpm: Float, scroll: Float) {
        require(bpm.isFinite() && (bpm==0f || bpm in 1f..2000f) && scroll.isFinite() && (scroll == 0f || scroll in 0.1f..200f) && (bpm == 0f || scroll == 0f))
        prefs(context).edit { putFloat("fixed-bpm-value",bpm); putFloat("training-fixed-scroll",scroll) }
    }
    val scoreKeys = listOf("score-combo", "score-big", "score-gogo", "score-roll")
    fun scoreRule(context: Context, key: String) = number(context, key, 0, 0, 1) == 1
    fun scorePreset(context: Context, legacy: Boolean) {
        prefs(context).edit { scoreKeys.forEach { putInt(it, if (legacy) 1 else 0) } }
    }
    fun customJudge(context: Context) = number(context, "judge-custom", 0, 0, 1) == 1
    fun judgeWindows(context: Context) = intArrayOf(number(context,"judge-great",25,1,2000),number(context,"judge-good",75,1,2000),number(context,"judge-bad",108,1,2000))
    fun advancedSettings(context: Context): String {
        val windows=judgeWindows(context)
        val scoring = scoreKeys.joinToString("", prefix="\n") { "user_${it.replace('-', '_')}=${if (scoreRule(context,it)) 1 else 0}\n" }
        return scoring + "\nuser_judge_nearest=${if(nearest(context)) 1 else 0}\nuser_big_single=${if(singleBig(context)) 1 else 0}\nuser_fixed_bpm=${fixedBpm(context)}\nuser_training_fixed_scroll=${trainingFixedScroll(context)}\nuser_judge_custom=${if(customJudge(context)) 1 else 0}\nuser_judge_great=${windows[0]}\nuser_judge_good=${windows[1]}\nuser_judge_bad=${windows[2]}\n"
    }
    fun layoutSettings(context: Context, noteOffset: Int = noteOffset(context)): String {
        val options = PlayOptionPreferences.options(context).split(',')
        return "\n[TjaPocketPlayer]\nuser_music_volume=${music(context)}\nuser_effects_volume=${effects(context)}\nuser_note_offset_ms=$noteOffset\nuser_judge_offset=${judgeOffset(context)}\nuser_scroll_speed=${customSpeed(context,0) ?: 0f}\nuser_playback_rate=${customSpeed(context,9) ?: 0f}\nuser_auto_play=${options.getOrElse(8) { "0" }}\nuser_rolls_per_sec=${rollsPerSec(context)}\nuser_balloon_hits_per_sec=${balloonHitsPerSec(context)}\nuser_voice=${if (options.getOrElse(12) { "1" } != "0") "1" else "0"}\nuser_movie_display=${if (movieDisplay(context)) 1 else 0}\nuser_movie_clip=${movieClip(context)}\nuser_movie_alpha=${movieAlpha(context)}\n" + advancedSettings(context)
    }
    fun customSpeed(context: Context, index: Int): Float? = prefs(context).getFloat("custom-speed-$index",0f).takeIf {it.isFinite() && it>0f}
    fun saveCustomSpeed(context: Context, index: Int, value: Float?) {
        prefs(context).edit {
            if (value == null) remove("custom-speed-$index") else putFloat("custom-speed-$index",value)
        }
    }
    fun bindings(context: Context, pad: Int): List<Int> {
        val default = DEFAULT_PAD_KEY_CODES[pad]
        return prefs(context).getString("pad-$pad", default.toString()).orEmpty().split(',')
            .mapNotNull { it.toIntOrNull() }.filter { it > 0 }.distinct().take(4)
    }
    fun bind(context: Context, pad: Int, codes: List<Int>) {
        val clean = codes.filter { it > 0 }.distinct().take(4)
        prefs(context).edit {
            for (other in 0..3) if (other != pad) {
                putString("pad-$other", bindings(context, other).filter { it !in clean }.joinToString(","))
            }
            putString("pad-$pad", clean.joinToString(","))
        }
    }
    fun keyKind(context: Context, code: Int) = (0..3).firstOrNull { code in bindings(context, it) }
}

internal fun playerDrumGeometry(out: FloatArray, width: Int, height: Int, sizePercent: Int, heightPercent: Int): FloatArray {
    val w = width.coerceAtLeast(1).toFloat()
    val h = height.coerceAtLeast(1).toFloat()
    // Physical window units: FIT and STRETCH produce the same circle and hit area.
    val base = minOf(w, h * 16f / 9f)
    // The drum sits on the bottom edge and rises as a half circle, as the skin
    // places it (TjaPocketGameplay.ini: drum_cx=960, drum_cy=1030,
    // drum_radius=434.5 at 1920x1080; cy is h - 50 and the radius is
    // 1920 * 0.226302). The centre stays on screen so both the face (inside the
    // circle) and the rim (outside it) can always be touched, and the height
    // setting lifts it over the game.
    val radius = (base * 0.226302f * sizePercent.coerceIn(25, 300) / 100f)
        // At 300% the circle would swallow the whole window and leave no rim to
        // touch; 90% of the short side keeps a rim corner on screen.
        .coerceAtMost(minOf(w, h) * 0.9f)
    val margin = base * 0.0260417f
    val lift = base * heightPercent.coerceIn(-100, 200) / 100f
    out[0] = w / 2f
    out[1] = (h - margin - lift).coerceIn(0f, h)
    out[2] = radius
    out[3] = 0.22f; out[4] = 0.95f; out[5] = w; out[6] = h
    return out
}

/** One alpha for the whole drum: the user's opacity covers rim and face. */
internal fun touchDrumAlpha(opacity: Float): Int = (opacity.coerceIn(0f, 1f) * 255f).toInt() shl 24

/** The actual control and its settings preview share the same thin rim. */
internal fun drawPlayerDrum(canvas: android.graphics.Canvas, paint: android.graphics.Paint,
    cx: Float, cy: Float, rx: Float, ry: Float, opacity: Float, outlineOnly: Boolean = false) {
    val alpha = touchDrumAlpha(opacity)
    if (outlineOnly) {
        // The result keeps the same hit circle but shows only a thin rim, so the
        // translucent fill no longer dims the score and counts under it.
        paint.style = android.graphics.Paint.Style.STROKE
        paint.strokeWidth = 2f
        paint.color = alpha or 0x313131
        canvas.drawOval(cx-rx, cy-ry, cx+rx, cy+ry, paint)
        return
    }
    paint.style = android.graphics.Paint.Style.FILL
    paint.color = alpha or 0x313131
    canvas.drawOval(cx-rx, cy-ry, cx+rx, cy+ry, paint)
    paint.color = alpha or 0xFFFFFF
    val inner = 0.988f
    canvas.drawOval(cx-rx*inner, cy-ry*inner, cx+rx*inner, cy+ry*inner, paint)
}

internal class JudgeOffsetPreview(context: Context) : android.view.View(context) {
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val font = NativeChrome.font(context)
    // OpenTaiko Notes.png: column 0 is the target, column 1 the small Don.
    // Read only the selected skin/pack so another skin's art never leaks in.
    private val previewNotes=runCatching {
        val sheet=android.graphics.BitmapFactory.decodeFile(requireNotNull(selectedNotesSheet(context)).path)
            ?: return@runCatching emptyList()
        val cell=sheet.width/13
        if(cell<=0){sheet.recycle();return@runCatching emptyList()}
        listOf(0,1).map {column->
            android.graphics.Bitmap.createBitmap(sheet,column*cell,0,cell,cell)
        }.also {sheet.recycle()}
    }.getOrDefault(emptyList())
    private val judgeFrame=previewNotes.getOrNull(0)
    private val donNote=previewNotes.getOrNull(1)
    private val judgeDestination=android.graphics.RectF()
    override fun onDraw(canvas: android.graphics.Canvas) {
        val unit = width / 1280f
        val x = width * .5f
        val y = height * .42f
        val radius = judgeFrame?.let { minOf(height * .23f, it.width*unit/2) } ?: (height*.2f)
        paint.color = NativeChrome.INK; canvas.drawColor(paint.color)
        paint.color = 0xFFB8CED1.toInt(); paint.strokeWidth = 2f
        canvas.drawLine(0f, y, width.toFloat(), y, paint)
        val offset = NativePlayerPreferences.judgeOffset(context)
        paint.style=android.graphics.Paint.Style.FILL
        paint.color=android.graphics.Color.WHITE;paint.isFilterBitmap=true
        judgeDestination.set(x-radius,y-radius,x+radius,y+radius)
        judgeFrame?.let { canvas.drawBitmap(it,null,judgeDestination,paint) }
        val moved=x+offset*unit
        if(offset!=0){
            paint.color=NativeChrome.ACCENT;paint.strokeWidth=2f*resources.displayMetrics.density
            val arrowY=y+radius+8f*resources.displayMetrics.density
            canvas.drawLine(x,arrowY,moved,arrowY,paint)
            val direction=if(offset>0)1 else -1
            val tip=minOf(kotlin.math.abs(moved-x)*.4f,5f*resources.displayMetrics.density)
            canvas.drawLine(moved,arrowY,moved-direction*tip,arrowY-tip,paint)
            canvas.drawLine(moved,arrowY,moved-direction*tip,arrowY+tip,paint)
        }
        paint.style = android.graphics.Paint.Style.FILL
        paint.color=android.graphics.Color.WHITE
        judgeDestination.offset(moved-x,0f)
        donNote?.let { canvas.drawBitmap(it,null,judgeDestination,paint) }
        paint.typeface = font; paint.textSize = 11f * resources.displayMetrics.density * resources.configuration.fontScale
        paint.color = android.graphics.Color.WHITE; paint.textAlign = android.graphics.Paint.Align.CENTER
        canvas.drawText("${if (offset > 0) "+" else ""}${offset}px", moved, height*.92f, paint)
        contentDescription = NativeLanguage.format(context,"判定位置: %+d px。プラスで右へ移動",offset)
    }
}

internal class DrumControlPreview(context: Context) : android.view.View(context) {
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val geometry = FloatArray(7)
    override fun onDraw(canvas: android.graphics.Canvas) {
        val gap = 16f * resources.displayMetrics.density
        val w = width-gap*2
        val h = height-gap*2
        run {
            val left = gap
            val monitorW = minOf(w,h*16/9)
            val monitorH = minOf(h,w*9/16)
            canvas.withTranslation(left, gap) {
                canvas.clipRect(0f,0f,monitorW,monitorH)
                canvas.drawColor(android.graphics.Color.BLACK)
                paint.color = 0xFFD5ECEE.toInt()
                val stageH=monitorW*9/16
                canvas.drawRect(0f,(monitorH-stageH)/2,monitorW,(monitorH+stageH)/2,paint)
                playerDrumGeometry(geometry,monitorW.toInt(),monitorH.toInt(),NativePlayerPreferences.size(context),NativePlayerPreferences.height(context))
                drawPlayerDrum(canvas, paint, geometry[0], geometry[1], geometry[2], geometry[2], 1f)
            }
        }
        contentDescription = NativeLanguage.text(context,"操作用太鼓の大きさと高さ")
    }
}
