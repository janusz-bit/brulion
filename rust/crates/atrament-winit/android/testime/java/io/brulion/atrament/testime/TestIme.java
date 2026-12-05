// The check's input method (android/check-emulator.sh): each broadcast
//   am broadcast -p io.brulion.atrament.testime -a io.brulion.atrament.testime.OP \
//       --es op <op> [--es text64 <base64 of UTF-8>] [--ei a <n>] [--ei b <n>]
// is one call of the focused field's InputConnection, as a soft keyboard makes it:
//   compose TEXT        setComposingText(TEXT, 1)
//   commit TEXT         commitText(TEXT, 1)
//   region A B          setComposingRegion(A, B)
//   finish              finishComposingText()
//   delete A B          deleteSurroundingText(A, B)
//   select A B          setSelection(A, B)
//   correct A TEXT      in one batch: deleteSurroundingText(A, 0), commitText(TEXT, 1) (Gboard's
//                       autocorrection)
//   key A B             sendKeyEvent: key code A down and up, meta state B
//   menu A              performContextMenuAction(A)
//   clip TEXT           the system clipboard set to TEXT
//   report              a log line: the text around the caret, the selection, the clipboard
// Everything is logged under the tag AtramentTestIme (logcat), base64 where it is text.
package io.brulion.atrament.testime;

import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.inputmethodservice.InputMethodService;
import android.os.SystemClock;
import android.util.Base64;
import android.util.Log;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.widget.TextView;
import java.nio.charset.StandardCharsets;

public class TestIme extends InputMethodService {
    private static final String TAG = "AtramentTestIme";
    private BroadcastReceiver receiver;
    private int selStart = -1, selEnd = -1, candStart = -1, candEnd = -1;

    @Override
    public void onCreate() {
        super.onCreate();
        receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context context, Intent intent) {
                handle(intent);
            }
        };
        registerReceiver(receiver, new IntentFilter("io.brulion.atrament.testime.OP"),
                Context.RECEIVER_EXPORTED);
    }

    @Override
    public void onDestroy() {
        unregisterReceiver(receiver);
        super.onDestroy();
    }

    @Override
    public View onCreateInputView() {
        TextView v = new TextView(this);
        v.setText("Atrament test IME");
        v.setPadding(24, 48, 24, 48);
        return v;
    }

    @Override
    public void onStartInput(EditorInfo info, boolean restarting) {
        super.onStartInput(info, restarting);
        Log.i(TAG, "start inputType=" + info.inputType + " imeOptions=" + info.imeOptions
                + " sel=" + info.initialSelStart + "," + info.initialSelEnd + " restarting="
                + restarting);
    }

    @Override
    public void onUpdateSelection(int oldSelStart, int oldSelEnd, int newSelStart, int newSelEnd,
            int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd, candidatesStart,
                candidatesEnd);
        selStart = newSelStart;
        selEnd = newSelEnd;
        candStart = candidatesStart;
        candEnd = candidatesEnd;
        Log.i(TAG, "selection " + newSelStart + "," + newSelEnd + " composing " + candidatesStart
                + "," + candidatesEnd);
    }

    private static String b64(CharSequence s) {
        if (s == null)
            return "-";
        return Base64.encodeToString(s.toString().getBytes(StandardCharsets.UTF_8),
                Base64.NO_WRAP);
    }

    private void handle(Intent intent) {
        String op = intent.getStringExtra("op");
        String text64 = intent.getStringExtra("text64");
        String text = text64 == null ? intent.getStringExtra("text")
                : new String(Base64.decode(text64, Base64.DEFAULT), StandardCharsets.UTF_8);
        int a = intent.getIntExtra("a", 0), b = intent.getIntExtra("b", 0);
        InputConnection ic = getCurrentInputConnection();
        boolean ok = ic != null;
        if (ic != null && op != null) {
            switch (op) {
                case "compose": ok = ic.setComposingText(text, 1); break;
                case "commit": ok = ic.commitText(text, 1); break;
                case "region": ok = ic.setComposingRegion(a, b); break;
                case "finish": ok = ic.finishComposingText(); break;
                case "delete": ok = ic.deleteSurroundingText(a, b); break;
                case "select": ok = ic.setSelection(a, b); break;
                case "correct":
                    ic.beginBatchEdit();
                    ok = ic.deleteSurroundingText(a, 0) && ic.commitText(text, 1);
                    ic.endBatchEdit();
                    break;
                case "key": {
                    long now = SystemClock.uptimeMillis();
                    ok = ic.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_DOWN, a, 0, b))
                            && ic.sendKeyEvent(new KeyEvent(now, now, KeyEvent.ACTION_UP, a, 0, b));
                    break;
                }
                case "menu": ok = ic.performContextMenuAction(a); break;
                case "clip": {
                    ClipboardManager cm = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
                    cm.setPrimaryClip(ClipData.newPlainText("text", text));
                    break;
                }
                case "report": {
                    ClipboardManager cm = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
                    ClipData clip = cm.getPrimaryClip();
                    CharSequence clipText = clip == null || clip.getItemCount() == 0 ? null
                            : clip.getItemAt(0).coerceToText(this);
                    Log.i(TAG, "report before=" + b64(ic.getTextBeforeCursor(200, 0))
                            + " after=" + b64(ic.getTextAfterCursor(200, 0))
                            + " selected=" + b64(ic.getSelectedText(0))
                            + " sel=" + selStart + "," + selEnd
                            + " composing=" + candStart + "," + candEnd
                            + " clip=" + b64(clipText));
                    break;
                }
                default: ok = false;
            }
        }
        Log.i(TAG, "op " + op + " " + (ok ? "ok" : "FAILED"));
    }
}
