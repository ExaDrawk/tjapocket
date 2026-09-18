package com.drawk.tjapocket.data

import android.content.Context
import com.drawk.tjapocket.core.PlayResult
import com.drawk.tjapocket.core.ReplayEvent
import com.drawk.tjapocket.core.ReplayTape
import com.drawk.tjapocket.core.TjaCourse
import com.drawk.tjapocket.core.replayFingerprint
import java.net.URLDecoder
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import kotlin.math.roundToInt

/** Pure JSON bookkeeping for best-play records, testable without Android. */
object BestRecords {
    private data class Record(val score: Int, val fullCombo: Boolean, val allPerfect: Boolean)

    fun best(json: String, key: String): Int? =
        runCatching { Json.readRecords(json)[key]?.score }
            .getOrNull()?.takeIf { it >= 0 }

    /** Merges a play into [json]; returns updated json and whether the score is a new best. */
    fun record(json: String, key: String, score: Int, fullCombo: Boolean, allPerfect: Boolean): Pair<String, Boolean> {
        val records = runCatching { Json.readRecords(json) }.getOrElse { linkedMapOf() }
        val prev = records[key]
        val isNewBest = prev == null || score > prev.score
        val merged = Record(
            score = if (isNewBest) score else prev!!.score,
            fullCombo = fullCombo || (prev?.fullCombo ?: false),
            allPerfect = allPerfect || (prev?.allPerfect ?: false)
        )
        if (!isNewBest && merged == prev) return json to false
        records[key] = merged
        return Json.writeRecords(records) to isNewBest
    }

    /** Practice runs are intentionally side-effect free. */
    fun recordIfAllowed(
        json: String,
        key: String,
        score: Int,
        fullCombo: Boolean,
        allPerfect: Boolean,
        practiceMode: Boolean
    ): Pair<String, Boolean> = if (practiceMode) {
        json to false
    } else {
        record(json, key, score, fullCombo, allPerfect)
    }

    private object Json {
        fun readRecords(text: String): LinkedHashMap<String, Record> = Reader(text).readRecords()

        fun writeRecords(records: Map<String, Record>): String = buildString {
            append('{')
            records.entries.forEachIndexed { index, (key, value) ->
                if (index > 0) append(',')
                append(quote(key))
                append(":{\"score\":")
                append(value.score)
                append(",\"fc\":")
                append(value.fullCombo)
                append(",\"ap\":")
                append(value.allPerfect)
                append('}')
            }
            append('}')
        }

        private fun quote(value: String): String = buildString {
            append('"')
            for (ch in value) {
                when (ch) {
                    '\\' -> append("\\\\")
                    '"' -> append("\\\"")
                    '\b' -> append("\\b")
                    '\u000C' -> append("\\f")
                    '\n' -> append("\\n")
                    '\r' -> append("\\r")
                    '\t' -> append("\\t")
                    else -> if (ch.code < 0x20) {
                        append("\\u%04x".format(ch.code))
                    } else {
                        append(ch)
                    }
                }
            }
            append('"')
        }

        private class Reader(private val text: String) {
            private var index = 0

            fun readRecords(): LinkedHashMap<String, Record> {
                skipWhitespace()
                expect('{')
                val out = linkedMapOf<String, Record>()
                skipWhitespace()
                if (peek('}')) {
                    index++
                    finish()
                    return out
                }
                while (true) {
                    val key = readString()
                    skipWhitespace()
                    expect(':')
                    skipWhitespace()
                    if (peek('{')) out[key] = readRecord() else skipValue()
                    skipWhitespace()
                    when {
                        peek('}') -> {
                            index++
                            finish()
                            return out
                        }
                        peek(',') -> index++
                        else -> fail()
                    }
                    skipWhitespace()
                }
            }

            private fun readRecord(): Record {
                expect('{')
                var score = 0
                var fullCombo = false
                var allPerfect = false
                skipWhitespace()
                if (peek('}')) {
                    index++
                    return Record(score, fullCombo, allPerfect)
                }
                while (true) {
                    val key = readString()
                    skipWhitespace()
                    expect(':')
                    skipWhitespace()
                    when (key) {
                        "score" -> score = readToken().toIntOrNull() ?: 0
                        "fc" -> fullCombo = readBoolean()
                        "ap" -> allPerfect = readBoolean()
                        else -> skipValue()
                    }
                    skipWhitespace()
                    when {
                        peek('}') -> {
                            index++
                            return Record(score, fullCombo, allPerfect)
                        }
                        peek(',') -> index++
                        else -> fail()
                    }
                    skipWhitespace()
                }
            }

