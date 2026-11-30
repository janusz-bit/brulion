// A probe for the emulator test (scripts/atrament-android-emulator-test.sh), debug builds only:
// a broadcast makes the calls an input method makes on the focused field's InputConnection — the
// same path Gboard's take: AtramentInputConnection, JNI, ImeConnection, the field — in one batch
// edit, as Gboard makes them (the emulator's own keyboard, told of a composition it did not start,
// would finish it between two broadcasts); then the field's state is logged (tag AtramentIme):
//   adb shell am broadcast -a io.github.januszbit.atrament.gallery.IME --es steps "composing:zaż;commit:zaż :1"
// Steps, `;` between them: composing:<text>[:n], commit:<text>[:n], region:<a>:<b>, finish,
// delete:<a>:<b>, select:<a>:<b> (none: only the state).
package io.github.januszbit.atrament.gallery

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedTextRequest
import io.github.januszbit.atrament.AtramentView

class ImeProbe(private val view: AtramentView) : BroadcastReceiver() {
    companion object {
        const val ACTION = "io.github.januszbit.atrament.gallery.IME"
    }

    override fun onReceive(context: Context, intent: Intent) {
        val ic = view.onCreateInputConnection(EditorInfo())
        if (ic == null) {
            Log.i("AtramentIme", "field=none")
            return
        }
        val steps = intent.getStringExtra("steps").orEmpty().split(';').filter { it.isNotEmpty() }
        ic.beginBatchEdit()
        for (step in steps) {
            val p = step.split(':')
            val n = { i: Int, default: Int -> p.getOrNull(i)?.toIntOrNull() ?: default }
            when (p[0]) {
                "composing" -> ic.setComposingText(p.getOrElse(1) { "" }, n(2, 1))
                "commit" -> ic.commitText(p.getOrElse(1) { "" }, n(2, 1))
                "region" -> ic.setComposingRegion(n(1, 0), n(2, 0))
                "finish" -> ic.finishComposingText()
                "delete" -> ic.deleteSurroundingText(n(1, 0), n(2, 0))
                "select" -> ic.setSelection(n(1, 0), n(2, 0))
            }
        }
        ic.endBatchEdit()
        val extracted = ic.getExtractedText(ExtractedTextRequest(), 0)
        Log.i("AtramentIme", "field=${view.nativeField(view.handle)} text=[${extracted?.text?.toString()?.replace('\n', '⏎')}] " +
            "sel=${extracted?.selectionStart},${extracted?.selectionEnd} " +
            "before=[${ic.getTextBeforeCursor(3, 0)}] after=[${ic.getTextAfterCursor(3, 0)}]")
    }
}
