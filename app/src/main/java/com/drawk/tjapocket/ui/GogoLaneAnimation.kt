package com.drawk.tjapocket.ui

/** OpenTaiko's 18-frame GoGo lane entrance animation. */
internal data class GogoLaneFrame(val scaleY: Float, val offsetY: Float)

internal fun gogoLaneFrame(elapsedMs: Double, laneHeight: Float): GogoLaneFrame {
    val frame = (elapsedMs.coerceAtLeast(0.0) / 18.0).toInt().coerceIn(0, 17)
    val scale = when (frame) {
        in 0..4 -> 0.2f
        5 -> 0.4f
        6 -> 0.6f
        in 7..8 -> 0.8f
        else -> 1.0f
    }
    val offset = when (scale) {
        0.2f -> 54f
        0.4f -> 40f
        0.6f -> 26f
        0.8f -> 13f
        else -> 0f
    }
    return GogoLaneFrame(scale, offset.coerceAtMost(laneHeight))
}
