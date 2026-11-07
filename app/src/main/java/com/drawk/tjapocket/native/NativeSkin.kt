package com.drawk.tjapocket.native

import android.content.Context
import java.io.File
import java.security.MessageDigest

/** Remove only our known 1080p overrides from the shipped 720p adapter.
 * Explicit custom values and the author's original INIs remain authoritative. */
internal fun migrateNijiiroTrainingCoordinates(text: String): String {
    val old = setOf("Game_Training_ProgressBar_XY=500,567", "Game_Training_MaxMeasureCount_XY=426,566",
        "Game_Training_CurrentMeasureCount_XY=381,555", "Game_Training_SpeedDisplay_XY=165,555")
    val lines = text.lineSequence().map { it.trim() }.toSet()
    if (!text.startsWith("; Legacy 1280x720 fallbacks adapted") ||
        "Resolution=1280,720" !in lines || "TjaPocket_SkinFormat=opentaiko-0.5" !in lines ||
        old.none { it in lines }) return text
    return text.lineSequence().filter { it.trim() !in old }.joinToString("\n")
}

private fun migrateInstalledTrainingCoordinates(directory: File) {
    val file = File(directory, "TjaPocketCompatibility.ini")
    if (!file.isFile) return
    val original = file.readText()
    val migrated = migrateNijiiroTrainingCoordinates(original)
    if (migrated != original) {
        val first = File(directory, ".tja-pocket-training-coordinates-before.ini")
        val backup = if (!first.exists()) first else File(directory, ".tja-pocket-training-coordinates-before-${java.util.UUID.randomUUID()}.ini")
        file.copyTo(backup)
        file.writeText(migrated)
    }
}

internal data class SkinCatalogEntry(
    val id: String,
    val label: String,
    val assetPath: String,
    val installDirectory: String,
    val isDefault: Boolean,
)

internal data class SkinPackage(
    val id: String,
    val label: String,
    val assets: File,
    val catalog: SkinCatalogEntry,
    val isDefault: Boolean,
    val bundled: Boolean = true,
)

internal data class InstalledSkin(val id: String, val label: String, val directory: File)

internal fun parseSkinCatalog(text: String): List<SkinCatalogEntry> {
    fun relativePath(path: String) = path.isNotBlank() && !path.startsWith('/') && !path.contains('\\') && !path.contains(':') &&
        path.split('/').none { it.isEmpty() || it == "." || it == ".." } && path.none { it.code < 32 }

    val entries = text.lineSequence().filter { it.isNotBlank() }.map { line ->
        val fields = line.split('\t')
        require(fields.size == 5) { "Invalid skin catalog entry" }
        val (id, label, assetPath, installDirectory, defaultText) = fields
        require(id.matches(Regex("[a-z0-9][a-z0-9_-]{0,63}")) && label.isNotBlank() && label.none { it.code < 32 } &&
            relativePath(assetPath) && relativePath(installDirectory)) { "Invalid skin catalog entry" }
        val isDefault = when (defaultText) {
            "true" -> true
            "false" -> false
            else -> throw IllegalArgumentException("Invalid skin catalog default marker")
        }
        SkinCatalogEntry(id, label, assetPath, installDirectory, isDefault)
    }.toList()
    require(entries.isNotEmpty() && entries.map { it.id }.distinct().size == entries.size &&
        entries.map { it.installDirectory }.distinct().size == entries.size && entries.count { it.isDefault } == 1) {
        "Invalid skin catalog entries"
    }
    return entries
}

internal fun validStoredSkinId(id: String?, skins: List<SkinPackage>): String =
    skins.firstOrNull { it.id == id }?.id ?: skins.first { it.isDefault }.id

internal fun skinDisplayLabel(directory: File): String {
    for (name in listOf("TjaPocketSkin.ini", "SkinConfig.ini")) {
        val file = File(directory, name)
        if (!file.isFile || file.canonicalFile.parentFile != directory.canonicalFile) continue
        val label = Regex("(?im)^\\s*name\\s*=\\s*(.*?)\\s*$").find(file.readText())
            ?.groupValues?.get(1)?.trim()?.takeIf { it.isNotEmpty() && it.none { c -> c.code < 32 } }
        if (label != null) return label
    }
    return NativeFolderSources.displayName(directory)
}

