#include "bridge/text.h"

#include <algorithm>

namespace brulion::bridge {

Utf8Text::Utf8Text(QStringView text) : m_utf8(text), m_map(rs::text::offset_map_new(m_utf8.str())) { }

std::size_t Utf8Text::toUtf8(qsizetype utf16) const
{
    return m_map->utf8(std::size_t(std::max<qsizetype>(utf16, 0)));
}

qsizetype Utf8Text::toUtf16(std::size_t utf8) const
{
    return qsizetype(m_map->utf16(utf8));
}

qsizetype Utf8Text::utf16Length() const
{
    return qsizetype(m_map->utf16_len());
}

} // namespace brulion::bridge
