import java.util.Properties
import java.security.MessageDigest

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
        versionCode = 4
        versionName = "0.1.2"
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
        }
        release {
            isMinifyEnabled = false
            if (signingProps.isNotEmpty()) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }
    buildFeatures {
        buildConfig = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
    packaging {
        resources.excludes += "META-INF/*"
    }
    // All variants use the same staged Rust runtime. Retained, ignored debug
    // emulator libraries must not override freshly built main JNI binaries.
    sourceSets.getByName("debug").jniLibs.setSrcDirs(emptyList<String>())
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    testImplementation("junit:junit:4.13.2")
}

// Content, not a hand-maintained version string, retires installed skin assets.
val managedSkinAssets = layout.buildDirectory.dir("generated/managedSkinAssets")
val generateSkinManifests = tasks.register("generateSkinManifests") {
    val skins = mapOf("simple-style" to "open-taiko", "jpn-nijiiro" to "skins/jpn-nijiiro")
    skins.values.forEach { inputs.dir(layout.projectDirectory.dir("src/main/assets/$it")) }
    outputs.dir(managedSkinAssets)
    doLast {
        skins.forEach { (id, directory) ->
            val root = layout.projectDirectory.dir("src/main/assets/$directory").asFile
            val lines = root.walkTopDown().filter { it.isFile && it.name != "TjaPocketConfig.ini" }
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
            val output = managedSkinAssets.get().file("skin-manifests/$id.sha256").asFile
            output.parentFile.mkdirs()
            output.writeText(lines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)
        }
    }
}
android.sourceSets.getByName("main").assets.srcDir(managedSkinAssets)
tasks.named("preBuild").configure { dependsOn(generateSkinManifests) }
