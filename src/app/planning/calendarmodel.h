// CalendarModel — the days of the calendar view (QML: CalendarView.qml) with their entries from
// reminders::calendarItems(): daily notes (journal dot), task due / scheduled / start / done
// dates and reminders / alarms with their times; recurring tasks and reminders are expanded.
//
//   CalendarModel { vaultIndex: PlanningContext.vaultIndex; mode: "month"; anchorDate: "2026-10-15"
//                   today: DatesHelper.today; weekStart: DatesHelper.weekStart; locale: DatesHelper.locale }
//
// Modes (rows = days):
//   "month"   42 days (6 weeks) starting on `weekStart` at the week of the anchor's 1st
//   "week"    the 7 days of the anchor's week (QML lays out hour rows from `minutes`)
//   "agenda"  the days of [start of the anchor's week, + agendaDays - 1] that have entries,
//             plus today; the range stays while a chosen anchor moves inside it (a day picked
//             in the list moves only the selection), a day outside it starts it at its week
// next() / previous() move the anchor by a month, a week or agendaDays (the agenda: to the
// anchor's weekday in the first week of the next / previous range); goToday(). The anchor is the
// selected day (isSelected); moving it inside the range only updates that role.
//
// Day roles: date ("YYYY-MM-DD"), day, month, year, dayOfWeek (1 = Monday), inMonth, isToday,
// isPast, isWeekend, isSelected, weekNumber (ISO), journalPath ("" = none), hasJournal, items
// (list of entry maps, journals excluded, see below), itemCount, timedCount, kinds (distinct
// mark kinds for dots: due, overdue, scheduled, reminder, alarm, done), label ("Thu, Oct 15"),
// longLabel ("Thursday, October 15"; Polish "czwartek, 15 października"); for the grids:
// orderedItems (openEntriesFirst()), allDay (allDayEntries()), timed (timedLanes()).
//
// Entry maps: { key, kind ("due" | "scheduled" | "start" | "reminder" | "done"), variant (chip:
// "due" | "overdue" | "scheduled" | "reminder" | "alarm" | "done" | "neutral"), icon, time
// ("HH:mm" or ""), minutes (since midnight, -1 = all-day), title (plain text), path, line,
// pageTitle, isTask, status ("todo" … or "" for reminders outside tasks), closed, overdue,
// recurring, alarm, date, spec (the token as written, "YYYY-MM-DD[ HH:mm]": its menu names it),
// occurrence (another date of a series than the written one), rule (the block's 🔁, canonical),
// priority (the task's: "high" …, "" = none), and for events of other calendars (`events`, kind
// "event", variant "event"): color ("#rrggbb"), calendarName, location, endTime ("HH:mm" of its last
// day, "" none), eventKey (WorkspaceCalendars::eventDetails()), allDay, multiDay, continued (a day
// after its first), readOnly — "" / false in the other entries }, and withReminder (a task's date
// that carries the task's reminder of the same day: one entry, not two — its time, unless the
// date has one of its own, is the reminder's; `alarm` is the reminder's; reminderSpec its token;
// CalendarModel.cpp's mergeReminders()). Within a day timed entries come first by time, then all-day ones.
//
// The model watches the index (debounced by refreshDelay ms; refresh() rebuilds at once).
// `today` "" follows the system clock (re-evaluated at midnight). `weekStart` 0 takes the
// vault's weekStartsOn. Everything is local wall-clock dates (QDate arithmetic, never UTC), so
// DST changes cannot shift a day. Created from QML, the model builds its days once, when the
// component is complete (not once per property set on creation). The range's entries come from
// a CalendarCache and the overdue list from an OverdueCache: after an index change only the
// changed notes are computed again. A change of notes that have no calendar entries (no journal
// date, task dates or reminders) and gave none to the range or the overdue list (most autosaves)
// computes nothing; otherwise only the days whose entries changed get dataChanged, and
// itemsChanged (with `revision`) comes only when something the model shows changed.
//
// `active` (default true): while false — CalendarView kept hidden by ShellRouteView — an index
// change (or midnight) only marks the days stale; they are computed once when `active` is true
// again, before the view's next frame. The first fill and changes of the model's own properties
// (mode, anchor, …) are computed as before, also while inactive.
#pragma once

#include "eventsource.h"
#include "index/notecache.h"
#include "reminders/calendar.h"
#include "types.h"

