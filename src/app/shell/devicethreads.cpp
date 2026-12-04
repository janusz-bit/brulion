#include "devicethreads.h"

#include <algorithm>
#include <numeric>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

/// When a thread ended (its `ended`, UTC; invalid for one that runs).
QDateTime endedAt(const acp::RemoteChat &c)
{
    return QDateTime::fromString(c.ended, Qt::ISODateWithMs).toUTC();
}

/// The state a row shows: a turn that ended lately "ended" (the host says "idle").
QString stateOf(const acp::RemoteChat &c)
{
    return c.state == u"idle" ? u"ended"_s : c.state;
}

/// Its one line: the question it asks, why it failed, else what it does.
QString statusOf(const acp::RemoteChat &c)
{
    if (c.state == u"asking" && !c.question.isEmpty())
        return c.question;
    if (c.state == u"failed" && !c.failure.isEmpty())
        return c.failure;
    return c.status;
}

/// The devices' order: this device, the others by their last use (newest first), the not paired last.
bool deviceBefore(const DeviceSnapshot &a, const DeviceSnapshot &b)
{
    if (a.thisDevice != b.thisDevice)
        return a.thisDevice;
    const bool aPaired = a.connection != u"notPaired", bPaired = b.connection != u"notPaired";
    if (aPaired != bPaired)
        return aPaired;
    return a.lastActive > b.lastActive;
}

/// A device's threads: running, queued and asking first (as listed), then the ended, newest first.
bool chatBefore(const acp::RemoteChat &a, const acp::RemoteChat &b)
{
    if (a.active() != b.active())
        return a.active();
    return !a.active() && endedAt(a) > endedAt(b);
}

/// A device's threads running or queued, and those asking.
int runningOf(const DeviceSnapshot &d)
{
    return int(std::ranges::count_if(d.chats, [](const acp::RemoteChat &c) { return c.state == u"running" || c.state == u"queued"; }));
}
int waitingOf(const DeviceSnapshot &d)
{
    return int(std::ranges::count_if(d.chats, [](const acp::RemoteChat &c) { return c.state == u"asking"; }));
}

} // namespace

QList<DeviceRow> deviceRows(const QList<DeviceSnapshot> &devices)
{
    QList<int> order(devices.size());
    std::iota(order.begin(), order.end(), 0);
    std::stable_sort(order.begin(), order.end(), [&](int a, int b) { return deviceBefore(devices[a], devices[b]); });
    QList<DeviceRow> rows;
    for (const int d : order) {
        rows << DeviceRow{d, -1};
        const QList<acp::RemoteChat> &chats = devices[d].chats;
        QList<int> threads(chats.size());
        std::iota(threads.begin(), threads.end(), 0);
        std::stable_sort(threads.begin(), threads.end(), [&](int a, int b) { return chatBefore(chats[a], chats[b]); });
        for (const int c : threads)
            rows << DeviceRow{d, c};
    }
    return rows;
}

DeviceThreads::DeviceThreads(QObject *parent) : QAbstractListModel(parent) { }

void DeviceThreads::setDevices(const QList<DeviceSnapshot> &devices)
{
    if (devices == m_devices)
        return;
    beginResetModel();
    m_devices = devices;
    m_rows = deviceRows(m_devices);
    endResetModel();
    int running = 0, waiting = 0, others = 0, elsewhereRunning = 0, elsewhereWaiting = 0;
    for (const DeviceSnapshot &d : std::as_const(m_devices)) {
        running += runningOf(d);
        waiting += waitingOf(d);
        others += d.thisDevice ? 0 : 1;
        elsewhereRunning += d.thisDevice ? 0 : runningOf(d);
        elsewhereWaiting += d.thisDevice ? 0 : waitingOf(d);
    }
    if (running != m_running || waiting != m_waiting || others != m_others || elsewhereRunning != m_elsewhereRunning
        || elsewhereWaiting != m_elsewhereWaiting) {
        m_running = running;
        m_waiting = waiting;
        m_others = others;
        m_elsewhereRunning = elsewhereRunning;
        m_elsewhereWaiting = elsewhereWaiting;
        Q_EMIT countsChanged();
    }
}

int DeviceThreads::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_rows.size());
}

QVariant DeviceThreads::data(const QModelIndex &index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid | CheckIndexOption::ParentIsInvalid))
        return {};
    const DeviceRow &row = m_rows.at(index.row());
    const DeviceSnapshot &d = m_devices.at(row.device);
    if (role == RowKindRole)
        return row.chat < 0 ? u"device"_s : u"thread"_s;
    const QVariant shared = deviceData(d, role);
    if (shared.isValid())
        return shared;
    // (A device's row has a thread's roles too, empty: a delegate's required properties take them.)
    return threadData(d, row.chat < 0 ? acp::RemoteChat() : d.chats.at(row.chat), role);
}

