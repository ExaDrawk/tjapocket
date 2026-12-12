package com.drawk.tjapocket

import com.drawk.tjapocket.native.nativeTouchKind
import com.drawk.tjapocket.native.NativeSelectPreferences
import com.drawk.tjapocket.native.gameplayAudioTimeMs
import com.drawk.tjapocket.native.playerDrumGeometry
import com.drawk.tjapocket.native.touchDrumAlpha
import com.drawk.tjapocket.native.menuSceneTimeMillis
import com.drawk.tjapocket.native.gameplaySpriteBlendCode
import com.drawk.tjapocket.native.gameplaySpriteFlipX
import com.drawk.tjapocket.native.DEFAULT_PAD_KEY_CODES
import com.drawk.tjapocket.native.canSubmitGameplayInput
import com.drawk.tjapocket.native.accumulateSpriteTextureCounts
import com.drawk.tjapocket.native.accumulateSpriteNoteSourceRects
import com.drawk.tjapocket.native.accumulateSpriteNoteSourceRects
import com.drawk.tjapocket.native.gameLogicalPoint
import com.drawk.tjapocket.native.canonicalChartRoot
import com.drawk.tjapocket.native.usableChartRoot
import com.drawk.tjapocket.native.ChoreographerRateMeter
import com.drawk.tjapocket.native.pauseReleaseShouldActivate
import com.drawk.tjapocket.native.extrapolateSpriteCoordinate
import com.drawk.tjapocket.native.migrateTouchDrumRatio
import com.drawk.tjapocket.native.migrateTouchDrumPresentation
import com.drawk.tjapocket.native.FittedRasterViewport
import com.drawk.tjapocket.native.RetiredFrameIndices
import com.drawk.tjapocket.native.firstAvailableRenderBuffer
import com.drawk.tjapocket.native.RenderBufferState
import com.drawk.tjapocket.native.RefreshRateGate
import com.drawk.tjapocket.native.HardwareSpriteFramePool
import com.drawk.tjapocket.native.AudioHeadClock
import com.drawk.tjapocket.native.hardwareSpriteModeEnabled
import com.drawk.tjapocket.native.hardwareBackgroundSpriteModeEnabled
import com.drawk.tjapocket.native.RenderWorkerEpoch
import com.drawk.tjapocket.native.framePacingOutliers
import com.drawk.tjapocket.native.FramePacingOutliers
import com.drawk.tjapocket.native.preferredGameRefreshRate
import com.drawk.tjapocket.native.preferredWindowRefreshHint
import com.drawk.tjapocket.native.WindowRefreshHint
import com.drawk.tjapocket.native.isBackgroundSpriteSlot
import com.drawk.tjapocket.native.gameplayCatalogTextureIndex
import com.drawk.tjapocket.native.isGameplayCharacterBoundary
import com.drawk.tjapocket.native.isGameplayLaneUnderlaySlot
import com.drawk.tjapocket.native.containsBackgroundSprite
import com.drawk.tjapocket.native.isHardwareBackgroundBlendCodeSupported
import com.drawk.tjapocket.native.estimateAudioEventTimeMs
import com.drawk.tjapocket.native.audioEventTimestampNanos
import com.drawk.tjapocket.native.viewportRenderResolution
import com.drawk.tjapocket.native.selectTouchNavigation
import com.drawk.tjapocket.native.MenuFrameMailbox
import com.drawk.tjapocket.native.menuRasterFrameMatchesGeneration
import com.drawk.tjapocket.native.validStoredSkinId
import com.drawk.tjapocket.native.NativeContent
import com.drawk.tjapocket.native.installedSkinForPath
import com.drawk.tjapocket.native.discoverInstalledSkins
import com.drawk.tjapocket.native.SkinPackage
import com.drawk.tjapocket.native.parseSkinCatalog
import com.drawk.tjapocket.native.installManagedSkinAssets
import com.drawk.tjapocket.native.updateBundledSkinAssets
import com.drawk.tjapocket.native.parseSkinManifest
import com.drawk.tjapocket.native.skinAssetDigest
import com.drawk.tjapocket.native.foregroundRasterNeedsFrame
import com.drawk.tjapocket.native.selectBackgroundPresentationMode
import com.drawk.tjapocket.native.safeImportedFileName
import com.drawk.tjapocket.native.importedFileTarget
import com.drawk.tjapocket.native.copyImportStream
import com.drawk.tjapocket.native.importCompletionToastMessage
import com.drawk.tjapocket.native.scanIssueToastMessage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Assert.assertFalse
import org.junit.Test

class GameInputTest {
    @Test fun legacyDanFilterReturnsToTheNormalSongList() {
        assertEquals(NativeSelectPreferences.FILTER_ALL,
            NativeSelectPreferences.currentFilterValue(NativeSelectPreferences.FILTER_DAN))
        assertEquals(NativeSelectPreferences.FILTER_TOWER,
            NativeSelectPreferences.currentFilterValue(NativeSelectPreferences.FILTER_TOWER))
        assertEquals(listOf(0, 2, 4), NativeSelectPreferences.FILTER_LABELS.indices.map {
            NativeSelectPreferences.filterValueAt(it)
        })
    }
    @Test
    fun characterPassUsesTheMarkerAfterJudgementText() {
        assertTrue(isGameplayCharacterBoundary(1613))
        for (slot in listOf(10,11,23,228,1612,1614,1615)) assertFalse(isGameplayCharacterBoundary(slot))
    }

    @Test fun bundledRevisionSavesEditsAndUnknownSkinsBeforeUpdating() {
        val root = java.nio.file.Files.createTempDirectory("skin-revision").toFile()
        val out = java.io.File(root, "pocket-simple").apply { mkdirs() }
        fun revision(value: String): ByteArray = "${skinAssetDigest(value.toByteArray())}\t${value.toByteArray().size}\tSkinConfig.ini\n".toByteArray()
        fun install(value: String) = updateBundledSkinAssets(out, revision(value)) { dir ->
            dir.mkdirs(); java.io.File(dir, "SkinConfig.ini").writeText(value)
        }
        try {
            java.io.File(out,"SkinConfig.ini").writeText("unknown")
            java.io.File(out,"obsolete.png").writeText("old unmanaged artwork")
            install("first")
            assertEquals("unknown", java.io.File(root,"pocket-simple_saved_1/SkinConfig.ini").readText())
            assertEquals("old unmanaged artwork",java.io.File(root,"pocket-simple_saved_1/obsolete.png").readText())
            assertFalse(java.io.File(out,"obsolete.png").exists())
            install("second")
            assertFalse(java.io.File(root,"pocket-simple_saved_2").exists())
            java.io.File(out,"SkinConfig.ini").writeText("my edits")
            install("second")
            assertEquals("my edits",java.io.File(out,"SkinConfig.ini").readText())
            install("third")
            assertEquals("my edits",java.io.File(root,"pocket-simple_saved_2/SkinConfig.ini").readText())
            assertEquals("third",java.io.File(out,"SkinConfig.ini").readText())
            java.io.File(out,".tja-pocket-assets.manifest").writeText("broken old manifest")
            install("recovered")
            assertEquals("recovered",java.io.File(out,"SkinConfig.ini").readText())
            assertTrue(root.listFiles().orEmpty().any { java.io.File(it,".tja-pocket-assets.manifest").takeIf { f -> f.isFile }?.readText()=="broken old manifest" })
            try { updateBundledSkinAssets(out, revision("fourth")) { it.mkdirs() }; throw AssertionError("incomplete update accepted") }
            catch (_: IllegalStateException) { }
            assertEquals("recovered",java.io.File(out,"SkinConfig.ini").readText())
        } finally { root.deleteRecursively() }
    }
    @Test fun gpuClockUsesTheSameNoteOffsetAsJudgement() {
        assertEquals(1000f, gameplayAudioTimeMs(144000, 48000, 2000.0, 0), 0.001f)
        assertEquals(750f, gameplayAudioTimeMs(144000, 48000, 2000.0, 250), 0.001f)
        assertEquals(1250f, gameplayAudioTimeMs(144000, 48000, 2000.0, -250), 0.001f)
        assertEquals(750f, gameplayAudioTimeMs(132300, 44100, 2000.0, 250), 0.001f)
    }
    @Test fun menuUnderlayDoesNotMixNanosecondsWithMilliseconds() {
        assertEquals(1010.0, menuSceneTimeMillis(1_000_000_000L,10.0),0.000001)
    }
    @Test fun playerDrumSitsOnTheBottomEdgeAndExpandsDonHitArea() {
        val normal = playerDrumGeometry(FloatArray(7), 1000, 1000, 100, 0)
        // The drum rests on the bottom edge as the skin places it: the centre
        // is one margin above it, so the visible part is the upper half circle.
        assertEquals(500f, normal[0], .01f)
        assertEquals(973.9583f, normal[1], .01f)
        assertEquals(226.302f, normal[2], .01f)
        // The drawn circle is the hit area: left/right halves are Don, and one
        // pixel outside the rim is Ka.
        assertEquals(0, nativeTouchKind(normal[0] - normal[2] + 1f, normal[1], normal[0], normal[1], normal[2], normal[4]))
        assertEquals(1, nativeTouchKind(normal[0] + normal[2] - 1f, normal[1], normal[0], normal[1], normal[2], normal[4]))
        assertEquals(2, nativeTouchKind(normal[0] - normal[2] - 1f, normal[1], normal[0], normal[1], normal[2], normal[4]))
        assertEquals(3, nativeTouchKind(normal[0] + normal[2] + 1f, normal[1], normal[0], normal[1], normal[2], normal[4]))
        // The height setting lifts the drum over the game by that share of the
        // window base (200px here), and the size setting scales the radius.
        val lifted = playerDrumGeometry(FloatArray(7), 1000, 1000, 100, 20)
        assertEquals(normal[1] - 200f, lifted[1], .01f)
        val bigger = playerDrumGeometry(FloatArray(7), 1000, 1000, 200, 0)
        assertEquals(normal[2] * 2, bigger[2], .01f)
        assertEquals(1, nativeTouchKind(bigger[0], bigger[1], bigger[0], bigger[1], bigger[2], bigger[4]))
    }