internal fun installedSkinForPath(filesDir: File, path: String): InstalledSkin? {
    val root = filesDir.canonicalFile
    val requested = File(path).canonicalFile
    if (!requested.isDirectory || !requested.path.startsWith(root.path + File.separator, ignoreCase = true)) return null
    val config = File(requested, "SkinConfig.ini")
    if (!config.isFile) return null
    val id = requested.relativeTo(root).invariantSeparatorsPath
    if (id.split('/').any { it.isEmpty() || it == "." || it == ".." }) return null
    return InstalledSkin(id, skinDisplayLabel(requested), requested)
}

/** Installed managed skins keep their catalog IDs after a smaller APK update. */
internal fun discoverInstalledSkins(filesDir: File, bundled: List<SkinPackage>, knownCatalog: List<SkinCatalogEntry>): List<SkinPackage> {
    val bundledPaths = bundled.map { File(filesDir, it.catalog.installDirectory).canonicalFile }.toSet()
    val knownPaths = knownCatalog.associateBy { File(filesDir, it.installDirectory).canonicalFile }
    val usedIds = bundled.map { it.id }.toMutableSet()
    val legacy = File(filesDir, "skin").canonicalFile
    val candidates = File(filesDir, "skins").listFiles().orEmpty().sortedBy { it.name } + legacy
    return candidates.mapNotNull { directory ->
        val skin = installedSkinForPath(filesDir, directory.path)?.takeUnless { it.directory in bundledPaths }
            ?: return@mapNotNull null
        // Only the APK's trusted registry can assign a former bundled ID.
        // Imported metadata cannot claim another installed skin's selection.
        val priorId = knownPaths[skin.directory]?.id ?: if (skin.directory == legacy &&
            File(skin.directory, ".tja-pocket-skin-version").isFile) {
            knownCatalog.firstOrNull { it.id == "simple-style" }?.id
        } else null
        if (skin.directory == legacy && priorId in usedIds) return@mapNotNull null
        val id = priorId?.takeIf { it !in usedIds } ?: skin.id
        usedIds.add(id)
        val entry = SkinCatalogEntry(id, skin.label, skin.id, skin.id, false)
        SkinPackage(id, skin.label, skin.directory, entry, false, bundled = false)
    }
}

/** Preserve old installed skin data while establishing its editable System copy. */
internal fun copyUserSkinOnce(source: File, destination: File) {
    if (destination.exists()) return
    val temporary = File(destination.parentFile, ".tja-pocket-${destination.name}.copying")
    check(!temporary.exists()) { "A previous skin copy is incomplete" }
    check(source.copyRecursively(temporary, overwrite = false)) { "Cannot copy installed skin" }
    source.walkTopDown().filter(File::isFile).forEach { file ->
        val target = File(temporary, file.relativeTo(source).path)
        check(target.isFile && target.length() == file.length() && skinAssetDigest(target) == skinAssetDigest(file)) {
            "Incomplete copied skin: ${file.name}"
        }
    }
    check(temporary.renameTo(destination)) { "Cannot activate copied skin" }
}

/** Once handed to System, the editable copy remains authoritative after moving/deleting it. */
internal fun includeLegacySkin(root:File,skin:SkinPackage):Boolean {
    val key=MessageDigest.getInstance("SHA-256").digest(skin.assets.canonicalPath.toByteArray()).joinToString(""){"%02x".format(it)}
    val marker=File(root,".skin-migrations/$key")
    val exists=File(root,"System/${skin.assets.name}/SkinConfig.ini").isFile
    if(exists && !marker.exists()){check(marker.parentFile.isDirectory || marker.parentFile.mkdirs());check(marker.createNewFile())}
    return exists || !marker.exists()
}

