#include "workspacereminders.h"

#include "caldav/eventalarms.h"
#include "dates/dates.h"
#include "index/vaultindex.h"
#include "log/categories.h"
#include "markdown/edit.h"
#include "reminders/reminders.h"
#include "vault/vault.h"

#include <QLoggingCategory>

#include <algorithm>
#include <optional>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::shell {

using logging::lcReminders;

namespace {

/// Id of the settings page's test notification (never an id of a real reminder: those are
/// 16 hex digits).
const QString kTestId = u"brulion-test"_s;
constexpr int kTestNativeId = 2'000'000'001;
/// The native id of notifications shown now by the app itself (the gym's rest timer).
constexpr int kRestNativeId = 2'000'000'002;

std::optional<ScheduledNotification> withId(const QList<ScheduledNotification> &list, const QString &id)
{
    if (const auto it = std::ranges::find(list, id, &ScheduledNotification::id); it != list.end())
        return *it;
    return std::nullopt;
}

} // namespace

/// Forwards to the notifier while it exists: the scheduler keeps one sink for its whole life,
/// the notifier may be set later or go away first.
class WorkspaceReminders::Proxy : public NotificationSink {
public:
    NotificationSink *target = nullptr;
    QPointer<QObject> lifetime;
    bool guarded = false;
    /// Vault::id() of the attached notebook, stamped on everything handed to the platform.
    QString vault;

    NotificationSink *live() const
    {
        if (guarded && !lifetime)
            return nullptr;
        return target;
    }
    bool firesWhenClosed() const override
    {
        const NotificationSink *t = live();
        return t && t->firesWhenClosed();
    }
    /// The app lock hides the note's text (docs/UI.md "App lock"): every notification says only
    /// "Reminder" (WorkspaceReminders::setHideNoteText()).
    bool hideText = false;
    dates::UiLocale locale = dates::UiLocale::Polish;

    ScheduledNotification shown(const ScheduledNotification &n) const
    {
        ScheduledNotification out = hideText ? withoutNoteText(n, locale) : n;
        out.vault = vault;
        return out;
    }
    void schedule(const QList<ScheduledNotification> &notifications) override
    {
        NotificationSink *t = live();
        if (!t)
            return;
        QList<ScheduledNotification> stamped;
        stamped.reserve(notifications.size());
        for (const ScheduledNotification &n : notifications)
            stamped.append(shown(n));
        t->schedule(stamped);
    }
    void showNow(const ScheduledNotification &notification) override
    {
        if (NotificationSink *t = live())
            t->showNow(shown(notification));
    }
};

WorkspaceReminders::WorkspaceReminders(Clock clock, QObject *parent)
    : QObject(parent), m_clock(std::move(clock)), m_proxy(std::make_unique<Proxy>())
{
}

WorkspaceReminders::~WorkspaceReminders()
{
    m_scheduler.reset(); // before the proxy it uses
}

QDateTime WorkspaceReminders::now() const
{
    return m_clock ? m_clock() : QDateTime::currentDateTime();
}

// ---- wiring -----------------------------------------------------------------------------------

void WorkspaceReminders::setSink(NotificationSink *sink, QObject *lifetime)
{
    m_proxy->target = sink;
    m_proxy->lifetime = lifetime;
    m_proxy->guarded = lifetime != nullptr;
    Q_EMIT sinkChanged();
    restart(); // firesWhenClosed() is read when the scheduler starts
}

void WorkspaceReminders::setSink(NotificationSink *sink)
{
    setSink(sink, nullptr);
}

NotificationSink *WorkspaceReminders::sink() const
{
    return m_proxy->live();
}

void WorkspaceReminders::setBackendInfo(std::function<QString()> backend, std::function<bool()> canShow)
{
    m_backend = std::move(backend);
    m_canShow = std::move(canShow);
    Q_EMIT sinkChanged();
}

void WorkspaceReminders::setBackgroundCheckInfo(std::function<QJsonObject()> status)
{
    m_backgroundStatus = std::move(status);
}

