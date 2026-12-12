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

    @Test fun resumePositionsRoundTripBesideBookmarks() {
        val state = NativeTrainingMarkers.TrainingState(
            bookmarks = mapOf(0 to listOf(4, 1), 3 to listOf(2, 5)),
            resume = mapOf(3 to 12345.5, 0 to 900.0),
        )
        val restored = NativeTrainingMarkers.parseState(NativeTrainingMarkers.encode(state))
        assertEquals(listOf(1, 4), restored.bookmarks[0])
        assertEquals(listOf(2, 5), restored.bookmarks[3])
        assertEquals(900.0, restored.resume[0]!!, 0.0)
        assertEquals(12345.5, restored.resume[3]!!, 0.0)
    }

    @Test fun legacyBookmarkOnlySidecarStillLoads() {
        val restored = NativeTrainingMarkers.parseState("[TjaPocketTraining]\ncourse_3=1,6\n")
        assertEquals(listOf(1, 6), restored.bookmarks[3])
        assertEquals(emptyMap<Int, Double>(), restored.resume)
    }

    @Test fun rejectsInvalidResumePositions() {
        for (value in listOf("nope", "-1", "1e30", "")) {
            assertThrows(IllegalArgumentException::class.java) {
                NativeTrainingMarkers.parseState("[TjaPocketTraining]\nresume_3=$value\n")
            }
        }
        assertThrows(IllegalArgumentException::class.java) {
            NativeTrainingMarkers.parseState("[TjaPocketTraining]\nresume_7=1000\n")
        }
        assertThrows(IllegalArgumentException::class.java) {
            NativeTrainingMarkers.parseState("[TjaPocketTraining]\nresume_3=1000\nresume_3=2000\n")
        }
    }
}
