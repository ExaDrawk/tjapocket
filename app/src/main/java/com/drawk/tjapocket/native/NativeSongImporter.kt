package com.drawk.tjapocket.native

import android.content.Context
import android.net.Uri
import java.io.File
import java.io.IOException
import java.nio.charset.Charset
import java.util.UUID
import java.util.zip.ZipFile

internal object NativeSongImporter {
    data class Target(val source: NativeFolderSources.Source?, val label: String)
    class ImportError(message: String) : IOException(message)
    data class Item(val payload: File, val name: String, val songs: Int, val missing: List<String>, val duplicateCharts: List<String>)
    data class Batch(val directory: File, val target: Target, val items: List<Item>, val failures: List<String>) {
        fun close() { directory.deleteRecursively() }
    }
    data class Result(val added: Int, val skipped: Int, val failures: List<String>, val firstFolder: String?)
    fun targets(context: Context): List<Target> {
        val root=NativeContent.root(context)
        return (if(NativeFolderSources.defaultEnabled(root,"Songs")) listOf(Target(null,NativeLanguage.text(context,"標準"))) else emptyList()) +
            NativeFolderSources.sources(root,"Songs").map { Target(it,it.name) }
    }
    fun writable(context: Context,target: Target)=NativeSongStorage(context,target.source).writable()
    fun prepare(context: Context,inputs: List<Uri>,folder: Boolean,target: Target): Batch {
        require(inputs.isNotEmpty() && inputs.size<=NativeDocumentTree.MAX_ENTRIES)
        val directory=File(NativeStorageGate.require(context),".song-import/${UUID.randomUUID()}").also { check(it.mkdirs()) }
        val items=mutableListOf<Item>();val failures=mutableListOf<String>()
        try {
            val storage=NativeSongStorage(context,target.source)
            val known=SongFiles.songs(storage.root).map { SongFiles.fingerprint(storage.root,it) }.toMutableSet()
            inputs.forEachIndexed { index,input ->
                var title=NativeLanguage.text(context,"ファイル")
                try {
                    title=NativeDocumentTree.name(context,if(folder) NativeDocumentTree.root(input) else input)
                    val base=if(folder)title else { if(!title.endsWith(".zip",true))throw ImportError("ZIPファイルを選択してください");title.dropLast(4) }
                    val name=base.map { if(it in "/\\:" || it.code<32)'_' else it }.joinToString("").takeIf { NativeDocumentTree.safeName(it) } ?: "Songs"
                    val payload=File(directory,index.toString()).also { check(it.mkdir()) }
                    if(folder) NativeDocumentTree.copyTo(context,input,payload) else {
                        val zip=File(directory,"$index.zip")
                        (context.contentResolver.openInputStream(input) ?: throw ImportError("ZIPファイルを開けません")).use { stream ->
                            zip.outputStream().use { NativeDocumentTree.Budget().copy(stream,it) }
                        }
                        extract(zip,payload);zip.delete()
                    }
                    val songs=SongFiles.songs(payload)
                    if(songs.isEmpty()) throw ImportError("TJAファイルが含まれていません")
                    val hashes=songs.map { SongFiles.fingerprint(payload,it) }
                    val duplicateCharts=songs.zip(hashes).filter { (_,hash) -> !known.add(hash) }.map { (song,_) -> song.chart.relativeTo(payload).invariantSeparatorsPath }
                    items+=Item(payload,name,songs.size,songs.flatMap { it.missing },duplicateCharts)
                } catch(error: Exception) {
                    val reason=NativeLanguage.error(context,error)
                    failures+="$title: $reason"
                }
            }
            return Batch(directory,target,items,failures)
        } catch(error: Exception) { directory.deleteRecursively();throw error }
    }
    fun prepareSongs(context:Context,root:File,charts:List<File>,target:Target):Batch {
        val directory=File(NativeStorageGate.require(context),".song-import/${UUID.randomUUID()}").also {check(it.mkdirs())}
        try {
            val storage=NativeSongStorage(context,target.source)
            val known=SongFiles.songs(storage.root).map {SongFiles.fingerprint(storage.root,it)}.toMutableSet()
            val items=charts.mapIndexed {index,chart->
                val song=SongFiles.song(root,chart);require(song.missing.isEmpty()) {"音源・画像が見つかりません"}
                val payload=File(directory,index.toString());SongFiles.packageSong(root,song,payload)
                val duplicate=!known.add(SongFiles.fingerprint(root,song))
                Item(payload,chart.nameWithoutExtension,1,emptyList(),if(duplicate)listOf(chart.name)else emptyList())
            }
            return Batch(directory,target,items,emptyList())
        }catch(error:Throwable){directory.deleteRecursively();throw error}
    }
    fun openArchive(file:File):ZipFile {
        fun open(charset:Charset):ZipFile {
            val zip=ZipFile(file,charset)
            try {
                // Android replaces invalid UTF-8 names instead of throwing like the JVM.
                zip.entries().asSequence().forEachIndexed {index,entry->
                    if(index>=NativeDocumentTree.MAX_ENTRIES) throw ImportError("ファイル数が多すぎます")
                    require('\uFFFD' !in entry.name) {"ZIP内のファイル名を読み取れません"}
                }
                return zip
            }catch(error:Exception){zip.close();throw error}
        }
        return try {open(Charsets.UTF_8)}
            catch(_:IllegalArgumentException){open(Charset.forName("MS932"))}
            catch(_:java.util.zip.ZipException){open(Charset.forName("MS932"))}
    }
    fun archiveEntries(zip:ZipFile,budget:NativeDocumentTree.Budget):List<java.util.zip.ZipEntry> {
        val seen=hashSetOf<String>()
        val result=mutableListOf<java.util.zip.ZipEntry>();val entries=zip.entries()
        while(entries.hasMoreElements()){val entry=entries.nextElement()
            val name=entry.name.replace('\\','/')
            val parts=name.trimEnd('/').split('/')
            budget.entry(parts.size)
            if(name.startsWith('/') || parts.any {!NativeDocumentTree.safeName(it)} || !seen.add(parts.joinToString("/")))
                throw ImportError("ZIP内に使用できないパス、または重複したファイルがあります")
            result+=entry
        }
        return result
    }
    fun commit(context: Context,batch: Batch,skipDuplicates: Boolean): Result {
        val storage=NativeSongStorage(context,batch.target.source)
        var added=0;var skipped=0;var first: String?=null
        val failures=batch.failures.toMutableList()
        try {
            batch.items.forEach { item ->
                val duplicateCount=if(skipDuplicates) item.duplicateCharts.size else 0
                if(duplicateCount==item.songs) { skipped+=duplicateCount;return@forEach }
                if(duplicateCount>0) {
                    val duplicates=item.duplicateCharts.map { SongFiles.song(item.payload,File(item.payload,it)) }
                    SongFiles.removable(item.payload,duplicates).forEach { check(it.delete()) }
                    skipped+=duplicateCount
                }
                try {
                    var name=item.name;var suffix=2
                    while(File(storage.root,name).exists()) name="${item.name} (${suffix++})"
                    storage.publish(item.payload,storage.root,name);storage.refresh()
                    added+=item.songs-duplicateCount;if(first==null)first=name
                } catch(error: Exception) { failures+=item.name+": "+NativeLanguage.text(context,"追加できません") }
            }
            return Result(added,skipped,failures,first)
        } finally { batch.close() }
    }
    fun extract(file: File, destination: File,budget:NativeDocumentTree.Budget=NativeDocumentTree.Budget()) {
        val archive=openArchive(file)
        archive.use { zip ->
            for(entry in archiveEntries(zip,budget)) {
                val parts=entry.name.replace('\\','/').trimEnd('/').split('/')
                val target = File(destination, parts.joinToString("/"))
                if (!target.canonicalFile.startsWith(destination.canonicalFile))
                    throw ImportError("ZIP内に使用できないパスがあります")
                if (entry.isDirectory) check(target.isDirectory || target.mkdirs()) else {
                    if (target.exists()) throw ImportError("ZIP内に重複したファイルがあります")
                    if (entry.size > NativeDocumentTree.MAX_BYTES - budget.bytes) throw ImportError("展開後のデータが大きすぎます")
                    check(target.parentFile!!.isDirectory || target.parentFile!!.mkdirs())
                    zip.getInputStream(entry).use { source -> target.outputStream().use { budget.copy(source, it) } }
                }
            }
        }
    }

}
