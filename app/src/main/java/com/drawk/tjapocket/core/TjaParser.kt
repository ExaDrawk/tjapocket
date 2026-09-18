package com.drawk.tjapocket.core

import java.nio.charset.Charset
import java.util.Locale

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
        var measureElapsedMs = 0.0
        var measureElapsedScroll = 0.0
        var charIdx = 0; var charCount = 1
        var barVisible = true
        var scrollY = 0.0f
        var scrollMode = ScrollMode.NORMAL
        var scrollDirection = 0
        var gogo = false
        var suddenShowMs = Double.POSITIVE_INFINITY
        var suddenMoveMs = Double.POSITIVE_INFINITY
        fun measureDur(): Double = 4.0 * num / den * 60000.0 / bpm
        /** OpenTaiko advances one character with the BPM/measure active at that character. */
        fun noteTime(): Double = measureStartMs + delayMs + measureElapsedMs
        /** OpenTaiko's BM/HB cursor: sixteen units per 4/4 measure. */
        fun measureScrollDur(): Double = 16.0 * num / den
        fun scrollPosition(): Double = measureStartScroll + delayScroll + measureElapsedScroll
        fun fraction(): Double = charIdx.toDouble() / charCount
        fun copy(): Clock {
            val c = Clock(bpm, scroll)
            c.num = num; c.den = den; c.measureStartMs = measureStartMs; c.delayMs = delayMs
            c.measureStartScroll = measureStartScroll; c.delayScroll = delayScroll
            c.measureElapsedMs = measureElapsedMs; c.measureElapsedScroll = measureElapsedScroll
            c.charIdx = charIdx; c.charCount = charCount; c.barVisible = barVisible
            c.scrollY = scrollY; c.scrollMode = scrollMode; c.gogo = gogo
            c.scrollDirection = scrollDirection
            c.suddenShowMs = suddenShowMs; c.suddenMoveMs = suddenMoveMs
            return c
        }
    }

    private class RawNote(val type: NoteType, var timeMs: Double, val branch: Int, val measure: Int) {
        var balloonHits = 5; var endTimeMs = -1.0; var scroll = 1.0f
        var scrollY = 0.0f; var scrollMode = ScrollMode.NORMAL; var scrollPosition = 0.0
        var sudden = false; var jp = false; var hb = false; var bpm = 120.0
        var suddenShowMs = Double.POSITIVE_INFINITY; var suddenMoveMs = Double.POSITIVE_INFINITY
        var gogo = false; var fixedSenote: Int? = null; var partnerNote = false
        var scrollDirection = 0; var id = 0
    }

    private class Seg {
        val notes = ArrayList<RawNote>()
        val bars = ArrayList<TjaBar>()
    }

    private data class Range(
        val start: Double,
        var end: Double,
        val branch: Int = -1,
        val segmentIndex: Int = -1
    )

    /**
     * Parse a TJA and, when supplied, the external lyric files named by
     * `LYRICS:`/`LYRICFILE:`.  File I/O stays outside the core parser so the
     * same semantics work for local files and SAF documents.
     */
    fun parse(
        text: String,
        sourcePath: String,
        externalLyricTexts: Map<String, String> = emptyMap()
    ): TjaSong {
        val lines = text.removePrefix("\uFEFF").lines()

        val externalLyrics = lyricFileReferences(text)
            .mapNotNull { reference ->
                val normalized = reference.replace('\\', '/').trimStart('/').lowercase(Locale.ROOT)
                val content = externalLyricTexts.entries.firstOrNull { (name, _) ->
                    name.replace('\\', '/').trimStart('/').lowercase(Locale.ROOT) == normalized ||
                        name.substringAfterLast('/').lowercase(Locale.ROOT) == normalized.substringAfterLast('/')
                }?.value ?: return@mapNotNull null
                TjaLyricFileParser.parse(reference, content)
            }
            .flatten()
            .sortedBy { it.timeMs }
        val useExternalLyrics = externalLyrics.isNotEmpty()

        var title = ""; var subtitle = ""; var bpm = 120.0; var wave: String? = null
        val localizedTitles = LinkedHashMap<String, String>()
        val localizedSubtitles = LinkedHashMap<String, String>()
        var offsetMs = 0.0; var demoStart: Double? = null; var genre: String? = null
        var songVolume = 100; var seVolume = 100; var headScroll = 1.0f

        var course = CourseId.parse("3"); var level = 0
        var scoreInit = -1; var scoreDiff = -1; var scoreMode = -1
        var gaugeType = GaugeType.NORMAL; var boomRule = BoomRule.SCALE; var boomRuleValue = 4.0
        var gaugeIncreaseMode = GaugeIncreaseMode.NORMAL
        var balloonsCommon = ArrayList<Int>()
        var balloonsBranch = arrayOf(ArrayList<Int>(), ArrayList<Int>(), ArrayList<Int>())
        var defaultScoreInit = -1; var defaultScoreDiff = -1; var defaultScoreMode = -1
        var defaultGaugeType = GaugeType.NORMAL; var defaultBoomRule = BoomRule.SCALE; var defaultBoomRuleValue = 4.0
        var defaultGaugeIncreaseMode = GaugeIncreaseMode.NORMAL
        var defaultBalloonsCommon = ArrayList<Int>()
        var defaultBalloonsBranch = arrayOf(ArrayList<Int>(), ArrayList<Int>(), ArrayList<Int>())
        var sawCourseHeader = false
        var towerLives: Int? = null
        var towerType: String? = null
        var side = Side.BOTH

        // Dan-i medley state (CTja.cs: EXAM headers + #NEXTSONG song segments).
        class DanSongBuilder {
            var title = ""; var subtitle = ""; var genre = ""; var fileName = ""
            var scoreInit = -1; var scoreDiff = -1; var level = 10
            var startTimeMs = 0.0; var endTimeMs = -1.0
            val exams = ArrayList<DanExam>()
        }

        var danSongs = ArrayList<DanSongBuilder>()
        var danActive: DanSongBuilder? = null

        fun danCurrent(): DanSongBuilder {
            danActive?.let { return it }
            val first = DanSongBuilder()
            danSongs.add(first)
            danActive = first
            return first
        }

        fun resetDanState() {
            danSongs = ArrayList()
            danActive = null
        }

        fun danExamLine(key: String, value: String) {
            val slot = key.removePrefix("EXAM").trim().toIntOrNull()?.takeIf { it in 1..7 } ?: 1
            val parts = value.replace('，', ',').split(',').map { it.trim() }
            val type = when (parts.getOrNull(0)?.lowercase(Locale.ROOT)) {
                "jp" -> DanExamType.JUDGE_PERFECT
                "jg" -> DanExamType.JUDGE_GOOD
                "jb" -> DanExamType.JUDGE_BAD
                "s" -> DanExamType.SCORE
                "r" -> DanExamType.ROLL
                "h" -> DanExamType.HIT
                "c" -> DanExamType.COMBO
                "a" -> DanExamType.ACCURACY
                "ja" -> DanExamType.JUDGE_ALIB
                "jm" -> DanExamType.JUDGE_MINE
                "pp" -> DanExamType.PERCENT_PERFECT
                else -> DanExamType.GAUGE
            }
            // CTja requires both borders; a missing 4th field keeps the default 以上 range.
            val red = parts.getOrNull(1)?.toIntOrNull() ?: return
            val gold = parts.getOrNull(2)?.toIntOrNull() ?: return
            val less = parts.getOrNull(3)?.equals("l", ignoreCase = true) == true
            danCurrent().exams.add(DanExam(slot, type, red, gold, less))
        }

        fun resetCourseHeaders() {
            level = 0
            towerLives = null
            towerType = null
            side = Side.BOTH
            scoreInit = defaultScoreInit
            scoreDiff = defaultScoreDiff
            scoreMode = defaultScoreMode
            gaugeType = defaultGaugeType
            boomRule = defaultBoomRule
            boomRuleValue = defaultBoomRuleValue
            gaugeIncreaseMode = defaultGaugeIncreaseMode
            balloonsCommon = ArrayList(defaultBalloonsCommon)
            balloonsBranch = Array(3) { i -> ArrayList(defaultBalloonsBranch[i]) }
        }

        fun selectCourse(raw: String, lineNo: Int = 0) {
            course = CourseId.parse(raw)
            resetCourseHeaders()
            resetDanState()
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

        fun setGaugeType(value: String) {
            val parsed = when (value.trim().lowercase(Locale.ROOT)) {
                "normal" -> GaugeType.NORMAL
                "hard" -> GaugeType.HARD
                "extreme" -> GaugeType.EXTREME
                else -> return
            }
            gaugeType = parsed
            if (!sawCourseHeader) defaultGaugeType = parsed
        }

        fun setBoomRule(value: String) {
            val parts = value.replace('，', ',').split(',', ' ', '\t').filter { it.isNotEmpty() }
            val parsed = when (parts.firstOrNull()?.lowercase(Locale.ROOT)) {
                "scal" -> BoomRule.SCALE
                "ratio" -> BoomRule.RATIO
                "fatal" -> BoomRule.FATAL
                else -> return
            }
            val fallback = when (parsed) {
                BoomRule.SCALE -> 4.0
                BoomRule.RATIO -> 1.0
                BoomRule.FATAL -> 1.0
            }
            val amount = parts.getOrNull(1)?.toDoubleOrNull()?.takeIf { it.isFinite() } ?: fallback
            boomRule = parsed
            boomRuleValue = amount
            if (!sawCourseHeader) {
                defaultBoomRule = parsed
                defaultBoomRuleValue = amount
            }
        }

        fun setGaugeIncreaseMode(value: String) {
            val parsed = when (value.trim().lowercase(Locale.ROOT)) {
                "normal" -> GaugeIncreaseMode.NORMAL
                "floor" -> GaugeIncreaseMode.FLOOR
                "round" -> GaugeIncreaseMode.ROUND
                "ceiling" -> GaugeIncreaseMode.CEILING
                "notfix" -> GaugeIncreaseMode.NOT_FIX
                else -> return
            }
            gaugeIncreaseMode = parsed
            if (!sawCourseHeader) defaultGaugeIncreaseMode = parsed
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
        var levelHoldTimes = ArrayList<Double>()
        var levelHoldBranches = ArrayList<MutableSet<Int>>()
        var segEndTimes = ArrayList<Double>()
        var branchTarget = -1
        var roundRobin = 0
        var inBranchBlock = false
        var branchStyle = 0 // 0 = undecided, 1 = #N/#E/#M markers, 2 = old round-robin
        var condType = ""; var condN = 0.0; var condE = 0.0; var condLess = false
        var condBigOnly = false; var condRegularOnly = false
        var balloonIdx = intArrayOf(0, 0, 0, 0)
         var gogo = ArrayList<Range>(); var sudden = ArrayList<Range>()
         var jp = ArrayList<Range>(); var hb = ArrayList<Range>()
         var sectionTimes = ArrayList<Double>()
         var sectionEvents = ArrayList<TjaSection>()
         var gogoOpenByScope = HashMap<Pair<Int, Int>, Int>()
         var suddenOpenByScope = HashMap<Pair<Int, Int>, Int>()
         var jpOpenByScope = HashMap<Pair<Int, Int>, Int>()
         var hbOpenByScope = HashMap<Pair<Int, Int>, Int>()
         var initialScrollMode = ScrollMode.NORMAL
         var hbMode = false
         var fixedSenote: Int? = null
        var partnerNote = false
        var lyrics = ArrayList<TjaLyric>()
        var openRolls = HashMap<Int, RawNote>()
         var measureIdx = 0
         var nextNoteId = 1
         val jposScrolls = ArrayList<JPosScroll>()
         val scrollPoints = ArrayList<TjaScrollPoint>()
         var closeBranch: (() -> Unit)? = null

        fun resetCourseState(bpmVal: Double) {
            clocks = arrayOf(Clock(bpmVal, headScroll), Clock(bpmVal, headScroll), Clock(bpmVal, headScroll))
            for (clock in clocks) clock.scrollMode = initialScrollMode
            common = Seg(); branchSegs = ArrayList(); branchPoints = ArrayList()
            levelHoldTimes = ArrayList(); levelHoldBranches = ArrayList(); segEndTimes = ArrayList()
            branchTarget = -1; roundRobin = 0; inBranchBlock = false; branchStyle = 0
            balloonIdx = intArrayOf(0, 0, 0, 0)
            gogo = ArrayList(); sudden = ArrayList(); jp = ArrayList(); hb = ArrayList()
            sectionTimes = ArrayList()
            sectionEvents = ArrayList()
            gogoOpenByScope = HashMap(); suddenOpenByScope = HashMap()
            jpOpenByScope = HashMap(); hbOpenByScope = HashMap()
             hbMode = false
             fixedSenote = null; partnerNote = false
             lyrics = ArrayList()
             openRolls = HashMap(); measureIdx = 0; nextNoteId = 1
             jposScrolls.clear()
             scrollPoints.clear()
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

        fun eventBranch(): Int = if (branchTarget in 0..2) branchTarget else -1
        fun eventSegment(): Int = if (eventBranch() >= 0) branchSegs.lastIndex else -1
        fun eventScope(): Pair<Int, Int> = eventBranch() to eventSegment()

        fun segFor(ci: Int): Seg {
            if (branchTarget < 0) return common
            val arr = branchSegs.lastOrNull() ?: return common
            return arr[ci] ?: common
        }

        fun rebaseAtCursor(c: Clock) {
            // Timing is accumulated per character, so changing BPM or MEASURE
            // at the cursor naturally affects only subsequent characters.
        }

        val noteBuffer = StringBuilder()
        var pendingEmbedded = ArrayList<Triple<Int, String, String>>()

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
                    val n = parts.getOrNull(0)?.trim()?.let(::firstNumber)?.toInt()
                    val d = parts.getOrNull(1)?.trim()?.let(::firstNumber)?.toInt()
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
                "DIRECTION" -> firstNumber(arg)?.let { value ->
                    // CTja stores scroll direction in the per-branch scroll state.
                    // A direction command inside #E must not leak into #N/#M.
                    for (i in idxs) clocks[i].scrollDirection = value.toInt()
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
                    gogoOpenByScope[eventScope()] = gogo.size
                    gogo.add(Range(curTime(), -1.0, eventBranch(), eventSegment()))
                }
                "GOGOEND" -> {
                    for (i in idxs) clocks[i].gogo = false
                    gogoOpenByScope.remove(eventScope())?.let { gogo[it].end = curTime() }
                }
                "BARLINE" -> {
                    for (i in idxs) clocks[i].barVisible = true
                    val ci = if (branchTarget in 0..2) branchTarget else 0
                    val c = clocks[ci]
                    segFor(ci).bars.add(TjaBar(
                        timeMs = c.noteTime(), visible = true, branch = eventBranch(),
                        scrollPosition = c.scrollPosition(), scrollMode = c.scrollMode,
                        scroll = c.scroll, bpm = c.bpm
                    ))
                }
                "BARLINEON" -> for (i in idxs) clocks[i].barVisible = true
                "BARLINEOFF" -> for (i in idxs) clocks[i].barVisible = false
                "SUDDEN" -> {
                    val values = allNumbers(arg)
                    if (values.size >= 2) {
                        val showMs = values[0] * 1000.0
                        val moveMs = values[1] * 1000.0
                        // CTja treats sub-millisecond/zero offsets as disabled.
                        val show = if (showMs.isFinite() && kotlin.math.abs(showMs) >= 1.0) showMs else Double.POSITIVE_INFINITY
                        val move = if (moveMs.isFinite() && kotlin.math.abs(moveMs) >= 1.0) kotlin.math.truncate(moveMs) else Double.POSITIVE_INFINITY
                        for (i in idxs) {
                            clocks[i].suddenShowMs = show
                            clocks[i].suddenMoveMs = move
                        }
                        suddenOpenByScope.remove(eventScope())?.let { sudden[it].end = curTime() }
                        if (show.isFinite() || move.isFinite()) {
                            suddenOpenByScope[eventScope()] = sudden.size
                            sudden.add(Range(curTime(), -1.0, eventBranch(), eventSegment()))
                        }
                    }
                }
                "JPOSSCROLL" -> {
                    val parts = normalizeWhitespace(arg).split(Regex("\\s+"))
                    val duration = parts.getOrNull(0)?.let(::firstNumber)
                    val (dx, dy) = complexNumber(parts.getOrNull(1) ?: "")
                    val direction = parts.getOrNull(2)?.toIntOrNull() ?: 0
                    if (duration != null && duration.isFinite() && dx.isFinite() && dy.isFinite()) {
                        val sign = if (direction == 0) -1.0 else 1.0
                        val time = curTime()
                        val previousIndex = jposScrolls.indexOfLast {
                            it.branch == eventBranch() && it.segmentIndex == eventSegment()
                        }
                        if (previousIndex >= 0) {
                            val previous = jposScrolls[previousIndex]
                            val elapsed = (time - previous.timeMs).coerceAtLeast(0.0)
                            if (previous.moveDurationMs > 0.0 && elapsed < previous.moveDurationMs) {
                                val ratio = elapsed / previous.moveDurationMs
                                jposScrolls[previousIndex] = previous.copy(
                                    moveDurationMs = elapsed,
                                    deltaX = (previous.deltaX * ratio).toFloat(),
                                    deltaY = (previous.deltaY * ratio).toFloat()
                                )
                            }
                        }
                        jposScrolls.add(JPosScroll(
                            timeMs = time, moveDurationMs = duration.coerceAtLeast(0.0) * 1000.0,
                            deltaX = (dx * sign).toFloat(), deltaY = (dy * sign).toFloat(), direction = direction,
                            branch = eventBranch(), segmentIndex = eventSegment()
                        ))
                    }
                }
                "NMSCROLL" -> {
                    for (i in idxs) clocks[i].scrollMode = ScrollMode.NORMAL
                    hbMode = false
                    hbOpenByScope.remove(eventScope())?.let { hb[it].end = curTime() }
                }
                "BMSCROLL" -> {
                    for (i in idxs) clocks[i].scrollMode = ScrollMode.BM
                    hbMode = false
                    hbOpenByScope.remove(eventScope())?.let { hb[it].end = curTime() }
                }
                "HBSCROLL" -> {
                    for (i in idxs) clocks[i].scrollMode = ScrollMode.HB
                    hbMode = true
                    if (!hbOpenByScope.containsKey(eventScope())) {
                        hbOpenByScope[eventScope()] = hb.size
                        hb.add(Range(curTime(), -1.0, eventBranch(), eventSegment()))
                    }
                }
                "NORM" -> {
                    hbOpenByScope.remove(eventScope())?.let { hb[it].end = curTime() }
                    hbMode = false
                    for (i in idxs) {
                        clocks[i].scrollMode = ScrollMode.NORMAL
                    }
                }
                "SENOTECHANGE" -> firstNumber(arg)?.toInt()?.takeIf { it >= 1 }?.let { fixedSenote = it - 1 }
                "PARTNERNOTE" -> partnerNote = true
                "LYRIC" -> if (!useExternalLyrics) {
                    lyrics.add(TjaLyric(curTime(), arg, eventBranch(), eventSegment()))
                }
                "LEVELHOLD" -> {
                    if (branchTarget in 0..2 && levelHoldBranches.isNotEmpty()) {
                        levelHoldBranches.last().add(branchTarget)
                    } else {
                        levelHoldTimes.add(curTime())
                    }
                }
                "NEXTSONG" -> {
                    // CTja.cs #NEXTSONG: the dan-i medley boundary; fields describe the
                    // song that FOLLOWS the boundary. A NEXTSONG before any content
                    // names the first song instead of closing it.
                    if (course.isDan) {
                        val parts = arg.replace('，', ',').split(',').map { it.trim() }
                        val first = danSongs.firstOrNull()
                        val atStart = measureIdx == 0 && noteBuffer.isEmpty() && curTime() == 0.0 &&
                            danActive === first
                        if (atStart) {
                            first?.title = parts.getOrNull(0) ?: ""
                            first?.subtitle = parts.getOrNull(1) ?: ""
                            first?.genre = parts.getOrNull(2) ?: ""
                            first?.fileName = parts.getOrNull(3) ?: ""
                            parts.getOrNull(4)?.toIntOrNull()?.let { first?.scoreInit = it }
                            parts.getOrNull(5)?.toIntOrNull()?.let { first?.scoreDiff = it }
                            parts.getOrNull(6)?.toIntOrNull()?.let { first?.level = it }
                        } else {
                            val previous = danCurrent()
                            if (previous.endTimeMs < 0) previous.endTimeMs = curTime()
                            // Curtain: CTja's msDanNextSongDelay shifts every later note
                            // (global boundary, unlike branch-scoped #DELAY).
                            for (ci in clocks.indices) {
                                clocks[ci].delayMs += 6200.0
                                clocks[ci].delayScroll += 6200.0 * clocks[ci].bpm / 15000.0
                            }
                            val next = DanSongBuilder()
                            next.title = parts.getOrNull(0) ?: ""
                            next.subtitle = parts.getOrNull(1) ?: ""
                            next.genre = parts.getOrNull(2) ?: ""
                            next.fileName = parts.getOrNull(3) ?: ""
                            next.scoreInit = parts.getOrNull(4)?.toIntOrNull() ?: -1
                            next.scoreDiff = parts.getOrNull(5)?.toIntOrNull() ?: -1
                            next.level = parts.getOrNull(6)?.toIntOrNull() ?: 10
                            next.startTimeMs = curTime()
                            danSongs.add(next)
                            danActive = next
                        }
                    }
                }
            }
        }

        fun inRanges(list: List<Range>, t: Double, branch: Int, segment: Int): Boolean =
            list.any {
                (it.branch < 0 || (it.branch == branch && it.segmentIndex == segment)) &&
                    t >= it.start && (it.end < 0 || t < it.end)
            }

        fun balloonListFor(branch: Int): List<Int> = when (branch) {
            0 -> balloonsBranch[0]; 1 -> balloonsBranch[1]; 2 -> balloonsBranch[2]; else -> balloonsCommon
        }

        // ---- buffered note feeding: a measure ends ONLY at ',' and may span lines ----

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
                clocks[ci].measureElapsedMs = 0.0
                clocks[ci].measureElapsedScroll = 0.0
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
                scrollMode = emitClockC.scrollMode,
                scroll = emitClockC.scroll,
                bpm = emitClockC.bpm
            ))

            var embIdx = 0
            fun runEmbeddedUpTo(pos: Int) {
                while (embIdx < embedded.size && embedded[embIdx].first <= pos) {
                    val (p, cm, ar) = embedded[embIdx++]
                    if (cm.equals("SECTION", true)) {
                        val time = curTime()
                        sectionTimes.add(time)
                        sectionEvents.add(TjaSection(time, eventBranch(), eventSegment()))
                    }
                    else applyCommand(cm, ar, midMeasure = p > 0 && p < chars.length)
                }
            }

            for ((idx, ch) in chars.withIndex()) {
                runEmbeddedUpTo(idx)
                val c = clocks[emitClock]
                scrollPoints.add(TjaScrollPoint(
                    timeMs = c.noteTime(),
                    scrollPosition = c.scrollPosition(),
                    bpm = c.bpm,
                    branch = branchTarget
                ))
                if (ch == '8') {
                    openRolls.remove(emitClock)?.let { if (it.endTimeMs < 0) it.endTimeMs = c.noteTime() }
                } else {
                    val type = noteTypeFor(ch)
                    if (type != null) {
                        // TaikoJiro/OpenTaiko compatibility: any non-roll chip
                        // implicitly terminates an unended roll at this cursor.
                        if (!type.isRoll) {
                            openRolls[emitClock]?.let { prev ->
                                if (prev.endTimeMs < 0) prev.endTimeMs = c.noteTime()
                            }
                        }
                        val rn = RawNote(type, c.noteTime(), branchTarget, measureIdx)
                        rn.scroll = c.scroll
                        rn.scrollY = c.scrollY
                        rn.scrollMode = c.scrollMode
                        rn.scrollPosition = c.scrollPosition()
                        rn.bpm = c.bpm
                        rn.sudden = c.suddenShowMs.isFinite() || c.suddenMoveMs.isFinite() ||
                            inRanges(sudden, rn.timeMs, branchTarget, branchSegs.lastIndex)
                        rn.jp = jpOpenByScope.containsKey(eventScope()) ||
                            inRanges(jp, rn.timeMs, branchTarget, branchSegs.lastIndex)
                        rn.hb = c.scrollMode == ScrollMode.HB ||
                            inRanges(hb, rn.timeMs, branchTarget, branchSegs.lastIndex)
                        rn.suddenShowMs = c.suddenShowMs
                        rn.suddenMoveMs = c.suddenMoveMs
                        rn.gogo = c.gogo
                        rn.fixedSenote = fixedSenote
                        rn.partnerNote = partnerNote || type == NoteType.DON_HAND || type == NoteType.KAT_HAND
                        rn.scrollDirection = c.scrollDirection
                        rn.id = nextNoteId++
                        if (type.isBalloon) {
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
                // OpenTaiko's SENote/partner commands are one-shot note-symbol commands.
                fixedSenote = null
                partnerNote = false
                // Advance exactly as CTja.cs does: the next character uses the
                // timing and measure ratio active after this character.
                for (ci in idxs) {
                    val advance = clocks[ci]
                    advance.measureElapsedMs +=
                        15000.0 / advance.bpm * (advance.num.toDouble() / advance.den) * (16.0 / advance.charCount)
                    advance.measureElapsedScroll +=
                        (advance.num.toDouble() / advance.den) * (16.0 / advance.charCount)
                    advance.charIdx++
                }
            }
            runEmbeddedUpTo(chars.length - 1)
            for (ci in idxs) {
                val c = clocks[ci]
                if (chars.isEmpty()) {
                    c.measureElapsedMs = c.measureDur()
                    c.measureElapsedScroll = c.measureScrollDur()
                    scrollPoints.add(TjaScrollPoint(
                        timeMs = c.measureStartMs + c.delayMs,
                        scrollPosition = c.scrollPosition(),
                        bpm = c.bpm,
                        branch = branchTarget
                    ))
                }
                c.measureStartMs += c.measureElapsedMs
                c.measureStartScroll += c.measureElapsedScroll
                c.charIdx = 0
                c.charCount = 1
                c.measureElapsedMs = 0.0
                c.measureElapsedScroll = 0.0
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
            gogoOpenByScope.values.forEach { index -> gogo[index].end = t }
            suddenOpenByScope.values.forEach { index -> sudden[index].end = t }
            jpOpenByScope.values.forEach { index -> jp[index].end = t }
            hbOpenByScope.values.forEach { index -> hb[index].end = t }
            gogoOpenByScope.clear(); suddenOpenByScope.clear(); jpOpenByScope.clear(); hbOpenByScope.clear()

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
                 fixedSenote = rn.fixedSenote,
                 partnerNote = rn.partnerNote,
                 scrollDirection = rn.scrollDirection,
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

            // Dan-i medley: close the trailing segment; times shift with OFFSET like notes.
            if (course.isDan) {
                val last = danActive ?: danSongs.lastOrNull() ?: danCurrent()
                if (last.endTimeMs < 0) last.endTimeMs = t
            }
            val danSongsOut = if (course.isDan) danSongs.map { b ->
                DanSong(
                    title = b.title.ifEmpty { title },
                    subtitle = b.subtitle,
                    genre = b.genre,
                    fileName = b.fileName,
                    scoreInit = b.scoreInit,
                    scoreDiff = b.scoreDiff,
                    level = b.level,
                    exams = b.exams.toList(),
                    startTimeMs = b.startTimeMs + shift,
                    endTimeMs = b.endTimeMs + shift
                )
            } else emptyList()

            val points = branchPoints.mapIndexed { index, bp ->
                bp.copy(
                    timeMs = bp.timeMs + shift,
                    levelHoldBranches = levelHoldBranches.getOrNull(index)?.toSet() ?: emptySet()
                )
            }
            courses.add(TjaCourse(
                course = course, level = level,
                notes = commonNotes, branchSegments = branchSegments, branchNotes = branchNotes,
                bars = barsShifted,
                branchPoints = points,
                scoreInit = if (scoreInit >= 0) scoreInit else 300,
                scoreDiff = if (scoreDiff >= 0) scoreDiff else 120,
                scoreMode = if (scoreMode >= 0) scoreMode else 1,
                hasBranch = hasBranch, segmentEndTimes = segEndTimes.map { it + shift },
                gogoRanges = gogo.map {
                    TjaRange(it.start + shift, (if (it.end < 0) t else it.end) + shift, it.branch, it.segmentIndex)
                },
                jpRanges = jp.map {
                    TjaRange(it.start + shift, (if (it.end < 0) t else it.end) + shift, it.branch, it.segmentIndex)
                },
                hbRanges = hb.map {
                    TjaRange(it.start + shift, (if (it.end < 0) t else it.end) + shift, it.branch, it.segmentIndex)
                },
                sectionTimes = sectionTimes.map { it + shift },
                sectionEvents = sectionEvents.map {
                    it.copy(timeMs = it.timeMs + shift)
                }.sortedBy { it.timeMs },
                danSongs = danSongsOut,
                towerLives = if (course.isTower) towerLives else null,
                towerType = if (course.isTower) towerType else null,
                side = side,
                lyrics = (if (useExternalLyrics) externalLyrics else lyrics).map {
                    it.copy(timeMs = it.timeMs + shift)
                }.sortedBy { it.timeMs },
                levelHoldTimes = levelHoldTimes.map { it + shift },
                jposScrolls = jposScrolls.map { it.copy(timeMs = it.timeMs + shift) },
                scrollPoints = scrollPoints.map { it.copy(timeMs = it.timeMs + shift) },
                bpm = bpm.takeIf { it > 0.0 } ?: 120.0,
                gaugeType = gaugeType,
                boomRule = boomRule,
                boomRuleValue = boomRuleValue,
                chartEndTimeMs = t + shift,
                gaugeIncreaseMode = gaugeIncreaseMode
            ))
            inCourse = false
        }

        fun startBranch(arg: String) {
            // CTja resets one-shot note-symbol commands when a branch section starts.
            // An unended common roll cannot cross a branch boundary. Close it at
            // the split cursor before branch-local clocks start accumulating.
            val branchStartTime = curTime()
            for (note in openRolls.values) {
                if (note.endTimeMs < 0) note.endTimeMs = maxOf(note.timeMs, branchStartTime)
            }
            openRolls.clear()
            fixedSenote = null; partnerNote = false
            val parts = normalizeWhitespace(arg).split(Regex("[,\\s]+"))
            val rawToken = parts.firstOrNull().orEmpty()
            val normalized = rawToken.lowercase(Locale.ROOT)
            val lessPrefix = normalized.startsWith("l")
            val conditionToken = normalized.removePrefix("l").substringBefore('-')
            val regularOnlyToken = normalized.contains('-') &&
                normalized.substringAfter('-', "").equals(conditionToken, true)
            val parsedNormal = parts.getOrNull(1)?.toDoubleOrNull()?.takeIf { it.isFinite() }
            val parsedExpert = parts.getOrNull(2)?.toDoubleOrNull()?.takeIf { it.isFinite() }
            val validCondition = conditionToken in setOf("p", "pp", "jb", "r", "rb", "s", "d", "jp", "jg") &&
                parsedNormal != null && parsedExpert != null
            condType = if (validCondition) conditionToken else ""
            condLess = validCondition && (lessPrefix || parts.getOrNull(3)?.equals("l", true) == true)
            condN = parsedNormal ?: 0.0
            condE = parsedExpert ?: 0.0
            condRegularOnly = validCondition && regularOnlyToken
            condBigOnly = validCondition && conditionToken != "s" &&
                !condRegularOnly && (conditionToken == "d" || rawToken.firstOrNull()?.isUpperCase() == true)
            inBranchBlock = true; roundRobin = 0; branchStyle = 0
            branchSegs.add(arrayOfNulls(3))
            levelHoldBranches.add(mutableSetOf())
            branchPoints.add(BranchPoint(
                timeMs = curTime(), condType = condType,
                thresholdNormal = condN, thresholdExpert = condE,
                lessThan = condLess, segmentIndex = branchSegs.size - 1,
                bigOnly = condBigOnly,
                regularOnly = condRegularOnly
            ))
        }

        fun endBranch() {
            // Do not carry a pending SENote/partner marker into the common chart.
            fixedSenote = null; partnerNote = false
            val endIdx = if (branchTarget in 0..2) branchTarget
                else clocks.indices.maxByOrNull { clocks[it].noteTime() } ?: 0
            val endClock = clocks[endIdx]
            // #BRANCHEND is a hard cursor boundary. A roll started in one
            // branch must not remain open while post-branch common notes advance.
            val branchEndTime = endClock.noteTime()
            for (note in openRolls.values) {
                if (note.endTimeMs < 0) note.endTimeMs = maxOf(note.timeMs, branchEndTime)
            }
            openRolls.clear()
            inBranchBlock = false
            branchTarget = -1
            if (branchSegs.isNotEmpty()) {
                clocks[0] = endClock.copy(); clocks[1] = endClock.copy(); clocks[2] = endClock.copy()
                segEndTimes.add(endClock.noteTime())
            }
        }
        closeBranch = ::endBranch

        var lastCommandBpmFallback = 0.0

          val timingCommands = setOf("DIRECTION", "SUDDEN", "JPOSSCROLL", "NMSCROLL", "BMSCROLL", "HBSCROLL", "NORM", "LEVELHOLD",
            "GOGOSTART", "GOGOEND", "SCROLL", "DELAY", "BPMCHANGE", "MEASURE", "BARLINE",
            "BARLINEON", "BARLINEOFF", "SECTION", "SENOTECHANGE", "PARTNERNOTE", "LYRIC")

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
                    ".FORCEGAUGE" -> setGaugeType(arg)
                    ".BOOMRULE" -> setBoomRule(arg)
                    "START" -> {
                        if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                        resetCourseState(if (bpm > 0) bpm else 120.0)
                        inCourse = true
                    }
                    "END" -> { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                "SECTION" -> if (inCourse) {
                    if (noteBuffer.isNotEmpty()) flushMeasure()
                    val time = curTime()
                    sectionTimes.add(time)
                    sectionEvents.add(TjaSection(time, eventBranch(), eventSegment()))
                }
                    "COURSE" -> {
                        if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                        selectCourse(arg, lineNo + 1)
                    }
                    "LEVEL" -> firstNumber(arg)?.toInt()?.let { level = it }
                    "SCOREMODE" -> firstNumber(arg)?.toInt()?.let(::setScoreMode)
                    "SCOREINIT" -> firstInt(arg)?.let(::setScoreInit)
                    "SCOREDIFF" -> firstInt(arg)?.let(::setScoreDiff)
                    "GAUGEINCR", "GAUGEINCREASE" -> setGaugeIncreaseMode(arg)
                    "BALLOON" -> setBalloons(arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONNOR" -> setBranchBalloons(0, arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONEXP" -> setBranchBalloons(1, arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONMAS" -> setBranchBalloons(2, arg.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BRANCHSTART" -> if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); startBranch(arg) }
                    "BRANCHEND" -> if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); endBranch() }
                    "N" -> if (inBranchBlock && branchSegs.isNotEmpty()) { if (noteBuffer.isNotEmpty()) flushMeasure(); fixedSenote = null; partnerNote = false; branchTarget = 0; branchStyle = 1; if (branchSegs.last()[0] == null) branchSegs.last()[0] = Seg() }
                    "E" -> if (inBranchBlock && branchSegs.isNotEmpty()) { if (noteBuffer.isNotEmpty()) flushMeasure(); fixedSenote = null; partnerNote = false; branchTarget = 1; branchStyle = 1; if (branchSegs.last()[1] == null) branchSegs.last()[1] = Seg() }
                    "M" -> if (inBranchBlock && branchSegs.isNotEmpty()) { if (noteBuffer.isNotEmpty()) flushMeasure(); fixedSenote = null; partnerNote = false; branchTarget = 2; branchStyle = 1; if (branchSegs.last()[2] == null) branchSegs.last()[2] = Seg() }
                    "NMSCROLL", "BMSCROLL", "HBSCROLL" -> {
                        if (inCourse) {
                            applyCommand(cmd, arg, midMeasure = false)
                        } else {
                            initialScrollMode = when (cmd) {
                                "BMSCROLL" -> ScrollMode.BM
                                "HBSCROLL" -> ScrollMode.HB
                                else -> ScrollMode.NORMAL
                            }
                        }
                    }
                    "NEXTSONG" -> if (inCourse) {
                        if (noteBuffer.isNotEmpty()) flushMeasure()
                        applyCommand(cmd, arg, midMeasure = false)
                    }
                    in timingCommands -> if (inCourse) applyCommand(cmd, arg, midMeasure = false)
                    // unknown commands are ignored on purpose
                }
                continue
            }

            val colon = line.indexOf(':')
            if (colon > 0 && !looksLikeMeasure(line)) {
                val key = line.substring(0, colon).trim().uppercase()
                val value = line.substring(colon + 1).trim()
                if (key.startsWith("TITLE") && key.length > "TITLE".length) {
                    localizedTitles[key.substring("TITLE".length).lowercase(Locale.ROOT)] = value
                    continue
                }
                if (key.startsWith("SUBTITLE") && key.length > "SUBTITLE".length) {
                    localizedSubtitles[key.substring("SUBTITLE".length).lowercase(Locale.ROOT)] = value
                    continue
                }
                when (key) {
                    "TITLE" -> title = value
                    "SUBTITLE" -> subtitle = value.removePrefix("--").removePrefix("++")
                    "BPM" -> bpm = firstNumber(value) ?: 120.0
                    "WAVE" -> if (wave == null) wave = value
                    "OFFSET" -> offsetMs = (firstNumber(value) ?: 0.0) * 1000.0
                    "DEMOSTART" -> demoStart = (firstNumber(value) ?: 0.0) * 1000.0
                    "GENRE" -> genre = value
                    "SONGVOL" -> firstNumber(value)?.takeIf { it.isFinite() }?.toInt()?.let {
                        songVolume = it.coerceIn(0, 100)
                    }
                    "SEVOL" -> firstNumber(value)?.takeIf { it.isFinite() }?.toInt()?.let {
                        seVolume = it.coerceIn(0, 100)
                    }
                    "HEADSCROLL" -> firstNumber(value)?.toFloat()?.takeIf { it.isFinite() }?.let { valueFloat ->
                        headScroll = valueFloat
                        if (inCourse) clocks.forEach { clock ->
                            clock.scroll = valueFloat
                            clock.scrollY = 0.0f
                        }
                    }
                    "COURSE" -> {
                        if (inCourse) { if (noteBuffer.isNotEmpty()) flushMeasure(); finishCourse() }
                        selectCourse(value, lineNo + 1)
                    }
                    "LEVEL" -> firstNumber(value)?.toInt()?.let { level = it }
                    "SCOREMODE" -> firstNumber(value)?.toInt()?.let(::setScoreMode)
                    "SCOREINIT" -> firstInt(value)?.let(::setScoreInit)
                    "SCOREDIFF" -> firstInt(value)?.let(::setScoreDiff)
                    "GAUGEINCR", "GAUGEINCREASE" -> setGaugeIncreaseMode(value)
                    ".FORCEGAUGE" -> setGaugeType(value)
                    ".BOOMRULE" -> setBoomRule(value)
                    "BALLOON" -> setBalloons(value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONNOR" -> setBranchBalloons(0, value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONEXP" -> setBranchBalloons(1, value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "BALLOONMAS" -> setBranchBalloons(2, value.split(",").mapNotNull { it.trim().toIntOrNull() })
                    "LIFE" -> firstNumber(value)?.let { if (it.isFinite()) towerLives = it.toInt() }
                    "TOWERTYPE" -> towerType = value.ifEmpty { null }
                    "SIDE" -> parseSide(value)?.let { side = it }
                    else -> {
                        if (key == "EXAM" || key.startsWith("EXAM")) {
                            if (inCourse && course.isDan) danExamLine(key, value)
                        }
                    }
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
            title = localizedTitles[Locale.getDefault().language.lowercase(Locale.ROOT)]
                ?: title.ifEmpty { sourcePath.substringAfterLast('/').substringAfterLast('\\') },
            subtitle = localizedSubtitles[Locale.getDefault().language.lowercase(Locale.ROOT)] ?: subtitle,
            bpm = bpm, wave = wave, offsetMs = offsetMs,
            demoStartMs = demoStart, genre = genre, courses = courses, sourcePath = sourcePath,
            songVolume = songVolume, seVolume = seVolume, headScroll = headScroll,
            localizedTitles = localizedTitles.toMap(), localizedSubtitles = localizedSubtitles.toMap()
        )
    }

    private fun usesMarkers(arr: Array<Seg?>): Boolean = arr.any { it != null }

    /** Header references are intentionally exposed for SongLibrary's safe resolver. */
    fun lyricFileReferences(text: String): List<String> = text.lineSequence()
        .map { normalizeWhitespace(it.substringBefore("//")) }
        .mapNotNull { line ->
            val separator = line.indexOf(':')
            if (separator <= 0) return@mapNotNull null
            val key = line.substring(0, separator).trim().uppercase(Locale.ROOT)
            if (key != "LYRICS" && key != "LYRICFILE") return@mapNotNull null
            line.substring(separator + 1).split(',')
                .map { it.trim().trim('"', '\'') }
                .filter { it.isNotEmpty() }
        }
        .flatten()
        .distinctBy { it.replace('\\', '/').lowercase(Locale.ROOT) }
        .toList()

    private fun firstInt(arg: String): Int? =
        normalizeWhitespace(arg).split(",", "，").firstOrNull()?.let(::firstNumber)?.toInt()

    private fun normalizeWhitespace(value: String): String =
        value.replace('\u3000', ' ').trim()

    /** TJA values may carry trailing mode text or complex-scroll suffixes. */
    private fun firstNumber(value: String): Double? = NUMBER_REGEX
        .find(value.replace(DECIMAL_COMMA_REGEX, "."))?.value?.toDoubleOrNull()

    private fun allNumbers(value: String): List<Double> = NUMBER_REGEX.findAll(value.replace(DECIMAL_COMMA_REGEX, "."))
        .mapNotNull { it.value.toDoubleOrNull() }
        .toList()

    private fun complexNumber(value: String): Pair<Double, Double> {
        val token = normalizeWhitespace(value).split(Regex("\\s+"))
            .firstOrNull { it.isNotEmpty() } ?: return Double.NaN to Double.NaN
        val parts = COMPLEX_COMPONENT_REGEX
            .split(token.replace(DECIMAL_COMMA_REGEX, "."))
            .filter { it.isNotEmpty() }
        if (parts.isEmpty()) return Double.NaN to Double.NaN
        val imaginaryFirst = parts[0].endsWith('i', true)
        var real = 0.0
        var imaginary = 0.0
        val count = minOf(2, parts.size)
        for (i in 0 until count) {
            val target = if (imaginaryFirst) 1 - i else i
            var part = parts[i].replace(" ", "")
            if (target == 1 && part.endsWith('i', true)) {
                part = part.dropLast(1)
                if (part.isEmpty() || part == "+" || part == "-") part += "1"
            }
            val number = part.toDoubleOrNull() ?: return Double.NaN to Double.NaN
            if (target == 0) real = number else imaginary = number
        }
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
    private val DECIMAL_COMMA_REGEX = Regex("(?<=\\d),(?=\\d)")
    private val COMPLEX_COMPONENT_REGEX = Regex("(?<=[^eE\\s])\\s*(?=[+-])|(?<=[^eE\\s])\\s+(?=[^eE\\s])")
}
