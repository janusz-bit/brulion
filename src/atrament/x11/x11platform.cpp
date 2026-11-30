#include "x11/x11platform.h"

#include "freedesktop/eventloop.h"
#include "freedesktop/imeedit.h"
#if defined(ATRAMENT_ATSPI)
#include "freedesktop/ibus.h"
#endif
#include "freedesktop/xkbinput.h"
#include "raster/raster.h"
#include "x11/x11clipboard.h"
#include "x11/xcbatoms.h"
#include "x11/xdnd.h"
#include "x11/x11input.h"

#include <xcb/xcb.h>
#include <xcb/xcb_cursor.h>
// (xkb.h names a member `explicit`, a C++ keyword: renamed while it is read.)
#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wkeyword-macro"
#endif
#define explicit explicit_
#include <xcb/xkb.h>
#undef explicit
#if defined(__clang__)
#pragma clang diagnostic pop
#endif
#include <xkbcommon/xkbcommon-x11.h>
#include <xkbcommon/xkbcommon.h>

#include <poll.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>

namespace brulion::atrament::x11 {

using namespace freedesktop;
using Clock = std::chrono::steady_clock;

// --- the window ---------------------------------------------------------------------------------

class X11Window final : public PlatformWindow {
public:
    X11Window(X11Platform &platform, const WindowOptions &options);
    ~X11Window() override;

    Size contentSize() const override { return m_size; }
    float scaleFactor() const override;
    Point mousePosition() const override;
    Modifiers modifiers() const override;
    bool isActive() const override { return m_active; }
    void requestFrame() override;
    void present(const Scene &scene, Atlas &atlas) override;
    void setCursor(CursorStyle cursor) override;
    void setTitle(std::u16string_view title) override;
    void inputStateChanged() override;
    Appearance appearance() const override { return m_platform.systemAppearance(); }
    TitleBarButtons titleBarButtons() const override { return m_platform.systemTitleBarButtons(); }
    // The window manager's frame (X's managers draw one); its move and resize from a client-side
    // title bar as EWMH asks (_NET_WM_MOVERESIZE), minimize (WM_CHANGE_STATE), maximize
    // (_NET_WM_STATE).
    bool startDrag(const DragData &data, DropActions allowed) override;
    void startMove() override { moveResize(std::nullopt); }
    void startResize(ResizeEdge edge) override { moveResize(edge); }
    void minimize() override;
    void setMaximized(bool maximized) override;
    bool isMaximized() const override { return m_maximized; }
    void stateChanged();
    void accessibilityChanged(const std::vector<AccessibilityEvent> &events) override
    {
        m_platform.accessibilityChanged(*this, events);
    }

    xcb_window_t id() const { return m_window; }
    InputHandler *inputHandler() const { return m_callbacks.inputHandler ? m_callbacks.inputHandler() : nullptr; }
    bool closed() const { return m_closed; }
    void send(const PlatformInput &input)
    {
        if (m_callbacks.input)
            m_callbacks.input(input);
    }
    void setActive(bool active)
    {
        m_active = active;
        if (m_callbacks.activeChanged)
            m_callbacks.activeChanged(active);
    }
    // The server's events for this window.
    void exposed();
    void configured(int width, int height);
    void close();

private:
    void drawNow();

