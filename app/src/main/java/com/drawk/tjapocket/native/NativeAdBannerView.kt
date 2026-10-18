package com.drawk.tjapocket.native

import android.content.Context
import android.util.AttributeSet
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import com.drawk.tjapocket.BuildConfig
import com.google.android.gms.ads.AdListener
import com.google.android.gms.ads.AdRequest
import com.google.android.gms.ads.AdSize
import com.google.android.gms.ads.AdView
import com.google.android.gms.ads.LoadAdError

/** Consent-gated anchored adaptive banner used on non-gameplay screens. */
internal class NativeAdBannerView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : FrameLayout(context, attrs) {
    private var adView: AdView? = null

    init {
        visibility = INVISIBLE
    }

    fun refresh() {
        destroyAd()
        loadAdIfAllowed()
    }

    fun pauseAd() = adView?.pause()

    fun resumeAd() {
        adView?.resume() ?: loadAdIfAllowed()
    }

    fun destroyAd() {
        adView?.let { ad ->
            (ad.parent as? ViewGroup)?.removeView(ad)
            ad.destroy()
        }
        adView = null
        visibility = INVISIBLE
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        loadAdIfAllowed()
    }

    private fun loadAdIfAllowed() {
        if (adView != null || width <= 0 || !NativeAds.canRequestAds()) return
        val density = resources.displayMetrics.density
        val adWidth = (width / density).toInt().coerceAtLeast(1)
        val adSize = AdSize.getLargeLandscapeAnchoredAdaptiveBannerAdSize(context, adWidth)
        val banner = AdView(context)
        banner.adUnitId = BuildConfig.BANNER_AD_UNIT_ID
        banner.setAdSize(adSize)
        banner.adListener = object : AdListener() {
            override fun onAdLoaded() {
                this@NativeAdBannerView.visibility = VISIBLE
            }

            override fun onAdFailedToLoad(error: LoadAdError) {
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner load failed: ${error.code}")
                (banner.parent as? ViewGroup)?.removeView(banner)
                banner.destroy()
                if (adView === banner) adView = null
                this@NativeAdBannerView.visibility = INVISIBLE
            }
        }
        adView = banner
        addView(banner, LayoutParams(
            adSize.getWidthInPixels(context),
            adSize.getHeightInPixels(context),
            Gravity.CENTER,
        ))
        visibility = VISIBLE
        banner.loadAd(AdRequest.Builder().build())
    }
}
