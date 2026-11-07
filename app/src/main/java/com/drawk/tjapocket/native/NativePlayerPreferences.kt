package com.drawk.tjapocket.native

import android.content.Context
import android.view.KeyEvent

/** Device controls are independent of the skin and the fitted game viewport. */
internal object NativePlayerPreferences {
    val profileLabels = listOf("称号", "段位", "プレイヤー名")
    private val profileDefaults by lazy { NativeBridge.nativePlayerProfileDefaults().toList() }
    fun profile(context: Context): List<String> = profileDefaults.mapIndexed { index, default ->
        prefs(context).getString("profile-$index", default) ?: default
    }
    fun syncProfile(context: Context) {
        val values = profile(context)
        NativeBridge.nativeSetPlayerProfile(values[0], values[1], values[2])
    }
    fun saveProfile(context: Context, values: List<String>) {
        require(values.size == 3 && values.all { it.length <= 32 && it.none(Char::isISOControl) })
        prefs(context).edit().also { editor ->
            values.forEachIndexed { index, value -> editor.putString("profile-$index", value) }
        }.apply()
        syncProfile(context)
    }
    private fun prefs(context: Context) = context.getSharedPreferences("player-controls", Context.MODE_PRIVATE)
    fun number(context: Context, key: String, default: Int, min: Int, max: Int) =
        prefs(context).getInt(key, default).coerceIn(min, max)
    fun save(context: Context, key: String, value: Int) = prefs(context).edit().putInt(key, value).apply()
    fun defaultValue(key: String): Int = when (key) {
        "music-volume" -> 60
        "effects-volume" -> 80
        "release-hit-distance-dp" -> 24
        "drum-size" -> 100
        "note-offset-ms", "judge-offset", "drum-height" -> 0
        else -> error("Unknown slider: $key")
    }
    fun music(context: Context) = number(context, "music-volume", defaultValue("music-volume"), 0, 100)
    fun effects(context: Context) = number(context, "effects-volume", defaultValue("effects-volume"), 0, 100)
    fun noteOffset(context: Context) = number(context, "note-offset-ms", defaultValue("note-offset-ms"), -500, 500)
    fun judgeOffset(context: Context) = number(context, "judge-offset", defaultValue("judge-offset"), -250, 250)
    fun size(context: Context) = number(context, "drum-size", defaultValue("drum-size"), 25, 300)
    fun height(context: Context) = number(context, "drum-height", defaultValue("drum-height"), -100, 200)
    fun judgeCountDisplay(context: Context) = number(context,"judge-count-display",0,0,1)==1
    fun nearest(context: Context) = number(context, "judge-nearest", 0, 0, 1) == 1
    fun singleBig(context: Context) = number(context, "big-single", 1, 0, 1) == 1
    fun releaseHit(context: Context) = number(context,"release-hit",0,0,1)==1
    fun releaseHitDistance(context: Context) = number(context,"release-hit-distance-dp",defaultValue("release-hit-distance-dp"),4,100)
    fun drumMotion(context: Context) = number(context, "drum-motion", 1, 0, 1) == 1
    fun fixedBpm(context: Context): Float {
        val preferences=prefs(context)
        val value=if(preferences.contains("fixed-bpm-value")) preferences.getFloat("fixed-bpm-value",0f)
            else preferences.getInt("fixed-bpm",0).toFloat()
        return value.takeIf { it.isFinite() && (it==0f || it in 1f..2000f) } ?: 0f
    }
    fun trainingFixedScroll(context: Context) = prefs(context).getFloat("training-fixed-scroll",0f).takeIf { it.isFinite() && it in 0.1f..200f } ?: 0f
    fun saveFixedScrollMode(context: Context, bpm: Float, scroll: Float) {
        require(bpm.isFinite() && (bpm==0f || bpm in 1f..2000f) && scroll.isFinite() && (scroll == 0f || scroll in 0.1f..200f) && (bpm == 0f || scroll == 0f))
        prefs(context).edit().putFloat("fixed-bpm-value",bpm).putFloat("training-fixed-scroll",scroll).apply()
    }
    val scoreKeys = listOf("score-combo", "score-big", "score-gogo", "score-roll")
    fun scoreRule(context: Context, key: String) = number(context, key, 0, 0, 1) == 1
    fun scorePreset(context: Context, legacy: Boolean) {
        val editor = prefs(context).edit()
        scoreKeys.forEach { editor.putInt(it, if (legacy) 1 else 0) }
        editor.apply()
    }
    fun customJudge(context: Context) = number(context, "judge-custom", 0, 0, 1) == 1
    fun judgeWindows(context: Context) = intArrayOf(number(context,"judge-great",25,1,2000),number(context,"judge-good",75,1,2000),number(context,"judge-bad",108,1,2000))
    fun advancedSettings(context: Context): String {
        val windows=judgeWindows(context)
        val scoring = scoreKeys.joinToString("", prefix="\n") { "user_${it.replace('-', '_')}=${if (scoreRule(context,it)) 1 else 0}\n" }
        return scoring + "\nuser_judge_nearest=${if(nearest(context)) 1 else 0}\nuser_big_single=${if(singleBig(context)) 1 else 0}\nuser_fixed_bpm=${fixedBpm(context)}\nuser_training_fixed_scroll=${trainingFixedScroll(context)}\nuser_judge_custom=${if(customJudge(context)) 1 else 0}\nuser_judge_great=${windows[0]}\nuser_judge_good=${windows[1]}\nuser_judge_bad=${windows[2]}\n"
    }
    fun layoutSettings(context: Context, noteOffset: Int = noteOffset(context)) = "\n[TjaPocketPlayer]\nuser_music_volume=${music(context)}\nuser_effects_volume=${effects(context)}\nuser_note_offset_ms=$noteOffset\nuser_judge_offset=${judgeOffset(context)}\nuser_scroll_speed=${customSpeed(context,0) ?: 0f}\nuser_playback_rate=${customSpeed(context,9) ?: 0f}\n" + advancedSettings(context)
    fun customSpeed(context: Context, index: Int): Float? = prefs(context).getFloat("custom-speed-$index",0f).takeIf {it.isFinite() && it>0f}
    fun saveCustomSpeed(context: Context, index: Int, value: Float?) {
        val editor=prefs(context).edit()
        if (value == null) editor.remove("custom-speed-$index") else editor.putFloat("custom-speed-$index",value)
        editor.apply()
    }
    fun bindings(context: Context, pad: Int): List<Int> {
        val default = listOf(KeyEvent.KEYCODE_F, KeyEvent.KEYCODE_J, KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_K)[pad]
        return prefs(context).getString("pad-$pad", default.toString()).orEmpty().split(',')
            .mapNotNull { it.toIntOrNull() }.filter { it > 0 }.distinct().take(4)
    }
    fun bind(context: Context, pad: Int, codes: List<Int>) {
        val clean = codes.filter { it > 0 }.distinct().take(4)
        val editor = prefs(context).edit()
        for (other in 0..3) if (other != pad) {
            editor.putString("pad-$other", bindings(context, other).filter { it !in clean }.joinToString(","))
        }
        editor.putString("pad-$pad", clean.joinToString(",")).apply()
    }
    fun keyKind(context: Context, code: Int) = (0..3).firstOrNull { code in bindings(context, it) }
}

