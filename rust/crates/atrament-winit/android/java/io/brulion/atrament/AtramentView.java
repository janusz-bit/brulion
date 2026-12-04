// The view the input method connects to (AtramentActivity's): an Editable holding the focused
// field's text around its selection, edited by the input method through AtramentInputConnection
// and kept as the app's thread sends the field (setState). UI thread only.
package io.brulion.atrament;

import android.content.Context;
import android.os.Build;
import android.text.Editable;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

final class AtramentView extends View {
    final Editable editable = new SpannableStringBuilder();
    private final InputMethodManager imm;
    private int inputType;
    private int imeOptions;
    /** The input method's edits so far (nativeEdited's serial). */
    int serial;
    /** The version of the field's text the editable holds (the last restart's). */
    int version;
    /** The input method's connection (the last made). */
    private AtramentInputConnection connection;

    AtramentView(Context context) {
        super(context);
        imm = (InputMethodManager) context.getSystemService(Context.INPUT_METHOD_SERVICE);
        setFocusable(true);
        setFocusableInTouchMode(true);
        // (The view's own node is the tree's root: AccessKit's delegate gives its virtual nodes.)
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return inputType != 0;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        if (inputType == 0)
            return null;
        out.inputType = inputType;
        out.imeOptions = imeOptions;
        out.initialSelStart = Selection.getSelectionStart(editable);
        out.initialSelEnd = Selection.getSelectionEnd(editable);
        out.initialCapsMode = BaseInputConnection.getComposingSpanStart(editable) >= 0 ? 0
                : android.text.TextUtils.getCapsMode(editable, Math.max(0, out.initialSelStart),
                        inputType);
        if (Build.VERSION.SDK_INT >= 30)
            out.setInitialSurroundingText(editable);
        connection = new AtramentInputConnection(this);
        return connection;
    }

    void setEditor(int type, int options) {
        boolean was = inputType != 0;
        inputType = type;
        imeOptions = options;
        if (type != 0) {
            requestFocus();
            imm.restartInput(this);
            imm.showSoftInput(this, 0);
        } else if (was) {
            BaseInputConnection.removeComposingSpans(editable);
            imm.restartInput(this);
            imm.hideSoftInputFromWindow(getWindowToken(), 0);
        }
    }

    void setState(String text, int selStart, int selEnd, int composeStart, int composeEnd,
            boolean restart, int seen, int textVersion) {
        // The input method edited the editable since the native side took the field: that edit
        // is on its way, and the native side answers it.
        if (seen != serial)
            return;
        if (restart || !text.contentEquals(editable)) {
            BaseInputConnection.removeComposingSpans(editable);
            editable.replace(0, editable.length(), text);
            restart = true;
        }
        if (restart)
            version = textVersion;
        int n = editable.length();
        Selection.setSelection(editable, clamp(selStart, n), clamp(selEnd, n));
        if (connection != null && composeStart >= 0 && composeStart < composeEnd
                && composeEnd <= n)
            connection.markComposingRegion(composeStart, composeEnd);
        else
            BaseInputConnection.removeComposingSpans(editable);
        if (inputType == 0)
            return;
        if (restart)
            imm.restartInput(this);
        else
            reportSelection();
    }

    /** InputMethodManager told where the selection and the composing region are. */
    void reportSelection() {
        imm.updateSelection(this, Selection.getSelectionStart(editable),
                Selection.getSelectionEnd(editable),
                BaseInputConnection.getComposingSpanStart(editable),
                BaseInputConnection.getComposingSpanEnd(editable));
    }

    private static int clamp(int x, int n) {
        return Math.max(0, Math.min(x, n));
    }
}
