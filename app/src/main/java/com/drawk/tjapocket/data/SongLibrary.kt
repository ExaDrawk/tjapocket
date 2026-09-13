package com.drawk.tjapocket.data

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import com.drawk.tjapocket.core.CourseId
import com.drawk.tjapocket.core.TjaParser
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.zip.ZipInputStream

/** Difficulty metadata for the song list. */
data class CourseMeta(val index: Int, val label: String, val level: Int, val hasBranch: Boolean) {
    val name: String get() = CourseId(index, label).displayName
}

/** One song in the library. */
data class SongEntry(
    val id: String,
    val title: String,
    val subtitle: String,
    val genre: String?,
    val bpm: Double,
    /** absolute file path of the .tja (copied or referenced local file), or content uri string */
    val tjaLocation: String,
    val isContentUri: Boolean,
    /** directory holding the tja (for resolving WAVE) */
    val dirLocation: String,
    val dirIsContentUri: Boolean,
    val courses: List<CourseMeta>,
    val playCount: Int
)

/**
 * Song library: scans app folders + persisted SAF tree URIs, caches metadata by mtime/size.
 */
class SongLibrary(private val context: Context) {

    private val indexFile = File(context.filesDir, "index.json")
    private val cache = HashMap<String, JSONObject>() // id -> cached meta

    val songs = ArrayList<SongEntry>()

    // ---------- locations ----------

    /** internal copied songs dir */
    fun internalDir(): File = File(context.filesDir, "songs").apply { mkdirs() }

    /** external (adb / SD card route) dir: Android/data/com.drawk.tjapocket/files/songs */
    fun externalDir(): File? = context.getExternalFilesDir(null)?.let { File(it, "songs").apply { mkdirs() } }

