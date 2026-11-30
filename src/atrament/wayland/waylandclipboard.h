#pragma once
// The clipboard on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): the seat's selection through
// wl_data_device — text copied is offered to every client as UTF-8 until another takes the
// selection; text pasted is read from the selection's owner through a pipe. Without a data device
// (a compositor with no seat) the clipboard is the process's own.
#include <chrono>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

struct wl_display;
struct wl_seat;
struct wl_data_device_manager;
struct wl_data_device;
struct wl_data_source;
struct wl_data_offer;

namespace brulion::atrament::wayland {

// The text type to ask a selection's owner for, of those it offers: UTF-8 by name first, then the
// X11 names, plain text last (taken as UTF-8); nullopt when it offers no text.
std::optional<std::string> textMimeType(const std::vector<std::string> &offered);

// The types a copy offers, in that order.
const std::vector<std::string> &copiedMimeTypes();

// All a file descriptor gives until its end (or until `timeout` passes without data), then closed.
std::string readToEnd(int fd, std::chrono::milliseconds timeout);

class Clipboard {
public:
    Clipboard() = default;
    ~Clipboard();
    Clipboard(const Clipboard &) = delete;
    Clipboard &operator=(const Clipboard &) = delete;

    // The seat's data device (both may be null: the process's own clipboard).
    void attach(wl_display *display, wl_data_device_manager *manager, wl_seat *seat);
    // Its protocol objects destroyed (before the display goes; again: nothing).
    void detach();
    bool hasDataDevice() const { return m_device; }

    // Copies `text`; `serial` is the latest input event's (the compositor sets the selection only
    // for a client the user just used).
    void write(std::u16string_view text, std::uint32_t serial);
    std::optional<std::u16string> read();

    struct Offer {
        wl_data_offer *offer = nullptr;
        std::vector<std::string> mimeTypes;
    };

private:
    friend struct ClipboardEvents;
    void dropSource();
    void dropSelection();
    void dropOffers();
    Offer *introduced(wl_data_offer *offer);

    wl_display *m_display = nullptr;
    wl_data_device *m_device = nullptr;
    wl_data_device_manager *m_manager = nullptr;
    wl_data_source *m_source = nullptr;
    std::optional<std::u16string> m_own; // what this process copied, while it owns the selection
    std::vector<Offer> m_offers;         // introduced, not yet the selection (or a drag's)
    std::optional<Offer> m_selection;
};

} // namespace brulion::atrament::wayland
