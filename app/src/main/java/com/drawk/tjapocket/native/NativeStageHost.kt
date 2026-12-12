package com.drawk.tjapocket.native

import android.content.Context
import android.graphics.Color
import android.view.View
import android.widget.FrameLayout
import android.annotation.SuppressLint

/** Skin content and its controls share one fitted or stretched stage area.
 * The outer window stays opaque black, including before any native frame. */
@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class NativeStageHost(
    context: Context,
    private var aspectMode: StageAspectMode,
) : FrameLayout(context) {
    private var designWidth = 1280f
    private var designHeight = 720f
    private val windowOverlays = mutableSetOf<View>()

    fun addWindowOverlay(view: View, below: View? = null) {
        (view.parent as? android.view.ViewGroup)?.removeView(view)
        windowOverlays.add(view)
        val index = below?.let { indexOfChild(it) }?.takeIf { it >= 0 } ?: childCount
        addView(view, index, LayoutParams(-1, -1))
    }

    override fun onViewRemoved(child: View) {
        windowOverlays.remove(child)
        super.onViewRemoved(child)
    }

    init {
        setBackgroundColor(Color.BLACK)
        clipChildren = true
        clipToPadding = true
    }

    fun setDesignResolution(width: Int, height: Int) {
        if (width <= 0 || height <= 0 || designWidth == width.toFloat() && designHeight == height.toFloat()) return
        designWidth = width.toFloat()
        designHeight = height.toFloat()
        requestLayout()
    }

    fun setAspectMode(mode: StageAspectMode) {
        if (aspectMode == mode) return
        aspectMode = mode
        requestLayout()
    }

    /** The stage area for a window of [availableWidth] x [availableHeight]: the whole window when stretched,
     *  the fitted design aspect otherwise. The one definition used by measuring, layout and [stageBounds]. */
    private fun stageSize(availableWidth: Int, availableHeight: Int): Pair<Int, Int> {
        if (availableWidth <= 0 || availableHeight <= 0) return 0 to 0
        return when (aspectMode) {
            StageAspectMode.STRETCH -> availableWidth to availableHeight
            StageAspectMode.FIT -> {
                val designAspect = designWidth / designHeight
                val availableAspect = availableWidth.toFloat() / availableHeight
                if (availableAspect > designAspect) {
                    (availableHeight * designAspect).toInt().coerceIn(1, availableWidth) to availableHeight
                } else {
                    availableWidth to (availableWidth / designAspect).toInt().coerceIn(1, availableHeight)
                }
            }
        }
    }

    /** The stage content rectangle inside this host, in host coordinates (the letterbox bars are outside it). */
    fun stageBounds(): NativeChrome.Bounds {
        val (stageWidth, stageHeight) = stageSize(width, height)
        val x = (width - stageWidth) / 2
        val y = (height - stageHeight) / 2
        return NativeChrome.Bounds(x, y, x + stageWidth, y + stageHeight)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
        val availableWidth = measuredWidth
        val availableHeight = measuredHeight
        val (stageWidth, stageHeight) = stageSize(availableWidth, availableHeight)
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            child.measure(
                View.MeasureSpec.makeMeasureSpec(if (child in windowOverlays) availableWidth else stageWidth, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(if (child in windowOverlays) availableHeight else stageHeight, View.MeasureSpec.EXACTLY),
            )
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        for (index in 0 until childCount) {
            val child = getChildAt(index)
            val x = (width - child.measuredWidth) / 2
            val y = (height - child.measuredHeight) / 2
            child.layout(x, y, x + child.measuredWidth, y + child.measuredHeight)
        }
    }
}
