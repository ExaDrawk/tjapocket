package com.drawk.tjapocket.audio

/** Why a chart could not start its referenced song audio. */
enum class AudioPrepareFailure {
    MISSING_SOURCE,
    DECODE_FAILED
}

internal fun audioFailureDescription(failure: AudioPrepareFailure, wave: String?): String {
    val cleanWave = wave?.trim()?.trim('"', '\'')?.trim()?.takeIf { it.isNotEmpty() }
    return when (failure) {
        AudioPrepareFailure.MISSING_SOURCE -> cleanWave?.let { "音源が見つかりません: $it" }
            ?: "この譜面には音源が指定されていません"
        AudioPrepareFailure.DECODE_FAILED -> cleanWave?.let { "音源を読み込めません: $it" }
            ?: "音源を読み込めません"
    }
}
