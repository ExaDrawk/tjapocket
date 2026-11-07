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

/** LevelPlay 320x50 banner used in dedicated screen regions. */
internal class NativeAdBannerView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    private val adSize: LevelPlayAdSize = LevelPlayAdSize.BANNER,
) : FrameLayout(context, attrs) {
    private var adView: LevelPlayBannerAdView? = null
    private val loadRetryMs = 15_000L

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

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        // The LevelPlay banner sizes itself once the ad arrives, so loading
        // cannot wait for this wrapper to measure non-zero.
        loadAdIfAllowed()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        loadAdIfAllowed()
    }

    private fun loadAdIfAllowed() {
        // Refresh() is called again once NativeAds reports init success, so a
        // too-early attach simply waits instead of failing with error 625.
        NativeAds.initialize(context)
        if (adView != null || !NativeAds.isReady()) return
        val config = LevelPlayBannerAdView.Config.Builder()
            .setAdSize(adSize)
            .build()
        val unitId = if (adSize == LevelPlayAdSize.MEDIUM_RECTANGLE) {
            LevelPlayAdsConfig.LOADING_MREC_AD_UNIT_ID
        } else {
            LevelPlayAdsConfig.BANNER_AD_UNIT_ID
        }
        val banner = LevelPlayBannerAdView(context, unitId, config)
        banner.setBannerListener(object : LevelPlayBannerAdViewListener {
            override fun onAdLoaded(adInfo: LevelPlayAdInfo) {
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner loaded: ${adInfo.adUnitId}")
                this@NativeAdBannerView.visibility = VISIBLE
            }

            override fun onAdLoadFailed(error: LevelPlayAdError) {
                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner load failed: $unitId ${error.errorCode} ${error.errorMessage}")
                this@NativeAdBannerView.visibility = INVISIBLE
                // Keep the slot alive; the refresh timer only runs after a
                // successful load, so retry manually with a fixed backoff.
                // The stale-retry guard (adView === banner) makes postDelayed
                // safe: after destroyAd() the retry becomes a no-op.
                banner.postDelayed({ if (adView === banner) banner.loadAd() }, loadRetryMs)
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
        if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Banner request: $unitId size=$adSize")
        banner.loadAd()
    }
}
