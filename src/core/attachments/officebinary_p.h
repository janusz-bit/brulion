// The text of the old binary Office files for searching attachments (documenttext.h): Word 97–2003
// (DOC, [MS-DOC]) and PowerPoint 97–2003 (PPT, [MS-PPT]), both compound files (compoundfile_p.h).
// Part of the attachments module (private).
//
//   DOC  the WordDocument stream's FIB → the table stream's piece table (CLX): the text's pieces in
//        order (8-bit windows-1252 or UTF-16), the main text then the footnotes, headers, comments,
//        endnotes and text boxes; paragraphs at their marks, a table's cells by tabs, fields' codes
//        left out (their results kept), objects' anchors dropped. Encrypted or obfuscated: locked;
//        Word 6 / 95 (an older FIB): unreadable.
//   PPT  the Current User stream → the last edit → the persist directory (older edits' entries
//        under the newer ones) → the document's slide list in its order; each slide's text atoms
//        (TextCharsAtom UTF-16, TextBytesAtom 8-bit) in its drawing, then after a blank line its
//        notes' (the notes slide its SlideAtom names). Encrypted: locked.
#pragma once

#include "attachments/documenttext.h"

#include <QIODevice>
#include <QStringList>

#include <functional>
#include <optional>

namespace brulion::attachments {

struct BinaryText {
    DocumentText::Status status = DocumentText::Status::Unreadable;
    /// DOC: paragraphs; PPT: a slide each.
    QStringList parts;
    bool truncated = false;
};

/// nullopt: `cancelled` said true.
std::optional<BinaryText> readWordBinary(QIODevice &device, const DocumentLimits &limits,
                                         const std::function<bool()> &cancelled);
std::optional<BinaryText> readPowerPointBinary(QIODevice &device, const DocumentLimits &limits,
                                               const std::function<bool()> &cancelled);

} // namespace brulion::attachments
