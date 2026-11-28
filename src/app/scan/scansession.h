// ScanSession — one scan of one or more pages into a PDF (docs/UI.md "Photo and scan"; QML
// `ScanSession`, qml/scan/ScanView.qml): a photo of a page comes in (the camera's, or a picked
// picture), its corners are found (docscan::detectDocument; the photo's edges when no page is found)
// and moved where the user drags them, Done straightens it (docscan::straighten, the look chosen:
// docscan::applyLook) into a page; more pages follow, and Save writes them as one PDF
// (docscan::scanPdf) for the owner to store in the notebook.
//
//   ScanSession { id: scan }
//   scan.start(controller.path)          // a new scan for that note
//   scan.openPhoto(file)                 // → corner(i), found, photo
//   scan.setCorner(2, 0.93, 0.88)        // a corner dragged (fractions of the photo)
//   scan.acceptPage()                    // → pageCount, pageUrl(i)
//   const pdf = scan.writePdf()          // → the PDF's file, the owner's to store; then discard()
//
// Everything lives in the scan's own folder of the cache (folderRoot()/<id>: the note it is for in
// `page.txt`, the photo being cropped, the finished pages as `page-001.jpg` …), so a scan outlives
// the app's process: Android may end it while the camera app is in front, and the camera's photo
// then comes to the next process (shell/workspacecamera.h), which resumes the scan (resume(id)) with
// its pages. Corners are fractions of the upright photo (0 … 1), so the view needs no pixel sizes.
// Straightening runs on the GUI thread: a page of 2600 px takes a fraction of a second.
#pragma once

#include "docscan/geometry.h"

#include <QDateTime>
#include <QImage>
#include <QObject>
#include <QPointF>
#include <QSize>
#include <QString>
#include <QStringList>
#include <QUrl>

#include <functional>

namespace brulion::scan {

class ScanSession : public QObject {
    Q_OBJECT
    /// The scan's id (its folder's name); "" before start() or resume().
    Q_PROPERTY(QString id READ id NOTIFY idChanged FINAL)
    /// The note the scan is for (start()'s `page`).
    Q_PROPERTY(QString page READ page NOTIFY idChanged FINAL)
    /// The photo being cropped (a file of the scan's folder); empty: none.
    Q_PROPERTY(QUrl photo READ photo NOTIFY photoChanged FINAL)
    /// The photo's size upright, as it is worked on (MaxPhotoSide at most).
    Q_PROPERTY(QSize photoSize READ photoSize NOTIFY photoChanged FINAL)
    /// The corners were found on the photo (false: they start at its edges).
    Q_PROPERTY(bool found READ found NOTIFY photoChanged FINAL)
    /// Changes with every move of a corner (bindings of corner() depend on it).
    Q_PROPERTY(int cornersRevision READ cornersRevision NOTIFY cornersChanged FINAL)
    /// The corners make a page (a convex quadrilateral): Done is possible.
    Q_PROPERTY(bool cornersValid READ cornersValid NOTIFY cornersChanged FINAL)
    /// How the pages look: "original", "document" (the default) or "blackwhite" (docscan::lookName).
    Q_PROPERTY(QString look READ look WRITE setLook NOTIFY lookChanged FINAL)
    Q_PROPERTY(int pageCount READ pageCount NOTIFY pagesChanged FINAL)
    /// Changes with every page added or removed (bindings of pageUrl() depend on it).
    Q_PROPERTY(int pagesRevision READ pagesRevision NOTIFY pagesChanged FINAL)
    /// Why the last step failed, for the user; "" after one that worked.
    Q_PROPERTY(QString error READ error NOTIFY errorChanged FINAL)

public:
    explicit ScanSession(QObject *parent = nullptr);
    ~ScanSession() override;

    /// Where scans keep their folders: the cache's `scan` folder (setFolderRoot() for tests).
    static QString folderRoot();
    static void setFolderRoot(const QString &folder);
    /// The clock names the PDF after (the app's: --now in screenshots).
    static void setClock(std::function<QDateTime()> clock);
    /// The scans for `page` whose folder has a photo waiting to be cropped (resume() them), newest
    /// first.
    static QStringList waitingFor(const QString &page);
    /// The folder of the scan `id` ("" for an id that is no folder's name).
    static QString folderOf(const QString &id);
    /// The note the scan `id` is for ("" when there is no such scan).
    static QString pageOf(const QString &id);

