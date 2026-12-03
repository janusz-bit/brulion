// AtramentView's native half (docs/ATRAMENT.md "M4, step 2"): io.github.januszbit.atrament.
// AtramentView (src/atrament/android/kotlin) calls these on the main thread, with the handle
// nativeCreate gave; they call back the view's updateSelection, fieldChanged and clipboard methods.
#include "android/androidaccessibility.h"
#include "android/androidprogram.h"
#include "android/androidinput.h"
#include "android/androidplatform.h"
#include "android/imeconnection.h"

#include <android/asset_manager_jni.h>
#include <android/bitmap.h>
#include <android/log.h>
#include <android/native_window_jni.h>
#include <jni.h>

#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <mutex>
#include <thread>
#include <unordered_map>

#include <fcntl.h>
#include <unistd.h>

using namespace brulion::atrament;
using namespace brulion::atrament::droid;

namespace {

JavaVM *g_vm = nullptr;
jclass g_images = nullptr;    // io.github.januszbit.atrament.AtramentImages (a global reference)
jmethodID g_decode = nullptr; // its decode(byte[], int): Bitmap
jobject g_context = nullptr;  // the application's Context (a global reference): media players
jclass g_media = nullptr;     // io.github.januszbit.atrament.AtramentMedia
jmethodID g_mediaNew = nullptr, g_mediaProbe = nullptr;

JNIEnv *env()
{
    JNIEnv *e = nullptr;
    g_vm->GetEnv(reinterpret_cast<void **>(&e), JNI_VERSION_1_6);
    return e;
}

// The JNIEnv of whatever thread calls (a picture cache's worker is attached for the call).
struct ThreadEnv {
    JNIEnv *e = nullptr;
    bool attached = false;
    ThreadEnv()
    {
        if (g_vm->GetEnv(reinterpret_cast<void **>(&e), JNI_VERSION_1_6) != JNI_OK) {
            attached = g_vm->AttachCurrentThread(&e, nullptr) == JNI_OK;
            if (!attached)
                e = nullptr;
        }
    }
    ~ThreadEnv()
    {
        if (attached)
            g_vm->DetachCurrentThread();
    }
};

std::u16string fromJava(JNIEnv *e, jstring s)
{
    if (!s)
        return {};
    const jsize n = e->GetStringLength(s);
    std::u16string out(std::size_t(n), u'\0');
    e->GetStringRegion(s, 0, n, reinterpret_cast<jchar *>(out.data()));
    return out;
}

std::string fromJavaUtf8(JNIEnv *e, jstring s)
{
    if (!s)
        return {};
    const char *chars = e->GetStringUTFChars(s, nullptr);
    std::string out = chars ? chars : "";
    e->ReleaseStringUTFChars(s, chars);
    return out;
}

// A String-returning call on `object` (no arguments), as UTF-8; empty on any failure.
std::string callString(JNIEnv *e, jobject object, const char *name)
{
    if (!object)
        return {};
    jclass cls = e->GetObjectClass(object);
    jmethodID m = e->GetMethodID(cls, name, "()Ljava/lang/String;");
    e->DeleteLocalRef(cls);
    auto s = m ? static_cast<jstring>(e->CallObjectMethod(object, m)) : nullptr;
    if (e->ExceptionCheck()) {
        e->ExceptionClear();
        return {};
    }
    std::string out = fromJavaUtf8(e, s);
    if (s)
        e->DeleteLocalRef(s);
    return out;
}

// Context.getFilesDir().getAbsolutePath().
std::string filesDirOf(JNIEnv *e, jobject context)
{
    if (!context)
        return {};
    jclass cls = e->GetObjectClass(context);
    jobject dir = e->CallObjectMethod(context, e->GetMethodID(cls, "getFilesDir", "()Ljava/io/File;"));
    e->DeleteLocalRef(cls);
    std::string path = callString(e, dir, "getAbsolutePath");
    if (dir)
        e->DeleteLocalRef(dir);
    return path;
}

// Locale.getDefault().toLanguageTag() ("pl-PL").
std::string defaultLocale(JNIEnv *e)
{
    jclass cls = e->FindClass("java/util/Locale");
    jobject locale = e->CallStaticObjectMethod(cls, e->GetStaticMethodID(cls, "getDefault", "()Ljava/util/Locale;"));
    e->DeleteLocalRef(cls);
    std::string tag = callString(e, locale, "toLanguageTag");
    if (locale)
        e->DeleteLocalRef(locale);
    return tag;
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
    jmethodID accessibilityEvent = nullptr;
    jmethodID share = nullptr;
    jmethodID openUrl = nullptr;
    jmethodID pickFiles = nullptr;
    VirtualIds ids; // the semantic tree's nodes as Android's virtual views
    std::shared_ptr<AndroidPlatform> platform;
    std::unique_ptr<PlatformWindow> platformWindow; // an AndroidWindow
    std::unique_ptr<AndroidProgram> program; // what the view shows
    Window *window = nullptr;                // the program's
    MotionRouter motion;
    ImeConnection ime{[this] { return handler(); }};
    std::uint64_t field = 0;                // the focused field the input method knows (0: none)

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

namespace brulion::atrament::droid {

namespace {

// A bitmap's premultiplied RGBA rows (an ARGB_8888 bitmap's memory order), copied out.
std::shared_ptr<const DecodedImage> pixelsOf(JNIEnv *e, jobject bitmap)
{
    AndroidBitmapInfo info{};
    void *pixels = nullptr;
    if (!bitmap || AndroidBitmap_getInfo(e, bitmap, &info) != ANDROID_BITMAP_RESULT_SUCCESS
        || info.format != ANDROID_BITMAP_FORMAT_RGBA_8888
        || AndroidBitmap_lockPixels(e, bitmap, &pixels) != ANDROID_BITMAP_RESULT_SUCCESS)
        return nullptr;
    auto d = std::make_shared<DecodedImage>(DecodedImage{int(info.width), int(info.height), {}});
    d->pixels.resize(std::size_t(info.width) * info.height * 4);
    const auto *src = static_cast<const std::uint8_t *>(pixels);
    for (std::uint32_t y = 0; y < info.height; ++y)
        std::memcpy(&d->pixels[std::size_t(y) * info.width * 4], src + std::size_t(y) * info.stride,
                    std::size_t(info.width) * 4);
    AndroidBitmap_unlockPixels(e, bitmap);
    return d;
}

class AndroidMediaPlayer;
std::mutex g_playersLock; // the frames' thread looks players up
std::unordered_map<jlong, AndroidMediaPlayer *> g_players;
jlong g_nextPlayer = 1;

// Android's MediaPlayer through AtramentMedia (Kotlin). Its callbacks come by id: once destroyed,
// the id is no player's and what still comes for it is dropped.
class AndroidMediaPlayer final : public MediaPlayer {
public:
    AndroidMediaPlayer(AndroidPlatform &platform, jlong id, jobject media)
        : m_platform(platform), m_id(id), m_media(media)
    {
    }
    ~AndroidMediaPlayer() override
    {
        {
            const std::lock_guard lock(g_playersLock);
            g_players.erase(m_id);
        }
        *m_alive = false;
        call("release");
        env()->DeleteGlobalRef(m_media);
    }
    void setCallbacks(Callbacks callbacks) override { m_callbacks = std::move(callbacks); }
    State state() const override { return State(callInt("state")); }
    std::string error() const override
    {
        JNIEnv *e = env();
        auto s = static_cast<jstring>(e->CallObjectMethod(m_media, method("error", "()Ljava/lang/String;")));
        std::string text = fromJavaUtf8(e, s);
        if (s)
            e->DeleteLocalRef(s);
        return text;
    }
    void play() override { call("play"); }
    void pause() override { call("pause"); }
    void seek(std::chrono::milliseconds to) override
    {
        env()->CallVoidMethod(m_media, method("seek", "(J)V"), jlong(to.count()));
    }
    std::chrono::milliseconds position() const override { return std::chrono::milliseconds(callLong("position")); }
    std::chrono::milliseconds duration() const override { return std::chrono::milliseconds(callLong("duration")); }
    void setVolume(float v) override { env()->CallVoidMethod(m_media, method("setVolume", "(F)V"), jfloat(v)); }
    void setRate(float r) override
    {
        m_rate = r > 0 ? r : 1;
        env()->CallVoidMethod(m_media, method("setRate", "(F)V"), jfloat(m_rate));
    }
    float rate() const override { return m_rate; }
    void setFramesWanted(bool wanted) override
    {
        env()->CallVoidMethod(m_media, method("setFramesWanted", "(Z)V"), jboolean(wanted));
    }
    Size videoSize() const override { return {float(callInt("videoWidth")), float(callInt("videoHeight"))}; }
    std::shared_ptr<const DecodedImage> currentFrame() const override
    {
        const std::lock_guard lock(m_frameLock);
        return m_frame;
    }

    // From AtramentMedia: on the main thread (its state), on the frames' thread (a frame).
    void stateChanged()
    {
        if (m_callbacks.stateChanged)
            m_callbacks.stateChanged();
    }
    void frame(const std::uint8_t *pixels, int width, int height, int rowStride)
    {
        auto d = std::make_shared<DecodedImage>(DecodedImage{width, height, {}});
        d->pixels.resize(std::size_t(width) * std::size_t(height) * 4);
        for (int y = 0; y < height; ++y)
            std::memcpy(&d->pixels[std::size_t(y) * std::size_t(width) * 4], pixels + std::size_t(y) * std::size_t(rowStride),
                        std::size_t(width) * 4);
        {
            const std::lock_guard lock(m_frameLock);
            m_frame = std::move(d);
        }
        m_platform.post([alive = m_alive, this] {
            if (*alive && m_callbacks.frameReady)
                m_callbacks.frameReady();
        });
    }

private:
    jmethodID method(const char *name, const char *signature) const
    {
        return env()->GetMethodID(g_media, name, signature);
    }
    void call(const char *name) const { env()->CallVoidMethod(m_media, method(name, "()V")); }
    int callInt(const char *name) const { return env()->CallIntMethod(m_media, method(name, "()I")); }
    long long callLong(const char *name) const { return env()->CallLongMethod(m_media, method(name, "()J")); }

    AndroidPlatform &m_platform;
    jlong m_id;
    jobject m_media; // a global reference
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
    Callbacks m_callbacks;
    float m_rate = 1;
    mutable std::mutex m_frameLock;
    std::shared_ptr<const DecodedImage> m_frame;
};

} // namespace

std::unique_ptr<MediaPlayer> AndroidPlatform::openMedia(const std::string &source)
{
    JNIEnv *e = env();
    if (!e || !g_media || !g_mediaNew || !g_context)
        return nullptr;
    jlong id = 0;
    {
        const std::lock_guard lock(g_playersLock);
        id = g_nextPlayer++;
    }
    jstring s = e->NewStringUTF(source.c_str());
    jobject media = e->NewObject(g_media, g_mediaNew, g_context, id, s);
    e->DeleteLocalRef(s);
    if (e->ExceptionCheck() || !media) {
        e->ExceptionClear();
        return nullptr;
    }
    auto player = std::make_unique<AndroidMediaPlayer>(*this, id, e->NewGlobalRef(media));
    e->DeleteLocalRef(media);
    const std::lock_guard lock(g_playersLock);
    g_players.emplace(id, player.get());
    return player;
}

namespace {

// AtramentMedia.probe's array: [duration (Long), has video (Boolean), width, height (Integer),
// poster (Bitmap or null)].
std::optional<MediaInfo> mediaInfoOf(JNIEnv *e, jobjectArray fields)
{
    const auto number = [&](int k, const char *getter, const char *signature) -> long long {
        jobject o = e->GetObjectArrayElement(fields, k);
        if (!o)
            return 0;
        jmethodID m = e->GetMethodID(e->GetObjectClass(o), getter, signature);
        const long long v = signature[2] == 'J' ? e->CallLongMethod(o, m) : e->CallIntMethod(o, m);
        e->DeleteLocalRef(o);
        return v;
    };
    jobject hasVideo = e->GetObjectArrayElement(fields, 1);
    const bool video =
            hasVideo && e->CallBooleanMethod(hasVideo, e->GetMethodID(e->GetObjectClass(hasVideo), "booleanValue", "()Z"));
    if (hasVideo)
        e->DeleteLocalRef(hasVideo);
    jobject poster = e->GetObjectArrayElement(fields, 4);
    MediaInfo info{std::chrono::milliseconds(number(0, "longValue", "()J")), video,
                   {float(number(2, "intValue", "()I")), float(number(3, "intValue", "()I"))}, pixelsOf(e, poster)};
    if (poster)
        e->DeleteLocalRef(poster);
    return info;
}

} // namespace

bool AndroidPlatform::probeMedia(const std::string &source, std::function<void(std::optional<MediaInfo>)> done)
{
    if (!g_media || !g_mediaProbe || !g_context)
        return false;
    std::thread([this, source, done = std::move(done)]() mutable {
        std::optional<MediaInfo> info;
        {
            ThreadEnv te;
            if (JNIEnv *e = te.e) {
                jstring s = e->NewStringUTF(source.c_str());
                auto fields = static_cast<jobjectArray>(e->CallStaticObjectMethod(g_media, g_mediaProbe, g_context, s));
                if (e->ExceptionCheck())
                    e->ExceptionClear();
                if (fields) {
                    info = mediaInfoOf(e, fields);
                    e->DeleteLocalRef(fields);
                }
                e->DeleteLocalRef(s);
            }
        }
        post([done = std::move(done), info = std::move(info)]() mutable { done(std::move(info)); });
    }).detach();
    return true;
}

std::optional<DecodedImage> AndroidPlatform::decodeImage(std::span<const std::uint8_t> bytes, int maxSide)
{
    ThreadEnv te;
    JNIEnv *e = te.e;
    if (!e || !g_images || !g_decode || bytes.empty())
        return std::nullopt;
    jbyteArray array = e->NewByteArray(jsize(bytes.size()));
    e->SetByteArrayRegion(array, 0, jsize(bytes.size()), reinterpret_cast<const jbyte *>(bytes.data()));
    jobject bitmap = e->CallStaticObjectMethod(g_images, g_decode, array, jint(maxSide));
    e->DeleteLocalRef(array);
    if (e->ExceptionCheck())
        e->ExceptionClear();
    if (!bitmap)
        return std::nullopt;
    std::optional<DecodedImage> out;
    AndroidBitmapInfo info{};
    void *pixels = nullptr;
    if (AndroidBitmap_getInfo(e, bitmap, &info) == ANDROID_BITMAP_RESULT_SUCCESS
        && info.format == ANDROID_BITMAP_FORMAT_RGBA_8888
        && AndroidBitmap_lockPixels(e, bitmap, &pixels) == ANDROID_BITMAP_RESULT_SUCCESS) {
        // (An ARGB_8888 bitmap's memory is RGBA, premultiplied — the renderers' own order.)
        DecodedImage d{int(info.width), int(info.height), {}};
        d.pixels.resize(std::size_t(info.width) * info.height * 4);
        const auto *src = static_cast<const std::uint8_t *>(pixels);
        for (std::uint32_t y = 0; y < info.height; ++y)
            std::memcpy(&d.pixels[std::size_t(y) * info.width * 4], src + std::size_t(y) * info.stride,
                        std::size_t(info.width) * 4);
        AndroidBitmap_unlockPixels(e, bitmap);
        out = std::move(d);
    }
    e->DeleteLocalRef(bitmap);
    return out;
}

} // namespace brulion::atrament::droid

extern "C" {

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *)
{
    g_vm = vm;
    // (Found here, with the app's class loader: a worker thread's FindClass sees the system's only.)
    if (JNIEnv *e = env()) {
        if (jclass c = e->FindClass("io/github/januszbit/atrament/AtramentImages")) {
            g_images = static_cast<jclass>(e->NewGlobalRef(c));
            g_decode = e->GetStaticMethodID(c, "decode", "([BI)Landroid/graphics/Bitmap;");
        }
        if (jclass c = e->FindClass("io/github/januszbit/atrament/AtramentMedia")) {
            g_media = static_cast<jclass>(e->NewGlobalRef(c));
            g_mediaNew = e->GetMethodID(c, "<init>", "(Landroid/content/Context;JLjava/lang/String;)V");
            g_mediaProbe =
                    e->GetStaticMethodID(c, "probe", "(Landroid/content/Context;Ljava/lang/String;)[Ljava/lang/Object;");
        }
        if (e->ExceptionCheck())
            e->ExceptionClear();
    }
    return JNI_VERSION_1_6;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeCreate(
        JNIEnv *e, jobject view, jobject assets, jfloat touchSlopDp, jint doubleTapMs, jint longPressMs,
        jfloat minFlingDp, jfloat maxFlingDp, jstring savedState)
{
    auto *h = new Host;
    h->view = e->NewGlobalRef(view);
    if (!g_context) {
        jobject ctx = e->CallObjectMethod(view, e->GetMethodID(e->GetObjectClass(view), "getContext",
                                                               "()Landroid/content/Context;"));
        jobject app = e->CallObjectMethod(ctx, e->GetMethodID(e->GetObjectClass(ctx), "getApplicationContext",
                                                              "()Landroid/content/Context;"));
        g_context = e->NewGlobalRef(app);
    }
    jclass cls = e->GetObjectClass(view);
    h->updateSelection = e->GetMethodID(cls, "updateSelection", "(IIII)V");
    h->fieldChanged = e->GetMethodID(cls, "fieldChanged", "(I)V");
    h->writeClipboard = e->GetMethodID(cls, "writeClipboard", "(Ljava/lang/String;)V");
    h->readClipboard = e->GetMethodID(cls, "readClipboard", "()Ljava/lang/String;");
    h->accessibilityEvent = e->GetMethodID(cls, "accessibilityEvent", "(III)V");
    h->share = e->GetMethodID(cls, "share",
                              "(Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Z");
    h->openUrl = e->GetMethodID(cls, "openUrl", "(Ljava/lang/String;)Z");
    h->platform = std::make_shared<AndroidPlatform>();
    h->platform->setGestureValues(touchSlopDp, std::chrono::milliseconds(doubleTapMs),
                                  std::chrono::milliseconds(longPressMs));
    h->motion.doubleTapInterval = std::chrono::milliseconds(doubleTapMs);
    h->platform->setFlingLimits({minFlingDp, maxFlingDp});
    h->pickFiles = e->GetMethodID(cls, "pickFiles", "(IILjava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Z");
    h->platform->picker = [h](int id, const FilePickRequest &r) {
        JNIEnv *e2 = env();
        jobjectArray mimes = e2->NewObjectArray(jsize(r.mimeTypes.size()), e2->FindClass("java/lang/String"), nullptr);
        for (std::size_t k = 0; k < r.mimeTypes.size(); ++k) {
            jstring m = toJava(e2, r.mimeTypes[k]);
            e2->SetObjectArrayElement(mimes, jsize(k), m);
            e2->DeleteLocalRef(m);
        }
        jstring title = toJava(e2, r.title);
        jstring name = toJava(e2, r.suggestedName);
        const bool shown = e2->CallBooleanMethod(h->view, h->pickFiles, jint(id), jint(r.kind), title, mimes, name);
        for (jobject o : {jobject(title), jobject(name), jobject(mimes)})
            e2->DeleteLocalRef(o);
        return shown;
    };
    h->platform->sharer = [h](const ShareRequest &r) {
        JNIEnv *e2 = env();
        jobjectArray files = e2->NewObjectArray(jsize(r.files.size()), e2->FindClass("java/lang/String"), nullptr);
        for (std::size_t k = 0; k < r.files.size(); ++k) {
            jstring f = e2->NewStringUTF(r.files[k].c_str());
            e2->SetObjectArrayElement(files, jsize(k), f);
            e2->DeleteLocalRef(f);
        }
        jstring title = toJava(e2, r.title);
        jstring text = toJava(e2, r.text);
        jstring mime = toJava(e2, r.mimeType);
        const bool shown = e2->CallBooleanMethod(h->view, h->share, title, text, files, mime);
        for (jobject o : {jobject(title), jobject(text), jobject(mime), jobject(files)})
            e2->DeleteLocalRef(o);
        return shown;
    };
    h->platform->urlOpener = [h](const std::string &url) {
        JNIEnv *e2 = env();
        jstring u = e2->NewStringUTF(url.c_str());
        const bool opened = e2->CallBooleanMethod(h->view, h->openUrl, u);
        e2->DeleteLocalRef(u);
        return opened;
    };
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
    h->surface().onAccessibilityChanged = [h](const std::vector<AccessibilityEvent> &events) {
        if (!h->window)
            return;
        JNIEnv *e2 = env();
        for (const AndroidEvent &a : androidEvents(events, h->window->accessibilityTree(), h->ids))
            e2->CallVoidMethod(h->view, h->accessibilityEvent, a.type, a.id, a.contentChangeTypes);
    };
    AndroidStart start{AAssetManager_fromJava(e, assets), filesDirOf(e, g_context), defaultLocale(e),
                       fromJavaUtf8(e, savedState)};
    h->program = openAndroidProgram(h->platform, *h->platformWindow, start);
    h->window = h->program ? h->program->window() : nullptr;
    return reinterpret_cast<jlong>(h);
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeDestroy(JNIEnv *e, jobject, jlong handle)
{
    Host *h = host(handle);
    h->program.reset(); // (the program's windows before the platform's)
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

// The system's look and motion: night mode, animations off, high contrast, the font's scale.
JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeAppearance(
        JNIEnv *, jobject, jlong handle, jboolean dark, jboolean reducedMotion, jboolean highContrast, jfloat textScale)
{
    host(handle)->surface().setAppearance({bool(dark), bool(reducedMotion), bool(highContrast), textScale});
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeFocus(JNIEnv *, jobject, jlong handle,
                                                                                  jboolean focused)
{
    host(handle)->surface().setActive(focused);
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeMotion(
        JNIEnv *, jobject, jlong handle, jint action, jint toolType, jint buttonState, jint metaState, jfloat x,
        jfloat y, jfloat scrollX, jfloat scrollY, jlong timeMs, jint pointerCount, jfloat secondX, jfloat secondY)
{
    Host *h = host(handle);
    const Motion m{action, toolType,           buttonState,       metaState,
                   {x, y}, {scrollX, scrollY}, EventTime(timeMs), pointerCount, {secondX, secondY}};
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

// What the program wants back after its process ends in the background (null: nothing).
JNIEXPORT jstring JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeSaveState(JNIEnv *e, jobject,
                                                                                         jlong handle)
{
    Host *h = host(handle);
    return h->program ? e->NewStringUTF(h->program->saveState().c_str()) : nullptr;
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

// --- accessibility (AtramentAccessibility)

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeA11yEnabled(JNIEnv *, jobject, jlong handle,
                                                                                        jboolean on)
{
    Host *h = host(handle);
    if (h->window)
        h->window->setAccessibilityEnabled(on);
}

namespace {

const AccessibilityNode *nodeFor(Host *h, jint virtualId)
{
    if (!h->window)
        return nullptr;
    const AccessibilityTree &tree = h->window->accessibilityTree();
    if (virtualId == a11y::HostId)
        return tree.root();
    const std::optional<AccessNodeId> id = h->ids.nodeOf(virtualId);
    return id ? tree.find(*id) : nullptr;
}

int flagsOf(const NodeInfo &i)
{
    const bool bits[] = {i.clickable, i.focusable, i.focused,    i.checkable, i.checked, i.enabled, i.editable,
                         i.multiline, i.password,  i.scrollable, i.selected,  i.heading, i.visible};
    int flags = 0;
    for (std::size_t k = 0; k < std::size(bits); ++k)
        flags |= bits[k] ? 1 << k : 0;
    return flags;
}

} // namespace

// The node's info: `ints` gets [parent, flags, selection start, end, row count, row index, column
// count, column index, live region, the number of actions, the actions…, the number of children, the
// children…], `floats` [left, top, right, bottom (view px), has a range, min, max, current]; the
// strings [class, text, content description, hint, tooltip, state description, pane title]. Null: no such node.
JNIEXPORT jobjectArray JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeA11yNode(
        JNIEnv *e, jobject, jlong handle, jint virtualId, jintArray ints, jfloatArray floats)
{
    Host *h = host(handle);
    const AccessibilityNode *node = nodeFor(h, virtualId);
    if (!node)
        return nullptr;
    const NodeInfo i = nodeInfo(h->window->accessibilityTree(), *node, h->surface().scaleFactor(), h->ids);
    std::vector<jint> packed{i.parent,   flagsOf(i),    i.selectionStart, i.selectionEnd, i.rowCount,
                             i.rowIndex, i.columnCount, i.columnIndex,    i.liveRegion};
    packed.push_back(jint(i.actions.size()));
    packed.insert(packed.end(), i.actions.begin(), i.actions.end());
    packed.push_back(jint(i.children.size()));
    packed.insert(packed.end(), i.children.begin(), i.children.end());
    const jsize room = e->GetArrayLength(ints);
    if (jsize(packed.size()) > room) {
        // (More children than the array holds: the first ones.)
        packed.resize(std::size_t(room));
    }
    e->SetIntArrayRegion(ints, 0, jsize(packed.size()), packed.data());
    const jfloat f[8] = {i.bounds.left(),          i.bounds.top(), i.bounds.right(), i.bounds.bottom(),
                         i.hasRange ? 1.0f : 0.0f, i.rangeMin,     i.rangeMax,       i.rangeCurrent};
    e->SetFloatArrayRegion(floats, 0, 8, f);
    const std::u16string *texts[] = {&i.className,        &i.text,     &i.contentDescription, &i.hint, &i.tooltip,
                                     &i.stateDescription, &i.paneTitle};
    const jsize count = jsize(std::size(texts));
    jobjectArray strings = e->NewObjectArray(count, e->FindClass("java/lang/String"), nullptr);
    for (jsize k = 0; k < count; ++k) {
        jstring s = toJava(e, *texts[k]);
        e->SetObjectArrayElement(strings, k, s);
        e->DeleteLocalRef(s);
    }
    return strings;
}

// The deepest node under a point (view px) as a virtual view; the view itself when none.
JNIEXPORT jint JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeA11yHit(JNIEnv *, jobject, jlong handle,
                                                                                    jfloat x, jfloat y)
{
    Host *h = host(handle);
    if (!h->window)
        return a11y::HostId;
    const AccessibilityTree &tree = h->window->accessibilityTree();
    const float scale = h->surface().scaleFactor();
    const AccessibilityNode *n = tree.hitTest({x / scale, y / scale});
    return n ? h->ids.idOf(n->id, n == tree.root()) : a11y::HostId;
}

JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeA11yPerform(
        JNIEnv *e, jobject, jlong handle, jint virtualId, jint action, jstring text, jint selectionStart,
        jint selectionEnd, jfloat progress)
{
    Host *h = host(handle);
    const AccessibilityNode *node = nodeFor(h, virtualId);
    const std::u16string t = fromJava(e, text);
    const std::optional<AccessibilityActionRequest> r =
            actionRequest(action, t, selectionStart, selectionEnd, progress);
    return node && r && h->window->performAccessibilityAction(node->id, *r);
}

// The picker's answer (AtramentView.onActivityResult): the chosen URIs, none when cancelled.
JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativePickAnswered(JNIEnv *e, jobject,
                                                                                          jlong handle, jint request,
                                                                                          jobjectArray uris)
{
    std::vector<std::string> chosen;
    const jsize n = uris ? e->GetArrayLength(uris) : 0;
    for (jsize k = 0; k < n; ++k) {
        auto s = static_cast<jstring>(e->GetObjectArrayElement(uris, k));
        chosen.push_back(fromJavaUtf8(e, s));
        e->DeleteLocalRef(s);
    }
    host(handle)->platform->pickAnswered(request, std::move(chosen));
}

// For the emulator test: Platform::pickFiles as the core asks it (`kind`: FilePickRequest::Kind),
// its answer logged ("picked=<n> <first>").
JNIEXPORT jboolean JNICALL Java_io_github_januszbit_atrament_AtramentView_nativePickProbe(JNIEnv *, jobject,
                                                                                         jlong handle, jint kind)
{
    FilePickRequest r;
    r.kind = FilePickRequest::Kind(kind);
    r.title = u"Wybierz";
    return host(handle)->platform->pickFiles(r, [](std::vector<std::string> chosen) {
        __android_log_print(ANDROID_LOG_INFO, "Atrament", "picked=%zu %s", chosen.size(),
                            chosen.empty() ? "" : chosen.front().c_str());
    });
}

// For the emulator test: `path` through Platform::openMedia — played once ready, its states logged
// ("media state <n> at <ms>") — and Platform::probeMedia ("media probed <ms> video <0|1>").
JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeMediaProbe(JNIEnv *e, jobject, jlong handle,
                                                                                      jstring path)
{
    static std::unique_ptr<MediaPlayer> player; // (one at a time: the next probe's replaces it)
    Host *h = host(handle);
    const std::string source = fromJavaUtf8(e, path);
    player = h->platform->openMedia(source);
    if (MediaPlayer *p = player.get()) {
        p->setCallbacks({[p] {
                             __android_log_print(ANDROID_LOG_INFO, "Atrament", "media state %d at %lld",
                                                 int(p->state()), static_cast<long long>(p->position().count()));
                             if (p->state() == MediaPlayer::State::Ready)
                                 p->play();
                         },
                         {}});
    }
    h->platform->probeMedia(source, [](std::optional<MediaInfo> info) {
        __android_log_print(ANDROID_LOG_INFO, "Atrament", "media probed %lld video %d",
                            info ? static_cast<long long>(info->duration.count()) : -1LL, info ? int(info->hasVideo) : -1);
    });
}

// For the emulator test: `bytes` decoded by the platform on a thread of its own (the picture
// cache's way), its longer side at most `maxSide`: "WxH r,g,b,a" of its first pixel, or "none".
JNIEXPORT jstring JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeDecodeProbe(JNIEnv *e, jobject,
                                                                                           jlong handle,
                                                                                           jbyteArray bytes,
                                                                                           jint maxSide)
{
    std::vector<std::uint8_t> data(std::size_t(e->GetArrayLength(bytes)));
    e->GetByteArrayRegion(bytes, 0, jsize(data.size()), reinterpret_cast<jbyte *>(data.data()));
    std::optional<DecodedImage> d;
    std::thread worker([&] { d = host(handle)->platform->decodeImage(data, maxSide); });
    worker.join();
    if (!d)
        return e->NewStringUTF("none");
    char text[64];
    std::snprintf(text, sizeof text, "%dx%d %d,%d,%d,%d", d->width, d->height, d->pixels[0], d->pixels[1], d->pixels[2],
                  d->pixels[3]);
    return e->NewStringUTF(text);
}

// For the emulator test: a Looper as Qt's dispatcher rides it (androidlooper.h, qtloop/loophost.h) — a pipe's
// readable side watched, a timer, both run by waits in the looper (ALooper_pollOnce on the main
// thread): "read=<bytes> timer=<fired> unwatched=<calls after>".
JNIEXPORT jstring JNICALL Java_io_github_januszbit_atrament_AtramentView_nativeLoopProbe(JNIEnv *e, jobject,
                                                                                         jlong)
{
    Looper loop; // (the main thread's, as the app's entry makes one for Qt)
    int fds[2];
    if (pipe2(fds, O_NONBLOCK | O_CLOEXEC) != 0) // (read until empty: never blocks)
        return e->NewStringUTF("no pipe");
    std::string read;
    int timer = 0, after = 0;
    bool unwatched = false;
    loop.watch(fds[0], qtloop::LoopHost::Readable, [&] {
        if (unwatched)
            ++after;
        char in[16];
        for (ssize_t n; (n = ::read(fds[0], in, sizeof in)) > 0;)
            read.append(in, std::size_t(n));
    });
    loop.postDelayed(std::chrono::milliseconds(20), [&] { ++timer; });
    [[maybe_unused]] const ssize_t written = write(fds[1], "pętla", 6);
    for (int i = 0; i < 50 && (read.size() < 6 || timer == 0); ++i)
        loop.waitOnce(std::chrono::milliseconds(100));
    loop.unwatch(fds[0], qtloop::LoopHost::Readable);
    unwatched = true;
    [[maybe_unused]] const ssize_t again = write(fds[1], "x", 1);
    loop.waitOnce(std::chrono::milliseconds(50));
    close(fds[0]);
    close(fds[1]);
    const std::string text = "read=" + read + " timer=" + std::to_string(timer) + " unwatched=" + std::to_string(after);
    return e->NewStringUTF(text.c_str());
}

// AtramentMedia's callbacks (by the native player's id: one gone is no one's).
JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentMedia_nativeMediaState(JNIEnv *, jobject, jlong id)
{
    AndroidMediaPlayer *player = nullptr;
    {
        const std::lock_guard lock(g_playersLock);
        const auto it = g_players.find(id);
        player = it == g_players.end() ? nullptr : it->second;
    }
    if (player) // (the main thread: the player cannot go meanwhile)
        player->stateChanged();
}

JNIEXPORT void JNICALL Java_io_github_januszbit_atrament_AtramentMedia_nativeMediaFrame(JNIEnv *e, jobject, jlong id,
                                                                                       jobject pixels, jint width,
                                                                                       jint height, jint rowStride)
{
    const auto *data = static_cast<const std::uint8_t *>(e->GetDirectBufferAddress(pixels));
    if (!data)
        return;
    // (The frames' thread: the lock keeps the player from going while its frame is taken.)
    const std::lock_guard lock(g_playersLock);
    const auto it = g_players.find(id);
    if (it != g_players.end())
        it->second->frame(data, width, height, rowStride);
}

} // extern "C"
