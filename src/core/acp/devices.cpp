#include "acp/devices.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QSet>
#include <QUrl>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::acp {

namespace {

constexpr qsizetype MaxIdLength = 64;
constexpr qsizetype MaxNameLength = 64;
constexpr qsizetype MaxFeatures = 16;

// The chats/… requests a publishing device is asked through its inbox (GET chats and chats/page are
// answered by the host from the device's last publication).
constexpr QLatin1StringView InboxEndpoints[] = {"chats/send"_L1,   "chats/start"_L1,  "chats/stop"_L1,
                                                "chats/answer"_L1, "chats/option"_L1, "chats/resume"_L1};

bool validId(const QString &id)
{
    return !id.isEmpty() && id.size() <= MaxIdLength && std::all_of(id.begin(), id.end(), [](QChar c) {
        return (c >= u'a' && c <= u'z') || (c >= u'A' && c <= u'Z') || (c >= u'0' && c <= u'9') || c == u'_'
               || c == u'-';
    });
}

QDateTime dateFrom(const QJsonValue &v)
{
    QDateTime d = QDateTime::fromString(v.toString(), Qt::ISODateWithMs);
    return d.isValid() ? d.toUTC() : QDateTime();
}

QJsonValue dateJson(const QDateTime &d)
{
    return d.isValid() ? QJsonValue(d.toUTC().toString(Qt::ISODateWithMs)) : QJsonValue();
}

QStringList stringsFrom(const QJsonValue &v, qsizetype max)
{
    QStringList out;
    for (const QJsonValue &item : v.toArray()) {
        if (out.size() >= max)
            break;
        if (item.isString() && !item.toString().isEmpty())
            out << item.toString().left(MaxNameLength);
    }
    return out;
}

/// Unknown names dropped (a newer device's scope), the known ones kept.
Scopes scopesOf(const QJsonValue &v)
{
    Scopes out;
    for (const QString &name : stringsFrom(v, 8))
        if (const std::optional<Scopes> s = scopesFrom({name}))
            out |= *s;
    return out;
}

} // namespace

QString deviceKindName(DeviceKind kind)
{
    switch (kind) {
    case DeviceKind::Phone: return u"phone"_s;
    case DeviceKind::Browser: return u"browser"_s;
    case DeviceKind::Computer: break;
    }
    return u"computer"_s;
}

std::optional<DeviceKind> deviceKindFrom(const QString &name)
{
    for (const DeviceKind k : {DeviceKind::Computer, DeviceKind::Phone, DeviceKind::Browser})
        if (deviceKindName(k) == name)
            return k;
    return std::nullopt;
}

QStringList scopeNames(Scopes scopes)
{
    QStringList out;
    if (scopes.testFlag(Scope::See))
        out << u"see"_s;
    if (scopes.testFlag(Scope::Steer))
        out << u"steer"_s;
    if (scopes.testFlag(Scope::Start))
        out << u"start"_s;
    return out;
}

std::optional<Scopes> scopesFrom(const QStringList &names, QString *why)
{
    Scopes out;
    for (const QString &name : names) {
        if (name == u"see")
            out |= Scope::See;
        else if (name == u"steer")
            out |= Scope::Steer;
        else if (name == u"start")
            out |= Scope::Start;
        else {
            if (why)
                *why = name;
            return std::nullopt;
        }
    }
    return out;
}

std::optional<Scope> scopeFor(const QString &endpoint)
{
    if (endpoint == u"chats" || endpoint == u"chats/page")
        return Scope::See;
    if (endpoint == u"chats/start")
        return Scope::Start;
    for (const QLatin1StringView e : InboxEndpoints)
        if (endpoint == e)
            return Scope::Steer;
    return std::nullopt;
}

QString connectionName(DeviceConnection connection)
{
    switch (connection) {
    case DeviceConnection::Online: return u"online"_s;
    case DeviceConnection::Asleep: return u"asleep"_s;
    case DeviceConnection::Offline: break;
    }
    return u"offline"_s;
}

DeviceConnection connectionOf(const QDateTime &lastSeen, bool active, const QDateTime &now)
{
    if (!lastSeen.isValid())
        return DeviceConnection::Offline;
    const qint64 since = lastSeen.msecsTo(now);
    if (since > AsleepMs)
        return DeviceConnection::Offline;
    return active && since <= OnlineMs ? DeviceConnection::Online : DeviceConnection::Asleep;
}

