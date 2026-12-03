#pragma once

#include "util/pixels.h"

#include <QByteArray>
#include <QByteArrayView>
#include <QSize>

#include <memory>

class QIODevice;

namespace brulion::platform {

/// The largest SVG / SVGZ file a codec parses whole for its size (a root that leaves the size to
/// the drawing; SVGZ always): beyond it, unknown.
inline constexpr qint64 MaxFullSvgBytes = 64 * 1024;

/// Pictures decoded and encoded for the C++ that has no QImage (docs/ATRAMENT.md, E5's cut 3, step
/// 3): the Qt app's codec reads and writes with QImageReader and QImageWriter (every format a Qt
/// plugin has: platform/qtpicturecodec.h, installed by main.cpp), the app's entry without Qt Quick
/// decodes with Atrament's platform (appentry.cpp). Any thread. None installed: nothing decodes —
/// a test that needs pictures installs the Qt app's.
class PictureCodec {
public:
    virtual ~PictureCodec() = default;

    /// `bytes` decoded (`format`: the file's by its name — "png", "jpg", "heic"…; empty or wrong: by
    /// their content), turned upright by an EXIF orientation, the longer side at most `maxSide`
    /// (0: as it is; never enlarged). Null when not decoded.
    virtual util::Pixels decode(QByteArrayView bytes, const QByteArray &format, int maxSide) = 0;
    /// The size it shows at (upright) of the picture `device` holds from its position, for what
    /// util::readPictureHeader does not read (SVG — `format` "svg" or "svgz" —, TIFF, HEIF…);
    /// invalid when not known. Cheap for any file (the editor asks while it scrolls): an SVG read
    /// whole only up to MaxFullSvgBytes. The position is put back where the device allows.
    virtual QSize size(QIODevice *device, const QByteArray &format) = 0;
    /// Whether pictures of `format` (a file's suffix, lower case) decode here.
    virtual bool canDecode(const QByteArray &format) = 0;
    /// `pixels` as "png" or "jpeg" (`quality` 0–100; -1: the encoder's own); empty when that cannot
    /// be written here.
    virtual QByteArray encode(const util::Pixels &pixels, const QByteArray &format, int quality = -1) = 0;
};

/// The installed codec (shared: a worker using it keeps it), or null.
std::shared_ptr<PictureCodec> pictureCodec();
/// Installs `codec` (null uninstalls).
void setPictureCodec(std::shared_ptr<PictureCodec> codec);

} // namespace brulion::platform
