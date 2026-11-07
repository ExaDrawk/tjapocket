package com.drawk.tjapocket.native

import android.app.Activity
import android.app.Dialog
import android.graphics.Color
import android.view.Gravity
import android.view.ViewGroup
import android.view.Window
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import com.applovin.mediation.MaxAd
import com.applovin.mediation.MaxError
import com.applovin.mediation.nativeAds.MaxNativeAdListener
import com.applovin.mediation.nativeAds.MaxNativeAdLoader
import com.applovin.mediation.nativeAds.MaxNativeAdView
import com.applovin.mediation.nativeAds.MaxNativeAdViewBinder
import com.drawk.tjapocket.BuildConfig
import com.drawk.tjapocket.R

internal class MaxResultAd(private val activity: Activity) {
    private var loader: MaxNativeAdLoader? = null
    private var ad: MaxAd? = null
    private var adView: MaxNativeAdView? = null
    private var dialog: Dialog? = null
    private var retired = false
    private var consumed = false
    private fun dp(n: Int) = (n * activity.resources.displayMetrics.density).toInt()

    fun preload() {
        NativeAds.requestConsent(activity) {
            activity.runOnUiThread {
                if (retired || consumed || activity.isFinishing || activity.isDestroyed || !NativeAds.canRequestAds()) return@runOnUiThread
                val binder = MaxNativeAdViewBinder.Builder(R.layout.max_native_ad)
                    .setTitleTextViewId(R.id.max_title).setBodyTextViewId(R.id.max_body)
                    .setAdvertiserTextViewId(R.id.max_advertiser).setIconImageViewId(R.id.max_icon)
                    .setMediaContentViewGroupId(R.id.max_media).setOptionsContentViewGroupId(R.id.max_options)
                    .setCallToActionButtonId(R.id.max_cta).build()
                val current = MaxNativeAdLoader(BuildConfig.MAX_NATIVE_UNIT_ID, activity)
                loader = current
                current.setNativeAdListener(object : MaxNativeAdListener() {
                    override fun onNativeAdLoaded(view: MaxNativeAdView?, loaded: MaxAd) {
                        if (retired || consumed || activity.isDestroyed || view == null) current.destroy(loaded)
                        else { ad?.let { current.destroy(it) }; ad = loaded; adView = view }
                    }
                    override fun onNativeAdLoadFailed(adUnitId: String, error: MaxError) {
                        if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "MAX native load failed: ${error.code}")
                    }
                    override fun onNativeAdExpired(expired: MaxAd) {
                        if (ad === expired) { current.destroy(expired); ad = null; adView = null }
                    }
                })
                current.loadAd(MaxNativeAdView(binder, activity))
            }
        }
    }

    fun show(onClosed: () -> Unit) {
        if (consumed || retired) { onClosed(); return }
        consumed = true
        val loaded = ad
        val view = adView
        if (loaded == null || view == null || !NativeAds.canRequestAds() || activity.isFinishing || activity.isDestroyed) {
            loaded?.let { loader?.destroy(it) }; ad = null; adView = null; onClosed(); return
        }
        val sheet = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(Color.rgb(19, 38, 49)); setPadding(dp(16), dp(8), dp(16), dp(16)) }
        val header = FrameLayout(activity)
        val close = Button(activity).apply { text = "×"; textSize = 26f; contentDescription = NativeLanguage.text(activity, "広告を閉じる"); setOnClickListener { dialog?.dismiss() } }
        header.addView(close, FrameLayout.LayoutParams(dp(56), dp(48), Gravity.END))
        header.addView(TextView(activity).apply { text = NativeLanguage.text(activity, "広告"); setTextColor(Color.WHITE) })
        sheet.addView(header, LinearLayout.LayoutParams(-1, dp(56)))
        (view.parent as? ViewGroup)?.removeView(view)
        sheet.addView(view, LinearLayout.LayoutParams(-1, 0, 1f))
        dialog = Dialog(activity).apply {
            requestWindowFeature(Window.FEATURE_NO_TITLE); setContentView(sheet); setCanceledOnTouchOutside(false)
            setOnDismissListener { dialog = null; loader?.destroy(loaded); ad = null; adView = null; if (!retired && !activity.isDestroyed && !activity.isFinishing) onClosed() }
            show()
            window?.let { NativeWindow.enterFullscreen(it); it.setBackgroundDrawableResource(android.R.color.transparent); it.setLayout(-1, -1) }
        }
        close.requestFocus()
    }

    fun destroy() {
        retired = true
        dialog?.dismiss(); dialog = null
        ad?.let { loader?.destroy(it) }; ad = null; adView = null
        loader?.destroy(); loader = null
    }
}
