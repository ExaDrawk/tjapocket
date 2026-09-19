package com.drawk.tjapocket.core

import kotlin.math.abs
import kotlin.math.floor

/** Timing windows in milliseconds: perfect, good, bad. */
fun judgeWindows(scoreMode: Int): Triple<Double, Double, Double> = when (scoreMode) {
    0 -> Triple(25.0, 75.0, 125.0)
    2 -> Triple(50.0, 100.0, 150.0)
    else -> Triple(25.0, 75.0, 108.0)
}

/** OpenTaiko's soul-gauge clear line for a course. */
fun clearGaugeThreshold(courseIndex: Int, courseLevel: Int): Double = when {
    courseLevel >= 13 -> 96.0
    courseLevel == 11 -> 88.0
    courseLevel == 12 -> 92.0
    courseIndex == 0 -> 60.0
    courseIndex == 1 || courseIndex == 2 -> 70.0
    else -> 80.0
}

/** OpenTaiko's Hard/Extreme gauge damage for one missed judged note. */
fun hardGaugeMissDamage(courseIndex: Int, courseLevel: Int): Double = when {
    courseLevel >= 13 -> 8.5
    courseLevel == 12 -> 8.0
    courseLevel == 11 -> 7.5
    else -> when (courseIndex) {
        0 -> 4.5
        1 -> 5.0
        2 -> 6.0
        else -> 6.5
    }
}

/** Apply OpenTaiko's four-decimal per-judgement gauge rounding. */
fun roundGaugeDelta(value: Double, mode: GaugeIncreaseMode): Double {
    val scaled = value * 10000.0
    val rounded = when (mode) {
        GaugeIncreaseMode.NORMAL, GaugeIncreaseMode.FLOOR ->
            if (scaled >= 0.0) floor(scaled) else kotlin.math.ceil(scaled)
        GaugeIncreaseMode.ROUND -> java.lang.Math.rint(scaled)
        GaugeIncreaseMode.CEILING -> kotlin.math.ceil(scaled)
        GaugeIncreaseMode.NOT_FIX -> return value
    }
    return rounded / 10000.0
}

data class GameSettings(
    /** Base scroll speed multiplier (user setting, 0.5..4.0). */
    val scrollSpeed: Float = 1.0f,
    /** Positive values make the judged time later to compensate for input latency. */
    val inputOffsetMs: Double = 0.0,
    val autoPlay: Boolean = false,
    /** Override windows; null = derive from SCOREMODE. */
    val windowsOverride: Triple<Double, Double, Double>? = null,
    /** Runtime playback rate (practice). */
    val speed: Float = 1.0f
)

data class ActiveRoll(
    val note: TjaNote,
    val hits: Int
)

/**
 * Deterministic chart state machine. Rendering and audio only observe this class;
 * all judgement, branch, score, gauge and roll state lives here.
 */
