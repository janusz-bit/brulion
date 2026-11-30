#include "wayland/waylandplatform.h"

#include "cursor-shape-v1-client-protocol.h"
#include "fractional-scale-v1-client-protocol.h"
#include "raster/raster.h"
#include "text-input-unstable-v3-client-protocol.h"
#include "viewporter-client-protocol.h"
#include "wayland/cursorshape.h"
#include "wayland/decorations.h"
#include "wayland/findif.h"
#include "wayland/surfacescale.h"
#include "wayland/waylandclipboard.h"
#include "xdg-decoration-unstable-v1-client-protocol.h"
#if defined(ATRAMENT_WAYLAND_WEBGPU)
#include "gpu/webgpurenderer.h"
#endif
#include "freedesktop/xkbinput.h"
#include "wayland/waylandtextinput.h"
#include "xdg-shell-client-protocol.h"

#include <wayland-client.h>

#include <fcntl.h>
#include <poll.h>
#include <sys/eventfd.h>
#include <sys/mman.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <mutex>
#include <vector>

namespace brulion::atrament::wayland {

using namespace freedesktop;

namespace {

using Clock = std::chrono::steady_clock;

} // namespace

// --- the window ---------------------------------------------------------------------------------

class WaylandWindow final : public PlatformWindow {
public:
    WaylandWindow(WaylandPlatform &platform, const WindowOptions &options);
    ~WaylandWindow() override;

    Size contentSize() const override { return m_size; }
    float scaleFactor() const override { return m_scale.factor(); }
    Point mousePosition() const override;
    Modifiers modifiers() const override;
    bool isActive() const override { return m_active; }
    void requestFrame() override;
    void present(const Scene &scene, Atlas &atlas) override;
    void setCursor(CursorStyle cursor) override;
    void inputStateChanged() override;
    Decorations decorations() const override;
    void startMove() override;
    void startResize(ResizeEdge edge) override;
    void minimize() override { xdg_toplevel_set_minimized(m_toplevel); }
    void setMaximized(bool maximized) override
    {
        maximized ? xdg_toplevel_set_maximized(m_toplevel) : xdg_toplevel_unset_maximized(m_toplevel);
    }
    bool isMaximized() const override { return m_states.maximized; }
    CursorStyle cursor() const { return m_cursor; }
    void setTitle(std::u16string_view title) override
    {
        xdg_toplevel_set_title(m_toplevel, utf8FromUtf16(title).c_str());
    }

    wl_surface *surface() const { return m_surface; }
    // The scale the compositor prefers for this surface changed (a fraction, or a whole one from
    // wl_surface 6 or the outputs it is on): the next frame is drawn at it.
    void setScale(SurfaceScale scale);
    // An output's scale changed: a window on it without a scale of the compositor's own follows.
    void outputsChanged();
    void send(const PlatformInput &input)
    {
        if (m_callbacks.input)
            m_callbacks.input(input);
    }
    void setActive(bool active)
    {
        m_active = active; // (the router tells each keyboard enter and leave once)
        if (m_callbacks.activeChanged)
            m_callbacks.activeChanged(active);
    }
    void drawNow();
    bool closed() const { return m_closed; }

private:
    struct Buffer {
        wl_buffer *buffer = nullptr;
        std::uint32_t *data = nullptr;
        std::size_t bytes = 0;
        int width = 0;
        int height = 0;
        bool busy = false;
    };
    Buffer *freeBuffer(int width, int height);
    std::unique_ptr<Buffer> newBuffer(int width, int height);
    void destroyBuffer(Buffer &b);

    // The configure's size, states and frame taken; whether the view's layout changes.
    bool applyConfigure();
    static void configureSurface(void *data, xdg_surface *surface, std::uint32_t serial);
    static void configureToplevel(void *data, xdg_toplevel *, std::int32_t width, std::int32_t height, wl_array *);
    static void closeToplevel(void *data, xdg_toplevel *);
    static void frameDone(void *data, wl_callback *callback, std::uint32_t);
    static void bufferReleased(void *data, wl_buffer *buffer);

