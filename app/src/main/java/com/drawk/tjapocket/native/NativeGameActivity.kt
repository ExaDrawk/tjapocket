package com.drawk.tjapocket.native

import android.app.Activity
import android.graphics.Bitmap
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Bundle
import android.view.Choreographer
import android.view.MotionEvent
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import java.io.File
import kotlin.concurrent.thread

/**
 * Rust-native gameplay screen (vertical slice). The Kotlin shell only moves
 * bytes: AudioTrack streams frames the Rust core mixes, a SurfaceView blits
 * frames the Rust core renders, and touches are forwarded with their
 * playhead time. All game state lives in the Rust session.
 */
class NativeGameActivity : Activity(), Choreographer.FrameCallback {
    private var handle = 0L
    private var audioTrack: AudioTrack? = null
    private var playing = false
    private var bitmap: Bitmap? = null
    private var pixels: IntArray? = null
    private lateinit var surface: SurfaceView

    private var renderWidth = 1280
    private var renderHeight = 720

    private fun applyRenderSize(layoutIni: String) {
        for (line in layoutIni.lineSequence()) {
            val t = line.trim()
            when {
                t.startsWith("render_width=") -> renderWidth = t.substringAfter('=').trim().toIntOrNull() ?: renderWidth
                t.startsWith("render_height=") -> renderHeight = t.substringAfter('=').trim().toIntOrNull() ?: renderHeight
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        surface = SurfaceView(this)
        surface.holder.addCallback(SurfaceCallback())
        setContentView(
            surface,
            ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )

        val chart = intent.getStringExtra(EXTRA_CHART)
            ?.let { runCatching { File(it).readText() }.getOrNull() }
            ?: runCatching { File(getExternalFilesDir(null), "bench.tja").readText() }.getOrNull()
            .orEmptyText()
        val audio = intent.getStringExtra(EXTRA_AUDIO)?.let(::readOrNull)
            ?: runCatching { File(getExternalFilesDir(null), "bench.wav").readBytes() }.getOrDefault(ByteArray(0))
        val don = readAssetOrFile(intent.getStringExtra(EXTRA_DON), "se/don.ogg")
        val kat = readAssetOrFile(intent.getStringExtra(EXTRA_KAT), "se/ka.ogg")
        val layout = assets.open("layout/gameplay.ini").bufferedReader().use { it.readText() }
        applyRenderSize(layout)
        val leadIn = intent.getDoubleExtra(EXTRA_LEAD_IN, 2000.0)
        val skinDir = ensureSkinExtracted()

        val autoPlay = intent.getBooleanExtra(EXTRA_AUTO_PLAY, false)
        handle = NativeBridge.nativeCreateSession(chart, layout, audio, don, kat, skinDir, autoPlay, leadIn)
    }

    /** Copies the bundled OpenTaiko skin assets to filesDir once. Extraction
     *  goes through a temp dir and is renamed atomically so an interrupted
     *  copy (process death, lifecycle interruption) never looks complete. */
    private fun ensureSkinExtracted(): String {
        val out = File(filesDir, "skin")
        val marker = File(out, "Graphics/5_Game/Notes.png")
        if (marker.exists() && marker.length() > 0) return out.absolutePath
        out.deleteRecursively()
        val tmp = File(filesDir, "skin_tmp")
        tmp.deleteRecursively()
        copyAssets("open-taiko", tmp)
        if (!tmp.renameTo(out)) {
            // rename can fail across mount points; fall back to a manual move
            if (tmp.isDirectory) tmp.copyRecursively(out, overwrite = true)
            tmp.deleteRecursively()
        }
        return out.absolutePath
    }

    private fun copyAssets(assetPath: String, target: File) {
        val children = assets.list(assetPath) ?: return
        if (children.isEmpty()) {
            target.parentFile?.mkdirs()
            assets.open(assetPath).use { input ->
                target.outputStream().use { output -> input.copyTo(output) }
            }
            return
        }
        target.mkdirs()
        for (child in children) copyAssets("$assetPath/$child", File(target, child))
    }

    private fun readOrNull(path: String?): ByteArray? =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }

    private fun String?.orEmptyText(): String = this ?: ""

    private fun readAssetOrFile(path: String?, asset: String): ByteArray =
        path?.let { runCatching { File(it).readBytes() }.getOrNull() }
            ?: runCatching { assets.open(asset).use { it.readBytes() } }.getOrDefault(ByteArray(0))

    private fun startAudioAndRender() {
        if (handle == 0L || playing) return
        playing = true

        val rate = 48000
        val minBuf = AudioTrack.getMinBufferSize(
            rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT
        ).coerceAtLeast(4096)
        val track = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(minBuf)
            .build()
        audioTrack = track
        track.play()

        val shortBuf = ShortArray(2048 * 2)
        var headBase = 0L
        var framesWritten = 0L
        var activeTrack = track
        thread(name = "tja-audio") {
            while (playing) {
                NativeBridge.nativeFill(handle, shortBuf)
                var offset = 0
                while (offset < shortBuf.size && playing) {
                    val n = activeTrack.write(shortBuf, offset, shortBuf.size - offset)
                    if (n < 0) {
                        // Device sink failed: rebuild the track so the clock and
                        // mix keep flowing (frame continuity via headBase).
                        headBase += framesWritten
                        framesWritten = 0
                        runCatching { activeTrack.stop(); activeTrack.release() }
                        val rebuilt = AudioTrack.Builder()
                            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_GAME).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
                            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
                            .setTransferMode(AudioTrack.MODE_STREAM)
                            .setBufferSizeInBytes(minBuf)
                            .build()
                        audioTrack = rebuilt
                        rebuilt.play()
                        activeTrack = rebuilt
                        continue
                    }
                    offset += n
                }
                framesWritten += (shortBuf.size / 2).toLong()
                val head = headBase + (activeTrack.playbackHeadPosition.toLong() and 0xFFFFFFFFL)
                NativeBridge.nativeReportPlayed(handle, head)
            }
        }

        bitmap = Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        pixels = IntArray(renderWidth * renderHeight)
        Choreographer.getInstance().postFrameCallback(this)
    }

