package com.drawk.tjapocket.native

import android.content.Context
import android.graphics.*
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.widget.*
import org.json.JSONObject
import java.io.File
import androidx.core.graphics.drawable.toDrawable
import android.annotation.SuppressLint

/** Compact training controls leave the lane, song title and lower drum unobstructed. */
// Base button sizes in 720p design units, 1.4× the historical dp sizes. The
// actual size is these units times the skin stage scale, floored at 48dp so
// the touch target stays usable on dense or downscaled stages.
private const val DESIGN_SIDE = 50.4f
private const val DESIGN_CLOSE = 67.2f
private const val DESIGN_CONTROL_X = 16.8f
private const val DESIGN_CONTROL_Y = 8.4f
private const val DESIGN_ICON = 28f
private const val DESIGN_CLOSE_ICON = 33.6f

@SuppressLint("ViewConstructor")
// Programmatic only: instantiated in code with required arguments, never inflated from XML.
internal class NativeTrainingView(context: Context, directory: String,
    private val stageBounds: (() -> RectF)? = null,
    private val action: (Int, Double) -> Unit,
) : FrameLayout(context) {
    private val config=JSONObject(NativeBridge.nativeTrainingSkinConfig(directory))
    internal val audio=NativeTrainingAudio(context,directory)
    fun playCue(cue:NativeTrainingAudio.Cue)=audio.play(cue)
    private val design=config.optString("Resolution","1280,720")
        .split(',').map { it.trim().toFloatOrNull()?.takeIf { value -> value>0f } ?: 1280f }
    private val images=listOf("ProgressBar_Red","ProgressBar_White","GoGoPoint","GoGoRange","JumpPoint","Speed_Measure","BigNumber","SmallNumber")
        .associateWith { BitmapFactory.decodeFile(File(directory,"Graphics/5_Game/19_Training/$it.png").path) }
    private var state=JSONObject()
    private val paint=Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val ink=0xff193544.toInt()
    private val muted=0xff607580.toInt()
    private val accent=0xffe94e40.toInt()
    private val font=NativeChrome.font(context)
    private fun trainingIconScalePx()=trainingControlSide()*DESIGN_ICON/DESIGN_SIDE
    private fun trainingControlSide()=maxOf(DESIGN_SIDE*stageScale(),dp(44).toFloat())
    private fun trainingCloseControlSide()=maxOf(DESIGN_CLOSE*stageScale(),dp(44).toFloat())
    private val play=NativeChrome.iconButton(context,NativeChrome.Icon.PLAY,"再生",20,{trainingIconScalePx()}) { action(11,0.0) }
    private val pause=NativeChrome.iconButton(context,NativeChrome.Icon.PAUSE,"一時停止",20,{trainingIconScalePx()}) { action(0,0.0) }
    private val stop=NativeChrome.iconButton(context,NativeChrome.Icon.STOP,"停止",20,{trainingIconScalePx()}) { action(17,0.0) }
    private val previous=NativeChrome.iconButton(context,NativeChrome.Icon.PREVIOUS,"前の目印",20,{trainingIconScalePx()}) { action(6,0.0) }
    private val next=NativeChrome.iconButton(context,NativeChrome.Icon.NEXT,"次の目印",20,{trainingIconScalePx()}) { action(7,0.0) }
    private val transport=FrameLayout(context)
    private val rate=label("",16f)
    private val bookmark=NativeChrome.iconButton(context,NativeChrome.Icon.PIN,"目印を付ける",20,{trainingIconScalePx()}) { action(5,0.0) }
    private val settings=NativeChrome.iconButton(context,NativeChrome.Icon.GEAR,"練習設定",20,{trainingIconScalePx()}) { showDetails() }
    private val close=NativeChrome.iconButton(context,NativeChrome.Icon.CLOSE,"終了",24,{trainingCloseControlSide()*DESIGN_CLOSE_ICON/DESIGN_CLOSE}) { action(-1,0.0) }
    private val slower=button("−","速度 −") { action(4,-1.0) }
    private val faster=button("＋","速度 ＋") { action(4,1.0) }
    private var syncing=false
    private var priorityTouchTarget:View?=null
    private val priorityScreen=IntArray(2)
    private var previewPending=false
    internal var previewFrames=0; private set
    internal var previewWorkNs=0L; private set
    internal var previewMaxNs=0L; private set
    private val previewFrame: Runnable=Runnable {
        previewPending=false
        if(syncing) {
            val started=System.nanoTime()
            action(16,position.progress/10000.0*state.optDouble("end",1.0))
            val work=System.nanoTime()-started
            previewFrames++; previewWorkNs+=work; previewMaxNs=maxOf(previewMaxNs,work)
        }
    }
    private val position: SeekBar=SeekBar(context).apply {
        contentDescription=word("再生位置"); max=10000
        setPadding(0,0,0,0); thumb=null; thumbOffset=0
        progressDrawable=Color.TRANSPARENT.toDrawable()
        background=null; splitTrack=false
        setOnSeekBarChangeListener(object: SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: SeekBar?, value: Int, user: Boolean) {
                if(user) {
                    if(!previewPending) { previewPending=true; postOnAnimation(previewFrame) }
                    invalidate()
                }
            }
            override fun onStartTrackingTouch(bar: SeekBar?) {
                syncing=true
                if(!state.optBoolean("paused")) return
            }
            override fun onStopTrackingTouch(bar: SeekBar?) {
                val time=(bar?.progress ?: 0)/10000.0*state.optDouble("end",1.0)
                removeCallbacks(previewFrame); previewPending=false
                syncing=false; action(15,time)
            }
        })
    }
    private val priorityControls=listOf(settings,bookmark,previous,transport,next,close)
    private var detail: android.app.AlertDialog?=null
    private var detailAuto: Switch?=null
    private var detailBranch: Button?=null
    private var detailScroll: TextView?=null
    private var detailFixed: Button?=null
    private var lastUpdate=0L

    private fun dp(value: Int)=NativeChrome.dp(context,value)
    private fun word(text: String)=NativeLanguage.text(context,text)
    private fun label(text: String,size: Float)=NativeChrome.label(context,text,size,ink,font).apply { gravity=Gravity.CENTER_VERTICAL; setSingleLine(true) }
    private fun button(text: String, description: String=text, primary: Boolean=false, click: ()->Unit)=Button(context).apply {
        this.text=word(text); contentDescription=word(description); textSize=14f; typeface=font
        isAllCaps=false; includeFontPadding=false; minimumWidth=0; minimumHeight=0
        setPadding(dp(8),0,dp(8),0); setTextColor(if(primary) Color.WHITE else ink)
        stateListAnimator=null; elevation=0f; translationZ=0f
        maxLines=1; ellipsize=android.text.TextUtils.TruncateAt.END
        if(android.os.Build.VERSION.SDK_INT>=26) setAutoSizeTextTypeUniformWithConfiguration(10,14,1,android.util.TypedValue.COMPLEX_UNIT_SP)
        else textSize=12f
        background=android.graphics.drawable.RippleDrawable(android.content.res.ColorStateList.valueOf(0x30193544),
            android.graphics.drawable.GradientDrawable().apply {
                setColor(if(primary) ink else Color.TRANSPARENT)
                cornerRadius=dp(3).toFloat()
                if(!primary) setStroke(dp(1),0xffc7d8df.toInt())
            },null)
        setOnClickListener { click() }
    }
    private fun LinearLayout.item(view: View,width: Int=-2,weight: Float=0f) {
        (view.parent as? android.view.ViewGroup)?.removeView(view)
        addView(view,LinearLayout.LayoutParams(if(width<0) width else dp(width),dp(48),weight).apply { marginEnd=dp(8) })
    }

    init {
        setWillNotDraw(false)
        addView(position,LayoutParams(1,dp(48)))
        rate.contentDescription=word("再生速度")
        listOf(play,pause,stop).forEach { it.background=NativeChrome.interactive(context,Color.WHITE,8) }
        listOf(settings,bookmark,previous,next,play,pause,stop).forEach {
            it.background=android.graphics.drawable.InsetDrawable(it.background,dp(3))
        }
        transport.addView(play,LayoutParams(-1,-1))
        transport.addView(LinearLayout(context).apply {
            addView(pause,LinearLayout.LayoutParams(0,-1,1f))
            addView(stop,LinearLayout.LayoutParams(0,-1,1f).apply { leftMargin=dp(2) })
        },LayoutParams(-1,-1))
        listOf(bookmark,settings,previous,transport,next,close).forEach {addView(it,LayoutParams(dp(48),dp(48)))}
    }

    private fun coordinate(key: String,fallback: String)=config.optString(key,fallback).split(',')
        .map { it.trim().toFloatOrNull() ?: 0f }

    private fun stageScale(): Float {
        val bounds=stageBounds?.invoke()
        return minOf((bounds?.width() ?: width.toFloat())/design[0],
            (bounds?.height() ?: height.toFloat())/design.getOrElse(1){720f})
    }
    private fun stageX(scale: Float): Float = stageBounds?.invoke()?.let { it.left+(it.width()-design[0]*scale)/2 }
        ?: ((width-design[0]*scale)/2)
    private fun stageY(scale: Float): Float = stageBounds?.invoke()?.let { it.top+(it.height()-design.getOrElse(1){720f}*scale)/2 }
        ?: ((height-design.getOrElse(1){720f}*scale)/2)

    private val progressBarAt = coordinate("Game_Training_ProgressBar_XY", "333,378")
    private val gogoY = coordinate("Game_Training_GoGoPoint_Y", "396")[0]
    private val bookmarkY = coordinate("Game_Training_JumpPoint_Y", "375")[0]
    private val progressBarBounds = RectF()
    private val progressSource = Rect()
    private val closeHitRect = Rect()
    private val progressDestination = RectF()

    private fun barBounds(scale: Float, originX: Float, originY: Float): RectF {
        val bitmap=images["ProgressBar_Red"]
        val x=originX+progressBarAt[0]*scale
        val y=originY+progressBarAt.getOrElse(1){378f}*scale
        progressBarBounds.set(x,y,x+(bitmap?.width ?: 685)*scale,y+(bitmap?.height ?: 12)*scale)
        return progressBarBounds
    }

    // A TouchDelegate cannot retarget its bounds after creation, so it is rebuilt here at layout time.
    @SuppressLint("DrawAllocation")
    override fun onLayout(changed: Boolean,left: Int,top: Int,right: Int,bottom: Int) {
        super.onLayout(changed,left,top,right,bottom)
        val scale=stageScale()
        val bar=barBounds(scale,stageX(scale),stageY(scale))
        position.layout(bar.left.toInt(),(bar.centerY()-dp(24)).toInt(),bar.right.toInt(),(bar.centerY()+dp(24)).toInt())
        val margin=dp(16).toFloat()
        val gap=0f
        // Touch-target floor; chosen so the two-row group never reaches the
        // score panel (y >= 192 skin units on 1280x720 stages).
        val side=trainingControlSide()
        val controlX=DESIGN_CONTROL_X*scale
        val controlY=DESIGN_CONTROL_Y*scale
        val closeSide=trainingCloseControlSide()
        fun place(view:View,x:Float,y:Float,w:Float=side,h:Float=side){
            val iw=w.toInt().coerceAtLeast(1);val ih=h.toInt().coerceAtLeast(1)
            view.measure(View.MeasureSpec.makeMeasureSpec(iw,View.MeasureSpec.EXACTLY),View.MeasureSpec.makeMeasureSpec(ih,View.MeasureSpec.EXACTLY))
            view.layout(x.toInt(),y.toInt(),x.toInt()+iw,y.toInt()+ih)
        }
        place(settings,controlX,controlY);place(bookmark,controlX+side+gap,controlY)
        val rowY=controlY+side
        place(previous,controlX,rowY)
        place(transport,controlX+side+gap,rowY,side*2)
        place(next,controlX+side*3+gap*2,rowY)
        place(close,width-margin-closeSide,controlY,closeSide,closeSide)
        closeHitRect.set((close.right-dp(48)).coerceAtLeast(0),close.top,close.right,(close.top+dp(48)).coerceAtMost(height))
        touchDelegate=android.view.TouchDelegate(Rect(closeHitRect),close)
    }

    private fun showDetails() {
        if(detail?.isShowing==true) return
        if(!state.optBoolean("paused")) action(0,0.0)
        val body=LinearLayout(context).apply { orientation=LinearLayout.VERTICAL; setPadding(dp(20),dp(4),dp(20),dp(12)) }
        val columns=LinearLayout(context).apply { orientation=LinearLayout.HORIZONTAL }
        val left=LinearLayout(context).apply { orientation=LinearLayout.VERTICAL }
        val right=LinearLayout(context).apply { orientation=LinearLayout.VERTICAL }
        columns.addView(left,LinearLayout.LayoutParams(0,-2,1f).apply { marginEnd=dp(8) })
        columns.addView(right,LinearLayout.LayoutParams(0,-2,1f))
        body.addView(columns)
        fun group(parent: LinearLayout, title: String, vararg controls: View) {
            parent.addView(label(title,14f),LinearLayout.LayoutParams(-1,dp(30)))
            parent.addView(LinearLayout(context).apply {
                gravity=Gravity.CENTER_VERTICAL
                controls.forEach { item(it,if(it is TextView && it !is Button && it !is Switch) 48 else if(it is Switch || it===detailBranch || it===detailFixed) 116 else 40) }
            },LinearLayout.LayoutParams(-1,dp(48)))
        }
        detailAuto=Switch(context).apply {
            text=word("オート演奏");contentDescription=word("オート");textSize=14f;typeface=font;setTextColor(ink)
            NativeChrome.styleSwitch(this)
            setPadding(0,0,dp(8),0);setOnClickListener { action(8,0.0) }
        }
        left.addView(detailAuto,LinearLayout.LayoutParams(-1,dp(78)))
        detailBranch=button("分岐","分岐") { action(9,((state.optInt("branch")+1)%3).toDouble()) }
        detailFixed=button("しない","見た目速度固定") {
            NativeFixedScroll.choose(context,state.optDouble("baseBpm").toFloat()) { bpm,scroll -> action(if(scroll>0f) 19 else 18,if(scroll>0f) scroll.toDouble() else bpm.toDouble()) }
        }
        group(right,"見た目速度固定",detailFixed!!)
        rate.gravity=Gravity.CENTER
        group(left,"再生速度",slower,rate,faster)
        detailScroll=label("",16f).apply { gravity=Gravity.CENTER }
        group(right,"スクロール速度",button("−","譜面 −") { action(10,-1.0) },detailScroll!!,button("＋","譜面 ＋") { action(10,1.0) })
        if(state.optBoolean("hasBranches")) group(left,"分岐",detailBranch!!)
        val scroll=ScrollView(context).apply { addView(body) }
        detail=NativeDialogBuilder(context).setTitle("練習設定").setView(scroll)
            .setNeutralButton("設定") { _,_ ->
                context.startActivity(android.content.Intent(context,NativeSettingsActivity::class.java).putExtra("fixedScrollBaseBpm",state.optDouble("baseBpm").toFloat()))
            }.setPositiveButton("閉じる",null).create().also { dialog ->
            dialog.setOnDismissListener { detail=null; detailAuto=null; detailBranch=null; detailScroll=null; detailFixed=null }
            dialog.show()
            dialog.window?.setGravity(Gravity.CENTER)
            dialog.window?.setLayout(minOf((width*0.92f).toInt(),dp(560)),-2)
        }
        update(state)
    }

    // Runtime-translated labels combined with plain numeric scales and counts.
    @SuppressLint("SetTextI18n")
    fun update(nextState: JSONObject) {
        state=nextState
        val stopped=state.optBoolean("paused")
        position.isEnabled=stopped
        if(!stopped && syncing) { syncing=false;removeCallbacks(previewFrame);previewPending=false }
        slower.isEnabled=stopped; faster.isEnabled=stopped
        slower.alpha=if(stopped) 1f else 0.35f; faster.alpha=slower.alpha
        play.visibility=if(stopped) View.VISIBLE else View.GONE
        (pause.parent as View).visibility=if(stopped) View.GONE else View.VISIBLE
        val marksForNavigation=state.optJSONArray("bookmarks")
        val nowTime=state.optDouble("time")
        previous.isEnabled=marksForNavigation!=null && (0 until marksForNavigation.length()).any { marksForNavigation.getJSONArray(it).optDouble(1)<nowTime-0.5 }
        next.isEnabled=marksForNavigation!=null && (0 until marksForNavigation.length()).any { marksForNavigation.getJSONArray(it).optDouble(1)>nowTime+0.5 }
        previous.alpha=if(previous.isEnabled)1f else 0.35f;next.alpha=if(next.isEnabled)1f else 0.35f
        if (detail != null) rate.text=String.format(java.util.Locale.US,"× %.1f",state.optDouble("rate",1.0))
        if(!syncing) position.progress=(state.optDouble("time",0.0)/state.optDouble("end",1.0).coerceAtLeast(1.0)*10000).toInt().coerceIn(0,10000)
        val marks=state.optJSONArray("bookmarks")
        val marked=marks!=null && (0 until marks.length()).any { marks.getJSONArray(it).optInt(0)==state.optInt("measure") }
        if(bookmark.isSelected!=marked){
            bookmark.isSelected=marked
            bookmark.contentDescription=word(if(marked)"目印を外す" else "目印を付ける")
            bookmark.invalidate()
        }
        detailAuto?.let { if(it.isChecked!=state.optBoolean("auto")) it.isChecked=state.optBoolean("auto") }
        detailBranch?.text=word("分岐")+"  "+word(listOf("普通","玄人","達人")[state.optInt("branch").coerceIn(0,2)])
        detailScroll?.text=String.format(java.util.Locale.US,"× %.1f",state.optDouble("scrollSpeed",1.0))
        detailFixed?.text=when {
            state.optDouble("fixedBpm")>0 -> "${NativeFixedScroll.format(state.optDouble("fixedBpm").toFloat())} BPM"
            state.optDouble("fixedScroll")>0 -> "× ${state.optDouble("fixedScroll").toFloat()}"
            else -> word("しない")
        }
        invalidate()
    }

    private fun step(delta: Int) {
        if(!state.optBoolean("paused")) return
        action(1,delta.toDouble())
    }

    fun handleDrum(kind: Int): Boolean {
        if(!state.optBoolean("paused")) return false
        if(kind==2 || kind==3) step(if(kind==2) -1 else 1)
        else action(11,0.0)
        return true
    }

    /** Keep explicit controls and the stopped seek target ahead of the full-window
     * drum for input, without changing how any layer is painted. */
    fun dispatchPriorityTouch(event:MotionEvent):Boolean {
        if(event.actionMasked==MotionEvent.ACTION_DOWN){
            priorityTouchTarget=null
            if(!isShown)return false
            fun hit(target:View):Boolean {
                if(!target.isEnabled || !target.isShown)return false
                target.getLocationOnScreen(priorityScreen)
                return event.rawX>=priorityScreen[0] && event.rawX<priorityScreen[0]+target.width &&
                    event.rawY>=priorityScreen[1] && event.rawY<priorityScreen[1]+target.height
            }
            priorityTouchTarget=priorityControls.firstOrNull {hit(it)} ?: position.takeIf {hit(it)}
        }
        val target=priorityTouchTarget ?: return false
        val local=MotionEvent.obtain(event)
        if(!target.isEnabled)local.action=MotionEvent.ACTION_CANCEL
        local.offsetLocation(event.rawX-event.x-priorityScreen[0],event.rawY-event.y-priorityScreen[1])
        target.dispatchTouchEvent(local);local.recycle()
        if(event.actionMasked==MotionEvent.ACTION_UP || event.actionMasked==MotionEvent.ACTION_CANCEL || !target.isEnabled)priorityTouchTarget=null
        return true
    }

    fun handleKey(code: Int): Boolean {
        if(code==KeyEvent.KEYCODE_SPACE || code==KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE) { action(if(state.optBoolean("paused")) 11 else 0,0.0); return true }
        when(code) {
            KeyEvent.KEYCODE_A -> { action(8,0.0); return true }
            KeyEvent.KEYCODE_1 -> { action(9,0.0); return true }
            KeyEvent.KEYCODE_2 -> { action(9,1.0); return true }
            KeyEvent.KEYCODE_3 -> { action(9,2.0); return true }
            KeyEvent.KEYCODE_DPAD_UP -> { action(10,1.0); return true }
            KeyEvent.KEYCODE_DPAD_DOWN -> { action(10,-1.0); return true }
        }
        if(code==KeyEvent.KEYCODE_B) { action(5,0.0); return true }
        if(!state.optBoolean("paused")) return false
        val skip=context.getSharedPreferences("game-settings",Context.MODE_PRIVATE).getInt("training-skip-measures",0).coerceIn(0,9999)
        when(code) {
            KeyEvent.KEYCODE_DPAD_LEFT -> step(-1)
            KeyEvent.KEYCODE_DPAD_RIGHT -> step(1)
            KeyEvent.KEYCODE_PAGE_UP -> action(1,-skip.toDouble())
            KeyEvent.KEYCODE_PAGE_DOWN -> action(1,skip.toDouble())
            KeyEvent.KEYCODE_MOVE_HOME -> action(2,0.0)
            KeyEvent.KEYCODE_MOVE_END -> action(3,0.0)
            KeyEvent.KEYCODE_MINUS -> action(4,-1.0)
            KeyEvent.KEYCODE_EQUALS -> action(4,1.0)
            else -> return false
        }
        return true
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val scale = stageScale()
        val originX = stageX(scale)
        val originY = stageY(scale)
        drawMeasureAndSpeed(canvas, scale, originX, originY)
        val bar=barBounds(scale, originX, originY)
        val end=state.optDouble("end",1.0).coerceAtLeast(1.0)
        val fraction=if(syncing) position.progress/10000.0 else (state.optDouble("time")/end).coerceIn(0.0,1.0)
        fun progressImage(name: String,fraction: Double) {
            val bitmap=images[name] ?: return
            val clipped=(bitmap.width*fraction.coerceIn(0.0,1.0)).toInt()
            if(clipped>0) {
                progressSource.set(0, 0, clipped, bitmap.height)
                progressDestination.set(bar.left, bar.top, bar.left+bar.width()*clipped/bitmap.width, bar.bottom)
                canvas.drawBitmap(bitmap, progressSource, progressDestination, paint)
            }
        }
        paint.color=0xCC37474F.toInt();canvas.drawRect(bar,paint)
        progressImage("ProgressBar_White",state.optDouble("furthest")/end)
        progressImage("ProgressBar_Red",fraction)
        val cursor=bar.left+bar.width()*fraction.toFloat()
        paint.color=Color.WHITE;canvas.drawRoundRect(cursor-dp(2),bar.top-dp(3),cursor+dp(2),bar.bottom+dp(3),2f,2f,paint)
        fun marker(bitmap: Bitmap, time: Double, y: Float) {
            val x=bar.left+bar.width()*(time/end).toFloat()
            val half=bitmap.width*scale/2
            progressDestination.set(x-half,y,x+half,y+bitmap.height*scale)
            canvas.drawBitmap(bitmap,null,progressDestination,paint)
        }
        state.optJSONArray("gogoRanges")?.let { ranges ->
            val bitmap=images["GoGoPoint"]
            if(bitmap!=null) {
                val y=originY+gogoY*scale
                for(i in 0 until ranges.length()) {
                    val range=ranges.getJSONArray(i)
                    val start=range.optDouble(0).coerceIn(0.0,end);val finish=range.optDouble(1).coerceIn(start,end)
                    images["GoGoRange"]?.let { line ->
                        val bottom=y+bitmap.height*scale
                        progressDestination.set(bar.left+bar.width()*(start/end).toFloat(),bottom-line.height*scale,
                            bar.left+bar.width()*(finish/end).toFloat(),bottom)
                        canvas.drawBitmap(line,null,progressDestination,paint)
                    }
                    marker(bitmap,start,y)
                    marker(bitmap,finish,y)
                }
            }
        }
        val jumpPoint = images["JumpPoint"]
        if (jumpPoint != null) state.optJSONArray("bookmarks")?.let { marks ->
            val y = originY + bookmarkY * scale
            for (i in 0 until marks.length()) marker(jumpPoint, marks.getJSONArray(i).getDouble(1), y)
        }
        val now=android.os.SystemClock.uptimeMillis()
        val interval=if(state.optBoolean("scrolling")) 16L else if(state.optBoolean("paused"))33L else 100L
        if(now-lastUpdate>=interval) { lastUpdate=now; post { (context as? NativeGameActivity)?.refreshTrainingDisplay() } }
        postInvalidateDelayed(interval)
    }

    private val numberSource=Rect()
    private val numberDestination=RectF()
    private val measurePanelAt=coordinate("Game_Training_Speed_Measure","0,360")
    private val totalMeasureAt=coordinate("Game_Training_MaxMeasureCount_XY","284,377")
    private val currentMeasureAt=coordinate("Game_Training_CurrentMeasureCount_XY","254,370")
    private val speedDisplayAt=coordinate("Game_Training_SpeedDisplay_XY","110,370")
    private val bigNumberCell=config.optString("Game_Training_BigNumber_Width","20").toIntOrNull() ?: 20
    private val smallNumberCell=config.optString("Game_Training_SmallNumber_Width","17").toIntOrNull() ?: 17
    private fun drawMeasureAndSpeed(canvas:Canvas, scale:Float, ox:Float, oy:Float){
        images["Speed_Measure"]?.let {image->
            val at=measurePanelAt
            numberDestination.set(ox+at[0]*scale,oy+at[1]*scale,ox+(at[0]+image.width)*scale,oy+(at[1]+image.height)*scale)
            canvas.drawBitmap(image,null,numberDestination,paint)
        }
        fun digits(name:String,text:String,at:List<Float>,right:Boolean,offset:Float=0f,integerSpacing:Boolean=false){
            val image=images[name] ?: return
            val cell=(if(name=="BigNumber")bigNumberCell else smallNumberCell).coerceIn(1,image.width)
            val step=(cell-2).coerceAtLeast(1).toFloat()
            var x=at[0]+offset-if(right)(if(integerSpacing)cell.toFloat() else step)*(text.length-1)else 0f
            for(ch in text){
                val digit=ch-'0'
                if(digit in 0..9 && (digit+1)*cell<=image.width){
                    numberSource.set(digit*cell,0,(digit+1)*cell,image.height)
                    numberDestination.set(ox+x*scale,oy+at[1]*scale,ox+(x+cell)*scale,oy+(at[1]+image.height)*scale)
                    canvas.drawBitmap(image,numberSource,numberDestination,paint)
                }
                x+=step
            }
        }
        digits("SmallNumber",state.optInt("count").toString(),totalMeasureAt,false)
        digits("BigNumber",state.optInt("measure",1).toString(),currentMeasureAt,true)
        val speed=kotlin.math.floor(state.optDouble("rate",1.0)*10+0.5).toInt()
        digits("BigNumber",(speed%10).toString(),speedDisplayAt,false)
        digits("BigNumber",(speed/10).toString(),speedDisplayAt,true,-25f,true)
    }

    override fun onDetachedFromWindow() { priorityTouchTarget=null;removeCallbacks(previewFrame); detail?.dismiss();audio.close(); super.onDetachedFromWindow(); images.values.forEach { it?.recycle() } }
}

