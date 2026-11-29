// Vocabulary and regex matchers of the natural-language date parser (see natural.cpp for the
// pipeline). Patterns run on folded, lower-case text; each matcher has a builder that turns a
// regex match into a candidate token or rejects it. Ported from archive/web-v1 natural.ts.
#include "dates/local.h"
#include "dates/natural_p.h"
#include "dates/vocabulary_p.h"
#include "util/unicode.h"

#include <QHash>
#include <QSet>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::dates::detail {

namespace {

enum class WeekdayMode { Next, This, NextWeek, Last };
enum class Unit { Day, Week, Month, Year, Hour, Minute, Quarter };

// =============================================================================================
// Vocabulary (folded), by language: a lookup knows every language's words, a pattern only the
// words of the languages its matchers read (vocabulary_p.h, parserLangs()).
// =============================================================================================

template<typename T>
struct Vocab {
    QHash<QString, T> values;
    QHash<QString, Langs> langs;

    void add(Langs lang, const T &value, const QStringList &keys)
    {
        for (const QString &k : keys) {
            values.insert(k, value);
            langs[k] |= lang;
        }
    }
    /// The words of `set` (for a pattern).
    QStringList keys(Langs set) const
    {
        QStringList out;
        for (auto it = langs.cbegin(); it != langs.cend(); ++it) {
            if (it.value() & set)
                out << it.key();
        }
        return out;
    }
};

const Vocab<int> &dayWords()
{
    static const Vocab<int> words = [] {
        Vocab<int> v;
        v.add(LangPolish, 0, {u"dzis"_s, u"dzisiaj"_s});
        v.add(LangPolish, 1, {u"jutro"_s});
        v.add(LangPolish, 2, {u"pojutrze"_s});
        v.add(LangPolish, -1, {u"wczoraj"_s});
        v.add(LangPolish, -2, {u"przedwczoraj"_s});
        // Genitive forms, only after "do"/"od"/"na": "do jutra".
        v.add(LangPolish, 1, {u"jutra"_s});
        v.add(LangPolish, 2, {u"pojutrza"_s});
        v.add(LangEnglish, 0, {u"today"_s});
        v.add(LangEnglish, 1, {u"tomorrow"_s, u"tmrw"_s});
        v.add(LangEnglish, 2, {u"day after tomorrow"_s, u"the day after tomorrow"_s});
        v.add(LangEnglish, -1, {u"yesterday"_s});
        v.add(LangEnglish, -2, {u"day before yesterday"_s, u"the day before yesterday"_s});
        v.add(LangGerman, 0, {u"heute"_s});
        v.add(LangGerman, 1, {u"morgen"_s});
        v.add(LangGerman, 2, {u"ubermorgen"_s, u"uebermorgen"_s});
        v.add(LangGerman, -1, {u"gestern"_s});
        v.add(LangGerman, -2, {u"vorgestern"_s});
        return v;
    }();
    return words;
}

bool needsPreposition(const QString &dayWord)
{
    return dayWord == u"jutra" || dayWord == u"pojutrza";
}

/// Words before German "morgen" that make it the noun "Morgen" (morning), not "tomorrow":
/// "Guten Morgen", "jeden Morgen", "am Morgen" (a time of day of its own: dayparts()).
const QSet<QString> &morningNounBefore()
{
    static const QSet<QString> set = {u"guten"_s,  u"gutem"_s,  u"schonen"_s, u"jeden"_s, u"jedem"_s,
                                      u"den"_s,    u"der"_s,    u"dem"_s,     u"am"_s,    u"zum"_s,
                                      u"vom"_s,    u"diesen"_s, u"diesem"_s,  u"einen"_s, u"einem"_s,
                                      u"eines"_s,  u"heute"_s,  u"gestern"_s, u"frischen"_s};
    return set;
}

const Vocab<WeekdayMode> &weekdayModes()
{
    static const Vocab<WeekdayMode> modes = [] {
        Vocab<WeekdayMode> v;
        v.add(LangPolish, WeekdayMode::NextWeek,
              {u"przyszly"_s, u"przyszla"_s, u"przyszle"_s, u"przyszlego"_s, u"przyszlej"_s, u"nastepny"_s,
               u"nastepna"_s, u"nastepne"_s, u"nastepnego"_s, u"nastepnej"_s, u"kolejny"_s, u"kolejna"_s,
               u"kolejne"_s});
        v.add(LangPolish, WeekdayMode::This, {u"ten"_s, u"ta"_s, u"te"_s, u"tego"_s, u"tej"_s});
        v.add(LangPolish, WeekdayMode::Next,
              {u"najblizszy"_s, u"najblizsza"_s, u"najblizsze"_s, u"najblizszego"_s, u"najblizszej"_s});
        v.add(LangPolish, WeekdayMode::Last,
              {u"zeszly"_s, u"zeszla"_s, u"zeszle"_s, u"zeszlego"_s, u"zeszlej"_s, u"ubiegly"_s, u"ubiegla"_s,
               u"ubiegle"_s, u"ubieglego"_s, u"ubieglej"_s, u"poprzedni"_s, u"poprzednia"_s, u"poprzednie"_s,
               u"poprzedniego"_s, u"poprzedniej"_s});
        v.add(LangEnglish, WeekdayMode::NextWeek, {u"next"_s});
        v.add(LangEnglish, WeekdayMode::This, {u"this"_s, u"coming"_s, u"this coming"_s});
        v.add(LangEnglish, WeekdayMode::Last, {u"last"_s, u"previous"_s, u"past"_s});
        // German: "nächsten Freitag" is next week's, as English "next Friday" (docs/SYNTAX.md §8).
        v.add(LangGerman, WeekdayMode::NextWeek,
              {u"nachste"_s, u"nachsten"_s, u"nachster"_s, u"nachstes"_s, u"naechste"_s, u"naechsten"_s,
               u"naechster"_s, u"naechstes"_s});
        v.add(LangGerman, WeekdayMode::This,
              {u"kommende"_s, u"kommenden"_s, u"kommender"_s, u"diese"_s, u"diesen"_s, u"dieser"_s});
        v.add(LangGerman, WeekdayMode::Last,
              {u"letzte"_s, u"letzten"_s, u"letzter"_s, u"vergangene"_s, u"vergangenen"_s, u"vorige"_s,
               u"vorigen"_s});
        return v;
    }();
    return modes;
}

const Vocab<Unit> &units()
{
    static const Vocab<Unit> map = [] {
        Vocab<Unit> v;
        v.add(LangPolish, Unit::Day, {u"dzien"_s, u"dni"_s, u"dnia"_s});
        v.add(LangPolish, Unit::Week, {u"tydzien"_s, u"tygodnie"_s, u"tygodni"_s, u"tygodnia"_s, u"tyg"_s});
        v.add(LangPolish, Unit::Month, {u"miesiac"_s, u"miesiace"_s, u"miesiecy"_s, u"miesiaca"_s, u"mies"_s});
        v.add(LangPolish, Unit::Year, {u"rok"_s, u"lata"_s, u"lat"_s, u"roku"_s});
        v.add(LangPolish, Unit::Hour, {u"godzina"_s, u"godzine"_s, u"godziny"_s, u"godzin"_s, u"godz"_s});
        v.add(LangPolish, Unit::Minute, {u"minuta"_s, u"minute"_s, u"minuty"_s, u"minut"_s});
        v.add(LangPolish, Unit::Quarter, {u"kwadrans"_s, u"kwadranse"_s, u"kwadransow"_s, u"kwadransa"_s});
        v.add(LangEnglish, Unit::Day, {u"day"_s, u"days"_s, u"d"_s});
        v.add(LangEnglish, Unit::Week, {u"week"_s, u"weeks"_s, u"wk"_s, u"wks"_s});
        v.add(LangEnglish, Unit::Month, {u"month"_s, u"months"_s});
        v.add(LangEnglish, Unit::Year, {u"year"_s, u"years"_s, u"yr"_s, u"yrs"_s});
        v.add(LangEnglish, Unit::Hour, {u"h"_s, u"hour"_s, u"hours"_s, u"hr"_s, u"hrs"_s});
        v.add(LangEnglish, Unit::Minute, {u"min"_s, u"minute"_s, u"minutes"_s, u"mins"_s});
        v.add(LangGerman, Unit::Day, {u"tag"_s, u"tage"_s, u"tagen"_s});
        v.add(LangGerman, Unit::Week, {u"woche"_s, u"wochen"_s});
        v.add(LangGerman, Unit::Month, {u"monat"_s, u"monate"_s, u"monaten"_s});
        v.add(LangGerman, Unit::Year, {u"jahr"_s, u"jahre"_s, u"jahren"_s});
        v.add(LangGerman, Unit::Hour, {u"stunde"_s, u"stunden"_s, u"std"_s});
        v.add(LangGerman, Unit::Minute, {u"minute"_s, u"minuten"_s, u"min"_s});
        v.add(LangGerman, Unit::Quarter, {u"viertelstunde"_s, u"viertelstunden"_s});
        return v;
    }();
    return map;
}

/// Unit words that may stand without a number, in the case the governing word requires:
/// accusative after "za" and before "temu" ("za tydzień", "tydzień temu"), genitive after
/// "w ciągu" ("w ciągu godziny"). So the idiom "za dnia" (= in daylight) is no offset.
const QSet<QString> &bareUnitsAccusative()
{
    static const QSet<QString> set = {u"dzien"_s, u"tydzien"_s, u"miesiac"_s, u"rok"_s,
                                      u"godzine"_s, u"minute"_s, u"kwadrans"_s};
    return set;
}

const QSet<QString> &bareUnitsGenitive()
{
    static const QSet<QString> set = {u"dnia"_s, u"tygodnia"_s, u"miesiaca"_s, u"roku"_s,
                                      u"godziny"_s, u"minuty"_s, u"kwadransa"_s};
    return set;
}

const QSet<QString> &noBareUnits()
{
    static const QSet<QString> set;
    return set;
}

/// Which bare unit words a relative-offset preposition accepts (English and German need a number
/// or an article: "in a week", "in einer Woche").
const QSet<QString> &bareUnitsAfter(const QString &preposition)
{
    if (preposition == u"za")
        return bareUnitsAccusative();
    if (preposition == u"w ciagu")
        return bareUnitsGenitive();
    return noBareUnits();
}

/// A fraction of a unit: an exact offset in minutes, or a calendar offset in months.
struct Fraction {
    int minutes = 0;
    int months = 0;
};

/// Halves and one and a halves of a unit, by language.
const Vocab<int> &fractionWords()
{
    // The value: 1 = a half, 3 = one and a half.
    static const Vocab<int> words = [] {
        Vocab<int> v;
        v.add(LangPolish, 1, {u"pol"_s});
        v.add(LangPolish, 3, {u"poltorej"_s, u"poltora"_s});
        v.add(LangEnglish, 1, {u"half an"_s, u"half a"_s});
        v.add(LangGerman, 1, {u"einer halben"_s, u"einem halben"_s, u"einen halben"_s});
        v.add(LangGerman, 3, {u"anderthalb"_s, u"eineinhalb"_s});
        return v;
    }();
    return words;
}

/// A fraction of an hour, a day or a year (the units of the fractions' pattern; any other: none).
std::optional<Fraction> fractionValue(const QString &word, Unit unit)
{
    const int halves = lookup(fractionWords().values, word).value_or(0);
    if (halves == 0) // (the pattern takes fraction words only)
        return std::nullopt;
    if (unit == Unit::Hour)
        return Fraction{.minutes = 30 * halves};
    if (unit == Unit::Year)
        return Fraction{.months = 6 * halves};
    // ("półtora" of a day is no phrase anyone writes: halves of a day only.)
    return unit == Unit::Day && halves == 1 ? std::optional<Fraction>(Fraction{.minutes = 720}) : std::nullopt;
}

struct DaypartEntry {
    TimeSpec spec;
    Weakness weak = Weakness::None;
    bool today = false; ///< "tonight", "this morning" also fix the date to today
};

DaypartEntry daypartEntry(Daypart part, Weakness weak = Weakness::None, bool today = false)
{
    return {.spec = {.daypart = part}, .weak = weak, .today = today};
}

DaypartEntry clockEntry(int hour, bool midnight = false)
{
    return {.spec = {.hour = hour, .minute = 0, .midnight = midnight}};
}

const Vocab<DaypartEntry> &dayparts()
{
    static const Vocab<DaypartEntry> map = [] {
        Vocab<DaypartEntry> v;
        const auto add = [&v](Langs lang, const DaypartEntry &e, const QStringList &keys) { v.add(lang, e, keys); };
        add(LangPolish, daypartEntry(Daypart::Morning), {u"rano"_s, u"rankiem"_s, u"z rana"_s});
        add(LangPolish, daypartEntry(Daypart::Forenoon), {u"przed poludniem"_s});
        add(LangPolish, daypartEntry(Daypart::Afternoon), {u"po poludniu"_s, u"popoludniu"_s});
        add(LangPolish, daypartEntry(Daypart::Evening), {u"wieczorem"_s});
        add(LangPolish, daypartEntry(Daypart::Evening, Weakness::Alone), {u"wieczor"_s});
        add(LangPolish, daypartEntry(Daypart::Night), {u"w nocy"_s, u"noca"_s});
        add(LangPolish, clockEntry(12), {u"w poludnie"_s, u"w samo poludnie"_s});
        add(LangPolish, clockEntry(0, true), {u"o polnocy"_s});
        add(LangEnglish, daypartEntry(Daypart::Morning), {u"in the morning"_s});
        add(LangEnglish, daypartEntry(Daypart::Afternoon), {u"in the afternoon"_s});
        add(LangEnglish, daypartEntry(Daypart::Evening), {u"in the evening"_s});
        add(LangEnglish, daypartEntry(Daypart::Night), {u"at night"_s});
        add(LangEnglish, daypartEntry(Daypart::Morning, Weakness::Alone), {u"morning"_s});
        add(LangEnglish, daypartEntry(Daypart::Afternoon, Weakness::Alone), {u"afternoon"_s});
        add(LangEnglish, daypartEntry(Daypart::Evening, Weakness::Alone), {u"evening"_s});
        add(LangEnglish, daypartEntry(Daypart::Night, Weakness::Alone), {u"night"_s});
        add(LangEnglish, clockEntry(12), {u"noon"_s, u"at noon"_s, u"midday"_s});
        add(LangEnglish, clockEntry(0, true), {u"midnight"_s, u"at midnight"_s});
        add(LangEnglish, daypartEntry(Daypart::Evening, Weakness::None, true), {u"tonight"_s, u"this evening"_s});
        add(LangEnglish, daypartEntry(Daypart::Morning, Weakness::None, true), {u"this morning"_s});
        add(LangEnglish, daypartEntry(Daypart::Afternoon, Weakness::None, true), {u"this afternoon"_s});
        add(LangGerman, daypartEntry(Daypart::Morning), {u"morgens"_s, u"am morgen"_s});
        add(LangGerman, daypartEntry(Daypart::Morning, Weakness::Alone), {u"fruh"_s, u"frueh"_s});
        add(LangGerman, daypartEntry(Daypart::Forenoon), {u"vormittags"_s, u"am vormittag"_s});
        add(LangGerman, daypartEntry(Daypart::Forenoon, Weakness::Alone), {u"vormittag"_s});
        add(LangGerman, daypartEntry(Daypart::Afternoon), {u"nachmittags"_s, u"am nachmittag"_s});
        add(LangGerman, daypartEntry(Daypart::Afternoon, Weakness::Alone), {u"nachmittag"_s});
        add(LangGerman, daypartEntry(Daypart::Evening), {u"abends"_s, u"am abend"_s});
        add(LangGerman, daypartEntry(Daypart::Evening, Weakness::Alone), {u"abend"_s});
        add(LangGerman, daypartEntry(Daypart::Night), {u"nachts"_s, u"in der nacht"_s});
        add(LangGerman, daypartEntry(Daypart::Night, Weakness::Alone), {u"nacht"_s});
        add(LangGerman, clockEntry(12), {u"mittags"_s, u"am mittag"_s, u"zu mittag"_s});
        add(LangGerman, clockEntry(0, true), {u"um mitternacht"_s, u"mitternacht"_s});
        // "heute Morgen": "morgen" is the morning there, not tomorrow.
        add(LangGerman, daypartEntry(Daypart::Morning, Weakness::None, true),
            {u"heute morgen"_s, u"heute fruh"_s, u"heute frueh"_s});
        return v;
    }();
    return map;
}

/// Time-of-day phrases that may follow a bare hour: "7 rano", "8 wieczorem", "11 w nocy",
/// "8 Uhr abends".
const Vocab<bool> &hourDayparts()
{
    static const Vocab<bool> list = [] {
        Vocab<bool> v;
        v.add(LangPolish, true,
              {u"rano"_s, u"rankiem"_s, u"z rana"_s, u"przed poludniem"_s, u"po poludniu"_s, u"popoludniu"_s,
               u"wieczorem"_s, u"w nocy"_s, u"noca"_s});
        v.add(LangEnglish, true, {u"in the morning"_s, u"in the afternoon"_s, u"in the evening"_s, u"at night"_s});
        v.add(LangGerman, true,
              {u"morgens"_s, u"fruh"_s, u"frueh"_s, u"vormittags"_s, u"nachmittags"_s, u"abends"_s, u"nachts"_s,
               u"am morgen"_s, u"am vormittag"_s, u"am nachmittag"_s, u"am abend"_s, u"in der nacht"_s});
        return v;
    }();
    return list;
}

// =============================================================================================
// Small helpers
// =============================================================================================

QString capKey(const Match &m, int n)
{
    return collapseSpaces(m.capturedView(n));
}

/// Captured text of an optional group, or nullopt when the group did not participate.
std::optional<QString> optionalCap(const Match &m, int n)
{
    return m.hasCaptured(n) ? std::optional<QString>(m.captured(n)) : std::nullopt;
}

TokenValue dateToken(QDate date, Weakness weak = Weakness::None)
{
    return {.date = date, .weak = weak};
}

TokenValue timeToken(const TimeSpec &spec, Weakness weak = Weakness::None)
{
    return {.time = spec, .weak = weak};
}

std::optional<TokenValue> optionalDateToken(std::optional<QDate> date, Weakness weak = Weakness::None)
{
    return date ? std::optional<TokenValue>(dateToken(*date, weak)) : std::nullopt;
}

// =============================================================================================
// Resolution
// =============================================================================================

QDate weekdayDate(int day, WeekdayMode mode, const Ctx &ctx)
{
    const int dow = ctx.today.dayOfWeek();
    switch (mode) {
    case WeekdayMode::Next: {
        const int ahead = (day - dow + 7) % 7;
        return ctx.today.addDays(ahead == 0 ? 7 : ahead);
    }
    case WeekdayMode::This:
        return ctx.today.addDays((day - dow + 7) % 7);
    case WeekdayMode::Last: {
        const int back = (dow - day + 7) % 7;
        return ctx.today.addDays(-(back == 0 ? 7 : back));
    }
    case WeekdayMode::NextWeek:
        break;
    }
    return startOfWeek(ctx.today, ctx.weekStart).addDays(7 + (day - int(ctx.weekStart) + 7) % 7);
}

/// A day/month without a year: this year, or the next year (with that day) when already past.
std::optional<QDate> yearless(int month, int day, const Ctx &ctx)
{
    if (month < 1 || month > 12 || day < 1 || day > QDate(2000, month, 1).daysInMonth())
        return std::nullopt;
    int year = ctx.today.year();
    for (int i = 0; i < 9; ++i, ++year) {
        const QDate d(year, month, day);
        if (d.isValid() && d >= ctx.today)
            return d;
    }
    return std::nullopt;
}

std::optional<QDate> explicitDate(int year, int month, int day)
{
    const QDate d(year, month, day);
    return d.isValid() ? std::optional<QDate>(d) : std::nullopt;
}

int fullYear(QStringView digits)
{
    return digits.size() == 2 ? 2000 + digits.toInt() : digits.toInt();
}

/// A day and month in the year of group `yearGroup` when that matched, else the next such day.
std::optional<TokenValue> dayMonthToken(const Match &m, int yearGroup, int month, int day, const Ctx &ctx)
{
    return optionalDateToken(m.hasCaptured(yearGroup) ? explicitDate(fullYear(m.capturedView(yearGroup)), month, day)
                                                      : yearless(month, day, ctx));
}

/// Next date (today or later) with the given day of month.
std::optional<QDate> nextMonthDay(int day, const Ctx &ctx)
{
    if (day < 1 || day > 31)
        return std::nullopt;
    QDate month = startOfMonth(ctx.today);
    for (int i = 0; i < 13; ++i, month = month.addMonths(1)) {
        if (day <= month.daysInMonth()) {
            const QDate d(month.year(), month.month(), day);
            if (d >= ctx.today)
                return d;
        }
    }
    return std::nullopt;
}

std::optional<int> parseCount(const std::optional<QString> &word)
{
    if (!word)
        return std::nullopt;
    bool ok = false;
    const int n = word->toInt(&ok);
    if (ok)
        return n;
    if (*word == u"a" || *word == u"an")
        return 1;
    return lookup(detail::numberWords(), *word);
}

TokenValue exactAfterMinutes(qint64 minutes, const Ctx &ctx)
{
    const QDateTime at = ctx.now.addSecs(minutes * 60);
    TokenValue v;
    if (at.isValid())
        v.exact = DateSpec{at.date(), QTime(at.time().hour(), at.time().minute())};
    return v;
}

/// Shift by a count of units: day-level units give a date, hours/minutes an exact date-time.
TokenValue offsetValue(Unit unit, int n, const Ctx &ctx)
{
    switch (unit) {
    case Unit::Day:
        return dateToken(ctx.today.addDays(n));
    case Unit::Week:
        return dateToken(ctx.today.addDays(7LL * n));
    case Unit::Month:
        return dateToken(ctx.today.addMonths(n));
    case Unit::Year:
        return dateToken(ctx.today.addYears(n));
    case Unit::Hour:
        return exactAfterMinutes(60LL * n, ctx);
    case Unit::Minute:
        return exactAfterMinutes(n, ctx);
    case Unit::Quarter:
        break;
    }
    return exactAfterMinutes(15LL * n, ctx);
}

/// Value of "za N <unit>" / "N <unit> temu". `count` may be missing only for the bare unit
/// words in `bare` ("za tydzień").
std::optional<TokenValue> relativeValue(const std::optional<QString> &count, const QString &unitWord, int sign,
                                        const QSet<QString> &bare, const Ctx &ctx)
{
    const auto unit = lookup(units().values, unitWord);
    if (!unit)
        return std::nullopt;
    std::optional<int> n = parseCount(count);
    if (!n) {
        if (count || !bare.contains(unitWord))
            return std::nullopt;
        n = 1;
    }
    return offsetValue(*unit, sign * *n, ctx);
}

/// The unit of a period's word: week, month, else year.
Unit periodUnit(const QString &word)
{
    static const QSet<QString> weeks = {u"tydzien"_s, u"tygodnia"_s, u"tygodniu"_s, u"week"_s, u"woche"_s};
    static const QSet<QString> months = {u"miesiac"_s, u"miesiaca"_s, u"miesiacu"_s, u"month"_s,
                                         u"monat"_s,   u"monats"_s};
    return weeks.contains(word) ? Unit::Week : months.contains(word) ? Unit::Month : Unit::Year;
}

QDate periodStart(const QString &word, const Ctx &ctx)
{
    switch (periodUnit(word)) {
    case Unit::Week:
        return startOfWeek(ctx.today, ctx.weekStart).addDays(7);
    case Unit::Month:
        return startOfMonth(ctx.today).addMonths(1);
    default:
        break;
    }
    return QDate(ctx.today.year() + 1, 1, 1);
}

QDate periodEnd(const QString &word, bool next, const Ctx &ctx)
{
    switch (periodUnit(word)) {
    case Unit::Week:
        return endOfWeek(ctx.today, ctx.weekStart).addDays(next ? 7 : 0);
    case Unit::Month:
        return endOfMonth(next ? startOfMonth(ctx.today).addMonths(1) : ctx.today);
    default:
        break;
    }
    return QDate(ctx.today.year() + (next ? 1 : 0), 12, 31);
}

/// Hour + optional minutes + optional am/pm (empty views = absent). Null when out of range.
std::optional<TimeSpec> timeSpec(QStringView hour, QStringView minute, QStringView meridiem)
{
    bool ok = false;
    const int h = hour.toInt(&ok);
    if (!ok)
        return std::nullopt;
    const int min = minute.isEmpty() ? 0 : minute.toInt();
    if (min > 59)
        return std::nullopt;
    TimeSpec spec{.hour = h, .minute = min};
    if (!meridiem.isEmpty()) {
        if (h < 1 || h > 12)
            return std::nullopt;
        spec.meridiem = meridiem.startsWith(u'a') ? Meridiem::Am : Meridiem::Pm;
    } else if (h > 23) {
        return std::nullopt;
    }
    return spec;
}

// =============================================================================================
// Context checks against false positives
// =============================================================================================

/// "12.05 zł", "15 kg": units/currencies after a number mean it is a quantity, not a date.
bool followedByQuantity(const Ctx &ctx, qsizetype end)
{
    static const QRegularExpression re = text::unicodeRegex(
        uR"(\s*(?:zl|pln|gr|eur|euro|usd|chf|gbp|kg|dag|g|km|m|cm|mm|l|ml|szt|sztuk|osob|osoby|razy|procent|x|[%$€£°])(?![\p{L}]))"_s);
    return re.match(ctx.foldedText(), end, QRegularExpression::NormalMatch, QRegularExpression::AnchorAtOffsetMatchOption)
        .hasMatch();
}

/// "$ 15.10": a currency sign (then optional whitespace) right before `start`.
bool precededByCurrency(const Ctx &ctx, qsizetype start)
{
    qsizetype i = start - 1;
    while (i >= 0 && ctx.foldedText().at(i).isSpace())
        --i;
    if (i < 0)
        return false;
    const QChar c = ctx.foldedText().at(i);
    return c == u'$' || c == u'€' || c == u'£';
}

/// Numeric dates must not be amounts ("12.05 zł", "$15.10").
bool numericDateOk(const Match &m, const Ctx &ctx)
{
    return !followedByQuantity(ctx, m.capturedEnd()) && !precededByCurrency(ctx, m.capturedStart());
}

/// "o 15 sie …": the folded text before `start` ends with the hour preposition "o"/"at" + space.
bool precededByHourPreposition(const Ctx &ctx, qsizetype start)
{
    const QStringView t = ctx.foldedText();
    qsizetype i = start;
    while (i > 0 && t.at(i - 1).isSpace())
        --i;
    if (i == start)
        return false;
    const QStringView head = t.first(i);
    const auto endsWithWord = [head](QStringView word) {
        const qsizetype w = head.size() - word.size();
        return head.endsWith(word) && (w == 0 || !head.at(w - 1).isLetterOrNumber());
    };
    return endsWithWord(u"o") || endsWithWord(u"at");
}

/// Whitespace followed by a letter at `pos` ("o 15 sie spotkamy").
bool followedByWord(const Ctx &ctx, qsizetype pos)
{
    const qsizetype i = skipSpaces(ctx.foldedText(), pos);
    return i > pos && i < ctx.foldedText().size() && ctx.foldedText().at(i).isLetter();
}

/// Whether the month word (group 2) of a "day + month" match is really another Polish word that
/// only looks like a month after folding: "się" ("o 15 się spotkamy"), "mają" ("5 mają wolne"),
/// or "sie" typed without diacritics after an hour and before another word ("o 15 sie spotkamy").
bool monthWordCollides(const Match &m, const Ctx &ctx)
{
    const QString original =
            unicode::nfc(originalSlice(ctx, m.capturedStart(2), m.capturedEnd(2)).toString().toLower());
    if (original == u"się" || original == u"mają")
        return true;
    if (m.capturedView(2) != u"sie" || m.hasCaptured(3))
        return false;
    return precededByHourPreposition(ctx, m.capturedStart()) && followedByWord(ctx, m.capturedEnd());
}

// =============================================================================================
// Token builders (group numbers refer to the matchers' patterns)
// =============================================================================================

/// The word before `start` in the folded text ("" at its start).
QString wordBefore(const Ctx &ctx, qsizetype start)
{
    const QString &t = ctx.foldedText();
    qsizetype end = start;
    while (end > 0 && t.at(end - 1).isSpace())
        --end;
    qsizetype begin = end;
    while (begin > 0 && t.at(begin - 1).isLetter())
        --begin;
    return t.sliced(begin, end - begin); // (a match starts a word: no letter right before it)
}

std::optional<TokenValue> buildDayWord(const Match &m, const Ctx &ctx)
{
    const QString word = capKey(m, 2);
    const auto days = lookup(dayWords().values, word);
    if (!days || (needsPreposition(word) && !m.hasCaptured(1)))
        return std::nullopt;
    // German "Morgen" is the morning after an article or an adjective ("Guten Morgen").
    if (word == u"morgen" && !m.hasCaptured(1) && morningNounBefore().contains(wordBefore(ctx, m.capturedStart())))
        return std::nullopt;
    return dateToken(ctx.today.addDays(*days));
}

std::optional<TokenValue> buildWeekday(const Match &m, const Ctx &ctx)
{
    const auto word = detail::lookupWeekday(m.capturedView(3));
    if (!word)
        return std::nullopt;
    const WeekdayMode mode = weekdayModes().values.value(capKey(m, 2), WeekdayMode::Next); // (none: "")
    const bool weak = word->abbr && !m.hasCaptured(1) && !m.hasCaptured(2);
    return dateToken(weekdayDate(word->day, mode, ctx), weak ? Weakness::Alone : Weakness::None);
}

std::optional<TokenValue> buildPeriodStartIn(const Match &m, const Ctx &ctx)
{
    return dateToken(periodStart(capKey(m, 2), ctx));
}

std::optional<TokenValue> buildPeriodStartNext(const Match &m, const Ctx &ctx)
{
    return dateToken(periodStart(capKey(m, 1), ctx));
}

/// German "nächste(n/r/s)" (also typed "naechste…").
bool germanNext(QStringView word)
{
    return word.startsWith(u"nachst") || word.startsWith(u"naechst");
}

std::optional<TokenValue> buildPeriodEnd(const Match &m, const Ctx &ctx)
{
    const QStringView which = m.capturedView(1);
    const bool next = which == u"przyszlego" || which == u"nastepnego" || which == u"next" || germanNext(which);
    return dateToken(periodEnd(capKey(m, 2), next, ctx));
}

std::optional<TokenValue> buildWeekend(const Match &m, const Ctx &ctx)
{
    const QStringView which = m.capturedView(2);
    const bool next = which == u"przyszly" || which == u"nastepny" || which == u"next" || germanNext(which);
    const int dow = ctx.today.dayOfWeek();
    QDate date;
    if (next)
        date = weekdayDate(Qt::Saturday, WeekdayMode::NextWeek, ctx);
    else if (dow == Qt::Saturday || dow == Qt::Sunday)
        date = ctx.today;
    else
        date = weekdayDate(Qt::Saturday, WeekdayMode::Next, ctx);
    const bool weak = !m.hasCaptured(1) && !m.hasCaptured(2);
    return dateToken(date, weak ? Weakness::Alone : Weakness::None);
}

std::optional<TokenValue> buildRelative(const Match &m, const Ctx &ctx)
{
    const std::optional<QString> count = optionalCap(m, m.hasCaptured(2) ? 2 : 3);
    return relativeValue(count, m.captured(4), 1, bareUnitsAfter(capKey(m, 1)), ctx);
}

std::optional<TokenValue> buildFraction(const Match &m, const Ctx &ctx)
{
    const auto unit = lookup(units().values, m.captured(2));
    const auto frac = unit ? fractionValue(capKey(m, 1), *unit) : std::nullopt;
    if (!frac)
        return std::nullopt;
    if (frac->minutes > 0)
        return exactAfterMinutes(frac->minutes, ctx);
    return dateToken(ctx.today.addMonths(frac->months));
}

std::optional<TokenValue> buildAgo(const Match &m, const Ctx &ctx)
{
    const std::optional<QString> count = optionalCap(m, m.hasCaptured(1) ? 1 : 2);
    return relativeValue(count, m.captured(3), -1, bareUnitsAccusative(), ctx);
}

std::optional<TokenValue> buildIsoDate(const Match &m, const Ctx &)
{
    const auto date = explicitDate(m.capturedView(1).toInt(), m.capturedView(3).toInt(), m.capturedView(4).toInt());
    if (!date)
        return std::nullopt;
    TokenValue v = dateToken(*date);
    if (m.hasCaptured(5))
        v.time = TimeSpec{.hour = m.capturedView(5).toInt(), .minute = m.capturedView(6).toInt()};
    return v;
}

std::optional<TokenValue> buildDayMonthNumeric(const Match &m, const Ctx &ctx)
{
    if (!numericDateOk(m, ctx))
        return std::nullopt;
    const QStringView a = m.capturedView(1);
    const QStringView b = m.capturedView(3);
    const QChar sep = m.capturedView(2).at(0);
    if (!m.hasCaptured(4)) {
        // Without a year require two-digit months ("15.10", not decimals like "12.5"), and for
        // slashes two-digit parts (not fractions like "1/2" or scores like "8/10").
        if (sep == u'.' && b.size() != 2)
            return std::nullopt;
        if (sep == u'/' && (a.size() != 2 || b.size() != 2))
            return std::nullopt;
    }
    int day = a.toInt();
    int month = b.toInt();
    // Slashes: "10/15" can only be month/day; ambiguous ones follow the locale.
    if (sep == u'/' && ((ctx.locale == UiLocale::English && day <= 12 && month <= 12) || (month > 12 && day <= 12)))
        std::swap(day, month);
    return dayMonthToken(m, 4, month, day, ctx);
}

std::optional<TokenValue> buildDashDate(const Match &m, const Ctx &ctx)
{
    if (!numericDateOk(m, ctx))
        return std::nullopt;
    return optionalDateToken(
        explicitDate(m.capturedView(3).toInt(), m.capturedView(2).toInt(), m.capturedView(1).toInt()));
}

std::optional<TokenValue> buildDayMonthName(const Match &m, const Ctx &ctx)
{
    const auto word = detail::lookupMonth(m.capturedView(2));
    if (!word || monthWordCollides(m, ctx))
        return std::nullopt;
    return dayMonthToken(m, 3, word->month, m.capturedView(1).toInt(), ctx);
}

std::optional<TokenValue> buildMonthDay(const Match &m, const Ctx &ctx)
{
    const auto word = detail::lookupMonth(m.capturedView(1));
    return word ? dayMonthToken(m, 3, word->month, m.capturedView(2).toInt(), ctx) : std::nullopt;
}

std::optional<TokenValue> buildOrdinalDay(const Match &m, const Ctx &ctx)
{
    const int day = (m.hasCaptured(2) ? m.capturedView(2) : m.capturedView(3)).toInt();
    // "the 2nd bug", "on the 3rd floor", "na 2-go piętrze" are ordinals, not dates.
    return optionalDateToken(nextMonthDay(day, ctx), Weakness::Ordinal);
}

std::optional<TokenValue> buildAtHour(const Match &m, const Ctx &)
{
    // "9h30": minutes after the "h" (never together with "9:30h15").
    const QStringView suffix = m.capturedView(6);
    const QStringView hMinutes = suffix.size() == 3 && suffix.startsWith(u'h') ? suffix.sliced(1) : QStringView();
    if (!hMinutes.isEmpty() && m.hasCaptured(4))
        return std::nullopt;
    const auto spec = timeSpec(m.capturedView(3), m.hasCaptured(4) ? m.capturedView(4) : hMinutes, m.capturedView(5));
    if (!spec)
        return std::nullopt;
    const bool bare = !m.hasCaptured(2) && !m.hasCaptured(4) && !m.hasCaptured(5) && !m.hasCaptured(6);
    return timeToken(*spec, bare ? Weakness::Hour : Weakness::None);
}

std::optional<TokenValue> buildHourDaypart(const Match &m, const Ctx &)
{
    // "10.10 rano" without "o" is a date (10 Oct) followed by "rano", not 10:10.
    if (m.capturedView(3) == u"." && !m.hasCaptured(1))
        return std::nullopt;
    auto spec = timeSpec(m.capturedView(2), m.capturedView(4), {});
    const auto entry = lookup(dayparts().values, capKey(m, 5));
    if (!spec || !entry || !entry->spec.daypart)
        return std::nullopt;
    const Daypart part = *entry->spec.daypart;
    if ((part == Daypart::Morning || part == Daypart::Forenoon) && *spec->hour > 12)
        return std::nullopt;
    spec->daypart = part;
    return timeToken(*spec);
}

/// Groups: 1 = hour, 2 = minutes, 3 = am/pm (the last two optional, or not in the pattern at all).
std::optional<TokenValue> buildClock(const Match &m, const Ctx &)
{
    const auto spec = timeSpec(m.capturedView(1), m.capturedView(2), m.capturedView(3));
    return spec ? std::optional<TokenValue>(timeToken(*spec)) : std::nullopt;
}

std::optional<TokenValue> buildDaypart(const Match &m, const Ctx &ctx)
{
    const auto entry = lookup(dayparts().values, capKey(m, 1));
    if (!entry)
        return std::nullopt;
    TokenValue v = timeToken(entry->spec, entry->weak);
    if (entry->today)
        v.date = ctx.today;
    return v;
}

/// German "um 18", "um 18:30", "gegen 9 Uhr", "ab 8:30 Uhr": groups 1 = the preposition, 2 = hour,
/// 3 = minutes, 4 = "uhr". "um 9" alone needs a time-ish context, as "o 9".
std::optional<TokenValue> buildGermanHour(const Match &m, const Ctx &)
{
    const auto spec = timeSpec(m.capturedView(2), m.capturedView(3), {});
    if (!spec)
        return std::nullopt;
    const bool bare = !m.hasCaptured(3) && !m.hasCaptured(4);
    return timeToken(*spec, bare ? Weakness::Hour : Weakness::None);
}

/// German "halb 8" = 7:30 ("um halb 8"): groups 1 = the preposition, 2 = hour.
std::optional<TokenValue> buildGermanHalf(const Match &m, const Ctx &)
{
    const int hour = m.capturedView(2).toInt();
    if (hour < 1 || hour > 24)
        return std::nullopt;
    return timeToken(TimeSpec{.hour = (hour - 1) == 0 ? 12 : hour - 1, .minute = 30},
                     m.hasCaptured(1) ? Weakness::None : Weakness::Hour);
}

/// German "am 20.", "bis zum 3.": the next such day of the month (group 2).
std::optional<TokenValue> buildGermanDayOfMonth(const Match &m, const Ctx &ctx)
{
    return optionalDateToken(nextMonthDay(m.capturedView(2).toInt(), ctx));
}

// =============================================================================================
// Matchers (patterns run on folded, lower-case text; order = priority on equal length)
// =============================================================================================

/// The regex alternatives of the languages `langs` reads (raw pattern fragments).
QString languagesAlt(Langs langs, const QStringList &pl, const QStringList &en, const QStringList &de)
{
    QStringList out;
    if (langs & LangPolish)
        out += pl;
    if (langs & LangEnglish)
        out += en;
    if (langs & LangGerman)
        out += de;
    out.removeDuplicates();
    return out.join(u'|');
}

/// The weekday names (not plurals) of `langs` as a regex alternation; German "so" only as "So."
/// (with its dot): "so um 18 Uhr" is "around 6 pm".
QString singularWeekdayAlt(Langs langs)
{
    QStringList words;
    for (const auto &[word, info] : detail::weekdayWords(langs).asKeyValueRange()) {
        if (!info.plural && !(langs & LangGerman && word == u"so"))
            words.append(word);
    }
    const QString alternation = text::regexAlternation(words);
    return langs & LangGerman ? alternation + uR"(|so(?=\.))"_s : alternation;
}

QList<Matcher> buildMatchers(Langs langs)
{
    const bool polish = langs & LangPolish;
    const bool german = langs & LangGerman;
    const auto alt = [langs](const QStringList &pl, const QStringList &en, const QStringList &de) {
        return languagesAlt(langs, pl, en, de);
    };
    /// Word start / end (Unicode-aware: `\b` does not understand Polish letters, see text.h).
    const QString L = uR"((?<![\p{L}\p{N}]))"_s;
    const QString R = uR"((?![\p{L}\p{N}]))"_s;
    /// Start of a number that is not part of a longer number like "1.2.3" or "12:15.10".
    const QString NL = uR"((?<![\p{L}\p{N}])(?<![\p{N}][.,/:-]))"_s;
    /// End of a number that does not continue ("15.10.5" / "15.104").
    const QString NR = uR"((?![\p{N}])(?![.,/:-]\p{N}))"_s;
    const QString meridiem = uR"(a\.m\.|p\.m\.|a\.m|p\.m|am|pm)"_s;
    /// Prepositions that may precede a date and are included in the match ("do 15.10", "on Oct 15",
    /// "am 15.10.").
    const QString datePrep = alt({u"na"_s, u"do"_s, u"od"_s, u"dnia"_s, uR"(w\s+dniu)"_s},
                                 {u"on"_s, u"by"_s, u"until"_s, u"till"_s},
                                 {u"am"_s, u"bis"_s, uR"(bis\s+zum)"_s, u"ab"_s, u"vom"_s, u"zum"_s, u"seit"_s});
    const QString weekdayPrep = alt({u"w"_s, u"we"_s, u"na"_s, u"do"_s, u"od"_s},
                                    {u"on"_s, u"by"_s, u"until"_s, u"till"_s, u"for"_s},
                                    {u"am"_s, u"an"_s, u"bis"_s, u"ab"_s, u"fur"_s, u"fuer"_s, u"zum"_s, u"seit"_s});
    const QString dayPrep = alt({u"na"_s, u"do"_s, u"od"_s}, {u"on"_s, u"by"_s, u"for"_s, u"until"_s, u"till"_s},
                                {u"bis"_s, u"ab"_s, u"fur"_s, u"fuer"_s, u"von"_s, u"seit"_s});

    const QString weekdayAlt = singularWeekdayAlt(langs);
    QStringList englishMonths;
    for (const auto &[word, info] : detail::monthWords(langs).asKeyValueRange()) {
        if (info.english)
            englishMonths.append(word);
    }
    const QString numberAlt =
            text::regexAlternation(detail::numberWords(langs).keys() + QStringList{u"an"_s, u"a"_s});
    const QString unitAlt = text::regexAlternation(units().keys(langs));
    const QString monthAlt = text::regexAlternation(detail::monthWords(langs).keys());
    const QString relativePrep =
            alt({u"za"_s, uR"(w\s+ciagu)"_s}, {u"in"_s, u"within"_s}, {u"in"_s, uR"(innerhalb\s+von)"_s, u"innerhalb"_s, u"binnen"_s});
    const QString fractionUnit = alt({u"godziny"_s, u"godzine"_s, u"roku"_s, u"dnia"_s}, {u"hour"_s, u"year"_s, u"day"_s},
                                     {u"stunde"_s, u"stunden"_s, u"jahr"_s, u"jahren"_s, u"tag"_s, u"tagen"_s});

    const auto re = [](const QString &pattern) { return text::unicodeRegex(pattern); };
    QList<Matcher> list = {
            // dziś / jutro / pojutrze / wczoraj / today / tomorrow / heute / morgen (+ "na", "do", "on", "bis", …)
            {re(uR"(%1(?:(%2)\s+)?(%3)%4)"_s.arg(L, dayPrep, phraseAlternation(dayWords().keys(langs)), R)),
             buildDayWord},
            // Weekdays: "w piątek", "we wtorek", "w przyszłą środę", "next friday", "pt", "am nächsten Freitag"
            {re(uR"(%1(?:(%2)\s+)?(?:(%3)\s+)?(%4)%5)"_s.arg(L, weekdayPrep, phraseAlternation(weekdayModes().keys(langs)),
                                                             weekdayAlt, R)),
             buildWeekday},
    };
    if (polish) {
        // "w przyszłym tygodniu", "w następnym miesiącu", "w przyszłym roku"
        list.append({re(uR"(%1(?:w|we)\s+(przyszlym|nastepnym|kolejnym)\s+(tygodniu|miesiacu|roku)%2)"_s.arg(L, R)),
                     buildPeriodStartIn});
    }
    list += {
            // "przyszły tydzień", "do przyszłego tygodnia", "next week/month/year"
            {re(uR"(%1(?:(?:%2)\s+)?(?:%3)\s+(%4)%5)"_s.arg(
                     L, alt({u"na"_s, u"do"_s, u"od"_s}, {u"by"_s, u"until"_s}, {}),
                     alt({u"przyszly"_s, u"nastepny"_s, u"przyszlego"_s, u"nastepnego"_s}, {u"next"_s}, {}),
                     alt({u"tydzien"_s, u"tygodnia"_s, u"miesiac"_s, u"miesiaca"_s, u"rok"_s, u"roku"_s},
                         {u"week"_s, u"month"_s, u"year"_s}, {}),
                     R)),
             buildPeriodStartNext},
            // "koniec miesiąca", "do końca tygodnia", "end of the month", "end of next week"
            {re(uR"(%1(?:(?:%2)\s+)?(?:the\s+)?(?:%3)\s+(?:(%4)\s+)?(%5)%6)"_s.arg(
                     L,
                     alt({u"na"_s, u"do"_s, u"w"_s, u"przed"_s}, {u"by"_s, u"at"_s, u"until"_s, u"till"_s, u"before"_s}, {}),
                     alt({u"koniec"_s, u"konca"_s, u"koncu"_s, u"koncem"_s}, {uR"(end\s+of)"_s}, {}),
                     alt({u"tego"_s, u"biezacego"_s, u"przyszlego"_s, u"nastepnego"_s}, {u"the"_s, u"this"_s, u"next"_s}, {}),
                     alt({u"tygodnia"_s, u"miesiaca"_s, u"roku"_s}, {u"week"_s, u"month"_s, u"year"_s}, {}), R)),
             buildPeriodEnd},
            // Weekend: "w weekend", "na weekend", "this weekend", "w przyszły weekend"
            {re(uR"(%1(?:(%2)\s+)?(?:(%3)\s+)?(%4)%5)"_s.arg(
                     L, alt({u"w"_s, u"we"_s, u"na"_s}, {u"on"_s, u"over"_s, u"at"_s}, {}),
                     alt({u"ten"_s, u"przyszly"_s, u"nastepny"_s, u"najblizszy"_s}, {u"the"_s, u"this"_s, u"next"_s}, {}),
                     alt({u"weekend"_s, u"weekendzie"_s, u"weekendu"_s}, {u"weekend"_s}, {}), R)),
             buildWeekend},
            // Relative: "za 2 dni", "za tydzień", "w ciągu godziny", "in 2 weeks", "in an hour", "in einer Woche"
            {re(uR"(%1(%2)\s+(?:([0-9]{1,4})\s*|(%3)\s+)?(%4)%5)"_s.arg(L, relativePrep, numberAlt, unitAlt, R)),
             buildRelative},
            // Fractions: "za pół godziny", "za półtorej godziny", "in half an hour", "in einer halben Stunde"
            {re(uR"(%1(?:%2)\s+(%3)\s+(%4)%5)"_s.arg(L, relativePrep, phraseAlternation(fractionWords().keys(langs)),
                                                    fractionUnit, R)),
             buildFraction},
            // Ago: "2 dni temu", "tydzień temu", "3 weeks ago"
            {re(uR"(%1(?:([0-9]{1,4})\s*|(%2)\s+)?(%3)\s+(?:%4)%5)"_s.arg(L, numberAlt, unitAlt,
                                                                          alt({u"temu"_s}, {u"ago"_s}, {}), R)),
             buildAgo},
            // ISO: "2026-10-15", "2026/10/15", "2026-10-15T18:30"
            {re(uR"(%1(?:(?:%2)\s+)?([0-9]{4})([-/.])([0-9]{1,2})\2([0-9]{1,2})(?:t([0-9]{1,2}):([0-9]{2}))?%3)"_s.arg(
                     NL, datePrep, NR)),
             buildIsoDate},
            // Day.month[.year]: "15.10", "15.10.2026", "15/10", "15.10.26r.", "15.10."
            {re(uR"(%1(?:(?:%2)\s+)?([0-9]{1,2})([./])([0-9]{1,2})(?:\2([0-9]{4}|[0-9]{2})(?:\s?r\.?(?![\p{L}]))?)?%3)"_s
                        .arg(NL, datePrep, NR)),
             buildDayMonthNumeric},
            // Day-month-year with dashes: "15-10-2026"
            {re(uR"(%1(?:(?:%2)\s+)?([0-9]{1,2})-([0-9]{1,2})-([0-9]{4})%3)"_s.arg(NL, datePrep, NR)), buildDashDate},
            // Day + month name: "15 października", "15 paź 2026", "1st of October", "15th Oct", "15. Oktober"
            {re(uR"(%1(?:(?:%2)\s+)?([0-9]{1,2})(?:\.|-go|-ego|-tego|st|nd|rd|th)?(?:\s+of)?\s*(%3)(?![\p{L}])(?:\.?,?\s+([0-9]{4})(?![\p{N}])(?:\s?r\.?(?![\p{L}]))?)?)"_s
                        .arg(L, datePrep, monthAlt)),
             buildDayMonthName},
            // English month first: "Oct 15", "October 15th, 2026", "on May 3"
            {re(uR"(%1(?:(?:on|by|until|till)\s+)?(%2)\.?\s+([0-9]{1,2})(?:st|nd|rd|th)?(?![\p{L}\p{N}])(?:,?\s+([0-9]{4})(?![\p{N}]))?)"_s
                        .arg(L, text::regexAlternation(englishMonths))),
             buildMonthDay},
            // Day of month only: "the 15th", "on the 3rd", "by the 15th", "15-go", "do 20-tego"
            {re(uR"(%1(?:(on|by|until|till|na|do|od|dnia)\s+)?(?:the\s+([0-9]{1,2})(?:st|nd|rd|th)|([0-9]{1,2})-(?:go|ego|tego))%2)"_s
                        .arg(L, R)),
             buildOrdinalDay},
            // "o 9", "o 9:30", "o 18.30", "o godz. 9", "at 9", "at 6pm", "o 18h", "o 9h30"
            {re(uR"(%1(%2)\s+(?:(godz\.?|godzinie|godzina)\s*)?([0-9]{1,2})(?:[:.]([0-9]{2}))?(?![\p{N}])(?![:.]\p{N})(?:\s*(%3)(?![\p{L}]))?(?:\s*(h(?:[0-9]{2})?|godz\.?)(?![\p{L}\p{N}]))?(?![\p{L}]))"_s
                        .arg(L, alt({u"o"_s}, {u"at"_s}, {}), meridiem)),
             buildAtHour},
            // Hour + time of day: "7 rano", "o 7 rano", "8 wieczorem", "6:30 rano", "7 in the morning"
            {re(uR"(%1(?:(o|at)\s+(?:(?:godz\.?|godzinie|godzina)\s*)?)?([0-9]{1,2})(?:([:.])([0-9]{2}))?(?![\p{N}])\s+(%2)%3)"_s
                        .arg(NL, phraseAlternation(hourDayparts().keys(langs)), R)),
             buildHourDaypart},
    };
    if (polish) {
        // "godz. 18", "godzina 9:30"
        list.append({re(uR"(%1(?:godz\.?|godzina|godzinie)\s*([0-9]{1,2})(?:[:.]([0-9]{2}))?(?![\p{N}])(?![:.]\p{N}))"_s.arg(L)),
                     buildClock});
    }
    list += {
            // "9:30", "18:30", "6:30pm"
            {re(uR"(%1([0-9]{1,2}):([0-9]{2})(?![\p{N}])(?!:\p{N})(?:\s*(%2)(?![\p{L}]))?)"_s.arg(NL, meridiem)),
             buildClock},
            // "6pm", "6 pm", "6.30 p.m."
            {re(uR"(%1([0-9]{1,2})(?:[.]([0-9]{2}))?\s*(%2)(?![\p{L}]))"_s.arg(NL, meridiem)), buildClock},
            // "6 o'clock"
            {re(uR"(%1([0-9]{1,2})\s*o['’]?clock%2)"_s.arg(NL, R)), buildClock},
            // Times of day: "rano", "wieczorem", "w południe", "in the evening", "noon", "tonight", "abends"
            {re(uR"(%1(%2)%3)"_s.arg(L, phraseAlternation(dayparts().keys(langs)), R)), buildDaypart},
    };
    if (german) {
        list += {
                // "nächste Woche", "nächsten Monat", "nächstes Jahr", "bis nächste Woche", "kommende Woche"
                {re(uR"(%1(?:(?:bis|ab|in\s+der|im|zum|fur|fuer)\s+)?(?:nachste[nrs]?|naechste[nrs]?|kommende[nrs]?)\s+(woche|monat|jahr)%2)"_s
                            .arg(L, R)),
                 buildPeriodStartNext},
                // "Ende des Monats", "Ende der Woche", "Ende nächster Woche", "bis Ende des Jahres"
                {re(uR"(%1(?:(?:bis|zum|am|vor|gegen)\s+)?ende\s+(?:(?:des|der|dieses|dieser)\s+)?(?:(nachste[nrs]?|naechste[nrs]?)\s+)?(woche|monats|monat|jahres|jahr)%2)"_s
                            .arg(L, R)),
                 buildPeriodEnd},
                // "am Wochenende", "übers Wochenende", "nächstes Wochenende"
                {re(uR"(%1(?:(am|an|uber|ubers|uebers|zum|fur|furs|fuer|fuers|dieses|diesem)\s+)?(?:(nachste[nrs]?|naechste[nrs]?|kommende[nrs]?)\s+)?(wochenende)%2)"_s
                            .arg(L, R)),
                 buildWeekend},
                // "vor 3 Tagen", "vor einer Woche": buildAgo's groups, the count never left out
                {re(uR"(%1vor\s+(?:([0-9]{1,4})\s*|(%2)\s+)(%3)%4)"_s.arg(L, numberAlt, unitAlt, R)), buildAgo},
                // "um 18", "um 18:30 Uhr", "gegen 9 Uhr", "ab 8:30"
                {re(uR"(%1(um|gegen|ab)\s+([0-9]{1,2})(?:[:.]([0-9]{2}))?(?![\p{N}])(?![:.]\p{N})(?:\s*(uhr))?(?![\p{L}]))"_s.arg(L)),
                 buildGermanHour},
                // "18 Uhr", "18:30 Uhr", "18.30 Uhr"
                {re(uR"(%1([0-9]{1,2})(?:[:.]([0-9]{2}))?\s*uhr(?![\p{L}]))"_s.arg(NL)), buildClock},
                // "um halb 8"
                {re(uR"(%1(?:(um|gegen|ab)\s+)?halb\s+([0-9]{1,2})(?![\p{N}])(?:\s*uhr)?(?![\p{L}]))"_s.arg(L)),
                 buildGermanHalf},
                // "8 Uhr abends", "um 7 Uhr morgens", "7 morgens"
                {re(uR"(%1(?:(um|gegen)\s+)?([0-9]{1,2})(?:([:.])([0-9]{2}))?(?![\p{N}])(?:\s*uhr)?\s+(%2)%3)"_s.arg(
                         NL, phraseAlternation(hourDayparts().keys(LangGerman)), R)),
                 buildHourDaypart},
                // "15.10." with its closing dot (German), so a time after it joins: "15.10. um 9"
                {re(uR"(%1(?:(?:%2)\s+)?([0-9]{1,2})(\.)([0-9]{1,2})\.(?![\p{N}]))"_s.arg(NL, datePrep)),
                 buildDayMonthNumeric},
                // "am 20.", "bis zum 3."
                {re(uR"(%1(am|bis|ab|vom|zum|bis\s+zum)\s+([0-9]{1,2})\.(?![\p{N}])(?!\s*[0-9]))"_s.arg(L)),
                 buildGermanDayOfMonth},
        };
    }
    return list;
}

} // namespace

const QList<Matcher> &naturalMatchers(UiLocale locale)
{
    // (One list per set of languages, built once: function-local statics are thread-safe.)
    if (parserLangs(locale) & LangGerman) {
        static const QList<Matcher> german = buildMatchers(parserLangs(UiLocale::German));
        return german;
    }
    static const QList<Matcher> list = buildMatchers(parserLangs(UiLocale::Polish));
    return list;
}

} // namespace brulion::dates::detail
