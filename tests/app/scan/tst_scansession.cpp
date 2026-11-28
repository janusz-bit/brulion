// The photo and scan area (library brulion_scan, src/app/scan): a photo read upright by its EXIF
// orientation and shrunk, QImage to the core's pixels and back, a page as JPEG (gray when it is
// gray); a scan (ScanSession) on the sample photo — its corners found where the sheet lies, moved
// and kept inside the photo, whole photo and found again, pages straightened in each look, removed,
// the PDF of as many pages in their proportions (read back by this build's PDF renderer where there
// is one, by its page tree otherwise) named after the scan's time; a scan resumed in a new session
// with its pages and its waiting photo, the scans waiting for a note; what fails: a file that is no
// picture, Done without a photo or with crossed corners, Save without pages, ids that are no folder.
#include "scanimage.h"
#include "scansession.h"

#include "docscan/scanpdf.h"
#include "pdfpages.h"

#include <QDir>
#include <QFile>
#include <QImageReader>
#include <QImageWriter>
#include <QRegularExpression>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <cmath>

using namespace Qt::StringLiterals;
using brulion::scan::ScanSession;
namespace scan = brulion::scan;
namespace docscan = brulion::docscan;

namespace {

double distance(QPointF a, QPointF b)
{
    return std::hypot(a.x() - b.x(), a.y() - b.y());
}

QByteArray readAll(const QString &file)
{
    QFile f(file);
    return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
}

} // namespace

