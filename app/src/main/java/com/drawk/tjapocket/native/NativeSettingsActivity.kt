package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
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
            .getBoolean(TOUCH_VISIBLE, false)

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

    fun options(context: android.content.Context, defaultAuto: Boolean = false): String {
        val preferences = context.getSharedPreferences(FILE, android.content.Context.MODE_PRIVATE)
        val values = NativeBridge.nativeResolvePlayOptions(preferences.getString(OPTIONS, null).orEmpty(),
            autoPlay(context, defaultAuto)).split(',').toMutableList()
        val root = NativeContent.root(context)
        val banks = NativeContent.choices(root, "HitSounds")
        values[10] = banks.indexOfFirst { it.id == NativeContent.selected(root, "HitSounds") }.coerceAtLeast(0).toString()
        return values.joinToString(",")
    }

    fun saveOptions(context: android.content.Context, encoded: String) {
        val values = encoded.split(',').map { it.toInt() }
        require(values.size == 13)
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
    private val density get() = resources.displayMetrics.density
    private val ink = NativeChrome.INK
    private val muted = NativeChrome.MUTED
    private val accent = NativeChrome.ACCENT
    private val rule = 0xFFE1E9ED.toInt()
    private lateinit var fitButton: TextView
    private lateinit var stretchButton: TextView
    private val choiceValues = mutableMapOf<String, TextView>()
    private val actorRows = listOf("Characters" to "キャラクター", "PuchiChara" to "プチキャラ")
    private var host: NativeStageHost? = null
    private var adBanner: NativeAdBannerView? = null
    private var privacyOptionsRow: View? = null
    private var systemBackCallback: android.window.OnBackInvokedCallback? = null
    private val selectHandle get() = intent.getLongExtra(NativeDifficultyActivity.EXTRA_SELECT_HANDLE, 0L)
    private val activeSkinId get() = NativeSkin.selectedId(this)
    private val bodyFont by lazy { NativeChrome.font(this) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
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
                    contentDescription = "戻る"
                    isFocusable = true
                    setOnClickListener { close() }
                }, LinearLayout.LayoutParams(dp(40), dp(40)))
                addView(label("設定", 24f, ink).apply {
                    typeface = Typeface.create("sans-serif-rounded", Typeface.BOLD)
                    setPadding(dp(14), 0, 0, 0)
                }, LinearLayout.LayoutParams(0, -2, 1f))
                addView(label("曲を追加  ›", 12f, accent).apply {
                    gravity = Gravity.CENTER
                    background = interactive(Color.WHITE, 12)
                    isEnabled = selectHandle != 0L
                    isFocusable = true
                    contentDescription = "曲を追加"
                    alpha = if (isEnabled) 1f else 0.45f
                    setOnClickListener {
                        setResult(RESULT_OK, android.content.Intent().putExtra(EXTRA_ACTION, ACTION_IMPORT))
                        close()
                    }
                }, LinearLayout.LayoutParams(dp(112), dp(40)))
            }, matchWidth())
            val narrow = resources.configuration.screenWidthDp < 640
            val columns = LinearLayout(this@NativeSettingsActivity).apply {
                orientation = if (narrow) LinearLayout.VERTICAL else LinearLayout.HORIZONTAL
            }
            val appearance = section("外観とサウンド").apply {
                val skin = NativeSkin.available(this@NativeSettingsActivity).firstOrNull { it.id == activeSkinId }
                addView(choiceRow("スキン", skin?.label ?: "標準スキン") { chooseSkin() })
                divider(this)
                addView(choiceRow("フォント", fontLabel()) { chooseFont() })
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
            }
            val timingSection = section("位置とタイミング").apply {
                val preview = JudgeOffsetPreview(this@NativeSettingsActivity)
                addView(preview, LinearLayout.LayoutParams(-1, dp(92)))
                addView(sliderRow("判定位置", "judge-offset", NativePlayerPreferences.judgeOffset(this@NativeSettingsActivity), -250, 250, "px") { preview.invalidate() })
                addView(sliderRow("音符位置", "note-offset-ms", NativePlayerPreferences.noteOffset(this@NativeSettingsActivity), -500, 500, "ms"))
                addView(label("＋で音符の到着を遅く、−で早く", 11f, muted).apply { setPadding(dp(16), 0, dp(16), dp(12)) })
            }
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
                        addView(choiceRow(title, choices.getOrElse(values[index].toInt()) { "標準" }) { choosePlayOption(title, index, choices) })
                    }
                }, matchWidth())
                addView(section("音量").apply {
                    addView(sliderRow("曲音量", "music-volume", NativePlayerPreferences.music(this@NativeSettingsActivity), 0, 100, "%"))
                    addView(sliderRow("効果音音量", "effects-volume", NativePlayerPreferences.effects(this@NativeSettingsActivity), 0, 100, "%"))
                }, sectionWidth())
                leftColumn.addView(section("コントローラー").apply {
                    for ((pad, name) in listOf("左面", "右面", "左縁", "右縁").withIndex()) {
                        if (pad > 0) divider(this)
                        addView(choiceRow(name, bindingLabel(pad)) { chooseController(pad, name) })
                    }
                }, sectionWidth())
                leftColumn.addView(section("操作用太鼓と表示").apply {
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
                                value.text = "太鼓の濃さ  $progress%"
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
                            android.widget.Toast.makeText(this@NativeSettingsActivity, "ページを開けません", android.widget.Toast.LENGTH_SHORT).show()
                        }
                    })
                    addView(privacyRow)
                }
                leftColumn.addView(privacySection, sectionWidth())

            }
            columns.addView(leftColumn, if (narrow) matchWidth() else LinearLayout.LayoutParams(0, -2, 1f))
            columns.addView(controls, (if (narrow) matchWidth() else LinearLayout.LayoutParams(0, -2, 1f)).apply {
                if (narrow) topMargin = dp(12) else marginStart = dp(20)
            })
            addView(columns, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(12) })
            addView(timingSection, sectionWidth())
        }
        val scroll = ScrollView(this).apply {
            isFillViewport = true
            clipToPadding = false
            setPadding(0, dp(8), 0, 0)
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(content)
        }
        val banner = NativeAdBannerView(this).also { adBanner = it }
        val page = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(banner, LinearLayout.LayoutParams(-1, dp(90)).apply {
                setMargins(dp(12), dp(6), dp(12), dp(2))
            })
            addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        }
        root.addView(page, FrameLayout.LayoutParams(-1, -1))
        setContentView(root)
        root.setBackgroundColor(0xFFEDF3F5.toInt())
        updateAspectButtons()
        NativeAds.requestConsent(this) {
            if (!isFinishing && !isDestroyed) {
                privacyOptionsRow?.visibility = if (NativeAds.isPrivacyOptionsRequired()) View.VISIBLE else View.GONE
                banner.refresh()
            }
        }
    }

    private fun section(title: String) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = rounded(Color.WHITE, 16)
        addView(label(title, 11f, accent).apply { letterSpacing = 0.06f; setPadding(dp(16), dp(10), dp(16), dp(6)) })
    }

    private fun sliderRow(title: String, key: String, initial: Int, min: Int, max: Int, unit: String,
                          changed: () -> Unit = {}): View = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(12), dp(8), dp(12), dp(8))
        val caption = label("$title  $initial$unit", 12f, ink)
        addView(caption)
        addView(SeekBar(this@NativeSettingsActivity).apply {
            this.max = max - min; progress = initial - min; contentDescription = title
            progressTintList = android.content.res.ColorStateList.valueOf(accent)
            thumbTintList = android.content.res.ColorStateList.valueOf(accent)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, progress: Int, fromUser: Boolean) {
                    val value = progress + min
                    caption.text = "$title  ${if (value > 0 && min < 0) "+" else ""}$value$unit"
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
        }, LinearLayout.LayoutParams(-1, dp(32)))
    }

    private fun choosePlayOption(title: String, index: Int, choices: List<String>) {
        val values = PlayOptionPreferences.options(this).split(',').toMutableList()
        showPicker(title, choices, values[index].toInt()) { selected ->
            values[index] = selected.toString()
            PlayOptionPreferences.saveOptions(this, values.joinToString(","))
            if (index == 10) {
                val root = NativeContent.ensure(this)
                NativeContent.choices(root, "HitSounds").getOrNull(selected)?.let { NativeContent.select(root, "HitSounds", it.id) }
            }
            choiceValues[title]?.text = choices[selected]
        }
    }

    private fun bindingLabel(pad: Int) = NativePlayerPreferences.bindings(this, pad)
        .joinToString(" / ") { android.view.KeyEvent.keyCodeToString(it).removePrefix("KEYCODE_") }.ifEmpty { "未登録" }

    private fun chooseController(pad: Int, title: String) {
        val codes = NativePlayerPreferences.bindings(this, pad).toMutableList()
        val message = label("登録するキー・ボタンを押してください\n${bindingLabel(pad)}\n${codes.size} / 4", 14f, ink).apply { setPadding(dp(24), dp(12), dp(24), dp(12)) }
        val dialog = AlertDialog.Builder(this, android.R.style.Theme_Material_Light_Dialog_Alert)
            .setTitle(title).setView(message).setNeutralButton("すべて解除") { _, _ ->
                NativePlayerPreferences.bind(this, pad, emptyList()); choiceValues[title]?.text = bindingLabel(pad)
            }.setPositiveButton("閉じる", null).create()
        dialog.setOnKeyListener { _, code, event ->
            if (code == android.view.KeyEvent.KEYCODE_BACK) false else {
                if (event.action == android.view.KeyEvent.ACTION_DOWN && event.repeatCount == 0 && code > 0) {
                    if (code !in codes && codes.size < 4) codes.add(code)
                    NativePlayerPreferences.bind(this, pad, codes)
                    message.text = "登録するキー・ボタンを押してください\n${bindingLabel(pad)}\n${codes.size} / 4"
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

    private fun choiceRow(title: String, value: String, action: () -> Unit) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(48)
        setPadding(dp(16), dp(6), dp(14), dp(6))
        background = interactive(Color.TRANSPARENT, 12)
        isFocusable = true
        contentDescription = title
        addView(label(title, 13f, ink), LinearLayout.LayoutParams(dp(102), -2))
        addView(label(value, 12f, muted).apply {
            choiceValues[title] = this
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
            contentDescription = title
            isChecked = checked
            val states = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
            thumbTintList = android.content.res.ColorStateList(states, intArrayOf(accent, muted))
            trackTintList = android.content.res.ColorStateList(states, intArrayOf(0xFFB8DCDD.toInt(), rule))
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

    private fun label(text: String, size: Float, color: Int) = TextView(this).apply {
        this.text = text
        textSize = size
        typeface = bodyFont
        setTextColor(color)
        includeFontPadding = false
    }

    private fun rounded(color: Int, radius: Int) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
    }

    private fun interactive(color: Int, radius: Int): android.graphics.drawable.Drawable {
        val states = android.graphics.drawable.StateListDrawable().apply {
            addState(intArrayOf(android.R.attr.state_focused), rounded(if (color == accent) 0xFF0F6168.toInt() else 0xFFD5ECEE.toInt(), radius))
            addState(intArrayOf(), rounded(color, radius))
        }
        return android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x24147D83), states, rounded(Color.WHITE, radius))
    }

    private fun refreshChoiceValues() {
        choiceValues["スキン"]?.text = NativeSkin.available(this).firstOrNull { it.id == activeSkinId }?.label
        choiceValues["フォント"]?.text = fontLabel()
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
            AlertDialog.Builder(this, android.R.style.Theme_Material_Light_Dialog_Alert).setTitle(title)
                .setMessage("選択できるデータがありません").setPositiveButton("閉じる", null).show()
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
        val dialog = AlertDialog.Builder(this, android.R.style.Theme_Material_Light_Dialog_Alert)
            .setCustomTitle(label(title, 18f, ink).apply { setPadding(dp(24), dp(20), dp(24), dp(12)) })
            .setSingleChoiceItems(choices.toTypedArray(), selected) { dialog, index ->
                runCatching { save(index) }.onFailure {
                    android.widget.Toast.makeText(this, "設定を保存できませんでした。空き容量を確認してください", android.widget.Toast.LENGTH_LONG).show()
                    return@setSingleChoiceItems
                }
                dialog.dismiss()
                refreshChoiceValues()
            }.setNegativeButton("閉じる", null).create()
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
    private fun sectionWidth() = matchWidth().apply { topMargin = dp(12) }
    private fun close() = NativeWindow.finishWithoutTransition(this)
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
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            systemBackCallback = null
        }
        adBanner?.destroyAd()
        adBanner = null
        super.onDestroy()
    }
    private fun dp(value: Int): Int = (value * density).toInt().coerceAtLeast(1)
    companion object {
        const val EXTRA_ACTION = "settingsAction"
        const val ACTION_IMPORT = "importSongs"
    }
}
