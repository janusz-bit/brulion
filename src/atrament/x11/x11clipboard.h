#pragma once
// The clipboard on X11 (docs/ATRAMENT.md "M4: X11"): the CLIPBOARD selection, as ICCCM has it — a
// copy owns the selection (on a window of its own) and answers each request for its text
// (TARGETS, UTF8_STRING, text/plain;charset=utf-8, STRING), until another client takes it; a paste
// asks the owner to convert it into a property of that window and reads it, the server's other
// events kept for the loop meanwhile. Text above what one request holds (INCR) is not taken.
#include <xcb/xcb.h>

#include <chrono>
#include <cstdint>
#include <deque>
#include <optional>
#include <string>
#include <string_view>

namespace brulion::atrament::x11 {

class Selections {
public:
    // The clipboard (CLIPBOARD: copy and paste) or the primary selection (PRIMARY: what is selected,
    // pasted by the middle button).
    enum class Which : std::uint8_t { Clipboard, Primary };

    // A window of its own on `root` (never shown), and the atoms named.
    void attach(xcb_connection_t *connection, xcb_window_t root);
    void detach();

    // Owns the clipboard with `text` (`time`: the event that asked for it, or CurrentTime).
    void write(Which which, std::u16string_view text, xcb_timestamp_t time);
    // The clipboard's text: this process's own while it owns it, else the owner's, read within
    // `timeout`; nullopt when nobody owns it or it has no text. Events that come meanwhile are
    // appended to `deferred` (the loop dispatches them after).
    std::optional<std::u16string> read(Which which, std::chrono::milliseconds timeout,
                                       std::deque<xcb_generic_event_t *> &deferred);

    // An event of the selections' (a request for the text, the ownership lost); false: not ours.
    bool handle(const xcb_generic_event_t *event);

    // For tests: whether this process owns the clipboard.
    bool owned(Which which) const { return m_own[std::size_t(which)].has_value(); }

private:
    void answer(const xcb_selection_request_event_t &request);
    // The owner's answer to a conversion: whether it gave the text (nullopt: none in time).
    std::optional<bool> awaitConversion(std::chrono::steady_clock::time_point deadline,
                                        std::deque<xcb_generic_event_t *> &deferred);
    std::optional<std::u16string> fetch();

    xcb_connection_t *m_c = nullptr;
    xcb_window_t m_window = 0;
    std::optional<std::size_t> indexOf(xcb_atom_t selection) const;
    xcb_atom_t m_selections[2] = {}; // CLIPBOARD, PRIMARY
    xcb_atom_t m_targets = 0;
    xcb_atom_t m_utf8 = 0;
    xcb_atom_t m_textPlainUtf8 = 0;
    xcb_atom_t m_property = 0;              // where a paste asks for the text
    std::optional<std::u16string> m_own[2]; // what this process owns of each
};

} // namespace brulion::atrament::x11
