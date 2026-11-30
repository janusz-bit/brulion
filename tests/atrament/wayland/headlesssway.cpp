#include "headlesssway.h"

#include "input-method-unstable-v2-client-protocol.h"
#include "virtual-keyboard-unstable-v1-client-protocol.h"
#include "wlr-screencopy-unstable-v1-client-protocol.h"
#include "wlr-virtual-pointer-unstable-v1-client-protocol.h"

#include <wayland-client.h>
#include <xkbcommon/xkbcommon.h>

#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStandardPaths>
#include <QTest>

#include <sys/mman.h>
#include <sys/prctl.h>
#include <unistd.h>

#include <csignal>
#include <cstring>

using namespace Qt::StringLiterals;

namespace brulion::atrament::wayland::test {

// --- HeadlessSway ---------------------------------------------------------------------------------

bool HeadlessSway::available()
{
    return !QStandardPaths::findExecutable(u"sway"_s).isEmpty();
}

// (A short folder: a Unix socket's path has room for 107 bytes.)
HeadlessSway::HeadlessSway() : m_runtime(u"/tmp/atrament-sway-XXXXXX"_s) { }

HeadlessSway::~HeadlessSway()
{
    m_process.terminate();
    if (!m_process.waitForFinished(5000))
        m_process.kill();
    m_process.waitForFinished(2000);
}

namespace {

// The compositor's configuration: one output, windows without borders; false: not written.
bool writeConfig(const QString &path, int width, int height, double scale)
{
    QFile file(path);
    return file.open(QIODevice::WriteOnly)
           && file.write(u"output HEADLESS-1 resolution %1x%2 position 0 0 scale %3\n"
                         "default_border none\ndefault_floating_border none\nfocus_follows_mouse no\n"_s.arg(width)
                                 .arg(height)
                                 .arg(scale)
                                 .toUtf8())
                      > 0;
}

// Headless (no outputs nor input devices of the machine's), in its own runtime folder.
QProcessEnvironment swayEnvironment(const QString &runtime)
{
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    for (const QString &name : {u"WAYLAND_DISPLAY"_s, u"DISPLAY"_s, u"SWAYSOCK"_s, u"I3SOCK"_s})
        env.remove(name);
    env.insert(u"XDG_RUNTIME_DIR"_s, runtime);
    env.insert(u"WLR_BACKENDS"_s, u"headless"_s);
    env.insert(u"WLR_RENDERER"_s, u"pixman"_s);
    env.insert(u"WLR_LIBINPUT_NO_DEVICES"_s, u"1"_s);
    return env;
}

// The socket the compositor made in `runtime` (wayland-N, not its lock), or empty.
QByteArray socketIn(const QString &runtime)
{
    const QStringList sockets = QDir(runtime).entryList({u"wayland-*"_s}, QDir::System);
    for (const QString &s : sockets)
        if (!s.endsWith(u".lock"))
            return QDir(runtime).filePath(s).toLocal8Bit();
    return {};
}

} // namespace

bool HeadlessSway::start(int width, int height, double scale)
{
    const QString config = m_runtime.filePath(u"sway.conf"_s);
    if (!m_runtime.isValid() || !available() || !writeConfig(config, width, height, scale))
        return false;
    m_process.setProcessEnvironment(swayEnvironment(m_runtime.path()));
    m_process.setProcessChannelMode(QProcess::MergedChannels);
    // (Gone with the test, even when it crashes: no compositor left behind.)
    m_process.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGTERM); });
    m_process.start(QStandardPaths::findExecutable(u"sway"_s), {u"-c"_s, config});
    if (!m_process.waitForStarted())
        return false;
    QElapsedTimer t;
    t.start();
    while (m_socket.isEmpty() && t.elapsed() < 15000 && m_process.state() == QProcess::Running) {
        QTest::qWait(20);
        m_socket = socketIn(m_runtime.path());
    }
    return !m_socket.isEmpty();
}

std::optional<QByteArray> HeadlessSway::swaymsg(const QStringList &arguments)
{
    const QStringList ipc = QDir(m_runtime.path()).entryList({u"sway-ipc.*.sock"_s}, QDir::System);
    if (ipc.isEmpty())
        return std::nullopt;
    QProcess p;
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert(u"SWAYSOCK"_s, m_runtime.filePath(ipc.constFirst()));
    p.setProcessEnvironment(env);
    p.start(QStandardPaths::findExecutable(u"swaymsg"_s), arguments);
    if (!p.waitForFinished(10000) || p.exitCode() != 0)
        return std::nullopt;
    return p.readAllStandardOutput();
}

