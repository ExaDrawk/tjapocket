package com.drawk.tjapocket.native

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Handler
import android.os.Looper
import android.os.Process
import com.drawk.tjapocket.BuildConfig
import java.util.concurrent.atomic.AtomicBoolean
import android.annotation.SuppressLint

/** Platform PCM sink. All menu/preview timing and mixing are owned by Rust. */
internal class NativeMenuAudioPlayer private constructor(context: Context) {
    private val preferencesContext = context.applicationContext
    private val audioManager = context.applicationContext.getSystemService(AudioManager::class.java)
    private var requestedHandle = 0L
    @Volatile private var playback: Playback? = null
    private val attributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_GAME)
        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
    private val focusListener = AudioManager.OnAudioFocusChangeListener { focus ->
        // Marshal lifecycle changes to the Activity's main thread on all API levels.
        Handler(Looper.getMainLooper()).post {
            when (focus) {
                AudioManager.AUDIOFOCUS_GAIN -> if (requestedHandle != 0L) startPlayback(requestedHandle)
                AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> playback?.track?.setVolume(0.2f)
                else -> stopPlayback()
            }
        }
    }
    private val focusRequest = if (android.os.Build.VERSION.SDK_INT >= 26) {
        android.media.AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(attributes).setOnAudioFocusChangeListener(focusListener).build()
    } else null

    fun refreshSettings(handle: Long) {
        if (handle != 0L) NativeBridge.nativeMenuAudioSettings(handle,
            NativePlayerPreferences.music(preferencesContext)/100f,
            NativePlayerPreferences.effects(preferencesContext)/100f,
            PlayOptionPreferences.options(preferencesContext).split(',')[12] != "0")
    }

    @Suppress("DEPRECATION")
    fun resume(handle: Long) {
        refreshSettings(handle)
        if (handle == 0L || (requestedHandle == handle && playback?.running?.get() == true)) return
        pause()
        requestedHandle = handle
        val focus = if (android.os.Build.VERSION.SDK_INT >= 26) {
            audioManager.requestAudioFocus(checkNotNull(focusRequest))
        } else audioManager.requestAudioFocus(focusListener, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
        if (focus == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) startPlayback(handle)
    }

    @Suppress("DEPRECATION")
    fun pause() {
        requestedHandle = 0L
        stopPlayback()
        if (android.os.Build.VERSION.SDK_INT >= 26) {
            audioManager.abandonAudioFocusRequest(checkNotNull(focusRequest))
        } else audioManager.abandonAudioFocus(focusListener)
    }

    fun flushPendingAudio() {
        playback?.flushPending?.set(true)
    }

    private fun stopPlayback() {
        val previous = playback ?: return
        playback = null
        previous.running.set(false)
        // Unblock a pending WRITE_BLOCKING. The worker owns release().
        runCatching { previous.track?.pause(); previous.track?.flush(); previous.track?.stop() }
    }

    private fun startPlayback(handle: Long) {
        playback?.takeIf { it.running.get() }?.let { it.track?.setVolume(1f); return }
        val current = Playback()
        playback = current
        Thread({
            var track: AudioTrack? = null
            try {
                Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
                val minimum = AudioTrack.getMinBufferSize(RATE, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
                check(minimum > 0) { "Menu AudioTrack buffer unavailable: $minimum" }
                track = AudioTrack.Builder().setAudioAttributes(attributes)
                    .setAudioFormat(AudioFormat.Builder().setSampleRate(RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT).build())
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .setBufferSizeInBytes(maxOf(minimum, BLOCK_FRAMES * 4 * 2)).build()
                current.track = track
                if (!current.running.get()) return@Thread
                track.play()
                if (BuildConfig.DEBUG) android.util.Log.i("TjaMenuAudio", "start owner=$handle rate=$RATE buffer=$minimum")
                val pcm = ShortArray(BLOCK_FRAMES * 2)
                val diagnostics = LongArray(14)
                var frames = 0L
                var audibleSamples = 0L
                var nextDiagnostic = RATE.toLong() * 2
                while (current.running.get()) {
                    if (current.flushPending.getAndSet(false)) {
                        track.pause()
                        track.flush()
                        if (!current.running.get()) break
                        track.play()
                    }
                    if (!NativeBridge.nativeMenuAudioFill(handle, pcm)) break
                    var offset = 0
                    while (offset < pcm.size && current.running.get()) {
                        val written = track.write(pcm, offset, pcm.size - offset, AudioTrack.WRITE_BLOCKING)
                        check(written > 0) { "Menu AudioTrack write failed: $written" }
                        offset += written
                    }
                    frames += offset / 2
                    if (BuildConfig.DEBUG) {
                        audibleSamples += pcm.count { it != 0.toShort() }
                        if (frames >= nextDiagnostic) {
                            NativeBridge.nativeMenuAudioDiag(handle, diagnostics)
                            android.util.Log.i("TjaMenuAudio", "owner=$handle frames=$frames nonzero=$audibleSamples head=${track.playbackHeadPosition} native=${diagnostics.joinToString(",")}")
                            nextDiagnostic += RATE * 2
                        }
                    }
                }
            } catch (error: Exception) {
                if (current.running.get()) android.util.Log.w("TjaMenuAudio", "PCM sink failed", error)
            } finally {
                current.running.set(false)
                current.track = null
                runCatching { track?.stop(); track?.release() }
                if (BuildConfig.DEBUG) android.util.Log.i("TjaMenuAudio", "stop owner=$handle")
            }
        }, "tja-menu-audio").start()
    }

    private class Playback {
        val running = AtomicBoolean(true)
        val flushPending = AtomicBoolean(false)
        @Volatile var track: AudioTrack? = null
    }

    companion object {
        // The shared instance keeps only the application context, never an Activity.
        @SuppressLint("StaticFieldLeak")
        @Volatile private var shared: NativeMenuAudioPlayer? = null

        fun shared(context: Context): NativeMenuAudioPlayer = shared ?: synchronized(this) {
            shared ?: NativeMenuAudioPlayer(context.applicationContext).also { shared = it }
        }

        private const val RATE = 48_000
        private const val BLOCK_FRAMES = 240
    }
}
