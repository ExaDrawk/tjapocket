package com.drawk.tjapocket.native

import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import androidx.core.util.size
import androidx.core.graphics.withTranslation

    /** Called in logical raster coordinates, after the Mtaiko note occluder. */
internal fun NativeGameActivity.drawGameplayCharacters(canvas: android.graphics.Canvas) {
        val bitmap = synchronized(backgroundFrameLock) {
            characterBitmaps?.getOrNull(backgroundDisplayedFrame)
        } ?: return
        val top=backgroundCropTopPx().toFloat()
        characterDestination.set(0f,top,renderWidth.toFloat(),top+backgroundCropHeightPx())
        canvas.drawBitmap(bitmap,null,characterDestination,characterPaint)
    }
