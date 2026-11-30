#include "wayland/waylandclipboard.h"

#include "freedesktop/mimedata.h"
#include "freedesktop/xkbinput.h"
#include "wayland/findif.h"
#include "wayland/waylanddrag.h"

#include "primary-selection-unstable-v1-client-protocol.h"
#include <wayland-client.h>

#include <fcntl.h>
#include <poll.h>
#include <unistd.h>

#include <array>
#include <cerrno>

namespace brulion::atrament::wayland {

using namespace freedesktop;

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

bool drainPipe(int fd, std::string &bytes)
{
    std::array<char, 4096> chunk{};
    for (;;) {
        const ssize_t n = ::read(fd, chunk.data(), chunk.size());
        if (n > 0) {
            bytes.append(chunk.data(), std::size_t(n));
            continue;
        }
        if (n < 0 && errno == EINTR)
            continue;
        return n == 0 || errno != EAGAIN;
    }
}

void writeAll(int fd, std::string_view text)
{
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

// --- Selection ------------------------------------------------------------------------------------

template<class P>
Selection<P>::~Selection()
{
    detach();
}

template<class P>
void Selection<P>::attach(wl_display *display, Manager *manager, wl_seat *seat)
{
    m_display = display;
    m_manager = manager;
    if (!manager || !seat || m_device)
        return;
    m_device = P::getDevice(manager, seat);
    P::listenToDevice(m_device, this);
}

template<class P>
void Selection<P>::detach()
{
    dropSource();
    dropSelection();
    dropOffers();
    if (m_device)
        P::releaseDevice(m_device);
    m_device = nullptr;
}

template<class P>
void Selection<P>::write(std::u16string_view text, std::uint32_t serial)
{
    dropSource();
    m_own = std::u16string(text);
    if (!m_device)
        return;
    m_source = P::createSource(m_manager);
    P::listenToSource(m_source, this);
    for (const std::string &type : copiedMimeTypes())
        P::offer(m_source, type.c_str());
    P::setSelection(m_device, m_source, serial);
    P::flush(m_display);
}

template<class P>
std::optional<std::u16string> Selection<P>::read()
{
    if (m_own || !m_device)
        return m_own; // (ours: the compositor would ask this very process to send it)
    const std::optional<std::string> type = m_selection ? textMimeType(m_selection->mimeTypes) : std::nullopt;
    int fds[2];
    if (!type || pipe2(fds, O_CLOEXEC) != 0)
        return std::nullopt;
    P::receive(m_selection->offer, type->c_str(), fds[1]);
    close(fds[1]);
    P::flush(m_display);
    return utf16FromUtf8(readToEnd(fds[0], std::chrono::milliseconds(1000)));
}

template<class P>
void Selection<P>::introduced(OfferHandle *offer)
{
    m_offers.push_back({offer, {}});
    P::listenToOffer(offer, this);
}

template<class P>
typename Selection<P>::Offer *Selection<P>::find(OfferHandle *offer)
{
    return findIf(m_offers, [offer](const Offer &x) { return x.offer == offer; });
}

template<class P>
void Selection<P>::offered(OfferHandle *offer, const char *type)
{
    if (Offer *o = find(offer))
        o->mimeTypes.emplace_back(type);
}

template<class P>
void Selection<P>::offeredActions(OfferHandle *offer, std::uint32_t actions)
{
    if (Offer *o = find(offer))
        o->sourceActions = actions;
}

template<class P>
std::optional<typename Selection<P>::Offer> Selection<P>::take(OfferHandle *offer)
{
    Offer *o = offer ? find(offer) : nullptr;
    if (!o)
        return std::nullopt;
    std::optional<Offer> taken = std::move(*o);
    std::erase_if(m_offers, [offer](const Offer &x) { return x.offer == offer; });
    return taken;
}

template<class P>
void Selection<P>::selected(OfferHandle *offer)
{
    dropSelection();
    m_selection = take(offer);
}

template<class P>
void Selection<P>::sent(int fd) const
{
    writeAll(fd, m_own ? utf8FromUtf16(*m_own) : std::string());
}

template<class P>
void Selection<P>::cancelled()
{
    dropSource();
}

template<class P>
void Selection<P>::dropSource()
{
    if (m_source)
        P::destroySource(m_source);
    m_source = nullptr;
    if (m_device)
        m_own.reset(); // (without a device the copy stays the process's)
}

template<class P>
void Selection<P>::dropOffers()
{
    for (const Offer &o : m_offers)
        P::destroyOffer(o.offer);
    m_offers.clear();
}

template<class P>
void Selection<P>::dropSelection()
{
    if (m_selection)
        P::destroyOffer(m_selection->offer);
    m_selection.reset();
}

template class Selection<DataDeviceProtocol>;
template class Selection<PrimarySelectionProtocol>;

// --- wl_data_device -------------------------------------------------------------------------------

namespace {

using DataOwner = DataDeviceProtocol::Owner;
DataOwner &dataOwner(void *data)
{
    return *static_cast<DataOwner *>(data);
}

Drag *dragOf(void *data)
{
    return dataOwner(data).hooks.drag;
}
Point pointOf(wl_fixed_t x, wl_fixed_t y)
{
    return {float(wl_fixed_to_double(x)), float(wl_fixed_to_double(y))};
}

const wl_data_offer_listener kDataOffer{
    [](void *data, wl_data_offer *offer, const char *type) { dataOwner(data).offered(offer, type); },
    [](void *data, wl_data_offer *offer, std::uint32_t actions) {
        dataOwner(data).offeredActions(offer, actions);
        if (Drag *d = dragOf(data))
            d->sourceActionsChanged(offer, actions);
    },
    [](void *data, wl_data_offer *offer, std::uint32_t action) {
        if (Drag *d = dragOf(data))
            d->chosen(offer, action);
    }};
// A drag's offer goes to the drag at its enter (none: dropped when it leaves).
const wl_data_device_listener kDataDevice{
    [](void *data, wl_data_device *, wl_data_offer *offer) { dataOwner(data).introduced(offer); },
    [](void *data, wl_data_device *, std::uint32_t serial, wl_surface *surface, wl_fixed_t x, wl_fixed_t y,
       wl_data_offer *offer) {
        if (Drag *d = dragOf(data)) {
            std::optional<DataDeviceProtocol::Owner::Offer> o = dataOwner(data).take(offer);
            d->entered(serial, surface, pointOf(x, y),
                       o ? std::optional<Drag::Offer>({o->offer, std::move(o->mimeTypes), o->sourceActions})
                         : std::nullopt);
        }
    },
    [](void *data, wl_data_device *) {
        dataOwner(data).dropOffers();
        if (Drag *d = dragOf(data))
            d->left();
    },
    [](void *data, wl_data_device *, std::uint32_t, wl_fixed_t x, wl_fixed_t y) {
        if (Drag *d = dragOf(data))
            d->moved(pointOf(x, y));
    },
    [](void *data, wl_data_device *) {
        if (Drag *d = dragOf(data))
            d->dropped();
    },
    [](void *data, wl_data_device *, wl_data_offer *offer) { dataOwner(data).selected(offer); }};
const wl_data_source_listener kDataSource{
    [](void *, wl_data_source *, const char *) { },
    [](void *data, wl_data_source *, const char *, std::int32_t fd) { dataOwner(data).sent(fd); },
    [](void *data, wl_data_source *) { dataOwner(data).cancelled(); },
    [](void *, wl_data_source *) { },
    [](void *, wl_data_source *) { },
    [](void *, wl_data_source *, std::uint32_t) { }};

} // namespace

wl_data_device *DataDeviceProtocol::getDevice(Manager *m, wl_seat *seat)
{
    return wl_data_device_manager_get_data_device(m, seat);
}
void DataDeviceProtocol::listenToDevice(Device *d, Owner *o)
{
    wl_data_device_add_listener(d, &kDataDevice, o);
}
void DataDeviceProtocol::releaseDevice(Device *d)
{
    wl_data_device_release(d);
}
wl_data_source *DataDeviceProtocol::createSource(Manager *m)
{
    return wl_data_device_manager_create_data_source(m);
}
void DataDeviceProtocol::listenToSource(Source *s, Owner *o)
{
    wl_data_source_add_listener(s, &kDataSource, o);
}
void DataDeviceProtocol::offer(Source *s, const char *type)
{
    wl_data_source_offer(s, type);
}
void DataDeviceProtocol::setSelection(Device *d, Source *s, std::uint32_t serial)
{
    wl_data_device_set_selection(d, s, serial);
}
void DataDeviceProtocol::destroySource(Source *s)
{
    wl_data_source_destroy(s);
}
void DataDeviceProtocol::listenToOffer(Offer *offer, Owner *o)
{
    wl_data_offer_add_listener(offer, &kDataOffer, o);
}
void DataDeviceProtocol::receive(Offer *offer, const char *type, int fd)
{
    wl_data_offer_receive(offer, type, fd);
}
void DataDeviceProtocol::destroyOffer(Offer *offer)
{
    wl_data_offer_destroy(offer);
}
void DataDeviceProtocol::flush(wl_display *display)
{
    wl_display_flush(display);
}

// --- zwp_primary_selection_device_v1 --------------------------------------------------------------

namespace {

using PrimaryOwner = PrimarySelectionProtocol::Owner;
PrimaryOwner &primaryOwner(void *data)
{
    return *static_cast<PrimaryOwner *>(data);
}

const zwp_primary_selection_offer_v1_listener kPrimaryOffer{
    [](void *data, zwp_primary_selection_offer_v1 *offer, const char *type) {
        primaryOwner(data).offered(offer, type);
    }};
const zwp_primary_selection_device_v1_listener kPrimaryDevice{
    [](void *data, zwp_primary_selection_device_v1 *, zwp_primary_selection_offer_v1 *offer) {
        primaryOwner(data).introduced(offer);
    },
    [](void *data, zwp_primary_selection_device_v1 *, zwp_primary_selection_offer_v1 *offer) {
        primaryOwner(data).selected(offer);
    }};
const zwp_primary_selection_source_v1_listener kPrimarySource{
    [](void *data, zwp_primary_selection_source_v1 *, const char *, std::int32_t fd) { primaryOwner(data).sent(fd); },
    [](void *data, zwp_primary_selection_source_v1 *) { primaryOwner(data).cancelled(); }};

} // namespace

zwp_primary_selection_device_v1 *PrimarySelectionProtocol::getDevice(Manager *m, wl_seat *seat)
{
    return zwp_primary_selection_device_manager_v1_get_device(m, seat);
}
void PrimarySelectionProtocol::listenToDevice(Device *d, Owner *o)
{
    zwp_primary_selection_device_v1_add_listener(d, &kPrimaryDevice, o);
}
void PrimarySelectionProtocol::releaseDevice(Device *d)
{
    zwp_primary_selection_device_v1_destroy(d);
}
zwp_primary_selection_source_v1 *PrimarySelectionProtocol::createSource(Manager *m)
{
    return zwp_primary_selection_device_manager_v1_create_source(m);
}
void PrimarySelectionProtocol::listenToSource(Source *s, Owner *o)
{
    zwp_primary_selection_source_v1_add_listener(s, &kPrimarySource, o);
}
void PrimarySelectionProtocol::offer(Source *s, const char *type)
{
    zwp_primary_selection_source_v1_offer(s, type);
}
void PrimarySelectionProtocol::setSelection(Device *d, Source *s, std::uint32_t serial)
{
    zwp_primary_selection_device_v1_set_selection(d, s, serial);
}
void PrimarySelectionProtocol::destroySource(Source *s)
{
    zwp_primary_selection_source_v1_destroy(s);
}
void PrimarySelectionProtocol::listenToOffer(Offer *offer, Owner *o)
{
    zwp_primary_selection_offer_v1_add_listener(offer, &kPrimaryOffer, o);
}
void PrimarySelectionProtocol::receive(Offer *offer, const char *type, int fd)
{
    zwp_primary_selection_offer_v1_receive(offer, type, fd);
}
void PrimarySelectionProtocol::destroyOffer(Offer *offer)
{
    zwp_primary_selection_offer_v1_destroy(offer);
}
void PrimarySelectionProtocol::flush(wl_display *display)
{
    wl_display_flush(display);
}

} // namespace brulion::atrament::wayland
