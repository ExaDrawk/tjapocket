package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException

class NativeStorageNoticeTest {
    @get:Rule val folder = TemporaryFolder()

    private val advice = "空き容量を確認してから、アプリを再起動してください"

    private class Recorder {
        val logs = mutableListOf<Pair<String, Throwable>>()
        val notice = NativeStorageNotice { message, cause -> logs += message to cause }
    }

    @Test fun failedDirectoryCreationIsLoggedAndKeptAsNoticeWithoutThrowing() {
        val recorder = Recorder()
        // 通常のファイルの下にはフォルダを作れない（書けない保存先の再現）。
        val blocker = folder.newFile("not-a-directory")

        val written = recorder.notice.attempt("folder policy (System)", advice) {
            check(File(blocker, "System").mkdirs()) { "Failed to create directory" }
        }

        assertFalse(written)
        assertEquals(advice, recorder.notice.take())
        assertNull(recorder.notice.take())
        assertEquals(1, recorder.logs.size)
        assertEquals("Cannot save folder policy (System)", recorder.logs.single().first)
        assertTrue(recorder.logs.single().second is IllegalStateException)
    }

    @Test fun ioFailureKeepsItsCauseInTheLog() {
        val recorder = Recorder()
        val cause = IOException("Failed to create directory for /storage/emulated/0/Android/data/x/files/System/.tjapocket-folders")

        assertFalse(recorder.notice.attempt("folder policy (System)", advice) { throw cause })

        assertSame(cause, recorder.logs.single().second)
    }

    @Test fun successfulWriteRunsOnceAndLeavesNoNotice() {
        val recorder = Recorder()
        var runs = 0

        assertTrue(recorder.notice.attempt("folder policy (System)", advice) { runs++ })

        assertEquals(1, runs)
        assertNull(recorder.notice.take())
        assertTrue(recorder.logs.isEmpty())
    }

    @Test fun laterAttemptsStillRunAfterAFailure() {
        val recorder = Recorder()
        var secondRan = false

        recorder.notice.attempt("folder policy (Songs)", advice) { throw IOException("no space") }
        assertTrue(recorder.notice.attempt("folder policy (System)", advice) { secondRan = true })

        assertTrue(secondRan)
        assertEquals(advice, recorder.notice.take())
    }
}
