package com.drawk.tjapocket.native

import android.app.Activity
import android.content.Context
import android.util.Log
import android.widget.Toast
import java.io.File

/**
 * 保存先（コンテンツ領域）に触るすべての入口。準備・読み取り・操作・画面の起動はここを通り、
 * 失敗時の記録、利用者への案内、画面を閉じるか続けるかを、ここだけで決める。
 */
internal object NativeStorageGate {
    /** 保存先が使えないとき、画面が続けられるか。 */
    enum class Policy {
        /** 保存先がなければ成り立たない画面。案内を出し、再試行か閉じるかを選ばせる。 */
        CLOSE,

        /** 保存先以外を扱える画面。案内を出し、保存先の項目だけ使えない状態で続ける。 */
        CONTINUE,
    }

    /** 利用者へ見せる案内（[NativeLanguage] の訳を使う）。 */
    const val CLOSE_MESSAGE = "保存先を準備できないため、この画面を開けません。アクセス権と空き容量を確認してから、再試行してください"
    const val CONTINUE_MESSAGE = "保存先を準備できないため、フォルダ・スキン・キャラクターの設定は変えられません。空き容量を確認してから、アプリを再起動してください"
    const val ACTION_MESSAGE = "保存先に書き込めないため、この操作はできませんでした。アクセス権と空き容量を確認してください"
    const val SECTION_MESSAGE = "保存先が使えないため、表示できません"

    internal val core = NativeStorageGateCore { message, cause -> Log.e("TjaStorage", message, cause) }

    /** 保存先を用意して root を返す。失敗は [NativeStorageUnavailable]。 */
    fun require(context: Context): File = core.require { NativeContent.ensure(context) }

    /** 読み取り専用の参照。保存先が使えなければ [fallback] を返す（案内は出さない）。 */
    fun <T> optional(fallback: T, block: () -> T): T = core.optional(fallback, block)

    /**
     * 画面の入口。保存先を用意してから [block] を実行する。保存先が使えなければ案内を出し、
     * [Policy.CLOSE] の画面は再試行か閉じるかを選ばせる。null は、その画面が続けられないことを表す。
     */
    fun <T> screen(activity: Activity, policy: Policy, block: (File) -> T): T? = try {
        block(require(activity))
    } catch (error: Exception) {
        if (!NativeStorageGateCore.isStorageFailure(error)) throw error
        core.report(error)
        present(activity, policy)
        null
    }

    /**
     * 利用者の操作による処理。保存先が使えなければ案内を出す。inline なので、ブロック内の return は
     * 呼び出し元の関数から戻る（操作を途中で止める書き方ができる）。
     */
    inline fun action(activity: Activity, block: () -> Unit) {
        try {
            block()
        } catch (error: Exception) {
            if (!NativeStorageGateCore.isStorageFailure(error)) throw error
            core.report(error)
            notifyUnavailable(activity)
        }
    }

    /** 保存先が使えないことを伝える。[optional] の結果を見て操作を止めるときに使う。 */
    fun notifyUnavailable(activity: Activity) {
        if (!activity.isFinishing) {
            Toast.makeText(activity, NativeLanguage.text(activity, ACTION_MESSAGE), Toast.LENGTH_LONG).show()
        }
    }

    private fun present(activity: Activity, policy: Policy) {
        if (activity.isFinishing) return
        when (policy) {
            Policy.CLOSE -> NativeDialogBuilder(activity)
                .setMessage(CLOSE_MESSAGE)
                .setPositiveButton("再試行") { _, _ -> activity.recreate() }
                .setNegativeButton("閉じる") { _, _ -> activity.finish() }
                .setOnCancelListener { activity.finish() }
                .show()
            Policy.CONTINUE -> Toast.makeText(activity, NativeLanguage.text(activity, CONTINUE_MESSAGE), Toast.LENGTH_LONG).show()
        }
    }
}
