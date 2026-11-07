package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Context
import com.drawk.tjapocket.BuildConfig
import com.google.android.gms.ads.MobileAds
import com.google.android.ump.ConsentInformation
import com.google.android.ump.ConsentRequestParameters
import com.google.android.ump.UserMessagingPlatform
import com.applovin.sdk.AppLovinSdk
import com.applovin.sdk.AppLovinSdkInitializationConfiguration
import com.applovin.sdk.AppLovinMediationProvider
import java.util.concurrent.atomic.AtomicBoolean

/** Owns consent gating and one-time Mobile Ads SDK initialization. */
internal object NativeAds {
    val useMax: Boolean get() = BuildConfig.MAX_SDK_KEY.isNotBlank() &&
        BuildConfig.MAX_BANNER_UNIT_ID.isNotBlank() && BuildConfig.MAX_NATIVE_UNIT_ID.isNotBlank()
    private val stateLock = Any()
    private val initializationStarted = AtomicBoolean(false)
    @Volatile private var consentReady = false
    @Volatile private var adsAllowed = false
    @Volatile private var privacyOptionsRequired = false
    private var consentRequestInProgress = false
    private var sdkInitialized = false
    private val consentCallbacks = mutableListOf<() -> Unit>()
    private val initializationCallbacks = mutableListOf<() -> Unit>()

    fun requestConsent(activity: Activity, onReady: (() -> Unit)? = null) {
        var startRequest = false
        synchronized(stateLock) {
            if (consentReady) {
                if (!adsAllowed || sdkInitialized) {
                    onReady?.invoke()
                } else if (onReady != null) {
                    initializationCallbacks += onReady
                }
                return
            }
            if (onReady != null) consentCallbacks += onReady
            if (!consentRequestInProgress) {
                consentRequestInProgress = true
                startRequest = true
            }
        }
        if (!startRequest) return

        val consentInformation = UserMessagingPlatform.getConsentInformation(activity)
        val parameters = ConsentRequestParameters.Builder().build()
        consentInformation.requestConsentInfoUpdate(
            activity,
            parameters,
            {
                privacyOptionsRequired = consentInformation.privacyOptionsRequirementStatus ==
                    ConsentInformation.PrivacyOptionsRequirementStatus.REQUIRED
                UserMessagingPlatform.loadAndShowConsentFormIfRequired(activity) {
                    finishConsent(activity.applicationContext, consentInformation)
                }
            },
            { error ->
                if(BuildConfig.DEBUG) android.util.Log.d("TjaAds","Consent update failed: ${error.errorCode} ${error.message}")
                // A previously stored consent can still permit ads when the update request fails.
                finishConsent(activity.applicationContext, consentInformation)
            },
        )
    }

    fun canRequestAds(): Boolean = adsAllowed

    fun isPrivacyOptionsRequired(): Boolean = privacyOptionsRequired

    fun showPrivacyOptions(activity: Activity, onDismissed: (() -> Unit)? = null) {
        if (!privacyOptionsRequired) {
            onDismissed?.invoke()
            return
        }
        UserMessagingPlatform.showPrivacyOptionsForm(activity) {
            adsAllowed = UserMessagingPlatform.getConsentInformation(activity).canRequestAds()
            onDismissed?.invoke()
        }
    }

    private fun finishConsent(context: Context, consentInformation: ConsentInformation) {
        privacyOptionsRequired = consentInformation.privacyOptionsRequirementStatus ==
            ConsentInformation.PrivacyOptionsRequirementStatus.REQUIRED
        adsAllowed = consentInformation.canRequestAds()
        consentReady = true
        if(BuildConfig.DEBUG) android.util.Log.d("TjaAds","Consent ready; canRequestAds=$adsAllowed")
        val callbacks = synchronized(stateLock) {
            consentRequestInProgress = false
            consentCallbacks.toList().also { consentCallbacks.clear() }
        }
        if (!adsAllowed) {
            callbacks.forEach { it() }
            return
        }

        val startInitialization = synchronized(stateLock) {
            if (sdkInitialized) {
                callbacks.forEach { it() }
                false
            } else {
                initializationCallbacks += callbacks
                initializationStarted.compareAndSet(false, true)
            }
        }
        if (startInitialization) {
            val initialized = {
                val readyCallbacks = synchronized(stateLock) {
                    sdkInitialized = true
                    initializationCallbacks.toList().also { initializationCallbacks.clear() }
                }
                readyCallbacks.forEach { it() }
            }
            if (useMax) {
                val config = AppLovinSdkInitializationConfiguration.builder(BuildConfig.MAX_SDK_KEY)
                    .setMediationProvider(AppLovinMediationProvider.MAX).build()
                AppLovinSdk.getInstance(context).initialize(config) { initialized() }
            } else {
                MobileAds.initialize(context) { initialized() }
            }
        }
        if (BuildConfig.DEBUG && callbacks.isEmpty()) {
            android.util.Log.d("TjaAds", "Mobile Ads SDK initialization requested")
        }
    }
}