    @Test fun playerDrumKeepsTheFaceAndTheRimReachableForEveryWindowShape() {
        val windows = listOf(
            1080 to 2400, 2400 to 1080, 1000 to 1000, 720 to 1280, 1280 to 720,
            1440 to 3120, 320 to 480, 2560 to 1440, 640 to 360,
        )
        for ((w, h) in windows) {
            for (size in listOf(25, 100, 300)) {
                for (lift in listOf(-100, 0, 60, 200)) {
                    val g = playerDrumGeometry(FloatArray(7), w, h, size, lift)
                    val cx = g[0]
                    val cy = g[1]
                    val radius = g[2]
                    val where = "${w}x$h size=$size lift=$lift -> ($cx, $cy, $radius)"
                    assertTrue(where, radius > 0f)
                    // The centre stays on screen, so the face is touchable.
                    assertTrue(where, cy >= 0f && cy <= h)
                    assertEquals(where, 1, nativeTouchKind(cx, cy, cx, cy, radius, g[4]))
                    // A corner stays outside the circle, so the rim is touchable too.
                    val corners = listOf(0f to 0f, w.toFloat() to 0f, 0f to h.toFloat(), w.toFloat() to h.toFloat())
                    assertTrue(where, corners.any { (x, y) ->
                        val kind = nativeTouchKind(x, y, cx, cy, radius, g[4])
                        kind == 2 || kind == 3
                    })
                    // With no lift the drum rests on the bottom edge.
                    if (lift == 0) {
                        val base = minOf(w.toFloat(), h * 16f / 9f)
                        assertEquals(where, h - base * 0.0260417f, cy, .01f)
                    }
                }
            }
        }
    }

    @Test fun touchDrumOpacityCoversTheWholeDrum() {
        assertEquals(0, touchDrumAlpha(0f))
        assertEquals((255 shl 24), touchDrumAlpha(1f))
        assertEquals(((0.22f * 255f).toInt() shl 24), touchDrumAlpha(0.22f))
        assertEquals((255 shl 24), touchDrumAlpha(2f))
        assertEquals(0, touchDrumAlpha(-1f))
    }
    @Test fun returningMenuCanScheduleRevealAfterAnInterruptedFrameCommit() {
        val gate = com.drawk.tjapocket.native.MenuFrameCommitGate()
        val interrupted = gate.reserve()
        assertTrue(gate.pending)
        gate.reset() // onPause: the old callback may never run.
        assertFalse(gate.pending)
        val resumed = gate.reserve()
        assertFalse(gate.accepts(interrupted)) // A late old callback cannot expose an old raster.
        assertTrue(gate.accepts(resumed))
        gate.reset() // cover retired/replaced
        assertFalse(gate.accepts(resumed))
        assertFalse(gate.pending)
    }

    @Test fun legacySkinMigrationPreservesEditsInAnExistingSystemDirectory() {
        val root = java.nio.file.Files.createTempDirectory("user-skin-copy").toFile()
        try {
            val source = java.io.File(root, "old/Skin").apply { mkdirs() }
            java.io.File(source, "SkinConfig.ini").writeText("Name=User Skin")
            java.io.File(source, "custom.txt").writeText("user data")
            val target = java.io.File(root, "System/Skin")
            com.drawk.tjapocket.native.copyUserSkinOnce(source, target)
            assertEquals("user data", java.io.File(target, "custom.txt").readText())
            java.io.File(target, "custom.txt").writeText("new user edit")
            com.drawk.tjapocket.native.copyUserSkinOnce(source, target)
            assertEquals("new user edit", java.io.File(target, "custom.txt").readText())
            assertEquals("user data", java.io.File(source, "custom.txt").readText())
        } finally { root.deleteRecursively() }
    }

    @Test fun systemSkinsAndGlobalActorsAreSelectableWithoutSkinLocalCopies() {
        val root = java.nio.file.Files.createTempDirectory("opentaiko-content").toFile()
        try {
            val skin = java.io.File(root, "System/My Skin").apply { mkdirs() }
            java.io.File(skin, "SkinConfig.ini").writeText("Name=Custom")
            java.io.File(skin, "TjaPocketSkin.ini").writeText("name=My Display Name\n")
            java.io.File(root, "System/Not A Skin").mkdirs()
            for (name in listOf("My Skin_extracting", "My Skin_previous", ".tja-pocket-copying")) {
                java.io.File(root,"System/$name").mkdirs()
                java.io.File(root,"System/$name/SkinConfig.ini").writeText("Name=Incomplete")
            }
            assertEquals(listOf("System/My Skin"), com.drawk.tjapocket.native.discoverSystemSkins(root).map { it.id })
            assertEquals(listOf("My Display Name"), com.drawk.tjapocket.native.discoverSystemSkins(root).map { it.label })
            val actor = java.io.File(root, "Global/Characters/Character A").apply { mkdirs() }
            java.io.File(actor, "CharaConfig.txt").writeText("Chara_Resolution=1920,1080")
            val none = java.io.File(root, "Global/Characters/None").apply { mkdirs() }
            java.io.File(none, "Metadata.json").writeText("{}")
            com.drawk.tjapocket.native.NativeContent.select(root, "Characters", "Character A")
            assertEquals("Character A", com.drawk.tjapocket.native.NativeContent.selected(root, "Characters"))
            com.drawk.tjapocket.native.NativeContent.select(root, "Characters", "None")
            assertEquals("None", com.drawk.tjapocket.native.NativeContent.selected(root, "Characters"))
            val revision = java.io.File(root, ".tjapocket-content.ini").readText()
            com.drawk.tjapocket.native.NativeContent.select(root, "Characters", "None")
            assertEquals(revision, java.io.File(root, ".tjapocket-content.ini").readText())
            assertTrue(runCatching { com.drawk.tjapocket.native.NativeContent.select(root, "Characters", "../../outside") }.isFailure)
        } finally { root.deleteRecursively() }
    }

    @Test fun nestedSkinsAreDiscoveredWithTheirOwnCharactersAndFolderPolicy() {
        val root = java.nio.file.Files.createTempDirectory("nested-skins").toFile()
        try {
            fun skin(path: String): java.io.File = java.io.File(root, "System/$path").apply {
                mkdirs()
                java.io.File(this, "SkinConfig.ini").writeText("Name=$path\n")
            }
            val nested = skin("OpenTaiko-Skins-main/System/SimpleStyle (1080p)")
            skin("Other/SimpleStyle (1080p)")
            skin("Direct")
            for (path in listOf(".hidden/Skin", "Archive_previous/Skin", "Archive_extracting/Skin")) skin(path)
            val actor = java.io.File(nested, "Graphics/5_Game/1_Chara/Normal").apply { mkdirs() }
            java.io.File(actor, "0.png").writeText("fixture")
            val found = com.drawk.tjapocket.native.discoverSystemSkins(root)
            assertEquals(listOf("System/Direct", "System/OpenTaiko-Skins-main/System/SimpleStyle (1080p)",
                "System/Other/SimpleStyle (1080p)"), found.map { it.id })
            assertEquals(3, found.map { it.directory }.distinct().size)
            val content = com.drawk.tjapocket.native.NativeContent
            assertEquals(listOf("@content/System/OpenTaiko-Skins-main/System/SimpleStyle (1080p)/Graphics/5_Game/1_Chara"),
                content.skinChoices(root, "Characters", nested).map { it.id })
            content.activateSkin(root, nested)
            assertEquals(content.skinChoices(root, "Characters", nested).single().id, content.selected(root, "Characters", nested))
            java.io.File(root, "System/.tjapocket-folders").writeText("default=0\n")
            assertTrue(com.drawk.tjapocket.native.discoverSystemSkins(root).isEmpty())
            val source = com.drawk.tjapocket.native.NativeFolderSources.Source(
                "00000000-0000-0000-0000-000000000001", "System", "content://fixture/tree/skins", "Skins")
            val prefix = com.drawk.tjapocket.native.NativeFolderSources.cacheName(source, "")
            val registered = skin("${prefix}Archive/System/Registered Skin")
            java.io.File(root, "System/.tjapocket-folders").writeText("default=0\n+$prefix\n")
            assertEquals(listOf(registered.canonicalFile), com.drawk.tjapocket.native.discoverSystemSkins(root).map { it.directory })
            val tooDeep = (1..com.drawk.tjapocket.native.NativeDocumentTree.MAX_DEPTH).joinToString("/") { "d" } + "/Skin"
            skin(tooDeep)
            java.io.File(root, "System/.tjapocket-folders").writeText("default=1\n")
            assertTrue(com.drawk.tjapocket.native.discoverSystemSkins(root).none { it.id.endsWith("/Skin") })
        } finally { root.deleteRecursively() }
    }

