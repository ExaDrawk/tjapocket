package com.drawk.tjapocket.ui

import android.annotation.SuppressLint
import android.app.AlertDialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.SystemClock
import android.app.Dialog
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewConfiguration
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.TextView
import android.util.TypedValue
import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.data.PlayHistoryEntry
import com.drawk.tjapocket.data.SongEntry
import com.drawk.tjapocket.skin.OpenTaikoAsset
import com.drawk.tjapocket.skin.OpenTaikoSkin
import com.drawk.tjapocket.skin.SkinRect
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.min
import kotlin.math.roundToInt

private const val SELECT_FLASH_MS = 700L
private const val BG_FADE_MS = 600L
private const val BG_SCROLL_PX_PER_SEC = 60.0

internal fun playStatsSummary(attempt: PlayHistoryEntry): String =
    "前回 良 ${attempt.perfect} / 可 ${attempt.good} / 不可 ${attempt.bad} / 最大コンボ ${attempt.maxCombo}"

/** 1P hides side-assigned (NORMAL/EX) courses; 2P shows every course.
 *  A song whose courses are all side-assigned stays fully visible in 1P. */
internal fun visibleCourseMetas(courses: List<CourseMeta>, twoPlayer: Boolean): List<CourseMeta> {
    if (twoPlayer) return courses
    val shared = courses.filter { it.side == "BOTH" }
    return shared.ifEmpty { courses }
}

internal fun SongEntry.playableCourses(twoPlayer: Boolean): List<CourseMeta> =
    visibleCourseMetas(courses, twoPlayer)

/** Move through the regular OpenTaiko difficulty rows that actually exist. */
internal fun courseIndexAfter(courses: List<CourseMeta>, currentIndex: Int, direction: Int): Int? {
    val indices = courses.map { it.index }.distinct().sorted()
    if (indices.isEmpty()) return null
    if (direction == 0) return indices.firstOrNull { it == currentIndex } ?: indices.first()
    val step = if (direction < 0) -1 else 1
    val current = indices.indexOf(currentIndex)
    val base = if (current >= 0) current else if (step > 0) -1 else 0
    return indices[(base + step + indices.size) % indices.size]
}

