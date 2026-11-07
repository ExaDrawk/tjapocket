package com.drawk.tjapocket.native

import android.content.Context
import android.graphics.Color
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout

/** Settings always fit 16:9, independent of the gameplay FIT/STRETCH option. */
internal class NativeSettingsViewport(context: Context, private val content: View) : FrameLayout(context) {
    init {
        setBackgroundColor(Color.BLACK)
        clipChildren=true
        addView(content, LayoutParams(1,1,Gravity.CENTER))
    }
    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w=MeasureSpec.getSize(widthMeasureSpec)
        val h=MeasureSpec.getSize(heightMeasureSpec)
        val cw=minOf(w,h*16/9)
        val ch=cw*9/16
        content.layoutParams.apply {width=cw;height=ch}
        super.onMeasure(widthMeasureSpec,heightMeasureSpec)
    }
}
