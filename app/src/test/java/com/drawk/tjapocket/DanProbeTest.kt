package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import org.junit.Test

/** Throwaway probe: prints Kotlin-oracle parse state for Dan medley edge cases. */
class DanProbeTest {
    private fun probe(name: String, text: String) {
        val song = TjaParser.parse(text, "probe.tja")
        println("== $name")
        song.courses.forEach { c ->
            println("course ${c.course.index} chartEnd=${c.chartEndTimeMs} danSongs=${c.danSongs.map { "${it.title}|${it.startTimeMs}|${it.endTimeMs}|${it.scoreInit}" }}")
            c.notes.forEach { n ->
                println("  note t=${n.timeMs} pos=${n.scrollPosition} bpm=${n.bpm} measure=${n.measureIndex} id=${n.id}")
            }
            c.bars.forEach { b -> println("  bar t=${b.timeMs} pos=${b.scrollPosition}") }
        }
    }

    @Test
    fun probeDan() {
        probe("plain-dan", "BPM:140\nCOURSE:Dan\n#START\n1111,\n#END\n")
        probe("dan-atstart-nextsong", "BPM:140\nCOURSE:Dan\n#START\n#NEXTSONG Song One,Sub1,G1,d1.tja,300,100,9\n1111,\n#END\n")
        probe("dan-nextsong-after-measure", "BPM:140\nCOURSE:Dan\n#START\n1111,\n#NEXTSONG Song Two,Sub2,G2,d2.tja,350,120,10\n2222,\n#END\n")
    }
}
