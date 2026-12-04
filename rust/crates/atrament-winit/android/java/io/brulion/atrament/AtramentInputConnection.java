// The input method's connection (AtramentView's): BaseInputConnection in full-editor mode over
// the view's Editable — it reads and edits that, as a TextView's connection does — and each edit
// (each outermost batch's end) goes to the app's thread as the editable's state
// (nativeEdited), the input method told the new selection at once (as TextView does). Context
// menu actions (cut, copy, paste, select all) and Ctrl with a letter become the app's shortcuts
// (nativeKey), a key with a character a commit. UI thread only.
package io.brulion.atrament;

import android.text.Editable;
import android.text.Selection;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.inputmethod.BaseInputConnection;

final class AtramentInputConnection extends BaseInputConnection {
    private final AtramentView view;
    private int batch;
    private String lastText;
    private int lastSelStart = -2, lastSelEnd = -2, lastComposeStart = -2, lastComposeEnd = -2;

    AtramentInputConnection(AtramentView view) {
        super(view, true);
        this.view = view;
    }

    @Override
    public Editable getEditable() {
        return view.editable;
    }

    @Override
    public boolean beginBatchEdit() {
        batch++;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        if (batch > 0 && --batch == 0)
            report();
        return batch > 0;
    }

    @Override
    public void closeConnection() {
        batch = 0;
        report();
        super.closeConnection();
    }

    @Override
    public boolean commitText(CharSequence text, int newCursorPosition) {
        boolean r = super.commitText(text, newCursorPosition);
        report();
        return r;
    }

    @Override
    public boolean setComposingText(CharSequence text, int newCursorPosition) {
        boolean r = super.setComposingText(text, newCursorPosition);
        report();
        return r;
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        boolean r = super.setComposingRegion(start, end);
        report();
        return r;
    }

    /** The app's composing region (its marked text) on the editable, not reported back. */
    void markComposingRegion(int start, int end) {
        super.setComposingRegion(start, end);
    }

    @Override
    public boolean finishComposingText() {
        boolean r = super.finishComposingText();
        report();
        return r;
    }

    @Override
    public boolean deleteSurroundingText(int beforeLength, int afterLength) {
        boolean r = super.deleteSurroundingText(beforeLength, afterLength);
        report();
        return r;
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) {
        boolean r = super.deleteSurroundingTextInCodePoints(beforeLength, afterLength);
        report();
        return r;
    }

    @Override
    public boolean setSelection(int start, int end) {
        boolean r = super.setSelection(start, end);
        report();
        return r;
    }

    @Override
    public boolean performContextMenuAction(int id) {
        String key;
        if (id == android.R.id.selectAll)
            key = "ctrl-a";
        else if (id == android.R.id.cut)
            key = "ctrl-x";
        else if (id == android.R.id.copy)
            key = "ctrl-c";
        else if (id == android.R.id.paste)
            key = "ctrl-v";
        else
            return false;
        AtramentActivity.nativeKey(key);
        return true;
    }

    /** A key the input method sends. The native side gets keys with no character for the input
     *  method's virtual device (winit maps a key's character through its device's
     *  KeyCharacterMap, and has no modifiers on Android): a character goes in as a commit, Ctrl
     *  with a letter as the app's shortcut, any other key (Enter, Backspace, the arrows) the
     *  native way. */
    @Override
    public boolean sendKeyEvent(KeyEvent event) {
        boolean ctrl = (event.getMetaState() & KeyEvent.META_CTRL_ON) != 0;
        if (ctrl && event.getKeyCode() >= KeyEvent.KEYCODE_A
                && event.getKeyCode() <= KeyEvent.KEYCODE_Z) {
            if (event.getAction() == KeyEvent.ACTION_DOWN) {
                char letter = (char) ('a' + event.getKeyCode() - KeyEvent.KEYCODE_A);
                boolean shift = (event.getMetaState() & KeyEvent.META_SHIFT_ON) != 0;
                AtramentActivity.nativeKey((shift ? "ctrl-shift-" : "ctrl-") + letter);
            }
            return true;
        }
        int unicode = event.getUnicodeChar(event.getMetaState());
        boolean printable = unicode != 0 && (unicode & KeyCharacterMap.COMBINING_ACCENT) == 0
                && !Character.isISOControl(unicode)
                && (event.getMetaState() & (KeyEvent.META_ALT_ON | KeyEvent.META_META_ON)) == 0;
        if (printable) {
            if (event.getAction() == KeyEvent.ACTION_DOWN)
                commitText(new String(Character.toChars(unicode)), 1);
            return true;
        }
        return super.sendKeyEvent(event);
    }

    /** The editable's state to the app (when it changed and no batch is open). */
    private void report() {
        if (batch > 0)
            return;
        Editable e = view.editable;
        String text = e.toString();
        int ss = Selection.getSelectionStart(e), se = Selection.getSelectionEnd(e);
        int cs = getComposingSpanStart(e), ce = getComposingSpanEnd(e);
        if (text.equals(lastText) && ss == lastSelStart && se == lastSelEnd
                && cs == lastComposeStart && ce == lastComposeEnd)
            return;
        lastText = text;
        lastSelStart = ss;
        lastSelEnd = se;
        lastComposeStart = cs;
        lastComposeEnd = ce;
        view.serial++;
        AtramentActivity.nativeEdited(text, ss, se, cs, ce, view.serial, view.version);
        view.reportSelection();
    }
}
