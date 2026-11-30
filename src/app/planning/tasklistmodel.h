// TaskListModel — the vault's tasks for TasksView.qml, in sections:
//
//   overdue   Overdue       open (not done/cancelled) with a due date before today
//   today     Today         due or scheduled today, or scheduled in the past (rolled over)
//   tomorrow  Tomorrow      due / scheduled tomorrow
//   thisWeek  This week     until the end of today's week (per weekStart)
//   later     Later         after this week (a start date 🛫 in the future counts too)
//   noDate    No date       no due / scheduled date
//   done      Done          done and cancelled tasks, most recently finished first (collapsed
//                           by default)
//
// The section date of an open task is the earlier of its due and scheduled dates; a task with
// neither is filed by its next reminder (⏰ in the block, as quick capture writes "… jutro o 9").
//
//   TaskListModel { vaultIndex: PlanningContext.vaultIndex; today: DatesHelper.today; tagFilter: "praca" }
//
// Filters: tagFilter (also sub-tags, block / ancestor / page tags), pageFilter (a page path),
// folderFilter (path prefix), priorityFilter ("" | "highest" … "lowest" | "none"),
// statusFilter ("all" | "open" | "todo" | "doing" | "deferred" | "done" | "cancelled"),
// textFilter (words, case- and diacritic-insensitive). They are evaluated by the query engine
// (index/query.h) from the text in `queryText` — so "Show as query" shows exactly what
// the list shows (docs/SYNTAX.md §10). sortKey: "due" (default) | "priority" | "page" |
// "created" orders tasks inside each section.
//
// Rows are section headers and tasks (rowType "header" | "task"); the tasks of collapsed
// sections are left out, their header stays (with the count). Empty sections have no header.
//
// Subtasks (nestSubtasks, default true): a listed task whose ancestor in its outline is a listed
// task follows the nearest such ancestor, indented (depth 1, 2, …), its siblings in the note's
// order — in that ancestor's section, also a done subtask of an open task. A subtask more urgent
// than the section its ancestor is shown in (an earlier section: an overdue step of a task for
// later, an open step of a done task) is listed on its own in its section instead, so nothing is
// shown later than its own section says. Filters apply to subtasks as to any task. Section counts
// (headers, `sections`) count the tasks shown in the section; overdueCount and todayCount count
// the tasks by their own section. With nestSubtasks false every task is a row at depth 0.
// A task's subtasks fold (toggleSubtasks(key), view state: nothing is written, kept while the model
// lives; a folded task followed by its text when an edit moves it to another line of its note);
// the section counts keep counting them.
// Created from QML, the model builds its rows once, when the component is complete (not once
// per property set on creation); afterwards every change of a property rebuilds at once.
// After an index change only the changed notes are evaluated again (a QueryCache) and their
// tasks merged into the sorted list; rows then move, appear or disappear as before, and only the
// rows whose data changed (a changed note's tasks, a moved section count, a fold) get dataChanged.
// A change of notes that had no listed tasks and have none now (most autosaves) computes nothing
// more (docs/PERFORMANCE.md "Only what is on screen").
//
// `active` (default true): while false — TasksView kept hidden by ShellRouteView, the side
// panel's day tasks out of sight — an index change only marks the rows stale; they are computed
// once when `active` is true again, before the view's next frame. The first fill and changes of
// the model's own properties (filters, today, …) are computed as before, also while inactive.
//
// `host` (an EditorHost: PlanningContext.host, the Workspace): a task's macros of extensions
// (`{{ext:…}}`, docs/EXTENSIONS.md "Macros") show what the host computed for the task's note, as
// in the editor — never by running an extension while rendering; when what they show changes
// (EditorHost::macrosChanged) only the rows that show a macro are rendered again (a hidden model:
// when shown). Without a host a macro shows as written.
//
// Header roles: rowType, section, sectionLabel, sectionCount, collapsed, sectionRange (the days the
// section covers, for the new look's meta: Today's, Tomorrow's and This week's — "cz 15 paź",
// "pt 16 paź – nd 18 paź" —, "" for the others).
// A task row's section is the section it is shown in; depth: 0, or how deep a subtask is nested;
// subtaskCount: the subtasks listed under it (any depth, also folded ones); folded: they are hidden.
// Task roles (also on headers, empty): key ("path:line"), text (plain), html (escaped rich
// text: links and tags clickable — page:/tag: URLs), status, path, line, pageTitle, folder,
// isJournal, due ("YYYY-MM-DD[ HH:mm]"), dueLabel ("tomorrow", "Fri, Oct 17"), overdue, scheduled,
// scheduledLabel, start, startLabel, recurrence (canonical), recurrenceLabel (UI language),
// priority (0 = none … 5 = highest), priorityName, tags, reminderLabel (next reminder in the
// block, "jutro 09:00"), reminderAlarm, reminderSpec (that reminder as the index reads it, "YYYY-MM-DD
// HH:mm": its chip's menu names it), doneDate, created; dependencies and time (docs/SYNTAX.md §5):
// blocked, blockedBy (the text of an open task it waits for), blockedById (its id: a taskdep: link
// opens it), blockingCount (open tasks waiting for it), dependencyProblem ("missing" | "cycle" |
// ""), progress ("3/5" of its subtasks, "" without), progressComplete, timeLabel ("1 h 05 min +
// od 10:00", "" without), clockRunning.
//
// timeSummary(group, range): the time clocked on the listed tasks (the filters apply) per day,
// page, tag or task (index/tasktime.h) — the view's "Time spent".
#pragma once

