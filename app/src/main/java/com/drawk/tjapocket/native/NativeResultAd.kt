package com.drawk.tjapocket.native

import android.app.Activity
import com.drawk.tjapocket.BuildConfig
import com.unity3d.mediation.LevelPlayAdError
import com.unity3d.mediation.LevelPlayAdInfo
import com.unity3d.mediation.interstitial.LevelPlayInterstitialAd
import com.unity3d.mediation.interstitial.LevelPlayInterstitialAdListener

/**
 * Skippable full-screen interstitial shown when the result stage appears.
 * Preloads during game setup and never blocks the transition: when no ad is
 * ready the game continues without one. The reusable ad object survives
 * multiple plays per the official LevelPlay guide.
 */
internal class NativeResultAd(private val activity: Activity) {
    private var interstitial: LevelPlayInterstitialAd? = null
    private var showCallback: (() -> Unit)? = null
    private var retired = false
    private val loadRetryMs = 15_000L

    fun preload() {
        NativeAds.requestConsent(activity) {
            activity.runOnUiThread {
                if (retired || activity.isFinishing || activity.isDestroyed || !NativeAds.canRequestAds()) return@runOnUiThread
                val ad = interstitial ?: LevelPlayInterstitialAd(LevelPlayAdsConfig.RESULT_INTERSTITIAL_AD_UNIT_ID)
                    .also { created ->
                        created.setListener(object : LevelPlayInterstitialAdListener {
                            override fun onAdLoaded(adInfo: LevelPlayAdInfo) {
                                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result interstitial loaded")
                            }

                            override fun onAdLoadFailed(error: LevelPlayAdError) {
                                if (BuildConfig.DEBUG) android.util.Log.d("TjaAds", "Result interstitial load failed: ${error.errorCode} ${error.errorMessage}")
                                // Keep a fresh ad coming for the next play; the
                                // current transition never waits for this.
                                if (!retired) {
                                    activity.runOnUiThread {
                                        if (!retired) activity.window.decorView.postDelayed({
                                            if (!retired) created.loadAd()
                                        }, loadRetryMs)
                                    }
                                }
                            }

                            override fun onAdDisplayed(adInfo: LevelPlayAdInfo) {}

                            override fun onAdDisplayFailed(error: LevelPlayAdError, adInfo: LevelPlayAdInfo) {
                                // Never hold the result stage hostage to a failed ad.
                                finishShow()
                                created.loadAd()
                            }

                            override fun onAdClicked(adInfo: LevelPlayAdInfo) {}

                            override fun onAdClosed(adInfo: LevelPlayAdInfo) {
                                finishShow()
                                if (!retired) created.loadAd()
                            }

                            override fun onAdInfoChanged(adInfo: LevelPlayAdInfo) {}
                        })
                        interstitial = created
                    }
                if (!ad.isAdReady()) ad.loadAd()
            }
        }
    }

    fun show(onClosed: () -> Unit) {
        val ad = interstitial
        if (retired || ad == null || !ad.isAdReady() || activity.isFinishing || activity.isDestroyed) {
            onClosed()
            return
        }
        showCallback = onClosed
        ad.showAd(activity)
    }

    fun destroy() {
        retired = true
        showCallback = null
        interstitial?.setListener(object : LevelPlayInterstitialAdListener {
            override fun onAdLoaded(adInfo: LevelPlayAdInfo) {}
            override fun onAdLoadFailed(error: LevelPlayAdError) {}
            override fun onAdDisplayed(adInfo: LevelPlayAdInfo) {}
        })
    }

    private fun finishShow() {
        showCallback?.invoke()
        showCallback = null
    }
}
