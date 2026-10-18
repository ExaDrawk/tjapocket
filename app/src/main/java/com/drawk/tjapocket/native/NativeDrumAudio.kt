package com.drawk.tjapocket.native

import android.util.Log
import com.drawk.tjapocket.BuildConfig
import java.util.concurrent.atomic.AtomicInteger

/** One native callback stream mixes all hits, independently of the BGM queue. */
internal class NativeDrumAudio private constructor() {
    @Volatile private var closed = false
    private val played = AtomicInteger()
    private val diagnostics = LongArray(8)

    fun dispatch(handle: Long, immediate: Boolean, scratch: FloatArray) {
        if (closed) return
        val count = NativeBridge.nativeProcessDrums(handle, immediate, scratch)
        for (i in 0 until count) {
            val offset = i * 4
            val kind = scratch[offset].toInt()
            val gain = scratch[offset+1].coerceIn(0f,1f)
            val requestedNs = scratch[offset+2].toLong()*1_000_000_000L + scratch[offset+3].toLong()
            val before = System.nanoTime()
            val accepted = !closed && NativeBridge.nativePlayDrum(kind,gain,requestedNs)
            if (!accepted) NativeBridge.nativeDrumFallback(handle,kind,gain)
            if (BuildConfig.DEBUG && played.incrementAndGet() <= 64) {
                val callUs = (System.nanoTime()-before)/1_000
                val dispatchUs = if (requestedNs>0) (before-requestedNs)/1_000 else -1
                Log.i("TjaDrumAudio","kind=$kind accepted=$accepted immediate=$immediate dispatchUs=$dispatchUs callUs=$callUs")
            }
        }
    }
    fun logDiagnostics() {
        if (!BuildConfig.DEBUG || closed) return
        NativeBridge.nativeDrumStreamDiag(diagnostics)
        Log.i("TjaDrumCallback","plays=${diagnostics[0]} meanUs=${diagnostics[1]/diagnostics[0].coerceAtLeast(1)/1000} " +
            "maxUs=${diagnostics[2]/1000} xruns=${diagnostics[3]} burst=${diagnostics[4]} " +
            "buffer=${diagnostics[5]} sharing=${diagnostics[6]} rate=${diagnostics[7]}")
    }
    fun pause() { if (!closed) NativeBridge.nativePauseDrumStream(true) }
    fun resume() { if (!closed) NativeBridge.nativePauseDrumStream(false) }
    fun close() { if (!closed) {closed=true;NativeBridge.nativeStopDrumStream()} }

    companion object {
        fun prepare(handle: Long): NativeDrumAudio? {
            if (!NativeBridge.nativeStartDrumStream(handle)) {
                Log.i("TjaDrumAudio","using PCM mixer: low-latency stream or drum bank unavailable")
                return null
            }
            NativeBridge.nativeExternalDrums(handle,true)
            Log.i("TjaDrumAudio","ready samples=2 backend=AAudio independentBgmQueue=true")
            return NativeDrumAudio()
        }
    }
}
