// Atrament's own Android platform, its Java half (docs/ATRAMENT.md "M4, step 2"): a SurfaceView
// whose native part (src/atrament/android/jni.cpp) draws Atrament's frames into its surface with
// the CPU renderer and takes its touches, keys and input method. Everything on the main thread.
package io.github.januszbit.atrament

import android.content.ClipData
import android.content.ClipboardManager
import android.animation.ValueAnimator
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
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
        const val PICK_BASE = 0x4a00 // (the request codes of this view's pickers)
        const val TEXT = 0
        const val URL = 1
        const val EMAIL = 2
        const val NUMBER = 3
        const val PASSWORD = 4
        const val MULTILINE = 5
        const val SEARCH = 6
    }

    val handle: Long
    private val density = resources.displayMetrics.density
    private val imm = context.getSystemService(InputMethodManager::class.java)
    private val clipboard = context.getSystemService(ClipboardManager::class.java)
    private val accessibilityManager = context.getSystemService(AccessibilityManager::class.java)
    private val accessibility = AtramentAccessibility(this)
    // The semantic tree is built only while an accessibility service listens (ui/accessibility.h):
    // TalkBack, Switch Access, UI Automator. Turned off only after half a minute without one: a
    // service that connects for a moment and again (UI Automator's every dump, TalkBack restarted)
    // finds the tree there instead of an empty one before the next frame.
    private val accessibilityOff = Runnable { if (!accessibilityManager.isEnabled) nativeA11yEnabled(handle, false) }
    private val accessibilityListener = AccessibilityManager.AccessibilityStateChangeListener { on ->
        removeCallbacks(accessibilityOff)
        if (on) nativeA11yEnabled(handle, true) else postDelayed(accessibilityOff, 30_000)
    }

    init {
        isFocusable = true
        isFocusableInTouchMode = true
        holder.addCallback(this)
        val config = ViewConfiguration.get(context)
        handle = nativeCreate(context.assets, config.scaledTouchSlop / density,
            ViewConfiguration.getDoubleTapTimeout(), ViewConfiguration.getLongPressTimeout(),
            config.scaledMinimumFlingVelocity / density, config.scaledMaximumFlingVelocity / density, savedState)
        sendAppearance()
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        accessibilityManager.addAccessibilityStateChangeListener(accessibilityListener)
        nativeA11yEnabled(handle, accessibilityManager.isEnabled)
    }

    // The system's look and motion: night mode, animations off (Remove animations), the font's
    // size; again whenever the configuration changes (the activity keeps itself across them).
    private fun sendAppearance() {
        val c = resources.configuration
        nativeAppearance(handle, c.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES,
            !ValueAnimator.areAnimatorsEnabled(), false, c.fontScale)
    }

    // Animations turned off or on (Remove animations) change no configuration: their scale's own
    // listener (Android 13+; before, the next configuration change tells it).
    private val durationScale: Any? = if (Build.VERSION.SDK_INT >= 33)
        ValueAnimator.DurationScaleChangeListener { sendAppearance() } else null

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (Build.VERSION.SDK_INT >= 33)
            ValueAnimator.registerDurationScaleChangeListener(durationScale as ValueAnimator.DurationScaleChangeListener)
        sendAppearance()
        registerBack()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        sendAppearance()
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

    private fun registerBack() {
        if (Build.VERSION.SDK_INT >= 33)
            findOnBackInvokedDispatcher()?.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT, backCallback as OnBackInvokedCallback)
    }

    override fun onDetachedFromWindow() {
        if (Build.VERSION.SDK_INT >= 33)
            ValueAnimator.unregisterDurationScaleChangeListener(durationScale as ValueAnimator.DurationScaleChangeListener)
        if (Build.VERSION.SDK_INT >= 33)
            findOnBackInvokedDispatcher()?.unregisterOnBackInvokedCallback(backCallback as OnBackInvokedCallback)
        super.onDetachedFromWindow()
    }

    fun release() {
        removeCallbacks(accessibilityOff)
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
            e.eventTime, e.pointerCount,
            if (e.pointerCount > 1) e.getX(1) / density else 0f, if (e.pointerCount > 1) e.getY(1) / density else 0f)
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
            // (No suggestions: the keyboard gives each letter as typed, a filter follows it.)
            SEARCH -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            else -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or
                InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        }
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            when (purpose) {
                MULTILINE -> EditorInfo.IME_ACTION_NONE
                SEARCH -> EditorInfo.IME_ACTION_SEARCH
                else -> EditorInfo.IME_ACTION_DONE
            }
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

    // The system's share sheet for text (files need a content provider of the app's: not yet).
    @Suppress("unused")
    private fun share(title: String, text: String, files: Array<String>, mimeType: String): Boolean {
        if (files.isNotEmpty() || text.isEmpty()) return false
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
        if (title.isNotEmpty()) send.putExtra(Intent.EXTRA_TITLE, title)
        val chooser = Intent.createChooser(send, title.ifEmpty { null })
        if (context !is Activity) chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(chooser)
        return true
    }

    // The app for a URL (Platform::openUrl): the browser, the mail client. A file: URL never leaves
    // the app (Android throws FileUriExposedException; files go through a content provider).
    @Suppress("unused")
    private fun openUrl(url: String): Boolean {
        val uri = android.net.Uri.parse(url)
        if (uri.scheme.isNullOrEmpty() || uri.scheme.equals("file", ignoreCase = true)) return false
        val view = Intent(Intent.ACTION_VIEW, uri)
        if (context !is Activity) view.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return try {
            context.startActivity(view)
            true
        } catch (_: android.content.ActivityNotFoundException) {
            false
        }
    }

    // The Storage Access Framework's picker (Platform::pickFiles): `kind` as FilePickRequest's —
    // 0 a file, 1 files, 2 a folder, 3 a file to save. The activity hands its result to
    // onActivityResult below; what was chosen stays readable (and writable) across restarts.
    @Suppress("unused")
    private fun pickFiles(request: Int, kind: Int, title: String, mimeTypes: Array<String>, suggestedName: String): Boolean {
        val activity = context as? Activity ?: return false
        val intent = when (kind) {
            2 -> Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
            3 -> Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType(mimeTypes.firstOrNull() ?: "*/*").putExtra(Intent.EXTRA_TITLE, suggestedName)
            else -> Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType(if (mimeTypes.size == 1) mimeTypes[0] else "*/*")
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, kind == 1)
                .apply { if (mimeTypes.size > 1) putExtra(Intent.EXTRA_MIME_TYPES, mimeTypes) }
        }
        return try {
            activity.startActivityForResult(intent, PICK_BASE + request)
            true
        } catch (_: android.content.ActivityNotFoundException) {
            false
        }
    }

    // The activity's onActivityResult: true when it was a picker of this view's.
    fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        if (requestCode < PICK_BASE) return false
        val uris = mutableListOf<android.net.Uri>()
        if (resultCode == Activity.RESULT_OK && data != null) {
            val clip = data.clipData
            if (clip != null) for (k in 0 until clip.itemCount) uris.add(clip.getItemAt(k).uri)
            else data.data?.let { uris.add(it) }
        }
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        for (uri in uris) try {
            context.contentResolver.takePersistableUriPermission(uri, flags)
        } catch (_: SecurityException) { // (a provider that grants no lasting access: this time only)
        }
        nativePickAnswered(handle, requestCode - PICK_BASE, uris.map { it.toString() }.toTypedArray())
        return true
    }

    @Suppress("unused")
    private fun writeClipboard(text: String) = clipboard.setPrimaryClip(ClipData.newPlainText(null, text))

    @Suppress("unused")
    private fun readClipboard(): String? = clipboard.primaryClip?.takeIf { it.itemCount > 0 }
        ?.getItemAt(0)?.coerceToText(context)?.toString()

    private external fun nativeCreate(assets: android.content.res.AssetManager, touchSlopDp: Float, doubleTapMs: Int,
        longPressMs: Int, minFlingDp: Float, maxFlingDp: Float, savedState: String?): Long
    private external fun nativeAppearance(handle: Long, dark: Boolean, reducedMotion: Boolean, highContrast: Boolean,
        textScale: Float)
    private external fun nativeSaveState(handle: Long): String?
    private external fun nativeDestroy(handle: Long)
    private external fun nativeSurface(handle: Long, surface: android.view.Surface?, width: Int, height: Int, density: Float)
    private external fun nativeFocus(handle: Long, focused: Boolean)
    private external fun nativeMotion(handle: Long, action: Int, toolType: Int, buttonState: Int, metaState: Int,
        x: Float, y: Float, scrollX: Float, scrollY: Float, timeMs: Long, pointerCount: Int, secondX: Float,
        secondY: Float): Boolean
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
    // (The emulator test's: AndroidPlatform::decodeImage on a worker thread.)
    private external fun nativePickAnswered(handle: Long, request: Int, uris: Array<String>)
    external fun nativePickProbe(handle: Long, kind: Int): Boolean
    external fun nativeMediaProbe(handle: Long, path: String)
    external fun nativeDecodeProbe(handle: Long, bytes: ByteArray, maxSide: Int): String
    external fun nativeLoopProbe(handle: Long): String
    private external fun nativeA11yEnabled(handle: Long, on: Boolean)
    external fun nativeA11yNode(handle: Long, virtualId: Int, ints: IntArray, floats: FloatArray): Array<String>?
    external fun nativeA11yHit(handle: Long, xPx: Float, yPx: Float): Int
    external fun nativeA11yPerform(handle: Long, virtualId: Int, action: Int, text: String, selectionStart: Int,
        selectionEnd: Int, progress: Float): Boolean
}