#include <QAbstractListModel>
#include <QDate>
#include <QHash>
#include <QPointer>
#include <QQmlParserStatus>
#include <QSet>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>

#include <functional>
#include <memory>

namespace brulion {
class VaultIndex;
} // namespace brulion

namespace brulion::planning {

/// The open tasks (todo, doing) whose due date passed, kept per note across index changes: after
/// a change only the changed notes are looked at again (CalendarModel's overdue list).
class OverdueCache {
public:
    struct Overdue {
        DateSpec due;
        VaultPath path;
        Task task;
    };
    struct Found {
        QList<Overdue> tasks; ///< by due date (ties: page path, then document order), at most `max`
        int total = 0;        ///< how many there are
        QList<VaultPath> notes; ///< the notes with overdue tasks (all of them), sorted
    };
    /// The tasks due before `today`.
    Found tasks(const VaultIndex &index, QDate today, int max);
    /// What the last tasks() looked at again (tests).
    const NoteCacheSync &lastSync() const { return m_last; }

private:
    NoteCache<QList<Overdue>> m_notes; ///< notes with overdue tasks, each in document order
    NoteCacheSync m_last;
};

/// `items` (entry maps) with the open ones first, a stable partition: times keep their order (the
/// month's pills and "+N more" hide finished entries first).
QVariantList openEntriesFirst(const QVariantList &items);
/// The entries of `items` without a time (minutes < 0), in order (the week's all-day strip).
QVariantList allDayEntries(const QVariantList &items);
/// The timed entries of `items` (minutes ≥ 0, by time) in lanes, for the week's hour grid:
/// [{ entry, lane, lanes }] — an entry starting within 45 minutes of its group's first one shares
/// the group's width (lane 0…lanes-1).
QVariantList timedLanes(const QVariantList &items);

class CalendarModel : public QAbstractListModel, public QQmlParserStatus {
    Q_OBJECT
    Q_INTERFACES(QQmlParserStatus)

    /// The VaultIndex to read (QObject* so QML can pass PlanningContext.vaultIndex).
    Q_PROPERTY(QObject *vaultIndex READ vaultIndexObject WRITE setVaultIndexObject NOTIFY vaultIndexChanged FINAL)
    /// "month" | "week" | "agenda".
    Q_PROPERTY(QString mode READ mode WRITE setMode NOTIFY modeChanged FINAL)
    /// Selected day ("YYYY-MM-DD"); defines the range. Default: today.
    Q_PROPERTY(QString anchorDate READ anchorDate WRITE setAnchorDate NOTIFY anchorDateChanged FINAL)
    /// Today ("YYYY-MM-DD"); "" = the system clock.
    Q_PROPERTY(QString today READ today WRITE setToday NOTIFY todayChanged FINAL)
    /// First day of the week (1 = Monday … 7 = Sunday); 0 = the vault's setting.
    Q_PROPERTY(int weekStart READ weekStart WRITE setWeekStart NOTIFY weekStartChanged FINAL)
    /// "pl" (default) | "en": labels and titles.
    Q_PROPERTY(QString locale READ locale WRITE setLocale NOTIFY localeChanged FINAL)
    /// Length of the agenda window in days (1–366, default 28).
    Q_PROPERTY(int agendaDays READ agendaDays WRITE setAgendaDays NOTIFY agendaDaysChanged FINAL)
    /// Debounce of rebuilds after index changes, ms (default 120).
    Q_PROPERTY(int refreshDelay READ refreshDelay WRITE setRefreshDelay NOTIFY refreshDelayChanged FINAL)
    /// The days follow the index and the clock (false: a change only marks them stale; they are
    /// computed again when this is true again — a hidden view).
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged FINAL)
    /// Events not kept in the notes (an EventSource: `Workspace.calendars` — subscriptions and
    /// CalDAV calendars); null: the notes' entries only.
    Q_PROPERTY(QObject *events READ eventsObject WRITE setEventsObject NOTIFY eventsSourceChanged FINAL)

