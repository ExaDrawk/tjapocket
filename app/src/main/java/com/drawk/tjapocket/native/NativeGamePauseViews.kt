package com.drawk.tjapocket.native

import android.annotation.SuppressLint
import android.graphics.Paint
import android.view.MotionEvent

@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class PauseButtonView(
    context: android.content.Context,
    private val pause: () -> Unit,
) : android.view.View(context) {
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    private var pressed = false
    private var cancelled = false

    init {
        isClickable = true
        isFocusable = true
        contentDescription = NativeLanguage.text(context,"一時停止")
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        val inset = width * 0.08f
        paint.style = android.graphics.Paint.Style.FILL
        paint.color = if (pressed) 0xFFE8E8E8.toInt() else android.graphics.Color.WHITE
        canvas.drawRoundRect(inset, inset, width - inset, height - inset, width * 0.14f, width * 0.14f, paint)
        paint.style = android.graphics.Paint.Style.STROKE
        paint.strokeWidth = (width * 0.055f).coerceAtLeast(3f)
        paint.color = android.graphics.Color.BLACK
        canvas.drawRoundRect(inset, inset, width - inset, height - inset, width * 0.14f, width * 0.14f, paint)
        paint.style = android.graphics.Paint.Style.FILL
        paint.color = android.graphics.Color.BLACK
        val barW = width * 0.12f
        val barH = height * 0.36f
        val gap = width * 0.10f
        val left = width / 2f - gap / 2f - barW
        val top = (height - barH) / 2f
        canvas.drawRoundRect(left, top, left + barW, top + barH, barW, barW, paint)
        canvas.drawRoundRect(left + gap + barW, top, left + gap + barW * 2f, top + barH, barW, barW, paint)
    }

    override fun onTouchEvent(event: android.view.MotionEvent): Boolean {
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                pressed = true
                cancelled = false
                invalidate()
                return true
            }
            android.view.MotionEvent.ACTION_MOVE -> {
                if (pressed && (event.x < 0f || event.x >= width || event.y < 0f || event.y >= height)) {
                    pressed = false
                    cancelled = true
                    invalidate()
                }
                return true
            }
            android.view.MotionEvent.ACTION_UP -> {
                val activate = pauseReleaseShouldActivate(pressed, cancelled, event.x, event.y, width, height)
                pressed = false
                cancelled = false
                invalidate()
                if (activate) {
                    performClick()
                    pause()
                }
                return true
            }
            android.view.MotionEvent.ACTION_CANCEL -> {
                pressed = false
                cancelled = false
                invalidate()
                return true
            }
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
}

@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class PauseOverlayView(
    context: android.content.Context,
    dan: Boolean,
    resume: () -> Unit,
    retry: () -> Unit,
    quit: () -> Unit,
) : NativeControlLayer(context) {
    private val items = ArrayList<android.widget.TextView>()
    // The highlighted choice. The menu opens on "演奏に戻る", as OpenTaiko's popup does.
    private var selected = 0
    // True while a restart waits its delay: the menu takes no further input (OpenTaiko's LockSelection).
    private var locked = false

    init {
        // The dim is painted only: its empty area passes touches to the drum (NativeControlLayer).
        setBackgroundColor(0xB018343E.toInt())
        val density = resources.displayMetrics.density
        val panel = android.widget.LinearLayout(context).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            setPadding((24*density).toInt(), (20*density).toInt(), (24*density).toInt(), (24*density).toInt())
            background = android.graphics.drawable.GradientDrawable().apply {
                setColor(NativeChrome.BACKGROUND); cornerRadius = 20*density
            }
            addView(android.widget.TextView(context).apply {
                text = NativeLanguage.text(context,"ポーズ"); textSize = 24f; typeface = NativeChrome.font(context)
                setTextColor(NativeChrome.INK); gravity = android.view.Gravity.CENTER
            }, android.widget.LinearLayout.LayoutParams(-1, (56*density).toInt()))
            for (choice in pauseMenuChoices(dan)) {
                val (title, action) = when (choice) {
                    PauseChoice.RESUME -> "演奏に戻る" to resume
                    PauseChoice.RESTART -> "やりなおす" to retry
                    PauseChoice.EXIT -> "選曲に戻る" to quit
                }
                items += android.widget.TextView(context).apply {
                    text = NativeLanguage.text(context,title); textSize = 15f; typeface = NativeChrome.font(context)
                    gravity = android.view.Gravity.CENTER; isFocusable = true
                    setOnClickListener { choose(choice, action) }
                }.also {
                    addView(it, android.widget.LinearLayout.LayoutParams(-1, (48*density).toInt()).apply { topMargin = (8*density).toInt() })
                }
            }
        }
        addView(panel, LayoutParams((340*density).toInt(), -2, android.view.Gravity.CENTER))
        renderSelection()
    }

    /** The drum on this menu: the rims move the choice, the faces decide it. Same areas as the keys. */
    fun pad(area: Int) {
        if (locked) return
        when (val result = pauseMenuPad(area, selected, items.size)) {
            is PauseMenuPadResult.Move -> {
                selected = result.index
                renderSelection()
            }
            is PauseMenuPadResult.Decide -> items[result.index].performClick()
            PauseMenuPadResult.Ignore -> Unit
        }
    }

    /** Runs a choice; a restart is deferred by [pauseChoiceDelayMs] with the menu locked. */
    private fun choose(choice: PauseChoice, action: () -> Unit) {
        if (locked) return
        val delay = pauseChoiceDelayMs(choice)
        if (delay == 0L) return action()
        locked = true
        postDelayed({ action() }, delay)
    }

    private fun renderSelection() {
        val density = resources.displayMetrics.density
        items.forEachIndexed { index, item ->
            val chosen = index == selected
            item.setTextColor(if (chosen) android.graphics.Color.WHITE else NativeChrome.ACCENT)
            item.background = android.graphics.drawable.GradientDrawable().apply {
                setColor(if (chosen) NativeChrome.ACCENT else android.graphics.Color.WHITE)
                cornerRadius = 12*density
            }
        }
    }
}
