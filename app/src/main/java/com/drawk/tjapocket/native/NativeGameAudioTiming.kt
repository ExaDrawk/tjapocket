package com.drawk.tjapocket.native

/** Diagnostic estimate for the event's audio-frame timestamp mapping. */
internal fun gameplayAudioWriteFrames(framesPerBurst: Int?, minimumFrames: Int): Int {
    val minimum = minimumFrames.coerceIn(1, 8192)
    val burst = framesPerBurst?.takeIf { it in 1..8192 } ?: return minimum
    return ((minimum + burst - 1) / burst) * burst
}

internal fun gameplayAudioBufferFrames(
    framesPerBurst: Int?,
    minimumBufferFrames: Int,
    writeBlockFrames: Int,
): Int {
    val minimumFrames = writeBlockFrames.coerceAtLeast(1).toLong() * 2
    val preferredFrames = framesPerBurst
        ?.takeIf { it > 0 }
        ?.toLong()
        ?.let { burstFrames -> burstFrames * 2 }
        ?: minimumBufferFrames.coerceAtLeast(1).toLong()
    return maxOf(minimumFrames, preferredFrames).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
}

internal fun gameplayAudioSinkBufferFrames(fastFrames: Int, platformMinimumFrames: Int, lowLatency: Boolean): Int =
    if (lowLatency) fastFrames else maxOf(fastFrames, platformMinimumFrames)

internal fun estimateAudioEventTimeMs(
    playedFrames: Long,
    sampleRate: Int,
    leadInMs: Double,
    eventTimeNanos: Long,
    sampledAtNanos: Long,
): Double {
    if (sampleRate <= 0) return Double.NaN
    val playedMs = playedFrames.toDouble() * 1000.0 / sampleRate
    val eventAgeMs = (sampledAtNanos - eventTimeNanos) / 1_000_000.0
    return playedMs - leadInMs - eventAgeMs
}

internal fun gameplayAudioTimeMs(playedFrames: Long, sampleRate: Int, leadInMs: Double, noteOffsetMs: Int): Float =
    (playedFrames * 1000.0 / sampleRate.coerceAtLeast(1) - leadInMs - noteOffsetMs).toFloat()

internal fun audioEventTimestampNanos(apiLevel: Int, eventTimeMs: Long, eventTimeNanos: Long?): Long =
    if (apiLevel >= 34 && eventTimeNanos != null) eventTimeNanos else eventTimeMs * 1_000_000L
