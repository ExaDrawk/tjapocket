package com.drawk.tjapocket.native

import android.media.AudioTrack
import android.view.SurfaceView
import kotlin.concurrent.thread
import kotlin.math.roundToInt
import androidx.core.util.size

internal const val BACKGROUND_SPRITE_FIRST_SLOT = 30
internal const val KUSUDAMA_LUA_FIRST_SLOT = 1139
internal const val MAX_BACKGROUND_SPRITE_TEXTURES = 128
internal const val MAX_BACKGROUND_SPRITE_PIXELS = 8_000_000L
internal const val MAX_BACKGROUND_SPRITE_SOURCE_PIXELS = 512_000_000L

internal fun canPublishForegroundFrame(renderingResult: Boolean, resultReady: Boolean): Boolean =
    renderingResult || !resultReady

internal fun isBackgroundSpriteSlot(slot: Int, textureCount: Int): Boolean =
    textureCount > 0 && slot >= BACKGROUND_SPRITE_FIRST_SLOT &&
        slot < BACKGROUND_SPRITE_FIRST_SLOT + textureCount

/** Shared uploaded PNG catalog; foreground Lua must stay out of the backdrop pass. */
internal fun gameplayCatalogTextureIndex(slot: Int, textureCount: Int): Int = when {
    isBackgroundSpriteSlot(slot, textureCount) -> slot - BACKGROUND_SPRITE_FIRST_SLOT
    slot >= KUSUDAMA_LUA_FIRST_SLOT && slot < KUSUDAMA_LUA_FIRST_SLOT + textureCount ->
        slot - KUSUDAMA_LUA_FIRST_SLOT
    else -> -1
}

/** Rust emits this marker after judge text and before balloon HUD. */
internal fun isGameplayCharacterBoundary(slot: Int): Boolean = slot == 1613

internal fun isGameplayLaneUnderlaySlot(slot: Int): Boolean = slot == 5 || slot in 1267..1273 || slot in 1600..1605

/** Scan the fixed sprite buffer without allocating an IntRange/iterator per frame. */
internal fun containsBackgroundSprite(
    commands: FloatArray,
    count: Int,
    stride: Int,
    textureCount: Int,
): Boolean {
    if (stride <= 0 || textureCount <= 0) return false
    val safeCount = count.coerceIn(0, commands.size / stride)
    var index = 0
    while (index < safeCount) {
        if (isBackgroundSpriteSlot(commands[index * stride].roundToInt(), textureCount)) return true
        index++
    }
    return false
}

internal fun accumulateSpriteTextureCounts(
    commands: FloatArray,
    count: Int,
    stride: Int,
    totals: IntArray,
) {
    if (stride <= 0) return
    val safeCount = count.coerceIn(0, commands.size / stride)
    var index = 0
    while (index < safeCount) {
        val texture = commands[index * stride].roundToInt()
        if (texture >= 0 && texture < totals.size) totals[texture]++
        index++
    }
}

/** Collect distinct Notes.png source rectangles in a fixed caller-owned buffer. */
internal fun accumulateSpriteNoteSourceRects(
    commands: FloatArray,
    count: Int,
    stride: Int,
    notesTextureSlot: Int,
    rects: IntArray,
    existingCount: Int,
): Int {
    val capacity = rects.size / 4
    var uniqueCount = existingCount.coerceIn(0, capacity)
    if (stride < 7 || capacity == 0) return uniqueCount
    val safeCount = count.coerceIn(0, commands.size / stride)
    for (index in 0 until safeCount) {
        val base = index * stride
        if (commands[base].roundToInt() != notesTextureSlot) continue
        val sourceX = commands[base + 3].roundToInt()
        val sourceY = commands[base + 4].roundToInt()
        val sourceWidth = commands[base + 5].roundToInt()
        val sourceHeight = commands[base + 6].roundToInt()
        var found = false
        for (known in 0 until uniqueCount) {
            val offset = known * 4
            if (rects[offset] == sourceX && rects[offset + 1] == sourceY &&
                rects[offset + 2] == sourceWidth && rects[offset + 3] == sourceHeight
            ) {
                found = true
                break
            }
        }
        if (!found && uniqueCount < capacity) {
            val offset = uniqueCount * 4
            rects[offset] = sourceX
            rects[offset + 1] = sourceY
            rects[offset + 2] = sourceWidth
            rects[offset + 3] = sourceHeight
            uniqueCount++
        }
    }
    return uniqueCount
}

