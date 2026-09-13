package com.drawk.tjapocket.core

import java.nio.charset.Charset

/**
 * TJA (.tja) parser.
 *
 * Semantics follow OpenTaiko / TJAPlayer3:
 *  - note time = musical position - OFFSET*1000 (OFFSET in seconds, positive = audio lead-in)
 *  - measure divided evenly over its note characters; embedded mid-measure commands
 *    rebase the clock (BPM/SCROLL take effect from that fraction)
 *  - branch segments: three parallel clocks (#N/#E/#M or old round-robin), resynced at #BRANCHEND
 *  - unknown commands / malformed values are tolerated (never crash a whole song)
 */
object TjaParser {

    class ParseException(message: String, val lineNo: Int) : Exception("$message (line $lineNo)")

    /** Decode raw bytes: strict UTF-8 first, then Shift_JIS, then GBK. */
    fun decode(bytes: ByteArray): String {
        if (bytes.size >= 3 && bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() && bytes[2] == 0xBF.toByte()) {
            return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
        }
        try {
            val dec = Charsets.UTF_8.newDecoder()
                .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
            return dec.decode(java.nio.ByteBuffer.wrap(bytes)).toString()
        } catch (e: Exception) {}
        try { return String(bytes, Charset.forName("Shift_JIS")) } catch (e: Exception) {}
        return try { String(bytes, Charset.forName("GBK")) } catch (e: Exception) { String(bytes, Charsets.UTF_8) }
    }

    // ---- per-stream clock ----
    private class Clock(var bpm: Double, var scroll: Float) {
        var num = 4; var den = 4
        var measureStartMs = 0.0
        var delayMs = 0.0
        var measureStartScroll = 0.0
        var delayScroll = 0.0
        var measureFraction = 1.0
        var charIdx = 0; var charCount = 1
        var barVisible = true
        var scrollY = 0.0f
        var scrollMode = ScrollMode.NORMAL
        var gogo = false
        var suddenShowMs = Double.POSITIVE_INFINITY
        var suddenMoveMs = Double.POSITIVE_INFINITY
        fun measureDur(): Double = 4.0 * num / den * 60000.0 / bpm
        fun noteTime(): Double = measureStartMs + delayMs +
            (charIdx.toDouble() / charCount) * measureDur() * measureFraction
        /** OpenTaiko's BM/HB cursor: sixteen units per 4/4 measure. */
        fun measureScrollDur(): Double = 16.0 * num / den
        fun scrollPosition(): Double = measureStartScroll + delayScroll +
            (charIdx.toDouble() / charCount) * measureScrollDur() * measureFraction
        fun fraction(): Double = charIdx.toDouble() / charCount
        fun copy(): Clock {
            val c = Clock(bpm, scroll)
            c.num = num; c.den = den; c.measureStartMs = measureStartMs; c.delayMs = delayMs
            c.measureStartScroll = measureStartScroll; c.delayScroll = delayScroll
            c.measureFraction = measureFraction
            c.charIdx = charIdx; c.charCount = charCount; c.barVisible = barVisible
            c.scrollY = scrollY; c.scrollMode = scrollMode; c.gogo = gogo
            c.suddenShowMs = suddenShowMs; c.suddenMoveMs = suddenMoveMs
            return c
        }
    }

    private class RawNote(val type: NoteType, var timeMs: Double, val branch: Int, val measure: Int) {
        var balloonHits = 5; var endTimeMs = -1.0; var scroll = 1.0f
        var scrollY = 0.0f; var scrollMode = ScrollMode.NORMAL; var scrollPosition = 0.0
        var sudden = false; var jp = false; var hb = false; var bpm = 120.0
        var suddenShowMs = Double.POSITIVE_INFINITY; var suddenMoveMs = Double.POSITIVE_INFINITY
        var gogo = false; var id = 0
    }

    private class Seg {
        val notes = ArrayList<RawNote>()
        val bars = ArrayList<TjaBar>()
    }

    private data class Range(val start: Double, var end: Double)