            private fun readBoolean(): Boolean = when (readToken()) {
                "true" -> true
                "false" -> false
                else -> fail()
            }

            private fun skipValue() {
                skipWhitespace()
                when {
                    peek('"') -> readString()
                    peek('{') -> {
                        index++
                        skipObject()
                    }
                    peek('[') -> {
                        index++
                        skipArray()
                    }
                    else -> readToken()
                }
            }

            private fun skipObject() {
                skipWhitespace()
                if (peek('}')) {
                    index++
                    return
                }
                while (true) {
                    readString()
                    skipWhitespace()
                    expect(':')
                    skipValue()
                    skipWhitespace()
                    when {
                        peek('}') -> {
                            index++
                            return
                        }
                        peek(',') -> index++
                        else -> fail()
                    }
                    skipWhitespace()
                }
            }

            private fun skipArray() {
                skipWhitespace()
                if (peek(']')) {
                    index++
                    return
                }
                while (true) {
                    skipValue()
                    skipWhitespace()
                    when {
                        peek(']') -> {
                            index++
                            return
                        }
                        peek(',') -> index++
                        else -> fail()
                    }
                    skipWhitespace()
                }
            }

            private fun readString(): String {
                expect('"')
                val out = StringBuilder()
                while (index < text.length) {
                    when (val ch = text[index++]) {
                        '"' -> return out.toString()
                        '\\' -> when (val escaped = text.getOrNull(index++) ?: fail()) {
                            '"', '\\', '/' -> out.append(escaped)
                            'b' -> out.append('\b')
                            'f' -> out.append('\u000C')
                            'n' -> out.append('\n')
                            'r' -> out.append('\r')
                            't' -> out.append('\t')
                            'u' -> {
                                val hex = text.substring(index, index + 4)
                                out.append(hex.toInt(16).toChar())
                                index += 4
                            }
                            else -> fail()
                        }
                        else -> out.append(ch)
                    }
                }
                fail()
            }

            private fun readToken(): String {
                val start = index
                while (index < text.length && text[index] !in " \t\r\n,]}") index++
                if (start == index) fail()
                return text.substring(start, index)
            }

            private fun skipWhitespace() {
                while (index < text.length && text[index].isWhitespace()) index++
            }

            private fun expect(ch: Char) {
                if (text.getOrNull(index++) != ch) fail()
            }

            private fun peek(ch: Char): Boolean = text.getOrNull(index) == ch

            private fun finish() {
                skipWhitespace()
                if (index != text.length) fail()
            }

            private fun fail(): Nothing = throw IllegalArgumentException("Invalid best-score JSON")
        }
    }
}

/** One completed, non-practice play kept for the local result history. */
private const val P2_KEY_SUFFIX = "#p2"

/** History shown to the user: P1 entries always, P2 (#p2) entries only in 2P mode. */
internal fun historyForDisplay(
    entries: List<PlayHistoryEntry>,
    includeP2: Boolean
): List<PlayHistoryEntry> {
    val filtered = if (includeP2) entries else entries.filter { !it.key.endsWith(P2_KEY_SUFFIX) }
    return filtered.sortedByDescending { it.playedAt }
}

internal fun playHistoryKeyWithoutPlayerSuffix(key: String): String =
    key.removeSuffix(P2_KEY_SUFFIX)

data class PlayHistoryEntry(
    val key: String,
    val score: Int,
    val perfect: Int,
    val good: Int,
    val bad: Int,
    val rolls: Int,
    val mine: Int,
    val mineAvoid: Int,
    val maxCombo: Int,
    val gauge: Double,
    val cleared: Boolean,
    val playedAt: Long
)

/** Bounded local storage for the latest replay of each chart. */
object ReplayRecords {
    const val MAX_ENTRIES = 12
    const val MAX_EVENTS = 30_000
    private const val MAX_LINE_LENGTH = 600_000

    private data class StoredReplay(
        val key: String,
        val tape: ReplayTape
    )

