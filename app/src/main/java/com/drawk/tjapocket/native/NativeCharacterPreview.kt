package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import java.io.File
import java.util.Locale
import java.util.concurrent.Executors

/** Plays character and puchi frames with the same motion order and beat timing as the game. */
internal object NativeCharacterPreview {
    private const val BPM = 120.0
    private const val MAX_DECODED_BYTES = 32 * 1024 * 1024L

    fun showCharacter(activity: Activity, directory: File, title: String) {
        PreviewDialog(activity, title, directory, false).show()
    }

    fun showPuchi(activity: Activity, file: File, title: String) {
        PreviewDialog(activity, title, file, true).show()
    }

    private data class State(
        val key: String,
        val label: String,
        val frames: List<File>,
        val motion: List<Int>,
        val beat: Float,
        val oneShot: Boolean,
        val next: String?,
    )

    private class Playback(
        val frames: List<Bitmap?>,
        val crop: Rect,
        val frameDurationMs: Double,
        val loop: Boolean,
        val next: String?,
        val sineFraction: Float = 0f,
        val sinePeriodMs: Double = 0.0,
    ) {
        fun recycle() {
            frames.filterNotNull().distinct().forEach {it.recycle()}
        }
    }

    private class AnimationView(context: android.content.Context) : View(context) {
        var playback: Playback? = null
        var onFinished: (() -> Unit)? = null
        private var startedNanos = 0L
        private var finished = false
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {isFilterBitmap = true}
        private val destination = RectF()

        init {setBackground(NativeChrome.rounded(context, 0xFFF7FAFB.toInt(), 12))}

        fun play(value: Playback) {
            playback?.recycle()
            playback = value
            startedNanos = System.nanoTime()
            finished = false
            invalidate()
        }

        fun stop() {
            playback?.recycle()
            playback = null
        }

        override fun onDraw(canvas: Canvas) {
            val playing = playback ?: return
            val frames = playing.frames
            if (frames.isEmpty()) return
            val elapsed = (System.nanoTime() - startedNanos) / 1_000_000.0
            val cycle = (playing.frameDurationMs * frames.size).coerceAtLeast(1.0)
            val progress = if (playing.loop) (elapsed / cycle).rem(1.0) else (elapsed / cycle).coerceIn(0.0, 1.0)
            val index = (progress * frames.size).toInt().coerceIn(0, frames.lastIndex)
            val bitmap = frames[index]
            val crop = playing.crop
            if (bitmap != null && !bitmap.isRecycled && crop.width() > 0 && crop.height() > 0) {
                val padding = NativeChrome.dp(context, 12).toFloat()
                val availableW = (width - padding * 2).coerceAtLeast(1f)
                val availableH = (height - padding * 2).coerceAtLeast(1f)
                val scale = minOf(availableW / crop.width(), availableH / crop.height())
                val drawW = crop.width() * scale
                val drawH = crop.height() * scale
                val left = (width - drawW) / 2f
                val top = (height - drawH) / 2f +
                    if (playing.sinePeriodMs > 0.0) {
                        (Math.sin(elapsed / playing.sinePeriodMs * Math.PI * 2.0) * playing.sineFraction * drawH).toFloat()
                    } else 0f
                destination.set(left, top, left + drawW, top + drawH)
                canvas.drawBitmap(bitmap, crop, destination, paint)
            }
            if (!playing.loop && !finished && elapsed >= cycle) {
                finished = true
                post { onFinished?.invoke() }
            }
            postInvalidateOnAnimation()
        }
    }