    @Test fun firstLaunchDisablesActorsWithoutOverwritingAnExistingChoice() {
        val root = java.nio.file.Files.createTempDirectory("default-actors").toFile()
        try {
            val skin = java.io.File(root, "System/Pocket").apply { mkdirs() }
            java.io.File(skin, "SkinConfig.ini").writeText("Name=Pocket Simple")
            for (kind in listOf("Characters", "PuchiChara")) {
                val none = java.io.File(root, "Global/$kind/00 - None").apply { mkdirs() }
                java.io.File(none, "Metadata.json").writeText("{}")
            }
            val content = com.drawk.tjapocket.native.NativeContent
            content.initializeSkinDefaults(root, skin)
            assertEquals("00 - None", content.selected(root, "Characters", skin))
            assertEquals("00 - None", content.selected(root, "PuchiChara", skin))
            val before = java.io.File(root, ".tjapocket-content.ini").readText()
            content.initializeSkinDefaults(root, skin)
            assertEquals(before, java.io.File(root, ".tjapocket-content.ini").readText())
        } finally { root.deleteRecursively() }
    }

    @Test fun skinBundledCharactersCanBeSelectedAlongsideGlobalCharacters() {
        val root = java.nio.file.Files.createTempDirectory("skin-character-choice").toFile()
        try {
            val skin = java.io.File(root, "System/Nijiiro").apply { mkdirs() }
            java.io.File(skin, "SkinConfig.ini").writeText("Name=Nijiiro Style")
            val legacy = java.io.File(skin, "Graphics/5_Game/1_Chara/Normal").apply { mkdirs() }
            java.io.File(legacy, "0.png").writeText("fixture")
            val modern = java.io.File(skin, "Graphics/11_Characters/1").apply { mkdirs() }
            java.io.File(modern, "CharaConfig.txt").writeText("Chara_Resolution=1920,1080")
            val nonAscii = java.io.File(skin, "Graphics/11_Characters/１").apply { mkdirs() }
            java.io.File(nonAscii, "CharaConfig.txt").writeText("Chara_Resolution=1920,1080")
            val global = java.io.File(root, "Global/Characters/A/Normal").apply { mkdirs() }
            java.io.File(global, "0.png").writeText("fixture")
            java.io.File(global.parentFile!!, "CharaConfig.txt").writeText("")
            val content = com.drawk.tjapocket.native.NativeContent
            val choices = content.choices(root, "Characters", skin)
            assertEquals(listOf("Nijiiro Style / 標準キャラクター", "Nijiiro Style / キャラクター 2", "A"), choices.map { it.label })
            assertEquals(choices[0].id, content.selected(root, "Characters", skin))
            content.select(root, "Characters", choices[0].id, skin)
            assertEquals(choices[0].id, content.selected(root, "Characters", skin))
            content.select(root, "Characters", choices[1].id, skin)
            assertEquals(choices[1].id, content.selected(root, "Characters", skin))
            assertTrue(runCatching { content.select(root, "Characters", "@skin/../../outside", skin) }.isFailure)
            val other = java.io.File(root, "System/Other").apply { mkdirs() }
            assertEquals(choices[1].id, content.selected(root, "Characters", other))
            java.io.File(other, "SkinConfig.ini").writeText("Name=Other Skin")
            java.io.File(other, "Graphics/5_Game/1_Chara/Normal").mkdirs()
            java.io.File(other, "Graphics/5_Game/1_Chara/Normal/0.png").writeText("fixture")
            java.io.File(other, "Graphics/5_Game/18_PuchiChara").mkdirs()
            java.io.File(other, "Graphics/5_Game/18_PuchiChara/0.png").writeText("fixture")
            content.activateSkin(root, other)
            assertEquals("@content/System/Other/Graphics/5_Game/1_Chara", content.selected(root, "Characters", other))
            assertEquals("@content/System/Other/Graphics/5_Game/18_PuchiChara/0.png", content.selected(root, "PuchiChara", other))
            content.select(root, "Characters", choices[0].id, other)
            assertEquals(choices[0].id, content.selected(root, "Characters", other))
        } finally { root.deleteRecursively() }
    }

    @Test fun resultReturnFadeMatchesOpenTaikoIntegerCounter() {
        for (elapsed in listOf(-1L, 0L, 4L, 5L, 249L, 250L, 499L, 500L, 501L, 10000L)) {
            val counter = (elapsed.coerceIn(0L, 500L) / 5).toInt()
            assertEquals(counter * 255 / 100, com.drawk.tjapocket.native.openTaikoBlackFadeOpacity(elapsed, false))
            assertEquals((100 - counter) * 255 / 100, com.drawk.tjapocket.native.openTaikoBlackFadeOpacity(elapsed, true))
        }
    }
    @Test fun resultReturnFadeHandoffIsConsumedOnce() {
        com.drawk.tjapocket.native.ResultReturnFade.take()
        com.drawk.tjapocket.native.ResultReturnFade.publish()
        assertTrue(com.drawk.tjapocket.native.ResultReturnFade.take())
        assertFalse(com.drawk.tjapocket.native.ResultReturnFade.take())
    }

    @org.junit.Test fun resultBoundaryDoesNotPublishAnEmptyGameplayFrame() {
        assertEquals(true, com.drawk.tjapocket.native.canPublishForegroundFrame(false, false))
        assertEquals(false, com.drawk.tjapocket.native.canPublishForegroundFrame(false, true))
        assertEquals(true, com.drawk.tjapocket.native.canPublishForegroundFrame(true, true))
        assertEquals(true, com.drawk.tjapocket.native.canPublishForegroundFrame(true, false))
    }
    @Test fun chartRootFallsBackWhenExternalFilesPathIsUnusable() {
        val root = java.nio.file.Files.createTempDirectory("chart-root").toFile()
        val internal = java.io.File(root, "internal").apply { mkdirs() }
        try {
            val external = java.io.File(root, "external")
            assertEquals(external, usableChartRoot(external, internal))
            assertTrue(external.isDirectory)

            val blocker = java.io.File(root, "file").apply { writeText("x") }
            assertEquals(internal, usableChartRoot(java.io.File(blocker, "external"), internal))
        } finally { root.deleteRecursively() }
    }

    @Test fun managedSkinUpdateUsesContentNotTheOldVersionAndPreservesCustomFiles() {
        val root = java.nio.file.Files.createTempDirectory("skin-managed").toFile()
        val out = java.io.File(root, "skin")
        val data = "Resolution=1280,720\n".toByteArray()
        val manifest = "${skinAssetDigest(data)}\t${data.size}\tSkinConfig.ini\n".toByteArray()
        fun install() = installManagedSkinAssets(out, manifest) { dir ->
            dir.mkdirs(); java.io.File(dir, "SkinConfig.ini").writeBytes(data)
        }
        try {
            out.mkdirs()
            java.io.File(out, ".tja-pocket-skin-version").writeText("nijiiro-1280-compat-v1")
            java.io.File(out, "SkinConfig.ini").writeText("stale")
            java.io.File(out, "TjaPocketConfig.ini").writeText("touch_drum_radius=123")
            java.io.File(out, "custom.txt").writeText("keep")
            install()
            assertEquals(String(data), java.io.File(out, "SkinConfig.ini").readText())
            assertEquals("touch_drum_radius=123", java.io.File(out, "TjaPocketConfig.ini").readText())
            assertEquals("keep", java.io.File(out, "custom.txt").readText())
            installManagedSkinAssets(out, manifest) { throw AssertionError("Already current skin recopied") }
            java.io.File(out, "SkinConfig.ini").writeText("broken")
            install()
            assertEquals(String(data), java.io.File(out, "SkinConfig.ini").readText())
            val changed = "Resolution=1920,1080\n".toByteArray()
            val next = "${skinAssetDigest(changed)}\t${changed.size}\tSkinConfig.ini\n".toByteArray()
            try {
                installManagedSkinAssets(out, next) { it.mkdirs() } // incomplete extraction
                throw AssertionError("Incomplete extraction accepted")
            } catch (_: IllegalStateException) { }
            assertEquals(String(data), java.io.File(out, "SkinConfig.ini").readText())
            assertFalse(java.io.File(root, "skin_extracting").exists())
            assertFalse(java.io.File(root, "skin_previous").exists())
        } finally { root.deleteRecursively() }
    }

