#include "bridge/dates.h"

namespace brulion::bridge {

rs::Date toRust(QDate date)
{
    if (!date.isValid())
        return rs::Date{0, 0, 0};
    return rs::Date{date.year(), static_cast<std::uint8_t>(date.month()), static_cast<std::uint8_t>(date.day())};
}

QDate toQDate(const rs::Date &date)
{
    if (date.year == 0 || date.month == 0 || date.day == 0)
        return {};
    return QDate(date.year, date.month, date.day);
}

} // namespace brulion::bridge
