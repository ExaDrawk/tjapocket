package com.drawk.tjapocket.native

/** One release hit per pointer; travel is measured between press and release. */
internal class ReleaseHitGesture {
    private data class Press(val x: Float, val y: Float, val kind: Int)
    private val presses=HashMap<Int,Press>(4)
    fun down(id: Int, x: Float, y: Float, kind: Int) { presses[id]=Press(x,y,kind) }
    fun release(id: Int, x: Float, y: Float, kind: Int, distancePx: Float): Boolean {
        val start=presses.remove(id) ?: return false
        if((start.kind<2)!=(kind<2)) return true
        val dx=x-start.x;val dy=y-start.y
        return dx*dx+dy*dy>=distancePx*distancePx
    }
    fun clear()=presses.clear()
}
