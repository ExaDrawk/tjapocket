package com.drawk.tjapocket.native

import android.content.Context
import java.io.File

internal data class ContentChoice(val id: String, val directory: File, val label: String = id)

/** User content follows the same root layout as the OpenTaiko executable. */
internal object NativeContent {
    fun root(context: Context): File = usableChartRoot(context.getExternalFilesDir(null), context.filesDir)

    @Synchronized
    fun ensure(context: Context): File = root(context).also { root ->
        listOf("System", "Songs", "Global/Characters", "Global/PuchiChara", "Global/HitSounds", "Global/Fonts").forEach {
            val directory = File(root, it)
            check(directory.isDirectory || directory.mkdirs()) { "Cannot create content directory: $it" }
        }
        val sampleInstalled = File(root, ".tjapocket-sample-installed")
        if (!sampleInstalled.exists()) {
            val sample = File(root, "Songs/Sample Score.tja")
            if (!sample.exists()) {
                val temporary = File.createTempFile(".sample-score-", ".tmp", sample.parentFile)
                try {
                    context.assets.open("songs/Sample Score.tja").use { input ->
                        temporary.outputStream().use { output -> input.copyTo(output) }
                    }
                    check(temporary.renameTo(sample)) { "Cannot install sample chart" }
                } finally {
                    temporary.delete()
                }
            }
            sampleInstalled.writeText("1\n")
        }
        for (kind in listOf("Characters", "PuchiChara")) {
            val none = File(root, "Global/$kind/00 - None")
            check(none.isDirectory || none.mkdirs())
            val metadata = File(none, "Metadata.json")
            if (!metadata.exists()) metadata.writeText("{\"Name\":\"None\"}\n")
        }
        val imports = File(root, "imports")
        val migrated = File(root, "Songs/imports")
        if (imports.isDirectory && !migrated.exists()) {
            check(imports.renameTo(migrated)) { "Cannot move imported songs into Songs" }
        }
        if (!File(root, ".tjapocket-content.ini").isFile) {
            writeSelection(root, emptyMap())
        }
        NativeFolderSources.updatePolicies(root)
    }

    fun choices(root: File, kind: String, skin: File? = null): List<ContentChoice> {
        require(kind in listOf("Characters", "PuchiChara", "HitSounds"))
        if(kind=="HitSounds") {
            val entries=org.json.JSONArray(NativeBridge.nativeHitSoundChoices(root.path))
            return (0 until entries.length()).map { index -> entries.getJSONObject(index).let {
                ContentChoice(it.getString("id"),File(it.getString("directory")),it.getString("label"))
            } }
        }
        val parent = File(root, "Global/$kind").canonicalFile
        val global = NativeFolderSources.children(parent).filter {
            it.isDirectory && it.canonicalFile.parentFile == parent &&
                it.name.none { c -> c == '\n' || c == '\r' || c == '=' } &&
                (File(it, when (kind) { "Characters" -> "CharaConfig.txt"; "HitSounds" -> "HitSounds.json"; else -> "PuchiConfig.txt" }).isFile ||
                    File(it, "Metadata.json").isFile)
        }.sortedBy { it.name }.map { ContentChoice(it.name, it.canonicalFile, NativeFolderSources.displayName(it)) }
        return skinChoices(root, kind) + global
    }

