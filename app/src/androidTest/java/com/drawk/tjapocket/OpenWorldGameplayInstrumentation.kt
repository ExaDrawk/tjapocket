package com.drawk.tjapocket

import android.app.Instrumentation
import android.graphics.Bitmap
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import com.drawk.tjapocket.native.NativeBridge
import com.drawk.tjapocket.native.NativeGameActivity
import com.drawk.tjapocket.native.NativePlayerPreferences
import com.drawk.tjapocket.native.PlayOptionPreferences
import java.io.File
import org.json.JSONObject

/** Render the supplied skin and the user's installed course without opening an Activity. */
class OpenWorldGameplayInstrumentation : Instrumentation() {
    private var arguments = Bundle()
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); this.arguments = arguments ?: Bundle(); start() }

    override fun onStart() {
        val out = File(targetContext.filesDir, "open-world-gameplay-proof").apply { mkdirs() }
        val root = checkNotNull(targetContext.getExternalFilesDir(null))
        val skin = File(root, "System/OpenWorldLatest-QA")
        val chart = File(root, "Songs/Nijiiro2022/0 Blue/1/初段.tja")
        val report = JSONObject().put("device", Build.MODEL).put("api", Build.VERSION.SDK_INT)
            .put("skin", skin.path).put("chart", chart.path).put("course", 5)
        val result = runCatching {
            val legacySkin = File(targetContext.filesDir, "skins/jpn-nijiiro")
            if (!chart.isFile || !skin.resolve("SkinConfig.ini").isFile ||
                !legacySkin.resolve("SkinConfig.ini").isFile) {
                report.put("skipped", true).put("reason", "required skin/chart not bundled")
                return@runCatching
            }
            val entry = "初段\t\t1\t5\tDAN\t${chart.path}\t\t\t-1,-1,-1,-1,-1\t120\t"
            val select = NativeBridge.nativeCreateSelect(legacySkin.path, entry)
            check(select != 0L)
            try {
                NativeBridge.nativeSelectSetFilter(select, 3)
                val selectPixels = IntArray(640 * 360)
                NativeBridge.nativeSelectRender(select, selectPixels, 640, 360, 1000.0)
                check(selectPixels.any { it != 0 }) { "song selection is blank" }
                check(NativeBridge.nativeSelectDecideCourse(select) == 5)
                check(NativeBridge.nativeSelectDecide(select) == chart.path) { "course was not selected directly" }
                report.put("ordinarySelectDirect", true)
            } finally { NativeBridge.nativeSelectDestroy(select) }
            val options = PlayOptionPreferences.options(targetContext, false)
            report.put("options", options)
            val handle = NativeBridge.nativeCreateSession(chart.readBytes(), NativePlayerPreferences.layoutSettings(targetContext),
                byteArrayOf(), byteArrayOf(), byteArrayOf(), skin.path, true, 0.0, 5,
                options, 48000)
            check(handle != 0L) { "native session did not start" }
            try {
                check(NativeBridge.nativeSkinError(handle).isNullOrBlank()) { "skin load failed: ${NativeBridge.nativeSkinError(handle)}" }
                val bitmap = Bitmap.createBitmap(1280, 720, Bitmap.Config.ARGB_8888)
                check(NativeBridge.nativeRenderBitmap(handle, bitmap, bitmap.width, bitmap.height))
                File(out, "opening.png").outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
                val audio = ShortArray(48_000 * 2 * 3)
                NativeBridge.nativeFill(handle, audio)
                NativeBridge.nativeReportPlayed(handle, 48_000L * 3)
                report.put("timeMs", NativeBridge.nativeNowMs(handle))
                check(NativeBridge.nativeNowMs(handle) >= 2569.0)
                check(NativeBridge.nativeRenderBitmap(handle, bitmap, bitmap.width, bitmap.height))
                val pixels = IntArray(bitmap.width * bitmap.height)
                bitmap.getPixels(pixels, 0, bitmap.width, 0, 0, bitmap.width, bitmap.height)
                val redPixels = (200 until 320).sumOf { y -> (450 until 1280).count { x ->
                    val p = pixels[y * bitmap.width + x]
                    val red = (p ushr 16) and 255
                    val blue = p and 255
                    red > 150 && red > blue * 3 / 2
                } }
                report.put("visibleRedPixels", redPixels)
                check(redPixels > 200) { "red notes are absent after the curtain opens" }
                val frameTimes = org.json.JSONArray()
                repeat(5) {
                    val started = System.nanoTime()
                    check(NativeBridge.nativeRenderBitmap(handle, bitmap, bitmap.width, bitmap.height))
                    frameTimes.put((System.nanoTime() - started) / 1_000_000.0)
                }
                report.put("nativeFrameTimesMs", frameTimes)
                val stride = NativeBridge.nativeNoteSpriteFloatCount()
                val sprites = FloatArray(stride * 4096)
                val count = NativeBridge.nativeWriteHardwareSprites(handle, sprites, 1280, 720, false, false, false)
                report.put("spriteCount", count)
                val notes = org.json.JSONArray()
                if (count > 0) for (i in 0 until count) {
                    val p = i * stride
                    if (sprites[p].toInt() == 0) notes.put(org.json.JSONArray((0 until 10).map { sprites[p + it].toDouble() }))
                }
                report.put("noteSprites", notes)
                File(out, "gameplay.png").outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
                check(NativeBridge.nativeRenderLaneOverlayBitmap(handle, bitmap, bitmap.width, bitmap.height, 1280, 720, 0))
                File(out, "lane.png").outputStream().use { check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
                bitmap.recycle()
            } finally { NativeBridge.nativeDestroy(handle) }
            if (arguments.getString("headless") != "true") {
            val audioFile = File(chart.parentFile, "RPG.ogg")
            check(audioFile.isFile)
            val intent = Intent(targetContext, NativeGameActivity::class.java)
                .putExtra(NativeGameActivity.EXTRA_CHART, chart.path)
                .putExtra(NativeGameActivity.EXTRA_SKIN, skin.path)
                .putExtra(NativeGameActivity.EXTRA_AUDIO, audioFile.path)
                .putExtra(NativeGameActivity.EXTRA_COURSE, 5)
                .putExtra(NativeGameActivity.EXTRA_AUTO_PLAY, true)
                .putExtra(NativeGameActivity.EXTRA_TRAINING, false)
                .putExtra("songRoot", File(root, "Songs/Nijiiro2022").path)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            val activity = startActivitySync(intent) as NativeGameActivity
            try {
                val playing = NativeGameActivity::class.java.getDeclaredField("playing").apply { isAccessible = true }
                val deadline = SystemClock.elapsedRealtime() + 60_000
                while (!playing.getBoolean(activity) && !activity.isFinishing && SystemClock.elapsedRealtime() < deadline) {
                    SystemClock.sleep(500)
                }
                check(playing.getBoolean(activity)) { "gameplay did not start" }
                SystemClock.sleep(8000)
                val screenshot = checkNotNull(uiAutomation.takeScreenshot())
                File(out, "activity.png").outputStream().use { check(screenshot.compress(Bitmap.CompressFormat.PNG, 100, it)) }
                screenshot.recycle()
                report.put("activityPlaying", true)
            } finally { runOnMainSync { activity.finish() } }
            }
        }
        report.put("passed", result.isSuccess).put("error", result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(out, "manifest.json").writeText(report.toString(2))
        finish(if (result.isSuccess) -1 else 0, Bundle().apply { putString("stream", report.toString(2)) })
    }
}