    @Test fun managedSkinRecoversInterruptedRenameAndRejectsTraversal() {
        val root = java.nio.file.Files.createTempDirectory("skin-recover").toFile()
        val out = java.io.File(root, "skin")
        val backup = java.io.File(root, "skin_previous")
        val data = "test".toByteArray()
        val manifest = "${skinAssetDigest(data)}\t4\tSkinConfig.ini\n".toByteArray()
        try {
            backup.mkdirs()
            java.io.File(backup, "TjaPocketConfig.ini").writeText("custom")
            installManagedSkinAssets(out, manifest) { it.mkdirs(); java.io.File(it, "SkinConfig.ini").writeBytes(data) }
            assertEquals("custom", java.io.File(out, "TjaPocketConfig.ini").readText())
            for (path in listOf("../escape", "/absolute", "C:/outside", "a\\b", "a/../b")) {
                try { parseSkinManifest("${skinAssetDigest(data)}\t4\t$path\n"); throw AssertionError(path) }
                catch (_: IllegalArgumentException) { }
            }
        } finally { root.deleteRecursively() }
    }

    @Test fun skinTouchDrawAndInputUseTheSameFittedViewport() {
        val viewport = FittedRasterViewport()
        viewport.update(2400, 1080, 1280, 720)
        assertEquals(1.5f, viewport.scale, 0f)
        assertEquals(240f, viewport.offsetX, 0f)
        assertEquals(0f, viewport.offsetY, 0f)
        val centerX = viewport.offsetX + 640f * viewport.scale
        val centerY = viewport.offsetY + 686.6667f * viewport.scale
        val logical = gameLogicalPoint(centerX, centerY, 2400, 1080, 1280f, 720f)!!
        assertEquals(1200f, centerX, 0.01f)
        assertEquals(1030f, centerY, 0.01f)
        assertEquals(640f, logical.first, 0.01f)
        assertEquals(686.6667f, logical.second, 0.01f)
        assertEquals(1, nativeTouchKind(logical.first, logical.second, 640f, 686.6667f, 289.6667f))
    }

    @Test fun touchDrumUsesVisibleFaceAndRingForTheFourPads() {
        val cx = 500f
        val cy = 700f
        val radius = 100f
        val innerRatio = 0.95f

        assertEquals(0, nativeTouchKind(cx - 50f, cy, cx, cy, radius, innerRatio))
        assertEquals(1, nativeTouchKind(cx + 50f, cy, cx, cy, radius, innerRatio))
        assertEquals(0, nativeTouchKind(cx - 97f, cy, cx, cy, radius, innerRatio))
        assertEquals(1, nativeTouchKind(cx + 97f, cy, cx, cy, radius, innerRatio))
        assertEquals(2, nativeTouchKind(0f, cy, cx, cy, radius, innerRatio))
        assertEquals(3, nativeTouchKind(1000f, cy, cx, cy, radius, innerRatio))
    }

    @Test fun dfjkKeyboardMatchesOpenTaikoPadsAndTouchRegions() {
        // OpenTaiko 1P defaults: F = LRed (Don left), J = RRed (Don right), D = LBlue (Ka left), K = RBlue (Ka right).
        // The drum areas use the same index as the keys (keyKind): 0 left face, 1 right face, 2 left rim, 3 right rim.
        assertEquals(listOf(android.view.KeyEvent.KEYCODE_F, android.view.KeyEvent.KEYCODE_J,
            android.view.KeyEvent.KEYCODE_D, android.view.KeyEvent.KEYCODE_K), DEFAULT_PAD_KEY_CODES.toList())
        val cx = 500f
        val cy = 700f
        val radius = 100f
        assertEquals(0, nativeTouchKind(cx - 50f, cy, cx, cy, radius))
        assertEquals(1, nativeTouchKind(cx + 50f, cy, cx, cy, radius))
        assertEquals(2, nativeTouchKind(cx - 150f, cy, cx, cy, radius))
        assertEquals(3, nativeTouchKind(cx + 150f, cy, cx, cy, radius))
        assertEquals(0, nativeTouchKind(cx - 97f, cy, cx, cy, radius))
        assertEquals(1, nativeTouchKind(cx + 97f, cy, cx, cy, radius))
    }

    @Test fun gameplayDrumInputIsBlockedBeforePlayDuringPauseLoadingAndResult() {
        for (playing in listOf(false,true)) for (paused in listOf(false,true)) {
            for (result in listOf(false,true)) for (loading in listOf(false,true)) {
                assertEquals(playing && !paused && !result && !loading,
                    canSubmitGameplayInput(playing, paused, result, loading))
            }
        }
    }

