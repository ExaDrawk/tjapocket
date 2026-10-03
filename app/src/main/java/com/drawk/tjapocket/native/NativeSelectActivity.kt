package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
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
import android.view.SurfaceHolder
import android.view.SurfaceView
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
import java.util.ArrayDeque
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
    private var handle = 0L
    private var rendering = false
    private var rasterWorker: NativeMenuRasterWorker? = null
    private lateinit var surface: SurfaceView
    private var importButton: TextView? = null
    private var skinButton: TextView? = null
    private var importing = false
    private var loading = true
    private var difficultyPending = false
    private var activityResumed = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private var resolvedSkinDir: String? = null
    private var sharedImportHandled = false
    private val importCancelled = AtomicBoolean(false)
    @Volatile private var activityDestroyed = false
    private lateinit var chartRootDirectory: File
    private var requestedRefreshRateHz = 0f
    private val frameRateMeter = ChoreographerRateMeter()

    // SelectSkin remains in OpenTaiko's 1920x1080 logical space. Raster density
    // follows the display budget; the native raster runs away from the UI thread.
    private var renderWidth = 1920
    private var renderHeight = 1080

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        sharedImportHandled = savedInstanceState?.getBoolean("sharedImportHandled") ?: false
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        NativeWindow.enterFullscreen(window)
        window.setFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        surface = SurfaceView(this)
        surface.isClickable = true
        surface.setOnTouchListener { view, event -> handleTouch(event, view) }
        surface.holder.addCallback(SurfaceCallback())
        val root = android.widget.FrameLayout(this)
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
        val density = resources.displayMetrics.density
        val importButtonSize = (48 * density).toInt()
        val addButton = TextView(this).apply {
            text = "＋"
            textSize = 28f
            typeface = android.graphics.Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            contentDescription = "曲を追加"
            isClickable = true
            isFocusable = true
            minWidth = importButtonSize
            minHeight = importButtonSize
            android.util.TypedValue().let { value ->
                if (theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, value, true)) {
                    setBackgroundResource(value.resourceId)
                }
            }
            setOnClickListener { openChartFolderPicker() }
        }
        importButton = addButton
        root.addView(
            addButton,
            android.widget.FrameLayout.LayoutParams(
                importButtonSize,
                importButtonSize,
                Gravity.BOTTOM or Gravity.END,
            ).apply {
                marginEnd = (18 * density).toInt()
                bottomMargin = (18 * density).toInt()
            },
        )
        val themeButton = TextView(this).apply {
            text = "スキン"
            textSize = 14f
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
            contentDescription = "スキンを変更"
            setBackgroundColor(0x99000000.toInt())
            isClickable = true
            isFocusable = true
            minHeight = importButtonSize
            setOnClickListener { openSkinPicker() }
        }
        skinButton = themeButton
        root.addView(themeButton, android.widget.FrameLayout.LayoutParams(
            (80 * density).toInt(), importButtonSize, Gravity.BOTTOM or Gravity.START,
        ).apply { marginStart = (18 * density).toInt(); bottomMargin = (18 * density).toInt() })
        setContentView(root)

        val defaultChartRoot = getExternalFilesDir(null) ?: filesDir
        val chartRoot = if (BuildConfig.DEBUG) {
            intent.getStringExtra(EXTRA_DEBUG_CHART_ROOT)?.let { requested ->
                canonicalChartRoot(defaultChartRoot, requested)
                    ?: throw IllegalArgumentException("Debug chart root must be an existing directory inside app external files")
            } ?: defaultChartRoot
        } else {
            defaultChartRoot
        }
        chartRootDirectory = chartRoot
        addButton.isEnabled = false
        themeButton.isEnabled = false
        themeButton.text = "…"
        SELECT_EXECUTOR.execute {
            val startedNs = System.nanoTime()
            val result = runCatching {
                val skinDir = if (BuildConfig.DEBUG) intent.getStringExtra("skinDir") ?: skinDirOrDefault()
                    else skinDirOrDefault()
                val createdHandle = synchronized(selectSessionLifecycleLock) {
                    NativeBridge.nativeCreateSelectFromRoot(skinDir, chartRoot.absolutePath)
                }
                if (createdHandle == 0L) throw IOException("Cannot load song library")
                attachSave()
                skinDir to createdHandle
            }
            if (BuildConfig.DEBUG) android.util.Log.i("TjaSelect", "session loadMs=${(System.nanoTime() - startedNs) / 1_000_000L}")
            mainHandler.post {
                loading = false
                if (activityDestroyed || isFinishing) {
                    result.getOrNull()?.let { (_, created) -> retireSelect(created) }
                    return@post
                }
                result.onSuccess { (skinDir, created) ->
                    resolvedSkinDir = skinDir
                    handle = created
                    addButton.isEnabled = true
                    themeButton.isEnabled = true
                    themeButton.text = "スキン"
                    if (BuildConfig.DEBUG) android.util.Log.i("TjaSkin", "screen=select id=${NativeSkin.selectedId(this)} path=$skinDir")
                    showScanIssues()
                    startRender()
                    importSharedIntent(intent)
                }.onFailure {
                    AlertDialog.Builder(this)
                        .setMessage("曲一覧を開けません")
                        .setPositiveButton("再試行") { _, _ -> recreate() }
                        .setNegativeButton("閉じる") { _, _ -> finish() }
                        .setNeutralButton("スキンを変更") { _, _ -> openSkinPicker() }
                        .show()
                }
            }
        }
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
        if (handle == 0L || !activityResumed || rendering || !surface.holder.surface.isValid) return
        val logical = IntArray(2)
        check(NativeBridge.nativeMenuResolution(handle, false, logical))
        val raster = menuRenderResolution(logical[0], logical[1])
        renderWidth = raster.first
        renderHeight = raster.second
        if (BuildConfig.DEBUG) {
            android.util.Log.i("TjaRefresh", "screen=select raster=${renderWidth}x$renderHeight")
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
        rasterWorker?.resume()
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun doFrame(frameTimeNanos: Long) {
        if (!rendering) return
        val workStartNanos = if (BuildConfig.DEBUG) System.nanoTime() else 0L
        val worker = rasterWorker
        if (worker != null && surface.holder.surface.isValid) {
            worker.request(frameTimeNanos)
            val bmp = worker.latestBitmap()
            val canvas = if (android.os.Build.VERSION.SDK_INT >= 26) surface.holder.lockHardwareCanvas() else surface.holder.lockCanvas()
            if (canvas != null) {
                try {
                    canvas.drawColor(android.graphics.Color.BLACK)
                    if (bmp != null) {
                        val scale = minOf(canvas.width.toFloat() / renderWidth, canvas.height.toFloat() / renderHeight)
                        val offsetX = (canvas.width - renderWidth * scale) / 2f
                        val offsetY = (canvas.height - renderHeight * scale) / 2f
                        canvas.save()
                        canvas.translate(offsetX, offsetY)
                        canvas.scale(scale, scale)
                        canvas.drawBitmap(bmp, 0f, 0f, null)
                        canvas.restore()
                    }
                } finally {
                    try { surface.holder.unlockCanvasAndPost(canvas) } catch (_: Exception) {}
                }
            }
        }
        if (BuildConfig.DEBUG) {
            frameRateMeter.record(frameTimeNanos, requestedRefreshRateHz, System.nanoTime() - workStartNanos)?.let {
                logScreenFrameWindow("select", it)
            }
        }
        Choreographer.getInstance().postFrameCallback(this)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        return handleTouch(event)
    }

    private fun handleTouch(event: MotionEvent, clickView: android.view.View? = null): Boolean {
        if (importing || loading || difficultyPending) return true
        if (handle == 0L) return super.onTouchEvent(event)
        if (event.actionMasked == MotionEvent.ACTION_DOWN) {
            val navigation = selectTouchNavigation(window.decorView.width, event.x)
            if (BuildConfig.DEBUG) {
                android.util.Log.i(
                    "TjaSelectInput",
                    "x=${event.x} viewWidth=${window.decorView.width} action=$navigation",
                )
            }
            when (navigation) {
                -1 -> {
                    NativeBridge.nativeSelectMove(handle, -1)
                    logSelectTouch(event.x, navigation)
                }
                1 -> {
                    NativeBridge.nativeSelectMove(handle, 1)
                    logSelectTouch(event.x, navigation)
                }
                0 -> decide()
                null -> return true
            }
            clickView?.performClick()
            return true
        }
        return true
    }

    private fun logSelectTouch(x: Float, navigation: Int) {
        if (BuildConfig.DEBUG) {
            android.util.Log.i(
                "TjaSelectInput",
                "x=$x viewWidth=${window.decorView.width} action=$navigation " +
                    "cursor=${NativeBridge.nativeSelectCursor(handle)}",
            )
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if ((importing || loading || difficultyPending) && keyCode != KeyEvent.KEYCODE_BACK) return true
        if (handle == 0L) return super.onKeyDown(keyCode, event)
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_LEFT -> {
                NativeBridge.nativeSelectMove(handle, -1); return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT -> {
                NativeBridge.nativeSelectMove(handle, 1); return true
            }
            KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_SPACE -> {
                decide(); return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun decide() {
        if (difficultyPending) return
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
                if (!audio.isNullOrEmpty()) putExtra(NativeDifficultyActivity.EXTRA_AUDIO, audio)
                putExtra(
                    NativeDifficultyActivity.EXTRA_AUTO_PLAY,
                    intent.getBooleanExtra(NativeDifficultyActivity.EXTRA_AUTO_PLAY, false)
                )
            }
            val transitionStartNanos = System.nanoTime()
            next.putExtra(NativeDifficultyActivity.EXTRA_SELECT_HANDLE, handle)
            next.putExtra(NativeDifficultyActivity.EXTRA_SELECT_EPOCH, transitionStartNanos)
            MenuTransitionFrameStore.publish(rasterWorker?.latestBitmap(),
                transitionStartNanos, renderWidth, renderHeight, selectUnderlay = true)
            startActivity(next)
            NativeWindow.suppressActivityTransition(this)
        }
    }

    private fun openChartFolderPicker() {
        if (importing) return
        AlertDialog.Builder(this)
            .setTitle("曲を追加")
            .setItems(arrayOf("フォルダから追加", "ZIPから追加")) { _, choice ->
                if (choice == 0) openChartTreePicker() else openZipPicker()
            }
            .show()
    }

    private fun openSkinPicker() {
        if (loading || importing) return
        val selected = NativeSkin.selectedId(this)
        val labels = builtinSkins.map { it.label }.toTypedArray()
        AlertDialog.Builder(this).setTitle("スキン")
            .setSingleChoiceItems(labels, builtinSkins.indexOfFirst { it.id == selected }) { dialog, index ->
                val choice = builtinSkins[index]
                dialog.dismiss()
                if (choice.id == selected) return@setSingleChoiceItems
                NativeSkin.select(this, choice.id)
                intent.removeExtra("skinDir")
                recreate()
            }.show()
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
            .onFailure { Toast.makeText(this, "フォルダを開けません", Toast.LENGTH_SHORT).show() }
    }

    private fun openZipPicker() {
        val picker = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            putExtra(
                EXTRA_INITIAL_URI,
                DocumentsContract.buildDocumentUri(
                    EXTERNAL_STORAGE_DOCUMENTS_AUTHORITY,
                    "primary:Documents",
                ),
            )
        }
        runCatching { startActivityForResult(picker, REQUEST_IMPORT_ARCHIVE) }
            .onFailure { Toast.makeText(this, "ZIPファイルを開けません", Toast.LENGTH_SHORT).show() }
    }

    @Deprecated("Uses the platform Storage Access Framework result contract for minSdk 24")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        val treeUri = data?.data ?: return
        if (resultCode != RESULT_OK) return
        when (requestCode) {
            REQUEST_IMPORT_FOLDER -> importChartFolder(treeUri)
            REQUEST_IMPORT_ARCHIVE -> importChartArchive(treeUri)
        }
    }

    private fun importChartFolder(treeUri: Uri) {
        startLibraryImport { copyDocumentTree(treeUri, File(chartRootDirectory, "imports")) }
    }

    private fun importChartArchive(archiveUri: Uri) {
        startLibraryImport { copyZipArchive(archiveUri, File(chartRootDirectory, "imports")) }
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
                throw SharedImportException("TJAまたはZIPファイルを共有してください")
            }
            val files = uris.map { uri -> uri to documentDisplayName(uri) }
            if (files.size == 1 && files[0].second.endsWith(".zip", ignoreCase = true)) {
                copyZipArchive(files[0].first, File(chartRootDirectory, "imports"))
            } else {
                copySharedCharts(files, File(chartRootDirectory, "imports"))
            }
        }
    }

    private fun documentDisplayName(uri: Uri): String = contentResolver.query(
        uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null,
    )?.use { cursor ->
        if (cursor.moveToFirst()) cursor.getString(0) else null
    }?.takeIf { it.isNotBlank() } ?: throw IOException("Missing shared filename")

    private fun copySharedCharts(files: List<Pair<Uri, String>>, importRoot: File): FolderImportResult {
        if (files.none { it.second.endsWith(".tja", ignoreCase = true) } ||
            files.any { it.second.endsWith(".zip", ignoreCase = true) }
        ) throw SharedImportException("TJAと音源、またはZIPを1つ共有してください")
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
        if (importing || loading || activityDestroyed) return
        val chartRoot = chartRootDirectory
        val skinDir = resolvedSkinDir ?: return
        importing = true
        skinButton?.isEnabled = false
        importCancelled.set(false)
        importButton?.apply {
            isEnabled = false
            text = "…"
        }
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
                skinButton?.isEnabled = true
                importButton?.apply {
                    isEnabled = true
                    text = "＋"
                }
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
                    Toast.makeText(this, message, if (scanWarning == null) Toast.LENGTH_SHORT else Toast.LENGTH_LONG).show()
                }.onFailure { error ->
                    if (BuildConfig.DEBUG) android.util.Log.w("TjaImport", "failed type=${error.javaClass.simpleName}")
                    val message = when (error) {
                        is NoChartsImportedException -> "TJAファイルが見つかりません"
                        is ZipImportException -> error.message ?: "ZIPを展開できませんでした"
                        is SharedImportException -> error.message ?: "共有ファイルを開けません"
                        else -> "曲を取り込めませんでした"
                    }
                    Toast.makeText(this, message, Toast.LENGTH_LONG).show()
                }
            }
        }
    }

    private fun showScanIssues() {
        val message = currentScanIssueMessage() ?: return
        Toast.makeText(this, message, Toast.LENGTH_LONG).show()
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

    private fun copyZipArchive(archiveUri: Uri, importRoot: File): FolderImportResult {
        val metadata = contentResolver.query(
            archiveUri,
            arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE),
            null,
            null,
            null,
        )?.use { cursor ->
            if (!cursor.moveToFirst()) null else {
                val nameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val sizeIndex = cursor.getColumnIndex(OpenableColumns.SIZE)
                if (nameIndex < 0) throw ZipImportException("ZIPファイル名を取得できません")
                cursor.getString(nameIndex.coerceAtLeast(0)) to
                    if (sizeIndex < 0 || cursor.isNull(sizeIndex)) -1L else cursor.getLong(sizeIndex)
            }
        }
        val archiveName = safeImportedFileName(metadata?.first.orEmpty())
        if (!archiveName.endsWith(".zip", ignoreCase = true)) {
            throw ZipImportException("ZIPファイルを選んでください")
        }
        if (metadata?.second?.let { it > MAX_IMPORT_ARCHIVE_BYTES } == true) {
            throw ZipImportException("ZIPファイルが大きすぎます")
        }
        if (!importRoot.isDirectory && !importRoot.mkdirs()) throw IOException("Cannot create import folder")
        val folderName = archiveName.dropLast(4)
        val destination = File(importRoot, "${safeImportedFileName(folderName)}-${System.currentTimeMillis()}")
        val temporaryArchive = File(cacheDir, "tjapocket-${System.nanoTime()}.zip")
        return try {
            copyUriFile(archiveUri, temporaryArchive, MAX_IMPORT_ARCHIVE_BYTES)
            val extractedFiles = NativeBridge.nativeExtractSongZip(
                temporaryArchive.absolutePath,
                destination.absolutePath,
            )
            if (extractedFiles < 0) throw ZipImportException("ZIPを安全に展開できませんでした")
            val charts = countImportedCharts(destination)
            if (charts == 0) throw NoChartsImportedException()
            FolderImportResult(destination, charts)
        } catch (error: Exception) {
            destination.deleteRecursively()
            throw error
        } finally {
            temporaryArchive.delete()
        }
    }

    private fun countImportedCharts(root: File): Int {
        val pending = ArrayDeque<Pair<File, Int>>()
        pending.add(root to 0)
        var visited = 0
        var charts = 0
        while (pending.isNotEmpty()) {
            if (importCancelled.get()) throw InterruptedIOException("import cancelled")
            val (directory, depth) = pending.removeLast()
            if (depth > MAX_IMPORT_DEPTH) throw ZipImportException("ZIPフォルダが深すぎます")
            val children = directory.listFiles() ?: throw IOException("Cannot scan extracted ZIP")
            for (child in children) {
                visited++
                if (visited > MAX_IMPORT_ENTRIES) throw ZipImportException("ZIP内のファイルが多すぎます")
                if (child.isDirectory) pending.add(child to depth + 1)
                else if (child.isFile && child.extension.equals("tja", ignoreCase = true)) charts++
            }
        }
        return charts
    }

    override fun onPause() {
        super.onPause()
        activityResumed = false
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
    }

    override fun onResume() {
        difficultyPending = false
        // Returning from a separately opened shared file must not use its session.
        if (!loading && !importing && handle != 0L && NativeBridge.nativeSelectCursor(handle) < 0) {
            super.onResume()
            recreate()
            return
        }
        if (BuildConfig.DEBUG && handle != 0L) {
            android.util.Log.i("TjaSelect", "hudDebug=${runCatching { NativeBridge.nativeSelectHudDebug() }.getOrNull()}")
        }
        super.onResume()
        activityResumed = true
        requestHighRefresh(surface.holder.surface.takeIf { it.isValid })
        startRender()
    }

    override fun onDestroy() {
        activityDestroyed = true
        importCancelled.set(true)
        super.onDestroy()
        rendering = false
        Choreographer.getInstance().removeFrameCallback(this)
        rasterWorker?.pause()
        if (handle != 0L) {
            val renderHandle = handle
            handle = 0
            rasterWorker?.close() ?: retireSelect(renderHandle)
        }
    }

    private inner class SurfaceCallback : SurfaceHolder.Callback {
        override fun surfaceCreated(holder: SurfaceHolder) {
            requestHighRefresh(holder.surface)
            startRender()
        }
        override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
            requestHighRefresh(holder.surface)
        }
        override fun surfaceDestroyed(holder: SurfaceHolder) {
            rendering = false
            frameRateMeter.reset()
            Choreographer.getInstance().removeFrameCallback(this@NativeSelectActivity)
            rasterWorker?.pause()
        }
    }

    private fun requestHighRefresh(surface: android.view.Surface?) {
        requestedRefreshRateHz = NativeWindow.requestHighRefresh(window, surface, "select")?.requestedHz ?: 0f
    }

    companion object {
        const val EXTRA_DEBUG_CHART_ROOT = "debugChartRoot"
        private const val EXTRA_INITIAL_URI = "android.provider.extra.INITIAL_URI"
        private const val EXTERNAL_STORAGE_DOCUMENTS_AUTHORITY = "com.android.externalstorage.documents"
        private const val REQUEST_IMPORT_FOLDER = 0x544A
        private const val REQUEST_IMPORT_ARCHIVE = 0x544B
        private const val MAX_IMPORT_DEPTH = 64
        private const val MAX_IMPORT_ENTRIES = 50_000
        private const val MAX_IMPORT_BYTES = 8L * 1024L * 1024L * 1024L
        private const val MAX_IMPORT_ARCHIVE_BYTES = 512L * 1024L * 1024L
        private val selectSessionLifecycleLock = Any()
        private val SELECT_EXECUTOR = Executors.newSingleThreadExecutor { task ->
            Thread(task, "tja-select-library")
        }
    }
}

/** OpenTaiko selection uses left/right navigation; only the centre decides. */
internal fun selectTouchNavigation(viewWidth: Int, viewX: Float): Int? {
    if (viewWidth <= 0 || !viewX.isFinite() || viewX < 0f || viewX > viewWidth) return null
    return when {
        viewX < viewWidth / 3f -> -1
        viewX > viewWidth * 2f / 3f -> 1
        else -> 0
    }
}

private data class FolderImportResult(val directory: File, val chartCount: Int)
private data class ImportCompletion(val folder: FolderImportResult, val handle: Long)
private class NoChartsImportedException : IOException()
private class ZipImportException(message: String) : IOException(message)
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

internal fun canonicalChartRoot(root: File, requestedPath: String): File? {
    val base = runCatching { root.canonicalPath }.getOrNull() ?: return null
    val candidate = runCatching { File(requestedPath).canonicalFile }.getOrNull() ?: return null
    val prefix = if (base.endsWith(File.separator)) base else base + File.separator
    return candidate.takeIf { it.isDirectory && (it.path == base || it.path.startsWith(prefix)) }
}
