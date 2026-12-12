package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.graphics.Color
import android.graphics.Typeface
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.Window
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import java.io.FileNotFoundException

internal data class LicenseDocument(val assetPath: String, val title: String)

internal fun parseLicenseManifest(text: String): List<LicenseDocument> =
    text.lineSequence().filter { it.isNotBlank() }.map { line ->
        val fields = line.split('\t')
        require(fields.size == 2 && fields[0].isNotBlank() && fields[1].isNotBlank() &&
            !fields[0].startsWith('/') && !fields[0].contains('\\') && fields[0].none { it.code < 32 }) {
            "Invalid license manifest entry"
        }
        LicenseDocument(fields[0], fields[1])
    }.toList()

/**
 * The settings screen opens this list. Documents come from the APK's own assets
 * so the notice set is readable with no network and without a running session.
 */
internal object NativeLicenseCatalog {
    private const val MANIFEST = "licenses/manifest.tsv"

    fun documents(context: android.content.Context): List<LicenseDocument> =
        context.assets.open(MANIFEST).bufferedReader().use { parseLicenseManifest(it.readText()) }

    fun read(context: android.content.Context, assetPath: String): String =
        try {
            context.assets.open(assetPath).bufferedReader().use { it.readText() }
        } catch (_: FileNotFoundException) {
            NativeLanguage.text(context,"このドキュメントを読み込めませんでした")
        }
}

class NativeLicensesActivity : Activity() {
    private var systemBackCallback: android.window.OnBackInvokedCallback? = null
    private val bodyFont: Typeface by lazy { NativeChrome.font(this) }

    override fun attachBaseContext(base: android.content.Context) = super.attachBaseContext(NativeLanguage.wrap(base))

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NativeWindow.configureNoActivityTransitions(this)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback = android.window.OnBackInvokedCallback { close() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, systemBackCallback!!)
        }
        val documents = runCatching { NativeLicenseCatalog.documents(this) }.getOrElse { emptyList() }
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(24), dp(8), dp(24), dp(12))
            addView(LinearLayout(this@NativeLicensesActivity).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(label("‹", 28f, ink).apply {
                    gravity = Gravity.CENTER
                    background = NativeChrome.interactive(this@NativeLicensesActivity, Color.WHITE, 14)
                    contentDescription = "戻る"
                    isFocusable = true
                    setOnClickListener { close() }
                }, LinearLayout.LayoutParams(dp(40), dp(40)))
                addView(label("オープンソースライセンス", 24f, ink).apply {
                    typeface = Typeface.create("sans-serif-rounded", Typeface.BOLD)
                    setPadding(dp(14), 0, 0, 0)
                }, LinearLayout.LayoutParams(0, -2, 1f))
            }, matchWidth())
            addView(label("このアプリに含まれる第三者のソフトウェアと素材の条件です。表示に通信は使いません。", 11f, muted)
                .apply { setPadding(dp(4), dp(6), dp(4), dp(10)) }, matchWidth())
            addView(section("第三者ソフトウェアとライセンス").apply {
                if (documents.isEmpty()) {
                    addView(label("ライセンス情報を読み込めませんでした", 13f, muted)
                        .apply { setPadding(dp(16), dp(8), dp(16), dp(14)) }, matchWidth())
                }
                documents.forEachIndexed { index, document ->
                    if (index > 0) divider(this)
                    addView(row(document))
                }
            }, matchWidth().apply { topMargin = dp(12) })
            addView(label("TJA Pocket 本体は独自の条件で配布しており、上記の第三者ライセンスは\n本アプリの再配布・改変を許諾するものではありません。", 11f, muted)
                .apply { setPadding(dp(4), dp(10), dp(4), dp(4)) }, matchWidth())
        }
        val scroll = ScrollView(this).apply {
            isFillViewport = true
            clipToPadding = false
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(content)
        }
        setContentView(NativeMenuDrum.install(this, FrameLayout(this).apply {
            setBackgroundColor(NativeChrome.BACKGROUND)
            addView(scroll, FrameLayout.LayoutParams(-1, -1))
        }))
    }

    private val ink get() = NativeChrome.INK
    private val muted get() = NativeChrome.MUTED
    private val accent get() = NativeChrome.ACCENT

    private fun section(title: String) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        background = NativeChrome.rounded(this@NativeLicensesActivity, Color.WHITE, 16)
        addView(label(title, 11f, accent).apply { letterSpacing = 0.06f; setPadding(dp(16), dp(10), dp(16), dp(6)) })
    }

    private fun divider(parent: LinearLayout) {
        parent.addView(View(this).apply { setBackgroundColor(NativeChrome.RULE) },
            LinearLayout.LayoutParams(-1, dp(1)).apply { marginStart = dp(16); marginEnd = dp(16) })
    }

    private fun row(document: LicenseDocument) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(48)
        setPadding(dp(16), dp(6), dp(14), dp(6))
        background = NativeChrome.interactive(this@NativeLicensesActivity, Color.TRANSPARENT, 12)
        isFocusable = true
        contentDescription = document.title
        addView(label(document.title, 13f, ink), LinearLayout.LayoutParams(0, -2, 1f))
        addView(label("›", 23f, accent).apply { gravity = Gravity.END }, LinearLayout.LayoutParams(dp(22), -2))
        setOnClickListener { show(document) }
    }

    private fun show(document: LicenseDocument) {
        val text = label(NativeLicenseCatalog.read(this, document.assetPath), 12f, ink).apply {
            setTextIsSelectable(true)
            setPadding(dp(20), dp(12), dp(20), dp(12))
        }
        val page = ScrollView(this).apply {
            isFillViewport = true
            addView(text, LinearLayout.LayoutParams(-1, -2))
        }
        val dialog = NativeDialogBuilder(this, android.R.style.Theme_Material_Light_Dialog_Alert)
            .setCustomTitle(label(document.title, 17f, ink).apply { setPadding(dp(24), dp(18), dp(24), dp(8)) })
            .setView(page)
            .setNeutralButton("全文をコピー") { _, _ ->
                val clipboard = getSystemService(CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText(document.title, text.text))
                android.widget.Toast.makeText(this, NativeLanguage.text(this,"コピーしました"), android.widget.Toast.LENGTH_SHORT).show()
            }
            .setPositiveButton("閉じる", null)
            .create()
        dialog.setOnShowListener {
            dialog.window?.setBackgroundDrawable(NativeChrome.rounded(this, Color.WHITE, 20))
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).apply { setTextColor(accent); typeface = bodyFont }
            dialog.getButton(AlertDialog.BUTTON_NEUTRAL).apply { setTextColor(accent); typeface = bodyFont }
        }
        dialog.show()
    }

    private fun label(text: String, size: Float, color: Int) = NativeChrome.label(this, text, size, color, bodyFont)
    private fun matchWidth() = LinearLayout.LayoutParams(-1, -2)
    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean =
        NativeMenuDrum.key(this, event) || super.dispatchKeyEvent(event)

    private fun close() = NativeWindow.finishWithoutTransition(this)
    // API 33+ uses OnBackInvokedCallback; this is the pre-33 fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Deprecated("Legacy back fallback; the API 33+ callback is registered separately")
    override fun onBackPressed() = close()
    override fun onDestroy() {
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            systemBackCallback = null
        }
        super.onDestroy()
    }
    private fun dp(value: Int): Int = NativeChrome.dp(this, value)
}
