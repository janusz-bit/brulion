// The text of an RTF file (Rich Text Format 1.9): paragraphs in reading order, for searching
// attachments (documenttext.h). Pure and bounded: groups nested at most a fixed depth, the text kept
// at most `maxChars`; destinations that are no text (font, colour and style tables, the document's
// info, pictures, objects, a field's instruction, every `\*` one) left out; `\'hh` bytes in the
// file's code page (`\ansicpg1250`: windows-1250, else windows-1252), `\uN` with its `\ucN`
// fallback skipped. Part of the attachments module — see attachments/attachments.h.
#pragma once

#include <QByteArrayView>
#include <QStringList>

#include <functional>
#include <optional>

namespace brulion::attachments {

/// The paragraphs of `rtf` (nullopt: it is no RTF — it does not start "{\rtf"); `cancelled` is
/// asked now and then (true: the paragraphs read so far). `truncated` set when `maxChars` cut it.
std::optional<QStringList> rtfParagraphs(QByteArrayView rtf, qsizetype maxChars, bool *truncated = nullptr,
                                         const std::function<bool()> &cancelled = {});

} // namespace brulion::attachments