    fun skinChoices(root: File, kind: String, onlySkin: File? = null): List<ContentChoice> {
        if (kind !in listOf("Characters", "PuchiChara")) return emptyList()
        val skins = discoverSystemSkins(root).map { it.directory }.filter {
            it.isDirectory && it.name.none { c -> c.code < 32 || c == '=' || c == '\\' || c == ':' } &&
                (onlySkin == null || it == onlySkin.canonicalFile)
        }.sortedBy { it.name }
        return skins.flatMap { skin ->
            val owner = skinDisplayLabel(skin)
            val legacy = File(skin, "Graphics/5_Game/1_Chara")
            val assets = if (kind == "Characters") {
                val current = File(skin, "Graphics/11_Characters").listFiles().orEmpty().filter {
                    it.isDirectory && it.name.isNotEmpty() && it.name.all { c -> c in '0'..'9' } &&
                        !(it.name == "0" && legacy.isDirectory && File(skin, "TjaPocketCompatibility.ini").isFile)
                }.sortedBy { it.name }
                (listOf(legacy) + current).filter { File(it, "Normal/0.png").isFile || File(it, "CharaConfig.txt").isFile }
            } else {
                File(skin, "Graphics/5_Game/18_PuchiChara").listFiles().orEmpty().filter {
                    it.isFile && it.extension.equals("png", true) && it.nameWithoutExtension.all { c -> c in '0'..'9' }
                }.sortedBy { it.name } + File(skin, "Global/PuchiChara").listFiles().orEmpty().filter { File(it, "Chara.png").isFile }
            }
            assets.filter { it.canonicalFile.startsWith(skin.canonicalFile) }.map { asset ->
                val relative = asset.relativeTo(root).invariantSeparatorsPath
                val index = (asset.nameWithoutExtension.toIntOrNull() ?: 0) + 1
                val title = if (kind == "Characters") {
                    if (asset == legacy) "標準キャラクター" else "キャラクター $index"
                } else "プチキャラ $index"
                ContentChoice("@content/$relative", asset.canonicalFile, "$owner / $title")
            }
        }
    }

    fun activateSkin(root: File, skin: File) {
        val defaults = listOf("Characters", "PuchiChara").mapNotNull { kind ->
            skinChoices(root, kind, skin).firstOrNull()?.let { kind to it.id }
        }.toMap()
        writeSelection(root, readSelection(root) + defaults)
    }

    fun initializeSkinDefaults(root: File, skin: File) {
        val saved = readSelection(root)
        val defaults = listOf("Characters", "PuchiChara").filter { it !in saved }.mapNotNull { kind ->
            kind to "00 - None"
        }.toMap()
        if (defaults.isNotEmpty()) writeSelection(root, saved + defaults)
    }

    private fun readSelection(root: File): Map<String, String> =
        File(root, ".tjapocket-content.ini").takeIf { it.isFile }?.readLines()?.mapNotNull {
            val parts = it.split('=', limit = 2)
            if (parts.size == 2) parts[0] to parts[1] else null
        }?.toMap().orEmpty()

    fun selected(root: File, kind: String, skin: File? = null): String? {
        val choices = choices(root, kind, skin)
        val stored = readSelection(root)[kind]
        val saved = if (stored?.startsWith("@skin/") == true && skin != null) {
            "@content/" + File(skin, stored.removePrefix("@skin/")).relativeTo(root).invariantSeparatorsPath
        } else stored
        return choices.firstOrNull { it.id == saved }?.id
            ?: choices.firstOrNull {
                !it.id.startsWith("@content/") && File(it.directory, when (kind) { "Characters" -> "Normal/0.png"; "HitSounds" -> "dong.wav"; else -> "Chara.png" }).isFile
            }?.id ?: choices.firstOrNull { !it.id.startsWith("@content/") }?.id ?: choices.firstOrNull()?.id
    }

    private fun writeSelection(root: File, values: Map<String, String>) {
        val file = File(root, ".tjapocket-content.ini")
        val temporary = File(root, ".tjapocket-content.ini.tmp")
        val next = values + ("Revision" to ((values["Revision"]?.toLongOrNull() ?: 0L) + 1L).toString())
        temporary.writeText(next.toSortedMap().entries.joinToString("\n", postfix = "\n") { "${it.key}=${it.value}" })
        if (!temporary.renameTo(file)) {
            val backup = File(root, ".tjapocket-content.ini.previous")
            check(!backup.exists() && file.renameTo(backup)) { "Cannot preserve character selection" }
            if (!temporary.renameTo(file)) {
                check(backup.renameTo(file)) { "Cannot restore character selection" }
                error("Cannot save character selection")
            }
            check(backup.delete()) { "Cannot retire previous character selection" }
        }
    }

    fun select(root: File, kind: String, id: String, skin: File? = null) {
        require(choices(root, kind, skin).any { it.id == id }) { "Unknown character" }
        if (readSelection(root)[kind] == id) return
        writeSelection(root, readSelection(root) + (kind to id))
    }

