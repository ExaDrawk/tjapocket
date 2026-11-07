package com.drawk.tjapocket.native

import android.app.Activity
import android.app.Dialog
import android.graphics.Color
import android.view.Gravity
import android.view.ViewGroup
import android.view.Window
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.ScrollView
import com.drawk.tjapocket.BuildConfig
import com.google.android.gms.ads.AdListener
import com.google.android.gms.ads.AdLoader
import com.google.android.gms.ads.AdRequest
import com.google.android.gms.ads.LoadAdError
import com.google.android.gms.ads.VideoOptions
import com.google.android.gms.ads.nativead.MediaView
import com.google.android.gms.ads.nativead.NativeAd
import com.google.android.gms.ads.nativead.NativeAdOptions
import com.google.android.gms.ads.nativead.NativeAdView

/** One preloaded ad per performance; late arrivals never interrupt the result. */
internal class NativeResultAd(private val activity: Activity) {
    private val maxAd = if (NativeAds.useMax) MaxResultAd(activity) else null
    private var ad: NativeAd? = null
    private var dialog: Dialog? = null
    private var retired = false
    private var consumed = false
    private fun dp(value: Int) = (value * activity.resources.displayMetrics.density).toInt()

    fun preload() {
        maxAd?.let { it.preload(); return }
        NativeAds.requestConsent(activity) {
            activity.runOnUiThread {
                if (retired || consumed || activity.isFinishing || activity.isDestroyed ||
                    !NativeAds.canRequestAds() || BuildConfig.RESULT_NATIVE_AD_UNIT_ID.isBlank()) return@runOnUiThread
                AdLoader.Builder(activity, BuildConfig.RESULT_NATIVE_AD_UNIT_ID)
                    .forNativeAd { loaded ->
                        if (retired || consumed || activity.isFinishing || activity.isDestroyed) loaded.destroy()
                        else { ad?.destroy(); ad = loaded }
                    }
                    .withNativeAdOptions(NativeAdOptions.Builder()
                        .setAdChoicesPlacement(NativeAdOptions.ADCHOICES_TOP_LEFT)
                        .setVideoOptions(VideoOptions.Builder().setStartMuted(true).build()).build())
                    .withAdListener(object : AdListener() {
                        override fun onAdFailedToLoad(error: LoadAdError) {
                            if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result native load failed: ${error.code}")
                        }
                        override fun onAdLoaded() {
                            if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result native ready")
                        }
                        override fun onAdImpression() {
                            if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result native impression")
                        }
                    }).build().loadAd(AdRequest.Builder().build())
            }
        }
    }

    fun show(onClosed: () -> Unit) {
        maxAd?.let { it.show(onClosed); return }
        if (consumed || retired) { onClosed(); return }
        consumed = true
        val loaded = ad
        ad = null
        if (loaded == null || !NativeAds.canRequestAds() || activity.isFinishing || activity.isDestroyed) {
            loaded?.destroy()
            if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result native skipped")
            onClosed()
            return
        }
        val sheet = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(8), dp(16), dp(16))
            setBackgroundColor(Color.rgb(19, 38, 49))
        }
        val header = FrameLayout(activity)
        val close = Button(activity).apply {
            text = "×"; textSize = 26f
            contentDescription = NativeLanguage.text(activity, "広告を閉じる")
            setOnClickListener { dialog?.dismiss() }
        }
        header.addView(close, FrameLayout.LayoutParams(dp(56), dp(48), Gravity.END))
        sheet.addView(header, LinearLayout.LayoutParams(-1, dp(56)))

        val nativeView = NativeAdView(activity).apply { setBackgroundColor(Color.WHITE) }
        val body = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(28), dp(28), dp(24), dp(20))
        }
        val media = MediaView(activity)
        body.addView(media, LinearLayout.LayoutParams(0, -1, 1.2f).apply { marginEnd = dp(24) })
        nativeView.mediaView = media
        media.mediaContent = loaded.mediaContent
        val details = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL; gravity = Gravity.CENTER_VERTICAL }
        val detailScroll = ScrollView(activity).apply { isFillViewport = true; addView(details) }
        body.addView(detailScroll, LinearLayout.LayoutParams(0, -1, 1f))
        loaded.icon?.drawable?.let { drawable ->
            val icon = ImageView(activity).apply { setImageDrawable(drawable); scaleType = ImageView.ScaleType.FIT_CENTER }
            details.addView(icon, LinearLayout.LayoutParams(dp(56), dp(56)))
            nativeView.iconView = icon
        }
        val title = TextView(activity).apply { text = loaded.headline; textSize = 22f; setTextColor(Color.rgb(25,53,68)); maxLines = 3 }
        details.addView(title, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(12) })
        nativeView.headlineView = title
        loaded.body?.let { value ->
            val text = TextView(activity).apply { text = value; textSize = 15f; setTextColor(Color.DKGRAY); maxLines = 4 }
            details.addView(text, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(8) })
            nativeView.bodyView = text
        }
        loaded.advertiser?.let { value ->
            val text = TextView(activity).apply { text = value; textSize = 12f; setTextColor(Color.DKGRAY) }
            details.addView(text, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(8) })
            nativeView.advertiserView = text
        }
        loaded.callToAction?.let { value ->
            val cta = Button(activity).apply { text = value; isAllCaps = false }
            details.addView(cta, LinearLayout.LayoutParams(-1, dp(52)).apply { topMargin = dp(16) })
            nativeView.callToActionView = cta
        }
        nativeView.addView(body, FrameLayout.LayoutParams(-1, -1))
        nativeView.addView(TextView(activity).apply {
            text = NativeLanguage.text(activity, "広告")
            textSize = 12f; setTextColor(Color.DKGRAY)
            setPadding(dp(8), dp(4), dp(8), dp(4))
        }, FrameLayout.LayoutParams(-2, -2, Gravity.TOP or Gravity.END))
        nativeView.setNativeAd(loaded)
        sheet.addView(nativeView, LinearLayout.LayoutParams(-1, 0, 1f))
        val overlay = Dialog(activity).apply {
            requestWindowFeature(Window.FEATURE_NO_TITLE)
            setContentView(sheet)
            setCanceledOnTouchOutside(false)
            setOnDismissListener {
                dialog = null
                nativeView.destroy()
                loaded.destroy()
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result native closed")
                if (!retired && !activity.isDestroyed && !activity.isFinishing) onClosed()
            }
        }
        dialog = overlay
        overlay.show()
        overlay.window?.let { window ->
            NativeWindow.enterFullscreen(window)
            window.setBackgroundDrawableResource(android.R.color.transparent)
            window.setLayout(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        }
        close.requestFocus()
        if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result native shown; close enabled")
    }

    fun destroy() {
        maxAd?.let { it.destroy(); return }
        retired = true
        dialog?.dismiss(); dialog = null
        ad?.destroy(); ad = null
    }
}
