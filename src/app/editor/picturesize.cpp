#include "picturesize.h"

#include "drawing/drawingfile.h"
#include "drawing/excalidraw.h"
#include "drawing/svgwrite.h"
#include "util/pictureheader.h"

#include <QBuffer>
#include <QByteArray>
#include <QDateTime>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QImageReader>
#include <QMutex>
#include <QMutexLocker>
#include <QSet>
#include <QXmlStreamReader>

#include <cmath>
#include <optional>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

bool hasSuffix(const QString &name, QLatin1StringView suffix)
{
    return name.endsWith(suffix, Qt::CaseInsensitive);
}

/// A document of the root <svg> element's width, height and viewBox only (nullopt: the file does
/// not start with an <svg> element, or is not well-formed up to it).
std::optional<QByteArray> svgRootOnly(QIODevice *device)
{
    QXmlStreamReader xml(device);
    while (!xml.atEnd()) {
        switch (xml.readNext()) {
        case QXmlStreamReader::StartElement: {
            if (xml.name() != u"svg")
                return std::nullopt;
            const QXmlStreamAttributes attributes = xml.attributes();
            QString doc = u"<svg xmlns=\"http://www.w3.org/2000/svg\""_s;
            for (const QString &name : {u"width"_s, u"height"_s, u"viewBox"_s}) {
                if (attributes.hasAttribute(name))
                    doc += u' ' + name + u"=\""_s + attributes.value(name).toString().toHtmlEscaped() + u'"';
            }
            doc += u"/>"_s;
            return doc.toUtf8();
        }
        case QXmlStreamReader::Invalid: return std::nullopt;
        default: break;
        }
    }
    return std::nullopt;
}

QSize readerSize(QImageReader &reader)
{
    const QSize size = reader.size();
    return size.isValid() && !size.isEmpty() ? size : QSize();
}

/// readerSize() as the picture is shown: a photo stored sideways (its EXIF orientation a quarter
/// turn) upright, as the editor's and the picture view's `Image.autoTransform` draw it.
QSize shownSize(QImageReader &reader)
{
    const QSize size = readerSize(reader);
    return reader.transformation().testFlag(QImageIOHandler::TransformationRotate90) ? size.transposed() : size;
}

QSize svgSize(QIODevice *device)
{
    const qint64 start = device->pos();
    if (std::optional<QByteArray> root = svgRootOnly(device)) {
        QBuffer buffer(&*root);
        if (buffer.open(QIODevice::ReadOnly)) {
            QImageReader reader(&buffer, "svg");
            // Empty: the size comes from the drawing's bounds (no viewBox, no absolute width and
            // height) — only the whole document has it.
            if (const QSize size = readerSize(reader); size.isValid())
                return size;
        }
    }
    if (device->size() - start > MaxFullSvgBytes || !device->seek(start))
        return {};
    QImageReader reader(device, "svg");
    return readerSize(reader);
}

/// What was read from local files, per file, while its modification time and size stay the same
/// (at most MaxEntries files, then it starts again). The editor's thread only in the app; guarded
/// anyway (tests, a future indexer thread).
template<typename Value>
class FileCache {
public:
    /// The cached value of `file` (`info`), else `read()` — cached.
    template<typename Read>
    Value get(const QFileInfo &info, const QString &file, Read read)
    {
        const QDateTime modified = info.lastModified();
        {
            const QMutexLocker lock(&m_mutex);
            const auto it = m_entries.constFind(file);
            if (it != m_entries.constEnd() && it->modified == modified && it->bytes == info.size())
                return it->value;
        }
        Value value = read();
        const QMutexLocker lock(&m_mutex);
        if (m_entries.size() > MaxEntries)
            m_entries.clear();
        m_entries.insert(file, Entry{modified, info.size(), value});
        return value;
    }

private:
    static constexpr qsizetype MaxEntries = 2000;
    struct Entry {
        QDateTime modified;
        qint64 bytes = -1;
        Value value = {};
    };
    QMutex m_mutex;
    QHash<QString, Entry> m_entries;
};

} // namespace

QSize pictureSize(QIODevice *device, const QString &fileName)
{
    if (!device || !device->isReadable())
        return {};
    if (hasSuffix(fileName, ".svg"_L1))
        return svgSize(device);
    if (hasSuffix(fileName, ".svgz"_L1)) {
        if (device->size() - device->pos() > MaxFullSvgBytes)
            return {};
        QImageReader reader(device, "svgz");
        return readerSize(reader);
    }
    // The formats whose headers Brulion reads itself (util/pictureheader.h: PNG, JPEG, GIF, BMP,
    // WebP), by their content — no image plugin asked.
    if (const util::PictureHeader header = util::readPictureHeader(device); header.isValid())
        return QSize(header.shownWidth(), header.shownHeight());
    // The name's format first, without guessing (guessing asks every image plugin Qt has, loading
    // them all); a picture whose content is of another format, by its content.
    if (const QByteArray format = pictureFormatName(fileName).toLower().toLatin1();
        !format.isEmpty() && canReadImageFormat(format)) {
        const qint64 start = device->pos();
        QImageReader named(device, format);
        named.setAutoDetectImageFormat(false);
        if (named.canRead())
            return shownSize(named);
        if (device->isSequential() || !device->seek(start))
            return {};
    }
    QImageReader reader(device);
    return shownSize(reader);
}

