#include "wayland/waylandclipboard.h"

#include "freedesktop/xkbinput.h"
#include "wayland/findif.h"

#include <wayland-client.h>

#include <fcntl.h>
#include <poll.h>
#include <unistd.h>

#include <algorithm>
#include <array>
#include <cerrno>

namespace brulion::atrament::wayland {

using namespace freedesktop;

std::optional<std::string> textMimeType(const std::vector<std::string> &offered)
{
    for (const char *type :
         {"text/plain;charset=utf-8", "UTF8_STRING", "text/plain;charset=UTF-8", "STRING", "TEXT", "text/plain"})
        if (std::find(offered.begin(), offered.end(), type) != offered.end())
            return std::string(type);
    return std::nullopt;
}

const std::vector<std::string> &copiedMimeTypes()
{
    static const std::vector<std::string> types{"text/plain;charset=utf-8", "UTF8_STRING", "text/plain"};
    return types;
}

std::string readToEnd(int fd, std::chrono::milliseconds timeout)
{
    std::string out;
    std::array<char, 4096> chunk{};
    pollfd p{fd, POLLIN, 0};
    while (poll(&p, 1, int(timeout.count())) > 0) {
        const ssize_t n = ::read(fd, chunk.data(), chunk.size());
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            break;
        out.append(chunk.data(), std::size_t(n));
    }
    close(fd);
    return out;
}

// --- the protocol's events ------------------------------------------------------------------------

struct ClipboardEvents {
    static void offerType(void *data, wl_data_offer *offer, const char *type)
    {
        if (Clipboard::Offer *o = static_cast<Clipboard *>(data)->introduced(offer))
            o->mimeTypes.emplace_back(type);
    }
    static void deviceOffer(void *data, wl_data_device *, wl_data_offer *offer)
    {
        static const wl_data_offer_listener listener{offerType, [](void *, wl_data_offer *, std::uint32_t) { },
                                                     [](void *, wl_data_offer *, std::uint32_t) { }};
        auto &c = *static_cast<Clipboard *>(data);
        c.m_offers.push_back({offer, {}});
        wl_data_offer_add_listener(offer, &listener, &c);
    }
    static void deviceSelection(void *data, wl_data_device *, wl_data_offer *offer)
    {
        auto &c = *static_cast<Clipboard *>(data);
        c.dropSelection();
        Clipboard::Offer *o = c.introduced(offer);
        if (!o)
            return; // (none: the selection is empty)
        c.m_selection = std::move(*o);
        std::erase_if(c.m_offers, [offer](const Clipboard::Offer &x) { return x.offer == offer; });
    }
    // A drag's offer (not used yet: dropped when it leaves).
    static void deviceEnter(void *, wl_data_device *, std::uint32_t, wl_surface *, wl_fixed_t, wl_fixed_t,
                            wl_data_offer *)
    { }
    static void deviceLeave(void *data, wl_data_device *) { static_cast<Clipboard *>(data)->dropOffers(); }
    static void deviceMotion(void *, wl_data_device *, std::uint32_t, wl_fixed_t, wl_fixed_t) { }
    static void deviceDrop(void *, wl_data_device *) { }

    static void sourceSend(void *data, wl_data_source *, const char *, std::int32_t fd)
    {
        const auto &c = *static_cast<Clipboard *>(data);
        const std::string text = c.m_own ? utf8FromUtf16(*c.m_own) : std::string();
        // (Blocking: a reader that stops reading would hold the app; text is small.)
        fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) & ~O_NONBLOCK);
        std::size_t done = 0;
        while (done < text.size()) {
            const ssize_t n = ::write(fd, text.data() + done, text.size() - done);
            if (n < 0 && errno == EINTR)
                continue;
            if (n <= 0)
                break;
            done += std::size_t(n);
        }
        close(fd);
    }
    static void sourceCancelled(void *data, wl_data_source *)
    {
        static_cast<Clipboard *>(data)->dropSource(); // another client copied
    }
};

namespace {

const wl_data_device_listener kDevice{ClipboardEvents::deviceOffer, ClipboardEvents::deviceEnter,
                                      ClipboardEvents::deviceLeave, ClipboardEvents::deviceMotion,
                                      ClipboardEvents::deviceDrop,  ClipboardEvents::deviceSelection};
const wl_data_source_listener kSource{[](void *, wl_data_source *, const char *) { },
                                      ClipboardEvents::sourceSend,
                                      ClipboardEvents::sourceCancelled,
                                      [](void *, wl_data_source *) { },
                                      [](void *, wl_data_source *) { },
                                      [](void *, wl_data_source *, std::uint32_t) { }};

} // namespace

// --- Clipboard ------------------------------------------------------------------------------------

Clipboard::~Clipboard()
{
    detach();
}

void Clipboard::detach()
{
    dropSource();
    dropSelection();
    dropOffers();
    if (m_device)
        wl_data_device_release(m_device);
    m_device = nullptr;
}

void Clipboard::attach(wl_display *display, wl_data_device_manager *manager, wl_seat *seat)
{
    m_display = display;
    m_manager = manager;
    if (!manager || !seat || m_device)
        return;
    m_device = wl_data_device_manager_get_data_device(manager, seat);
    wl_data_device_add_listener(m_device, &kDevice, this);
}

void Clipboard::write(std::u16string_view text, std::uint32_t serial)
{
    dropSource();
    m_own = std::u16string(text);
    if (!m_device)
        return;
    m_source = wl_data_device_manager_create_data_source(m_manager);
    wl_data_source_add_listener(m_source, &kSource, this);
    for (const std::string &type : copiedMimeTypes())
        wl_data_source_offer(m_source, type.c_str());
    wl_data_device_set_selection(m_device, m_source, serial);
    wl_display_flush(m_display);
}

std::optional<std::u16string> Clipboard::read()
{
    if (m_own || !m_device)
        return m_own; // (ours: the compositor would ask this very process to send it)
    const std::optional<std::string> type = m_selection ? textMimeType(m_selection->mimeTypes) : std::nullopt;
    int fds[2];
    if (!type || pipe2(fds, O_CLOEXEC) != 0)
        return std::nullopt;
    wl_data_offer_receive(m_selection->offer, type->c_str(), fds[1]);
    close(fds[1]);
    wl_display_flush(m_display);
    return utf16FromUtf8(readToEnd(fds[0], std::chrono::milliseconds(1000)));
}

void Clipboard::dropSource()
{
    if (m_source)
        wl_data_source_destroy(m_source);
    m_source = nullptr;
    if (m_device)
        m_own.reset(); // (without a device the copy stays the process's)
}

void Clipboard::dropOffers()
{
    for (const Offer &o : m_offers)
        wl_data_offer_destroy(o.offer);
    m_offers.clear();
}

Clipboard::Offer *Clipboard::introduced(wl_data_offer *offer)
{
    return findIf(m_offers, [offer](const Offer &o) { return o.offer == offer; });
}

void Clipboard::dropSelection()
{
    if (m_selection)
        wl_data_offer_destroy(m_selection->offer);
    m_selection.reset();
}

} // namespace brulion::atrament::wayland
