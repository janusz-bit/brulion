#pragma once
// DeviceThreads — the user's devices and their threads in one list (docs/CODE.md "The user's devices
// and their threads"): this device first, then every other one — by when it was last used, those
// not paired yet last —, each a row with its threads under it (its AI chat's conversations and Code
// mode's threads: running, queued, asking first, then those that ended lately, newest first). A
// device offline without threads is its one row. The shell draws it in "Agents" (docs/REDESIGN.md;
// the rows are the shell's): `ActiveThreads` over it gives the tree's Agents section (the running,
// queued and asking threads of every device, no device rows); runningCount / waitingCount the rail's
// and the pill's violet dot and count.
//
// The data is raw (QDateTime, enums as text): the view formats it ("2 min ago") where its words are
// translated. What fills it — this device's conversations, each host's devices and their threads —
// is setDevices()'s caller's (a snapshot per device); the order and the rows are deviceRows()'s, a
// pure function.
//
//   threads->setDevices({here, nixos, pixel});
//   ListView { model: threads; section.property: "deviceId" }   // or a delegate by rowKind
//
// Single-threaded (the GUI thread).

#include "acp/devices.h"

#include <QAbstractListModel>
#include <QDateTime>
#include <QList>
#include <QSortFilterProxyModel>
#include <QString>
#include <QtQml/qqmlregistration.h>

namespace brulion::shell {

/// One device as the list shows it.
struct DeviceSnapshot {
    QString id; ///< unique in the list ("this"; a host's "<url>#host", a device of it "<url>#<id>")
    QString name;
    acp::DeviceKind kind = acp::DeviceKind::Computer;
    bool thisDevice = false;
    /// online | asleep | offline | notPaired | appClosed (a computer reached whose app does not run)
    QString connection = QStringLiteral("online");
    QDateTime lastSeen;
    QDateTime lastActive;
    acp::Scopes scopes = acp::AllScopes; ///< what this device may do there
    QList<acp::RemoteChat> chats;
    /// Who a new conversation there may be with (its app's partners, as it said last).
    QList<acp::RemoteChatPartner> agents;
    friend bool operator==(const DeviceSnapshot &, const DeviceSnapshot &) = default;
};

/// A row of the list: a device's (chat -1) or one of its threads.
struct DeviceRow {
    int device = 0;
    int chat = -1;
    friend bool operator==(const DeviceRow &, const DeviceRow &) = default;
};

/// The rows of `devices` in their order (above).
QList<DeviceRow> deviceRows(const QList<DeviceSnapshot> &devices);

class DeviceThreads : public QAbstractListModel {
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Workspace.deviceThreads")
    Q_PROPERTY(int runningCount READ runningCount NOTIFY countsChanged FINAL)
    Q_PROPERTY(int waitingCount READ waitingCount NOTIFY countsChanged FINAL)
    /// The devices listed other than this one (Agenci's "Urządzenia" shown while there is one).
    Q_PROPERTY(int otherDevices READ otherDevices NOTIFY countsChanged FINAL)
    /// runningCount / waitingCount of the other devices alone: Agenci's "Waiting for you" and
    /// "Working" list only theirs — this device's threads show their state on their own rows, once.
    Q_PROPERTY(int elsewhereRunning READ elsewhereRunning NOTIFY countsChanged FINAL)
    Q_PROPERTY(int elsewhereWaiting READ elsewhereWaiting NOTIFY countsChanged FINAL)

public:
    enum Role {
        RowKindRole = Qt::UserRole + 1, ///< "device" | "thread"
        DeviceIdRole,
        DeviceNameRole,
        DeviceKindRole, ///< computer | phone | browser
        ThisDeviceRole,
        ConnectionRole,
        LastSeenRole,
        PathRole,
        TitleRole,
        ThreadKindRole, ///< chat | code
        ProjectRole,
        BranchRole,
        StateRole, ///< running | queued | asking | failed | idle | ended
        WaitingForYouRole,
        StatusRole, ///< what it does or asks, or why it failed: one line
        ChangedFilesRole,
        UpdatedRole,
        AgentNameRole,
        CanSteerRole,
        CanStartRole,
        RunningRole, ///< the device's threads running or queued
        WaitingRole, ///< … asking
        AgentsRole,  ///< a device's: who a new conversation there may be with [{id, name, running}]
    };
    Q_ENUM(Role)

    explicit DeviceThreads(QObject *parent = nullptr);

    void setDevices(const QList<DeviceSnapshot> &devices);
    const QList<DeviceSnapshot> &devices() const { return m_devices; }
    int runningCount() const { return m_running; }
    int waitingCount() const { return m_waiting; }
    int otherDevices() const { return m_others; }
    int elsewhereRunning() const { return m_elsewhereRunning; }
    int elsewhereWaiting() const { return m_elsewhereWaiting; }

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

Q_SIGNALS:
    void countsChanged();
    /// A thread row asked to be opened (open()): its device and page.
    void openRequested(const QString &deviceId, const QString &path);
    /// A device not paired yet asked to be paired (pair()).
    void pairRequested(const QString &deviceId);
    /// A new conversation asked for on a device (start()): its id, the partner there, the message.
    void startRequested(const QString &deviceId, const QString &partner, const QString &text);
    /// … started there (`path` its page; "" with `error` in words: it was not).
    void started(const QString &deviceId, const QString &path, const QString &error);

public:
    /// The thread of row `row` opened (the chat view, as a remote turn).
    Q_INVOKABLE void open(int row);
    /// The device of row `row` paired (one not paired yet).
    Q_INVOKABLE void pair(int row);
    /// A new conversation on the device of row `row` with its partner `partner` (one of its
    /// `agents`), its first message `text` — where it may start one (canStart) and is reached; the
    /// answer comes as started().
    Q_INVOKABLE void start(int row, const QString &partner, const QString &text);

private:
    QVariant deviceData(const DeviceSnapshot &d, int role) const;
    QVariant threadData(const DeviceSnapshot &d, const acp::RemoteChat &c, int role) const;

    QList<DeviceSnapshot> m_devices;
    QList<DeviceRow> m_rows;
    int m_running = 0;
    int m_waiting = 0;
    int m_others = 0;
    int m_elsewhereRunning = 0;
    int m_elsewhereWaiting = 0;
};

/// The running, queued and asking threads of every device (no device rows): the tree's Agents
/// section over the same DeviceThreads (one source, its connections once).
class ActiveThreads : public QSortFilterProxyModel {
    Q_OBJECT
    QML_ELEMENT
    QML_UNCREATABLE("Workspace.activeThreads")

public:
    explicit ActiveThreads(QObject *parent = nullptr);

protected:
    bool filterAcceptsRow(int sourceRow, const QModelIndex &sourceParent) const override;
};

} // namespace brulion::shell
