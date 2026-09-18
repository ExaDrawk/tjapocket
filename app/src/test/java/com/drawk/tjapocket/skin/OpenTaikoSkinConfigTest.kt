package com.drawk.tjapocket.skin

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class OpenTaikoSkinConfigTest {
    @Test
    fun loadsIncludesCoordinatesAndUtf8BomWithoutTreatingHashAsComment() {
        val root = Files.createTempDirectory("tjapocket-skin-").toFile()
        try {
            File(root, "OtherConfig.ini").writeText("Name=テストスキン\n")
            File(root, "GameConfig.ini").writeText(
                "Game_Notes_Size=195,195\nGame_ScrollField_X=523,523\nGame_ScrollField_Y=288,552\nGame_Gauge_Rect=0,0,1050,66\n"
            )
            File(root, "SkinConfig.ini").writeBytes(
                "\uFEFF#include OtherConfig.ini\nResolution=1920,1080\nColor=#FFFFFF; comment\n#include GameConfig.ini\n".toByteArray(Charsets.UTF_8)
            )

            val config = OpenTaikoSkinConfig.load(File(root, "SkinConfig.ini")).getOrThrow()
            assertEquals("テストスキン", config.name)
            assertEquals(SkinPoint(1920f, 1080f), config.resolution)
            assertEquals(SkinPoint(523f, 523f), config.point("Game_ScrollField_X"))
            assertEquals(SkinPoint(288f, 552f), config.point("Game_ScrollField_Y"))
            assertEquals(SkinRect(0f, 0f, 1050f, 66f), config.rectangle("Game_Gauge_Rect"))
            assertEquals(SkinRect(0f, 0f, 1050f, 66f), config.rectangleXYWH("Game_Gauge_Rect"))
            assertEquals("#FFFFFF", config.value("Color"))
            assertTrue(config.includedFiles.size == 3)
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun readsTjaPocketDrumOverrideKeys() {
        val root = Files.createTempDirectory("tjapocket-drum-").toFile()
        try {
            File(root, "GameConfig.ini").writeText(
                "TjaPocket_Drum_X=800\nTjaPocket_Drum_Y=700\nTjaPocket_Drum_BodyR=300\nTjaPocket_Drum_FaceR=220\n" +
                    "TjaPocket_Drum_FlashMs=90\nTjaPocket_Drum_Image=5_Game/6_Taiko/MyDrum.png\n" +
                    "TjaPocket_SE_Don=Sounds/Taiko/mydon.wav\n"
            )
            File(root, "SkinConfig.ini").writeText("Resolution=1920,1080\n#include GameConfig.ini\n")

            val config = OpenTaikoSkinConfig.load(File(root, "SkinConfig.ini")).getOrThrow()
            val drum = com.drawk.tjapocket.ui.DrumLayout.fromSkin(config)
            assertEquals(800f, drum.cx)
            assertEquals(700f, drum.cy)
            assertEquals(300f, drum.bodyR)
            assertEquals(220f, drum.faceR)
            assertEquals(90, drum.flashMs)
            assertEquals("5_Game/6_Taiko/MyDrum.png", drum.image)
            assertEquals(null, drum.faceImage)
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun missingDrumKeysFallBackToDefaults() {
        val root = Files.createTempDirectory("tjapocket-drumdef-").toFile()
        try {
            File(root, "SkinConfig.ini").writeText("Resolution=1920,1080\n")
            val config = OpenTaikoSkinConfig.load(File(root, "SkinConfig.ini")).getOrThrow()
            val drum = com.drawk.tjapocket.ui.DrumLayout.fromSkin(config)
            assertEquals(com.drawk.tjapocket.ui.DrumLayout.DEFAULT, drum)
        } finally {
            root.deleteRecursively()
        }
    }
}
