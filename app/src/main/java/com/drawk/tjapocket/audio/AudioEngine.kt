package com.drawk.tjapocket.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.SoundPool
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import com.drawk.tjapocket.data.SongLibrary
import java.io.File

/** Largest listed combo threshold at or below [comboCount]; null when none applies. */
internal fun comboVoiceFor(comboCount: Int, thresholds: List<Int>): Int? =
    thresholds.filter { it <= comboCount }.maxOrNull()

/** Return the bounded correction to apply when MediaPlayer reports media time. */
internal fun mediaClockCorrection(predictedMs: Double, mediaPositionMs: Int): Double? {
    if (mediaPositionMs <= 0) return null
    val drift = mediaPositionMs.toDouble() - predictedMs
    return drift.takeIf { kotlin.math.abs(it) < 400.0 }?.times(0.25)
}

/**
 * Song + SE audio. Song via MediaPlayer (frame-sync corrected), SE via SoundPool.
 * SE sounds are synthesized at runtime (original assets, no bundled audio).
 */
class AudioEngine(private val context: Context) {

    /** Audio output latency (mixer + driver): the song reaches the speakers
     *  this many real-time ms after MediaPlayer's clock, so the chart clock
     *  lags by the same amount to stay in sync with what is heard. */
    private val outputLatencyMs: Float = run {
        val am = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
        am?.getProperty("android.audio.property.OUTPUT_LATENCY")?.toFloatOrNull() ?: 60f
    }

    private var player: MediaPlayer? = null
    private var soundPool: SoundPool? = null
    private var donId = 0; private var katId = 0; private var bigDonId = 0; private var balloonId = 0; private var comboId = 0
    private var skinDonId = 0; private var skinKatId = 0; private var skinBalloonId = 0; private var skinComboId = 0
    private var skinDonFile: File? = null; private var skinKatFile: File? = null
    private var skinBalloonFile: File? = null; private var skinComboFile: File? = null
    private var skinComboVoices: List<Pair<Int, Int>> = emptyList()
    private var skinComboVoiceFiles: List<File> = emptyList()

    // clock
    private var startRealMs = 0L
    private var songTimeAtStart = 0.0
    private var speed = 1.0f
    private var playing = false
    private var lastMpPos = 0
    private var lastMpPosReal = 0L
    private var prepared = false
    private var songVol = 1.0f
    private val mainHandler = Handler(Looper.getMainLooper())
    private var playbackGeneration = 0L
    private var playbackFailureReported = false

    var lastPrepareFailure: AudioPrepareFailure? = null
        private set

    /** Called on the main thread when prepared audio fails during playback. */
    var onPlaybackError: ((AudioPrepareFailure) -> Unit)? = null

