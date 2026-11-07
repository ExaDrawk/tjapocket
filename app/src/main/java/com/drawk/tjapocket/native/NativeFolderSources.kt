package com.drawk.tjapocket.native

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract as Documents
import android.util.AtomicFile
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.UUID

/** SAF folders are mirrored for the native engine; only explicit management actions change originals. */
internal object NativeFolderSources {
    val kinds = linkedMapOf("Songs" to "曲", "System" to "スキン", "Characters" to "キャラクター",
        "PuchiChara" to "プチキャラ", "HitSounds" to "音色", "Fonts" to "フォント")
    private const val PREFIX = "_tjapocket_source_"
    private var refreshedInProcess = false
    data class Source(val id: String, val kind: String, val uri: String, val name: String)
    private fun registry(root: File) = File(root, ".tjapocket-folders.json")
    private fun read(root: File): JSONObject = registry(root).let { if (it.isFile) JSONObject(it.readText()) else JSONObject() }
    private fun save(root: File, value: JSONObject) {
        val file = AtomicFile(registry(root))
        val stream = file.startWrite()
        try { stream.write(value.toString().toByteArray(Charsets.UTF_8)); file.finishWrite(stream) }
        catch (e: Exception) { file.failWrite(stream); throw e }
        updatePolicies(root)
    }
    fun directory(root: File, kind: String): File {
        require(kind in kinds)
        return File(root, if (kind in listOf("Songs", "System")) kind else "Global/$kind")
    }
    fun sources(root: File, kind: String): List<Source> {
        val array = read(root).optJSONArray("sources") ?: JSONArray()
        return (0 until array.length()).map { array.getJSONObject(it) }.filter { it.getString("kind") == kind }
            .map {
                val id = it.getString("id")
                require(UUID.fromString(id).toString() == id) { "Invalid folder registration" }
                val uri = it.getString("uri")
                require(Uri.parse(uri).scheme == "content") { "Invalid folder URI" }
                Source(id, kind, uri, it.getString("name"))
            }
    }
    fun defaultEnabled(root: File, kind: String) = read(root).optJSONObject("defaults")?.optBoolean(kind, true) ?: true
    fun setDefault(root: File, kind: String, enabled: Boolean) {
        val json = read(root)
        val defaults = json.optJSONObject("defaults") ?: JSONObject()
        defaults.put(kind, enabled); json.put("defaults", defaults); save(root, json)
    }
    private fun prefix(id: String) = "$PREFIX${id}__"
    fun belongsTo(source:Source,name:String)=name.startsWith(prefix(source.id))
    fun cacheName(source:Source,name:String)=prefix(source.id)+name
    private fun layoutFile(root:File,source:Source)=File(root,".folder-layouts/${source.id}")
    fun wrapped(root:File,source:Source)=source.kind=="Songs" || layoutFile(root,source).takeIf {it.isFile}?.readText()=="wrapped"
    fun fileDirectory(root:File,source:Source):File = if(wrapped(root,source)) directory(root,source.kind).listFiles().orEmpty()
        .single {it.isDirectory && belongsTo(source,it.name)} else directory(root,source.kind)
    fun directTree(kind:String,folder:File)=kind=="Songs" || when(kind){
        "System"->File(folder,"SkinConfig.ini").isFile
        "Characters"->File(folder,"CharaConfig.txt").isFile || File(folder,"Metadata.json").isFile || File(folder,"Normal/0.png").isFile
        "PuchiChara"->File(folder,"PuchiConfig.txt").isFile || File(folder,"Metadata.json").isFile || File(folder,"Chara.png").isFile
        "HitSounds"->File(folder,"HitSounds.json").isFile || File(folder,"dong.wav").isFile
        else->false
    }
    fun isMirror(name: String) = name.startsWith(PREFIX)
    fun songDirectory(root: File, source: Source): File = directory(root,"Songs").listFiles().orEmpty()
        .single { it.isDirectory && it.name.startsWith(prefix(source.id)) }
    fun enabled(parent: File, name: String): Boolean {
        val policy = File(parent, ".tjapocket-folders").takeIf { it.isFile }?.readLines() ?: return true
        return if (name.startsWith(PREFIX)) policy.any { it.startsWith("+") && name.startsWith(it.drop(1)) }
        else "default=1" in policy
    }
    fun children(parent: File) = parent.listFiles().orEmpty().filter { enabled(parent, it.name) }
    fun displayName(file: File) = if (file.name.startsWith(PREFIX)) file.name.substringAfter("__") else file.name
    fun updatePolicies(root: File) {
        for (kind in kinds.keys) {
            val parent = directory(root, kind)
            check(parent.isDirectory || parent.mkdirs())
            val policy = "default=${if (defaultEnabled(root, kind)) 1 else 0}\n" +
                sources(root, kind).joinToString("") { "+${prefix(it.id)}\n" }
            val atomic = AtomicFile(File(parent, ".tjapocket-folders"))
            val stream = atomic.startWrite()
            try { stream.write(policy.toByteArray()); atomic.finishWrite(stream) }
            catch (e: Exception) { atomic.failWrite(stream); throw e }
        }
    }
    fun add(context: Context, kind: String, uri: Uri) {
        require(kind in kinds)
        val root = NativeContent.root(context)
        if (sources(root, kind).any { it.uri == uri.toString() }) throw IOException("このフォルダは登録済みです")
        context.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try { context.contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
        catch (_: SecurityException) { /* Read-only trees can still be registered for playback. */ }
        val document = Documents.buildDocumentUriUsingTree(uri, Documents.getTreeDocumentId(uri))
        val name = context.contentResolver.query(document, arrayOf(Documents.Document.COLUMN_DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: throw IOException("フォルダを読み取れません")
        val source = Source(UUID.randomUUID().toString(), kind, uri.toString(), name)
        sync(context, root, source)
        val json = read(root)
        val array = json.optJSONArray("sources") ?: JSONArray()
        array.put(JSONObject().put("id", source.id).put("kind", kind).put("uri", source.uri).put("name", name))
        json.put("sources", array); save(root, json)
    }
    fun remove(context: Context, source: Source) {
        val root = NativeContent.root(context)
        val json = read(root)
        val array = json.optJSONArray("sources") ?: JSONArray()
        json.put("sources", JSONArray((0 until array.length()).map { array.getJSONObject(it) }.filter { it.getString("id") != source.id }))
        save(root, json)
        if (kinds.keys.flatMap { sources(root, it) }.none { it.uri == source.uri }) {
            try { context.contentResolver.releasePersistableUriPermission(Uri.parse(source.uri), Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }
            catch (_: SecurityException) { /* A revoked grant is already released. */ }
        }
    }
    fun refresh(context: Context, source: Source) = sync(context, NativeContent.root(context), source)
    fun refreshedAt(context: Context, source: Source): Long = context.getSharedPreferences("folder-sync",Context.MODE_PRIVATE).getLong(source.id,0)
    @Synchronized fun refreshAll(context: Context): List<String> {
        if (refreshedInProcess) return emptyList()
        val root = NativeContent.root(context)
        val failures = kinds.keys.flatMap { sources(root, it) }.mapNotNull { source ->
            runCatching { sync(context, root, source) }.exceptionOrNull()?.let {
                android.util.Log.e("TjaFolders", "Cannot refresh ${source.name}", it)
                source.name
            }
        }
        refreshedInProcess = true
        return failures
    }

    @Synchronized private fun sync(context: Context, root: File, source: Source) {
        val uri = Uri.parse(source.uri)
        val stage = File(root, ".folder-cache/${source.id}-${UUID.randomUUID()}")
        check(stage.mkdirs())
        val parent = directory(root, source.kind)
        val backup = File(stage, ".previous")
        val installed = mutableListOf<File>()
        val previous = mutableListOf<Pair<File, File>>()
        var safeToClean = false
        try {
            NativeDocumentTree.copyTo(context, uri, stage)
            val direct = directTree(source.kind,stage)
            val payload = if (direct) {
                val wrap = File(stage.parentFile, stage.name + "-payload")
                check(stage.renameTo(wrap)); check(stage.mkdir())
                val safeName = source.name.map { if (it in "/\\=:" || it.code < 32) '_' else it }.joinToString("")
                    .takeIf { it.isNotBlank() && it !in listOf(".", "..") } ?: "Folder"
                val item = File(stage, safeName); check(wrap.renameTo(item))
                // Preserve explicit box.def only; a storage source is not a song-select folder.
                listOf(item)
            } else stage.listFiles().orEmpty().toList()
            check(backup.mkdir())
            for (old in parent.listFiles().orEmpty().filter { it.name.startsWith(prefix(source.id)) }) {
                val saved = File(backup, old.name); check(old.renameTo(saved)); previous += saved to old
            }
            for (item in payload) {
                val target = File(parent, prefix(source.id) + item.name)
                check(!target.exists() && item.renameTo(target)); installed += target
            }
            val layout=AtomicFile(layoutFile(root,source).also {check(it.parentFile.isDirectory || it.parentFile.mkdirs())})
            val stream=layout.startWrite()
            try {stream.write((if(direct)"wrapped" else "flat").toByteArray());layout.finishWrite(stream)}
            catch(error:Exception){layout.failWrite(stream);throw error}
            safeToClean = true
            context.getSharedPreferences("folder-sync",Context.MODE_PRIVATE).edit().putLong(source.id,System.currentTimeMillis()).apply()
        } catch (e: Exception) {
            installed.forEach { check(it.deleteRecursively()) }
            previous.forEach { (saved, old) -> check(saved.renameTo(old)) }
            safeToClean = true
            throw e
        } finally {
            // Only this transaction's generated cache is removed; never the SAF source.
            check(stage.canonicalFile.parentFile == File(root, ".folder-cache").canonicalFile)
            if (safeToClean) stage.deleteRecursively()
        }
    }
}
