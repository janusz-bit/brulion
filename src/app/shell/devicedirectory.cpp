#include "devicedirectory.h"

#include <QTimer>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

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
    for (const ComputerChats::Chat &c : hostChats)
        if (c.url == h.url)
            s.chats << c.row;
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
    if (hosts == m_hosts)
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
    if (offers == m_offers)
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
    if (!t || m_oldUntil.value(host.url) > m_now())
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
                                        else if (d.id != host.myId && !m_revisions.contains(host.url + u'#' + d.id))
                                            askChats(host, d.id, -1);
                                    }
                                }
                                refresh();
                            });
}

void DeviceDirectory::askChats(const Host &host, const QString &device, qint64 since)
{
    sync::HttpTransport *t = transport();
    if (!t)
        return;
    const QString key = host.url + u'#' + device;
    m_revisions.insert(key, since);
    const std::weak_ptr<bool> alive = m_alive;
    acp::fetchRemoteChats(
            t, QUrl(host.url), host.token, since, since < 0 ? 0 : ComputerChats::WaitSeconds, QString(),
            [this, alive, host, device, key](const acp::RemoteChats &chats, const acp::RemoteError &e) {
                if (alive.expired())
                    return;
                if (e.failed() || !m_hosts.contains(host)) {
                    m_revisions.remove(key); // (asked again with the next list)
                    return;
                }
                m_heard[host.url].chats.insert(device, chats.chats);
                refresh();
                if (m_active)
                    askChats(host, device, chats.revision);
                else
                    m_revisions.remove(key);
            },
            device);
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
        out << hostSnapshot(h, hd, hostChats);
        for (const acp::RemoteDevice &d : hd.list.devices) {
            if (d.id == u"host" || (!h.myId.isEmpty() && d.id == h.myId))
                continue;
            const QString key = acp::deviceKindName(d.kind) + u'/' + d.name;
            const DeviceSnapshot s = relayedSnapshot(h.url, d, hd.chats.value(d.id), now);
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
        if (std::ranges::any_of(hosts, [&o](const Host &h) { return h.url == o.url; }))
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
