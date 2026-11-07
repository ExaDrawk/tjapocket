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

    /** 320x50 banner for song select, settings, song management and training. */
    const val BANNER_AD_UNIT_ID = "swwc0s1m5jpyfruk"

    /** 300x250 MREC shown on the pre-play loading screen (unit: Loading_MREC). */
    const val LOADING_MREC_AD_UNIT_ID = "gcf7ajlh4azfu0rm"
}
