#pragma once
// The user's devices and their threads (docs/CODE.md "The user's devices and their threads",
// docs/CLI.md "AI agents for other devices" → "Devices and their threads"): every device of the user
// lists every other one with its conversations and agents, and acts on them — a computer on a
// phone's as well as a phone on a computer's.
//
//   computer (host: acp serve) ── GET devices, chats?device= … ──  any device (a client)
//        ▲  POST devices/publish (a phone, the browser: what they run)
//        └─ GET devices/inbox?wait= / POST devices/done (what others ask of them: a reverse channel)
//
//   GET  devices                 → {devices: [RemoteDevice], you?} — the host itself and every device
//                                  that publishes through it, with what the asking device may do
//                                  there; `you`: the asking device's own id
//   POST devices/publish  DevicePublication → {watch}
//   GET  devices/inbox?wait=S    → {requests: [InboxRequest], watch} — a long poll of the publishing
//                                  device; `watch` (both answers): the conversations others follow
//                                  now, whose details it publishes (the question's options, the
//                                  answer being written) — the poll answered at once when it grows
//   POST devices/done {id, ok, code?, message?, result?} → {} — `result` (MaxInboxResultBytes at
//                                  most) is the asking device's answer, with `done`
//
// A host without the feature `devices` (v0.35.0) is one device, asked GET chats as before. The
// chats/… requests (appchats.h) name a device with `device` (none: the host's own app).
//
// Pure (QtCore): the types, their JSON (each side bounds what it takes), the rules of a device's
// connection and of the scope a request needs, and the device's requests over sync::HttpTransport.

#include "acp/appchats.h"

#include <QDateTime>
#include <QFlags>
#include <QHash>
#include <QJsonObject>
#include <QLatin1StringView>
#include <QList>
#include <QString>
#include <QStringList>

#include <functional>
#include <optional>

