package com.drawk.tjapocket.native

import android.app.Activity
import android.content.SharedPreferences
import android.view.Gravity
import android.view.View
import android.view.Window
import android.widget.FrameLayout
import android.widget.TextView
import android.annotation.SuppressLint

/** Counts submitted application Window frames, independently of the refresh hint. */
internal object NativeFpsOverlay {
    private val surfaceFrames = java.util.concurrent.atomic.AtomicLong()
    @Volatile private var active = false
    fun surfaceFrame() { if (active) surfaceFrames.incrementAndGet() }
    // The placeholder is the language-neutral unit label shown before the first sampled value.
    @SuppressLint("SetTextI18n")
    fun install(activity: Activity, topMarginDp: Int = 16) {
        val content = activity.findViewById<FrameLayout>(android.R.id.content) ?: return
        content.findViewWithTag<View>("tja-fps")?.let { existing ->
            existing.layoutParams=(existing.layoutParams as FrameLayout.LayoutParams).apply {
                topMargin=NativeChrome.dp(activity,topMarginDp);marginEnd=NativeChrome.dp(activity,16)
            }
            return
        }
        val prefs = activity.getSharedPreferences("game-settings", Activity.MODE_PRIVATE)
        val density = activity.resources.displayMetrics.density
        val text = TextView(activity).apply {
            tag = "tja-fps"
            textSize = 10f
            setTextColor(android.graphics.Color.WHITE)
            setShadowLayer(density, 0f, 0f, android.graphics.Color.BLACK)
            setPadding((4*density).toInt(), 0, (4*density).toInt(), 0)
            setBackgroundColor(0x88000000.toInt())
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            isClickable = false
        }
        var frames = 0L
        var enabled = false
        var lastWindow = 0L
        var lastSurface = 0L
        var lastTime = 0L
        val listener = Window.OnFrameMetricsAvailableListener { _, _, _ -> if (enabled) frames++ }
        val update = object : Runnable {
            override fun run() {
                if (!enabled || !text.isAttachedToWindow) return
                val now = android.os.SystemClock.elapsedRealtimeNanos()
                val surface = surfaceFrames.get()
                val count = maxOf(frames-lastWindow, surface-lastSurface)
                if (now>lastTime) text.text=String.format(java.util.Locale.ROOT,"%.1f FPS",count*1e9/(now-lastTime))
                lastWindow=frames;lastSurface=surface;lastTime=now
                text.postDelayed(this,500L)
            }
        }
        fun refresh() {
            enabled = prefs.getBoolean("show-fps", false)
            active = enabled
            text.visibility = if (enabled) View.VISIBLE else View.GONE
            text.removeCallbacks(update)
            lastWindow=frames;lastSurface=surfaceFrames.get();lastTime=android.os.SystemClock.elapsedRealtimeNanos()
            if (enabled) text.postDelayed(update,500L)
            if (enabled) text.text = "— FPS"
        }
        val changed = SharedPreferences.OnSharedPreferenceChangeListener { _, key -> if (key == "show-fps") refresh() }
        text.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(view: View) {
                prefs.registerOnSharedPreferenceChangeListener(changed)
                activity.window.addOnFrameMetricsAvailableListener(listener, android.os.Handler(android.os.Looper.getMainLooper()))
                refresh()
            }
            override fun onViewDetachedFromWindow(view: View) {
                text.removeCallbacks(update)
                prefs.unregisterOnSharedPreferenceChangeListener(changed)
                activity.window.removeOnFrameMetricsAvailableListener(listener)
            }
        })
        content.addView(text, FrameLayout.LayoutParams(-2, -2, Gravity.TOP or Gravity.END).apply {
            topMargin = (topMarginDp*density).toInt(); marginEnd = (16*density).toInt()
        })
    }
}
