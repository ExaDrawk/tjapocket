package com.drawk.tjapocket.native

import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import com.drawk.tjapocket.BuildConfig
import kotlin.math.roundToInt
import androidx.core.util.size

internal fun NativeGameActivity.drawHardwareSpriteCommand(
        canvas: android.graphics.Canvas?,
        paint: Paint,
        source: Rect,
        destination: RectF,
        commands: FloatArray,
        base: Int,
        spriteNowMs: Float,
    ): Boolean {
        val slot = commands[base].roundToInt()
        val isBackground = isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)
        val texture = gameplaySpriteBitmap(slot)
        if (texture == null) return false
        val endingTexture = endingTextures.getOrNull(slot - 1407)
        val flags = commands[base + 15].roundToInt()
        val blendMode = gameplaySpriteBlendCode(flags, isBackground)
        if (!isHardwareBackgroundBlendCodeSupported(blendMode) ||
            blendMode !in spriteBlendXferModes.indices
        ) return false
        val sourceX = commands[base + 3].roundToInt()
        val sourceY = commands[base + 4].roundToInt()
        val sourceWidth = commands[base + 5].roundToInt()
        val sourceHeight = commands[base + 6].roundToInt()
        val sourceIndex = gameplayCatalogTextureIndex(slot, backgroundSpriteBitmaps.size)
        val sourceScaleX = if (sourceIndex >= 0) backgroundSpriteSourceScaleX.getOrElse(sourceIndex) { 1f } else 1f
        val sourceScaleY = if (sourceIndex >= 0) backgroundSpriteSourceScaleY.getOrElse(sourceIndex) { 1f } else 1f
        val scaledSourceX = (sourceX * sourceScaleX).roundToInt()
        val scaledSourceY = (sourceY * sourceScaleY).roundToInt()
        val scaledSourceRight = ((sourceX + sourceWidth) * sourceScaleX).roundToInt()
        val scaledSourceBottom = ((sourceY + sourceHeight) * sourceScaleY).roundToInt()
        if (sourceWidth <= 0 || sourceHeight <= 0 ||
            scaledSourceX < 0 || scaledSourceY < 0 ||
            scaledSourceRight > (endingTexture?.width ?: texture.width) ||
            scaledSourceBottom > (endingTexture?.height ?: texture.height) ||
            scaledSourceRight <= scaledSourceX || scaledSourceBottom <= scaledSourceY
        ) return false

        source.set(scaledSourceX, scaledSourceY, scaledSourceRight, scaledSourceBottom)
        val anchorMs = commands[base + 11]
        val x = extrapolateSpriteCoordinate(
            commands[base + 1], commands[base + 12], anchorMs, spriteNowMs,
        )
        val y = extrapolateSpriteCoordinate(
            commands[base + 2], commands[base + 13], anchorMs, spriteNowMs,
        )
        destination.set(x, y, x + commands[base + 7], y + commands[base + 8])
        val centerX = destination.centerX()
        val centerY = destination.centerY()
        val multiplyShader = blendMode == 2 && endingTexture?.hasTransparentShader == true
        val visible = endingTexture == null || multiplyShader || endingTexture.clip(source, destination)
        // The raster worker uses the same bitmap/crop/blend validation before
        // publishing a frame, so a failed upload cannot erase a CPU actor.
        if (canvas == null || (!visible && blendMode != 2)) return true
        paint.alpha = (commands[base + 9] * 255f).roundToInt().coerceIn(0, 255)
        paint.colorFilter = spriteTintFilter(commands[base + 10].roundToInt())
        paint.xfermode = spriteBlendXferModes[blendMode]
        val rotation = commands[base + 14]
        val flipX = gameplaySpriteFlipX(flags, isBackground)
        val transformed = rotation != 0f || flipX
        val saveCount = if (transformed) canvas.save() else -1
        if (rotation != 0f) canvas.rotate(rotation, centerX, centerY)
        // R * F mirrors local coordinates before rotation, as in CTexture.
        if (flipX) canvas.scale(-1f, 1f, centerX, centerY)
        if (multiplyShader) endingTexture.drawMultiply(canvas, paint, source, destination)
        else if (visible) canvas.drawBitmap(texture, source, destination, paint)
        if (transformed) canvas.restoreToCount(saveCount)
        paint.alpha = 255
        paint.colorFilter = null
        paint.xfermode = null
        if (BuildConfig.DEBUG && slot in 1603..1605 && commands[base + 9] >= 0.99f) {
            val route = slot - 1603
            if (presentedBranchRoute != route) {
                presentedBranchRoute = route
                android.util.Log.i("TjaBranch", "presented route=$route audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot == 1275) {
            val frame = sourceX / sourceWidth
            val bit = 1 shl frame
            if ((presentedGogoSplashMask and bit) == 0) {
                presentedGogoSplashMask = presentedGogoSplashMask or bit
                android.util.Log.i("TjaGogoSplash","presented frame=$frame audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot == 1277) {
            val frame = sourceX / sourceWidth
            val bit = 1 shl frame
            if ((presentedGaugeFireMask and bit) == 0) {
                presentedGaugeFireMask = presentedGaugeFireMask or bit
                android.util.Log.i("TjaGaugeFire", "presented frame=$frame source=$source destination=$destination audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot in 160..164) {
            val bit = 1 shl (slot - 160)
            if ((presentedFifoMask and bit) == 0) {
                presentedFifoMask = presentedFifoMask or bit
                android.util.Log.i("TjaFifoFrame", "presented slot=$slot source=$source destination=$destination audioMs=$spriteNowMs")
            }
        }
        if (BuildConfig.DEBUG && slot in 165..166) {
            val bit = 1 shl (slot - 165)
            if ((presentedHitEffectMask and bit) == 0) {
                presentedHitEffectMask = presentedHitEffectMask or bit
                android.util.Log.i("TjaHitImpact", "presented slot=$slot source=$sourceX,$sourceY,$sourceWidth,$sourceHeight blend=$blendMode destination=$destination")
            }
        }
        if (BuildConfig.DEBUG && slot == 23) {
            val row = sourceY / sourceHeight
            val bit = 1 shl row
            if ((presentedJudgeRowMask and bit) == 0) {
                presentedJudgeRowMask = presentedJudgeRowMask or bit
                android.util.Log.i("TjaJudgePopup", "presented row=$row source=$sourceX,$sourceY,$sourceWidth,$sourceHeight destination=$destination")
            }
        }
        if (BuildConfig.DEBUG && slot in 168..227) {
            val kind = (slot - 168) / 15
            val bit = 1 shl kind
            if ((presentedHitFaceMask and bit) == 0) {
                presentedHitFaceMask = presentedHitFaceMask or bit
                android.util.Log.i("TjaHitFace", "presented kind=$kind frame=${(slot - 168) % 15} source=$sourceWidth,$sourceHeight destination=$destination")
            }
        }
        if (BuildConfig.DEBUG && spriteDiagnosticsEnabled && slot == 7 && presentedGaugeWidths.add(sourceWidth)) {
            android.util.Log.i("TjaGaugeTick", "presented width=$sourceWidth textureWidth=${texture.width} destination=$destination")
        }
        if (BuildConfig.DEBUG && slot in 229..1138 && presentedRollSlots.add(slot)) {
            android.util.Log.i("TjaRollSprite", "presented slot=$slot source=$sourceX,$sourceY,$sourceWidth,$sourceHeight blend=$blendMode destination=$destination")
        }
        return true
    }

internal fun NativeGameActivity.drawHardwareSpriteCommands(
        canvas: android.graphics.Canvas,
        paint: Paint,
        source: Rect,
        destination: RectF,
        commands: FloatArray,
        count: Int,
        spriteNowMs: Float,
        backgroundOnly: Boolean,
        // null draws every sprite; true/false draws only the additive or only the
        // non-additive sprites, for the layer that owns that blend mode.
        additive: Boolean? = null,
    ) {
        if (BuildConfig.DEBUG && !backgroundOnly) recordSpritePath(commands, count)
        for (index in 0 until count) {
            val base = index * noteSpriteStride
            val slot = commands[base].roundToInt()
            val isBackground = isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)
            if (isBackground != backgroundOnly || (!backgroundOnly && (isGameplayLaneUnderlaySlot(slot)))) continue
            // The judge frame is additive but belongs to the lane pass: in the
            // hardware sprite path the additive underlay view draws it below
            // the notes; otherwise the lane bitmap already holds it in order.
            if (!backgroundOnly && additive == true && slot == NativeGameActivity.NOTES_SPRITE_SLOT) continue
            if (additive != null && isAdditiveSpriteCommand(commands, base) != additive) continue
            drawHardwareSpriteCommand(
                canvas,
                paint,
                source,
                destination,
                commands,
                base,
                spriteNowMs,
            )
            // Extras are drawn once, by the normal layer; the additive layer skips them.
            if (additive == true) continue
            // Mtaiko pads precede the course/nameplate, as in CActImplMtaiko.
            if (!backgroundOnly && slot in 10..11 &&
                (index + 1 == count || commands[base + noteSpriteStride].roundToInt() !in 10..11)) {
                taikoLabelsBitmap?.let { bitmap ->
                    paint.alpha = 255
                    paint.colorFilter = null
                    canvas.drawBitmap(bitmap, 0f, 0f, paint)
                }
            }
            if (!backgroundOnly && isGameplayCharacterBoundary(slot)) drawGameplayCharacters(canvas)
        }
    }

internal fun NativeGameActivity.isAdditiveSpriteCommand(commands: FloatArray, base: Int): Boolean {
        val slot = commands[base].roundToInt()
        val isBackground = isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)
        return gameplaySpriteBlendCode(commands[base + 15].roundToInt(), isBackground) == ADDITIVE_BLEND_CODE
    }

internal fun NativeGameActivity.recordSpritePath(commands: FloatArray, count: Int) {
        spritePathCalls++
        for (index in 0 until count) {
            val base = index * noteSpriteStride
            val slot = commands[base].roundToInt()
            if (isBackgroundSpriteSlot(slot, backgroundSpriteBitmaps.size)) continue
            val blend = commands[base + 15].roundToInt() ushr 1
            when (slot) {
                1274 -> spritePathFire++
                1275 -> spritePathSplash++
                239 -> spritePathFirework++
            }
            if (blend == 1) spritePathAdditive++ else spritePathNormal++
        }
        val now = System.nanoTime()
        if (spritePathWindowNs == 0L) spritePathWindowNs = now
        if (now - spritePathWindowNs >= 2_000_000_000L) {
            android.util.Log.i(
                "TjaSpritePath",
                "gpuNoteView hardwareSpriteMode=$hardwareSpriteMode calls=$spritePathCalls " +
                    "gogoFire=$spritePathFire gogoSplash=$spritePathSplash firework=$spritePathFirework " +
                    "additiveSprites=$spritePathAdditive normalSprites=$spritePathNormal",
            )
            spritePathWindowNs = now
            spritePathCalls = 0
            spritePathFire = 0
            spritePathSplash = 0
            spritePathFirework = 0
            spritePathAdditive = 0
            spritePathNormal = 0
        }
    }

internal fun extrapolateSpriteCoordinate(
    position: Float,
    velocityPixelsPerSecond: Float,
    anchorTimeMs: Float,
    audioTimeMs: Float,
): Float {
    val elapsedSeconds = (audioTimeMs - anchorTimeMs).coerceAtLeast(0f) / 1000f
    return position + velocityPixelsPerSecond * elapsedSeconds
}
