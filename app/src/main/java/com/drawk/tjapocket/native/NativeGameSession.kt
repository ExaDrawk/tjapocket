package com.drawk.tjapocket.native

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.media.AudioManager
import android.view.ViewGroup
import com.drawk.tjapocket.BuildConfig
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicBoolean
import androidx.core.util.size

    @Suppress("DEPRECATION")
internal fun NativeGameActivity.startSessionInitialization() {
        val chartPath = intent.getStringExtra(NativeGameActivity.EXTRA_CHART)
        val audioPath = intent.getStringExtra(NativeGameActivity.EXTRA_AUDIO)
        val donPath = intent.getStringExtra(NativeGameActivity.EXTRA_DON)
        val katPath = intent.getStringExtra(NativeGameActivity.EXTRA_KAT)
        val leadIn = (intent.extras?.get(NativeGameActivity.EXTRA_LEAD_IN) as? Number)?.toDouble() ?: 2000.0
        val autoPlay = intent.getBooleanExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false)
        val courseIndex = intent.getIntExtra(NativeGameActivity.EXTRA_COURSE, -1)
        NativeGameActivity.GAME_SESSION_EXECUTOR.execute {
            val loadStartNs = System.nanoTime()
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaGameLoad",
                    "load chart=${chartPath?.let { File(it).name } ?: "bench.tja"} course=$courseIndex",
                )
            }
            val initialized = CountDownLatch(1)
            val accepted = AtomicBoolean(false)
            var createdHandle = 0L
            var layout = ""
            var failure: Exception? = null
            try {
                // A selected chart that cannot be read fails the load (logged below, shown as a message);
                // it never becomes an empty chart or falls back to the debug bench chart.
                // A built dan (DANBUILDER) has no file: its session takes the song the dan list handed over (nativeCreateSession)
                val chartRead = chartPath?.let {
                    if (it == DAN_BUILDER_CHART_PATH) ChartFileRead.Loaded(ByteArray(0)) else readSelectedChart(it)
                }
                if (chartRead is ChartFileRead.Unreadable) {
                    failure = IllegalStateException("selected chart is unreadable: ${chartRead.path}", chartRead.cause)
                }
                val chart = when (chartRead) {
                    is ChartFileRead.Loaded -> chartRead.bytes
                    is ChartFileRead.Unreadable -> ByteArray(0)
                    null -> runCatching { File(getExternalFilesDir(null), "bench.tja").readBytes() }
                        .getOrDefault(ByteArray(0))
                }
                val audio = audioPath?.let(::readOrNull)
                    ?: if (chartPath == null) {
                        runCatching { File(getExternalFilesDir(null), "bench.wav").readBytes() }
                            .getOrDefault(ByteArray(0))
                    } else ByteArray(0)
                // Use the selected skin's optional hit sounds on the ordinary play path.
                val skinDir = ensureSkinExtracted()
                val endingPaths = NativeBridge.nativeEndingSpritePaths(skinDir, courseIndex).orEmpty()
                // Outcome folders often contain byte-identical animation frames.
                // Share those original pixels instead of charging/decoding each
                // path separately and unnecessarily disabling GPU endings.
                val endingKeys=ArrayList<String>(endingPaths.size)
                val endingUniquePixels=HashMap<String,Long>()
                val digestBuffer=ByteArray(65536)
                var endingSourcePixels=0L
                for(path in endingPaths){
                    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                    decodeSkinFile(path, options)
                    val pixels=options.outWidth.coerceAtLeast(0).toLong()*options.outHeight.coerceAtLeast(0)
                    endingSourcePixels+=pixels
                    val digest=java.security.MessageDigest.getInstance("SHA-256")
                    File(NativeBridge.nativeLocalizedAssetPath(path)).inputStream().use {stream->
                        while(true){val read=stream.read(digestBuffer);if(read<0)break;digest.update(digestBuffer,0,read)}
                    }
                    val key=android.util.Base64.encodeToString(digest.digest(),android.util.Base64.NO_WRAP)
                    endingKeys+=key;endingUniquePixels.putIfAbsent(key,pixels)
                }
                var endingPixels = 0L
                val shared = HashMap<String, EndingTexture>()
                val decoded = ArrayList<EndingTexture>(endingPaths.size)
                for ((index, path) in endingPaths.withIndex()) {
                    val key = endingKeys[index]
                    var texture = shared[key]
                    if (texture == null) {
                        // Bound each decode too; trim immediately, before loading the next image.
                        if ((endingUniquePixels[key] ?: 0L) > 64_000_000L) break
                        val original = decodeSkinFile(path, BitmapFactory.Options().apply { inScaled = false }) ?: break
                        val trimmed = trimEndingTexture(original)
                        endingPixels += trimmed.bitmap.width.toLong() * trimmed.bitmap.height
                        shared[key] = trimmed
                        if (endingPixels > 64_000_000L) break
                        trimmed.bitmap.prepareToDraw()
                        texture = trimmed
                    }
                    decoded += texture
                }
                if (endingPaths.isNotEmpty() && decoded.size == endingPaths.size) {
                    endingTextures = decoded.toTypedArray()
                    gpuEndingEnabled = true
                } else shared.values.forEach { recycleSkinBitmap(it.bitmap) }
                if (BuildConfig.DEBUG) android.util.Log.i("TjaEndingGPU", "prepared textures=${endingTextures.size} uniqueTextures=${shared.size} sourcePixels=$endingSourcePixels pixels=$endingPixels enabled=$gpuEndingEnabled")
                // Rust resolves the selected Global/HitSounds bank, with legacy skin fallback.
                val don = donPath?.let(::readOrNull) ?: ByteArray(0)
                val kat = katPath?.let(::readOrNull) ?: ByteArray(0)
                android.util.Log.i(
                    "TjaSlice",
                    "inputBytes audio=${audio.size} don=${don.size} kat=${kat.size}",
                )
                if (BuildConfig.DEBUG) android.util.Log.i("TjaSkin", "screen=game id=${NativeSkin.selectedId(this)} path=$skinDir hitSound=${NativeContent.selected(NativeContent.root(this), "HitSounds", File(skinDir))}")
                fun decode(relativePath: String) = loadSkinBitmap(skinDir, relativePath)
                val notesPack = NativePlayerPreferences.notesPack(this)
                hitExplosionBitmap = NativeBridge.nativeHitEffectPath(skinDir, notesPack, 0)?.let(::loadSkinBitmapPath)
                hitExplosionBigBitmap = NativeBridge.nativeHitEffectPath(skinDir, notesPack, 1)?.let(::loadSkinBitmapPath)
                gogoFireBitmap = decode("Graphics/5_Game/10_Effects/Fire.png")
                gaugeSoulFireBitmap = decode("Graphics/5_Game/7_Gauge/Fire.png")
                gaugeRainbowBitmaps = (0 until 128).asSequence()
                    .map { File(skinDir, "Graphics/5_Game/7_Gauge/Rainbow/$it.png") }
                    .takeWhile { it.isFile }.mapNotNull { decode(it.relativeTo(File(skinDir)).invariantSeparatorsPath) }.toList().toTypedArray()
                gaugeLineBitmap = decode("Graphics/5_Game/7_Gauge/1P_Line.png")
                gogoSplashBitmap = decode("Graphics/5_Game/10_Effects/GoGoSplash.png")
                scoreRankPopupBitmap = decode("Graphics/5_Game/ScoreRank.png")
                hitFaceBitmaps = arrayOf("Great", "Great_Big", "Good", "Good_Big").flatMap { kind ->
                    (0..14).map { tick -> decode("Graphics/5_Game/10_Effects/Hit/$kind/$tick.png") }
                }.toTypedArray()
                rollFrameBitmap = decode("Graphics/5_Game/11_Balloon/Roll.png")
                fireworksBitmap = NativeBridge.nativeHitEffectPath(skinDir, notesPack, 2)?.let(::loadSkinBitmapPath)
                balloonRainbowBitmap = decode("Graphics/5_Game/10_Effects/Rainbow.png")
                balloonFrameBitmap = decode("Graphics/5_Game/11_Balloon/Balloon.png")
                rollNumberBitmap = decode("Graphics/5_Game/11_Balloon/Number_Roll.png")
                balloonPuchiBitmap = NativeBridge.nativePuchiPath(skinDir)?.let { decodeSkinFile(it) }
                fuseBalloonFrameBitmap = decode("Graphics/5_Game/11_Balloon/Fuseroll/Fuse.png")
                fuseBalloonNumberBitmap = decode("Graphics/5_Game/11_Balloon/Fuseroll/Number_Fuse.png")
                kusudamaNumberBitmap = decode("Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png")
                val characterRoot = checkNotNull(NativeBridge.nativeCharacterRelativeDirectory(skinDir)) {
                    "Cannot resolve character assets from skin configuration"
                }
                balloonBreakingBitmaps = Array(6) { decode("Graphics/5_Game/11_Balloon/Breaking_$it.png") }
                balloonCharaBitmaps = arrayOf("Balloon_Breaking","Balloon_Broke","Balloon_Miss").flatMap { kind ->
                    (0 until 128).map { tick ->
                        val path = "$characterRoot/$kind/$tick.png"
                        if (File(skinDir,path).isFile) decode(path) else null
                    }
                }.toTypedArray()
                kusudamaCharaBitmaps = arrayOf("Kusudama_Breaking", "Kusudama_Broke", "Kusudama_Miss", "Kusudama_Idle").flatMap { kind ->
                    (0 until 128).map { tick ->
                        val path = "$characterRoot/$kind/$tick.png"
                        if (File(skinDir, path).isFile) decode(path) else null
                    }
                }.toTypedArray()
                // The native renderer assembles modern split note packs in memory.
                // A legacy on-disk atlas must not be used for that different layout.
                notesBitmap = if (File(skinDir, "Graphics/5_Game/Notes Skin (Taiko)").isDirectory) null else runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/Notes.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                senoteBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/SENotes.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                senoteExtensionBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/SENotes_Extension.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                soulExplosionBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/7_Gauge/1P_Explosion.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                chipEffectBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/ChipEffect.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                laneFlashBitmaps = arrayOf("Red", "Blue", "Yellow").map { name ->
                    decode("Graphics/5_Game/12_Lane/$name.png")
                }.toTypedArray()
                gogoLaneBitmap = runCatching {
                    decodeSkinFile(
                        File(skinDir, "Graphics/5_Game/12_Lane/Background_GoGo.png").absolutePath,
                        BitmapFactory.Options().apply {
                            inScaled = false
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        },
                    )
                }.getOrNull()?.apply { prepareToDraw() }
                laneFrameBitmap = (if (trainingEnabled) decode("Graphics/5_Game/6_Taiko/Tokkun_Frame.png") else null) ?: (if (courseIndex == 6) decode("Graphics/5_Game/6_Taiko/Tower_Frame.png") else null)
                    ?: decode("Graphics/5_Game/6_Taiko/1P_Frame.png")
                laneMainBitmap = decode("Graphics/5_Game/12_Lane/Background_Main.png") ?: gogoLaneBitmap
                laneSubBitmap = decode("Graphics/5_Game/12_Lane/Background_Sub.png")
                branchBitmaps = arrayOf("Base_Normal", "Base_Expert", "Base_Master", "Text_Normal", "Text_Expert", "Text_Master")
                    .map { decode("Graphics/5_Game/12_Lane/$it.png") }.toTypedArray()
                compatibilityBitmaps = arrayOf("Bar_Branch", "6_Taiko/LevelUp", "6_Taiko/LevelDown", "7_Gauge/Norma_Base", "7_Gauge/Killzone", "10_Effects/Hit/Bomb")
                    .map { decode("Graphics/5_Game/$it.png") }.toTypedArray() + arrayOf<Bitmap?>(null, null, decode("Graphics/5_Game/11_Balloon/Combo_1P.png"), decode("Graphics/5_Game/11_Balloon/Number_Combo.png"))
                gaugeBaseBitmap = decode("Graphics/5_Game/7_Gauge/1P_Base.png")
                gaugeFillBitmap = decode("Graphics/5_Game/7_Gauge/1P.png")
                gaugeClearBitmap = decode("Graphics/5_Game/7_Gauge/Clear.png")
                gaugeSoulBitmap = decode("Graphics/5_Game/7_Gauge/Soul.png")
                taikoDonFlashBitmap = decode("Graphics/5_Game/6_Taiko/Don.png")
                taikoKaFlashBitmap = decode("Graphics/5_Game/6_Taiko/Ka.png")
                scoreBitmap = decode("Graphics/5_Game/6_Taiko/Score.png")
                scoreAddBitmap = decode("Graphics/5_Game/6_Taiko/Score_1P.png")
                comboBitmap = decode("Graphics/5_Game/6_Taiko/Combo.png")
                comboBigBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Big.png")
                comboMidiumBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Midium.png")
                comboHugeBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Huge.png")
                comboTextBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Text.png")
                comboGuide0Bitmap = decode("Graphics/5_Game/6_Taiko/Combo_Guide0.png")
                comboGuide1Bitmap = decode("Graphics/5_Game/6_Taiko/Combo_Guide1.png")
                comboGuide2Bitmap = decode("Graphics/5_Game/6_Taiko/Combo_Guide2.png")
                comboEffectBitmap = decode("Graphics/5_Game/6_Taiko/Combo_Effect.png")
                judgePopupBitmap = decode("Graphics/5_Game/Judge.png")
                mineBitmap = decode("Graphics/5_Game/Mine.png")
                swapBitmap = decode("Graphics/5_Game/Swap.png")
                adlibBitmap = decode("Graphics/5_Game/Adlib.png")
                kusudamaBitmap = decode("Graphics/5_Game/Kusu.png")
                fuseRollBitmap = decode("Graphics/5_Game/FuseRoll.png")
                barBitmap = decode("Graphics/5_Game/Bar.png")
                fifoFadeBitmap = decode("Graphics/4_SongLoading/Fade.png")
                fifoBgBitmap = decode("Graphics/4_SongLoading/Bg.png")
                fifoBgWaitBitmap = decode("Graphics/4_SongLoading/Bg_Wait.png")
                fifoPlateBitmap = decode("Graphics/4_SongLoading/Plate.png")
                fifoCharaBitmap = decode("Graphics/4_SongLoading/Chara.png")
                if (BuildConfig.DEBUG) {
                    android.util.Log.i(
                        "TjaNoteCanvas",
                        "notes=${notesBitmap?.width ?: 0}x${notesBitmap?.height ?: 0} spriteStride=$noteSpriteStride " +
                            "senotes=${senoteBitmap?.width ?: 0}x${senoteBitmap?.height ?: 0} " +
                            "extension=${senoteExtensionBitmap?.width ?: 0}x${senoteExtensionBitmap?.height ?: 0} " +
                            "explosion=${soulExplosionBitmap?.width ?: 0}x${soulExplosionBitmap?.height ?: 0} " +
                            "chip=${chipEffectBitmap?.width ?: 0}x${chipEffectBitmap?.height ?: 0} " +
                            "gogo=${gogoLaneBitmap?.width ?: 0}x${gogoLaneBitmap?.height ?: 0} " +
                            "gauge=${gaugeBaseBitmap?.width ?: 0}x${gaugeBaseBitmap?.height ?: 0}/" +
                            "${gaugeFillBitmap?.width ?: 0}x${gaugeFillBitmap?.height ?: 0} " +
                            "score=${scoreBitmap?.width ?: 0}x${scoreBitmap?.height ?: 0} " +
                            "combo=${comboBitmap?.width ?: 0}x${comboBitmap?.height ?: 0} " +
                            "judge=${judgePopupBitmap?.width ?: 0}x${judgePopupBitmap?.height ?: 0}",
                    )
                }
                val baseLayout = File(skinDir, "TjaPocketGameplay.ini")
                    .takeIf { it.isFile }?.readText().orEmpty()
                val overlay = File(skinDir, "TjaPocketConfig.ini").takeIf { it.isFile }
                    ?.runCatching { readText() }?.getOrNull().orEmpty()
                sessionNoteOffsetMs = NativePlayerPreferences.noteOffset(this)
                layout = (if (overlay.isBlank()) baseLayout else "$baseLayout\n$overlay") + (if (trainingEnabled) "\ntraining_mode=1\n" else "") + NativePlayerPreferences.layoutSettings(this, sessionNoteOffsetMs) + (chartPath?.let { "\nchart_path=$it\n" } ?: "") + (intent.getStringExtra("songRoot")?.let { "\nsong_root=$it\n" } ?: "") + "\nnotes_pack=${NativePlayerPreferences.notesPack(this)}\njudges_pack=${NativePlayerPreferences.judgesPack(this)}" + (debugBackgroundPreset?.let { "\ndebug_background_preset=$it" } ?: "") + (if (debugFreezeChartMs > 0.0) "\ndebug_seed=0" else "") + (if (intent.hasExtra("rollsPerSec")) "\nuser_rolls_per_sec=${NativePlayerPreferences.checkedPerSec(intent.getIntExtra("rollsPerSec", 0))}" else "") + (if (intent.hasExtra("balloonHitsPerSec")) "\nuser_balloon_hits_per_sec=${NativePlayerPreferences.checkedPerSec(intent.getIntExtra("balloonHitsPerSec", 0))}" else "")
                if (trainingEnabled && chartPath != null) {
                    NativeTrainingMarkers.load(File(chartPath)).forEach { (course, markers) ->
                        layout += "\ntraining_bookmarks_$course=${markers.joinToString(",")}\n"
                    }
                }
                sessionLeadInMs = leadIn
                android.util.Log.i("TjaSlice", "courseIndex=$courseIndex")
                NativeBridge.nativeSetDebugLog(BuildConfig.DEBUG)
                if (failure == null) createdHandle = NativeBridge.nativeCreateSession(
                    chart,
                    layout,
                    audio,
                    don,
                    kat,
                    skinDir,
                    autoPlay,
                    leadIn,
                    courseIndex,
                    PlayOptionPreferences.options(this, autoPlay),
                    getSystemService(AudioManager::class.java)
                        ?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)
                        ?.toIntOrNull()
                        ?.takeIf { it in 8000..192000 } ?: 48000,
                )
                // a built dan is no chart on disk: its records and previous dan status are not kept (CStageResult.cs:998)
                if (courseIndex == 5 && chartPath != null && chartPath != DAN_BUILDER_CHART_PATH) {
                    NativeBridge.nativeSetDanChart(createdHandle, chartPath)
                    NativeBridge.nativeSetPreviousDanStatus(
                        createdHandle,
                        NativeGameActivity.danBestStatus(this, chartPath, courseIndex),
                    )
                }
                compatibilityBitmaps[6] = NativeBridge.nativeRunnerPath(createdHandle)?.let { decode(it) }
                drumAudio = NativeDrumAudio.prepare(createdHandle)
                NativeBridge.nativeUnsupportedCommands(createdHandle)
                    ?.takeIf { it.isNotBlank() }
                    ?.let { commands ->
                        android.util.Log.w("TjaCompatibility", "OpenTaiko effects not implemented: $commands")
                    }
                // Warm the result scene's glyph caches while the loading scene
                // is still up; otherwise the ending→result swap hitches on
                // first-use rasterization.
                runCatching {
                    val metrics = resources.displayMetrics
                    val (warmWidth, warmHeight) = viewportRenderResolution(
                        configuredRenderWidth,
                        configuredRenderHeight,
                        metrics.widthPixels,
                        metrics.heightPixels,
                    )
                    NativeBridge.nativePrewarmResult(createdHandle, warmWidth, warmHeight)
                }
                val backgroundPaths = NativeBridge.nativeBackgroundSpritePaths(createdHandle).orEmpty()
                val displaySettings = FloatArray(6)
                NativeBridge.nativeGameplayDisplaySettings(createdHandle, displaySettings)
                val logicalWidth = displaySettings[0].takeIf { it.isFinite() && it > 0f } ?: resolutionX
                val logicalHeight = displaySettings[1].takeIf { it.isFinite() && it > 0f } ?: resolutionY
                backgroundSpriteBitmaps = loadBackgroundSpriteBitmaps(
                    skinDir,
                    backgroundPaths,
                    renderWidth,
                    renderHeight,
                    logicalWidth,
                    logicalHeight,
                )
                android.util.Log.i(
                    "TjaSlice",
                    "sessionHandle=$createdHandle surfaceValid=${surface.holder.surface.isValid}",
                )
                if (BuildConfig.DEBUG) {
                    android.util.Log.i(
                        "TjaGameLoad",
                        "ready chart=${chartPath?.let { File(it).name } ?: "bench.tja"} " +
                            "audioBytes=${audio.size} loadMs=${(System.nanoTime() - loadStartNs) / 1_000_000L}",
                    )
                }
            } catch (error: Exception) {
                failure = error
            }

            mainHandler.post {
                try {
                    when {
                        activityDestroyed || isFinishing -> Unit
                        failure != null -> {
                            android.util.Log.e("TjaSlice", "session initialization failed", failure)
                            android.widget.Toast.makeText(
                                this,
                                "譜面を読み込めませんでした",
                                android.widget.Toast.LENGTH_LONG,
                            ).show()
                            NativeWindow.finishWithoutTransition(this)
                        }
                        createdHandle == 0L -> {
                            // The native parser message is a developer detail: it goes to the log, the player gets the action.
                            android.util.Log.e(
                                "TjaSlice",
                                "session initialization returned no session: ${NativeBridge.nativeSessionError()}",
                            )
                            if (BuildConfig.DEBUG) android.util.Log.e("TjaSlice", "session reason: ${NativeBridge.nativeSessionReason()}")
                            android.widget.Toast.makeText(
                                this,
                                "譜面を読み込めませんでした",
                                android.widget.Toast.LENGTH_LONG,
                            ).show()
                            NativeWindow.finishWithoutTransition(this)
                        }
                        else -> {
                            handle = createdHandle
                            applyDebugSceneClock(createdHandle)
                            if (trainingEnabled && chartPath != null) {
                                val actualCourse = runCatching {
                                    org.json.JSONObject(NativeBridge.nativeTrainingState(handle)).optInt("course", courseIndex)
                                }.getOrDefault(courseIndex)
                                pendingTrainingResumeMs = runCatching {
                                    NativeTrainingMarkers.loadResume(File(chartPath), actualCourse)
                                }.getOrNull()?.takeIf { it > 0.0 }
                            }
                            applyRenderSize(layout)
                            gameplayBackgroundColor=NativeBridge.nativeBackgroundColor(handle)
                            applyGameplayDisplaySettings(handle)
                            if (debugCleanCapture) {
                                configuredRenderWidth = resolutionX.toInt()
                                configuredRenderHeight = resolutionY.toInt()
                            }
                            stageHost.setDesignResolution(resolutionX.toInt(), resolutionY.toInt())
                            // Keep the lower drum visible as the stage changes.
                            touchDrum?.outlineOnly = false
                            touchDrum?.visibility = android.view.View.VISIBLE
                            pauseButton?.visibility = if (loadingTransitionView == null) {
                                android.view.View.VISIBLE
                            } else android.view.View.INVISIBLE
                            accepted.set(true)
                            warmGameplayGpu { startWhenDisplayReady() }
                        }
                    }
                } finally {
                    initialized.countDown()
                }
            }
            initialized.await()
            if (!accepted.get()) {
                if (createdHandle != 0L) NativeBridge.nativeDestroy(createdHandle)
                recycleUnstartedGameBitmaps()
            }
        }
    }

    /** Compile texture/opacity/blend pipelines on the real window before its audio clock starts. */
