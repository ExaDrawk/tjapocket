package com.drawk.tjapocket.data

/** Small, dependency-free reader for the [Genre] section of genre.ini. */
object GenreIni {
    fun name(text: String): String? {
        var inGenre = false
        for (rawLine in text.lineSequence()) {
            val line = rawLine.trim()
            if (line.isEmpty() || line.startsWith(';') || line.startsWith('#')) continue
            if (line.startsWith('[') && line.endsWith(']')) {
                inGenre = line.substring(1, line.length - 1).trim().equals("Genre", true)
                continue
            }
            if (!inGenre) continue
            val separator = line.indexOf('=')
            if (separator <= 0) continue
            if (!line.substring(0, separator).trim().equals("GenreName", true)) continue
            return line.substring(separator + 1).trim()
                .trim('"', '\'')
                .trim()
                .takeIf { it.isNotEmpty() }
        }
        return null
    }
}
