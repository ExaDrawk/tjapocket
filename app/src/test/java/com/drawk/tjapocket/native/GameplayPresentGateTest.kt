package com.drawk.tjapocket.native

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The gameplay present decision: CPU layers by default, GPU only when asked. */
class GameplayPresentGateTest {
    @Test
    fun theCpuLayersAreTheDefault() {
        assertFalse(
            gameplayGpuRequested(
                gpuExtra = false,
                gpuMarker = false,
                cpuExtra = false,
                cpuMarker = false,
                training = false,
            ),
        )
    }

    @Test
    fun aGpuRequestSelectsTheGpuSurface() {
        assertTrue(
            gameplayGpuRequested(
                gpuExtra = true,
                gpuMarker = false,
                cpuExtra = false,
                cpuMarker = false,
                training = false,
            ),
        )
        assertTrue(
            gameplayGpuRequested(
                gpuExtra = false,
                gpuMarker = true,
                cpuExtra = false,
                cpuMarker = false,
                training = false,
            ),
        )
    }

    @Test
    fun aForcedCpuPresentWinsOverTheGpuRequest() {
        assertFalse(
            gameplayGpuRequested(
                gpuExtra = true,
                gpuMarker = true,
                cpuExtra = true,
                cpuMarker = false,
                training = false,
            ),
        )
        assertFalse(
            gameplayGpuRequested(
                gpuExtra = true,
                gpuMarker = true,
                cpuExtra = false,
                cpuMarker = true,
                training = false,
            ),
        )
    }

    @Test
    fun trainingKeepsTheCpuLayers() {
        assertFalse(
            gameplayGpuRequested(
                gpuExtra = true,
                gpuMarker = false,
                cpuExtra = false,
                cpuMarker = false,
                training = true,
            ),
        )
    }

    @Test
    fun aFailedAttachFallsBackOnceAndIsNeverRetried() {
        val gate = LuaPresentGate(
            gameplayGpuRequested(
                gpuExtra = true,
                gpuMarker = false,
                cpuExtra = false,
                cpuMarker = false,
                training = false,
            ),
        )
        assertTrue(gate.shouldAttach(surfaceAvailable = true, attached = false))
        gate.onAttach(false)
        assertFalse(gate.useGpu)
        assertTrue(gate.failed)
        // The surface stays available, but the screen never tries the GPU again.
        assertFalse(gate.shouldAttach(surfaceAvailable = true, attached = false))
    }

    @Test
    fun theCpuResultNeverRevealsWhileTheGpuResultIsActive() {
        // Before any result frame is drawn nothing is revealed.
        assertFalse(cpuResultShouldReveal(drawnResult = false, gpuResultMode = false))
        // The CPU bitmap is the presenter only when the GPU result is not active.
        assertTrue(cpuResultShouldReveal(drawnResult = true, gpuResultMode = false))
        // While the GPU result owns the screen, a drawn CPU frame stays behind
        // the cover: the GPU reveal (or its timeout) decides.
        assertFalse(cpuResultShouldReveal(drawnResult = true, gpuResultMode = true))
        assertFalse(cpuResultShouldReveal(drawnResult = false, gpuResultMode = true))
    }

    @Test
    fun theResultRasterStopsOnceTheGpuResultIsOnTop() {
        // Before the GPU surface has shown its result, the bitmap keeps being drawn.
        assertTrue(foregroundRasterNeedsFrame(result = true, ending = false, staticPublished = true))
        // The GPU result is presented: the bitmap behind it no longer needs new frames.
        assertFalse(
            foregroundRasterNeedsFrame(
                result = true,
                ending = false,
                staticPublished = true,
                gpuResultPresented = true,
            ),
        )
        // The ending and the first static frame are unaffected.
        assertTrue(
            foregroundRasterNeedsFrame(
                result = true,
                ending = true,
                staticPublished = true,
                gpuResultPresented = true,
            ),
        )
        assertTrue(
            foregroundRasterNeedsFrame(
                result = false,
                ending = false,
                staticPublished = false,
                gpuResultPresented = true,
            ),
        )
    }
}
