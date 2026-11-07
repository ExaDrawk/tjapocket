package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView

internal object NativeDisplayPreferences {
    private const val FILE = "game-settings"
    private const val TOUCH_VISIBLE = "touch-drum-visible"
    private const val TOUCH_OPACITY = "touch-drum-opacity"

    fun touchDrumVisible(context: android.content.Context): Boolean =
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .getBoolean(TOUCH_VISIBLE, true)

    fun touchDrumOpacity(context: android.content.Context): Float? {
        val preferences = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
        return if (preferences.contains(TOUCH_OPACITY)) {
            preferences.getFloat(TOUCH_OPACITY, 0.22f).coerceIn(0f, 1f)
        } else null
    }

    fun saveTouchDrumVisible(context: android.content.Context, visible: Boolean) {
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .edit().putBoolean(TOUCH_VISIBLE, visible).apply()
    }

    fun saveTouchDrumOpacity(context: android.content.Context, opacity: Float) {
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .edit().putFloat(TOUCH_OPACITY, opacity.coerceIn(0f, 1f)).apply()
    }
}

internal object PlayOptionPreferences {
    private const val FILE = "play-options"
    private const val AUTO_PLAY = "auto-play"
    private const val OPTIONS = "source-options"

    fun training(context: android.content.Context): Boolean =
        context.getSharedPreferences("game-settings", android.content.Context.MODE_PRIVATE).getBoolean("training-mode", false)

    fun saveTraining(context: android.content.Context, enabled: Boolean) {
        context.getSharedPreferences("game-settings", android.content.Context.MODE_PRIVATE)
            .edit().putBoolean("training-mode", enabled).apply()
    }

    fun options(context: android.content.Context, defaultAuto: Boolean = false): String {
        val preferences = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
        val values = NativeBridge.nativeResolvePlayOptions(preferences.getString(OPTIONS, null).orEmpty(),
            autoPlay(context, defaultAuto)).split(',').toMutableList()
        values[7] = if (training(context)) "1" else "0"
        val root = NativeContent.root(context)
        val banks = NativeContent.choices(root, "HitSounds")
        values[10] = banks.indexOfFirst { it.id == NativeContent.selected(root, "HitSounds") }.coerceAtLeast(0).toString()
        return values.joinToString(",")
    }