internal fun playerDrumGeometry(out: FloatArray, width: Int, height: Int, sizePercent: Int, heightPercent: Int): FloatArray {
    val w = width.coerceAtLeast(1).toFloat()
    val h = height.coerceAtLeast(1).toFloat()
    // Physical window units: FIT and STRETCH produce the same circle and hit area.
    val base = minOf(w, h * 16f / 9f)
    out[0] = w / 2f
    out[1] = h - base * (0.0260417f + heightPercent.coerceIn(-100, 200) / 100f)
    out[2] = base * 0.226302f * sizePercent.coerceIn(25, 300) / 100f
    out[3] = 0.22f; out[4] = 0.95f; out[5] = w; out[6] = h
    return out
}

/** The actual control and its settings preview share the same thin rim. */
internal fun drawPlayerDrum(canvas: android.graphics.Canvas, paint: android.graphics.Paint,
    cx: Float, cy: Float, rx: Float, ry: Float, opacity: Float) {
    val alpha = (opacity.coerceIn(0f, 1f) * 255f).toInt() shl 24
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
    private val previewNotes=context.assets.open("skins/pocket-simple/Graphics/5_Game/Notes.png").use {stream->
        val sheet=requireNotNull(android.graphics.BitmapFactory.decodeStream(stream))
        val cell=sheet.width/13
        listOf(0,1).map {column->android.graphics.Bitmap.createBitmap(sheet,column*cell,0,cell,cell)}.also {sheet.recycle()}
    }
    private val judgeFrame=previewNotes[0]
    private val donNote=previewNotes[1]
    private val judgeDestination=android.graphics.RectF()
    override fun onDraw(canvas: android.graphics.Canvas) {
        val unit = width / 1280f
        val x = width * .5f
        val y = height * .42f
        val radius = minOf(height * .23f, judgeFrame.width*unit/2)
        paint.color = NativeChrome.INK; canvas.drawColor(paint.color)
        paint.color = 0xFFB8CED1.toInt(); paint.strokeWidth = 2f
        canvas.drawLine(0f, y, width.toFloat(), y, paint)
        val offset = NativePlayerPreferences.judgeOffset(context)
        paint.style=android.graphics.Paint.Style.FILL
        paint.color=android.graphics.Color.WHITE;paint.isFilterBitmap=true
        judgeDestination.set(x-radius,y-radius,x+radius,y+radius)
        canvas.drawBitmap(judgeFrame,null,judgeDestination,paint)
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
        canvas.drawBitmap(donNote,null,judgeDestination,paint)
        paint.typeface = font; paint.textSize = 11f * resources.displayMetrics.scaledDensity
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
        val h = (height-gap*2).toFloat()
        run {
            val left = gap
            val monitorW = minOf(w,h*16/9)
            val monitorH = minOf(h,w*9/16)
            val save = canvas.save()
            canvas.translate(left, gap)
            canvas.clipRect(0f,0f,monitorW,monitorH)
            canvas.drawColor(android.graphics.Color.BLACK)
            paint.color = 0xFFD5ECEE.toInt()
            val stageH=monitorW*9/16
            canvas.drawRect(0f,(monitorH-stageH)/2,monitorW,(monitorH+stageH)/2,paint)
            playerDrumGeometry(geometry,monitorW.toInt(),monitorH.toInt(),NativePlayerPreferences.size(context),NativePlayerPreferences.height(context))
            drawPlayerDrum(canvas, paint, geometry[0], geometry[1], geometry[2], geometry[2], 1f)
            canvas.restoreToCount(save)
        }
        contentDescription = NativeLanguage.text(context,"操作用太鼓の大きさと高さ")
    }
}
