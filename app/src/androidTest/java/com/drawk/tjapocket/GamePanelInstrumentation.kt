package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.graphics.Bitmap
import android.graphics.Rect
import android.view.View
import android.view.ViewGroup
import android.view.MotionEvent
import android.widget.SeekBar
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONObject
import org.json.JSONArray

/** Capture actual gameplay surfaces after the loading curtain, with both skin layouts. */
class GamePanelInstrumentation:Instrumentation(){
    private var arguments=Bundle()
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);this.arguments=arguments ?: Bundle();start()}
    override fun onStart(){
        val profileMode=arguments.getString("profile")
        val training=arguments.getString("training")=="true"
        val inputCheck=arguments.getString("input")=="true"
        val parity=arguments.getString("parity")=="true"
        val comboCheck=arguments.getString("combo")=="true"
        val out=File(targetContext.filesDir,if(comboCheck)"combo-balloon-proof" else if(parity)"training-parity-proof" else if(inputCheck)"training-input-proof" else if(training)"training-layout-proof" else if(profileMode==null)"game-panel-proof" else "nameplate-proof").apply {mkdirs()}
        val fixture=File(targetContext.cacheDir,"game-panel-qa").apply {mkdirs()}
        val checks=mutableListOf<String>()
        var activity:NativeGameActivity?=null
        val previousProfile=NativePlayerPreferences.profile(targetContext)
        val result=runCatching {
            if(profileMode!=null){
                check(profileMode in listOf("both","title","dan","name"))
                NativePlayerPreferences.saveProfile(targetContext,listOf(
                    if(profileMode in listOf("both","title"))"初心者" else "",
                    if(profileMode in listOf("both","dan"))"新人" else "","ぽけっと"))
            }
            val skins=listOf("pocket-simple" to NativeSkin.ensure(targetContext,"pocket-simple"),
                "official" to File(targetContext.filesDir,"training-official-import").path)
            for((name,skin) in skins){
                if(name!=arguments.getString("skin","pocket-simple"))continue
                check(File(skin,"SkinConfig.ini").isFile)
                for(long in listOf(false,true)){
                    if(long!=(arguments.getString("long","false")=="true"))continue
                    val chart=File(fixture,"panel.tja").apply {writeText(
                        "TITLE:"+(if(long)"演奏中の長い曲名の表示位置と文字の高さを確認するためのテスト曲名" else "曲名の位置確認")+
                        "\nGENRE:アニメ\nBPM:${if(inputCheck)30 else 120}\nCOURSE:Oni\nLEVEL:1\nBALLOON:8\n#START\n"+(if(parity)"1000,\n#MEASURE 8/1\n5008,\n7008,\n#MEASURE 4/4\n" else "")+(if(comboCheck)"1111111111111111,\n" else "1000,\n").repeat(60)+"#END\n")}
                    val game=startActivitySync(Intent(targetContext,NativeGameActivity::class.java)
                        .putExtra("chart",chart.path).putExtra("skinDir",skin)
                        .putExtra("training",training)
                        .putExtra("autoPlay",!parity).putExtra("course",3).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeGameActivity
                    activity=game
                    val handle=game.javaClass.getDeclaredField("handle").apply {isAccessible=true}
                    val curtain=game.javaClass.getDeclaredField("loadingTransitionView").apply {isAccessible=true}
                    val deadline=android.os.SystemClock.uptimeMillis()+90000
                    while(android.os.SystemClock.uptimeMillis()<deadline &&
                        (handle.getLong(game)==0L || curtain.get(game)!=null || NativeBridge.nativeNowMs(handle.getLong(game))<2500))Thread.sleep(100)
                    check(handle.getLong(game)!=0L && curtain.get(game)==null && NativeBridge.nativeNowMs(handle.getLong(game))>=2500){"Gameplay did not become visible"}
                    Thread.sleep(500)
                    val bitmap=uiAutomation.takeScreenshot() ?: error("Screenshot unavailable")
                    check((0 until bitmap.width step 8).flatMap {x->(0 until bitmap.height/3 step 8).map {y->bitmap.getPixel(x,y)}}.distinct().size>10){"Gameplay surface is blank"}
                    File(out,"$name-${if(long)"long" else "short"}${profileMode?.let {"-$it"}.orEmpty()}.png").outputStream().use {bitmap.compress(Bitmap.CompressFormat.PNG,100,it)}
                    bitmap.recycle()
                    checks+="$name ${if(long)"long" else "short"} title and genre captured on real gameplay surface"
                    if(comboCheck){
                        for(milestone in listOf(50L,100L)){
                            val result=LongArray(20);val until=android.os.SystemClock.uptimeMillis()+30000
                            do {NativeBridge.nativeResult(handle.getLong(game),result);if(result[7]>=milestone)break;Thread.sleep(20)}while(android.os.SystemClock.uptimeMillis()<until)
                            check(result[7]>=milestone);Thread.sleep(350)
                            val shot=uiAutomation.takeScreenshot() ?: error("No combo screenshot")
                            File(out,"$name-combo-$milestone.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
                            checks+="$name actual gameplay milestone $milestone captured with skin combo balloon"
                        }
                    }
                    if(training){
                        val view=game.javaClass.getDeclaredField("trainingView").apply {isAccessible=true}.get(game) as NativeTrainingView
                        val config=JSONObject(NativeBridge.nativeTrainingSkinConfig(skin))
                        fun number(key:String,default:Float)=config.optString(key,default.toString()).substringBefore(',').trim().toFloat()
                        val design=config.getString("Resolution").split(',').map {it.trim().toFloat()}
                        val scale=minOf(view.width/design[0],view.height/design[1])
                        val ox=(view.width-design[0]*scale)/2;val oy=(view.height-design[1]*scale)/2
                        val right=ox+number("Game_MusicName_X",1260f)*scale
                        val top=oy+number("Game_MusicName_Y",24f)*scale
                        val title=Rect((right-number("Game_MusicName_MaxWidth",660f)*scale).toInt(),top.toInt(),right.toInt(),
                            (top+number("Game_MusicName_FontSize",27f)*1.8f*scale).toInt())
                        fun nodes(v:View):List<View> = listOf(v)+if(v is ViewGroup)(0 until v.childCount).flatMap {nodes(v.getChildAt(it))}else emptyList()
                        val controls=listOf("目印を付ける","目印を外す","練習設定","前の目印","次の目印","再生","一時停止","停止","終了").map {NativeLanguage.text(targetContext,it)}
                        runOnMainSync {
                            val at=IntArray(2);view.getLocationOnScreen(at)
                            for(button in nodes(view).filter {it.isShown && it.contentDescription?.toString() in controls}){
                                val bounds=Rect();check(button.getGlobalVisibleRect(bounds));bounds.offset(-at[0],-at[1])
                                check(!Rect.intersects(title,bounds)){"Control overlaps skin title: ${button.contentDescription} $bounds vs $title"}
                                check(bounds.bottom<=oy+number("Game_Lane_Y",192f)*scale){"Control overlaps lane"}
                            }
                        }
                        checks+="training controls avoid the full skin title region and lane"
                        val action=game.javaClass.getDeclaredMethod("trainingAction",Int::class.javaPrimitiveType,Double::class.javaPrimitiveType).apply {isAccessible=true}
                        val busy=game.javaClass.getDeclaredField("trainingBusy").apply {isAccessible=true}
                        for((label,command,value) in listOf(Triple("paused",0,0.0),Triple("seek",15,8000.0),Triple("resumed",11,0.0))){
                            runOnMainSync {action.invoke(game,command,value)}
                            val until=android.os.SystemClock.uptimeMillis()+30000
                            while(busy.getBoolean(game) && android.os.SystemClock.uptimeMillis()<until)Thread.sleep(50)
                            check(!busy.getBoolean(game));Thread.sleep(750)
                            val shot=uiAutomation.takeScreenshot() ?: error("No training screenshot")
                            File(out,"$name-$label.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
                            val state=JSONObject(NativeBridge.nativeTrainingState(handle.getLong(game)))
                            check(state.getBoolean("paused")== (label!="resumed"))
                        }
                        checks+="pause seek and resume retain the training scene"
                        if(parity){
                            fun state()=JSONObject(NativeBridge.nativeTrainingState(handle.getLong(game)))
                            fun command(code:Int,value:Double=0.0){
                                runOnMainSync {action.invoke(game,code,value)}
                                val until=android.os.SystemClock.uptimeMillis()+30000
                                while(busy.getBoolean(game) && android.os.SystemClock.uptimeMillis()<until)Thread.sleep(30)
                                check(!busy.getBoolean(game));Thread.sleep(150);waitForIdleSync()
                                File(out,"$name-trace.jsonl").appendText(JSONObject().put("command",code).put("state",state()).toString()+"\n")
                            }
                            fun shot(label:String):Bitmap {
                                val image=uiAutomation.takeScreenshot() ?: error("No parity screenshot")
                                File(out,"$name-$label.png").outputStream().use {image.compress(Bitmap.CompressFormat.PNG,100,it)}
                                return image
                            }
                            command(0);val fixed=state().getDouble("time")
                            val frames=game.trainingPausedFrames;val work=game.trainingPausedWorkNs
                            val a=shot("paused-background-a");Thread.sleep(400);val b=shot("paused-background-b")
                            check(state().getDouble("time")==fixed)
                            var changes=0
                            // Free upper background to the right of the toolbar, above the lane.
                            for(y in 110 until 150)for(x in 400 until 600)if(a.getPixel(x,y)!=b.getPixel(x,y))changes++
                            a.recycle();b.recycle()
                            // Pocket Simple's source Background_Up is a solid fill: its
                            // pixels intentionally do not change when the same timer scrolls it.
                            if(name=="official")check(changes>20){"Paused background frozen: $changes"}
                            else check(changes==0){"Solid skin background changed unexpectedly"}
                            val rendered=game.trainingPausedFrames-frames
                            check(rendered>0)
                            val diagnostics=JSONObject().put("changedPixels",changes).put("pausedFrames",rendered)
                                .put("meanPausedRenderMs",(game.trainingPausedWorkNs-work)/1e6/rendered)
                                .put("maxPausedRenderMs",game.trainingPausedMaxNs/1e6)
                            File(out,"$name-diagnostics.json").writeText(diagnostics.toString(2))
                            checks+=if(name=="official")"background animates while song time remains fixed" else "paused background frames continue with solid skin pixels unchanged"
                            // Long sustains allow the emulator's first resumed GPU frame to
                            // settle before the physical settings interaction, without leaving the note.
                            for((label,target) in listOf("roll" to 2600.0,"balloon" to 18600.0)){
                                if(state().getBoolean("auto"))command(8)
                                command(15,target);command(11)
                                val start=state().getDouble("time")
                                val until=android.os.SystemClock.uptimeMillis()+10000
                                while(state().getDouble("time")<start+500 && android.os.SystemClock.uptimeMillis()<until)Thread.sleep(20)
                                command(0)
                                val pausedAt=state().getDouble("time");check(!state().getBoolean("auto"))
                                val settings=view.javaClass.getDeclaredField("settings").apply {isAccessible=true}.get(view) as View
                                runOnMainSync {settings.performClick()};waitForIdleSync()
                                val auto=view.javaClass.getDeclaredField("detailAuto").apply {isAccessible=true}.get(view) as android.widget.Switch
                                runOnMainSync {auto.performClick()};waitForIdleSync();check(state().getBoolean("auto"))
                                val dialog=view.javaClass.getDeclaredField("detail").apply {isAccessible=true}.get(view) as android.app.AlertDialog
                                runOnMainSync {dialog.dismiss()};waitForIdleSync()
                                check(state().getDouble("time")==pausedAt)
                                command(11)
                                check(pausedAt<(if(label=="balloon")30000 else 14000)){"Test left the sustain before auto switch: $pausedAt"}
                                val end=android.os.SystemClock.uptimeMillis()+30000
                                while(state().getDouble("time")<(if(label=="balloon")34500.0 else pausedAt+700) && android.os.SystemClock.uptimeMillis()<end)Thread.sleep(20)
                                val result=LongArray(20);NativeBridge.nativeResult(handle.getLong(game),result)
                                check(result[4]>0){"$label did not generate future auto hits: pausedAt=$pausedAt start=$start state=${state()} result=${result.toList()}"}
                                if(label=="balloon")check(result[1]>0 && result[3]==0L){"Future notes broken after auto resume: ${result.toList()}"}
                                diagnostics.put(label,JSONObject().put("resumeAt",pausedAt).put("result",JSONArray(result.toList())))
                                shot("auto-$label-resumed").recycle()
                                checks+="manual $label pause -> actual settings auto switch -> resume generates future hits"
                                command(0)
                            }
                            command(15,54000.0);check(state().getInt("measure")>=10)
                            command(4,-7.0);shot("measure-speed-03").recycle()
                            command(4,197.0);shot("measure-speed-20").recycle()
                            command(4,-190.0);shot("measure-speed-1").recycle()
                            checks+="sprite HUD captured with multi-digit measure/count and speeds 0.3, 1.0, 20.0"
                            command(5);command(5);command(1,1.0);command(6);command(11);command(0)
                            Thread.sleep(300)
                            val audio=view.audio
                            val expected=if(name=="official")4 else 5
                            check(audio.loadedCues.size==expected){"Loaded sounds ${audio.loadedCues}"}
                            check(audio.played>5){"SoundPool did not accept effects: ${audio.played}"}
                            diagnostics.put("loadedCues",JSONArray(audio.loadedCues)).put("soundRequests",audio.requests).put("soundStreamsAccepted",audio.played)
                            File(out,"$name-diagnostics.json").writeText(diagnostics.toString(2))
                            checks+="skin sound effects load and SoundPool accepts playback while game audio is paused"
                        }
                        if(inputCheck){
                            fun state()=JSONObject(NativeBridge.nativeTrainingState(handle.getLong(game)))
                            fun command(code:Int,value:Double=0.0){runOnMainSync {action.invoke(game,code,value)};Thread.sleep(400);waitForIdleSync()}
                            fun input(type:Int,x:Float,y:Float,down:Long){
                                val event=MotionEvent.obtain(down,android.os.SystemClock.uptimeMillis(),type,x,y,0)
                                event.source=android.view.InputDevice.SOURCE_TOUCHSCREEN
                                check(uiAutomation.injectInputEvent(event,true));event.recycle()
                            }
                            fun tap(button:View){
                                val at=IntArray(2);runOnMainSync {button.getLocationOnScreen(at)}
                                val down=android.os.SystemClock.uptimeMillis();val x=at[0]+button.width/2f;val y=at[1]+button.height/2f
                                input(MotionEvent.ACTION_DOWN,x,y,down);input(MotionEvent.ACTION_UP,x,y,down);Thread.sleep(200);waitForIdleSync()
                            }
                            fun capture(label:String){
                                val shot=uiAutomation.takeScreenshot() ?: error("No input screenshot")
                                File(out,"$name-$label.png").outputStream().use {shot.compress(Bitmap.CompressFormat.PNG,100,it)};shot.recycle()
                                File(out,"$name-$label.json").writeText(state().toString(2))
                                File(out,"$name-$label.xml").outputStream().use {stream->
                                    val xml=android.util.Xml.newSerializer().apply {setOutput(stream,"UTF-8");startDocument("UTF-8",true);startTag(null,"controls")}
                                    runOnMainSync {for(v in nodes(view).filter {it.isShown && !it.contentDescription.isNullOrEmpty()}){
                                        val bounds=Rect();v.getGlobalVisibleRect(bounds)
                                        xml.startTag(null,"control");xml.attribute(null,"description",v.contentDescription.toString());xml.attribute(null,"bounds",bounds.toShortString())
                                        xml.attribute(null,"selected",v.isSelected.toString());xml.attribute(null,"enabled",v.isEnabled.toString());xml.endTag(null,"control")
                                    }}
                                    xml.endTag(null,"controls");xml.endDocument()
                                }
                            }
                            val pin=view.javaClass.getDeclaredField("bookmark").apply {isAccessible=true}.get(view) as View
                            val settings=view.javaClass.getDeclaredField("settings").apply {isAccessible=true}.get(view) as View
                            check(settings.left<pin.left && settings.top==pin.top)
                            checks+="settings is the leftmost top button, pin is immediately to its right"
                            command(0);command(15,8000.0)
                            val bar=nodes(view).filterIsInstance<SeekBar>().single()
                            val at=IntArray(2);runOnMainSync {bar.getLocationOnScreen(at)}
                            val drum=game.javaClass.getDeclaredField("touchDrum").apply {isAccessible=true}.get(game) as View
                            // Reproduce the obstructing Z order without changing any illustration.
                            runOnMainSync {drum.bringToFront()}
                            val before=state().getDouble("time");val down=android.os.SystemClock.uptimeMillis()
                            val y=at[1]+bar.height/2f
                            input(MotionEvent.ACTION_DOWN,at[0]+bar.width*0.3f,y,down)
                            for(i in 1..5){Thread.sleep(30);input(MotionEvent.ACTION_MOVE,at[0]+bar.width*(0.3f+i*0.08f),y,down)}
                            check(state().getBoolean("paused"));check(kotlin.math.abs(state().getDouble("time")-before)>1000)
                            capture("drag-preview")
                            input(MotionEvent.ACTION_UP,at[0]+bar.width*0.7f,y,down);Thread.sleep(500)
                            check(state().getBoolean("paused"));check(kotlin.math.abs(state().getDouble("time")-before)>1000)
                            checks+="paused bar receives DOWN MOVE UP above the raised drum, previews and commits without resuming"
                            command(15,8000.0);check(!pin.isSelected);tap(pin);check(pin.isSelected)
                            val mark=state().getJSONArray("bookmarks").getJSONArray(0);val markTime=mark.getDouble(1)
                            capture("pin-active")
                            command(15,markTime+8000);check(!pin.isSelected)
                            command(15,markTime);check(pin.isSelected);val pinTime=state().getDouble("time")
                            tap(pin);check(!pin.isSelected);check(state().getJSONArray("bookmarks").length()==0)
                            check(state().getDouble("time")==pinTime);capture("pin-cleared")
                            checks+="entering a marked measure selects the pin; tapping removes it without moving playback"
                            // A touch outside the bar must still reach the enabled drum.
                            val drumAt=IntArray(2);runOnMainSync {drum.getLocationOnScreen(drumAt)}
                            val touch=android.os.SystemClock.uptimeMillis();val dx=drumAt[0]+drum.width/2f;val dy=drumAt[1]+drum.height*0.85f
                            input(MotionEvent.ACTION_DOWN,dx,dy,touch);input(MotionEvent.ACTION_UP,dx,dy,touch);Thread.sleep(400)
                            check(!state().getBoolean("paused"));checks+="outside-bar touch still reaches the drum and resumes"
                            // Eight-second measures keep screenshot latency from crossing a
                            // measure boundary between the real tap and the visual assertion.
                            tap(pin);check(pin.isSelected){"playing pin not selected: ${state()}"};check(!state().getBoolean("paused"));capture("playing-pin-active")
                            tap(pin);check(!pin.isSelected);check(!state().getBoolean("paused"))
                            capture("playing-pin-cleared")
                            checks+="pin add/remove works while playing without pausing"
                        }
                    }
                    if(profileMode!=null)checks+="nameplate profile=$profileMode"
                    runOnMainSync {game.finish()};waitForIdleSync();activity=null
                }
            }
        }
        activity?.let {runOnMainSync {it.finish()}}
        if(profileMode!=null){
            NativePlayerPreferences.saveProfile(targetContext,previousProfile)
            check(NativePlayerPreferences.profile(targetContext)==previousProfile)
            checks+="original player profile restored"
        }
        fixture.deleteRecursively()
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks))
            .put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(out,"result.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
