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
import com.applovin.mediation.ads.MaxAdView
import com.applovin.mediation.MaxAd
import com.applovin.mediation.MaxError
import com.applovin.mediation.MaxAdViewAdListener

/** Consent-gated anchored adaptive banner used in dedicated screen regions. */
internal class NativeAdBannerView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : FrameLayout(context, attrs) {
    private var adView: AdView? = null
    private var maxView: MaxAdView? = null
    var fixedBanner = false

    init {
        visibility = INVISIBLE
    }

    fun refresh() {
        destroyAd()
        loadAdIfAllowed()
    }

    fun pauseAd() { adView?.pause(); maxView?.stopAutoRefresh() }

    fun resumeAd() {
        maxView?.let { it.startAutoRefresh(); return }
        adView?.resume() ?: loadAdIfAllowed()
    }

    fun destroyAd() {
        maxView?.let { (it.parent as? ViewGroup)?.removeView(it); it.destroy() }
        maxView = null
        adView?.let { ad ->
            (ad.parent as? ViewGroup)?.removeView(ad)
            ad.destroy()
        }
        adView = null
        visibility = INVISIBLE
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if(fixedBanner && (w!=oldw || h!=oldh)) destroyAd()
        loadAdIfAllowed()
    }

    private fun loadAdIfAllowed() {
        if (adView != null || maxView != null || width <= 0 || !NativeAds.canRequestAds()) return
        if (NativeAds.useMax) { loadMax(); return }
        val density = resources.displayMetrics.density
        val adWidth = (width / density).toInt().coerceAtLeast(1)
        val adSize = if(fixedBanner) AdSize.BANNER else AdSize.getLargeLandscapeAnchoredAdaptiveBannerAdSize(context, adWidth)
        if (fixedBanner && (adSize == AdSize.INVALID || adSize.getWidthInPixels(context)>width ||
                    adSize.getHeightInPixels(context)>height)) return
        val banner = AdView(context)
        banner.adUnitId = if(fixedBanner) BuildConfig.FIXED_BANNER_AD_UNIT_ID else BuildConfig.BANNER_AD_UNIT_ID
        banner.setAdSize(adSize)
        banner.adListener = object : AdListener() {
            override fun onAdLoaded() {
                if(BuildConfig.DEBUG) android.util.Log.d("TjaAds","Banner loaded: $adSize")
                this@NativeAdBannerView.visibility = VISIBLE
            }

            override fun onAdFailedToLoad(error: LoadAdError) {
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner load failed: ${error.code} ${error.message}")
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

    private fun loadMax() {
        val heightPx = (50 * resources.displayMetrics.density).toInt()
        if (height < heightPx) return
        val banner = MaxAdView(BuildConfig.MAX_BANNER_UNIT_ID, context)
        banner.setBackgroundColor(android.graphics.Color.WHITE)
        banner.setListener(object : MaxAdViewAdListener {
            override fun onAdLoaded(ad: MaxAd) { if (maxView === banner) visibility = VISIBLE }
            override fun onAdLoadFailed(adUnitId: String, error: MaxError) { visibility = INVISIBLE }
            override fun onAdClicked(ad: MaxAd) {}
            override fun onAdExpanded(ad: MaxAd) {}
            override fun onAdCollapsed(ad: MaxAd) {}
            override fun onAdDisplayed(ad: MaxAd) {}
            override fun onAdHidden(ad: MaxAd) {}
            override fun onAdDisplayFailed(ad: MaxAd, error: MaxError) {}
        })
        maxView = banner
        addView(banner, LayoutParams(LayoutParams.MATCH_PARENT, heightPx, Gravity.CENTER))
        banner.loadAd()
    }
}
