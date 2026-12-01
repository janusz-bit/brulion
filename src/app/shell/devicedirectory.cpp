#include "devicedirectory.h"

#include "acp/hostoffer.h"

#include <QTimer>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

/// `url` is `host`'s own address (`device` ""), or that of a device it relays.
bool sameAddress(const QString &url, const QString &host, const QString &device)
{
    const QUrl given(url);
    return acp::deviceOf(given) == device
           && acp::normalizeRemoteBase(acp::hostAddressOf(given).toString()) == acp::normalizeRemoteBase(host);
}

/// The conversations ComputerChats follows of `host` (or of the device it relays).
QList<acp::RemoteChat> chatsOf(const QList<ComputerChats::Chat> &hostChats, const QString &host, const QString &device)
{
    QList<acp::RemoteChat> out;
    for (const ComputerChats::Chat &c : hostChats)
        if (sameAddress(c.url, host, device))
            out << c.row;
    return out;
}

/// `d` is a device the host relays: not the host itself, not this device (`you`, publishing there).
bool relays(const acp::RemoteDevices &list, const acp::RemoteDevice &d)
{
    return d.id != u"host" && d.id != list.you;
}

/// A relayed device as the list shows it.
DeviceSnapshot relayedSnapshot(const QString &url, const acp::RemoteDevice &d, const QList<acp::RemoteChat> &chats,
                               const QDateTime &now)
{
    DeviceSnapshot s;
    s.id = url + u'#' + d.id;
    s.name = d.name;
    s.kind = d.kind;
    s.lastSeen = d.lastSeen;
    s.lastActive = d.lastActive;
    s.connection = acp::connectionName(acp::connectionOf(d.lastSeen, d.active, now));
    s.scopes = d.scopes;
    s.chats = chats;
    return s;
}

/// A host as the list shows it: its app's conversations (ComputerChats'), its state.
DeviceSnapshot hostSnapshot(const DeviceDirectory::Host &h, const DeviceDirectory::Heard &heard,
                            const QList<ComputerChats::Chat> &hostChats)
{
    DeviceSnapshot s;
    s.id = h.url + u"#host"_s;
    s.name = h.name;
    s.kind = acp::DeviceKind::Computer;
    s.lastSeen = heard.heardAt;
    s.lastActive = heard.heardAt;
    for (const acp::RemoteDevice &d : heard.list.devices)
        if (d.id == u"host" && d.lastActive.isValid())
            s.lastActive = d.lastActive;
    s.connection = !heard.reached ? u"offline"_s : heard.appRuns || !heard.devices ? u"online"_s : u"appClosed"_s;
    s.chats = chatsOf(hostChats, h.url, QString());
    return s;
}

} // namespace

DeviceDirectory::DeviceDirectory(QObject *parent)
    : QObject(parent)
    , m_now([] { return QDateTime::currentDateTimeUtc(); })
    , m_timer(new QTimer(this))
    , m_threads(new DeviceThreads(this))
    , m_activeThreads(new ActiveThreads(this))
{
    m_activeThreads->setSourceModel(m_threads);
    m_timer->setInterval(ListIntervalMs);
    connect(m_timer, &QTimer::timeout, this, [this] {
        for (const Host &h : std::as_const(m_hosts))
            askDevices(h);
    });
}

DeviceDirectory::~DeviceDirectory()
{
    *m_alive = false;
}

void DeviceDirectory::setHosts(const QList<Host> &hosts)
{
    if (hosts == m_hosts || m_sample)
        return;
    m_hosts = hosts;
    QHash<QString, Heard> kept;
    for (const Host &h : std::as_const(m_hosts))
        if (m_heard.contains(h.url))
            kept.insert(h.url, m_heard.value(h.url));
    m_heard = kept;
    if (m_active)
        for (const Host &h : std::as_const(m_hosts))
            askDevices(h);
    refresh();
}

void DeviceDirectory::setOffers(const QList<Offer> &offers)
{
    if (offers == m_offers || m_sample)
        return;
    m_offers = offers;
    refresh();
}

void DeviceDirectory::setThisDevice(const QString &name, acp::DeviceKind kind)
{
    m_name = name;
    m_kind = kind;
    refresh();
}

void DeviceDirectory::setActive(bool active)
{
    if (active == m_active)
        return;
    m_active = active;
    if (!m_active) {
        m_timer->stop();
        return;
    }
    m_timer->start();
    for (const Host &h : std::as_const(m_hosts))
        askDevices(h);
}

void DeviceDirectory::setHeard(const QString &url, const Heard &heard)
{
    m_heard.insert(url, heard);
}

void DeviceDirectory::askDevices(const Host &host)
{
    sync::HttpTransport *t = transport();
    if (!t || m_sample || m_oldUntil.value(host.url) > m_now())
        return;
    const std::weak_ptr<bool> alive = m_alive;
    acp::fetchRemoteDevices(t, QUrl(host.url), host.token,
                            [this, alive, host](const acp::RemoteDevices &devices, const acp::RemoteError &e) {
                                if (alive.expired() || !m_hosts.contains(host))
                                    return;
                                Heard &h = m_heard[host.url];
                                if (e.status == 404) { // (an older host: one device, asked no more for a while)
                                    m_oldUntil.insert(host.url, m_now().addMSecs(RetryOldMs));
                                    h.reached = true;
                                    h.devices = false;
                                } else if (e.failed()) {
                                    h.reached = false; // (its devices' last state kept)
                                } else {
                                    h.reached = true;
                                    h.devices = true;
                                    h.heardAt = m_now();
                                    h.list = devices;
                                    h.appRuns = false;
                                    for (const acp::RemoteDevice &d : devices.devices) {
                                        if (d.id == u"host")
                                            h.appRuns = d.app;
                                    }
                                }
                                const QList<ComputerChats::Computer> relayedNow = relayed();
                                if (relayedNow != m_relayed) {
                                    m_relayed = relayedNow;
                                    Q_EMIT relayedChanged();
                                }
                                refresh();
                            });
}

