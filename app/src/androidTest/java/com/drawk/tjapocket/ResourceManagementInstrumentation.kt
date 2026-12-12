package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.net.Uri
import android.provider.DocumentsContract as Docs
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import com.drawk.tjapocket.native.*
import org.json.JSONObject
import org.json.JSONArray
import java.io.File

class ResourceManagementInstrumentation:Instrumentation(){
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);start()}
    override fun onStart(){
        val checks=mutableListOf<String>();val root=NativeContent.ensure(targetContext)
        val tag="Resource-QA-"+System.currentTimeMillis()
        val local=mutableListOf<File>();val registrations=mutableListOf<NativeFolderSources.Source>();val backups=mutableListOf<File>()
        var sourceFolder:Uri?=null;var rootConfig:Uri?=null;var activity:NativeSongsActivity?=null
        val createdOriginals=mutableListOf<Uri>()
        val proof=File(targetContext.filesDir,"resource-manager-proof").apply {mkdirs()}
        val resolver=targetContext.contentResolver
        fun onUi(action:()->Unit){var error:Throwable?=null;runOnMainSync {try{action()}catch(e:Throwable){error=e}};error?.let {throw it};waitForIdleSync()}
        fun views(v:View):List<View> = listOf(v)+if(v is ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
        fun nodes(n:AccessibilityNodeInfo):List<AccessibilityNodeInfo> = listOf(n)+(0 until n.childCount).flatMap {n.getChild(it)?.let {nodes(it)}.orEmpty()}
        fun field(name:String)=NativeSongsActivity::class.java.getDeclaredField(name).apply {isAccessible=true}.get(activity)
        fun waitWork(){
            val end=android.os.SystemClock.uptimeMillis()+30000
            do {
                waitForIdleSync()
                val reading=(NativeSongsActivity::class.java.getDeclaredField("directoryTask").apply {isAccessible=true}.get(activity) as? java.util.concurrent.Future<*>)?.isDone==false
                if(field("busy")==false && !reading){waitForIdleSync();return}
                android.os.SystemClock.sleep(25)
            }while(android.os.SystemClock.uptimeMillis()<end)
            error("Resource manager did not finish loading")
        }
        fun click(text:String){
            var found=emptyList<AccessibilityNodeInfo>();var count=0
            do {
                found=uiAutomation.rootInActiveWindow.findAccessibilityNodeInfosByText(text).filter {it.text?.toString()==text}
                if(found.isNotEmpty())break
                if(nodes(uiAutomation.rootInActiveWindow).firstOrNull {it.isScrollable}?.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD)!=true)break
                android.os.SystemClock.sleep(150)
            }while(count++<8)
            var node=found.firstOrNull {it.isClickable} ?: found.firstOrNull {it.parent?.isClickable==true} ?: error("Missing control $text")
            while(!node.isClickable)node=node.parent
            check(node.performAction(AccessibilityNodeInfo.ACTION_CLICK));waitForIdleSync();android.os.SystemClock.sleep(100)
        }
        fun invoke(name:String,vararg arguments:Any){onUi {NativeSongsActivity::class.java.declaredMethods.first {it.name==name && it.parameterCount==arguments.size}.apply {isAccessible=true}.invoke(activity,*arguments)}}
        fun shot(name:String){android.os.SystemClock.sleep(200);uiAutomation.takeScreenshot()!!.let {bitmap->File(proof,"$name.png").outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()}}
        fun create(parent:Uri,name:String,bytes:ByteArray):Uri = Docs.createDocument(resolver,parent,"application/octet-stream",name)!!.also {uri->resolver.openOutputStream(uri,"w")!!.use {it.write(bytes)}}
        fun children(tree:Uri,folder:Uri):Map<String,Uri> = resolver.query(Docs.buildChildDocumentsUriUsingTree(tree,Docs.getDocumentId(folder)),arrayOf(Docs.Document.COLUMN_DISPLAY_NAME,Docs.Document.COLUMN_DOCUMENT_ID),null,null,null)!!.use {cursor->buildMap {while(cursor.moveToNext())put(cursor.getString(0),Docs.buildDocumentUriUsingTree(tree,cursor.getString(1)))}}
        fun register(kind:String,tree:Uri):NativeFolderSources.Source {
            check(NativeFolderSources.sources(root,kind).none {it.uri==tree.toString()})
            NativeFolderSources.add(targetContext,kind,tree)
            return NativeFolderSources.sources(root,kind).single {it.uri==tree.toString()}.also {registrations+=it}
        }
        val result=runCatching {
            NativeFolderSources.kinds.keys.forEach {kind->
                val storage=NativeSongStorage(targetContext,kind=kind)
                val folder=File(storage.root,"$tag-$kind").apply {check(mkdir())};local+=folder
                File(folder,"item.txt").writeText(kind)
                storage.createFolder(folder,"Destination")
                storage.rename(File(folder,"item.txt"),"renamed.txt")
                NativeSongStorage.transferFiles(listOf(storage to listOf(File(folder,"renamed.txt"))),storage,File(folder,"Destination"),true)
                check(!File(folder,"renamed.txt").exists() && File(folder,"Destination/renamed.txt").readText()==kind)
                val removed=storage.delete(setOf(File(folder,"Destination")));backups+=removed.backup
                check(!File(folder,"Destination").exists());storage.restore(removed);check(File(folder,"Destination/renamed.txt").isFile)
            }
            checks+="all six content kinds support create, rename, verified move, delete and undo"
            val songs=NativeSongStorage(targetContext);val fonts=NativeSongStorage(targetContext,kind="Fonts")
            check(runCatching {fonts.createFolder(fonts.root,"_tjapocket_source_spoofed__font")}.isFailure)
            check(runCatching {NativeSongStorage.transferFiles(listOf(songs to listOf(local.first())),fonts,fonts.root,false)}.isFailure)
            val bundledId=NativeSkin.available(targetContext).first { it.bundled }.id
            check(runCatching {NativeSongStorage(targetContext,kind="System").delete(setOf(File(root,"System/$bundledId")))}.isFailure)
            checks+="cross-kind moves and bundled-skin deletion are rejected before mutation"
            val songSource=NativeFolderSources.sources(root,"Songs").first {it.name=="TjaSafQA"}
            val tree=Uri.parse(songSource.uri);val original=NativeDocumentTree.root(tree)
            sourceFolder=Docs.createDocument(resolver,original,Docs.Document.MIME_TYPE_DIR,tag)!!
            val fontAsset=checkNotNull(NativeChrome.defaultFontAsset(targetContext)){"default font asset"}
            val fontBytes=targetContext.assets.open(fontAsset).use {it.readBytes()}
            val fontUri=create(sourceFolder,"$tag.ttf",fontBytes)
            val otherFontUri=create(sourceFolder,"$tag-other.ttf",fontBytes)
            create(sourceFolder,"SkinConfig.ini","Name=QA\n".toByteArray())
            val zipBytes=java.io.ByteArrayOutputStream().also {out->java.util.zip.ZipOutputStream(out).use {zip->
                zip.putNextEntry(java.util.zip.ZipEntry("archive/inner/$tag-Skin/SkinConfig.ini"));zip.write("Name=QA\n".toByteArray());zip.closeEntry()
                zip.putNextEntry(java.util.zip.ZipEntry("archive/inner/$tag-Skin/Graphics/test.txt"));zip.write(byteArrayOf(1,2,3));zip.closeEntry()
            }}.toByteArray()
            val zipUri=create(sourceFolder,"$tag.zip",zipBytes)
            val system=NativeSongStorage(targetContext,kind="System")
            val batch=NativeAssetImporter.prepare(targetContext,"System",listOf(zipUri),NativeAssetImporter.Mode.ZIP)
            check(NativeAssetImporter.commit(batch,system,system.root)==1)
            val imported=File(system.root,"$tag-Skin");local+=imported
            check(File(imported,"Graphics/test.txt").readBytes().contentEquals(byteArrayOf(1,2,3)))
            check(NativeSkin.idForPath(targetContext,imported.path)!=null)
            checks+="ZIP skin import is recognized by the actual skin catalog"
            check(!children(tree,original).containsKey("SkinConfig.ini"))
            rootConfig=create(original,"SkinConfig.ini","Name=Direct QA\n".toByteArray())
            val beforeFolderImport=system.children(system.root).map {it.canonicalPath}.toSet()
            val folderBatch=NativeAssetImporter.prepare(targetContext,"System",listOf(tree),NativeAssetImporter.Mode.FOLDER)
            check(NativeAssetImporter.commit(folderBatch,system,system.root)==1)
            val importedFolder=system.children(system.root).single {it.canonicalPath !in beforeFolderImport};local+=importedFolder
            check(File(importedFolder,"SkinConfig.ini").isFile)
            checks+="single-skin folder import preserves the skin directory"
            repeat(2){index->
                val files=NativeAssetImporter.prepare(targetContext,"Fonts",listOf(fontUri,otherFontUri,fontUri),NativeAssetImporter.Mode.FILES)
                check(files.items.size==2);check(NativeAssetImporter.commit(files,fonts,fonts.root)==2)
                listOf(tag,"$tag-other").forEach {base->
                    val copied=File(fonts.root,if(index==0)"$base.ttf" else "$base (2).ttf");local+=copied
                    check(copied.readBytes().contentEquals(fontBytes));android.graphics.Typeface.createFromFile(copied)
                }
            }
            check(NativeContent.fontChoices(root).any {it.directory.name=="$tag (2).ttf"})
            checks+="multi-file font import deduplicates inputs, preserves extensions and remains selectable"
            val bad=java.io.ByteArrayOutputStream().also {out->java.util.zip.ZipOutputStream(out).use {zip->zip.putNextEntry(java.util.zip.ZipEntry("../escape.txt"));zip.write(1);zip.closeEntry()}}.toByteArray()
            val badUri=create(sourceFolder,"bad.zip",bad)
            check(runCatching {NativeAssetImporter.prepare(targetContext,"System",listOf(badUri),NativeAssetImporter.Mode.ZIP)}.isFailure)
            checks+="resource ZIP import rejects traversal paths"
            val fontSource=register("Fonts",tree);val remote=NativeSongStorage(targetContext,fontSource)
            check(!NativeFolderSources.wrapped(root,fontSource))
            check(remote.children(remote.root).all {NativeFolderSources.belongsTo(fontSource,it.name)})
            val cached=remote.resolve("$tag/$tag.ttf");check(cached.isFile && remote.relative(cached)=="$tag/$tag.ttf")
            check(!fonts.owns(cached) && remote.displayName(remote.resolve(tag))==tag)
            remote.rename(cached,"$tag-renamed.ttf")
            check(children(tree,sourceFolder).containsKey("$tag-renamed.ttf"))
            val localTarget=File(fonts.root,"$tag-Fonts/Destination")
            NativeSongStorage.transferFiles(listOf(remote to listOf(remote.resolve("$tag/$tag-renamed.ttf"))),fonts,localTarget,false)
            check(File(localTarget,"$tag-renamed.ttf").readBytes().contentEquals(fontBytes))
            checks+="flat SAF resource collections map logical paths, edit originals and copy back with verification"
            val skinSource=register("System",tree);val direct=NativeSongStorage(targetContext,skinSource)
            check(NativeFolderSources.wrapped(root,skinSource) && File(direct.root,"SkinConfig.ini").isFile)
            val deleted=direct.delete(setOf(File(direct.root,"SkinConfig.ini")));backups+=deleted.backup
            check(!NativeFolderSources.wrapped(root,skinSource) && direct.resolve(tag).isDirectory)
            direct.restore(deleted);check(NativeFolderSources.wrapped(root,skinSource) && File(direct.root,"SkinConfig.ini").isFile)
            checks+="direct SAF skin roots remain manageable when the layout changes and are undoable"
            activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).putExtra("kind","System").putExtra("view","files").addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSongsActivity
            waitWork();shot("skins")
            onUi {check(views(activity.window.decorView).filterIsInstance<android.widget.TextView>().any {it.text.toString()==NativeLanguage.text(targetContext,"ファイル")});views(activity.window.decorView).first {it.contentDescription?.toString()=="管理する種類"}.performClick()}
            click("フォント");waitWork();shot("fonts")
            check(field("kind")=="Fonts" && field("filesMode")==true)
            val beforeUiImport=fonts.children(fonts.root).map {it.canonicalPath}.toSet()
            val renamedUri=children(tree,sourceFolder).getValue("$tag-renamed.ttf")
            val data=android.content.Intent().apply {
                clipData=android.content.ClipData.newRawUri("fonts",renamedUri).apply {addItem(android.content.ClipData.Item(otherFontUri))}
            }
            check(data.data==null)
            invoke("onActivityResult",712,android.app.Activity.RESULT_OK,data);waitWork()
            check(field("assetBatch")!=null);click("追加");waitWork();click("閉じる")
            val uiImports=fonts.children(fonts.root).filter {it.canonicalPath !in beforeUiImport};local+=uiImports
            check(uiImports.size==2 && uiImports.all {it.readBytes().contentEquals(fontBytes)})
            checks+="multiple-file picker results reach preview and verified import through the visible UI"
            invoke("chooseStorage");click(fontSource.name);waitWork();shot("external-fonts")
            onUi {check(views(activity.window.decorView).filterIsInstance<android.widget.TextView>().none {it.text.toString().contains("_tjapocket_source_")})}
            onUi {
                mapOf("pendingAssetUris" to arrayListOf(renamedUri.toString()),"pendingAssetMode" to NativeAssetImporter.Mode.FILES.ordinal,"pendingAssetFolder" to "").forEach {(name,value)->
                    NativeSongsActivity::class.java.getDeclaredField(name).apply {isAccessible=true}.set(activity,value)
                }
            }
            val saved=Bundle();invoke("onSaveInstanceState",saved)
            check(saved.getString("kind")=="Fonts" && saved.getString("source")==fontSource.id && saved.getString("folder")=="" && saved.getInt("pendingAssetMode")==NativeAssetImporter.Mode.FILES.ordinal)
            invoke("onActivityResult",701,android.app.Activity.RESULT_OK,android.content.Intent().setData(tree));waitWork()
            check(field("pendingAssetMode")==null && field("assetBatch")!=null)
            click("追加");waitWork();click("閉じる")
            val originalFile=children(tree,original).getValue("$tag-renamed.ttf");createdOriginals+=originalFile
            check(resolver.openInputStream(originalFile)!!.use {it.readBytes()}.contentEquals(fontBytes))
            checks+="matching write-grant results resume the selected import and publish to original SAF storage"
            click("曲一覧");waitWork();check(field("kind")=="Songs" && field("filesMode")==false)
            checks+="the compact manager switches resource types and external storage without exposing cache names"
        }
        activity?.let {onUi {it.finish()}}
        registrations.asReversed().forEach {source->NativeFolderSources.remove(targetContext,source);NativeFolderSources.directory(root,source.kind).listFiles().orEmpty().filter {NativeFolderSources.belongsTo(source,it.name)}.forEach {it.deleteRecursively()};File(root,".folder-layouts/${source.id}").delete()}
        createdOriginals.forEach {Docs.deleteDocument(resolver,it)}
        rootConfig?.let {Docs.deleteDocument(resolver,it)};sourceFolder?.let {Docs.deleteDocument(resolver,it)}
        local.forEach {file->check(SongFiles.contains(root,file) && file.canonicalFile!=root.canonicalFile);file.deleteRecursively()}
        backups.forEach {it.deleteRecursively()};NativeSkin.refreshAvailable(targetContext);NativeContent.reconcileSelections(root);NativeContent.reload(root)
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: "")
        File(proof,"result.json").writeText(report.toString(2));finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