    X11Platform &m_platform;
    xcb_window_t m_window = 0;
    xcb_gcontext_t m_gc = 0;
    Size m_size;     // logical px
    int m_width = 0; // device px (the server's)
    int m_height = 0;
    bool m_exposed = false;
    bool m_wantFrame = false;
    bool m_drawPosted = false;
    bool m_active = false;
    bool m_closed = false;
    Clock::time_point m_lastFrame;
    RasterRenderer m_renderer;
    RasterTarget m_target;
    std::vector<std::uint32_t> m_pixels;
    freedesktop::Surrounding m_sentSurrounding{"\x01", -1, -1}; // (none sent yet)
    Rect screenRect(Rect r) const;
    void moveResize(std::optional<ResizeEdge> edge);
    void toRoot(xcb_atom_t type, std::array<std::uint32_t, 5> data);
    bool m_maximized = false;
    void tellCaret(InputHandler &h);
};

// --- the platform's state ----------------------------------------------------------------------

struct X11Platform::State {
    xcb_connection_t *connection = nullptr;
    xcb_screen_t *screen = nullptr;
    xcb_cursor_context_t *cursors = nullptr;
    std::map<std::string, xcb_cursor_t> loadedCursors;
    xcb_cursor_t invisible = 0;
    xcb_atom_t wmProtocols = 0;
    xcb_atom_t wmDelete = 0;
    xcb_atom_t netWmName = 0;
    xcb_atom_t utf8String = 0;
    xcb_atom_t netWmState = 0;
    xcb_atom_t netWmStateMaxVert = 0;
    xcb_atom_t netWmStateMaxHorz = 0;
    xcb_atom_t netWmMoveResize = 0;
    xcb_atom_t wmChangeState = 0;
    std::int16_t pressRootX = 0; // where the last button went down on the screen (a move names it)
    std::int16_t pressRootY = 0;
    std::uint8_t pressButton = 1;
    float scale = 1;
    std::uint16_t keyState = 0;                   // the modifiers of the last key event
    xcb_timestamp_t inputTime = XCB_CURRENT_TIME; // the last key's or button's (a copy names it)
    Selections selections;
    Xdnd xdnd;           // drag and drop (xdnd.h)
    int buttonsDown = 0; // (a drag starts only during a press)
#if defined(ATRAMENT_ATSPI)
    std::unique_ptr<IbusContext> ibus; // the input method (IBus's portal: IBus, fcitx5)
    bool ibusFocused = false;          // a field of ours has it
    // The method focused while a field of ours takes text (told when that changes); whether it is.
    bool setIbusFocus(bool on)
    {
        if (on != ibusFocused)
            on ? ibus->focusIn() : ibus->focusOut();
        ibusFocused = on;
        return on;
    }
#endif
    std::deque<xcb_generic_event_t *> deferred; // read while a paste waited: the loop's next
    bool lost = false;
    EventLoop *loop = nullptr; // (the platform's)
    InputRouter input;
    std::vector<X11Window *> windows;