bool HeadlessSway::command(const QString &command)
{
    return swaymsg({command}).has_value();
}

namespace {

// The rectangle of the first window with `appId` in sway's tree (get_tree's JSON), depth first.
std::optional<QRect> rectOf(const QJsonObject &node, const QString &appId)
{
    if (node.value(u"app_id"_s).toString() == appId) {
        const QJsonObject r = node.value(u"rect"_s).toObject();
        return QRect(r.value(u"x"_s).toInt(), r.value(u"y"_s).toInt(), r.value(u"width"_s).toInt(),
                     r.value(u"height"_s).toInt());
    }
    for (const QString &children : {u"nodes"_s, u"floating_nodes"_s})
        for (const QJsonValue &child : node.value(children).toArray())
            if (std::optional<QRect> found = rectOf(child.toObject(), appId))
                return found;
    return std::nullopt;
}

} // namespace

std::optional<QRect> HeadlessSway::windowRect(const QString &appId)
{
    const std::optional<QByteArray> tree = swaymsg({u"-t"_s, u"get_tree"_s});
    return tree ? rectOf(QJsonDocument::fromJson(*tree).object(), appId) : std::nullopt;
}

QByteArray HeadlessSway::log()
{
    return m_process.readAll();
}

// --- VirtualSeat ----------------------------------------------------------------------------------

struct VirtualSeat::State {
    wl_display *display = nullptr;
    wl_registry *registry = nullptr;
    wl_seat *seat = nullptr;
    zwlr_virtual_pointer_manager_v1 *pointerManager = nullptr;
    zwp_virtual_keyboard_manager_v1 *keyboardManager = nullptr;
    zwp_input_method_manager_v2 *imManager = nullptr;
    zwlr_screencopy_manager_v1 *screencopy = nullptr;
    wl_shm *shm = nullptr;
    wl_output *output = nullptr;
    zwlr_virtual_pointer_v1 *pointer = nullptr;
    zwp_virtual_keyboard_v1 *keyboard = nullptr;
    zwp_input_method_v2 *im = nullptr;
    xkb_context *xkb = nullptr;
    xkb_keymap *keymap = nullptr;
    xkb_state *state = nullptr;
    int width = 0;
    int height = 0;
    // The input method's state, as its events build it (applied at `done`).
    struct Im {
        bool active = false;
        QString surrounding;
        int cursor = 0;
        int anchor = 0;
    } pending, current;
    int done = 0;
    QElapsedTimer clock;

    std::uint32_t now() const { return std::uint32_t(clock.elapsed()); }
};

