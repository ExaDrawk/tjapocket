package com.drawk.tjapocket

import com.drawk.tjapocket.native.*
import org.junit.Test
import org.junit.Assert.*
import java.io.File
import java.nio.file.Files

class ResourceFilesTest {
    @Test fun managedLegacySkinDoesNotReappearAfterRenameOrDelete(){
        val root=Files.createTempDirectory("skin-migration").toFile()
        try {
            val old=File(root,"old/MySkin").apply {mkdirs()}
            val content=File(root,"content").apply {mkdir()}
            val skin=SkinPackage("legacy","Legacy",old,SkinCatalogEntry("legacy","Legacy","legacy","legacy",false),false,false)
            assertTrue(includeLegacySkin(content,skin))
            val managed=File(content,"System/MySkin").apply {mkdirs()};File(managed,"SkinConfig.ini").writeText("Name=Example")
            assertTrue(includeLegacySkin(content,skin))
            val renamed=File(managed.parentFile,"Renamed");assertTrue(managed.renameTo(renamed))
            assertFalse(includeLegacySkin(content,skin))
            assertTrue(renamed.renameTo(managed));assertTrue(includeLegacySkin(content,skin))
            managed.deleteRecursively();assertFalse(includeLegacySkin(content,skin))
        }finally{root.deleteRecursively()}
    }
    @Test fun directResourceTreesAreDistinguishedFromCollections(){
        val root=Files.createTempDirectory("resource-layout").toFile()
        try {
            assertFalse(NativeFolderSources.directTree("System",root))
            File(root,"SkinConfig.ini").writeText("Name=Example")
            assertTrue(NativeFolderSources.directTree("System",root))
            assertFalse(NativeFolderSources.directTree("Fonts",root))
            assertFalse(NativeFolderSources.directTree("Characters",root))
            File(root,"Normal").mkdir();File(root,"Normal/0.png").writeBytes(byteArrayOf(1))
            assertTrue(NativeFolderSources.directTree("Characters",root))
            File(root,"dong.wav").writeBytes(byteArrayOf(2));assertTrue(NativeFolderSources.directTree("HitSounds",root))
        }finally{root.deleteRecursively()}
    }
}