    X11Window *windowOf(xcb_window_t id) const
    {
        const auto it = std::find_if(windows.begin(), windows.end(), [id](X11Window *w) { return w->id() == id; });
        return it != windows.end() ? *it : nullptr;
    }
    bool alive(const X11Window *w) const { return std::find(windows.begin(), windows.end(), w) != windows.end(); }
    xcb_atom_t atom(const char *name) const { return internAtom(connection, name); }
    // The keyboard's keymap from the server (XKB), given to the router as its text.
    void loadKeymap()
    {
        xkb_context *context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
        const std::int32_t device = xkb_x11_get_core_keyboard_device_id(connection);
        xkb_keymap *keymap =
                device >= 0 ? xkb_x11_keymap_new_from_device(context, connection, device, XKB_KEYMAP_COMPILE_NO_FLAGS)
                            : nullptr;
        if (keymap) {
            char *text = xkb_keymap_get_as_string(keymap, XKB_KEYMAP_FORMAT_TEXT_V1);
            input.setKeymap(text);
            std::free(text);
            xkb_keymap_unref(keymap);
        }
        xkb_context_unref(context);
    }
    // A theme's cursor by its name or its fallback (loaded once); the invisible one for None.
    xcb_cursor_t cursor(CursorStyle style, std::string &shown)
    {
        const std::optional<CursorNames> names = cursorNames(style);
        if (!names) {
            shown.clear();
            return invisible;
        }
        for (const char *name : {names->name, names->fallback}) {
            auto [it, added] = loadedCursors.try_emplace(name, 0);
            if (added && cursors)
                it->second = xcb_cursor_load_cursor(cursors, name);
            if (it->second) {
                shown = name;
                return it->second;
            }
        }
        shown = "(the server's)";
        return XCB_CURSOR_NONE;
    }
};

namespace {

using State = X11Platform::State;

// A 1 × 1 cursor with nothing drawn: None's.
xcb_cursor_t makeInvisibleCursor(xcb_connection_t *c, xcb_window_t root)
{
    const xcb_pixmap_t pixmap = xcb_generate_id(c);
    xcb_create_pixmap(c, 1, pixmap, root, 1, 1);
    const xcb_cursor_t cursor = xcb_generate_id(c);
    xcb_create_cursor(c, cursor, pixmap, pixmap, 0, 0, 0, 0, 0, 0, 0, 0);
    xcb_free_pixmap(c, pixmap);
    return cursor;
}

// The screen's scale from Xft.dpi (RESOURCE_MANAGER on the root window).
float screenScale(xcb_connection_t *c, xcb_window_t root)
{
    xcb_get_property_reply_t *r = xcb_get_property_reply(
            c, xcb_get_property(c, 0, root, XCB_ATOM_RESOURCE_MANAGER, XCB_ATOM_STRING, 0, 1 << 16), nullptr);
    float scale = 1;
    if (r)
        scale = scaleFromResources(
                {static_cast<const char *>(xcb_get_property_value(r)), std::size_t(xcb_get_property_value_length(r))});
    std::free(r);
    return scale;
}

Point pointOf(std::int16_t x, std::int16_t y, float scale)
{
    return {float(x) / scale, float(y) / scale};
}

} // namespace

// --- X11Platform ----------------------------------------------------------------------------------

X11Platform::X11Platform() : m(std::make_unique<State>()) { }

std::unique_ptr<X11Platform> X11Platform::connect(const char *name)
{
    int screenNumber = 0;
    xcb_connection_t *c = xcb_connect(name, &screenNumber);
    if (!c || xcb_connection_has_error(c)) {
        if (c)
            xcb_disconnect(c);
        return nullptr;
    }
    std::unique_ptr<X11Platform> p(new X11Platform);
    State &s = *p->m;
    s.loop = &p->loop();
    s.connection = c;
    xcb_screen_iterator_t it = xcb_setup_roots_iterator(xcb_get_setup(c));
    for (int i = 0; i < screenNumber && it.rem; ++i)
        xcb_screen_next(&it);
    s.screen = it.data;
    s.wmProtocols = s.atom("WM_PROTOCOLS");
    s.wmDelete = s.atom("WM_DELETE_WINDOW");
    s.netWmName = s.atom("_NET_WM_NAME");
    s.utf8String = s.atom("UTF8_STRING");
    s.netWmState = s.atom("_NET_WM_STATE");
    s.netWmStateMaxVert = s.atom("_NET_WM_STATE_MAXIMIZED_VERT");
    s.netWmStateMaxHorz = s.atom("_NET_WM_STATE_MAXIMIZED_HORZ");
    s.netWmMoveResize = s.atom("_NET_WM_MOVERESIZE");
    s.wmChangeState = s.atom("WM_CHANGE_STATE");
    s.scale = screenScale(c, s.screen->root);
    if (xcb_cursor_context_new(c, s.screen, &s.cursors) < 0)
        s.cursors = nullptr;
    s.invisible = makeInvisibleCursor(c, s.screen->root);
    s.selections.attach(c, s.screen->root);
    s.xdnd.attach(c, s.screen->root, &p->loop(), s.scale);
    s.xdnd.windowOf = [&s](xcb_window_t id) -> PlatformWindow * { return s.windowOf(id); };
    if (!xkb_x11_setup_xkb_extension(c, XKB_X11_MIN_MAJOR_XKB_VERSION, XKB_X11_MIN_MINOR_XKB_VERSION,
                                     XKB_X11_SETUP_XKB_EXTENSION_NO_FLAGS, nullptr, nullptr, nullptr, nullptr))
        return nullptr;
    // A key held repeats as presses only (no release between): the server's own repeat.
    xcb_discard_reply(c, xcb_xkb_per_client_flags(c, XCB_XKB_ID_USE_CORE_KBD,
                                                  XCB_XKB_PER_CLIENT_FLAG_DETECTABLE_AUTO_REPEAT,
                                                  XCB_XKB_PER_CLIENT_FLAG_DETECTABLE_AUTO_REPEAT, 0, 0, 0)
                                 .sequence);
    s.loadKeymap();
    p->attachInputMethod();
    s.input.repeatInfo(0, 0); // (the server repeats)
    s.input.send = [](InputRouter::Target t, const PlatformInput &e) { static_cast<X11Window *>(t)->send(e); };
    s.input.activate = [](InputRouter::Target t, bool active) { static_cast<X11Window *>(t)->setActive(active); };
    State *state = &s;
    s.input.schedule = [state](std::chrono::milliseconds delay, std::function<void()> task) {
        return state->loop->postDelayed(delay, std::move(task));
    };
    s.input.cancel = [state](TimerId id) { state->loop->cancel(id); };
    xcb_flush(c);
    return p;
}

X11Platform::~X11Platform()
{
    State &s = *m;
    for (const auto &[name, cursor] : s.loadedCursors)
        if (cursor)
            xcb_free_cursor(s.connection, cursor);
    if (s.invisible)
        xcb_free_cursor(s.connection, s.invisible);
    if (s.cursors)
        xcb_cursor_context_free(s.cursors);
    s.xdnd.detach();
    s.selections.detach();
    for (xcb_generic_event_t *e : s.deferred)
        std::free(e);
    xcb_disconnect(s.connection);
}

void X11Platform::attachInputMethod()
{
#if defined(ATRAMENT_ATSPI)
    // The input method, where the session has IBus's portal (IBus, or fcitx5's IBus frontend).
    State &s = *m;
    s.ibus = IbusContext::create("brulion-atrament");
    if (!s.ibus)
        return;
    IbusContext *ibus = s.ibus.get();
    loop().watch(ibus->fd(), [ibus] { ibus->dispatch(); });
    ibus->edited = [state = &s](const ImeEvents &events) {
        auto *w = static_cast<X11Window *>(state->input.keyboardTarget());
        if (InputHandler *h = w ? w->inputHandler() : nullptr)
            applyImeEvents(*h, events);
    };
    // A key given back (the method did not want it): the platform's own.
    ibus->forwarded = [state = &s](std::uint32_t, std::uint32_t evdev, std::uint32_t ibusState) {
        state->input.key(evdev, !(ibusState & (1u << 30)));
    };
#endif
}

std::unique_ptr<PlatformWindow> X11Platform::openWindow(const WindowOptions &options)
{
    return std::make_unique<X11Window>(*this, options);
}

void X11Platform::writeClipboard(std::u16string_view text)
{
    m->selections.write(Selections::Which::Clipboard, text, m->inputTime);
}

std::optional<std::u16string> X11Platform::readClipboard()
{
    return m->selections.read(Selections::Which::Clipboard, std::chrono::milliseconds(1000), m->deferred);
}

void X11Platform::writePrimarySelection(std::u16string_view text)
{
    m->selections.write(Selections::Which::Primary, text, m->inputTime);
}

int X11Platform::buttonsDown() const
{
    return m->buttonsDown;
}

std::optional<std::u16string> X11Platform::readPrimarySelection()
{
    return m->selections.read(Selections::Which::Primary, std::chrono::milliseconds(1000), m->deferred);
}

bool X11Platform::hasInputMethod() const
{
#if defined(ATRAMENT_ATSPI)
    return bool(m->ibus);
#else
    return false;
#endif
}

std::uint32_t X11Platform::xWindowOf(const PlatformWindow &window)
{
    const auto *w = dynamic_cast<const X11Window *>(&window);
    return w ? w->id() : 0;
}

bool X11Platform::round(std::chrono::milliseconds wait)
{
    State &s = *m;
    while (!s.deferred.empty()) { // (read while a paste waited)
        xcb_generic_event_t *e = s.deferred.front();
        s.deferred.pop_front();
        dispatch(e);
        std::free(e);
    }
    xcb_flush(s.connection);
    // (Events already read wait in xcb's queue: no wait then.)
    xcb_generic_event_t *queued = xcb_poll_for_queued_event(s.connection);
    const short revents = queued ? 0 : s.loop->round(xcb_get_file_descriptor(s.connection), wait);
    if (queued) {
        dispatch(queued);
        std::free(queued);
    }
    while (xcb_generic_event_t *e = xcb_poll_for_event(s.connection)) {
        dispatch(e);
        std::free(e);
    }
    s.lost = s.lost || (revents & (POLLERR | POLLHUP)) || xcb_connection_has_error(s.connection);
    s.loop->runDue();
    xcb_flush(s.connection);
    return !s.lost;
}

namespace {

// The server's events, one function each (by response type), on the platform's state.
template<class E>
const E &as(const xcb_generic_event_t *e)
{
    return *reinterpret_cast<const E *>(e);
}
void onExpose(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_expose_event_t>(e);
    if (X11Window *w = s.windowOf(x.window); w && x.count == 0)
        w->exposed();
}
void onConfigure(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_configure_notify_event_t>(e);
    if (X11Window *w = s.windowOf(x.window))
        w->configured(x.width, x.height);
}
void onClientMessage(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_client_message_event_t>(e);
    X11Window *w = s.windowOf(x.window);
    if (w && x.type == s.wmProtocols && x.data.data32[0] == s.wmDelete)
        w->close();
}
void onEnter(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_enter_notify_event_t>(e);
    s.input.pointerEnter(s.windowOf(x.event), pointOf(x.event_x, x.event_y, s.scale));
}
void onLeave(State &s, const xcb_generic_event_t *)
{
    s.input.pointerLeave();
}
void onMotion(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_motion_notify_event_t>(e);
    s.input.pointerMotion(pointOf(x.event_x, x.event_y, s.scale));
}
// A press or release: a button's, or a wheel's notch (its press).
void onButton(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_button_press_event_t>(e);
    s.inputTime = x.time;
    if (eventType(e) == XCB_BUTTON_PRESS) {
        s.pressRootX = x.root_x;
        s.pressRootY = x.root_y;
        s.pressButton = x.detail;
    }
    const bool pressed = eventType(e) == XCB_BUTTON_PRESS;
    s.input.pointerMotion(pointOf(x.event_x, x.event_y, s.scale));
    if (const std::optional<WheelStep> step = wheelStep(x.detail)) {
        if (pressed)
            s.input.pointerAxis(step->axis, step->value);
    } else if (const std::uint32_t code = evdevButton(x.detail)) {
        s.buttonsDown = std::max(0, s.buttonsDown + (pressed ? 1 : -1));
        s.input.pointerButton(code, pressed);
    }
}
// Whether the input method took the key (a field of ours focused: its keys are the method's first).
bool toInputMethod(State &s, std::uint32_t evdev, std::uint16_t xState, bool released)
{
#if defined(ATRAMENT_ATSPI)
    return s.ibus && s.ibusFocused && s.ibus->processKey(s.input.keysym(evdev), evdev, xState, released);
#else
    (void)s;
    (void)evdev;
    (void)xState;
    (void)released;
    return false;
#endif
}
void onKey(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_key_press_event_t>(e);
    s.inputTime = x.time;
    // (The state before the key: its modifiers and its group, bits 13–14; told when it changed.)
    if (x.state != s.keyState) {
        s.keyState = x.state;
        s.input.modifiers(x.state & 0xff, 0, 0, (x.state >> 13) & 3);
    }
    const bool pressed = eventType(e) == XCB_KEY_PRESS;
    if (!toInputMethod(s, x.detail - 8, x.state, !pressed))
        s.input.key(x.detail - 8, pressed);
}
// The keyboard's focus coming or going (not the pointer's passing through: PointerRoot's).
void onFocusIn(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_focus_in_event_t>(e);
    if (x.detail != XCB_NOTIFY_DETAIL_POINTER)
        s.input.keyboardEnter(s.windowOf(x.event));
}
void onFocusOut(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_focus_out_event_t>(e);
    if (x.detail != XCB_NOTIFY_DETAIL_POINTER && s.input.keyboardTarget() == s.windowOf(x.event))
        s.input.keyboardLeave();
}
// The window manager changed the window's state (maximized or not).
void onProperty(State &s, const xcb_generic_event_t *e)
{
    const auto &x = as<xcb_property_notify_event_t>(e);
    if (X11Window *w = s.windowOf(x.window); w && x.atom == s.netWmState)
        w->stateChanged();
}
void onMapping(State &s, const xcb_generic_event_t *)
{
    s.loadKeymap();
}

using Handler = void (*)(State &, const xcb_generic_event_t *);
// By core event type (the last is MappingNotify, 34).
const std::array<Handler, 35> kHandlers = [] {
    std::array<Handler, 35> h{};
    h[XCB_EXPOSE] = onExpose;
    h[XCB_CONFIGURE_NOTIFY] = onConfigure;
    h[XCB_CLIENT_MESSAGE] = onClientMessage;
    h[XCB_ENTER_NOTIFY] = onEnter;
    h[XCB_LEAVE_NOTIFY] = onLeave;
    h[XCB_MOTION_NOTIFY] = onMotion;
    h[XCB_BUTTON_PRESS] = onButton;
    h[XCB_BUTTON_RELEASE] = onButton;
    h[XCB_KEY_PRESS] = onKey;
    h[XCB_KEY_RELEASE] = onKey;
    h[XCB_FOCUS_IN] = onFocusIn;
    h[XCB_FOCUS_OUT] = onFocusOut;
    h[XCB_MAPPING_NOTIFY] = onMapping;
    h[XCB_PROPERTY_NOTIFY] = onProperty;
    return h;
}();

} // namespace

void X11Platform::dispatch(void *event)
{
    const auto *e = static_cast<const xcb_generic_event_t *>(event);
    if (m->xdnd.handle(e) || m->selections.handle(e))
        return;
    const std::size_t type = eventType(e);
    if (type < kHandlers.size() && kHandlers[type])
        kHandlers[type](*m, e);
}

bool X11Platform::allClosed() const
{
    const auto &windows = m->windows;
    return std::none_of(windows.begin(), windows.end(), [](X11Window *w) { return !w->closed(); });
}

// --- X11Window ------------------------------------------------------------------------------------

X11Window::X11Window(X11Platform &platform, const WindowOptions &options) : m_platform(platform), m_size(options.size)
{
    State &s = *platform.m;
    xcb_connection_t *c = s.connection;
    m_width = std::max(1, int(std::lround(options.size.width * s.scale)));
    m_height = std::max(1, int(std::lround(options.size.height * s.scale)));
    m_window = xcb_generate_id(c);
    const std::uint32_t values[] = {s.screen->white_pixel,
                                    XCB_EVENT_MASK_EXPOSURE | XCB_EVENT_MASK_STRUCTURE_NOTIFY | XCB_EVENT_MASK_KEY_PRESS
                                            | XCB_EVENT_MASK_KEY_RELEASE | XCB_EVENT_MASK_BUTTON_PRESS
                                            | XCB_EVENT_MASK_BUTTON_RELEASE | XCB_EVENT_MASK_POINTER_MOTION
                                            | XCB_EVENT_MASK_ENTER_WINDOW | XCB_EVENT_MASK_LEAVE_WINDOW
                                            | XCB_EVENT_MASK_FOCUS_CHANGE | XCB_EVENT_MASK_PROPERTY_CHANGE};
    xcb_create_window(c, XCB_COPY_FROM_PARENT, m_window, s.screen->root, 0, 0, std::uint16_t(m_width),
                      std::uint16_t(m_height), 0, XCB_WINDOW_CLASS_INPUT_OUTPUT, s.screen->root_visual,
                      XCB_CW_BACK_PIXEL | XCB_CW_EVENT_MASK, values);
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, m_window, s.wmProtocols, XCB_ATOM_ATOM, 32, 1, &s.wmDelete);
    // WM_CLASS: the instance's and the class's names (the app id both; by default the platform's).
    const std::string wmClass = options.appId.empty() ? std::string("brulion-atrament\0Brulion\0", 25)
                                                      : options.appId + '\0' + options.appId + '\0';
    xcb_change_property(c, XCB_PROP_MODE_REPLACE, m_window, XCB_ATOM_WM_CLASS, XCB_ATOM_STRING, 8,
                        std::uint32_t(wmClass.size()), wmClass.data());
    setTitle(options.title);
    m_gc = xcb_generate_id(c);
    xcb_create_gc(c, m_gc, m_window, 0, nullptr);
    s.xdnd.markAware(m_window);
    xcb_map_window(c, m_window);
    xcb_flush(c);
    s.windows.push_back(this);
}

