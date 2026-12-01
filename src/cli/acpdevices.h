#pragma once
// The devices `acp serve` relays to (acp/devices.h has the API; docs/CLI.md "AI agents for other
// devices" → "Devices and their threads"): a paired device that cannot serve — a phone, the browser —
// publishes what it runs here (POST devices/publish), the other paired devices list it (GET devices)
// and read its conversations (GET chats?device=, the last publication, a long poll until a newer one),
// and what they ask of it (POST chats/… with "device") waits in its inbox until it takes it (GET
// devices/inbox, a long poll) and says it is done (POST devices/done) — InboxWaitSeconds at most, then
// 504 "device_asleep". What another device may do there is both sides' rule: its scopes on this host
// (`Asker`) and the publishing device's `allow`. The last publication of each device is kept in the
// state folder (`<state>/devices/<id>.json`), so a device asleep or gone still lists its threads.
// A conversation another device follows (GET chats?device=&path=, its question's options, the answer
// being written) is in the device's `watch` while asked for and WatchKeepMs after: the device
// publishes its detail, its waiting inbox answered at once when one is added.
#include "acp/devices.h"
#include "http.h"

#include <QDateTime>
#include <QHash>
#include <QObject>
#include <QString>
#include <QStringList>

#include <functional>

class QTimer;

namespace brulion::cli {

class AcpDevices : public QObject {
    Q_OBJECT

public:
    /// `stateFolder`: where the last publications are kept ("" none); `now`: the clock (UTC).
    AcpDevices(QString stateFolder, std::function<QDateTime()> now, QObject *parent = nullptr);
    ~AcpDevices() override;

    /// The paired device that asks, and what this host lets it do.
    struct Asker {
        QString id;
        acp::Scopes scopes = acp::AllScopes;
    };

    /// GET devices: `self` (this host) and every device that published here and is still among
    /// `paired` (its id → its name as paired), with what `asker` may do on each.
    http::Response list(const Asker &asker, acp::RemoteDevice self, const QHash<QString, QString> &paired) const;
    /// POST devices/publish of `device`.
    http::Response publish(const QString &device, const QJsonObject &body);
    /// GET devices/inbox?wait= of `device`: what others asked of it, at once or when one asks.
    void inbox(const QString &device, int waitSeconds, const http::Reply &reply);
    /// POST devices/done of `device`: {id, ok, code?, message?} answers the request's asker.
    http::Response done(const QString &device, const QJsonObject &body);
    /// GET chats?device=&since=&wait=&path= of `asker`.
    void chats(const Asker &asker, const QString &device, qint64 since, int waitSeconds, const QString &path,
               const http::Reply &reply);
    /// POST `endpoint` (chats/send, …/start, …/stop, …/answer, …/option, …/resume) with `body` for
    /// `device`, from `asker`: queued for its inbox, answered by its done.
    void relay(const Asker &asker, const QString &device, const QString &endpoint, const QJsonObject &body,
               const http::Reply &reply);
    /// Every device not among `paired` forgotten (it was unpaired): its publication, its inbox, the
    /// requests waiting for it (refused).
    void keepDevices(const QStringList &paired);
    /// Whether `device` published here (since this server started, or before: kept).
    bool knows(const QString &device) const;
    /// How long a relayed request waits for its device (tests make it short).
    void setRelayWaitSeconds(int seconds) { m_relayWaitSeconds = seconds; }

    /// How long a conversation stays followed after a request for it (beyond its long poll's wait).
    static constexpr qint64 WatchKeepMs = 30 * 1000;

private:
    struct Device;
    struct Pending;
    struct ChatsWaiter;
    Device &device(const QString &id);
    acp::Scopes allowed(const Asker &asker, const Device &d) const;
    void answerPoll(Device &d);
    /// The conversations of `d` others follow now (the newest first, MaxWatched at most).
    QStringList watching(const Device &d) const;
    void follow(Device &d, const QString &path, int waitSeconds);
    void answerWaiters(Device &d);
    void finish(const QString &request, http::Response response);
    void save(const QString &id, const Device &d) const;
    void load();

    QString m_folder;
    std::function<QDateTime()> m_now;
    QHash<QString, Device *> m_devices;
    QHash<QString, Pending *> m_pending; // by the request's id
    int m_relayWaitSeconds = acp::InboxWaitSeconds;
    quint64 m_next = 1;
};

} // namespace brulion::cli
