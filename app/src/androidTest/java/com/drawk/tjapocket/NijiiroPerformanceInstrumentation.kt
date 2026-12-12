package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.graphics.Bitmap
import android.os.Bundle
import android.os.SystemClock
import android.view.Choreographer
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Device-only profiling: preserve display settings and import as the application's UID. */
class NijiiroPerformanceInstrumentation:Instrumentation(){
    override fun callActivityOnCreate(activity: android.app.Activity, state: Bundle?) {
        super.callActivityOnCreate(activity, state)
        // Device QA may start while keyguard is showing. Display this activity
        // above it through the normal API; never change or dismiss a secure lock.
        activity.setShowWhenLocked(true)
        activity.setTurnScreenOn(true)
        activity.window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
    private var arguments=Bundle()
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);this.arguments=arguments ?: Bundle();start()}
    override fun onStart(){
        val official=arguments.getString("skin")=="official"
        val out=File(targetContext.filesDir,if(official)"official-performance-proof" else "nijiiro-performance-proof").apply {mkdirs()}
        val previousSkin=NativeSkin.selectedId(targetContext)
        val report=JSONObject().put("runId",arguments.getString("runId"));var game:NativeGameActivity?=null
        val result=runCatching {
            val content=NativeContent.ensure(targetContext)
            var skin=NativeSkin.refreshAvailable(targetContext).firstOrNull {if(official)it.label.contains("Open-World",true) else it.id=="jpn-nijiiro" || it.label=="Nijiiro Style" || it.assets.name=="Nijiiro Style"}
            if(skin==null){
                val archive=File(arguments.getString("archive","/data/local/tmp/nijiirostyle-qa.zip"))
                if(official || !archive.isFile){
                    report.put("skipped",true).put("reason","required skin/chart not bundled")
                    return@runCatching
                }
                val stage=File(targetContext.cacheDir,"nijiiro-import-${SystemClock.uptimeMillis()}").apply {check(mkdirs())}
                NativeSongImporter.extract(archive,stage,NativeDocumentTree.Budget())
                val source=File(stage,"Nijiiro Style");check(File(source,"SkinConfig.ini").isFile)
                val storage=NativeSongStorage(targetContext,kind="System")
                NativeAssetImporter.commit(NativeAssetImporter.Batch(stage,listOf(source to "Nijiiro Style")),storage,storage.root)
                storage.refresh()
                skin=NativeSkin.refreshAvailable(targetContext).first {it.assets.name=="Nijiiro Style"}
            }
            check(NativeSkin.select(targetContext,skin.id))
            val directory=NativeSkin.ensure(targetContext,skin.id)
            report.put("skinId",skin.id).put("skinDirectory",directory)
            report.put("backgroundFiles",JSONArray(File(directory,"Graphics/5_Game/5_Background").walkTopDown().filter {it.isFile}.map {it.relativeTo(File(directory)).invariantSeparatorsPath}.toList()))
            var parity: Result<Int>? = null
            runOnMainSync { parity = runCatching { checkEndingTexturePixels(NativeGameActivity()) } }
            report.put("endingPixelParityCases",parity!!.getOrThrow())
            if(arguments.getString("parityOnly")=="true")return@runCatching
            val fixture=File(targetContext.cacheDir,"nijiiro-performance.tja").apply {writeText("TITLE:Nijiiro frame pacing\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n"+"1111111111111111,\n".repeat(10)+"#MEASURE 8/1\n5000000000000008,\n#END\n")}
            val activity=startActivitySync(Intent(targetContext,NativeGameActivity::class.java).putExtra("chart",fixture.path)
                .putExtra("skinDir",directory).putExtra("course",3).putExtra("autoPlay",true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeGameActivity
            game=activity
            fun field(name:String)=activity.javaClass.getDeclaredField(name).apply {isAccessible=true}
            val handle=field("handle");val curtain=field("loadingTransitionView")
            val deadline=SystemClock.uptimeMillis()+90000
            while(SystemClock.uptimeMillis()<deadline && (handle.getLong(activity)==0L || curtain.get(activity)!=null || NativeBridge.nativeNowMs(handle.getLong(activity))<2500))Thread.sleep(50)
            check(handle.getLong(activity)!=0L && curtain.get(activity)==null)
            report.put("requestedHz",field("requestedRefreshRate").getFloat(activity)).put("hardwareNotes",field("hardwareSpriteMode").getBoolean(activity))
            fun shot(name:String){
                val image=uiAutomation.takeScreenshot() ?: error("Screenshot unavailable")
                File(out,"$name.png").outputStream().use {image.compress(Bitmap.CompressFormat.PNG,100,it)};image.recycle()
            }
            fun sample(label:String,duration:Long):JSONObject {
                val pool=field("backgroundSpriteFrames").get(activity) as HardwareSpriteFramePool
                val stride=field("noteSpriteStride").getInt(activity)
                val previousCommands=FloatArray((field("cachedBackgroundSpriteCommands").get(activity) as FloatArray).size)
                val deltas=mutableListOf<Long>();val windowDeltas=mutableListOf<Long>();val noteDeltas=mutableListOf<Long>();val stalls=JSONArray()
                val noteTime=field("lastContinuousGpuNoteFrameNs");var lastNote=0L
                val audio=field("audioTrack").get(activity) as android.media.AudioTrack
                val underruns=audio.underrunCount
                var previousCount=-1;var lastFresh=0L;var lastFrame=0L;var samples=0;var fresh=0
                val start=SystemClock.elapsedRealtimeNanos()
                val attempts=activity.backgroundSpriteAttempts;val successes=activity.backgroundSpriteSuccesses;val busy=activity.backgroundSpriteBusy
                val callback=object:Choreographer.FrameCallback {
                    override fun doFrame(time:Long){
                        if(lastFrame!=0L){windowDeltas+=(time-lastFrame);if(time-lastFrame>25000000L)stalls.put(JSONObject().put("uptimeMs",SystemClock.uptimeMillis()).put("deltaMs",(time-lastFrame)/1e6))};lastFrame=time;samples++
                        val note=noteTime.getLong(activity)
                        if(note!=0L && note!=lastNote){if(lastNote!=0L)noteDeltas+=note-lastNote;lastNote=note}
                        val slot=pool.acquire()
                        if(slot!=null){
                            val size=slot.count*stride
                            var changed=slot.count!=previousCount
                            if(!changed)for(i in 0 until size)if(slot.commands[i].toBits()!=previousCommands[i].toBits()){changed=true;break}
                            if(changed){
                                slot.commands.copyInto(previousCommands,endIndex=size);previousCount=slot.count
                                if(lastFresh!=0L)deltas+=(time-lastFresh);lastFresh=time;fresh++
                            }
                            pool.release(slot)
                        }
                        Choreographer.getInstance().postFrameCallback(this)
                    }
                }
                runOnMainSync {Choreographer.getInstance().postFrameCallback(callback)}
                android.util.Log.i("TjaNijiiroQA","phase=$label begin songMs=${NativeBridge.nativeNowMs(handle.getLong(activity))}")
                Thread.sleep(duration)
                runOnMainSync {Choreographer.getInstance().removeFrameCallback(callback)}
                val elapsed=(SystemClock.elapsedRealtimeNanos()-start)/1e9
                fun stats(values:List<Long>):JSONObject {
                    if(values.isEmpty())return JSONObject().put("samples",0)
                    val sorted=values.sorted();return JSONObject().put("samples",values.size).put("meanMs",values.average()/1e6)
                        .put("p50Ms",sorted[sorted.lastIndex/2]/1e6).put("p95Ms",sorted[(sorted.lastIndex*.95).toInt()]/1e6)
                        .put("maxMs",sorted.last()/1e6).put("over25ms",values.count {it>25000000L})
                }
                val state=LongArray(20);NativeBridge.nativeResult(handle.getLong(activity),state)
                val gpu=(field("gpuNoteFrameDeltasUs").get(activity) as LongArray).filter {it>0}.map {it*1000}
                val result=JSONObject().put("durationSeconds",elapsed).put("windowCallbacks",samples).put("freshBackgroundSamples",fresh)
                    .put("backgroundCollectionAttempts",activity.backgroundSpriteAttempts-attempts)
                    .put("backgroundCollectionSuccesses",activity.backgroundSpriteSuccesses-successes)
                    .put("backgroundCollectionBusy",activity.backgroundSpriteBusy-busy)
                    .put("observedBackgroundChangesHz",fresh/elapsed).put("backgroundCommandIntervals",stats(deltas))
                    .put("windowStalls",stalls).put("windowIntervals",stats(windowDeltas)).put("last128NoteDrawIntervals",stats(gpu)).put("result",JSONArray(state.toList()))
                    .put("allNoteDrawIntervals",stats(noteDeltas)).put("audioUnderruns",audio.underrunCount-underruns)
                    .put("gpuBackground",field("gpuBackgroundMode").getBoolean(activity))
                    .put("gpuEnding",field("gpuEndingEnabled").getBoolean(activity)).put("endingShown",field("endingShown").getBoolean(activity))
                android.util.Log.i("TjaNijiiroQA","phase=$label end $result")
                shot(label);return result
            }
            while(NativeBridge.nativeNowMs(handle.getLong(activity))<4000)Thread.sleep(50)
            report.put("normal",sample("normal",4000))
            val clearResult=LongArray(20)
            do {NativeBridge.nativeResult(handle.getLong(activity),clearResult);if(Double.fromBits(clearResult[8])>=70.0)break;Thread.sleep(20)}while(true)
            report.put("clearTransition",sample("clear-transition",5000))
            while(NativeBridge.nativeNowMs(handle.getLong(activity))<22000)Thread.sleep(50)
            report.put("fullGauge",sample("full-gauge",12000))
            val gauge=LongArray(20);NativeBridge.nativeResult(handle.getLong(activity),gauge)
            check(Double.fromBits(gauge[8])>=80.0){"Clear background was not exercised: ${Double.fromBits(gauge[8])}"}
            if(arguments.getString("ending")=="true"){
                while(NativeBridge.nativeNowMs(handle.getLong(activity))<35000)Thread.sleep(30)
                report.put("endingTransition",sample("ending-transition",arguments.getString("endingDurationMs", "5000").toLong()))
                check(field("endingShown").getBoolean(activity)){"Song clear animation was not exercised"}
            }
            if(arguments.getString("smooth")=="true"){
                for(key in listOf("normal","clearTransition","fullGauge")){
                    val phase=report.getJSONObject(key)
                    check(phase.getLong("backgroundCollectionBusy")==0L){"$key still drops background frames on Session contention"}
                    check(phase.getDouble("observedBackgroundChangesHz")>=report.getDouble("requestedHz")*.9){"$key background updates too slow"}
                    check(phase.getJSONObject("allNoteDrawIntervals").getDouble("p95Ms")<25){"$key note pacing regressed"}
                    check(phase.getInt("audioUnderruns")==0){"$key audio underrun"}
                }
                report.optJSONObject("endingTransition")?.let {phase->
                    check(phase.getBoolean("gpuEnding")){"Ending fell back to CPU"}
                    check(phase.getJSONObject("allNoteDrawIntervals").getDouble("p95Ms")<25){"Ending pacing regressed"}
                    check(phase.getInt("audioUnderruns")==0){"Ending audio underrun"}
                }
            }
            runOnMainSync {activity.finish()};game=null;fixture.delete()
            report.put("contentRoot",content.path)
        }
        game?.let {runOnMainSync {it.finish()}}
        if(official)NativeSkin.select(targetContext,previousSkin)
        report.put("passed",result.isSuccess).put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(out,"result.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
