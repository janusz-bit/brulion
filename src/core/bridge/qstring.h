// brulion::bridge — QString, QByteArray ↔ Rust's &str, String, &[u8], Vec<u8> (docs/RUST.md R5).
// Text crosses as UTF-8: a QString's lone surrogate becomes U+FFFD (one UTF-16 unit for one, so
// positions stay — QString::toUtf8() would drop it and shift every position after it); Rust's
// text is always valid UTF-8, so nothing is lost the other way.
//
//   const bridge::Utf8 text(page);               // holds the bytes while Rust reads them
//   rs::markdown::parse(text.str());
//   QString title = bridge::toQString(rs::…::title());
#pragma once

#include "rust/cxx.h"

#include <QByteArray>
#include <QByteArrayView>
#include <QString>
#include <QStringView>

#include <cstdint>

namespace brulion::bridge {

/// `text` as UTF-8, a lone surrogate as U+FFFD.
inline QByteArray utf8Of(QStringView text)
{
    if (text.isValidUtf16())
        return text.toUtf8();
    QString fixed = text.toString();
    for (qsizetype i = 0; i < fixed.size(); ++i) {
        const QChar c = fixed.at(i);
        if (c.isHighSurrogate() && i + 1 < fixed.size() && fixed.at(i + 1).isLowSurrogate())
            ++i;
        else if (c.isSurrogate())
            fixed[i] = QChar::ReplacementCharacter;
    }
    return fixed.toUtf8();
}

/// A QString's text as UTF-8 for Rust: keeps the bytes as long as a rust::Str of them is in use.
class Utf8 {
public:
    explicit Utf8(QStringView text) : m_bytes(utf8Of(text)) { }
    rust::Str str() const { return rust::Str(m_bytes.constData(), std::size_t(m_bytes.size())); }
    const QByteArray &bytes() const { return m_bytes; }

private:
    QByteArray m_bytes;
};

inline QString toQString(rust::Str text)
{
    return QString::fromUtf8(text.data(), qsizetype(text.size()));
}

inline QString toQString(const rust::String &text)
{
    return QString::fromUtf8(text.data(), qsizetype(text.size()));
}

inline rust::String toRustString(QStringView text)
{
    const QByteArray utf8 = utf8Of(text);
    return rust::String(utf8.constData(), std::size_t(utf8.size()));
}

/// Bytes for Rust as &[u8] (valid while `bytes` is).
inline rust::Slice<const std::uint8_t> toSlice(QByteArrayView bytes)
{
    return {reinterpret_cast<const std::uint8_t *>(bytes.data()), std::size_t(bytes.size())};
}

/// A QByteArray's bytes for Rust to write into (&mut [u8]; detaches `bytes`).
inline rust::Slice<std::uint8_t> toMutableSlice(QByteArray &bytes)
{
    return {reinterpret_cast<std::uint8_t *>(bytes.data()), std::size_t(bytes.size())};
}

inline QByteArray toQByteArray(rust::Slice<const std::uint8_t> bytes)
{
    return QByteArray(reinterpret_cast<const char *>(bytes.data()), qsizetype(bytes.size()));
}

inline QByteArray toQByteArray(const rust::Vec<std::uint8_t> &bytes)
{
    return QByteArray(reinterpret_cast<const char *>(bytes.data()), qsizetype(bytes.size()));
}

inline rust::Vec<std::uint8_t> toRustVec(QByteArrayView bytes)
{
    rust::Vec<std::uint8_t> out;
    out.reserve(std::size_t(bytes.size()));
    for (const char c : bytes)
        out.push_back(static_cast<std::uint8_t>(c));
    return out;
}

} // namespace brulion::bridge
