package com.drawk.tjapocket.data

import android.content.Context
import android.content.SharedPreferences

/** User settings, persisted in SharedPreferences. */
class Prefs(context: Context) {
    private val sp: SharedPreferences = context.getSharedPreferences("tjapocket", Context.MODE_PRIVATE)

    var scrollSpeed: Float
        get() = sp.getFloat("scrollSpeed", 1.0f)
        set(v) = sp.edit().putFloat("scrollSpeed", v).apply()

    /** input offset ms: positive = judge window shifts later relative to taps */
    var inputOffsetMs: Int
        get() = sp.getInt("inputOffsetMs", 0)
        set(v) = sp.edit().putInt("inputOffsetMs", v).apply()

    /** song volume 0..100 */
    var songVol: Int
        get() = sp.getInt("songVol", 100)
        set(v) = sp.edit().putInt("songVol", v).apply()

    /** se volume 0..100 */
    var seVol: Int
        get() = sp.getInt("seVol", 80)
        set(v) = sp.edit().putInt("seVol", v).apply()

    var comboVol: Int
        get() = sp.getInt("comboVol", 100)
        set(v) = sp.edit().putInt("comboVol", v).apply()

    /** 2P is parked: forced off and hidden from settings until 1P work settles.
     *  To restore: return the stored value here and re-add the 2Pモード toggle in MainActivity. */
    var twoPlayerMode: Boolean
        get() = false
        set(v) = sp.edit().putBoolean("twoPlayerMode", v).apply()

    /** User-level 太鼓の動き override; empty = follow the skin config (flash/bounce/none). */
    var drumMotion: String
        get() = sp.getString("drumMotion", "") ?: ""
        set(v) = sp.edit().putString("drumMotion", v).apply()

    /** User-level パーティクル override; empty = follow the skin config (none/few/normal). */
    var drumParticles: String
        get() = sp.getString("drumParticles", "") ?: ""
        set(v) = sp.edit().putString("drumParticles", v).apply()

    var autoPlay: Boolean
        get() = sp.getBoolean("autoPlay", false)
        set(v) = sp.edit().putBoolean("autoPlay", v).apply()

    /** Practice runs never update the stored best score. */
    var practiceMode: Boolean
        get() = sp.getBoolean("practiceMode", false)
        set(v) = sp.edit().putBoolean("practiceMode", v).apply()

    /** playback rate for practice (0.5..2.0) */
    var playbackSpeed: Float
        get() = sp.getFloat("playbackSpeed", 1.0f).coerceIn(0.5f, 2.0f)
        set(v) = sp.edit().putFloat("playbackSpeed", v.coerceIn(0.5f, 2.0f)).apply()

    /** show 良/可/不可/連打 counters during play */
    var showJudgeCounts: Boolean
        get() = sp.getBoolean("showJudgeCounts", true)
        set(v) = sp.edit().putBoolean("showJudgeCounts", v).apply()

    /** show the two touch input zones during play */
    var showTouchAreas: Boolean
        get() = sp.getBoolean("showTouchAreas", false)
        set(v) = sp.edit().putBoolean("showTouchAreas", v).apply()

    /** Favorite state is keyed by the library's stable song id. */
    var favoriteSongIds: Set<String>
        get() = sp.getStringSet("favoriteSongIds", emptySet()).orEmpty()
            .filter(String::isNotBlank)
            .toSet()
        set(value) = sp.edit().putStringSet("favoriteSongIds", value.toSet()).apply()

    fun isFavorite(songId: String): Boolean = songId in favoriteSongIds

    fun toggleFavorite(songId: String): Boolean {
        val next = favoriteSongIds.toMutableSet()
        val added = next.add(songId)
        if (!added) next.remove(songId)
        favoriteSongIds = next
        return added
    }
}
