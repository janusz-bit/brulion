#include "x11/x11clipboard.h"

#include "freedesktop/xkbinput.h"

#include <poll.h>

#include <cstdlib>
#include <cstring>

namespace brulion::atrament::x11 {

using freedesktop::utf16FromUtf8;
using freedesktop::utf8FromUtf16;

namespace {

xcb_atom_t intern(xcb_connection_t *c, const char *name)
{
    xcb_intern_atom_reply_t *r =
            xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, std::uint16_t(std::strlen(name)), name), nullptr);
    const xcb_atom_t a = r ? r->atom : XCB_ATOM_NONE;
    std::free(r);
    return a;
}

std::uint8_t typeOf(const xcb_generic_event_t *e)
{
    return e->response_type & 0x7f;
}

} // namespace

void Selections::attach(xcb_connection_t *connection, xcb_window_t root)
{
    m_c = connection;
    m_window = xcb_generate_id(m_c);
    xcb_create_window(m_c, XCB_COPY_FROM_PARENT, m_window, root, 0, 0, 1, 1, 0, XCB_WINDOW_CLASS_INPUT_ONLY,
                      XCB_COPY_FROM_PARENT, 0, nullptr);
    m_selections[0] = intern(m_c, "CLIPBOARD");
    m_selections[1] = XCB_ATOM_PRIMARY;
    m_targets = intern(m_c, "TARGETS");
    m_utf8 = intern(m_c, "UTF8_STRING");
    m_textPlainUtf8 = intern(m_c, "text/plain;charset=utf-8");
    m_property = intern(m_c, "ATRAMENT_SELECTION");
}

void Selections::detach()
{
    if (m_c && m_window)
        xcb_destroy_window(m_c, m_window);
    m_window = 0;
}

std::optional<std::size_t> Selections::indexOf(xcb_atom_t selection) const
{
    for (std::size_t i = 0; i < 2; ++i)
        if (m_selections[i] == selection)
            return i;
    return std::nullopt;
}

void Selections::write(Which which, std::u16string_view text, xcb_timestamp_t time)
{
    m_own[std::size_t(which)] = std::u16string(text);
    xcb_set_selection_owner(m_c, m_window, m_selections[std::size_t(which)], time);
    xcb_flush(m_c);
}

bool Selections::handle(const xcb_generic_event_t *e)
{
    switch (typeOf(e)) {
    case XCB_SELECTION_REQUEST: answer(*reinterpret_cast<const xcb_selection_request_event_t *>(e)); return true;
    case XCB_SELECTION_CLEAR:
        if (const auto i = indexOf(reinterpret_cast<const xcb_selection_clear_event_t *>(e)->selection))
            m_own[*i].reset(); // (another client took it)
        return true;
    default: return false;
    }
}

void Selections::answer(const xcb_selection_request_event_t &r)
{
    // ICCCM: an obsolete requestor names no property; the target is it then.
    const xcb_atom_t property = r.property ? r.property : r.target;
    bool given = false;
    const std::optional<std::size_t> which = indexOf(r.selection);
    const std::optional<std::u16string> &own = which ? m_own[*which] : m_own[0];
    if (which && own) {
        if (r.target == m_targets) {
            const xcb_atom_t targets[] = {m_targets, m_utf8, m_textPlainUtf8, XCB_ATOM_STRING};
            xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, r.requestor, property, XCB_ATOM_ATOM, 32, 4, targets);
            given = true;
        } else if (r.target == m_utf8 || r.target == m_textPlainUtf8 || r.target == XCB_ATOM_STRING) {
            // (STRING is Latin-1 by ICCCM: UTF-8 given all the same, as GTK does.)
            const std::string text = utf8FromUtf16(*own);
            xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, r.requestor, property, r.target, 8,
                                std::uint32_t(text.size()), text.data());
            given = true;
        }
    }
    // (An event sent is 32 bytes; this one's struct has 24: the rest zeros, not the stack's.)
    alignas(xcb_selection_notify_event_t) char event[32] = {};
    auto &n = *reinterpret_cast<xcb_selection_notify_event_t *>(event);
    n.response_type = XCB_SELECTION_NOTIFY;
    n.time = r.time;
    n.requestor = r.requestor;
    n.selection = r.selection;
    n.target = r.target;
    n.property = given ? property : XCB_ATOM_NONE;
    xcb_send_event(m_c, 0, r.requestor, XCB_EVENT_MASK_NO_EVENT, event);
    xcb_flush(m_c);
}

std::optional<std::u16string> Selections::read(Which which, std::chrono::milliseconds timeout,
                                               std::deque<xcb_generic_event_t *> &deferred)
{
    if (const std::optional<std::u16string> &own = m_own[std::size_t(which)])
        return own; // (ours: the server would ask this very loop to send it)
    xcb_convert_selection(m_c, m_window, m_selections[std::size_t(which)], m_utf8, m_property, XCB_CURRENT_TIME);
    xcb_flush(m_c);
    const std::optional<bool> converted = awaitConversion(std::chrono::steady_clock::now() + timeout, deferred);
    return converted == true ? fetch() : std::nullopt;
}

std::optional<bool> Selections::awaitConversion(std::chrono::steady_clock::time_point deadline,
                                                std::deque<xcb_generic_event_t *> &deferred)
{
    for (;;) {
        while (xcb_generic_event_t *e = xcb_poll_for_event(m_c)) {
            const auto *n = reinterpret_cast<const xcb_selection_notify_event_t *>(e);
            if (typeOf(e) == XCB_SELECTION_NOTIFY && n->requestor == m_window) {
                const bool converted = n->property != XCB_ATOM_NONE;
                std::free(e);
                return converted;
            }
            if (handle(e))
                std::free(e);
            else
                deferred.push_back(e); // (the loop's, after)
        }
        const auto left =
                std::chrono::duration_cast<std::chrono::milliseconds>(deadline - std::chrono::steady_clock::now());
        if (left.count() <= 0 || xcb_connection_has_error(m_c))
            return std::nullopt;
        pollfd p{xcb_get_file_descriptor(m_c), POLLIN, 0};
        poll(&p, 1, int(left.count()));
    }
}

std::optional<std::u16string> Selections::fetch()
{
    xcb_get_property_reply_t *r = xcb_get_property_reply(
            m_c, xcb_get_property(m_c, 1, m_window, m_property, XCB_ATOM_ANY, 0, 1 << 22), nullptr);
    std::optional<std::u16string> text;
    if (r && r->format == 8)
        text = utf16FromUtf8(
                {static_cast<const char *>(xcb_get_property_value(r)), std::size_t(xcb_get_property_value_length(r))});
    std::free(r);
    return text;
}

} // namespace brulion::atrament::x11