    private class PreviewDialog(
        private val activity: Activity,
        private val title: String,
        private val source: File,
        private val puchi: Boolean,
    ) {
        private val executor = Executors.newSingleThreadExecutor {job->Thread(job, "TjaCharacterPreview").apply {isDaemon = true}}
        private val animationView = AnimationView(activity)
        private val loading = NativeChrome.label(activity, "読み込み中", 14f, NativeChrome.MUTED).apply {gravity = Gravity.CENTER}
        private val chips = LinearLayout(activity).apply {orientation = LinearLayout.HORIZONTAL}
        private val chipScroll = HorizontalScrollView(activity).apply {
            isHorizontalScrollBarEnabled = false
            addView(chips)
        }
        private val chipViews = LinkedHashMap<String, TextView>()
        private var dialog: AlertDialog? = null
        private var states = emptyList<State>()
        private var stateByKey = emptyMap<String, State>()
        private var defaultKey: String? = null
        private var generation = 0
        private var dismissed = false

        fun show() {
            val screen = activity.resources.displayMetrics
            val previewHeight = minOf(NativeChrome.dp(activity, 300), (screen.heightPixels * 0.42).toInt())
            val body = LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(NativeChrome.dp(activity, 16), NativeChrome.dp(activity, 8), NativeChrome.dp(activity, 16), NativeChrome.dp(activity, 8))
                addView(FrameLayout(activity).apply {
                    addView(animationView, FrameLayout.LayoutParams(-1, -1))
                    addView(loading, FrameLayout.LayoutParams(-1, -1))
                }, LinearLayout.LayoutParams(-1, previewHeight))
                if (!puchi) addView(chipScroll, LinearLayout.LayoutParams(-1, NativeChrome.dp(activity, 52)).apply {
                    topMargin = NativeChrome.dp(activity, 8)
                })
            }
            dialog = NativeDialogBuilder(activity)
                .setCustomTitle(NativeChrome.label(activity, title, 18f, NativeChrome.INK).apply {
                    setPadding(NativeChrome.dp(activity, 24), NativeChrome.dp(activity, 8), NativeChrome.dp(activity, 24), NativeChrome.dp(activity, 4))
                })
                .setView(body)
                .setNegativeButton("閉じる", null)
                .create()
            dialog?.setOnDismissListener {close()}
            animationView.onFinished = {
                val requested = currentState()?.next
                val next = requested?.takeIf {stateByKey.containsKey(it)} ?: defaultKey
                if (next != null && !dismissed) play(next)
            }
            dialog?.show()
            dialog?.window?.setLayout(
                minOf(screen.widthPixels - NativeChrome.dp(activity, 24), NativeChrome.dp(activity, 1100)).coerceAtLeast(NativeChrome.dp(activity, 320)),
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
            if (puchi) loadPuchi() else loadStates()
        }

        private fun currentState() = stateByKey[chipViews.entries.firstOrNull {it.value.isSelected}?.key]

        private fun loadStates() {
            val generation = ++this.generation
            loading.text = NativeLanguage.text(activity, "読み込み中")
            loading.visibility = View.VISIBLE
            executor.execute {
                val result = runCatching {characterStates(source)}
                activity.runOnUiThread {
                    if (dismissed || generation != this.generation) return@runOnUiThread
                    result.fold(onSuccess = {loaded->
                        states = loaded
                        stateByKey = loaded.associateBy {it.key}
                        defaultKey = loaded.firstOrNull {it.key == "Normal"}?.key
                            ?: loaded.firstOrNull {!it.oneShot}?.key
                            ?: loaded.firstOrNull()?.key
                        buildChips()
                        val first = defaultKey
                        if (first == null) {
                            loading.text = NativeLanguage.text(activity, "動作を読み込めません")
                        } else play(first)
                    }, onFailure = {
                        loading.text = NativeLanguage.text(activity, "動作を読み込めません")
                        android.util.Log.e("TjaCharacterPreview", "Cannot read character states", it)
                    })
                }
            }
        }

        private fun buildChips() {
            chips.removeAllViews()
            chipViews.clear()
            chipScroll.visibility = if (states.size <= 1) View.GONE else View.VISIBLE
            states.forEach {state->
                val chip = NativeChrome.label(activity, state.label, 12f, NativeChrome.INK).apply {
                    gravity = Gravity.CENTER
                    setPadding(NativeChrome.dp(activity, 12), 0, NativeChrome.dp(activity, 12), 0)
                    minHeight = NativeChrome.dp(activity, 44)
                    isFocusable = true
                    setOnClickListener {play(state.key)}
                }
                chipViews[state.key] = chip
                chips.addView(chip, LinearLayout.LayoutParams(-2, NativeChrome.dp(activity, 44)).apply {
                    marginEnd = NativeChrome.dp(activity, 6)
                })
            }
        }

        private fun markSelected(key: String) {
            chipViews.forEach {(chipKey, chip)->
                chip.isSelected = chipKey == key
                chip.setTextColor(if (chipKey == key) Color.WHITE else NativeChrome.INK)
                chip.background = NativeChrome.interactive(activity, if (chipKey == key) NativeChrome.ACCENT else Color.TRANSPARENT, 8)
            }
        }

        private fun play(key: String) {
            val state = stateByKey[key] ?: return
            markSelected(key)
            val generation = ++this.generation
            loading.text = NativeLanguage.text(activity, "読み込み中")
            loading.visibility = View.VISIBLE
            animationView.visibility = View.INVISIBLE
            executor.execute {
                val result = runCatching {loadCharacterPlayback(state)}
                activity.runOnUiThread {
                    if (dismissed || generation != this.generation) {
                        result.getOrNull()?.recycle()
                        return@runOnUiThread
                    }
                    result.fold(onSuccess = {playback->
                        loading.visibility = View.GONE
                        animationView.visibility = View.VISIBLE
                        animationView.play(playback)
                    }, onFailure = {
                        loading.text = NativeLanguage.text(activity, "動作を読み込めません")
                        animationView.visibility = View.INVISIBLE
                        android.util.Log.e("TjaCharacterPreview", "Cannot play ${state.key}", it)
                    })
                }
            }
        }

        private fun loadPuchi() {
            val generation = ++this.generation
            loading.text = NativeLanguage.text(activity, "読み込み中")
            loading.visibility = View.VISIBLE
            executor.execute {
                val result = runCatching {loadPuchiPlayback(source)}
                activity.runOnUiThread {
                    if (dismissed || generation != this.generation) {
                        result.getOrNull()?.recycle()
                        return@runOnUiThread
                    }
                    result.fold(onSuccess = {playback->
                        if (playback == null) {
                            loading.text = NativeLanguage.text(activity, "動作を読み込めません")
                        } else {
                            loading.visibility = View.GONE
                            animationView.visibility = View.VISIBLE
                            animationView.play(playback)
                        }
                    }, onFailure = {
                        loading.text = NativeLanguage.text(activity, "動作を読み込めません")
                        android.util.Log.e("TjaCharacterPreview", "Cannot play puchi", it)
                    })
                }
            }
        }

        private fun close() {
            dismissed = true
            generation++
            executor.shutdownNow()
            animationView.stop()
        }
    }

