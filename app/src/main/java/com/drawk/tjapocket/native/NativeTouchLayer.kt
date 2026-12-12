package com.drawk.tjapocket.native

import android.content.Context
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.AbsSeekBar
import android.widget.CompoundButton
import android.widget.EditText
import android.widget.FrameLayout

/**
 * The one touch rule for controls on top of the lower drum (the common rule for every screen).
 *
 * A touch on a touchable part (a button with a click listener, a switch, a seek bar, a text field) belongs to that part.
 * Every other point is not the overlay's: the overlay returns false and the event falls through to the drum beneath it.
 * So the drum keeps its rim and face everywhere except on the controls themselves.
 */
internal open class NativeControlLayer(context: Context) : FrameLayout(context) {
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN && !touchesControl(event.x, event.y)) return false
        return super.dispatchTouchEvent(event)
    }

    private fun touchesControl(x: Float, y: Float): Boolean {
        val rects = ArrayList<FloatArray>()
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            collectTouchableRects(child, child.left - scrollX.toFloat(), child.top - scrollY.toFloat(), rects)
        }
        return nativeControlIndexAt(x, y, rects) >= 0
    }
}

/** A full-window gesture layer beneath the drum (the selection's swipe/tap fallback). It receives the touches the
 * drum does not take, but it is not a control: the drum must keep the face and the rim over it. */
internal interface DrumPassThrough

/**
 * Whether a view with these flags is a touchable part (see [collectTouchableRects]).
 * A [DrumPassThrough] layer never is, however clickable it is.
 */
internal fun isTouchablePart(
    passThrough: Boolean,
    hasClickListener: Boolean,
    clickable: Boolean,
    longClickable: Boolean,
    isWidget: Boolean,
): Boolean = !passThrough && (hasClickListener || clickable || longClickable || isWidget)

/**
 * Adds to [out] the rectangles [left, top, right, bottom] of [view] and its visible descendants that are touchable parts.
 * [originX] and [originY] are where the view's top-left corner sits in the coordinate space of [out].
 * This is the single definition of a touchable part, used by the drum (to yield to parts beneath it) and by [NativeControlLayer].
 */
internal fun collectTouchableRects(view: View, originX: Float, originY: Float, out: MutableList<FloatArray>) {
    if (view.visibility != View.VISIBLE) return
    if (view is ViewGroup) {
        for (index in 0 until view.childCount) {
            val child = view.getChildAt(index)
            collectTouchableRects(child, originX - view.scrollX + child.left, originY - view.scrollY + child.top, out)
        }
    }
    // A view that is clickable but has no OnClickListener (the game's pause button overrides performClick) is still a
    // control: without isClickable here its taps fell through to the drum and the pause never opened.
    if (isTouchablePart(
            passThrough = view is DrumPassThrough,
            hasClickListener = view.hasOnClickListeners(),
            clickable = view.isClickable,
            longClickable = view.isLongClickable,
            isWidget = view is AbsSeekBar || view is CompoundButton || view is EditText,
        )
    ) {
        out += floatArrayOf(originX, originY, originX + view.width, originY + view.height)
    }
}

/** Index of the first rectangle that contains the point (left and top inclusive, right and bottom exclusive), or -1. */
internal fun nativeControlIndexAt(x: Float, y: Float, rects: List<FloatArray>): Int =
    rects.indexOfFirst { x >= it[0] && y >= it[1] && x < it[2] && y < it[3] }

/** What a drum area does on a two-button confirm (the fallback dialog): the rims move the focus, the faces press the
 * focused button. Same areas as the keys, so both paths read this one rule. */
internal enum class ConfirmPadStep { PRESS_START, PRESS_BACK, FOCUS_BACK, FOCUS_START, NONE }

/** [area] is the drum area (0..3); [startFocused] is whether the start (positive) button has the focus. */
internal fun confirmPadStep(area: Int, startFocused: Boolean): ConfirmPadStep = when (area) {
    0, 1 -> if (startFocused) ConfirmPadStep.PRESS_START else ConfirmPadStep.PRESS_BACK
    2 -> ConfirmPadStep.FOCUS_BACK
    3 -> ConfirmPadStep.FOCUS_START
    else -> ConfirmPadStep.NONE
}

/**
 * The next dan confirm choice for a move of [delta] (+1 right/ka-right, -1 left/ka-left).
 *
 * The three-slot confirm is OpenTaiko 0.5.3's `CActSelect段位挑戦選択画面.cs:54-72`: the right input
 * walks to the previous row and the left to the next (the rows are drawn right to left), clamped at
 * both ends. The module-driven confirm (`standard_dan.lua`, four slots) walks right +1 / left -1 and
 * wraps modulo the option count.
 */
internal fun danConfirmChoice(current: Int, delta: Int, count: Int): Int =
    if (count == 3) (current - delta).coerceIn(0, 2)
    else Math.floorMod(current + delta, count)
