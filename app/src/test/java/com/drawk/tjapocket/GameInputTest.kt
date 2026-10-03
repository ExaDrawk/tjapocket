package com.drawk.tjapocket

import com.drawk.tjapocket.native.nativeTouchKind
import com.drawk.tjapocket.native.accumulateSpriteTextureCounts
import com.drawk.tjapocket.native.accumulateSpriteNoteSourceRects
import com.drawk.tjapocket.native.accumulateSpriteNoteSourceRects
import com.drawk.tjapocket.native.gameLogicalPoint
import com.drawk.tjapocket.native.canonicalChartRoot
import com.drawk.tjapocket.native.ChoreographerRateMeter
import com.drawk.tjapocket.native.pauseReleaseShouldActivate
import com.drawk.tjapocket.native.extrapolateSpriteCoordinate
import com.drawk.tjapocket.native.migrateTouchDrumRatio
import com.drawk.tjapocket.native.migrateTouchDrumPresentation
import com.drawk.tjapocket.native.FittedRasterViewport
import com.drawk.tjapocket.native.RetiredFrameIndices
import com.drawk.tjapocket.native.firstAvailableRenderBuffer
import com.drawk.tjapocket.native.RefreshRateGate
import com.drawk.tjapocket.native.HardwareSpriteFramePool
import com.drawk.tjapocket.native.AudioHeadClock
import com.drawk.tjapocket.native.hardwareSpriteModeEnabled
import com.drawk.tjapocket.native.RenderWorkerEpoch
import com.drawk.tjapocket.native.framePacingOutliers
import com.drawk.tjapocket.native.FramePacingOutliers
import com.drawk.tjapocket.native.preferredGameRefreshRate
import com.drawk.tjapocket.native.preferredWindowRefreshHint
import com.drawk.tjapocket.native.WindowRefreshHint
import com.drawk.tjapocket.native.isBackgroundSpriteSlot
import com.drawk.tjapocket.native.containsBackgroundSprite
import com.drawk.tjapocket.native.isHardwareBackgroundBlendCodeSupported
import com.drawk.tjapocket.native.estimateAudioEventTimeMs
import com.drawk.tjapocket.native.audioEventTimestampNanos
import com.drawk.tjapocket.native.resultRenderResolution
import com.drawk.tjapocket.native.renderResolutionForRefreshRate
import com.drawk.tjapocket.native.menuRenderResolution
import com.drawk.tjapocket.native.selectTouchNavigation
import com.drawk.tjapocket.native.MenuFrameMailbox
import com.drawk.tjapocket.native.validStoredSkinId
import com.drawk.tjapocket.native.installedSkinForPath
import com.drawk.tjapocket.native.builtinSkins
import com.drawk.tjapocket.native.installManagedSkinAssets
import com.drawk.tjapocket.native.parseSkinManifest
import com.drawk.tjapocket.native.skinAssetDigest
import com.drawk.tjapocket.native.foregroundRasterNeedsFrame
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

    @Test fun nijiiroTouchDrawAndInputUseTheSameFittedViewport() {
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
        assertEquals(1, nativeTouchKind(logical.first, logical.second, 640f, 686.6667f, 289.6667f, 0.95f))
    }
    @Test fun skinSelectionKeepsSeparateStableDirectoriesAndRejectsForeignPaths() {
        assertEquals("simple-style", validStoredSkinId(null))
        assertEquals("simple-style", validStoredSkinId("../secret"))
        assertEquals("jpn-nijiiro", validStoredSkinId("jpn-nijiiro"))
        assertEquals(2, builtinSkins.map { it.directory }.distinct().size)
        val root = java.io.File(System.getProperty("java.io.tmpdir"), "tja-skin-test").canonicalFile
        assertEquals("simple-style", installedSkinForPath(root, java.io.File(root, "skin").path)?.id)
        assertEquals("jpn-nijiiro", installedSkinForPath(root, java.io.File(root, "skins/jpn-nijiiro").path)?.id)
        assertNull(installedSkinForPath(root, java.io.File(root, "skins/jpn-nijiiro-evil").path))
        assertNull(installedSkinForPath(root, java.io.File(root, "../outside").path))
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
            assertEquals(rate, window!!.measuredHz, 0.01f)
            assertEquals(0.5f, window!!.averageWorkMs, 0f)
            assertEquals(0.5f, window!!.maximumWorkMs, 0f)
            assertEquals(0, window!!.jankFrames)
            assertEquals(0, window!!.missedVsyncs)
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
        assertEquals(0, window!!.missedVsyncs)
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
        assertEquals(1, firstAvailableRenderBuffer(3, 0, -1, -1, retired))
        assertEquals(-1, firstAvailableRenderBuffer(3, 0, 1, 2, retired))
        assertEquals(-1, firstAvailableRenderBuffer(-1, -1, -1, -1))
    }

    @Test fun hardwareSpriteFramesCannotBeOverwrittenUntilTheirCanvasReaderReleasesTheSlot() {
        val pool = HardwareSpriteFramePool(capacity = 4)

        val firstSlot = pool.beginWrite()!!
        firstSlot.commands[0] = 10f
        assertEquals(true, pool.publish(firstSlot, 1))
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

    @Test fun stoppingARenderWorkerInvalidatesItsInFlightFrameBeforeTheNextGeneration() {
        val epoch = RenderWorkerEpoch()
        val previous = epoch.current()
        assertEquals(true, epoch.isCurrent(previous))

        epoch.invalidate()

        val resumed = epoch.current()
        assertEquals(false, epoch.isCurrent(previous))
        assertEquals(true, epoch.isCurrent(resumed))
    }

    @Test fun nativeDrumMatchesTheD3FaceAndOuterRimSplit() {
        assertEquals(0, nativeTouchKind(900f, 1030f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(1, nativeTouchKind(1020f, 1030f, 960f, 1030f, 434.5f, 0.95f))
        assertEquals(3, nativeTouchKind(1378f, 1030f, 960f, 1030f, 434.5f, 0.95f))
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

    @Test fun highRefreshModesPreserveAuthoredPixelsWithoutDroppingNoteCadence() {
        for (rate in listOf(60f, 90f, 120f, 144f)) {
            assertEquals(1920 to 1080, renderResolutionForRefreshRate(1920, 1080, rate))
            assertEquals(1280 to 720, renderResolutionForRefreshRate(1280, 720, rate))
        }
        assertEquals(1920 to 1080, resultRenderResolution(1920, 1080))
        assertEquals(1 to 1, resultRenderResolution(0, 0))
        assertEquals(1920 to 1080, renderResolutionForRefreshRate(1920, 1080, Float.NaN))
        assertEquals(1920 to 1080, renderResolutionForRefreshRate(1920, 1080, 0f))
    }

    @Test fun selectAndDifficultyRastersKeepAuthoredSkinResolution() {
        assertEquals(1920 to 1080, menuRenderResolution(1920, 1080))
        assertEquals(1280 to 720, menuRenderResolution(1280, 720))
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
}