    fun parse(text: String, sourcePath: String): TjaSong {
        val lines = text.removePrefix("\uFEFF").lines()

        var title = ""; var subtitle = ""; var bpm = 120.0; var wave: String? = null
        var offsetMs = 0.0; var demoStart: Double? = null; var genre: String? = null

        var course = CourseId.parse("3"); var level = 0
        var scoreInit = -1; var scoreDiff = -1; var scoreMode = -1
        var balloonsCommon = ArrayList<Int>()
        var balloonsBranch = arrayOf(ArrayList<Int>(), ArrayList<Int>(), ArrayList<Int>())
        var defaultScoreInit = -1; var defaultScoreDiff = -1; var defaultScoreMode = -1
        var defaultBalloonsCommon = ArrayList<Int>()
        var defaultBalloonsBranch = arrayOf(ArrayList<Int>(), ArrayList<Int>(), ArrayList<Int>())
        var sawCourseHeader = false

        fun resetCourseHeaders() {
            level = 0
            scoreInit = defaultScoreInit
            scoreDiff = defaultScoreDiff
            scoreMode = defaultScoreMode
            balloonsCommon = ArrayList(defaultBalloonsCommon)
            balloonsBranch = Array(3) { i -> ArrayList(defaultBalloonsBranch[i]) }
        }

        fun selectCourse(raw: String) {
            course = CourseId.parse(raw)
            resetCourseHeaders()
            sawCourseHeader = true
        }

        fun setScoreInit(value: Int) {
            scoreInit = value
            if (!sawCourseHeader) defaultScoreInit = value
        }

        fun setScoreDiff(value: Int) {
            scoreDiff = value
            if (!sawCourseHeader) defaultScoreDiff = value
        }

        fun setScoreMode(value: Int) {
            scoreMode = value
            if (!sawCourseHeader) defaultScoreMode = value
        }

        fun setBalloons(value: List<Int>) {
            balloonsCommon = ArrayList(value)
            if (!sawCourseHeader) defaultBalloonsCommon = ArrayList(value)
        }

        fun setBranchBalloons(branch: Int, value: List<Int>) {
            balloonsBranch[branch] = ArrayList(value)
            if (!sawCourseHeader) defaultBalloonsBranch[branch] = ArrayList(value)
        }

        val courses = ArrayList<TjaCourse>()
        var inCourse = false

        var clocks = arrayOf(Clock(bpm, 1f), Clock(bpm, 1f), Clock(bpm, 1f))
        var common = Seg()
        var branchSegs = ArrayList<Array<Seg?>>()
        var branchPoints = ArrayList<BranchPoint>()
        var segEndTimes = ArrayList<Double>()
        var branchTarget = -1
        var roundRobin = 0
        var inBranchBlock = false
        var branchStyle = 0 // 0 = undecided, 1 = #N/#E/#M markers, 2 = old round-robin
        var condType = "p"; var condN = 0; var condE = 0; var condLess = false
        var balloonIdx = intArrayOf(0, 0, 0, 0)
        var gogo = ArrayList<Range>(); var sudden = ArrayList<Range>()
        var jp = ArrayList<Range>(); var hb = ArrayList<Range>()
        var sectionTimes = ArrayList<Double>()
        var gogoOpen = -1; var suddenOpen = false; var jpOpen = false; var hbOpen = false
         var hbMode = false
         var openRolls = HashMap<Int, RawNote>()
         var measureIdx = 0
         var nextNoteId = 1
         val jposScrolls = ArrayList<JPosScroll>()
         var closeBranch: (() -> Unit)? = null

        fun resetCourseState(bpmVal: Double) {
            clocks = arrayOf(Clock(bpmVal, 1f), Clock(bpmVal, 1f), Clock(bpmVal, 1f))
            common = Seg(); branchSegs = ArrayList(); branchPoints = ArrayList(); segEndTimes = ArrayList()
            branchTarget = -1; roundRobin = 0; inBranchBlock = false; branchStyle = 0
            balloonIdx = intArrayOf(0, 0, 0, 0)
            gogo = ArrayList(); sudden = ArrayList(); jp = ArrayList(); hb = ArrayList()
            sectionTimes = ArrayList()
            gogoOpen = -1; suddenOpen = false; jpOpen = false; hbOpen = false
             hbMode = false
             openRolls = HashMap(); measureIdx = 0; nextNoteId = 1
             jposScrolls.clear()
        }
        resetCourseState(bpm)

        fun curTime(): Double {
            val idx = if (branchTarget in 0..2) branchTarget else 0
            return clocks[idx].noteTime()
        }

        fun curScrollPosition(): Double {
            val idx = if (branchTarget in 0..2) branchTarget else 0
            return clocks[idx].scrollPosition()
        }

        fun clockIdxs(): IntArray = if (branchTarget < 0) intArrayOf(0, 1, 2) else intArrayOf(branchTarget)

        fun segFor(ci: Int): Seg {
            if (branchTarget < 0) return common
            val arr = branchSegs.lastOrNull() ?: return common
            return arr[ci] ?: common
        }

        fun rebaseAtCursor(c: Clock) {
            val remaining = (c.charCount - c.charIdx).coerceAtLeast(1)
            val fraction = c.fraction()
            c.measureStartMs += fraction * c.measureDur() * c.measureFraction
            c.measureStartScroll += fraction * c.measureScrollDur() * c.measureFraction
            c.measureFraction *= (1.0 - fraction).coerceAtLeast(0.0)
            c.charIdx = 0
            c.charCount = remaining
        }

        fun applyCommand(cmd: String, arg: String, midMeasure: Boolean) {
            val idxs = clockIdxs()
            when (cmd.uppercase()) {
                "BPMCHANGE", "BPM" -> {
                    val v = firstNumber(arg)
                    if (v != null && v.isFinite() && v > 0) {
                        for (i in idxs) {
                            val c = clocks[i]
                            if (midMeasure && c.charIdx > 0 && c.charIdx < c.charCount) rebaseAtCursor(c)
                            c.bpm = v
                        }
                    }
                }
                "MEASURE" -> {
                    val parts = normalizeWhitespace(arg).split("/")
                    val n = parts.getOrNull(0)?.trim()?.toDoubleOrNull()?.toInt()
                    val d = parts.getOrNull(1)?.trim()?.toDoubleOrNull()?.toInt()
                    if (n != null && d != null && n > 0 && d > 0) for (i in idxs) {
                        val c = clocks[i]
                        if (midMeasure && c.charIdx > 0 && c.charIdx < c.charCount) rebaseAtCursor(c)
                        c.num = n; c.den = d
                    }
                }
                "SCROLL" -> {
                    val (x, y) = complexNumber(arg)
                    if (x.isFinite() && y.isFinite()) for (i in idxs) {
                        clocks[i].scroll = x.toFloat()
                        clocks[i].scrollY = y.toFloat()
                    }
                }
                "DELAY" -> {
                    val v = firstNumber(arg)
                    if (v != null && v.isFinite()) for (i in idxs) {
                        clocks[i].delayMs += v * 1000.0
                        clocks[i].delayScroll += v * 1000.0 * clocks[i].bpm / 15000.0
                    }
                }
                "GOGOSTART" -> {
                    for (i in idxs) clocks[i].gogo = true
                    gogoOpen = gogo.size; gogo.add(Range(curTime(), -1.0))
                }
                "GOGOEND" -> {
                    for (i in idxs) clocks[i].gogo = false
                    if (gogoOpen >= 0) { gogo[gogoOpen].end = curTime(); gogoOpen = -1 }
                }
                "BARLINE", "BARLINEON" -> for (i in idxs) clocks[i].barVisible = true
                "BARLINEOFF" -> for (i in idxs) clocks[i].barVisible = false
                "SUDDEN" -> {
                    val values = allNumbers(arg)
                    if (values.size >= 2) for (i in idxs) {
                        clocks[i].suddenShowMs = values[0] * 1000.0
                        clocks[i].suddenMoveMs = values[1] * 1000.0
                    }
                    suddenOpen = true; sudden.add(Range(curTime(), -1.0))
                }
                "JPOSSCROLL" -> {
                    val parts = normalizeWhitespace(arg).split(Regex("\\s+"))
                    val duration = parts.getOrNull(0)?.toDoubleOrNull()
                    val (dx, dy) = complexNumber(parts.getOrNull(1) ?: "")
                    val direction = parts.getOrNull(2)?.toIntOrNull() ?: 0
                    if (duration != null && duration.isFinite() && dx.isFinite() && dy.isFinite()) {
                        val sign = if (direction == 0) -1.0 else 1.0
                        jposScrolls.add(JPosScroll(
                            timeMs = curTime(), moveDurationMs = duration.coerceAtLeast(0.0) * 1000.0,
                            deltaX = (dx * sign).toFloat(), deltaY = (dy * sign).toFloat(), direction = direction
                        ))
                    }
                }
                "NMSCROLL" -> {
                    for (i in idxs) clocks[i].scrollMode = ScrollMode.NORMAL
                    if (hbOpen) { hb.last().end = curTime(); hbOpen = false }
                }
                "BMSCROLL" -> {
                    for (i in idxs) clocks[i].scrollMode = ScrollMode.BM
                    if (hbOpen) { hb.last().end = curTime(); hbOpen = false }
                }
                "HBSCROLL" -> {
                    for (i in idxs) clocks[i].scrollMode = ScrollMode.HB
                    hbMode = true
                    if (!hbOpen) { hbOpen = true; hb.add(Range(curTime(), -1.0)) }
                }
                "NORM" -> {
                    if (suddenOpen) { sudden.last().end = curTime(); suddenOpen = false }
                    if (hbOpen) { hb.last().end = curTime(); hbOpen = false }
                    hbMode = false
                    for (i in idxs) {
                        clocks[i].scrollMode = ScrollMode.NORMAL
                        clocks[i].suddenShowMs = Double.POSITIVE_INFINITY
                        clocks[i].suddenMoveMs = Double.POSITIVE_INFINITY
                    }
                }
            }
        }

        fun inRanges(list: List<Range>, t: Double): Boolean =
            list.any { t >= it.start && (it.end < 0 || t <= it.end) }

        fun balloonListFor(branch: Int): List<Int> = when (branch) {
            0 -> balloonsBranch[0]; 1 -> balloonsBranch[1]; 2 -> balloonsBranch[2]; else -> balloonsCommon
        }

        // ---- buffered note feeding: a measure ends ONLY at ',' and may span lines ----
        val noteBuffer = StringBuilder()
        var pendingEmbedded = ArrayList<Triple<Int, String, String>>()

        fun flushMeasure() {
            val chars = noteBuffer.toString().replace(",", "")
            val embedded = pendingEmbedded
            if (chars.isEmpty() && embedded.isEmpty()) {
                // empty measure line: bar only
            }
            val idxs = clockIdxs()
            for (ci in idxs) {
                clocks[ci].charIdx = 0
                clocks[ci].charCount = maxOf(1, chars.length)
                clocks[ci].measureFraction = 1.0
            }

            // content is emitted ONCE (common seg or the targeted branch seg);
            // all common clocks advance in sync so branch clocks stay aligned
            val emitClock = if (branchTarget < 0) 0 else branchTarget
            val emitSeg = segFor(emitClock)

            // emit bar line at measure start
            val emitClockC = clocks[emitClock]
            emitSeg.bars.add(TjaBar(
                timeMs = emitClockC.measureStartMs + emitClockC.delayMs,
                visible = emitClockC.barVisible,
                branch = branchTarget,
                scrollPosition = emitClockC.scrollPosition(),
                scrollMode = emitClockC.scrollMode
            ))

            var embIdx = 0
            fun runEmbeddedUpTo(pos: Int) {
                while (embIdx < embedded.size && embedded[embIdx].first <= pos) {
                    val (p, cm, ar) = embedded[embIdx++]
                    if (cm.equals("SECTION", true)) sectionTimes.add(curTime())
                    else applyCommand(cm, ar, midMeasure = p > 0 && p < chars.length)
                }
            }

            for ((idx, ch) in chars.withIndex()) {
                runEmbeddedUpTo(idx)
                val c = clocks[emitClock]
                if (ch == '8') {
                    openRolls.remove(emitClock)?.let { if (it.endTimeMs < 0) it.endTimeMs = c.noteTime() }
                } else {
                    val type = noteTypeFor(ch)
                    if (type != null) {
                        val rn = RawNote(type, c.noteTime(), branchTarget, measureIdx)
                        rn.scroll = c.scroll
                        rn.scrollY = c.scrollY
                        rn.scrollMode = c.scrollMode
                        rn.scrollPosition = c.scrollPosition()
                        rn.bpm = c.bpm
                        rn.sudden = suddenOpen || c.suddenShowMs.isFinite() || inRanges(sudden, rn.timeMs)
                        rn.jp = jpOpen || inRanges(jp, rn.timeMs)
                        rn.hb = c.scrollMode == ScrollMode.HB || hbMode || hbOpen || inRanges(hb, rn.timeMs)
                        rn.suddenShowMs = c.suddenShowMs
                        rn.suddenMoveMs = c.suddenMoveMs
                        rn.gogo = c.gogo
                        rn.id = nextNoteId++
                        if (type == NoteType.BALLOON || type == NoteType.KUSUDAMA) {
                            openRolls[emitClock]?.let { prev -> if (prev.endTimeMs < 0) prev.endTimeMs = c.noteTime() }
                            val list = balloonListFor(branchTarget)
                            val bi = balloonIdx[branchTarget + 1].coerceAtMost(maxOf(0, list.size - 1))
                            rn.balloonHits = if (list.isEmpty()) 5 else list[bi]
                            balloonIdx[branchTarget + 1]++
                            openRolls[emitClock] = rn
                        } else if (type.isRoll) {
                            openRolls[emitClock]?.let { prev -> if (prev.endTimeMs < 0) prev.endTimeMs = c.noteTime() }
                            openRolls[emitClock] = rn
                        }
                        emitSeg.notes.add(rn)
                    }
                }
                // advance char position on every clock (content only on emitClock)
                for (ci in idxs) clocks[ci].charIdx++
            }
            runEmbeddedUpTo(chars.length - 1)
            for (ci in idxs) {
                val c = clocks[ci]
                c.measureStartMs += c.measureDur() * c.measureFraction
                c.measureStartScroll += c.measureScrollDur() * c.measureFraction
                c.charIdx = 0
                c.charCount = 1
                c.measureFraction = 1.0
            }
            // A command immediately before the comma belongs to the next cursor.
            runEmbeddedUpTo(chars.length)
            measureIdx++
            noteBuffer.setLength(0)
            pendingEmbedded = ArrayList()
            if (inBranchBlock && branchStyle == 2) {
                roundRobin = (roundRobin + 1) % 3
                branchTarget = -1
            }
        }

        fun feedNoteText(text: String) {
            var i = 0
            while (i < text.length) {
                val ch = text[i]
                if (ch == '#') {
                    var j = i + 1
                    while (j < text.length && text[j] != '#' && text[j] != ',') j++
                    val body = normalizeWhitespace(text.substring(i + 1, j))
                    val sp = body.indexOfFirst { it.isWhitespace() }
                    val cmd = (if (sp < 0) body else body.substring(0, sp)).uppercase()
                    val arg = (if (sp < 0) "" else body.substring(sp + 1)).trim()
                    if (noteBuffer.isEmpty()) applyCommand(cmd, arg, midMeasure = false)
                    else pendingEmbedded.add(Triple(noteBuffer.length, cmd, arg))
                    i = j
                } else {
                    if (!ch.isWhitespace()) noteBuffer.append(ch.uppercaseChar())
                    if (ch == ',') flushMeasure()
                    i++
                }
            }
        }

        fun finishCourse() {
            if (!inCourse) return
            if (inBranchBlock && branchSegs.isNotEmpty()) closeBranch?.invoke()
            val t = curTime()
            for ((clockIndex, n) in openRolls) if (n.endTimeMs < 0) {
                n.endTimeMs = maxOf(n.timeMs, clocks[clockIndex].noteTime())
            }
            if (gogoOpen >= 0) { gogo[gogoOpen].end = t; gogoOpen = -1 }
            if (suddenOpen) { sudden.lastOrNull()?.end = t; suddenOpen = false }
            if (jpOpen) { jp.lastOrNull()?.end = t; jpOpen = false }
            if (hbOpen) { hb.lastOrNull()?.end = t; hbOpen = false }

            // OFFSET: audio lead-in; positive OFFSET = notes earlier relative to audio start
            val shift = -offsetMs

            fun conv(rn: RawNote) = TjaNote(
                timeMs = rn.timeMs + shift,
                type = rn.type,
                balloonHits = rn.balloonHits,
                endTimeMs = (if (rn.endTimeMs < 0) rn.timeMs else rn.endTimeMs) + shift,
                measureIndex = rn.measure,
                branch = rn.branch,
                scroll = rn.scroll,
                sudden = rn.sudden,
                jp = rn.jp,
                hb = rn.hb,
                bpm = rn.bpm,
                scrollY = rn.scrollY,
                scrollMode = rn.scrollMode,
                scrollPosition = rn.scrollPosition,
                suddenShowMs = rn.suddenShowMs,
                suddenMoveMs = rn.suddenMoveMs,
                gogo = rn.gogo,
                id = rn.id
            )
            val commonNotes = common.notes.sortedBy { it.timeMs }.map { conv(it) }
            val branchSegments: List<List<List<TjaNote>>> = branchSegs.map { arr ->
                (0..2).map { b -> (arr[b]?.notes ?: emptyList()).sortedBy { it.timeMs }.map { conv(it) } }
            }
            val branchNotes: List<List<TjaNote>> = if (branchSegs.isEmpty()) emptyList() else (0..2).map { b ->
                branchSegments.flatMap { seg -> seg[b] }
            }
            val barsOut = ArrayList(common.bars)
            for (arr in branchSegs) for (s in arr) if (s != null) barsOut.addAll(s.bars)
            barsOut.sortBy { it.timeMs }
            val barsShifted = barsOut.map {
                it.copy(timeMs = it.timeMs + shift)
            }

            val hasBranch = branchSegs.isEmpty().not()
            val points = branchPoints.map { bp -> bp.copy(timeMs = bp.timeMs + shift) }
            courses.add(TjaCourse(
                course = course, level = level,
                notes = commonNotes, branchSegments = branchSegments, branchNotes = branchNotes,
                bars = barsShifted,
                branchPoints = points,
                scoreInit = if (scoreInit >= 0) scoreInit else 300,
                scoreDiff = if (scoreDiff >= 0) scoreDiff else 120,
                scoreMode = if (scoreMode >= 0) scoreMode else 1,
                hasBranch = hasBranch, segmentEndTimes = segEndTimes.map { it + shift },
                gogoRanges = gogo.map { it.start + shift to (if (it.end < 0) t else it.end) + shift },
                jpRanges = jp.map { it.start + shift to (if (it.end < 0) t else it.end) + shift },
                hbRanges = hb.map { it.start + shift to (if (it.end < 0) t else it.end) + shift },
                sectionTimes = sectionTimes.map { it + shift },
                jposScrolls = jposScrolls.map { it.copy(timeMs = it.timeMs + shift) },
                chartEndTimeMs = t + shift
            ))
            inCourse = false
        }

        fun startBranch(arg: String) {
            val parts = normalizeWhitespace(arg).split(Regex("[,\\s]+"))
            val rawCond = parts.firstOrNull()?.lowercase() ?: "p"
            condType = when (rawCond.removePrefix("l").ifEmpty { "p" }) {
                "pp" -> "c"  // percent-perfect is the practical equivalent in this engine
                "rb" -> "b"  // balloon-hit branch condition
                else -> rawCond.removePrefix("l").ifEmpty { "p" }
            }
            condLess = rawCond.startsWith("l") || parts.getOrNull(3)?.equals("l", true) == true
            condN = parts.getOrNull(1)?.toDoubleOrNull()?.toInt() ?: 0
            condE = parts.getOrNull(2)?.toDoubleOrNull()?.toInt() ?: 0
            inBranchBlock = true; roundRobin = 0; branchStyle = 0
            branchSegs.add(arrayOfNulls(3))
            branchPoints.add(BranchPoint(curTime(), condType, condN, condE, condLess, branchSegs.size - 1))
        }

        fun endBranch() {
            val endIdx = if (branchTarget in 0..2) branchTarget
            else clocks.indices.maxByOrNull { clocks[it].noteTime() } ?: 0
            val endClock = clocks[endIdx]
            inBranchBlock = false
            branchTarget = -1
            if (branchSegs.isNotEmpty()) {
                clocks[0] = endClock.copy(); clocks[1] = endClock.copy(); clocks[2] = endClock.copy()
                segEndTimes.add(endClock.noteTime())
            }
        }
        closeBranch = ::endBranch

        var lastCommandBpmFallback = 0.0

        val timingCommands = setOf("SUDDEN", "JPOSSCROLL", "NMSCROLL", "BMSCROLL", "HBSCROLL", "NORM",
            "GOGOSTART", "GOGOEND", "SCROLL", "DELAY", "BPMCHANGE", "MEASURE", "BARLINE",
            "BARLINEON", "BARLINEOFF", "SECTION")

        for ((lineNo, rawLine) in lines.withIndex()) {
            val line = normalizeWhitespace(rawLine.substringBefore("//"))
            if (line.isEmpty()) continue

            if (line.startsWith("#")) {
                val body = normalizeWhitespace(line.substring(1))
                val sp = body.indexOfFirst { it.isWhitespace() }
                val cmd = (if (sp < 0) body else body.substring(0, sp)).uppercase()
                val arg = if (sp < 0) "" else body.substring(sp + 1).trim()
                if (inCourse && noteBuffer.isNotEmpty() && cmd in timingCommands) {
                    // command between comma-less measure fragments: applies mid-measure
                    feedNoteText(line)
                    continue
                }
                when (cmd) {
                    "START" -> {
                        if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                        resetCourseState(if (bpm > 0) bpm else 120.0)
                        inCourse = true
                    }
                    "END" -> { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                    "SECTION" -> if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); sectionTimes.add(curTime()) }
                    "COURSE" -> {
                        if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                        selectCourse(arg)
                    }
                    "LEVEL" -> firstNumber(arg)?.toInt()?.let { level = it }
                    "SCOREMODE" -> firstNumber(arg)?.toInt()?.let(::setScoreMode)
                    "SCOREINIT" -> firstInt(arg)?.let(::setScoreInit)
                    "SCOREDIFF" -> firstInt(arg)?.let(::setScoreDiff)
                    "BALLOON" -> setBalloons(arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONNOR" -> setBranchBalloons(0, arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONEXP" -> setBranchBalloons(1, arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONMAS" -> setBranchBalloons(2, arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BRANCHSTART" -> if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); startBranch(arg) }
                    "BRANCHEND" -> if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); endBranch() }
                    "N" -> if (inBranchBlock && branchSegs.isNotEmpty()) { if (noteBuffer.isNotEmpty()) flushMeasure(); branchTarget = 0; branchStyle = 1; if (branchSegs.last()[0] == null) branchSegs.last()[0] = Seg() }
                    "E" -> if (inBranchBlock && branchSegs.isNotEmpty()) { if (noteBuffer.isNotEmpty()) flushMeasure(); branchTarget = 1; branchStyle = 1; if (branchSegs.last()[1] == null) branchSegs.last()[1] = Seg() }
                    "M" -> if (inBranchBlock && branchSegs.isNotEmpty()) { if (noteBuffer.isNotEmpty()) flushMeasure(); branchTarget = 2; branchStyle = 1; if (branchSegs.last()[2] == null) branchSegs.last()[2] = Seg() }
                    in timingCommands -> if (inCourse) applyCommand(cmd, arg, midMeasure = false)
                    // unknown commands are ignored on purpose
                }
                continue
            }

            val colon = line.indexOf(':')
            if (colon > 0 && !looksLikeMeasure(line)) {
                val key = line.substring(0, colon).trim().uppercase()
                val value = line.substring(colon + 1).trim()
                when (key) {
                    "TITLE" -> title = value
                    "SUBTITLE" -> subtitle = value
                    "BPM" -> bpm = firstNumber(value) ?: 120.0
                    "WAVE" -> wave = value
                    "OFFSET" -> offsetMs = (firstNumber(value) ?: 0.0) * 1000.0
                    "DEMOSTART" -> demoStart = (firstNumber(value) ?: 0.0) * 1000.0
                    "GENRE" -> genre = value
                    "COURSE" -> {
                        if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                        selectCourse(value)
                    }
                    "LEVEL" -> firstNumber(value)?.toInt()?.let { level = it }
                    "SCOREMODE" -> firstNumber(value)?.toInt()?.let(::setScoreMode)
                    "SCOREINIT" -> firstInt(value)?.let(::setScoreInit)
                    "SCOREDIFF" -> firstInt(value)?.let(::setScoreDiff)
                    "BALLOON" -> setBalloons(value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONNOR" -> setBranchBalloons(0, value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONEXP" -> setBranchBalloons(1, value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONMAS" -> setBranchBalloons(2, value.split(",").mapNotNull { it.trim().toIntOrNull() })
                }
                continue
            }

            if (!inCourse) continue

            val isMeasure = line.contains(",") || looksLikeMeasure(line)
            if (!isMeasure) continue

            if (inBranchBlock && branchSegs.isNotEmpty()) {
                if (branchStyle == 0) branchStyle = 2
                if (branchStyle == 2) {
                    branchTarget = roundRobin
                    if (branchSegs.last()[roundRobin] == null) branchSegs.last()[roundRobin] = Seg()
                    feedNoteText(line) // round-robin advance happens at flush
                } else {
                    feedNoteText(line)
                }
            } else {
                feedNoteText(line)
            }
        }
        if (inCourse && noteBuffer.isNotEmpty()) flushMeasure()
        finishCourse()

        if (courses.isEmpty()) throw ParseException("no playable course found", 0)

        return TjaSong(
            title = title.ifEmpty { sourcePath.substringAfterLast('/').substringAfterLast('\\') },
            subtitle = subtitle, bpm = bpm, wave = wave, offsetMs = offsetMs,
            demoStartMs = demoStart, genre = genre, courses = courses, sourcePath = sourcePath
        )
    }

    private fun usesMarkers(arr: Array<Seg?>): Boolean = arr.any { it != null }

    private fun firstInt(arg: String): Int? =
        normalizeWhitespace(arg).split(",", "，").firstOrNull()?.let(::firstNumber)?.toInt()

    private fun normalizeWhitespace(value: String): String =
        value.replace('\u3000', ' ').trim()

    /** TJA values may carry trailing mode text or complex-scroll suffixes. */
    private fun firstNumber(value: String): Double? = NUMBER_REGEX.find(value)?.value?.toDoubleOrNull()

    private fun allNumbers(value: String): List<Double> = NUMBER_REGEX.findAll(value)
        .mapNotNull { it.value.toDoubleOrNull() }
        .toList()

    private fun complexNumber(value: String): Pair<Double, Double> {
        val token = normalizeWhitespace(value).split(Regex("\\s+"))
            .firstOrNull { it.isNotEmpty() } ?: return Double.NaN to Double.NaN
        if (!token.contains('i', true)) return (firstNumber(token) ?: Double.NaN) to 0.0
        val body = token.replace("i", "", ignoreCase = true)
        var split = -1
        for (i in 1 until body.length) {
            if (body[i] == '+' || body[i] == '-') { split = i; break }
        }
        if (split < 0) return 0.0 to (body.toDoubleOrNull() ?: Double.NaN)
        val real = body.substring(0, split).toDoubleOrNull() ?: Double.NaN
        val imaginary = body.substring(split).toDoubleOrNull() ?: Double.NaN
        return real to imaginary
    }

    private fun looksLikeMeasure(line: String): Boolean {
        val t = normalizeWhitespace(line)
        if (t.isEmpty() || t.contains(':')) return false
        return t.all { it.uppercaseChar() in "0123456789ABCDEFGHIJKW#," || it.isWhitespace() }
    }

    private fun noteTypeFor(ch: Char): NoteType? = when (ch) {
        '1' -> NoteType.DON
        '2' -> NoteType.KAT
        '3' -> NoteType.DON_BIG
        '4' -> NoteType.KAT_BIG
        '5' -> NoteType.ROLL
        '6' -> NoteType.ROLL_BIG
        '7' -> NoteType.BALLOON
        '9' -> NoteType.KUSUDAMA
        'A' -> NoteType.DON_HAND
        'B' -> NoteType.KAT_HAND
        'C' -> NoteType.MINE
        'D' -> NoteType.FUSE_ROLL
        'F', 'K', 'W' -> NoteType.ADLIB
        'G' -> NoteType.KADON
        'H' -> NoteType.ROLL_CLAP
        'I' -> NoteType.ROLL_KAT
        else -> null // '0', unknown chars → treated as gap
    }

    private val NUMBER_REGEX = Regex("[-+]?(?:\\d+(?:\\.\\d*)?|\\.\\d+)(?:[eE][-+]?\\d+)?")
}
