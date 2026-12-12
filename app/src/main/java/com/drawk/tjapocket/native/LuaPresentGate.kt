package com.drawk.tjapocket.native

/**
 * Whether gameplay presents on the single GPU surface. The CPU layers are the
 * default (the GPU gameplay path still holds more memory than the CPU path); a
 * GPU present must be asked for (`gpuPresent` extra or the marker file), and a
 * forced CPU present or training keeps the CPU layers even then.
 */
internal fun gameplayGpuRequested(
    gpuExtra: Boolean,
    gpuMarker: Boolean,
    cpuExtra: Boolean,
    cpuMarker: Boolean,
    training: Boolean,
): Boolean = (gpuExtra || gpuMarker) && !cpuExtra && !cpuMarker && !training

/**
 * The present decision of one Lua screen. The GPU surface is the default; a failed attach keeps
 * the bitmap presenting but is not final: [retry] (a new surface, or the render loop's periodic
 * retry) lets the screen move to the GPU once one attaches.
 */
internal class LuaPresentGate(requested: Boolean) {
    /** Whether the screen draws on the GPU surface (else on the bitmap). */
    @Volatile
    var useGpu: Boolean = requested
        private set

    /** The last attach failed; [retry] clears it. */
    @Volatile
    var failed: Boolean = false
        private set

    /** Records the result of an attach. */
    fun onAttach(attached: Boolean) {
        if (attached) {
            useGpu = true
            failed = false
        } else {
            useGpu = false
            failed = true
        }
    }

    /** Tries the GPU again after a failure (a surface arrived, or the loop's periodic retry). */
    fun retry() {
        if (failed) {
            failed = false
            useGpu = true
        }
    }

    /** Whether the render loop may attach the window surface now. */
    fun shouldAttach(surfaceAvailable: Boolean, attached: Boolean): Boolean =
        useGpu && !failed && !attached && surfaceAvailable

    /**
     * Whether a frame is really presented on the GPU surface: the gate wants it ([useGpu]) and the
     * surface is attached. Until then the bitmap view is the one on screen and must keep getting the
     * finished frames - otherwise the attach-pending or retry period shows a stale frame
     * (NativeLuaScreenActivity.doFrame).
     */
    fun presentsOnGpu(attached: Boolean): Boolean = useGpu && attached
}
