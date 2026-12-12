package com.drawk.tjapocket.native

import android.util.AtomicFile
import android.util.Log
import java.io.File
import java.io.IOException

/**
 * 保存先（外部領域を含む）へ書く唯一の経路。失敗時は以前のファイルを残し、例外は発生源から投げる。
 */
internal object NativeAtomicWrite {
    fun write(file: File, bytes: ByteArray) {
        val atomic = AtomicFile(file)
        val stream = try {
            atomic.startWrite()
        } catch (error: IOException) {
            // startWrite は開く前に現在のファイルをバックアップへ退避する。開けなかった場合は元に戻す。
            runCatching { atomic.openRead().close() }
            throw error
        }
        try {
            stream.write(bytes)
            atomic.finishWrite(stream)
        } catch (error: Exception) {
            atomic.failWrite(stream)
            throw error
        }
    }
}

/** 起動を止めない派生データの書き込み失敗を、原因つきでログに残すための共有の通知先。 */
internal object NativeStorage {
    val notice = NativeStorageNotice { message, cause -> Log.e("TjaStorage", message, cause) }
}

/** 曲一覧を開くための保存先（フォルダ・初期データ）を用意できなかったこと。 */
internal class NativeStorageUnavailable(cause: Exception) : IOException("Content storage is unavailable", cause)