    WaylandPlatform &m_platform;
    wl_surface *m_surface = nullptr;
    xdg_surface *m_xdgSurface = nullptr;
    xdg_toplevel *m_toplevel = nullptr;
    wl_callback *m_frameCallback = nullptr;
    Size m_size;
    Size m_pending;
    SurfaceScale m_scale;
    wp_viewport *m_viewport = nullptr;
    wp_fractional_scale_v1 *m_fractional = nullptr;
    bool m_preferredScale = false;      // wl_surface 6's preferred_buffer_scale came
    std::vector<wl_output *> m_outputs; // the outputs it is on (wl_surface.enter / leave)
    bool m_configured = false;
    bool m_wantFrame = false;
    bool m_active = false;
    bool m_closed = false;
    zxdg_toplevel_decoration_v1 *m_decoration = nullptr;
    std::optional<std::uint32_t> m_decorationMode, m_pendingDecorationMode;
    ToplevelStates m_states, m_pendingStates;
    Size m_windowed; // the size it has when neither maximized, full-screen nor tiled: a 0 × 0 configure's
    CursorStyle m_cursor = CursorStyle::Arrow;
    std::vector<std::unique_ptr<Buffer>> m_buffers;
    RasterRenderer m_renderer;
    RasterTarget m_target;
#if defined(ATRAMENT_WAYLAND_WEBGPU)
    bool presentWithGpu(const Scene &scene, Atlas &atlas, int width, int height);
    void makeGpuSurface();
    std::unique_ptr<WebGpuSurface> m_gpu;
    bool m_gpuTried = false;
#endif
};

// --- the platform's state ----------------------------------------------------------------------

struct WaylandPlatform::Globals {
    wl_display *display = nullptr;
    wl_registry *registry = nullptr;
    wl_compositor *compositor = nullptr;
    wl_shm *shm = nullptr;
    wl_seat *seat = nullptr;
    xdg_wm_base *wm = nullptr;
    wl_pointer *pointer = nullptr;
    wl_keyboard *keyboard = nullptr;
    wl_touch *touch = nullptr;
    zwp_text_input_manager_v3 *textInputs = nullptr;
    zxdg_decoration_manager_v1 *decorationManager = nullptr;
    std::uint32_t pressSerial = 0; // the latest button press (an interactive move or resize names it)
    TextInputV3 textInput;
    wl_data_device_manager *dataManager = nullptr;
    Clipboard clipboard;
    std::uint32_t inputSerial = 0; // the latest key, button or keyboard enter (a copy names it)
    wp_fractional_scale_manager_v1 *fractionalScales = nullptr;
    wp_viewporter *viewporter = nullptr;
    struct Output {
        wl_output *output = nullptr;
        std::uint32_t name = 0;
        std::int32_t scale = 1;
    };
    std::vector<Output> outputs;
    Output *outputOf(wl_output *output)
    {
        return findIf(outputs, [output](const Output &o) { return o.output == output; });
    }
    wp_cursor_shape_manager_v1 *cursorShapes = nullptr;
    wp_cursor_shape_device_v1 *cursorDevice = nullptr;
    std::uint32_t enterSerial = 0; // the pointer's last enter (a cursor is set for it)
    std::optional<std::uint32_t> cursorShown;
    std::uint32_t attached = 0; // the seat's capabilities taken
    int wake = -1;
    bool lost = false;
#if defined(ATRAMENT_WAYLAND_WEBGPU)
    std::unique_ptr<WebGpuDevice> gpu; // the windows' GPU device (made by the first one to need it)
    bool gpuTried = false;
#endif

    std::mutex mutex; // (post() from any thread)
    std::deque<std::function<void()>> posted;
    struct Timer {
        Clock::time_point due;
        std::function<void()> task;
    };
    std::map<TimerId, Timer> timers;
    TimerId nextTimer = 1;

    std::vector<WaylandWindow *> windows;
    // The largest scale of these outputs (1 when none): a window's on a compositor that says
    // nothing else.
    std::int32_t scaleOf(const std::vector<wl_output *> &on) const
    {
        std::int32_t scale = 1;
        for (const Output &o : outputs)
            if (std::find(on.begin(), on.end(), o.output) != on.end())
                scale = std::max(scale, o.scale);
        return scale;
    }
    InputRouter input;

