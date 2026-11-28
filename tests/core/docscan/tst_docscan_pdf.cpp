// Scanned pages as one PDF (docscan/scanpdf.h): a JPEG's frame header read (colour, gray, after
// other segments; no JPEG, one cut short), the page sizes (A4's longer side, the picture's
// proportions), and the PDF itself read back by its own structure — as many pages as pictures in
// their order, each MediaBox in the picture's proportions, the pictures' bytes as they are with
// their colour space, a cross-reference table whose offsets point at their objects.
#include "docscan/scanpdf.h"

#include <QRegularExpression>
#include <QTest>

#include <cmath>

using namespace brulion::docscan;
using namespace Qt::StringLiterals;

namespace {

/// The head of a JPEG: SOI, an APP0 segment, a frame header SOF`frame` of width × height with
/// `components`, then a few bytes of "scan" data (enough for jpegInfo(), not for a decoder).
QByteArray jpeg(int width, int height, int components = 3, quint8 frame = 0xc0, const QByteArray &tail = "data")
{
    QByteArray b("\xff\xd8", 2);
    b += QByteArray("\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00", 18);
    b += char(0xff);
    b += char(frame);
    const int length = 8 + 3 * components;
    b += char(length >> 8);
    b += char(length & 0xff);
    b += char(8);
    b += char(height >> 8);
    b += char(height & 0xff);
    b += char(width >> 8);
    b += char(width & 0xff);
    b += char(components);
    for (int c = 0; c < components; ++c)
        b += QByteArray("\x01\x11\x00", 3);
    b += tail;
    b += QByteArray("\xff\xd9", 2);
    return b;
}

struct PdfPage {
    double width = 0;
    double height = 0;
    QByteArray image;
    QByteArray colourSpace;
};

/// The pages of `pdf` in the order of its page tree, read from its objects.
QList<PdfPage> pagesOf(const QByteArray &pdf, int *count)
{
    *count = -1;
    const QRegularExpression countRe(u"/Type /Pages /Kids \\[([^\\]]*)\\] /Count (\\d+)"_s);
    const QString text = QString::fromLatin1(pdf);
    const auto tree = countRe.match(text);
    if (!tree.hasMatch())
        return {};
    *count = tree.captured(2).toInt();
    QList<PdfPage> out;
    const QStringList kids = tree.captured(1).split(u" 0 R"_s, Qt::SkipEmptyParts);
    for (const QString &kid : kids) {
        const QString n = kid.trimmed();
        const QRegularExpression pageRe(
                u"\n"_s + n
                + u" 0 obj\n<< /Type /Page /Parent 3 0 R /MediaBox \\[0 0 ([\\d.]+) ([\\d.]+)\\]"
                  " /Resources << /XObject << /Im0 (\\d+) 0 R"_s);
        const auto page = pageRe.match(text);
        if (!page.hasMatch())
            return {};
        PdfPage p{page.captured(1).toDouble(), page.captured(2).toDouble(), {}, {}};
        const QRegularExpression imageRe(
                u"\n"_s + page.captured(3)
                + u" 0 obj\n<< /Type /XObject /Subtype /Image /Width \\d+ /Height \\d+"
                  " /ColorSpace (/\\w+) /BitsPerComponent 8 /Filter /DCTDecode /Length (\\d+) >>\nstream\n"_s);
        const auto image = imageRe.match(text);
        if (!image.hasMatch())
            return {};
        p.colourSpace = image.captured(1).toLatin1();
        p.image = pdf.mid(image.capturedEnd(0), image.captured(2).toInt());
        out.append(p);
    }
    return out;
}

} // namespace

