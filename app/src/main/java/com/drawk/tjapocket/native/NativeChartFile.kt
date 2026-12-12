package com.drawk.tjapocket.native

import java.io.File

/**
 * Result of reading the chart the player selected. A selected chart that cannot be read is a failure:
 * it is never replaced by an empty chart or by another file (a debug bench chart, for example).
 */
internal sealed interface ChartFileRead {
    class Loaded(val bytes: ByteArray) : ChartFileRead

    class Unreadable(val path: String, val cause: Throwable?) : ChartFileRead
}

internal fun readSelectedChart(path: String, reader: (File) -> ByteArray = { it.readBytes() }): ChartFileRead =
    try {
        val bytes = reader(File(path))
        if (bytes.isEmpty()) {
            ChartFileRead.Unreadable(path, IllegalStateException("chart file is empty"))
        } else {
            ChartFileRead.Loaded(bytes)
        }
    } catch (error: Exception) {
        ChartFileRead.Unreadable(path, error)
    }
