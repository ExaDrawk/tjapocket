package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import java.io.File
import android.widget.TextView
import org.json.JSONObject
import androidx.core.net.toUri
import androidx.core.content.edit
import androidx.core.view.isVisible

internal object NativeDisplayPreferences {
    private const val FILE = "game-settings"
    private const val TOUCH_OPACITY = "touch-drum-opacity"
    /** OpenTaiko's drum opacity (TjaPocketConfig.ini touch_drum_opacity=0.22), shown as transparency 78%. */
    const val TOUCH_DRUM_DEFAULT_OPACITY = 0.22f
    /** The drum's opacity, or null when the user has not set one (the skin's value applies then). */
    fun touchDrumOpacity(context: android.content.Context): Float? {
        val preferences = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
        return if (preferences.contains(TOUCH_OPACITY)) {
            clampTouchDrumOpacity(preferences.getFloat(TOUCH_OPACITY, TOUCH_DRUM_DEFAULT_OPACITY))
        } else null
    }

    fun saveTouchDrumOpacity(context: android.content.Context, opacity: Float) {
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .edit { putFloat(TOUCH_OPACITY, clampTouchDrumOpacity(opacity)) }
    }

    /** Opacity 0 (transparency 100%) is allowed: the drum is then invisible but still takes its touches. */
    fun clampTouchDrumOpacity(opacity: Float): Float = opacity.coerceIn(0f, 1f)

    /** Transparency in whole percent, rounded (0.95 opacity must read as 5%, not 4.99999%). */
    fun touchDrumTransparencyPercent(opacity: Float): Int = Math.round((1f - opacity) * 100f)
}

internal object PlayOptionPreferences {
    private const val FILE = "play-options"
    private const val AUTO_PLAY = "auto-play"
    private const val OPTIONS = "source-options"

    fun training(context: android.content.Context): Boolean =
        context.getSharedPreferences("game-settings", android.content.Context.MODE_PRIVATE).getBoolean("training-mode", false)

    fun saveTraining(context: android.content.Context, enabled: Boolean) {
        context.getSharedPreferences("game-settings", android.content.Context.MODE_PRIVATE)
            .edit { putBoolean("training-mode", enabled) }
    }

    fun options(context: android.content.Context, defaultAuto: Boolean = false): String {
        val preferences = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
        val values = NativeBridge.nativeResolvePlayOptions(preferences.getString(OPTIONS, null).orEmpty(),
            autoPlay(context, defaultAuto)).split(',').toMutableList()
        values[7] = if (training(context)) "1" else "0"
        // 保存先が使えない間は既定の音色（0）で続ける。演奏そのものは止めない。
        values[10] = NativeStorageGate.optional("0") {
            val root = NativeContent.root(context)
            val skin = File(NativeSkin.ensure(context))
            val banks = NativeContent.choices(root, "HitSounds", skin)
            val selectedBank = NativeContent.selected(root, "HitSounds", skin, banks)
            banks.indexOfFirst { it.id == selectedBank }.coerceAtLeast(0).toString()
        }
        return values.joinToString(",")
    }

    fun saveOptions(context: android.content.Context, encoded: String) {
        val previous = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE).getString(OPTIONS,null)?.split(',')
        val values = encoded.split(',').map { it.toInt() }
        for (index in listOf(0,9)) if (previous?.getOrNull(index)?.let { it != values[index].toString() } == true) NativePlayerPreferences.saveCustomSpeed(context,index,null)
        require(values.size == 13)
        require(values[7] in 0..1)
        saveTraining(context, values[7] == 1)
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE).edit {
            putString(OPTIONS, encoded); putBoolean(AUTO_PLAY, values[8] == 1)
        }
    }

    fun autoPlay(context: android.content.Context, default: Boolean = false): Boolean =
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .getBoolean(AUTO_PLAY, default)

    fun saveAutoPlay(context: android.content.Context, enabled: Boolean) {
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .edit { putBoolean(AUTO_PLAY, enabled) }
    }
}

internal object NativeSelectPreferences {
    const val FILE = "song-select"
    const val FILTER = "filter"
    const val SORT = "sort"
    const val QUERY = "query"
    const val FILTER_ALL = 0
    const val FILTER_LEGACY_FAVORITES = 1
    const val FILTER_RECENT = 2
    const val FILTER_DAN = 3
    const val FILTER_TOWER = 4
    val FILTER_LABELS = arrayOf("すべて", "最近遊んだ曲", "太鼓タワー")
    private val FILTER_VALUES = intArrayOf(FILTER_ALL, FILTER_RECENT, FILTER_TOWER)
    val SORT_LABELS = arrayOf(
        "パス昇順", "パス降順", "曲名昇順", "曲名降順",
        "副題昇順", "副題降順", "難易度昇順", "難易度降順", "最近遊んだ順",
    )

    fun currentFilterValue(storedValue: Int): Int = when (storedValue) {
        FILTER_LEGACY_FAVORITES, FILTER_DAN -> FILTER_ALL
        FILTER_RECENT, FILTER_TOWER -> storedValue
        else -> FILTER_ALL
    }

    fun filterIndex(storedValue: Int): Int =
        FILTER_VALUES.indexOf(currentFilterValue(storedValue)).coerceAtLeast(0)

    fun filterValueAt(index: Int): Int = FILTER_VALUES.getOrElse(index) { FILTER_ALL }

    fun filterLabel(storedValue: Int): String = FILTER_LABELS[filterIndex(storedValue)]
}

/** Columns that fit in [availablePx] with [gapPx] gaps and at least [minCellPx] per cell; never below 3. */
internal fun characterGridColumns(availablePx: Int, gapPx: Int, minCellPx: Int): Int {
    require(availablePx > 0 && gapPx >= 0 && minCellPx > 0) { "grid sizes must be positive" }
    return maxOf(3, (availablePx + gapPx) / (minCellPx + gapPx))
}

/** Equal cell width filling [availablePx] with [columns] cells and [gapPx] gaps. */
internal fun characterCellWidthPx(availablePx: Int, gapPx: Int, columns: Int): Int {
    require(availablePx > 0 && gapPx >= 0 && columns > 0) { "grid sizes must be positive" }
    return ((availablePx - gapPx * (columns - 1)).coerceAtLeast(1)) / columns
}

/** Standing-picture frame height for an 8:9 portrait frame. */
internal fun characterFrameHeightPx(cellWidthPx: Int): Int {
    require(cellWidthPx > 0) { "cell width must be positive" }
    return cellWidthPx * 9 / 8
}

/**
 * Splits a picker label at its last " / " into the pack name and its kind
 * (for example "あきら Ch. … / 標準キャラクター"), for the two-line cell name.
 * The pack name stops at the first newline and loses a trailing separator dot.
 * Returns null for labels without a usable split (plain pack names).
 */
internal fun characterNameParts(label: String): Pair<String, String>? {
    val separator = label.lastIndexOf(" / ")
    if (separator <= 0) return null
    val body = label.substring(0, separator).substringBefore("\n").trim().trimEnd('・').trim()
    val kind = label.substring(separator + 3).substringBefore("\n").trim()
    if (body.isEmpty() || kind.isEmpty()) return null
    return body to kind
}

/** Short display form of a cell kind, sized to fit one cell line without ellipsis in the common cases. */
internal fun characterKindShort(kind: String): String = when {
    kind == "標準キャラクター" -> "標準"
    kind.startsWith("キャラクター ") -> "キャラ " + kind.removePrefix("キャラクター ")
    kind.startsWith("キャラクター") -> "キャラ" + kind.removePrefix("キャラクター")
    else -> kind
}