    private fun characterStates(directory: File): List<State> {
        require(directory.isDirectory) {"キャラクターが見つかりません"}
        val config = readCharacterConfig(directory)
        val folders = directory.listFiles().orEmpty().filter {it.isDirectory}.associateBy {it.name.lowercase(Locale.ROOT)}
        val known = LinkedHashMap<String, State>()
        fun folder(vararg names: String) = names.firstNotNullOfOrNull {folders[it.lowercase(Locale.ROOT)]}
        fun add(key: String, label: String, folderNames: List<String>, motionKeys: List<String>,
                beatKeys: List<String>, beat: Float, oneShot: Boolean = false, next: String? = null) {
            val folder = folder(*folderNames.toTypedArray()) ?: return
            val frames = numberedFrames(folder)
            if (frames.isEmpty()) return
            val motion = motionKeys.firstNotNullOfOrNull {parseInts(config[it])}
                ?.filter {it in frames.indices}
                ?.takeIf {it.isNotEmpty()}
                ?: frames.indices.toList()
            val timing = beatKeys.firstNotNullOfOrNull {config[it]?.toFloatOrNull()} ?: beat
            known[key] = State(key, label, frames, motion, if (timing > 0f) timing else 1f, oneShot, next)
        }
        add("Normal", "通常", listOf("Normal"), listOf("Game_Chara_Motion_Normal"), listOf("Game_Chara_Beat_Normal"), 1f)
        add("GoGo", "ゴーゴー", listOf("GoGo"), listOf("Game_Chara_Motion_GoGo"), listOf("Game_Chara_Beat_GoGo"), 2f)
        add("Clear", "クリア", listOf("Clear"), listOf("Game_Chara_Motion_Clear"), listOf("Game_Chara_Beat_Clear"), 2f)
        add("GoGo_Max", "ゴーゴーMAX", listOf("GoGo_Max"), listOf("Game_Chara_Motion_GoGo_Max", "Game_Chara_Motion_GoGoMax"),
            listOf("Game_Chara_Beat_GoGoMax", "Game_Chara_Beat_GoGo_Max"), 2f)
        add("Clear_Max", "クリアMAX", listOf("Clear_Max"), listOf("Game_Chara_Motion_ClearMax", "Game_Chara_Motion_Clear_Max"),
            listOf("Game_Chara_Beat_ClearMax", "Game_Chara_Beat_Clear_Max"), 1.5f)
        add("GoGoStart", "ゴーゴー開始", listOf("GoGoStart"), listOf("Game_Chara_Motion_GoGoStart"),
            listOf("Game_Chara_Beat_GoGoStart"), 1.5f, true, "GoGo")
        add("GoGoStart_Max", "ゴーゴーMAX開始", listOf("GoGoStart_Max"),
            listOf("Game_Chara_Motion_GoGoStart_Max", "Game_Chara_Motion_GoGoStartMax"),
            listOf("Game_Chara_Beat_GoGoStartMax", "Game_Chara_Beat_GoGoStart_Max"), 1.5f, true, "GoGo_Max")
        add("GoGoStart_Clear", "クリア開始", listOf("GoGoStart_Clear", "GoGoStartClear"),
            listOf("Game_Chara_Motion_GoGoStart_Clear", "Game_Chara_Motion_GoGoStartClear"),
            listOf("Game_Chara_Beat_GoGoStartClear", "Game_Chara_Beat_GoGoStart_Clear"), 1.5f, true, "Clear")
        add("Miss", "ミス", listOf("Miss"), listOf("Game_Chara_Motion_Miss"), listOf("Game_Chara_Beat_Miss"), 1f)
        add("MissDown", "ミスダウン", listOf("MissDown"), listOf("Game_Chara_Motion_MissDown"),
            listOf("Game_Chara_Beat_MissDown"), 1f)
        add("Clearin", "クリアイン", listOf("Clearin"), listOf("Game_Chara_Motion_ClearIn"),
            listOf("Game_Chara_Beat_ClearIn"), 1.5f, true, "Clear")
        add("Soulin", "魂イン", listOf("Soulin", "SoulIn"), listOf("Game_Chara_Motion_SoulIn"),
            listOf("Game_Chara_Beat_SoulIn"), 1.5f, true, "Normal")
        add("Soulout", "魂アウト", listOf("Soulout", "SoulOut"), listOf("Game_Chara_Motion_SoulOut"),
            listOf("Game_Chara_Beat_SoulOut"), 1.5f, true, "Normal")
        add("Clearout", "クリアアウト", listOf("Clearout", "ClearOut"), listOf("Game_Chara_Motion_ClearOut"),
            listOf("Game_Chara_Beat_ClearOut"), 1.5f, true, "Normal")
        add("10Combo", "10コンボ", listOf("10combo", "10Combo"), listOf("Game_Chara_Motion_10Combo"),
            listOf("Game_Chara_Beat_10Combo"), 1.5f, true, "Normal")
        add("10Combo_Max", "10コンボMAX", listOf("10combo_Max", "10Combo_Max"),
            listOf("Game_Chara_Motion_10Combo_Max", "Game_Chara_Motion_10ComboMax"),
            listOf("Game_Chara_Beat_10ComboMax", "Game_Chara_Beat_10Combo_Max"), 1.5f, true, "Normal")
        add("MissIn", "ミスイン", listOf("MissIn"), listOf("Game_Chara_Motion_MissIn"),
            listOf("Game_Chara_Beat_MissIn"), 1.5f, true, "Miss")
        add("MissDownIn", "ミスダウンイン", listOf("MissDownIn"), listOf("Game_Chara_Motion_MissDownIn"),
            listOf("Game_Chara_Beat_MissDownIn"), 1.5f, true, "MissDown")
        add("Return", "復帰", listOf("Return"), listOf("Game_Chara_Motion_Return"),
            listOf("Game_Chara_Beat_Return"), 1.5f, true, "Normal")
        val used = known.values.map {it.frames.first().parentFile?.name?.lowercase(Locale.ROOT)}.toSet()
        folders.values.filter {it.name.lowercase(Locale.ROOT) !in used}.sortedBy {it.name}.forEach {folder->
            val frames = numberedFrames(folder)
            if (frames.isEmpty()) return@forEach
            val key = folder.name
            val motion = parseInts(config["Game_Chara_Motion_$key"])?.filter {it in frames.indices}?.takeIf {it.isNotEmpty()}
                ?: frames.indices.toList()
            val beat = config["Game_Chara_Beat_$key"]?.toFloatOrNull()?.takeIf {it > 0f} ?: 1.5f
            known[key] = State(key, key.replace('_', ' '), frames, motion, beat, false, "Normal")
        }
        return known.values.toList()
    }

