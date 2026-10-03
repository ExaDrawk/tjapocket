package com.drawk.tjapocket.native

import android.content.Context
import java.io.File
import java.security.MessageDigest

internal data class BuiltinSkin(val id: String, val label: String, val assets: String, val directory: String)

internal val builtinSkins = listOf(
    BuiltinSkin("simple-style", "SimpleStyle", "open-taiko", "skin"),
    BuiltinSkin("jpn-nijiiro", "Nijiiro Style", "skins/jpn-nijiiro", "skins/jpn-nijiiro"),
)

internal fun validStoredSkinId(id: String?): String =
    builtinSkins.firstOrNull { it.id == id }?.id ?: "simple-style"

internal fun installedSkinForPath(filesDir: File, path: String): BuiltinSkin? {
    val requested = File(path).canonicalFile
    return builtinSkins.firstOrNull { File(filesDir, it.directory).canonicalFile == requested }
}

internal data class ManagedSkinAsset(val path: String, val size: Long, val sha256: String)

internal fun skinAssetDigest(bytes: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

private fun skinAssetDigest(file: File): String {
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().buffered().use { stream ->
        val buffer = ByteArray(65536)
        while (true) {
            val count = stream.read(buffer)
            if (count < 0) break
            digest.update(buffer, 0, count)
        }
    }
    return digest.digest().joinToString("") { "%02x".format(it) }
}

internal fun parseSkinManifest(text: String): List<ManagedSkinAsset> {
    val assets = text.lineSequence().filter { it.isNotBlank() }.map { line ->
        val parts = line.split('\t', limit = 3)
        require(parts.size == 3 && parts[0].matches(Regex("[0-9a-f]{64}"))) { "Invalid skin manifest" }
        val path = parts[2]
        require(path.isNotEmpty() && !path.contains('\\') && !path.startsWith('/') &&
            !path.contains(':') && path.split('/').none { it.isEmpty() || it == "." || it == ".." } &&
            path.none { it.code < 32 } && !path.startsWith(".tja-pocket-")) { "Invalid skin asset path" }
        val size = parts[1].toLong()
        require(size >= 0) { "Invalid skin asset size" }
        ManagedSkinAsset(path, size, parts[0])
    }.toList()
    require(assets.isNotEmpty() && assets.map { it.path }.distinct().size == assets.size) { "Invalid skin manifest entries" }
    return assets
}

/** Transactional managed-asset update; custom overlays and other unmanaged files survive. */
internal fun installManagedSkinAssets(out: File, manifest: ByteArray, copyAssets: (File) -> Unit) {
    val assets = parseSkinManifest(manifest.toString(Charsets.UTF_8))
    val stamp = skinAssetDigest(manifest)
    val markerName = ".tja-pocket-assets.sha256"
    val manifestName = ".tja-pocket-assets.manifest"
    val backup = File(out.parentFile, "${out.name}_previous")
    if (!out.exists() && backup.isDirectory) check(backup.renameTo(out)) { "Cannot recover installed skin" }
    val criticalImages = setOf("Graphics/5_Game/Notes.png", "Graphics/6_Result/CrownEffect.png", "Graphics/6_Result/Soul_Text.png",
        "Original/Graphics/6_Result/CrownEffect.png", "Original/Graphics/6_Result/Soul_Text.png")
    val critical = assets.filter { it.path.endsWith(".ini", ignoreCase = true) || it.path in criticalImages }
    if (File(out, markerName).takeIf { it.isFile }?.readText() == stamp && critical.all {
            val file = File(out, it.path)
            file.isFile && file.length() == it.size && skinAssetDigest(file) == it.sha256
        }) {
        if (backup.exists()) check(backup.deleteRecursively()) { "Cannot retire old skin" }
        return
    }
    val temporary = File(out.parentFile, "${out.name}_extracting")
    if (temporary.exists()) check(temporary.deleteRecursively()) { "Cannot retire interrupted skin extraction" }
    val oldManaged = File(out, manifestName).takeIf { it.isFile }?.let {
        parseSkinManifest(it.readText()).map { asset -> asset.path }.toSet()
    }.orEmpty()
    val managed = assets.map { it.path }.toSet() + oldManaged
    try {
        copyAssets(temporary)
        // Never replace a custom mobile overlay or unrelated user-local file.
        if (out.isDirectory) out.walkTopDown().filter { it.isFile }.forEach { file ->
            val relative = file.relativeTo(out).invariantSeparatorsPath
            if (relative !in managed && relative != markerName && relative != manifestName) {
                val destination = File(temporary, relative)
                checkNotNull(destination.parentFile).mkdirs()
                file.copyTo(destination, overwrite = true)
            }
        }
        assets.forEach {
            val file = File(temporary, it.path)
            check(file.isFile && file.length() == it.size && skinAssetDigest(file) == it.sha256) {
                "Incomplete skin asset: ${it.path}"
            }
        }
        File(temporary, manifestName).writeBytes(manifest)
        File(temporary, markerName).writeText(stamp)
        if (backup.exists()) check(backup.deleteRecursively()) { "Cannot retire old skin backup" }
        if (out.exists()) check(out.renameTo(backup)) { "Cannot preserve installed skin" }
        if (!temporary.renameTo(out)) {
            if (backup.exists()) check(backup.renameTo(out)) { "Cannot recover installed skin" }
            error("Cannot install skin")
        }
        if (backup.exists()) check(backup.deleteRecursively()) { "Cannot retire old skin" }
    } catch (error: Exception) {
        if (!out.exists() && backup.exists()) backup.renameTo(out)
        if (temporary.exists()) temporary.deleteRecursively()
        throw error
    }
}

/** Extracts the bundled OpenTaiko skin once for both native scenes. */
internal object NativeSkin {
    private const val SKIN_VERSION = "select-1080p-v34-four-screen-full-asset-set"
    private const val PREVIOUS_TOUCH_DRUM_DEFAULT_RATIO = "0.97235"
    private const val CURRENT_TOUCH_DRUM_DEFAULT_RATIO = "0.95"

    fun selectedId(context: Context): String = validStoredSkinId(
        context.getSharedPreferences("skin-selection", Context.MODE_PRIVATE).getString("selected", null),
    )

    fun select(context: Context, id: String) {
        require(builtinSkins.any { it.id == id }) { "Unknown skin" }
        context.getSharedPreferences("skin-selection", Context.MODE_PRIVATE).edit().putString("selected", id).apply()
    }

    @Synchronized
    fun ensure(context: Context, id: String = selectedId(context)): String {
        val skin = builtinSkins.firstOrNull { it.id == id } ?: error("Unknown skin")
        if (skin.id == "simple-style") ensureSimpleStyle(context)
        val out = File(context.filesDir, skin.directory)
        val manifest = context.assets.open("skin-manifests/${skin.id}.sha256").use { it.readBytes() }
        installManagedSkinAssets(out, manifest) { copyAssets(context, skin.assets, it) }
        migrateTouchDrumPresentationOnce(out)
        return out.absolutePath
    }

    private fun migrateTouchDrumPresentationOnce(out: File) {
        val marker = File(out, ".tja-pocket-touch-drum-ui")
        if (marker.isFile && marker.readText() == "2") return
        val overlay = File(out, "TjaPocketConfig.ini")
        val migrated = migrateTouchDrumPresentation(overlay.takeIf { it.isFile }?.readText())
        if (migrated != null && overlay.readText() != migrated) overlay.writeText(migrated)
        marker.writeText("2")
    }

    fun resolve(context: Context, requested: String?): String =
        if (requested == null) ensure(context) else {
            val skin = installedSkinForPath(context.filesDir, requested) ?: error("Unknown installed skin path")
            ensure(context, skin.id)
        }

    private fun ensureSimpleStyle(context: Context): String {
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

internal fun migrateTouchDrumPresentation(overlay: String?): String? {
    if (overlay == null) return null
    return overlay.replace(
        Regex("(?m)^touch_drum_opacity=1(?:\\.0)?(?=\\r?$)"),
        "touch_drum_opacity=0.22",
    )
}