/** Settings use a single row treatment for every content picker. */
class NativeSettingsActivity : Activity() {
    private var configAudioHandle = 0L
    private val ink = NativeChrome.INK
    private val muted = NativeChrome.MUTED
    private val accent = NativeChrome.ACCENT
    private val rule = NativeChrome.RULE
    private lateinit var fitButton: TextView
    private lateinit var stretchButton: TextView
    private val choiceValues = mutableMapOf<String, TextView>()
    private var trainingModeSwitch: Switch? = null
    private val actorRows = listOf("Characters" to "キャラクター", "PuchiChara" to "プチキャラ")
    private var host: NativeStageHost? = null
    private var pendingFolderKind: String? = null
    private var folderProgress: AlertDialog? = null
    private var systemBackCallback: android.window.OnBackInvokedCallback? = null
    private val sections = mutableMapOf<String, View>()
    private var category = "演奏"
    private val categoryButtons=mutableMapOf<String,TextView>()
    private var settingsScroll: ScrollView?=null
    private val selectHandle get() = intent.getLongExtra(NativeDifficultyActivity.EXTRA_SELECT_HANDLE, 0L)
    private val activeSkinId get() = NativeSkin.selectedId(this)
    private val bodyFont by lazy { NativeChrome.font(this) }

    override fun attachBaseContext(base: android.content.Context) = super.attachBaseContext(NativeLanguage.wrap(base))

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // 保存先が使えなくても設定は開く。保存先の項目だけが使えない状態になり、その旨を案内する。
        NativeStorageGate.screen(this, NativeStorageGate.Policy.CONTINUE) { }
        category = savedInstanceState?.getString("settingsCategory")
            ?: intent.getStringExtra(EXTRA_INITIAL_CATEGORY)?.takeIf { it == "外観" }
            ?: "演奏"
        pendingFolderKind = savedInstanceState?.getString("pendingFolderKind")
        NativeWindow.configureNoActivityTransitions(this)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback = android.window.OnBackInvokedCallback { close() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, systemBackCallback!!)
        }
        val root = FrameLayout(this).apply { setBackgroundColor(0xFFEDF3F5.toInt()) }
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(8), dp(24), dp(12))
            addView(LinearLayout(this@NativeSettingsActivity).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(label("‹", 28f, ink).apply {
                    gravity = Gravity.CENTER
                    background = interactive(0xFFFFFFFF.toInt(), 14)
                    contentDescription = NativeLanguage.text(this@NativeSettingsActivity,"戻る")
                    isFocusable = true
                    setOnClickListener { close() }
                }, LinearLayout.LayoutParams(dp(40), dp(40)))
                addView(label("設定", 24f, ink).apply {
                    typeface = Typeface.create("sans-serif-rounded", Typeface.BOLD)
                    setPadding(dp(14), 0, 0, 0)
                }, LinearLayout.LayoutParams(-2, -2))
                addView(View(this@NativeSettingsActivity), LinearLayout.LayoutParams(0, 1, 1f))
                listOf("ファイル管理" to "files","曲管理" to "songs").forEach { (title,mode)->
                    addView(label(title,13f,accent).apply {
                        gravity=Gravity.CENTER;isFocusable=true;setPadding(dp(12),0,dp(12),0)
                        background=interactive(Color.WHITE,8)
                        setOnClickListener {NativeWindow.suppressActivityTransition(this@NativeSettingsActivity);startActivity(Intent(this@NativeSettingsActivity,NativeSongsActivity::class.java).putExtra("view",mode))}
                    },LinearLayout.LayoutParams(-2,dp(44)).apply {marginStart=dp(8)})
                }
            }, matchWidth())
            val categories = listOf("演奏", "音とタイミング", "操作", "外観", "コンテンツ", "その他")
            addView(android.widget.HorizontalScrollView(this@NativeSettingsActivity).apply {
                isHorizontalScrollBarEnabled = false
                addView(LinearLayout(this@NativeSettingsActivity).apply {
                    categories.forEach { name ->
                        addView(label(name, 13f, accent).apply {
                            categoryButtons[name]=this
                            gravity = Gravity.CENTER; setPadding(dp(14),dp(10),dp(14),dp(10))
                            isFocusable = true; background = interactive(Color.WHITE, 10)
                            setOnClickListener {
                                category=name;filterSections()
                                settingsScroll?.post { settingsScroll?.scrollTo(0,0) }
                            }
                        }, LinearLayout.LayoutParams(-2,dp(44)).apply { marginEnd=dp(6) })
                    }
                })
            }, matchWidth().apply { topMargin=dp(10) })
            val columns = LinearLayout(this@NativeSettingsActivity).apply {
                orientation = LinearLayout.VERTICAL
            }
            val appearance = section("外観とサウンド").apply {
                val skin = NativeSkin.available(this@NativeSettingsActivity).firstOrNull { it.id == activeSkinId }
                addView(choiceRow("スキン", skin?.label ?: "標準スキン") { chooseSkin() })
                divider(this)
                addView(choiceRow("スキン設定ファイル", "SkinConfig.ini") { editSkinConfig() })
                divider(this)
                addView(choiceRow("フォント", fontLabel()) { chooseFont() })
                divider(this)
                addView(choiceRow("ノーツパック", packLabel(notes = true)) { choosePack(notes = true) })
                divider(this)
                addView(choiceRow("判定パック", packLabel(notes = false)) { choosePack(notes = false) })
                divider(this)
                addView(choiceRow("言語", NativeLanguage.currentLabel(this@NativeSettingsActivity)) {
                    showPicker("言語", NativeLanguage.names(this@NativeSettingsActivity), NativeLanguage.index(this@NativeSettingsActivity)) { selected ->
                        NativeLanguage.save(this@NativeSettingsActivity, selected)
                        recreate()
                    }
                })
                for ((kind, title) in actorRows) {
                    divider(this)
                    addView(choiceRow(title, actorLabel(kind)) { chooseActor(kind, title) })
                }
            }
            val leftColumn = LinearLayout(this@NativeSettingsActivity).apply {
                orientation = LinearLayout.VERTICAL
                addView(appearance, matchWidth())
                addView(section("プレイヤー情報").apply {
                    val profile = NativePlayerPreferences.profile(this@NativeSettingsActivity)
                    NativePlayerPreferences.profileLabels.forEachIndexed { index, title ->
                        if (index > 0) divider(this)
                        addView(choiceRow(title, profile[index]) { chooseProfile(index) })
                    }
                }, sectionWidth())
                addView(section("参照フォルダ").apply {
                    NativeFolderSources.kinds.filterKeys { it != "Songs" }.forEach { (kind, title) ->
                        val count = folderCount(kind)
                        val value = count?.let { NativeLanguage.format(this@NativeSettingsActivity, "%d フォルダ", it) } ?: "—"
                        addView(choiceRow(title, value, key = "folder:$kind") { showFolders(kind) })
                    }
                }, sectionWidth())
            }
            val timingSection = section("位置とタイミング").apply {
                val judgePreview=JudgeOffsetPreview(this@NativeSettingsActivity)
                addView(sliderRow("判定位置", "judge-offset", NativePlayerPreferences.judgeOffset(this@NativeSettingsActivity), -250, 250, "px") { judgePreview.invalidate() })
                addView(judgePreview,LinearLayout.LayoutParams(-1,dp(112)).apply {setMargins(dp(12),0,dp(12),dp(12))})
                addView(sliderRow("音符位置", "note-offset-ms", NativePlayerPreferences.noteOffset(this@NativeSettingsActivity), -500, 500, "ms"))
                addView(label("＋で音符の到着を遅く、−で早く", 11f, muted).apply { setPadding(dp(16), 0, dp(16), dp(12)) })
            }
            leftColumn.addView(timingSection, sectionWidth())
            val controls = LinearLayout(this@NativeSettingsActivity).apply {
                orientation = LinearLayout.VERTICAL
                addView(section("演奏オプション").apply {
                    val encoded = PlayOptionPreferences.options(this@NativeSettingsActivity)
                    val rows = NativeStorageGate.optional(emptyArray<String>()) {
                        NativeBridge.nativePlayOptionRows(NativeSkin.ensure(this@NativeSettingsActivity), encoded)
                    }
                    if (rows.isEmpty()) addView(label(NativeLanguage.text(this@NativeSettingsActivity, NativeStorageGate.SECTION_MESSAGE), 12f, muted))
                    val values = encoded.split(',')
                    for (i in rows.indices) {
                        val row = rows[i].split('\n')
                        val index = row[1].toInt()
                        val choices = row.drop(2)
                        val title = if (index == 8) "オート" else row[0]
                        if (i > 0) divider(this)
                        addView(choiceRow(title, NativePlayerPreferences.customSpeed(this@NativeSettingsActivity,index)?.toString() ?: choices.getOrElse(values[index].toInt()) { "標準" }) { choosePlayOption(title, index, choices) })
                    }
                    divider(this)
                    addView(sliderRow("オートの連打", "rolls-per-sec", NativePlayerPreferences.rollsPerSec(this@NativeSettingsActivity), NativePlayerPreferences.PER_SEC_MIN, NativePlayerPreferences.PER_SEC_MAX, "回/秒", NativePlayerPreferences::describeRollsPerSec))
                    addView(sliderRow("オートの風船", "balloon-hits-per-sec", NativePlayerPreferences.balloonHitsPerSec(this@NativeSettingsActivity), NativePlayerPreferences.PER_SEC_MIN, NativePlayerPreferences.PER_SEC_MAX, "回/秒", NativePlayerPreferences::describeBalloonHitsPerSec))
                    divider(this)
                    // CConfigOptionBuilder.cs:267: the C# settings have the same toggle
                    addView(toggleRow("曲のロックを解除", SongSelectBackend.ignoreUnlockables(this@NativeSettingsActivity)) {
                        SongSelectBackend.saveIgnoreUnlockables(this@NativeSettingsActivity, it)
                    })
                }, matchWidth())
                addView(section("音量").apply {
                    addView(sliderRow("曲音量", "music-volume", NativePlayerPreferences.music(this@NativeSettingsActivity), 0, 100, "%"))
                    addView(sliderRow("効果音音量", "effects-volume", NativePlayerPreferences.effects(this@NativeSettingsActivity), 0, 100, "%"))
                }, sectionWidth())
                addView(section("判定とスクロール").apply {
                    addView(toggleRow("判定数表示",NativePlayerPreferences.judgeCountDisplay(this@NativeSettingsActivity)) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity,"judge-count-display",if(it) 1 else 0)
                    })
                    divider(this)
                    addView(choiceRow("判定幅", judgeWindowLabel()) { chooseJudgeWindows() })
                    divider(this)
                    addView(toggleRow("近い音符を優先", NativePlayerPreferences.nearest(this@NativeSettingsActivity)) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity,"judge-nearest",if(it) 1 else 0)
                    })
                    addView(toggleRow("大音符を片手で叩く", NativePlayerPreferences.singleBig(this@NativeSettingsActivity)) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity,"big-single",if(it) 1 else 0)
                    })
                    divider(this)
                    addView(choiceRow("見た目速度固定", NativeFixedScroll.label(this@NativeSettingsActivity)) {
                        NativeFixedScroll.choose(this@NativeSettingsActivity,intent.getFloatExtra("fixedScrollBaseBpm",0f)) { _,_ ->
                            choiceValues["見た目速度固定"]?.text=NativeFixedScroll.label(this@NativeSettingsActivity)
                        }
                    })
                }, sectionWidth())
                addView(section("動画").apply {
                    // OpenTaiko AVI / ClipDispType / BGAlpha (CConfigIni.cs:842-845).
                    addView(toggleRow("動画を表示", NativePlayerPreferences.movieDisplay(this@NativeSettingsActivity)) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity, "movie-display", if (it) 1 else 0)
                    })
                    divider(this)
                    val clips = listOf("表示しない", "背景のみ", "小窓のみ", "背景と小窓")
                    addView(choiceRow("動画の表示位置", clips[NativePlayerPreferences.movieClip(this@NativeSettingsActivity)]) {
                        showPicker("動画の表示位置", clips, NativePlayerPreferences.movieClip(this@NativeSettingsActivity)) { selected ->
                            NativePlayerPreferences.save(this@NativeSettingsActivity, "movie-clip", selected)
                            choiceValues["動画の表示位置"]?.text = clips[selected]
                        }
                    })
                    addView(sliderRow("背景の不透明度", "movie-alpha", NativePlayerPreferences.movieAlpha(this@NativeSettingsActivity), 0, 255, ""))
                }, sectionWidth())
                addView(section("特訓モード").apply {
                    val prefs=getSharedPreferences("game-settings",MODE_PRIVATE)
                    addView(toggleRow("特訓モード",PlayOptionPreferences.training(this@NativeSettingsActivity)) {
                        PlayOptionPreferences.saveTraining(this@NativeSettingsActivity,it)
                        choiceValues["ゲームモード"]?.text =
                            NativeLanguage.text(this@NativeSettingsActivity,if(it) "特訓モード" else "なし")
                    }.also { trainingModeSwitch = it.getChildAt(1) as Switch })
                    addView(sliderRow("小節スキップ数","training-skip-measures",prefs.getInt("training-skip-measures",0),0,9999,""))
                },sectionWidth())
                addView(section("コントローラー").apply {
                    for ((pad, name) in listOf("左面", "右面", "左縁", "右縁").withIndex()) {
                        if (pad > 0) divider(this)
                        addView(choiceRow(name, bindingLabel(pad)) { chooseController(pad, name) })
                    }
                }, sectionWidth())
                leftColumn.addView(section("操作用太鼓と表示").apply {
                    addView(toggleRow("離したときの入力", NativePlayerPreferences.releaseHit(this@NativeSettingsActivity)) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity,"release-hit",if(it)1 else 0)
                    })
                    addView(sliderRow("同じ面・縁での移動距離", "release-hit-distance-dp", NativePlayerPreferences.releaseHitDistance(this@NativeSettingsActivity),4,100,"dp"))
                    addView(toggleRow("太鼓の動き", NativePlayerPreferences.drumMotion(this@NativeSettingsActivity)) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity,"drum-motion",if(it) 1 else 0)
                    })
                    addView(toggleRow("フレームレート表示", getSharedPreferences("game-settings",MODE_PRIVATE).getBoolean("show-fps",false)) {
                        getSharedPreferences("game-settings",MODE_PRIVATE).edit { putBoolean("show-fps",it) }
                    })

                    // Transparency of the lower drum: 100% is fully transparent (the drum still takes its touches).
                    val opacity = NativeDisplayPreferences.touchDrumOpacity(this@NativeSettingsActivity) ?: NativeDisplayPreferences.TOUCH_DRUM_DEFAULT_OPACITY
                    val value = label("太鼓の透明度  ${NativeDisplayPreferences.touchDrumTransparencyPercent(opacity)}%", 11f, muted)
                    addView(value, LinearLayout.LayoutParams(-1, -2).apply { setMargins(dp(16), 0, dp(16), 0) })
                    addView(SeekBar(this@NativeSettingsActivity).apply {
                        max = 100
                        progress = NativeDisplayPreferences.touchDrumTransparencyPercent(opacity)
                        progressTintList = android.content.res.ColorStateList.valueOf(accent)
                        thumbTintList = android.content.res.ColorStateList.valueOf(accent)
                        contentDescription = "太鼓の透明度"
                        setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                            // Runtime-translated label plus a plain percent value.
                            @android.annotation.SuppressLint("SetTextI18n")
                            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                                value.text = NativeLanguage.text(this@NativeSettingsActivity,"太鼓の透明度")+"  $progress%"
                                if (fromUser) NativeDisplayPreferences.saveTouchDrumOpacity(this@NativeSettingsActivity, 1f - progress / 100f)
                            }
                            override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
                            override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
                        })
                    }, LinearLayout.LayoutParams(-1, dp(26)).apply { setMargins(dp(8), 0, dp(8), dp(4)) })
                    divider(this)
                    val drumPreview = DrumControlPreview(this@NativeSettingsActivity)
                    addView(drumPreview, LinearLayout.LayoutParams(-1, dp(130)))
                    addView(sliderRow("太鼓の大きさ", "drum-size", NativePlayerPreferences.size(this@NativeSettingsActivity), 25, 300, "%") { drumPreview.invalidate() })
                    addView(sliderRow("太鼓の高さ", "drum-height", NativePlayerPreferences.height(this@NativeSettingsActivity), -100, 200, "%") { drumPreview.invalidate() })
                    addView(LinearLayout(this@NativeSettingsActivity).apply {
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(dp(16), dp(6), dp(16), dp(6))
                        addView(label("画面比率", 13f, ink), LinearLayout.LayoutParams(0, -2, 1f))
                        fitButton = segment("維持", StageAspectMode.FIT)
                        stretchButton = segment("全画面", StageAspectMode.STRETCH)
                        addView(fitButton, LinearLayout.LayoutParams(dp(66), dp(36)))
                        addView(stretchButton, LinearLayout.LayoutParams(dp(66), dp(36)).apply { marginStart = dp(6) })
                    })
                }, sectionWidth())
                val privacySection = section("プライバシー").apply {
                    addView(choiceRow("プライバシーポリシー", "開く") {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, "https://megadrawk.com/apps/tjapocket/privacy".toUri()))
                        } catch (_: ActivityNotFoundException) {
                            android.widget.Toast.makeText(this@NativeSettingsActivity, NativeLanguage.text(this@NativeSettingsActivity,"ページを開けません"), android.widget.Toast.LENGTH_SHORT).show()
                        }
                    })
                }
                addView(privacySection, sectionWidth())
                addView(section("アプリ情報").apply {
                    addView(choiceRow("オープンソースライセンス", "開く") {
                        NativeWindow.suppressActivityTransition(this@NativeSettingsActivity)
                        startActivity(Intent(this@NativeSettingsActivity, NativeLicensesActivity::class.java))
                    })
                }, sectionWidth())

            }
            columns.addView(leftColumn, matchWidth())
            columns.addView(controls, matchWidth())
            addView(columns, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(12) })
        }
        val scroll = ScrollView(this).apply {
            settingsScroll=this
            isFillViewport = true
            clipToPadding = false
            setPadding(0, dp(8), 0, 0)
            overScrollMode = View.OVER_SCROLL_NEVER
            setPadding(dp(24),dp(8),dp(24),0)
            val columns=content.getChildAt(content.childCount-1)
            content.removeView(columns)
            addView(columns)
        }
        scroll.setBackgroundColor(NativeChrome.BACKGROUND)
        scroll.setPadding(dp(24), dp(8), dp(24), dp(8))
        val settingsPage=FrameLayout(this).apply {
            setBackgroundColor(NativeChrome.BACKGROUND)
            val layout=LinearLayout(this@NativeSettingsActivity).apply {
                orientation=LinearLayout.VERTICAL
                addView(content,LinearLayout.LayoutParams(-1,-2))
                addView(scroll,LinearLayout.LayoutParams(-1,0,1f))
            }
            addView(layout,FrameLayout.LayoutParams(-1,-1))
        }
        root.addView(settingsPage,FrameLayout.LayoutParams(-1,-1))
        // The settings list is touchable on its own; the full-screen drum ring
        // only covered the rows. The size/height preview below the sliders is
        // the one place the drum belongs here.
        setContentView(root)
        filterSections()
        NativeFpsOverlay.install(this, 70)
        root.setBackgroundColor(Color.BLACK)
        updateAspectButtons()
    }

    private fun section(title: String) = LinearLayout(this).apply {
        sections[title] = this
        orientation = LinearLayout.VERTICAL
        background = rounded(Color.WHITE, 16)
        addView(label(title, 11f, accent).apply { letterSpacing = 0.06f; setPadding(dp(16), dp(10), dp(16), dp(6)) })
    }

    private fun filterSections() {
        categoryButtons.forEach { (name,button) ->
            button.isSelected=name==category
            button.setTextColor(if(button.isSelected) Color.WHITE else accent)
            button.background=interactive(if(button.isSelected) accent else Color.WHITE,10)
        }
        val groups = mapOf(
            "演奏" to listOf("演奏オプション", "動画"),
            "音とタイミング" to listOf("位置とタイミング","音量","判定とスクロール"),
            "操作" to listOf("コントローラー","操作用太鼓と表示","特訓モード"),
            "外観" to listOf("外観とサウンド","プレイヤー情報"),
            "コンテンツ" to listOf("参照フォルダ"),
            "その他" to listOf("プライバシー","アプリ情報"))
        sections.forEach { (name, view) -> view.visibility=if (name in groups.getValue(category)) View.VISIBLE else View.GONE }
        sections.values.mapNotNull { it.parent as? LinearLayout }.distinct().forEach { column ->
            column.visibility=if ((0 until column.childCount).any { column.getChildAt(it).isVisible }) View.VISIBLE else View.GONE
        }
    }

    // Captions pair the runtime-translated title with locale-independent numeric values
    // (the numeric input fields are parsed back as plain digits).
    @android.annotation.SuppressLint("SetTextI18n")
    private fun sliderRow(title: String, key: String, initial: Int, min: Int, max: Int, unit: String,
                          describe: ((Int) -> String)? = null, changed: () -> Unit = {}): View = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(12), dp(8), dp(12), dp(8))
        val caption = label("$title  ${describe?.invoke(initial) ?: "$initial$unit"}", 12f, ink)
        addView(caption)
        val slider = SeekBar(this@NativeSettingsActivity).apply {
            this.max = max - min; progress = initial - min; contentDescription = NativeLanguage.text(this@NativeSettingsActivity,title)
            progressTintList = android.content.res.ColorStateList.valueOf(accent)
            thumbTintList = android.content.res.ColorStateList.valueOf(accent)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                    val value = progress + min
                    caption.text = NativeLanguage.text(this@NativeSettingsActivity,title)+"  "+(describe?.invoke(value) ?: "${if (value > 0 && min < 0) "+" else ""}$value$unit")
                    if (fromUser) {
                        NativePlayerPreferences.save(this@NativeSettingsActivity, key, value)
                        if (configAudioHandle != 0L && (key == "music-volume" || key == "effects-volume")) {
                            NativeMenuAudioPlayer.shared(this@NativeSettingsActivity).refreshSettings(configAudioHandle)
                        }
                        changed()
                    }
                }
                override fun onStartTrackingTouch(bar: SeekBar?) = Unit
                override fun onStopTrackingTouch(bar: SeekBar?) = Unit
            })
        }
        addView(slider, LinearLayout.LayoutParams(-1, dp(32)))
        fun set(value: Int) {
            NativePlayerPreferences.save(this@NativeSettingsActivity,key,value)
            slider.progress=value-min; changed()
            if(configAudioHandle!=0L && key in listOf("music-volume","effects-volume")) NativeMenuAudioPlayer.shared(this@NativeSettingsActivity).refreshSettings(configAudioHandle)
        }
        caption.isFocusable=true
        caption.setOnClickListener {
            val input=NativeChrome.input(this@NativeSettingsActivity).apply {
                inputType=android.text.InputType.TYPE_CLASS_NUMBER or android.text.InputType.TYPE_NUMBER_FLAG_SIGNED
                setText((slider.progress+min).toString());selectAll()
            }
            val dialog=NativeDialogBuilder(this@NativeSettingsActivity).setTitle(title).setView(input)
                .setNegativeButton("戻る",null).setPositiveButton("保存",null).create()
            dialog.setOnShowListener { dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val value=input.text.toString().toIntOrNull()
                if (value==null || value !in min..max) input.error="$min…$max $unit"
                else { set(value);dialog.dismiss() }
            } };dialog.show()
        }
        addView(LinearLayout(this@NativeSettingsActivity).apply {
            listOf("−1" to { set((slider.progress+min-1).coerceAtLeast(min)) },
                "+1" to { set((slider.progress+min+1).coerceAtMost(max)) },
                "初期値に戻す" to { set(NativePlayerPreferences.defaultValue(key)) }).forEach { (name, action) ->
                addView(label(name,12f,accent).apply {
                    gravity=Gravity.CENTER; isFocusable=true; background=interactive(Color.WHITE,8)
                    setOnClickListener { action() }
                }, LinearLayout.LayoutParams(0,dp(40),1f))
            }
        })
    }

    private fun chooseProfile(index: Int) {
        val title = NativePlayerPreferences.profileLabels[index]
        val input = NativeChrome.input(this).apply {
            setSingleLine(true)
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            imeOptions = android.view.inputmethod.EditorInfo.IME_ACTION_DONE or android.view.inputmethod.EditorInfo.IME_FLAG_NO_EXTRACT_UI
            filters = arrayOf(android.text.InputFilter.LengthFilter(32))
            typeface = bodyFont
            contentDescription = NativeLanguage.text(this@NativeSettingsActivity, title)
            setText(NativePlayerPreferences.profile(this@NativeSettingsActivity)[index])
            selectAll()
        }
        val dialog = NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert).setTitle(NativeLanguage.text(this,title))
            .setView(input).setNegativeButton(NativeLanguage.text(this,"戻る"),null)
            .setPositiveButton(NativeLanguage.text(this,"保存"),null).create()
        dialog.setOnShowListener {
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val value = input.text.toString().trim()
                // The title may be empty (the skin draws its no-title branch);
                // the player name is still required.
                if (value.any(Char::isISOControl) || (index == 2 && value.isBlank())) {
                    input.error = NativeLanguage.text(this,"文字を入力してください")
                    return@setOnClickListener
                }
                val profile = NativePlayerPreferences.profile(this).toMutableList().apply { this[index] = value }
                NativePlayerPreferences.saveProfile(this,profile)
                choiceValues[title]?.text = value
                dialog.dismiss()
            }
        }
        dialog.show()
    }

    // The custom-speed field is parsed back as a plain decimal number.
    @android.annotation.SuppressLint("SetTextI18n")
    private fun choosePlayOption(title: String, index: Int, choices: List<String>) {
        if (index == 0 || index == 9) {
            val current=NativePlayerPreferences.customSpeed(this,index)?.toString() ?: choices.getOrElse(PlayOptionPreferences.options(this).split(',')[index].toInt()) {"1.0"}
            val input=NativeChrome.input(this).apply {
                inputType=android.text.InputType.TYPE_CLASS_NUMBER or android.text.InputType.TYPE_NUMBER_FLAG_DECIMAL
                setText(current);selectAll()
            }
            val dialog=NativeDialogBuilder(this).setTitle(title).setView(input).setNegativeButton(NativeLanguage.text(this,"戻る"),null).setPositiveButton(NativeLanguage.text(this,"保存"),null).create()
            dialog.setOnShowListener {dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val value=input.text.toString().toFloatOrNull()
                if (value==null || !value.isFinite() || value !in 0.1f..20f) {input.error="0.1〜20.0";return@setOnClickListener}
                NativePlayerPreferences.saveCustomSpeed(this,index,value)
                choiceValues[title]?.text=value.toString();dialog.dismiss()
            }}
            dialog.show();return
        }

        val values = PlayOptionPreferences.options(this).split(',').toMutableList()
        showPicker(title, choices, values[index].toInt()) { selected ->
            values[index] = selected.toString()
            PlayOptionPreferences.saveOptions(this, values.joinToString(","))
            if (index == 7) trainingModeSwitch?.isChecked = selected == 1
            if (index == 10) NativeStorageGate.action(this) {
                val root = NativeStorageGate.require(this)
                NativeContent.choices(root, "HitSounds").getOrNull(selected)?.let { NativeContent.select(root, "HitSounds", it.id) }
            }
            choiceValues[title]?.text = NativeLanguage.text(this,choices[selected])
        }
    }

    private fun bindingLabel(pad: Int) = NativePlayerPreferences.bindings(this, pad)
        .joinToString(" / ") { android.view.KeyEvent.keyCodeToString(it).removePrefix("KEYCODE_") }.ifEmpty { "未登録" }

    private fun judgeWindowLabel() = if (NativePlayerPreferences.customJudge(this))
        NativePlayerPreferences.judgeWindows(this).joinToString(" / ", postfix=" ms") else "標準"

    // The millisecond fields are parsed back as plain integers.
    @android.annotation.SuppressLint("SetTextI18n")
    private fun chooseJudgeWindows() {
        val box=LinearLayout(this).apply { orientation=LinearLayout.VERTICAL;setPadding(dp(20),dp(8),dp(20),dp(8)) }
        val initial=NativePlayerPreferences.judgeWindows(this)
        val inputs=listOf("良 (ms)","可 (ms)","不可 (ms)").mapIndexed { i,name ->
            box.addView(label(name,12f,muted))
            NativeChrome.input(this).apply {
                inputType=android.text.InputType.TYPE_CLASS_NUMBER
                setText(initial[i].toString());box.addView(this)
            }
        }
        val dialog=NativeDialogBuilder(this).setTitle(NativeLanguage.text(this,"判定幅"))
            .setView(box).setNegativeButton(NativeLanguage.text(this,"戻る"),null)
            .setNeutralButton(NativeLanguage.text(this,"標準")) { _,_ ->
                NativePlayerPreferences.save(this,"judge-custom",0);choiceValues["判定幅"]?.text=NativeLanguage.text(this,judgeWindowLabel())
            }.setPositiveButton(NativeLanguage.text(this,"保存"),null).create()
        dialog.setOnShowListener { dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val values=inputs.map { it.text.toString().toIntOrNull() }
            if(values.any { it == null || it !in 1..2000 } || values[0]!!>values[1]!! || values[1]!!>values[2]!!) {
                inputs.last().error=NativeLanguage.text(this,"1〜2000、良 ≤ 可 ≤ 不可");return@setOnClickListener
            }
            listOf("judge-great","judge-good","judge-bad").forEachIndexed { i,key -> NativePlayerPreferences.save(this,key,values[i]!!) }
            NativePlayerPreferences.save(this,"judge-custom",1);choiceValues["判定幅"]?.text=judgeWindowLabel();dialog.dismiss()
        }}
        dialog.show()
    }

    // Leave BACK to Dialog rather than registering it as a drum binding.
    // Runtime-translated instruction plus the plain "n / 4" binding count.
    @android.annotation.SuppressLint("GestureBackNavigation", "SetTextI18n")
    private fun chooseController(pad: Int, title: String) {
        val codes = NativePlayerPreferences.bindings(this, pad).toMutableList()
        val message = label(NativeLanguage.text(this,"登録するキー・ボタンを押してください")+"\n${bindingLabel(pad)}\n${codes.size} / 4", 14f, ink).apply { setPadding(dp(24), dp(12), dp(24), dp(12)) }
        val dialog = NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert)
            .setTitle(title).setView(message).setNeutralButton(NativeLanguage.text(this,"すべて解除")) { _, _ ->
                NativePlayerPreferences.bind(this, pad, emptyList()); choiceValues[title]?.text = bindingLabel(pad)
            }.setPositiveButton(NativeLanguage.text(this,"閉じる"), null).create()
        dialog.setOnKeyListener { _, code, event ->
            if (code == android.view.KeyEvent.KEYCODE_BACK) false else {
                if (event.action == android.view.KeyEvent.ACTION_DOWN && event.repeatCount == 0 && code > 0) {
                    if (code !in codes && codes.size < 4) codes.add(code)
                    NativePlayerPreferences.bind(this, pad, codes)
                    message.text = NativeLanguage.text(this,"登録するキー・ボタンを押してください")+"\n${bindingLabel(pad)}\n${codes.size} / 4"
                    for ((i, name) in listOf("左面", "右面", "左縁", "右縁").withIndex()) choiceValues[name]?.text = bindingLabel(i)
                }
                true
            }
        }
        dialog.show()
    }

    private fun divider(parent: LinearLayout) {
        parent.addView(View(this).apply { setBackgroundColor(rule) }, LinearLayout.LayoutParams(-1, dp(1)).apply { marginStart = dp(16); marginEnd = dp(16) })
    }

    private fun choiceRow(title: String, value: String, key: String = title, action: () -> Unit) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(48)
        setPadding(dp(16), dp(6), dp(14), dp(6))
        background = interactive(Color.TRANSPARENT, 12)
        isFocusable = true
        contentDescription = NativeLanguage.text(this@NativeSettingsActivity,title)
        addView(label(title, 13f, ink), LinearLayout.LayoutParams(dp(102), -2))
        addView(label(value, 12f, muted).apply {
            check(choiceValues.put(key, this) == null) { "Duplicate settings row: $key" }
            gravity = Gravity.END
            maxLines = 2
            ellipsize = android.text.TextUtils.TruncateAt.END
        }, LinearLayout.LayoutParams(0, -2, 1f))
        addView(label("›", 23f, accent).apply { gravity = Gravity.END }, LinearLayout.LayoutParams(dp(22), -2))
        setOnClickListener { action() }
    }

    private fun toggleRow(title: String, checked: Boolean, action: (Boolean) -> Unit) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(16), 0, dp(16), 0)
        minimumHeight = dp(48)
        addView(label(title, 13f, ink), LinearLayout.LayoutParams(0, -2, 1f))
        val toggle = Switch(this@NativeSettingsActivity).apply {
            contentDescription = NativeLanguage.text(this@NativeSettingsActivity,title)
            isChecked = checked
            NativeChrome.styleSwitch(this)
            setOnCheckedChangeListener { _, enabled -> action(enabled) }
        }
        addView(toggle)
        setOnClickListener { toggle.toggle() }
    }

    private fun segment(title: String, mode: StageAspectMode) = label(title, 12f, ink).apply {
        gravity = Gravity.CENTER
        isFocusable = true
        setOnClickListener {
            NativeWindow.saveAspectMode(this@NativeSettingsActivity, mode)
            updateAspectButtons()
        }
    }

    private fun updateAspectButtons() {
        for ((button, mode) in listOf(fitButton to StageAspectMode.FIT, stretchButton to StageAspectMode.STRETCH)) {
            val selected = NativeWindow.currentAspectMode() == mode
            button.isSelected = selected
            button.setTextColor(if (selected) Color.WHITE else muted)
            button.background = interactive(if (selected) accent else 0xFFEDF3F5.toInt(), 10)
        }
    }

    private fun label(text: String, size: Float, color: Int) = NativeChrome.label(this, text, size, color, bodyFont)

    private fun rounded(color: Int, radius: Int) = NativeChrome.rounded(this, color, radius)

    private fun interactive(color: Int, radius: Int): android.graphics.drawable.Drawable =
        NativeChrome.interactive(this, color, radius)

    private fun refreshChoiceValues() {
        choiceValues["スキン"]?.text = NativeSkin.available(this).firstOrNull { it.id == activeSkinId }?.label
        choiceValues["ノーツパック"]?.text = packLabel(notes = true)
        choiceValues["判定パック"]?.text = packLabel(notes = false)
        choiceValues["フォント"]?.text = NativeLanguage.text(this,fontLabel())
        for ((kind, title) in actorRows) choiceValues[title]?.text = actorLabel(kind)
    }

    /** 保存先の項目の現在値。保存先が使えないときは "—" を表示する（操作すると案内が出る）。 */
    private fun actorLabel(kind: String): String = NativeStorageGate.optional("—") {
        val root = NativeStorageGate.require(this)
        val skin = java.io.File(NativeSkin.ensure(this))
        val choices = NativeContent.choices(root, kind, skin)
        val selected = NativeContent.selected(root, kind, skin, choices)
        choices.firstOrNull { it.id == selected }?.label ?: "なし"
    }

    /** 参照フォルダの件数。保存先が使えないときは null。 */
    private fun folderCount(kind: String): Int? = NativeStorageGate.optional<Int?>(null) {
        val root = NativeStorageGate.require(this)
        NativeFolderSources.sources(root, kind).size + if (NativeFolderSources.defaultEnabled(root, kind)) 1 else 0
    }

    private fun fontLabel(): String = NativeStorageGate.optional("—") {
        val root = NativeStorageGate.require(this)
        val choices = NativeContent.fontChoices(root)
        choices.firstOrNull { it.id == NativeContent.selectedFont(root) }?.label
            ?: choices.firstOrNull { it.id == "System/_defaults/Fonts/NotoSansJP-Medium.ttf" }?.label ?: "未選択"
    }

    private fun chooseFont() = NativeStorageGate.action(this) {
        val root = NativeStorageGate.require(this)
        val choices = NativeContent.fontChoices(root)
        if (choices.isEmpty()) return@action
        if (com.drawk.tjapocket.BuildConfig.DEBUG) android.util.Log.i("TjaFont",
            "choices=${choices.size} device=${choices.count { it.id.startsWith("@system") }} missing=${choices.count { !it.directory.isFile || !it.directory.canRead() }}")
        val selected = NativeContent.selectedFont(root).ifEmpty { "System/_defaults/Fonts/NotoSansJP-Medium.ttf" }
        showPicker("フォント", choices.map { it.label },
            choices.indexOfFirst { it.id == selected }) { index ->
            NativeContent.selectFont(root, choices[index].id)
        }
    }

    private fun chooseActor(kind: String, title: String) = NativeStorageGate.action(this) {
        val root = NativeStorageGate.require(this)
        val skin = java.io.File(NativeSkin.ensure(this))
        val choices = NativeContent.choices(root, kind, skin)
        if (choices.isEmpty()) {
            NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert).setTitle(title)
                .setMessage("選択できるデータがありません").setPositiveButton(NativeLanguage.text(this,"閉じる"), null).show()
            return@action
        }
        val selected = NativeContent.selected(root, kind, skin, choices)
        val selectedIndex = choices.indexOfFirst { it.id == selected }
        if (kind == "Characters") {
            showCharacterPicker(title, choices, selectedIndex) { index ->
                NativeContent.select(root, kind, choices[index].id, skin)
            }
        } else {
            showPicker(title, choices.map { it.label }, selectedIndex) { index ->
                NativeContent.select(root, kind, choices[index].id, skin)
            }
        }
    }

    /** Character picker: a grid of the packs' standing pictures (Render.png) with names below. */
    private fun showCharacterPicker(title: String, choices: List<ContentChoice>, selected: Int, save: (Int) -> Unit) {
        val loader = NativeCharacterThumbnail()
        val screen = resources.displayMetrics
        val dialogWidth = minOf(screen.widthPixels - dp(24), dp(520)).coerceAtLeast(dp(320))
        val gapPx = dp(8)
        val availablePx = dialogWidth - dp(40)
        val columns = characterGridColumns(availablePx, gapPx, dp(60))
        val cellWidth = characterCellWidthPx(availablePx, gapPx, columns)
        val frameHeight = characterFrameHeightPx(cellWidth)
        val decodeWidth = (cellWidth - dp(8)).coerceAtLeast(1)
        val decodeHeight = (frameHeight - dp(8)).coerceAtLeast(1)
        // Line box heights come from measuring the real font (with fallback line
        // spacing for CJK glyphs) on a sample holding both CJK and descenders, so
        // g/j/p/q/y are never clipped by a fixed box.
        fun measuredLinePx(sp: Float): Int {
            val probe = label("標準Agjy", sp, ink).apply {
                if (android.os.Build.VERSION.SDK_INT >= 28) isFallbackLineSpacing = true
            }
            probe.measure(
                android.view.View.MeasureSpec.makeMeasureSpec(cellWidth, android.view.View.MeasureSpec.EXACTLY),
                android.view.View.MeasureSpec.makeMeasureSpec(0, android.view.View.MeasureSpec.UNSPECIFIED))
            return probe.measuredHeight.coerceAtLeast(1)
        }
        val nameLine1Px = measuredLinePx(11f)
        val nameLine2Px = measuredLinePx(10f)
        val nameWidePx = nameLine1Px * 2
        val cellHeight = frameHeight + dp(2) + maxOf(nameLine1Px + nameLine2Px, nameWidePx)
        val rows = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), 0, dp(20), 0)
        }
        val rowViews = ArrayList<View>()
        val cellViews = ArrayList<View>(choices.size)
        val thumbViews = ArrayList<Pair<ImageView, File>?>(choices.size)
        choices.chunked(columns).forEachIndexed { rowIndex, rowChoices ->
            val rowLayout = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
            rowChoices.forEachIndexed { columnIndex, choice ->
                val index = rowIndex * columns + columnIndex
                val isSelected = index == selected
                val imageFile = NativeCharacterThumbnail.renderImage(choice.directory)
                    ?: NativeCharacterPreview.idleFrame(choice.directory)
                val image = ImageView(this).apply {
                    scaleType = ImageView.ScaleType.FIT_CENTER
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }
                val frameColor = when {
                    isSelected -> NativeChrome.PRESSED
                    imageFile != null -> NativeChrome.BACKGROUND
                    else -> NativeChrome.RULE
                }
                val thumb = FrameLayout(this).apply {
                    background = characterThumbBackground(frameColor, false)
                    clipToOutline = true
                    addView(image, FrameLayout.LayoutParams(-1, -1).apply {
                        setMargins(dp(4), dp(4), dp(4), dp(4))
                    })
                    if (isSelected) {
                        val check = CharacterCheckView(this@NativeSettingsActivity)
                        check.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                        addView(check, FrameLayout.LayoutParams(dp(20), dp(20), Gravity.BOTTOM or Gravity.END).apply {
                            setMargins(0, 0, dp(4), dp(4))
                        })
                    }
                }
                val cell = LinearLayout(this).apply {
                    orientation = LinearLayout.VERTICAL
                    this.isSelected = isSelected
                    isFocusable = true
                    background = characterCellBackground()
                    val name = NativeLanguage.text(this@NativeSettingsActivity, choice.label)
                    contentDescription = if (isSelected) name + "、" + NativeLanguage.text(this@NativeSettingsActivity, "選択中") else name
                    addView(thumb, LinearLayout.LayoutParams(cellWidth, frameHeight))
                    val parts = characterNameParts(choice.label)
                    if (parts != null) {
                        addView(label(parts.first, 11f, if (isSelected) accent else ink).apply {
                            gravity = Gravity.CENTER
                            maxLines = 1
                            ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
                            if (android.os.Build.VERSION.SDK_INT >= 28) isFallbackLineSpacing = true
                        }, LinearLayout.LayoutParams(cellWidth, nameLine1Px).apply { topMargin = dp(2) })
                        addView(label(characterKindShort(parts.second), 10f, muted).apply {
                            gravity = Gravity.CENTER
                            maxLines = 1
                            ellipsize = android.text.TextUtils.TruncateAt.END
                            if (android.os.Build.VERSION.SDK_INT >= 28) isFallbackLineSpacing = true
                        }, LinearLayout.LayoutParams(cellWidth, nameLine2Px))
                    } else {
                        addView(label(choice.label, 11f, if (isSelected) accent else ink).apply {
                            gravity = Gravity.CENTER
                            maxLines = 2
                            ellipsize = android.text.TextUtils.TruncateAt.END
                            if (android.os.Build.VERSION.SDK_INT >= 28) isFallbackLineSpacing = true
                        }, LinearLayout.LayoutParams(cellWidth, nameWidePx).apply { topMargin = dp(2) })
                    }
                    setOnFocusChangeListener { _, focused -> thumb.background = characterThumbBackground(frameColor, focused) }
                    setOnClickListener {
                        runCatching { save(index) }.onFailure {
                            android.widget.Toast.makeText(this@NativeSettingsActivity,
                                NativeLanguage.text(this@NativeSettingsActivity, "設定を保存できませんでした。空き容量を確認してください"),
                                android.widget.Toast.LENGTH_LONG).show()
                        }.onSuccess {
                            refreshChoiceValues()
                            pickerDialog?.dismiss()
                        }
                    }
                }
                cellViews += cell
                thumbViews += imageFile?.let { image to it }
                rowLayout.addView(cell, LinearLayout.LayoutParams(cellWidth, -2).apply {
                    if (columnIndex < rowChoices.size - 1) marginEnd = gapPx
                })
            }
            rowViews += rowLayout
            rows.addView(rowLayout, LinearLayout.LayoutParams(-1, -2).apply {
                if (rowIndex < (choices.size - 1) / columns) bottomMargin = gapPx
            })
        }
        val rowCount = (choices.size + columns - 1) / columns
        val contentHeight = dp(4) + dp(12) + rowCount * cellHeight +
            (rowCount - 1).coerceAtLeast(0) * gapPx
        val listHeight = minOf(contentHeight,
            (screen.heightPixels * 0.88f).toInt() - dp(108)).coerceAtLeast(dp(144))
        val scroll = ScrollView(this).apply {
            isVerticalFadingEdgeEnabled = true
            setFadingEdgeLength(dp(16))
            clipToPadding = false
            setPadding(0, dp(4), 0, dp(12))
            addView(rows)
        }
        fun loadVisible() {
            val viewportTop = scroll.scrollY
            val viewportBottom = viewportTop + scroll.height
            val margin = cellHeight + gapPx
            rowViews.forEachIndexed { rowIndex, row ->
                val rowTop = row.top + dp(4)
                val rowBottom = row.bottom + dp(4)
                if (rowBottom <= viewportTop - margin || rowTop >= viewportBottom + margin) return@forEachIndexed
                val first = rowIndex * columns
                val last = minOf(first + columns, thumbViews.size)
                for (index in first until last) {
                    val (image, file) = thumbViews[index] ?: continue
                    loader.load(image, file, decodeWidth, decodeHeight)
                }
            }
        }
        scroll.setOnScrollChangeListener { _, _, _, _, _ -> loadVisible() }
        val titleView = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(20), dp(16), dp(20), dp(4))
            addView(label(title, 18f, ink))
            if (selected in choices.indices) {
                val selectedLabel = choices[selected].label
                val selectedParts = characterNameParts(selectedLabel)
                val titleName = if (selectedParts != null) selectedParts.first + " / " + selectedParts.second
                    else selectedLabel.substringBefore("\n").trim()
                addView(label(titleName, 13f, accent).apply {
                    gravity = Gravity.END
                    maxLines = 1
                    ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
                }, LinearLayout.LayoutParams(0, -2, 1f).apply { marginStart = dp(12) })
            }
        }
        val dialog = NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert)
            .setCustomTitle(titleView)
            .setView(scroll)
            .setNegativeButton(NativeLanguage.text(this, "閉じる"), null).create()
        pickerDialog = dialog
        dialog.setOnShowListener {
            dialog.window?.setBackgroundDrawable(rounded(Color.WHITE, 20))
            dialog.window?.setLayout(dialogWidth,
                android.view.WindowManager.LayoutParams.WRAP_CONTENT)
            dialog.getButton(AlertDialog.BUTTON_NEGATIVE).apply {
                setTextColor(accent)
                typeface = bodyFont
            }
            scroll.layoutParams = FrameLayout.LayoutParams(-1, listHeight)
            if (selected in cellViews.indices) {
                val selectedRow = rowViews[selected / columns]
                scroll.post {
                    val rowTop = selectedRow.top + dp(4)
                    val fitsAtTop = rowTop >= scroll.scrollY &&
                        rowTop + selectedRow.height <= scroll.scrollY + scroll.height
                    if (!fitsAtTop) {
                        val target = (rowTop - (scroll.height - selectedRow.height) / 2).coerceAtLeast(0)
                        scroll.scrollTo(0, target)
                    }
                    cellViews[selected].requestFocus()
                    loadVisible()
                }
            } else {
                scroll.post { loadVisible() }
            }
        }
        dialog.setOnDismissListener {
            loader.close()
            if (pickerDialog === dialog) pickerDialog = null
        }
        dialog.show()
    }

    private var pickerDialog: AlertDialog? = null

    /** Standing-picture frame background; a focused cell draws the accent stroke inside the frame. */
    private fun characterThumbBackground(color: Int, focused: Boolean): android.graphics.drawable.GradientDrawable =
        android.graphics.drawable.GradientDrawable().apply {
            cornerRadius = dp(10).toFloat()
            setColor(color)
            if (focused) setStroke(dp(2), accent)
        }

    /** Press feedback for a whole grid cell; the frame itself carries the selected/focused tones. */
    private fun characterCellBackground(): android.graphics.drawable.Drawable =
        android.graphics.drawable.RippleDrawable(
            android.content.res.ColorStateList.valueOf(0x24147D83),
            rounded(Color.TRANSPARENT, 10), rounded(Color.WHITE, 10))

    /** Accent disc with a white tick, marking the currently selected character. */
    private class CharacterCheckView(context: android.content.Context) : View(context) {
        private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
        private val tick = android.graphics.Path()
        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val radius = minOf(width, height) / 2f
            paint.style = android.graphics.Paint.Style.FILL
            paint.color = Color.WHITE
            canvas.drawCircle(width / 2f, height / 2f, radius, paint)
            paint.color = NativeChrome.ACCENT
            canvas.drawCircle(width / 2f, height / 2f, radius * 0.8f, paint)
            paint.style = android.graphics.Paint.Style.STROKE
            paint.color = Color.WHITE
            paint.strokeWidth = radius * 0.28f
            paint.strokeCap = android.graphics.Paint.Cap.ROUND
            paint.strokeJoin = android.graphics.Paint.Join.ROUND
            tick.reset()
            tick.moveTo(width * 0.30f, height * 0.53f)
            tick.lineTo(width * 0.44f, height * 0.68f)
            tick.lineTo(width * 0.72f, height * 0.36f)
            canvas.drawPath(tick, paint)
        }
    }

    private fun chooseSkin() {
        val skins = NativeSkin.refreshAvailable(this)
        showPicker("スキン", skins.map { it.label }, skins.indexOfFirst { it.id == activeSkinId }) { index ->
            NativeStorageGate.action(this) { check(NativeSkin.select(this, skins[index].id)) }
        }
    }

    private data class PackChoice(val number: Int, val label: String)

    private fun packChoices(notes: Boolean): List<PackChoice> {
        val folder = if (notes) "Notes Skin (Taiko)" else "Judges Skin"
        val root = java.io.File(NativeSkin.ensure(this), "Graphics/5_Game/$folder")
        return root.listFiles().orEmpty()
            .filter { it.isDirectory && it.name.toIntOrNull() != null }
            .sortedBy { it.name.toInt() }
            .map { directory ->
                val fallback = if (notes) "ノーツパック ${directory.name}" else "判定パック ${directory.name}"
                PackChoice(directory.name.toInt(), packName(directory, fallback))
            }
    }

    private fun packName(directory: java.io.File, fallback: String): String = runCatching {
        val definition = JSONObject(java.io.File(directory, "Definition.json").readText())
        definition.optJSONObject("Name")?.optJSONObject("strings")
            ?.optString("default")?.takeIf { it.isNotBlank() } ?: fallback
    }.getOrDefault(fallback)

    private fun packLabel(notes: Boolean): String {
        val selected = if (notes) NativePlayerPreferences.notesPack(this) else NativePlayerPreferences.judgesPack(this)
        return NativeStorageGate.optional("—") { packChoices(notes).firstOrNull { it.number == selected }?.label ?: "標準" }
    }

    private fun choosePack(notes: Boolean) = NativeStorageGate.action(this) {
        val choices = packChoices(notes)
        if (choices.isEmpty()) {
            NativeDialogBuilder(this).setTitle(if (notes) "ノーツパック" else "判定パック")
                .setMessage("このスキンには選択できるパックがありません")
                .setPositiveButton(NativeLanguage.text(this, "閉じる"), null).show()
            return@action
        }
        val selected = if (notes) NativePlayerPreferences.notesPack(this) else NativePlayerPreferences.judgesPack(this)
        showPicker(if (notes) "ノーツパック" else "判定パック", choices.map { it.label },
            choices.indexOfFirst { it.number == selected }) { index ->
            NativePlayerPreferences.save(this, if (notes) "notes-pack" else "judges-pack", choices[index].number)
        }
    }

    private fun editSkinConfig() = NativeStorageGate.action(this) {
        val directory = java.io.File(NativeSkin.ensure(this))
        val file = java.io.File(directory, "SkinConfig.ini")
        if (!file.isFile) {
            android.widget.Toast.makeText(this, "SkinConfig.ini が見つかりません", android.widget.Toast.LENGTH_LONG).show()
            return@action
        }
        NativeTextEditor.show(this, file, "SkinConfig.ini") {
            NativeSkin.refreshAvailable(this)
            refreshChoiceValues()
        }
    }

    private fun showPicker(title: String, choices: List<String>, selected: Int, save: (Int) -> Unit) {
        val dialog = NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert)
            .setCustomTitle(label(title, 18f, ink).apply { setPadding(dp(24), dp(20), dp(24), dp(12)) })
            .setSingleChoiceItems(choices.map { NativeLanguage.text(this,it) }.toTypedArray(), selected) { dialog, index ->
                runCatching { save(index) }.onFailure {
                    android.widget.Toast.makeText(this, NativeLanguage.text(this,"設定を保存できませんでした。空き容量を確認してください"), android.widget.Toast.LENGTH_LONG).show()
                    return@setSingleChoiceItems
                }
                dialog.dismiss()
                refreshChoiceValues()
            }.setNegativeButton(NativeLanguage.text(this,"閉じる"), null).create()
        dialog.setOnShowListener {
            dialog.window?.setBackgroundDrawable(rounded(Color.WHITE, 20))
            dialog.getButton(AlertDialog.BUTTON_NEGATIVE).apply {
                setTextColor(accent)
                typeface = bodyFont
            }
        }
        dialog.show()
    }

    private fun matchWidth() = LinearLayout.LayoutParams(-1, -2)

    private fun showFolders(kind: String) = NativeFolderDialogs.show(this, kind,
        pick = { pendingFolderKind = kind; startActivityForResult(it, 601) },
        work = ::folderWork)

    private fun folderWork(action: (android.content.Context) -> Unit) {
        val progress = NativeDialogBuilder(this).setMessage("読み込み中").setCancelable(false).create()
        folderProgress = progress
        progress.show()
        val context = applicationContext
        Thread({
            val result = runCatching {
                val changed = runCatching { action(context) }
                NativeContent.reconcileSelections(NativeContent.root(context))
                NativeContent.reload(NativeContent.root(context))
                NativeSkin.refreshAvailable(context)
                changed.getOrThrow()
            }
            runOnUiThread {
                progress.dismiss()
                folderProgress = null
                if (!isFinishing && !isDestroyed) {
                    result.fold(onSuccess = { recreate() }, onFailure = {
                        NativeDialogBuilder(this).setMessage(if (it is NativeSongImporter.ImportError) it.message
                            else "追加・読み込みができません。アクセス権と空き容量を確認してください。")
                            .setPositiveButton("閉じる", null).show()
                        android.util.Log.e("TjaFolders", "Folder update failed", it)
                    })
                }
            }
        }, "TjaFolderSync").start()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString("settingsCategory",category)
        outState.putString("pendingFolderKind", pendingFolderKind)
        super.onSaveInstanceState(outState)
    }

    @Deprecated("Platform folder picker contract")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != 601) return
        val kind = pendingFolderKind; pendingFolderKind = null
        val uri = data?.data
        if (resultCode == RESULT_OK && kind != null && uri != null) folderWork { NativeFolderSources.add(it, kind, uri) }
    }

    private fun sectionWidth() = matchWidth().apply { topMargin = dp(12) }
    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean =
        NativeMenuDrum.key(this, event) || super.dispatchKeyEvent(event)

    private fun close() = NativeWindow.finishWithoutTransition(this)
    // API 33+ uses OnBackInvokedCallback; this is the pre-33 fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Deprecated("Legacy back fallback; the API 33+ callback is registered separately")
    override fun onBackPressed() = close()
    override fun onPause() {
        if (configAudioHandle != 0L) {
            NativeMenuAudioPlayer.shared(this).pause()
            NativeBridge.nativeMenuAudioEvent(configAudioHandle, 10)
            configAudioHandle = 0L
        }
        super.onPause()
    }
    override fun onResume() {
        super.onResume()
        configAudioHandle = NativeBridge.nativeMenuAudioOwner()
        if (configAudioHandle != 0L) {
            NativeBridge.nativeMenuAudioEvent(configAudioHandle, 9)
            NativeMenuAudioPlayer.shared(this).resume(configAudioHandle)
        }
    }
    override fun onDestroy() {
        folderProgress?.dismiss()
        folderProgress = null
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            systemBackCallback = null
        }
        super.onDestroy()
    }
    private fun dp(value: Int): Int = NativeChrome.dp(this, value)
    companion object {
        const val EXTRA_INITIAL_CATEGORY = "initialSettingsCategory"
        const val EXTRA_ACTION = "settingsAction"
        const val ACTION_IMPORT = "importSongs"
    }
}
