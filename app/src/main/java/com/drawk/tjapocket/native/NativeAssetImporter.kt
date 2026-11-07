package com.drawk.tjapocket.native

import android.content.Context
import android.net.Uri
import java.io.File
import java.util.UUID

/** Resource imports share bounded extraction and the same verified file transfer as management. */
internal object NativeAssetImporter {
    enum class Mode { ZIP,FOLDER,FILES }
    data class Batch(val directory:File,val items:List<Pair<File,String>>):AutoCloseable {
        override fun close(){directory.deleteRecursively()}
    }
    fun prepare(context:Context,kind:String,inputs:List<Uri>,mode:Mode):Batch {
        require(kind in NativeFolderSources.kinds && kind!="Songs" && inputs.isNotEmpty() && inputs.size<=NativeDocumentTree.MAX_ENTRIES)
        val directory=File(context.cacheDir,"resource-import/${UUID.randomUUID()}").also {check(it.mkdirs())}
        val budget=NativeDocumentTree.Budget();val items=mutableListOf<Pair<File,String>>()
        try {
            inputs.distinct().forEachIndexed {index,uri->
                budget.entry(0)
                val name=NativeDocumentTree.name(context,if(mode==Mode.FOLDER)NativeDocumentTree.root(uri)else uri)
                require(NativeDocumentTree.safeName(name)){"使用できないファイル名があります"}
                val payload=File(directory,"payload-$index")
                if(mode==Mode.FOLDER){check(payload.mkdir());NativeDocumentTree.copyTo(context,uri,payload,budget)}
                else {
                    val input=File(directory,"input-$index")
                    (context.contentResolver.openInputStream(uri) ?: error("ファイルを読み取れません")).use {stream->input.outputStream().use {budget.copy(stream,it)}}
                    if(mode==Mode.FILES){items+=input to name;return@forEachIndexed}
                    require(name.endsWith(".zip",true)){"ZIPファイルを選択してください"}
                    check(payload.mkdir());NativeSongImporter.extract(input,payload,budget);input.delete()
                }
                val title=if(mode==Mode.ZIP)name.dropLast(4)else name
                val resources=mutableListOf<File>()
                payload.walkTopDown().maxDepth(NativeDocumentTree.MAX_DEPTH+1).onEnter {folder->
                    if(NativeFolderSources.directTree(kind,folder)){resources+=folder;false}else true
                }.forEach { }
                if(resources.isNotEmpty())resources.forEach {items+=it to if(it==payload)title else it.name}
                else payload.listFiles().orEmpty().filter {!it.name.startsWith('.')}.sortedBy {it.name}.forEach {items+=it to it.name}
            }
            require(items.isNotEmpty()){"項目がありません"}
            return Batch(directory,items)
        }catch(error:Throwable){directory.deleteRecursively();throw error}
    }
    fun commit(batch:Batch,target:NativeSongStorage,destination:File):Int {
        require(target.kind!="Songs")
        val folder=target.relative(destination)
        try {
            val stage=File(batch.directory,"ready").also {check(it.mkdir())}
            val names=target.children(destination).map {target.displayName(it).lowercase(java.util.Locale.ROOT)}.toMutableSet()
            val selected=mutableListOf<String>()
            batch.items.forEach {(file,initial)->
                var name=initial;var suffix=2
                while(name.lowercase(java.util.Locale.ROOT) in names){
                    val base=if(file.isFile)initial.substringBeforeLast('.',initial)else initial
                    val extension=if(file.isFile && initial.contains('.'))"."+initial.substringAfterLast('.')else ""
                    name="$base (${suffix++})$extension"
                }
                require(SongFiles.contains(batch.directory,file))
                check(file.renameTo(SongFiles.child(stage,stage,name)))
                names+=name.lowercase(java.util.Locale.ROOT);selected+=name
            }
            NativeSongStorage.importStaged(stage,selected,target,target.resolve(folder))
            return batch.items.size
        }finally{batch.close()}
    }
}