internal fun NativeGameActivity.warmGameplayGpu(ready: () -> Unit) {
        gpuWarmupPending = true
        val warmup = object : android.view.View(this) {
            private val paint = Paint(Paint.FILTER_BITMAP_FLAG)
            private val source = Rect()
            private val destination = RectF()
            private var submitted = false
            override fun onDraw(canvas: android.graphics.Canvas) {
                if (submitted) return
                submitted = true
                // A tiny loading-screen tile is intentional: alpha=0 or a covered
                // display list can be culled and would never compile the pipeline.
                for (texture in endingTextures.distinctBy { it.bitmap }) {
                    source.set(0, 0, texture.bitmap.width, texture.bitmap.height)
                    destination.set(0f, 0f, 2f, 2f)
                    for (alpha in intArrayOf(255, 128)) {
                        paint.alpha = alpha
                        canvas.drawBitmap(texture.bitmap, source, destination, paint)
                    }
                }
                notesBitmap?.let { bitmap ->
                    source.set(0, 0, bitmap.width, bitmap.height)
                    destination.set(0f, 0f, 2f, 2f)
                    for (mode in spriteBlendXferModes) {
                        paint.xfermode = mode
                        paint.alpha = 128
                        canvas.drawBitmap(bitmap, source, destination, paint)
                    }
                }
                paint.xfermode = null
                NativeWindow.afterFrameCommit(this) {
                    (parent as? ViewGroup)?.removeView(this)
                    gpuWarmupPending = false
                    if (!activityDestroyed && !isFinishing) ready()
                }
            }
        }
        root.addView(warmup, android.widget.FrameLayout.LayoutParams(2, 2))
    }