/** Song list with a responsive course sheet. */
@SuppressLint("ViewConstructor")
class SongSelectView(
    context: Context,
    private val songs: List<SongEntry>,
    private val onPlay: (SongEntry, CourseMeta) -> Unit,
    private val onAddSongs: () -> Unit,
    private val onSettings: () -> Unit,
    private val onHistory: () -> Unit,
    private val onDeleteSong: (SongEntry) -> Unit = {},
    private val twoPlayerMode: Boolean = false,
    private val bestScoreFor: ((SongEntry, Int) -> Int?)? = null,
    private val bestScoreFor2: ((SongEntry, Int) -> Int?)? = null,
    private val lastPlayFor: ((SongEntry, Int) -> PlayHistoryEntry?)? = null,
    private val isFavorite: (SongEntry) -> Boolean = { false },
    private val onToggleFavorite: (SongEntry) -> Unit = {},
    private val skin: OpenTaikoSkin? = null
) : FrameLayout(context) {

    private val listAdapter = SongAdapter()
    private lateinit var emptyHint: TextView
    private lateinit var sheetOverlay: FrameLayout
    private lateinit var sheet: LinearLayout
    private lateinit var courseTitle: TextView
    private lateinit var courseMeta: TextView
    private lateinit var courseBody: LinearLayout
    private var selected: SongEntry? = null
    private var openTaikoCanvas: OpenTaikoSongSelectCanvas? = null
    private var openTaikoActions: View? = null
    private var searchQuery = ""
    private var recentOnly = false

    private fun dp(value: Float): Int = UiTheme.run { context.dp(value) }
    private fun sp(value: Float): Float = UiTheme.run { context.sp(value) }

    init {
        setBackgroundColor(if (skin == null) UiTheme.Background else Color.BLACK)
        if (skin == null) buildUi() else buildOpenTaikoUi()
    }

    private fun buildOpenTaikoUi() {
        val canvas = OpenTaikoSongSelectCanvas(
            context = context,
            skin = skin!!,
            songs = songs,
            twoPlayerMode = twoPlayerMode,
            onPlay = onPlay,
            onAddSongs = onAddSongs,
            onSettings = onSettings,
            onDeleteSong = onDeleteSong,
            bestScoreFor = bestScoreFor,
            bestScoreFor2 = bestScoreFor2,
            lastPlayFor = lastPlayFor,
            isFavorite = isFavorite,
            onToggleFavorite = onToggleFavorite,
            onCourseVisibilityChanged = { visible ->
                openTaikoActions?.visibility = if (visible) View.GONE else View.VISIBLE
            }
        )
        openTaikoCanvas = canvas
        addView(canvas, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))

        val actions = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL or Gravity.END
            setPadding(0, dp(8f), dp(16f), 0)
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        }
        actions.addView(skinIconAction("＋", "TJAまたはZIPを追加") { onAddSongs() },
            LinearLayout.LayoutParams(dp(58f), dp(62f)))
        actions.addView(skinIconAction("検索", "曲名・サブタイトル・ジャンルで検索", size = 15f) { openSearchDialog() },
            LinearLayout.LayoutParams(dp(72f), dp(62f)))
        actions.addView(skinIconAction("最近", "最近遊んだ曲だけを表示", size = 15f) { toggleRecentFilter() },
            LinearLayout.LayoutParams(dp(72f), dp(62f)))
        actions.addView(skinIconAction("履歴", "プレイ履歴を開く", size = 15f) { onHistory() },
            LinearLayout.LayoutParams(dp(72f), dp(62f)))
        skin.bitmap(OpenTaikoAsset.SONG_FAVORITE)?.let { favorite ->
            val favoriteAction = skinImageAction(
                favorite,
                "短押しでお気に入りを切り替え、長押しでお気に入りだけを表示"
            ) { canvas.toggleSelectedFavorite() }
            favoriteAction.setOnLongClickListener {
                canvas.toggleFavoriteFilter()
                true
            }
            actions.addView(favoriteAction, LinearLayout.LayoutParams(dp(58f), dp(62f)))
        }
        actions.addView(skinIconAction("⚙", "設定を開く") { onSettings() },
            LinearLayout.LayoutParams(dp(58f), dp(62f)))
        openTaikoActions = actions
        addView(actions, LayoutParams(LayoutParams.MATCH_PARENT, dp(78f), Gravity.TOP or Gravity.END))
    }

    private fun skinIconAction(symbol: String, description: String, size: Float = 24f, callback: () -> Unit): TextView =
        TextView(context).apply {
            text = symbol
            setTextSize(android.util.TypedValue.COMPLEX_UNIT_DIP, size)
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif", Typeface.NORMAL)
            gravity = Gravity.CENTER
            setTextColor(Color.argb(225, 255, 255, 255))
            contentDescription = description
            isClickable = true
            isFocusable = true
            // Quiet glass chips so the controls read as part of the skin,
            // not floating system text.
            background = GradientDrawable().apply {
                setColor(Color.argb(64, 16, 12, 20))
                cornerRadius = dp(10f).toFloat()
                setStroke(dp(1f), Color.argb(48, 255, 255, 255))
            }
            setOnClickListener { callback() }
        }

    private fun skinImageAction(image: android.graphics.Bitmap, description: String, callback: () -> Unit): ImageButton =
        ImageButton(context).apply {
            setImageDrawable(BitmapDrawable(resources, image))
            scaleType = ImageView.ScaleType.CENTER
            background = ColorDrawable(Color.TRANSPARENT)
            contentDescription = description
            isClickable = true
            isFocusable = true
            setOnClickListener { callback() }
        }

    private fun skinAction(label: String, description: String, callback: () -> Unit): TextView =
        TextView(context).apply {
            text = label
            textSize = sp(15f)
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            minWidth = dp(76f)
            minHeight = dp(48f)
            setPadding(dp(14f), 0, dp(14f), 0)
            background = UiTheme.button(context, Color.argb(210, 0, 0, 0), Color.rgb(75, 21, 18), Color.WHITE, 0f)
            contentDescription = description
            setOnClickListener { callback() }
        }

    private fun buildUi() {
        val column = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(UiTheme.Background)
        }

        val top = FrameLayout(context).apply {
            setPadding(dp(26f), 0, dp(22f), 0)
            setBackgroundColor(UiTheme.BackgroundRaised)
        }
        val brand = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_VERTICAL
        }
        brand.addView(TextView(context).apply {
            text = "TJA POCKET"
            textSize = sp(22f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            includeFontPadding = false
        })
        brand.addView(TextView(context).apply {
            text = "曲を選ぶ"
            textSize = sp(12f)
            setTextColor(UiTheme.Cyan)
            includeFontPadding = false
        })
        top.addView(brand, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.START
        ))

        val actions = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        actions.addView(actionButton("曲を追加", "TJA・ZIPを追加") { onAddSongs() })
        actions.addView(Space(context, dp(10f), 1))
        actions.addView(actionButton("検索", "曲名・サブタイトル・ジャンルで検索") { openSearchDialog() })
        actions.addView(Space(context, dp(10f), 1))
        actions.addView(actionButton("最近", "最近遊んだ曲だけを表示") { toggleRecentFilter() })
        actions.addView(Space(context, dp(10f), 1))
        actions.addView(actionButton("履歴", "プレイ履歴を開く") { onHistory() })
        actions.addView(Space(context, dp(10f), 1))
        actions.addView(actionButton("設定", "設定を開く") { onSettings() })
        top.addView(actions, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.END
        ))
        column.addView(top, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, dp(82f)
        ))

        val content = FrameLayout(context)
        val list = ListView(context).apply {
            adapter = listAdapter
            divider = ColorDrawable(android.graphics.Color.TRANSPARENT)
            dividerHeight = dp(10f)
            setPadding(dp(22f), dp(18f), dp(22f), dp(22f))
            clipToPadding = false
            cacheColorHint = android.graphics.Color.TRANSPARENT
            contentDescription = "曲一覧"
        }
        list.setOnItemClickListener { _, _, position, _ -> openCourse(listAdapter.getItem(position)) }
        list.setOnItemLongClickListener { _, _, position, _ ->
            onDeleteSong(listAdapter.getItem(position)); true
        }
        content.addView(list, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
        ))

        emptyHint = TextView(context).apply {
            text = "曲がありません\n「曲を追加」からTJAまたはZIPを選択"
            textSize = sp(17f)
            setTextColor(UiTheme.Muted)
            gravity = Gravity.CENTER
            setLineSpacing(0f, 1.15f)
        }
        content.addView(emptyHint, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
        ))
        column.addView(content, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f
        ))
        addView(column, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))

        buildCourseSheet()
    }

    private fun actionButton(label: String, description: String, callback: () -> Unit): TextView =
        TextView(context).apply {
            text = label
            textSize = sp(15f)
            typeface = Typeface.create("sans-serif", Typeface.BOLD)
            gravity = Gravity.CENTER
            setTextColor(UiTheme.Ink)
            minWidth = dp(76f)
            minHeight = dp(48f)
            setPadding(dp(16f), 0, dp(16f), 0)
            background = UiTheme.button(context, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 12f)
            contentDescription = description
            setOnClickListener { callback() }
        }

    private fun buildCourseSheet() {
        sheetOverlay = FrameLayout(context)
        val scrim = View(context).apply {
            setBackgroundColor(UiTheme.alpha(UiTheme.Background, 185))
            setOnClickListener { showCoursePane(false) }
            contentDescription = "曲選択に戻る"
        }
        sheetOverlay.addView(scrim, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT
        ))

        sheet = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(26f), dp(22f), dp(26f), 0)
            background = if (skin == null) {
                UiTheme.rounded(UiTheme.Surface, 22f, UiTheme.Rule, 1f, context)
            } else {
                ColorDrawable(Color.rgb(18, 11, 20))
            }
            elevation = if (skin == null) dp(10f).toFloat() else 0f
        }
        val header = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val heading = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }
        courseTitle = TextView(context).apply {
            textSize = sp(23f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            includeFontPadding = false
        }
        courseMeta = TextView(context).apply {
            textSize = sp(13f)
            setTextColor(UiTheme.Muted)
            setPadding(0, dp(6f), 0, 0)
        }
        heading.addView(courseTitle)
        heading.addView(courseMeta)
        header.addView(heading)
        header.addView(TextView(context).apply {
            text = "閉じる"
            textSize = sp(13f)
            gravity = Gravity.CENTER
            setTextColor(if (skin == null) UiTheme.Cyan else Color.WHITE)
            minWidth = dp(64f)
            minHeight = dp(48f)
            setOnClickListener { showCoursePane(false) }
            contentDescription = "曲選択に戻る"
        })
        sheet.addView(header, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, dp(76f)
        ))

        val scroll = ScrollView(context).apply {
            isFillViewport = true
            clipToPadding = false
            setPadding(0, dp(10f), 0, dp(22f))
        }
        courseBody = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
        }
        scroll.addView(courseBody, ViewGroup.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ))
        sheet.addView(scroll, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f
        ))

        sheetOverlay.addView(sheet, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.END
        ))
        addView(sheetOverlay, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        sheetOverlay.visibility = View.GONE
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        if (!::sheet.isInitialized) return
        val lp = sheet.layoutParams as? FrameLayout.LayoutParams ?: return
        lp.width = if (width < dp(720f)) ViewGroup.LayoutParams.MATCH_PARENT else (width * 0.48f).toInt()
        sheet.layoutParams = lp
    }

    private fun showCoursePane(show: Boolean) {
        if (skin != null) {
            openTaikoCanvas?.setCourseVisible(show)
            return
        }
        sheetOverlay.visibility = if (show) View.VISIBLE else View.GONE
        listAdapter.notifyDataSetChanged()
    }

    fun closeCoursePane(): Boolean {
        if (skin != null) return openTaikoCanvas?.closeCoursePane() == true
        if (sheetOverlay.visibility != View.VISIBLE) return false
        showCoursePane(false)
        return true
    }

    fun refresh() {
        selected = null
        listAdapter.notifyDataSetChanged()
        openTaikoCanvas?.refresh()
        updateEmptyHint()
        showCoursePane(false)
    }

    private val visibleSongs: List<SongEntry>
        get() = visibleSongEntries(songs, recentOnly, false, searchQuery)

    private fun updateEmptyHint() {
        if (!::emptyHint.isInitialized) return
        emptyHint.text = when {
            visibleSongs.isNotEmpty() -> ""
            searchQuery.isBlank() && !recentOnly -> "曲がありません\n「曲を追加」からTJAまたはZIPを選択"
            else -> emptyListMessage(searchQuery, recentOnly, favoriteOnly = false)
        }
        emptyHint.visibility = if (visibleSongs.isEmpty()) View.VISIBLE else View.GONE
    }

    private fun openSearchDialog() {
        if (skin != null && skin.bitmap(OpenTaikoAsset.SONG_SEARCH_WINDOW) != null) {
            openOpenTaikoSearchDialog()
            return
        }
        val input = EditText(context).apply {
            setSingleLine(true)
            hint = "曲名・サブタイトル・ジャンル"
            inputType = android.text.InputType.TYPE_CLASS_TEXT
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            setText(searchQuery)
            setSelection(text.length)
        }
        val dialog = AlertDialog.Builder(context)
            .setTitle("曲を検索")
            .setView(input)
            .setNegativeButton("キャンセル", null)
            .setNeutralButton("解除") { _, _ -> applySearchQuery("") }
            .setPositiveButton("検索") { _, _ -> applySearchQuery(input.text.toString()) }
            .create()
        input.setOnEditorActionListener { _, actionId, _ ->
            if (actionId != EditorInfo.IME_ACTION_SEARCH) return@setOnEditorActionListener false
            applySearchQuery(input.text.toString())
            dialog.dismiss()
            true
        }
        dialog.setOnShowListener {
            input.requestFocus()
            dialog.window?.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
            input.post {
                (context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)
                    ?.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT)
            }
        }
        dialog.show()
    }

    /** Keep the text input native, but render the surrounding search surface with source art. */
    private fun openOpenTaikoSearchDialog() {
        val activeSkin = skin ?: return
        val dialog = Dialog(context)
        val root = FrameLayout(context).apply {
            setBackgroundColor(Color.BLACK)
            contentDescription = "曲を検索。曲名・サブタイトル・ジャンル"
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        }
        root.addView(ImageView(context).apply {
            setImageBitmap(activeSkin.bitmap(OpenTaikoAsset.SONG_SEARCH_WINDOW))
            scaleType = ImageView.ScaleType.FIT_CENTER
            contentDescription = "OpenTaiko検索画面"
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))

        val label = TextView(context).apply {
            text = "曲名・サブタイトル・ジャンル"
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            includeFontPadding = false
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        }
        val arrow = ImageView(context).apply {
            setImageBitmap(activeSkin.bitmap(OpenTaikoAsset.SONG_SEARCH_ARROW_GLOW)
                ?: activeSkin.bitmap(OpenTaikoAsset.SONG_SEARCH_ARROW))
            scaleType = ImageView.ScaleType.FIT_XY
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        val input = EditText(context).apply {
            setSingleLine(true)
            setText(searchQuery)
            setSelection(text.length)
            hint = "入力"
            inputType = android.text.InputType.TYPE_CLASS_TEXT
            imeOptions = EditorInfo.IME_ACTION_SEARCH
            setTextColor(Color.WHITE)
            setHintTextColor(Color.argb(190, 255, 255, 255))
            gravity = Gravity.CENTER
            includeFontPadding = false
            background = ColorDrawable(Color.TRANSPARENT)
            contentDescription = "検索語"
        }
        val buttons = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
        }
        val cancel = searchOverlayButton("キャンセル")
        val clear = searchOverlayButton("解除")
        val search = searchOverlayButton("検索")
        val buttonParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f)
        buttons.addView(cancel, buttonParams)
        buttons.addView(clear, LinearLayout.LayoutParams(buttonParams))
        buttons.addView(search, LinearLayout.LayoutParams(buttonParams))
        root.addView(label)
        root.addView(arrow)
        root.addView(input)
        root.addView(buttons)

        fun applyAndClose(value: String) {
            applySearchQuery(value)
            dialog.dismiss()
        }
        cancel.setOnClickListener { dialog.dismiss() }
        clear.setOnClickListener { applyAndClose("") }
        search.setOnClickListener { applyAndClose(input.text.toString()) }
        input.setOnEditorActionListener { _, actionId, _ ->
            if (actionId != EditorInfo.IME_ACTION_SEARCH) return@setOnEditorActionListener false
            applyAndClose(input.text.toString())
            true
        }

        fun positionControls() {
            val width = root.width
            val height = root.height
            if (width <= 0 || height <= 0) return
            val scale = min(width / 1920f, height / 1080f)
            val offsetX = (width - 1920f * scale) / 2f
            val offsetY = (height - 1080f * scale) / 2f

            fun place(view: View, x: Float, y: Float, w: Float, h: Float) {
                val lp = (view.layoutParams as? FrameLayout.LayoutParams)
                    ?: FrameLayout.LayoutParams(0, 0)
                lp.width = (w * scale).roundToInt().coerceAtLeast(1)
                lp.height = (h * scale).roundToInt().coerceAtLeast(1)
                lp.leftMargin = (offsetX + x * scale).roundToInt()
                lp.topMargin = (offsetY + y * scale).roundToInt()
                view.layoutParams = lp
            }
            label.setTextSize(TypedValue.COMPLEX_UNIT_PX, 30f * scale)
            input.setTextSize(TypedValue.COMPLEX_UNIT_PX, 34f * scale)
            for (index in 0 until buttons.childCount) {
                (buttons.getChildAt(index) as? TextView)?.setTextSize(
                    TypedValue.COMPLEX_UNIT_PX, 26f * scale
                )
            }
            place(label, 400f, 405f, 1120f, 80f)
            place(arrow, 672f, 597f, 576f, 75f)
            place(input, 480f, 550f, 960f, 150f)
            place(buttons, 480f, 850f, 960f, 100f)
        }
        root.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> positionControls() }
        dialog.setContentView(root)
        dialog.setOnShowListener {
            dialog.window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
            dialog.window?.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
            dialog.window?.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
            dialog.window?.setSoftInputMode(
                WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING or
                    WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE
            )
            root.post {
                positionControls()
                input.requestFocus()
                (context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)
                    ?.showSoftInput(input, InputMethodManager.SHOW_IMPLICIT)
            }
        }
        dialog.setOnDismissListener {
            (context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)
                ?.hideSoftInputFromWindow(input.windowToken, 0)
        }
        dialog.show()
        dialog.window?.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
    }

    private fun searchOverlayButton(label: String): TextView = TextView(context).apply {
        text = label
        gravity = Gravity.CENTER
        setTextColor(Color.WHITE)
        includeFontPadding = false
        isClickable = true
        isFocusable = true
        background = GradientDrawable().apply {
            setColor(Color.argb(150, 0, 0, 0))
            setStroke(dp(2f), Color.WHITE)
        }
    }

    private fun applySearchQuery(value: String) {
        searchQuery = value.trim()
        listAdapter.notifyDataSetChanged()
        updateEmptyHint()
        openTaikoCanvas?.setSearchQuery(searchQuery)
    }

    private fun toggleRecentFilter() {
        recentOnly = !recentOnly
        listAdapter.notifyDataSetChanged()
        updateEmptyHint()
        openTaikoCanvas?.setRecentOnly(recentOnly)
    }

    private fun openCourse(song: SongEntry) {
        selected = song
        courseTitle.text = song.title
        courseMeta.text = listOfNotNull(
            song.subtitle.ifEmpty { null } ?: song.genre,
            "BPM ${song.bpm.toInt()}"
        ).joinToString("  ·  ")
        courseBody.removeAllViews()
        song.playableCourses(twoPlayerMode).forEachIndexed { index, course ->
            val accent = difficultyColor(course.index)
            val card = LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(82f)
                setPadding(dp(15f), dp(12f), dp(16f), dp(12f))
                background = if (skin == null) {
                    UiTheme.button(context, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 14f)
                } else {
                    (skin?.bitmap(OpenTaikoAsset.SONG_DIFFICULTY)
                        ?: skin?.bitmap(OpenTaikoAsset.SONG_BAR))?.let {
                        BitmapDrawable(resources, it).apply { gravity = android.view.Gravity.FILL }
                    } ?: ColorDrawable(Color.rgb(48, 24, 48))
                }
                isClickable = true
                isFocusable = true
                contentDescription = buildString {
                    append(course.name).append(" 星").append(course.level)
                    if (course.hasBranch) append(" 分岐あり")
                    bestScoreFor2?.invoke(song, course.index)?.let { append("。2Pベスト $it") }
                    lastPlayFor?.invoke(song, course.index)?.let { append("。${playStatsSummary(it)}") }
                }
                setOnClickListener { onPlay(song, course) }
            }
            card.addView(View(context).apply { setBackgroundColor(accent) }, LinearLayout.LayoutParams(dp(5f), ViewGroup.LayoutParams.MATCH_PARENT))
            val labels = LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(14f), 0, dp(8f), 0)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            labels.addView(TextView(context).apply {
                text = course.name
                textSize = sp(20f)
                typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
                setTextColor(UiTheme.Ink)
                includeFontPadding = false
            })
            labels.addView(TextView(context).apply {
                text = if (course.hasBranch) "分岐あり" else ""
                textSize = sp(12f)
                setTextColor(UiTheme.Muted)
                setPadding(0, dp(5f), 0, 0)
            })
            lastPlayFor?.invoke(song, course.index)?.let { attempt ->
                labels.addView(TextView(context).apply {
                    text = playStatsSummary(attempt)
                    textSize = sp(11f)
                    setTextColor(UiTheme.Muted)
                    setPadding(0, dp(5f), 0, 0)
                    maxLines = 1
                    ellipsize = android.text.TextUtils.TruncateAt.END
                })
            }
            card.addView(labels)
            card.addView(TextView(context).apply {
                text = "★ ${course.level}"
                textSize = sp(18f)
                typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
                setTextColor(accent)
                gravity = Gravity.CENTER
                minWidth = dp(64f)
            })
            courseBody.addView(card, LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { topMargin = if (index == 0) 0 else dp(10f) })
        }
        showCoursePane(true)
    }

    private fun difficultyColor(index: Int): Int = when (index) {
        0 -> UiTheme.Green
        1 -> UiTheme.Cyan
        2 -> UiTheme.Gold
        3 -> UiTheme.Vermilion
        4 -> UiTheme.Purple
        else -> UiTheme.Bad
    }

    private inner class SongAdapter : BaseAdapter() {
        override fun getCount(): Int = visibleSongs.size
        override fun getItem(position: Int): SongEntry = visibleSongs[position]
        override fun getItemId(position: Int): Long = position.toLong()

        override fun getView(position: Int, convertView: View?, parent: ViewGroup?): View {
            val row = convertView as? LinearLayout ?: LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            val song = visibleSongs[position]
            row.removeAllViews()
            row.minimumHeight = dp(94f)
            row.setPadding(dp(15f), dp(13f), dp(15f), dp(13f))
            row.background = if (skin == null) {
                UiTheme.rounded(
                    if (selected?.id == song.id) UiTheme.SurfaceStrong else UiTheme.Surface,
                    16f, if (selected?.id == song.id) UiTheme.CyanDeep else UiTheme.Rule, 1f, context
                )
            } else {
                skin?.bitmap(OpenTaikoAsset.SONG_BAR)?.let {
                    BitmapDrawable(resources, it).apply { gravity = android.view.Gravity.FILL }
                } ?: ColorDrawable(if (selected?.id == song.id) Color.rgb(85, 34, 29) else Color.rgb(48, 24, 48))
            }
            row.addView(View(context).apply {
                setBackgroundColor(if (selected?.id == song.id) UiTheme.Cyan else UiTheme.Vermilion)
            }, LinearLayout.LayoutParams(dp(5f), ViewGroup.LayoutParams.MATCH_PARENT))

            val middle = LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(14f), 0, dp(10f), 0)
                layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            }
            middle.addView(TextView(context).apply {
                text = song.title
                textSize = sp(19f)
                typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
                setTextColor(UiTheme.Ink)
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                includeFontPadding = false
            })
            middle.addView(TextView(context).apply {
                text = listOfNotNull(
                    song.subtitle.ifEmpty { null } ?: song.genre,
                    song.playableCourses(twoPlayerMode).size.toString() + "譜面",
                    song.playCount.takeIf { it > 0 }?.let { "プレイ ${it}回" }
                ).joinToString("  ·  ")
                textSize = sp(12f)
                setTextColor(UiTheme.Muted)
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                setPadding(0, dp(6f), 0, 0)
            })
            row.addView(middle)
            row.addView(TextView(context).apply {
                text = "BPM\n${song.bpm.toInt()}"
                textSize = sp(12f)
                setTextColor(UiTheme.Gold)
                gravity = Gravity.CENTER
                minWidth = dp(54f)
            })
            row.contentDescription = buildString {
                append("${song.title}、BPM ${song.bpm.toInt()}、${song.playableCourses(twoPlayerMode).size}譜面")
                if (song.playCount > 0) append("、プレイ ${song.playCount}回")
            }
            return row
        }
    }

    private class Space(context: Context, width: Int, height: Int) : View(context) {
        init { layoutParams = LinearLayout.LayoutParams(width, height) }
    }
}