QVariantMap WorkspaceReminders::backgroundCheckStatus() const
{
    const QJsonObject status = m_backgroundStatus ? m_backgroundStatus() : QJsonObject();
    const qint64 at = status.value(u"at"_s).toInteger();
    if (status.isEmpty() || at <= 0)
        return {};
    const QDateTime when = QDateTime::fromMSecsSinceEpoch(at).toLocalTime();
    return {
            {u"at"_s, when.toString(u"yyyy-MM-dd HH:mm"_s)},
            {u"when"_s,
             dates::formatHuman(DateSpec{when.date(), when.time()}, dates::uiLocaleOr(m_language), now().date())},
            {u"ok"_s, status.value(u"ok"_s).toBool()},
            {u"applied"_s, status.value(u"applied"_s).toBool()},
            {u"reminders"_s, status.value(u"reminders"_s).toInt()},
            {u"sync"_s, status.value(u"sync"_s).toString()},
            {u"error"_s, status.value(u"error"_s).toString()},
    };
}

void WorkspaceReminders::attach(Vault *vault, VaultIndex *index)
{
    detach();
    m_vault = vault;
    m_index = index;
    m_proxy->vault = vault ? vault->id() : QString();
}

void WorkspaceReminders::detach()
{
    const bool wasTarget = !doneTarget().isEmpty();
    m_wantRunning = false;
    stopScheduler();
    m_vault = nullptr;
    m_index = nullptr;
    m_proxy->vault.clear();
    // Requests of this notebook that waited for its index (another notebook must not get them).
    m_pendingDone.clear();
    if (wasTarget)
        Q_EMIT doneTargetChanged();
}

void WorkspaceReminders::start()
{
    m_wantRunning = true;
    if (m_enabled && m_index && !m_scheduler)
        startScheduler();
    // "Done" taps that came before the index was complete (Android: queued while Brulion was
    // closed). After the scheduler started: completing one dismisses its missed entry.
    if (m_index && !m_pendingDone.isEmpty()) {
        const QList<std::pair<ScheduledNotification, QDate>> pending = std::exchange(m_pendingDone, {});
        for (const auto &[notification, day] : pending)
            applyCompletion(notification, day);
    }
    // The platform may hand over the requests it kept for this notebook now (Android).
    Q_EMIT doneTargetChanged();
}

QString WorkspaceReminders::doneTarget() const
{
    return m_wantRunning && m_vault && m_index ? m_vault->id() : QString();
}

void WorkspaceReminders::startScheduler()
{
    m_scheduler = std::make_unique<ReminderScheduler>(m_index.data(), m_proxy.get(), m_vault ? m_vault->store() : nullptr,
                                                      [this] { return now(); });
    m_scheduler->setAlarmRingMinutes(m_ringMinutes);
    m_scheduler->setLocale(dates::uiLocaleOr(m_language));
    if (m_extra)
        m_scheduler->setExtraSource(m_extra);
    if (m_testHeartbeatMs > 0)
        m_scheduler->setHeartbeatInterval(m_testHeartbeatMs);
    if (m_testDebounceMs > 0)
        m_scheduler->setDebounceInterval(m_testDebounceMs);
    connect(m_scheduler.get(), &ReminderScheduler::fired, this,
            [this](const ScheduledNotification &n) { Q_EMIT fired(toMap(n)); });
    connect(m_scheduler.get(), &ReminderScheduler::upcomingChanged, this, &WorkspaceReminders::upcomingChanged);
    connect(m_scheduler.get(), &ReminderScheduler::missedChanged, this, [this] {
        // "Show missed reminders" is off: forget them as soon as they are recorded.
        if (!m_notifyMissed && m_scheduler && !m_scheduler->missed().isEmpty()) {
            m_scheduler->clearMissed();
            return;
        }
        Q_EMIT missedChanged();
    });
    m_scheduler->start();
    if (!m_notifyMissed)
        m_scheduler->clearMissed();
    Q_EMIT runningChanged();
    Q_EMIT upcomingChanged();
    Q_EMIT missedChanged();
}

