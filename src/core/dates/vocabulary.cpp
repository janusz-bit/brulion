#include "dates/vocabulary_p.h"

#include <QRegularExpression>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::dates::detail {

namespace {

struct WeekdayForms {
    Langs lang = 0;
    int day = 0;
    QStringList singular; ///< all grammatical cases
    QStringList plural;   ///< recurrence only ("poniedziałki", "mondays", "montags")
    QStringList abbreviations;
};

const QList<WeekdayForms> &weekdayForms()
{
    // (German "so" for Sunday: the natural-language parser takes it only as "So." with its dot —
    // "so um 18 Uhr" is "around 6 pm".)
    static const QList<WeekdayForms> forms = {
        {LangPolish, 1, {u"poniedzialek"_s, u"poniedzialku"_s}, {u"poniedzialki"_s, u"poniedzialkow"_s},
         {u"pon"_s, u"pn"_s}},
        {LangPolish, 2, {u"wtorek"_s, u"wtorku"_s}, {u"wtorki"_s, u"wtorkow"_s}, {u"wt"_s}},
        {LangPolish, 3, {u"sroda"_s, u"srode"_s, u"srody"_s}, {u"srod"_s}, {u"sr"_s}},
        {LangPolish, 4, {u"czwartek"_s, u"czwartku"_s}, {u"czwartki"_s, u"czwartkow"_s}, {u"czw"_s}},
        {LangPolish, 5, {u"piatek"_s, u"piatku"_s}, {u"piatki"_s, u"piatkow"_s}, {u"pt"_s}},
        {LangPolish, 6, {u"sobota"_s, u"sobote"_s, u"soboty"_s}, {u"sobot"_s}, {u"sob"_s}},
        {LangPolish, 7, {u"niedziela"_s, u"niedziele"_s, u"niedzieli"_s}, {u"niedziel"_s}, {u"ndz"_s, u"nd"_s, u"niedz"_s}},
        {LangEnglish, 1, {u"monday"_s}, {u"mondays"_s}, {u"mon"_s}},
        {LangEnglish, 2, {u"tuesday"_s}, {u"tuesdays"_s}, {u"tue"_s, u"tues"_s}},
        {LangEnglish, 3, {u"wednesday"_s}, {u"wednesdays"_s}, {u"wed"_s}},
        {LangEnglish, 4, {u"thursday"_s}, {u"thursdays"_s}, {u"thu"_s, u"thur"_s, u"thurs"_s}},
        {LangEnglish, 5, {u"friday"_s}, {u"fridays"_s}, {u"fri"_s}},
        {LangEnglish, 6, {u"saturday"_s}, {u"saturdays"_s}, {u"sat"_s}},
        {LangEnglish, 7, {u"sunday"_s}, {u"sundays"_s}, {u"sun"_s}},
        {LangGerman, 1, {u"montag"_s}, {u"montags"_s}, {u"mo"_s}},
        {LangGerman, 2, {u"dienstag"_s}, {u"dienstags"_s}, {u"di"_s}},
        {LangGerman, 3, {u"mittwoch"_s}, {u"mittwochs"_s}, {u"mi"_s}},
        {LangGerman, 4, {u"donnerstag"_s}, {u"donnerstags"_s}, {u"do"_s}},
        {LangGerman, 5, {u"freitag"_s}, {u"freitags"_s}, {u"fr"_s}},
        {LangGerman, 6, {u"samstag"_s, u"sonnabend"_s}, {u"samstags"_s, u"sonnabends"_s}, {u"sa"_s}},
        {LangGerman, 7, {u"sonntag"_s}, {u"sonntags"_s}, {u"so"_s}},
    };
    return forms;
}

QHash<QString, WeekdayWord> buildWeekdayWords(Langs langs)
{
    QHash<QString, WeekdayWord> map;
    for (const WeekdayForms &f : weekdayForms()) {
        if (!(f.lang & langs))
            continue;
        for (const QString &w : f.singular)
            map.insert(w, {f.day, false, false});
        for (const QString &w : f.plural)
            map.insert(w, {f.day, false, true});
        for (const QString &w : f.abbreviations)
            map.insert(w, {f.day, true, false});
    }
    return map;
}

struct MonthForms {
    Langs lang = 0;
    int month = 0;
    QStringList words;
    QStringList abbreviations;
};

const QList<MonthForms> &monthForms()
{
    static const QList<MonthForms> forms = {
        {LangPolish, 1, {u"styczen"_s, u"stycznia"_s, u"styczniu"_s}, {u"sty"_s}},
        {LangPolish, 2, {u"luty"_s, u"lutego"_s, u"lutym"_s}, {u"lut"_s}},
        {LangPolish, 3, {u"marzec"_s, u"marca"_s, u"marcu"_s}, {u"mar"_s}},
        {LangPolish, 4, {u"kwiecien"_s, u"kwietnia"_s, u"kwietniu"_s}, {u"kwi"_s}},
        {LangPolish, 5, {u"maj"_s, u"maja"_s, u"maju"_s}, {}},
        {LangPolish, 6, {u"czerwiec"_s, u"czerwca"_s, u"czerwcu"_s}, {u"cze"_s}},
        {LangPolish, 7, {u"lipiec"_s, u"lipca"_s, u"lipcu"_s}, {u"lip"_s}},
        {LangPolish, 8, {u"sierpien"_s, u"sierpnia"_s, u"sierpniu"_s}, {u"sie"_s}},
        {LangPolish, 9, {u"wrzesien"_s, u"wrzesnia"_s, u"wrzesniu"_s}, {u"wrz"_s}},
        {LangPolish, 10, {u"pazdziernik"_s, u"pazdziernika"_s, u"pazdzierniku"_s}, {u"paz"_s}},
        {LangPolish, 11, {u"listopad"_s, u"listopada"_s, u"listopadzie"_s}, {u"lis"_s}},
        {LangPolish, 12, {u"grudzien"_s, u"grudnia"_s, u"grudniu"_s}, {u"gru"_s}},
        {LangEnglish, 1, {u"january"_s}, {u"jan"_s}},
        {LangEnglish, 2, {u"february"_s}, {u"feb"_s}},
        {LangEnglish, 3, {u"march"_s}, {u"mar"_s}},
        {LangEnglish, 4, {u"april"_s}, {u"apr"_s}},
        {LangEnglish, 5, {u"may"_s}, {}},
        {LangEnglish, 6, {u"june"_s}, {u"jun"_s}},
        {LangEnglish, 7, {u"july"_s}, {u"jul"_s}},
        {LangEnglish, 8, {u"august"_s}, {u"aug"_s}},
        {LangEnglish, 9, {u"september"_s}, {u"sept"_s, u"sep"_s}},
        {LangEnglish, 10, {u"october"_s}, {u"oct"_s}},
        {LangEnglish, 11, {u"november"_s}, {u"nov"_s}},
        {LangEnglish, 12, {u"december"_s}, {u"dec"_s}},
        // German: only what English does not write the same (April, August, September, November,
        // "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "nov": English's, which every set of
        // languages the parsers read has).
        {LangGerman, 1, {u"januar"_s, u"janner"_s}, {}},
        {LangGerman, 2, {u"februar"_s}, {}},
        {LangGerman, 3, {u"marz"_s, u"maerz"_s}, {}},
        {LangGerman, 5, {u"mai"_s}, {}},
        {LangGerman, 6, {u"juni"_s}, {}},
        {LangGerman, 7, {u"juli"_s}, {}},
        {LangGerman, 10, {u"oktober"_s}, {u"okt"_s}},
        {LangGerman, 12, {u"dezember"_s}, {u"dez"_s}},
    };
    return forms;
}

QHash<QString, MonthWord> buildMonthWords(Langs langs)
{
    QHash<QString, MonthWord> map;
    // (English first: a word English shares with another language — "april", "jan" — keeps its
    // English reading, so it may precede the day: "April 15".)
    for (const Langs lang : {LangEnglish, LangPolish, LangGerman}) {
        for (const MonthForms &f : monthForms()) {
            if (f.lang != lang || !(lang & langs))
                continue;
            for (const QString &w : f.words)
                map.insert(w, map.value(w, {f.month, lang == LangEnglish, false}));
            for (const QString &w : f.abbreviations)
                map.insert(w, map.value(w, {f.month, lang == LangEnglish, true}));
        }
    }
    return map;
}

QHash<QString, int> buildNumberWords(Langs langs)
{
    QHash<QString, int> words;
    if (langs & LangPolish) {
        words.insert({
                {u"jeden"_s, 1},       {u"jedna"_s, 1},        {u"jedno"_s, 1},          {u"jednego"_s, 1},
                {u"jednej"_s, 1},      {u"dwa"_s, 2},          {u"dwie"_s, 2},           {u"dwoch"_s, 2},
                {u"trzy"_s, 3},        {u"cztery"_s, 4},       {u"piec"_s, 5},           {u"szesc"_s, 6},
                {u"siedem"_s, 7},      {u"osiem"_s, 8},        {u"dziewiec"_s, 9},       {u"dziesiec"_s, 10},
                {u"jedenascie"_s, 11}, {u"dwanascie"_s, 12},   {u"pietnascie"_s, 15},    {u"dwadziescia"_s, 20},
                {u"trzydziesci"_s, 30}, {u"czterdziesci"_s, 40},
        });
    }
    if (langs & LangEnglish) {
        words.insert({
                {u"one"_s, 1},     {u"two"_s, 2},     {u"three"_s, 3},   {u"four"_s, 4},      {u"five"_s, 5},
                {u"six"_s, 6},     {u"seven"_s, 7},   {u"eight"_s, 8},   {u"nine"_s, 9},      {u"ten"_s, 10},
                {u"eleven"_s, 11}, {u"twelve"_s, 12}, {u"fifteen"_s, 15}, {u"twenty"_s, 20}, {u"thirty"_s, 30},
                {u"forty"_s, 40},
        });
    }
    if (langs & LangGerman) {
        words.insert({
                {u"eins"_s, 1},      {u"ein"_s, 1},        {u"eine"_s, 1},       {u"einer"_s, 1},
                {u"einem"_s, 1},     {u"einen"_s, 1},      {u"zwei"_s, 2},       {u"drei"_s, 3},
                {u"vier"_s, 4},      {u"funf"_s, 5},       {u"fuenf"_s, 5},      {u"sechs"_s, 6},
                {u"sieben"_s, 7},    {u"acht"_s, 8},       {u"neun"_s, 9},       {u"zehn"_s, 10},
                {u"elf"_s, 11},      {u"zwolf"_s, 12},     {u"zwoelf"_s, 12},    {u"funfzehn"_s, 15},
                {u"fuenfzehn"_s, 15}, {u"zwanzig"_s, 20},  {u"dreißig"_s, 30},   {u"dreissig"_s, 30},
                {u"vierzig"_s, 40},
        });
    }
    return words;
}

QHash<QString, int> buildOrdinalWords(Langs langs)
{
    QHash<QString, int> words;
    if (langs & LangPolish) {
        words.insert({
                {u"drugi"_s, 2},   {u"druga"_s, 2},     {u"drugie"_s, 2},    {u"drugiego"_s, 2}, {u"trzeci"_s, 3},
                {u"trzecia"_s, 3}, {u"trzecie"_s, 3},   {u"trzeciego"_s, 3}, {u"czwarty"_s, 4},  {u"czwarta"_s, 4},
                {u"czwarte"_s, 4}, {u"czwartego"_s, 4}, {u"piaty"_s, 5},     {u"piata"_s, 5},    {u"piate"_s, 5},
                {u"piatego"_s, 5}, {u"szosty"_s, 6},    {u"szosta"_s, 6},    {u"szoste"_s, 6},   {u"szostego"_s, 6},
        });
    }
    if (langs & LangEnglish) {
        words.insert({{u"other"_s, 2}, {u"second"_s, 2}, {u"third"_s, 3}, {u"fourth"_s, 4}, {u"fifth"_s, 5},
                      {u"sixth"_s, 6}});
    }
    if (langs & LangGerman) {
        for (const auto &[stem, n] : {std::pair{u"zweit"_s, 2}, {u"dritt"_s, 3}, {u"viert"_s, 4}, {u"funft"_s, 5},
                                      {u"fuenft"_s, 5}, {u"sechst"_s, 6}}) {
            for (const QString &ending : {u"e"_s, u"en"_s, u"er"_s, u"es"_s})
                words.insert(stem + ending, n);
        }
    }
    return words;
}

/// The table `Build` makes for `langs`, built once for each set the parsers use (the recurrence
/// parser: all; the natural-language parser: Polish and English, or German and English). (One
/// instance per build function: tables of one type keep their own statics.)
template<auto Build>
const auto &perLanguages(Langs langs)
{
    using T = decltype(Build(Langs()));
    // (Function-local statics: built once, thread-safe.)
    switch (langs) {
    case LangPolish | LangEnglish: {
        static const T table = Build(LangPolish | LangEnglish);
        return table;
    }
    case LangGerman | LangEnglish: {
        static const T table = Build(LangGerman | LangEnglish);
        return table;
    }
    default:
        break;
    }
    static const T all = Build(AllLangs);
    return all;
}

} // namespace

