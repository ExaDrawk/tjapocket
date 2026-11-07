package com.drawk.tjapocket

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.graphics.Bitmap
import android.os.Bundle
import android.os.SystemClock
import android.view.WindowManager
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Measure the real published character layer, not the moving backdrop. */
class TrainingCharacterInstrumentation : Instrumentation() {
    private var arguments = Bundle()
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); this.arguments=arguments ?: Bundle(); start() }
    override fun callActivityOnCreate(activity: Activity, state: Bundle?) {
        super.callActivityOnCreate(activity,state)
        activity.setShowWhenLocked(true); activity.setTurnScreenOn(true)
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
    override fun onStart() {
        val output=File(targetContext.filesDir,"character-freeze-proof").apply {mkdirs()}
        val report=JSONObject().put("runId",arguments.getString("runId"))
        var game: NativeGameActivity?=null
        val fixture=File(targetContext.cacheDir,"character-rewind.tja")
        val result=runCatching {
            NativeContent.ensure(targetContext)
            val skin=arguments.getString("directory") ?: NativeSkin.ensure(targetContext)
            report.put("skin",skin).put("characterDirectory",NativeBridge.nativeCharacterRelativeDirectory(skin))
            fixture.writeText("TITLE:Character rewind QA\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n"+"0000,\n".repeat(14)+"1000,\n1000,\n#END\n")
            val transitionTest=arguments.getString("transition")=="true"
            if(transitionTest) {
                val cover=Bitmap.createBitmap(1280,720,Bitmap.Config.ARGB_8888).apply {eraseColor(android.graphics.Color.DKGRAY)}
                MenuTransitionFrameStore.publish(cover,System.nanoTime(),1280,720)
                cover.recycle()
            }
            val activity=startActivitySync(Intent(targetContext,NativeGameActivity::class.java)
                .putExtra("chart",fixture.path).putExtra("skinDir",skin).putExtra("course",3)
                .putExtra(NativeGameActivity.EXTRA_TRAINING,arguments.getString("normal")!="true").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeGameActivity
            game=activity
            fun field(name: String)=activity.javaClass.getDeclaredField(name).apply {isAccessible=true}
            val handle=field("handle");val curtain=field("loadingTransitionView")
            val deadline=SystemClock.uptimeMillis()+90000
            if(transitionTest) {
                val panel=field("trainingView")
                var hiddenSamples=0
                var shown=false
                while(SystemClock.uptimeMillis()<deadline && !shown) {
                    runOnMainSync {
                        val view=panel.get(activity) as? android.view.View
                        val h=handle.getLong(activity)
                        val entering=h!=0L && JSONObject(NativeBridge.nativeTrainingState(h)).optBoolean("entering")
                        if(curtain.get(activity)!=null || entering) {
                            check(view?.isShown!=true) {"Training bar appeared above the loading scene or opening curtain"}
                            hiddenSamples++
                        } else shown=view?.isShown==true
                    }
                    Thread.sleep(16)
                }
                check(hiddenSamples>0 && shown) {"Did not observe both hidden transition and visible training UI"}
                report.put("transitionHiddenSamples",hiddenSamples).put("trainingVisibleAfterTransition",shown)
                val shot=uiAutomation.takeScreenshot() ?: error("Screenshot unavailable")
                File(output,"afterTransition.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
                return@runCatching
            }
            while(SystemClock.uptimeMillis()<deadline && (handle.getLong(activity)==0L || curtain.get(activity)!=null || NativeBridge.nativeNowMs(handle.getLong(activity))<2500)) Thread.sleep(50)
            check(handle.getLong(activity)!=0L && curtain.get(activity)==null)
            val action=activity.javaClass.getDeclaredMethod("trainingAction",Int::class.javaPrimitiveType,Double::class.javaPrimitiveType).apply {isAccessible=true}
            fun act(command: Int,value: Double=0.0) { runOnMainSync {action.invoke(activity,command,value)};Thread.sleep(100) }
            val bitmaps=field("characterBitmaps");val displayed=field("backgroundDisplayedFrame")
            fun sample(name: String): List<Int> {
                val hashes=ArrayList<Int>()
                repeat(12) {
                    var hash: Int?=null
                    runOnMainSync {
                        @Suppress("UNCHECKED_CAST")
                        val images=bitmaps.get(activity) as? Array<Bitmap>
                        images?.getOrNull(displayed.getInt(activity))?.let { bitmap ->
                            val pixels=IntArray(bitmap.width*bitmap.height)
                            bitmap.getPixels(pixels,0,bitmap.width,0,0,bitmap.width,bitmap.height)
                            check(pixels.any {p->p ushr 24!=0}) {"Character layer is empty"}
                            hash=pixels.contentHashCode()
                        }
                    }
                    hash?.let {hashes+=it};Thread.sleep(80)
                }
                report.put(name,JSONArray(hashes)).put(name+"Unique",hashes.distinct().size)
                val shot=uiAutomation.takeScreenshot() ?: error("Screenshot unavailable")
                File(output,"$name.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
                return hashes
            }
            if(arguments.getString("normal")=="true") {
                check(sample("ordinaryPlayback").distinct().size>1) {"Ordinary character animation regressed"}
                return@runCatching
            }
            act(0);act(15,20000.0);act(11);Thread.sleep(400)
            check(sample("beforeRewind").distinct().size>1) {"Character was already frozen before rewind"}
            act(0);act(15,1000.0);act(11);Thread.sleep(300)
            check(sample("afterRewind").distinct().size>1) {"Published character layer froze after rewinding from 20s to 1s"}
            act(0);act(15,500.0);act(4,-1.0);act(11);Thread.sleep(300)
            check(sample("afterSecondRewindAndRateChange").distinct().size>1) {"Character froze after repeated rewind and rate change"}
            report.put("audioUnderruns",(field("audioTrack").get(activity) as android.media.AudioTrack).underrunCount)
            act(0)
            val pausedAt=NativeBridge.nativeNowMs(handle.getLong(activity))
            val pausedHashes=ArrayList<Int>()
            val pausedBitmap=Bitmap.createBitmap(384,216,Bitmap.Config.ARGB_8888)
            val pausedPixels=IntArray(384*216)
            repeat(8) {
                check(NativeBridge.nativeRenderBackgroundBitmap(handle.getLong(activity),pausedBitmap,384,216,384,216,0,true,true))
                pausedBitmap.getPixels(pausedPixels,0,384,0,0,384,216)
                check(pausedPixels.any {pixel -> pixel ushr 24!=0})
                pausedHashes+=pausedPixels.contentHashCode()
                Thread.sleep(100)
            }
            pausedBitmap.recycle()
            check(kotlin.math.abs(NativeBridge.nativeNowMs(handle.getLong(activity))-pausedAt)<1)
            report.put("pausedUnique",pausedHashes.distinct().size)
            check(pausedHashes.distinct().size>1) {"Character froze while training chart time was paused"}
        }
        if(result.isFailure) {
            uiAutomation.takeScreenshot()?.let {shot->
                File(output,"failure.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
            }
        }
        game?.let {runOnMainSync {it.finish()}}
        fixture.delete()
        report.put("passed",result.isSuccess).put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(output,"result.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
