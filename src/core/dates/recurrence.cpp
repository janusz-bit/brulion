#include "dates/recurrence.h"

#include "dates/local.h"
#include "dates/vocabulary_p.h"
#include "text/text.h"

#include <QHash>
#include <QRegularExpression>

#include <algorithm>
#include <array>

using namespace Qt::StringLiterals;

namespace brulion::dates {

namespace {

using Freq = RecurrenceRule::Freq;
using detail::collapseSpaces;
using detail::lookup;

/// Month-day spec value meaning "the last day of the month".
constexpr int LastDay = 0;
/// Safety cap on loop iterations of occurrencesBetween (results are capped separately).
constexpr int MaxSteps = 200'000;

const QList<int> &workdays()
{
    static const QList<int> days = {Qt::Monday, Qt::Tuesday, Qt::Wednesday, Qt::Thursday, Qt::Friday};
    return days;
}

/// Rules may come from untyped sources (JSON, UI drafts): anything else is "no rule".
bool hasKnownFreq(const RecurrenceRule &rule)
{
    switch (rule.freq) {
    case Freq::Day:
    case Freq::Week:
    case Freq::Month:
    case Freq::Year:
        return true;
    }
    return false;
}

QRegularExpression anchored(const QString &pattern)
{
    return text::unicodeRegex(u"^(?:"_s + pattern + uR"()\z)"_s);
}

/// Unit letters of Logseq repeaters ("+1w").
struct RepeaterUnit {
    char16_t letter = u'd';
    Freq freq = Freq::Day;
};
constexpr std::array<RepeaterUnit, 4> RepeaterUnits = {
        {{u'd', Freq::Day}, {u'w', Freq::Week}, {u'm', Freq::Month}, {u'y', Freq::Year}}};

// =============================================================================================
// Parsing
// =============================================================================================

bool isRuleSeparator(QChar c)
{
    return c == u' ' || c == u',' || c == u';';
}

QString trimEndSeparators(QStringView s)
{
    qsizetype end = s.size();
    while (end > 0 && isRuleSeparator(s.at(end - 1)))
        --end;
    return s.first(end).toString();
}

/// Drop leading whitespace and 🔁/🔂 marks.
QStringView stripLeadingRepeatMarks(QStringView s)
{
    qsizetype i = 0;
    while (i < s.size()) {
        if (s.at(i).isSpace()) {
            ++i;
            continue;
        }
        if (s.at(i).isHighSurrogate() && i + 1 < s.size() && s.at(i + 1).isLowSurrogate()) {
            const char32_t cp = QChar::surrogateToUcs4(s.at(i), s.at(i + 1));
            if (cp == 0x1F501 || cp == 0x1F502) {
                i += 2;
                continue;
            }
        }
        break;
    }
    return s.sliced(i);
}

struct Body {
    QString text;
    bool whenDone = false;
};

/// Split "<body> when done" (folded, whitespace-collapsed) into the body and the flag.
Body splitWhenDone(const QString &s)
{
    static const QStringList suffixes = {u"when done"_s,      u"po wykonaniu"_s,   u"po ukonczeniu"_s,
                                         u"od wykonania"_s,   u"od ukonczenia"_s,  u"nach erledigung"_s,
                                         u"nach abschluss"_s, u"ab erledigung"_s};
    for (const QString &suffix : suffixes) {
        if (!s.endsWith(suffix))
            continue;
        const qsizetype at = s.size() - suffix.size();
        if (at > 0 && !isRuleSeparator(s.at(at - 1)))
            return {s, false};
        return {trimEndSeparators(QStringView(s).first(at)), true};
    }
    return {s, false};
}

const QHash<QString, Freq> &unitWords()
{
    static const QHash<QString, Freq> map = {
        {u"day"_s, Freq::Day},        {u"days"_s, Freq::Day},        {u"dzien"_s, Freq::Day},
        {u"dni"_s, Freq::Day},        {u"dnia"_s, Freq::Day},        {u"week"_s, Freq::Week},
        {u"weeks"_s, Freq::Week},     {u"tydzien"_s, Freq::Week},    {u"tygodnie"_s, Freq::Week},
        {u"tygodni"_s, Freq::Week},   {u"tygodnia"_s, Freq::Week},   {u"month"_s, Freq::Month},
        {u"months"_s, Freq::Month},   {u"miesiac"_s, Freq::Month},   {u"miesiace"_s, Freq::Month},
        {u"miesiecy"_s, Freq::Month}, {u"miesiaca"_s, Freq::Month},  {u"year"_s, Freq::Year},
        {u"years"_s, Freq::Year},     {u"rok"_s, Freq::Year},        {u"roku"_s, Freq::Year},
        {u"lata"_s, Freq::Year},      {u"lat"_s, Freq::Year},        {u"tag"_s, Freq::Day},
        {u"tage"_s, Freq::Day},       {u"tagen"_s, Freq::Day},       {u"woche"_s, Freq::Week},
        {u"wochen"_s, Freq::Week},    {u"monat"_s, Freq::Month},     {u"monate"_s, Freq::Month},
        {u"monaten"_s, Freq::Month},  {u"jahr"_s, Freq::Year},       {u"jahre"_s, Freq::Year},
        {u"jahren"_s, Freq::Year},
    };
    return map;
}

struct Adverb {
    Freq freq = Freq::Day;
    int interval = 1;
};

/// Single-word rules ("daily", "codziennie", "kwartalnie").
const QHash<QString, Adverb> &adverbs()
{
    static const QHash<QString, Adverb> map = {
        {u"daily"_s, {Freq::Day, 1}},          {u"codziennie"_s, {Freq::Day, 1}},
        {u"dziennie"_s, {Freq::Day, 1}},       {u"weekly"_s, {Freq::Week, 1}},
        {u"cotygodniowo"_s, {Freq::Week, 1}},  {u"tygodniowo"_s, {Freq::Week, 1}},
        {u"fortnightly"_s, {Freq::Week, 2}},   {u"biweekly"_s, {Freq::Week, 2}},
        {u"monthly"_s, {Freq::Month, 1}},      {u"comiesiecznie"_s, {Freq::Month, 1}},
        {u"miesiecznie"_s, {Freq::Month, 1}},  {u"quarterly"_s, {Freq::Month, 3}},
        {u"kwartalnie"_s, {Freq::Month, 3}},   {u"cokwartalnie"_s, {Freq::Month, 3}},
        {u"semiannually"_s, {Freq::Month, 6}}, {u"polrocznie"_s, {Freq::Month, 6}},
        {u"copolrocznie"_s, {Freq::Month, 6}}, {u"yearly"_s, {Freq::Year, 1}},
        {u"annually"_s, {Freq::Year, 1}},      {u"corocznie"_s, {Freq::Year, 1}},
        {u"rocznie"_s, {Freq::Year, 1}},
        // German, also with "ae"/"oe" for a typed ä/ö ("taeglich").
        {u"taglich"_s, {Freq::Day, 1}},           {u"taeglich"_s, {Freq::Day, 1}},
        {u"wochentlich"_s, {Freq::Week, 1}},      {u"woechentlich"_s, {Freq::Week, 1}},
        {u"zweiwochentlich"_s, {Freq::Week, 2}},  {u"zweiwoechentlich"_s, {Freq::Week, 2}},
        {u"vierzehntagig"_s, {Freq::Week, 2}},    {u"monatlich"_s, {Freq::Month, 1}},
        {u"vierteljahrlich"_s, {Freq::Month, 3}}, {u"vierteljaehrlich"_s, {Freq::Month, 3}},
        {u"quartalsweise"_s, {Freq::Month, 3}},   {u"halbjahrlich"_s, {Freq::Month, 6}},
        {u"halbjaehrlich"_s, {Freq::Month, 6}},   {u"jahrlich"_s, {Freq::Year, 1}},
        {u"jaehrlich"_s, {Freq::Year, 1}},
    };
    return map;
}

bool isAsciiDigits(QStringView s)
{
    return !s.isEmpty() && std::ranges::all_of(s, [](QChar c) { return c >= u'0' && c <= u'9'; });
}

/// Interval word: digits (optionally with an English ordinal suffix, "2nd"), number words
/// ("dwa", "two") or ordinals ("drugi", "second", "other"). Absent = 1. Null when unknown or
/// above MaxRecurrenceInterval.
std::optional<int> parseCount(QStringView word, bool present)
{
    if (!present)
        return 1;
    QStringView digits = word;
    for (const QStringView suffix : {QStringView(u"st"), QStringView(u"nd"), QStringView(u"rd"), QStringView(u"th")}) {
        if (digits.endsWith(suffix)) {
            digits.chop(2);
            break;
        }
    }
    if (isAsciiDigits(digits)) {
        bool ok = false;
        const qint64 n = digits.toLongLong(&ok);
        return ok && n <= MaxRecurrenceInterval ? std::optional<int>(int(n)) : std::nullopt;
    }
    // Number and ordinal words are all far below MaxRecurrenceInterval.
    const QString key = word.toString();
    const int n = detail::numberWords().value(key, detail::ordinalWords().value(key, -1));
    return n >= 0 ? std::optional<int>(n) : std::nullopt;
}

/// Whether a list may be a single bare abbreviation ("pt", "do"): a weekday list of its own, yes; the
/// tail of a rule ("co tydzień do mamy"), no — there it needs a preposition, its dot or a second day.
enum class LoneAbbreviation { Weekday, Word };

/// One item of a weekday list ("pt", "on monday", "Do."): its day, `marked` when a preposition or a
/// dot came with it, `abbr` when it is an abbreviation.
struct WeekdayItem {
    int day = 0;
    bool marked = false;
    bool abbr = false;
};

std::optional<WeekdayItem> weekdayItem(const QString &raw)
{
    static const QRegularExpression itemPrep = text::unicodeRegex(uR"(^(?:on|w|we|the|am|an)\s+)"_s);
    QString item = raw.trimmed();
    const qsizetype length = item.size();
    item.remove(itemPrep);
    if (item.endsWith(u'.'))
        item.chop(1);
    const auto word = detail::lookupWeekday(item);
    if (!word)
        return std::nullopt;
    return WeekdayItem{word->day, item.size() != length, word->abbr};
}

QList<int> weekdayListFolded(QStringView folded, LoneAbbreviation lone = LoneAbbreviation::Weekday)
{
    static const QRegularExpression leadingPrep = text::unicodeRegex(u"^(?:on|w|we|am|an) "_s);
    static const QRegularExpression separators =
        text::unicodeRegex(uR"(\s*(?:,|&|\+|/)\s*|\s+(?:i|oraz|and|lub|or|und|oder)\s+)"_s);

    // Collapse whitespace first so the separator pattern never rescans long runs.
    QString s = collapseSpaces(folded).trimmed();
    const qsizetype before = s.size();
    s.remove(leadingPrep);
    if (s.isEmpty())
        return {};
    const QStringList items = s.split(separators);
    // One item with no preposition before the list: a bare abbreviation is a word there (lone).
    const bool aloneAsWord = lone == LoneAbbreviation::Word && items.size() == 1 && s.size() == before;
    QList<int> days;
    for (const QString &raw : items) {
        const auto item = weekdayItem(raw);
        if (!item || (aloneAsWord && item->abbr && !item->marked))
            return {};
        days.append(item->day);
    }
    std::ranges::sort(days);
    days.erase(std::unique(days.begin(), days.end()), days.end());
    return days;
}

/// The "on the 15th" / "15." / "ostatniego" tail of a monthly rule: the day of month, or LastDay.
std::optional<int> parseMonthDayTail(QStringView tail)
{
    static const QRegularExpression lastRe = anchored(
        uR"((?:(?:on|w|am)\s+)?(?:the\s+)?(?:ostatni(?:ego|m)?|last|letzten)(?:\s+(?:day|dnia|dzien|dniu|tag))?(?:\s+(?:of the month|miesiaca|des monats))?)"_s);
    static const QRegularExpression dayRe = anchored(
        uR"((?:(?:on|am)\s+)?(?:the\s+)?(?:(?:dnia|w dniu)\s+)?([0-9]{1,2})(?:st|nd|rd|th|\.|-go|-ego|-tego)?(?:\s+(?:dnia|day))?(?:\s+(?:of the month|miesiaca|des monats))?)"_s);
    const QStringView t = tail.trimmed();
    if (lastRe.matchView(t).hasMatch())
        return LastDay;
    const auto m = dayRe.matchView(t);
    if (!m.hasMatch())
        return std::nullopt;
    const int n = m.capturedView(1).toInt();
    return n >= 1 && n <= 31 ? std::optional<int>(n) : std::nullopt;
}

/// A rule from a base frequency and an optional tail (weekday list / month day).
std::optional<RecurrenceRule> withTail(Freq freq, int interval, QStringView rawTail)
{
    if (interval < 1)
        return std::nullopt;
    QStringView tail = rawTail.trimmed();
    if (tail.startsWith(u','))
        tail = tail.sliced(1).trimmed();
    RecurrenceRule rule;
    rule.freq = freq;
    rule.interval = interval;
    if (tail.isEmpty())
        return rule;
    if (freq == Freq::Week) {
        rule.weekdays = weekdayListFolded(tail, LoneAbbreviation::Word);
        return rule.weekdays.isEmpty() ? std::nullopt : std::optional<RecurrenceRule>(rule);
    }
    if (freq == Freq::Month) {
        const auto day = parseMonthDayTail(tail);
        if (!day)
            return std::nullopt;
        if (*day == LastDay)
            rule.lastDayOfMonth = true;
        else
            rule.monthDay = day;
        return rule;
    }
    return std::nullopt;
}

/// Interval group: digits ("2", "2nd") or a number/ordinal word (never a unit word).
QString countPattern()
{
    return uR"(([0-9]+(?:st|nd|rd|th)?|%1))"_s.arg(
        text::regexAlternation(detail::numberWords().keys() + detail::ordinalWords().keys()));
}

std::optional<RecurrenceRule> parseWorkdays(const QString &s)
{
    static const QList<QRegularExpression> fixed = {
        anchored(u"every (?:weekday|business day|working day|workday)"_s),
        anchored(u"(?:on )?weekdays"_s),
        anchored(u"(?:w )?dni (?:robocze|powszednie)"_s),
        anchored(u"(?:co|kazdego) dni(?:a|e)? (?:robocz(?:y|ego|e)|powszedni(?:ego|e)?)"_s),
        anchored(u"co dzien (?:roboczy|powszedni)"_s),
        anchored(u"(?:od )?poniedzialku do piatku"_s),
        anchored(u"(?:from )?monday (?:to|through|-) friday"_s),
        anchored(u"(?:an )?werktag(?:s|en)"_s),
        anchored(u"jeden werktag"_s),
        anchored(u"(?:von )?montag bis freitag"_s),
    };
    static const QRegularExpression interval = anchored(
        u"(?:every|co|alle) %1 (?:weekdays|business days|working days|dni robocze|dni roboczych|werktage)"_s.arg(
                countPattern()));

    RecurrenceRule rule;
    rule.freq = Freq::Day;
    rule.weekdaysOnly = true;
    if (std::ranges::any_of(fixed, [&s](const QRegularExpression &re) { return re.match(s).hasMatch(); }))
        return rule;
    const auto m = interval.match(s);
    if (m.hasMatch()) {
        const auto n = parseCount(m.capturedView(1), true);
        if (n && *n >= 1) {
            rule.interval = *n;
            return rule;
        }
    }
    return std::nullopt;
}

/// Units of "every N <unit>" in every language.
const QString &unitPattern()
{
    static const QString unit =
        u"(days?|weeks?|months?|years?|dzien|dni|dnia|tydzien|tygodnie|tygodni|tygodnia|miesiac|miesiace|miesiecy|miesiaca|rok|roku|lata|lat|tage?n?|wochen?|monate?n?|jahre?n?)"_s;
    return unit;
}

// The readers of a rule body, tried in order (parseBody): each reads one shape or gives nothing.

/// "every 2 weeks on …", "co 3 dni", "co drugi tydzien w piatek", "kazdy miesiac 15.",
/// "alle 2 wochen am …", "jede zweite woche", "jeden monat am 15."
std::optional<RecurrenceRule> readUnitRule(const QString &s)
{
    static const QRegularExpression unitRule = anchored(
        u"(?:every|co|kazd(?:y|a|e|ego)|each|jede[nrs]?|alle)(?: %1)? %2(?![a-z])(.*)"_s.arg(countPattern(),
                                                                                           unitPattern()));
    const auto m = unitRule.match(s);
    if (!m.hasMatch())
        return std::nullopt;
    const auto freq = lookup(unitWords(), m.captured(2));
    const auto n = parseCount(m.capturedView(1), m.hasCaptured(1));
    return freq && n ? withTail(*freq, *n, m.capturedView(3)) : std::nullopt;
}

/// "every quarter", "co 2 kwartaly", "co kwartal 15.", "jedes quartal" -> months x 3.
std::optional<RecurrenceRule> readQuarterRule(const QString &s)
{
    static const QRegularExpression quarterRule = anchored(
        u"(?:every|co|kazd(?:y|ego)|each|jede[ns]?|alle)(?: %1)? (?:quarters?|kwartal(?:y|ow|u)?|quartale?n?)(?![a-z])(.*)"_s.arg(
                countPattern()));
    const auto m = quarterRule.match(s);
    if (!m.hasMatch())
        return std::nullopt;
    const auto n = parseCount(m.capturedView(1), m.hasCaptured(1));
    return n && 3LL * *n <= MaxRecurrenceInterval ? withTail(Freq::Month, 3 * *n, m.capturedView(2)) : std::nullopt;
}

/// "every half year", "co pol roku", "jedes halbe jahr" (+ month-day tail) -> every 6 months.
std::optional<RecurrenceRule> readHalfYearRule(const QString &s)
{
    static const QRegularExpression halfYearRule =
        anchored(u"(?:every|co|each|jedes|alle) (?:half(?: a)?[ -]year|pol roku|halbe jahr)(?![a-z])(.*)"_s);
    const auto m = halfYearRule.match(s);
    return m.hasMatch() ? withTail(Freq::Month, 6, m.capturedView(1)) : std::nullopt;
}

/// "kazdego dnia", "kazdego miesiaca 15."
std::optional<RecurrenceRule> readEachRule(const QString &s)
{
    static const QRegularExpression eachRule = anchored(u"kazdego (dnia|tygodnia|miesiaca|roku)(?![a-z])(.*)"_s);
    const auto m = eachRule.match(s);
    const auto freq = m.hasMatch() ? lookup(unitWords(), m.captured(1)) : std::nullopt;
    return freq ? withTail(*freq, 1, m.capturedView(2)) : std::nullopt;
}

/// "weekly", "codziennie", "monatlich am 15."
std::optional<RecurrenceRule> readAdverbRule(const QString &s)
{
    static const QRegularExpression adverbRule = anchored(u"([a-z]+)(?![a-z])(.*)"_s);
    const auto m = adverbRule.match(s);
    const auto adverb = m.hasMatch() ? lookup(adverbs(), m.captured(1)) : std::nullopt;
    return adverb ? withTail(adverb->freq, adverb->interval, m.capturedView(2)) : std::nullopt;
}

/// "every monday and friday", "co poniedzialek", "w kazdy piatek", "w poniedzialki i czwartki",
/// "mondays"; after 🔁 a bare weekday list ("pn, pt") is read as weekly on those days too.
std::optional<RecurrenceRule> readWeekdayRule(const QString &s)
{
    static const QRegularExpression weekdayRule =
        anchored(uR"((?:(?:every|each|co|(?:w |we )?kazd(?:y|a|e|ego)|w|we|on|jede[nr]?|am|an)\s+)?(.+))"_s);
    const auto m = weekdayRule.match(s);
    if (!m.hasMatch())
        return std::nullopt;
    RecurrenceRule rule;
    rule.freq = Freq::Week;
    rule.weekdays = weekdayListFolded(m.capturedView(1));
    return rule.weekdays.isEmpty() ? std::nullopt : std::optional<RecurrenceRule>(rule);
}

/// The rule body (folded, whitespace-collapsed, without the "when done" suffix): the first reader
/// that reads it.
std::optional<RecurrenceRule> parseBody(const QString &s)
{
    using Reader = std::optional<RecurrenceRule> (*)(const QString &);
    static constexpr Reader readers[] = {parseWorkdays,    readUnitRule,  readQuarterRule, readHalfYearRule,
                                         readEachRule,     readAdverbRule, readWeekdayRule};
    for (const Reader read : readers) {
        if (auto rule = read(s))
            return rule;
    }
    return std::nullopt;
}

// =============================================================================================
// Formatting
// =============================================================================================

QList<int> effectiveWeekdays(const RecurrenceRule &r)
{
    if (!r.weekdays.isEmpty())
        return r.weekdays;
    return r.weekdaysOnly ? workdays() : QList<int>();
}

/// A language whose rules read "every N <unit> [on …]" word for word (English, German); %1 is the
/// interval.
struct RuleWords {
    UiLocale names; ///< the language of the weekday names
    QStringView weekday, nWeekdays, day, nDays;
    QStringView week, weekOn, nWeeks; ///< weekOn: "every week" before its days ("jede Woche am …")
    QStringView on;                   ///< before the weekdays
    QStringView month, nMonths, onLastDay;
    QString (*onMonthDay)(int day);
    QStringView year, nYears;
};

QString englishOnMonthDay(int day)
{
    return u" on the "_s + englishOrdinal(day);
}

QString germanOnMonthDay(int day)
{
    return u" am "_s + QString::number(day) + u'.';
}

constexpr RuleWords EnglishRuleWords{UiLocale::English,
                                     u"every weekday",
                                     u"every %1 weekdays",
                                     u"every day",
                                     u"every %1 days",
                                     u"every week",
                                     u"every week",
                                     u"every %1 weeks",
                                     u" on ",
                                     u"every month",
                                     u"every %1 months",
                                     u" on the last",
                                     englishOnMonthDay,
                                     u"every year",
                                     u"every %1 years"};

constexpr RuleWords GermanRuleWords{UiLocale::German,
                                    u"werktags",
                                    u"alle %1 Werktage",
                                    u"täglich",
                                    u"alle %1 Tage",
                                    u"wöchentlich",
                                    u"jede Woche",
                                    u"alle %1 Wochen",
                                    u" am ",
                                    u"monatlich",
                                    u"alle %1 Monate",
                                    u" am letzten Tag",
                                    germanOnMonthDay,
                                    u"jährlich",
                                    u"alle %1 Jahre"};

/// `one` for an interval of 1, else `many` with the interval.
QString every(const RecurrenceRule &r, QStringView one, QStringView many)
{
    return r.interval == 1 ? one.toString() : many.toString().arg(r.interval);
}

QString weeklyWith(const RuleWords &w, const RecurrenceRule &r)
{
    const QList<int> days = effectiveWeekdays(r);
    if (days.isEmpty())
        return every(r, w.week, w.nWeeks);
    QStringList names;
    for (const int d : days)
        names.append(weekdayName(d, w.names));
    return every(r, w.weekOn, w.nWeeks) + w.on + names.join(u", "_s);
}

QString monthlyWith(const RuleWords &w, const RecurrenceRule &r)
{
    const QString base = every(r, w.month, w.nMonths);
    if (r.lastDayOfMonth)
        return base + w.onLastDay;
    return r.monthDay ? base + w.onMonthDay(*r.monthDay) : base;
}

QString formatWith(const RuleWords &w, const RecurrenceRule &r)
{
    switch (r.freq) {
    case Freq::Day:
        return r.weekdaysOnly ? every(r, w.weekday, w.nWeekdays) : every(r, w.day, w.nDays);
    case Freq::Week:
        return weeklyWith(w, r);
    case Freq::Month:
        return monthlyWith(w, r);
    case Freq::Year:
        break;
    }
    return every(r, w.year, w.nYears);
}

QString formatPolish(const RecurrenceRule &r)
{
    const int n = r.interval;
    const QString count = QString::number(n);
    switch (r.freq) {
    case Freq::Day:
        if (r.weekdaysOnly)
            return n == 1 ? u"w dni robocze"_s : u"co %1 dni robocze"_s.arg(count);
        return n == 1 ? u"codziennie"_s : u"co %1 dni"_s.arg(count);
    case Freq::Week: {
        const QString base = n == 1 ? u"co tydzień"_s
                                    : u"co %1 %2"_s.arg(count, polishPlural(n, u"tydzień", u"tygodnie", u"tygodni"));
        const QList<int> days = effectiveWeekdays(r);
        if (days.isEmpty())
            return base;
        QStringList names;
        for (const int d : days)
            names.append(polishWeekdayName(d, NameForm::Accusative));
        const QString prep = days.first() == Qt::Tuesday ? u"we"_s : u"w"_s;
        return base + u' ' + prep + u' ' + names.join(u", "_s);
    }
    case Freq::Month: {
        const QString base = n == 1 ? u"co miesiąc"_s
                                    : u"co %1 %2"_s.arg(count, polishPlural(n, u"miesiąc", u"miesiące", u"miesięcy"));
        if (r.lastDayOfMonth)
            return base + u" ostatniego"_s;
        if (r.monthDay)
            return base + u' ' + QString::number(*r.monthDay) + u'.';
        return base;
    }
    case Freq::Year:
        break;
    }
    return n == 1 ? u"co rok"_s : u"co %1 %2"_s.arg(count, polishPlural(n, u"rok", u"lata", u"lat"));
}

// =============================================================================================
// Occurrences
// =============================================================================================

/// Day-of-month / month taken from the series' first date.
struct SeriesContext {
    int day = 1;   ///< day of month to aim for when the rule has no explicit month day
    int month = 1; ///< month for yearly rules
};

SeriesContext contextOf(QDate date)
{
    return {date.day(), date.month()};
}

int monthDaySpec(const RecurrenceRule &r, SeriesContext ctx)
{
    return r.lastDayOfMonth ? LastDay : r.monthDay.value_or(ctx.day);
}

/// Concrete day for a month-day spec in a month (clamped; LastDay = last day), or nullopt
/// outside the supported years.
std::optional<QDate> dayIn(qint64 year, int month, int spec)
{
    if (year < MinSupportedYear || year > MaxSupportedYear)
        return std::nullopt;
    const int dim = QDate(int(year), month, 1).daysInMonth();
    return QDate(int(year), month, spec == LastDay ? dim : std::min(spec, dim));
}

/// Move `n` business days (Mon–Fri) forward from `date`.
QDate addBusinessDays(QDate date, int n)
{
    // Whole weeks first (5 business days = 7 calendar days), then the remainder day by day.
    const qint64 weeks = (n - 1) / 5;
    QDate day = date.addDays(weeks * 7);
    int dow = date.dayOfWeek();
    qint64 left = n - weeks * 5;
    while (left > 0) {
        day = day.addDays(1);
        dow = dow % 7 + 1;
        if (dow <= Qt::Friday)
            --left;
    }
    return day;
}

/// The next date of the series strictly after `date`.
std::optional<QDate> step(const RecurrenceRule &r, QDate date, SeriesContext ctx)
{
    const int n = r.interval;
    switch (r.freq) {
    case Freq::Day:
        return r.weekdaysOnly ? addBusinessDays(date, n) : date.addDays(n);
    case Freq::Week: {
        const QList<int> days = effectiveWeekdays(r);
        if (days.isEmpty())
            return date.addDays(7LL * n);
        const int dow = date.dayOfWeek();
        const auto later = std::ranges::find_if(days, [dow](int d) { return d > dow; });
        if (later != days.cend())
            return date.addDays(*later - dow);
        const QDate nextWeekMonday = date.addDays(1 - dow + 7LL * n);
        return nextWeekMonday.addDays(days.first() - 1);
    }
    case Freq::Month: {
        const int spec = monthDaySpec(r, ctx);
        const auto here = dayIn(date.year(), date.month(), spec);
        if (!here)
            return std::nullopt;
        if (*here > date)
            return here;
        const QDate target = QDate(date.year(), date.month(), 1).addMonths(n);
        return dayIn(target.year(), target.month(), spec);
    }
    case Freq::Year:
        break;
    }
    const auto here = dayIn(date.year(), ctx.month, ctx.day);
    if (!here)
        return std::nullopt;
    if (*here > date)
        return here;
    return dayIn(qint64(date.year()) + n, ctx.month, ctx.day);
}

/// step(), or nullopt when the next date is outside the supported years.
std::optional<QDate> safeStep(const RecurrenceRule &r, QDate date, SeriesContext ctx)
{
    const auto next = step(r, date, ctx);
    return next && isSupportedDate(*next) ? next : std::nullopt;
}

/// Business-day series: after the first step every occurrence is a weekday, and 5 steps of n
/// business days are exactly n calendar weeks, so whole blocks of 7·n days can be skipped.
std::optional<QDate> fastForwardBusinessDays(const RecurrenceRule &r, QDate anchor, QDate from, SeriesContext ctx)
{
    const auto first = safeStep(r, anchor, ctx);
    if (!first || *first >= from)
        return std::nullopt;
    const qint64 period = 7LL * r.interval;
    const qint64 k = first->daysTo(from) / period - 1;
    return k >= 1 ? std::optional<QDate>(first->addDays(k * period)) : std::nullopt;
}

/// Jump close to `from` for long series so old anchors don't iterate for years. Returns a series
/// position (not necessarily an occurrence) strictly before `from`, or nullopt to start at the
/// anchor. Only shifts by whole periods, which keeps the series identical.
std::optional<QDate> fastForward(const RecurrenceRule &r, QDate anchor, QDate from, SeriesContext ctx)
{
    if (r.freq == Freq::Day && r.weekdaysOnly)
        return fastForwardBusinessDays(r, anchor, from, ctx);
    if (r.freq == Freq::Day || r.freq == Freq::Week) {
        const qint64 period = r.freq == Freq::Day ? r.interval : 7LL * r.interval;
        const qint64 k = anchor.daysTo(from) / period - 1;
        return k >= 1 ? std::optional<QDate>(anchor.addDays(k * period)) : std::nullopt;
    }
    const qint64 periodMonths = r.freq == Freq::Month ? r.interval : 12LL * r.interval;
    const qint64 diffMonths = (qint64(from.year()) - anchor.year()) * 12 + (from.month() - anchor.month());
    const qint64 k = diffMonths / periodMonths - 1;
    if (k < 1)
        return std::nullopt;
    if (r.freq == Freq::Month) {
        const QDate target = QDate(anchor.year(), anchor.month(), 1).addMonths(int(k * periodMonths));
        return dayIn(target.year(), target.month(), monthDaySpec(r, ctx));
    }
    return dayIn(anchor.year() + k * r.interval, ctx.month, ctx.day);
}

} // namespace

// =============================================================================================
// Public API
// =============================================================================================

RecurrenceRule normalizeRule(const RecurrenceRule &rule)
{
    RecurrenceRule out;
    out.freq = rule.freq;
    out.interval = std::clamp(rule.interval, 1, MaxRecurrenceInterval);
    if (rule.freq == Freq::Week) {
        for (const int d : rule.weekdays) {
            if (d >= Qt::Monday && d <= Qt::Sunday && !out.weekdays.contains(d))
                out.weekdays.append(d);
        }
        std::ranges::sort(out.weekdays);
    }
    if (rule.freq == Freq::Month) {
        if (rule.lastDayOfMonth)
            out.lastDayOfMonth = true;
        else if (rule.monthDay && *rule.monthDay >= 1 && *rule.monthDay <= 31)
            out.monthDay = rule.monthDay;
    }
    out.weekdaysOnly =
        rule.weekdaysOnly && (rule.freq == Freq::Day || (rule.freq == Freq::Week && out.weekdays.isEmpty()));
    out.whenDone = rule.whenDone;
    return out;
}

std::optional<RecurrenceRule> parseRecurrence(QStringView input)
{
    // Folding also drops the emoji variation selector (U+FE0F is a combining mark).
    const QString folded = collapseSpaces(stripLeadingRepeatMarks(text::foldKey(input)));
    // Trailing separators are tolerated ("every week on Monday, Friday,").
    const Body body = splitWhenDone(trimEndSeparators(folded).trimmed());
    if (body.text.isEmpty())
        return std::nullopt;
    auto rule = parseBody(body.text);
    if (!rule)
        return std::nullopt;
    rule->whenDone = body.whenDone;
    return normalizeRule(*rule);
}

QString formatRecurrence(const RecurrenceRule &rule, UiLocale locale)
{
    if (!hasKnownFreq(rule))
        return {};
    const RecurrenceRule r = normalizeRule(rule);
    switch (locale) {
    case UiLocale::Polish:
        return formatPolish(r) + (r.whenDone ? u" po wykonaniu"_s : QString());
    case UiLocale::German:
        return formatWith(GermanRuleWords, r) + (r.whenDone ? u" nach Erledigung"_s : QString());
    case UiLocale::English:
        break;
    }
    return formatWith(EnglishRuleWords, r) + (r.whenDone ? u" when done"_s : QString());
}

QString canonicalRecurrence(QStringView input)
{
    const auto rule = parseRecurrence(input);
    return rule ? formatRecurrence(*rule, UiLocale::English) : QString();
}

QList<int> parseWeekdayList(QStringView input)
{
    return weekdayListFolded(text::foldKey(input));
}

std::optional<RecurrenceRule> repeaterToRule(QStringView repeater)
{
    static const QRegularExpression re = anchored(uR"((\.\+|\+\+|\+)([0-9]+)([A-Za-z]))"_s);
    const auto m = re.matchView(repeater.trimmed());
    if (!m.hasMatch())
        return std::nullopt;
    bool ok = false;
    const qint64 interval = m.capturedView(2).toLongLong(&ok);
    const char16_t letter = m.capturedView(3).at(0).toLower().unicode();
    const auto unit = std::ranges::find(RepeaterUnits, letter, &RepeaterUnit::letter);
    if (!ok || interval < 1 || interval > MaxRecurrenceInterval || unit == RepeaterUnits.end())
        return std::nullopt;
    RecurrenceRule rule;
    rule.freq = unit->freq;
    rule.interval = int(interval);
    rule.whenDone = m.capturedView(1) == u".+";
    return rule;
}

QString ruleToRepeater(const RecurrenceRule &rule)
{
    if (!hasKnownFreq(rule))
        return {};
    const RecurrenceRule r = normalizeRule(rule);
    if (!r.weekdays.isEmpty() || r.monthDay || r.lastDayOfMonth || r.weekdaysOnly)
        return {};
    const auto unit = std::ranges::find(RepeaterUnits, r.freq, &RepeaterUnit::freq); // found: hasKnownFreq()
    return (r.whenDone ? u".+"_s : u"+"_s) + QString::number(r.interval) + QChar(unit->letter);
}

std::optional<DateSpec> nextOccurrence(const RecurrenceRule &rule, const DateSpec &from,
                                       std::optional<QDate> completedOn)
{
    if (!isSupportedDate(from.date) || !hasKnownFreq(rule))
        return std::nullopt;
    const RecurrenceRule r = normalizeRule(rule);
    const bool fromCompletion = r.whenDone && completedOn && isSupportedDate(*completedOn);
    const QDate base = fromCompletion ? *completedOn : from.date;
    const auto next = safeStep(r, base, contextOf(base));
    if (!next)
        return std::nullopt;
    return DateSpec{*next, from.time};
}

QList<DateSpec> occurrencesBetween(const RecurrenceRule &rule, const DateSpec &anchor, QDate from, QDate to, int max)
{
    if (!isSupportedDate(anchor.date) || !from.isValid() || !to.isValid() || from > to || anchor.date > to
        || max <= 0 || !hasKnownFreq(rule))
        return {};
    const RecurrenceRule r = normalizeRule(rule);
    const SeriesContext ctx = contextOf(anchor.date);
    QList<DateSpec> out;
    QDate cur = anchor.date;
    if (anchor.date >= from)
        out.append(anchor);
    else if (const auto ahead = fastForward(r, anchor.date, from, ctx))
        cur = *ahead;
    for (int i = 0; i < MaxSteps && out.size() < max; ++i) {
        const auto next = safeStep(r, cur, ctx);
        if (!next || *next > to || *next <= cur)
            break;
        if (*next >= from)
            out.append(DateSpec{*next, anchor.time});
        cur = *next;
    }
    return out;
}

} // namespace brulion::dates
