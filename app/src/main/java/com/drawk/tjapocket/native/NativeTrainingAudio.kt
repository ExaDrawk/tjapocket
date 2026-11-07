package com.drawk.tjapocket.native

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import java.io.File
import java.util.Locale

/** Short skin effects keep their own output while the gameplay AudioTrack is paused. */
internal class NativeTrainingAudio(private val context:Context,directory:String){
    enum class Cue(val filename:String){PAUSE("Pause"),RESUME("Resume"),SCROLL("Scroll"),BOOKMARK("Jump Point"),SKIP("Skip")}
    private val pool=SoundPool.Builder().setMaxStreams(4).setAudioAttributes(AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build()).build()
    private val sounds=mutableMapOf<Cue,Int>()
    private val ready=mutableSetOf<Int>()
    private var pending:Cue?=null
    private var closed=false
    internal var requests=0;private set
    internal var played=0;private set
    internal val loadedCues get()=sounds.filterValues {it in ready}.keys.map {it.name}
    init {
        pool.setOnLoadCompleteListener {_,id,status->
            if(!closed && status==0){ready.add(id);pending?.takeIf {sounds[it]==id}?.let {pending=null;playReady(it,id)}}
        }
        val root=File(directory).canonicalFile
        val folder=root.listFiles().orEmpty().firstOrNull {it.isDirectory && it.name.equals("Sounds",true)}
        val files=folder?.listFiles().orEmpty().filter {it.isFile && it.canonicalPath.startsWith(root.path+File.separator)}
            .associateBy {it.name.lowercase(Locale.ROOT)}
        for(cue in Cue.entries){
            val file=listOf("ogg","wav","mp3","flac","m4a","aac").firstNotNullOfOrNull {files["${cue.filename}.$it".lowercase(Locale.ROOT)]} ?: continue
            val id=pool.load(file.path,1);if(id>0)sounds[cue]=id
        }
    }
    fun play(cue:Cue){
        if(closed)return
        requests++
        pending=null
        val id=sounds[cue] ?: return
        if(id !in ready){pending=cue;return}
        playReady(cue,id)
    }
    private fun playReady(cue:Cue,id:Int){
        val volume=NativePlayerPreferences.effects(context)/100f
        val stream=pool.play(id,volume,volume,1,0,1f)
        if(stream>0)played++
        if(com.drawk.tjapocket.BuildConfig.DEBUG)android.util.Log.i("TjaTrainingSound","cue=${cue.name} accepted=${stream>0} volume=$volume")
    }
    fun close(){closed=true;pending=null;pool.release()}
}
