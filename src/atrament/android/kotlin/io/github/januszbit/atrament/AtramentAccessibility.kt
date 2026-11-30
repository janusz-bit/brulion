// Atrament's semantic tree as Android's virtual views (docs/ATRAMENT.md "M4, step 2"): TalkBack
// reads AtramentView's elements through this provider. What a node says comes from the native
// side (androidaccessibility.h: its class, texts, states, actions, range, bounds in the view's px);
// the accessibility focus is TalkBack's own and is kept here; the other actions go to the element.
package io.github.januszbit.atrament

import android.os.Build
import android.os.Bundle
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider

internal class AtramentAccessibility(private val view: AtramentView) : AccessibilityNodeProvider() {
    private companion object {
        // The flags' bits, as jni.cpp packs them.
        const val CLICKABLE = 1
        const val FOCUSABLE = 2
        const val FOCUSED = 4
        const val CHECKABLE = 8
        const val CHECKED = 16
        const val ENABLED = 32
        const val EDITABLE = 64
        const val MULTILINE = 128
        const val PASSWORD = 256
        const val SCROLLABLE = 512
        const val SELECTED = 1024
        const val HEADING = 2048
        const val VISIBLE = 4096
    }

    private var accessibilityFocus = Int.MIN_VALUE

    override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
        val ints = IntArray(512)
        val floats = FloatArray(8)
        val strings = view.nativeA11yNode(view.handle, virtualViewId, ints, floats) ?: return null
        val at = IntArray(2)
        view.getLocationOnScreen(at)
        val info: AccessibilityNodeInfo
        if (virtualViewId == HOST_VIEW_ID) {
            @Suppress("DEPRECATION")
            info = AccessibilityNodeInfo.obtain(view)
            view.onInitializeAccessibilityNodeInfo(info)
        } else {
            @Suppress("DEPRECATION")
            info = AccessibilityNodeInfo.obtain(view, virtualViewId)
            val parent = ints[0]
            if (parent == HOST_VIEW_ID) info.setParent(view) else info.setParent(view, parent)
            info.packageName = view.context.packageName
            info.className = strings[0]
            info.text = strings[1].ifEmpty { null }
            info.contentDescription = strings[2].ifEmpty { null }
            if (strings[3].isNotEmpty()) info.hintText = strings[3]
            if (strings[4].isNotEmpty()) info.tooltipText = strings[4]
            val flags = ints[1]
            info.isClickable = flags and CLICKABLE != 0
            info.isFocusable = flags and FOCUSABLE != 0
            info.isFocused = flags and FOCUSED != 0
            info.isCheckable = flags and CHECKABLE != 0
            info.isChecked = flags and CHECKED != 0
            info.isEnabled = flags and ENABLED != 0
            info.isEditable = flags and EDITABLE != 0
            info.isMultiLine = flags and MULTILINE != 0
            info.isPassword = flags and PASSWORD != 0
            info.isScrollable = flags and SCROLLABLE != 0
            info.isSelected = flags and SELECTED != 0
            info.isHeading = flags and HEADING != 0
            info.isVisibleToUser = flags and VISIBLE != 0
            if (ints[2] >= 0) info.setTextSelection(ints[2], ints[3])
            // A list's rows, a tab list's tabs as one row of columns ("tab 2 of 4").
            @Suppress("DEPRECATION")
            when {
                ints[4] >= 0 -> info.collectionInfo = AccessibilityNodeInfo.CollectionInfo.obtain(ints[4], 1, false)
                ints[6] >= 0 -> info.collectionInfo = AccessibilityNodeInfo.CollectionInfo.obtain(1, ints[6], false)
            }
            @Suppress("DEPRECATION")
            when {
                ints[5] >= 0 -> info.collectionItemInfo = AccessibilityNodeInfo.CollectionItemInfo.obtain(ints[5], 1, 0, 1, false)
                ints[7] >= 0 -> info.collectionItemInfo = AccessibilityNodeInfo.CollectionItemInfo.obtain(
                    0, 1, ints[7], 1, false, flags and SELECTED != 0)
            }
            if (strings[5].isNotEmpty() && Build.VERSION.SDK_INT >= 30) info.stateDescription = strings[5]
            info.liveRegion = ints[8]
            if (strings[6].isNotEmpty()) info.paneTitle = strings[6]
            val bounds = android.graphics.Rect(floats[0].toInt(), floats[1].toInt(), floats[2].toInt(), floats[3].toInt())
            @Suppress("DEPRECATION")
            info.setBoundsInParent(bounds)
            bounds.offset(at[0], at[1])
            info.setBoundsInScreen(bounds)
            if (floats[4] != 0f) {
                @Suppress("DEPRECATION")
                info.rangeInfo = AccessibilityNodeInfo.RangeInfo.obtain(
                    AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT, floats[5], floats[6], floats[7])
            }
            info.isAccessibilityFocused = accessibilityFocus == virtualViewId
            info.addAction(if (accessibilityFocus == virtualViewId) AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
                else AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS)
        }
        // The actions, then the children.
        var k = 9
        repeat(ints[k++]) { info.addAction(AccessibilityNodeInfo.AccessibilityAction(ints[k++], null)) }
        repeat(ints[k++]) { info.addChild(view, ints[k++]) }
        return info
    }

    override fun performAction(virtualViewId: Int, action: Int, arguments: Bundle?): Boolean {
        if (virtualViewId == HOST_VIEW_ID) return view.performAccessibilityAction(action, arguments)
        when (action) {
            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS -> {
                if (accessibilityFocus == virtualViewId) return false
                accessibilityFocus = virtualViewId
                send(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED, virtualViewId, 0)
                return true
            }
            AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                if (accessibilityFocus != virtualViewId) return false
                accessibilityFocus = Int.MIN_VALUE
                send(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED, virtualViewId, 0)
                return true
            }
        }
        val text = arguments?.getCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE)?.toString() ?: ""
        val start = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, 0) ?: 0
        val end = arguments?.getInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, start) ?: start
        val progress = arguments?.getFloat(AccessibilityNodeInfo.ACTION_ARGUMENT_PROGRESS_VALUE, 0f) ?: 0f
        val done = view.nativeA11yPerform(view.handle, virtualViewId, action, text, start, end, progress)
        if (done && action == AccessibilityNodeInfo.ACTION_CLICK) send(AccessibilityEvent.TYPE_VIEW_CLICKED, virtualViewId, 0)
        return done
    }

    override fun findFocus(focus: Int): AccessibilityNodeInfo? =
        if (focus == AccessibilityNodeInfo.FOCUS_ACCESSIBILITY && accessibilityFocus != Int.MIN_VALUE)
            createAccessibilityNodeInfo(accessibilityFocus) else null

    // An event about a virtual view (from the native side's frame changes, or the focus here).
    fun send(type: Int, virtualViewId: Int, contentChangeTypes: Int) {
        // (No service listening: Android refuses events — the tree is kept a while after one leaves.)
        if (!view.context.getSystemService(android.view.accessibility.AccessibilityManager::class.java).isEnabled) return
        val parent = view.parent ?: return
        val event = if (Build.VERSION.SDK_INT >= 30) AccessibilityEvent(type) else {
            @Suppress("DEPRECATION")
            AccessibilityEvent.obtain(type)
        }
        event.packageName = view.context.packageName
        event.setSource(view, virtualViewId)
        if (type == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED || type == AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED)
            event.contentChangeTypes = contentChangeTypes
        parent.requestSendAccessibilityEvent(view, event)
    }

    // The virtual view under a finger exploring by touch (view px): hover enter / exit events.
    private var hovered = Int.MIN_VALUE
    fun hover(x: Float, y: Float, exit: Boolean): Boolean {
        val id = if (exit) Int.MIN_VALUE else view.nativeA11yHit(view.handle, x, y)
        if (id == hovered) return id != Int.MIN_VALUE
        if (hovered != Int.MIN_VALUE) send(AccessibilityEvent.TYPE_VIEW_HOVER_EXIT, hovered, 0)
        hovered = id
        if (id != Int.MIN_VALUE) send(AccessibilityEvent.TYPE_VIEW_HOVER_ENTER, id, 0)
        return id != Int.MIN_VALUE
    }
}
