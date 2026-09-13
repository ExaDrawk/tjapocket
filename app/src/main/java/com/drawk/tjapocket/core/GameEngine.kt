package com.drawk.tjapocket.core

import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.min

/** Timing windows in ms (perfect, good, bad), by TJA SCOREMODE. */
fun judgeWindows(scoreMode: Int): Triple<Double, Double, Double> = when (scoreMode) {
    0 -> Triple(25.0, 75.0, 125.0)
    2 -> Triple(50.0, 100.0, 150.0)
    else -> Triple(25.0, 75.0, 108.0)
}

data class GameSettings(
    /** Base scroll speed multiplier (user setting, 0.5..4.0). */
    val scrollSpeed: Float = 1.0f,
    /** Global input offset ms (positive: judge later). */
    val inputOffsetMs: Double = 0.0,
    val autoPlay: Boolean = false,
    /** Override windows; null = derive from SCOREMODE. */
    val windowsOverride: Triple<Double, Double, Double>? = null,
    /** Runtime playback rate (practice). */
    val speed: Float = 1.0f
)

class GameEngine(
    private val course: TjaCourse,
    val settings: GameSettings
) {
    val windows = settings.windowsOverride ?: judgeWindows(course.scoreMode)

    // chart as played (depends on branch choices)
    private val branchChoices = ArrayList<Int>()
    var activeNotes: List<TjaNote> = course.notes
        private set

    // judged state parallel to activeNotes
    private val noteState = ArrayList<NoteState>()
    private var pendingFrom = 0 // index of first note not yet resolved
    private var builtForChoices = ""

    var nowMs = 0.0; private set

    var score = 0; private set
    var combo = 0; private set
    var maxCombo = 0; private set
    var countPerfect = 0; private set
    var countGood = 0; private set
    var countBad = 0; private set
    var countRollHits = 0; private set
    var gauge = 22.0; private set   // start like the arcade normal gauge
    var currentBranch = 0; private set // 0 normal, 1 expert, 2 master

    var lastJudge: Judge? = null; private set
    var lastJudgeTime = -1e9; private set

    // branch metrics (reset at section / after branch evaluation)
    private var bmGreat = 0; private var bmGood = 0; private var bmBad = 0; private var bmRoll = 0; private var bmBalloon = 0
    private var bmScoreStart = 0
    private var sectionIdx = 0

    // big note accumulation: map index -> taps received
    private val bigTaps = HashMap<Int, Int>()

    // active roll: index in activeNotes currently being drummed
    private var activeRollIdx = -1
    private var rollLastHitMs = -1e9

    val totalNotes: Int get() = course.noteCountIncludingBranch(listOf(currentBranch)) // approx for HUD
    val totalJudgeNotes: Int get() = activeNotes.count { it.type.isRoll.not() && it.type != NoteType.ADLIB }

    var finished = false; private set
    var gogo: Boolean = false; private set

    private val judgedKeys = HashSet<Pair<Double, NoteType>>()

    private fun rebuildActive() {
        val key = branchChoices.joinToString(",")
        if (key == builtForChoices && noteState.size == activeNotes.size) return
        val merged = ArrayList<TjaNote>()
        merged.addAll(course.notes)
        for ((i, bp) in course.branchPoints.withIndex()) {
            val choice = branchChoices.getOrNull(i) ?: 0
            val segNotes = course.branchSegments.getOrNull(bp.segmentIndex)?.getOrNull(choice) ?: continue
            merged.addAll(segNotes)
        }
        merged.sortBy { it.timeMs }
        activeNotes = merged
        noteState.clear()
        repeat(merged.size) { i -> noteState.add(if ((merged[i].timeMs to merged[i].type) in judgedKeys) NoteState.DONE else NoteState.PENDING) }
        pendingFrom = noteState.indexOfFirst { it == NoteState.PENDING }.let { if (it < 0) merged.size else it }
        builtForChoices = key
    }

    fun start() {
        branchChoices.clear()
        judgedKeys.clear()
        builtForChoices = "<fresh>"
        rebuildActive()
        pendingFrom = 0
        score = 0; combo = 0; maxCombo = 0
        countPerfect = 0; countGood = 0; countBad = 0; countRollHits = 0
        gauge = 22.0; currentBranch = 0; finished = false; gogo = false
        bmGreat = 0; bmGood = 0; bmBad = 0; bmRoll = 0; bmBalloon = 0
        bmScoreStart = 0
        bigTaps.clear(); activeRollIdx = -1; rollLastHitMs = -1e9
        lastJudge = null; lastJudgeTime = -1e9
        sectionIdx = 0
    }

    private val gaugeUnit: Double
        get() = 100.0 / maxOf(1, totalJudgeNotes)

    fun update(t: Double) {
        nowMs = t
        rebuildActive()

        while (sectionIdx < course.sectionTimes.size && t >= course.sectionTimes[sectionIdx]) {
            resetBranchMetrics()
            sectionIdx++
        }

        // branch decisions
        for ((i, bp) in course.branchPoints.withIndex()) {
            if (i < branchChoices.size) continue
            if (t >= bp.timeMs) {
                val choice = evaluateBranch(bp)
                branchChoices.add(choice)
                currentBranch = choice
                resetBranchMetrics()
                rebuildActive()
            }
        }

        // gogo state
        gogo = course.gogoRanges.any { t >= it.first && t < it.second }

        // autoplay: tick rolls/balloons automatically
        if (settings.autoPlay && activeRollIdx >= 0) {
            val n = activeNotes[activeRollIdx]
            if (noteState[activeRollIdx] == NoteState.PENDING && t in n.timeMs..n.endTimeMs) {
                if (t - rollLastHitMs >= 60) {
                    rollLastHitMs = t
                    countRollHits++; bmRoll++
                    addScore(300)
                    if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA) {
                        bmBalloon++
                        bigTaps[activeRollIdx] = (bigTaps[activeRollIdx] ?: 0) + 1
                        if ((bigTaps[activeRollIdx] ?: 0) >= n.balloonHits) {
                            noteState[activeRollIdx] = NoteState.DONE
                            activeRollIdx = -1
                            addScore(1000)
                        }
                    }
                }
            } else if (t > n.endTimeMs) {
                activeRollIdx = -1
            }
        }
        if (settings.autoPlay && activeRollIdx < 0) {
            var i2 = pendingFrom
            while (i2 < activeNotes.size) {
                val n = activeNotes[i2]
                if (n.timeMs > t) break
                if (noteState[i2] == NoteState.PENDING && n.type.isRoll && t >= n.timeMs) {
                    activeRollIdx = i2; rollLastHitMs = -1e9
                    break
                }
                i2++
            }
        }

        // miss check
        val (pWin, gWin, bWin) = windows
        var i = pendingFrom
        while (i < activeNotes.size) {
            val n = activeNotes[i]
            val st = noteState[i]
            if (n.timeMs > t + bWin) break
            when {
                st == NoteState.PENDING && !n.type.isRoll && n.type != NoteType.ADLIB -> {
                    if (settings.autoPlay && t >= n.timeMs) {
                        judgeNote(i, Judge.PERFECT)
                    } else if (t > n.timeMs + bWin) {
                        judgeNote(i, Judge.BAD)
                    }
                }
                st == NoteState.PENDING && n.type.isRoll -> {
                    // roll/balloon expired
                    if (t > n.endTimeMs) {
                        val needed = if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA) n.balloonHits else 0
                        if (needed > 0 && (bigTaps[i] ?: 0) >= needed) {
                            // popped
                            addScore(1000)
                        }
                        noteState[i] = NoteState.DONE
                        if (i == activeRollIdx) activeRollIdx = -1
                    }
                }
            }
            i++
        }
        // compact pendingFrom
        while (pendingFrom < activeNotes.size && noteState[pendingFrom] != NoteState.PENDING) pendingFrom++

        if (!finished && activeNotes.isNotEmpty()) {
            val last = activeNotes.last()
            val endTime = maxOf(last.timeMs, last.endTimeMs)
            if (t > endTime + 1500) finished = true
        }
    }

    private fun judgeNote(idx: Int, j: Judge) {
        val n = activeNotes[idx]
        when (j) {
            Judge.PERFECT -> { countPerfect++; combo++; bmGreat++ }
            Judge.GOOD -> { countGood++; combo++; bmGood++ }
            Judge.BAD -> { countBad++; combo = 0; bmBad++ }
        }
        maxCombo = maxOf(maxCombo, combo)
        addJudgeScore(j, n)
        updateGauge(j)
        lastJudge = j; lastJudgeTime = nowMs
        noteState[idx] = NoteState.DONE
        judgedKeys.add(n.timeMs to n.type)
        if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA || n.type.isRoll) {
            // plain notes only; rolls handled separately
        }
    }

    private fun updateGauge(j: Judge) {
        val u = gaugeUnit
        when (j) {
            Judge.PERFECT -> gauge += 1.5 * u
            Judge.GOOD -> gauge += 0.75 * u
            Judge.BAD -> gauge -= 0.7 * u
        }
        gauge = gauge.coerceIn(0.0, 100.0)
    }

    private fun addJudgeScore(j: Judge, n: TjaNote) {
        val base = when (course.scoreMode) {
            0 -> course.scoreInit.toDouble()
            2 -> 0.0 // mode 2 handled as normalized below
            else -> course.scoreInit + course.scoreDiff * floor(combo / 10.0)
        }
        when (j) {
            Judge.PERFECT -> addScore(base.toInt())
            Judge.GOOD -> addScore((base / 2).toInt())
            Judge.BAD -> {}
        }
    }

    private fun addScore(v: Int) {
        if (course.scoreMode == 2) {
            // normalized 1,000,000 scoring
            score += v
        } else {
            score += v
        }
    }

    /** Player hit. Returns judge result or null if nothing judged (e.g. roll tick). */
    fun tap(t: Double, don: Boolean): Judge? {
        nowMs = t
        val jT = t - settings.inputOffsetMs
        val (pWin, gWin, bWin) = windows

        if (settings.autoPlay) return null

        // find candidate note
        var bestIdx = -1; var bestDt = Double.MAX_VALUE
        var i = pendingFrom
        while (i < activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > jT + bWin) break
            val st = noteState[i]
            if (st == NoteState.PENDING && !n.type.isRoll && n.type != NoteType.ADLIB) {
                val dt = abs(n.timeMs - jT)
                if (dt <= bWin && dt < bestDt && matchesSide(n, don)) {
                    bestDt = dt; bestIdx = i
                }
            }
            i++
        }
        if (bestIdx >= 0) {
            val n = activeNotes[bestIdx]
            if (n.type.big) {
                val taps = (bigTaps[bestIdx] ?: 0) + 1
                bigTaps[bestIdx] = taps
                if (taps < 2) {
                    // first hit on a big note: give a "pending" feel; judge as GOOD if late half
                    // simpler: judge immediately (single tap clears big notes — common in mobile ports)
                    val j = judgeFromDt(bestDt)
                    judgeNote(bestIdx, j)
                    return j
                }
            }
            val j = judgeFromDt(bestDt)
            judgeNote(bestIdx, j)
            return j
        }

        // roll tick?
        if (activeRollIdx >= 0) {
            val n = activeNotes[activeRollIdx]
            if (jT in n.timeMs..n.endTimeMs) {
                // rate limit ~30/s
                if (jT - rollLastHitMs >= 30) {
                    rollLastHitMs = jT
                    countRollHits++
                    bmRoll++
                    addScore(300)
                    return null
                }
                return null
            } else {
                activeRollIdx = -1
            }
        }
        // enter a roll?
        i = pendingFrom
        while (i < activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > jT) break
            if (noteState[i] == NoteState.PENDING && n.type.isRoll && jT <= n.endTimeMs) {
                activeRollIdx = i
                rollLastHitMs = jT
                countRollHits++
                bmRoll++
                if (n.type == NoteType.BALLOON || n.type == NoteType.KUSUDAMA) {
                    bmBalloon++
                    bigTaps[i] = (bigTaps[i] ?: 0) + 1
                    if ((bigTaps[i] ?: 0) >= n.balloonHits) {
                        noteState[i] = NoteState.DONE
                        activeRollIdx = -1
                        addScore(1000)
                    }
                } else {
                    addScore(300)
                }
                return null
            }
            i++
        }
        return null
    }

    private fun matchesSide(n: TjaNote, don: Boolean): Boolean = when (n.type) {
        NoteType.DON, NoteType.DON_BIG -> don
        NoteType.KAT, NoteType.KAT_BIG -> !don
        else -> true
    }

    private fun judgeFromDt(dt: Double): Judge = when {
        dt <= windows.first -> Judge.PERFECT
        dt <= windows.second -> Judge.GOOD
        else -> Judge.BAD
    }

    private fun evaluateBranch(bp: BranchPoint): Int {
        val value: Double = when (bp.condType) {
            "p" -> if (bmGreat + bmGood + bmBad == 0) 0.0 else (bmGreat + bmGood * 0.5) / (bmGreat + bmGood + bmBad) * 100.0
            "c" -> if (bmGreat + bmGood + bmBad == 0) 0.0 else bmGreat.toDouble() / (bmGreat + bmGood + bmBad) * 100.0
            "r" -> bmRoll.toDouble()
            "s" -> (score - bmScoreStart).coerceAtLeast(0).toDouble()
            "b" -> bmBalloon.toDouble()
            else -> 0.0
        }
        val n = bp.thresholdNormal.toDouble()
        val e = bp.thresholdExpert.toDouble()
        return if (!bp.lessThan) {
            when {
                value >= e -> 2
                value >= n -> 1
                else -> 0
            }
        } else {
            when {
                value < e -> 2
                value < n -> 1
                else -> 0
            }
        }
    }

    private fun resetBranchMetrics() {
        bmGreat = 0; bmGood = 0; bmBad = 0; bmRoll = 0; bmBalloon = 0
        bmScoreStart = score
    }

    /** Marks a #SECTION point (metrics reset). */
    fun section(t: Double) {
        resetBranchMetrics()
        while (sectionIdx < course.sectionTimes.size && course.sectionTimes[sectionIdx] <= t) sectionIdx++
    }

    /** Notes visible in [from, to] for rendering. */
    fun visibleNotes(fromMs: Double, toMs: Double): List<Pair<Int, TjaNote>> {
        val out = ArrayList<Pair<Int, TjaNote>>()
        var i = (pendingFrom - 8).coerceAtLeast(0)
        while (i < activeNotes.size) {
            val n = activeNotes[i]
            if (n.endTimeMs < fromMs && n.timeMs > toMs) break
            if (n.endTimeMs >= fromMs && n.timeMs <= toMs) out.add(i to n)
            i++
        }
        return out
    }

    fun stateOf(idx: Int): NoteState = noteState.getOrNull(idx) ?: NoteState.DONE

    /** Snapshot for result screen. */
    fun result(): PlayResult = PlayResult(
        score = score, perfect = countPerfect, good = countGood, bad = countBad,
        rollHits = countRollHits, maxCombo = maxCombo, gauge = gauge,
        cleared = gauge >= 80.0, totalNotes = totalJudgeNotes,
        branch = currentBranch, fullCombo = countBad == 0 && countGood == 0,
        allPerfect = countBad == 0 && countGood == 0 && countPerfect == totalJudgeNotes
    )
}

enum class NoteState { PENDING, DONE }

data class PlayResult(
    val score: Int,
    val perfect: Int,
    val good: Int,
    val bad: Int,
    val rollHits: Int,
    val maxCombo: Int,
    val gauge: Double,
    val cleared: Boolean,
    val totalNotes: Int,
    val branch: Int,
    val fullCombo: Boolean,
    val allPerfect: Boolean
)
