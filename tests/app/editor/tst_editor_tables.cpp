// Tables and charts in the editor (PageController, BlockListModel, ChartView): sorting a table (one
// undo step, the rest of the page byte for byte, CRLF), the view's filters (nothing written, rows
// shown), a rectangle of cells copied, emptied and pasted into (one undo step each, CRLF kept), CSV out (clipboard, file with a BOM) and in ("/Tabela z CSV…"), the chartData of a ```chart
// block following its table, and ChartView laying it out and painting it in both themes.
// BRULION_CHART_SHOTS=<dir> saves the painted charts as PNG.
#include "blocklistmodel.h"
#include "chartview.h"
#include "fakeeditorhost.h"
#include "pagecontroller.h"
#include "qtclipboard.h"

#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QImage>
#include <QPainter>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;

namespace {

const QString Page = u"Tabele.md"_s;

const QString Content = u"# Zakupy\n\n| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Żółta farba | 2 | 40 |\n"
                        u"| Wałek \\| mały | 3 | 12,50 |\n| Ćwieki | 100 | 0,10 |\n| Łata | 1 | 89 |\n"
                        u"| Suma | | =sum(above) |\n\nKoniec strony.\n"_s;

struct Fixture {
    FakeEditorHost host;
    PageController page;

    explicit Fixture(const QString &content)
    {
        host.setFile(Page, content);
        page.setNow(u"2026-11-03 10:00"_s);
        page.setSaveDelay(0);
        page.setHost(&host);
        page.setPath(Page);
    }
    BlockListModel *model() const { return page.blocks(); }
    QVariant role(int row, const char *name) const
    {
        const QHash<int, QByteArray> roles = model()->roleNames();
        return model()->data(model()->index(row), roles.key(name));
    }
    int rowOf(const QString &view) const
    {
        for (int r = 0; r < model()->rowCount(); ++r) {
            if (role(r, "view").toString() == view)
                return r;
        }
        return -1;
    }
    QStringList firstColumn(int row) const
    {
        QStringList out;
        for (const QVariant &r : role(row, "tableData").toMap().value(u"rows"_s).toList())
            out.append(r.toList().value(0).toMap().value(u"text"_s).toString());
        return out;
    }
};

QImage paintChart(ChartView &v, qreal width, bool dark)
{
    v.setWidth(width);
    v.setHeight(v.implicitHeight());
    v.setDark(dark);
    v.setTextColor(QColor(dark ? u"#e8e4da"_s : u"#1f2430"_s));
    v.setMutedColor(QColor(dark ? u"#a8a395"_s : u"#535a6a"_s));
    v.setBackgroundColor(QColor(dark ? u"#1c2130"_s : u"#fbf7ee"_s));
    v.setBorderColor(QColor(dark ? u"#3a3f4d"_s : u"#ddd6c6"_s));
    QImage img(QSize(int(width), std::max(1, int(v.height()))), QImage::Format_ARGB32_Premultiplied);
    img.fill(dark ? QColor(u"#1c2130"_s) : QColor(u"#fbf7ee"_s));
    QPainter p(&img);
    v.paint(&p);
    p.end();
    return img;
}

/// How many pixels differ from the background.
int inkOf(const QImage &img)
{
    const QRgb bg = img.pixel(0, 0);
    int n = 0;
    for (int y = 0; y < img.height(); ++y)
        for (int x = 0; x < img.width(); ++x)
            n += img.pixel(x, y) != bg ? 1 : 0;
    return n;
}

} // namespace

