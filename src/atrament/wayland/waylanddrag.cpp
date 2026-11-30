#include "wayland/waylanddrag.h"

#include "freedesktop/eventloop.h"
#include "wayland/waylandselection.h"

#include <wayland-client.h>

#include <fcntl.h>
#include <unistd.h>

#include <algorithm>
#include <array>
#include <cerrno>
#include <utility>

namespace brulion::atrament::wayland {

using namespace freedesktop;

namespace {

bool has(DropActions actions, DropAction a)
{
    return actions & DropActions(a);
}

std::uint32_t versionOf(void *proxy)
{
    return wl_proxy_get_version(static_cast<wl_proxy *>(proxy));
}

const wl_data_source_listener kSource{
    [](void *, wl_data_source *, const char *) { },
    [](void *data, wl_data_source *, const char *type, std::int32_t fd) { static_cast<Drag *>(data)->send(type, fd); },
    [](void *data, wl_data_source *) { static_cast<Drag *>(data)->sourceEnded(false); },
    [](void *, wl_data_source *) { },
    [](void *data, wl_data_source *) { static_cast<Drag *>(data)->sourceEnded(true); },
    [](void *data, wl_data_source *, std::uint32_t action) { static_cast<Drag *>(data)->sourceAction(action); }};

} // namespace

std::uint32_t waylandActions(DropActions actions)
{
    return (has(actions, DropAction::Copy) ? WL_DATA_DEVICE_MANAGER_DND_ACTION_COPY : 0u)
           | (has(actions, DropAction::Move) ? WL_DATA_DEVICE_MANAGER_DND_ACTION_MOVE : 0u);
}

DropActions dropActionsOf(std::uint32_t actions)
{
    return ((actions & WL_DATA_DEVICE_MANAGER_DND_ACTION_COPY) ? DropActions(DropAction::Copy) : 0)
           | ((actions & WL_DATA_DEVICE_MANAGER_DND_ACTION_MOVE) ? DropActions(DropAction::Move) : 0);
}

DropAction preferredAction(DropActions actions)
{
    if (has(actions, DropAction::Copy))
        return DropAction::Copy;
    return has(actions, DropAction::Move) ? DropAction::Move : DropAction::None;
}

Drag::~Drag()
{
    detach();
}

void Drag::attach(wl_display *display, EventLoop *loop, wl_data_device_manager *manager, wl_data_device *device)
{
    m_display = display;
    m_loop = loop;
    m_manager = manager;
    m_device = device;
}

void Drag::detach()
{
    giveUpDrop();
    if (m_over)
        destroyOffer(*m_over);
    m_over.reset();
    sourceEnded(false);
    m_device = nullptr;
}

// --- into a window --------------------------------------------------------------------------------

void Drag::entered(std::uint32_t serial, wl_surface *surface, Point at, std::optional<Offer> offer)
{
    if (m_over)
        destroyOffer(*m_over);
    m_over.reset();
    if (!offer)
        return; // (a drag with no data: nothing to drop)
    m_over = Over{std::move(*offer), surface, serial, at, DropAction::None};
    if (versionOf(m_over->offer.offer) < 3) { // (no actions before 3: a copy)
        m_over->offer.sourceActions = WL_DATA_DEVICE_MANAGER_DND_ACTION_COPY;
        m_over->chosen = DropAction::Copy;
    }
    PlatformWindow *w = windowOf ? windowOf(surface) : nullptr;
    const DragOffer what{m_over->offer.mimeTypes, dropActionsOf(m_over->offer.sourceActions)};
    answer(*m_over, w && w->callbacks().dragEntered ? w->callbacks().dragEntered(at, what) : DropAction::None);
}

void Drag::moved(Point at)
{
    if (!m_over)
        return;
    m_over->at = at;
    PlatformWindow *w = windowOf ? windowOf(m_over->surface) : nullptr;
    answer(*m_over, w && w->callbacks().dragMoved ? w->callbacks().dragMoved(at) : DropAction::None);
}

void Drag::left()
{
    if (!m_over)
        return; // (after a drop: the drop is being read)
    PlatformWindow *w = windowOf ? windowOf(m_over->surface) : nullptr;
    if (w && w->callbacks().dragLeft)
        w->callbacks().dragLeft();
    destroyOffer(*m_over);
    m_over.reset();
}

void Drag::dropped()
{
    if (!m_over)
        return;
    if (m_over->chosen == DropAction::None)
        return left(); // (refused here: a drop on nothing)
    Over over = std::move(*m_over);
    m_over.reset();
    if (m_source) { // our own drag: its data as it is
        PlatformWindow *w = windowOf ? windowOf(over.surface) : nullptr;
        const bool taken = w && w->callbacks().dropped && w->callbacks().dropped(over.at, m_dragged, over.chosen);
        if (taken && versionOf(over.offer.offer) >= 3)
            wl_data_offer_finish(over.offer.offer);
        destroyOffer(over);
        return;
    }
    startReading(std::move(over));
}

void Drag::sourceActionsChanged(wl_data_offer *offer, std::uint32_t actions)
{
    if (m_over && m_over->offer.offer == offer)
        m_over->offer.sourceActions = actions;
}

void Drag::chosen(wl_data_offer *offer, std::uint32_t action)
{
    if (m_over && m_over->offer.offer == offer)
        m_over->chosen = preferredAction(dropActionsOf(action));
}

void Drag::answer(Over &over, DropAction action)
{
    // (The compositor matches the action with the source's and tells it: `chosen`.)
    const std::vector<std::string> types = dropReadTypes(over.offer.mimeTypes);
    if (types.empty())
        action = DropAction::None; // (nothing it could read)
    wl_data_offer_accept(over.offer.offer, over.serial, action == DropAction::None ? nullptr : types.front().c_str());
    if (versionOf(over.offer.offer) >= 3) {
        const std::uint32_t a = waylandActions(DropActions(action));
        wl_data_offer_set_actions(over.offer.offer, a, a);
    }
}

void Drag::destroyOffer(Over &over)
{
    if (over.offer.offer)
        wl_data_offer_destroy(over.offer.offer);
    over.offer.offer = nullptr;
}

void Drag::startReading(Over over)
{
    giveUpDrop(); // (a drop still read when another comes)
    Drop drop;
    drop.over = std::move(over);
    for (const std::string &type : dropReadTypes(drop.over.offer.mimeTypes)) {
        int fds[2];
        if (pipe2(fds, O_CLOEXEC | O_NONBLOCK) != 0)
            continue;
        wl_data_offer_receive(drop.over.offer.offer, type.c_str(), fds[1]);
        close(fds[1]);
        drop.reads.push_back({type, fds[0], {}});
    }
    wl_display_flush(m_display);
    m_drop = std::move(drop);
    for (const Read &r : m_drop->reads) {
        const int fd = r.fd;
        m_loop->watch(fd, [this, fd] { readable(fd); });
    }
    m_drop->timeout = m_loop->postDelayed(dropTimeout, [this] { finishDrop(); });
    if (m_drop->reads.empty())
        finishDrop();
}

void Drag::readable(int fd)
{
    if (!m_drop)
        return;
    const auto r = std::find_if(m_drop->reads.begin(), m_drop->reads.end(), [fd](const Read &x) { return x.fd == fd; });
    if (r == m_drop->reads.end())
        return;
    if (!drainPipe(fd, r->bytes))
        return; // (more to come)
    stopReading(*r);
    if (std::all_of(m_drop->reads.begin(), m_drop->reads.end(), [](const Read &x) { return x.fd < 0; }))
        finishDrop();
}

void Drag::stopReading(Read &read)
{
    if (read.fd < 0)
        return;
    m_loop->unwatch(read.fd);
    close(read.fd);
    read.fd = -1;
}

void Drag::finishDrop()
{
    if (!m_drop)
        return;
    Drop drop = std::move(*m_drop);
    m_drop.reset();
    m_loop->cancel(drop.timeout);
    Payloads read;
    for (Read &r : drop.reads) {
        stopReading(r);
        if (!r.bytes.empty())
            read.emplace_back(r.type, std::move(r.bytes));
    }
    PlatformWindow *w = windowOf ? windowOf(drop.over.surface) : nullptr;
    const bool taken =
            w && w->callbacks().dropped && w->callbacks().dropped(drop.over.at, dragDataOf(read), drop.over.chosen);
    if (taken && versionOf(drop.over.offer.offer) >= 3)
        wl_data_offer_finish(drop.over.offer.offer);
    destroyOffer(drop.over);
    wl_display_flush(m_display);
}

// --- out of a window ------------------------------------------------------------------------------

void Drag::giveUpDrop()
{
    if (!m_drop)
        return;
    for (Read &r : m_drop->reads)
        stopReading(r);
    m_loop->cancel(m_drop->timeout);
    destroyOffer(m_drop->over);
    m_drop.reset();
}

bool Drag::start(const DragData &data, DropActions allowed, wl_surface *origin, std::uint32_t serial)
{
    Payloads payloads = dragPayloads(data);
    if (!m_device || !origin || payloads.empty() || waylandActions(allowed) == 0)
        return false;
    sourceEnded(false);
    m_source = wl_data_device_manager_create_data_source(m_manager);
    wl_data_source_add_listener(m_source, &kSource, this);
    for (const auto &[type, bytes] : payloads)
        wl_data_source_offer(m_source, type.c_str());
    if (versionOf(m_source) >= 3)
        wl_data_source_set_actions(m_source, waylandActions(allowed));
    m_dragged = data;
    m_payloads = std::move(payloads);
    m_lastAction = 0;
    m_origin = origin;
    wl_data_device_start_drag(m_device, m_source, origin, nullptr, serial);
    wl_display_flush(m_display);
    return true;
}

void Drag::send(const char *type, int fd) const
{
    writeAll(fd, payloadOf(m_payloads, type).value_or(std::string()));
}

void Drag::sourceEnded(bool finished)
{
    if (!m_source)
        return;
    // (Cancelled: refused, or nobody took it.)
    const DropAction action = finished ? preferredAction(m_lastAction) : DropAction::None;
    wl_data_source_destroy(m_source);
    m_source = nullptr;
    m_dragged = {};
    m_payloads.clear();
    PlatformWindow *w = windowOf ? windowOf(std::exchange(m_origin, nullptr)) : nullptr;
    if (w && w->callbacks().dragEnded)
        w->callbacks().dragEnded(action); // (last: it may start another drag)
}

} // namespace brulion::atrament::wayland