class TestScanSession : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    QString m_root;
    QString m_sample;

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_tmp.isValid());
        m_sample = m_tmp.filePath(u"zdjęcie kartki.jpg"_s);
        ScanSession s;
        QVERIFY(s.writeSample(m_sample));
    }
    void init()
    {
        m_root = m_tmp.filePath(u"skany-%1"_s.arg(QTest::currentTestFunction()));
        ScanSession::setFolderRoot(m_root);
        ScanSession::setClock([] { return QDateTime(QDate(2026, 11, 28), QTime(10, 15)); });
    }
    void cleanup()
    {
        ScanSession::setFolderRoot({});
        ScanSession::setClock({});
    }

    // ---- pictures --------------------------------------------------------------------------

    void photosReadUpright()
    {
        // The sample is stored sideways with an EXIF orientation (where the JPEG handler writes
        // one): read upright, 1200 × 900, as it was drawn.
        const QImage upright = scan::readPhoto(m_sample);
        QCOMPARE(upright.size(), QSize(1200, 900));
        QImageReader raw(m_sample);
        raw.setAutoTransform(false);
        if (raw.transformation() != QImageIOHandler::TransformationNone)
            QCOMPARE(raw.read().size(), QSize(900, 1200));
        // The sheet's mark at its top left corner is dark, the desk beside it is not.
        ScanSession s;
        const QPointF tl = s.sampleCorner(0);
        const QColor mark = upright.pixelColor(int(tl.x() * 1200) + 25, int(tl.y() * 900) + 25);
        QVERIFY2(mark.lightness() < 60, qPrintable(QString::number(mark.lightness())));
        // Shrunk to the side asked for.
        QCOMPARE(scan::readPhoto(m_sample, 600).size(), QSize(600, 450));
        // No picture: null, and why.
        const QString text = m_tmp.filePath(u"nie obraz.jpg"_s);
        QFile f(text);
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("tekst, nie zdjęcie");
        f.close();
        QString why;
        QVERIFY(scan::readPhoto(text, 100, &why).isNull());
        QVERIFY(!why.isEmpty());
        QVERIFY(scan::readPhoto(m_tmp.filePath(u"brak.jpg"_s)).isNull());
    }

    void imagesAndRasters()
    {
        QImage image(3, 2, QImage::Format_ARGB32);
        image.fill(Qt::transparent);
        image.setPixelColor(0, 0, QColor(10, 20, 30));
        image.setPixelColor(2, 1, QColor(200, 100, 50));
        const docscan::Rgb raster = scan::rasterOf(image);
        QCOMPARE(raster.width, 3);
        QCOMPARE(raster.height, 2);
        QCOMPARE(raster.at(0, 0), docscan::rgb(10, 20, 30));
        QCOMPARE(raster.at(2, 1), docscan::rgb(200, 100, 50));
        QCOMPARE(raster.at(1, 0), docscan::rgb(255, 255, 255)); // (transparent: on white)
        const QImage back = scan::imageOf(raster);
        QCOMPARE(back.size(), QSize(3, 2));
        QCOMPARE(back.pixelColor(2, 1), QColor(200, 100, 50));
        QVERIFY(scan::rasterOf(QImage()).isNull());
        QVERIFY(scan::imageOf(docscan::Rgb()).isNull());
    }

    void pagesAsJpeg()
    {
        QImage colour(40, 30, QImage::Format_RGB32);
        colour.fill(QColor(200, 50, 50));
        const QByteArray c = scan::jpegOf(colour);
        QCOMPARE(docscan::jpegInfo(c)->components, 3);
        QCOMPARE(docscan::jpegInfo(c)->width, 40);
        QImage gray(40, 30, QImage::Format_RGB32);
        gray.fill(QColor(120, 120, 120));
        QCOMPARE(docscan::jpegInfo(scan::jpegOf(gray))->components, 1);
        QVERIFY(scan::jpegOf(QImage()).isEmpty());
        // A lower quality is smaller.
        QImage noisy(200, 200, QImage::Format_RGB32);
        for (int y = 0; y < 200; ++y) {
            for (int x = 0; x < 200; ++x)
                noisy.setPixelColor(x, y, QColor((x * 37 + y * 11) % 256, (x * 5) % 256, (y * 13) % 256));
        }
        QVERIFY(scan::jpegOf(noisy, 30).size() < scan::jpegOf(noisy, 95).size());
    }

    // ---- a scan ----------------------------------------------------------------------------

    void scanOfTwoPages()
    {
        ScanSession s;
        QSignalSpy pages(&s, &ScanSession::pagesChanged);
        QSignalSpy corners(&s, &ScanSession::cornersChanged);
        QVERIFY(!s.openPhoto(m_sample)); // (not started)
        QVERIFY(s.start(u"Notatki/Zakupy ąę.md"_s));
        QCOMPARE(s.page(), u"Notatki/Zakupy ąę.md"_s);
        QVERIFY(!s.id().isEmpty());
        QCOMPARE(ScanSession::pageOf(s.id()), u"Notatki/Zakupy ąę.md"_s);
        QVERIFY(s.photo().isEmpty());
        QVERIFY(!s.cornersValid());
        QCOMPARE(s.look(), u"document"_s);
        QVERIFY(!s.cornerNear(0, 0, 0, 1)); // (no photo)

        // The photo: copied into the scan's folder, the sheet's corners found on it.
        QVERIFY(s.openPhoto(QUrl::fromLocalFile(m_sample).toString()));
        QVERIFY(QFileInfo::exists(m_sample)); // (the picked file stays)
        QCOMPARE(QFileInfo(s.photo().toLocalFile()).absolutePath(),
                 QFileInfo(ScanSession::folderOf(s.id())).absoluteFilePath());
        QCOMPARE(s.photoSize(), QSize(1200, 900));
        QVERIFY(s.found());
        QVERIFY(s.cornersValid());
        for (int i = 0; i < 4; ++i)
            QVERIFY2(distance(s.corner(i), s.sampleCorner(i)) < 0.015, qPrintable(QString::number(i)));
        QCOMPARE(s.corner(4), QPointF());
        QCOMPARE(s.corner(-1), QPointF());
        // (The self-tests' checks of the same.)
        QVERIFY(s.cornersNearSample(0.015));
        QVERIFY(!s.cornersNearSample(0.0001));
        QVERIFY(s.cornerNear(1, s.corner(1).x(), s.corner(1).y(), 0));
        QVERIFY(s.cornerNear(1, s.corner(1).x() + 0.009, s.corner(1).y() - 0.009, 0.01));
        QVERIFY(!s.cornerNear(1, s.corner(1).x() + 0.02, s.corner(1).y(), 0.01));
        QVERIFY(!s.cornerNear(1, s.corner(1).x(), s.corner(1).y() - 0.02, 0.01));
        QVERIFY(!s.cornerNear(4, 0, 0, 1));
        QVERIFY(!s.cornerNear(-1, 0, 0, 1));

        // A corner moved, kept inside the photo; crossed corners make no page.
        const int before = s.cornersRevision();
        s.setCorner(2, 0.9, 0.95);
        QCOMPARE(s.corner(2), QPointF(0.9, 0.95));
        QVERIFY(s.cornersRevision() > before);
        s.setCorner(1, 1.7, -0.4);
        QCOMPARE(s.corner(1), QPointF(1, 0));
        s.setCorner(7, 0.5, 0.5); // (no such corner: nothing)
        const QPointF bottomRight = s.corner(2);
        s.setCorner(0, bottomRight.x() + 0.05, bottomRight.y());
        QVERIFY(!s.cornersValid());
        QVERIFY(!s.acceptPage());
        QVERIFY(!s.error().isEmpty());
        // Whole photo; found again.
        s.wholePhoto();
        QCOMPARE(s.corner(0), QPointF(0, 0));
        QCOMPARE(s.corner(2), QPointF(1, 1));
        s.resetCorners();
        QVERIFY(distance(s.corner(3), s.sampleCorner(3)) < 0.015);
        QVERIFY(corners.size() >= 6);

        // Done: the first page, the sheet's proportions; the photo gone.
        QVERIFY(s.acceptPage());
        QVERIFY(s.error().isEmpty());
        QVERIFY(s.photo().isEmpty());
        QCOMPARE(s.pageCount(), 1);
        QVERIFY(!s.acceptPage()); // (no photo now)
        const QString first = s.pageUrl(0).toLocalFile();
        QVERIFY(first.endsWith(u"/page-001.jpg"_s));
        const std::optional<docscan::JpegInfo> one = docscan::jpegInfo(readAll(first));
        QVERIFY(one);
        // (As high as the sheet's longer side on the photo, as wide as its longer top or bottom.)
        QVERIFY2(std::abs(double(one->height) / one->width - 662.0 / 531.0) < 0.03,
                 qPrintable(u"%1 × %2"_s.arg(one->width).arg(one->height)));
        QCOMPARE(one->components, 1); // (the document look is gray)
        QCOMPARE(QDir(ScanSession::folderOf(s.id())).entryList({u"photo.*"_s}, QDir::Files).size(), 0);

        // A second page in colour, the whole photo.
        s.setLook(u"original"_s);
        s.setLook(u"sepia"_s); // (no such look: kept)
        QCOMPARE(s.look(), u"original"_s);
        QVERIFY(s.openPhoto(m_sample));
        s.wholePhoto();
        QVERIFY(s.acceptPage());
        QCOMPARE(s.pageCount(), 2);
        const std::optional<docscan::JpegInfo> two = docscan::jpegInfo(readAll(s.pageUrl(1).toLocalFile()));
        QCOMPARE(two->components, 3);
        QCOMPARE(QSize(two->width, two->height), QSize(1200, 900));
        QVERIFY(s.pageUrl(2).isEmpty());

        // Save: one PDF of two pages, named after the scan's time.
        const QString pdf = s.writePdf(u"Skan"_s);
        QCOMPARE(QFileInfo(pdf).fileName(), u"Skan 2026-11-28 10.15.pdf"_s);
        const QByteArray bytes = readAll(pdf);
        QVERIFY(bytes.contains("/Count 2"));
        if (brulion::platform::pdfAvailable()) {
            const brulion::platform::PdfInfo info = brulion::platform::pdfInfo(pdf, true);
            QCOMPARE(info.pages, 2);
            QCOMPARE(info.pagePoints.size(), 2);
            QVERIFY(std::abs(info.pagePoints.at(0).height() / info.pagePoints.at(0).width()
                             - double(one->height) / one->width)
                    < 0.01);
            QVERIFY(std::abs(info.pagePoints.at(1).width() / info.pagePoints.at(1).height() - 1200.0 / 900.0) < 0.01);
        }
        QVERIFY(pages.size() >= 3);

        // A page removed; the next one numbered after the last.
        s.removePage(0);
        s.removePage(5);
        QCOMPARE(s.pageCount(), 1);
        QVERIFY(s.pageUrl(0).toLocalFile().endsWith(u"/page-002.jpg"_s));
        QVERIFY(s.openPhoto(m_sample));
        QVERIFY(s.acceptPage());
        QVERIFY(s.pageUrl(1).toLocalFile().endsWith(u"/page-003.jpg"_s));

        // Thrown away: the folder goes.
        const QString folder = ScanSession::folderOf(s.id());
        s.discard();
        QVERIFY(!QFileInfo::exists(folder));
        QVERIFY(s.id().isEmpty());
        QCOMPARE(s.pageCount(), 0);
    }

    void aScanOutlivesItsSession()
    {
        QString id;
        {
            ScanSession s;
            QVERIFY(s.start(u"Dom.md"_s));
            id = s.id();
            QVERIFY(s.openPhoto(m_sample));
            QVERIFY(s.acceptPage());
            QVERIFY(ScanSession::waitingFor(u"Dom.md"_s).isEmpty()); // (no photo waits)
            // The camera's next photo, moved into the folder while the app's process was gone.
            QVERIFY(QFile::copy(m_sample, ScanSession::folderOf(id) + u"/photo.jpg"_s));
        }
        QCOMPARE(ScanSession::waitingFor(u"Dom.md"_s), QStringList{id});
        QVERIFY(ScanSession::waitingFor(u"Inna.md"_s).isEmpty());
        ScanSession again;
        QVERIFY(!again.resume(u"nie ma takiego"_s));
        QVERIFY(!again.resume(u"../x"_s));
        QVERIFY(again.resume(id));
        QCOMPARE(again.page(), u"Dom.md"_s);
        QCOMPARE(again.pageCount(), 1);
        QVERIFY(!again.photo().isEmpty());
        QVERIFY(again.found());
        QVERIFY(again.acceptPage());
        QCOMPARE(again.pageCount(), 2);
        QVERIFY(ScanSession::waitingFor(u"Dom.md"_s).isEmpty());
        // Retake: the photo thrown away, no page.
        QVERIFY(again.openPhoto(m_sample));
        again.dropPhoto();
        QVERIFY(again.photo().isEmpty());
        QCOMPARE(again.pageCount(), 2);
        // A second scan of the same note: two waiting, the newest first.
        ScanSession other;
        ScanSession::setClock([] { return QDateTime(QDate(2026, 11, 28), QTime(11, 0)); });
        QVERIFY(other.start(u"Dom.md"_s));
        QVERIFY(other.openPhoto(m_sample));
        QVERIFY(QFile::copy(m_sample, ScanSession::folderOf(id) + u"/photo.jpg"_s));
        QCOMPARE(ScanSession::waitingFor(u"Dom.md"_s), (QStringList{other.id(), id}));
        // start() again: a new scan, the one before left where it is.
        const QString otherId = other.id();
        QVERIFY(other.start(u"Dom.md"_s));
        QVERIFY(other.id() != otherId);
        QVERIFY(QFileInfo::exists(ScanSession::folderOf(otherId)));
    }

    void whatFails()
    {
        ScanSession s;
        QVERIFY(s.start(u"A.md"_s));
        QSignalSpy errors(&s, &ScanSession::errorChanged);
        const QString text = m_tmp.filePath(u"lista.jpg"_s);
        QFile f(text);
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("nie zdjęcie");
        f.close();
        QVERIFY(!s.openPhoto(text));
        QVERIFY(!s.error().isEmpty());
        QCOMPARE(QDir(ScanSession::folderOf(s.id())).entryList({u"photo.*"_s}, QDir::Files).size(), 0);
        QVERIFY(!s.openPhoto(m_tmp.filePath(u"brak.jpg"_s)));
        QVERIFY(!s.openPhoto(QString()));
        QVERIFY(!s.acceptPage());
        QVERIFY(s.writePdf(u"Skan"_s).isEmpty());
        QVERIFY(!s.error().isEmpty());
        QVERIFY(errors.size() >= 1);
        // A photo that works clears the error.
        QVERIFY(s.openPhoto(m_sample));
        QVERIFY(s.error().isEmpty());
        // No page on a plain picture: the corners at its edges.
        QImage plain(300, 200, QImage::Format_RGB32);
        plain.fill(QColor(128, 128, 128));
        const QString flat = m_tmp.filePath(u"szare.png"_s);
        QVERIFY(plain.save(flat));
        QVERIFY(s.openPhoto(flat));
        QVERIFY(!s.found());
        QCOMPARE(s.corner(0), QPointF(0, 0));
        QCOMPARE(s.corner(2), QPointF(1, 1));
        QVERIFY(s.photo().toLocalFile().endsWith(u"/photo.png"_s));
        // Ids that are no folder of a scan.
        QVERIFY(ScanSession::folderOf(QString()).isEmpty());
        QVERIFY(ScanSession::folderOf(u"a/b"_s).isEmpty());
        QVERIFY(ScanSession::folderOf(u"a\\b"_s).isEmpty());
        QVERIFY(ScanSession::folderOf(u".."_s).isEmpty());
        QVERIFY(ScanSession::pageOf(u"brak"_s).isEmpty());
        QCOMPARE(s.sampleCorner(4), QPointF());
        // The cache's folder by default.
        ScanSession::setFolderRoot({});
        QVERIFY(ScanSession::folderRoot().endsWith(u"/scan"_s));
    }
};

QTEST_MAIN(TestScanSession)
#include "tst_scansession.moc"
