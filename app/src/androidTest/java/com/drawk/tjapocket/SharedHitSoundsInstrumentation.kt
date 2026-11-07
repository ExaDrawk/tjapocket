package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.view.accessibility.AccessibilityNodeInfo as Node
import com.drawk.tjapocket.native.*
import org.json.JSONObject
import org.json.JSONArray
import java.io.File

class SharedHitSoundsInstrumentation: Instrumentation() {
    override fun onCreate(arguments: Bundle?) {super.onCreate(arguments);start()}
    override fun onStart() {
        val checks=mutableListOf<String>()
        val output=File(targetContext.filesDir,"shared-sounds-proof").apply {mkdirs()}
        val root=NativeContent.ensure(targetContext)
        val previousSkin=NativeSkin.selectedId(targetContext)
        val previousBank=NativeContent.selected(root,"HitSounds")
        var settings: android.app.Activity?=null
        fun nodes(n:Node):List<Node> = listOf(n)+(0 until n.childCount).flatMap {n.getChild(it)?.let(::nodes).orEmpty()}
        fun click(text:String) {
            repeat(35) {
                val all=uiAutomation.rootInActiveWindow?.let(::nodes).orEmpty()
                val node=all.firstOrNull {it.isVisibleToUser && (it.text?.toString()==text || it.contentDescription?.toString()==text)}
                if(node!=null) {
                    var target:Node=node
                    while(!target.isClickable && target.parent!=null) target=target.parent ?: break
                    if(target.performAction(Node.ACTION_CLICK)) {waitForIdleSync();android.os.SystemClock.sleep(150);return}
                }
                all.firstOrNull {it.isScrollable}?.performAction(Node.ACTION_SCROLL_FORWARD)
                android.os.SystemClock.sleep(150)
            }
            error("Missing sound control: $text")
        }
        fun capture(name:String) {uiAutomation.takeScreenshot()?.let {b->File(output,"$name.png").outputStream().use {b.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};b.recycle()}}
        val result=runCatching {
            NativeSkin.ensure(targetContext,"pocket-simple")
            val otherSkin=NativeSkin.refreshAvailable(targetContext).first {it.label=="Open-World Memories"}
            NativeSkin.ensure(targetContext,otherSkin.id)
            val choices=NativeContent.choices(root,"HitSounds")
            val pocket=choices.first {it.id.contains("pocket-simple/Sounds/Taiko")}
            val other=choices.first {it.id.contains("open-world-memories/Sounds/Taiko")}
            check(pocket.label.contains("Pocket Simple") && other.label.contains("Open-World Memories"))
            checks+="both installed skins expose named standard sound banks"
            val languagePrefs=targetContext.getSharedPreferences("game-settings",0)
            val previousLanguage=languagePrefs.getString("language",null)
            try {
                for(index in 2..5) {NativeLanguage.save(targetContext,index);check(!NativeLanguage.text(targetContext,pocket.label).endsWith("標準"))}
            } finally {
                languagePrefs.edit().also {if(previousLanguage==null)it.remove("language") else it.putString("language",previousLanguage)}.commit()
                NativeLanguage.sync(targetContext)
            }
            checks+="standard sound bank labels translate in all four non-Japanese languages"
            check(NativeSkin.select(targetContext,otherSkin.id))
            NativeContent.select(root,"HitSounds",other.id)
            val encoded=PlayOptionPreferences.options(targetContext)
            val rows=NativeBridge.nativePlayOptionRows(NativeSkin.ensure(targetContext),encoded)
            val native=rows.map {it.split('\n')}.first {it[1]=="10"}.drop(2)
            check(native==choices.map {it.label});checks+="settings and audio engine use identical catalog ordering"
            settings=startActivitySync(Intent(targetContext,NativeSettingsActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            click("音色");capture("sound-picker");click(pocket.label)
            check(NativeContent.selected(root,"HitSounds")==pocket.id)
            capture("selected-other-skin-bank")
            checks+="settings selects Pocket Simple sounds while Open-World Memories skin remains active"
            runOnMainSync {settings?.finish()};settings=null
            check(NativeSkin.select(targetContext,"pocket-simple"))
            check(NativeContent.selected(root,"HitSounds")==pocket.id)
            check(NativeSkin.select(targetContext,previousSkin))
            check(NativeContent.selected(root,"HitSounds")==pocket.id)
            checks+="sound selection survives changing visual skin"
            fun mixed(bank:ContentChoice):ByteArray {
                NativeContent.select(root,"HitSounds",bank.id)
                val handle=NativeBridge.nativeCreateSession("TITLE:Sound QA\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n1000,\n0000,\n#END\n".toByteArray(),
                    NativePlayerPreferences.layoutSettings(targetContext),byteArrayOf(),byteArrayOf(),byteArrayOf(),NativeSkin.ensure(targetContext),false,0.0,3,PlayOptionPreferences.options(targetContext),48000)
                check(handle!=0L)
                try {
                    NativeBridge.nativeTap(handle,true)
                    val pcm=ShortArray(48000)
                    check(NativeBridge.nativeFill(handle,pcm)>0 && pcm.any {it.toInt()!=0})
                    return java.nio.ByteBuffer.allocate(pcm.size*2).order(java.nio.ByteOrder.LITTLE_ENDIAN).also {b->pcm.forEach {b.putShort(it)}}.array()
                } finally {NativeBridge.nativeDestroy(handle)}
            }
            val a=mixed(pocket);val b=mixed(other)
            check(!a.contentEquals(b));File(output,"pocket-don.pcm").writeBytes(a);File(output,"openworld-don.pcm").writeBytes(b)
            checks+="real native PCM output changes with selected skin sound bank"
            NativeContent.select(root,"HitSounds",pocket.id)
            File(output,"choices.json").writeText(NativeBridge.nativeHitSoundChoices(root.path))
        }
        runCatching {runOnMainSync {settings?.finish()}}
        runCatching {NativeSkin.select(targetContext,previousSkin);previousBank?.let {NativeContent.select(root,"HitSounds",it)}}
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(output,"manifest.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
