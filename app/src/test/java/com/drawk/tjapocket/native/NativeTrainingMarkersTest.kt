package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class NativeTrainingMarkersTest {
    @Test fun coursesRoundTripWithoutLosingOtherMarkers() {
        val original = mapOf(0 to listOf(4, 1, 4), 3 to listOf(2, 5))
        val encoded = NativeTrainingMarkers.encode(original)
        val restored = NativeTrainingMarkers.parse(encoded)
        assertEquals(listOf(1, 4), restored[0])
        assertEquals(listOf(2, 5), restored[3])
        restored[3] = emptyList()
        assertEquals(listOf(1, 4), NativeTrainingMarkers.parse(NativeTrainingMarkers.encode(restored))[0])
    }

    @Test fun rejectsUnknownOrCorruptSidecarsBeforeWriting() {
        assertThrows(IllegalArgumentException::class.java) { NativeTrainingMarkers.parse("[other]\ncourse_3=1\n") }
        assertThrows(IllegalStateException::class.java) { NativeTrainingMarkers.parse("[TjaPocketTraining]\ncourse_3=1,nope\n") }
        assertThrows(IllegalArgumentException::class.java) { NativeTrainingMarkers.parse("[TjaPocketTraining]\ncourse_9=1\n") }
    }
}
