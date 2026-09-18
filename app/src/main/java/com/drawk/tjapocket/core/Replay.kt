package com.drawk.tjapocket.core

import java.security.MessageDigest

/** One drum input in a replay, expressed on the same timeline as the chart. */
data class ReplayEvent(
    val timeMs: Double,
    val don: Boolean,
    /** 0 = P1, 1 = P2. */
    val player: Int = 0
)

/** A replay is tied to the exact chart shape that produced it. */
data class ReplayTape(
    val fingerprint: String,
    val events: List<ReplayEvent>
)

/** Stable chart identity used to reject a replay recorded against an older chart. */
fun TjaCourse.replayFingerprint(): String {
    val digest = MessageDigest.getInstance("SHA-256")
    val body = StringBuilder()

    fun append(value: Any?) {
        body.append(value?.toString() ?: "<null>").append('|')
    }

    fun appendNotes(notes: List<TjaNote>) {
        notes.forEach { note ->
            append(note.timeMs.toBits())
            append(note.endTimeMs.toBits())
            append(note.type.name)
            append(note.balloonHits)
            append(note.branch)
            append(note.measureIndex)
        }
        append(";")
    }

    append(course.index)
    append(course.label)
    append(level)
    append(scoreMode)
    append(bpm.toBits())
    append(chartEndTimeMs.toBits())
    append(gaugeType.name)
    append(boomRule.name)
    append(boomRuleValue.toBits())
    appendNotes(notes)
    branchSegments.forEach { segment ->
        segment.forEach(::appendNotes)
        append("/")
    }
    digest.update(body.toString().toByteArray(Charsets.UTF_8))
    return digest.digest().joinToString("") { byte -> "%02x".format(byte.toInt() and 0xff) }
}