    fun reload(root: File) {
        val values = readSelection(root)
        writeSelection(root, values + ("VisualRevision" to ((values["VisualRevision"]?.toLongOrNull() ?: 0L) + 1L).toString()))
    }

    fun reconcileSelections(root: File) {
        val saved = readSelection(root)
        val next = saved.toMutableMap()
        for (kind in listOf("Characters", "PuchiChara", "HitSounds")) {
            if (saved[kind] != null && choices(root, kind).none { it.id == saved[kind] }) {
                selected(root, kind)?.let { next[kind] = it } ?: next.remove(kind)
            }
        }
        if (!saved["Font"].isNullOrEmpty() && fontChoices(root).none { it.id == saved["Font"] }) next.remove("Font")
        if (next != saved) writeSelection(root, next)
    }

    fun selectionKey(context: Context): String {
        val root = root(context)
        val values = readSelection(root)
        return listOf("Characters", "PuchiChara").joinToString("\n") {
            values[it] ?: selected(root, it).orEmpty()
        } + "\n" + values["Font"].orEmpty() + "\n" + values["VisualRevision"].orEmpty()
    }

    fun fontChoices(root: File): List<ContentChoice> {
        val canonical = root.canonicalFile
        val sources = listOf(File(root, "Global/Fonts") to "追加フォント",
            File(root, "System/_defaults/Fonts") to "標準") +
            NativeFolderSources.children(File(root, "System")).filter { it.isDirectory && it.name != "_defaults" }
                .flatMap { skin -> listOf(File(skin, "Fonts"), File(skin, "fonts")).map { it to skinDisplayLabel(skin) } }
        val local = sources.flatMap { (directory, source) ->
            if (!directory.isDirectory) emptyList() else directory.walkTopDown().maxDepth(3)
                .filter { it.isFile && it.canRead() && it.extension.lowercase() in setOf("ttf", "otf", "ttc") &&
                    (directory != File(root, "Global/Fonts") || NativeFolderSources.enabled(directory, it.relativeTo(directory).path.substringBefore(File.separator))) }
                .mapNotNull { file ->
                    val resolved = file.canonicalFile
                    if (!resolved.path.startsWith(canonical.path + File.separator) || resolved.path.any { it == '\n' || it == '\r' }) null
                    else ContentChoice(resolved.relativeTo(canonical).invariantSeparatorsPath, resolved,
                        "$source / ${NativeFolderSources.displayName(file).substringBeforeLast('.')}")
                }.toList()
        }
        val deviceFiles = if (android.os.Build.VERSION.SDK_INT >= 29) {
            android.graphics.fonts.SystemFonts.getAvailableFonts().mapNotNull { it.file }
        } else {
            listOf("/system/fonts", "/product/fonts", "/system_ext/fonts", "/data/fonts/files")
                .flatMap { File(it).walkTopDown().maxDepth(4).filter(File::isFile).toList() }
        }
        val device = deviceFiles.mapNotNull { file ->
            val resolved = file.canonicalFile
            if (!resolved.isFile || !resolved.canRead() || resolved.extension.lowercase() !in setOf("ttf", "otf", "ttc") ||
                resolved.path.any { it.code < 32 } ||
                listOf("/system", "/product", "/system_ext", "/apex", "/data/fonts").none {
                    resolved.path.startsWith("$it/")
                }) null
            else ContentChoice("@system${resolved.path}", resolved, "端末 / ${resolved.nameWithoutExtension}")
        }
        return (local + device).distinctBy { it.id.lowercase(java.util.Locale.ROOT) }.sortedBy { it.label }
    }

    fun selectedFont(root: File): String = readSelection(root)["Font"].orEmpty()

    fun selectFont(root: File, id: String) {
        val choice = fontChoices(root).firstOrNull { it.id == id } ?: error("Unknown font")
        android.graphics.Typeface.createFromFile(choice.directory)
        if (selectedFont(root) == id) return
        writeSelection(root, readSelection(root) + ("Font" to id))
        if (com.drawk.tjapocket.BuildConfig.DEBUG) android.util.Log.i("TjaFont", "selected=$id")
    }
}
