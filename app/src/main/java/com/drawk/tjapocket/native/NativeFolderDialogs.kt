package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Intent
import androidx.core.net.toUri

internal object NativeFolderDialogs {
    private fun folderActions(activity: Activity, title: String) = NativeDialogBuilder(activity).setCustomTitle(
        NativeChrome.label(activity, NativeLanguage.text(activity,title)+"\n"+NativeLanguage.text(activity,"登録解除しても元のファイルは残ります"),14f,NativeChrome.INK)
            .apply { setPadding(NativeChrome.dp(activity,24),NativeChrome.dp(activity,16),NativeChrome.dp(activity,24),NativeChrome.dp(activity,12)) })
    fun show(activity: Activity, kind: String, pick: (Intent) -> Unit, work: ((android.content.Context) -> Unit) -> Unit) {
        val root = NativeStorageGate.screen(activity, NativeStorageGate.Policy.CONTINUE) { it } ?: return
        with(activity) {
        val defaultEnabled = NativeFolderSources.defaultEnabled(root, kind)
        val sources = NativeFolderSources.sources(root, kind)
        val rows = (if (defaultEnabled) listOf(NativeLanguage.text(this,"標準")+"\n${NativeFolderSources.directory(root, kind).path}") else emptyList()) +
            sources.map { "${it.name}\n${it.uri.toUri().let { uri -> runCatching { android.provider.DocumentsContract.getTreeDocumentId(uri) }.getOrDefault(uri.toString()) }}" }
        val dialog = NativeDialogBuilder(this).setTitle(NativeFolderSources.kinds.getValue(kind))
            .setItems(rows.toTypedArray()) { _, index ->
                if (defaultEnabled && index == 0) {
                    folderActions(this,"標準フォルダ").setItems(arrayOf("登録を解除")) { _, _ ->
                        work { NativeFolderSources.setDefault(NativeContent.root(it), kind, false) }
                    }.setNegativeButton("戻る", null).show()
                } else {
                    val source = sources[index - if (defaultEnabled) 1 else 0]
                    folderActions(this,source.name).setItems(arrayOf("再読み込み", "登録を解除")) { _, action ->
                        work { context ->
                            if (action == 0) NativeFolderSources.refresh(context, source)
                            else NativeFolderSources.remove(context, source)
                        }
                    }.setNegativeButton("戻る", null).show()
                }
            }.setPositiveButton("追加") { _, _ ->
                pick(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION))
            }.setNegativeButton("戻る", null)
        if (!defaultEnabled) dialog.setNeutralButton("標準フォルダを追加") { _, _ ->
            work { NativeFolderSources.setDefault(NativeContent.root(it), kind, true) }
        }
            dialog.show()
        }
    }

}
