#include "x11/x11clipboard.h"

#include "x11/xcbatoms.h"

#include "freedesktop/xkbinput.h"

#include <poll.h>

#include <algorithm>
#include <cstdlib>
#include <cstring>

namespace brulion::atrament::x11 {

using freedesktop::utf16FromUtf8;
using freedesktop::utf8FromUtf16;

void Selections::attach(xcb_connection_t *connection, xcb_window_t root)
{
    m_c = connection;
    m_window = xcb_generate_id(m_c);
    // (Its property's changes: INCR's pieces come as new values.)
    const std::uint32_t mask = XCB_EVENT_MASK_PROPERTY_CHANGE;
    xcb_create_window(m_c, XCB_COPY_FROM_PARENT, m_window, root, 0, 0, 1, 1, 0, XCB_WINDOW_CLASS_INPUT_ONLY,
                      XCB_COPY_FROM_PARENT, XCB_CW_EVENT_MASK, &mask);
    m_selections[0] = internAtom(m_c, "CLIPBOARD");
    m_selections[1] = XCB_ATOM_PRIMARY;
    m_targets = internAtom(m_c, "TARGETS");
    m_utf8 = internAtom(m_c, "UTF8_STRING");
    m_textPlainUtf8 = internAtom(m_c, "text/plain;charset=utf-8");
    m_property = internAtom(m_c, "ATRAMENT_SELECTION");
    m_incr = internAtom(m_c, "INCR");
    m_piece = std::size_t(xcb_get_setup(m_c)->maximum_request_length) * 4 - 64;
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
    switch (eventType(e)) {
    case XCB_SELECTION_REQUEST: answer(*reinterpret_cast<const xcb_selection_request_event_t *>(e)); return true;
    case XCB_SELECTION_CLEAR:
        if (const auto i = indexOf(reinterpret_cast<const xcb_selection_clear_event_t *>(e)->selection))
            m_own[*i].reset(); // (another client took it)
        return true;
    case XCB_PROPERTY_NOTIFY: {
        // A requestor took a piece of a large copy (the next is given), or the window's own
        // property outside a paste (nothing to do).
        // (Other windows' are the platform's too: a requestor's is not one of its own.)
        const auto &p = *reinterpret_cast<const xcb_property_notify_event_t *>(e);
        givePiece(p);
        return p.window == m_window;
    }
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
            giveText(r.requestor, property, r.target, utf8FromUtf16(*own));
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

void Selections::giveText(xcb_window_t requestor, xcb_atom_t property, xcb_atom_t target, std::string text)
{
    if (text.size() <= m_piece) {
        xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, requestor, property, target, 8, std::uint32_t(text.size()),
                            text.data());
        return;
    }
    // Too large for one request: INCR — its size now, the pieces as the requestor takes them (it
    // deletes each; its property's changes are this process's to follow).
    const std::uint32_t mask = XCB_EVENT_MASK_PROPERTY_CHANGE;
    xcb_change_window_attributes(m_c, requestor, XCB_CW_EVENT_MASK, &mask);
    const std::uint32_t size = std::uint32_t(text.size());
    xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, requestor, property, m_incr, 32, 1, &size);
    std::erase_if(m_transfers, [&](const Transfer &t) { return t.requestor == requestor && t.property == property; });
    m_transfers.push_back({requestor, property, target, std::move(text), 0});
}

void Selections::givePiece(const xcb_property_notify_event_t &e)
{
    if (e.state != XCB_PROPERTY_DELETE)
        return;
    const auto t = std::find_if(m_transfers.begin(), m_transfers.end(), [&](const Transfer &x) {
        return x.requestor == e.window && x.property == e.atom;
    });
    if (t == m_transfers.end())
        return;
    // The next piece; the empty one after the last ends it.
    const std::size_t n = std::min(m_piece, t->bytes.size() - t->sent);
    xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, t->requestor, t->property, t->target, 8, std::uint32_t(n),
                        t->bytes.data() + t->sent);
    xcb_flush(m_c);
    t->sent += n;
    if (n == 0)
        m_transfers.erase(t);
}

std::optional<std::u16string> Selections::read(Which which, std::chrono::milliseconds timeout,
                                               std::deque<xcb_generic_event_t *> &deferred)
{
    if (const std::optional<std::u16string> &own = m_own[std::size_t(which)])
        return own; // (ours: the server would ask this very loop to send it)
    xcb_convert_selection(m_c, m_window, m_selections[std::size_t(which)], m_utf8, m_property, XCB_CURRENT_TIME);
    xcb_flush(m_c);
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    xcb_generic_event_t *notified = await(
            [this](const xcb_generic_event_t *e) {
                return eventType(e) == XCB_SELECTION_NOTIFY
                        && reinterpret_cast<const xcb_selection_notify_event_t *>(e)->requestor == m_window;
            },
            deadline, deferred);
    const bool converted = notified && reinterpret_cast<xcb_selection_notify_event_t *>(notified)->property;
    std::free(notified);
    if (!converted)
        return std::nullopt;
    std::optional<Value> value = take();
    if (value && value->type == m_incr)
        value = Value{m_utf8, 8, takePieces(deadline, deferred).value_or(std::string())}; // (taking it asked for the first piece)
    if (!value || value->format != 8)
        return std::nullopt;
    return utf16FromUtf8(value->bytes);
}

xcb_generic_event_t *Selections::await(const std::function<bool(const xcb_generic_event_t *)> &match,
                                       std::chrono::steady_clock::time_point deadline,
                                       std::deque<xcb_generic_event_t *> &deferred)
{
    for (;;) {
        while (xcb_generic_event_t *e = xcb_poll_for_event(m_c)) {
            if (match(e))
                return e;
            if (handle(e))
                std::free(e);
            else
                deferred.push_back(e); // (the loop's, after)
        }
        const auto left =
                std::chrono::duration_cast<std::chrono::milliseconds>(deadline - std::chrono::steady_clock::now());
        if (left.count() <= 0 || xcb_connection_has_error(m_c))
            return nullptr;
        pollfd p{xcb_get_file_descriptor(m_c), POLLIN, 0};
        poll(&p, 1, int(left.count()));
    }
}

std::optional<Selections::Value> Selections::take()
{
    xcb_get_property_reply_t *r = xcb_get_property_reply(
            m_c, xcb_get_property(m_c, 1, m_window, m_property, XCB_ATOM_ANY, 0, 1 << 22), nullptr);
    std::optional<Value> value;
    if (r && r->type != XCB_ATOM_NONE)
        value = Value{r->type, r->format,
                      std::string(static_cast<const char *>(xcb_get_property_value(r)),
                                  std::size_t(xcb_get_property_value_length(r)))};
    std::free(r);
    return value;
}

std::optional<std::string> Selections::takePieces(std::chrono::steady_clock::time_point deadline,
                                                  std::deque<xcb_generic_event_t *> &deferred)
{
    std::string bytes;
    for (;;) {
        xcb_generic_event_t *piece = await(
                [this](const xcb_generic_event_t *e) {
                    const auto *p = reinterpret_cast<const xcb_property_notify_event_t *>(e);
                    return eventType(e) == XCB_PROPERTY_NOTIFY && p->window == m_window && p->atom == m_property
                            && p->state == XCB_PROPERTY_NEW_VALUE;
                },
                deadline, deferred);
        if (!piece)
            return std::nullopt;
        std::free(piece);
        const std::optional<Value> value = take();
        if (!value || value->bytes.empty())
            return bytes; // (the empty piece: the end)
        bytes += value->bytes;
    }
}

} // namespace brulion::atrament::x11
