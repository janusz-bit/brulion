#include "dates/languages.h"

namespace brulion::dates {

namespace {

struct Language {
    UiLocale locale;
    const char16_t *code;
    const char16_t *name;
    const char16_t *qtLocale;
    bool decimalComma;
};

// (The order of uiLocales(): English first.)
constexpr Language Languages[] = {
        {UiLocale::English, u"en", u"English", u"en_US", false},
        {UiLocale::Polish, u"pl", u"Polski", u"pl_PL", true},
        {UiLocale::German, u"de", u"Deutsch", u"de_DE", true},
};

const Language &languageOf(UiLocale locale)
{
    for (const Language &l : Languages) {
        if (l.locale == locale)
            return l;
    }
    return Languages[0];
}

} // namespace

const QList<UiLocale> &uiLocales()
{
    static const QList<UiLocale> list = [] {
        QList<UiLocale> out;
        for (const Language &l : Languages)
            out << l.locale;
        return out;
    }();
    return list;
}

QString languageCode(UiLocale locale)
{
    return QString::fromUtf16(languageOf(locale).code);
}

std::optional<UiLocale> uiLocaleFor(QStringView code)
{
    // (Its first part: "pl" of "pl-PL", "pl_PL.UTF-8", "pl@euro".)
    QStringView first = code.trimmed();
    for (qsizetype i = 0; i < first.size(); ++i) {
        if (first.at(i) == u'-' || first.at(i) == u'_' || first.at(i) == u'.' || first.at(i) == u'@') {
            first = first.first(i);
            break;
        }
    }
    for (const Language &l : Languages) {
        if (first.compare(QStringView(l.code), Qt::CaseInsensitive) == 0)
            return l.locale;
    }
    return std::nullopt;
}

UiLocale uiLocaleOr(QStringView code)
{
    return uiLocaleFor(code).value_or(UiLocale::English);
}

QString uiLanguage(QStringView code)
{
    return languageCode(uiLocaleOr(code));
}

QString languageName(UiLocale locale)
{
    return QString::fromUtf16(languageOf(locale).name);
}

QString qtLocaleName(UiLocale locale)
{
    return QString::fromUtf16(languageOf(locale).qtLocale);
}

const QLocale &qLocale(UiLocale locale)
{
    static const QList<QLocale> locales = [] {
        QList<QLocale> out;
        for (const Language &l : Languages)
            out << QLocale(QString::fromUtf16(l.qtLocale));
        return out;
    }();
    return locales.at(qsizetype(&languageOf(locale) - Languages));
}

bool decimalComma(UiLocale locale)
{
    return languageOf(locale).decimalComma;
}

} // namespace brulion::dates