void WorkspaceReminders::stopScheduler()
{
    if (!m_scheduler)
        return;
    m_scheduler.reset(); // stops and persists; the platform keeps what it was given
    Q_EMIT runningChanged();
    Q_EMIT upcomingChanged();
    Q_EMIT missedChanged();
}

void WorkspaceReminders::restart()
{
    if (!m_scheduler)
        return;
    stopScheduler();
    if (m_wantRunning)
        start();
}

bool WorkspaceReminders::isRunning() const
{
    return m_scheduler && m_scheduler->isRunning();
}

void WorkspaceReminders::cancelAll()
{
    m_proxy->schedule({});
}

void WorkspaceReminders::resendUpcoming()
{
    if (m_scheduler && m_scheduler->isRunning())
        m_proxy->schedule(m_scheduler->upcoming());
}

void WorkspaceReminders::resendSoon()
{
    if (m_scheduler && m_scheduler->isRunning() && m_proxy->firesWhenClosed())
        m_scheduler->resendSoon();
}

void WorkspaceReminders::setExtraSource(ReminderScheduler::ExtraSource source)
{
    m_extra = std::move(source);
    if (m_scheduler)
        m_scheduler->setExtraSource(m_extra);
}

void WorkspaceReminders::extraChanged()
{
    if (m_scheduler)
        m_scheduler->extraChanged();
}

// ---- settings ---------------------------------------------------------------------------------

void WorkspaceReminders::setEnabled(bool on)
{
    if (m_enabled == on)
        return;
    m_enabled = on;
    if (!on) {
        stopScheduler();
        cancelAll(); // nothing may ring any more, also not Android alarms armed earlier
    } else if (m_wantRunning) {
        start();
    }
    Q_EMIT settingsChanged();
}

void WorkspaceReminders::setAlarmRingMinutes(int minutes)
{
    m_ringMinutes = std::clamp(minutes, 1, 60);
    if (m_scheduler)
        m_scheduler->setAlarmRingMinutes(m_ringMinutes);
}

void WorkspaceReminders::setSnoozeMinutes(int minutes)
{
    const int m = std::clamp(minutes, 1, 120);
    if (m == m_snoozeMinutes)
        return;
    m_snoozeMinutes = m;
    Q_EMIT settingsChanged();
}

void WorkspaceReminders::setNotifyMissed(bool on)
{
    if (m_notifyMissed == on)
        return;
    m_notifyMissed = on;
    if (!on && m_scheduler)
        m_scheduler->clearMissed();
    Q_EMIT missedChanged();
}

void WorkspaceReminders::setLanguage(const QString &language)
{
    const QString l = dates::uiLanguage(language);
    if (l == m_language)
        return;
    m_language = l;
    m_proxy->locale = dates::uiLocaleOr(l);
    if (m_scheduler)
        m_scheduler->setLocale(dates::uiLocaleOr(l));
    Q_EMIT upcomingChanged();
    Q_EMIT missedChanged();
}

void WorkspaceReminders::setHideNoteText(bool hide)
{
    if (m_proxy->hideText == hide)
        return;
    m_proxy->hideText = hide;
    // The platform's armed set again, with or without the text.
    resendUpcoming();
}

void WorkspaceReminders::setTestIntervals(int heartbeatMs, int debounceMs)
{
    m_testHeartbeatMs = heartbeatMs;
    m_testDebounceMs = debounceMs;
    if (m_scheduler) {
        if (heartbeatMs > 0)
            m_scheduler->setHeartbeatInterval(heartbeatMs);
        if (debounceMs > 0)
            m_scheduler->setDebounceInterval(debounceMs);
    }
}

// ---- QML ----------------------------------------------------------------------------------------

QVariantMap WorkspaceReminders::toMap(const ScheduledNotification &n) const
{
    const QDateTime at = n.at.toLocalTime();
    DateSpec spec{ at.date(), at.time() };
    const bool event = n.path.startsWith(caldav::EventNotificationPrefix); // not a place in a note
    return {
            {u"id"_s, n.id},
            {u"title"_s, n.title},
            {u"body"_s, n.body},
            {u"at"_s, at.toString(u"yyyy-MM-dd HH:mm"_s)},
            {u"when"_s,
             at.isValid() ? dates::formatHuman(spec, dates::uiLocaleOr(m_language), now().date()) : QString()},
            {u"alarm"_s, n.alarm},
            {u"path"_s, event ? QString() : n.path},
            {u"line"_s, n.line},
            {u"task"_s, n.taskLine >= 0},
            {u"event"_s, event},
    };
}