    private fun reportPlaybackFailure(generation: Long = playbackGeneration) {
        if (generation != playbackGeneration || playbackFailureReported) return
        playbackFailureReported = true
        playing = false
        prepared = false
        lastPrepareFailure = AudioPrepareFailure.DECODE_FAILED
        val callback = onPlaybackError ?: return
        mainHandler.post {
            if (generation == playbackGeneration) callback(AudioPrepareFailure.DECODE_FAILED)
        }
    }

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
        comboId = sp.load(writeWav(File(dir, "combo.wav"), synthCombo()).absolutePath, 1)
    }

    fun setSeVolume(percent: Int) {
        val v = percent.coerceIn(0, 100) / 100f
        seVol = v
    }

    fun setComboVolume(percent: Int) {
        val v = percent.coerceIn(0, 100) / 100f
        comboVol = v
    }

    /** Prefer the active skin's own hit sounds (OpenTaiko: Sounds/Taiko/dong.ogg, ka.ogg).
     *  Null entries fall back to the synthesized sounds; re-loading unloads the previous set. */
    fun loadSeOverride(don: File?, kat: File?, balloon: File?, combo: File?, comboVoices: List<Pair<Int, File>> = emptyList()) {
        val sp = soundPool ?: return
        val sameFiles = don == skinDonFile && kat == skinKatFile &&
            balloon == skinBalloonFile && combo == skinComboFile && comboVoices.map { it.second } == skinComboVoiceFiles
        if (sameFiles) return
        (skinComboVoices.map { it.second } + skinComboId).forEach { if (it != 0) sp.unload(it) }
        skinDonFile = don; skinKatFile = kat; skinBalloonFile = balloon; skinComboFile = combo
        skinDonId = don?.let { sp.load(it.absolutePath, 1) } ?: 0
        skinKatId = kat?.let { sp.load(it.absolutePath, 1) } ?: 0
        skinBalloonId = balloon?.let { sp.load(it.absolutePath, 1) } ?: 0
        skinComboId = combo?.let { sp.load(it.absolutePath, 1) } ?: 0
        skinComboVoices = comboVoices
            .map { (n, f) -> n to sp.load(f.absolutePath, 1) }
            .sortedBy { it.first }
        skinComboVoiceFiles = comboVoices.map { it.second }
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
            don && big -> if (skinDonId != 0) skinDonId else bigDonId
            don -> if (skinDonId != 0) skinDonId else donId
            else -> if (skinKatId != 0) skinKatId else katId
        }
        sp.play(id, seVol, seVol, 1, 0, 1f)
    }

    fun playBalloonSe() {
        val sp = soundPool ?: return
        val id = if (skinBalloonId != 0) skinBalloonId else balloonId
        sp.play(id, seVol, seVol, 1, 0, 1f)
    }

    /** Combo milestone chime; independently volume-controlled (Daijiro コンボ音量).
     *  Numbered skin voices (Characters/<char>/Sounds/Combo/<n>.ogg) play the largest
     *  threshold at or below the combo; a single skin file or the synth is the fallback. */
    fun playComboSe(comboCount: Int) {
        val sp = soundPool ?: return
        val voiceThreshold = comboVoiceFor(comboCount, skinComboVoices.map { it.first })
        val voiceId = voiceThreshold?.let { threshold -> skinComboVoices.firstOrNull { it.first == threshold }?.second }
        val id = when {
            voiceId != null && voiceId != 0 -> voiceId
            skinComboId != 0 -> skinComboId
            else -> comboId
        }
        sp.play(id, comboVol, comboVol, 1, 0, 1f)
    }

    private var comboVol = 1.0f

    private fun synthCombo(): ShortArray {
        val sr = 44100
        val len = (sr * 0.12).toInt()
        val out = ShortArray(len)
        for (i in 0 until len) {
            val t = i.toDouble() / sr
            val freq = if (t < 0.05) 880.0 else 1320.0
            val env = Math.exp(-t * 26)
            val v = Math.sin(2 * Math.PI * freq * t) * env
            out[i] = (v * 26000).toInt().toShort()
        }
        return out
    }

    // ---- song ----

    /** Prepare the song audio. Returns false when the audio cannot be played. */
    fun prepareSong(ref: SongLibrary.AudioRef?, speed: Float): Boolean {
        releaseSong()
        lastPrepareFailure = null
        this.speed = speed.coerceIn(0.5f, 2.0f)
        if (ref == null) {
            lastPrepareFailure = AudioPrepareFailure.MISSING_SOURCE
            return false
        }
        var mp: MediaPlayer? = null
        try {
            val mediaPlayer = MediaPlayer()
            mp = mediaPlayer
            mediaPlayer.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build()
            )
            when (ref) {
                is SongLibrary.AudioRef.PathRef -> mediaPlayer.setDataSource(ref.path)
                is SongLibrary.AudioRef.UriRef -> mediaPlayer.setDataSource(context, ref.docUri)
            }
            mediaPlayer.prepare()
            if (this.speed != 1.0f) {
                val p = mediaPlayer.playbackParams
                p.speed = this.speed
                mediaPlayer.playbackParams = p
            }
            mediaPlayer.setVolume(songVol, songVol)
            mediaPlayer.setOnCompletionListener {
                playing = false
                songTimeAtStart = try { it.duration.toDouble() } catch (e: Exception) { songTimeAtStart }
            }
            val generation = playbackGeneration
            mediaPlayer.setOnErrorListener { _, _, _ ->
                reportPlaybackFailure(generation)
                true
            }
            player = mediaPlayer
            mp = null
            prepared = true
            return true
        } catch (e: Exception) {
            try { mp?.release() } catch (ignored: Exception) {}
            prepared = false
            lastPrepareFailure = AudioPrepareFailure.DECODE_FAILED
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
        } catch (e: Exception) {
            reportPlaybackFailure()
        }
    }

    /** Current song time in ms, smoothed against MediaPlayer position. */
    fun songTime(): Double {
        if (!playing) return songTimeAtStart
        val mp = player ?: return songTimeAtStart
        val real = SystemClock.elapsedRealtime()
        var t = songTimeAtStart + (real - startRealMs) * speed
        if (lastMpPosReal + 2000 < real) {
            // currentPosition is a binder round-trip per call; only poll it at
            // the drift-correction cadence instead of every frame.
            val pos = try { mp.currentPosition } catch (e: Exception) {
                reportPlaybackFailure()
                lastMpPos
            }
            // currentPosition is already the absolute media timeline position,
            // including a seek/resume offset; do not add songTimeAtStart again.
            mediaClockCorrection(t, pos)?.let { correction ->
                songTimeAtStart += correction
                t = songTimeAtStart + (real - startRealMs) * speed
            }
            lastMpPos = pos
            lastMpPosReal = real
        }
        // Shift the chart clock behind the heard audio by the output latency
        // (real-time latency maps to media-time latency/speed).
        return (t - outputLatencyMs * speed).coerceAtLeast(songTimeAtStart)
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
                lastMpPos = try { player?.currentPosition ?: lastMpPos } catch (e: Exception) { lastMpPos }
                lastMpPosReal = startRealMs
                player?.start()
                playing = true
            } catch (e: Exception) {
                reportPlaybackFailure()
            }
        }
    }

    fun releaseSong() {
        playbackGeneration++
        playbackFailureReported = false
        try { player?.release() } catch (e: Exception) {}
        player = null
        prepared = false
        playing = false
    }

    fun setSongVolume(percent: Int) {
        songVol = percent.coerceIn(0, 100) / 100f
        try {
            player?.setVolume(songVol, songVol)
        } catch (e: Exception) {}
    }

    fun release() {
        releaseSong()
        soundPool?.release()
        soundPool = null
    }
}
