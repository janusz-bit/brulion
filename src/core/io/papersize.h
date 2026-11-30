// The paper of the PDF and DOCX exports (ExportInput::paperSize: "a4" | "letter"), QtCore only: the
// app's export options and the CLI choose it without the paper documents (io/paper.h, QtGui). Part
// of the io module — see io/io.h for the overview.
#pragma once

#include <QLocale>
#include <QSizeF>
#include <QString>
#include <QStringView>

namespace brulion::io {

enum class PaperSize { A4, Letter };

/// The paper usual where `locale` is: Letter in the United States, Canada, Mexico, the
/// Philippines, Chile, Colombia, Venezuela, Costa Rica, Guatemala, El Salvador, Puerto Rico and
/// the Dominican Republic; A4 everywhere else (Poland, the C locale).
PaperSize paperSizeFor(const QLocale &locale);

/// "a4" | "letter".
QString paperSizeId(PaperSize size);

/// The size an id names ("a4", "letter", case-insensitive); A4 for anything else.
PaperSize paperSizeFromId(QStringView id);

/// The paper documents' text area on a portrait page of `size` (20 mm margins), in CSS px (1/96
/// inch): what pictures and tables are fitted to.
QSizeF paperTextArea(PaperSize size);

} // namespace brulion::io
