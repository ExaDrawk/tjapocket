package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Context
import com.drawk.tjapocket.BuildConfig
import com.google.android.ump.ConsentInformation
import com.google.android.ump.ConsentRequestParameters
import com.google.android.ump.UserMessagingPlatform
import com.unity3d.mediation.LevelPlay
import com.unity3d.mediation.LevelPlayInitError
import com.unity3d.mediation.LevelPlayInitListener
import com.unity3d.mediation.LevelPlayInitRequest
import com.unity3d.mediation.LevelPlayPrivacySettings
import com.unity3d.mediation.LevelPlayConfiguration
import java.util.concurrent.atomic.AtomicBoolean

/** Owns consent gating and one-time LevelPlay SDK initialization. */
internal object NativeAds {
    private const val TAG = "TjaAds"
    private const val INIT_RETRY_DELAY_MS = 5_000L
    private const val MAX_INIT_ATTEMPTS = 3

    private val stateLock = Any()
    private val initializationStarted = AtomicBoolean(false)
    @Volatile private var consentReady = false
    @Volatile private var adsAllowed = false
    @Volatile private var privacyOptionsRequired = false
    private var consentRequestInProgress = false
    private var sdkInitialized = false
    private var initAttempts = 0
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
                if(BuildConfig.DEBUG) android.util.Log.d(TAG,"Consent update failed: ${error.errorCode} ${error.message}")
                // A previously stored consent can still permit ads when the update request fails.
                finishConsent(activity.applicationContext, consentInformation)
            },
        )
    }

    fun canRequestAds(): Boolean = adsAllowed

    /** True only once consent allows ads AND the LevelPlay init callback has fired. */
    fun isReady(): Boolean = adsAllowed && sdkInitialized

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
        if(BuildConfig.DEBUG) android.util.Log.d(TAG,"Consent ready; canRequestAds=$adsAllowed")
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
            initializeLevelPlay(context)
        }
        if (BuildConfig.DEBUG && callbacks.isEmpty()) {
            android.util.Log.d(TAG, "LevelPlay initialization requested")
        }
    }

    private fun initializeLevelPlay(context: Context) {
        // Privacy flags must be applied before LevelPlay.init per the official
        // integration guide. The app is not directed at children, and the GDPR
        // decision comes from the UMP consent flow above.
        LevelPlayPrivacySettings.setCOPPA(false)
        LevelPlayPrivacySettings.setGDPRConsent(adsAllowed)
        val request = LevelPlayInitRequest.Builder(LevelPlayAdsConfig.APP_KEY).build()
        LevelPlay.init(context, request, object : LevelPlayInitListener {
            override fun onInitSuccess(configuration: LevelPlayConfiguration) {
                if (BuildConfig.DEBUG) android.util.Log.d(TAG, "LevelPlay init success")
                val readyCallbacks = synchronized(stateLock) {
                    sdkInitialized = true
                    initializationCallbacks.toList().also { initializationCallbacks.clear() }
                }
                readyCallbacks.forEach { it() }
            }

            override fun onInitFailed(error: LevelPlayInitError) {
                if (BuildConfig.DEBUG) android.util.Log.d(TAG, "LevelPlay init failed: ${error.errorCode} ${error.errorMessage}")
                val retry = synchronized(stateLock) {
                    initAttempts += 1
                    initAttempts < MAX_INIT_ATTEMPTS
                }
                if (retry) {
                    android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
                        if (!sdkInitialized) initializeLevelPlay(context)
                    }, INIT_RETRY_DELAY_MS)
                }
            }
        })
    }
}
