// TaskListModel: sections for a fixed "today" (Monday and Sunday week starts, Sunday as today),
// rolled-over scheduled tasks, reminder-only tasks, filters (tag incl. sub-tags and page tags,
// page, folder, priority, status, diacritic-insensitive text), the equivalent query text (and
// that the query engine agrees), sorting, collapsed sections, applyQuery(), escaping of the
// rendered text, choices for the filter menus, and incremental row updates — the list kept across
// random edits equals a list built afresh, and a view that reads only the rows the model signals
// shows the same; edits of notes without tasks compute nothing; an inactive (hidden) list only
// goes stale.
#include "index/query.h"
#include "index/querycache.h"
#include "planningtest.h"
#include "planningutil.h"
#include "tasklistmodel.h"

#include <QAbstractItemModelTester>
#include <QElapsedTimer>
#include <QRandomGenerator>
#include <QSignalSpy>
#include <QTest>

#include <algorithm>

using namespace Qt::StringLiterals;
using brulion::Task;
using brulion::TaskStatus;
using brulion::planning::TaskListModel;
using brulion::planning::test::Files;
using brulion::planning::test::makeIndex;
using brulion::planning::test::ModelMirror;

namespace {

const Files &vault()
{
    static const Files files = {
            {u"journals/2026-10-15.md"_s,
             u"- [ ] Zaległe zadanie 📅 2026-10-14\n"
             u"- [ ] Na dziś 📅 2026-10-15 #praca\n"
             u"- [ ] Zaplanowane przedwczoraj ⏳ 2026-10-13\n"
             u"- [ ] Zadzwonić do Ani ⏰ 2026-10-16 09:00 #praca/telefony\n"
             u"- [ ] Bez daty #dom\n"_s},
            {u"Projekty/Dom/Remont.md"_s,
             u"---\ntags: remont\n---\n"
             u"- [ ] Zamówić farbę ⏫ 📅 2026-10-16\n"
             u"- [/] Zerwać panele 📅 2026-10-18\n"
             u"- [ ] Odebrać listwy 📅 2026-10-19 ➕ 2026-10-01\n"
             u"- [ ] Zapłacić ratę 🔁 every month on the 10th 📅 2026-11-10 ➕ 2026-10-02\n"
             u"- [ ] Kupić żółwia 🔽 🛫 2026-10-20\n"
             u"- [x] Wnieść meble ✅ 2026-10-13\n"
             u"- [-] Wynająć kontener ❌ 2026-10-14\n"
             u"- [x] Stary wpis ✅ 2026-09-01\n"_s},
            {u"Książki.md"_s, u"- [ ] Przeczytać „Lalkę” 🔺 #[[do przeczytania]]\n- [>] Odłożone na potem\n"_s},
    };
    return files;
}

QStringList column(const TaskListModel &m, TaskListModel::Role role, bool tasksOnly = true)
{
    QStringList out;
    for (int r = 0; r < m.rowCount(); ++r) {
        const QModelIndex i = m.index(r, 0);
        if (tasksOnly && m.data(i, TaskListModel::RowTypeRole).toString() != u"task")
            continue;
        out << m.data(i, role).toString();
    }
    return out;
}

QStringList sectionKeys(const TaskListModel &m)
{
    QStringList out;
    for (const QVariant &s : m.sections())
        out << s.toMap().value(u"key"_s).toString();
    return out;
}

int sectionCount(const TaskListModel &m, const QString &key)
{
    for (const QVariant &s : m.sections()) {
        if (s.toMap().value(u"key"_s).toString() == key)
            return s.toMap().value(u"count"_s).toInt();
    }
    return 0;
}

QStringList textsIn(const TaskListModel &m, const QString &section)
{
    QStringList out;
    for (int r = 0; r < m.rowCount(); ++r) {
        const QModelIndex i = m.index(r, 0);
        if (m.data(i, TaskListModel::RowTypeRole).toString() == u"task"
            && m.data(i, TaskListModel::SectionRole).toString() == section)
            out << m.data(i, TaskListModel::TextRole).toString();
    }
    return out;
}

/// Every row of the model with what it shows (keys, sections, dates, titles, counts).
QStringList rowsOf(const TaskListModel &m)
{
    QStringList out{u"total %1 open %2 overdue %3 today %4 vault %5"_s.arg(m.totalCount())
                            .arg(m.openCount())
                            .arg(m.overdueCount())
                            .arg(m.todayCount())
                            .arg(m.vaultTaskCount())};
    for (int r = 0; r < m.rowCount(); ++r) {
        const QModelIndex i = m.index(r, 0);
        QStringList fields;
        for (const TaskListModel::Role role :
             {TaskListModel::RowTypeRole, TaskListModel::KeyRole, TaskListModel::SectionRole,
              TaskListModel::SectionCountRole, TaskListModel::TextRole, TaskListModel::StatusRole,
              TaskListModel::PageTitleRole, TaskListModel::DueRole, TaskListModel::ScheduledRole,
              TaskListModel::ReminderSpecRole, TaskListModel::PriorityRole, TaskListModel::HtmlRole})
            fields << m.data(i, role).toString();
        out << fields.join(u'|');
    }
    return out;
}

/// One row as a view shows it (every role a delegate reads).
QString rowText(const TaskListModel &m, int r)
{
    const QModelIndex i = m.index(r, 0);
    QStringList fields;
    for (const TaskListModel::Role role :
         {TaskListModel::RowTypeRole, TaskListModel::KeyRole, TaskListModel::SectionRole,
          TaskListModel::SectionCountRole, TaskListModel::CollapsedRole, TaskListModel::TextRole,
          TaskListModel::StatusRole, TaskListModel::PageTitleRole, TaskListModel::DueRole, TaskListModel::ScheduledRole,
          TaskListModel::ReminderSpecRole, TaskListModel::PriorityRole, TaskListModel::DepthRole,
          TaskListModel::SubtaskCountRole, TaskListModel::FoldedRole, TaskListModel::BlockedRole,
          TaskListModel::ProgressRole, TaskListModel::HtmlRole})
        fields << m.data(i, role).toString();
    return fields.join(u'|');
}

/// Apply one change to the index now (changed() at once: the models' delay 0 rebuilds them).
template<typename Fn>
void edit(brulion::VaultIndex &index, Fn &&fn)
{
    brulion::VaultIndex::Batch batch(index);
    fn();
}

const QStringList RandomTaskLines = {
        u"- [ ] Zaległe 📅 2026-10-12 #praca"_s,
        u"- [ ] Na dziś ⏫ 📅 2026-10-15"_s,
        u"- [/] W toku 🔼 ⏳ 2026-10-13"_s,
        u"- [ ] Jutro ⏰ 2026-10-16 09:00 #praca/telefony"_s,
        u"- [ ] Bez daty #dom"_s,
        u"- [ ] W tym tygodniu 🔽 📅 2026-10-17 ➕ 2026-10-01"_s,
        u"- [ ] Później 🛫 2026-11-20 ➕ 2026-10-05"_s,
        u"- [x] Zrobione ✅ 2026-10-13"_s,
        u"- [-] Anulowane ❌ 2026-10-14"_s,
        u"- [ ] Link do [[Ż]] i ((b1)) 📅 2026-10-15"_s,
        u"- blok o żółwiu ^b1"_s,
        u"- [>] Odłożone"_s,
        u"  - [ ] Podzadanie 📅 2026-10-16"_s,
};

} // namespace