QVariantList WorkspaceReminders::missed() const
{
    QVariantList out;
    if (!m_scheduler || !m_notifyMissed)
        return out;
    // (Const copies of the scheduler's lists here and below: a non-const loop would copy deeply.)
    for (const QList<ScheduledNotification> all = m_scheduler->missed(); const ScheduledNotification &n : all)
        out.append(toMap(n));
    return out;
}

int WorkspaceReminders::missedCount() const
{
    return m_scheduler && m_notifyMissed ? int(m_scheduler->missed().size()) : 0;
}

QVariantList WorkspaceReminders::upcoming() const
{
    QVariantList out;
    if (!m_scheduler)
        return out;
    const QDateTime since = now().addSecs(-60);
    for (const QList<ScheduledNotification> all = m_scheduler->upcoming(); const ScheduledNotification &n : all) {
        if (n.at < since)
            continue;
        out.append(toMap(n));
        if (out.size() >= MaxUpcoming)
            break;
    }
    return out;
}

QVariantMap WorkspaceReminders::next() const
{
    const QVariantList list = upcoming();
    return list.isEmpty() ? QVariantMap() : list.first().toMap();
}

QString WorkspaceReminders::countdownTo(const QString &at) const
{
    const QDateTime when = QDateTime::fromString(at, u"yyyy-MM-dd HH:mm"_s);
    if (!when.isValid())
        return {};
    const qint64 seconds = now().secsTo(when);
    if (seconds <= -60)
        return {};
    // (Up: 40 s to go is "in 1 min", 20 s gone still "now".)
    return countdownText(std::max<qint64>(0, (seconds + 59) / 60));
}

QString WorkspaceReminders::countdownText(qint64 minutes)
{
    constexpr qint64 hour = 60;
    constexpr qint64 day = 24 * hour;
    if (minutes < 0)
        return {};
    if (minutes == 0)
        return tr("now");
    if (minutes < hour)
        return tr("in %n min", "", int(minutes));
    if (minutes >= day)
        return tr("in %n day(s)", "", int(minutes / day));
    if (minutes % hour == 0)
        return tr("in %n h", "", int(minutes / hour));
    return tr("in %1 h %2 min").arg(minutes / hour).arg(minutes % hour);
}

QString WorkspaceReminders::backend() const
{
    if (m_backend)
        return m_backend();
    return sink() ? u"custom"_s : QString();
}

bool WorkspaceReminders::firesWhenClosed() const
{
    return m_proxy->firesWhenClosed();
}

bool WorkspaceReminders::canShow() const
{
    return sink() && (!m_canShow || m_canShow());
}

void WorkspaceReminders::dismissMissed(const QString &id)
{
    if (m_scheduler)
        m_scheduler->dismissMissed(id);
}

void WorkspaceReminders::clearMissed()
{
    if (m_scheduler)
        m_scheduler->clearMissed();
}

void WorkspaceReminders::openMissed(const QString &id)
{
    const std::optional<ScheduledNotification> n = find(id);
    if (!n)
        return;
    dismissMissed(id);
    if (n->path.startsWith(caldav::EventNotificationPrefix)) { // an event: its day in the calendar
        Q_EMIT navigationRequested({ { u"view"_s, u"calendar"_s },
                                     { u"date"_s, n->path.mid(caldav::EventNotificationPrefix.size()) } });
        return;
    }
    Q_EMIT navigationRequested({ { u"view"_s, u"page"_s }, { u"path"_s, n->path }, { u"line"_s, n->line } });
}

std::optional<ScheduledNotification> WorkspaceReminders::find(const QString &id) const
{
    if (!m_scheduler || id.isEmpty())
        return std::nullopt;
    if (auto n = withId(m_scheduler->missed(), id))
        return n;
    return withId(m_scheduler->upcoming(), id);
}

