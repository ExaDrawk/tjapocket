package com.drawk.tjapocket.core

/** Note kinds appearing in a TJA chart. */
enum class NoteType(val big: Boolean, val isRoll: Boolean, val isBalloon: Boolean = false) {
    DON(false, false),
    KAT(false, false),
    DON_BIG(true, false),
    KAT_BIG(true, false),
    /** A/B in OpenTaiko: partner big notes.  Single-player treats them as big notes. */
    DON_HAND(true, false),
    KAT_HAND(true, false),
    /** G in OpenTaiko: a normal-sized note accepted by either drum side. */
    KADON(false, false),
    ROLL(false, true),
    ROLL_BIG(true, true),
    /** I/H in OpenTaiko: alternate small/big roll forms. */
    ROLL_KAT(false, true),
    ROLL_CLAP(true, true),
    BALLOON(false, true, true),
    KUSUDAMA(false, true, true),
    /** D in OpenTaiko: fuse roll. */
    FUSE_ROLL(false, true, true),
    /** C in OpenTaiko: mine.  It is hit-detectable but is not a judged note. */
    MINE(false, false),
    ADLIB(false, false)
}

enum class ScrollMode { NORMAL, BM, HB }

/** OpenTaiko's chart-level gauge selection. */
enum class GaugeType { NORMAL, HARD, EXTREME }

/** OpenTaiko's mine/fuse-roll damage rule. */
enum class BoomRule { SCALE, RATIO, FATAL }

/** OpenTaiko's per-judgement gauge-delta rounding mode. */
enum class GaugeIncreaseMode { NORMAL, FLOOR, ROUND, CEILING, NOT_FIX }

/** OpenTaiko ESide: which player side a course belongs to in 2P play. */
enum class Side { NORMAL, EX, BOTH }

/** Parses the SIDE header value; null for unrecognized values (course keeps BOTH). */
fun parseSide(raw: String): Side? = when (raw.trim().lowercase(java.util.Locale.ROOT)) {
    "normal", "0" -> Side.NORMAL
    "ex", "extra", "1" -> Side.EX
    "both", "2" -> Side.BOTH
    else -> null
}

/** TJA courses. 0..4 = Easy..Ura, 5 = Dan-i Dojo, 6 = Tower. */
data class CourseId(val index: Int, val label: String) {
    val isDan: Boolean get() = index == 5 && label.equals("Dan", true)
    val isTower: Boolean get() = index == 6
    val displayName: String
        get() = when (index) {
            0 -> "かんたん"
            1 -> "ふつう"
            2 -> "むずかしい"
            3 -> "おに"
            4 -> if (label.equals("Edit", true)) "おに(裏)" else "おに(裏)"
            5 -> if (isDan) "段位" else label.ifEmpty { "EXTRA" }
            6 -> "タワー"
            else -> label.ifEmpty { "EXTRA" }
        }
    companion object {
        fun parse(raw: String): CourseId {
            val v = raw.trim()
            val idx = v.toIntOrNull()
            if (idx != null) return when {
                idx <= 4 -> CourseId(idx, "")
                idx == 5 -> CourseId(5, "Dan")
                else -> CourseId(6, "Tower")
            }
            val map = mapOf(
                "easy" to 0, "normal" to 1, "hard" to 2, "oni" to 3,
                "ura" to 4, "edit" to 4, "dan" to 5, "tower" to 6
            )
            val i = map[v.lowercase()] ?: 3
            return when (i) {
                5 -> CourseId(5, "Dan")
                6 -> CourseId(6, "Tower")
                else -> CourseId(i, "")
            }
        }
    }
}

/** OpenTaiko Dan_C exam kinds (CTja.cs tDanExamLoad). */
enum class DanExamType {
    GAUGE, SCORE, ACCURACY, PERCENT_PERFECT, ROLL, HIT, COMBO,
    JUDGE_PERFECT, JUDGE_GOOD, JUDGE_BAD, JUDGE_ALIB, JUDGE_MINE
}

/** One EXAMn pass condition: 赤合格(redValue) / 金合格(goldValue), -1 = border not set. */
data class DanExam(
    val slot: Int,
    val type: DanExamType,
    val redValue: Int,
    val goldValue: Int,
    /** true = 以下 (l), false = 以上 (m, default). */
    val less: Boolean
)

/** A #NEXTSONG segment inside a Dan-i medley; times are course-relative (OFFSET applied). */
data class DanSong(
    val title: String,
    val subtitle: String,
    val genre: String,
    val fileName: String,
    val scoreInit: Int,
    val scoreDiff: Int,
    val level: Int,
    val exams: List<DanExam>,
    val startTimeMs: Double,
    val endTimeMs: Double
)

