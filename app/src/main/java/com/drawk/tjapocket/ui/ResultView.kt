package com.drawk.tjapocket.ui

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import com.drawk.tjapocket.core.DanExamStatus
import com.drawk.tjapocket.core.DanExamType
import com.drawk.tjapocket.core.DanExamResult
import com.drawk.tjapocket.core.PlayResult
import com.drawk.tjapocket.core.clearGaugeThreshold
import com.drawk.tjapocket.skin.OpenTaikoAsset
import com.drawk.tjapocket.skin.OpenTaikoSkin
import com.drawk.tjapocket.skin.SkinRect
import kotlin.math.floor
import kotlin.math.min

/** Compact result card that remains usable on short landscape screens. */
@SuppressLint("ViewConstructor")
class ResultView(
    context: Context,
    private val result: PlayResult,
    private val songTitle: String,
    private val courseName: String,
    private val onRetry: () -> Unit,
    private val onBack: () -> Unit,
    private val skin: OpenTaikoSkin? = null,
    private val courseIndex: Int = 0,
    private val courseLevel: Int = 1,
    private val bestScore: Int = -1,
    private val newBest: Boolean = false,
    private val practiceMode: Boolean = false,
    private val replayMode: Boolean = false,
    private val onReplay: (() -> Unit)? = null,
    private val result2: PlayResult? = null
) : LinearLayout(context) {

    private val resultActionViews = ArrayList<View>()
    private var resultActionIndex = 0
    private var resultAnimationFinished = false
    private val resultAnimationCompletion = Runnable { resultAnimationFinished = true }

    // OpenTaiko keeps the result counter running until the mountain/result
    // reveal (MountainAppearValue) is reached.  Mobile actions remain
    // directly tappable, while hardware Enter follows the source-stage flow.
    private val resultAnimationDurationMs = 10_275L

    private fun dp(value: Float): Int = UiTheme.run { context.dp(value) }
    private fun sp(value: Float): Float = UiTheme.run { context.sp(value) }

    init {
        orientation = VERTICAL
        descendantFocusability = ViewGroup.FOCUS_AFTER_DESCENDANTS
        setBackgroundColor(if (skin == null) UiTheme.Background else Color.BLACK)
        if (skin == null) buildUi() else buildOpenTaikoUi()
        postDelayed(resultAnimationCompletion, resultAnimationDurationMs)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        post { resultActionViews.getOrNull(resultActionIndex)?.requestFocus() }
    }

    override fun onDetachedFromWindow() {
        removeCallbacks(resultAnimationCompletion)
        super.onDetachedFromWindow()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.action == KeyEvent.ACTION_UP) {
            when (event.keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
                KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN,
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE,
                KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_BACK,
                KeyEvent.KEYCODE_ESCAPE -> return true
            }
        }
        if (event.action == KeyEvent.ACTION_DOWN) {
            when (event.keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_UP -> {
                    moveResultAction(-1)
                    return true
                }
                KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_DPAD_DOWN -> {
                    moveResultAction(1)
                    return true
                }
                KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE -> {
                    if (!resultAnimationFinished) {
                        resultAnimationFinished = true
                        removeCallbacks(resultAnimationCompletion)
                        resultActionViews.getOrNull(resultActionIndex)?.post {
                            resultActionViews.getOrNull(resultActionIndex)?.requestFocus()
                        }
                    } else {
                        onBack()
                    }
                    return true
                }
                KeyEvent.KEYCODE_DPAD_CENTER -> {
                    resultActionViews.getOrNull(resultActionIndex)?.performClick()
                    return true
                }
                KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> {
                    onBack()
                    return true
                }
            }
        }
        return super.dispatchKeyEvent(event)
    }

    private fun registerResultActions(container: ViewGroup) {
        resultActionViews.clear()
        for (index in 0 until container.childCount) resultActionViews.add(container.getChildAt(index))
        resultActionIndex = 0
        container.post { resultActionViews.firstOrNull()?.requestFocus() }
    }

    private fun moveResultAction(direction: Int) {
        if (resultActionViews.isEmpty()) return
        resultActionIndex = (resultActionIndex + direction + resultActionViews.size) % resultActionViews.size
        resultActionViews[resultActionIndex].requestFocus()
    }

    private fun buildOpenTaikoUi() {
        val stage = FrameLayout(context)
        stage.addView(OpenTaikoResultCanvas(
            context, skin!!, result, songTitle, courseName, courseIndex, courseLevel,
            bestScore, newBest, practiceMode, replayMode, onReplay != null, result2
        ),
            FrameLayout.LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))

        // OpenTaiko's result stage has no Android card footer. Keep the two
        // mobile actions in the lower-right over the panel's empty gradient,
        // where they read as part of the skin instead of clipping the header.
        val actions = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.END or Gravity.CENTER_VERTICAL
            setPadding(0, dp(8f), dp(24f), dp(48f))
        }
        onReplay?.let { callback ->
            actions.addView(skinAction("リプレイ", "保存した演奏を再生", callback), LinearLayout.LayoutParams(dp(160f), dp(54f)).apply {
                rightMargin = dp(10f)
            })
        }
        actions.addView(skinAction("もう一度", "同じ譜面をもう一度演奏", onRetry), LinearLayout.LayoutParams(dp(160f), dp(54f)).apply {
            rightMargin = dp(10f)
        })
        actions.addView(skinAction("曲選択", "曲選択に戻る", onBack), LinearLayout.LayoutParams(dp(148f), dp(54f)))
        registerResultActions(actions)
        stage.addView(actions, FrameLayout.LayoutParams(LayoutParams.MATCH_PARENT, dp(76f), Gravity.BOTTOM or Gravity.END))
        addView(stage, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
    }

    private fun skinAction(label: String, description: String, callback: () -> Unit): TextView =
        TextView(context).apply {
            text = label
            setTextSize(android.util.TypedValue.COMPLEX_UNIT_DIP, 15f)
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif", Typeface.BOLD)
            gravity = Gravity.CENTER
            setTextColor(Color.argb(235, 255, 255, 255))
            minHeight = dp(46f)
            // Quiet glass chips matching the song-select controls, so the mobile
            // actions blend into the result panel instead of floating over it.
            background = android.graphics.drawable.GradientDrawable().apply {
                setColor(Color.argb(74, 16, 12, 20))
                cornerRadius = dp(12f).toFloat()
                setStroke(dp(1f), Color.argb(52, 255, 255, 255))
            }
            contentDescription = description
            isClickable = true
            isFocusable = true
            isFocusableInTouchMode = true
            setOnClickListener { callback() }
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
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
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
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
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
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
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
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            includeFontPadding = false
        })
        if (bestScore >= 0) {
            scoreCard.addView(TextView(context).apply {
                text = if (newBest) "Best $bestScore!" else "Best $bestScore"
                textSize = sp(15f)
                typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
                setTextColor(if (newBest) UiTheme.Gold else UiTheme.Muted)
            })
        }
        if (practiceMode) {
            scoreCard.addView(TextView(context).apply {
                text = "練習（記録なし）"
                textSize = sp(13f)
                setTextColor(UiTheme.Vermilion)
            })
        }
        content.addView(scoreCard, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(14f) })

        result2?.let { r2 ->
            val card2 = LinearLayout(context).apply {
                orientation = VERTICAL
                gravity = Gravity.CENTER
                setPadding(dp(20f), dp(13f), dp(20f), dp(14f))
                background = UiTheme.rounded(UiTheme.Surface, 18f, UiTheme.Rule, 1f, context)
            }
            card2.addView(TextView(context).apply {
                text = "2P"
                textSize = sp(11f)
                setTextColor(UiTheme.Muted)
                letterSpacing = 0.16f
            })
            card2.addView(TextView(context).apply {
                text = "%07d".format(r2.score)
                textSize = sp(34f)
                typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
                setTextColor(UiTheme.Ink)
                includeFontPadding = false
            })
            card2.addView(TextView(context).apply {
                text = "良 ${r2.perfect} / 可 ${r2.good} / 不可 ${r2.bad} / コンボ ${r2.maxCombo}"
                textSize = sp(13f)
                setTextColor(UiTheme.Muted)
            })
            content.addView(card2, LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(14f) })
        }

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
        if (result.towerLivesRemaining >= 0) {
            info.addView(TextView(context).apply {
                text = "残機  ${result.towerLivesRemaining}/${result.towerLivesMax}"
                textSize = sp(15f)
                setTextColor(UiTheme.Ink)
            })
        }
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

        if (result.danExamResults.isNotEmpty()) {
            val examCard = LinearLayout(context).apply {
                orientation = VERTICAL
                setPadding(dp(18f), dp(14f), dp(18f), dp(14f))
                background = UiTheme.rounded(UiTheme.Surface, 14f, UiTheme.Rule, 1f, context)
            }
            examCard.addView(TextView(context).apply {
                val rank = result.danOverallStatus?.let { danRankText(it) }
                text = if (rank != null) "段位認定 — $rank" else "段位認定"
                textSize = sp(13f)
                setTextColor(
                    when (result.danOverallStatus) {
                        DanExamStatus.BETTER_SUCCESS -> UiTheme.Gold
                        DanExamStatus.SUCCESS, DanExamStatus.FAILURE, null ->
                            if (result.danFailedSegment >= 0) UiTheme.Vermilion else UiTheme.Muted
                    }
                )
                letterSpacing = 0.14f
            })
            for (row in result.danExamResults) {
                val statusText = when (row.status) {
                    DanExamStatus.BETTER_SUCCESS -> "金合格"
                    DanExamStatus.SUCCESS -> "赤合格"
                    DanExamStatus.FAILURE -> "未達"
                }
                val statusColor = when (row.status) {
                    DanExamStatus.BETTER_SUCCESS -> UiTheme.Gold
                    DanExamStatus.SUCCESS -> UiTheme.Vermilion
                    DanExamStatus.FAILURE -> UiTheme.Muted
                }
                examCard.addView(TextView(context).apply {
                    text = "${examTypeName(row.exam.type)} ${"%.1f".format(row.value)} — $statusText"
                    textSize = sp(14f)
                    setTextColor(statusColor)
                    setPadding(0, dp(6f), 0, 0)
                })
            }
            content.addView(examCard, LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(16f) })
        }

        val buttons = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER
        }
        onReplay?.let { callback ->
            buttons.addView(action("リプレイ", callback), LinearLayout.LayoutParams(
                0, dp(58f), 1f
            ).apply { rightMargin = dp(6f) })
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
        registerResultActions(buttons)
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
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(color)
        })
        cell.addView(TextView(context).apply {
            text = value.toString()
            textSize = sp(29f)
            typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif-condensed", Typeface.BOLD)
            setTextColor(UiTheme.Ink)
            includeFontPadding = false
        })
        parent.addView(cell, LinearLayout.LayoutParams(
            0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f
        ).apply { if (parent.childCount > 0) leftMargin = dp(4f) })
    }

    private fun action(label: String, callback: () -> Unit): TextView = TextView(context).apply {
        text = label
        contentDescription = label
        textSize = sp(16f)
        typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif", Typeface.BOLD)
        gravity = Gravity.CENTER
        setTextColor(UiTheme.Ink)
        background = UiTheme.button(context, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 14f)
        minHeight = dp(56f)
        isClickable = true
        isFocusable = true
        isFocusableInTouchMode = true
        setOnClickListener { callback() }
    }
}

