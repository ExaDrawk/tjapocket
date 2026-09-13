package com.drawk.tjapocket.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.TextView
import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.data.SongEntry

/** Song list with a responsive course sheet. */
@SuppressLint("ViewConstructor")
class SongSelectView(
    context: Context,
    private val songs: List<SongEntry>,
    private val onPlay: (SongEntry, CourseMeta) -> Unit,
    private val onAddSongs: () -> Unit,
    private val onSettings: () -> Unit
) : FrameLayout(context) {

    private val listAdapter = SongAdapter()
    private lateinit var emptyHint: TextView
    private lateinit var sheetOverlay: FrameLayout
    private lateinit var sheet: LinearLayout
    private lateinit var courseTitle: TextView
    private lateinit var courseMeta: TextView
    private lateinit var courseBody: LinearLayout
    private var selected: SongEntry? = null

    private fun dp(value: Float): Int = UiTheme.run { context.dp(value) }
    private fun sp(value: Float): Float = UiTheme.run { context.sp(value) }

    init {
        setBackgroundColor(UiTheme.Background)
        buildUi()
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
            background = UiTheme.rounded(UiTheme.Surface, 22f, UiTheme.Rule, 1f, context)
            elevation = dp(10f).toFloat()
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
            setTextColor(UiTheme.Cyan)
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
        sheetOverlay.visibility = if (show) View.VISIBLE else View.GONE
        listAdapter.notifyDataSetChanged()
    }

    fun closeCoursePane(): Boolean {
        if (sheetOverlay.visibility != View.VISIBLE) return false
        showCoursePane(false)
        return true
    }

    fun refresh() {
        selected = null
        listAdapter.notifyDataSetChanged()
        emptyHint.visibility = if (songs.isEmpty()) View.VISIBLE else View.GONE
        showCoursePane(false)
    }

    private fun openCourse(song: SongEntry) {
        selected = song
        courseTitle.text = song.title
        courseMeta.text = listOfNotNull(
            song.subtitle.ifEmpty { null } ?: song.genre,
            "BPM ${song.bpm.toInt()}"
        ).joinToString("  ·  ")
        courseBody.removeAllViews()
        song.courses.forEachIndexed { index, course ->
            val accent = difficultyColor(course.index)
            val card = LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(82f)
                setPadding(dp(15f), dp(12f), dp(16f), dp(12f))
                background = UiTheme.button(context, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 14f)
                isClickable = true
                isFocusable = true
                contentDescription = "${course.name} 星${course.level}${if (course.hasBranch) " 分岐あり" else ""}"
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
        override fun getCount(): Int = songs.size
        override fun getItem(position: Int): SongEntry = songs[position]
        override fun getItemId(position: Int): Long = position.toLong()

        override fun getView(position: Int, convertView: View?, parent: ViewGroup?): View {
            val row = convertView as? LinearLayout ?: LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            val song = songs[position]
            row.removeAllViews()
            row.minimumHeight = dp(94f)
            row.setPadding(dp(15f), dp(13f), dp(15f), dp(13f))
            row.background = UiTheme.rounded(
                if (selected?.id == song.id) UiTheme.SurfaceStrong else UiTheme.Surface,
                16f, if (selected?.id == song.id) UiTheme.CyanDeep else UiTheme.Rule, 1f, context
            )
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
                    song.courses.size.toString() + "譜面"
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
            row.contentDescription = "${song.title}、BPM ${song.bpm.toInt()}、${song.courses.size}譜面"
            return row
        }
    }

    private class Space(context: Context, width: Int, height: Int) : View(context) {
        init { layoutParams = LinearLayout.LayoutParams(width, height) }
    }
}
