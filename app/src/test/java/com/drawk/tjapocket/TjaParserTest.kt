package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.NoteType
import com.drawk.tjapocket.core.TjaParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.charset.Charset

class TjaParserTest {

    private fun parse(tja: String) = TjaParser.parse(tja, "test.tja")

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
        assertEquals(6, bp.thresholdNormal)
        assertEquals(8, bp.thresholdExpert)
        assertEquals(4, c.branchSegments[bp.segmentIndex][2].size)
        // engine picks master at start when autoplay full perfect from 0 notes -> 0 accuracy -> normal
        val eng = GameEngine(c, GameSettings(autoPlay = true))
        eng.start(); eng.update(0.0)
        // before branch point, choice not made
        // branch point time = 0 (at measure start) => choice at t>=0
        assertEquals(0, eng.currentBranch)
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
}
