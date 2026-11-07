package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONObject
import org.json.JSONArray

class TrainingMarkerAssetsInstrumentation: Instrumentation() {
    override fun onCreate(arguments:Bundle?) {super.onCreate(arguments);start()}
    override fun onStart() {
        val output=File(targetContext.filesDir,"training-marker-assets-proof").apply {mkdirs()}
        val checks=mutableListOf<String>()
        val result=runCatching {
            val pocket=File(NativeSkin.ensure(targetContext,"pocket-simple"),"Graphics/5_Game/19_Training")
            check(File(pocket,"GoGoRange.png").isFile)
            val state=JSONObject("""{"paused":true,"time":0,"end":10000,"gogoRanges":[[2000,4000]],"bookmarks":[[2,6000]]}""")
            fun render(name:String, assets:List<String>, markers:Boolean=true):IntArray {
                val folder=File(output,name).apply {mkdirs()}
                File(folder,"SkinConfig.ini").writeText("Resolution=1280,720\n")
                val images=File(folder,"Graphics/5_Game/19_Training").apply {mkdirs()}
                assets.forEach {File(pocket,"$it.png").copyTo(File(images,"$it.png"),overwrite=true)}
                var bitmap:Bitmap?=null
                var failure:Throwable?=null
                runOnMainSync {try {
                    val view=NativeTrainingView(targetContext,folder.path){_,_->}
                    view.update(if(markers)state else JSONObject(state.toString()).put("gogoRanges",JSONArray()).put("bookmarks",JSONArray()))
                    view.measure(View.MeasureSpec.makeMeasureSpec(1280,View.MeasureSpec.EXACTLY),View.MeasureSpec.makeMeasureSpec(720,View.MeasureSpec.EXACTLY))
                    view.layout(0,0,1280,720)
                    bitmap=Bitmap.createBitmap(1280,720,Bitmap.Config.ARGB_8888).also {view.draw(Canvas(it))}
                } catch(error:Throwable){failure=error}}
                failure?.let {throw it}
                val b=bitmap!!;File(output,"$name.png").outputStream().use {b.compress(Bitmap.CompressFormat.PNG,100,it)}
                return IntArray(1280*720).also {b.getPixels(it,0,1280,0,0,1280,720);b.recycle()}
            }
            val all=render("all-assets",listOf("GoGoPoint","GoGoRange","JumpPoint"))
            val noLine=render("no-line",listOf("GoGoPoint","JumpPoint"))
            val noMarkers=render("no-markers",emptyList())
            val empty=render("no-events",emptyList(),false)
            fun difference(a:IntArray,b:IntArray,left:Int,top:Int,right:Int,bottom:Int)=
                (top until bottom).sumOf {y->(left until right).count {x->a[y*1280+x]!=b[y*1280+x]}}
            check(difference(all,noLine,490,409,590,412)>0)
            checks+="dedicated GoGoRange image draws the interval line"
            check(difference(noLine,noMarkers,490,409,590,412)==0)
            checks+="missing GoGoRange image draws no generated line"
            check(difference(all,noLine,460,396,475,408)==0)
            checks+="existing GoGoPoint marker is retained independently of line image"
            check(difference(noMarkers,empty,0,350,1280,450)==0)
            checks+="missing GoGoPoint and JumpPoint images draw no substitute markers"
            val lineOnly=render("line-without-marker",listOf("GoGoRange"))
            check(lineOnly.contentEquals(noMarkers))
            checks+="line without a GOGO marker does not invent a marker or position"
        }
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(output,"manifest.json").writeText(report.toString(2));finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
