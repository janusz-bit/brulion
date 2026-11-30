// The margin's ticks (BlockListModel role `marginTicks`, blockmargin.h; DESIGN.md "The margin"):
// which block states give a tick — an open task overdue, a reminder or alarm not done (one past, a
// recurring one's next time), never in code or on a done task —, their labels and descriptions in
// the page's language, the links a click on them opens (the same as their chips'), and the role
// told when the text or the day changes.
#include "blocklistmodel.h"
#include "blockmargin.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"

#include <QSignalSpy>
#include <QTest>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;

namespace {

const QString Page = u"Projekty/Remont mieszkania.md"_s;
/// Wednesday, 14 October 2026 (the sample notebook's day).
const QString Now = u"2026-10-14 10:00"_s;

struct Fixture {
    FakeEditorHost host;
    PageController page;

    explicit Fixture(const QString &content, const QString &locale = u"pl"_s)
    {
        host.setFile(Page, content);
        page.setSaveDelay(0);
        page.setNow(Now);
        page.setLocale(locale);
        page.setHost(&host);
        page.setPath(Page);
    }
    BlockListModel *model() const { return page.blocks(); }
    QVariantList ticks(int row) const
    {
        return model()->data(model()->index(row), BlockListModel::MarginTicksRole).toList();
    }
    QStringList field(int row, const QString &key) const
    {
        QStringList out;
        for (const QVariant &t : ticks(row))
            out.append(t.toMap().value(key).toString());
        return out;
    }
};

/// Whether a dataChanged of `spy` told `role` for `row`.
bool told(const QSignalSpy &spy, int row, int role)
{
    for (const QList<QVariant> &args : spy) {
        const int first = args.at(0).toModelIndex().row();
        const int last = args.at(1).toModelIndex().row();
        const QList<int> roles = args.at(2).value<QList<int>>();
        if (row >= first && row <= last && (roles.isEmpty() || roles.contains(role)))
            return true;
    }
    return false;
}

} // namespace

