package com.drawk.tjapocket.native

import android.app.AlertDialog
import android.content.Context
import android.content.DialogInterface

/** Dialog chrome uses the same catalog as labels and the Rust menus. */
internal class NativeDialogBuilder(private val owner: Context,
    theme: Int = android.R.style.Theme_Material_Light_Dialog_Alert) : AlertDialog.Builder(owner, theme) {
    private fun tr(value: CharSequence?) = value?.let { NativeLanguage.text(owner,it.toString()) }
    override fun setTitle(title: CharSequence?): AlertDialog.Builder = super.setTitle(tr(title))
    override fun setMessage(message: CharSequence?): AlertDialog.Builder = super.setMessage(tr(message))
    override fun setPositiveButton(text: CharSequence?, listener: DialogInterface.OnClickListener?): AlertDialog.Builder =
        super.setPositiveButton(tr(text),listener)
    override fun setNegativeButton(text: CharSequence?, listener: DialogInterface.OnClickListener?): AlertDialog.Builder =
        super.setNegativeButton(tr(text),listener)
    override fun setNeutralButton(text: CharSequence?, listener: DialogInterface.OnClickListener?): AlertDialog.Builder =
        super.setNeutralButton(tr(text),listener)
    override fun setItems(items: Array<out CharSequence>?, listener: DialogInterface.OnClickListener?): AlertDialog.Builder =
        super.setItems(items?.map { tr(it)!! }?.toTypedArray(),listener)
    override fun setSingleChoiceItems(items: Array<out CharSequence>?, checked: Int, listener: DialogInterface.OnClickListener?): AlertDialog.Builder =
        super.setSingleChoiceItems(items?.map { tr(it)!! }?.toTypedArray(),checked,listener)
}