namespace {

using State = VirtualSeat::State;

// The globals the seat's user binds (the first of each), at version 1.
template<class T>
struct Want {
    const wl_interface *interface;
    T *State::*slot;
};
template<class T>
bool bindIf(State &s, wl_registry *registry, std::uint32_t name, const char *interface, const Want<T> &want)
{
    if (std::strcmp(interface, want.interface->name) != 0 || s.*want.slot)
        return false;
    s.*want.slot = static_cast<T *>(wl_registry_bind(registry, name, want.interface, 1));
    return true;
}
void global(void *data, wl_registry *registry, std::uint32_t name, const char *interface, std::uint32_t)
{
    auto &s = *static_cast<State *>(data);
    bindIf(s, registry, name, interface, Want<wl_seat>{&wl_seat_interface, &State::seat})
            || bindIf(s, registry, name, interface,
                      Want<zwlr_virtual_pointer_manager_v1>{&zwlr_virtual_pointer_manager_v1_interface,
                                                            &State::pointerManager})
            || bindIf(s, registry, name, interface,
                      Want<zwp_virtual_keyboard_manager_v1>{&zwp_virtual_keyboard_manager_v1_interface,
                                                            &State::keyboardManager})
            || bindIf(s, registry, name, interface,
                      Want<zwlr_screencopy_manager_v1>{&zwlr_screencopy_manager_v1_interface, &State::screencopy})
            || bindIf(s, registry, name, interface, Want<wl_shm>{&wl_shm_interface, &State::shm})
            || bindIf(s, registry, name, interface, Want<wl_output>{&wl_output_interface, &State::output})
            || bindIf(s, registry, name, interface,
                      Want<zwp_input_method_manager_v2>{&zwp_input_method_manager_v2_interface, &State::imManager});
}
void globalRemove(void *, wl_registry *, std::uint32_t) { }
const wl_registry_listener kRegistry{global, globalRemove};

void imActivate(void *data, zwp_input_method_v2 *)
{
    // (activate resets the state: what follows describes the newly enabled text input.)
    auto &s = *static_cast<State *>(data);
    s.pending = {};
    s.pending.active = true;
}
void imDeactivate(void *data, zwp_input_method_v2 *)
{
    static_cast<State *>(data)->pending.active = false;
}
void imSurrounding(void *data, zwp_input_method_v2 *, const char *text, std::uint32_t cursor, std::uint32_t anchor)
{
    auto &s = *static_cast<State *>(data);
    s.pending.surrounding = QString::fromUtf8(text);
    s.pending.cursor = int(cursor);
    s.pending.anchor = int(anchor);
}
void imCause(void *, zwp_input_method_v2 *, std::uint32_t) { }
void imContentType(void *, zwp_input_method_v2 *, std::uint32_t, std::uint32_t) { }
void imDone(void *data, zwp_input_method_v2 *)
{
    auto &s = *static_cast<State *>(data);
    s.current = s.pending;
    ++s.done;
}
void imUnavailable(void *data, zwp_input_method_v2 *)
{
    static_cast<State *>(data)->current.active = false;
}
const zwp_input_method_v2_listener kIm{imActivate,    imDeactivate, imSurrounding, imCause,
                                       imContentType, imDone,       imUnavailable};

} // namespace

VirtualSeat::VirtualSeat(const QByteArray &socket, int width, int height, bool inputMethod)
    : m(std::make_unique<State>())
{
    m->clock.start();
    m->width = width;
    m->height = height;
    m->display = wl_display_connect(socket.constData());
    if (!m->display)
        return;
    m->registry = wl_display_get_registry(m->display);
    wl_registry_add_listener(m->registry, &kRegistry, m.get());
    wl_display_roundtrip(m->display);
    if (!m->seat || !m->pointerManager || !m->keyboardManager)
        return;
    m->pointer = zwlr_virtual_pointer_manager_v1_create_virtual_pointer(m->pointerManager, m->seat);
    m->keyboard = zwp_virtual_keyboard_manager_v1_create_virtual_keyboard(m->keyboardManager, m->seat);
    if (m->imManager && inputMethod) {
        m->im = zwp_input_method_manager_v2_get_input_method(m->imManager, m->seat);
        zwp_input_method_v2_add_listener(m->im, &kIm, m.get());
    }
    m->xkb = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
    setLayout("us");
    sync();
}

VirtualSeat::~VirtualSeat()
{
    if (!m->display)
        return;
    if (m->im)
        zwp_input_method_v2_destroy(m->im);
    if (m->keyboard)
        zwp_virtual_keyboard_v1_destroy(m->keyboard);
    if (m->pointer)
        zwlr_virtual_pointer_v1_destroy(m->pointer);
    if (m->state)
        xkb_state_unref(m->state);
    if (m->keymap)
        xkb_keymap_unref(m->keymap);
    if (m->xkb)
        xkb_context_unref(m->xkb);
    // (The globals bound, then the registry: proxies left would be the test's leaks under valgrind.)
    for (void *global : {static_cast<void *>(m->seat), static_cast<void *>(m->pointerManager),
                         static_cast<void *>(m->keyboardManager), static_cast<void *>(m->imManager),
                         static_cast<void *>(m->screencopy), static_cast<void *>(m->shm),
                         static_cast<void *>(m->output), static_cast<void *>(m->registry)})
        if (global)
            wl_proxy_destroy(static_cast<wl_proxy *>(global));
    wl_display_roundtrip(m->display);
    wl_display_disconnect(m->display);
}

bool VirtualSeat::ok() const
{
    return m->display && m->pointer && m->keyboard && m->keymap;
}

void VirtualSeat::sync()
{
    wl_display_roundtrip(m->display);
}

void VirtualSeat::moveTo(QPointF at)
{
    zwlr_virtual_pointer_v1_motion_absolute(m->pointer, m->now(), std::uint32_t(at.x()), std::uint32_t(at.y()),
                                            std::uint32_t(m->width), std::uint32_t(m->height));
    zwlr_virtual_pointer_v1_frame(m->pointer);
    sync();
}

