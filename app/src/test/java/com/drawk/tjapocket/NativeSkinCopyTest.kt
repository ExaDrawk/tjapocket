package com.drawk.tjapocket

import com.drawk.tjapocket.native.copyUserSkinOnce
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Assume
import org.junit.Test
import java.io.File
import java.nio.file.Files

class NativeSkinCopyTest {
    @Test
    fun interruptedCopyRemnantIsReplacedWithoutTouchingFinishedSkinOrRecords() {
        val root = Files.createTempDirectory("skin-copy-recovery").toFile()
        try {
            val source = File(root, "old/Skin").apply { mkdirs() }
            File(source, "SkinConfig.ini").writeText("Name=User Skin")
            File(source, "custom.txt").writeText("user data")
            val target = File(root, "System/Skin")
            val staging = File(root, "System/.tja-pocket-Skin.copying").apply { mkdirs() }
            File(staging, "custom.txt").writeText("partial")
            val finished = File(root, "System/Finished").apply { mkdirs() }
            File(finished, "custom.txt").writeText("finished skin")
            val record = File(root, "record.txt").apply { writeText("score record") }

            copyUserSkinOnce(source, target)

            assertEquals("user data", File(target, "custom.txt").readText())
            assertFalse(staging.exists())
            assertEquals("finished skin", File(finished, "custom.txt").readText())
            assertEquals("score record", record.readText())
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun failedCopyLeavesNoStagingRemnantForTheNextRetry() {
        val root = Files.createTempDirectory("skin-copy-retry").toFile()
        try {
            val source = File(root, "old/Skin").apply { mkdirs() }
            File(source, "custom.txt").writeText("user data")
            val target = File(root, "System/Skin")
            val staging = File(root, "System/.tja-pocket-Skin.copying")
            try {
                copyUserSkinOnce(File(root, "missing"), target)
                fail("missing source must fail")
            } catch (expected: Exception) {
                assertTrue(expected is java.io.IOException)
            }
            assertFalse(staging.exists())

            copyUserSkinOnce(source, target)
            assertEquals("user data", File(target, "custom.txt").readText())
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun linkedStagingRemnantIsNotFollowed() {
        val root = Files.createTempDirectory("skin-copy-link").toFile()
        val staging = File(root, "System/.tja-pocket-Skin.copying")
        try {
            val source = File(root, "old/Skin").apply { mkdirs() }
            File(source, "custom.txt").writeText("user data")
            val target = File(root, "System/Skin")
            val outside = File(root, "outside").apply { mkdirs() }
            File(outside, "keep.txt").writeText("must survive")
            checkNotNull(staging.parentFile).mkdirs()
            val linked = try {
                Files.createSymbolicLink(staging.toPath(), outside.toPath())
                true
            } catch (linkFailure: Exception) {
                false
            }
            Assume.assumeTrue("cannot create a link remnant on this host", linked)

            try {
                copyUserSkinOnce(source, target)
                fail("linked staging remnant must be refused")
            } catch (expected: IllegalStateException) {
                assertEquals("Unsafe skin copy staging path", expected.message)
            }
            assertEquals("must survive", File(outside, "keep.txt").readText())
            assertFalse(target.exists())
        } finally {
            // Remove the link itself first so cleanup can never go through it.
            runCatching { Files.deleteIfExists(staging.toPath()) }
            root.deleteRecursively()
        }
    }

    @Test
    fun concurrentPreparationsShareOneCopy() {
        val root = Files.createTempDirectory("skin-copy-concurrent").toFile()
        try {
            val source = File(root, "old/Skin").apply { mkdirs() }
            File(source, "custom.txt").writeText("user data")
            val target = File(root, "System/Skin")
            val failures = java.util.Collections.synchronizedList(mutableListOf<Throwable>())
            val threads = (1..4).map {
                Thread {
                    try {
                        copyUserSkinOnce(source, target)
                    } catch (error: Throwable) {
                        failures.add(error)
                    }
                }
            }
            threads.forEach(Thread::start)
            threads.forEach(Thread::join)
            assertTrue(failures.isEmpty())
            assertEquals("user data", File(target, "custom.txt").readText())
        } finally {
            root.deleteRecursively()
        }
    }
}
