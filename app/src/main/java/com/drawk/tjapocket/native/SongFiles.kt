package com.drawk.tjapocket.native

import java.io.File
import java.nio.charset.CodingErrorAction
import java.security.MessageDigest

/** File-only song knowledge, shared by preview, management and import validation. */
internal object SongFiles {
    const val MAX_CHART_BYTES=8L*1024*1024
    data class Song(val chart: File, val title: String, val references: Map<String, File>, val missing: List<String>)
    private val assetKeys=setOf("WAVE","PREIMAGE","BGIMAGE","BGMOVIE","LYRICS","LYRICSFILE")
    /** A chart line whose value is a companion file: the fixed keys and OpenTaiko's `#BGAxy` videos. */
    private fun isAssetKey(raw: String): Boolean {
        val key=raw.trim().trimStart('#').uppercase(java.util.Locale.ROOT)
        return key in assetKeys || (key.length==5 && key.startsWith("BGA") && key.drop(3).all { it.isDigit() })
    }
    private val nextSong=Regex("^(\\s*#NEXTSONG\\s+)(.*)$",RegexOption.IGNORE_CASE)
    private fun mapReferences(line: String, transform: (String)->String): String {
        nextSong.matchEntire(line)?.let { match ->
            val fields=match.groupValues[2].replace('，',',').split(',').toMutableList()
            if(fields.size>3 && fields[3].trim().isNotEmpty()) fields[3]=transform(fields[3].trim())
            return match.groupValues[1]+fields.joinToString(",")
        }
        val parts=line.split(':',limit=2)
        if(parts.size!=2 || !isAssetKey(parts[0])) return line
        val value=parts[1].substringBefore("//").trim().trim('"')
        return if(value.isEmpty()) line else parts[0]+":"+transform(value)
    }
    fun text(file: File): String {
        require(file.length()<=MAX_CHART_BYTES) { "TJAファイルが大きすぎます" }
        val bytes=file.readBytes()
        if(bytes.size>=2 && ((bytes[0]==0xFF.toByte() && bytes[1]==0xFE.toByte()) ||
            (bytes[0]==0xFE.toByte() && bytes[1]==0xFF.toByte()))) return String(bytes,Charsets.UTF_16).removePrefix("\uFEFF")
        return runCatching { Charsets.UTF_8.newDecoder().onMalformedInput(CodingErrorAction.REPORT)
            .decode(java.nio.ByteBuffer.wrap(bytes)).toString() }.getOrElse { String(bytes,charset("MS932")) }.removePrefix("\uFEFF")
    }
    fun contains(root: File, file: File): Boolean {
        val base=root.canonicalFile
        val candidate=file.canonicalFile
        return candidate==base || candidate.path.startsWith(base.path+File.separator)
    }
    fun inside(root: File, file: File): File = file.canonicalFile.also {
        require(contains(root,it)) { "使用できないパスがあります" }
    }
    fun child(root: File, parent: File, name: String): File {
        require(name.isNotBlank() && name !in listOf(".","..") && name.none { it in "/\\:" || it.code<32 } && !name.startsWith('.')) { "使用できない名前です" }
        return inside(root,File(inside(root,parent),name))
    }
    data class ChartInfo(val title:String,val references:List<String>)
    /** Exact reference first, then the same bare filename in an enclosing package folder. */
    fun referencePath(boundary:File,parent:File,reference:String,lookup:(String)->String?):String? {
        val name=reference.replace('\\','/')
        var folder=inside(boundary,parent)
        while(true) {
            val wanted=inside(boundary,File(folder,name)).relativeTo(boundary.canonicalFile).invariantSeparatorsPath
            lookup(wanted)?.let {return it}
            if('/' in name || folder==boundary.canonicalFile) return null
            folder=folder.parentFile ?: return null
        }
    }
    fun chartInfo(content:String,fallback:String):ChartInfo {
        var title=fallback;val assets=linkedSetOf<String>()
        content.lineSequence().forEach {line->
            val parts=line.split(':',limit=2)
            if(parts.size==2 && parts[0].trim().equals("TITLE",true))parts[1].substringBefore("//").trim().trim('"').takeIf {it.isNotEmpty()}?.let {title=it}
            mapReferences(line){value->assets+=value;value}
        }
        return ChartInfo(title,assets.toList())
    }
    fun song(root: File, file: File): Song {
        inside(root,file)
        val info=chartInfo(text(file),file.nameWithoutExtension)
        val references=linkedMapOf<String,File>();val missing=mutableListOf<String>()
        info.references.forEach {value->
            val resolved=referencePath(root,file.parentFile!!,value) {path->
                var found=root.canonicalFile
                for(part in path.split('/')) found=File(found,part).takeIf {it.exists()}
                    ?: found.listFiles().orEmpty().singleOrNull {it.name.equals(part,true)} ?: return@referencePath null
                found.takeIf {it.isFile}?.relativeTo(root.canonicalFile)?.invariantSeparatorsPath
            }?.let {inside(root,File(root,it))}
            if(resolved!=null)references[value]=resolved else missing+=value
        }
        return Song(file,info.title,references,missing)
    }
    fun fingerprint(root:File,song:Song):String {
        fun digest(file:File):String {
            val hash=MessageDigest.getInstance("SHA-256")
            file.inputStream().use {input->val buffer=ByteArray(65536);while(true){val n=input.read(buffer);if(n<0)break;hash.update(buffer,0,n)}}
            return hash.digest().joinToString(""){"%02x".format(it)}
        }
        val hashes=song.references.mapValues {digest(it.value)}
        val normalized=text(song.chart).lineSequence().joinToString("\n") {line->mapReferences(line){hashes[it] ?: it}}
        return MessageDigest.getInstance("SHA-256").digest(normalized.toByteArray()).joinToString(""){"%02x".format(it)}
    }
    fun songs(root: File): List<Song> = root.walkTopDown().onEnter { !it.name.startsWith('.') }
        .filter { it.isFile && it.extension.equals("tja",true) }.map { song(root,it) }.toList()