    @Test fun backgroundModeSwitchKeepsTheLastCompleteSceneUntilItsReplacementIsReady() {
        assertEquals(false, selectBackgroundPresentationMode(false, true, true, false))
        assertEquals(true, selectBackgroundPresentationMode(false, true, true, true))
        assertEquals(false, selectBackgroundPresentationMode(true, false, false, true))
        assertNull(selectBackgroundPresentationMode(true, null, false, true))
        assertNull(selectBackgroundPresentationMode(null, null, true, false))
    }
    @Test fun skinSelectionUsesCatalogMetadataAndRejectsForeignPaths() {
        val skins = parseSkinCatalog(
            "base\tBase Skin\tassets/base\tskins/base\ttrue\n" +
                "alternate\tAlternate Skin\tassets/alternate\tskins/alternate\tfalse\n",
        ).map { SkinPackage(it.id, it.label, java.io.File("/unused"), it, it.isDefault) }
        assertEquals("base", validStoredSkinId(null, skins))
        assertEquals("base", validStoredSkinId("../secret", skins))
        assertEquals("alternate", validStoredSkinId("alternate", skins))
        val root = java.io.File(java.nio.file.Files.createTempDirectory("tja-skin-test").toFile(), "app").canonicalFile
        val installed = java.io.File(root, "skins/custom").apply { mkdirs() }
        java.io.File(installed, "SkinConfig.ini").writeText("Name=Custom Skin\n")
        assertEquals("skins/custom", installedSkinForPath(root, installed.path)?.id)
        assertEquals("Custom Skin", installedSkinForPath(root, installed.path)?.label)
        assertNull(installedSkinForPath(root, java.io.File(root, "skins/invalid").path))
        assertNull(installedSkinForPath(root, java.io.File(root, "../outside").path))
        root.parentFile!!.deleteRecursively()
    }
    @Test fun installedManagedSkinsKeepSelectionWhenRemovedFromTheBundledCatalog() {
        val root = java.nio.file.Files.createTempDirectory("tja-small-catalog").toFile()
        try {
            val bundled = parseSkinCatalog("pocket-simple\tPocket Simple\tskins/pocket-simple\tskins/pocket-simple\ttrue\n")
                .map { SkinPackage(it.id, it.label, java.io.File("/unused"), it, it.isDefault) }
            fun installed(path: String, id: String?, managed: Boolean): java.io.File {
                val dir = java.io.File(root, path).apply { mkdirs() }
                java.io.File(dir, "SkinConfig.ini").writeText("Name=$path\n")
                if (id != null) java.io.File(dir, "TjaPocketSkin.ini").writeText("id=$id\n")
                if (managed) {
                    java.io.File(dir, ".tja-pocket-assets.manifest").writeText("owned")
                    java.io.File(dir, ".tja-pocket-assets.sha256").writeText("digest")
                }
                return dir
            }
            installed("skins/pocket-simple", "pocket-simple", true)
            installed("skins/jpn-nijiiro", "jpn-nijiiro", true)
            installed("skins/SimpleStyle", "simple-style", true)
            installed("skins/custom", "pocket-simple", false)
            val legacy = installed("skin", "simple-style", false)
            java.io.File(legacy, ".tja-pocket-skin-version").writeText("old")
            val known = parseSkinCatalog("pocket-simple\tPocket Simple\tskins/pocket-simple\tskins/pocket-simple\ttrue\n" +
                "jpn-nijiiro\tNijiiro\tskins/jpn-nijiiro\tskins/jpn-nijiiro\tfalse\n" +
                "simple-style\tSimpleStyle\topen-taiko\tskins/SimpleStyle\tfalse\n")
            val all = bundled + discoverInstalledSkins(root, bundled, known)
            assertEquals(listOf("pocket-simple", "simple-style", "skins/custom", "jpn-nijiiro", "skin"), all.map { it.id })
            assertEquals("jpn-nijiiro", validStoredSkinId("jpn-nijiiro", all))
            val installedNijiiro = all.single { it.id == "jpn-nijiiro" }
            val systemId = "System/jpn-nijiiro"
            val migrated = bundled + installedNijiiro.copy(id = systemId)
            assertEquals(systemId, validStoredSkinId("jpn-nijiiro", migrated))
            assertEquals(systemId, validStoredSkinId(systemId, migrated))
            assertEquals("simple-style", validStoredSkinId("simple-style", all))
            assertEquals("skins/custom", validStoredSkinId("skins/custom", all))
            assertEquals("skin", validStoredSkinId("skin", all))
            assertEquals("skins/jpn-nijiiro", all.single { it.id == "jpn-nijiiro" }.catalog.installDirectory)
            assertEquals(false, all.single { it.id == "jpn-nijiiro" }.bundled)
            assertTrue(java.io.File(root, "skins/jpn-nijiiro/SkinConfig.ini").isFile)
        } finally { root.deleteRecursively() }
    }
    @Test fun legacySkinRemainsSelectableAndImportedMetadataCannotClaimBundledIds() {
        val root = java.nio.file.Files.createTempDirectory("tja-skin-id-collision").toFile()
        try {
            for ((path, managed) in listOf("skin" to false, "skins/a" to true, "skins/b" to true, "skins/SimpleStyle" to true)) {
                val dir = java.io.File(root, path).apply { mkdirs() }
                java.io.File(dir, "SkinConfig.ini").writeText("Name=$path\n")
                java.io.File(dir, "TjaPocketSkin.ini").writeText("id=simple-style\n")
                if (managed) {
                    java.io.File(dir, ".tja-pocket-assets.manifest").writeText("owned")
                    java.io.File(dir, ".tja-pocket-assets.sha256").writeText("digest")
                } else java.io.File(dir, ".tja-pocket-skin-version").writeText("old")
            }
            val known = parseSkinCatalog("simple-style\tSimpleStyle\topen-taiko\tskins/SimpleStyle\ttrue\n")
            // Only the registered install path may carry a catalog ID; a
            // legacy folder or an imported TjaPocketSkin.ini cannot claim it.
            assertEquals(listOf("simple-style", "skins/a", "skins/b", "skin"),
                discoverInstalledSkins(root, emptyList(), known).map { it.id })
        } finally { root.deleteRecursively() }
    }
    @Test fun skinOwnershipDropsCharacterAndFontChoicesFromAnotherSkin() {
        val root = java.nio.file.Files.createTempDirectory("tja-content-owner").toFile()
        try {
            for (name in listOf("A", "B")) {
                val skin = java.io.File(root, "System/$name")
                java.io.File(skin, "Graphics/5_Game/1_Chara/Normal").mkdirs()
                java.io.File(skin, "Graphics/5_Game/1_Chara/Normal/0.png").writeBytes(byteArrayOf(1))
                java.io.File(skin, "Graphics/5_Game/1_Chara/CharaConfig.txt").writeText("Name=$name\n")
                java.io.File(skin, "Graphics/5_Game/18_PuchiChara").mkdirs()
                java.io.File(skin, "Graphics/5_Game/18_PuchiChara/0.png").writeBytes(byteArrayOf(1))
                java.io.File(skin, "SkinConfig.ini").writeText("Name=$name\n")
            }
            for (kind in listOf("Characters", "PuchiChara")) {
                val none = java.io.File(root, "Global/$kind/00 - None")
                none.mkdirs()
                java.io.File(none, "Metadata.json").writeText("{}\n")
            }
            val content = java.io.File(root, ".tjapocket-content.ini")
            content.writeText("Characters=@content/System/B/Graphics/5_Game/1_Chara\n" +
                "PuchiChara=@content/System/B/Graphics/5_Game/18_PuchiChara/0.png\n" +
                "Font=System/B/Fonts/font.ttf\n")
            NativeContent.reconcileSkinOwnership(root, java.io.File(root, "System/A"))
            val values = content.readLines().mapNotNull {
                it.split('=', limit = 2).takeIf { parts -> parts.size == 2 }?.let { parts -> parts[0] to parts[1] }
            }.toMap()
            assertTrue(values.getValue("Characters").contains("System/A/"))
            assertTrue(!values.getValue("PuchiChara").contains("System/B/"))
            assertNull(values["Font"])
        } finally { root.deleteRecursively() }
    }
    @Test fun skinSwitchDropsCharacterAndFontChoicesFromAnotherSkin() {
        val root = java.nio.file.Files.createTempDirectory("tja-content-switch").toFile()
        try {
            for (name in listOf("A", "B")) {
                val skin = java.io.File(root, "System/$name")
                java.io.File(skin, "Graphics/5_Game/1_Chara/Normal").mkdirs()
                java.io.File(skin, "Graphics/5_Game/1_Chara/Normal/0.png").writeBytes(byteArrayOf(1))
                java.io.File(skin, "Graphics/5_Game/1_Chara/CharaConfig.txt").writeText("Name=$name\n")
                java.io.File(skin, "Graphics/5_Game/18_PuchiChara").mkdirs()
                java.io.File(skin, "Graphics/5_Game/18_PuchiChara/0.png").writeBytes(byteArrayOf(1))
                java.io.File(skin, "SkinConfig.ini").writeText("Name=$name\n")
            }
            val content = java.io.File(root, ".tjapocket-content.ini")
            content.writeText("Characters=@content/System/B/Graphics/5_Game/1_Chara\n" +
                "PuchiChara=@content/System/B/Graphics/5_Game/18_PuchiChara/0.png\n")
            NativeContent.activateSkin(root, java.io.File(root, "System/A"))
            val values = content.readLines().mapNotNull {
                it.split('=', limit = 2).takeIf { parts -> parts.size == 2 }?.let { parts -> parts[0] to parts[1] }
            }.toMap()
            assertTrue(values.getValue("Characters").contains("System/A/"))
            assertTrue(values.getValue("PuchiChara").contains("System/A/"))
        } finally { root.deleteRecursively() }
    }
    @Test fun endingFramesAreNotMistakenForAnAlreadyPublishedStaticScene() {
        assertTrue(foregroundRasterNeedsFrame(false, false, false))
        assertFalse(foregroundRasterNeedsFrame(false, false, true))
        assertTrue(foregroundRasterNeedsFrame(false, true, true))
        assertTrue(foregroundRasterNeedsFrame(true, false, true))
    }
    @Test fun sharedNamesPreserveWaveSpellingButRejectPaths() {
        val root = java.io.File(System.getProperty("java.io.tmpdir"), "tja-share-test")
        val name = "曲♪ [mix]!.ogg"
        assertEquals(name, importedFileTarget(root, name)?.name)
        for (invalid in listOf("", ".", "..", "../escape.tja", "sub/song.tja", "sub\\song.tja", "/song.tja", "a\u0000.tja", "a\n.tja")) {
            assertNull(invalid, importedFileTarget(root, invalid))
        }
    }

    @Test fun allImportStreamsEnforceActualBytesAndCancellation() {
        val bytes = ByteArray(70_000) { (it % 251).toByte() }
        val output = java.io.ByteArrayOutputStream()
        assertEquals(70_000L, copyImportStream(bytes.inputStream(), output, 70_000L) { false })
        assertTrue(bytes.contentEquals(output.toByteArray()))
        try {
            copyImportStream(bytes.inputStream(), java.io.ByteArrayOutputStream(), 69_999L) { false }
            org.junit.Assert.fail("An understated provider size must not bypass the byte limit")
        } catch (_: java.io.IOException) { }
        val cancelledOutput = java.io.ByteArrayOutputStream()
        try {
            copyImportStream(bytes.inputStream(), cancelledOutput, 70_000L) { true }
            org.junit.Assert.fail("Cancelled imports must stop")
        } catch (_: java.io.InterruptedIOException) { }
        assertEquals(0, cancelledOutput.size())
        assertEquals(0L, copyImportStream(byteArrayOf().inputStream(), cancelledOutput, 0L) { false })
    }
    @Test fun debugSpriteKindCounterCountsBoundedTextureSlots() {
        val stride = 16
        val commands = FloatArray(stride * 5)
        listOf(0, 24, 25, 27, 30).forEachIndexed { index, slot -> commands[index * stride] = slot.toFloat() }
        val totals = IntArray(30)

        accumulateSpriteTextureCounts(commands, 8, stride, totals)

        assertEquals(1, totals[0])
        assertEquals(1, totals[24])
        assertEquals(1, totals[25])
        assertEquals(1, totals[27])
        assertEquals(0, totals[29])
    }