/**
 * OpenTaiko song selection composition. The Android list/card widgets are
 * intentionally not used for a loaded skin: they stretch the source art and
 * make the screen look like a native form instead of the source game.
 */
private class OpenTaikoSongSelectCanvas(
    context: Context,
    private val skin: OpenTaikoSkin,
    private val songs: List<SongEntry>,
    private val onPlay: (SongEntry, CourseMeta) -> Unit,
    private val onAddSongs: () -> Unit,
    private val onSettings: () -> Unit,
    private val onDeleteSong: (SongEntry) -> Unit,
    private val twoPlayerMode: Boolean = false,
    private val bestScoreFor2: ((SongEntry, Int) -> Int?)? = null,
    private val bestScoreFor: ((SongEntry, Int) -> Int?)? = null,
    private val lastPlayFor: ((SongEntry, Int) -> PlayHistoryEntry?)? = null,
    private val isFavorite: (SongEntry) -> Boolean = { false },
    private val onToggleFavorite: (SongEntry) -> Unit = {},
    private val onCourseVisibilityChanged: (Boolean) -> Unit
) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif", Typeface.BOLD)
        color = Color.WHITE
        textAlign = Paint.Align.CENTER
    }
    private val virtualWidth = skin.config.resolution.x.coerceAtLeast(1f)
    private val virtualHeight = skin.config.resolution.y.coerceAtLeast(1f)
    private var scale = 1f
    private var offsetX = 0f
    // Song-select highlight flash state (OpenTaiko's ctBarFlash).
    private var lastRenderedSelection = Int.MIN_VALUE
    private var selectFlashStartedMs = 0L
    private var offsetY = 0f
    private var selectedIndex = 0
    private var selectedCourseIndex = 0
    /** OpenTaiko's b裏譜面: which face of the shared Oni/Edit slot is shown. */
    private var showingUra = false
    private var courseVisible = false
    private var favoriteOnly = false
    private var recentOnly = false
    private var searchQuery = ""
    private val visibleSongs: List<SongEntry>
        get() = visibleSongEntries(songs, recentOnly, favoriteOnly, searchQuery, isFavorite)
    private var downX = 0f
    private var downY = 0f
    private var downSongIndex: Int? = null
    private var longPressTriggered = false
    private val longPress = Runnable {
        val index = downSongIndex
        if (!courseVisible && index != null && abs(downX - lastTouchX) < touchSlop && abs(downY - lastTouchY) < touchSlop) {
            longPressTriggered = true
            onDeleteSong(visibleSongs[index])
        }
    }
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop.toFloat()

    init {
        isClickable = true
        isFocusable = true
        isFocusableInTouchMode = true
        contentDescription = "曲一覧"
        refreshDescription()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        post {
            requestFocus()
            invalidate()
        }
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        scale = min(w / virtualWidth, h / virtualHeight).coerceAtLeast(0.01f)
        offsetX = (w - virtualWidth * scale) / 2f
        offsetY = (h - virtualHeight * scale) / 2f
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawColor(Color.BLACK)
        canvas.save()
        canvas.translate(offsetX, offsetY)
        canvas.scale(scale, scale)
        skin.draw(canvas, OpenTaikoAsset.SONG_BACKGROUND, RectF(0f, 0f, virtualWidth, virtualHeight))
        // OpenTaiko's scrolling genre backdrop (CStageSongSelect txGenreBack):
        // the field is tiled with the selected song's genre texture, crossfading
        // when the selection moves to a different genre.
        visibleSongs.getOrNull(selectedIndex)?.let { drawGenreBackdrop(canvas, it.genre) }
        skin.drawNative(canvas, OpenTaikoAsset.SONG_HEADER, 0f, 0f)
        if (courseVisible) drawCourse(canvas) else drawSongList(canvas)
        canvas.restore()
    }

    // Scrolling genre backdrop state (OpenTaiko's txGenreBack/ctBackgroundFade).
    private var bgGenreIdx = Int.MIN_VALUE
    private var bgPrevGenreIdx = -1
    private var bgGenreSwapMs = 0L

    /** Scrolls the genre backdrop and keeps frames coming while it moves. */
    private fun drawGenreBackdrop(canvas: Canvas, genre: String?) {
        val idx = genreIndex(genre)
        val now = SystemClock.elapsedRealtime()
        if (bgGenreIdx == Int.MIN_VALUE) bgGenreIdx = idx
        if (idx != bgGenreIdx) {
            bgPrevGenreIdx = bgGenreIdx
            bgGenreSwapMs = now
            bgGenreIdx = idx
        }
        drawTiledGenreBg(canvas, bgGenreIdx, 255, now)
        val sinceSwap = now - bgGenreSwapMs
        if (bgPrevGenreIdx >= 0 && sinceSwap < BG_FADE_MS) {
            // OpenTaiko holds the old backdrop opaque through the first part of
            // ctBackgroundFade, then fades it out (Opacity = 600 - counter).
            drawTiledGenreBg(canvas, bgPrevGenreIdx,
                (BG_FADE_MS - sinceSwap).toInt().coerceIn(0, 255), now)
        }
        // The backdrop scrolls continuously (OpenTaiko's 背景スクロール用タイマー);
        // keep frames coming at ~30fps while the screen is shown.
        postInvalidateDelayed(33)
    }

    private fun drawTiledGenreBg(canvas: Canvas, index: Int, alpha: Int, timeMs: Long) {
        val path = "3_SongSelect/Genre_Background/GenreBackground_$index.png"
        val tex = skin.bitmap(path) ?: run {
            // Fallback when the skin ships no genre backdrop: a flat wash of
            // the genre color keeps the field from feeling inert.
            paint.color = pastel(genreColor(null), 0.4f)
            paint.alpha = 52
            canvas.drawRect(0f, 0f, virtualWidth, virtualHeight, paint)
            paint.alpha = 255
            return
        }
        val tileH = virtualHeight
        val tileW = tex.width * (tileH / tex.height.toFloat())
        val scroll = ((timeMs * BG_SCROLL_PX_PER_SEC) % tileW).toFloat()
        var x = -scroll
        while (x < virtualWidth) {
            skin.draw(canvas, path, RectF(x, 0f, x + tileW, tileH), null, alpha)
            x += tileW
        }
    }

    private fun drawSongList(canvas: Canvas) {
        val currentSongs = visibleSongs
        if (currentSongs.isEmpty()) {
            drawCenteredText(
                canvas,
                emptyListMessage(searchQuery, recentOnly, favoriteOnly),
                virtualWidth / 2f,
                virtualHeight / 2f,
                34f,
                760f
            )
            return
        }
        val slotCount = skin.config.integer("SongSelect_Bar_Count", 9).coerceIn(1, 9)
        val centerSlot = slotCount / 2
        for (slot in 0 until slotCount) {
            val songIndex = wrap(selectedIndex + slot - centerSlot, currentSongs.size)
            val song = currentSongs[songIndex]
            val x = skin.config.decimal("SongSelect_Bar_X", 321f, slot)
            val y = skin.config.decimal("SongSelect_Bar_Y", -190f, slot)
            val bar = "${OpenTaikoAsset.SONG_BAR_GENRE_PREFIX}${genreIndex(song.genre)}.png"
            // OpenTaiko recolors the grayscale genre sprite with the song's
            // genre color; multiply keeps the sprite's shading.
            val tint = pastel(genreColor(song.genre))
            val barImage = skin.bitmap(bar)
            val drawn = if (barImage != null) {
                skin.drawTinted(canvas, bar, RectF(x, y, x + barImage.width, y + barImage.height), tint)
            } else {
                skin.drawNative(canvas, OpenTaikoAsset.SONG_BAR, x, y)
            }
            if (!drawn) skin.drawNative(canvas, OpenTaikoAsset.SONG_BAR, x, y)
            skin.drawNative(canvas, OpenTaikoAsset.SONG_BAR_OVERLAY, x, y)

            val titleOffset = skin.config.point("SongSelect_Bar_Title_Offset", default = SkinPointFallback)
            val subtitleOffset = skin.config.point("SongSelect_Bar_SubTitle_Offset", default = SkinPointFallbackSubtitle)
            drawCenteredText(
                canvas,
                song.title,
                x + titleOffset.x,
                y + titleOffset.y,
                skin.config.decimal("SongSelect_MusicName_Scale", 33f),
                skin.config.decimal("SongSelect_Title_MaxSize", 825f)
            )
            val subtitle = song.subtitle.ifEmpty { song.genre.orEmpty() }
            if (subtitle.isNotBlank()) {
                drawCenteredText(
                    canvas,
                    subtitle,
                    x + subtitleOffset.x,
                    y + subtitleOffset.y,
                    skin.config.decimal("SongSelect_Subtitle_Scale", 20f),
                    skin.config.decimal("SongSelect_SubTitle_MaxSize", 765f)
                )
            }
        }

        if (searchQuery.isNotBlank() || recentOnly) {
            val status = when {
                searchQuery.isNotBlank() && recentOnly -> "最近: $searchQuery"
                searchQuery.isNotBlank() -> "検索: $searchQuery"
                else -> "最近遊んだ曲"
            }
            drawCenteredText(canvas, status, 180f, 16f, 24f, 300f)
        }

        // OpenTaiko's select frame (CActSelect曲リスト): the upper half is the
        // standing highlight; the lower half only flashes when the selection
        // moves, so it must not be drawn permanently.
        val selectedX = skin.config.decimal("SongSelect_Bar_Select", 309f)
        val selectedY = skin.config.decimal("SongSelect_Bar_Select", 235f, 1)
        val selected = skin.bitmap(OpenTaikoAsset.SONG_BAR_SELECTED)
        if (selected != null) {
            val halfHeight = selected.height / 2
            drawSource(canvas, OpenTaikoAsset.SONG_BAR_SELECTED,
                Rect(0, 0, selected.width, halfHeight), selectedX, selectedY)
            if (lastRenderedSelection != selectedIndex) {
                lastRenderedSelection = selectedIndex
                selectFlashStartedMs = SystemClock.elapsedRealtime()
            }
            val flashElapsed = SystemClock.elapsedRealtime() - selectFlashStartedMs
            if (flashElapsed in 0..SELECT_FLASH_MS) {
                val alpha = (255f * (1f - flashElapsed / SELECT_FLASH_MS.toFloat())).toInt()
                drawSource(canvas, OpenTaikoAsset.SONG_BAR_SELECTED,
                    Rect(0, halfHeight, selected.width, selected.height), selectedX, selectedY, alpha)
                // The list redraws on demand; keep frames coming until the flash
                // ends so the stale flash frame is replaced by the standing one.
                postInvalidateOnAnimation()
            }
        }

        val selectedSong = currentSongs[selectedIndex]
        selectedBestScore(song = selectedSong)?.let { best ->
            drawHighScore(canvas, best, selectedCourseIndex = selectedCourse(selectedSong)?.index ?: 0)
        }
        // 2P best, drawn under the P1 plate when the skin/user enables 2P.
        bestScoreFor2?.invoke(selectedSong, selectedCourse(selectedSong)?.index ?: -1)?.let { p2Best ->
            textPaint.textAlign = Paint.Align.LEFT
            textPaint.textSize = 34f
            textPaint.color = Color.rgb(255, 230, 160)
            canvas.drawText("2P Best $p2Best", 70f, 590f, textPaint)
        }
        if (isFavorite(selectedSong)) drawFavoriteStatus(canvas)
    }

    private fun drawFavoriteStatus(canvas: Canvas) {
        val image = skin.bitmap(OpenTaikoAsset.SONG_FAVORITE) ?: return
        val slotCount = skin.config.integer("SongSelect_Bar_Count", 9).coerceIn(1, 9)
        val centerSlot = slotCount / 2
        val barX = skin.config.decimal("SongSelect_Bar_X", 321f, centerSlot)
        val barY = skin.config.decimal("SongSelect_Bar_Y", -190f, centerSlot)
        val offsetX = skin.config.decimal("SongSelect_FavoriteStatus_Offset", 135f)
        val offsetY = skin.config.decimal("SongSelect_FavoriteStatus_Offset", 45f, 1)
        drawCenteredBitmap(canvas, OpenTaikoAsset.SONG_FAVORITE, image, barX + offsetX, barY + offsetY)
    }

    /** OpenTaiko's HiScore plate, symbol and board-number digits use centered source drawing. */
    private fun drawHighScore(canvas: Canvas, score: Int, selectedCourseIndex: Int) {
        val plate = skin.bitmap(OpenTaikoAsset.SONG_HIGH_SCORE) ?: return
        val plateX = skin.config.decimal("SongSelect_High_Score_X", 186f)
        val plateY = skin.config.decimal("SongSelect_High_Score_Y", 624f)
        drawCenteredBitmap(canvas, OpenTaikoAsset.SONG_HIGH_SCORE, plate, plateX, plateY)

        val table = selectedCourseIndex.coerceIn(0, 4)
        val symbolPath = skin.resolve(
            OpenTaikoAsset.SONG_DIFFICULTY_SYMBOL,
            OpenTaikoAsset.SONG_DIFFICULTY_SYMBOL_FALLBACK
        )
        if (symbolPath != null) {
            val symbol = skin.bitmap(symbolPath)
            if (symbol != null) {
                val symbolWidth = symbol.width / 5f
                val symbolSource = Rect(
                    (symbolWidth * table).roundToInt(),
                    0,
                    (symbolWidth * (table + 1)).roundToInt(),
                    symbol.height
                )
                val symbolX = skin.config.decimal("SongSelect_High_Score_Difficulty_Cymbol_X", 69f)
                val symbolY = skin.config.decimal("SongSelect_High_Score_Difficulty_Cymbol_Y", 627f)
                drawCenteredSource(canvas, symbolPath, symbol, symbolSource, symbolX, symbolY,
                    symbolSource.width().toFloat(), symbolSource.height().toFloat())
            }
        }

        val board = skin.bitmap(OpenTaikoAsset.SONG_BOARD_NUMBER) ?: return
        val digitWidth = board.width / 10f
        val intervalX = skin.config.decimal("SongSelect_BoardNumber_Interval", 14f)
        val intervalY = skin.config.decimal("SongSelect_BoardNumber_Interval", 0f, 1)
        val anchorX = skin.config.decimal("SongSelect_BoardNumber_1P_X", 171f, 12)
        val anchorY = skin.config.decimal("SongSelect_BoardNumber_1P_Y", 622f, 12)
        score.toString().reversed().forEachIndexed { digitIndex, character ->
            val digit = character.digitToIntOrNull() ?: return@forEachIndexed
            val offset = digitIndex - (score.toString().length / 2f)
            val centerX = anchorX - intervalX * offset
            val centerY = anchorY - intervalY * offset
            val source = Rect(
                (digitWidth * digit).roundToInt(),
                0,
                (digitWidth * (digit + 1)).roundToInt(),
                board.height
            )
            drawCenteredSource(canvas, OpenTaikoAsset.SONG_BOARD_NUMBER, board, source,
                centerX, centerY, digitWidth, board.height.toFloat())
        }
    }

    private fun drawCenteredBitmap(canvas: Canvas, asset: String, image: android.graphics.Bitmap,
                                  centerX: Float, centerY: Float) {
        drawCenteredSource(canvas, asset, image, null, centerX, centerY,
            image.width.toFloat(), image.height.toFloat())
    }

    private fun drawCenteredSource(canvas: Canvas, asset: String, image: android.graphics.Bitmap,
                                  source: Rect?, centerX: Float, centerY: Float,
                                  destWidth: Float, destHeight: Float) {
        paint.alpha = 255
        canvas.drawBitmap(
            image,
            source,
            RectF(centerX - destWidth / 2f, centerY - destHeight / 2f,
                centerX + destWidth / 2f, centerY + destHeight / 2f),
            paint
        )
    }

    private fun drawCourse(canvas: Canvas) {
        val difficultyBack = skin.bitmap(OpenTaikoAsset.SONG_DIFFICULTY_BACK)
        if (difficultyBack != null) {
            skin.drawNative(
                canvas,
                OpenTaikoAsset.SONG_DIFFICULTY_BACK,
                skin.config.decimal("SongSelect_Difficulty_Back", 960f) - difficultyBack.width / 2f,
                skin.config.decimal("SongSelect_Difficulty_Back", 435f, 1) - difficultyBack.height / 2f
            )
        }

        val song = visibleSongs.getOrNull(selectedIndex) ?: return
        val selectedCourse = selectedCourse(song)
        if (selectedCourse != null) {
            val position = (selectedCourse.index + 2).coerceIn(2, 6)
            drawDifficultyBackPanel(canvas, position)
        }

        // SimpleStyle stacks Oni and Edit on one slot; OpenTaiko switches the
        // slot between them (b裏譜面). The switch badge on the card flips it.
        val courseList = song.playableCourses(twoPlayerMode)
        val oni = courseList.firstOrNull { it.index == 3 }
        val ura = courseList.firstOrNull { it.index == 4 }
        val oniPresent = oni != null
        val uraPresent = ura != null
        val showUraCard = showingUra && uraPresent
        val showOniCard = !showUraCard && oniPresent

        val difficultyBar = skin.bitmap(OpenTaikoAsset.SONG_DIFFICULTY_BAR)
        if (difficultyBar != null) {
            drawDifficultyCard(canvas, difficultyBar, 0,
                skin.config.rectangleXYWH("SongSelect_Difficulty_Bar_Back_Rect", SkinRect(0f, 0f, 129f, 354f)), 0f, 255)
            drawDifficultyCard(canvas, difficultyBar, 1,
                skin.config.rectangleXYWH("SongSelect_Difficulty_Bar_Option_Rect", SkinRect(129f, 0f, 258f, 354f)), 0f, 255)
            for (index in 0..4) {
                val sourceSpec = when (index) {
                    0 -> "SongSelect_Difficulty_Bar_Easy_Rect" to SkinRect(257f, 0f, 464f, 354f)
                    1 -> "SongSelect_Difficulty_Bar_Normal_Rect" to SkinRect(471f, 0f, 678f, 354f)
                    2 -> "SongSelect_Difficulty_Bar_Hard_Rect" to SkinRect(686f, 0f, 893f, 354f)
                    3 -> "SongSelect_Difficulty_Bar_Oni_Rect" to SkinRect(900f, 0f, 1107f, 354f)
                    else -> "SongSelect_Difficulty_Bar_Edit_Rect" to SkinRect(1115f, 0f, 1320f, 354f)
                }
                val source = skin.config.rectangleXYWH(sourceSpec.first, sourceSpec.second)
                val available = courseList.any { it.index == index }
                val drawn = when (index) {
                    3 -> showOniCard
                    4 -> showUraCard
                    else -> true
                }
                drawDifficultyCard(canvas, difficultyBar, index + 2, source, 0f,
                    if (drawn && available) 255 else if (drawn) 105 else 0)
            }
        }

        for (course in courseList) {
            val index = course.index.coerceIn(0, 4)
            val hide = when {
                course.index == 3 && !showOniCard -> true
                course.index == 4 && !showUraCard -> true
                else -> false
            }
            if (hide) continue
            val position = index + 2
            drawDifficultyNumber(canvas, course.level, index)
            drawDifficultyStars(canvas, course.level, index)
            if (course.hasBranch) {
                val x = skin.config.decimal("SongSelect_Difficulty_Bar_X", 383f, position)
                val y = skin.config.decimal("SongSelect_Difficulty_Bar_Y", 405f, position)
                skin.drawNative(canvas, OpenTaikoAsset.SONG_BRANCH_TEXT,
                    x + skin.config.decimal("SongSelect_Branch_Text_Offset", 0f),
                    y + skin.config.decimal("SongSelect_Branch_Text_Offset", 0f, 1))
            }
        }

        // The switch badge: pressing it flips the Oni slot between 表 and 裏.
        val switchHit = oniSwitchRect(oniPresent, uraPresent)
        if (switchHit != null) {
            paint.color = UiTheme.alpha(Color.argb(255, 74, 74, 74), 225)
            canvas.drawCircle(switchHit.centerX(), switchHit.centerY(), 30f, paint)
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 3f
            paint.color = UiTheme.alpha(Color.WHITE, 200)
            canvas.drawCircle(switchHit.centerX(), switchHit.centerY(), 30f, paint)
            paint.style = Paint.Style.FILL
            textPaint.textSize = 26f
            textPaint.color = Color.WHITE
            canvas.drawText(if (showUraCard) "表" else "裏", switchHit.centerX(), switchHit.centerY() + 9f, textPaint)
        }

        val titleY = skin.config.decimal("SongSelect_Difficulty_Select_Title", 210f, 1)
        val subtitleY = skin.config.decimal("SongSelect_Difficulty_Select_SubTitle", 270f, 1)
        drawCenteredText(canvas, song.title,
            skin.config.decimal("SongSelect_Difficulty_Select_Title", 960f), titleY,
            42f, 900f, Color.rgb(34, 24, 28))
        val subtitle = song.subtitle.ifEmpty { song.genre.orEmpty() }
        if (subtitle.isNotBlank()) {
            drawCenteredText(canvas, subtitle,
                skin.config.decimal("SongSelect_Difficulty_Select_SubTitle", 960f), subtitleY,
                20f, 900f, Color.rgb(78, 64, 68))
        }
        selectedBestScore(song)?.let { best ->
            drawCenteredText(canvas, "Best $best",
                skin.config.decimal("SongSelect_Difficulty_Select_SubTitle", 960f), subtitleY + 34f,
                24f, 900f, Color.rgb(34, 24, 28))
        }
        selectedPlayStats(song)?.let { attempt ->
            drawCenteredText(canvas, playStatsSummary(attempt),
                skin.config.decimal("SongSelect_Difficulty_Select_SubTitle", 960f), subtitleY + 66f,
                17f, 900f, Color.rgb(78, 64, 68))
        }

        if (selectedCourse != null) {
            val position = (selectedCourse.index + 2).coerceIn(2, 6)
            val cursor = skin.bitmap(OpenTaikoAsset.SONG_DIFFICULTY)
            if (cursor != null) {
                val source = skin.config.rectangleXYWH("SongSelect_Difficulty_Select_Bar_Cursor_Rect",
                    SkinRect(0f, 0f, 389f, 171f))
                drawSource(canvas, OpenTaikoAsset.SONG_DIFFICULTY, rect(source),
                    skin.config.decimal("SongSelect_Difficulty_Select_Bar_X", 245f, position),
                    skin.config.decimal("SongSelect_Difficulty_Select_Bar_Y", 264f, position))
            }
        }
    }

    private fun drawDifficultyCard(canvas: Canvas, image: android.graphics.Bitmap, position: Int, source: SkinRect, xOffset: Float = 0f, alpha: Int = 255) {
        val x = skin.config.decimal("SongSelect_Difficulty_Bar_X", 383f, position) + xOffset
        val y = skin.config.decimal("SongSelect_Difficulty_Bar_Y", 405f, position)
        val sourceRect = rect(source)
        drawSource(canvas, OpenTaikoAsset.SONG_DIFFICULTY_BAR, image, sourceRect, x, y,
            sourceRect.width().toFloat(), sourceRect.height().toFloat(), alpha)
    }

    private fun drawDifficultyBackPanel(canvas: Canvas, position: Int) {
        val x = skin.config.decimal("SongSelect_Difficulty_Select_Bar_Back_X", 245f, position)
        val y = skin.config.decimal("SongSelect_Difficulty_Select_Bar_Back_Y", 363f, position)
        val source = skin.config.rectangleXYWH("SongSelect_Difficulty_Select_Bar_Back1_Rect",
            SkinRect(0f, 171f, 389f, 584f))
        drawSource(canvas, OpenTaikoAsset.SONG_DIFFICULTY, rect(source), x, y)
    }

    private fun drawDifficultyNumber(canvas: Canvas, level: Int, index: Int, xOffset: Float = 0f) {
        val image = skin.bitmap(OpenTaikoAsset.SONG_DIFFICULTY_NUMBER) ?: return
        val cellWidth = image.width / 10
        val x = skin.config.decimal("SongSelect_Difficulty_Number_X", 747f, index) + xOffset
        val y = skin.config.decimal("SongSelect_Difficulty_Number_Y", 653f, index)
        val intervalX = skin.config.decimal("SongSelect_Difficulty_Number_Interval", 17f)
        val intervalY = skin.config.decimal("SongSelect_Difficulty_Number_Interval", 0f, 1)
        level.toString().reversed().forEachIndexed { digitIndex, ch ->
            val digit = ch.digitToIntOrNull() ?: return@forEachIndexed
            val offset = digitIndex - (level.toString().length / 2f)
            val left = x - intervalX * offset
            val top = y - intervalY * offset
            drawSource(canvas, OpenTaikoAsset.SONG_DIFFICULTY_NUMBER, image,
                Rect(digit * cellWidth, 0, (digit + 1) * cellWidth, image.height),
                left, top, cellWidth.toFloat(), image.height.toFloat())
        }
    }

    private fun drawDifficultyStars(canvas: Canvas, level: Int, index: Int, xOffset: Float = 0f) {
        val star = skin.bitmap(OpenTaikoAsset.SONG_DIFFICULTY_STAR) ?: return
        val x = skin.config.decimal("SongSelect_Difficulty_Star_X", 666f, index) + xOffset
        val y = skin.config.decimal("SongSelect_Difficulty_Star_Y", 689f, index)
        val intervalX = skin.config.decimal("SongSelect_Difficulty_Star_Interval", 15f)
        val intervalY = skin.config.decimal("SongSelect_Difficulty_Star_Interval", 0f, 1)
        val count = level.coerceIn(0, 10)
        repeat(count) { starIndex ->
            skin.drawNative(canvas, OpenTaikoAsset.SONG_DIFFICULTY_STAR,
                x + intervalX * starIndex, y + intervalY * starIndex)
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val point = virtualPoint(event.x, event.y)
        lastTouchX = event.x
        lastTouchY = event.y
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                longPressTriggered = false
                downSongIndex = if (courseVisible) null else songAt(point.first, point.second)
                removeCallbacks(longPress)
                postDelayed(longPress, 650L)
                return true
            }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(longPress)
                if (longPressTriggered) return true
                if (courseVisible) {
                    courseTap(point.first, point.second)
                } else {
                    if (favoriteHit(point.first, point.second)) {
                        toggleSelectedFavorite()
                        return true
                    }
                    val delta = downY - event.y
                    if (abs(delta) > 40f) {
                        if (visibleSongs.isNotEmpty()) {
                            selectedIndex = wrap(selectedIndex + if (delta > 0f) 1 else -1, visibleSongs.size)
                            syncUraState(); selectedCourseIndex = visibleSongs[selectedIndex].playableCourses(twoPlayerMode).firstOrNull()?.index ?: 0
                            refreshDescription()
                            invalidate()
                        }
                    } else {
                        songAt(point.first, point.second)?.let { index ->
                            selectedIndex = index
                            syncUraState(); selectedCourseIndex = visibleSongs[index].playableCourses(twoPlayerMode).firstOrNull()?.index ?: 0
                            setCourseVisible(visibleSongs[index].playableCourses(twoPlayerMode).isNotEmpty())
                        }
                    }
                }
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                removeCallbacks(longPress)
                return true
            }
        }
        return true
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (event?.action != KeyEvent.ACTION_DOWN) return super.onKeyDown(keyCode, event)
        if (courseVisible) {
            when (keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT -> {
                    moveCourse(-1)
                    return true
                }
                KeyEvent.KEYCODE_DPAD_RIGHT -> {
                    moveCourse(1)
                    return true
                }
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_DPAD_CENTER -> {
                    playSelectedCourse()
                    return true
                }
                KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> {
                    setCourseVisible(false)
                    return true
                }
            }
        } else {
            when (keyCode) {
                KeyEvent.KEYCODE_DPAD_UP -> {
                    moveSong(-1)
                    return true
                }
                KeyEvent.KEYCODE_DPAD_DOWN -> {
                    moveSong(1)
                    return true
                }
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_DPAD_CENTER -> {
                    if (visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode)?.isNotEmpty() == true) {
                        setCourseVisible(true)
                    }
                    return true
                }
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun moveSong(direction: Int) {
        if (visibleSongs.isEmpty()) return
        selectedIndex = wrap(selectedIndex + direction, visibleSongs.size)
        syncUraState(); selectedCourseIndex = visibleSongs[selectedIndex].playableCourses(twoPlayerMode).firstOrNull()?.index ?: 0
        refreshDescription()
        invalidate()
    }

    private fun moveCourse(direction: Int) {
        val song = visibleSongs.getOrNull(selectedIndex) ?: return
        val next = courseIndexAfter(song.playableCourses(twoPlayerMode), selectedCourseIndex, direction) ?: return
        selectedCourseIndex = next
        refreshDescription()
        invalidate()
    }

    private fun playSelectedCourse() {
        val song = visibleSongs.getOrNull(selectedIndex) ?: return
        selectedCourse(song)?.let { onPlay(song, it) }
    }

    /** The flip badge sits on the Oni card's top-right corner when the song
     *  carries both Oni and Edit courses. */
    private fun oniSwitchRect(oniPresent: Boolean, uraPresent: Boolean): RectF? {
        if (!oniPresent || !uraPresent) return null
        val cardX = skin.config.decimal("SongSelect_Difficulty_Bar_X", 383f, 5)
        val cardY = skin.config.decimal("SongSelect_Difficulty_Bar_Y", 405f, 5)
        return RectF(cardX + 207f - 64f, cardY + 8f, cardX + 207f - 8f, cardY + 64f)
    }

    private fun courseTap(x: Float, y: Float) {
        val song = visibleSongs.getOrNull(selectedIndex) ?: return
        val closeX = skin.config.decimal("SongSelect_Difficulty_Bar_X", 383f)
        val closeY = skin.config.decimal("SongSelect_Difficulty_Bar_Y", 405f)
        if (x in closeX..(closeX + 129f) && y in closeY..(closeY + 354f)) {
            setCourseVisible(false)
            return
        }
        val courseList = song.playableCourses(twoPlayerMode)
        val oni = courseList.firstOrNull { it.index == 3 }
        val ura = courseList.firstOrNull { it.index == 4 }
        // The Oni slot is the flip button: tapping the badge turns the card
        // between 表 (Oni) and 裏 (Edit), tapping the card body plays it.
        oniSwitchRect(oni != null, ura != null)?.let { badge ->
            if (x in badge.left..badge.right && y in badge.top..badge.bottom) {
                showingUra = !showingUra
                selectedCourseIndex = if (showingUra) 4 else 3
                refreshDescription()
                invalidate()
                return
            }
        }
        for (course in courseList) {
            val position = course.index.coerceIn(0, 4) + 2
            val hidden = when {
                course.index == 3 && !showOniCard(oni, ura) -> true
                course.index == 4 && !showUraCard(ura) -> true
                else -> false
            }
            if (hidden) continue
            val cardX = skin.config.decimal("SongSelect_Difficulty_Bar_X", 639f, position)
            val cardY = skin.config.decimal("SongSelect_Difficulty_Bar_Y", 405f, position)
            if (x in cardX..(cardX + 207f) && y in cardY..(cardY + 354f)) {
                selectedCourseIndex = course.index
                onPlay(song, course)
                return
            }
        }
    }

    private fun showOniCard(oni: CourseMeta?, ura: CourseMeta?): Boolean =
        oni != null && !(ura != null && showingUra)

    private fun showUraCard(ura: CourseMeta?): Boolean = ura != null && showingUra

    private fun songAt(x: Float, y: Float): Int? {
        if (visibleSongs.isEmpty()) return null
        val slotCount = skin.config.integer("SongSelect_Bar_Count", 9).coerceIn(1, 9)
        val centerSlot = slotCount / 2
        var closest: Pair<Int, Float>? = null
        for (slot in 0 until slotCount) {
            val rowX = skin.config.decimal("SongSelect_Bar_X", 321f, slot)
            val rowY = skin.config.decimal("SongSelect_Bar_Y", -190f, slot)
            if (x < rowX - 60f || x > rowX + 1008f || y < rowY - 24f || y > rowY + 168f) continue
            val distance = abs(y - (rowY + 69f))
            val index = wrap(selectedIndex + slot - centerSlot, visibleSongs.size)
            if (closest == null || distance < closest!!.second) closest = index to distance
        }
        return closest?.first
    }

    fun setCourseVisible(show: Boolean) {
        courseVisible = show && visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode)?.isNotEmpty() == true
        refreshDescription()
        onCourseVisibilityChanged(courseVisible)
        invalidate()
    }

    fun closeCoursePane(): Boolean {
        if (!courseVisible) return false
        setCourseVisible(false)
        return true
    }

    fun toggleSelectedFavorite() {
        visibleSongs.getOrNull(selectedIndex)?.let { song ->
            onToggleFavorite(song)
            refreshDescription()
            invalidate()
        }
    }

    private fun favoriteHit(x: Float, y: Float): Boolean {
        val image = skin.bitmap(OpenTaikoAsset.SONG_FAVORITE) ?: return false
        val slotCount = skin.config.integer("SongSelect_Bar_Count", 9).coerceIn(1, 9)
        val centerSlot = slotCount / 2
        val centerX = skin.config.decimal("SongSelect_Bar_X", 321f, centerSlot) +
            skin.config.decimal("SongSelect_FavoriteStatus_Offset", 135f)
        val centerY = skin.config.decimal("SongSelect_Bar_Y", -190f, centerSlot) +
            skin.config.decimal("SongSelect_FavoriteStatus_Offset", 45f, 1)
        return abs(x - centerX) <= image.width / 2f + 18f &&
            abs(y - centerY) <= image.height / 2f + 18f
    }

    fun refresh() {
        selectedIndex = selectedIndex.coerceIn(0, (visibleSongs.size - 1).coerceAtLeast(0))
        syncUraState(); selectedCourseIndex = visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode)?.firstOrNull()?.index ?: 0
        setCourseVisible(false)
    }

    fun toggleFavoriteFilter() {
        favoriteOnly = !favoriteOnly
        selectedIndex = selectedIndex.coerceIn(0, (visibleSongs.size - 1).coerceAtLeast(0))
        syncUraState(); selectedCourseIndex = visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode)?.firstOrNull()?.index ?: 0
        setCourseVisible(false)
        refreshDescription()
        invalidate()
    }

    fun setRecentOnly(enabled: Boolean) {
        recentOnly = enabled
        selectedIndex = selectedIndex.coerceIn(0, (visibleSongs.size - 1).coerceAtLeast(0))
        syncUraState(); selectedCourseIndex = visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode)?.firstOrNull()?.index ?: 0
        setCourseVisible(false)
        refreshDescription()
        invalidate()
    }

    fun setSearchQuery(query: String) {
        searchQuery = query.trim()
        selectedIndex = selectedIndex.coerceIn(0, (visibleSongs.size - 1).coerceAtLeast(0))
        syncUraState(); selectedCourseIndex = visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode)?.firstOrNull()?.index ?: 0
        setCourseVisible(false)
        refreshDescription()
        invalidate()
    }

    private fun refreshDescription() {
        val song = visibleSongs.getOrNull(selectedIndex)
        val searchDescription = searchQuery.takeIf { it.isNotBlank() }?.let { "検索「$it」。" }.orEmpty()
        val listDescription = buildString {
            if (favoriteOnly) append("お気に入り一覧。")
            if (recentOnly) append("最近遊んだ曲一覧。")
            if (!favoriteOnly && !recentOnly) append("曲一覧。")
            append(searchDescription)
        }
        contentDescription = if (song == null) {
            "${listDescription}${emptyListMessage(searchQuery, recentOnly, favoriteOnly)}"
        } else if (courseVisible) {
            "${listDescription}${song.title}。難易度選択。選択中 ${selectedCourse(song)?.name ?: "なし"}。${song.playableCourses(twoPlayerMode).size}譜面。左右で難易度、決定で演奏、戻るで曲一覧${selectedBestScore(song)?.let { "。自己ベスト $it" } ?: ""}${bestScoreFor2?.invoke(song, selectedCourse(song)?.index ?: -1)?.let { "。2Pベスト $it" } ?: ""}${selectedPlayStats(song)?.let { "。${playStatsSummary(it)}" } ?: ""}${song.playCount.takeIf { it > 0 }?.let { "。プレイ ${it}回" } ?: ""}"
        } else {
            "${listDescription}選択中 ${song.title}${if (isFavorite(song)) "。お気に入り" else ""}。上下キーまたはスワイプで曲を選択、決定またはタップで難易度選択${selectedBestScore(song)?.let { "。自己ベスト $it" } ?: ""}${selectedPlayStats(song)?.let { "。${playStatsSummary(it)}" } ?: ""}${song.playCount.takeIf { it > 0 }?.let { "。プレイ ${it}回" } ?: ""}"
        }
    }

    /** OpenTaiko starts on the ura face only when the song has no omote. */
    private fun syncUraState() {
        val courses = visibleSongs.getOrNull(selectedIndex)?.playableCourses(twoPlayerMode) ?: return
        showingUra = courses.none { it.index == 3 } && courses.any { it.index == 4 }
    }

    private fun selectedCourse(song: SongEntry): CourseMeta? =
        song.playableCourses(twoPlayerMode).firstOrNull { it.index == selectedCourseIndex } ?: song.playableCourses(twoPlayerMode).firstOrNull()

    private fun selectedBestScore(song: SongEntry): Int? =
        selectedCourse(song)?.let { bestScoreFor?.invoke(song, it.index) }

    private fun selectedPlayStats(song: SongEntry): PlayHistoryEntry? =
        selectedCourse(song)?.let { lastPlayFor?.invoke(song, it.index) }

    private fun genreIndex(genre: String?): Int = when (genre?.trim()?.lowercase()) {
        "anime", "アニメ" -> 1
        "game", "ゲーム", "ゲームバラエティ", "game variety" -> 2
        "namco", "ナムコオリジナル", "namco original" -> 3
        "classic", "クラシック" -> 4
        "variety", "バラエティ" -> 5
        "kids", "キッズ" -> 6
        "vocaloid", "ボーカロイド" -> 7
        "recent", "最近遊んだ曲" -> 8
        else -> 0
    }

    /** OpenTaiko recolors its grayscale genre sprites with the song's genre
     *  color (sprite.color4). SimpleStyle ships gray bars precisely for this.
     *  Defaults follow the classic genre palette; a skin may override each
     *  entry with TjaPocket_GenreColor_<n> = RRGGBB. */
    private fun genreColor(genre: String?): Int {
        val index = genreIndex(genre)
        val override = skin?.config?.value("TjaPocket_GenreColor_$index")?.trim().orEmpty()
        if (override.isNotEmpty()) {
            runCatching { return Color.parseColor(if (override.startsWith("#")) override else "#$override") }
        }
        return when (index) {
            1 -> 0xFF9C6AE8.toInt()   // アニメ
            2 -> 0xFF58B858.toInt()   // ゲーム
            3 -> 0xFFE89840.toInt()   // ナムコオリジナル
            4 -> 0xFF8A7A50.toInt()   // クラシック
            5 -> 0xFF5890D8.toInt()   // バラエティ
            6 -> 0xFF58C8A0.toInt()   // キッズ
            7 -> 0xFF78C8E8.toInt()   // ボーカロイド
            8 -> 0xFFB8A8D8.toInt()   // 最近
            else -> 0xFFE8609C.toInt() // ポップ
        }
    }

    /** Lightens a tint toward white so MULTIPLY on the gray sprite keeps the
     *  pastel tone the skin was drawn for. */
    private fun pastel(color: Int, strength: Float = 0.55f): Int {
        fun mix(c: Int) = (255 - (255 - c) * strength).toInt().coerceIn(0, 255)
        return Color.rgb(mix(Color.red(color)), mix(Color.green(color)), mix(Color.blue(color)))
    }

    private fun virtualPoint(x: Float, y: Float): Pair<Float, Float> =
        ((x - offsetX) / scale) to ((y - offsetY) / scale)

    private fun wrap(value: Int, size: Int): Int = ((value % size) + size) % size

    private fun drawCenteredText(canvas: Canvas, value: String, x: Float, y: Float, size: Float, maxWidth: Float,
                                 color: Int = Color.WHITE) {
        textPaint.color = color
        var textSize = size
        textPaint.textAlign = Paint.Align.CENTER
        while (textSize > 12f) {
            textPaint.textSize = textSize
            if (textPaint.measureText(value) <= maxWidth) break
            textSize -= 1f
        }
        canvas.drawText(value, x, y + textSize, textPaint)
    }

    private fun drawSource(canvas: Canvas, asset: String, source: Rect, left: Float, top: Float, alpha: Int = 255) {
        drawSource(canvas, asset, skin.bitmap(asset), source, left, top, source.width().toFloat(), source.height().toFloat(), alpha)
    }

    private fun drawSource(canvas: Canvas, asset: String, image: android.graphics.Bitmap?, source: Rect,
                           left: Float, top: Float, destWidth: Float, destHeight: Float, alpha: Int = 255) {
        if (image == null || source.width() <= 0 || source.height() <= 0) return
        paint.alpha = alpha.coerceIn(0, 255)
        canvas.drawBitmap(image, source, RectF(left, top, left + destWidth, top + destHeight), paint)
        paint.alpha = 255
    }

    private fun rect(value: SkinRect): Rect = Rect(
        value.left.toInt(), value.top.toInt(), value.right.toInt(), value.bottom.toInt()
    )

    private companion object {
        val SkinPointFallback = com.drawk.tjapocket.skin.SkinPoint(474f, 93f)
        val SkinPointFallbackSubtitle = com.drawk.tjapocket.skin.SkinPoint(474f, 135f)
    }
}

