package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.GaugeIncreaseMode
import com.drawk.tjapocket.core.Judge
import com.drawk.tjapocket.core.NoteType
import com.drawk.tjapocket.core.ScrollMode
import com.drawk.tjapocket.core.TjaParser
import com.drawk.tjapocket.core.clearGaugeThreshold
import com.drawk.tjapocket.core.hardGaugeMissDamage
import com.drawk.tjapocket.core.roundGaugeDelta
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.charset.Charset

class TjaParserTest {

    private fun parse(tja: String) = TjaParser.parse(tja, "test.tja")

    /** Resolve a repo-root-relative file regardless of the test JVM working directory. */
    private fun repoFile(relative: String): File {
        var dir = File(System.getProperty("user.dir")).absoluteFile
        repeat(4) {
            val candidate = File(dir, relative)
            if (candidate.isFile) return candidate
            dir = dir.parentFile ?: return@repeat
        }
        return File(relative)
    }

    @Test fun officialOpenTaikoFixtureHasAllCoursesAndNotes() {
        val file = repoFile("OpenTaiko/publish/Songs/Taiko Drum Monster/Taiko Drum Monster.tja")
        assertTrue("official OpenTaiko fixture is missing: ${file.absolutePath}", file.isFile)
        val song = TjaParser.parse(TjaParser.decode(file.readBytes()), file.path)
        val summary = song.courses.joinToString { "${it.course.index}:${it.notes.size}" }
        assertEquals("official fixture course count; $summary", 4, song.courses.size)
        assertEquals(listOf(3, 2, 1, 0), song.courses.map { it.course.index })
        assertTrue("official fixture has empty course: $summary", song.courses.all { it.notes.isNotEmpty() })
    }

    @Test fun manualGateWideFixtureKeepsLongWindowsAndDenseNoteTimes() {
        val file = repoFile("manual_gate_wide.tja")
        assertTrue("manual gate fixture is missing: ${file.absolutePath}", file.isFile)
        val course = TjaParser.parse(TjaParser.decode(file.readBytes()), file.path).courses.single()
        assertEquals(18, course.notes.size)
        assertEquals(1000.0, course.notes[0].timeMs, 0.5)
        assertEquals(15000.0, course.notes[0].endTimeMs, 0.5)
        assertEquals(17000.0, course.notes[1].timeMs, 0.5)
        assertEquals(31222.2, course.notes[1].endTimeMs, 0.5)
        assertEquals(33000.0, course.notes[2].timeMs, 0.5)
        assertEquals(65000.0, course.chartEndTimeMs, 0.5)
    }

    @Test fun basicNotesAndTiming() {
        val song = parse("""
            TITLE:Test Song
            BPM:120
            WAVE:test.ogg
            OFFSET:-1.5
            COURSE:Oni
            LEVEL:8
            #START
            1122,
            1010,
            #END
        """.trimIndent())
        assertEquals("Test Song", song.title)
        assertEquals(120.0, song.bpm, 0.001)
        val c = song.courses[0]
        assertEquals(8, c.level)
        // measure = 4 beats at 120bpm = 2000ms, offset -1.5s => +1500ms shift
        val notes = c.notes
        assertEquals(6, notes.size)
        // first note at measure start + 0
        assertEquals(1500.0, notes[0].timeMs, 0.5)
        // second note at quarter measure = 500ms into measure
        assertEquals(2000.0, notes[1].timeMs, 0.5)
        assertEquals(NoteType.DON, notes[0].type)
        assertEquals(NoteType.DON, notes[1].type)
        assertEquals(NoteType.KAT, notes[2].type)
        assertEquals(NoteType.KAT, notes[3].type)
        // second measure starts at 3500
        assertEquals(3500.0, notes[4].timeMs, 0.5)
    }

    @Test fun bigAndSpecialNotes() {
        val song = parse("""
            BPM:60
            COURSE:3
            #START
            3457,
            5008,
            #END
        """.trimIndent())
        val n = song.courses[0].notes
        assertEquals(NoteType.DON_BIG, n[0].type)
        assertEquals(NoteType.KAT_BIG, n[1].type)
        assertEquals(NoteType.ROLL, n[2].type)
        assertEquals(NoteType.BALLOON, n[3].type)
        // measure = 4s at 60bpm: 3@0 4@1000 5@2000 7@3000 | 5@4000 8@7000
        assertEquals(2000.0, n[2].timeMs, 0.5)
        assertEquals(3000.0, n[2].endTimeMs, 0.5) // closed by balloon (next roll-family chip)
        assertEquals(3000.0, n[3].timeMs, 0.5)
        assertEquals(4000.0, n[4].timeMs, 0.5)
        assertEquals(7000.0, n[4].endTimeMs, 0.5) // closed by '8'
    }

