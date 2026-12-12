package com.drawk.tjapocket.native

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.net.Uri
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.*
import java.io.File
import androidx.core.net.toUri
import androidx.core.graphics.drawable.toDrawable
import android.annotation.SuppressLint

/** Song-oriented management; chart dependencies travel together. */
class NativeSongsActivity : Activity() {
    private lateinit var storage: NativeSongStorage
    private lateinit var folder: File
    private lateinit var page: LinearLayout
    private var previewPlayer: android.media.MediaPlayer? = null
    private var selected=linkedSetOf<File>()
    private var filesMode=false
    private var kind="Songs"
    private var assetBatch:NativeAssetImporter.Batch?=null
    private var pendingAssetUris=arrayListOf<String>()
    private var pendingAssetMode:Int?=null
    private var pendingAssetFolder=""
    private var library=org.json.JSONObject()
    private var libraryReady=false
    private var genreFilter: String?=null
    private val undo=mutableListOf<Pair<NativeSongStorage,NativeSongStorage.Deleted>>()
    private var busy=false
    private var folderProgress: AlertDialog?=null
    private var pendingImportUris = arrayListOf<String>()
    private var pendingImportFolder = false
    private var pendingImportTarget: String? = null
    private var discovery:NativeSongDiscovery.Scan?=null
    private var discoveryCancel=java.util.concurrent.atomic.AtomicBoolean(false)
    private var discoveryUri:String?=null
    private var discoveryDialog:AlertDialog?=null
    private var discoveredSelection:List<NativeSongDiscovery.Candidate>?=null

