package com.drawk.tjapocket.native

import java.io.File
import java.io.IOException

/**
 * 保存先の失敗の扱いの判断本体。Android に依存しないので単体テストで確かめる。
 * 準備に失敗してから次に成功するまでを一続きの失敗とみなし、原因はその間に一度だけ記録する。
 */
internal class NativeStorageGateCore(private val log: (message: String, cause: Throwable) -> Unit) {
    private val lock = Any()
    private var failing = false

    /** 保存先を用意して root を返す。失敗は [NativeStorageUnavailable] として投げる。 */
    fun require(prepare: () -> File): File {
        val root = try {
            prepare()
        } catch (error: Exception) {
            report(error)
            throw error as? NativeStorageUnavailable ?: NativeStorageUnavailable(error)
        }
        synchronized(lock) { failing = false }
        return root
    }

    /** 読み取り専用の参照。保存先の失敗なら [fallback]。保存先以外の例外は投げ直す。 */
    fun <T> optional(fallback: T, block: () -> T): T = try {
        block()
    } catch (error: Exception) {
        if (!isStorageFailure(error)) throw error
        report(error)
        fallback
    }

    /** 操作。保存先の失敗なら記録して true を返す。保存先以外の例外は投げ直す。 */
    fun operation(block: () -> Unit): Boolean = try {
        block()
        false
    } catch (error: Exception) {
        if (!isStorageFailure(error)) throw error
        report(error)
        true
    }

    /** 保存先の失敗を記録する。同じ一続きの失敗では一度だけ。 */
    fun report(error: Exception) {
        val first = synchronized(lock) {
            val wasFailing = failing
            failing = true
            !wasFailing
        }
        if (first) log(MESSAGE, error)
    }

    companion object {
        const val MESSAGE = "Content storage is unavailable"

        /** 保存先への書き込み・作成の失敗。これ以外（入力の不正など）は保存先の失敗として扱わない。 */
        fun isStorageFailure(error: Exception): Boolean = error is IOException || error is IllegalStateException
    }
}
