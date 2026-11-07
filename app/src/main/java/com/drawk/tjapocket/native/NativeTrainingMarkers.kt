package com.drawk.tjapocket.native

import android.content.Context
import android.util.AtomicFile
import java.io.File

/** One sidecar per chart; each course keeps its own one-based measure numbers. */
internal object NativeTrainingMarkers {
    private const val HEADER = "[TjaPocketTraining]"
    private const val MAX_BYTES = 1024 * 1024

    internal fun parse(text: String): MutableMap<Int, List<Int>> {
        val lines = text.lineSequence().map(String::trim).filter { it.isNotEmpty() && !it.startsWith(';') }.toList()
        require(lines.firstOrNull() == HEADER) { "Invalid training marker file" }
        val courses = linkedMapOf<Int, List<Int>>()
        for (line in lines.drop(1)) {
            val (key, value) = line.split('=', limit = 2).let { require(it.size == 2); it[0] to it[1] }
            val course = key.removePrefix("course_").takeIf { key.startsWith("course_") }?.toIntOrNull()
            require(course != null && course in 0..6 && course !in courses) { "Invalid marker course" }
            val numbers = if (value.isEmpty()) emptyList() else value.split(',').map {
                it.toIntOrNull()?.takeIf { number -> number in 1..1_000_000 } ?: error("Invalid marker position")
            }
            courses[course] = numbers.distinct().sorted()
        }
        return courses
    }

    internal fun encode(courses: Map<Int, List<Int>>): String = buildString {
        append(HEADER).append('\n')
        courses.toSortedMap().forEach { (course, marks) ->
            require(course in 0..6 && marks.all { it in 1..1_000_000 })
            append("course_").append(course).append('=').append(marks.distinct().sorted().joinToString(",")).append('\n')
        }
    }

    private fun file(chart: File): File {
        val actual = chart.canonicalFile
        require(actual.isFile && actual.extension.equals("tja", true)) { "Chart is unavailable" }
        val sidecar = File(actual.parentFile, "${actual.name}.training.ini")
        require(!sidecar.exists() || sidecar.canonicalFile == sidecar.absoluteFile) { "Invalid marker location" }
        return sidecar
    }

    private fun read(file: File): MutableMap<Int, List<Int>> {
        if (!file.exists()) return linkedMapOf()
        require(file.isFile && file.length() <= MAX_BYTES) { "Invalid marker file" }
        return parse(file.readText(Charsets.UTF_8))
    }

    fun load(chart: File): Map<Int, List<Int>> = read(file(chart))

    fun save(context: Context, chart: File, course: Int, marks: List<Int>) {
        val sidecar = file(chart)
        val contentRoot = NativeContent.root(context)
        val source = NativeFolderSources.sources(contentRoot, "Songs").firstOrNull {
            NativeSongStorage(context, it).owns(chart)
        }
        val songs = File(contentRoot, "Songs").canonicalFile
        if (source == null && chart.canonicalPath.startsWith(songs.path + File.separator)) {
            val relative = chart.canonicalFile.relativeTo(songs).invariantSeparatorsPath
            require(!NativeFolderSources.isMirror(relative.substringBefore('/'))) { "Registered source is unavailable" }
        }
        val existing = read(sidecar)
        existing[course] = marks
        val bytes = encode(existing).toByteArray(Charsets.UTF_8)
        require(bytes.size <= MAX_BYTES) { "Marker file too large" }
        if (source != null) NativeSongStorage(context, source).writeSidecar(chart, sidecar.name, bytes)
        val atomic = AtomicFile(sidecar)
        val stream = atomic.startWrite()
        try { stream.write(bytes); atomic.finishWrite(stream) }
        catch (error: Exception) { atomic.failWrite(stream); throw error }
    }
}
