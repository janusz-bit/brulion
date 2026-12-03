#include "web/webplatform.h"

#include "gpu/gpupresenter.h"
#include "raster/raster.h"
#include "ui/window.h"
#include "web/webaccessibility.h"
#include "web/webinput.h"

#include <emscripten/emscripten.h>
#include <emscripten/eventloop.h>

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <vector>

// The page's half (atramentweb.js, linked with --js-library).
extern "C" {
void atrament_web_attach();
double atrament_web_width();
double atrament_web_height();
double atrament_web_dpr();
void atrament_web_request_frame();
// The frame's pixels (width × height), of which the rectangle at x, y goes onto the canvas.
void atrament_web_present(const std::uint8_t *rgba, int width, int height, int x, int y, int putWidth, int putHeight);
// A frame the GPU presented into the canvas (counted as the CPU's are).
void atrament_web_gpu_presented();
void atrament_web_set_cursor(const char *css);
void atrament_web_set_title(const char16_t *text, int length);
void atrament_web_write_clipboard(const char16_t *text, int length);
// A new tab (no opener) for an http(s): or mailto: URL; 0 for any other.
int atrament_web_open_url(const char *url);
// The textarea at the caret (window logical px) with an inputmode, or (`on` 0) the canvas focused.
void atrament_web_text_input(int on, double x, double y, double width, double height, int purpose);
// Decodes the bytes (copied by the page) at most maxSide px long; the answer comes to
// atrament_web_decoded.
void atrament_web_decode(int id, const std::uint8_t *bytes, int length, int maxSide);
void atrament_web_test_decoded(int width, int height, const std::uint8_t *rgba);
// Shows a file input (webinput.h FileInputOptions); its answer comes to atrament_web_picked.
void atrament_web_pick(int id, const char16_t *accept, int acceptLength, int multiple, int directory);
// The page's media queries as AppearanceBits (webinput.h).
int atrament_web_appearance();
// The textarea's mirror of the focused field (WebInput::mirror): its text, base, selection.
void atrament_web_mirror(const char16_t *text, int length, int base, int anchor, int focus);
// The hidden DOM: offered (the enable button shown), then mirroring a snapshot (domSnapshot).
void atrament_web_a11y_offer();
void atrament_web_a11y_update(const char16_t *snapshot, int length);
}

namespace brulion::atrament::web {

namespace {

class WebWindow;
WebPlatform *g_platform = nullptr;
// How much of the field the textarea mirrors on each side of the caret (code units).
constexpr int kMirrorRadius = 256;
WebWindow *g_window = nullptr;

class WebWindow final : public PlatformWindow {
public:
    explicit WebWindow(WebPlatform &platform, const WindowOptions &options) : m_platform(platform)
    {
        m_input.send = [this](const PlatformInput &in) { return m_callbacks.input && m_callbacks.input(in); };
        m_input.handler = [this] { return m_callbacks.inputHandler ? m_callbacks.inputHandler() : nullptr; };
        m_input.setClipboard = [this](std::u16string_view text) { m_platform.setClipboardFromPage(text); };
        m_input.dragEntered = [this](Point p, const DragOffer &offer) {
            return m_callbacks.dragEntered ? m_callbacks.dragEntered(p, offer) : DropAction::None;
        };
        m_input.dragMoved = [this](Point p) {
            return m_callbacks.dragMoved ? m_callbacks.dragMoved(p) : DropAction::None;
        };
        m_input.dragLeft = [this] {
            if (m_callbacks.dragLeft)
                m_callbacks.dragLeft();
        };
        m_input.dropped = [this](Point p, const DragData &data, DropAction action) {
            return m_callbacks.dropped && m_callbacks.dropped(p, data, action);
        };
        g_window = this;
        atrament_web_attach();
        setTitle(options.title);
    }
    ~WebWindow() override
    {
        if (g_window == this)
            g_window = nullptr;
    }

    Size contentSize() const override { return {float(atrament_web_width()), float(atrament_web_height())}; }
    float scaleFactor() const override { return float(std::max(0.25, atrament_web_dpr())); }
    Point mousePosition() const override { return m_input.pointer(); }
    Modifiers modifiers() const override { return m_input.modifiers(); }
    bool isActive() const override { return m_active; }

    void requestFrame() override { atrament_web_request_frame(); }
    // The CPU path draws only what changed (Scene::damage); the GPU path draws every frame whole.
    bool usesDamage() const override { return true; }

