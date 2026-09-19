package com.drawk.tjapocket

import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.drawk.tjapocket.audio.AudioEngine
import com.drawk.tjapocket.audio.AudioPrepareFailure
import com.drawk.tjapocket.audio.audioFailureDescription
import com.drawk.tjapocket.core.PlayResult
import com.drawk.tjapocket.core.ReplayEvent
import com.drawk.tjapocket.core.ReplayTape
import com.drawk.tjapocket.core.TjaCourse
import com.drawk.tjapocket.core.TjaSong
import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.data.Prefs
import com.drawk.tjapocket.data.PlayHistoryEntry
import com.drawk.tjapocket.data.ScoreStore
import com.drawk.tjapocket.data.SongEntry
import com.drawk.tjapocket.data.SongLibrary
import com.drawk.tjapocket.data.playHistoryKeyWithoutPlayerSuffix
import com.drawk.tjapocket.data.SongScanIssue
import com.drawk.tjapocket.skin.OpenTaikoSkin
import com.drawk.tjapocket.skin.OpenTaikoSkinStore
import com.drawk.tjapocket.ui.GameView
import com.drawk.tjapocket.ui.ResultView
import com.drawk.tjapocket.ui.SongSelectView
import com.drawk.tjapocket.ui.UiTheme
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

class MainActivity : AppCompatActivity() {

    private lateinit var library: SongLibrary
    private lateinit var scoreStore: ScoreStore
    private lateinit var prefs: Prefs
    private lateinit var audio: AudioEngine
    private lateinit var skinStore: OpenTaikoSkinStore
    private lateinit var root: FrameLayout
    private var songSelect: SongSelectView? = null
    private var gameView: GameView? = null
    private var openTaikoSkin: OpenTaikoSkin? = null
    private var activityVisible = false

    private var pendingZipUri: Uri? = null
    private var pendingTreeUri: Uri? = null
    private var currentPlay: Pair<TjaSong, SongEntry>? = null
    private var currentCourseMeta: CourseMeta? = null
    private var pendingReplayEvents: List<ReplayEvent>? = null
    private var pendingResult2: PlayResult? = null
    private var audioFailureDialogShowing = false
    private var reportedScanIssuesKey: String? = null

