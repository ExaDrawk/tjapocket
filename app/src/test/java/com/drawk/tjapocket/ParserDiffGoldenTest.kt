package com.drawk.tjapocket

import com.drawk.tjapocket.core.TjaParser
import org.junit.Test
import java.io.File
import java.util.Locale

/**
 * Differential testing against the Rust core (PLAN phase 8).
 *
 * Reads every fixture in `rust/difftest/fixtures`, parses it with the Kotlin
 * oracle, and compares the structured dump against `rust/difftest/goldens`.
 * Run with `-Dgolden.update=true` (plus `--tests ParserDiffGoldenTest`) to
 * regenerate the goldens after an intentional semantic change; the Rust
 * `difftest` crate must then agree with the new goldens too.
 */
class ParserDiffGoldenTest {
    private fun repoRoot(): File {
        var dir: File? = File(System.getProperty("user.dir"))
        while (dir != null) {
            val candidate = File(dir, "rust/difftest/fixtures")
            if (candidate.isDirectory) return dir
            dir = dir.parentFile
        }
        error("repo root with rust/difftest/fixtures not found from ${System.getProperty("user.dir")}")
    }

    private fun escape(value: String): String = value
        .replace("\\", "\\\\")
        .replace("\t", "\\t")
        .replace("\n", "\\n")
        .replace("\r", "\\r")

    private fun num(value: Double): String = value.toRawBits().toString()
    private fun fnum(value: Float): String = value.toDouble().toRawBits().toString()
    private fun bool(value: Boolean): String = if (value) "1" else "0"
    private fun opt(value: Int?): String = value?.toString() ?: "-"
    private fun opt(value: Double?): String = value?.let { num(it) } ?: "-"
    private fun text(value: String?): String = value?.let { escape(it) } ?: "-"

    private fun dump(text: String, sourcePath: String, external: Map<String, String>): List<String> {
        val song = TjaParser.parse(text, sourcePath, external)
        val out = ArrayList<String>()
        out.add(
            listOf(
                "SONG", text(song.title), text(song.subtitle), num(song.bpm), text(song.wave),
                num(song.offsetMs), opt(song.demoStartMs), text(song.genre),
                song.songVolume.toString(), song.seVolume.toString(), fnum(song.headScroll)
            ).joinToString("\t")
        )
        song.courses.forEachIndexed { ci, course ->
            out.add(
                listOf(
                    "COURSE", ci.toString(), text(course.course.label), course.level.toString(),
                    course.scoreInit.toString(), course.scoreDiff.toString(), course.scoreMode.toString(),
                    bool(course.hasBranch), num(course.bpm), course.gaugeType.name,
                    course.boomRule.name, num(course.boomRuleValue), course.gaugeIncreaseMode.name,
                    num(course.chartEndTimeMs), course.side.name, opt(course.towerLives),
                    text(course.towerType), course.totalNotes.toString(), course.totalRolls.toString()
                ).joinToString("\t")
            )
            course.notes.forEach { n -> out.add(noteLine(ci, n.branch, n)) }
            (0..2).forEach { b ->
                course.branchNotes.getOrNull(b)?.forEach { n -> out.add(noteLine(ci, b, n)) }
            }
            course.bars.forEach { bar ->
                out.add(
                    listOf(
                        "BAR", ci.toString(), num(bar.timeMs), bool(bar.visible), bar.branch.toString(),
                        num(bar.scrollPosition), bar.scrollMode.name, fnum(bar.scroll), num(bar.bpm)
                    ).joinToString("\t")
                )
            }
            listOf("gogo" to course.gogoRanges, "jp" to course.jpRanges, "hb" to course.hbRanges).forEach { (kind, ranges) ->
                ranges.forEach { r ->
                    out.add(
                        listOf(
                            "RANGE", ci.toString(), kind, num(r.start), num(r.end),
                            r.branch.toString(), r.segmentIndex.toString()
                        ).joinToString("\t")
                    )
                }
            }
            course.branchPoints.forEach { bp ->
                out.add(
                    listOf(
                        "BRANCHP", ci.toString(), num(bp.timeMs), text(bp.condType),
                        num(bp.thresholdNormal), num(bp.thresholdExpert), bool(bp.lessThan),
                        bp.segmentIndex.toString(), bool(bp.bigOnly), bool(bp.regularOnly),
                        bp.levelHoldBranches.sorted().joinToString(";")
                    ).joinToString("\t")
                )
            }
            course.sectionEvents.forEach { s ->
                out.add(
                    listOf("SECTION", ci.toString(), num(s.timeMs), s.branch.toString(), s.segmentIndex.toString()).joinToString("\t")
                )
            }
            course.jposScrolls.forEach { j ->
                out.add(
                    listOf(
                        "JPOS", ci.toString(), num(j.timeMs), num(j.moveDurationMs),
                        fnum(j.deltaX), fnum(j.deltaY), j.direction.toString(),
                        j.branch.toString(), j.segmentIndex.toString()
                    ).joinToString("\t")
                )
            }
            course.scrollPoints.forEach { sp ->
                out.add(
                    listOf(
                        "SCROLLPT", ci.toString(), num(sp.timeMs), num(sp.scrollPosition),
                        num(sp.bpm), sp.branch.toString()
                    ).joinToString("\t")
                )
            }
            course.levelHoldTimes.forEach { t -> out.add(listOf("LEVELHOLD", ci.toString(), num(t)).joinToString("\t")) }
            course.segmentEndTimes.forEach { t -> out.add(listOf("SEGEND", ci.toString(), num(t)).joinToString("\t")) }
            course.danSongs.forEach { ds ->
                val exams = ds.exams.sortedWith(compareBy({ it.slot }, { it.type.name })).joinToString("|") {
                    "${it.slot}:${it.type.name}:${it.redValue}:${it.goldValue}:${bool(it.less)}"
                }
                out.add(
                    listOf(
                        "DANSONG", ci.toString(), text(ds.title), text(ds.subtitle), text(ds.genre),
                        text(ds.fileName), ds.scoreInit.toString(), ds.scoreDiff.toString(), ds.level.toString(),
                        num(ds.startTimeMs), num(ds.endTimeMs), exams
                    ).joinToString("\t")
                )
            }
            course.lyrics.forEach { l ->
                out.add(
                    listOf(
                        "LYRIC", ci.toString(), num(l.timeMs), text(l.text),
                        l.branch.toString(), l.segmentIndex.toString()
                    ).joinToString("\t")
                )
            }
        }
        return out
    }