    TimerId schedule(std::chrono::milliseconds delay, std::function<void()> task)
    {
        const TimerId id = nextTimer++;
        timers.emplace(id, Timer{Clock::now() + delay, std::move(task)});
        return id;
    }
    WaylandWindow *windowOf(wl_surface *surface) const
    {
        WaylandWindow *const *w = findIf(windows, [surface](WaylandWindow *x) { return x->surface() == surface; });
        return w ? *w : nullptr;
    }
    // The pointer's cursor over a window of ours: its shape by name, or none (hidden); what was
    // asked for is kept for the tests (nothing without the protocol: the compositor's cursor).
    void showCursor(CursorStyle style)
    {
        const std::uint32_t shape = cursorShapeOf(style);
        if (shape == 0) {
            wl_pointer_set_cursor(pointer, enterSerial, nullptr, 0, 0);
            cursorShown = 0;
        } else if (cursorDevice) {
            wp_cursor_shape_device_v1_set_shape(cursorDevice, enterSerial, shape);
            cursorShown = shape;
        }
    }
    bool alive(const WaylandWindow *w) const { return std::find(windows.begin(), windows.end(), w) != windows.end(); }
};

namespace {

using Globals = WaylandPlatform::Globals;

// The registry: the globals step 1 uses.
void registryGlobal(void *data, wl_registry *registry, std::uint32_t name, const char *interface,
                    std::uint32_t version);
void registryRemove(void *data, wl_registry *, std::uint32_t name)
{
    auto &g = *static_cast<Globals *>(data);
    const auto it = std::find_if(g.outputs.begin(), g.outputs.end(),
                                 [name](const Globals::Output &o) { return o.name == name; });
    if (it == g.outputs.end())
        return;
    wl_output_destroy(it->output);
    g.outputs.erase(it);
}
const wl_registry_listener kRegistry{registryGlobal, registryRemove};

void wmPing(void *, xdg_wm_base *wm, std::uint32_t serial)
{
    xdg_wm_base_pong(wm, serial);
}
const xdg_wm_base_listener kWm{wmPing};

// An output's scale (wl_output 2), its windows told once its description is done.
void outputScale(void *data, wl_output *output, std::int32_t factor)
{
    if (Globals::Output *o = static_cast<Globals *>(data)->outputOf(output))
        o->scale = factor;
}
void outputDone(void *data, wl_output *)
{
    for (WaylandWindow *w : static_cast<Globals *>(data)->windows)
        w->outputsChanged();
}
void outputGeometry(void *, wl_output *, std::int32_t, std::int32_t, std::int32_t, std::int32_t, std::int32_t,
                    const char *, const char *, std::int32_t)
{ }
void outputMode(void *, wl_output *, std::uint32_t, std::int32_t, std::int32_t, std::int32_t) { }
void outputText(void *, wl_output *, const char *) { }
const wl_output_listener kOutput{outputGeometry, outputMode, outputDone, outputScale, outputText, outputText};

// --- the pointer and the keyboard: their arguments into the router
Point pointOf(wl_fixed_t x, wl_fixed_t y)
{
    return {float(wl_fixed_to_double(x)), float(wl_fixed_to_double(y))};
}
void pointerEnter(void *data, wl_pointer *, std::uint32_t serial, wl_surface *surface, wl_fixed_t x, wl_fixed_t y)
{
    auto &g = *static_cast<Globals *>(data);
    WaylandWindow *w = g.windowOf(surface);
    g.enterSerial = serial;
    g.input.pointerEnter(w, pointOf(x, y));
    if (w)
        g.showCursor(w->cursor());
}
void pointerLeave(void *data, wl_pointer *, std::uint32_t, wl_surface *)
{
    static_cast<Globals *>(data)->input.pointerLeave();
}
void pointerMotion(void *data, wl_pointer *, std::uint32_t, wl_fixed_t x, wl_fixed_t y)
{
    static_cast<Globals *>(data)->input.pointerMotion(pointOf(x, y));
}
// The router, the latest input's serial noted (a copy names it).
InputRouter &inputAt(void *data, std::uint32_t serial)
{
    auto &g = *static_cast<Globals *>(data);
    g.inputSerial = serial;
    return g.input;
}
void pointerButton(void *data, wl_pointer *, std::uint32_t serial, std::uint32_t, std::uint32_t code,
                   std::uint32_t state)
{
    const bool pressed = state == WL_POINTER_BUTTON_STATE_PRESSED;
    if (pressed)
        static_cast<Globals *>(data)->pressSerial = serial;
    inputAt(data, serial).pointerButton(code, pressed);
}
void pointerAxis(void *data, wl_pointer *, std::uint32_t, std::uint32_t axis, wl_fixed_t value)
{
    static_cast<Globals *>(data)->input.pointerAxis(int(axis), wl_fixed_to_double(value));
}
void pointerFrame(void *, wl_pointer *) { }
void pointerSource(void *, wl_pointer *, std::uint32_t) { }
void pointerStop(void *, wl_pointer *, std::uint32_t, std::uint32_t) { }
void pointerDiscrete(void *, wl_pointer *, std::uint32_t, std::int32_t) { }
void pointerValue120(void *, wl_pointer *, std::uint32_t, std::int32_t) { }
void pointerDirection(void *, wl_pointer *, std::uint32_t, std::uint32_t) { }
void pointerWarp(void *, wl_pointer *, wl_fixed_t, wl_fixed_t) { }
// (Every event of the newest wl_pointer: a seat bound at version 5 sends only the first nine.)
const wl_pointer_listener kPointer{pointerEnter,    pointerLeave,    pointerMotion,    pointerButton,
                                   pointerAxis,     pointerFrame,    pointerSource,    pointerStop,
                                   pointerDiscrete, pointerValue120, pointerDirection, pointerWarp};

void keyboardKeymap(void *data, wl_keyboard *, std::uint32_t format, std::int32_t fd, std::uint32_t size)
{
    // (XKB text v1, ending with a NUL the size counts; any other format maps nothing.)
    void *map = mmap(nullptr, size * std::uint32_t(format == WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1), PROT_READ, MAP_PRIVATE,
                     fd, 0);
    close(fd);
    if (map == MAP_FAILED)
        return;
    static_cast<Globals *>(data)->input.setKeymap(
            {static_cast<const char *>(map), std::strlen(static_cast<const char *>(map))});
    munmap(map, size);
}
void keyboardEnter(void *data, wl_keyboard *, std::uint32_t serial, wl_surface *surface, wl_array *)
{
    auto &g = *static_cast<Globals *>(data);
    g.inputSerial = serial;
    g.input.keyboardEnter(g.windowOf(surface));
}
void keyboardLeave(void *data, wl_keyboard *, std::uint32_t, wl_surface *)
{
    static_cast<Globals *>(data)->input.keyboardLeave();
}
void keyboardKey(void *data, wl_keyboard *, std::uint32_t serial, std::uint32_t, std::uint32_t key, std::uint32_t state)
{
    inputAt(data, serial).key(key, state == WL_KEYBOARD_KEY_STATE_PRESSED);
}
void keyboardModifiers(void *data, wl_keyboard *, std::uint32_t, std::uint32_t depressed, std::uint32_t latched,
                       std::uint32_t locked, std::uint32_t group)
{
    static_cast<Globals *>(data)->input.modifiers(depressed, latched, locked, group);
}
void keyboardRepeat(void *data, wl_keyboard *, std::int32_t rate, std::int32_t delay)
{
    static_cast<Globals *>(data)->input.repeatInfo(rate, delay);
}
const wl_keyboard_listener kKeyboard{keyboardKeymap, keyboardEnter,     keyboardLeave,
                                     keyboardKey,    keyboardModifiers, keyboardRepeat};

// The seat's pointer and keyboard, once each (a seat without them: none).
void attachPointer(Globals &g, wl_seat *seat, bool added)
{
    if (!added)
        return;
    g.pointer = wl_seat_get_pointer(seat);
    wl_pointer_add_listener(g.pointer, &kPointer, &g);
    if (g.cursorShapes)
        g.cursorDevice = wp_cursor_shape_manager_v1_get_pointer(g.cursorShapes, g.pointer);
}
// The touch screen: its first finger into the router (a frame's events are applied as they come).
void touchDown(void *data, wl_touch *, std::uint32_t serial, std::uint32_t, wl_surface *surface, std::int32_t id,
               wl_fixed_t x, wl_fixed_t y)
{
    auto &g = *static_cast<Globals *>(data);
    g.pressSerial = serial;
    inputAt(data, serial).touchDown(g.windowOf(surface), id, pointOf(x, y));
}
void touchUp(void *data, wl_touch *, std::uint32_t serial, std::uint32_t, std::int32_t id)
{
    inputAt(data, serial).touchUp(id);
}
void touchMotion(void *data, wl_touch *, std::uint32_t, std::int32_t id, wl_fixed_t x, wl_fixed_t y)
{
    static_cast<Globals *>(data)->input.touchMotion(id, pointOf(x, y));
}
void touchFrame(void *, wl_touch *) { }
void touchCancel(void *data, wl_touch *)
{
    static_cast<Globals *>(data)->input.touchCancel();
}
void touchShape(void *, wl_touch *, std::int32_t, wl_fixed_t, wl_fixed_t) { }
void touchOrientation(void *, wl_touch *, std::int32_t, wl_fixed_t) { }
const wl_touch_listener kTouch{touchDown, touchUp, touchMotion, touchFrame, touchCancel, touchShape, touchOrientation};

void attachTouch(Globals &g, wl_seat *seat, bool added)
{
    if (!added)
        return;
    g.touch = wl_seat_get_touch(seat);
    wl_touch_add_listener(g.touch, &kTouch, &g);
}

void attachKeyboard(Globals &g, wl_seat *seat, bool added)
{
    if (!added)
        return;
    g.keyboard = wl_seat_get_keyboard(seat);
    wl_keyboard_add_listener(g.keyboard, &kKeyboard, &g);
}
void seatCapabilities(void *data, wl_seat *seat, std::uint32_t caps)
{
    auto &g = *static_cast<Globals *>(data);
    const std::uint32_t added = caps & ~g.attached;
    g.attached |= caps;
    attachPointer(g, seat, added & WL_SEAT_CAPABILITY_POINTER);
    attachKeyboard(g, seat, added & WL_SEAT_CAPABILITY_KEYBOARD);
    attachTouch(g, seat, added & WL_SEAT_CAPABILITY_TOUCH);
}
void seatName(void *, wl_seat *, const char *) { }
const wl_seat_listener kSeat{seatCapabilities, seatName};

// A global bound at the newest version this code knows (or the compositor's, if older).
template<class T>
T *bindGlobal(wl_registry *registry, std::uint32_t name, const wl_interface &interface, std::uint32_t version,
              std::uint32_t newest)
{
    return static_cast<T *>(wl_registry_bind(registry, name, &interface, std::min(version, newest)));
}

// The globals the platform uses, each with how it is bound (one at most of each, the seat's first).
struct Binder {
    const wl_interface *interface;
    void (*bind)(Globals &g, wl_registry *registry, std::uint32_t name, std::uint32_t version);
};
const Binder kBinders[] = {
        {&wl_compositor_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.compositor = bindGlobal<wl_compositor>(r, n, wl_compositor_interface, v, 6);
         }},
        {&wl_shm_interface, [](Globals &g, wl_registry *r, std::uint32_t n,
                               std::uint32_t v) { g.shm = bindGlobal<wl_shm>(r, n, wl_shm_interface, v, 1); }},
        {&xdg_wm_base_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.wm = bindGlobal<xdg_wm_base>(r, n, xdg_wm_base_interface, v, 2);
             xdg_wm_base_add_listener(g.wm, &kWm, &g);
         }},
        {&wp_fractional_scale_manager_v1_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.fractionalScales =
                     bindGlobal<wp_fractional_scale_manager_v1>(r, n, wp_fractional_scale_manager_v1_interface, v, 1);
         }},
        {&wp_viewporter_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.viewporter = bindGlobal<wp_viewporter>(r, n, wp_viewporter_interface, v, 1);
         }},
        {&wl_output_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             auto *output = bindGlobal<wl_output>(r, n, wl_output_interface, v, 2);
             g.outputs.push_back({output, n, 1});
             wl_output_add_listener(output, &kOutput, &g);
         }},
        {&wp_cursor_shape_manager_v1_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.cursorShapes = bindGlobal<wp_cursor_shape_manager_v1>(r, n, wp_cursor_shape_manager_v1_interface, v, 1);
         }},
        {&zxdg_decoration_manager_v1_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.decorationManager =
                     bindGlobal<zxdg_decoration_manager_v1>(r, n, zxdg_decoration_manager_v1_interface, v, 1);
         }},
        {&zwp_text_input_manager_v3_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.textInputs = bindGlobal<zwp_text_input_manager_v3>(r, n, zwp_text_input_manager_v3_interface, v, 1);
         }},
        {&wl_data_device_manager_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             g.dataManager = bindGlobal<wl_data_device_manager>(r, n, wl_data_device_manager_interface, v, 3);
         }},
        {&wl_seat_interface,
         [](Globals &g, wl_registry *r, std::uint32_t n, std::uint32_t v) {
             if (g.seat)
                 return;
             g.seat = bindGlobal<wl_seat>(r, n, wl_seat_interface, v, 5);
             wl_seat_add_listener(g.seat, &kSeat, &g);
         }},
};

