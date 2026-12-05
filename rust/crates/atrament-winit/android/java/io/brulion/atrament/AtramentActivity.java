// Atrament's Android activity (docs/RUST.md "Phase 8's wave 4"): Android's NativeActivity —
// android-activity's NativeActivity backend runs the app (android_main) on its own thread and
// takes the window's surface and input queue — with what NativeActivity lacks: a view that takes
// text from the input method (AtramentView: its own InputConnection over an Editable) and hosts
// AccessKit's accessibility delegate, and the system's services the app's thread calls through
// JNI — the clipboard, a URL in its app, the share sheet, the file picker. No AndroidX: plain
// android.* classes, dexed by build-apk.sh (javac + d8), no Gradle.
//
// Methods the native side calls run on its thread unless they say otherwise; whatever touches a
// view goes to the UI thread (runOnUiThread). Native methods are registered by the library
// (RegisterNatives from atrament-winit's android.rs) before any of them is called.
package io.brulion.atrament;

import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;

public class AtramentActivity extends NativeActivity {
    private AtramentView view;
    private ClipboardManager clipboard;
    private long nextPick = 1;
    private final java.util.HashMap<Integer, Long> picks = new java.util.HashMap<>();

    /** An edit of the editable by the input method: its text, selection and composing region
     *  (UTF-16 offsets; -1, -1: none), the edit's number, and the version of the field's text
     *  (setTextState's) the edit was made on. */
    static native void nativeEdited(String text, int selStart, int selEnd, int composeStart,
            int composeEnd, int serial, int version);

    /** A shortcut for the app (Atrament's keystroke syntax: "ctrl-c"). */
    static native void nativeKey(String keystroke);

    /** The file picker's answer: the request's id and the chosen URIs (empty: cancelled). */
    static native void nativePicked(long id, String[] uris);

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        // Over NativeActivity's own content view (which keeps measuring the content rect): it
        // draws nothing (the native side owns the surface) and receives no input events (the
        // native side owns the input queue), but the input method connects to it and the
        // accessibility services read its virtual tree.
        view = new AtramentView(this);
        addContentView(view, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        clipboard = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
    }

    /** The view AccessKit's delegate goes on. */
    public View atramentView() {
        return view;
    }

    /** A field takes text (inputType ≠ 0: its EditorInfo's inputType and imeOptions) or none
     *  does (0): the keyboard shown or hidden, the input method restarted. */
    public void setEditor(final int inputType, final int imeOptions) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                view.setEditor(inputType, imeOptions);
            }
        });
    }

    /** The field's text around its selection (UTF-16 offsets), unless the input method edited
     *  the editable after edit `serial`: then the native side has yet to see that edit (and
     *  answers it). A restart's text is the field's text's `version`. */
    public void setTextState(final String text, final int selStart, final int selEnd,
            final int composeStart, final int composeEnd, final boolean restart,
            final int serial, final int version) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                view.setState(text, selStart, selEnd, composeStart, composeEnd, restart, serial,
                        version);
            }
        });
    }

    public void writeClipboard(String text) {
        clipboard.setPrimaryClip(ClipData.newPlainText("text", text));
    }

    /** The clipboard's text (its first item coerced to text); null: nothing there. */
    public String readClipboard() {
        ClipData clip = clipboard.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0)
            return null;
        CharSequence text = clip.getItemAt(0).coerceToText(this);
        return text == null ? null : text.toString();
    }

    /** The URL in the app that takes it (ACTION_VIEW); false: none does. */
    public boolean openUrl(String url) {
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            return false;
        }
    }

    /** The share sheet (ACTION_SEND, or ACTION_SEND_MULTIPLE for several files: content://
     *  URIs the app may grant) with the system's chooser. */
    public boolean share(String title, String text, String mimeType, String[] files) {
        try {
            Intent send;
            if (files.length > 1) {
                send = new Intent(Intent.ACTION_SEND_MULTIPLE);
                ArrayList<Uri> uris = new ArrayList<>();
                for (String f : files)
                    uris.add(Uri.parse(f));
                send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris);
            } else {
                send = new Intent(Intent.ACTION_SEND);
                if (files.length == 1)
                    send.putExtra(Intent.EXTRA_STREAM, Uri.parse(files[0]));
            }
            send.setType(mimeType.isEmpty() ? (files.length > 0 ? "*/*" : "text/plain") : mimeType);
            if (!text.isEmpty())
                send.putExtra(Intent.EXTRA_TEXT, text);
            if (!title.isEmpty())
                send.putExtra(Intent.EXTRA_TITLE, title);
            if (files.length > 0)
                send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            Intent chooser = Intent.createChooser(send, title.isEmpty() ? null : title);
            chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(chooser);
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            return false;
        }
    }

    /** The system's file picker (the Storage Access Framework): kind 0 a file, 1 files, 2 a
     *  folder, 3 a file to save as `name`. Its answer comes through nativePicked(id, …). */
    public void pickFiles(final long id, final int kind, final String[] mimeTypes,
            final String name) {
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                startPicker(id, kind, mimeTypes, name);
            }
        });
    }

    private void startPicker(long id, int kind, String[] mimeTypes, String name) {
        Intent intent;
        if (kind == 2) {
            intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        } else {
            intent = new Intent(kind == 3 ? Intent.ACTION_CREATE_DOCUMENT
                    : Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType(mimeTypes.length == 1 ? mimeTypes[0] : "*/*");
            if (mimeTypes.length > 1)
                intent.putExtra(Intent.EXTRA_MIME_TYPES, mimeTypes);
            if (kind == 1)
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            if (kind == 3 && !name.isEmpty())
                intent.putExtra(Intent.EXTRA_TITLE, name);
        }
        int code = (int) (nextPick++ & 0xffff);
        picks.put(code, id);
        try {
            startActivityForResult(intent, code);
        } catch (ActivityNotFoundException e) {
            picks.remove(code);
            nativePicked(id, new String[0]);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        Long id = picks.remove(requestCode);
        if (id == null)
            return;
        ArrayList<String> uris = new ArrayList<>();
        if (resultCode == RESULT_OK && data != null) {
            if (data.getClipData() != null) {
                ClipData clip = data.getClipData();
                for (int i = 0; i < clip.getItemCount(); i++)
                    uris.add(clip.getItemAt(i).getUri().toString());
            } else if (data.getData() != null) {
                uris.add(data.getData().toString());
            }
        }
        nativePicked(id, uris.toArray(new String[0]));
    }

    /** The intent's string extra `name` (a check's script: `am start --es atrament.check …`). */
    public String intentExtra(String name) {
        Intent intent = getIntent();
        return intent == null ? null : intent.getStringExtra(name);
    }
}
