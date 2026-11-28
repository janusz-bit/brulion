#include "scansession.h"

#include "scanimage.h"

#include "docscan/detect.h"
#include "docscan/scanpdf.h"
#include "docscan/straighten.h"

#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSaveFile>
#include <QStandardPaths>

#include <algorithm>
#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::scan {

namespace {

QString &rootOverride()
{
    static QString root;
    return root;
}

/// The clock setClock() set; empty: the system's.
std::function<QDateTime()> &clockSet()
{
    static std::function<QDateTime()> c;
    return c;
}

QDateTime scanNow()
{
    return clockSet() ? clockSet()() : QDateTime::currentDateTime();
}

/// Corner `c` of a photo of `size` pixels as fractions of it (nothing for no photo).
QPointF fractionOf(QPointF c, QSize size)
{
    return size.isEmpty() ? QPointF() : QPointF(c.x() / size.width(), c.y() / size.height());
}

/// What QFile opens for `file`: a file:// URL's path; a path or an Android content:// URL as it is.
QString localPath(const QString &file)
{
    return file.startsWith(u"file:") ? QUrl(file).toLocalFile() : file;
}

/// The photo waiting in `folder` ("photo.<suffix>"), "" when there is none.
QString photoIn(const QString &folder)
{
    const QStringList photos = QDir(folder).entryList({u"photo.*"_s}, QDir::Files, QDir::Name);
    return photos.isEmpty() ? QString() : folder + u'/' + photos.first();
}

/// The sheet's corners on the self-tests' sample photo (SampleSize, upright).
constexpr QSize SampleSize(1200, 900);
const docscan::Quad SampleCorners{QPointF(380, 110), QPointF(820, 140), QPointF(860, 800), QPointF(330, 770)};

bool writeFile(const QString &path, const QByteArray &data)
{
    QSaveFile file(path);
    return file.open(QIODevice::WriteOnly) && file.write(data) == data.size() && file.commit();
}

} // namespace

ScanSession::ScanSession(QObject *parent) : QObject(parent) { }

ScanSession::~ScanSession() = default;

QString ScanSession::folderRoot()
{
    if (!rootOverride().isEmpty())
        return rootOverride();
    return QStandardPaths::writableLocation(QStandardPaths::CacheLocation) + u"/scan"_s;
}

void ScanSession::setFolderRoot(const QString &folder)
{
    rootOverride() = folder;
}

void ScanSession::setClock(std::function<QDateTime()> c)
{
    clockSet() = std::move(c);
}

QString ScanSession::folderOf(const QString &id)
{
    if (id.isEmpty() || id.contains(u'/') || id.contains(u'\\') || id.startsWith(u'.'))
        return {};
    return folderRoot() + u'/' + id;
}

QString ScanSession::pageOf(const QString &id)
{
    const QString folder = folderOf(id);
    QFile file(folder + u"/page.txt"_s);
    if (folder.isEmpty() || !file.open(QIODevice::ReadOnly))
        return {};
    return QString::fromUtf8(file.readAll());
}

QStringList ScanSession::waitingFor(const QString &page)
{
    QStringList ids;
    const QStringList folders = QDir(folderRoot()).entryList(QDir::Dirs | QDir::NoDotAndDotDot, QDir::Name);
    for (const QString &id : folders) {
        if (pageOf(id) == page && !photoIn(folderOf(id)).isEmpty())
            ids.prepend(id); // (newest first: the ids are times)
    }
    return ids;
}

QUrl ScanSession::photo() const
{
    return m_photoFile.isEmpty() ? QUrl() : QUrl::fromLocalFile(m_photoFile);
}

bool ScanSession::cornersValid() const
{
    if (m_photo.isNull() || !docscan::isConvex(m_corners))
        return false;
    // At least a hundredth of the photo: a page, not a speck.
    return docscan::area(m_corners) >= 0.01 * m_photo.width() * m_photo.height();
}

void ScanSession::setLook(const QString &look)
{
    if (look == m_look || !docscan::lookNamed(look))
        return;
    m_look = look;
    Q_EMIT lookChanged();
}

QString ScanSession::folder() const
{
    return folderOf(m_id);
}

