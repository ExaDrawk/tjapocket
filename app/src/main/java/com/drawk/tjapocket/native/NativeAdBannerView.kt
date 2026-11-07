package com.drawk.tjapocket.native

import android.content.Context
import android.util.AttributeSet
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import com.drawk.tjapocket.BuildConfig
import com.unity3d.mediation.LevelPlayAdError
import com.unity3d.mediation.LevelPlayAdInfo
import com.unity3d.mediation.LevelPlayAdSize
import com.unity3d.mediation.banner.LevelPlayBannerAdView
import com.unity3d.mediation.banner.LevelPlayBannerAdViewListener

/** Consent-gated 320x50 banner used in dedicated screen regions. */
internal class NativeAdBannerView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : FrameLayout(context, attrs) {
    private var adView: LevelPlayBannerAdView? = null

    init {
        visibility = INVISIBLE
    }

    fun refresh() {
        destroyAd()
        loadAdIfAllowed()
    }

    fun pauseAd() { adView?.pauseAutoRefresh() }

    fun resumeAd() {
        adView?.let { it.resumeAutoRefresh(); return }
        loadAdIfAllowed()
    }

    fun destroyAd() {
        adView?.let { banner ->
            (banner.parent as? ViewGroup)?.removeView(banner)
            banner.destroy()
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
        val config = LevelPlayBannerAdView.Config.Builder()
            .setAdSize(LevelPlayAdSize.BANNER)
            .build()
        val banner = LevelPlayBannerAdView(context, LevelPlayAdsConfig.BANNER_AD_UNIT_ID, config)
        banner.setBannerListener(object : LevelPlayBannerAdViewListener {
            override fun onAdLoaded(adInfo: LevelPlayAdInfo) {
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner loaded: ${adInfo.adUnitId}")
                this@NativeAdBannerView.visibility = VISIBLE
            }

            override fun onAdLoadFailed(error: LevelPlayAdError) {
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner load failed: ${error.errorCode} ${error.errorMessage}")
                this@NativeAdBannerView.visibility = INVISIBLE
            }

            override fun onAdDisplayed(adInfo: LevelPlayAdInfo) {}
            override fun onAdDisplayFailed(adInfo: LevelPlayAdInfo, error: LevelPlayAdError) {}
            override fun onAdClicked(adInfo: LevelPlayAdInfo) {}
            override fun onAdExpanded(adInfo: LevelPlayAdInfo) {}
            override fun onAdCollapsed(adInfo: LevelPlayAdInfo) {}
            override fun onAdLeftApplication(adInfo: LevelPlayAdInfo) {}
        })
        adView = banner
        addView(banner, LayoutParams(
            LayoutParams.WRAP_CONTENT,
            LayoutParams.WRAP_CONTENT,
            Gravity.CENTER,
        ))
        banner.loadAd()
    }
}