void registryGlobal(void *data, wl_registry *registry, std::uint32_t name, const char *interface, std::uint32_t version)
{
    for (const Binder &b : kBinders)
        if (std::strcmp(interface, b.interface->name) == 0)
            return b.bind(*static_cast<Globals *>(data), registry, name, version);
}

} // namespace

// --- WaylandPlatform ------------------------------------------------------------------------------

WaylandPlatform::WaylandPlatform() : m_globals(std::make_unique<Globals>()) { }

std::unique_ptr<WaylandPlatform> WaylandPlatform::connect(const char *name)
{
    wl_display *display = wl_display_connect(name);
    if (!display)
        return nullptr;
    std::unique_ptr<WaylandPlatform> p(new WaylandPlatform);
    Globals &g = *p->m_globals;
    g.display = display;
    g.wake = eventfd(0, EFD_CLOEXEC | EFD_NONBLOCK);
    g.input.send = [](InputRouter::Target t, const PlatformInput &e) { static_cast<WaylandWindow *>(t)->send(e); };
    g.input.activate = [](InputRouter::Target t, bool active) { static_cast<WaylandWindow *>(t)->setActive(active); };
    g.input.schedule = [&g](std::chrono::milliseconds delay, std::function<void()> task) {
        return g.schedule(delay, std::move(task));
    };
    g.input.cancel = [&g](TimerId id) { g.timers.erase(id); };
    g.registry = wl_display_get_registry(display);
    wl_registry_add_listener(g.registry, &kRegistry, &g);
    wl_display_roundtrip(display);
    wl_display_roundtrip(display); // (the seat's capabilities, the keymap)
    g.clipboard.attach(display, g.dataManager, g.seat);
    g.textInput.windowOf = [&g](wl_surface *surface) -> TextInputV3::Target { return g.windowOf(surface); };
    g.textInput.handlerOf = [](TextInputV3::Target t) -> InputHandler * {
        const auto &callbacks = static_cast<WaylandWindow *>(t)->callbacks();
        return callbacks.inputHandler ? callbacks.inputHandler() : nullptr;
    };
    g.textInput.requestFrame = [](TextInputV3::Target t) { static_cast<WaylandWindow *>(t)->requestFrame(); };
    g.textInput.attach(display, g.textInputs, g.seat);
    if (!g.compositor || !g.shm || !g.wm)
        return nullptr;
    return p;
}

