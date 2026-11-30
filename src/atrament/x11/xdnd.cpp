#include "x11/xdnd.h"

#include "freedesktop/eventloop.h"
#include "x11/xcbatoms.h"
#include "x11/xdndmessages.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>

namespace brulion::atrament::x11 {

using namespace freedesktop;

namespace {

constexpr auto kTimeout = std::chrono::seconds(2);

template<class T>
const T &as(const xcb_generic_event_t *e)
{
    return *reinterpret_cast<const T *>(e);
}

bool has(DropActions actions, DropAction a)
{
    return actions & DropActions(a);
}

// The preferred of a set of actions: copy, then move, then link.
DropAction preferred(DropActions actions)
{
    for (DropAction a : {DropAction::Copy, DropAction::Move, DropAction::Link})
        if (has(actions, a))
            return a;
    return DropAction::None;
}

} // namespace

struct Xdnd::Atoms {
    xcb_atom_t aware, enter, position, status, leave, drop, finished, selection, typeList, copy, move, link, targets,
            property;
};

// A drag over one of our windows: its source, its types, where it is, what we answered; at the
// drop, the types read one after another.
struct Xdnd::Over {
    xcb_window_t source = 0;
    xcb_window_t target = 0;
    std::vector<xcb_atom_t> types;
    std::vector<std::string> names;
    DropActions allowed = 0;
    bool entered = false;
    Point at;
    DropAction action = DropAction::None;
    // The drop's reading:
    bool dropping = false;
    xcb_timestamp_t time = XCB_CURRENT_TIME;
    std::vector<std::string> toRead;
    std::size_t reading = 0;
    Payloads read;
    TimerId timeout = 0;
};

// This process's drag: its payloads, the window under the pointer and what it answered.
struct Xdnd::Source {
    xcb_window_t origin = 0;
    Payloads payloads;
    std::vector<xcb_atom_t> types;
    DropActions allowed = 0;
    xcb_window_t target = 0;
    std::uint32_t version = 0;
    bool accepted = false;
    DropActions accepts = 0;
    bool awaitingStatus = false;
    std::optional<XdndPosition> pending; // (a position while the target has not answered the last)
    XdndPosition last;
    bool dropped = false;
    TimerId timeout = 0;
};

Xdnd::Xdnd() = default;

Xdnd::~Xdnd()
{
    detach();
}

void Xdnd::attach(xcb_connection_t *connection, xcb_window_t root, EventLoop *loop, float scale)
{
    m_c = connection;
    m_root = root;
    m_loop = loop;
    m_scale = scale;
    static constexpr const char *names[] = {"XdndAware", "XdndEnter",   "XdndPosition",     "XdndStatus",
                                            "XdndLeave", "XdndDrop",    "XdndFinished",     "XdndSelection",
                                            "XdndTypeList", "XdndActionCopy", "XdndActionMove", "XdndActionLink",
                                            "TARGETS",   "ATRAMENT_XDND"};
    static_assert(std::size(names) * sizeof(xcb_atom_t) == sizeof(Atoms));
    std::array<xcb_intern_atom_cookie_t, std::size(names)> cookies{};
    for (std::size_t i = 0; i < cookies.size(); ++i)
        cookies[i] = xcb_intern_atom(m_c, 0, std::uint16_t(std::strlen(names[i])), names[i]);
    std::array<xcb_atom_t, std::size(names)> atoms{};
    for (std::size_t i = 0; i < cookies.size(); ++i) {
        xcb_intern_atom_reply_t *r = xcb_intern_atom_reply(m_c, cookies[i], nullptr);
        atoms[i] = r ? r->atom : XCB_ATOM_NONE;
        std::free(r);
    }
    m_atoms = std::make_unique<Atoms>();
    std::memcpy(m_atoms.get(), atoms.data(), sizeof(Atoms));
}

void Xdnd::detach()
{
    if (m_over && m_over->dropping)
        m_loop->cancel(m_over->timeout);
    m_over.reset();
    if (m_source)
        m_loop->cancel(m_source->timeout);
    m_source.reset();
}

void Xdnd::markAware(xcb_window_t window) const
{
    const std::uint32_t version = kXdndVersion;
    xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, window, m_atoms->aware, XCB_ATOM_ATOM, 32, 1, &version);
}

