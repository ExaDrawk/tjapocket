package com.drawk.tjapocket.ui

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.util.TypedValue

/** Fallback vocabulary used only when no OpenTaiko skin has been selected. */
object UiTheme {
    val Background = Color.BLACK
    val BackgroundRaised = Color.rgb(31, 15, 21)
    val Surface = Color.rgb(48, 22, 30)
    val SurfaceRaised = Color.rgb(74, 27, 26)
    val SurfaceStrong = Color.rgb(108, 38, 27)
    val Ink = Color.WHITE
    val Muted = Color.rgb(220, 205, 205)
    val Rule = Color.rgb(154, 88, 80)
    val Vermilion = Color.rgb(230, 60, 40)
    val VermilionDeep = Color.rgb(125, 28, 26)
    val Cyan = Color.rgb(70, 145, 220)
    val CyanDeep = Color.rgb(31, 77, 142)
    val Gold = Color.rgb(255, 213, 62)
    val Balloon = Color.rgb(246, 118, 92)
    val Green = Color.rgb(100, 204, 118)
    val Purple = Color.rgb(180, 106, 190)
    val Bad = Color.rgb(255, 150, 130)

    fun Context.dp(value: Float): Int =
        (value * resources.displayMetrics.density + 0.5f).toInt()

    fun Context.sp(value: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, resources.displayMetrics)

    fun alpha(color: Int, amount: Int): Int = Color.argb(
        amount.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color)
    )

    fun rounded(
        fill: Int,
        radiusDp: Float,
        stroke: Int? = null,
        strokeDp: Float = 1f,
        context: Context? = null
    ): GradientDrawable = GradientDrawable().apply {
        setColor(fill)
        // OpenTaiko's panels are hard-edged; the fallback follows that geometry
        // so the app never presents a generic rounded-card treatment.
        cornerRadius = 0f
        if (stroke != null) {
            val width = if (context == null) strokeDp.toInt().coerceAtLeast(1) else context.dp(strokeDp).coerceAtLeast(1)
            setStroke(width, stroke)
        }
    }

    fun button(
        context: Context,
        normal: Int = SurfaceRaised,
        pressed: Int = SurfaceStrong,
        stroke: Int = Rule,
        radiusDp: Float = 14f
    ): StateListDrawable = StateListDrawable().apply {
        addState(
            intArrayOf(android.R.attr.state_pressed),
            rounded(pressed, radiusDp, stroke, 1f, context)
        )
        addState(
            intArrayOf(),
            rounded(normal, radiusDp, stroke, 1f, context)
        )
    }

    fun tint(color: Int): ColorStateList = ColorStateList.valueOf(color)
}
