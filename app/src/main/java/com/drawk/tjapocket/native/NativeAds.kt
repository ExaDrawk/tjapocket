package com.drawk.tjapocket.native

import android.content.Context
import com.drawk.tjapocket.BuildConfig
import com.unity3d.mediation.LevelPlay
import com.unity3d.mediation.LevelPlayConfiguration
import com.unity3d.mediation.LevelPlayInitError
import com.unity3d.mediation.LevelPlayInitListener
import com.unity3d.mediation.LevelPlayInitRequest
import com.unity3d.mediation.LevelPlayPrivacySettings
import java.util.concurrent.atomic.AtomicBoolean

/** Owns one-time LevelPlay SDK initialization. */
internal object NativeAds {
    private const val TAG = "TjaAds"
    private const val INIT_RETRY_DELAY_MS = 5_000L
    private const val MAX_INIT_ATTEMPTS = 3

    private val stateLock = Any()
    private val initializationStarted = AtomicBoolean(false)
    @Volatile private var sdkInitialized = false
    private var initAttempts = 0
    private val callbacks = mutableListOf<() -> Unit>()

    /**
     * Starts LevelPlay once. Callbacks run after the init success callback.
     * Consent flags are applied directly to the LevelPlay SDK; the app does not
     * use UMP or any AdMob component.
     */
    fun initialize(context: Context, onReady: (() -> Unit)? = null) {
        synchronized(stateLock) {
            if (sdkInitialized) {
                onReady?.invoke()
                return
            }
            if (onReady != null) callbacks += onReady
        }
        if (initializationStarted.compareAndSet(false, true)) {
            initializeLevelPlay(context.applicationContext)
        }
    }

    /** True once the LevelPlay init success callback has fired. */
    fun isReady(): Boolean = sdkInitialized

    private fun initializeLevelPlay(context: Context) {
        // The app is not directed at children and targets Japan. GDPR consent
        // is set to true for the LevelPlay SDK; if EEA distribution is added,
        // replace this with a CMP-driven value.
        LevelPlayPrivacySettings.setCOPPA(false)
        LevelPlayPrivacySettings.setGDPRConsent(true)
        val request = LevelPlayInitRequest.Builder(LevelPlayAdsConfig.APP_KEY).build()
        LevelPlay.init(context, request, object : LevelPlayInitListener {
            override fun onInitSuccess(configuration: LevelPlayConfiguration) {
                if (BuildConfig.DEBUG) android.util.Log.d(TAG, "LevelPlay init success")
                val readyCallbacks = synchronized(stateLock) {
                    sdkInitialized = true
                    callbacks.toList().also { callbacks.clear() }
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