class GameEngine(
    private val course: TjaCourse,
    val settings: GameSettings
) {
    companion object {
        private const val AUTOPLAY_ROLL_INTERVAL_MS = 60.0
        private const val MANUAL_ROLL_INTERVAL_MS = 30.0
    }

    val windows = settings.windowsOverride ?: judgeWindows(course.scoreMode)

    private data class NoteKey(
        val id: Int,
        val timeMs: Double,
        val type: NoteType,
        val branch: Int,
        val measure: Int
    )

    private fun keyOf(n: TjaNote) = NoteKey(n.id, n.timeMs, n.type, n.branch, n.measureIndex)

    // Branches are unresolved until their branch time is reached. This prevents
    // the renderer and miss processor from exposing the normal branch early.
    private val branchChoices = ArrayList<Int>()
    private var builtForChoices: List<Int> = emptyList()

    var activeNotes: List<TjaNote> = emptyList()
        private set
    private var noteState = ArrayList<NoteState>()
    private var pendingFrom = 0
    private val stateByKey = HashMap<NoteKey, NoteState>()

    private val rollHits = HashMap<NoteKey, Int>()
    private val manualRollLastHit = HashMap<NoteKey, Double>()
    private val poppedRolls = HashSet<NoteKey>()
    private var activeRollKey: NoteKey? = null

    var nowMs = 0.0
        private set

    var score = 0
        private set
    var combo = 0
        private set
    var maxCombo = 0
        private set
    var countPerfect = 0
        private set
    var countGood = 0
        private set
    var countBad = 0
        private set
    var countRollHits = 0
        private set
    var countAdlib = 0
        private set
    var countMine = 0
        private set
    var countMineAvoid = 0
        private set
    var gauge = 0.0
        private set
    var currentBranch = 0
        private set

    /** True when a parser event belongs to the currently selected chart path. */
    fun isBranchEventActive(branch: Int, segmentIndex: Int): Boolean =
        branch < 0 || (segmentIndex < 0 && branch == currentBranch) ||
            branchChoices.getOrNull(segmentIndex) == branch

    var lastJudge: Judge? = null
        private set
    var lastJudgeTime = -1e9
        private set

    // Metrics used by the next branch condition.
    private var bmGreat = 0
    private var bmGood = 0
    private var bmBad = 0
    private var bmRoll = 0
    private var bmBalloon = 0
    private var bmBigGreat = 0
    private var bmBigGood = 0
    private var bmBigBad = 0
    private var bmBigRoll = 0
    private var bmBigBalloon = 0
    private var sectionIdx = 0
    private var appliedSectionEvents = BooleanArray(0)
    private var levelHoldIdx = 0
    private var levelHold = false

    var finished = false
        private set
    var gogo: Boolean = false
        private set

    /** Monotonic count used by the renderer to observe balloon completion. */
    var balloonPopCount = 0
        private set

    /** Number of judgeable chips in the currently resolved chart path.
     *  Cached per rebuild; the frame loop reads this every frame. */
    var totalJudgeNotes: Int = 0
        private set

    /** End of the last note in the resolved chart path, cached per rebuild. */
    var activeChartEndMs = 0.0
        private set

    /** Kept as a separate property for the HUD/API contract. */
    val totalNotes: Int
        get() = course.noteCountIncludingBranch(branchChoices)

    /** The OpenTaiko roll/balloon HUD currently owning the input window. */
    fun activeRoll(timeMs: Double): ActiveRoll? {
        val index = activeNotes.indices.firstOrNull { i ->
            val note = activeNotes[i]
            note.type.isRoll &&
                noteState.getOrNull(i) == NoteState.PENDING &&
                timeMs >= note.timeMs && timeMs <= note.endTimeMs
        } ?: return null
        val note = activeNotes[index]
        return ActiveRoll(note, rollHits[keyOf(note)] ?: 0)
    }

    private var judgeableCount = 0

    private fun rebuildActive() {
        if (branchChoices == builtForChoices && activeNotes.isNotEmpty()) return

        val previous = HashMap<NoteKey, NoteState>()
        for (i in activeNotes.indices) previous[keyOf(activeNotes[i])] = noteState.getOrNull(i) ?: NoteState.PENDING

        val merged = ArrayList<TjaNote>(course.notes.size + course.branchNotes.sumOf { it.size })
        merged.addAll(course.notes)
        for ((pointIndex, point) in course.branchPoints.withIndex()) {
            val choice = branchChoices.getOrNull(pointIndex) ?: continue
            val notes = course.branchSegments.getOrNull(point.segmentIndex)?.getOrNull(choice) ?: continue
            merged.addAll(notes)
        }
        merged.sortWith(compareBy<TjaNote> { it.timeMs }.thenBy { it.id }.thenBy { it.measureIndex })

        activeNotes = merged
        noteState = ArrayList(merged.size)
        for (n in merged) {
            val key = keyOf(n)
            noteState.add(previous[key] ?: stateByKey[key] ?: NoteState.PENDING)
        }
        pendingFrom = noteState.indexOfFirst { it == NoteState.PENDING }
            .let { if (it < 0) merged.size else it }
        builtForChoices = branchChoices.toList()
        judgeableCount = activeNotes.count { it.isJudgeable() }
        totalJudgeNotes = judgeableCount
        activeChartEndMs = activeNotes.maxOfOrNull { maxOf(it.timeMs, it.endTimeMs) } ?: 0.0

        if (activeRollKey != null && merged.none { keyOf(it) == activeRollKey }) activeRollKey = null
    }

    fun start() {
        branchChoices.clear()
        builtForChoices = listOf(Int.MIN_VALUE)
        activeNotes = emptyList()
        noteState.clear()
        stateByKey.clear()
        rollHits.clear()
        manualRollLastHit.clear()
        poppedRolls.clear()
        activeRollKey = null
        rebuildActive()

        nowMs = 0.0
        score = 0; combo = 0; maxCombo = 0
        countPerfect = 0; countGood = 0; countBad = 0; countRollHits = 0
        countAdlib = 0; countMine = 0; countMineAvoid = 0
        gauge = if (course.gaugeType == GaugeType.NORMAL) 0.0 else 100.0
        currentBranch = 0; finished = false; gogo = false
        balloonPopCount = 0
        resetBranchMetrics()
        sectionIdx = 0
        appliedSectionEvents = BooleanArray(course.sectionEvents.size)
        levelHoldIdx = 0
        levelHold = false
        lastJudge = null; lastJudgeTime = -1e9
        danLives = null
        danFailureSegment = -1
        if (course.course.isTower) initTowerLives()
    }

    /** One unrounded great increment for the currently selected OpenTaiko branch. */
    private fun rawGaugeUnit(branch: Int = currentBranch): Double {
        val effectiveBranch = if (branch in 0..2) branch else currentBranch
        val noteCount = (course.totalNotes + course.branchNotes.getOrNull(effectiveBranch).orEmpty()
            .count { it.isJudgeable() }).coerceAtLeast(1)
        val gaugeRate = when (course.level) {
            in 0..7 -> 70.7
            8 -> 70.0
            9, 10 -> 75.0
            11 -> 78.5
            12 -> 80.5
            else -> 82.0
        }
        return 10000.0 / (noteCount * gaugeRate)
    }

    /** One rounded great increment for the currently selected OpenTaiko branch. */
    private fun gaugeUnit(branch: Int = currentBranch): Double =
        roundGaugeDelta(rawGaugeUnit(branch), course.gaugeIncreaseMode)

    private fun mineDamage(branch: Int = currentBranch): Double = when (course.boomRule) {
        BoomRule.SCALE -> -kotlin.math.abs(course.boomRuleValue)
        BoomRule.RATIO -> -kotlin.math.abs(course.boomRuleValue * gaugeUnit(branch))
        BoomRule.FATAL -> 0.0
    }

    private fun changeGauge(delta: Double) {
        gauge = java.lang.Math.rint((gauge + delta) * 100000.0) / 100000.0
        gauge = gauge.coerceIn(0.0, 100.0)
        // OpenTaiko stops a Hard/Extreme run as soon as the soul gauge reaches
        // zero; a normal gauge may remain empty until the chart ends.
        if (course.gaugeType != GaugeType.NORMAL && gauge <= 0.0) finished = true
    }

    /** Advance chart state to an absolute song time. Calls may skip frames safely. */
    fun update(t: Double) {
        if (t.isNaN()) return
        nowMs = t
        rebuildActive()
        processLevelHoldsThrough(t)
        if (finished) {
            gogo = gogoAt(t)
            return
        }

        // A large frame jump must still process notes before each branch decision.
        for (i in course.branchPoints.indices) {
            if (i < branchChoices.size) continue
            val point = course.branchPoints[i]
            if (t < point.timeMs) break
            processSectionsThrough(point.timeMs)
            processUntil(point.timeMs)
            val choice = if (levelHold) currentBranch else evaluateBranch(point)
            branchChoices.add(choice)
            currentBranch = choice
            if (point.levelHoldBranches.contains(choice)) levelHold = true
            rebuildActive()
        }

        processSectionsThrough(t)
        processUntil(t)
        gogo = gogoAt(t)

        val lastChartTime = maxOf(
            course.chartEndTimeMs,
            course.segmentEndTimes.maxOrNull() ?: 0.0,
            activeChartEndMs
        )
        if (t >= lastChartTime + 1500.0) finished = true
    }

    private fun processSectionsThrough(t: Double) {
        val events = course.sectionEvents
        if (events.isNotEmpty()) {
            // Branch-local SECTION events share one timeline, but only become
            // active after that segment's branch choice is known. Do not
            // consume inactive events permanently while resolving a branch.
            for (index in events.indices) {
                if (appliedSectionEvents.getOrNull(index) == true) continue
                val event = events[index]
                if (event.timeMs > t) continue
                if (isBranchEventActive(event.branch, event.segmentIndex)) {
                    resetBranchMetrics()
                    appliedSectionEvents[index] = true
                }
            }
            sectionIdx = events.indexOfLast { it.timeMs <= t } + 1
            return
        }
        while (sectionIdx < course.sectionTimes.size && course.sectionTimes[sectionIdx] <= t) {
            resetBranchMetrics()
            sectionIdx++
        }
    }

    private fun gogoAt(t: Double): Boolean = course.gogoRanges.any {
        isBranchEventActive(it.branch, it.segmentIndex) && t >= it.start && t < it.end
    }

    private fun processLevelHoldsThrough(t: Double) {
        while (levelHoldIdx < course.levelHoldTimes.size && course.levelHoldTimes[levelHoldIdx] <= t) {
            levelHold = true
            levelHoldIdx++
        }
    }

    /** Process autoplay, expired notes and roll state without evaluating branches. */
    private fun processUntil(t: Double) {
        nowMs = t
        if (settings.autoPlay) {
            for (i in activeNotes.indices) {
                if (noteState[i] != NoteState.PENDING) continue
                val n = activeNotes[i]
                when {
                    n.isJudgeable() && n.timeMs <= t -> judgeNote(i, Judge.PERFECT, n.timeMs)
                    n.type.isRoll -> autoplayRoll(i, t)
                    n.type == NoteType.ADLIB && n.timeMs <= t -> registerAdlib(i)
                    n.type == NoteType.MINE && n.timeMs <= t -> registerMineAvoid(i)
                }
            }
        }

        val badWindow = windows.third
        for (i in activeNotes.indices) {
            if (finished) break // a tower abort or hard-gauge death stops the run mid-frame
            if (noteState[i] != NoteState.PENDING) continue
            val n = activeNotes[i]
            when {
                n.isJudgeable() && t > n.timeMs + badWindow -> judgeNote(i, Judge.BAD, t)
                n.type == NoteType.ADLIB && t > n.timeMs + badWindow -> markDone(i)
                n.type == NoteType.MINE && t > n.timeMs + badWindow -> registerMineAvoid(i)
                n.type.isRoll && !settings.autoPlay && t > n.endTimeMs -> finishRoll(i)
            }
        }
        advancePending()
    }

    private fun autoplayRoll(idx: Int, t: Double) {
        val n = activeNotes[idx]
        if (t < n.timeMs) return
        val key = keyOf(n)
        val until = minOf(t, maxOf(n.timeMs, n.endTimeMs))
        val desired = floor((until - n.timeMs).coerceAtLeast(0.0) / AUTOPLAY_ROLL_INTERVAL_MS).toInt() + 1
        val cap = if (n.type.isBalloon) n.balloonHits.coerceAtLeast(1) else desired
        val target = minOf(desired, cap)
        val previous = rollHits[key] ?: 0
        for (hit in previous until target) {
            registerRollHit(idx, n.timeMs + hit * AUTOPLAY_ROLL_INTERVAL_MS)
        }
        if (n.type.isBalloon && (rollHits[key] ?: 0) >= n.balloonHits) {
            popRoll(idx)
        } else if (t >= n.endTimeMs) {
            finishRoll(idx)
        }
    }

    private fun registerRollHit(idx: Int, eventTime: Double): Boolean {
        if (idx !in activeNotes.indices || noteState[idx] != NoteState.PENDING) return false
        val n = activeNotes[idx]
        val key = keyOf(n)
        rollHits[key] = (rollHits[key] ?: 0) + 1
        countRollHits++
        bmRoll++
        val isBigForBranch = n.type.big || n.type == NoteType.KUSUDAMA
        if (isBigForBranch) bmBigRoll++
        if (n.type.isBalloon) {
            bmBalloon++
            if (isBigForBranch) bmBigBalloon++
        }
        val points = if (n.type.big) 360.0 else 300.0
        addScore(applyGogo(points, n.gogo).toInt())
        activeRollKey = key
        return true
    }

    private fun popRoll(idx: Int) {
        if (idx !in activeNotes.indices) return
        val n = activeNotes[idx]
        val key = keyOf(n)
        if (poppedRolls.add(key)) {
            balloonPopCount++
            if (n.type == NoteType.FUSE_ROLL) countMineAvoid++
            addScore(applyGogo(if (n.type == NoteType.KUSUDAMA) 5000.0 else 1000.0, n.gogo).toInt())
        }
        markDone(idx)
        if (activeRollKey == key) activeRollKey = null
    }

    private fun finishRoll(idx: Int) {
        if (idx !in activeNotes.indices) return
        val n = activeNotes[idx]
        val key = keyOf(n)
        if (n.type == NoteType.FUSE_ROLL && !poppedRolls.contains(key)) {
            // OpenTaiko treats an unbroken fuse roll as a mine, not as an
            // ordinary balloon miss.  It also breaks the combo and damages
            // the soul gauge without inflating the ordinary BAD count.
            countMine++
            combo = 0
            changeGauge(mineDamage(n.branch))
            lastJudge = Judge.BAD
            lastJudgeTime = nowMs
        }
        markDone(idx)
        if (activeRollKey == key) activeRollKey = null
    }

    private fun registerAdlib(idx: Int) {
        if (idx !in activeNotes.indices || noteState[idx] != NoteState.PENDING) return
        countAdlib++
        markDone(idx)
    }

    private fun registerMineAvoid(idx: Int) {
        if (idx !in activeNotes.indices || noteState[idx] != NoteState.PENDING) return
        countMineAvoid++
        markDone(idx)
    }

    private fun markDone(idx: Int) {
        if (idx !in noteState.indices || noteState[idx] != NoteState.PENDING) return
        noteState[idx] = NoteState.DONE
        stateByKey[keyOf(activeNotes[idx])] = NoteState.DONE
    }

    private fun advancePending() {
        while (pendingFrom < noteState.size && noteState[pendingFrom] != NoteState.PENDING) pendingFrom++
    }

    private fun judgeNote(idx: Int, judge: Judge, eventTime: Double) {
        if (idx !in activeNotes.indices || noteState[idx] != NoteState.PENDING) return
        val n = activeNotes[idx]
        when (judge) {
            Judge.PERFECT -> {
                countPerfect++; combo++; bmGreat++
                if (n.type.big) bmBigGreat++
            }
            Judge.GOOD -> {
                countGood++; combo++; bmGood++
                if (n.type.big) bmBigGood++
            }
            Judge.BAD -> {
                countBad++; combo = 0; bmBad++
                if (n.type.big) bmBigBad++
            }
        }
        maxCombo = maxOf(maxCombo, combo)
        if (judge != Judge.BAD) addScore(judgeScore(judge, n, combo))
        updateGauge(judge, n.branch)
        if (judge == Judge.BAD) towerDamage()
        lastJudge = judge
        lastJudgeTime = eventTime
        markDone(idx)
    }

    // ---- Tower mode: each 不可 costs one life; zero lives aborts the climb ----

    var towerLivesMax = 0
        private set
    var towerLives = 0
        private set
    var towerFailed = false
        private set

    private fun towerDamage() {
        if (!course.course.isTower || towerLives <= 0) return
        towerLives--
        if (towerLives <= 0) {
            towerFailed = true
            finished = true // CFloorManagement: 0 lives => EStageAbort.FailedStop
        }
    }

    private fun initTowerLives() {
        // CTja default: a missing or non-positive LIFE header means 5 lives.
        towerLivesMax = (course.towerLives ?: 0).takeIf { it > 0 } ?: 5
        towerLives = towerLivesMax
        towerFailed = false
    }

    private fun updateGauge(judge: Judge, branch: Int = currentBranch) {
        when (course.gaugeType) {
            GaugeType.NORMAL -> {
                val unit = rawGaugeUnit(branch)
                changeGauge(roundGaugeDelta(when (judge) {
                    Judge.PERFECT -> unit
                    Judge.GOOD -> 0.5 * unit
                    Judge.BAD -> -0.625 * unit * if (course.level <= 8) 1.0 else 3.2
                }, course.gaugeIncreaseMode))
            }
            GaugeType.HARD, GaugeType.EXTREME -> {
                val unit = rawGaugeUnit(branch)
                when (judge) {
                    Judge.PERFECT -> changeGauge(roundGaugeDelta(unit, course.gaugeIncreaseMode))
                    Judge.GOOD -> changeGauge(roundGaugeDelta(0.5 * unit, course.gaugeIncreaseMode))
                    Judge.BAD -> changeGauge(-hardGaugeMissDamage(course.course.index, course.level))
                }
            }
        }
    }

    /** OpenTaiko-style score ladders for the three TJA score modes. */
    private fun judgeScore(judge: Judge, n: TjaNote, combo: Int): Int {
        val base = when (course.scoreMode) {
            0 -> if (combo < 200) 1000.0 else 2000.0
            2 -> {
                val multiplier = when {
                    combo < 10 -> 0
                    combo < 30 -> 1
                    combo < 50 -> 2
                    combo < 100 -> 4
                    else -> 8
                }
                course.scoreInit + course.scoreDiff * multiplier.toDouble()
            }
            else -> (course.scoreInit + course.scoreDiff * minOf(combo / 10, 10)).toDouble()
        }
        val quality = if (judge == Judge.GOOD) 0.5 else 1.0
        val multiplier = quality * if (n.type.big) 2.0 else 1.0
        val value = applyGogo(base * multiplier, n.gogo)
        val rounded = if (course.scoreMode == 1 || course.scoreMode == 2) {
            floor(value / 10.0) * 10.0
        } else {
            floor(value)
        }
        return rounded.toInt()
    }

    private fun applyGogo(value: Double, active: Boolean): Double = if (active) value * 1.2 else value

    private fun addScore(value: Int) {
        score += value.coerceAtLeast(0)
    }

    /** Player hit. Returns a judgement for ordinary notes; roll ticks return null. */
    fun tap(t: Double, don: Boolean): Judge? {
        if (settings.autoPlay) return null
        update(t)
        if (finished) return null
        val judgeTime = t + settings.inputOffsetMs
        val badWindow = windows.third

        // Continue the roll already under the player's stick before looking for a chip.
        val activeIdx = activeRollKey?.let { key -> activeNotes.indexOfFirst { keyOf(it) == key } } ?: -1
        if (activeIdx >= 0 && noteState[activeIdx] == NoteState.PENDING) {
            val n = activeNotes[activeIdx]
            if (judgeTime in n.timeMs..n.endTimeMs) {
                val key = keyOf(n)
                val last = manualRollLastHit[key] ?: Double.NEGATIVE_INFINITY
                if (judgeTime - last >= MANUAL_ROLL_INTERVAL_MS) {
                    manualRollLastHit[key] = judgeTime
                    registerRollHit(activeIdx, judgeTime)
                    if (n.type.isBalloon &&
                        (rollHits[key] ?: 0) >= n.balloonHits
                    ) popRoll(activeIdx)
                }
                return null
            }
            activeRollKey = null
        }

        // A roll can be entered by the first tap anywhere in its active interval.
        for (i in pendingFrom until activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > judgeTime) break
            if (noteState[i] == NoteState.PENDING && n.type.isRoll && judgeTime <= n.endTimeMs) {
                activeRollKey = keyOf(n)
                manualRollLastHit[keyOf(n)] = judgeTime
                registerRollHit(i, judgeTime)
                val key = keyOf(n)
                if (n.type.isBalloon &&
                    (rollHits[key] ?: 0) >= n.balloonHits
                ) popRoll(i)
                return null
            }
        }

        var bestIdx = -1
        var bestDt = Double.MAX_VALUE
        for (i in pendingFrom until activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > judgeTime + badWindow) break
            if (noteState[i] != NoteState.PENDING || !n.isJudgeable()) continue
            if (!matchesSide(n, don)) continue
            val dt = abs(n.timeMs - judgeTime)
            if (dt <= badWindow && dt < bestDt) {
                bestIdx = i
                bestDt = dt
            }
        }
        if (bestIdx >= 0) {
            val judge = judgeFromDt(bestDt)
            judgeNote(bestIdx, judge, t)
            return judge
        }

        // Mines are hit-detectable but do not add to the bad counter.
        for (i in pendingFrom until activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > judgeTime + badWindow) break
            if (noteState[i] == NoteState.PENDING && n.type == NoteType.MINE && abs(n.timeMs - judgeTime) <= badWindow) {
                markDone(i)
                countMine++
                combo = 0
                changeGauge(mineDamage(n.branch))
                lastJudge = Judge.BAD
                lastJudgeTime = t
                return Judge.BAD
            }
        }
        // ADLIBs are nearest-judged and accept either drum side, but do not
        // consume a normal note's judgement or break its combo.
        for (i in pendingFrom until activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > judgeTime + badWindow) break
            if (noteState[i] == NoteState.PENDING && n.type == NoteType.ADLIB && abs(n.timeMs - judgeTime) <= badWindow) {
                registerAdlib(i)
                return null
            }
        }
        advancePending()
        return null
    }

    private fun matchesSide(n: TjaNote, don: Boolean): Boolean = when (n.type) {
        NoteType.DON, NoteType.DON_BIG, NoteType.DON_HAND -> don
        NoteType.KAT, NoteType.KAT_BIG, NoteType.KAT_HAND -> !don
        NoteType.KADON -> true
        else -> true
    }

    private fun judgeFromDt(dt: Double): Judge = when {
        dt <= windows.first -> Judge.PERFECT
        dt <= windows.second -> Judge.GOOD
        else -> Judge.BAD
    }

    private fun evaluateBranch(point: BranchPoint): Int {
        if (point.condType.isBlank()) return currentBranch
        val useBig = point.bigOnly
        val useRegular = point.regularOnly
        fun selected(total: Int, big: Int): Int = when {
            useBig -> big
            useRegular -> (total - big).coerceAtLeast(0)
            else -> total
        }
        val great = selected(bmGreat, bmBigGreat)
        val good = selected(bmGood, bmBigGood)
        val bad = selected(bmBad, bmBigBad)
        val judged = great + good + bad
        val accuracy = if (judged == 0) 0.0 else (great + good * 0.5) / judged * 100.0
        val perfectPercent = if (judged == 0) 0.0 else great.toDouble() / judged * 100.0
        val value = when (point.condType.lowercase()) {
            "p" -> accuracy
            "pp" -> perfectPercent
            "jb" -> bad.toDouble()
            "r" -> selected(bmRoll, bmBigRoll).toDouble()
            "rb" -> selected(bmBalloon, bmBigBalloon).toDouble()
            "s" -> score.toDouble().coerceAtLeast(0.0)
            "d", "jp" -> great.toDouble()
            "jg" -> good.toDouble()
            else -> return currentBranch
        }
        val n = point.thresholdNormal
        val e = point.thresholdExpert
        return if (!point.lessThan) {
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
        bmGreat = 0; bmGood = 0; bmBad = 0
        bmRoll = 0; bmBalloon = 0
        bmBigGreat = 0; bmBigGood = 0; bmBigBad = 0
        bmBigRoll = 0; bmBigBalloon = 0
    }

    /** Marks a #SECTION point (metrics reset). */
    fun section(t: Double) {
        processSectionsThrough(t)
    }

    /** Indices of notes visible in [fromMs, toMs] for rendering. The returned
     *  list is a shared buffer reused across frames: consume it before the
     *  next call (single draw pass per frame, P1 then P2 sequentially). */
    private val visibleIdxBuf = ArrayList<Int>()
    fun visibleNoteIndices(fromMs: Double, toMs: Double): List<Int> {
        visibleIdxBuf.clear()
        val start = (pendingFrom - 8).coerceAtLeast(0)
        for (i in start until activeNotes.size) {
            val n = activeNotes[i]
            if (n.timeMs > toMs && n.endTimeMs > toMs) break
            if (n.endTimeMs >= fromMs && n.timeMs <= toMs) visibleIdxBuf.add(i)
        }
        return visibleIdxBuf
    }

    fun noteAt(idx: Int): TjaNote = activeNotes[idx]

    fun stateOf(idx: Int): NoteState = noteState.getOrNull(idx) ?: NoteState.DONE

    private fun isCleared(): Boolean = when {
        course.course.isTower -> !towerFailed
        course.gaugeType == GaugeType.NORMAL -> gauge >= clearGaugeThreshold(course.course.index, course.level)
        course.gaugeType == GaugeType.HARD -> gauge > 0.0
        else -> {
            val total = course.totalNotes.coerceAtLeast(1)
            val killZone = clearGaugeThreshold(course.course.index, course.level) *
                (countPerfect.toDouble() / total).coerceIn(0.0, 1.0)
            gauge > killZone
        }
    }

    fun result(): PlayResult {
        val examResults = danExamResults()
        return PlayResult(
            score = score,
            perfect = countPerfect,
            good = countGood,
            bad = countBad,
            rollHits = countRollHits,
            mine = countMine,
            mineAvoid = countMineAvoid,
            maxCombo = maxCombo,
            gauge = gauge,
            cleared = isCleared(),
            totalNotes = totalJudgeNotes,
            branch = currentBranch,
            fullCombo = countBad == 0 && countMine == 0,
            allPerfect = countBad == 0 && countMine == 0 && countGood == 0 && countPerfect == totalJudgeNotes,
            danExamResults = examResults,
            danFailedSegment = danFailureSegment,
            danFailureSongTitle = if (danFailureSegment >= 0) {
                course.danSongs.getOrNull(danFailureSegment)?.title
            } else null,
            danOverallStatus = danOverallStatus(examResults),
            towerFailed = towerFailed,
            towerLivesRemaining = if (course.course.isTower) towerLives else -1,
            towerLivesMax = if (course.course.isTower) towerLivesMax else -1
        )
    }

    /** Live counter snapshot for in-game dan exam displays. */
    fun danCounters(): DanCounters = DanCounters(
        gauge = gauge,
        score = score,
        perfect = countPerfect,
        good = countGood,
        bad = countBad,
        rollHits = countRollHits,
        adlib = countAdlib,
        mine = countMine,
        maxCombo = maxCombo,
        totalNotes = totalJudgeNotes,
        combo = combo
    )

    /**
     * Continuous dan exam judgment (Dan_Cert.cs judgeGeneric/judgeFailure).
     * Success locks as soon as the cumulative value reaches the red border;
     * a less-type exam locks failure on permanent overshoot; a more-type live
     * exam locks failure when the remaining notes can no longer bridge the gap
     * (amountRemainMax < red - Amount). Gauge/Score/PercentPerfect are only
     * judged at the song or chart end, and branched charts defer failure.
     */
    fun danJudgeTick() {
        if (!course.course.isDan || danFailureSegment >= 0 || course.hasBranch || finished) return
        val lives = danLivesOrInit()
        if (lives.isEmpty()) return
        val counters = danCounters()
        val remaining = pendingJudgeable()
        for (live in lives) {
            if (live.locked != null) continue
            val exam = live.exam
            val red = exam.redValue.takeIf { it >= 0 } ?: continue
            val value = danExamValue(exam, counters)
            if (exam.less) {
                if (value > red) {
                    live.locked = DanExamStatus.FAILURE
                    danFailureSegment = live.segment
                    finished = true // the medley aborts like OpenTaiko's 失格
                }
            } else {
                if (value >= red) {
                    live.locked = DanExamStatus.SUCCESS
                    continue
                }
                if (danLiveFailureType(exam.type)) {
                    val potential = danRemainingPotential(exam.type, counters, remaining)
                    if (potential < red - value) {
                        live.locked = DanExamStatus.FAILURE
                        danFailureSegment = live.segment
                        finished = true
                    }
                }
            }
        }
    }

    private fun danLivesOrInit(): List<DanLive> {
        danLives?.let { return it }
        val lives = course.danSongs.flatMapIndexed { index, song ->
            song.exams.map { DanLive(index, it) }
        }
        danLives = lives
        return lives
    }

    /** Types whose failure is monitored live (Dan_Cert judgeFailureEveryTime). */
    private fun danLiveFailureType(type: DanExamType): Boolean = when (type) {
        DanExamType.JUDGE_PERFECT, DanExamType.JUDGE_GOOD, DanExamType.JUDGE_BAD,
        DanExamType.COMBO, DanExamType.JUDGE_ALIB, DanExamType.JUDGE_MINE,
        DanExamType.ROLL, DanExamType.HIT, DanExamType.ACCURACY -> true
        DanExamType.GAUGE, DanExamType.SCORE, DanExamType.PERCENT_PERFECT -> false
    }

    /** Best-case final value assuming every remaining note helps. */
    private fun danRemainingPotential(type: DanExamType, counters: DanCounters, remaining: Int): Double =
        when (type) {
            DanExamType.ACCURACY -> {
                val total = counters.totalNotes.coerceAtLeast(1)
                ((counters.perfect + remaining) * 100.0 + counters.good * 50.0) / total
            }
            DanExamType.COMBO -> counters.combo + remaining.toDouble()
            DanExamType.HIT -> counters.perfect + counters.good + counters.rollHits + remaining
            DanExamType.JUDGE_PERFECT -> counters.perfect + remaining
            DanExamType.JUDGE_GOOD -> counters.good + remaining
            DanExamType.JUDGE_BAD, DanExamType.JUDGE_MINE, DanExamType.JUDGE_ALIB -> counters.bad + remaining
            DanExamType.ROLL -> counters.rollHits + remaining
            else -> counters.gauge
        }.toDouble()

    private class DanLive(val segment: Int, val exam: DanExam) {
        var locked: DanExamStatus? = null
    }

    private var danLives: List<DanLive>? = null

    /** Segment index whose exam made the dan run unqualifiable; -1 while alive. */
    var danFailureSegment = -1
        private set

    private fun pendingJudgeable(): Int {
        var count = 0
        for (i in pendingFrom until activeNotes.size) {
            if (noteState[i] == NoteState.PENDING && activeNotes[i].isJudgeable()) count++
        }
        return count
    }

    /** Final evaluation of every exam slot; continuous locks take precedence. */
    private fun danExamResults(): List<DanExamResult> {
        if (!course.course.isDan) return emptyList()
        val counters = danCounters()
        val lives = danLives
        return course.danSongs.flatMapIndexed { segmentIndex, song ->
            song.exams.map { exam ->
                val live = lives?.firstOrNull { it.segment == segmentIndex && it.exam == exam }
                val status = live?.locked ?: evaluateDanExam(exam, counters)
                DanExamResult(exam, song.title, danExamValue(exam, counters), status)
            }
        }
    }

    /** 金合格 / 赤合格 / 失格 for the whole medley; null outside Dan-i. */
    private fun danOverallStatus(rows: List<DanExamResult>): DanExamStatus? {
        if (!course.course.isDan || rows.isEmpty()) return null
        return when {
            danFailureSegment >= 0 -> DanExamStatus.FAILURE
            rows.all { it.status == DanExamStatus.BETTER_SUCCESS } -> DanExamStatus.BETTER_SUCCESS
            rows.all { it.status != DanExamStatus.FAILURE } -> DanExamStatus.SUCCESS
            else -> DanExamStatus.FAILURE
        }
    }
}

