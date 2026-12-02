#include "acpdevices.h"

#include "acphost.h"

#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSaveFile>
#include <QTimer>

#include <algorithm>
#include <optional>

using namespace Qt::StringLiterals;

namespace brulion::cli {

struct AcpDevices::ChatsWaiter {
    QString asker;
    QString path;
    http::Reply reply;
    QTimer *timer = nullptr;
};

struct AcpDevices::Device {
    acp::DevicePublication last;
    bool published = false;
    QDateTime lastSeen;
    QList<acp::InboxRequest> queued;
    std::optional<http::Reply> poll; // its inbox's long poll
    QTimer *pollTimer = nullptr;
    QList<ChatsWaiter *> waiters; // GET chats?device= waiting for a newer publication
    QHash<QString, QDateTime> watched; // a conversation others follow (by its path's lower case) → until
    QHash<QString, QString> watchedPath; // … its path as asked
};

struct AcpDevices::Pending {
    QString device;
    http::Reply reply;
    QTimer *timer = nullptr;
};

namespace {

/// A publication's conversations as an asker sees them: the detail only of the one it asked about.
QJsonObject chatsFor(const acp::DevicePublication &p, const QString &path)
{
    acp::RemoteChats chats = p.chats;
    chats.detail.reset();
    for (const acp::RemoteChatDetail &d : p.details)
        if (!path.isEmpty() && d.path.compare(path, Qt::CaseInsensitive) == 0)
            chats.detail = d;
    return chats.toJson();
}

} // namespace

AcpDevices::AcpDevices(QString stateFolder, std::function<QDateTime()> now, QObject *parent)
    : QObject(parent), m_folder(std::move(stateFolder)), m_now(std::move(now))
{
    load();
}

AcpDevices::~AcpDevices()
{
    keepDevices({});
}

AcpDevices::Device &AcpDevices::device(const QString &id)
{
    Device *&d = m_devices[id];
    if (!d)
        d = new Device;
    return *d;
}

bool AcpDevices::knows(const QString &device) const
{
    const Device *d = m_devices.value(device);
    return d && d->published;
}

acp::Scopes AcpDevices::allowed(const Asker &asker, const Device &d) const
{
    return asker.scopes & d.last.allow.value(asker.id, d.last.allow.value(u"*"_s));
}

http::Response AcpDevices::list(const Asker &asker, acp::RemoteDevice self, const QHash<QString, QString> &paired) const
{
    acp::RemoteDevices out;
    out.you = asker.id;
    self.scopes = asker.scopes;
    out.devices << self;
    for (auto it = m_devices.begin(); it != m_devices.end() && out.devices.size() < acp::MaxDevices; ++it) {
        const Device &d = *it.value();
        if (!d.published || !paired.contains(it.key()))
            continue;
        acp::RemoteDevice r;
        r.id = it.key();
        r.name = paired.value(it.key());
        r.kind = d.last.kind;
        r.active = d.last.active;
        r.lastSeen = d.lastSeen;
        r.lastActive = d.last.lastActive;
        r.features = {QString(acp::ChatsFeature)};
        r.scopes = allowed(asker, d);
        out.devices << r;
    }
    return http::Response::json(200, out.toJson());
}

http::Response AcpDevices::publish(const QString &id, const QJsonObject &body)
{
    std::optional<acp::DevicePublication> p = acp::DevicePublication::fromJson(body);
    if (!p)
        return apiError(400, u"bad_request"_s, u"A publication needs its conversations' revision"_s);
    Device &d = device(id);
    const bool changed = !d.published || d.last != *p;
    d.last = std::move(*p);
    d.published = true;
    d.lastSeen = m_now();
    if (changed) {
        save(id, d);
        answerWaiters(d);
    }
    return http::Response::json(200, QJsonObject{{u"watch"_s, QJsonArray::fromStringList(watching(d))}});
}

void AcpDevices::inbox(const QString &id, int waitSeconds, const http::Reply &reply)
{
    Device &d = device(id);
    d.lastSeen = m_now();
    if (d.poll && d.poll->alive()) // (a newer poll wins)
        d.poll->send(http::Response::json(
                200, QJsonObject{{u"requests"_s, QJsonArray()}, {u"watch"_s, QJsonArray::fromStringList(watching(d))}}));
    d.poll = reply;
    if (!d.queued.isEmpty() || waitSeconds <= 0) {
        answerPoll(d);
        return;
    }
    if (!d.pollTimer) {
        d.pollTimer = new QTimer(this);
        d.pollTimer->setSingleShot(true);
        Device *self = &d;
        connect(d.pollTimer, &QTimer::timeout, this, [this, self] { answerPoll(*self); });
    }
    d.pollTimer->start(std::clamp(waitSeconds, 0, acp::InboxWaitSeconds) * 1000);
}

void AcpDevices::answerPoll(Device &d)
{
    if (d.pollTimer)
        d.pollTimer->stop();
    if (!d.poll)
        return;
    QJsonArray requests;
    while (!d.queued.isEmpty() && requests.size() < acp::MaxInboxRequests)
        requests << d.queued.takeFirst().toJson();
    if (d.poll->alive())
        d.poll->send(http::Response::json(
                200, QJsonObject{{u"requests"_s, requests}, {u"watch"_s, QJsonArray::fromStringList(watching(d))}}));
    d.poll.reset();
}

QStringList AcpDevices::watching(const Device &d) const
{
    const QDateTime now = m_now();
    QList<std::pair<QDateTime, QString>> live;
    for (auto it = d.watched.begin(); it != d.watched.end(); ++it)
        if (it.value() > now)
            live.append({it.value(), d.watchedPath.value(it.key())});
    std::ranges::sort(live, [](const auto &a, const auto &b) { return a.first > b.first || (a.first == b.first && a.second < b.second); });
    QStringList out;
    for (const auto &[until, path] : live)
        if (out.size() < acp::MaxWatched)
            out << path;
    return out;
}

void AcpDevices::follow(Device &d, const QString &path, int waitSeconds)
{
    if (!acp::isRemoteChatPath(path))
        return;
    const bool added = !watching(d).contains(path, Qt::CaseInsensitive);
    d.watched.insert(path.toLower(), m_now().addMSecs(std::max(waitSeconds, 0) * 1000LL + WatchKeepMs));
    d.watchedPath.insert(path.toLower(), path);
    if (added && d.poll)
        answerPoll(d); // (it learns at once whose detail to publish)
}

http::Response AcpDevices::done(const QString &id, const QJsonObject &body)
{
    const QString request = body.value(u"id"_s).toString();
    const Pending *p = m_pending.value(request);
    if (!p || p->device != id)
        return apiError(404, u"not_found"_s, u"No such request waits for this device"_s);
    device(id).lastSeen = m_now();
    if (body.value(u"ok"_s).toBool()) {
        // (What the device's app answered — a new conversation's path — goes to the device that
        // asked, bounded; `done` always.)
        QJsonObject answer;
        if (const QJsonValue result = body.value(u"result"_s); result.isObject()
            && QJsonDocument(result.toObject()).toJson(QJsonDocument::Compact).size() <= acp::MaxInboxResultBytes)
            answer = result.toObject();
        answer.insert(u"done"_s, true);
        finish(request, http::Response::json(200, answer));
    }
    else
        finish(request, apiError(409, body.value(u"code"_s).toString(u"refused"_s).left(64),
                                 body.value(u"message"_s).toString().left(500)));
    return http::Response::json(200, QJsonObject{});
}

void AcpDevices::finish(const QString &request, http::Response response)
{
    Pending *p = m_pending.take(request);
    if (!p)
        return;
    p->timer->deleteLater(); // (finish() may run in its own timeout)
    if (p->reply.alive())
        p->reply.send(std::move(response));
    delete p;
}

void AcpDevices::chats(const Asker &asker, const QString &id, qint64 since, int waitSeconds, const QString &path,
                       const http::Reply &reply)
{
    Device *d = m_devices.value(id);
    if (!d || !d->published) {
        reply.send(apiError(404, u"no_device"_s, u"No such device publishes here"_s));
        return;
    }
    if (!allowed(asker, *d).testFlag(acp::Scope::See)) {
        reply.send(apiError(403, u"scope"_s, u"see"_s));
        return;
    }
    follow(*d, path, waitSeconds);
    if (since < d->last.chats.revision || waitSeconds <= 0) {
        reply.send(http::Response::json(200, chatsFor(d->last, path)));
        return;
    }
    auto *w = new ChatsWaiter{asker.id, path, reply, new QTimer(this)};
    w->timer->setSingleShot(true);
    connect(w->timer, &QTimer::timeout, this, [this, id, w] {
        Device *dev = m_devices.value(id);
        if (dev)
            dev->waiters.removeOne(w);
        if (w->reply.alive() && dev)
            w->reply.send(http::Response::json(200, chatsFor(dev->last, w->path)));
        w->timer->deleteLater();
        delete w;
    });
    w->timer->start(waitSeconds * 1000);
    d->waiters << w;
}

void AcpDevices::answerWaiters(Device &d)
{
    for (ChatsWaiter *w : std::exchange(d.waiters, {})) {
        if (w->reply.alive())
            w->reply.send(http::Response::json(200, chatsFor(d.last, w->path)));
        delete w->timer;
        delete w;
    }
}

void AcpDevices::relay(const Asker &asker, const QString &id, const QString &endpoint, const QJsonObject &body,
                       const http::Reply &reply)
{
    Device *d = m_devices.value(id);
    if (!d || !d->published) {
        reply.send(apiError(404, u"no_device"_s, u"No such device publishes here"_s));
        return;
    }
    const std::optional<acp::Scope> needed = acp::scopeFor(endpoint);
    if (!needed || *needed == acp::Scope::See) {
        reply.send(apiError(404, u"not_found"_s, u"No such request for a device"_s));
        return;
    }
    if (!allowed(asker, *d).testFlag(*needed)) {
        reply.send(apiError(403, u"scope"_s, acp::scopeNames(*needed).value(0)));
        return;
    }
    const QString request = u"req_"_s + QString::number(m_next++);
    QJsonObject b = body;
    b.remove(u"device"_s);
    b.insert(u"from"_s, asker.id);
    d->queued << acp::InboxRequest{request, endpoint, b};
    auto *p = new Pending{id, reply, new QTimer(this)};
    p->timer->setSingleShot(true);
    connect(p->timer, &QTimer::timeout, this, [this, request] {
        finish(request, apiError(504, u"device_asleep"_s, u"The device did not answer: it may be asleep"_s));
    });
    p->timer->start(m_relayWaitSeconds * 1000);
    m_pending.insert(request, p);
    if (d->poll)
        answerPoll(*d);
}

void AcpDevices::keepDevices(const QStringList &paired)
{
    for (auto it = m_devices.begin(); it != m_devices.end();) {
        if (paired.contains(it.key())) {
            ++it;
            continue;
        }
        Device *d = it.value();
        if (d->poll && d->poll->alive())
            d->poll->send(apiError(401, u"unpaired"_s, u"This device is not paired any more"_s));
        answerWaiters(*d);
        delete d->pollTimer;
        if (!m_folder.isEmpty())
            QFile::remove(QDir(m_folder).filePath(it.key() + u".json"_s));
        delete d;
        it = m_devices.erase(it);
    }
    const QList<QString> requests = m_pending.keys();
    for (const QString &request : requests)
        if (!paired.contains(m_pending.value(request)->device))
            finish(request, apiError(404, u"no_device"_s, u"The device was unpaired"_s));
}

void AcpDevices::save(const QString &id, const Device &d) const
{
    if (m_folder.isEmpty() || !QDir().mkpath(m_folder))
        return;
    QJsonObject o = d.last.toJson();
    o.insert(u"lastSeen"_s, d.lastSeen.toString(Qt::ISODateWithMs));
    QSaveFile f(QDir(m_folder).filePath(id + u".json"_s));
    if (f.open(QIODevice::WriteOnly)) {
        f.write(QJsonDocument(o).toJson(QJsonDocument::Compact));
        f.commit();
    }
}

void AcpDevices::load()
{
    if (m_folder.isEmpty())
        return;
    const QDir dir(m_folder);
    const QStringList files = dir.entryList({u"*.json"_s}, QDir::Files);
    for (const QString &file : files) {
        QFile f(dir.filePath(file));
        if (f.size() > 16 * 1024 * 1024 || !f.open(QIODevice::ReadOnly))
            continue;
        const QJsonObject o = QJsonDocument::fromJson(f.readAll()).object();
        std::optional<acp::DevicePublication> p = acp::DevicePublication::fromJson(o);
        const QString id = file.chopped(5);
        if (!p || acp::RemoteDevice::fromJson({{u"id"_s, id}}) == std::nullopt)
            continue;
        Device &d = device(id);
        d.last = std::move(*p);
        d.published = true;
        d.lastSeen = QDateTime::fromString(o.value(u"lastSeen"_s).toString(), Qt::ISODateWithMs).toUTC();
    }
}

} // namespace brulion::cli
