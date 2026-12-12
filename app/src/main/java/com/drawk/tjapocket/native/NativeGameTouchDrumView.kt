package com.drawk.tjapocket.native

import android.graphics.Paint
import android.view.MotionEvent
import android.view.ViewGroup
import com.drawk.tjapocket.BuildConfig
import androidx.core.util.size
import androidx.core.graphics.withTranslation
import android.annotation.SuppressLint

/** Shared lower-screen drum for gameplay, selection, difficulty, and results. */
@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class TouchDrumView(
    context: android.content.Context,
    private val input: (android.view.MotionEvent, Int) -> Boolean,
    private val gameplayOverlay: ((android.graphics.Canvas, Int, Int) -> Unit)? = null,
    private val illustrationAllowed: () -> Boolean = { true },
    private val releaseHitAllowed: () -> Boolean = { false },
) : android.view.View(context) {
    private data class ShakePulse(val startedNanos: Long)

    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private val viewport = FittedRasterViewport()
    private val playerGeometry = FloatArray(7)
    private var sizePercent = 100
    private var heightPercent = 0
    private var diagnosticInputs = 0
    private var gestureActive = false
    private val releaseGesture=ReleaseHitGesture()
    private var releaseEnabled=false
    private var releaseDistancePx=0f
    fun cancelReleaseHits()=releaseGesture.clear()

    /** Reads the operations of the current screen (for example "面で進む、縁でページ切替") to screen readers.
     *  Without a description the drum stays out of accessibility, as before. */
    fun describeOperation(text: String) {
        contentDescription = text
        importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_YES
    }
    @Volatile private var opacityOverride: Float? = null
    /** On the result, draw only the thin rim: the fill hid the score and counts under it. */
    var outlineOnly = false
    private var motionEnabled = true

    init {
        importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
        isClickable = false
        refreshIllustrationSettings()
    }

    fun refreshIllustrationSettings() {
        releaseGesture.clear()
        releaseEnabled=NativePlayerPreferences.releaseHit(context)
        releaseDistancePx=NativePlayerPreferences.releaseHitDistance(context)*resources.displayMetrics.density
        opacityOverride = NativeDisplayPreferences.touchDrumOpacity(context)
        motionEnabled = NativePlayerPreferences.drumMotion(context)
        if (!motionEnabled) shakePulses.clear()
        sizePercent = NativePlayerPreferences.size(context)
        heightPercent = NativePlayerPreferences.height(context)
        invalidate()
    }

    /** True when a view beneath the drum in its parent, at this point, is a touchable part (see [collectTouchableRects]).
     * Those parts take the touch before the drum; the rest is the drum. */
    private fun touchablePartUnder(x: Float, y: Float): Boolean {
        val parentGroup = parent as? android.view.ViewGroup ?: return false
        val rects = ArrayList<FloatArray>()
        for (index in parentGroup.indexOfChild(this) - 1 downTo 0) {
            val view = parentGroup.getChildAt(index)
            collectTouchableRects(view, view.left - this.left.toFloat(), view.top - this.top.toFloat(), rects)
        }
        return nativeControlIndexAt(x, y, rects) >= 0
    }

    override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
        val index = event.actionIndex.coerceIn(0, (event.pointerCount - 1).coerceAtLeast(0))
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                // A touchable part under the finger (a button, a switch, a list row) takes the touch; the rest is the drum.
                if (touchablePartUnder(event.getX(index), event.getY(index))) return false
                requestUnbufferedDispatch(event)
                releaseGesture.clear()
                gestureActive = true
                rememberPress(event,index)
                dispatchInput(event, index)
                return true
            }
            android.view.MotionEvent.ACTION_POINTER_DOWN -> {
                if (!gestureActive) return false
                requestUnbufferedDispatch(event)
                rememberPress(event,index)
                dispatchInput(event, index)
                return true
            }
            android.view.MotionEvent.ACTION_MOVE -> {
                if (!gestureActive) return false
                input(event, 0)
                return true
            }
            android.view.MotionEvent.ACTION_POINTER_UP -> {
                if (!gestureActive) return false
                dispatchRelease(event,index)
                input(event, touchKind(event.getX(index), event.getY(index)))
                return true
            }
            android.view.MotionEvent.ACTION_UP -> {
                if (!gestureActive) return false
                dispatchRelease(event,index)
                input(event, touchKind(event.getX(index), event.getY(index)))
                gestureActive = false
                performClick()
                return true
            }
            android.view.MotionEvent.ACTION_CANCEL -> {
                releaseGesture.clear()
                input(event,0)
                val wasActive = gestureActive
                gestureActive = false
                return wasActive
            }
        }
        return gestureActive
    }

    private fun rememberPress(event: android.view.MotionEvent, index: Int) {
        if(releaseEnabled && releaseHitAllowed()) releaseGesture.down(event.getPointerId(index),
            event.getX(index),event.getY(index),touchKind(event.getX(index),event.getY(index)))
    }
    private fun dispatchRelease(event: android.view.MotionEvent,index: Int) {
        val hit=releaseGesture.release(event.getPointerId(index),event.getX(index),event.getY(index),
            touchKind(event.getX(index),event.getY(index)),releaseDistancePx)
        if(!hit || !releaseEnabled || !releaseHitAllowed() || event.flags and android.view.MotionEvent.FLAG_CANCELED != 0) return
        // Reuse the press path, preserving the release timestamp and changed pointer index.
        val press=android.view.MotionEvent.obtain(event)
        try {
            press.action=if(event.pointerCount==1) android.view.MotionEvent.ACTION_DOWN else
                android.view.MotionEvent.ACTION_POINTER_DOWN or (index shl android.view.MotionEvent.ACTION_POINTER_INDEX_SHIFT)
            dispatchInput(press,index)
        } finally { press.recycle() }
    }
    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        if(!hasWindowFocus) releaseGesture.clear()
        super.onWindowFocusChanged(hasWindowFocus)
    }
    override fun onDetachedFromWindow() {
        releaseGesture.clear()
        super.onDetachedFromWindow()
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        super.onDraw(canvas)
        if (!illustrationAllowed()) {
            gameplayOverlay?.invoke(canvas, width, height)
            return
        }
        val values = playerDrumGeometry(playerGeometry, width, height, sizePercent, heightPercent)
        if (!updateViewport(values)) return
        val scaleX = viewport.scaleX
        val scaleY = viewport.scaleY
        val cx = viewport.offsetX + values[0] * scaleX
        val cy = viewport.offsetY + values[1] * scaleY
        val outerX = values[2].coerceAtLeast(1f) * scaleX
        val outerY = values[2].coerceAtLeast(1f) * scaleY
        val baseOpacity = opacityOverride ?: values.getOrNull(3)?.coerceIn(0f, 1f) ?: 0.22f
        val now = System.nanoTime()
        var sink = 0f
        val iterator = shakePulses.iterator()
        while (iterator.hasNext()) {
            val pulse = iterator.next()
            val ageNanos = now - pulse.startedNanos
            if (ageNanos >= SHAKE_LIFETIME_NANOS) {
                iterator.remove()
                continue
            }
            val progress = ageNanos.coerceAtLeast(0L).toFloat() / SHAKE_LIFETIME_NANOS.toFloat()
            sink += ((1.0 - kotlin.math.cos(progress * Math.PI * 2.0)) * 0.5 * SHAKE_AMPLITUDE).toFloat()
        }
        sink = sink.coerceIn(0f, MAX_SHAKE)
        canvas.withTranslation(0f, sink * scaleY) {
            drawPlayerDrum(canvas, paint, cx, cy, outerX, outerY, baseOpacity, outlineOnly)
        }
        gameplayOverlay?.invoke(canvas, width, height)
        if (shakePulses.isNotEmpty()) postInvalidateOnAnimation()
    }

    /** The same lower-drum rebound for inputs that do not come through this
     * view's touch path (keyboard, controller). */
    fun pulseIllustration() {
        if(!motionEnabled) return
        val now=System.nanoTime()
        while (shakePulses.size >= MAX_SHAKE_PULSES) shakePulses.removeFirst()
        shakePulses.addLast(ShakePulse(now))
        invalidate()
    }

    private fun dispatchInput(event: android.view.MotionEvent, index: Int) {
        val kind = touchKind(event.getX(index), event.getY(index))
        if (BuildConfig.DEBUG && diagnosticInputs++ < 32) {
            android.util.Log.i("TjaTouch", "screen=${context.javaClass.simpleName} kind=$kind x=${event.getX(index)} y=${event.getY(index)} window=${width}x$height center=${playerGeometry[0]},${playerGeometry[1]} radius=${playerGeometry[2]}")
        }
        input(event, kind)
        if (motionEnabled) pulseIllustration()
        invalidate()
    }

    private fun touchKind(x: Float, y: Float): Int {
        val values = playerDrumGeometry(playerGeometry, width, height, sizePercent, heightPercent)
        if (!updateViewport(values)) return 3
        val chartX = (x - viewport.offsetX) / viewport.scaleX
        val chartY = (y - viewport.offsetY) / viewport.scaleY
        return nativeTouchKind(chartX, chartY, values[0], values[1], values[2], values[4])
    }

    private fun updateViewport(values: FloatArray): Boolean {
        if (values.size < 7 || width <= 0 || height <= 0) return false
        viewport.update(width, height, values[5].toInt(), values[6].toInt())
        return viewport.scaleX > 0f && viewport.scaleY > 0f
    }

    companion object {
        private const val SHAKE_AMPLITUDE = 12.0
        private const val SHAKE_LIFETIME_NANOS = 110_000_000L
        private const val MAX_SHAKE = 16f
        private const val MAX_SHAKE_PULSES = 16
        private val shakePulses = java.util.ArrayDeque<ShakePulse>()
    }
}