X11Window::~X11Window()
{
    State &s = *m_platform.m;
    std::erase(s.windows, this);
    s.input.forget(this);
    xcb_free_gc(s.connection, m_gc);
    xcb_destroy_window(s.connection, m_window);
    xcb_flush(s.connection);
}

bool X11Window::startDrag(const DragData &data, DropActions allowed)
{
    State &s = *m_platform.m;
    return s.buttonsDown > 0 && s.xdnd.start(data, allowed, m_window, s.inputTime);
}

float X11Window::scaleFactor() const
{
    return m_platform.m->scale;
}

Point X11Window::mousePosition() const
{
    return m_platform.m->input.pointer();
}

Modifiers X11Window::modifiers() const
{
    return m_platform.m->input.currentModifiers();
}

void X11Window::setTitle(std::u16string_view title)
{
    const State &s = *m_platform.m;
    const std::string utf8 = utf8FromUtf16(title);
    xcb_change_property(s.connection, XCB_PROP_MODE_REPLACE, m_window, s.netWmName, s.utf8String, 8,
                        std::uint32_t(utf8.size()), utf8.data());
    xcb_change_property(s.connection, XCB_PROP_MODE_REPLACE, m_window, XCB_ATOM_WM_NAME, XCB_ATOM_STRING, 8,
                        std::uint32_t(utf8.size()), utf8.data());
}

