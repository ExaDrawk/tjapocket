package com.drawk.tjapocket.native

import android.app.Activity
import android.graphics.Typeface
import android.text.InputType
import android.view.Gravity
import android.view.ViewGroup
import android.widget.ScrollView
import java.io.File
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.util.UUID

/** In-app viewer/editor for small local text files (skin INIs, TXT, JSON). */
internal object NativeTextEditor {
    private const val MAX_BYTES = 8L * 1024 * 1024
    private val utf8 = StandardCharsets.UTF_8
    private val shiftJis: Charset = runCatching { Charset.forName("MS932") }.getOrDefault(utf8)

    private data class Decoded(val text: String, val charset: Charset)

    private fun decode(file: File): Decoded {
        require(file.length() in 0..MAX_BYTES) { "ファイルが大きすぎます" }
        val bytes = file.readBytes()
        if (bytes.size >= 3 && bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() && bytes[2] == 0xBF.toByte()) {
            return Decoded(String(bytes, 3, bytes.size - 3, utf8), utf8)
        }
        if (bytes.size >= 2 && ((bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) ||
                (bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()))) {
            return Decoded(String(bytes, StandardCharsets.UTF_16), StandardCharsets.UTF_16)
        }
        val text = try {
            utf8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes)).toString()
        } catch (_: CharacterCodingException) {
            return Decoded(String(bytes, shiftJis).removePrefix("\uFEFF"), shiftJis)
        }
        return Decoded(text.removePrefix("\uFEFF"), utf8)
    }

    @Suppress("DEPRECATION")
    fun show(activity: Activity, file: File, title: String = file.name, writable: Boolean = true, onSaved: (String) -> Unit = {}) {
        if (!file.isFile) {
            android.widget.Toast.makeText(activity, "ファイルが見つかりません", android.widget.Toast.LENGTH_SHORT).show()
            return
        }
        val decoded = runCatching { decode(file) }.getOrElse {
            android.widget.Toast.makeText(activity, NativeLanguage.error(activity, it), android.widget.Toast.LENGTH_LONG).show()
            return
        }
        val input = NativeChrome.input(activity).apply {
            setText(decoded.text)
            textSize = 13f
            typeface = Typeface.MONOSPACE
            gravity = Gravity.TOP or Gravity.START
            setHorizontallyScrolling(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            contentDescription = NativeLanguage.text(context, "テキスト編集")
            setPadding(NativeChrome.dp(activity, 16), NativeChrome.dp(activity, 8),
                NativeChrome.dp(activity, 16), NativeChrome.dp(activity, 8))
            if (!writable) error = NativeLanguage.text(activity, "保存先への書き込みが許可されていません")
        }
        val scroll = ScrollView(activity).apply {
            addView(input, ViewGroup.LayoutParams(-1, -2))
        }
        val dialog = NativeDialogBuilder(activity)
            .setTitle(title)
            .setView(scroll)
            .setNegativeButton("閉じる", null)
            .setPositiveButton("保存", null)
            .create()
        var initial = decoded.text
        fun closeEditor() {
            if (input.text.toString() == initial) dialog.dismiss()
            else NativeDialogBuilder(activity)
                .setMessage("変更を破棄しますか？")
                .setNegativeButton("戻る", null)
                .setPositiveButton("破棄") { _, _ -> dialog.dismiss() }
                .show()
        }
        dialog.setOnShowListener {
            dialog.window?.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
            dialog.getButton(android.app.AlertDialog.BUTTON_NEGATIVE).setOnClickListener { closeEditor() }
            dialog.getButton(android.app.AlertDialog.BUTTON_POSITIVE).apply {
                isEnabled = writable
                setOnClickListener {
                    val text = input.text.toString()
                    if (text == initial) { dialog.dismiss(); return@setOnClickListener }
                    if ('\uFFFD' in text || '\u0000' in text) {
                        input.error = NativeLanguage.text(activity, "文字コードを確認してください")
                        return@setOnClickListener
                    }
                    runCatching {
                        val output = text.toByteArray(decoded.charset)
                        require(output.size <= MAX_BYTES) { "ファイルが大きすぎます" }
                        val backup = File(NativeStorageGate.require(activity), ".edits/${UUID.randomUUID()}")
                            .also { check(it.mkdirs()) }
                        File(backup, file.name).writeBytes(file.readBytes())
                        File(backup, ".recovery.json").writeText(
                            org.json.JSONObject().put("path", file.path).put("encoding", decoded.charset.name()).toString()
                        )
                        NativeAtomicWrite.write(file, output)
                        initial = text
                        onSaved(text)
                        dialog.dismiss()
                    }.onFailure { input.error = NativeLanguage.error(activity, it) }
                }
            }
        }
        dialog.show()
    }
}
