// "Make searchable…"'s words (pdftextlayer.h): the pages OCR read, their words cut from the page's
// text at their ranges with their boxes; pages without recognized words, empty words and ranges
// outside the text left out.
#include "pdftextlayer.h"

#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion;

class TestPdfTextLayer : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void words()
    {
        attachments::Page scanned;
        scanned.source = attachments::PageSource::Ocr;
        scanned.text = u"Zażółć gęślą\njaźń"_s;
        scanned.words = {{0, 6, QRectF(0.1, 0.1, 0.2, 0.02)},
                         {7, 5, QRectF(0.35, 0.1, 0.2, 0.02)},
                         {13, 4, QRectF(0.1, 0.13, 0.1, 0.02)},
                         {15, 40, QRectF(0.5, 0.5, 0.1, 0.1)},  // (past the text's end)
                         {3, 0, QRectF(0.5, 0.5, 0.1, 0.1)}};  // (empty)
        attachments::Page layered;
        layered.source = attachments::PageSource::TextLayer;
        layered.text = u"Ma już tekst"_s;
        attachments::Page nothing;
        nothing.source = attachments::PageSource::Ocr;
        const QList<pdfoutline::PageText> layer = pdfview::textLayerOf({{1, layered}, {2, scanned}, {3, nothing}});
        QCOMPARE(layer.size(), 1);
        QCOMPARE(layer.first().page, 2);
        QStringList texts;
        for (const pdfoutline::LayerWord &w : layer.first().words)
            texts << w.text;
        QCOMPARE(texts, (QStringList{u"Zażółć"_s, u"gęślą"_s, u"jaźń"_s}));
        QCOMPARE(layer.first().words.at(2).area, QRectF(0.1, 0.13, 0.1, 0.02));
        QVERIFY(pdfview::textLayerOf({}).isEmpty());
    }
};

QTEST_GUILESS_MAIN(TestPdfTextLayer)
#include "tst_pdftextlayer.moc"
