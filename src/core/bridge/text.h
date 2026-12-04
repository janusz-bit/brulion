// brulion::bridge — a QString's text for Rust and its positions both ways (docs/RUST.md R5): Rust
// counts UTF-8 bytes, QString UTF-16 units; a facade converts a position here, once, and nowhere
// else (brulion-text-offsets underneath).
//
//   const bridge::Utf8Text text(page);
//   const rs::…::Span span = rs::…::find(text.str(), …);
//   const qsizetype start = text.toUtf16(span.start);   // a position in `page`
#pragma once

#include "bridge/qstring.h"
#include "brulion-bridge/text.rs.h"

namespace brulion::bridge {

class Utf8Text {
public:
    explicit Utf8Text(QStringView text);

    /// The text as UTF-8, for Rust (valid while this lives).
    rust::Str str() const { return m_utf8.str(); }
    const QByteArray &bytes() const { return m_utf8.bytes(); }

    /// The byte offset in str() of the UTF-16 position `utf16` in the QString. Inside a surrogate
    /// pair: the pair's start; negative: 0; past the end: the end.
    std::size_t toUtf8(qsizetype utf16) const;
    /// The UTF-16 position of the byte offset `utf8`. Inside a character: its start; past the
    /// end: the end.
    qsizetype toUtf16(std::size_t utf8) const;
    /// The text's length in UTF-16 units (the QString's).
    qsizetype utf16Length() const;

private:
    Utf8 m_utf8;
    rust::Box<rs::text::OffsetMap> m_map;
};

} // namespace brulion::bridge
