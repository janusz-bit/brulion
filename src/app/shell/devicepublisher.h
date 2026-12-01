#pragma once
// DevicePublisher — a device that cannot serve (a phone, the browser build: WorkspaceAgents::available()
// is false) shares its own conversations with the user's other devices through the hosts it is
// paired with (docs/CODE.md "The user's devices and their threads", 3. and 4.; core acp/devices.h,
// `acp serve`'s relay): it publishes what it runs (POST devices/publish: chatLive's answer, the app
// in front or not, when it was last used, which devices may see, steer or start there) whenever
// that changes — at most every MinIntervalMs — and every RepublishMs; and it takes what the others
// ask of it from each host's inbox (GET devices/inbox, a long poll) and does it as the app's own
// chat control does for a computer's sharing (chatAnswer, chatSend, chatStart, chatStop, chatOption,
// chatResume: the user's requests, not an agent's), saying each one done or refused (POST
// devices/done). The conversations others follow (each host's `watch`, with its answers) are
// published with their details: the question's options, the answer being written.
//
// What it publishes and how a request is done are given (setLive(), setDispatch(): RemoteControl's
// share grant in process, ChatControl), so it is tested without the app. An older host (404 on
// devices/publish) is asked no more for RetryOldMs; a network gone, again after RetryMs.
//
// Single-threaded (the GUI thread).

#include "acp/devices.h"

#include <QDateTime>
#include <QHash>
#include <QJsonObject>
#include <QList>
#include <QObject>
#include <QString>

#include <functional>
#include <memory>

class QTimer;

namespace brulion::sync {
class HttpTransport;
}

namespace brulion::shell {

class DevicePublisher : public QObject {
    Q_OBJECT
public:
    explicit DevicePublisher(QObject *parent = nullptr);
    ~DevicePublisher() override;

    /// A host this device is paired with.
    struct Host {
        QString url;
        QString token;
        friend bool operator==(const Host &, const Host &) = default;
    };

    static constexpr int MinIntervalMs = 500;
    static constexpr int RepublishMs = 60 * 1000;
    static constexpr int RetryMs = 20 * 1000;
    static constexpr int RetryOldMs = 10 * 60 * 1000;

    /// A control method's answer, as ChatControl gives it: its result, or a failure's code and words.
    struct Answer {
        bool ok = false;
        QJsonObject result;
        QString code;
        QString message;
    };
    using Dispatch = std::function<void(const QString &method, const QJsonObject &params,
                                        std::function<void(const Answer &)> done)>;

    void setTransport(std::function<sync::HttpTransport *()> transport) { m_transport = std::move(transport); }
    void setHosts(const QList<Host> &hosts);
    /// What this device runs now (chatLive's answer: acp::RemoteChats' JSON), with the detail of the
    /// conversation `path` ("" none).
    void setLive(std::function<QJsonObject(const QString &path)> live) { m_live = std::move(live); }
    /// How a request of another device is done here (chatAnswer, chatSend … with their parameters).
    void setDispatch(Dispatch dispatch) { m_dispatch = std::move(dispatch); }
    void setKind(acp::DeviceKind kind) { m_kind = kind; }
    /// Which devices may see, steer or start here: a device of a host by "<url>#<id>" (each host is
    /// given its own: deviceaccess.h allowFor()), "*" every other one (none: all).
    void setAllow(const QHash<QString, acp::Scopes> &allow);
    /// The app in front (`active`) and when its user last used it.
    void setActive(bool active, const QDateTime &lastActive);
    void setClock(std::function<QDateTime()> now) { m_now = std::move(now); }

    /// Something of what it runs changed: published again (at most every MinIntervalMs).
    void changed();

    /// The chats/… endpoint → the control method that does it ("" none).
    static QString methodFor(const QString &endpoint);

private:
    struct Link;
    void publish(Link *l);
    void published(Link *l, const QStringList &watch, const acp::RemoteError &e);
    void pollInbox(Link *l);
    void polled(Link *l, const QList<acp::InboxRequest> &requests, const QStringList &watch,
                const acp::RemoteError &e);
    void handle(Link *l, const acp::InboxRequest &request);
    Link *linkOf(const QString &url) const;
    /// What a host said others follow there: published again when that changes.
    void setWatch(Link *l, const QStringList &watch);
    sync::HttpTransport *transport() const { return m_transport ? m_transport() : nullptr; }
    acp::DevicePublication publication(const Link *to) const;

    std::function<sync::HttpTransport *()> m_transport;
    std::function<QJsonObject(const QString &path)> m_live;
    std::function<QDateTime()> m_now;
    Dispatch m_dispatch;
    QList<Link *> m_links;
    QHash<QString, acp::Scopes> m_allow;
    acp::DeviceKind m_kind = acp::DeviceKind::Phone;
    bool m_active = true;
    QDateTime m_lastActive;
    QTimer *m_soon = nullptr;     // a change published after MinIntervalMs
    QTimer *m_periodic = nullptr; // every RepublishMs
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
};

} // namespace brulion::shell
