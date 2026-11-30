// The input method's connection to the focused Atrament field (docs/ATRAMENT.md "M4, step 2"):
// every call forwarded to the native ImeConnection (src/atrament/android/imeconnection.h), which
// works on the field's real text — offsets in UTF-16 units, the composing region, batch edits.
package io.github.januszbit.atrament

import android.os.Bundle
import android.os.Handler
import android.view.KeyEvent
import android.view.inputmethod.CompletionInfo
import android.view.inputmethod.CorrectionInfo
import android.view.inputmethod.ExtractedText
import android.view.inputmethod.ExtractedTextRequest
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputContentInfo
import android.view.inputmethod.SurroundingText
import android.text.TextUtils
import android.util.Log

internal class AtramentInputConnection(private val view: AtramentView) : InputConnection {
    private val handle get() = view.handle
    // The input method's calls in the log: `adb shell setprop log.tag.AtramentIme VERBOSE`.
    private val trace = Log.isLoggable("AtramentIme", Log.VERBOSE)
    private fun <T> traced(call: String, result: T): T {
        if (trace) Log.v("AtramentIme", "$call -> $result")
        return result
    }

    override fun getTextBeforeCursor(n: Int, flags: Int): CharSequence? =
        traced("getTextBeforeCursor($n)", view.nativeText(handle, 0, n))
    override fun getTextAfterCursor(n: Int, flags: Int): CharSequence? =
        traced("getTextAfterCursor($n)", view.nativeText(handle, 1, n))
    override fun getSelectedText(flags: Int): CharSequence? =
        traced("getSelectedText", view.nativeText(handle, 2, 0)?.takeIf { it.isNotEmpty() })

    override fun getCursorCapsMode(reqModes: Int): Int {
        val before = view.nativeText(handle, 0, 64) ?: return 0
        return TextUtils.getCapsMode(before, before.length, reqModes)
    }

    override fun getExtractedText(request: ExtractedTextRequest?, flags: Int): ExtractedText? {
        val selection = IntArray(2)
        traced("getExtractedText(flags $flags, token ${request?.token}, max ${request?.hintMaxChars})", 0)
        val text = view.nativeExtractedText(handle, request?.hintMaxChars ?: 0, selection) ?: return null
        return ExtractedText().apply {
            this.text = text
            startOffset = 0
            selectionStart = selection[0]
            selectionEnd = selection[1]
            partialStartOffset = -1
            partialEndOffset = -1
        }
    }

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int) = traced(
        "deleteSurroundingText($beforeLength, $afterLength)", view.nativeDeleteSurrounding(handle, beforeLength, afterLength, false))
    override fun deleteSurroundingTextInCodePoints(beforeLength: Int, afterLength: Int) =
        view.nativeDeleteSurrounding(handle, beforeLength, afterLength, true)
    override fun setComposingText(text: CharSequence, newCursorPosition: Int) = traced(
        "setComposingText($text, $newCursorPosition)", view.nativeCommitText(handle, text.toString(), newCursorPosition, true))
    override fun setComposingRegion(start: Int, end: Int) =
        traced("setComposingRegion($start, $end)", view.nativeSetComposingRegion(handle, start, end))
    override fun finishComposingText() = traced("finishComposingText", view.nativeFinishComposing(handle))
    override fun commitText(text: CharSequence, newCursorPosition: Int) = traced(
        "commitText($text, $newCursorPosition)", view.nativeCommitText(handle, text.toString(), newCursorPosition, false))
    override fun commitCompletion(text: CompletionInfo?): Boolean =
        text?.text?.let { commitText(it, 1) } ?: false
    override fun commitCorrection(correctionInfo: CorrectionInfo?) = traced("commitCorrection($correctionInfo)", true)
    override fun setSelection(start: Int, end: Int) = view.nativeSetSelection(handle, start, end)

    override fun performEditorAction(editorAction: Int): Boolean {
        sendKey(KeyEvent.KEYCODE_ENTER)
        return true
    }

    override fun performContextMenuAction(id: Int): Boolean = when (id) {
        android.R.id.selectAll -> view.nativeSetSelection(handle, -1, -1)
        android.R.id.cut -> sendCtrl(KeyEvent.KEYCODE_X)
        android.R.id.copy -> sendCtrl(KeyEvent.KEYCODE_C)
        android.R.id.paste, android.R.id.pasteAsPlainText -> sendCtrl(KeyEvent.KEYCODE_V)
        else -> false
    }

    override fun beginBatchEdit(): Boolean {
        view.nativeBatch(handle, true)
        return traced("beginBatchEdit", true)
    }

    override fun endBatchEdit(): Boolean {
        view.nativeBatch(handle, false)
        return traced("endBatchEdit", true)
    }

    override fun sendKeyEvent(event: KeyEvent): Boolean = traced("sendKeyEvent($event)", view.dispatchKeyEvent(event))
    override fun clearMetaKeyStates(states: Int) = true
    override fun reportFullscreenMode(enabled: Boolean) = true
    override fun performPrivateCommand(action: String?, data: Bundle?) = traced("performPrivateCommand($action)", false)
    override fun requestCursorUpdates(cursorUpdateMode: Int) = traced("requestCursorUpdates($cursorUpdateMode)", false)
    override fun getHandler(): Handler? = null
    override fun closeConnection() {
        view.nativeFinishComposing(handle)
    }
    override fun commitContent(inputContentInfo: InputContentInfo, flags: Int, opts: Bundle?) = false

    private fun sendKey(code: Int, meta: Int = 0) {
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, code, 0, meta))
        view.dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_UP, code, 0, meta))
    }

    private fun sendCtrl(code: Int): Boolean {
        sendKey(code, KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON)
        return true
    }
}
