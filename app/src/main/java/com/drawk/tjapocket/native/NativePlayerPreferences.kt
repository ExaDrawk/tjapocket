package com.drawk.tjapocket.native

import android.content.Context
import android.view.KeyEvent

/** Device controls are independent of the skin and the fitted game viewport. */
internal object NativePlayerPreferences {
    private fun prefs(context: Context) = context.getSharedPreferences("player-controls", Context.MODE_PRIVATE)
    fun number(context: Context, key: String, default: Int, min: Int, max: Int) =
        prefs(context).getInt(key, default).coerceIn(min, max)
    fun save(context: Context, key: String, value: Int) = prefs(context).edit().putInt(key, value).apply()
    fun music(context: Context) = number(context, "music-volume", 100, 0, 100)
    fun effects(context: Context) = number(context, "effects-volume", 100, 0, 100)
    fun noteOffset(context: Context) = number(context, "note-offset-ms", 0, -500, 500)
    fun judgeOffset(context: Context) = number(context, "judge-offset", 0, -250, 250)
    fun size(context: Context) = number(context, "drum-size", 100, 25, 300)
    fun height(context: Context) = number(context, "drum-height", 0, -100, 200)
    fun layoutSettings(context: Context, noteOffset: Int = noteOffset(context)) = "\n[TjaPocketPlayer]\nuser_music_volume=${music(context)}\nuser_effects_volume=${effects(context)}\nuser_note_offset_ms=$noteOffset\nuser_judge_offset=${judgeOffset(context)}\n"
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

internal class JudgeOffsetPreview(context: Context) : android.view.View(context) {
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val font = NativeChrome.font(context)
    override fun onDraw(canvas: android.graphics.Canvas) {
        val unit = width / 1280f
        val x = width * .35f
        val y = height * .55f
        val radius = minOf(height * .25f, width * .06f)
        paint.color = 0xFFEDF3F5.toInt(); canvas.drawColor(paint.color)
        paint.color = 0xFFB8CED1.toInt(); paint.strokeWidth = 2f
        canvas.drawLine(0f, y, width.toFloat(), y, paint)
        val offset = NativePlayerPreferences.judgeOffset(context)
        paint.style = android.graphics.Paint.Style.STROKE
        paint.color = NativeChrome.MUTED; paint.strokeWidth = 2f
        canvas.drawCircle(x, y, radius, paint)
        paint.color = NativeChrome.ACCENT; paint.strokeWidth = 5f
        canvas.drawCircle(x + offset * unit, y, radius, paint)
        paint.style = android.graphics.Paint.Style.FILL
        paint.typeface = font; paint.textSize = 11f * resources.displayMetrics.scaledDensity
        paint.color = NativeChrome.INK; paint.textAlign = android.graphics.Paint.Align.CENTER
        canvas.drawText("${if (offset > 0) "+" else ""}${offset}px", x + offset*unit, height*.94f, paint)
        contentDescription = "判定枠の移動量 ${offset}px。プラスで右へ移動"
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
            paint.color=0xFF607580.toInt();canvas.drawCircle(geometry[0],geometry[1],geometry[2],paint)
            paint.color=android.graphics.Color.WHITE;canvas.drawCircle(geometry[0],geometry[1],geometry[2]*geometry[4],paint)
            canvas.restoreToCount(save)
        }
        contentDescription = "操作用太鼓の大きさと高さ"
    }
}