std::optional<RemoteDevice> RemoteDevice::fromJson(const QJsonObject &o)
{
    RemoteDevice d;
    d.id = o.value("id"_L1).toString();
    if (!validId(d.id))
        return std::nullopt;
    d.name = o.value("name"_L1).toString().simplified().left(MaxNameLength);
    d.kind = deviceKindFrom(o.value("kind"_L1).toString()).value_or(DeviceKind::Computer);
    d.app = o.value("app"_L1).toBool(true);
    d.active = o.value("active"_L1).toBool(true);
    d.lastSeen = dateFrom(o.value("lastSeen"_L1));
    d.lastActive = dateFrom(o.value("lastActive"_L1));
    d.features = stringsFrom(o.value("features"_L1), MaxFeatures);
    d.scopes = o.contains("scopes"_L1) ? scopesOf(o.value("scopes"_L1)) : AllScopes;
    return d;
}

QJsonObject RemoteDevice::toJson() const
{
    QJsonObject o{{u"id"_s, id},
                  {u"name"_s, name},
                  {u"kind"_s, deviceKindName(kind)},
                  {u"app"_s, app},
                  {u"active"_s, active},
                  {u"features"_s, QJsonArray::fromStringList(features)},
                  {u"scopes"_s, QJsonArray::fromStringList(scopeNames(scopes))}};
    if (lastSeen.isValid())
        o.insert(u"lastSeen"_s, dateJson(lastSeen));
    if (lastActive.isValid())
        o.insert(u"lastActive"_s, dateJson(lastActive));
    return o;
}

RemoteDevices RemoteDevices::fromJson(const QJsonObject &o)
{
    RemoteDevices out;
    QSet<QString> seen;
    for (const QJsonValue &v : o.value("devices"_L1).toArray()) {
        if (out.devices.size() >= MaxDevices)
            break;
        std::optional<RemoteDevice> d = RemoteDevice::fromJson(v.toObject());
        if (!d || seen.contains(d->id))
            continue;
        seen.insert(d->id);
        out.devices << std::move(*d);
    }
    if (const QString you = o.value("you"_L1).toString(); validId(you))
        out.you = you;
    return out;
}

QJsonObject RemoteDevices::toJson() const
{
    QJsonArray list;
    for (const RemoteDevice &d : devices)
        list << d.toJson();
    QJsonObject o{{u"devices"_s, list}};
    if (!you.isEmpty())
        o.insert(u"you"_s, you);
    return o;
}

std::optional<DevicePublication> DevicePublication::fromJson(const QJsonObject &o)
{
    std::optional<RemoteChats> chats = RemoteChats::fromJson(o);
    if (!chats)
        return std::nullopt;
    DevicePublication p;
    p.chats = std::move(*chats);
    p.kind = deviceKindFrom(o.value("kind"_L1).toString()).value_or(DeviceKind::Phone);
    p.active = o.value("active"_L1).toBool(true);
    p.lastActive = dateFrom(o.value("lastActive"_L1));
    const QJsonObject allow = o.value("allow"_L1).toObject();
    for (auto it = allow.begin(); it != allow.end() && p.allow.size() < MaxDevices; ++it)
        if (validId(it.key()) || it.key() == u"*")
            p.allow.insert(it.key(), scopesOf(it.value()));
    QSet<QString> paths;
    for (const QJsonValue &v : o.value("details"_L1).toArray()) {
        if (p.details.size() >= MaxWatched)
            break;
        std::optional<RemoteChatDetail> d = remoteChatDetailFromJson(v.toObject());
        if (!d || paths.contains(d->path.toLower()))
            continue;
        paths.insert(d->path.toLower());
        p.details << std::move(*d);
    }
    return p;
}

QJsonObject DevicePublication::toJson() const
{
    QJsonObject o = chats.toJson();
    o.insert(u"kind"_s, deviceKindName(kind));
    o.insert(u"active"_s, active);
    if (lastActive.isValid())
        o.insert(u"lastActive"_s, dateJson(lastActive));
    QJsonObject a;
    for (auto it = allow.begin(); it != allow.end(); ++it)
        a.insert(it.key(), QJsonArray::fromStringList(scopeNames(it.value())));
    o.insert(u"allow"_s, a);
    if (!details.isEmpty()) {
        QJsonArray list;
        for (const RemoteChatDetail &d : details)
            list << acp::toJson(d);
        o.insert(u"details"_s, list);
    }
    return o;
}

