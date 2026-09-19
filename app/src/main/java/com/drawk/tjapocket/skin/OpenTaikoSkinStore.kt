package com.drawk.tjapocket.skin

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import java.io.FileOutputStream
import java.util.UUID

/** SAF importer for a complete, byte-preserving OpenTaiko skin directory. */
class OpenTaikoSkinStore(private val context: Context) {
    private val baseDirectory: File
        get() = File(context.getExternalFilesDir(null) ?: context.filesDir, "skins")

    private val activeDirectory: File
        get() = File(baseDirectory, "open-taiko")

    fun active(): OpenTaikoSkin? {
        // The bundled skin grows with each build; fill in files the active
        // copy is missing without touching files the user may have edited.
        // Runs before fromDirectory so the new files land in its index.
        if (activeDirectory.exists()) fillMissingBundled()
        OpenTaikoSkin.fromDirectory(activeDirectory)?.let { return it }
        if (activeDirectory.exists()) return null
        if (!seedBundledDefault()) return null
        return OpenTaikoSkin.fromDirectory(activeDirectory)
    }

    /** Materializes the curated, original SimpleStyle assets on first launch. */
    private fun seedBundledDefault(): Boolean {
        val assetRoot = "open-taiko"
        if (context.assets.list(assetRoot).isNullOrEmpty()) return false
        baseDirectory.mkdirs()
        val staging = File(baseDirectory, ".open-taiko-bundled-${UUID.randomUUID()}.tmp")
        if (staging.exists()) staging.deleteRecursively()
        staging.mkdirs()
        return try {
            copyBundledTree(assetRoot, staging)
            require(OpenTaikoSkin.fromDirectory(staging) != null) {
                "同梱OpenTaikoスキンが不正です"
            }
            if (activeDirectory.exists()) {
                staging.deleteRecursively()
                false
            } else {
                require(staging.renameTo(activeDirectory)) { "同梱スキンを配置できません" }
                true
            }
        } catch (_: Throwable) {
            staging.deleteRecursively()
            false
        }
    }

    /** Copies bundled skin files that do not exist in the active directory. */
    private fun fillMissingBundled() {
        if (context.assets.list("open-taiko").isNullOrEmpty()) return
        runCatching { copyBundledTree("open-taiko", activeDirectory, overwrite = false) }
    }

    private fun copyBundledTree(assetPath: String, destination: File, overwrite: Boolean = true) {
        val children = context.assets.list(assetPath).orEmpty()
        if (children.isNotEmpty()) {
            require(destination.mkdirs() || destination.isDirectory) { "同梱スキンのフォルダを作成できません" }
            for (child in children) {
                copyBundledTree("$assetPath/$child", File(destination, child))
            }
            return
        }
        destination.parentFile?.mkdirs()
        context.assets.open(assetPath).use { input ->
            if (!overwrite && destination.exists()) return
            FileOutputStream(destination).use { output -> input.copyTo(output) }
        }
    }

    /**
     * Copies a picked tree into app-owned storage, validates it, and swaps it
     * into place atomically enough for a SAF-backed import. The image bytes are
     * copied as-is; Android decoding happens later in OpenTaikoSkin.
     */
    fun importTree(treeUri: Uri): Result<Unit> = runCatching {
        baseDirectory.mkdirs()
        val staging = File(baseDirectory, ".open-taiko-${UUID.randomUUID()}.tmp")
        if (staging.exists()) staging.deleteRecursively()
        staging.mkdirs()
        try {
            val rootId = DocumentsContract.getTreeDocumentId(treeUri)
            val counters = Counters()
            copyChildren(treeUri, rootId, staging, 0, counters)
            require(counters.files > 0) { "スキンフォルダが空です" }
            require(OpenTaikoSkin.fromDirectory(staging) != null) {
                "SkinConfig.ini と Graphics/5_Game が必要です"
            }
            replaceActive(staging)
        } catch (error: Throwable) {
            staging.deleteRecursively()
            throw error
        }
    }

    private fun copyChildren(treeUri: Uri, parentId: String, destination: File, depth: Int, counters: Counters) {
        require(depth <= MAX_DEPTH) { "スキンの階層が深すぎます" }
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE
        )
        context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
            val idColumn = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
            val nameColumn = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val mimeColumn = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
            val sizeColumn = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
            require(idColumn >= 0 && nameColumn >= 0 && mimeColumn >= 0) { "フォルダを読み取れません" }
            while (cursor.moveToNext()) {
                val id = cursor.getString(idColumn)
                val name = safeSegment(cursor.getString(nameColumn))
                val mime = cursor.getString(mimeColumn) ?: ""
                val target = File(destination, name)
                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                    require(target.mkdirs() || target.isDirectory) { "フォルダを作成できません: $name" }
                    copyChildren(treeUri, id, target, depth + 1, counters)
                } else {
                    require(++counters.files <= MAX_FILES) { "ファイル数が多すぎます" }
                    val declaredSize = if (sizeColumn >= 0 && !cursor.isNull(sizeColumn)) cursor.getLong(sizeColumn) else -1L
                    if (declaredSize > 0) counters.bytes += declaredSize
                    require(counters.bytes <= MAX_BYTES) { "スキンが大きすぎます" }
                    val documentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, id)
                    copyFile(documentUri, target, declaredSize, counters)
                }
            }
        } ?: throw IllegalArgumentException("フォルダを読み取れません")
    }

    private fun copyFile(uri: Uri, target: File, declaredSize: Long, counters: Counters) {
        target.parentFile?.mkdirs()
        context.contentResolver.openInputStream(uri)?.use { input ->
            FileOutputStream(target).use { output ->
                val buffer = ByteArray(64 * 1024)
                var actual = 0L
                while (true) {
                    val read = input.read(buffer)
                    if (read <= 0) break
                    actual += read
                    if (declaredSize <= 0) {
                        counters.bytes += read
                        require(counters.bytes <= MAX_BYTES) { "スキンが大きすぎます" }
                    } else if (actual > declaredSize + 1024L * 1024L) {
                        throw IllegalArgumentException("ファイルサイズが不正です")
                    }
                    output.write(buffer, 0, read)
                }
            }
        } ?: throw IllegalArgumentException("ファイルを読み取れません: ${target.name}")
    }

    private fun replaceActive(staging: File) {
        val backup = File(baseDirectory, ".open-taiko-previous-${UUID.randomUUID()}.tmp")
        val hadActive = activeDirectory.exists()
        if (hadActive) require(activeDirectory.renameTo(backup)) { "現在のスキンを退避できません" }
        try {
            require(staging.renameTo(activeDirectory)) { "新しいスキンを配置できません" }
            if (backup.exists()) backup.deleteRecursively()
        } catch (error: Throwable) {
            activeDirectory.deleteRecursively()
            if (backup.exists()) backup.renameTo(activeDirectory)
            throw error
        }
    }

    private fun safeSegment(raw: String?): String {
        val name = raw?.trim().orEmpty()
        require(name.isNotEmpty() && name != "." && name != "..") { "不正なファイル名です" }
        require(name.length <= 240 && name.none { it == '/' || it == '\\' || it.code < 0x20 }) {
            "不正なファイル名です"
        }
        return name
    }

    private class Counters(var files: Int = 0, var bytes: Long = 0L)

    companion object {
        private const val MAX_FILES = 10_000
        private const val MAX_DEPTH = 32
        private const val MAX_BYTES = 512L * 1024L * 1024L
    }
}