internal fun isHardwareBackgroundBlendCodeSupported(code: Int): Boolean =
    code == 0 || code == 1 || code == 2 || code == 4

internal fun gameplaySpriteBlendCode(flags: Int, isBackground: Boolean): Int =
    if (isBackground) flags and 7 else flags ushr 1

/** Blend code 1 is C# additive (ADD), see spriteBlendXferModes. */
internal const val ADDITIVE_BLEND_CODE = 1

internal fun gameplaySpriteFlipX(flags: Int, isBackground: Boolean): Boolean =
    flags and (if (isBackground) 8 else 1) != 0

/** Triple-buffered, single-reader handoff for sprites prepared off the UI thread. */
internal class HardwareSpriteFramePool(capacity: Int, bufferCount: Int = 3) {
    internal class Slot(capacity: Int) {
        val commands = FloatArray(capacity)
        internal var count = 0
        internal var readers = 0
        internal var writing = false
    }

    private val lock = Any()
    private val slots = Array(bufferCount.coerceAtLeast(2)) { Slot(capacity.coerceAtLeast(0)) }
    @Volatile private var published: Slot? = null

    fun beginWrite(): Slot? = synchronized(lock) {
        slots.firstOrNull { it !== published && !it.writing && it.readers == 0 }
            ?.apply { writing = true }
    }

    fun publish(slot: Slot, count: Int): Boolean = synchronized(lock) {
        if (!slot.writing || slot !in slots) return@synchronized false
        slot.count = count.coerceIn(0, slot.commands.size)
        slot.writing = false
        published = slot
        true
    }

    fun cancelWrite(slot: Slot) = synchronized(lock) {
        if (slot in slots) slot.writing = false
    }

    fun acquire(): Slot? = synchronized(lock) {
        published?.takeIf { it.readers == 0 }?.apply { readers = 1 }
    }

    fun discardPublishedFrame()=synchronized(lock) { published=null }

    fun hasPublishedFrame(): Boolean = synchronized(lock) { published?.count?.let { it > 0 } == true }

    fun release(slot: Slot) = synchronized(lock) {
        if (slot in slots && slot.readers > 0) {
            slot.readers--
        }
    }
}

internal class AudioHeadClock {
    internal data class Source(val baseFrames: Long, val readHead: () -> Long)

    private val lock = Any()
    private var source: Source? = null

    fun replace(baseFrames: Long, readHead: () -> Long) = synchronized(lock) {
        source = Source(baseFrames, readHead)
    }

    fun clear() = synchronized(lock) { source = null }

    fun samplePlayedFrames(): Long = synchronized(lock) {
        source?.let { it.baseFrames + it.readHead() } ?: -1L
    }
}

internal fun hardwareSpriteModeEnabled(
    texturesAvailable: Boolean,
    skinHealthy: Boolean,
    runtimeFallbackRequired: Boolean,
): Boolean = texturesAvailable && skinHealthy && !runtimeFallbackRequired

internal fun hardwareBackgroundSpriteModeEnabled(
    texturesAvailable: Boolean,
    skinHealthy: Boolean,
): Boolean = texturesAvailable && skinHealthy

internal class RenderWorkerEpoch {
    @Volatile private var generation = 0L

    fun current(): Long = generation
    fun invalidate() { generation++ }
    fun isCurrent(candidate: Long): Boolean = generation == candidate
}