    void present(const Scene &scene, Atlas &atlas) override
    {
        const Size size = contentSize();
        const float scale = scaleFactor();
        const int w = std::max(1, int(std::ceil(size.width * scale)));
        const int h = std::max(1, int(std::ceil(size.height * scale)));
        // The GPU first (gpu/gpupresenter.h); while its device is being requested nothing is drawn
        // into the canvas it will take (a canvas with a 2D context gets no WebGPU one), only
        // another frame asked for; without it (not built, ?renderer=cpu, no WebGPU) the CPU.
        if (m_gpu.present(NativeSurface{NativeSurface::Canvas{"#atrament"}}, scene, atlas, w, h, white())) {
            atrament_web_gpu_presented();
            return;
        }
        if (m_gpu.status() == GpuPresenter::Status::Pending) {
            requestFrame();
            return;
        }
        const bool resized = m_target.width != w || m_target.height != h;
        if (resized)
            m_target.resize(w, h);
        // Only what changed since the frame on the canvas (Scene::damage): rastered and put; the
        // canvas keeps the rest (one canvas: the last frame's pixels are always there).
        const std::optional<PixelRect> put = putRect(scene.damage(), w, h, resized);
        if (!put)
            return;
        const Rect damage = Rect::fromXYWH(float(put->x), float(put->y), float(put->width), float(put->height));
        // Cleared to opaque white, a frame stays opaque (source-over keeps alpha 255): its premultiplied
        // RGBA bytes are ImageData's straight ones, shown as they are.
        m_renderer.render(scene, atlas, m_target, white(), damage);
        static_assert(sizeof(Pixel) == 4 && offsetof(Pixel, r) == 0 && offsetof(Pixel, a) == 3);
        atrament_web_present(reinterpret_cast<const std::uint8_t *>(m_target.pixels.data()), w, h, put->x, put->y,
                             put->width, put->height);
    }

    void setCursor(CursorStyle cursor) override
    {
        if (cursor == m_cursor)
            return;
        m_cursor = cursor;
        atrament_web_set_cursor(cssCursor(cursor).data());
    }
    Appearance appearance() const override { return appearanceFromMask(unsigned(atrament_web_appearance())); }
    void appearanceChanged()
    {
        if (m_callbacks.appearanceChanged)
            m_callbacks.appearanceChanged();
        requestFrame();
    }
    void setTitle(std::u16string_view title) override { atrament_web_set_title(title.data(), int(title.size())); }
    void inputStateChanged() override
    {
        InputHandler *h = m_callbacks.inputHandler ? m_callbacks.inputHandler() : nullptr;
        if (!h) {
            atrament_web_text_input(0, 0, 0, 0, 0, 0);
            return;
        }
        const Range caret = h->selection().value_or(InputHandler::Selection{}).range();
        const Rect at = h->boundsForRange({caret.end, caret.end}).value_or(h->inputBounds().value_or(Rect{}));
        atrament_web_text_input(1, at.left(), at.top(), at.width(), at.height(), int(h->purpose()));
        // (Its context for the input method: Gboard reads the words around the caret.)
        const TextMirror m = m_input.mirror(kMirrorRadius);
        atrament_web_mirror(m.text.data(), int(m.text.size()), m.base, m.anchor, m.focus);
    }

    void accessibilityChanged(const std::vector<AccessibilityEvent> &) override
    {
        if (!m_bridged)
            return;
        const std::u16string snapshot = domSnapshot(m_bridged->accessibilityTree());
        atrament_web_a11y_update(snapshot.data(), int(snapshot.size()));
    }
    void bridge(Window &window)
    {
        m_bridged = &window;
        atrament_web_a11y_offer();
    }
    Window *bridged() const { return m_bridged; }

