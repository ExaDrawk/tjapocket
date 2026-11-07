package com.drawk.tjapocket

import android.app.Instrumentation
import android.os.Bundle
import android.view.MotionEvent
import com.drawk.tjapocket.native.*
import java.io.File
import org.json.JSONObject
import org.json.JSONArray

class ReleaseHitInstrumentation: Instrumentation() {
    override fun onCreate(arguments: Bundle?) { super.onCreate(arguments);start() }
    override fun onStart() {
        val checks=mutableListOf<String>()
        val prefs=targetContext.getSharedPreferences("player-controls",0)
        val saved=prefs.all.filterKeys { it in listOf("release-hit","release-hit-distance-dp") }
        val result=runCatching {
            prefs.edit().putInt("release-hit",1).putInt("release-hit-distance-dp",24).commit()
            var mainFailure: Throwable?=null
            runOnMainSync { try {
                var allowed=true
                val hits=mutableListOf<Pair<Int,Long>>()
                val drum=TouchDrumView(targetContext,{ event,kind ->
                    if(event.actionMasked==MotionEvent.ACTION_DOWN || event.actionMasked==MotionEvent.ACTION_POINTER_DOWN) hits+=kind to event.eventTime
                    true
                },releaseHitAllowed={allowed})
                drum.layout(0,0,1000,600)
                val geometry=playerDrumGeometry(FloatArray(7),1000,600,100,0)
                val cx=geometry[0];val cy=geometry[1];val radius=geometry[2]
                var time=1000L
                fun send(action: Int,x: Float,y: Float) {
                    val e=MotionEvent.obtain(time,time,action,x,y,0)
                    try { drum.onTouchEvent(e) } finally { e.recycle() }
                    time+=1
                }
                fun gesture(x1: Float,y1: Float,x2: Float,y2: Float,end: Int=MotionEvent.ACTION_UP) {
                    hits.clear();send(MotionEvent.ACTION_DOWN,x1,y1);send(end,x2,y2)
                }
                gesture(cx,cy-50,cx,cy-50);check(hits.size==1);checks+="stationary release adds no hit"
                gesture(cx,cy-50,cx+1,cy-50);check(hits.size==1);checks+="small same-zone movement adds no hit"
                gesture(cx,cy-radius+1,cx,cy-radius-1)
                check(hits.map { it.first }==listOf(1,3) && hits[1].second-hits[0].second==1L)
                checks+="face to rim release adds rim hit after 1 ms and 2 px movement"
                gesture(cx,cy-radius-1,cx,cy-radius+1)
                check(hits.map { it.first }==listOf(3,1));checks+="rim to face release adds face hit"
                val travel=24*targetContext.resources.displayMetrics.density
                gesture(cx,cy-50,cx-travel,cy-50);check(hits.size==2 && hits.last().first==0)
                checks+="same-zone release meets density-scaled distance and uses final side"
                gesture(cx,cy-50,cx,cy-radius-1,MotionEvent.ACTION_CANCEL);check(hits.size==1)
                checks+="cancel never adds a release hit"
                hits.clear();send(MotionEvent.ACTION_DOWN,cx,cy-50);drum.cancelReleaseHits();send(MotionEvent.ACTION_UP,cx,cy-radius-1)
                check(hits.size==1);checks+="pause clears pending release"
                allowed=false;gesture(cx,cy-50,cx,cy-radius-1);check(hits.size==1)
                checks+="menu or paused input opts out"
                allowed=true;hits.clear()
                fun multi(action: Int, count: Int, secondY: Float) {
                    val properties=Array(count) { i -> MotionEvent.PointerProperties().apply { id=if(i==0)3 else 17;toolType=MotionEvent.TOOL_TYPE_FINGER } }
                    val coordinates=Array(count) { i -> MotionEvent.PointerCoords().apply { x=cx;y=if(i==0)cy-50 else secondY;pressure=1f;size=1f } }
                    val event=MotionEvent.obtain(time,time,action,count,properties,coordinates,0,0,1f,1f,0,0,android.view.InputDevice.SOURCE_TOUCHSCREEN,0)
                    try { drum.onTouchEvent(event) } finally { event.recycle() }
                    time++
                }
                multi(MotionEvent.ACTION_DOWN,1,cy-radius-1)
                multi(MotionEvent.ACTION_POINTER_DOWN or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),2,cy-radius-1)
                multi(MotionEvent.ACTION_POINTER_UP or (1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT),2,cy-radius+1)
                multi(MotionEvent.ACTION_UP,1,cy-radius+1)
                check(hits.map { it.first }==listOf(1,3,1));checks+="multi-pointer release uses lifted pointer and does not repeat other finger"
                allowed=true;prefs.edit().putInt("release-hit",0).commit();drum.refreshIllustrationSettings()
                gesture(cx,cy-50,cx,cy-radius-1);check(hits.size==1);checks+="off preserves normal press-only input"
            } catch(error: Throwable) { mainFailure=error } }
            mainFailure?.let { throw it }
        }
        prefs.edit().remove("release-hit").remove("release-hit-distance-dp").also { e -> saved.forEach { (key,value) -> e.putInt(key,value as Int) } }.commit()
        val report=JSONObject().put("passed",result.isSuccess).put("checks",JSONArray(checks)).put("error",result.exceptionOrNull()?.stackTraceToString() ?: JSONObject.NULL)
        File(targetContext.filesDir,"release-hit-tests.json").writeText(report.toString(2))
        finish(if(result.isSuccess)-1 else 0,Bundle().apply { putString("stream",report.toString(2)) })
    }
}
