package com.drawk.tjapocket

import android.app.Instrumentation
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.GridView
import android.widget.ImageView
import android.widget.TextView
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Catalog list view shows logical resources with previews; file view keeps raw rows. */
class ResourceCatalogInstrumentation:Instrumentation(){
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);start()}
    override fun onStart(){
        val checks=mutableListOf<String>()
        val root=NativeContent.ensure(targetContext)
        val contentIni=File(root,".tjapocket-content.ini")
        val originalContent=contentIni.takeIf {it.isFile}?.readBytes()
        val skin=File(root,"System/QA-Catalog-Skin")
        val character=File(root,"Global/Characters/QA-Catalog-Character")
        val proof=File(targetContext.filesDir,"resource-catalog-proof").apply {mkdirs()}
        val normalLabel=NativeLanguage.text(targetContext,"通常")
        val clearLabel=NativeLanguage.text(targetContext,"クリア")
        val loadingLabel=NativeLanguage.text(targetContext,"読み込み中")
        var activity:NativeSongsActivity?=null
        fun views(view:View):List<View> = listOf(view)+if(view is ViewGroup)(0 until view.childCount).flatMap {views(view.getChildAt(it))}else emptyList()
        fun field(name:String)=NativeSongsActivity::class.java.getDeclaredField(name).apply {isAccessible=true}.get(activity)
        fun setField(name:String,value:Any){NativeSongsActivity::class.java.getDeclaredField(name).apply {isAccessible=true}.set(activity,value)}
        fun onUi(action:()->Unit){var error:Throwable?=null;runOnMainSync {try{action()}catch(e:Throwable){error=e}};error?.let {throw it};waitForIdleSync()}
        fun ready(){
            val deadline=android.os.SystemClock.uptimeMillis()+60000
            while((field("busy")==true || (field("directoryTask") as? java.util.concurrent.Future<*>)?.isDone==false) && android.os.SystemClock.uptimeMillis()<deadline)android.os.SystemClock.sleep(25)
            check(field("busy")!=true);waitForIdleSync()
        }
        fun invoke(name:String,vararg args:Any){onUi {NativeSongsActivity::class.java.declaredMethods.first {it.name==name && it.parameterCount==args.size}.apply {isAccessible=true}.invoke(activity,*args)};ready()}
        fun png(file:File,color:Int){
            file.parentFile?.mkdirs()
            val bitmap=Bitmap.createBitmap(96,64,Bitmap.Config.ARGB_8888).apply {eraseColor(color)}
            file.outputStream().use {bitmap.compress(Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()
        }
        fun preview(name:String)=File(root,when(name){"skin"->"System/QA-Catalog-Skin/Graphics/3_SongSelect/Background.png";"character"->"Global/Characters/QA-Catalog-Character/Normal/0.png";else->error("kind")}).let {
            png(it,if(name=="skin")0xFF147D83.toInt() else 0xFFD9822B.toInt())
        }
        fun waitPreview(){
            val deadline=android.os.SystemClock.uptimeMillis()+8000
            while(android.os.SystemClock.uptimeMillis()<deadline){
                var loaded=false
                onUi {
                    val grid=views(activity!!.window.decorView).filterIsInstance<GridView>().single()
                    val adapter=grid.adapter as android.widget.BaseAdapter
                    loaded=(0 until adapter.count).any {i->
                        views(adapter.getView(i,null,grid)).filterIsInstance<ImageView>().any {it.drawable!=null}
                    }
                }
                if(loaded)return
                android.os.SystemClock.sleep(50)
            }
            error("Catalog preview did not load")
        }
        fun shot(name:String){
            android.os.SystemClock.sleep(150)
            uiAutomation.takeScreenshot()!!.let {bitmap->File(proof,"$name.png").outputStream().use {bitmap.compress(Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()}
        }
        fun cardByPrefix(prefix:String):View {
            lateinit var card:View
            onUi {
                val grid=views(activity!!.window.decorView).filterIsInstance<GridView>().single()
                val adapter=grid.adapter as android.widget.BaseAdapter
                val index=(0 until adapter.count).firstOrNull {i->
                    views(adapter.getView(i,null,grid)).filterIsInstance<TextView>().any {it.text.toString().startsWith(prefix)}
                } ?: error("Missing catalog card: $prefix")
                card=adapter.getView(index,null,grid)
            }
            return card
        }
        fun cardAction(prefix:String,tag:String):View {
            val card=cardByPrefix(prefix)
            lateinit var found:View
            onUi {found=views(card).firstOrNull {it.tag==tag && it.visibility==View.VISIBLE} ?: error("Missing action $tag: $prefix")}
            return found
        }
        fun clickCardAction(prefix:String,tag:String){
            val action=cardAction(prefix,tag)
            onUi {action.performClick()}
            ready()
        }
        fun selectedId(kind:String)=if(kind=="Fonts")NativeContent.selectedFont(root) else NativeContent.selected(root,kind).orEmpty()
        fun waitText(text:String){
            val deadline=android.os.SystemClock.uptimeMillis()+10000
            while(android.os.SystemClock.uptimeMillis()<deadline){
                if(uiAutomation.rootInActiveWindow?.findAccessibilityNodeInfosByText(text)?.any {it.text?.toString()==text}==true)return
                android.os.SystemClock.sleep(50)
            }
            error("Missing preview text: $text")
        }
        fun waitNoText(text:String,timeoutMs:Long=15000){
            val deadline=android.os.SystemClock.uptimeMillis()+timeoutMs
            while(android.os.SystemClock.uptimeMillis()<deadline){
                if(uiAutomation.rootInActiveWindow?.findAccessibilityNodeInfosByText(text)?.any {it.text?.toString()==text}!=true)return
                android.os.SystemClock.sleep(50)
            }
            error("Still showing preview text: $text")
        }
        fun dismissPreview(){
            uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK)
            waitForIdleSync();android.os.SystemClock.sleep(200)
        }
        val result=runCatching {
            skin.deleteRecursively();character.deleteRecursively()
            check(skin.mkdirs())
            File(skin,"SkinConfig.ini").writeText("Name=QA Catalog Skin\n")
            preview("skin")
            png(File(skin,"Graphics/11_Characters/1/Normal/0.png"),0xFF6D4AA6.toInt())
            png(File(skin,"Graphics/11_Characters/1/Normal/1.png"),0xFF9C6ADE.toInt())
            png(File(skin,"Graphics/11_Characters/1/Clear/0.png"),0xFF2E9E6B.toInt())
            png(File(skin,"Graphics/5_Game/18_PuchiChara/1.png"),0xFF1976D2.toInt())
            File(skin,"Fonts").mkdirs()
            targetContext.assets.open("skins/pocket-simple/Fonts/NotoSansJP-Medium.ttf").use {input->
                File(skin,"Fonts/QaFont.ttf").outputStream().use {output->input.copyTo(output)}
            }
            File(skin,"Sounds/Taiko").mkdirs()
            targetContext.assets.open("skins/pocket-simple/Sounds/Taiko/dong.wav").use {input->
                File(skin,"Sounds/Taiko/dong.wav").outputStream().use {output->input.copyTo(output)}
            }
            check(character.mkdirs())
            File(character,"Metadata.json").writeText("{\"Name\":\"QA Catalog Character\"}")
            preview("character")
            activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java)
                .putExtra("kind","System").putExtra("view","list").addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSongsActivity
            ready()
            onUi {
                check(field("kind")=="System" && field("filesMode")==false)
                val grid=views(activity.window.decorView).filterIsInstance<GridView>().single()
                check(grid.adapter.count>=1)
            }
            cardByPrefix("QA Catalog Skin")
            waitPreview()
            shot("skin-list")
            checks+="skin list renders preview cards"
            onUi {
                views(activity.window.decorView).filterIsInstance<TextView>().first {it.text.toString()==NativeLanguage.text(targetContext,"ファイル")}.performClick()
            }
            ready()
            onUi {
                check(field("filesMode")==true)
                check(views(activity.window.decorView).filterIsInstance<GridView>().isEmpty())
                val list=views(activity.window.decorView).filterIsInstance<android.widget.ListView>().single()
                check(list.adapter.count>=1)
            }
            shot("skin-files")
            checks+="file view keeps the raw list and no catalog grid"
            invoke("switchKind","Characters")
            onUi {setField("filesMode",false)}
            invoke("renderPage")
            ready()
            onUi {
                val grid=views(activity.window.decorView).filterIsInstance<GridView>().single()
                check(grid.adapter.count>=2)
            }
            cardByPrefix("QA Catalog Character")
            cardByPrefix("QA Catalog Skin /")
            waitPreview()
            shot("character-list")
            checks+="character list renders global and skin-embedded preview cards"
            clickCardAction("QA Catalog Skin /","catalog-select")
            check(selectedId("Characters").contains("/QA-Catalog-Skin/Graphics/11_Characters/1"))
            checks+="skin character selection changes from the catalog"
            val embeddedCharacter=cardByPrefix("QA Catalog Skin /")
            onUi {check(views(embeddedCharacter).filter {it.tag=="catalog-selection"}.all {it.visibility==View.GONE})}
            onUi {embeddedCharacter.performClick()}
            waitText(normalLabel)
            waitText(clearLabel)
            var clearChip=uiAutomation.rootInActiveWindow.findAccessibilityNodeInfosByText(clearLabel).firstOrNull {it.text?.toString()==clearLabel}
            while(clearChip!=null && !clearChip.isClickable)clearChip=clearChip.parent
            check(clearChip?.performAction(android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK)==true)
            waitForIdleSync();android.os.SystemClock.sleep(400)
            shot("character-preview")
            dismissPreview()
            checks+="embedded character card opens the animated preview and switches behaviours"
            val realCharacter=runCatching {cardByPrefix("Nijiiro Style /")}.getOrNull()
            if(realCharacter!=null){
                onUi {realCharacter.performClick()}
                waitText(normalLabel)
                waitNoText(loadingLabel)
                android.os.SystemClock.sleep(300)
                shot("character-preview-real")
                dismissPreview()
                checks+="bundled character renders its real animation"
            }
            invoke("switchKind","PuchiChara")
            onUi {setField("filesMode",false)}
            invoke("renderPage")
            ready()
            onUi {
                val grid=views(activity.window.decorView).filterIsInstance<GridView>().single()
                check(grid.adapter.count>=1)
            }
            cardByPrefix("QA Catalog Skin /")
            waitPreview()
            shot("puchi-list")
            checks+="puchi list includes skin-embedded cards"
            clickCardAction("QA Catalog Skin /","catalog-select")
            check(selectedId("PuchiChara").contains("/QA-Catalog-Skin/Graphics/5_Game/18_PuchiChara/1.png"))
            checks+="skin puchi selection changes from the catalog"
            val embeddedPuchi=cardByPrefix("QA Catalog Skin /")
            onUi {check(views(embeddedPuchi).filter {it.tag=="catalog-selection"}.all {it.visibility==View.GONE})}
            onUi {embeddedPuchi.performClick()}
            waitText(NativeLanguage.text(targetContext,"QA Catalog Skin / プチキャラ 2"))
            android.os.SystemClock.sleep(500)
            shot("puchi-preview")
            dismissPreview()
            checks+="embedded puchi card opens the in-game animation preview"
            val realPuchi=runCatching {cardByPrefix("Nijiiro Style / プチキャラ")}.getOrNull()
            if(realPuchi!=null){
                onUi {realPuchi.performClick()}
                waitText(NativeLanguage.text(targetContext,"Nijiiro Style / プチキャラ 1"))
                waitNoText(loadingLabel)
                android.os.SystemClock.sleep(250)
                shot("puchi-preview-real")
                dismissPreview()
                checks+="bundled puchi renders its real sheet animation"
            }
            invoke("switchKind","Fonts")
            onUi {setField("filesMode",false)}
            invoke("renderPage")
            ready()
            onUi {
                val grid=views(activity.window.decorView).filterIsInstance<GridView>().single()
                val adapter=grid.adapter as android.widget.BaseAdapter
                val index=(0 until adapter.count).firstOrNull {i->
                    views(adapter.getView(i,null,grid)).filterIsInstance<TextView>().any {it.text.toString()=="QA Catalog Skin / QaFont"}
                }
                check(index!=null)
                grid.setSelection(index)
            }
            android.os.SystemClock.sleep(300)
            shot("font-list")
            checks+="font list includes skin-embedded fonts"
            clickCardAction("QA Catalog Skin / QaFont","catalog-select")
            check(selectedId("Fonts")=="System/QA-Catalog-Skin/Fonts/QaFont.ttf")
            checks+="skin font selection changes from the catalog"
            invoke("switchKind","HitSounds")
            onUi {setField("filesMode",false)}
            invoke("renderPage")
            ready()
            onUi {
                val grid=views(activity.window.decorView).filterIsInstance<GridView>().single()
                check(grid.adapter.count>=1)
            }
            cardByPrefix("QA Catalog Skin /")
            shot("hitsound-list")
            clickCardAction("QA Catalog Skin /","catalog-select")
            check(selectedId("HitSounds").contains("/QA-Catalog-Skin/Sounds/Taiko"))
            val audition=cardAction("QA Catalog Skin /","catalog-audition")
            onUi {audition.performClick();check(field("previewPlayer")!=null)}
            android.os.SystemClock.sleep(500)
            shot("hitsound-preview")
            checks+="skin hit sounds appear, audition and selection changes"
        }
        runCatching {
            skin.deleteRecursively();character.deleteRecursively();NativeSkin.refreshAvailable(targetContext)
            if(originalContent!=null)contentIni.writeBytes(originalContent) else contentIni.delete()
        }
        activity?.let {onUi {it.finish()}}
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: "")
        File(proof,"result.json").writeText(report.toString(2));finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