    fun latestFor(text: String, key: String, fingerprint: String): ReplayTape? =
        read(text).firstOrNull { it.key == key && it.tape.fingerprint == fingerprint }?.tape

    fun upsert(text: String, key: String, tape: ReplayTape): String {
        val replacement = StoredReplay(key, tape.copy(events = tape.events.take(MAX_EVENTS)))
        val remaining = read(text).filterNot { it.key == key }.take(MAX_ENTRIES - 1)
        return (listOf(replacement) + remaining).joinToString("\n", transform = ::writeLine)
    }

    private fun read(text: String): List<StoredReplay> = text.lineSequence()
        .filter { it.length in 1..MAX_LINE_LENGTH }
        .mapNotNull(::parseLine)
        .take(MAX_ENTRIES)
        .toList()

    private fun parseLine(line: String): StoredReplay? {
        val fields = line.split('\t')
        if (fields.size != 3) return null
        val key = decode(fields[0])?.takeIf { it.isNotEmpty() } ?: return null
        val fingerprint = decode(fields[1])?.takeIf { it.isNotEmpty() } ?: return null
        val events = if (fields[2].isEmpty()) {
            emptyList()
        } else {
            fields[2].split(';').mapNotNull { token ->
                val pair = token.split(':', limit = 2)
                if (pair.size != 2) return@mapNotNull null
                val time = pair[0].toDoubleOrNull()?.takeIf { it.isFinite() } ?: return@mapNotNull null
                val don = when (pair[1]) {
                    "D" -> true
                    "K" -> false
                    else -> return@mapNotNull null
                }
                ReplayEvent(time, don)
            }.takeIf { parsed -> parsed.size == fields[2].count { it == ';' } + 1 }
                ?: return null
        }
        if (events.size > MAX_EVENTS) return null
        return StoredReplay(key, ReplayTape(fingerprint, events))
    }

    private fun writeLine(value: StoredReplay): String = listOf(
        encode(value.key),
        encode(value.tape.fingerprint),
        value.tape.events.take(MAX_EVENTS).joinToString(";") {
            "${it.timeMs}:${if (it.don) 'D' else 'K'}"
        }
    ).joinToString("\t")

    private fun encode(value: String): String = URLEncoder.encode(value, StandardCharsets.UTF_8.name())

    private fun decode(value: String): String? = runCatching {
        URLDecoder.decode(value, StandardCharsets.UTF_8.name())
    }.getOrNull()
}

/** Bounded, dependency-free persistence for the local play history. */
object PlayHistoryRecords {
    const val MAX_ENTRIES = 50
    private const val FIELD_COUNT = 12

    fun read(text: String): List<PlayHistoryEntry> = text.lineSequence()
        .mapNotNull(::parseLine)
        .take(MAX_ENTRIES)
        .toList()

    fun latestFor(text: String, key: String): PlayHistoryEntry? =
        read(text).firstOrNull { it.key == key }

    fun append(text: String, entry: PlayHistoryEntry): String = write(
        (listOf(entry) + read(text)).take(MAX_ENTRIES)
    )

    fun appendIfAllowed(text: String, entry: PlayHistoryEntry, practiceMode: Boolean): String =
        if (practiceMode) text else append(text, entry)

    private fun parseLine(line: String): PlayHistoryEntry? {
        if (line.isBlank()) return null
        val fields = line.split('\t')
        if (fields.size != FIELD_COUNT) return null
        val cleared = when (fields[11]) {
            "1" -> true
            "0" -> false
            else -> return null
        }
        val numericFields = listOf(fields[0]) + fields.subList(2, 11)
        val values = numericFields.map { it.toLongOrNull() ?: return null }
        if (values.any { it < 0L }) return null
        val gaugeMilli = values[9]
        if (gaugeMilli > 100_000L) return null
        val key = runCatching {
            URLDecoder.decode(fields[1], StandardCharsets.UTF_8.name())
        }.getOrNull()?.takeIf { it.isNotEmpty() } ?: return null
        return PlayHistoryEntry(
            key = key,
            score = values[1].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            perfect = values[2].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            good = values[3].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            bad = values[4].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            rolls = values[5].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            mine = values[6].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            mineAvoid = values[7].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            maxCombo = values[8].coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            gauge = gaugeMilli / 1000.0,
            cleared = cleared,
            playedAt = values[0]
        )
    }

