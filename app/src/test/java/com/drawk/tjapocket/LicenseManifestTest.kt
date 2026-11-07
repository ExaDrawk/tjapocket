package com.drawk.tjapocket

import com.drawk.tjapocket.native.parseLicenseManifest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class LicenseManifestTest {
    // The unit-test working directory is the module directory for AGP and the
    // repository root for some invocations; both are accepted.
    private val assets = listOf(File("src/main/assets"), File("app/src/main/assets"))
        .firstOrNull { it.isDirectory } ?: error("cannot locate app assets")
    private val manifest = File(assets, "licenses/manifest.tsv")

    @Test
    fun manifest_lists_every_document_once_with_an_asset_path() {
        val documents = parseLicenseManifest(manifest.readText())
        assertTrue("the shipped manifest is empty", documents.isNotEmpty())
        assertEquals("paths must be unique", documents.map { it.assetPath }.distinct().size, documents.size)
        assertEquals("titles must be unique", documents.map { it.title }.distinct().size, documents.size)
        documents.forEach { document ->
            assertTrue("relative asset path: ${document.assetPath}", !document.assetPath.startsWith("/"))
        }
        // The release gate compares the manifest against the packaged assets, so
        // the two entries that carry the code notices must stay listed.
        val paths = documents.map { it.assetPath }
        assertTrue("OpenTaiko notice is listed", "licenses/opentaiko-mit.txt" in paths)
        assertTrue("TJA Pocket notice is listed", "licenses/tjapocket.txt" in paths)
    }

    @Test
    fun every_listed_document_exists_in_the_asset_tree() {
        parseLicenseManifest(manifest.readText()).forEach { document ->
            val file = File(assets, document.assetPath)
            assertTrue("missing document: ${document.assetPath}", file.isFile)
        }
    }

    @Test(expected = IllegalArgumentException::class)
    fun a_row_without_a_title_is_rejected() {
        parseLicenseManifest("licenses/tjapocket.txt\n")
    }

    @Test(expected = IllegalArgumentException::class)
    fun an_absolute_or_nested_path_is_rejected() {
        parseLicenseManifest("/etc/passwd\tNot a document\n")
    }

    @Test
    fun blank_lines_and_trailing_newlines_are_ignored() {
        assertEquals(1, parseLicenseManifest("\nlicenses/tjapocket.txt\tNotice\n\n").size)
    }
}
