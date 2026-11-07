package com.drawk.tjapocket.native

import android.app.AlertDialog
import android.content.Context
import android.text.InputType

/** One setting and one editor for both the main settings and practice settings. */
internal object NativeFixedScroll {
    fun label(context: Context): String {
        val bpm=NativePlayerPreferences.fixedBpm(context)
        val scroll=NativePlayerPreferences.trainingFixedScroll(context)
        return when { bpm>0 -> "${format(bpm)} BPM"; scroll>0 -> "× ${format(scroll)}"; else -> NativeLanguage.text(context,"しない") }
    }

    fun format(value: Float): String = if(value%1f==0f) value.toInt().toString() else value.toString()

    fun choose(context: Context, baseBpm: Float? = null, changed: (Float, Float)->Unit) {
        fun save(bpm: Float, scroll: Float) {
            NativePlayerPreferences.saveFixedScrollMode(context,bpm,scroll)
            changed(bpm,scroll)
        }
        fun input(bpm: Boolean) {
            val field=NativeChrome.input(context).apply {
                inputType=InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
                val current=if(bpm) baseBpm?.takeIf {it.isFinite() && it in 1f..2000f} ?: NativePlayerPreferences.fixedBpm(context) else NativePlayerPreferences.trainingFixedScroll(context)
                setText(if(current>0f) format(current) else if(bpm) "120" else "1.0")
                selectAll(); hint=if(bpm) "1–2000 BPM" else "0.1–200"
            }
            val dialog=NativeDialogBuilder(context).setTitle(if(bpm) "BPM固定" else "スクロール倍率固定")
                .setView(field).setNegativeButton("戻る",null).setPositiveButton("保存",null).create()
            dialog.setOnShowListener { dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val value=field.text.toString().toDoubleOrNull()
                if(value==null || !value.isFinite() || if(bpm) value !in 1.0..2000.0 else value !in 0.1..200.0) {
                    field.error=if(bpm) "1–2000 BPM" else "0.1–200"; return@setOnClickListener
                }
                save(if(bpm) value.toFloat() else 0f,if(bpm) 0f else value.toFloat());dialog.dismiss()
            } }
            dialog.show()
        }
        NativeDialogBuilder(context).setTitle("見た目速度固定")
            .setItems(arrayOf("しない","BPM固定","スクロール倍率固定")) { _, which ->
                if(which==0) save(0f,0f) else input(which==1)
            }.setNegativeButton("戻る",null).show()
    }
}