    private fun noteLine(ci: Int, branch: Int, n: com.drawk.tjapocket.core.TjaNote): String = listOf(
        "NOTE", ci.toString(), branch.toString(), num(n.timeMs), n.type.name,
        n.balloonHits.toString(), num(n.endTimeMs), n.measureIndex.toString(), fnum(n.scroll),
        bool(n.sudden), bool(n.jp), bool(n.hb), num(n.bpm), fnum(n.scrollY), n.scrollMode.name,
        num(n.scrollPosition), num(n.suddenShowMs), num(n.suddenMoveMs), bool(n.gogo),
        n.fixedSenote?.toString() ?: "-", bool(n.partnerNote), n.scrollDirection.toString(), n.id.toString()
    ).joinToString("\t")

    @Test
    fun rustParserMatchesKotlinGoldens() {
        val update = System.getProperty("golden.update") == "true"
        Locale.setDefault(Locale.JAPAN)
        val root = repoRoot()
        val fixturesDir = File(root, "rust/difftest/fixtures")
        val goldensDir = File(root, "rust/difftest/goldens")
        goldensDir.mkdirs()

        val files = fixturesDir.listFiles { f -> f.isFile }!!.sortedBy { it.name }
        var compared = 0
        for (fixture in files) {
            val bytes = fixture.readBytes()
            val text = TjaParser.decode(bytes)
            val lyricsDir = File(fixturesDir, "lyrics")
            val external = if (lyricsDir.isDirectory) {
                lyricsDir.listFiles()!!.associate { it.name to it.readText() }
            } else emptyMap()
            val lines = dump(text, fixture.name, external)
            val golden = File(goldensDir, fixture.name + ".golden")
            if (update) {
                golden.writeText(lines.joinToString("\n", postfix = "\n"))
                continue
            }
            check(golden.isFile) { "missing golden for ${fixture.name}; run with -Dgolden.update=true" }
            val expected = golden.readLines().filter { it.isNotEmpty() }
            check(expected.size == lines.size) {
                "${fixture.name}: line count ${lines.size} != golden ${expected.size}"
            }
            for (i in lines.indices) {
                check(lines[i] == expected[i]) {
                    "${fixture.name} line ${i + 1}:\n  rust/kotlin: ${lines[i]}\n  golden:      ${expected[i]}"
                }
            }
            compared++
        }
        if (!update) {
            check(compared > 0) { "no fixtures compared" }
            println("ParserDiffGoldenTest: $compared fixtures matched")
        }
    }
}
