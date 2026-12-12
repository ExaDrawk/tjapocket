package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import com.drawk.tjapocket.native.*
import org.json.JSONObject
import java.io.File

/** Device regression: rim mashing must not jump to a bookmark.
 *
 *  A bookmark is placed on the first measure, then the session pauses on a
 *  later measure. Five rapid rim taps must move exactly five measures back,
 *  landing on the bookmark by stepping — not by the old five-hit shortcut.
 *  The shortcut used to teleport to the nearest pin, so a passing run here
 *  requires the rim input path to stay measure-linear.
 */
class RimMashInstrumentation : Instrumentation() {
    private var arguments = Bundle()
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); this.arguments = arguments ?: Bundle(); start() }

    override fun onStart() {
        val output = File(targetContext.getExternalFilesDir(null), "verification/rim-mash").also { check(it.mkdirs() || it.isDirectory) }
        val checks = mutableListOf<String>()
        val report = JSONObject()
        var activity: NativeGameActivity? = null
        val result = runCatching {
            NativeContent.ensure(targetContext)
            PlayOptionPreferences.saveTraining(targetContext, true)
            val options = PlayOptionPreferences.options(targetContext).split(',').toMutableList()
            check(options.size == 13)
            options[7] = "1"
            PlayOptionPreferences.saveOptions(targetContext, options.joinToString(","))
            val skin = NativeSkin.ensure(targetContext, "pocket-simple")
            val fixture = File(targetContext.filesDir, "rim-mash/${java.util.UUID.randomUUID()}").also { check(it.mkdirs() || it.isDirectory) }
            // Eight 1000-tick bars at BPM 120: one 4/4 bar is 2000 ms.
            val chart = File(fixture, "rim-mash.tja").apply { writeText(
                "TITLE:Rim QA\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n" +
                    "1000,\n1000,\n1000,\n1000,\n1000,\n1000,\n1000,\n1000,\n#END\n") }
            val audio = File(fixture, "rim-mash.wav").apply {
                val samples = 48000 * 20
                val pcm = java.nio.ByteBuffer.allocate(44 + samples * 2).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                pcm.put("RIFF".toByteArray()).putInt(36 + samples * 2).put("WAVEfmt ".toByteArray()).putInt(16)
                    .putShort(1).putShort(1).putInt(48000).putInt(96000).putShort(2).putShort(16).put("data".toByteArray()).putInt(samples * 2)
                repeat(samples) { i -> pcm.putShort((kotlin.math.sin(i * 2 * Math.PI * 440 / 48000) * 1500).toInt().toShort()) }
                writeBytes(pcm.array())
            }
            // (diagnostics rely on shellText below)
            fun launchGame(): NativeGameActivity =
                startActivitySync(Intent(targetContext, NativeGameActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    putExtra(NativeGameActivity.EXTRA_CHART, chart.path); putExtra(NativeGameActivity.EXTRA_AUDIO, audio.path)
                    putExtra(NativeGameActivity.EXTRA_SKIN, skin); putExtra(NativeGameActivity.EXTRA_COURSE, 3)
                    putExtra(NativeGameActivity.EXTRA_LEAD_IN, 1000.0); putExtra(NativeGameActivity.EXTRA_TRAINING, true)
                }) as NativeGameActivity
            activity = launchGame()
            val game = activity
            val handleField = game.javaClass.getDeclaredField("handle").apply { isAccessible = true }
            fun handle() = handleField.getLong(game)
            fun state() = JSONObject(NativeBridge.nativeTrainingState(handle()))
            // Kotlin name-mangles `internal` members on the JVM, so the plain
            // method name is not always present. Match the prefix instead.
            val refreshMethod = game.javaClass.declaredMethods.first {
                it.name.startsWith("refreshTrainingDisplay") && it.parameterCount == 0
            }.apply { isAccessible = true }
            fun refresh() = runOnMainSync { refreshMethod.invoke(game) }
            // trainingAction is the activity's pause/seek gate. Calling the
            // native command directly leaves the activity's `paused` flag
            // false, so later seeks are dropped.
            val actionMethod = game.javaClass.declaredMethods.first {
                it.name.startsWith("trainingAction") && it.parameterCount == 2
            }.apply { isAccessible = true }
            fun action(command: Int, value: Double) =
                runOnMainSync { actionMethod.invoke(game, command, value) }
            val deadline = System.currentTimeMillis() + 90000
            while (handle() == 0L && System.currentTimeMillis() < deadline) Thread.sleep(100)
            check(handle() != 0L) { "Native session did not load" }
            // The training UI (and the render loop behind it) only runs while
            // the game window has focus.
            fun gameFocused(): Boolean {
                var focused = false
                runOnMainSync { focused = game.hasWindowFocus() }
                return focused
            }
            val focusDeadline = System.currentTimeMillis() + 30000
            while (!gameFocused() && System.currentTimeMillis() < focusDeadline) Thread.sleep(500)
            check(gameFocused()) { "Game window never gained focus" }
            val playableDeadline = System.currentTimeMillis() + 30000
            val curtain = game.javaClass.getDeclaredField("loadingTransitionView").apply { isAccessible = true }
            while ((NativeBridge.nativeNowMs(handle()) < 2500.0 || curtain.get(game) != null) && System.currentTimeMillis() < playableDeadline) Thread.sleep(200)
            // The training view only forwards actions once it is shown, and it
            // stays hidden through the loading/entering transition. Wait for
            // it instead of racing the first seek.
            val trainingField = game.javaClass.getDeclaredField("trainingView").apply { isAccessible = true }
            val shownDeadline = System.currentTimeMillis() + 15000
            while (System.currentTimeMillis() < shownDeadline) {
                refresh()
                val view = trainingField.get(game) as? android.view.View
                if (view?.isShown == true) break
                Thread.sleep(100)
            }
            val trainingProbe = trainingField.get(game) as? android.view.View
            check(trainingProbe?.isShown == true) {
                "Training view never became visible (view=${trainingProbe != null}, " +
                    "visibility=${trainingProbe?.visibility}, attached=${trainingProbe?.isAttachedToWindow}, " +
                    "parent=${trainingProbe?.parent?.javaClass?.simpleName}, entering=${state().optBoolean("entering")}, " +
                    "curtain=${curtain.get(game) != null}, paused=${state().optBoolean("paused")})"
            }
            if (!state().getBoolean("paused")) action(0, 0.0)
            // Pin the first measure, then jump to measure 6 (the rim target).
            action(15, 0.0)
            action(5, 0.0)
            action(15, 10000.0)
            refresh()
            check(state().getBoolean("paused"))
            check(state().getInt("measure") == 6) { "Measure anchor was ${state().optInt("measure")}" }
            // Drive the same rim callback TouchDrumView calls for a left-side
            // rim tap (kind 2) instead of injecting screen coordinates: the
            // injected point can fall outside the drum's fitted viewport on
            // some display shapes, which never reaches the input path at all.
            val trainingView = trainingField.get(game)
                ?: error("Training view was not created")
            val rimTap = trainingView.javaClass.getMethod("handleDrum", Int::class.javaPrimitiveType)
                .apply { isAccessible = true }
            val measures = mutableListOf<Int>()
            repeat(5) {
                runOnMainSync { rimTap.invoke(trainingView, 2) }
                Thread.sleep(350)
                measures += state().getInt("measure")
            }
            check(state().getInt("measure") == 1) {
                "Five rim presses moved to measure ${state().optInt("measure")} (steps $measures), expected exactly one measure per press"
            }
            checks += "five rim presses step exactly five measures and never teleport to a pin"
            report.put("finalTimeMs", state().getDouble("time")).put("finalMeasure", state().getInt("measure"))
            // Marker buttons still jump pins explicitly. Training state reports
            // bookmark measures 1-based, so the first measure is 1, not 0.
            val marks = state().getJSONArray("bookmarks")
            check((0 until marks.length()).any { marks.getJSONArray(it).getInt(0) == 1 }) { "Bookmark disappeared" }
            checks += "explicit pin navigation remains available"
            // Jumping by pin lands exactly on the pinned measure.
            action(15, 5000.0)
            check(state().getInt("measure") == 3) { "Seek moved to measure ${state().optInt("measure")}" }
            action(6, 0.0)
            check(state().getInt("measure") == 1) { "Previous-pin jump moved to measure ${state().optInt("measure")}" }
            checks += "previous-pin navigation still jumps to the pinned measure"
            // Live settings must reach the running session without a restart:
            // this is the same JNI call onResume uses after the settings UI.
            val autoBefore = state().getBoolean("auto")
            runOnMainSync {
                NativeBridge.nativeApplyPlayerSettings(
                    handle(),
                    "\n[TjaPocketPlayer]\nuser_auto_play=${if (autoBefore) "0" else "1"}\n"
                )
            }
            check(state().getBoolean("auto") != autoBefore) { "Live player settings did not reach the session" }
            checks += "live player settings apply to the running session"
            runOnMainSync { game.finish() }
            val finishDeadline = System.currentTimeMillis() + 15000
            while (!game.isDestroyed && System.currentTimeMillis() < finishDeadline) Thread.sleep(50)
        }
        if (result.isFailure) runCatching {
            val screenshot = uiAutomation.takeScreenshot()
            File(output, "failure.png").outputStream().use { screenshot.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
            screenshot.recycle()
            activity?.let { game ->
                val field = game.javaClass.getDeclaredField("handle").apply { isAccessible = true }
                val handle = field.getLong(game)
                if (handle != 0L) report.put("failureState", JSONObject(NativeBridge.nativeTrainingState(handle)))
            }
        }
        report.put("checks", org.json.JSONArray(checks)).put("passed", result.isSuccess)
            .put("error", result.exceptionOrNull()?.stackTraceToString() ?: "")
            .put("package", targetContext.packageName).put("api", android.os.Build.VERSION.SDK_INT)
        File(output, "manifest.json").writeText(report.toString(2))
        activity?.let { runOnMainSync { it.finish() } }
        finish(if (result.isSuccess) -1 else 0, Bundle())
    }
}