bool Xdnd::handle(const xcb_generic_event_t *e)
{
    if (!m_atoms)
        return false;
    switch (eventType(e)) {
    case XCB_CLIENT_MESSAGE: return message(as<xcb_client_message_event_t>(e));
    case XCB_SELECTION_NOTIFY:
        return as<xcb_selection_notify_event_t>(e).selection == m_atoms->selection
               && (converted(as<xcb_selection_notify_event_t>(e)), true);
    case XCB_SELECTION_REQUEST:
        return as<xcb_selection_request_event_t>(e).selection == m_atoms->selection
               && (answer(as<xcb_selection_request_event_t>(e)), true);
    case XCB_MOTION_NOTIFY: return pointerMoved(as<xcb_motion_notify_event_t>(e));
    case XCB_BUTTON_RELEASE:
        if (m_source && !m_source->dropped)
            sourceReleased(as<xcb_button_release_event_t>(e).time);
        return false; // (the press ends for the window too)
    default: return false;
    }
}

bool Xdnd::message(const xcb_client_message_event_t &m)
{
    const Atoms &a = *m_atoms;
    using Step = void (Xdnd::*)(const xcb_client_message_event_t &);
    const std::pair<xcb_atom_t, Step> steps[] = {{a.enter, &Xdnd::enter},   {a.position, &Xdnd::position},
                                                 {a.leave, &Xdnd::leave},   {a.drop, &Xdnd::drop},
                                                 {a.status, &Xdnd::status}, {a.finished, &Xdnd::finished}};
    const auto *step = std::find_if(std::begin(steps), std::end(steps), [&](const auto &s) { return s.first == m.type; });
    if (step == std::end(steps))
        return false;
    (this->*step->second)(m);
    return true;
}

bool Xdnd::pointerMoved(const xcb_motion_notify_event_t &m)
{
    if (!m_source || m_source->dropped)
        return false;
    sourceMoved(m.root_x, m.root_y, m.time);
    return true;
}

// --- into a window --------------------------------------------------------------------------------

void Xdnd::enter(const xcb_client_message_event_t &e)
{
    XdndWords words;
    std::copy_n(e.data.data32, 5, words.begin());
    const XdndEnter enter = enterOf(words);
    if (m_over && m_over->dropping)
        return; // (a drop still being read: this one waits for none)
    auto over = std::make_unique<Over>();
    over->source = enter.source;
    over->target = e.window;
    over->types = enter.types;
    if (enter.moreTypes) {
        xcb_get_property_reply_t *r = xcb_get_property_reply(
                m_c, xcb_get_property(m_c, 0, enter.source, m_atoms->typeList, XCB_ATOM_ATOM, 0, 1024), nullptr);
        if (r && r->format == 32) {
            const auto *v = static_cast<const xcb_atom_t *>(xcb_get_property_value(r));
            over->types.assign(v, v + xcb_get_property_value_length(r) / 4);
        }
        std::free(r);
    }
    over->names = namesOf(over->types);
    m_over = std::move(over);
}

void Xdnd::position(const xcb_client_message_event_t &e)
{
    XdndWords words;
    std::copy_n(e.data.data32, 5, words.begin());
    const XdndPosition p = positionOf(words);
    if (!m_over || m_over->dropping || m_over->source != p.source)
        return;
    Over &o = *m_over;
    o.at = pointIn(o.target, p.rootX, p.rootY);
    o.allowed = actionsOf(p.action) | DropActions(DropAction::Copy); // (copy: always, as XDND has it)
    DropAction action = askWindow(o);
    o.entered = true;
    if (dropReadTypes(o.names).empty() || !has(o.allowed, action))
        action = DropAction::None; // (nothing it could read, or an action the source does not allow)
    o.action = action;
    send(o.source, m_atoms->status, statusWords({o.target, action != DropAction::None, actionAtom(action)}));
}

