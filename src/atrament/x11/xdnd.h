#pragma once
// Drag and drop on X11 (docs/ATRAMENT.md "M4: X11"): XDND version 5, both ends. Into a window
// (each of ours is XdndAware): XdndEnter's types (the first three, or the source's XdndTypeList),
// at each XdndPosition the window's dragEntered / dragMoved with the point and the action the
// source asks for (copy always allowed, as XDND has it), answered by XdndStatus; at XdndDrop the
// types a drop reads (freedesktop/mimedata.h) converted from XdndSelection one after another as
// the loop's events bring them (a slow source does not hold the app; given up after a timeout),
// then the window's `dropped` and XdndFinished. Out of a window: this process owns XdndSelection,
// grabs the pointer, finds the XdndAware window under it, tells it Enter / Position / Leave / Drop
// and answers its conversions with the drag's payloads; XdndFinished (or a refusal, or the timeout)
// ends the drag.
#include "freedesktop/mimedata.h"
#include "ui/platform.h"

#include <xcb/xcb.h>

#include <array>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <vector>

namespace brulion::atrament::freedesktop {
class EventLoop;
}

namespace brulion::atrament::x11 {

class Xdnd {
public:
    Xdnd();
    ~Xdnd();
    Xdnd(const Xdnd &) = delete;
    Xdnd &operator=(const Xdnd &) = delete;

    // The window an X window is (null: not one of ours, or closed since).
    std::function<PlatformWindow *(xcb_window_t)> windowOf;

    void attach(xcb_connection_t *connection, xcb_window_t root, freedesktop::EventLoop *loop, float scale);
    void detach();
    // A window of ours told to take drops.
    void markAware(xcb_window_t window) const;

    // An event of the drags' (their client messages, XdndSelection's conversions and requests, the
    // pointer's motion while this process drags); false: not theirs (or, the button's release that
    // drops, the window's as well).
    bool handle(const xcb_generic_event_t *event);

    // Starts dragging `data` from `origin` during the press at `time`; false: nothing to offer.
    bool start(const DragData &data, DropActions allowed, xcb_window_t origin, xcb_timestamp_t time);
    bool dragging() const { return m_source != nullptr; }
    // The action the target performed on this process's last drag (none: refused, cancelled).
    DropActions sourceActionChosen() const { return m_sourceAction; }

    struct Atoms;

private:
    struct Over;
    struct Source;
    bool message(const xcb_client_message_event_t &m);
    bool pointerMoved(const xcb_motion_notify_event_t &m);
    DropAction askWindow(const Over &o) const;
    void enter(const xcb_client_message_event_t &e);
    void position(const xcb_client_message_event_t &e);
    void leave(const xcb_client_message_event_t &e);
    void drop(const xcb_client_message_event_t &e);
    void converted(const xcb_selection_notify_event_t &e);
    void convertNext();
    void finishDrop();
    void status(const xcb_client_message_event_t &e);
    void finished(const xcb_client_message_event_t &e);
    void sourceMoved(std::int16_t rootX, std::int16_t rootY, xcb_timestamp_t time);
    void sourceReleased(xcb_timestamp_t time);
    void sendPosition();
    void endSource(DropActions action);
    void answer(const xcb_selection_request_event_t &r) const;
    void send(xcb_window_t to, xcb_atom_t type, const std::array<std::uint32_t, 5> &words) const;
    std::optional<std::pair<xcb_window_t, std::uint32_t>> awareWindowAt(std::int16_t rootX, std::int16_t rootY) const;
    Point pointIn(xcb_window_t window, std::int16_t rootX, std::int16_t rootY) const;
    std::vector<std::string> namesOf(const std::vector<xcb_atom_t> &atoms) const;
    xcb_atom_t atomOf(const std::string &name) const;
    xcb_atom_t actionAtom(DropAction action) const;
    DropActions actionsOf(xcb_atom_t atom) const;

    xcb_connection_t *m_c = nullptr;
    xcb_window_t m_root = 0;
    freedesktop::EventLoop *m_loop = nullptr;
    float m_scale = 1;
    std::unique_ptr<Atoms> m_atoms;
    std::unique_ptr<Over> m_over;   // a drag over one of our windows (or its drop being read)
    std::unique_ptr<Source> m_source; // this process's drag
    DropActions m_sourceAction = 0;
};

} // namespace brulion::atrament::x11