QSize localPictureSize(const QString &file)
{
    const QFileInfo info(file);
    if (!info.isFile())
        return {};
    static FileCache<QSize> cache;
    return cache.get(info, file, [&file] {
        QFile f(file);
        return f.open(QIODevice::ReadOnly) ? pictureSize(&f, file) : QSize();
    });
}

bool localFileIsDrawing(const QString &file)
{
    if (!hasSuffix(file, ".svg"_L1) && !hasSuffix(file, ".excalidraw"_L1) && !hasSuffix(file, ".md"_L1))
        return false;
    const QFileInfo info(file);
    if (!info.isFile())
        return false;
    static FileCache<bool> cache;
    return cache.get(info, file, [&file] {
        QFile f(file);
        return f.open(QIODevice::ReadOnly)
               && brulion::drawing::looksLikeDrawingFile(file, f.read(brulion::drawing::HeadBytes));
    });
}

QString drawingExportOf(const QString &file)
{
    if (!hasSuffix(file, ".md"_L1))
        return {};
    // "Szkic.excalidraw.md" → "Szkic.excalidraw.svg", "Szkic.svg" (the plugin's two naming
    // settings); "Plan.md" → "Plan.svg".
    constexpr QLatin1StringView Excalidraw = ".excalidraw"_L1;
    QStringList stems{file.chopped(3)};
    if (hasSuffix(stems.constFirst(), Excalidraw))
        stems.append(stems.constFirst().chopped(Excalidraw.size()));
    for (const QString &stem : std::as_const(stems)) {
        for (const QLatin1StringView ext : {".svg"_L1, ".png"_L1}) {
            const QString candidate = stem + ext;
            if (QFileInfo(candidate).isFile())
                return candidate;
        }
    }
    return {};
}

QSize localDrawingSize(const QString &file)
{
    const QFileInfo info(file);
    if (!info.isFile() || info.size() > brulion::drawing::MaxSceneBytes)
        return {};
    struct Preview {
        QSize size;
        bool foreign = false; ///< a drawing Brulion does not draw (its export may stand for it)
    };
    static FileCache<Preview> cache;
    const Preview preview = cache.get(info, file, [&file] {
        Preview out;
        QFile f(file);
        if (!f.open(QIODevice::ReadOnly))
            return out;
        const std::optional<brulion::drawing::DrawingFile> read =
                brulion::drawing::readDrawingFile(f.read(brulion::drawing::MaxSceneBytes));
        if (read && read->format != brulion::drawing::FileFormat::Svg) {
            out.foreign = !brulion::drawing::editable(read->drawing);
            const QRectF rect = brulion::drawing::pictureRect(brulion::drawing::previewDrawing(read->drawing));
            out.size = QSize(int(std::ceil(rect.width())), int(std::ceil(rect.height())));
        }
        return out;
    });
    if (preview.foreign) {
        // A drawing Brulion does not draw: the plugin's export beside it is its preview (looked up
        // every time: it may come or go without the drawing changing).
        const QString exportFile = drawingExportOf(file);
        if (!exportFile.isEmpty()) {
            if (const QSize own = localPictureSize(exportFile); own.isValid() && !own.isEmpty())
                return own;
        }
    }
    return preview.size;
}

bool canReadImageFormat(const QByteArray &format)
{
    // A reader of that format on an empty buffer, without guessing: it looks only at QtGui's own
    // decoders and the plugins that name the format (QImageReader::supportedImageFormats() loads
    // every plugin Qt has to ask each). A handler found but given no bytes is "cannot read", not
    // "unsupported format". Plugins never change while the process runs: asked once per format.
    static QMutex mutex;
    static QHash<QByteArray, bool> known;
    const QMutexLocker locker(&mutex);
    if (const auto it = known.constFind(format); it != known.cend())
        return *it;
    QBuffer empty;
    empty.open(QIODevice::ReadOnly);
    QImageReader reader(&empty, format);
    reader.setAutoDetectImageFormat(false);
    reader.canRead();
    const bool readable = reader.error() != QImageReader::UnsupportedFormatError;
    known.insert(format, readable);
    return readable;
}

bool canDecodePictureFormat(const QString &fileName)
{
    const QString format = pictureFormatName(fileName).toLower();
    return !format.isEmpty() && canReadImageFormat(format.toLatin1());
}

QString pictureFormatName(const QString &fileName)
{
    const qsizetype slash = fileName.lastIndexOf(u'/');
    const qsizetype dot = fileName.lastIndexOf(u'.');
    if (dot <= slash + 1 || dot == fileName.size() - 1)
        return {};
    return fileName.mid(dot + 1).toUpper();
}

} // namespace brulion::editor