void X11Window::setCursor(CursorStyle cursor)
{
    State &s = *m_platform.m;
    const std::uint32_t value = s.cursor(cursor, m_platform.m_cursorShown);
    xcb_change_window_attributes(s.connection, m_window, XCB_CW_CURSOR, &value);
    xcb_flush(s.connection);
}

void X11Window::inputStateChanged()
{
#if defined(ATRAMENT_ATSPI)
    State &s = *m_platform.m;
    if (!s.ibus || s.input.keyboardTarget() != this)
        return;
    InputHandler *h = inputHandler();
    const std::optional<Surrounding> surrounding = h ? surroundingOf(*h) : std::nullopt;
    if (!s.setIbusFocus(surrounding.has_value()))
        return;
    if (*surrounding != m_sentSurrounding) {
        s.ibus->setSurroundingText(*surrounding);
        m_sentSurrounding = *surrounding;
    }
    tellCaret(*h);
#endif
}

void X11Window::tellCaret(InputHandler &h)
{
#if defined(ATRAMENT_ATSPI)
    // The caret on the screen: where the candidate window goes.
    const std::optional<InputHandler::Selection> sel = h.selection();
    if (const std::optional<Rect> r = sel ? h.boundsForRange(sel->range()) : std::nullopt) {
        const Rect screen = screenRect(*r);
        m_platform.m->ibus->setCursorLocation(int(screen.origin.x), int(screen.origin.y), int(screen.size.width),
                                              int(screen.size.height));
    }
#else
    (void)h;
#endif
}