class TestTaskListModel : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void sectionOf_data()
    {
        QTest::addColumn<QString>("line");
        QTest::addColumn<QString>("today");
        QTest::addColumn<int>("weekStart");
        QTest::addColumn<QString>("section");
        // Thursday 15 October 2026, Monday start: the week ends on Sunday the 18th.
        QTest::newRow("overdue") << u"- [ ] x 📅 2026-10-14"_s << u"2026-10-15"_s << 1 << u"overdue"_s;
        QTest::newRow("today") << u"- [ ] x 📅 2026-10-15"_s << u"2026-10-15"_s << 1 << u"today"_s;
        QTest::newRow("scheduled past rolls over") << u"- [ ] x ⏳ 2026-10-01"_s << u"2026-10-15"_s << 1 << u"today"_s;
        QTest::newRow("scheduled before due") << u"- [ ] x ⏳ 2026-10-15 📅 2026-10-30"_s << u"2026-10-15"_s << 1 << u"today"_s;
        QTest::newRow("tomorrow") << u"- [ ] x 📅 2026-10-16"_s << u"2026-10-15"_s << 1 << u"tomorrow"_s;
        QTest::newRow("this week") << u"- [ ] x 📅 2026-10-18"_s << u"2026-10-15"_s << 1 << u"thisWeek"_s;
        QTest::newRow("later") << u"- [ ] x 📅 2026-10-19"_s << u"2026-10-15"_s << 1 << u"later"_s;
        QTest::newRow("no date") << u"- [ ] x"_s << u"2026-10-15"_s << 1 << u"noDate"_s;
        QTest::newRow("start in future") << u"- [ ] x 🛫 2026-10-17"_s << u"2026-10-15"_s << 1 << u"thisWeek"_s;
        QTest::newRow("start in past") << u"- [ ] x 🛫 2026-10-01"_s << u"2026-10-15"_s << 1 << u"noDate"_s;
        QTest::newRow("done") << u"- [x] x 📅 2026-10-01"_s << u"2026-10-15"_s << 1 << u"done"_s;
        QTest::newRow("cancelled") << u"- [-] x"_s << u"2026-10-15"_s << 1 << u"done"_s;
        QTest::newRow("deferred overdue") << u"- [>] x 📅 2026-10-01"_s << u"2026-10-15"_s << 1 << u"overdue"_s;
        // Sunday start: the week of the 15th ends on Saturday the 17th.
        QTest::newRow("sunday start: sunday is later") << u"- [ ] x 📅 2026-10-18"_s << u"2026-10-15"_s << 7 << u"later"_s;
        QTest::newRow("sunday start: saturday") << u"- [ ] x 📅 2026-10-17"_s << u"2026-10-15"_s << 7 << u"thisWeek"_s;
        // Today is Sunday (Monday start): tomorrow is next week, "this week" is empty.
        QTest::newRow("sunday today: tomorrow") << u"- [ ] x 📅 2026-10-19"_s << u"2026-10-18"_s << 1 << u"tomorrow"_s;
        QTest::newRow("sunday today: later") << u"- [ ] x 📅 2026-10-20"_s << u"2026-10-18"_s << 1 << u"later"_s;
        // Year boundary.
        QTest::newRow("new year") << u"- [ ] x 📅 2027-01-01"_s << u"2026-12-31"_s << 1 << u"tomorrow"_s;
    }

    void sectionOf()
    {
        QFETCH(QString, line);
        QFETCH(QString, today);
        QFETCH(int, weekStart);
        QFETCH(QString, section);
        auto index = makeIndex({{u"a.md"_s, line + u'\n'}});
        const auto tasks = index->tasks();
        QCOMPARE(tasks.size(), 1);
        QCOMPARE(TaskListModel::sectionOf(tasks.first().task, QDate::fromString(today, Qt::ISODate),
                                          Qt::DayOfWeek(weekStart)),
                 section);
    }

    void sectionsOfAVault()
    {
        auto index = makeIndex(vault());
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());

        QCOMPARE(sectionKeys(m), (QStringList{u"overdue"_s, u"today"_s, u"tomorrow"_s, u"thisWeek"_s, u"later"_s,
                                              u"noDate"_s, u"done"_s}));
        QCOMPARE(m.totalCount(), 15);
        QCOMPARE(m.vaultTaskCount(), 15);
        QCOMPARE(m.openCount(), 12);
        QCOMPARE(m.overdueCount(), 1);
        QCOMPARE(m.todayCount(), 2);
        QCOMPARE(textsIn(m, u"overdue"_s), QStringList{u"Zaległe zadanie"_s});
        // Today: due today, then the rolled-over scheduled task (earlier date first).
        QCOMPARE(textsIn(m, u"today"_s), (QStringList{u"Zaplanowane przedwczoraj"_s, u"Na dziś #praca"_s}));
        // Tomorrow: the reminder-only task (09:00) and the due one; the all-day date sorts first.
        QCOMPARE(textsIn(m, u"tomorrow"_s), (QStringList{u"Zamówić farbę"_s, u"Zadzwonić do Ani #praca/telefony"_s}));
        QCOMPARE(textsIn(m, u"thisWeek"_s), QStringList{u"Zerwać panele"_s});
        QCOMPARE(textsIn(m, u"later"_s), (QStringList{u"Odebrać listwy"_s, u"Kupić żółwia"_s, u"Zapłacić ratę"_s}));
        QCOMPARE(textsIn(m, u"noDate"_s),
                 (QStringList{u"Przeczytać „Lalkę” #do przeczytania"_s, u"Bez daty #dom"_s, u"Odłożone na potem"_s}));
        // Done is collapsed: its header is there, its tasks are not.
        QCOMPARE(sectionCount(m, u"done"_s), 3);
        QVERIFY(textsIn(m, u"done"_s).isEmpty());
        const int lastRow = m.rowCount() - 1;
        QCOMPARE(m.data(m.index(lastRow, 0), TaskListModel::RowTypeRole).toString(), u"header"_s);
        QCOMPARE(m.data(m.index(lastRow, 0), TaskListModel::SectionRole).toString(), u"done"_s);
        QVERIFY(m.data(m.index(lastRow, 0), TaskListModel::CollapsedRole).toBool());
        QCOMPARE(m.data(m.index(lastRow, 0), TaskListModel::SectionCountRole).toInt(), 3);

        // Expanded: most recently finished first.
        m.toggleSection(u"done"_s);
        QCOMPARE(textsIn(m, u"done"_s), (QStringList{u"Wynająć kontener"_s, u"Wnieść meble"_s, u"Stary wpis"_s}));
        QVERIFY(!m.collapsedSections().contains(u"done"_s));
        m.toggleSection(u"done"_s);
        QVERIFY(textsIn(m, u"done"_s).isEmpty());

        // The days a header's section covers (the new look's meta): Today's, Tomorrow's, This
        // week's from the day after tomorrow to Sunday; none for the others, nor for a task row.
        const auto range = [&m](const QString &section) {
            for (int r = 0; r < m.rowCount(); ++r)
                if (m.data(m.index(r, 0), TaskListModel::RowTypeRole).toString() == u"header"
                    && m.data(m.index(r, 0), TaskListModel::SectionRole).toString() == section)
                    return m.data(m.index(r, 0), TaskListModel::SectionRangeRole).toString();
            return u"(no header)"_s;
        };
        m.setLocale(u"pl"_s);
        QCOMPARE(range(u"today"_s), u"czw 15 paź"_s);
        QCOMPARE(range(u"tomorrow"_s), u"pt 16 paź"_s);
        QCOMPARE(range(u"thisWeek"_s), u"sob 17 paź – nd 18 paź"_s);
        for (const QString &none : {u"overdue"_s, u"later"_s, u"noDate"_s, u"done"_s})
            QCOMPARE(range(none), QString());
        QCOMPARE(m.data(m.index(1, 0), TaskListModel::SectionRangeRole).toString(), QString());
        QCOMPARE(m.roleNames().value(TaskListModel::SectionRangeRole), QByteArray("sectionRange"));
        // On Friday this week has one day left: Sunday.
        m.setToday(u"2026-10-16"_s);
        QCOMPARE(range(u"thisWeek"_s), u"nd 18 paź"_s);
        m.setLocale(u"en"_s);
        QCOMPARE(range(u"today"_s), u"Fri, Oct 16"_s);
    }

    void taskRoles()
    {
        auto index = makeIndex(vault());
        TaskListModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        const int row = m.rowOfKey(u"Projekty/Dom/Remont.md:3"_s);
        QVERIFY(row >= 0);
        const QVariantMap t = m.get(row);
        QCOMPARE(t.value(u"text"_s).toString(), u"Zamówić farbę"_s);
        QCOMPARE(t.value(u"status"_s).toString(), u"todo"_s);
        QCOMPARE(t.value(u"pageTitle"_s).toString(), u"Remont"_s);
        QCOMPARE(t.value(u"folder"_s).toString(), u"Projekty/Dom"_s);
        QCOMPARE(t.value(u"due"_s).toString(), u"2026-10-16"_s);
        QCOMPARE(t.value(u"dueLabel"_s).toString(), u"jutro"_s);
        QCOMPARE(t.value(u"priority"_s).toInt(), 4);
        QCOMPARE(t.value(u"priorityName"_s).toString(), u"high"_s);
        QCOMPARE(t.value(u"isJournal"_s).toBool(), false);

        const QVariantMap rec = m.get(m.rowOfKey(u"Projekty/Dom/Remont.md:6"_s));
        QCOMPARE(rec.value(u"recurrence"_s).toString(), u"every month on the 10th"_s);
        QCOMPARE(rec.value(u"recurrenceLabel"_s).toString(), u"co miesiąc 10."_s);
        QCOMPARE(rec.value(u"created"_s).toString(), u"2026-10-02"_s);

        const QVariantMap call = m.get(m.rowOfKey(u"journals/2026-10-15.md:3"_s));
        QCOMPARE(call.value(u"reminderLabel"_s).toString(), u"jutro 09:00"_s);
        QCOMPARE(call.value(u"reminderSpec"_s).toString(), u"2026-10-16 09:00"_s); // what its menu names
        QCOMPARE(call.value(u"isJournal"_s).toBool(), true);
        QVERIFY(call.value(u"tags"_s).toStringList().contains(u"praca/telefony"_s));

        const QVariantMap overdue = m.get(m.rowOfKey(u"journals/2026-10-15.md:0"_s));
        QVERIFY(overdue.value(u"overdue"_s).toBool());
        QCOMPARE(overdue.value(u"dueLabel"_s).toString(), u"wczoraj"_s);

        // English labels.
        m.setLocale(u"en"_s);
        QCOMPARE(m.get(row).value(u"dueLabel"_s).toString(), u"tomorrow"_s);
        QCOMPARE(m.get(m.rowOfKey(u"Projekty/Dom/Remont.md:6"_s)).value(u"recurrenceLabel"_s).toString(),
                 u"every month on the 10th"_s);
    }

    // A task's text shows what it links to: a linked page's icon and the text of a
    // [[Page#^id]] block follow that page, although the page itself has no tasks.
    void taskTextFollowsLinkedPages()
    {
        auto index = makeIndex({{u"a.md"_s, u"- [ ] zadzwonić w sprawie [[Projekt]] — [[Projekt#^abc]]\n"_s},
                                {u"Projekt.md"_s, u"- cel główny ^abc\n"_s}});
        TaskListModel m;
        m.setRefreshDelay(0);
        m.setVaultIndex(index.get());
        const auto html = [&m] { return m.get(m.rowOfKey(u"a.md:0"_s)).value(u"html"_s).toString(); };
        QVERIFY2(html().contains(u"cel główny"_s), qPrintable(html()));
        const QString before = html();
        edit(*index, [&] { index->update(u"Projekt.md"_s, u"---\nicon: 🚀\n---\n- cel poprawiony ^abc\n"_s); });
        QTRY_VERIFY2(html().contains(u"cel poprawiony"_s), qPrintable(html()));
        QVERIFY(html() != before);
    }

    void htmlIsEscaped()
    {
        auto index = makeIndex({{u"a.md"_s, u"- [ ] <b>bold?</b> & [[Strona|link]] #tag\n"_s}});
        TaskListModel m;
        m.setVaultIndex(index.get());
        const QString html = m.get(m.rowOfKey(u"a.md:0"_s)).value(u"html"_s).toString();
        QVERIFY2(html.contains(u"&lt;b&gt;"_s), qPrintable(html));
        QVERIFY(!html.contains(u"<b>bold"_s));
        QVERIFY(html.contains(u"&amp;"_s));
        QVERIFY(html.contains(u"href=\"page:"_s));
        QVERIFY(html.contains(u"href=\"tag:"_s));
        // A palette change re-renders.
        m.setPalette({{u"link"_s, u"#ff0000"_s}, {u"unresolved"_s, u"#ff0000"_s}});
        QVERIFY(m.get(m.rowOfKey(u"a.md:0"_s)).value(u"html"_s).toString().contains(u"#ff0000"_s));
    }

    void filters_data()
    {
        QTest::addColumn<QString>("filter");
        QTest::addColumn<QString>("value");
        QTest::addColumn<int>("count");
        QTest::addColumn<QString>("query");
        QTest::newRow("tag") << u"tag"_s << u"praca"_s << 2 << u"type:tasks tag:praca sort:due"_s;
        QTest::newRow("tag with #, upper case") << u"tag"_s << u"#Praca"_s << 2 << u"type:tasks tag:praca sort:due"_s;
        QTest::newRow("sub-tag") << u"tag"_s << u"praca/telefony"_s << 1 << u"type:tasks tag:praca/telefony sort:due"_s;
        QTest::newRow("page tag") << u"tag"_s << u"remont"_s << 8 << u"type:tasks tag:remont sort:due"_s;
        QTest::newRow("tag with space") << u"tag"_s << u"do przeczytania"_s << 1
                                        << u"type:tasks tag:\"do przeczytania\" sort:due"_s;
        QTest::newRow("folder") << u"folder"_s << u"Projekty/"_s << 8 << u"type:tasks path:Projekty/ sort:due"_s;
        QTest::newRow("page") << u"page"_s << u"Książki.md"_s << 2 << u"type:tasks page:Książki sort:due"_s;
        QTest::newRow("priority") << u"priority"_s << u"highest"_s << 1 << u"type:tasks priority:highest sort:due"_s;
        QTest::newRow("no priority") << u"priority"_s << u"none"_s << 12 << u"type:tasks priority:none sort:due"_s;
        QTest::newRow("open") << u"status"_s << u"open"_s << 11 << u"type:tasks status:open sort:due"_s;
        QTest::newRow("done") << u"status"_s << u"done"_s << 2 << u"type:tasks status:done sort:due"_s;
        QTest::newRow("deferred") << u"status"_s << u"deferred"_s << 1 << u"type:tasks status:deferred sort:due"_s;
        QTest::newRow("text without diacritics") << u"text"_s << u"zolwia"_s << 1 << u"type:tasks zolwia sort:due"_s;
        QTest::newRow("two words") << u"text"_s << u"zamówić FARBĘ"_s << 1 << u"type:tasks zamówić FARBĘ sort:due"_s;
        QTest::newRow("syntax-looking word") << u"text"_s << u"tag:x"_s << 0 << u"type:tasks \"tag:x\" sort:due"_s;
    }

    void filters()
    {
        QFETCH(QString, filter);
        QFETCH(QString, value);
        QFETCH(int, count);
        QFETCH(QString, query);
        auto index = makeIndex(vault());
        TaskListModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QSignalSpy filtersChanged(&m, &TaskListModel::filtersChanged);
        if (filter == u"tag")
            m.setTagFilter(value);
        else if (filter == u"folder")
            m.setFolderFilter(value);
        else if (filter == u"page")
            m.setPageFilter(value);
        else if (filter == u"priority")
            m.setPriorityFilter(value);
        else if (filter == u"status")
            m.setStatusFilter(value);
        else
            m.setTextFilter(value);
        QCOMPARE(filtersChanged.count(), 1);
        QVERIFY(m.filtered());
        QCOMPARE(m.totalCount(), count);
        QCOMPARE(m.vaultTaskCount(), 15);
        QCOMPARE(m.queryText(), query);
        // The query engine agrees with the list ("Show as query" shows the truth).
        const auto parsed = brulion::parseQuery(m.queryText());
        QVERIFY(std::holds_alternative<brulion::Query>(parsed));
        const auto result = brulion::runQuery(std::get<brulion::Query>(parsed), *index, QDate(2026, 10, 15));
        QCOMPARE(result.total, count);

        m.clearFilters();
        QVERIFY(!m.filtered());
        QCOMPARE(m.totalCount(), 15);
        QCOMPARE(m.queryText(), u"type:tasks sort:due"_s);
    }

    void sorting()
    {
        auto index = makeIndex({
                {u"b.md"_s, u"- [ ] Niski 🔽 📅 2026-10-20 ➕ 2026-10-03\n- [ ] Wysoki ⏫ 📅 2026-10-21 ➕ 2026-10-01\n"_s},
                {u"a.md"_s, u"- [ ] Średni 🔼 📅 2026-10-22 ➕ 2026-10-02\n- [ ] Brak 📅 2026-10-20\n"_s},
        });
        TaskListModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        // Default (due): by date, then priority, then page.
        QCOMPARE(column(m, TaskListModel::TextRole), (QStringList{u"Brak"_s, u"Niski"_s, u"Wysoki"_s, u"Średni"_s}));
        m.setSortKey(u"priority"_s);
        QCOMPARE(column(m, TaskListModel::TextRole), (QStringList{u"Wysoki"_s, u"Średni"_s, u"Brak"_s, u"Niski"_s}));
        QCOMPARE(m.queryText(), u"type:tasks sort:priority"_s);
        m.setSortKey(u"page"_s);
        QCOMPARE(column(m, TaskListModel::TextRole), (QStringList{u"Średni"_s, u"Brak"_s, u"Niski"_s, u"Wysoki"_s}));
        m.setSortKey(u"created"_s);
        QCOMPARE(column(m, TaskListModel::TextRole), (QStringList{u"Niski"_s, u"Średni"_s, u"Wysoki"_s, u"Brak"_s}));
        QCOMPARE(m.queryText(), u"type:tasks sort:-created"_s);
        m.setSortKey(u"bogus"_s);
        QCOMPARE(m.sortKey(), u"due"_s);
    }

    void pageTitlesSortLikeCompareNames()
    {
        // Tasks that tie on date and priority are ordered by page title (Polish collation:
        // case- and diacritic-aware, numbers by value), then path and line — in the due and the
        // page sort alike.
        const QStringList titles{u"Żaba"_s,      u"zebra"_s,  u"Ćma"_s,    u"cma"_s,    u"Strona 2"_s, u"Strona 10"_s,
                                 u"strona 2b"_s, u"Ąb"_s,     u"ab"_s,     u"Ab"_s,     u"Łódź"_s,     u"lody"_s,
                                 u"Ośrodek"_s,   u"osa"_s,    u"Ń"_s,      u"ń2"_s,     u"20 lat"_s,   u"3 dni"_s,
                                 u"Źródło"_s,    u"zrodlo"_s, u"Ślimak"_s, u"slimak"_s, u"ęa"_s,       u"Ea"_s};
        brulion::planning::test::Files files;
        for (int k = 0; k < titles.size(); ++k) {
            files.append(
                    {u"Folder %1/%2.md"_s.arg(k % 3).arg(titles.at(k)),
                     u"- [ ] Pierwsze 📅 2026-10-20\n- [ ] Drugie 📅 2026-10-20\n- [x] Zrobione ✅ 2026-10-10\n"_s});
        }
        auto index = makeIndex(files);
        for (const QString &sort : {u"due"_s, u"page"_s, u"priority"_s}) {
            TaskListModel m;
            m.setToday(u"2026-10-15"_s);
            m.setSortKey(sort);
            m.setCollapsedSections({});
            m.setVaultIndex(index.get());
            QCOMPARE(m.totalCount(), 3 * int(titles.size()));
            const auto text = [&](int row, TaskListModel::Role role) {
                return m.data(m.index(row, 0), role).toString();
            };
            const auto ordered = [&](int a, int b) { // title, then path, then line
                if (const int c = brulion::planning::compareNames(text(a, TaskListModel::PageTitleRole),
                                                                  text(b, TaskListModel::PageTitleRole));
                    c != 0)
                    return c < 0;
                if (text(a, TaskListModel::PathRole) != text(b, TaskListModel::PathRole))
                    return text(a, TaskListModel::PathRole) < text(b, TaskListModel::PathRole);
                return text(a, TaskListModel::LineRole).toInt() < text(b, TaskListModel::LineRole).toInt();
            };
            for (int r = 1; r < m.rowCount(); ++r) {
                if (text(r - 1, TaskListModel::RowTypeRole) != u"task"_s
                    || text(r, TaskListModel::RowTypeRole) != u"task"_s
                    || text(r - 1, TaskListModel::SectionRole) != text(r, TaskListModel::SectionRole))
                    continue;
                QVERIFY2(ordered(r - 1, r),
                         qPrintable(u"%1: %2 (%3) before %4 (%5)"_s.arg(
                                 sort, text(r - 1, TaskListModel::PageTitleRole), text(r - 1, TaskListModel::PathRole),
                                 text(r, TaskListModel::PageTitleRole), text(r, TaskListModel::PathRole))));
            }
        }
    }

    void nameSortKeysOrderLikeCompareNames()
    {
        const QStringList names{u"Żaba"_s,      u"zebra"_s, u"Ćma"_s,  u"cma"_s,  u"Strona 2"_s, u"Strona 10"_s,
                                u"strona 02"_s, u"Ąb"_s,    u"ab"_s,   u"Ab"_s,   u"AB"_s,       u"Łódź"_s,
                                u"lodz"_s,      u"Ń"_s,     u"n"_s,    QString(), u" "_s,        u"20 lat"_s,
                                u"3 dni"_s,     u"a1b"_s,   u"a01b"_s, u"é"_s,    u"e\u0301"_s,  u"Ölüdeniz"_s,
                                u"ß"_s,         u"ss"_s,    u"日本"_s, u"🙂"_s};
        const auto sign = [](int v) { return v < 0 ? -1 : v > 0 ? 1 : 0; };
        for (const QString &a : names) {
            for (const QString &b : names) {
                int byKey = brulion::planning::nameSortKey(a).compare(brulion::planning::nameSortKey(b));
                if (byKey == 0)
                    byKey = QString::compare(a, b);
                QVERIFY2(sign(byKey) == sign(brulion::planning::compareNames(a, b)), qPrintable(a + u" / "_s + b));
            }
        }
    }

    void taskKeys()
    {
        // "path:line" as u"%1:%2"_s.arg(path).arg(line) builds it — also for paths with '%'.
        auto index = makeIndex({{u"Zwykła strona.md"_s, u"- [ ] A\n"_s},
                                {u"100% gotowe.md"_s, u"Wstęp\n\n- [ ] B\n"_s},
                                {u"a%1b%2.md"_s, u"- [ ] C\n- [ ] D\n"_s}});
        TaskListModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QCOMPARE(m.totalCount(), 4);
        for (int r = 0; r < m.rowCount(); ++r) {
            const QModelIndex i = m.index(r, 0);
            if (m.data(i, TaskListModel::RowTypeRole) != u"task"_s)
                continue;
            const QString key = m.data(i, TaskListModel::KeyRole).toString();
            QCOMPARE(key, u"%1:%2"_s.arg(m.data(i, TaskListModel::PathRole).toString())
                                  .arg(m.data(i, TaskListModel::LineRole).toInt()));
            QCOMPARE(m.rowOfKey(key), r);
        }
        QCOMPARE(m.rowOfKey(u"Zwykła strona.md:0"_s) >= 0, true);
    }

    void createdFromQmlRebuildsOnce()
    {
        // QML sets vaultIndex, today, weekStart, locale and palette one after another while it
        // creates the model: one rebuild when the component is complete, the same rows as a
        // model given the same properties directly.
        auto index = makeIndex(vault());
        TaskListModel direct;
        direct.setToday(u"2026-10-15"_s);
        direct.setWeekStart(7);
        direct.setVaultIndex(index.get());

        TaskListModel m;
        QSignalSpy counts(&m, &TaskListModel::countsChanged);
        m.classBegin();
        m.setVaultIndex(index.get());
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(7);
        m.setLocale(u"pl"_s);
        m.setPalette({{u"link"_s, u"#123456"_s}});
        QCOMPARE(counts.count(), 0);
        QCOMPARE(m.rowCount(), 0);
        m.componentComplete();
        QCOMPARE(counts.count(), 1);
        QCOMPARE(column(m, TaskListModel::KeyRole, false), column(direct, TaskListModel::KeyRole, false));
        QCOMPARE(sectionKeys(m), sectionKeys(direct));
        // Afterwards every change rebuilds at once.
        m.setTagFilter(u"praca"_s);
        QCOMPARE(counts.count(), 2);
        direct.setTagFilter(u"praca"_s);
        QCOMPARE(column(m, TaskListModel::KeyRole, false), column(direct, TaskListModel::KeyRole, false));

        // Nothing set while it was created: nothing to build.
        TaskListModel empty;
        QSignalSpy emptyCounts(&empty, &TaskListModel::countsChanged);
        empty.classBegin();
        empty.componentComplete();
        QCOMPARE(emptyCounts.count(), 0);
        QCOMPARE(empty.rowCount(), 0);
    }

    void applyQuery()
    {
        auto index = makeIndex(vault());
        TaskListModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QVERIFY(m.applyQuery(u"type:tasks tag:praca status:open sort:priority"_s));
        QCOMPARE(m.tagFilter(), u"praca"_s);
        QCOMPARE(m.statusFilter(), u"open"_s);
        QCOMPARE(m.sortKey(), u"priority"_s);
        QCOMPARE(m.totalCount(), 2);
        // Polish spellings and a page by its title.
        QVERIFY(m.applyQuery(u"strona:Książki status:odłożone"_s));
        QCOMPARE(m.pageFilter(), u"Książki.md"_s);
        QCOMPARE(m.tagFilter(), QString());
        QCOMPARE(m.totalCount(), 1);
        QVERIFY(m.applyQuery(u"path:Projekty/Dom/ priority:high farbę"_s));
        QCOMPARE(m.folderFilter(), u"Projekty/Dom"_s);
        QCOMPARE(m.priorityFilter(), u"high"_s);
        QCOMPARE(m.textFilter(), u"farbę"_s);
        QCOMPARE(m.totalCount(), 1);
        // Broken queries change nothing.
        QVERIFY(!m.applyQuery(u"due:<=jutrzejszy"_s));
        QCOMPARE(m.totalCount(), 1);
        // The same filters again (a view applies its route twice): nothing to rebuild.
        QSignalSpy counts(&m, &TaskListModel::countsChanged);
        QSignalSpy filters(&m, &TaskListModel::filtersChanged);
        QVERIFY(m.applyQuery(u"path:Projekty/Dom/ priority:high farbę"_s));
        QCOMPARE(counts.count(), 0);
        QCOMPARE(filters.count(), 0);
        QCOMPARE(m.totalCount(), 1);
        QVERIFY(m.applyQuery(u"path:Projekty/Dom/ priority:high farbę sort:page"_s)); // the sort differs
        QCOMPARE(counts.count(), 1);
        QCOMPARE(m.sortKey(), u"page"_s);
    }

    void choices()
    {
        auto index = makeIndex(vault());
        TaskListModel m;
        m.setVaultIndex(index.get());
        const QVariantList tags = m.tagChoices();
        QVERIFY(!tags.isEmpty());
        QStringList tagValues;
        for (const QVariant &t : tags)
            tagValues << t.toMap().value(u"value"_s).toString();
        QVERIFY(tagValues.contains(u"praca"_s));
        QVERIFY(tagValues.contains(u"do przeczytania"_s));
        QCOMPARE(tags.first().toMap().value(u"label"_s).toString().front(), QChar(u'#'));

        const QVariantList folders = m.folderChoices();
        QCOMPARE(folders.size(), 3); // journals, Projekty, Projekty/Dom
        QCOMPARE(folders.at(0).toMap().value(u"value"_s).toString(), u"journals"_s);
        QCOMPARE(folders.at(1).toMap().value(u"value"_s).toString(), u"Projekty"_s);
        QCOMPARE(folders.at(1).toMap().value(u"count"_s).toInt(), 8);

        const QVariantList pages = m.pageChoices();
        QCOMPARE(pages.first().toMap().value(u"label"_s).toString(), u"Remont"_s);
        QCOMPARE(pages.first().toMap().value(u"count"_s).toInt(), 8);

        // TasksFilterBar's palette rows: the same choices, all of them.
        const QVariantList tagRows = m.paletteChoices(u"tag"_s);
        QCOMPARE(tagRows.size(), m.tagChoices(0).size());
        QCOMPARE(tagRows.first().toMap().value(u"title"_s), tags.first().toMap().value(u"label"_s));
        QCOMPARE(tagRows.first().toMap().value(u"value"_s), tags.first().toMap().value(u"value"_s));
        QCOMPARE(tagRows.first().toMap().value(u"icon"_s).toString(), u"hash"_s);
        QCOMPARE(tagRows.first().toMap().value(u"subtitle"_s).toString(),
                 QCoreApplication::translate("TasksFilterBar", "%n tasks", nullptr,
                                             tags.first().toMap().value(u"count"_s).toInt()));
        const QVariantMap folderRow = m.paletteChoices(u"folder"_s).at(1).toMap();
        QCOMPARE(folderRow.value(u"value"_s).toString(), u"Projekty"_s);
        QCOMPARE(folderRow.value(u"icon"_s).toString(), u"folder"_s);
        QCOMPARE(folderRow.value(u"subtitle"_s).toString(),
                 QCoreApplication::translate("TasksFilterBar", "%n tasks", nullptr, 8));
        const QVariantMap pageRow = m.paletteChoices(u"page"_s).first().toMap();
        QCOMPARE(pageRow.value(u"title"_s).toString(), u"Remont"_s);
        QCOMPARE(pageRow.value(u"icon"_s).toString(), u"file-text"_s);
        QCOMPARE(pageRow.value(u"subtitle"_s).toString(),
                 u"Projekty/Dom · "_s + QCoreApplication::translate("TasksFilterBar", "%n tasks", nullptr, 8));
        QVERIFY(m.paletteChoices(u"nie-ma"_s).isEmpty());
    }

    void incrementalUpdates()
    {
        auto index = makeIndex(vault());
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        m.toggleSection(u"done"_s);
        QSignalSpy resets(&m, &QAbstractItemModel::modelReset);
        QSignalSpy moves(&m, &QAbstractItemModel::rowsMoved);
        // Tick off "Zamówić farbę": it moves from "tomorrow" to "done".
        QString content = index->content(u"Projekty/Dom/Remont.md"_s);
        content.replace(u"- [ ] Zamówić farbę ⏫ 📅 2026-10-16"_s, u"- [x] Zamówić farbę ⏫ 📅 2026-10-16 ✅ 2026-10-15"_s);
        index->update(u"Projekty/Dom/Remont.md"_s, content);
        QTRY_COMPARE(textsIn(m, u"done"_s).first(), u"Zamówić farbę"_s);
        QCOMPARE(resets.count(), 0);
        QVERIFY(moves.count() >= 1);
        QCOMPARE(textsIn(m, u"tomorrow"_s), QStringList{u"Zadzwonić do Ani #praca/telefony"_s});

        // A task disappears and a new section appears.
        index->update(u"Nowy.md"_s, u"- [ ] Nowe zadanie 📅 2026-10-14\n"_s);
        QTRY_COMPARE(m.overdueCount(), 2);
        QCOMPARE(resets.count(), 0);
        index->remove(u"journals/2026-10-15.md"_s);
        QTRY_COMPARE(m.overdueCount(), 1);
        QCOMPARE(textsIn(m, u"overdue"_s), QStringList{u"Nowe zadanie"_s});
        QCOMPARE(resets.count(), 0);
    }

    // Dependencies, subtasks and time (docs/SYNTAX.md §5): the roles, unblocking when the task
    // waited for in another note is done (incremental), the time summary.
    void dependenciesAndTime()
    {
        auto index = makeIndex(
                {{u"Budowa.md"_s, u"- [ ] Wylać fundament 🆔 fund\n"
                                  "- [ ] Postawić ściany ⛔ fund\n"
                                  "  - [x] Kupić cegły\n"
                                  "  - [ ] Zamówić dźwig\n"
                                  "  - [-] Anulowane\n"
                                  "- [ ] Dach ⛔ brak\n"
                                  "- [/] Pisanie #praca\n"
                                  "  :LOGBOOK:\n"
                                  "  CLOCK: [2026-10-14 Wed 09:00:00]--[2026-10-14 Wed 10:05:00] =>  01:05:00\n"
                                  "  CLOCK: [2026-10-15 Thu 08:00:00]\n"
                                  "  :END:\n"_s},
                 {u"Inna.md"_s, u"- [ ] Zamówić żwir ⛔ fund\n"_s}});
        TaskListModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        const QVariantMap walls = m.get(m.rowOfKey(u"Budowa.md:1"_s));
        QVERIFY(walls.value(u"blocked"_s).toBool());
        QCOMPARE(walls.value(u"blockedBy"_s).toString(), u"Wylać fundament"_s);
        QCOMPARE(walls.value(u"blockedById"_s).toString(), u"fund"_s);
        QCOMPARE(walls.value(u"progress"_s).toString(), u"1/2"_s);
        QCOMPARE(walls.value(u"progressComplete"_s).toBool(), false);
        const QVariantMap base = m.get(m.rowOfKey(u"Budowa.md:0"_s));
        QCOMPARE(base.value(u"blocked"_s).toBool(), false);
        QCOMPARE(base.value(u"blockingCount"_s).toInt(), 2);
        QCOMPARE(m.get(m.rowOfKey(u"Budowa.md:5"_s)).value(u"dependencyProblem"_s).toString(), u"missing"_s);
        const QVariantMap writing = m.get(m.rowOfKey(u"Budowa.md:6"_s));
        QCOMPARE(writing.value(u"timeLabel"_s).toString(), u"1 h 05 min + od 08:00"_s);
        QVERIFY(writing.value(u"clockRunning"_s).toBool());
        QVERIFY(m.get(m.rowOfKey(u"Inna.md:0"_s)).value(u"blocked"_s).toBool());

        // Done in its own note: the task in another note is not blocked any more.
        index->update(u"Budowa.md"_s, index->content(u"Budowa.md"_s).replace(u"- [ ] Wylać"_s, u"- [x] Wylać"_s));
        QTRY_VERIFY(!m.get(m.rowOfKey(u"Inna.md:0"_s)).value(u"blocked"_s).toBool());

        // Time per tag today (the running clock up to the end of a fixed today).
        const QVariantMap tags = m.timeSummary(u"tag"_s, u"today"_s);
        const QVariantList rows = tags.value(u"rows"_s).toList();
        QCOMPARE(rows.size(), 1);
        QCOMPARE(rows.first().toMap().value(u"label"_s).toString(), u"praca"_s);
        QCOMPARE(rows.first().toMap().value(u"seconds"_s).toLongLong(), qint64(16 * 3600 - 1));
        const QVariantMap week = m.timeSummary(u"day"_s, u"week"_s);
        QCOMPARE(week.value(u"rows"_s).toList().size(), 2);
        QCOMPARE(week.value(u"rows"_s).toList().first().toMap().value(u"duration"_s).toString(), u"1 h 05 min"_s);
        QCOMPARE(m.timeSummary(u"task"_s, u"all"_s).value(u"tasks"_s).toInt(), 1);
    }

    // Subtasks follow the task they belong to (indented, in the note's order, in its section) —
    // unless more urgent than that section; filters apply to them; a flat list without nesting.
    void subtasksUnderTheirTask()
    {
        auto index = makeIndex({{u"Projekt.md"_s, u"- [ ] Przeprowadzka 📅 2026-10-19\n"
                                                  "  - [x] Spakować książki ✅ 2026-10-14\n"
                                                  "  - notatka bez zadania\n"
                                                  "    - [ ] Zamówić kartony\n"
                                                  "      - [ ] Policzyć pudła 🔽\n"
                                                  "  - [ ] Wypowiedzieć umowę 📅 2026-10-14\n"
                                                  "- [x] Stary projekt ✅ 2026-10-01\n"
                                                  "  - [ ] Otwarty krok\n"
                                                  "  - [x] Zamknięty krok ✅ 2026-10-01\n"_s}});
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setCollapsedSections({});
        m.setVaultIndex(index.get());
        const auto outline = [&m] {
            QStringList out;
            for (int r = 0; r < m.rowCount(); ++r) {
                const QModelIndex i = m.index(r, 0);
                if (m.data(i, TaskListModel::RowTypeRole).toString() == u"header")
                    out << u"# %1 %2"_s.arg(m.data(i, TaskListModel::SectionRole).toString())
                                    .arg(m.data(i, TaskListModel::SectionCountRole).toInt());
                else
                    out << u"%1%2"_s.arg(QString(2 * m.data(i, TaskListModel::DepthRole).toInt(), u' '),
                                         m.data(i, TaskListModel::TextRole).toString());
            }
            return out;
        };
        QCOMPARE(outline(), (QStringList{u"# overdue 1"_s, u"Wypowiedzieć umowę"_s,
                                         u"# later 4"_s, u"Przeprowadzka"_s, u"  Spakować książki"_s,
                                         u"  Zamówić kartony"_s, u"    Policzyć pudła"_s,
                                         u"# noDate 1"_s, u"Otwarty krok"_s,
                                         u"# done 2"_s, u"Stary projekt"_s, u"  Zamknięty krok"_s}));
        // A subtask's section is the one it is shown in; the counts by own section stay.
        QCOMPARE(m.data(m.index(m.rowOfKey(u"Projekt.md:1"_s), 0), TaskListModel::SectionRole).toString(), u"later"_s);
        QCOMPARE(m.get(m.rowOfKey(u"Projekt.md:4"_s)).value(u"depth"_s).toInt(), 2);
        QCOMPARE(m.get(m.rowOfKey(u"Projekt.md:0"_s)).value(u"depth"_s).toInt(), 0);
        QCOMPARE(m.totalCount(), 8);
        QCOMPARE(m.overdueCount(), 1);
        QCOMPARE(sectionCount(m, u"later"_s), 4);

        // Done: its open subtasks are listed on their own (the done section is no place for them).
        index->update(u"Projekt.md"_s, index->content(u"Projekt.md"_s)
                                               .replace(u"- [ ] Przeprowadzka 📅 2026-10-19"_s,
                                                        u"- [x] Przeprowadzka 📅 2026-10-19 ✅ 2026-10-15"_s));
        QTRY_COMPARE(outline(), (QStringList{u"# overdue 1"_s, u"Wypowiedzieć umowę"_s,
                                             u"# noDate 3"_s, u"Zamówić kartony"_s, u"  Policzyć pudła"_s,
                                             u"Otwarty krok"_s,
                                             u"# done 4"_s, u"Przeprowadzka"_s, u"  Spakować książki"_s,
                                             u"Stary projekt"_s, u"  Zamknięty krok"_s}));

        // Filters apply to subtasks: open ones only.
        m.setStatusFilter(u"open"_s);
        QCOMPARE(outline(), (QStringList{u"# overdue 1"_s, u"Wypowiedzieć umowę"_s,
                                         u"# noDate 3"_s, u"Zamówić kartony"_s, u"  Policzyć pudła"_s,
                                         u"Otwarty krok"_s}));

        // A flat list: every task in its own section.
        m.setStatusFilter(u"all"_s);
        m.setNestSubtasks(false);
        QCOMPARE(outline(), (QStringList{u"# overdue 1"_s, u"Wypowiedzieć umowę"_s,
                                         u"# noDate 3"_s, u"Zamówić kartony"_s, u"Otwarty krok"_s,
                                         u"Policzyć pudła"_s,
                                         u"# done 4"_s, u"Przeprowadzka"_s, u"Spakować książki"_s,
                                         u"Stary projekt"_s, u"Zamknięty krok"_s}));
    }

    // Folded subtasks: hidden rows, counts kept, the fold follows its task when an edit moves it.
    void foldingSubtasks()
    {
        auto index = makeIndex({{u"Remont.md"_s, u"- [ ] Łazienka 📅 2026-10-19\n"
                                                 "  - [ ] Kafelki\n"
                                                 "    - [ ] Fuga\n"
                                                 "  - [x] Wanna ✅ 2026-10-14\n"
                                                 "- [ ] Kuchnia 📅 2026-10-19\n"_s}});
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());
        const auto texts = [&m] { return column(m, TaskListModel::TextRole); };
        QCOMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kafelki"_s, u"Fuga"_s, u"Wanna"_s, u"Kuchnia"_s}));
        QCOMPARE(m.get(m.rowOfKey(u"Remont.md:0"_s)).value(u"subtaskCount"_s).toInt(), 3);
        QCOMPARE(m.get(m.rowOfKey(u"Remont.md:1"_s)).value(u"subtaskCount"_s).toInt(), 1);
        QCOMPARE(m.get(m.rowOfKey(u"Remont.md:4"_s)).value(u"subtaskCount"_s).toInt(), 0);

        // A task without subtasks does not fold.
        m.toggleSubtasks(u"Remont.md:4"_s);
        QVERIFY(!m.get(m.rowOfKey(u"Remont.md:4"_s)).value(u"folded"_s).toBool());

        m.toggleSubtasks(u"Remont.md:1"_s);
        QCOMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kafelki"_s, u"Wanna"_s, u"Kuchnia"_s}));
        QVERIFY(m.get(m.rowOfKey(u"Remont.md:1"_s)).value(u"folded"_s).toBool());
        m.toggleSubtasks(u"Remont.md:0"_s);
        QCOMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kuchnia"_s}));
        QCOMPARE(m.rowOfKey(u"Remont.md:3"_s), -1);
        QCOMPARE(sectionCount(m, u"later"_s), 5); // folded ones still count
        QCOMPARE(m.get(m.rowOfKey(u"Remont.md:0"_s)).value(u"subtaskCount"_s).toInt(), 3);

        // A line above: the folds move with their tasks.
        index->update(u"Remont.md"_s, u"- [ ] Projekt\n"_s + index->content(u"Remont.md"_s));
        QTRY_COMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kuchnia"_s, u"Projekt"_s}));
        QVERIFY(m.get(m.rowOfKey(u"Remont.md:1"_s)).value(u"folded"_s).toBool());

        // Unfolded: the inner fold is still there.
        m.setSubtasksFolded(u"Remont.md:1"_s, false);
        QCOMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kafelki"_s, u"Wanna"_s, u"Kuchnia"_s, u"Projekt"_s}));
        m.toggleSubtasks(u"Remont.md:2"_s);
        QCOMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kafelki"_s, u"Fuga"_s, u"Wanna"_s, u"Kuchnia"_s, u"Projekt"_s}));

        // Its subtasks gone, a task is not folded any more (none come back folded).
        m.toggleSubtasks(u"Remont.md:2"_s);
        index->update(u"Remont.md"_s, u"- [ ] Łazienka 📅 2026-10-19\n  - [ ] Kafelki\n"_s);
        QTRY_COMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kafelki"_s}));
        QVERIFY(!m.get(m.rowOfKey(u"Remont.md:1"_s)).value(u"folded"_s).toBool());
        index->update(u"Remont.md"_s, u"- [ ] Łazienka 📅 2026-10-19\n  - [ ] Kafelki\n    - [ ] Fuga\n"_s);
        QTRY_COMPARE(texts(), (QStringList{u"Łazienka"_s, u"Kafelki"_s, u"Fuga"_s}));
    }

    void emptyAndNoIndex()
    {
        TaskListModel none;
        QCOMPARE(none.rowCount(), 0);
        QCOMPARE(none.totalCount(), 0);
        QCOMPARE(none.queryText(), u"type:tasks sort:due"_s);
        auto index = makeIndex({{u"a.md"_s, u"Brak zadań tutaj.\n"_s}});
        TaskListModel m;
        m.setVaultIndex(index.get());
        QCOMPARE(m.rowCount(), 0);
        QVERIFY(m.sections().isEmpty());
        QCOMPARE(m.vaultTaskCount(), 0);
    }

    void manyTasks()
    {
        // A big vault: thousands of tasks build quickly and sections stay consistent.
        brulion::planning::test::Files files;
        for (int p = 0; p < 300; ++p) {
            QString content;
            for (int t = 0; t < 15; ++t) {
                const QDate due = QDate(2026, 10, 1).addDays((p * 15 + t) % 60);
                content += u"- [%1] Zadanie %2 na stronie %3 📅 %4\n"_s.arg(t % 5 == 0 ? u'x' : u' ')
                                   .arg(t)
                                   .arg(p)
                                   .arg(due.toString(Qt::ISODate));
            }
            files.append({u"Strony/Strona %1.md"_s.arg(p), content});
        }
        auto index = makeIndex(files);
        TaskListModel m;
        m.setToday(u"2026-10-15"_s);
        QElapsedTimer t;
        t.start();
        m.setVaultIndex(index.get());
        qInfo("4500 tasks: %lld ms", static_cast<long long>(t.elapsed()));
        QCOMPARE(m.totalCount(), 4500);
        int sum = 0;
        for (const QVariant &s : m.sections())
            sum += s.toMap().value(u"count"_s).toInt();
        QCOMPARE(sum, 4500);
        QCOMPARE(sectionCount(m, u"done"_s), 900);
    }

    // Kept across random edits (only the changed notes evaluated and merged in), the list equals
    // a model built afresh: rows, sections, counts, keys, the rich text; every sort.
    void incrementalMatchesFullRebuild_data()
    {
        QTest::addColumn<quint32>("seed");
        QTest::addColumn<QString>("sort");
        QTest::addColumn<QString>("status");
        QTest::newRow("due") << 3u << u"due"_s << u"all"_s;
        QTest::newRow("priority") << 11u << u"priority"_s << u"all"_s;
        QTest::newRow("page") << 42u << u"page"_s << u"open"_s;
        QTest::newRow("created") << 2026u << u"created"_s << u"all"_s;
    }
    void incrementalMatchesFullRebuild()
    {
        QFETCH(quint32, seed);
        QFETCH(QString, sort);
        QFETCH(QString, status);
        const QStringList paths = {u"journals/2026-10-15.md"_s,
                                   u"Dom.md"_s,
                                   u"Ż.md"_s,
                                   u"żółw.md"_s,
                                   u"x/Ala.md"_s,
                                   u"Łódź.md"_s,
                                   u"Lodz.md"_s};
        auto index = makeIndex({});
        auto cache = std::make_shared<brulion::QueryCache>();
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setQueryCache(cache);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setSortKey(sort);
        m.setStatusFilter(status);
        m.setCollapsedSections({});
        m.setVaultIndex(index.get());
        QRandomGenerator rng(seed);
        int partial = 0;
        for (int step = 0; step < 60; ++step) {
            const QString path = paths[rng.bounded(int(paths.size()))];
            const int op = rng.bounded(100);
            if (op < 75) {
                QString content;
                for (int n = 1 + rng.bounded(5); n > 0; --n)
                    content += RandomTaskLines[rng.bounded(int(RandomTaskLines.size()))] + u'\n';
                index->update(path, content);
            } else if (op < 90) {
                index->remove(path);
            } else {
                const QString to = paths[rng.bounded(int(paths.size()))];
                if (to != path && index->note(path))
                    index->rename(path, to, index->content(path));
            }
            m.refresh();
            if (!cache->lastSync().full)
                ++partial;
            TaskListModel fresh;
            fresh.setToday(u"2026-10-15"_s);
            fresh.setSortKey(sort);
            fresh.setStatusFilter(status);
            fresh.setCollapsedSections({});
            fresh.setVaultIndex(index.get());
            QVERIFY2(rowsOf(m) == rowsOf(fresh), qPrintable(u"step %1"_s.arg(step)));
            for (int r = 0; r < m.rowCount(); ++r)
                QCOMPARE(m.rowOfKey(m.data(m.index(r, 0), TaskListModel::KeyRole).toString()), r);
        }
        QVERIFY(partial > 20);
    }

    // A hidden list (TasksView kept by ShellRouteView, the side panel's tasks out of sight)
    // computes nothing after index changes: it only goes stale, and is computed when active again.
    void inactiveListGoesStale()
    {
        auto index = makeIndex(vault());
        TaskListModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setActive(false);
        m.setVaultIndex(index.get()); // the first fill
        const int total = m.totalCount();
        QVERIFY(total > 0);
        QVERIFY(!m.isStale());
        const int built = m.rebuildCount();
        edit(*index, [&] { index->update(u"Nowy.md"_s, u"- [ ] Nowe zadanie na wczoraj 📅 2026-10-14\n"_s); });
        QCOMPARE(m.rebuildCount(), built);
        QCOMPARE(m.totalCount(), total);
        QVERIFY(m.isStale());
        QSignalSpy activeChanged(&m, &TaskListModel::activeChanged);
        m.setActive(true); // shown again: computed before anything reads it
        QCOMPARE(activeChanged.size(), 1);
        QVERIFY(!m.isStale());
        QCOMPARE(m.totalCount(), total + 1);
        QCOMPARE(textsIn(m, u"overdue"_s).last(), u"Nowe zadanie na wczoraj"_s);
        // Shown again with nothing changed: nothing computed.
        m.setActive(false);
        m.setActive(true);
        QCOMPARE(m.rebuildCount(), built + 1);
        // A debounced change on its way when the view is hidden waits for it.
        m.setRefreshDelay(150);
        edit(*index, [&] { index->remove(u"Nowy.md"_s); });
        m.setActive(false);
        QTest::qWait(300);
        QCOMPARE(m.totalCount(), total + 1);
        QVERIFY(m.isStale());
        m.setActive(true);
        QCOMPARE(m.totalCount(), total);
        // The model's own properties are computed while inactive (the view's filters).
        m.setActive(false);
        m.setStatusFilter(u"done"_s);
        QVERIFY(m.totalCount() > 0 && m.totalCount() < total);
        QCOMPARE(m.openCount(), 0);
    }

    // An autosave of a note without tasks (before and after) computes nothing and signals
    // nothing; an edit of one task signals only the rows of its note's tasks.
    void editsWithoutTasksComputeNothing()
    {
        Files files = vault();
        files.append({u"Notatka.md"_s, u"- luźna myśl o żółwiu\n"_s});
        auto index = makeIndex(files);
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QSignalSpy resets(&m, &QAbstractItemModel::modelReset);
        QSignalSpy changes(&m, &QAbstractItemModel::dataChanged);
        QSignalSpy inserts(&m, &QAbstractItemModel::rowsInserted);
        QSignalSpy removes(&m, &QAbstractItemModel::rowsRemoved);
        QSignalSpy moves(&m, &QAbstractItemModel::rowsMoved);
        QSignalSpy counts(&m, &TaskListModel::countsChanged);
        const int built = m.rebuildCount();
        edit(*index, [&] { index->update(u"Notatka.md"_s, u"- luźna myśl o żółwiu, zmieniona\n- [[Książki]]\n"_s); });
        QCOMPARE(m.rebuildCount(), built);
        for (const QSignalSpy *spy : {&resets, &changes, &inserts, &removes, &moves, &counts})
            QCOMPARE(spy->count(), 0);
        // A task's text: its note's tasks are made again, only their rows are signalled.
        QString content = index->content(u"Książki.md"_s);
        content.replace(u"Przeczytać „Lalkę”"_s, u"Przeczytać „Lalkę” i „Faraona”"_s);
        edit(*index, [&] { index->update(u"Książki.md"_s, content); });
        QCOMPARE(m.rebuildCount(), built + 1);
        for (const QSignalSpy *spy : {&resets, &inserts, &removes, &moves})
            QCOMPARE(spy->count(), 0);
        QStringList signalled;
        for (const QList<QVariant> &args : std::as_const(changes)) {
            for (int r = args.at(0).toModelIndex().row(); r <= args.at(1).toModelIndex().row(); ++r)
                signalled << m.data(m.index(r, 0), TaskListModel::PathRole).toString();
        }
        QCOMPARE(signalled, (QStringList{u"Książki.md"_s, u"Książki.md"_s}));
        QVERIFY(column(m, TaskListModel::TextRole).contains(u"Przeczytać „Lalkę” i „Faraona” #do przeczytania"_s));
        // A task without a date in a note without tasks: a row and its section count.
        changes.clear();
        edit(*index, [&] { index->update(u"Notatka.md"_s, u"- [ ] Nakarmić żółwia\n"_s); });
        QCOMPARE(inserts.count(), 1);
        QCOMPARE(resets.count(), 0);
        QVERIFY(changes.count() >= 1); // the section's header and its rows: the count
        QCOMPARE(m.totalCount(), 16);
    }

    // Kept across random edits through the index's signal (changed notes merged in, notes
    // without tasks skipped), the list equals a list built afresh, and a view that reads only the
    // rows the model signals (inserted, moved, dataChanged) shows what the model holds.
    void signalledRowsMatchAFreshList_data()
    {
        QTest::addColumn<quint32>("seed");
        QTest::addColumn<bool>("nest");
        QTest::newRow("nested") << 7u << true;
        QTest::newRow("flat") << 99u << false;
        QTest::newRow("nested 2") << 2027u << true;
    }
    void signalledRowsMatchAFreshList()
    {
        QFETCH(quint32, seed);
        QFETCH(bool, nest);
        const QStringList paths = {u"journals/2026-10-15.md"_s,
                                   u"Dom.md"_s,
                                   u"Ż.md"_s,
                                   u"żółw.md"_s,
                                   u"x/Ala.md"_s,
                                   u"Łódź.md"_s,
                                   u"Notatka.md"_s};
        QStringList lines = RandomTaskLines;
        lines << u"- zwykła notatka o żółwiu"_s << u"- link do [[Dom]]"_s << u"Akapit bez zadań."_s
              << u"  - wcięty blok"_s;
        auto index = makeIndex({});
        TaskListModel m;
        QAbstractItemModelTester tester(&m, QAbstractItemModelTester::FailureReportingMode::QtTest);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setNestSubtasks(nest);
        m.setCollapsedSections({u"later"_s});
        m.setVaultIndex(index.get());
        ModelMirror mirror(&m, [&m](int r) { return rowText(m, r); });
        QRandomGenerator rng(seed);
        int skipped = 0;
        for (int step = 0; step < 80; ++step) {
            const QString path = paths[rng.bounded(int(paths.size()))];
            const int op = rng.bounded(100);
            const int built = m.rebuildCount();
            edit(*index, [&] {
                if (op < 80) {
                    QString content;
                    // Often a note without tasks (an ordinary page being typed in).
                    const bool plain = rng.bounded(3) == 0;
                    for (int n = 1 + rng.bounded(5); n > 0; --n)
                        content += (plain ? lines.mid(RandomTaskLines.size()) : lines)[rng.bounded(
                                           int(plain ? lines.size() - RandomTaskLines.size() : lines.size()))]
                                   + u'\n';
                    index->update(path, content);
                } else if (op < 92) {
                    index->remove(path);
                } else {
                    const QString to = paths[rng.bounded(int(paths.size()))];
                    if (to != path && index->note(path))
                        index->rename(path, to, index->content(path));
                }
            });
            if (m.rebuildCount() == built)
                ++skipped;
            const QByteArray ctx = u"step %1"_s.arg(step).toUtf8();
            QVERIFY2(mirror.rows == mirror.current(), ctx.constData());
            TaskListModel fresh;
            fresh.setToday(u"2026-10-15"_s);
            fresh.setNestSubtasks(nest);
            fresh.setCollapsedSections({u"later"_s});
            fresh.setVaultIndex(index.get());
            QVERIFY2(rowsOf(m) == rowsOf(fresh), ctx.constData());
        }
        QVERIFY2(skipped >= 5, qPrintable(QString::number(skipped)));
    }

    // One change naming thousands of notes (the page they all link to appears or goes): the list
    // takes their items in one pass over the cache's matches and merges them — as cheap as a list
    // built afresh (medians of three; machine-independent), not (changed notes × matches) — and
    // equals a fresh list (the links' rich text follows the new target).
    void changeNamingManyNotesStaysCheap()
    {
        constexpr int Notes = 3000;
        Files files;
        for (int i = 0; i < Notes; ++i) {
            files.append({u"Notatki/n%1.md"_s.arg(i, 4, 10, QLatin1Char('0')),
                          u"- [ ] zadanie %1 o [[Żółta łódź]] 📅 2026-10-%2\n"_s.arg(i).arg(10 + i % 10)});
        }
        auto index = makeIndex(files);
        auto cache = std::make_shared<brulion::QueryCache>();
        TaskListModel m;
        m.setQueryCache(cache);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setStatusFilter(u"all"_s);
        m.setVaultIndex(index.get());
        QCOMPARE(m.totalCount(), Notes);
        QList<qint64> merged;
        QList<qint64> built;
        for (int rep = 0; rep < 3; ++rep) {
            // A page without tasks: no new title in the list, so the changed notes are merged.
            if (rep % 2 == 0)
                index->update(u"Żółta łódź.md"_s, u"Strona o łodzi\n"_s);
            else
                index->remove(u"Żółta łódź.md"_s);
            QElapsedTimer t;
            t.start();
            m.refresh();
            merged.append(t.nsecsElapsed());
            QVERIFY(!cache->lastSync().full);
            QCOMPARE(cache->lastSync().changed.size(), qsizetype(Notes + 1));
            t.restart();
            TaskListModel fresh;
            fresh.setToday(u"2026-10-15"_s);
            fresh.setStatusFilter(u"all"_s);
            fresh.setVaultIndex(index.get());
            built.append(t.nsecsElapsed());
            QVERIFY2(rowsOf(m) == rowsOf(fresh), qPrintable(u"rep %1"_s.arg(rep)));
        }
        std::sort(merged.begin(), merged.end());
        std::sort(built.begin(), built.end());
        qInfo("%d notes changed at once: merged %.1f ms, built afresh %.1f ms", Notes + 1, merged[1] / 1e6,
              built[1] / 1e6);
        // (The slack grows with the sanitizers' slowdown: their runs are noisy, 2.1x once.)
        QVERIFY2(merged[1] <= 2 * built[1] + 5'000'000LL * BRULION_TEST_SLOWDOWN,
                 qPrintable(u"merged %1 ns, built afresh %2 ns"_s.arg(merged[1]).arg(built[1])));
    }
};

QTEST_MAIN(TestTaskListModel)
#include "tst_planning_tasks.moc"
