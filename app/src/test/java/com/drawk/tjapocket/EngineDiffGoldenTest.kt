package com.drawk.tjapocket

import com.drawk.tjapocket.core.GameEngine
import com.drawk.tjapocket.core.GameSettings
import com.drawk.tjapocket.core.Judge
import com.drawk.tjapocket.core.TjaParser
import org.junit.Test
import java.io.File
import java.util.Locale

/**
 * Differential golden harness for the deterministic engine (PLAN phase 9).
 * Replays a shared input script over each engine fixture with the Kotlin
 * oracle and dumps the judge timeline plus the final PlayResult. The Rust
 * `difftest` engine_golden test must produce identical lines.
 * Regenerate with `-Dgolden.update=true`.
 */
class EngineDiffGoldenTest {
    private fun repoRoot(): File {
        var dir: File? = File(System.getProperty("user.dir"))
        while (dir != null) {
            val candidate = File(dir, "rust/difftest/fixtures")
            if (candidate.isDirectory) return dir
            dir = dir.parentFile
        }
        error("repo root with rust/difftest/fixtures not found")
    }

    private fun num(value: Double): String = value.toRawBits().toString()
    private fun bool(value: Boolean): String = if (value) "1" else "0"

    private fun judgeName(judge: Judge?): String = judge?.name ?: "-"

    @Test
    fun rustEngineMatchesKotlinGoldens() {
        val update = System.getProperty("golden.update") == "true"
        Locale.setDefault(Locale.JAPAN)
        val root = repoRoot()
        val engineDir = File(root, "rust/difftest/fixtures/engine")
        val goldensDir = File(root, "rust/difftest/goldens-engine")
        goldensDir.mkdirs()
        val inputs = engineDir.resolve("inputs.txt").readLines()
            .filter { it.isNotBlank() }
            .map { line ->
                val parts = line.split("\t")
                Triple(parts[0].toDouble(), parts[1] == "1", parts)
            }

        val charts = engineDir.listFiles { f -> f.isFile && f.name.endsWith(".tja") }!!
            .sortedBy { it.name }
        var compared = 0
        for (chart in charts) {
            val song = TjaParser.parse(chart.readText(), chart.name)
            val course = song.courses.last()
            val engine = GameEngine(course, GameSettings())
            engine.start()
            val out = ArrayList<String>()
            out.add("SETTINGS autoplay=0 offsetBits=${num(0.0)}")
            for ((index, input) in inputs.withIndex()) {
                val (t, don, _) = input
                val judge = engine.tap(t, don)
                engine.danJudgeTick()
                out.add(
                    listOf(
                        "TAP", index.toString(), num(t), bool(don), judgeName(judge),
                        engine.score.toString(), engine.combo.toString(), num(engine.gauge),
                        engine.currentBranch.toString(), engine.balloonPopCount.toString(),
                        bool(engine.finished)
                    ).joinToString("\t")
                )
            }
            engine.update(60000.0)
            engine.danJudgeTick()
            val result = engine.result()
            out.add(
                listOf(
                    "RESULT", result.score.toString(), result.perfect.toString(), result.good.toString(),
                    result.bad.toString(), result.rollHits.toString(), result.mine.toString(),
                    result.mineAvoid.toString(), result.maxCombo.toString(), num(result.gauge),
                    bool(result.cleared), result.totalNotes.toString(), result.branch.toString(),
                    bool(result.fullCombo), bool(result.allPerfect), result.danFailedSegment.toString(),
                    bool(result.towerFailed), result.towerLivesRemaining.toString(),
                    result.towerLivesMax.toString(), result.branch.toString()
                ).joinToString("\t")
            )
            result.danExamResults.forEach { row ->
                out.add(
                    listOf(
                        "DANROW", "${row.exam.slot}:${row.exam.type.name}:${row.exam.redValue}:${row.exam.goldValue}:${bool(row.exam.less)}",
                        text(row.songTitle), num(row.value), row.status.name
                    ).joinToString("\t")
                )
            }

            val golden = File(goldensDir, chart.name + ".golden")
            if (update) {
                golden.writeText(out.joinToString("\n", postfix = "\n"))
                continue
            }
            check(golden.isFile) { "missing engine golden for ${chart.name}" }
            val expected = golden.readLines().filter { it.isNotEmpty() }
            check(expected.size == out.size) {
                "${chart.name}: line count ${out.size} != golden ${expected.size}"
            }
            for (i in out.indices) {
                check(out[i] == expected[i]) {
                    "${chart.name} line ${i + 1}:\n  new:    ${out[i]}\n  golden: ${expected[i]}"
                }
            }
            compared++
        }
        if (!update) {
            check(compared > 0) { "no engine fixtures compared" }
            println("EngineDiffGoldenTest: $compared fixtures matched")
        }
    }

    private fun text(value: String?): String = value ?: "-"
}