    private fun write(entries: List<PlayHistoryEntry>): String = entries.joinToString("\n") { entry ->
        listOf(
            entry.playedAt.coerceAtLeast(0L),
            URLEncoder.encode(entry.key, StandardCharsets.UTF_8.name()),
            entry.score.coerceAtLeast(0),
            entry.perfect.coerceAtLeast(0),
            entry.good.coerceAtLeast(0),
            entry.bad.coerceAtLeast(0),
            entry.rolls.coerceAtLeast(0),
            entry.mine.coerceAtLeast(0),
            entry.mineAvoid.coerceAtLeast(0),
            entry.maxCombo.coerceAtLeast(0),
            (entry.gauge.coerceIn(0.0, 100.0) * 1000.0).roundToInt(),
            if (entry.cleared) 1 else 0
        ).joinToString("\t")
    }
}

/** Per-song+course best records kept in one JSON preference. */
class ScoreStore(context: Context) {
    private val sp = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)

    fun best(songId: String, courseIndex: Int, keySuffix: String = ""): Int? =
        BestRecords.best(sp.getString("bestScores", null) ?: "{}", key(songId, courseIndex) + keySuffix)

    /** Records the play; returns true when [score] is a new best for the course.
     *  [keySuffix] namespaces per-player entries (e.g. "#p2" for the 2P side). */
    fun record(
        songId: String,
        courseIndex: Int,
        score: Int,
        fullCombo: Boolean,
        allPerfect: Boolean,
        practiceMode: Boolean = false,
        keySuffix: String = ""
    ): Boolean {
        val key = key(songId, courseIndex) + keySuffix
        val current = sp.getString("bestScores", null) ?: "{}"
        val (updated, isBest) = BestRecords.recordIfAllowed(
            current, key, score, fullCombo, allPerfect, practiceMode
        )
        if (updated != current) sp.edit().putString("bestScores", updated).apply()
        return isBest
    }

    fun history(limit: Int = PlayHistoryRecords.MAX_ENTRIES, includeP2: Boolean = false): List<PlayHistoryEntry> =
        historyForDisplay(
            PlayHistoryRecords.read(sp.getString("playHistory", "") ?: ""),
            includeP2
        ).take(limit.coerceIn(0, PlayHistoryRecords.MAX_ENTRIES))

    fun latestAttempt(songId: String, courseIndex: Int): PlayHistoryEntry? =
        PlayHistoryRecords.latestFor(
            sp.getString("playHistory", "") ?: "",
            key(songId, courseIndex)
        )

    fun latestReplay(songId: String, courseIndex: Int, course: TjaCourse): ReplayTape? =
        ReplayRecords.latestFor(
            sp.getString("replays", "") ?: "",
            key(songId, courseIndex),
            course.replayFingerprint()
        )

    fun recordReplay(songId: String, courseIndex: Int, course: TjaCourse, events: List<ReplayEvent>) {
        val current = sp.getString("replays", "") ?: ""
        val updated = ReplayRecords.upsert(
            current,
            key(songId, courseIndex),
            ReplayTape(course.replayFingerprint(), events)
        )
        if (updated != current) sp.edit().putString("replays", updated).apply()
    }

    /** Adds one completed play; practice runs intentionally leave history untouched. */
    fun recordAttempt(
        songId: String,
        courseIndex: Int,
        result: PlayResult,
        playedAt: Long = System.currentTimeMillis(),
        practiceMode: Boolean = false,
        keySuffix: String = ""
    ) {
        val current = sp.getString("playHistory", "") ?: ""
        val updated = PlayHistoryRecords.appendIfAllowed(
            current,
            PlayHistoryEntry(
                key = key(songId, courseIndex) + keySuffix,
                score = result.score,
                perfect = result.perfect,
                good = result.good,
                bad = result.bad,
                rolls = result.rollHits,
                mine = result.mine,
                mineAvoid = result.mineAvoid,
                maxCombo = result.maxCombo,
                gauge = result.gauge,
                cleared = result.cleared,
                playedAt = playedAt
            ),
            practiceMode
        )
        if (updated != current) sp.edit().putString("playHistory", updated).apply()
    }

    private fun key(songId: String, courseIndex: Int) = "$songId#$courseIndex"
}
