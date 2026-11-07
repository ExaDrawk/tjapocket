package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.view.Choreographer
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.widget.TextView
import android.widget.Toast
import com.drawk.tjapocket.BuildConfig
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.Executors

/**
 * Rust-native song select screen (vertical slice). Lists the .tja files in
 * the app's external files dir, renders the OpenTaiko select scene through
 * the Rust skin loader, and hands the chosen chart to NativeGameActivity.
 *
 * Touch: left third = previous, right third = next, centre = decide.
 */
class NativeSelectActivity : Activity(), Choreographer.FrameCallback {
    private var systemBackCallback: android.window.OnBackInvokedCallback? = null
    private var handle = 0L
    private var rendering = false
    private var rasterWorker: NativeMenuRasterWorker? = null
    private lateinit var surface: SelectRasterView
    private lateinit var stageHost: NativeStageHost
    private val rasterViewport = FittedRasterViewport()
    private var settingsButton: android.view.View? = null
    private var adBanner: NativeAdBannerView? = null
    private var touchDrumView: TouchDrumView? = null
    private var importing = false
    private var loading = true
    private var loadingFrameCount = 0
    private var loadingOverlay: NativeLoadingOverlay? = null
    private var contentRoot: android.widget.FrameLayout? = null
    private val resultReturnFadeReveal = MenuFrameCommitGate()
    private var resultReturnFade: OpenTaikoBlackFadeView? = null
    private var selectionReturnCover: android.widget.ImageView? = null
    private var selectionReturnCoverBitmap: Bitmap? = null
    private val selectionReturnReveal = MenuFrameCommitGate()
    private var difficultyPending = false
    private var activityResumed = false
    private var sceneClockOffsetNanos = 0L
    private val mainHandler = Handler(Looper.getMainLooper())
    private var resolvedSkinDir: String? = null
    private var resolvedContentSelection = ""
    private var sharedImportHandled = false
    private val importCancelled = AtomicBoolean(false)
    @Volatile private var activityDestroyed = false
    private lateinit var chartRootDirectory: File
    private var requestedRefreshRateHz = 0f
    private var gestureDownX = 0f
    private var gestureDownY = 0f
    private val frameRateMeter = ChoreographerRateMeter()
    private val presentationRateMeter = ChoreographerRateMeter()
    private val menuAudio by lazy { NativeMenuAudioPlayer.shared(this) }
    private val bitmapPaint = android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)

    // Raster size follows the selected skin's declared Resolution; native
    // rendering stays off the UI thread.
    private var renderWidth = 1920
    private var renderHeight = 1080

    override fun attachBaseContext(base: android.content.Context) = super.attachBaseContext(NativeLanguage.wrap(base))

    private var renderedLanguage = ""

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback = android.window.OnBackInvokedCallback { handleBack() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, systemBackCallback!!)
        }
        renderedLanguage = NativeLanguage.tag(this)
        NativeLanguage.sync(this)
        NativeWindow.configureNoActivityTransitions(this)
        sharedImportHandled = savedInstanceState?.getBoolean("sharedImportHandled") ?: false
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        // Compose the raster and return cover in the same hardware window.
        surface = SelectRasterView(this)
        surface.isClickable = true
        surface.setOnTouchListener { view, event -> handleTouch(event, view) }
        val root = android.widget.FrameLayout(this)
        contentRoot = root
        // Keep a focus owner in touch mode as well. Otherwise ViewRootImpl
        // consumes the first DPAD event to focus an Android button before
        // the Activity can dispatch it to the native song cursor.
        root.isFocusableInTouchMode = true
        root.addView(
            surface,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        )
        root.addView(
            android.view.View(this).apply {
                isClickable = true
                importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
                setOnTouchListener { view, event -> handleTouch(event, view) }
            },
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            )
        )
        val drumView = TouchDrumView(
                this,
                ::handleDrumTouch,
            )
        touchDrumView = drumView
        root.addView(
            drumView,
            android.widget.FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        val density = resources.displayMetrics.density
        val settingsButtonSize = (48 * density).toInt()
        val settingsGear = NativeChrome.iconButton(this, NativeChrome.Icon.GEAR, "設定", action = ::openSettings)
        settingsButton = settingsGear
        root.addView(
            settingsGear,
            android.widget.FrameLayout.LayoutParams(
                settingsButtonSize,
                settingsButtonSize,
                Gravity.BOTTOM or Gravity.END,
            ).apply {
                marginEnd = (16 * density).toInt()
                bottomMargin = (16 * density).toInt()
            },
        )
        loadingOverlay = NativeLoadingOverlay(this, showBrand = savedInstanceState == null).also { overlay ->
            overlay.elevation = 4f * density
            root.addView(
                overlay,
                android.widget.FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
            overlay.bringToFront()
        }
        stageHost = NativeWindow.setStageContent(this, root)
        stageHost.addWindowOverlay(drumView)
        settingsButton?.visibility = android.view.View.GONE
        NativeChrome.settings(this, stageHost, ::openSettings)
        val banner = NativeAdBannerView(this).also { it.fixedBanner = true; adBanner = it }
        val adSize = com.google.android.gms.ads.AdSize.BANNER
        val adOverlay = android.widget.FrameLayout(this).apply {
            addView(banner, android.widget.FrameLayout.LayoutParams(
                adSize.getWidthInPixels(this@NativeSelectActivity),
                adSize.getHeightInPixels(this@NativeSelectActivity),
                Gravity.TOP or Gravity.CENTER_HORIZONTAL,
            ))
        }
        stageHost.addWindowOverlay(adOverlay)
        if (BuildConfig.DEBUG) banner.addOnLayoutChangeListener { _, l, t, r, b, _, _, _, _ ->
            android.util.Log.i("TjaSelectAd", "bounds=$l,$t,$r,$b window=${adOverlay.width}x${adOverlay.height} dp=320x50")
        }
        NativeAds.requestConsent(this) { if (!isFinishing && !isDestroyed) banner.refresh() }
        root.requestFocus()

        val contentRoot = NativeContent.ensure(this)
        val defaultChartRoot = contentRoot
        val chartRoot = if (BuildConfig.DEBUG) {
            intent.getStringExtra(EXTRA_DEBUG_CHART_ROOT)?.let { requested ->
                canonicalChartRoot(defaultChartRoot, requested)
                    ?: throw IllegalArgumentException("Debug chart root must be an existing directory inside app files")
            } ?: File(contentRoot, "Songs")
        } else {
            File(contentRoot, "Songs")
        }
        chartRootDirectory = chartRoot
        settingsGear.isEnabled = false
        SELECT_EXECUTOR.execute {
            val startedNs = System.nanoTime()
            fun <T> loadPhase(name: String, block: () -> T): T {
                if (!BuildConfig.DEBUG) return block()
                val start = System.nanoTime()
                try { return block() } finally {
                    android.util.Log.i("TjaSelectLoad", "phase=$name ms=${(System.nanoTime() - start) / 1_000_000L}")
                }
            }
            val result = runCatching {
                val unavailable = loadPhase("folders") { NativeFolderSources.refreshAll(applicationContext) }
                loadPhase("content") { NativeContent.reconcileSelections(contentRoot) }
                loadPhase("skins") { NativeSkin.refreshAvailable(this) }
                if (unavailable.isNotEmpty()) runOnUiThread {
                    if (!isFinishing && !isDestroyed) Toast.makeText(this,
                        NativeLanguage.format(this,"一部のフォルダを再読み込みできません: %s",unavailable.joinToString()), Toast.LENGTH_LONG).show()
                }
                val skinDir = loadPhase("skin-resolve") { skinDirOrDefault() }
                if (BuildConfig.DEBUG) loadPhase("font-diagnostics") { android.util.Log.i("TjaFont", "skin=${java.io.File(skinDir).name} fonts=${NativeBridge.nativeFontNames(skinDir).joinToString(" / ")}") }
                val createdHandle = loadPhase("native-select") { synchronized(selectSessionLifecycleLock) {
                    NativeBridge.nativeCreateSelectFromRoot(skinDir, chartRoot.absolutePath)
                }
                }
                if (createdHandle == 0L) throw IOException("Cannot load song library")
                loadPhase("save") { attachSave() }
                skinDir to createdHandle
            }
            if (BuildConfig.DEBUG) android.util.Log.i("TjaSelect", "session loadMs=${(System.nanoTime() - startedNs) / 1_000_000L}")
            mainHandler.post {
                if (activityDestroyed || isFinishing) {
                    result.getOrNull()?.let { (_, created) -> retireSelect(created) }
                    return@post
                }
                result.onSuccess { (skinDir, created) ->
                    resolvedSkinDir = skinDir
                    resolvedContentSelection = NativeContent.selectionKey(this)
                    handle = created
                    settingsGear.isEnabled = true
                    restoreSelectionState(created)
                    if (BuildConfig.DEBUG) android.util.Log.i("TjaSkin", "screen=select id=${NativeSkin.idForPath(this, skinDir) ?: NativeSkin.selectedId(this)} path=$skinDir")
                    showScanIssues()
                    startRender()
                    importSharedIntent(intent)
                }.onFailure { error ->
                    finishInitialLoading()
                    if (BuildConfig.DEBUG) {
                        android.util.Log.e(
                            "TjaSelect",
                            "song library open failed root=${chartRoot.absolutePath}",
                            error,
                        )
                    }
                    NativeDialogBuilder(this)
                        .setMessage("曲一覧を開けません")
                        .setPositiveButton("再試行") { _, _ -> recreate() }
                        .setNegativeButton("閉じる") { _, _ -> finish() }
                        .setNeutralButton("設定を開く") { _, _ ->
                            startActivity(Intent(this, NativeSettingsActivity::class.java))
                        }
                        .show()
                }
            }
        }
        NativeAds.requestConsent(this)
    }

    private fun attachSave() {
        // OpenTaiko's select HUD reads the save file (medals, rank table,
        // crowns, per-song high scores); the Rust store owns the same data.
        runCatching {
            val attached = NativeBridge.nativeSelectAttachSave(
                java.io.File(filesDir, "save/scores.dat").absolutePath,
            )
            if (BuildConfig.DEBUG) {
                android.util.Log.i("TjaSelect", "attachSave=$attached")
            }
        }
    }

    private fun retireSelect(created: Long) {
        SELECT_EXECUTOR.execute {
            synchronized(selectSessionLifecycleLock) { NativeBridge.nativeSelectDestroy(created) }
        }
    }

    private fun skinDirOrDefault(): String {
        return NativeSkin.ensure(this)
    }

    private fun startRender() {
        if (handle != 0L && activityResumed) {
            NativeBridge.nativeSelectSetPlayOptions(handle, PlayOptionPreferences.options(this))
            menuAudio.resume(handle)
        }
        if (handle == 0L || !activityResumed || rendering || !surface.isAvailable) return
        val logical = IntArray(2)
        check(NativeBridge.nativeMenuResolution(handle, false, logical))
        stageHost.setDesignResolution(logical[0], logical[1])
        val raster = viewportRenderResolution(logical[0], logical[1], surface.width, surface.height)
        renderWidth = raster.first
        renderHeight = raster.second
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaRefresh",
                "screen=select raster=${renderWidth}x$renderHeight viewport=${surface.width}x${surface.height}",
            )
        }
        rendering = true
        frameRateMeter.reset()
        if (rasterWorker == null) {
            val renderHandle = handle
            rasterWorker = NativeMenuRasterWorker(
                screen = "select",
                width = renderWidth,
                height = renderHeight,
                requestedHz = requestedRefreshRateHz,
                render = { output, timeNs ->
                    NativeBridge.nativeSelectRender(renderHandle, output, renderWidth, renderHeight, timeNs / 1_000_000.0)
                },
                renderBitmap = { bitmap, timeNs ->
                    NativeBridge.nativeSelectRenderBitmap(
                        renderHandle,
                        bitmap,
                        renderWidth,
                        renderHeight,
                        timeNs / 1_000_000.0,
                    )
                },
                onClosed = {
                    if (renderHandle != 0L) synchronized(selectSessionLifecycleLock) {
                        NativeBridge.nativeSelectDestroy(renderHandle)
                    }
                },
            )
        }
        rasterWorker?.resume(System.nanoTime() - sceneClockOffsetNanos)
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!rendering) return
        val workStartNanos = if (BuildConfig.DEBUG) System.nanoTime() else 0L
        if (surface.isAvailable) {
            rasterWorker?.request(frameTimeNanos - sceneClockOffsetNanos)
            surface.invalidate()
        }
        if (BuildConfig.DEBUG) {
            frameRateMeter.record(frameTimeNanos, requestedRefreshRateHz, System.nanoTime() - workStartNanos)?.let {
                logScreenFrameWindow("select", it)
            }
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        // The full-screen fallback treats every non-drum tap as a rim input.
        return true
    }

    private fun handleTouch(event: MotionEvent, clickView: android.view.View? = null): Boolean {
        if (importing || loading || difficultyPending || resultReturnFade != null) return true
        if (handle == 0L) return super.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                gestureDownX = event.x
                gestureDownY = event.y
                return true
            }
            MotionEvent.ACTION_UP -> {
                val deltaX = event.x - gestureDownX
                val deltaY = event.y - gestureDownY
                val swipeThreshold = maxOf(32f * resources.displayMetrics.density, surface.width * 0.055f)
                if (kotlin.math.abs(deltaX) >= swipeThreshold && kotlin.math.abs(deltaX) > kotlin.math.abs(deltaY)) {
                    val steps = (kotlin.math.abs(deltaX) / (surface.width * 0.14f)).toInt().coerceIn(1, 24)
                    val movement = if (deltaX < 0f) steps else -steps
                    moveCursor(movement)
                    logSelectTouch(event.x, movement)
                } else {
                    val movement = selectRimNavigation(surface.width, event.x) ?: return true
                    if (BuildConfig.DEBUG) {
                        android.util.Log.i(
                            "TjaSelectInput",
                            "x=${event.x} viewWidth=${surface.width} action=rim:$movement",
                        )
                    }
                    moveCursor(movement)
                    logSelectTouch(event.x, movement)
                }
                clickView?.performClick()
                return true
            }
            MotionEvent.ACTION_CANCEL -> return true
        }
        return true
    }

    private fun handleDrumTouch(event: MotionEvent, kind: Int): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) handlePad(kind)
        return true
    }

    private fun handlePad(kind: Int) {
        if (importing || loading || difficultyPending || resultReturnFade != null || handle == 0L) {
            return
        }
        when (kind) {
            0, 1 -> decide()
            2 -> moveCursor(-1)
            else -> moveCursor(1)
        }
    }

    private fun logSelectTouch(x: Float, navigation: Int) {
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaSelectInput",
                "x=$x viewWidth=${surface.width} action=$navigation " +
                    "cursor=${NativeBridge.nativeSelectCursor(handle)}",
            )
        }
    }

    private fun moveCursor(delta: Int) {
        val selectHandle = handle
        if (selectHandle == 0L) return
        val previous = NativeBridge.nativeSelectCursor(selectHandle)
        NativeBridge.nativeSelectMove(selectHandle, delta)
        if (NativeBridge.nativeSelectCursor(selectHandle) != previous) {
            menuAudio.flushPendingAudio()
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val pad = NativePlayerPreferences.keyKind(this, event.keyCode)
        if (pad != null && handle != 0L) {
            if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) handlePad(pad)
            return true
        }
        // Native song navigation owns these keys before Android's focus
        // search can send them to the import/skin buttons. Dialog windows
        // retain their own dispatch path.
        if (isNativeMenuNavigationKey(event.keyCode) && handle != 0L) {
            if (event.action == KeyEvent.ACTION_DOWN) return onKeyDown(event.keyCode, event)
            if (event.action == KeyEvent.ACTION_UP) return true
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if ((importing || loading || difficultyPending || resultReturnFade != null) && keyCode != KeyEvent.KEYCODE_BACK) return true
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> {
                moveCursor(-1)
                if (BuildConfig.DEBUG) android.util.Log.i("TjaSelectKey", "key=$keyCode cursor=${NativeBridge.nativeSelectCursor(handle)}")
                return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> {
                moveCursor(1)
                if (BuildConfig.DEBUG) android.util.Log.i("TjaSelectKey", "key=$keyCode cursor=${NativeBridge.nativeSelectCursor(handle)}")
                return true
            }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> {
                decide(); return true
            }
            KeyEvent.KEYCODE_MENU -> {
                openSettings(); return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    // API 33+ uses OnBackInvokedCallback; this is the pre-33 fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        handleBack()
    }

    private fun handleBack() {
        if (handle != 0L && NativeBridge.nativeSelectCancelSearch(handle)) return
        NativeWindow.finishWithoutTransition(this)
    }

    private fun decide() {
        if (difficultyPending) return
        if (handle != 0L && NativeBridge.nativeSelectTextSearchFolder(handle)) {
            val content = android.widget.LinearLayout(this).apply {
                orientation = android.widget.LinearLayout.VERTICAL
                setPadding(32, 16, 32, 16)
                setBackgroundColor(NativeChrome.BACKGROUND)
            }
            val field = android.widget.Spinner(this).apply {
                adapter = android.widget.ArrayAdapter(this@NativeSelectActivity, android.R.layout.simple_spinner_dropdown_item,
                    arrayOf("曲名", "サブタイトル", "作譜者").map { NativeLanguage.text(this@NativeSelectActivity,it) })
            }
            val query = android.widget.EditText(this).apply {
                setSingleLine(true); setTextColor(NativeChrome.INK); typeface = NativeChrome.font(this@NativeSelectActivity)
                imeOptions = android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH
            }
            content.addView(field); content.addView(query)
            val dialog = NativeDialogBuilder(this).setTitle("検索").setView(content)
                .setNegativeButton("戻る", null).setPositiveButton("検索") { _, _ ->
                    if (query.text.isNotBlank()) NativeBridge.nativeSelectTextSearch(handle, query.text.toString(), field.selectedItemPosition)
                }.create()
            dialog.setOnShowListener {
                query.requestFocus()
                dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
            }
            dialog.show()
            return
        }
        val courseIndex = NativeBridge.nativeSelectDecideCourse(handle)
        val path = NativeBridge.nativeSelectDecide(handle)
        if (!path.isNullOrEmpty()) {
            difficultyPending = true
            val audio = NativeBridge.nativeSelectAudio(handle)
            if (BuildConfig.DEBUG) {
                val audioFile = audio?.takeIf { it.isNotEmpty() }?.let(::File)
                android.util.Log.i(
                    "TjaSelect",
                    "selected chart=${File(path).name} audio=${audioFile?.name ?: "none"} " +
                        "audioBytes=${audioFile?.let { runCatching { it.length() }.getOrDefault(0L) } ?: 0L}",
                )
            }
            val next = Intent(this, NativeDifficultyActivity::class.java).apply {
                putExtra(NativeDifficultyActivity.EXTRA_SKIN, resolvedSkinDir)
                putExtra(NativeDifficultyActivity.EXTRA_CHART, path)
                putExtra(NativeDifficultyActivity.EXTRA_SELECTED_COURSE, courseIndex)
                if (!audio.isNullOrEmpty()) putExtra(NativeDifficultyActivity.EXTRA_AUDIO, audio)
                putExtra(
                    NativeDifficultyActivity.EXTRA_AUTO_PLAY,
                    intent.getBooleanExtra(NativeDifficultyActivity.EXTRA_AUTO_PLAY, false)
                )
            }
            val selectionFrame = rasterWorker?.latestFrame()
            val selectionFrameTimeNanos = selectionFrame?.frameTimeNanos
                ?: (System.nanoTime() - sceneClockOffsetNanos)
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaSceneClock",
                    "event=select-open systemNs=${System.nanoTime()} sceneEpochNs=$selectionFrameTimeNanos " +
                        "offsetNs=$sceneClockOffsetNanos renderedFrameNs=${selectionFrame?.frameTimeNanos}",
                )
            }
            next.putExtra(NativeDifficultyActivity.EXTRA_SELECT_HANDLE, handle)
            next.putExtra(NativeDifficultyActivity.EXTRA_SELECT_EPOCH, selectionFrameTimeNanos)
            installSelectionReturnCover(selectionFrame?.bitmap)
            // Keep rendering until onPause so the scene stays alive for the
            // window swap; the handoff frame is a copy because the worker
            // keeps owning and overwriting its own buffers.
            MenuTransitionFrameStore.publish(
                selectionFrame?.bitmap,
                selectionFrameTimeNanos,
                renderWidth,
                renderHeight,
                selectUnderlay = true,
                copyBitmap = true,
            )
            startActivity(next)
            NativeWindow.suppressActivityTransition(this)
        }
    }

    private fun selectionPreferences() = getSharedPreferences(SELECT_PREFERENCES, MODE_PRIVATE)

    private fun finishInitialLoading() {
        loading = false
        removeLoadingOverlay()
        loadingOverlay = null
        contentRoot?.requestFocus()
    }

    private fun removeLoadingOverlay() {
        val root = contentRoot ?: return
        loadingOverlay?.let(root::removeView)
    }

    private fun installSelectionReturnCover(
        source: Bitmap? = rasterWorker?.latestBitmap(),
        sourceOwned: Boolean = false,
    ) {
        source ?: return
        val bitmap = if (sourceOwned) source else source.copy(Bitmap.Config.ARGB_8888, false) ?: return
        selectionReturnReveal.reset()
        val existing = selectionReturnCover
        if (existing != null) {
            val previous = selectionReturnCoverBitmap
            selectionReturnCoverBitmap = bitmap
            existing.setImageBitmap(bitmap)
            previous?.takeIf { it !== bitmap }?.let { retired ->
                afterMenuFrameCommit { retired.recycle() }
            }
            return
        }
        val root = contentRoot ?: run { bitmap.recycle(); return }
        selectionReturnCoverBitmap = bitmap
        selectionReturnCover = android.widget.ImageView(this).apply {
            setImageBitmap(bitmap)
            setBackgroundColor(Color.BLACK)
            scaleType = if (NativeWindow.currentAspectMode() == StageAspectMode.STRETCH) {
                android.widget.ImageView.ScaleType.FIT_XY
            } else {
                android.widget.ImageView.ScaleType.FIT_CENTER
            }
            isClickable = true
            importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }.also { cover ->
            val drumIndex = touchDrumView?.let(root::indexOfChild)?.takeIf { it >= 0 }
            // Keep the native select image in front of the surface while the
            // touch drum remains the top interactive/visual layer.
            val coverIndex = drumIndex ?: root.childCount
            root.addView(
                cover,
                coverIndex,
                android.widget.FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                ),
            )
        }
    }

    private fun clearSelectionReturnCover() {
        selectionReturnCover?.let { cover ->
            (cover.parent as? ViewGroup)?.removeView(cover)
            cover.setImageDrawable(null)
        }
        selectionReturnCover = null
        selectionReturnReveal.reset()
        selectionReturnCoverBitmap?.let { retired ->
            // The preceding RenderNode still references this bitmap until the
            // replacement window frame has been submitted to the compositor.
            afterMenuFrameCommit { retired.recycle() }
        }
        selectionReturnCoverBitmap = null
    }

    private fun afterMenuFrameCommit(action: () -> Unit) {
        NativeWindow.afterFrameCommit(contentRoot.takeUnless { activityDestroyed }, action)
    }

    private fun restoreSelectionState(selectHandle: Long) {
        val preferences = selectionPreferences()
        val storedFilter = preferences.getInt(PREF_FILTER, NativeSelectPreferences.FILTER_ALL)
        val filter = NativeSelectPreferences.currentFilterValue(storedFilter)
        if (filter != storedFilter) preferences.edit().putInt(PREF_FILTER, filter).apply()
        val sort = if (filter == 2 && !preferences.contains(PREF_SORT)) {
            SORT_LABELS.lastIndex
        } else {
            preferences.getInt(PREF_SORT, 0).coerceIn(0, SORT_LABELS.lastIndex)
        }
        NativeBridge.nativeSelectSetFilter(selectHandle, filter)
        NativeBridge.nativeSelectSetSort(selectHandle, sort)
        NativeBridge.nativeSelectSetSearch(selectHandle, preferences.getString(PREF_QUERY, "").orEmpty())
    }

    private fun openSettings() {
        if (loading || importing || difficultyPending || handle == 0L) return
        val settings = Intent(this, NativeSettingsActivity::class.java)
            .putExtra(NativeDifficultyActivity.EXTRA_SELECT_HANDLE, handle)
        startActivityForResult(settings, REQUEST_SETTINGS)
        NativeWindow.suppressActivityTransition(this)
    }

    private fun openChartTreePicker() {
        val picker = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            putExtra(
                EXTRA_INITIAL_URI,
                DocumentsContract.buildDocumentUri(
                    EXTERNAL_STORAGE_DOCUMENTS_AUTHORITY,
                    "primary:Documents",
                ),
            )
        }
        runCatching { startActivityForResult(picker, REQUEST_IMPORT_FOLDER) }
            .onFailure { Toast.makeText(this, NativeLanguage.text(this,"フォルダを開けません"), Toast.LENGTH_SHORT).show() }
    }

    @Deprecated("Uses the platform Storage Access Framework result contract for minSdk 24")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQUEST_SETTINGS) {
            if (resultCode == RESULT_OK &&
                data?.getStringExtra(NativeSettingsActivity.EXTRA_ACTION) == NativeSettingsActivity.ACTION_IMPORT
            ) openChartTreePicker()
            return
        }
        if (resultCode != RESULT_OK) return
        val treeUri = data?.data ?: return
        when (requestCode) {
            REQUEST_IMPORT_FOLDER -> importChartFolder(treeUri)
        }
    }

    private fun importChartFolder(treeUri: Uri) {
        startLibraryImport { copyDocumentTree(treeUri, File(chartRootDirectory, "imports")) }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        // An unfinished copy is cancelled on destruction; recreation retries it.
        outState.putBoolean("sharedImportHandled", sharedImportHandled && !importing)
        super.onSaveInstanceState(outState)
    }

    @Suppress("DEPRECATION")
    private fun importSharedIntent(source: Intent) {
        if (sharedImportHandled) return
        val uris = when (source.action) {
            Intent.ACTION_VIEW -> listOfNotNull(source.data)
            Intent.ACTION_SEND -> listOfNotNull(source.getParcelableExtra<Uri>(Intent.EXTRA_STREAM))
            Intent.ACTION_SEND_MULTIPLE -> source.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
            else -> return
        }
        sharedImportHandled = true
        if (BuildConfig.DEBUG) android.util.Log.i("TjaImport", "share action=${source.action} files=${uris.size}")
        startLibraryImport {
            if (uris.isEmpty() || uris.size > MAX_IMPORT_ENTRIES || uris.any { it.scheme != "content" }) {
                throw SharedImportException("TJAと音源ファイルを共有してください")
            }
            val files = uris.map { uri -> uri to documentDisplayName(uri) }
            copySharedCharts(files, File(chartRootDirectory, "imports"))
        }
    }

    private fun documentDisplayName(uri: Uri): String = contentResolver.query(
        uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null,
    )?.use { cursor ->
        if (cursor.moveToFirst()) cursor.getString(0) else null
    }?.takeIf { it.isNotBlank() } ?: throw IOException("Missing shared filename")

    private fun copySharedCharts(files: List<Pair<Uri, String>>, importRoot: File): FolderImportResult {
        if (files.none { it.second.endsWith(".tja", ignoreCase = true) }) {
            throw SharedImportException("TJAと音源ファイルを共有してください")
        }
        if (files.any { it.second.endsWith(".zip", ignoreCase = true) }) {
            throw SharedImportException("ZIPファイルには対応していません")
        }
        if (!importRoot.isDirectory && !importRoot.mkdirs()) throw IOException("Cannot create import folder")
        val destination = File(importRoot, "shared-${System.nanoTime()}")
        if (!destination.mkdir()) throw IOException("Cannot create import destination")
        return try {
            var bytes = 0L
            var charts = 0
            for ((uri, name) in files) {
                // Keep the exact WAVE spelling. Do not silently rename audio files.
                val target = importedFileTarget(destination, name)
                    ?: throw SharedImportException("共有ファイル名を読み込めません")
                if (target.exists()) throw SharedImportException("同じ名前のファイルがあります")
                bytes += copyUriFile(uri, target, MAX_IMPORT_BYTES - bytes)
                if (target.extension.equals("tja", ignoreCase = true)) charts++
            }
            FolderImportResult(destination, charts)
        } catch (error: Exception) {
            destination.deleteRecursively()
            throw error
        }
    }

    private fun copyUriFile(uri: Uri, target: File, byteLimit: Long): Long {
        val source = contentResolver.openInputStream(uri) ?: throw IOException("Cannot read imported file")
        return source.buffered().use { input ->
            target.outputStream().buffered().use { output ->
                copyImportStream(input, output, byteLimit) { importCancelled.get() }
            }
        }
    }

    private fun startLibraryImport(copy: () -> FolderImportResult) {
        if (importing || handle == 0L || activityDestroyed) return
        val chartRoot = chartRootDirectory
        val skinDir = resolvedSkinDir ?: return
        importing = true
        settingsButton?.isEnabled = false
        settingsButton?.alpha = 0.45f
        importCancelled.set(false)
        SELECT_EXECUTOR.execute {
            val result = try {
                val copied = copy()
                try {
                    if (copied.chartCount == 0) throw NoChartsImportedException()
                    if (importCancelled.get()) throw InterruptedIOException("import cancelled")
                    val newHandle = synchronized(selectSessionLifecycleLock) {
                        if (activityDestroyed || importCancelled.get()) {
                            throw InterruptedIOException("import cancelled")
                        }
                        NativeBridge.nativeCreateSelectFromRoot(skinDir, chartRoot.absolutePath)
                    }
                    if (newHandle == 0L) throw IOException("Unable to rescan imported charts")
                    attachSave()
                    Result.success(ImportCompletion(copied, newHandle))
                } catch (error: Exception) {
                    copied.directory.deleteRecursively()
                    throw error
                }
            } catch (error: Exception) {
                Result.failure(error)
            }
            runOnUiThread {
                importing = false
                settingsButton?.isEnabled = true
                settingsButton?.alpha = 1f
                if (activityDestroyed || isFinishing) {
                    result.getOrNull()?.let { retireSelect(it.handle) }
                    return@runOnUiThread
                }
                result.onSuccess { imported ->
                    rendering = false
                    Choreographer.getInstance().removeFrameCallback(this)
                    rasterWorker?.close()
                    rasterWorker = null
                    handle = imported.handle
                    startRender()
                    if (BuildConfig.DEBUG) android.util.Log.i("TjaImport", "complete charts=${imported.folder.chartCount}")
                    val scanWarning = currentScanIssueMessage()
                    val message = importCompletionToastMessage(imported.folder.chartCount, scanWarning)
                    Toast.makeText(this, NativeLanguage.text(this,message), if (scanWarning == null) Toast.LENGTH_SHORT else Toast.LENGTH_LONG).show()
                }.onFailure { error ->
                    if (BuildConfig.DEBUG) android.util.Log.w("TjaImport", "failed type=${error.javaClass.simpleName}")
                    val message = when (error) {
                        is NoChartsImportedException -> "TJAファイルが見つかりません"
                        is SharedImportException -> error.message ?: "共有ファイルを開けません"
                        else -> "曲を取り込めませんでした"
                    }
                    Toast.makeText(this, NativeLanguage.text(this,message), Toast.LENGTH_LONG).show()
                }
            }
        }
    }

    private fun showScanIssues() {
        val message = currentScanIssueMessage() ?: return
        Toast.makeText(this, NativeLanguage.text(this,message), Toast.LENGTH_LONG).show()
    }

    private fun currentScanIssueMessage(): String? {
        val summary = NativeBridge.nativeSelectScanIssues()
        val message = scanIssueToastMessage(summary) ?: return null
        if (BuildConfig.DEBUG) android.util.Log.w("TjaLibraryScan", summary.orEmpty())
        return message
    }

    private fun copyDocumentTree(treeUri: Uri, importRoot: File): FolderImportResult {
        val rootDocumentId = DocumentsContract.getTreeDocumentId(treeUri)
        val rootUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocumentId)
        val displayName = contentResolver.query(
            rootUri,
            arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
            null,
            null,
            null,
        )?.use { cursor ->
            if (cursor.moveToFirst()) cursor.getString(0) else null
        }.orEmpty().ifBlank { "TJA" }
        if (!importRoot.isDirectory && !importRoot.mkdirs()) throw IOException("Cannot create import folder")
        val destination = File(importRoot, "${safeImportedFileName(displayName)}-${System.currentTimeMillis()}")
        if (!destination.mkdir()) throw IOException("Cannot create import destination")
        val budget = ImportCopyBudget(destination.canonicalFile)
        return try {
            copyDocumentDirectory(treeUri, rootDocumentId, destination, budget, 0)
            if (budget.chartCount == 0) throw NoChartsImportedException()
            FolderImportResult(destination, budget.chartCount)
        } catch (error: Exception) {
            destination.deleteRecursively()
            throw error
        }
    }

    private fun copyDocumentDirectory(
        treeUri: Uri,
        documentId: String,
        destination: File,
        budget: ImportCopyBudget,
        depth: Int,
    ) {
        if (depth > MAX_IMPORT_DEPTH) throw IOException("Folder nesting limit exceeded")
        if (!budget.visitedDocumentIds.add(documentId)) return
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, documentId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
        )
        val cursor = contentResolver.query(childrenUri, projection, null, null, null)
            ?: throw IOException("Cannot read selected folder")
        val destinationPrefix = budget.destinationPath.canonicalPath.let {
            if (it.endsWith(File.separator)) it else it + File.separator
        }
        cursor.use {
            val idColumn = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
            val nameColumn = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val mimeColumn = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
            val sizeColumn = it.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_SIZE)
            while (it.moveToNext()) {
                if (importCancelled.get()) throw InterruptedIOException("import cancelled")
                budget.entryCount++
                if (budget.entryCount > MAX_IMPORT_ENTRIES) throw IOException("Folder contains too many files")
                val childId = it.getString(idColumn)?.takeIf(String::isNotBlank)
                    ?: throw IOException("Selected folder contains an invalid entry")
                val target = importedFileTarget(destination, it.getString(nameColumn).orEmpty())
                    ?: throw IOException("Invalid imported filename")
                if (!target.canonicalPath.startsWith(destinationPrefix)) {
                    throw SecurityException("Invalid file path in selected folder")
                }
                if (target.exists()) throw IOException("Folder contains duplicate file names")
                val childUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, childId)
                if (it.getString(mimeColumn) == DocumentsContract.Document.MIME_TYPE_DIR) {
                    if (!target.mkdir()) throw IOException("Cannot create imported folder")
                    copyDocumentDirectory(treeUri, childId, target, budget, depth + 1)
                    continue
                }
                val declaredSize = if (it.isNull(sizeColumn)) -1L else it.getLong(sizeColumn)
                if (declaredSize > MAX_IMPORT_BYTES - budget.bytesCopied) throw IOException("Selected folder is too large")
                budget.bytesCopied += copyUriFile(childUri, target, MAX_IMPORT_BYTES - budget.bytesCopied)
                if (target.extension.equals("tja", ignoreCase = true)) budget.chartCount++
            }
        }
    }

    override fun onPause() {
        adBanner?.pauseAd()
        if (!difficultyPending) menuAudio.pause()
        super.onPause()
        activityResumed = false
        selectionReturnReveal.reset()
        resultReturnFadeReveal.reset()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
    }

    override fun onResume() {
        if (renderedLanguage != NativeLanguage.tag(this)) { super.onResume(); recreate(); return }
        difficultyPending = false
        selectionReturnReveal.reset()
        val returnedFrame = MenuTransitionFrameStore.take()
        // Returning from a separately opened shared file must not use its session.
        if (!loading && !importing && handle != 0L && NativeBridge.nativeSelectCursor(handle) < 0) {
            returnedFrame?.takeIf { it.ownsBitmap }?.bitmap?.recycle()
            super.onResume()
            recreate()
            return
        }
        if (BuildConfig.DEBUG && handle != 0L) {
            android.util.Log.i("TjaSelect", "hudDebug=${runCatching { NativeBridge.nativeSelectHudDebug() }.getOrNull()}")
        }
        super.onResume()
        stageHost.setAspectMode(NativeWindow.aspectMode(this))
        adBanner?.resumeAd()
        touchDrumView?.refreshIllustrationSettings()
        if (!loading && handle != 0L && resolvedContentSelection != NativeContent.selectionKey(this)) {
            returnedFrame?.takeIf { it.ownsBitmap }?.bitmap?.recycle()
            recreate()
            return
        }
        val previousSkin = resolvedSkinDir?.let { NativeSkin.idForPath(this, it) }
        if (!loading && handle != 0L && previousSkin != null && previousSkin != NativeSkin.selectedId(this)) {
            returnedFrame?.takeIf { it.ownsBitmap }?.bitmap?.recycle()
            recreate()
            return
        }
        returnedFrame?.let { frame ->
            if (frame.selectUnderlay) {
                val resumedAtNanos = System.nanoTime()
                sceneClockOffsetNanos = (resumedAtNanos - frame.frameTimeNanos).coerceAtLeast(0L)
                if (BuildConfig.DEBUG) {
                    android.util.Log.i(
                        "TjaSceneClock",
                        "event=select-resume systemNs=$resumedAtNanos sceneEpochNs=${frame.frameTimeNanos} " +
                            "offsetNs=$sceneClockOffsetNanos",
                    )
                }
            }
            installSelectionReturnCover(frame.bitmap, sourceOwned = frame.ownsBitmap)
            if (BuildConfig.DEBUG) {
                android.util.Log.i("TjaSelect", "return cover refreshed from current selection frame")
            }
        }
        if (ResultReturnFade.take()) {
            resultReturnFade = OpenTaikoBlackFadeView(this, resolvedSkinDir, renderWidth.toFloat()).also {
                stageHost.addWindowOverlay(it, below = touchDrumView)
            }
        }
        if (handle != 0L) NativeBridge.nativeMenuAudioEvent(handle, 0)
        activityResumed = true
        requestHighRefresh(null)
        startRender()
    }

    override fun onDestroy() {
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            systemBackCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            systemBackCallback = null
        }
        adBanner?.destroyAd()
        adBanner = null
        // onPause releases audio; this Activity may be destroyed after the next screen has resumed it.
        activityDestroyed = true
        importCancelled.set(true)
        super.onDestroy()
        removeLoadingOverlay()
        loadingOverlay = null
        clearSelectionReturnCover()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
        if (handle != 0L) {
            val renderHandle = handle
            handle = 0
            rasterWorker?.close() ?: retireSelect(renderHandle)
        }
    }

    /** Draw into the window itself: a TextureView adds a second producer/consumer
     *  cadence and its software lockCanvas scales the full image on the UI CPU. */
    private inner class SelectRasterView(context: android.content.Context) : android.view.View(context) {
        val isAvailable: Boolean get() = isAttachedToWindow && width > 0 && height > 0

        init { setWillNotDraw(false) }

        override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
            super.onSizeChanged(w, h, oldw, oldh)
            presentationRateMeter.reset()
            requestHighRefresh(null)
            startRender()
        }

        override fun onDetachedFromWindow() {
            rendering = false
            frameRateMeter.reset()
            Choreographer.getInstance().removeFrameCallback(this@NativeSelectActivity)
            rasterWorker?.pause()
            super.onDetachedFromWindow()
        }

        override fun onDraw(canvas: android.graphics.Canvas) {
            super.onDraw(canvas)
            val worker = rasterWorker ?: return
            val rasterFrame = worker.latestFrame()
            val bmp = rasterFrame?.bitmap
            canvas.drawColor(android.graphics.Color.BLACK)
            if (bmp != null) {
                rasterViewport.update(canvas.width, canvas.height, renderWidth, renderHeight)
                canvas.save()
                canvas.translate(rasterViewport.offsetX, rasterViewport.offsetY)
                canvas.scale(rasterViewport.scaleX, rasterViewport.scaleY)
                canvas.drawBitmap(bmp, 0f, 0f, bitmapPaint)
                canvas.restore()
            }
            if (bmp != null && loadingOverlay != null && !importing) {
                loadingFrameCount++
                if (loadingFrameCount == 2) afterMenuFrameCommit {
                    if (!activityDestroyed && !importing) finishInitialLoading()
                }
            }
            if (rasterFrame != null && selectionReturnCover != null &&
                worker.isCurrentGeneration(rasterFrame) && !selectionReturnReveal.pending
            ) {
                // Commit the covered window before revealing the new raster.
                val ticket = selectionReturnReveal.reserve()
                val cover = selectionReturnCover
                val bitmap = selectionReturnCoverBitmap
                afterMenuFrameCommit {
                    if (selectionReturnReveal.accepts(ticket) && selectionReturnCover === cover && selectionReturnCoverBitmap === bitmap &&
                        rendering && !activityDestroyed && worker.isCurrentGeneration(rasterFrame)
                    ) {
                        if (BuildConfig.DEBUG) {
                            android.util.Log.i("TjaSelect", "return cover cleared after frame commit generation=${rasterFrame.generation}")
                        }
                        clearSelectionReturnCover()
                    }
                }
            }
            if (rasterFrame != null && worker.isCurrentGeneration(rasterFrame)) {
                resultReturnFade?.takeUnless { resultReturnFadeReveal.pending }?.let { fade ->
                    val ticket = resultReturnFadeReveal.reserve()
                    afterMenuFrameCommit {
                        if (resultReturnFadeReveal.accepts(ticket) && resultReturnFade === fade && rendering && !activityDestroyed && worker.isCurrentGeneration(rasterFrame)) {
                            fade.start(fadeIn = true) {
                                (fade.parent as? ViewGroup)?.removeView(fade)
                                if (resultReturnFade === fade) resultReturnFade = null
                                resultReturnFadeReveal.reset()
                            }
                        }
                    }
                }
            }
            if (BuildConfig.DEBUG && rendering) {
                afterMenuFrameCommit {
                    if (rendering) presentationRateMeter.record(System.nanoTime(), requestedRefreshRateHz, 0L)?.let {
                        logScreenFrameWindow("select-presented", it)
                    }
                }
            }
        }
    }

    private fun requestHighRefresh(surface: android.view.Surface?) {
        requestedRefreshRateHz = NativeWindow.requestHighRefresh(window, surface, "select")?.requestedHz ?: 0f
    }

    companion object {
        const val EXTRA_DEBUG_CHART_ROOT = "debugChartRoot"
        private val SELECT_PREFERENCES = NativeSelectPreferences.FILE
        private val PREF_FILTER = NativeSelectPreferences.FILTER
        private val PREF_SORT = NativeSelectPreferences.SORT
        private val PREF_QUERY = NativeSelectPreferences.QUERY
        private val SORT_LABELS = NativeSelectPreferences.SORT_LABELS
        private const val EXTRA_INITIAL_URI = "android.provider.extra.INITIAL_URI"
        private const val EXTERNAL_STORAGE_DOCUMENTS_AUTHORITY = "com.android.externalstorage.documents"
        private const val REQUEST_IMPORT_FOLDER = 0x544A
        private const val REQUEST_SETTINGS = 0x544C
        private const val MAX_IMPORT_DEPTH = 64
        private const val MAX_IMPORT_ENTRIES = 50_000
        private const val MAX_IMPORT_BYTES = 8L * 1024L * 1024L * 1024L
        private val selectSessionLifecycleLock = Any()
        private val SELECT_EXECUTOR = Executors.newSingleThreadExecutor { task ->
            Thread(task, "tja-select-library")
        }
    }
}

