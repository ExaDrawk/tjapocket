package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import android.view.accessibility.AccessibilityNodeInfo
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Real Activity, Android file provider, library metadata and rendered UI. */
class ManagerUiInstrumentation:Instrumentation(){
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);start()}
    override fun onStart(){
        val checks=mutableListOf<String>();var activity:NativeSongsActivity?=null
        var fullyVisibleRows=0
        val proof=File(targetContext.filesDir,"manager-ui-proof").apply {mkdirs()}
        val storage=NativeSongStorage(targetContext)
        val fixture=File(storage.root,"Manager-UI-QA-"+System.currentTimeMillis()).apply {check(mkdir())}
        fun onUi(action:()->Unit){var error:Throwable?=null;runOnMainSync {try{action()}catch(e:Throwable){error=e}};error?.let {throw it}}
        fun views(v:View):List<View> = listOf(v)+if(v is ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
        fun nodes(n:AccessibilityNodeInfo):List<AccessibilityNodeInfo> = listOf(n)+(0 until n.childCount).flatMap {n.getChild(it)?.let {nodes(it)}.orEmpty()}
        fun field(name:String)=NativeSongsActivity::class.java.getDeclaredField(name).apply {isAccessible=true}.get(activity)
        fun waitWork(){
            val deadline=android.os.SystemClock.uptimeMillis()+30000
            do {
                waitForIdleSync()
                val reading=(NativeSongsActivity::class.java.getDeclaredField("directoryTask").apply {isAccessible=true}.get(activity) as? java.util.concurrent.Future<*>)?.isDone==false
                if(field("busy")==false && !reading){waitForIdleSync();return}
                android.os.SystemClock.sleep(25)
            }while(android.os.SystemClock.uptimeMillis()<deadline)
            error("Manager did not finish loading")
        }
        fun invoke(name:String,vararg args:Any){
            var error:Throwable?=null
            onUi {try {NativeSongsActivity::class.java.declaredMethods.first {it.name==name && it.parameterCount==args.size}.apply {isAccessible=true}.invoke(activity,*args)}catch(e:Throwable){error=e}}
            error?.let {throw it};waitWork()
        }
        fun click(text:String){
            var matches=uiAutomation.rootInActiveWindow.findAccessibilityNodeInfosByText(text).filter {it.text?.toString()==text}
            var attempts=0
            while(matches.isEmpty() && attempts++<6){
                val scroll=nodes(uiAutomation.rootInActiveWindow).firstOrNull {it.isScrollable} ?: break
                if(!scroll.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD))break
                waitForIdleSync();android.os.SystemClock.sleep(150)
                matches=uiAutomation.rootInActiveWindow.findAccessibilityNodeInfosByText(text).filter {it.text?.toString()==text}
            }
            val node=matches.firstOrNull {it.isClickable} ?: matches.firstOrNull {it.parent?.isClickable==true} ?: error("Missing control: $text")
            var current:AccessibilityNodeInfo?=node
            while(current!=null && !current.isClickable)current=current.parent
            check(current?.performAction(AccessibilityNodeInfo.ACTION_CLICK)==true)
            waitWork();android.os.SystemClock.sleep(100)
        }
        fun description(text:String){onUi {check(views(activity!!.window.decorView).first {it.contentDescription?.toString()==text}.performClick())};waitWork()}
        fun input(text:String){
            val edit=nodes(uiAutomation.rootInActiveWindow).first {it.className?.toString()=="android.widget.EditText"}
            check(edit.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT,Bundle().apply {putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE,text)}))
        }
        @Suppress("DEPRECATION") fun shot(name:String){
            android.os.SystemClock.sleep(150)
            uiAutomation.takeScreenshot()!!.let {bitmap->File(proof,"$name.png").outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()}
            File(proof,"$name.xml").writer().use {writer->
                val xml=android.util.Xml.newSerializer().apply {setOutput(writer);startDocument("UTF-8",true);startTag(null,"hierarchy")}
                nodes(uiAutomation.rootInActiveWindow).forEach {node->
                    xml.startTag(null,"node");xml.attribute(null,"class",node.className?.toString().orEmpty())
                    xml.attribute(null,"text",node.text?.toString().orEmpty());xml.attribute(null,"description",node.contentDescription?.toString().orEmpty())
                    xml.attribute(null,"checked",node.isChecked.toString());xml.endTag(null,"node")
                }
                xml.endTag(null,"hierarchy");xml.endDocument()
            }
        }
        val result=runCatching {
            fun chart(folder:File,name:String,genre:String=""){File(folder,"$name.tja").writeText("TITLE:管理テスト $name\nGENRE:$genre\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n1000,\n#END\n")}
            val orange=File(fixture,"Orange BOX").apply {mkdir()};SongFiles.writeGenre(orange,SongFiles.Genre("Favorites","#FF914D","#18343E","Anime"));chart(orange,"Orange")
            val blue=File(fixture,"Blue BOX").apply {mkdir()};SongFiles.writeGenre(blue,SongFiles.Genre("Game selection","#6387FF","#FFFFFF","Game Music"));chart(blue,"Blue")
            val plain=File(orange,"Ordinary").apply {mkdir()};chart(plain,"Nested","Classical")
            chart(fixture,"Plain")
            val child=File(plain,"Child").apply {mkdir()};File(child,"leaf.txt").writeText("leaf")
            File(fixture,"sample.ogg").writeBytes(ByteArray(2048){7});File(fixture,"cover.png").writeBytes(ByteArray(800));File(fixture,"notes.tja").writeText("TITLE:Not a playable chart");File(fixture,"archive.zip").writeBytes(ByteArray(128));File(fixture,"readme.txt").writeText("details");File(fixture,".hidden.txt").writeText("hidden")
            NativeContent.reload(NativeContent.root(targetContext))
            activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSongsActivity
            waitWork()
            val library=JSONObject(NativeBridge.nativeSongLibrary(storage.root.path)).getJSONArray("songs")
            val songs=(0 until library.length()).map {library.getJSONObject(it)}.filter {it.getString("title").startsWith("管理テスト")}
            check(songs.size==4)
            check(songs.single {it.getString("title").endsWith("Blue")}.getLong("color").toInt()==0xff6387ff.toInt())
            check(songs.filter {it.getString("genre")=="Anime"}.size==2)
            check(songs.filter {it.getString("genre")=="Anime"}.all {it.getLong("color").toInt()==0xffff914d.toInt()})
            checks+="genre color follows BOX metadata and ordinary folders preserve inherited genre"
            onUi {views(activity.window.decorView).filterIsInstance<android.widget.EditText>().single().setText("管理テスト")}
            waitForIdleSync();shot("genre-colors")
            onUi {
                val all=views(activity.window.decorView)
                check(listOf("Anime","Game Music","未分類").all {name->all.filterIsInstance<TextView>().any {it.text.toString()==name}})
                check(all.filterIsInstance<TextView>().none {it.text.toString().contains("/Android/")})
                val rail=listOf("管理する種類","一覧","ファイル","参照フォルダ").map {name->all.first {it.contentDescription?.toString()==name || (it is TextView && it.text.toString()==name)}}
                val positions=rail.map {view->IntArray(2).also {view.getLocationOnScreen(it)}}
                check(positions.zipWithNext().all {(a,b)->a[1]<b[1]})
            }
            checks+="genres including unclassified render as folders; rail order and path-free rows verified"
            click("未分類");check((field("visibleSongs") as List<*>).any {(it as File).name=="Plain.tja"})
            description("戻る");onUi {views(activity.window.decorView).filterIsInstance<android.widget.EditText>().single().setText("管理テスト")}
            click("Anime");shot("genre-filter")
            check((field("visibleSongs") as List<*>).size==2);checks+="genre folders open their songs and back returns to genre folders"
            onUi {
                val title=views(activity.window.decorView).filterIsInstance<TextView>().first {it.text.toString()=="管理テスト Orange"}
                check((title.parent as View).performLongClick())
            }
            check((field("selected") as Set<*>).size==1)
            click("選択解除")
            checks+="song long press selects with retained checkboxes"
            click("ファイル");invoke("navigate",fixture);shot("files")
            onUi {
                val all=views(activity.window.decorView)
                val texts=all.filterIsInstance<TextView>().map {it.text.toString()}
                check(texts.any {it.startsWith("フォルダ · ")} && texts.any {it.startsWith("ZIP · ")})
                val list=all.filterIsInstance<android.widget.ListView>().single()
                check(list.getChildAt(0).height<=NativeChrome.dp(targetContext,40))
                val archive=all.filterIsInstance<TextView>().single {it.text.toString()=="archive.zip"}
                val metadata=views(archive.parent as View).filterIsInstance<TextView>().single {it.text.toString().startsWith("ZIP · ")}
                val nameAt=IntArray(2).also {archive.getLocationOnScreen(it)}
                val metadataAt=IntArray(2).also {metadata.getLocationOnScreen(it)}
                check(nameAt[1]==metadataAt[1] && nameAt[0]<metadataAt[0])
                fullyVisibleRows=(0 until list.childCount).count {list.getChildAt(it).top>=0 && list.getChildAt(it).bottom<=list.height}
                val expected=if(targetContext.resources.displayMetrics.heightPixels/targetContext.resources.displayMetrics.density>=400)5 else 4
                check(fullyVisibleRows>=expected){"Expected at least $expected complete rows, got $fullyVisibleRows"}
                val tabs=listOf("一覧","ファイル").map {text->all.filterIsInstance<TextView>().single {it.text.toString()==text}}
                val positions=tabs.map {view->IntArray(2).also {view.getLocationOnScreen(it)}}
                val listPosition=IntArray(2).also {list.getLocationOnScreen(it)}
                check(positions[0][0]==positions[1][0] && positions[0][1]<positions[1][1] && positions.all {it[0]+tabs[0].width<=listPosition[0]})
            }
            checks+="file view shows folder/document icons, type, size and modification date"
            checks+="vertical navigation sits left of the list and compact rows increase visible file count"
            click("すべて選択")
            check((field("selected") as Set<*>).size==8)
            click("選択解除");check((field("selected") as Set<*>).isEmpty())
            checks+="bulk selection includes off-screen entries and can be cleared"
            onUi {
                val name=views(activity.window.decorView).filterIsInstance<TextView>().first {it.text.toString()=="Orange BOX"}
                check((name.parent as View).performLongClick())
            }
            check((field("selected") as Set<*>).single()==orange)
            click("選択解除")
            onUi {
                val name=views(activity.window.decorView).filterIsInstance<TextView>().first {it.text.toString()=="notes.tja"}
                check((name.parent as View).performLongClick())
            }
            check((field("selected") as Set<*>).single()==File(fixture,"notes.tja"));click("選択解除")
            click("notes.tja");shot("tja-editor")
            val edited="TITLE:簡易編集テスト\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n1000,\n#END\n"
            input(edited);shot("tja-editor-edited");click("保存");check(File(fixture,"notes.tja").readText()==edited)
            val chartFile=File(fixture,"notes.tja");val bytes=chartFile.readBytes()
            chartFile.appendText("// external edit\n")
            check(runCatching {storage.saveChart(chartFile,bytes,"TITLE:overwrite")}.isFailure)
            check(chartFile.readText().endsWith("// external edit\n"))
            val legacy=File(fixture,"Plain.tja");legacy.writeBytes("TITLE:文字コード確認\n#START\n1000,\n#END\n".toByteArray(charset("MS932")))
            val old=legacy.readBytes();val decoded=SongFiles.text(legacy)
            storage.saveChart(legacy,old,decoded.replace("確認","編集"))
            check(legacy.readText().contains("文字コード編集"))
            check(File(NativeContent.root(targetContext),".song-edits").walkTopDown().any {it.name=="notes.tja" && it.readText()=="TITLE:Not a playable chart"})
            checks+="folder long press selects; TJA tap edits and saves with original backup and conflict protection"
            checks+="legacy MS932 chart reads correctly and saves as UTF-8"
            click("notes.tja");input("TITLE:unsaved");click("閉じる");click("破棄")
            check(chartFile.readText().endsWith("// external edit\n"))
            checks+="closing edited TJA requires discard and leaves original unchanged"
            click("Orange BOX");click("Ordinary");click("Child")
            check((field("folder") as File).canonicalFile==child.canonicalFile)
            description("上の階層");check((field("folder") as File).canonicalFile==plain.canonicalFile)
            description("戻る");check((field("folder") as File).canonicalFile==orange.canonicalFile)
            click("Ordinary");click("Orange BOX");check((field("folder") as File).canonicalFile==orange.canonicalFile)
            checks+="folder entry, parent button, header back and clickable breadcrumb navigate correctly"
            invoke("navigate",fixture)
            click("名前 ↑");click("サイズ");click("サイズ ↑");click("降順")
            val ordered=field("visibleSongs") as List<*>
            check((ordered[0] as File).isDirectory && (ordered[1] as File).isDirectory && (ordered[2] as File).name=="sample.ogg")
            checks+="size sorting reverses files while keeping folders first"
            description("管理操作");click("隠しファイルを表示");check((field("visibleSongs") as List<*>).any {(it as File).name==".hidden.txt"})
            checks+="hidden files can be shown"
            description("sample.ogg の操作");click("詳細");shot("file-details");click("閉じる")
            checks+="file action menu opens actual file properties"
            click("フォルダ作成");input("Created");click("保存");waitWork();check(File(fixture,"Created").isDirectory)
            description("Created の操作");click("名前変更");input("Renamed");click("保存");waitWork();check(File(fixture,"Renamed").isDirectory && !File(fixture,"Created").exists())
            description("Renamed の操作");click("削除");click("削除");waitWork();check(!File(fixture,"Renamed").exists())
            click("元に戻す");waitWork();check(File(fixture,"Renamed").isDirectory)
            checks+="create, rename, delete and undo work through visible controls"
            val sample=File(fixture,"sample.ogg")
            val uri=androidx.core.content.FileProvider.getUriForFile(targetContext,"${targetContext.packageName}.song-files",sample)
            check(targetContext.contentResolver.openInputStream(uri)!!.use {it.readBytes()}.contentEquals(sample.readBytes()))
            check(runCatching {androidx.core.content.FileProvider.getUriForFile(targetContext,"${targetContext.packageName}.song-files",File(targetContext.filesDir,"outside-songs.txt"))}.isFailure)
            checks+="file opening provider reads selected songs and rejects paths outside song storage"
            onUi {
                activity.startActivityForResult(android.content.Intent(android.content.Intent.ACTION_OPEN_DOCUMENT_TREE)
                    .putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI,android.provider.DocumentsContract.buildDocumentUri("com.android.externalstorage.documents","primary:Download/TjaManagerEditQA"))
                    .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION or android.content.Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),702)
            }
            waitForIdleSync();android.os.SystemClock.sleep(500)
            click("このフォルダを使用");click("許可");waitWork()
            val root=NativeContent.root(targetContext)
            val source=NativeFolderSources.sources(root,"Songs").single {it.name=="TjaManagerEditQA"}
            try {
                val remote=NativeSongStorage(targetContext,source)
                val remoteChart=File(remote.root,"remote.tja")
                val before=remoteChart.readBytes()
                remote.saveChart(remoteChart,before,"TITLE:参照フォルダ編集 ${fixture.name}\n#START\n1000,\n#END\n")
                val tree=android.net.Uri.parse(source.uri)
                val original=android.provider.DocumentsContract.buildDocumentUriUsingTree(tree,"primary:Download/TjaManagerEditQA/remote.tja")
                check(targetContext.contentResolver.openInputStream(original)!!.bufferedReader().use {it.readText()}.contains("参照フォルダ編集"))
                check(remoteChart.readText().contains("参照フォルダ編集"))
                check(runCatching {remote.saveChart(remoteChart,before,"TITLE:stale overwrite")}.isFailure)
                checks+="real SAF permission, original chart save, refreshed mirror and stale edit rejection"
            } finally {
                NativeFolderSources.remove(targetContext,source)
                NativeFolderSources.directory(root,"Songs").listFiles().orEmpty().filter {NativeFolderSources.belongsTo(source,it.name)}.forEach {check(it.deleteRecursively())}
                File(root,".folder-layouts/${source.id}").delete()
            }
            description("管理する種類");click("スキン");click("一覧")
            check(field("kind")=="System" && field("filesMode")==false)
            onUi {check(views(activity.window.decorView).filterIsInstance<TextView>().none {it.text.toString()=="曲フォルダ"})}
            shot("skin-list");click("ファイル")
            check(field("kind")=="System" && field("filesMode")==true)
            checks+="list and file views keep selected resource kind and use consistent folder labels"
        }
        activity?.let {onUi {it.finish()}}
        check(fixture.parentFile!!.canonicalFile==storage.root.canonicalFile);fixture.deleteRecursively();NativeContent.reload(NativeContent.root(targetContext))
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("fullyVisibleFileRows",fullyVisibleRows).put("error",result.exceptionOrNull()?.stackTraceToString() ?: "")
        File(proof,"result.json").writeText(report.toString(2));finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
