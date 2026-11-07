package com.drawk.tjapocket.native

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract as Documents
import java.io.File
import java.util.UUID

/** Original storage is mutated; a registered folder's playback cache is only a snapshot. */
internal class NativeSongStorage(val context: Context, val source: NativeFolderSources.Source? = null,val kind:String=source?.kind ?: "Songs") {
    init {require(kind in NativeFolderSources.kinds && (source==null || source.kind==kind))}
    val label get() = source?.name ?: NativeLanguage.text(context,"標準")
    val root: File get() {
        val content=NativeContent.root(context)
        return if(source==null) NativeFolderSources.directory(content,kind) else NativeFolderSources.fileDirectory(content,source)
    }
    private fun flat()=source!=null && !NativeFolderSources.wrapped(NativeContent.root(context),source)
    private fun owns(file:File,base:File,flatSource:Boolean):Boolean {
        val canonical=file.canonicalFile
        if(canonical!=base && !canonical.path.startsWith(base.path+File.separator))return false
        val first=canonical.relativeTo(base).invariantSeparatorsPath.substringBefore('/')
        return if(first.isEmpty() || first==".")true else if(flatSource)NativeFolderSources.belongsTo(source!!,first)
            else source!=null || !NativeFolderSources.isMirror(first)
    }
    fun owns(file:File)=owns(file,root.canonicalFile,flat())
    fun displayName(file:File)=if(flat() && file.parentFile.canonicalFile==root.canonicalFile)NativeFolderSources.displayName(file)else file.name
    fun children(folder:File):List<File> {
        val base=root.canonicalFile;val flatSource=flat();val rootFolder=folder.canonicalFile==base
        require(owns(folder,base,flatSource)){"使用できないパスがあります"}
        return (folder.listFiles() ?: error("フォルダを読み取れません")).filter {
            owns(it,base,flatSource) && !it.name.startsWith(NativeDocumentTree.IMPORT_PREFIX) && it.name!=".tjapocket-folders" &&
                !(source==null && kind=="System" && rootFolder && it.name in setOf("_catalog","_defaults"))
        }
    }
    fun child(parent:File,name:String):File {
        require(owns(parent)){"使用できないパスがあります"}
        require(source!=null || parent.canonicalFile!=root.canonicalFile ||
            (!NativeFolderSources.isMirror(name) && !(kind=="System" && name in setOf("_catalog","_defaults")))){"使用できない名前です"}
        SongFiles.child(root,parent,name)
        return SongFiles.child(root,parent,if(flat() && parent.canonicalFile==root.canonicalFile)NativeFolderSources.cacheName(source!!,name)else name)
    }
    fun resolve(path:String):File {
        if(path.isEmpty())return root
        require(!path.startsWith('/') && path.split('/').all {NativeDocumentTree.safeName(it)}){"使用できないパスがあります"}
        val first=path.substringBefore('/')
        val cachePath=if(flat())NativeFolderSources.cacheName(source!!,first)+path.removePrefix(first)else path
        return SongFiles.inside(root,File(root,cachePath))
    }
    fun writable() = source==null || context.contentResolver.persistedUriPermissions.any { it.uri.toString()==source.uri && it.isWritePermission }
    fun refresh() {
        source?.let {NativeFolderSources.refresh(context,it)}
        val content=NativeContent.root(context)
        if(kind=="System")NativeSkin.refreshAvailable(context)
        if(kind!="Songs")NativeContent.reconcileSelections(content)
        NativeContent.reload(content)
    }
    private fun requireEditable(files:Collection<File>) {
        if(kind=="System" && source==null)NativeSkin.refreshAvailable(context)
        require(files.none {kind=="System" && source==null && NativeSkin.bundledDirectory(context,it)}){"同梱スキンは移動・名前変更・削除できません"}
    }
    fun relative(file: File):String {
        require(owns(file)){"使用できないパスがあります"}
        val path=SongFiles.inside(root,file).relativeTo(root.canonicalFile).invariantSeparatorsPath.let {if(it==".")"" else it}
        return if(flat() && path.isNotEmpty())NativeFolderSources.displayName(File(path.substringBefore('/')))+path.removePrefix(path.substringBefore('/')) else path
    }
    private fun removePublished(parent: File, name: String) {
        val file=child(parent,name)
        if(source==null) check(file.deleteRecursively())
        else check(Documents.deleteDocument(resolver,document((relative(parent)+"/"+name).trimStart('/'))))
    }
    private val resolver get()=context.contentResolver
    private val tree get()=Uri.parse(source!!.uri)
    private fun children(parent: Uri): Map<String,Uri> {
        return resolver.query(Documents.buildChildDocumentsUriUsingTree(tree,Documents.getDocumentId(parent)),
            arrayOf(Documents.Document.COLUMN_DISPLAY_NAME,Documents.Document.COLUMN_DOCUMENT_ID),null,null,null)?.use { cursor ->
            buildMap { while(cursor.moveToNext()) put(cursor.getString(0),Documents.buildDocumentUriUsingTree(tree,cursor.getString(1))) }
        } ?: error("フォルダを読み取れません")
    }
    private fun document(path: String, createParents: Boolean=false): Uri {
        var current=NativeDocumentTree.root(tree)
        path.split('/').filter { it.isNotEmpty() && it!="." }.forEach { name ->
            require(NativeDocumentTree.safeName(name))
            current=children(current)[name] ?: if(createParents) Documents.createDocument(resolver,current,Documents.Document.MIME_TYPE_DIR,name)
                ?: error("保存先に書き込めません") else error("ファイルが見つかりません")
        }
        return current
    }
    private fun copyDocument(local: File, parent: Uri, name: String): Uri {
        val created=Documents.createDocument(resolver,parent,if(local.isDirectory) Documents.Document.MIME_TYPE_DIR else "application/octet-stream",name)
            ?: error("保存先に書き込めません")
        try {
            if(local.isDirectory) local.listFiles().orEmpty().forEach { copyDocument(it,created,it.name) }
            else resolver.openOutputStream(created,"w")?.use { output -> local.inputStream().use { it.copyTo(output) } }
                ?: error("保存先に書き込めません")
            return created
        } catch(error: Exception) { runCatching { Documents.deleteDocument(resolver,created) };throw error }
    }

