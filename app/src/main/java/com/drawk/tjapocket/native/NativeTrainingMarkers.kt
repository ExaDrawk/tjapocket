package com.drawk.tjapocket.native

import android.content.Context
import java.io.File

/** One sidecar per chart; each course keeps its own one-based measure numbers
 *  and the last training position in milliseconds. */
internal object NativeTrainingMarkers {
    private const val HEADER = "[TjaPocketTraining]"
    private const val MAX_BYTES = 1024 * 1024
    private const val MAX_RESUME_MS = 24.0 * 60.0 * 60.0 * 1000.0

    /** Bookmark and resume writes read-modify-write the same file. */
    private val writeLock = Any()

    internal data class TrainingState(
        val bookmarks: Map<Int, List<Int>>,
        val resume: Map<Int, Double>,
    )

    private fun course(key: String, prefix: String): Int? =
        key.removePrefix(prefix).takeIf { key.startsWith(prefix) }?.toIntOrNull()

    private fun marks(value: String): List<Int> =
        if (value.isEmpty()) emptyList() else value.split(',').map {
            it.toIntOrNull()?.takeIf { number -> number in 1..1_000_000 }
                ?: error("Invalid marker position")
        }.distinct().sorted()

    internal fun parseState(text: String): TrainingState {
        val lines = text.lineSequence().map(String::trim).filter { it.isNotEmpty() && !it.startsWith(';') }.toList()
        require(lines.firstOrNull() == HEADER) { "Invalid training marker file" }
        val bookmarks = linkedMapOf<Int, List<Int>>()
        val resume = linkedMapOf<Int, Double>()
        for (line in lines.drop(1)) {
            val (key, value) = line.split('=', limit = 2).let { require(it.size == 2); it[0] to it[1] }
            val bookmarkCourse = course(key, "course_")
            val resumeCourse = course(key, "resume_")
            if (bookmarkCourse != null && resumeCourse == null) {
                require(bookmarkCourse in 0..6 && bookmarkCourse !in bookmarks) { "Invalid marker course" }
                bookmarks[bookmarkCourse] = marks(value)
            } else if (resumeCourse != null && bookmarkCourse == null) {
                require(resumeCourse in 0..6 && resumeCourse !in resume) { "Invalid resume course" }
                val time = value.toDoubleOrNull()
                require(time != null && time.isFinite() && time in 0.0..MAX_RESUME_MS) { "Invalid resume position" }
                resume[resumeCourse] = time
            } else error("Invalid training marker key")
        }
        return TrainingState(bookmarks, resume)
    }

    /** Bookmark-only view retained for existing callers/tests. */
    internal fun parse(text: String): MutableMap<Int, List<Int>> =
        parseState(text).bookmarks.toMutableMap()

    internal fun encode(state: TrainingState): String = buildString {
        append(HEADER).append('\n')
        state.bookmarks.toSortedMap().forEach { (course, marks) ->
            require(course in 0..6 && marks.all { it in 1..1_000_000 })
            append("course_").append(course).append('=').append(marks.distinct().sorted().joinToString(",")).append('\n')
        }
        state.resume.toSortedMap().forEach { (course, time) ->
            require(course in 0..6 && time.isFinite() && time in 0.0..MAX_RESUME_MS)
            append("resume_").append(course).append('=').append(time).append('\n')
        }
    }

    internal fun encode(courses: Map<Int, List<Int>>): String =
        encode(TrainingState(courses, emptyMap()))

    private fun file(chart: File): File {
        val actual = chart.canonicalFile
        require(actual.isFile && actual.extension.equals("tja", true)) { "Chart is unavailable" }
        val sidecar = File(actual.parentFile, "${actual.name}.training.ini")
        require(!sidecar.exists() || sidecar.canonicalFile == sidecar.absoluteFile) { "Invalid marker location" }
        return sidecar
    }

    private fun readState(file: File): TrainingState {
        if (!file.exists()) return TrainingState(emptyMap(), emptyMap())
        require(file.isFile && file.length() <= MAX_BYTES) { "Invalid marker file" }
        return parseState(file.readText(Charsets.UTF_8))
    }

    private fun write(context: Context, chart: File, state: TrainingState) {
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
        val bytes = encode(state).toByteArray(Charsets.UTF_8)
        require(bytes.size <= MAX_BYTES) { "Marker file too large" }
        if (source != null) NativeSongStorage(context, source).writeSidecar(chart, sidecar.name, bytes)
        NativeAtomicWrite.write(sidecar, bytes)
    }

    fun load(chart: File): Map<Int, List<Int>> = readState(file(chart)).bookmarks

    fun loadResume(chart: File, course: Int): Double? =
        readState(file(chart)).resume[course]

    fun save(context: Context, chart: File, course: Int, marks: List<Int>) = synchronized(writeLock) {
        val state = readState(file(chart))
        write(context, chart, state.copy(bookmarks = state.bookmarks + (course to marks)))
    }

    fun saveResume(context: Context, chart: File, course: Int, timeMs: Double) = synchronized(writeLock) {
        require(course in 0..6 && timeMs.isFinite() && timeMs in 0.0..MAX_RESUME_MS) { "Invalid resume position" }
        val state = readState(file(chart))
        if (state.resume[course] == timeMs) return@synchronized
        write(context, chart, state.copy(resume = state.resume + (course to timeMs)))
    }

    fun clearResume(context: Context, chart: File, course: Int) = synchronized(writeLock) {
        require(course in 0..6) { "Invalid resume course" }
        val state = readState(file(chart))
        if (course !in state.resume) return@synchronized
        write(context, chart, state.copy(resume = state.resume - course))
    }
}