bool WorkspaceReminders::snooze(const QString &id, int minutes)
{
    const std::optional<ScheduledNotification> n = find(id);
    return n && snoozeNotification(*n, minutes);
}

bool WorkspaceReminders::snoozeNotification(const ScheduledNotification &notification, int minutes)
{
    if (!m_vault || !m_index || notification.path.isEmpty() || notification.path.startsWith(caldav::EventNotificationPrefix))
        return false; // (an event's reminder is no line of a note: nothing to move)
    if (foreign(notification)) {
        Q_EMIT errorOccurred(tr("“%1” is in another notebook and was not snoozed.").arg(notification.title));
        return false;
    }
    const int length = minutes > 0 ? std::min(minutes, 24 * 60) : m_snoozeMinutes;
    QDateTime when = now().addSecs(qint64(length) * 60);
    when.setTime(QTime(when.time().hour(), when.time().minute()));
    const auto moveLater = [&when](const QString &content, const ScheduledNotification &n) {
        return snoozeReminder(content, n.line, when);
    };
    const auto [result, target] = editOccurrence(notification, moveLater);
    switch (result) {
    case EditResult::Written: break;
    case EditResult::Gone:
        // Edited, moved to another time, completed or deleted meanwhile — its old line may now
        // hold another reminder, which must not be moved instead.
        qCInfo(lcReminders) << "Not snoozed: the reminder changed in" << notification.path;
        Q_EMIT errorOccurred(tr("“%1” has changed in the note meanwhile and was not snoozed.").arg(notification.title));
        return false;
    case EditResult::Unchanged:
        qCInfo(lcReminders) << "Nothing to snooze at" << target.path << target.line;
        return false;
    case EditResult::Failed:
        Q_EMIT errorOccurred(tr("Could not snooze the reminder: %1").arg(m_vault->errorString()));
        return false;
    }
    if (m_scheduler)
        m_scheduler->dismissMissed(notification.id);
    return true;
}

bool WorkspaceReminders::complete(const QString &id)
{
    const std::optional<ScheduledNotification> n = find(id);
    return n && applyCompletion(*n, {});
}

bool WorkspaceReminders::completeNotification(const ScheduledNotification &notification, QDate day)
{
    if (!m_vault || !m_index) {
        Q_EMIT errorOccurred(tr("“%1” was not marked done: no notebook is open.").arg(notification.title));
        return false;
    }
    if (!m_wantRunning) {
        // The index is not complete yet: a half-built index must not answer "changed
        // meanwhile". Applied by start().
        qCInfo(lcReminders) << "Done request kept until the notebook is ready:" << notification.path;
        m_pendingDone.append({notification, day});
        return true;
    }
    return applyCompletion(notification, day);
}

std::optional<ScheduledNotification> WorkspaceReminders::current(const ScheduledNotification &notification) const
{
    if (!m_index || !notification.at.isValid())
        return std::nullopt;
    const QList<ScheduledNotification> found = notificationsBetween(*m_index, notification.at, notification.at);
    if (auto n = withId(found, notification.id))
        return n;
    if (!notification.id.startsWith(ProvisionalIdPrefix))
        return std::nullopt;
    // The note's occurrence of that time with the entry's text: the one on the line quick add
    // wrote, else the only one (lines moved since, a sync); two alike elsewhere tell nothing.
    std::optional<ScheduledNotification> titled;
    int count = 0;
    for (const ScheduledNotification &n : found) {
        if (n.path != notification.path || n.title != notification.title)
            continue;
        if (n.line == notification.line)
            return n;
        titled = n;
        ++count;
    }
    return count == 1 ? titled : std::nullopt;
}

bool WorkspaceReminders::foreign(const ScheduledNotification &notification) const
{
    return !notification.vault.isEmpty() && m_vault && notification.vault != m_vault->id();
}

