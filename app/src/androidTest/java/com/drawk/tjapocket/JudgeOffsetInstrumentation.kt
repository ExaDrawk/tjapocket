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
            val sheet=targetContext.assets.open("skins/pocket-simple/Graphics/5_Game/Notes.png").use {android.graphics.BitmapFactory.decodeStream(it)!!}
            val expected=Bitmap.createBitmap(sheet,0,0,sheet.width/13,sheet.width/13)
            check(frame.sameAs(expected)){"Preview must use exactly the gameplay target cell"}
            val don=preview.javaClass.getDeclaredField("donNote").apply {isAccessible=true}.get(preview) as Bitmap
            val expectedDon=Bitmap.createBitmap(sheet,sheet.width/13,0,sheet.width/13,sheet.width/13)
            check(don.sameAs(expectedDon) && don.width==frame.width && don.height==frame.height)
            expectedDon.recycle();expected.recycle();sheet.recycle()
            checks+="judge frame and small Don match Pocket Simple gameplay cells with identical scale"
            val slider=views.filterIsInstance<SeekBar>().single {it.contentDescription==NativeLanguage.text(targetContext,"判定位置")}
            runOnMainSync {preview.requestRectangleOnScreen(android.graphics.Rect(0,0,preview.width,preview.height),true)}
            waitForIdleSync()
            var lastCenter=Float.NEGATIVE_INFINITY
            for(value in listOf(-250,0,250)){
                runOnMainSync {
                    val args=Bundle().apply {putFloat(AccessibilityNodeInfo.ACTION_ARGUMENT_PROGRESS_VALUE,(value+250).toFloat())}
                    if(slider.progress!=value+250)slider.performAccessibilityAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_PROGRESS.id,args)
                };waitForIdleSync();Thread.sleep(150)
                check(NativePlayerPreferences.judgeOffset(targetContext)==value)
                val raster=Bitmap.createBitmap(preview.width,preview.height,Bitmap.Config.ARGB_8888)
                runOnMainSync {preview.draw(Canvas(raster))}
                var xsum=0L;var count=0
                for(y in 0 until raster.height/2)for(x in 0 until raster.width){
                    val color=raster.getPixel(x,y)
                    if(android.graphics.Color.red(color)>180 && android.graphics.Color.green(color)<125 && android.graphics.Color.blue(color)<125){xsum+=x;count++}
                }
                check(count>20);val center=xsum.toFloat()/count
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
