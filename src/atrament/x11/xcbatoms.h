#pragma once
// What the X11 platform's parts share of xcb: an atom by its name, an event's type.
#include <xcb/xcb.h>

#include <cstdint>
#include <cstdlib>
#include <string_view>

namespace brulion::atrament::x11 {

// The atom named (interned: made when the server has none); XCB_ATOM_NONE without an answer.
inline xcb_atom_t internAtom(xcb_connection_t *c, std::string_view name)
{
    xcb_intern_atom_reply_t *r =
            xcb_intern_atom_reply(c, xcb_intern_atom(c, 0, std::uint16_t(name.size()), name.data()), nullptr);
    const xcb_atom_t a = r ? r->atom : XCB_ATOM_NONE;
    std::free(r);
    return a;
}

// An event's type (a sent one's bit cleared).
inline std::uint8_t eventType(const xcb_generic_event_t *e)
{
    return e->response_type & 0x7f;
}

} // namespace brulion::atrament::x11
