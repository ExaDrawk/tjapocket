package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.*
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONObject
import org.json.JSONArray

/** Uses identical files and UI actions on the installed old and new APKs. */
class FileViewPerformanceInstrumentation:Instrumentation(){
    private var phase="final"
    override fun onCreate(arguments:Bundle?){super.onCreate(arguments);phase=arguments?.getString("phase") ?: "final";start()}
    override fun onStart(){
        val storage=NativeSongStorage(targetContext,kind="Fonts")
        val fixture=File(storage.root,"File-View-QA-"+System.currentTimeMillis()).apply {check(mkdir())}
        val proof=File(targetContext.filesDir,"file-view-proof").apply {mkdirs()}
        val checks=mutableListOf<String>();val timings=mutableListOf<Double>()
        var activity:NativeSongsActivity?=null;var diskReads=0;var rootReached=false;var createDelta=0;var bindDelta=0;var scansBefore:Int?=null;var scansAfter:Int?=null
        fun field(name:String):Any? = NativeSongsActivity::class.java.declaredFields.firstOrNull {it.name==name}?.apply {isAccessible=true}?.get(activity)
        fun onUi(action:()->Unit){var error:Throwable?=null;runOnMainSync {try{action()}catch(e:Throwable){error=e}};error?.let {throw it};waitForIdleSync()}
        fun views(v:View):List<View> = listOf(v)+if(v is ViewGroup)(0 until v.childCount).flatMap {views(v.getChildAt(it))}else emptyList()
        fun ready(){
            val deadline=android.os.SystemClock.uptimeMillis()+60000
            while((field("busy")==true || (field("directoryTask") as? java.util.concurrent.Future<*>)?.isDone==false) && android.os.SystemClock.uptimeMillis()<deadline)android.os.SystemClock.sleep(25)
            check(field("busy")!=true);waitForIdleSync()
        }
        fun invoke(name:String,vararg args:Any){onUi {NativeSongsActivity::class.java.declaredMethods.first {it.name==name && it.parameterCount==args.size}.apply {isAccessible=true}.invoke(activity,*args)};ready()}
        fun scanCount()=(field("fileScanCount") as? java.util.concurrent.atomic.AtomicInteger)?.get()
        val result=runCatching {
            repeat(2000){File(fixture,"entry%04d.bin".format(it)).writeBytes(byteArrayOf(1))}
            File(fixture,"child/deep").mkdirs()
            activity=startActivitySync(android.content.Intent(targetContext,NativeSongsActivity::class.java).putExtra("kind","Fonts").putExtra("view","files").putExtra("folder",fixture.name).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)) as NativeSongsActivity
            ready()
            lateinit var search:EditText;lateinit var list:ListView
            onUi {val all=views(activity!!.window.decorView);search=all.filterIsInstance<EditText>().single();list=all.filterIsInstance<ListView>().single();check(list.adapter.count==2001)}
            checks+="2000 files and a directory are listed without chart parsing"
            scansBefore=scanCount()
            for(query in listOf("0","00","000","")){
                onUi {
                    val old=android.os.StrictMode.getThreadPolicy()
                    android.os.StrictMode.setThreadPolicy(android.os.StrictMode.ThreadPolicy.Builder(old).detectDiskReads().penaltyListener(java.util.concurrent.Executor {it.run()}) {violation->if(violation is android.os.strictmode.DiskReadViolation)diskReads++}.build())
                    try {val start=System.nanoTime();search.setText(query);timings+=(System.nanoTime()-start)/1_000_000.0}
                    finally {android.os.StrictMode.setThreadPolicy(old)}
                }
                onUi {check(list.adapter.count==fixture.listFiles()!!.count {it.name.contains(query,true)})}
            }
            scansAfter=scanCount()
            if(phase=="final"){check(scansBefore==scansAfter && scansBefore!=null);check(diskReads==0){"Search performed $diskReads UI disk reads"}}
            checks+="search result counts match; search latency and UI disk reads recorded"
            val beforeCreate=(field("rowCreateCount") as? Int) ?: 0;val beforeBind=(field("rowBindCount") as? Int) ?: 0
            repeat(24){step->onUi {list.setSelection((step*83).coerceAtMost(list.adapter.count-1))}}
            createDelta=((field("rowCreateCount") as? Int) ?: 0)-beforeCreate;bindDelta=((field("rowBindCount") as? Int) ?: 0)-beforeBind
            if(phase=="final"){
                check(bindDelta>30 && createDelta<30){"Created $createDelta rows for $bindDelta bindings"}
                onUi {
                    val adapter=list.adapter as BaseAdapter
                    val first=adapter.getView(0,null,list)
                    check(adapter.getView(100,first,list)===first)
                    val expected=(field("visibleSongs") as List<*>)[100] as File
                    val checkbox=views(first).filterIsInstance<CheckBox>().single()
                    checkbox.performClick();check((field("selected") as Set<*>).contains(expected));checkbox.performClick()
                }
                checks+="scrolling reuses rows and recycled checkboxes select the current file"
            }
            onUi {list.setSelection(0)}
            android.os.SystemClock.sleep(200)
            uiAutomation.takeScreenshot()!!.let {bitmap->File(proof,"$phase.png").outputStream().use {bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG,100,it)};bitmap.recycle()}
            invoke("navigate",File(fixture,"child/deep"))
            onUi {check(views(activity!!.window.decorView).filterIsInstance<TextView>().first {it.text.toString()==fixture.name}.performClick())};ready()
            check((field("folder") as File).canonicalFile==fixture.canonicalFile)
            checks+="ancestor breadcrumb jumps directly to its folder"
            onUi {check(views(activity!!.window.decorView).filterIsInstance<TextView>().first {it.text.toString()==NativeLanguage.text(targetContext,"標準")}.performClick())};ready()
            rootReached=(field("folder") as File).canonicalFile==storage.root.canonicalFile
            if(phase=="final")check(rootReached)
            else if(!rootReached){uiAutomation.performGlobalAction(android.accessibilityservice.AccessibilityService.GLOBAL_ACTION_BACK);waitForIdleSync()}
            checks+="root breadcrumb behavior recorded"
        }
        activity?.let {onUi {it.finish()}}
        check(fixture.parentFile.canonicalFile==storage.root.canonicalFile);fixture.deleteRecursively()
        val report=JSONObject().put("phase",phase).put("passed",result.isSuccess).put("files",2000).put("searchMs",JSONArray(timings)).put("uiDiskReadsDuringSearch",diskReads)
            .put("directoryScansBeforeSearch",scansBefore ?: JSONObject.NULL).put("directoryScansAfterSearch",scansAfter ?: JSONObject.NULL).put("rowsCreatedWhileScrolling",if(field("rowCreateCount")==null)JSONObject.NULL else createDelta).put("rowsBoundWhileScrolling",if(field("rowBindCount")==null)JSONObject.NULL else bindDelta).put("rootBreadcrumbNavigatesDirectly",rootReached)
            .put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: "")
        File(proof,"$phase.json").writeText(report.toString(2));finish(if(result.isSuccess)-1 else 0,Bundle().apply {putString("stream",report.toString(2))})
    }
}
