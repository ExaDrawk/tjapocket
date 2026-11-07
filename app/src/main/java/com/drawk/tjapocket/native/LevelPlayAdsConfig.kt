package com.drawk.tjapocket.native

/**
 * Unity LevelPlay (ironSource) ad identifiers — the single source of truth
 * for every ad-related key in this app. Nothing else may hard-code an app
 * key or ad unit ID.
 *
 * Test ads are controlled by the LevelPlay dashboard's testing mode (per
 * app), not by different identifiers, so these production values are used
 * in debug and release builds alike.
 */
internal object LevelPlayAdsConfig {
    /** LevelPlay app key for com.drawk.tjapocket. */
    const val APP_KEY = "x"

    /** Song-select anchored banner (unit: SongSelect_Banner). */
    const val BANNER_AD_UNIT_ID = "swwc0s1m5jpyfruk"

    /** Skippable full-screen interstitial on the result screen (unit: Result_Interstitial). */
    const val RESULT_INTERSTITIAL_AD_UNIT_ID = "wbfl58qe4u3i2qfq"
}
