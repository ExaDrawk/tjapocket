package com.drawk.tjapocket.native

/**
 * 派生データの書き込み失敗を扱う。失敗は原因つきで [log] に残し、呼び出し元へは例外を投げない。
 * 利用者へ見せる案内は [take] で取り出すまで保持する（次の選曲画面で表示する）。
 */
internal class NativeStorageNotice(private val log: (message: String, cause: Throwable) -> Unit) {
    private var pending: String? = null

    /** 書き込みを試す。成功なら true、失敗なら原因を記録して false を返す。 */
    fun attempt(what: String, advice: String, write: () -> Unit): Boolean = try {
        write()
        true
    } catch (error: Exception) {
        log("Cannot save $what", error)
        synchronized(this) { pending = advice }
        false
    }

    /** 保留中の案内を一度だけ取り出す。 */
    @Synchronized fun take(): String? = pending.also { pending = null }
}
