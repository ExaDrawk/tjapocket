package com.drawk.tjapocket

import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.DocumentsContract
import android.view.Gravity
import android.view.ViewGroup
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import android.widget.Toast
import androidx.appcompat.app.AppCompatActivity
import com.drawk.tjapocket.audio.AudioEngine
import com.drawk.tjapocket.core.TjaSong
import com.drawk.tjapocket.data.CourseMeta
import com.drawk.tjapocket.data.Prefs
import com.drawk.tjapocket.data.SongEntry
import com.drawk.tjapocket.data.SongLibrary
import com.drawk.tjapocket.ui.GameView
import com.drawk.tjapocket.ui.ResultView
import com.drawk.tjapocket.ui.SongSelectView
import com.drawk.tjapocket.ui.UiTheme

class MainActivity : AppCompatActivity() {

    private lateinit var library: SongLibrary
    private lateinit var prefs: Prefs
    private lateinit var audio: AudioEngine
    private lateinit var root: FrameLayout
    private var songSelect: SongSelectView? = null
    private var gameView: GameView? = null

    private var pendingZipUri: Uri? = null
    private var pendingTreeUri: Uri? = null
    private var pendingTjaUri: Uri? = null
    private var currentPlay: Pair<TjaSong, SongEntry>? = null
    private var currentCourseMeta: CourseMeta? = null

