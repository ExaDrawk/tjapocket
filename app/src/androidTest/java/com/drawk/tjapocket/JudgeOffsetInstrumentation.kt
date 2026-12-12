package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.SeekBar
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

class JudgeOffsetInstrumentation:Instrumentation(){
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);start()}
    override fun onStart(){
        val out=File(targetContext.filesDir,"judge-offset-proof").apply {mkdirs()}
        val previous=NativePlayerPreferences.judgeOffset(targetContext)
        var activity:NativeSettingsActivity?=null
        val checks=mutableListOf<String>()
        val result=runCatching {
            val settings=startActivitySync(Intent(targetContext,NativeSettingsActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSettingsActivity
            activity=settings;waitForIdleSync()
            fun nodes(v:View):List<View> = listOf(v)+if(v is ViewGroup)(0 until v.childCount).flatMap {nodes(v.getChildAt(it))}else emptyList()
            val category=settings.javaClass.getDeclaredField("category").apply {isAccessible=true}
            val filter=settings.javaClass.getDeclaredMethod("filterSections").apply {isAccessible=true}
            runOnMainSync {category.set(settings,"音とタイミング");filter.invoke(settings)};waitForIdleSync()
            val views=nodes(settings.window.decorView)
            val preview=views.filterIsInstance<JudgeOffsetPreview>().single()
            val frame=preview.javaClass.getDeclaredField("judgeFrame").apply {isAccessible=true}.get(preview) as Bitmap
            val sheetFile=checkNotNull(selectedNotesSheet(targetContext)){"No notes sheet for the active skin"}
            val skinRoot=File(NativeSkin.ensure(targetContext)).canonicalFile
            check(sheetFile.canonicalFile.toPath().startsWith(skinRoot.toPath())){"Preview must use the active skin, not another skin"}
            val sheet=android.graphics.BitmapFactory.decodeFile(sheetFile.path) ?: error("Cannot decode active notes sheet")
            val expected=Bitmap.createBitmap(sheet,0,0,sheet.width/13,sheet.width/13)
            check(frame.sameAs(expected)){"Preview must use exactly the active skin's gameplay target cell"}
            val don=preview.javaClass.getDeclaredField("donNote").apply {isAccessible=true}.get(preview) as Bitmap
            val expectedDon=Bitmap.createBitmap(sheet,sheet.width/13,0,sheet.width/13,sheet.width/13)
            check(don.sameAs(expectedDon) && don.width==frame.width && don.height==frame.height)
            expectedDon.recycle();expected.recycle();sheet.recycle()
            checks+="judge frame and small Don match the active skin's gameplay cells with identical scale"
            val slider=views.filterIsInstance<SeekBar>().single {it.contentDescription==NativeLanguage.text(targetContext,"判定位置")}
            // The category filter re-adds views; force a layout so the
            // preview has a drawable size even when it is off-screen.
            runOnMainSync {
                val width=settings.window.decorView.width.coerceAtLeast(1280)
                preview.measure(View.MeasureSpec.makeMeasureSpec(width,View.MeasureSpec.EXACTLY),
                    View.MeasureSpec.makeMeasureSpec(300,View.MeasureSpec.EXACTLY))
                preview.layout(0,0,preview.measuredWidth,preview.measuredHeight)
            }
            waitForIdleSync()
            check(preview.width>0 && preview.height>0){"Judge offset preview was not laid out"}
            var lastCenter=Float.NEGATIVE_INFINITY
            for(value in listOf(-250,0,250)){
                runOnMainSync {
                    val args=Bundle().apply {putFloat(AccessibilityNodeInfo.ACTION_ARGUMENT_PROGRESS_VALUE,(value+250).toFloat())}
                    if(slider.progress!=value+250)slider.performAccessibilityAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.id,args)
                };waitForIdleSync();Thread.sleep(150)
                check(NativePlayerPreferences.judgeOffset(targetContext)==value)
                val raster=Bitmap.createBitmap(preview.width,preview.height,Bitmap.Config.ARGB_8888)
                runOnMainSync {preview.draw(Canvas(raster))}
                // Read the transform the view actually used; the active
                // skin's target art may share colours with the Don note.
                val destination=preview.javaClass.getDeclaredField("judgeDestination").apply {isAccessible=true}.get(preview) as android.graphics.RectF
                val center=destination.centerX()
                check(center>lastCenter);lastCenter=center
                check(kotlin.math.abs(center-(preview.width*.5f+value*preview.width/1280f))<3)
                File(out,"preview-$value.png").outputStream().use {raster.compress(Bitmap.CompressFormat.PNG,100,it)};raster.recycle()
                val shot=uiAutomation.takeScreenshot() ?: error("No screenshot")
                File(out,"settings-$value.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
                checks+="offset $value persists and draws the small Don at its proportional position"
            }
            check(views.none {it is android.widget.TextView && it.text.toString().contains("試打")})
            check(runCatching {Class.forName("com.drawk.tjapocket.native.TimingPractice")}.isFailure)
            checks+="timing practice row and implementation are absent"
        }
        runOnMainSync {NativePlayerPreferences.save(targetContext,"judge-offset",previous);activity?.finish()}
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks))
            .put("previousOffsetRestored",NativePlayerPreferences.judgeOffset(targetContext)==previous)
            .put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(out,"result.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
