package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Context
import android.content.Intent
import android.os.Bundle
import com.drawk.tjapocket.native.*
import org.json.JSONObject
import java.io.File
import java.util.UUID

class TrainingOptionsInstrumentation : Instrumentation() {
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); start() }
    override fun onStart() {
        val settings=targetContext.getSharedPreferences("game-settings",Context.MODE_PRIVATE)
        val options=targetContext.getSharedPreferences("play-options",Context.MODE_PRIVATE)
        val oldTraining=if(settings.contains("training-mode")) settings.getBoolean("training-mode",false) else null
        val oldOptions=options.getString("source-options",null)
        val oldAuto=if(options.contains("auto-play")) options.getBoolean("auto-play",false) else null
        val report=JSONObject()
        val output=File(targetContext.getExternalFilesDir(null),"verification/training-options").apply { mkdirs() }
        var activity: NativeDifficultyActivity?=null
        val result=runCatching {
            PlayOptionPreferences.saveTraining(targetContext,false)
            val dir=File(targetContext.filesDir,"training-options-qa/${UUID.randomUUID()}").apply { mkdirs() }
            val chart=File(dir,"options.tja").apply { writeText("TITLE:Options QA\nBPM:137.5\nCOURSE:Oni\nLEVEL:1\n#START\n1000,\n1000,\n#END\n") }
            if(NativeSkin.refreshAvailable(targetContext).none {it.id=="jpn-nijiiro"}) {
                report.put("skipped",true).put("reason","required skin/chart not bundled")
                return@runCatching
            }
            val skin=NativeSkin.ensure(targetContext,"jpn-nijiiro")
            activity=startActivitySync(Intent(targetContext,NativeDifficultyActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                putExtra(NativeDifficultyActivity.EXTRA_CHART,chart.path)
                putExtra(NativeDifficultyActivity.EXTRA_SKIN,skin)
            }) as NativeDifficultyActivity
            val screen=activity
            val handle=screen.javaClass.getDeclaredField("handle").apply { isAccessible=true }
            val deadline=System.currentTimeMillis()+90000
            while(handle.getLong(screen)==0L && System.currentTimeMillis()<deadline) Thread.sleep(100)
            check(handle.getLong(screen)!=0L) { "Difficulty screen did not load" }
            check(NativeBridge.nativeDifficultyBaseBpm(handle.getLong(screen))==137.5) { "Selected chart base BPM was lost" }
            report.put("chartBaseBpm",NativeBridge.nativeDifficultyBaseBpm(handle.getLong(screen)))
            val open=screen.javaClass.getDeclaredMethod("openPlayOptions").apply { isAccessible=true }
            val input=screen.javaClass.getDeclaredMethod("playOptionsInput",Int::class.javaPrimitiveType).apply { isAccessible=true }
            val visible=screen.javaClass.getDeclaredField("playOptionsVisible").apply { isAccessible=true }
            val openDeadline=System.currentTimeMillis()+15000
            while(!visible.getBoolean(screen) && System.currentTimeMillis()<openDeadline) {
                runOnMainSync { open.invoke(screen) }
                if(!visible.getBoolean(screen)) Thread.sleep(200)
            }
            check(visible.getBoolean(screen)) { "Play options did not open" }
            Thread.sleep(500)
            runOnMainSync { repeat(4) { input.invoke(screen,3) }; input.invoke(screen,1) }
            Thread.sleep(300)
            val shot=uiAutomation.takeScreenshot()
            File(output,"play-options.png").outputStream().use { shot.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) };shot.recycle()
            runOnMainSync { input.invoke(screen,5) }
            val saveDeadline=System.currentTimeMillis()+10000
            while(!PlayOptionPreferences.training(targetContext) && System.currentTimeMillis()<saveDeadline) Thread.sleep(50)
            check(PlayOptionPreferences.training(targetContext)) { "Play options did not enable training mode" }
            check(PlayOptionPreferences.options(targetContext).split(',')[7]=="1")
            report.put("checks",org.json.JSONArray(listOf("difficulty play options switched training mode on", "shared setting reflects the selection")))
        }
        runCatching { activity?.let { runOnMainSync { it.finish() } } }
        settings.edit().also { if(oldTraining==null) it.remove("training-mode") else it.putBoolean("training-mode",oldTraining) }.commit()
        options.edit().also {
            if(oldOptions==null) it.remove("source-options") else it.putString("source-options",oldOptions)
            if(oldAuto==null) it.remove("auto-play") else it.putBoolean("auto-play",oldAuto)
        }.commit()
        report.put("passed",result.isSuccess).put("error",result.exceptionOrNull()?.stackTraceToString().orEmpty())
            .put("package",targetContext.packageName).put("api",android.os.Build.VERSION.SDK_INT)
        File(output,"manifest.json").writeText(report.toString(2))
        finish(if(result.isSuccess) 0 else 1,Bundle().apply { putString("result",report.toString(2)) })
    }
}
