package com.drawk.tjapocket.native

import android.app.Activity
import android.view.KeyEvent
import android.view.Window

/** Pure touch classifier kept outside the Activity so the input contract is
 * unit-testable without a Window or a running native session. */
internal fun nativeTouchKind(
    chartX: Float,
    chartY: Float,
    drumCx: Float,
    drumCy: Float,
    drumRadius: Float,
    innerRatio: Float = 0.95f,
): Int {
    val dx = chartX - drumCx
    val dy = chartY - drumCy
    val outer = drumRadius.coerceAtLeast(1f)
    // The complete visible drum is Don; only the area outside is Ka. Left and
    // right halves map to OpenTaiko's D/F/J/K pads through kind codes 0..3.
    val faceRadius = outer
    val face = dx * dx + dy * dy <= faceRadius * faceRadius
    val right = dx >= 0f
    return when {
        face && !right -> 0
        face -> 1
        !right -> 2
        else -> 3
    }
}

internal fun canSubmitGameplayInput(playing: Boolean, paused: Boolean, resultShown: Boolean, loading: Boolean): Boolean =
    playing && !paused && !resultShown && !loading

/** Maps view-space touches into the displayed OpenTaiko logical canvas. Ignore
 * events before Android has measured the gameplay root instead of dividing by
 * the artificial one-pixel dimensions used as a fallback. */
internal fun gameLogicalPoint(
    viewX: Float,
    viewY: Float,
    viewWidth: Int,
    viewHeight: Int,
    resolutionX: Float,
    resolutionY: Float,
): Pair<Float, Float>? {
    if (viewWidth <= 0 || viewHeight <= 0 ||
        !viewX.isFinite() || !viewY.isFinite() ||
        !resolutionX.isFinite() || !resolutionY.isFinite() ||
        resolutionX <= 0f || resolutionY <= 0f
    ) return null

    val viewport = FittedRasterViewport()
    viewport.update(viewWidth, viewHeight, resolutionX.toInt(), resolutionY.toInt())
    if (viewport.scaleX <= 0f || viewport.scaleY <= 0f) return null
    return ((viewX - viewport.offsetX) / viewport.scaleX) to ((viewY - viewport.offsetY) / viewport.scaleY)
}

internal fun pauseReleaseShouldActivate(
    pressed: Boolean,
    cancelled: Boolean,
    x: Float,
    y: Float,
    width: Int,
    height: Int,
): Boolean = pressed && !cancelled && x >= 0f && y >= 0f && x < width && y < height

/** What a drum area does on the pause menu. OpenTaiko's popup menu (CActSelectPopupMenu): the faces decide the choice,
 * the rims move it, and the choice wraps around. */
internal sealed interface PauseMenuPadResult {
    data class Move(val index: Int) : PauseMenuPadResult
    data class Decide(val index: Int) : PauseMenuPadResult
    data object Ignore : PauseMenuPadResult
}

/** [area] is the drum area (0..3, see [NativePlayerPreferences.keyKind]); [selected] is the highlighted choice. */
internal fun pauseMenuPad(area: Int, selected: Int, count: Int): PauseMenuPadResult {
    if (count <= 0) return PauseMenuPadResult.Ignore
    return when (area) {
        0, 1 -> PauseMenuPadResult.Decide(selected)
        2 -> PauseMenuPadResult.Move(Math.floorMod(selected - 1, count))
        3 -> PauseMenuPadResult.Move(Math.floorMod(selected + 1, count))
        else -> PauseMenuPadResult.Ignore
    }
}

/** The pause menu's choices in OpenTaiko's order (CAct演奏PauseMenu.cs:30-32). A dan stage has no restart. */
internal enum class PauseChoice { RESUME, RESTART, EXIT }

internal fun pauseMenuChoices(dan: Boolean): List<PauseChoice> =
    if (dan) listOf(PauseChoice.RESUME, PauseChoice.EXIT)
    else listOf(PauseChoice.RESUME, PauseChoice.RESTART, PauseChoice.EXIT)

/** Back does not close the pause menu: OpenTaiko's menu disables its cancel (CAct演奏PauseMenu.cs:14). Back resumes
 * only when no menu is up, which is the training pause. */
internal fun pauseBackResumes(menuOpen: Boolean): Boolean = !menuOpen

/** A restart waits 1.5 s with the menu locked, so the choice shows before the song restarts (0.7 CActPlayPauseMenu.cs:54,69;
 * 0.5 CAct演奏PauseMenu.cs:69). The other choices act at once. */
internal fun pauseChoiceDelayMs(choice: PauseChoice): Long = if (choice == PauseChoice.RESTART) 1500L else 0L

/** The menu's own keys, in the drum's areas so they share [pauseMenuPad]: Enter and the centre key decide, the arrows move
 * (0.7 CPopupMenuManager.cs:95-113 and 0.5 CActSelectPopupMenu.cs:309-318). Null for any other key. */
internal fun pauseMenuKeyArea(keyCode: Int): Int? = when (keyCode) {
    KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER -> 0
    KeyEvent.KEYCODE_DPAD_UP -> 2
    KeyEvent.KEYCODE_DPAD_DOWN -> 3
    else -> null
}

/** One fit-or-stretch transform shared by every raster-sized Canvas layer. */
internal class FittedRasterViewport {
    var scale = 0f
        private set
    var scaleX = 0f
        private set
    var scaleY = 0f
        private set
    var offsetX = 0f
        private set
    var offsetY = 0f
        private set

    fun update(viewWidth: Int, viewHeight: Int, contentWidth: Int, contentHeight: Int) {
        if (viewWidth <= 0 || viewHeight <= 0 || contentWidth <= 0 || contentHeight <= 0) {
            scale = 0f
            scaleX = 0f
            scaleY = 0f
            offsetX = 0f
            offsetY = 0f
            return
        }
        val widthScale = viewWidth.toFloat() / contentWidth
        val heightScale = viewHeight.toFloat() / contentHeight
        when (NativeWindow.currentAspectMode()) {
            StageAspectMode.FIT -> {
                scale = minOf(widthScale, heightScale)
                scaleX = scale
                scaleY = scale
                offsetX = (viewWidth - contentWidth * scale) / 2f
                offsetY = (viewHeight - contentHeight * scale) / 2f
            }
            StageAspectMode.STRETCH -> {
                scaleX = widthScale
                scaleY = heightScale
                scale = minOf(scaleX, scaleY)
                offsetX = 0f
                offsetY = 0f
            }
        }
    }
}
