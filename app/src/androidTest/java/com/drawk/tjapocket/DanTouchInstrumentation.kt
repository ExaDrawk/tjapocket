package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.os.SystemClock
import android.view.MotionEvent
import com.drawk.tjapocket.native.NativeBridge
import com.drawk.tjapocket.native.NativeGameActivity
import com.drawk.tjapocket.native.NativePlayerPreferences
import com.drawk.tjapocket.native.PlayOptionPreferences
import java.io.File
import org.json.JSONObject

/**
 * Real Android touch input on a dan chart. The chart is started as an
 * Activity, then ordinary MotionEvents are injected at the touch drum while
 * the audio clock drives the schedule. No autoplay and no native tap bypass.
 */
class DanTouchInstrumentation : Instrumentation() {
    private var arguments = Bundle()
    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        this.arguments = arguments ?: Bundle()
        start()
    }

    override fun onStart() {
        val root = checkNotNull(targetContext.getExternalFilesDir(null))
        val chart = File(arguments.getString("chart") ?: File(root, "Songs/QA_ShortDan/QA_ShortDan.tja").path)
        val skin = File(root, "System/OpenWorldLatest-QA")
        val out = File(targetContext.filesDir, "dan-touch-proof").apply { mkdirs() }
        val report = JSONObject()
            .put("device", android.os.Build.MODEL)
            .put("api", android.os.Build.VERSION.SDK_INT)
            .put("chart", chart.path)
            .put("autoPlay", false)
        val result = runCatching {
            check(chart.isFile)
            val audio = File(chart.parentFile, "RPG.ogg").takeIf { it.isFile }
            val intent = android.content.Intent(targetContext, NativeGameActivity::class.java)
                .putExtra(NativeGameActivity.EXTRA_CHART, chart.path)
                .putExtra(NativeGameActivity.EXTRA_SKIN, skin.path)
                .putExtra(NativeGameActivity.EXTRA_COURSE, 5)
                .putExtra(NativeGameActivity.EXTRA_COURSE_LEVEL, 1)
                .putExtra(NativeGameActivity.EXTRA_AUTO_PLAY, false)
                .putExtra(NativeGameActivity.EXTRA_TRAINING, false)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
            audio?.let { intent.putExtra(NativeGameActivity.EXTRA_AUDIO, it.path) }
            val activity = startActivitySync(intent) as NativeGameActivity
            try {
                val handleField = NativeGameActivity::class.java.getDeclaredField("handle").apply { isAccessible = true }
                val drumField = NativeGameActivity::class.java.getDeclaredField("touchDrum").apply { isAccessible = true }
                val deadline = SystemClock.elapsedRealtime() + 30_000
                while (SystemClock.elapsedRealtime() < deadline &&
                    (handleField.getLong(activity) == 0L ||
                        NativeBridge.nativeInputScheduleCount(handleField.getLong(activity)) == 0)
                ) {
                    SystemClock.sleep(50)
                }
                val handle = handleField.getLong(activity)
                check(handle != 0L) { "gameplay session did not start" }
                val count = NativeBridge.nativeInputScheduleCount(handle)
                val schedule = FloatArray(count * 2)
                check(NativeBridge.nativeInputSchedule(handle, schedule) == count)
                report.put("scheduledTaps", count)
                val drum = checkNotNull(drumField.get(activity)) as android.view.View
                val loc = IntArray(2)
                drum.getLocationOnScreen(loc)
                val w = drum.width.toFloat()
                val h = drum.height.toFloat()
                report.put("drum", JSONObject().put("x", loc[0]).put("y", loc[1]).put("w", w).put("h", h))
                var sent = 0
                val startWall = SystemClock.elapsedRealtime()
                for (index in 0 until count) {
                    val songMs = schedule[index * 2]
                    while (NativeBridge.nativeNowMs(handle) + 4.0 < songMs &&
                        SystemClock.elapsedRealtime() - startWall < 900_000
                    ) {
                        SystemClock.sleep(1)
                    }
                    if (NativeBridge.nativeNowMs(handle) > songMs + 120.0) continue
                    val kind = schedule[index * 2 + 1].toInt()
                    val localX = when (kind) {
                        0, 1 -> w / 2f
                        2 -> w * 0.29f
                        else -> w * 0.71f
                    }
                    val screenX = loc[0] + localX
                    val screenY = loc[1] + h * 0.65f
                    val downTime = SystemClock.uptimeMillis()
                    val down = MotionEvent.obtain(downTime, downTime, MotionEvent.ACTION_DOWN, screenX, screenY, 0)
                    val up = MotionEvent.obtain(downTime, downTime + 8, MotionEvent.ACTION_UP, screenX, screenY, 0)
                    try {
                        uiAutomation.injectInputEvent(down, true)
                        uiAutomation.injectInputEvent(up, true)
                    } finally {
                        down.recycle()
                        up.recycle()
                    }
                    sent++
                }
                report.put("sentTaps", sent)
                // Let the last notes judge and the medley finish.
                SystemClock.sleep(1500)
                val values = LongArray(21)
                NativeBridge.nativeResult(handle, values)
                report.put("score", values[0])
                report.put("perfect", values[1])
                report.put("good", values[2])
                report.put("bad", values[3])
                report.put("rollHits", values[4])
                report.put("cleared", values[9])
                report.put("totalNotes", values[10])
                report.put("failedSegment", values[14])
                report.put("examInfo", NativeBridge.nativeDanExamInfo(handle))
                report.put("overallStatus", values[19])
                check(values[1] + values[2] > 0) { "touch input produced no judged notes" }
                check(values[3] == 0L) { "touch input produced bad judgements" }
                check(values[19] >= 2) { "touch dan did not pass: ${values[19]}" }
                val shot = uiAutomation.takeScreenshot()
                if (shot != null) {
                    File(out, "touch-result.png").outputStream().use {
                        shot.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
                    }
                    shot.recycle()
                }
            } finally {
                runOnMainSync { activity.finish() }
            }
        }
        report.put("passed", result.isSuccess)
        report.put("error", result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(out, "manifest.json").writeText(report.toString(2))
        finish(if (result.isSuccess) -1 else 0, Bundle().apply { putString("stream", report.toString(2)) })
    }
}