internal fun NativeGameActivity.recycleUnstartedGameBitmaps() {
        drumAudio?.close()
        drumAudio = null
        listOfNotNull(
            notesBitmap,
            senoteBitmap,
            senoteExtensionBitmap,
            soulExplosionBitmap,
            hitExplosionBitmap,
            hitExplosionBigBitmap,
            gogoFireBitmap,
            gaugeSoulFireBitmap,
            gaugeLineBitmap,
            gogoSplashBitmap,
            scoreRankPopupBitmap,
            chipEffectBitmap,
            gogoLaneBitmap,
            laneFrameBitmap,
            laneMainBitmap,
            laneSubBitmap,
            gaugeBaseBitmap,
            gaugeFillBitmap,
            gaugeClearBitmap,
            gaugeSoulBitmap,
            taikoDonFlashBitmap,
            taikoKaFlashBitmap,
            scoreBitmap,
            scoreAddBitmap,
            comboBitmap,
            comboBigBitmap,
            comboMidiumBitmap,
            comboHugeBitmap,
            comboTextBitmap,
            comboGuide0Bitmap,
            comboGuide1Bitmap,
            comboGuide2Bitmap,
            comboEffectBitmap,
            judgePopupBitmap,
            mineBitmap,
            swapBitmap,
            adlibBitmap,
            kusudamaBitmap,
            fuseRollBitmap,
            barBitmap,
            fuseBalloonFrameBitmap,
            fuseBalloonNumberBitmap,
            kusudamaNumberBitmap,
            balloonPuchiBitmap,
        ).forEach { recycleSkinBitmap(it) }
        gaugeRainbowBitmaps.forEach { recycleSkinBitmap(it) }
        gaugeRainbowBitmaps = emptyArray()
        compatibilityBitmaps.forEach { it?.let(::recycleSkinBitmap) }
        compatibilityBitmaps = emptyArray()
        branchBitmaps.forEach { it?.let(::recycleSkinBitmap) }
        branchBitmaps = emptyArray()
        endingTextures.forEach { if (!it.bitmap.isRecycled) recycleSkinBitmap(it.bitmap) }
        endingTextures = emptyArray()
        backgroundSpriteBitmaps.forEach { bitmap -> bitmap?.let(::recycleSkinBitmap) }
        backgroundSpriteBitmaps = emptyArray()
        backgroundSpriteSourceScaleX = FloatArray(0)
        backgroundSpriteSourceScaleY = FloatArray(0)
        hitFaceBitmaps.forEach { bitmap -> bitmap?.let(::recycleSkinBitmap) }
        hitFaceBitmaps = emptyArray()
        balloonCharaBitmaps.forEach { bitmap -> bitmap?.let(::recycleSkinBitmap) }
        balloonCharaBitmaps = emptyArray()
        laneFlashBitmaps.forEach { bitmap -> bitmap?.let(::recycleSkinBitmap) }
        laneFlashBitmaps = emptyArray()
        kusudamaCharaBitmaps.forEach { bitmap -> bitmap?.let(::recycleSkinBitmap) }
        kusudamaCharaBitmaps = emptyArray()
    }