#include "editorhost.h"
#include "index/notecache.h"
#include "index/vaultindex.h"
#include "markdown/inlinerenderer.h"
#include "types.h"

#include <QAbstractListModel>
#include <QCollatorSortKey>
#include <QDate>
#include <QPointer>
#include <QQmlParserStatus>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <optional>

namespace brulion {
class QueryCache;
struct QueryItem;
} // namespace brulion

namespace brulion::planning {

class TaskListModel : public QAbstractListModel, public QQmlParserStatus {
    Q_OBJECT
    Q_INTERFACES(QQmlParserStatus)

    Q_PROPERTY(QObject *vaultIndex READ vaultIndexObject WRITE setVaultIndexObject NOTIFY vaultIndexChanged FINAL)
    /// What the tasks' macros show (EditorHost::macroView); null: as written.
    Q_PROPERTY(brulion::EditorHost *host READ host WRITE setHost NOTIFY hostChanged FINAL)
    /// Today ("YYYY-MM-DD"); "" = the system clock.
    Q_PROPERTY(QString today READ today WRITE setToday NOTIFY todayChanged FINAL)
    /// First weekday for "This week" (1 = Monday … 7 = Sunday); 0 = the vault's setting.
    Q_PROPERTY(int weekStart READ weekStart WRITE setWeekStart NOTIFY weekStartChanged FINAL)
    Q_PROPERTY(QString locale READ locale WRITE setLocale NOTIFY localeChanged FINAL)
    /// Renderer colours (see BlockEditor.rendererPalette).
    Q_PROPERTY(QVariantMap palette READ palette WRITE setPalette NOTIFY paletteChanged FINAL)

    Q_PROPERTY(QString tagFilter READ tagFilter WRITE setTagFilter NOTIFY filtersChanged FINAL)
    Q_PROPERTY(QString pageFilter READ pageFilter WRITE setPageFilter NOTIFY filtersChanged FINAL)
    Q_PROPERTY(QString folderFilter READ folderFilter WRITE setFolderFilter NOTIFY filtersChanged FINAL)
    Q_PROPERTY(QString priorityFilter READ priorityFilter WRITE setPriorityFilter NOTIFY filtersChanged FINAL)
    Q_PROPERTY(QString statusFilter READ statusFilter WRITE setStatusFilter NOTIFY filtersChanged FINAL)
    Q_PROPERTY(QString textFilter READ textFilter WRITE setTextFilter NOTIFY filtersChanged FINAL)
    Q_PROPERTY(QString sortKey READ sortKey WRITE setSortKey NOTIFY sortKeyChanged FINAL)
    /// Any filter set (the "clear filters" button).
    Q_PROPERTY(bool filtered READ filtered NOTIFY filtersChanged FINAL)
    /// Subtasks under the task they belong to (see above); false: a flat list.
    Q_PROPERTY(bool nestSubtasks READ nestSubtasks WRITE setNestSubtasks NOTIFY nestSubtasksChanged FINAL)
    /// Keys of collapsed sections (default ["done"]).
    Q_PROPERTY(QStringList collapsedSections READ collapsedSections WRITE setCollapsedSections NOTIFY collapsedSectionsChanged FINAL)

