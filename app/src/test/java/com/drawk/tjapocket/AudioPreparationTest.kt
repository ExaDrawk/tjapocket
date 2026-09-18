package com.drawk.tjapocket

import com.drawk.tjapocket.audio.AudioPrepareFailure
import com.drawk.tjapocket.audio.audioFailureDescription
import org.junit.Assert.assertEquals
import org.junit.Test

class AudioPreparationTest {
    @Test fun missingReferencedAudioExplainsTheWaveName() {
        assertEquals(
            "音源が見つかりません: song.ogg",
            audioFailureDescription(AudioPrepareFailure.MISSING_SOURCE, " \"song.ogg\" ")
        )
    }

    @Test fun missingWaveHeaderIsActionable() {
        assertEquals(
            "この譜面には音源が指定されていません",
            audioFailureDescription(AudioPrepareFailure.MISSING_SOURCE, "  ")
        )
    }

    @Test fun decodeFailureIsDifferentFromMissingFile() {
        assertEquals(
            "音源を読み込めません: broken.ogg",
            audioFailureDescription(AudioPrepareFailure.DECODE_FAILED, "broken.ogg")
        )
    }
}