Rect X11Window::screenRect(Rect r) const
{
    const State &s = *m_platform.m;
    xcb_translate_coordinates_reply_t *t = xcb_translate_coordinates_reply(
            s.connection, xcb_translate_coordinates(s.connection, m_window, s.screen->root, 0, 0), nullptr);
    const Point origin = t ? Point{float(t->dst_x), float(t->dst_y)} : Point{};
    std::free(t);
    const float k = s.scale;
    return {{origin.x + r.origin.x * k, origin.y + r.origin.y * k}, {r.size.width * k, r.size.height * k}};
}

// A client message to the root window, as the window manager takes them (EWMH, ICCCM).
void X11Window::toRoot(xcb_atom_t type, std::array<std::uint32_t, 5> data)
{
    const State &s = *m_platform.m;
    xcb_client_message_event_t e{};
    e.response_type = XCB_CLIENT_MESSAGE;
    e.format = 32;
    e.window = m_window;
    e.type = type;
    std::copy(data.begin(), data.end(), e.data.data32);
    xcb_send_event(s.connection, 0, s.screen->root,
                   XCB_EVENT_MASK_SUBSTRUCTURE_REDIRECT | XCB_EVENT_MASK_SUBSTRUCTURE_NOTIFY,
                   reinterpret_cast<const char *>(&e));
    xcb_flush(s.connection);
}