    private val openDocLauncher = registerForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) onFilePicked(uri)
    }
    private val openTreeLauncher = registerForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) onTreePicked(uri)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        library = SongLibrary(this)
        prefs = Prefs(this)
        audio = AudioEngine(this)
        audio.setSeVolume(prefs.seVol)
        root = FrameLayout(this)
        setContentView(root)
        showSongSelect()
        // handle opened-from intent (share/open with)
        handleIncomingIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        // debug hooks: adb shell am start ... --ez autoplay true --ef speed 2.0
        if (intent?.hasExtra("autoplay") == true) {
            prefs.autoPlay = intent.getBooleanExtra("autoplay", false)
        }
        if (intent?.hasExtra("speed") == true) {
            prefs.playbackSpeed = intent.getFloatExtra("speed", 1f).coerceIn(0.5f, 2f)
        }
        val uri = intent?.data ?: return
        if (intent.action == Intent.ACTION_SEND) {
            @Suppress("DEPRECATION")
            val shared = if (uri != null) uri else null
            if (shared != null) onFilePicked(shared)
        } else if (intent.action == Intent.ACTION_VIEW) {
            onFilePicked(uri)
        }
    }

    private fun showSongSelect() {
        gameView?.cleanup()
        gameView = null
        Thread {
            library.rescan()
            runOnUiThread {
                root.removeAllViews()
                val v = SongSelectView(this, library.songs,
                    onPlay = { song, course -> startPlay(song, course) },
                    onAddSongs = { showAddDialog() },
                    onSettings = { showSettingsDialog() })
                v.refresh()
                root.addView(v)
                songSelect = v
            }
        }.start()
    }

    // ---------- import ----------

    private fun showAddDialog() {
        val options = arrayOf("ZIPファイルを追加", "フォルダを追加", "TJAファイルを追加")
        AlertDialog.Builder(this)
            .setTitle("曲の追加")
            .setItems(options) { _, which ->
                when (which) {
                    0 -> openDocLauncher.launch(arrayOf("application/zip", "application/x-zip-compressed", "*/*"))
                    1 -> openTreeLauncher.launch(null)
                    2 -> openDocLauncher.launch(arrayOf("*/*"))
                }
            }
            .show()
    }

    private fun onFilePicked(uri: Uri) {
        val name = queryName(uri) ?: "file"
        pendingTjaUri = null; pendingZipUri = null
        if (name.endsWith(".zip", true)) {
            pendingZipUri = uri
            importZipConfirmed()
        } else if (name.endsWith(".tja", true)) {
            // ask: copy tja (audio alongside recommended) — single tja always copies
            AlertDialog.Builder(this)
                .setTitle("TJAファイル")
                .setMessage("音源(OGG/MP3)はTJAと同じ場所に必要です。\n音源込みで追加する場合は「ZIP」または「フォルダ」追加を使ってください。\nこのTJAをアプリフォルダにコピーしますか?")
                .setPositiveButton("コピーする") { _, _ ->
                    if (library.importSingleTja(uri, name)) {
                        toast("追加しました")
                        showSongSelect()
                    } else toast("追加に失敗しました")
                }
                .setNegativeButton("キャンセル", null)
                .show()
        } else {
            toast("TJA または ZIP を選んでください")
        }
    }

    private fun onTreePicked(uri: Uri) {
        pendingTreeUri = uri
        AlertDialog.Builder(this)
            .setTitle("フォルダを追加")
            .setMessage("TJAファイルをどこに置きますか?")
            .setPositiveButton("アプリフォルダにコピー") { _, _ ->
                takeUriPermission(uri)
                Thread {
                    val n = library.importTreeCopy(uri)
                    runOnUiThread {
                        toast(if (n > 0) "${n}曲を追加しました" else "TJAが見つかりませんでした")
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

    private fun importZipConfirmed() {
        val uri = pendingZipUri ?: return
        Thread {
            val name = queryName(uri) ?: "songs.zip"
            val n = library.importZip(uri, name)
            runOnUiThread {
                toast(if (n > 0) "${n}曲を追加しました" else "ZIP内にTJAが見つかりませんでした")
                showSongSelect()
            }
        }.start()
    }

    private fun takeUriPermission(uri: Uri) {
        try {
            contentResolver.takePersistableUriPermission(
                uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (e: Exception) {}
    }

    private fun queryName(uri: Uri): String? {
        return try {
            contentResolver.query(uri, null, null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(c.getColumnIndexOrThrow(android.provider.OpenableColumns.DISPLAY_NAME)) else null
            } ?: uri.lastPathSegment
        } catch (e: Exception) { uri.lastPathSegment }
    }

    private fun toast(msg: String) {
        Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }

    // ---------- play ----------

    private fun startPlay(entry: SongEntry, courseMeta: CourseMeta) {
        Thread {
            val song = library.loadSong(entry)
            val course = song?.courses?.firstOrNull {
                it.course.index == courseMeta.index && (courseMeta.index != 4 || it.course.label == courseMeta.label)
            } ?: song?.courses?.firstOrNull()
            if (song == null || course == null) {
                runOnUiThread { toast("譜面の読み込みに失敗しました") }
                return@Thread
            }
            val audioRef = library.resolveAudio(song, entry)
            audio.setSongVolume(prefs.songVol)
            val ok = audio.prepareSong(audioRef, prefs.playbackSpeed)
            runOnUiThread {
                currentPlay = song to entry
                currentCourseMeta = courseMeta
                root.removeAllViews()
                val gv = GameView(this, song, course, prefs, audio,
                    onFinish = { result -> showResult(result, song, courseMeta) },
                    onExit = { showSongSelect() })
                gv.audioReady = ok
                if (!ok && song.wave != null) {
                    toast("音源が見つかりません: ${song.wave}")
                }
                root.addView(gv, FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                gv.post { gv.startGame() }
                gameView = gv
                songSelect = null
            }
        }.start()
    }

    private fun showResult(result: com.drawk.tjapocket.core.PlayResult, song: TjaSong, courseMeta: CourseMeta) {
        audio.releaseSong()
        root.removeAllViews()
        val rv = ResultView(this, result, song.title, courseMeta.name,
            onRetry = {
                val entry = currentPlay?.second
                if (entry != null) startPlay(entry, courseMeta) else showSongSelect()
            },
            onBack = { showSongSelect() })
        root.addView(rv)
        gameView?.cleanup()
        gameView = null
    }

    override fun onBackPressed() {
        val gv = gameView
        if (gv != null) {
            gv.pause(true)
            return
        }
        if (songSelect != null) {
            if (songSelect?.closeCoursePane() == true) return
            // first screen: minimize instead of finishing? standard: exit
            moveTaskToBack(true)
            return
        }
        super.onBackPressed()
    }

    override fun onDestroy() {
        super.onDestroy()
        audio.release()
    }

    // ---------- settings ----------

    private fun showSettingsDialog() {
        val ctx = this
        val layout = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(UiTheme.run { ctx.dp(24f) }, UiTheme.run { ctx.dp(18f) }, UiTheme.run { ctx.dp(24f) }, UiTheme.run { ctx.dp(10f) })
            setBackgroundColor(UiTheme.Surface)
        }

        fun label(text: String): TextView = TextView(ctx).apply {
            this.text = text
            textSize = 17f
            setTextColor(UiTheme.Ink)
            setPadding(0, UiTheme.run { ctx.dp(18f) }, 0, UiTheme.run { ctx.dp(6f) })
        }

        val speedLabel = label("")
        val speedBar = SeekBar(ctx).apply {
            max = 35 // 0.5 .. 4.0 step 0.1
            progress = ((prefs.scrollSpeed - 0.5f) * 10).toInt().coerceIn(0, 35)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, fromUser: Boolean) {
                    val v = 0.5f + p / 10f
                    speedLabel.text = "譜面速度 x${"%.1f".format(v)}"
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        speedLabel.text = "譜面速度 x${"%.1f".format(prefs.scrollSpeed)}"
        layout.addView(speedLabel); layout.addView(speedBar)

        val offLabel = label("")
        val offBar = SeekBar(ctx).apply {
            max = 100 // -50..+50ms
            progress = prefs.inputOffsetMs + 50
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, fromUser: Boolean) {
                    offLabel.text = "入力タイミング補正 ${p - 50}ms"
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        offLabel.text = "入力タイミング補正 ${prefs.inputOffsetMs}ms"
        layout.addView(offLabel); layout.addView(offBar)

        layout.addView(label("曲の音量"))
        val volBar = SeekBar(ctx).apply {
            max = 100; progress = prefs.songVol
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, f: Boolean) { prefs.songVol = p }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        layout.addView(volBar)

        layout.addView(label("効果音の音量"))
        val seBar = SeekBar(ctx).apply {
            max = 100; progress = prefs.seVol
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(sb: SeekBar?, p: Int, f: Boolean) {
                    prefs.seVol = p; audio.setSeVolume(p)
                }
                override fun onStartTrackingTouch(sb: SeekBar?) {}
                override fun onStopTrackingTouch(sb: SeekBar?) {}
            })
        }
        layout.addView(seBar)

        fun toggle(labelText: String, get: () -> Boolean, set: (Boolean) -> Unit): TextView =
            TextView(ctx).apply {
                text = "$labelText: ${if (get()) "ON" else "OFF"}"
                textSize = 17f
                setTextColor(UiTheme.Ink)
                setPadding(0, UiTheme.run { ctx.dp(20f) }, 0, 0)
                setOnClickListener {
                    set(!get())
                    text = "$labelText: ${if (get()) "ON" else "OFF"}"
                }
            }

        layout.addView(toggle("オートプレイ", { prefs.autoPlay }, { prefs.autoPlay = it }))
        layout.addView(toggle("プレイ中の判定カウンタ表示", { prefs.showJudgeCounts }, { prefs.showJudgeCounts = it }))

        layout.addView(TextView(ctx).apply {
            text = "\n操作: 画面右半分=ドン / 左半分=カッ\nキーボード: F/D=ドン, J/K=カッ"
            textSize = 14f
            setTextColor(UiTheme.Muted)
        })

        AlertDialog.Builder(this)
            .setTitle("設定")
            .setView(layout)
            .setPositiveButton("閉じる") { _, _ ->
                prefs.scrollSpeed = 0.5f + speedBar.progress / 10f
                prefs.inputOffsetMs = offBar.progress - 50
            }
            .show()
    }
}