/** Live/final counter snapshot fed into Dan-i exam evaluation. */
data class DanCounters(
    val gauge: Double,
    val score: Int,
    val perfect: Int,
    val good: Int,
    val bad: Int,
    val rollHits: Int,
    val adlib: Int,
    val mine: Int,
    val maxCombo: Int,
    val totalNotes: Int,
    val combo: Int = 0
)

/** OpenTaiko Exam.Status: failure, red border (Success), gold border (Better_Success). */
enum class DanExamStatus { FAILURE, SUCCESS, BETTER_SUCCESS }

/** One judged exam row for the dan result screen. */
data class DanExamResult(
    val exam: DanExam,
    val songTitle: String,
    val value: Double,
    val status: DanExamStatus
)

/** OpenTaiko Dan_Cert: live value compared against the exam borders. */
fun danExamValue(exam: DanExam, c: DanCounters): Double = when (exam.type) {
    DanExamType.GAUGE -> c.gauge
    DanExamType.SCORE -> c.score.toDouble()
    // Accuracy borders are percentages; OpenTaiko scores 良=100 / 可=50 points.
    DanExamType.ACCURACY -> if (c.totalNotes == 0) 0.0 else (c.perfect * 100.0 + c.good * 50.0) / c.totalNotes
    DanExamType.PERCENT_PERFECT -> if (c.totalNotes == 0) 0.0 else c.perfect * 100.0 / c.totalNotes
    DanExamType.ROLL -> c.rollHits.toDouble()
    DanExamType.HIT -> (c.perfect + c.good + c.rollHits).toDouble()
    DanExamType.COMBO -> c.maxCombo.toDouble()
    DanExamType.JUDGE_PERFECT -> c.perfect.toDouble()
    DanExamType.JUDGE_GOOD -> c.good.toDouble()
    DanExamType.JUDGE_BAD -> c.bad.toDouble()
    DanExamType.JUDGE_ALIB -> c.adlib.toDouble()
    DanExamType.JUDGE_MINE -> c.mine.toDouble()
}

fun evaluateDanExam(exam: DanExam, c: DanCounters): DanExamStatus {
    val value = danExamValue(exam, c)
    val red = exam.redValue.takeIf { it >= 0 }
    val gold = exam.goldValue.takeIf { it >= 0 }
    return if (exam.less) {
        when {
            gold != null && value <= gold -> DanExamStatus.BETTER_SUCCESS
            red != null && value <= red -> DanExamStatus.SUCCESS
            else -> DanExamStatus.FAILURE
        }
    } else {
        when {
            gold != null && value >= gold -> DanExamStatus.BETTER_SUCCESS
            red != null && value >= red -> DanExamStatus.SUCCESS
            else -> DanExamStatus.FAILURE
        }
    }
}

enum class Judge { PERFECT, GOOD, BAD }

/** A single note with absolute hit time. */
data class TjaNote(
    val timeMs: Double,
    val type: NoteType,
    val balloonHits: Int = 0,
    /** End time for rolls/balloons (== timeMs for plain notes). */
    val endTimeMs: Double = 0.0,
    val measureIndex: Int = 0,
    /** -1 = common, 0/1/2 = normal/expert/master segment */
    val branch: Int = -1,
    /** Scroll multiplier at this note (#SCROLL). */
    val scroll: Float = 1.0f,
    /** Inside #SUDDEN range: fade in near judge line. */
    val sudden: Boolean = false,
    /** Inside #JPOSSCROLL range: position by measure instead of time. */
    val jp: Boolean = false,
    /** Inside #HBSCROLL range: BPM-proportional speed. */
    val hb: Boolean = false,
    /** BPM active when this chip was authored; used by the renderer for scroll distance. */
    val bpm: Double = 120.0,
    /** Vertical component of a complex #SCROLL value. */
    val scrollY: Float = 0.0f,
    /** Movement mode captured at the note's cursor. */
    val scrollMode: ScrollMode = ScrollMode.NORMAL,
    /** Musical scroll cursor in sixteenth-note units. */
    val scrollPosition: Double = 0.0,
    /** #SUDDEN show/move offsets in milliseconds, or +infinity when disabled. */
    val suddenShowMs: Double = Double.POSITIVE_INFINITY,
    val suddenMoveMs: Double = Double.POSITIVE_INFINITY,
    /** Whether the note was authored inside #GOGOSTART/#GOGOEND. */
    val gogo: Boolean = false,
    /** OpenTaiko SENote row (zero-based) fixed by #SENOTECHANGE, if present. */
    val fixedSenote: Int? = null,
    /** OpenTaiko partner-note marker; single-player keeps ordinary hit semantics. */
    val partnerNote: Boolean = false,
    /** OpenTaiko #DIRECTION value (0..7); 0 keeps the normal leftward lane. */
    val scrollDirection: Int = 0,
    /** Stable identity; unlike (time,type), it remains unique for repeated notes. */
    val id: Int = 0
)

