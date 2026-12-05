// CalendarModel: month / week / agenda ranges for both week starts, Polish and English titles,
// entries per day (journals, due / scheduled / reminders / alarms / done, timed first), overdue
// tasks, recurring series, a month with a DST change, marks for the date picker, navigation and
// how the model updates (dataChanged instead of resets, only for the days that changed; edits of
// notes without entries compute nothing; a hidden model only goes stale); kept across random
// edits, its entries and overdue list equal what calendarItems() and a scan of every task give,
// and a view reading only the signalled days shows the same.
#include "calendarmodel.h"
#include "planningtest.h"
#include "centraleuropeantime.h"

#include "dates/local.h"
#include "index/querycache.h"
#include "testtiming.h"

#include <QElapsedTimer>
#include <QRandomGenerator>
#include <QSignalSpy>
#include <QTest>

#include <cstdlib>
#include <ctime>

using namespace Qt::StringLiterals;
using brulion::VaultConfig;
using brulion::planning::CalendarModel;
using brulion::planning::EventSource;
using brulion::planning::ExternalEvent;
using brulion::planning::test::makeIndex;

namespace {

QVariant role(const CalendarModel &m, int row, CalendarModel::Role r)
{
    return m.data(m.index(row, 0), r);
}

QVariantList itemsOn(const CalendarModel &m, const QString &date)
{
    const int row = m.rowForDate(date);
    return row < 0 ? QVariantList() : role(m, row, CalendarModel::ItemsRole).toList();
}

QStringList kindsOf(const QVariantList &items, const QString &key = u"variant"_s)
{
    QStringList out;
    for (const QVariant &v : items)
        out << v.toMap().value(key).toString();
    return out;
}

/// The overdue list as CalendarModel computed it before it kept a query: open (todo, doing) tasks
/// due before today from index.tasks(), stably sorted by the due date, at most MaxOverdue.
QStringList overdueByScan(const brulion::VaultIndex &index, QDate today, int *count)
{
    struct Entry {
        brulion::DateSpec due;
        brulion::TaskRef ref;
    };
    QList<Entry> list;
    for (const brulion::TaskRef &ref : index.tasks()) {
        const brulion::Task &t = ref.task;
        if ((t.status == brulion::TaskStatus::Todo || t.status == brulion::TaskStatus::Doing) && t.due
            && t.due->date < today)
            list.append({*t.due, ref});
    }
    std::stable_sort(list.begin(), list.end(),
                     [](const Entry &a, const Entry &b) { return brulion::dates::compareDateSpecs(a.due, b.due) < 0; });
    *count = int(list.size());
    QStringList out;
    for (qsizetype i = 0; i < list.size() && i < CalendarModel::MaxOverdue; ++i)
        out << u"overdue:%1:%2"_s.arg(list.at(i).ref.path).arg(list.at(i).ref.task.line) + u' '
                        + list.at(i).due.toString();
    return out;
}

QStringList overdueOf(const CalendarModel &m)
{
    QStringList out;
    for (const QVariant &v : m.overdue())
        out << v.toMap().value(u"key"_s).toString() + u' ' + v.toMap().value(u"due"_s).toString();
    return out;
}

/// Every day's entries of the model (date: keys).
QStringList entriesOf(const CalendarModel &m)
{
    QStringList out;
    for (int r = 0; r < m.rowCount(); ++r) {
        QStringList keys;
        for (const QVariant &v : role(m, r, CalendarModel::ItemsRole).toList())
            keys << v.toMap().value(u"key"_s).toString() + u'=' + v.toMap().value(u"title"_s).toString();
        out << role(m, r, CalendarModel::DateRole).toString() + u' '
                        + role(m, r, CalendarModel::JournalPathRole).toString() + u": "_s + keys.join(u", "_s);
    }
    return out;
}

const QStringList RandomLines = {
        u"- [ ] Zaległe 📅 2026-10-12"_s,
        u"- [/] W toku 📅 2026-10-12 18:00"_s,
        u"- [ ] Dawno 📅 2026-09-01 ⏰ 2026-10-14 08:00"_s,
        u"- [x] Zrobione 📅 2026-10-01 ✅ 2026-10-02"_s,
        u"- [-] Anulowane 📅 2026-10-03"_s,
        u"- [>] Odłożone 📅 2026-10-04"_s,
        u"- [ ] Na jutro ⏳ 2026-10-16 ⏰! 2026-10-16 06:00"_s,
        u"- [ ] Cykliczne 🔁 every week 📅 2026-10-08"_s,
        u"- Spotkanie ⏰ 2026-10-20 10:30"_s,
        u"- [ ] Żółw ((b1)) 📅 2026-10-13"_s,
        u"- blok o żółwiu ^b1"_s,
        u"- [ ] zepsute 📅 2026-13-45"_s,
};

/// Apply one change to the index now (changed() at once: the models' delay 0 rebuilds them).
template<typename Fn>
void edit(brulion::VaultIndex &index, Fn &&fn)
{
    brulion::VaultIndex::Batch batch(index);
    fn();
}

} // namespace