void VirtualSeat::button(std::uint32_t code, bool pressed)
{
    zwlr_virtual_pointer_v1_button(m->pointer, m->now(), code,
                                   pressed ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED);
    zwlr_virtual_pointer_v1_frame(m->pointer);
    sync();
}

void VirtualSeat::click(QPointF at, std::uint32_t code)
{
    moveTo(at);
    button(code, true);
    button(code, false);
}

void VirtualSeat::scroll(double dy)
{
    zwlr_virtual_pointer_v1_axis(m->pointer, m->now(), WL_POINTER_AXIS_VERTICAL_SCROLL, wl_fixed_from_double(dy));
    zwlr_virtual_pointer_v1_frame(m->pointer);
    sync();
}

bool VirtualSeat::setLayout(const char *layout, const char *options)
{
    const xkb_rule_names names{nullptr, nullptr, layout, nullptr, options};
    xkb_keymap *keymap = xkb_keymap_new_from_names(m->xkb, &names, XKB_KEYMAP_COMPILE_NO_FLAGS);
    if (!keymap)
        return false;
    if (m->state)
        xkb_state_unref(m->state);
    if (m->keymap)
        xkb_keymap_unref(m->keymap);
    m->keymap = keymap;
    m->state = xkb_state_new(keymap);
    char *text = xkb_keymap_get_as_string(keymap, XKB_KEYMAP_FORMAT_TEXT_V1);
    const std::size_t size = std::strlen(text) + 1;
    const int fd = memfd_create("virtual-keymap", MFD_CLOEXEC);
    const bool written = fd >= 0 && write(fd, text, size) == ssize_t(size);
    std::free(text);
    if (written)
        zwp_virtual_keyboard_v1_keymap(m->keyboard, WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, std::uint32_t(size));
    if (fd >= 0)
        close(fd);
    sync();
    return written;
}

void VirtualSeat::key(std::uint32_t evdev, bool pressed)
{
    zwp_virtual_keyboard_v1_key(m->keyboard, m->now(), evdev,
                                pressed ? WL_KEYBOARD_KEY_STATE_PRESSED : WL_KEYBOARD_KEY_STATE_RELEASED);
    xkb_state_update_key(m->state, evdev + 8, pressed ? XKB_KEY_DOWN : XKB_KEY_UP);
    zwp_virtual_keyboard_v1_modifiers(m->keyboard, xkb_state_serialize_mods(m->state, XKB_STATE_MODS_DEPRESSED),
                                      xkb_state_serialize_mods(m->state, XKB_STATE_MODS_LATCHED),
                                      xkb_state_serialize_mods(m->state, XKB_STATE_MODS_LOCKED),
                                      xkb_state_serialize_layout(m->state, XKB_STATE_LAYOUT_EFFECTIVE));
    sync();
}

void VirtualSeat::tap(std::uint32_t evdev)
{
    key(evdev, true);
    key(evdev, false);
}

void VirtualSeat::chord(std::uint32_t modifier, std::uint32_t evdev)
{
    key(modifier, true);
    tap(evdev);
    key(modifier, false);
}

bool VirtualSeat::imActive() const
{
    return m->current.active;
}
QString VirtualSeat::surroundingText() const
{
    return m->current.surrounding;
}
int VirtualSeat::surroundingCursor() const
{
    return m->current.cursor;
}
int VirtualSeat::surroundingAnchor() const
{
    return m->current.anchor;
}
int VirtualSeat::imDone() const
{
    return m->done;
}

