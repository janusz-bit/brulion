#include "devicepublisher.h"

#include <QTimer>

using namespace Qt::StringLiterals;

namespace brulion::shell {

struct DevicePublisher::Link {
    Host host;
    bool old = false; // the host lists no devices (an older one): left alone until retryAt
    QDateTime retryAt;
    bool polling = false; // its inbox's long poll is on its way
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
        auto *l = new Link{h, false, {}, false};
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

acp::DevicePublication DevicePublisher::publication() const
{
    acp::DevicePublication p;
    if (m_live)
        p.chats = acp::RemoteChats::fromJson(m_live()).value_or(acp::RemoteChats{});
    p.kind = m_kind;
    p.active = m_active;
    p.lastActive = m_lastActive;
    p.allow = m_allow;
    return p;
}

void DevicePublisher::publish(Link *l)
{
    sync::HttpTransport *t = transport();
    if (!t || (l->old && m_now() < l->retryAt))
        return;
    const std::weak_ptr<bool> alive = m_alive;
    const QString url = l->host.url;
    acp::publishDevice(t, QUrl(url), l->host.token, publication(), [this, alive, url](const acp::RemoteError &e) {
        Link *link = alive.expired() ? nullptr : linkOf(url);
        if (!link)
            return;
        if (e.status == 404) { // (an older host: no devices there)
            link->old = true;
            link->retryAt = m_now().addMSecs(RetryOldMs);
            return;
        }
        link->old = false;
        if (e.failed()) {
            QTimer::singleShot(RetryMs, this, [this, alive, url] {
                if (Link *again = alive.expired() ? nullptr : linkOf(url))
                    publish(again);
            });
            return;
        }
        if (!link->polling)
            pollInbox(link);
    });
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
                    [this, alive, url](const QList<acp::InboxRequest> &requests, const acp::RemoteError &e) {
                        Link *link = alive.expired() ? nullptr : linkOf(url);
                        if (!link)
                            return;
                        link->polling = false;
                        if (e.failed())
                            return; // (asked again with the next publication)
                        for (const acp::InboxRequest &r : requests)
                            handle(link, r);
                        if (!link->polling)
                            pollInbox(link);
                    });
}

void DevicePublisher::handle(Link *l, const acp::InboxRequest &request)
{
    sync::HttpTransport *t = transport();
    const QString method = methodFor(request.endpoint);
    const Host host = l->host;
    const std::weak_ptr<bool> alive = m_alive;
    const auto report = [alive, t, host, id = request.id](const acp::RemoteError &error) {
        if (!alive.expired() && t)
            acp::reportInboxDone(t, QUrl(host.url), host.token, id, error, [](const acp::RemoteError &) { });
    };
    if (method.isEmpty() || !m_dispatch) {
        report({acp::RemoteError::Kind::Refused, 404, u"not_found"_s, u"No such request here"_s});
        return;
    }
    QJsonObject params = request.body;
    params.remove(u"from"_s); // (the host's word of who asked: not the method's)
    m_dispatch(method, params, [report](const Answer &answer) {
        report(answer.ok ? acp::RemoteError()
                         : acp::RemoteError{acp::RemoteError::Kind::Refused, 409, answer.code, answer.message});
    });
}

} // namespace brulion::shell
