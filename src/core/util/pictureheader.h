#pragma once

#include <QByteArrayView>
#include <QtGlobal>

class QIODevice;

namespace brulion::util {

enum class PictureFormat { Unknown, Png, Jpeg, Gif, Bmp, Webp };

/// What a picture's first bytes say of it, read as Qt's own readers read them (QImageReader's
/// size() and transformation()) without QtGui — docs/ATRAMENT.md, E5's cut 3, step 1: the editor
/// sizes its pictures without an image plugin.
struct PictureHeader {
    PictureFormat format = PictureFormat::Unknown;
    int width = 0; ///< as stored
    int height = 0;
    int orientation = 1; ///< EXIF's 1–8 (a JPEG's; 1: as stored)

    bool isValid() const { return format != PictureFormat::Unknown && width > 0 && height > 0; }
    /// A quarter turn (orientations 5–8): the picture is shown with its sides swapped.
    bool turnsSideways() const { return orientation >= 5 && orientation <= 8; }
    int shownWidth() const { return turnsSideways() ? height : width; }
    int shownHeight() const { return turnsSideways() ? width : height; }
};

/// The header of the picture `device` holds from its position: PNG (IHDR), JPEG (the frame's SOF;
/// the orientation of its first EXIF segment before it), GIF (the logical screen), BMP (any DIB
/// header; a top-down one's height made positive), WebP (VP8, VP8L, VP8X). Invalid for any other
/// format, a broken or truncated header, or a JPEG whose frame lies beyond `MaxPictureHeaderBytes`.
/// The device's position is put back where it was (a sequential device's cannot be: read from).
PictureHeader readPictureHeader(QIODevice *device);
PictureHeader readPictureHeader(QByteArrayView bytes);

/// How far into a JPEG its frame is looked for (its EXIF, colour profile and thumbnails come
/// first: a few hundred KB at most from cameras and phones).
inline constexpr qint64 MaxPictureHeaderBytes = 1024 * 1024;

} // namespace brulion::util
