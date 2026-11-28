// The outline read from a PDF's bytes (pdfoutline/pdfoutline.h): files built here object by object
// — a cross-reference table, one with wrong offsets, none, a cross-reference stream with its
// objects in an object stream —, destinations of every kind, titles in every encoding, and hostile
// outlines (loops, depth, many entries, encryption).
#include "pdfoutline/pdfannotate.h"
#include "pdfoutline/pdfoutline.h"

#include <QByteArray>
#include <QFile>
#include <QList>
#include <QTest>

#include <cstdlib>

using namespace Qt::StringLiterals;
using brulion::pdfoutline::Entry;
using brulion::pdfoutline::Limits;
using brulion::pdfoutline::readOutline;
using namespace brulion::pdfoutline;

namespace {

enum class Xref { Table, WrongOffsets, None, Stream };

/// How a cross-reference stream's PDF is broken on purpose ("" each: as it should be).
struct StreamFaults {
    QByteArray objStmLength; ///< the object stream's /Length as written
    QByteArray widths;       ///< the xref stream's /W
};

/// A PDF of `objects` (object n is objects[n-1]; a stream object holds its own "stream" part),
/// its trailer naming /Root 1 0 R (`trailerExtra` more of it).
QByteArray pdfOf(const QList<QByteArray> &objects, Xref xref = Xref::Table, const QByteArray &trailerExtra = {},
                 const StreamFaults &faults = {})
{
    QByteArray out = "%PDF-1.7\n%\xe2\xe3\xcf\xd3\n";
    QList<qsizetype> offsets;
    if (xref == Xref::Stream) {
        // Objects 1… in an object stream (number objects.size() + 1), the xref stream after it.
        const int objStm = int(objects.size()) + 1;
        const int xrefNum = objStm + 1;
        QByteArray header;
        QByteArray body;
        for (int i = 0; i < objects.size(); ++i) {
            header += QByteArray::number(i + 1) + ' ' + QByteArray::number(body.size()) + ' ';
            body += objects.at(i) + '\n';
        }
        const QByteArray data = header + body;
        const QByteArray packed = qCompress(data).mid(4); // a zlib stream (qCompress: 4 bytes of length first)
        const qsizetype objStmAt = out.size();
        out += QByteArray::number(objStm) + " 0 obj\n<< /Type /ObjStm /N " + QByteArray::number(objects.size())
               + " /First " + QByteArray::number(header.size()) + " /Filter /FlateDecode /Length "
               + (faults.objStmLength.isEmpty() ? QByteArray::number(packed.size()) : faults.objStmLength)
               + " >>\nstream\r\n" + packed + "\nendstream\nendobj\n";
        const qsizetype xrefAt = out.size();
        // Rows of /W [1 4 2]: type, field 2, field 3 — PNG-Up predicted (each row's bytes minus the row above).
        QList<QByteArray> rows;
        const auto row = [](int type, quint32 a, quint16 b) {
            QByteArray r(7, '\0');
            r[0] = char(type);
            for (int k = 0; k < 4; ++k)
                r[1 + k] = char((a >> (8 * (3 - k))) & 0xff);
            r[5] = char(b >> 8);
            r[6] = char(b & 0xff);
            return r;
        };
        rows.append(row(0, 0, 0xffff));
        for (int i = 0; i < objects.size(); ++i)
            rows.append(row(2, quint32(objStm), quint16(i)));
        rows.append(row(1, quint32(objStmAt), 0));
        rows.append(row(1, quint32(xrefAt), 0));
        // Each row with the next of PNG's five filters (None, Sub, Up, Average, Paeth).
        const auto paeth = [](int a, int b, int c) {
            const int p = a + b - c;
            const int pa = std::abs(p - a), pb = std::abs(p - b), pc = std::abs(p - c);
            return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
        };
        QByteArray predicted;
        QByteArray above(7, '\0');
        for (qsizetype n = 0; n < rows.size(); ++n) {
            const QByteArray &r = rows.at(n);
            const int filter = int(n % 5);
            predicted += char(filter);
            for (int k = 0; k < 7; ++k) {
                const int x = quint8(r[k]), left = k ? quint8(r[k - 1]) : 0, up = quint8(above[k]);
                const int upLeft = k ? quint8(above[k - 1]) : 0;
                const int by[] = {0, left, up, (left + up) / 2, paeth(left, up, upLeft)};
                predicted += char(x - by[filter]);
            }
            above = r;
        }
        const QByteArray xrefData = qCompress(predicted).mid(4);
        out += QByteArray::number(xrefNum) + " 0 obj\n<< /Type /XRef /Size " + QByteArray::number(xrefNum + 1)
               + " /W " + (faults.widths.isEmpty() ? QByteArray("[1 4 2]") : faults.widths) + " /Root 1 0 R " + trailerExtra
               + " /Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 7 >> /Length "
               + QByteArray::number(xrefData.size()) + " >>\nstream\n" + xrefData + "\nendstream\nendobj\n";
        out += "startxref\n" + QByteArray::number(xrefAt) + "\n%%EOF\n";
        return out;
    }
    for (int i = 0; i < objects.size(); ++i) {
        offsets.append(out.size());
        out += QByteArray::number(i + 1) + " 0 obj\n" + objects.at(i) + "\nendobj\n";
    }
    if (xref == Xref::None) {
        out += "trailer\n<< /Size " + QByteArray::number(objects.size() + 1) + " /Root 1 0 R " + trailerExtra
               + " >>\n%%EOF\n";
        return out;
    }
    const qsizetype xrefAt = out.size();
    out += "xref\n0 " + QByteArray::number(objects.size() + 1) + "\n0000000000 65535 f \n";
    for (const qsizetype at : offsets) {
        const qsizetype written = xref == Xref::WrongOffsets ? at + 7 : at;
        out += QByteArray::number(written).rightJustified(10, '0') + " 00000 n \n";
    }
    out += "trailer\n<< /Size " + QByteArray::number(objects.size() + 1) + " /Root 1 0 R " + trailerExtra
           + " >>\nstartxref\n" + QByteArray::number(xrefAt) + "\n%%EOF\n";
    return out;
}

/// Three A4 pages (842 pt high: objects 3, 4, 5), the outline at object 6, its entries from 7 on.
QList<QByteArray> withOutline(const QList<QByteArray> &entries, const QByteArray &catalogExtra = {})
{
    QList<QByteArray> objects{
            "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R " + catalogExtra + " >>",
            "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 595 842] >>",
            "<< /Type /Page /Parent 2 0 R >>",
            "<< /Type /Page /Parent 2 0 R >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 842 595] >>",
            "<< /Type /Outlines /First 7 0 R /Last 7 0 R >>",
    };
    objects += entries;
    return objects;
}

QStringList lines(const QList<Entry> &entries)
{
    QStringList out;
    for (const Entry &e : entries)
        out.append(QString(e.level * 2, u' ') + e.title + u" → "_s + QString::number(e.page)
                   + (e.top >= 0 ? u" @"_s + QString::number(e.top, 'f', 2) : QString()));
    return out;
}

} // namespace

