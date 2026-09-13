package com.drawk.tjapocket.ui

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.StateListDrawable
import android.util.TypedValue

/** One small visual vocabulary shared by every non-game screen and the playfield. */
object UiTheme {
    val Background = Color.rgb(7, 13, 23)
    val BackgroundRaised = Color.rgb(13, 22, 35)
    val Surface = Color.rgb(18, 31, 46)
    val SurfaceRaised = Color.rgb(27, 43, 59)
    val SurfaceStrong = Color.rgb(35, 52, 68)
    val Ink = Color.rgb(245, 242, 231)
    val Muted = Color.rgb(157, 173, 185)
    val Rule = Color.rgb(59, 79, 96)
    val Vermilion = Color.rgb(226, 70, 55)
    val VermilionDeep = Color.rgb(133, 39, 40)
    val Cyan = Color.rgb(103, 205, 211)
    val CyanDeep = Color.rgb(37, 105, 119)
    val Gold = Color.rgb(239, 181, 68)
    val Balloon = Color.rgb(235, 126, 116)
    val Green = Color.rgb(101, 198, 120)
    val Purple = Color.rgb(167, 119, 216)
    val Bad = Color.rgb(177, 183, 190)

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
        cornerRadius = if (context == null) radiusDp else context.dp(radiusDp.toFloat()).toFloat()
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
