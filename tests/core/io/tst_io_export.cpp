// Exporters: Markdown / Obsidian / Logseq ZIP, HTML site, single HTML, JSON, iCalendar, OPML,
// tasks CSV — and the Logseq export -> import round trip.
#include "iotest.h"

#include "index/vaultindex.h"
#include "io/clipboardhtml.h"
#include "io/csv.h"
#include "io/exporter.h"
#include "io/exportutil_p.h"
#include "io/ical.h"
#include "io/importer.h"
#include "io/paper.h"
#include "io/zip.h"
#include "markdown/math.h"
#include "markdown/parse.h"

#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTest>
#include <QXmlStreamReader>

using namespace brulion;
using namespace brulion::io;
using namespace Qt::StringLiterals;

namespace {

const QString Dom = u"---\n"
                    u"tags: [dom, remont]\n"
                    u"aliases: [Remont]\n"
                    u"---\n"
                    u"# Dom\n"
                    u"\n"
                    u"Plan remontu ^plan\n"
                    u"\n"
                    u"- [ ] Kup farbę 📅 2026-10-20 ⏳ 2026-10-18 10:00 🔁 every week ⏫ #zakupy ^farba\n"
                    u"- [x] Zmierz ściany ✅ 2026-10-10\n"
                    u"- [/] Malowanie\n"
                    u"\t- [-] Tapeta\n"
                    u"- [>] Meble\n"
                    u"\n"
                    u"1. pierwszy\n"
                    u"2. drugi\n"
                    u"\n"
                    u"```js\n"
                    u"let x = 1; // [[nie link]]\n"
                    u"```\n"
                    u"\n"
                    u"| Pokój | Kolor |\n"
                    u"| --- | --- |\n"
                    u"| Salon | biały |\n"
                    u"\n"
                    u"> [!note] Uwaga\n"
                    u"> Pamiętaj o ((farba))\n"
                    u"\n"
                    u"Zdjęcie: ![[assets/salon.png]] i [plan](../assets/plan.pdf)\n"
                    u"⏰ 2026-10-16 09:00 Zadzwoń do fachowca\n"_s;

const QString Zakupy = u"- Lista na [[Dom]] i [[Projekty/Dom#^farba|farba]]\n"
                       u"- ![[Dom#^plan]]\n"
                       u"- Odnośnik do ((farba))\n"
                       u"- TODO Logseq marker\n"
                       u"  SCHEDULED: <2026-10-21 Wed>\n"
                       u"- [[2026-10-14]] notatka\n"
                       u"- [ ] =SUM(A1) podejrzane\n"_s;

const QString Journal = u"- Rano: zadzwonić ⏰! 2026-10-14 07:30\n"
                        u"- [ ] Pranie 📅 2026-10-14\n"_s;

const QString Unsafe =
        u"<script>alert(1)</script>\n\nTekst <b>pogrubiony</b> [x](javascript:alert(1)) & \"cudzysłów\"\n"_s;

ExportInput fixture()
{
    ExportInput in;
    in.files = {
            iotest::text(u"Projekty/Dom.md"_s, Dom),
            iotest::text(u"Zakupy.md"_s, Zakupy),
            iotest::text(u"journals/2026-10-14.md"_s, Journal),
            iotest::text(u"Bezpieczeństwo.md"_s, Unsafe),
            iotest::bytes(u"assets/salon.png"_s, "\x89PNG-salon"),
            iotest::bytes(u"assets/plan.pdf"_s, "%PDF-plan"),
            iotest::text(u".trash/stary.md"_s, u"stary"_s),
            iotest::text(u".brulion/config.json"_s, u"{\"version\": 1}"_s),
            iotest::text(u"Zakupy.sync-conflict-20261014-101010-ABCDEFG.md"_s, u"konflikt"_s),
    };
    in.vaultName = u"Mój skarbiec"_s;
    in.now = QDateTime(QDate(2026, 10, 15), QTime(12, 0), iotest::warsaw());
    return in;
}

ExportedFile exportWith(const QString &id, const ExportInput &input = fixture())
{
    const Exporter *e = exporterById(id);
    Q_ASSERT(e);
    const ExportResult r = runExport(*e, input);
    Q_ASSERT(r.files.size() == 1);
    return r.files.first();
}

QString textOf(const QList<FileEntry> &entries, const QString &path)
{
    return QString::fromUtf8(iotest::entryData(entries, path));
}

QString uuid(const QString &id)
{
    return detail::logseqUuid(id);
}

ImportResult reimportLogseq(const ExportedFile &zip)
{
    return runImport(*importerById(u"logseq"), {iotest::bytes(zip.name, zip.data)}, iotest::options());
}

} // namespace

