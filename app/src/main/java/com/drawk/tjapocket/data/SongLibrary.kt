package com.drawk.tjapocket.data

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import com.drawk.tjapocket.core.CourseId
import com.drawk.tjapocket.core.TjaParser
import com.drawk.tjapocket.core.TjaSong
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.zip.ZipInputStream

/** Difficulty metadata for the song list. */
data class CourseMeta(val index: Int, val label: String, val level: Int, val hasBranch: Boolean, val side: String = "BOTH") {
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
    /** Owning SAF tree URI; null for copied/local files. */
    val treeUri: String? = null,
    val courses: List<CourseMeta>,
    val playCount: Int,
    val lastPlayedAt: Long = 0L
)

data class SongScanIssue(val fileName: String, val detail: String) {
    companion object {
        fun from(fileName: String, error: Throwable): SongScanIssue {
            val parseError = error as? TjaParser.ParseException
            val detail = when {
                parseError?.message?.startsWith("no playable course found") == true ->
                    "プレイできるコースがありません"
                parseError != null -> "譜面の形式を確認してください"
                else -> "譜面を読み込めません"
            }
            val line = parseError?.lineNo?.takeIf { it > 0 }?.let { "（${it}行目付近）" }.orEmpty()
            return SongScanIssue(fileName, detail + line)
        }
    }
}

/**
 * Song library: scans copied files and persisted SAF tree URIs, caches metadata,
 * and keeps every external path inside its selected directory.
 */
class SongLibrary(private val context: Context) {

    companion object {
        const val MIME_ZIP = "application/zip"
        private const val MAX_TJA_BYTES = 32L * 1024L * 1024L
        private const val MAX_IMPORT_BYTES = 1024L * 1024L * 1024L
        private const val MAX_IMPORT_FILE_BYTES = 512L * 1024L * 1024L
        private const val MAX_ZIP_ENTRIES = 20_000
        private const val MAX_TREE_DEPTH = 32
        private const val MAX_GENRE_INI_BYTES = 64L * 1024L
        private const val MAX_LYRIC_BYTES = 2L * 1024L * 1024L
        private const val META_SCHEMA = 2
    }

    private data class TreeChild(
        val uri: Uri,
        val mime: String?,
        val name: String,
        val size: Long,
        val lastModified: Long
    )

    private class CopyBudget(var bytes: Long = 0L)

    private data class GenreSource(val name: String, val signature: String)

    private val indexFile = File(context.filesDir, "index.json")
    private val cache = HashMap<String, JSONObject>()
    val songs = ArrayList<SongEntry>()
    val scanIssues = ArrayList<SongScanIssue>()

    // ---------- locations ----------

    fun internalDir(): File = File(context.filesDir, "songs").apply { mkdirs() }

    /** External Android/data/com.drawk.tjapocket/files/songs route. */
    fun externalDir(): File? = context.getExternalFilesDir(null)?.let {
        File(it, "songs").apply { mkdirs() }
    }

