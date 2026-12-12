package com.drawk.tjapocket.native

import android.app.Activity
import android.view.FocusFinder
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ScrollView

/**
 * The lower drum for the native menus that have no drum of their own (settings, song list, licenses). It is the
 * same [TouchDrumView] as the other screens: its touches are the drum's, except on a button or another touchable part,
 * which takes its own touch.
 *
 * Areas (the same as the keys, see [NativePlayerPreferences.keyKind]): the left and right rims (D, K) move the focus
 * to the previous and next control, and when there is none in that direction they scroll the list. The faces (F, J)
 * activate the focused control. Back stays on the system button: OpenTaiko's drums do not cancel.
 */
internal object NativeMenuDrum {
    /** Wraps [content] with the drum on top; use the result as the activity's content view. */
    fun install(activity: Activity, content: View): ViewGroup {
        val host = FrameLayout(activity)
        host.addView(content, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val drum = TouchDrumView(activity, { event, area ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN) pad(activity, area)
            true
        })
        drum.outlineOnly = true
        drum.describeOperation(NativeLanguage.text(activity, "縁で項目を移動、面で決定。戻るは画面の戻る操作"))
        host.addView(drum, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        return host
    }

    /** A physical DFJK key on this menu; true when the key is a drum area and is consumed. */
    fun key(activity: Activity, event: KeyEvent): Boolean {
        val area = NativePlayerPreferences.keyKind(activity, event.keyCode) ?: return false
        // Typing in a field keeps its letters.
        if ((activity.window.decorView as? ViewGroup)?.findFocus() is EditText) return false
        if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) pad(activity, area)
        return true
    }

    /** One drum area (0..3) pressed on the menu: the same action for the drum and for the key. */
    fun pad(activity: Activity, area: Int) {
        val root = activity.window.decorView as? ViewGroup ?: return
        when (area) {
            0, 1 -> root.findFocus()?.performClick()
            2 -> move(root, View.FOCUS_BACKWARD, -1)
            3 -> move(root, View.FOCUS_FORWARD, 1)
        }
    }

    private fun move(root: ViewGroup, direction: Int, step: Int) {
        val next = FocusFinder.getInstance().findNextFocus(root, root.findFocus(), direction)
        if (next != null) {
            next.requestFocusFromTouch()
            return
        }
        // Nothing to focus that way: the list under the screen scrolls one step instead.
        val list = firstScrollView(root) ?: return
        list.smoothScrollBy(0, step * (list.height * 3 / 10).coerceAtLeast(1))
    }

    private fun firstScrollView(view: View): ScrollView? {
        if (view is ScrollView && view.isShown) return view
        if (view is ViewGroup) {
            for (index in 0 until view.childCount) firstScrollView(view.getChildAt(index))?.let { return it }
        }
        return null
    }
}
