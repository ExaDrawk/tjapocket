package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONObject

/** Runs against the actual Android filesystem/SAF without a third-party test framework. */
class SongManagementInstrumentation : Instrumentation() {
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments);start() }
    override fun onStart() {
        val checks=mutableListOf<String>()
        val result=runCatching {
            NativeContent.ensure(targetContext)
            val languagePrefs=targetContext.getSharedPreferences("game-settings",android.content.Context.MODE_PRIVATE)
            val previousLanguage=languagePrefs.getString("language",null)
            try {
                NativeLanguage.save(targetContext,0)
                check(NativeLanguage.tag(targetContext)==supportedUiLanguage(android.content.res.Resources.getSystem().configuration.locales[0].toLanguageTag()))
                checks+="system language resolves device locale"
                listOf("ja","en","ko","zh","ru").forEachIndexed { index,tag ->
                    NativeLanguage.save(targetContext,index+1)
                    check(NativeLanguage.tag(targetContext)==tag)
                    if(tag!="ja")check(NativeLanguage.text(targetContext,"ファイル管理")!="ファイル管理" && NativeLanguage.text(targetContext,"曲管理")!="曲管理")
                    val count=NativeLanguage.format(targetContext,"%d フォルダ",3)
                    if(tag!="ja") check(!count.contains("フォルダ") && NativeLanguage.text(targetContext,"登録を解除")!="登録を解除")
                }
                checks+="five language choices translate folder counts and dialogs"
                NativeLanguage.save(targetContext,1)
                verifySongRoutes(checks)
            } finally {
                languagePrefs.edit().also { if(previousLanguage==null)it.remove("language") else it.putString("language",previousLanguage) }.commit()
                NativeLanguage.sync(targetContext)
            }
            verifyCrossSourceManagement(checks)
            val storage=NativeSongStorage(targetContext)
            val testName="Management-QA-"+System.currentTimeMillis()
            storage.createFolder(storage.root,testName)
            val folder=File(storage.root,testName)
            try {
                val audio=File(folder,"shared.ogg").apply { writeBytes(byteArrayOf(1,2,3,4)) }
                val first=File(folder,"first.tja").apply { writeText("TITLE:QA First\nWAVE:shared.ogg\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n0,\n#END\n") }
                val second=File(folder,"second.tja").apply { writeText(first.readText().replace("QA First","QA Second")) }
                val chosen=SongFiles.song(storage.root,first)
                val removed=storage.delete(SongFiles.removable(storage.root,listOf(chosen)))
                check(!first.exists() && second.isFile && audio.isFile);checks+="delete preserves shared audio"
                storage.restore(removed);check(first.isFile);checks+="undo restores original chart"
                storage.createFolder(folder,"Genre")
                val genreFolder=File(folder,"Genre")
                storage.saveGenre(genreFolder,SongFiles.Genre("QA Genre","#123456","#ABCDEF","Game Music"))
                check(File(genreFolder,"genre.ini").readText().contains("Game Music"))
                check(File(genreFolder,"box.def").readText().contains("#FONTCOLOR:#ABCDEF"));checks+="genre edits write both formats"
                storage.transfer(listOf(SongFiles.song(storage.root,first)),genreFolder,true)
                check(!first.exists() && audio.isFile && second.isFile)
                val moved=File(genreFolder,"first/first.tja")
                check(moved.isFile && SongFiles.song(storage.root,moved).missing.isEmpty());checks+="move packages chart and audio"
                val before=genreFolder.walkTopDown().filter { it.isFile }.map { it.relativeTo(genreFolder).path }.toList()
                check(runCatching { storage.transfer(listOf(SongFiles.song(storage.root,moved)),genreFolder,false) }.isFailure)
                check(before==genreFolder.walkTopDown().filter { it.isFile }.map { it.relativeTo(genreFolder).path }.toList());checks+="collision leaves destination intact"
                storage.rename(genreFolder,"Renamed")
                check(File(folder,"Renamed/first/first.tja").isFile);checks+="rename keeps playable dependency paths"
                val protected=File(folder,"Protected").also { check(it.mkdir()) }
                File(protected,"borrowed.wav").writeBytes(byteArrayOf(5,6))
                File(folder,"borrower.tja").writeText("TITLE:Borrower\nWAVE:Protected/borrowed.wav\n")
                check(runCatching { storage.delete(setOf(protected)) }.isFailure)
                check(File(protected,"borrowed.wav").isFile);checks+="folder deletion refuses shared assets"
            } finally { check(folder.canonicalFile.parentFile==storage.root.canonicalFile);folder.deleteRecursively();storage.refresh() }
            NativeFolderSources.sources(NativeContent.root(targetContext),"Songs").firstOrNull { it.name=="TjaSafQA" }?.let { source ->
                val external=NativeSongStorage(targetContext,source)
                external.refresh()
                check(external.writable())
                if(File(external.root,"song.tja").isFile) {
                    val song=SongFiles.song(external.root,File(external.root,"song.tja"))
                    external.createFolder(external.root,"Moved")
                    external.saveGenre(File(external.root,"Moved"),SongFiles.Genre("SAF Genre","#446688","#FFFFFF"))
                    external.transfer(listOf(song),File(external.root,"Moved"),true)
                }
                check(!File(external.root,"song.tja").exists())
                check(SongFiles.song(external.root,File(external.root,"Moved/song/song.tja")).missing.isEmpty())
                checks+="SAF move changes original storage and reloads cache"
                val folderPreview=NativeSongImporter.prepare(targetContext,listOf(android.net.Uri.parse(source.uri)),true,NativeSongImporter.Target(null,"QA"))
                check(folderPreview.items.single().songs==1 && folderPreview.items.single().missing.isEmpty())
                folderPreview.close();checks+="folder import preview validates nested chart and audio"
                val tree=android.net.Uri.parse(source.uri)
                val resolver=targetContext.contentResolver
                val zip=android.provider.DocumentsContract.createDocument(resolver,NativeDocumentTree.root(tree),"application/zip","Import-QA-${System.currentTimeMillis()}.zip")!!
                val imported=mutableListOf<File>()
                try {
                    resolver.openOutputStream(zip,"w")!!.use { sink -> java.util.zip.ZipOutputStream(sink).use { archive ->
                        listOf("qa.tja" to "TITLE:Import QA\nWAVE:qa.wav\nBPM:120\n#START\n0,\n#END\n".toByteArray(),"qa.wav" to byteArrayOf(11,12)).forEach { (name,bytes) ->
                            archive.putNextEntry(java.util.zip.ZipEntry(name));archive.write(bytes);archive.closeEntry()
                        }
                    } }
                    verifyImportPreview(zip)
                    checks+="manager picker result reaches ZIP preview without opening settings"
                    val target=NativeSongImporter.Target(null,"QA")
                    val preview=NativeSongImporter.prepare(targetContext,listOf(zip),false,target)
                    check(preview.items.single().songs==1 && preview.items.single().missing.isEmpty())
                    check(preview.items.single().duplicateCharts.isEmpty());checks+="ZIP preview checks songs and dependencies"
                    val committed=NativeSongImporter.commit(targetContext,preview,true)
                    check(committed.added==1 && committed.failures.isEmpty())
                    imported+=File(storage.root,committed.firstFolder!!)
                    val duplicate=NativeSongImporter.prepare(targetContext,listOf(zip),false,target)
                    check(duplicate.items.single().duplicateCharts.size==1)
                    val skipped=NativeSongImporter.commit(targetContext,duplicate,true)
                    check(skipped.added==0 && skipped.skipped==1);checks+="identical ZIP skips duplicate songs"
                    val copies=NativeSongImporter.prepare(targetContext,listOf(zip),false,target)
                    val copied=NativeSongImporter.commit(targetContext,copies,false)
                    check(copied.added==1 && copied.firstFolder!=committed.firstFolder)
                    imported+=File(storage.root,copied.firstFolder!!);checks+="explicit separate import chooses a unique name"
                } finally {
                    check(android.provider.DocumentsContract.deleteDocument(resolver,zip))
                    imported.forEach { file -> check(file.canonicalFile.parentFile==storage.root.canonicalFile);file.deleteRecursively() }
                    storage.refresh()
                }
            }
        }
        val report=JSONObject().put("passed",result.isSuccess).put("checks",org.json.JSONArray(checks))
            .put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(targetContext.filesDir,"song-management-instrumentation.json").writeText(report.toString(2))
        finish(if(result.isSuccess) -1 else 0,Bundle().apply { putString("stream",report.toString(2)) })
    }
    private fun verifySongRoutes(checks: MutableList<String>) {
        val dir=File(targetContext.filesDir,"song-route-proof").apply { mkdirs() }
        fun shot(name: String) {
            android.os.SystemClock.sleep(250)
            uiAutomation.takeScreenshot()?.let { bitmap -> File(dir,name+".png").outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) };bitmap.recycle() }
        }
        fun views(view: android.view.View): List<android.view.View> = listOf(view)+
            if(view is android.view.ViewGroup) (0 until view.childCount).flatMap { views(view.getChildAt(it)) } else emptyList()
        fun texts(activity: android.app.Activity) = views(activity.window.decorView).filterIsInstance<android.widget.TextView>()
        fun tap(activity: android.app.Activity, value: String) {
            var clicked=false
            runOnMainSync {
                var view: android.view.View=texts(activity).first { it.text.toString()==value }
                while(!view.isClickable && view.parent is android.view.View) view=view.parent as android.view.View
                clicked=view.performClick()
            }
            check(clicked) { "Cannot tap $value" }
            waitForIdleSync()
        }
        fun launch(type: Class<*>) = startActivitySync(android.content.Intent(targetContext,type).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
        val select=launch(NativeSelectActivity::class.java)
        try {
            waitForIdleSync()
            runOnMainSync { check(texts(select).none { it.text.toString() in listOf("曲を追加","曲管理","ZIPを取り込む","フォルダを取り込む") }) }
            shot("selection")
            checks+="song selection has no import or management shortcuts"
        } finally { runOnMainSync { select.finish() } }
        val settings=launch(NativeSettingsActivity::class.java)
        try {
            waitForIdleSync()
            runOnMainSync { check(texts(settings).none { it.text.toString() in listOf("ZIPを取り込む","フォルダを取り込む") }) }
            runOnMainSync { check(texts(settings).single { it.text.toString()=="曲管理" }.isShown) }
            shot("settings")
            val fileMonitor=addMonitor(NativeSongsActivity::class.java.name,null,false)
            tap(settings,"ファイル管理")
            val fileManager=waitForMonitor(fileMonitor) ?: error("File manager did not open")
            removeMonitor(fileMonitor)
            check(fileManager.intent.getStringExtra("view")=="files")
            runOnMainSync {fileManager.finish()};waitForIdleSync()
            checks+="settings top-right file manager opens file mode directly"
            val monitor=addMonitor(NativeSongsActivity::class.java.name,null,false)
            tap(settings,"曲管理")
            val songs=waitForMonitor(monitor) ?: error("Song manager did not open")
            removeMonitor(monitor)
            try {
                waitForIdleSync();android.os.SystemClock.sleep(800)
                shot("manager")
                tap(songs,"曲を追加")
                var menu: android.view.accessibility.AccessibilityNodeInfo?=null
                for(attempt in 0 until 50) {
                    menu=uiAutomation.rootInActiveWindow
                    if(menu?.findAccessibilityNodeInfosByText("ZIPを取り込む")?.isNotEmpty()==true) break
                    android.os.SystemClock.sleep(100)
                }
                check(menu!=null) { "Add menu has no accessibility window" }
                listOf("ZIPを取り込む","フォルダを取り込む","参照するフォルダを登録").forEach { check(menu!!.findAccessibilityNodeInfosByText(it).isNotEmpty()) }
                shot("manager-add")
                uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
                waitForIdleSync()
                checks+="settings opens song management and all three add choices live there"
            } finally { runOnMainSync { songs.finish() } }
        } finally { runOnMainSync { settings.finish() } }
    }

    private fun verifyImportPreview(uri: android.net.Uri) {
        val activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
        fun node(text: String): android.view.accessibility.AccessibilityNodeInfo {
            repeat(150) {
                uiAutomation.rootInActiveWindow?.findAccessibilityNodeInfosByText(text)?.firstOrNull { it.text?.toString()==text }?.let { return it }
                android.os.SystemClock.sleep(100)
            }
            error("Import dialog missing: $text")
        }
        try {
            val callback=NativeSongsActivity::class.java.getDeclaredMethod("onActivityResult",Int::class.javaPrimitiveType,Int::class.javaPrimitiveType,android.content.Intent::class.java).apply { isAccessible=true }
            runOnMainSync { callback.invoke(activity,602,android.app.Activity.RESULT_OK,android.content.Intent().setData(uri)) }
            if(NativeSongImporter.targets(targetContext).size>1) check(node("標準").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK))
            node("取り込み内容")
            uiAutomation.takeScreenshot()?.let { bitmap -> File(targetContext.filesDir,"song-route-proof/import-preview.png").outputStream().use { bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it) };bitmap.recycle() }
            check(node("戻る").performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK))
            waitForIdleSync()
        } finally { runOnMainSync { activity.finish() } }
    }

    private fun verifyCrossSourceManagement(checks:MutableList<String>) {
        val local=NativeSongStorage(targetContext)
        val source=NativeFolderSources.sources(NativeContent.root(targetContext),"Songs").first {it.name=="TjaSafQA"}
        val remote=NativeSongStorage(targetContext,source)
        val stamp=System.currentTimeMillis().toString()
        val a=File(local.root,"Dual-A-$stamp");check(a.mkdir())
        val bName="Dual-B-$stamp"
        remote.createFolder(remote.root,bName)
        var b=File(remote.root,bName)
        val proof=File(targetContext.filesDir,"dual-manager-proof").apply {mkdirs()}
        fun chart(file:File,title:String,wave:String) {file.writeText("TITLE:$title\nWAVE:$wave\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n1000,\n#END\n")}
        try {
            File(a,"shared.ogg").writeBytes(byteArrayOf(7,11,19,23))
            val first=File(a,"first.tja");chart(first,"Dual First","shared.ogg");first.writeText("GENRE:Anime\n"+first.readText())
            val second=File(a,"second.tja");chart(second,"Dual Second","shared.ogg");second.writeText("GENRE:Anime\n"+second.readText())
            val ordinary=File(a,"Ordinary").apply {mkdir()};chart(File(ordinary,"plain.tja"),"Plain Nested","../shared.ogg")
            remote.saveGenre(b,SongFiles.Genre("Other Storage Genre",classification="Game Music"))
            val scan=JSONObject(NativeBridge.nativeSongLibrary(local.root.path))
            fun nodes(json:JSONObject,key:String)=json.getJSONArray(key).let {arr->(0 until arr.length()).map {arr.getJSONObject(it)}}
            check(nodes(scan,"boxes").any {it.getString("path")==b.path && it.getString("title")=="Other Storage Genre"})
            check(nodes(scan,"boxes").none {it.getString("path")==ordinary.path})
            check(nodes(scan,"songs").any {it.getString("path")==File(ordinary,"plain.tja").path && it.isNull("box")})
            checks+="combined catalog uses the gameplay scanner: BOX metadata, ordinary-folder flattening and all registered sources"
            NativeSongStorage.transferSongs(listOf(local to listOf(SongFiles.song(local.root,first))),remote,b,true)
            remote.refresh();b=File(remote.root,bName)
            check(!first.exists() && File(a,"shared.ogg").isFile && second.isFile)
            val moved=File(b,"first/first.tja")
            check(moved.isFile && SongFiles.song(remote.root,moved).missing.isEmpty())
            check(SongFiles.song(remote.root,moved).references.values.single().readBytes().contentEquals(byteArrayOf(7,11,19,23)))
            val updated=JSONObject(NativeBridge.nativeSongLibrary(local.root.path))
            check(nodes(updated,"songs").single {it.getString("title")=="Dual First"}.getString("box")==b.path)
            val movedMetadata=nodes(updated,"songs").single {it.getString("title")=="Dual First"}
            check(movedMetadata.getString("genre")=="Game Music" && movedMetadata.getString("panelGenre")=="Anime" && movedMetadata.getString("chartGenre")=="Anime")
            check(nodes(updated,"boxes").single {it.getString("path")==b.path}.getString("title")=="Other Storage Genre")
            checks+="OpenTaiko parent BOX genre and TJA panel genre are resolved independently of BOX title"

            checks+="moving A song into B genre moves chart and audio on original SAF storage, preserving shared source audio"
            val restore=File(a,"Returned").apply {mkdir()}
            NativeSongStorage.transferSongs(listOf(remote to listOf(SongFiles.song(remote.root,moved))),local,restore,true)
            remote.refresh();check(!File(b,"first/first.tja").exists())
            check(SongFiles.song(local.root,File(restore,"first/first.tja")).missing.isEmpty())
            checks+="cross-source song transfer also works from SAF back to app storage"
            val raw=File(a,"raw.ogg").apply {writeBytes(byteArrayOf(3,5,8))}
            NativeSongStorage.transferFiles(listOf(local to listOf(raw)),remote,b,true)
            remote.refresh();check(!raw.exists() && File(b,"raw.ogg").readBytes().contentEquals(byteArrayOf(3,5,8)))
            checks+="file mode moves a raw OGG without wrapping it as a song"
            val collide=File(a,"raw.ogg").apply {writeBytes(byteArrayOf(99))}
            check(runCatching {NativeSongStorage.transferFiles(listOf(local to listOf(collide)),remote,b,true)}.isFailure)
            check(collide.readBytes().contentEquals(byteArrayOf(99)) && File(b,"raw.ogg").readBytes().contentEquals(byteArrayOf(3,5,8)))
            checks+="cross-source name collision preserves both originals"
            val genreFolder=File(a,"MovedGenre").apply {mkdir()}
            SongFiles.writeGenre(genreFolder,SongFiles.Genre("Preserved BOX",classification="Arcade"))
            File(genreFolder,"audio.ogg").writeBytes(byteArrayOf(13,21))
            chart(File(genreFolder,"genre-song.tja"),"Genre song","audio.ogg")
            NativeSongStorage.transferFiles(listOf(local to listOf(genreFolder)),remote,b,true)
            remote.refresh();check(!genreFolder.exists())
            val movedGenre=File(b,"MovedGenre")
            check(File(movedGenre,"box.def").isFile && SongFiles.song(remote.root,File(movedGenre,"genre-song.tja")).missing.isEmpty())
            check(nodes(JSONObject(NativeBridge.nativeSongLibrary(local.root.path)),"boxes").any {it.getString("path")==movedGenre.path && it.getString("title")=="Preserved BOX"})
            checks+="moving a genre folder across sources preserves BOX metadata and playable assets"

            val ui= startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
            try {
                waitForIdleSync();android.os.SystemClock.sleep(700)
                fun shot(name:String) {uiAutomation.takeScreenshot()?.let {bitmap->File(proof,"$name.png").outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()}}
                var listFailure:Throwable?=null
                runOnMainSync {try {
                    fun views(v:android.view.View):List<android.view.View> = listOf(v)+if(v is android.view.ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
                    val list=views(ui.window.decorView).filterIsInstance<android.widget.ListView>().single()
                    val expected=nodes(JSONObject(NativeBridge.nativeSongLibrary(local.root.path)),"songs").size
                    check(list.adapter.count==expected) {"Song list must contain only songs from all folders"}
                }catch(error:Throwable){listFailure=error}}
                listFailure?.let {throw it}
                checks+="song manager lists only songs, with genre as metadata rather than BOX entries"
                shot("songs")
                runOnMainSync {
                    fun views(v:android.view.View):List<android.view.View> = listOf(v)+if(v is android.view.ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
                    views(ui.window.decorView).filterIsInstance<android.widget.TextView>().first {it.text.toString()=="すべてのジャンル"}.performClick()
                }
                waitForIdleSync();android.os.SystemClock.sleep(250);shot("genres")
                val genreNode=uiAutomation.rootInActiveWindow.findAccessibilityNodeInfosByText("Anime").first {it.text?.toString()=="Anime"}
                check(genreNode.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK))
                waitForIdleSync();android.os.SystemClock.sleep(250);shot("genre-filtered")
                runOnMainSync {
                    fun views(v:android.view.View):List<android.view.View> = listOf(v)+if(v is android.view.ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
                    val expected=nodes(JSONObject(NativeBridge.nativeSongLibrary(local.root.path)),"songs").count {it.getString("genre")=="Anime"}
                    check(views(ui.window.decorView).filterIsInstance<android.widget.ListView>().single().adapter.count==expected)
                }
                checks+="genre filtering groups matching songs across physical folders without listing BOX titles as genres"
                var failure:Throwable?=null
                runOnMainSync {try {
                    fun views(v:android.view.View):List<android.view.View> = listOf(v)+if(v is android.view.ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
                    val fileTab=views(ui.window.decorView).filterIsInstance<android.widget.TextView>().first {it.text.toString()=="ファイル"}
                    check(fileTab.performClick())
                }catch(e:Throwable){failure=e}}
                failure?.let {throw it};waitForIdleSync();android.os.SystemClock.sleep(300)
                runOnMainSync {try {
                    fun views(v:android.view.View):List<android.view.View> = listOf(v)+if(v is android.view.ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
                    val all=views(ui.window.decorView).filterIsInstance<android.widget.TextView>()
                    check(all.any {it.text.toString()=="ファイル管理"})
                    var folderView:android.view.View=all.first {it.text.toString()==a.name}
                    while(!folderView.isClickable && folderView.parent is android.view.View)folderView=folderView.parent as android.view.View
                    check(folderView.performClick())
                }catch(e:Throwable){failure=e}}
                failure?.let {throw it};waitForIdleSync();android.os.SystemClock.sleep(300);shot("files")
                checks+="manager has separate file and game-song views with virtualized rows"
            } finally {runOnMainSync {ui.finish()}}
        } finally {
            check(a.parentFile.canonicalFile==local.root.canonicalFile);a.deleteRecursively()
            if(b.exists())remote.delete(setOf(b))
            local.refresh()
        }
    }

}