    Q_PROPERTY(QString rangeStart READ rangeStart NOTIFY rangeChanged FINAL)
    Q_PROPERTY(QString rangeEnd READ rangeEnd NOTIFY rangeChanged FINAL)
    /// Header: "October 2026" / "October 12–18, 2026" / "October 15 – November 11, 2026" (Polish
    /// with genitive month names: "12–18 października 2026").
    Q_PROPERTY(QString title READ title NOTIFY rangeChanged FINAL)
    /// The same for narrow headers: "October 2026" / "Oct 12–18" / "Sep 28 – Oct 4" (the year
    /// only when the range is not in today's year).
    Q_PROPERTY(QString shortTitle READ shortTitle NOTIFY rangeChanged FINAL)
    /// Month shown by the month grid (also the anchor's month in other modes).
    Q_PROPERTY(int displayYear READ displayYear NOTIFY rangeChanged FINAL)
    Q_PROPERTY(int displayMonth READ displayMonth NOTIFY rangeChanged FINAL)
    /// The effective first weekday (1–7).
    Q_PROPERTY(int effectiveWeekStart READ effectiveWeekStart NOTIFY rangeChanged FINAL)
    /// The anchor is today (the "Today" button has nothing to do).
    Q_PROPERTY(bool showingToday READ showingToday NOTIFY rangeChanged FINAL)

    /// Entries (journals excluded) within the range.
    Q_PROPERTY(int itemCount READ itemCount NOTIFY itemsChanged FINAL)
    /// Open tasks due before today: [{ key, title, path, line, pageTitle, due, dueLabel, status,
    /// recurring }], oldest first (at most MaxOverdue; overdueCount has the full number).
    Q_PROPERTY(QVariantList overdue READ overdue NOTIFY itemsChanged FINAL)
    Q_PROPERTY(int overdueCount READ overdueCount NOTIFY itemsChanged FINAL)
    /// Week mode: earliest / latest hour with a timed entry in the range (defaults 8 / 18).
    Q_PROPERTY(int firstHour READ firstHour NOTIFY itemsChanged FINAL)
    Q_PROPERTY(int lastHour READ lastHour NOTIFY itemsChanged FINAL)
    /// Grows with every rebuild that changed what the model shows (bind day panels to it).
    Q_PROPERTY(int revision READ revision NOTIFY itemsChanged FINAL)
    /// The most all-day entries (allDayEntries()) of a day of the range.
    Q_PROPERTY(int maxAllDay READ maxAllDay NOTIFY itemsChanged FINAL)

public:
    static constexpr int MaxOverdue = 200;

    enum Role {
        DateRole = Qt::UserRole + 1,
        DayRole,
        MonthRole,
        YearRole,
        DayOfWeekRole,
        InMonthRole,
        IsTodayRole,
        IsPastRole,
        IsWeekendRole,
        IsSelectedRole,
        WeekNumberRole,
        JournalPathRole,
        HasJournalRole,
        ItemsRole,
        ItemCountRole,
        TimedCountRole,
        KindsRole,
        LabelRole,
        LongLabelRole,
        OrderedItemsRole,
        AllDayRole,
        TimedRole,
        OpenKindsRole,
    };
    Q_ENUM(Role)

    explicit CalendarModel(QObject *parent = nullptr);
    ~CalendarModel() override;

