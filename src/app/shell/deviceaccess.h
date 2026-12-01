#pragma once
// What each of the user's other devices may do on this one's threads (Settings → AI → Devices;
// docs/CODE.md "The user's devices and their threads", 5.). On a computer that shares its agents: the
// devices paired with its `acp serve` and their scopes there (AgentShare::pairedDevices(), `acp
// grant`, `acp revoke`). On a device that publishes (a phone, the browser): the other devices of the
// hosts it is paired with and what it allows each (DevicePublisher's `allow`, kept in the notebook's
// device state by WorkspaceAgents) — a device not named may do all it could before.
//
// Pure: a row per device from what is known, an allow changed, the allow one host is given.

#include "acp/devices.h"
#include "devicethreads.h"

#include <QHash>
#include <QJsonObject>
#include <QList>
#include <QString>
#include <QVariantList>
#include <QVariantMap>

namespace brulion::shell {

struct DeviceAccess {
    QString key;  ///< a paired device's id (a computer), a device of a host "<url>#<id>" (one that publishes)
    QString name;
    acp::DeviceKind kind = acp::DeviceKind::Computer;
    QString connection; ///< as DeviceSnapshot's ("" not heard of: a client that does not publish)
    acp::Scopes scopes = acp::AllScopes;
    bool unpairs = false; ///< it can be unpaired from here (paired with this computer)
    /// {key, name, kind, connection, see, steer, start, unpairs} for QML and the settings' rows.
    QVariantMap toMap() const;
    friend bool operator==(const DeviceAccess &, const DeviceAccess &) = default;
};

/// The devices paired with this computer's server (AgentShare::pairedDevices(): {id, name, scopes}),
/// each one's kind and connection as the directory knows it (a device that publishes here: its
/// snapshot's id ends in "#<id>").
QList<DeviceAccess> pairedAccess(const QVariantList &paired, const QList<DeviceSnapshot> &known);
/// The other devices of the hosts this one publishes through (not itself, not an offer), what it
/// allows each (`allow` by DeviceSnapshot::id; one not named: all).
QList<DeviceAccess> allowedAccess(const QList<DeviceSnapshot> &devices, const QHash<QString, acp::Scopes> &allow);
/// `allow` with `scope` of `key` given or taken back (a device not named had all three).
QHash<QString, acp::Scopes> withScope(QHash<QString, acp::Scopes> allow, const QString &key, acp::Scope scope, bool on);
/// The `allow` host `url` is given: "*" (every device paired there: all, or the allow's own "*"),
/// and each of its devices named in `allow` ("<url>#<id>") by its id.
QHash<QString, acp::Scopes> allowFor(const QHash<QString, acp::Scopes> &allow, const QString &url);
/// `allow` as JSON ({key: ["see", …]}) and back (odd entries dropped).
QJsonObject allowJson(const QHash<QString, acp::Scopes> &allow);
QHash<QString, acp::Scopes> allowFromJson(const QJsonObject &o);

} // namespace brulion::shell