/** Opaque first-load screen; selection is revealed only after complete frames are posted. */
private class NativeLoadingOverlay(context: android.content.Context, private val showBrand: Boolean) : android.view.View(context) {
    private val density = resources.displayMetrics.density
    private val ring = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        style = android.graphics.Paint.Style.STROKE
        strokeWidth = 2f * density
        color = 0xFFD5E5E8.toInt()
    }
    private val arc = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        style = android.graphics.Paint.Style.STROKE
        strokeWidth = 2.4f * density
        strokeCap = android.graphics.Paint.Cap.ROUND
        color = NativeChrome.ACCENT
    }
    private val bounds = android.graphics.RectF()
    private val label = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        color = NativeChrome.INK
        textSize = 15f * density
        textAlign = android.graphics.Paint.Align.CENTER
        typeface = NativeChrome.font(context)
    }
    private val title = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG).apply {
        color = NativeChrome.INK
        textAlign = android.graphics.Paint.Align.CENTER
        typeface = android.graphics.Typeface.create("sans-serif-black", android.graphics.Typeface.BOLD)
    }

    init {
        isClickable = true
        importantForAccessibility = android.view.View.IMPORTANT_FOR_ACCESSIBILITY_YES
        contentDescription = NativeLanguage.text(context,if (showBrand) "TJA Pocket。読み込み中" else "読み込み中")
        setWillNotDraw(false)
    }

    override fun onDraw(canvas: android.graphics.Canvas) {
        super.onDraw(canvas)
        canvas.drawColor(NativeChrome.BACKGROUND)
        val centerX = width * 0.5f
        val centerY = height * 0.5f
        val spinnerY = if (showBrand) height * 0.73f else centerY - 12f * density
        if (showBrand) {
            val size = minOf(width * 0.19f, height * 0.26f)
            title.textSize = size
            title.textSkewX = -0.08f
            title.color = NativeChrome.INK
            canvas.drawText("TJA", centerX, height * 0.47f, title)
            title.textSkewX = 0f
            title.textSize = size * 0.30f
            canvas.drawText("POCKET", centerX, height * 0.58f, title)
            val half = size * 0.40f
            val y = height * 0.63f
            title.color = 0xFFE94E40.toInt()
            canvas.drawRect(centerX-half, y, centerX, y+3f*density, title)
            title.color = 0xFF2396BD.toInt()
            canvas.drawRect(centerX, y, centerX+half, y+3f*density, title)
        }
        val radius = 18f * density
        bounds.set(centerX - radius, spinnerY - radius, centerX + radius, spinnerY + radius)
        canvas.drawCircle(centerX, spinnerY, radius, ring)
        val phase = (android.os.SystemClock.uptimeMillis() % 1100L) * 360f / 1100f
        canvas.drawArc(bounds, phase, 286f, false, arc)
        canvas.drawText("読み込み中", centerX, spinnerY + 46f * density, label)
        postInvalidateOnAnimation()
    }
}

