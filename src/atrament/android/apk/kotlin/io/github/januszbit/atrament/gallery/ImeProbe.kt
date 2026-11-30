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
import android.app.AlertDialog
import android.text.Editable
import android.text.TextWatcher
import android.util.Log
import android.view.inputmethod.BaseInputConnection
import android.widget.EditText
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.ExtractedTextRequest
import io.github.januszbit.atrament.AtramentView

class ImeProbe(private val view: AtramentView) : BroadcastReceiver() {
    companion object {
        const val ACTION = "io.github.januszbit.atrament.gallery.IME"
    }

    override fun onReceive(context: Context, intent: Intent) {
        // `--es steps edittext`: Android's own EditText in a dialog, its text and composing region
        // logged as they change — what the same keyboard does in a native field, to compare.
        // `--es steps decode`: a PNG made here (300 × 200, its corner's 30 × 30 red) decoded by the
        // platform's decoder to at most 100 px, on a worker thread.
        // `--es steps media`: a second of a 440 Hz tone (a WAV written here) through the platform's
        // player and its probe.
        if (intent.getStringExtra("steps") == "media") {
            val file = java.io.File(context.cacheDir, "ton.wav")
            val rate = 16000
            val samples = ShortArray(rate) { (Math.sin(2 * Math.PI * 440 * it / rate) * 8000).toInt().toShort() }
            val data = java.nio.ByteBuffer.allocate(44 + samples.size * 2).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            data.put("RIFF".toByteArray()).putInt(36 + samples.size * 2).put("WAVEfmt ".toByteArray())
                .putInt(16).putShort(1).putShort(1).putInt(rate).putInt(rate * 2).putShort(2).putShort(16)
                .put("data".toByteArray()).putInt(samples.size * 2)
            samples.forEach { data.putShort(it) }
            file.writeBytes(data.array())
            view.nativeMediaProbe(view.handle, file.absolutePath)
            return
        }
        // `--es steps pick:<kind>`: Platform::pickFiles as the core asks it.
        intent.getStringExtra("steps")?.takeIf { it.startsWith("pick:") }?.let {
            Log.i("AtramentIme", "pick shown=" + view.nativePickProbe(view.handle, it.removePrefix("pick:").toInt()))
            return
        }
        if (intent.getStringExtra("steps") == "decode") {
            val bitmap = android.graphics.Bitmap.createBitmap(300, 200, android.graphics.Bitmap.Config.ARGB_8888)
            bitmap.eraseColor(android.graphics.Color.BLUE)
            for (y in 0 until 30) for (x in 0 until 30) bitmap.setPixel(x, y, android.graphics.Color.RED)
            val png = java.io.ByteArrayOutputStream()
            bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, png)
            Log.i("AtramentIme", "decoded=" + view.nativeDecodeProbe(view.handle, png.toByteArray(), 100))
            return
        }
        if (intent.getStringExtra("steps") == "loop") {
            Log.i("AtramentIme", "loop " + view.nativeLoopProbe(view.handle))
            return
        }
        if (intent.getStringExtra("steps") == "edittext") {
            showEditText(context)
            return
        }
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

    private fun showEditText(context: Context) {
        val field = EditText(context)
        field.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable) {
                Log.i("AtramentIme", "edittext=[$s] composing=${BaseInputConnection.getComposingSpanStart(s)}," +
                    "${BaseInputConnection.getComposingSpanEnd(s)}")
            }
        })
        AlertDialog.Builder(context).setView(field).show()
        field.requestFocus()
    }
}