    /// The equivalent ```query (SYNTAX §10) of the filters and the sort.
    Q_PROPERTY(QString queryText READ queryText NOTIFY filtersChanged FINAL)
    /// [{ key, label, count, collapsed }] of the non-empty sections, in order.
    Q_PROPERTY(QVariantList sections READ sections NOTIFY countsChanged FINAL)
    /// Tasks matching the filters / open ones among them / overdue / due today.
    Q_PROPERTY(int totalCount READ totalCount NOTIFY countsChanged FINAL)
    Q_PROPERTY(int openCount READ openCount NOTIFY countsChanged FINAL)
    Q_PROPERTY(int overdueCount READ overdueCount NOTIFY countsChanged FINAL)
    Q_PROPERTY(int todayCount READ todayCount NOTIFY countsChanged FINAL)
    /// Tasks in the whole vault (no filters) — distinguishes "no tasks" from "none match".
    Q_PROPERTY(int vaultTaskCount READ vaultTaskCount NOTIFY countsChanged FINAL)
    /// Debounce of rebuilds after index changes, ms (default 150).
    Q_PROPERTY(int refreshDelay READ refreshDelay WRITE setRefreshDelay NOTIFY refreshDelayChanged FINAL)
    /// The rows follow the index (false: an index change only marks them stale; they are computed
    /// again when this is true again — a hidden view).
    Q_PROPERTY(bool active READ isActive WRITE setActive NOTIFY activeChanged FINAL)

public:
    enum Role {
        RowTypeRole = Qt::UserRole + 1,
        SectionRole,
        SectionLabelRole,
        SectionCountRole,
        CollapsedRole,
        KeyRole,
        TextRole,
        HtmlRole,
        StatusRole,
        PathRole,
        LineRole,
        PageTitleRole,
        FolderRole,
        IsJournalRole,
        DueRole,
        DueLabelRole,
        OverdueRole,
        ScheduledRole,
        ScheduledLabelRole,
        StartRole,
        StartLabelRole,
        RecurrenceRole,
        RecurrenceLabelRole,
        PriorityRole,
        PriorityNameRole,
        TagsRole,
        ReminderLabelRole,
        ReminderAlarmRole,
        ReminderSpecRole,
        DoneDateRole,
        CreatedRole,
        BlockedRole,
        BlockedByRole,
        BlockedByIdRole,
        BlockingCountRole,
        DependencyProblemRole,
        ProgressRole,
        ProgressCompleteRole,
        TimeLabelRole,
        ClockRunningRole,
        DepthRole,
        SubtaskCountRole,
        FoldedRole,
        SectionRangeRole,
    };
    Q_ENUM(Role)

    explicit TaskListModel(QObject *parent = nullptr);
    ~TaskListModel() override;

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
    EditorHost *host() const { return m_host.data(); }
    void setHost(EditorHost *host);

    QString today() const { return m_todayText; }
    void setToday(const QString &today);
    int weekStart() const { return m_weekStart; }
    void setWeekStart(int weekStart);
    QString locale() const { return m_locale; }
    void setLocale(const QString &locale);
    QVariantMap palette() const { return m_paletteMap; }
    void setPalette(const QVariantMap &palette);

