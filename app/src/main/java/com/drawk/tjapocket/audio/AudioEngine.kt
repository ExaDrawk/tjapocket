package com.drawk.tjapocket.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.SoundPool
import android.net.Uri
import android.os.SystemClock
import com.drawk.tjapocket.data.SongLibrary
import java.io.File

/**
 * Song + SE audio. Song via MediaPlayer (frame-sync corrected), SE via SoundPool.
 * SE sounds are synthesized at runtime (original assets, no bundled audio).
 */
class AudioEngine(private val context: Context) {

    private var player: MediaPlayer? = null
    private var soundPool: SoundPool? = null
    private var donId = 0; private var katId = 0; private var bigDonId = 0; private var balloonId = 0; private var comboId = 0

    // clock
    private var startRealMs = 0L
    private var songTimeAtStart = 0.0
    private var speed = 1.0f
    private var playing = false
    private var lastMpPos = 0
    private var lastMpPosReal = 0L
    private var prepared = false

    init {
        loadSe()
    }

    private fun loadSe() {
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_GAME)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()
        val sp = SoundPool.Builder().setMaxStreams(6).setAudioAttributes(attrs).build()
        soundPool = sp
        val dir = File(context.filesDir, "se").apply { mkdirs() }
        donId = sp.load(writeWav(File(dir, "don.wav"), synthDon()).absolutePath, 1)
        katId = sp.load(writeWav(File(dir, "kat.wav"), synthKat()).absolutePath, 1)
        bigDonId = sp.load(writeWav(File(dir, "bdon.wav"), synthDon(big = true)).absolutePath, 1)
        balloonId = sp.load(writeWav(File(dir, "balloon.wav"), synthPop()).absolutePath, 1)
    }

    fun setSeVolume(percent: Int) {
        val v = percent.coerceIn(0, 100) / 100f
        seVol = v
    }

    private var seVol = 0.8f

    private fun writeWav(f: File, samples: ShortArray): File {
        if (f.exists() && f.length() > 44L) return f
        val sampleRate = 44100
        val data = ByteArray(44 + samples.size * 2)
        fun putLE(off: Int, v: Int, n: Int) { for (i in 0 until n) data[off + i] = (v shr (8 * i)).toByte() }
        putLE(0, 0x46464952, 4) // RIFF
        putLE(4, 36 + samples.size * 2, 4)
        putLE(8, 0x45564157, 4) // WAVE
        putLE(12, 0x20746D66, 4) // fmt
        putLE(16, 16, 4)
        putLE(20, 1, 2) // PCM
        putLE(22, 1, 2) // mono
        putLE(24, sampleRate, 4)
        putLE(28, sampleRate * 2, 4)
        putLE(32, 2, 2)
        putLE(34, 16, 2)
        putLE(36, 0x61746164, 4) // data
        putLE(40, samples.size * 2, 4)
        for (i in samples.indices) {
            val s = samples[i].toInt() and 0xFFFF
            data[44 + i * 2] = s.toByte()
            data[45 + i * 2] = (s shr 8).toByte()
        }
        f.writeBytes(data)
        return f
    }

    private fun synthDon(big: Boolean = false): ShortArray {
        val sr = 44100
        val len = (sr * (if (big) 0.14 else 0.10)).toInt()
        val out = ShortArray(len)
        val base = if (big) 95.0 else 150.0
        var env = 1.0
        var phase = 0.0
        for (i in 0 until len) {
            val t = i.toDouble() / sr
            env = Math.exp(-t * (if (big) 24 else 34))
            val sweep = base * (1.0 + 0.9 * Math.exp(-t * 60))
            phase += 2 * Math.PI * sweep / sr
            val v = (Math.sin(phase) * 0.85 + Math.sin(phase * 2) * 0.25) * env
            out[i] = (v * 32000).toInt().toShort()
        }
        return out
    }

    private fun synthKat(): ShortArray {
        val sr = 44100
        val len = (sr * 0.07).toInt()
        val out = ShortArray(len)
        var seed = 12345
        var lp = 0.0
        for (i in 0 until len) {
            val t = i.toDouble() / sr
            val env = Math.exp(-t * 70)
            seed = (seed * 1103515245 + 12345) and 0x7FFFFFFF
            val noise = (seed / 1073741824.0) - 1.0
            lp += 0.55 * (noise - lp) // bandy lowpass, rim-ish click
            val click = Math.sin(2 * Math.PI * 820 * t) * Math.exp(-t * 120) * 0.7
            val v = (lp * 0.75 + click) * env
            out[i] = (v * 28000).toInt().toShort()
        }
        return out
    }

    private fun synthPop(): ShortArray {
        val sr = 44100
        val len = (sr * 0.20).toInt()
        val out = ShortArray(len)
        for (i in 0 until len) {
            val t = i.toDouble() / sr
            val f = 500 + 900 * Math.exp(-t * 18)
            val env = Math.exp(-t * 16)
            val v = Math.sin(2 * Math.PI * f * t) * env
            out[i] = (v * 30000).toInt().toShort()
        }
        return out
    }

    fun playSe(don: Boolean, big: Boolean = false) {
        val sp = soundPool ?: return
        val id = when {
            don && big -> bigDonId
            don -> donId
            else -> katId
        }
        sp.play(id, seVol, seVol, 1, 0, 1f)
    }

    fun playBalloonSe() {
        soundPool?.play(balloonId, seVol, seVol, 1, 0, 1f)
    }

    // ---- song ----

    /** Prepare the song audio. Returns false when the audio cannot be played. */
    fun prepareSong(ref: SongLibrary.AudioRef?, speed: Float): Boolean {
        releaseSong()
        this.speed = speed
        if (ref == null) return false
        try {
            val mp = MediaPlayer()
            mp.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build()
            )
            when (ref) {
                is SongLibrary.AudioRef.PathRef -> mp.setDataSource(ref.path)
                is SongLibrary.AudioRef.UriRef -> mp.setDataSource(context, ref.docUri)
            }
            mp.prepare()
            if (speed != 1.0f) {
                val p = mp.playbackParams
                p.speed = speed
                mp.playbackParams = p
            }
            player = mp
            prepared = true
            return true
        } catch (e: Exception) {
            prepared = false
            return false
        }
    }

    fun startSong(fromMs: Double = 0.0) {
        val mp = player ?: return
        try {
            songTimeAtStart = fromMs
            mp.seekTo(fromMs.toInt())
            startRealMs = SystemClock.elapsedRealtime()
            lastMpPos = fromMs.toInt()
            lastMpPosReal = startRealMs
            mp.start()
            playing = true
        } catch (e: Exception) { playing = false }
    }

    /** Current song time in ms, smoothed against MediaPlayer position. */
    fun songTime(): Double {
        if (!playing) return songTimeAtStart
        val mp = player ?: return songTimeAtStart
        val real = SystemClock.elapsedRealtime()
        var t = songTimeAtStart + (real - startRealMs) * speed
        // drift correction toward mp.currentPosition (reported in media time)
        val pos = try { mp.currentPosition } catch (e: Exception) { lastMpPos }
        if (pos > 0) {
            if (lastMpPosReal + 2000 < real) {
                // snap occasionally (source of truth)
                val mpT = songTimeAtStart + pos
                if (Math.abs(mpT - t) < 400) {
                    songTimeAtStart += (mpT - t) * 0.25
                    t = songTimeAtStart + (real - startRealMs) * speed
                }
                lastMpPosReal = real
            }
            lastMpPos = pos
        }
        return t
    }

    val isPlaying: Boolean get() = playing

    fun pause() {
        if (playing) {
            songTimeAtStart = songTime()
            try { player?.pause() } catch (e: Exception) {}
            playing = false
        }
    }

    fun resumeSong() {
        if (!playing && prepared) {
            try {
                startRealMs = SystemClock.elapsedRealtime()
                player?.start()
                playing = true
            } catch (e: Exception) {}
        }
    }

    fun releaseSong() {
        try { player?.release() } catch (e: Exception) {}
        player = null
        prepared = false
        playing = false
    }

    fun setSongVolume(percent: Int) {
        try {
            val v = (percent.coerceIn(0, 100)) / 100f
            player?.setVolume(v, v)
        } catch (e: Exception) {}
    }

    fun release() {
        releaseSong()
        soundPool?.release()
        soundPool = null
    }
}