Langs parserLangs(UiLocale locale)
{
    switch (locale) {
    case UiLocale::German:
        return LangGerman | LangEnglish;
    case UiLocale::Polish:
    case UiLocale::English:
        break;
    }
    return LangPolish | LangEnglish;
}

const QHash<QString, WeekdayWord> &weekdayWords(Langs langs)
{
    return perLanguages<buildWeekdayWords>(langs);
}

const QHash<QString, MonthWord> &monthWords(Langs langs)
{
    return perLanguages<buildMonthWords>(langs);
}

const QHash<QString, int> &numberWords(Langs langs)
{
    return perLanguages<buildNumberWords>(langs);
}

const QHash<QString, int> &ordinalWords(Langs langs)
{
    return perLanguages<buildOrdinalWords>(langs);
}

std::optional<WeekdayWord> lookupWeekday(QStringView folded, Langs langs)
{
    return lookup(weekdayWords(langs), folded.toString());
}

std::optional<MonthWord> lookupMonth(QStringView folded, Langs langs)
{
    return lookup(monthWords(langs), folded.toString());
}

QString phraseAlternation(const QStringList &phrases)
{
    // Escape each word on its own, then join the words of a phrase with `\s+`.
    QStringList unique = phrases;
    unique.removeDuplicates();
    std::ranges::sort(unique, [](const QString &a, const QString &b) {
        return a.size() != b.size() ? a.size() > b.size() : a < b;
    });
    QStringList parts;
    parts.reserve(unique.size());
    for (const QString &phrase : std::as_const(unique)) {
        QStringList words = phrase.split(u' ', Qt::SkipEmptyParts);
        for (QString &w : words)
            w = QRegularExpression::escape(w);
        parts.append(words.join(uR"(\s+)"_s));
    }
    return parts.join(u'|');
}

QString collapseSpaces(QStringView s)
{
    QString out;
    out.reserve(s.size());
    bool inSpace = false;
    for (const QChar c : s) {
        if (c.isSpace()) {
            if (!inSpace)
                out += u' ';
            inSpace = true;
        } else {
            out += c;
            inSpace = false;
        }
    }
    return out;
}

} // namespace brulion::dates::detail