    @Test fun spriteDiagnosticsRetainDistinctNotesSheetSourceRectsAcrossFrames() {
        val stride = 16
        val commands = FloatArray(stride * 6)
        fun command(index: Int, texture: Int, x: Int, y: Int, width: Int = 32, height: Int = 32) {
            val base = index * stride
            commands[base] = texture.toFloat()
            commands[base + 3] = x.toFloat()
            commands[base + 4] = y.toFloat()
            commands[base + 5] = width.toFloat()
            commands[base + 6] = height.toFloat()
        }
        command(0, 0, 0, 0)
        command(1, 0, 0, 0)
        command(2, 0, 32, 0)
        command(3, 24, 0, 0)
        command(4, 0, 0, 32)
        command(5, 0, 64, 0)

        val sourceRects = IntArray(16)
        val firstCount = accumulateSpriteNoteSourceRects(commands, 5, stride, 0, sourceRects, 0)
        assertEquals(3, firstCount)
        assertEquals(listOf(0, 0, 32, 32, 32, 0, 32, 32, 0, 32, 32, 32), sourceRects.take(12))
        assertEquals(4, accumulateSpriteNoteSourceRects(commands, 6, stride, 0, sourceRects, firstCount))
        assertEquals(listOf(64, 0, 32, 32), sourceRects.slice(12..15))
    }

    @Test fun spriteDiagnosticsRetainDistinctNotesSheetSourceRectsWithoutAllocatingResults() {
        val stride = 16
        val commands = FloatArray(stride * 6)
        fun command(index: Int, texture: Int, x: Int, y: Int, width: Int = 32, height: Int = 32) {
            val base = index * stride
            commands[base] = texture.toFloat()
            commands[base + 3] = x.toFloat()
            commands[base + 4] = y.toFloat()
            commands[base + 5] = width.toFloat()
            commands[base + 6] = height.toFloat()
        }
        command(0, 0, 0, 0)
        command(1, 0, 0, 0) // duplicate cells are counted once
        command(2, 0, 32, 0)
        command(3, 24, 0, 0) // special texture is not a Notes.png rectangle
        command(4, 0, 0, 32)
        command(5, 0, 64, 0)

        val rects = IntArray(16)
        val firstCount = accumulateSpriteNoteSourceRects(commands, 5, stride, 0, rects, 0)
        assertEquals(3, firstCount)
        assertEquals(listOf(0, 0, 32, 32, 32, 0, 32, 32, 0, 32, 32, 32), rects.take(12))

        val secondCount = accumulateSpriteNoteSourceRects(commands, 6, stride, 0, rects, firstCount)
        assertEquals(4, secondCount)
        assertEquals(listOf(64, 0, 32, 32), rects.slice(12..15))
    }

    @Test fun screenCadenceMeterTracksAllRequestedDisplayRates() {
        for (rate in listOf(60f, 90f, 120f, 144f)) {
            val meter = ChoreographerRateMeter()
            val intervalNanos = (1_000_000_000.0 / rate).toLong()
            var reading: com.drawk.tjapocket.native.ScreenFrameWindow? = null
            for (frame in 0L..128L) {
                val sample = meter.record(1_000_000_000L + frame * intervalNanos, rate)
                if (sample != null) reading = sample
            }
            assertNotNull("$rate Hz cadence window", reading)
            assertEquals(rate, reading!!.requestedHz, 0f)
            assertEquals(rate, reading.measuredHz, 0.01f)
            assertEquals(0, reading.jankFrames)
            assertEquals(0, reading.missedVsyncs)
        }
    }

    @Test fun pauseButtonOnlyActivatesForAnInsideReleaseFromAnUncancelledPress() {
        assertTrue(pauseReleaseShouldActivate(true, false, 24f, 24f, 48, 48))
        assertFalse(pauseReleaseShouldActivate(false, false, 24f, 24f, 48, 48))
        assertFalse(pauseReleaseShouldActivate(true, true, 24f, 24f, 48, 48))
        assertFalse(pauseReleaseShouldActivate(true, false, 49f, 24f, 48, 48))
        assertFalse(pauseReleaseShouldActivate(true, false, 24f, -1f, 48, 48))
    }

    @Test fun debugSongSelectRootMustStayUnderTheAppsExternalFilesDirectory() {
        val temporaryRoot = java.nio.file.Files.createTempDirectory("tjapocket-select-root").toFile()
        try {
            val appFiles = java.io.File(temporaryRoot, "files").apply { mkdirs() }
            val isolated = java.io.File(appFiles, "isolated-songs").apply { mkdirs() }
            val outside = java.io.File(temporaryRoot, "outside").apply { mkdirs() }
            assertEquals(isolated.canonicalFile, canonicalChartRoot(appFiles, isolated.path))
            assertNull(canonicalChartRoot(appFiles, java.io.File(appFiles, "missing").path))
            assertNull(canonicalChartRoot(appFiles, outside.path))
            assertNull(canonicalChartRoot(appFiles, java.io.File(appFiles, "../outside").path))
        } finally {
            temporaryRoot.deleteRecursively()
        }
    }

    @Test fun choreographerRateMeterTracksSixtyThroughOneFortyFourHertz() {
        for (rate in listOf(60f, 90f, 120f, 144f)) {
            val meter = ChoreographerRateMeter()
            val intervalNanos = (1_000_000_000.0 / rate).toLong()
            var window: com.drawk.tjapocket.native.ScreenFrameWindow? = null
            for (frame in 0L..128L) {
                meter.record(1_000_000_000L + frame * intervalNanos, rate, 500_000L)?.let { window = it }
            }
            assertNotNull("$rate Hz cadence window", window)
            assertEquals(rate, window!!.requestedHz, 0f)
            assertEquals(rate, window.measuredHz, 0.01f)
            assertEquals(0.5f, window.averageWorkMs, 0f)
            assertEquals(0.5f, window.maximumWorkMs, 0f)
            assertEquals(0, window.jankFrames)
            assertEquals(0, window.missedVsyncs)
        }
    }

    @Test fun duplicateCallbacksDoNotFabricateDisplayedFramesOrResetTheRateWindow() {
        val meter = ChoreographerRateMeter()
        val interval = 8_333_333L
        var window: com.drawk.tjapocket.native.ScreenFrameWindow? = null
        for (frame in 0L..128L) {
            val time = 1_000_000_000L + frame * interval
            meter.record(time, 120f, 500_000L)?.let { window = it }
            assertNull(meter.record(time, 120f, 500_000L))
            assertNull(meter.record(time - 1L, 120f, 500_000L))
        }
        assertNotNull(window)
        assertEquals(120f, window!!.measuredHz, 0.01f)
        assertEquals(0, window.missedVsyncs)
    }

    @Test fun fittedTouchCoordinatesInvertTheGameplayCanvasScale() {
        assertEquals(
            960f to 1030f,
            gameLogicalPoint(1200f, 1030f, 2400, 1080, 1920f, 1080f),
        )
        assertEquals(
            -140f to 540f,
            gameLogicalPoint(100f, 540f, 2400, 1080, 1920f, 1080f),
        )
    }

    @Test fun touchBeforeTheGameplayRootIsMeasuredIsIgnored() {
        assertNull(gameLogicalPoint(1200f, 1030f, 0, 0, 1920f, 1080f))
    }

    @Test fun reducedRasterSpritesStillAlignWithTheLogicalJudgePosition() {
        val viewport = FittedRasterViewport()
        viewport.update(2400, 1080, 960, 540)
        assertEquals(2f, viewport.scale, 0f)
        assertEquals(240f, viewport.offsetX, 0f)
        assertEquals(0f, viewport.offsetY, 0f)
        assertEquals(763f, viewport.offsetX + (523f * 0.5f) * viewport.scale, 0f)
    }

    @Test fun gpuNotePositionUsesAudioTimeInsteadOfProducerFrameCount() {
        val anchorMs = 12_000f
        val noteX = 700f
        val velocity = -360f
        assertEquals(694.24f, extrapolateSpriteCoordinate(noteX, velocity, anchorMs, 12_016f), 0.001f)
        assertEquals(noteX, extrapolateSpriteCoordinate(noteX, velocity, anchorMs, 11_999f), 0f)
    }

    @Test fun hardwareBitmapFramesAreRetiredBeforeTheirPixelsCanBeReused() {
        val retired = RetiredFrameIndices(3)
        retired.retire(0)
        retired.retire(1)
        retired.retire(2)
        assertEquals(true, retired.contains(0))
        retired.retire(3)
        assertEquals(false, retired.contains(0))
        assertEquals(true, retired.contains(1))
        assertEquals(true, retired.contains(3))
    }

    @Test fun renderBufferScanSkipsDisplayedReadyInFlightAndRetiredSlots() {
        val retired = RetiredFrameIndices(3)
        retired.retire(2)
        assertEquals(1, firstAvailableRenderBuffer(RenderBufferState(3, 0, -1, -1, retired)))
        assertEquals(-1, firstAvailableRenderBuffer(RenderBufferState(3, 0, 1, 2, retired)))
        assertEquals(-1, firstAvailableRenderBuffer(RenderBufferState(-1, -1, -1, -1)))
    }