    @Test fun bpmChangeAndMeasure() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            1010,
            #BPMCHANGE 60
            1010,
            #MEASURE 2/4
            1010,
            #END
        """.trimIndent())
        // "1010" = 2 notes (positions 0 and 2)
        val n = song.courses[0].notes
        assertEquals(0.0, n[0].timeMs, 0.5)
        assertEquals(1000.0, n[1].timeMs, 0.5)
        // measure2 at 2000, dur 4 beats@60bpm=4000
        assertEquals(2000.0, n[2].timeMs, 0.5)
        assertEquals(4000.0, n[3].timeMs, 0.5)
        assertEquals(60.0, n[2].bpm, 0.001)
        // measure3 2/4 at 60bpm = 2000ms, starts at 6000
        assertEquals(6000.0, n[4].timeMs, 0.5)
        assertEquals(7000.0, n[5].timeMs, 0.5)
    }

    @Test fun delayScrollGogo() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            #DELAY 1
            1111,
            #GOGOSTART
            2222,
            #GOGOEND
            #SCROLL 2
            11,
            #END
        """.trimIndent())
        val c = song.courses[0]
        val n = c.notes
        assertEquals(1000.0, n[0].timeMs, 0.5)
        assertTrue(c.gogoRanges.isNotEmpty())
        assertEquals(3000.0, c.gogoRanges[0].first, 1.0)
        assertEquals(2.0f, n[8].scroll)
        assertEquals(1.0f, n[0].scroll)
    }

    @Test fun scrollZeroAndComplexValueArePreserved() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            1,
            #SCROLL 0
            2,
            #SCROLL 1.5+0i
            1,
            #END
        """.trimIndent())
        val n = song.courses.single().notes
        assertEquals(0.0f, n[1].scroll)
        assertEquals(1.5f, n[2].scroll)
    }

    @Test fun branchMaster() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART p,6,8
            #N
            11,
            #E
            1122,
            #M
            1133,
            #BRANCHEND
            99,
            #END
        """.trimIndent())
        val c = song.courses[0]
        assertTrue(c.hasBranch)
        assertEquals(1, c.branchPoints.size)
        val bp = c.branchPoints[0]
        assertEquals("p", bp.condType)
        assertEquals(6.0, bp.thresholdNormal, 0.0)
        assertEquals(8.0, bp.thresholdExpert, 0.0)
        assertEquals(4, c.branchSegments[bp.segmentIndex][2].size)
        // engine picks master at start when autoplay full perfect from 0 notes -> 0 accuracy -> normal
        val eng = GameEngine(c, GameSettings(autoPlay = true))
        eng.start(); eng.update(0.0)
        // before branch point, choice not made
        // branch point time = 0 (at measure start) => choice at t>=0
        assertEquals(0, eng.currentBranch)
    }

    @Test fun normalGaugeMatchesOpenTaikoInitialAndPerNoteValues() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            LEVEL:1
            #START
            11,
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        engine.tap(0.0, don = true)

        val unit = 10000.0 / (2.0 * 70.7)
        assertEquals(unit, engine.gauge, 0.01)
        engine.update(course.notes[1].timeMs + 200.0)
        assertEquals(unit * 0.375, engine.gauge, 0.02)
    }

    @Test fun normalGaugeUsesTheFixedNormalBranchDenominatorBeforeSelection() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            LEVEL:1
            #START
            1,
            #BRANCHSTART p,101,101
            #N
            1,
            #E
            11111,
            #M
            111111,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        engine.tap(course.notes.single().timeMs, don = true)
        engine.update(course.branchPoints.single().timeMs + 1.0)

        assertEquals(0, engine.currentBranch)
        assertEquals(10000.0 / (2.0 * 70.7), engine.gauge, 0.02)
    }

    @Test fun hardGaugeMissDamageMatchesOpenTaikoDifficultyAndLevelOverrides() {
        assertEquals(4.5, hardGaugeMissDamage(0, 1), 0.0)
        assertEquals(5.0, hardGaugeMissDamage(1, 1), 0.0)
        assertEquals(6.0, hardGaugeMissDamage(2, 1), 0.0)
        assertEquals(6.5, hardGaugeMissDamage(3, 1), 0.0)
        assertEquals(6.5, hardGaugeMissDamage(4, 10), 0.0)
        assertEquals(7.5, hardGaugeMissDamage(3, 11), 0.0)
        assertEquals(8.0, hardGaugeMissDamage(3, 12), 0.0)
        assertEquals(8.5, hardGaugeMissDamage(3, 13), 0.0)
        assertEquals(8.5, hardGaugeMissDamage(3, 15), 0.0)
    }

    @Test fun hardGaugeUsesCourseSpecificMissDamageInTheEngine() {
        val course = parse("""
            .FORCEGAUGE:Hard
            BPM:60
            COURSE:Oni
            LEVEL:1
            #START
            1,
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.notes.single().timeMs + 200.0)

        assertEquals(1, engine.countBad)
        assertEquals(93.5, engine.gauge, 0.01)
    }

    @Test fun gaugeIncreaseModesMatchOpenTaikoRounding() {
        val raw = 1.23456789
        assertEquals(1.2345, roundGaugeDelta(raw, GaugeIncreaseMode.NORMAL), 0.0)
        assertEquals(1.2345, roundGaugeDelta(raw, GaugeIncreaseMode.FLOOR), 0.0)
        assertEquals(1.2346, roundGaugeDelta(raw, GaugeIncreaseMode.ROUND), 0.0)
        assertEquals(1.2346, roundGaugeDelta(raw, GaugeIncreaseMode.CEILING), 0.0)
        assertEquals(raw, roundGaugeDelta(raw, GaugeIncreaseMode.NOT_FIX), 0.0)

        val parsed = parse("""
            GAUGEINCR:Round
            BPM:120
            COURSE:Oni
            #START
            1,
            #END
        """.trimIndent()).courses.single()
        assertEquals(GaugeIncreaseMode.ROUND, parsed.gaugeIncreaseMode)
    }

    @Test fun scoreBranchUsesCumulativeScoreAfterSectionReset() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            LEVEL:1
            SCOREMODE:2
            SCOREINIT:300
            SCOREDIFF:120
            #START
            1,
            #SECTION
            #BRANCHSTART S,300,600
            #N
            1,
            #E
            1,
            #M
            1,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        engine.tap(course.notes.single().timeMs, don = true)
        engine.update(course.branchPoints.single().timeMs + 1.0)

        assertEquals(300, engine.score)
        assertEquals(1, engine.currentBranch)
    }

    @Test fun uppercaseRollBranchConditionCountsOnlyBigRolls() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            LEVEL:1
            #START
            5,
            #BRANCHSTART R,1,2
            #N
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        engine.tap(0.0, don = true)
        engine.update(course.branchPoints.single().timeMs + 1.0)

        assertTrue(course.branchPoints.single().bigOnly)
        assertEquals(0, engine.currentBranch)
    }

    @Test fun emptyBranchConditionKeepsTheCurrentBranch() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART
            #N
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.branchPoints.single().timeMs)
        assertEquals(0, engine.currentBranch)
        assertEquals("", course.branchPoints.single().condType)
    }

    @Test fun branchThresholdsAndMineRuleKeepDecimalOpenTaikoMetadata() {
        val course = parse("""
            .FORCEGAUGE:Hard
            .BOOMRULE:Ratio,2.5
            BPM:120
            COURSE:Oni
            #START
            1,
            #BRANCHSTART p,50.5,90.5
            #N
            C,
            #E
            C,
            #M
            C,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()

        assertEquals(50.5, course.branchPoints.single().thresholdNormal, 0.0)
        assertEquals(90.5, course.branchPoints.single().thresholdExpert, 0.0)
        assertEquals("HARD", course.gaugeType.name)
        assertEquals("RATIO", course.boomRule.name)
        assertEquals(2.5, course.boomRuleValue, 0.0)
    }

    @Test fun branchLessThan() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            11,
            #BRANCHSTART lp,20,40
            #N
            11,
            #E
            1122,
            #M
            1133,
            #BRANCHEND
            #END
        """.trimIndent())
        val c = song.courses[0]
        assertTrue(c.branchPoints[0].lessThan)
        // judge first measure perfectly then evaluate: accuracy 100 -> lessThan: 100 !< 40 -> normal(0)... 
        // per OpenTaiko Less: value < master → master; 100 < 40 false; 100 < 20 false -> normal
        val eng = GameEngine(c, GameSettings())
        eng.start()
        eng.update(0.0)
        val t0 = c.notes[0].timeMs
        eng.tap(t0, don = true); eng.tap(t0 + 500, don = true)
        eng.update(t0 + 2000) // branch point at 1000
        assertEquals(0, eng.currentBranch)
    }

    @Test fun branchAccuracyToExpert() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            1111,
            #BRANCHSTART p,50,90
            #N
            11,
            #E
            1122,
            #M
            1133,
            #BRANCHEND
            #END
        """.trimIndent())
        val c = song.courses[0]
        val eng = GameEngine(c, GameSettings())
        eng.start(); eng.update(0.0)
        val t0 = c.notes[0].timeMs
        // 3 perfect + 1 good => (3 + 0.5)/4 = 87.5% >= 50 -> expert, < 90
        eng.tap(t0, true); eng.tap(t0 + 500, true); eng.tap(t0 + 1000, true); eng.tap(t0 + 1400, true)
        eng.update(t0 + 2100)
        assertEquals(1, eng.currentBranch)
        // expert notes should be active (2 kats)
        assertTrue(eng.activeNotes.any { it.type == NoteType.KAT })
    }

    @Test fun multipleCourses() {
        val song = parse("""
            TITLE:Multi
            BPM:120
            WAVE:a.ogg
            COURSE:Easy
            LEVEL:2
            #START
            11,
            #END
            COURSE:Oni
            LEVEL:9
            #START
            3333,
            #END
        """.trimIndent())
        assertEquals(2, song.courses.size)
        assertEquals("かんたん", song.courses[0].course.displayName)
        assertEquals(0, song.courses[0].course.index)
        assertEquals(3, song.courses[1].course.index)
        assertEquals(9, song.courses[1].level)
    }

    @Test fun rollEndDefaultAndBalloonCounts() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            BALLOON:6,4
            #START
            7,
            7,
            59,
            #END
        """.trimIndent())
        val n = song.courses[0].notes
        assertEquals(6, n[0].balloonHits)
        assertEquals(4, n[1].balloonHits)
        assertEquals(NoteType.ROLL, n[2].type)
        assertEquals(NoteType.KUSUDAMA, n[3].type)
        assertEquals(4, n[3].balloonHits) // list exhausted -> last value repeats
    }

    @Test fun shiftedJisDecode() {
        val text = "TITLE:東方\nBPM:120\n#START\n11,\n#END\n"
        val bytes = text.toByteArray(Charset.forName("Shift_JIS"))
        val decoded = TjaParser.decode(bytes)
        assertEquals("東方", TjaParser.parse(decoded, "x.tja").title)
    }

    @Test fun globalHeadersKeepOpenTaikoHeadScrollAndChartVolumes() {
        val song = parse("""
            TITLE:Header compatibility
            BPM:120,5
            HEADSCROLL:2.5
            SONGVOL:37
            SEVOL:42
            COURSE:Oni
            #START
            1,
            #END
        """.trimIndent())
        assertEquals(120.5, song.bpm, 0.001)
        assertEquals(2.5f, song.headScroll, 0.001f)
        assertEquals(37, song.songVolume)
        assertEquals(42, song.seVolume)
        assertEquals(2.5f, song.courses.single().notes.single().scroll, 0.001f)
    }

    @Test fun chartHeaderVolumesClampWithoutCorruptingTheChart() {
        val song = parse("""
            BPM:120
            SONGVOL:-10
            SEVOL:140
            HEADSCROLL:0
            COURSE:Oni
            #START
            1,
            #END
        """.trimIndent())
        assertEquals(0, song.songVolume)
        assertEquals(100, song.seVolume)
        assertEquals(0f, song.headScroll, 0.001f)
        assertEquals(0f, song.courses.single().notes.single().scroll, 0.001f)
    }

    @Test fun oldStyleBranchRoundRobin() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART r,2,4
            11,
            1122,
            1133,
            22,
            #END
        """.trimIndent())
        val c = song.courses[0]
        assertTrue(c.hasBranch)
        // round robin: first line N, second E, third M, fourth common
        assertEquals(4, c.branchSegments[0][0].size) // "11," + "22," (round robin wraps)
        assertEquals(4, c.branchSegments[0][1].size)
        assertEquals(4, c.branchSegments[0][2].size)
        assertEquals(0, c.notes.size)
    }

    @Test fun commalessMeasureContinuation() {
        // real-world pattern (Taiko Drum Monster): measure without trailing comma
        // continues onto following lines, commands between fragments apply mid-measure
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            400000000000
            #SCROLL 2
            200000200000,
            11,
            #END
        """.trimIndent())
        val c = song.courses[0]
        // measure 1 = 12+12 = 24 chars, notes: 4@0, 2@12, 2@17
        val n = c.notes
        assertEquals(5, n.size)
        assertEquals(0.0, n[0].timeMs, 0.5)
        // second fragment at char 12 of 24 -> 1000ms; scroll 2 applied from there
        assertEquals(1000.0, n[1].timeMs, 0.5)
        assertEquals(2.0f, n[1].scroll)
        assertEquals(1.0f, n[0].scroll)
        // next measure starts at 2000
        assertEquals(2000.0, n[3].timeMs, 0.5)
    }

    @Test fun bomFullWidthCommandSpaceAndComments() {
        val song = parse("""
            ﻿TITLE:Spacing
            BPM:120　// metadata comment
            COURSE:Oni
            #START
            10
            #SCROLL　2 // command comment
            20,
            #END
        """.trimIndent())
        val n = song.courses.single().notes
        assertEquals("Spacing", song.title)
        assertEquals(2, n.size)
        assertEquals(0.0, n[0].timeMs, 0.5)
        assertEquals(1000.0, n[1].timeMs, 0.5)
        assertEquals(2.0f, n[1].scroll)
    }

    @Test fun courseHeadersDoNotLeakToNextCourse() {
        val song = parse("""
            BPM:120
            COURSE:Easy
            BALLOON:7
            #START
            7,
            #END
            COURSE:Oni
            #START
            7,
            #END
        """.trimIndent())
        assertEquals(7, song.courses[0].notes.single().balloonHits)
        assertEquals(5, song.courses[1].notes.single().balloonHits)
    }

    @Test fun branchEndUsesLastDefinedBranchClock() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART p,1,2
            #N
            #DELAY 1
            11,
            #E
            11,
            #M
            #MEASURE 2/4
            11,
            #BRANCHEND
            11,
            #SECTION
            #END
        """.trimIndent())
        val c = song.courses.single()
        assertEquals(1000.0, c.segmentEndTimes.single(), 0.5)
        assertEquals(1000.0, c.notes.first().timeMs, 0.5)
        assertEquals(2000.0, c.sectionTimes.single(), 0.5)
    }

    @Test fun branchEndClosesUnendedBranchRollBeforePostBranchDelay() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            #START
            #BRANCHSTART p,1,2
            #N
            5,
            #E
            1,
            #M
            1,
            #BRANCHEND
            #DELAY 1
            1,
            #END
        """.trimIndent()).courses.single()

        val branchRoll = course.branchSegments.single()[0].single()
        assertEquals(NoteType.ROLL, branchRoll.type)
        assertEquals(0.0, branchRoll.timeMs, 0.5)
        assertEquals(4000.0, branchRoll.endTimeMs, 0.5)
        assertEquals(5000.0, course.notes.single().timeMs, 0.5)
    }

    @Test fun sectionResetsBranchExamMetricsAtItsCursor() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            1,
            #SECTION
            #BRANCHSTART p,1,2
            #N
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.notes.single().timeMs)
        engine.tap(course.notes.single().timeMs, don = true)
        engine.update(course.branchPoints.single().timeMs + 1.0)

        // The perfect hit is before #SECTION, so it must not promote this branch.
        assertEquals(0, engine.currentBranch)
    }

    @Test fun lyricCommandsKeepCursorTimeAndBranchOwnership() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #LYRIC common
            1,
            #BRANCHSTART p,1,2
            #N
            #LYRIC normal
            1,
            #E
            #LYRIC expert
            1,
            #M
            #LYRIC master
            1,
            #BRANCHEND
            #LYRIC after
            1,
            #END
        """.trimIndent()).courses.single()

        assertEquals(5, course.lyrics.size)
        assertEquals(listOf("common", "normal", "expert", "master", "after"), course.lyrics.map { it.text })
        assertEquals(-1, course.lyrics[0].branch)
        assertEquals(0, course.lyrics[1].branch)
        assertEquals(1, course.lyrics[2].branch)
        assertEquals(2, course.lyrics[3].branch)
        assertEquals(-1, course.lyrics[4].branch)
        assertEquals(course.branchPoints.single().timeMs, course.lyrics[1].timeMs, 0.5)
        assertTrue(course.lyrics[4].timeMs > course.lyrics[1].timeMs)
    }

    @Test fun levelHoldLocksTheSelectedBranchForLaterDecisions() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART p,1,2
            #N
            #LEVELHOLD
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #BRANCHSTART p,1,2
            #N
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        assertTrue(course.branchPoints.first().levelHoldBranches.contains(0))
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.branchPoints[1].timeMs + 1.0)
        assertEquals(0, engine.currentBranch)
    }

    @Test fun unfinishedRollEndsAtChartCursor() {
        val song = parse("""
            BPM:60
            COURSE:Oni
            #START
            5,
            #END
        """.trimIndent())
        val roll = song.courses.single().notes.single()
        assertEquals(4000.0, roll.endTimeMs, 0.5)
    }

    @Test fun engineScoringAndMiss() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            SCOREINIT:300
            SCOREDIFF:100
            #START
            1111,
            #END
        """.trimIndent())
        val c = song.courses[0]
        val eng = GameEngine(c, GameSettings())
        eng.start()
        val t0 = c.notes[0].timeMs
        eng.update(t0)
        eng.tap(t0, true)
        assertEquals(1, eng.countPerfect)
        // miss the rest
        eng.update(t0 + 5000)
        assertEquals(3, eng.countBad)
        assertEquals(1, eng.maxCombo)
    }

    @Test fun engineRollTicks() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            50008,
            #END
        """.trimIndent())
        val c = song.courses[0]
        val eng = GameEngine(c, GameSettings())
        eng.start()
        val t = c.notes[0].timeMs
        eng.update(t - 100)
        var ticks = 0
        var tt = t
        while (tt < t + 1900) { eng.tap(tt, true); tt += 50; eng.update(tt); ticks++ }
        assertTrue("roll hits should accumulate: ${eng.countRollHits}", eng.countRollHits >= 10)
    }

    @Test fun retryStartsWithFreshJudgementState() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            1,
            #END
        """.trimIndent()).courses.single()
        val eng = GameEngine(course, GameSettings())
        repeat(2) {
            eng.start()
            eng.update(0.0)
            eng.tap(0.0, don = true)
            assertEquals(1, eng.result().perfect)
        }
    }

    @Test fun openTaikoExtendedNoteTypesAndCommands() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            ABCDEFGHI,
            #SCROLL -1.5-0.5i
            #SUDDEN 0.5 1.0
            #JPOSSCROLL 1 120+30i 1
            #BMSCROLL
            1,
            #END
        """.trimIndent())
        val c = song.courses.single()
        val first = c.notes.take(8).map { it.type }
        assertEquals(
            listOf(
                NoteType.DON_HAND, NoteType.KAT_HAND, NoteType.MINE,
                NoteType.FUSE_ROLL, NoteType.ADLIB, NoteType.KADON,
                NoteType.ROLL_CLAP, NoteType.ROLL_KAT
            ),
            first
        )
        assertEquals(-1.5f, c.notes[8].scroll)
        assertEquals(-0.5f, c.notes[8].scrollY)
        assertEquals(500.0, c.notes[8].suddenShowMs, 0.001)
        assertEquals(1000.0, c.notes[8].suddenMoveMs, 0.001)
        assertEquals(com.drawk.tjapocket.core.ScrollMode.BM, c.notes[8].scrollMode)
        assertEquals(1, c.jposScrolls.size)
        assertEquals(1000.0, c.jposScrolls.single().moveDurationMs, 0.001)
        assertEquals(120.0f, c.jposScrolls.single().deltaX, 0.001f)
        assertEquals(30.0f, c.jposScrolls.single().deltaY, 0.001f)
    }

    @Test fun openTaikoScrollModesRespectPreStartAndExitCommands() {
        val song = parse("""
            BPM:120
            #HBSCROLL
            COURSE:Oni
            #START
            1,
            #NMSCROLL
            1,
            #BMSCROLL
            1,
            #HBSCROLL
            1,
            #END
        """.trimIndent())
        val notes = song.courses.single().notes
        assertEquals(listOf(
            com.drawk.tjapocket.core.ScrollMode.HB,
            com.drawk.tjapocket.core.ScrollMode.NORMAL,
            com.drawk.tjapocket.core.ScrollMode.BM,
            com.drawk.tjapocket.core.ScrollMode.HB
        ), notes.map { it.scrollMode })
        assertTrue(notes[0].hb)
        assertTrue(!notes[1].hb)
        assertTrue(!notes[2].hb)
        assertTrue(notes[3].hb)
    }

    @Test fun directionChangesTheFollowingNotesLikeOpenTaiko() {
        val song = parse("""
            TITLE:Direction
            BPM:60
            #START
            #DIRECTION 1
            1,
            #DIRECTION 5
            1,
            #DIRECTION 7
            1,
            #DIRECTION 0
            1,
            #END
        """.trimIndent())
        val notes = song.courses.single().notes
        assertEquals(listOf(1, 5, 7, 0), notes.map { it.scrollDirection })
    }

    @Test fun directionStateDoesNotLeakAcrossBranchClocks() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            #START
            #DIRECTION 5
            #BRANCHSTART p,0,0
            #N
            1,
            #E
            #DIRECTION 2
            1,
            #M
            1,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val segment = course.branchSegments.single()
        assertEquals(5, segment[0].single().scrollDirection)
        assertEquals(2, segment[1].single().scrollDirection)
        assertEquals(5, segment[2].single().scrollDirection)
    }

    @Test fun musicalScrollClockTracksBpmChangesForBmAndHb() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BMSCROLL
            1,
            #BPMCHANGE 60
            1,
            #HBSCROLL
            1,
            #END
        """.trimIndent()).courses.single()
        assertEquals(listOf(0.0, 16.0, 32.0), course.notes.map { it.scrollPosition })
        assertEquals(24.0, course.musicalPositionAt(4000.0), 0.001)
        assertEquals(ScrollMode.BM, course.notes[0].scrollMode)
        assertEquals(ScrollMode.BM, course.notes[1].scrollMode)
        assertEquals(ScrollMode.HB, course.notes[2].scrollMode)
    }

    @Test fun suddenZeroDisablesPreviousEffectWithoutNORMResettingIt() {
        val disabled = parse("""
            BPM:120
            COURSE:Oni
            #START
            #SUDDEN 0.5 1.0
            1,
            #SUDDEN 0 0
            1,
            #END
        """.trimIndent()).courses.single().notes
        assertTrue(disabled[0].sudden)
        assertEquals(500.0, disabled[0].suddenShowMs, 0.001)
        assertEquals(1000.0, disabled[0].suddenMoveMs, 0.001)
        assertTrue(!disabled[1].sudden)

        val persistent = parse("""
            BPM:120
            COURSE:Oni
            #START
            #SUDDEN 0.5 1.0
            1,
            #NORM
            1,
            #END
        """.trimIndent()).courses.single().notes
        assertTrue(persistent.all { it.sudden })
    }

    @Test fun jposScrollTruncatesOverlappingMoveLikeCTja() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #JPOSSCROLL 2 100+40i
            1
            #JPOSSCROLL 3 90+30i 1
            1,
            #END
        """.trimIndent()).courses.single()
        assertEquals(2, course.jposScrolls.size)
        val first = course.jposScrolls[0]
        val second = course.jposScrolls[1]
        assertEquals(0.0, first.timeMs, 0.001)
        assertEquals(1000.0, first.moveDurationMs, 0.001)
        assertEquals(-50.0f, first.deltaX, 0.001f)
        assertEquals(-20.0f, first.deltaY, 0.001f)
        assertEquals(1000.0, second.timeMs, 0.001)
        assertEquals(3000.0, second.moveDurationMs, 0.001)
        assertEquals(90.0f, second.deltaX, 0.001f)
        assertEquals(30.0f, second.deltaY, 0.001f)
    }

    @Test fun midMeasureTimingUsesActiveBpmAndMeasureRatioPerCharacter() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            11
            #BPMCHANGE 60
            11,
            11
            #MEASURE 2/4
            11,
            #END
        """.trimIndent())
        val n = song.courses.single().notes
        // 120 BPM for the first half, then 60 BPM for the second half.
        assertEquals(0.0, n[0].timeMs, 0.5)
        assertEquals(500.0, n[1].timeMs, 0.5)
        assertEquals(1000.0, n[2].timeMs, 0.5)
        assertEquals(2000.0, n[3].timeMs, 0.5)
        // The following 2/4 measure starts at 3,000ms and has 2,000ms total.
        assertEquals(3000.0, n[4].timeMs, 0.5)
        assertEquals(4000.0, n[5].timeMs, 0.5)
        assertEquals(5000.0, n[6].timeMs, 0.5)
        assertEquals(5500.0, n[7].timeMs, 0.5)
    }

    @Test fun nonRollChipClosesAnUnendedRoll() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            51,
            #END
        """.trimIndent())
        val n = song.courses.single().notes
        assertEquals(NoteType.ROLL, n[0].type)
        assertEquals(1000.0, n[0].endTimeMs, 0.5)
    }

    @Test fun branchConditionPreservesTypeAndBigOnly() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART P,5,10
            #N
            1,
            #E
            1,
            #M
            1,
            #BRANCHEND
            #END
        """.trimIndent())
        val point = song.courses.single().branchPoints.single()
        assertEquals("p", point.condType)
        assertTrue(point.bigOnly)
    }

    @Test fun regularOnlyBranchConditionUsesOnlyRegularNotes() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            #START
            18,
            #BRANCHSTART p-P,90,95
            #N
            1,
            #E
            1,
            #M
            1,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        val point = course.branchPoints.single()
        assertTrue(point.regularOnly)
        assertTrue(!point.bigOnly)

        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.notes.first().timeMs)
        engine.tap(course.notes.first().timeMs, don = true)
        engine.update(point.timeMs + 1.0)

        // The regular note is perfect while the unplayed big note is bad;
        // p-P must ignore the big-note miss and select master.
        assertEquals(2, engine.currentBranch)
    }

    @Test fun scoreModeTwoHasNonZeroComboLadderScore() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            SCOREMODE:2
            SCOREINIT:300
            SCOREDIFF:120
            #START
            1,
            #END
        """.trimIndent())
        val c = song.courses.single()
        val engine = GameEngine(c, GameSettings())
        engine.start()
        engine.update(0.0)
        engine.tap(0.0, don = true)
        assertEquals(300, engine.score)
        assertEquals(1, engine.countPerfect)
    }

    @Test fun scoreLaddersSwitchAtTheCurrentCombo() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            SCOREMODE:2
            SCOREINIT:300
            SCOREDIFF:120
            #START
            1111111111,
            1111111111,
            1111111111,
            #END
        """.trimIndent())
        val course = song.courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        for (note in course.notes) engine.tap(note.timeMs, don = true)
        // 10th hit uses the 10-combo tier, 30th hit the 30-combo tier.
        assertEquals(30, engine.combo)
        assertEquals(30, engine.countPerfect)
        assertTrue(engine.score >= 30 * 300)
    }

    @Test fun autoplayRollsAreIndependentOfFrameRate() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            50008,
            #END
        """.trimIndent())
        val engine = GameEngine(song.courses.single(), GameSettings(autoPlay = true))
        engine.start()
        engine.update(2500.0)
        assertTrue("roll hits should be frame-independent: ${engine.countRollHits}", engine.countRollHits >= 25)
    }

    @Test fun fuseRollUsesBalloonQuota() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            BALLOON:3
            #START
            D8,
            #END
        """.trimIndent())
        val note = song.courses.single().notes.single()
        assertEquals(NoteType.FUSE_ROLL, note.type)
        assertEquals(3, note.balloonHits)
        val engine = GameEngine(song.courses.single(), GameSettings(autoPlay = true))
        engine.start()
        engine.update(note.timeMs + 500.0)
        assertEquals(3, engine.countRollHits)
        assertEquals(1, engine.countMineAvoid)
        assertEquals(0, engine.countMine)
        assertTrue(engine.finished.not())
    }

    @Test fun unbrokenFuseRollBecomesAMineAtItsEnd() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            BALLOON:3
            #START
            D8,
            #END
        """.trimIndent())
        val note = song.courses.single().notes.single()
        val engine = GameEngine(song.courses.single(), GameSettings())
        engine.start()
        engine.update(note.endTimeMs + 1.0)
        assertEquals(1, engine.countMine)
        assertEquals(0, engine.countMineAvoid)
        assertEquals(0, engine.countBad)
        assertEquals(0, engine.combo)
        assertTrue(!engine.result().fullCombo)
        assertEquals(1, engine.result().mine)
        assertEquals(0, engine.result().mineAvoid)
    }

    @Test fun fuseGateFixtureKeepsTheRollEndBeforeCourseEnd() {
        val file = repoFile("fuse_gate.tja")
        assertTrue("fuse gate fixture is missing: ${file.absolutePath}", file.isFile)
        val course = TjaParser.parse(TjaParser.decode(file.readBytes()), file.path).courses.single()
        val note = course.notes.single()
        assertEquals(NoteType.FUSE_ROLL, note.type)
        assertEquals(1000.0, note.timeMs, 0.5)
        assertEquals(3000.0, note.endTimeMs, 0.5)
        assertEquals(5000.0, course.chartEndTimeMs, 0.5)
    }

    @Test fun fuseSuccessFixtureKeepsEightSlotRollWindow() {
        val file = repoFile("fuse_gate_success.tja")
        assertTrue("fuse success fixture is missing: ${file.absolutePath}", file.isFile)
        val course = TjaParser.parse(TjaParser.decode(file.readBytes()), file.path).courses.single()
        val note = course.notes.single()
        assertEquals(NoteType.FUSE_ROLL, note.type)
        assertEquals(1000.0, note.timeMs, 0.5)
        assertEquals(4555.555, note.endTimeMs, 0.6)
        assertEquals(5000.0, course.chartEndTimeMs, 0.5)
    }

    @Test fun longFuseSuccessFixtureKeepsTheWholeCrossMeasureWindow() {
        val file = repoFile("fuse_gate_success_long.tja")
        assertTrue("long fuse success fixture is missing: ${file.absolutePath}", file.isFile)
        val course = TjaParser.parse(TjaParser.decode(file.readBytes()), file.path).courses.single()
        val note = course.notes.single()
        assertEquals(NoteType.FUSE_ROLL, note.type)
        assertEquals(1000.0, note.timeMs, 0.5)
        assertEquals(8750.0, note.endTimeMs, 0.5)
        assertEquals(9000.0, course.chartEndTimeMs, 0.5)
    }

    @Test fun kadonAcceptsEitherDrumSide() {
        val song = parse("""
            BPM:120
            COURSE:Oni
            #START
            G,
            #END
        """.trimIndent())
        val note = song.courses.single().notes.single()
        assertEquals(NoteType.KADON, note.type)
        assertTrue(!note.type.big)
        val engine = GameEngine(song.courses.single(), GameSettings())
        engine.start()
        engine.update(0.0)
        assertEquals(Judge.PERFECT, engine.tap(0.0, don = false))
        assertEquals(1, engine.countPerfect)
    }

    @Test fun adlibIsNearestJudgedWithoutBreakingTheCombo() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            1F,
            C,
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        assertEquals(Judge.PERFECT, engine.tap(0.0, don = true))
        assertEquals(null, engine.tap(1000.0, don = false))
        assertEquals(1, engine.countAdlib)
        assertEquals(1, engine.combo)
        assertEquals(0, engine.countBad)
    }

    @Test fun mineIsHitWithoutInflatingTheOrdinaryBadCount() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            C,
            #END
        """.trimIndent()).courses.single()
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(0.0)
        assertEquals(Judge.BAD, engine.tap(0.0, don = true))
        assertEquals(1, engine.countMine)
        assertEquals(0, engine.countBad)
        assertTrue(!engine.result().fullCombo)
        assertTrue(!engine.result().allPerfect)
    }

    @Test fun extendedBranchConditionsUseTheirOpenTaikoMetrics() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            11,
            #BRANCHSTART jb,1,2
            #N
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #BRANCHSTART d,1,2
            #N
            1,
            #E
            11,
            #M
            111,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        assertTrue(course.branchPoints[1].bigOnly)
        val engine = GameEngine(course, GameSettings())
        engine.start()
        engine.update(course.branchPoints[0].timeMs + 1.0)
        // Both pre-branch notes were missed, so jb=2 selects master (>=2).
        assertEquals(2, engine.currentBranch)
    }

    @Test fun senoteAndPartnerCommandsApplyToOnlyTheNextNoteSymbol() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #SENOTECHANGE 6
            #PARTNERNOTE
            1,
            2,
            A,
            #END
        """.trimIndent()).courses.single()
        assertEquals(5, course.notes[0].fixedSenote)
        assertTrue(course.notes[0].partnerNote)
        assertEquals(null, course.notes[1].fixedSenote)
        assertTrue(!course.notes[1].partnerNote)
        assertEquals(null, course.notes[2].fixedSenote)
        assertTrue(course.notes[2].partnerNote)
    }

    @Test fun senoteAndPartnerCommandsDoNotCrossBranchMarkers() {
        val course = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART p,0,0
            #SENOTECHANGE 6
            #PARTNERNOTE
            #N
            1,
            #E
            1,
            #M
            1,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()
        assertTrue(course.branchSegments.all { segment ->
            segment[0].firstOrNull()?.fixedSenote == null && !segment[0].first().partnerNote
        })
    }

    @Test fun branchLocalTimingEventsKeepTheirSourceSegment() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            #START
            #BRANCHSTART p,0,0
            #N
            #GOGOSTART
            #HBSCROLL
            #SUDDEN 0.5 1
            #JPOSSCROLL 1 100+20i
            1,
            #SECTION
            #GOGOEND
            #NMSCROLL
            #SUDDEN 0 0
            #E
            #GOGOSTART
            #HBSCROLL
            #SUDDEN 1 2
            #JPOSSCROLL 1 200+30i
            1,
            #SECTION
            #GOGOEND
            #NMSCROLL
            #SUDDEN 0 0
            #M
            #GOGOSTART
            #HBSCROLL
            #SUDDEN 1.5 3
            #JPOSSCROLL 1 300+40i
            1,
            #SECTION
            #GOGOEND
            #NMSCROLL
            #SUDDEN 0 0
            #BRANCHEND
            #END
        """.trimIndent()).courses.single()

        assertEquals(listOf(0, 1, 2), course.gogoRanges.map { it.branch })
        assertEquals(listOf(0, 1, 2), course.hbRanges.map { it.branch })
        assertEquals(listOf(0, 1, 2), course.jposScrolls.map { it.branch })
        assertEquals(listOf(0, 1, 2), course.sectionEvents.map { it.branch })
        assertTrue(course.sectionEvents.all { it.segmentIndex == 0 })

        val branchNotes = course.branchSegments.single()
        assertEquals(listOf(500.0, 1000.0, 1500.0), branchNotes.map { it.single().suddenShowMs })
        assertEquals(listOf(1000.0, 2000.0, 3000.0), branchNotes.map { it.single().suddenMoveMs })
        assertTrue(branchNotes.all { it.single().hb })
    }

    @Test fun scoreBranchConditionIsNotBigOnlyWhenUppercase() {
        val point = parse("""
            BPM:120
            COURSE:Oni
            #START
            #BRANCHSTART S,1,2
            #N
            1,
            #E
            1,
            #M
            1,
            #BRANCHEND
            #END
        """.trimIndent()).courses.single().branchPoints.single()

        assertEquals("s", point.condType)
        assertTrue(!point.bigOnly)
    }

    @Test fun suddenShowOnlyRollKeepsItsMoveOffsetDisabled() {
        val roll = parse("""
            BPM:60
            COURSE:Oni
            #START
            #SUDDEN 1 0
            58,
            #END
        """.trimIndent()).courses.single().notes.first()

        assertTrue(roll.sudden)
        assertEquals(1000.0, roll.suddenShowMs, 0.001)
        assertTrue(!roll.suddenMoveMs.isFinite())
    }

    @Test fun clearGaugeUsesOpenTaikoCourseThresholds() {
        assertEquals(60.0, clearGaugeThreshold(0, 1), 0.0)
        assertEquals(70.0, clearGaugeThreshold(1, 1), 0.0)
        assertEquals(70.0, clearGaugeThreshold(2, 1), 0.0)
        assertEquals(80.0, clearGaugeThreshold(3, 1), 0.0)
        assertEquals(80.0, clearGaugeThreshold(4, 10), 0.0)
        assertEquals(88.0, clearGaugeThreshold(5, 11), 0.0)
        assertEquals(92.0, clearGaugeThreshold(5, 12), 0.0)
        assertEquals(96.0, clearGaugeThreshold(5, 13), 0.0)
        assertEquals(96.0, clearGaugeThreshold(5, 15), 0.0)
    }

    @Test fun localizedHeadersSubtitleMarkersAndFirstWaveMatchOpenTaiko() {
        val song = parse("""
            TITLE:Default title
            TITLEEN:English title
            TITLEJA:日本語タイトル
            SUBTITLE:--Artist / chart author
            SUBTITLEEN:English artist
            WAVE:first.ogg
            WAVE:ignored-second.ogg
            BPM:120,5
            COURSE:Oni
            #START
            1,
            #END
        """.trimIndent())

        assertEquals("first.ogg", song.wave)
        assertEquals(120.5, song.bpm, 0.001)
        assertEquals("Artist / chart author", song.subtitle)
        assertEquals("English title", song.localizedTitles["en"])
        assertEquals("日本語タイトル", song.localizedTitles["ja"])
        assertEquals("English artist", song.localizedSubtitles["en"])
    }

    @Test fun complexScrollAcceptsImaginaryFirstAndDecimalCommaForms() {
        val course = parse("""
            BPM:60
            COURSE:Oni
            #START
            #SCROLL 1,5i+2
            1,
            #JPOSSCROLL 0,5 3,5i+4
            1,
            #END
        """.trimIndent()).courses.single()

        assertEquals(2.0f, course.notes[0].scroll, 0.001f)
        assertEquals(1.5f, course.notes[0].scrollY, 0.001f)
        assertEquals(-4.0f, course.jposScrolls.single().deltaX, 0.001f)
        assertEquals(-3.5f, course.jposScrolls.single().deltaY, 0.001f)
        assertEquals(500.0, course.jposScrolls.single().moveDurationMs, 0.001)
    }
}