void DeviceDirectory::showSample(const QDateTime &now)
{
    const QString nixos = u"http://nixos.example:8790"_s;
    m_sample = false;
    setHosts({{nixos, QString(), u"nixos"_s}});
    m_sample = true;
    const auto chat = [](const QString &name, const QString &state, const QString &project) {
        acp::RemoteChat c;
        c.path = u"AI/"_s + name + u".md"_s;
        c.name = name;
        c.state = state;
        c.project = project;
        return c;
    };
    acp::RemoteDevice host;
    host.id = u"host"_s;
    host.app = true;
    acp::RemoteDevice phone;
    phone.id = u"dev_phone"_s;
    phone.name = u"Pixel"_s;
    phone.kind = acp::DeviceKind::Phone;
    phone.lastSeen = now.addSecs(-30);
    phone.lastActive = now.addSecs(-30);
    acp::RemoteDevice browser;
    browser.id = u"dev_browser"_s;
    browser.name = u"Chrome"_s;
    browser.kind = acp::DeviceKind::Browser;
    browser.lastSeen = now.addDays(-3);
    Heard heard;
    heard.reached = heard.devices = heard.appRuns = true;
    heard.heardAt = now;
    heard.list.devices = {host, phone, browser};
    heard.chats.insert(phone.id, {chat(u"Przypomnienie o fakturze"_s, u"asking"_s, QString())});
    m_heard.insert(nixos, heard);
    m_hostChats = [nixos, chat] {
        return QList<ComputerChats::Chat>{{chat(u"Popraw testy"_s, u"running"_s, u"sklep"_s), nixos, u"nixos"_s}};
    };
    m_offers = {{u"http://stary.example:8790"_s, u"stary"_s}};
    refresh();
}

bool DeviceDirectory::anotherInUse(const QDateTime &mine) const
{
    const QDateTime now = m_now();
    for (const Heard &h : m_heard)
        for (const acp::RemoteDevice &d : h.list.devices)
            if (d.lastActive.isValid() && (!mine.isValid() || d.lastActive > mine)
                && d.lastActive.msecsTo(now) <= acp::OnlineMs)
                return true;
    return false;
}

QList<ComputerChats::Computer> DeviceDirectory::relayed() const
{
    QList<ComputerChats::Computer> out;
    for (const Host &h : m_hosts) {
        const auto heard = m_heard.constFind(h.url);
        if (heard == m_heard.cend())
            continue;
        for (const acp::RemoteDevice &d : heard->list.devices)
            if (relays(heard->list, d))
                out.append({acp::deviceAddress(QUrl(h.url), d.id).toString(), h.token, d.name});
    }
    return out;
}

void DeviceDirectory::refresh()
{
    DeviceSnapshot self;
    self.id = u"this"_s;
    self.name = m_name;
    self.kind = m_kind;
    self.thisDevice = true;
    self.lastSeen = m_now();
    self.lastActive = m_now();
    if (m_localChats)
        self.chats = m_localChats();
    m_threads->setDevices(snapshots(self, m_hosts, m_heard, m_hostChats ? m_hostChats() : QList<ComputerChats::Chat>(),
                                    m_offers, m_now()));
}

QList<DeviceSnapshot> DeviceDirectory::snapshots(const DeviceSnapshot &self, const QList<Host> &hosts,
                                                 const QHash<QString, Heard> &heard,
                                                 const QList<ComputerChats::Chat> &hostChats,
                                                 const QList<Offer> &offers, const QDateTime &now)
{
    QList<DeviceSnapshot> out{self};
    QList<DeviceSnapshot> relayed;
    QHash<QString, qsizetype> byName; // a device relayed by two hosts: once (its name and kind)
    for (const Host &h : hosts) {
        const Heard hd = heard.value(h.url);
        if (!h.own) // (this app's own server: this device)
            out << hostSnapshot(h, hd, hostChats);
        for (const acp::RemoteDevice &d : hd.list.devices) {
            if (!relays(hd.list, d))
                continue;
            const QString key = acp::deviceKindName(d.kind) + u'/' + d.name;
            // (Its conversations as ComputerChats follows them; what the host said, before.)
            const QList<acp::RemoteChat> followed = chatsOf(hostChats, h.url, d.id);
            const DeviceSnapshot s =
                    relayedSnapshot(h.url, d, followed.isEmpty() ? hd.chats.value(d.id) : followed, now);
            const qsizetype at = byName.value(key, -1);
            if (at < 0) {
                byName.insert(key, relayed.size());
                relayed << s;
            } else if (s.lastSeen > relayed.at(at).lastSeen) {
                relayed[at] = s;
            }
        }
    }
    out << relayed;
    for (const Offer &o : offers) {
        if (std::ranges::any_of(hosts, [&o](const Host &h) { return acp::sameHost(h.url, o.url); }))
            continue;
        DeviceSnapshot s;
        s.id = o.url + u"#offer"_s;
        s.name = o.name;
        s.connection = u"notPaired"_s;
        out << s;
    }
    return out;
}

} // namespace brulion::shell
