#include "freedesktop/ibus.h"

#include "freedesktop/sessionbus.h"

#include <algorithm>
#include <cstring>
#include <map>

namespace brulion::atrament::freedesktop {

// --- the pure parts --------------------------------------------------------------------------------

namespace {

int leadLength(unsigned char lead)
{
    return lead < 0x80 ? 1 : lead < 0xe0 ? 2 : lead < 0xf0 ? 3 : 4;
}

} // namespace

int bytesOfChars(std::string_view utf8, int chars)
{
    std::size_t at = 0;
    for (int c = 0; c < chars && at < utf8.size(); ++c)
        at += std::size_t(leadLength(static_cast<unsigned char>(utf8[at])));
    return int(std::min(at, utf8.size()));
}

int charsOfBytes(std::string_view utf8, int bytes)
{
    int chars = 0;
    for (std::size_t at = 0; at < utf8.size() && int(at) < bytes;
         at += std::size_t(leadLength(static_cast<unsigned char>(utf8[at]))))
        ++chars;
    return chars;
}

ImeEvents commitEvents(std::string_view text)
{
    ImeEvents e;
    e.commit = std::string(text);
    return e;
}

ImeEvents preeditEvents(std::string_view text, std::uint32_t cursorChars, bool visible)
{
    ImeEvents e;
    if (!visible || text.empty())
        return e; // (an empty done: the preedit ends)
    e.preedit = std::string(text);
    e.preeditCursorBegin = e.preeditCursorEnd = bytesOfChars(text, int(cursorChars));
    return e;
}

ImeEvents deletionEvents(std::int32_t offsetChars, std::uint32_t chars, std::string_view surrounding, int cursorBytes)
{
    // Characters from `offset` (negative: before the caret) on: the bytes before and after it.
    const int cursorChars = charsOfBytes(surrounding, cursorBytes);
    const int from = std::clamp(cursorChars + offsetChars, 0, cursorChars);
    const int to = std::max(cursorChars, from + int(chars));
    ImeEvents e;
    e.deleteBefore = std::uint32_t(cursorBytes - bytesOfChars(surrounding, from));
    e.deleteAfter = std::uint32_t(bytesOfChars(surrounding, to) - cursorBytes);
    return e;
}

std::uint32_t ibusState(std::uint16_t xState, bool released)
{
    return (xState & 0xff) | (released ? 1u << 30 : 0u);
}

// --- the context -----------------------------------------------------------------------------------

struct IbusContext::State {
    DBusConnection *bus = nullptr;
    std::string path; // the input context's object
    Surrounding surrounding;
};

namespace {

constexpr const char *kContext = "org.freedesktop.IBus.InputContext";

// An IBusText (a variant of (sa{sv}sv): its type name, attachments, the text, its attributes): the
// text.
std::string ibusTextOf(DBusMessageIter &variant)
{
    DBusMessageIter text, st;
    if (dbus_message_iter_get_arg_type(&variant) != DBUS_TYPE_VARIANT)
        return {};
    dbus_message_iter_recurse(&variant, &text);
    if (dbus_message_iter_get_arg_type(&text) != DBUS_TYPE_STRUCT)
        return {};
    dbus_message_iter_recurse(&text, &st);
    dbus_message_iter_next(&st); // "IBusText"
    dbus_message_iter_next(&st); // attachments
    const char *s = nullptr;
    if (dbus_message_iter_get_arg_type(&st) == DBUS_TYPE_STRING)
        dbus_message_iter_get_basic(&st, &s);
    return s ? s : "";
}

// An IBusText of `text` with no attributes, for SetSurroundingText.
void appendIbusText(DBusMessageIter &it, const std::string &text)
{
    DBusMessageIter v, st, attachments, attrs, attrStruct, attrArray, attrAttach;
    dbus_message_iter_open_container(&it, DBUS_TYPE_VARIANT, "(sa{sv}sv)", &v);
    dbus_message_iter_open_container(&v, DBUS_TYPE_STRUCT, nullptr, &st);
    const char *type = "IBusText";
    dbus_message_iter_append_basic(&st, DBUS_TYPE_STRING, &type);
    dbus_message_iter_open_container(&st, DBUS_TYPE_ARRAY, "{sv}", &attachments);
    dbus_message_iter_close_container(&st, &attachments);
    const char *t = text.c_str();
    dbus_message_iter_append_basic(&st, DBUS_TYPE_STRING, &t);
    // (its attributes: an empty IBusAttrList, (sa{sv}av))
    dbus_message_iter_open_container(&st, DBUS_TYPE_VARIANT, "(sa{sv}av)", &attrs);
    dbus_message_iter_open_container(&attrs, DBUS_TYPE_STRUCT, nullptr, &attrStruct);
    const char *listType = "IBusAttrList";
    dbus_message_iter_append_basic(&attrStruct, DBUS_TYPE_STRING, &listType);
    dbus_message_iter_open_container(&attrStruct, DBUS_TYPE_ARRAY, "{sv}", &attrAttach);
    dbus_message_iter_close_container(&attrStruct, &attrAttach);
    dbus_message_iter_open_container(&attrStruct, DBUS_TYPE_ARRAY, "v", &attrArray);
    dbus_message_iter_close_container(&attrStruct, &attrArray);
    dbus_message_iter_close_container(&attrs, &attrStruct);
    dbus_message_iter_close_container(&st, &attrs);
    dbus_message_iter_close_container(&v, &st);
    dbus_message_iter_close_container(&it, &v);
}

DBusMessage *call(const IbusContext::State &s, const char *member)
{
    return dbus_message_new_method_call("org.freedesktop.portal.IBus", s.path.c_str(), kContext, member);
}

void send(const IbusContext::State &s, DBusMessage *m)
{
    dbus_connection_send(s.bus, m, nullptr);
    dbus_message_unref(m);
    dbus_connection_flush(s.bus);
}

template<class T>
T basic(DBusMessageIter &it)
{
    T v{};
    dbus_message_iter_get_basic(&it, &v);
    return v;
}

// The input context's signals, one reader each: the edits they bring (none: nullopt).
using Read = std::optional<ImeEvents> (*)(IbusContext &, DBusMessageIter &);
std::optional<ImeEvents> readCommit(IbusContext &, DBusMessageIter &it)
{
    return commitEvents(ibusTextOf(it));
}
std::optional<ImeEvents> readPreedit(IbusContext &, DBusMessageIter &it)
{
    const std::string text = ibusTextOf(it);
    dbus_message_iter_next(&it);
    const auto cursor = basic<std::uint32_t>(it);
    dbus_message_iter_next(&it);
    return preeditEvents(text, cursor, basic<dbus_bool_t>(it));
}
std::optional<ImeEvents> readHide(IbusContext &, DBusMessageIter &)
{
    return ImeEvents{}; // (an empty done: the preedit ends)
}
std::optional<ImeEvents> readDeletion(IbusContext &c, DBusMessageIter &it)
{
    const auto offset = basic<std::int32_t>(it);
    dbus_message_iter_next(&it);
    const IbusContext::State &s = c.stateForSignals();
    return deletionEvents(offset, basic<std::uint32_t>(it), s.surrounding.text, s.surrounding.cursor);
}
// A key the method gives back (it did not want it after all): the platform's own then.
std::optional<ImeEvents> readForward(IbusContext &c, DBusMessageIter &it)
{
    const auto keysym = basic<std::uint32_t>(it);
    dbus_message_iter_next(&it);
    const auto keycode = basic<std::uint32_t>(it);
    dbus_message_iter_next(&it);
    if (c.forwarded)
        c.forwarded(keysym, keycode, basic<std::uint32_t>(it));
    return std::nullopt;
}

DBusHandlerResult onSignal(DBusConnection *, DBusMessage *m, void *data)
{
    if (dbus_message_get_type(m) != DBUS_MESSAGE_TYPE_SIGNAL || !dbus_message_has_interface(m, kContext))
        return DBUS_HANDLER_RESULT_NOT_YET_HANDLED;
    static const std::map<std::string_view, Read> readers{{"CommitText", readCommit},
                                                          {"UpdatePreeditText", readPreedit},
                                                          {"HidePreeditText", readHide},
                                                          {"DeleteSurroundingText", readDeletion},
                                                          {"ForwardKeyEvent", readForward}};
    auto &c = *static_cast<IbusContext *>(data);
    const auto reader = readers.find(dbus_message_get_member(m));
    DBusMessageIter it;
    dbus_message_iter_init(m, &it);
    const std::optional<ImeEvents> events = reader != readers.end() ? reader->second(c, it) : std::nullopt;
    if (events && c.edited)
        c.edited(*events);
    return DBUS_HANDLER_RESULT_HANDLED;
}

// The portal's new input context (its object path), empty without a portal.
std::string createContext(DBusConnection *bus, const std::string &clientName)
{
    DBusMessage *m = dbus_message_new_method_call("org.freedesktop.portal.IBus", "/org/freedesktop/IBus",
                                                  "org.freedesktop.IBus.Portal", "CreateInputContext");
    const char *name = clientName.c_str();
    dbus_message_append_args(m, DBUS_TYPE_STRING, &name, DBUS_TYPE_INVALID);
    DBusMessage *r = dbus_connection_send_with_reply_and_block(bus, m, 3000, nullptr);
    dbus_message_unref(m);
    const char *path = nullptr;
    std::string out;
    if (r && dbus_message_get_args(r, nullptr, DBUS_TYPE_OBJECT_PATH, &path, DBUS_TYPE_INVALID) && path)
        out = path;
    if (r)
        dbus_message_unref(r);
    return out;
}

} // namespace

IbusContext::IbusContext() : m(std::make_unique<State>()) { }

std::unique_ptr<IbusContext> IbusContext::create(const std::string &clientName, const std::string &sessionAddress)
{
    DBusConnection *bus = openSessionBus(sessionAddress);
    if (!bus)
        return nullptr;
    dbus_connection_set_exit_on_disconnect(bus, false);
    const std::string path = createContext(bus, clientName);
    if (path.empty()) {
        dbus_connection_close(bus);
        dbus_connection_unref(bus);
        return nullptr;
    }
    std::unique_ptr<IbusContext> c(new IbusContext);
    c->m->bus = bus;
    c->m->path = path;
    const std::string rule = "type='signal',interface='" + std::string(kContext) + "',path='" + path + "'";
    dbus_bus_add_match(bus, rule.c_str(), nullptr);
    dbus_connection_add_filter(bus, onSignal, c.get(), nullptr);
    // Preedit text, focus, surrounding text (IBUS_CAP_PREEDIT_TEXT | FOCUS | SURROUNDING_TEXT).
    DBusMessage *caps = call(*c->m, "SetCapabilities");
    const std::uint32_t capabilities = 1 | 8 | 32;
    dbus_message_append_args(caps, DBUS_TYPE_UINT32, &capabilities, DBUS_TYPE_INVALID);
    send(*c->m, caps);
    return c;
}

IbusContext::~IbusContext()
{
    send(*m, call(*m, "Destroy"));
    dbus_connection_remove_filter(m->bus, onSignal, this);
    dbus_connection_close(m->bus);
    dbus_connection_unref(m->bus);
}

const IbusContext::State &IbusContext::stateForSignals() const
{
    return *m;
}

void IbusContext::focusIn()
{
    send(*m, call(*m, "FocusIn"));
}

void IbusContext::focusOut()
{
    send(*m, call(*m, "FocusOut"));
}

void IbusContext::setCursorLocation(int x, int y, int width, int height)
{
    DBusMessage *msg = call(*m, "SetCursorLocation");
    dbus_message_append_args(msg, DBUS_TYPE_INT32, &x, DBUS_TYPE_INT32, &y, DBUS_TYPE_INT32, &width, DBUS_TYPE_INT32,
                             &height, DBUS_TYPE_INVALID);
    send(*m, msg);
}

void IbusContext::setSurroundingText(const Surrounding &surrounding)
{
    m->surrounding = surrounding;
    DBusMessage *msg = call(*m, "SetSurroundingText");
    DBusMessageIter it;
    dbus_message_iter_init_append(msg, &it);
    appendIbusText(it, surrounding.text);
    const std::uint32_t cursor = std::uint32_t(charsOfBytes(surrounding.text, surrounding.cursor));
    const std::uint32_t anchor = std::uint32_t(charsOfBytes(surrounding.text, surrounding.anchor));
    dbus_message_iter_append_basic(&it, DBUS_TYPE_UINT32, &cursor);
    dbus_message_iter_append_basic(&it, DBUS_TYPE_UINT32, &anchor);
    send(*m, msg);
}

bool IbusContext::processKey(std::uint32_t keysym, std::uint32_t evdev, std::uint16_t xState, bool released,
                             std::chrono::milliseconds timeout)
{
    DBusMessage *msg = call(*m, "ProcessKeyEvent");
    const std::uint32_t state = ibusState(xState, released);
    dbus_message_append_args(msg, DBUS_TYPE_UINT32, &keysym, DBUS_TYPE_UINT32, &evdev, DBUS_TYPE_UINT32, &state,
                             DBUS_TYPE_INVALID);
    DBusMessage *r = dbus_connection_send_with_reply_and_block(m->bus, msg, int(timeout.count()), nullptr);
    dbus_message_unref(msg);
    dbus_bool_t handled = false;
    if (r) {
        dbus_message_get_args(r, nullptr, DBUS_TYPE_BOOLEAN, &handled, DBUS_TYPE_INVALID);
        dbus_message_unref(r);
    }
    dispatch(); // (the signals it sent before its answer)
    return handled;
}

int IbusContext::fd() const
{
    int fd = -1;
    dbus_connection_get_unix_fd(m->bus, &fd);
    return fd;
}

void IbusContext::dispatch()
{
    dbus_connection_read_write(m->bus, 0);
    while (dbus_connection_dispatch(m->bus) == DBUS_DISPATCH_DATA_REMAINS) { }
}

} // namespace brulion::atrament::freedesktop