    WebInput &input() { return m_input; }
    void frame()
    {
        if (m_callbacks.frame)
            m_callbacks.frame();
    }
    void resized()
    {
        if (m_callbacks.resized)
            m_callbacks.resized();
    }
    void setActive(bool active)
    {
        m_active = active;
        if (m_callbacks.activeChanged)
            m_callbacks.activeChanged(active);
    }
    // The textarea's text changed the field: the window draws it, the textarea follows the caret.
    void textChanged()
    {
        requestFrame();
        inputStateChanged();
    }

private:
    WebPlatform &m_platform;
    WebInput m_input;
    GpuPresenter m_gpu;
    RasterRenderer m_renderer;
    RasterTarget m_target;
    CursorStyle m_cursor = CursorStyle::Arrow;
    bool m_active = true;
    Window *m_bridged = nullptr;
};

std::u16string_view view(const char16_t *text, int length)
{
    return {text, std::size_t(std::max(0, length))};
}

void timerFired(void *id)
{
    if (g_platform)
        g_platform->runTimer(TimerId(reinterpret_cast<std::uintptr_t>(id)));
}

} // namespace

WebPlatform::~WebPlatform()
{
    for (const auto &[id, t] : m_timers)
        emscripten_clear_timeout(t.handle);
    if (g_platform == this)
        g_platform = nullptr;
}

std::unique_ptr<PlatformWindow> WebPlatform::openWindow(const WindowOptions &options)
{
    if (g_window)
        return nullptr;
    g_platform = this;
    return std::make_unique<WebWindow>(*this, options);
}

void WebPlatform::post(std::function<void()> task)
{
    postDelayed(std::chrono::milliseconds(0), std::move(task));
}

TimerId WebPlatform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    g_platform = this;
    const TimerId id = m_nextTimer++;
    Timer &t = m_timers[id];
    t.task = std::move(task);
    t.handle = emscripten_set_timeout(timerFired, double(std::max<long long>(0, delay.count())),
                                      reinterpret_cast<void *>(std::uintptr_t(id)));
    return id;
}

void WebPlatform::cancel(TimerId timer)
{
    if (const auto t = m_timers.extract(timer))
        emscripten_clear_timeout(t.mapped().handle);
}

void WebPlatform::runTimer(TimerId id)
{
    auto t = m_timers.extract(id); // (none: cancelled)
    if (t)
        t.mapped().task();
}

void WebPlatform::bridgeAccessibility(Window &window)
{
    if (g_window)
        g_window->bridge(window);
}

void WebPlatform::decodeImageAsync(std::span<const std::uint8_t> bytes, int maxSide,
                                   std::function<void(std::optional<DecodedImage>)> done)
{
    const int id = m_nextDecode++;
    m_decodes[id] = std::move(done);
    atrament_web_decode(id, bytes.data(), int(bytes.size()), maxSide); // (the page copies the bytes)
}

void WebPlatform::decoded(int id, int width, int height, const std::uint8_t *rgba)
{
    auto decode = m_decodes.extract(id);
    if (!decode)
        return;
    std::optional<DecodedImage> image;
    if (rgba && width > 0 && height > 0) {
        image = DecodedImage{width, height, {rgba, rgba + std::size_t(width) * std::size_t(height) * 4}};
        premultiply(image->pixels);
    }
    decode.mapped()(std::move(image));
}

bool WebPlatform::openUrl(const std::string &url)
{
    return atrament_web_open_url(url.c_str()) != 0;
}

bool WebPlatform::pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done)
{
    const std::optional<FileInputOptions> input = fileInputOptions(request);
    if (!input || !done)
        return false;
    const int id = m_nextPick++;
    m_picks[id] = std::move(done);
    atrament_web_pick(id, input->accept.data(), int(input->accept.size()), input->multiple, input->directory);
    return true;
}

void WebPlatform::picked(int id, std::string_view paths)
{
    auto pick = m_picks.extract(id); // (none: answered already)
    if (pick)
        pick.mapped()(linesOf(paths));
}

void WebPlatform::writeClipboard(std::u16string_view text)
{
    m_clipboard = std::u16string(text);
    atrament_web_write_clipboard(text.data(), int(text.size()));
}

} // namespace brulion::atrament::web

using brulion::atrament::Point;
using brulion::atrament::Size;
using brulion::atrament::web::g_window;
using brulion::atrament::web::MouseAction;
using brulion::atrament::web::TouchAction;
using brulion::atrament::web::view;

