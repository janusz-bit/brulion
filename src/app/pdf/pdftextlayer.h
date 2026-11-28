// "Make searchable…" (docs/UI.md "PDF viewer"): the text layer a scanned PDF gets from the words
// OCR recognized on its pages (the attachments' records), for pdfoutline::addTextLayer. Pure.
#pragma once

#include "attachments/record.h"
#include "pdfoutline/pdfannotate.h"

#include <QList>

#include <utility>

namespace brulion::pdfview {

/// The words of the OCR pages of `pages` (page number, its record page): each word's text cut from
/// its page's text at its range, with its box; pages without recognized words left out.
QList<pdfoutline::PageText> textLayerOf(const QList<std::pair<int, attachments::Page>> &pages);

} // namespace brulion::pdfview
