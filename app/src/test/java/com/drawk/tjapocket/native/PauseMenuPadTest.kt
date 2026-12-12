package com.drawk.tjapocket.native

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PauseMenuPadTest {
    @Test fun facesDecideTheHighlightedChoice() {
        assertEquals(PauseMenuPadResult.Decide(0), pauseMenuPad(0, 0, 3))
        assertEquals(PauseMenuPadResult.Decide(2), pauseMenuPad(1, 2, 3))
    }

    @Test fun rimsMoveTheChoiceAndWrapAround() {
        assertEquals(PauseMenuPadResult.Move(1), pauseMenuPad(3, 0, 3))
        assertEquals(PauseMenuPadResult.Move(0), pauseMenuPad(3, 2, 3))
        assertEquals(PauseMenuPadResult.Move(2), pauseMenuPad(2, 0, 3))
        assertEquals(PauseMenuPadResult.Move(0), pauseMenuPad(2, 1, 3))
    }

    @Test fun anEmptyMenuTakesNothing() {
        assertEquals(PauseMenuPadResult.Ignore, pauseMenuPad(0, 0, 0))
        assertEquals(PauseMenuPadResult.Ignore, pauseMenuPad(2, 0, 0))
    }

    @Test fun unknownAreasAreIgnored() {
        assertEquals(PauseMenuPadResult.Ignore, pauseMenuPad(4, 1, 3))
        assertEquals(PauseMenuPadResult.Ignore, pauseMenuPad(-1, 1, 3))
    }

    @Test fun gameplayInputStaysFrozenWhilePaused() {
        // The notes do not move and no hit is taken while the pause menu is up (the drum only drives the menu).
        assertFalse(canSubmitGameplayInput(playing = true, paused = true, resultShown = false, loading = false))
        assertFalse(canSubmitGameplayInput(playing = false, paused = true, resultShown = false, loading = false))
    }

    @Test fun choicesFollowOpenTaikoOrderAndDropRestartOnDan() {
        // CAct演奏PauseMenu.cs:30-32: Resume, Restart (not on a dan stage), Exit.
        assertEquals(listOf(PauseChoice.RESUME, PauseChoice.RESTART, PauseChoice.EXIT), pauseMenuChoices(dan = false))
        assertEquals(listOf(PauseChoice.RESUME, PauseChoice.EXIT), pauseMenuChoices(dan = true))
    }

    @Test fun backDoesNotCloseTheMenuButResumesTrainingPause() {
        // CAct演奏PauseMenu.cs:14 disables the cancel, so back never closes an open menu.
        assertFalse(pauseBackResumes(menuOpen = true))
        assertTrue(pauseBackResumes(menuOpen = false))
    }

    @Test fun menuKeysShareTheDrumAreas() {
        // Enter and the centre key decide (area 0), the arrows move (2 up, 3 down), other keys are not the menu's.
        assertEquals(0, pauseMenuKeyArea(android.view.KeyEvent.KEYCODE_ENTER))
        assertEquals(0, pauseMenuKeyArea(android.view.KeyEvent.KEYCODE_DPAD_CENTER))
        assertEquals(2, pauseMenuKeyArea(android.view.KeyEvent.KEYCODE_DPAD_UP))
        assertEquals(3, pauseMenuKeyArea(android.view.KeyEvent.KEYCODE_DPAD_DOWN))
        assertEquals(null, pauseMenuKeyArea(android.view.KeyEvent.KEYCODE_BACK))
    }

    @Test fun onlyARestartWaitsBeforeItActs() {
        // 1.5 s before the restart, as OpenTaiko; resume and exit act at once.
        assertEquals(1500L, pauseChoiceDelayMs(PauseChoice.RESTART))
        assertEquals(0L, pauseChoiceDelayMs(PauseChoice.RESUME))
        assertEquals(0L, pauseChoiceDelayMs(PauseChoice.EXIT))
    }
}
