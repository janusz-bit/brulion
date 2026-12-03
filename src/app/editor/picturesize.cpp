#include "picturesize.h"

#include "drawing/drawingfile.h"
#include "drawing/excalidraw.h"
#include "drawing/svgwrite.h"
#include "picturecodec.h"
#include "util/pictureheader.h"

#include <QByteArray>
#include <QDateTime>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QMutex>
#include <QMutexLocker>
#include <QSet>

#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

bool hasSuffix(const QString &name, QLatin1StringView suffix)
{
    return name.endsWith(suffix, Qt::CaseInsensitive);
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
    // SVG by the app's codec (Qt's SVG reader in the Qt app, Atrament's in the entry).
    const QByteArray format = pictureFormatName(fileName).toLower().toLatin1();
    if (format != "svg" && format != "svgz") {
        // The formats whose headers Brulion reads itself (util/pictureheader.h: PNG, JPEG, GIF,
        // BMP, WebP), by their content — no image plugin asked.
        if (const util::PictureHeader header = util::readPictureHeader(device); header.isValid())
            return QSize(header.shownWidth(), header.shownHeight());
    }
    // Any other by the app's codec (platform/picturecodec.h: QImageReader's plugins in the Qt app).
    const std::shared_ptr<platform::PictureCodec> codec = platform::pictureCodec();
    return codec ? codec->size(device, format) : QSize();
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
    if (const std::shared_ptr<platform::PictureCodec> codec = platform::pictureCodec())
        return codec->canDecode(format);
    // No codec (a test, a tool): the formats Brulion reads the headers of.
    static const QSet<QByteArray> known{"png", "jpeg", "jpg", "gif", "bmp", "webp"};
    return known.contains(format.toLower());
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
