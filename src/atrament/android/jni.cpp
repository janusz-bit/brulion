// AtramentView's native half (docs/ATRAMENT.md "M4, step 2"): io.github.januszbit.atrament.
// AtramentView (src/atrament/android/kotlin) calls these on the main thread, with the handle
// nativeCreate gave; they call back the view's updateSelection, fieldChanged and clipboard methods.
#include "android/androidcontent.h"
#include "android/androidinput.h"
#include "android/androidplatform.h"
#include "android/imeconnection.h"

#include <android/asset_manager_jni.h>
#include <android/log.h>
#include <android/native_window_jni.h>
#include <jni.h>

#include <memory>
#include <string>

using namespace brulion::atrament;
using namespace brulion::atrament::droid;

namespace {

JavaVM *g_vm = nullptr;

JNIEnv *env()
{
    JNIEnv *e = nullptr;
    g_vm->GetEnv(reinterpret_cast<void **>(&e), JNI_VERSION_1_6);
    return e;
}

std::u16string fromJava(JNIEnv *e, jstring s)
{
    if (!s)
        return {};
    const jsize n = e->GetStringLength(s);
    std::u16string out(std::size_t(n), u'\0');
    e->GetStringRegion(s, 0, n, reinterpret_cast<jchar *>(out.data()));
    return out;
}

jstring toJava(JNIEnv *e, std::u16string_view s)
{
    return e->NewString(reinterpret_cast<const jchar *>(s.data()), jsize(s.size()));
}

// One AtramentView: its platform, window and app, the input method's connection, the touches.
struct Host {
    jobject view = nullptr; // a global reference
    jmethodID updateSelection = nullptr;
    jmethodID fieldChanged = nullptr;
    jmethodID writeClipboard = nullptr;
    jmethodID readClipboard = nullptr;
    std::shared_ptr<AndroidPlatform> platform;
    std::unique_ptr<PlatformWindow> platformWindow; // an AndroidWindow
    std::unique_ptr<App> app;
    Window *window = nullptr;
    MotionRouter motion;
    ImeConnection ime{[this] { return handler(); }};
    std::uint64_t field = 0; // the focused field the input method knows (0: none)

    AndroidWindow &surface() { return static_cast<AndroidWindow &>(*platformWindow); }
    InputHandler *handler() { return window ? window->inputHandler() : nullptr; }

    void reportState()
    {
        if (const std::optional<ImeState> s = ime.stateToReport())
            env()->CallVoidMethod(view, updateSelection, s->selectionStart, s->selectionEnd, s->composingStart,
                                  s->composingEnd);
    }

    // The focused element's text state changed: another field (or none) restarts the input
    // method; the same one is told its selection and composition.
    void inputStateChanged()
    {
        // Between a change of focus and its frame the new field's handler is not there yet.
        if (!window || !window->focusDrawn())
            return;
        InputHandler *h = handler();
        const std::uint64_t now = h ? window->focusedId() : 0;
        if (now != field) {
            field = now;
            ime.forget();
            env()->CallVoidMethod(view, fieldChanged, h ? jint(h->purpose()) : jint(-1));
            return;
        }
        reportState();
    }
};

Host *host(jlong handle)
{
    return reinterpret_cast<Host *>(handle);
}

} // namespace

