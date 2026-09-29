package com.drawk.tjapocket.native

import android.content.Context
import java.io.File

/** Extracts the bundled OpenTaiko skin once for both native scenes. */
internal object NativeSkin {
    private const val SKIN_VERSION = "select-1080p-v31-songloading-title-r96"
    private const val PREVIOUS_TOUCH_DRUM_DEFAULT_RATIO = "0.97235"
    private const val CURRENT_TOUCH_DRUM_DEFAULT_RATIO = "0.95"

    fun ensure(context: Context): String {
        val out = File(context.filesDir, "skin")
        val version = File(out, ".tja-pocket-skin-version")
        val marker = File(out, "Graphics/5_Game/Notes.png")
        val medium = File(out, "Fonts/MPLUSRounded1c-Medium.ttf")
        val regular = File(out, "Fonts/MPLUSRounded1c-Regular.ttf")
        val notoMedium = File(out, "Fonts/NotoSansJP-Medium.ttf")
        val notoRegular = File(out, "Fonts/NotoSansJP-Regular.ttf")
        val notoLicense = File(out, "Fonts/Licenses/NotoSansJP.txt")
        val mplusLicense = File(out, "Fonts/Licenses/MPlusRounded1c.txt")
        val overlay = File(out, "TjaPocketConfig.ini")
        val gameplayBackgrounds = listOf(
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/1P_Up_1st.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/1P_Up_2nd.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/1P_Up_3rd.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/Script.lua"),
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/Clear_Up_1st.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/Clear_Up_2nd.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Up/0/Clear_Up_3rd.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Down/0/Down.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Down/0/Down_Scroll.png"),
            File(out, "Graphics/5_Game/5_Background/Normal/Down/0/Script.lua"),
            File(out, "Graphics/5_Game/5_Background/Normal/Down/0/Down_Clear.png"),
            File(out, "Graphics/5_Game/6_Taiko/1P_Frame.png"),
            File(out, "Graphics/5_Game/7_Gauge/Clear.png"),
            File(out, "Graphics/5_Game/7_Gauge/Soul.png"),
            File(out, "Graphics/5_Game/13_GENRE/Template.png"),
            File(out, "Graphics/3_SongSelect/Bar_Genre_Overlay.png"),
            File(out, "Modules/NamePlate/Textures/Base.png"),
            File(out, "Modules/NamePlate/Textures/1P.png"),
            File(out, "Modules/NamePlate/Textures/Title/0/0.png"),
            File(out, "Modules/NamePlate/Textures/Dan_Base.png"),
            File(out, "Modules/NamePlate/Textures/Dan_Clear.png")
        )
        val selectAssets = listOf(
            File(out, "Graphics/3_SongSelect/Genre_Background/GenreBackground_4.png"),
            File(out, "Graphics/3_SongSelect/Frame_Score.png"),
            File(out, "Graphics/3_SongSelect/Table/0.png")
        )
        val gameplayParityAssets = listOf(
            File(out, "Graphics/5_Game/4_CourseSymbol/Normal.png"),
            File(out, "Graphics/5_Game/4_CourseSymbol/Easy_Back.png"),
            File(out, "Graphics/5_Game/4_CourseSymbol/Normal_Back.png"),
            File(out, "Graphics/5_Game/4_CourseSymbol/Hard_Back.png"),
            File(out, "Graphics/5_Game/4_CourseSymbol/Oni_Back.png"),
            File(out, "Graphics/5_Game/4_CourseSymbol/Edit_Back.png"),
            File(out, "Graphics/5_Game/6_Taiko/Score_1P.png"),
            File(out, "Graphics/5_Game/6_Taiko/Combo_Effect.png"),
            File(out, "Graphics/5_Game/6_Taiko/Combo_Guide2.png"),
            File(out, "Graphics/5_Game/ChipEffect.png"),
            File(out, "Graphics/5_Game/7_Gauge/1P_Explosion.png"),
            File(out, "Graphics/6_Result/Number.png"),
            File(out, "Graphics/5_Game/21_ModIcons/Auto.png")
        )
        val resultAssets = listOf(
            File(out, "Graphics/6_Result/Script.lua"),
            File(out, "Graphics/6_Result/Background_0.png"),
            File(out, "Graphics/6_Result/Background_1.png"),
            File(out, "Graphics/6_Result/Background_2.png"),
            File(out, "Graphics/6_Result/Background_3.png"),
            File(out, "Graphics/6_Result/Background_4.png"),
            File(out, "Graphics/6_Result/Background_5.png"),
            File(out, "Graphics/6_Result/Background_Mountain_0.png"),
            File(out, "Graphics/6_Result/Background_Mountain_1.png"),
            File(out, "Graphics/6_Result/Background_Mountain_2.png"),
            File(out, "Graphics/6_Result/Background_Mountain_3.png"),
            File(out, "Graphics/6_Result/Cloud.png"),
            File(out, "Graphics/6_Result/Work/0.png"),
            File(out, "Graphics/6_Result/Work/1.png"),
            File(out, "Graphics/6_Result/Work/2.png"),
            File(out, "Graphics/6_Result/Shine.png"),
            File(out, "Graphics/6_Result/CrownEffect.png"),
            File(out, "Graphics/6_Result/ScoreRankEffect.png"),
            File(out, "Graphics/6_Result/Rainbow/0.png")
        )
        if (version.isFile && version.readText() == SKIN_VERSION &&
            marker.isFile && marker.length() > 0 && medium.isFile && regular.isFile &&
            notoMedium.isFile && notoRegular.isFile && notoLicense.isFile && mplusLicense.isFile && overlay.isFile &&
            selectAssets.all { it.isFile && it.length() > 0 } &&
            gameplayBackgrounds.all { it.isFile && it.length() > 0 } &&
            gameplayParityAssets.all { it.isFile && it.length() > 0 } &&
            resultAssets.all { it.isFile && it.length() > 0 }
        ) {
            return out.absolutePath
        }

        val oldTouchOverlay = File(out, "TjaPocketConfig.ini")
            .takeIf { it.isFile }
            ?.readText()
        val migratedTouchOverlay = migrateTouchDrumRatio(
            oldTouchOverlay,
            PREVIOUS_TOUCH_DRUM_DEFAULT_RATIO,
            CURRENT_TOUCH_DRUM_DEFAULT_RATIO,
        )

        out.deleteRecursively()
        val tmp = File(context.filesDir, "skin_tmp")
        tmp.deleteRecursively()
        copyAssets(context, "open-taiko", tmp)
        if (!tmp.renameTo(out)) {
            if (tmp.isDirectory) tmp.copyRecursively(out, overwrite = true)
            tmp.deleteRecursively()
        }
        migratedTouchOverlay?.let { File(out, "TjaPocketConfig.ini").writeText(it) }
        copyAssets(context, "fonts/MPLUSRounded1c-Medium.ttf", File(out, "Fonts/MPLUSRounded1c-Medium.ttf"))
        copyAssets(context, "fonts/MPLUSRounded1c-Regular.ttf", File(out, "Fonts/MPLUSRounded1c-Regular.ttf"))
        copyAssets(context, "fonts/ja/NotoSansJP-Medium.ttf", notoMedium)
        copyAssets(context, "fonts/ja/NotoSansJP-Regular.ttf", notoRegular)
        copyAssets(context, "fonts/ja/LICENSE.txt", notoLicense)
        copyAssets(context, "fonts/MPlusRounded1c.txt", mplusLicense)
        version.writeText(SKIN_VERSION)
        return out.absolutePath
    }

    private fun copyAssets(context: Context, assetPath: String, target: File) {
        val children = context.assets.list(assetPath) ?: return
        if (children.isEmpty()) {
            target.parentFile?.mkdirs()
            context.assets.open(assetPath).use { input ->
                target.outputStream().use { output -> input.copyTo(output) }
            }
            return
        }
        target.mkdirs()
        for (child in children) copyAssets(context, "$assetPath/$child", File(target, child))
    }
}

internal fun migrateTouchDrumRatio(overlay: String?, previousDefault: String, currentDefault: String): String? {
    if (overlay == null) return null
    return overlay.replace(
        "touch_drum_inner_ratio=$previousDefault",
        "touch_drum_inner_ratio=$currentDefault",
    )
}