/** Legacy screen-third mapping retained for existing callers; selection uses [selectRimNavigation]. */
internal fun selectTouchNavigation(viewWidth: Int, viewX: Float): Int? {
    if (viewWidth <= 0 || !viewX.isFinite() || viewX < 0f || viewX > viewWidth) return null
    return when {
        viewX < viewWidth / 3f -> -1
        viewX > viewWidth * 2f / 3f -> 1
        else -> 0
    }
}

/** The selection's full-screen touch layer is only reached outside the drum. */
internal fun selectRimNavigation(viewWidth: Int, viewX: Float): Int? {
    if (viewWidth <= 0 || !viewX.isFinite() || viewX < 0f || viewX > viewWidth) return null
    return if (viewX < viewWidth / 2f) -1 else 1
}

private data class FolderImportResult(val directory: File, val chartCount: Int)
private data class ImportCompletion(val folder: FolderImportResult, val handle: Long)
private class NoChartsImportedException : IOException()
private class SharedImportException(message: String) : IOException(message)
private class ImportCopyBudget(val destinationPath: File) {
    val visitedDocumentIds = HashSet<String>()
    var entryCount = 0
    var chartCount = 0
    var bytesCopied = 0L
}

internal fun safeImportedFileName(name: String): String {
    val leaf = name.substringAfterLast('/').substringAfterLast('\\')
    val safe = buildString(leaf.length) {
        for (character in leaf) {
            append(if (character.isLetterOrDigit() || character in " ._()-") character else '_')
        }
    }.trim().trim('.')
    return safe.take(120).ifBlank { "untitled" }
}