class TestEditorTables : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase()
    {
        // The system's clipboard as the app's (platform/clipboard.h): what main.cpp installs.
        brulion::platform::installQtClipboard();
    }
    /// `<br>` in a cell (GFM's line break, also `<br/>`, `<br />`, any case): a header's lines one
    /// under the other — the header row as tall as its most, up to three —, a body cell's one after
    /// another; the file keeps the tags.
    void lineBreaksInCells()
    {
        const QString content = u"| Imię i<br>nazwisko | 1<br/>Nd | 2<BR />Pn<br>x<br>y |\n|---|---|---|\n"
                                u"| Żółć<br>Gęś | x | 8 |\n"_s;
        Fixture f(content);
        const int row = f.rowOf(u"table"_s);
        QVERIFY(row >= 0);
        const QVariantMap table = f.role(row, "tableData").toMap();
        QCOMPARE(table.value(u"headerLines"_s).toInt(), 3); // "2 / Pn / x / y": four lines, three shown
        const QStringList headerHtml = table.value(u"headerHtml"_s).toStringList();
        QVERIFY2(headerHtml.value(0).contains(u"Imię i<br/>nazwisko"_s), qPrintable(headerHtml.value(0)));
        QVERIFY2(headerHtml.value(1).contains(u"1<br/>Nd"_s), qPrintable(headerHtml.value(1)));
        QVERIFY(!headerHtml.value(0).contains(u"&lt;br"_s));
        const QVariantMap body = table.value(u"rows"_s).toList().value(0).toList().value(0).toMap();
        QCOMPARE(body.value(u"text"_s).toString(), u"Żółć<br>Gęś"_s);
        QVERIFY2(!body.value(u"html"_s).toString().contains(u"br"_s), qPrintable(body.value(u"html"_s).toString()));
        QCOMPARE(body.value(u"plain"_s).toString(), u"Żółć Gęś"_s);
        QCOMPARE(f.page.text(), content);
        // A table without one: a header of one line.
        Fixture plain(u"| A | B |\n|---|---|\n| 1 | 2 |\n"_s);
        QCOMPARE(plain.role(plain.rowOf(u"table"_s), "tableData").toMap().value(u"headerLines"_s).toInt(), 1);
    }

    /// A cell that is a backslash and a pipe (`\|`) is written `\\|`, and the block stays a table:
    /// the block structure reads `|` after a `\` as escaped, as calc does.
    void backslashBeforeEscapedPipe()
    {
        Fixture f(u"| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Żółta farba | 2 | 40 |\n"_s);
        const int row = f.rowOf(u"table"_s);
        QVERIFY(row >= 0);
        f.page.addTableColumn(row);
        QVERIFY(f.rowOf(u"table"_s) == row);
        f.page.setTableCell(row, -1, 0, u"\\|"_s, false);
        QCOMPARE(f.rowOf(u"table"_s), row);
        QVERIFY2(f.page.text().contains(u"| \\\\| "_s), qPrintable(f.page.text()));
        QCOMPARE(f.page.tableCellsText(row, QList<int>({-1}), 0, 0, u"tsv"_s), u"\\|"_s);
        f.page.setTableCell(row, 0, 0, u"a\\"_s, false);
        QCOMPARE(f.rowOf(u"table"_s), row);
        QCOMPARE(f.page.tableCellsText(row, QList<int>({0}), 0, 0, u"tsv"_s), u"a\\"_s);
        while (f.page.canUndo())
            f.page.undo();
        QCOMPARE(f.page.text(), u"| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Żółta farba | 2 | 40 |\n"_s);
    }

    void sort()
    {
        Fixture f(Content);
        const int row = f.rowOf(u"table"_s);
        QVERIFY(row >= 0);
        QVERIFY(f.page.sortTable(row, 0, false));
        QCOMPARE(f.firstColumn(row),
                 (QStringList{u"Ćwieki"_s, u"Łata"_s, u"Wałek | mały"_s, u"Żółta farba"_s, u"Suma"_s}));
        // The rows keep their lines (the escaped pipe too), the rest of the page is as it was.
        QCOMPARE(f.page.text(), u"# Zakupy\n\n| Pozycja | Ilość | Cena |\n|:--|--:|--:|\n| Ćwieki | 100 | 0,10 |\n"
                                u"| Łata | 1 | 89 |\n| Wałek \\| mały | 3 | 12,50 |\n| Żółta farba | 2 | 40 |\n"
                                u"| Suma | | =sum(above) |\n\nKoniec strony.\n"_s);
        // Numbers by value, descending.
        QVERIFY(f.page.sortTable(row, 2, true));
        QCOMPARE(f.firstColumn(row),
                 (QStringList{u"Łata"_s, u"Żółta farba"_s, u"Wałek | mały"_s, u"Ćwieki"_s, u"Suma"_s}));
        QVERIFY(!f.page.sortTable(row, 2, true)); // in that order already
        QVERIFY(!f.page.sortTable(row, 7, false));
        QVERIFY(!f.page.sortTable(0, 0, false)); // the heading is no table
        // Each sort one undo step; back byte for byte.
        f.page.undo();
        f.page.undo();
        QCOMPARE(f.page.text(), Content);
    }

    void sortCrlf()
    {
        QString crlf = Content;
        crlf.replace(u"\n"_s, u"\r\n"_s);
        Fixture f(crlf);
        const int row = f.rowOf(u"table"_s);
        QVERIFY(f.page.sortTable(row, 1, false));
        QVERIFY(f.page.text().contains(
                u"| Łata | 1 | 89 |\r\n| Żółta farba | 2 | 40 |\r\n| Wałek \\| mały | 3 | 12,50 |"_s));
        QVERIFY(!f.page.text().contains(QRegularExpression(u"[^\r]\n"_s)));
        f.page.undo();
        QCOMPARE(f.page.text(), crlf);
    }

    void filters()
    {
        Fixture f(Content);
        const int row = f.rowOf(u"table"_s);
        const auto table = [&] { return f.role(row, "tableData").toMap(); };
        QCOMPARE(table().value(u"filtering"_s).toBool(), false);
        QCOMPARE(table().value(u"shownCount"_s).toInt(), 5);
        f.page.setTableFilterOpen(row, true);
        QCOMPARE(table().value(u"filtering"_s).toBool(), true);
        f.page.setTableFilter(row, 2, u"> 20"_s);
        QCOMPARE(table().value(u"shown"_s).toList(),
                 (QVariantList{true, false, false, true, true})); // the summary row stays
        QCOMPARE(table().value(u"shownCount"_s).toInt(), 3);
        QCOMPARE(table().value(u"filters"_s).toStringList(), (QStringList{QString(), QString(), u"> 20"_s}));
        f.page.setTableFilter(row, 0, u"zolta"_s);
        QCOMPARE(table().value(u"shownCount"_s).toInt(), 2);
        // Nothing written, nothing to undo.
        QCOMPARE(f.page.text(), Content);
        QVERIFY(!f.page.canUndo());
        // The filters last through edits of the table; closing the row clears them.
        f.page.setTableCell(row, 2, 2, u"25"_s);
        QCOMPARE(table().value(u"shownCount"_s).toInt(), 2);
        f.page.setTableFilterOpen(row, false);
        QCOMPARE(table().value(u"shownCount"_s).toInt(), 5);
        QCOMPARE(table().value(u"filters"_s).toStringList(), (QStringList{QString(), QString(), QString()}));
        // Out of range: nothing.
        f.page.setTableFilter(-1, 0, u"x"_s);
        f.page.setTableFilter(row, -1, u"x"_s);
    }

    void cellRange()
    {
        Fixture f(Content);
        const int row = f.rowOf(u"table"_s);
        QVERIFY(row >= 0);
        const auto rows = [](std::initializer_list<int> list) { return QList<int>(list); };
        // Copy: TSV (the formula's result), Markdown (a table of its own); nothing is written.
        QCOMPARE(f.page.tableCellsText(row, rows({1, 2}), 1, 2, u"tsv"_s), u"3\t12,50\n100\t0,10"_s);
        QCOMPARE(f.page.tableCellsText(row, rows({-1, 0}), 0, 0, u"tsv"_s), u"Pozycja\nŻółta farba"_s);
        const QString sum = f.page.tableCellsText(row, rows({4}), 0, 2, u"tsv"_s);
        QVERIFY2(sum.startsWith(u"Suma\t\t141"_s), qPrintable(sum));
        QCOMPARE(f.page.tableCellsText(row, rows({0, 1}), 0, 1, u"markdown"_s),
                 u"| Pozycja       | Ilość |\n| :------------ | ----: |\n| Żółta farba   |     2 |\n| Wałek \\| mały |     3 |"_s);
        QVERIFY(f.page.tableCellsText(0, rows({0}), 0, 0, u"tsv"_s).isEmpty()); // the heading is no table
        QVERIFY(f.page.tableCellsText(row, rows({}), 0, 0, u"tsv"_s).isEmpty());
        QVERIFY(f.page.copyTableCells(row, rows({0, 1}), 0, 1, u"tsv"_s).value(u"ok"_s).toBool());
        QCOMPARE(QGuiApplication::clipboard()->text(), u"Żółta farba\t2\nWałek | mały\t3"_s);
        QCOMPARE(f.page.text(), Content);
        QVERIFY(!f.page.canUndo());

        // Cut: copied, then emptied, one undo step.
        QVERIFY(f.page.copyTableCells(row, rows({2, 3}), 1, 2, u"tsv"_s, true).value(u"ok"_s).toBool());
        QCOMPARE(QGuiApplication::clipboard()->text(), u"100\t0,10\n1\t89"_s);
        QVERIFY2(!f.page.text().contains(u"0,10"_s) && !f.page.text().contains(u"89"_s) && f.page.text().contains(u"| Ćwieki"_s),
                 qPrintable(f.page.text()));
        f.page.undo();
        QCOMPARE(f.page.text(), Content);

        // Clear.
        QCOMPARE(f.page.clearTableCells(row, rows({0, 1}), 1, 2), 4);
        QCOMPARE(f.page.clearTableCells(row, rows({0, 1}), 1, 2), 0); // nothing left: no new step
        f.page.undo();
        QCOMPARE(f.page.text(), Content);
        QVERIFY(!f.page.canUndo());

        // Paste: TSV from the top-left cell, one undo step; rows are added for the rest.
        QVariantMap r = f.page.pasteTableCells(row, rows({3, 4}), 0, 1, 1, u"Młotek\t4\t30\nPiła\t1\t99\nŻelazko\t2\t50\n"_s);
        QCOMPARE(r.value(u"ok"_s).toBool(), true);
        QCOMPARE(r.value(u"cells"_s).toInt(), 9);
        QCOMPARE(r.value(u"rowsAdded"_s).toInt(), 1);
        QCOMPARE(r.value(u"rows"_s).toInt(), 3);
        QCOMPARE(r.value(u"columns"_s).toInt(), 3);
        QVERIFY2(f.page.text().contains(u"| Młotek"_s) && f.page.text().contains(u"| Piła"_s) && f.page.text().contains(u"| Żelazko"_s),
                 qPrintable(f.page.text()));
        QVERIFY(f.page.text().endsWith(u"\n\nKoniec strony.\n"_s));
        f.page.undo();
        QCOMPARE(f.page.text(), Content);
        // A column too many is left out and said; a Markdown table is read as a grid.
        r = f.page.pasteTableCells(row, rows({0}), 1, 1, 1, u"| a | b | c |\n| --- | --- | --- |\n| 1 | 2 | 3 |"_s);
        QCOMPARE(r.value(u"columnsCut"_s).toInt(), 1);
        QCOMPARE(r.value(u"cells"_s).toInt(), 4);
        f.page.undo();
        // One value over a selection fills it.
        r = f.page.pasteTableCells(row, rows({0, 1}), 1, 2, 2, u"7"_s);
        QCOMPARE(r.value(u"cells"_s).toInt(), 4);
        f.page.undo();
        QCOMPARE(f.page.text(), Content);
        // Nothing to paste, no such cell: nothing written.
        QCOMPARE(f.page.pasteTableCells(row, rows({0}), 0, 1, 1, QString()).value(u"ok"_s).toBool(), false);
        QCOMPARE(f.page.pasteTableCells(row, rows({0}), 9, 1, 1, u"x"_s).value(u"ok"_s).toBool(), false);
        QCOMPARE(f.page.pasteTableCells(0, rows({0}), 0, 1, 1, u"x"_s).value(u"ok"_s).toBool(), false);
        QCOMPARE(f.page.pasteTableCells(row, rows({0}), 0, 1, 1, u"Żółta farba"_s).value(u"ok"_s).toBool(), false); // the same text
        QCOMPARE(f.page.text(), Content);
        QVERIFY(!f.page.canUndo());
        QCOMPARE(f.page.pastedCellCount(u"a\tb\nc\td"_s), 4);
        QCOMPARE(f.page.pastedCellCount(u"jedna linia"_s), 1);
        QCOMPARE(f.page.pastedCellCount(QString()), 0);
    }

    void cellRangeCrlf()
    {
        QString crlf = Content;
        crlf.replace(u"\n"_s, u"\r\n"_s);
        Fixture f(crlf);
        const int row = f.rowOf(u"table"_s);
        QList<int> rows{0, 1};
        QVERIFY(f.page.pasteTableCells(row, rows, 1, 1, 1, u"8\t9\n10\t11"_s).value(u"ok"_s).toBool());
        QVERIFY2(f.page.text().contains(u"| Wałek \\| mały |    10 |          11 |\r\n"_s), qPrintable(f.page.text()));
        QVERIFY(!f.page.text().contains(QRegularExpression(u"[^\r]\n"_s)));
        f.page.undo();
        QCOMPARE(f.page.text(), crlf);
        QCOMPARE(f.page.clearTableCells(row, rows, 0, 0), 2);
        QVERIFY(!f.page.text().contains(QRegularExpression(u"[^\r]\n"_s)));
        f.page.undo();
        QCOMPARE(f.page.text(), crlf);
    }

    void cellRangeReadOnly()
    {
        Fixture f(Content);
        f.page.setReadOnly(true);
        const int row = f.rowOf(u"table"_s);
        const QList<int> rows{0};
        QCOMPARE(f.page.clearTableCells(row, rows, 0, 0), 0);
        QVariantMap r = f.page.pasteTableCells(row, rows, 0, 1, 1, u"x"_s);
        QCOMPARE(r.value(u"ok"_s).toBool(), false);
        QCOMPARE(r.value(u"readOnly"_s).toBool(), true);
        QCOMPARE(f.page.copyTableCells(row, rows, 0, 0, u"tsv"_s, true).value(u"ok"_s).toBool(), false);
        QCOMPARE(f.page.text(), Content);
        // Copying is not writing.
        QVERIFY(f.page.copyTableCells(row, rows, 0, 0, u"tsv"_s).value(u"ok"_s).toBool());
    }

    void csvOut()
    {
        Fixture f(Content);
        const int row = f.rowOf(u"table"_s);
        const QString csv = f.page.tableCsv(row);
        QVERIFY2(csv.startsWith(u"Pozycja,Ilość,Cena\r\nŻółta farba,2,40\r\nWałek | mały,3,\"12,50\"\r\n"_s),
                 qPrintable(csv));
        QVERIFY(csv.contains(u"Suma,,\"141,"_s)); // the formula's result (40 + 12,5 + 0,1 + 89)
        QVERIFY(f.page.tableCsv(0).isEmpty());
        QVERIFY(f.page.copyTableCsv(row));
        QCOMPARE(QGuiApplication::clipboard()->text(), csv);
        QCOMPARE(f.page.tableCsvFileName(row), u"Tabele.csv"_s);
        QTemporaryDir dir;
        const QUrl url = QUrl::fromLocalFile(dir.filePath(u"tabela.csv"_s));
        QVERIFY(f.page.saveTableCsv(row, url));
        QFile file(url.toLocalFile());
        QVERIFY(file.open(QIODevice::ReadOnly));
        const QByteArray data = file.readAll();
        QVERIFY(data.startsWith("\xEF\xBB\xBF")); // spreadsheets read UTF-8 with it
        QCOMPARE(QString::fromUtf8(data.mid(3)), csv);
        QVERIFY(!f.page.saveTableCsv(0, url));
        QVERIFY(!f.page.saveTableCsv(row, QUrl::fromLocalFile(dir.filePath(u"nie/ma/takiego.csv"_s))));
        QVERIFY(!f.page.downloadTableCsv(row)); // (the browser only)
    }

    void csvIn()
    {
        Fixture f(u"# Import\n\n- \n"_s);
        const int empty = 1;
        const QVariantMap r =
                f.page.insertCsvTable(empty, u"\uFEFFMiasto;Ludność\r\nŁódź;\"655 279\"\r\nGdańsk;486 345\r\n"_s);
        QVERIFY(r.value(u"row"_s).toInt() >= 0);
        QCOMPARE(r.value(u"truncated"_s).toBool(), false);
        const int row = f.rowOf(u"table"_s);
        QVERIFY(row >= 0);
        QCOMPARE(f.firstColumn(row), (QStringList{u"Łódź"_s, u"Gdańsk"_s}));
        // One undo step back.
        f.page.undo();
        QCOMPARE(f.page.text(), u"# Import\n\n- \n"_s);
        // A file, read as UTF-8 or windows-1250.
        QTemporaryDir dir;
        QFile file(dir.filePath(u"dane.csv"_s));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("Imi\xea,Miasto\nJ\xf3zef,\xa3\xf3"
                   "d\x9f\n\xaf"
                   "aneta,Gda\xf1sk\n"); // windows-1250: ę ó Ł ź Ż ń
        file.close();
        QVERIFY(f.page.insertCsvFile(empty, QUrl::fromLocalFile(file.fileName())).value(u"row"_s).toInt() >= 0);
        QVERIFY2(f.page.text().contains(u"| Imię   | Miasto |"_s), qPrintable(f.page.text()));
        QVERIFY(f.page.text().contains(u"| Józef  | Łódź   |"_s));
        QVERIFY(f.page.text().contains(u"| Żaneta | Gdańsk |"_s));
        // Nothing to read: nothing inserted.
        const QString before = f.page.text();
        QCOMPARE(f.page.insertCsvTable(empty, u"\n\n"_s).value(u"row"_s).toInt(), -1);
        QCOMPARE(f.page.insertCsvFile(empty, QUrl::fromLocalFile(dir.filePath(u"brak.csv"_s))).value(u"row"_s).toInt(),
                 -1);
        QCOMPARE(f.page.text(), before);
        QVERIFY(!f.page.pickCsvInBrowser(empty));
    }

    void chartData()
    {
        Fixture f(Content + u"\n```chart\ntype: bar\nx: Pozycja\ny: Cena\ntitle: Ceny\n```\n"_s);
        const int row = f.rowOf(u"chart"_s);
        QVERIFY(row >= 0);
        const auto data = [&] { return f.role(row, "chartData").toMap(); };
        QVERIFY2(data().value(u"ok"_s).toBool(), qPrintable(data().value(u"error"_s).toString()));
        QCOMPARE(data().value(u"labels"_s).toStringList(),
                 (QStringList{u"Żółta farba"_s, u"Wałek | mały"_s, u"Ćwieki"_s, u"Łata"_s}));
        const QVariantList values = data().value(u"series"_s).toList().value(0).toMap().value(u"values"_s).toList();
        QCOMPARE(values.size(), 4);
        const QList<double> expected{40, 12.5, 0.1, 89};
        for (int i = 0; i < 4; ++i)
            QVERIFY(qFuzzyCompare(values.at(i).toDouble(), expected.at(i)));
        // The chart follows its table.
        const int table = f.rowOf(u"table"_s);
        QSignalSpy changed(f.model(), &QAbstractItemModel::dataChanged);
        f.page.setTableCell(table, 0, 2, u"=2*21"_s);
        QCOMPARE(data().value(u"series"_s).toList().value(0).toMap().value(u"values"_s).toList().value(0),
                 QVariant(42.0));
        // A mistake: the translated message with its line.
        f.page.setTableCell(table, 0, 2, u"40"_s);
        Fixture bad(Content + u"\n```chart\ntype: radar\n```\n"_s);
        const QVariantMap err = bad.role(bad.rowOf(u"chart"_s), "chartData").toMap();
        QCOMPARE(err.value(u"ok"_s).toBool(), false);
        QVERIFY2(err.value(u"error"_s).toString().contains(u"radar"_s), qPrintable(err.value(u"error"_s).toString()));
        // A query chart asks the host.
        Fixture query(
                u"- [ ] jedno #dom\n- [x] drugie #dom\n\n```chart\nquery: type:tasks group:status\ntype: pie\n```\n"_s);
        const QVariantMap q = query.role(query.rowOf(u"chart"_s), "chartData").toMap();
        QVERIFY2(q.value(u"ok"_s).toBool(), qPrintable(q.value(u"error"_s).toString()));
        QCOMPARE(q.value(u"labels"_s).toStringList().size(), 2);
    }

    void chartView()
    {
        Fixture f(Content + u"\n```chart\ntype: line\ny: Cena, Ilość\ntitle: Ceny i ilości\n```\n"_s);
        const int row = f.rowOf(u"chart"_s);
        ChartView v;
        QSignalSpy result(&v, &ChartView::resultChanged);
        v.setSource(f.role(row, "editText").toString());
        v.setChartData(f.role(row, "chartData").toMap());
        QCOMPARE(v.status(), u"ok"_s);
        QVERIFY(v.message().isEmpty());
        QVERIFY2(v.description().startsWith(u"Line chart “Ceny i ilości”: Żółta farba: Cena 40, Ilość 2"_s),
                 qPrintable(v.description()));
        QVERIFY(result.count() > 0);
        // The height follows the width; nothing is laid out wider than asked.
        v.setWidth(700);
        const qreal tall = v.implicitHeight();
        QVERIFY(tall > 100);
        v.setWidth(300);
        QVERIFY(v.implicitHeight() < tall);
        QCOMPARE(v.scene().size.width(), 300.0);
        // Painted in both themes.
        const QString dir = qEnvironmentVariable("BRULION_CHART_SHOTS");
        for (const QString &type : {u"bar"_s, u"line"_s, u"pie"_s}) {
            v.setSource(u"type: "_s + type + u"\ny: Cena, Ilość\ntitle: Ceny i ilości"_s);
            QCOMPARE(v.status(), u"ok"_s);
            for (const bool dark : {false, true}) {
                const QImage img = paintChart(v, 640, dark);
                QVERIFY2(inkOf(img) > 2000, qPrintable(type));
                if (!dir.isEmpty())
                    img.save(QDir(dir).filePath(u"chart-"_s + type + (dark ? u"-dark.png"_s : u".png"_s)));
            }
        }
        // Errors: the model's message; a spec mistake its own.
        v.setChartData({{u"ok"_s, false}, {u"error"_s, u"Brak tabeli."_s}});
        QCOMPARE(v.status(), u"error"_s);
        QCOMPARE(v.message(), u"Brak tabeli."_s);
        QCOMPARE(v.implicitHeight(), 0.0);
        v.setSource(u"kolor: czerwony"_s);
        QVERIFY(v.message().contains(u"kolor"_s));
        // Hostile data maps: labels without values, values that are no numbers.
        v.setSource(u"type: bar"_s);
        v.setChartData(
                {{u"ok"_s, true},
                 {u"labels"_s, QStringList{u"a"_s, u"b"_s}},
                 {u"series"_s, QVariantList{QVariantMap{{u"name"_s, u"x"_s}, {u"values"_s, QVariantList{u"x"_s}}}}}});
        QCOMPARE(v.status(), u"ok"_s);
        QVERIFY(paintChart(v, 400, false).width() == 400);
    }
};

QTEST_MAIN(TestEditorTables)
#include "tst_editor_tables.moc"
