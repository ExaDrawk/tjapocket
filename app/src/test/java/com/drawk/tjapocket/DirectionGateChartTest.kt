package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import org.junit.Test
import java.io.File

class DirectionGateChartTest {
    private fun repoFile(relative: String): File {
        var dir = File(System.getProperty("user.dir")).absoluteFile
        repeat(4) {
            val candidate = File(dir, relative)
            if (candidate.isFile) return candidate
            dir = dir.parentFile ?: return@repeat
        }
        return File(relative)
    }

    @Test fun directionGateParsesCoursesAndNotes() {
        val tja = repoFile("direction_gate.tja")
        val song = TjaParser.parse(TjaParser.decode(tja.readBytes()), tja.name)
        println("COURSES=${song.courses.size}")
        song.courses.forEach { c ->
            println("course=${c.course} notes=${c.notes.map { it.timeMs to it.scrollDirection }}")
        }
    }
}