    private var query=""
    private val previewTypefaces=HashMap<String,android.graphics.Typeface>()
    private var fileSort=0
    private var sortDescending=false
    private var showHidden=false
    private var visibleSongs=listOf<File>()
    private data class FileInfo(val file:File,val name:String,val directory:Boolean,val type:NativeChrome.FileKind,val size:Long,val modified:Long,val subtitle:String,val genre:String?,val color:Int?){val sortName=name.lowercase(java.util.Locale.ROOT);val extension=file.extension.lowercase(java.util.Locale.ROOT)}
    private data class DirectorySnapshot(val key:String,val files:List<FileInfo>,val sort:Int,val descending:Boolean)
    private var directorySnapshot:DirectorySnapshot?=null
    private var directoryRequest=0
    private var directoryTask:java.util.concurrent.Future<*>?=null
    private val directoryExecutor=java.util.concurrent.Executors.newSingleThreadExecutor {job->Thread(job,"TjaFileList")}
    private val fileScanCount=java.util.concurrent.atomic.AtomicInteger()
    private var rowCreateCount=0
    private var rowBindCount=0
    private var resumedBefore=false
    private var backCallback: android.window.OnBackInvokedCallback?=null
    override fun attachBaseContext(base: android.content.Context)=super.attachBaseContext(NativeLanguage.wrap(base))
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        NativeWindow.configureNoActivityTransitions(this)
        NativeWindow.enterFullscreen(window)
        NativeStorageGate.screen(this, NativeStorageGate.Policy.CLOSE) { it } ?: return
        kind=(state?.getString("kind") ?: intent.getStringExtra("kind")).takeIf {it in NativeFolderSources.kinds} ?: "Songs"
        val sourceId=state?.getString("source") ?: intent.getStringExtra("source")
        val source=NativeFolderSources.sources(NativeContent.root(this),kind).firstOrNull { it.id==sourceId }
        storage=NativeSongStorage(this,source,kind)
        folder=storage.root
        (state?.getString("folder") ?: intent.getStringExtra("folder"))?.let {path->folder=runCatching {storage.resolve(path)}.getOrNull()?.takeIf {it.isDirectory && storage.owns(it)} ?: storage.root}
        pendingImportUris = state?.getStringArrayList("pendingImportUris") ?: arrayListOf()
        pendingImportFolder = state?.getBoolean("pendingImportFolder") ?: false
        pendingImportTarget = state?.getString("pendingImportTarget")
        query=state?.getString("query") ?: ""
        fileSort=state?.getInt("fileSort") ?: 0
        sortDescending=state?.getBoolean("sortDescending") ?: false
        showHidden=state?.getBoolean("showHidden") ?: false
        pendingAssetUris=state?.getStringArrayList("pendingAssetUris") ?: arrayListOf()
        pendingAssetMode=state?.getInt("pendingAssetMode",-1)?.takeIf {it in NativeAssetImporter.Mode.entries.indices}
        pendingAssetFolder=state?.getString("pendingAssetFolder").orEmpty()
        filesMode=state?.getBoolean("filesMode") ?: (intent.getStringExtra("view")=="files")
        genreFilter=state?.getString("genreFilter")
        if(!filesMode && kind!="Songs")folder=storage.root
        if(android.os.Build.VERSION.SDK_INT>=33) {
            backCallback=android.window.OnBackInvokedCallback { back() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,backCallback!!)
        }
        render()
        state?.getString("discoveryUri")?.let {postDiscovery(it.toUri())}
    }
    override fun onSaveInstanceState(out: Bundle) {
        out.putString("discoveryUri",discoveryUri)
        out.putString("kind",kind)
        out.putStringArrayList("pendingAssetUris",pendingAssetUris);out.putInt("pendingAssetMode",pendingAssetMode ?: -1);out.putString("pendingAssetFolder",pendingAssetFolder)
        out.putInt("fileSort",fileSort);out.putBoolean("sortDescending",sortDescending);out.putBoolean("showHidden",showHidden)
        out.putBoolean("filesMode",filesMode);out.putString("genreFilter",genreFilter)
        out.putStringArrayList("pendingImportUris", pendingImportUris)
        out.putBoolean("pendingImportFolder", pendingImportFolder)
        out.putString("pendingImportTarget", pendingImportTarget)
        super.onSaveInstanceState(out);out.putString("source",storage.source?.id)
        out.putString("folder",runCatching {storage.relative(folder)}.getOrDefault(""));out.putString("query",query)
    }
    private fun dp(value: Int)=NativeChrome.dp(this,value)
    private val rowHeight get()=dp(maxOf(40,(36*resources.configuration.fontScale).toInt()))
    private fun label(value: String,size: Float=14f)=NativeChrome.label(this,value,size,NativeChrome.INK).apply {gravity=Gravity.CENTER_VERTICAL;maxLines=1;ellipsize=android.text.TextUtils.TruncateAt.END}
    private fun button(value: String, action: () -> Unit)=label(value).apply {
        gravity=Gravity.CENTER;setPadding(dp(12),dp(6),dp(12),dp(6));isFocusable=true
        background=NativeChrome.interactive(this@NativeSongsActivity,Color.TRANSPARENT,8)
        setOnClickListener { if(!busy) action() }
        minHeight=dp(44)
    }
    private fun toolbar(build: LinearLayout.()->Unit)=HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled=false
        addView(LinearLayout(this@NativeSongsActivity).apply(build))
    }
    private fun render() {
        try { renderPage() }
        catch(error: Exception) {
            android.util.Log.e("TjaSongs","Cannot open song folder",error)
            val recovery=LinearLayout(this).apply {
                orientation=LinearLayout.VERTICAL;setPadding(dp(20),dp(20),dp(20),dp(20))
                setBackgroundColor(NativeChrome.BACKGROUND)
                addView(label("操作を完了できません。アクセス権と空き容量を確認してください"))
                addView(button("再読み込み") { work { storage.refresh();folder=storage.root } })
                addView(button("参照フォルダ") { chooseStorage() })
                addView(button("戻る") { finish() })
            }
            setContentView(recovery)
        }
    }
    private fun storages():List<NativeSongStorage> = listOf(NativeSongStorage(this,kind=kind))+
        NativeFolderSources.sources(NativeContent.root(this),kind).map {NativeSongStorage(this,it)}
    private fun owner(file:File):NativeSongStorage = storages().filter {it.owns(file)}
        .maxByOrNull {it.root.canonicalPath.length} ?: error("使用できないパスがあります")
    private fun location(file:File):String {
        val source=owner(file)
        return source.label+" / "+source.relative(file)
    }
    private fun loadLibrary() {library=if(kind=="Songs" && !filesMode)org.json.JSONObject(NativeBridge.nativeSongLibrary(File(NativeContent.root(this),"Songs").path))else org.json.JSONObject();libraryReady=kind!="Songs" || !filesMode;directorySnapshot=null}
    private fun switchKind(next:String) {
        require(next in NativeFolderSources.kinds)
        clearDiscovery();clearPendingAssets();kind=next;storage=NativeSongStorage(this,kind=kind);folder=storage.root
        selected.clear();query="";genreFilter=null;libraryReady=false;work {}
    }
    private fun chooseKind() {
        val keys=NativeFolderSources.kinds.keys.toList()
        lateinit var dialog:AlertDialog
        val choices=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL;setPadding(dp(12),0,dp(12),0)
            keys.chunked(2).forEach {row->addView(LinearLayout(this@NativeSongsActivity).apply {
                row.forEach {key->addView(button(NativeFolderSources.kinds.getValue(key)){dialog.dismiss();switchKind(key)}.apply {
                    background=NativeChrome.interactive(this@NativeSongsActivity,if(key==kind)NativeChrome.PRESSED else Color.TRANSPARENT,6)
                },LinearLayout.LayoutParams(0,dp(48),1f).apply {marginStart=dp(2);marginEnd=dp(2)})}
            })}
        }
        dialog=NativeDialogBuilder(this).setTitle("管理する種類").setView(choices).setNegativeButton("戻る",null).create()
        dialog.show()
    }
    private fun rows(key:String):List<org.json.JSONObject> = library.optJSONArray(key)?.let {a->(0 until a.length()).map {a.getJSONObject(it)}}.orEmpty()
    private fun parent(row:org.json.JSONObject,key:String)=row.optString(key).takeUnless {it.isBlank() || it=="null"}
    private fun navigate(destination:File) {
        val next=SongFiles.inside(storage.root,destination).also {require(it.isDirectory && storage.owns(it))}
        if(next==folder.canonicalFile && query.isEmpty())return
        folder=next
        selected.clear();query="";render()
    }
    private fun atRoot()=folder.canonicalFile==storage.root.canonicalFile
    private fun fileComparator():Comparator<FileInfo> {
        var order=when(fileSort){
            1->compareBy<FileInfo> {it.modified}
            2->compareBy<FileInfo> {it.size}
            3->compareBy<FileInfo> {it.type.ordinal}.thenBy {it.extension}
            else->compareBy<FileInfo> {it.sortName}
        }.thenBy {it.sortName}
        if(sortDescending)order=order.reversed()
        return compareBy<FileInfo> {!it.directory}.then(order)
    }
    private fun scanDirectory(source:NativeSongStorage,current:File):List<FileInfo> {
        check(android.os.Looper.myLooper()!=android.os.Looper.getMainLooper())
        if(Thread.currentThread().isInterrupted)throw java.util.concurrent.CancellationException()
        fileScanCount.incrementAndGet()
        val boxes=if(source.kind=="Songs")org.json.JSONObject(NativeBridge.nativeFolderBoxes(current.canonicalPath)).optJSONArray("boxes")else null
        val colors=boxes?.let {array->(0 until array.length()).map {array.getJSONObject(it)}.associateBy {File(it.getString("path")).name}}.orEmpty()
        if(Thread.currentThread().isInterrupted)throw java.util.concurrent.CancellationException()
        val stripPrefix=source.source!=null && !NativeFolderSources.wrapped(NativeContent.root(this),source.source) && current.canonicalFile==source.root.canonicalFile
        val dates=android.text.format.DateFormat.getDateFormat(this)
        val captions=NativeChrome.FileKind.entries.associateWith {NativeLanguage.text(this,it.caption)}
        return source.children(current).map {file->
            if(Thread.currentThread().isInterrupted)throw java.util.concurrent.CancellationException()
            val directory=file.isDirectory;val type=NativeChrome.fileKind(file,directory);val size=if(directory)0L else file.length();val time=file.lastModified()
            val subtitle=captions.getValue(type)+(if(directory)"" else " · "+android.text.format.Formatter.formatFileSize(this,size))+" · "+dates.format(java.util.Date(time))
            val box=colors[file.name]
            FileInfo(file,if(stripPrefix)NativeFolderSources.displayName(file)else file.name,directory,type,size,time,subtitle,box?.optString("genre")?.takeIf {it.isNotEmpty()},box?.optLong("color")?.toInt())
        }
    }
    private fun modified(file:File)=android.text.format.DateFormat.getDateFormat(this).format(java.util.Date(file.lastModified()))
    private fun isCharacterFolder(file:File)=File(file,"CharaConfig.txt").isFile || File(file,"Metadata.json").isFile
    private fun isPuchiFolder(file:File)=File(file,"PuchiConfig.txt").isFile || File(file,"Metadata.json").isFile || File(file,"Chara.png").isFile
    private fun isHitSoundFolder(file:File)=File(file,"HitSounds.json").isFile || File(file,"Metadata.json").isFile || File(file,"dong.wav").isFile
    /** Logical resources for the list view; raw paths remain exclusively in file view. */
    private fun catalogFiles():List<File> {
        val root=storage.root
        val direct=storage.source?.let {NativeFolderSources.wrapped(NativeContent.root(this),it)} == true
        val single=direct && when(kind){
            "System"->File(root,"SkinConfig.ini").isFile
            "Characters"->isCharacterFolder(root)
            "PuchiChara"->isPuchiFolder(root)
            "HitSounds"->isHitSoundFolder(root)
            else->false
        }
        if(single)return listOf(root)
        return storage.children(root).filter {file->
            if(file.name.startsWith('.'))return@filter false
            when(kind){
                "System"->file.isDirectory && File(file,"SkinConfig.ini").isFile
                "Characters"->file.isDirectory && isCharacterFolder(file)
                "PuchiChara"->file.isDirectory && isPuchiFolder(file)
                "HitSounds"->file.isDirectory && isHitSoundFolder(file)
                "Fonts"->file.isFile && file.extension.lowercase(java.util.Locale.ROOT) in setOf("ttf","otf","ttc")
                else->false
            }
        }.sortedBy {storage.displayName(it).lowercase(java.util.Locale.ROOT)}
    }
    private data class CatalogResource(val file:File,val title:String,val embedded:Boolean,val manageable:Boolean,
        val choiceId:String?=null,val selected:Boolean=false)
    /** Skin-embedded characters, puchi characters, hit sounds and fonts are visible even though they stay in their skin. */
    private fun catalogResources():List<CatalogResource> {
        val root=NativeContent.root(this)
        if(kind=="Characters" || kind=="PuchiChara" || kind=="HitSounds") {
            val global=File(root,"Global/$kind").canonicalFile
            val storageRoots=storages().map {it.root.canonicalFile}.toSet()
            val skin=NativeStorageGate.optional<File?>(null) { File(NativeSkin.ensure(this)) } ?: return emptyList()
            val choices = NativeContent.choices(root, kind, skin)
            val current = NativeContent.selected(root, kind, skin, choices)
            return choices.distinctBy {it.directory.canonicalPath}.map {choice->
                val file=choice.directory.canonicalFile
                val inGlobal=SongFiles.contains(global,file)
                val manageable=inGlobal && file !in storageRoots
                val title=if(kind=="HitSounds" || !manageable)NativeLanguage.text(this,choice.label) else catalogTitle(file)
                CatalogResource(file,title,!inGlobal,manageable,choice.id,choice.id==current)
            }.sortedBy {it.title.lowercase(java.util.Locale.ROOT)}
        }
        if(kind=="Fonts") {
            val global=File(root,"Global/Fonts").canonicalFile
            val choices=NativeContent.fontChoices(root).filter {!it.id.startsWith("@system")}
            val current=NativeContent.selectedFont(root).ifEmpty {
                choices.firstOrNull {it.id=="System/_defaults/Fonts/NotoSansJP-Medium.ttf"}?.id.orEmpty()
            }
            return choices.distinctBy {it.directory.canonicalPath}.map {choice->
                val file=choice.directory.canonicalFile
                val inGlobal=SongFiles.contains(global,file)
                CatalogResource(file,if(inGlobal)catalogTitle(file) else NativeLanguage.text(this,choice.label),
                    !inGlobal,inGlobal,choice.id,choice.id==current)
            }.sortedBy {it.title.lowercase(java.util.Locale.ROOT)}
        }
        return catalogFiles().map {CatalogResource(it,catalogTitle(it),false,it.canonicalFile!=storage.root.canonicalFile)}
    }
    private fun catalogTitle(file:File):String {
        if(kind=="System")return skinDisplayLabel(file)
        val name=File(file,"Metadata.json").takeIf {it.isFile}?.let {metadata->
            runCatching {org.json.JSONObject(SongFiles.text(metadata)).optString("Name")}.getOrNull()
        }?.trim()?.takeIf {it.isNotEmpty() && it.none {c->c.code<32}}
        val displayed=storage.displayName(file)
        return name ?: if(file.isDirectory)displayed else displayed.substringBeforeLast('.',displayed)
    }
    private fun catalogPreview(file:File):File? {
        if(file.isFile)return file.takeIf {it.extension.lowercase(java.util.Locale.ROOT) in setOf("png","jpg","jpeg","webp","bmp","gif")}
        val candidates=when(kind){
            "System"->listOf("Graphics/3_SongSelect/Background.png","Graphics/5_Game/5_Background/0.png","Graphics/5_Game/1_Chara/0.png")
            "Characters"->listOf("Normal/0.png","Chara.png","Normal.png")
            "PuchiChara"->listOf("Chara.png","Normal/0.png","0.png")
            else->emptyList()
        }
        candidates.map {File(file,it)}.firstOrNull {it.isFile}?.let {return it}
        if(kind!="Characters" && kind!="PuchiChara")return null
        return file.listFiles().orEmpty().filter {
            it.isFile && it.extension.lowercase(java.util.Locale.ROOT) in setOf("png","jpg","jpeg","webp")
        }.minByOrNull {it.name}
    }
    private fun previewTypeface(file:File)=previewTypefaces.getOrPut(file.canonicalPath+"|"+file.lastModified()){
        runCatching {android.graphics.Typeface.createFromFile(file)}.getOrDefault(NativeChrome.font(this))
    }
    private fun releasePreviewPlayer() {
        val player=previewPlayer ?: return
        previewPlayer=null
        runCatching {if(player.isPlaying)player.stop()}
        runCatching {player.release()}
    }
    private fun auditionSound(directory:File) {
        releasePreviewPlayer()
        val audioExtensions=setOf("wav","ogg","mp3","flac","m4a","aac")
        val files=directory.listFiles().orEmpty().filter {it.isFile && it.extension.lowercase(java.util.Locale.ROOT) in audioExtensions}
        if(files.isEmpty()){message("この音色に試聴できる音源がありません");return}
        val dong=files.firstOrNull {it.nameWithoutExtension.equals("dong",true)}
        val ka=files.firstOrNull {it.nameWithoutExtension.equals("ka",true)}
        playPreviewFiles((listOfNotNull(dong,ka)).ifEmpty {listOf(files.first())})
    }
    private fun playPreviewFiles(files:List<File>) {
        if(files.isEmpty()){releasePreviewPlayer();return}
        val file=files.first()
        val rest=files.drop(1)
        try {
            val player=android.media.MediaPlayer()
            previewPlayer=player
            player.setOnPreparedListener {if(previewPlayer===player)it.start()else it.release()}
            player.setOnCompletionListener {
                if(previewPlayer!==player)return@setOnCompletionListener
                previewPlayer=null
                runCatching {player.release()}
                playPreviewFiles(rest)
            }
            player.setOnErrorListener {_,_,_->if(previewPlayer===player)releasePreviewPlayer();message("音源を再生できません");true}
            player.setDataSource(file.absolutePath)
            player.prepareAsync()
        }catch(error:Exception){
            releasePreviewPlayer()
            message(NativeLanguage.error(this,error))
        }
    }
    private fun selectCatalogChoice(kind:String,id:String) {
        workThen({
            val root=NativeContent.root(this)
            if(kind=="Fonts")NativeContent.selectFont(root,id) else NativeContent.select(root,kind,id)
            NativeContent.reload(root)
        },{})
    }
    private fun catalogKindLabel()=NativeLanguage.text(this,NativeFolderSources.kinds.getValue(kind))
    private fun renderPage() {
        val request=++directoryRequest;directoryTask?.cancel(true)
        page=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL;setPadding(dp(12),dp(8),dp(12),dp(4));setBackgroundColor(NativeChrome.BACKGROUND)
        }
        val rail=LinearLayout(this).apply {
            orientation=LinearLayout.VERTICAL;setPadding(dp(6),dp(8),dp(6),dp(4));setBackgroundColor(NativeChrome.BACKGROUND)
            addView(NativeChrome.iconButton(this@NativeSongsActivity,NativeChrome.Icon.BACK,"戻る") {back()},LinearLayout.LayoutParams(-1,dp(48)))
            addView(button(NativeLanguage.text(this@NativeSongsActivity,NativeFolderSources.kinds.getValue(kind))+" ▾") {chooseKind()}.apply {textSize=12f;maxLines=2;setPadding(dp(4),dp(4),dp(4),dp(4));contentDescription=NativeLanguage.text(context,"管理する種類")},LinearLayout.LayoutParams(-1,dp(48)))
            listOf("一覧" to false,"ファイル" to true).forEach { (title,mode)->
                addView(button(title) {filesMode=mode;if(!mode && kind!="Songs")folder=storage.root;genreFilter=null;selected.clear();query="";work {}}.apply {
                    textSize=12f;maxLines=2
                    setPadding(dp(4),dp(4),dp(4),dp(4))
                    setTextColor(if(filesMode==mode)Color.WHITE else NativeChrome.INK)
                    background=NativeChrome.interactive(this@NativeSongsActivity,if(filesMode==mode)NativeChrome.ACCENT else Color.TRANSPARENT,6)
                },LinearLayout.LayoutParams(-1,dp(48)).apply {topMargin=dp(4)})
            }
            addView(View(context).apply {setBackgroundColor(NativeChrome.RULE)},LinearLayout.LayoutParams(-1,dp(1)).apply {topMargin=dp(12);bottomMargin=dp(8)})
            addView(button("参照フォルダ") {showSongFolders()}.apply {textSize=11f;maxLines=2;setPadding(dp(4),dp(4),dp(4),dp(4))},LinearLayout.LayoutParams(-1,dp(48)))
        }
        page.addView(LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(label(if(filesMode)"ファイル" else "一覧",18f),LinearLayout.LayoutParams(-2,-2))
            addView(View(this@NativeSongsActivity), LinearLayout.LayoutParams(0,1,1f))
            if(filesMode){
                addView(button("フォルダ作成") {editName("フォルダ作成",""){name->work {storage.createFolder(folder,name)}}}.apply {textSize=12f})
                addView(button(NativeLanguage.text(this@NativeSongsActivity,listOf("名前","更新日時","サイズ","種類")[fileSort])+if(sortDescending)" ↓" else " ↑") {showSort()}.apply {textSize=12f})
            }
            else if(kind=="Songs" && genreFilter!=null)addView(button("‹ "+genreFilter!!.ifEmpty {NativeLanguage.text(this@NativeSongsActivity,"未分類")}) {genreFilter=null;selected.clear();query="";render()}.apply {textSize=12f})
            addView(button("追加") {if(kind=="Songs")showAddSongs()else showAddAssets()}.apply {textSize=12f})
            addView(button("⋮") {showManagementActions()}.apply {textSize=22f;contentDescription=NativeLanguage.text(context,"管理操作")},LinearLayout.LayoutParams(dp(48),dp(48)))
        },LinearLayout.LayoutParams(-1,dp(48)))
        val navigation=if(filesMode)LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(NativeChrome.iconButton(this@NativeSongsActivity,NativeChrome.Icon.UP,"上の階層") {if(!atRoot())navigate(folder.parentFile!!)}.apply {
                isEnabled=!atRoot();alpha=if(isEnabled)1f else .35f
            },LinearLayout.LayoutParams(dp(44),dp(44)))
            addView(HorizontalScrollView(this@NativeSongsActivity).apply {
                isHorizontalScrollBarEnabled=false
                addView(LinearLayout(context).apply {
                    addView(button(storage.label) {navigate(storage.root)}.apply {text=storage.label;contentDescription=NativeLanguage.format(context,"%s に移動",storage.label)})
                    addView(button("▾") {chooseStorage()}.apply {contentDescription=NativeLanguage.text(context,"保存場所を切り替え")},LinearLayout.LayoutParams(dp(44),dp(44)))
                    val root=storage.root.canonicalFile
                    if(!atRoot())addView(label("›",16f))
                    var current=root
                    folder.canonicalFile.relativeTo(root).invariantSeparatorsPath.split('/').filter {it.isNotEmpty() && it!="."}.forEach {part->
                        current=File(current,part);val destination=current
                        addView(button(storage.displayName(destination)){navigate(destination)}.apply {text=storage.displayName(destination)})
                        addView(label("›",16f))
                    }
                })
            },LinearLayout.LayoutParams(0,dp(44),1f))
        }else null
        val search=NativeChrome.input(this).apply {hint=NativeLanguage.text(context,when{
            !filesMode && kind!="Songs"->"名前で検索"
            kind=="Songs" && !filesMode->"曲名・ジャンルで検索"
            else->"ファイル名で検索"
        });textSize=14f;setSingleLine(true);setText(query)}
        if(navigation!=null)page.addView(LinearLayout(this).apply {
            addView(navigation,LinearLayout.LayoutParams(0,dp(44),1f))
            addView(search,LinearLayout.LayoutParams(0,dp(44),.65f).apply {marginStart=dp(12)})
        },LinearLayout.LayoutParams(-1,dp(44)))
        else page.addView(search,LinearLayout.LayoutParams(-1,dp(44)))
        val catalogMode=!filesMode && kind!="Songs"
        data class Entry(val file:File,val title:String,val subtitle:String,val genre:String?,val color:Int?,val directory:Boolean,val type:NativeChrome.FileKind,val open:(()->Unit)?,val selection:List<File> = listOf(file),val virtual:Boolean=false,val searchText:String=title,val preview:File?=null,val contentSelected:Boolean=false,val selectContent:(()->Unit)?=null,val audition:(()->Unit)?=null)
        val entries=mutableListOf<Entry>()
        val listing=ListView(this).apply {
            setBackgroundColor(Color.WHITE);divider=NativeChrome.RULE.toDrawable();dividerHeight=dp(1)
        }
        val cardHeight=(dp(168)*resources.configuration.fontScale.coerceIn(1f,1.45f)).toInt()
        val grid=GridView(this).apply {
            numColumns=((resources.configuration.screenWidthDp-88)/170).coerceIn(2,5)
            horizontalSpacing=dp(8);verticalSpacing=dp(8);stretchMode=GridView.STRETCH_COLUMN_WIDTH
            clipToPadding=false;setPadding(dp(2),dp(4),dp(2),dp(4));setSelector(Color.TRANSPARENT.toDrawable())
        }
        val empty=label("項目がありません",14f).apply {gravity=Gravity.CENTER}
        val status=label("",12f)
        val selectionActions=LinearLayout(this)
        var selectionToggle:TextView?=null
        fun updateSelection() {
            selectionToggle?.text=NativeLanguage.text(this,if(selected.isEmpty())"すべて選択" else "選択解除")
            status.text=if(selected.isNotEmpty())NativeLanguage.format(this,"%d 件を選択",selected.size)
                else if(filesMode)NativeLanguage.format(this,"フォルダ %d · ファイル %d",entries.count {it.directory},entries.count {!it.directory})
                else if(kind=="Songs" && genreFilter!=null)NativeLanguage.format(this,"%d 曲",entries.size) else NativeLanguage.format(this,"%d 項目",entries.size)
            selectionActions.visibility=if(selected.isEmpty())View.GONE else View.VISIBLE
        }
        @SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
        class ListingRow:LinearLayout(this@NativeSongsActivity) {
            lateinit var item:Entry
            private var binding=false
            private val stripe=View(context)
            private val check=CheckBox(context)
            private val icon=NativeChrome.fileIcon(context,NativeChrome.FileKind.FILE)
            private val title=label("",13f)
            private val rowFont=title.typeface
            private val subtitle=label("",10f).apply {setTextColor(NativeChrome.MUTED);maxWidth=dp(220);gravity=Gravity.CENTER_VERTICAL or Gravity.END}
            private val badge=NativeChrome.genreBadge(context,"",NativeChrome.MUTED).apply {textSize=10f}
            private val body=LinearLayout(context)
            private val menu=button("⋮"){showEntryActions(item.file)}.apply {textSize=20f}
            init {
                rowCreateCount++
                gravity=Gravity.CENTER_VERTICAL;minimumHeight=rowHeight;setPadding(dp(2),0,dp(4),0)
                addView(stripe,LinearLayout.LayoutParams(dp(5),-1).apply {marginEnd=dp(4)})
                check.buttonTintList=android.content.res.ColorStateList.valueOf(NativeChrome.ACCENT)
                check.setOnCheckedChangeListener {_,checked->if(!binding){if(checked)selected.addAll(item.selection)else selected.removeAll(item.selection.toSet());updateSelection()}}
                addView(check,LinearLayout.LayoutParams(dp(44),rowHeight))
                addView(icon,LinearLayout.LayoutParams(dp(24),dp(24)).apply {marginEnd=dp(8)})
                body.apply {
                    orientation=LinearLayout.HORIZONTAL;gravity=Gravity.CENTER_VERTICAL
                    addView(title,LinearLayout.LayoutParams(0,-1,1f))
                    addView(subtitle,LinearLayout.LayoutParams(-2,-1).apply {marginStart=dp(12)})
                    isFocusable=true;background=NativeChrome.interactive(this@NativeSongsActivity,Color.TRANSPARENT,4)
                    setOnClickListener {if(selected.isNotEmpty())check.isChecked=!check.isChecked else item.open?.invoke()}
                    setOnLongClickListener {check.isChecked=!check.isChecked;true}
                }
                addView(body,LinearLayout.LayoutParams(0,-1,1f))
                addView(badge,LinearLayout.LayoutParams(dp(104),dp(24)).apply {marginStart=dp(8)})
                addView(menu,LinearLayout.LayoutParams(dp(44),rowHeight))
                setOnLongClickListener {check.isChecked=!check.isChecked;true}
                icon.setOnLongClickListener {check.isChecked=!check.isChecked;true}
                layoutParams=AbsListView.LayoutParams(-1,rowHeight)
            }
            fun bind(value:Entry) {
                rowBindCount++;item=value;binding=true
                check.contentDescription=value.title;check.isChecked=value.selection.isNotEmpty() && value.selection.all {it in selected}
                binding=false
                stripe.visibility=if(value.color==null)View.GONE else View.VISIBLE
                value.color?.let {stripe.setBackgroundColor(it)}
                icon.visibility=if(filesMode || value.directory || kind!="Songs")View.VISIBLE else View.GONE
                icon.bind(value.type,if(value.directory)value.color else null)
                title.text=value.title;title.setTypeface(rowFont,if(value.directory)android.graphics.Typeface.BOLD else android.graphics.Typeface.NORMAL)
                subtitle.text=value.subtitle;subtitle.visibility=if(value.subtitle.isEmpty())View.GONE else View.VISIBLE
                body.isClickable=value.open!=null
                badge.visibility=if(value.genre!=null && value.color!=null)View.VISIBLE else View.GONE
                if(value.genre!=null && value.color!=null)NativeChrome.bindGenreBadge(badge,value.genre,value.color)
                menu.visibility=if(value.virtual)View.GONE else View.VISIBLE
                menu.contentDescription=NativeLanguage.format(context,"%s の操作",value.title)
            }
        }
        @SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
        class CatalogCard:LinearLayout(this@NativeSongsActivity) {
            lateinit var item:Entry
            private var binding=false
            private val image=ImageView(context).apply {
                scaleType=ImageView.ScaleType.CENTER_CROP;setBackgroundColor(0xFFE4EEF1.toInt())
            }
            private val icon=NativeChrome.fileIcon(context,NativeChrome.FileKind.FOLDER).apply {visibility=View.GONE}
            private val sample=label("Aa あ",26f).apply {
                gravity=Gravity.CENTER;visibility=View.GONE;setTextColor(NativeChrome.MUTED)
            }
            private val check=CheckBox(context)
            private val checkLayer=FrameLayout(context).apply {
                tag="catalog-selection"
                background=NativeChrome.rounded(context,0xE6FFFFFF.toInt(),20)
                addView(check,FrameLayout.LayoutParams(dp(34),dp(34),Gravity.CENTER))
            }
            private val menu=label("⋮",20f).apply {
                gravity=Gravity.CENTER;isFocusable=true;isClickable=true
                background=NativeChrome.interactive(context,0xE6FFFFFF.toInt(),18)
            }
            private val title=label("",14f).apply {
                maxLines=2;ellipsize=android.text.TextUtils.TruncateAt.END
                setTypeface(typeface,android.graphics.Typeface.BOLD)
            }
            private val detail=label("",11f).apply {
                setTextColor(NativeChrome.MUTED);maxLines=1;ellipsize=android.text.TextUtils.TruncateAt.END
            }
            private val actions=LinearLayout(context).apply {
                orientation=LinearLayout.HORIZONTAL
                background=NativeChrome.rounded(context,0xE6F7FAFB.toInt(),8)
                setPadding(dp(3),dp(3),dp(3),dp(3))
            }
            private val auditionAction=label("試聴",11f).apply {
                tag="catalog-audition";gravity=Gravity.CENTER;minHeight=dp(28);setPadding(dp(4),0,dp(4),0)
                setTextColor(NativeChrome.ACCENT);background=NativeChrome.rounded(context,NativeChrome.RULE,6);isFocusable=true
            }
            private val selectAction=label("",11f).apply {
                tag="catalog-select";gravity=Gravity.CENTER;minHeight=dp(28);setPadding(dp(4),0,dp(4),0)
                setTextColor(NativeChrome.ACCENT);background=NativeChrome.rounded(context,NativeChrome.RULE,6);isFocusable=true
            }
            init {
                orientation=LinearLayout.VERTICAL;setPadding(dp(6),dp(6),dp(6),dp(6))
                background=NativeChrome.interactive(context,Color.WHITE,10,NativeChrome.PRESSED)
                val preview=FrameLayout(context).apply {
                    addView(image,FrameLayout.LayoutParams(-1,-1))
                    addView(icon,FrameLayout.LayoutParams(dp(52),dp(52),Gravity.CENTER))
                    addView(sample,FrameLayout.LayoutParams(-1,-1))
                    addView(menu,FrameLayout.LayoutParams(dp(36),dp(36),Gravity.TOP or Gravity.START).apply {setMargins(dp(4),dp(4),dp(4),dp(4))})
                    addView(checkLayer,FrameLayout.LayoutParams(dp(40),dp(40),Gravity.TOP or Gravity.END).apply {setMargins(dp(4),dp(4),dp(4),dp(4))})
                    actions.addView(auditionAction,LinearLayout.LayoutParams(0,dp(26),1f).apply {marginEnd=dp(4)})
                    actions.addView(selectAction,LinearLayout.LayoutParams(0,dp(26),1f))
                    addView(actions,FrameLayout.LayoutParams(-1,dp(32),Gravity.BOTTOM).apply {setMargins(dp(4),dp(4),dp(4),dp(4))})
                }
                addView(preview,LinearLayout.LayoutParams(-1,0,.60f))
                addView(LinearLayout(context).apply {
                    orientation=LinearLayout.VERTICAL;setPadding(dp(2),dp(6),dp(2),0)
                    addView(title,LinearLayout.LayoutParams(-1,-2))
                    addView(detail,LinearLayout.LayoutParams(-1,-2))
                },LinearLayout.LayoutParams(-1,0,.40f))
                check.buttonTintList=android.content.res.ColorStateList.valueOf(NativeChrome.ACCENT)
                check.setOnCheckedChangeListener {_,checked->
                    isSelected=checked
                    if(!binding){if(checked)selected.addAll(item.selection)else selected.removeAll(item.selection.toSet());updateSelection()}
                }
                menu.setOnClickListener {showEntryActions(item.file)}
                auditionAction.setOnClickListener {item.audition?.invoke()}
                selectAction.setOnClickListener {if(!item.contentSelected)item.selectContent?.invoke()}
                isFocusable=true
                setOnClickListener {
                    val open=item.open
                    if(open!=null)open.invoke()
                    else if(item.selection.isNotEmpty())check.isChecked=!check.isChecked
                }
                setOnLongClickListener {if(item.selection.isNotEmpty())check.isChecked=!check.isChecked;true}
                layoutParams=AbsListView.LayoutParams(-1,cardHeight)
            }
            fun bind(value:Entry) {
                item=value;binding=true
                check.contentDescription=value.title
                check.isChecked=value.selection.isNotEmpty() && value.selection.all {it in selected}
                binding=false
                isSelected=check.isChecked
                title.text=value.title
                detail.text=value.subtitle
                detail.visibility=if(value.subtitle.isEmpty())View.GONE else View.VISIBLE
                checkLayer.visibility=if(value.selection.isEmpty())View.GONE else View.VISIBLE
                menu.visibility=if(value.virtual || value.selection.isEmpty())View.GONE else View.VISIBLE
                menu.contentDescription=NativeLanguage.format(context,"%s の操作",value.title)
                auditionAction.visibility=if(value.audition==null)View.GONE else View.VISIBLE
                selectAction.visibility=if(value.selectContent==null)View.GONE else View.VISIBLE
                actions.visibility=if(value.audition==null && value.selectContent==null)View.GONE else View.VISIBLE
                auditionAction.background=NativeChrome.rounded(context,0xE6FFFFFF.toInt(),6)
                if(value.selectContent!=null){
                    selectAction.text=NativeLanguage.text(context,if(value.contentSelected)"選択中" else "選択")
                    selectAction.setTextColor(if(value.contentSelected)Color.WHITE else NativeChrome.ACCENT)
                    selectAction.background=NativeChrome.rounded(context,if(value.contentSelected)NativeChrome.ACCENT else 0xE6FFFFFF.toInt(),6)
                }
                isClickable=value.open!=null || value.selection.isNotEmpty()
                isFocusable=isClickable
                val preview=value.preview
                if(preview!=null){
                    icon.visibility=View.GONE;sample.visibility=View.GONE;image.visibility=View.VISIBLE
                    NativeThumbnail.load(image,preview,dp(240),dp(150))
                }else{
                    NativeThumbnail.clear(image);image.visibility=View.GONE
                    if(value.type==NativeChrome.FileKind.FONT){
                        icon.visibility=View.GONE;sample.visibility=View.VISIBLE
                        sample.typeface=previewTypeface(value.file)
                    }else{
                        sample.visibility=View.GONE;icon.visibility=View.VISIBLE;icon.bind(value.type)
                    }
                }
            }
        }
        listing.adapter=object:BaseAdapter() {
            override fun getCount()=entries.size
            override fun getItem(position:Int)=entries[position]
            override fun getItemId(position:Int)=position.toLong()
            override fun getView(position:Int,convertView:View?,parent:android.view.ViewGroup):View=(convertView as? ListingRow ?: ListingRow()).apply {bind(entries[position])}
        }
        grid.adapter=object:BaseAdapter() {
            override fun getCount()=entries.size
            override fun getItem(position:Int)=entries[position]
            override fun getItemId(position:Int)=position.toLong()
            override fun getView(position:Int,convertView:View?,parent:android.view.ViewGroup):View=(convertView as? CatalogCard ?: CatalogCard()).apply {bind(entries[position])}
        }
        fun refreshRows() {
            (listing.adapter as BaseAdapter).notifyDataSetChanged()
            (grid.adapter as BaseAdapter).notifyDataSetChanged()
        }
        var allEntries=emptyList<Entry>()
        fun list() {
            entries.clear()
            entries.addAll(allEntries.filter {entry->(showHidden || !filesMode || !entry.title.startsWith('.')) &&
                (query.isBlank() || entry.searchText.contains(query,true) || (!filesMode && entry.genre.orEmpty().contains(query,true)))})
            visibleSongs=entries.flatMap {it.selection}.distinct()
            empty.text=NativeLanguage.text(this,if(query.isBlank())"項目がありません" else "一致する項目がありません")
            refreshRows()
            updateSelection()
        }
        if(!filesMode && kind=="Songs"){
            allEntries=if(genreFilter==null)rows("songs").groupBy {it.optString("genre")}.toSortedMap().map {(genre,songs)->
                val title=genre.ifEmpty {NativeLanguage.text(this,"未分類")}
                Entry(storage.root,title,NativeLanguage.format(this,"%d 曲",songs.size),null,songs.first().optLong("color",NativeChrome.MUTED.toLong()).toInt(),true,NativeChrome.FileKind.FOLDER,
                    {genreFilter=genre;selected.clear();query="";render()},songs.map {File(it.getString("path"))},true,title+"\n"+songs.joinToString("\n"){it.optString("title")})
            }else rows("songs").filter {it.optString("genre")==genreFilter}.sortedBy {it.optString("title")}.map {song->
                val file=File(song.getString("path"))
                Entry(file,song.getString("title"),"",null,song.optLong("color",NativeChrome.MUTED.toLong()).toInt(),false,NativeChrome.FileKind.CHART,{openFile(file)})
            }
            list()
        }else if(catalogMode){
            allEntries=catalogResources().map {resource->
                val audition:(()->Unit)?=if(kind=="HitSounds")({auditionSound(resource.file)})else null
                val open:(()->Unit)?=when(kind){
                    "Characters"->({NativeCharacterPreview.showCharacter(this@NativeSongsActivity,resource.file,resource.title)})
                    "PuchiChara"->({NativeCharacterPreview.showPuchi(this@NativeSongsActivity,resource.file,resource.title)})
                    "HitSounds"->audition
                    else->null
                }
                val choiceId=resource.choiceId
                val select:(()->Unit)?=choiceId?.let {id->{selectCatalogChoice(kind,id)}}
                Entry(resource.file,resource.title,
                    if(resource.embedded)NativeLanguage.text(this,"スキン内蔵") else catalogKindLabel(),
                    null,null,resource.file.isDirectory,
                    when(kind){"HitSounds"->NativeChrome.FileKind.AUDIO;"Fonts"->NativeChrome.FileKind.FONT;
                        "Characters","PuchiChara"->NativeChrome.FileKind.IMAGE;else->NativeChrome.FileKind.FOLDER},
                    open,if(resource.manageable)listOf(resource.file) else emptyList(),!resource.manageable,resource.title,
                    catalogPreview(resource.file),resource.selected,select,audition)
            }
            list()
        }else {
            fun display(files:List<FileInfo>){
                allEntries=files.map {info->Entry(info.file,info.name,info.subtitle,info.genre,info.color,info.directory,info.type,if(info.directory)({navigate(info.file)})else({openFile(info.file)}))}
                list()
            }
            val current=folder;val source=storage
            val key="$kind:${source.source?.id}:${current.absolutePath}:${NativeLanguage.tag(this)}"
            val cached=directorySnapshot?.takeIf {it.key==key}
            val sort=fileSort;val descending=sortDescending;val comparator=fileComparator()
            if(cached!=null && cached.sort==sort && cached.descending==descending)display(cached.files)
            else {
                empty.text=NativeLanguage.text(this,"読み込み中")
                directoryTask=directoryExecutor.submit {
                    val result=runCatching {(cached?.files ?: scanDirectory(source,current)).sortedWith(comparator)}
                    runOnUiThread {
                        if(request!=directoryRequest || isFinishing || isDestroyed)return@runOnUiThread
                        result.fold(onSuccess={files->directorySnapshot=DirectorySnapshot(key,files,sort,descending);display(files)},onFailure={error->
                            if(error !is java.util.concurrent.CancellationException){empty.text=NativeLanguage.error(this,error);message(NativeLanguage.error(this,error))}
                        })
                    }
                }
            }
        }
        search.addTextChangedListener(object:android.text.TextWatcher {
            override fun beforeTextChanged(s:CharSequence?,start:Int,count:Int,after:Int){}
            override fun onTextChanged(s:CharSequence?,start:Int,before:Int,count:Int){query=s.toString();list()}
            override fun afterTextChanged(s:android.text.Editable?){}
        })
        val content:AbsListView=if(catalogMode)grid else listing
        page.addView(FrameLayout(this).apply {
            addView(content,FrameLayout.LayoutParams(-1,-1));addView(empty,FrameLayout.LayoutParams(-1,-1));content.emptyView=empty
        },LinearLayout.LayoutParams(-1,0,1f))
        page.addView(LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(button(if(selected.isEmpty())"すべて選択" else "選択解除"){if(selected.isEmpty())selected.addAll(visibleSongs)else selected.clear();updateSelection();refreshRows()}.also {selectionToggle=it})
            addView(status,LinearLayout.LayoutParams(0,dp(44),1f))
            selectionActions.apply {
                addView(button("移動"){transfer(true)});addView(button("コピー"){transfer(false)});addView(button("削除"){delete()})
            }
            addView(selectionActions)
            if(undo.isNotEmpty())addView(button("元に戻す"){work {while(undo.isNotEmpty()){val (owner,deleted)=undo.last();owner.restore(deleted);undo.removeAt(undo.lastIndex)}}})
        },LinearLayout.LayoutParams(-1,dp(44)))
        val failures=library.optJSONArray("failures")?.length() ?: 0
        if(!filesMode && failures>0)page.addView(button(NativeLanguage.format(this,"%d 件を読み込めませんでした",failures)) {
            message(rows("failures").joinToString("\n"){it.optString("path").substringAfterLast('/')})
        })
        setContentView(NativeMenuDrum.install(this, LinearLayout(this).apply {
            addView(ScrollView(this@NativeSongsActivity).apply {isFillViewport=true;addView(rail)},LinearLayout.LayoutParams(dp(88),-1))
            addView(View(context).apply {setBackgroundColor(NativeChrome.RULE)},LinearLayout.LayoutParams(dp(1),-1))
            addView(page,LinearLayout.LayoutParams(0,-1,1f))
        }))
    }
    private fun showSort() {
        val labels=arrayOf("名前","更新日時","サイズ","種類").map {NativeLanguage.text(this,it)}.toTypedArray()
        NativeDialogBuilder(this).setTitle("並べ替え").setSingleChoiceItems(labels,fileSort){dialog,index->fileSort=index;dialog.dismiss();render()}
            .setNeutralButton(if(sortDescending)NativeLanguage.text(this,"昇順") else NativeLanguage.text(this,"降順")){_,_->sortDescending=!sortDescending;render()}
            .setNegativeButton("戻る",null).show()
    }
    private fun showManagementActions() {
        val options=mutableListOf("再読み込み")
        if(filesMode)options.add(0,"フォルダ作成")
        if(kind=="Songs" && filesMode && !atRoot())options+="BOX設定"
        if(filesMode)options+=if(showHidden)"隠しファイルを非表示" else "隠しファイルを表示"
        if(filesMode && !storage.writable())options+="保存先への書き込みを許可してください"
        NativeDialogBuilder(this).setTitle("管理操作").setItems(options.toTypedArray()){_,index->when(options[index]){
            "フォルダ作成"->editName("フォルダ作成",""){name->work {storage.createFolder(folder,name)}}
            "再読み込み"->work {storages().forEach {it.refresh()}}
            "BOX設定"->editGenre()
            "隠しファイルを表示","隠しファイルを非表示"->{showHidden=!showHidden;render()}
            else->requestWritePermission()
        }}.setNegativeButton("戻る",null).show()
    }
    private fun showEntryActions(file:File) {
        val source=owner(file)
        val textFile=!file.isDirectory && file.extension.lowercase(java.util.Locale.ROOT) in setOf("tja","ini","txt","json","xml","def","csv","cfg","md","log")
        val chart=if(kind=="Songs" && file.isDirectory)file.walkTopDown().maxDepth(3)
            .firstOrNull {it.isFile && it.extension.equals("tja",true)}else null
        val editLabel=if(chart!=null)"譜面を編集" else "編集"
        val canOpen=filesMode || kind=="Songs"
        val options=(listOfNotNull(if(canOpen)"開く" else null)+if(textFile || chart!=null)listOf(editLabel)else emptyList<String>()+
            listOf("名前変更","コピー","移動","削除","詳細")+if(kind=="Songs" && file.isDirectory)listOf("BOX設定")else emptyList<String>()).toTypedArray()
        NativeDialogBuilder(this).setTitle(source.displayName(file)).setItems(options) {_,which->
            when(options[which]){
                "開く"->if(file.isDirectory)navigate(file)else openFile(file)
                "編集"->editText(file,source)
                "譜面を編集"->chart?.let {editChart(it)}
                "名前変更"->editName("名前変更",source.displayName(file)){name->work {source.rename(file,name)}}
                "詳細"->showProperties(file)
                "BOX設定"->editGenre(file)
                else->{selected.clear();selected.add(file);when(options[which]){"コピー"->transfer(false);"移動"->transfer(true);else->delete()}}
            }
        }.setNegativeButton("戻る",null).show()
    }
    private fun editText(file:File,source:NativeSongStorage) {
        if(file.extension.equals("tja",true)){editChart(file);return}
        if(source.source==null)NativeTextEditor.show(this,file,source.displayName(file),source.writable()){render()}
        else message("この保存先のテキストファイルは直接編集できません")
    }
    private fun openFile(file:File) {
        if(file.extension.equals("tja",true)){editChart(file);return}
        val source=owner(file)
        if(source.source==null && file.extension.lowercase(java.util.Locale.ROOT) in setOf("ini","txt","json","xml","def","csv","cfg","md","log")){
            editText(file,source);return
        }
        try {
            val checked=SongFiles.inside(source.root,file)
            val uri=androidx.core.content.FileProvider.getUriForFile(this,"$packageName.song-files",checked,source.displayName(file))
            val mime=android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase(java.util.Locale.ROOT)) ?: "application/octet-stream"
            startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri,mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        }catch(_:android.content.ActivityNotFoundException){message("このファイルを開けるアプリがありません")}
        catch(error:Exception){message(NativeLanguage.error(this,error))}
    }
    @Suppress("DEPRECATION")
    private fun editChart(file:File) {
        val source=owner(file)
        var original=byteArrayOf();var initial=""
        workThen({
            require(source.owns(file) && file.isFile)
            require(file.length()<=SongFiles.MAX_CHART_BYTES){"TJAファイルが大きすぎます"}
            original=file.readBytes();initial=SongFiles.text(file)
        },{
            val input=NativeChrome.input(this).apply {
                setText(initial);textSize=13f;typeface=android.graphics.Typeface.MONOSPACE
                gravity=Gravity.TOP or Gravity.START;setHorizontallyScrolling(true)
                inputType=android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE or android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                contentDescription=NativeLanguage.text(context,"TJA簡易編集")
                setPadding(dp(16),dp(8),dp(16),dp(8))
                if(!source.writable())error=NativeLanguage.text(context,"保存先への書き込みを許可してください")
            }
            val dialog=NativeDialogBuilder(this).setTitle(source.displayName(file)).setView(ScrollView(this).apply {
                addView(input,android.view.ViewGroup.LayoutParams(-1,-2))
            }).setNegativeButton("閉じる",null).setPositiveButton("保存",null).create()
            fun closeEditor(){
                if(input.text.toString()==initial)dialog.dismiss()
                else NativeDialogBuilder(this).setMessage("変更を破棄しますか？").setNegativeButton("戻る",null)
                    .setPositiveButton("破棄"){_,_->dialog.dismiss()}.show()
            }
            dialog.setOnShowListener {
                dialog.window?.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
                dialog.getButton(AlertDialog.BUTTON_NEGATIVE).setOnClickListener {closeEditor()}
                dialog.getButton(AlertDialog.BUTTON_POSITIVE).apply {
                    isEnabled=source.writable()
                    setOnClickListener {
                        val text=input.text.toString()
                        workThen({source.saveChart(file,original,text)},{dialog.dismiss()})
                    }
                }
            }
            dialog.setCanceledOnTouchOutside(false)
            dialog.setOnKeyListener {_,key,event->
                if(key==android.view.KeyEvent.KEYCODE_BACK && event.action==android.view.KeyEvent.ACTION_UP){closeEditor();true}else false
            }
            dialog.show()
        })
    }
    private fun showProperties(file:File) {
        val type=NativeLanguage.text(this,NativeChrome.fileKind(file).caption)
        val size=if(file.isFile)android.text.format.Formatter.formatFileSize(this,file.length())else NativeLanguage.format(this,"%d 項目",file.listFiles()?.size ?: 0)
        NativeDialogBuilder(this).setTitle(owner(file).displayName(file)).setMessage(type+" · "+size+"\n"+modified(file)+"\n"+location(file))
            .setPositiveButton("閉じる",null).show()
    }
    private fun chooseStorage() {
        val sources=NativeFolderSources.sources(NativeContent.root(this),kind)
        NativeDialogBuilder(this).setTitle("参照フォルダ").setItems((listOf(NativeLanguage.text(this,"標準"))+sources.map { it.name }).toTypedArray()) { _,index ->
            storage=NativeSongStorage(this,sources.getOrNull(index-1),kind);folder=storage.root;selected.clear();query="";work {storage.refresh();folder=storage.root}
        }.setNeutralButton("フォルダを管理") { _,_ -> showSongFolders() }.setNegativeButton("戻る",null).show()
    }
    private fun editName(title: String, initial: String, action: (String)->Unit) {
        val input=NativeChrome.input(this).apply { setSingleLine(true);setText(initial);selectAll() }
        val dialog=NativeDialogBuilder(this).setTitle(title).setView(input).setNegativeButton("戻る",null).setPositiveButton("保存",null).create()
        dialog.setOnShowListener { dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val name=input.text.toString().trim()
            try { SongFiles.child(storage.root,folder,name);dialog.dismiss();action(name) }
            catch(error: Exception) { input.error=NativeLanguage.text(this,"使用できない名前です") }
        } };dialog.show()
    }
    private fun editGenre(destination:File=folder) {
        val current=SongFiles.genre(destination)
        val box=LinearLayout(this).apply { orientation=LinearLayout.VERTICAL;setPadding(dp(20),0,dp(20),0) }
        val inputs=listOf("BOX名" to current.name,"ジャンル" to current.classification,"背景色" to current.background,"文字色" to current.foreground).map { (name,value) ->
            box.addView(label(name));NativeChrome.input(this).apply { setSingleLine(true);setText(value);box.addView(this) }
        }
        val dialog=NativeDialogBuilder(this).setTitle("BOX設定").setView(ScrollView(this).apply {addView(box)}).setNegativeButton("戻る",null).setPositiveButton("保存",null).create()
        dialog.setOnShowListener { dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            val genre=SongFiles.Genre(inputs[0].text.toString().trim(),inputs[2].text.toString().trim(),inputs[3].text.toString().trim(),inputs[1].text.toString().trim())
            if(genre.name.isBlank() || (genre.name+genre.classification).any { it.code<32 } || listOf(genre.background,genre.foreground).any { !Regex("#[0-9a-fA-F]{6}").matches(it) }) {
                inputs.last().error=NativeLanguage.text(this,"名前と色を確認してください");return@setOnClickListener
            }
            dialog.dismiss();work { owner(destination).saveGenre(destination,genre) }
        } };dialog.show()
    }
    private fun selectedGroups():List<Pair<NativeSongStorage,List<File>>> {
        require(selected.isNotEmpty()) { "項目を選択してください" }
        val top=selected.filter {file->selected.none {it!=file && it.isDirectory && SongFiles.contains(it,file)}}
        return top.groupBy {owner(it).source?.id}.values.map {files->owner(files.first()) to files}
    }
    private fun transfer(move:Boolean) {
        if(selected.isEmpty()){message("項目を選択してください");return}
        pickDestination {target,destination->work {
            val groups=selectedGroups()
            if(filesMode || kind!="Songs")NativeSongStorage.transferFiles(groups,target,destination,move)
            else {
                val folders=groups.map {(source,files)->source to files.filter {it.isDirectory}}.filter {it.second.isNotEmpty()}
                val songs=groups.map {(source,files)->source to files.filter {it.isFile}.map {SongFiles.song(source.root,it)}}.filter {it.second.isNotEmpty()}
                // BOX folders retain their metadata; individual songs carry only their dependencies.
                if(folders.isNotEmpty())NativeSongStorage.transferFiles(folders,target,destination,move)
                if(songs.isNotEmpty())NativeSongStorage.transferSongs(songs,target,destination,move)
            }
        }}
    }
    private fun pickDestination(done:(NativeSongStorage,File)->Unit) {
        val sources=storages()
        NativeDialogBuilder(this).setTitle("移動先").setItems(sources.map {it.label}.toTypedArray()){_,index->
            val target=sources[index]
            if(filesMode || kind!="Songs")chooseDestination(target,target.root,done)
            else {
                val boxes=rows("boxes").filter {SongFiles.contains(target.root,File(it.getString("path"))) && owner(File(it.getString("path"))).source?.id==target.source?.id}
                NativeDialogBuilder(this).setTitle("移動先BOX").setItems((listOf(NativeLanguage.text(this,"ルート"))+boxes.map {it.getString("title")+" · "+File(it.getString("path")).relativeTo(target.root).path}).toTypedArray()){_,i->
                    done(target,if(i==0)target.root else File(boxes[i-1].getString("path")))
                }.setNegativeButton("戻る",null).show()
            }
        }.setNegativeButton("戻る",null).show()
    }
    private fun chooseDestination(target:NativeSongStorage,current:File,done:(NativeSongStorage,File)->Unit) {
        val folders=target.children(current).filter {it.isDirectory && !target.displayName(it).startsWith('.')}.sortedBy {target.displayName(it)}
        NativeDialogBuilder(this).setTitle(target.label+" / "+target.relative(current))
            .setItems((if(current!=target.root)listOf("..") else emptyList()).plus(folders.map {target.displayName(it)}).toTypedArray()){_,i->
                if(current!=target.root && i==0)chooseDestination(target,current.parentFile!!,done)
                else chooseDestination(target,folders[i-if(current!=target.root)1 else 0],done)
            }.setPositiveButton("ここに保存"){_,_->done(target,current)}.setNegativeButton("戻る",null).show()
    }
    private fun delete() {
        if(selected.isEmpty()){message("項目を選択してください");return}
        NativeDialogBuilder(this).setTitle("削除").setMessage(NativeLanguage.format(this,"%d 件を削除します。",selected.size))
            .setNegativeButton("戻る",null).setPositiveButton("削除"){_,_->work {
                undo.clear()
                selectedGroups().forEach {(source,files)->
                    val removals=if(filesMode || kind!="Songs")files.toSet() else {
                        val directories=files.filter {it.isDirectory}.toSet()
                        directories+SongFiles.removable(source.root,files.filter {it.isFile}.map {SongFiles.song(source.root,it)})
                    }
                    undo+=source to source.delete(removals)
                }
            }}.show()
    }
    private fun message(value: String) { NativeDialogBuilder(this).setMessage(value).setPositiveButton("閉じる",null).show() }
    private fun work(action: ()->Unit)=workThen(action,{})
    private fun workThen(action:()->Unit,done:()->Unit) {
        if(busy) return
        directoryRequest++;directoryTask?.cancel(true);directorySnapshot=null
        busy=true
        val progress=NativeDialogBuilder(this).setMessage("読み込み中").setCancelable(false).show()
        Thread({
            val current=storage;val previous=runCatching {current.relative(folder)}.getOrDefault("")
            val result=runCatching { action();if(storage===current)folder=runCatching {current.resolve(previous)}.getOrNull()?.takeIf {it.isDirectory} ?: current.root;loadLibrary() }
            runOnUiThread {
                busy=false;progress.dismiss()
                if(!isFinishing && !isDestroyed) {
                    selected.clear();render()
                    result.onFailure { android.util.Log.e("TjaSongs","Management failed",it);message(NativeLanguage.error(this,it)) }
                    if(result.isSuccess)done()
                }
            }
        },"TjaSongManagement").start()
    }
    private fun showAddSongs() {
        NativeDialogBuilder(this).setTitle("追加")
            .setItems(arrayOf("フォルダを検索して選ぶ","ZIPを取り込む","フォルダを取り込む","参照フォルダを登録")) { _,index ->
                when(index) {0->pickDiscovery();1 -> pickSongImport(false);2 -> pickSongImport(true);else -> showSongFolders() }
            }.setNegativeButton("戻る",null).show()
    }
    private fun showAddAssets() {
        NativeDialogBuilder(this).setTitle("追加").setItems(arrayOf("ZIPを取り込む","フォルダを取り込む","ファイルを追加","参照フォルダを登録")){_,index->
            if(index==3){showSongFolders();return@setItems}
            val mode=NativeAssetImporter.Mode.entries[index]
            val intent=if(mode==NativeAssetImporter.Mode.FOLDER)Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                else Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(if(mode==NativeAssetImporter.Mode.ZIP)"application/zip" else "*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true)
            startActivityForResult(intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),710+index)
        }.setNegativeButton("戻る",null).show()
    }
    private fun importAssets(inputs:List<Uri>,mode:NativeAssetImporter.Mode) {
        if(inputs.isEmpty() || kind=="Songs" || busy)return
        if(!storage.writable()){
            pendingAssetUris=ArrayList(inputs.map {it.toString()});pendingAssetMode=mode.ordinal;pendingAssetFolder=storage.relative(folder)
            requestWritePermission();return
        }
        val target=storage;val destination=target.relative(folder)
        busy=true
        val progress=NativeDialogBuilder(this).setMessage("読み込み中").setCancelable(false).show();folderProgress=progress
        Thread({
            val result=runCatching {NativeAssetImporter.prepare(applicationContext,target.kind,inputs,mode)}
            runOnUiThread {
                busy=false;progress.dismiss();folderProgress=null
                if(isFinishing || isDestroyed){result.getOrNull()?.close();return@runOnUiThread}
                result.fold(onSuccess={batch->
                    assetBatch=batch
                    NativeDialogBuilder(this).setTitle("取り込み内容").setMessage(NativeLanguage.format(this,"%d 項目",batch.items.size)+"\n"+batch.items.take(12).joinToString("\n"){it.second})
                        .setPositiveButton("追加"){_,_->
                            assetBatch=null;var added=0
                            workThen({added=NativeAssetImporter.commit(batch,target,target.resolve(destination))},{message(NativeLanguage.format(this,"%d 項目を追加しました",added))})
                        }.setNegativeButton("戻る"){_,_->batch.close();assetBatch=null}
                        .setOnCancelListener {batch.close();assetBatch=null}.show()
                },onFailure={message(NativeLanguage.error(this,it))})
            }
        },"TjaResourceImport").start()
    }
    private fun clearPendingAssets(){pendingAssetUris.clear();pendingAssetMode=null;pendingAssetFolder=""}
    private fun chooseImportTarget() {
        val targets=NativeSongImporter.targets(this)
        when(targets.size) {
            0->message("保存先のフォルダを追加してください。")
            1->importSong(targets.single())
            else->NativeDialogBuilder(this).setTitle("追加先").setItems(targets.map {it.label}.toTypedArray()){_,index->importSong(targets[index])}
                .setNegativeButton("戻る"){_,_->clearDiscovery()}.setOnCancelListener {clearDiscovery()}.show()
        }
    }
    private fun pickDiscovery() {
        startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            .apply {if(android.os.Build.VERSION.SDK_INT>=26)putExtra(android.provider.DocumentsContract.EXTRA_INITIAL_URI,android.provider.DocumentsContract.buildDocumentUri("com.android.externalstorage.documents","primary:Download"))},605)
    }
    private fun clearDiscovery() {
        discoveryCancel.set(true);discovery?.close();discovery=null;discoveryUri=null;discoveredSelection=null
    }
    private fun postDiscovery(uri:Uri) {page.post {if(!isFinishing && !isDestroyed)discoverSongs(uri)}}
    private fun discoverSongs(uri:Uri) {
        clearDiscovery();discoveryUri=uri.toString();discoveryCancel=java.util.concurrent.atomic.AtomicBoolean(false)
        val cancel=discoveryCancel
        runCatching {contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION)}
        val progress=NativeDialogBuilder(this).setMessage("曲を検索中").setNegativeButton("キャンセル"){_,_->cancel.set(true)}.setOnCancelListener {cancel.set(true)}.show()
        folderProgress=progress
        Thread({
            var reported=0L
            val result=runCatching {NativeSongDiscovery.scan(applicationContext,uri,cancel){count->
                val now=android.os.SystemClock.uptimeMillis()
                if(now-reported>150){reported=now;runOnUiThread {if(!cancel.get())progress.setMessage(NativeLanguage.format(this,"曲を検索中 · %d 件",count))}}
            }}
            runOnUiThread {
                progress.dismiss();folderProgress=null
                if(isFinishing || isDestroyed || cancel.get()){result.getOrNull()?.close();discoveryUri=null;return@runOnUiThread}
                result.fold(onSuccess={scan->discovery=scan;showDiscoveredSongs(scan)},onFailure={clearDiscovery();message(NativeLanguage.error(this,it))})
            }
        },"TjaSongDiscovery").start()
    }
    private fun showDiscoveredSongs(scan:NativeSongDiscovery.Scan) {
        val chosen=linkedSetOf<NativeSongDiscovery.Candidate>()
        val frame=android.graphics.Rect().also {window.decorView.getWindowVisibleDisplayFrame(it)}
        val body=LinearLayout(this).apply {orientation=LinearLayout.VERTICAL;setPadding(dp(12),0,dp(12),0)}
        val summaryText=NativeLanguage.format(this,"%d 曲 · %d 曲が追加可能",scan.entries.size,scan.entries.count {it.ready})+
            if(scan.issues.isEmpty())"" else " · "+NativeLanguage.format(this,"%d 件を読み込めませんでした",scan.issues.size)
        val summary=label(summaryText,12f).apply {if(scan.issues.isNotEmpty())setOnClickListener {message(scan.issues.joinToString("\n"))}}
        val selectAll=button("すべて選択"){chosen.addAll(scan.entries.filter {it.ready});updateDiscoverySelection(chosen.size)}.apply {textSize=12f}
        selectAll.contentDescription=NativeLanguage.text(this,"追加可能な曲をすべて選択")
        body.addView(LinearLayout(this).apply {
            gravity=Gravity.CENTER_VERTICAL
            addView(summary,LinearLayout.LayoutParams(0,dp(44),1f))
            addView(selectAll,LinearLayout.LayoutParams(-2,dp(44)))
        })
        val search=NativeChrome.input(this).apply {hint=NativeLanguage.text(context,"曲名・ファイル名で検索");textSize=14f;setSingleLine(true)}
        body.addView(search,LinearLayout.LayoutParams(-1,dp(44)))
        var visible=scan.entries
        val list=ListView(this)
        list.adapter=object:BaseAdapter(){
            override fun getCount()=visible.size
            override fun getItem(position:Int)=visible[position]
            override fun getItemId(position:Int)=position.toLong()
            override fun getView(position:Int,convertView:View?,parent:android.view.ViewGroup):View {
                val item=visible[position]
                val readiness=if(item.ready)NativeLanguage.text(this@NativeSongsActivity,"必要なファイルが揃っています") else NativeLanguage.format(this@NativeSongsActivity,"不足: %s",item.missing.joinToString(", "))
                return LinearLayout(this@NativeSongsActivity).apply {
                    gravity=Gravity.CENTER_VERTICAL;setPadding(dp(4),0,dp(4),0)
                    val checkbox=CheckBox(context).apply {
                        isEnabled=item.ready;isChecked=item in chosen;contentDescription=item.title
                        buttonTintList=android.content.res.ColorStateList.valueOf(NativeChrome.ACCENT)
                        setOnCheckedChangeListener {_,checked->if(checked)chosen.add(item)else chosen.remove(item);updateDiscoverySelection(chosen.size)}
                    }
                    addView(checkbox,LinearLayout.LayoutParams(dp(48),rowHeight))
                    addView(LinearLayout(context).apply {
                        orientation=LinearLayout.VERTICAL
                        addView(label(item.title,13f))
                        addView(label(readiness+" · "+item.location,10f).apply {setTextColor(if(item.ready)NativeChrome.MUTED else 0xffb74232.toInt())})
                    },LinearLayout.LayoutParams(0,-2,1f))
                    isFocusable=item.ready
                    setOnClickListener {if(item.ready)checkbox.isChecked=!checkbox.isChecked}
                    setOnLongClickListener {message(item.title+"\n"+item.location+"\n"+readiness);true}
                    layoutParams=AbsListView.LayoutParams(-1,rowHeight)
                }
            }
        }
        body.addView(list,LinearLayout.LayoutParams(-1,minOf(dp(240),(frame.height()-dp(210)).coerceAtLeast(dp(80)))))
        if(scan.entries.isEmpty())body.addView(label("曲が見つかりませんでした",14f))
        search.addTextChangedListener(object:android.text.TextWatcher {
            override fun beforeTextChanged(s:CharSequence?,start:Int,count:Int,after:Int){}
            override fun onTextChanged(s:CharSequence?,start:Int,before:Int,count:Int){visible=scan.entries.filter {it.title.contains(s.toString(),true) || it.location.contains(s.toString(),true)};(list.adapter as BaseAdapter).notifyDataSetChanged()}
            override fun afterTextChanged(s:android.text.Editable?){}
        })
        discoveryDialog=NativeDialogBuilder(this).setCustomTitle(label("見つかった曲",18f).apply {setPadding(dp(24),dp(8),dp(24),dp(4))}).setView(body)
            .setPositiveButton("選んだ曲を追加"){_,_->discoveredSelection=chosen.toList();chooseImportTarget()}
            .setNegativeButton("戻る"){_,_->clearDiscovery()}.setOnCancelListener {clearDiscovery()}.create().also {dialog->
                dialog.show()
                dialog.window?.setLayout(minOf(frame.width()-dp(32),dp(560)),-2)
            }
        updateDiscoverySelection(0)
    }
    private fun updateDiscoverySelection(count:Int) {
        discoveryDialog?.getButton(AlertDialog.BUTTON_POSITIVE)?.apply {isEnabled=count>0;text=NativeLanguage.format(this@NativeSongsActivity,"選んだ %d 曲を追加",count)}
        (discoveryDialog?.findViewById<View>(android.R.id.content) as? android.view.ViewGroup)?.let {content->
            fun refresh(view:View){if(view is ListView)(view.adapter as? BaseAdapter)?.notifyDataSetChanged() else if(view is android.view.ViewGroup)(0 until view.childCount).forEach {refresh(view.getChildAt(it))}}
            refresh(content)
        }
    }
    private fun showSongFolders() = NativeFolderDialogs.show(this,kind,
        pick = { startActivityForResult(it,702) },
        work = { action -> work { action(applicationContext);storage=NativeSongStorage(this,storage.source?.let { current -> NativeFolderSources.sources(NativeContent.root(this),kind).firstOrNull { it.id==current.id } },kind);storage.refresh();folder=storage.root } })
    private fun handleImportResult(code: Int, result: Int, data: Intent?) {
        if (code in 602..604) {
            if (result != RESULT_OK || data == null) { pendingImportUris.clear(); pendingImportTarget = null;if(code==604)clearDiscovery(); return }
            if (code == 604) {
                val target = NativeSongImporter.targets(this).firstOrNull { it.source?.id == pendingImportTarget }
                val uri = data.data ?: return
                val expected = target?.source?.uri?.let(Uri::parse)
                if (expected == null || expected.authority != uri.authority ||
                    android.provider.DocumentsContract.getTreeDocumentId(expected) != android.provider.DocumentsContract.getTreeDocumentId(uri)) {
                    NativeDialogBuilder(this).setMessage("登録した保存先のフォルダを選択してください。")
                        .setPositiveButton("閉じる", null).show()
                    pendingImportUris.clear(); pendingImportTarget = null; return
                }
                val granted = runCatching { contentResolver.takePersistableUriPermission(uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION) }.isSuccess
                if (granted && NativeSongImporter.writable(this, target)) importSong(target)
                else {
                    NativeDialogBuilder(this).setMessage("保存先への書き込みを許可できませんでした。")
                        .setPositiveButton("閉じる", null).show()
                    pendingImportUris.clear(); pendingImportTarget = null
                }
            } else {
                val clips = data.clipData
                pendingImportUris = ArrayList((if (clips != null) (0 until clips.itemCount).map { clips.getItemAt(it).uri }
                    else listOfNotNull(data.data)).distinct().map { it.toString() })
                if (pendingImportUris.isEmpty()) return
                pendingImportFolder = code == 603
                chooseImportTarget()
            }
            return
        }
    }
    private fun pickSongImport(folder: Boolean) {
        val picker = Intent(if (folder) Intent.ACTION_OPEN_DOCUMENT_TREE else Intent.ACTION_OPEN_DOCUMENT).apply {
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            if (!folder) {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = "application/zip"
                putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("application/zip", "application/x-zip-compressed", "application/octet-stream"))
            }
            putExtra("android.provider.extra.INITIAL_URI", android.provider.DocumentsContract.buildDocumentUri(
                "com.android.externalstorage.documents", "primary:Download"))
        }
        startActivityForResult(picker, if (folder) 603 else 602)
    }

    private fun importSong(target: NativeSongImporter.Target) {
        val inputs = pendingImportUris.map(Uri::parse)
        if (inputs.isEmpty() && discoveredSelection==null) return
        val folder = pendingImportFolder
        if (!NativeSongImporter.writable(this, target)) {
            pendingImportTarget = target.source!!.id
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION).putExtra("android.provider.extra.INITIAL_URI",
                NativeDocumentTree.root(target.source.uri.toUri())), 604)
            return
        }
        pendingImportUris.clear(); pendingImportTarget = null
        previewImport(inputs,folder,target)
    }
    private fun previewImport(inputs: List<Uri>, folder: Boolean, target: NativeSongImporter.Target) {
        val progress=NativeDialogBuilder(this).setMessage("読み込み中").setCancelable(false).show()
        folderProgress=progress
        val scan=discovery;val chosen=discoveredSelection;discoveredSelection=null
        Thread({
            val prepared=runCatching {if(scan!=null && chosen!=null)scan.prepare(applicationContext,chosen,target) else NativeSongImporter.prepare(applicationContext,inputs,folder,target)}
            if(chosen!=null){scan?.close();discovery=null;discoveryUri=null}
            runOnUiThread {
                progress.dismiss();folderProgress=null
                if(isFinishing || isDestroyed) { prepared.getOrNull()?.close();return@runOnUiThread }
                prepared.fold(onSuccess={ batch ->
                    val count=batch.items.sumOf { it.songs }
                    val missing=batch.items.sumOf { it.missing.size }
                    val duplicates=batch.items.sumOf { it.duplicateCharts.size }
                    val summary=NativeLanguage.format(this,"保存先: %s\n曲: %d\n重複: %d\n不足ファイル: %d",target.label,count,duplicates,missing)+
                        if(batch.failures.isEmpty()) "" else "\n"+batch.failures.joinToString("\n")
                    val dialog=NativeDialogBuilder(this).setTitle("取り込み内容").setMessage(summary)
                        .setNegativeButton("戻る") { _,_ -> batch.close() }
                    fun add(skip: Boolean) {
                        val working=NativeDialogBuilder(this).setMessage("読み込み中").setCancelable(false).show()
                        folderProgress=working
                        Thread({
                            val result=runCatching { NativeSongImporter.commit(applicationContext,batch,skip).also {loadLibrary()} }
                            runOnUiThread {
                                working.dismiss();folderProgress=null
                                if(!isFinishing && !isDestroyed) result.fold(onSuccess={ report ->
                                    NativeDialogBuilder(this).setTitle("取り込み結果")
                                        .setMessage(NativeLanguage.format(this,"追加: %d 曲\nスキップ: %d 曲",report.added,report.skipped)+if(report.failures.isEmpty()) "" else "\n"+report.failures.joinToString("\n"))
                                        .setPositiveButton("追加した曲を見る") { _,_ ->
                                            storage=NativeSongStorage(this,target.source)
                                            this.folder=report.firstFolder?.let {
                                                SongFiles.inside(storage.root,File(storage.root,it)).takeIf { f -> f.isDirectory }
                                            } ?: storage.root
                                            if(!filesMode)genreFilter=null
                                            selected.clear();query="";render()
                                        }.setNegativeButton("閉じる",null).show()
                                },onFailure={ NativeDialogBuilder(this).setMessage("追加・読み込みができません。アクセス権と空き容量を確認してください。").setPositiveButton("閉じる",null).show() })
                            }
                        },"TjaImportCommit").start()
                    }
                    if(count>0) dialog.setPositiveButton(if(duplicates>0) "重複をスキップして追加" else "追加") { _,_ -> add(true) }
                    if(duplicates>0) dialog.setNeutralButton("別名で追加") { _,_ -> add(false) }
                    dialog.setOnCancelListener { batch.close() }.show()
                },onFailure={ NativeDialogBuilder(this).setMessage("追加・読み込みができません。アクセス権と空き容量を確認してください。").setPositiveButton("閉じる",null).show() })
            }
        },"TjaImportPreview").start()
    }
    private fun requestWritePermission() {
        val source=storage.source ?: return
        startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            .putExtra("android.provider.extra.INITIAL_URI",NativeDocumentTree.root(source.uri.toUri())),701)
    }
    @Deprecated("Platform folder picker")
    override fun onActivityResult(code: Int,result: Int,data: Intent?) {
        super.onActivityResult(code,result,data)
        handleImportResult(code,result,data)
        if(code in 710..712 && result==RESULT_OK && data!=null){
            val inputs=data.clipData?.let {clips->(0 until clips.itemCount).map {clips.getItemAt(it).uri}} ?: listOfNotNull(data.data)
            importAssets(inputs,NativeAssetImporter.Mode.entries[code-710]);return
        }
        if(code==701 && (result!=RESULT_OK || data?.data?.toString()!=storage.source?.uri)){clearPendingAssets();return}
        val uri=data?.data ?: return
        if(code==605 && result==RESULT_OK){postDiscovery(uri);return}
        if(code==702 && result==RESULT_OK) work { NativeFolderSources.add(applicationContext,kind,uri);storage.refresh() }

        if(code==701 && result==RESULT_OK && uri.toString()==storage.source?.uri) {
            val granted=runCatching {contentResolver.takePersistableUriPermission(uri,Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)}.isSuccess && storage.writable()
            if(granted && pendingAssetMode!=null){
                val inputs=pendingAssetUris.map(Uri::parse);val mode=NativeAssetImporter.Mode.entries[pendingAssetMode!!]
                folder=runCatching {storage.resolve(pendingAssetFolder)}.getOrNull()?.takeIf {it.isDirectory} ?: storage.root
                clearPendingAssets();importAssets(inputs,mode)
            }else{clearPendingAssets();render();if(!granted)message("保存先への書き込みを許可できませんでした。")}
        }
    }
    override fun onPause() {
        releasePreviewPlayer()
        super.onPause()
    }
    override fun onResume() {
        super.onResume()
        if(!::storage.isInitialized || busy)return
        val returning=resumedBefore;resumedBefore=true
        if(kind=="Songs" && !filesMode && !libraryReady)work {}
        else if(returning){if(filesMode)directorySnapshot=null;render()}
    }
    private fun back() {
        if(busy) return
        if(!filesMode && genreFilter!=null) {
            genreFilter=null;selected.clear();query="";render()
        } else if((filesMode || kind!="Songs") && folder.canonicalFile!=storage.root.canonicalFile) {
            navigate(folder.parentFile!!)
        } else finish()
    }
    // API 33+ dispatches through backCallback; older systems use this fallback.
    @android.annotation.SuppressLint("GestureBackNavigation")
    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean =
        NativeMenuDrum.key(this, event) || super.dispatchKeyEvent(event)
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Deprecated("Legacy back dispatch") override fun onBackPressed()=back()
    override fun onDestroy() {
        directoryRequest++;directoryTask?.cancel(true);directoryExecutor.shutdownNow()
        assetBatch?.close()
        discoveryCancel.set(true);discoveryDialog?.dismiss();discovery?.close()
        folderProgress?.dismiss()
        releasePreviewPlayer()
        if(android.os.Build.VERSION.SDK_INT>=33) backCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
        super.onDestroy()
    }
}