    QString tagFilter() const { return m_tag; }
    void setTagFilter(const QString &tag);
    QString pageFilter() const { return m_page; }
    void setPageFilter(const QString &path);
    QString folderFilter() const { return m_folder; }
    void setFolderFilter(const QString &folder);
    QString priorityFilter() const { return m_priority; }
    void setPriorityFilter(const QString &priority);
    QString statusFilter() const { return m_status; }
    void setStatusFilter(const QString &status);
    QString textFilter() const { return m_text; }
    void setTextFilter(const QString &text);
    QString sortKey() const { return m_sort; }
    void setSortKey(const QString &key);
    bool filtered() const;
    bool nestSubtasks() const { return m_nestSubtasks; }
    void setNestSubtasks(bool nest);
    QStringList collapsedSections() const { return m_collapsed; }
    void setCollapsedSections(const QStringList &keys);

    QString queryText() const;
    QVariantList sections() const;
    int totalCount() const { return m_total; }
    int openCount() const { return m_open; }
    int overdueCount() const { return m_overdue; }
    int todayCount() const { return m_todayCount; }
    int vaultTaskCount() const { return m_vaultTasks; }
    int refreshDelay() const { return m_refreshTimer.interval(); }
    void setRefreshDelay(int msec);
    bool isActive() const { return m_active; }
    void setActive(bool active);
    /// An index change came while inactive: the rows are computed when the model is active again.
    bool isStale() const { return m_stale; }
    /// Rebuilds that evaluated the query (tests: a change without tasks computes nothing).
    int rebuildCount() const { return m_rebuilds; }

    /// Collapse / expand a section.
    Q_INVOKABLE void toggleSection(const QString &key);
    /// Fold / unfold the subtasks of the task "path:line" (a task without listed subtasks: nothing).
    Q_INVOKABLE void toggleSubtasks(const QString &key);
    Q_INVOKABLE void setSubtasksFolded(const QString &key, bool folded);
    /// Remove every filter (the sort stays).
    Q_INVOKABLE void clearFilters();
    /// Take the filters from a query text (route {view: "tasks", query}): tag, page, path,
    /// priority, status and text filters are applied (one value each; other filters ignored).
    /// Returns false (and changes nothing) when the query does not parse.
    Q_INVOKABLE bool applyQuery(const QString &query);
    /// Filter choices for the menus: tags [{ value, label, count }] (most used first), folders
    /// [{ value, label, count }], pages [{ value, label, count }] — only places with tasks.
    Q_INVOKABLE QVariantList tagChoices(int limit = 50) const;
    Q_INVOKABLE QVariantList folderChoices(int limit = 50) const;
    Q_INVOKABLE QVariantList pageChoices(int limit = 50) const;
    /// All choices of `kind` ("tag" | "page" | "folder") as TasksFilterBar's BPalette rows:
    /// [{ title (the label), subtitle ("3 zadania"; pages: "<folder> · 3 zadania"), icon, value }]
    /// (translated in TasksFilterBar's context); [] for another kind.
    Q_INVOKABLE QVariantList paletteChoices(const QString &kind) const;
    /// Row of the task "path:line", -1 when not listed.
    Q_INVOKABLE int rowOfKey(const QString &key) const;
    /// The row's data as a map (QML helpers, tests).
    Q_INVOKABLE QVariantMap get(int row) const;
    /// Rebuild now.
    Q_INVOKABLE void refresh();
    /// Time clocked on the listed tasks: `group` "day" | "page" | "tag" | "task", `range` "today" |
    /// "week" (today's week) | "month" | "all"; { rows: [{ key, label, seconds, duration ("1 h 05
    /// min"), tasks, path, line }], total, totalLabel, tasks } — a running clock counts up to now.
    Q_INVOKABLE QVariantMap timeSummary(const QString &group, const QString &range) const;

    /// Test hook: the clock used when `today` is "".
    void setClock(std::function<QDate()> clock);
    /// The QueryCache the model evaluates its query with (C++ only; default: its own). Widgets
    /// keep one across the models they create per publish. Set it before the model builds.
    void setQueryCache(std::shared_ptr<QueryCache> cache);