    // QAbstractListModel
    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role = Qt::DisplayRole) const override;
    QHash<int, QByteArray> roleNames() const override;

    // QQmlParserStatus: properties set while QML creates the model rebuild once, at the end.
    void classBegin() override;
    void componentComplete() override;

    VaultIndex *vaultIndex() const;
    void setVaultIndex(VaultIndex *index);
    QObject *vaultIndexObject() const;
    void setVaultIndexObject(QObject *index);

    QString mode() const { return m_mode; }
    void setMode(const QString &mode);
    QString anchorDate() const;
    void setAnchorDate(const QString &date);
    QString today() const { return m_todayText; }
    void setToday(const QString &today);
    int weekStart() const { return m_weekStart; }
    void setWeekStart(int weekStart);
    QString locale() const { return m_locale; }
    void setLocale(const QString &locale);
    int agendaDays() const { return m_agendaDays; }
    void setAgendaDays(int days);
    int refreshDelay() const { return m_refreshTimer.interval(); }
    void setRefreshDelay(int msec);
    bool isActive() const { return m_active; }
    void setActive(bool active);
    /// An index change came while inactive: the days are computed when the model is active again.
    bool isStale() const { return m_stale; }
    /// Rebuilds that computed the days (tests: a change without calendar entries computes nothing).
    int rebuildCount() const { return m_rebuilds; }

    QString rangeStart() const;
    QString rangeEnd() const;
    QString title() const;
    QString shortTitle() const;
    int displayYear() const { return anchor().year(); }
    int displayMonth() const { return anchor().month(); }
    int effectiveWeekStart() const { return int(weekStartDay()); }
    bool showingToday() const { return anchor() == currentDay(); }
    int itemCount() const { return m_itemCount; }
    QVariantList overdue() const { return m_overdue; }
    int overdueCount() const { return m_overdueCount; }
    int firstHour() const { return m_firstHour; }
    int lastHour() const { return m_lastHour; }
    int revision() const { return m_revision; }
    int maxAllDay() const { return m_maxAllDay; }

    /// Move the anchor by one period of the mode (month / week / agenda window).
    Q_INVOKABLE void next();
    Q_INVOKABLE void previous();
    /// Anchor = today.
    Q_INVOKABLE void goToday();
    /// Move the anchor by `days` (keyboard navigation); the range follows when it leaves it.
    Q_INVOKABLE void moveAnchor(int days);
    /// Entries of any day (not only the range): the journal first ({ kind: "journal", path,
    /// title }), then the entries as in `items`.
    Q_INVOKABLE QVariantList dayItems(const QString &date) const;
    /// dayItems() without the journal, the open entries first (stable: times keep their order) —
    /// CalendarDayPanel's "Plan of the day".
    Q_INVOKABLE QVariantList dayEntries(const QString &date) const;
    /// The next open entries after `date` (its following days, at most 62 of them; no journal, no
    /// done or cancelled ones), by day and time, at most `limit` — CalendarDayPanel's "Coming up"
    /// when the selected day has nothing planned (UX benchmark round 6, `tasks`: "'Nothing
    /// planned' while items hide behind '+3 more'"). Each as in dayItems(), its `date` set.
    Q_INVOKABLE QVariantList upcomingEntries(const QString &date, int limit) const;
    /// The day has a daily note.
    Q_INVOKABLE bool dayHasJournal(const QString &date) const;
    /// { "YYYY-MM-DD": [kinds] } for BDatePicker / BReminderDialog marks within [from, to]
    /// (at most 400 days).
    Q_INVOKABLE QVariantMap marks(const QString &from, const QString &to) const;
    /// Row of `date` in the model, -1 when not shown.
    Q_INVOKABLE int rowForDate(const QString &date) const;
    /// Month mode: the most entries of a day in each week of the range (one per row of seven
    /// days; empty in the other modes) — CalendarMonthGrid's row heights (monthRowHeights()).
    Q_INVOKABLE QList<int> weekLoads() const;
    /// The heights of the month's week rows in `total` px (integers, summing to `total`): equal
    /// while every week's busiest day fits an equal row; else a week needs `header + load *
    /// perItem` (at least `minRow`): when all of them fit, each gets what it needs and an equal
    /// part of the rest; else the weeks needing less than their share get what they need and the
    /// busier ones share the rest equally (max-min fair). UX benchmark round 7, `tasks`:
    /// pills cut and hidden behind "+3 more" beside empty weeks — "let a day cell grow".
    /// `items` (a day's entries, as `orderedItems`) as lines "time, title, state" — the state
    /// `done` or `cancelled` for a finished one, as CalendarMonthGrid.entryName() — for the month's
    /// keyboard tooltip on the selected day (UX benchmark round 7, `tasks`: titles cut in pills).
    Q_INVOKABLE QString entryLines(const QVariantList &items, const QString &done, const QString &cancelled) const;
    /// (An instance's method: QML calls no static one through a type.)
    Q_INVOKABLE QList<qreal> monthRowHeights(const QList<int> &loads, qreal total, qreal minRow, qreal header,
                                             qreal perItem) const
    {
        return rowHeightsFor(loads, total, minRow, header, perItem);
    }
    static QList<qreal> rowHeightsFor(const QList<int> &loads, qreal total, qreal minRow, qreal header, qreal perItem);
    /// Rebuild now.
    Q_INVOKABLE void refresh();

    /// Test hook: the clock used when `today` is "".
    void setClock(std::function<QDate()> clock);
    /// The caches of the range's entries and of the overdue list (C++ only; default: the
    /// model's own). Widgets keep them across the models they create per publish. Set them
    /// before the model builds.
    void setCaches(std::shared_ptr<CalendarCache> calendar, std::shared_ptr<OverdueCache> overdue);

    QObject *eventsObject() const;
    void setEventsObject(QObject *source);

