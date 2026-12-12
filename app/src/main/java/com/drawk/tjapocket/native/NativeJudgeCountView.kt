package com.drawk.tjapocket.native

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.RectF
import android.view.View
import androidx.core.graphics.createBitmap
import android.annotation.SuppressLint

/** Skin-native meter; polling is limited to 10Hz and the raster is reused. */
@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class NativeJudgeCountView(context: Context, private val session: ()->Long,
    private val rasterSize: ()->Pair<Int,Int>) : View(context) {
    private var bitmap: Bitmap?=null
    private val destination=RectF()
    private val refresh=object: Runnable {
        override fun run() {
            if(!isShown) return
            val handle=session()
            if(handle!=0L) {
                val (w,h)=rasterSize()
                if(bitmap?.width!=w || bitmap?.height!=h) {
                    bitmap?.recycle();bitmap=createBitmap(w,h,Bitmap.Config.ARGB_8888)
                }
                bitmap?.let { NativeBridge.nativeRenderJudgeMeter(handle,it,w,h) }
                invalidate()
            }
            postDelayed(this,100)
        }
    }
    init { importantForAccessibility=IMPORTANT_FOR_ACCESSIBILITY_NO }
    override fun onVisibilityChanged(changedView: View,visibility: Int) {
        super.onVisibilityChanged(changedView,visibility)
        if(isAttachedToWindow) {
            removeCallbacks(refresh)
            if(visibility==VISIBLE) post(refresh)
        }
    }
    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        removeCallbacks(refresh)
        if(visibility==VISIBLE) post(refresh)
    }
    override fun onDraw(canvas: Canvas) {
        bitmap?.let { destination.set(0f,0f,width.toFloat(),height.toFloat());canvas.drawBitmap(it,null,destination,null) }
    }
    override fun onDetachedFromWindow() {
        removeCallbacks(refresh);bitmap?.recycle();bitmap=null;super.onDetachedFromWindow()
    }
}