QVariant DeviceThreads::deviceData(const DeviceSnapshot &d, int role) const
{
    switch (role) {
    case DeviceIdRole: return d.id;
    case DeviceNameRole: return d.name;
    case DeviceKindRole: return acp::deviceKindName(d.kind);
    case ThisDeviceRole: return d.thisDevice;
    case ConnectionRole: return d.connection;
    case LastSeenRole: return d.lastSeen;
    case CanSteerRole: return d.thisDevice || d.scopes.testFlag(acp::Scope::Steer);
    case CanStartRole: return d.thisDevice || d.scopes.testFlag(acp::Scope::Start);
    case RunningRole: return runningOf(d);
    case WaitingRole: return waitingOf(d);
    case AgentsRole: {
        QVariantList agents;
        for (const acp::RemoteChatPartner &a : d.agents)
            agents.append(QVariantMap{{u"id"_s, a.id}, {u"name"_s, a.name}, {u"running"_s, a.running}});
        return agents;
    }
    default: return {};
    }
}

QVariant DeviceThreads::threadData(const DeviceSnapshot &d, const acp::RemoteChat &c, int role) const
{
    switch (role) {
    case PathRole: return c.path;
    case TitleRole: return c.name;
    case ThreadKindRole: return c.project.isEmpty() ? u"chat"_s : u"code"_s;
    case ProjectRole: return c.project;
    case BranchRole: return c.branch;
    case StateRole: return stateOf(c);
    case WaitingForYouRole: return c.state == u"asking";
    case StatusRole: return statusOf(c);
    case ChangedFilesRole: return c.changed;
    case UpdatedRole: return c.active() ? d.lastSeen : endedAt(c);
    case AgentNameRole: return c.partnerName;
    default: return {};
    }
}

QHash<int, QByteArray> DeviceThreads::roleNames() const
{
    return {{RowKindRole, "rowKind"},       {DeviceIdRole, "deviceId"},
            {DeviceNameRole, "deviceName"}, {DeviceKindRole, "deviceKind"},
            {ThisDeviceRole, "thisDevice"}, {ConnectionRole, "connection"},
            {LastSeenRole, "lastSeen"},     {PathRole, "path"},
            {TitleRole, "title"},           {ThreadKindRole, "threadKind"},
            {ProjectRole, "project"},       {BranchRole, "branch"},
            {StateRole, "state"},           {WaitingForYouRole, "waitingForYou"},
            {StatusRole, "status"},         {ChangedFilesRole, "changedFiles"},
            {UpdatedRole, "updated"},       {AgentNameRole, "agentName"},
            {CanSteerRole, "canSteer"},     {CanStartRole, "canStart"},
            {RunningRole, "running"},       {WaitingRole, "waiting"},
            {AgentsRole, "agents"}};
}

void DeviceThreads::open(int row)
{
    if (row < 0 || row >= m_rows.size() || m_rows.at(row).chat < 0)
        return;
    const DeviceSnapshot &d = m_devices.at(m_rows.at(row).device);
    Q_EMIT openRequested(d.id, d.chats.at(m_rows.at(row).chat).path);
}

void DeviceThreads::start(int row, const QString &partner, const QString &text)
{
    if (row < 0 || row >= m_rows.size() || text.trimmed().isEmpty())
        return;
    const DeviceSnapshot &d = m_devices.at(m_rows.at(row).device);
    const bool known = std::ranges::any_of(d.agents, [&partner](const acp::RemoteChatPartner &a) { return a.id == partner; });
    if (d.thisDevice || !known || !d.scopes.testFlag(acp::Scope::Start)
        || (d.connection != u"online" && d.connection != u"asleep"))
        return;
    Q_EMIT startRequested(d.id, partner, text.trimmed());
}

void DeviceThreads::pair(int row)
{
    if (row < 0 || row >= m_rows.size())
        return;
    const DeviceSnapshot &d = m_devices.at(m_rows.at(row).device);
    if (d.connection == u"notPaired")
        Q_EMIT pairRequested(d.id);
}

ActiveThreads::ActiveThreads(QObject *parent) : QSortFilterProxyModel(parent) { }

bool ActiveThreads::filterAcceptsRow(int sourceRow, const QModelIndex &sourceParent) const
{
    const QModelIndex i = sourceModel()->index(sourceRow, 0, sourceParent);
    const QString state = i.data(DeviceThreads::StateRole).toString();
    return i.data(DeviceThreads::RowKindRole).toString() == u"thread"
           && (state == u"running" || state == u"queued" || state == u"asking");
}

} // namespace brulion::shell