DropAction Xdnd::askWindow(const Over &o) const
{
    PlatformWindow *w = windowOf ? windowOf(o.target) : nullptr;
    if (!w)
        return DropAction::None;
    const PlatformWindow::Callbacks &cb = w->callbacks();
    if (!o.entered)
        return cb.dragEntered ? cb.dragEntered(o.at, DragOffer{o.names, o.allowed}) : DropAction::None;
    return cb.dragMoved ? cb.dragMoved(o.at) : DropAction::None;
}

void Xdnd::leave(const xcb_client_message_event_t &e)
{
    if (!m_over || m_over->dropping || m_over->source != e.data.data32[0])
        return;
    PlatformWindow *w = windowOf ? windowOf(m_over->target) : nullptr;
    if (m_over->entered && w && w->callbacks().dragLeft)
        w->callbacks().dragLeft();
    m_over.reset();
}

void Xdnd::drop(const xcb_client_message_event_t &e)
{
    if (!m_over || m_over->dropping || m_over->source != e.data.data32[0])
        return;
    Over &o = *m_over;
    if (o.action == DropAction::None) {
        send(o.source, m_atoms->finished, finishedWords({o.target})); // (not taken)
        return leave(e);
    }
    o.dropping = true;
    o.time = e.data.data32[2];
    o.toRead = dropReadTypes(o.names);
    o.reading = 0;
    o.timeout = m_loop->postDelayed(kTimeout, [this] { finishDrop(); });
    convertNext();
}

void Xdnd::convertNext()
{
    Over &o = *m_over;
    if (o.reading >= o.toRead.size())
        return finishDrop();
    // (Flushed by the loop's next round, before it waits.)
    xcb_convert_selection(m_c, o.target, m_atoms->selection, atomOf(o.toRead[o.reading]), m_atoms->property, o.time);
}

void Xdnd::converted(const xcb_selection_notify_event_t &n)
{
    if (!m_over || !m_over->dropping || n.requestor != m_over->target)
        return;
    Over &o = *m_over;
    if (n.property != XCB_ATOM_NONE) {
        xcb_get_property_reply_t *r = xcb_get_property_reply(
                m_c, xcb_get_property(m_c, 1, o.target, n.property, XCB_ATOM_ANY, 0, 1 << 22), nullptr);
        if (r && r->format == 8 && xcb_get_property_value_length(r) > 0)
            o.read.emplace_back(o.toRead[o.reading],
                                std::string(static_cast<const char *>(xcb_get_property_value(r)),
                                            std::size_t(xcb_get_property_value_length(r))));
        std::free(r);
    }
    ++o.reading;
    convertNext();
}

void Xdnd::finishDrop()
{
    if (!m_over || !m_over->dropping)
        return;
    const std::unique_ptr<Over> o = std::move(m_over);
    m_loop->cancel(o->timeout);
    PlatformWindow *w = windowOf ? windowOf(o->target) : nullptr;
    const bool taken = w && w->callbacks().dropped && w->callbacks().dropped(o->at, dragDataOf(o->read), o->action);
    send(o->source, m_atoms->finished, finishedWords({o->target, taken, actionAtom(o->action)}));
}

// --- out of a window ------------------------------------------------------------------------------

bool Xdnd::start(const DragData &data, DropActions allowed, xcb_window_t origin, xcb_timestamp_t time)
{
    Payloads payloads = dragPayloads(data);
    if (!m_atoms || payloads.empty() || preferred(allowed) == DropAction::None)
        return false;
    if (m_source)
        endSource(0);
    auto s = std::make_unique<Source>();
    s->origin = origin;
    for (const auto &[type, bytes] : payloads)
        s->types.push_back(atomOf(type));
    s->payloads = std::move(payloads);
    s->allowed = allowed;
    xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, origin, m_atoms->typeList, XCB_ATOM_ATOM, 32,
                        std::uint32_t(s->types.size()), s->types.data());
    xcb_set_selection_owner(m_c, origin, m_atoms->selection, time);
    xcb_grab_pointer_reply_t *g = xcb_grab_pointer_reply(
            m_c,
            xcb_grab_pointer(m_c, 0, origin, XCB_EVENT_MASK_POINTER_MOTION | XCB_EVENT_MASK_BUTTON_RELEASE,
                             XCB_GRAB_MODE_ASYNC, XCB_GRAB_MODE_ASYNC, XCB_NONE, XCB_NONE, time),
            nullptr);
    const bool grabbed = g && g->status == XCB_GRAB_STATUS_SUCCESS;
    std::free(g);
    if (!grabbed)
        return false;
    m_source = std::move(s);
    return true;
}

