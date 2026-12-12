package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import com.drawk.tjapocket.native.*
import org.json.JSONObject
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Device acceptance: real Activity, AudioTrack, native engine and skin assets. */
class TrainingInstrumentation : Instrumentation() {
    override fun callActivityOnCreate(activity: android.app.Activity, state: Bundle?) {
        super.callActivityOnCreate(activity, state)
        activity.setShowWhenLocked(true)
        activity.setTurnScreenOn(true)
        activity.window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }
    private var arguments=Bundle()
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); this.arguments=arguments ?: Bundle(); start() }
    override fun onStart() {
        val report=JSONObject(); val checks=mutableListOf<String>()
        var activity: NativeGameActivity?=null
        val output=File(targetContext.getExternalFilesDir(null),"verification/training-${arguments.getString("skin","pocket-simple")}${arguments.getString("language")?.let { "-$it" }.orEmpty()}").also { check(it.mkdirs() || it.isDirectory) }
        val languagePrefs=targetContext.getSharedPreferences("game-settings",android.content.Context.MODE_PRIVATE)
        val previousTraining=if(languagePrefs.contains("training-mode")) languagePrefs.getBoolean("training-mode",false) else null
        val optionsPrefs=targetContext.getSharedPreferences("play-options",android.content.Context.MODE_PRIVATE)
        val previousOptions=optionsPrefs.getString("source-options",null)
        val previousAuto=if(optionsPrefs.contains("auto-play")) optionsPrefs.getBoolean("auto-play",false) else null
        val playerPrefs=targetContext.getSharedPreferences("player-controls",android.content.Context.MODE_PRIVATE)
        val previousFixedBpm=if(playerPrefs.contains("fixed-bpm")) playerPrefs.getInt("fixed-bpm",0) else null
        val previousFixedBpmValue=if(playerPrefs.contains("fixed-bpm-value")) playerPrefs.getFloat("fixed-bpm-value",0f) else null
        val previousFixedScroll=if(playerPrefs.contains("training-fixed-scroll")) playerPrefs.getFloat("training-fixed-scroll",0f) else null
        NativePlayerPreferences.saveFixedScrollMode(targetContext,0f,0f)
        val previousMeter=playerPrefs.getInt("judge-count-display",0)
        playerPrefs.edit().putInt("judge-count-display",0).commit()
        val previousLanguage=languagePrefs.getString("language",null)
        val language=arguments.getString("language","ja")
        languagePrefs.edit().putString("language",language).commit()
        val result=runCatching {
            NativeLanguage.sync(targetContext)
            NativeContent.ensure(targetContext)
            PlayOptionPreferences.saveTraining(targetContext,true)
            check(PlayOptionPreferences.options(targetContext).split(',')[7]=="1")
            val options=PlayOptionPreferences.options(targetContext).split(',').toMutableList()
            options[7]="0"
            PlayOptionPreferences.saveOptions(targetContext,options.joinToString(","))
            check(!PlayOptionPreferences.training(targetContext))
            options[7]="1"
            PlayOptionPreferences.saveOptions(targetContext,options.joinToString(","))
            check(PlayOptionPreferences.training(targetContext))
            checks+="settings and play options share the training mode value in both directions"
            fun saves(): Map<String,String> {
                val root=File(targetContext.filesDir,"save")
                return root.walkTopDown().filter { it.isFile }.associate { file ->
                    file.relativeTo(root).path to java.security.MessageDigest.getInstance("SHA-256").digest(file.readBytes()).joinToString("") { "%02x".format(it) }
                }
            }
            val previousSaves=saves()
            val imported=arguments.getString("archive")?.let { path ->
                val dest=File(targetContext.filesDir,"training-official-import").also { check(it.mkdirs() || it.isDirectory) }
                java.util.zip.ZipInputStream(File(path).inputStream().buffered()).use { zip ->
                    while(true) {
                        val entry=zip.nextEntry ?: break
                        val file=File(dest,entry.name).canonicalFile
                        check(file.path.startsWith(dest.canonicalPath+File.separator))
                        if(entry.isDirectory) check(file.mkdirs() || file.isDirectory) else {
                            check(file.parentFile!!.mkdirs() || file.parentFile!!.isDirectory)
                            file.outputStream().use { zip.copyTo(it) }
                        }
                        zip.closeEntry()
                    }
                }
                dest.path
            }
            val skin=imported ?: arguments.getString("directory") ?: NativeSkin.ensure(targetContext,"pocket-simple")
            val required=listOf("Down","BigTaiko","ProgressBar_Red","ProgressBar_White","GoGoPoint","JumpPoint","Background_Up","BigNumber","SmallNumber","Speed_Measure")
            required.forEach { name -> check(File(skin,"Graphics/5_Game/19_Training/$name.png").isFile) }
            checks+="all ten training textures present"
            report.put("skinConfig",JSONObject(NativeBridge.nativeTrainingSkinConfig(skin)))
            val fixture=File(targetContext.filesDir,"training-qa/${java.util.UUID.randomUUID()}").also { check(it.mkdirs() || it.isDirectory) }
            val audio=File(fixture,"clock.wav")
            val samples=48000*90
            val pcm=ByteBuffer.allocate(44+samples*2).order(ByteOrder.LITTLE_ENDIAN)
            pcm.put("RIFF".toByteArray()).putInt(36+samples*2).put("WAVEfmt ".toByteArray()).putInt(16)
                .putShort(1).putShort(1).putInt(48000).putInt(96000).putShort(2).putShort(16).put("data".toByteArray()).putInt(samples*2)
            repeat(samples) { i -> pcm.putShort((kotlin.math.sin(i*2*Math.PI*440/48000)*1500).toInt().toShort()) }
            audio.writeBytes(pcm.array())
            val chart=File(fixture,"training.tja").apply { writeText("TITLE:Training QA\nBPM:120\nWAVE:clock.wav\nCOURSE:Oni\nLEVEL:1\n#START\n1000,\n#GOGOSTART\n2000,\n#GOGOEND\n#BPMCHANGE 150\n5008,\n#DELAY 0.25\n1000,\n2000,\n1000,\n" + "1000,\n".repeat(40) + "#END\n") }
            if(arguments.getString("branch")=="true") chart.writeText(chart.readText().replace("#END","#BRANCHSTART p,50,80\n#N\n1000,\n#E\n2000,\n#M\n3000,\n#BRANCHEND\n#END"))
            activity=startActivitySync(Intent(targetContext,NativeGameActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                putExtra(NativeGameActivity.EXTRA_CHART,chart.path); putExtra(NativeGameActivity.EXTRA_AUDIO,audio.path)
                putExtra(NativeGameActivity.EXTRA_SKIN,skin); putExtra(NativeGameActivity.EXTRA_COURSE,3)
                putExtra(NativeGameActivity.EXTRA_LEAD_IN,1000.0); putExtra(NativeGameActivity.EXTRA_TRAINING,true)
            }) as NativeGameActivity
            val game=activity
            val handleField=game.javaClass.getDeclaredField("handle").apply { isAccessible=true }
            fun handle()=handleField.getLong(game)
            val deadline=System.currentTimeMillis()+90000
            while(handle()==0L && System.currentTimeMillis()<deadline) Thread.sleep(100)
            check(handle()!=0L) { "Native session did not load" }
            fun gameFocused(): Boolean { var focused=false; runOnMainSync { focused=game.hasWindowFocus() }; return focused }
            val focusDeadline=System.currentTimeMillis()+30000
            while(!gameFocused() && System.currentTimeMillis()<focusDeadline) Thread.sleep(500)
            check(gameFocused()) { "Game window never gained focus; another activity is covering it" }
            check(NativeBridge.nativeSongBaseBpm(handle())==120.0)
            // A native handle is published before the loading curtain yields to gameplay.
            // Do not race that transition by pressing pause on its first frame.
            val playableDeadline=System.currentTimeMillis()+30000
            val curtain=game.javaClass.getDeclaredField("loadingTransitionView").apply { isAccessible=true }
            while((NativeBridge.nativeNowMs(handle())<2500.0 || curtain.get(game)!=null) && System.currentTimeMillis()<playableDeadline) Thread.sleep(100)
            check(NativeBridge.nativeNowMs(handle())>=2500.0 && curtain.get(game)==null) { "Gameplay clock did not start" }
            fun state()=JSONObject(NativeBridge.nativeTrainingState(handle()))
            fun views(view: View): List<View> = listOf(view)+if(view is ViewGroup) (0 until view.childCount).flatMap { views(view.getChildAt(it)) } else emptyList()
            fun click(label: String) {
                val translated=NativeLanguage.text(targetContext,label)
                val descriptions=(if(label=="目印")listOf("目印","目印を付ける","目印を外す")else listOf(label)).map {NativeLanguage.text(targetContext,it)}
                val until=System.currentTimeMillis()+20000
                var done=false
                while(!done && System.currentTimeMillis()<until) {
                    fun nodes(node: android.view.accessibility.AccessibilityNodeInfo): List<android.view.accessibility.AccessibilityNodeInfo> =
                        listOf(node)+(0 until node.childCount).flatMap { i -> node.getChild(i)?.let { nodes(it) }.orEmpty() }
                    val root=uiAutomation.rootInActiveWindow
                    val available=root?.takeIf { it.packageName?.toString()==targetContext.packageName }?.let { nodes(it) }.orEmpty()
                    val target=available.filter { it.isClickable && (it.text?.toString()?.equals(translated,ignoreCase=true)==true || it.contentDescription?.toString() in descriptions) }.minByOrNull { if(it.className?.toString()=="android.widget.Button") 0 else 1 }
                    if(target!=null && target.isVisibleToUser) done=target.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK)
                    else {
                        val advanced=label in listOf("最初","最後","前の目印","次の目印","譜面 ＋","譜面 −","分岐","オート","−1小節","＋1小節","見た目速度固定")
                        val route=available.firstOrNull { it.isClickable && it.text?.toString()?.equals(NativeLanguage.text(targetContext,if(advanced) "練習設定" else "閉じる"),ignoreCase=true)==true }
                        if(route!=null) route.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK)
                        else available.filter { it.isScrollable }.maxByOrNull { node ->
                            val bounds=android.graphics.Rect(); node.getBoundsInScreen(bounds); bounds.height()
                        }?.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_SCROLL_FORWARD)
                    }
                    if(!done) Thread.sleep(100)
                }
                check(done) { "Missing control $label" }; waitForIdleSync(); Thread.sleep(650)
            }
            fun capture(name: String) {
                val bitmap=uiAutomation.takeScreenshot(); check(bitmap!=null)
                File(output,"$name.png").outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) }; bitmap.recycle()
                File(output,"$name.json").writeText(state().toString(2))
                File(output,"$name.xml").outputStream().use { stream ->
                    val xml=android.util.Xml.newSerializer().apply { setOutput(stream,"UTF-8"); startDocument("UTF-8",true) }
                    fun node(info: android.view.accessibility.AccessibilityNodeInfo) {
                        xml.startTag(null,"node")
                        xml.attribute(null,"class",info.className?.toString().orEmpty())
                        xml.attribute(null,"text",info.text?.toString().orEmpty())
                        xml.attribute(null,"content-desc",info.contentDescription?.toString().orEmpty())
                        val bounds=android.graphics.Rect(); info.getBoundsInScreen(bounds)
                        xml.attribute(null,"bounds",bounds.toShortString())
                        xml.attribute(null,"clickable",info.isClickable.toString())
                        for(i in 0 until info.childCount) info.getChild(i)?.let { node(it) }
                        xml.endTag(null,"node")
                    }
                    xml.startTag(null,"hierarchy"); uiAutomation.rootInActiveWindow?.let { node(it) }; xml.endTag(null,"hierarchy"); xml.endDocument()
                }
            }
            fun replaceInput(value: String) {
                fun nodes(node: android.view.accessibility.AccessibilityNodeInfo): List<android.view.accessibility.AccessibilityNodeInfo> =
                    listOf(node)+(0 until node.childCount).flatMap { node.getChild(it)?.let(::nodes).orEmpty() }
                val field=nodes(uiAutomation.rootInActiveWindow).first { it.isEditable }
                check(field.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_SET_TEXT,Bundle().apply {
                    putCharSequence(android.view.accessibility.AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,value)
                }))
            }
            val trainingField=game.javaClass.getDeclaredField("trainingView").apply {isAccessible=true}
            val training=trainingField.get(game) as NativeTrainingView
            val actualConfig=JSONObject(NativeBridge.nativeTrainingSkinConfig(skin))
            report.put("skinConfig",actualConfig)
            val gameRoot=game.javaClass.getDeclaredField("root").apply {isAccessible=true}.get(game) as View
            if(arguments.getString("skin")=="nijiiro" && imported==null && arguments.getString("directory")==null) {
                checks+="skipped Nijiiro-specific skin checks: required skin/chart not bundled"
            }
            if(arguments.getString("skin")=="nijiiro" && (imported!=null || arguments.getString("directory")!=null)) {
                val barRect = android.graphics.Rect()
                runOnMainSync {
                    val progress = views(training).filterIsInstance<android.widget.SeekBar>().single()
                    barRect.set(progress.left, progress.top, progress.right, progress.bottom)
                }
                val scale=minOf(gameRoot.width/1280f,gameRoot.height/720f)
                val ox=gameRoot.left+(gameRoot.width-1280*scale)/2
                val progressX=actualConfig.getString("Game_Training_ProgressBar_XY").substringBefore(',').trim().toFloat()
                check(kotlin.math.abs(barRect.left-(ox+progressX*scale))<1f)
                check(progressX==333f && actualConfig.getString("Game_Training_CurrentMeasureCount_XY")=="254,370" &&
                    actualConfig.getString("Game_Training_SpeedDisplay_XY")=="110,370") { "Legacy training coordinates were not corrected" }
                check(barRect.right<=gameRoot.right) { "Training bar extends beyond the game stage" }
                val controls=listOf("settings","bookmark","previous","transport","next").map {name ->
                    training.javaClass.getDeclaredField(name).apply {isAccessible=true}.get(training) as View
                }
                check(controls.take(2).map {it.top}.distinct().size==1)
                check(controls.drop(2).map {it.top}.distinct().size==1 && controls[2].top>controls[0].top)
                // The game must remain the largest 16:9 fit in the full window.
                val expectedScale=minOf(training.width/1280f,training.height/720f)
                check(kotlin.math.abs(gameRoot.width-1280*expectedScale)<=1f)
                check(kotlin.math.abs(gameRoot.height-720*expectedScale)<=1f)
                // Controls scale with the skin; 720p design sizes ×1.4 inset from
                // the stage origin, with a density-min for the touch target.
                val scaleF=minOf(gameRoot.width/1280f,gameRoot.height/720f)
                val minSide=NativeChrome.dp(targetContext,44)
                val side=maxOf((50.4f*scaleF).toInt(),minSide)
                val controlX=(16.8f*scaleF).toInt(); val controlY=(8.4f*scaleF).toInt()
                check(kotlin.math.abs(controls[0].left-controlX)<=2 && kotlin.math.abs(controls[0].top-controlY)<=2) {
                    "Controls must sit at the skin-scaled origin (${controls[0].left},${controls[0].top})" }
                check(kotlin.math.abs(controls[0].width-side)<=1 && kotlin.math.abs(controls[3].width-side*2)<=1) {
                    "Skin-scaled button sizes mismatch: settings=${controls[0].width}/$side transport=${controls[3].width}/${side*2}" }
                val scoreTop=gameRoot.top+192*scaleF
                check(controls.drop(2).all {it.bottom<=scoreTop}) {"Transport buttons overlap the score panel"}
                val close=training.javaClass.getDeclaredField("close").apply {isAccessible=true}.get(training) as View
                val closeSide=maxOf((67.2f*scaleF).toInt(),minSide)
                check(close.width==closeSide && close.height==closeSide) { "Close button must grow with the skin: ${close.width}x${close.height}" }
                check(close.right<training.width && close.top<=controlY+2)
                val fps=game.findViewById<View>(android.R.id.content).findViewWithTag<View>("tja-fps")
                if(fps!=null && fps.visibility==View.VISIBLE) {
                    val at=IntArray(2);runOnMainSync {fps.getLocationOnScreen(at)}
                    val fpsRect=android.graphics.Rect(at[0],at[1],at[0]+fps.width,at[1]+fps.height)
                    check(fpsRect.top>=NativeChrome.dp(targetContext,16) && fpsRect.right<=training.width-NativeChrome.dp(targetContext,16))
                    check(!android.graphics.Rect.intersects(fpsRect,android.graphics.Rect(close.left,close.top,close.right,close.bottom)))
                    report.put("fpsBounds",org.json.JSONArray(listOf(fpsRect.left,fpsRect.top,fpsRect.right,fpsRect.bottom)))
                }
                val drum=views(game.window.decorView).filterIsInstance<TouchDrumView>().first()
                check(drum.left==gameRoot.left && drum.top==gameRoot.top && drum.width==gameRoot.width && drum.height==gameRoot.height)

                report.put("gameBounds",org.json.JSONArray(listOf(gameRoot.left,gameRoot.top,gameRoot.right,gameRoot.bottom)))
                checks+="Nijiiro game uses maximum aspect-preserving fit; controls and full-size exit are inset window overlays; no ad on the game screen"
            }
            capture("initial-training")
            if(arguments.getString("visualOnly")!="true") {
                click("練習設定")
                val initialAuto=state().getBoolean("auto")
                if(initialAuto) click("オート")
                click("オート"); check(state().getBoolean("auto"))
                val autoStart=state().getDouble("time")
                click("閉じる"); click("再生")
                val autoDeadline=System.currentTimeMillis()+12000
                val autoCounts=LongArray(21)
                do { Thread.sleep(100); NativeBridge.nativeResult(handle(),autoCounts) }
                while(autoCounts[1]==0L && System.currentTimeMillis()<autoDeadline)
                val autoEnd=state().getDouble("time")
                check(autoCounts[1]>0L && autoEnd>autoStart+500) { "Autoplay judgement did not advance with playback: $autoStart -> $autoEnd, perfect=${autoCounts[1]}" }
                report.put("autoplayResume",JSONObject().put("startMs",autoStart).put("endMs",autoEnd).put("perfect",autoCounts[1]))
                capture("autoplay-mid-measure")
                click("練習設定"); click("オート"); click("閉じる"); click("再生")
                checks+="autoplay enabled mid-measure advances with the playback clock and hits later notes"
                val liveTrainingField=game.javaClass.getDeclaredField("trainingView").apply { isAccessible=true }
                val liveTraining=liveTrainingField.get(game) as NativeTrainingView
                val liveBar=views(liveTraining).filterIsInstance<android.widget.SeekBar>().first()
                check(!liveBar.isEnabled)
                val liveCoords=IntArray(2);runOnMainSync { liveBar.getLocationOnScreen(liveCoords) }
                val liveBefore=state().getDouble("time")
                val liveSwipe=uiAutomation.executeShellCommand("input swipe ${liveCoords[0]+liveBar.width/2} ${liveCoords[1]+liveBar.height/2} ${liveCoords[0]+5} ${liveCoords[1]+liveBar.height/2} 200")
                android.os.ParcelFileDescriptor.AutoCloseInputStream(liveSwipe).use {it.readBytes()}
                check(!state().getBoolean("paused") && state().getDouble("time")>=liveBefore)
                checks+="playback progress bar ignores touch without pausing or seeking"
                click("一時停止"); check(state().getBoolean("paused"))
                val pausedAt=state().getDouble("time")
                Thread.sleep(120);check(kotlin.math.abs(state().getDouble("time")-pausedAt)<1.0)
                val pausedScene=game.javaClass.getDeclaredField("pausedSceneView").apply {isAccessible=true}.get(game) as? android.view.View
                check(pausedScene!=null){"Training pause did not create the paused scene"}
                runOnMainSync { NativeBridge.nativeTrainingCommand(handle(),15,2000.0);game.refreshTrainingDisplay() }
                click("再生")
                Thread.sleep(370)
                var timeBeforePause = 0.0
                runOnMainSync {
                    val pauseLabel = NativeLanguage.text(game, "一時停止")
                    val pauseControl = views(training).single {
                        it.isShown && it.isClickable && it.contentDescription == pauseLabel
                    }
                    timeBeforePause = state().getDouble("time")
                    check(pauseControl.performClick())
                }
                val heldAt = state().getDouble("time")
                check(timeBeforePause > 2200.0 && kotlin.math.abs(heldAt - timeBeforePause) < 100.0) {
                    "Pause changed the playback position: $timeBeforePause -> $heldAt"
                }
                capture("transport-paused")
                click("再生");Thread.sleep(320)
                check(!state().getBoolean("paused"))
                capture("transport-playing")
                click("停止")
                check(state().getBoolean("paused") && kotlin.math.abs(state().getDouble("time")-heldAt)<1.0)
                capture("transport-stopped")
                checks+="pause retains exact position; stop returns to most recent play position"
                runOnMainSync {
                    NativeBridge.nativeTrainingCommand(handle(),15,0.0);NativeBridge.nativeTrainingCommand(handle(),5,0.0)
                    NativeBridge.nativeTrainingCommand(handle(),15,4000.0);NativeBridge.nativeTrainingCommand(handle(),5,0.0)
                    NativeBridge.nativeTrainingCommand(handle(),15,2000.0);game.refreshTrainingDisplay()
                }
                click("次の目印");check(kotlin.math.abs(state().getDouble("time")-4000.0)<1.0)
                click("前の目印");check(kotlin.math.abs(state().getDouble("time"))<1.0)
                runOnMainSync { NativeBridge.nativeTrainingCommand(handle(),15,2000.0);game.refreshTrainingDisplay() }
                click("再生");click("前の目印")
                check(!state().getBoolean("paused") && state().getDouble("time")<2000.0)
                click("次の目印")
                check(!state().getBoolean("paused") && state().getDouble("time")>=4000.0)
                capture("live-pin-jump")
                click("停止");check(state().getBoolean("paused") && kotlin.math.abs(state().getDouble("time")-4000.0)<1.0)
                click("前の目印");check(kotlin.math.abs(state().getDouble("time"))<1.0)
                checks+="previous and next pin jumps keep active playback running from destination"

                runOnMainSync {
                    NativeBridge.nativeTrainingCommand(handle(),5,0.0)
                    NativeBridge.nativeTrainingCommand(handle(),15,4000.0);NativeBridge.nativeTrainingCommand(handle(),5,0.0)
                    NativeBridge.nativeTrainingCommand(handle(),15,2000.0);game.refreshTrainingDisplay()
                }
                val ranges=state().getJSONArray("gogoRanges")
                check(ranges.length()==1 && ranges.getJSONArray(0).getDouble(1)>ranges.getJSONArray(0).getDouble(0))
                checks+="left and right controls jump to adjacent pins; GOGO exposes complete intervals"

                val sceneField=game.javaClass.getDeclaredField("pausedSceneView").apply { isAccessible=true }
                fun raster()=((sceneField.get(game) as android.widget.ImageView).drawable as android.graphics.drawable.BitmapDrawable).bitmap
                val original=raster()
                val trainingField=game.javaClass.getDeclaredField("trainingView").apply { isAccessible=true }
                val training=trainingField.get(game) as NativeTrainingView
                val bar=views(training).first { it is android.widget.SeekBar }
                val coords=IntArray(2); runOnMainSync { bar.getLocationOnScreen(coords) }
                val skinConfig=report.getJSONObject("skinConfig")
                val designSize=skinConfig.optString("Resolution","1280,720").split(',').map { it.trim().toFloat() }
                val barPosition=skinConfig.optString("Game_Training_ProgressBar_XY","333,378").split(',').map { it.trim().toFloat() }
                val progressImage=android.graphics.BitmapFactory.decodeFile(File(skin,"Graphics/5_Game/19_Training/ProgressBar_Red.png").path)
                val scale=minOf(gameRoot.width/designSize[0],gameRoot.height/designSize[1])
                val expectedLeft=gameRoot.left+(gameRoot.width-designSize[0]*scale)/2+barPosition[0]*scale
                val expectedCenter=gameRoot.top+(gameRoot.height-designSize[1]*scale)/2+(barPosition[1]+progressImage.height/2f)*scale
                check(kotlin.math.abs(bar.left-expectedLeft)<=1f && kotlin.math.abs(bar.top+bar.height/2f-expectedCenter)<=1f) { "Progress touch target does not match skin coordinates" }
                check(kotlin.math.abs(bar.width-progressImage.width*scale)<=1f)
                report.put("progressBarBounds",org.json.JSONArray(listOf(bar.left,bar.top,bar.right,bar.bottom)))
                checks+="progress bar and drag target follow skin coordinates and original texture dimensions"
                progressImage.recycle()
                val y=coords[1]+bar.height/2f
                val down=android.os.SystemClock.uptimeMillis()
                fun pointer(kind: Int,fraction: Float) {
                    val event=android.view.MotionEvent.obtain(down,android.os.SystemClock.uptimeMillis(),kind,coords[0]+bar.width*fraction,y,0)
                    sendPointerSync(event);event.recycle();Thread.sleep(40)
                }
                pointer(android.view.MotionEvent.ACTION_DOWN,.12f)
                pointer(android.view.MotionEvent.ACTION_MOVE,.18f)
                val firstTime=state().getDouble("time")
                capture("drag-held-first")
                pointer(android.view.MotionEvent.ACTION_MOVE,.32f)
                val secondTime=state().getDouble("time")
                capture("drag-held-second")
                check(secondTime>firstTime+1000) { "Clock preview did not follow held pointer: $firstTime -> $secondTime" }
                check(raster()===original) { "Drag allocated a new paused raster" }
                repeat(24) { pointer(android.view.MotionEvent.ACTION_MOVE,.15f+it%12*.03f) }
                pointer(android.view.MotionEvent.ACTION_UP,.25f)
                check(state().getBoolean("paused"))
                check(raster()===original)
                report.put("previewFrames",training.previewFrames)
                    .put("previewAverageMs",training.previewWorkNs/1e6/training.previewFrames.coerceAtLeast(1))
                    .put("previewMaxMs",training.previewMaxNs/1e6)
                checks+="held drag updates chart time continuously and reuses one paused bitmap"
                check(training.previewFrames>10)
                click("目印")
                val markerFile=File(fixture,"${chart.name}.training.ini")
                val markerDeadline=System.currentTimeMillis()+10000
                while(!markerFile.isFile && System.currentTimeMillis()<markerDeadline) Thread.sleep(50)
                check(markerFile.isFile) { "Marker sidecar was not saved" }
                val savedMarkers=NativeTrainingMarkers.load(chart)[3] ?: error("Course markers missing")
                check(savedMarkers.isNotEmpty())
                checks+="bookmark button saves an INI beside the TJA"
                capture("paused-bookmark-speed")
                click("練習設定")
                val autoControl=liveTraining.javaClass.getDeclaredField("detailAuto").apply { isAccessible=true }.get(liveTraining) as View
                val fixedControl=liveTraining.javaClass.getDeclaredField("detailFixed").apply { isAccessible=true }.get(liveTraining) as View
                val rateControl=liveTraining.javaClass.getDeclaredField("rate").apply { isAccessible=true }.get(liveTraining) as View
                val scrollControl=liveTraining.javaClass.getDeclaredField("detailScroll").apply { isAccessible=true }.get(liveTraining) as View
                fun screenPos(v:View)=IntArray(2).also { runOnMainSync { v.getLocationOnScreen(it) } }
                val a=screenPos(autoControl); val f=screenPos(fixedControl); val r=screenPos(rateControl); val sc=screenPos(scrollControl)
                check(a[1]<r[1] && a[0]<f[0] && r[0]<sc[0]) { "Training controls are not ordered in two columns" }
                report.put("trainingSettingsBounds",JSONObject().put("auto",org.json.JSONArray(a.toList()))
                    .put("fixed",org.json.JSONArray(f.toList())).put("playback",org.json.JSONArray(r.toList())).put("scroll",org.json.JSONArray(sc.toList())))
                capture("training-settings-layout")
                val autoBefore=state().getBoolean("auto")
                click("オート"); check(state().getBoolean("auto")!=autoBefore)
                click("オート"); check(state().getBoolean("auto")==autoBefore)
                val toggleTimes=mutableListOf<Double>()
                repeat(10) {
                    runOnMainSync {
                        val begin=System.nanoTime()
                        check(autoControl.performClick())
                        toggleTimes+=(System.nanoTime()-begin)/1e6
                    }
                    check(state().getBoolean("auto")==(if(it%2==0) !autoBefore else autoBefore))
                }
                report.put("autoToggleMs",org.json.JSONArray(toggleTimes))
                val switch=autoControl as android.widget.Switch
                val thumbPositions=mutableListOf<Int>()
                runOnMainSync { check(switch.performClick()) }
                for(delay in listOf(100L,200L,400L)) {
                    Thread.sleep(delay)
                    runOnMainSync {
                        val bitmap=android.graphics.Bitmap.createBitmap(switch.width,switch.height,android.graphics.Bitmap.Config.ARGB_8888)
                        switch.draw(android.graphics.Canvas(bitmap));bitmap.recycle()
                        thumbPositions+=switch.thumbDrawable.bounds.centerX()
                    }
                }
                report.put("autoThumbX",org.json.JSONArray(thumbPositions))
                check(kotlin.math.abs(thumbPositions[1]-thumbPositions[2])<=3) { "Autoplay switch animation failed to settle: $thumbPositions" }
                capture("training-autoplay-on")
                runOnMainSync { check(switch.performClick()) }
                checks+="ten rapid autoplay toggles update without losing input"
                checks+="autoplay is first and training controls use two columns"
                NativePlayerPreferences.saveFixedScrollMode(targetContext,150f,0f)
                click("見た目速度固定"); click("BPM固定")
                fun inputValue(): String {
                    fun nodes(node: android.view.accessibility.AccessibilityNodeInfo): List<android.view.accessibility.AccessibilityNodeInfo> =
                        listOf(node)+(0 until node.childCount).flatMap { node.getChild(it)?.let(::nodes).orEmpty() }
                    return nodes(uiAutomation.rootInActiveWindow).first { it.isEditable }.text.toString()
                }
                check(inputValue()=="120") { "BPM default was ${inputValue()}" }
                replaceInput("180.5"); click("保存")
                check(state().getDouble("fixedBpm")==180.5 && state().getDouble("fixedScroll")==0.0)
                check(NativePlayerPreferences.fixedBpm(targetContext)==180.5f)
                capture("fixed-bpm")
                click("速度 −"); check(kotlin.math.abs(state().getDouble("rate")-.9)<.001 && state().getDouble("fixedBpm")==180.5)
                capture("fixed-bpm-rate-09")
                click("速度 ＋"); check(kotlin.math.abs(state().getDouble("rate")-1.0)<.001)
                checks+="fixed BPM remains active when practice playback rate changes"
                click("見た目速度固定"); click("スクロール倍率固定"); replaceInput("1.25"); click("保存")
                check(state().getDouble("fixedBpm")==0.0 && state().getDouble("fixedScroll")==1.25)
                check(NativePlayerPreferences.fixedBpm(targetContext)==0f && NativePlayerPreferences.trainingFixedScroll(targetContext)==1.25f)
                capture("fixed-scroll")
                val beforeTempoInspection=state().getDouble("time")
                click("閉じる")
                val seek=game.javaClass.getDeclaredMethod("trainingAction",Int::class.javaPrimitiveType,Double::class.javaPrimitiveType).apply { isAccessible=true }
                runOnMainSync { seek.invoke(game,15,2000.0) }
                Thread.sleep(500)
                capture("fixed-scroll-bpm120")
                runOnMainSync { seek.invoke(game,15,4000.0) }
                Thread.sleep(500)
                capture("fixed-scroll-bpm150")
                runOnMainSync { seek.invoke(game,15,beforeTempoInspection) }
                click("練習設定")
                click("見た目速度固定"); click("しない")
                check(state().getDouble("fixedBpm")==0.0 && state().getDouble("fixedScroll")==0.0)
                checks+="training settings switch BPM and scroll multiplier live and restore chart settings"
                val text=uiAutomation.rootInActiveWindow
                fun nodes(n: android.view.accessibility.AccessibilityNodeInfo): List<android.view.accessibility.AccessibilityNodeInfo> = listOf(n)+(0 until n.childCount).flatMap { n.getChild(it)?.let(::nodes).orEmpty() }
                check(nodes(text).none { it.text?.toString()=="小節移動" })
                val branching=arguments.getString("branch")=="true"
                check(state().getBoolean("hasBranches")==branching)
                check(nodes(text).any { it.contentDescription?.toString()==NativeLanguage.text(targetContext,"分岐") }==branching)
                if(branching) { click("分岐");check(state().getInt("branch")==1) }
                click("速度 −");check(kotlin.math.abs(state().getDouble("rate")-.9)<.001)
                capture("practice-settings")
                val retainedTime=state().getDouble("time")
                val retainedHandle=handle()
                val settingsMonitor=addMonitor(NativeSettingsActivity::class.java.name,null,false)
                click("設定")
                val regularSettings=settingsMonitor.waitForActivityWithTimeout(20000) as? NativeSettingsActivity
                    ?: error("Practice settings did not open normal settings")
                removeMonitor(settingsMonitor)
                click("音とタイミング")
                click("見た目速度固定");click("BPM固定")
                check(inputValue()=="120") { "Main settings BPM default was ${inputValue()}" }
                click("戻る")
                click("見た目速度固定");click("スクロール倍率固定");replaceInput("1.5");click("保存")
                check(NativePlayerPreferences.trainingFixedScroll(targetContext)==1.5f)
                click("判定数表示")
                check(NativePlayerPreferences.judgeCountDisplay(targetContext))
                val regularShot=uiAutomation.takeScreenshot()
                File(output,"normal-settings-from-training.png").outputStream().use { regularShot.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) }
                regularShot.recycle()
                runOnMainSync { regularSettings.finish() }
                waitForIdleSync();Thread.sleep(300)
                check(handle()==retainedHandle && state().getBoolean("paused"))
                check(state().getDouble("fixedScroll")==1.5) { "Normal settings did not update the paused practice session" }
                checks+="main settings and training use the same visual speed setting"
                check(kotlin.math.abs(state().getDouble("time")-retainedTime)<1.0)
                checks+="practice settings opens normal settings and returns to same paused session and position"
                capture("returned-from-normal-settings")
                val meterField=game.javaClass.getDeclaredField("judgeCountView").apply {isAccessible=true}
                val meter=meterField.get(game) as NativeJudgeCountView
                check(meter.visibility==View.VISIBLE)
                Thread.sleep(250)
                val meterBitmapField=meter.javaClass.getDeclaredField("bitmap").apply {isAccessible=true}
                val meterBitmap=meterBitmapField.get(meter) as android.graphics.Bitmap
                check((0 until meterBitmap.height step 8).any { y -> (0 until meterBitmap.width step 8).any { x -> android.graphics.Color.alpha(meterBitmap.getPixel(x,y))>0 } })
                val emptyMeterPixels=IntArray(meterBitmap.width*meterBitmap.height)
                meterBitmap.getPixels(emptyMeterPixels,0,meterBitmap.width,0,0,meterBitmap.width,meterBitmap.height)
                checks+="normal settings switch enables the skin-native judgement meter"

                checks+="speed lives in practice settings; no measure navigation; branch switch shown only on branched chart"
                val drum=views(game.window.decorView).filterIsInstance<TouchDrumView>().first()
                check(drum.visibility==View.VISIBLE)
                checks+="lower touch drum remains visible in training"
                click("再生");Thread.sleep(500);check(!state().getBoolean("paused"))
                capture("playing")
                val samples=org.json.JSONArray()
                val countSamples=org.json.JSONArray()
                var meterUpdated=false
                repeat(4) { cycle ->
                    click("一時停止")
                    runOnMainSync { NativeBridge.nativeTrainingCommand(handle(),15,if(cycle%2==0) 0.0 else 4000.0); game.refreshTrainingDisplay() }
                    click("再生")
                    check(!state().getBoolean("paused"))
                    val coverField=game.javaClass.getDeclaredField("pausedSceneView").apply {isAccessible=true}
                    val deadline=System.currentTimeMillis()+10000
                    while(coverField.get(game)!=null && System.currentTimeMillis()<deadline) Thread.sleep(50)
                    check(coverField.get(game)==null) {"Resume cover did not release"}
                    repeat(3) {
                        val frame=uiAutomation.takeScreenshot()
                        val pixel=frame.getPixel(gameRoot.left+(gameRoot.width*.80).toInt(),gameRoot.top+(gameRoot.height*.70).toInt())
                        samples.put(pixel)
                        check(android.graphics.Color.red(pixel)+android.graphics.Color.green(pixel)+android.graphics.Color.blue(pixel)>20) {"Black lower background after cycle $cycle"}
                        frame.recycle()
                        Thread.sleep(60)
                    }
                    Thread.sleep(200)
                    val cycleCounts=LongArray(21);NativeBridge.nativeResult(handle(),cycleCounts)
                    countSamples.put(org.json.JSONArray(listOf(cycleCounts[1],cycleCounts[2],cycleCounts[3],cycleCounts[4])))
                    val currentPixels=IntArray(meterBitmap.width*meterBitmap.height)
                    meterBitmap.getPixels(currentPixels,0,meterBitmap.width,0,0,meterBitmap.width,meterBitmap.height)
                    if(!emptyMeterPixels.contentEquals(currentPixels)) { meterUpdated=true;capture("live-judge-counts") }
                }
                // The last seek lands inside the 4s roll. Let the next regular
                // note actually pass its miss window before testing miss digits.
                runOnMainSync {
                    if (state().getBoolean("auto")) {
                        NativeBridge.nativeTrainingCommand(handle(), 8, 0.0)
                        game.refreshTrainingDisplay()
                    }
                }
                check(!state().getBoolean("auto"))
                val countDeadline=System.currentTimeMillis()+10000
                val resultCounts=LongArray(21)
                do {
                    NativeBridge.nativeResult(handle(),resultCounts)
                    if(resultCounts[3]>0)break
                    Thread.sleep(50)
                } while(System.currentTimeMillis()<countDeadline)
                check(resultCounts[3]>0) {"Fixture never produced a regular-note miss"}
                Thread.sleep(250)

                report.put("liveJudgeCounts",org.json.JSONArray(listOf(resultCounts[1],resultCounts[2],resultCounts[3],resultCounts[4])))
                val changedPixels=IntArray(meterBitmap.width*meterBitmap.height)
                meterBitmap.getPixels(changedPixels,0,meterBitmap.width,0,0,meterBitmap.width,meterBitmap.height)
                report.put("judgeCountSamples",countSamples)
                check(meterUpdated || !emptyMeterPixels.contentEquals(changedPixels)) {"Judgement digits did not update after misses"}
                checks+="judgement meter digits update from real gameplay counts"
                report.put("lowerBackgroundSamples",samples)
                checks+="four pause-seek-resume cycles release the cover only after frame readiness and retain a nonblack lower background"

                check(previousSaves==saves())
                report.put("state",state())
                runOnMainSync { game.finish() }
                val finishDeadline=System.currentTimeMillis()+15000
                while(!game.isDestroyed && System.currentTimeMillis()<finishDeadline) Thread.sleep(50)
                check(game.isDestroyed) { "First session did not close" }
                val savedResume=NativeTrainingMarkers.loadResume(chart,3)
                    ?: error("Closing training did not save the last position")
                check(savedResume>3000.0) { "Saved training position is implausible: $savedResume" }
                report.put("savedResumeMs",savedResume)
                checks+="closing training saves the last position beside the chart"
                val reopened=startActivitySync(Intent(targetContext,NativeGameActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    putExtra(NativeGameActivity.EXTRA_CHART,chart.path); putExtra(NativeGameActivity.EXTRA_AUDIO,audio.path)
                    putExtra(NativeGameActivity.EXTRA_SKIN,skin); putExtra(NativeGameActivity.EXTRA_COURSE,3)
                    putExtra(NativeGameActivity.EXTRA_LEAD_IN,1000.0); putExtra(NativeGameActivity.EXTRA_TRAINING,true)
                }) as NativeGameActivity
                activity=reopened
                val reopenedHandle=reopened.javaClass.getDeclaredField("handle").apply { isAccessible=true }
                val reopenDeadline=System.currentTimeMillis()+90000
                while(reopenedHandle.getLong(reopened)==0L && System.currentTimeMillis()<reopenDeadline) Thread.sleep(100)
                check(reopenedHandle.getLong(reopened)!=0L) { "Reopened session did not load" }
                val reopenedCurtain=reopened.javaClass.getDeclaredField("loadingTransitionView").apply { isAccessible=true }
                val resumeDeadline=System.currentTimeMillis()+30000
                var resumedState=JSONObject(NativeBridge.nativeTrainingState(reopenedHandle.getLong(reopened)))
                while((reopenedCurtain.get(reopened)!=null || !resumedState.getBoolean("paused") ||
                        kotlin.math.abs(resumedState.getDouble("time")-savedResume)>50.0) &&
                    System.currentTimeMillis()<resumeDeadline) {
                    Thread.sleep(100)
                    resumedState=JSONObject(NativeBridge.nativeTrainingState(reopenedHandle.getLong(reopened)))
                }
                check(reopenedCurtain.get(reopened)==null && resumedState.getBoolean("paused") &&
                    kotlin.math.abs(resumedState.getDouble("time")-savedResume)<=50.0) {
                    "Training did not resume at $savedResume ms: time=${resumedState.getDouble("time")} paused=${resumedState.getBoolean("paused")}"
                }
                report.put("resumedState",resumedState)
                checks+="reopening training resumes paused at the saved position"
                val restored=resumedState.getJSONArray("bookmarks")
                val restoredMarkers=(0 until restored.length()).map { restored.getJSONArray(it).getInt(0) }
                check(restoredMarkers==savedMarkers) { "Saved markers $savedMarkers restored as $restoredMarkers" }
                report.put("savedMarkers",org.json.JSONArray(savedMarkers)).put("markerFile",markerFile.path)
                checks+="reopening the same chart restores the saved course markers"
                runOnMainSync {
                    NativeBridge.nativeTrainingCommand(reopenedHandle.getLong(reopened),15,0.0)
                    reopened.refreshTrainingDisplay()
                }
                Thread.sleep(200)
                check(JSONObject(NativeBridge.nativeTrainingState(reopenedHandle.getLong(reopened))).getDouble("time")<1.0)
                runOnMainSync { reopened.finish() }
                val clearDeadline=System.currentTimeMillis()+15000
                while(!reopened.isDestroyed && System.currentTimeMillis()<clearDeadline) Thread.sleep(50)
                check(reopened.isDestroyed) { "Resumed session did not close" }
                check(NativeTrainingMarkers.loadResume(chart,3)==null) { "Top position did not clear the saved resume" }
                checks+="returning to the top clears the saved resume position"
                val settings=startActivitySync(Intent(targetContext,NativeSettingsActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSettingsActivity
                waitForIdleSync()
                click("音とタイミング")
                click("判定数表示")
                check(!NativePlayerPreferences.judgeCountDisplay(targetContext))
                checks+="judgement meter can be switched off again"
                click("音とタイミング")
                val sectionsField=settings.javaClass.getDeclaredField("sections").apply { isAccessible=true }
                @Suppress("UNCHECKED_CAST")
                val sections=sectionsField.get(settings) as Map<String,View>
                val visible=sections.values.filter { it.visibility==View.VISIBLE }
                val positions=visible.map { v -> IntArray(2).also { runOnMainSync { v.getLocationOnScreen(it) } } }
                check(positions.map { it[0] }.distinct().size==1) { "Settings still split horizontally" }
                fun shot(name: String) {
                    val image=uiAutomation.takeScreenshot()
                    File(output,"$name.png").outputStream().use { image.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) };image.recycle()
                }
                shot("settings-single-column")
                click("判定数表示")
                check(NativePlayerPreferences.judgeCountDisplay(targetContext))
                click("音とタイミング")
                check(views(settings.window.decorView).filterIsInstance<JudgeOffsetPreview>().size==1)
                runOnMainSync { settings.finish() }
                check(previousSaves==saves())
                checks+="settings use one column with judge offset preview and preserve saved results"

            } else             if(arguments.getString("visualOnly")=="true") {
                if(!state().getBoolean("paused"))click("一時停止"); check(state().getBoolean("paused"))
                capture("paused-bookmark-speed")
                click("練習設定"); capture("practice-settings")
                click("閉じる")
                checks+="localized main controls and practice settings visible"
            }
            report.put("skinDirectory",skin).put("checks",org.json.JSONArray(checks))
            if(arguments.getString("visualOnly")=="true") report.put("state",state())
        }
        if(result.isFailure) runCatching {
            val screenshot=uiAutomation.takeScreenshot()
            File(output,"failure.png").outputStream().use { screenshot.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) }
            screenshot.recycle()
            activity?.let { game ->
                val field=game.javaClass.getDeclaredField("handle").apply { isAccessible=true }
                val handle=field.getLong(game)
                if(handle!=0L) report.put("failureState",JSONObject(NativeBridge.nativeTrainingState(handle)))
            }
        }
        report.put("checks",org.json.JSONArray(checks))
        report.put("passed",result.isSuccess).put("error",result.exceptionOrNull()?.stackTraceToString() ?: "")
        if(result.isSuccess) File(output,"failure.png").delete()
        playerPrefs.edit().putInt("judge-count-display",previousMeter).commit()
        playerPrefs.edit().also {
            if(previousFixedBpm==null) it.remove("fixed-bpm") else it.putInt("fixed-bpm",previousFixedBpm)
            if(previousFixedBpmValue==null) it.remove("fixed-bpm-value") else it.putFloat("fixed-bpm-value",previousFixedBpmValue)
            if(previousFixedScroll==null) it.remove("training-fixed-scroll") else it.putFloat("training-fixed-scroll",previousFixedScroll)
        }.commit()
        languagePrefs.edit().also { if(previousTraining==null) it.remove("training-mode") else it.putBoolean("training-mode",previousTraining) }.commit()
        optionsPrefs.edit().also {
            if(previousOptions==null) it.remove("source-options") else it.putString("source-options",previousOptions)
            if(previousAuto==null) it.remove("auto-play") else it.putBoolean("auto-play",previousAuto)
        }.commit()
        languagePrefs.edit().also { if(previousLanguage==null) it.remove("language") else it.putString("language",previousLanguage) }.commit()
        report.put("language",language)
        report.put("package",targetContext.packageName).put("model",android.os.Build.MODEL).put("api",android.os.Build.VERSION.SDK_INT)
        val metrics=targetContext.resources.displayMetrics
        report.put("resolution",org.json.JSONArray(listOf(metrics.widthPixels,metrics.heightPixels)))
        File(output,"manifest.json").writeText(report.toString(2))
        runCatching {
            val fd=uiAutomation.executeShellCommand("logcat -d --pid ${android.os.Process.myPid()}")
            android.os.ParcelFileDescriptor.AutoCloseInputStream(fd).use { input -> File(output,"logcat.txt").outputStream().use { input.copyTo(it) } }
        }
        activity?.let { runOnMainSync { it.finish() } }
        finish(if(result.isSuccess) -1 else 0,Bundle().apply { putString("stream",report.toString(2)) })
    }
}