class TestIoExport : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void registry()
    {
        // io alone: DOCX (QtCore) but no PDF (the paper library registers it).
        QStringList core;
        for (const Exporter *e : exporters())
            core.append(e->id());
        QCOMPARE(core,
                 QStringList({u"markdown-zip"_s, u"obsidian-zip"_s, u"logseq-zip"_s, u"html-site"_s, u"html-single"_s,
                              u"docx"_s, u"pandoc"_s, u"json"_s, u"ics"_s, u"opml"_s, u"tasks-csv"_s}));
        // Registered (twice: once), in their place.
        registerPaperExporters();
        registerPaperExporters();
        QStringList ids;
        for (const Exporter *e : exporters()) {
            ids.append(e->id());
            QVERIFY(!e->name().isEmpty());
            QVERIFY(e->fileExtension().startsWith(u'.'));
            // Every exporter copes with an empty vault.
            const ExportResult r = runExport(*e, ExportInput());
            QCOMPARE(r.files.size(), 1);
            QVERIFY(r.files.first().name.endsWith(e->fileExtension()));
        }
        QCOMPARE(ids,
                 QStringList({u"markdown-zip"_s, u"obsidian-zip"_s, u"logseq-zip"_s, u"html-site"_s, u"html-single"_s,
                              u"pdf"_s, u"docx"_s, u"pandoc"_s, u"json"_s, u"ics"_s, u"opml"_s, u"tasks-csv"_s}));
        QVERIFY(exporterById(u"nope") == nullptr);
    }

    void fileNames()
    {
        QCOMPARE(exportWith(u"markdown-zip"_s).name, u"Mój skarbiec-2026-10-15.zip"_s);
        QCOMPARE(exportWith(u"logseq-zip"_s).name, u"Mój skarbiec-2026-10-15-logseq.zip"_s);
        QCOMPARE(exportWith(u"tasks-csv"_s).name, u"Mój skarbiec-2026-10-15-tasks.csv"_s);
        QCOMPARE(exportWith(u"ics"_s).mime, u"text/calendar"_s);
        ExportInput noName;
        QCOMPARE(runExport(*exporterById(u"json"), noName).files.first().name, u"Brulion.json"_s);
    }

    void macrosPerFormat()
    {
        // Macros of extensions (docs/SYNTAX.md §13 "Macros"): the documents show what the app
        // computed (ExportInput::macroTexts), escaped as Markdown; the Markdown exports keep the macro.
        ExportInput in = fixture();
        const QString note = u"# Trening\n\nRekord: {{ext:silownia/rekord Przysiad}} i {{ext:obce/x}}\n\n"
                             u"`{{ext:silownia/rekord Przysiad}}` w kodzie\n"_s;
        in.files.append(iotest::text(u"Trening.md"_s, note));
        in.macroTexts[u"Trening.md"_s].insert(u"{{ext:silownia/rekord Przysiad}}"_s, u"**120 kg × 3** \\<script\\>"_s);
        const QString html = QString::fromUtf8(exportWith(u"html-single"_s, in).data);
        QVERIFY2(html.contains(u"<strong>120 kg × 3</strong> &lt;script&gt;"_s), qPrintable(html.left(4000)));
        QVERIFY(html.contains(u"{{ext:obce/x}}"_s));                                // nothing given: as written
        QVERIFY(html.contains(u"<code>{{ext:silownia/rekord Przysiad}}</code>"_s)); // code is code
        QVERIFY(!html.contains(u"<script>"_s));
        const QList<FileEntry> md = readZip(exportWith(u"markdown-zip"_s, in).data);
        QCOMPARE(textOf(md, u"Mój skarbiec/Trening.md"_s), note);
    }

    void inlineValuesPerFormat()
    {
        // Inline calculations and inline Dataview queries (docs/SYNTAX.md §9, §10 "Inline queries"):
        // the documents show their values, the calculator first; the Markdown exports keep the code.
        ExportInput in = fixture();
        in.now = QDateTime(QDate(2026, 10, 14), QTime(10, 0));
        const QString note =
                u"---\nbudżet: 1500\n---\n# Łąka\n\n"
                u"Nazwa `= this.file.name`, budżet `= budżet * 2`, za tydzień `= date(today) + dur(1 week)`.\n"
                u"Miasto: `= [[Żaneta]].miasto`, osoba `= [[Żaneta]]`, brak `= this.nic`, błąd `= 2 +`.\n\n"
                u"```\n`= 1 + 1` w bloku kodu\n```\n"_s;
        in.files.append(iotest::text(u"Łąka.md"_s, note));
        in.files.append(iotest::text(u"Żaneta.md"_s, u"miasto:: Kraków <b>\n"_s));
        const QString html = QString::fromUtf8(exportWith(u"html-single"_s, in).data);
        const auto has = [&html](const QString &text) {
            if (!html.contains(text))
                qWarning("missing: %s", qPrintable(text));
            return html.contains(text);
        };
        QVERIFY(has(u"Nazwa Łąka,"_s));
        QVERIFY(has(u"budżet 3000,"_s)); // the calculator's value (Polish locale)
        QVERIFY(has(u"za tydzień 2026-10-21."_s));
        QVERIFY(has(u"Miasto: Kraków &lt;b&gt;,"_s));
        QVERIFY(has(u"brak <code>= this.nic</code>"_s)); // no value: code
        QVERIFY(has(u"błąd <code>= 2 +</code>"_s));
        QVERIFY(has(u"<code>= 1 + 1</code> w bloku kodu"_s) || html.contains(u"`= 1 + 1` w bloku kodu"_s));
        QVERIFY(!html.contains(u"<b>"_s));
        QVERIFY(!html.contains(u"`= [[Żaneta]]`"_s));
        // English numbers in an English UI.
        in.calcLocale = calc::CalcLocale::English;
        in.files.append(iotest::text(u"Liczby.md"_s, u"Połowa: `= 7 / 2`\n"_s));
        QVERIFY(QString::fromUtf8(exportWith(u"html-single"_s, in).data).contains(u"Połowa: 3.5"_s));
        // The Markdown exports keep the note as written.
        const QList<FileEntry> md = readZip(exportWith(u"markdown-zip"_s, in).data);
        QCOMPARE(textOf(md, u"Mój skarbiec/Łąka.md"_s), note);
    }

    void markdownZip()
    {
        const ExportedFile f = exportWith(u"markdown-zip"_s);
        QCOMPARE(f.mime, u"application/zip"_s);
        const QList<FileEntry> entries = readZip(f.data);
        QCOMPARE(iotest::entryPaths(entries),
                 QStringList({u"Mój skarbiec/.brulion/config.json"_s, u"Mój skarbiec/Bezpieczeństwo.md"_s,
                              u"Mój skarbiec/Projekty/Dom.md"_s, u"Mój skarbiec/Zakupy.md"_s,
                              u"Mój skarbiec/assets/plan.pdf"_s, u"Mój skarbiec/assets/salon.png"_s,
                              u"Mój skarbiec/journals/2026-10-14.md"_s}));
        QCOMPARE(textOf(entries, u"Mój skarbiec/Projekty/Dom.md"_s), Dom);
        QCOMPARE(iotest::entryData(entries, u"Mój skarbiec/assets/salon.png"_s), QByteArray("\x89PNG-salon"));
        // Deterministic: same input, same bytes.
        QCOMPARE(exportWith(u"markdown-zip"_s).data, f.data);
    }

    void obsidianZip()
    {
        const QList<FileEntry> entries = readZip(exportWith(u"obsidian-zip"_s).data);
        const QString root = u"Mój skarbiec/"_s;
        QCOMPARE(textOf(entries, root + u"Zakupy.md"_s), u"- Lista na [[Dom]] i [[Projekty/Dom#^farba|farba]]\n"
                                                         u"- ![[Dom#^plan]]\n"
                                                         u"- Odnośnik do [[Projekty/Dom#^farba]]\n"
                                                         u"- [ ] Logseq marker ⏳ 2026-10-21\n"
                                                         u"- [[2026-10-14]] notatka\n"
                                                         u"- [ ] =SUM(A1) podejrzane\n"_s);
        QVERIFY(textOf(entries, root + u"Projekty/Dom.md"_s).contains(u"> Pamiętaj o [[#^farba]]\n"_s));
        const QJsonObject daily =
                QJsonDocument::fromJson(iotest::entryData(entries, root + u".obsidian/daily-notes.json"_s)).object();
        QCOMPARE(daily.value(u"folder"_s).toString(), u"journals"_s);
        QCOMPARE(daily.value(u"format"_s).toString(), u"YYYY-MM-DD"_s);
        QCOMPARE(daily.value(u"template"_s).toString(), u"templates/journal"_s);
        const QJsonObject app =
                QJsonDocument::fromJson(iotest::entryData(entries, root + u".obsidian/app.json"_s)).object();
        QCOMPARE(app.value(u"attachmentFolderPath"_s).toString(), u"assets"_s);
        QCOMPARE(iotest::entryData(entries, root + u"assets/plan.pdf"_s), QByteArray("%PDF-plan"));
        QVERIFY(!iotest::entryPaths(entries).contains(root + u".brulion/config.json"_s));
    }

    // Obsidian does not read Logseq's :LOGBOOK: drawers (Brulion's time tracking): they would be text.
    void obsidianDropsLogbook()
    {
        ExportInput in;
        in.files = {iotest::text(u"Praca.md"_s, u"- [x] raport\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]--"
                                                u"[2026-11-03 Tue 10:25:00] =>  00:25:00\n  :END:\n- dalej\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"obsidian-zip"_s, in).data);
        QCOMPARE(textOf(entries, u"Brulion/Praca.md"_s), u"- [x] raport\n- dalej\n"_s);
    }

    void obsidianRelativeLinks()
    {
        ExportInput in;
        in.files = {
                iotest::text(u"Projekty/Plan.md"_s, u"[[Sub/Dom]] [[Inne]] ![[../assets/a.png]] [[Sub/Dom|alias]]"_s),
                iotest::text(u"Projekty/Sub/Dom.md"_s, u"dom"_s), iotest::text(u"Projekty/Inne.md"_s, u"i"_s),
                iotest::bytes(u"assets/a.png"_s, "A")};
        const QList<FileEntry> entries = readZip(exportWith(u"obsidian-zip"_s, in).data);
        QCOMPARE(textOf(entries, u"Brulion/Projekty/Plan.md"_s),
                 u"[[Projekty/Sub/Dom]] [[Inne]] ![[assets/a.png]] [[Projekty/Sub/Dom|alias]]"_s);
    }

    void obsidianParagraphIds()
    {
        // Obsidian knows block ids only as " ^id": an `id::` line of a paragraph becomes one, so
        // references to the paragraph keep working.
        ExportInput in;
        in.files = {iotest::text(u"A.md"_s,
                                 u"Akapit\nz id\nid:: abc\n\nInny\ntyp:: x\nid:: zostaje\n\n- odnośnik ((abc))\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"obsidian-zip"_s, in).data);
        QCOMPARE(textOf(entries, u"Brulion/A.md"_s),
                 u"Akapit\nz id ^abc\n\nInny\ntyp:: x\nid:: zostaje\n\n- odnośnik [[#^abc]]\n"_s);
    }

    void momentFormats_data()
    {
        QTest::addColumn<QString>("qt");
        QTest::addColumn<QString>("moment");
        QTest::newRow("iso") << u"yyyy-MM-dd"_s << u"YYYY-MM-DD"_s;
        QTest::newRow("polish") << u"dd.MM.yyyy"_s << u"DD.MM.YYYY"_s;
        QTest::newRow("short year") << u"d.M.yy"_s << u"D.M.YY"_s;
        QTest::newRow("folders") << u"yyyy/MM/yyyy-MM-dd"_s << u"YYYY/MM/YYYY-MM-DD"_s;
        QTest::newRow("names") << u"dddd, d MMMM yyyy"_s << u"dddd, D MMMM YYYY"_s;
        QTest::newRow("literal") << u"'Dziennik' yyyy"_s << u"[Dziennik] YYYY"_s;
    }

    void momentFormats()
    {
        QFETCH(QString, qt);
        QFETCH(QString, moment);
        QCOMPARE(detail::momentFormat(qt), moment);
    }

    void logseqZip()
    {
        const QList<FileEntry> entries = readZip(exportWith(u"logseq-zip"_s).data);
        const QString root = u"Mój skarbiec/"_s;
        QCOMPARE(iotest::entryPaths(entries),
                 QStringList({root + u"assets/plan.pdf"_s, root + u"assets/salon.png"_s,
                              root + u"journals/2026_10_14.md"_s, root + u"logseq/config.edn"_s,
                              root + u"pages/Bezpieczeństwo.md"_s, root + u"pages/Projekty___Dom.md"_s,
                              root + u"pages/Zakupy.md"_s}));
        const QString dom = textOf(entries, root + u"pages/Projekty___Dom.md"_s);
        // #dom names this page, which Logseq knows as the namespace page "Projekty/Dom"; the
        // alias Remont stays (Logseq resolves alias:: itself).
        const QString expected = u"alias:: Remont\n"
                                 u"tags:: [[Projekty/Dom]], remont\n"
                                 u"\n"
                                 u"- # Dom\n"
                                 u"- Plan remontu\n"
                                 u"  id:: "_s
                                 + uuid(u"plan"_s)
                                 + u"\n"
                                   u"- TODO [#A] Kup farbę #zakupy\n"
                                   u"  id:: "_s
                                 + uuid(u"farba"_s)
                                 + u"\n"
                                   u"  SCHEDULED: <2026-10-18 Sun 10:00 +1w>\n"
                                   u"  DEADLINE: <2026-10-20 Tue>\n"
                                   u"- DONE Zmierz ściany ✅ 2026-10-10\n"
                                   u"- DOING Malowanie\n"
                                   u"\t- CANCELED Tapeta\n"
                                   u"- WAITING Meble\n"
                                   u"- pierwszy\n"
                                   u"  logseq.order-list-type:: number\n"
                                   u"- drugi\n"
                                   u"  logseq.order-list-type:: number\n"
                                   u"- ```js\n"
                                   u"  let x = 1; // [[nie link]]\n"
                                   u"  ```\n"
                                   u"- | Pokój | Kolor |\n"
                                   u"  | --- | --- |\n"
                                   u"  | Salon | biały |\n"
                                   u"- > [!note] Uwaga\n"
                                   u"  > Pamiętaj o (("_s
                                 + uuid(u"farba"_s)
                                 + u"))\n"
                                   u"- Zdjęcie: ![salon.png](../assets/salon.png) i [plan](../assets/plan.pdf)\n"
                                   u"  ⏰ 2026-10-16 09:00 Zadzwoń do fachowca\n"_s;
        QCOMPARE(dom, expected);
        QCOMPARE(textOf(entries, root + u"pages/Zakupy.md"_s),
                 u"- Lista na [[Projekty/Dom]] i (("_s + uuid(u"farba"_s) + u"))\n- {{embed (("_s + uuid(u"plan"_s)
                         + u"))}}\n- Odnośnik do (("_s + uuid(u"farba"_s)
                         + u"))\n- TODO Logseq marker\n  SCHEDULED: <2026-10-21 Wed>\n- [[2026-10-14]] notatka\n"
                           u"- TODO =SUM(A1) podejrzane\n"_s);
        QCOMPARE(textOf(entries, root + u"journals/2026_10_14.md"_s),
                 u"- Rano: zadzwonić ⏰! 2026-10-14 07:30\n- TODO Pranie\n  DEADLINE: <2026-10-14 Wed>\n"_s);
        const QString edn = textOf(entries, root + u"logseq/config.edn"_s);
        QVERIFY(edn.contains(u":journal/page-title-format \"yyyy-MM-dd\""_s));
        QVERIFY(edn.contains(u":file/name-format :triple-lowbar"_s));
    }

    // A tag names a page (SYNTAX §3): when Logseq knows that page under another name, the tag
    // says it.
    void logseqTagsNamePages()
    {
        ExportInput in;
        in.files = {iotest::text(u"Projekty/Dom.md"_s, u"- x"_s), iotest::text(u"Zakupy.md"_s, u"- y"_s),
                    iotest::text(u"Ludzie/Jan Kowalski.md"_s, u"---\naliases: [Janek]\n---\n- z"_s),
                    iotest::text(u"Notatki.md"_s, u"- #dom, #Zakupy, #Janek, #praca, #[[Projekty/Dom]], `#dom`, "
                                                  u"#dom/kuchnia\n  tags:: dom, praca\n"_s)};
        const QString page = textOf(readZip(exportWith(u"logseq-zip"_s, in).data), u"Brulion/pages/Notatki.md"_s);
        QVERIFY2(page.contains(
                         u"- #[[Projekty/Dom]], #Zakupy, #Janek, #praca, #[[Projekty/Dom]], `#dom`, #dom/kuchnia\n"_s),
                 qPrintable(page));
        QVERIFY2(page.contains(u"tags:: [[Projekty/Dom]], praca\n"_s), qPrintable(page));
    }

    void logseqKeepsWhatLogseqCannotSay()
    {
        ExportInput in;
        in.files = {iotest::text(
                u"Strona.md"_s,
                u"```js\nlet x = 1;\n```\n^kod1\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n^tab1\n\n"
                u"TODO to nie zadanie\n\n[ ] ani to\n\n- [ ] pilne 🔺\n- [ ] kiedyś ⏬\n- [ ] ważne ⏫\n"_s)};
        const QString page = textOf(readZip(exportWith(u"logseq-zip"_s, in).data), u"Brulion/pages/Strona.md"_s);
        // The id of a code block or table follows its content (inside, it would be code / break the table).
        QVERIFY2(page.contains(u"- ```js\n  let x = 1;\n  ```\n  id:: "_s + uuid(u"kod1"_s) + u'\n'), qPrintable(page));
        QVERIFY(page.contains(u"- | a | b |\n  | --- | --- |\n  | 1 | 2 |\n  id:: "_s + uuid(u"tab1"_s) + u'\n'));
        // A paragraph that starts like a task stays text: a no-break space after the marker.
        QVERIFY(page.contains(u"- TODO\u00A0to nie zadanie\n"_s));
        QVERIFY(page.contains(u"- [ ]\u00A0ani to\n"_s));
        // Logseq has A/B/C only: highest and lowest keep their emoji, high becomes [#A].
        QVERIFY(page.contains(u"- TODO pilne 🔺\n"_s));
        QVERIFY(page.contains(u"- TODO kiedyś ⏬\n"_s));
        QVERIFY(page.contains(u"- TODO [#A] ważne\n"_s));
    }

    void logseqNamespacesAndAssets()
    {
        ExportInput in;
        in.files = {iotest::text(u"a/b/Strona?.md"_s,
                                 u"![[img/x.png]] [[c/d]] [t](../../c/d.md) ![[c/d]] [[a/b/Strona?|alias]]"_s),
                    iotest::text(u"c/d.md"_s, u"x"_s), iotest::bytes(u"a/b/img/x.png"_s, "X"),
                    iotest::bytes(u"assets/img_x.png"_s, "Y")};
        const QList<FileEntry> entries = readZip(exportWith(u"logseq-zip"_s, in).data);
        QCOMPARE(iotest::entryPaths(entries),
                 QStringList({u"Brulion/assets/a_b_img_x.png"_s, u"Brulion/assets/img_x.png"_s,
                              u"Brulion/logseq/config.edn"_s, u"Brulion/pages/a___b___Strona%3F.md"_s,
                              u"Brulion/pages/c___d.md"_s}));
        QCOMPARE(
                textOf(entries, u"Brulion/pages/a___b___Strona%3F.md"_s),
                u"- ![x.png](../assets/a_b_img_x.png) [[c/d]] [t]([[c/d]]) {{embed [[c/d]]}} [alias]([[a/b/Strona?]])\n"_s);
    }

    void logseqRoundTrip()
    {
        const ExportInput in = fixture();
        const ImportResult imported = reimportLogseq(exportWith(u"logseq-zip"_s, in));
        // Parse both sides.
        const auto parse = [](const QString &path, const QString &content) {
            return markdown::parseNote(path, content);
        };
        const ParsedNote original = parse(u"Projekty/Dom.md"_s, Dom);
        const ParsedNote back = parse(u"Projekty/Dom.md"_s, iotest::textAt(imported, u"Projekty/Dom.md"_s));
        QCOMPARE(back.tasks.size(), original.tasks.size());
        for (qsizetype i = 0; i < original.tasks.size(); ++i) {
            const Task &a = original.tasks[i];
            const Task &b = back.tasks[i];
            QCOMPARE(b.status, a.status);
            QCOMPARE(b.text, a.text);
            QCOMPARE(b.due.has_value(), a.due.has_value());
            if (a.due)
                QCOMPARE(b.due->toString(), a.due->toString());
            QCOMPARE(b.scheduled.has_value(), a.scheduled.has_value());
            if (a.scheduled)
                QCOMPARE(b.scheduled->toString(), a.scheduled->toString());
            QCOMPARE(b.priority, a.priority);
            QCOMPARE(b.recurrence, a.recurrence);
        }
        QCOMPARE(back.aliases, QStringList({u"Remont"_s}));
        QVERIFY(back.tags.contains(u"remont"_s));
        // References still resolve to the same blocks.
        VaultIndex index;
        for (const ImportedFile &f : imported.files)
            index.update(f.path, QString::fromUtf8(f.data));
        const auto farba = index.blockById(uuid(u"farba"_s));
        QVERIFY(farba);
        QCOMPARE(farba->path, u"Projekty/Dom.md"_s);
        QCOMPARE(index.note(farba->path)->blocks[farba->blockIndex].task->text, u"Kup farbę #zakupy"_s);
        const QString zakupy = iotest::textAt(imported, u"Zakupy.md"_s);
        QVERIFY(zakupy.contains(u"(("_s + uuid(u"farba"_s) + u"))"_s));
        QVERIFY(zakupy.contains(u"!(("_s + uuid(u"plan"_s) + u"))"_s));
        const ParsedNote journal =
                parse(u"journals/2026-10-14.md"_s, iotest::textAt(imported, u"journals/2026-10-14.md"_s));
        QCOMPARE(journal.tasks.size(), 1);
        QCOMPARE(journal.tasks.first().due->toString(), u"2026-10-14"_s);
        QCOMPARE(journal.reminders.size(), 1);
        QVERIFY(journal.reminders.first().alarm);
        QVERIFY(iotest::fileAt(imported, u"assets/Logseq/salon.png"_s));
        QVERIFY(iotest::textAt(imported, u"Projekty/Dom.md"_s).contains(u"![salon.png](../assets/Logseq/salon.png)"_s));
    }

    void htmlSiteFiles()
    {
        // The site as files (publishing): what the ZIP holds in the notebook's folder, byte for byte;
        // the search box and its index only when asked for.
        const QList<FileEntry> zipped = readZip(exportWith(u"html-site"_s).data);
        const QString root = u"Mój skarbiec/"_s;
        const QList<FileEntry> files = brulion::io::htmlSiteFiles(fixture());
        QCOMPARE(files.size(), zipped.size());
        for (const FileEntry &f : files) {
            const auto inZip = std::ranges::find(zipped, root + f.path, &FileEntry::path);
            QVERIFY2(inZip != zipped.cend(), qPrintable(f.path));
            QCOMPARE(inZip->data, f.data);
        }
        QVERIFY(std::ranges::none_of(files, [](const FileEntry &f) { return f.path == u"search.js"; }));
        HtmlSiteOptions options;
        options.search = true;
        ExportInput in = fixture();
        in.footer = u"Opublikowano w Brulionie"_s;
        const QList<FileEntry> searchable = brulion::io::htmlSiteFiles(in, options);
        const auto file = [&searchable](const QString &path) {
            const auto it = std::ranges::find(searchable, path, &FileEntry::path);
            return it == searchable.cend() ? QString() : QString::fromUtf8(it->data);
        };
        QVERIFY(file(u"search.js"_s).contains(u"brulionSearch"_s));
        const QString index = file(u"search-index.js"_s);
        QVERIFY(index.startsWith(u"window.brulionSearch="_s));
        QVERIFY(index.contains(u"\"t\":\"Dom\""_s));
        QVERIFY(index.contains(u"Projekty/Dom.html"_s));
        const QString dom = file(u"Projekty/Dom.html"_s);
        QVERIFY(dom.contains(u"<script src=\"../search.js\" data-root=\"../\" defer></script>"_s));
        QVERIFY(dom.contains(u"<input type=\"search\" id=\"search\""_s));
        QVERIFY(dom.contains(u"<footer>Opublikowano w Brulionie</footer>"_s));
        QVERIFY(file(u"index.html"_s).contains(u"<script src=\"search.js\" data-root=\"\" defer></script>"_s));
    }

    void htmlSite()
    {
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s).data);
        const QString root = u"Mój skarbiec/"_s;
        const QStringList paths = iotest::entryPaths(entries);
        for (const QString &p :
             {u"index.html"_s, u"style.css"_s, u"Projekty/Dom.html"_s, u"Zakupy.html"_s, u"journals/2026-10-14.html"_s,
              u"tags/dom.html"_s, u"tags/zakupy.html"_s, u"assets/salon.png"_s, u"Bezpieczeństwo.html"_s})
            QVERIFY2(paths.contains(root + p), qPrintable(p));
        const QString dom = textOf(entries, root + u"Projekty/Dom.html"_s);
        QVERIFY(dom.contains(u"<h1 class=\"title\">Dom</h1>"_s));
        // #zakupy names the page Zakupy (SYNTAX §3): the tag leads there.
        QVERIFY(dom.contains(u"<li class=\"task todo\" id=\"block-farba\"><input type=\"checkbox\" disabled> Kup farbę "
                             u"<a class=\"tag\" href=\"../Zakupy.html\">#zakupy</a>"_s));
        QVERIFY(dom.contains(u"<p class=\"tags\"><a class=\"tag\" href=\"Dom.html\">#dom</a>"_s));
        QVERIFY(dom.contains(u"<span class=\"chip due\">📅 2026-10-20</span>"_s));
        QVERIFY(dom.contains(u"<li class=\"task done\"><input type=\"checkbox\" disabled checked> Zmierz ściany"_s));
        QVERIFY(dom.contains(u"<img src=\"../assets/salon.png\" alt=\"salon.png\" loading=\"lazy\">"_s));
        QVERIFY(dom.contains(u"<a class=\"internal\" href=\"../assets/plan.pdf\">plan</a>"_s));
        QVERIFY(dom.contains(u"<ol><li>pierwszy</li><li>drugi</li></ol>"_s));
        QVERIFY(dom.contains(u"<pre><code class=\"language-js\">let x = 1; // [[nie link]]</code></pre>"_s));
        QVERIFY(dom.contains(u"<th>Pokój</th>"_s));
        QVERIFY(dom.contains(u"<div class=\"callout callout-note\"><div class=\"callout-title\">Uwaga</div>"_s));
        QVERIFY(dom.contains(u"<section class=\"backlinks\">"_s));
        QVERIFY(dom.contains(u"<a href=\"../Zakupy.html\">Zakupy</a>"_s));
        QVERIFY(dom.contains(u"<link rel=\"stylesheet\" href=\"../style.css\">"_s));
        const QString zakupy = textOf(entries, root + u"Zakupy.html"_s);
        QVERIFY(zakupy.contains(u"<a class=\"internal\" href=\"Projekty/Dom.html\">Dom</a>"_s));
        QVERIFY(zakupy.contains(u"<a class=\"internal\" href=\"Projekty/Dom.html#block-farba\">farba</a>"_s));
        QVERIFY(zakupy.contains(u"<a class=\"block-ref\" href=\"Projekty/Dom.html#block-farba\">Kup farbę"_s));
        QVERIFY(zakupy.contains(u"<div class=\"embed\""_s) || zakupy.contains(u"Plan remontu"_s));
        QVERIFY(zakupy.contains(u"href=\"journals/2026-10-14.html\""_s));
        // Its references: the block tagged #zakupy.
        const QString zakupyRefs = zakupy.mid(zakupy.indexOf(u"<section class=\"backlinks\">"_s));
        QVERIFY2(zakupyRefs.contains(u"<li><a href=\"Projekty/Dom.html\">Dom</a><span class=\"excerpt\">Kup farbę"_s),
                 qPrintable(zakupyRefs));
        const QString unsafe = textOf(entries, root + u"Bezpieczeństwo.html"_s);
        QVERIFY(!unsafe.contains(u"<script>"_s));
        QVERIFY(!unsafe.contains(u"<b>"_s));
        QVERIFY(!unsafe.contains(u"javascript:"_s) || unsafe.contains(u"[x](javascript:alert(1))"_s));
        QVERIFY(unsafe.contains(u"&lt;script&gt;alert(1)&lt;/script&gt;"_s));
        QVERIFY(unsafe.contains(u"&amp; &quot;cudzysłów&quot;"_s));
        const QString index = textOf(entries, root + u"index.html"_s);
        QVERIFY(index.contains(u"href=\"journals/2026-10-14.html\""_s));
        QVERIFY(index.contains(u"href=\"Projekty/Dom.html\""_s));
        QVERIFY(index.contains(u"href=\"tags/dom.html\""_s));
        const QString tag = textOf(entries, root + u"tags/dom.html"_s);
        QVERIFY(tag.contains(u"<a href=\"../Projekty/Dom.html\">Dom</a>"_s));
    }

    void htmlTagsFollowTheParser()
    {
        ExportInput in;
        in.files = {iotest::text(
                            u"Strona.md"_s,
                            u"- #tag #- #_ #٣ (#ok) **#nie** [link #nie](https://x.pl) [[Inna|alias #nie]] ((b1))\n"_s),
                    iotest::text(u"Inna.md"_s, u"- [[Strona]] i #wewnątrz ^b1\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString page = textOf(entries, u"Brulion/Strona.html"_s);
        QVERIFY2(page.contains(u">#tag</a>"_s), qPrintable(page));
        QVERIFY(page.contains(u">#ok</a>"_s));
        const qsizetype from = page.indexOf(u"<ul><li>"_s);
        const QString item = page.mid(from, page.indexOf(u"</li></ul>"_s, from) - from);
        QCOMPARE(item.count(u"class=\"tag\""_s), 2);
        QVERIFY(item.contains(u"</a> #- #_ #٣ ("_s));
        QVERIFY(page.contains(u"<p class=\"tags\"><a class=\"tag\" href=\"tags/tag.html\">#tag</a> <a class=\"tag\" "
                              u"href=\"tags/ok.html\">#ok</a></p>"_s));
        // Link labels and block references never hold links of their own (no nested anchors).
        QVERIFY(page.contains(u"rel=\"noopener\">link #nie</a>"_s));
        QVERIFY(page.contains(u">alias #nie</a>"_s));
        QVERIFY(page.contains(u"<a class=\"block-ref\" href=\"Inna.html#block-b1\">Strona i #wewnątrz</a>"_s));
    }

    // Coloured highlights (docs/SYNTAX.md §11): `<mark>` with the palette's colour as Brulion writes
    // it, never the note's CSS or attributes; unpaired tags and tags in code are text.
    void htmlColouredHighlights()
    {
        ExportInput in;
        in.files = {
                iotest::text(u"Zakreślenia.md"_s,
                             u"Zażółć <mark style=\"background: #FF5582A6;\">gęślą **jaźń**</mark> i ==zwykłe==.\n\n"
                             u"<mark class=\"hltr-blue\" onclick=\"alert(1)\">niebieskie</mark> "
                             u"<mark style=\"background:url(https://t.example/p.gif);position:fixed\">bez</mark>\n\n"
                             u"`<mark>kod</mark>` <mark>otwarte\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString page = textOf(entries, u"Brulion/Zakreślenia.html"_s);
        QVERIFY2(page.contains(u"Zażółć <mark style=\"background: #FF5582A6;\">gęślą <strong>jaźń</strong></mark> i "
                               u"<mark>zwykłe</mark>."_s),
                 qPrintable(page));
        QVERIFY(page.contains(u"<mark style=\"background: #ADCCFFA6;\">niebieskie</mark> <mark>bez</mark>"_s));
        QVERIFY(!page.contains(u"onclick"_s));
        QVERIFY(!page.contains(u"t.example"_s));
        QVERIFY(!page.contains(u"position:fixed"_s));
        QVERIFY(page.contains(u"<code>&lt;mark&gt;kod&lt;/mark&gt;</code> &lt;mark&gt;otwarte"_s));
    }

    void htmlTagTints()
    {
        // Extensions' styles of blocks by tag (brulion.app.tagStyle) drawn as the editor draws them:
        // a light background and / or a bar at the left edge, from the first styled tag or a parent.
        ExportInput in;
        in.files = {iotest::text(u"Zadania.md"_s, u"# Plan #pilne\n\n"
                                                  u"- Zapłacić czynsz #pilne\n"
                                                  u"- Remont #projekt/kuchnia\n"
                                                  u"- Zwykły #dom\n"
                                                  u"- Tło #tło\n"
                                                  u"- Nic #nic\n"
                                                  u"- `#pilne` w kodzie\n\n"
                                                  u"Akapit #zły\n"_s)};
        in.tagStyles = {{u"pilne"_s, {u"danger"_s, true, true}},
                        {u"projekt"_s, {u"#12ab34"_s, false, true}},
                        {u"tło"_s, {u"success"_s, true, false}},
                        {u"nic"_s, {u"info"_s, false, false}},
                        {u"zły"_s, {u"red;position:fixed;background:url(https://t.example/p.gif)"_s, true, true}}};
        const QString danger = u" style=\"background-color:rgba(178,60,49,0.14);border-left:3px solid #b23c31;"
                               u"padding-left:.5em\""_s;
        for (const QString &format : {u"html-site"_s, u"html-single"_s}) {
            const ExportedFile f = exportWith(format, in);
            const QString page = format == u"html-site" ? textOf(readZip(f.data), u"Brulion/Zadania.html"_s)
                                                        : QString::fromUtf8(f.data);
            QVERIFY2(page.contains(u"<h1 id=\""_s) && page.contains(u"\""_s + danger + u">Plan "_s), qPrintable(page));
            QVERIFY2(page.contains(u"<li"_s + danger + u">Zapłacić czynsz "_s), qPrintable(page));
            QVERIFY2(page.contains(u"<li style=\"border-left:3px solid #12ab34;padding-left:.5em\">Remont "_s),
                     qPrintable(page));
            QVERIFY(page.contains(u"<li>Zwykły "_s));
            QVERIFY2(page.contains(u"<li style=\"background-color:rgba(42,110,68,0.14)\">Tło "_s), qPrintable(page));
            QVERIFY(page.contains(u"<li>Nic "_s)); // neither a background nor a bar: nothing
            QVERIFY(page.contains(u"<li><code>#pilne</code> w kodzie"_s));
            QVERIFY2(page.contains(u"<p>Akapit "_s), qPrintable(page)); // a tint that is no colour: none
            QVERIFY(!page.contains(u"position:fixed"_s));
            QVERIFY(!page.contains(u"t.example"_s));
        }
        // No styles: the blocks as before.
        in.tagStyles.clear();
        const QString plain = textOf(readZip(exportWith(u"html-site"_s, in).data), u"Brulion/Zadania.html"_s);
        QVERIFY(plain.contains(u"<li>Zapłacić czynsz "_s));
        QVERIFY(!plain.contains(u"border-left:3px"_s));
    }

    void htmlHeadingLinksMatchLikeTheApp()
    {
        // Heading links and embeds as Brulion copies them (SYNTAX §2): markup and tag hashes left
        // out, an Obsidian heading path for a repeated heading, a heading with a block id. The
        // export finds the heading as the app does (markdown::findHeading).
        ExportInput in;
        in.files = {iotest::text(u"Plan.md"_s, u"# Plan\n\n## Plan: **wrzesień** #praca\n\n- zadanie wrześniowe\n\n"
                                               u"## Budżet\n\n### Zadania\n\n- budżetowe zadanie\n\n## Remont\n\n"
                                               u"### Zadania\n\n- remontowe zadanie\n\n## Z identyfikatorem ^nag1\n\n"
                                               u"- pod nagłówkiem\n"_s),
                    iotest::text(u"Linki.md"_s, u"![[Plan#Plan wrzesień praca]]\n\n![[Plan#Remont#Zadania]]\n\n"
                                                u"- [[Plan#Remont#Zadania]] [[Plan#plan wrzesien praca]] "
                                                u"[[Plan#Z identyfikatorem]]\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString page = textOf(entries, u"Brulion/Linki.html"_s);
        QVERIFY2(page.contains(u"zadanie wrześniowe"_s), qPrintable(page));
        QVERIFY(page.contains(u"remontowe zadanie"_s));
        QVERIFY(!page.contains(u"budżetowe zadanie"_s));
        QVERIFY(page.contains(u"href=\"Plan.html#zadania\""_s));
        QVERIFY(!page.contains(u"#remont-zadania"_s));
        QVERIFY(page.contains(u"href=\"Plan.html#plan-wrzesień-praca\""_s));
        QVERIFY(page.contains(u"href=\"Plan.html#block-nag1\""_s));
        const QString plan = textOf(entries, u"Brulion/Plan.html"_s);
        QVERIFY(plan.contains(u"id=\"plan-wrzesień-praca\""_s));
        QVERIFY(plan.contains(u"id=\"block-nag1\""_s));
    }

    void htmlMath()
    {
        ExportInput in;
        in.files = {iotest::text(u"Wzory.md"_s, u"Pole koła: $\\pi r^2$, źródło: $\\sqrt{2}$.\n"
                                                u"\n"
                                                u"$$\\frac{a}{b}$$\n"
                                                u"\n"
                                                u"```math\n"
                                                u"\\sum_{i=1}^{n} i\n"
                                                u"```\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString page = textOf(entries, u"Brulion/Wzory.html"_s);
        QVERIFY2(page.contains(u"Pole koła: <span class=\"math\"><i>π</i><i>r</i><sup>2</sup></span>, źródło: "
                               u"<span class=\"math\">√<span style=\"text-decoration:overline\">2</span></span>."_s),
                 qPrintable(page));
        QVERIFY(page.contains(u"<span class=\"math display\"><sup><i>a</i></sup>&#8260;<sub><i>b</i></sub></span>"_s));
        QVERIFY(page.contains(u"<div class=\"math\">∑<sub><i>i</i> = 1</sub><sup><i>n</i></sup> <i>i</i></div>"_s));
        QVERIFY(!page.contains(u"language-math"_s));
    }

    // ```mermaid: the diagram's SVG (light, dark through prefers-color-scheme) with the source folded
    // under it; a source Brulion cannot draw stays code; inside a list item too; never anything
    // active from the note.
    void htmlMermaid()
    {
        ExportInput in;
        in.files = {iotest::text(u"Diagramy.md"_s, u"```mermaid\n"
                                                   u"graph TD\n"
                                                   u"  A[Początek <b>&</b>] --> B{Czy działa?}\n"
                                                   u"  click A \"javascript:alert(1)\"\n"
                                                   u"```\n"
                                                   u"\n"
                                                   u"```mermaid\n"
                                                   u"classDiagram\n"
                                                   u"  A <|-- B\n"
                                                   u"```\n"
                                                   u"\n"
                                                   u"```mermaid\n"
                                                   u"graph TD\n"
                                                   u"  A[niezamknięty --> B\n"
                                                   u"```\n"
                                                   u"\n"
                                                   u"- ```mermaid\n"
                                                   u"  pie title Zwierzęta\n"
                                                   u"  \"Psy\" : 3\n"
                                                   u"  ```\n"_s)};
        for (const QString &format : {u"html-site"_s, u"html-single"_s}) {
            const ExportedFile f = exportWith(format, in);
            const QString page = format == u"html-site" ? textOf(readZip(f.data), u"Brulion/Diagramy.html"_s)
                                                        : QString::fromUtf8(f.data);
            QVERIFY2(page.contains(u"<figure class=\"mermaid\"><svg xmlns=\"http://www.w3.org/2000/svg\""_s),
                     qPrintable(page));
            QCOMPARE(page.count(u"<figure class=\"mermaid\">"_s), 2);
            // (Simple formatting tags show their text.)
            QVERIFY(page.contains(u">Początek &amp;</text>"_s));
            QVERIFY(page.contains(u"<title>Zwierzęta</title>"_s));
            QVERIFY(page.contains(u"@media (prefers-color-scheme:dark){.bmd-"_s));
            QVERIFY(page.contains(u"<details><summary>Diagram source</summary><pre><code class=\"language-mermaid\">"
                                  u"graph TD\n  A[Początek &lt;b&gt;&amp;&lt;/b&gt;] --&gt; B{Czy działa?}"_s));
            // The list item's diagram is the item.
            QVERIFY(page.contains(u"<li><figure class=\"mermaid\"><svg"_s));
            // Not drawn: code, as before.
            QVERIFY(page.contains(u"<pre><code class=\"language-mermaid\">classDiagram\n  A &lt;|-- B</code></pre>"_s));
            QVERIFY(page.contains(
                    u"<pre><code class=\"language-mermaid\">graph TD\n  A[niezamknięty --&gt; B</code></pre>"_s));
            QVERIFY(page.contains(u"figure.mermaid svg{max-width:100%;height:auto}"_s) || format == u"html-site");
            // (Only the note's own `javascript:` text, escaped in the folded source.)
            QCOMPARE(page.count(u"javascript"_s), 1);
            QVERIFY(!page.contains(u"<script"_s));
            QVERIFY(!page.contains(u"foreignObject"_s));
        }
        // Pandoc keeps the source (pandoc's own filters draw Mermaid where wanted).
        const QList<FileEntry> pandoc = readZip(exportWith(u"pandoc"_s, in).data);
        QString doc;
        for (const QString &path : iotest::entryPaths(pandoc))
            if (path.endsWith(u".md"_s))
                doc = textOf(pandoc, path);
        QVERIFY2(doc.contains(u"```mermaid\ngraph TD\n"_s) || doc.contains(u"``` mermaid\ngraph TD\n"_s),
                 qPrintable(doc));
        QVERIFY(!doc.contains(u"<svg"_s));
    }

    // ```chart: the chart's SVG (light and dark) with its values in words and its source folded
    // under it; a table's formulas are evaluated, a calc block of a list item read; a chart Brulion
    // cannot draw stays code; the clipboard and Pandoc keep the source.
    void htmlChart()
    {
        ExportInput in;
        in.now = QDateTime(QDate(2026, 11, 3), QTime(12, 0));
        in.files = {iotest::text(u"Wykresy.md"_s,
                                 u"| Miesiąc | Kwota |\n|---|---|\n| Styczeń | 100 |\n| Luty | =B1*2 |\n"
                                 u"| Razem | =sum(above) |\n\n"
                                 u"```chart\ntype: bar\ntitle: Wydatki <i>\n```\n\n"
                                 u"```chart\ntype: radar\n```\n\n"
                                 u"- ```calc\n  czynsz = 1800\n  prąd = 200\n  ```\n"
                                 u"- ```chart\n  calc: above\n  type: pie\n  ```\n"
                                 u"- [ ] zadanie #dom\n"
                                 u"- ```chart\n  query: type:tasks group:status\n  ```\n"_s)};
        for (const QString &format : {u"html-site"_s, u"html-single"_s}) {
            const ExportedFile f = exportWith(format, in);
            const QString page = format == u"html-site" ? textOf(readZip(f.data), u"Brulion/Wykresy.html"_s)
                                                        : QString::fromUtf8(f.data);
            QCOMPARE(page.count(u"<figure class=\"mermaid chart\"><svg xmlns=\"http://www.w3.org/2000/svg\""_s), 3);
            QVERIFY2(page.contains(u"<title>Wydatki &lt;i&gt;</title>"_s), qPrintable(page));
            QVERIFY(page.contains(u"Bar chart “Wydatki &lt;i&gt;”: Styczeń: 100; Luty: 200."_s));
            QVERIFY(!page.contains(u"Razem: 300"_s)); // the summary row is left out
            QVERIFY(page.contains(u"<details><summary>Chart data and source</summary>"_s));
            QVERIFY(page.contains(
                    u"<pre><code class=\"language-chart\">type: bar\ntitle: Wydatki &lt;i&gt;</code></pre>"_s));
            QVERIFY(page.contains(u"czynsz: 1"_s)); // the pie of the list item's calc block
            QVERIFY(page.contains(u"Do zrobienia: 1"_s) || page.contains(u"To do: 1"_s)); // the query's group
            QVERIFY(page.contains(u"<pre><code class=\"language-chart\">type: radar</code></pre>"_s));
            QVERIFY(page.contains(u"@media (prefers-color-scheme:dark){.bmd-"_s));
            QVERIFY(!page.contains(u"<script"_s));
        }
        const QString copied = io::clipboardHtml(u"```chart\ntype: bar\n```\n"_s);
        QVERIFY2(copied.contains(u"<code class=\"language-chart\">type: bar</code>"_s), qPrintable(copied));
        QVERIFY(!copied.contains(u"<svg"_s));
    }

    // `/Math formula` in an outline or a journal writes a ```math block inside a list item:
    // the export shows the formula there too, and other fenced items as code blocks.
    void htmlFencesInListItems()
    {
        ExportInput in;
        in.files = {iotest::text(u"Konspekt.md"_s, u"- Wzór w konspekcie:\n"
                                                   u"- ```math\n"
                                                   u"  a^2 + b^2 = c^2\n"
                                                   u"  ```\n"
                                                   u"  - ```calc\n"
                                                   u"    2 + 2\n"
                                                   u"    ```\n"
                                                   u"- ~~~LaTeX\n"
                                                   u"  \\frac{1}{2}\n"
                                                   u"  ~~~\n"
                                                   u"- Tekst i `kod`\n"
                                                   u"  ```js\n"
                                                   u"  x\n"
                                                   u"  ```\n"
                                                   u"- [ ] ```math\n"
                                                   u"- ```\n"
                                                   u"- koniec\n"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString page = textOf(entries, u"Brulion/Konspekt.html"_s);
        const QString formula = markdown::renderMath(u"a^2 + b^2 = c^2"_s, true);
        QVERIFY2(page.contains(
                         u"<li><div class=\"math\">"_s + formula
                         + u"</div><ul><li><pre><code class=\"language-calc\">2 + 2</code></pre></li></ul></li>"_s),
                 qPrintable(page));
        QVERIFY(page.contains(u"<li><div class=\"math\">"_s + markdown::renderMath(u"\\frac{1}{2}"_s, true)
                              + u"</div></li>"_s));
        // Only an item that is nothing but the fence is a block; a lone opening fence is text.
        QVERIFY(page.contains(u"<li>Tekst i <code>kod</code>"_s));
        QVERIFY(page.contains(u"<li>```</li>"_s));
        QVERIFY(!page.contains(u"<code>math"_s));
    }

    void htmlSingle()
    {
        const ExportedFile f = exportWith(u"html-single"_s);
        QCOMPARE(f.mime, u"text/html"_s);
        const QString html = QString::fromUtf8(f.data);
        QVERIFY(html.startsWith(u"<!DOCTYPE html>"_s));
        QVERIFY(html.contains(u"<nav class=\"toc\">"_s));
        QVERIFY(html.contains(u"<style>"_s));
        QVERIFY(html.contains(u"src=\"data:image/png;base64,"_s
                              + QString::fromLatin1(QByteArray("\x89PNG-salon").toBase64())));
        QVERIFY(html.contains(u"href=\"data:application/pdf;base64,"_s));
        // Pages first (by path), then journals: Bezpieczeństwo n1, Projekty/Dom n2, Zakupy n3, journal n4.
        QVERIFY(html.contains(u"<section class=\"note\" id=\"n2\">"_s));
        QVERIFY(html.contains(u"id=\"n2-block-farba\""_s));
        QVERIFY(html.contains(u"href=\"#n2-block-farba\""_s));
        QVERIFY(html.contains(u"href=\"#n2\""_s));
        QVERIFY(html.contains(u"href=\"#n4\""_s));
        QVERIFY(html.contains(u"<a class=\"tag\" href=\"#n3\">#zakupy</a>"_s)); // the page the tag names
        QVERIFY(!html.contains(u"<script>"_s));
    }

    void excalidrawDrawingsAsPictures()
    {
        // Obsidian Excalidraw plugin drawings (`*.excalidraw.md`): embedded, linked as an attachment
        // and as a page — exported as their picture: Brulion's SVG (with the picture the plugin keeps
        // in its own file), or the plugin's export beside the file; never the plugin's Markdown.
        const auto data = [](const QString &name) {
            QFile f(QStringLiteral(BRULION_TEST_DATA "/drawing/") + name);
            return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
        };
        const QByteArray png = QByteArray::fromBase64(
                "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=");
        ExportInput in;
        in.files = {
                iotest::bytes(u"Excalidraw/Szkic ćwiczeń.excalidraw.md"_s, data(u"obsidian_mixed.excalidraw.md"_s)),
                iotest::bytes(u"Excalidraw/Pasted Image 20261028143205.png"_s, png),
                iotest::bytes(u"Excalidraw/Plan.excalidraw.md"_s, data(u"obsidian_freedraw.excalidraw.md"_s)),
                iotest::bytes(u"Excalidraw/Plan.excalidraw.png"_s, "\x89PNG-eksport-wtyczki"),
                iotest::text(u"Wykład.md"_s, u"- ![[Szkic ćwiczeń.excalidraw]]\n- ![[Szkic ćwiczeń.excalidraw.md]]\n"
                                             u"- ![[Plan.excalidraw]]\n- [[Szkic ćwiczeń.excalidraw]]\n"_s),
        };
        in.vaultName = u"Skarbiec"_s;
        in.now = QDateTime(QDate(2026, 10, 15), QTime(12, 0), iotest::warsaw());

        // One document: the pictures as data: URIs, Brulion's SVG with the pasted picture in it.
        const QString single = QString::fromUtf8(exportWith(u"html-single"_s, in).data);
        QVERIFY(!single.contains(u"compressed-json"_s));
        QVERIFY(!single.contains(u"Excalidraw Data"_s));
        const QString svgPrefix = u"<img class=\"drawing\" src=\"data:image/svg+xml;base64,"_s;
        const qsizetype at = single.indexOf(svgPrefix);
        QVERIFY2(at >= 0, qPrintable(single.left(4000)));
        const qsizetype from = at + svgPrefix.size();
        const QByteArray svg = QByteArray::fromBase64(single.mid(from, single.indexOf(u'"', from) - from).toLatin1());
        QVERIFY(svg.contains("<svg"));
        QVERIFY(svg.contains(QByteArray(QByteArray("data:image/png;base64,") + png.toBase64())));
        // The plugin's own export of Plan is used as it is.
        QVERIFY(single.contains(u"src=\"data:image/png;base64,"_s
                                + QString::fromLatin1(QByteArray("\x89PNG-eksport-wtyczki").toBase64())));

        // The website: the picture as a file beside the drawing, the embeds and the page show it.
        const QList<FileEntry> site = readZip(exportWith(u"html-site"_s, in).data);
        QVERIFY(iotest::entryData(site, u"Skarbiec/Excalidraw/Szkic ćwiczeń.excalidraw.svg"_s).contains("<svg"));
        const QString lecture = textOf(site, u"Skarbiec/Wykład.html"_s);
        QCOMPARE(lecture.count(u"<img class=\"drawing\" src=\"Excalidraw/Szkic%20ćwiczeń.excalidraw.svg\""_s), 2);
        QVERIFY(lecture.contains(u"src=\"Excalidraw/Plan.excalidraw.png\""_s));
        // A link to it leads to its page.
        QVERIFY(lecture.contains(u"href=\"Excalidraw/Szkic%20ćwiczeń.excalidraw.html\""_s));
        const QString page = textOf(site, u"Skarbiec/Excalidraw/Szkic ćwiczeń.excalidraw.html"_s);
        QVERIFY(page.contains(u"<img class=\"drawing\" src=\"Szkic%20ćwiczeń.excalidraw.svg\""_s));
        QVERIFY(!page.contains(u"compressed-json"_s));

        // Pandoc: the picture in the archive, the document points at it.
        const QList<FileEntry> pandoc = readZip(exportWith(u"pandoc"_s, in).data);
        QVERIFY(iotest::entryData(pandoc, u"Skarbiec/Excalidraw/Szkic ćwiczeń.excalidraw.svg"_s).contains("<svg"));
        const QString document = textOf(pandoc, u"Skarbiec/Skarbiec.md"_s);
        QVERIFY2(document.contains(u"](Excalidraw/Szkic%20ćwiczeń.excalidraw.svg)"_s), qPrintable(document));
        QVERIFY(!document.contains(u"compressed-json"_s));

        // Exports of the vault's files add no picture of their own.
        const QList<FileEntry> markdown = readZip(exportWith(u"markdown-zip"_s, in).data);
        for (const FileEntry &e : markdown)
            QVERIFY2(!e.path.endsWith(u"Szkic ćwiczeń.excalidraw.svg"_s), qPrintable(e.path));
    }

    void htmlHostileFileNames()
    {
        // File names that look like URL schemes ("javascript:…" is a valid Linux file name and
        // arrives through sync) must never turn into a scheme of an href / src.
        ExportInput in;
        in.files = {iotest::text(u"javascript:alert(1).md"_s, u"x #tag"_s),
                    iotest::text(u"Start.md"_s, u"[[javascript:alert(1)]] ![[data:x.png]] [[data:x.png]] #tag"_s),
                    iotest::bytes(u"data:x.png"_s, "PNG")};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        int pages = 0;
        for (const FileEntry &e : entries) {
            if (!e.path.endsWith(u".html"_s))
                continue;
            ++pages;
            const QString html = QString::fromUtf8(e.data);
            QVERIFY2(!html.contains(u"href=\"javascript:"_s, Qt::CaseInsensitive), qPrintable(e.path));
            QVERIFY2(!html.contains(u"href=\"data:"_s, Qt::CaseInsensitive), qPrintable(e.path));
            QVERIFY2(!html.contains(u"src=\"data:"_s, Qt::CaseInsensitive), qPrintable(e.path));
        }
        QCOMPARE(pages, 4); // two notes, index, tag page
        const QString index = textOf(entries, u"Brulion/index.html"_s);
        QVERIFY(index.contains(u"href=\"./javascript:alert%281%29.html\""_s));
    }

    void markdownLinkTargetsWithHash()
    {
        // "[C#](C%23.md)": the decoded target "C#.md" is a file name, not "C" + a fragment.
        ExportInput in;
        in.files = {iotest::text(u"C#.md"_s, u"język"_s),
                    iotest::text(u"A.md"_s, u"[C#](C%23.md) [x](C%23.md#Sekcja)"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString a = textOf(entries, u"Brulion/A.html"_s);
        QVERIFY2(a.contains(u"<a class=\"internal\" href=\"C%23.html\">C#</a>"_s), qPrintable(a));
        QVERIFY2(a.contains(u"href=\"C%23.html#sekcja\""_s), qPrintable(a));
    }

    void htmlSingleActiveAttachments()
    {
        // Attachments become data: URIs; an HTML attachment must never be a data:text/html
        // document (scripts) — it is offered as a download instead.
        ExportInput in;
        in.files = {
                iotest::text(u"A.md"_s, u"[[assets/strona.html]] ![[assets/strona.html]] ![[assets/rysunek.svg]]"_s),
                iotest::bytes(u"assets/strona.html"_s, "<script>alert(1)</script>"),
                iotest::bytes(u"assets/rysunek.svg"_s, "<svg xmlns='http://www.w3.org/2000/svg'/>")};
        const QString html = QString::fromUtf8(exportWith(u"html-single"_s, in).data);
        QVERIFY(!html.contains(u"data:text/html"_s));
        QCOMPARE(html.count(u"href=\"data:application/octet-stream;base64,"_s), 2);
        QVERIFY(html.contains(u"<img src=\"data:image/svg+xml;base64,"_s)); // scripts never run inside <img>
    }

    // `![[https://…/kot.jpg]]` is a picture from the internet (docs/SYNTAX.md §2), not a missing
    // attachment for its ".jpg"; `![[javascript:…]]` stays a (missing) file name.
    void htmlEmbeddedWebPictures_data()
    {
        QTest::addColumn<QString>("format");
        QTest::newRow("site") << u"html-site"_s;
        QTest::newRow("single") << u"html-single"_s;
    }
    void htmlEmbeddedWebPictures()
    {
        QFETCH(QString, format);
        ExportInput in;
        in.files = {iotest::text(u"A.md"_s,
                                 u"![[https://example.com/kot.jpg]] ![[https://example.com/kot.jpg|Mój kot]] "
                                 u"![[https://example.com/foto?id=5]] ![[javascript:alert(1).png]]"_s)};
        const ExportedFile f = exportWith(format, in);
        const QString html =
                format == u"html-site" ? textOf(readZip(f.data), u"Brulion/A.html"_s) : QString::fromUtf8(f.data);
        QVERIFY2(html.contains(u"<img src=\"https://example.com/kot.jpg\" alt=\"\" loading=\"lazy\">"_s),
                 qPrintable(html));
        QVERIFY2(html.contains(u"<img src=\"https://example.com/kot.jpg\" alt=\"Mój kot\" loading=\"lazy\">"_s),
                 qPrintable(html));
        QVERIFY2(html.contains(u"<img src=\"https://example.com/foto?id=5\""_s), qPrintable(html));
        QVERIFY2(!html.contains(u"missing\">https"_s) && !html.contains(u"missing\">Mój kot"_s), qPrintable(html));
        QVERIFY2(!html.contains(u"src=\"javascript"_s, Qt::CaseInsensitive), qPrintable(html));
        QVERIFY2(html.contains(u"<span class=\"missing\">javascript:alert(1).png</span>"_s), qPrintable(html));
    }

    // The clipboard's HTML links pictures (an office app or a mail would fetch them on paste).
    void clipboardWebPictureEmbed()
    {
        const QString html = io::clipboardHtml(u"![[https://example.com/kot.jpg|Mój kot]]"_s);
        QVERIFY2(html.contains(u"href=\"https://example.com/kot.jpg\""_s) && html.contains(u"Mój kot"_s),
                 qPrintable(html));
        QVERIFY2(!html.contains(u"<img"_s), qPrintable(html));
    }

    // "Pictures from the internet: Include copies": copies from the device's cache instead of the URLs.
    void htmlWebPictureCopies_data()
    {
        QTest::addColumn<QString>("format");
        QTest::newRow("site") << u"html-site"_s;
        QTest::newRow("single") << u"html-single"_s;
    }
    void htmlWebPictureCopies()
    {
        QFETCH(QString, format);
        ExportInput in;
        in.files = {iotest::text(u"Projekty/Dom.md"_s,
                                 u"![kot](https://a.pl/x/kot.jpg) ![[https://b.pl/y/kot.jpg|drugi]]\n\n"
                                 u"![łąka](https://c.pl/Zdj%C4%99cie%20%C5%82%C4%85ki.jpg) "
                                 u"![rysunek](https://d.pl/rysunek?id=1) ![bez kopii](https://e.pl/e.png) "
                                 u"![zły](https://g.pl/zly.html)\n\n"
                                 u"`![kod](https://a.pl/x/kot.jpg)`\n"_s),
                    iotest::text(u"Start.md"_s, u"Też ![kot](https://a.pl/x/kot.jpg) [[Projekty/Dom]]"_s)};
        in.webPictures = {
                {u"https://a.pl/x/kot.jpg"_s, {QByteArray("JPEG-a"), u"jpg"_s, u"kot.jpg"_s}},
                {u"https://b.pl/y/kot.jpg"_s, {QByteArray("JPEG-b"), u"jpg"_s, u"kot.jpg"_s}},
                {u"https://c.pl/Zdj%C4%99cie%20%C5%82%C4%85ki.jpg"_s,
                 {QByteArray("JPEG-c"), u"jpg"_s, u"Zdjęcie łąki.jpg"_s}},
                {u"https://d.pl/rysunek?id=1"_s, {QByteArray("<svg/>"), u"svg"_s, u"rysunek.svg"_s}},
                {u"https://f.pl/nieużywany.png"_s, {QByteArray("PNG-f"), u"png"_s, u"nieużywany.png"_s}},
                {u"https://g.pl/zly.html"_s, {QByteArray("<script>"), u"html"_s, u"zly.html"_s}}, // no picture
        };
        const ExportedFile f = exportWith(format, in);
        if (format == u"html-single") {
            const QString html = QString::fromUtf8(f.data);
            const auto uri = [](const char *mime, const QByteArray &data) {
                return u"src=\"data:"_s + QLatin1String(mime) + u";base64,"_s + QString::fromLatin1(data.toBase64())
                       + u'"';
            };
            QCOMPARE(html.count(uri("image/jpeg", "JPEG-a")), 2); // both notes
            QVERIFY(html.contains(uri("image/jpeg", "JPEG-b")));
            QVERIFY(html.contains(uri("image/jpeg", "JPEG-c")));
            QVERIFY(html.contains(uri("image/svg+xml", "<svg/>"))); // the format, not the URL, names it
            QVERIFY(html.contains(u"src=\"https://e.pl/e.png\""_s));
            QVERIFY(html.contains(u"src=\"https://g.pl/zly.html\""_s));
            QVERIFY(!html.contains(u"data:text/html"_s));
            QVERIFY(!html.contains(u"src=\"https://a.pl"_s));
            QVERIFY(html.contains(u"<code>![kod](https://a.pl/x/kot.jpg)</code>"_s));
            return;
        }
        const QList<FileEntry> entries = readZip(f.data);
        QCOMPARE(iotest::entryData(entries, u"Brulion/assets/web/kot.jpg"_s), QByteArray("JPEG-a"));
        QCOMPARE(iotest::entryData(entries, u"Brulion/assets/web/kot 2.jpg"_s), QByteArray("JPEG-b"));
        QCOMPARE(iotest::entryData(entries, u"Brulion/assets/web/Zdjęcie łąki.jpg"_s), QByteArray("JPEG-c"));
        QCOMPARE(iotest::entryData(entries, u"Brulion/assets/web/rysunek.svg"_s), QByteArray("<svg/>"));
        const QString paths = iotest::entryPaths(entries).join(u", "_s);
        QVERIFY2(!paths.contains(u"nieużywany"_s) && !paths.contains(u"zly"_s), qPrintable(paths));
        const QString dom = textOf(entries, u"Brulion/Projekty/Dom.html"_s);
        QVERIFY2(dom.contains(u"<img src=\"../assets/web/kot.jpg\" alt=\"kot\""_s), qPrintable(dom));
        QVERIFY2(dom.contains(u"<img src=\"../assets/web/kot%202.jpg\" alt=\"drugi\""_s), qPrintable(dom));
        QVERIFY2(dom.contains(u"<img src=\"../assets/web/Zdjęcie%20łąki.jpg\""_s), qPrintable(dom));
        QVERIFY2(dom.contains(u"<img src=\"https://e.pl/e.png\""_s), qPrintable(dom));
        QVERIFY2(dom.contains(u"<code>![kod](https://a.pl/x/kot.jpg)</code>"_s), qPrintable(dom));
        const QString start = textOf(entries, u"Brulion/Start.html"_s);
        QVERIFY2(start.contains(u"<img src=\"assets/web/kot.jpg\""_s), qPrintable(start));
    }

    void htmlWithoutWebPictureCopiesKeepsUrls()
    {
        ExportInput in;
        in.files = {iotest::text(u"A.md"_s, u"![kot](https://a.pl/x/kot.jpg) ![[https://b.pl/y/kot.jpg]]"_s)};
        const QList<FileEntry> entries = readZip(exportWith(u"html-site"_s, in).data);
        const QString a = textOf(entries, u"Brulion/A.html"_s);
        QVERIFY2(a.contains(u"<img src=\"https://a.pl/x/kot.jpg\""_s)
                         && a.contains(u"<img src=\"https://b.pl/y/kot.jpg\""_s),
                 qPrintable(a));
        QVERIFY(!iotest::entryPaths(entries).join(u'\n').contains(u"assets/web"_s));
    }

    void webPictureTargets_data()
    {
        QTest::addColumn<QString>("note");
        QTest::addColumn<QStringList>("targets");
        QTest::newRow("none") << u"Zwykły tekst [[Strona]] ![[assets/a.png]] ![](assets/b.png)"_s << QStringList();
        QTest::newRow("markdown and embeds, in order, once")
                << u"![[https://b.pl/ł.png|Łąka]] ![x](https://a.pl/kot.jpg) ![y](https://a.pl/kot.jpg)"_s
                << QStringList{u"https://b.pl/ł.png"_s, u"https://a.pl/kot.jpg"_s};
        QTest::newRow("no extension, query")
                << u"- ![](http://x.pl/foto?w=200)"_s << QStringList{u"http://x.pl/foto?w=200"_s};
        QTest::newRow("links, other schemes and code are no pictures")
                << u"[link](https://a.pl/a.png) https://a.pl/b.png ![](ftp://a.pl/c.png) ![](data:image/png;base64,AA) "
                   u"`![](https://a.pl/d.png)`\n\n```\n![](https://a.pl/e.png)\n```\n"_s
                << QStringList();
        QTest::newRow("a table and a quote")
                << u"| a | b |\n| --- | --- |\n| ![](https://t.pl/t.png) | x |\n\n> ![](https://q.pl/q.gif)\n"_s
                << QStringList{u"https://t.pl/t.png"_s, u"https://q.pl/q.gif"_s};
    }
    void webPictureTargets()
    {
        QFETCH(QString, note);
        QFETCH(QStringList, targets);
        ExportInput in;
        in.files = {iotest::text(u"A.md"_s, note), iotest::text(u".trash/B.md"_s, u"![](https://kosz.pl/k.png)"_s)};
        QCOMPARE(io::webPictureTargets(in), targets);
    }

    void json()
    {
        const ExportedFile f = exportWith(u"json"_s);
        QCOMPARE(f.mime, u"application/json"_s);
        QJsonParseError error{};
        const QJsonObject root = QJsonDocument::fromJson(f.data, &error).object();
        QCOMPARE(error.error, QJsonParseError::NoError);
        QCOMPARE(root.value(u"format"_s).toString(), u"brulion-export"_s);
        QCOMPARE(root.value(u"version"_s).toInt(), 1);
        QCOMPARE(root.value(u"vault"_s).toString(), u"Mój skarbiec"_s);
        QCOMPARE(root.value(u"exportedAt"_s).toString(), u"2026-10-15T12:00:00+02:00"_s);
        QCOMPARE(root.value(u"config"_s).toObject().value(u"journalsFolder"_s).toString(), u"journals"_s);
        const QJsonArray notes = root.value(u"notes"_s).toArray();
        QCOMPARE(notes.size(), 4);
        QJsonObject dom;
        for (const QJsonValue &v : notes) {
            if (v.toObject().value(u"path"_s).toString() == u"Projekty/Dom.md")
                dom = v.toObject();
        }
        QCOMPARE(dom.value(u"content"_s).toString(), Dom);
        QCOMPARE(dom.value(u"aliases"_s).toArray().first().toString(), u"Remont"_s);
        const QJsonObject task = dom.value(u"tasks"_s).toArray().first().toObject();
        QCOMPARE(task.value(u"status"_s).toString(), u"todo"_s);
        QCOMPARE(task.value(u"due"_s).toString(), u"2026-10-20"_s);
        QCOMPARE(task.value(u"scheduled"_s).toString(), u"2026-10-18 10:00"_s);
        QCOMPARE(task.value(u"priority"_s).toString(), u"high"_s);
        QCOMPARE(task.value(u"recurrence"_s).toString(), u"every week"_s);
        bool resolvedAttachment = false;
        for (const QJsonValue &l : dom.value(u"links"_s).toArray())
            resolvedAttachment |= l.toObject().value(u"resolved"_s).toString() == u"assets/salon.png";
        QVERIFY(resolvedAttachment);
        const QJsonArray attachments = root.value(u"attachments"_s).toArray();
        QCOMPARE(attachments.size(), 2);
        QCOMPARE(QByteArray::fromBase64(attachments.at(1).toObject().value(u"data"_s).toString().toLatin1()),
                 QByteArray("\x89PNG-salon"));
    }

    void ics()
    {
        const ExportedFile f = exportWith(u"ics"_s);
        // CRLF line endings, folded to 75 octets.
        for (const QByteArray &line : f.data.split('\n')) {
            if (line.isEmpty())
                continue;
            QVERIFY2(line.endsWith('\r'), line.constData());
            QVERIFY(line.size() <= 76);
        }
        QVERIFY(f.data.endsWith("END:VCALENDAR\r\n"));
        const QList<ical::Component> roots = ical::parse(f.data);
        QCOMPARE(roots.size(), 1);
        const ical::Component &cal = roots.first();
        QCOMPARE(cal.text(u"X-WR-CALNAME"), u"Mój skarbiec"_s);
        QMap<QString, const ical::Component *> byUid;
        for (const ical::Component &c : cal.children) {
            QCOMPARE(c.property(u"DTSTAMP")->value, u"20261015T100000Z"_s);
            byUid.insert(c.text(u"UID"), &c);
        }
        const ical::Component *farba = byUid.value(u"farba-task@brulion"_s);
        QVERIFY(farba);
        QCOMPARE(farba->name, u"VTODO"_s);
        QCOMPARE(farba->text(u"SUMMARY"), u"Kup farbę #zakupy"_s);
        QCOMPARE(farba->property(u"DUE")->value, u"20261020"_s);
        QCOMPARE(farba->property(u"DUE")->param(u"VALUE"_s), u"DATE"_s);
        QCOMPARE(farba->property(u"PRIORITY")->value, u"1"_s);
        QCOMPARE(farba->property(u"RRULE")->value, u"FREQ=WEEKLY"_s);
        QCOMPARE(farba->property(u"STATUS")->value, u"NEEDS-ACTION"_s);
        QCOMPARE(farba->text(u"CATEGORIES"), u"zakupy"_s);
        const ical::Component *scheduled = byUid.value(u"farba-scheduled@brulion"_s);
        QVERIFY(scheduled);
        QCOMPARE(scheduled->name, u"VEVENT"_s);
        QCOMPARE(scheduled->property(u"DTSTART")->value, u"20261018T100000"_s);
        QCOMPARE(scheduled->property(u"DURATION")->value, u"PT30M"_s);
        // Reminders: a VEVENT with a VALARM; the alarm (⏰!) gets an audio alarm too.
        int reminders = 0;
        int audio = 0;
        for (const ical::Component &c : cal.children) {
            if (!c.text(u"UID").contains(u"-reminder@"_s))
                continue;
            ++reminders;
            QCOMPARE(c.name, u"VEVENT"_s);
            QVERIFY(!c.childrenNamed(u"VALARM").isEmpty());
            for (const ical::Component *a : c.childrenNamed(u"VALARM"))
                audio += a->text(u"ACTION") == u"AUDIO" ? 1 : 0;
            if (c.text(u"SUMMARY") == u"Rano: zadzwonić")
                QCOMPARE(c.property(u"DTSTART")->value, u"20261014T073000"_s);
        }
        QCOMPARE(reminders, 2);
        QCOMPARE(audio, 1);
        // Done tasks without a due date are not exported; tasks with a due date are VTODOs.
        int todos = 0;
        for (const ical::Component &c : cal.children)
            todos += c.name == u"VTODO" ? 1 : 0;
        QCOMPARE(todos, 2); // Kup farbę, Pranie
        // Stable UIDs and output.
        QCOMPARE(exportWith(u"ics"_s).data, f.data);
    }

    void icsCategoriesAndText()
    {
        // CATEGORIES is a list: the commas between tags are separators, a comma inside a value is
        // escaped. TEXT never carries control characters.
        ExportInput in;
        in.files = {iotest::text(u"A.md"_s, u"- [ ] Zadanie\u0007 #dom #[[a, b]] #praca 📅 2026-10-20\n"_s)};
        const QList<ical::Component> roots = ical::parse(exportWith(u"ics"_s, in).data);
        QCOMPARE(roots.size(), 1);
        const QList<const ical::Component *> todos = roots.first().childrenNamed(u"VTODO");
        QCOMPARE(todos.size(), 1);
        const ical::Property *categories = todos.first()->property(u"CATEGORIES");
        QVERIFY(categories);
        QCOMPARE(categories->value, u"dom,a\\, b,praca"_s);
        QVERIFY(!todos.first()->text(u"SUMMARY").contains(QChar(7)));
    }

    void opml()
    {
        const ExportedFile f = exportWith(u"opml"_s);
        QXmlStreamReader x(f.data);
        QStringList path;  // texts of the open outlines
        QStringList found; // "parent > child" pairs of interest
        QStringList complete;
        while (!x.atEnd()) {
            x.readNext();
            if (x.isStartElement() && x.name() == u"outline") {
                const QString text = x.attributes().value(u"text"_s).toString();
                if (!path.isEmpty())
                    found.append(path.last() + u" > "_s + text);
                if (x.attributes().value(u"_complete"_s) == u"true")
                    complete.append(text);
                path.append(text);
            } else if (x.isEndElement() && x.name() == u"outline") {
                path.removeLast();
            }
        }
        QVERIFY2(!x.hasError(), qPrintable(x.errorString()));
        QVERIFY(found.contains(u"Dom > Dom"_s));          // page > heading
        QVERIFY(found.contains(u"Dom > Plan remontu"_s)); // heading > paragraph
        QVERIFY(found.contains(u"Dom > Kup farbę 📅 2026-10-20 ⏳ 2026-10-18 10:00 🔁 every week ⏫ #zakupy"_s));
        QVERIFY(found.contains(u"Malowanie > Tapeta"_s));
        QVERIFY(found.contains(u"2026-10-14 > Rano: zadzwonić ⏰! 2026-10-14 07:30"_s));
        QCOMPARE(complete, QStringList({u"Zmierz ściany ✅ 2026-10-10"_s, u"Tapeta"_s}));
    }

    void opmlControlCharacters()
    {
        // XML 1.0 cannot carry most control characters (nor U+FFFE/U+FFFF): the outline must stay
        // well-formed and complete.
        ExportInput in;
        in.files = {iotest::text(u"A.md"_s, u"- zły\u000Bznak\u0001 \uFFFF\u0000koniec\n- dalej\n"_s),
                    iotest::text(u"B.md"_s, u"- druga strona\n"_s)};
        const ExportedFile f = exportWith(u"opml"_s, in);
        QXmlStreamReader x(f.data);
        QStringList texts;
        while (!x.atEnd()) {
            x.readNext();
            if (x.isStartElement() && x.name() == u"outline")
                texts.append(x.attributes().value(u"text"_s).toString());
        }
        QVERIFY2(!x.hasError(), qPrintable(x.errorString()));
        QVERIFY(texts.contains(u"złyznak koniec"_s));
        QVERIFY(texts.contains(u"dalej"_s));
        QVERIFY(texts.contains(u"druga strona"_s));
    }

    void tasksCsvPathInjection()
    {
        // Paths come from the vault (any file name): they are neutralised like titles and text.
        ExportInput in;
        in.files = {iotest::text(u"@pliki/=SUMA.md"_s, u"- [ ] -zadanie\n"_s)};
        const QList<QStringList> rows = parseCsv(QString::fromUtf8(exportWith(u"tasks-csv"_s, in).data));
        QCOMPARE(rows.size(), 2);
        QCOMPARE(rows[1].value(0), u"'=SUMA"_s);
        QCOMPARE(rows[1].value(1), u"'@pliki/=SUMA.md"_s);
        QCOMPARE(rows[1].value(4), u"'-zadanie"_s);
    }

    void tasksCsv()
    {
        const ExportedFile f = exportWith(u"tasks-csv"_s);
        QVERIFY(f.data.startsWith("\xEF\xBB\xBF"));
        const QString text = QString::fromUtf8(f.data);
        QVERIFY(text.contains(u"\r\n"_s));
        const QList<QStringList> rows = parseCsv(text);
        QCOMPARE(rows.first(), QStringList({u"Page"_s, u"Path"_s, u"Line"_s, u"Status"_s, u"Task"_s, u"Due"_s,
                                            u"Scheduled"_s, u"Start"_s, u"Created"_s, u"Done"_s, u"Cancelled"_s,
                                            u"Priority"_s, u"Recurrence"_s, u"Tags"_s}));
        QCOMPARE(rows.size(), 1 + 8);
        const QStringList farba = rows[1];
        QCOMPARE(farba, QStringList({u"Dom"_s, u"Projekty/Dom.md"_s, u"9"_s, u"todo"_s, u"Kup farbę #zakupy"_s,
                                     u"2026-10-20"_s, u"2026-10-18 10:00"_s, QString(), QString(), QString(), QString(),
                                     u"high"_s, u"every week"_s, u"#zakupy"_s}));
        bool injection = false;
        for (const QStringList &r : rows)
            injection |= r.value(4) == u"'=SUM(A1) podejrzane";
        QVERIFY(injection);
    }
};

QTEST_MAIN(TestIoExport)
#include "tst_io_export.moc"
