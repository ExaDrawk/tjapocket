package com.drawk.tjapocket.native

/** JNI surface of the Rust core (rust/tja-app). One gameplay session at a time. */
object NativeBridge {
    init {
        System.loadLibrary("tja_app")
    }

    external fun nativeCreateSession(
        chart: String,
        layoutIni: String,
        bgm: ByteArray,
        don: ByteArray,
        kat: ByteArray,
        skinDir: String,
        autoPlay: Boolean,
        leadInMs: Double
    ): Long

    /** Mixes the next buffer of stereo i16 frames; returns frames produced. */
    external fun nativeFill(handle: Long, out: ShortArray): Int

    /** Playback head from the platform audio output, in frames since start. */
    external fun nativeReportPlayed(handle: Long, playedFrames: Long)

    /** Player hit at the current playhead; returns judge ordinal or -1. */
    external fun nativeTap(handle: Long, don: Boolean): Int

    /** Player hit with MotionEvent.eventTime on the shared monotonic clock. */
    external fun nativeTapAt(handle: Long, don: Boolean, eventTimeMs: Long): Int

    external fun nativeNowMs(handle: Long): Double

    /** Renders one ARGB8888 frame into [pixels] (width*height entries). */
    external fun nativeRender(handle: Long, pixels: IntArray, width: Int, height: Int)

    external fun nativeDiag(handle: Long, out: IntArray)

    /** Final PlayResult packed into 20 longs (gauge as bits, flags as 0/1). */
    external fun nativeResult(handle: Long, out: LongArray)

    external fun nativeEndSeen(handle: Long): Boolean

    external fun nativeSkinError(handle: Long): String?

    external fun nativeDestroy(handle: Long)

    // ---- song select session ----

    external fun nativeCreateSelect(skinDir: String, entries: String): Long
    external fun nativeSelectRender(handle: Long, pixels: IntArray, width: Int, height: Int, nowMs: Double)
    external fun nativeSelectMove(handle: Long, delta: Int)
    external fun nativeSelectDecide(handle: Long): String?
    external fun nativeSelectDestroy(handle: Long)
}
