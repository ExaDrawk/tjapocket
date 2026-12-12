package com.drawk.tjapocket

import android.app.Instrumentation
import android.content.Intent
import android.os.Bundle
import android.view.accessibility.AccessibilityNodeInfo
import com.drawk.tjapocket.native.*
import org.json.JSONObject
import java.io.File

/** Device regression: SkinConfig.ini editing from settings and file management. */
class SkinConfigInstrumentation : Instrumentation() {
    private var arguments = Bundle()
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments); this.arguments = arguments ?: Bundle(); start() }

    override fun onStart() {
        val output = File(targetContext.getExternalFilesDir(null), "verification/skin-config")
            .also { check(it.mkdirs() || it.isDirectory) }
        val checks = mutableListOf<String>()
        val report = JSONObject()
        var settings: NativeSettingsActivity? = null
        var songs: NativeSongsActivity? = null
        val result = runCatching {
            val activeDir = File(NativeSkin.ensure(targetContext))
            val config = File(activeDir, "SkinConfig.ini")
            check(config.isFile) { "active SkinConfig.ini missing" }
            val original = config.readBytes()
            fun nodes(node: AccessibilityNodeInfo?): List<AccessibilityNodeInfo> =
                if (node == null) emptyList() else listOf(node) +
                    (0 until node.childCount).flatMap { nodes(node.getChild(it)) }
            fun waitForEditor(label: String): AccessibilityNodeInfo {
                val deadline = System.currentTimeMillis() + 25000
                var field: AccessibilityNodeInfo? = null
                while (System.currentTimeMillis() < deadline && field == null) {
                    field = nodes(uiAutomation.rootInActiveWindow).firstOrNull {
                        it.className?.toString() == "android.widget.EditText" && it.isEditable
                    }
                    if (field == null) Thread.sleep(200)
                }
                check(field != null) { "$label editor did not open" }
                return field
            }
            fun saveEditor(field: AccessibilityNodeInfo, marker: String) {
                val edited = field.text.toString() + "\n; $marker\n"
                check(field.performAction(
                    AccessibilityNodeInfo.ACTION_SET_TEXT,
                    Bundle().apply {
                        putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, edited)
                    }
                )) { "could not replace editor text" }
                val save = nodes(uiAutomation.rootInActiveWindow).firstOrNull {
                    it.text?.toString() in listOf("保存", "Save") && it.isClickable
                }
                check(save != null) { "save button missing" }
                check(save.performAction(AccessibilityNodeInfo.ACTION_CLICK)) { "save click failed" }
                val deadline = System.currentTimeMillis() + 10000
                while (System.currentTimeMillis() < deadline && !config.readText().contains(marker)) Thread.sleep(100)
                check(config.readText().contains(marker)) { "SkinConfig.ini was not saved" }
            }
            try {
                settings = startActivitySync(
                    Intent(targetContext, NativeSettingsActivity::class.java)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                ) as NativeSettingsActivity
                runOnMainSync {
                    settings.javaClass.getDeclaredMethod("editSkinConfig")
                        .apply { isAccessible = true }.invoke(settings)
                }
                saveEditor(waitForEditor("SkinConfig.ini"), "qa-settings-edit")
                checks += "SkinConfig.ini opened in the in-app editor and saved"
                runOnMainSync { settings.finish() }

                songs = startActivitySync(
                    Intent(targetContext, NativeSongsActivity::class.java)
                        .putExtra("kind", "System")
                        .putExtra("view", "files")
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                ) as NativeSongsActivity
                runOnMainSync {
                    songs.javaClass.getDeclaredMethod("showEntryActions", File::class.java)
                        .apply { isAccessible = true }.invoke(songs, config)
                }
                val menuDeadline = System.currentTimeMillis() + 15000
                var edit: AccessibilityNodeInfo? = null
                while (System.currentTimeMillis() < menuDeadline && edit == null) {
                    edit = nodes(uiAutomation.rootInActiveWindow).firstOrNull {
                        it.text?.toString() in listOf("編集", "Edit") && it.isClickable
                    }
                    if (edit == null) Thread.sleep(200)
                }
                check(edit != null) { "file manager did not offer text editing" }
                check(edit.performAction(AccessibilityNodeInfo.ACTION_CLICK)) { "file manager edit click failed" }
                saveEditor(waitForEditor("file manager text"), "qa-file-manager-edit")
                checks += "file management edits local text files in-app"
            } finally {
                runCatching { config.writeBytes(original) }
                runCatching { runOnMainSync { songs?.finish() } }
                runCatching { runOnMainSync { settings?.finish() } }
            }
        }
        if (result.isFailure) runCatching {
            val screenshot = uiAutomation.takeScreenshot()
            File(output, "failure.png").outputStream().use {
                screenshot.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
            }
            screenshot.recycle()
        }
        report.put("checks", org.json.JSONArray(checks))
            .put("passed", result.isSuccess)
            .put("error", result.exceptionOrNull()?.stackTraceToString() ?: "")
            .put("package", targetContext.packageName)
            .put("api", android.os.Build.VERSION.SDK_INT)
        File(output, "manifest.json").writeText(report.toString(2))
        finish(if (result.isSuccess) -1 else 0, Bundle())
    }
}
