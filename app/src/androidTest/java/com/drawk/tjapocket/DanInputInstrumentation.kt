package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.os.SystemClock
import com.drawk.tjapocket.native.NativeBridge
import com.drawk.tjapocket.native.NativePlayerPreferences
import com.drawk.tjapocket.native.PlayOptionPreferences
import java.io.File
import org.json.JSONObject

/**
 * Plays a dan chart through ordinary input events (nativeTapAtSongTime), not
 * autoplay. The schedule comes from the live branch's pending notes; rolls and
 * balloons receive repeated taps. This exercises judgement, combo, gauge,
 * medley transitions and the result API on the device.
 */
class DanInputInstrumentation : Instrumentation() {
    private var arguments = Bundle()
    override fun onCreate(arguments: Bundle?) {
        super.onCreate(arguments)
        this.arguments = arguments ?: Bundle()
        start()
    }

    override fun onStart() {
        val out = File(targetContext.filesDir, "dan-input-proof").apply { mkdirs() }
        val root = checkNotNull(targetContext.getExternalFilesDir(null))
        val skin = File(root, "System/OpenWorldLatest-QA")
        val chart = File(arguments.getString("chart") ?: File(root, "Songs/Nijiiro2022/0 Blue/1/初段.tja").path)
        val report = JSONObject()
            .put("device", android.os.Build.MODEL)
            .put("api", android.os.Build.VERSION.SDK_INT)
            .put("skin", skin.path)
            .put("chart", chart.path)
            .put("autoPlay", false)
        val result = runCatching {
            if (!chart.isFile || !skin.resolve("SkinConfig.ini").isFile) {
                report.put("skipped", true).put("reason", "required skin/chart not bundled")
                return@runCatching
            }
            val audio = File(chart.parentFile, "RPG.ogg").takeIf { it.isFile }?.readBytes() ?: ByteArray(0)
            val options = PlayOptionPreferences.options(targetContext, false)
            report.put("options", options)
            val handle = NativeBridge.nativeCreateSession(
                chart.readBytes(),
                NativePlayerPreferences.layoutSettings(targetContext),
                audio,
                ByteArray(0),
                ByteArray(0),
                skin.path,
                false,
                0.0,
                5,
                options,
                48000,
            )
            check(handle != 0L) { "native session did not start" }
            try {
                val scheduleCount = NativeBridge.nativeInputScheduleCount(handle)
                val schedule = FloatArray(scheduleCount * 2)
                val filled = NativeBridge.nativeInputSchedule(handle, schedule)
                check(filled == scheduleCount) { "schedule $filled/$scheduleCount" }
                report.put("scheduledTaps", scheduleCount)
                val sampleRate = 48000
                val pcm = ShortArray(4800) // 50 ms, stereo
                var playedFrames = 0L
                var event = 0
                val lastScheduleMs = if (scheduleCount > 0) schedule[(scheduleCount - 1) * 2] else 0f
                var taps = 0
                var perfect = 0
                var good = 0
                var bad = 0
                var none = 0
                val started = SystemClock.elapsedRealtime()
                while (!NativeBridge.nativeEndSeen(handle) &&
                    playedFrames < sampleRate.toLong() * 900L
                ) {
                    NativeBridge.nativeReportPlayed(handle, playedFrames)
                    val nowMs = playedFrames * 1000.0 / sampleRate
                    while (event < scheduleCount &&
                        schedule[event * 2] <= nowMs
                    ) {
                        val judge = NativeBridge.nativeTapAtSongTime(
                            handle,
                            schedule[event * 2 + 1].toInt(),
                            schedule[event * 2].toLong(),
                        )
                        when (judge) {
                            2 -> perfect++
                            1 -> good++
                            0 -> bad++
                            else -> none++
                        }
                        taps++
                        event++
                    }
                    NativeBridge.nativeFill(handle, pcm)
                    playedFrames += 2400
                    if (event >= scheduleCount &&
                        playedFrames * 1000.0 / sampleRate > lastScheduleMs + 2000.0
                    ) {
                        break
                    }
                }
                val elapsedMs = SystemClock.elapsedRealtime() - started
                report.put("taps", taps)
                report.put("perfectTaps", perfect)
                report.put("goodTaps", good)
                report.put("badTaps", bad)
                report.put("unmatchedTaps", none)
                report.put("elapsedMs", elapsedMs)
                report.put("endSeen", NativeBridge.nativeEndSeen(handle))
                report.put("nowMs", NativeBridge.nativeNowMs(handle))
                report.put("examInfo", NativeBridge.nativeDanExamInfo(handle))
                val values = LongArray(21)
                NativeBridge.nativeResult(handle, values)
                report.put("score", values[0])
                report.put("perfect", values[1])
                report.put("good", values[2])
                report.put("bad", values[3])
                report.put("rollHits", values[4])
                report.put("maxCombo", values[7])
                report.put("gauge", Double.fromBits(values[8]))
                report.put("cleared", values[9])
                report.put("totalNotes", values[10])
                report.put("fullCombo", values[12])
                report.put("allPerfect", values[13])
                report.put("failedSegment", values[14])
                report.put("examCount", values[18])
                report.put("overallStatus", values[19])
                check(values[9] == 1L) { "clear flag is false" }
                check(values[19] >= 2) { "dan did not pass: status=${values[19]}" }
                check(values[14] < 0) { "dan recorded a failed segment" }
                check(values[1] == values[10]) { "not every note was perfect: ${values[1]}/${values[10]}" }
                check(values[3] == 0L) { "unexpected bad count: ${values[3]}" }
                val bitmap = android.graphics.Bitmap.createBitmap(1280, 720, android.graphics.Bitmap.Config.ARGB_8888)
                NativeBridge.nativeRenderBitmap(handle, bitmap, bitmap.width, bitmap.height)
                File(out, "dan-input-result.png").outputStream().use {
                    bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
                }
                bitmap.recycle()
            } finally {
                NativeBridge.nativeDestroy(handle)
            }
        }
        report.put("passed", result.isSuccess)
        report.put("error", result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(out, "manifest.json").writeText(report.toString(2))
        finish(if (result.isSuccess) -1 else 0, Bundle().apply { putString("stream", report.toString(2)) })
    }
}
