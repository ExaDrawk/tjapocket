package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Inspect actual downloaded archives through the Android importer and native parser. */
class ArchiveCompatibilityInstrumentation : Instrumentation() {
    private var arguments=Bundle()
    override fun onCreate(arguments:Bundle?) {super.onCreate(arguments);this.arguments=arguments?:Bundle();start()}
    override fun onStart() {
        val output=File(targetContext.filesDir,"archive-compatibility-proof").apply {mkdirs()}
        val report=JSONObject();val archives=JSONArray()
        val result=runCatching {
            val source=File(arguments.getString("directory")?:"/data/local/tmp/tja-archive-qa")
            for(zip in source.listFiles().orEmpty().filter {it.extension=="zip"}.sortedBy {it.name}) {
                val root=File(targetContext.cacheDir,"archive-compatibility/${zip.nameWithoutExtension}")
                root.deleteRecursively();check(root.mkdirs())
                NativeSongImporter.extract(zip,root)
                val songs=SongFiles.songs(root)
                val item=JSONObject().put("archive",zip.name).put("files",JSONArray(root.walkTopDown().filter {it.isFile}.map {it.relativeTo(root).path}.toList()))
                val parsed=JSONObject(NativeBridge.nativeSongLibrary(root.path))
                item.put("native",parsed).put("songs",JSONArray(songs.map {song->
                    JSONObject().put("title",song.title).put("chart",song.chart.relativeTo(root).path)
                        .put("missing",JSONArray(song.missing)).put("references",JSONObject(song.references.mapValues {it.value.relativeTo(root.canonicalFile).path}))
                }))
                archives.put(item)
                if(arguments.getString("strict")=="true") {
                    check(root.walkTopDown().none {'\uFFFD' in it.name}) {"ZIP filenames were decoded with replacement characters"}
                    check(songs.isNotEmpty() && songs.all {it.missing.isEmpty() && '\uFFFD' !in it.title}) {"Incomplete or garbled archive: ${zip.name}"}
                    check(parsed.getJSONArray("songs").length()==songs.size) {"Native chart parsing differs: ${zip.name}"}
                    for(song in songs) {
                        val portable=File(root.parentFile,"portable-${System.nanoTime()}")
                        SongFiles.packageSong(root,song,portable)
                        val copied=SongFiles.song(portable,File(portable,song.chart.name))
                        check(copied.missing.isEmpty() && copied.title==song.title)
                        check(parsed.getJSONArray("songs").let {array->(0 until array.length()).any {array.getJSONObject(it).getString("title")==song.title}})
                        val audio=copied.references.values.firstOrNull {it.extension.lowercase() in setOf("ogg","mp3","wav","flac","opus")}
                            ?: error("No resolved audio: ${song.chart.name}")
                        val handle=NativeBridge.nativeCreateSession(File(portable,song.chart.name).readBytes(),"",audio.readBytes(),
                            byteArrayOf(),byteArrayOf(),"",false,0.0,3,PlayOptionPreferences.options(targetContext,false),48000)
                        check(handle!=0L)
                        try {
                            val diag=LongArray(14);NativeBridge.nativeAudioDiag(handle,diag)
                            check(diag[5]>0) {"Audio did not decode: ${song.chart.name}"}
                            val pcm=ShortArray(1920);var audible=false
                            repeat(400) {NativeBridge.nativeFill(handle,pcm);if(pcm.any {it.toInt()!=0})audible=true}
                            check(audible) {"Audio decoder/mixer returned only silence: ${song.chart.name}"}
                            item.put("audioDecodedAndMixed",true)
                        } finally {NativeBridge.nativeDestroy(handle)}
                        portable.deleteRecursively()
                    }
                }
            }
            check(archives.length()>0)
        }
        report.put("archives",archives).put("passed",result.isSuccess).put("error",result.exceptionOrNull()?.stackTraceToString()?:JSONObject.NULL)
        File(output,"result.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
