#include "dates/format.h"

using namespace Qt::StringLiterals;

namespace brulion::dates {

QString relativeDayWord(qint64 days, UiLocale locale)
{
    if (days < -1 || days > 1)
        return {};
    static const char16_t *const pl[] = {u"wczoraj", u"dziś", u"jutro"};
    static const char16_t *const en[] = {u"yesterday", u"today", u"tomorrow"};
    static const char16_t *const de[] = {u"gestern", u"heute", u"morgen"};
    switch (locale) {
    case UiLocale::Polish:
        return QString::fromUtf16(pl[days + 1]);
    case UiLocale::German:
        return QString::fromUtf16(de[days + 1]);
    case UiLocale::English:
        break;
    }
    return QString::fromUtf16(en[days + 1]);
}

QString formatDateShort(QDate date, UiLocale locale, std::optional<int> currentYear)
{
    if (!date.isValid())
        return {};
    const QString day = QString::number(date.day());
    const QString month = monthName(date.month(), locale, NameForm::Short);
    const QString weekday = weekdayName(date.dayOfWeek(), locale, NameForm::Short);
    const bool sameYear = !currentYear || *currentYear == date.year();
    const QString year = QString::number(date.year());
    switch (locale) {
    case UiLocale::Polish:
        return sameYear ? u"%1 %2 %3"_s.arg(weekday, day, month) : u"%1 %2 %3"_s.arg(day, month, year);
    case UiLocale::German:
        return sameYear ? u"%1, %2. %3"_s.arg(weekday, day, month) : u"%1. %2 %3"_s.arg(day, month, year);
    case UiLocale::English:
        break;
    }
    return sameYear ? u"%1, %2 %3"_s.arg(weekday, month, day) : u"%1 %2, %3"_s.arg(month, day, year);
}

QString formatHuman(const DateSpec &spec, UiLocale locale, QDate today)
{
    if (!spec.isValid())
        return {};
    QString out = today.isValid() ? relativeDayWord(today.daysTo(spec.date), locale) : QString();
    if (out.isEmpty()) {
        // Without a valid "today" the year is always shown (year 0 never matches a QDate).
        out = formatDateShort(spec.date, locale, today.isValid() ? today.year() : 0);
    }
    if (spec.time) {
        out += u' ';
        out += spec.time->toString(u"HH:mm"_s);
    }
    return out;
}

QString formatDateWithWeekday(QDate date, UiLocale locale, int currentYear)
{
    if (!date.isValid())
        return {};
    const QString weekday = weekdayName(date.dayOfWeek(), locale, NameForm::Short);
    const QString month = monthName(date.month(), locale, NameForm::Short);
    const QString day = QString::number(date.day());
    const QString year = date.year() != currentYear ? QString::number(date.year()) : QString();
    switch (locale) {
    case UiLocale::Polish:
        return u"%1, %2 %3"_s.arg(weekday, day, month) + (year.isEmpty() ? QString() : u" "_s + year);
    case UiLocale::German:
        return u"%1, %2. %3"_s.arg(weekday, day, month) + (year.isEmpty() ? QString() : u" "_s + year);
    case UiLocale::English:
        break;
    }
    return u"%1, %2 %3"_s.arg(weekday, month, day) + (year.isEmpty() ? QString() : u", "_s + year);
}

} // namespace brulion::dates