    QString id() const { return m_id; }
    QString page() const { return m_page; }
    QUrl photo() const;
    QSize photoSize() const { return m_photo.size(); }
    bool found() const { return m_found; }
    int cornersRevision() const { return m_cornersRevision; }
    bool cornersValid() const;
    QString look() const { return m_look; }
    void setLook(const QString &look);
    int pageCount() const { return int(m_pages.size()); }
    int pagesRevision() const { return m_pagesRevision; }
    QString error() const { return m_error; }

    /// A new scan for the note `page`: its folder made (the scan before it, if any, stays where it
    /// is: discard() removes one). False when the folder cannot be made.
    Q_INVOKABLE bool start(const QString &page);
    /// The scan `id` again, as it was left: its pages, and the photo waiting in its folder (its
    /// corners found again). False when there is no such scan.
    Q_INVOKABLE bool resume(const QString &id);
    /// The picture at `file` (a path, a file:// or — Android — content:// URL) as the photo to crop: copied into the
    /// scan's folder unless it is there already (the camera's, moved there), read upright and its page looked for.
    /// False (error) when it cannot be read.
    Q_INVOKABLE bool openPhoto(const QString &file);
    /// Corner `i` (0 top left, 1 top right, 2 bottom right, 3 bottom left) as fractions of the photo.
    Q_INVOKABLE QPointF corner(int i) const;
    /// Moves corner `i` to (x, y), fractions of the photo kept within it.
    Q_INVOKABLE void setCorner(int i, qreal x, qreal y);
    /// The corners as found again (the photo's edges when no page was found).
    Q_INVOKABLE void resetCorners();
    /// The corners at the photo's edges (the whole photo is the page).
    Q_INVOKABLE void wholePhoto();
    /// The photo straightened within its corners, in the look chosen, as the next page; the photo
    /// is gone then. False (error) without a photo or with corners that make no page.
    Q_INVOKABLE bool acceptPage();
    /// The photo thrown away without a page (a new one is taken instead).
    Q_INVOKABLE void dropPhoto();
    /// Page `i`'s picture (a file of the scan's folder), empty for no such page.
    Q_INVOKABLE QUrl pageUrl(int i) const;
    Q_INVOKABLE void removePage(int i);
    /// The pages as one PDF in the scan's folder, named after the scan's time ("`namePrefix`
    /// 2026-11-28 10.15.pdf"); its path, "" (error) without pages or when it cannot be written.
    Q_INVOKABLE QString writePdf(const QString &namePrefix);
    /// The scan's folder removed with everything in it; the session empty again.
    Q_INVOKABLE void discard();

    /// For the self-tests and screenshots (`--editor-script scantest`): writes a photo of a sheet
    /// (writeSamplePhoto(): 1200 × 900, the sheet at sampleCorner()s, stored sideways with its EXIF
    /// orientation) to `file`.
    Q_INVOKABLE bool writeSample(const QString &file) const;
    /// Corner `i` of the sample's sheet as fractions of the upright photo.
    Q_INVOKABLE QPointF sampleCorner(int i) const;
    /// Corner `i` is within `tolerance` (a fraction of the photo) of (x, y) — of the sample's own
    /// corners (every one of them) — for the self-tests' checks.
    Q_INVOKABLE bool cornerNear(int i, qreal x, qreal y, qreal tolerance) const;
    Q_INVOKABLE bool cornersNearSample(qreal tolerance) const;

Q_SIGNALS:
    void idChanged();
    void photoChanged();
    void cornersChanged();
    void lookChanged();
    void pagesChanged();
    void errorChanged();

private:
    void setError(const QString &error);
    void setCorners(const docscan::Quad &corners);
    void clearPhoto();
    QString folder() const;
    /// The pages' files in the scan's folder, in order.
    void readPages();

    QString m_id;
    QString m_page;
    QString m_photoFile;
    QImage m_photo;
    docscan::Quad m_corners{}; ///< in the photo's pixels
    docscan::Quad m_foundCorners{};
    bool m_found = false;
    int m_cornersRevision = 0;
    QString m_look = QStringLiteral("document");
    QStringList m_pages; ///< file paths
    int m_pagesRevision = 0;
    QString m_error;
};

} // namespace brulion::scan
