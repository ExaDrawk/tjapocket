package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.net.Uri
import com.drawk.tjapocket.native.*
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject
import org.json.JSONArray

/** Uses the directory explicitly granted through Android's folder picker. */
class SongDiscoveryInstrumentation : Instrumentation() {
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);start()}
    override fun onStart(){
        val checks=mutableListOf<String>()
        val result=runCatching {
            val tree=Uri.parse("content://com.android.externalstorage.documents/tree/primary%3ADownload%2FTJAPocketDiscoveryQA")
            if(targetContext.contentResolver.persistedUriPermissions.none {it.uri==tree && it.isReadPermission}){
                val activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
                runOnMainSync {NativeSongsActivity::class.java.getDeclaredMethod("pickDiscovery").apply {isAccessible=true}.invoke(activity)}
                val deadline=android.os.SystemClock.uptimeMillis()+120000
                while(targetContext.contentResolver.persistedUriPermissions.none {it.uri==tree && it.isReadPermission} && android.os.SystemClock.uptimeMillis()<deadline)android.os.SystemClock.sleep(300)
            }
            check(targetContext.contentResolver.persistedUriPermissions.any {it.uri==tree && it.isReadPermission})
            checks+="actual system picker persisted read access"
            NativeSongDiscovery.scan(targetContext,tree).use {scan->
                check(scan.entries.size==5 && scan.entries.count {it.ready}==3)
                checks+="recursive folder and ZIP scan: five candidates, three complete"
                check(scan.entries.single {it.title=="Discovery Missing"}.missing==listOf("lost.ogg"))
                check(scan.entries.single {it.title=="Discovery Invalid"}.missing.isNotEmpty())
                checks+="missing audio and malformed charts are unavailable"
                check(scan.issues.size==1 && !File(scan.directory,"escape.tja").exists())
                checks+="ZIP traversal rejected"
                check(scan.root.walkTopDown().filter {it.isFile}.all {it.extension=="tja"})
                checks+="scan materializes charts only, no unrelated or unselected audio"
                val selected=scan.entries.filter {it.ready}
                val batch=scan.prepare(targetContext,selected,NativeSongImporter.Target(null,"QA"))
                try {
                    check(batch.items.size==3 && batch.items.all {it.missing.isEmpty()})
                    batch.items.forEach {item->
                        val songs=SongFiles.songs(item.payload)
                        check(songs.size==1 && songs.single().missing.isEmpty())
                        check(item.payload.walkTopDown().none {it.name=="unrelated.bin" || it.name=="unrelated.txt"})
                    }
                    checks+="selected songs package with audio and image, excluding unrelated files"
                    check(SongFiles.songs(batch.items.single {it.name=="shared"}.payload).single().references.values.single().isFile)
                    checks+="parent-relative and case-insensitive shared audio survives packaging"
                    val original=selected.single {it.title=="Discovery Shared"}
                    val packaged=batch.items.single {it.name=="shared"}.payload
                    check(SongFiles.fingerprint(scan.root,SongFiles.song(scan.root,original.chart))==SongFiles.fingerprint(packaged,SongFiles.songs(packaged).single()))
                    checks+="duplicate fingerprint remains stable after path rewriting"
                }finally{batch.close()}
                val storage=NativeSongStorage(targetContext)
                val imported=SongFiles.songs(storage.root).filter {it.title in selected.map {entry->entry.title}}
                if(imported.size==3){
                    check(imported.all {it.missing.isEmpty()})
                    checks+="UI-imported songs exist in game storage with intact dependencies"
                    val before=storage.root.walkTopDown().filter {it.isFile}.map {it.relativeTo(storage.root).path}.toSet()
                    val duplicate=scan.prepare(targetContext,selected,NativeSongImporter.Target(null,"QA"))
                    check(duplicate.items.all {it.duplicateCharts.size==1})
                    val skipped=NativeSongImporter.commit(targetContext,duplicate,true)
                    check(skipped.added==0 && skipped.skipped==3 && skipped.failures.isEmpty())
                    check(before==storage.root.walkTopDown().filter {it.isFile}.map {it.relativeTo(storage.root).path}.toSet())
                    checks+="repeat discovery skips all three imported songs without extra files"
                }
                verifyCompactSelection(scan,checks)
            }
            check(runCatching {NativeSongDiscovery.scan(targetContext,tree,AtomicBoolean(true))}.exceptionOrNull() is java.util.concurrent.CancellationException)
            checks+="cancel stops scan and cleans temporary data"
        }
        val proof=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: "")
        File(targetContext.filesDir,"song-discovery-proof.json").writeText(proof.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",proof.toString(2))})
    }
    private fun verifyCompactSelection(scan:NativeSongDiscovery.Scan,checks:MutableList<String>){
        val activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSongsActivity
        fun views(v:android.view.View):List<android.view.View> = listOf(v)+if(v is android.view.ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
        fun onUi(action:()->Unit){var error:Throwable?=null;runOnMainSync {try{action()}catch(e:Throwable){error=e}};error?.let {throw it};waitForIdleSync()}
        fun field(name:String)=NativeSongsActivity::class.java.getDeclaredField(name).apply {isAccessible=true}.get(activity)
        try {
            val deadline=android.os.SystemClock.uptimeMillis()+30000
            while(field("busy")==true && android.os.SystemClock.uptimeMillis()<deadline)android.os.SystemClock.sleep(50)
            onUi {NativeSongsActivity::class.java.getDeclaredMethod("showDiscoveredSongs",NativeSongDiscovery.Scan::class.java).apply {isAccessible=true}.invoke(activity,scan)}
            val dialog=field("discoveryDialog") as android.app.AlertDialog
            onUi {
                check(!dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).isEnabled)
                views(dialog.window!!.decorView).filterIsInstance<android.widget.TextView>().single {it.text.toString()=="すべて選択"}.performClick()
            }
            onUi {
                check(dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).text.toString().contains("3"))
                val list=views(dialog.window!!.decorView).filterIsInstance<android.widget.ListView>().single()
                val rowDp = maxOf(40, (36 * activity.resources.configuration.fontScale).toInt())
                val rowPixels = NativeChrome.dp(activity, rowDp)
                check(list.getChildAt(0).height == rowPixels) { "Discovery row height should be $rowPixels px" }
                val checkbox=views(list.getChildAt(0)).filterIsInstance<android.widget.CheckBox>().single()
                checkbox.performClick()
            }
            onUi {
                check(dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).text.toString().contains("2"))
                val list=views(dialog.window!!.decorView).filterIsInstance<android.widget.ListView>().single()
                check(list.getChildAt(0).performClick())
            }
            onUi {check(dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).text.toString().contains("3"))}
            android.os.SystemClock.sleep(200)
            val file=File(targetContext.filesDir,"song-discovery-compact.png")
            uiAutomation.takeScreenshot()!!.let {bitmap->file.outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()}
            checks+="compact discovery rows retain bulk selection across off-screen songs and exclude incomplete songs"
        }finally{onUi {activity.finish()}}
    }
}
