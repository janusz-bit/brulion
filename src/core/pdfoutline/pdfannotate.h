// Annotations of a PDF (ISO 32000-1 §12.5) and a scan's text layer: the highlights and notes made in Brulion's PDF viewer
// written into the file as an incremental update — the file's bytes untouched, the new annotation
// objects, each changed page (its /Annots with them), a cross-reference table and a trailer whose
// /Prev is the file's last one appended (§7.5.6) —, and the annotations of a file read back. Pure
// and GUI-free, on the same object reader as the outline (pdfoutline.h): every step bounded, an
// encrypted PDF refused (its strings would have to be encrypted).
#pragma once

#include "pdfoutline/pdfoutline.h"

#include <QDateTime>
#include <QList>
#include <QRectF>
#include <QString>

#include <optional>

namespace brulion::pdfoutline {

/// Places on a page are fractions of its size (0…1) from its top-left corner (its /MediaBox; a
/// page's /Rotate is not turned).
struct NewAnnotation {
    enum class Kind { Highlight, Note };
    Kind kind = Kind::Highlight;
    int page = 1;          ///< 1-based
    QList<QRectF> areas;   ///< a highlight's marked lines; a note: its icon at the first one's top-left
    QString text;          ///< /Contents: a note's text, a highlight's comment
    QString author;        ///< /T
    QDateTime when;        ///< /M, local wall-clock time
    double red = 1, green = 0.85, blue = 0.2; ///< /C
};

struct Annotation {
    int page = 0;
    int index = 0; ///< its place in the page's /Annots (what changeAnnotations names it by)
    QString kind;  ///< the /Subtype: "Highlight", "Text" (a note), "Link"…
    QRectF area;   ///< its /Rect as fractions of the page from its top-left
    QString text;
    QString author;
};

/// `pdf` with `annotations` added (an incremental update appended to it), or nullopt with `error`
/// one of: "not-pdf", "encrypted", "page" (one names no page of the file), "unreadable" (no
/// catalog or pages). No annotations: `pdf` as it is.
std::optional<QByteArray> addAnnotations(QByteArrayView pdf, const QList<NewAnnotation> &annotations,
                                         QString *error = nullptr, const Limits &limits = {});

/// A change of an existing annotation: removed, or its text (/Contents) set ("" removes it).
struct AnnotationChange {
    enum class Kind { Remove, SetText };
    Kind kind = Kind::Remove;
    int page = 1;   ///< 1-based
    int index = 0;  ///< Annotation::index
    QString text;
};

/// `pdf` with `changes` made (an incremental update appended), or nullopt with `error`: those of
/// addAnnotations and "annotation" (no such annotation on its page). A page's removals are made
/// from its last index down, so the indexes are those readAnnotations gave.
std::optional<QByteArray> changeAnnotations(QByteArrayView pdf, const QList<AnnotationChange> &changes,
                                            QString *error = nullptr, const Limits &limits = {});

/// A word of a page's recognized text and where it is on the page (fractions from its top-left).
struct LayerWord {
    QString text;
    QRectF area;
};
struct PageText {
    int page = 1; ///< 1-based
    QList<LayerWord> words;
};

/// `pdf` made searchable: each page's `words` written over it as invisible text (rendering mode 3,
/// Helvetica with the Polish letters in its encoding's /Differences, each word stretched to its
/// box), after the page's own content wrapped in q … Q — an incremental update again. Characters
/// the encoding has not are "?". Errors as addAnnotations's.
std::optional<QByteArray> addTextLayer(QByteArrayView pdf, const QList<PageText> &pages, QString *error = nullptr,
                                       const Limits &limits = {});

/// The annotations of `pdf`, by page then in each page's order (an encrypted file: none).
QList<Annotation> readAnnotations(QByteArrayView pdf, const Limits &limits = {});

} // namespace brulion::pdfoutline
