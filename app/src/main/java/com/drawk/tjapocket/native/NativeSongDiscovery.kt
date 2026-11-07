package com.drawk.tjapocket.native

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract as Documents
import java.io.File
import java.io.FilterInputStream
import java.io.InputStream
import java.util.UUID
import java.util.concurrent.CancellationException
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject

/** Index provider metadata first; materialize only charts and selected dependencies. */
internal object NativeSongDiscovery {
    data class Entry(val path:String,val uri:Uri?=null,val archive:File?=null,val archiveEntry:String?=null)
    data class Candidate(val chart:File,val title:String,val location:String,val assets:List<Entry>,val missing:List<String>) {
        val ready get()=missing.isEmpty()
    }
    class Scan(val directory:File,val root:File,val entries:List<Candidate>,val issues:List<String>,private val cancel:AtomicBoolean,private val budget:NativeDocumentTree.Budget) : AutoCloseable {
        fun prepare(context:Context,selected:List<Candidate>,target:NativeSongImporter.Target):NativeSongImporter.Batch {
            require(selected.isNotEmpty() && selected.all {it.ready && it in entries})
            selected.flatMap {it.assets}.distinctBy {it.path}.forEach {entry->
                checkCancelled(cancel)
                val file=SongFiles.inside(root,File(root,entry.path))
                if(!file.isFile){check(file.parentFile!!.isDirectory || file.parentFile!!.mkdirs());open(context,entry).use {input->file.outputStream().use {copy(input,it,budget,cancel)}}}
            }
            checkCancelled(cancel)
            return NativeSongImporter.prepareSongs(context,root,selected.map {it.chart},target)
        }
        override fun close(){cancel.set(true);directory.deleteRecursively()}
    }
    private fun checkCancelled(cancel:AtomicBoolean){if(cancel.get())throw CancellationException()}
    private fun open(context:Context,entry:Entry):InputStream {
        entry.uri?.let {return context.contentResolver.openInputStream(it) ?: error("ファイルを読み取れません")}
        val archive=NativeSongImporter.openArchive(entry.archive!!)
        try {
            val stream=archive.getInputStream(archive.getEntry(entry.archiveEntry!!) ?: error("ファイルを読み取れません"))
            return object:FilterInputStream(stream){override fun close(){try{super.close()}finally{archive.close()}}}
        }catch(error:Throwable){archive.close();throw error}
    }
    private fun copy(input:InputStream,output:java.io.OutputStream,budget:NativeDocumentTree.Budget,cancel:AtomicBoolean,max:Long=NativeDocumentTree.MAX_BYTES) {
        var total=0L
        val checked=object:FilterInputStream(input){override fun read(b:ByteArray,off:Int,len:Int):Int {
            checkCancelled(cancel);val n=super.read(b,off,len);if(n>0){total+=n;require(total<=max){"TJAファイルが大きすぎます"}};return n
        }}
        budget.copy(checked,output)
    }
    fun scan(context:Context,tree:Uri,cancel:AtomicBoolean=AtomicBoolean(false),progress:(Int)->Unit={}):Scan {
        val directory=File(context.cacheDir,"song-discovery/${UUID.randomUUID()}").also {check(it.mkdirs())}
        val root=File(directory,"sources").also {check(it.mkdir())}.canonicalFile
        val budget=NativeDocumentTree.Budget();val issues=mutableListOf<String>();val entries=linkedMapOf<String,Entry>()
        val resolver=context.contentResolver;val visited=hashSetOf<String>()
        fun walk(id:String,path:String,depth:Int) {
            checkCancelled(cancel)
            require(depth<=NativeDocumentTree.MAX_DEPTH && visited.add(id)){"フォルダ構成を読み取れません"}
            resolver.query(Documents.buildChildDocumentsUriUsingTree(tree,id),arrayOf(Documents.Document.COLUMN_DOCUMENT_ID,Documents.Document.COLUMN_DISPLAY_NAME,Documents.Document.COLUMN_MIME_TYPE),null,null,null)?.use {cursor->
                while(cursor.moveToNext()) {
                    checkCancelled(cancel);budget.entry(depth+1)
                    val child=cursor.getString(0);val name=cursor.getString(1) ?: error("ファイル名を読み取れません")
                    if(name.startsWith(NativeDocumentTree.IMPORT_PREFIX))continue
                    require(NativeDocumentTree.safeName(name)){"使用できないファイル名があります"}
                    val relative=if(path.isEmpty())name else "$path/$name"
                    if(cursor.getString(2)==Documents.Document.MIME_TYPE_DIR)walk(child,relative,depth+1)
                    else {val key="tree/$relative";require(!entries.containsKey(key)){"同名のファイルがあります"};entries[key]=Entry(key,Documents.buildDocumentUriUsingTree(tree,child))}
                    if(budget.entries%50==0)progress(budget.entries)
                }
            } ?: error("フォルダを読み取れません")
        }
        try {
            walk(Documents.getTreeDocumentId(tree),"",0)
            val archives=entries.values.filter {it.path.endsWith(".zip",true)}
            archives.forEachIndexed {index,entry->
                checkCancelled(cancel);progress(budget.entries)
                try {
                    val file=File(directory,"archive-$index.zip")
                    open(context,entry).use {input->file.outputStream().use {copy(input,it,budget,cancel)}}
                    NativeSongImporter.openArchive(file).use {zip->
                        val items=NativeSongImporter.archiveEntries(zip,budget)
                        if(items.any {!it.isDirectory && it.name.endsWith(".tja",true)})items.filter {!it.isDirectory}.forEach {item->
                            val key="zip-$index/"+item.name.replace('\\','/')
                            entries[key]=Entry(key,archive=file,archiveEntry=item.name)
                        }
                    }
                }catch(error:CancellationException){throw error}
                catch(error:Exception){issues+=entry.path.removePrefix("tree/")+": "+NativeLanguage.text(context,"ZIPを読み込めませんでした")}
            }
            val chartEntries=entries.values.filter {it.path.endsWith(".tja",true)}
            chartEntries.forEachIndexed {index,entry->
                checkCancelled(cancel);progress(index+1)
                val file=SongFiles.inside(root,File(root,entry.path));check(file.parentFile!!.isDirectory || file.parentFile!!.mkdirs())
                try {open(context,entry).use {input->file.outputStream().use {copy(input,it,budget,cancel,SongFiles.MAX_CHART_BYTES)}}}
                catch(error:CancellationException){throw error}
                catch(error:Exception){file.delete();issues+=entry.path+": "+NativeLanguage.text(context,"譜面を読み込めません")}
            }
            checkCancelled(cancel)
            val parsed=JSONObject(NativeBridge.nativeSongLibrary(root.path))
            val valid=parsed.getJSONArray("songs").let {a->(0 until a.length()).map {File(a.getJSONObject(it).getString("path")).canonicalPath}.toSet()}
            val insensitive=entries.values.groupBy {it.path.lowercase(java.util.Locale.ROOT)}
            val candidates=chartEntries.mapNotNull {entry->
                val file=File(root,entry.path);if(!file.isFile)return@mapNotNull null
                val info=SongFiles.chartInfo(SongFiles.text(file),file.nameWithoutExtension)
                val assets=mutableListOf<Entry>();val missing=mutableListOf<String>()
                if(file.canonicalPath !in valid)missing+=NativeLanguage.text(context,"譜面を読み込めません")
                val boundary=File(root,entry.path.substringBefore('/'))
                info.references.forEach {reference->
                    val key=runCatching {SongFiles.referencePath(boundary,file.parentFile!!,reference) {path->
                        val wanted=boundary.relativeTo(root).invariantSeparatorsPath+"/"+path
                        (entries[wanted] ?: insensitive[wanted.lowercase(java.util.Locale.ROOT)]?.singleOrNull())?.path
                    }}.getOrNull()
                    val asset=key?.let {entries[it]}
                    if(asset==null)missing+=reference else assets+=asset
                }
                val location=if(entry.archive==null)entry.path.removePrefix("tree/") else archives[entry.path.substringBefore('/').removePrefix("zip-").toInt()].path.removePrefix("tree/")+" / "+entry.archiveEntry
                Candidate(file,info.title,location,assets,missing)
            }.sortedBy {it.title.lowercase()}
            checkCancelled(cancel)
            return Scan(directory,root,candidates,issues,cancel,budget)
        }catch(error:Throwable){directory.deleteRecursively();throw error}
    }
}