namespace {

// A protocol object destroyed if it was made.
template<class T>
void release(T *object, void (*destroy)(T *))
{
    if (object)
        destroy(object);
}

} // namespace

WaylandPlatform::~WaylandPlatform()
{
    Globals &g = *m_globals;
    release(g.cursorDevice, wp_cursor_shape_device_v1_destroy);
    release(g.cursorShapes, wp_cursor_shape_manager_v1_destroy);
    release(g.pointer, wl_pointer_destroy);
    release(g.keyboard, wl_keyboard_destroy);
    release(g.touch, wl_touch_destroy);
    g.clipboard.detach();
    g.textInput.detach();
    release(g.textInputs, zwp_text_input_manager_v3_destroy);
    release(g.decorationManager, zxdg_decoration_manager_v1_destroy);
    release(g.dataManager, wl_data_device_manager_destroy);
    release(g.seat, wl_seat_destroy);
    release(g.wm, xdg_wm_base_destroy);
    for (const Globals::Output &o : g.outputs)
        wl_output_destroy(o.output);
    release(g.viewporter, wp_viewporter_destroy);
    release(g.fractionalScales, wp_fractional_scale_manager_v1_destroy);
    release(g.shm, wl_shm_destroy);
    release(g.compositor, wl_compositor_destroy);
    release(g.registry, wl_registry_destroy);
    close(g.wake);
    wl_display_disconnect(g.display);
}

std::unique_ptr<PlatformWindow> WaylandPlatform::openWindow(const WindowOptions &options)
{
    return std::make_unique<WaylandWindow>(*this, options);
}

void WaylandPlatform::post(std::function<void()> task)
{
    {
        const std::lock_guard lock(m_globals->mutex);
        m_globals->posted.push_back(std::move(task));
    }
    const std::uint64_t one = 1;
    (void)!write(m_globals->wake, &one, sizeof one);
}

TimerId WaylandPlatform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    return m_globals->schedule(delay, std::move(task));
}

void WaylandPlatform::cancel(TimerId timer)
{
    m_globals->timers.erase(timer);
}

std::chrono::milliseconds WaylandPlatform::untilNextTimer(std::chrono::milliseconds most) const
{
    std::chrono::milliseconds wait = most;
    const auto now = Clock::now();
    for (const auto &[id, t] : m_globals->timers)
        wait = std::min(wait, std::max(std::chrono::milliseconds(0),
                                       std::chrono::ceil<std::chrono::milliseconds>(t.due - now)));
    return wait;
}

void WaylandPlatform::runDue()
{
    Globals &g = *m_globals;
    std::deque<std::function<void()>> tasks;
    {
        const std::lock_guard lock(g.mutex);
        tasks.swap(g.posted);
    }
    for (auto &task : tasks)
        task();
    const auto now = Clock::now();
    std::vector<TimerId> due;
    for (const auto &[id, t] : g.timers)
        if (t.due <= now)
            due.push_back(id);
    for (const TimerId id : due) {
        const auto it = g.timers.find(id);
        if (it == g.timers.end())
            continue; // (cancelled by one before it)
        const std::function<void()> task = std::move(it->second.task);
        g.timers.erase(it);
        task();
    }
}

