package com.drawk.tjapocket.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import com.drawk.tjapocket.core.PlayResult

/** Compact result card that remains usable on short landscape screens. */
@SuppressLint("ViewConstructor")
class ResultView(
    context: Context,
    private val result: PlayResult,
    private val songTitle: String,
    private val courseName: String,
    private val onRetry: () -> Unit,
    private val onBack: () -> Unit
) : LinearLayout(context) {

    private fun dp(value: Float): Int = UiTheme.run { context.dp(value) }
    private fun sp(value: Float): Float = UiTheme.run { context.sp(value) }

    init {
        orientation = VERTICAL
        setBackgroundColor(UiTheme.Background)
        buildUi()
    }

    private fun buildUi() {
        val scroll = ScrollView(context).apply {
            isFillViewport = true
            clipToPadding = false
        }
        val content = LinearLayout(context).apply {
            orientation = VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(24f), dp(22f), dp(24f), dp(24f))
        }
        scroll.addView(content, ViewGroup.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ))
        addView(scroll, LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        content.addView(TextView(context).apply {
            text = "PLAY RESULT"
            textSize = sp(12f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Cyan)
            letterSpacing = 0.18f
            includeFontPadding = false
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(8f) })

        val header = TextView(context).apply {
            text = when {
                result.allPerfect -> "全良"
                result.fullCombo -> "フルコンボ"
                result.cleared -> "クリア"
                else -> "もう一度"
            }
            textSize = sp(38f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(when {
                result.allPerfect -> UiTheme.Gold
                result.fullCombo -> UiTheme.Vermilion
                result.cleared -> UiTheme.Green
                else -> UiTheme.Muted
            })
            includeFontPadding = false
        }
        content.addView(header, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(8f) })

        content.addView(TextView(context).apply {
            text = songTitle
            textSize = sp(19f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            gravity = Gravity.CENTER
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ))
        content.addView(TextView(context).apply {
            text = courseName
            textSize = sp(13f)
            setTextColor(UiTheme.Muted)
            gravity = Gravity.CENTER
            setPadding(0, dp(4f), 0, dp(16f))
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ))

        val scoreCard = LinearLayout(context).apply {
            orientation = VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(20f), dp(13f), dp(20f), dp(14f))
            background = UiTheme.rounded(UiTheme.Surface, 18f, UiTheme.Rule, 1f, context)
        }
        scoreCard.addView(TextView(context).apply {
            text = "SCORE"
            textSize = sp(11f)
            setTextColor(UiTheme.Muted)
            letterSpacing = 0.16f
        })
        scoreCard.addView(TextView(context).apply {
            text = "%07d".format(result.score)
            textSize = sp(48f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            includeFontPadding = false
        })
        content.addView(scoreCard, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(14f) })

        val grid = LinearLayout(context).apply {
            orientation = VERTICAL
        }
        val first = LinearLayout(context).apply { orientation = HORIZONTAL }
        val second = LinearLayout(context).apply { orientation = HORIZONTAL }
        addCell(first, "良", result.perfect, UiTheme.Gold)
        addCell(first, "可", result.good, UiTheme.Cyan)
        addCell(second, "不可", result.bad, UiTheme.Bad)
        addCell(second, "連打", result.rollHits, UiTheme.Vermilion)
        grid.addView(first, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(8f) })
        grid.addView(second, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ))
        content.addView(grid, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(14f) })

        val info = LinearLayout(context).apply {
            orientation = VERTICAL
            setPadding(dp(18f), dp(14f), dp(18f), dp(14f))
            background = UiTheme.rounded(UiTheme.BackgroundRaised, 14f, UiTheme.Rule, 1f, context)
        }
        info.addView(TextView(context).apply {
            text = "最大コンボ  ${result.maxCombo}"
            textSize = sp(15f)
            setTextColor(UiTheme.Ink)
        })
        val gauge = ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            progress = result.gauge.toInt().coerceIn(0, 100)
            progressTintList = UiTheme.tint(if (result.cleared) UiTheme.Gold else UiTheme.Cyan)
            progressBackgroundTintList = UiTheme.tint(UiTheme.SurfaceStrong)
            contentDescription = "魂ゲージ ${result.gauge.toInt()}パーセント"
        }
        info.addView(gauge, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, dp(10f)
        ).apply { topMargin = dp(10f); bottomMargin = dp(6f) })
        info.addView(TextView(context).apply {
            text = "魂ゲージ ${result.gauge.toInt()}%"
            textSize = sp(12f)
            setTextColor(UiTheme.Muted)
        })
        content.addView(info, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(16f) })

        val buttons = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER
        }
        buttons.addView(action("もう1回", onRetry), LinearLayout.LayoutParams(
            0, dp(58f), 1f
        ).apply { rightMargin = dp(6f) })
        buttons.addView(action("曲選択へ", onBack), LinearLayout.LayoutParams(
            0, dp(58f), 1f
        ).apply { leftMargin = dp(6f) })
        content.addView(buttons, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ))
    }

    private fun addCell(parent: LinearLayout, label: String, value: Int, color: Int) {
        val cell = LinearLayout(context).apply {
            orientation = VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(8f), dp(12f), dp(8f), dp(11f))
            background = UiTheme.rounded(UiTheme.Surface, 14f, UiTheme.Rule, 1f, context)
        }
        cell.addView(TextView(context).apply {
            text = label
            textSize = sp(14f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(color)
        })
        cell.addView(TextView(context).apply {
            text = value.toString()
            textSize = sp(29f)
            typeface = Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            includeFontPadding = false
        })
        parent.addView(cell, LinearLayout.LayoutParams(
            0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f
        ).apply { if (parent.childCount > 0) leftMargin = dp(4f) })
    }

    private fun action(label: String, callback: () -> Unit): TextView = TextView(context).apply {
        text = label
        textSize = sp(16f)
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
        gravity = Gravity.CENTER
        setTextColor(UiTheme.Ink)
        background = UiTheme.button(context, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 14f)
        minHeight = dp(56f)
        isClickable = true
        isFocusable = true
        setOnClickListener { callback() }
    }
}
