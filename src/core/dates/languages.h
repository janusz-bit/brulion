// The UI languages Brulion speaks: their codes, own names, Qt locale names and number conventions,
// and the one way to read a language code ("pl", "pl-PL", "pl_PL") — anything else is English, the
// app's default language. Part of the dates module — see dates/dates.h for the module overview.
#pragma once

#include "dates/names.h"

#include <QList>
#include <QLocale>
#include <QString>
#include <QStringView>

#include <optional>

namespace brulion::dates {

/// The UI languages, in the order they are offered (English, the default, first).
const QList<UiLocale> &uiLocales();

/// The language's code: "en", "pl", "de".
QString languageCode(UiLocale locale);

/// The language a code names — its first part, case-insensitive ("pl", "PL", "pl-PL", "pl_PL",
/// " pl "); nullopt for a language Brulion does not speak.
std::optional<UiLocale> uiLocaleFor(QStringView code);

/// uiLocaleFor(code), else English.
UiLocale uiLocaleOr(QStringView code);

/// The code of uiLocaleOr(code): a code as settings, the CLI and extensions keep it ("en", "pl").
QString uiLanguage(QStringView code);

/// The language's own name, as a language picker lists it: "English", "Polski", "Deutsch".
QString languageName(UiLocale locale);

/// Qt's locale name for the language: "en_US", "pl_PL", "de_DE" (QLocale(qtLocaleName(…))).
QString qtLocaleName(UiLocale locale);

/// Qt's locale of the language, made once (a QLocale made from a name allocates).
const QLocale &qLocale(UiLocale locale);

/// Numbers with a decimal comma ("1 234,5", "1.234,5"), not a decimal point ("1,234.5").
bool decimalComma(UiLocale locale);

} // namespace brulion::dates