bool WaylandPlatform::round(std::chrono::milliseconds wait)
{
    Globals &g = *m_globals;
    while (wl_display_prepare_read(g.display) != 0)
        wl_display_dispatch_pending(g.display);
    wl_display_flush(g.display); // (a full socket: what is left goes in the next round)
    pollfd fds[2] = {{wl_display_get_fd(g.display), POLLIN, 0}, {g.wake, POLLIN, 0}};
    poll(fds, 2, int(untilNextTimer(wait).count()));
    readEvents(fds[0].revents);
    std::uint64_t woken = 0;
    (void)!read(g.wake, &woken, sizeof woken); // (non-blocking: posted tasks wake the poll once)
    wl_display_dispatch_pending(g.display);
    runDue();
    wl_display_flush(g.display);
    return !g.lost;
}

void WaylandPlatform::readEvents(short revents)
{
    Globals &g = *m_globals;
    if (!(revents & POLLIN)) {
        wl_display_cancel_read(g.display);
        g.lost = g.lost || (revents & (POLLERR | POLLHUP));
        return;
    }
    g.lost = g.lost || wl_display_read_events(g.display) < 0;
}

bool WaylandPlatform::runUntil(const std::function<bool()> &done, std::chrono::milliseconds timeout)
{
    const auto deadline = Clock::now() + timeout;
    while (!done()) {
        const auto left = std::chrono::ceil<std::chrono::milliseconds>(deadline - Clock::now());
        if (left.count() <= 0 || !round(std::min(left, std::chrono::milliseconds(100))))
            return done();
    }
    return true;
}

void WaylandPlatform::writeClipboard(std::u16string_view text)
{
    m_globals->clipboard.write(text, m_globals->inputSerial);
}

std::optional<std::u16string> WaylandPlatform::readClipboard()
{
    return m_globals->clipboard.read();
}

std::optional<std::uint32_t> WaylandPlatform::cursorShape() const
{
    return m_globals->cursorShown;
}

bool WaylandPlatform::inputMethodEnabled() const
{
    return m_globals->textInput.enabled();
}

bool WaylandPlatform::hasCursorShapes() const
{
    return m_globals->cursorDevice;
}

int WaylandPlatform::run()
{
    const Globals &g = *m_globals;
    return runUntil(
                   [&g] {
                       return std::none_of(g.windows.begin(), g.windows.end(),
                                           [](WaylandWindow *w) { return !w->closed(); });
                   },
                   std::chrono::hours(24 * 365))
                   ? 0
                   : 1;
}

// --- WaylandWindow --------------------------------------------------------------------------------

WaylandWindow::WaylandWindow(WaylandPlatform &platform, const WindowOptions &options)
    : m_platform(platform), m_size(options.size), m_windowed(options.size)
{
    Globals &g = *platform.m_globals;
    m_surface = wl_compositor_create_surface(g.compositor);
    m_xdgSurface = xdg_wm_base_get_xdg_surface(g.wm, m_surface);
    static const xdg_surface_listener surfaceListener{configureSurface};
    xdg_surface_add_listener(m_xdgSurface, &surfaceListener, this);
    m_toplevel = xdg_surface_get_toplevel(m_xdgSurface);
    static const xdg_toplevel_listener toplevelListener{configureToplevel, closeToplevel,
                                                        [](void *, xdg_toplevel *, std::int32_t, std::int32_t) { },
                                                        [](void *, xdg_toplevel *, wl_array *) { }};
    xdg_toplevel_add_listener(m_toplevel, &toplevelListener, this);
    // The compositor's frame where it draws one (xdg-decoration), asked for before the first commit.
    if (g.decorationManager) {
        m_decoration = zxdg_decoration_manager_v1_get_toplevel_decoration(g.decorationManager, m_toplevel);
        static const zxdg_toplevel_decoration_v1_listener decorationListener{
                [](void *data, zxdg_toplevel_decoration_v1 *, std::uint32_t mode) {
                    static_cast<WaylandWindow *>(data)->m_pendingDecorationMode = mode;
                }};
        zxdg_toplevel_decoration_v1_add_listener(m_decoration, &decorationListener, this);
        zxdg_toplevel_decoration_v1_set_mode(m_decoration, ZXDG_TOPLEVEL_DECORATION_V1_MODE_SERVER_SIDE);
    }
    xdg_toplevel_set_app_id(m_toplevel, "brulion-atrament");
    // The scale: a fraction where the compositor gives one (and a viewport shows the buffer at the
    // logical size), else wl_surface 6's preferred_buffer_scale or the outputs' it is on.
    static const wl_surface_listener surfaceEvents{[](void *data, wl_surface *, wl_output *output) {
                                                       static_cast<WaylandWindow *>(data)->m_outputs.push_back(output);
                                                       static_cast<WaylandWindow *>(data)->outputsChanged();
                                                   },
                                                   [](void *data, wl_surface *, wl_output *output) {
                                                       std::erase(static_cast<WaylandWindow *>(data)->m_outputs,
                                                                  output);
                                                       static_cast<WaylandWindow *>(data)->outputsChanged();
                                                   },
                                                   [](void *data, wl_surface *, std::int32_t factor) {
                                                       auto *w = static_cast<WaylandWindow *>(data);
                                                       w->m_preferredScale = true;
                                                       if (!w->m_fractional)
                                                           w->setScale(SurfaceScale::fromInteger(factor));
                                                   },
                                                   [](void *, wl_surface *, std::uint32_t) {}};
    wl_surface_add_listener(m_surface, &surfaceEvents, this);
    if (g.fractionalScales && g.viewporter) {
        m_viewport = wp_viewporter_get_viewport(g.viewporter, m_surface);
        m_fractional = wp_fractional_scale_manager_v1_get_fractional_scale(g.fractionalScales, m_surface);
        static const wp_fractional_scale_v1_listener fractionEvents{
                [](void *data, wp_fractional_scale_v1 *, std::uint32_t per120) {
                    static_cast<WaylandWindow *>(data)->setScale(SurfaceScale::fromFraction(per120));
                }};
        wp_fractional_scale_v1_add_listener(m_fractional, &fractionEvents, this);
    }
    setTitle(options.title);
    wl_surface_commit(m_surface); // (no buffer: asks for the first configure)
    g.windows.push_back(this);
}