    /**
     * The first frame the Normal (idle) animation plays in-game: the Normal folder's
     * numbered frames in numeric order, stepped by Game_Chara_Motion_Normal when the
     * character config lists one. Null when the pack has no Normal frames.
     */
    internal fun idleFrame(directory: File): File? {
        if (!directory.isDirectory) return null
        val folder = directory.listFiles().orEmpty().firstOrNull {
            it.isDirectory && it.name.equals("Normal", ignoreCase = true)
        } ?: return null
        val frames = numberedFrames(folder)
        if (frames.isEmpty()) return null
        val config = readCharacterConfig(directory)
        val motion = parseInts(config["Game_Chara_Motion_Normal"])
            ?.filter { it in frames.indices }?.takeIf { it.isNotEmpty() }
        return frames[motion?.first() ?: 0]
    }

    private fun loadCharacterPlayback(state: State): Playback {
        val bitmaps = decodeFrames(state.frames)
        val first = bitmaps.firstOrNull {it != null}
        val crop = alphaBounds(bitmaps) ?: Rect(0, 0, first?.width ?: 1, first?.height ?: 1)
        val cycleMs = (state.beat * 60_000.0 / BPM).coerceAtLeast(1.0)
        return Playback(
            frames = state.motion.map {bitmaps.getOrNull(it)},
            crop = crop,
            frameDurationMs = (cycleMs / state.motion.size).coerceAtLeast(1.0),
            loop = !state.oneShot,
            next = state.next,
        )
    }

