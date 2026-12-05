// The content models (src/app/content) against a real Workspace on a QTemporaryDir vault:
// journals (today first even before its file exists, empty days left out, rows kept across
// updates), backlinks grouped by page (one row per block, breadcrumbs, rendering, collapsing,
// task toggles), unlinked mentions turned into links (ambiguous titles, linkAll), tag blocks and
// the tag list, the page list (Polish order, sorting, filters, backlink counts), search results
// (scopes, folders, highlight positions, diacritics), the history list (newest first, reasons,
// restore, deleted pages), the outline and the page tools (rename impact, title checks, summary,
// wiki links, export); lists that are not `active` (a hidden view) only go stale; macros of
// extensions in the linked references and the copied blocks' HTML (a placeholder, then the value
// once the extension runs, following what the macro read).
#include "historymodel.h"
#include "journallistmodel.h"
#include "outlinemodel.h"
#include "pagelistmodel.h"
#include "pagetools.h"
#include "refmodels.h"
#include "searchmodel.h"
#include "taglistmodel.h"

#include "attachmentindexer.h"
#include "contentutil.h"
#include "pdfpages.h"
#include "workspace.h"
#include "workspaceextensions.h"

#include "io/zip.h"
#include "markdown/inlinerenderer.h"
#include "markdown/renderedtext.h"
#include "text/text.h"
#include "vault/history.h"
#include "vault/vault.h"

#include "testtiming.h"

#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QSignalSpy>
#include <QStandardItemModel>
#include <QTemporaryDir>
#include <QTest>

#include <algorithm>
#include <limits>

using namespace Qt::StringLiterals;
using namespace brulion::content;
using brulion::shell::Workspace;

namespace {

bool writeRaw(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QFile f(file);
    if (!f.open(QIODevice::WriteOnly))
        return false;
    f.write(bytes);
    return true;
}

QStringList column(const QAbstractItemModel &model, const QByteArray &role)
{
    const QHash<int, QByteArray> names = model.roleNames();
    const int r = names.key(role, -1);
    QStringList out;
    for (int i = 0; i < model.rowCount(); ++i)
        out.append(model.data(model.index(i, 0), r).toString());
    return out;
}

QVariant value(const QAbstractItemModel &model, int row, const QByteArray &role)
{
    return model.data(model.index(row, 0), model.roleNames().key(role, -1));
}

/// "type:title" for header rows, "  line:text" for refs (readable comparisons).
QStringList outline(const GroupedRefsModel &model)
{
    QStringList out;
    for (int i = 0; i < model.rowCount(); ++i) {
        const QVariantMap r = model.get(i);
        if (r.value(u"rowType"_s) == u"page"_s)
            out.append(r.value(u"title"_s).toString() + u" ("_s + r.value(u"count"_s).toString() + u')');
        else
            out.append(u"  "_s + r.value(u"line"_s).toString() + u": "_s + r.value(u"text"_s).toString());
    }
    return out;
}

QString markedText(const QString &text, const QVariantList &positions)
{
    QString out;
    int last = -2;
    for (const QVariant &v : positions) {
        const int p = v.toInt();
        if (p != last + 1 && !out.isEmpty())
            out += u'|';
        out += text.at(p);
        last = p;
    }
    return out;
}

} // namespace

class TestContentModels : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    int m_n = 0;
    QDateTime m_now{ QDate(2026, 10, 14), QTime(10, 30) }; // a Wednesday

    std::unique_ptr<Workspace> open(const QHash<QString, QString> &files)
    {
        const QString root = m_tmp.filePath(u"vault-%1"_s.arg(++m_n));
        for (auto it = files.cbegin(); it != files.cend(); ++it)
            writeRaw(root + u'/' + it.key(), it.value().toUtf8());
        auto ws = std::make_unique<Workspace>();
        ws->setClock([this] { return m_now; });
        QString error;
        if (!ws->open(root, root + u"-state"_s, &error))
            qWarning() << error;
        ws->finishIndexing();
        QCoreApplication::processEvents();
        return ws;
    }

