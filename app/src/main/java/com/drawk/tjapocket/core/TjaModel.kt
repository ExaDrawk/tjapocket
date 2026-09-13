package com.drawk.tjapocket.core

/** Note kinds appearing in a TJA chart. */
enum class NoteType(val big: Boolean, val isRoll: Boolean) {
    DON(false, false),
    KAT(false, false),
    DON_BIG(true, false),
    KAT_BIG(true, false),
    /** A/B in OpenTaiko: partner big notes.  Single-player treats them as big notes. */
    DON_HAND(true, false),
    KAT_HAND(true, false),
    /** G in OpenTaiko: a two-sided note. */
    KADON(true, false),
    ROLL(false, true),
    ROLL_BIG(true, true),
    /** I/H in OpenTaiko: alternate small/big roll forms. */
    ROLL_KAT(false, true),
    ROLL_CLAP(true, true),
    BALLOON(false, true),
    KUSUDAMA(false, true),
    /** D in OpenTaiko: fuse roll. */
    FUSE_ROLL(false, true),
    /** C in OpenTaiko: mine.  It is hit-detectable but is not a judged note. */
    MINE(false, false),
    ADLIB(false, false)
}

enum class ScrollMode { NORMAL, BM, HB }

/** TJA courses. 0..4 = Easy..Ura, 5 = shared bucket for dan/tower/edit labels. */
data class CourseId(val index: Int, val label: String) {
    val displayName: String
        get() = when (index) {
            0 -> "かんたん"
            1 -> "ふつう"
            2 -> "むずかしい"
            3 -> "おに"
            4 -> if (label.equals("Edit", true)) "おに(裏)" else "おに(裏)"
            else -> label.ifEmpty { "EXTRA" }
        }
    companion object {
        fun parse(raw: String): CourseId {
            val v = raw.trim()
            val idx = v.toIntOrNull()
            if (idx != null) return CourseId(idx.coerceAtMost(5), "")
            val map = mapOf(
                "easy" to 0, "normal" to 1, "hard" to 2, "oni" to 3,
                "ura" to 4, "edit" to 4, "tower" to 5, "dan" to 5
            )
            val i = map[v.lowercase()] ?: 3
            return CourseId(i, if (i == 5) v else "")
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
    /** Stable identity; unlike (time,type), it remains unique for repeated notes. */
    val id: Int = 0
)

data class TjaBar(
    val timeMs: Double,
    val visible: Boolean,
    val branch: Int = -1,
    val scrollPosition: Double = 0.0,
    val scrollMode: ScrollMode = ScrollMode.NORMAL
)

data class JPosScroll(
    val timeMs: Double,
    val moveDurationMs: Double,
    val deltaX: Float,
    val deltaY: Float,
    val direction: Int = 0
)

/** A branch decision point. cond type: p=accuracy c=perfect% r=rolls s=score b=balloon hits */
data class BranchPoint(
    val timeMs: Double,
    val condType: String,
    val thresholdNormal: Int,
    val thresholdExpert: Int,
    val lessThan: Boolean,
    /** index into the segment list where branches split */
    val segmentIndex: Int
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
    /** (startMs, endMs) display effect ranges. */
    val gogoRanges: List<Pair<Double, Double>> = emptyList(),
    val jpRanges: List<Pair<Double, Double>> = emptyList(),
    val hbRanges: List<Pair<Double, Double>> = emptyList(),
    /** Absolute times at which #SECTION resets branch-exam counters. */
    val sectionTimes: List<Double> = emptyList(),
    val jposScrolls: List<JPosScroll> = emptyList(),
    /** Cursor time at #END, used to finish charts that contain no hit notes. */
    val chartEndTimeMs: Double = 0.0
) {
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
}

fun TjaNote.isJudgeable(): Boolean = !type.isRoll && type != NoteType.ADLIB && type != NoteType.MINE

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
    val sourcePath: String
)
