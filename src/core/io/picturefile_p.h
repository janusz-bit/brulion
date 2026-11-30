#pragma once
// What a PNG's or a JPEG's headers say, read without decoding it (QtCore): the paper documents'
// pictures when no preparer is set (io/paperpicture.h) are embedded as they are. Internal to the
// io module.
#include <QByteArrayView>
#include <QSize>
#include <QString>

#include <optional>

namespace brulion::io::detail {

struct PictureFileInfo {
    QString format;      ///< "png" | "jpeg"
    QSize pixels;        ///< as stored (before the orientation turns it)
    int orientation = 1; ///< EXIF's (1–8; a PNG's: 1)
};

/// A PNG (its IHDR) or a JPEG (its first frame header; an APP1 Exif's Orientation) of a size above
/// zero; nullopt for anything else or headers cut short. Bounded by the bytes given.
std::optional<PictureFileInfo> readPictureFileInfo(QByteArrayView bytes);

/// How EXIF's `orientation` shows the stored picture, as DrawingML turns a shape: mirrored
/// left-right first (`flip`), then turned clockwise by `degrees` (0, 90, 180, 270).
struct PictureTurn {
    int degrees = 0;
    bool flip = false;
    bool sideways() const { return degrees == 90 || degrees == 270; }
};
PictureTurn pictureTurn(int orientation);

} // namespace brulion::io::detail
