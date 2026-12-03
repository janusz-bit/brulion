#pragma once

namespace brulion::platform {

/// Installs the Qt app's picture codec (picturecodec.h): QImageReader and QImageWriter, every
/// format a Qt plugin reads and writes. main.cpp calls it, and so does a test that decodes
/// pictures. Its own file: what links only picturecodec.h (the app's entry without Qt Quick) never
/// links QImage.
void installQtPictureCodec();

} // namespace brulion::platform
