#pragma once
// The paper documents' HTML (QtCore; docs/ATRAMENT.md "M5", E5): the single HTML export of the notes
// adapted for paper — one note without its table of contents, each note after the first on a new
// page, diagrams and pictures as the preparer's pictures (io/paperpicture.h) fitted to the page,
// links to the web kept and the rest as text, huge tables cut, dates and reminders in words, task
// checkboxes as the items' first characters, highlights in colours Word and Qt read alike. The DOCX
// writer reads it (io/docx_p.h); the PDF's text document (paperdoc_p.h) is made of it. Internal to
// the io module.
#include "io/exporter.h"
#include "io/paperpicture.h"

#include <QHash>
#include <QSizeF>
#include <QString>
#include <QStringList>

namespace brulion::io::detail {

/// A task's checkbox as its item's first characters (the writers make it the item's marker).
inline const QString kUncheckedMark = QStringLiteral("☐ ");
inline const QString kCheckedMark = QStringLiteral("☑ ");

class PaperHtml {
public:
    /// The most rows and cells of one table on paper (larger tables keep their first rows: Qt
    /// lays a table out across pages in time that grows with the square of its rows).
    static constexpr int MaxTableRows = 1500;
    static constexpr int MaxTableCells = 10000;
    /// The deepest list level a paper document shows (deeper items stay on it).
    static constexpr int MaxListIndent = 8;

    struct Picture {
        QByteArray data; ///< PNG or JPEG, as embedded
        QString format;  ///< "png" | "jpeg"
        QSizeF size;     ///< shown at, in CSS px: its own size fitted to the page
        QString alt;
        /// EXIF's orientation the writer turns it by (1: none; a picture embedded as it is, without
        /// a preparer — a preparer's pictures are turned already).
        int orientation = 1;
    };

    /// The notes of `input` (cleaned: runExport()) for a page whose text area is `textArea` CSS px;
    /// pictures through `prepare` (none: none shown).
    PaperHtml(const ExportInput &input, QSizeF textArea, const PicturePreparer &prepare);

    /// `<html><body>…</body></html>`: pictures as `brulion-picture:N` with their width and height.
    const QString &html() const { return m_html; }
    /// The pictures by their names ("brulion-picture:1"…), in the order they were made.
    const QHash<QString, Picture> &pictures() const { return m_pictures; }
    const QStringList &warnings() const { return m_warnings; }
    /// The note's title (one note), else the notebook's name.
    QString title() const { return m_title; }
    int noteCount() const { return m_notes; }
    qreal textWidth() const { return m_textArea.width(); }

private:
    QString adapt(QString body);
    QString pictureHtml(const QString &src, const QString &alt);
    QString svgPicture(const QString &svg, const QString &alt);
    QString addPicture(const PreparedPicture &picture, const QString &alt, int orientation = 1);

    QSizeF m_textArea;
    PicturePreparer m_prepare;
    QString m_html;
    QHash<QString, Picture> m_pictures;
    QStringList m_warnings;
    QString m_title;
    int m_notes = 0;
};

} // namespace brulion::io::detail