bool ScanSession::start(const QString &page)
{
    // (The scan before, if any, stays in its folder: discard() removes one.)
    clearPhoto();
    m_id.clear();
    readPages();
    QString id = QString::number(scanNow().toMSecsSinceEpoch());
    while (QFileInfo::exists(folderOf(id)))
        id = QString::number(id.toLongLong() + 1);
    if (!QDir().mkpath(folderOf(id)) || !writeFile(folderOf(id) + u"/page.txt"_s, page.toUtf8())) {
        setError(tr("The scan could not be started: the app's cache cannot be written."));
        return false;
    }
    m_id = id;
    m_page = page;
    setError({});
    Q_EMIT idChanged();
    return true;
}

bool ScanSession::resume(const QString &id)
{
    const QString folder = folderOf(id);
    if (folder.isEmpty() || !QFileInfo(folder + u"/page.txt"_s).isFile())
        return false;
    clearPhoto();
    m_id = id;
    m_page = pageOf(id);
    readPages();
    Q_EMIT idChanged();
    const QString waiting = photoIn(folder);
    return waiting.isEmpty() || openPhoto(waiting);
}

bool ScanSession::openPhoto(const QString &file)
{
    const QString source = localPath(file);
    if (m_id.isEmpty() || source.isEmpty())
        return false;
    QString kept = source;
    if (QFileInfo(source).absolutePath() != QFileInfo(folder()).absoluteFilePath()) {
        // A copy of its own: the picked file stays as it is, the scan outlives the process.
        const QString old = photoIn(folder());
        if (!old.isEmpty())
            QFile::remove(old);
        const QString suffix = QFileInfo(source).suffix().toLower();
        kept = folder() + u"/photo."_s + (suffix.isEmpty() ? u"jpg"_s : suffix);
        if (!QFile::copy(source, kept)) {
            setError(tr("The picture could not be read."));
            return false;
        }
    }
    QString why;
    const QImage image = readPhoto(kept, MaxPhotoSide, &why);
    if (image.isNull()) {
        QFile::remove(kept);
        setError(tr("The picture could not be read: %1").arg(why));
        return false;
    }
    m_photoFile = kept;
    m_photo = image;
    const std::optional<docscan::Quad> found = docscan::detectDocument(docscan::toGray(rasterOf(image)));
    m_found = found.has_value();
    m_foundCorners = found ? *found : docscan::fullQuad(QSizeF(image.size()));
    setError({});
    Q_EMIT photoChanged();
    setCorners(m_foundCorners);
    return true;
}

QPointF ScanSession::corner(int i) const
{
    return i < 0 || i > 3 ? QPointF() : fractionOf(m_corners[i], m_photo.size());
}

void ScanSession::setCorner(int i, qreal x, qreal y)
{
    if (i < 0 || i > 3 || m_photo.isNull())
        return;
    docscan::Quad corners = m_corners;
    corners[i] = QPointF(std::clamp(x, 0.0, 1.0) * m_photo.width(), std::clamp(y, 0.0, 1.0) * m_photo.height());
    setCorners(corners);
}

void ScanSession::resetCorners()
{
    if (!m_photo.isNull())
        setCorners(m_foundCorners);
}

void ScanSession::wholePhoto()
{
    if (!m_photo.isNull())
        setCorners(docscan::fullQuad(QSizeF(m_photo.size())));
}

void ScanSession::setCorners(const docscan::Quad &corners)
{
    m_corners = corners;
    ++m_cornersRevision;
    Q_EMIT cornersChanged();
}

bool ScanSession::acceptPage()
{
    if (!cornersValid()) {
        setError(m_photo.isNull() ? tr("There is no photo to scan.") : tr("The corners do not make a page."));
        return false;
    }
    const docscan::Rgb page =
            docscan::straighten(rasterOf(m_photo), m_corners, std::max(m_photo.width(), m_photo.height()));
    const QByteArray jpeg =
            jpegOf(imageOf(docscan::applyLook(page, docscan::lookNamed(m_look).value_or(docscan::Look::Document))));
    int next = 1;
    for (const QString &file : std::as_const(m_pages))
        next = std::max(next, QFileInfo(file).baseName().mid(5).toInt() + 1);
    const QString file = folder() + u"/page-%1.jpg"_s.arg(next, 3, 10, u'0');
    if (jpeg.isEmpty() || !writeFile(file, jpeg)) {
        setError(tr("The page could not be saved: the app's cache cannot be written."));
        return false;
    }
    QFile::remove(m_photoFile);
    clearPhoto();
    readPages();
    setError({});
    return true;
}

