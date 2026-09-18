package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import org.junit.Test
import java.io.File

class ManualGateChartTest {
    private fun repoFile(relative: String): File {
        var dir = File(System.getProperty("user.dir")).absoluteFile
        repeat(4) {
            val candidate = File(dir, relative)
            if (candidate.isFile) return candidate
            dir = dir.parentFile ?: return@repeat
        }
        return File(relative)
    }

    @Test fun printManualGateWideSchedule() {
        val tja = repoFile("manual_gate_wide.tja")
        val song = TjaParser.parse(TjaParser.decode(tja.readBytes()), tja.name)
        val c = song.courses.first()
        println("COURSE=${c.course} notes=${c.notes.size}")
        c.notes.forEach { n ->
            println("t=${n.timeMs}..${n.endTimeMs} type=${n.type} branch=${n.branch} hits=${n.balloonHits}")
        }
        println("chartEnd=${c.chartEndTimeMs}")
    }
}
