package com.drawk.tjapocket.native

import java.io.File
import java.io.IOException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class NativeChartFileTest {
    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun readsTheSelectedChartBytes() {
        val chart = folder.newFile("song.tja").apply { writeText("TITLE:Song\n#START\n1111,\n#END\n") }

        val read = readSelectedChart(chart.path)

        assertTrue(read is ChartFileRead.Loaded)
        assertArrayEquals(chart.readBytes(), (read as ChartFileRead.Loaded).bytes)
    }

    @Test
    fun missingSelectedChartIsAFailureNotAnEmptyChart() {
        val missing = File(folder.root, "missing.tja")

        val read = readSelectedChart(missing.path)

        assertTrue(read is ChartFileRead.Unreadable)
        read as ChartFileRead.Unreadable
        assertEquals(missing.path, read.path)
        assertTrue(read.cause is java.io.FileNotFoundException)
    }

    @Test
    fun emptySelectedChartIsAFailure() {
        val empty = folder.newFile("empty.tja")

        val read = readSelectedChart(empty.path)

        assertTrue(read is ChartFileRead.Unreadable)
        assertEquals("chart file is empty", (read as ChartFileRead.Unreadable).cause?.message)
    }

    @Test
    fun readerErrorIsKeptAsTheCause() {
        val error = IOException("EIO")

        val read = readSelectedChart("unused.tja") { throw error }

        assertTrue(read is ChartFileRead.Unreadable)
        assertSame(error, (read as ChartFileRead.Unreadable).cause)
    }

    @Test
    fun failureNeverFallsBackToAnotherFile() {
        // A bench chart next to the selected one must not be used when the selected chart is unreadable.
        folder.newFile("bench.tja").writeText("TITLE:Bench\n#START\n1111,\n#END\n")
        val selected = File(folder.root, "selected.tja")

        val read = readSelectedChart(selected.path)

        assertTrue(read is ChartFileRead.Unreadable)
        assertNull((read as? ChartFileRead.Loaded)?.bytes)
    }
}