enum class NoteState { PENDING, DONE }

/** 2P pairing: an EX-side course pairs with its NORMAL sibling and vice versa;
 *  a BOTH course is shared by both players. */
fun twoPlayerPartner(all: List<TjaCourse>, started: TjaCourse): TjaCourse = when (started.side) {
    Side.EX -> all.firstOrNull { it.side == Side.NORMAL && it.course.index == started.course.index } ?: started
    Side.NORMAL -> all.firstOrNull { it.side == Side.EX && it.course.index == started.course.index } ?: started
    Side.BOTH -> started
}

data class PlayResult(
    val score: Int,
    val perfect: Int,
    val good: Int,
    val bad: Int,
    val rollHits: Int,
    val mine: Int,
    val mineAvoid: Int,
    val maxCombo: Int,
    val gauge: Double,
    val cleared: Boolean,
    val totalNotes: Int,
    val branch: Int,
    val fullCombo: Boolean,
    val allPerfect: Boolean,
    val danExamResults: List<DanExamResult> = emptyList(),
    /** Segment index whose exam made the run unqualifiable; -1 when still alive. */
    val danFailedSegment: Int = -1,
    val danFailureSongTitle: String? = null,
    /** 金合格 / 赤合格 / 失格 for Dan-i; null outside Dan-i. */
    val danOverallStatus: DanExamStatus? = null,
    /** Tower mode: lives remaining / max at the end; -1 outside Tower. */
    val towerFailed: Boolean = false,
    val towerLivesRemaining: Int = -1,
    val towerLivesMax: Int = -1
)