    @Suppress("DEPRECATION")
    private fun loadPuchiPlayback(file: File): Playback? {
        val sheet = if (file.isFile) file else File(file, "Chara.png")
        if (!sheet.isFile) return null
        val bounds = BitmapFactory.Options().apply {inJustDecodeBounds = true}
        BitmapFactory.decodeFile(sheet.path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val config = LinkedHashMap<String, String>()
        findSkinRoot(file)?.let {config.putAll(readIni(File(it, "SkinConfig.ini")))}
        if (file.isDirectory) config.putAll(readIni(File(file, "PuchiConfig.txt")))
        val sheetValues = parseFloats(config["Game_PuchiChara"]) ?: listOf(256f, 256f, 2f)
        var cellW = sheetValues.getOrNull(0)?.toInt()?.coerceAtLeast(1) ?: 256
        var cellH = sheetValues.getOrNull(1)?.toInt()?.coerceAtLeast(1) ?: 256
        var count = sheetValues.getOrNull(2)?.toInt()?.coerceAtLeast(1) ?: 2
        if (file.isFile && bounds.outWidth < cellW * count) {
            count = 1; cellW = bounds.outWidth; cellH = bounds.outHeight
        }
        if (cellW <= 0 || cellH <= 0 || cellW * count > bounds.outWidth || cellH > bounds.outHeight) {
            count = 1; cellW = bounds.outWidth; cellH = bounds.outHeight
        }
        val cells = ArrayList<Bitmap>(count)
        val sample = puchiSample(cellW, cellH)
        val decoder = runCatching {
            if (android.os.Build.VERSION.SDK_INT >= 31) sheet.inputStream().use { BitmapRegionDecoder.newInstance(it, false) }
            else BitmapRegionDecoder.newInstance(sheet.path, false)
        }.getOrNull()
        if (decoder != null) {
            try {
                repeat(count) {index->
                    decoder.decodeRegion(Rect(index * cellW, 0, (index + 1) * cellW, cellH),
                        BitmapFactory.Options().apply {
                            inSampleSize = sample
                            inPreferredConfig = Bitmap.Config.ARGB_8888
                        })?.let {cells += it}
                }
            } finally {
                decoder.recycle()
            }
        }
        if (cells.isEmpty()) {
            val bitmap = BitmapFactory.decodeFile(sheet.path,
                BitmapFactory.Options().apply {
                    inSampleSize = puchiSample(bounds.outWidth, bounds.outHeight)
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                }) ?: return null
            cells += bitmap
        }
        val first = cells.firstOrNull()
        val crop = alphaBounds(cells) ?: Rect(0, 0, first?.width ?: cellW, first?.height ?: cellH)
        val timer = config["Game_PuchiChara_Timer"]?.toFloatOrNull() ?: 4800f
        val sineTimer = config["Game_PuchiChara_SineTimer"]?.toFloatOrNull() ?: 2f
        val sine = config["Game_PuchiChara_Sine"]?.toFloatOrNull() ?: 20f
        val scale = parseFloats(config["Game_PuchiChara_Scale"])?.firstOrNull() ?: 0.6f
        val beatSeconds = 60.0 / BPM
        val frameMs = (timer * beatSeconds / count).toLong().coerceAtLeast(1L).toDouble()
        val sinePeriodMs = (sineTimer * beatSeconds * 1000.0 / 180.0 * 360.0).coerceAtLeast(1.0)
        return Playback(cells, crop, frameMs, true, null,
            (sine * scale / cellH.coerceAtLeast(1)).coerceIn(0f, 1f), sinePeriodMs)
    }

    private fun puchiSample(width: Int, height: Int): Int {
        var sample = 1
        while (width / sample > 512 || height / sample > 512) sample *= 2
        return sample
    }

    private fun decodeFrames(files: List<File>): List<Bitmap?> {
        val bounds = files.map {file->
            val options = BitmapFactory.Options().apply {inJustDecodeBounds = true}
            BitmapFactory.decodeFile(file.path, options)
            options.outWidth to options.outHeight
        }
        var sample = 1
        while (sample < 16) {
            val estimated = bounds.sumOf {(width, height)->
                val w = (width / sample).coerceAtLeast(1)
                val h = (height / sample).coerceAtLeast(1)
                w.toLong() * h * 4L
            }
            if (estimated <= MAX_DECODED_BYTES) break
            sample *= 2
        }
        return files.map {file->
            val options = BitmapFactory.Options().apply {
                inSampleSize = sample
                inPreferredConfig = Bitmap.Config.ARGB_8888
            }
            BitmapFactory.decodeFile(file.path, options)
        }
    }

    private fun alphaBounds(bitmaps: List<Bitmap?>): Rect? {
        var left = Int.MAX_VALUE
        var top = Int.MAX_VALUE
        var right = -1
        var bottom = -1
        bitmaps.forEach {bitmap->
            if (bitmap == null || bitmap.isRecycled || bitmap.width <= 0 || bitmap.height <= 0) return@forEach
            val pixels = IntArray(bitmap.width * bitmap.height)
            bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
            for (y in 0 until bitmap.height) {
                val row = y * bitmap.width
                for (x in 0 until bitmap.width) {
                    if (pixels[row + x] ushr 24 != 0) {
                        if (x < left) left = x
                        if (x > right) right = x
                        if (y < top) top = y
                        if (y > bottom) bottom = y
                    }
                }
            }
        }
        return if (right < left || bottom < top) null else Rect(left, top, right + 1, bottom + 1)
    }

    private fun numberedFrames(folder: File): List<File> = folder.listFiles().orEmpty().filter {
        it.isFile && it.nameWithoutExtension.toIntOrNull() != null &&
            it.extension.lowercase(Locale.ROOT) in setOf("png", "webp", "jpg", "jpeg")
    }.sortedBy {it.nameWithoutExtension.toInt()}

    private fun readCharacterConfig(directory: File): Map<String, String> {
        val values = LinkedHashMap<String, String>()
        val legacy = directory.name.equals("1_Chara", true) && directory.parentFile?.name.equals("5_Game", true)
        if (legacy) findSkinRoot(directory)?.let {values.putAll(readIni(File(it, "SkinConfig.ini")))}
        values.putAll(readIni(File(directory, "CharaConfig.txt")))
        return values
    }

    private fun findSkinRoot(file: File): File? {
        var directory = if (file.isDirectory) file else file.parentFile
        while (directory != null) {
            if (File(directory, "SkinConfig.ini").isFile) return directory
            directory = directory.parentFile
        }
        return null
    }

    private fun readIni(file: File): Map<String, String> {
        if (!file.isFile) return emptyMap()
        val text = runCatching {SongFiles.text(file)}.getOrElse {runCatching {file.readText()}.getOrDefault("")}
        val values = LinkedHashMap<String, String>()
        text.lineSequence().forEach {raw->
            val line = raw.trim()
            if (line.isEmpty() || line.startsWith(';') || line.startsWith("//") || line.startsWith('[')) return@forEach
            val separator = line.indexOf('=')
            if (separator <= 0) return@forEach
            values[line.substring(0, separator).trim()] = line.substring(separator + 1).substringBefore("//").trim()
        }
        return values
    }

    private fun parseInts(value: String?): List<Int>? = value?.split(',')?.mapNotNull {it.trim().toIntOrNull()}
    private fun parseFloats(value: String?): List<Float>? = value?.split(',')?.mapNotNull {it.trim().toFloatOrNull()}
}
