package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import com.drawk.tjapocket.native.*
import com.google.android.gms.ads.AdView
import java.io.File
import org.json.JSONObject

/** Real SDK test-ad delivery and practice-mode placement on the connected device. */
class TrainingBannerInstrumentation : Instrumentation() {
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); start() }
    override fun onStart() {
        val proof=File(targetContext.getExternalFilesDir(null),"verification/training-banner").apply { mkdirs() }
        val report=JSONObject()
        val result=runCatching {
            check(BuildConfig.DEBUG && BuildConfig.FIXED_BANNER_AD_UNIT_ID=="x")
            NativeContent.ensure(targetContext)
            val skin=NativeSkin.ensure(targetContext,"pocket-simple")
            val chart=File(proof,"banner-qa.tja").apply { writeText("TITLE:Training Banner Test\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n"+"1000,\n2000,\n".repeat(60)+"#END\n") }
            val game=startActivitySync(Intent(targetContext,NativeGameActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                putExtra(NativeGameActivity.EXTRA_CHART,chart.path)
                putExtra(NativeGameActivity.EXTRA_SKIN,skin)
                putExtra(NativeGameActivity.EXTRA_COURSE,3)
                putExtra(NativeGameActivity.EXTRA_TRAINING,true)
            }) as NativeGameActivity
            fun views(v:View):List<View> = listOf(v)+if(v is ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
            var ad:AdView?=null
            val deadline=System.currentTimeMillis()+150000
            while(System.currentTimeMillis()<deadline) {
                runOnMainSync { ad=views(game.window.decorView).filterIsInstance<AdView>().firstOrNull {it.responseInfo?.responseId!=null && it.isShown} }
                if(ad!=null)break
                Thread.sleep(250)
            }
            fun capture(name:String) {
                uiAutomation.takeScreenshot()!!.let { b->File(proof,"$name.png").outputStream().use {b.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};b.recycle() }
            }
            capture("training-banner")
            check(ad!=null) {"SDK test banner was not delivered; inspect logcat and screenshot"}
            report.put("testAdUnit",BuildConfig.FIXED_BANNER_AD_UNIT_ID)
            report.put("responseId",ad!!.responseInfo!!.responseId)
            val at=IntArray(2)
            runOnMainSync { ad!!.getLocationOnScreen(at);report.put("x",at[0]).put("y",at[1]).put("width",ad!!.width).put("height",ad!!.height) }
            Thread.sleep(5000)
            check(ad!!.isShown)
            capture("training-banner-after-five-seconds")
            report.put("remainsVisible",true)
        }
        report.put("passed",result.isSuccess).put("error",result.exceptionOrNull()?.stackTraceToString().orEmpty())
        File(proof,"result.json").writeText(report.toString(2))
        finish(if(result.isSuccess)0 else 1,Bundle().apply {putString("result",report.toString(2))})
    }
}