void X11Window::moveResize(std::optional<ResizeEdge> edge)
{
    const State &s = *m_platform.m;
    // (The press's implicit grab released: the manager takes the pointer.)
    xcb_ungrab_pointer(s.connection, XCB_CURRENT_TIME);
    toRoot(s.netWmMoveResize, {std::uint32_t(std::int32_t(s.pressRootX)), std::uint32_t(std::int32_t(s.pressRootY)),
                               moveResizeDirection(edge), s.pressButton, 1});
}

void X11Window::minimize()
{
    toRoot(m_platform.m->wmChangeState, {3, 0, 0, 0, 0}); // (IconicState)
}

void X11Window::setMaximized(bool maximized)
{
    const State &s = *m_platform.m;
    toRoot(s.netWmState, {maximized ? 1u : 0u, s.netWmStateMaxVert, s.netWmStateMaxHorz, 1, 0});
}

void X11Window::stateChanged()
{
    const State &s = *m_platform.m;
    xcb_get_property_reply_t *r = xcb_get_property_reply(
            s.connection, xcb_get_property(s.connection, 0, m_window, s.netWmState, XCB_ATOM_ATOM, 0, 64), nullptr);
    std::vector<xcb_atom_t> atoms;
    if (r && r->format == 32) {
        const auto *a = static_cast<const xcb_atom_t *>(xcb_get_property_value(r));
        atoms.assign(a, a + xcb_get_property_value_length(r) / 4);
    }
    std::free(r);
    const auto has = [&](xcb_atom_t a) { return std::find(atoms.begin(), atoms.end(), a) != atoms.end(); };
    const bool maximized = has(s.netWmStateMaxVert) && has(s.netWmStateMaxHorz);
    if (maximized == m_maximized)
        return;
    m_maximized = maximized;
    if (m_callbacks.resized)
        m_callbacks.resized();
}