WaylandWindow::~WaylandWindow()
{
    Globals &g = *m_platform.m_globals;
    std::erase(g.windows, this);
    g.input.forget(this);
    g.textInput.forget(this);
    if (m_frameCallback)
        wl_callback_destroy(m_frameCallback);
    for (auto &b : m_buffers)
        destroyBuffer(*b);
    release(m_fractional, wp_fractional_scale_v1_destroy);
    release(m_viewport, wp_viewport_destroy);
    release(m_decoration, zxdg_toplevel_decoration_v1_destroy);
    xdg_toplevel_destroy(m_toplevel);
    xdg_surface_destroy(m_xdgSurface);
    wl_surface_destroy(m_surface);
    wl_display_flush(g.display);
}

Point WaylandWindow::mousePosition() const
{
    return m_platform.m_globals->input.pointer();
}

Modifiers WaylandWindow::modifiers() const
{
    return m_platform.m_globals->input.currentModifiers();
}

void WaylandWindow::setCursor(CursorStyle cursor)
{
    m_cursor = cursor;
    Globals &g = *m_platform.m_globals;
    if (g.input.pointerTarget() == this)
        g.showCursor(cursor);
}

void WaylandWindow::setScale(SurfaceScale scale)
{
    if (scale == m_scale)
        return;
    m_scale = scale;
    if (m_callbacks.resized)
        m_callbacks.resized();
    requestFrame();
}

void WaylandWindow::outputsChanged()
{
    if (!m_fractional && !m_preferredScale)
        setScale(SurfaceScale::fromInteger(m_platform.m_globals->scaleOf(m_outputs)));
}

void WaylandWindow::inputStateChanged()
{
    m_platform.m_globals->textInput.update(this);
}

PlatformWindow::Decorations WaylandWindow::decorations() const
{
    return decorationsOf(m_platform.m_globals->decorationManager, m_decorationMode);
}

void WaylandWindow::startMove()
{
    const Globals &g = *m_platform.m_globals;
    if (g.seat)
        xdg_toplevel_move(m_toplevel, g.seat, g.pressSerial);
}

void WaylandWindow::startResize(ResizeEdge edge)
{
    const Globals &g = *m_platform.m_globals;
    if (g.seat)
        xdg_toplevel_resize(m_toplevel, g.seat, g.pressSerial, resizeEdgeCode(edge));
}

void WaylandWindow::requestFrame()
{
    m_wantFrame = true;
    if (!m_configured || m_frameCallback)
        return; // (configure or the frame callback draws it)
    WaylandWindow *self = this;
    Globals *g = m_platform.m_globals.get();
    m_platform.post([g, self] {
        if (g->alive(self))
            self->drawNow();
    });
}

void WaylandWindow::drawNow()
{
    if (!m_wantFrame || !m_configured)
        return;
    m_wantFrame = false;
    if (m_callbacks.frame)
        m_callbacks.frame();
}

#if defined(ATRAMENT_WAYLAND_WEBGPU)
// The window's WebGPU surface, when BRULION_ATRAMENT_RENDERER=gpu asks for it (the platform's
// device made by the first window); none: one line on stderr, the CPU renderer draws.
void WaylandWindow::makeGpuSurface()
{
    const char *renderer = std::getenv("BRULION_ATRAMENT_RENDERER");
    if (!renderer || std::strcmp(renderer, "gpu") != 0)
        return;
    WaylandPlatform::Globals &g = *m_platform.m_globals;
    std::string error;
    if (!g.gpuTried) {
        g.gpuTried = true;
        g.gpu = WebGpuDevice::create(&error);
    }
    if (g.gpu)
        m_gpu = WebGpuSurface::create(*g.gpu, NativeSurface{NativeSurface::Wayland{g.display, m_surface}}, &error);
    if (!m_gpu)
        std::fprintf(stderr, "atrament: the CPU renderer draws (no GPU renderer: %s)\n", error.c_str());
}

// The GPU renderer, when asked for (BRULION_ATRAMENT_RENDERER=gpu): a WebGPU surface on this
// window's wl_surface, made once; whatever fails (no adapter, none that presents here, a lost
// surface it cannot get back), the CPU renderer draws from then on.
bool WaylandWindow::presentWithGpu(const Scene &scene, Atlas &atlas, int width, int height)
{
    if (!m_gpuTried) {
        m_gpuTried = true;
        makeGpuSurface();
    }
    if (!m_gpu)
        return false;
    // The frame callback goes with the commit the GPU's present makes.
    if (!m_frameCallback) {
        m_frameCallback = wl_surface_frame(m_surface);
        static const wl_callback_listener frameListener{frameDone};
        wl_callback_add_listener(m_frameCallback, &frameListener, this);
    }
    if (!m_gpu->present(scene, atlas, width, height, white())) {
        // (Outdated or lost: configured again at the next frame; the CPU draws this one.)
        return false;
    }
    ++m_platform.m_frames;
    ++m_platform.m_gpuFrames;
    return true;
}
#endif