    private fun treeUris(): MutableList<Uri> {
        val sp = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)
        val raw = sp.getString("refTrees", null) ?: return mutableListOf()
        return raw.split('\n').mapNotNullTo(mutableListOf()) { value ->
            if (value.isBlank()) null else runCatching { Uri.parse(value) }.getOrNull()
        }
    }

    fun addRefTree(uri: Uri) {
        val sp = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)
        val values = treeUris().map { it.toString() }.toMutableSet()
        values.add(uri.toString())
        sp.edit().putString("refTrees", values.joinToString("\n")).apply()
    }

    // ---------- removal ----------

    /**
     * Remove a song from the library. Copied songs lose their copied files; SAF-referenced
     * songs only unregister the reference tree so the user's original files stay untouched.
     */
    fun deleteSong(entry: SongEntry): Boolean {
        return when {
            entry.treeUri != null -> removeRefTree(Uri.parse(entry.treeUri))
            entry.isContentUri -> false
            else -> deleteLocalSong(entry)
        }
    }

    private fun removeRefTree(tree: Uri): Boolean {
        val sp = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)
        val remaining = treeUris().map { it.toString() }.filter { it != tree.toString() }
        sp.edit().putString("refTrees", remaining.joinToString("\n")).apply()
        return true
    }

    private fun deleteLocalSong(entry: SongEntry): Boolean {
        val tja = File(entry.tjaLocation)
        val shared = songs.any { it.id != entry.id && it.dirLocation == entry.dirLocation }
        cache.remove(entry.id)
        if (shared) return !tja.exists() || tja.delete()
        val dir = tja.parentFile
        if (dir != null && isManagedDir(dir)) return dir.deleteRecursively()
        return !tja.exists() || tja.delete()
    }

    private fun isManagedDir(dir: File): Boolean {
        val candidate = runCatching { dir.canonicalFile }.getOrNull() ?: return false
        fun isChildOf(root: File): Boolean {
            val rootPath = runCatching { root.canonicalPath }.getOrNull() ?: return false
            val candidatePath = candidate.path
            return candidatePath != rootPath && candidatePath.startsWith(rootPath + File.separator)
        }
        return isChildOf(internalDir()) || externalDir()?.let(::isChildOf) == true
    }

    // ---------- scanning ----------

    fun rescan() {
        cache.clear()
        if (indexFile.isFile) {
            runCatching {
                val arr = JSONArray(indexFile.readText())
                for (i in 0 until arr.length()) {
                    val item = arr.optJSONObject(i) ?: continue
                    val id = item.optString("id")
                    if (id.isNotEmpty() && item.optInt("schema", 0) == META_SCHEMA) cache[id] = item
                }
            }
        }
        songs.clear()
        scanIssues.clear()
        scanDir(internalDir())
        val external = externalDir()
        external?.let(::scanDir)
        for (uri in treeUris()) scanTree(uri)
        songs.sortWith(compareBy<SongEntry> { it.title.lowercase() }.thenBy { it.id })
        persistIndex()
    }

    private fun cached(id: String, signature: String): JSONObject? =
        cache[id]?.takeIf { it.optString("sig") == signature }

    private fun scanDir(dir: File) {
        if (!dir.isDirectory) return
        dir.walkTopDown()
            .filter { it.isFile && it.extension.equals("tja", true) && it.length() <= MAX_TJA_BYTES }
            .forEach { file ->
                val id = "f:" + file.absolutePath
                val genre = genreSource(file.parentFile ?: dir, dir)
                val signature = "${file.lastModified()}_${file.length()}_${genre?.signature ?: "-"}"
                val meta = cached(id, signature) ?: parseToMeta(file.name, id, signature, genre?.name) {
                    readFileBytes(file, MAX_TJA_BYTES)?.let { bytes ->
                        TjaParser.parse(TjaParser.decode(bytes), file.name)
                    }
                } ?: return@forEach
                songs.add(entryFromMeta(meta, file.absolutePath, false, file.parent ?: "", false, null))
            }
    }

    private fun scanTree(treeUri: Uri) {
        runCatching {
            scanTreeFolder(treeUri, DocumentsContract.getTreeDocumentId(treeUri), 0, null)
        }
    }

    private fun scanTreeFolder(
        treeUri: Uri,
        folderDocId: String,
        depth: Int,
        inheritedGenre: GenreSource?
    ) {
        if (depth > MAX_TREE_DEPTH) return
        val children = listChildren(treeUri, folderDocId) ?: return
        val folderGenre = children
            .firstOrNull { it.name.equals("genre.ini", true) }
            ?.let(::readGenreSource)
            ?: inheritedGenre
        for (child in children) {
            if (child.mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                scanTreeFolder(treeUri, DocumentsContract.getDocumentId(child.uri), depth + 1, folderGenre)
            } else if (child.name.endsWith(".tja", true)) {
                addTreeSong(treeUri, child, folderDocId, folderGenre)
            }
        }
    }

    private fun listChildren(treeUri: Uri, parentDocId: String): List<TreeChild>? = try {
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val out = ArrayList<TreeChild>()
        context.contentResolver.query(childrenUri, null, null, null, null)?.use { cursor ->
            val idCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
            val mimeCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
            val nameCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val sizeCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
            val modifiedCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_LAST_MODIFIED)
            if (idCol < 0 || mimeCol < 0) return@use
            while (cursor.moveToNext()) {
                val docId = cursor.getString(idCol)
                val uri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                val name = if (nameCol >= 0 && !cursor.isNull(nameCol)) cursor.getString(nameCol)
                else docId.substringAfterLast('/')
                val size = if (sizeCol >= 0 && !cursor.isNull(sizeCol)) cursor.getLong(sizeCol) else -1L
                val modified = if (modifiedCol >= 0 && !cursor.isNull(modifiedCol)) cursor.getLong(modifiedCol) else 0L
                out.add(TreeChild(uri, cursor.getString(mimeCol), name, size, modified))
            }
        }
        out
    } catch (e: Exception) {
        null
    }

    private fun addTreeSong(
        treeUri: Uri,
        child: TreeChild,
        parentDocId: String,
        genre: GenreSource?
    ) {
        val id = "u:${child.uri}"
        val signature = "tree_${child.size}_${child.lastModified}_${genre?.signature ?: "-"}"
        val meta = cached(id, signature) ?: parseToMeta(child.name, id, signature, genre?.name) {
            readUriBytes(child.uri, MAX_TJA_BYTES)?.let { bytes ->
                TjaParser.parse(TjaParser.decode(bytes), child.name)
            }
        } ?: return
        songs.add(entryFromMeta(
            meta,
            child.uri.toString(),
            true,
            parentDocId,
            true,
            treeUri.toString()
        ))
    }

    // ---------- meta parse & persistence ----------

    private fun parseToMeta(
        sourceName: String,
        id: String,
        signature: String,
        genreOverride: String? = null,
        parse: () -> TjaSong?
    ): JSONObject? {
        val song = try {
            parse()
        } catch (error: Exception) {
            scanIssues += SongScanIssue.from(sourceName, error)
            return null
        } ?: run {
            scanIssues += SongScanIssue(sourceName, "譜面を読み込めません")
            return null
        }
        val meta = JSONObject()
            .put("schema", META_SCHEMA)
            .put("id", id)
            .put("sig", signature)
            .put("title", song.title)
            .put("subtitle", song.subtitle)
            .put("genre", genreOverride?.takeIf { it.isNotBlank() } ?: song.genre ?: "")
            .put("bpm", song.bpm)
        val courses = JSONArray()
        for (course in song.courses) {
            courses.put(JSONObject()
                .put("index", course.course.index)
                .put("label", course.course.label)
                .put("level", course.level)
                .put("branch", course.hasBranch)
                .put("side", course.side.name))
        }
        meta.put("courses", courses)
        cache[id] = meta
        return meta
    }

    private fun genreSource(directory: File, root: File): GenreSource? {
        var current = runCatching { directory.canonicalFile }.getOrNull() ?: return null
        val rootPath = runCatching { root.canonicalFile.path }.getOrNull() ?: return null
        while (true) {
            val ini = File(current, "genre.ini")
            readFileBytes(ini, MAX_GENRE_INI_BYTES)?.let { bytes ->
                GenreIni.name(TjaParser.decode(bytes))?.let { name ->
                    return GenreSource(name, "file_${ini.lastModified()}_${ini.length()}")
                }
            }
            if (current.path == rootPath) return null
            val parent = current.parentFile ?: return null
            if (!parent.path.startsWith(rootPath + File.separator)) return null
            current = parent
        }
    }

    private fun readGenreSource(child: TreeChild): GenreSource? {
        if (!child.name.equals("genre.ini", true)) return null
        val name = readUriBytes(child.uri, MAX_GENRE_INI_BYTES)
            ?.let { GenreIni.name(TjaParser.decode(it)) }
            ?: return null
        return GenreSource(name, "tree_${child.size}_${child.lastModified}")
    }

    private fun entryFromMeta(
        meta: JSONObject,
        tjaLocation: String,
        isUri: Boolean,
        dirLocation: String,
        dirIsUri: Boolean,
        treeUri: String?
    ): SongEntry {
        val courses = ArrayList<CourseMeta>()
        val arr = meta.optJSONArray("courses") ?: JSONArray()
        for (i in 0 until arr.length()) {
            val item = arr.optJSONObject(i) ?: continue
            courses.add(CourseMeta(
                item.optInt("index"), item.optString("label"),
                item.optInt("level"), item.optBoolean("branch"),
                item.optString("side", "BOTH")
            ))
        }
        return SongEntry(
            id = meta.optString("id"),
            title = meta.optString("title"),
            subtitle = meta.optString("subtitle"),
            genre = meta.optString("genre").ifEmpty { null },
            bpm = meta.optDouble("bpm", 120.0),
            tjaLocation = tjaLocation,
            isContentUri = isUri,
            dirLocation = dirLocation,
            dirIsContentUri = dirIsUri,
            treeUri = treeUri,
            courses = courses.sortedBy { it.index },
            playCount = meta.optInt("playCount", 0).coerceAtLeast(0),
            lastPlayedAt = meta.optLong("lastPlayedAt", 0L).coerceAtLeast(0L)
        )
    }

    private fun persistIndex() {
        runCatching {
            val arr = JSONArray()
            cache.values.sortedBy { it.optString("id") }.forEach(arr::put)
            indexFile.writeText(arr.toString())
        }
    }

    /** Persist one successful play without changing the imported source file. */
    fun recordPlay(entry: SongEntry, playedAt: Long = System.currentTimeMillis()): SongEntry? {
        val meta = cache[entry.id] ?: return null
        val updated = meta
            .put("schema", META_SCHEMA)
            .put("playCount", meta.optInt("playCount", 0).coerceAtLeast(0) + 1)
            .put("lastPlayedAt", playedAt.coerceAtLeast(0L))
        cache[entry.id] = updated
        persistIndex()
        val updatedEntry = entryFromMeta(
            updated,
            entry.tjaLocation,
            entry.isContentUri,
            entry.dirLocation,
            entry.dirIsContentUri,
            entry.treeUri
        )
        val index = songs.indexOfFirst { it.id == entry.id }
        if (index >= 0) songs[index] = updatedEntry
        return updatedEntry
    }

    // ---------- play support ----------

    fun loadSong(entry: SongEntry): TjaSong? = runCatching {
        val bytes = if (entry.isContentUri) {
            readUriBytes(Uri.parse(entry.tjaLocation), MAX_TJA_BYTES)
        } else {
            readFileBytes(File(entry.tjaLocation), MAX_TJA_BYTES)
        } ?: return@runCatching null
        val text = TjaParser.decode(bytes)
        val externalLyrics = TjaParser.lyricFileReferences(text).mapNotNull { reference ->
            val lyricBytes = if (entry.isContentUri) {
                resolveTreeRelative(entry, reference)?.let { readUriBytes(it.uri, MAX_LYRIC_BYTES) }
            } else {
                File(entry.tjaLocation).parentFile
                    ?.let { resolveLocalRelative(it, reference) }
                    ?.let { readFileBytes(it, MAX_LYRIC_BYTES) }
            }
            lyricBytes?.let { reference to TjaParser.decode(it) }
        }.toMap()
        TjaParser.parse(
            text,
            entry.tjaLocation.substringAfterLast('/'),
            externalLyricTexts = externalLyrics
        )
    }.getOrNull()

    private fun relativeParts(raw: String): List<String>? {
        val normalized = raw.trim().trim('"', '\'').replace('\\', '/')
        if (normalized.isEmpty() || normalized.startsWith('/') || Regex("^[A-Za-z]:").containsMatchIn(normalized)) {
            return null
        }
        val parts = normalized.split('/').filter { it.isNotEmpty() && it != "." }
        if (parts.isEmpty() || parts.any { it == ".." || it.contains('\u0000') || it.contains(':') }) return null
        return parts
    }

    private fun resolveLocalRelative(baseDirectory: File, relative: String): File? {
        val parts = relativeParts(relative) ?: return null
        val base = runCatching { baseDirectory.canonicalFile }.getOrNull() ?: return null
        val candidate = runCatching { parts.fold(base) { parent, part -> File(parent, part) }.canonicalFile }.getOrNull()
            ?: return null
        val prefix = base.path + File.separator
        return candidate.takeIf { it.path != base.path && it.path.startsWith(prefix) }
    }

    private fun resolveTreeRelative(entry: SongEntry, relative: String): TreeChild? {
        val tree = entry.treeUri?.let { runCatching { Uri.parse(it) }.getOrNull() } ?: return null
        val tjaUri = Uri.parse(entry.tjaLocation)
        val tjaId = runCatching { DocumentsContract.getDocumentId(tjaUri) }.getOrNull() ?: return null
        val fallbackRoot = runCatching { DocumentsContract.getTreeDocumentId(tree) }.getOrNull() ?: return null
        val parentId = tjaId.substringBeforeLast('/', fallbackRoot)
        val parts = relativeParts(relative) ?: return null
        var current = parentId
        var target: TreeChild? = null
        for ((index, part) in parts.withIndex()) {
            target = listChildren(tree, current)?.firstOrNull { it.name.equals(part, true) } ?: return null
            if (index != parts.lastIndex) {
                if (target.mime != DocumentsContract.Document.MIME_TYPE_DIR) return null
                current = DocumentsContract.getDocumentId(target.uri)
            }
        }
        return target
    }

    /** Resolve WAVE relative to the TJA's actual directory. */
    fun resolveAudio(song: TjaSong, entry: SongEntry): AudioRef? {
        val wave = song.wave?.trim()?.trim('"', '\'')?.takeIf { it.isNotEmpty() } ?: return null
        if (!entry.isContentUri) {
            val base = File(entry.tjaLocation).parentFile ?: return null
            return resolveLocalRelative(base, wave)
                ?.takeIf { it.isFile && it.canRead() }
                ?.let { AudioRef.PathRef(it.absolutePath) }
        }

        val tree = entry.treeUri?.let { runCatching { Uri.parse(it) }.getOrNull() } ?: return null
        return resolveTreeRelative(entry, wave)?.let { AudioRef.UriRef(tree, it.uri) }
    }

    sealed class AudioRef {
        class PathRef(val path: String) : AudioRef()
        class UriRef(val treeUri: Uri, val docUri: Uri) : AudioRef()
    }

    /** A file selected together with a TJA for a flat, self-contained import. */
    data class ImportFile(val uri: Uri, val name: String)

    // ---------- import ----------

    fun importZip(uri: Uri, name: String): Int {
        val stamp = System.currentTimeMillis()
        val baseName = "zip_${stamp}_${safeFileName(name.removeSuffix(".zip"))}"
        val staging = File(internalDir(), ".$baseName.tmp")
        val destination = File(internalDir(), baseName)
        val budget = CopyBudget()
        var count = 0
        var entries = 0
        try {
            staging.mkdirs()
            val input = context.contentResolver.openInputStream(uri) ?: throw IOException("cannot open zip")
            input.use { raw ->
                ZipInputStream(raw.buffered(1 shl 16)).use { zip ->
                    while (true) {
                        val entry = zip.nextEntry ?: break
                        if (++entries > MAX_ZIP_ENTRIES) throw IOException("too many zip entries")
                        val relative = safeRelativePath(entry.name)
                        if (relative == null) {
                            zip.closeEntry()
                            continue
                        }
                        if (entry.isDirectory) {
                            File(staging, relative).mkdirs()
                            zip.closeEntry()
                            continue
                        }
                        val output = File(staging, relative).canonicalFile
                        val root = staging.canonicalFile
                        if (output.path != root.path && !output.path.startsWith(root.path + File.separator)) {
                            zip.closeEntry()
                            continue
                        }
                        if (entry.size > MAX_IMPORT_FILE_BYTES) throw IOException("zip entry too large")
                        output.parentFile?.mkdirs()
                        output.outputStream().use { out ->
                            if (!copyLimited(zip, out, budget, MAX_IMPORT_FILE_BYTES)) {
                                throw IOException("zip exceeds import limit")
                            }
                        }
                        if (relative.endsWith(".tja", true)) count++
                        zip.closeEntry()
                    }
                }
            }
            if (count == 0 || !staging.renameTo(destination)) {
                staging.deleteRecursively()
                return 0
            }
            return count
        } catch (e: Exception) {
            staging.deleteRecursively()
            destination.deleteRecursively()
            return 0
        }
    }

    fun importSingleTja(uri: Uri, name: String): Boolean {
        val baseName = "single_${System.currentTimeMillis()}"
        val staging = File(internalDir(), ".$baseName.tmp")
        val destination = File(internalDir(), baseName)
        return try {
            staging.mkdirs()
            val output = File(staging, safeFileName(name).ifEmpty { "song.tja" })
            val input = context.contentResolver.openInputStream(uri) ?: throw IOException("cannot open tja")
            input.use { raw -> output.outputStream().use { out ->
                if (!copyLimited(raw, out, CopyBudget(), MAX_TJA_BYTES)) throw IOException("file too large")
            } }
            output.length() > 0L && staging.renameTo(destination)
        } catch (e: Exception) {
            staging.deleteRecursively()
            destination.deleteRecursively()
            false
        }
    }

    /**
     * Copy one or more selected TJA/audio files into one managed song folder.
     * The caller supplies display names because ACTION_OPEN_DOCUMENT URIs do not
     * expose a portable filesystem parent.  Duplicate names are rejected instead
     * of silently changing a TJA's WAVE reference.
     */
    fun importSelectedFiles(files: List<ImportFile>): Int {
        val candidates = files.mapNotNull { file ->
            val name = safeFileName(file.name)
            if (name.isEmpty() || !(name.endsWith(".tja", true) || isAudioName(name))) null
            else file.copy(name = name)
        }
        if (candidates.none { it.name.endsWith(".tja", true) }) return 0
        val names = HashSet<String>()
        if (!candidates.all { names.add(it.name.lowercase()) }) return 0

        val stamp = System.currentTimeMillis()
        val baseName = "selected_${stamp}"
        val staging = File(internalDir(), ".$baseName.tmp")
        val destination = File(internalDir(), baseName)
        val budget = CopyBudget()
        var count = 0
        return try {
            staging.mkdirs()
            for (file in candidates) {
                val output = File(staging, file.name).canonicalFile
                val root = staging.canonicalFile
                if (output.path != root.path && !output.path.startsWith(root.path + File.separator)) {
                    throw IOException("invalid import name")
                }
                val input = context.contentResolver.openInputStream(file.uri)
                    ?: throw IOException("cannot open selected file")
                input.use { raw ->
                    output.outputStream().use { out ->
                        if (!copyLimited(raw, out, budget, MAX_IMPORT_FILE_BYTES)) {
                            throw IOException("selected files exceed import limit")
                        }
                    }
                }
                if (file.name.endsWith(".tja", true)) {
                    if (output.length() == 0L || output.length() > MAX_TJA_BYTES) throw IOException("invalid tja")
                    count++
                }
            }
            if (count == 0 || !staging.renameTo(destination)) {
                staging.deleteRecursively()
                0
            } else count
        } catch (e: Exception) {
            staging.deleteRecursively()
            destination.deleteRecursively()
            0
        }
    }

    fun importTreeCopy(treeUri: Uri): Int {
        val baseName = "folder_${System.currentTimeMillis()}"
        val staging = File(internalDir(), ".$baseName.tmp")
        val destination = File(internalDir(), baseName)
        return try {
            staging.mkdirs()
            val budget = CopyBudget()
            val count = copyTreeRecursive(
                treeUri,
                DocumentsContract.getTreeDocumentId(treeUri),
                staging,
                0,
                budget
            )
            if (count == 0 || !staging.renameTo(destination)) {
                staging.deleteRecursively()
                0
            } else count
        } catch (e: Exception) {
            staging.deleteRecursively()
            destination.deleteRecursively()
            0
        }
    }

    private fun copyTreeRecursive(
        treeUri: Uri,
        folderDocId: String,
        destination: File,
        depth: Int,
        budget: CopyBudget
    ): Int {
        if (depth > MAX_TREE_DEPTH) return 0
        val root = destination.canonicalFile
        var count = 0
        for (child in listChildren(treeUri, folderDocId).orEmpty()) {
            val safeName = safeFileName(child.name)
            if (safeName.isEmpty()) continue
            val output = File(destination, safeName).canonicalFile
            if (output.path != root.path && !output.path.startsWith(root.path + File.separator)) continue
            if (child.mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                output.mkdirs()
                count += copyTreeRecursive(
                    treeUri, DocumentsContract.getDocumentId(child.uri), output, depth + 1, budget
                )
            } else {
                try {
                    output.parentFile?.mkdirs()
                    val input = context.contentResolver.openInputStream(child.uri) ?: continue
                    input.use { raw -> output.outputStream().use { out ->
                        if (!copyLimited(raw, out, budget, MAX_IMPORT_FILE_BYTES)) throw IOException("tree exceeds limit")
                    } }
                    if (safeName.endsWith(".tja", true)) count++
                } catch (e: Exception) {
                    output.delete()
                }
            }
        }
        return count
    }

    // ---------- bounded input and path helpers ----------

    private fun readFileBytes(file: File, maxBytes: Long): ByteArray? =
        if (!file.isFile || file.length() > maxBytes) null
        else runCatching { file.inputStream().use { readLimited(it, maxBytes) } }.getOrNull()

    private fun readUriBytes(uri: Uri, maxBytes: Long): ByteArray? =
        runCatching { context.contentResolver.openInputStream(uri)?.use { readLimited(it, maxBytes) } }.getOrNull()

    private fun readLimited(input: InputStream, maxBytes: Long): ByteArray? {
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(1 shl 16)
        var total = 0L
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > maxBytes) return null
            out.write(buffer, 0, read)
        }
        return out.toByteArray()
    }

    private fun copyLimited(input: InputStream, output: java.io.OutputStream, budget: CopyBudget, maxFileBytes: Long): Boolean {
        val buffer = ByteArray(1 shl 16)
        var fileBytes = 0L
        while (true) {
            val read = input.read(buffer)
            if (read < 0) return true
            fileBytes += read
            budget.bytes += read
            if (fileBytes > maxFileBytes || budget.bytes > MAX_IMPORT_BYTES) return false
            output.write(buffer, 0, read)
        }
    }

    private fun safeRelativePath(raw: String): String? {
        val normalized = raw.replace('\\', '/')
        if (normalized.startsWith('/') || Regex("^[A-Za-z]:").containsMatchIn(normalized)) return null
        val parts = normalized.split('/').filter { it.isNotEmpty() && it != "." }
        if (parts.isEmpty() || parts.any { it == ".." || it.contains('\u0000') || it.contains(':') }) return null
        return parts.joinToString("/") { safeFileName(it) }.takeIf { it.isNotEmpty() }
    }

    private fun safeFileName(raw: String): String = raw
        .substringAfterLast('/')
        .substringAfterLast('\\')
        .replace(Regex("[<>:\"/\\\\|?*]"), "_")
        .trim()
        .trim('.')
        .take(180)

    private fun isAudioName(name: String): Boolean =
        name.endsWith(".ogg", true) || name.endsWith(".mp3", true) ||
            name.endsWith(".wav", true) || name.endsWith(".flac", true) ||
            name.endsWith(".m4a", true) || name.endsWith(".aac", true)

}