/** Result screen that uses OpenTaiko's full-screen composition and panel. */
private class OpenTaikoResultCanvas(
    context: Context,
    private val skin: OpenTaikoSkin,
    private val result: PlayResult,
    private val songTitle: String,
    private val courseName: String,
    private val courseIndex: Int,
    private val courseLevel: Int,
    private val bestScore: Int,
    private val newBest: Boolean,
    private val practiceMode: Boolean,
    private val replayMode: Boolean,
    private val replayAvailable: Boolean,
    private val result2: PlayResult?
) : View(context) {
    init {
        val bestDescription = if (bestScore >= 0) {
            "、自己ベスト $bestScore${if (newBest) "、更新" else ""}"
        } else {
            ""
        }
        val modeDescription = if (practiceMode) "、練習モード（記録なし）" else ""
        val replayDescription = when {
            replayMode -> "、リプレイ（記録なし）"
            replayAvailable -> "、リプレイあり"
            else -> ""
        }
        val towerLives = if (result.towerLivesRemaining >= 0) "、残機 ${result.towerLivesRemaining}/${result.towerLivesMax}" else ""
        val p2 = result2?.let { "、2P スコア ${it.score} 良 ${it.perfect} 可 ${it.good} 不可 ${it.bad}" } ?: ""
        contentDescription = "$songTitle、$courseName、スコア ${result.score}、良 ${result.perfect}、可 ${result.good}、不可 ${result.bad}、連打 ${result.rollHits}、地雷 ${result.mine}、地雷回避 ${result.mineAvoid}、最大コンボ ${result.maxCombo}、魂ゲージ ${result.gauge.toInt()}パーセント$bestDescription$modeDescription$replayDescription$towerLives$p2${examDescription()}"
    }

    private fun examDescription(): String {
        if (result.danExamResults.isEmpty()) return ""
        val rank = result.danOverallStatus?.let { "、合否 ${danRankText(it)}" } ?: ""
        val failure = if (result.danFailedSegment >= 0) "、失格" else ""
        return rank + failure + result.danExamResults.joinToString("") { row ->
            val status = when (row.status) {
                DanExamStatus.BETTER_SUCCESS -> "金合格"
                DanExamStatus.SUCCESS -> "赤合格"
                DanExamStatus.FAILURE -> "未達"
            }
            "、試験 ${row.exam.type} ${status}"
        }
    }

    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val small = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = SkinFonts.medium(context) ?: Typeface.create("sans-serif", Typeface.BOLD)
    }
    private var scale = 1f
    private var offX = 0f
    private var offY = 0f
    private val width = skin.config.resolution.x.coerceAtLeast(1f)
    private val height = skin.config.resolution.y.coerceAtLeast(1f)

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        scale = min(w / width, h / height)
        offX = (w - width * scale) / 2f
        offY = (h - height * scale) / 2f
    }

    override fun onDraw(canvas: Canvas) {
        canvas.drawColor(Color.BLACK)
        canvas.save()
        canvas.translate(offX, offY)
        canvas.scale(scale, scale)
        val full = RectF(0f, 0f, width, height)
        if (courseIndex >= 5) {
            // Dan-i and tower results get their own background when the skin ships one
            // (Result_DanBackground), otherwise the standard one darkens.
            val danBg = skin.config.value("Result_DanBackground").ifEmpty { "6_Result/DanBackground.png" }
            if (!skin.draw(canvas, danBg, full)) {
                skin.draw(canvas, OpenTaikoAsset.RESULT_BACKGROUND, full)
                paint.color = UiTheme.alpha(Color.BLACK, 130)
                canvas.drawRect(full, paint)
            }
        } else {
            skin.draw(canvas, OpenTaikoAsset.RESULT_BACKGROUND, full)
        }
        skin.draw(canvas, OpenTaikoAsset.RESULT_PANEL, full)
        skin.drawNative(canvas, OpenTaikoAsset.RESULT_HEADER, 0f, 0f)

        drawDifficultyBar(canvas)
        drawTowerLives(canvas)
        drawGauge(canvas)
        drawStats(canvas)
        drawTitle(canvas)
        drawDanExamResults(canvas)
        drawPlayer2Summary(canvas)

        canvas.restore()
    }

    private fun drawDifficultyBar(canvas: Canvas) {
        if (courseIndex >= 5) {
            // No dan/tower cell exists in the stock 5-row cymbol sprite; draw text badges.
            drawTextBadge(canvas, if (courseIndex == 5) "段位" else "タワー")
            return
        }
        val image = skin.bitmap(OpenTaikoAsset.RESULT_DIFFICULTY_BAR) ?: return
        val cellWidth = skin.config.decimal("Result_DifficultyBar_Size", 277f, 0)
        val cellHeight = skin.config.decimal("Result_DifficultyBar_Size", 81f, 1)
        val row = courseIndex.coerceIn(0, 4)
        val src = Rect(
            0,
            (row * cellHeight).toInt(),
            min(cellWidth.toInt(), image.width),
            min(((row + 1) * cellHeight).toInt(), image.height)
        )
        val x = skin.config.decimal("Result_DifficultyBar_X", 27f)
        val y = skin.config.decimal("Result_DifficultyBar_Y", 151f)
        skin.draw(canvas, OpenTaikoAsset.RESULT_DIFFICULTY_BAR,
            RectF(x, y, x + src.width(), y + src.height()), src)
    }

    /** Tower results show the remaining lives beside the badge. */
    private fun drawTowerLives(canvas: Canvas) {
        if (courseIndex != 6 || result.towerLivesRemaining < 0) return
        val x = skin.config.decimal("Result_TowerLives_X", 900f)
        val y = skin.config.decimal("Result_TowerLives_Y", 200f)
        small.textAlign = Paint.Align.LEFT
        small.textSize = 44f
        small.color = Color.WHITE
        canvas.drawText("残機 ${result.towerLivesRemaining}/${result.towerLivesMax}", x, y, small)
    }

    /** No dan/tower cell exists in the stock 5-row cymbol sprite; draw a text badge instead. */
    private fun drawTextBadge(canvas: Canvas, label: String) {
        val x = skin.config.decimal("Result_DifficultyBar_X", 27f)
        val y = skin.config.decimal("Result_DifficultyBar_Y", 151f)
        val w = skin.config.decimal("Result_DifficultyBar_Size", 277f, 0)
        val h = skin.config.decimal("Result_DifficultyBar_Size", 81f, 1)
        val rect = RectF(x, y, x + w, y + h)
        paint.color = Color.rgb(250, 238, 210)
        canvas.drawRoundRect(rect, 12f, 12f, paint)
        paint.color = UiTheme.Vermilion
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 5f
        canvas.drawRoundRect(rect, 12f, 12f, paint)
        paint.style = Paint.Style.FILL
        small.textSize = h * 0.52f
        small.color = UiTheme.VermilionDeep
        small.textAlign = Paint.Align.CENTER
        canvas.drawText(label, x + w / 2f, y + h * 0.68f, small)
    }

    /** Dan-i exam table in the free right-hand area of the result panel. */
    private fun drawDanExamResults(canvas: Canvas) {
        if (result.danExamResults.isEmpty()) return
        val x = skin.config.decimal("Result_DanExam_X", 1250f)
        var y = skin.config.decimal("Result_DanExam_Y", 160f)
        val overall = result.danOverallStatus
        if (overall != null) {
            // The pass/fail rank leads the table in large type.
            small.textAlign = Paint.Align.LEFT
            small.textSize = 76f
            small.color = when (overall) {
                DanExamStatus.BETTER_SUCCESS -> UiTheme.Gold
                DanExamStatus.SUCCESS -> UiTheme.Vermilion
                DanExamStatus.FAILURE -> UiTheme.Muted
            }
            canvas.drawText(danRankText(overall), x, y + 60f, small)
            y += 128f
        }
        small.textAlign = Paint.Align.LEFT
        small.textSize = 34f
        small.color = Color.WHITE
        canvas.drawText("段位認定", x, y, small)
        y += 52f
        if (result.danFailedSegment >= 0) {
            small.textSize = 42f
            small.color = UiTheme.Vermilion
            val failedAt = result.danFailureSongTitle
            canvas.drawText(if (failedAt.isNullOrEmpty()) "失格" else "失格（$failedAt）", x, y, small)
            y += 58f
        }
        for (row in result.danExamResults) {
            small.textSize = 30f
            small.color = when (row.status) {
                DanExamStatus.BETTER_SUCCESS -> UiTheme.Gold
                DanExamStatus.SUCCESS -> UiTheme.Vermilion
                DanExamStatus.FAILURE -> UiTheme.Muted
            }
            canvas.drawText(examRowText(row), x, y, small)
            y += 46f
        }
    }

    /** Compact 2P second-player summary under the exam table (or top-right in non-dan). */
    private fun drawPlayer2Summary(canvas: Canvas) {
        val r2 = result2 ?: return
        val x = skin.config.decimal("Result_DanExam_X", 1250f)
        val yTop = if (result.danExamResults.isEmpty()) {
            skin.config.decimal("Result_DanExam_Y", 160f)
        } else {
            skin.config.decimal("Result_DanExam_Y", 160f) + 128f + 52f +
                46f * result.danExamResults.size + 40f
        }
        small.textAlign = Paint.Align.LEFT
        small.textSize = 34f
        small.color = Color.WHITE
        canvas.drawText("2P", x, yTop, small)
        small.textSize = 30f
        small.color = UiTheme.alpha(Color.WHITE, 220)
        canvas.drawText("スコア ${r2.score}", x, yTop + 48f, small)
        canvas.drawText("良 ${r2.perfect} / 可 ${r2.good} / 不可 ${r2.bad}", x, yTop + 92f, small)
        canvas.drawText("コンボ ${r2.maxCombo} / ゲージ ${r2.gauge.toInt()}%", x, yTop + 136f, small)

        // compact gauge bar for the second player
        val barW = 420f
        val barH = 20f
        val barY = yTop + 172f
        paint.color = UiTheme.alpha(Color.BLACK, 160)
        canvas.drawRect(RectF(x, barY, x + barW, barY + barH), paint)
        paint.color = if (r2.cleared) UiTheme.Gold else UiTheme.Cyan
        val fill = (barW * r2.gauge.coerceIn(0.0, 100.0).toFloat() / 100f).coerceAtLeast(0f)
        canvas.drawRect(RectF(x, barY, x + fill, barY + barH), paint)
        paint.color = UiTheme.alpha(Color.WHITE, 180)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 2f
        canvas.drawRect(RectF(x, barY, x + barW, barY + barH), paint)
        paint.style = Paint.Style.FILL
    }

    private fun examRowText(row: DanExamResult): String {
        val exam = row.exam
        val borders = buildList {
            if (exam.redValue >= 0) add("${exam.redValue}${if (exam.less) "以下" else "以上"}")
            if (exam.goldValue >= 0) add("${exam.goldValue}${if (exam.less) "以下" else "以上"}")
        }
        val status = when (row.status) {
            DanExamStatus.BETTER_SUCCESS -> "金合格"
            DanExamStatus.SUCCESS -> "赤合格"
            DanExamStatus.FAILURE -> "未達"
        }
        val value = when (exam.type) {
            DanExamType.GAUGE, DanExamType.ACCURACY, DanExamType.PERCENT_PERFECT ->
                "%.1f".format(row.value)
            else -> "${row.value.toInt()}"
        }
        return "${examTypeName(exam.type)} $value ${borders.joinToString("/")} $status"
    }


    private fun drawGauge(canvas: Canvas) {
        val gaugeRect = skin.config.rectangleXYWH("Result_Gauge_Rect", SkinRect(0f, 0f, 730f, 54f))
        val left = gaugeRect.left.toInt().coerceAtLeast(0)
        val top = gaugeRect.top.toInt().coerceAtLeast(0)
        val right = gaugeRect.right.toInt().coerceAtLeast(left + 1)
        val bottom = gaugeRect.bottom.toInt().coerceAtLeast(top + 1)
        val gaugeWidth = right - left
        val gaugeHeight = bottom - top
        val baseX = skin.config.decimal("Result_Gauge_Base_X", 82f)
        val baseY = skin.config.decimal("Result_Gauge_Base_Y", 210f)
        val fillX = skin.config.decimal("Result_Gauge_X", 85f)
        val fillY = skin.config.decimal("Result_Gauge_Y", 210f)

        drawSource(canvas, OpenTaikoAsset.RESULT_GAUGE_BASE, Rect(left, top, right, bottom), baseX, baseY)

        val clearStart = (gaugeWidth * (clearGaugeThreshold(courseIndex, courseLevel).toFloat() - 2f) / 100f)
            .toInt().coerceIn(0, gaugeWidth)
        if (clearStart < gaugeWidth) {
            drawSource(canvas, OpenTaikoAsset.RESULT_GAUGE_CLEAR_BASE,
                Rect(left + clearStart, top, right, bottom), baseX + clearStart, baseY)
        }

        val percent = result.gauge.coerceIn(0.0, 100.0)
        val fillWidth = (gaugeWidth * floor(percent / 2.0) / 50.0).toInt().coerceIn(0, gaugeWidth)
        if (fillWidth > 0) {
            drawSource(canvas, OpenTaikoAsset.RESULT_GAUGE,
                Rect(left, top, left + fillWidth, bottom), fillX, fillY)
        }

        val clearTextRect = skin.config.rectangleXYWH(
            if (isClear()) "Result_Gauge_ClearText_Clear_Rect" else "Result_Gauge_ClearText_Rect",
            SkinRect(0f, 52f, 63f, 82f)
        )
        val clearTextX = skin.config.decimal("Result_Gauge_ClearText_X", 661f)
        val clearTextY = skin.config.decimal("Result_Gauge_ClearText_Y", 213f)
        drawSource(canvas, OpenTaikoAsset.RESULT_GAUGE, rect(clearTextRect), clearTextX, clearTextY)

        skin.drawNative(canvas, OpenTaikoAsset.RESULT_GAUGE_FRAME, baseX, baseY)

        val soulX = skin.config.decimal("Result_Soul_Text_X", 862f)
        val soulY = skin.config.decimal("Result_Soul_Text_Y", 238f)
        drawSource(canvas, OpenTaikoAsset.RESULT_SOUL_TEXT,
            Rect(0, if (isClear()) 0 else 55, 56, if (isClear()) 55 else 110),
            soulX - 28f, soulY - 27.5f)

        if (percent >= 100.0) {
            val fire = skin.bitmap(OpenTaikoAsset.RESULT_SOUL_FIRE)
            if (fire != null) {
                val cellWidth = fire.width / 8
                drawSource(canvas, OpenTaikoAsset.RESULT_SOUL_FIRE,
                    Rect(cellWidth * 8.coerceAtMost(7), 0, cellWidth * (8.coerceAtMost(7) + 1), fire.height),
                    skin.config.decimal("Result_Soul_Fire_X", 864f) - cellWidth / 2f,
                    skin.config.decimal("Result_Soul_Fire_Y", 240f) - fire.height / 2f)
            }
        }
    }

    private fun drawStats(canvas: Canvas) {
        val statX = skin.config.decimal("Result_Perfect_X", 735f)
        val intervalX = skin.config.decimal("Result_Number_Interval", 33f)
        val intervalY = skin.config.decimal("Result_Number_Interval", 0f, 1)
        drawSmallNumber(canvas, result.perfect, statX, skin.config.decimal("Result_Perfect_Y", 282f), intervalX, intervalY)
        drawSmallNumber(canvas, result.good, statX, skin.config.decimal("Result_Good_Y", 345f), intervalX, intervalY)
        drawSmallNumber(canvas, result.bad, statX, skin.config.decimal("Result_Miss_Y", 408f), intervalX, intervalY)
        drawSmallNumber(canvas, result.rollHits, statX, skin.config.decimal("Result_Roll_Y", 471f), intervalX, intervalY)
        drawSmallNumber(canvas, result.maxCombo, statX, skin.config.decimal("Result_MaxCombo_Y", 534f), intervalX, intervalY)

        val scoreX = skin.config.decimal("Result_Score_X", 442f)
        val scoreY = skin.config.decimal("Result_Score_Y", 318f)
        val scoreIntervalX = skin.config.decimal("Result_Score_Number_Interval", 49f)
        val scoreIntervalY = skin.config.decimal("Result_Score_Number_Interval", 0f, 1)
        drawScoreNumber(canvas, result.score, scoreX, scoreY, scoreIntervalX, scoreIntervalY)

        if (bestScore >= 0) {
            val label = if (newBest) "Best $bestScore!" else "Best $bestScore"
            small.textSize = 26f
            small.color = if (newBest) Color.rgb(166, 108, 0) else Color.rgb(48, 38, 44)
            small.textAlign = Paint.Align.CENTER
            val scoreDigits = bestScore.toString().length.coerceAtLeast(1)
            val bestX = scoreX - scoreIntervalX * (scoreDigits - 1) / 2f
            val bestY = scoreY + 160f
            canvas.drawText(label, bestX, bestY, small)
        }
        if (practiceMode) {
            small.textSize = 20f
            small.color = Color.rgb(166, 72, 36)
            small.textAlign = Paint.Align.CENTER
            canvas.drawText("練習（記録なし）", scoreX, scoreY + 198f, small)
        }
    }

    private fun drawSmallNumber(canvas: Canvas, value: Int, x: Float, y: Float, intervalX: Float, intervalY: Float) {
        val image = skin.bitmap(OpenTaikoAsset.RESULT_NUMBER) ?: return
        val cellWidth = image.width / 11f
        val cellHeight = image.height / 2f
        value.toString().reversed().forEachIndexed { index, ch ->
            val digit = ch.digitToIntOrNull() ?: return@forEachIndexed
            val source = Rect(
                floor(cellWidth * digit).toInt(), 0,
                floor(cellWidth * (digit + 1)).toInt(), cellHeight.toInt()
            )
            val left = x - intervalX * index + cellWidth * 2f
            val top = y - intervalY * index
            drawSource(canvas, OpenTaikoAsset.RESULT_NUMBER, source, left, top,
                source.width().toFloat(), source.height().toFloat())
        }
    }

    private fun drawScoreNumber(canvas: Canvas, value: Int, x: Float, y: Float, intervalX: Float, intervalY: Float) {
        val image = skin.bitmap(OpenTaikoAsset.RESULT_SCORE_NUMBER) ?: return
        val cellWidth = image.width / 10f
        val cellHeight = image.height.toFloat()
        value.toString().reversed().forEachIndexed { index, ch ->
            val digit = ch.digitToIntOrNull() ?: return@forEachIndexed
            val source = Rect(
                floor(cellWidth * digit).toInt(), 0,
                floor(cellWidth * (digit + 1)).toInt(), cellHeight.toInt()
            )
            val centerX = x - intervalX * index
            val top = y - intervalY * index
            drawSource(canvas, OpenTaikoAsset.RESULT_SCORE_NUMBER, source,
                centerX - cellWidth / 2f, top, cellWidth, cellHeight)
        }
    }

    private fun drawTitle(canvas: Canvas) {
        val textSize = skin.config.decimal("Result_MusicName_FontSize", 37f)
        small.textSize = textSize
        small.color = Color.WHITE
        small.textAlign = Paint.Align.CENTER
        small.setShadowLayer(5f, 2f, 2f, Color.BLACK)
        val maxWidth = skin.config.decimal("Result_MusicName_MaxSize", 660f)
        var drawSize = textSize
        while (drawSize > 12f && run {
                small.textSize = drawSize
                small.measureText(songTitle) > maxWidth
            }) drawSize -= 1f
        small.textSize = drawSize
        canvas.drawText(
            songTitle,
            skin.config.decimal("Result_MusicName_X", 960f),
            skin.config.decimal("Result_MusicName_Y", 45f) + drawSize,
            small
        )
        small.clearShadowLayer()
    }

    private fun isClear(): Boolean = result.cleared

    private fun rect(value: SkinRect): Rect = Rect(
        value.left.toInt(), value.top.toInt(), value.right.toInt(), value.bottom.toInt()
    )

    private fun drawSource(canvas: Canvas, asset: String, source: Rect, left: Float, top: Float) {
        drawSource(canvas, asset, source, left, top, source.width().toFloat(), source.height().toFloat())
    }

    private fun drawSource(canvas: Canvas, asset: String, source: Rect, left: Float, top: Float, destWidth: Float, destHeight: Float) {
        if (source.width() <= 0 || source.height() <= 0) return
        skin.draw(canvas, asset, RectF(left, top, left + destWidth, top + destHeight), source)
    }
}

private fun examTypeName(type: DanExamType): String = when (type) {
    DanExamType.GAUGE -> "ゲージ"
    DanExamType.SCORE -> "スコア"
    DanExamType.ACCURACY -> "正確率"
    DanExamType.PERCENT_PERFECT -> "完璧率"
    DanExamType.ROLL -> "連打"
    DanExamType.HIT -> "ヒット"
    DanExamType.COMBO -> "コンボ"
    DanExamType.JUDGE_PERFECT -> "良の数"
    DanExamType.JUDGE_GOOD -> "可の数"
    DanExamType.JUDGE_BAD -> "不可の数"
    DanExamType.JUDGE_ALIB -> "アドリブ"
    DanExamType.JUDGE_MINE -> "地雷"
}

private fun danRankText(status: DanExamStatus): String = when (status) {
    DanExamStatus.BETTER_SUCCESS -> "金合格"
    DanExamStatus.SUCCESS -> "赤合格"
    DanExamStatus.FAILURE -> "失格"
}
