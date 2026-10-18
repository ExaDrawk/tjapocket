import java.util.Properties
import java.security.MessageDigest

val testAdMobAppId = "x"
val testBannerAdUnitId = "x"
val productionAdMobAppId = providers.gradleProperty("admobAppId").orNull.orEmpty()
val productionBannerAdUnitId = providers.gradleProperty("bannerAdUnitId").orNull.orEmpty()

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
        versionCode = 6
        versionName = "0.1.4"
        manifestPlaceholders["ADMOB_APP_ID"] = testAdMobAppId
        buildConfigField("String", "BANNER_AD_UNIT_ID", "\"$testBannerAdUnitId\"")
        resValue("string", "app_name", "TJA Pocket")
        resValue("color", "launcher_body", "#D8213C")
        resValue("color", "launcher_face", "#F5E9D8")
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
            resValue("color", "launcher_body", "#1565C0")
            resValue("color", "launcher_face", "#E3F2FD")
        }
        release {
            isMinifyEnabled = false
            manifestPlaceholders["ADMOB_APP_ID"] = productionAdMobAppId.ifBlank { testAdMobAppId }
            buildConfigField(
                "String",
                "BANNER_AD_UNIT_ID",
                "\"${productionBannerAdUnitId.ifBlank { testBannerAdUnitId }}\"",
            )
            if (signingProps.isNotEmpty()) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
        create("galaxyDebug") {
            initWith(getByName("debug"))
            applicationIdSuffix = ".galaxydev"
            resValue("string", "app_name", "TJA Pocket GALAXY DEV")
        }
    }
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
    sourceSets.getByName("galaxyDebug").jniLibs.setSrcDirs(emptyList<String>())
}

kotlin {
    compilerOptions {
        jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.fromTarget("17"))
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("com.google.android.gms:play-services-ads:25.5.0")
    implementation("com.google.android.ump:user-messaging-platform:4.0.0")
    testImplementation("junit:junit:4.13.2")
}

val validateReleaseAdsConfig = tasks.register("validateReleaseAdsConfig") {
    doLast {
        check(Regex("x").matches(productionAdMobAppId)) {
            "Release builds require -PadmobAppId=<AdMob application ID>"
        }
        check(Regex("x").matches(productionBannerAdUnitId)) {
            "Release builds require -PbannerAdUnitId=<AdMob banner ad unit ID>"
        }
        check(productionAdMobAppId != testAdMobAppId && productionBannerAdUnitId != testBannerAdUnitId) {
            "Google's sample ad IDs are test-only and cannot be used in release builds"
        }
    }
}
tasks.matching { it.name == "preReleaseBuild" }.configureEach {
    dependsOn(validateReleaseAdsConfig)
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
        val skins = allSkins.filter { bundledSkinSet.get() == "all" || it.first[0] == "pocket-simple" }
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
            assetRoot.listFiles().orEmpty().filter { it.name !in setOf("skins", "open-taiko") }.forEach { source ->
                project.copy { from(source); into(if (source.isDirectory) outputRoot.resolve(source.name) else outputRoot) }
            }
            // Shared fallbacks are used by imported/previously installed skins.
            // Keep their current paths and license alongside the default skin.
            listOf("skins/jpn-nijiiro/Fonts/NotoSansJP-Medium.ttf",
                "skins/jpn-nijiiro/Fonts/Licenses/NotoSansJP.txt",
                "open-taiko/Modules/NamePlate/Textures", "open-taiko/NamePlateConfig.ini").forEach { relative ->
                val source = assetRoot.resolve(relative)
                require(source.exists()) { "Required shared skin asset missing: $relative" }
                project.copy { from(source); into(if (source.isDirectory) outputRoot.resolve(relative) else outputRoot.resolve(relative).parentFile) }
            }
            skins.forEach { (fields, root) -> project.copy { from(root); into(outputRoot.resolve(fields[2])) } }
        }
        catalogs.forEach { (name, entries) ->
            val catalog = outputRoot.resolve("skin-manifests/$name")
            catalog.parentFile.mkdirs()
            catalog.writeText(entries.map { it.first.joinToString("\t") }.sorted().joinToString("\n", postfix = "\n"), Charsets.UTF_8)
        }
        skins.forEach { (fields, root) ->
            val id = fields[0]
            // Bundle updates preserve edited revisions as separate skins, so
            // include editable metadata in their baseline as well. Excluding
            // it makes every pristine installation look modified next time.
            val lines = root.walkTopDown().filter { it.isFile }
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
                    "$hash\t${file.length()}\t${file.relativeTo(root).invariantSeparatorsPath}"
                }.sorted().toList()
            val output = outputRoot.resolve("skin-manifests/$id.sha256")
            output.parentFile.mkdirs()
            output.writeText(lines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)
        }
    }
}
android.sourceSets.getByName("main").assets.setSrcDirs(listOf(managedSkinAssets))
// A non-file input change makes AGP rebuild the APK when profiles switch.
// File-only incremental removal can leave ~1GB of unused ZIP regions behind.
tasks.matching { task -> android.buildTypes.any { type ->
    task.name == "package" + type.name.replaceFirstChar { it.uppercase() }
} }.configureEach { inputs.property("bundledSkinSet", bundledSkinSet) }
tasks.named("preBuild").configure { dependsOn(generateSkinManifests) }