// The page's events (atramentweb.js); each returns whether Atrament handled it (the page then
// prevents the browser's own action).
extern "C" {

EMSCRIPTEN_KEEPALIVE void atrament_web_frame()
{
    if (g_window)
        g_window->frame();
}

EMSCRIPTEN_KEEPALIVE void atrament_web_resized()
{
    if (g_window)
        g_window->resized();
}

// A decode's answer (WebPlatform::decodeImageAsync): ImageData's straight RGBA, or none.
EMSCRIPTEN_KEEPALIVE void atrament_web_decoded(int id, int width, int height, const std::uint8_t *rgba)
{
    if (brulion::atrament::web::g_platform)
        brulion::atrament::web::g_platform->decoded(id, width, height, rgba);
}

// For the page's tests (atramentWeb.decodeForTest): decodeImageAsync of the bytes, its answer
// handed back (premultiplied) to the page.
EMSCRIPTEN_KEEPALIVE void atrament_web_decode_for_test(const std::uint8_t *bytes, int length, int maxSide)
{
    if (!brulion::atrament::web::g_platform)
        return;
    brulion::atrament::web::g_platform->decodeImageAsync(
            {bytes, std::size_t(std::max(0, length))}, maxSide, [](std::optional<brulion::atrament::DecodedImage> d) {
                atrament_web_test_decoded(d ? d->width : 0, d ? d->height : 0, d ? d->pixels.data() : nullptr);
            });
}

// A file input's answer (WebPlatform::pickFiles): the paths it wrote, separated by newlines; empty
// when cancelled.
EMSCRIPTEN_KEEPALIVE void atrament_web_picked(int id, const char *paths)
{
    if (brulion::atrament::web::g_platform)
        brulion::atrament::web::g_platform->picked(id, paths ? paths : "");
}

// For the page's tests (atramentWeb.pickForTest): pickFiles of a kind and MIME types, the answer
// handed back to the page (atrament_web_test_picked).
void atrament_web_test_picked(const char *paths);
EMSCRIPTEN_KEEPALIVE int atrament_web_pick_for_test(int kind, const char16_t *mime, int mimeLength)
{
    if (!brulion::atrament::web::g_platform)
        return 0;
    brulion::atrament::FilePickRequest request;
    request.kind = brulion::atrament::FilePickRequest::Kind(kind);
    if (mimeLength > 0)
        request.mimeTypes.emplace_back(view(mime, mimeLength));
    return brulion::atrament::web::g_platform->pickFiles(request, [](std::vector<std::string> paths) {
        std::string joined;
        for (const std::string &p : paths)
            joined += (joined.empty() ? "" : "\n") + p;
        atrament_web_test_picked(joined.c_str());
    });
}

// The page's colour scheme, motion or contrast preference changed.
// Drag and drop onto the canvas (atramentweb.js; WebInput's drag*): dragenter (kind 0) and
// dragover (1) answer the action taken (DropAction's bits; 0: none), the drop its texts one by one,
// then the files' paths (newline-separated) — 1 when an element took it.
EMSCRIPTEN_KEEPALIVE int atrament_web_drag(int kind, double x, double y, const char *types, const char *effectAllowed)
{
    if (!g_window)
        return 0;
    const Point p{float(x), float(y)};
    brulion::atrament::web::WebInput &in = g_window->input();
    return int(kind == 0 ? in.dragEnter(p, types, effectAllowed) : in.dragOver(p));
}

EMSCRIPTEN_KEEPALIVE void atrament_web_drag_leave()
{
    if (g_window)
        g_window->input().dragLeave();
}

EMSCRIPTEN_KEEPALIVE void atrament_web_drop_text(const char *mimeType, const char16_t *text, int length)
{
    if (g_window)
        g_window->input().dropText(mimeType, std::u16string(text, std::size_t(length)));
}

EMSCRIPTEN_KEEPALIVE int atrament_web_drop(double x, double y, const char *paths)
{
    return g_window && g_window->input().drop(Point{float(x), float(y)}, paths ? paths : "") ? 1 : 0;
}

EMSCRIPTEN_KEEPALIVE void atrament_web_appearance_changed()
{
    if (g_window)
        g_window->appearanceChanged();
}

EMSCRIPTEN_KEEPALIVE void atrament_web_focus(int active)
{
    if (g_window)
        g_window->setActive(active != 0);
}

// A pointer event: `touch` 0 the mouse (MouseAction: down, up, move, leave), 1 the first finger
// (TouchAction: start, move, end, cancel).
EMSCRIPTEN_KEEPALIVE int atrament_web_pointer(int touch, int action, double x, double y, int button, int detail,
                                              int mask, double time)
{
    if (!g_window || action < 0 || action > 3)
        return 0;
    const Point at{float(x), float(y)};
    brulion::atrament::web::WebInput &in = g_window->input();
    return touch ? in.touch(TouchAction(action), at, time)
                 : in.mouse(MouseAction(action), at, button, detail, unsigned(mask), time);
}

// A wheel event; 2 when it was a touchpad's pinch (the page then ends it after a pause:
// atrament_web_pinch_end), else whether something handled it.
EMSCRIPTEN_KEEPALIVE int atrament_web_wheel(double x, double y, double dx, double dy, int mode, int mask)
{
    if (!g_window)
        return 0;
    brulion::atrament::web::WebInput &in = g_window->input();
    const Point at{float(x), float(y)};
    if (brulion::atrament::web::isTouchpadPinch(unsigned(mask), mode, dy)) {
        in.pinchWheel(at, dy, unsigned(mask));
        return 2;
    }
    return in.wheel(at, dx, dy, mode, unsigned(mask), g_window->contentSize());
}

EMSCRIPTEN_KEEPALIVE void atrament_web_pinch_end()
{
    if (g_window)
        g_window->input().pinchEnd();
}

// Two fingers on the canvas (a pinch), and their lifting.
EMSCRIPTEN_KEEPALIVE void atrament_web_fingers(double ax, double ay, double bx, double by, double time)
{
    if (g_window)
        g_window->input().fingers(Point{float(ax), float(ay)}, Point{float(bx), float(by)}, time);
}

EMSCRIPTEN_KEEPALIVE void atrament_web_fingers_up()
{
    if (g_window)
        g_window->input().fingersUp();
}

EMSCRIPTEN_KEEPALIVE int atrament_web_key(int down, const char16_t *key, int keyLength, const char16_t *code,
                                          int codeLength, int mask, int repeat)
{
    return g_window
           && g_window->input().key(down != 0, view(key, keyLength), view(code, codeLength), unsigned(mask),
                                    repeat != 0);
}

// The textarea mirroring the focused field changed from `before` (at `base`) to `after`, its
// selection [selectionStart, selectionEnd]; `composing`: an input method's composition, `composition`
// its whole text (WebInput::mirrorEdited).
EMSCRIPTEN_KEEPALIVE void atrament_web_mirror_edited(const char16_t *before, int beforeLength, int base,
                                                     const char16_t *after, int afterLength, int selectionStart,
                                                     int selectionEnd, int composing, const char16_t *composition,
                                                     int compositionLength)
{
    if (!g_window)
        return;
    brulion::atrament::web::TextMirror m;
    m.base = base;
    m.text = std::u16string(view(before, beforeLength));
    std::optional<std::u16string_view> composed;
    if (composing)
        composed = view(composition, compositionLength);
    g_window->input().mirrorEdited(m, view(after, afterLength), selectionStart, selectionEnd, composed);
    g_window->textChanged();
}

// The textarea: 2 a composition's end (its text committed), 4 Enter (insertLineBreak), 5 paste.
// (Typing, compositions and deletions are mirror edits: atrament_web_mirror_edited.)
EMSCRIPTEN_KEEPALIVE int atrament_web_text(int kind, const char16_t *text, int length)
{
    if (!g_window)
        return 0;
    brulion::atrament::web::WebInput &in = g_window->input();
    const std::u16string_view t = view(text, length);
    int handled = 1;
    switch (kind) {
    case 2: in.commit(t); break;
    case 4:
        handled = in.key(true, u"Enter", u"Enter", 0, false);
        in.key(false, u"Enter", u"Enter", 0, false);
        break;
    case 5: handled = in.paste(t); break;
    default: return 0;
    }
    g_window->textChanged();
    return handled;
}

// The page's accessibility: 1 a screen reader asked for it (the tree turned on), 0 off.
EMSCRIPTEN_KEEPALIVE void atrament_web_a11y_enable(int on)
{
    if (g_window && g_window->bridged())
        g_window->bridged()->setAccessibilityEnabled(on != 0);
}

// An action on a node of the hidden DOM (its id as domNodeId): 0 click, 1 focus, 2 increment,
// 3 decrement, 4 scroll into view (AccessibilityAction's order). Returns whether it was done.
EMSCRIPTEN_KEEPALIVE int atrament_web_a11y_action(const char16_t *id, int length, int action)
{
    using brulion::atrament::AccessibilityAction;
    brulion::atrament::Window *w = g_window ? g_window->bridged() : nullptr;
    const auto node = brulion::atrament::web::nodeIdFromDom(view(id, length));
    if (!w || !node || action < 0 || action > int(AccessibilityAction::ScrollIntoView))
        return 0;
    const bool done = w->performAccessibilityAction(*node, AccessibilityAction(action));
    g_window->requestFrame();
    return done;
}

// The focused element's text into `out` (at most `capacity` code units): its length, -1 when no
// element takes text. For tests (atramentWeb.focusedText()).
EMSCRIPTEN_KEEPALIVE int atrament_web_focused_text(char16_t *out, int capacity)
{
    brulion::atrament::InputHandler *h = g_window ? g_window->input().handler() : nullptr;
    if (!h)
        return -1;
    const std::u16string text = h->textForRange({0, h->textLength()});
    const int n = std::min(int(text.size()), capacity);
    std::copy_n(text.data(), n, out);
    return n;
}

} // extern "C"
