package com.drawk.tjapocket

import com.drawk.tjapocket.native.gameplayAudioBufferFrames
import com.drawk.tjapocket.native.gameplayAudioWriteFrames
import com.drawk.tjapocket.native.gameplayAudioSinkBufferFrames
import org.junit.Assert.assertEquals
import org.junit.Test

class AudioLatencyTest {
    @Test
    fun bufferKeepsTwoWholeBurstsSoPixelSinkDoesNotStarve() {
        assertEquals(384, gameplayAudioBufferFrames(192, 1024, 128))
        assertEquals(256, gameplayAudioBufferFrames(64, 1024, 128))
        val pixelWrite = gameplayAudioWriteFrames(240, 192)
        assertEquals(240, pixelWrite)
        assertEquals(480, gameplayAudioBufferFrames(240, 2886, pixelWrite))
        assertEquals(192, gameplayAudioWriteFrames(64, 192))
        assertEquals(192, gameplayAudioWriteFrames(null, 192))
        assertEquals(192, gameplayAudioWriteFrames(Int.MAX_VALUE, 192))
    }

    @Test
    fun missingBurstSizeFallsBackToPlatformMinimum() {
        assertEquals(1024, gameplayAudioBufferFrames(null, 1024, 128))
        assertEquals(256, gameplayAudioBufferFrames(0, 128, 128))
    }
    @Test
    fun normalMixerUsesPlatformMinimumEvenWhenFastBurstIsAdvertised() {
        assertEquals(4104, gameplayAudioSinkBufferFrames(480, 4104, false))
        assertEquals(480, gameplayAudioSinkBufferFrames(480, 4104, true))
        assertEquals(480, gameplayAudioSinkBufferFrames(480, 256, false))
    }
}
