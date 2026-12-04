//! The UI languages Brulion speaks (`dates/languages.h`): their codes, own names, Qt locale names
//! and number conventions, and the one way to read a language code — anything else is English.

use crate::names::UiLocale;

struct Language {
    locale: UiLocale,
    code: &'static str,
    name: &'static str,
    qt_locale: &'static str,
    decimal_comma: bool,
}

// (The order of ui_locales(): English first.)
const LANGUAGES: [Language; 3] = [
    Language {
        locale: UiLocale::English,
        code: "en",
        name: "English",
        qt_locale: "en_US",
        decimal_comma: false,
    },
    Language {
        locale: UiLocale::Polish,
        code: "pl",
        name: "Polski",
        qt_locale: "pl_PL",
        decimal_comma: true,
    },
    Language {
        locale: UiLocale::German,
        code: "de",
        name: "Deutsch",
        qt_locale: "de_DE",
        decimal_comma: true,
    },
];

fn language_of(locale: UiLocale) -> &'static Language {
    LANGUAGES
        .iter()
        .find(|l| l.locale == locale)
        .unwrap_or(&LANGUAGES[0])
}

/// The UI languages, in the order they are offered (English, the default, first).
pub fn ui_locales() -> [UiLocale; 3] {
    [
        LANGUAGES[0].locale,
        LANGUAGES[1].locale,
        LANGUAGES[2].locale,
    ]
}

/// The language's code: "en", "pl", "de".
pub fn language_code(locale: UiLocale) -> &'static str {
    language_of(locale).code
}

/// The language a code names — its first part, case-insensitive ("pl", "PL", "pl-PL", "pl_PL",
/// " pl ", "pl_PL.UTF-8", "pl@euro"); None for a language Brulion does not speak.
pub fn ui_locale_for(code: &str) -> Option<UiLocale> {
    let trimmed = code.trim();
    let first = trimmed.split(['-', '_', '.', '@']).next().unwrap_or("");
    LANGUAGES
        .iter()
        .find(|l| first.eq_ignore_ascii_case(l.code))
        .map(|l| l.locale)
}

/// [`ui_locale_for`], else English.
pub fn ui_locale_or(code: &str) -> UiLocale {
    ui_locale_for(code).unwrap_or(UiLocale::English)
}

/// The code of [`ui_locale_or`]: a code as settings, the CLI and extensions keep it.
pub fn ui_language(code: &str) -> &'static str {
    language_code(ui_locale_or(code))
}

/// The language's own name, as a language picker lists it: "English", "Polski", "Deutsch".
pub fn language_name(locale: UiLocale) -> &'static str {
    language_of(locale).name
}

/// Qt's locale name for the language: "en_US", "pl_PL", "de_DE".
pub fn qt_locale_name(locale: UiLocale) -> &'static str {
    language_of(locale).qt_locale
}

/// Numbers with a decimal comma ("1 234,5", "1.234,5"), not a decimal point ("1,234.5").
pub fn decimal_comma(locale: UiLocale) -> bool {
    language_of(locale).decimal_comma
}