    /** Build a portable song folder. Parent-relative assets are rewritten inside it. */
    fun packageSong(root: File, song: Song, target: File) {
        require(song.missing.isEmpty()) { "音源・画像が見つかりません" }
        check(target.mkdir())
        val replacements=linkedMapOf<String,String>()
        song.references.forEach { (reference,asset) ->
            val relative=asset.relativeTo(song.chart.parentFile!!.canonicalFile).invariantSeparatorsPath
            val portable=if(relative.startsWith("../")) "assets/"+MessageDigest.getInstance("SHA-256")
                .digest(asset.relativeTo(root.canonicalFile).invariantSeparatorsPath.toByteArray()).take(6).joinToString("") { "%02x".format(it) }+"-"+asset.name else relative
            val output=inside(target,File(target,portable));check(output.parentFile!!.isDirectory || output.parentFile!!.mkdirs())
            if(!output.exists()) asset.copyTo(output)
            replacements[reference]=portable
        }
        val chart=text(song.chart).lineSequence().joinToString("\n") { line ->
            mapReferences(line) { replacements[it] ?: it }
        }
        File(target,song.chart.name).writeText(chart)
    }
    /** Dependencies used by an unselected chart remain in their original location. */
    fun removable(root: File, selected: List<Song>): Set<File> {
        val charts=selected.map { it.chart.canonicalFile }.toSet()
        val shared=songs(root).filter { it.chart.canonicalFile !in charts }.flatMap { it.references.values }.toSet()
        return charts + selected.flatMap { it.references.values }.filter { it !in shared }
    }
    data class Genre(val name: String, val background: String="#66CC66", val foreground: String="#FFFFFF", val classification: String="")
    fun genre(folder: File): Genre {
        val box=File(folder,"box.def")
        if(box.isFile) {
            val values=text(box).lineSequence().mapNotNull {
                val parts=it.substringBefore(';').split(':',limit=2)
                if(parts.size==2)parts[0].trim().uppercase(java.util.Locale.ROOT) to parts[1].trim() else null
            }.toMap()
            fun color(key:String,fallback:String)=values[key]?.takeIf {Regex("#[0-9a-fA-F]{6}").matches(it)} ?: fallback
            return Genre(values["#TITLEJA"]?.takeIf {it.isNotBlank()} ?: values["#TITLE"]?.takeIf {it.isNotBlank()} ?: folder.name,
                color("#BGCOLOR",color("#BOXCOLOR","#66CC66")),color("#FONTCOLOR","#FFFFFF"),values["#GENRE"].orEmpty())
        }
        val file=File(folder,"genre.ini")
        val values=if(file.isFile) text(file).lineSequence().mapNotNull {
            val parts=it.split('=',limit=2);if(parts.size==2)parts[0].trim().lowercase() to parts[1].trim() else null
        }.toMap() else emptyMap()
        return Genre(values["genrename"] ?: folder.name,values["genrecolor"] ?: "#66CC66",values["fontcolor"] ?: "#FFFFFF",values["genrename"].orEmpty())
    }
    fun writeGenre(folder: File, genre: Genre) {
        require(genre.name.isNotBlank() && (genre.name+genre.classification).none { it.code<32 } && listOf(genre.background,genre.foreground).all { Regex("#[0-9A-Fa-f]{6}").matches(it) }) { "名前と色を確認してください" }
        File(folder,"genre.ini").writeText("[Genre]\nGenreName=${genre.classification}\nGenreColor=${genre.background}\nFontColor=${genre.foreground}\n")
        val box=File(folder,"box.def")
        val kept=if(box.isFile) text(box).lines().filterNot { it.substringBefore(':').trim().uppercase() in setOf("#TITLE","#TITLEJA","#GENRE","#BGCOLOR","#BOXCOLOR","#FONTCOLOR") } else emptyList()
        box.writeText(kept.joinToString("\n",postfix="\n")+"#TITLE:${genre.name}\n#GENRE:${genre.classification}\n#BGCOLOR:${genre.background}\n#BOXCOLOR:${genre.background}\n#FONTCOLOR:${genre.foreground}\n")
    }
}