    private fun treeUris(): MutableList<Uri> {
        val sp = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)
        val out = mutableListOf<Uri>()
        val raw = sp.getString("refTrees", null) ?: return out
        for (s in raw.split("\n")) if (s.isNotBlank()) try { out.add(Uri.parse(s)) } catch (e: Exception) {}
        return out
    }

    fun addRefTree(uri: Uri) {
        val sp = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)
        val cur = treeUris().map { it.toString() }.toMutableSet()
        cur.add(uri.toString())
        sp.edit().putString("refTrees", cur.joinToString("\n")).apply()
    }

    // ---------- scanning ----------

    fun rescan() {
        cache.clear()
        if (indexFile.exists()) {
            try {
                val arr = JSONArray(indexFile.readText())
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    cache[o.optString("id")] = o
                }
            } catch (e: Exception) {}
        }
        songs.clear()
        scanDir(internalDir())
        externalDir()?.let { scanDir(it) }
        for (uri in treeUris()) scanTree(uri)
        songs.sortBy { it.title }
        persistIndex()
    }

    private fun cached(id: String, sig: String): JSONObject? {
        val o = cache[id] ?: return null
        return if (o.optString("sig") == sig) o else null
    }

    private fun scanDir(dir: File) {
        val tjaFiles = dir.walkTopDown().filter { it.isFile && it.extension.lowercase() == "tja" }.toList()
        for (f in tjaFiles) {
            val id = "f:" + f.absolutePath
            val sig = "${f.lastModified()}_${f.length()}"
            val co = cached(id, sig) ?: parseToMeta(id, sig) {
                TjaParser.parse(TjaParser.decode(f.readBytes()), f.name)
            } ?: continue
            songs.add(entryFromMeta(co, f.absolutePath, false, f.parent ?: "", false))
        }
    }

    private fun scanTree(treeUri: Uri) {
        try {
            val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
            val children = listChildren(treeUri, rootDocId) ?: return
            for (doc in children) {
                val name = doc.first.lastPathSegment ?: ""
                if (doc.second /*mime*/ == DocumentsContract.Document.MIME_TYPE_DIR) {
                    scanTreeFolder(treeUri, doc.first.toString())
                } else if (doc.second?.contains("tja") == true || name.endsWith(".tja") == true) {
                    addTreeSong(treeUri, doc.first, rootDocId)
                }
            }
        } catch (e: Exception) { /* unreadable tree: skip */ }
    }

    /** scan one folder level under the tree for tja files */
    private fun scanTreeFolder(treeUri: Uri, folderDocUriStr: String) {
        try {
            val folderUri = Uri.parse(folderDocUriStr)
            val folderDocId = DocumentsContract.getDocumentId(folderUri)
            val children = listChildren(treeUri, folderDocId) ?: return
            for (doc in children) {
                val name = doc.first.lastPathSegment ?: ""
                if (doc.second == DocumentsContract.Document.MIME_TYPE_DIR) {
                    scanTreeFolder(treeUri, doc.first.toString())
                } else if (name.endsWith(".tja", true)) {
                    addTreeSong(treeUri, doc.first, folderDocId)
                }
            }
        } catch (e: Exception) {}
    }

    private fun listChildren(treeUri: Uri, parentDocId: String): List<Pair<Uri, String?>>? {
        return try {
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
            val out = mutableListOf<Pair<Uri, String?>>()
            context.contentResolver.query(childrenUri, null, null, null, null)?.use { c ->
                while (c.moveToNext()) {
                    val docId = c.getString(c.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID))
                    val mime = c.getString(c.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE))
                    out.add(DocumentsContract.buildDocumentUriUsingTree(treeUri, docId) to mime)
                }
            }
            out
        } catch (e: Exception) { null }
    }

    private fun addTreeSong(treeUri: Uri, docUri: Uri, parentDocId: String) {
        val id = "u:$docUri"
        val sig = try {
            val sizeCol = DocumentsContract.Document.COLUMN_SIZE
            var size = 0L
            context.contentResolver.query(docUri, null, null, null, null)?.use { c ->
                if (c.moveToFirst()) size = c.getLong(c.getColumnIndexOrThrow(sizeCol))
            }
            "tree_${size}"
        } catch (e: Exception) { "tree_0" }
        val co = cached(id, sig) ?: parseToMeta(id, sig) {
            val pfd = context.contentResolver.openFileDescriptor(docUri, "r") ?: return@parseToMeta null
            val text = pfd.use { TjaParser.decode(context.contentResolver.openInputStream(docUri)!!.readBytes()) }
            TjaParser.parse(text, docUri.lastPathSegment ?: "song.tja")
        } ?: return
        songs.add(entryFromMeta(co, docUri.toString(), true, parentDocId, true))
    }

    // ---------- meta parse & persistence ----------

    private fun parseToMeta(id: String, sig: String, parse: () -> Any?): JSONObject? {
        return try {
            val song = parse() as? com.drawk.tjapocket.core.TjaSong ?: return null
            val o = JSONObject()
            o.put("id", id); o.put("sig", sig)
            o.put("title", song.title); o.put("subtitle", song.subtitle)
            o.put("genre", song.genre ?: ""); o.put("bpm", song.bpm)
            val arr = JSONArray()
            for (c in song.courses) {
                val co = JSONObject()
                co.put("index", c.course.index); co.put("label", c.course.label)
                co.put("level", c.level); co.put("branch", c.hasBranch)
                arr.put(co)
            }
            o.put("courses", arr)
            cache[id] = o
            o
        } catch (e: Exception) { null } // a broken song never breaks the library
    }

    private fun entryFromMeta(o: JSONObject, tjaLocation: String, isUri: Boolean, dirLocation: String, dirIsUri: Boolean): SongEntry {
        val courses = ArrayList<CourseMeta>()
        val arr = o.optJSONArray("courses") ?: JSONArray()
        for (i in 0 until arr.length()) {
            val c = arr.getJSONObject(i)
            courses.add(CourseMeta(c.optInt("index"), c.optString("label"), c.optInt("level"), c.optBoolean("branch")))
        }
        return SongEntry(
            id = o.optString("id"),
            title = o.optString("title"), subtitle = o.optString("subtitle"),
            genre = o.optString("genre").ifEmpty { null },
            bpm = o.optDouble("bpm", 120.0),
            tjaLocation = tjaLocation, isContentUri = isUri,
            dirLocation = dirLocation, dirIsContentUri = dirIsUri,
            courses = courses.sortedBy { it.index },
            playCount = 0
        )
    }

    private fun persistIndex() {
        try {
            val arr = JSONArray()
            for (o in cache.values) arr.put(o)
            indexFile.writeText(arr.toString())
        } catch (e: Exception) {}
    }

    // ---------- play support ----------

    /** Full-parse the tja for play. */
    fun loadSong(entry: SongEntry): com.drawk.tjapocket.core.TjaSong? {
        return try {
            if (entry.isContentUri) {
                val uri = Uri.parse(entry.tjaLocation)
                val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return null
                TjaParser.parse(TjaParser.decode(bytes), uri.lastPathSegment ?: "song.tja")
            } else {
                val f = File(entry.tjaLocation)
                TjaParser.parse(TjaParser.decode(f.readBytes()), f.name)
            }
        } catch (e: Exception) { null }
    }

    /** Resolve the audio file for a song. Returns a playable descriptor. */
    fun resolveAudio(song: com.drawk.tjapocket.core.TjaSong, entry: SongEntry): AudioRef? {
        val wave = song.wave ?: return null
        if (entry.isContentUri) {
            // find wave among tree siblings
            return try {
                val treeUri = treeUris().firstOrNull { entry.tjaLocation.startsWith(it.toString()) || true } ?: return null
                val docId = DocumentsContract.getDocumentId(Uri.parse(entry.tjaLocation))
                val parent = docId.substringBeforeLast('/')
                val children = listChildren(Uri.parse(entry.tjaLocation.substringBefore("/document/")), parent) ?: return null
                val target = children.firstOrNull {
                    val name = it.first.lastPathSegment ?: ""
                    name.equals(wave, true) || name.endsWith("/$wave", true) || name.substringAfterLast('/') == wave
                } ?: return null
                AudioRef.UriRef(treeUri, target.first)
            } catch (e: Exception) { null }
        } else {
            val dir = File(entry.tjaLocation).parentFile ?: return null
            var f = File(dir, wave)
            if (!f.exists()) {
                // wave may include subfolder
                f = File(dir, wave.replace('\\', '/'))
            }
            if (!f.exists()) return null
            return AudioRef.PathRef(f.absolutePath)
        }
    }

    sealed class AudioRef {
        class PathRef(val path: String) : AudioRef()
        class UriRef(val treeUri: Uri, val docUri: Uri) : AudioRef()
    }

    // ---------- import ----------

    /** Import a zip from a content uri: extract into internal songs dir. */
    fun importZip(uri: Uri, name: String): Int {
        val dest = File(internalDir(), "zip_${System.currentTimeMillis()}_${name.removeSuffix(".zip")}").apply { mkdirs() }
        var count = 0
        try {
            context.contentResolver.openInputStream(uri)?.use { input ->
                ZipInputStream(input.buffered(1 shl 16)).use { zis ->
                    while (true) {
                        val e = zis.nextEntry ?: break
                        if (e.isDirectory) { zis.closeEntry(); continue }
                        val safe = e.name.replace("..", "_").replace('\\', '/')
                        val outFile = File(dest, safe)
                        if (!outFile.canonicalPath.startsWith(dest.canonicalPath)) { zis.closeEntry(); continue }
                        outFile.parentFile?.mkdirs()
                        outFile.outputStream().use { zis.copyTo(it) }
                        if (safe.endsWith(".tja", true)) count++
                        zis.closeEntry()
                    }
                }
            }
        } catch (e: Exception) {
            if (count == 0) dest.deleteRecursively()
        }
        return count
    }

    /** Copy a single tja document into the internal songs dir. */
    fun importSingleTja(uri: Uri, name: String): Boolean {
        return try {
            val dest = File(internalDir(), "single_${System.currentTimeMillis()}").apply { mkdirs() }
            val out = File(dest, name.ifEmpty { "song.tja" })
            context.contentResolver.openInputStream(uri)?.use { input -> out.outputStream().use { input.copyTo(it) } }
            out.length() > 0
        } catch (e: Exception) { false }
    }

    /** Copy a whole SAF tree folder into internal songs dir. */
    fun importTreeCopy(treeUri: Uri): Int {
        var count = 0
        try {
            val rootId = DocumentsContract.getTreeDocumentId(treeUri)
            val rootDoc = DocumentsContract.buildDocumentUriUsingTree(treeUri, rootId)
            val dest = File(internalDir(), "folder_${System.currentTimeMillis()}").apply { mkdirs() }
            count = copyTreeRecursive(treeUri, rootId, dest)
            if (count == 0) dest.deleteRecursively()
        } catch (e: Exception) {}
        return count
    }

    private fun copyTreeRecursive(treeUri: Uri, folderDocId: String, destDir: File): Int {
        var count = 0
        val children = listChildren(treeUri, folderDocId) ?: return 0
        for ((docUri, mime) in children) {
            if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                val sub = File(destDir, (docUri.lastPathSegment ?: "sub"))
                sub.mkdirs()
                count += copyTreeRecursive(treeUri, DocumentsContract.getDocumentId(docUri), sub)
            } else {
                val name = docUri.lastPathSegment ?: continue
                try {
                    val out = File(destDir, name)
                    context.contentResolver.openInputStream(docUri)?.use { input -> out.outputStream().use { input.copyTo(it) } }
                    if (name.endsWith(".tja", true)) count++
                } catch (e: Exception) {}
            }
        }
        return count
    }

    /** recursively list all folders under tree (for reference mode we scan at rescan). */
    companion object {
        const val MIME_ZIP = "application/zip"
    }
}