extern "C" {

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *)
{
    g_vm = vm;
    return JNI_VERSION_1_6;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeCreate(JNIEnv *e, jobject view,
                                                                                    jobject assets, jfloat touchSlopDp,
                                                                                    jint doubleTapMs, jint longPressMs)
{
    auto *h = new Host;
    h->view = e->NewGlobalRef(view);
    jclass cls = e->GetObjectClass(view);
    h->updateSelection = e->GetMethodID(cls, "updateSelection", "(IIII)V");
    h->fieldChanged = e->GetMethodID(cls, "fieldChanged", "(I)V");
    h->writeClipboard = e->GetMethodID(cls, "writeClipboard", "(Ljava/lang/String;)V");
    h->readClipboard = e->GetMethodID(cls, "readClipboard", "()Ljava/lang/String;");
    h->platform = std::make_shared<AndroidPlatform>();
    h->platform->setGestureValues(touchSlopDp, std::chrono::milliseconds(doubleTapMs),
                                  std::chrono::milliseconds(longPressMs));
    h->motion.doubleTapInterval = std::chrono::milliseconds(doubleTapMs);
    h->platform->clipboardWriter = [h](std::u16string_view text) {
        JNIEnv *e2 = env();
        jstring s = toJava(e2, text);
        e2->CallVoidMethod(h->view, h->writeClipboard, s);
        e2->DeleteLocalRef(s);
    };
    h->platform->clipboardReader = [h]() -> std::optional<std::u16string> {
        JNIEnv *e2 = env();
        auto s = static_cast<jstring>(e2->CallObjectMethod(h->view, h->readClipboard));
        if (!s)
            return std::nullopt;
        std::u16string text = fromJava(e2, s);
        e2->DeleteLocalRef(s);
        return text;
    };
    h->platformWindow = h->platform->openWindow({});
    h->surface().onInputStateChanged = [h] { h->inputStateChanged(); };
    h->app = makeAndroidApp(h->platform, AAssetManager_fromJava(e, assets));
    h->window = &openAndroidContent(*h->app, *h->platformWindow);
    return reinterpret_cast<jlong>(h);
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeDestroy(JNIEnv *e, jobject, jlong handle)
{
    Host *h = host(handle);
    h->app.reset(); // (the app's windows before the platform's)
    h->platformWindow.reset();
    e->DeleteGlobalRef(h->view);
    delete h;
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeSurface(JNIEnv *e, jobject, jlong handle,
                                                                                    jobject surface, jint widthPx,
                                                                                    jint heightPx, jfloat density)
{
    Host *h = host(handle);
    ANativeWindow *w = surface ? ANativeWindow_fromSurface(e, surface) : nullptr;
    h->surface().setSize(widthPx, heightPx, density);
    h->surface().setSurface(w);
    if (w)
        ANativeWindow_release(w); // (the window holds its own reference)
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeFocus(JNIEnv *, jobject, jlong handle,
                                                                                  jboolean focused)
{
    host(handle)->surface().setActive(focused);
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeMotion(
        JNIEnv *, jobject, jlong handle, jint action, jint toolType, jint buttonState, jint metaState, jfloat x,
        jfloat y, jfloat scrollX, jfloat scrollY, jlong timeMs, jint pointerCount)
{
    Host *h = host(handle);
    const Motion m{action, toolType,           buttonState,       metaState,
                   {x, y}, {scrollX, scrollY}, EventTime(timeMs), pointerCount};
    bool handled = false;
    for (const PlatformInput &input : h->motion.route(m))
        handled = h->surface().deliver(input) || handled;
    return handled || action == motion::Down;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeKey(JNIEnv *, jobject, jlong handle,
                                                                                    jboolean down, jint keyCode,
                                                                                    jint metaState, jint baseChar,
                                                                                    jint typedChar, jboolean repeat)
{
    const Keystroke k = keystrokeFromKeyCode(keyCode, metaState, char32_t(baseChar), char32_t(typedChar));
    if (k.key.empty())
        return false;
    if (down)
        return host(handle)->surface().deliver(KeyDownEvent{k, bool(repeat)});
    return host(handle)->surface().deliver(KeyUpEvent{k});
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeTrimMemory(JNIEnv *, jobject, jlong handle)
{
    host(handle)->surface().trimMemory();
}

// --- the input method (AtramentInputConnection)

JNIEXPORT jint JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeField(JNIEnv *, jobject, jlong handle)
{
    InputHandler *ih = host(handle)->handler();
    return ih ? jint(ih->purpose()) : -1;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeCommitText(JNIEnv *e, jobject,
                                                                                           jlong handle, jstring text,
                                                                                           jint newCursorPosition,
                                                                                           jboolean composing)
{
    Host *h = host(handle);
    const std::u16string t = fromJava(e, text);
    const bool ok = composing ? h->ime.setComposingText(t, newCursorPosition) : h->ime.commitText(t, newCursorPosition);
    h->reportState();
    return ok;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeSetComposingRegion(JNIEnv *, jobject,
                                                                                                   jlong handle,
                                                                                                   jint start, jint end)
{
    Host *h = host(handle);
    const bool ok = h->ime.setComposingRegion(start, end);
    h->reportState();
    return ok;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeFinishComposing(JNIEnv *, jobject,
                                                                                                jlong handle)
{
    Host *h = host(handle);
    const bool ok = h->ime.finishComposingText();
    h->reportState();
    return ok;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeDeleteSurrounding(
        JNIEnv *, jobject, jlong handle, jint before, jint after, jboolean codePoints)
{
    Host *h = host(handle);
    const bool ok = codePoints ? h->ime.deleteSurroundingTextInCodePoints(before, after)
                               : h->ime.deleteSurroundingText(before, after);
    h->reportState();
    return ok;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeSetSelection(JNIEnv *, jobject,
                                                                                             jlong handle, jint start,
                                                                                             jint end)
{
    Host *h = host(handle);
    const bool ok = start < 0 ? h->ime.selectAll() : h->ime.setSelection(start, end);
    h->reportState();
    return ok;
}

// What: 0 before the caret, 1 after it, 2 the selection.
JNIEXPORT jstring JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeText(JNIEnv *e, jobject, jlong handle,
                                                                                    jint what, jint length)
{
    Host *h = host(handle);
    const std::optional<std::u16string> t = what == 0   ? h->ime.textBeforeCursor(length)
                                            : what == 1 ? h->ime.textAfterCursor(length)
                                                        : h->ime.selectedText();
    return t ? toJava(e, *t) : nullptr;
}

// The extracted text; `selection` gets its start and end.
JNIEXPORT jstring JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeExtractedText(JNIEnv *e, jobject,
                                                                                             jlong handle,
                                                                                             jint hintMaxChars,
                                                                                             jintArray selection)
{
    const std::optional<ExtractedText> t = host(handle)->ime.extractedText(hintMaxChars);
    if (!t)
        return nullptr;
    const jint sel[2] = {t->selectionStart, t->selectionEnd};
    e->SetIntArrayRegion(selection, 0, 2, sel);
    return toJava(e, t->text);
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeBatch(JNIEnv *, jobject, jlong handle,
                                                                                  jboolean begin)
{
    Host *h = host(handle);
    if (begin) {
        h->ime.beginBatchEdit();
        return;
    }
    h->ime.endBatchEdit();
    h->reportState();
}

} // extern "C"