    @Test fun trainingResumeCannotReusePublishedSpritesFromBeforeSeek() {
        val pool=HardwareSpriteFramePool(4)
        val slot=pool.beginWrite()!!
        pool.publish(slot,1)
        assertEquals(true,pool.hasPublishedFrame())
        pool.discardPublishedFrame()
        assertEquals(false,pool.hasPublishedFrame())
        assertEquals(null,pool.acquire())
        val next=pool.beginWrite()!!
        pool.publish(next,1)
        assertEquals(true,pool.hasPublishedFrame())
    }

    @Test fun hardwareSpriteFramesCannotBeOverwrittenUntilTheirCanvasReaderReleasesTheSlot() {
        val pool = HardwareSpriteFramePool(capacity = 4)
        assertEquals(false, pool.hasPublishedFrame())

        val firstSlot = pool.beginWrite()!!
        firstSlot.commands[0] = 10f
        assertEquals(true, pool.publish(firstSlot, 1))
        assertEquals(true, pool.hasPublishedFrame())
        val firstFrame = pool.acquire()!!
        assertEquals(10f, firstFrame.commands[0], 0f)
        assertEquals(null, pool.acquire())

        val secondSlot = pool.beginWrite()!!
        assertNotSame(firstFrame, secondSlot)
        secondSlot.commands[0] = 20f
        assertEquals(true, pool.publish(secondSlot, 1))
        val secondFrame = pool.acquire()!!
        assertEquals(null, pool.acquire())

        val thirdSlot = pool.beginWrite()!!
        assertNotSame(firstFrame, thirdSlot)
        assertNotSame(secondFrame, thirdSlot)
        thirdSlot.commands[0] = 30f
        assertEquals(true, pool.publish(thirdSlot, 1))
        val thirdFrame = pool.acquire()!!
        assertEquals(null, pool.beginWrite())

        pool.release(firstFrame)
        val reclaimed = pool.beginWrite()!!
        assertSame(firstFrame, reclaimed)
        assertEquals(30f, thirdFrame.commands[0], 0f)
        pool.release(secondFrame)
        pool.release(thirdFrame)
        assertNotNull(pool.beginWrite())
    }

    @Test fun audioHeadClockNeverReadsTheRetiredTrackAfterReplacement() {
        val clock = AudioHeadClock()
        var oldTrackReleased = false
        clock.replace(100L) {
            check(!oldTrackReleased)
            17L
        }
        assertEquals(117L, clock.samplePlayedFrames())

        clock.replace(2_000L) { 23L }
        oldTrackReleased = true
        assertEquals(2_023L, clock.samplePlayedFrames())
        clock.clear()
        assertEquals(-1L, clock.samplePlayedFrames())
    }

    @Test fun runtimeSpriteFallbackRemainsDisabledAcrossPlaybackRestarts() {
        assertEquals(true, hardwareSpriteModeEnabled(true, true, false))
        assertEquals(false, hardwareSpriteModeEnabled(false, true, false))
        assertEquals(false, hardwareSpriteModeEnabled(true, false, false))
        assertEquals(false, hardwareSpriteModeEnabled(true, true, true))
    }

    @Test fun backgroundSpritesRemainAvailableWhenGameplayNotesUseRasterFallback() {
        assertEquals(true, hardwareBackgroundSpriteModeEnabled(true, true))
        assertEquals(false, hardwareBackgroundSpriteModeEnabled(false, true))
        assertEquals(false, hardwareBackgroundSpriteModeEnabled(true, false))
    }

    @Test fun stoppingARenderWorkerInvalidatesItsInFlightFrameBeforeTheNextGeneration() {
        val epoch = RenderWorkerEpoch()
        val previous = epoch.current()
        assertEquals(true, epoch.isCurrent(previous))

        epoch.invalidate()

        val resumed = epoch.current()
        assertEquals(false, epoch.isCurrent(previous))
        assertEquals(true, epoch.isCurrent(resumed))
    }