    private var dumpFrames = 0
    private var resultShown = false

    // ---- frame pacing instrumentation (debug builds, TjaFrame equivalent) ----
    private val frameDeltasMs = LongArray(128)
    private var frameDeltaIdx = 0
    private var lastFrameNs = 0L

    private fun recordFrameDelta(frameTimeNanos: Long) {
        if (lastFrameNs != 0L) {
            frameDeltasMs[frameDeltaIdx and 127] = (frameTimeNanos - lastFrameNs) / 1_000_000
            frameDeltaIdx++
            if (frameDeltaIdx % 128 == 0) {
                val sb = StringBuilder(640).append("frame-ms:")
                for (i in 0 until 128) sb.append(' ').append(frameDeltasMs[i])
                android.util.Log.d("TjaFrameRust", sb.toString())
            }
        }
        lastFrameNs = frameTimeNanos
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!playing) return
        recordFrameDelta(frameTimeNanos)
        val bmp = bitmap
        val px = pixels
        if (bmp != null && px != null && surface.holder.surface.isValid) {
            NativeBridge.nativeRender(handle, px, renderWidth, renderHeight)
            bmp.setPixels(px, 0, renderWidth, 0, 0, renderWidth, renderHeight)
            if (dumpFrames % 90 == 0) {
                val diag = IntArray(5)
                NativeBridge.nativeDiag(handle, diag)
                android.util.Log.i("TjaSlice", "diag skin=${diag[4]} probeLen=${diag[0]} probeBg=${diag[1]} nowMs=${diag[2]} score=${diag[3]} renderW=$renderWidth renderH=$renderHeight arr=${px.size}")
                android.util.Log.i("TjaSlice", "skinError=${NativeBridge.nativeSkinError(handle)}")
                runCatching {
                    val f = File(getExternalFilesDir(null), "frame_${dumpFrames}.png")
                    f.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
                }
                android.util.Log.i("TjaSlice", "frame=${dumpFrames} surface=${surface.width}x${surface.height}")
            }
            dumpFrames++
            if (!resultShown && NativeBridge.nativeEndSeen(handle)) {
                showResult()
            }
            val canvas = if (android.os.Build.VERSION.SDK_INT >= 26) surface.holder.lockHardwareCanvas() else surface.holder.lockCanvas()
            if (canvas != null) {
                try {
                    canvas.drawColor(android.graphics.Color.BLACK)
                    val scale = minOf(canvas.width.toFloat() / renderWidth, canvas.height.toFloat() / renderHeight)
                    canvas.save()
                    canvas.scale(scale, scale)
                    canvas.drawBitmap(bmp, 0f, 0f, null)
                    canvas.restore()
                } finally {
                    try { surface.holder.unlockCanvasAndPost(canvas) } catch (_: Exception) {}
                }
            }
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (handle == 0L) return super.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val x = event.getX(event.actionIndex)
                // Daijiro 3: split the screen at the drum centre; left = ドン.
                val don = x < window.decorView.width / 2f
                NativeBridge.nativeTapAt(handle, don, event.eventTime)
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    private fun showResult() {
        if (resultShown) return
        resultShown = true
        // The Rust core keeps rendering the skinned result screen; this shell
        // only overlays the two navigation buttons after the result appears.

        val out = LongArray(20)
        NativeBridge.nativeResult(handle, out)
        fun bits(v: Long) = Double.fromBits(v)

        val col = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            setGravity(android.view.Gravity.BOTTOM or android.view.Gravity.CENTER_HORIZONTAL)
        }
        val row = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.HORIZONTAL
            setGravity(android.view.Gravity.CENTER)
        }
        fun button(text: String, action: () -> Unit): android.widget.Button =
            android.widget.Button(this).apply { this.text = text; setOnClickListener { action() } }
        row.addView(button("もう一度") { recreate() })
        row.addView(button("やめる") { finish() })
        col.addView(row)

        // Keep the skinned result screen rendered behind a transparent button
        // layer; the Rust core owns everything else on screen.
        col.setBackgroundColor(0x00000000)
        addContentView(
            col,
            ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        )
    }

    override fun onPause() {
        super.onPause()
        stopEverything()
    }

    override fun onDestroy() {
        super.onDestroy()
        stopEverything()
        if (handle != 0L) {
            NativeBridge.nativeDestroy(handle)
            handle = 0
        }
    }

    private fun stopEverything() {
        playing = false
        Choreographer.getInstance().removeFrameCallback(this)
        audioTrack?.let { try { it.stop(); it.release() } catch (_: Exception) {} }
        audioTrack = null
    }

    private inner class SurfaceCallback : android.view.SurfaceHolder.Callback {
        override fun surfaceCreated(holder: android.view.SurfaceHolder) = startAudioAndRender()
        override fun surfaceChanged(holder: android.view.SurfaceHolder, format: Int, width: Int, height: Int) {}
        override fun surfaceDestroyed(holder: android.view.SurfaceHolder) {}
    }

    companion object {
        const val EXTRA_CHART = "chart"
        const val EXTRA_AUDIO = "audio"
        const val EXTRA_DON = "don"
        const val EXTRA_KAT = "kat"
        const val EXTRA_LEAD_IN = "leadIn"
        const val EXTRA_AUTO_PLAY = "autoPlay"
    }
}
