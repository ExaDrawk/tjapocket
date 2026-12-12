package com.drawk.tjapocket.native

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract as Documents
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream

/** Bounded, path-checked file operations shared by folder registration and song import. */
internal object NativeDocumentTree {
    const val MAX_DEPTH = 64
    const val MAX_ENTRIES = 50000
    const val MAX_BYTES = 8L * 1024 * 1024 * 1024
    const val IMPORT_PREFIX = ".tjapocket-import-"
    fun safeName(name: String): Boolean = name.isNotBlank() && name !in listOf(".", "..") &&
        name.none { it in "/\\:" || it.code < 32 } && !name.startsWith(".tjapocket")
    class Budget {
        private val buffer by lazy(LazyThreadSafetyMode.NONE) { ByteArray(65536) }
        var bytes = 0L
        var entries = 0
        fun entry(depth: Int) {
            if (depth > MAX_DEPTH || ++entries > MAX_ENTRIES) throw IOException("フォルダ内のファイルが多すぎます")
        }
        fun copy(input: InputStream, output: OutputStream) {
            while (true) {
                val count = input.read(buffer); if (count < 0) break
                bytes += count
                if (bytes > MAX_BYTES) throw IOException("追加するデータが大きすぎます")
                output.write(buffer, 0, count)
            }
        }
    }
    fun name(context: Context, uri: Uri): String = context.contentResolver.query(uri,
        arrayOf(Documents.Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw IOException("ファイル名を読み取れません")
    fun root(uri: Uri): Uri = Documents.buildDocumentUriUsingTree(uri, Documents.getTreeDocumentId(uri))
    fun copyTo(context: Context, tree: Uri, destination: File,budget:Budget=Budget()) {
        val resolver = context.contentResolver
        val visited = hashSetOf<String>()
        fun copy(id: String, folder: File, depth: Int) {
            if (depth > MAX_DEPTH || !visited.add(id)) throw IOException("フォルダ構成を読み取れません")
            resolver.query(Documents.buildChildDocumentsUriUsingTree(tree, id), arrayOf(
                Documents.Document.COLUMN_DOCUMENT_ID, Documents.Document.COLUMN_DISPLAY_NAME,
                Documents.Document.COLUMN_MIME_TYPE), null, null, null)?.use { cursor ->
                while (cursor.moveToNext()) {
                    val childId = cursor.getString(0)
                    val name = cursor.getString(1) ?: throw IOException("ファイル名を読み取れません")
                    // Unpublished imports are owned by the app and must never enter a song scan.
                    if (name.startsWith(IMPORT_PREFIX)) continue
                    budget.entry(depth + 1)
                    if (!safeName(name)) throw IOException("使用できないファイル名があります")
                    val file = File(folder, name)
                    if (file.exists()) throw IOException("同名のファイルがあります")
                    if (cursor.getString(2) == Documents.Document.MIME_TYPE_DIR) {
                        check(file.mkdir()); copy(childId, file, depth + 1)
                    } else {
                        val child = Documents.buildDocumentUriUsingTree(tree, childId)
                        val input = resolver.openInputStream(child) ?: throw IOException("ファイルを読み取れません")
                        input.use { stream -> file.outputStream().use { budget.copy(stream, it) } }
                    }
                }
            } ?: throw IOException("フォルダを読み取れません")
        }
        copy(Documents.getTreeDocumentId(tree), destination, 0)
    }
}