    @Test fun nativeDrumMapsFaceAndRimToOpenTaikoFourPadKinds() {
        assertEquals(0, nativeTouchKind(900f, 1030f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(1, nativeTouchKind(1020f, 1030f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(0, nativeTouchKind(542f, 1030f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(1, nativeTouchKind(1378f, 1030f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(2, nativeTouchKind(0f, 0f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(3, nativeTouchKind(1919f, 0f, 960f, 1030f, 434.5f, 0.95f))
    }

    @Test fun menuAcquisitionCountersSeparateFreshRepeatedAndDroppedFrames() {
        val mailbox = MenuFrameMailbox(3)
        assertEquals(-1, mailbox.acquireLatest())
        val first = mailbox.takeWorkSlot()
        mailbox.publish(first)
        assertEquals(first, mailbox.acquireLatest())
        assertEquals(first, mailbox.acquireLatest())
        val second = mailbox.takeWorkSlot()
        mailbox.publish(second)
        val third = mailbox.takeWorkSlot()
        mailbox.publish(third)
        assertEquals(third, mailbox.acquireLatest())
        assertEquals(Triple(2L, 1L, 1L), mailbox.frameAcquisitionCounts())
    }

    @Test fun selectionReturnCoverWaitsForAFrameFromTheResumedRasterGeneration() {
        assertEquals(false, menuRasterFrameMatchesGeneration(4L, 5L))
        assertEquals(true, menuRasterFrameMatchesGeneration(5L, 5L))
        assertEquals(false, menuRasterFrameMatchesGeneration(0L, 0L))
    }

    @Test fun touchOverlayMigrationUpdatesOnlyTheBundledDefaultRatio() {
        val previousDefault = "[TjaPocket]\ntouch_drum_opacity=1.0\ntouch_drum_inner_ratio=0.97235\n"
        assertEquals(
            "[TjaPocket]\ntouch_drum_opacity=1.0\ntouch_drum_inner_ratio=0.95\n",
            migrateTouchDrumRatio(previousDefault, "0.97235", "0.95"),
        )
        val custom = previousDefault.replace("touch_drum_opacity=1.0", "touch_drum_opacity=0.65")
        assertEquals(
            "[TjaPocket]\ntouch_drum_opacity=0.65\ntouch_drum_inner_ratio=0.95\n",
            migrateTouchDrumRatio(custom, "0.97235", "0.95"),
        )
        assertEquals(
            "[TjaPocket]\ntouch_drum_inner_ratio=0.8\n",
            migrateTouchDrumRatio("[TjaPocket]\ntouch_drum_inner_ratio=0.8\n", "0.97235", "0.95"),
        )
    }

    @Test fun touchDrumPresentationMigrationOnlyChangesLegacyDefaults() {
        assertEquals(
            "[TjaPocket]\r\ntouch_drum_radius=434.5\r\ntouch_drum_opacity=0.22\r\n",
            migrateTouchDrumPresentation(
                "[TjaPocket]\r\ntouch_drum_radius=434.5\r\ntouch_drum_opacity=1.0\r\n",
            ),
        )
        val custom = "touch_drum_radius=312\ntouch_drum_opacity=0.4\n"
        assertEquals(custom, migrateTouchDrumPresentation(custom))
    }

    @Test fun framePacingReportsOutlierFramesAndApproximateMissedVsyncs() {
        assertEquals(
            FramePacingOutliers(0, 0),
            framePacingOutliers(longArrayOf(8_330, 8_350, 8_360), 8_350),
        )
        assertEquals(
            FramePacingOutliers(2, 3),
            framePacingOutliers(longArrayOf(8_330, 16_680, 25_050), 8_350),
        )
    }

    @Test fun gameplayChoosesHighestSupportedRateWithinTheUserPeak() {
        val modes = listOf(59.94f, 89.91f, 119.88f, 143.97f)
        assertEquals(119.88f, preferredGameRefreshRate(modes, 59.94f, 120f), 0f)
        assertEquals(89.91f, preferredGameRefreshRate(modes, 59.94f, 90f), 0f)
        assertEquals(59.94f, preferredGameRefreshRate(modes, 119.88f, 60f), 0f)
        assertEquals(143.97f, preferredGameRefreshRate(modes, 59.94f, 144f), 0f)
        assertEquals(119.88f, preferredGameRefreshRate(modes, 119.88f, null), 0f)
        assertEquals(59.94f, preferredGameRefreshRate(modes, 59.94f, null), 0f)
    }

    @Test fun audioEventEstimateUsesPlayedFramesAndEventDispatchAge() {
        assertEquals(
            7480.0,
            estimateAudioEventTimeMs(
                playedFrames = 480_000,
                sampleRate = 48_000,
                leadInMs = 2500.0,
                eventTimeNanos = 980_000_000,
                sampledAtNanos = 1_000_000_000,
            ),
            0.001,
        )
        assertTrue(
            estimateAudioEventTimeMs(480_000,0,2500.0,980_000_000,1_000_000_000).isNaN(),
        )
    }

    @Test fun audioEventTimestampKeepsNanosecondsWhenThePlatformProvidesThem() {
        assertEquals(1_234_567_890L, audioEventTimestampNanos(34, 1_234L, 1_234_567_890L))
        assertEquals(1_234_567_890L, audioEventTimestampNanos(35, 1_234L, 1_234_567_890L))
        assertEquals(1_234_000_000L, audioEventTimestampNanos(24, 1_234L, 1_234_567_890L))
        assertEquals(1_234_000_000L, audioEventTimestampNanos(33, 1_234L, 1_234_567_890L))
        assertEquals(1_234_000_000L, audioEventTimestampNanos(34, 1_234L, null))
    }

    @Test fun highRefreshHintNeverPinsAConflictingDisplayMode() {
        for (rate in listOf(60f, 90f, 120f, 144f)) {
            assertEquals(WindowRefreshHint(0, rate), preferredWindowRefreshHint(rate))
        }
    }

    @Test fun gameplayAndResultRasterFitTheAvailableDisplayPixels() {
        assertEquals(1280 to 720, viewportRenderResolution(1920, 1080, 1280, 720))
        assertEquals(1920 to 1080, viewportRenderResolution(1920, 1080, 2560, 1440))
        assertEquals(720 to 405, viewportRenderResolution(1920, 1080, 720, 1280))
        assertEquals(1920 to 1080, viewportRenderResolution(1920, 1080, 0, 720))
        assertEquals(1 to 1, viewportRenderResolution(0, 0, 720, 1280))
    }

    @Test fun selectAndDifficultyRastersUseTheSameViewportSizingRule() {
        assertEquals(1280 to 720, viewportRenderResolution(1920, 1080, 1280, 720))
        assertEquals(1280 to 720, viewportRenderResolution(1280, 720, 1280, 720))
    }

    @Test fun selectTouchUsesHorizontalPreviousCenterDecideAndNextZones() {
        assertEquals(-1, selectTouchNavigation(2400, 0f))
        assertEquals(-1, selectTouchNavigation(2400, 799f))
        assertEquals(0, selectTouchNavigation(2400, 800f))
        assertEquals(0, selectTouchNavigation(2400, 1600f))
        assertEquals(1, selectTouchNavigation(2400, 1601f))
        assertNull(selectTouchNavigation(0, 1200f))
        assertNull(selectTouchNavigation(2400, Float.NaN))
    }

    @Test fun menuRasterHandoffNeverLetsTheWorkerReuseTheDisplayedBitmap() {
        val mailbox = MenuFrameMailbox(3)
        assertEquals(-1, mailbox.acquireLatest())

        val first = mailbox.takeWorkSlot()
        mailbox.publish(first)
        assertEquals(first, mailbox.acquireLatest())

        val second = mailbox.takeWorkSlot()
        assertTrue(second != first)
        mailbox.publish(second)
        val third = mailbox.takeWorkSlot()
        assertTrue(third != first && third != second)
        mailbox.publish(third)
        assertEquals(third, mailbox.acquireLatest())

        val canceled = mailbox.takeWorkSlot()
        assertTrue(canceled != third)
        mailbox.cancelWork(canceled)
        assertEquals(third, mailbox.acquireLatest())
    }

    @Test fun startingAnotherRasterCannotEraseTheFirstPublishedMenuFrame() {
        val mailbox = MenuFrameMailbox(3)
        val ready = mailbox.takeWorkSlot()
        mailbox.publish(ready)
        val rendering = mailbox.takeWorkSlot()
        assertTrue(rendering != ready)
        assertEquals(ready, mailbox.acquireLatest())
        mailbox.publish(rendering)
        assertEquals(rendering, mailbox.acquireLatest())
    }

    @Test fun importedFolderNamesCannotEscapeTheirDestination() {
        assertEquals("song.tja", safeImportedFileName("..\\..\\song.tja"))
        assertEquals("untitled", safeImportedFileName("../"))
        assertEquals("bad_name_.tja", safeImportedFileName("bad:name?.tja"))
        assertEquals(120, safeImportedFileName("x".repeat(200)).length)
    }

    @Test fun brokenChartScanShowsFilenameAndCauseWithoutAnUnboundedToast() {
        assertEquals(null, scanIssueToastMessage(null))
        assertEquals(null, scanIssueToastMessage("0"))
        assertEquals("譜面を読み込めません: bad.tja: invalid BPM (+1)", scanIssueToastMessage("2\nbad.tja\tinvalid BPM\nother.tja\tmissing #START"))
        val bounded = scanIssueToastMessage("1\n${"x".repeat(200)}\t${"r".repeat(200)}")!!
        assertTrue(bounded.length in 121..170)
        assertEquals("曲を追加しました: 1", importCompletionToastMessage(1, null))
        assertEquals(
            "曲を追加: 2 / 譜面を読み込めません: broken.tja: invalid BPM",
            importCompletionToastMessage(2, "譜面を読み込めません: broken.tja: invalid BPM"),
        )
    }

    @Test fun softwareRastersRequestEverySupportedDisplayRefresh() {
        for (displayHz in listOf(60, 90, 120, 144)) {
            val gate = RefreshRateGate(maxRateHz = 144f)
            var callbacks = 0
            var rasterRequests = 0
            val callbackCount = displayHz * 2
            for (frame in 0..callbackCount) {
                val frameTimeNs = frame * 1_000_000_000L / displayHz
                callbacks++
                if (gate.shouldRequest(frameTimeNs, displayHz.toFloat())) rasterRequests++
            }
            assertEquals("software raster follows $displayHz Hz", callbackCount + 1, rasterRequests)
            assertEquals("the display callback still follows $displayHz Hz", callbackCount + 1, callbacks)
        }
    }

    @Test fun openTaikoBackgroundSpriteSlotsStayWithinTheReservedWireRange() {
        for (slot in 30..38) assertTrue("background sprite slot $slot", isBackgroundSpriteSlot(slot, 9))
        assertFalse(isBackgroundSpriteSlot(29, 9))
        assertFalse(isBackgroundSpriteSlot(39, 9))
        assertTrue(isBackgroundSpriteSlot(39, 10))
        for (index in 0..127) {
            assertEquals(index, gameplayCatalogTextureIndex(30 + index, 128))
            assertEquals(index, gameplayCatalogTextureIndex(1139 + index, 128))
            assertFalse("Kusudama Lua is a foreground actor", isBackgroundSpriteSlot(1139 + index, 128))
        }
        for (slot in listOf(29, 158, 1138, 1267)) {
            assertEquals(-1, gameplayCatalogTextureIndex(slot, 128))
        }
        assertEquals(-1, gameplayCatalogTextureIndex(1139, 0))
    }

    @Test fun laneUnderlaySlotsKeepFlashesBelowNotesAndSeparateFromLua() {
        for (slot in listOf(5,1267,1268,1269,1270,1271,1272,1273,1600,1601,1602,1603,1604,1605)) assertTrue(isGameplayLaneUnderlaySlot(slot))
        for (slot in listOf(0,6,10,11,30,157,1139,1266,1274,1275,1276)) assertFalse(isGameplayLaneUnderlaySlot(slot))
    }

    @Test fun hardwareBackgroundSpriteScanUsesOnlyTheBoundedCommandPrefix() {
        val stride = 16
        val commands = FloatArray(stride * 3)
        commands[0] = 5f
        commands[stride] = 6f
        commands[stride * 2] = 30f
        assertTrue(containsBackgroundSprite(commands, 3, stride, 9))
        assertFalse(containsBackgroundSprite(commands, 2, stride, 9))
        assertTrue(containsBackgroundSprite(commands, 99, stride, 9))
        assertFalse(containsBackgroundSprite(commands, 3, 0, 9))
        assertFalse(containsBackgroundSprite(commands, 3, stride, 0))
    }

    @Test fun backgroundBlendWireCodesOnlyAdvertiseCanvasModesWithMatches() {
        for (code in listOf(0, 1, 2, 4)) {
            assertTrue("supported background blend code $code", isHardwareBackgroundBlendCodeSupported(code))
        }
        assertFalse("Sub remains on the CPU fallback", isHardwareBackgroundBlendCodeSupported(3))
    }

    @Test fun backgroundAndForegroundFlipBitsDoNotChangeTheirBlendCodes() {
        for (blend in 0..4) {
            for (flip in listOf(false, true)) {
                val background = blend or (if (flip) 8 else 0)
                val foreground = (blend shl 1) or (if (flip) 1 else 0)
                assertEquals(blend, gameplaySpriteBlendCode(background, true))
                assertEquals(blend, gameplaySpriteBlendCode(foreground, false))
                assertEquals(flip, gameplaySpriteFlipX(background, true))
                assertEquals(flip, gameplaySpriteFlipX(foreground, false))
            }
        }
    }
}
