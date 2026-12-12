package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import androidx.core.view.isEmpty
import androidx.core.view.isGone
import androidx.core.graphics.withTranslation
import android.annotation.SuppressLint

internal object NativeChrome {
    const val BACKGROUND = 0xFFEDF3F5.toInt()
    const val INK = 0xFF18343E.toInt()
    const val MUTED = 0xFF607580.toInt()
    const val ACCENT = 0xFF147D83.toInt()
    const val RULE = 0xFFE1E9ED.toInt()
    const val PRESSED = 0xFFD5ECEE.toInt()
    /** Asset path of the catalog's default skin font, generated at build time. */
    fun defaultFontAsset(context: Context): String? = runCatching {
        context.assets.open("skin-manifests/default-font.tsv").bufferedReader().use { it.readText().trim() }
    }.getOrNull()?.takeIf { it.isNotEmpty() }
    @Volatile private var uiTypeface:Typeface?=null
    fun font(context: Context): Typeface {
        NativeLanguage.sync(context)
        return uiTypeface ?: synchronized(this){
            uiTypeface ?: (defaultFontAsset(context)?.let { asset ->
                runCatching { Typeface.createFromAsset(context.assets, asset) }.getOrNull()
            } ?: Typeface.create("sans-serif-medium", Typeface.NORMAL)).also { uiTypeface=it }
        }
    }
    /** dp to px for a density, without a Context (the placement tests use it). */
    fun px(density: Float, value: Int): Int = (value * density).toInt().coerceAtLeast(1)
    fun dp(context: Context, value: Int): Int = px(context.resources.displayMetrics.density, value)
    /** The widest a two-line chrome label may be: with the 16dp margin it stays inside a 240px bar at 460 dpi. */
    const val LABEL_MAX_WIDTH_DP = 64
    fun label(context: Context, text: String, size: Float, color: Int, typeface: Typeface = font(context)) = TextView(context).apply {
        this.text = NativeLanguage.text(context,text)
        textSize = size
        this.typeface = typeface
        setTextColor(color)
        includeFontPadding = false
    }
    fun input(context: Context)=android.widget.EditText(context).apply {
        setTextColor(INK)
        setHintTextColor(MUTED)
        backgroundTintList=android.content.res.ColorStateList.valueOf(ACCENT)
    }
    fun styleSwitch(toggle: android.widget.Switch) {
        val states=arrayOf(intArrayOf(android.R.attr.state_checked),intArrayOf())
        toggle.thumbTintList=android.content.res.ColorStateList(states,intArrayOf(ACCENT,MUTED))
        toggle.trackTintList=android.content.res.ColorStateList(states,intArrayOf(0xFFB8DCDD.toInt(),RULE))
    }
    fun rounded(context: Context, color: Int, radius: Int) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(context, radius).toFloat()
    }
    fun interactive(context: Context, color: Int, radius: Int, selectedColor:Int?=null): Drawable {
        val states = StateListDrawable().apply {
            if(selectedColor!=null)addState(intArrayOf(android.R.attr.state_selected),rounded(context,selectedColor,radius))
            addState(intArrayOf(android.R.attr.state_focused), rounded(context, if (color == ACCENT) 0xFF0F6168.toInt() else PRESSED, radius))
            addState(intArrayOf(), rounded(context, color, radius))
        }
        return RippleDrawable(android.content.res.ColorStateList.valueOf(0x24147D83), states, rounded(context, Color.WHITE, radius))
    }
    enum class Icon { GEAR, PIN, CLOSE, PLAY, PAUSE, STOP, PREVIOUS, NEXT, BACK, UP }

    enum class FileKind(val caption:String) { FOLDER("フォルダ"), CHART("譜面"), AUDIO("音源"), IMAGE("画像"), ARCHIVE("ZIP"), FONT("フォント"), FILE("ファイル") }
    fun fileKind(file:java.io.File,directory:Boolean=file.isDirectory):FileKind = if(directory)FileKind.FOLDER else when(file.extension.lowercase(java.util.Locale.ROOT)) {
        "tja"->FileKind.CHART
        "ogg","wav","mp3","flac","m4a","aac","opus"->FileKind.AUDIO
        "png","jpg","jpeg","webp","bmp","gif"->FileKind.IMAGE
        "zip"->FileKind.ARCHIVE
        "ttf","otf","ttc"->FileKind.FONT
        else->FileKind.FILE
    }
    fun fileIcon(context:Context,kind:FileKind,tint:Int?=null)=FileIconView(context).apply {bind(kind,tint)}
    class FileIconView(context:Context):View(context) {
        private var kind=FileKind.FILE
        private var tint:Int?=null
        fun bind(kind:FileKind,tint:Int?=null){if(this.kind!=kind || this.tint!=tint){this.kind=kind;this.tint=tint;invalidate()}}
        private val paint=android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        private val path=android.graphics.Path()
        init {importantForAccessibility=IMPORTANT_FOR_ACCESSIBILITY_NO}
        override fun onDraw(canvas:android.graphics.Canvas) {
            val scale=minOf(width,height)/32f
            canvas.withTranslation((width-32*scale)/2,(height-32*scale)/2) { canvas.scale(scale,scale)
            paint.style=android.graphics.Paint.Style.FILL
            paint.color=tint ?: if(kind==FileKind.FOLDER)0xffedb735.toInt() else 0xffe4eef1.toInt()
            path.reset()
            if(kind==FileKind.FOLDER){path.moveTo(2f,9f);path.lineTo(2f,5f);path.lineTo(13f,5f);path.lineTo(17f,9f);path.lineTo(30f,9f);path.lineTo(30f,27f);path.lineTo(2f,27f)}
            else {path.moveTo(6f,2f);path.lineTo(20f,2f);path.lineTo(27f,9f);path.lineTo(27f,30f);path.lineTo(6f,30f)}
            path.close();canvas.drawPath(path,paint)
            paint.style=android.graphics.Paint.Style.STROKE;paint.strokeWidth=1.3f;paint.color=INK;canvas.drawPath(path,paint)
            if(kind!=FileKind.FOLDER){
                canvas.drawLine(20f,2f,20f,9f,paint);canvas.drawLine(20f,9f,27f,9f,paint)
                paint.style=android.graphics.Paint.Style.FILL;paint.typeface=android.graphics.Typeface.DEFAULT_BOLD;paint.textAlign=android.graphics.Paint.Align.CENTER
                val text=when(kind){FileKind.CHART->"TJA";FileKind.AUDIO->"♪";FileKind.IMAGE->"IMG";FileKind.ARCHIVE->"ZIP";FileKind.FONT->"Aa";else->"···"}
                paint.textSize=if(kind==FileKind.AUDIO)16f else 8f;canvas.drawText(text,16.5f,23f,paint)
            }
            }
        }
    }
    fun bindGenreBadge(view:TextView,name:String,color:Int) {
        view.text=NativeLanguage.text(view.context,name)
        view.setTextColor(if(androidx.core.graphics.ColorUtils.calculateLuminance(color)>0.42)INK else Color.WHITE)
        (view.background as GradientDrawable).setColor(color)
    }
    fun genreBadge(context:Context,name:String,color:Int)=label(context,"",11f,INK).apply {
        gravity=Gravity.CENTER;setPadding(dp(context,8),dp(context,3),dp(context,8),dp(context,3))
        background=rounded(context,color,4);maxLines=1;ellipsize=android.text.TextUtils.TruncateAt.END;bindGenreBadge(this,name,color)
    }

    /** All settings entry points use this single vector and touch treatment.
     *  [iconScalePx] draws the glyph at an absolute pixel size, evaluated per
     *  draw so scaled-stage controls grow with the skin instead of density. */
    fun iconButton(context: Context, icon: Icon, description: String, iconSizeDp: Int = 24, iconScalePx: () -> Float? = { null }, action: () -> Unit): View =
        object : View(context) {
            private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
                color = INK; style = android.graphics.Paint.Style.STROKE; strokeWidth = 1.8f
                strokeCap = android.graphics.Paint.Cap.ROUND; strokeJoin = android.graphics.Paint.Join.ROUND
            }
            private val path = android.graphics.Path()
            init {
                contentDescription = NativeLanguage.text(context, description)
                isFocusable = true; isClickable = true
                background = interactive(context, 0xE6EDF3F5.toInt(), 24,if(icon==Icon.PIN)ACCENT else null)
                setOnClickListener { action() }
            }
            override fun onDraw(canvas: android.graphics.Canvas) {
                super.onDraw(canvas)
                val scale = ((iconScalePx() ?: dp(context,iconSizeDp).toFloat()) / 24f)
                canvas.save(); canvas.translate((width-24*scale)/2, (height-24*scale)/2); canvas.scale(scale,scale)
                paint.color = if(isSelected && icon==Icon.PIN)Color.WHITE else if(isSelected) ACCENT else INK
                when(icon) {
                    Icon.GEAR -> {
                        path.reset()
                        for(i in 0 until 64) {
                            val angle = i * Math.PI / 32
                            val radius = if(i%8 in 2..5) 10f else 8f
                            val x = 12+(kotlin.math.cos(angle)*radius).toFloat()
                            val y = 12+(kotlin.math.sin(angle)*radius).toFloat()
                            if(i==0) path.moveTo(x,y) else path.lineTo(x,y)
                        }
                        path.close(); canvas.drawPath(path,paint); canvas.drawCircle(12f,12f,3.3f,paint)
                    }
                    Icon.PIN -> {
                        path.reset(); path.moveTo(8f,3f); path.lineTo(16f,3f); path.lineTo(15f,10f)
                        path.lineTo(18f,14f); path.lineTo(6f,14f); path.lineTo(9f,10f); path.close()
                        if(isSelected)paint.style=android.graphics.Paint.Style.FILL
                        canvas.drawPath(path,paint);paint.style=android.graphics.Paint.Style.STROKE
                        canvas.drawLine(12f,14f,12f,22f,paint)
                    }
                    Icon.PLAY -> { path.reset();path.moveTo(8f,5f);path.lineTo(19f,12f);path.lineTo(8f,19f);path.close();canvas.drawPath(path,paint) }
                    Icon.PAUSE -> { canvas.drawLine(8f,5f,8f,19f,paint);canvas.drawLine(16f,5f,16f,19f,paint) }
                    Icon.STOP -> canvas.drawRect(6f,6f,18f,18f,paint)
                    Icon.PREVIOUS, Icon.NEXT -> {
                        val mirror=if(icon==Icon.NEXT) -1f else 1f
                        canvas.save();canvas.translate(12f,0f);canvas.scale(mirror,1f)
                        path.reset();path.moveTo(5f,5f);path.lineTo(-4f,12f);path.lineTo(5f,19f)
                        canvas.drawPath(path,paint);canvas.drawLine(-7f,5f,-7f,19f,paint);canvas.restore()
                    }
                    Icon.CLOSE -> { canvas.drawLine(6f,6f,18f,18f,paint); canvas.drawLine(18f,6f,6f,18f,paint) }
                    Icon.BACK, Icon.UP -> {
                        canvas.save();if(icon==Icon.UP)canvas.rotate(90f,12f,12f)
                        path.reset();path.moveTo(11f,5f);path.lineTo(4f,12f);path.lineTo(11f,19f);canvas.drawPath(path,paint)
                        canvas.drawLine(4f,12f,21f,12f,paint);canvas.restore()
                    }
                }
                canvas.restore()
            }
        }

    /** The corner a chrome button sits in. */
    enum class Corner { TOP_START, TOP_END, BOTTOM_START, BOTTOM_END }

    /** The stage content rectangle in host coordinates: a plain rectangle so the placement rule stays testable. */
    data class Bounds(val left: Int, val top: Int, val right: Int, val bottom: Int)

    /**
     * The one placement rule for the chrome buttons (settings, dan mode, pause): a button never straddles
     * the edge between the stage content and a letterbox bar. If it fits entirely in the bar it stays at the
     * window edge inside that bar; if it does not (a wide button, or a stretched stage with no bar) it moves
     * to the content's inner corner. Each axis decides on its own. [content] is the stage rectangle in the
     * same coordinates as [width] x [height]. Returns the button's top-left [x, y].
     */
    fun cornerPosition(
        corner: Corner,
        width: Int,
        height: Int,
        buttonWidth: Int,
        buttonHeight: Int,
        margin: Int,
        content: Bounds,
    ): IntArray {
        val start = corner == Corner.TOP_START || corner == Corner.BOTTOM_START
        val top = corner == Corner.TOP_START || corner == Corner.TOP_END
        val maxX = (width - margin - buttonWidth).coerceAtLeast(margin)
        val maxY = (height - margin - buttonHeight).coerceAtLeast(margin)
        val x = if (start) {
            if (margin + buttonWidth <= content.left) margin
            else (content.left + margin).coerceIn(margin, maxX)
        } else {
            if (margin + buttonWidth <= width - content.right) width - margin - buttonWidth
            else (content.right - margin - buttonWidth).coerceIn(margin, maxX)
        }
        val y = if (top) {
            if (margin + buttonHeight <= content.top) margin
            else (content.top + margin).coerceIn(margin, maxY)
        } else {
            if (margin + buttonHeight <= height - content.bottom) height - margin - buttonHeight
            else (content.bottom - margin - buttonHeight).coerceIn(margin, maxY)
        }
        return intArrayOf(x, y)
    }

    /** A full-size control layer that places its button by [cornerPosition] against the parent stage. */
    @SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
    class ChromeSlot(context: Context, private val corner: Corner, private val marginPx: Int) : NativeControlLayer(context) {
        // The fallback Bounds is allocated only when no stage host supplies one; this runs at layout time, not per frame.
        @SuppressLint("DrawAllocation")
        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            if (isEmpty()) return
            val child = getChildAt(0)
            if (child.isGone) return
            val content = (parent as? NativeStageHost)?.stageBounds()
                ?: Bounds(0, 0, width, height)
            val position = NativeChrome.cornerPosition(
                corner, width, height, child.measuredWidth, child.measuredHeight, marginPx, content,
            )
            child.layout(position[0], position[1], position[0] + child.measuredWidth, position[1] + child.measuredHeight)
        }
    }

    fun settings(activity: Activity, host: ViewGroup, action: () -> Unit = {
        NativeWindow.suppressActivityTransition(activity)
        activity.startActivity(Intent(activity, NativeSettingsActivity::class.java))
    }): ChromeSlot {
        val density = activity.resources.displayMetrics.density
        val layer = ChromeSlot(activity, Corner.BOTTOM_END, (16 * density).toInt())
        val button = iconButton(activity, Icon.GEAR, "設定", action = action)
        layer.addView(button, FrameLayout.LayoutParams((48 * density).toInt(), (48 * density).toInt()))
        if (host is NativeStageHost) host.addWindowOverlay(layer)
        else host.addView(layer, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        return layer
    }
}
