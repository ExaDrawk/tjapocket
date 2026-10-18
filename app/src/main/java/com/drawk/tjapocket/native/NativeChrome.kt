package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Intent
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.TextView

internal object NativeChrome {
    const val BACKGROUND = 0xFFEDF3F5.toInt()
    const val INK = 0xFF18343E.toInt()
    const val MUTED = 0xFF607580.toInt()
    const val ACCENT = 0xFF147D83.toInt()
    fun font(context: android.content.Context) = Typeface.createFromAsset(context.assets, "skins/jpn-nijiiro/Fonts/NotoSansJP-Medium.ttf")
    fun settings(activity: Activity, host: NativeStageHost, action: () -> Unit = {
        activity.startActivity(Intent(activity, NativeSettingsActivity::class.java))
    }): View {
        val density = activity.resources.displayMetrics.density
        val layer = FrameLayout(activity)
        val button = TextView(activity).apply {
            text = "設定"; textSize = 13f; typeface = font(activity)
            gravity = Gravity.CENTER; setTextColor(ACCENT); contentDescription = "設定"
            isFocusable = true
            background = GradientDrawable().apply { setColor(android.graphics.Color.WHITE); cornerRadius = 12 * density }
            setOnClickListener { action() }
        }
        layer.addView(button, FrameLayout.LayoutParams((64*density).toInt(), (40*density).toInt(), Gravity.TOP or Gravity.END).apply {
            topMargin = (12*density).toInt(); marginEnd = (16*density).toInt()
        })
        host.addWindowOverlay(layer)
        return layer
    }
}
