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

    var autoPlay: Boolean
        get() = sp.getBoolean("autoPlay", false)
        set(v) = sp.edit().putBoolean("autoPlay", v).apply()

    /** playback rate for practice (0.5..1.0) */
    var playbackSpeed: Float
        get() = sp.getFloat("playbackSpeed", 1.0f)
        set(v) = sp.edit().putFloat("playbackSpeed", v).apply()

    /** show 良/可/不可/連打 counters during play */
    var showJudgeCounts: Boolean
        get() = sp.getBoolean("showJudgeCounts", true)
        set(v) = sp.edit().putBoolean("showJudgeCounts", v).apply()
}