/** Match every whitespace-separated token against the fields users see in the song list. */
internal fun songMatchesQuery(song: SongEntry, query: String): Boolean {
    val searchable = listOf(song.title, song.subtitle, song.genre.orEmpty()).joinToString(" ")
    return query.trim().split(Regex("\\s+")).filter(String::isNotBlank)
        .all { token -> searchable.contains(token, ignoreCase = true) }
}

/** Apply the same list scopes for the native and OpenTaiko renderers. */
internal fun visibleSongEntries(
    songs: List<SongEntry>,
    recentOnly: Boolean,
    favoriteOnly: Boolean,
    query: String = "",
    isFavorite: (SongEntry) -> Boolean = { false }
): List<SongEntry> {
    var result = songs
    if (recentOnly) result = result.filter { it.lastPlayedAt > 0L }
    if (favoriteOnly) result = result.filter(isFavorite)
    if (query.isNotBlank()) result = result.filter { songMatchesQuery(it, query) }
    return if (recentOnly) result.sortedWith(compareByDescending<SongEntry> { it.lastPlayedAt }.thenBy { it.title }) else result
}

/** One canonical empty-state text shared by the native hint, the OpenTaiko wheel and accessibility. */
internal fun emptyListMessage(query: String, recentOnly: Boolean, favoriteOnly: Boolean): String = when {
    query.isNotBlank() && recentOnly -> "最近遊んだ曲に一致する検索結果はありません"
    query.isNotBlank() && favoriteOnly -> "お気に入りに一致する検索結果はありません"
    query.isNotBlank() -> "検索結果がありません"
    recentOnly -> "最近遊んだ曲はありません"
    favoriteOnly -> "お気に入りはありません"
    else -> "曲がありません"
}
