#pragma once
// Drag and drop on Wayland (docs/ATRAMENT.md "M4: drag and drop on Linux"), both ends on the seat's
// wl_data_device. Into a window: the offer's types and its source's actions at the enter (the
// window's dragEntered), the point as it moves (dragMoved) — each answer told to the source
// (accept with the type a drop would read, set_actions with the action) — then, at the drop, the
// types it reads (freedesktop/mimedata.h) read through pipes the loop watches (a slow source does
// not hold the app; the drop's callback once all are read, or after a timeout with what came), the
// window's `dropped`, and finish. Out of a window: a data source offering the drag's payloads by
// type, started with the press's serial, its sends answered. A drop of this process's own drag
// takes its data as it is (the pipes would be written by the very loop that reads them).
#include "freedesktop/mimedata.h"
#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <optional>
#include <string>
#include <vector>

struct wl_data_device;
struct wl_data_device_manager;
struct wl_data_offer;
struct wl_data_source;
struct wl_display;
struct wl_surface;

namespace brulion::atrament::freedesktop {
class EventLoop;
}

namespace brulion::atrament::wayland {

// Atrament's actions as Wayland's dnd actions (copy 1, move 2; link has none) and back (ask: none).
std::uint32_t waylandActions(DropActions actions);
DropActions dropActionsOf(std::uint32_t waylandActions);
// One action (the preferred of a set: copy, then move).
DropAction preferredAction(DropActions actions);

class Drag {
public:
    Drag() = default;
    ~Drag();
    Drag(const Drag &) = delete;
    Drag &operator=(const Drag &) = delete;

    // The window a surface is (null: not one of ours, or closed since).
    std::function<PlatformWindow *(wl_surface *)> windowOf;
    // How long a drop's data may take to come (then the drop gets what came).
    std::chrono::milliseconds dropTimeout = std::chrono::seconds(2);

    void attach(wl_display *display, freedesktop::EventLoop *loop, wl_data_device_manager *manager,
                wl_data_device *device);
    // Its protocol objects destroyed, a drop being read given up (again: nothing).
    void detach();

    // --- into a window (the data device's events)
    struct Offer {
        wl_data_offer *offer = nullptr;
        std::vector<std::string> mimeTypes;
        std::uint32_t sourceActions = 0;
    };
    void entered(std::uint32_t serial, wl_surface *surface, Point at, std::optional<Offer> offer);
    void moved(Point at);
    void left();
    void dropped();
    void sourceActionsChanged(wl_data_offer *offer, std::uint32_t actions);
    // The action the compositor matched for the offer (what a drop performs).
    void chosen(wl_data_offer *offer, std::uint32_t action);
    bool reading() const { return m_drop.has_value(); }
    // The action the compositor matched for the drag over our window (for tests: a release
    // before it would drop with none).
    DropAction matchedNow() const { return m_over ? m_over->chosen : DropAction::None; }

    // --- out of a window
    // Starts dragging `data` from `origin` during the press `serial` names; false: nothing to offer,
    // no action Wayland has, or no data device.
    bool start(const DragData &data, DropActions allowed, wl_surface *origin, std::uint32_t serial);
    bool dragging() const { return m_source != nullptr; }
    // (The source's events.)
    void send(const char *type, int fd) const;
    void sourceAction(std::uint32_t action) { m_lastAction = dropActionsOf(action); }
    // The drop finished (its action the one last chosen), or cancelled (none).
    void sourceEnded(bool finished);
    // The action this process's last drag ended with (for tests; none: refused or cancelled).
    DropActions sourceActionChosen() const { return m_sourceAction; }

    // (The drop's pipes, as the loop finds them readable, and its timeout.)
    void readable(int fd);
    void finishDrop();

private:
    struct Over {
        Offer offer;
        wl_surface *surface = nullptr;
        std::uint32_t serial = 0;
        Point at;
        DropAction chosen = DropAction::None; // (the compositor's match: `chosen`)
    };
    struct Read {
        std::string type;
        int fd = -1;
        std::string bytes;
    };
    struct Drop {
        Over over;
        std::vector<Read> reads;
        TimerId timeout = 0;
    };
    void answer(Over &over, DropAction action);
    void destroyOffer(Over &over);
    void startReading(Over over);
    void giveUpDrop();
    void stopReading(Read &read);

    wl_display *m_display = nullptr;
    freedesktop::EventLoop *m_loop = nullptr;
    wl_data_device_manager *m_manager = nullptr;
    wl_data_device *m_device = nullptr;
    std::optional<Over> m_over; // a drag over one of our surfaces
    std::optional<Drop> m_drop; // a drop being read
    wl_data_source *m_source = nullptr;
    DragData m_dragged; // this process's drag, while its source lives
    freedesktop::Payloads m_payloads;
    DropActions m_lastAction = 0;   // the compositor's choice for our drag, as it goes
    DropActions m_sourceAction = 0; // what it ended with
};

} // namespace brulion::atrament::wayland