namespace {

// A copy of the output in progress: the buffer the compositor asks for, then ready or failed.
struct Capture {
    std::uint32_t format = 0;
    int width = 0;
    int height = 0;
    int stride = 0;
    bool yInvert = false;
    bool offered = false;
    bool done = false;
    bool failed = false;
};
const zwlr_screencopy_frame_v1_listener kFrame{
        [](void *data, zwlr_screencopy_frame_v1 *, std::uint32_t format, std::uint32_t w, std::uint32_t h,
           std::uint32_t stride) {
            auto &c = *static_cast<Capture *>(data);
            c = {format, int(w), int(h), int(stride), false, true, false, false};
        },
        [](void *data, zwlr_screencopy_frame_v1 *, std::uint32_t flags) {
            static_cast<Capture *>(data)->yInvert = flags & ZWLR_SCREENCOPY_FRAME_V1_FLAGS_Y_INVERT;
        },
        [](void *data, zwlr_screencopy_frame_v1 *, std::uint32_t, std::uint32_t, std::uint32_t) {
            static_cast<Capture *>(data)->done = true;
        },
        [](void *data, zwlr_screencopy_frame_v1 *) { static_cast<Capture *>(data)->failed = true; },
        [](void *, zwlr_screencopy_frame_v1 *, std::uint32_t, std::uint32_t, std::uint32_t, std::uint32_t) {},
        [](void *, zwlr_screencopy_frame_v1 *, std::uint32_t, std::uint32_t, std::uint32_t) {},
        [](void *, zwlr_screencopy_frame_v1 *) {},
};

} // namespace

namespace {

// A wl_shm buffer of `bytes` in a memfd, mapped; empty when it could not be made.
struct ShmBuffer {
    wl_buffer *buffer = nullptr;
    void *data = MAP_FAILED;
    std::size_t bytes = 0;
    ShmBuffer(wl_shm *shm, const Capture &c) : bytes(std::size_t(c.stride) * std::size_t(c.height))
    {
        const int fd = memfd_create("screencopy", MFD_CLOEXEC);
        if (fd >= 0 && ftruncate(fd, off_t(bytes)) == 0)
            data = mmap(nullptr, bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        if (data != MAP_FAILED) {
            wl_shm_pool *pool = wl_shm_create_pool(shm, fd, std::int32_t(bytes));
            buffer = wl_shm_pool_create_buffer(pool, 0, c.width, c.height, c.stride, c.format);
            wl_shm_pool_destroy(pool);
        }
        if (fd >= 0)
            close(fd);
    }
    ~ShmBuffer()
    {
        if (buffer)
            wl_buffer_destroy(buffer);
        if (data != MAP_FAILED)
            munmap(data, bytes);
    }
    ShmBuffer(const ShmBuffer &) = delete;
    ShmBuffer &operator=(const ShmBuffer &) = delete;
};

} // namespace

// The frame copied into a buffer of the size it asked for, once it is ready (null: it failed).
QImage copyFrame(wl_display *display, wl_shm *shm, zwlr_screencopy_frame_v1 *frame, Capture &c)
{
    const ShmBuffer buffer(shm, c);
    if (!buffer.buffer)
        return {};
    zwlr_screencopy_frame_v1_copy(frame, buffer.buffer);
    while (!c.done && !c.failed && wl_display_dispatch(display) >= 0) { }
    if (!c.done)
        return {};
    // (ARGB8888 or XRGB8888: native words 0xAARRGGBB, the alpha not used.)
    QImage image =
            QImage(static_cast<const uchar *>(buffer.data), c.width, c.height, c.stride, QImage::Format_RGB32).copy();
    if (c.yInvert)
        image.flip(Qt::Vertical);
    return image;
}

QImage VirtualSeat::screenshot()
{
    if (!m->screencopy || !m->shm || !m->output)
        return {};
    Capture c;
    zwlr_screencopy_frame_v1 *frame = zwlr_screencopy_manager_v1_capture_output(m->screencopy, 0, m->output);
    zwlr_screencopy_frame_v1_add_listener(frame, &kFrame, &c);
    sync(); // (the buffer it wants)
    QImage image = c.offered ? copyFrame(m->display, m->shm, frame, c) : QImage();
    zwlr_screencopy_frame_v1_destroy(frame);
    return image;
}

void VirtualSeat::preedit(const QString &text, int cursorBegin, int cursorEnd)
{
    zwp_input_method_v2_set_preedit_string(m->im, text.toUtf8().constData(), cursorBegin, cursorEnd);
}

void VirtualSeat::commitString(const QString &text)
{
    zwp_input_method_v2_commit_string(m->im, text.toUtf8().constData());
}

void VirtualSeat::deleteSurrounding(int beforeBytes, int afterBytes)
{
    zwp_input_method_v2_delete_surrounding_text(m->im, std::uint32_t(beforeBytes), std::uint32_t(afterBytes));
}

void VirtualSeat::commitIm()
{
    zwp_input_method_v2_commit(m->im, std::uint32_t(m->done));
    sync();
}

} // namespace brulion::atrament::wayland::test