class TestCalendarModel : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void initTestCase()
    {
        // Local wall-clock dates must not depend on the zone; a zone with DST makes sure of it.
        brulion::test::useCentralEuropeanTime();
    }

    void monthGridMondayStart()
    {
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        QCOMPARE(m.rowCount(), 42);
        QCOMPARE(m.rangeStart(), u"2026-09-28"_s); // Monday before 1 October (a Thursday)
        QCOMPARE(m.rangeEnd(), u"2026-11-08"_s);
        QCOMPARE(m.title(), u"Październik 2026"_s);
        QCOMPARE(m.anchorDate(), u"2026-10-15"_s);
        QVERIFY(m.showingToday());
        QCOMPARE(role(m, 0, CalendarModel::InMonthRole).toBool(), false);
        QCOMPARE(role(m, 0, CalendarModel::DayOfWeekRole).toInt(), 1);
        const int today = m.rowForDate(u"2026-10-15"_s);
        QCOMPARE(today, 17);
        QVERIFY(role(m, today, CalendarModel::IsTodayRole).toBool());
        QVERIFY(role(m, today, CalendarModel::IsSelectedRole).toBool());
        QVERIFY(role(m, today, CalendarModel::InMonthRole).toBool());
        QVERIFY(role(m, today - 1, CalendarModel::IsPastRole).toBool());
        QCOMPARE(role(m, today, CalendarModel::LabelRole).toString(), u"czw 15 paź"_s);
        QCOMPARE(role(m, today, CalendarModel::LongLabelRole).toString(), u"czwartek, 15 października"_s);
        QCOMPARE(role(m, today, CalendarModel::WeekNumberRole).toInt(), 42);
        QVERIFY(role(m, m.rowForDate(u"2026-10-17"_s), CalendarModel::IsWeekendRole).toBool());
    }

    void monthGridSundayStart()
    {
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(7);
        QCOMPARE(m.effectiveWeekStart(), 7);
        QCOMPARE(m.rangeStart(), u"2026-09-27"_s);
        QCOMPARE(role(m, 0, CalendarModel::DayOfWeekRole).toInt(), 7);
        // JavaScript's Sunday (0) is sanitised too; 0 itself means "the vault's setting".
        m.setWeekStart(0);
        QCOMPARE(m.effectiveWeekStart(), 1);
    }

    void weekStartFromVaultConfig()
    {
        VaultConfig config;
        config.weekStartsOn = Qt::Sunday;
        auto index = makeIndex({}, config);
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QCOMPARE(m.effectiveWeekStart(), 7);
        QCOMPARE(m.rangeStart(), u"2026-09-27"_s);
    }

    void monthStartingOnWeekStart()
    {
        // February 2027 starts on a Monday: the grid starts with that day (no leading week).
        CalendarModel m;
        m.setToday(u"2027-02-10"_s);
        m.setWeekStart(1);
        QCOMPARE(m.rangeStart(), u"2027-02-01"_s);
        QCOMPARE(m.title(), u"Luty 2027"_s);
    }

    void englishTitles()
    {
        CalendarModel m;
        m.setLocale(u"en"_s);
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        QCOMPARE(m.title(), u"October 2026"_s);
        m.setMode(u"week"_s);
        QCOMPARE(m.title(), u"October 12–18, 2026"_s);
        m.setAnchorDate(u"2026-09-30"_s);
        QCOMPARE(m.title(), u"September 28 – October 4, 2026"_s);
        m.setAnchorDate(u"2026-12-31"_s);
        QCOMPARE(m.title(), u"December 28, 2026 – January 3, 2027"_s);
        QCOMPARE(role(m, 3, CalendarModel::LabelRole).toString(), u"Thu, Dec 31"_s);
    }

    void weekMode()
    {
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setMode(u"week"_s);
        QCOMPARE(m.rowCount(), 7);
        QCOMPARE(m.rangeStart(), u"2026-10-12"_s);
        QCOMPARE(m.rangeEnd(), u"2026-10-18"_s);
        QCOMPARE(m.title(), u"12–18 października 2026"_s);
        QVERIFY(role(m, 0, CalendarModel::InMonthRole).toBool());
        m.setAnchorDate(u"2026-09-30"_s);
        QCOMPARE(m.title(), u"28 września – 4 października 2026"_s);
        m.setAnchorDate(u"2026-12-31"_s);
        QCOMPARE(m.title(), u"28 grudnia 2026 – 3 stycznia 2027"_s);
        m.setAnchorDate(u"2026-10-15"_s);
        QCOMPARE(m.shortTitle(), u"12–18 paź"_s);
        m.setAnchorDate(u"2026-09-30"_s);
        QCOMPARE(m.shortTitle(), u"28 wrz – 4 paź"_s);
        m.setAnchorDate(u"2026-12-31"_s);
        QCOMPARE(m.shortTitle(), u"28 gru – 3 sty 2027"_s);
        m.setMode(u"nonsense"_s);
        QCOMPARE(m.mode(), u"month"_s);
    }

    void entriesPerDay()
    {
        auto index = makeIndex({
                {u"journals/2026-10-15.md"_s, u"- Dzisiejszy wpis\n"_s},
                {u"Dom.md"_s,
                 u"- [ ] Zamówić farbę 📅 2026-10-16\n"
                 u"- [ ] Zaległa rata 📅 2026-10-10\n"
                 u"- [x] Odebrać paczkę 📅 2026-10-14 ✅ 2026-10-14\n"
                 u"- [ ] Zerwać panele ⏳ 2026-10-16\n"
                 u"- Spotkanie z ekipą ⏰ 2026-10-16 17:30\n"
                 u"- Pobudka na pociąg ⏰! 2026-10-16 05:45\n"
                 u"- [ ] Zadzwonić do **Ani** [[Kontakty|w sprawie]] remontu 📅 2026-10-16 08:15\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());

        const int today = m.rowForDate(u"2026-10-15"_s);
        QVERIFY(role(m, today, CalendarModel::HasJournalRole).toBool());
        QCOMPARE(role(m, today, CalendarModel::JournalPathRole).toString(), u"journals/2026-10-15.md"_s);
        QCOMPARE(role(m, today, CalendarModel::ItemCountRole).toInt(), 0); // journals are not items
        QVERIFY(role(m, today, CalendarModel::KindsRole).toStringList().contains(u"journal"_s));

        // The 16th: timed first by time (alarm 05:45, due 08:15, reminder 17:30), then all-day.
        const QVariantList items = itemsOn(m, u"2026-10-16"_s);
        QCOMPARE(items.size(), 5);
        QCOMPARE(kindsOf(items, u"time"_s), (QStringList{u"05:45"_s, u"08:15"_s, u"17:30"_s, QString(), QString()}));
        QCOMPARE(kindsOf(items), (QStringList{u"alarm"_s, u"due"_s, u"reminder"_s, u"due"_s, u"scheduled"_s}));
        const QVariantMap alarm = items.at(0).toMap();
        QCOMPARE(alarm.value(u"icon"_s).toString(), u"alarm-clock"_s);
        QCOMPARE(alarm.value(u"minutes"_s).toInt(), 5 * 60 + 45);
        QCOMPARE(alarm.value(u"isTask"_s).toBool(), false);
        QCOMPARE(alarm.value(u"pageTitle"_s).toString(), u"Dom"_s);
        QCOMPARE(alarm.value(u"line"_s).toInt(), 5);
        // Titles are plain text (no Markdown, link display text).
        QCOMPARE(items.at(1).toMap().value(u"title"_s).toString(), u"Zadzwonić do Ani w sprawie remontu"_s);
        QCOMPARE(role(m, m.rowForDate(u"2026-10-16"_s), CalendarModel::TimedCountRole).toInt(), 3);

        // Overdue: open task due before today; a done task's due date is "done".
        const QVariantList tenth = itemsOn(m, u"2026-10-10"_s);
        QCOMPARE(kindsOf(tenth), QStringList{u"overdue"_s});
        QVERIFY(tenth.first().toMap().value(u"overdue"_s).toBool());
        const QVariantList fourteenth = itemsOn(m, u"2026-10-14"_s);
        QCOMPARE(kindsOf(fourteenth), (QStringList{u"done"_s, u"done"_s}));
        QCOMPARE(kindsOf(fourteenth, u"kind"_s), (QStringList{u"due"_s, u"done"_s}));

        // The month grid's marks: open entries only, the most urgent first, an alarm as a reminder.
        const auto openKinds = [&m](const QString &date) {
            return role(m, m.rowForDate(date), CalendarModel::OpenKindsRole).toStringList();
        };
        QCOMPARE(openKinds(u"2026-10-16"_s), (QStringList{u"reminder"_s, u"due"_s, u"scheduled"_s}));
        QCOMPARE(openKinds(u"2026-10-10"_s), QStringList{u"overdue"_s});
        QVERIFY(openKinds(u"2026-10-14"_s).isEmpty()); // done only
        QVERIFY(openKinds(u"2026-10-15"_s).isEmpty()); // a journal only
        QVERIFY(openKinds(u"2026-10-17"_s).isEmpty()); // nothing

        QCOMPARE(m.overdueCount(), 1);
        const QVariantMap overdue = m.overdue().first().toMap();
        QCOMPARE(overdue.value(u"title"_s).toString(), u"Zaległa rata"_s);
        QCOMPARE(overdue.value(u"dueLabel"_s).toString(), u"sob 10 paź"_s);
        QCOMPARE(overdue.value(u"line"_s).toInt(), 1);

        // Week mode hours follow the timed entries.
        m.setMode(u"week"_s);
        QCOMPARE(m.firstHour(), 5);
        QCOMPARE(m.lastHour(), 17);
        QCOMPARE(m.itemCount(), 7); // the 14th and the 16th are in this week
    }

    void dayItemsAndMarks()
    {
        auto index = makeIndex({
                {u"journals/2026-10-15.md"_s, u"- wpis ⏰ 2026-10-15 12:00\n"_s},
                {u"Dom.md"_s, u"- [ ] Zamówić farbę 📅 2026-10-15\n- [ ] Stare 📅 2026-10-01\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        const QVariantList day = m.dayItems(u"2026-10-15"_s);
        QCOMPARE(kindsOf(day, u"kind"_s), (QStringList{u"journal"_s, u"reminder"_s, u"due"_s}));
        QCOMPARE(day.first().toMap().value(u"path"_s).toString(), u"journals/2026-10-15.md"_s);
        // Any day, also outside the range.
        QCOMPARE(m.dayItems(u"2027-01-01"_s).size(), 0);
        QCOMPARE(m.dayItems(u"bogus"_s).size(), 0);
        // The day panel's lists: no journal, open entries before closed ones (a stable partition).
        QVERIFY(m.dayHasJournal(u"2026-10-15"_s));
        QVERIFY(!m.dayHasJournal(u"2026-10-01"_s));
        QVERIFY(!m.dayHasJournal(u"bogus"_s));
        QCOMPARE(kindsOf(m.dayEntries(u"2026-10-15"_s), u"kind"_s), (QStringList{u"reminder"_s, u"due"_s}));
        QCOMPARE(m.dayEntries(u"bogus"_s).size(), 0);

        const QVariantMap marks = m.marks(u"2026-10-01"_s, u"2026-10-31"_s);
        QStringList kinds = marks.value(u"2026-10-15"_s).toStringList();
        kinds.sort();
        QCOMPARE(kinds, (QStringList{u"due"_s, u"journal"_s, u"reminder"_s}));
        QCOMPARE(marks.value(u"2026-10-01"_s).toStringList(), QStringList{u"overdue"_s});
        QVERIFY(m.marks(u"2026-10-31"_s, u"2026-10-01"_s).isEmpty());
    }

    // A task's reminder on a day the task has a date: one entry, the task's, at the reminder's
    // time with its bell (UX benchmark round 8: two chips on one day).
    void taskReminderSameDay_data()
    {
        QTest::addColumn<QString>("note");
        QTest::addColumn<QString>("day");
        // Each entry of the day: "variant time withReminder alarm".
        QTest::addColumn<QStringList>("entries");
        QTest::addColumn<QStringList>("kinds"); // the day's marks (sorted)

        QTest::newRow("same day") << u"- [ ] Odebrać listwy ze sklepu 📅 2026-10-16 ⏰ 2026-10-16 16:00\n"_s
                                  << u"2026-10-16"_s << QStringList{u"due 16:00 1 0"_s}
                                  << QStringList{u"due"_s, u"reminder"_s};
        QTest::newRow("same day, alarm, scheduled")
                << u"- [ ] Zerwać panele ⏳ 2026-10-16 ⏰! 2026-10-16 06:00\n"_s << u"2026-10-16"_s
                << QStringList{u"scheduled 06:00 1 1"_s} << QStringList{u"alarm"_s, u"scheduled"_s};
        QTest::newRow("same day and time as the date")
                << u"- [ ] Wizyta u żółwia 📅 2026-10-16 09:00 ⏰ 2026-10-16 09:00\n"_s << u"2026-10-16"_s
                << QStringList{u"due 09:00 1 0"_s} << QStringList{u"due"_s, u"reminder"_s};
        QTest::newRow("another time than the date's")
                << u"- [ ] Wizyta u żółwia 📅 2026-10-16 09:00 ⏰ 2026-10-16 08:00\n"_s << u"2026-10-16"_s
                << QStringList{u"reminder 08:00 0 0"_s, u"due 09:00 0 0"_s} << QStringList{u"due"_s, u"reminder"_s};
        QTest::newRow("bare bullet under the task")
                << u"- [ ] Kupić łódź 📅 2026-10-16\n  - ⏰ 2026-10-16 07:30\n"_s << u"2026-10-16"_s
                << QStringList{u"due 07:30 1 0"_s} << QStringList{u"due"_s, u"reminder"_s};
        QTest::newRow("reminder the day before: its own day")
                << u"- [ ] Zapłacić ratę 📅 2026-10-16 ⏰ 2026-10-15 18:00\n"_s << u"2026-10-16"_s
                << QStringList{u"due  0 0"_s} << QStringList{u"due"_s};
        QTest::newRow("reminder the day before: the 15th")
                << u"- [ ] Zapłacić ratę 📅 2026-10-16 ⏰ 2026-10-15 18:00\n"_s << u"2026-10-15"_s
                << QStringList{u"reminder 18:00 0 0"_s} << QStringList{u"reminder"_s};
        QTest::newRow("reminder without a date")
                << u"- [ ] Zadzwonić do mamy ⏰ 2026-10-16 12:00\n"_s << u"2026-10-16"_s
                << QStringList{u"reminder 12:00 0 0"_s} << QStringList{u"reminder"_s};
        QTest::newRow("not a task") << u"- Spotkanie z ekipą 📅 2026-10-16 ⏰ 2026-10-16 17:30\n"_s
                                    << u"2026-10-16"_s << QStringList{u"reminder 17:30 0 0"_s}
                                    << QStringList{u"reminder"_s};
        QTest::newRow("another task's reminder")
                << u"- [ ] Pierwsze 📅 2026-10-16\n- [ ] Drugie ⏰ 2026-10-16 10:00\n"_s << u"2026-10-16"_s
                << QStringList{u"reminder 10:00 0 0"_s, u"due  0 0"_s} << QStringList{u"due"_s, u"reminder"_s};
        QTest::newRow("done task") << u"- [x] Odebrane 📅 2026-10-16 ⏰ 2026-10-16 16:00\n"_s << u"2026-10-16"_s
                                   << QStringList{u"done 16:00 1 0"_s} << QStringList{u"done"_s};
    }

    void taskReminderSameDay()
    {
        QFETCH(QString, note);
        QFETCH(QString, day);
        QFETCH(QStringList, entries);
        QFETCH(QStringList, kinds);
        auto index = makeIndex({{u"Dom.md"_s, note}});
        CalendarModel m;
        m.setToday(u"2026-10-14"_s);
        m.setAnchorDate(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        const auto described = [](const QVariantList &items) {
            QStringList out;
            for (const QVariant &v : items) {
                const QVariantMap e = v.toMap();
                out << u"%1 %2 %3 %4"_s.arg(e.value(u"variant"_s).toString(), e.value(u"time"_s).toString())
                                .arg(int(e.value(u"withReminder"_s).toBool()))
                                .arg(int(e.value(u"alarm"_s).toBool()));
            }
            return out;
        };
        const QVariantList items = itemsOn(m, day);
        QCOMPARE(described(items), entries);
        // The week grid's timed entries and the day panel's lists agree.
        QCOMPARE(described(m.dayItems(day)), entries);
        QCOMPARE(role(m, m.rowForDate(day), CalendarModel::ItemCountRole).toInt(), entries.size());
        QStringList marks = role(m, m.rowForDate(day), CalendarModel::KindsRole).toStringList();
        marks.sort();
        QCOMPARE(marks, kinds);
        for (const QVariant &v : items) {
            const QVariantMap e = v.toMap();
            if (!e.value(u"withReminder"_s).toBool())
                continue;
            QCOMPARE(e.value(u"isTask"_s).toBool(), true);
            QCOMPARE(e.value(u"allDay"_s).toBool(), false);
            QVERIFY(e.value(u"reminderSpec"_s).toString().startsWith(day));
            QVERIFY(!e.value(u"title"_s).toString().isEmpty());
        }
        // Coming up (from the day before): the same entries of the day.
        QVariantList upcoming = m.upcomingEntries(QDate::fromString(day, Qt::ISODate).addDays(-1).toString(Qt::ISODate), 10);
        upcoming.removeIf([&day](const QVariant &v) { return v.toMap().value(u"date"_s).toString() != day; });
        QStringList open;
        for (const QString &e : entries)
            if (!e.startsWith(u"done"_s))
                open << e;
        QCOMPARE(described(upcoming), open);
    }

    // ---- The grids' lists (pure functions) --------------------------------------------------

    void gridLists()
    {
        const auto entry = [](const QString &title, int minutes, bool closed) {
            return QVariant(QVariantMap{{u"title"_s, title}, {u"minutes"_s, minutes}, {u"closed"_s, closed}});
        };
        const QVariantList items{entry(u"Śniadanie"_s, 8 * 60, true),
                                 entry(u"Spotkanie"_s, 8 * 60 + 30, false),
                                 entry(u"Zadzwonić"_s, 9 * 60 + 10, false),
                                 entry(u"Żaglówka"_s, -1, false),
                                 entry(u"Rachunek"_s, -1, true),
                                 entry(u"Kolacja"_s, 19 * 60, false)};
        QCOMPARE(kindsOf(brulion::planning::openEntriesFirst(items), u"title"_s),
                 (QStringList{u"Spotkanie"_s, u"Zadzwonić"_s, u"Żaglówka"_s, u"Kolacja"_s, u"Śniadanie"_s,
                              u"Rachunek"_s}));
        QCOMPARE(kindsOf(brulion::planning::allDayEntries(items), u"title"_s),
                 (QStringList{u"Żaglówka"_s, u"Rachunek"_s}));
        QVERIFY(brulion::planning::openEntriesFirst({}).isEmpty());
        QVERIFY(brulion::planning::allDayEntries({}).isEmpty());

        // Lanes: 8:00 and 8:30 share (< 45 min after the group's first), 9:10 starts a group (70
        // minutes after 8:00), 19:00 is alone.
        const QVariantList lanes = brulion::planning::timedLanes(items);
        QCOMPARE(lanes.size(), 4);
        QStringList titles;
        QList<int> lane;
        QList<int> count;
        for (const QVariant &v : lanes) {
            const QVariantMap m = v.toMap();
            titles << m.value(u"entry"_s).toMap().value(u"title"_s).toString();
            lane << m.value(u"lane"_s).toInt();
            count << m.value(u"lanes"_s).toInt();
        }
        QCOMPARE(titles, (QStringList{u"Śniadanie"_s, u"Spotkanie"_s, u"Zadzwonić"_s, u"Kolacja"_s}));
        QCOMPARE(lane, (QList<int>{0, 1, 0, 0}));
        QCOMPARE(count, (QList<int>{2, 2, 1, 1}));
        // 44 minutes after the first still share, 45 do not.
        const QList<QVariant> edge{entry(u"a"_s, 600, false), entry(u"b"_s, 644, false), entry(u"c"_s, 645, false)};
        const QVariantList edgeLanes = brulion::planning::timedLanes(edge);
        QCOMPARE(edgeLanes.at(1).toMap().value(u"lanes"_s).toInt(), 2);
        QCOMPARE(edgeLanes.at(2).toMap().value(u"lane"_s).toInt(), 0);
        QCOMPARE(edgeLanes.at(2).toMap().value(u"lanes"_s).toInt(), 1);
        QVERIFY(brulion::planning::timedLanes({}).isEmpty());
    }

    void gridRoles()
    {
        auto index = makeIndex({
                {u"Dom.md"_s,
                 u"- [ ] Farba 📅 2026-10-15\n- [ ] Rata 📅 2026-10-15\n- przypomnienie ⏰ 2026-10-15 12:00\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        m.setMode(u"week"_s);
        QCOMPARE(m.maxAllDay(), 2);
        const int row = m.rowForDate(u"2026-10-15"_s);
        QVERIFY(row >= 0);
        QCOMPARE(role(m, row, CalendarModel::AllDayRole).toList().size(), 2);
        QCOMPARE(role(m, row, CalendarModel::TimedRole).toList().size(), 1);
        QCOMPARE(role(m, row, CalendarModel::OrderedItemsRole).toList().size(), 3);
        QVERIFY(m.roleNames().values().contains("orderedItems"));
        QVERIFY(m.roleNames().values().contains("allDay"));
        QVERIFY(m.roleNames().values().contains("timed"));
    }

    void dayEntriesOpenFirst()
    {
        auto index = makeIndex({
                {u"Dom.md"_s, u"- [x] Zrobione rano ⏳ 2026-10-15 08:00\n- [ ] Później ⏳ 2026-10-15 09:00\n"
                              u"- [-] Odwołane ⏳ 2026-10-15 07:00\n- [ ] Całodzienne 📅 2026-10-15\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        const QVariantList all = m.dayItems(u"2026-10-15"_s);
        const QVariantList entries = m.dayEntries(u"2026-10-15"_s);
        QCOMPARE(entries.size(), all.size());
        QStringList open;
        QStringList closed;
        for (const QVariant &e : all)
            (e.toMap().value(u"closed"_s).toBool() ? closed : open).append(e.toMap().value(u"title"_s).toString());
        QVERIFY(!open.isEmpty());
        QVERIFY(!closed.isEmpty());
        QCOMPARE(kindsOf(entries, u"title"_s), open + closed);
        for (qsizetype i = 0; i < entries.size(); ++i)
            QCOMPARE(entries.at(i).toMap().value(u"closed"_s).toBool(), i >= open.size());
    }

    void upcomingEntriesAfterAnEmptyDay()
    {
        auto index = makeIndex({
                {u"journals/2026-10-15.md"_s, u"- pusty dzień\n"_s},
                {u"Dom.md"_s, u"- [ ] Kupić farbę 📅 2026-10-18\n- [x] Zrobione 📅 2026-10-16\n"
                              u"- [ ] Zadzwonić do ekipy ⏳ 2026-10-17 09:30\n- [ ] Wcześniej 📅 2026-10-15\n"
                              u"- przypomnienie ⏰ 2026-10-17 08:00\n- [ ] Daleko 📅 2027-02-01\n"
                              u"- [-] Odwołane 📅 2026-10-16\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        // The days after the 15th, by day and time: no done, cancelled, journal, the day itself or
        // what lies past two months.
        const QVariantList next = m.upcomingEntries(u"2026-10-15"_s, 5);
        QCOMPARE(kindsOf(next, u"title"_s),
                 (QStringList{u"przypomnienie"_s, u"Zadzwonić do ekipy"_s, u"Kupić farbę"_s}));
        QCOMPARE(kindsOf(next, u"date"_s), (QStringList{u"2026-10-17"_s, u"2026-10-17"_s, u"2026-10-18"_s}));
        QCOMPARE(m.upcomingEntries(u"2026-10-15"_s, 2).size(), 2);
        QCOMPARE(m.upcomingEntries(u"2026-10-15"_s, 0).size(), 0);
        QCOMPARE(m.upcomingEntries(u"bogus"_s, 5).size(), 0);
        QCOMPARE(m.upcomingEntries(u"2026-10-18"_s, 5).size(), 0);
    }

    // The month's week rows: a busy week grows over the empty ones (UX benchmark round 7,
    // `tasks`: pills cut and behind "+3 more" beside empty weeks).
    void weekLoadsPerRow()
    {
        auto index = makeIndex({
                {u"Dom.md"_s, u"- [ ] Kupić farbę 📅 2026-10-05\n- [ ] Zadzwonić do ekipy 📅 2026-10-05\n"
                              u"- [ ] Żółta ściana 📅 2026-10-06\n- [ ] Odebrać półkę 📅 2026-10-21\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setAnchorDate(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        // October 2026 from Monday the 28th of September: the 5th in row 1, the 21st in row 3.
        QCOMPARE(m.weekLoads(), (QList<int>{0, 2, 0, 1, 0, 0}));
        // The keyboard's tooltip on a day: its entries whole, one a line.
        const QVariantList fifth = m.data(m.index(m.rowForDate(u"2026-10-05"_s)), CalendarModel::OrderedItemsRole).toList();
        QCOMPARE(m.entryLines(fifth, u"zrobione"_s, u"odwołane"_s), u"Kupić farbę\nZadzwonić do ekipy"_s);
        QCOMPARE(m.entryLines({QVariantMap{{u"time"_s, u"09:30"_s}, {u"title"_s, u"Żółw"_s}, {u"closed"_s, true},
                                           {u"status"_s, u"cancelled"_s}}},
                              u"zrobione"_s, u"odwołane"_s),
                 u"09:30, Żółw, odwołane"_s);
        m.setMode(u"week"_s);
        QVERIFY(m.weekLoads().isEmpty());
    }

    void monthRowHeights_data()
    {
        QTest::addColumn<QList<int>>("loads");
        QTest::addColumn<qreal>("total");
        QTest::addColumn<QList<qreal>>("heights");
        // (minRow 56, header 36, 35 per entry.)
        QTest::newRow("all fit an equal row") << QList<int>{0, 1, 2, 0, 1, 0} << 744.0
                                              << QList<qreal>{124, 124, 124, 124, 124, 124};
        QTest::newRow("two busy weeks grow over the empty ones")
                << QList<int>{5, 4, 1, 0, 0, 1} << 744.0 << QList<qreal>{228, 193, 88, 73, 73, 89};
        QTest::newRow("busy weeks share what the empty ones leave")
                << QList<int>{9, 9, 0, 0, 0, 0} << 600.0 << QList<qreal>{188, 188, 56, 56, 56, 56};
        QTest::newRow("every week busy: equal") << QList<int>{9, 9, 9, 9, 9, 9} << 600.0
                                                << QList<qreal>{100, 100, 100, 100, 100, 100};
        QTest::newRow("no weeks") << QList<int>{} << 600.0 << QList<qreal>{};
        QTest::newRow("no room") << QList<int>{1, 2} << 0.0 << QList<qreal>{};
    }
    void monthRowHeights()
    {
        QFETCH(QList<int>, loads);
        QFETCH(qreal, total);
        QFETCH(QList<qreal>, heights);
        const QList<qreal> got = CalendarModel::rowHeightsFor(loads, total, 56, 36, 35);
        QCOMPARE(got.size(), total > 0 ? loads.size() : 0);
        qreal sum = 0;
        for (const qreal h : got) {
            QCOMPARE(h, std::round(h));
            sum += h;
        }
        if (!got.isEmpty())
            QCOMPARE(sum, total);
        if (!heights.isEmpty())
            QCOMPARE(got, heights);
        // Max-min fair: a week that needs less than its share gets what it needs (at least the
        // smallest row); the busier ones share the rest, none under the smallest row.
        for (qsizetype i = 0; i < got.size(); ++i) {
            const qreal need = std::max<qreal>(56, 36 + 35 * loads.at(i));
            QVERIFY2(got.at(i) >= std::min(need, total / qreal(got.size())) - 1,
                     qPrintable(u"row %1: %2 px for a need of %3"_s.arg(i).arg(got.at(i)).arg(need)));
        }
    }

    void agendaMode()
    {
        auto index = makeIndex({
                {u"Dom.md"_s, u"- [ ] A 📅 2026-10-13\n- [ ] B 📅 2026-10-20\n- [ ] C 📅 2026-11-20\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());
        m.setMode(u"agenda"_s);
        QCOMPARE(m.rangeStart(), u"2026-10-12"_s);
        QCOMPARE(m.rangeEnd(), u"2026-11-08"_s);
        // Days with entries, plus today (even when empty).
        QCOMPARE(m.rowCount(), 3);
        QCOMPARE(role(m, 0, CalendarModel::DateRole).toString(), u"2026-10-13"_s);
        QCOMPARE(role(m, 1, CalendarModel::DateRole).toString(), u"2026-10-15"_s);
        QCOMPARE(role(m, 1, CalendarModel::ItemCountRole).toInt(), 0);
        QCOMPARE(role(m, 2, CalendarModel::DateRole).toString(), u"2026-10-20"_s);
        m.next();
        QCOMPARE(m.rangeStart(), u"2026-11-09"_s);
        QCOMPARE(m.rowCount(), 1); // only the 20th of November; today is outside
        QCOMPARE(m.title(), u"9 listopada – 6 grudnia 2026"_s);
    }

    void agendaKeepsItsRange()
    {
        // A day picked in the agenda's list moves only the selection: the four weeks stay (they
        // started at the anchor's week once); next() / previous() go on from them.
        auto index = makeIndex({
                {u"Dom.md"_s, u"- [ ] A 📅 2026-10-13\n- [ ] B 📅 2026-10-28\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());
        m.setMode(u"agenda"_s);
        QCOMPARE(m.rangeStart(), u"2026-10-12"_s);
        QSignalSpy reset(&m, &QAbstractItemModel::modelReset);
        QSignalSpy changed(&m, &QAbstractItemModel::dataChanged);
        m.setAnchorDate(u"2026-10-28"_s); // a day of the third week
        QCOMPARE(m.rangeStart(), u"2026-10-12"_s);
        QCOMPARE(m.rangeEnd(), u"2026-11-08"_s);
        QCOMPARE(reset.count(), 0);
        QCOMPARE(changed.count(), 2); // the old and the new selected day
        QCOMPARE(m.rowCount(), 3);
        QVERIFY(!role(m, 1, CalendarModel::IsSelectedRole).toBool()); // today
        QVERIFY(role(m, 2, CalendarModel::IsSelectedRole).toBool());
        // An index change rebuilds the same weeks.
        m.refresh();
        QCOMPARE(m.rangeStart(), u"2026-10-12"_s);
        QCOMPARE(m.anchorDate(), u"2026-10-28"_s);
        // The next four weeks start right after these, on the anchor's weekday of their first week.
        m.next();
        QCOMPARE(m.rangeStart(), u"2026-11-09"_s);
        QCOMPARE(m.anchorDate(), u"2026-11-11"_s);
        m.previous();
        QCOMPARE(m.rangeStart(), u"2026-10-12"_s);
        QCOMPARE(m.anchorDate(), u"2026-10-14"_s);
        // A day outside them starts them at its week; another mode forgets them.
        m.setAnchorDate(u"2026-11-20"_s);
        QCOMPARE(m.rangeStart(), u"2026-11-16"_s);
        m.setAnchorDate(u"2026-12-02"_s);
        QCOMPARE(m.rangeStart(), u"2026-11-16"_s);
        m.setMode(u"week"_s);
        m.setMode(u"agenda"_s);
        QCOMPARE(m.rangeStart(), u"2026-11-30"_s);
        // Weeks starting on Sunday: the days shown start on a Sunday again.
        m.setWeekStart(7);
        QCOMPARE(m.rangeStart(), u"2026-11-29"_s);

        // An anchor that follows today (none chosen) starts them at today's week, also when a new
        // week begins at midnight.
        CalendarModel live;
        live.setToday(u"2026-10-18"_s); // a Sunday
        live.setWeekStart(1);
        live.setVaultIndex(index.get());
        live.setMode(u"agenda"_s);
        QCOMPARE(live.rangeStart(), u"2026-10-12"_s);
        live.setToday(u"2026-10-19"_s);
        QCOMPARE(live.rangeStart(), u"2026-10-19"_s);
    }

    void navigation()
    {
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setAnchorDate(u"2026-01-31"_s);
        m.next();
        QCOMPARE(m.anchorDate(), u"2026-02-28"_s); // clamped to the month's length
        m.previous();
        QCOMPARE(m.anchorDate(), u"2026-01-28"_s);
        m.goToday();
        QCOMPARE(m.anchorDate(), u"2026-10-15"_s);
        m.setMode(u"week"_s);
        m.next();
        QCOMPARE(m.anchorDate(), u"2026-10-22"_s);
        QVERIFY(!m.showingToday());
        m.moveAnchor(-8);
        QCOMPARE(m.anchorDate(), u"2026-10-14"_s);
        m.setAnchorDate(u"not a date"_s);
        QCOMPARE(m.anchorDate(), u"2026-10-14"_s);
    }

    void selectionInsideRangeDoesNotReset()
    {
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        QSignalSpy resets(&m, &QAbstractItemModel::modelReset);
        QSignalSpy changes(&m, &QAbstractItemModel::dataChanged);
        m.setAnchorDate(u"2026-10-20"_s);
        QCOMPARE(resets.count(), 0);
        QCOMPARE(changes.count(), 2); // the old and the new selected day
        QVERIFY(role(m, m.rowForDate(u"2026-10-20"_s), CalendarModel::IsSelectedRole).toBool());
        QVERIFY(!role(m, m.rowForDate(u"2026-10-15"_s), CalendarModel::IsSelectedRole).toBool());
        // Another month: a new range.
        m.setAnchorDate(u"2026-11-20"_s);
        QCOMPARE(resets.count(), 1);
        QCOMPARE(m.title(), u"Listopad 2026"_s);
    }

    void indexChangesUpdateRows()
    {
        auto index = makeIndex({{u"Dom.md"_s, u"- [ ] A 📅 2026-10-16\n"_s}});
        CalendarModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 1);
        QSignalSpy resets(&m, &QAbstractItemModel::modelReset);
        QSignalSpy changes(&m, &QAbstractItemModel::dataChanged);
        index->update(u"Dom.md"_s, u"- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-16\n"_s);
        QTRY_COMPARE(itemsOn(m, u"2026-10-16"_s).size(), 2);
        QCOMPARE(resets.count(), 0);
        QVERIFY(changes.count() >= 1);
        // The index goes away (vault closed): empty days, no crash.
        index.reset();
        m.refresh();
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 0);
        QCOMPARE(m.rowCount(), 42);
    }

    void recurringEntries()
    {
        auto index = makeIndex({
                {u"Dom.md"_s,
                 u"- [ ] Wynieść śmieci 🔁 every week on Monday 📅 2026-10-05\n"
                 u"- Czynsz ⏰ 2026-10-01 08:00 🔁 co miesiąc\n"
                 u"- [x] Zrobione cykliczne 🔁 every day 📅 2026-10-12 ✅ 2026-10-12\n"_s},
        });
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());
        // Weekly: 5, 12, 19, 26 October and 2 November are in the grid.
        for (const QString &d : {u"2026-10-05"_s, u"2026-10-12"_s, u"2026-10-19"_s, u"2026-10-26"_s, u"2026-11-02"_s}) {
            const QVariantList items = itemsOn(m, d);
            QVERIFY2(!items.isEmpty(), qPrintable(d));
            QVERIFY(items.first().toMap().value(u"recurring"_s).toBool());
        }
        // Each entry names the token as written; the series' other dates are occurrences of it.
        QCOMPARE(itemsOn(m, u"2026-10-05"_s).first().toMap().value(u"spec"_s).toString(), u"2026-10-05"_s);
        QVERIFY(!itemsOn(m, u"2026-10-05"_s).first().toMap().value(u"occurrence"_s).toBool());
        QCOMPARE(itemsOn(m, u"2026-10-12"_s).first().toMap().value(u"spec"_s).toString(), u"2026-10-05"_s);
        QVERIFY(itemsOn(m, u"2026-10-12"_s).first().toMap().value(u"occurrence"_s).toBool());
        QCOMPARE(itemsOn(m, u"2026-11-01"_s).first().toMap().value(u"spec"_s).toString(), u"2026-10-01 08:00"_s);
        QVERIFY(itemsOn(m, u"2026-11-01"_s).first().toMap().value(u"occurrence"_s).toBool());
        // Only the written (current) instance is overdue, not the virtual 12 October one.
        QCOMPARE(kindsOf(itemsOn(m, u"2026-10-05"_s)), QStringList{u"overdue"_s});
        QCOMPARE(kindsOf(itemsOn(m, u"2026-10-12"_s)).first(), u"due"_s);
        QCOMPARE(m.overdueCount(), 1);
        // Monthly reminder with a Polish rule: 1 October and 1 November.
        QCOMPARE(kindsOf(itemsOn(m, u"2026-10-01"_s)), QStringList{u"reminder"_s});
        QCOMPARE(kindsOf(itemsOn(m, u"2026-11-01"_s)), QStringList{u"reminder"_s});
        // A done recurring task is not expanded: nothing on the 13th.
        QVERIFY(itemsOn(m, u"2026-10-13"_s).isEmpty());
    }

    void dstMonths_data()
    {
        QTest::addColumn<QString>("anchor");
        QTest::addColumn<QString>("dstDay");
        QTest::newRow("spring forward") << u"2026-03-10"_s << u"2026-03-29"_s;
        QTest::newRow("fall back") << u"2026-10-10"_s << u"2026-10-25"_s;
    }

    void dstMonths()
    {
        QFETCH(QString, anchor);
        QFETCH(QString, dstDay);
        // 02:30 does not exist on the spring day and exists twice on the autumn day: a wall-clock
        // reminder still shows once, on its day, at its written time.
        auto index = makeIndex({
                {u"Zegar.md"_s, u"- Nocna zmiana ⏰ %1 02:30\n- [ ] Termin 📅 %1\n"_s.arg(dstDay)},
        });
        CalendarModel m;
        m.setToday(anchor);
        m.setWeekStart(1);
        m.setVaultIndex(index.get());
        QCOMPARE(m.rowCount(), 42);
        QDate expected = QDate::fromString(m.rangeStart(), Qt::ISODate);
        for (int row = 0; row < m.rowCount(); ++row) {
            QCOMPARE(role(m, row, CalendarModel::DateRole).toString(), expected.toString(Qt::ISODate));
            expected = expected.addDays(1);
        }
        const QVariantList items = itemsOn(m, dstDay);
        QCOMPARE(items.size(), 2);
        QCOMPARE(items.first().toMap().value(u"time"_s).toString(), u"02:30"_s);
        QCOMPARE(items.first().toMap().value(u"minutes"_s).toInt(), 150);
        // Week mode around the change: 7 days, Monday to Sunday.
        m.setMode(u"week"_s);
        m.setAnchorDate(dstDay);
        QCOMPARE(m.rowCount(), 7);
        QCOMPARE(role(m, 6, CalendarModel::DateRole).toString(), dstDay); // both changes are on a Sunday
    }

    void emptyIndexAndNoIndex()
    {
        CalendarModel none;
        QCOMPARE(none.rowCount(), 42);
        QCOMPARE(none.overdueCount(), 0);
        auto index = makeIndex({});
        CalendarModel m;
        m.setVaultIndex(index.get());
        QCOMPARE(m.itemCount(), 0);
        m.setMode(u"agenda"_s);
        QCOMPARE(m.rowCount(), 1); // today only
    }

    void unpinnedAnchorFollowsToday()
    {
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        QSignalSpy anchor(&m, &CalendarModel::anchorDateChanged);
        m.setToday(u"2026-10-14"_s);
        QCOMPARE(anchor.count(), 1);
        QCOMPARE(m.anchorDate(), u"2026-10-14"_s);
        // A chosen day stays.
        m.setAnchorDate(u"2026-10-20"_s);
        anchor.clear();
        m.setToday(u"2026-10-13"_s);
        QCOMPARE(anchor.count(), 0);
        QCOMPARE(m.anchorDate(), u"2026-10-20"_s);
    }

    void clockWhenTodayIsEmpty()
    {
        CalendarModel m;
        m.setClock([] { return QDate(2030, 5, 20); });
        QCOMPARE(m.anchorDate(), u"2030-05-20"_s);
        QCOMPARE(m.title(), u"Maj 2030"_s);
    }

    void createdFromQmlRebuildsOnce()
    {
        // QML sets vaultIndex, mode, today, weekStart and locale one after another while it
        // creates the model: no rows meanwhile, one rebuild when the component is complete, the
        // same days as a model given the same properties directly.
        auto index = makeIndex(
                {{u"journals/2026-10-15.md"_s, u"- [ ] Zadanie 📅 2026-10-16\n- Spotkanie ⏰ 2026-10-17 10:00\n"_s},
                 {u"Projekt.md"_s, u"- [ ] Zaległe 📅 2026-10-01\n- [ ] Co tydzień 📅 2026-10-05 🔁 every week\n"_s}});
        for (const QString &mode : {u"month"_s, u"week"_s, u"agenda"_s}) {
            CalendarModel direct;
            direct.setToday(u"2026-10-15"_s);
            direct.setWeekStart(7);
            direct.setMode(mode);
            direct.setVaultIndex(index.get());

            CalendarModel m;
            QSignalSpy items(&m, &CalendarModel::itemsChanged);
            m.classBegin();
            QCOMPARE(m.rowCount(), 0);
            m.setVaultIndex(index.get());
            m.setMode(mode);
            m.setToday(u"2026-10-15"_s);
            m.setWeekStart(7);
            m.setLocale(u"pl"_s);
            QCOMPARE(items.count(), 0);
            QCOMPARE(m.rowCount(), 0);
            m.componentComplete();
            QCOMPARE(items.count(), 1);
            QCOMPARE(m.rowCount(), direct.rowCount());
            QCOMPARE(m.rangeStart(), direct.rangeStart());
            QCOMPARE(m.rangeEnd(), direct.rangeEnd());
            QCOMPARE(m.overdue(), direct.overdue());
            for (int r = 0; r < m.rowCount(); ++r) {
                QCOMPARE(role(m, r, CalendarModel::DateRole), role(direct, r, CalendarModel::DateRole));
                QCOMPARE(role(m, r, CalendarModel::ItemsRole), role(direct, r, CalendarModel::ItemsRole));
                QCOMPARE(role(m, r, CalendarModel::KindsRole), role(direct, r, CalendarModel::KindsRole));
            }
            // Afterwards every change rebuilds at once.
            m.setWeekStart(1);
            QCOMPARE(items.count(), 2);
        }
        // Nothing set: the default month comes back when the component is complete.
        CalendarModel plain;
        plain.classBegin();
        QCOMPARE(plain.rowCount(), 0);
        plain.componentComplete();
        QCOMPARE(plain.rowCount(), 42);
    }

    void manyEntries()
    {
        // Two years of daily notes and thousands of tasks (some recurring every day, reminders):
        // the month, week and agenda build quickly, the counts add up, and a refresh after an
        // edit (the index changes while the user types elsewhere) stays cheap.
        brulion::planning::test::Files files;
        const QDate today(2026, 10, 15);
        for (int d = 0; d < 730; ++d)
            files.append({u"journals/%1.md"_s.arg(today.addDays(-d).toString(Qt::ISODate)), u"- dzień %1\n"_s.arg(d)});
        int recurring = 0;
        for (int p = 0; p < 300; ++p) {
            QString content;
            for (int t = 0; t < 15; ++t) {
                const QDate due = QDate(2026, 9, 1).addDays((p * 15 + t) % 120);
                QString line = u"- [ ] Zadanie %1 na stronie %2 📅 %3"_s.arg(t).arg(p).arg(due.toString(Qt::ISODate));
                if (t == 7 && p % 4 == 0) {
                    line += u" 🔁 every day"_s;
                    if (due <= today)
                        ++recurring; // a series from its due date on
                }
                if (t == 3)
                    line += u" ⏰ %1 09:30"_s.arg(due.toString(Qt::ISODate));
                content += line + u'\n';
            }
            files.append({u"Strony/Strona %1.md"_s.arg(p), content});
        }
        auto index = makeIndex(files);
        CalendarModel m;
        m.setToday(today.toString(Qt::ISODate));
        brulion::test::CpuTimer t; // the model works on this thread: a stall of the runner does not count
        t.start();
        m.setVaultIndex(index.get());
        const qint64 month = t.elapsed();
        QCOMPARE(m.rowCount(), 42);
        QVERIFY(m.overdueCount() > 1000);
        QCOMPARE(m.overdue().size(), CalendarModel::MaxOverdue);
        // Every day of the grid has its journal (up to today) and the daily series.
        const int todayRow = m.rowForDate(today.toString(Qt::ISODate));
        QVERIFY(todayRow >= 0);
        QVERIFY(role(m, todayRow, CalendarModel::HasJournalRole).toBool());
        int seriesToday = 0;
        for (const QVariant &v : role(m, todayRow, CalendarModel::ItemsRole).toList())
            seriesToday += v.toMap().value(u"recurring"_s).toBool() ? 1 : 0;
        QCOMPARE(seriesToday, recurring);

        t.restart();
        index->update(u"Strony/Strona 1.md"_s, u"- [ ] Nowe zadanie 📅 2026-10-16\n"_s);
        m.refresh();
        const qint64 again = t.elapsed();

        t.restart();
        m.setMode(u"week"_s);
        const qint64 week = t.elapsed();
        QCOMPARE(m.rowCount(), 7);
        t.restart();
        m.setMode(u"agenda"_s);
        const qint64 agenda = t.elapsed();
        QCOMPARE(m.rowCount(), 28);
        t.restart();
        const QVariantMap marks = m.marks(u"2026-01-01"_s, u"2026-12-31"_s);
        const qint64 marksMs = t.elapsed();
        QVERIFY(marks.size() > 300);
        qInfo("4500 tasks + 730 journals: month %lld ms, refresh %lld ms, week %lld ms, agenda %lld ms, year marks %lld ms",
              static_cast<long long>(month), static_cast<long long>(again), static_cast<long long>(week),
              static_cast<long long>(agenda), static_cast<long long>(marksMs));
        QVERIFY2(again < 1000 * BRULION_TEST_SLOWDOWN, "a refresh of the month takes far too long");
    }

    // The overdue list, now a query kept across index changes, equals the scan of every task it
    // replaced; the range's entries equal calendarItems() — after every random edit.
    void overdueListMatchesTheTaskScan_data()
    {
        QTest::addColumn<quint32>("seed");
        for (const quint32 seed : {5u, 77u, 2026u})
            QTest::newRow(qPrintable(u"seed %1"_s.arg(seed))) << seed;
    }
    void overdueListMatchesTheTaskScan()
    {
        QFETCH(quint32, seed);
        QRandomGenerator rng(seed);
        const QStringList paths = {u"journals/2026-10-14.md"_s, u"Dom.md"_s, u"Ż.md"_s, u"żółw.md"_s, u"x/Ala.md"_s};
        auto index = makeIndex({});
        CalendarModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setMode(u"month"_s);
        m.setVaultIndex(index.get());
        QHash<QString, QString> files;
        for (int step = 0; step < 60; ++step) {
            const QString path = paths[rng.bounded(int(paths.size()))];
            if (rng.bounded(100) < 80) {
                QString content;
                for (int n = 1 + rng.bounded(4); n > 0; --n)
                    content += RandomLines[rng.bounded(int(RandomLines.size()))] + u'\n';
                files.insert(path, content);
                index->update(path, content);
            } else {
                files.remove(path);
                index->remove(path);
            }
            m.refresh();
            int count = 0;
            const QStringList scan = overdueByScan(*index, QDate(2026, 10, 15), &count);
            const QByteArray ctx = u"step %1"_s.arg(step).toUtf8();
            QVERIFY2(overdueOf(m) == scan, ctx.constData());
            QCOMPARE(m.overdueCount(), count);
            // A model built afresh shows the same days.
            CalendarModel fresh;
            fresh.setToday(u"2026-10-15"_s);
            fresh.setMode(u"month"_s);
            fresh.setVaultIndex(index.get());
            QVERIFY2(entriesOf(m) == entriesOf(fresh), ctx.constData());
            QCOMPARE(overdueOf(fresh), scan);
        }
        // More than MaxOverdue: the first ones, and the full count.
        QString many;
        for (int i = 0; i < CalendarModel::MaxOverdue + 15; ++i)
            many += u"- [ ] stare %1 📅 2026-10-%2\n"_s.arg(i).arg(1 + i % 14, 2, 10, QChar(u'0'));
        index->update(u"Wiele.md"_s, many);
        m.refresh();
        int count = 0;
        QCOMPARE(overdueOf(m), overdueByScan(*index, QDate(2026, 10, 15), &count));
        QCOMPARE(m.overdueCount(), count);
        QCOMPARE(m.overdue().size(), CalendarModel::MaxOverdue);
    }

    // A hidden calendar (CalendarView kept by ShellRouteView) computes nothing after index
    // changes: it only goes stale, and is computed when active again.
    void inactiveCalendarGoesStale()
    {
        auto index = makeIndex({{u"Dom.md"_s, u"- [ ] A 📅 2026-10-16\n"_s}});
        CalendarModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setActive(false);
        m.setVaultIndex(index.get()); // the first fill
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 1);
        const int built = m.rebuildCount();
        edit(*index, [&] { index->update(u"Dom.md"_s, u"- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-16\n"_s); });
        QCOMPARE(m.rebuildCount(), built);
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 1);
        QVERIFY(m.isStale());
        QSignalSpy activeChanged(&m, &CalendarModel::activeChanged);
        m.setActive(true);
        QCOMPARE(activeChanged.size(), 1);
        QVERIFY(!m.isStale());
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 2);
        // A debounced change on its way when the view is hidden waits for it.
        m.setRefreshDelay(120);
        edit(*index, [&] { index->update(u"Dom.md"_s, u"- [ ] A 📅 2026-10-17\n"_s); });
        m.setActive(false);
        QTest::qWait(250);
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 2);
        m.setActive(true);
        QCOMPARE(itemsOn(m, u"2026-10-16"_s).size(), 0);
        QCOMPARE(itemsOn(m, u"2026-10-17"_s).size(), 1);
        // The model's own properties are computed while inactive (the view's navigation).
        m.setActive(false);
        m.next();
        QCOMPARE(m.rangeStart(), u"2026-10-26"_s);
    }

    // An autosave of a note without calendar entries (no journal date, task dates or reminders,
    // before and after) computes nothing; an edit that keeps a day's entries signals nothing; a
    // date moved signals only its two days.
    void editsWithoutDatesComputeNothing()
    {
        auto index = makeIndex({{u"Dom.md"_s, u"- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-20\n"_s},
                                {u"Notatka.md"_s, u"- zwykły tekst o żółwiu\n"_s},
                                {u"journals/2026-10-15.md"_s, u"- dziś\n"_s}});
        CalendarModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QSignalSpy resets(&m, &QAbstractItemModel::modelReset);
        QSignalSpy changes(&m, &QAbstractItemModel::dataChanged);
        QSignalSpy items(&m, &CalendarModel::itemsChanged);
        QSignalSpy range(&m, &CalendarModel::rangeChanged);
        const int built = m.rebuildCount();
        const int revision = m.revision();
        edit(*index, [&] { index->update(u"Notatka.md"_s, u"- zwykły tekst o żółwiu, zmieniony\n- [[Dom]]\n"_s); });
        QCOMPARE(m.rebuildCount(), built);
        // A daily note of the range: computed again, but its day shows the same.
        edit(*index, [&] { index->update(u"journals/2026-10-15.md"_s, u"- dziś, więcej tekstu\n"_s); });
        QCOMPARE(m.rebuildCount(), built + 1);
        for (const QSignalSpy *spy : {&resets, &changes, &items, &range})
            QCOMPARE(spy->count(), 0);
        QCOMPARE(m.revision(), revision);
        // B moves to the next day: those two days.
        edit(*index, [&] { index->update(u"Dom.md"_s, u"- [ ] A 📅 2026-10-16\n- [ ] B 📅 2026-10-21\n"_s); });
        QCOMPARE(resets.count(), 0);
        QStringList days;
        for (const QList<QVariant> &args : std::as_const(changes)) {
            for (int r = args.at(0).toModelIndex().row(); r <= args.at(1).toModelIndex().row(); ++r)
                days << role(m, r, CalendarModel::DateRole).toString();
        }
        QCOMPARE(days, (QStringList{u"2026-10-20"_s, u"2026-10-21"_s}));
        QCOMPARE(items.count(), 1);
        QCOMPARE(range.count(), 0);
        QCOMPARE(m.revision(), revision + 1);
        // A note without entries gets one: computed.
        edit(*index, [&] { index->update(u"Notatka.md"_s, u"- zwykły tekst ⏰ 2026-10-22 10:00\n"_s); });
        QCOMPARE(itemsOn(m, u"2026-10-22"_s).size(), 1);
        // … and loses it again.
        edit(*index, [&] { index->update(u"Notatka.md"_s, u"- zwykły tekst\n"_s); });
        QCOMPARE(itemsOn(m, u"2026-10-22"_s).size(), 0);
    }

    // Kept across random edits through the index's signal (notes without entries skipped, only
    // changed days signalled), the days equal a model built afresh, and a view that reads only the
    // days the model signals shows what the model holds.
    void signalledDaysMatchAFreshModel_data()
    {
        QTest::addColumn<quint32>("seed");
        QTest::addColumn<QString>("mode");
        QTest::newRow("month") << 13u << u"month"_s;
        QTest::newRow("week") << 31u << u"week"_s;
        QTest::newRow("agenda") << 2026u << u"agenda"_s;
    }
    void signalledDaysMatchAFreshModel()
    {
        QFETCH(quint32, seed);
        QFETCH(QString, mode);
        QRandomGenerator rng(seed);
        const QStringList paths = {
                u"journals/2026-10-14.md"_s, u"Dom.md"_s, u"Ż.md"_s, u"żółw.md"_s, u"x/Ala.md"_s, u"Notatka.md"_s};
        const QStringList plainLines = {u"- zwykła notatka o żółwiu"_s, u"- link do [[Dom]]"_s, u"Akapit bez dat."_s,
                                        u"- [ ] zadanie bez daty"_s};
        auto index = makeIndex({});
        CalendarModel m;
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setMode(mode);
        m.setVaultIndex(index.get());
        const auto dayText = [&m](int r) {
            QStringList keys;
            for (const QVariant &v : role(m, r, CalendarModel::ItemsRole).toList())
                keys << v.toMap().value(u"key"_s).toString() + u'=' + v.toMap().value(u"title"_s).toString() + u'/'
                                + v.toMap().value(u"variant"_s).toString();
            return role(m, r, CalendarModel::DateRole).toString() + u' '
                   + role(m, r, CalendarModel::JournalPathRole).toString() + u' '
                   + role(m, r, CalendarModel::KindsRole).toStringList().join(u',') + u": "_s + keys.join(u", "_s);
        };
        brulion::planning::test::ModelMirror mirror(&m, dayText);
        int skipped = 0;
        for (int step = 0; step < 80; ++step) {
            const QString path = paths[rng.bounded(int(paths.size()))];
            const int built = m.rebuildCount();
            const int revision = m.revision();
            QSignalSpy items(&m, &CalendarModel::itemsChanged);
            edit(*index, [&] {
                if (rng.bounded(100) < 85) {
                    const bool plain = rng.bounded(3) == 0;
                    const QStringList &lines = plain ? plainLines : RandomLines;
                    QString content;
                    for (int n = 1 + rng.bounded(4); n > 0; --n)
                        content += lines[rng.bounded(int(lines.size()))] + u'\n';
                    index->update(path, content);
                } else {
                    index->remove(path);
                }
            });
            if (m.rebuildCount() == built)
                ++skipped;
            const QByteArray ctx = u"step %1"_s.arg(step).toUtf8();
            QVERIFY2(mirror.rows == mirror.current(), ctx.constData());
            QCOMPARE(m.revision() - revision, int(items.count()));
            CalendarModel fresh;
            fresh.setToday(u"2026-10-15"_s);
            fresh.setMode(mode);
            fresh.setVaultIndex(index.get());
            QVERIFY2(entriesOf(m) == entriesOf(fresh), ctx.constData());
            QVERIFY2(overdueOf(m) == overdueOf(fresh), ctx.constData());
            QCOMPARE(m.overdueCount(), fresh.overdueCount());
            QCOMPARE(m.itemCount(), fresh.itemCount());
            QCOMPARE(m.maxAllDay(), fresh.maxAllDay());
            QCOMPARE(m.firstHour(), fresh.firstHour());
            QCOMPARE(m.lastHour(), fresh.lastHour());
        }
        QVERIFY2(skipped >= 5, qPrintable(QString::number(skipped)));
    }

    void cachedRangeMatchesCalendarItems()
    {
        auto index = makeIndex({{u"journals/2026-10-15.md"_s, u"- [ ] Dziś 📅 2026-10-15 ⏰ 2026-10-15 09:00\n"_s},
                                {u"Dom.md"_s, u"- [ ] Remont 📅 2026-10-20\n- Wizyta ⏰ 2026-10-22 18:00\n"_s}});
        // Caches shared with another model (as the widgets keep them across snapshots).
        auto calendar = std::make_shared<brulion::CalendarCache>();
        auto overdue = std::make_shared<brulion::planning::OverdueCache>();
        CalendarModel m;
        m.setCaches(calendar, overdue);
        m.setRefreshDelay(0);
        m.setToday(u"2026-10-15"_s);
        m.setVaultIndex(index.get());
        QVERIFY(calendar->lastSync().full);
        // (A task's reminder on the day of its date is one entry with it: taskReminderSameDay().)
        const auto expected = [&](const CalendarModel &model) {
            const QList<brulion::CalendarItem> items =
                    brulion::calendarItems(*index, QDate::fromString(model.rangeStart(), Qt::ISODate),
                                           QDate::fromString(model.rangeEnd(), Qt::ISODate));
            QStringList out;
            for (const brulion::CalendarItem &item : items) {
                const bool merged = item.kind == brulion::CalendarItem::Reminder && item.status
                                    && std::ranges::any_of(items, [&item](const brulion::CalendarItem &other) {
                                           return other.kind == brulion::CalendarItem::Due && other.date == item.date
                                                  && other.title == item.title;
                                       });
                if (item.kind != brulion::CalendarItem::Journal && !merged)
                    out << item.date.toString(Qt::ISODate) + u' ' + item.title;
            }
            return out;
        };
        const auto shown = [](const CalendarModel &model) {
            QStringList out;
            for (int r = 0; r < model.rowCount(); ++r) {
                for (const QVariant &v : role(model, r, CalendarModel::ItemsRole).toList())
                    out << role(model, r, CalendarModel::DateRole).toString() + u' '
                                    + v.toMap().value(u"title"_s).toString();
            }
            return out;
        };
        QCOMPARE(shown(m), expected(m));
        index->update(
                u"Dom.md"_s,
                u"- [ ] Remont kuchni 📅 2026-10-21\n- Wizyta ⏰ 2026-10-22 18:00\n- [ ] Stare 📅 2026-10-01\n"_s);
        QTRY_COMPARE(shown(m), expected(m));
        QVERIFY(!calendar->lastSync().full);
        QCOMPARE(calendar->lastSync().changed, QList<QString>{u"Dom.md"_s});
        QCOMPARE(m.overdueCount(), 1);
        QVERIFY(!overdue->lastSync().full);
        // Another month: the range's entries again.
        m.next();
        QVERIFY(calendar->lastSync().full);
        QCOMPARE(shown(m), expected(m));
        QVERIFY(shown(m).isEmpty() || !shown(m).first().startsWith(u"2026-10-15"_s));
    }

    void eventsOfOtherCalendars()
    {
        // Events of subscriptions and CalDAV calendars (an EventSource) among the notes' entries:
        // timed ones by their time, all-day ones last, a multi-day one on every day it covers.
        struct Source : EventSource {
            QList<ExternalEvent> events;
            QList<ExternalEvent> eventsBetween(QDate from, QDate to) const override
            {
                QList<ExternalEvent> out;
                for (const ExternalEvent &e : events) {
                    if (e.date >= from && e.date <= to)
                        out.append(e);
                }
                return out;
            }
            void changed() { Q_EMIT eventsChanged(); }
        };
        Source source;
        const auto event = [](const QString &key, QDate day, QDate first, QDate last, QTime start, QTime end) {
            ExternalEvent e;
            e.key = key;
            e.calendarId = u"c-1"_s;
            e.calendarName = u"Praca"_s;
            e.color = u"#1e88e5"_s;
            e.title = u"Spotkanie zespołu — "_s + key;
            e.location = u"Sala Wisła"_s;
            e.date = day;
            e.firstDay = first;
            e.lastDay = last;
            e.start = start;
            e.end = end;
            e.allDay = !start.isValid();
            return e;
        };
        const QDate d(2026, 10, 15);
        source.events = {event(u"rano"_s, d, d, d, QTime(9, 0), QTime(10, 30)),
                         event(u"wyjazd"_s, d, d, d.addDays(2), QTime(), QTime()),
                         event(u"wyjazd"_s, d.addDays(1), d, d.addDays(2), QTime(), QTime()),
                         event(u"wieczór"_s, d, d, d.addDays(1), QTime(22, 0), QTime(1, 0)),
                         event(u"wieczór"_s, d.addDays(1), d, d.addDays(1), QTime(22, 0), QTime(1, 0))};
        auto index = makeIndex({{u"journals/2026-10-15.md"_s, u"- [ ] Zadanie 📅 2026-10-15 12:00\n"_s}});
        CalendarModel m;
        m.setToday(u"2026-10-15"_s);
        m.setWeekStart(1);
        m.setRefreshDelay(0);
        m.setVaultIndex(index.get());
        m.setEventsObject(&source);
        QCOMPARE(m.eventsObject(), &source);
        const QVariantList items = role(m, m.rowForDate(u"2026-10-15"_s), CalendarModel::ItemsRole).toList();
        QStringList order;
        for (const QVariant &v : items)
            order.append(v.toMap().value(u"kind"_s).toString() + u':' + v.toMap().value(u"time"_s).toString());
        QCOMPARE(order, (QStringList{u"event:09:00"_s, u"due:12:00"_s, u"event:22:00"_s, u"event:"_s}));
        const QVariantMap first = items.first().toMap();
        QCOMPARE(first.value(u"variant"_s).toString(), u"event"_s);
        QCOMPARE(first.value(u"color"_s).toString(), u"#1e88e5"_s);
        QCOMPARE(first.value(u"endTime"_s).toString(), u"10:30"_s);
        QCOMPARE(first.value(u"endMinutes"_s).toInt(), 10 * 60 + 30);
        QCOMPARE(first.value(u"calendarName"_s).toString(), u"Praca"_s);
        QCOMPARE(first.value(u"eventKey"_s).toString(), u"rano"_s);
        QCOMPARE(first.value(u"path"_s).toString(), QString());
        QVERIFY(!first.value(u"isTask"_s).toBool());
        // The evening event goes on past midnight: no end on its first day, continued the next.
        QCOMPARE(items.at(2).toMap().value(u"endTime"_s).toString(), QString());
        const QVariantList next = role(m, m.rowForDate(u"2026-10-16"_s), CalendarModel::ItemsRole).toList();
        QCOMPARE(next.size(), 2);
        QVERIFY(next.at(0).toMap().value(u"continued"_s).toBool());
        QVERIFY(next.at(0).toMap().value(u"multiDay"_s).toBool());
        QVERIFY(role(m, m.rowForDate(u"2026-10-15"_s), CalendarModel::KindsRole).toStringList().contains(u"event"_s));
        QVERIFY(role(m, m.rowForDate(u"2026-10-16"_s), CalendarModel::OpenKindsRole).toStringList().contains(u"event"_s));
        // The day panel lists them too, the journal first.
        const QVariantList day = m.dayEntries(u"2026-10-15"_s);
        QCOMPARE(day.size(), 4);
        // A change of the events (a refresh, a calendar hidden) rebuilds without an index change.
        const int revision = m.revision();
        source.events.clear();
        source.changed();
        QTRY_VERIFY(m.revision() > revision);
        QCOMPARE(role(m, m.rowForDate(u"2026-10-15"_s), CalendarModel::ItemsRole).toList().size(), 1);
        m.setEventsObject(nullptr);
        QCOMPARE(m.eventsObject(), nullptr);
    }
};

QTEST_MAIN(TestCalendarModel)
#include "tst_planning_calendar.moc"