private Q_SLOTS:
    void initTestCase() { QVERIFY(m_tmp.isValid()); }

    // ---- Journals ----------------------------------------------------------------------------

    void journalsTodayFirst()
    {
        auto ws = open({ { u"journals/2026-10-12.md"_s, u"- poniedziałek\n"_s },
                         { u"journals/2026-10-13.md"_s, u"- wtorek: kupić żółty papier\n"_s },
                         { u"journals/2026-10-10.md"_s, u"- \n\n"_s }, // nothing written: left out
                         { u"journals/2026-10-20.md"_s, u"- plan na przyszłość\n"_s }, // future: left out
                         { u"Strona.md"_s, u"- zwykła strona\n"_s } });
        JournalListModel model;
        model.setWorkspace(ws.get());
        model.refreshNow();
        QCOMPARE(column(model, "date"), (QStringList{ u"2026-10-14"_s, u"2026-10-13"_s, u"2026-10-12"_s }));
        QCOMPARE(value(model, 0, "exists").toBool(), false); // today is listed before its file exists
        QCOMPARE(value(model, 0, "isToday").toBool(), true);
        QCOMPARE(value(model, 0, "path").toString(), u"journals/2026-10-14.md"_s);
        QCOMPARE(value(model, 2, "daysAgo").toInt(), 2);
        QCOMPARE(model.todayPath(), u"journals/2026-10-14.md"_s);
        QVERIFY(!model.todayExists());
        QVERIFY(!ws->exists(u"journals/2026-10-14.md"_s)); // listing never creates a file

        QCOMPARE(model.rowOfDate(u"2026-10-13"_s), 1);
        QCOMPARE(model.rowOfDate(u"2026-10-11"_s), 2); // nearest earlier listed day
        QCOMPARE(model.rowOfDate(u"2026-10-30"_s), 0);
        QCOMPARE(model.rowOfDate(u"2020-01-01"_s), 2);
        QCOMPARE(model.exactRowOfDate(u"2026-10-11"_s), -1);

        // Writing today's note (the editor's first content) keeps the rows (no reset) and fills in
        // the file; a day emptied while listed stays listed.
        QSignalSpy resets(&model, &QAbstractItemModel::modelReset);
        QSignalSpy removed(&model, &QAbstractItemModel::rowsRemoved);
        QSignalSpy pathSpy(&model, &JournalListModel::todayPathChanged);
        QVERIFY(ws->writeFile(u"journals/2026-10-14.md"_s, u"- Środa: zażółć gęślą jaźń\n"_s));
        QVERIFY(ws->writeFile(u"journals/2026-10-12.md"_s, u"- \n"_s));
        model.refreshNow();
        QCOMPARE(resets.size(), 0);
        QCOMPARE(removed.size(), 0);
        QCOMPARE(value(model, 0, "exists").toBool(), true);
        QVERIFY(model.todayExists());
        QCOMPARE(pathSpy.size(), 1);
        QCOMPARE(column(model, "date"), (QStringList{ u"2026-10-14"_s, u"2026-10-13"_s, u"2026-10-12"_s }));

        // A new day is inserted in place; a deleted one is removed.
        QVERIFY(ws->writeFile(u"journals/2026-10-11.md"_s, u"- sobota\n"_s));
        QVERIFY(!ws->deletePage(u"journals/2026-10-13.md"_s).isEmpty());
        model.refreshNow();
        QCOMPARE(column(model, "date"), (QStringList{ u"2026-10-14"_s, u"2026-10-12"_s, u"2026-10-11"_s }));
        QCOMPARE(resets.size(), 0);

        // Empty days on request; a fixed "today".
        model.setIncludeEmpty(true);
        model.refreshNow();
        QVERIFY(column(model, "date").contains(u"2026-10-10"_s));
        model.setToday(u"2026-10-20"_s);
        model.refreshNow();
        QCOMPARE(column(model, "date").first(), u"2026-10-20"_s);
        QCOMPARE(value(model, 0, "exists").toBool(), true);
    }

    /// The journal's days follow the daily notes only: pages coming and going — the notebook's
    /// loading, a new page, a rename of one — compute no days again (docs/PERFORMANCE.md L1b: the
    /// days were computed again after every index notification while a notebook loaded).
    void journalsSkipChangesOfOtherNotes()
    {
        auto ws = open({{u"journals/2026-10-13.md"_s, u"- wtorek\n"_s}, {u"Strona.md"_s, u"- strona\n"_s}});
        JournalListModel model;
        model.setWorkspace(ws.get());
        model.setActive(true);
        model.refreshNow();
        QSignalSpy refreshed(&model, &WorkspaceListModel::refreshed);
        QVERIFY(ws->writeFile(u"Nowa strona.md"_s, u"- [[2026-10-13]] żółw\n"_s)); // a new name
        QVERIFY(ws->writeFile(u"Strona.md"_s, u"- strona, zmieniona\n"_s));
        QVERIFY(ws->vault()->rename(u"Strona.md"_s, u"Łódź.md"_s));
        QTest::qWait(400); // past the refresh delay (120 ms)
        QCOMPARE(refreshed.size(), 0);
        // A new day: listed.
        QVERIFY(ws->writeFile(u"journals/2026-10-12.md"_s, u"- poniedziałek\n"_s));
        QTRY_COMPARE(refreshed.size(), 1);
        QCOMPARE(column(model, "date"), (QStringList{u"2026-10-14"_s, u"2026-10-13"_s, u"2026-10-12"_s}));
        // A day written (it may stop being blank) or renamed away: computed again.
        QVERIFY(ws->vault()->rename(u"journals/2026-10-12.md"_s, u"Poniedziałek.md"_s));
        QTRY_COMPARE(column(model, "date"), (QStringList{u"2026-10-14"_s, u"2026-10-13"_s}));
    }

    void journalsMidnightRollover()
    {
        // The app runs over midnight (JournalsView binds today: DatesHelper.today, which changes
        // at 00:00): yesterday's row must stop saying "today" (the "Today" badge, the heading's
        // relative day, daysAgo), the new day comes first without rebuilding the kept rows (a day
        // being edited keeps its delegate and editor).
        auto ws = open({ { u"journals/2026-10-14.md"_s, u"- piszę o północy: zażółć\n"_s },
                         { u"journals/2026-10-13.md"_s, u"- wtorek\n"_s } });
        JournalListModel model;
        model.setWorkspace(ws.get());
        model.setToday(u"2026-10-14"_s);
        model.refreshNow();
        QCOMPARE(column(model, "date"), (QStringList{ u"2026-10-14"_s, u"2026-10-13"_s }));
        QCOMPARE(value(model, 0, "isToday").toBool(), true);

        QSignalSpy resets(&model, &QAbstractItemModel::modelReset);
        QSignalSpy removed(&model, &QAbstractItemModel::rowsRemoved);
        QSignalSpy changed(&model, &QAbstractItemModel::dataChanged);
        QSignalSpy pathSpy(&model, &JournalListModel::todayPathChanged);
        model.setToday(u"2026-10-15"_s);
        model.refreshNow();
        QCOMPARE(column(model, "date"), (QStringList{ u"2026-10-15"_s, u"2026-10-14"_s, u"2026-10-13"_s }));
        QCOMPARE(resets.size(), 0);
        QCOMPARE(removed.size(), 0);
        QCOMPARE(value(model, 0, "isToday").toBool(), true);
        QCOMPARE(value(model, 0, "exists").toBool(), false);
        QCOMPARE(value(model, 1, "isToday").toBool(), false);
        QCOMPARE(value(model, 1, "daysAgo").toInt(), 1);
        QCOMPARE(value(model, 2, "daysAgo").toInt(), 2);
        // The views learn about it: the kept rows' isToday / daysAgo changed.
        bool keptRowsChanged = false;
        for (const QList<QVariant> &args : std::as_const(changed)) {
            const QModelIndex from = args.at(0).value<QModelIndex>();
            const QModelIndex to = args.at(1).value<QModelIndex>();
            if (from.row() <= 1 && to.row() >= 2)
                keptRowsChanged = true;
        }
        QVERIFY2(keptRowsChanged, "no dataChanged for the days kept over midnight");
        QCOMPARE(pathSpy.size(), 1);
        QCOMPARE(model.todayPath(), u"journals/2026-10-15.md"_s);
        QVERIFY(!model.todayExists());
        QVERIFY(!ws->exists(u"journals/2026-10-15.md"_s));

        // Yesterday's note had nothing in it when midnight came: it stays listed (it may be the
        // day being edited) while its file exists.
        QVERIFY(ws->writeFile(u"journals/2026-10-15.md"_s, u"- \n"_s));
        model.setToday(u"2026-10-16"_s);
        model.refreshNow();
        QCOMPARE(column(model, "date"),
                 (QStringList{ u"2026-10-16"_s, u"2026-10-15"_s, u"2026-10-14"_s, u"2026-10-13"_s }));
        QCOMPARE(value(model, 1, "isToday").toBool(), false);
    }

    void journalsShowTheCompleteIndexAtOnce()
    {
        // At start-up the shell and its lists exist before the vault is indexed (it opens after
        // the window's first frame): the first refresh sees no notes yet. When indexing ends, the
        // list refreshes on the next turn, not after its debounce (120 ms in the app; very long
        // here, so only the immediate refresh can fill the list within the test).
        struct SlowJournalList : JournalListModel {
            SlowJournalList() { setRefreshDelay(600'000); }
        };
        const QString root = m_tmp.filePath(u"vault-%1"_s.arg(++m_n));
        QVERIFY(writeRaw(root + u"/journals/2026-10-13.md"_s, "- wtorek: zażółć gęślą jaźń\n"));
        QVERIFY(writeRaw(root + u"/journals/2026-10-12.md"_s, "- poniedziałek\n"));
        Workspace ws;
        ws.setClock([this] { return m_now; });
        QString error;
        QVERIFY2(ws.open(root, root + u"-state"_s, &error), qPrintable(error));
        QVERIFY(!ws.ready()); // indexed in the background, chunk by chunk
        SlowJournalList model;
        model.setWorkspace(&ws);
        model.refreshNow();
        QCOMPARE(column(model, "date"), QStringList{u"2026-10-14"_s}); // today only, nothing indexed

        QTRY_VERIFY(ws.ready());
        QTRY_COMPARE(column(model, "date"), (QStringList{u"2026-10-14"_s, u"2026-10-13"_s, u"2026-10-12"_s}));
    }

    void journalsAlternativeNamesAndClose()
    {
        auto ws = open({ { u"journals/2026_10_13.md"_s, u"- Logseq\n"_s }, { u"journals/2026-10-13.md"_s, u"- Brulion\n"_s } });
        JournalListModel model;
        model.setWorkspace(ws.get());
        model.refreshNow();
        QCOMPARE(column(model, "date"), (QStringList{ u"2026-10-14"_s, u"2026-10-13"_s }));
        QCOMPARE(value(model, 1, "path").toString(), u"journals/2026-10-13.md"_s); // the configured name
        ws->close();
        model.refreshNow();
        QCOMPARE(model.rowCount(), 0);
        QCOMPARE(model.count(), 0);
    }

    // ---- Backlinks ---------------------------------------------------------------------------

    void backlinksGroupedByPage()
    {
        auto ws = open({
                { u"Projekty/Remont mieszkania.md"_s, u"# Remont\n- kafelki\n"_s },
                { u"journals/2026-10-12.md"_s, u"- Rano: [[Remont mieszkania]]\n"_s },
                { u"journals/2026-10-13.md"_s,
                  u"- Zakupy\n  - [ ] farba do [[Remont mieszkania|remontu]] i [[Remont mieszkania]] <b>tanio</b>\n"_s },
                { u"Budżet.md"_s, u"Akapit o ![[Remont mieszkania]].\n\n- osobny blok z ((abc123))\n"_s },
                { u"Notatki/Ząbki.md"_s, u"- [[Remont mieszkania#Remont]] ^xyz\n"_s },
                { u"Projekty/Remont mieszkania 2.md"_s, u"- blok ^abc123\n"_s },
        });
        BacklinksModel model;
        model.setWorkspace(ws.get());
        model.setPath(u"Projekty/Remont mieszkania.md"_s);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{
                                         u"2026-10-13 (1)"_s,
                                         u"  1: farba do remontu i Remont mieszkania <b>tanio</b>"_s,
                                         u"2026-10-12 (1)"_s,
                                         u"  0: Rano: Remont mieszkania"_s,
                                         u"Budżet (1)"_s,
                                         u"  0: Akapit o Remont mieszkania."_s,
                                         u"Ząbki (1)"_s,
                                         u"  0: Remont mieszkania › Remont"_s,
                                 }));
        QCOMPARE(model.refCount(), 4);
        QCOMPARE(model.pageCount(), 4);
        const QVariantMap header = model.get(0);
        QCOMPARE(header.value(u"journalDate"_s).toString(), u"2026-10-13"_s);
        const QVariantMap task = model.get(1);
        QCOMPARE(task.value(u"breadcrumb"_s).toString(), u"Zakupy"_s);
        QCOMPARE(task.value(u"taskStatus"_s).toString(), u"todo"_s);
        const QString html = task.value(u"html"_s).toString();
        QVERIFY2(html.contains(u"page:Remont%20mieszkania"_s), qPrintable(html));
        // The checkbox is the row's own (ContentRefRow's TaskBox), not a glyph in the text.
        QVERIFY2(!html.contains(u"task:toggle"_s) && !html.contains(u"[ ]"_s) && html.contains(u"farba"_s), qPrintable(html));
        QVERIFY2(!html.contains(u"<b>tanio"_s) && html.contains(u"&lt;b&gt;tanio"_s), qPrintable(html)); // escaped
        QCOMPARE(model.get(7).value(u"blockId"_s).toString(), u"xyz"_s);
        QCOMPARE(model.get(7).value(u"folder"_s).toString(), u"Notatki"_s);

        // Collapsing keeps the header and its count.
        model.toggleCollapsed(u"journals/2026-10-13.md"_s);
        QCOMPARE(model.rowCount(), 7);
        QCOMPARE(model.get(0).value(u"collapsed"_s).toBool(), true);
        QCOMPARE(model.get(0).value(u"count"_s).toInt(), 1);
        QCOMPARE(model.refCount(), 4);
        model.toggleCollapsed(u"journals/2026-10-13.md"_s);
        QCOMPARE(model.rowCount(), 8);

        // Checking the task in the list writes the file; the row follows (no reset).
        QSignalSpy resets(&model, &QAbstractItemModel::modelReset);
        QVERIFY(model.toggleTask(1));
        QVERIFY(ws->readFile(u"journals/2026-10-13.md"_s).contains(u"- [x] farba"_s));
        model.refreshNow();
        QCOMPARE(model.get(1).value(u"taskStatus"_s).toString(), u"done"_s);
        QCOMPARE(resets.size(), 0);
        QVERIFY(!model.toggleTask(0)); // a header

        // The checkbox's status menu: any status, and "no status" removes the marker (the block
        // stays a backlink, now without a checkbox).
        QVERIFY(model.setTaskStatus(1, u"deferred"_s));
        QVERIFY(ws->readFile(u"journals/2026-10-13.md"_s).contains(u"- [>] farba"_s));
        model.refreshNow();
        QCOMPARE(model.get(1).value(u"taskStatus"_s).toString(), u"deferred"_s);
        QVERIFY(!model.setTaskStatus(1, u"deferred"_s)); // unchanged
        QVERIFY(!model.setTaskStatus(1, u"bogus"_s));
        QVERIFY(!model.setTaskStatus(0, u"todo"_s)); // a header
        QVERIFY(model.setTaskStatus(1, QString()));
        QVERIFY(ws->readFile(u"journals/2026-10-13.md"_s).contains(u"- farba"_s));
        model.refreshNow();
        QCOMPARE(model.get(1).value(u"taskStatus"_s).toString(), QString());
        QVERIFY(!model.setTaskStatus(1, u"todo"_s)); // no task any more
        QVERIFY(!model.toggleTask(1));
        QCOMPARE(resets.size(), 0);

        // ((abc123)) points at the other page's block.
        BacklinksModel other;
        other.setWorkspace(ws.get());
        other.setPath(u"Projekty/Remont mieszkania 2.md"_s);
        other.refreshNow();
        QCOMPARE(outline(other), (QStringList{ u"Budżet (1)"_s, u"  2: osobny blok z blok"_s }));
    }

    // A tag names a page (docs/SYNTAX.md §3): its references list the tagged blocks with the
    // linking ones (one row per block), pages tagged as a whole, and for a page not written yet
    // what already names it. Exactly the tag: sub-tags and other spellings are other pages.
    void referencesIncludeTags()
    {
        auto ws = open({
                {u"Projekty/Dom.md"_s, u"# Dom\n- plan\n"_s},
                {u"journals/2026-10-13.md"_s,
                 u"- [[Dom]] i #dom w jednym bloku\n- tylko #Dom\n- #dom/kuchnia podtag\n"_s},
                {u"journals/2026-10-12.md"_s, u"- stare #dom\n"_s},
                {u"Lista.md"_s, u"---\ntags: [dom]\n---\n- treść bez tagu\n"_s},
                {u"Logseq.md"_s, u"tags:: dom\n\n- x #dom\n"_s},
                {u"Żółw.md"_s, u"- zwierzę\n"_s},
                {u"Zoo.md"_s, u"- #żółw\n- #zolw\n"_s},
                {u"Notatki.md"_s, u"- #praca dziś\n- [[Praca]] jutro\n- #praca/raporty\n"_s},
        });
        BacklinksModel model;
        QSignalSpy tagged(&model, &BacklinksModel::taggedCountChanged);
        model.setWorkspace(ws.get());
        model.setPath(u"Projekty/Dom.md"_s);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{
                                         u"2026-10-13 (2)"_s,
                                         u"  0: Dom i #dom w jednym bloku"_s,
                                         u"  1: tylko #Dom"_s,
                                         u"2026-10-12 (1)"_s,
                                         u"  0: stare #dom"_s,
                                         u"Lista (0)"_s,
                                         u"Logseq (1)"_s,
                                         u"  2: x #dom"_s,
                                 }));
        QCOMPARE(column(model, "pageLevel"), (QStringList{u"false"_s, u"false"_s, u"false"_s, u"false"_s, u"false"_s,
                                                          u"true"_s, u"true"_s, u"false"_s}));
        QCOMPARE(model.refCount(), 6); // a page tagged as a whole is one reference
        QCOMPARE(model.pageCount(), 4);
        QCOMPARE(model.taggedCount(), 6);
        QCOMPARE(tagged.size(), 1);

        // Polish letters count, diacritics are not folded: #zolw is another page.
        model.setPath(u"Żółw.md"_s);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{u"Zoo (1)"_s, u"  0: #żółw"_s}));
        model.setPath(u"zolw.md"_s);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{u"Zoo (1)"_s, u"  1: #zolw"_s}));
        // A page that exists only as a tag and a link: both, in one group; not the sub-tag.
        model.setPath(u"Praca.md"_s);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{u"Notatki (2)"_s, u"  0: #praca dziś"_s, u"  1: Praca jutro"_s}));

        // The page tools: what a rename touches, the tag that names the page.
        PageTools tools;
        tools.setWorkspace(ws.get());
        const QVariantMap impact = tools.renameImpact(u"Projekty/Dom.md"_s);
        QCOMPARE(impact.value(u"links"_s).toInt(), 1);
        QCOMPARE(impact.value(u"tags"_s).toInt(), 6); // #dom ×4, `tags:: dom`, frontmatter `dom`
        QCOMPARE(impact.value(u"notes"_s).toInt(), 4);
        const QVariantMap s = tools.summary(u"Projekty/Dom.md"_s);
        QCOMPARE(s.value(u"backlinks"_s).toInt(), 4);
        const QVariantMap tag = s.value(u"tag"_s).toMap();
        QCOMPARE(tag.value(u"key"_s).toString(), u"dom"_s);
        QCOMPARE(tag.value(u"text"_s).toString(), u"#dom"_s);
        QCOMPARE(tag.value(u"references"_s).toInt(), 6);
        const QVariantList subTags = tag.value(u"subTags"_s).toList();
        QCOMPARE(subTags.size(), 1);
        QCOMPARE(subTags.first().toMap().value(u"tag"_s).toString(), u"dom/kuchnia"_s);
        // A page not written yet: what names it already.
        const QVariantMap praca = tools.summary(u"Praca.md"_s);
        QCOMPARE(praca.value(u"backlinks"_s).toInt(), 1);
        QCOMPARE(praca.value(u"tag"_s).toMap().value(u"references"_s).toInt(), 1);
        QCOMPARE(praca.value(u"tag"_s).toMap().value(u"subTags"_s).toList().size(), 1);
        QCOMPARE(tools.tagFor(u"Ludzie/Jan Kowalski.md"_s), u"#[[Jan Kowalski]]"_s);
        QCOMPARE(tools.tagFor(u"Żółw.md"_s), u"#żółw"_s);
        // The All pages column counts the pages that tag a page.
        PageListModel pages;
        pages.setWorkspace(ws.get());
        pages.refreshNow();
        const QStringList paths = column(pages, "path");
        QCOMPARE(value(pages, int(paths.indexOf(u"Projekty/Dom.md"_s)), "backlinks").toInt(), 4);
    }

    // Past the limit a page tagged as a whole is left out like a block: counted as hidden, so
    // "show more" lists it.
    void referencesLimitCountsWholePages()
    {
        auto ws = open({{u"Projekt.md"_s, u"- opis\n"_s},
                        {u"journals/2026-10-13.md"_s, u"- a #projekt\n- b #projekt\n"_s},
                        {u"Zeta.md"_s, u"---\ntags: [projekt]\n---\n- treść\n"_s},
                        {u"Omega.md"_s, u"tags:: projekt\n\n- treść\n"_s}});
        BacklinksModel model;
        model.setWorkspace(ws.get());
        model.setPath(u"Projekt.md"_s);
        model.setLimit(2);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{u"2026-10-13 (2)"_s, u"  0: a #projekt"_s, u"  1: b #projekt"_s}));
        QCOMPARE(model.refCount(), 4);
        QCOMPARE(model.pageCount(), 3);
        QCOMPARE(model.hiddenCount(), 2);
        model.setLimit(4);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{u"2026-10-13 (2)"_s, u"  0: a #projekt"_s, u"  1: b #projekt"_s,
                                              u"Omega (0)"_s, u"Zeta (0)"_s}));
        QCOMPARE(model.hiddenCount(), 0);
        // A block past the limit after a page tagged as a whole: both counted.
        model.setLimit(1);
        model.refreshNow();
        QCOMPARE(outline(model), (QStringList{u"2026-10-13 (2)"_s, u"  0: a #projekt"_s}));
        QCOMPARE(model.hiddenCount(), 3);
    }

    // The tag that names a page not written yet is the one in use naming it most exactly
    // (#praca/raporty for praca/raporty.md, not #raporty); the tag list knows each tag's page.
    void tagsOfNestedAndAliasPages()
    {
        auto ws = open({
                {u"journals/2026-10-13.md"_s,
                 u"- raport #praca/raporty\n- #praca/raporty/q4 kwartał\n- #raporty inne\n- dzwonić do #Janek\n- #dom\n"_s},
                {u"Ludzie/Jan Kowalski.md"_s, u"---\naliases: [Janek]\n---\n- tel.\n"_s},
                {u"Projekty/Dom.md"_s, u"- x\n"_s},
        });
        PageTools tools;
        tools.setWorkspace(ws.get());
        const QVariantMap raporty = tools.summary(u"praca/raporty.md"_s).value(u"tag"_s).toMap();
        QCOMPARE(raporty.value(u"key"_s).toString(), u"praca/raporty"_s);
        QCOMPARE(raporty.value(u"text"_s).toString(), u"#praca/raporty"_s);
        QCOMPARE(raporty.value(u"references"_s).toInt(), 2); // #praca/raporty and #raporty name it
        const QVariantList subTags = raporty.value(u"subTags"_s).toList();
        QCOMPARE(subTags.size(), 1);
        QCOMPARE(subTags.first().toMap().value(u"tag"_s).toString(), u"praca/raporty/q4"_s);
        QCOMPARE(tools.tagFor(u"praca/raporty.md"_s), u"#praca/raporty"_s);
        QCOMPARE(tools.summary(u"raporty.md"_s).value(u"tag"_s).toMap().value(u"key"_s).toString(), u"raporty"_s);
        QCOMPARE(tools.summary(u"Ludzie/Jan Kowalski.md"_s).value(u"tag"_s).toMap().value(u"key"_s).toString(),
                 u"janek"_s); // the alias in use
        // No tag names a picture (its references only suggest a link).
        QVERIFY(tools.tagFor(u"assets/photo.png"_s).isEmpty());
        const QVariantMap photo = tools.summary(u"assets/photo.png"_s).value(u"tag"_s).toMap();
        QVERIFY(photo.value(u"key"_s).toString().isEmpty());
        QVERIFY(photo.value(u"text"_s).toString().isEmpty());

        TagListModel tags;
        tags.setWorkspace(ws.get());
        tags.refreshNow();
        const QStringList names = column(tags, "tag");
        const auto pageOf = [&](const QString &tag) {
            const int row = int(names.indexOf(tag));
            return value(tags, row, "page").toString() + u'|' + value(tags, row, "pageTitle").toString();
        };
        QCOMPARE(pageOf(u"dom"_s), u"Projekty/Dom.md|Dom"_s);
        QCOMPARE(pageOf(u"janek"_s), u"Ludzie/Jan Kowalski.md|Jan Kowalski"_s);
        QCOMPARE(pageOf(u"praca/raporty"_s), u"|"_s);
    }

    void unlinkedMentionsBecomeLinks()
    {
        auto ws = open({
                { u"Projekty/Dom.md"_s, u"---\naliases: [Domek]\n---\n- strona\n"_s },
                { u"Archiwum/Dom.md"_s, u"- stary\n"_s },
                { u"Plan.md"_s, u"- kupić farbę do domu\n- remont: dom i domek\n- `dom` w kodzie\n- już [[Projekty/Dom]]\n"_s },
                { u"journals/2026-10-13.md"_s, u"- Domek na działce, Dom\r\n- inne\r\n"_s },
        });
        BacklinksModel model;
        model.setWorkspace(ws.get());
        model.setPath(u"Projekty/Dom.md"_s);
        model.setMode(u"unlinked"_s);
        model.refreshNow();
        QCOMPARE(model.names(), (QStringList{ u"Dom"_s, u"Domek"_s }));
        QCOMPARE(outline(model), (QStringList{ u"2026-10-13 (1)"_s, u"  0: Domek na działce, Dom"_s, u"Plan (1)"_s,
                                               u"  1: remont: dom i domek"_s }));
        QVERIFY(model.get(1).value(u"html"_s).toString().contains(u"<span style=\"background-color:"_s));

        // "dom" alone resolves to the other Dom (shorter path wins? no: Archiwum < Projekty) — the
        // link names this page's path and keeps the text as written.
        QVERIFY(model.linkMention(3));
        QCOMPARE(ws->readFile(u"Plan.md"_s),
                 u"- kupić farbę do domu\n- remont: [[Projekty/Dom|dom]] i domek\n- `dom` w kodzie\n- już [[Projekty/Dom]]\n"_s);
        // An alias resolves by itself; CRLF is kept.
        QVERIFY(model.linkMention(1));
        QCOMPARE(ws->readFile(u"journals/2026-10-13.md"_s), u"- [[Domek]] na działce, Dom\r\n- inne\r\n"_s);
        model.refreshNow();

        // linkAll goes through what is left (the journal's "Dom", the plan's "domek").
        const int linked = model.linkAll();
        QVERIFY2(linked >= 1, qPrintable(QString::number(linked)));
        model.refreshNow();
        QCOMPARE(model.refCount(), 0);
        QVERIFY(ws->readFile(u"journals/2026-10-13.md"_s).contains(u"[[Projekty/Dom|Dom]]"_s));

        BacklinksModel linkedModel;
        linkedModel.setWorkspace(ws.get());
        linkedModel.setPath(u"Projekty/Dom.md"_s);
        linkedModel.refreshNow();
        QCOMPARE(linkedModel.pageCount(), 2);
        QVERIFY(!model.linkMention(0)); // nothing listed any more
    }

    // ---- Tags ----------------------------------------------------------------------------------

    void tagBlocksAndList()
    {
        auto ws = open({
                { u"Praca.md"_s, u"---\ntags: [Praca]\n---\n- spotkanie #Praca/Projekt\n- bez tagu\n"_s },
                { u"journals/2026-10-13.md"_s, u"- [ ] raport #praca\n  - szczegóły #inny\n- obiad #dom\n"_s },
                { u"Dom.md"_s, u"- remont #dom #pilne\n"_s },
        });
        TagBlocksModel blocks;
        blocks.setWorkspace(ws.get());
        blocks.setTag(u"#Praca"_s);
        blocks.refreshNow();
        QCOMPARE(blocks.tag(), u"praca"_s);
        QCOMPARE(blocks.display().toLower(), u"praca"_s);
        QCOMPARE(outline(blocks), (QStringList{ u"2026-10-13 (1)"_s, u"  0: raport #praca"_s, u"Praca (1)"_s, u"  3: spotkanie #Praca/Projekt"_s }));
        QCOMPARE(blocks.get(2).value(u"pageLevel"_s).toBool(), true);
        QCOMPARE(blocks.get(0).value(u"pageLevel"_s).toBool(), false);
        QCOMPARE(blocks.subTags().size(), 1);
        QCOMPARE(blocks.subTags().first().toMap().value(u"tag"_s).toString(), u"praca/projekt"_s);
        TagBlocksModel sub;
        sub.setWorkspace(ws.get());
        sub.setTag(u"praca/projekt"_s);
        sub.refreshNow();
        QCOMPARE(sub.parentTag(), u"praca"_s);
        QCOMPARE(sub.refCount(), 1);

        TagListModel list;
        list.setWorkspace(ws.get());
        list.refreshNow();
        QCOMPARE(list.totalCount(), 5);
        QCOMPARE(column(list, "tag").first(), u"dom"_s); // most used first (2), ties by name
        list.setSortKey(u"name"_s);
        list.refreshNow();
        QCOMPARE(column(list, "tag"), (QStringList{ u"dom"_s, u"inny"_s, u"pilne"_s, u"praca"_s, u"praca/projekt"_s }));
        QCOMPARE(value(list, 4, "depth").toInt(), 1);
        QCOMPARE(value(list, 4, "leaf").toString(), u"Projekt"_s);
        QCOMPARE(value(list, 4, "parent").toString(), u"praca"_s);
        list.setFilter(u"PRAC"_s);
        list.refreshNow();
        QCOMPARE(column(list, "tag"), (QStringList{ u"praca"_s, u"praca/projekt"_s }));
        QCOMPARE(value(list, 0, "matches").toList().size(), 4);
    }

    // ---- All pages ---------------------------------------------------------------------------------

    void pageListSortAndFilter()
    {
        auto ws = open({
                { u"Łódź.md"_s, u"- miasto [[Lody]] #podróże\n"_s },
                { u"Lody.md"_s, u"---\naliases: [Sorbet]\n---\n- przepis\n"_s },
                { u"Zebra.md"_s, u"- [[Lody]] i [[Łódź]] #zoo #podróże\n"_s },
                { u"Projekty/Żaba.md"_s, u"- [[Lody]]\n"_s },
                { u"journals/2026-10-13.md"_s, u"- [[Łódź]]\n"_s },
        });
        PageListModel model;
        model.setWorkspace(ws.get());
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{ u"Lody"_s, u"Łódź"_s, u"Zebra"_s, u"Żaba"_s }));
        QCOMPARE(model.totalCount(), 4);
        QCOMPARE(value(model, 0, "backlinks").toInt(), 3); // Łódź, Zebra, Żaba
        QCOMPARE(value(model, 1, "backlinks").toInt(), 2); // Zebra + the journal
        QCOMPARE(value(model, 2, "tagCount").toInt(), 2);
        QCOMPARE(value(model, 3, "folder").toString(), u"Projekty"_s);

        model.setSortKey(u"backlinks"_s);
        model.setDescending(true);
        model.refreshNow();
        QCOMPARE(column(model, "title").first(), u"Lody"_s);
        model.setSortKey(u"title"_s);
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{ u"Żaba"_s, u"Zebra"_s, u"Łódź"_s, u"Lody"_s }));
        model.setDescending(false);

        // Diacritic-insensitive filter over titles, aliases and folders, with highlights.
        model.setFilter(u"lodz"_s);
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{ u"Łódź"_s }));
        QCOMPARE(markedText(u"Łódź"_s, value(model, 0, "titleMatches").toList()), u"Łódź"_s);
        model.setFilter(u"sorbet"_s);
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{ u"Lody"_s }));
        model.setFilter(QString());
        model.setFolder(u"Projekty"_s);
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{ u"Żaba"_s }));
        // Without subfolders: only the folder's own pages (at the root: the root's).
        QVERIFY(ws->writeFile(u"Projekty/Stare/Dom.md"_s, u"- x\n"_s));
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{u"Dom"_s, u"Żaba"_s}));
        model.setRecursive(false);
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{u"Żaba"_s}));
        QCOMPARE(model.totalCount(), 1);
        model.setFolder(QString());
        model.refreshNow();
        QCOMPARE(column(model, "title"), (QStringList{u"Lody"_s, u"Łódź"_s, u"Zebra"_s}));
        model.setRecursive(true);
        QVERIFY(ws->deletePage(u"Projekty/Stare"_s).size() > 0);
        // The journals folder lists its daily notes without "Journals" (in date order, also
        // when the file names do not sort by date); other folders and the root do not.
        QVERIFY(!model.journalsFolderListed());
        QVERIFY(ws->writeFile(u"journals/2026_05_16.md"_s, u"- sobota\n"_s));
        model.setFolder(u"journals"_s);
        model.refreshNow();
        QVERIFY(model.journalsFolderListed());
        QCOMPARE(column(model, "path"), (QStringList{u"journals/2026_05_16.md"_s, u"journals/2026-10-13.md"_s}));
        QCOMPARE(model.totalCount(), 2);
        QCOMPARE(value(model, 0, "journalDate").toString(), u"2026-05-16"_s);
        model.setFolder(u"journalsy"_s);
        model.refreshNow();
        QVERIFY(!model.journalsFolderListed());
        QCOMPARE(model.rowCount(), 0);
        model.setFolder(QString());
        model.refreshNow();
        QVERIFY(!model.journalsFolderListed());
        QVERIFY(ws->deletePage(u"journals/2026_05_16.md"_s).size() > 0);
        model.setIncludeJournals(true);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 5);

        // Modified order follows writes (newest first) without a reset.
        model.setIncludeJournals(false);
        model.setSortKey(u"modified"_s);
        model.setDescending(true);
        model.refreshNow();
        QTest::qWait(20);
        QVERIFY(ws->writeFile(u"Zebra.md"_s, u"- zmieniona\n"_s));
        QSignalSpy resets(&model, &QAbstractItemModel::modelReset);
        model.refreshNow();
        QCOMPARE(column(model, "title").first(), u"Zebra"_s);
        QCOMPARE(resets.size(), 0);
        QVERIFY(!value(model, 0, "modifiedLabel").toString().isEmpty());
        QCOMPARE(model.rowOf(u"Zebra.md"_s), 0);
    }

    // The page list sorts with each title's key computed once: the order is text::compareNames()'s
    // (digits by value, Polish letters after their base letters, case ignored), also by folder.
    void pageListDatesEveryKindOfPage()
    {
        // A canvas (or any page the index lists that is not Markdown) has its last change too: the
        // list reads every listed path's stat, not only the Markdown files'.
        auto ws = open({
                {u"Łąka.md"_s, u"- [[Plan remontu.canvas]]\n"_s},
                {u"Projekty/Plan remontu.canvas"_s,
                 u"{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"Ściany\",\"x\":0,\"y\":0,\"width\":100,\"height\":60}],\"edges\":[]}"_s},
        });
        PageListModel model;
        model.setWorkspace(ws.get());
        model.refreshNow();
        const QStringList paths = column(model, "path");
        QVERIFY2(paths.contains(u"Projekty/Plan remontu.canvas"_s), qPrintable(paths.join(u", "_s)));
        for (int row = 0; row < model.rowCount(); ++row) {
            QVERIFY2(value(model, row, "modified").toLongLong() > 0, qPrintable(value(model, row, "path").toString()));
            QVERIFY2(!value(model, row, "modifiedLabel").toString().isEmpty(),
                     qPrintable(value(model, row, "path").toString()));
        }
    }

    void pageListSortsByCompareNames()
    {
        const QStringList titles{
                u"Ćwiczenia 10"_s, u"ćwiczenia 2"_s, u"Cwiczenia"_s, u"żaba"_s, u"Zebra"_s, u"źdźbło"_s, u"Łąka"_s,
                u"lato 007"_s,     u"Lato 7a"_s,     u"Ąę"_s,        u"a"_s,    u"B"_s,     u"ósemka"_s, u"Osa"_s};
        QHash<QString, QString> files;
        for (qsizetype i = 0; i < titles.size(); ++i)
            files.insert((i % 2 ? u"Ź folder/"_s : u"a folder/"_s) + titles.at(i) + u".md"_s, u"- x\n"_s);
        auto ws = open(files);
        PageListModel model;
        model.setWorkspace(ws.get());
        model.refreshNow();
        QStringList expected = titles;
        std::ranges::stable_sort(
                expected, [](const QString &a, const QString &b) { return brulion::text::compareNames(a, b) < 0; });
        QCOMPARE(column(model, "title"), expected);
        model.setDescending(true);
        model.refreshNow();
        std::ranges::reverse(expected);
        QCOMPARE(column(model, "title"), expected);
        // By folder: "a folder" before "Ź folder", titles in order within each.
        model.setDescending(false);
        model.setSortKey(u"folder"_s);
        model.refreshNow();
        QStringList folders = column(model, "folder");
        QCOMPARE(folders.first(), u"a folder"_s);
        QCOMPARE(folders.last(), u"Ź folder"_s);
        QVERIFY(std::ranges::is_sorted(
                folders, [](const QString &a, const QString &b) { return brulion::text::compareNames(a, b) < 0; }));
    }

    // A page's references are computed again only when a note they come from changes, or one that
    // may now add some (a new link or tag naming the page; for mentions, any other note): typing
    // in the page itself — every autosave — computes nothing, also for the unlinked mentions,
    // which read the text of the whole notebook.
    void referencesSkipEditsOfThePageItself()
    {
        auto ws = open({{u"Cel.md"_s, u"- strona celu\n"_s},
                        {u"Źródło.md"_s, u"- link do [[Cel]]\n"_s},
                        {u"Inna.md"_s, u"- tu jest Cel bez linku\n"_s},
                        {u"Obca.md"_s, u"- nic\n"_s}});
        BacklinksModel linked;
        linked.setWorkspace(ws.get());
        linked.setPath(u"Cel.md"_s);
        linked.refreshNow();
        BacklinksModel unlinked;
        unlinked.setWorkspace(ws.get());
        unlinked.setPath(u"Cel.md"_s);
        unlinked.setMode(u"unlinked"_s);
        unlinked.refreshNow();
        QCOMPARE(linked.refCount(), 1);
        QCOMPARE(unlinked.refCount(), 1);
        QSignalSpy linkedRefreshed(&linked, &WorkspaceListModel::refreshed);
        QSignalSpy unlinkedRefreshed(&unlinked, &WorkspaceListModel::refreshed);

        // The page itself, twice (two autosaves), with links to itself (no backlinks).
        QVERIFY(ws->writeFile(u"Cel.md"_s, u"- strona celu, zmieniona [[Cel]]\n"_s));
        QVERIFY(ws->writeFile(u"Cel.md"_s, u"- strona celu, zmieniona dwa razy [[Cel]] [[#Nagłówek]]\n"_s));
        QTest::qWait(400); // past the refresh delay (120 ms)
        QCOMPARE(linkedRefreshed.size(), 0);
        QCOMPARE(unlinkedRefreshed.size(), 0);

        // A note without a link: the linked list stays, the mentions are looked for again.
        QVERIFY(ws->writeFile(u"Obca.md"_s, u"- nic, a teraz Cel\n"_s));
        QTRY_COMPARE(unlinked.refCount(), 2);
        QTest::qWait(300);
        QCOMPARE(linkedRefreshed.size(), 0);

        // The note the reference comes from: its row follows.
        QVERIFY(ws->writeFile(u"Źródło.md"_s, u"- nowy tekst z [[Cel]]\n"_s));
        QTRY_COMPARE(linkedRefreshed.size(), 1);
        QCOMPARE(outline(linked), (QStringList{u"Źródło (1)"_s, u"  0: nowy tekst z Cel"_s}));
        // A note that links to the page now, and a tag naming it.
        QVERIFY(ws->writeFile(u"Obca.md"_s, u"- teraz z [[Cel]]\n"_s));
        QTRY_COMPARE(linked.refCount(), 2);
        QVERIFY(ws->writeFile(u"Inna.md"_s, u"- otagowana #Cel\n"_s));
        QTRY_COMPARE(linked.refCount(), 3);
        // A link taken out of a note the rows came from.
        QVERIFY(ws->writeFile(u"Źródło.md"_s, u"- bez linku\n"_s));
        QTRY_COMPARE(linked.refCount(), 2);
        // A new page (names changed): computed again.
        const qsizetype before = linkedRefreshed.size();
        QVERIFY(ws->writeFile(u"Nowa.md"_s, u"- [[Cel]]\n"_s));
        QTRY_VERIFY(linkedRefreshed.size() > before);
        QCOMPARE(linked.refCount(), 3);
    }

    // What the rows show of other notes — the icon of a page they link to (the page itself
    // too), the text of a `[[Page#^id]]` block — follows that note, although it is not where the
    // rows come from; typing in the page that does not change what they show computes nothing.
    void referencesFollowWhatTheyShowOfOtherNotes()
    {
        auto ws = open({{u"Cel.md"_s, u"- strona celu\n- blok docelowy ^abc\n"_s},
                        {u"Źródło.md"_s, u"- [[Cel]] i [[Cel#^abc]] oraz [[Inna]]\n"_s},
                        {u"Inna.md"_s, u"- inna strona\n"_s}});
        BacklinksModel linked;
        linked.setWorkspace(ws.get());
        linked.setPath(u"Cel.md"_s);
        linked.refreshNow();
        QCOMPARE(linked.refCount(), 1);
        const auto html = [&linked] { return linked.data(linked.index(1), BacklinksModel::HtmlRole).toString(); };
        QVERIFY(html().contains(u"blok docelowy"_s));
        QSignalSpy refreshed(&linked, &WorkspaceListModel::refreshed);

        // Typing in the page outside the block the row shows: nothing to compute.
        QVERIFY(ws->writeFile(u"Cel.md"_s, u"- strona celu, zmieniona\n- blok docelowy ^abc\n"_s));
        QTest::qWait(400); // past the refresh delay (120 ms)
        QCOMPARE(refreshed.size(), 0);

        // The block the row shows: its new text.
        QVERIFY(ws->writeFile(u"Cel.md"_s, u"- strona celu, zmieniona\n- blok poprawiony ^abc\n"_s));
        QTRY_VERIFY(html().contains(u"blok poprawiony"_s));
        QVERIFY(!html().contains(u"blok docelowy"_s));

        // The page's icon, in front of the links to it.
        const QString withoutIcon = html();
        QVERIFY(ws->writeFile(u"Cel.md"_s,
                              u"---\nicon: 🚀\n---\n- strona celu, zmieniona\n- blok poprawiony ^abc\n"_s));
        QTRY_VERIFY(html() != withoutIcon);

        // Another page the row links to: its icon too.
        const QString beforeOther = html();
        QVERIFY(ws->writeFile(u"Inna.md"_s, u"---\nicon: 🌳\n---\n- inna strona\n"_s));
        QTRY_VERIFY(html() != beforeOther);
        // …but not its text, which the row does not show.
        const qsizetype count = refreshed.size();
        QVERIFY(ws->writeFile(u"Inna.md"_s, u"---\nicon: 🌳\n---\n- inna strona, zmieniona\n"_s));
        QTest::qWait(400);
        QCOMPARE(refreshed.size(), count);
    }

    // A block's macro of an extension shows in the linked references what it shows in the editor:
    // the placeholder while the extension waits for approval, then its value (computed after the
    // frame), again when what it read changes — though the references themselves do not.
    void referencesShowMacros()
    {
        const QString extension = u"Rozszerzenia/Licznik.md"_s;
        auto ws = open({{extension, u"---\ntags: [rozszerzenie]\n---\n```luau\n"
                                    "brulion.macro(\"waga\", function(ctx)\n"
                                    "    local text = brulion.read(\"Waga\") or \"\"\n"
                                    "    return brulion.ui.heading((text:match(\"(%d+) kg\") or \"?\") .. \" kg\")\n"
                                    "end)\n"
                                    "brulion.macro(\"znaki\", function(ctx) return \"<i>a & b</i>\" end)\n"
                                    "```\n"_s},
                        {u"Waga.md"_s, u"- 82 kg\n"_s},
                        {u"Cel.md"_s, u"- strona celu\n"_s},
                        {u"Źródło.md"_s, u"- [[Cel]]: waga {{ext:licznik/waga}}, `{{ext:licznik/waga}}`\n"_s}});
        QTRY_VERIFY(!ws->extensions()->pageState(extension).isEmpty());
        BacklinksModel linked;
        linked.setWorkspace(ws.get());
        linked.setPath(u"Cel.md"_s);
        linked.refreshNow();
        QCOMPARE(linked.refCount(), 1);
        const auto html = [&linked] { return linked.data(linked.index(1), BacklinksModel::HtmlRole).toString(); };
        QVERIFY2(html().contains(u"uruchomić?"_s), qPrintable(html()));
        // In a code span a macro is text.
        QVERIFY2(html().contains(u"<code"_s) && html().contains(u"{{ext:licznik/waga}}"_s), qPrintable(html()));
        // The copied blocks' HTML: a placeholder is the macro as written.
        const QString copied = u"- waga {{ext:licznik/waga}}, `{{ext:licznik/waga}}` {{ext:licznik/znaki}}\n"_s;
        QVERIFY(ws->renderHtml(copied, u"Źródło.md"_s).contains(u"waga {{ext:licznik/waga}}"_s));

        ws->extensions()->approve(extension);
        QTRY_VERIFY2(html().contains(u"82 kg"_s), qPrintable(html()));
        QVERIFY(!html().contains(u"uruchomić?"_s));
        // The value is computed at once for the clipboard, escaped; code stays text.
        const QString clipboard = ws->renderHtml(copied, u"Źródło.md"_s);
        QVERIFY2(clipboard.contains(u"82 kg"_s), qPrintable(clipboard));
        QVERIFY2(clipboard.contains(u"&lt;i&gt;a &amp; b&lt;/i&gt;"_s), qPrintable(clipboard));
        QVERIFY2(!clipboard.contains(u"<i>"_s), qPrintable(clipboard));
        QVERIFY2(clipboard.contains(u"{{ext:licznik/waga}}"_s), qPrintable(clipboard));

        // The note the macro read changes (no reference does): the row shows the new value.
        QVERIFY(ws->writeFile(u"Waga.md"_s, u"- 81 kg\n"_s));
        QTRY_VERIFY2(html().contains(u"81 kg"_s), qPrintable(html()));
        QCOMPARE(linked.refCount(), 1);

        // Hidden: the value waits until the list is shown again.
        linked.setActive(false);
        QVERIFY(ws->writeFile(u"Waga.md"_s, u"- 80 kg\n"_s));
        QTRY_VERIFY(linked.isStale());
        QVERIFY(html().contains(u"81 kg"_s));
        linked.setActive(true);
        QTRY_VERIFY2(html().contains(u"80 kg"_s), qPrintable(html()));
    }

    // A list that is not active (its view kept hidden) computes nothing when notes change: it only
    // goes stale, and is computed at once when it becomes active again. Its first fill and changes
    // of its own properties are computed while inactive too.
    void inactiveListsGoStale()
    {
        auto ws = open({{u"Alfa.md"_s, u"- a\n"_s}, {u"Beta.md"_s, u"- b\n"_s}});
        PageListModel model;
        model.setActive(false);
        QSignalSpy refreshed(&model, &WorkspaceListModel::refreshed);
        model.setWorkspace(ws.get()); // the first fill
        QTRY_COMPARE(model.rowCount(), 2);
        QTest::qWait(200);
        const qsizetype filled = refreshed.size();
        QVERIFY(!model.isStale());

        QVERIFY(ws->writeFile(u"Gamma.md"_s, u"- g\n"_s));
        QVERIFY(ws->writeFile(u"Alfa.md"_s, u"- a, zmieniona\n"_s));
        QTest::qWait(400); // past the refresh delay (120 ms)
        QCOMPARE(refreshed.size(), filled);
        QCOMPARE(model.rowCount(), 2);
        QVERIFY(model.isStale());

        // Shown again: computed before anything reads it.
        QSignalSpy activeChanged(&model, &WorkspaceListModel::activeChanged);
        model.setActive(true);
        QCOMPARE(activeChanged.size(), 1);
        QCOMPARE(refreshed.size(), filled + 1);
        QVERIFY(!model.isStale());
        QCOMPARE(column(model, "title"), (QStringList{u"Alfa"_s, u"Beta"_s, u"Gamma"_s}));

        // Active: changes follow as before (after the delay).
        QVERIFY(ws->writeFile(u"Delta.md"_s, u"- d\n"_s));
        QTRY_COMPARE(model.rowCount(), 4);

        // Hidden again with nothing changed: shown again, nothing is computed.
        QTest::qWait(200);
        model.setActive(false);
        const qsizetype before = refreshed.size();
        model.setActive(true);
        QCOMPARE(refreshed.size(), before);

        // The model's own properties are computed while inactive (the view's filter field).
        model.setActive(false);
        model.setFilter(u"gam"_s);
        QTRY_COMPARE(column(model, "title"), (QStringList{u"Gamma"_s}));

        // The other lists of the kept views (Journal, Search) follow the same rule.
        JournalListModel days;
        days.setActive(false);
        days.setWorkspace(ws.get());
        QTRY_COMPARE(days.rowCount(), 1); // today, before its file exists
        QTest::qWait(200);
        QVERIFY(ws->writeFile(u"journals/2026-10-13.md"_s, u"- wczoraj\n"_s));
        QTest::qWait(400);
        QCOMPARE(days.rowCount(), 1);
        days.setActive(true);
        QCOMPARE(days.rowCount(), 2);
    }

    // ---- Search ---------------------------------------------------------------------------------

    void searchResults()
    {
        auto ws = open({
                { u"Projekty/Remont mieszkania.md"_s, u"- kafelki do łazienki\n- remont kuchni w listopadzie\n"_s },
                { u"Żółw.md"_s, u"- karmić żółwia sałatą\n"_s },
                { u"journals/2026-10-13.md"_s, u"- zadzwonić do fachowca od remontu\n"_s },
        });
        SearchResultModel model;
        model.setWorkspace(ws.get());
        model.setQuery(u"remont"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        QCOMPARE(model.totalCount(), 2);
        QCOMPARE(model.terms(), QStringList{ u"remont"_s });
        const QVariantMap first = model.get(0);
        QCOMPARE(first.value(u"path"_s).toString(), u"Projekty/Remont mieszkania.md"_s); // title match first
        QCOMPARE(markedText(first.value(u"title"_s).toString(), first.value(u"titleMatches"_s).toList()), u"Remont"_s);
        const int journalRow = column(model, "journalDate").indexOf(u"2026-10-13"_s);
        QVERIFY(journalRow >= 0);
        const QVariantMap j = model.get(journalRow);
        QCOMPARE(j.value(u"line"_s).toInt(), 0);
        QCOMPARE(markedText(j.value(u"excerpt"_s).toString(), j.value(u"excerptMatches"_s).toList()), u"remont"_s);

        model.setScope(u"pages"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{ u"Projekty/Remont mieszkania.md"_s });
        QCOMPARE(model.totalCount(), 2);
        model.setScope(u"journals"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{ u"journals/2026-10-13.md"_s });
        model.setScope(u"all"_s);
        model.setFolder(u"Projekty"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 1);
        QCOMPARE(model.folders().size(), 2); // "Projekty" and "journals"
        model.setFolder(QString());

        // Without diacritics; the results follow the vault.
        model.setQuery(u"zolw"_s);
        model.refreshNow();
        QCOMPARE(column(model, "title"), QStringList{ u"Żółw"_s });
        QCOMPARE(markedText(u"Żółw"_s, value(model, 0, "titleMatches").toList()), u"Żółw"_s);
        QVERIFY(ws->writeFile(u"Notatki/Żółwie.md"_s, u"- żółwie lądowe\n"_s));
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        model.setQuery(u"   "_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 0);
    }

    // A table row in an excerpt reads as its cells (no pipes, no formula, no delimiter row), and a
    // note's other matching lines are counted: "+N more in this note" (docs/UX-BENCHMARK.md "Round 1"
    // gap 12).
    void searchExcerptReadableAndMoreMatches()
    {
        auto ws = open({
                { u"Remont.md"_s, u"# Remont\n\n| Rzecz | Cena | Ilość | Razem |\n|---|---:|---:|---|\n"
                                  u"| Farba (galon) | 45 | 6 | =[Cena]*[Ilość] |\n\n- farba do kuchni\n"
                                  u"- kupić farbę i wałek\n- zażółć gęślą jaźń\n"_s },
        });
        SearchResultModel model;
        model.setWorkspace(ws.get());
        model.setQuery(u"farba"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 1);
        const QVariantMap hit = model.get(0);
        const QString excerpt = hit.value(u"excerpt"_s).toString();
        QVERIFY2(!excerpt.contains(u'|') && !excerpt.contains(u"=["_s) && !excerpt.contains(u"---"_s), qPrintable(excerpt));
        QVERIFY2(excerpt.contains(u"Farba (galon) · 45 · 6"_s), qPrintable(excerpt));
        QCOMPARE(markedText(excerpt, hit.value(u"excerptMatches"_s).toList()).left(5).toLower(), u"farba"_s);
        // Besides the table's row (the excerpt's): "farba do kuchni" ("farbę" does not begin with
        // the word typed).
        QCOMPARE(hit.value(u"moreMatches"_s).toInt(), 1);
        // With a palette (the new look): rendered, the words found tinted as the find bar tints them.
        QCOMPARE(hit.value(u"excerptMarkedHtml"_s).toString(), QString());
        // The words found in the text's own ink on the tint (round 5: the excerpt's muted ink on it
        // was 3.8:1).
        model.setPalette({{u"highlightBackground"_s, u"#ffcc00"_s},
                          {u"highlightForeground"_s, u"#1f2430"_s},
                          {u"link"_s, u"#2c6aa3"_s}});
        model.refreshNow();
        const QString marked = model.get(0).value(u"excerptMarkedHtml"_s).toString();
        QVERIFY2(marked.contains(u"background-color:#ffcc00;color:#1f2430"_s) && !marked.contains(u'|'), qPrintable(marked));

        // "+1 more in this note" unfolded (round 4): the other line, its number in the note and its
        // text rendered with the word marked; nothing for a row out of range or a limit of 0.
        const QVariantList more = model.moreMatchLines(0);
        QCOMPARE(more.size(), 1);
        const QVariantMap other = more.first().toMap();
        QCOMPARE(other.value(u"line"_s).toInt(), 6);
        QCOMPARE(other.value(u"excerpt"_s).toString(), u"farba do kuchni"_s);
        const QString otherHtml = other.value(u"html"_s).toString();
        QVERIFY2(otherHtml.contains(u"background-color:#ffcc00;color:#1f2430"_s) && otherHtml.contains(u"kuchni"_s),
                 qPrintable(otherHtml));
        QVERIFY(model.moreMatchLines(1).isEmpty());
        QVERIFY(model.moreMatchLines(-1).isEmpty());
        QVERIFY(model.moreMatchLines(0, 0).isEmpty());
        // Without a palette: the plain line only.
        model.setPalette({});
        model.refreshNow();
        const QVariantMap plain = model.moreMatchLines(0).value(0).toMap();
        QCOMPARE(plain.value(u"excerpt"_s).toString(), u"farba do kuchni"_s);
        QCOMPARE(plain.value(u"html"_s).toString(), QString());
    }

    // A note's excerpt rendered as the note renders it (SearchResultModel's excerptHtml, for the
    // view drawn by Atrament in the new look): its date chip and tag drawn, not as typed, the
    // matches where the rendered text shows them (one in a tag: the tag whole); only with a
    // palette (none: nothing rendered), never an attachment's.
    void searchExcerptRendered()
    {
        auto ws = open({
                { u"Dom.md"_s, u"- zamówić farbę na remont 📅 2026-10-16 #remont\n"_s },
                { u"Kuchnia.md"_s, u"- TODO remont kuchni\n"_s },
        });
        SearchResultModel model;
        model.setWorkspace(ws.get());
        model.setQuery(u"remont"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        const int kitchen = column(model, "path").indexOf(u"Kuchnia.md"_s);
        QVERIFY(kitchen >= 0);
        const int home = 1 - kitchen;
        QCOMPARE(value(model, home, "excerpt").toString(), u"zamówić farbę na remont 📅 2026-10-16 #remont"_s);
        QCOMPARE(value(model, home, "excerptHtml").toString(), QString());
        QVERIFY(value(model, home, "excerptHtmlMatches").toList().isEmpty());
        QSignalSpy palette(&model, &SearchResultModel::paletteChanged);
        QSignalSpy locale(&model, &SearchResultModel::localeChanged);
        // (Rendered by themselves: a new palette or language runs the search again.)
        model.setPalette({ { u"tagFg"_s, u"#6a4bd6"_s }, { u"dueFg"_s, u"#123456"_s } });
        model.setPalette({ { u"tagFg"_s, u"#6a4bd6"_s }, { u"dueFg"_s, u"#123456"_s } });
        QCOMPARE(palette.count(), 1);
        QCOMPARE(model.palette().value(u"tagFg"_s).toString(), u"#6a4bd6"_s);
        QTRY_VERIFY(!value(model, home, "excerptHtml").toString().isEmpty());
        model.setLocale(u"en"_s);
        model.setLocale(u"en"_s);
        QCOMPARE(locale.count(), 1);
        QCOMPARE(model.locale(), u"en"_s);
        QTRY_VERIFY(value(model, home, "excerptHtml").toString().contains(u"Oct"_s));
        const QString html = value(model, home, "excerptHtml").toString();
        QVERIFY2(html.contains(u"#6a4bd6"_s) && html.contains(u"#123456"_s), qPrintable(html));
        const brulion::markdown::RenderedText rt = brulion::markdown::renderedTextFromHtml(html);
        QVERIFY2(!rt.text.contains(u"2026-10-16"_s), qPrintable(rt.text)); // the chip's date in words
        QVERIFY2(rt.text.startsWith(u"zamówić farbę na remont"_s) && rt.text.contains(u"📅"_s), qPrintable(rt.text));
        QCOMPARE(markedText(rt.text, value(model, home, "excerptHtmlMatches").toList()),
                 u"remont| #remont "_s); // (the tag whole, its pill's padding too)
        // A task's marker is not drawn (no box to tick in a result); the match then at the start.
        const brulion::markdown::RenderedText task =
                brulion::markdown::renderedTextFromHtml(value(model, kitchen, "excerptHtml").toString());
        QVERIFY2(task.text.startsWith(u"remont kuchni"_s), qPrintable(task.text));
        QCOMPARE(markedText(task.text, value(model, kitchen, "excerptHtmlMatches").toList()), u"remont"_s);
        // Another language: the chip's date in it.
        model.setLocale(u"pl"_s);
        QTRY_VERIFY(value(model, home, "excerptHtml").toString().contains(u"paź"_s));
        // The palette gone: plain excerpts again.
        model.setPalette({});
        model.refreshNow();
        QCOMPARE(value(model, home, "excerptHtml").toString(), QString());
    }

    void searchRealMatchesBeforeTypos()
    {
        // The sample notebook: "zolw" is a prefix of "żółwia" in a long day, and one letter away
        // from "Żółć" in a short one, which the index's BM25 score ranks higher.
        auto ws = open({
                { u"journals/2026-10-07.md"_s,
                  u"- Początek remontu! #projekt/dom\n- [x] Wybrać kolor ścian w salonie\n"
                  u"- Skończona „Ferdydurke” — [[Książki 2026]]\n- Żółć, ćma, źdźbło, łąka — Brulion lubi polskie znaki.\n"_s },
                { u"journals/2026-10-14.md"_s,
                  u"- Pierwszy dzień z [[Witaj w Brulionie|Brulionem]] #przewodnik\n"
                  u"- [ ] Przejrzeć [[Remont mieszkania]] i zamówić farbę 📅 2026-10-16\n"
                  u"- Spotkanie z ekipą remontową ⏰ 2026-10-15 17:30\n"
                  u"- Przeczytane dziś: 40 stron „Lalki” — [[Książki 2026]]\n"
                  u"- Pomysł na obiad: [[Przepisy#Pierogi ruskie|pierogi ruskie]] #pomysł\n"
                  u"  - albo żurek, jeśli będzie zakwas\n"
                  u"- Szybkie notatki (Ctrl+Shift+N, na telefonie skrót na ikonie Brulionu) trafiają właśnie tutaj.\n"
                  u"- Plan na wieczór\n  - Nakarmić żółwia Franka\n"_s },
        });
        SearchResultModel model;
        model.setWorkspace(ws.get());
        model.setQuery(u"zolw"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), (QStringList{ u"journals/2026-10-14.md"_s, u"journals/2026-10-07.md"_s }));
        QCOMPARE(markedText(value(model, 0, "excerpt").toString(), value(model, 0, "excerptMatches").toList()), u"żółw"_s);
        QVERIFY(value(model, 1, "excerptMatches").toList().isEmpty()); // the typo-tolerant hit, last
    }

    // Attachments in the search (docs/UI.md "Searching attachments"): a PDF of tests/data found at
    // its page with the viewer's search text, merged with the notes by what was typed; the scope
    // "attachments" and the query's own filters (in:pdf, in:notes, w:dziennik); the rows follow the
    // attachments' text as it is read.
    void searchAttachments()
    {
        if (!brulion::platform::pdfTextAvailable())
            QSKIP("this build reads no PDF text");
        const QString root = m_tmp.filePath(u"vault-%1"_s.arg(++m_n));
        QVERIFY(writeRaw(root + u"/Notatka o żółwiach.md"_s, "- żółw w notatce\n"));
        QVERIFY(writeRaw(root + u"/journals/2026-10-13.md"_s, "- widziałem żółwia\n"));
        QFile pdf(QStringLiteral(BRULION_TEST_DATA) + u"/pdf/wyklad.pdf"_s);
        QVERIFY(pdf.open(QIODevice::ReadOnly));
        QVERIFY(writeRaw(root + u"/assets/Wykład 3.pdf"_s, pdf.readAll()));
        auto ws = std::make_unique<Workspace>();
        ws->setClock([this] { return m_now; });
        ws->setAttachmentCacheDir(root + u"-cache"_s);
        QVERIFY(ws->open(root, root + u"-state"_s));
        ws->finishIndexing();
        SearchResultModel model;
        model.setWorkspace(ws.get());
        model.setQuery(u"zolw"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2); // (the PDF is not read yet)
        QSignalSpy refreshed(&model, &SearchResultModel::refreshed);
        ws->attachments()->start(0);
        // The rows follow the attachments' text once it is read.
        QVERIFY(QTest::qWaitFor([&] { return model.rowCount() == 3; }, 60000 * BRULION_TEST_SLOWDOWN));
        QVERIFY(refreshed.count() > 0);
        const int row = column(model, "path").indexOf(u"assets/Wykład 3.pdf"_s);
        QVERIFY(row >= 0);
        const QVariantMap hit = model.get(row);
        QCOMPARE(hit.value(u"kind"_s).toString(), u"pdf"_s);
        QCOMPARE(hit.value(u"page"_s).toInt(), 3);
        QCOMPARE(hit.value(u"pageCount"_s).toInt(), 3);
        QCOMPARE(hit.value(u"matchedPages"_s).toInt(), 1);
        QCOMPARE(hit.value(u"title"_s).toString(), u"Wykład 3.pdf"_s);
        QCOMPARE(hit.value(u"folder"_s).toString(), u"assets"_s);
        QCOMPARE(hit.value(u"find"_s).toString(), u"żółw"_s);
        QCOMPARE(hit.value(u"ocr"_s).toBool(), false);
        QCOMPARE(markedText(hit.value(u"excerpt"_s).toString(), hit.value(u"excerptMatches"_s).toList()), u"żółw"_s);
        QCOMPARE(value(model, column(model, "kind").indexOf(u"note"_s), "page").toInt(), 0);
        QCOMPARE(model.attachmentCount(), 1);
        QVERIFY(!model.queryFiltered());
        // With a palette the notes' excerpts are rendered, never the PDF's (its text is not Markdown).
        model.setPalette({ { u"tagFg"_s, u"#6a4bd6"_s } });
        model.refreshNow();
        QCOMPARE(value(model, row, "excerptHtml").toString(), QString());
        QVERIFY(!value(model, column(model, "kind").indexOf(u"note"_s), "excerptHtml").toString().isEmpty());
        model.setPalette({});

        // The scope.
        model.setScope(u"attachments"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{u"assets/Wykład 3.pdf"_s});
        QCOMPARE(model.totalCount(), 3);
        model.setScope(u"pages"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{u"Notatka o żółwiach.md"_s});
        model.setScope(u"all"_s);

        // The query's filters (its words only highlighted).
        model.setQuery(u"in:pdf zolw"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{u"assets/Wykład 3.pdf"_s});
        QVERIFY(model.queryFiltered());
        QCOMPARE(model.terms(), QStringList{u"zolw"_s});
        model.setQuery(u"zolw in:notes"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        QVERIFY(!column(model, "kind").contains(u"pdf"_s));
        model.setQuery(u"w:dziennik zolw"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{u"journals/2026-10-13.md"_s});
        model.setQuery(u"in:pictures zolw"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 0);
        QCOMPARE(model.totalCount(), 0);
        // Only filters: nothing searched.
        model.setQuery(u"in:pdf"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 0);

        // The file's name; a phrase on page 1.
        model.setQuery(u"wyklad"_s);
        model.refreshNow();
        QVERIFY(column(model, "path").contains(u"assets/Wykład 3.pdf"_s));
        model.setQuery(u"gesla jazn"_s);
        model.refreshNow();
        QCOMPARE(value(model, 0, "page").toInt(), 1);
        QCOMPARE(value(model, 0, "find").toString(), u"gesla jazn"_s);

        // Turned off: notes only.
        ws->attachments()->setEnabled(false);
        model.setQuery(u"zolw"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        ws->close();
    }

    // Documents in the search (docs/UI.md "Searching attachments"): a DOCX and a PPTX found by their
    // text — "document" / "presentation" rows with the slide or part, no PDF renderer needed —, the
    // `in:documents` filter and the scope; `in:pdf` leaves them out.
    void searchDocuments()
    {
        const QString root = m_tmp.filePath(u"vault-%1"_s.arg(++m_n));
        QVERIFY(writeRaw(root + u"/Notatka o żółwiach.md"_s, "- żółw w notatce\n"));
        const auto xml = [](const QString &path, const QString &text) { return brulion::io::FileEntry{path, text.toUtf8()}; };
        const QString w = u"xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'"_s;
        const QString a = u"xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' "
                          "xmlns:p='http://schemas.openxmlformats.org/presentationml/2006/main'"_s;
        QVERIFY(writeRaw(root + u"/assets/Umowa.docx"_s,
                         brulion::io::writeZip({xml(u"word/document.xml"_s,
                                                    u"<w:document "_s + w + u"><w:body><w:p><w:r><w:t>Gęsiego przez żółwią łąkę</w:t></w:r></w:p></w:body></w:document>"_s)})));
        QVERIFY(writeRaw(root + u"/assets/Wykład.pptx"_s,
                         brulion::io::writeZip(
                                 {xml(u"ppt/slides/slide1.xml"_s, u"<p:sld "_s + a + u"><a:p><a:r><a:t>Wstęp</a:t></a:r></a:p></p:sld>"_s),
                                  xml(u"ppt/slides/slide2.xml"_s, u"<p:sld "_s + a + u"><a:p><a:r><a:t>Żółw i zając</a:t></a:r></a:p></p:sld>"_s)})));
        auto ws = std::make_unique<Workspace>();
        ws->setClock([this] { return m_now; });
        ws->setAttachmentCacheDir(root + u"-cache"_s);
        QVERIFY(ws->open(root, root + u"-state"_s));
        ws->finishIndexing();
        SearchResultModel model;
        model.setWorkspace(ws.get());
        model.setQuery(u"zolw"_s);
        model.refreshNow();
        ws->attachments()->start(0);
        const bool read = QTest::qWaitFor([&] { return model.rowCount() == 3; }, 60000 * BRULION_TEST_SLOWDOWN);
        QVERIFY2(read, qPrintable(column(model, "path").join(u"|"_s) + u" state "_s + ws->attachments()->state()));
        const QVariantMap doc = model.get(column(model, "path").indexOf(u"assets/Umowa.docx"_s));
        QCOMPARE(doc.value(u"kind"_s).toString(), u"document"_s);
        QCOMPARE(doc.value(u"page"_s).toInt(), 1);
        QCOMPARE(doc.value(u"pageCount"_s).toInt(), 1);
        QCOMPARE(doc.value(u"title"_s).toString(), u"Umowa.docx"_s);
        QCOMPARE(doc.value(u"folder"_s).toString(), u"assets"_s);
        QVERIFY(doc.value(u"excerpt"_s).toString().contains(u"żółwią"_s));
        QVERIFY(!doc.value(u"find"_s).toString().isEmpty());
        QCOMPARE(doc.value(u"ocr"_s).toBool(), false);
        const QVariantMap slides = model.get(column(model, "path").indexOf(u"assets/Wykład.pptx"_s));
        QCOMPARE(slides.value(u"kind"_s).toString(), u"presentation"_s);
        QCOMPARE(slides.value(u"page"_s).toInt(), 2);
        QCOMPARE(slides.value(u"pageCount"_s).toInt(), 2);
        QCOMPARE(model.attachmentCount(), 2);
        // The filters and the scope.
        model.setQuery(u"in:documents zolw"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        QVERIFY(!column(model, "kind").contains(u"note"_s));
        model.setQuery(u"w:dokumenty zolw"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        model.setQuery(u"in:pdf zolw"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 0);
        model.setQuery(u"zolw"_s);
        model.setScope(u"attachments"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        model.setScope(u"pages"_s);
        model.refreshNow();
        QCOMPARE(column(model, "path"), QStringList{u"Notatka o żółwiach.md"_s});
        // By the name.
        model.setScope(u"all"_s);
        model.setQuery(u"umowa"_s);
        model.refreshNow();
        QVERIFY(column(model, "path").contains(u"assets/Umowa.docx"_s));
        ws->close();
    }

    // ---- History ---------------------------------------------------------------------------------

    void historyList()
    {
        auto ws = open({ { u"Notatka.md"_s, u"- wersja 1\n"_s } });
        brulion::HistoryPolicy policy = ws->vault()->history()->policy();
        policy.throttleSeconds = 0;
        ws->vault()->history()->setPolicy(policy);
        HistoryModel model;
        model.setWorkspace(ws.get());
        model.setPath(u"Notatka.md"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 0);
        QCOMPARE(model.currentText(), u"- wersja 1\n"_s);
        QVERIFY(model.exists());

        QVERIFY(ws->writeFile(u"Notatka.md"_s, u"- wersja 2 zażółć\n"_s));
        m_now = m_now.addSecs(600);
        QVERIFY(ws->writeFile(u"Notatka.md"_s, u"- wersja 3\n"_s));
        model.refreshNow();
        QCOMPARE(model.rowCount(), 2);
        QCOMPARE(model.textAt(0), u"- wersja 2 zażółć\n"_s); // newest first
        QCOMPARE(model.textAt(1), u"- wersja 1\n"_s);
        QCOMPARE(value(model, 0, "reason").toString(), u"user"_s);
        QCOMPARE(value(model, 0, "reasonLabel").toString(), HistoryModel::reasonLabel(u"user"_s));
        QCOMPARE(value(model, 0, "newest").toBool(), true);
        QCOMPARE(value(model, 1, "newest").toBool(), false);
        QCOMPARE(value(model, 0, "day").toString(), u"Today"_s);
        QVERIFY(!value(model, 0, "clock").toString().isEmpty());
        QCOMPARE(value(model, 1, "sizeLabel").toString(), u"11 B"_s);
        QCOMPARE(model.currentText(), u"- wersja 3\n"_s);

        // Restoring keeps the replaced text as a version.
        QVERIFY(model.restore(1));
        QCOMPARE(ws->readFile(u"Notatka.md"_s), u"- wersja 1\n"_s);
        QCOMPARE(model.currentText(), u"- wersja 1\n"_s);
        QCOMPARE(model.textAt(0), u"- wersja 3\n"_s);
        QCOMPARE(model.rowCount(), 3);
        QCOMPARE(model.rowOf(model.get(2).value(u"id"_s).toString()), 2);
        QVERIFY(!model.restore(7));

        // A deleted page keeps its versions.
        QVERIFY(!ws->deletePage(u"Notatka.md"_s).isEmpty());
        model.refreshNow();
        QVERIFY(!model.exists());
        QCOMPARE(model.currentText(), QString());
        QVERIFY(model.rowCount() >= 3);
        QVERIFY(model.restore(0));
        QVERIFY(ws->exists(u"Notatka.md"_s));
    }

    void historyOfCommandLineEdits()
    {
        // brulion-cli writes with the History reason "cli" (an AI agent's edits can be found and
        // undone in the app's history).
        auto ws = open({{u"Dziennik.md"_s, u"- rano\n"_s}});
        ws->vault()->setHistoryReason(u"cli"_s);
        QVERIFY(ws->writeFile(u"Dziennik.md"_s, u"- rano\n- od agenta: żółw\n"_s));
        HistoryModel model;
        model.setWorkspace(ws.get());
        model.setPath(u"Dziennik.md"_s);
        model.refreshNow();
        QCOMPARE(model.rowCount(), 1);
        QCOMPARE(value(model, 0, "reason").toString(), u"cli"_s);
        QCOMPARE(value(model, 0, "reasonLabel").toString(), u"Replaced from the command line (agent)"_s);
        QCOMPARE(value(model, 0, "reasonIcon").toString(), u"terminal"_s);
        QVERIFY(QFile::exists(QStringLiteral(BRULION_TEST_DATA "/../../assets/icons/terminal.svg"))); // Lucide, ISC
        QCOMPARE(HistoryModel::reasonLabel(u"cli"_s) == HistoryModel::reasonLabel(u"user"_s), false);
    }

    // ---- Outline ----------------------------------------------------------------------------------

    void outlineFollowsTheBlocks()
    {
        QStandardItemModel blocks;
        blocks.setItemRoleNames({ { Qt::UserRole + 1, "headingLevel" }, { Qt::UserRole + 2, "plainText" },
                                  { Qt::UserRole + 3, "view" }, { Qt::UserRole + 4, "line" } });
        const auto add = [&blocks](int level, const QString &text, const QString &view, int line) {
            auto *item = new QStandardItem;
            item->setData(level, Qt::UserRole + 1);
            item->setData(text, Qt::UserRole + 2);
            item->setData(view, Qt::UserRole + 3);
            item->setData(line, Qt::UserRole + 4);
            blocks.appendRow(item);
        };
        add(0, u"wstęp"_s, u"text"_s, 0);
        add(2, u"Plan dnia"_s, u"heading"_s, 2);
        add(0, u"- punkt"_s, u"text"_s, 3);
        add(3, u"Zakupy  na  jutro"_s, u"heading"_s, 5);
        add(2, u"  "_s, u"heading"_s, 7); // empty heading: skipped
        add(1, u"## w kodzie"_s, u"code"_s, 9); // not a heading view
        OutlineModel outline;
        outline.setSource(&blocks);
        QCOMPARE(outline.count(), 2);
        QCOMPARE(column(outline, "text"), (QStringList{ u"Plan dnia"_s, u"Zakupy na jutro"_s }));
        QCOMPARE(column(outline, "depth"), (QStringList{ u"0"_s, u"1"_s }));
        QCOMPARE(column(outline, "row"), (QStringList{ u"1"_s, u"3"_s }));
        QCOMPARE(outline.entryForSourceRow(0), -1);
        QCOMPARE(outline.entryForSourceRow(2), 0);
        QCOMPARE(outline.entryForSourceRow(10), 1);

        // Typing in a heading updates in place; a new heading resets.
        QSignalSpy resets(&outline, &QAbstractItemModel::modelReset);
        blocks.item(1)->setData(u"Plan dnia — środa"_s, Qt::UserRole + 2);
        QTRY_COMPARE(column(outline, "text").first(), u"Plan dnia — środa"_s);
        QCOMPARE(resets.size(), 0);
        add(1, u"Tytuł"_s, u"heading"_s, 11);
        QTRY_COMPARE(outline.count(), 3);
        QCOMPARE(column(outline, "depth"), (QStringList{ u"1"_s, u"2"_s, u"0"_s }));
        // A change of other roles only (the editor's html rendered again after an index change, a
        // selection, a fold): the outline does not read every row again.
        QSignalSpy outlineChanged(&outline, &QAbstractItemModel::dataChanged);
        {
            const QSignalBlocker quiet(&blocks);
            blocks.item(1)->setData(u"Plan bez sygnału"_s, Qt::UserRole + 2); // seen only when rebuilt
        }
        Q_EMIT blocks.dataChanged(blocks.index(0, 0), blocks.index(blocks.rowCount() - 1, 0), {Qt::UserRole + 9});
        QCoreApplication::processEvents();
        QCOMPARE(column(outline, "text").first(), u"Plan dnia — środa"_s);
        QCOMPARE(outlineChanged.size(), 0);
        // Its roles: rebuilt.
        Q_EMIT blocks.dataChanged(blocks.index(1, 0), blocks.index(1, 0), {Qt::UserRole + 2});
        QTRY_COMPARE(column(outline, "text").first(), u"Plan bez sygnału"_s);
        outline.setSource(nullptr);
        QCOMPARE(outline.count(), 0);
    }

    // ---- A big notebook -------------------------------------------------------------------------------

    void manyNotes()
    {
        // Thousands of pages and journals: every list builds in one pass (no per-page queries).
        QHash<QString, QString> files;
        for (int i = 0; i < 2500; ++i)
            files.insert(u"Notatki/Strona %1.md"_s.arg(i), u"- [[Strona %1]] #źródło zażółć gęślą jaźń\n"_s.arg((i + 1) % 2500));
        for (int d = 1; d <= 1200; ++d)
            files.insert(u"journals/%1.md"_s.arg(QDate(2026, 10, 14).addDays(-d).toString(Qt::ISODate)), u"- dzień %1 [[Strona 7]]\n"_s.arg(d));
        auto ws = open(files);
        brulion::test::CpuTimer timer; // this thread's work: a stalled runner does not count
        timer.start();
        PageListModel pages;
        pages.setWorkspace(ws.get());
        pages.setSortKey(u"backlinks"_s);
        pages.setDescending(true);
        pages.refreshNow();
        QCOMPARE(pages.rowCount(), 2500);
        QCOMPARE(pages.get(0).value(u"title"_s).toString(), u"Strona 7"_s); // 1 page + 1200 journals
        QCOMPARE(pages.get(0).value(u"backlinks"_s).toInt(), 1201);
        JournalListModel journals;
        journals.setWorkspace(ws.get());
        journals.refreshNow();
        QCOMPARE(journals.rowCount(), 1201);
        BacklinksModel refs;
        refs.setWorkspace(ws.get());
        refs.setPath(u"Notatki/Strona 7.md"_s);
        refs.setLimit(50);
        refs.refreshNow();
        QCOMPARE(refs.refCount(), 1201);
        QCOMPARE(refs.hiddenCount(), 1201 - 50);
        QVERIFY(refs.rowCount() <= 100); // headers + 50 refs
        TagListModel tags;
        tags.setWorkspace(ws.get());
        tags.refreshNow();
        QCOMPARE(tags.get(0).value(u"tag"_s).toString(), u"źródło"_s);
        SearchResultModel search;
        search.setWorkspace(ws.get());
        search.setQuery(u"zazolc"_s);
        search.refreshNow();
        QCOMPARE(search.rowCount(), 100);
        QCOMPARE(search.totalCount(), 100);
        qInfo() << "lists of a big notebook built in" << timer.elapsed() << "ms";
        QVERIFY2(timer.elapsed() < 20000 * BRULION_TEST_SLOWDOWN, "the lists take far too long");
    }

    // Each reference is its block as the editor holds it (BlockDocument), rendered: found in the
    // indexed note without parsing all of it (BlockDocument::Locator) — nested items, a task, a
    // block in a quote, after frontmatter and page properties, CRLF and a byte order mark.
    void backlinksRenderEachBlockAsTheEditorHoldsIt()
    {
        auto ws = open({
                {u"Cel.md"_s, u"- cel\n"_s},
                {u"Lista.md"_s,
                 u"- Góra\n\t- środek z [[Cel]]\n\t\t- [ ] zadanie [[Cel]] **pilne** ^z1\n\t- obok\n- [[Cel]] na wierzchu\n"_s},
                {u"Dokument.md"_s, u"---\ntags: [żółty]\n---\nstatus:: szkic\n\n# Nagłówek o [[Cel]]\n\nAkapit\nw "
                                   u"dwóch liniach [[Cel]]\n\n"
                                   u"> cytat z [[Cel]]\n> dalej\n\n1. numer [[Cel]]\n   ciąg dalszy\n"_s},
                {u"Windows.md"_s, u"\uFEFF- pierwszy [[Cel]]\r\n  - drugi #cel\r\n\r\n- trzeci [[Cel|cel]]\r\n"_s},
        });
        BacklinksModel model;
        model.setWorkspace(ws.get());
        model.setToday(u"2026-10-14"_s);
        model.setPath(u"Cel.md"_s);
        model.refreshNow();
        int refs = 0;
        for (int i = 0; i < model.rowCount(); ++i) {
            const QVariantMap row = model.get(i);
            if (row.value(u"rowType"_s) != u"ref"_s)
                continue;
            ++refs;
            const QString path = row.value(u"path"_s).toString();
            brulion::markdown::RenderContext ctx = renderContext(ws->index(), path, QDate(2026, 10, 14),
                                                                 brulion::dates::UiLocale::Polish, brulion::markdown::Palette());
            ctx.taskCheckbox = false;
            const QString want = renderBlockAt(ws->readFile(path), row.value(u"line"_s).toInt(), ctx);
            QVERIFY(!want.isEmpty());
            QCOMPARE(row.value(u"html"_s).toString(), want);
        }
        QCOMPARE(refs, 10);
        QCOMPARE(model.refCount(), 10);
    }

    void backlinksOfABusyPage()
    {
        // Two years of daily notes, each a dozen blocks that mention [[Praca]] here and there: the
        // page's references (50 shown) are refreshed after every save anywhere in the notebook
        // (the editor saves while typing), so a refresh must not render every reference.
        QHash<QString, QString> files;
        files.insert(u"Praca.md"_s, u"# Praca\n- projekty\n"_s);
        files.insert(u"Inna.md"_s, u"- coś innego\n"_s);
        for (int d = 0; d < 730; ++d) {
            QString day;
            for (int b = 0; b < 12; ++b) {
                day += (b % 4 == 0) ? u"- [ ] Spotkanie w [[Praca]] o **budżecie** ⏰ 2026-10-20 09:00 #praca żółć %1\n"_s.arg(b)
                                    : u"- Notatka %1 z dnia: zażółć gęślą jaźń [[Inna]] `kod` ~~skreślone~~\n"_s.arg(b);
                day += u"  - podpunkt z [link](https://example.com) i ((abc))\n"_s;
            }
            files.insert(u"journals/%1.md"_s.arg(QDate(2026, 10, 14).addDays(-d).toString(Qt::ISODate)), day);
        }
        auto ws = open(files);
        BacklinksModel refs;
        refs.setWorkspace(ws.get());
        refs.setPath(u"Praca.md"_s);
        refs.setLimit(50);
        QElapsedTimer timer;
        timer.start();
        refs.refreshNow();
        const qint64 first = timer.elapsed();
        QCOMPARE(refs.refCount(), 730 * 3);
        QCOMPARE(refs.hiddenCount(), 730 * 3 - 50);
        QVERIFY(refs.get(1).value(u"html"_s).toString().contains(u"<b>budżecie</b>"_s));

        // A save in an unrelated note (typing elsewhere): the rows stay, the refresh is cheap —
        // the fastest of a few (a stall of the runner lengthens one refresh, not all of them).
        QSignalSpy resets(&refs, &QAbstractItemModel::modelReset);
        QSignalSpy changed(&refs, &QAbstractItemModel::dataChanged);
        qint64 again = std::numeric_limits<qint64>::max();
        for (int save = 0; save < 5; ++save) {
            QVERIFY(ws->writeFile(u"Inna.md"_s, u"- coś innego, dopisane %1\n"_s.arg(save)));
            timer.restart();
            refs.refreshNow();
            again = std::min(again, timer.nsecsElapsed());
        }
        QCOMPARE(resets.size(), 0);
        QCOMPARE(changed.size(), 0);
        QCOMPARE(refs.refCount(), 730 * 3);
        // What rendering every reference costs here: the same page's references without a limit
        // (a stall there only makes the bound below looser).
        BacklinksModel everyRef;
        everyRef.setWorkspace(ws.get());
        everyRef.setPath(u"Praca.md"_s);
        everyRef.setLimit(0);
        everyRef.refreshNow();
        timer.restart();
        everyRef.refreshNow();
        const qint64 everything = timer.nsecsElapsed();
        qInfo("references of a busy page: %lld ms, after an unrelated save %.2f ms, every one rendered %.2f ms", first,
              again / 1e6, everything / 1e6);

        // Editing a referencing block updates its row.
        const QString path = refs.get(1).value(u"path"_s).toString();
        QString content = ws->readFile(path);
        content.replace(u"**budżecie**"_s, u"*planie*"_s);
        QVERIFY(ws->writeFile(path, content));
        refs.refreshNow();
        QVERIFY2(refs.get(1).value(u"html"_s).toString().contains(u"<i>planie</i>"_s), qPrintable(refs.get(1).value(u"html"_s).toString()));
        QCOMPARE(resets.size(), 0);

        // Shown rows are rendered; showing more renders the next ones.
        refs.setLimit(100);
        refs.refreshNow();
        int refRows = 0;
        int rendered = 0;
        for (int i = 0; i < refs.rowCount(); ++i) {
            if (refs.get(i).value(u"rowType"_s) != u"ref"_s)
                continue;
            ++refRows;
            if (refs.get(i).value(u"html"_s).toString().contains(u"href=\"page:Praca\""_s))
                ++rendered;
        }
        QCOMPARE(refRows, 100);
        QCOMPARE(rendered, 100);
        // Debug build on the laptop: ~110 ms when every reference was rendered, ~5 ms now.
        QVERIFY2(again * 4 < everything, "an unrelated save re-renders every reference");
    }

    // ---- Page tools ---------------------------------------------------------------------------------

    // What a rename rewrites, said before a name is typed (PageTools) and for the name typed
    // (Workspace::renameImpact): the ```query filters naming the page count as links and tags.
    void renameImpactCountsQueries()
    {
        auto ws = open({
                {u"Dom.md"_s, u"- strona\n"_s},
                {u"Notatka.md"_s, u"- #dom [[Dom]]\n"_s},
                {u"Zapytania.md"_s,
                 u"- ```query\n  tag:dom ref:Dom [[Dom]] page:\"Dom\" path:Dom tag:dom/x ref:Inna\n  ```\n"_s},
                {u"Inna.md"_s, u"- x\n"_s},
        });
        PageTools tools;
        tools.setWorkspace(ws.get());
        const QVariantMap any = tools.renameImpact(u"Dom.md"_s);
        QCOMPARE(any.value(u"notes"_s).toInt(), 2);
        QCOMPARE(any.value(u"links"_s).toInt(), 5); // [[Dom]] + ref:, [[…]], page:, path:
        QCOMPARE(any.value(u"tags"_s).toInt(), 2);  // #dom + tag:dom (not tag:dom/x)
        QCOMPARE(any.value(u"queries"_s).toInt(), 5);
        const QVariantMap typed = ws->renameImpact(u"Dom.md"_s, u"Mieszkanie"_s, false);
        QVERIFY(typed.value(u"ok"_s).toBool());
        QCOMPARE(typed.value(u"links"_s).toInt(), 5);
        QCOMPARE(typed.value(u"tags"_s).toInt(), 2);
        QCOMPARE(typed.value(u"queries"_s).toInt(), 5);
        QCOMPARE(typed.value(u"notes"_s).toInt(), 2);
        // And the rename writes them.
        QCOMPARE(ws->renamePage(u"Dom.md"_s, u"Mój dom"_s), u"Mój dom.md"_s);
        QCOMPARE(ws->readFile(u"Zapytania.md"_s), u"- ```query\n  tag:[[Mój dom]] ref:[[Mój dom]] [[Mój dom]] "
                                                  u"page:\"Mój dom\" path:[[Mój dom]] tag:dom/x "
                                                  u"ref:Inna\n  ```\n"_s);
    }

    void pageTools()
    {
        auto ws = open({
                { u"Projekty/Dom.md"_s,
                  u"---\naliases: [Domek, Chata]\ntags: [projekt, \"#Remont\"]\nstatus: w toku\n---\n# Dom\n- plan <script>\n- ![[plan.png]]\n"_s },
                { u"Archiwum/Dom.md"_s, u"- stary\n"_s },
                { u"A.md"_s, u"- [[Projekty/Dom]] i [[Projekty/Dom|dom]]\n"_s },
                { u"B.md"_s, u"- ![[Projekty/Dom]] ((zzz))\n"_s },
                { u"Projekty/Inne.md"_s, u"- tu [[Dom]] #remont\n"_s },
                { u"Projekty/żółw.md"_s, u"- zwierzę\n"_s },
                { u"assets/plan.png"_s, u"\x89PNG"_s },
                { u"journals/2026_10_13.md"_s, u"- z Logseqa\n"_s },
        });
        PageTools tools;
        tools.setWorkspace(ws.get());
        const QVariantMap impact = tools.renameImpact(u"Projekty/Dom.md"_s);
        QCOMPARE(impact.value(u"notes"_s).toInt(), 3);
        QCOMPARE(impact.value(u"links"_s).toInt(), 4);
        QCOMPARE(tools.renameImpact(u"Nie ma.md"_s).value(u"notes"_s).toInt(), 0);

        QCOMPARE(tools.validateTitle(u"Projekty/Dom.md"_s, u"Dom nad jeziorem"_s), QString());
        QVERIFY(!tools.validateTitle(u"Projekty/Dom.md"_s, u"   "_s).isEmpty());
        QVERIFY(!tools.validateTitle(u"Projekty/Dom.md"_s, u"Inne"_s).isEmpty());
        QCOMPARE(tools.validateTitle(u"Projekty/Dom.md"_s, u"dom"_s), QString()); // only the case changes
        QCOMPARE(tools.validateTitle(u"Projekty/Dom.md"_s, u"Dom/Inne"_s), QString()); // "/" becomes a space
        // Another page's name in another case: one file on case-insensitive storage (Android).
        QVERIFY(!tools.validateTitle(u"Projekty/Dom.md"_s, u"inne"_s).isEmpty());
        QVERIFY(!tools.validateTitle(u"Projekty/Dom.md"_s, u"ŻÓŁW"_s).isEmpty());
        QCOMPARE(tools.validateTitle(u"Projekty/Dom.md"_s, u"Żółwie"_s), QString());
        QCOMPARE(tools.validateTitle(u"Projekty/Inne.md"_s, u"INNE"_s), QString()); // its own name

        const QVariantMap s = tools.summary(u"Projekty/Dom.md"_s);
        QCOMPARE(s.value(u"aliases"_s).toStringList(), (QStringList{ u"Domek"_s, u"Chata"_s }));
        const QVariantList tags = s.value(u"tags"_s).toList();
        QCOMPARE(tags.size(), 2);
        QCOMPARE(tags.at(0).toMap().value(u"tag"_s).toString(), u"projekt"_s);
        QCOMPARE(tags.at(1).toMap().value(u"tag"_s).toString(), u"remont"_s);
        const QVariantList props = s.value(u"properties"_s).toList();
        QCOMPARE(props.size(), 1);
        QCOMPARE(props.first().toMap().value(u"value"_s).toString(), u"w toku"_s);
        QCOMPARE(s.value(u"folderParts"_s).toList().size(), 1);
        QCOMPARE(s.value(u"backlinks"_s).toInt(), 3);
        QVERIFY(s.value(u"exists"_s).toBool());
        QVERIFY(s.value(u"words"_s).toInt() >= 3);

        QCOMPARE(tools.wikiLink(u"Projekty/Dom.md"_s), u"[[Projekty/Dom]]"_s); // "Dom" alone is ambiguous
        QCOMPARE(tools.wikiLink(u"Projekty/Inne.md"_s), u"[[Inne]]"_s);
        // The page part of every copied link (notebook::pageLinkTarget): a daily note by its file
        // name, an attachment by the shortest name that reaches it, a page not written yet by its
        // title.
        QCOMPARE(tools.wikiLink(u"journals/2026_10_13.md"_s), u"[[2026_10_13]]"_s);
        QCOMPARE(tools.wikiLink(u"assets/plan.png"_s), u"[[plan.png]]"_s);
        QCOMPARE(tools.wikiLink(u"Nowe/Plan podróży.md"_s), u"[[Plan podróży]]"_s);
        QCOMPARE(tools.journalPathFor(u"2026-10-13"_s), u"journals/2026_10_13.md"_s); // Logseq's name
        QCOMPARE(tools.journalPathFor(u"2026-10-12"_s), u"journals/2026-10-12.md"_s); // not there yet
        QVERIFY(!ws->exists(u"journals/2026-10-12.md"_s));
        QCOMPARE(tools.journalPathFor(u"2026-13-45"_s), QString());
        QCOMPARE(tools.exportFileName(u"Projekty/Dom.md"_s, u"html"_s), u"Dom.html"_s);
        QCOMPARE(tools.exportText(u"Projekty/Dom.md"_s, u"markdown"_s), ws->readFile(u"Projekty/Dom.md"_s));
        const QString html = tools.exportText(u"Projekty/Dom.md"_s, u"html"_s);
        QVERIFY2(html.contains(u"<html"_s) && html.contains(u"Dom"_s), qPrintable(html.left(400)));
        QVERIFY(!html.contains(u"<script>"_s)); // note text is escaped
        QVERIFY(html.contains(u"data:image/png;base64,"_s)); // the embedded picture travels along
        QCOMPARE(tools.exportText(u"Nie ma.md"_s, u"markdown"_s), QString());

        const QString target = m_tmp.filePath(u"eksport/Dom.html"_s);
        QDir().mkpath(QFileInfo(target).absolutePath());
        QVERIFY(tools.saveExport(u"Projekty/Dom.md"_s, u"html"_s, QUrl::fromLocalFile(target)));
        QFile saved(target);
        QVERIFY(saved.open(QIODevice::ReadOnly));
        QCOMPARE(QString::fromUtf8(saved.readAll()), html);
        QVERIFY(!tools.saveExport(u"Projekty/Dom.md"_s, u"html"_s, QUrl()));
    }

    // The page header's summary as typed properties (PageTools with a path, compiled QML): kept up
    // to date when the notebook changes.
    void pageToolsHeaderSummary()
    {
        auto ws = open({
                {u"Praca/Raport.md"_s, u"---\naliases: [Sprawozdanie]\ntags: [praca, \"#Pilne\"]\n---\n- treść\n"_s},
                {u"Praca.md"_s, u"- strona tagu\n"_s},
                {u"Notatka.md"_s, u"- #praca/raporty i #praca/spotkania, znowu #praca/raporty\n- #praca\n"_s},
        });
        PageTools tools;
        QSignalSpy changed(&tools, &PageTools::summaryChanged);
        tools.setWorkspace(ws.get());
        QVERIFY(tools.folderParts().isEmpty()); // no path yet
        QCOMPARE(changed.count(), 0);

        tools.setPath(u"Praca/Raport.md"_s);
        QCOMPARE(changed.count(), 1);
        const QVariantList parts = tools.folderParts();
        QCOMPARE(parts.size(), 1);
        QCOMPARE(parts.first().toMap().value(u"title"_s).toString(), u"Praca"_s);
        QCOMPARE(parts.first().toMap().value(u"path"_s).toString(), u"Praca"_s);
        const QVariantList aliases = tools.aliasChips();
        QCOMPARE(aliases.size(), 1);
        QCOMPARE(aliases.first().toMap(),
                 (QVariantMap{{u"name"_s, u"Sprawozdanie"_s}, {u"key"_s, QString()}, {u"editable"_s, false}}));
        const QVariantList tags = tools.tagChips();
        QCOMPARE(tags.size(), 2);
        QCOMPARE(tags.at(0).toMap().value(u"key"_s).toString(), u"praca"_s);
        QCOMPARE(tags.at(1).toMap().value(u"key"_s).toString(), u"pilne"_s);
        QCOMPARE(tags.at(1).toMap().value(u"editable"_s).toBool(), false);
        // Every row has every key (QML delegates require them).
        for (const QVariant &row : tags)
            QCOMPARE(row.toMap().keys(), (QStringList{u"editable"_s, u"key"_s, u"name"_s}));

        // The page named by a tag: its key, text and sub-tags.
        tools.setPath(u"Praca.md"_s);
        QCOMPARE(tools.headerTag().value(u"key"_s).toString(), u"praca"_s);
        QCOMPARE(tools.headerTag().value(u"text"_s).toString(), u"#praca"_s);
        QVERIFY(tools.headerTag().value(u"references"_s).toInt() > 0);
        QStringList sub;
        for (const QVariant &t : tools.subTags())
            sub.append(t.toMap().value(u"tag"_s).toString());
        sub.sort();
        QCOMPARE(sub, (QStringList{u"praca/raporty"_s, u"praca/spotkania"_s}));
        QVERIFY(tools.folderParts().isEmpty());

        // A change in the notebook (another sub-tag): the summary follows.
        const int before = changed.count();
        QVERIFY(ws->writeFile(u"Inna.md"_s, u"- #praca/zadania\n"_s));
        ws->finishIndexing();
        QCoreApplication::processEvents();
        QTRY_VERIFY(changed.count() > before);
        QCOMPARE(tools.subTags().size(), 3);

        // No path: empty again.
        tools.setPath(QString());
        QVERIFY(tools.headerTag().isEmpty() && tools.subTags().isEmpty() && tools.tagChips().isEmpty());
    }

    // The header's summary is computed again only for changes it shows: an edit of an unrelated
    // page (every autosave while typing there) computes nothing; the page's own edits, a new
    // referrer, a note that stopped linking, a sub-tag's count and the names do.
    void pageToolsSummaryFollowsOnlyWhatItShows()
    {
        auto ws = open({
                {u"Praca.md"_s, u"- strona tagu, słów pięć\n"_s},
                {u"Notatka.md"_s, u"- [[Praca]] i #praca/raporty\n"_s},
                {u"Obca.md"_s, u"- zażółć gęślą jaźń\n"_s},
                {u"Druga.md"_s, u"- nic o pracy\n"_s},
        });
        PageTools tools;
        tools.setWorkspace(ws.get());
        tools.setPath(u"Praca.md"_s);
        const auto settle = [] {
            for (int i = 0; i < 3; ++i)
                QCoreApplication::processEvents();
        };
        settle();
        const auto summary = [&] { return tools.summary(u"Praca.md"_s); };
        QCOMPARE(summary().value(u"backlinks"_s).toInt(), 1);
        int computed = tools.summariesComputed();

        // An unrelated page, typed in several times.
        for (const QString &text : {u"- zażółć gęślą jaźń, więcej\n"_s, u"- zażółć gęślą jaźń, jeszcze więcej\n"_s}) {
            QVERIFY(ws->writeFile(u"Obca.md"_s, text));
            settle();
        }
        QCOMPARE(tools.summariesComputed(), computed);

        // The page itself: computed again, on the next turn. Its words are no part of the header's
        // summary (summary() counts them): a new word changes nothing the header shows.
        QSignalSpy changed(&tools, &PageTools::summaryChanged);
        QVERIFY(ws->writeFile(u"Praca.md"_s, u"- strona tagu, słów teraz sześć\n"_s));
        QCOMPARE(tools.summariesComputed(), computed); // (not inside the save: on the next turn)
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QCOMPARE(changed.size(), 0);
        QCOMPARE(summary().value(u"words"_s).toInt(), 5);
        // A tag of its own does.
        QVERIFY(ws->writeFile(u"Praca.md"_s, u"tags:: żółty\n\n- strona tagu, słów teraz sześć\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QCOMPARE(changed.size(), 1);
        QCOMPARE(tools.tagChips().size(), 1);
        QCOMPARE(tools.tagChips().first().toMap().value(u"key"_s).toString(), u"żółty"_s);

        // A new referrer: a page that did not link here does now.
        QVERIFY(ws->writeFile(u"Druga.md"_s, u"- teraz o [[Praca]]\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QCOMPARE(tools.summary(u"Praca.md"_s).value(u"backlinks"_s).toInt(), 2);
        // ... and stops (it is among the referrers kept from the last summary).
        QVERIFY(ws->writeFile(u"Druga.md"_s, u"- znowu nic\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QCOMPARE(summary().value(u"backlinks"_s).toInt(), 1);

        // A sub-tag's count: another block of a note carrying it (its tags stay the same).
        QCOMPARE(tools.subTags().size(), 1);
        QCOMPARE(tools.subTags().first().toMap().value(u"count"_s).toInt(), 1);
        QVERIFY(ws->writeFile(u"Notatka.md"_s, u"- [[Praca]] i #praca/raporty\n- znów #praca/raporty\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QCOMPARE(tools.subTags().first().toMap().value(u"count"_s).toInt(), 2);
        // A new sub-tag in a note that carried none.
        QVERIFY(ws->writeFile(u"Obca.md"_s, u"- zażółć #praca/spotkania\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QCOMPARE(tools.subTags().size(), 2);

        // The page's edit waits for the next turn; a new page (the names) computes at once, and the
        // waiting computation finds nothing left to do.
        QVERIFY(ws->writeFile(u"Praca.md"_s, u"- a\n"_s));
        QVERIFY(ws->writeFile(u"Nowa.md"_s, u"- świeża\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);

        // Again an unrelated edit: nothing.
        QVERIFY(ws->writeFile(u"Nowa.md"_s, u"- świeża, dalej\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), computed);
    }

    // A tag spelling the notebook did not use before (the page's path, an alias) names the page
    // too: the summary is computed again although no note it read changed.
    void pageToolsSummaryFollowsNewTagSpellings()
    {
        auto ws = open({
                {u"Projekty/Dom.md"_s, u"---\naliases: [dommek]\n---\n- remont łazienki\n"_s},
                {u"Notatka.md"_s, u"- [[Projekty/Dom]]\n"_s},
                {u"Druga.md"_s, u"- nic\n"_s},
        });
        PageTools tools;
        tools.setWorkspace(ws.get());
        tools.setPath(u"Projekty/Dom.md"_s);
        const auto settle = [] {
            for (int i = 0; i < 3; ++i)
                QCoreApplication::processEvents();
        };
        settle();
        int computed = tools.summariesComputed();
        QVERIFY(ws->writeFile(u"Druga.md"_s, u"- teraz #projekty/dom\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
        QVERIFY(ws->writeFile(u"Druga.md"_s, u"- teraz #projekty/dom i #dommek\n"_s));
        settle();
        QCOMPARE(tools.summariesComputed(), ++computed);
    }

    // The side panel's calendar (ContentMiniCalendar): marks of a range and the entries of a day.
    void calendarMarksAndEntries()
    {
        auto ws = open({
                {u"journals/2026-10-12.md"_s, u"- dzień z notatką\n"_s},
                {u"Plan.md"_s, u"- [ ] Zaległe 📅 2026-10-12\n"
                               u"- [x] Zrobione 📅 2026-10-12 ✅ 2026-10-12\n"
                               u"- [ ] Spotkanie 📅 2026-10-15 ⏰ 2026-10-15 09:00\n"
                               u"- [ ] Na jutro ⏳ 2026-10-16 ⏰! 2026-10-16 06:00\n"_s},
        });
        PageTools tools;
        tools.setWorkspace(ws.get());
        const QVariantMap marks = tools.calendarMarks(u"2026-10-10"_s, u"2026-10-20"_s, u"2026-10-14"_s);
        // A journal comes first, then at most three kinds a day, each once.
        const QStringList monday = marks.value(u"2026-10-12"_s).toStringList();
        QCOMPARE(monday.size(), 3);
        QCOMPARE(monday.first(), u"journal"_s);
        QVERIFY2(monday.contains(u"overdue"_s), qPrintable(monday.join(u',')));
        const QStringList thursday = marks.value(u"2026-10-15"_s).toStringList();
        QVERIFY2(thursday.contains(u"due"_s) && thursday.contains(u"reminder"_s), qPrintable(thursday.join(u',')));
        QVERIFY(!thursday.contains(u"overdue"_s)); // not before today
        const QStringList friday = marks.value(u"2026-10-16"_s).toStringList();
        QVERIFY2(friday.contains(u"scheduled"_s) && friday.contains(u"alarm"_s), qPrintable(friday.join(u',')));
        QVERIFY(!marks.contains(u"2026-10-13"_s));
        for (const QVariant &kinds : marks)
            QCOMPARE(kinds.toStringList().removeDuplicates(), 0);
        // The same day seen from earlier: nothing is overdue yet.
        QVERIFY(!tools.calendarMarks(u"2026-10-12"_s, u"2026-10-12"_s, u"2026-10-01"_s)
                         .value(u"2026-10-12"_s)
                         .toStringList()
                         .contains(u"overdue"_s));
        QVERIFY(tools.calendarMarks(u"zły"_s, u"2026-10-12"_s, u"2026-10-14"_s).isEmpty());

        // A day's entries leave its journal out.
        const QVariantList entries = tools.calendarEntries(u"2026-10-12"_s);
        QVERIFY(entries.size() >= 2);
        for (const QVariant &e : entries) {
            const QVariantMap m = e.toMap();
            QVERIFY(m.value(u"kind"_s).toString() != u"journal"_s);
            QCOMPARE(m.value(u"path"_s).toString(), u"Plan.md"_s);
            for (const QString &key : {u"title"_s, u"time"_s, u"status"_s, u"alarm"_s, u"line"_s})
                QVERIFY2(m.contains(key), qPrintable(key));
        }
        QVERIFY(tools.calendarEntries(u"2026-10-13"_s).isEmpty());

        PageTools without; // no notebook
        QVERIFY(without.calendarMarks(u"2026-10-10"_s, u"2026-10-20"_s, u"2026-10-14"_s).isEmpty());
        QVERIFY(without.calendarEntries(u"2026-10-12"_s).isEmpty());
    }

    void tagSuggestions_data()
    {
        QTest::addColumn<QVariantList>("values");
        QTest::addColumn<QVariantList>("rows");
        auto row = [](const QString &title, const QString &value, const QString &subtitle) {
            return QVariantMap{
                    {u"title"_s, title}, {u"value"_s, value}, {u"subtitle"_s, subtitle}, {u"icon"_s, QString()}};
        };
        QTest::newRow("none") << QVariantList() << QVariantList();
        QTest::newRow("counts") << QVariantList{QVariantMap{{u"value"_s, u"praca"_s}, {u"count"_s, 3}},
                                                QVariantMap{{u"value"_s, u"żółw"_s}, {u"count"_s, 0}}}
                                << QVariantList{row(u"#praca"_s, u"praca"_s, u"3"_s),
                                                row(u"#żółw"_s, u"żółw"_s, QString())};
        QTest::newRow("no count") << QVariantList{QVariantMap{{u"value"_s, u"Zażółć gęślą"_s}}}
                                  << QVariantList{row(u"#Zażółć gęślą"_s, u"Zażółć gęślą"_s, QString())};
    }
    void tagSuggestions()
    {
        QFETCH(QVariantList, values);
        QFETCH(QVariantList, rows);
        PageTools tools;
        QCOMPARE(tools.tagSuggestions(values), rows);
    }
};

QTEST_MAIN(TestContentModels)
#include "tst_content_models.moc"