class TestDocscanPdf : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void jpegHeaders()
    {
        const std::optional<JpegInfo> colour = jpegInfo(jpeg(2480, 3508));
        QVERIFY(colour);
        QCOMPARE(colour->width, 2480);
        QCOMPARE(colour->height, 3508);
        QCOMPARE(colour->components, 3);
        const std::optional<JpegInfo> gray = jpegInfo(jpeg(640, 480, 1, 0xc2)); // (progressive)
        QVERIFY(gray);
        QCOMPARE(gray->width, 640);
        QCOMPARE(gray->components, 1);
        QCOMPARE(jpegInfo(jpeg(10, 20, 4, 0xc1))->components, 4);
        // Not a frame: DHT, JPG, DAC — no frame header follows, so nothing.
        for (const quint8 marker : {quint8(0xc4), quint8(0xc8), quint8(0xcc)})
            QVERIFY2(!jpegInfo(jpeg(10, 20, 3, marker, {})), qPrintable(QString::number(marker, 16)));
        QVERIFY(jpegInfo(jpeg(10, 20, 3, 0xcf)));
        // No JPEG, one cut short, a broken segment, a zero size.
        QVERIFY(!jpegInfo(QByteArray()));
        QVERIFY(!jpegInfo("\x89PNG\r\n\x1a\n"));
        QVERIFY(!jpegInfo(jpeg(10, 20).left(24)));
        QVERIFY(!jpegInfo(jpeg(10, 20).left(29)));
        QVERIFY(jpegInfo(jpeg(10, 20).left(30)));
        QByteArray broken = jpeg(10, 20);
        broken[2] = 'x';
        QVERIFY(!jpegInfo(broken));
        QVERIFY(!jpegInfo(jpeg(0, 20)));
        QCOMPARE(jpegInfo(jpeg(1, 1, 1))->width, 1);
        QCOMPARE(jpegInfo(jpeg(1, 1, 1))->height, 1);
        QVERIFY(!jpegInfo(jpeg(20, 0)));
        QVERIFY(!jpegInfo(jpeg(20, 10, 0)));
    }

    void pageSizes()
    {
        QVERIFY(std::abs(PdfLongSide - 841.89) < 0.01);
        // A4 portrait: 595 × 842 points.
        const QSizeF a4 = pdfPageSize(2480, 3508);
        QCOMPARE(a4.height(), PdfLongSide);
        QVERIFY(std::abs(a4.width() - 595.2) < 0.1);
        const QSizeF landscape = pdfPageSize(400, 100);
        QCOMPARE(landscape.width(), PdfLongSide);
        QCOMPARE(landscape.height(), PdfLongSide / 4);
        QCOMPARE(pdfPageSize(300, 300), QSizeF(PdfLongSide, PdfLongSide));
        QCOMPARE(pdfPageSize(1, 2), QSizeF(PdfLongSide / 2, PdfLongSide));
        QCOMPARE(pdfPageSize(2, 1), QSizeF(PdfLongSide, PdfLongSide / 2));
        QCOMPARE(pdfPageSize(0, 10), QSizeF());
        QCOMPARE(pdfPageSize(10, 0), QSizeF());
        QCOMPARE(pdfPageSize(10, -1), QSizeF());
    }

    void pagesOfAScan()
    {
        const QList<QByteArray> pictures{jpeg(2480, 3508), jpeg(1000, 500, 1, 0xc0, "inny ąę"_ba),
                                         jpeg(800, 800, 3, 0xc2, "trzeci")};
        const QByteArray pdf = scanPdf(pictures);
        QVERIFY(pdf.startsWith("%PDF-1.4\n"));
        QVERIFY(pdf.endsWith("%%EOF\n"));
        int count = 0;
        const QList<PdfPage> pages = pagesOf(pdf, &count);
        QCOMPARE(count, 3);
        QCOMPARE(pages.size(), 3);
        for (int i = 0; i < 3; ++i) {
            QCOMPARE(pages.at(i).image, pictures.at(i));
            const std::optional<JpegInfo> info = jpegInfo(pictures.at(i));
            QVERIFY(std::abs(pages.at(i).width / pages.at(i).height - double(info->width) / info->height) < 0.01);
            QVERIFY(std::abs(std::max(pages.at(i).width, pages.at(i).height) - PdfLongSide) < 0.01);
        }
        QCOMPARE(pages.at(0).colourSpace, "/DeviceRGB");
        QCOMPARE(pages.at(1).colourSpace, "/DeviceGray");
        QVERIFY(pdf.contains("/MediaBox [0 0 595.18 841.89]"));
        QVERIFY(pdf.contains("/MediaBox [0 0 841.89 420.94]"));
        QVERIFY(pdf.contains("/MediaBox [0 0 841.89 841.89]"));
        QVERIFY(pdf.contains("q 595.18 0 0 841.89 0 0 cm /Im0 Do Q"));
        QCOMPARE(scanPdf({jpeg(10, 10, 4)}).count("/DeviceCMYK"), 1);
        // The cross-reference table: one entry per object, each offset at "n 0 obj".
        const qsizetype xrefAt = pdf.lastIndexOf("\nxref\n") + 1;
        const qsizetype start = pdf.lastIndexOf("startxref\n");
        QCOMPARE(pdf.mid(start + 10, pdf.indexOf('\n', start + 10) - start - 10).toLongLong(), xrefAt);
        const QList<QByteArray> lines = pdf.mid(xrefAt).split('\n');
        QCOMPARE(lines.at(1), "0 13");
        QCOMPARE(lines.at(2), "0000000000 65535 f ");
        for (int n = 1; n < 13; ++n) {
            const QByteArray entry = lines.at(2 + n);
            QVERIFY(entry.endsWith(" 00000 n "));
            const qsizetype offset = entry.left(10).toLongLong();
            QVERIFY2(pdf.mid(offset).startsWith(QByteArray(QByteArray::number(n) + " 0 obj\n")),
                     qPrintable(QString::number(n)));
        }
        QVERIFY(pdf.contains("trailer\n<< /Size 13 /Root 1 0 R /Info 2 0 R >>"));
        // The stream lengths: the content's as written.
        QVERIFY(pdf.contains("<< /Length 36 >>\nstream\nq 595.18 0 0 841.89 0 0 cm /Im0 Do Q\nendstream"));
    }

    void noPdfWithoutPictures()
    {
        QVERIFY(scanPdf({}).isEmpty());
        QVERIFY(scanPdf({jpeg(10, 10), "no jpeg"_ba}).isEmpty());
        int count = 0;
        QCOMPARE(pagesOf(scanPdf({jpeg(7, 9)}), &count).size(), 1);
        QCOMPARE(count, 1);
    }
};

QTEST_GUILESS_MAIN(TestDocscanPdf)
#include "tst_docscan_pdf.moc"