std::pair<WorkspaceReminders::EditResult, ScheduledNotification>
WorkspaceReminders::editOccurrence(const ScheduledNotification &notification,
                                   const std::function<QString(const QString &, const ScheduledNotification &)> &edit)
{
    // The second round runs after the first write found the file changed behind the index's back
    // (the vault took the change in, the index followed it); a third mismatch in a row is
    // reported as a changed note.
    for (int round = 0; round < 2; ++round) {
        // Found again by id (same text and time) for its current line. Not found: the reminder
        // was edited, moved, its task completed (here or on another device) or deleted.
        const std::optional<ScheduledNotification> found = current(notification);
        if (!found)
            return {EditResult::Gone, {}};
        // The file must exist and be readable: writeTextIfUnchanged() would create a deleted one.
        bool ok = false;
        m_vault->readText(found->path, &ok);
        if (!ok)
            return {EditResult::Failed, *found};
        const QString indexed = m_index->content(found->path);
        const QString edited = edit(indexed, *found);
        if (edited == indexed)
            return {EditResult::Unchanged, *found};
        switch (m_vault->writeTextIfUnchanged(found->path, edited, indexed, ChangeSource::User)) {
        case WriteOutcome::Written: return {EditResult::Written, *found};
        case WriteOutcome::Failed: return {EditResult::Failed, *found};
        case WriteOutcome::Changed:
            qCInfo(lcReminders) << "Note changed behind the index, looking the reminder up again:" << found->path;
            break;
        }
    }
    return {EditResult::Gone, {}};
}

bool WorkspaceReminders::applyCompletion(const ScheduledNotification &notification, QDate day)
{
    // Every way out says why: the platform closed the notification already, a silent failure
    // would leave the user believing the task is done.
    if (!m_vault || !m_index) {
        Q_EMIT errorOccurred(tr("“%1” was not marked done: no notebook is open.").arg(notification.title));
        return false;
    }
    if (foreign(notification)) {
        qCInfo(lcReminders) << "Not marked done: a notification of another notebook," << notification.path;
        Q_EMIT errorOccurred(tr("“%1” is in another notebook and was not marked done.").arg(notification.title));
        return false;
    }
    const QDate doneDay = day.isValid() ? day : now().date();
    const auto markDone = [doneDay](const QString &content, const ScheduledNotification &n) {
        // Not on a task (any more): nothing to complete. A notification offers "Done" only for a
        // task's reminder.
        return n.taskLine < 0 ? content : markdown::setTaskStatus(content, n.taskLine, TaskStatus::Done, doneDay);
    };
    const auto [result, target] = editOccurrence(notification, markDone);
    switch (result) {
    case EditResult::Written: break;
    case EditResult::Gone:
    case EditResult::Unchanged:
        // The old line may now hold another task, which must not be completed instead.
        qCInfo(lcReminders) << "Not marked done: the reminder changed in" << notification.path;
        Q_EMIT errorOccurred(
                tr("“%1” has changed in the note meanwhile and was not marked done.").arg(notification.title));
        return false;
    case EditResult::Failed:
        Q_EMIT errorOccurred(tr("Could not mark the task done: %1").arg(m_vault->errorString()));
        return false;
    }
    if (m_scheduler)
        m_scheduler->dismissMissed(notification.id);
    Q_EMIT taskCompleted(target.title);
    return true;
}

bool WorkspaceReminders::showNotification(const QString &id, const QString &title, const QString &body)
{
    NotificationSink *target = sink();
    if (!target)
        return false;
    ScheduledNotification n;
    n.id = id;
    n.nativeId = kRestNativeId; // apart from the reminders' ids (nativeIdFor of 16 hex digits)
    n.title = title.left(120);
    n.body = body;
    n.at = now();
    target->showNow(n);
    return true;
}

bool WorkspaceReminders::sendTestNotification(const QString &title, const QString &body)
{
    NotificationSink *target = sink();
    if (!target)
        return false;
    ScheduledNotification n;
    n.id = kTestId;
    n.nativeId = kTestNativeId;
    n.title = title;
    n.body = body;
    n.at = now();
    target->showNow(n);
    return true;
}

} // namespace brulion::shell
#include "moc_workspacereminders.cpp"