class TestPdfOutline : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void nestedOutline_data()
    {
        QTest::addColumn<int>("xref");
        QTest::newRow("a cross-reference table") << int(Xref::Table);
        QTest::newRow("its offsets wrong") << int(Xref::WrongOffsets);
        QTest::newRow("no table at all") << int(Xref::None);
        QTest::newRow("a cross-reference stream, objects in a stream") << int(Xref::Stream);
    }
    void nestedOutline()
    {
        // Two chapters, the first with two sections; destinations of each kind; Polish titles.
        QFETCH(int, xref);
        const QList<QByteArray> objects = withOutline(
                {"<< /Title (Rozdzia\\233 1) /Parent 6 0 R /Next 10 0 R /First 8 0 R /Last 9 0 R /Count 2 "
                 "/Dest [3 0 R /XYZ 0 842 0] >>",
                 "<< /Title <FEFF017C00F3014200770020> /Parent 7 0 R /Next 9 0 R /Dest [4 0 R /XYZ 72 421 null] >>",
                 "<< /Title (Sekcja \\(2\\)) /Parent 7 0 R /Prev 8 0 R /A << /S /GoTo /D [4 0 R /FitH 210.5] >> >>",
                 "<< /Title (Rozdzia\\233 2) /Parent 6 0 R /Prev 7 0 R /Dest [5 0 R /Fit] >>"});
        QList<QByteArray> fixed = objects;
        fixed[5] = "<< /Type /Outlines /First 7 0 R /Last 10 0 R /Count 2 >>";
        const QList<Entry> got = readOutline(pdfOf(fixed, Xref(xref)));
        QCOMPARE(lines(got), (QStringList{u"Rozdział 1 → 1 @0.00"_s, u"  żółw  → 2 @0.50"_s, u"  Sekcja (2) → 2 @0.75"_s,
                                          u"Rozdział 2 → 3"_s}));
    }

    void destinations()
    {
        // (A name's #xx is its byte; "#2" without two hex digits is the sign itself.)
        // A named destination in the catalog's /Dests, one in the /Names tree (with /Kids and
        // /Limits), a page number instead of a page, /FitR's top, a link to another file, none.
        QList<QByteArray> objects{
                "<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R /Dests 12 0 R /Names << /Dests 13 0 R >> >>",
                "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 600 800] >>",
                "<< /Type /Page /Parent 2 0 R >>",
                "<< /Type /Page /Parent 2 0 R >>",
                "<< /Type /Outlines /First 6 0 R /Last 11 0 R >>",
                "<< /Title (Stara nazwa) /Next 7 0 R /Dest /wstep >>",
                "<< /Title (Z drzewa) /Next 8 0 R /Dest (koniec) >>",
                "<< /Title (Numer strony) /Next 9 0 R /Dest [1 /FitR 0 0 100 600] >>",
                "<< /Title (Inny plik) /Next 10 0 R /A << /S /GoToR /F (inny.pdf) /D [0 /Fit] >> >>",
                "<< /Title (Nieznana nazwa) /Next 11 0 R /Dest (nie-ma) >>",
                "<< /Title (Grupa) /Next 15 0 R >>",
                "<< /wstep << /D [3 0 R /XYZ 0 400 0] >> >>",
                "<< /Kids [14 0 R] >>",
                "<< /Limits [(a) (z)] /Names [(alfa) [3 0 R /Fit] (koniec) [4 0 R /FitBH 200]] >>",
                "<< /Title (Nazwa z #) /Dest /na#C5#BCwa#2 >>"};
        objects[11] = "<< /wstep << /D [3 0 R /XYZ 0 400 0] >> /na\xC5\xBCwa#2 [4 0 R /Fit] >>";
        QCOMPARE(lines(readOutline(pdfOf(objects))),
                 (QStringList{u"Stara nazwa → 1 @0.50"_s, u"Z drzewa → 2 @0.75"_s, u"Numer strony → 2 @0.25"_s,
                              u"Inny plik → 0"_s, u"Nieznana nazwa → 0"_s, u"Grupa → 0"_s, u"Nazwa z # → 2"_s}));
    }

    void titleEncodings()
    {
        const QList<QByteArray> objects = withOutline(
                {"<< /Title <EFBBBF5AC5BCC3B3C582C487> /Next 8 0 R >>",           // UTF-8 with its BOM
                 "<< /Title (\\225\\233\\204\\240 \\(2\\)\\\\) /Next 9 0 R >>",   // PDFDocEncoding: Ł ł — € (2) and a backslash
                 "<< /Title (dwie\\\nlinie\\r\\noraz \\164ekst \\\r\ni dalej) >>"}); // continued lines, \r\n, octal
        QList<QByteArray> fixed = objects;
        fixed[5] = "<< /Type /Outlines /First 7 0 R /Last 9 0 R >>";
        const QList<Entry> got = readOutline(pdfOf(fixed));
        QCOMPARE(got.size(), 3);
        QCOMPARE(got.at(0).title, u"Zżółć"_s);
        QCOMPARE(got.at(1).title, u"Łł—€ (2)\\"_s);
        QCOMPARE(got.at(2).title, u"dwielinie\r\noraz tekst i dalej"_s);
        // UTF-16BE to the last code unit: a surrogate pair, an odd last byte dropped, a BOM alone.
        QList<QByteArray> sixteen = withOutline({"<< /Title <FEFFD83DDE00017C> /Next 8 0 R >>",
                                                 "<< /Title (\\376\\377\\001\\101\\000) /Next 9 0 R >>", "<< /Title <FEFF> >>"});
        sixteen[5] = "<< /Type /Outlines /First 7 0 R >>";
        const QList<Entry> wide = readOutline(pdfOf(sixteen));
        QCOMPARE(wide.size(), 3);
        QCOMPARE(wide.at(0).title, u"😀ż"_s);
        QCOMPARE(wide.at(1).title, u"Ł"_s); // (FE FF 01 41 00: the odd last byte dropped)
        QCOMPARE(wide.at(2).title, QString());
    }

    void hostile_data()
    {
        QTest::addColumn<QList<QByteArray>>("entries");
        QTest::addColumn<int>("expected");
        // Two entries each other's /Next, the first its own /First child (tst_pdfpages' looping outline).
        QTest::newRow("a loop") << QList<QByteArray>{"<< /Title (Raz) /Next 8 0 R /First 7 0 R /Dest [3 0 R /Fit] >>",
                                                     "<< /Title (Dwa) /Next 7 0 R /Dest [3 0 R /Fit] >>"}
                                << 2;
        QTest::newRow("a child that is its parent's sibling")
                << QList<QByteArray>{"<< /Title (A) /First 8 0 R /Next 8 0 R >>", "<< /Title (B) /Next 7 0 R >>"} << 2;
        QTest::newRow("a missing object") << QList<QByteArray>{"<< /Title (A) /Next 99 0 R /First 98 0 R >>"} << 1;
        QTest::newRow("no title, a number for a title")
                << QList<QByteArray>{"<< /Next 8 0 R >>", "<< /Title 5 >>"} << 2;
        QTest::newRow("not a dictionary") << QList<QByteArray>{"[1 2 3]"} << 0;
    }
    void hostile()
    {
        QFETCH(QList<QByteArray>, entries);
        QFETCH(int, expected);
        QCOMPARE(readOutline(pdfOf(withOutline(entries))).size(), expected);
    }

    void deepAndLong()
    {
        // 40 levels deep: at most maxDepth; 6000 siblings: at most maxItems.
        QList<QByteArray> deep;
        for (int i = 0; i < 40; ++i)
            deep.append("<< /Title (Poziom " + QByteArray::number(i) + ") /First " + QByteArray::number(8 + i)
                        + " 0 R /Dest [3 0 R /Fit] >>");
        const QList<Entry> d = readOutline(pdfOf(withOutline(deep)));
        QCOMPARE(d.size(), 32);
        QCOMPARE(d.last().level, 31);
        QList<QByteArray> many;
        for (int i = 0; i < 6000; ++i)
            many.append("<< /Title (Wpis) /Next " + QByteArray::number(8 + i) + " 0 R >>");
        QCOMPARE(readOutline(pdfOf(withOutline(many))).size(), 5000);
        Limits small;
        small.maxItems = 10;
        small.maxDepth = 3;
        QCOMPARE(readOutline(pdfOf(withOutline(many)), small).size(), 10);
        QCOMPARE(readOutline(pdfOf(withOutline(deep)), small).size(), 3);
    }

    void aRealFile()
    {
        // tests/data/pdf/spis.pdf, written by Qt's own PDF writer and poppler-checked
        // (tst_pdfpages outline): the same entries, levels, pages and places.
        QFile f(QStringLiteral(BRULION_TEST_DATA) + u"/pdf/spis.pdf"_s);
        QVERIFY(f.open(QIODevice::ReadOnly));
        const QList<Entry> got = readOutline(f.readAll());
        QCOMPARE(got.size(), 5);
        const QStringList titles{u"Wstęp"_s, u"Rozdział 2 — żółw"_s, u"Podrozdział 2.1"_s, u"Rozdział 3"_s, u"Bez celu"_s};
        const QList<int> levels{0, 0, 1, 0, 0};
        const QList<int> pages{1, 2, 2, 3, 0};
        for (int i = 0; i < 5; ++i) {
            QCOMPARE(got.at(i).title, titles.at(i));
            QCOMPARE(got.at(i).level, levels.at(i));
            QCOMPARE(got.at(i).page, pages.at(i));
        }
        QVERIFY(got.at(0).top < 0.01);
        QVERIFY2(qAbs(got.at(1).top - 0.5) < 0.02, qPrintable(QString::number(got.at(1).top)));
        QVERIFY(got.at(2).top < 0.01);
        QVERIFY2(qAbs(got.at(3).top - 142.0 / 842) < 0.02, qPrintable(QString::number(got.at(3).top)));
        QCOMPARE(got.at(4).top, -1.0);
    }

    void brokenStreams_data()
    {
        QTest::addColumn<QByteArray>("length");
        QTest::addColumn<QByteArray>("widths");
        QTest::addColumn<int>("expected");
        QTest::newRow("as it should be") << QByteArray() << QByteArray() << 4;
        // Its /Length an object inside the very stream: no endless loop, "endstream" found instead.
        QTest::newRow("its length inside itself") << QByteArray("2 0 R") << QByteArray() << 4;
        QTest::newRow("its length too long") << QByteArray("999999") << QByteArray() << 4;
        QTest::newRow("its length a word") << QByteArray("/Duzo") << QByteArray() << 4;
        // Rows it cannot read: the objects are only inside the object stream, so none.
        QTest::newRow("two widths") << QByteArray() << QByteArray("[1 4]") << 0;
        QTest::newRow("no widths") << QByteArray() << QByteArray("[0 0 0]") << 0;
    }
    void brokenStreams()
    {
        QFETCH(QByteArray, length);
        QFETCH(QByteArray, widths);
        QFETCH(int, expected);
        QList<QByteArray> objects = withOutline(
                {"<< /Title (A) /Next 8 0 R /First 10 0 R >>", "<< /Title (B) /Next 9 0 R >>", "<< /Title (C) >>",
                 "<< /Title (A.1) >>"});
        objects[5] = "<< /Type /Outlines /First 7 0 R >>";
        QCOMPARE(readOutline(pdfOf(objects, Xref::Stream, {}, {length, widths})).size(), expected);
    }

    void destinationEdges()
    {
        // Pages without any /MediaBox (no top then), a page number past the last or below the
        // first, destinations too short for their top, a /Names array of an odd length.
        const QList<QByteArray> objects{
                "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R /Names << /Dests 12 0 R >> >>",
                "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
                "<< /Type /Page /Parent 2 0 R >>",
                "<< /Type /Outlines /First 5 0 R >>",
                "<< /Title (Bez rozmiaru) /Next 6 0 R /Dest [3 0 R /XYZ 0 400 0] >>",
                "<< /Title (Za daleko) /Next 7 0 R /Dest [1 /Fit] >>",
                "<< /Title (Ujemna) /Next 8 0 R /Dest [-1 /Fit] >>",
                "<< /Title (Krotka) /Next 9 0 R /Dest [3 0 R /XYZ 0] >>",
                "<< /Title (Sama strona) /Next 10 0 R /Dest [3 0 R] >>",
                "<< /Title (Nieparzyste) /Next 11 0 R /Dest (b) >>",
                "<< /Title (\\200\\177\\240\\241) /Dest [0 /FitR 0 0 1] >>",
                "<< /Names [(a) [3 0 R /Fit] (b)] >>"};
        QCOMPARE(lines(readOutline(pdfOf(objects))),
                 (QStringList{u"Bez rozmiaru → 1"_s, u"Za daleko → 0"_s, u"Ujemna → 0"_s, u"Krotka → 1"_s,
                              u"Sama strona → 1"_s, u"Nieparzyste → 0"_s, u"•\u007F€¡ → 1"_s}));
    }

    void damagedFiles()
    {
        // Every prefix of a file, every byte of it changed, trailing junk past startxref's window:
        // never a crash, never more entries than the file has.
        QList<QByteArray> objects = withOutline({"<< /Title (Raz) /Next 8 0 R /Dest [3 0 R /XYZ 0 421 0] >>",
                                                 "<< /Title (Dwa \\\r3) /First 9 0 R >>", "<< /Title <FEFF0141> >>"});
        objects[5] = "<< /Type /Outlines /First 7 0 R >>";
        for (const Xref kind : {Xref::Table, Xref::Stream}) {
            const QByteArray whole = pdfOf(objects, kind);
            QCOMPARE(readOutline(whole).size(), 3);
            for (qsizetype n = 0; n < whole.size(); n += 3)
                QVERIFY(readOutline(whole.left(n)).size() <= 3);
            for (qsizetype at = 0; at < whole.size(); at += 2) {
                for (const char c : {'(', ')', '<', '>', '[', '\\', '/', '9', ' '}) {
                    QByteArray changed = whole;
                    changed[at] = c;
                    QVERIFY(readOutline(changed).size() <= 3);
                }
            }
            QCOMPARE(readOutline(QByteArray(whole + QByteArray(2000, ' '))).size(), kind == Xref::Table ? 3 : 0);
        }
        QCOMPARE(readOutline(pdfOf(objects)).at(1).title, u"Dwa 3"_s); // (a line continued by CR alone)
        // A dictionary closed by a single '>': not one.
        QVERIFY(readOutline(pdfOf(withOutline({"<< /Title (A) /Dest [3 0 R /Fit] > >>"}))).isEmpty());
    }

    void noOutline()
    {
        // No /Outlines, an encrypted file, garbage, an empty file, arrays nested past any sense.
        const QList<QByteArray> plain{"<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [] /Count 0 >>"};
        QVERIFY(readOutline(pdfOf(plain)).isEmpty());
        const QList<QByteArray> objects = withOutline({"<< /Title (Tajne) >>"});
        QCOMPARE(readOutline(pdfOf(objects)).size(), 1);
        QVERIFY(readOutline(pdfOf(objects, Xref::Table, "/Encrypt 99 0 R")).isEmpty());
        QVERIFY(readOutline("to nie jest PDF").isEmpty());
        QVERIFY(readOutline(QByteArrayView()).isEmpty());
        QVERIFY(readOutline(pdfOf(withOutline({"<< /Title (A) /Dest " + QByteArray(100'000, '[') + " >>"}))).size() <= 1);
        QVERIFY(readOutline(pdfOf(withOutline({"<< /Title (Niedokończony"}))).size() <= 1);
    }

    // ---- annotations made in Brulion (pdfannotate.h) -----------------------------------------

    static NewAnnotation highlight(int page, QRectF area, const QString &text)
    {
        NewAnnotation a;
        a.kind = NewAnnotation::Kind::Highlight;
        a.page = page;
        a.areas = {area};
        a.text = text;
        a.author = u"Łucja"_s;
        a.when = QDateTime(QDate(2026, 11, 28), QTime(18, 30));
        return a;
    }

    void annotationsAdded_data()
    {
        QTest::addColumn<int>("xref");
        QTest::newRow("a cross-reference table") << int(Xref::Table);
        QTest::newRow("a cross-reference stream, pages in an object stream") << int(Xref::Stream);
    }
    void annotationsAdded()
    {
        // A highlight on page 2 and a note on page 3 (landscape): appended, the file before them
        // untouched; read back where they were put; the outline still read.
        QFETCH(int, xref);
        QList<QByteArray> objects = withOutline({"<< /Title (Wst\352p) /Parent 6 0 R /Dest [3 0 R /Fit] >>"});
        const QByteArray pdf = pdfOf(objects, Xref(xref));
        NewAnnotation note = highlight(3, QRectF(0.1, 0.2, 0, 0), u"Notatka (z nawiasem) — żółw"_s);
        note.kind = NewAnnotation::Kind::Note;
        QString error;
        const std::optional<QByteArray> out =
                addAnnotations(pdf, {highlight(2, QRectF(0.1, 0.5, 0.8, 0.02), u"Ważne"_s), note}, &error);
        QVERIFY2(out, qPrintable(error));
        QVERIFY(out->startsWith(pdf));
        QVERIFY(out->endsWith("%%EOF\n"));
        const QList<Annotation> got = readAnnotations(*out);
        QCOMPARE(got.size(), 2);
        QCOMPARE(got[0].page, 2);
        QCOMPARE(got[0].kind, u"Highlight"_s);
        QCOMPARE(got[0].text, u"Ważne"_s);
        QCOMPARE(got[0].author, u"Łucja"_s);
        QVERIFY2(std::abs(got[0].area.top() - 0.5) < 1e-3 && std::abs(got[0].area.left() - 0.1) < 1e-3
                         && std::abs(got[0].area.width() - 0.8) < 1e-3 && std::abs(got[0].area.height() - 0.02) < 1e-3,
                 qPrintable(u"%1 %2 %3 %4"_s.arg(got[0].area.left()).arg(got[0].area.top()).arg(got[0].area.width()).arg(got[0].area.height())));
        QCOMPARE(got[1].page, 3);
        QCOMPARE(got[1].kind, u"Text"_s);
        QCOMPARE(got[1].text, u"Notatka (z nawiasem) — żółw"_s);
        QVERIFY(std::abs(got[1].area.left() - 0.1) < 1e-3 && std::abs(got[1].area.top() - 0.2) < 1e-3);
        QCOMPARE(lines(readOutline(*out)), lines(readOutline(pdf)));
        QVERIFY(readAnnotations(pdf).isEmpty());
        // Again on the updated file: a second update after the first, both read.
        const std::optional<QByteArray> twice = addAnnotations(*out, {highlight(2, QRectF(0.2, 0.1, 0.3, 0.05), u"Druga"_s)});
        QVERIFY(twice && twice->startsWith(*out));
        const QList<Annotation> all = readAnnotations(*twice);
        QCOMPARE(all.size(), 3);
        QCOMPARE(all[0].text, u"Ważne"_s);
        QCOMPARE(all[1].text, u"Druga"_s);
    }

    void annotationsKeepThePagesOwn()
    {
        // A page's own /Annots — written in it, or an array object of its own — stay, the new after them.
        QList<QByteArray> objects = withOutline({"<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
                                                 "<< /Type /Annot /Subtype /Text /Rect [10 10 30 30] /Contents (Stara) >>",
                                                 "[8 0 R]"});
        objects[2] = "<< /Type /Page /Parent 2 0 R /Annots [8 0 R] >>";
        objects[3] = "<< /Type /Page /Parent 2 0 R /Annots 9 0 R >>";
        const std::optional<QByteArray> out = addAnnotations(
                pdfOf(objects), {highlight(1, QRectF(0.1, 0.1, 0.1, 0.1), u"Nowa 1"_s), highlight(2, QRectF(0.1, 0.1, 0.1, 0.1), u"Nowa 2"_s)});
        QVERIFY(out);
        QStringList texts;
        for (const Annotation &a : readAnnotations(*out))
            texts << QString::number(a.page) + u' ' + a.text;
        QCOMPARE(texts, (QStringList{u"1 Stara"_s, u"1 Nowa 1"_s, u"2 Stara"_s, u"2 Nowa 2"_s}));
    }

    // The update's bytes: every new or changed object where its cross-reference entry says, the
    // places in PDF units (a MediaBox not at the origin; none at all: US Letter), names escaped.
    void annotationsExactBytes()
    {
        QList<QByteArray> objects = withOutline({"<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>"});
        objects[1] = "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>";
        objects[2] = "<< /Type /Page /Parent 2 0 R /MediaBox [10 20 605 862] /Dziwna#20nazwa /A#23B >>";
        objects[3] = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 0 0] >>";
        objects[4] = "<< /Type /Page /Parent 2 0 R >>"; // (no longer a kid)
        NewAnnotation note = highlight(2, QRectF(0.5, 0.5, 0, 0), u"x"_s);
        note.kind = NewAnnotation::Kind::Note;
        NewAnnotation first = highlight(1, QRectF(0.1, 0.5, 0.8, 0.02), u"y"_s);
        NewAnnotation corner = highlight(1, QRectF(0.1, 0.2, 0, 0), u"z"_s);
        corner.kind = NewAnnotation::Kind::Note;
        const QByteArray pdf = pdfOf(objects);
        const std::optional<QByteArray> out = addAnnotations(pdf, {first, corner, note});
        QVERIFY(out);
        const QByteArray update = out->mid(pdf.size());
        QVERIFY2(update.contains("/QuadPoints [69.5 441 545.5 441 69.5 424.16 545.5 424.16]"), update.constData());
        QVERIFY2(update.contains("/Rect [69.5 424.16 545.5 441]"), update.constData());
        QVERIFY2(update.contains("/Rect [69.5 673.6 89.5 693.6]"), update.constData());
        QVERIFY2(update.contains("/Rect [306 376 326 396]"), update.constData()); // (US Letter's middle)
        QVERIFY2(update.contains("/Dziwna#20nazwa /A#23B"), update.constData());
        QVERIFY(update.contains("/Subtype /Highlight") && update.contains("/Subtype /Text"));
        QVERIFY(update.contains("/M <443a3230323631313238313833303030>")); // D:20261128183000
        // The table: each entry's offset at its object's "num gen obj".
        const qsizetype table = out->lastIndexOf("\nxref\n") + 1;
        QVERIFY(table > pdf.size());
        const qsizetype startxref = out->lastIndexOf("startxref\n");
        QCOMPARE(out->mid(startxref + 10).split('\n').first().toLongLong(), qint64(table));
        const QList<QByteArray> rows = out->mid(table, out->indexOf("trailer", table) - table).split('\n');
        int entries = 0;
        int num = 0;
        for (const QByteArray &row : rows.mid(1)) {
            const QList<QByteArray> parts = row.trimmed().split(' ');
            if (parts.size() == 2) {
                num = parts[0].toInt();
                continue;
            }
            if (parts.size() != 3)
                continue;
            QCOMPARE(row.size(), 19); // (+ the \n split off: 20 bytes)
            const QByteArray at = out->mid(parts[0].toLongLong(), 30);
            const QByteArray expected = QByteArray::number(num) + ' ' + QByteArray::number(parts[1].toInt()) + " obj";
            QVERIFY2(at.startsWith(expected), at.constData());
            ++num;
            ++entries;
        }
        QCOMPARE(entries, 5); // three annotations, two pages
        const QByteArray prev = "/Prev " + pdf.mid(pdf.lastIndexOf("startxref") + 10).split('\n').first();
        QVERIFY(out->contains(prev));
        // A file without startxref (no table at all): it cannot be updated.
        QString error;
        QVERIFY(!addAnnotations(pdfOf(objects, Xref::None), {first}, &error));
        QCOMPARE(error, u"unreadable"_s);
    }

    // Removing and changing annotations: the page's own (an object, or written in its /Annots)
    // and Brulion's, by their indexes; an incremental update again.
    void annotationsChanged()
    {
        QList<QByteArray> objects = withOutline({"<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
                                                 "<< /Type /Annot /Subtype /Text /Rect [10 10 30 30] /Contents (Stara) >>"});
        objects[2] = "<< /Type /Page /Parent 2 0 R /Annots [8 0 R << /Type /Annot /Subtype /Text /Rect [40 40 60 60] "
                     "/Contents (Wpisana) >>] >>";
        const QByteArray pdf = pdfOf(objects);
        const std::optional<QByteArray> added = addAnnotations(pdf, {highlight(1, QRectF(0.1, 0.1, 0.2, 0.05), u"Nowa"_s)});
        QVERIFY(added);
        QList<Annotation> got = readAnnotations(*added);
        QCOMPARE(got.size(), 3);
        QCOMPARE(got[2].index, 2);
        using Change = AnnotationChange;
        QString error;
        const std::optional<QByteArray> changed = changeAnnotations(
                *added, {{Change::Kind::SetText, 1, 0, u"Poprawiona — żółw"_s}, {Change::Kind::SetText, 1, 1, u"Też"_s},
                         {Change::Kind::Remove, 1, 2, {}}},
                &error);
        QVERIFY2(changed, qPrintable(error));
        QVERIFY(changed->startsWith(*added));
        got = readAnnotations(*changed);
        QCOMPARE(got.size(), 2);
        QCOMPARE(got[0].text, u"Poprawiona — żółw"_s);
        QCOMPARE(got[1].text, u"Też"_s);
        // Two removals of one page by the old indexes; then an empty text removes /Contents.
        const std::optional<QByteArray> fewer =
                changeAnnotations(*added, {{Change::Kind::Remove, 1, 0, {}}, {Change::Kind::Remove, 1, 2, {}}});
        QVERIFY(fewer);
        got = readAnnotations(*fewer);
        QCOMPARE(got.size(), 1);
        QCOMPARE(got[0].text, u"Wpisana"_s);
        const std::optional<QByteArray> blank = changeAnnotations(*fewer, {{Change::Kind::SetText, 1, 0, QString()}});
        QVERIFY(blank);
        QCOMPARE(readAnnotations(*blank).first().text, QString());
        // What is none: said, nothing made.
        QVERIFY(!changeAnnotations(*added, {{Change::Kind::Remove, 1, 7, {}}}, &error));
        QCOMPARE(error, u"annotation"_s);
        QVERIFY(!changeAnnotations(*added, {{Change::Kind::Remove, 9, 0, {}}}, &error));
        QCOMPARE(error, u"page"_s);
        QCOMPARE(changeAnnotations(*added, {}).value_or(QByteArray()), *added);
    }

    // "Make searchable": a scan's recognized words over its page as invisible text — the page's
    // own content wrapped in q … Q, a font of its own in its resources (inherited ones kept).
    void textLayer()
    {
        QList<QByteArray> objects = withOutline({"<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>",
                                                 "<< /Length 16 >>\nstream\n1 0 0 1 50 50 cm\nendstream",
                                                 "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >> >> >>"});
        objects[1] = "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 595 842] /Resources 9 0 R >>";
        objects[2] = "<< /Type /Page /Parent 2 0 R /Contents 8 0 R >>";
        const QByteArray pdf = pdfOf(objects);
        QString error;
        const std::optional<QByteArray> out = addTextLayer(
                pdf, {{1, {{u"Żółw"_s, QRectF(0.1, 0.1, 0.2, 0.02)}, {u"(nawias)\\"_s, QRectF(0.4, 0.1, 0.3, 0.02)},
                           {u"日本"_s, QRectF(0.1, 0.2, 0.1, 0.02)}}}},
                &error);
        QVERIFY2(out, qPrintable(error));
        QVERIFY(out->startsWith(pdf));
        const QByteArray update = out->mid(pdf.size());
        QVERIFY2(update.contains("3 Tr"), update.constData());
        QVERIFY2(update.contains("(\\217\\363\\206w) Tj"), update.constData());   // Żółw in the font's encoding
        QVERIFY2(update.contains("(\\(nawias\\)\\\\) Tj"), update.constData());   // escaped
        QVERIFY2(update.contains(QByteArray("(?").append("?) Tj")), update.constData());                  // no glyphs for them
        QVERIFY2(update.contains("/Differences [128 /aogonek /Aogonek /cacute"), update.constData());
        QVERIFY2(update.contains("/BaseFont /Helvetica"), update.constData());
        // The page: its own content between a q and a Q, the words after; the inherited font kept.
        QVERIFY2(update.contains("/Contents ["), update.constData());
        QVERIFY2(update.contains(" 8 0 R "), update.constData());
        QVERIFY2(update.contains("/F1 <<") && update.contains("/BrulionOcr "), update.constData());
        // A word's place: x of its box's left in PDF units, its baseline near the box's bottom.
        QVERIFY2(update.contains("1 0 0 1 59.5 744.328 Tm"), update.constData()); // 0.1·595; the bottom 842 − 0.12·842, + 0.2 of the size
        // The outline and the annotations still read; a page that is none refused.
        QCOMPARE(lines(readOutline(*out)), lines(readOutline(pdf)));
        QVERIFY(!addTextLayer(pdf, {{7, {{u"x"_s, QRectF(0, 0, 0.1, 0.1)}}}}, &error));
        QCOMPARE(error, u"page"_s);
        QCOMPARE(addTextLayer(pdf, {}).value_or(QByteArray()), pdf);
    }

    void annotationsRefused()
    {
        QString error;
        const QByteArray pdf = pdfOf(withOutline({"<< /Title (A) /Parent 6 0 R /Dest [3 0 R /Fit] >>"}));
        QVERIFY(!addAnnotations(pdf, {highlight(4, QRectF(0, 0, 0.1, 0.1), u"x"_s)}, &error));
        QCOMPARE(error, u"page"_s);
        QVERIFY(!addAnnotations(pdf, {highlight(0, QRectF(0, 0, 0.1, 0.1), u"x"_s)}, &error));
        QVERIFY(!addAnnotations(pdfOf(withOutline({}), Xref::Table, "/Encrypt 99 0 R"), {highlight(1, QRectF(), u"x"_s)}, &error));
        QCOMPARE(error, u"encrypted"_s);
        QVERIFY(!addAnnotations("to nie jest PDF", {highlight(1, QRectF(), u"x"_s)}, &error));
        QCOMPARE(error, u"not-pdf"_s);
        // Nothing to add: the file as it was.
        QCOMPARE(addAnnotations(pdf, {}).value_or(QByteArray()), pdf);
    }
};

QTEST_GUILESS_MAIN(TestPdfOutline)
#include "tst_pdfoutline.moc"
