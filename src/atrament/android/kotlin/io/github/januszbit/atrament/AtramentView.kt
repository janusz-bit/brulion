// Atrament's own Android platform, its Java half (docs/ATRAMENT.md "M4, step 2"): a SurfaceView
// whose native part (src/atrament/android/jni.cpp) draws Atrament's frames into its surface with
// the CPU renderer and takes its touches, keys and input method. Everything on the main thread.
package io.github.januszbit.atrament

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.app.Activity
import android.os.Build
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import android.text.InputType
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeProvider
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager

// `savedState`: what saveState() gave before Android ended the process in the background (null the
// first time): the program's view comes back as it was.
class AtramentView(context: Context, savedState: String? = null) : SurfaceView(context), SurfaceHolder.Callback {
    // InputHandler::Purpose's values; -1: no field takes text.
    private companion object {
        const val TEXT = 0
        const val URL = 1
        const val EMAIL = 2
        const val NUMBER = 3
        const val PASSWORD = 4
        const val MULTILINE = 5
    }

    val handle: Long
    private val density = resources.displayMetrics.density
    private val imm = context.getSystemService(InputMethodManager::class.java)
    private val clipboard = context.getSystemService(ClipboardManager::class.java)
    private val accessibilityManager = context.getSystemService(AccessibilityManager::class.java)
    private val accessibility = AtramentAccessibility(this)
    // The semantic tree is built only while an accessibility service listens (ui/accessibility.h):
    // TalkBack, Switch Access, UI Automator.
    private val accessibilityListener = AccessibilityManager.AccessibilityStateChangeListener { on ->
        nativeA11yEnabled(handle, on)
    }

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        holder.addCallback(this)
        val config = ViewConfiguration.get(context)
        handle = nativeCreate(context.assets, config.scaledTouchSlop / density,
            ViewConfiguration.getDoubleTapTimeout(), ViewConfiguration.getLongPressTimeout(), savedState)
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        accessibilityManager.addAccessibilityStateChangeListener(accessibilityListener)
        nativeA11yEnabled(handle, accessibilityManager.isEnabled)
    }

    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider = accessibility

    // A finger exploring by touch (TalkBack): the virtual view under it is announced.
    override fun dispatchHoverEvent(event: MotionEvent): Boolean {
        if (!accessibilityManager.isTouchExplorationEnabled) return super.dispatchHoverEvent(event)
        return accessibility.hover(event.x, event.y, event.actionMasked == MotionEvent.ACTION_HOVER_EXIT) ||
            super.dispatchHoverEvent(event)
    }

    // Back (Android 16 sends no KEYCODE_BACK to an app targeting it: predictive back): Atrament's
    // key "back" first — a popup closes, a field lets go —, else what the system does for an
    // activity (a task's root goes to the background). Its back-to-home animation is lost while
    // the callback is registered: AtramentView registers it for as long as it is shown.
    private val backCallback: Any? = if (Build.VERSION.SDK_INT >= 33) OnBackInvokedCallback { back() } else null

    private fun back() {
        val down = nativeKey(handle, true, KeyEvent.KEYCODE_BACK, 0, 0, 0, false)
        val up = nativeKey(handle, false, KeyEvent.KEYCODE_BACK, 0, 0, 0, false)
        if (down || up) return
        val activity = context as? Activity ?: return
        if (activity.isTaskRoot) activity.moveTaskToBack(false) else activity.finish()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (Build.VERSION.SDK_INT >= 33)
            findOnBackInvokedDispatcher()?.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT, backCallback as OnBackInvokedCallback)
    }

    override fun onDetachedFromWindow() {
        if (Build.VERSION.SDK_INT >= 33)
            findOnBackInvokedDispatcher()?.unregisterOnBackInvokedCallback(backCallback as OnBackInvokedCallback)
        super.onDetachedFromWindow()
    }

    fun release() {
        accessibilityManager.removeAccessibilityStateChangeListener(accessibilityListener)
        nativeDestroy(handle)
    }

    // A real memory signal (onTrimMemory from the activity), never a pause.
    fun trimMemory() = nativeTrimMemory(handle)

    // The program's state for onSaveInstanceState (null: none).
    fun saveState(): String? = nativeSaveState(handle)

    override fun surfaceCreated(holder: SurfaceHolder) {}

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val at = IntArray(2)
        getLocationOnScreen(at)
        Log.i("Atrament", "surface ${width}x$height px at ${at[0]},${at[1]}")
        nativeSurface(handle, holder.surface, width, height, density)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) = nativeSurface(handle, null, width, height, density)

    override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
        super.onWindowFocusChanged(hasWindowFocus)
        nativeFocus(handle, hasWindowFocus)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = motion(event)

    override fun onGenericMotionEvent(event: MotionEvent): Boolean = motion(event) || super.onGenericMotionEvent(event)

    private fun motion(e: MotionEvent): Boolean {
        val index = e.actionIndex
        return nativeMotion(handle, e.actionMasked, e.getToolType(index), e.buttonState, e.metaState,
            e.getX(0) / density, e.getY(0) / density,
            e.getAxisValue(MotionEvent.AXIS_HSCROLL), e.getAxisValue(MotionEvent.AXIS_VSCROLL),
            e.eventTime, e.pointerCount)
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val down = event.action == KeyEvent.ACTION_DOWN
        if (event.action == KeyEvent.ACTION_MULTIPLE) return super.dispatchKeyEvent(event)
        val handled = nativeKey(handle, down, event.keyCode, event.metaState, event.getUnicodeChar(0),
            event.getUnicodeChar(event.metaState), event.repeatCount > 0)
        return handled || super.dispatchKeyEvent(event)
    }

    override fun onCheckIsTextEditor(): Boolean = nativeField(handle) >= 0

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val purpose = nativeField(handle)
        if (purpose < 0) return null
        outAttrs.inputType = when (purpose) {
            URL -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            EMAIL -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            NUMBER -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
            PASSWORD -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            MULTILINE -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
            else -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or
                InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        }
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            if (purpose == MULTILINE) EditorInfo.IME_ACTION_NONE else EditorInfo.IME_ACTION_DONE
        val selection = IntArray(2)
        val text = nativeExtractedText(handle, 0, selection)
        outAttrs.initialSelStart = selection[0]
        outAttrs.initialSelEnd = selection[1]
        if (text != null && Build.VERSION.SDK_INT >= 30) outAttrs.setInitialSurroundingText(text)
        return AtramentInputConnection(this)
    }

    // --- called by the native part

    @Suppress("unused")
    private fun updateSelection(selStart: Int, selEnd: Int, composingStart: Int, composingEnd: Int) {
        Log.d("AtramentIme", "updateSelection $selStart,$selEnd composing $composingStart,$composingEnd")
        imm.updateSelection(this, selStart, selEnd, composingStart, composingEnd)
    }

    @Suppress("unused")
    private fun fieldChanged(purpose: Int) {
        Log.d("AtramentIme", "fieldChanged $purpose")
        imm.restartInput(this)
        if (purpose >= 0) {
            requestFocus()
            imm.showSoftInput(this, 0)
        } else {
            imm.hideSoftInputFromWindow(windowToken, 0)
        }
    }

    @Suppress("unused")
    private fun accessibilityEvent(type: Int, virtualViewId: Int, contentChangeTypes: Int) =
        accessibility.send(type, virtualViewId, contentChangeTypes)

    @Suppress("unused")
    private fun writeClipboard(text: String) = clipboard.setPrimaryClip(ClipData.newPlainText(null, text))

    @Suppress("unused")
    private fun readClipboard(): String? = clipboard.primaryClip?.takeIf { it.itemCount > 0 }
        ?.getItemAt(0)?.coerceToText(context)?.toString()

    private external fun nativeCreate(assets: android.content.res.AssetManager, touchSlopDp: Float, doubleTapMs: Int,
        longPressMs: Int, savedState: String?): Long
    private external fun nativeSaveState(handle: Long): String?
    private external fun nativeDestroy(handle: Long)
    private external fun nativeSurface(handle: Long, surface: android.view.Surface?, width: Int, height: Int, density: Float)
    private external fun nativeFocus(handle: Long, focused: Boolean)
    private external fun nativeMotion(handle: Long, action: Int, toolType: Int, buttonState: Int, metaState: Int,
        x: Float, y: Float, scrollX: Float, scrollY: Float, timeMs: Long, pointerCount: Int): Boolean
    private external fun nativeKey(handle: Long, down: Boolean, keyCode: Int, metaState: Int, baseChar: Int,
        typedChar: Int, repeat: Boolean): Boolean
    private external fun nativeTrimMemory(handle: Long)
    external fun nativeField(handle: Long): Int
    external fun nativeCommitText(handle: Long, text: String, newCursorPosition: Int, composing: Boolean): Boolean
    external fun nativeSetComposingRegion(handle: Long, start: Int, end: Int): Boolean
    external fun nativeFinishComposing(handle: Long): Boolean
    external fun nativeDeleteSurrounding(handle: Long, before: Int, after: Int, codePoints: Boolean): Boolean
    external fun nativeSetSelection(handle: Long, start: Int, end: Int): Boolean
    external fun nativeText(handle: Long, what: Int, length: Int): String?
    external fun nativeExtractedText(handle: Long, hintMaxChars: Int, selection: IntArray): String?
    external fun nativeBatch(handle: Long, begin: Boolean)
    private external fun nativeA11yEnabled(handle: Long, on: Boolean)
    external fun nativeA11yNode(handle: Long, virtualId: Int, ints: IntArray, floats: FloatArray): Array<String>?
    external fun nativeA11yHit(handle: Long, xPx: Float, yPx: Float): Int
    external fun nativeA11yPerform(handle: Long, virtualId: Int, action: Int, text: String, selectionStart: Int,
        selectionEnd: Int, progress: Float): Boolean
}
