#pragma once

#include "util/pixels.h"

#include <QByteArray>
#include <QByteArrayView>
#include <QList>
#include <QSize>

#include <memory>

class QIODevice;

namespace brulion::platform {

/// The largest SVG / SVGZ file a codec parses whole for its size (a root that leaves the size to
/// the drawing; SVGZ always): beyond it, unknown.
inline constexpr qint64 MaxFullSvgBytes = 64 * 1024;

/// An animation's frame (upright, at the side asked) and how long it shows (ms).
struct PictureFrame {
    util::Pixels pixels;
    int delay = 0;
};

/// An animation's frames; `fitted`: made smaller than asked to stay within the bytes allowed.
struct PictureFrames {
    QList<PictureFrame> frames;
    bool fitted = false;
};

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
    /// decode() at exactly `shown` (upright): a raster picture scaled to it, a scalable one (SVG)
    /// drawn at it — larger than its own size too. Null when not decoded.
    virtual util::Pixels decodeAt(QByteArrayView bytes, const QByteArray &format, QSize shown) = 0;
    /// An animation's frames, each at `shown` (upright; the decoder composes them) — fitted smaller
    /// so all of them (at most `maxFrames`) stay within `maxBytes` —, with how long each shows (a
    /// delay below 20 ms shows for 100, as browsers do). None when it is not an animation (one
    /// frame) or this codec plays none.
    virtual PictureFrames frames(QByteArrayView bytes, const QByteArray &format, QSize shown, qint64 maxBytes,
                                 int maxFrames)
    {
        Q_UNUSED(bytes)
        Q_UNUSED(format)
        Q_UNUSED(shown)
        Q_UNUSED(maxBytes)
        Q_UNUSED(maxFrames)
        return {};
    }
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