void Xdnd::sourceMoved(std::int16_t rootX, std::int16_t rootY, xcb_timestamp_t time)
{
    Source &s = *m_source;
    const auto under = awareWindowAt(rootX, rootY);
    const xcb_window_t target = under ? under->first : 0;
    if (target != s.target) {
        if (s.target)
            send(s.target, m_atoms->leave, leaveWords(s.origin));
        s.target = target;
        s.version = under ? std::min(under->second, kXdndVersion) : 0;
        s.accepted = false;
        s.awaitingStatus = false;
        s.pending.reset();
        if (target)
            send(target, m_atoms->enter,
                 enterWords({s.origin, s.version, s.types.size() > 3,
                             std::vector<std::uint32_t>(s.types.begin(), s.types.end())}));
    }
    if (!target)
        return;
    s.pending = XdndPosition{s.origin, rootX, rootY, time, actionAtom(preferred(s.allowed))};
    if (!s.awaitingStatus)
        sendPosition();
}

void Xdnd::sendPosition()
{
    Source &s = *m_source;
    if (!s.pending)
        return;
    s.last = *s.pending;
    s.pending.reset();
    s.awaitingStatus = true;
    send(s.target, m_atoms->position, positionWords(s.last));
}

void Xdnd::status(const xcb_client_message_event_t &e)
{
    XdndWords words;
    std::copy_n(e.data.data32, 5, words.begin());
    const XdndStatus st = statusOf(words);
    if (!m_source || st.target != m_source->target)
        return;
    m_source->accepted = st.accepts;
    m_source->accepts = actionsOf(st.action);
    m_source->awaitingStatus = false;
    if (!m_source->dropped)
        sendPosition();
}

void Xdnd::sourceReleased(xcb_timestamp_t time)
{
    Source &s = *m_source;
    xcb_ungrab_pointer(m_c, time);
    if (!s.target || !s.accepted) {
        if (s.target)
            send(s.target, m_atoms->leave, leaveWords(s.origin));
        return endSource(0);
    }
    s.dropped = true;
    send(s.target, m_atoms->drop, dropWords(s.origin, time));
    s.timeout = m_loop->postDelayed(kTimeout, [this] { endSource(0); });
}

void Xdnd::finished(const xcb_client_message_event_t &e)
{
    XdndWords words;
    std::copy_n(e.data.data32, 5, words.begin());
    const XdndFinished f = finishedOf(words);
    if (!m_source || !m_source->dropped || f.target != m_source->target)
        return;
    // (Before version 5 no action: the one it last accepted, when it took the drop.)
    const DropActions action = m_source->version >= 5 ? actionsOf(f.action) : (f.taken ? m_source->accepts : 0);
    endSource(f.taken ? action : 0);
}

void Xdnd::endSource(DropActions action)
{
    if (!m_source)
        return;
    m_loop->cancel(m_source->timeout); // (the pointer's grab: ended at the release)
    const xcb_window_t origin = m_source->origin;
    m_source.reset();
    PlatformWindow *w = windowOf ? windowOf(origin) : nullptr;
    if (w && w->callbacks().dragEnded)
        w->callbacks().dragEnded(preferred(action)); // (last: it may start another drag)
}

void Xdnd::answer(const xcb_selection_request_event_t &r) const
{
    const xcb_atom_t property = r.property ? r.property : r.target;
    bool given = false;
    if (m_source && r.target == m_atoms->targets) {
        std::vector<xcb_atom_t> targets = m_source->types;
        targets.push_back(m_atoms->targets);
        xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, r.requestor, property, XCB_ATOM_ATOM, 32,
                            std::uint32_t(targets.size()), targets.data());
        given = true;
    } else if (m_source) {
        const auto t = std::find(m_source->types.begin(), m_source->types.end(), r.target);
        if (t != m_source->types.end()) {
            const std::string &bytes = m_source->payloads[std::size_t(t - m_source->types.begin())].second;
            xcb_change_property(m_c, XCB_PROP_MODE_REPLACE, r.requestor, property, r.target, 8,
                                std::uint32_t(bytes.size()), bytes.data());
            given = true;
        }
    }
    // (An event sent is 32 bytes; this one's struct has 24: the rest zeros.)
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

