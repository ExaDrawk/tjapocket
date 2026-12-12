package com.drawk.tjapocket.native

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * 保存先に触る入口の契約をソースで確かめる。Android の画面は JVM で動かせないため、
 * 「直接の書き込みを呼ばない」「AtomicFile を一箇所にまとめる」を検査する。
 */
class NativeStorageCallSitesTest {
    private val sourceRoot = File("src/main/java/com/drawk/tjapocket")

    private fun kotlinSources(): List<File> {
        val sources = sourceRoot.walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
        // 対象が空だと検査が素通りするため、走査できたことを必ず確かめる。
        assertTrue("No sources under ${sourceRoot.absolutePath}", sources.any { it.name == "NativeStorageGate.kt" })
        return sources
    }

    @Test fun onlyTheGateCallsTheStorageWriterDirectly() {
        val direct = kotlinSources()
            .filter { it.name != "NativeStorageGate.kt" && it.readText().contains("NativeContent.ensure(") }
            .map { it.name }

        assertTrue("Call NativeStorageGate instead of NativeContent.ensure: $direct", direct.isEmpty())
    }

    @Test fun everyScreenAndOperationReachesStorageThroughTheGate() {
        // 画面（Activity）と操作の入口が、保存先のゲート経由で使われていること。
        val gateUsers = kotlinSources().filter { it.readText().contains("NativeStorageGate.") }.map { it.name }.toSet()

        for (name in listOf("NativeSelectActivity.kt", "NativeSettingsActivity.kt", "NativeSongsActivity.kt",
            "NativeDifficultyActivity.kt", "NativeGameActivity.kt", "NativeFolderDialogs.kt", "NativeSkin.kt",
            "NativeSongImporter.kt", "NativeTextEditor.kt")) {
            assertTrue("$name should go through NativeStorageGate", name in gateUsers)
        }
    }

    @Test fun atomicWritesGoThroughOneHelper() {
        val users = kotlinSources()
            .filter { it.readText().contains("AtomicFile(") && it.name != "NativeStorage.kt" }
            .map { it.name }

        assertTrue("Use NativeAtomicWrite.write instead of AtomicFile: $users", users.isEmpty())
    }
}