namespace brulion::acp {

/// The feature a host names (GET info's `features`) when it lists devices and relays to them.
inline constexpr QLatin1StringView DevicesFeature{"devices"};
/// The devices a host lists at most; the requests one inbox answer carries at most.
inline constexpr int MaxDevices = 64;
inline constexpr int MaxInboxRequests = 16;
/// A device heard of within this is online; within AsleepMs (or one that said it went to the
/// background) asleep; else offline.
inline constexpr qint64 OnlineMs = 2 * 60 * 1000;
inline constexpr qint64 AsleepMs = 24 * 60 * 60 * 1000;
/// How long a request to a publishing device waits for its `done` (then 504 "device_asleep").
inline constexpr int InboxWaitSeconds = 25;
/// The conversations of one device others follow at once (their details published), at most.
inline constexpr int MaxWatched = 8;
/// The environment variable of `acp serve` that holds the token of the app that started it, a client
/// of its own server: it lists the devices that publish there and follows their threads (as "host").
inline constexpr char OwnAppTokenVariable[] = "BRULION_ACP_OWN_TOKEN";

enum class DeviceKind : quint8 { Computer, Phone, Browser };
QString deviceKindName(DeviceKind kind);
std::optional<DeviceKind> deviceKindFrom(const QString &name);

/// What a device may do on another device's threads: see them, steer them (answer, approve, stop,
/// send, options, resume), start new ones on its agents.
enum class Scope : quint8 { See = 0x1, Steer = 0x2, Start = 0x4 };
Q_DECLARE_FLAGS(Scopes, Scope)
inline constexpr Scopes AllScopes{Scope::See, Scope::Steer, Scope::Start};
/// "see", "steer", "start" — in that order.
QStringList scopeNames(Scopes scopes);
/// Read where scopes come in: nullopt (`*why` the name) for a name that is none of them.
std::optional<Scopes> scopesFrom(const QStringList &names, QString *why = nullptr);
/// The scope a request needs: GET chats and chats/page See, chats/start Start, the other chats/…
/// Steer; nullopt for anything else.
std::optional<Scope> scopeFor(const QString &endpoint);

enum class DeviceConnection : quint8 { Online, Asleep, Offline };
QString connectionName(DeviceConnection connection);
/// A device's connection at `now`: heard of within OnlineMs and not gone to the background
/// online, within AsleepMs (or gone to the background within it) asleep, else (or never) offline.
DeviceConnection connectionOf(const QDateTime &lastSeen, bool active, const QDateTime &now);

/// One device as a host lists it.
struct RemoteDevice {
    QString id;   ///< the host's own id ("host") or a paired device's ("dev_…")
    QString name; ///< as the device names itself
    DeviceKind kind = DeviceKind::Computer;
    bool app = true;      ///< a computer: its app runs (its conversations are there)
    bool active = true;   ///< it did not say it went to the background
    QDateTime lastSeen;   ///< when the host last heard of it (UTC)
    QDateTime lastActive; ///< when its user last used it (UTC; the device in use notifies)
    QStringList features;
    Scopes scopes = AllScopes; ///< what the asking device may do there
    /// Bounded (an id of letters, digits, "_" and "-", at most 64; a name at most 64 characters, one
    /// line); nullopt without an id.
    static std::optional<RemoteDevice> fromJson(const QJsonObject &o);
    QJsonObject toJson() const;
    friend bool operator==(const RemoteDevice &, const RemoteDevice &) = default;
};

/// GET devices.
struct RemoteDevices {
    QList<RemoteDevice> devices;
    /// The asking device's own id on the host ("" the host's app, or a host that does not say): a
    /// device that publishes there finds itself among the devices by it.
    QString you;
    /// At most MaxDevices, a device listed twice once (the first); `you` an id or "".
    static RemoteDevices fromJson(const QJsonObject &o);
    QJsonObject toJson() const;
    friend bool operator==(const RemoteDevices &, const RemoteDevices &) = default;
};

/// POST devices/publish: what a device that cannot serve runs, for the host to list and relay.
struct DevicePublication {
    RemoteChats chats;
    DeviceKind kind = DeviceKind::Phone; ///< what the device is (one that cannot serve: a phone, the browser)
    bool active = true;
    QDateTime lastActive;
    /// Which devices (their ids on the host) may see, steer or start on this one's threads; "*" every
    /// device paired with the host that is not named; one not named (and no "*") may do nothing.
    QHash<QString, Scopes> allow;
    /// The details of the conversations others follow (the host's `watch`), the one of a path given
    /// to the device that asks GET chats?path= of it.
    QList<RemoteChatDetail> details;
    /// nullopt without the chats' revision; `allow` bounded to MaxDevices entries, `details` to
    /// MaxWatched (one per path, odd ones dropped).
    static std::optional<DevicePublication> fromJson(const QJsonObject &o);
    QJsonObject toJson() const;
    friend bool operator==(const DevicePublication &, const DevicePublication &) = default;
};

/// A request for a publishing device, as its inbox gives it: a chats/… request with its body.
struct InboxRequest {
    QString id;
    QString endpoint; ///< "chats/answer", "chats/send" … (scopeFor() knows it, chats and chats/page excepted)
    QJsonObject body;
    /// nullopt without an id or for an endpoint a device is not asked through its inbox.
    static std::optional<InboxRequest> fromJson(const QJsonObject &o);
    QJsonObject toJson() const;
    friend bool operator==(const InboxRequest &, const InboxRequest &) = default;
};

/// GET devices.
void fetchRemoteDevices(sync::HttpTransport *transport, const QUrl &base, const QString &token,
                        std::function<void(const RemoteDevices &devices, const RemoteError &error)> done);
/// The conversations a host's answer says others follow (`watch`): paths of conversations, each once,
/// MaxWatched at most.
QStringList watchedFrom(const QJsonObject &answer);
/// POST devices/publish: done with the conversations others follow now.
void publishDevice(sync::HttpTransport *transport, const QUrl &base, const QString &token,
                   const DevicePublication &publication,
                   std::function<void(const QStringList &watch, const RemoteError &error)> done);
/// GET devices/inbox?wait=: what others ask of this device (a long poll, `waitSeconds` at most
/// InboxWaitSeconds), and the conversations they follow now.
void fetchInbox(sync::HttpTransport *transport, const QUrl &base, const QString &token, int waitSeconds,
                std::function<void(const QList<InboxRequest> &requests, const QStringList &watch,
                                   const RemoteError &error)>
                        done);
/// What a device's answer to a request may carry back to the device that asked (a chats/start's
/// new conversation: its `path`), in bytes of JSON at most.
inline constexpr int MaxInboxResultBytes = 16 * 1024;
/// POST devices/done: request `id` done (`error` none; `result` what the method answered, passed on
/// to the device that asked when it is small enough) or refused with the host's words.
void reportInboxDone(sync::HttpTransport *transport, const QUrl &base, const QString &token, const QString &id,
                     const RemoteError &error, std::function<void(const RemoteError &error)> done,
                     const QJsonObject &result = {});

} // namespace brulion::acp

Q_DECLARE_OPERATORS_FOR_FLAGS(brulion::acp::Scopes)
