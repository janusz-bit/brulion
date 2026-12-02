#include "devicepublisher.h"

#include "deviceaccess.h"

#include <QTimer>

using namespace Qt::StringLiterals;

namespace brulion::shell {

struct DevicePublisher::Link {
    Host host;
    bool old = false; // the host lists no devices (an older one): left alone until retryAt
    QDateTime retryAt;
    bool polling = false; // its inbox's long poll is on its way
    QStringList watch;    // the conversations others follow there
};

DevicePublisher::DevicePublisher(QObject *parent)
    : QObject(parent)
    , m_now([] { return QDateTime::currentDateTimeUtc(); })
    , m_soon(new QTimer(this))
    , m_periodic(new QTimer(this))
{
    m_soon->setSingleShot(true);
    m_soon->setInterval(MinIntervalMs);
    connect(m_soon, &QTimer::timeout, this, [this] {
        for (Link *l : std::as_const(m_links))
            publish(l);
    });
    m_periodic->setInterval(RepublishMs);
    connect(m_periodic, &QTimer::timeout, this, [this] {
        for (Link *l : std::as_const(m_links))
            publish(l);
    });
}

DevicePublisher::~DevicePublisher()
{
    *m_alive = false;
    qDeleteAll(m_links);
}

QString DevicePublisher::methodFor(const QString &endpoint)
{
    static const QHash<QString, QString> methods{
            {u"chats/send"_s, u"chatSend"_s},     {u"chats/start"_s, u"chatStart"_s},
            {u"chats/stop"_s, u"chatStop"_s},     {u"chats/answer"_s, u"chatAnswer"_s},
            {u"chats/option"_s, u"chatOption"_s}, {u"chats/resume"_s, u"chatResume"_s}};
    return methods.value(endpoint);
}

DevicePublisher::Link *DevicePublisher::linkOf(const QString &url) const
{
    for (Link *l : m_links)
        if (l->host.url == url)
            return l;
    return nullptr;
}

void DevicePublisher::setHosts(const QList<Host> &hosts)
{
    for (auto it = m_links.begin(); it != m_links.end();) {
        if (hosts.contains((*it)->host)) {
            ++it;
            continue;
        }
        delete *it;
        it = m_links.erase(it);
    }
    for (const Host &h : hosts) {
        if (linkOf(h.url))
            continue;
        auto *l = new Link{h, false, {}, false, {}};
        m_links << l;
        publish(l);
    }
    if (m_links.isEmpty())
        m_periodic->stop();
    else if (!m_periodic->isActive())
        m_periodic->start();
}

void DevicePublisher::setAllow(const QHash<QString, acp::Scopes> &allow)
{
    if (allow == m_allow)
        return;
    m_allow = allow;
    changed();
}

void DevicePublisher::setActive(bool active, const QDateTime &lastActive)
{
    if (active == m_active && lastActive == m_lastActive)
        return;
    m_active = active;
    m_lastActive = lastActive;
    changed();
}

void DevicePublisher::changed()
{
    if (!m_soon->isActive())
        m_soon->start();
}

void DevicePublisher::setWatch(Link *l, const QStringList &watch)
{
    if (watch == l->watch)
        return;
    l->watch = watch;
    changed();
}

acp::DevicePublication DevicePublisher::publication(const Link *to) const
{
    acp::DevicePublication p;
    if (m_live) {
        p.chats = acp::RemoteChats::fromJson(m_live(QString())).value_or(acp::RemoteChats{});
        p.chats.detail.reset();
        QStringList followed; // (every host's, once)
        for (const Link *l : m_links)
            for (const QString &path : l->watch)
                if (!followed.contains(path, Qt::CaseInsensitive) && followed.size() < acp::MaxWatched)
                    followed << path;
        for (const QString &path : std::as_const(followed)) {
            const std::optional<acp::RemoteChats> with = acp::RemoteChats::fromJson(m_live(path));
            if (with && with->detail && with->detail->path.compare(path, Qt::CaseInsensitive) == 0)
                p.details << *with->detail;
        }
    }
    p.kind = m_kind;
    p.active = m_active;
    p.lastActive = m_lastActive;
    p.allow = allowFor(m_allow, to->host.url);
    return p;
}

void DevicePublisher::publish(Link *l)
{
    sync::HttpTransport *t = transport();
    if (!t || (l->old && m_now() < l->retryAt))
        return;
    const std::weak_ptr<bool> alive = m_alive;
    const QString url = l->host.url;
    acp::publishDevice(t, QUrl(url), l->host.token, publication(l),
                       [this, alive, url](const QStringList &watch, const acp::RemoteError &e) {
                           if (Link *link = alive.expired() ? nullptr : linkOf(url))
                               published(link, watch, e);
                       });
}

void DevicePublisher::published(Link *l, const QStringList &watch, const acp::RemoteError &e)
{
    if (e.status == 404) { // (an older host: no devices there)
        l->old = true;
        l->retryAt = m_now().addMSecs(RetryOldMs);
        return;
    }
    l->old = false;
    if (e.failed()) {
        const std::weak_ptr<bool> alive = m_alive;
        QTimer::singleShot(RetryMs, this, [this, alive, url = l->host.url] {
            if (Link *again = alive.expired() ? nullptr : linkOf(url))
                publish(again);
        });
        return;
    }
    setWatch(l, watch);
    if (!l->polling)
        pollInbox(l);
}

void DevicePublisher::pollInbox(Link *l)
{
    sync::HttpTransport *t = transport();
    if (!t)
        return;
    l->polling = true;
    const std::weak_ptr<bool> alive = m_alive;
    const QString url = l->host.url;
    acp::fetchInbox(t, QUrl(url), l->host.token, acp::InboxWaitSeconds,
                    [this, alive, url](const QList<acp::InboxRequest> &requests, const QStringList &watch,
                                       const acp::RemoteError &e) {
                        if (Link *link = alive.expired() ? nullptr : linkOf(url))
                            polled(link, requests, watch, e);
                    });
}

void DevicePublisher::polled(Link *l, const QList<acp::InboxRequest> &requests, const QStringList &watch,
                             const acp::RemoteError &e)
{
    l->polling = false;
    if (e.failed())
        return; // (asked again with the next publication)
    setWatch(l, watch);
    for (const acp::InboxRequest &r : requests)
        handle(l, r);
    if (!l->polling)
        pollInbox(l);
}

void DevicePublisher::handle(Link *l, const acp::InboxRequest &request)
{
    sync::HttpTransport *t = transport();
    const QString method = methodFor(request.endpoint);
    const Host host = l->host;
    const std::weak_ptr<bool> alive = m_alive;
    const auto report = [alive, t, host, id = request.id](const acp::RemoteError &error,
                                                          const QJsonObject &result = QJsonObject()) {
        if (!alive.expired() && t)
            acp::reportInboxDone(t, QUrl(host.url), host.token, id, error, [](const acp::RemoteError &) { }, result);
    };
    if (method.isEmpty() || !m_dispatch) {
        report({acp::RemoteError::Kind::Refused, 404, u"not_found"_s, u"No such request here"_s});
        return;
    }
    QJsonObject params = request.body;
    params.remove(u"from"_s); // (the host's word of who asked: not the method's)
    // (What the method answered goes back to the device that asked: a new conversation's path.)
    m_dispatch(method, params, [report](const Answer &answer) {
        report(answer.ok ? acp::RemoteError()
                         : acp::RemoteError{acp::RemoteError::Kind::Refused, 409, answer.code, answer.message},
               answer.ok ? answer.result : QJsonObject());
    });
}

} // namespace brulion::shell
