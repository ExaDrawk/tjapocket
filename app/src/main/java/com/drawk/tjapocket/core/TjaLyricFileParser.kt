package com.drawk.tjapocket.core

import java.util.Locale

/** Parsers for the external lyric formats accepted by OpenTaiko's CTja. */
object TjaLyricFileParser {
    private val lrcTimestamp = Regex("\\[(\\d{1,3}):(\\d{2})(?:[.:](\\d{1,3}))?\\]")

    /** Returns null for an unsupported or malformed file, otherwise its lyric events. */
    fun parse(fileName: String, text: String): List<TjaLyric>? = when {
        fileName.lowercase(Locale.ROOT).endsWith(".lrc") -> parseLrc(text)
        fileName.lowercase(Locale.ROOT).endsWith(".vtt") -> parseVtt(text)
        else -> null
    }

    private fun parseLrc(text: String): List<TjaLyric> {
        val events = ArrayList<TjaLyric>()
        for (line in text.removePrefix("\uFEFF").lineSequence()) {
            val matches = lrcTimestamp.findAll(line)
            var consumed = 0
            val times = ArrayList<Double>()
            for (match in matches) {
                if (match.range.first != consumed && line.substring(consumed, match.range.first).isNotBlank()) break
                consumed = match.range.last + 1
                val minutes = match.groupValues[1].toLongOrNull() ?: continue
                val seconds = match.groupValues[2].toLongOrNull() ?: continue
                if (seconds !in 0..59) continue
                val fraction = match.groupValues[3]
                val fractionMs = when (fraction.length) {
                    0 -> 0L
                    1 -> fraction.toLong() * 100L
                    2 -> fraction.toLong() * 10L
                    else -> fraction.take(3).toLong()
                }
                times += minutes * 60_000L + seconds * 1_000L + fractionMs.toDouble()
            }
            if (times.isEmpty()) continue
            val value = cleanText(line.substring(consumed).trim())
            times.forEach { time -> events += TjaLyric(time, value) }
        }
        return events.sortedWith(compareBy<TjaLyric> { it.timeMs }.thenBy { it.text })
    }

    private data class VttCue(val startMs: Double, val endMs: Double, val text: String)

    private fun parseVtt(text: String): List<TjaLyric> {
        val lines = text.removePrefix("\uFEFF").replace("\r\n", "\n").replace('\r', '\n').lines()
        if (lines.firstOrNull()?.trim()?.startsWith("WEBVTT", ignoreCase = true) != true) return emptyList()

        val cues = ArrayList<VttCue>()
        var index = 1
        while (index < lines.size) {
            while (index < lines.size && lines[index].isBlank()) index++
            if (index >= lines.size) break
            if (lines[index].trimStart().startsWith("NOTE ", ignoreCase = true)) {
                while (index < lines.size && lines[index].isNotBlank()) index++
                continue
            }
            var timing = lines[index]
            if (!timing.contains("-->")) {
                index++
                if (index >= lines.size) break
                timing = lines[index]
            }
            val arrow = timing.indexOf("-->")
            if (arrow < 0) {
                index++
                continue
            }
            val start = parseVttTime(timing.substring(0, arrow))
            val end = parseVttTime(timing.substring(arrow + 3).trim().substringBefore(' '))
            index++
            val body = ArrayList<String>()
            while (index < lines.size && lines[index].isNotBlank()) {
                body += lines[index]
                index++
            }
            if (start != null && end != null && end >= start) {
                val value = cleanText(body.joinToString(" ").trim())
                if (value.isNotEmpty()) cues += VttCue(start, end, value)
            }
        }

        val ordered = cues.sortedWith(compareBy<VttCue> { it.startMs }.thenBy { it.text })
        val events = ArrayList<TjaLyric>()
        ordered.forEachIndexed { cueIndex, cue ->
            events += TjaLyric(cue.startMs, cue.text)
            val nextStart = ordered.getOrNull(cueIndex + 1)?.startMs
            if (nextStart == null || cue.endMs < nextStart) events += TjaLyric(cue.endMs, "")
        }
        return events
    }

    private fun parseVttTime(raw: String): Double? {
        val value = raw.trim()
        val parts = value.split(':')
        if (parts.size !in 2..3) return null
        val secondsPart = parts.last().replace(',', '.')
        val seconds = secondsPart.toDoubleOrNull() ?: return null
        if (seconds < 0.0 || seconds >= 60.0) return null
        val minutes = parts[parts.lastIndex - 1].toLongOrNull() ?: return null
        if (minutes !in 0..59) return null
        val hours = if (parts.size == 3) parts[0].toLongOrNull() ?: return null else 0L
        if (hours < 0L) return null
        return (hours * 3_600_000L + minutes * 60_000L) + seconds * 1_000.0
    }

    private fun cleanText(value: String): String = value
        .replace(Regex("<[^>]*>"), "")
        .replace("&amp;", "&", ignoreCase = true)
        .replace("&lt;", "<", ignoreCase = true)
        .replace("&gt;", ">", ignoreCase = true)
        .replace("&quot;", "\"", ignoreCase = true)
        .replace("&#39;", "'", ignoreCase = true)
        .trim()
}
