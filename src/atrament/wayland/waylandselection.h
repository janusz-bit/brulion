#pragma once
// A seat's selection on Wayland (docs/ATRAMENT.md "M4: Wayland in full"): the clipboard
// (wl_data_device) and the primary selection (zwp_primary_selection_device_v1) work alike — a copy
// offers its text as UTF-8 to every client until another takes the selection and answers each
// send; a paste asks the selection's owner for the best text type it offers and reads the pipe;
// while this process owns it, its own text. Without a device (a compositor with no seat, or none
// of the protocol) the selection is the process's own. One template over the two protocols'
// objects (`Protocol`: their types and calls, waylandclipboard.h); its code and its two
// instantiations in waylandclipboard.cpp.
// (The text types offered and asked for: freedesktop/mimedata.h.)
#include <chrono>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

struct wl_display;
struct wl_seat;

namespace brulion::atrament::wayland {

// All a file descriptor gives until its end (or until `timeout` passes without data), then closed.
std::string readToEnd(int fd, std::chrono::milliseconds timeout);

// What a non-blocking `fd` has now, appended to `bytes`; whether it ended (its writer closed it, or
// it failed: what came is what there is) rather than having more to come.
bool drainPipe(int fd, std::string &bytes);

// `text` written whole to `fd` (blocking: a reader that stops would hold the app; text is small),
// then closed.
void writeAll(int fd, std::string_view text);

template<class Protocol>
class Selection {
public:
    using Manager = typename Protocol::Manager;
    using Device = typename Protocol::Device;
    using Source = typename Protocol::Source;
    using OfferHandle = typename Protocol::Offer;

    Selection() = default;
    ~Selection();
    Selection(const Selection &) = delete;
    Selection &operator=(const Selection &) = delete;

    // The seat's device (both may be null: the process's own selection).
    void attach(wl_display *display, Manager *manager, wl_seat *seat);
    // Its protocol objects destroyed (before the display goes; again: nothing).
    void detach();
    bool hasDevice() const { return m_device; }
    Device *device() const { return m_device; }
    // What the device's other events need (a drag on the data device: waylandclipboard.h).
    typename Protocol::Hooks hooks{};

    // Copies `text`; `serial` is the latest input event's (the compositor sets the selection only
    // for a client the user just used).
    void write(std::u16string_view text, std::uint32_t serial);
    std::optional<std::u16string> read();

    // --- the protocol's events (Protocol's listeners call these)
    struct Offer {
        OfferHandle *offer = nullptr;
        std::vector<std::string> mimeTypes;
        std::uint32_t sourceActions = 0; // (a drag's: wl_data_offer's source_actions)
    };
    void introduced(OfferHandle *offer);
    void offered(OfferHandle *offer, const char *type);
    void offeredActions(OfferHandle *offer, std::uint32_t actions);
    // An introduced offer taken out (a drag's, at its enter; null or unknown: nullopt).
    std::optional<Offer> take(OfferHandle *offer);
    void selected(OfferHandle *offer); // (null: the selection is empty)
    void sent(int fd) const;
    void cancelled(); // (another client took the selection)
    void dropOffers();

private:
    Offer *find(OfferHandle *offer);
    void dropSource();
    void dropSelection();

    wl_display *m_display = nullptr;
    Device *m_device = nullptr;
    Manager *m_manager = nullptr;
    Source *m_source = nullptr;
    std::optional<std::u16string> m_own; // what this process copied, while it owns the selection
    std::vector<Offer> m_offers;         // introduced, not yet the selection (or a drag's)
    std::optional<Offer> m_selection;
};

} // namespace brulion::atrament::wayland
