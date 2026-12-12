import java.util.Properties
import java.security.MessageDigest
import java.util.zip.ZipFile

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// release signing reads keystore/tjapocket-signing.properties (project-local, not in VCS)
val signingProps = Properties().apply {
    val f = rootProject.file("keystore/tjapocket-signing.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}

android {
    namespace = "com.drawk.tjapocket"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.drawk.tjapocket"
        minSdk = 24
        targetSdk = 36
        testInstrumentationRunner = providers.gradleProperty("tjaTestRunner").orElse("com.drawk.tjapocket.SongManagementInstrumentation").get()
        versionCode = 18
        versionName = "0.3.0"
        resValue("string", "app_name", "TJA Pocket")
    }

    signingConfigs {
        create("release") {
            if (signingProps.isNotEmpty()) {
                storeFile = rootProject.file(signingProps.getProperty("storeFile"))
                storePassword = signingProps.getProperty("storePassword")
                keyAlias = signingProps.getProperty("keyAlias")
                keyPassword = signingProps.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            resValue("string", "app_name", "TJA Pocket DEBUG")
        }
        release {
            isMinifyEnabled = false
            if (signingProps.isNotEmpty()) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }
    // The in-app language selector must work without downloading another split.
    bundle { language { enableSplit = false } }
    buildFeatures {
        buildConfig = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging {
        resources.excludes += "META-INF/*"
    }
    // All variants use the same staged Rust runtime. Retained, ignored debug
    // emulator libraries must not override freshly built main JNI binaries.
    sourceSets.getByName("debug").jniLibs.setSrcDirs(emptyList<String>())
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.fromTarget("17"))
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    testImplementation("junit:junit:4.13.2")
}

val buildReleaseNativeRuntime = tasks.register<Exec>("buildReleaseNativeRuntime") {
    workingDir(rootProject.projectDir)
    commandLine("cmd.exe", "/c", "scripts\\build-android-release.bat", "all", "--offline")
    inputs.files(rootProject.fileTree("rust") {
        include("Cargo.toml", "Cargo.lock", ".cargo/config.toml", "*/Cargo.toml", "*/src/**", "*/build.rs")
    }, rootProject.file("scripts/build-android-release.bat"))
    outputs.files(listOf("arm64-v8a", "x86_64", "x86").map {
        layout.projectDirectory.file("src/main/jniLibs/$it/libtja_app.so")
    })
}
// Package checks also merge debug JNI files in the same invocation.
tasks.matching { it.name.startsWith("merge") && it.name.endsWith("JniLibFolders") }.configureEach {
    mustRunAfter(buildReleaseNativeRuntime)
}
tasks.matching { it.name == "preReleaseBuild" }.configureEach {
    dependsOn(buildReleaseNativeRuntime)
}

// Content, not a hand-maintained version string, retires installed skin assets.
val managedSkinAssets = layout.buildDirectory.dir("generated/managedSkinAssets")
// The normal app ships its own skin. Reference/compatibility QA can opt in
// to the complete local catalog without changing or deleting source assets.
val bundledSkinSet = providers.gradleProperty("bundledSkinSet").orElse("simple")
require(bundledSkinSet.get() in setOf("simple", "all")) { "bundledSkinSet must be simple or all" }
val generateSkinManifests = tasks.register("generateSkinManifests") {
    val assetRoot = layout.projectDirectory.dir("src/main/assets").asFile
    inputs.dir(assetRoot)
    inputs.property("bundledSkinSet", bundledSkinSet)
    outputs.dir(managedSkinAssets)
    doLast {
        val allSkins = assetRoot.walkTopDown()
            .filter { it.isFile && it.name.equals("TjaPocketSkin.ini", ignoreCase = true) }
            .map { it.parentFile }
            .toList()
            .map { root ->
                val metadata = root.resolve("TjaPocketSkin.ini").readLines(Charsets.UTF_8)
                    .mapNotNull { line ->
                        val entry = line.substringBefore(';').trim()
                        val separator = entry.indexOf('=')
                        if (separator <= 0) null else entry.substring(0, separator).trim() to entry.substring(separator + 1).trim()
                    }
                    .toMap()
                val id = metadata["id"] ?: root.name.lowercase().replace(Regex("[^a-z0-9_-]"), "-")
                val installDirectory = metadata["installDirectory"] ?: "skins/$id"
                val isDefault = metadata["default"].equals("true", ignoreCase = true)
                val config = root.resolve("SkinConfig.ini")
                require(config.isFile) { "Skin package is missing SkinConfig.ini: $root" }
                require(metadata["default"] == null || metadata["default"].equals("true", true) || metadata["default"].equals("false", true)) {
                    "Invalid skin default marker in $root"
                }
                val name = metadata["name"]?.takeIf { it.isNotBlank() } ?: config.readLines(Charsets.UTF_8)
                    .firstOrNull { it.trim().startsWith("Name=", ignoreCase = true) }
                    ?.substringAfter('=')?.trim()?.takeIf { it.isNotEmpty() } ?: root.name
                require(id.matches(Regex("[a-z0-9][a-z0-9_-]{0,63}"))) { "Invalid skin id in $root" }
                require(installDirectory.isNotBlank() && !installDirectory.startsWith('/') &&
                    installDirectory.split('/').none { it.isEmpty() || it == "." || it == ".." } &&
                    !installDirectory.contains('\\') && !installDirectory.contains(':')) {
                    "Invalid skin install directory in $root"
                }
                listOf(id, name.replace('\t', ' ').replace('\r', ' ').replace('\n', ' '),
                    root.relativeTo(assetRoot).invariantSeparatorsPath, installDirectory, isDefault.toString()) to root
            }
        val skins = allSkins.filter { bundledSkinSet.get() == "all" || it.first[4] == "true" }
        val catalogs = listOf("catalog.tsv" to skins, "installed-catalog.tsv" to allSkins)
        catalogs.forEach { (_, entries) ->
            require(entries.isNotEmpty()) { "No bundled skin with SkinConfig.ini was found" }
            require(entries.map { it.first[0] }.distinct().size == entries.size) { "Skin IDs must be unique" }
            require(entries.map { it.first[3] }.distinct().size == entries.size) { "Skin install directories must be unique" }
            require(entries.count { it.first[4] == "true" } == 1) { "Mark exactly one skin as default" }
        }

        val outputRoot = managedSkinAssets.get().asFile
        val buildRoot = layout.buildDirectory.get().asFile.canonicalFile.toPath()
        require(outputRoot.canonicalFile.toPath().startsWith(buildRoot) && outputRoot.canonicalFile.toPath() != buildRoot) {
            "Generated skin output must remain inside the build directory"
        }
        outputRoot.deleteRecursively()
        if (bundledSkinSet.get() == "all") {
            project.copy { from(assetRoot); into(outputRoot) }
        } else {
            // The release ships its default skin and nothing else from the
            // local skin catalog. The default skin carries every asset it
            // needs, including its font and that font's licence text.
            assetRoot.listFiles().orEmpty().filter { it.name !in setOf("skins", "open-taiko") }.forEach { source ->
                project.copy { from(source); into(if (source.isDirectory) outputRoot.resolve(source.name) else outputRoot) }
            }
            skins.forEach { (fields, root) -> project.copy { from(root); into(outputRoot.resolve(fields[2])) } }
        }
        // Retain the local artwork for development, but never distribute it.
        val defaultEntry = allSkins.first { it.first[4] == "true" }
        val excludedCharacters = outputRoot.resolve("${defaultEntry.first[2]}/Graphics/11_Characters")
        require(excludedCharacters.canonicalFile.toPath().startsWith(outputRoot.canonicalFile.toPath()))
        excludedCharacters.deleteRecursively()
        catalogs.forEach { (name, entries) ->
            val catalog = outputRoot.resolve("skin-manifests/$name")
            catalog.parentFile.mkdirs()
            catalog.writeText(entries.map { it.first.joinToString("\t") }.sorted().joinToString("\n", postfix = "\n"), Charsets.UTF_8)
        }
        // The app's shared UI/default font comes from whichever skin the
        // catalog marks as default. No runtime code names that skin.
        val defaultFont = listOf("Fonts/NotoSansJP-Medium.ttf", "fonts/NotoSansJP-Medium.ttf")
            .map { defaultEntry.second.resolve(it) }.firstOrNull { it.isFile }
            ?: error("Default skin has no NotoSansJP-Medium.ttf")
        val defaultFontPath = defaultEntry.first[2] + "/" +
            defaultFont.relativeTo(defaultEntry.second).invariantSeparatorsPath
        outputRoot.resolve("skin-manifests/default-font.tsv").writeText(defaultFontPath + "\n", Charsets.UTF_8)
        skins.forEach { (fields, _) ->
            val id = fields[0]
            // Bundle updates preserve edited revisions as separate skins, so
            // include editable metadata in their baseline as well. Excluding
            // it makes every pristine installation look modified next time.
            val stagedRoot = outputRoot.resolve(fields[2])
            val lines = stagedRoot.walkTopDown().filter { it.isFile }
                .map { file ->
                    val digest = MessageDigest.getInstance("SHA-256")
                    file.inputStream().buffered().use { stream ->
                        val buffer = ByteArray(65536)
                        while (true) {
                            val count = stream.read(buffer)
                            if (count < 0) break
                            digest.update(buffer, 0, count)
                        }
                    }
                    val hash = digest.digest().joinToString("") { "%02x".format(it) }
                    "$hash\t${file.length()}\t${file.relativeTo(stagedRoot).invariantSeparatorsPath}"
                }.sorted().toList()
            val output = outputRoot.resolve("skin-manifests/$id.sha256")
            output.parentFile.mkdirs()
            output.writeText(lines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)
        }
        // The license documents are ordinary source assets that this task
        // re-creates from scratch, so prove they survived before packaging.
        require(outputRoot.resolve("licenses/manifest.tsv").isFile) {
            "generateSkinManifests dropped the license documents; the settings screen would lose them"
        }
    }
}

// Licenses are read from the packaged assets, never from the network.
val licensesDirectory = layout.projectDirectory.dir("src/main/assets/licenses")

// Every third-party component in the shipped binary must be recorded, and every
// recorded document must be reachable from the settings screen. Adding a
// dependency or a license file without updating the inventory fails here.
val verifyLicenseAssets = tasks.register("verifyLicenseAssets") {
    dependsOn(generateSkinManifests)
    val cargoLock = rootProject.file("rust/Cargo.lock")
    val rustInventory = licensesDirectory.file("rust-crates.tsv")
    val androidInventory = licensesDirectory.file("android-libraries.tsv")
    val releaseClasspath = configurations.named("releaseRuntimeClasspath")
    inputs.file(cargoLock).optional()
    inputs.files(rustInventory, androidInventory)
    outputs.upToDateWhen { false }
    doLast {
        val documented = licensesDirectory.file("manifest.tsv").asFile
        require(documented.isFile) { "Missing ${documented.path}" }
        val entries = documented.readLines(Charsets.UTF_8)
            .filter { it.isNotBlank() }
            .map { line ->
                val fields = line.split('\t')
                require(fields.size == 2 && fields[0].isNotBlank() && fields[1].isNotBlank()) {
                    "Invalid license manifest entry: $line"
                }
                fields[0] to fields[1]
            }
        require(entries.isNotEmpty()) { "The license manifest is empty" }
        require(entries.map { it.first }.distinct().size == entries.size) { "Duplicate license manifest paths" }
        require(entries.map { it.second }.distinct().size == entries.size) { "Duplicate license manifest titles" }

        val packaged = managedSkinAssets.get().asFile
        val noticeBlocks = mutableSetOf<String>()
        packaged.resolve("licenses/notice-index.tsv").readLines(Charsets.UTF_8).filter { it.isNotBlank() }.forEach { line ->
            val fields = line.split('\t')
            require(fields.size == 5 && fields[1] in setOf("licenses/rust-notices.txt", "licenses/android-notices.txt")) {
                "Invalid upstream notice index: $line"
            }
            require(noticeBlocks.add(fields[0])) { "Duplicate upstream notice: ${fields[0]}" }
            val body = packaged.resolve(fields[1]).readBytes()
            val start = fields[2].toInt()
            val length = fields[3].toInt()
            require(start >= 0 && length > 0 && start <= body.size - length) { "Invalid notice bounds: ${fields[0]}" }
            val digest = MessageDigest.getInstance("SHA-256").digest(body.copyOfRange(start, start + length))
                .joinToString("") { "%02x".format(it) }
            require(digest == fields[4]) { "Incomplete/changed upstream notice: ${fields[0]}; run scripts/collect-package-notices.py" }
        }
        entries.forEach { (path, _) ->
            require(packaged.resolve(path).isFile) { "Licensed document is not packaged: $path" }
        }

        // No document may sit in the APK without a way to read it, and no entry
        // may duplicate a text that another entry already ships.
        val notUserFacing = setOf("manifest.tsv", "asset-rights.tsv", "notice-index.tsv", "README.txt")
        val referenced = entries.map { it.first.removePrefix("licenses/") }.toMutableSet()
        licensesDirectory.asFile.walkTopDown().filter { it.isFile }.forEach { file ->
            val relative = file.relativeTo(licensesDirectory.asFile).invariantSeparatorsPath
            if (relative in notUserFacing) return@forEach
            require(relative in referenced) { "License document is not listed in manifest.tsv: $relative" }
        }

        val workspaceMembers = setOf("tja-core", "tja-skin", "tja-render", "tja-render-gpu",
            "tja-audio", "tja-input", "tja-library", "tja-app", "tja-lua", "tja-video", "difftest")
        if (cargoLock.isFile) {
            // A crate name can appear more than once, so record name and version.
            val recorded = rustInventory.asFile.readLines(Charsets.UTF_8)
                .filter { it.isNotBlank() }
                .map { line -> "${line.split('\t')[0]}@${line.split('\t')[1]}" }
                .toSet()
            val text = cargoLock.readText()
            Regex("(?ms)^\\[\\[package\\]\\]\\s*(.*?)(?=^\\[\\[|\\z)").findAll(text).forEach { block ->
                val body = block.value
                val name = Regex("(?m)^name\\s*=\\s*\"(.*?)\"").find(body)?.groupValues?.get(1) ?: return@forEach
                // Workspace members have no registry source; they are ours.
                if (name in workspaceMembers || !Regex("(?m)^source\\s*=").containsMatchIn(body)) return@forEach
                val version = Regex("(?m)^version\\s*=\\s*\"(.*?)\"").find(body)?.groupValues?.get(1)
                require("$name@$version" in recorded) {
                    "rust/Cargo.lock resolves $name $version but licenses/rust-crates.tsv does not record it; " +
                        "run scripts/collect-licenses.ps1 and commit the result"
                }
                require("rust:$name@$version" in noticeBlocks) {
                    "Missing complete upstream notices for $name@$version; run scripts/collect-package-notices.py"
                }
            }
        }

        val recordedAndroid = androidInventory.asFile.readLines(Charsets.UTF_8)
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .associate { it.split('\t')[0] to it.split('\t')[1] }
        val resolved = releaseClasspath.get().resolvedConfiguration.resolvedArtifacts
            .map { it.moduleVersion.id }
            .filter { it.group != project.group && it.group != project.name }
            .toSet()
        resolved.forEach { id ->
            val key = "${id.group}:${id.name}"
            require(recordedAndroid[key] == id.version) {
                "the release classpath resolves $key:${id.version} but licenses/android-libraries.tsv records " +
                    "${recordedAndroid[key] ?: "nothing"}; refresh it with scripts/collect-android-licenses.ps1"
            }
            require("android:$key@${id.version}" in noticeBlocks) {
                "Missing complete upstream notices for $key:${id.version}; run scripts/collect-package-notices.py"
            }
        }
    }
}

// A release may only ship assets whose rights are recorded as cleared.
class AssetRightRule(val prefix: String, val exact: Boolean, val status: String, val source: String)

val verifyDistributionAssets = tasks.register("verifyDistributionAssets") {
    dependsOn(generateSkinManifests)
    val rules = licensesDirectory.file("asset-rights.tsv")
    inputs.file(rules)
    outputs.upToDateWhen { false }
    doLast {
        val parsed = rules.asFile.readLines(Charsets.UTF_8)
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .map { line ->
                val fields = line.split('\t')
                require(fields.size == 4 && fields[2] in setOf("cleared", "blocked")) {
                    "Invalid asset-rights entry: $line"
                }
                val pattern = fields[0]
                AssetRightRule(pattern.removeSuffix("/**"), !pattern.endsWith("**"), fields[2], fields[3])
            }
        require(parsed.isNotEmpty()) { "asset-rights.tsv has no rules" }

        val packaged = managedSkinAssets.get().asFile
        val defaultInstall = packaged.resolve("skin-manifests/catalog.tsv").readLines()
            .first { it.endsWith("\ttrue") }.split('\t')[3]
        require(!packaged.resolve("$defaultInstall/Graphics/11_Characters").exists()) {
            "Default skin character artwork must not be distributed"
        }
        val violations = mutableListOf<String>()
        packaged.walkTopDown().filter { it.isFile }.forEach { file ->
            val relative = file.relativeTo(packaged).invariantSeparatorsPath
            val matched = parsed
                .filter { it.prefix.isNotEmpty() && (if (it.exact) relative == it.prefix else relative.startsWith(it.prefix)) }
                .maxByOrNull { it.prefix.length }
            when {
                matched == null -> violations += "$relative has no rights record in licenses/asset-rights.tsv"
                matched.status != "cleared" -> violations += "$relative is '${matched.status}': ${matched.source}"
            }
        }
        if (violations.isNotEmpty()) {
            throw GradleException(
                "bundledSkinSet=${bundledSkinSet.get()} ships assets whose rights are not cleared:\n" +
                    violations.sorted().joinToString("\n") { "  - $it" } +
                    "\nBuild with -PbundledSkinSet=simple for a release, or clear the rights first.")
        }
    }
}

// The packaged APK and AAB are checked as well, so a packaging change cannot
// silently drop the documents the settings screen reads.
fun verifyPackagedAssets(packageFile: File, prefix: String, expected: File, allowedExtra: Set<String> = emptySet()) {
    require(packageFile.isFile) { "Missing ${packageFile.path}" }
    ZipFile(packageFile).use { zip ->
        val expectedPaths = expected.walkTopDown().filter { it.isFile }
            .map { "$prefix/${it.relativeTo(expected).invariantSeparatorsPath}" }.toSet()
        val actualPaths = zip.entries().asSequence().filter { !it.isDirectory && it.name.startsWith("$prefix/") }
            .map { it.name }.toSet()
        // AGP generates these two compiler profiles for APKs, outside source assets.
        val compilerProfiles = if (prefix == "assets") setOf("assets/dexopt/baseline.prof", "assets/dexopt/baseline.profm") else emptySet()
        val unexpected = actualPaths - expectedPaths - compilerProfiles - allowedExtra
        val missing = expectedPaths - actualPaths
        require(unexpected.isEmpty() && missing.isEmpty()) {
            "${packageFile.name} contains missing or unexpected assets: ${(unexpected + missing).sorted()}"
        }
        expected.walkTopDown().filter { it.isFile }.forEach { file ->
            val relative = file.relativeTo(expected).invariantSeparatorsPath
            val entry = zip.getEntry("$prefix/$relative")
            require(entry != null) { "${packageFile.name} dropped asset $relative" }
            require(zip.getInputStream(entry).use { it.readBytes() }.contentEquals(file.readBytes())) {
                "${packageFile.name} has a stale/changed asset $relative"
            }
        }
        val defaultInstall = managedSkinAssets.get().asFile.resolve("skin-manifests/catalog.tsv").readLines()
            .first { it.endsWith("\ttrue") }.split('\t')[3]
        require(zip.entries().asSequence().none { it.name.startsWith("$prefix/$defaultInstall/Graphics/11_Characters/") }) {
            "${packageFile.name} contains excluded default-skin characters"
        }
    }
}

val verifyReleasePackage = tasks.register("verifyReleasePackage") {
    dependsOn("packageDebug", "packageRelease", "signReleaseBundle")
    outputs.upToDateWhen { false }
    doLast {
        fun inspect(packageFile: File, prefix: String) {
            verifyPackagedAssets(packageFile, prefix, managedSkinAssets.get().asFile)
        }
        val apkRoot = layout.buildDirectory.dir("outputs/apk").get().asFile
        // The debug variant also merges the debug source set's own assets
        // (local compatibility fixtures); those are allowed extras there only.
        val debugAssets = layout.projectDirectory.dir("src/debug/assets").asFile
        val debugExtras = if (debugAssets.isDirectory) debugAssets.walkTopDown().filter { it.isFile }
            .map { "assets/${it.relativeTo(debugAssets).invariantSeparatorsPath}" }.toSet() else emptySet()
        listOf("debug/app-debug.apk", "release/app-release.apk").forEach { relative ->
            val packageFile = File(apkRoot, relative)
            require(packageFile.isFile) { "missing ${packageFile.path}; run assembleDebug and assembleRelease first" }
            if (relative.startsWith("debug/")) {
                verifyPackagedAssets(packageFile, "assets", managedSkinAssets.get().asFile, debugExtras)
            } else {
                inspect(packageFile, "assets")
            }
        }
        val bundle = layout.buildDirectory.file("outputs/bundle/release/app-release.aab").get().asFile
        require(bundle.isFile) { "missing ${bundle.path}; run bundleRelease first" }
        inspect(bundle, "base/assets")
    }
}
val verifyReleaseBundle = tasks.register("verifyReleaseBundle") {
    dependsOn("signReleaseBundle", verifyLicenseAssets, verifyDistributionAssets)
    doLast {
        verifyPackagedAssets(layout.buildDirectory.file("outputs/bundle/release/app-release.aab").get().asFile,
            "base/assets", managedSkinAssets.get().asFile)
    }
}
tasks.matching { it.name == "bundleRelease" }.configureEach { finalizedBy(verifyReleaseBundle) }
android.sourceSets.getByName("main").assets.setSrcDirs(listOf(managedSkinAssets))
// A non-file input change makes AGP rebuild the APK when profiles switch.
// File-only incremental removal can leave ~1GB of unused ZIP regions behind.
tasks.matching { task -> android.buildTypes.any { type ->
    task.name == "package" + type.name.replaceFirstChar { it.uppercase() }
} }.configureEach { inputs.property("bundledSkinSet", bundledSkinSet) }
tasks.named("preBuild").configure { dependsOn(generateSkinManifests) }

// The shared UI translations live in one place, inside the Rust skin crate.
// The app generates its raw resource from that copy instead of keeping its own.
val uiTranslationsRes = layout.buildDirectory.dir("generated/res/uiTranslations")
val generateUiTranslations = tasks.register<Copy>("generateUiTranslations") {
    from(rootProject.file("rust/tja-skin/ui_translations.json"))
    into(uiTranslationsRes.map { it.file("raw") })
}
android.sourceSets.getByName("main").res.srcDirs("src/main/res", uiTranslationsRes.get().asFile.absolutePath)
tasks.named("preBuild").configure { dependsOn(generateUiTranslations) }

// Publishing gate. Debug and local QA builds stay free of it; a release must
// account for every dependency and every bundled asset before it is signed.
tasks.matching { it.name == "preReleaseBuild" }.configureEach {
    dependsOn(verifyLicenseAssets, verifyDistributionAssets)
}
tasks.matching { it.name == "assembleRelease" }.configureEach { finalizedBy(verifyReleasePackage) }