void ScanSession::dropPhoto()
{
    if (!m_photoFile.isEmpty())
        QFile::remove(m_photoFile);
    clearPhoto();
}

void ScanSession::clearPhoto()
{
    const bool had = !m_photoFile.isEmpty();
    m_photoFile.clear();
    m_photo = QImage();
    m_found = false;
    m_corners = {};
    m_foundCorners = {};
    if (had) {
        Q_EMIT photoChanged();
        ++m_cornersRevision;
        Q_EMIT cornersChanged();
    }
}

QUrl ScanSession::pageUrl(int i) const
{
    const QString file = m_pages.value(i);
    return file.isEmpty() ? QUrl() : QUrl::fromLocalFile(file);
}

void ScanSession::removePage(int i)
{
    if (i < 0 || i >= m_pages.size())
        return;
    QFile::remove(m_pages.at(i));
    readPages();
}

void ScanSession::readPages()
{
    m_pages.clear();
    if (!m_id.isEmpty()) {
        const QStringList names = QDir(folder()).entryList({u"page-*.jpg"_s}, QDir::Files, QDir::Name);
        for (const QString &name : names)
            m_pages.append(folder() + u'/' + name);
    }
    ++m_pagesRevision;
    Q_EMIT pagesChanged();
}

QString ScanSession::writePdf(const QString &namePrefix)
{
    QList<QByteArray> pages;
    for (const QString &file : std::as_const(m_pages)) {
        QFile f(file);
        if (f.open(QIODevice::ReadOnly))
            pages.append(f.readAll());
    }
    const QByteArray pdf = docscan::scanPdf(pages);
    if (pdf.isEmpty()) {
        setError(m_pages.isEmpty() ? tr("There are no pages to save.") : tr("The pages could not be read."));
        return {};
    }
    const QString name = namePrefix + u' ' + scanNow().toString(u"yyyy-MM-dd HH.mm"_s) + u".pdf"_s;
    const QString path = folder() + u'/' + name;
    if (!writeFile(path, pdf)) {
        setError(tr("The PDF could not be written: the app's cache cannot be written."));
        return {};
    }
    setError({});
    return path;
}

void ScanSession::discard()
{
    if (!m_id.isEmpty())
        QDir(folder()).removeRecursively();
    clearPhoto();
    const bool had = !m_id.isEmpty() || !m_pages.isEmpty();
    m_id.clear();
    m_page.clear();
    if (had) {
        m_pages.clear();
        ++m_pagesRevision;
        Q_EMIT pagesChanged();
        Q_EMIT idChanged();
    }
}

bool ScanSession::writeSample(const QString &file) const
{
    return writeSamplePhoto(localPath(file), SampleSize, SampleCorners, true);
}

QPointF ScanSession::sampleCorner(int i) const
{
    return i < 0 || i > 3 ? QPointF() : fractionOf(SampleCorners[i], SampleSize);
}

bool ScanSession::cornerNear(int i, qreal x, qreal y, qreal tolerance) const
{
    const QPointF c = corner(i);
    return !m_photo.isNull() && i >= 0 && i < 4 && std::abs(c.x() - x) <= tolerance && std::abs(c.y() - y) <= tolerance;
}

bool ScanSession::cornersNearSample(qreal tolerance) const
{
    for (int i = 0; i < 4; ++i) {
        const QPointF s = sampleCorner(i);
        if (!cornerNear(i, s.x(), s.y(), tolerance))
            return false;
    }
    return true;
}

void ScanSession::setError(const QString &error)
{
    if (error == m_error)
        return;
    m_error = error;
    Q_EMIT errorChanged();
}

} // namespace brulion::scan
