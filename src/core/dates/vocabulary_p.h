// Internal to the dates module: folded word tables shared by the natural-language, recurrence
// and query-expression parsers, by language. Keys are folded (lower-case, no diacritics —
// text::foldKey), so "środę", "Srode" and "ŚRODĘ" all hit "srode" ("März" "marz"; ß stays ß).
// Not part of the public API.
#pragma once

#include "dates/names.h"

#include <QHash>
#include <QString>
#include <QStringList>
#include <QStringView>

#include <optional>

namespace brulion::dates::detail {

/// The languages of the word tables, a bit each.
enum Lang : unsigned { LangPolish = 1, LangEnglish = 2, LangGerman = 4 };
using Langs = unsigned;
constexpr Langs AllLangs = LangPolish | LangEnglish | LangGerman;

/// The languages the natural-language parser reads for a UI language: Polish and English for
/// those two (both, always, as before German came), German and English for German. (German's
/// "do", "am", "um" would collide with Polish "do 18" and English "6 am" in the others.)
Langs parserLangs(UiLocale locale);

/// A weekday word recognised by the parsers.
struct WeekdayWord {
    int day = 1;        ///< Qt::DayOfWeek: 1 = Monday … 7 = Sunday
    bool abbr = false;  ///< "pt", "fri": ambiguous in prose, only accepted in a clear context
    bool plural = false; ///< "poniedziałki", "mondays": recurrence only, not single dates
    friend bool operator==(const WeekdayWord &, const WeekdayWord &) = default;
};

/// A month word recognised by the parsers.
struct MonthWord {
    int month = 1;        ///< 1–12
    bool english = false; ///< English words may precede the day ("Oct 15")
    bool abbr = false;
    friend bool operator==(const MonthWord &, const MonthWord &) = default;
};

/// Folded weekday forms (all cases, plurals, abbreviations) of `langs`.
const QHash<QString, WeekdayWord> &weekdayWords(Langs langs = AllLangs);
/// Folded month forms of `langs`.
const QHash<QString, MonthWord> &monthWords(Langs langs = AllLangs);
/// Folded cardinal number words: "dwa", "dwie", "trzy", "two", "zwei", … -> value.
const QHash<QString, int> &numberWords(Langs langs = AllLangs);
/// Folded ordinal words used for intervals: "drugi", "other", "second", "zweite", … -> value.
const QHash<QString, int> &ordinalWords(Langs langs = AllLangs);

std::optional<WeekdayWord> lookupWeekday(QStringView folded, Langs langs = AllLangs);
std::optional<MonthWord> lookupMonth(QStringView folded, Langs langs = AllLangs);

/// The value stored under `key` in a word table, or nullopt.
template<typename T>
std::optional<T> lookup(const QHash<QString, T> &map, const QString &key)
{
    const auto it = map.constFind(key);
    return it == map.cend() ? std::nullopt : std::optional<T>(*it);
}

/// Regex alternation of folded phrases, longest first; a space inside a phrase matches any
/// run of whitespace (`\s+`).
QString phraseAlternation(const QStringList &phrases);

/// Collapse every run of whitespace into one space (no trimming). Used to turn a matched
/// phrase into a table key ("w  ciagu" -> "w ciagu").
QString collapseSpaces(QStringView s);

} // namespace brulion::dates::detail