// --- the server -----------------------------------------------------------------------------------

void Xdnd::send(xcb_window_t to, xcb_atom_t type, const XdndWords &words) const
{
    alignas(xcb_client_message_event_t) char event[32] = {};
    auto &m = *reinterpret_cast<xcb_client_message_event_t *>(event);
    m.response_type = XCB_CLIENT_MESSAGE;
    m.format = 32;
    m.window = to;
    m.type = type;
    std::copy(words.begin(), words.end(), m.data.data32);
    xcb_send_event(m_c, 0, to, XCB_EVENT_MASK_NO_EVENT, event);
    xcb_flush(m_c);
}

// The deepest window under a point of the root that is XdndAware (a top-level's, a window manager's
// frame's child), with its version; nullopt: none.
std::optional<std::pair<xcb_window_t, std::uint32_t>> Xdnd::awareWindowAt(std::int16_t rootX, std::int16_t rootY) const
{
    xcb_window_t w = m_root;
    for (int depth = 0; depth < 8; ++depth) {
        xcb_translate_coordinates_reply_t *t =
                xcb_translate_coordinates_reply(m_c, xcb_translate_coordinates(m_c, m_root, w, rootX, rootY), nullptr);
        const xcb_window_t child = t ? t->child : XCB_NONE;
        std::free(t);
        if (child == XCB_NONE)
            return std::nullopt;
        xcb_get_property_reply_t *r = xcb_get_property_reply(
                m_c, xcb_get_property(m_c, 0, child, m_atoms->aware, XCB_ATOM_ATOM, 0, 1), nullptr);
        const bool aware = r && r->format == 32 && xcb_get_property_value_length(r) == 4;
        const std::uint32_t version = aware ? *static_cast<const std::uint32_t *>(xcb_get_property_value(r)) : 0;
        std::free(r);
        if (aware && version >= 3)
            return std::pair{child, version};
        w = child;
    }
    return std::nullopt;
}

Point Xdnd::pointIn(xcb_window_t window, std::int16_t rootX, std::int16_t rootY) const
{
    xcb_translate_coordinates_reply_t *t =
            xcb_translate_coordinates_reply(m_c, xcb_translate_coordinates(m_c, m_root, window, rootX, rootY), nullptr);
    const Point p = t ? Point{t->dst_x / m_scale, t->dst_y / m_scale} : Point{};
    std::free(t);
    return p;
}

std::vector<std::string> Xdnd::namesOf(const std::vector<xcb_atom_t> &atoms) const
{
    std::vector<xcb_get_atom_name_cookie_t> cookies;
    for (xcb_atom_t a : atoms)
        cookies.push_back(xcb_get_atom_name(m_c, a));
    std::vector<std::string> names;
    for (xcb_get_atom_name_cookie_t c : cookies) {
        xcb_get_atom_name_reply_t *r = xcb_get_atom_name_reply(m_c, c, nullptr);
        names.emplace_back(r ? std::string(xcb_get_atom_name_name(r), std::size_t(xcb_get_atom_name_name_length(r)))
                             : std::string());
        std::free(r);
    }
    return names;
}

xcb_atom_t Xdnd::atomOf(const std::string &name) const
{
    return internAtom(m_c, name);
}

xcb_atom_t Xdnd::actionAtom(DropAction action) const
{
    switch (action) {
    case DropAction::Copy: return m_atoms->copy;
    case DropAction::Move: return m_atoms->move;
    case DropAction::Link: return m_atoms->link;
    case DropAction::None: break;
    }
    return XCB_ATOM_NONE;
}

DropActions Xdnd::actionsOf(xcb_atom_t atom) const
{
    for (DropAction a : {DropAction::Copy, DropAction::Move, DropAction::Link})
        if (atom != XCB_ATOM_NONE && atom == actionAtom(a))
            return DropActions(a);
    return 0;
}

} // namespace brulion::atrament::x11