data class TjaBar(
    val timeMs: Double,
    val visible: Boolean,
    val branch: Int = -1,
    val scrollPosition: Double = 0.0,
    val scrollMode: ScrollMode = ScrollMode.NORMAL,
    val scroll: Float = 1.0f,
    val bpm: Double = 120.0
)

data class JPosScroll(
    val timeMs: Double,
    val moveDurationMs: Double,
    val deltaX: Float,
    val deltaY: Float,
    val direction: Int = 0,
    /** -1 = common, 0..2 = branch-local event. */
    val branch: Int = -1,
    /** Branch section owning this event, or -1 for common events. */
    val segmentIndex: Int = -1
)

/** A timed visual/gameplay range with branch ownership. */
data class TjaRange(
    val start: Double,
    val end: Double,
    val branch: Int = -1,
    val segmentIndex: Int = -1
) {
    // Keep Pair-like access for existing callers and fixture assertions.
    val first: Double get() = start
    val second: Double get() = end
}

/** A #SECTION event with the same branch ownership as its source chart. */
data class TjaSection(
    val timeMs: Double,
    val branch: Int = -1,
    val segmentIndex: Int = -1
)

/** A timed #LYRIC event. Branch-local lyrics follow the selected chart path. */
data class TjaLyric(
    val timeMs: Double,
    val text: String,
    val branch: Int = -1,
    val segmentIndex: Int = -1
)

/** A sampled musical clock used by BM/HB scroll rendering. */
data class TjaScrollPoint(
    val timeMs: Double,
    val scrollPosition: Double,
    val bpm: Double,
    val branch: Int = -1
)

/** A branch decision point. cond type: p=accuracy c=perfect% r=rolls s=score b=balloon hits */
data class BranchPoint(
    val timeMs: Double,
    val condType: String,
    val thresholdNormal: Double,
    val thresholdExpert: Double,
    val lessThan: Boolean,
    /** index into the segment list where branches split */
    val segmentIndex: Int,
    /** Upper-case branch conditions operate on big-note judgements only. */
    val bigOnly: Boolean = false,
    /** p-P/r-R style conditions operate on regular notes only. */
    val regularOnly: Boolean = false,
    /** Branches that carry OpenTaiko's #LEVELHOLD marker. */
    val levelHoldBranches: Set<Int> = emptySet()
)

