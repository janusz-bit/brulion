#pragma once
// A picture of a paper document (PDF, DOCX: io/paper.h) as it is embedded, and who prepares it
// (docs/ATRAMENT.md "M5", E5: the DOCX writer in brulion_core_io, QtCore only). Part of the io
// module — see io/io.h.
//
// The paper library (brulion_core_io_paper, QtGui) sets the preparer once (registerPaperExporters):
// QImage's decoders, every picture scaled to MaxPictureSide, turned by its EXIF orientation,
// re-encoded when it is neither PNG nor JPEG, an SVG rasterized — the bytes the app's DOCX has
// always held. Without one (a build without QtGui, the CLI), PNG and JPEG are embedded as they are
// and anything else is shown as "Picture: …".
#include <QByteArray>
#include <QByteArrayView>
#include <QSizeF>
#include <QString>
#include <QStringView>

#include <functional>
#include <optional>

namespace brulion::io {

struct PreparedPicture {
    QByteArray data; ///< PNG or JPEG bytes, as a DOCX embeds them (and the PDF's text document loads)
    QString format;  ///< "png" | "jpeg"
    QSizeF size;     ///< its own size in CSS px: pixels / device pixel ratio (an SVG's: its natural size)
};

/// A picture's bytes (`mime`: "image/png", "image/svg+xml"…) made into what the paper documents
/// embed; nullopt: it cannot be shown. Called from any thread; keeps no state.
using PicturePreparer = std::function<std::optional<PreparedPicture>(QByteArrayView bytes, QStringView mime)>;

/// The preparer the paper documents use (none: {}). Set once, before exports run.
void setPicturePreparer(PicturePreparer preparer);
const PicturePreparer &picturePreparer();

} // namespace brulion::io
