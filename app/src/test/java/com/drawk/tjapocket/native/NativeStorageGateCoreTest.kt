package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException

class NativeStorageGateCoreTest {
    @get:Rule val folder = TemporaryFolder()

    private val logs = mutableListOf<Pair<String, Throwable>>()
    private val gate = NativeStorageGateCore { message, cause -> logs += message to cause }

    /** 通常のファイルの下にはフォルダを作れない。実際の保存先の書き込み失敗と同じ条件。 */
    private fun unwritableRoot(): File {
        val blocker = folder.newFile("not-a-directory")
        return File(blocker, "System").also { check(it.mkdirs()) { "Failed to create directory for $it" } }
    }

    @Test fun requireReturnsTheRootWhenPreparationWorks() {
        val root = folder.newFolder("root")

        assertEquals(root, gate.require { root })
        assertTrue(logs.isEmpty())
    }

    @Test fun requireTurnsARealWriteFailureIntoUnavailableWithoutCrashing() {
        val error = assertThrows(NativeStorageUnavailable::class.java) {
            gate.require { unwritableRoot() }
        }

        assertTrue(error.cause is IllegalStateException)
        assertEquals(1, logs.size)
        assertEquals(NativeStorageGateCore.MESSAGE, logs.single().first)
        assertSame(error.cause, logs.single().second)
    }

    @Test fun aContinuingFailureIsLoggedOnlyOnce() {
        repeat(3) {
            assertThrows(NativeStorageUnavailable::class.java) { gate.require { throw IOException("no space") } }
        }

        assertEquals(1, logs.size)
    }

    @Test fun aSuccessEndsTheFailureSoTheNextFailureIsLoggedAgain() {
        assertThrows(NativeStorageUnavailable::class.java) { gate.require { throw IOException("no space") } }
        gate.require { folder.newFolder("ok") }
        assertThrows(NativeStorageUnavailable::class.java) { gate.require { throw IOException("no space") } }

        assertEquals(2, logs.size)
    }

    @Test fun optionalGivesTheFallbackForStorageFailuresAndPassesOtherErrorsThrough() {
        assertEquals("0", gate.optional("0") { throw IOException("Failed to create directory") })
        assertEquals(1, logs.size)

        assertThrows(IllegalArgumentException::class.java) {
            gate.optional("0") { throw IllegalArgumentException("programming error") }
        }
        assertEquals(1, logs.size)
    }

    @Test fun optionalReturnsTheValueWhenStorageWorks() {
        assertEquals(5, gate.optional(0) { 5 })
        assertTrue(logs.isEmpty())
    }

    @Test fun operationReportsStorageFailureWithoutThrowing() {
        assertTrue(gate.operation { throw IllegalStateException("Cannot save selection") })
        assertTrue(!gate.operation { })

        assertEquals(1, logs.size)
        assertThrows(IllegalArgumentException::class.java) {
            gate.operation { throw IllegalArgumentException("bad input") }
        }
    }
}