std::optional<InboxRequest> InboxRequest::fromJson(const QJsonObject &o)
{
    InboxRequest r;
    r.id = o.value("id"_L1).toString();
    r.endpoint = o.value("endpoint"_L1).toString();
    r.body = o.value("body"_L1).toObject();
    if (!validId(r.id) || scopeFor(r.endpoint).value_or(Scope::See) == Scope::See)
        return std::nullopt;
    return r;
}

QJsonObject InboxRequest::toJson() const
{
    return {{u"id"_s, id}, {u"endpoint"_s, endpoint}, {u"body"_s, body}};
}

void fetchRemoteDevices(sync::HttpTransport *transport, const QUrl &base, const QString &token,
                        std::function<void(const RemoteDevices &, const RemoteError &)> done)
{
    transport->send(remoteRequest("GET", base, u"devices"_s, token, nullptr),
                    [done](const sync::HttpResponse &response) {
                        QJsonObject o;
                        const RemoteError e = remoteErrorOf(response, &o);
                        done(e.failed() ? RemoteDevices() : RemoteDevices::fromJson(o), e);
                    });
}

QStringList watchedFrom(const QJsonObject &answer)
{
    QStringList out;
    QSet<QString> seen;
    for (const QJsonValue &v : answer.value("watch"_L1).toArray()) {
        if (out.size() >= MaxWatched)
            break;
        const QString path = v.toString();
        if (!isRemoteChatPath(path) || seen.contains(path.toLower()))
            continue;
        seen.insert(path.toLower());
        out << path;
    }
    return out;
}

void publishDevice(sync::HttpTransport *transport, const QUrl &base, const QString &token,
                   const DevicePublication &publication,
                   std::function<void(const QStringList &, const RemoteError &)> done)
{
    const QJsonObject body = publication.toJson();
    transport->send(remoteRequest("POST", base, u"devices/publish"_s, token, &body),
                    [done](const sync::HttpResponse &response) {
                        QJsonObject o;
                        const RemoteError e = remoteErrorOf(response, &o);
                        done(e.failed() ? QStringList() : watchedFrom(o), e);
                    });
}

void fetchInbox(sync::HttpTransport *transport, const QUrl &base, const QString &token, int waitSeconds,
                std::function<void(const QList<InboxRequest> &, const QStringList &, const RemoteError &)> done)
{
    const int wait = std::clamp(waitSeconds, 0, InboxWaitSeconds);
    sync::HttpRequest request =
            remoteRequest("GET", base, u"devices/inbox?wait="_s + QString::number(wait), token, nullptr);
    request.timeoutMs += wait * 1000; // (the long poll's own wait)
    transport->send(request, [done](const sync::HttpResponse &response) {
        QJsonObject o;
        const RemoteError e = remoteErrorOf(response, &o);
        QList<InboxRequest> requests;
        for (const QJsonValue &v : o.value("requests"_L1).toArray()) {
            if (requests.size() >= MaxInboxRequests)
                break;
            if (std::optional<InboxRequest> r = InboxRequest::fromJson(v.toObject()))
                requests << std::move(*r);
        }
        done(e.failed() ? QList<InboxRequest>() : requests, e.failed() ? QStringList() : watchedFrom(o), e);
    });
}

void reportInboxDone(sync::HttpTransport *transport, const QUrl &base, const QString &token, const QString &id,
                     const RemoteError &error, std::function<void(const RemoteError &)> done, const QJsonObject &result)
{
    QJsonObject body{{u"id"_s, id}, {u"ok"_s, !error.failed()}};
    if (error.failed()) {
        body.insert(u"code"_s, error.code);
        body.insert(u"message"_s, error.detail);
    } else if (!result.isEmpty()
               && QJsonDocument(result).toJson(QJsonDocument::Compact).size() <= MaxInboxResultBytes) {
        body.insert(u"result"_s, result);
    }
    postRemoteChat(transport, base, token, u"devices/done"_s, body, std::move(done));
}

} // namespace brulion::acp
