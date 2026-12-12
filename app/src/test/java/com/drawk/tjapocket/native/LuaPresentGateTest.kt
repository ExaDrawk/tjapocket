package com.drawk.tjapocket.native

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LuaPresentGateTest {
    @Test
    fun gpuIsTheDefault() {
        val gate = LuaPresentGate(true)
        assertTrue(gate.useGpu)
        assertFalse(gate.failed)
        assertTrue(gate.shouldAttach(surfaceAvailable = true, attached = false))
        assertFalse(gate.shouldAttach(surfaceAvailable = false, attached = false))
        assertFalse(gate.shouldAttach(surfaceAvailable = true, attached = true))
    }

    @Test
    fun aFailedAttachFallsBackToTheBitmapUntilARetry() {
        val gate = LuaPresentGate(true)
        gate.onAttach(false)
        assertFalse("the bitmap path after a failure", gate.useGpu)
        assertTrue(gate.failed)
        assertFalse(gate.shouldAttach(surfaceAvailable = true, attached = false))
        assertFalse(gate.shouldAttach(surfaceAvailable = true, attached = true))
        // A new surface (or the loop's periodic retry) may try the GPU again.
        gate.retry()
        assertFalse(gate.failed)
        assertTrue(gate.shouldAttach(surfaceAvailable = true, attached = false))
        // A second failure falls back again; a success ends on the GPU.
        gate.onAttach(false)
        assertFalse(gate.useGpu)
        gate.retry()
        gate.onAttach(true)
        assertTrue(gate.useGpu)
        assertFalse(gate.failed)
    }

    @Test
    fun aRetryOnAForcedCpuPathKeepsTheBitmap() {
        val gate = LuaPresentGate(false)
        gate.retry()
        assertFalse(gate.useGpu)
        assertFalse(gate.shouldAttach(surfaceAvailable = true, attached = false))
    }

    @Test
    fun aSuccessfulAttachKeepsTheGpuPath() {
        val gate = LuaPresentGate(true)
        gate.onAttach(true)
        assertTrue(gate.useGpu)
        assertFalse(gate.failed)
    }

    @Test
    fun theCpuPathCanBeForced() {
        val gate = LuaPresentGate(false)
        assertFalse(gate.useGpu)
        assertFalse(gate.shouldAttach(surfaceAvailable = true, attached = false))
    }

    @Test
    fun theBitmapPresentsUntilTheGpuSurfaceIsReallyAttached() {
        // Wanted but not attached yet (attach pending): the bitmap is what the user sees.
        val gate = LuaPresentGate(true)
        assertFalse(gate.presentsOnGpu(attached = false))
        gate.onAttach(true)
        assertTrue(gate.presentsOnGpu(attached = true))
        // A later detach (surface destroyed) goes back to the bitmap.
        assertFalse(gate.presentsOnGpu(attached = false))
        // A failed attach is the bitmap path even while the retry has not run.
        gate.onAttach(false)
        assertFalse(gate.presentsOnGpu(attached = false))
        gate.retry()
        assertFalse(gate.presentsOnGpu(attached = false))
        // A forced CPU path never presents on the GPU.
        assertFalse(LuaPresentGate(false).presentsOnGpu(attached = true))
    }
}