Q_SIGNALS:
    void vaultIndexChanged();
    void modeChanged();
    void anchorDateChanged();
    void todayChanged();
    void weekStartChanged();
    void localeChanged();
    void agendaDaysChanged();
    void refreshDelayChanged();
    void activeChanged();
    void eventsSourceChanged();
    void rangeChanged();
    void itemsChanged();

private:
    struct Day {
        QDate date;
        VaultPath journal;
        QVariantList items;
        int timed = 0;
        QStringList kinds;

        friend bool operator==(const Day &, const Day &) = default;
    };

    QDate currentDay() const;
    QDate anchor() const;
    Qt::DayOfWeek weekStartDay() const;
    /// [first, last] of the range for `anchor` in the current mode.
    std::pair<QDate, QDate> rangeFor(QDate anchor) const;
    /// next() / previous(): the anchor a month or a week later (`periods` 1) or earlier (-1); in the
    /// agenda its weekday in the first week of the range after (before) the one holding it.
    QDate stepped(int periods) const;
    void scheduleRefresh();
    /// The index changed (the debounce is over): rebuild unless no changed note can show here.
    void refreshFromIndex();
    /// Nothing the days or the overdue list show can differ since the last rebuild: the changed
    /// notes gave no entries then (m_notes) and have none now. Then the days count as computed
    /// at the index's current version.
    bool unaffectedByIndexChanges();
    /// rebuild(forceReset), or once when the QML component is complete.
    void requestRebuild(bool forceReset);
    void rebuild(bool forceReset);
    /// The entry map of `item`; `reminder`: the task's reminder of the same day it carries.
    QVariantMap itemMap(const CalendarItem &item, QDate today, const CalendarItem *reminder = nullptr) const;
    QVariantMap eventMap(const ExternalEvent &event, QDate today) const;
    void scheduleMidnight();

    QPointer<VaultIndex> m_index;
    QPointer<EventSource> m_events;
    QMetaObject::Connection m_eventsConnection;
    bool m_eventsDirty = false; ///< the events changed: the next refresh rebuilds whatever the index did
    QMetaObject::Connection m_indexConnection;
    std::shared_ptr<CalendarCache> m_calendar;    ///< the range's entries
    std::shared_ptr<OverdueCache> m_overdueTasks; ///< open tasks due before today
    QString m_mode = QStringLiteral("month");
    QDate m_anchor; ///< invalid = today
    QString m_todayText;
    QDate m_today;  ///< parsed m_todayText
    int m_weekStart = 0;
    QString m_locale = QStringLiteral("pl");
    int m_agendaDays = 28;
    std::function<QDate()> m_clock;

    QDate m_rangeStart;
    QDate m_rangeEnd;
    /// The agenda's first day while it is shown (invalid in the other modes): kept while the
    /// anchor moves inside the agenda's range.
    QDate m_agendaStart;
    Qt::DayOfWeek m_rangeWeekStart = Qt::Monday; ///< effectiveWeekStart as rangeChanged() last told
    QList<Day> m_days;
    QHash<QDate, int> m_rowOf;
    int m_itemCount = 0;
    QVariantList m_overdue;
    int m_overdueCount = 0;
    int m_firstHour = 8;
    int m_lastHour = 18;
    int m_revision = 0;
    int m_maxAllDay = 0;

    /// The notes the days' entries (journals included) and the overdue list came from.
    QSet<VaultPath> m_notes;
    /// The index (serial, version) the days were computed at.
    quint64 m_builtSerial = 0;
    int m_builtVersion = -1;
    int m_rebuilds = 0;

    QTimer m_refreshTimer;
    QTimer m_midnightTimer;
    bool m_completing = false;     ///< between classBegin() and componentComplete()
    bool m_rebuildPending = false; ///< a rebuild was requested meanwhile
    bool m_resetPending = false;   ///< … with forceReset
    bool m_active = true;
    bool m_stale = false;      ///< an index change (or midnight) came while inactive
    bool m_staleReset = false; ///< … that needs a reset (midnight: today moved)
};

} // namespace brulion::planning