    /** Publish a chart sidecar to a registered source before updating its local mirror. */
    fun writeSidecar(chart: File, name: String, bytes: ByteArray) {
        require(source != null && kind == "Songs" && owns(chart) && chart.isFile && NativeDocumentTree.safeName(name))
        check(writable()) { "保存先への書き込みを許可してください" }
        val parent = document(relative(chart.parentFile))
        val entries = children(parent)
        require(entries.keys.none { it != name && it.equals(name, true) }) { "同名のファイルがあります" }
        val existing = entries[name]
        val mirror = File(chart.parentFile, name)
        fun readSmall(uri: Uri): ByteArray = resolver.openInputStream(uri)?.use { input ->
            val out = java.io.ByteArrayOutputStream()
            val buffer = ByteArray(8192)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                require(out.size() + count <= 1024 * 1024) { "目印ファイルが大きすぎます" }
                out.write(buffer, 0, count)
            }
            out.toByteArray()
        } ?: error("目印を読み取れません")
        if (existing != null) {
            val remote = readSmall(existing)
            require(mirror.isFile && remote.contentEquals(mirror.readBytes())) { "目印ファイルが更新されています" }
        } else require(!mirror.exists()) { "目印ファイルが更新されています" }
        val payload = File.createTempFile("training-markers-", ".ini", context.cacheDir)
        try {
            payload.writeBytes(bytes)
            val staged = copyDocument(payload, parent, NativeDocumentTree.IMPORT_PREFIX + UUID.randomUUID())
            var backup: Uri? = null
            try {
                check(readSmall(staged).contentEquals(bytes)) { "目印を保存できません" }
                if (existing != null) backup = Documents.renameDocument(resolver, existing,
                    NativeDocumentTree.IMPORT_PREFIX + UUID.randomUUID()) ?: error("目印を保存できません")
                check(Documents.renameDocument(resolver, staged, name) != null) { "目印を保存できません" }
            } catch (error: Exception) {
                backup?.let { saved -> runCatching {
                    check(Documents.renameDocument(resolver, saved, name) != null) { "目印のバックアップを復元できません" }
                }.onFailure(error::addSuppressed) }
                runCatching { Documents.deleteDocument(resolver, staged) }
                throw error
            }
            if (backup != null && !Documents.deleteDocument(resolver, backup))
                android.util.Log.w("TjaTraining", "Marker backup could not be removed")
        } finally { payload.delete() }
    }
    fun publish(payload: File, parent: File, name: String) {
        check(writable()) { "保存先への書き込みを許可してください" }
        val target=child(parent,name)
        require(children(parent).none {displayName(it).equals(name,true)}) { "同名のファイルがあります" }
        if(source==null) {
            val stage=File(parent,".tjapocket-import-${UUID.randomUUID()}")
            try {
                if(payload.isDirectory) check(payload.copyRecursively(stage)) else payload.copyTo(stage)
                check(!target.exists() && stage.renameTo(target))
            } finally { stage.deleteRecursively() }
        } else {
            val parentUri=document(relative(parent))
            require(children(parentUri).keys.none { it.equals(name,true) }) { "同名のファイルがあります" }
            val stage=copyDocument(payload,parentUri,NativeDocumentTree.IMPORT_PREFIX+UUID.randomUUID())
            try { check(Documents.renameDocument(resolver,stage,name)!=null) }
            catch(error: Exception) { runCatching { Documents.deleteDocument(resolver,stage) };throw error }
        }
    }
    fun createFolder(parent: File, name: String) {
        val stage=File(context.cacheDir,"song-folder-${UUID.randomUUID()}").also { check(it.mkdir()) }
        try { publish(stage,parent,name) } finally { stage.deleteRecursively() }
        refresh()
    }
    fun rename(file: File, name: String) {
        requireEditable(listOf(file))
        check(writable()) { "保存先への書き込みを許可してください" }
        require(file.canonicalFile!=root.canonicalFile)
        require(owns(file)){"使用できないパスがあります"}
        val target=child(file.parentFile,name)
        require(!target.exists()) { "同名のファイルがあります" }
        if(source==null) check(file.renameTo(target)) else check(Documents.renameDocument(resolver,document(relative(file)),name)!=null)
        refresh()
    }
    data class Deleted(val backup: File, val paths: List<String>)
    fun delete(files: Set<File>): Deleted {
        requireEditable(files)
        check(writable()) { "保存先への書き込みを許可してください" }
        val directories=files.filter { it.isDirectory }.map { SongFiles.inside(root,it) }
        if(kind=="Songs" && directories.isNotEmpty()) {
            val external=SongFiles.songs(root).filter { song -> directories.none { SongFiles.contains(it,song.chart) } }
            require(external.none { song -> song.references.values.any { asset -> directories.any { SongFiles.contains(it,asset) } } }) {
                "このフォルダの音源を別の曲が使用しています。曲を個別に削除してください"
            }
        }
        val paths=files.map { relative(it) }.also { require(it.none { path -> path.isEmpty() }) }
        val backup=File(NativeContent.root(context),".song-trash/${UUID.randomUUID()}").also { check(it.mkdirs()) }
        // Complete the recoverable copy before removing any original.
        files.zip(paths).forEach { (file,path) ->
            val target=File(backup,path);check(target.parentFile.isDirectory || target.parentFile.mkdirs())
            if(file.isDirectory) check(file.copyRecursively(target)) else file.copyTo(target)
        }
        File(backup,".recovery.json").writeText(org.json.JSONObject().put("source",source?.uri ?: "local").put("kind",kind)
            .put("paths",org.json.JSONArray(paths)).toString())
        val removed=mutableListOf<String>()
        try {
            files.zip(paths).forEach { (file,path) ->
                if(source==null) check(file.deleteRecursively()) else check(Documents.deleteDocument(resolver,document(path)))
                removed+=path
            }
        } catch(error: Exception) {
            removed.forEach { path -> runCatching { restorePath(backup,path) }.onFailure { android.util.Log.e("TjaSongs","Recovery copy retained: $backup",it) } }
            throw error
        }
        refresh()
        return Deleted(backup,paths)
    }
    private fun restorePath(backup: File, path: String) {
        val target=SongFiles.inside(root,File(root,path))
        if(source==null) {
            check(!target.exists());check(target.parentFile.isDirectory || target.parentFile.mkdirs())
            val saved=File(backup,path)
            if(saved.isDirectory) check(saved.copyRecursively(target)) else saved.copyTo(target)
        } else {
            val parent=document(path.substringBeforeLast('/',""),true)
            require(!children(parent).containsKey(path.substringAfterLast('/'))) { "同名のファイルがあります" }
            copyDocument(File(backup,path),parent,path.substringAfterLast('/'))
        }
    }
    fun restore(deleted: Deleted) { deleted.paths.forEach { restorePath(deleted.backup,it) };refresh() }
    fun transfer(selected: List<SongFiles.Song>, destination: File, move: Boolean) =
        transferSongs(listOf(this to selected),this,destination,move)

    companion object {
        fun transferSongs(groups: List<Pair<NativeSongStorage,List<SongFiles.Song>>>, target: NativeSongStorage, destination: File, move: Boolean) {
            require(target.kind=="Songs" && groups.all {it.first.kind=="Songs"})
            val items=groups.flatMap { (owner,songs)->songs.map { owner to it } }
            require(items.isNotEmpty()) { "曲を選択してください" }
            require(!move || groups.all { it.first.writable() }) { "保存先への書き込みを許可してください" }
            val names=items.map { it.second.chart.nameWithoutExtension }
            checkNames(target,destination,names)
            val stage=File(target.context.cacheDir,"song-transfer-${UUID.randomUUID()}").also {check(it.mkdir())}
            try {
                items.zip(names).forEach { (item,name)->SongFiles.packageSong(item.first.root,item.second,File(stage,name)) }
                val removals=if(move)groups.map { (owner,songs)->owner to SongFiles.removable(owner.root,songs) } else emptyList()
                publishBatch(stage,names,target,destination) {
                    removals.forEach { (owner,files)->owner.delete(files) }
                }
            } finally {stage.deleteRecursively();target.refresh();groups.forEach {it.first.refresh()} }
        }
        fun transferFiles(groups: List<Pair<NativeSongStorage,List<File>>>, target: NativeSongStorage, destination: File, move: Boolean) {
            require(groups.all {it.first.kind==target.kind}){"移動先を確認してください"}
            val items=groups.flatMap { (owner,files)->files.map {owner to SongFiles.inside(owner.root,it)} }
            require(items.all {(owner,file)->owner.owns(file)}){"使用できないパスがあります"}
            require(items.isNotEmpty()) { "ファイルを選択してください" }
            require(items.none {(owner,file)->file==owner.root.canonicalFile}) { "移動先を確認してください" }
            require(!move || groups.all {it.first.writable()}) { "保存先への書き込みを許可してください" }
            if(move)groups.forEach {(owner,files)->owner.requireEditable(files)}
            require(items.none { (_,f)->f.isDirectory && SongFiles.contains(f,destination) }) { "移動先を確認してください" }
            val names=items.map {(owner,file)->owner.displayName(file)};checkNames(target,destination,names)
            val stage=File(target.context.cacheDir,"file-transfer-${UUID.randomUUID()}").also {check(it.mkdir())}
            try {
                items.zip(names).forEach { (item,name)->val file=item.second;if(file.isDirectory)check(file.copyRecursively(File(stage,name))) else file.copyTo(File(stage,name)) }
                publishBatch(stage,names,target,destination) {
                    if(move)groups.forEach { (owner,files)->owner.delete(files.toSet()) }
                }
            } finally {stage.deleteRecursively();target.refresh();groups.forEach {it.first.refresh()} }
        }
        fun importStaged(stage:File,names:List<String>,target:NativeSongStorage,destination:File){
            checkNames(target,destination,names)
            try {publishBatch(stage,names,target,destination,{})}finally{target.refresh()}
        }
        private fun checkNames(target: NativeSongStorage,destination: File,names: List<String>) {
            check(target.writable()) { "保存先への書き込みを許可してください" }
            SongFiles.inside(target.root,destination)
            require(names.map {it.lowercase(java.util.Locale.ROOT)}.distinct().size==names.size && names.none {name->target.children(destination).any {target.displayName(it).equals(name,true)}}) { "同名のファイルがあります" }
        }
        private fun publishBatch(stage: File,names: List<String>,target: NativeSongStorage,destination: File,remove: ()->Unit) {
            val destinationPath=target.relative(destination)
            val published=mutableListOf<String>();var deleting=false
            try {
                names.forEach {name->target.publish(File(stage,name),destination,name);published+=name}
                target.refresh()
                names.forEach {name->verifyCopy(File(stage,name),target.child(target.resolve(destinationPath),name))}
                deleting=true;remove()
            } catch(error: Exception) {
                // Preserve verified destination copies if source deletion has already begun.
                if(!deleting)published.asReversed().forEach {runCatching {target.removePublished(target.resolve(destinationPath),it)}}
                throw error
            }
        }
        private fun verifyCopy(source: File,target: File) {
            if(source.isDirectory) {
                check(target.isDirectory)
                source.listFiles().orEmpty().forEach {verifyCopy(it,File(target,it.name))}
            } else {
                check(target.isFile && source.length()==target.length()) { "コピーを確認できませんでした" }
                fun digest(file:File):ByteArray {
                    val hash=java.security.MessageDigest.getInstance("SHA-256")
                    file.inputStream().use {input->val buffer=ByteArray(65536);while(true){val n=input.read(buffer);if(n<0)break;hash.update(buffer,0,n)}}
                    return hash.digest()
                }
                check(digest(source).contentEquals(digest(target))) { "コピーを確認できませんでした" }
            }
        }
    }
    fun saveChart(file:File, original:ByteArray, text:String) {
        require(owns(file) && file.isFile && file.extension.equals("tja",true)){"使用できないパスがあります"}
        check(writable()){ "保存先への書き込みを許可してください" }
        require('\uFFFD' !in text && '\u0000' !in text){"文字コードを確認してください"}
        val edited=text.toByteArray(Charsets.UTF_8)
        require(edited.size<=SongFiles.MAX_CHART_BYTES){"TJAファイルが大きすぎます"}
        val uri=source?.let {document(relative(file))}
        fun current()=if(uri==null)file.readBytes() else resolver.openInputStream(uri)?.use {it.readBytes()} ?: error("ファイルを読み取れません")
        check(current().contentEquals(original)){"ファイルが変更されています。開き直してください"}
        val backup=File(NativeContent.root(context),".song-edits/${UUID.randomUUID()}").also {check(it.mkdirs())}
        File(backup,file.name).writeBytes(original)
        File(backup,".recovery.json").writeText(org.json.JSONObject().put("source",source?.uri ?: "local")
            .put("path",relative(file)).toString())
        if(uri==null){
            val atomic=android.util.AtomicFile(file);val stream=atomic.startWrite()
            try {stream.write(edited);atomic.finishWrite(stream)}catch(error:Exception){atomic.failWrite(stream);throw error}
        }else{
            fun write(bytes:ByteArray){(resolver.openOutputStream(uri,"rwt") ?: error("保存先に書き込めません")).use {it.write(bytes)}}
            try {write(edited);check(current().contentEquals(edited)){"保存内容を確認できませんでした"}}
            catch(error:Exception){runCatching {write(original)}.onFailure {android.util.Log.e("TjaSongs","Chart recovery copy retained: $backup",it)};throw error}
        }
        refresh()
    }
    fun saveGenre(folder: File, genre: SongFiles.Genre) {
        require(kind=="Songs")
        val stage=File(context.cacheDir,"song-genre-${UUID.randomUUID()}").also { check(it.mkdir()) }
        try {
            File(folder,"box.def").takeIf { it.isFile }?.copyTo(File(stage,"box.def"))
            SongFiles.writeGenre(stage,genre)
            val previous=listOf("genre.ini","box.def").map { File(folder,it) }.filter { it.isFile }.toSet()
            val deleted=if(previous.isNotEmpty()) delete(previous) else null
            val published=mutableListOf<String>()
            try { listOf("genre.ini","box.def").forEach { publish(File(stage,it),folder,it);published+=it } }
            catch(error: Exception) {
                published.asReversed().forEach { runCatching { removePublished(folder,it) } }
                deleted?.let { restore(it) };throw error
            }
        } finally { stage.deleteRecursively();refresh() }
    }
}