    fun saveOptions(context: android.content.Context, encoded: String) {
        val previous = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE).getString(OPTIONS,null)?.split(',')
        val values = encoded.split(',').map { it.toInt() }
        for (index in listOf(0,9)) if (previous?.getOrNull(index)?.let { it != values[index].toString() } == true) NativePlayerPreferences.saveCustomSpeed(context,index,null)
        require(values.size == 13)
        require(values[7] in 0..1)
        saveTraining(context, values[7] == 1)
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE).edit()
            .putString(OPTIONS, encoded).putBoolean(AUTO_PLAY, values[8] == 1).apply()
    }

    fun autoPlay(context: android.content.Context, default: Boolean = false): Boolean =
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .getBoolean(AUTO_PLAY, default)

    fun saveAutoPlay(context: android.content.Context, enabled: Boolean) {
        context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
            .edit().putBoolean(AUTO_PLAY, enabled).apply()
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
    val FILTER_LABELS = arrayOf("すべて", "最近遊んだ曲", "段位道場", "太鼓タワー")
    private val FILTER_VALUES = intArrayOf(FILTER_ALL, FILTER_RECENT, FILTER_DAN, FILTER_TOWER)
    val SORT_LABELS = arrayOf(
        "パス昇順", "パス降順", "曲名昇順", "曲名降順",
        "副題昇順", "副題降順", "難易度昇順", "難易度降順", "最近遊んだ順",
    )

    fun currentFilterValue(storedValue: Int): Int = when (storedValue) {
        FILTER_LEGACY_FAVORITES -> FILTER_ALL
        FILTER_RECENT, FILTER_DAN, FILTER_TOWER -> storedValue
        else -> FILTER_ALL
    }

    fun filterIndex(storedValue: Int): Int =
        FILTER_VALUES.indexOf(currentFilterValue(storedValue)).coerceAtLeast(0)

    fun filterValueAt(index: Int): Int = FILTER_VALUES.getOrElse(index) { FILTER_ALL }

    fun filterLabel(storedValue: Int): String = FILTER_LABELS[filterIndex(storedValue)]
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
    private var adBanner: NativeAdBannerView? = null
    private var privacyOptionsRow: View? = null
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
        category = savedInstanceState?.getString("settingsCategory") ?: "演奏"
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
                }, LinearLayout.LayoutParams(0, -2, 1f))
                listOf("ファイル管理" to "files","曲管理" to "songs").forEach { (title,mode)->
                    addView(label(title,13f,accent).apply {
                        gravity=Gravity.CENTER;isFocusable=true;setPadding(dp(12),0,dp(12),0)
                        background=interactive(Color.WHITE,8)
                        setOnClickListener {startActivity(Intent(this@NativeSettingsActivity,NativeSongsActivity::class.java).putExtra("view",mode))}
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
                addView(choiceRow("フォント", fontLabel()) { chooseFont() })
                divider(this)
                addView(choiceRow("言語", NativeLanguage.currentLabel(this@NativeSettingsActivity)) {
                    showPicker("言語", NativeLanguage.names(this@NativeSettingsActivity), NativeLanguage.index(this@NativeSettingsActivity)) { selected ->
                        NativeLanguage.save(this@NativeSettingsActivity, selected)
                        recreate()
                    }
                })
                val rootDirectory = NativeContent.ensure(this@NativeSettingsActivity)
                val skinDirectory = java.io.File(NativeSkin.ensure(this@NativeSettingsActivity))
                for ((kind, title) in actorRows) {
                    divider(this)
                    val choices = NativeContent.choices(rootDirectory, kind, skinDirectory)
                    val selected = NativeContent.selected(rootDirectory, kind, skinDirectory)
                    addView(choiceRow(title, choices.firstOrNull { it.id == selected }?.label ?: "なし") { chooseActor(kind, title) })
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
                    val foldersRoot = NativeContent.ensure(this@NativeSettingsActivity)
                    NativeFolderSources.kinds.filterKeys { it != "Songs" }.forEach { (kind, title) ->
                        val count = NativeFolderSources.sources(foldersRoot, kind).size +
                            if (NativeFolderSources.defaultEnabled(foldersRoot, kind)) 1 else 0
                        addView(choiceRow(title, NativeLanguage.format(this@NativeSettingsActivity,"%d フォルダ",count), key = "folder:$kind") { showFolders(kind) })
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
                    val rows = NativeBridge.nativePlayOptionRows(NativeSkin.ensure(this@NativeSettingsActivity), encoded)
                    val values = encoded.split(',')
                    for (i in rows.indices) {
                        val row = rows[i].split('\n')
                        val index = row[1].toInt()
                        val choices = row.drop(2)
                        val title = if (index == 8) "オート" else row[0]
                        if (i > 0) divider(this)
                        addView(choiceRow(title, NativePlayerPreferences.customSpeed(this@NativeSettingsActivity,index)?.toString() ?: choices.getOrElse(values[index].toInt()) { "標準" }) { choosePlayOption(title, index, choices) })
                    }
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
                addView(section("特訓モード").apply {
                    val prefs=getSharedPreferences("game-settings",MODE_PRIVATE)
                    addView(toggleRow("特訓モード",PlayOptionPreferences.training(this@NativeSettingsActivity)) {
                        PlayOptionPreferences.saveTraining(this@NativeSettingsActivity,it)
                        choiceValues["ゲームモード"]?.text =
                            NativeLanguage.text(this@NativeSettingsActivity,if(it) "特訓モード" else "なし")
                    }.also { trainingModeSwitch = it.getChildAt(1) as Switch })
                    addView(sliderRow("小節スキップ数","training-skip-measures",prefs.getInt("training-skip-measures",0),0,9999,""))
                    addView(sliderRow("5連打の受付時間","training-mash-interval",prefs.getInt("training-mash-interval",750),1,10000,"ms"))
                    addView(label("停止中に縁を5回叩くと目印へ移動",11f,muted))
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
                        getSharedPreferences("game-settings",MODE_PRIVATE).edit().putBoolean("show-fps",it).apply()
                    })

                    addView(toggleRow("太鼓のイラスト", NativeDisplayPreferences.touchDrumVisible(this@NativeSettingsActivity)) {
                        NativeDisplayPreferences.saveTouchDrumVisible(this@NativeSettingsActivity, it)
                    })
                    val opacity = NativeDisplayPreferences.touchDrumOpacity(this@NativeSettingsActivity) ?: 0.22f
                    val value = label("太鼓の濃さ  ${(opacity * 100).toInt()}%", 11f, muted)
                    addView(value, LinearLayout.LayoutParams(-1, -2).apply { setMargins(dp(16), 0, dp(16), 0) })
                    addView(SeekBar(this@NativeSettingsActivity).apply {
                        max = 100
                        progress = (opacity * 100).toInt()
                        progressTintList = android.content.res.ColorStateList.valueOf(accent)
                        thumbTintList = android.content.res.ColorStateList.valueOf(accent)
                        contentDescription = "太鼓の表示の濃さ"
                        setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                                value.text = NativeLanguage.text(this@NativeSettingsActivity,"太鼓の濃さ")+"  $progress%"
                                if (fromUser) NativeDisplayPreferences.saveTouchDrumOpacity(this@NativeSettingsActivity, progress / 100f)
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
                val privacyRow = choiceRow("広告のプライバシー設定", "開く") {
                    NativeAds.showPrivacyOptions(this@NativeSettingsActivity) {
                        adBanner?.refresh()
                    }
                }.apply {
                    visibility = if (NativeAds.isPrivacyOptionsRequired()) View.VISIBLE else View.GONE
                }
                privacyOptionsRow = privacyRow
                val privacySection = section("プライバシー").apply {
                    addView(choiceRow("プライバシーポリシー", "開く") {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://exadrawk.github.io/tjapocket-privacy/")))
                        } catch (_: ActivityNotFoundException) {
                            android.widget.Toast.makeText(this@NativeSettingsActivity, NativeLanguage.text(this@NativeSettingsActivity,"ページを開けません"), android.widget.Toast.LENGTH_SHORT).show()
                        }
                    })
                    addView(privacyRow)
                }
                addView(privacySection, sectionWidth())
                addView(section("アプリ情報").apply {
                    addView(choiceRow("オープンソースライセンス", "開く") {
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
        val banner = NativeAdBannerView(this).also { it.fixedBanner=true;adBanner = it }
        val adSize=com.google.android.gms.ads.AdSize.BANNER
        val adWidth=adSize.getWidthInPixels(this)
        val adHeight=adSize.getHeightInPixels(this)
        scroll.setBackgroundColor(NativeChrome.BACKGROUND)
        // Draw the full viewport; trailing scroll space keeps the last row reachable above the ad.
        scroll.setPadding(dp(24), dp(8), dp(24), adHeight)
        val settingsPage=FrameLayout(this).apply {
            setBackgroundColor(NativeChrome.BACKGROUND)
            val layout=LinearLayout(this@NativeSettingsActivity).apply {
                orientation=LinearLayout.VERTICAL
                addView(content,LinearLayout.LayoutParams(-1,-2))
                addView(scroll,LinearLayout.LayoutParams(-1,0,1f))
            }
            addView(layout,FrameLayout.LayoutParams(-1,-1))
        }
        root.addView(NativeSettingsViewport(this,settingsPage),FrameLayout.LayoutParams(-1,-1))
        root.addView(banner,FrameLayout.LayoutParams(adWidth,adHeight,Gravity.BOTTOM or Gravity.END))
        if(com.drawk.tjapocket.BuildConfig.DEBUG) banner.addOnLayoutChangeListener { _,l,t,r,b,_,_,_,_ ->
            android.util.Log.i("TjaSettingsLayout","ad=${r-l}x${b-t} bounds=$l,$t,$r,$b root=${root.width}x${root.height} dp=320x50 leftAd=false")
        }
        setContentView(root)
        filterSections()
        NativeFpsOverlay.install(this)
        root.setBackgroundColor(Color.BLACK)
        updateAspectButtons()
        NativeAds.requestConsent(this) {
            if (!isFinishing && !isDestroyed) {
                privacyOptionsRow?.visibility = if (NativeAds.isPrivacyOptionsRequired()) View.VISIBLE else View.GONE
                banner.refresh()
            }
        }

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
            "演奏" to listOf("演奏オプション"),
            "音とタイミング" to listOf("位置とタイミング","音量","判定とスクロール"),
            "操作" to listOf("コントローラー","操作用太鼓と表示","特訓モード"),
            "外観" to listOf("外観とサウンド","プレイヤー情報"),
            "コンテンツ" to listOf("参照フォルダ"),
            "その他" to listOf("プライバシー","アプリ情報"))
        sections.forEach { (name, view) -> view.visibility=if (name in groups.getValue(category)) View.VISIBLE else View.GONE }
        sections.values.mapNotNull { it.parent as? LinearLayout }.distinct().forEach { column ->
            column.visibility=if ((0 until column.childCount).any { column.getChildAt(it).visibility==View.VISIBLE }) View.VISIBLE else View.GONE
        }
    }

    private fun sliderRow(title: String, key: String, initial: Int, min: Int, max: Int, unit: String,
                          changed: () -> Unit = {}): View = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(12), dp(8), dp(12), dp(8))
        val caption = label("$title  $initial$unit", 12f, ink)
        addView(caption)
        val slider = SeekBar(this@NativeSettingsActivity).apply {
            this.max = max - min; progress = initial - min; contentDescription = NativeLanguage.text(this@NativeSettingsActivity,title)
            progressTintList = android.content.res.ColorStateList.valueOf(accent)
            thumbTintList = android.content.res.ColorStateList.valueOf(accent)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                    val value = progress + min
                    caption.text = NativeLanguage.text(this@NativeSettingsActivity,title)+"  ${if (value > 0 && min < 0) "+" else ""}$value$unit"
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
            if (index == 10) {
                val root = NativeContent.ensure(this)
                NativeContent.choices(root, "HitSounds").getOrNull(selected)?.let { NativeContent.select(root, "HitSounds", it.id) }
            }
            choiceValues[title]?.text = NativeLanguage.text(this,choices[selected])
        }
    }

    private fun bindingLabel(pad: Int) = NativePlayerPreferences.bindings(this, pad)
        .joinToString(" / ") { android.view.KeyEvent.keyCodeToString(it).removePrefix("KEYCODE_") }.ifEmpty { "未登録" }

    private fun judgeWindowLabel() = if (NativePlayerPreferences.customJudge(this))
        NativePlayerPreferences.judgeWindows(this).joinToString(" / ", postfix=" ms") else "標準"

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
    @android.annotation.SuppressLint("GestureBackNavigation")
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
        choiceValues["フォント"]?.text = NativeLanguage.text(this,fontLabel())
        val root = NativeContent.ensure(this)
        val skin = java.io.File(NativeSkin.ensure(this))
        for ((kind, title) in actorRows) {
            val selected = NativeContent.selected(root, kind, skin)
            choiceValues[title]?.text = NativeContent.choices(root, kind, skin).firstOrNull { it.id == selected }?.label ?: "なし"
        }
    }

    private fun fontLabel(): String {
        val root = NativeContent.ensure(this)
        val choices = NativeContent.fontChoices(root)
        return choices.firstOrNull { it.id == NativeContent.selectedFont(root) }?.label
            ?: choices.firstOrNull { it.id == "System/_defaults/Fonts/NotoSansJP-Medium.ttf" }?.label ?: "未選択"
    }

    private fun chooseFont() {
        val root = NativeContent.ensure(this)
        val choices = NativeContent.fontChoices(root)
        if (choices.isEmpty()) return
        if (com.drawk.tjapocket.BuildConfig.DEBUG) android.util.Log.i("TjaFont",
            "choices=${choices.size} device=${choices.count { it.id.startsWith("@system") }} missing=${choices.count { !it.directory.isFile || !it.directory.canRead() }}")
        val selected = NativeContent.selectedFont(root).ifEmpty { "System/_defaults/Fonts/NotoSansJP-Medium.ttf" }
        showPicker("フォント", choices.map { it.label },
            choices.indexOfFirst { it.id == selected }) { index ->
            NativeContent.selectFont(root, choices[index].id)
        }
    }

    private fun chooseActor(kind: String, title: String) {
        val root = NativeContent.ensure(this)
        val skin = java.io.File(NativeSkin.ensure(this))
        val choices = NativeContent.choices(root, kind, skin)
        if (choices.isEmpty()) {
            NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert).setTitle(title)
                .setMessage("選択できるデータがありません").setPositiveButton(NativeLanguage.text(this,"閉じる"), null).show()
            return
        }
        showPicker(title, choices.map { it.label }, choices.indexOfFirst { it.id == NativeContent.selected(root, kind, skin) }) { index ->
            NativeContent.select(root, kind, choices[index].id, skin)
        }
    }

    private fun chooseSkin() {
        val skins = NativeSkin.refreshAvailable(this)
        showPicker("スキン", skins.map { it.label }, skins.indexOfFirst { it.id == activeSkinId }) { index ->
            check(NativeSkin.select(this, skins[index].id))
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
    private fun close() = NativeWindow.finishWithoutTransition(this)
    // API 33+ uses OnBackInvokedCallback; this is the pre-33 fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Suppress("DEPRECATION") override fun onBackPressed() = close()
    override fun onPause() {
        if (configAudioHandle != 0L) {
            NativeMenuAudioPlayer.shared(this).pause()
            NativeBridge.nativeMenuAudioEvent(configAudioHandle, 10)
            configAudioHandle = 0L
        }
        adBanner?.pauseAd()
        super.onPause()
    }
    override fun onResume() {
        super.onResume()
        configAudioHandle = NativeBridge.nativeMenuAudioOwner()
        if (configAudioHandle != 0L) {
            NativeBridge.nativeMenuAudioEvent(configAudioHandle, 9)
            NativeMenuAudioPlayer.shared(this).resume(configAudioHandle)
        }
        adBanner?.resumeAd()
    }
    override fun onDestroy() {
        folderProgress?.dismiss()
        folderProgress = null
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            systemBackCallback = null
        }
        adBanner?.destroyAd()
        adBanner = null
        super.onDestroy()
    }
    private fun dp(value: Int): Int = NativeChrome.dp(this, value)
    companion object {
        const val EXTRA_ACTION = "settingsAction"
        const val ACTION_IMPORT = "importSongs"
    }
}