    /// The section of a task for `today` (keys as above); `reminder` is the date of the block's
    /// next reminder (used when the task has no due / scheduled date).
    static QString sectionOf(const Task &task, QDate today, Qt::DayOfWeek weekStart,
                             std::optional<QDate> reminder = std::nullopt);
    /// The day an open task is filed under (see sectionOf()): the earlier of due and scheduled,
    /// else `reminder`, else a start date after `today`; nullopt when it has none (no date).
    static std::optional<QDate> filingDate(const Task &task, QDate today,
                                           std::optional<QDate> reminder = std::nullopt);
    /// The reminder of a block that counts on `today`: the earliest on or after `today`, else
    /// the first of them (all are in the past); nullopt without reminders.
    static std::optional<Reminder> nextReminder(const QList<Reminder> &reminders, QDate today);
    /// Section keys in display order.
    static QStringList sectionKeys();
    /// Translated section label.
    static QString sectionLabel(const QString &key);

Q_SIGNALS:
    void vaultIndexChanged();
    void hostChanged();
    void todayChanged();
    void weekStartChanged();
    void localeChanged();
    void paletteChanged();
    void filtersChanged();
    void sortKeyChanged();
    void nestSubtasksChanged();
    void collapsedSectionsChanged();
    void countsChanged();
    void refreshDelayChanged();
    void activeChanged();

private:
    struct Item {
        TaskRef ref;
        QString key;       ///< "path:line" (taskKey(), made once)
        quint64 built = 0; ///< the rebuild that made the item (m_buildSerial)
        QString section;
        QString pageTitle;
        QString folder;
        bool isJournal = false;
        QStringList tags;
        std::optional<Reminder> reminder;
        // Dependencies (computed with the item: a change of another note's task is logged for
        // this note, which is then made again) and subtasks.
        bool blocked = false;
        QString blockedBy;
        QString blockedById;
        int blockingCount = 0;
        QString dependencyProblem;
        int progressDone = 0;
        int progressTotal = 0;
        /// Block indices of the task's ancestors that are tasks, the nearest first.
        QList<int> taskAncestors;
        // What the list is sorted by (itemLess()).
        qsizetype sectionRank = 0;
        std::optional<QDate> finished; ///< the done section's date
        int priority = 0;              ///< priorityRank()
        std::optional<DateSpec> date;  ///< the sort date, else the reminder's
        int title = 0;                 ///< m_titleRank of pageTitle
        mutable QString html; ///< rendered lazily
        mutable bool rendered = false;
        mutable bool showsMacro = false; ///< `html` asked the host what a macro shows
    };
    struct Row {
        bool header = false;
        QString section; ///< the section the row is shown in
        int item = -1;   ///< index into m_items
        int depth = 0;   ///< a subtask's nesting under the task it follows
        int subtasks = 0; ///< the subtasks listed under it (layoutTasks())
        // What the row shows besides its item (rebuildRows()): compared to tell changed rows.
        int sectionCount = 0;   ///< tasks shown in its section
        bool folded = false;    ///< a task whose subtasks are hidden
        bool collapsed = false; ///< a header of a collapsed section
    };
    /// Which rows rebuildRows() signals as changed besides those whose own fields changed.
    enum class ItemsChanged {
        None,  ///< no item was made again (a fold, a collapsed section)
        Fresh, ///< the items made by this rebuild (Item::built == m_buildSerial)
        All,   ///< every row (the rich text of every task may differ: names, locale, a full build)
    };