/** Find skin roots beneath enabled System folders without following escapes or cycles. */
internal fun discoverSystemSkins(root: File): List<InstalledSkin> {
    val system = File(root, "System").canonicalFile
    val visited = mutableSetOf<File>()
    val skins = mutableListOf<InstalledSkin>()
    fun visit(directory: File, depth: Int) {
        if (depth > NativeDocumentTree.MAX_DEPTH || directory.name.startsWith(".") ||
            directory.name.endsWith("_extracting") || directory.name.endsWith("_previous") || !directory.isDirectory) return
        val canonical = directory.canonicalFile
        if (canonical == system || !canonical.startsWith(system) || !visited.add(canonical)) return
        val config = File(canonical, "SkinConfig.ini")
        if (config.isFile && config.canonicalFile.parentFile == canonical) {
            skins += InstalledSkin(canonical.relativeTo(root.canonicalFile).invariantSeparatorsPath, skinDisplayLabel(canonical), canonical)
            return
        }
        canonical.listFiles().orEmpty().sortedBy { it.name }.forEach { visit(it, depth + 1) }
    }
    NativeFolderSources.children(system).sortedBy { it.name }.forEach { visit(it, 1) }
    return skins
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

/** Transactional managed-asset update with optional retention of unmanaged files. */
internal fun installManagedSkinAssets(out: File, manifest: ByteArray, preserveUnmanaged: Boolean = true, copyAssets: (File) -> Unit) {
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
        runCatching { parseSkinManifest(it.readText()).map { asset -> asset.path }.toSet() }.getOrDefault(emptySet())
    }.orEmpty()
    val managed = assets.map { it.path }.toSet() + oldManaged
    try {
        copyAssets(temporary)
        // Callers without a saved revision can retain files outside the manifest.
        if (preserveUnmanaged && out.isDirectory) out.walkTopDown().filter { it.isFile }.forEach { file ->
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

/** Update a bundled revision without erasing an edited/unknown installed copy. */
internal fun updateBundledSkinAssets(out: File, manifest: ByteArray, copyAssets: (File) -> Unit) {
    val previous = File(out, ".tja-pocket-assets.manifest").takeIf { it.isFile }?.readBytes()
    // A current installed revision remains user editable; do not repair edits on every launch.
    if (out.isDirectory && previous?.contentEquals(manifest) == true) return
    if (out.isDirectory) {
        val oldAssets = previous?.let { runCatching { parseSkinManifest(it.toString(Charsets.UTF_8)) }.getOrNull() }
        val known = oldAssets?.associateBy { it.path }
        val modified = known == null || oldAssets.orEmpty().any { asset ->
            val file = File(out, asset.path)
            !file.isFile || file.length() != asset.size || skinAssetDigest(file) != asset.sha256
        } || out.walkTopDown().filter(File::isFile).any { file ->
            val relative = file.relativeTo(out).invariantSeparatorsPath
            relative !in known && !relative.startsWith(".tja-pocket-")
        }
        if (modified) {
            var number = 1
            while (File(out.parentFile, "${out.name}_saved_$number").exists()) number++
            val saved = File(out.parentFile, "${out.name}_saved_$number")
            copyUserSkinOnce(out, saved)
            File(saved, "TjaPocketSkin.ini").writeText("id=${out.name}-saved-$number\nname=${skinDisplayLabel(out)}・井ｿ晏ｭ倡沿 $number・噂ndefault=false\n")
        }
    }
    // Edited/unknown content is verified in the saved skin above. Install the
    // new revision cleanly so obsolete unmanaged art cannot override it or
    // force another saved copy on every subsequent revision.
    installManagedSkinAssets(out, manifest, preserveUnmanaged = false, copyAssets = copyAssets)
}

/**
 * Extracts the selected bundled skin plus the shared font and nameplate
 * defaults into the content root.
 */
internal object NativeSkin {
    private const val DEFAULT_FONT_ASSET = NativeChrome.UI_FONT_ASSET
    private const val PREVIOUS_TOUCH_DRUM_DEFAULT_RATIO = "0.97235"
    private const val CURRENT_TOUCH_DRUM_DEFAULT_RATIO = "0.95"

    // Resolving a skin re-reads the catalog and re-verifies installed assets;
    // the difficulty transition opens this on the UI thread, so the result is
    // cached per process. select() invalidates both caches.
    @Volatile private var availableCache: List<SkinPackage>? = null
    private val resolvedCache = HashMap<String, String>()

    fun available(context: Context): List<SkinPackage> = availableCache ?: synchronized(this) {
        availableCache ?: readAvailable(context).also { availableCache = it }
    }

    @Synchronized
    fun refreshAvailable(context: Context): List<SkinPackage> {
        availableCache = null
        resolvedCache.clear()
        return available(context)
    }
    private fun catalog(context:Context,name:String)=context.assets.open("skin-manifests/$name.tsv").bufferedReader().use {it.readText()}.let(::parseSkinCatalog)
    fun bundledDirectory(context:Context,file:File)=catalog(context,"catalog").any {
        File(NativeContent.root(context),"System/${it.id}").canonicalFile==file.canonicalFile
    }

    private fun readAvailable(context: Context): List<SkinPackage> {
        val bundled = catalog(context,"catalog")
            .map { entry -> SkinPackage(entry.id, entry.label, File(entry.assetPath), entry, entry.isDefault) }
        val contentRoot = NativeContent.ensure(context)
        val legacy = discoverInstalledSkins(context.filesDir, bundled, catalog(context,"installed-catalog")).filter {includeLegacySkin(contentRoot,it)}
        val registered = bundled.map { File(contentRoot, "System/${it.id}").canonicalFile }.toSet() +
            legacy.map { File(contentRoot, "System/${it.assets.name}").canonicalFile }
        val external = discoverSystemSkins(contentRoot).filter { it.directory !in registered }.map { skin ->
            val entry = SkinCatalogEntry(skin.id, skin.label, skin.id, skin.id, false)
            SkinPackage(skin.id, skin.label, skin.directory, entry, false, bundled = false)
        }
        val enabledBundled = bundled.filter { NativeFolderSources.enabled(File(contentRoot, "System"), it.id) }
        val enabledLegacy = legacy.filter { NativeFolderSources.enabled(File(contentRoot, "System"), it.assets.name) }
        return (enabledBundled + external + enabledLegacy).ifEmpty { bundled.take(1) }
    }

    fun idForPath(context: Context, path: String): String? {
        val requested = File(path).canonicalFile
        return available(context).firstOrNull {
            skinDirectory(context, it).canonicalFile == requested
        }?.id ?: installedSkinForPath(context.filesDir, path)?.id
    }

    fun selectedId(context: Context): String = validStoredSkinId(
        context.getSharedPreferences("skin-selection", Context.MODE_PRIVATE).getString("selected", null), available(context),
    )

    fun select(context: Context, id: String): Boolean {
        require(available(context).any { it.id == id }) { "Unknown skin" }
        val previous = selectedId(context)
        val stored = context.getSharedPreferences("skin-selection", Context.MODE_PRIVATE)
            .edit().putString("selected", id).commit()
        if (stored) {
            if (previous != id) {
                val root = NativeContent.ensure(context)
                val skin = File(ensure(context, id))
                NativeContent.activateSkin(root, skin)
                NativeBridge.nativeConfiguredFontPath(skin.path)?.let { path ->
                    val file = File(path).canonicalFile
                    NativeContent.fontChoices(root).firstOrNull { it.directory.canonicalFile == file }?.let {
                        NativeContent.selectFont(root, it.id)
                    }
                }
            }
            else NativeContent.reload(NativeContent.ensure(context))
        }
        synchronized(this) {
            availableCache = null
            resolvedCache.clear()
        }
        return stored
    }

    private fun skinDirectory(context: Context, skin: SkinPackage): File =
        when {
            skin.bundled -> File(NativeContent.ensure(context), "System/${skin.id}")
            skin.assets.canonicalPath.startsWith(context.filesDir.canonicalPath + File.separator) ->
                File(NativeContent.ensure(context), "System/${skin.assets.name}")
            else -> skin.assets
        }

    @Synchronized
    fun ensure(context: Context, id: String = selectedId(context)): String {
        NativePlayerPreferences.syncProfile(context)
        resolvedCache[id]?.let { return it }
        ensureDefaultFont(context)
        val skin = available(context).firstOrNull { it.id == id } ?: error("Unknown skin")
        val out = skinDirectory(context, skin)
        if (!skin.bundled) {
            if (out.canonicalFile != skin.assets.canonicalFile && !out.exists()) {
                copyUserSkinOnce(skin.assets, out)
            }
            if(out.canonicalFile!=skin.assets.canonicalFile)includeLegacySkin(NativeContent.root(context),skin)
            migrateInstalledTrainingCoordinates(out)
            return out.canonicalPath.also { resolvedCache[id] = it }
        }
        val manifest = context.assets.open("skin-manifests/${skin.id}.sha256").use { it.readBytes() }
        updateBundledSkinAssets(out, manifest) { copyAssets(context, skin.catalog.assetPath, it) }
        migrateInstalledTrainingCoordinates(out)
        migrateTouchDrumPresentationOnce(out)
        NativeContent.initializeSkinDefaults(NativeContent.ensure(context), out)
        return out.absolutePath.also { resolvedCache[id] = it }
    }

    private fun migrateTouchDrumPresentationOnce(out: File) {
        val marker = File(out, ".tja-pocket-touch-drum-ui")
        if (marker.isFile && marker.readText() == "4") return
        val overlay = File(out, "TjaPocketConfig.ini")
        val migrated = migrateTouchDrumVisibility(migrateTouchDrumPresentation(overlay.takeIf { it.isFile }?.readText()))
        if (migrated != null && overlay.readText() != migrated) overlay.writeText(migrated)
        marker.writeText("4")
    }

    fun resolve(context: Context, requested: String?): String {
        if (requested == null) return ensure(context)
        synchronized(this) { resolvedCache[requested]?.let { return it } }
        ensureDefaultFont(context)
        val requestedPath = File(requested).canonicalFile
        val resolved = synchronized(this) {
            val bundled = available(context).firstOrNull {
                skinDirectory(context, it).canonicalFile == requestedPath
            }
            if (bundled != null) {
                resolvedCache[bundled.id]?.let { return it }
                ensure(context, bundled.id)
            } else {
                val directory = installedSkinForPath(context.filesDir, requested)?.directory
                    ?: error("Unknown installed skin path")
                migrateInstalledTrainingCoordinates(directory)
                directory.canonicalPath
            }
        }
        synchronized(this) { resolvedCache[requested] = resolved }
        return resolved
    }

    @Synchronized
    private fun ensureDefaultFont(context: Context) {
        val destination = File(NativeContent.ensure(context), "System/_defaults/Fonts/NotoSansJP-Medium.ttf")
        if (destination.isFile && destination.length() > 0L) return
        val parent = checkNotNull(destination.parentFile)
        check(parent.isDirectory || parent.mkdirs()) { "Cannot create default font directory" }
        val temporary = File(parent, "${destination.name}.tmp")
        runCatching { temporary.delete() }
        try {
            context.assets.open(DEFAULT_FONT_ASSET).use { input ->
                temporary.outputStream().use { output -> input.copyTo(output) }
            }
            check(temporary.length() > 0L) { "Bundled default font is empty" }
            if (destination.exists()) check(destination.delete()) { "Cannot replace incomplete default font" }
            check(temporary.renameTo(destination)) { "Cannot install default font" }
        } finally {
            runCatching { temporary.delete() }
        }
    }

    @Synchronized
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

/** Restore the built-in touch drum hidden by UI migration 3. */
internal fun migrateTouchDrumVisibility(overlay: String?): String? {
    if (overlay == null) return null
    fun value(key: String): Float? = Regex("(?m)^$key=([^\\r\\n]+)").find(overlay)
        ?.groupValues?.get(1)?.trim()?.toFloatOrNull()
    val builtInShape = (value("touch_drum_cx") == 640f && value("touch_drum_cy") == 686.6667f && value("touch_drum_radius") == 289.6667f) ||
        (value("touch_drum_cx") == 960f && value("touch_drum_cy") == 1030f && value("touch_drum_radius") == 434.5f)
    return if (builtInShape && value("touch_drum_opacity") == 0.22f && value("touch_drum_inner_ratio") == 0.95f) {
        overlay.replace(Regex("(?m)^touch_drum_visible=0(?=\\r?$)"), "touch_drum_visible=1")
    } else overlay
}
