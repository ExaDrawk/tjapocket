package com.drawk.tjapocket.native

import android.app.Activity
import android.graphics.Bitmap
import android.os.Bundle
import android.view.Choreographer
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import java.io.File
import kotlin.concurrent.thread

/**
 * Rust-native song select screen (vertical slice). Lists the .tja files in
 * the app's external files dir, renders the OpenTaiko select scene through
 * the Rust skin loader, and hands the chosen chart to NativeGameActivity.
 *
 * Touch: left third = previous, right third = next, centre = decide.
 */
class NativeSelectActivity : Activity(), Choreographer.FrameCallback {
    private var handle = 0L
    private var rendering = false
    private var bitmap: Bitmap? = null
    private var pixels: IntArray? = null
    private lateinit var surface: SurfaceView

    private val renderWidth = 1280
    private val renderHeight = 720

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

        val charts = File(getExternalFilesDir(null), "/")
            .listFiles { f -> f.isFile && f.name.endsWith(".tja") }
            ?.sortedBy { it.name }
            .orEmpty()
        val entries = charts.joinToString("\n") { f ->
            val parsed = runCatching {
                com.drawk.tjapocket.core.TjaParser.parse(f.readText(), f.name)
            }.getOrNull()
            val best = parsed?.courses?.maxByOrNull {
                it.course.index * 100 + it.level * 10 + (if (it.course.label == "Edit") 5 else 0)
            }
            val courseAscii = when (best?.course?.index) {
                0 -> "EASY"
                1 -> "NORMAL"
                2 -> "HARD"
                3 -> "ONI"
                4 -> "URA"
                5 -> "DAN"
                6 -> "TOWER"
                else -> ""
            }
            val title = parsed?.title?.takeIf { it.isNotEmpty() }
                ?: f.name.removeSuffix(".tja")
            val genre = (title.hashCode().let { if (it < 0) -it else it }) % 10
            val courseIndex = best?.course?.index ?: -1
            "$title\t$genre\t${best?.level ?: 0}\t$courseIndex\t$courseAscii\t${f.absolutePath}"
        }
        val skinDir = intent.getStringExtra("skinDir") ?: skinDirOrDefault()
        handle = NativeBridge.nativeCreateSelect(skinDir, entries)
    }

    private fun skinDirOrDefault(): String {
        val out = File(filesDir, "skin")
        if (File(out, "Graphics/5_Game/Notes.png").exists()) return out.absolutePath
        return ""
    }

    private fun startRender() {
        if (handle == 0L || rendering) return
        rendering = true
        bitmap = Bitmap.createBitmap(renderWidth, renderHeight, Bitmap.Config.ARGB_8888)
        pixels = IntArray(renderWidth * renderHeight)
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!rendering) return
        val bmp = bitmap
        val px = pixels
        if (bmp != null && px != null && surface.holder.surface.isValid) {
            NativeBridge.nativeSelectRender(handle, px, renderWidth, renderHeight, frameTimeNanos / 1_000_000.0)
            bmp.setPixels(px, 0, renderWidth, 0, 0, renderWidth, renderHeight)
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
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            val y = event.y / window.decorView.height
            when {
                y < 0.33f -> NativeBridge.nativeSelectMove(handle, -1)
                y > 0.66f -> NativeBridge.nativeSelectMove(handle, 1)
                else -> decide()
            }
            return true
        }
        return super.onTouchEvent(event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> {
                NativeBridge.nativeSelectMove(handle, -1); return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> {
                NativeBridge.nativeSelectMove(handle, 1); return true
            }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> {
                decide(); return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun decide() {
        val path = NativeBridge.nativeSelectDecide(handle)
        if (!path.isNullOrEmpty()) {
            val intent = intent.apply {
                setClass(this@NativeSelectActivity, NativeGameActivity::class.java)
                putExtra(NativeGameActivity.EXTRA_CHART, path)
            }
            startActivity(intent)
        }
    }

    override fun onPause() {
        super.onPause()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
    }

    override fun onResume() {
        super.onResume()
        startRender()
    }

    override fun onDestroy() {
        super.onDestroy()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        if (handle != 0L) {
            NativeBridge.nativeSelectDestroy(handle)
            handle = 0
        }
    }

    private inner class SurfaceCallback : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) = startRender()
        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {}
        override fun surfaceDestroyed(holder: SurfaceHolder) {
            rendering = false
            Choreographer.getInstance().removeFrameCallback(this@NativeSelectActivity)
        }
    }
}