    QDate currentDay() const;
    Qt::DayOfWeek weekStartDay() const;
    void scheduleRefresh();
    /// rebuild(), or once when the QML component is complete.
    void requestRebuild();
    void rebuild();
    /// The model's item for a task of the query's result (Item::title not set).
    Item makeItem(const QueryItem &qi, QDate today, Qt::DayOfWeek weekStart);
    /// Rank the page titles of `items` in compareNames() order (m_titleRank) and set Item::title.
    void rankTitles(QList<Item> &items);
    /// The list order: section, then the sort key's fields, then title, path and line.
    bool itemLess(const Item &a, const Item &b) const;
    /// The task rows in display order (subtasks under their tasks) and the section counts.
    void layoutTasks();
    /// m_folded's keys after the tasks moved (layoutTasks()).
    void followFoldedTasks();
    QString rowKey(const Row &row) const;
    void rebuildRows(ItemsChanged changed = ItemsChanged::None);
    /// The query evaluated again only for notes that had no listed task and have none now (and
    /// no name changed): nothing to do but the vault's task count.
    bool unchangedRows(const QSet<VaultPath> &changed, const QList<Item> &fresh) const;
    void filtersEdited();
    /// Set a filter member to `value`: filtersChanged() and a rebuild when it changed.
    void setFilter(QString &filter, const QString &value);
    QVariant taskRowData(const Item &item, int role) const;
    QVariant sectionRowData(const QString &section, int role) const;
    /// SectionRangeRole: the days `section` covers ("" when it covers no fixed days).
    QString sectionRange(const QString &section) const;
    QString pageQueryValue(const QString &path) const;
    /// The item's rich text (HtmlRole): rendered, its macros as the host shows them.
    QString renderItem(const Item &item) const;
    /// EditorHost::macrosChanged: the rendered rows that show a macro, again (when active).
    void followMacros();

    QPointer<VaultIndex> m_index;
    QMetaObject::Connection m_indexConnection;
    QPointer<EditorHost> m_host;
    bool m_macrosStale = false; ///< macrosChanged() while inactive: followed when active
    QString m_todayText;
    QDate m_today;
    int m_weekStart = 0;
    QString m_locale = QStringLiteral("pl");
    QVariantMap m_paletteMap;
    markdown::Palette m_palette; ///< paletteFromMap(m_paletteMap), the rich text's colours
    std::function<QDate()> m_clock;

    QString m_tag;
    QString m_page;
    QString m_folder;
    QString m_priority;
    QString m_status = QStringLiteral("all");
    QString m_text;
    QString m_sort = QStringLiteral("due");
    QStringList m_collapsed{QStringLiteral("done")};

    std::shared_ptr<QueryCache> m_query;          ///< the query's matches, kept across index changes
    IndexFollower m_follower;                     ///< which notes changed since m_items was built
    QHash<QString, QCollatorSortKey> m_titleKeys; ///< nameSortKey() per page title
    QHash<QString, int> m_titleRank;              ///< the titles of m_items in compareNames() order
    enum SortMode { SortByDue, SortByPriority, SortByCreated, SortByPage };
    SortMode m_sortMode = SortByDue; ///< m_sort as itemLess() reads it
    QList<Item> m_items;            ///< all matching tasks, sorted by section then sort key
    bool m_nestSubtasks = true;
    QList<Row> m_layout;                ///< every task row in display order (layoutTasks())
    QHash<QString, QString> m_folded;   ///< folded tasks: key ("path:line") -> plain text
    QHash<QString, int> m_sectionCounts; ///< tasks shown per section
    QList<Row> m_rows;
    QStringList m_rowKeys;          ///< key of every row ("header:<section>", "path:line")
    QHash<QString, int> m_rowOfKey;
    int m_total = 0;
    int m_open = 0;
    int m_overdue = 0;
    int m_todayCount = 0;
    int m_vaultTasks = 0;

    QHash<VaultPath, int> m_itemsOfNote; ///< listed tasks per note (m_items)
    quint64 m_buildSerial = 0;           ///< rebuilds that made items (Item::built)
    /// The index (serial, version) the rich text of the items was made for: a change of names
    /// since then renders every task again (links to pages that appeared or went).
    quint64 m_renderSerial = 0;
    int m_renderVersion = -1;
    int m_rebuilds = 0;

    QTimer m_refreshTimer;
    bool m_completing = false;     ///< between classBegin() and componentComplete()
    bool m_rebuildPending = false; ///< a rebuild was requested meanwhile
    bool m_active = true;
    bool m_stale = false;
};

} // namespace brulion::planning