/** Imported basenames are untrusted but must retain the TJA's WAVE spelling. */
internal fun importedFileTarget(root: File, name: String): File? {
    if (name.isBlank() || name == "." || name == ".." ||
        name.any { it == '/' || it == '\\' || it.isISOControl() }
    ) return null
    val base = root.canonicalFile
    val target = File(base, name).canonicalFile
    return target.takeIf { it.parentFile == base }
}

internal fun copyImportStream(
    input: InputStream,
    output: OutputStream,
    byteLimit: Long,
    cancelled: () -> Boolean,
): Long {
    if (byteLimit < 0) throw IOException("Import byte limit exceeded")
    val buffer = ByteArray(64 * 1024)
    var bytes = 0L
    while (true) {
        if (cancelled()) throw InterruptedIOException("Import cancelled")
        val count = input.read(buffer)
        if (count < 0) return bytes
        if (count > byteLimit - bytes) throw IOException("Import byte limit exceeded")
        output.write(buffer, 0, count)
        bytes += count
    }
}

internal fun scanIssueToastMessage(summary: String?): String? {
    val lines = summary?.lines().orEmpty()
    val count = lines.firstOrNull()?.toIntOrNull()?.coerceAtLeast(0) ?: return null
    if (count == 0) return null
    val fields = lines.getOrNull(1)?.split('\t', limit = 2).orEmpty()
    val sample = fields.firstOrNull()?.takeIf(String::isNotBlank)
    val reason = fields.getOrNull(1)?.takeIf(String::isNotBlank)
    val detail = listOfNotNull(sample, reason).joinToString(": ").take(120)
    val remainder = if (count > 1) " (+${count - 1})" else ""
    return (if (detail.isEmpty()) "譜面を読み込めません$remainder" else "譜面を読み込めません: $detail$remainder").take(170)
}

internal fun importCompletionToastMessage(importedChartCount: Int, warning: String?): String =
    if (warning == null) "曲を追加しました: $importedChartCount"
    else "曲を追加: $importedChartCount / $warning"

internal fun usableChartRoot(externalFiles: File?, internalFiles: File): File {
    val external = externalFiles?.takeIf { (it.isDirectory || it.mkdirs()) && it.canWrite() }
        ?: return internalFiles
    val imports = external.listFiles()?.firstOrNull { it.name == "imports" }
        ?: return external
    return external.takeIf {
        imports.isDirectory && imports.canWrite() && imports.listFiles() != null
    } ?: internalFiles
}

internal fun canonicalChartRoot(root: File, requestedPath: String): File? {
    val base = runCatching { root.canonicalPath }.getOrNull() ?: return null
    val candidate = runCatching { File(requestedPath).canonicalFile }.getOrNull() ?: return null
    val prefix = if (base.endsWith(File.separator)) base else base + File.separator
    return candidate.takeIf { it.isDirectory && (it.path == base || it.path.startsWith(prefix)) }
}
