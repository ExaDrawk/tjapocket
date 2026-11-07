package com.drawk.tjapocket

import com.drawk.tjapocket.native.SongFiles
import com.drawk.tjapocket.native.supportedUiLanguage
import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.nio.file.Files

class SongFilesTest {
    @Test fun unicodeBomChartsKeepJapaneseTitlesAndWaveNames()=withLibrary {root->
        val text="TITLE:日本語の曲名\nWAVE:音源.ogg\n"
        File(root,"音源.ogg").writeBytes(byteArrayOf(1))
        for(encoding in listOf("UTF-8","MS932","UTF-16LE","UTF-16BE")) {
            val bom=when(encoding){"UTF-16LE"->byteArrayOf(-1,-2);"UTF-16BE"->byteArrayOf(-2,-1);else->byteArrayOf()}
            val chart=File(root,"$encoding.tja").apply {writeBytes(bom+text.toByteArray(charset(encoding)))}
            val song=SongFiles.song(root,chart)
            assertEquals(encoding,"日本語の曲名",song.title)
            assertTrue(encoding,song.missing.isEmpty())
        }
    }
    @Test fun alternateChartUsesExactSharedAudioWithinPackage()=withLibrary {root->
        val audio=File(root,"日本語音源.ogg").apply {writeBytes(byteArrayOf(3,4))}
        val variant=File(root,"別形式").apply {mkdir()}
        val chart=File(variant,"song.tja").apply {writeText("TITLE:別形式\nWAVE:日本語音源.ogg\n")}
        val song=SongFiles.song(root,chart)
        assertEquals(audio.canonicalFile,song.references.values.single())
        val target=File(root,"copy");SongFiles.packageSong(root,song,target)
        assertTrue(SongFiles.song(target,File(target,"song.tja")).missing.isEmpty())
        assertTrue(SongFiles.song(variant,chart).missing.isNotEmpty())
        chart.writeText("WAVE:absent.ogg\n")
        assertEquals(listOf("absent.ogg"),SongFiles.song(root,chart).missing)
    }
    private fun withLibrary(test: (File)->Unit) {
        val root=Files.createTempDirectory("song-files-").toFile()
        try { test(root) } finally { root.deleteRecursively() }
    }
    @Test fun sharedAudioSurvivesDeletingOnlyOneChart()=withLibrary { root ->
        val audio=File(root,"shared.ogg").apply { writeBytes(byteArrayOf(1,2,3)) }
        val a=File(root,"a.tja").apply { writeText("TITLE:First\nWAVE:shared.ogg\n") }
        val b=File(root,"b.tja").apply { writeText("TITLE:Second\nWAVE:SHARED.OGG\n") }
        val selected=SongFiles.song(root,a)
        assertEquals(listOf(audio.canonicalFile),selected.references.values.toList())
        assertEquals(setOf(a.canonicalFile),SongFiles.removable(root,listOf(selected)))
        assertEquals(setOf(a.canonicalFile,b.canonicalFile,audio.canonicalFile),SongFiles.removable(root,SongFiles.songs(root)))
    }
    @Test fun portableCopyRewritesParentAssetWithoutEscapingPackage()=withLibrary { root ->
        File(root,"shared.ogg").writeBytes(byteArrayOf(7,8,9))
        val sub=File(root,"original").apply { mkdir() }
        val chart=File(sub,"song.tja").apply { writeText("TITLE:Test\nWAVE:../shared.ogg\n#START\n0,\n#END\n") }
        val packageDir=File(root,"copy")
        SongFiles.packageSong(root,SongFiles.song(root,chart),packageDir)
        val copy=SongFiles.song(packageDir,File(packageDir,"song.tja"))
        assertTrue(copy.missing.isEmpty());assertEquals("Test",copy.title)
        assertArrayEquals(byteArrayOf(7,8,9),copy.references.values.single().readBytes())
        assertTrue(copy.references.values.single().canonicalFile.toPath().startsWith(packageDir.canonicalFile.toPath()))
        assertTrue(chart.readText().contains("../shared.ogg"))
    }
    @Test fun traversalAndMissingAssetsCannotBecomeDestructivePlans()=withLibrary { root ->
        val chart=File(root,"bad.tja").apply { writeText("WAVE:../../outside.ogg") }
        assertThrows(IllegalArgumentException::class.java) { SongFiles.song(root,chart) }
        assertThrows(IllegalArgumentException::class.java) { SongFiles.child(root,root,"../outside") }
        chart.writeText("TITLE:Missing\nWAVE:missing.ogg")
        val song=SongFiles.song(root,chart)
        assertEquals(listOf("missing.ogg"),song.missing)
        assertThrows(IllegalArgumentException::class.java) { SongFiles.packageSong(root,song,File(root,"copy")) }
    }
    @Test fun shiftJisGenreEditKeepsUnrelatedBoxSettings()=withLibrary { root ->
        File(root,"genre.ini").writeBytes("[Genre]\nGenreName=ジャンル\nGenreColor=#123456\nFontColor=#ABCDEF".toByteArray(charset("MS932")))
        assertEquals("ジャンル",SongFiles.genre(root).name)
        File(root,"box.def").writeText("#TITLEJA:Old\n#BOXCHARA:5\n#BGTYPE:3\n")
        SongFiles.writeGenre(root,SongFiles.Genre("New","#112233","#AABBCC"))
        assertEquals("New",SongFiles.genre(root).name)
        val box=File(root,"box.def").readText()
        assertFalse(box.contains("#TITLEJA"));assertTrue(box.contains("#BOXCHARA:5"));assertTrue(box.contains("#FONTCOLOR:#AABBCC"))
        assertThrows(IllegalArgumentException::class.java) { SongFiles.writeGenre(root,SongFiles.Genre("Bad\nname")) }
    }
    @Test fun openTaikoBoxMetadataTakesPrecedenceOverGenreIni()=withLibrary {root->
        File(root,"genre.ini").writeText("GenreName=Old\nGenreColor=#111111")
        File(root,"box.def").writeText("#TITLE:English\n#TITLEJA:日本語\n#BGCOLOR:#123456\n#FONTCOLOR:#ABCDEF\n")
        assertEquals(SongFiles.Genre("日本語","#123456","#ABCDEF",""),SongFiles.genre(root))
    }
    @Test fun boxTitleAndClassificationAreWrittenIndependently()=withLibrary {root->
        SongFiles.writeGenre(root,SongFiles.Genre("Favorites BOX","#123456","#FFFFFF","Game Music"))
        assertTrue(File(root,"box.def").readText().contains("#TITLE:Favorites BOX\n#GENRE:Game Music\n"))
        assertEquals("Favorites BOX",SongFiles.genre(root).name)
        assertEquals("Game Music",SongFiles.genre(root).classification)
    }
    @Test fun plainFolderNameDoesNotCreateAGenre()=withLibrary {root->
        assertEquals("",SongFiles.genre(root).classification)
        assertEquals("",SongFiles.Genre("BOX title").classification)
    }
    @Test fun dependencyParsingCoversAudioImagesAndNextSong() {
        val info=SongFiles.chartInfo("TITLE:Example\nWAVE:a.ogg\nPREIMAGE:cover.png\nBGIMAGE:bg.png\n#NEXTSONG title,sub,genre,next.wav\n","fallback")
        assertEquals("Example",info.title)
        assertEquals(listOf("a.ogg","cover.png","bg.png","next.wav"),info.references)
    }
    @Test fun assetLookupMatchesCaseInNestedDirectories()=withLibrary {root->
        val sounds=File(root,"Sounds").apply {mkdir()};File(sounds,"Sample.ogg").writeBytes(byteArrayOf(1))
        val chart=File(root,"song.tja").apply {writeText("WAVE:sounds/SAMPLE.OGG")}
        assertTrue(SongFiles.song(root,chart).missing.isEmpty())
    }
    @Test fun duplicateFingerprintSurvivesPortableAssetRewriting()=withLibrary {root->
        File(root,"shared.ogg").writeBytes(byteArrayOf(7,11))
        val sub=File(root,"Source").apply {mkdir()};val chart=File(sub,"song.tja").apply {writeText("TITLE:Song\nWAVE:../shared.ogg\n")}
        val song=SongFiles.song(root,chart);val copy=File(root,"Copy")
        SongFiles.packageSong(root,song,copy)
        assertEquals(SongFiles.fingerprint(root,song),SongFiles.fingerprint(copy,SongFiles.song(copy,File(copy,"song.tja"))))
    }
    @Test fun systemLanguageUsesSupportedBaseLanguageAndPredictableFallback() {
        assertEquals("zh",supportedUiLanguage("zh-Hant-TW"));assertEquals("ko",supportedUiLanguage("ko_KR"))
        assertEquals("en",supportedUiLanguage("de-DE"));assertEquals("ja",supportedUiLanguage("ja-JP"))
    }
    @Test fun danMedleyAudioIsSharedAndRewrittenWithTheChart()=withLibrary { root ->
        val audio=File(root,"shared.ogg").apply { writeBytes(byteArrayOf(6,7,8)) }
        val ordinary=File(root,"ordinary.tja").apply { writeText("WAVE:shared.ogg\n") }
        val folder=File(root,"Dan").apply { mkdir() }
        val dan=File(folder,"medley.tja").apply { writeText("COURSE:Dan\n#START\n#NEXTSONG Song,Artist,,../shared.ogg,350,80,9,2,true\n1000,\n#END\n") }
        val selected=SongFiles.song(root,ordinary)
        assertFalse(audio.canonicalFile in SongFiles.removable(root,listOf(selected)))
        val target=File(root,"Copied")
        SongFiles.packageSong(root,SongFiles.song(root,dan),target)
        val copy=SongFiles.song(target,File(target,"medley.tja"))
        assertTrue(copy.missing.isEmpty())
        assertArrayEquals(audio.readBytes(),copy.references.values.single().readBytes())
    }
}