class TstEditorMargin : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void ticks_data()
    {
        QTest::addColumn<QString>("content");
        QTest::addColumn<QStringList>("kinds");
        QTest::addColumn<QStringList>("labels");

        const QStringList none;
        // Overdue: an open task whose due date is before today.
        QTest::newRow("overdue by a day") << u"- [ ] Zamówić płytki do łazienki 📅 2026-10-13\n"_s
                                          << QStringList{u"overdue"_s} << QStringList{u"−1 d"_s};
        QTest::newRow("overdue by two weeks") << u"- [ ] Zapłacić ratę za robociznę 📅 2026-09-30\n"_s
                                              << QStringList{u"overdue"_s} << QStringList{u"−14 d"_s};
        QTest::newRow("doing is open") << u"- [/] Malować przedpokój 📅 2026-10-12\n"_s << QStringList{u"overdue"_s}
                                       << QStringList{u"−2 d"_s};
        QTest::newRow("Logseq TODO with a DEADLINE") << u"- TODO Oddać raport\n  DEADLINE: <2026-10-12 Mon>\n"_s
                                                     << QStringList{u"overdue"_s} << QStringList{u"−2 d"_s};
        QTest::newRow("due today is not overdue") << u"- [ ] Kupić klej do płytek 📅 2026-10-14\n"_s << none << none;
        QTest::newRow("due later") << u"- [ ] Zerwać stare panele 📅 2026-10-17\n"_s << none << none;
        QTest::newRow("done task") << u"- [x] Wybrać kolor ścian 📅 2026-10-07 ✅ 2026-10-07\n"_s << none << none;
        QTest::newRow("cancelled task") << u"- [-] Kupić żyrandol 📅 2026-10-01\n"_s << none << none;
        QTest::newRow("deferred task") << u"- [>] Zadzwonić do sąsiada 📅 2026-10-10\n"_s << none << none;
        QTest::newRow("a due date without a task") << u"- Termin minął 📅 2026-10-10\n"_s << none << none;
        QTest::newRow("scheduled in the past") << u"- [ ] Zacząć malowanie ⏳ 2026-10-10\n"_s << none << none;
        // Reminders and alarms that are not done.
        QTest::newRow("reminder today") << u"- Spotkanie z ekipą remontową ⏰ 2026-10-14 17:30\n"_s
                                        << QStringList{u"reminder"_s} << QStringList{u"17:30"_s};
        QTest::newRow("reminder tomorrow") << u"- Zadzwonić do mamy ⏰ 2026-10-15 17:30\n"_s
                                           << QStringList{u"reminder"_s} << QStringList{u"jutro 17:30"_s};
        QTest::newRow("alarm within the week") << u"- [ ] Odebrać listwy z marketu ⏰! 2026-10-19 16:00\n"_s
                                               << QStringList{u"reminder"_s} << QStringList{u"pn 16:00"_s};
        QTest::newRow("reminder in three weeks") << u"- Przegląd auta ⏰ 2026-11-03 09:00\n"_s
                                                 << QStringList{u"reminder"_s} << QStringList{u"wt 3 lis 09:00"_s};
        QTest::newRow("reminder next year") << u"- Ubezpieczenie ⏰ 2027-01-05 09:00\n"_s
                                            << QStringList{u"reminder"_s} << QStringList{u"5 sty 2027 09:00"_s};
        QTest::newRow("reminder in the past") << u"- Odebrać paczkę ⏰ 2026-10-13 09:00\n"_s
                                              << QStringList{u"reminder"_s} << QStringList{u"wczoraj 09:00"_s};
        QTest::newRow("reminder without a time") << u"- Śmieci ⏰ 2026-10-16\n"_s << QStringList{u"reminder"_s}
                                                 << QStringList{u"pt"_s};
        QTest::newRow("obsidian-reminder") << u"- Wymiana opon (@2026-10-15 08:00)\n"_s
                                           << QStringList{u"reminder"_s} << QStringList{u"jutro 08:00"_s};
        QTest::newRow("recurring: its next time") << u"- Podlać kwiaty ⏰ 2026-10-01 18:00 🔁 every week\n"_s
                                                  << QStringList{u"reminder"_s} << QStringList{u"jutro 18:00"_s};
        QTest::newRow("recurring in Polish") << u"- Podlać kwiaty ⏰ 2026-10-07 08:00 🔁 co tydzień\n"_s
                                             << QStringList{u"reminder"_s} << QStringList{u"08:00"_s};
        QTest::newRow("two reminders: the next one") << u"- Dwa razy ⏰ 2026-10-13 09:00 ⏰ 2026-10-16 09:00\n"_s
                                                     << QStringList{u"reminder"_s} << QStringList{u"pt 09:00"_s};
        QTest::newRow("reminder of an open task") << u"- [ ] Kupić klej do płytek ⏰ 2026-10-15 09:00\n"_s
                                                  << QStringList{u"reminder"_s} << QStringList{u"jutro 09:00"_s};
        QTest::newRow("reminder of a done task") << u"- [x] Kupić taśmę malarską ⏰ 2026-10-15 09:00\n"_s << none
                                                 << none;
        QTest::newRow("alarm of a cancelled task") << u"- [-] Odwołane ⏰! 2026-10-15 09:00\n"_s << none << none;
        // Both: the most urgent first.
        QTest::newRow("overdue with a reminder")
                << u"- [ ] Zamówić płytki do łazienki 📅 2026-10-13 ⏰ 2026-10-16 09:00\n"_s
                << QStringList{u"overdue"_s, u"reminder"_s} << QStringList{u"−1 d"_s, u"pt 09:00"_s};
        // Where no tick is.
        QTest::newRow("in inline code") << u"- `⏰ 2026-10-15 09:00` w kodzie\n"_s << none << none;
        QTest::newRow("in a code block") << u"```\n- [ ] x 📅 2026-10-01 ⏰ 2026-10-15 09:00\n```\n"_s << none << none;
        QTest::newRow("a malformed date") << u"- Zły dzień ⏰ 2026-13-45 09:00\n"_s << none << none;
        QTest::newRow("an empty item") << u"- \n"_s << none << none;
        // Other blocks rendered as text.
        QTest::newRow("a paragraph") << u"Spotkanie ⏰ 2026-10-15 17:30\n"_s << QStringList{u"reminder"_s}
                                     << QStringList{u"jutro 17:30"_s};
        QTest::newRow("a heading") << u"## Odbiór mieszkania ⏰ 2026-10-15 12:00\n"_s << QStringList{u"reminder"_s}
                                   << QStringList{u"jutro 12:00"_s};
        QTest::newRow("a heading in a list item") << u"- ## Odbiór ⏰ 2026-10-15 12:00\n"_s
                                                  << QStringList{u"reminder"_s} << QStringList{u"jutro 12:00"_s};
        QTest::newRow("a quote") << u"> Pamiętaj ⏰ 2026-10-15 07:00\n"_s << QStringList{u"reminder"_s}
                                 << QStringList{u"jutro 07:00"_s};
    }
    void ticks()
    {
        QFETCH(QString, content);
        QFETCH(QStringList, kinds);
        QFETCH(QStringList, labels);
        Fixture f(content);
        QVERIFY(f.model()->rowCount() >= 1);
        QCOMPARE(f.field(0, u"kind"_s), kinds);
        QCOMPARE(f.field(0, u"label"_s), labels);
        // Every tick says what it is.
        for (const QString &d : f.field(0, u"description"_s))
            QVERIFY(!d.isEmpty());
        QCOMPARE(f.model()->marginTicksAt(0), f.ticks(0));
    }

    void descriptions()
    {
        Fixture f(u"- [ ] Zamówić płytki 📅 2026-10-11 ⏰! 2026-10-15 07:30\n"_s);
        // (No translator here: the English source with the dates in the page's language.)
        QCOMPARE(f.field(0, u"description"_s),
                 (QStringList{u"Overdue by 3 day(s), due nd 11 paź"_s, u"Alarm jutro 07:30"_s}));
        const QVariantList ticks = f.ticks(0);
        QCOMPARE(ticks.at(0).toMap().value(u"alarm"_s).toBool(), false);
        QCOMPARE(ticks.at(1).toMap().value(u"alarm"_s).toBool(), true);
    }

    void languages_data()
    {
        QTest::addColumn<QString>("locale");
        QTest::addColumn<QStringList>("labels");
        QTest::newRow("English") << u"en"_s << QStringList{u"−1 d"_s, u"tomorrow 17:30"_s, u"Mon 16:00"_s};
        QTest::newRow("German") << u"de"_s << QStringList{u"−1 d"_s, u"morgen 17:30"_s, u"Mo. 16:00"_s};
    }
    void languages()
    {
        QFETCH(QString, locale);
        QFETCH(QStringList, labels);
        Fixture f(u"- [ ] Płytki 📅 2026-10-13\n- Mama ⏰ 2026-10-15 17:30\n- Listwy ⏰ 2026-10-19 16:00\n"_s, locale);
        QCOMPARE((QStringList{f.field(0, u"label"_s).value(0), f.field(1, u"label"_s).value(0),
                              f.field(2, u"label"_s).value(0)}),
                 labels);
    }

    void linksOpenTheChips()
    {
        // A tick's link is its chip's: the reminder's dialog, the due date's menu.
        Fixture f(u"- [ ] Zamówić płytki do łazienki 📅 2026-10-13 ⏰ 2026-10-16 09:00\n"
                  u"- ## Odbiór ⏰ 2026-10-15 12:00\n"_s);
        const QStringList links = f.field(0, u"link"_s);
        QCOMPARE(links.size(), 2);
        QVERIFY(links.at(0).startsWith(u"date:"_s));
        QVERIFY(links.at(1).startsWith(u"reminder:"_s));
        const QString html = f.model()->data(f.model()->index(0), BlockListModel::HtmlRole).toString();
        QVERIFY2(html.contains(u"\""_s + links.at(1) + u"\""_s), qPrintable(html));
        QCOMPARE(f.page.dateChip(0, links.at(0)).value(u"kind"_s).toString(), u"due"_s);
        const QVariantMap reminder = f.page.activateLink(0, links.at(1));
        QCOMPARE(reminder.value(u"action"_s).toString(), u"reminder"_s);
        // (The range the dialog edits: the ⏰ token in the body.)
        const QString body = f.model()->document().at(0).body;
        const int from = reminder.value(u"from"_s).toInt();
        const int to = reminder.value(u"to"_s).toInt();
        QCOMPARE(body.mid(from, to - from), u"⏰ 2026-10-16 09:00"_s);
        // A heading inside a list item: its link names its own text, as its chip's.
        const QString heading = f.field(1, u"link"_s).value(0);
        const QString headingHtml = f.model()->data(f.model()->index(1), BlockListModel::HtmlRole).toString();
        QVERIFY2(headingHtml.contains(u"\""_s + heading + u"\""_s), qPrintable(heading + u" in "_s + headingHtml));
        const QVariantMap opened = f.page.activateLink(1, heading);
        const QString headingBody = f.model()->document().at(1).body;
        QCOMPARE(headingBody.mid(opened.value(u"from"_s).toInt(),
                                 opened.value(u"to"_s).toInt() - opened.value(u"from"_s).toInt()),
                 u"⏰ 2026-10-15 12:00"_s);
    }

    void followsTheTextAndTheDay()
    {
        Fixture f(u"- [ ] Zamówić płytki 📅 2026-10-14\n- Spotkanie ⏰ 2026-10-14 17:30\n"_s);
        QCOMPARE(f.field(0, u"kind"_s), QStringList());
        QCOMPARE(f.field(1, u"label"_s), QStringList{u"17:30"_s});
        // The next day: the task is overdue, the reminder was yesterday.
        QSignalSpy changed(f.model(), &QAbstractItemModel::dataChanged);
        f.page.setNow(u"2026-10-15 08:00"_s);
        QCOMPARE(f.field(0, u"label"_s), QStringList{u"−1 d"_s});
        QCOMPARE(f.field(1, u"label"_s), QStringList{u"wczoraj 17:30"_s});
        QVERIFY(told(changed, 0, BlockListModel::MarginTicksRole));
        QVERIFY(told(changed, 1, BlockListModel::MarginTicksRole));
        // The task done (its text typed): no tick, and the row tells it.
        changed.clear();
        f.page.toggleTask(0);
        QVERIFY(f.model()->document().at(0).body.startsWith(u"[x]"_s));
        QCOMPARE(f.field(0, u"kind"_s), QStringList());
        QVERIFY(told(changed, 0, BlockListModel::MarginTicksRole));
        // A reminder typed into a block.
        changed.clear();
        f.page.startEditing(1, 0);
        f.page.setEditText(1, u"Spotkanie ⏰ 2026-10-16 09:00"_s, 9);
        QCOMPARE(f.field(1, u"label"_s), QStringList{u"jutro 09:00"_s});
        QVERIFY(told(changed, 1, BlockListModel::MarginTicksRole));
    }

    void kindNames()
    {
        QCOMPARE(marginTickKindName(MarginTick::Kind::Overdue), u"overdue"_s);
        QCOMPARE(marginTickKindName(MarginTick::Kind::Reminder), u"reminder"_s);
        // Kinds the views draw that nothing gives yet.
        QCOMPARE(marginTickKindName(MarginTick::Kind::Agent), u"agent"_s);
        QCOMPARE(marginTickKindName(MarginTick::Kind::Conflict), u"conflict"_s);
        QCOMPARE(marginTicksVariant({}), QVariantList());
    }
};

QTEST_MAIN(TstEditorMargin)
#include "tst_editor_margin.moc"