    private val openDocLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri -> if (uri != null) onFilePicked(uri) }

    private val openTjaLauncher = registerForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments()
    ) { uris -> if (uris.isNotEmpty()) onTjaFilesPicked(uris) }

    private val openTreeLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri -> if (uri != null) onTreePicked(uri) }

    private val openSkinTreeLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri -> if (uri != null) onSkinTreePicked(uri) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        library = SongLibrary(this)
        scoreStore = ScoreStore(this)
        prefs = Prefs(this)
        audio = AudioEngine(this)
        skinStore = OpenTaikoSkinStore(this)
        audio.setSeVolume(prefs.seVol)
        audio.setComboVolume(prefs.comboVol)
        audio.onPlaybackError = { failure ->
            runOnUiThread { handleAudioPlaybackError(failure) }
        }
        root = FrameLayout(this)
        setContentView(root)
        // OpenTaiko is a fullscreen game: hide the status and navigation bars
        // so overlays (clock, battery) never sit on the skin's UI.
        WindowCompat.setDecorFitsSystemWindows(window, false)
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller.hide(WindowInsetsCompat.Type.systemBars())
        showLibraryLoading()
        Thread {
            val loadedSkin = runCatching { skinStore.active() }.getOrNull()
            runOnUiThread {
                openTaikoSkin = loadedSkin
                applySkinHitSounds()
                handleIncomingIntent(intent)
                showSongSelect()
            }
        }.start()
    }

    /** Adopt the skin's own hit sounds; stock OpenTaiko skins ship Sounds/Taiko. */
    private fun applySkinHitSounds() {
        val skin = openTaikoSkin
        if (skin == null) {
            audio.loadSeOverride(null, null, null, null)
            return
        }
        // Combo voices: numbered files (OpenTaiko character convention) win over a
        // single file; both fall back to the synthesized chime.
        val voiceDir = skin.config.value("TjaPocket_SE_Combo_Voice_Dir").ifEmpty { "Sounds/Combo" }
        var comboVoices = skin.numberedSoundFiles(voiceDir)
        if (comboVoices.isEmpty()) {
            // OpenTaiko character layout: Characters/<dir>/Sounds/Combo/<n>.ogg
            for (dir in skin.directoryNames("Characters")) {
                comboVoices = skin.numberedSoundFiles("Characters/$dir/Sounds/Combo")
                if (comboVoices.isNotEmpty()) break
            }
        }
        val singleCombo = if (comboVoices.isEmpty()) {
            skin.soundFile(skin.config.value("TjaPocket_SE_Combo").ifEmpty { "Sounds/Combo/Combo.ogg" })
        } else null
        audio.loadSeOverride(
            don = skin.soundFile(skin.config.value("TjaPocket_SE_Don").ifEmpty { "Sounds/Taiko/dong.ogg" }),
            kat = skin.soundFile(skin.config.value("TjaPocket_SE_Ka").ifEmpty { "Sounds/Taiko/ka.ogg" }),
            balloon = skin.soundFile(skin.config.value("TjaPocket_SE_Balloon")),
            combo = singleCombo,
            comboVoices = comboVoices
        )
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        if (intent?.hasExtra("autoplay") == true) {
            prefs.autoPlay = intent.getBooleanExtra("autoplay", false)
        }
        if (intent?.hasExtra("speed") == true) {
            prefs.playbackSpeed = intent.getFloatExtra("speed", 1f).coerceIn(0.5f, 2f)
        }
        val source = intent ?: return
        val uri = if (source.action == Intent.ACTION_SEND) {
            if (Build.VERSION.SDK_INT >= 33) {
                source.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            } else {
                @Suppress("DEPRECATION")
                source.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
            } ?: source.data
        } else {
            source.data
        } ?: return
        if (source.action == Intent.ACTION_SEND || source.action == Intent.ACTION_VIEW) {
            onFilePicked(uri)
        }
    }

    private fun showSongSelect() {
        gameView?.cleanup()
        gameView = null
        showLibraryLoading()
        Thread {
            val ok = runCatching {
                library.rescan()
                openTaikoSkin?.preloadSongSelect()
            }.isSuccess
            runOnUiThread {
                if (!ok) {
                    showLibraryError()
                    return@runOnUiThread
                }
                val scanIssues = library.scanIssues.toList()
                val scanIssuesKey = scanIssues.joinToString("\n") { "${it.fileName}\u0000${it.detail}" }
                if (scanIssuesKey != reportedScanIssuesKey) {
                    reportedScanIssuesKey = scanIssuesKey
                    if (scanIssues.isNotEmpty()) toast(scanIssueNotice(scanIssues))
                }
                root.removeAllViews()
                val view = SongSelectView(
                    context = this,
                    songs = library.songs,
                    twoPlayerMode = prefs.twoPlayerMode,
                    onPlay = { entry, course -> startPlay(entry, course) },
                    onAddSongs = { showAddDialog() },
                    onSettings = { showSettingsDialog() },
                    onHistory = { showHistoryDialog() },
                    onDeleteSong = { confirmDeleteSong(it) },
                    bestScoreFor = { entry, index -> scoreStore.best(entry.id, index) },
                    lastPlayFor = { entry, index -> scoreStore.latestAttempt(entry.id, index) },
                    isFavorite = { entry -> prefs.isFavorite(entry.id) },
                    onToggleFavorite = { entry -> prefs.toggleFavorite(entry.id) },
                    skin = openTaikoSkin
                )
                view.refresh()
                root.addView(view)
                songSelect = view
            }
        }.start()
    }

    private fun showHistoryDialog() {
        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20f), dp(8f), dp(20f), dp(8f))
        }
        val history = scoreStore.history(includeP2 = prefs.twoPlayerMode)
        if (history.isEmpty()) {
            content.addView(TextView(this).apply {
                text = "履歴はありません"
                textSize = sp(16f)
                setTextColor(UiTheme.Muted)
                setPadding(0, dp(20f), 0, dp(20f))
            })
        } else {
            val dateFormat = SimpleDateFormat("MM/dd HH:mm", Locale.JAPAN)
            history.forEachIndexed { index, attempt ->
                val isP2 = attempt.key.endsWith("#p2")
                val baseKey = playHistoryKeyWithoutPlayerSuffix(attempt.key)
                val songId = baseKey.substringBeforeLast('#', baseKey)
                val courseIndex = baseKey.substringAfterLast('#', "").toIntOrNull()
                val song = library.songs.firstOrNull { it.id == songId }
                val course = courseIndex?.let { selected ->
                    song?.courses?.firstOrNull { it.index == selected }
                }
                val title = song?.title ?: "曲（ライブラリから削除済み）"
                val courseName = course?.name ?: courseIndex?.let { "コース ${it + 1}" } ?: "コース"
                val whenText = attempt.playedAt.takeIf { it > 0L }?.let { dateFormat.format(Date(it)) }
                val text = buildString {
                    if (isP2) append("【2P】")
                    append(title).append("  ").append(courseName)
                    if (whenText != null) append("  ").append(whenText)
                    append('\n')
                    append("スコア ").append(attempt.score)
                        .append("  良 ").append(attempt.perfect)
                        .append("  可 ").append(attempt.good)
                        .append("  不可 ").append(attempt.bad)
                    append('\n')
                    append("連打 ").append(attempt.rolls)
                        .append("  最大コンボ ").append(attempt.maxCombo)
                        .append("  魂 ").append(attempt.gauge.toInt()).append('%')
                        .append(if (attempt.cleared) "  クリア" else "  未クリア")
                }
                content.addView(TextView(this).apply {
                    this.text = text
                    textSize = sp(14f)
                    setTextColor(UiTheme.Ink)
                    setPadding(dp(12f), dp(11f), dp(12f), dp(11f))
                    background = UiTheme.rounded(UiTheme.Surface, 10f, UiTheme.Rule, 1f, this@MainActivity)
                    contentDescription =
                        "$title、$courseName、スコア ${attempt.score}、良 ${attempt.perfect}、可 ${attempt.good}、不可 ${attempt.bad}、連打 ${attempt.rolls}、最大コンボ ${attempt.maxCombo}、魂 ${attempt.gauge.toInt()}パーセント"
                }, LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                ).apply {
                    bottomMargin = if (index == history.lastIndex) 0 else dp(8f)
                })
            }
        }
        AlertDialog.Builder(this)
            .setTitle("プレイ履歴")
            .setView(ScrollView(this).apply {
                isFillViewport = true
                addView(content, ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                ))
            })
            .setPositiveButton("閉じる", null)
            .show()
    }

    private fun dp(value: Float): Int =
        (value * resources.displayMetrics.density + 0.5f).toInt()

    private fun sp(value: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, value, resources.displayMetrics)

    private fun showLibraryLoading() {
        root.removeAllViews()
        val view = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(UiTheme.Background)
        }
        view.addView(TextView(this).apply {
            text = "TJA POCKET"
            textSize = sp(24f)
            setTextColor(UiTheme.Ink)
        })
        view.addView(ProgressBar(this).apply {
            contentDescription = "曲を読み込み中"
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(18f) })
        view.addView(TextView(this).apply {
            text = "曲を読み込み中"
            textSize = sp(15f)
            setTextColor(UiTheme.Muted)
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(10f) })
        root.addView(view, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT
        ))
    }

    private fun showLibraryError() {
        root.removeAllViews()
        val view = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(24f), dp(24f), dp(24f), dp(24f))
            setBackgroundColor(UiTheme.Background)
        }
        view.addView(TextView(this).apply {
            text = "曲を読み込めませんでした"
            textSize = sp(20f)
            setTextColor(UiTheme.Ink)
        })
        view.addView(TextView(this).apply {
            text = "もう一度試してください"
            textSize = sp(14f)
            setTextColor(UiTheme.Muted)
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply { topMargin = dp(10f) })
        view.addView(TextView(this).apply {
            text = "再読み込み"
            textSize = sp(16f)
            gravity = Gravity.CENTER
            setTextColor(UiTheme.Ink)
            minWidth = dp(140f)
            minHeight = dp(52f)
            background = UiTheme.button(this@MainActivity, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 14f)
            setOnClickListener { showSongSelect() }
        }, LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT,
            dp(56f)
        ).apply { topMargin = dp(20f) })
        root.addView(view, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT
        ))
    }

    private fun confirmDeleteSong(song: SongEntry) {
        val isRef = song.treeUri != null
        AlertDialog.Builder(this)
            .setTitle(song.title)
            .setMessage(
                if (isRef) {
                    "このフォルダの参照をライブラリから解除しますか?\n元のファイルは削除されません。"
                } else {
                    "この曲をライブラリから削除しますか?\nコピーしたファイルも削除されます。"
                }
            )
            .setPositiveButton(if (isRef) "参照を解除" else "削除する") { _, _ ->
                Thread {
                    val ok = library.deleteSong(song)
                    runOnUiThread {
                        toast(if (ok) "削除しました" else "削除に失敗しました")
                        showSongSelect()
                    }
                }.start()
            }
            .setNegativeButton("キャンセル", null)
            .show()
    }

    private fun showAddDialog() {
        val options = arrayOf("ZIPファイルを追加", "フォルダを追加", "TJAと音源を追加")
        AlertDialog.Builder(this)
            .setTitle("曲の追加")
            .setItems(options) { _, which ->
                when (which) {
                    0 -> openDocLauncher.launch(arrayOf("application/zip", "application/x-zip-compressed", "*/*"))
                    1 -> openTreeLauncher.launch(null)
                    2 -> openTjaLauncher.launch(arrayOf("*/*"))
                }
            }
            .show()
    }

    private fun onFilePicked(uri: Uri) {
        val name = queryName(uri) ?: "file"
        pendingZipUri = null
        if (name.endsWith(".zip", true)) {
            pendingZipUri = uri
            importZipConfirmed()
        } else if (name.endsWith(".tja", true)) {
            AlertDialog.Builder(this)
                .setTitle("TJAファイル")
                .setMessage(
                    "音源(OGG/MP3)はTJAと同じ場所に必要です。\n" +
                        "音源込みで追加する場合は「ZIP」または「フォルダ」追加を使ってください。\n" +
                        "このTJAをアプリフォルダにコピーしますか?"
                )
                .setPositiveButton("コピーする") { _, _ ->
                    if (library.importSingleTja(uri, name)) {
                        toast("追加しました")
                        showSongSelect()
                    } else {
                        toast("追加に失敗しました")
                    }
                }
                .setNegativeButton("キャンセル", null)
                .show()
        } else {
            toast("TJA または ZIP を選んでください")
        }
    }

    private fun onTjaFilesPicked(uris: List<Uri>) {
        val files = uris.map { SongLibrary.ImportFile(it, queryName(it) ?: "file") }
            .filter { file ->
                file.name.endsWith(".tja", true) ||
                    file.name.endsWith(".ogg", true) ||
                    file.name.endsWith(".mp3", true) ||
                    file.name.endsWith(".wav", true) ||
                    file.name.endsWith(".flac", true) ||
                    file.name.endsWith(".m4a", true) ||
                    file.name.endsWith(".aac", true)
            }
        val tjaCount = files.count { it.name.endsWith(".tja", true) }
        if (tjaCount == 0) {
            toast("TJAファイルを1つ以上選んでください")
            return
        }
        val audioCount = files.size - tjaCount
        val message = if (audioCount > 0) {
            "TJA ${tjaCount}件、音源 ${audioCount}件を追加します。"
        } else {
            "TJA ${tjaCount}件を追加します。音源は選択されていません。"
        }
        AlertDialog.Builder(this)
            .setTitle("TJA追加")
            .setMessage(message)
            .setPositiveButton("追加") { _, _ ->
                Thread {
                    val count = library.importSelectedFiles(files)
                    runOnUiThread {
                        toast(if (count > 0) "${count}曲を追加しました" else "追加できるファイルがありません")
                        showSongSelect()
                    }
                }.start()
            }
            .setNegativeButton("キャンセル", null)
            .show()
    }

    private fun onTreePicked(uri: Uri) {
        pendingTreeUri = uri
        AlertDialog.Builder(this)
            .setTitle("フォルダを追加")
            .setMessage("TJAファイルをどこに置きますか?")
            .setPositiveButton("アプリフォルダにコピー") { _, _ ->
                takeUriPermission(uri)
                Thread {
                    val count = library.importTreeCopy(uri)
                    runOnUiThread {
                        toast(if (count > 0) "${count}曲を追加しました" else "TJAが見つかりませんでした")
                        showSongSelect()
                    }
                }.start()
            }
            .setNegativeButton("コピーせず参照する") { _, _ ->
                takeUriPermission(uri)
                library.addRefTree(uri)
                toast("フォルダを参照先として追加しました")
                showSongSelect()
            }
            .show()
    }

    private fun onSkinTreePicked(uri: Uri) {
        takeUriPermission(uri)
        toast("OpenTaikoスキンを読み込み中")
        Thread {
            val result = skinStore.importTree(uri)
            runOnUiThread {
                result.onSuccess {
                    root.removeAllViews()
                    openTaikoSkin?.close()
                    openTaikoSkin = skinStore.active()
                    applySkinHitSounds()
                    toast(if (openTaikoSkin != null) "OpenTaikoスキンを適用しました" else "スキンを読み込めませんでした")
                    showSongSelect()
                }.onFailure { error ->
                    toast(error.message ?: "OpenTaikoスキンを読み込めませんでした")
                }
            }
        }.start()
    }

    private fun importZipConfirmed() {
        val uri = pendingZipUri ?: return
        Thread {
            val name = queryName(uri) ?: "songs.zip"
            val count = library.importZip(uri, name)
            runOnUiThread {
                toast(if (count > 0) "${count}曲を追加しました" else "ZIP内にTJAが見つかりませんでした")
                showSongSelect()
            }
        }.start()
    }

    private fun takeUriPermission(uri: Uri) {
        runCatching {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
    }

    private fun queryName(uri: Uri): String? = runCatching {
        contentResolver.query(uri, null, null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                cursor.getString(cursor.getColumnIndexOrThrow(android.provider.OpenableColumns.DISPLAY_NAME))
            } else {
                null
            }
        } ?: uri.lastPathSegment
    }.getOrElse { uri.lastPathSegment }

    private fun toast(message: String) {
        Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
    }

    private fun scanIssueNotice(issues: List<SongScanIssue>): String {
        val first = issues.first()
        return buildString {
            append("読み込めない譜面: ").append(first.fileName)
            append("（").append(first.detail).append('）')
            if (issues.size > 1) append(" ほか").append(issues.size - 1).append("件")
        }
    }

    private fun startPlay(
        entry: SongEntry,
        courseMeta: CourseMeta,
        practiceModeOverride: Boolean? = null,
        replayMode: Boolean = false
    ) {
        val practiceMode = if (replayMode) false else practiceModeOverride ?: prefs.practiceMode
        Thread {
            val song = library.loadSong(entry)
            val course = song?.courses?.firstOrNull {
                it.course.index == courseMeta.index &&
                    (courseMeta.index != 4 || it.course.label == courseMeta.label)
            }
            if (song == null || course == null) {
                runOnUiThread { toast("譜面の読み込みに失敗しました") }
                return@Thread
            }
            val replay = if (replayMode) {
                scoreStore.latestReplay(entry.id, courseMeta.index, course)
            } else {
                null
            }
            if (replayMode && replay == null) {
                runOnUiThread { toast("この譜面のリプレイはありません") }
                return@Thread
            }
            val audioRef = library.resolveAudio(song, entry)
            val chartSongVolume =
                (prefs.songVol.coerceIn(0, 100) * song.songVolume / 100f).toInt().coerceIn(0, 100)
            val chartSeVolume =
                (prefs.seVol.coerceIn(0, 100) * song.seVolume / 100f).toInt().coerceIn(0, 100)
            audio.setSongVolume(chartSongVolume)
            audio.setSeVolume(chartSeVolume)
            val ok = audio.prepareSong(audioRef, prefs.playbackSpeed)
            if (!ok) {
                val failure = audio.lastPrepareFailure ?: AudioPrepareFailure.DECODE_FAILED
                audio.releaseSong()
                runOnUiThread {
                    if (replayMode) {
                        showGame(song, course, entry, courseMeta, practiceMode = false,
                            audioReady = false, replay = replay, replayMode = true)
                    } else {
                        showAudioUnavailable(entry, song, course, courseMeta, failure)
                    }
                }
                return@Thread
            }
            val playedEntry = if (replayMode) entry else library.recordPlay(entry) ?: entry
            runOnUiThread {
                showGame(song, course, playedEntry, courseMeta, practiceMode,
                    audioReady = true, replay = replay, replayMode = replayMode)
            }
        }.start()
    }

    private fun showAudioUnavailable(
        entry: SongEntry,
        song: TjaSong,
        course: TjaCourse,
        courseMeta: CourseMeta,
        failure: AudioPrepareFailure
    ) {
        AlertDialog.Builder(this)
            .setTitle("音源を再生できません")
            .setMessage(
                "${audioFailureDescription(failure, song.wave)}\n\n" +
                    "音源なしの練習として開始しますか？"
            )
            .setNegativeButton("曲一覧に戻る") { _, _ -> showSongSelect() }
            .setPositiveButton("無音で練習") { _, _ ->
                showGame(song, course, entry, courseMeta, practiceMode = true, audioReady = false)
            }
            .show()
    }

    private fun handleAudioPlaybackError(failure: AudioPrepareFailure) {
        if (audioFailureDialogShowing) return
        val view = gameView ?: return
        val current = currentPlay ?: return
        val courseMeta = currentCourseMeta ?: return
        audioFailureDialogShowing = true
        view.handleAudioPlaybackFailure()
        AlertDialog.Builder(this)
            .setTitle("音源を再生できません")
            .setMessage(
                "${audioFailureDescription(failure, current.first.wave)}\n\n" +
                    "音源なしの練習に切り替えますか？"
            )
            .setNegativeButton("曲一覧に戻る") { _, _ ->
                audioFailureDialogShowing = false
                showSongSelect()
            }
            .setPositiveButton("無音で続ける") { _, _ ->
                audioFailureDialogShowing = false
                view.continueWithoutAudio()
            }
            .setOnDismissListener { audioFailureDialogShowing = false }
            .show()
    }

    private fun showGame(
        song: TjaSong,
        course: TjaCourse,
        playedEntry: SongEntry,
        courseMeta: CourseMeta,
        practiceMode: Boolean,
        audioReady: Boolean,
        replay: ReplayTape? = null,
        replayMode: Boolean = false
    ) {
        currentPlay = song to playedEntry
        currentCourseMeta = courseMeta
        pendingReplayEvents = null
        pendingResult2 = null
        val onFinish2: ((PlayResult) -> Unit)? = if (prefs.twoPlayerMode) {
            { r2 -> pendingResult2 = r2 }
        } else null
        root.removeAllViews()
        var resultPracticeMode = practiceMode
        val view = GameView(
            this,
            song,
            course,
            prefs,
            audio,
            onFinish = { result ->
                showResult(result, song, course, courseMeta, resultPracticeMode,
                    pendingReplayEvents, replayMode, pendingResult2)
            },
            onExit = { showSongSelect() },
            practiceMode = practiceMode,
            onPracticeModeChanged = { resultPracticeMode = true },
            skin = openTaikoSkin,
            replay = replay,
            onReplayCaptured = { events -> pendingReplayEvents = events },
            onFinish2 = onFinish2,
            course2 = if (prefs.twoPlayerMode) {
                com.drawk.tjapocket.core.twoPlayerPartner(song.courses, course)
            } else null
        )
        view.audioReady = audioReady
        root.addView(view, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT,
            ViewGroup.LayoutParams.MATCH_PARENT
        ))
        view.post {
            view.startGame()
            if (!activityVisible) view.pause(byUser = false)
        }
        gameView = view
        songSelect = null
    }

    private fun showResult(
        result: PlayResult,
        song: TjaSong,
        course: TjaCourse,
        courseMeta: CourseMeta,
        practiceMode: Boolean,
        replayEvents: List<ReplayEvent>? = null,
        replayMode: Boolean = false,
        result2: PlayResult? = null
    ) {
        audio.releaseSong()
        val playedEntry = currentPlay?.second
        val newBest = if (replayMode) false else playedEntry?.let {
            scoreStore.record(
                it.id,
                courseMeta.index,
                result.score,
                result.fullCombo,
                result.allPerfect,
                practiceMode = practiceMode
            )
        } ?: false
        if (!replayMode) {
            result2?.let { r2 ->
                playedEntry?.let {
                    scoreStore.record(
                        it.id,
                        courseMeta.index,
                        r2.score,
                        r2.fullCombo,
                        r2.allPerfect,
                        practiceMode = practiceMode,
                        keySuffix = "#p2"
                    )
                }
            }
        }
        if (!replayMode) playedEntry?.let {
            scoreStore.recordAttempt(
                it.id,
                courseMeta.index,
                result,
                practiceMode = practiceMode
            )
        }
        if (!replayMode) {
            result2?.let { r2 ->
                playedEntry?.let {
                    scoreStore.recordAttempt(
                        it.id,
                        courseMeta.index,
                        r2,
                        practiceMode = practiceMode,
                        keySuffix = "#p2"
                    )
                }
            }
        }
        if (!replayMode && !practiceMode && replayEvents != null) {
            playedEntry?.let {
                scoreStore.recordReplay(it.id, courseMeta.index, course, replayEvents)
            }
        }
        val best = playedEntry?.let { scoreStore.best(it.id, courseMeta.index) } ?: -1
        val hasReplay = !practiceMode && playedEntry?.let {
            scoreStore.latestReplay(it.id, courseMeta.index, course) != null
        } == true
        root.removeAllViews()
        val view = ResultView(
            this,
            result,
            song.title,
            courseMeta.name,
            result2 = result2,
            onRetry = {
                currentPlay?.second?.let { startPlay(it, courseMeta, practiceMode) } ?: showSongSelect()
            },
            onBack = { showSongSelect() },
            skin = openTaikoSkin,
            courseIndex = courseMeta.index,
            courseLevel = courseMeta.level,
            bestScore = best,
            newBest = newBest,
            practiceMode = practiceMode,
            replayMode = replayMode,
            onReplay = if (hasReplay) {
                {
                    playedEntry?.let { startPlay(it, courseMeta, replayMode = true) }
                }
            } else null
        )
        root.addView(view)
        gameView?.cleanup()
        gameView = null
    }

    override fun onBackPressed() {
        gameView?.let {
            it.handleBackPress()
            return
        }
        if (songSelect != null) {
            if (songSelect?.closeCoursePane() == true) return
            moveTaskToBack(true)
            return
        }
        super.onBackPressed()
    }

    /** Keep the chart and song clock frozen while the Activity is hidden. */
    override fun onPause() {
        activityVisible = false
        gameView?.pause(byUser = false)
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        activityVisible = true
    }

    override fun onDestroy() {
        super.onDestroy()
        openTaikoSkin?.close()
        audio.onPlaybackError = null
        audio.release()
    }

    private fun showSettingsDialog() {
        // Scrollable so every row stays reachable on short screens.
        val scroll = ScrollView(this).apply {
            setPadding(dp(24f), dp(18f), dp(24f), dp(10f))
            setBackgroundColor(UiTheme.Surface)
        }
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        scroll.addView(layout)

        fun label(text: String): TextView = TextView(this).apply {
            this.text = text
            textSize = 17f
            setTextColor(UiTheme.Ink)
            setPadding(0, dp(18f), 0, dp(6f))
        }

        val scrollLabel = label("")
        val scrollBar = SeekBar(this).apply {
            max = 35
            progress = ((prefs.scrollSpeed - 0.5f) * 10).toInt().coerceIn(0, 35)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, value: Int, fromUser: Boolean) {
                    scrollLabel.text = "譜面速度 x${"%.1f".format(Locale.US, 0.5f + value / 10f)}"
                }
                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        scrollLabel.text = "譜面速度 x${"%.1f".format(Locale.US, prefs.scrollSpeed)}"
        layout.addView(scrollLabel)
        layout.addView(scrollBar)

        val playbackLabel = label("")
        val playbackBar = SeekBar(this).apply {
            max = 15
            progress = ((prefs.playbackSpeed.coerceIn(0.5f, 2f) - 0.5f) * 10).toInt()
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, value: Int, fromUser: Boolean) {
                    playbackLabel.text = "音源再生速度 x${"%.1f".format(Locale.US, 0.5f + value / 10f)}"
                }
                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        playbackLabel.text = "音源再生速度 x${"%.1f".format(Locale.US, prefs.playbackSpeed.coerceIn(0.5f, 2f))}"
        layout.addView(playbackLabel)
        layout.addView(playbackBar)

        val offsetLabel = label("")
        val offsetBar = SeekBar(this).apply {
            max = 198
            progress = (prefs.inputOffsetMs + 99).coerceIn(0, 198)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, value: Int, fromUser: Boolean) {
                    offsetLabel.text = "入力タイミング補正 ${value - 99}ms"
                }
                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        offsetLabel.text = "入力タイミング補正 ${prefs.inputOffsetMs}ms"
        layout.addView(offsetLabel)
        layout.addView(offsetBar)

        layout.addView(label("曲の音量"))
        val songVolumeBar = SeekBar(this).apply {
            max = 100
            progress = prefs.songVol
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, value: Int, fromUser: Boolean) {
                    prefs.songVol = value
                }
                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        layout.addView(songVolumeBar)

        layout.addView(label("効果音の音量"))
        val seVolumeBar = SeekBar(this).apply {
            max = 100
            progress = prefs.seVol
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, value: Int, fromUser: Boolean) {
                    prefs.seVol = value
                    audio.setSeVolume(value)
                }
                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        layout.addView(seVolumeBar)

        layout.addView(label("コンボ音の音量"))
        val comboVolumeBar = SeekBar(this).apply {
            max = 100
            progress = prefs.comboVol
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, value: Int, fromUser: Boolean) {
                    prefs.comboVol = value
                    audio.setComboVolume(value)
                }
                override fun onStartTrackingTouch(bar: SeekBar?) {}
                override fun onStopTrackingTouch(bar: SeekBar?) {}
            })
        }
        layout.addView(comboVolumeBar)

        fun toggle(
            labelText: String,
            get: () -> Boolean,
            set: (Boolean) -> Unit
        ): TextView = TextView(this).apply {
            text = "$labelText: ${if (get()) "ON" else "OFF"}"
            textSize = 17f
            setTextColor(UiTheme.Ink)
            setPadding(0, dp(20f), 0, 0)
            setOnClickListener {
                set(!get())
                text = "$labelText: ${if (get()) "ON" else "OFF"}"
            }
        }

        fun cycleSetting(
            labelText: String,
            values: List<String>,
            labels: Map<String, String>,
            get: () -> String,
            set: (String) -> Unit
        ): TextView = TextView(this).apply {
            fun currentText(): String {
                val value = get()
                val shown = if (value.isEmpty()) "スキン既定" else labels[value] ?: value
                return "$labelText: $shown"
            }
            text = currentText()
            textSize = 17f
            setTextColor(UiTheme.Ink)
            setPadding(0, dp(20f), 0, 0)
            setOnClickListener {
                val index = values.indexOf(get())
                set(values[(index + 1) % values.size])
                text = currentText()
            }
        }

        layout.addView(toggle("オートプレイ", { prefs.autoPlay }, { prefs.autoPlay = it }))
        layout.addView(toggle("練習モード（記録しない）", { prefs.practiceMode }, { prefs.practiceMode = it }))
        layout.addView(cycleSetting(
            "太鼓の動き",
            listOf("", "flash", "bounce", "none"),
            mapOf("" to "スキン既定", "flash" to "フラッシュ", "bounce" to "バウンス", "none" to "なし"),
            { prefs.drumMotion },
            { prefs.drumMotion = it }
        ))
        layout.addView(cycleSetting(
            "パーティクル",
            listOf("", "normal", "few", "none"),
            mapOf("" to "スキン既定", "normal" to "普通", "few" to "少ない", "none" to "なし"),
            { prefs.drumParticles },
            { prefs.drumParticles = it }
        ))
        layout.addView(toggle("プレイ中の判定カウンタ表示", { prefs.showJudgeCounts }, { prefs.showJudgeCounts = it }))
        layout.addView(toggle("タッチ操作エリアを表示", { prefs.showTouchAreas }, { prefs.showTouchAreas = it }))

        val loaded = openTaikoSkin
        layout.addView(TextView(this).apply {
            text = if (loaded == null) "OpenTaikoスキン: 未選択" else "OpenTaikoスキン: ${loaded.config.name}"
            textSize = 16f
            setTextColor(UiTheme.Ink)
            setPadding(0, dp(22f), 0, dp(8f))
        })
        layout.addView(TextView(this).apply {
            text = "OpenTaikoスキンを読み込む"
            textSize = 16f
            gravity = Gravity.CENTER
            setTextColor(UiTheme.Ink)
            minHeight = dp(52f)
            background = UiTheme.button(this@MainActivity, UiTheme.SurfaceRaised, UiTheme.SurfaceStrong, UiTheme.Rule, 0f)
            contentDescription = "SkinConfig.iniを含むOpenTaikoスキンフォルダを選択"
            setOnClickListener { openSkinTreeLauncher.launch(null) }
        })
        layout.addView(TextView(this).apply {
            text = "SkinConfig.ini と Graphics/5_Game を含むフォルダを選択"
            textSize = 13f
            setTextColor(UiTheme.Muted)
            setPadding(0, dp(6f), 0, 0)
        })
        layout.addView(TextView(this).apply {
            text = "\n操作: 画面下部の太鼓の面=ドン / そのほか=カッ\nキーボード: F/D=ドン, J/K=カッ"
            textSize = 14f
            setTextColor(UiTheme.Muted)
        })

        AlertDialog.Builder(this)
            .setTitle("設定")
            .setView(scroll)
            .setPositiveButton("閉じる") { _, _ ->
                prefs.scrollSpeed = 0.5f + scrollBar.progress / 10f
                prefs.inputOffsetMs = offsetBar.progress - 99
                prefs.playbackSpeed = 0.5f + playbackBar.progress / 10f
                // Rebuild the song select so toggles such as 練習モード take effect.
                showSongSelect()
            }
            .show()
    }
}