void WaylandWindow::present(const Scene &scene, Atlas &atlas)
{
    const BufferGeometry geometry = bufferGeometry(m_size, m_scale);
    const int w = geometry.width;
    const int h = geometry.height;
    // (The surface's scale, committed with the frame either renderer presents.)
    if (geometry.viewport)
        wp_viewport_set_destination(m_viewport, geometry.logicalWidth, geometry.logicalHeight);
    else
        wl_surface_set_buffer_scale(m_surface, geometry.bufferScale);
#if defined(ATRAMENT_WAYLAND_WEBGPU)
    if (presentWithGpu(scene, atlas, w, h))
        return;
#endif
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, white());
    Buffer *b = freeBuffer(w, h);
    if (!b)
        return;
    copyToArgb8888(m_target, b->data, w * 4);
    b->busy = true;
    wl_surface_attach(m_surface, b->buffer, 0, 0);
    wl_surface_damage_buffer(m_surface, 0, 0, w, h);
    if (!m_frameCallback) {
        m_frameCallback = wl_surface_frame(m_surface);
        static const wl_callback_listener frameListener{frameDone};
        wl_callback_add_listener(m_frameCallback, &frameListener, this);
    }
    wl_surface_commit(m_surface);
    ++m_platform.m_frames;
    m_platform.m_lastBuffer = b->data;
    m_platform.m_lastStride = w * 4;
}

WaylandWindow::Buffer *WaylandWindow::freeBuffer(int width, int height)
{
    for (auto &b : m_buffers) {
        if (b->busy)
            continue;
        if (b->width == width && b->height == height)
            return b.get();
        destroyBuffer(*b);
    }
    std::erase_if(m_buffers, [](const std::unique_ptr<Buffer> &b) { return !b->buffer; });
    std::unique_ptr<Buffer> b = newBuffer(width, height);
    if (!b)
        return nullptr;
    m_buffers.push_back(std::move(b));
    return m_buffers.back().get();
}

std::unique_ptr<WaylandWindow::Buffer> WaylandWindow::newBuffer(int width, int height)
{
    auto b = std::make_unique<Buffer>();
    b->width = width;
    b->height = height;
    b->bytes = std::size_t(width) * std::size_t(height) * 4;
    const int fd = memfd_create("atrament-buffer", MFD_CLOEXEC);
    void *data = fd >= 0 && ftruncate(fd, off_t(b->bytes)) == 0
                         ? mmap(nullptr, b->bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0)
                         : MAP_FAILED;
    if (data == MAP_FAILED) {
        close(fd);
        return nullptr;
    }
    b->data = static_cast<std::uint32_t *>(data);
    wl_shm_pool *pool = wl_shm_create_pool(m_platform.m_globals->shm, fd, std::int32_t(b->bytes));
    b->buffer = wl_shm_pool_create_buffer(pool, 0, width, height, width * 4, WL_SHM_FORMAT_ARGB8888);
    wl_shm_pool_destroy(pool);
    close(fd);
    static const wl_buffer_listener bufferListener{bufferReleased};
    wl_buffer_add_listener(b->buffer, &bufferListener, b.get());
    ++m_platform.m_buffersMade;
    return b;
}

void WaylandWindow::destroyBuffer(Buffer &b)
{
    if (b.buffer)
        wl_buffer_destroy(b.buffer);
    if (b.data)
        munmap(b.data, b.bytes);
    b.buffer = nullptr;
    b.data = nullptr;
}

bool WaylandWindow::applyConfigure()
{
    const bool framed = m_pendingDecorationMode != m_decorationMode || m_pendingStates != m_states;
    m_decorationMode = m_pendingDecorationMode;
    m_states = m_pendingStates;
    // A configure of 0 × 0 leaves the size to the window: its own (restored, its windowed size).
    const bool given = m_pending.width > 0 && m_pending.height > 0;
    if (given && !(m_states.maximized || m_states.fullscreen || m_states.tiled))
        m_windowed = m_pending;
    const Size size = given ? m_pending : m_windowed;
    const bool sized = size != m_size;
    m_size = size;
    return sized || framed; // (a frame drawn or not, maximized: the view's layout too)
}

void WaylandWindow::configureSurface(void *data, xdg_surface *surface, std::uint32_t serial)
{
    auto *w = static_cast<WaylandWindow *>(data);
    xdg_surface_ack_configure(surface, serial);
    const bool resized = w->applyConfigure();
    w->m_configured = true;
    if (resized && w->m_callbacks.resized)
        w->m_callbacks.resized();
    w->m_wantFrame = true;
    w->drawNow();
}

void WaylandWindow::configureToplevel(void *data, xdg_toplevel *, std::int32_t width, std::int32_t height,
                                      wl_array *states)
{
    auto *w = static_cast<WaylandWindow *>(data);
    w->m_pending = {float(width), float(height)};
    w->m_pendingStates =
            toplevelStates(static_cast<const std::uint32_t *>(states->data), states->size / sizeof(std::uint32_t));
}

void WaylandWindow::closeToplevel(void *data, xdg_toplevel *)
{
    auto *w = static_cast<WaylandWindow *>(data);
    w->m_closed = true;
    if (w->m_callbacks.closed)
        w->m_callbacks.closed();
}

void WaylandWindow::frameDone(void *data, wl_callback *callback, std::uint32_t)
{
    auto *w = static_cast<WaylandWindow *>(data);
    wl_callback_destroy(callback);
    w->m_frameCallback = nullptr;
    w->drawNow();
}

void WaylandWindow::bufferReleased(void *data, wl_buffer *)
{
    static_cast<Buffer *>(data)->busy = false;
}

} // namespace brulion::atrament::wayland