void X11Window::requestFrame()
{
    m_wantFrame = true;
    if (!m_exposed || m_drawPosted)
        return;
    m_drawPosted = true;
    // (No vertical blank to wait for: frames at most every 16 ms.)
    const auto since = std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now() - m_lastFrame);
    const auto delay = std::max(std::chrono::milliseconds(0), std::chrono::milliseconds(16) - since);
    X11Window *self = this;
    State *s = m_platform.m.get();
    m_platform.m->loop->postDelayed(delay, [s, self] {
        if (!s->alive(self))
            return;
        self->m_drawPosted = false;
        self->drawNow();
    });
}

void X11Window::drawNow()
{
    if (!m_wantFrame || !m_exposed)
        return;
    m_wantFrame = false;
    m_lastFrame = Clock::now();
    if (m_callbacks.frame)
        m_callbacks.frame();
}

void X11Window::present(const Scene &scene, Atlas &atlas)
{
    const State &s = *m_platform.m;
    const int w = m_width;
    const int h = m_height;
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, white());
    m_pixels.resize(std::size_t(w) * std::size_t(h));
    copyToArgb8888(m_target, m_pixels.data(), w * 4);
    // Put in bands that fit a request (its length is counted in 4-byte units).
    const std::size_t maxBytes = std::size_t(xcb_get_maximum_request_length(s.connection)) * 4 - 64;
    const int rows = std::max(1, int(maxBytes / (std::size_t(w) * 4)));
    for (int y = 0; y < h; y += rows) {
        const int n = std::min(rows, h - y);
        xcb_put_image(s.connection, XCB_IMAGE_FORMAT_Z_PIXMAP, m_window, m_gc, std::uint16_t(w), std::uint16_t(n), 0,
                      std::int16_t(y), 0, s.screen->root_depth, std::uint32_t(std::size_t(n) * std::size_t(w) * 4),
                      reinterpret_cast<const std::uint8_t *>(m_pixels.data() + std::size_t(y) * std::size_t(w)));
    }
    xcb_flush(s.connection);
    ++m_platform.m_frames;
}

void X11Window::exposed()
{
    m_exposed = true;
    m_wantFrame = true;
    requestFrame();
}

void X11Window::configured(int width, int height)
{
    if (width == m_width && height == m_height)
        return;
    m_width = width;
    m_height = height;
    const float scale = m_platform.m->scale;
    m_size = {float(width) / scale, float(height) / scale};
    if (m_callbacks.resized)
        m_callbacks.resized();
    requestFrame();
}

void X11Window::close()
{
    m_closed = true;
    if (m_callbacks.closed)
        m_callbacks.closed();
}

} // namespace brulion::atrament::x11