/** One parsed difficulty course of a song. */
class TjaCourse(
    val course: CourseId,
    val level: Int,
    val notes: List<TjaNote>,          // common notes (branch == -1)
    /** [segmentIndex][branch 0..2] notes inside each branch section. */
    val branchSegments: List<List<List<TjaNote>>>,
    /** flat per-branch (0..2) note list across all segments (convenience). */
    val branchNotes: List<List<TjaNote>>,
    val bars: List<TjaBar>,
    val branchPoints: List<BranchPoint>,
    val scoreInit: Int,
    val scoreDiff: Int,
    val scoreMode: Int,
    val hasBranch: Boolean,
    val segmentEndTimes: List<Double>, // parallel to branchPoints; common time at each BRANCHEND
    /** Timed display effect ranges; branch-local ranges are not applied to other paths. */
    val gogoRanges: List<TjaRange> = emptyList(),
    val jpRanges: List<TjaRange> = emptyList(),
    val hbRanges: List<TjaRange> = emptyList(),
    /** Absolute times at which #SECTION resets branch-exam counters. */
    val sectionTimes: List<Double> = emptyList(),
    /** Branch-aware #SECTION events; sectionTimes is retained for old callers. */
    val sectionEvents: List<TjaSection> = emptyList(),
    /** Branch-aware in-chart lyric events. */
    val lyrics: List<TjaLyric> = emptyList(),
    /** Absolute times of #LEVELHOLD events outside a branch block. */
    val levelHoldTimes: List<Double> = emptyList(),
    val jposScrolls: List<JPosScroll> = emptyList(),
    /** Per-character musical clock samples, including common and branch paths. */
    val scrollPoints: List<TjaScrollPoint> = emptyList(),
    val bpm: Double = 120.0,
    /** OpenTaiko .FORCEGAUGE metadata. */
    val gaugeType: GaugeType = GaugeType.NORMAL,
    /** OpenTaiko .BOOMRULE metadata for mines and fuse rolls. */
    val boomRule: BoomRule = BoomRule.SCALE,
    val boomRuleValue: Double = 4.0,
    /** Cursor time at #END, used to finish charts that contain no hit notes. */
    val chartEndTimeMs: Double = 0.0,
    /** OpenTaiko GAUGEINCR metadata; Normal is the chart default. */
    val gaugeIncreaseMode: GaugeIncreaseMode = GaugeIncreaseMode.NORMAL,
    /** Dan-i medley segments (#NEXTSONG); empty for ordinary courses. */
    val danSongs: List<DanSong> = emptyList(),
    /** OpenTaiko Tower headers (LIFE / TOWERTYPE); null outside tower charts. */
    val towerLives: Int? = null,
    val towerType: String? = null,
    /** OpenTaiko SIDE header: player side for 2P play; BOTH in single-player. */
    val side: Side = Side.BOTH
) {
    private val scrollPointsByBranch: Array<List<TjaScrollPoint>> = Array(3) { branch ->
        scrollPoints.filter { it.branch < 0 || it.branch == branch }.sortedBy { it.timeMs }
    }
    private val commonScrollPoints: List<TjaScrollPoint> =
        scrollPoints.filter { it.branch < 0 }.sortedBy { it.timeMs }

    val totalNotes: Int get() = notes.count { it.isJudgeable() }
    val totalRolls: Int get() = notes.count { it.type.isRoll }
    fun noteCountIncludingBranch(branches: List<Int>): Int {
        var n = totalNotes
        for ((i, b) in branches.withIndex()) {
            if (b in 0..2 && i < branchSegments.size) {
                n += branchSegments[i][b].count { it.isJudgeable() }
            }
        }
        return n
    }

    /** Musical position in sixteenth-note units at an absolute chart time. */
    fun musicalPositionAt(timeMs: Double, branch: Int = 0): Double {
        val points = scrollPointsByBranch.getOrNull(branch) ?: commonScrollPoints
        if (points.isEmpty()) return timeMs * bpm / 15000.0

        var low = 0
        var high = points.lastIndex
        while (low <= high) {
            val middle = (low + high) ushr 1
            if (points[middle].timeMs <= timeMs) low = middle + 1 else high = middle - 1
        }
        val beforeIndex = high
        if (beforeIndex < 0) {
            val first = points.first()
            return first.scrollPosition + (timeMs - first.timeMs) * first.bpm / 15000.0
        }
        val before = points[beforeIndex]
        val after = points.getOrNull(beforeIndex + 1)
            ?: return before.scrollPosition + (timeMs - before.timeMs) * before.bpm / 15000.0
        if (after.timeMs <= before.timeMs) return after.scrollPosition
        val fraction = ((timeMs - before.timeMs) / (after.timeMs - before.timeMs)).coerceIn(0.0, 1.0)
        return before.scrollPosition + (after.scrollPosition - before.scrollPosition) * fraction
    }
}

fun TjaNote.isJudgeable(): Boolean = !type.isRoll && type != NoteType.ADLIB && type != NoteType.MINE

fun TjaNote.isBalloonLike(): Boolean = type.isBalloon

/** A whole .tja file: metadata + courses. */
class TjaSong(
    val title: String,
    val subtitle: String,
    val bpm: Double,
    val wave: String?,
    val offsetMs: Double,
    val demoStartMs: Double?,
    val genre: String?,
    val courses: List<TjaCourse>,
    val sourcePath: String,
    /** File-global BGM attenuation from OpenTaiko's SONGVOL header. */
    val songVolume: Int = 100,
    /** File-global hit-sound attenuation.  TJA Pocket applies this to its SE bus. */
    val seVolume: Int = 100,
    /** Initial horizontal scroll multiplier from OpenTaiko's HEADSCROLL header. */
    val headScroll: Float = 1.0f,
    /** Localized TITLE headers preserved for the active Android locale. */
    val localizedTitles: Map<String, String> = emptyMap(),
    /** Localized SUBTITLE headers preserved for the active Android locale. */
    val localizedSubtitles: Map<String, String> = emptyMap()
)
